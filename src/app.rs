//! 应用状态与主循环。
//!
//! 这里只放 `NativeApp` 本身、构造与 `eframe::App::update`；顶栏 / 筛选胶囊 / 导航这些
//! 界面构件在 `chrome`，导入导出这类跨线程的活儿各自在 `import` / `export`，
//! 命令行与截图回归参数在 `args`。给 `NativeApp` 挂方法的 impl 分散在这些模块里，
//! 所以字段一律 `pub(crate)`。

use crate::prelude::*;

#[cfg(target_os = "android")]
fn android_setup() {
    let ctx = ndk_context::android_context();
    let ok = crate::core::android::install(ctx.vm().cast(), ctx.context());
    crate::core::log(if ok {
        "Android 抽帧桥已就绪"
    } else {
        "Android 抽帧桥初始化失败，视频封面将退回占位"
    });
    // Android 上 exe 所在目录只读，存档根目录换成应用私有目录
    match crate::core::android::files_dir() {
        Some(dir) => {
            let root = dir.join("x-likes");
            crate::core::android::set_runtime_root(root.clone());
            crate::core::log(&format!("Android 存档目录：{}", root.display()));
        }
        None => crate::core::log("取不到应用私有目录，存档将失败"),
    }
}

pub(crate) struct NativeApp {
    /// 核心库句柄（缩略图 worker 也在用它）
    pub(crate) core: Arc<App>,
    /// 缩略图缓存 + 后台解码
    pub(crate) thumbs: thumbs::Thumbs,
    /// 下载 worker 跑在这个 runtime 上，必须和窗口同寿命
    pub(crate) rt: tokio::runtime::Runtime,
    pub(crate) st: UiState,
    pub(crate) styled_for_dark: Option<bool>,
    /// `--shot <png>`：跑几帧后把窗口内容存成图片再退出，用于回归检查
    pub(crate) scroll_to: Option<f32>,
    pub(crate) shot_path: Option<std::path::PathBuf>,
    pub(crate) shot_state: (u32, bool, bool),
    pub(crate) shot_last: (f32, f32),
    pub(crate) shot_stable: u32,
    /// `--theme dark|light`：覆盖系统主题，只用于截图回归
    pub(crate) force_dark: Option<bool>,
    /// 系统栏安全区（逻辑点）：(顶部, 底部)。桌面上恒为 0；
    /// Android 上要等首帧之后 WindowInsets 才分发下来，所以每帧问、拿到非零就缓存。
    pub(crate) insets: (f32, f32),
    /// 内容区（窗口去掉右侧详情面板之后的那块）。悬浮导航以它为居中基准，
    /// 这样窄屏、宽屏、带详情面板三种形态下按钮都不会跑偏。
    pub(crate) content: egui::Rect,
    /// 下载队列的快照，每帧刷新（队列只保留未完成的任务，量很小）
    pub(crate) jobs: Vec<Job>,
    /// 导入页状态（来源、预览、异步结果）
    pub(crate) import: ImportUi,
    /// 导出页状态（范围、密码、进度、异步结果）
    pub(crate) export: ExportUi,
    /// 上一帧队列是否还在跑：用来捕捉「刚跑完」这个瞬间，好在之后重读库状态
    pub(crate) was_busy: bool,
}

