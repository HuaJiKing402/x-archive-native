//! 库视图：瀑布流 + 虚拟滚动 + 详情。
//!
//! 列表故意做成瀑布流（小红书那种）：列宽固定、每张按图片自身比例占高，
//! 高矮错落，扫图效率比等高网格高得多。排布是纯算术，不依赖图片是否解码完成，
//! 所以加载过程中卡片不会跳动。

use eframe::egui;
use egui::{Color32, CornerRadius, Rect, RichText, Sense, Stroke, UiBuilder, Vec2};

use crate::state::{BadgeKind, Page, Row, UiState};
use crate::theme::Tokens;
use crate::thumbs::Thumbs;

const GAP: f32 = 10.0; // 列间距
const ROW_GAP: f32 = 16.0; // 同一列内卡片之间的距离
const COL_MIN: f32 = 200.0; // 最小列宽，决定列数（1180 宽 → 4 列，390 宽 → 2 列）
const IMG_MAX_H: f32 = 420.0; // 单张图的高度上限，免得一张竖图吃掉两屏
const RADIUS: u8 = 12;

/// 瀑布流列表。返回被点中的行下标。
///
/// `bottom_pad`：底部让给悬浮导航的高度，加在内容总高里，保证最后一行能完整滚出来。
pub fn masonry(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    thumbs: &mut Thumbs,
    scroll_to: Option<f32>,
    bottom_pad: f32,
) -> Option<usize> {
    let visible = st.visible();
    if visible.is_empty() {
        empty(ui, t, st.rows.len(), st.q.trim().is_empty(), bottom_pad);
        return None;
    }

    // 注意：这里不能用 `available_width()`。窄屏下它返回 400，而实际可用区
    // 只有 370（max_rect 10..380）——按 400 排布会让最右一列被屏幕裁掉。
    let avail = ui.max_rect().width().min(ui.available_width()).max(120.0);
    let cols = (((avail + GAP) / (COL_MIN + GAP)).floor() as usize).clamp(2, 5);
    let col_w = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
    // 排布：每张放进当前最矮的那一列。1142 条也就是几千次比较，
    // 纯算术、不碰磁盘，不需要缓存。
    let mut col_h = vec![0.0_f32; cols];
    let mut slots: Vec<(usize, f32, f32)> = Vec::with_capacity(visible.len());
    for &i in &visible {
        let h = card_height(col_w, &st.rows[i]);
        let mut c = 0;
        for k in 1..cols {
            if col_h[k] < col_h[c] {
                c = k;
            }
        }
        slots.push((c, col_h[c], h));
        col_h[c] += h + ROW_GAP;
    }
    let total = (col_h.iter().cloned().fold(0.0_f32, f32::max) - ROW_GAP).max(1.0);

    let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if let Some(off) = scroll_to {
        area = area.vertical_scroll_offset(off); // 仅截图回归用
    }

    let mut clicked = None;
    area.show_viewport(ui, |ui, viewport| {
        ui.set_height(total + bottom_pad);
        let top0 = ui.max_rect().top();
        let left = ui.max_rect().left();
        // 各列交错，不能提前 break，只能逐条判断是否落在视口里
        for (k, &i) in visible.iter().enumerate() {
            let (c, y, h) = slots[k];
            if y > viewport.max.y || y + h < viewport.min.y {
                continue;
            }
            let rect = Rect::from_min_size(
                egui::pos2(left + c as f32 * (col_w + GAP), top0 + y),
                Vec2::new(col_w, h),
            );
            let resp = ui
                .scope_builder(UiBuilder::new().max_rect(rect).id_salt(("card", k)), |ui| {
                    card(ui, &st.rows[i], t, st.selected == Some(i), col_w, h, thumbs)
                })
                .inner;
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// 单张图的高度：按这条媒体自己的比例，竖图封顶。
fn img_height(w: f32, r: &Row) -> f32 {
    let aspect = r
        .media_res
        .first()
        .map(|(mw, mh)| *mw as f32 / (*mh).max(1) as f32)
        .filter(|a| *a > 0.15)
        .unwrap_or(1.4);
    (w / aspect).clamp(90.0, IMG_MAX_H)
}

/// 卡片总高。文本块的高度是常量，所以图还没解码也能先把位置排好。
fn card_height(w: f32, r: &Row) -> f32 {
    if r.media == 0 {
        // 纯文字便签：按正文长度决定高度（1~5 行），否则整个筛选下全是等高卡片，
        // 瀑布流就退化成表格了；顺带避免长正文被作者行压住
        let per_line = ((w - 20.0) / 11.5).max(6.0);
        let lines = ((r.text.chars().count() as f32) / per_line).ceil().clamp(1.0, 5.0);
        return (62.0 + lines * 16.0).max(96.0);
    }
    let text = if r.text.trim().is_empty() { 50.0 } else { 87.0 };
    img_height(w, r) + text
}

/// 空状态。
///
/// 直接 painter 画，不走 `allocate_ui_with_layout` + `vertical_centered`：
/// 那套居中布局在面板里拿到的可用高度不稳定，实测（桌面与 Android 同样）会把文字
/// 推到裁剪区外，页面上只剩一片底色。这里按实际矩形居中，尺寸确定，不会再消失。
fn empty(ui: &mut egui::Ui, t: &Tokens, total: usize, no_query: bool, bottom_pad: f32) {
    let rect = ui.available_rect_before_wrap();
    let (msg, hint) = if total == 0 {
        ("库里还没有帖子", "导入一份 X 点赞 JSON 后刷新")
    } else if no_query {
        ("这个筛选下没有帖子", "换一个筛选条件试试")
    } else {
        ("没有匹配的结果", "清空搜索框再试")
    };
    // 底部有悬浮导航时，文字略上移，视觉上才真的在「内容区」居中
    let c = rect.center() - Vec2::new(0.0, bottom_pad * 0.5);
    let p = ui.painter();
    p.text(
        c - Vec2::new(0.0, 10.0),
        egui::Align2::CENTER_CENTER,
        msg,
        egui::FontId::proportional(15.0),
        t.sub,
    );
    p.text(
        c + Vec2::new(0.0, 14.0),
        egui::Align2::CENTER_CENTER,
        hint,
        egui::FontId::proportional(12.0),
        t.sub.gamma_multiply(0.75),
    );
    ui.allocate_rect(rect, Sense::hover());
}

/// 瀑布流里的一张卡：图在上，下面是标题、摘要、作者行。
/// 卡片本身不画底色（和页面同色），只给图片圆角和状态角标——这是小红书那种干净感的关键。
/// 作者页：按帖子数排序，点一行回到列表并按该作者过滤。
///
/// 返回被点的 `screen_name`，由调用方决定跳转——视图层只负责画和收集意图。
pub fn authors_page(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    bottom_pad: f32,
) -> Option<String> {
    let mut picked = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("{} 位作者", st.authors.len()))
                    .size(12.0)
                    .color(t.sub),
            );
            ui.add_space(6.0);
            for a in &st.authors {
                let w = ui.max_rect().width().min(ui.available_width());
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::click());
                if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(10), t.muted);
                }
                let p = ui.painter();
                // 首字母头像：没人像图也能一眼区分，比一排纯文字好扫
                let center = egui::pos2(rect.left() + 22.0, rect.center().y);
                p.circle_filled(center, 15.0, t.accent.gamma_multiply(0.16));
                let initial = a
                    .name
                    .chars()
                    .next()
                    .or_else(|| a.sn.chars().next())
                    .map(|c| c.to_uppercase().collect::<String>())
                    .unwrap_or_else(|| "?".to_string());
                p.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    initial,
                    egui::FontId::proportional(13.0),
                    t.accent,
                );
                p.text(
                    egui::pos2(rect.left() + 46.0, rect.center().y - 8.0),
                    egui::Align2::LEFT_CENTER,
                    &a.name,
                    egui::FontId::proportional(13.5),
                    t.text,
                );
                p.text(
                    egui::pos2(rect.left() + 46.0, rect.center().y + 8.0),
                    egui::Align2::LEFT_CENTER,
                    format!("@{}", a.sn),
                    egui::FontId::proportional(11.0),
                    t.sub,
                );
                p.text(
                    egui::pos2(rect.right() - 10.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    a.count.to_string(),
                    egui::FontId::proportional(12.0),
                    t.sub,
                );
                if resp.clicked() {
                    picked = Some(a.sn.clone());
                }
            }
            ui.add_space(bottom_pad + 8.0);
        });
    picked
}

