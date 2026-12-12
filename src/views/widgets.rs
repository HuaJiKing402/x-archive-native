//! 通用小构件：胶囊、按钮、固定宽度的居中列、进度块、文本截断与体积格式化。

use crate::prelude::*;

pub(crate) const PANE_W: f32 = 340.0;

pub(crate) const PILL_W: f32 = 96.0;

/// 与输入框同行时的控件高度（按钮 / 单行输入框共用，保证底边对齐）。
pub(crate) const CONTROL_H: f32 = 34.0;

/// 独立成行的操作按钮高度。
pub(crate) const BTN_H: f32 = 40.0;

/// 按像素宽裁一行文字，超出留省略号（`text_px` 估算宽度，不走布局）。
pub(crate) fn clip(s: &str, max_px: f32) -> String {
    if text_px(s) <= max_px {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0.0;
    for c in s.chars() {
        let cw = if c as u32 > 0x2E80 { 12.3 } else { 6.9 };
        if w + cw > max_px - 10.0 {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

/// 在内容区里开一条固定宽度的列并水平居中。
///
/// 导入 / 导出这类表单都按 360 宽窗口的版心（`PANE_W`）排：宽屏把多出来的空白
/// 均分到两侧，而不是把输入框和按钮拉长。窄于 360 的窗口回退到可用宽度。
pub(crate) fn centered_column<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let avail = ui.available_width();
    let w = PANE_W.min(avail);
    let pad = ((avail - w) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        if pad > 0.5 {
            ui.add_space(pad);
        }
        ui.vertical(|ui| {
            ui.set_width(w);
            body(ui)
        })
        .inner
    })
    .inner
}

/// 顶部那一排胶囊里的一个。宽度固定为 `PILL_W`，不随窗口变化。
pub(crate) fn pill_tab(ui: &mut egui::Ui, t: &Tokens, id: &'static str, label: &str, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(PILL_W, 34.0), Sense::click());
    let p = ui.painter();
    let r = CornerRadius::same(17);
    let fill = if t.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, if selected { 40 } else { 11 })
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, if selected { 252 } else { 224 })
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(
        rect,
        r,
        Stroke::new(1.0_f32, if t.dark { Color32::from_rgba_unmultiplied(255, 255, 255, if selected { 64 } else { 22 }) } else { t.border }),
        egui::epaint::StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if selected { t.text } else { t.sub },
    );
    let _ = id;
    resp.clicked()
}

/// 进度块：一句进度文字 + 一条不确定进度条（读库、抓取、导出时用）。
pub(crate) fn progress_block(ui: &mut egui::Ui, t: &Tokens, msg: &str, now: f64) {
    ui.label(RichText::new(msg).size(12.5).color(t.text));
    ui.add_space(6.0);
    let w = ui.max_rect().width().min(ui.available_width());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 4.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(2), t.muted);
    let pulse = 0.30 + 0.25 * (now * 2.4).sin().abs();
    p.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width() * pulse as f32, 4.0)),
        CornerRadius::same(2),
        t.accent,
    );
    ui.add_space(10.0);
}

/// 估一行 12pt 文字大约多宽：中日韩字符按整字宽，其余按半宽。
/// 只用来判断「要不要折行」，不需要精确。
pub(crate) fn text_px(s: &str) -> f32 {
    s.chars()
        .map(|c| if c as u32 > 0x2E80 { 12.3 } else { 6.9 })
        .sum()
}

/// 体积按 KB / MB / GB 显示，1024 进制。
pub(crate) fn fmt_bytes(b: u64) -> String {
    if b == 0 {
        "0 B".to_string()
    } else if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
    } else if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1u64 << 20) as f64)
    } else {
        format!("{} KB", (b / 1024).max(1))
    }
}

// ───────────────────────────── 按钮 ─────────────────────────────
//
// 以前每个页面都直接 `egui::Button::new("…")`，于是同一个应用里出现了三种高度、
// 三种内边距、两套配色（默认控件的灰底 + 自己画的胶囊）。这里收成一套：
// 语义三种（主 / 次 / 轻），尺寸两档（`BTN_H` 独立成行、`CONTROL_H` 与输入框同行），
// 圆角、字号、悬停与禁用态全部由这里决定，页面只挑语义。