impl NativeApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);

        // Android：把 JavaVM / Activity 交给核心库，抽帧走系统解码器（见 core::android）
        #[cfg(target_os = "android")]
        android_setup();

        if let Some(p) = root_arg() {
            crate::core::set_root(&p);
        }

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        let (core, warning) = rt.block_on(async { crate::core::open(crate::core::root()) });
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
            Some("gone") => Filter::Gone,
            _ => st.filter,
        };
        if arg_value("--page").as_deref() == Some("detail") {
            if let Some(&i) = st.visible().first() {
                st.page = Page::Detail(i);
                st.selected = Some(i);
            }
        }
        // 截图回归用：直接落到第一条「含视频」的帖子，用来检查播放按钮
        if has_flag("--detail-video") {
            if let Some(&i) = st
                .visible()
                .iter()
                .find(|&&i| st.rows[i].media_kinds.iter().any(|k| k == "video"))
            {
                st.page = Page::Detail(i);
                st.selected = Some(i);
            }
        }
        // 截图回归用：直接落到作者 / 设置页
        match arg_value("--page").as_deref() {
            Some("recs") => st.page = Page::Recs,
            Some("authors") => st.page = Page::Authors,
            Some("downloads") => st.page = Page::Downloads,
            Some("import") => st.page = Page::Import,
            Some("export") => st.page = Page::Export,
            Some("settings") => st.page = Page::Settings,
            Some("about") => st.page = Page::About,
            Some("stats") => st.page = Page::Stats,
            _ => {}
        }

        // 截图回归用：作者页的排序方式
        if let Some(sort) = arg_value("--author-sort").as_deref() {
            st.author_sort = match sort {
                "count" => state::AuthorSort::Count,
                "affinity" => state::AuthorSort::Affinity,
                _ => state::AuthorSort::Alpha,
            };
        }
        // 截图回归用：模拟点开前 N 条，给 affinity 造点真实数据（验证"点开"排序）
        if let Some(n) = arg_value("--observe").and_then(|v| v.parse::<usize>().ok()) {
            for i in 0..n.min(st.rows.len()) {
                st.observe(i);
            }
        }
        // 截图回归用：启动就把未存档的排进队列，好截到「有任务」的下载页
        if has_flag("--enqueue") {
            let ids: Vec<String> = st
                .rows
                .iter()
                .filter(|r| r.downloadable())
                .map(|r| r.id.clone())
                .collect();
            let n = core.queue.enqueue(&ids);
            crate::core::log(&format!("[--enqueue] 加入 {n} 条"));
        }

        let mut app = Self {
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
            jobs: Vec::new(),
            import: ImportUi::default(),
            export: ExportUi::default(),
            was_busy: false,
        };
        // `--import-file`：截图回归用，启动即开始解析指定 JSON / xarc 归档
        if let Some(path) = arg_value("--import-file") {
            if path.ends_with(".xarc") {
                let pw = arg_value("--password").unwrap_or_default();
                app.import.source = state::ImportSource::Archive;
                app.import.archive_path = path.clone();
                app.import.archive_password = pw.clone();
                app.start_read_archive(path, pw);
            } else {
                app.start_read_path(path);
            }
        }
        // `--export-file`：截图回归用，启动即导出到指定路径
        if let Some(path) = arg_value("--export-file") {
            app.export.pending_json = path.ends_with(".json");
            let pw = arg_value("--password").unwrap_or_default();
            app.export.encrypt = !pw.is_empty();
            app.export.password = pw.clone();
            app.export.confirm = pw;
            app.export.acknowledge = true;
            app.start_export(path);
        }
        app
    }

    /// 截图模式：等界面稳定几帧 → 请求截图 → 收到后写 PNG → 退出。
    ///
    /// 必须等窗口尺寸稳定：eframe 在窗口还没真正拿到 surface 时收到截图请求，
    /// 会按 inner_size = 0 去 `read_pixels`，在 chunks_exact(0) 上 panic。
    pub(crate) fn handle_shot(&mut self, ctx: &egui::Context) {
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

    /// 排队中 + 下载中的任务数（导航红点、按钮可用性都看它）。
    pub(crate) fn live_jobs(&self) -> usize {
        self.jobs
            .iter()
            .filter(|j| {
                JobState::of(&j.status).is_busy()
            })
            .count()
    }

    /// 队列从「在跑」变「空闲」之后重读一次库快照：
    /// 下载完的帖子要立刻显示成「已存档」，否则列表还停在旧状态。
    pub(crate) fn reload_rows(&mut self) {
        let fresh = self.rt.block_on(UiState::load(&self.core));
        self.st.rows = fresh.rows;
        self.st.authors = fresh.authors;
        self.st.root = fresh.root;
        self.st.recount();
        // 下标可能随重排失效，详情页退回它的来路（列表或推荐），不要一律回列表
        if matches!(self.st.page, Page::Detail(_)) {
            self.st.page = self.st.detail_from;
        }
        self.st.selected = None;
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

        // 队列快照：只保留未完成的任务，量小，每帧取一次没负担。
        // 任务刚跑完的那一帧顺手重读库，让「已存档」立刻生效。
        self.jobs = self.core.queue.open_jobs();
        let busy = self.live_jobs() > 0;
        if self.was_busy && !busy {
            self.reload_rows();
        }
        self.was_busy = busy;
        if busy || self.st.page == Page::Downloads {
            // 下载页要看到进度在动，队列在跑时其它页也别停在旧帧
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }

        // 导入页：候选文件首次进入时扫一次；拖文件进来直接读取
        self.poll_import(ctx);
        self.poll_export(ctx);
        if self.st.page == Page::Import && self.import.candidates.is_empty() {
            self.scan_candidates();
        }
        if self.st.page == Page::Import {
            let dropped = ctx.input(|i| i.raw.dropped_files.clone());
            if let Some(path) = dropped.first().and_then(|f| f.path.clone()) {
                self.start_read_path(path.to_string_lossy().into_owned());
            }
        }

        // Android：系统栏高度每帧同步一次（旋转后状态栏/手势条的方位会变）。
        // 一次静态 JNI 调用，代价可忽略；取不到时保留上一次的值。
        #[cfg(target_os = "android")]
        {
            if let Some((top, bottom)) = crate::core::android::system_bars_px() {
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
        let back_to = match self.st.page {
            // 详情退回「来路」（列表或推荐），其它页按层级退
            Page::Detail(_) => Some(self.st.detail_from),
            p => p.back_target(),
        };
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

        // 窄屏（手机 / 小窗口）走触摸优先的形态：整页详情；宽屏详情挂在右侧面板
        let compact = ctx.screen_rect().width() < 760.0;
        self.top_bar(ctx, &t, compact);
        let on_list = matches!(self.st.page, Page::Library);
        // 筛选胶囊：手机在列表页显示；宽屏列表与右侧详情面板共用（详情面板是叠加的，
        // 列表还在下面，筛选项不该随点开详情一起消失）。从推荐点开的详情左侧是推荐页，
        // 推荐不参与筛选，所以不显示。不再有宽屏左侧栏。
        let filterable = on_list
            || (!compact
                && matches!(self.st.page, Page::Detail(_))
                && self.st.detail_from != Page::Recs);
        if filterable {
            self.chips_row(ctx, &t);
        }
        // 详情是整页（仅窄屏），此时不留导航；宽屏详情挂在右侧，导航照常
        let nav = !(compact && matches!(self.st.page, Page::Detail(_)));
        if !compact {
            self.detail_side(ctx, &t);
        }
        // 顶栏 / 筛选 / 详情面板都排完之后的剩余区域就是「内容区」，导航以它为居中基准
        let content = ctx.available_rect();
        self.content = content;
        // 胶囊导航浮在内容之上，列表要给它留出底部空间，否则最后一行永远被压着
        self.body(ctx, &t, compact, if nav { 78.0 } else { 0.0 });
        if nav {
            self.bottom_nav(ctx, &t, content);
        }
        // 轻提示画在最上层（播放失败原因、入队反馈都走它）
        self.toast(ctx, content, nav);
        self.handle_shot(ctx);
    }
}

impl NativeApp {
    /// 把「已失效」的帖子全部重查一遍：清标记 → 落盘 → 重新入队。
    ///
    /// 存在的理由很具体：失效的判定依据换过一次（原先按 403，现在只认 404），
    /// 早先被误标的帖子得有个能自己恢复的出口。清标记后它们回到「未下载」，
    /// 下成功了索引里的 `gone` 也会被核心库的队列顺手置回 false。
    pub(crate) fn recheck_gone(&mut self) {
        let ids: Vec<String> = self
            .st
            .rows
            .iter()
            .filter(|r| r.gone)
            .map(|r| r.id.clone())
            .collect();
        if ids.is_empty() {
            self.say("没有标为失效的帖子");
            return;
        }

        // 界面先动：这几条立刻回到「未下载」，筛选也切过去，用户能看见它们进了队列
        for r in self.st.rows.iter_mut() {
            if r.gone {
                r.gone = false;
            }
        }
        self.st.recount();
        self.st.filter = Filter::Pending;

        let want: std::collections::HashSet<String> = ids.iter().cloned().collect();
        let core = self.core.clone();
        self.rt.spawn(async move {
            let mut s = core.store.write().await;
            let mut changed = 0usize;
            for p in s.posts.iter_mut() {
                if p.gone && want.contains(&p.id) {
                    p.gone = false;
                    changed += 1;
                }
            }
            if changed > 0 {
                if let Err(e) = s.save() {
                    crate::core::log(&format!("清除失效标记失败：{e}"));
                }
            }
        });

        let n = self.core.queue.enqueue(&ids);
        self.say(format!("已重查 {n} 条：能下就下，下不到就留在未下载"));
        crate::core::log(&format!("重查失效：{n} 条已入队"));
    }
}
