//! 详情页：正文排版与媒体纵向排列。

use crate::prelude::*;
use super::list::*;
use super::widgets::overlay_chip;

/// 详情内容。窄屏整页用，宽屏右侧面板也用——同一份代码两种挂载。
///
/// 返回被点中的视频序号：详情页不做内嵌播放，点「播放」由调用方交给系统播放器
/// （见 `PLAYBACK.md`）。
pub fn detail_content(
    ui: &mut egui::Ui,
    r: &Row,
    t: &Tokens,
    thumbs: &mut Thumbs,
    scroll_to: Option<f32>,
) -> Option<usize> {
    let mut act = None;
    // 每张图的高度以「一屏能看到完整一张」为上限：竖图再长也不该一屏只露半张
    let view_h = ui.available_height();
    let cap_h = (view_h * 0.72).clamp(180.0, 620.0);

    // 每条帖子单独一条滚动记忆：id_salt 带上帖子 id，换一篇就从顶部开始，
    // 也不会和列表（"library"）抢同一个 ScrollArea state。
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("detail", &r.id))
        .auto_shrink([false, false]);
    if let Some(off) = scroll_to {
        area = area.vertical_scroll_offset(off); // 仅截图回归用
    }
    area.show(ui, |ui| {
            // 先作者与正文：17 张图的帖子不该让人先划十几屏才知道是谁发的
            ui.label(RichText::new(&r.name).size(17.0).color(t.text).strong());
            ui.label(RichText::new(format!("@{} · {}", r.sn, r.date)).size(12.0).color(t.sub));
            ui.add_space(12.0);
            let body = strip_links(&r.full);
            if !body.trim().is_empty() {
                ui.add(egui::Label::new(RichText::new(body).size(14.0).color(t.text)).wrap());
                ui.add_space(14.0);
            }

            // 媒体按原始顺序纵向排开，全部显示——不做网格、不做「只看前 8 张」。
            // 高度按每一项自己的比例算（`media_res` 与 media 一一对应），
            // 图还没解码出来也有正确高度，不会加载完再跳动。
            let w = ui.available_width();
            for i in 0..r.media {
                let aspect = r
                    .media_res
                    .get(i)
                    .map(|(mw, mh)| *mw as f32 / (*mh).max(1) as f32)
                    .filter(|a| *a > 0.15)
                    .unwrap_or(1.5);
                let h = (w / aspect).min(cap_h);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
                cover_image(ui, rect, r, t, thumbs, 12, r.media <= 4, i);
                // 序号：十几张图时靠它知道自己看到第几张
                if r.media > 1 {
                    let label = format!("{} / {}", i + 1, r.media);
                    let g = ui.painter().layout_no_wrap(
                        label,
                        egui::FontId::proportional(10.5),
                        Color32::WHITE,
                    );
                    let br = Rect::from_min_size(
                        rect.right_bottom() - g.size() - Vec2::new(18.0, 14.0),
                        g.size() + Vec2::new(10.0, 4.0),
                    );
                    ui.painter()
                        .rect_filled(br, CornerRadius::same(5), Color32::from_black_alpha(120));
                    ui.painter()
                        .galley(br.left_top() + Vec2::new(5.0, 2.0), g, Color32::WHITE);
                }
                // 视频项右上角一个「播放 / 下载」：交给系统播放器，不在应用内解码。
                // 已下载过至少一项就按「播放」，点了定位不到文件再退回入队。
                if r.media_kinds.get(i).map(|k| k == "video").unwrap_or(false) {
                    // 已下载 → 播放；还没下 → 下载（图标跟着换，别让人靠文字猜）；
                    // 已失效的不给按钮，只看得到「已失效」——点了只会再撞一次 403
                    let (icon, label) = if r.dl > 0 {
                        (egui_phosphor::regular::PLAY, "播放")
                    } else if r.gone {
                        (egui_phosphor::regular::WARNING_CIRCLE, "已失效")
                    } else {
                        (egui_phosphor::regular::DOWNLOAD_SIMPLE, "下载")
                    };
                    let chip = overlay_chip(ui, rect, egui::Id::new(("video-open", &r.id, i)), icon, label);
                    if chip && !(r.gone && r.dl == 0) {
                        act = Some(i);
                    }
                }
                ui.add_space(8.0);
            }

            ui.add_space(6.0);
            let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(sep, 0, t.border);
            ui.add_space(12.0);

            ui.horizontal_wrapped(|ui| {
                for (n, label) in [
                    (r.fav, "喜欢"),
                    (r.rt, "转发"),
                    (r.reply, "回复"),
                    (r.views, "浏览"),
                ] {
                    ui.label(RichText::new(num(n)).size(14.0).color(t.text).strong());
                    ui.label(RichText::new(label).size(11.0).color(t.sub));
                    ui.add_space(10.0);
                }
            });

            ui.add_space(10.0);
            let (badge, _) = r.badge();
            let mut meta = format!("{} 项媒体 · {}", r.media, badge);
            if let Some((mw, mh)) = r.res {
                meta.push_str(&format!(" · {mw}×{mh}"));
            }
            if !r.size_text().is_empty() {
                meta.push_str(&format!(" · {}", r.size_text()));
            }
            ui.label(RichText::new(meta).size(11.5).color(t.sub));
            ui.add_space(20.0);
        });
    act
}

/// 正文里的 `https://t.co/xxx` 是 X 的短链占位，对阅读没有价值，显示时剔掉。
/// 按行处理，保留原有换行。
pub(crate) fn strip_links(s: &str) -> String {
    s.lines()
        .map(|line| {
            line.split_whitespace()
                .filter(|w| !w.starts_with("https://t.co/"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 大数字按中文习惯缩写，避免详情页出现 1234567 这种读不过来的数。
pub(crate) fn num(n: u64) -> String {
    if n >= 100_000_000 {
        format!("{:.1} 亿", n as f64 / 1e8)
    } else if n >= 10_000 {
        format!("{:.1} 万", n as f64 / 1e4)
    } else {
        n.to_string()
    }
}
