//! 桌面原生版入口。
//!
//! M1 范围：开窗、读真实库、顶部工具栏 + 侧栏筛选 + 卡片网格（占位图）。
//! 业务逻辑全部来自 `xarch`，这个 crate 只负责画。

mod back;
mod state;
mod theme;
mod thumbs;
mod views;

use eframe::egui;
use egui::{Align, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, Vec2};
use std::sync::Arc;

use state::{Filter, Page, UiState};
use theme::Tokens;

struct NativeApp {
    /// 核心库句柄（缩略图 worker 也在用它）
    #[allow(dead_code)]
    core: Arc<xarch::App>,
    /// 缩略图缓存 + 后台解码
    thumbs: thumbs::Thumbs,
    /// 下载 worker 跑在这个 runtime 上，必须和窗口同寿命
    #[allow(dead_code)]
    rt: tokio::runtime::Runtime,
    st: UiState,
    styled_for_dark: Option<bool>,
    /// `--shot <png>`：跑几帧后把窗口内容存成图片再退出，用于回归检查
    scroll_to: Option<f32>,
    shot_path: Option<std::path::PathBuf>,
    shot_state: (u32, bool, bool),
    shot_last: (f32, f32),
    shot_stable: u32,
    /// `--theme dark|light`：覆盖系统主题，只用于截图回归
    force_dark: Option<bool>,
    /// 系统栏安全区（逻辑点）：(顶部, 底部)。桌面上恒为 0；
    /// Android 上要等首帧之后 WindowInsets 才分发下来，所以每帧问、拿到非零就缓存。
    insets: (f32, f32),
    /// 内容区（窗口去掉侧栏 / 详情面板之后的那块）。悬浮导航以它为居中基准，
    /// 这样窄屏、宽屏、带侧栏详情三种形态下按钮都不会跑偏。
    content: egui::Rect,
}

