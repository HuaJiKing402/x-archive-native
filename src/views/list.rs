//! 列表页：瀑布流卡片的排版、封面取图、计数徽标与空状态。

use crate::prelude::*;
use super::detail::*;
use super::widgets::{button, Btn};

pub(crate) const GAP: f32 = 10.0; // 列间距

pub(crate) const ROW_GAP: f32 = 16.0; // 同一列内卡片之间的距离

pub(crate) const COL_MIN: f32 = 200.0; // 最小列宽，决定列数（1180 宽 → 5 列，390 宽 → 2 列；再宽最多 7 列）

pub(crate) const IMG_MAX_H: f32 = 420.0; // 单张图的高度上限，免得一张竖图吃掉两屏

pub(crate) const RADIUS: u8 = 12;

/// 列表页的瀑布流：当前筛选 + 搜索命中的全部帖子。
///
/// `bottom_pad`：底部让给悬浮导航的高度，加在内容总高里，保证最后一行能完整滚出来。
pub fn masonry(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    thumbs: &mut Thumbs,
    scroll_to: Option<f32>,
    bottom_pad: f32,
) -> Option<usize> {
    let visible = st.visible();
    if visible.is_empty() {
        empty(ui, t, st.rows.len(), st.q.trim().is_empty(), bottom_pad);
        return None;
    }
    grid(ui, st, t, thumbs, &visible, scroll_to, bottom_pad, "library", st.selected)
}

/// 「已失效」筛选顶部的一条说明 + 重查入口。
///
/// 这条带子存在的理由：判定依据换过（403 → 404），早先被误标的帖子需要一个
/// 能自己恢复的出口，而不是让用户去改 posts.json。
pub fn gone_banner(ui: &mut egui::Ui, t: &Tokens, n: usize) -> bool {
    let mut hit = false;
    egui::Frame::NONE
        .fill(t.card)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "{n} 条帖子的媒体取不到。只有服务器回 404（确认已删除）才算真失效，\
限流或网络不通也会失败——这类可以重查一次再看。"
                ))
                .size(11.5)
                .color(t.sub),
            );
            ui.add_space(6.0);
            if button(ui, t, "重新检查并重下", Btn::Secondary, true) {
                hit = true;
            }
        });
    ui.add_space(8.0);
    hit
}