/// 设置页里的一行：左侧彩色圆角图标 + 标题 + 右侧值 + 箭头。
///
/// 语言照抄系统设置那种「一组一张圆角卡片、每行一个色块图标」：
/// 卡片圆角 18、行高 56、分隔线从文字左边起（图标不切）、值靠右、可点的行带 ›。
struct Item<'a> {
    icon: Option<Tile>,
    title: &'a str,
    value: Option<String>,
    chevron: bool,
    /// 未接入 / 只读项：图标降饱和度、文字变灰、点了没反应
    dim: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tile {
    Import,
    Export,
    Queue,
    Theme,
    Layout,
    About,
}

impl Tile {
    fn color(self) -> Color32 {
        match self {
            Tile::Import => Color32::from_rgb(0x3D, 0x7B, 0xFF),
            Tile::Export => Color32::from_rgb(0xE0, 0x81, 0x3A),
            Tile::Queue => Color32::from_rgb(0x2F, 0x9C, 0xD8),
            Tile::Theme => Color32::from_rgb(0x8A, 0x6B, 0xF0),
            Tile::Layout => Color32::from_rgb(0x3B, 0xAA, 0x6B),
            Tile::About => Color32::from_rgb(0x6C, 0x6C, 0x72),
        }
    }
}

const ROW_H: f32 = 52.0;
const TILE: f32 = 30.0;

