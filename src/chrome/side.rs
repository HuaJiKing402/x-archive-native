//! 宽屏左侧栏：筛选、作者、统计。

use crate::app::NativeApp;
use crate::prelude::*;

impl NativeApp {
    pub(crate) fn side_bar(&mut self, ctx: &egui::Context, t: &Tokens) {
        egui::SidePanel::left("side")
            .exact_width(196.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(t.bg)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                ui.add_space(4.0);
                for f in [Filter::All, Filter::Pending, Filter::Archived, Filter::Gone] {
                    let selected = self.st.filter == f;
                    let label = format!("{}  {}", f.label(), self.st.count_of(f));
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                    let fill = if selected {
                        t.accent.gamma_multiply(if t.dark { 0.22 } else { 0.10 })
                    } else if resp.hovered() {
                        t.muted
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(8), fill);
                    ui.painter().text(
                        egui::pos2(rect.left() + 10.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(13.5),
                        if selected { t.accent } else { t.text },
                    );
                    if resp.clicked() {
                        self.st.filter = f;
                        self.st.selected = None;
                    }
                }

                ui.add_space(14.0);
                ui.label(RichText::new("作者").size(11.5).color(t.sub));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for a in self.st.authors.iter().take(200) {
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 26.0),
                                Sense::click(),
                            );
                            if resp.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(6),
                                    t.muted,
                                );
                            }
                            ui.painter().text(
                                egui::pos2(rect.left() + 8.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                format!("@{}", a.sn),
                                FontId::proportional(12.0),
                                t.text,
                            );
                            ui.painter().text(
                                egui::pos2(rect.right() - 8.0, rect.center().y),
                                egui::Align2::RIGHT_CENTER,
                                a.count.to_string(),
                                FontId::proportional(11.0),
                                t.sub,
                            );
                            if resp.clicked() {
                                self.st.q = a.sn.clone();
                            }
                        }
                    });
            });
    }
}