/// 按给定的行下标排一屏瀑布流。列表页与推荐页共用这一套排版，
/// 区别只在传进来的下标和滚动区 id。
///
/// `selected`：宽屏下右侧详情对应的那条，卡片会给描边。
pub(crate) fn grid(
    ui: &mut egui::Ui,
    st: &UiState,
    t: &Tokens,
    thumbs: &mut Thumbs,
    items: &[usize],
    scroll_to: Option<f32>,
    bottom_pad: f32,
    salt: &str,
    selected: Option<usize>,
) -> Option<usize> {
    // 注意：这里不能用 `available_width()`。窄屏下它返回 400，而实际可用区
    // 只有 370（max_rect 10..380）——按 400 排布会让最右一列被屏幕裁掉。
    let avail = ui.max_rect().width().min(ui.available_width()).max(120.0);
    let cols = (((avail + GAP) / (COL_MIN + GAP)).floor() as usize).clamp(2, 7);
    let col_w = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
    // 排布：每张放进当前最矮的那一列。1142 条也就是几千次比较，
    // 纯算术、不碰磁盘，不需要缓存。
    let mut col_h = vec![0.0_f32; cols];
    let mut slots: Vec<(usize, f32, f32)> = Vec::with_capacity(items.len());
    for &i in items {
        let h = card_height(col_w, &st.rows[i]);
        let mut c = 0;
        for k in 1..cols {
            if col_h[k] < col_h[c] {
                c = k;
            }
        }
        slots.push((c, col_h[c], h));
        col_h[c] += h + ROW_GAP;
    }
    let total = (col_h.iter().cloned().fold(0.0_f32, f32::max) - ROW_GAP).max(1.0);

    // id_salt 必须给：所有页面都在同一个 CentralPanel 里从零开始编号，
    // 不给 salt 的话列表和详情会拿到同一个 ScrollArea id，滚动位置互相覆盖
    // ——「滚到中间点进帖子再返回，列表回到顶部」就是这么来的。
    let mut area = egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false]);
    if let Some(off) = scroll_to {
        area = area.vertical_scroll_offset(off); // 仅截图回归用
    }

    let mut clicked = None;
    area.show_viewport(ui, |ui, viewport| {
        ui.set_height(total + bottom_pad);
        let top0 = ui.max_rect().top();
        let left = ui.max_rect().left();
        // 各列交错，不能提前 break，只能逐条判断是否落在视口里
        for (k, &i) in items.iter().enumerate() {
            let (c, y, h) = slots[k];
            if y > viewport.max.y || y + h < viewport.min.y {
                continue;
            }
            let rect = Rect::from_min_size(
                egui::pos2(left + c as f32 * (col_w + GAP), top0 + y),
                Vec2::new(col_w, h),
            );
            let resp = ui
                .scope_builder(UiBuilder::new().max_rect(rect).id_salt((salt, k)), |ui| {
                    card(ui, &st.rows[i], t, selected == Some(i), col_w, h, thumbs)
                })
                .inner;
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}


/// 单张图的高度：按这条媒体自己的比例，竖图封顶。
pub(crate) fn img_height(w: f32, r: &Row) -> f32 {
    let aspect = r
        .media_res
        .first()
        .map(|(mw, mh)| *mw as f32 / (*mh).max(1) as f32)
        .filter(|a| *a > 0.15)
        .unwrap_or(1.4);
    (w / aspect).clamp(90.0, IMG_MAX_H)
}

/// 卡片总高。文本块的高度是常量，所以图还没解码也能先把位置排好。
pub(crate) fn card_height(w: f32, r: &Row) -> f32 {
    if r.media == 0 {
        // 纯文字便签：按正文长度决定高度（1~5 行），否则整个筛选下全是等高卡片，
        // 瀑布流就退化成表格了；顺带避免长正文被作者行压住
        let per_line = ((w - 20.0) / 11.5).max(6.0);
        let lines = ((r.text.chars().count() as f32) / per_line).ceil().clamp(1.0, 5.0);
        return (62.0 + lines * 16.0).max(96.0);
    }
    let text = if r.text.trim().is_empty() { 50.0 } else { 87.0 };
    img_height(w, r) + text
}

/// 空状态。
///
/// 直接 painter 画，不走 `allocate_ui_with_layout` + `vertical_centered`：
/// 那套居中布局在面板里拿到的可用高度不稳定，实测（桌面与 Android 同样）会把文字
/// 推到裁剪区外，页面上只剩一片底色。这里按实际矩形居中，尺寸确定，不会再消失。
pub(crate) fn empty(ui: &mut egui::Ui, t: &Tokens, total: usize, no_query: bool, bottom_pad: f32) {
    let rect = ui.available_rect_before_wrap();
    let (msg, hint) = if total == 0 {
        ("库里还没有帖子", "导入一份 X 点赞 JSON 后刷新")
    } else if no_query {
        ("这个筛选下没有帖子", "换一个筛选条件试试")
    } else {
        ("没有匹配的结果", "清空搜索框再试")
    };
    // 底部有悬浮导航时，文字略上移，视觉上才真的在「内容区」居中
    let c = rect.center() - Vec2::new(0.0, bottom_pad * 0.5);
    let p = ui.painter();
    p.text(
        c - Vec2::new(0.0, 10.0),
        egui::Align2::CENTER_CENTER,
        msg,
        egui::FontId::proportional(15.0),
        t.sub,
    );
    p.text(
        c + Vec2::new(0.0, 14.0),
        egui::Align2::CENTER_CENTER,
        hint,
        egui::FontId::proportional(12.0),
        t.sub.gamma_multiply(0.75),
    );
    ui.allocate_rect(rect, Sense::hover());
}

/// 瀑布流里的一张卡：图在上，下面是标题、摘要、作者行。
/// 卡片本身不画底色（和页面同色），只给图片圆角和状态角标——这是小红书那种干净感的关键。
pub(crate) fn card(
    ui: &mut egui::Ui,
    r: &Row,
    t: &Tokens,
    selected: bool,
    w: f32,
    h: f32,
    thumbs: &mut Thumbs,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());

    if r.media == 0 {
        // 纯文字帖：一张浅色便签，避免出现一大块空图位
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(RADIUS),
            t.muted,
            Stroke::new(1.0_f32, t.border),
            egui::epaint::StrokeKind::Inside,
        );
        let x = rect.left() + 10.0;
        let tw = (w - 20.0).max(20.0);
        let name = wrapped(ui, &r.name, 12.5, t.text, tw, 1);
        p.galley(egui::pos2(x, rect.top() + 10.0), name, t.text);

        // 正文最多 3 行，且不允许压到下面的作者行——用裁剪而不是硬算高度，
        // 免得遇到行高差异时第一位作者名被切掉半截
        let body_top = rect.top() + 30.0;
        let body_room = (rect.bottom() - 26.0 - body_top).max(18.0);
        let body = wrapped(ui, &r.text, 11.5, t.sub, tw, 3);
        p.with_clip_rect(Rect::from_min_max(
            egui::pos2(x, body_top),
            egui::pos2(x + tw, body_top + body_room),
        ))
        .galley(egui::pos2(x, body_top), body, t.sub);

        // 作者行钉在底部，和图片卡视觉对齐
        author_row(ui, r, t, rect.left() + 10.0, rect.bottom() - 24.0, w - 20.0);
        return resp;
    }

    let img_h = img_height(w, r);
    let img = Rect::from_min_size(rect.min, Vec2::new(w, img_h));
    cover_image(ui, img, r, t, thumbs, RADIUS, false, 0);

    {
        let p = ui.painter();
        if selected {
            p.rect_stroke(
                img,
                CornerRadius::same(RADIUS),
                Stroke::new(2.0_f32, t.accent),
                egui::epaint::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            p.rect_stroke(
                img,
                CornerRadius::same(RADIUS),
                Stroke::new(1.0_f32, t.border.gamma_multiply(1.3)),
                egui::epaint::StrokeKind::Inside,
            );
        }

        // 状态角标：已存档不显示（干净），未下载 / 部分才提示
        let (badge_text, badge_kind) = r.badge();
        if badge_kind != BadgeKind::Ok {
            let (bg, fg) = badge_colors(badge_kind, t);
            let g = p.layout_no_wrap(badge_text.to_owned(), egui::FontId::proportional(10.0), fg);
            let br = Rect::from_min_size(img.left_top() + Vec2::new(6.0, 6.0), g.size() + Vec2::new(10.0, 4.0));
            p.rect_filled(br, CornerRadius::same(5), bg);
            p.galley(br.left_top() + Vec2::new(5.0, 2.0), g, fg);
        }
        // 照片不挂「图片」标签：每张都挂等于没有信息，还压掉画面
        if let Some(kind) = media_tag(&r.kind).filter(|k| *k != "图片") {
            let g = p.layout_no_wrap(kind.to_owned(), egui::FontId::proportional(9.5), Color32::WHITE);
            let br = Rect::from_min_size(
                img.left_bottom() - Vec2::new(0.0, g.size().y + 10.0) + Vec2::new(6.0, 0.0),
                g.size() + Vec2::new(10.0, 4.0),
            );
            p.rect_filled(br, CornerRadius::same(5), Color32::from_black_alpha(120));
            p.galley(br.left_top() + Vec2::new(5.0, 2.0), g, Color32::WHITE);
        }
        if r.media > 1 {
            let g = p.layout_no_wrap(format!("+{}", r.media - 1), egui::FontId::proportional(10.5), Color32::WHITE);
            let br = Rect::from_min_size(
                img.right_bottom() - g.size() - Vec2::new(16.0, 9.0),
                g.size() + Vec2::new(10.0, 4.0),
            );
            p.rect_filled(br, CornerRadius::same(5), Color32::from_black_alpha(120));
            p.galley(br.left_top() + Vec2::new(5.0, 2.0), g, Color32::WHITE);
        }
    }

    let x = rect.left();
    let tw = (w - 2.0).max(20.0);
    let mut y = img.bottom() + 8.0;
    let name = wrapped(ui, &r.name, 13.0, t.text, tw, 1);
    ui.painter().galley(egui::pos2(x, y), name, t.text);
    y += 19.0;
    if !r.text.trim().is_empty() {
        let ex = wrapped(ui, &r.text, 11.5, t.sub, tw, 2);
        ui.painter().galley(egui::pos2(x, y), ex, t.sub);
        y += 3.0 + 34.0;
    }
    author_row(ui, r, t, x, y + 3.0, w);

    resp
}

pub(crate) fn badge_colors(kind: BadgeKind, t: &Tokens) -> (Color32, Color32) {
    match kind {
        BadgeKind::Ok => (t.ok.gamma_multiply(if t.dark { 0.85 } else { 0.92 }), Color32::WHITE),
        BadgeKind::Warn => (t.warn.gamma_multiply(0.9), Color32::WHITE),
        BadgeKind::Neutral => (t.muted, t.sub),
        // 失效：红底白字，和「未下载」的灰、「部分」的橙区分开
        BadgeKind::Err => (t.err.gamma_multiply(if t.dark { 0.9 } else { 0.95 }), Color32::WHITE),
    }
}

/// 占位图底色：按 id 散列挑一个色相，深色下压暗。等有真实缩略图后这块会消失。
pub(crate) fn placeholder(id: &str, t: &Tokens) -> Color32 {
    const PALETTE: [(u8, u8, u8); 6] = [
        (0x0A, 0x84, 0xFF),
        (0x30, 0xD1, 0x58),
        (0xBF, 0x5A, 0xF2),
        (0xFF, 0x37, 0x5F),
        (0xFF, 0x9F, 0x0A),
        (0x64, 0xD2, 0xFF),
    ];
    let h = id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let (r, g, b) = PALETTE[(h as usize) % PALETTE.len()];
    let base = Color32::from_rgb(r, g, b);
    if t.dark {
        base.gamma_multiply(0.28)
    } else {
        base.gamma_multiply(0.16)
    }
}

pub(crate) fn media_tag(kind: &str) -> Option<&'static str> {
    match kind {
        "video" => Some("视频"),
        "animated_gif" => Some("动图"),
        "" => None,
        _ => Some("图片"),
    }
}

