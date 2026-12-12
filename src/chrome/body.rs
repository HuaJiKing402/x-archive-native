//! 内容区装配：按当前页面把活交给 `views`，再把意图交回 `app`。

use crate::app::NativeApp;
use crate::prelude::*;
use crate::views::{button, Btn};

impl NativeApp {
    pub(crate) fn body(&mut self, ctx: &egui::Context, t: &Tokens, compact: bool, bottom_pad: f32) {
        // 设置 / 关于是一屏分组列表（不是瀑布流），让内容直接止于导航上方，
        // 免得最后一张卡片永远被胶囊压住一角。
        let reserve = compact
            && matches!(
                self.st.page,
                Page::Settings
                    | Page::About
                    | Page::Stats
                    | Page::Downloads
                    | Page::Import
                    | Page::Export
            );
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(t.bg)
                    .inner_margin(egui::Margin {
                        left: if compact { 10 } else { 18 },
                        right: if compact { 10 } else { 18 },
                        top: 0,
                        bottom: if compact { 6 } else { 18 } + if reserve { 84 } else { 0 },
                    }),
            )
            .show(ctx, |ui| {
                // 窄屏的详情是整页；宽屏的详情挂在右侧面板，列表保持可见
                if compact {
                    if let Page::Detail(idx) = self.st.page {
                        let hit = match self.st.rows.get(idx) {
                            Some(row) => views::detail_content(
                                ui,
                                row,
                                t,
                                &mut self.thumbs,
                                self.scroll_to,
                            )
                            .map(|i| (row.id.clone(), i, row.dl)),
                            None => None,
                        };
                        if let Some((id, i, dl)) = hit {
                            self.open_video(&id, i, dl);
                        }
                        return;
                    }
                }
                // 三个根页面各自占满内容区，互不叠加
                match self.st.page {
                    Page::Authors => {
                        if let Some(sn) = views::authors_page(ui, &mut self.st, t, bottom_pad) {
                            // 点作者 = 回到列表并按他过滤，和侧栏「作者」的行为一致
                            self.st.observe_author(&sn);
                            self.st.q = sn;
                            self.st.filter = Filter::All;
                            self.st.page = Page::Library;
                        }
                        return;
                    }
                    Page::Downloads => {
                        if let Some(act) =
                            views::downloads_page(ui, &self.st, t, &self.jobs, bottom_pad)
                        {
                            match act {
                                views::DlAction::EnqueuePending => {
                                    let ids: Vec<String> = self
                                        .st
                                        .rows
                                        .iter()
                                        .filter(|r| r.downloadable())
                                        .map(|r| r.id.clone())
                                        .collect();
                                    let n = self.core.queue.enqueue(&ids);
                                    xarch::util::log(&format!("加入下载队列：{n} 条"));
                                }
                                views::DlAction::CancelAll => {
                                    let n = self.core.queue.cancel(None);
                                    xarch::util::log(&format!("取消下载任务：{n} 条"));
                                }
                            }
                            ctx.request_repaint();
                        }
                        return;
                    }
                    Page::Import => {
                        if let Some(a) = views::import_page(ui, t, &mut self.import, bottom_pad) {
                            match a {
                                views::ImportAction::PickFile => self.pick_import_file(),
                                views::ImportAction::PickArchive => self.pick_archive_file(),
                                views::ImportAction::ReadArchive => {
                                    let path = self.import.archive_path.clone();
                                    let pw = self.import.archive_password.clone();
                                    self.start_read_archive(path, pw);
                                }
                                views::ImportAction::ReadPath => {
                                    let path = self.import.path.clone();
                                    self.start_read_path(path);
                                }
                                views::ImportAction::ReadText => self.start_read_text(),
                                views::ImportAction::StartFetch => self.start_fetch(),
                                views::ImportAction::Confirm => self.confirm_import(),
                                views::ImportAction::Reset => {
                                    self.import.reset();
                                    if let Ok(mut s) = self.core.sync.lock() {
                                        *s = xarch::xapi::Sync::default();
                                    }
                                }
                                views::ImportAction::GoDownloads => {
                                    self.st.page = Page::Downloads;
                                }
                            }
                            ctx.request_repaint();
                        }
                        return;
                    }
                    Page::Export => {
                        if let Some(a) = views::export_page(ui, t, &mut self.export, &self.st, bottom_pad)
                        {
                            match a {
                                views::ExportAction::StartJson => self.pick_export_target(true),
                                views::ExportAction::StartXarc => self.pick_export_target(false),
                                views::ExportAction::Cancel => {
                                    self.export.cancel.store(true, std::sync::atomic::Ordering::Relaxed)
                                }
                                views::ExportAction::Reset => self.export.reset(),
                            }
                            ctx.request_repaint();
                        }
                        return;
                    }
                    Page::Settings => {
                        if let Some(next) =
                            views::settings_page(ui, &self.st, t, bottom_pad)
                        {
                            self.st.page = next;
                        }
                        return;
                    }
                    Page::About => {
                        views::about_page(ui, &self.st, t, bottom_pad, self.thumbs.ready_count());
                        return;
                    }
                    Page::Stats => {
                        views::stats_page(ui, &self.st, t, bottom_pad);
                        return;
                    }
                    Page::Recs => {
                        // 候选是惰性算的：只有「看过的帖子变了」或「库重读过」才算一次
                        self.st.refresh_recs();
                        let hit = views::recs_page(ui, &self.st, t, &mut self.thumbs, bottom_pad);
                        match hit {
                            Some(views::RecHit::Open(i)) => {
                                self.st.observe(i);
                                self.st.detail_from = Page::Recs;
                                self.st.selected = Some(i);
                                self.st.page = Page::Detail(i);
                            }
                            Some(views::RecHit::Shuffle) => {
                                self.st.shuffle_recs();
                                ctx.request_repaint();
                            }
                            None => {}
                        }
                        return;
                    }
                    _ => {}
                }
                // 「已失效」这档给一条说明：判定依据是 404，早先按 403 误标的能在这里救回来
                if self.st.filter == Filter::Gone {
                    let n = self.st.count_of(Filter::Gone);
                    if n > 0 && views::gone_banner(ui, t, n) {
                        self.recheck_gone();
                        return;
                    }
                }
                let clicked =
                    views::masonry(ui, &self.st, t, &mut self.thumbs, self.scroll_to, bottom_pad);
                if let Some(i) = clicked {
                    self.st.observe(i);
                    self.st.detail_from = Page::Library;
                    self.st.selected = Some(i);
                    self.st.page = Page::Detail(i);
                }
            });
    }

    /// 宽屏详情：右侧 380pt 面板，顶部有关闭。与窄屏整页共用同一份内容。
    pub(crate) fn detail_side(&mut self, ctx: &egui::Context, t: &Tokens) {
        let Page::Detail(idx) = self.st.page else {
            return;
        };
        let Some(row) = self.st.rows.get(idx) else {
            return;
        };
        let mut hit: Option<(String, usize, usize)> = None;
        egui::SidePanel::right("detail")
            .exact_width(380.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(t.bg)
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("详情").size(12.0).color(t.sub));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, t, "关闭", Btn::Ghost, true) {
                            // 回「来路」：从推荐点开的就退回推荐页
                            self.st.page = self.st.detail_from;
                        }
                    });
                });
                ui.add_space(8.0);
                if let Some(i) = views::detail_content(ui, row, t, &mut self.thumbs, self.scroll_to) {
                    hit = Some((row.id.clone(), i, row.dl));
                }
            });
        if let Some((id, i, dl)) = hit {
            self.open_video(&id, i, dl);
        }
    }
}
