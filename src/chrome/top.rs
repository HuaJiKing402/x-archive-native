//! 顶栏与筛选：标题行、搜索胶囊、标题下方那一排筛选 chip（桌面与手机共用）。

use crate::app::NativeApp;
use crate::prelude::*;
use crate::views::back_button;

impl NativeApp {
    pub(crate) fn top_bar(&mut self, ctx: &egui::Context, t: &Tokens, compact: bool) {
        // Android 的窗口是 edge-to-edge，状态栏压在界面上；桌面恒为 0。
        let pad = self.insets.0.max(0.0).round() as i8;
        let base = if compact { 56.0 } else { 64.0 };
        let height = base + pad as f32;
        let vpad = if compact { 6 } else { 12 };
        egui::TopBottomPanel::top("top")
            .exact_height(height)
            // 关掉面板自带的分隔线：它用 faint_bg_color 画一条 1px 亮线，
            // 在深色主题里非常显眼（标题栏下、筛选栏下各一条），而我们靠留白分隔就够了
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE.fill(t.bg).inner_margin(egui::Margin {
                    left: if compact { 10 } else { 18 },
                    right: if compact { 10 } else { 18 },
                    top: vpad + pad,
                    bottom: vpad,
                }),
            )
            .show(ctx, |ui| {
                // horizontal_centered：内容在工具栏高度内垂直居中，
                // 否则标题（17pt）会被顶到上边、跟 36pt 的搜索框错开。
                ui.horizontal_centered(|ui| {
                    if compact {
                        if let Page::Detail(idx) = self.st.page {
                            if back_button(ui, t, None) {
                                self.st.page = self.st.detail_from;
                            }
                            let name = self
                                .st
                                .rows
                                .get(idx)
                                .map(|r| r.name.as_str())
                                .unwrap_or("详情");
                            ui.label(RichText::new(name).size(15.0).color(t.text).strong());
                            return;
                        }
                        // 关于 / 统计 / 导入是设置的子页：左上角给个返回，退一步回设置
                        if matches!(
                            self.st.page,
                            Page::About | Page::Import | Page::Export | Page::Stats
                        ) {
                            if back_button(ui, t, None) {
                                self.st.page = Page::Settings;
                            }
                            ui.label(
                                RichText::new(self.st.page.title())
                                    .size(17.0)
                                    .color(t.text)
                                    .strong(),
                            );
                            return;
                        }
                        // 作者 / 设置页没有搜索的意义：标题直接换成栏目名
                        if !matches!(self.st.page, Page::Library | Page::Detail(_)) {
                            ui.label(
                                RichText::new(self.st.page.title())
                                    .size(17.0)
                                    .color(t.text)
                                    .strong(),
                            );
                            return;
                        }
                        ui.label(RichText::new("X 点赞存档").size(17.0).color(t.text).strong());
                        ui.add_space(10.0);
                        let w = (ui.available_width() - 8.0).max(100.0);
                        self.search_box(ui, t, w, 36.0);
                        return;
                    }

                    // 宽屏的关于 / 统计 / 导入页：同样给一个返回，别逼用户去猜 Esc
                    if matches!(
                        self.st.page,
                        Page::About | Page::Import | Page::Export | Page::Stats
                    ) {
                        if back_button(ui, t, Some("设置")) {
                            self.st.page = Page::Settings;
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(self.st.page.title())
                                .size(20.0)
                                .color(t.text)
                                .strong(),
                        );
                        return;
                    }

                    // 推荐页不参与搜索：这里是「按兴趣排的候选」，输入框放上去
                    // 会让人以为输入的字能筛推荐，其实筛的是列表。
                    // 宽屏从推荐点开的详情左侧仍是推荐页，标题也跟着保持「推荐」。
                    if self.st.recs_in_view(!compact) {
                        ui.label(RichText::new("推荐").size(20.0).color(t.text).strong());
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("{} 条", self.st.rec.picks.len()))
                                .size(12.0)
                                .color(t.sub),
                        );
                        return;
                    }

                    ui.label(RichText::new("X 点赞存档").size(20.0).color(t.text).strong());
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("{} 条", self.st.counts[0]))
                            .size(12.0)
                            .color(t.sub),
                    );
                    ui.add_space(18.0);
                    self.search_box(ui, t, 260.0, 32.0);

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(n) = &self.st.notice {
                            ui.label(RichText::new(n).size(11.5).color(t.warn));
                        }
                        ui.label(
                            RichText::new(short_path(&self.st.root))
                                .size(11.0)
                                .color(t.sub)
                                .monospace(),
                        );
                    });
                });
            });
    }

    /// 搜索框：全圆角胶囊 + 左侧手画放大镜 + 无边框输入。
    /// 参照系统设置那个搜索条（去掉右侧语音图标——我们用不上语音输入）。
    pub(crate) fn search_box(&mut self, ui: &mut egui::Ui, t: &Tokens, w: f32, h: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
        let p = ui.painter();
        let r = CornerRadius::same((h * 0.5) as u8);
        let (fill, edge) = if t.dark {
            (
                Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(0, 0, 0, 12),
                Color32::from_rgba_unmultiplied(0, 0, 0, 18),
            )
        };
        p.rect_filled(rect, r, fill);
        p.rect_stroke(
            rect,
            r,
            Stroke::new(1.0_f32, edge),
            egui::epaint::StrokeKind::Inside,
        );
        // 放大镜：图标字体，和设置页、按钮里的图标同一套笔画
        p.text(
            egui::pos2(rect.left() + 17.0, rect.center().y),
            egui::Align2::CENTER_CENTER,
            egui_phosphor::regular::MAGNIFYING_GLASS,
            FontId::proportional(15.0),
            t.sub,
        );

        let field = Rect::from_min_max(
            egui::pos2(rect.left() + 30.0, rect.top() + 2.0),
            egui::pos2(rect.right() - 10.0, rect.bottom() - 2.0),
        );
        let resp = ui
            .scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
                ui.add_sized(
                    field.size(),
                    egui::TextEdit::singleline(&mut self.st.q)
                        .hint_text("搜索帖子、作者、ID")
                        .frame(false)
                        .font(FontId::proportional(13.5))
                        // 单行输入框默认贴顶，胶囊里会显得偏高，显式居中
                        .vertical_align(Align::Center)
                        .margin(Vec2::ZERO),
                )
            })
            .inner;
        resp.highlight();
    }

    /// 标题下方那一排筛选胶囊（参照图中的毛玻璃 chip）：全圆角、极淡描边、
    /// 半透明底，横向可滑。选中项提亮并加深底色。
    pub(crate) fn chips_row(&mut self, ctx: &egui::Context, t: &Tokens) {
        egui::TopBottomPanel::top("chips")
            .exact_height(46.0)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(t.bg).inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 2,
                bottom: 8,
            }))
            .show(ctx, |ui| {
                egui::ScrollArea::horizontal()
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                    )
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for f in [
                                Filter::All,
                                Filter::Pending,
                                Filter::Archived,
                                Filter::Gone,
                            ] {
                                let selected = self.st.filter == f;
                                let color = if selected { t.text } else { t.sub };
                                // 计数做成小角标跟在标签右上（参考图里「计算器」就带一个小 0），
                                // 比「标签 数字」平铺省一半宽度——真库计数是四位数，
                                // 平铺时第四个胶囊会被推出屏幕外。
                                let gal = ui.painter().layout_no_wrap(
                                    f.label().to_string(),
                                    FontId::proportional(13.0),
                                    color,
                                );
                                let dim = t.sub.gamma_multiply(0.7);
                                let cgal = ui.painter().layout_no_wrap(
                                    self.st.count_of(f).to_string(),
                                    FontId::proportional(9.5),
                                    dim,
                                );
                                let (gw, gh) = (gal.size().x, gal.size().y);
                                let (cw, chh) = (cgal.size().x, cgal.size().y);
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(gw + cw + 25.0, 34.0),
                                    Sense::click(),
                                );
                                let p = ui.painter();
                                let r = CornerRadius::same(17);
                                let (fill, edge) = if t.dark {
                                    (
                                        Color32::from_rgba_unmultiplied(
                                            255,
                                            255,
                                            255,
                                            if selected { 40 } else { 11 },
                                        ),
                                        Color32::from_rgba_unmultiplied(
                                            255,
                                            255,
                                            255,
                                            if selected { 66 } else { 22 },
                                        ),
                                    )
                                } else {
                                    (
                                        Color32::from_rgba_unmultiplied(
                                            255,
                                            255,
                                            255,
                                            if selected { 252 } else { 224 },
                                        ),
                                        Color32::from_rgba_unmultiplied(
                                            0,
                                            0,
                                            0,
                                            if selected { 28 } else { 16 },
                                        ),
                                    )
                                };
                                p.rect_filled(rect, r, fill);
                                p.rect_stroke(
                                    rect,
                                    r,
                                    Stroke::new(1.0_f32, edge),
                                    egui::epaint::StrokeKind::Inside,
                                );
                                // 标签 + 角标组成一组，整体在胶囊里居中
                                let total_w = gw + 3.0 + cw;
                                let left = rect.center().x - total_w * 0.5;
                                let cy = rect.center().y;
                                p.galley(
                                    egui::pos2(left, cy - gh * 0.5),
                                    gal,
                                    color,
                                );
                                p.galley(
                                    egui::pos2(left + gw + 3.0, cy - 7.0 - chh * 0.5),
                                    cgal,
                                    dim,
                                );
                                if resp.clicked() {
                                    self.st.filter = f;
                                    self.st.selected = None;
                                }
                            }
                        });
                    });
            });
    }
}