/// 按宽度换行、按行数截断（超出留省略号）。egui 的 Label 没法限行数，
/// 而虚拟滚动要预先知道高度，所以这里直接算好 galley 自己画。
pub(crate) fn wrapped(
    ui: &egui::Ui,
    text: &str,
    size: f32,
    color: Color32,
    max_w: f32,
    max_rows: usize,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        egui::FontId::proportional(size),
        color,
        max_w,
    );
    job.wrap.max_rows = max_rows;
    ui.fonts(|f| f.layout_job(job))
}

/// 真实封面：有纹理就按「填满裁切」画，没有就退回占位色块或元信息卡。
///
/// 请求本身很便宜（已就绪就是一次哈希查找），所以这里不做「先问有没有再取」，
/// 直接 `want`——它内部会去重、限流。
pub(crate) fn cover_image(
    ui: &egui::Ui,
    rect: Rect,
    r: &Row,
    t: &Tokens,
    thumbs: &mut Thumbs,
    radius: u8,
    want_frame: bool,
    idx: usize,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let tex = thumbs.want(&r.id, idx, want_frame);
    match tex {
        Some(tex) => {
            let size = tex.size_vec2();
            let uv = cover_uv(rect.size(), size);
            egui::Image::new(egui::load::SizedTexture::new(tex.id(), size))
                .uv(uv)
                .corner_radius(CornerRadius::same(radius))
                .paint_at(ui, rect);
        }
        // 确认取不到画面：显示参数，比一块纯色更有用（判断要不要下载时用得上）
        None if thumbs.failed(&r.id, idx) => meta_block(ui.painter(), rect, r, t, radius),
        None => {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(radius), placeholder(&r.id, t));
        }
    }
}

