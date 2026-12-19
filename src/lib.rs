//! 原生版入口（桌面 + Android 共用一份界面代码）。
//!
//! 业务逻辑全部来自 `xarch`，这个 crate 只负责画和串联任务：
//!
//! | 模块 | 职责 |
//! |---|---|
//! | `app` | `NativeApp` 状态、构造、`eframe::App::update` |
//! | `chrome` | 顶栏 / 侧栏 / 筛选胶囊 / 悬浮导航 / 内容区装配 |
//! | `views` | 各页面的绘制（列表、详情、作者、下载、导入、导出、设置、关于） |
//! | `state` | 与绘制无关的 UI 状态机（页面、筛选、导入导出阶段） |
//! | `import` / `export` | 跨线程的任务编排（解析、抓取、写库、写归档） |
//! | `player` | 外部播放：按帖子 id 定位本地视频并交给系统播放器 |
//! | `thumbs` | 缩略图后台解码与纹理 LRU |
//! | `back` / `import_bridge` / `export_bridge` | Android 的系统返回键与 JNI 桥 |
//! | `args` | 命令行与截图回归开关 |
//! | `theme` | 颜色与字体 |

mod app;
#[cfg(target_os = "android")]
mod android_jni;
mod args;
mod back;
mod chrome;
mod core;
mod export;
#[cfg(target_os = "android")]
mod export_bridge;
mod import;
#[cfg(target_os = "android")]
mod import_bridge;
mod player;
mod prelude;
mod state;
mod theme;
mod thumbs;
mod views;

use args::arg_value;
use eframe::egui;

pub(crate) use app::NativeApp;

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
        core::log(&format!("Android 启动失败：{e}"));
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

