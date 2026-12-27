//! 统计页：总览、按年分布、作者榜、媒体构成、互动总量。
//!
//! 数字全部来自 `UiState::stats`（`recount()` 时算好的），这里只负责画。
//! 卡片沿用设置页那套（`card_group` / `PANE_W` / 圆角 18），看起来是同一个应用。

use crate::prelude::*;
use super::detail::num;
use super::settings::{card_group, Item};
use super::widgets::*;

/// 一行「标签 + 数值 + 横条」的高度。
const BAR_ROW: f32 = 40.0;

pub fn stats_page(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    bottom_pad: f32,
    scroll_to: Option<f32>,
) {
    let s = &st.stats;
    let mut area = egui::ScrollArea::vertical()
        .id_salt("stats")
        .auto_shrink([false, false]);
    if let Some(off) = scroll_to {
        area = area.vertical_scroll_offset(off); // 仅截图回归用
    }
    area.show(ui, |ui| {
            ui.add_space(8.0);

            if s.posts == 0 {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("库里还没有帖子").size(15.0).color(t.sub));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("导入一份 X 点赞 JSON 后这里会有统计")
                            .size(12.0)
                            .color(t.sub.gamma_multiply(0.75)),
                    );
                });
                return;
            }

            // ——— 总览 ——————————————————————————————————————————————
            caption(ui, t, "总览");
            let overview = [
                Item {
                    icon: None,
                    title: "帖子",
                    value: Some(format!("{} 条", s.posts)),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "作者",
                    value: Some(format!("{} 位", s.authors)),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "带媒体",
                    value: Some(format!(
                        "{} 条 · 纯文字 {} 条",
                        s.with_media,
                        s.posts - s.with_media
                    )),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "已失效",
                    value: Some(format!("{} 条", s.gone)),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "媒体项",
                    value: Some(format!("{} 项 · 已下载 {}", s.media, s.downloaded)),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "媒体占用",
                    value: Some(fmt_bytes(s.bytes)),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "时间跨度",
                    value: Some(format!("{} → {}", s.first, s.last)),
                    chevron: false,
                    dim: false,
                },
            ];
            card_group(ui, t, "stats-all", &overview);
            ui.add_space(14.0);

            // ——— 按年 ——————————————————————————————————————————————
            if !s.by_year.is_empty() {
                caption(ui, t, "按年");
                let max = s.by_year.iter().map(|(_, n)| *n).max().unwrap_or(1).max(1);
                let rows: Vec<(String, String, f32)> = s
                    .by_year
                    .iter()
                    .map(|(y, n)| (format!("{y} 年"), format!("{n} 条"), *n as f32 / max as f32))
                    .collect();
                bar_card(ui, t, &rows);
                ui.add_space(14.0);
            }

            // ——— 作者榜 ——————————————————————————————————————————————
            if !s.top.is_empty() {
                caption(ui, t, "最常出现的作者");
                let max = s.top.iter().map(|(_, _, n)| *n).max().unwrap_or(1).max(1);
                let rows: Vec<(String, String, f32)> = s
                    .top
                    .iter()
                    .map(|(sn, name, n)| {
                        // 有昵称就带上，没有就只给 handle：两列挤在一起时 handle 更可读
                        let label = if name.trim().is_empty() || name == sn {
                            format!("@{sn}")
                        } else {
                            format!("{} @{sn}", name.trim())
                        };
                        (label, format!("{n} 条"), *n as f32 / max as f32)
                    })
                    .collect();
                bar_card(ui, t, &rows);
                ui.add_space(14.0);
            }

            // ——— 媒体构成 ————————————————————————————————————————————
            if s.media > 0 {
                caption(ui, t, "媒体构成");
                let max = s.photos.max(s.videos).max(s.gifs).max(1);
                let rows = [
                    ("图片", s.photos),
                    ("视频", s.videos),
                    ("动图", s.gifs),
                ]
                .iter()
                .map(|(label, n)| {
                    (
                        label.to_string(),
                        format!("{n} 项"),
                        *n as f32 / max as f32,
                    )
                })
                .collect::<Vec<_>>();
                bar_card(ui, t, &rows);
                ui.add_space(14.0);
            }

            // ——— 互动总量 ————————————————————————————————————————————
            caption(ui, t, "互动总量");
            let eng = [
                Item {
                    icon: None,
                    title: "喜欢",
                    value: Some(num(s.fav)),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "转推",
                    value: Some(num(s.rt)),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "回复",
                    value: Some(num(s.reply)),
                    chevron: false,
                    dim: false,
                },
                Item {
                    icon: None,
                    title: "浏览",
                    value: Some(num(s.views)),
                    chevron: false,
                    dim: false,
                },
            ];
            card_group(ui, t, "stats-eng", &eng);
            ui.add_space(14.0);

            // ——— 猜你想看的依据 ————————————————————————————————————————
            // 用户能看见「凭什么给我推这些」，比一串黑盒分数诚实
            caption(ui, t, "猜你想看");
            let rec = [
                Item {
                    icon: None,
                    title: "本次看过",
                    value: Some(format!("{} 条", st.rec.seen.len())),
                    chevron: false,
                    dim: true,
                },
                Item {
                    icon: None,
                    title: "涉及作者",
                    value: Some(format!("{} 位", st.rec.affinity.len())),
                    chevron: false,
                    dim: true,
                },
                Item {
                    icon: None,
                    title: "候选",
                    value: Some(format!("{} 条", st.rec.picks.len())),
                    chevron: false,
                    dim: true,
                },
            ];
            card_group(ui, t, "stats-rec", &rec);
            ui.add_space(6.0);
            footnote(
                ui,
                t,
                "只看本次运行内的浏览，关掉应用即清空；不写任何记录。",
            );

            ui.add_space(bottom_pad + 10.0);
        });
}

