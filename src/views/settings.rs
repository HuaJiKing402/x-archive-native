//! 设置页与「关于」子页：分组卡片、彩色圆角图标、分隔线。

use crate::prelude::*;
use super::widgets::*;

/// 设置页里的一行：左侧彩色圆角图标 + 标题 + 右侧值 + 箭头。
///
/// 语言照抄系统设置那种「一组一张圆角卡片、每行一个色块图标」：
/// 卡片圆角 18、行高 52、分隔线从文字左边起（图标不切）、值靠右、可点的行带 › 。
///
/// 统计页（`stats_page`）复用同一套卡片，所以这两样东西是 `pub(crate)` 的。
pub(crate) struct Item<'a> {
    pub icon: Option<Tile>,
    pub title: &'a str,
    pub value: Option<String>,
    pub chevron: bool,
    /// 未接入 / 只读项：图标降饱和度、文字变灰、点了没反应
    pub dim: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tile {
    Import,
    Export,
    Theme,
    Stats,
    Layout,
    About,
}

impl Tile {
    fn color(self) -> Color32 {
        match self {
            Tile::Import => Color32::from_rgb(0x3D, 0x7B, 0xFF),
            Tile::Export => Color32::from_rgb(0xE0, 0x81, 0x3A),
            Tile::Theme => Color32::from_rgb(0x8A, 0x6B, 0xF0),
            Tile::Stats => Color32::from_rgb(0x2B, 0x9C, 0xB0),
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
        .id_salt("settings")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(8.0);

            let data = [
                Item {
                    icon: Some(Tile::Import),
                    title: "导入数据",
                    value: Some("JSON 文件 / cURL".into()),
                    chevron: true,
                    dim: false,
                },
                Item {
                    icon: Some(Tile::Export),
                    title: "导出数据",
                    value: Some("JSON / xarc 归档".into()),
                    chevron: true,
                    dim: false,
                },
            ];
            if let Some(i) = card_group(ui, t, "set-data", &data) {
                go = Some(if i == 0 { Page::Import } else { Page::Export });
            }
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
                    icon: Some(Tile::Stats),
                    title: "统计",
                    value: Some(format!(
                        "{} 条 · {} 位作者",
                        st.stats.posts, st.stats.authors
                    )),
                    chevron: true,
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
            // 「主题」「列表布局」眼下是只读展示，唯一可点的是统计
            if card_group(ui, t, "set-look", &look) == Some(1) {
                go = Some(Page::Stats);
            }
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

/// 关于页：存档目录、库统计、渲染信息。入口在设置页最后一行。
pub fn about_page(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    bottom_pad: f32,
    thumbs: usize,
) {
    egui::ScrollArea::vertical()
        .id_salt("about")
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
pub(crate) fn card_group(
    ui: &mut egui::Ui,
    t: &Tokens,
    id: &'static str,
    items: &[Item],
) -> Option<usize> {
    // 宽度写死在 360 宽窗口下的内容区宽度（360 − 左右各 10），宽屏把多出来的空白
    // 均分到两侧让卡片居中，而不是把卡片拉长。行高、长值的折行位置都是按这个宽度
    // 调的，宽屏上一拉伸折行全乱。
    let avail = ui.available_width();
    let w = PANE_W.min(avail);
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
    // 先按整行宽度占位（撑住滚动区宽度），再把卡片画在这一行的正中
    let (band, _) = ui.allocate_exact_size(Vec2::new(avail, h), Sense::hover());
    let card = Rect::from_min_size(
        egui::pos2(band.left() + (avail - w) * 0.5, band.top()),
        Vec2::new(w, h),
    );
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

/// 图标：Phosphor regular，白色压在彩色圆角方块上。
///
/// 以前这些是手画的线段（箭头、三条横线、圆圈加感叹号），笔画粗细靠 eye、
/// 和按钮、搜索框里的图标对不上；现在统一走同一套图标字体。
fn draw_glyph(p: &egui::Painter, tile: Rect, kind: Tile) {
    use egui_phosphor::regular as ph;
    let icon = match kind {
        Tile::Import => ph::TRAY_ARROW_DOWN,
        Tile::Export => ph::TRAY_ARROW_UP,
        Tile::Theme => ph::PAINT_BRUSH,
        Tile::Stats => ph::CHART_BAR,
        Tile::Layout => ph::LIST_DASHES,
        Tile::About => ph::INFO,
    };
    p.text(
        tile.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(17.0),
        Color32::WHITE,
    );
}
