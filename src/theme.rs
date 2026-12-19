//! 设计令牌与字体：把 Web 版那套 Apple 风格的颜色、字号、圆角、间距搬过来。
//!
//! 颜色只在这里定义，视图层不写死色值，深色模式切换时只需要重算一次 `Tokens`。

use eframe::egui;
use egui::{Color32, CornerRadius, FontFamily, FontId, TextStyle, Vec2};

/// 一套配色。浅色接近 Apple 官网的 #F5F5F7 / #FFFFFF / #1D1D1F，
/// 深色接近 macOS 的 #1C1C1E / #2C2C2E。
#[allow(dead_code)]
pub struct Tokens {
    pub dark: bool,
    /// 窗口与主区底色
    pub bg: Color32,
    /// 卡片、面板等抬升面
    pub card: Color32,
    /// 次级面（chip、输入框、占位块）
    pub muted: Color32,
    pub border: Color32,
    pub text: Color32,
    pub sub: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
}

impl Tokens {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                bg: Color32::from_rgb(0x1C, 0x1C, 0x1E),
                card: Color32::from_rgb(0x2C, 0x2C, 0x2E),
                muted: Color32::from_rgb(0x3A, 0x3A, 0x3C),
                border: Color32::from_rgb(0x3A, 0x3A, 0x3C),
                text: Color32::from_rgb(0xF5, 0xF5, 0xF7),
                sub: Color32::from_rgb(0x98, 0x98, 0x9D),
                accent: Color32::from_rgb(0x0A, 0x84, 0xFF),
                accent_text: Color32::WHITE,
                ok: Color32::from_rgb(0x30, 0xD1, 0x58),
                warn: Color32::from_rgb(0xFF, 0xB3, 0x40),
                err: Color32::from_rgb(0xFF, 0x69, 0x61),
            }
        } else {
            Self {
                dark,
                bg: Color32::from_rgb(0xF5, 0xF5, 0xF7),
                card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                muted: Color32::from_rgb(0xEC, 0xEC, 0xEF),
                border: Color32::from_rgb(0xE0, 0xE0, 0xE5),
                text: Color32::from_rgb(0x1D, 0x1D, 0x1F),
                sub: Color32::from_rgb(0x6E, 0x6E, 0x73),
                accent: Color32::from_rgb(0x00, 0x71, 0xE3),
                accent_text: Color32::WHITE,
                ok: Color32::from_rgb(0x24, 0xA1, 0x47),
                warn: Color32::from_rgb(0xD9, 0x7A, 0x00),
                err: Color32::from_rgb(0xD7, 0x00, 0x15),
            }
        }
    }

}

pub fn radius_card() -> CornerRadius {
    CornerRadius::same(12)
}

/// 控件圆角：输入框、按钮共用同一档，视觉上才像一套东西。
/// 10 = 34~40 高控件的「圆润但不胶囊」位置；再大就会和分段胶囊（17）打架。
pub fn radius_control() -> CornerRadius {
    CornerRadius::same(10)
}

/// 装字体：先中文黑体，再补 emoji 与日文字体做回退。
///
/// 只用一套中文字体不够：微软雅黑没有 emoji 和部分日文假名，缺字形会画成方块。
/// egui 的 families 列表是有序回退，所以依次插在中文后面即可。
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded: Vec<&str> = Vec::new();

    for (i, path) in cjk_candidates()
        .iter()
        .chain(extra_candidates())
        .filter(|p| std::path::Path::new(p).exists())
        .enumerate()
    {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let key = format!("f{i}");
        fonts.font_data.insert(
            key.clone(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let list = fonts.families.entry(family).or_default();
            if !list.contains(&key) {
                list.push(key.clone());
            }
        }
        loaded.push(path);
    }

    // 图标字体：Phosphor 的 regular 字重，插进 Proportional 的回退链。
    // 图标码位在私用区（U+E000 起），中文字体里没有，所以只会在需要时被回退命中，
    // 不会影响正文排版。之后画图标直接 `RichText::new(egui_phosphor::regular::PLAY)` 即可。
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    ctx.set_fonts(fonts);
    if loaded.is_empty() {
        crate::core::log("没有找到可用的中文字体，界面里的中文可能显示为方块");
    }
    crate::core::log(&format!("已加载字体：{loaded:?}"));
}

/// emoji / 日文补充字体：缺了顶多是个别字符画方块，不影响主流程。
fn extra_candidates() -> &'static [&'static str] {
    #[cfg(target_os = "windows")]
    {
        &[
            "C:\\Windows\\Fonts\\seguiemj.ttf",
            "C:\\Windows\\Fonts\\YuGothM.ttc",
            "C:\\Windows\\Fonts\\malgun.ttf",
            "C:\\Windows\\Fonts\\meiryo.ttc",
        ]
    }
    #[cfg(target_os = "macos")]
    {
        &[
            "/System/Library/Fonts/Apple Color Emoji.ttc",
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        ]
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        &[
            "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ]
    }
}

fn cjk_candidates() -> &'static [&'static str] {
    #[cfg(target_os = "windows")]
    {
        &[
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\msyh.ttf",
            "C:\\Windows\\Fonts\\simhei.ttf",
            "C:\\Windows\\Fonts\\simsun.ttc",
        ]
    }
    #[cfg(target_os = "macos")]
    {
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Medium.ttc",
            "/System/Library/Fonts/Supplemental/Songti.ttc",
        ]
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        &[
            "/system/fonts/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        ]
    }
}

/// 字号阶梯与控件外观。字号比 Web 版略小一点：桌面上 13.5 的正文比 16 的网页正文更耐看。
pub fn apply_style(ctx: &egui::Context, t: &Tokens) {
    let mut style = (*ctx.style()).clone();
    style.visuals.dark_mode = t.dark;
    style.visuals.panel_fill = t.bg;
    style.visuals.window_fill = t.bg;
    style.visuals.extreme_bg_color = t.card;
    style.visuals.faint_bg_color = t.muted;
    style.visuals.override_text_color = Some(t.text);

    style.visuals.widgets.noninteractive.bg_fill = t.card;
    style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, t.border);
    style.visuals.widgets.noninteractive.corner_radius = radius_control();

    style.visuals.widgets.inactive.bg_fill = t.muted;
    style.visuals.widgets.inactive.weak_bg_fill = t.muted;
    style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, t.border);
    style.visuals.widgets.inactive.corner_radius = radius_control();

    style.visuals.widgets.hovered.bg_fill = if t.dark {
        Color32::from_rgb(0x45, 0x45, 0x48)
    } else {
        Color32::from_rgb(0xE6, 0xE6, 0xEA)
    };
    style.visuals.widgets.hovered.weak_bg_fill = style.visuals.widgets.hovered.bg_fill;
    style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, t.border);
    style.visuals.widgets.hovered.corner_radius = radius_control();

    style.visuals.widgets.active.bg_fill = t.accent;
    style.visuals.widgets.active.weak_bg_fill = t.accent;
    style.visuals.widgets.active.corner_radius = radius_control();

    style.visuals.selection.bg_fill = t.accent.gamma_multiply(0.28);
    style.visuals.selection.stroke = egui::Stroke::new(1.0_f32, t.accent);
    style.visuals.window_corner_radius = radius_card();
    style.visuals.menu_corner_radius = radius_control();

    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(20.0)),
        (TextStyle::Body, FontId::proportional(13.5)),
        (TextStyle::Button, FontId::proportional(13.5)),
        (TextStyle::Small, FontId::proportional(11.5)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
    ]
    .into();

    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    ctx.set_style(style);
}