/// 按钮语义。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Btn {
    /// 主操作：实心 accent 底。一屏里最多一个（确认导入、开始抓取、导出）。
    Primary,
    /// 次操作：透明底 + 1px 描边（选择文件、读取、取消）。
    Secondary,
    /// 轻操作：无底无框，只有悬停时浮一层淡底（关闭、重试、完成）。
    Ghost,
}

/// 标准操作按钮（高 [`BTN_H`]，宽度随文字）。
pub(crate) fn button(ui: &mut egui::Ui, t: &Tokens, label: &str, kind: Btn, enabled: bool) -> bool {
    button_sized(ui, t, label, kind, enabled, None, BTN_H)
}

/// 与输入框同行的按钮（高 [`CONTROL_H`]）：宽度自适应，和 `TextEdit` 底边对齐。
pub(crate) fn button_inline(ui: &mut egui::Ui, t: &Tokens, label: &str, kind: Btn, enabled: bool) -> bool {
    button_sized(ui, t, label, kind, enabled, Some(72.0), CONTROL_H)
}

/// 撑满给定宽度（表单里的大按钮）。`width` 传 `None` 就随文字。
pub(crate) fn button_sized(
    ui: &mut egui::Ui,
    t: &Tokens,
    label: &str,
    kind: Btn,
    enabled: bool,
    min_w: Option<f32>,
    h: f32,
) -> bool {
    let font = FontId::proportional(13.5);
    let gal = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, t.text);
    let pad = if kind == Btn::Ghost { 10.0 } else { 16.0 };
    let w = min_w
        .unwrap_or_else(|| (gal.size().x + pad * 2.0).max(76.0))
        .max(gal.size().x + pad * 2.0);

    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
    let p = ui.painter();
    let radius = radius_control();
    let hover = enabled && resp.hovered();

    let (fill, edge, text) = match kind {
        Btn::Primary => {
            // 禁用时用淡蓝而不是灰：一眼还能看出「这里是主操作，只是现在不能点」，
            // 全灰的话它和旁边的次按钮会长得一模一样。
            let base = if enabled {
                t.accent
            } else {
                Color32::from_rgba_unmultiplied(t.accent.r(), t.accent.g(), t.accent.b(), 52)
            };
            (
                if hover {
                    base.lerp_to_gamma(Color32::WHITE, 0.10)
                } else {
                    base
                },
                Color32::TRANSPARENT,
                if enabled { t.accent_text } else { t.sub },
            )
        }
        Btn::Secondary => (
            if hover { t.muted } else { Color32::TRANSPARENT },
            if enabled { t.border } else { t.border.gamma_multiply(0.6) },
            if enabled { t.text } else { t.sub },
        ),
        Btn::Ghost => (
            if hover { t.muted } else { Color32::TRANSPARENT },
            Color32::TRANSPARENT,
            if enabled { t.text } else { t.sub },
        ),
    };

    if fill != Color32::TRANSPARENT {
        p.rect_filled(rect, radius, fill);
    }
    if edge != Color32::TRANSPARENT {
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, edge),
            egui::epaint::StrokeKind::Inside,
        );
    }
    p.galley(
        egui::pos2(
            rect.center().x - gal.size().x * 0.5,
            rect.center().y - gal.size().y * 0.5,
        ),
        gal,
        text,
    );
    resp.clicked() && enabled
}

/// 顶栏返回。`label` 为 `None` 时只画箭头（详情页那种紧贴标题的场景），
/// 否则画「← 文字」。触控区固定 40 高，箭头不跟着字号漂。
pub(crate) fn back_button(ui: &mut egui::Ui, t: &Tokens, label: Option<&str>) -> bool {
    let icon_gal = ui.painter().layout_no_wrap(
        egui_phosphor::regular::ARROW_LEFT.to_string(),
        FontId::proportional(17.0),
        t.accent,
    );
    let text_gal = label.map(|s| {
        ui.painter()
            .layout_no_wrap(s.to_string(), FontId::proportional(13.0), t.accent)
    });
    // 只有图标时不额外留白，有文字时跟一个小间距（视觉上比空格更紧）
    let gap = if text_gal.is_some() { 3.0 } else { 0.0 };
    let content_w = icon_gal.size().x + gap + text_gal.as_ref().map_or(0.0, |g| g.size().x);

    let w = (content_w + 20.0).max(40.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, radius_control(), t.muted);
    }
    let color = if resp.hovered() { t.text } else { t.accent };
    let x0 = rect.center().x - content_w * 0.5;
    p.galley(
        egui::pos2(x0, rect.center().y - icon_gal.size().y * 0.5),
        icon_gal.clone(),
        color,
    );
    if let Some(gal) = text_gal {
        p.galley(
            egui::pos2(
                x0 + icon_gal.size().x + gap,
                rect.center().y - gal.size().y * 0.5,
            ),
            gal,
            color,
        );
    }
    resp.clicked()
}

