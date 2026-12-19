//! 核心库适配层——整个 crate 唯一允许 `use xarch` 的地方。
//!
//! 业务逻辑（索引、队列、抓图、归档、配置）都在 `x-posts-manager`（crate 名 `xarch`）。
//! 以前各模块直接写 `xarch::...`，调用点散在十个文件里；换核心库、改函数签名、
//! 或者给某个操作加一层兼容逻辑时，得满项目找。现在统一收口到这里：
//!
//! - **类型**：`App` / `Post` / `Job` / `Sync` / `Spec` / `Meta` / `Thumb` 等重新导出；
//! - **状态常量**：`JobState` 把 `xarch::queue` 的字符串常量收成一个 enum，
//!   视图层不再直接比字符串；
//! - **操作**：`log` / `open` / `root` / `now_stamp` / `parse_text` 等薄封装；
//! - **平台相关**：Android 的 JNI 能力放在 `android` 子模块，桌面端整块不编译。
//!
//! 约定：其它模块只 `use crate::core::*;`，不要直接引用 `xarch`。
//! 想让某个核心库调用换行为，只改这里。

use std::path::{Path, PathBuf};
use std::sync::Arc;

// ── 重新导出的类型 ────────────────────────────────────────────────────────
pub(crate) use xarch::App;
pub(crate) use xarch::archive::{
    ArchiveReader, ArchiveWriter, EntryIndex, Meta, ReadOptions, WriteOptions,
};
pub(crate) use xarch::model::Post;
pub(crate) use xarch::queue::Job;
pub(crate) use xarch::thumb::Thumb;
pub(crate) use xarch::xapi::{Spec, Sync};

// ── 归档格式常量 ──────────────────────────────────────────────────────────
pub(crate) use xarch::archive::{
    KIND_INDEX, KIND_MD, KIND_MEDIA, KIND_META, KIND_THUMB, METHOD_DEFLATE,
};

// 展示层判定规则由核心库统一提供，两端共用同一份。
pub(crate) use xarch::view::{BadgeKind, Filter, JobState, PostState};

// ── 操作封装 ──────────────────────────────────────────────────────────────
/// 写日志。核心库统一走这里，便于以后换日志实现。
pub(crate) fn log(msg: &str) {
    xarch::util::log(msg);
}

pub(crate) fn now_stamp() -> String {
    xarch::util::now_stamp()
}

/// 打开存档目录，返回核心句柄 + 索引告警。
pub(crate) fn open(root: PathBuf) -> (Arc<App>, Option<String>) {
    xarch::App::open(root)
}

pub(crate) fn root() -> PathBuf {
    xarch::config::root()
}

pub(crate) fn set_root(p: &Path) {
    xarch::config::set_root(p);
}

pub(crate) fn cached_spec() -> Option<Spec> {
    xarch::config::cached_spec()
}

pub(crate) fn save_spec(spec: &Spec) {
    xarch::config::save_spec(spec);
}

pub(crate) fn parse_text(text: &str) -> Result<Vec<Post>, String> {
    xarch::model::parse_text(text)
}

pub(crate) fn parse_input(text: &str, cached: Option<&Spec>) -> Result<Spec, String> {
    xarch::xapi::parse_input(text, cached)
}

/// 抓取远端帖子，进度写回 `state`。
pub(crate) async fn fetch_all(
    app: &App,
    spec: &Spec,
) -> Result<Vec<Post>, String> {
    xarch::xapi::fetch_all(&app.client, spec, app.sync.clone()).await
}

/// 取一帧缩略图（含视频抽帧回退）。
pub(crate) async fn load_thumb(
    app: &App,
    id: &str,
    idx: usize,
    force: bool,
    want_frame: bool,
) -> Option<Thumb> {
    xarch::thumb::load(app, id, idx, force, want_frame).await
}

/// Android 专属桥接。桌面端整块不编译，调用方也用 `#[cfg(target_os = "android")]` 包住。
#[cfg(target_os = "android")]
pub(crate) mod android {
    use std::path::PathBuf;

    pub(crate) fn install(vm: *mut jni::sys::JavaVM, activity: *mut std::ffi::c_void) -> bool {
        xarch::android_thumb::install(vm, activity)
    }

    pub(crate) fn files_dir() -> Option<PathBuf> {
        xarch::android_thumb::files_dir()
    }

    pub(crate) fn set_runtime_root(path: PathBuf) {
        xarch::config::set_runtime_root(path);
    }

    pub(crate) fn system_bars_px() -> Option<(f32, f32)> {
        xarch::android_thumb::system_bars_px()
    }
}
