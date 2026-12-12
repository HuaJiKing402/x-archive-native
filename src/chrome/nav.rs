//! 底部悬浮胶囊导航：列表 / 推荐 / 下载 / 作者 / 设置，浮在内容之上、不占布局。

use crate::app::NativeApp;
use crate::prelude::*;

impl NativeApp {
    /// 悬浮胶囊导航：列表 / 推荐 / 下载 / 作者 / 设置。
    ///
    /// 宽度固定（有上限），在**内容区**居中，不随窗口变宽而拉长——宽屏下一排拉满会很难看。
    /// 浮在内容之上且留白，卡片从它下面滚过去；egui 没有背景模糊，用高不透明度 +
    /// 一道极淡描边 + 三层柔和投影去近似磨砂。选中项提亮并带短下划线，
    /// 列表有未下载积压时点红点。
    pub(crate) fn bottom_nav(&mut self, ctx: &egui::Context, t: &Tokens, content: egui::Rect) {
        let h = 54.0;
        // 360 是上限：手机上（内容区约 370）自然收窄，宽屏就停在 360 居中
        let w = (content.width() - 24.0).clamp(220.0, 360.0);
        let lift = 10.0; // 与手势条 / 屏幕底边的间距
        let y = content.bottom() - self.insets.1.max(0.0) - lift - h;
        let x = content.center().x - w * 0.5;

        // 半透明：底下的卡片要能隐约透出来，才像玻璃。太浓会变成一块实心黑条，
        // 太淡又会把图像透成杂乱色块——200/255 是这块屏幕上试出来比较稳的档位。
        let fill = if t.dark {
            Color32::from_rgba_unmultiplied(28, 28, 32, 200)
        } else {
            Color32::from_rgba_unmultiplied(252, 252, 254, 226)
        };
        // 描边很淡就好：手机上 1 个逻辑像素会变成 3~4 个物理像素，
        // alpha 高了整条上边会泛白，看起来像渲染出错。
        let edge = if t.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 16)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 18)
        };
        let radius = CornerRadius::same((h * 0.5) as u8);
        let tabs = [
            Page::Library,
            Page::Recs,
            Page::Downloads,
            Page::Authors,
            Page::Settings,
        ];
        let cur = self.st.page;

        egui::Area::new(egui::Id::new("bottom_nav"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(x, y))
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                let p = ui.painter();

                // 三层外扩的半透明圆角当投影：比单层描边更像「浮起来」
                for i in 0..3 {
                    let k = i as f32;
                    p.rect_filled(
                        rect.expand(1.0 + k * 2.5)
                            .translate(Vec2::new(0.0, 2.0 + k * 2.0)),
                        CornerRadius::same((h * 0.5 + 1.0 + k * 2.5) as u8),
                        Color32::from_rgba_unmultiplied(0, 0, 0, 16 - i * 5),
                    );
                }
                p.rect_filled(rect, radius, fill);
                p.rect_stroke(
                    rect,
                    radius,
                    Stroke::new(1.0_f32, edge),
                    egui::epaint::StrokeKind::Inside,
                );
                // 顶上那道 1px 高光去掉了：手机上这层是 3~4 个物理像素，
                // 亮白的一条边非常扎眼，比磨砂感更像是渲染出错。

                let cell_w = w / tabs.len() as f32;
                for (i, page) in tabs.iter().enumerate() {
                    // 详情算在它的来路下（列表或推荐），子页算在「设置」下
                    let selected = match page {
                        Page::Library => {
                            matches!(cur, Page::Library)
                                || (matches!(cur, Page::Detail(_))
                                    && self.st.detail_from != Page::Recs)
                        }
                        Page::Recs => {
                            cur == Page::Recs
                                || (matches!(cur, Page::Detail(_))
                                    && self.st.detail_from == Page::Recs)
                        }
                        Page::Settings => matches!(
                            cur,
                            Page::Settings | Page::About | Page::Import | Page::Export | Page::Stats
                        ),
                        other => *other == cur,
                    };
                    let cell = Rect::from_min_size(
                        egui::pos2(rect.left() + cell_w * i as f32, rect.top()),
                        Vec2::new(cell_w, h),
                    );
                    let resp = ui.interact(cell, egui::Id::new(("nav", i)), Sense::click());
                    let color = if selected { t.text } else { t.sub };
                    let gal = p.layout_no_wrap(
                        page.tab_label().to_string(),
                        FontId::proportional(if selected { 15.5 } else { 15.0 }),
                        color,
                    );
                    let (gw, gh) = (gal.size().x, gal.size().y);
                    let cy = cell.center().y - 2.0;
                    p.galley(
                        egui::pos2(cell.center().x - gw * 0.5, cy - gh * 0.5),
                        gal,
                        color,
                    );

                    if selected {
                        p.rect_filled(
                            Rect::from_center_size(
                                egui::pos2(cell.center().x, cell.bottom() - 9.0),
                                Vec2::new(16.0, 2.5),
                            ),
                            CornerRadius::same(2),
                            t.accent,
                        );
                    }
                    // 列表有未下载积压 → 红点；下载页有正在跑的任务 → 也点一下。
                    // 当前就停在这一页时不点：已经在看着它了，红点只会干扰。
                    let live = self.live_jobs() > 0;
                    let dot = (*page == Page::Library && self.st.counts[1] > 0)
                        || (*page == Page::Downloads && live);
                    if dot && !selected {
                        let dot = egui::pos2(cell.center().x + gw * 0.5 + 4.0, cy - 12.0);
                        p.circle_filled(dot, 4.5, fill);
                        p.circle_filled(dot, 3.0, Color32::from_rgb(0xFF, 0x3B, 0x30));
                    }

                    if resp.clicked() {
                        self.st.page = *page;
                    }
                }
            });
    }
}