/// 压在图片上的胶囊按钮（详情页视频块的「播放 / 下载」）。
///
/// 底色是黑的而不是主题色：它要落在任意亮度、任意色相的封面上还能读，
/// 用 `t.card` 会在浅色主题的亮图上直接消失。
pub(crate) fn overlay_chip(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    icon: &str,
    label: &str,
) -> bool {
    let p = ui.painter();
    let icon_gal = p.layout_no_wrap(icon.to_string(), FontId::proportional(13.0), Color32::WHITE);
    let text_gal = p.layout_no_wrap(label.to_string(), FontId::proportional(11.0), Color32::WHITE);
    let gap = 4.0;
    let pad = Vec2::new(9.0, 5.0);
    let inner_w = icon_gal.size().x + gap + text_gal.size().x;
    let h = text_gal.size().y.max(icon_gal.size().y) + pad.y * 2.0;
    let size = Vec2::new(inner_w + pad.x * 2.0, h);
    let chip = Rect::from_min_size(egui::pos2(rect.right() - size.x - 10.0, rect.top() + 10.0), size);
    let resp = ui.interact(chip, id, Sense::click());
    p.rect_filled(
        chip,
        CornerRadius::same(14),
        Color32::from_black_alpha(if resp.hovered() { 190 } else { 140 }),
    );
    let x0 = chip.left() + pad.x;
    p.galley(
        egui::pos2(x0, chip.center().y - icon_gal.size().y * 0.5),
        icon_gal.clone(),
        Color32::WHITE,
    );
    p.galley(
        egui::pos2(
            x0 + icon_gal.size().x + gap,
            chip.center().y - text_gal.size().y * 0.5,
        ),
        text_gal,
        Color32::WHITE,
    );
    resp.clicked()
}

/// 复选框：左侧方框 + 右侧文字，整行可点。
///
/// 不用 egui 自带的 `checkbox`：它画的是 14pt 小方框加细勾，和这套 40 高、
/// 10 圆角的控件放在一起像两个时代的产物。这里的方框是 20×20、圆角 6，
/// 选中时实心 accent 底 + 手画白勾（用两条线，不依赖字体里有没有 ✓）。
pub(crate) fn check(ui: &mut egui::Ui, t: &Tokens, text: RichText, on: &mut bool) -> bool {
    const BOX: f32 = 20.0;
    let mut toggled = false;
    ui.horizontal(|ui| {
        let (rect, box_resp) = ui.allocate_exact_size(Vec2::splat(BOX), Sense::click());
        let p = ui.painter();
        let radius = CornerRadius::same(6);
        if *on {
            p.rect_filled(rect, radius, t.accent);
            // 对勾：从左中折到底部再拉到右上
            let s = Stroke::new(2.0_f32, t.accent_text);
            p.line_segment(
                [
                    egui::pos2(rect.left() + 5.0, rect.center().y),
                    egui::pos2(rect.center().x - 1.0, rect.bottom() - 6.0),
                ],
                s,
            );
            p.line_segment(
                [
                    egui::pos2(rect.center().x - 1.0, rect.bottom() - 6.0),
                    egui::pos2(rect.right() - 5.0, rect.top() + 6.0),
                ],
                s,
            );
        } else {
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0_f32, if box_resp.hovered() { t.sub } else { t.border }),
                egui::epaint::StrokeKind::Inside,
            );
        }

        let label = ui.label(text);
        let resp = label.interact(Sense::click());
        if box_resp.clicked() || resp.clicked() {
            *on = !*on;
            toggled = true;
        }
    });
    toggled
}