/// 「填满裁切」的 UV：保持照片比例，多出来的部分均匀裁掉，不拉伸变形。
pub(crate) fn cover_uv(target: Vec2, tex: Vec2) -> Rect {
    if tex.x <= 0.0 || tex.y <= 0.0 {
        return Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    }
    let scale = (target.x / tex.x).max(target.y / tex.y);
    let (w, h) = (target.x / scale / tex.x, target.y / scale / tex.y);
    let (u, v) = ((1.0 - w) / 2.0, (1.0 - h) / 2.0);
    Rect::from_min_max(egui::pos2(u, v), egui::pos2(u + w, v + h))
}

/// 元信息卡：没有任何画面时的最后一级。分辨率 + 大小 + 一句说明。
pub(crate) fn meta_block(p: &egui::Painter, rect: Rect, r: &Row, t: &Tokens, radius: u8) {
    p.rect_filled(rect, CornerRadius::same(radius), t.muted);

    let mut lines: Vec<(String, f32, Color32)> = Vec::new();
    if let Some(kind) = media_tag(&r.kind) {
        lines.push((kind.to_owned(), 12.5, t.sub));
    }
    let mut info = String::new();
    if let Some((w, h)) = r.res {
        info = format!("{w}×{h}");
    }
    if !r.size_text().is_empty() {
        if !info.is_empty() {
            info.push_str(" · ");
        }
        info.push_str(&r.size_text());
    }
    if !info.is_empty() {
        lines.push((info, 11.0, t.sub.gamma_multiply(0.72)));
    }
    lines.push(("暂无画面".to_owned(), 10.5, t.sub.gamma_multiply(0.5)));

    let spacing = 6.0;
    let text_h: f32 = lines.iter().map(|(_, s, _)| *s).sum::<f32>() + spacing * (lines.len() - 1) as f32;
    let is_video = r.kind == "video";
    let icon_h = if is_video { 26.0 } else { 0.0 };
    let mut y = rect.center().y - (text_h + icon_h) / 2.0;

    if is_video {
        let c = egui::pos2(rect.center().x, y + 6.0);
        p.text(
            c,
            egui::Align2::CENTER_CENTER,
            egui_phosphor::regular::PLAY,
            egui::FontId::proportional(22.0),
            t.sub.gamma_multiply(0.75),
        );
        y += icon_h;
    }

    for (text, size, color) in lines {
        p.text(
            egui::pos2(rect.center().x, y),
            egui::Align2::CENTER_TOP,
            text,
            egui::FontId::proportional(size),
            color,
        );
        y += size + spacing;
    }
}