/// 设置首页：数据 / 外观 / 关于三组卡片。返回「关于」被点时该跳的页。
pub fn settings_page(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    bottom_pad: f32,
) -> Option<Page> {
    let mut go = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(8.0);

            let data = [
                Item {
                    icon: Some(Tile::Import),
                    title: "导入抓取",
                    value: Some("M3 · 未接入".into()),
                    chevron: false,
                    dim: true,
                },
                Item {
                    icon: Some(Tile::Queue),
                    title: "下载队列",
                    value: Some("M4 · 未接入".into()),
                    chevron: false,
                    dim: true,
                },
                Item {
                    icon: Some(Tile::Export),
                    title: "导出到系统相册",
                    value: Some("未接入".into()),
                    chevron: false,
                    dim: true,
                },
            ];
            card_group(ui, t, "set-data", &data);
            ui.add_space(14.0);

            let look = [
                Item {
                    icon: Some(Tile::Theme),
                    title: "主题",
                    value: Some(
                        if t.dark {
                            "深色 · 跟随系统"
                        } else {
                            "浅色 · 跟随系统"
                        }
                        .into(),
                    ),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: Some(Tile::Layout),
                    title: "列表布局",
                    value: Some("瀑布流".into()),
                    chevron: false,
                    dim: false,
                },
            ];
            card_group(ui, t, "set-look", &look);
            ui.add_space(14.0);

            let about = [Item {
                icon: Some(Tile::About),
                title: "关于本应用",
                value: Some(format!("{} 条 · 版本 0.1.0", st.counts[0])),
                chevron: true,
                dim: false,
            }];
            if card_group(ui, t, "set-about", &about) == Some(0) {
                go = Some(Page::About);
            }

            ui.add_space(bottom_pad + 10.0);
        });
    go
}

/// 关于页：原来设置页那一屏（目录、库统计、渲染信息、待接入）全搬到这儿。
pub fn about_page(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    bottom_pad: f32,
    thumbs: usize,
) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(8.0);

            let path = Item {
                icon: Some(Tile::Import),
                title: "存档目录",
                value: Some(st.root.clone()),
                chevron: false,
                dim: false,
            };
            let store = [
                path,
                Item {
                    icon: None,
                    title: "帖子",
                    value: Some(format!("{} 条", st.counts[0])),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "已存档",
                    value: Some(format!("{} 条", st.counts[2])),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "未下载",
                    value: Some(format!("{} 条", st.counts[1])),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "纯文字",
                    value: Some(format!("{} 条", st.counts[3])),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "媒体占用",
                    value: Some(fmt_bytes(crate::state::media_bytes(&st.rows))),
                    chevron: false,
                    dim: false,
                },
            ];
            card_group(ui, t, "about-store", &store);
            ui.add_space(14.0);

            let look = [
                Item {
                    icon: None,
                    title: "渲染",
                    value: Some("eframe / egui 0.32 · glow".into()),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "缩略图缓存",
                    value: Some(format!("{thumbs} 张")),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "返回键",
                    value: Some("Esc / 系统返回".into()),
                    chevron: false,
                    dim: false,
                },
            ];
            card_group(ui, t, "about-run", &look);

            ui.add_space(bottom_pad + 10.0);
        });
}