impl NativeApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);

        // Android：把 JavaVM / Activity 交给核心库，抽帧走系统解码器（见 xarch::android_thumb）
        #[cfg(target_os = "android")]
        android_setup();

        if let Some(p) = root_arg() {
            xarch::config::set_root(&p);
        }

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        let (core, warning) = rt.block_on(async { xarch::App::open(xarch::config::root()) });
        let thumbs = thumbs::Thumbs::spawn(&cc.egui_ctx, core.clone(), 2);
        let mut st = rt.block_on(UiState::load(&core));
        st.notice = warning;
        // 截图回归用：先填搜索词 / 切筛选，再决定打开哪一页——否则 --page detail
        // 打开的是未过滤的第一条，和 --search 的意图不符。
        if let Some(q) = arg_value("--search") {
            st.q = q;
        }
        st.filter = match arg_value("--filter").as_deref() {
            Some("pending") => Filter::Pending,
            Some("archived") => Filter::Archived,
            Some("text") => Filter::TextOnly,
            _ => st.filter,
        };
        if arg_value("--page").as_deref() == Some("detail") {
            if let Some(&i) = st.visible().first() {
                st.page = Page::Detail(i);
                st.selected = Some(i);
            }
        }
        // 截图回归用：直接落到作者 / 设置页
        match arg_value("--page").as_deref() {
            Some("authors") => st.page = Page::Authors,
            Some("settings") => st.page = Page::Settings,
            Some("about") => st.page = Page::About,
            _ => {}
        }

        Self {
            core,
            rt,
            thumbs,
            st,
            styled_for_dark: None,
            shot_path: arg_value("--shot").map(std::path::PathBuf::from),
            shot_state: (0, false, false),
            shot_last: (0.0, 0.0),
            shot_stable: 0,
            scroll_to: arg_value("--scroll").and_then(|v| v.parse::<f32>().ok()),
            force_dark: match arg_value("--theme").as_deref() {
                Some("dark") => Some(true),
                Some("light") => Some(false),
                _ => None,
            },
            insets: (0.0, 0.0),
            content: egui::Rect::NOTHING,
        }
    }

    /// 截图模式：等界面稳定几帧 → 请求截图 → 收到后写 PNG → 退出。
    ///
    /// 必须等窗口尺寸稳定：eframe 在窗口还没真正拿到 surface 时收到截图请求，
    /// 会按 inner_size = 0 去 `read_pixels`，在 chunks_exact(0) 上 panic。
    fn handle_shot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot_path.clone() else {
            return;
        };
        if self.shot_state.2 {
            return;
        }
        // 界面是事件驱动的（空闲不重绘），截图模式必须自己保持重绘，
        // 否则帧数涨不到阈值，进程会一直等在那里。
        ctx.request_repaint();
        let size = ctx.screen_rect().size();
        let settled = size.x > 100.0
            && size.y > 100.0
            && (size.x - self.shot_last.0).abs() < 1.0
            && (size.y - self.shot_last.1).abs() < 1.0;
        self.shot_last = (size.x, size.y);
        self.shot_stable = if settled { self.shot_stable + 1 } else { 0 };

        let (frames, requested, done) = &mut self.shot_state;
        *frames += 1;
        if std::env::var("XPM_DEBUG_SHOT").is_ok() && *frames % 10 == 0 {
            let (r, l, f) = self.thumbs.stats();
            eprintln!("shot frame={} size={:?} ready={} loading={} failed={}", *frames, size, r, l, f);
        }
        // 尺寸稳定 2 帧就够；某些机器上 ppp 抖动会让它永远"不稳定"，
        // 所以再给一个兜底：只要尺寸非零、跑够 60 帧就照拍。
        // 等缩略图也加载完再拍，否则截到的是占位色块
        let ready = (self.shot_stable >= 2 && self.thumbs.idle()) || *frames >= 240;
        if !*requested && *frames >= 12 && ready {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            *requested = true;
        }
        if !*requested && *frames >= 400 {
            eprintln!("窗口尺寸一直没就绪，放弃截图");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            if w == 0 || h == 0 {
                return;
            }
            let mut buf = Vec::with_capacity(w * h * 4);
            for px in &img.pixels {
                buf.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                Some(im) => match im.save(&path) {
                    Ok(()) => println!(
                        "截图已保存：{}（{}x{}，缩略图 {} 张）",
                        path.display(),
                        w,
                        h,
                        self.thumbs.ready_count()
                    ),
                    Err(e) => eprintln!("保存截图失败：{e}"),
                },
                None => eprintln!("截图尺寸不合法：{w}x{h}"),
            }
            *done = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context, t: &Tokens, compact: bool) {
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
                            let back = ui.add(
                                egui::Button::new(RichText::new("←").size(20.0).color(t.text))
                                    .frame(false)
                                    .min_size(Vec2::new(40.0, 40.0)),
                            );
                            if back.clicked() {
                                self.st.page = Page::Library;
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
                        // 关于是设置的子页：左上角给个返回，退一步回设置
                        if self.st.page == Page::About {
                            let back = ui.add(
                                egui::Button::new(RichText::new("←").size(20.0).color(t.text))
                                    .frame(false)
                                    .min_size(Vec2::new(40.0, 40.0)),
                            );
                            if back.clicked() {
                                self.st.page = Page::Settings;
                            }
                            ui.label(RichText::new("关于").size(17.0).color(t.text).strong());
                            return;
                        }
                        // 作者 / 设置页没有搜索的意义：标题直接换成栏目名
                        if !matches!(self.st.page, Page::Library | Page::Detail(_)) {
                            ui.label(
                                RichText::new(self.st.page.tab_label())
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

                    // 宽屏的关于页：同样给一个返回，别逼用户去猜 Esc
                    if self.st.page == Page::About {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("← 设置").size(12.0))
                                    .frame(false),
                            )
                            .clicked()
                        {
                            self.st.page = Page::Settings;
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("关于").size(20.0).color(t.text).strong());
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
    fn search_box(&mut self, ui: &mut egui::Ui, t: &Tokens, w: f32, h: f32) {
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
        // 放大镜：一个圆 + 一根斜柄，比字符可控
        let glass = egui::pos2(rect.left() + 17.0, rect.center().y - 0.5);
        let s = Stroke::new(1.4_f32, t.sub);
        p.circle_stroke(glass, 4.8, s);
        p.line_segment(
            [
                egui::pos2(glass.x + 3.4, glass.y + 3.4),
                egui::pos2(glass.x + 6.6, glass.y + 6.6),
            ],
            s,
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

    fn side_bar(&mut self, ctx: &egui::Context, t: &Tokens) {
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
                for f in [Filter::All, Filter::Pending, Filter::Archived, Filter::TextOnly] {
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

    fn body(&mut self, ctx: &egui::Context, t: &Tokens, compact: bool, bottom_pad: f32) {
        // 设置 / 关于是一屏分组列表（不是瀑布流），让内容直接止于导航上方，
        // 免得最后一张卡片永远被胶囊压住一角。
        let reserve = compact && matches!(self.st.page, Page::Settings | Page::About);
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
                        if let Some(row) = self.st.rows.get(idx) {
                            views::detail_content(ui, row, t, &mut self.thumbs, self.scroll_to);
                            return;
                        }
                    }
                }
                // 三个根页面各自占满内容区，互不叠加
                match self.st.page {
                    Page::Authors => {
                        if let Some(sn) = views::authors_page(ui, &self.st, t, bottom_pad) {
                            // 点作者 = 回到列表并按他过滤，和侧栏「作者」的行为一致
                            self.st.q = sn;
                            self.st.filter = Filter::All;
                            self.st.page = Page::Library;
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
                    _ => {}
                }
                let clicked =
                    views::masonry(ui, &self.st, t, &mut self.thumbs, self.scroll_to, bottom_pad);
                if let Some(i) = clicked {
                    self.st.selected = Some(i);
                    self.st.page = Page::Detail(i);
                }
            });
    }

    /// 宽屏详情：右侧 380pt 面板，顶部有关闭。与窄屏整页共用同一份内容。
    fn detail_side(&mut self, ctx: &egui::Context, t: &Tokens) {
        let Page::Detail(idx) = self.st.page else {
            return;
        };
        let Some(row) = self.st.rows.get(idx) else {
            return;
        };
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
                        if ui.add(egui::Button::new(RichText::new("关闭").size(12.0))).clicked() {
                            self.st.page = Page::Library;
                        }
                    });
                });
                ui.add_space(8.0);
                views::detail_content(ui, row, t, &mut self.thumbs, self.scroll_to);
            });
    }

    /// 悬浮胶囊导航：列表 / 作者 / 设置。
    ///
    /// 宽度固定（有上限），在**内容区**居中，不随窗口变宽而拉长——宽屏下一排拉满会很难看。
    /// 浮在内容之上且留白，卡片从它下面滚过去；egui 没有背景模糊，用高不透明度 +
    /// 一道极淡描边 + 三层柔和投影去近似磨砂。选中项提亮并带短下划线，
    /// 列表有未下载积压时点红点。
    fn bottom_nav(&mut self, ctx: &egui::Context, t: &Tokens, content: egui::Rect) {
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
        let tabs = [Page::Library, Page::Authors, Page::Settings];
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
                    // 详情算在「列表」下，关于算在「设置」下
                    let selected = match page {
                        Page::Library => matches!(cur, Page::Library | Page::Detail(_)),
                        Page::Settings => matches!(cur, Page::Settings | Page::About),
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
                    // 列表有未下载积压 → 红点（对应参考图里「我的」右上角那个点）。
                    // 当前就停在列表页时不点：已经在看着它了，红点只会干扰。
                    if *page == Page::Library && !selected && self.st.counts[1] > 0 {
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

    /// 标题下方那一排筛选胶囊（参照图中的毛玻璃 chip）：全圆角、极淡描边、
    /// 半透明底，横向可滑。选中项提亮并加深底色。
    fn chips_row(&mut self, ctx: &egui::Context, t: &Tokens) {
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
                                Filter::TextOnly,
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
                                    self.st.page = Page::Library;
                                }
                            }
                        });
                    });
            });
    }
}