/// 作者行：小头像（没有真头像，用名字首字配一个按 id 散列的颜色）+ @handle，右侧是喜欢数。
pub(crate) fn author_row(ui: &egui::Ui, r: &Row, t: &Tokens, x: f32, y: f32, w: f32) {
    let p = ui.painter();
    let c = egui::pos2(x + 7.0, y + 7.0);
    p.circle_filled(c, 7.0, placeholder(&r.id, t));
    let initial: String = r.name.chars().next().map(|ch| ch.to_string()).unwrap_or_default();
    if !initial.is_empty() {
        let g = p.layout_no_wrap(initial, egui::FontId::proportional(9.0), Color32::WHITE);
        p.galley(c - g.size() / 2.0, g, Color32::WHITE);
    }
    let handle = wrapped(ui, &format!("@{}", r.sn), 10.5, t.sub, (w - 34.0).max(20.0), 1);
    p.galley(egui::pos2(x + 18.0, y + 1.0), handle, t.sub);

    if r.fav > 0 {
        let like = format!("喜欢 {}", num(r.fav));
        let g = wrapped(ui, &like, 10.0, t.sub.gamma_multiply(0.85), w, 1);
        p.galley(egui::pos2(x + w - g.rect.width(), y + 1.0), g, t.sub);
    }
}