/// 画一张圆角卡片里的一组行；返回被点中的行下标（`dim` 的行永远不返回）。
fn card_group(ui: &mut egui::Ui, t: &Tokens, id: &'static str, items: &[Item]) -> Option<usize> {
    let w = ui.max_rect().width().min(ui.available_width());
    // 同一张卡片里只要有一行带图标，所有行都缩进到图标右侧——
    // 否则「有图标」和「没图标」的行会各起一列，看着像没对齐。
    let indent = if items.iter().any(|i| i.icon.is_some()) {
        16.0 + TILE + 12.0
    } else {
        18.0
    };
    let value_room = (w - indent - 30.0).max(80.0);

    // 行高按「值实际要用几行」算，不再靠字符数猜：
    // 存档路径这种长英文串要折行，而「eframe / egui 0.32 · glow」看着长其实一行放得下。
    let heights: Vec<f32> = items
        .iter()
        .map(|it| match it.value.as_deref() {
            Some(v) if text_px(v) > value_room => {
                let g = ui.painter().layout(
                    v.to_string(),
                    egui::FontId::proportional(12.0),
                    t.sub,
                    value_room,
                );
                (32.0 + g.size().y + 10.0).max(ROW_H)
            }
            _ => ROW_H,
        })
        .collect();

    // 卡片不再额外加上下内边距：每行自身的高度已经留够白，
    // 两层叠在一起会显得卡片上下各空出一截。
    let h = heights.iter().sum::<f32>();
    let (card, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(card, CornerRadius::same(18), t.card);
    // 浅色主题下白卡片和浅灰底几乎同色，靠一道 1px 描边把卡片边收出来
    if !t.dark {
        p.rect_stroke(
            card,
            CornerRadius::same(18),
            Stroke::new(1.0_f32, t.border),
            egui::epaint::StrokeKind::Inside,
        );
    }

    let mut y = card.top();
    let mut clicked = None;
    for (i, it) in items.iter().enumerate() {
        let rh = heights[i];
        let row = Rect::from_min_size(egui::pos2(card.left(), y), Vec2::new(w, rh));
        let resp = ui.interact(row, egui::Id::new((id, i)), Sense::click());
        if resp.hovered() && !it.dim {
            p.rect_filled(
                row.shrink2(Vec2::new(6.0, 1.0)),
                CornerRadius::same(12),
                t.muted,
            );
        }

        if let Some(tile_kind) = it.icon {
            let tile = Rect::from_min_size(
                egui::pos2(row.left() + 16.0, row.center().y - TILE * 0.5),
                Vec2::splat(TILE),
            );
            p.rect_filled(
                tile,
                CornerRadius::same(9),
                tile_kind
                    .color()
                    .gamma_multiply(if it.dim { 0.45 } else { 1.0 }),
            );
            draw_glyph(p, tile, tile_kind);
        }
        let text_x = row.left() + indent;

        let title_color = if it.dim { t.sub } else { t.text };
        if rh > ROW_H + 4.0 {
            p.text(
                egui::pos2(text_x, row.top() + 12.0),
                egui::Align2::LEFT_TOP,
                it.title,
                egui::FontId::proportional(14.0),
                title_color,
            );
            if let Some(v) = &it.value {
                let gal = p.layout(
                    v.clone(),
                    egui::FontId::proportional(12.0),
                    t.sub,
                    value_room,
                );
                p.galley(egui::pos2(text_x, row.top() + 32.0), gal, t.sub);
            }
        } else {
            p.text(
                egui::pos2(text_x, row.center().y),
                egui::Align2::LEFT_CENTER,
                it.title,
                egui::FontId::proportional(14.5),
                title_color,
            );
            let value_right = row.right() - if it.chevron { 30.0 } else { 18.0 };
            if let Some(v) = &it.value {
                p.text(
                    egui::pos2(value_right, row.center().y),
                    egui::Align2::RIGHT_CENTER,
                    v,
                    egui::FontId::proportional(12.5),
                    t.sub,
                );
            }
            if it.chevron {
                // 手画一个小箭头，比塞个字符更可控（不同字体下字符宽高差很多）
                let c = egui::pos2(row.right() - 16.0, row.center().y);
                let s = Stroke::new(1.4_f32, t.sub);
                p.line_segment(
                    [egui::pos2(c.x - 2.5, c.y - 5.0), egui::pos2(c.x + 2.5, c.y)],
                    s,
                );
                p.line_segment(
                    [egui::pos2(c.x + 2.5, c.y), egui::pos2(c.x - 2.5, c.y + 5.0)],
                    s,
                );
            }
        }

        // 分隔线从文字左边起，图标那一列不被切开——和系统设置的观感一致
        if i + 1 < items.len() {
            p.line_segment(
                [
                    egui::pos2(text_x, row.bottom()),
                    egui::pos2(card.right() - 16.0, row.bottom()),
                ],
                Stroke::new(1.0_f32, t.border),
            );
        }

        if resp.clicked() && !it.dim {
            clicked = Some(i);
        }
        y += rh;
    }
    clicked
}

/// 估一行 12pt 文字大约多宽：中日韩字符按整字宽，其余按半宽。
/// 只用来判断「要不要折行」，不需要精确。
fn text_px(s: &str) -> f32 {
    s.chars()
        .map(|c| if c as u32 > 0x2E80 { 12.3 } else { 6.9 })
        .sum()
}

/// 图标：纯几何形状画在白底方块里，不依赖任何图标字体。
fn draw_glyph(p: &egui::Painter, tile: Rect, kind: Tile) {
    let c = tile.center();
    let s = Stroke::new(1.7_f32, Color32::from_rgb(0xFF, 0xFF, 0xFF));
    match kind {
        Tile::Import => arrow(p, c, true, s),
        Tile::Export => arrow(p, c, false, s),
        Tile::Queue | Tile::Layout => {
            for dy in [-5.0_f32, 0.0, 5.0] {
                p.line_segment(
                    [egui::pos2(c.x - 7.0, c.y + dy), egui::pos2(c.x + 7.0, c.y + dy)],
                    s,
                );
            }
        }
        Tile::Theme => {
            p.circle_stroke(c, 6.5, s);
            p.circle_filled(egui::pos2(c.x, c.y - 2.5), 2.6, Color32::WHITE);
            p.line_segment([egui::pos2(c.x, c.y + 2.0), egui::pos2(c.x, c.y + 4.5)], s);
        }
        Tile::About => {
            p.circle_stroke(c, 6.5, s);
            p.circle_filled(egui::pos2(c.x, c.y - 3.2), 1.3, Color32::WHITE);
            p.line_segment([egui::pos2(c.x, c.y - 0.5), egui::pos2(c.x, c.y + 4.0)], s);
        }
    }
}

fn arrow(p: &egui::Painter, c: egui::Pos2, down: bool, s: Stroke) {
    let (head, tail, tip) = if down {
        (c.y - 6.5, c.y + 5.5, c.y - 2.0)
    } else {
        (c.y + 6.5, c.y - 5.5, c.y + 2.0)
    };
    p.line_segment([egui::pos2(c.x, head), egui::pos2(c.x, tail)], s);
    p.line_segment([egui::pos2(c.x - 4.0, tip), egui::pos2(c.x, tail)], s);
    p.line_segment([egui::pos2(c.x + 4.0, tip), egui::pos2(c.x, tail)], s);
    // 托盘那一横
    p.line_segment(
        [
            egui::pos2(c.x - 7.0, c.y + 9.0),
            egui::pos2(c.x + 7.0, c.y + 9.0),
        ],
        s,
    );
}

fn fmt_bytes(b: u64) -> String {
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

fn card(
    ui: &mut egui::Ui,
    r: &Row,
    t: &Tokens,
    selected: bool,
    w: f32,
    h: f32,
    thumbs: &mut Thumbs,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());

    if r.media == 0 {
        // 纯文字帖：一张浅色便签，避免出现一大块空图位
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(RADIUS),
            t.muted,
            Stroke::new(1.0_f32, t.border),
            egui::epaint::StrokeKind::Inside,
        );
        let x = rect.left() + 10.0;
        let tw = (w - 20.0).max(20.0);
        let name = wrapped(ui, &r.name, 12.5, t.text, tw, 1);
        p.galley(egui::pos2(x, rect.top() + 10.0), name, t.text);

        // 正文最多 3 行，且不允许压到下面的作者行——用裁剪而不是硬算高度，
        // 免得遇到行高差异时第一位作者名被切掉半截
        let body_top = rect.top() + 30.0;
        let body_room = (rect.bottom() - 26.0 - body_top).max(18.0);
        let body = wrapped(ui, &r.text, 11.5, t.sub, tw, 3);
        p.with_clip_rect(Rect::from_min_max(
            egui::pos2(x, body_top),
            egui::pos2(x + tw, body_top + body_room),
        ))
        .galley(egui::pos2(x, body_top), body, t.sub);

        // 作者行钉在底部，和图片卡视觉对齐
        author_row(ui, r, t, rect.left() + 10.0, rect.bottom() - 24.0, w - 20.0);
        return resp;
    }

    let img_h = img_height(w, r);
    let img = Rect::from_min_size(rect.min, Vec2::new(w, img_h));
    cover_image(ui, img, r, t, thumbs, RADIUS, false, 0);

    {
        let p = ui.painter();
        if selected {
            p.rect_stroke(
                img,
                CornerRadius::same(RADIUS),
                Stroke::new(2.0_f32, t.accent),
                egui::epaint::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            p.rect_stroke(
                img,
                CornerRadius::same(RADIUS),
                Stroke::new(1.0_f32, t.border.gamma_multiply(1.3)),
                egui::epaint::StrokeKind::Inside,
            );
        }

        // 状态角标：已存档不显示（干净），未下载 / 部分才提示
        let (badge_text, badge_kind) = r.badge();
        if badge_kind != BadgeKind::Ok {
            let (bg, fg) = badge_colors(badge_kind, t);
            let g = p.layout_no_wrap(badge_text.to_owned(), egui::FontId::proportional(10.0), fg);
            let br = Rect::from_min_size(img.left_top() + Vec2::new(6.0, 6.0), g.size() + Vec2::new(10.0, 4.0));
            p.rect_filled(br, CornerRadius::same(5), bg);
            p.galley(br.left_top() + Vec2::new(5.0, 2.0), g, fg);
        }
        // 照片不挂「图片」标签：每张都挂等于没有信息，还压掉画面
        if let Some(kind) = media_tag(&r.kind).filter(|k| *k != "图片") {
            let g = p.layout_no_wrap(kind.to_owned(), egui::FontId::proportional(9.5), Color32::WHITE);
            let br = Rect::from_min_size(
                img.left_bottom() - Vec2::new(0.0, g.size().y + 10.0) + Vec2::new(6.0, 0.0),
                g.size() + Vec2::new(10.0, 4.0),
            );
            p.rect_filled(br, CornerRadius::same(5), Color32::from_black_alpha(120));
            p.galley(br.left_top() + Vec2::new(5.0, 2.0), g, Color32::WHITE);
        }
        if r.media > 1 {
            let g = p.layout_no_wrap(format!("+{}", r.media - 1), egui::FontId::proportional(10.5), Color32::WHITE);
            let br = Rect::from_min_size(
                img.right_bottom() - g.size() - Vec2::new(16.0, 9.0),
                g.size() + Vec2::new(10.0, 4.0),
            );
            p.rect_filled(br, CornerRadius::same(5), Color32::from_black_alpha(120));
            p.galley(br.left_top() + Vec2::new(5.0, 2.0), g, Color32::WHITE);
        }
    }

    let x = rect.left();
    let tw = (w - 2.0).max(20.0);
    let mut y = img.bottom() + 8.0;
    let name = wrapped(ui, &r.name, 13.0, t.text, tw, 1);
    ui.painter().galley(egui::pos2(x, y), name, t.text);
    y += 19.0;
    if !r.text.trim().is_empty() {
        let ex = wrapped(ui, &r.text, 11.5, t.sub, tw, 2);
        ui.painter().galley(egui::pos2(x, y), ex, t.sub);
        y += 3.0 + 34.0;
    }
    author_row(ui, r, t, x, y + 3.0, w);

    resp
}

/// 作者行：小头像（没有真头像，用名字首字配一个按 id 散列的颜色）+ @handle，右侧是喜欢数。
fn author_row(ui: &egui::Ui, r: &Row, t: &Tokens, x: f32, y: f32, w: f32) {
    let p = ui.painter();
    let c = egui::pos2(x + 7.0, y + 7.0);
    p.circle_filled(c, 7.0, placeholder(&r.id, t));
    let initial: String = r.name.chars().next().map(|ch| ch.to_string()).unwrap_or_default();
    if !initial.is_empty() {
        let g = p.layout_no_wrap(initial, egui::FontId::proportional(9.0), Color32::WHITE);
        p.galley(c - g.size() / 2.0, g, Color32::WHITE);
    }
    let handle = wrapped(ui, &format!("@{}", r.sn), 10.5, t.sub, (w - 34.0).max(20.0), 1);
    p.galley(egui::pos2(x + 18.0, y + 1.0), handle, t.sub);

    if r.fav > 0 {
        let like = format!("喜欢 {}", num(r.fav));
        let g = wrapped(ui, &like, 10.0, t.sub.gamma_multiply(0.85), w, 1);
        p.galley(egui::pos2(x + w - g.rect.width(), y + 1.0), g, t.sub);
    }
}

fn badge_colors(kind: BadgeKind, t: &Tokens) -> (Color32, Color32) {
    match kind {
        BadgeKind::Ok => (t.ok.gamma_multiply(if t.dark { 0.85 } else { 0.92 }), Color32::WHITE),
        BadgeKind::Warn => (t.warn.gamma_multiply(0.9), Color32::WHITE),
        BadgeKind::Neutral => (t.muted, t.sub),
    }
}

/// 占位图底色：按 id 散列挑一个色相，深色下压暗。等有真实缩略图后这块会消失。
fn placeholder(id: &str, t: &Tokens) -> Color32 {
    const PALETTE: [(u8, u8, u8); 6] = [
        (0x0A, 0x84, 0xFF),
        (0x30, 0xD1, 0x58),
        (0xBF, 0x5A, 0xF2),
        (0xFF, 0x37, 0x5F),
        (0xFF, 0x9F, 0x0A),
        (0x64, 0xD2, 0xFF),
    ];
    let h = id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let (r, g, b) = PALETTE[(h as usize) % PALETTE.len()];
    let base = Color32::from_rgb(r, g, b);
    if t.dark {
        base.gamma_multiply(0.28)
    } else {
        base.gamma_multiply(0.16)
    }
}

fn media_tag(kind: &str) -> Option<&'static str> {
    match kind {
        "video" => Some("视频"),
        "animated_gif" => Some("动图"),
        "" => None,
        _ => Some("图片"),
    }
}

