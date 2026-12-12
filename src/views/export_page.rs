//! 导出页：范围选择、元数据 JSON、xarc 归档与可选密码。

use crate::prelude::*;
use super::widgets::*;

pub enum ExportAction {
    StartJson,
    StartXarc,
    Cancel,
    Reset,
}

/// 导出页：元数据 JSON + 自定义 xarc 归档（可选密码）。
pub fn export_page(
    ui: &mut egui::Ui,
    t: &Tokens,
    exp: &mut ExportUi,
    st: &UiState,
    bottom_pad: f32,
) -> Option<ExportAction> {
    let mut act = None;
    let busy = exp.busy();

    egui::ScrollArea::vertical()
        .id_salt("export")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            centered_column(ui, |ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("导出范围").size(12.0).color(t.sub));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for s in [ExportScope::All, ExportScope::Filter, ExportScope::Selected] {
                        let id = match s {
                            ExportScope::All => "exp-all",
                            ExportScope::Filter => "exp-filter",
                            ExportScope::Selected => "exp-one",
                        };
                        if pill_tab(ui, t, id, s.label(), exp.scope == s) {
                            exp.scope = s;
                        }
                    }
                });
                ui.add_space(14.0);

                ui.label(RichText::new("元数据 JSON").size(14.5).color(t.text).strong());
                ui.label(
                    RichText::new(format!(
                        "只含帖子正文与统计，约 1~2 MB · 可原样导回{}",
                        if exp.scope == ExportScope::Selected {
                            " · 当前 1 条".to_string()
                        } else if exp.scope == ExportScope::Filter {
                            format!(" · 命中 {} 条", st.visible().len())
                        } else {
                            String::new()
                        }
                    ))
                    .size(11.5)
                    .color(t.sub),
                );
                ui.add_space(6.0);
                if button(ui, t, "导出 JSON", Btn::Secondary, !busy) {
                    act = Some(ExportAction::StartJson);
                }
                ui.add_space(16.0);

                ui.label(RichText::new("完整归档 .xarc").size(14.5).color(t.text).strong());
                ui.label(
                    RichText::new("元文件 + md + 全部媒体与封面，单个文件 · 流式写入")
                        .size(11.5)
                        .color(t.sub),
                );
                ui.add_space(8.0);
                check(
                    ui,
                    t,
                    RichText::new("加密（密码保护）").size(13.5).color(t.text),
                    &mut exp.encrypt,
                );
                if exp.encrypt {
                    ui.add_space(4.0);
                    ui.add_sized(
                        [ui.available_width(), CONTROL_H],
                        egui::TextEdit::singleline(&mut exp.password)
                            .hint_text("密码")
                            .password(true)
                            .vertical_align(Align::Center),
                    );
                    ui.add_space(4.0);
                    ui.add_sized(
                        [ui.available_width(), CONTROL_H],
                        egui::TextEdit::singleline(&mut exp.confirm)
                            .hint_text("再输一次密码")
                            .password(true)
                            .vertical_align(Align::Center),
                    );
                    ui.add_space(4.0);
                    check(
                        ui,
                        t,
                        RichText::new("我知道忘记密码后无法恢复")
                            .size(11.5)
                            .color(t.sub),
                        &mut exp.acknowledge,
                    );
                    if !exp.password.is_empty() && exp.password != exp.confirm {
                        ui.label(RichText::new("两次密码不一致").size(11.5).color(t.accent));
                    }
                }
                ui.add_space(8.0);
                let ready = !busy
                    && (!exp.encrypt
                        || (!exp.password.is_empty() && exp.password == exp.confirm && exp.acknowledge));
                // 主操作撑满版心：这一屏只有它一个"往前走"的动作
                let full_w = ui.available_width();
                if button_sized(
                    ui,
                    t,
                    "选择保存位置并导出",
                    Btn::Primary,
                    ready,
                    Some(full_w),
                    BTN_H,
                ) {
                    act = Some(ExportAction::StartXarc);
                }
                ui.add_space(10.0);

                match &exp.phase {
                    crate::state::ExportPhase::Running => {
                        let p = exp
                            .progress
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        let frac = if p.total == 0 {
                            0.0
                        } else {
                            p.done as f32 / p.total as f32
                        };
                        ui.add(egui::ProgressBar::new(frac).text(format!(
                            "{} / {} 条 · {:.0} MB",
                            p.done,
                            p.total,
                            p.bytes as f64 / 1048576.0
                        )));
                        if button(ui, t, "取消", Btn::Secondary, true) {
                            exp.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                            act = Some(ExportAction::Cancel);
                        }
                    }
                    crate::state::ExportPhase::Done(s) => {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "导出完成（{}）：{} 条帖子 · {} 个媒体 · {:.1} MB{}",
                                if s.json_mode { "JSON" } else { "归档" },
                                s.posts,
                                s.media,
                                s.bytes as f64 / 1048576.0,
                                if s.encrypted { " · 已加密" } else { "" }
                            ))
                            .size(12.5)
                            .color(t.text),
                        );
                        ui.label(RichText::new(&s.path).size(11.0).color(t.sub));
                        if button(ui, t, "完成", Btn::Secondary, true) {
                            act = Some(ExportAction::Reset);
                        }
                    }
                    crate::state::ExportPhase::Error(e) => {
                        ui.add_space(8.0);
                        ui.label(RichText::new(format!("导出失败：{e}")).size(12.0).color(t.err));
                        if button(ui, t, "重试", Btn::Secondary, true) {
                            act = Some(ExportAction::Reset);
                        }
                    }
                    crate::state::ExportPhase::Idle => {}
                }
                ui.add_space(bottom_pad + 10.0);
            })
        });
    act
}
