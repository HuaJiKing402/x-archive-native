//! 下载页：队列行、状态胶囊、失败原因。

use crate::prelude::*;
use super::widgets::*;

pub enum DlAction {
    /// 把当前所有「未下载」的帖子排进队列
    EnqueuePending,
    /// 取消全部排队中 / 下载中的任务
    CancelAll,
}

/// 下载页：队列行（状态、进度、失败原因）+ 整批入队 / 取消。
pub fn downloads_page(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    jobs: &[xarch::queue::Job],
    bottom_pad: f32,
) -> Option<DlAction> {
    let mut act = None;
    let pending = st.rows.iter().filter(|r| r.downloadable()).count();
    let live = jobs
        .iter()
        .filter(|j| j.status == xarch::queue::QUEUED || j.status == xarch::queue::RUNNING)
        .count();
    let failed = jobs
        .iter()
        .filter(|j| j.status == xarch::queue::ERROR || j.status == xarch::queue::PARTIAL)
        .count();

    egui::ScrollArea::vertical()
        .id_salt("downloads")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let label = format!("下载未存档 · {pending}");
                if button_sized(ui, t, &label, Btn::Primary, pending > 0, None, CONTROL_H) {
                    act = Some(DlAction::EnqueuePending);
                }
                if button_inline(ui, t, "取消全部", Btn::Secondary, live > 0) {
                    act = Some(DlAction::CancelAll);
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("排队/下载 {live} · 失败 {failed}"))
                        .size(11.0)
                        .color(t.sub),
                );
            });
            ui.add_space(10.0);

            if jobs.is_empty() {
                let rect = ui.available_rect_before_wrap();
                let c = rect.center() - Vec2::new(0.0, 40.0);
                let p = ui.painter();
                p.text(
                    c - Vec2::new(0.0, 10.0),
                    egui::Align2::CENTER_CENTER,
                    "下载队列是空的",
                    egui::FontId::proportional(15.0),
                    t.sub,
                );
                p.text(
                    c + Vec2::new(0.0, 14.0),
                    egui::Align2::CENTER_CENTER,
                    "点上面的按钮，把还没存档的帖子排进去",
                    egui::FontId::proportional(12.0),
                    t.sub.gamma_multiply(0.75),
                );
                return;
            }

            // 下载中 → 排队 → 部分 → 失败 → 已取消，按这个顺序排，正在跑的总在最上面
            let mut ordered: Vec<&xarch::queue::Job> = jobs.iter().collect();
            ordered.sort_by_key(|j| {
                (
                    rank(&j.status),
                    st.rows
                        .iter()
                        .position(|r| r.id == j.post_id)
                        .unwrap_or(usize::MAX),
                )
            });

            let w = ui.max_rect().width().min(ui.available_width());
            for job in ordered {
                let row = st.rows.iter().find(|r| r.id == job.post_id);
                let h = if job.error.is_empty() { 68.0 } else { 86.0 };
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, CornerRadius::same(14), t.card);

                // 状态胶囊
                let (label, color) = status_label(&job.status, t);
                let chip = Rect::from_center_size(
                    egui::pos2(rect.left() + 44.0, rect.center().y),
                    Vec2::new(52.0, 20.0),
                );
                p.rect_filled(chip, CornerRadius::same(10), color.gamma_multiply(0.18));
                p.text(
                    chip.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(10.5),
                    color,
                );

                let text_x = rect.left() + 80.0;
                let name = row.map(|r| r.name.as_str()).unwrap_or(&job.post_id);
                let prog = if job.total > 0 {
                    format!(" · {}/{}", job.done, job.total)
                } else {
                    String::new()
                };
                let line1 = format!("{name}{prog}");
                let top = if job.error.is_empty() {
                    rect.center().y - 9.0
                } else {
                    rect.top() + 16.0
                };
                p.text(
                    egui::pos2(text_x, top),
                    egui::Align2::LEFT_CENTER,
                    clip(&line1, (rect.width() - 150.0).max(60.0)),
                    egui::FontId::proportional(13.5),
                    t.text,
                );
                let snippet = row.map(|r| r.text.as_str()).unwrap_or("");
                p.text(
                    egui::pos2(text_x, top + 19.0),
                    egui::Align2::LEFT_CENTER,
                    clip(snippet, (rect.width() - 150.0).max(60.0)),
                    egui::FontId::proportional(11.5),
                    t.sub,
                );
                if !job.error.is_empty() {
                    p.text(
                        egui::pos2(text_x, top + 38.0),
                        egui::Align2::LEFT_CENTER,
                        clip(&job.error, (rect.width() - 110.0).max(60.0)),
                        egui::FontId::proportional(11.0),
                        Color32::from_rgb(0xF0, 0x6A, 0x5E),
                    );
                }
                if job.bytes > 0 {
                    p.text(
                        egui::pos2(rect.right() - 14.0, rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        fmt_bytes(job.bytes),
                        egui::FontId::proportional(11.0),
                        t.sub,
                    );
                }
                ui.add_space(8.0);
            }
            ui.add_space(bottom_pad + 8.0);
        });
    act
}

/// 排序权重：正在下载的排前面，失败的排后面。
fn rank(status: &str) -> u8 {
    match status {
        xarch::queue::RUNNING => 0,
        xarch::queue::QUEUED => 1,
        xarch::queue::PARTIAL => 2,
        xarch::queue::ERROR => 3,
        _ => 4,
    }
}

/// 状态胶囊的中文文案与颜色。
fn status_label(status: &str, t: &Tokens) -> (&'static str, Color32) {
    match status {
        xarch::queue::RUNNING => ("下载中", t.accent),
        xarch::queue::QUEUED => ("排队", t.sub),
        xarch::queue::PARTIAL => ("部分", Color32::from_rgb(0xE0, 0xA8, 0x3A)),
        xarch::queue::ERROR => ("失败", Color32::from_rgb(0xF0, 0x6A, 0x5E)),
        xarch::queue::CANCELLED => ("已取消", t.sub),
        _ => ("—", t.sub),
    }
}
