//! 作者页：一行一个作者，统计与排序 + 右侧字母索引。
//!
//! 数据与排序键都在 `state`（`Author` / `AuthorSort`），这里只负责版式：
//! 一张 PANE_W 的分组卡片，行内两行信息，右边一条吸边字母条。
//! 返回被点的 `screen_name`，由调用方决定跳转——视图层只收集意图。

use crate::prelude::*;
use std::collections::BTreeMap;
use super::detail::num;
use super::widgets::PANE_W;

/// 作者页：排序切换 + 字母索引，点一行回到列表并按该作者过滤。
pub fn authors_page(
    ui: &mut egui::Ui,
    st: &mut UiState,
    t: &Tokens,
    bottom_pad: f32,
) -> Option<String> {
    let avail = ui.max_rect().width().min(ui.available_width()).max(200.0);
    let pane = PANE_W.min(avail);
    // 字母条会占右侧一条窄带：下面排序胶囊、统计行、卡片都统一为它留出空间
    let idx_room = if st.authors.len() >= 3 { 18.0_f32 } else { 0.0 };
    let content_left = (avail - pane - idx_room) * 0.5;

    // 1) 排序段控：三档——字母 / 数量 / 点开（猜你想看的 affinity）
    let sorts = [
        (AuthorSort::Alpha, "字母"),
        (AuthorSort::Count, "数量"),
        (AuthorSort::Affinity, "点开"),
    ];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.add_space(content_left.max(0.0));
        for (by, label) in sorts {
            let w = (pane - 8.0) / 3.0;
            if sort_chip(ui, t, label, w, st.author_sort == by) {
                st.author_sort = by;
            }
        }
    });
    ui.add_space(8.0);

    // 2) 排序。每档都用 count 或 sn 做稳定的末级键，免得同值作者每次重排都乱跳。
    let mut list: Vec<&Author> = st.authors.iter().collect();
    let affinity = &st.rec.affinity;
    match st.author_sort {
        AuthorSort::Alpha => list.sort_by(|a, b| {
            initial_of(a)
                .cmp(&initial_of(b))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.sn.cmp(&b.sn))
        }),
        AuthorSort::Count => {
            list.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.sn.cmp(&b.sn)))
        }
        AuthorSort::Affinity => list.sort_by(|a, b| {
            let fa = affinity.get(&a.sn).copied().unwrap_or(0.0);
            let fb = affinity.get(&b.sn).copied().unwrap_or(0.0);
            fb.total_cmp(&fa)
                .then_with(|| b.count.cmp(&a.count))
                .then_with(|| a.sn.cmp(&b.sn))
        }),
    }

    // 3) 字母分组：按名字里第一个 A-Z 字母，中文/emoji 归 '#' 组。
    let mut bucket: BTreeMap<char, usize> = BTreeMap::new();
    for (i, a) in list.iter().enumerate() {
        bucket.entry(initial_of(a)).or_insert(i);
    }
    let letters: Vec<char> = bucket.keys().cloned().collect();

    // 点字母后把目标 offset 暂存到 ctx，下一帧 ScrollArea 创建时读出来跳过去。
    let jump_target = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new("authors-jump")));

    let mut picked = None;
    let mut jump_next: Option<f32> = None;
    let row_h = 56.0_f32;
    let top_gap = 6.0_f32;

    let mut area = egui::ScrollArea::vertical()
        .id_salt("authors")
        .auto_shrink([false, false]);
    if let Some(off) = jump_target {
        area = area.vertical_scroll_offset(off);
        ui.ctx().data_mut(|d| d.remove_temp::<f32>(egui::Id::new("authors-jump")));
    }

    area.show_viewport(ui, |ui, viewport| {
        ui.add_space(top_gap);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(content_left.max(0.0));
            let header = if st.author_sort == AuthorSort::Affinity && st.rec.affinity.values().all(|&v| v == 0.0) {
                "点开排序 · 还没点开过帖子，暂按数量".to_string()
            } else {
                format!("{} 位作者", list.len())
            };
            ui.label(RichText::new(header).size(12.0).color(t.sub));
        });
        ui.add_space(6.0);

        let total_h = list.len() as f32 * row_h;
        let (band, _) = ui.allocate_exact_size(Vec2::new(avail, total_h + 20.0), Sense::hover());
        // 卡片与上面的胶囊/统计行对齐，共用同一份 content_left
        let card_left = band.left() + content_left;
        let p = ui.painter();
        let card = Rect::from_min_size(egui::pos2(card_left, band.top()), Vec2::new(pane, total_h));
        p.rect_filled(card, CornerRadius::same(18), t.card);
        if !t.dark {
            p.rect_stroke(card, CornerRadius::same(18), Stroke::new(1.0_f32, t.border), egui::epaint::StrokeKind::Inside);
        }

        let top0 = band.top();
        let mut prev: Option<char> = None;
        for (i, a) in list.iter().enumerate() {
            let row = Rect::from_min_size(
                egui::pos2(card_left, top0 + i as f32 * row_h),
                Vec2::new(pane, row_h),
            );
            let ch = initial_of(a);
            if i > 0 && prev != Some(ch) {
                p.line_segment(
                    [egui::pos2(row.left() + 16.0, row.top()), egui::pos2(row.right() - 16.0, row.top())],
                    Stroke::new(1.0_f32, t.border.gamma_multiply(0.6)),
                );
            }
            prev = Some(ch);

            let resp = ui.interact(row, egui::Id::new(("author-row", &a.sn)), Sense::click());
            if resp.hovered() {
                p.rect_filled(row.shrink(1.0), CornerRadius::same(12), t.muted);
            }
            let aff = if st.author_sort == AuthorSort::Affinity {
                Some(affinity.get(&a.sn).copied().unwrap_or(0.0))
            } else {
                None
            };
            draw_row(p, row, a, aff, t);
            if resp.clicked() {
                picked = Some(a.sn.clone());
            }
        }

        // 4) 右侧字母索引：吸在内容右缘，点字母滚到该组第一行。
        if letters.len() >= 3 {
            // 字母条吸在「可视区」右缘，不是整张 740 行内容的中点——
            // 按内容高居中会把它推到几万像素之外，屏幕上一个字母都看不见。
            // 贴着卡片右缘的留白带走，宽屏下才会跟着居中版心，而不是飘到屏幕最右
            let idx_x = card_left + pane + idx_room * 0.5;
            let step = 13.0_f32;
            let bar_h = letters.len() as f32 * step;
            let bar_top = viewport.center().y - bar_h * 0.5;
            for (k, &ch) in letters.iter().enumerate() {
                let c = egui::pos2(idx_x, bar_top + k as f32 * step + step * 0.5);
                let hit = ui.interact(
                    Rect::from_center_size(c, Vec2::new(20.0, step)),
                    egui::Id::new(("author-letter", ch)),
                    Sense::click(),
                );
                p.text(
                    c,
                    egui::Align2::CENTER_CENTER,
                    ch.to_string(),
                    egui::FontId::proportional(10.0),
                    if hit.hovered() { t.text } else { t.sub.gamma_multiply(0.85) },
                );
                if hit.clicked() {
                    jump_next = Some(top0 - top_gap + bucket[&ch] as f32 * row_h);
                }
            }
        }
        ui.add_space(bottom_pad);
    });

    if let Some(off) = jump_next {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("authors-jump"), off));
    }
    picked
}

