//! 推荐页：把「猜你想看」做成独立一屏，挂在列表旁边。
//!
//! 候选与打分在 `state::UiState::refresh_recs`，这里只负责摆版：
//! 顶部一行依据 + 「换一批」，下面是同一套瀑布流卡片（`list::grid`）。

use crate::prelude::*;
use super::list::grid;
use super::widgets::*;

/// 推荐页上的一次点击。
pub enum RecHit {
    Open(usize),
    Shuffle,
}

pub fn recs_page(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    thumbs: &mut Thumbs,
    bottom_pad: f32,
) -> Option<RecHit> {
    if st.rec.picks.is_empty() {
        empty(ui, t, st);
        return None;
    }

    // 头部：左边说清「凭什么」，右边换一批。固定在顶部不跟着滚——
    // 这页本来就是「一直翻到满意为止」，按钮得一直够得着。
    let mut hit = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            RichText::new(egui_phosphor::regular::SPARKLE)
                .size(13.0)
                .color(t.accent),
        );
        ui.label(RichText::new("猜你想看").size(15.0).color(t.text).strong());
        ui.label(RichText::new(why(st)).size(11.0).color(t.sub));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if button_inline(ui, t, "换一批", Btn::Secondary, true) {
                hit = Some(RecHit::Shuffle);
            }
        });
    });
    ui.add_space(8.0);

    if hit.is_some() {
        return hit;
    }
    let open = grid(ui, st, t, thumbs, &st.rec.picks, None, bottom_pad, "recs", None);
    open.map(RecHit::Open)
}

/// 一句推荐依据。没看过东西时换成引导语——冷启动时这句话就是全部的解释。
fn why(st: &UiState) -> String {
    let authors = st.rec.affinity.len();
    if authors == 0 {
        format!("{} 条 · 点开几条之后会更准", st.rec.picks.len())
    } else {
        format!("{} 条 · 按看过的 {authors} 位作者与热度", st.rec.picks.len())
    }
}

/// 空状态：三种原因要分开说——库是空的、一条都没存档、以及「都看过了」。
///
/// 第三种是「本来有得看，只是看完了」，前两种是「还没得看」，
/// 混成一句话会让用户去列表里翻，翻完发现还是空的。
fn empty(ui: &mut egui::Ui, t: &Tokens, st: &UiState) {
    let rect = ui.available_rect_before_wrap();
    let (msg, hint) = if st.rows.is_empty() {
        ("库里还没有帖子", "导入一份 X 点赞 JSON 后这里会有推荐")
    } else if !st.rows.iter().any(|r| r.archived()) {
        ("还没有已存档的帖子", "推荐只从已存档里挑，去「下载」下一批再回来")
    } else {
        ("这一轮都看过了", "去列表里随便翻翻，回来又是新的")
    };
    let c = rect.center();
    let p = ui.painter();
    p.text(
        c - Vec2::new(0.0, 8.0),
        egui::Align2::CENTER_CENTER,
        msg,
        FontId::proportional(15.0),
        t.sub,
    );
    p.text(
        c + Vec2::new(0.0, 16.0),
        egui::Align2::CENTER_CENTER,
        hint,
        FontId::proportional(12.0),
        t.sub.gamma_multiply(0.75),
    );
    ui.allocate_rect(rect, Sense::hover());
}
