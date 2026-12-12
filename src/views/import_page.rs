//! 导入页：JSON / cURL / 归档三条来源，预览确认与结果。

use crate::prelude::*;
use super::widgets::*;

pub enum ImportAction {
    /// 打开系统文件对话框（桌面）或 SAF（Android）
    PickFile,
    /// 选择 .xarc 归档
    PickArchive,
    /// 读取 `ImportUi.path` 指向的 JSON
    ReadPath,
    /// 读取 `ImportUi.archive_path` 指向的归档
    ReadArchive,
    /// 读取 `ImportUi.text` 里粘贴的 JSON
    ReadText,
    /// 解析 `ImportUi.curl` 并开始抓取
    StartFetch,
    /// 确认写库
    Confirm,
    /// 清空状态重来
    Reset,
    /// 导入完成后跳下载页
    GoDownloads,
}

/// 导入页：JSON 文件 / cURL 抓取 / xarc 归档三条来源，共用预览确认与结果。
pub fn import_page(
    ui: &mut egui::Ui,
    t: &Tokens,
    imp: &mut ImportUi,
    bottom_pad: f32,
) -> Option<ImportAction> {
    let mut act = None;
    egui::ScrollArea::vertical()
        .id_salt("import")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            centered_column(ui, |ui| {
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    if pill_tab(ui, t, "imp-file", "JSON 文件", imp.source == ImportSource::File) {
                        imp.source = ImportSource::File;
                    }
                    if pill_tab(ui, t, "imp-curl", "cURL 抓取", imp.source == ImportSource::Curl) {
                        imp.source = ImportSource::Curl;
                    }
                    if pill_tab(
                        ui,
                        t,
                        "imp-archive",
                        "归档文件",
                        imp.source == ImportSource::Archive,
                    ) {
                        imp.source = ImportSource::Archive;
                    }
                });
                ui.add_space(12.0);

                match imp.source {
                    ImportSource::File => {
                        if button(ui, t, "选择 JSON 文件", Btn::Secondary, true) {
                            act = Some(ImportAction::PickFile);
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let bw = 72.0;
                            ui.add_sized(
                                [ui.available_width() - bw - 8.0, CONTROL_H],
                                egui::TextEdit::singleline(&mut imp.path)
                                    .hint_text("或输入 JSON 路径")
                                    .vertical_align(Align::Center),
                            );
                            let ready = !imp.path.trim().is_empty();
                            if button_inline(ui, t, "读取", Btn::Secondary, ready) {
                                act = Some(ImportAction::ReadPath);
                            }
                        });
                        ui.add_space(12.0);

                        if !imp.candidates.is_empty() {
                            ui.label(RichText::new("最近的文件").size(11.5).color(t.sub));
                            ui.add_space(4.0);
                            let w = ui.max_rect().width().min(ui.available_width());
                            for c in &imp.candidates {
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(w, 42.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter()
                                        .rect_filled(rect, CornerRadius::same(10), t.muted);
                                }
                                let p = ui.painter();
                                p.text(
                                    egui::pos2(rect.left() + 12.0, rect.center().y - 8.0),
                                    egui::Align2::LEFT_CENTER,
                                    clip(&c.name, rect.width() - 110.0),
                                    egui::FontId::proportional(13.0),
                                    t.text,
                                );
                                p.text(
                                    egui::pos2(rect.left() + 12.0, rect.center().y + 9.0),
                                    egui::Align2::LEFT_CENTER,
                                    format!("{} · {}", fmt_bytes(c.size), c.modified),
                                    egui::FontId::proportional(10.5),
                                    t.sub,
                                );
                                if resp.clicked() {
                                    imp.path = c.path.clone();
                                    act = Some(ImportAction::ReadPath);
                                }
                            }
                            ui.add_space(12.0);
                        }

                        ui.label(RichText::new("或直接粘贴 JSON").size(11.5).color(t.sub));
                        ui.add_space(4.0);
                        ui.add_sized(
                            [ui.available_width(), 84.0],
                            egui::TextEdit::multiline(&mut imp.text)
                                .hint_text("把 likes JSON 粘到这里（小文件兜底）")
                                .desired_rows(3),
                        );
                        ui.add_space(6.0);
                        let ready = !imp.text.trim().is_empty();
                        if button(ui, t, "读取粘贴内容", Btn::Primary, ready) {
                            act = Some(ImportAction::ReadText);
                        }
                    }
                    ImportSource::Curl => {
                        ui.label(
                            RichText::new("粘贴浏览器开发者工具里复制的 cURL（含令牌）")
                                .size(11.5)
                                .color(t.sub),
                        );
                        ui.add_space(4.0);
                        ui.add_sized(
                            [ui.available_width(), 120.0],
                            egui::TextEdit::multiline(&mut imp.curl)
                                .hint_text("curl 'https://x.com/...' -H 'authorization: ...'")
                                .desired_rows(5),
                        );
                        ui.add_space(6.0);
                        let ready = !imp.curl.trim().is_empty();
                        if button(ui, t, "开始抓取", Btn::Primary, ready) {
                            act = Some(ImportAction::StartFetch);
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("解析成功后输入框会立刻清空；令牌不会写入配置或日志")
                                .size(11.0)
                                .color(t.sub.gamma_multiply(0.8)),
                        );
                    }
                    ImportSource::Archive => {
                        if button(ui, t, "选择 .xarc 文件", Btn::Secondary, true) {
                            act = Some(ImportAction::PickArchive);
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let bw = 72.0;
                            ui.add_sized(
                                [ui.available_width() - bw - 8.0, CONTROL_H],
                                egui::TextEdit::singleline(&mut imp.archive_path)
                                    .hint_text("或输入归档路径")
                                    .vertical_align(Align::Center),
                            );
                            let ready = !imp.archive_path.trim().is_empty();
                            if button_inline(ui, t, "读取", Btn::Secondary, ready) {
                                act = Some(ImportAction::ReadArchive);
                            }
                        });
                        ui.add_space(6.0);
                        ui.add_sized(
                            [ui.available_width(), CONTROL_H],
                            egui::TextEdit::singleline(&mut imp.archive_password)
                                .hint_text("归档密码（未加密留空）")
                                .password(true)
                                .vertical_align(Align::Center),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("归档会先显示预览，确认后才写库；媒体按原路径还原")
                                .size(11.0)
                                .color(t.sub),
                        );
                    }
                }

                ui.add_space(16.0);
                match &imp.phase {
                    ImportPhase::Idle => {}
                    ImportPhase::Reading(name) => {
                        progress_block(ui, t, &format!("正在读取 {name}"), ui.input(|i| i.time));
                    }
                    ImportPhase::Fetching => {
                        progress_block(ui, t, &imp.status, ui.input(|i| i.time));
                    }
                    ImportPhase::Preview(b) => {
                        ui.label(RichText::new("预览").size(12.0).color(t.sub));
                        ui.add_space(4.0);
                        let w = ui.max_rect().width().min(ui.available_width());
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 108.0), Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(rect, CornerRadius::same(16), t.card);
                        let x = rect.left() + 14.0;
                        p.text(
                            egui::pos2(x, rect.top() + 20.0),
                            egui::Align2::LEFT_CENTER,
                            clip(&b.label, rect.width() - 28.0),
                            egui::FontId::proportional(13.5),
                            t.text,
                        );
                        p.text(
                            egui::pos2(x, rect.top() + 44.0),
                            egui::Align2::LEFT_CENTER,
                            format!("解析 {} 条 · 已存在 {} 条 · 将新增 {} 条", b.posts.len(), b.posts.len() - b.added, b.added),
                            egui::FontId::proportional(12.0),
                            t.accent,
                        );
                        for (i, (name, snippet)) in b.samples.iter().take(2).enumerate() {
                            p.text(
                                egui::pos2(x, rect.top() + 68.0 + i as f32 * 18.0),
                                egui::Align2::LEFT_CENTER,
                                clip(&format!("{name}：{snippet}"), rect.width() - 28.0),
                                egui::FontId::proportional(11.0),
                                t.sub,
                            );
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if button(ui, t, "确认导入", Btn::Primary, true) {
                                act = Some(ImportAction::Confirm);
                            }
                            if button(ui, t, "取消", Btn::Secondary, true) {
                                act = Some(ImportAction::Reset);
                            }
                        });
                    }
                    ImportPhase::Writing => {
                        progress_block(ui, t, "正在写入库…", ui.input(|i| i.time));
                    }
                    ImportPhase::Done { added, total } => {
                        ui.label(
                            RichText::new(format!("导入完成：新增 {added} 条，库内共 {total} 条"))
                                .size(14.0)
                                .color(t.text),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if button(ui, t, "去下载", Btn::Primary, true) {
                                act = Some(ImportAction::GoDownloads);
                            }
                            if button(ui, t, "完成", Btn::Secondary, true) {
                                act = Some(ImportAction::Reset);
                            }
                        });
                    }
                    ImportPhase::Error(msg) => {
                        ui.label(RichText::new(msg).size(12.5).color(t.err));
                        ui.add_space(8.0);
                        if button(ui, t, "返回重试", Btn::Secondary, true) {
                            act = Some(ImportAction::Reset);
                        }
                    }
                }
                ui.add_space(bottom_pad + 10.0);
            })
        });
    act
}