/// 字母首字母：A-Z 归一到大写，其它（中文/emoji/数字）都进 '#' 组。
fn initial_of(a: &Author) -> char {
    a.name
        .chars()
        .find(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('#')
}

/// 排序用的小胶囊：比 pill_tab 窄，选中态用 accent 淡底。
fn sort_chip(ui: &mut egui::Ui, t: &Tokens, label: &str, w: f32, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
    let p = ui.painter();
    let r = CornerRadius::same(16);
    let fill = if selected {
        t.accent.gamma_multiply(if t.dark { 0.30 } else { 0.16 })
    } else if t.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 11)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 224)
    };
    p.rect_filled(rect, r, fill);
    if !t.dark {
        p.rect_stroke(rect, r, Stroke::new(1.0_f32, t.border), egui::epaint::StrokeKind::Inside);
    }
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(12.0),
        if selected { t.accent } else { t.sub },
    );
    resp.clicked()
}

/// 一行：左头像（色相按 sn 哈希）+ 主行名字/@handle + 次行存档进度与互动 + 右计数与红点。
fn draw_row(p: &egui::Painter, row: Rect, a: &Author, aff: Option<f32>, t: &Tokens) {
    let cy = row.center().y;
    // 头像：色相按 sn 稳定散列，740 行扫起来比一水儿蓝更好区分
    let hue = (a.sn.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 36) as f32 / 36.0;
    let tint = hsla(hue, 0.55, 0.52);
    let center = egui::pos2(row.left() + 30.0, cy);
    p.circle_filled(center, 16.0, tint.gamma_multiply(if t.dark { 0.24 } else { 0.16 }));
    let initial = a
        .name
        .chars()
        .next()
        .or_else(|| a.sn.chars().next())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_string());
    p.text(center, egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(14.0), tint);

    let tx = row.left() + 56.0;
    // 主行：名字 + @handle，同一基线上前后排
    let name_gal = p.layout_no_wrap(a.name.clone(), egui::FontId::proportional(13.5), t.text);
    let name_w = name_gal.size().x.min(row.width() - 110.0);
    p.galley(egui::pos2(tx, cy - 16.0), name_gal, t.text);
    p.text(
        egui::pos2(tx + name_w + 6.0, cy - 8.0),
        egui::Align2::LEFT_CENTER,
        format!("@{}", a.sn),
        egui::FontId::proportional(10.5),
        t.sub,
    );

    // 次行：存档进度 · 喜欢 · 浏览 · 最近日期
    let recent = a.last_iso.get(5..10).unwrap_or("");
    let sub = match aff {
        Some(v) => format!(
            "点开 {} 次 · 已存 {}/{} · ♥ {}",
            v as u64, a.archived, a.count, num(a.fav_sum)
        ),
        None => format!(
            "已存 {}/{} · ♥ {} · ◉ {} · {}",
            a.archived, a.count, num(a.fav_sum), num(a.views_sum), recent,
        ),
    };
    p.text(
        egui::pos2(tx, cy + 10.0),
        egui::Align2::LEFT_CENTER,
        sub,
        egui::FontId::proportional(10.5),
        t.sub,
    );

    // 右侧：点开排序时显示点开次数（强调色，带单位），其它排序显示帖子数；失效的加红点
    let rx = row.right() - 30.0;
    if a.gone > 0 {
        p.circle_filled(egui::pos2(rx - 38.0, cy), 3.5, t.err);
    }
    match aff {
        Some(v) => {
            p.text(egui::pos2(rx, cy - 6.0), egui::Align2::RIGHT_CENTER, (v as u64).to_string(), egui::FontId::proportional(15.0), t.accent);
            p.text(egui::pos2(rx, cy + 9.0), egui::Align2::RIGHT_CENTER, "次点开", egui::FontId::proportional(9.0), t.sub);
        }
        None => {
            p.text(egui::pos2(rx, cy), egui::Align2::RIGHT_CENTER, a.count.to_string(), egui::FontId::proportional(14.0), t.text);
        }
    }
}

/// 由色相生成不透明色（egui 没有 HSL 构造器，手写一份简化 HSL→RGB）。
fn hsla(h: f32, s: f32, l: f32) -> Color32 {
    let (r, g, b) = if h < 1.0 / 6.0 {
        (1.0, h * 6.0, 0.0)
    } else if h < 2.0 / 6.0 {
        ((2.0 / 6.0 - h) * 6.0, 1.0, 0.0)
    } else if h < 3.0 / 6.0 {
        (0.0, 1.0, (h - 2.0 / 6.0) * 6.0)
    } else if h < 4.0 / 6.0 {
        (0.0, (3.0 / 6.0 - h) * 6.0, 1.0)
    } else if h < 5.0 / 6.0 {
        ((h - 4.0 / 6.0) * 6.0, 0.0, 1.0)
    } else {
        (1.0, 0.0, (1.0 - h) * 6.0)
    };
    Color32::from_rgb(
        ((l + (r - 0.5) * s).clamp(0.0, 1.0) * 255.0) as u8,
        ((l + (g - 0.5) * s).clamp(0.0, 1.0) * 255.0) as u8,
        ((l + (b - 0.5) * s).clamp(0.0, 1.0) * 255.0) as u8,
    )
}