/// 按宽度换行、按行数截断（超出留省略号）。egui 的 Label 没法限行数，
/// 而虚拟滚动要预先知道高度，所以这里直接算好 galley 自己画。
fn wrapped(
    ui: &egui::Ui,
    text: &str,
    size: f32,
    color: Color32,
    max_w: f32,
    max_rows: usize,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        egui::FontId::proportional(size),
        color,
        max_w,
    );
    job.wrap.max_rows = max_rows;
    ui.fonts(|f| f.layout_job(job))
}

/// 真实封面：有纹理就按「填满裁切」画，没有就退回占位色块或元信息卡。
///
/// 请求本身很便宜（已就绪就是一次哈希查找），所以这里不做「先问有没有再取」，
/// 直接 `want`——它内部会去重、限流。
fn cover_image(
    ui: &egui::Ui,
    rect: Rect,
    r: &Row,
    t: &Tokens,
    thumbs: &mut Thumbs,
    radius: u8,
    want_frame: bool,
    idx: usize,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let tex = thumbs.want(&r.id, idx, want_frame);
    match tex {
        Some(tex) => {
            let size = tex.size_vec2();
            let uv = cover_uv(rect.size(), size);
            egui::Image::new(egui::load::SizedTexture::new(tex.id(), size))
                .uv(uv)
                .corner_radius(CornerRadius::same(radius))
                .paint_at(ui, rect);
        }
        // 确认取不到画面：显示参数，比一块纯色更有用（判断要不要下载时用得上）
        None if thumbs.failed(&r.id, idx) => meta_block(ui.painter(), rect, r, t, radius),
        None => {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(radius), placeholder(&r.id, t));
        }
    }
}

