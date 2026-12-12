//! 底部轻提示（toast）。
//!
//! 为什么需要它：`notice` 只挂在宽屏顶栏右侧，手机上是**看不见**的，于是像
//! 「点播放没反应」「加入下载了但没动静」这种情况用户完全无从判断。
//! 这里在悬浮导航正上方弹一条两秒多的胶囊，把真正的失败原因（比如
//! `打不开系统播放器（ActivityNotFoundException）`）直接摆出来。

use crate::app::NativeApp;
use crate::prelude::*;

impl NativeApp {
    /// 弹一条轻提示，重复调用会覆盖上一条。
    pub(crate) fn say(&mut self, msg: impl Into<String>) {
        self.st.toast = Some((
            msg.into(),
            std::time::Instant::now() + std::time::Duration::from_millis(2600),
        ));
    }

    /// 画当前这条提示。`nav` 表示底部导航是否存在——详情页整页显示时没有导航，
    /// 提示要跟着往下挪，否则会悬在半空。
    pub(crate) fn toast(&mut self, ctx: &egui::Context, content: egui::Rect, nav: bool) {
        let Some((msg, until)) = self.st.toast.clone() else {
            return;
        };
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            self.st.toast = None;
            return;
        }
        // 最后 0.35 秒淡出，收得别太硬
        let k = (left.as_secs_f32() / 0.35).min(1.0);

        let max_w = (content.width() - 56.0).max(140.0);
        let gal = ctx.fonts(|f| {
            f.layout(
                msg,
                FontId::proportional(13.0),
                Color32::WHITE,
                max_w - 30.0,
            )
        });
        let size = gal.size() + Vec2::new(30.0, 19.0);
        let lift = 10.0 + if nav { 54.0 + 12.0 } else { 0.0 };
        let pos = egui::pos2(
            content.center().x - size.x * 0.5,
            content.bottom() - self.insets.1.max(0.0) - lift - size.y,
        );

        egui::Area::new(egui::Id::new("toast"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos)
            // 不吃点击：提示是纯展示，底下的卡片还得能点
            .interactable(false)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let p = ui.painter();
                let radius = CornerRadius::same((size.y * 0.5) as u8);
                // 底色比导航更深一点，压在图片上也读得清
                p.rect_filled(
                    rect,
                    radius,
                    Color32::from_black_alpha((k * 232.0) as u8),
                );
                p.galley(
                    egui::pos2(rect.left() + 15.0, rect.center().y - gal.size().y * 0.5),
                    gal,
                    Color32::from_white_alpha((k * 255.0) as u8),
                );
            });

        // 淡出与到期清除都要靠重绘推动
        ctx.request_repaint_after(left);
    }
}