impl eframe::App for NativeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 跟随系统深浅色；`--theme` 可强制，用于截图回归
        let dark = self.force_dark.unwrap_or_else(|| {
            ctx.input(|i| i.raw.system_theme.map(|t| t == egui::Theme::Dark))
                .unwrap_or_else(|| ctx.style().visuals.dark_mode)
        });
        if self.styled_for_dark != Some(dark) {
            theme::apply_style(ctx, &Tokens::new(dark));
            self.styled_for_dark = Some(dark);
        }
        let t = Tokens::new(dark);

        // 先把后台解码好的图收上来（上传纹理必须在主线程）
        self.thumbs.poll(ctx);

        // Android：系统栏高度每帧同步一次（旋转后状态栏/手势条的方位会变）。
        // 一次静态 JNI 调用，代价可忽略；取不到时保留上一次的值。
        #[cfg(target_os = "android")]
        {
            if let Some((top, bottom)) = xarch::android_thumb::system_bars_px() {
                let ppp = ctx.pixels_per_point().max(0.5);
                let next = (top / ppp, bottom / ppp);
                if (next.0 - self.insets.0).abs() > 0.5 || (next.1 - self.insets.1).abs() > 0.5 {
                    self.insets = next;
                    ctx.request_repaint();
                }
            }
        }

        // 返回：桌面用 Esc，Android 用系统返回键。
        // Android 13+ 的预测式返回不再保证调用 Activity.onBackPressed，所以主路径改成
        // 直接吃输入事件——winit 把 KEYCODE_BACK 映射成 NamedKey::BrowserBack，
        // egui 再映射成 Key::BrowserBack，这条链在真机上验证过是通的。
        // Kotlin 那条 JNI（back.rs）保留做兜底。
        let back_to = self.st.page.back_target();
        back::set_root(back_to.is_none());
        let (sys_back, esc) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::BrowserBack),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if sys_back || esc {
            match back_to {
                Some(prev) => self.st.page = prev,
                // 已经在根页面：系统返回键交回系统结束 Activity（Esc 不退出，桌面习惯）
                None if sys_back => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                None => {}
            }
        }
        match back::take() {
            back::POP => self.st.page = Page::Library,
            // Kotlin 那边已经 finish 掉 Activity；这里再兜一次底，防止某些机型没退
            back::CLOSE => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }

        // 窄屏（手机 / 小窗口）走触摸优先的形态：单行胶囊筛选 + 悬浮导航 + 整页详情
        let compact = ctx.screen_rect().width() < 760.0;
        self.top_bar(ctx, &t, compact);
        let on_list = matches!(self.st.page, Page::Library);
        if compact && on_list {
            self.chips_row(ctx, &t);
        }
        // 详情是整页（仅窄屏），此时不留导航；宽屏详情挂在右侧，导航照常
        let nav = !(compact && matches!(self.st.page, Page::Detail(_)));
        if !compact {
            self.side_bar(ctx, &t);
            self.detail_side(ctx, &t);
        }
        // 侧栏 / 详情面板都排完之后的剩余区域就是「内容区」，导航以它为居中基准
        let content = ctx.available_rect();
        self.content = content;
        // 胶囊导航浮在内容之上，列表要给它留出底部空间，否则最后一行永远被压着
        self.body(ctx, &t, compact, if nav { 78.0 } else { 0.0 });
        if nav {
            self.bottom_nav(ctx, &t, content);
        }
        self.handle_shot(ctx);
    }
}