/// 「填满裁切」的 UV：保持照片比例，多出来的部分均匀裁掉，不拉伸变形。
fn cover_uv(target: Vec2, tex: Vec2) -> Rect {
    if tex.x <= 0.0 || tex.y <= 0.0 {
        return Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    }
    let scale = (target.x / tex.x).max(target.y / tex.y);
    let (w, h) = (target.x / scale / tex.x, target.y / scale / tex.y);
    let (u, v) = ((1.0 - w) / 2.0, (1.0 - h) / 2.0);
    Rect::from_min_max(egui::pos2(u, v), egui::pos2(u + w, v + h))
}

/// 元信息卡：没有任何画面时的最后一级。分辨率 + 大小 + 一句说明。
fn meta_block(p: &egui::Painter, rect: Rect, r: &Row, t: &Tokens, radius: u8) {
    p.rect_filled(rect, CornerRadius::same(radius), t.muted);

    let mut lines: Vec<(String, f32, Color32)> = Vec::new();
    if let Some(kind) = media_tag(&r.kind) {
        lines.push((kind.to_owned(), 12.5, t.sub));
    }
    let mut info = String::new();
    if let Some((w, h)) = r.res {
        info = format!("{w}×{h}");
    }
    if !r.size_text().is_empty() {
        if !info.is_empty() {
            info.push_str(" · ");
        }
        info.push_str(&r.size_text());
    }
    if !info.is_empty() {
        lines.push((info, 11.0, t.sub.gamma_multiply(0.72)));
    }
    lines.push(("暂无画面".to_owned(), 10.5, t.sub.gamma_multiply(0.5)));

    let spacing = 6.0;
    let text_h: f32 = lines.iter().map(|(_, s, _)| *s).sum::<f32>() + spacing * (lines.len() - 1) as f32;
    let is_video = r.kind == "video";
    let icon_h = if is_video { 26.0 } else { 0.0 };
    let mut y = rect.center().y - (text_h + icon_h) / 2.0;

    if is_video {
        let c = egui::pos2(rect.center().x, y + 6.0);
        let tri = vec![
            egui::pos2(c.x - 5.0, c.y - 7.0),
            egui::pos2(c.x + 8.0, c.y),
            egui::pos2(c.x - 5.0, c.y + 7.0),
        ];
        p.add(egui::Shape::convex_polygon(
            tri,
            t.sub.gamma_multiply(0.75),
            Stroke::NONE,
        ));
        y += icon_h;
    }

    for (text, size, color) in lines {
        p.text(
            egui::pos2(rect.center().x, y),
            egui::Align2::CENTER_TOP,
            text,
            egui::FontId::proportional(size),
            color,
        );
        y += size + spacing;
    }
}