/// 卡片下的小字说明：跟版心（`PANE_W`）左缘对齐，窄屏/长句按版心宽度折行。
///
/// 不能直接 `ui.label`：那会贴在内容区最左边，宽屏下和居中的卡片完全脱节。
fn footnote(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    let avail = ui.available_width();
    let w = PANE_W.min(avail);
    let pad = ((avail - w) * 0.5).max(0.0);
    let color = t.sub.gamma_multiply(0.8);
    let gal = ui.painter().layout(
        text.to_string(),
        FontId::proportional(11.0),
        color,
        (w - 8.0).max(60.0),
    );
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, gal.size().y + 2.0), Sense::hover());
    ui.painter()
        .galley(egui::pos2(rect.left() + pad + 4.0, rect.top()), gal, color);
}

/// 小节标题：卡片上方的小字，左边缘和卡片文字对齐。
fn caption(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    let avail = ui.available_width();
    let w = PANE_W.min(avail);
    let pad = ((avail - w) * 0.5).max(0.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, 22.0), Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left() + pad + 4.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(11.5),
        t.sub,
    );
}

/// 一组「标签 / 数值 / 横条」行，排在一张圆角卡片里。
///
/// 用横条而不是表格：分布类数据看的是形状（哪年多、谁是主力），
/// 数字放右边就够了，再加一列百分比反而更难扫。
fn bar_card(ui: &mut egui::Ui, t: &Tokens, rows: &[(String, String, f32)]) {
    if rows.is_empty() {
        return;
    }
    let avail = ui.available_width();
    let w = PANE_W.min(avail);
    let h = rows.len() as f32 * BAR_ROW + 8.0;
    // 与 `card_group` 一致：先按整行宽度占位撑住滚动区，再把卡片画在正中
    let (band, _) = ui.allocate_exact_size(Vec2::new(avail, h), Sense::hover());
    let card = Rect::from_min_size(
        egui::pos2(band.left() + (avail - w) * 0.5, band.top()),
        Vec2::new(w, h),
    );
    let p = ui.painter();
    p.rect_filled(card, CornerRadius::same(18), t.card);
    if !t.dark {
        p.rect_stroke(
            card,
            CornerRadius::same(18),
            Stroke::new(1.0_f32, t.border),
            egui::epaint::StrokeKind::Inside,
        );
    }

    let x = card.left() + 16.0;
    let inner = w - 32.0;
    for (i, (label, value, ratio)) in rows.iter().enumerate() {
        let top = card.top() + 4.0 + i as f32 * BAR_ROW;
        let vg = p.layout_no_wrap(value.clone(), FontId::proportional(12.0), t.sub);
        let vw = vg.size().x;
        p.galley(
            egui::pos2(x + inner - vw, top + 8.0),
            vg,
            t.sub,
        );
        p.text(
            egui::pos2(x, top + 8.0),
            egui::Align2::LEFT_TOP,
            clip(label, inner - vw - 10.0),
            FontId::proportional(12.5),
            t.text,
        );

        let bar = Rect::from_min_size(egui::pos2(x, top + 28.0), Vec2::new(inner, 5.0));
        p.rect_filled(bar, CornerRadius::same(3), t.muted);
        let r = ratio.clamp(0.0, 1.0);
        if r > 0.0 {
            // 最小 4pt：1 条的那一年也得看得见，否则像没画
            let fw = (inner * r).max(4.0);
            p.rect_filled(
                Rect::from_min_size(bar.min, Vec2::new(fw, 5.0)),
                CornerRadius::same(3),
                t.accent.gamma_multiply(0.85),
            );
        }
    }
}