fn arg_value(name: &str) -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == name {
            return args.next();
        }
        if let Some(v) = a.strip_prefix(&format!("{name}=")) {
            return Some(v.to_string());
        }
    }
    None
}

/// Android 抽帧桥初始化：`ndk-context` 由 android-activity 在启动时填好，
/// 这里把 JavaVM 与 Activity 交给核心库，之后视频封面就能用系统解码器取帧。
#[cfg(target_os = "android")]
fn android_setup() {
    let ctx = ndk_context::android_context();
    let ok = xarch::android_thumb::install(ctx.vm().cast(), ctx.context());
    xarch::util::log(if ok {
        "Android 抽帧桥已就绪"
    } else {
        "Android 抽帧桥初始化失败，视频封面将退回占位"
    });
    // Android 上 exe 所在目录只读，存档根目录换成应用私有目录
    match xarch::android_thumb::files_dir() {
        Some(dir) => {
            let root = dir.join("x-likes");
            xarch::config::set_runtime_root(root.clone());
            xarch::util::log(&format!("Android 存档目录：{}", root.display()));
        }
        None => xarch::util::log("取不到应用私有目录，存档将失败"),
    }
}

fn root_arg() -> Option<std::path::PathBuf> {    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--root" {
            return args.next().map(std::path::PathBuf::from);
        }
        if let Some(v) = a.strip_prefix("--root=") {
            return Some(std::path::PathBuf::from(v));
        }
    }
    None
}