/// 详情内容。窄屏整页用，宽屏右侧面板也用——同一份代码两种挂载。
pub fn detail_content(
    ui: &mut egui::Ui,
    r: &Row,
    t: &Tokens,
    thumbs: &mut Thumbs,
    scroll_to: Option<f32>,
) {
    // 每张图的高度以「一屏能看到完整一张」为上限：竖图再长也不该一屏只露半张
    let view_h = ui.available_height();
    let cap_h = (view_h * 0.72).clamp(180.0, 620.0);

    let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if let Some(off) = scroll_to {
        area = area.vertical_scroll_offset(off); // 仅截图回归用
    }
    area.show(ui, |ui| {
            // 先作者与正文：17 张图的帖子不该让人先划十几屏才知道是谁发的
            ui.label(RichText::new(&r.name).size(17.0).color(t.text).strong());
            ui.label(RichText::new(format!("@{} · {}", r.sn, r.date)).size(12.0).color(t.sub));
            ui.add_space(12.0);
            let body = strip_links(&r.full);
            if !body.trim().is_empty() {
                ui.add(egui::Label::new(RichText::new(body).size(14.0).color(t.text)).wrap());
                ui.add_space(14.0);
            }

            // 媒体按原始顺序纵向排开，全部显示——不做网格、不做「只看前 8 张」。
            // 高度按每一项自己的比例算（`media_res` 与 media 一一对应），
            // 图还没解码出来也有正确高度，不会加载完再跳动。
            let w = ui.available_width();
            for i in 0..r.media {
                let aspect = r
                    .media_res
                    .get(i)
                    .map(|(mw, mh)| *mw as f32 / (*mh).max(1) as f32)
                    .filter(|a| *a > 0.15)
                    .unwrap_or(1.5);
                let h = (w / aspect).min(cap_h);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                cover_image(ui, rect, r, t, thumbs, 12, r.media <= 4, i);
                // 序号：十几张图时靠它知道自己看到第几张
                if r.media > 1 {
                    let label = format!("{} / {}", i + 1, r.media);
                    let g = ui.painter().layout_no_wrap(
                        label,
                        egui::FontId::proportional(10.5),
                        Color32::WHITE,
                    );
                    let br = Rect::from_min_size(
                        rect.right_bottom() - g.size() - Vec2::new(18.0, 14.0),
                        g.size() + Vec2::new(10.0, 4.0),
                    );
                    ui.painter()
                        .rect_filled(br, CornerRadius::same(5), Color32::from_black_alpha(120));
                    ui.painter()
                        .galley(br.left_top() + Vec2::new(5.0, 2.0), g, Color32::WHITE);
                }
                ui.add_space(8.0);
            }

            ui.add_space(6.0);
            let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(sep, 0, t.border);
            ui.add_space(12.0);

            ui.horizontal_wrapped(|ui| {
                for (n, label) in [
                    (r.fav, "喜欢"),
                    (r.rt, "转发"),
                    (r.reply, "回复"),
                    (r.views, "浏览"),
                ] {
                    ui.label(RichText::new(num(n)).size(14.0).color(t.text).strong());
                    ui.label(RichText::new(label).size(11.0).color(t.sub));
                    ui.add_space(10.0);
                }
            });

            ui.add_space(10.0);
            let (badge, _) = r.badge();
            let mut meta = format!("{} 项媒体 · {}", r.media, badge);
            if let Some((mw, mh)) = r.res {
                meta.push_str(&format!(" · {mw}×{mh}"));
            }
            if !r.size_text().is_empty() {
                meta.push_str(&format!(" · {}", r.size_text()));
            }
            ui.label(RichText::new(meta).size(11.5).color(t.sub));
            ui.add_space(20.0);
        });
}

/// 正文里的 `https://t.co/xxx` 是 X 的短链占位，对阅读没有价值，显示时剔掉。
/// 按行处理，保留原有换行。
fn strip_links(s: &str) -> String {
    s.lines()
        .map(|line| {
            line.split_whitespace()
                .filter(|w| !w.starts_with("https://t.co/"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 大数字按中文习惯缩写，避免详情页出现 1234567 这种读不过来的数。
fn num(n: u64) -> String {
    if n >= 100_000_000 {
        format!("{:.1} 亿", n as f64 / 1e8)
    } else if n >= 10_000 {
        format!("{:.1} 万", n as f64 / 1e4)
    } else {
        n.to_string()
    }
}