/// 顶部只留路径的最后两段，避免长路径把工具栏挤爆。
fn short_path(p: &str) -> String {
    let parts: Vec<&str> = p.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    if parts.len() <= 2 {
        p.to_string()
    } else {
        format!("…\\{}", parts[parts.len() - 2..].join("\\"))
    }
}

/// 桌面入口（`src/main.rs` 只负责调用它）。
pub fn run_desktop() -> eframe::Result<()> {
    eframe::run_native(
        "x-archive-native",
        base_options(),
        Box::new(|cc| Ok(Box::new(NativeApp::new(cc)))),
    )
}

/// Android 入口。
///
/// `android-activity`（由 winit 的 `android-native-activity` 特性引入）会把这个
/// `android_main` 挂到 `ANativeActivity_onCreate` 上；eframe 必须拿到 `AndroidApp`
/// 才能建窗口，所以选项里要把它塞进去。
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
// AndroidApp 是 android-activity 的不透明句柄，跨 FFI 传它正是官方入口的写法
#[allow(improper_ctypes_definitions)]
pub extern "C" fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let mut opt = base_options();
    opt.android_app = Some(app);
    // 手机上没有「窗口尺寸」这个概念，交给系统按屏幕算
    opt.viewport = egui::ViewportBuilder::default()
        .with_title("X 点赞存档")
        .with_min_inner_size([320.0, 400.0]);
    if let Err(e) = eframe::run_native(
        "x-archive-native",
        opt,
        Box::new(|cc| Ok(Box::new(NativeApp::new(cc)))),
    ) {
        xarch::util::log(&format!("Android 启动失败：{e}"));
    }
}

/// 桌面与 Android 共用的基础选项；`android_app` 只在 Android 上补。
fn base_options() -> eframe::NativeOptions {
    let size = arg_value("--size")
        .and_then(|s| {
            let mut it = s.split(['x', 'X', ',']);
            let w = it.next()?.trim().parse::<f32>().ok()?;
            let h = it.next()?.trim().parse::<f32>().ok()?;
            Some([w, h])
        })
        .unwrap_or([1180.0, 780.0]);
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            // 最小尺寸按手机来：阈值 760 以下的紧凑形态要真的能用，桌面也允许拖窄
            .with_min_inner_size([360.0, 480.0])
            .with_title("X 点赞存档"),
        ..Default::default()
    }
}
