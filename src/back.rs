//! 返回键：桌面按 Esc，Android 按系统返回键，两边都走「详情 → 列表 → 退出」。
//!
//! Android 的返回键在 `android-activity` 的事件队列里，eframe 0.32 没有把它透出来，
//! 所以由 `MainActivity.onBackPressed()` 通过 JNI 问我们一句「这一下该退回列表还是退出」：
//! - 不在根页面：消费掉，退回列表（返回 JNI_TRUE）；
//! - 已在列表：不消费，让 Kotlin 调 `super.onBackPressed()` 正常结束 Activity
//!   （比 `ViewportCommand::Close` 更符合 Android 的生命周期）。

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub const NONE: u8 = 0;
pub const POP: u8 = 1;
pub const CLOSE: u8 = 2;

/// 当前是否停在根页面（列表）。每帧由 `update` 更新。
static AT_ROOT: AtomicBool = AtomicBool::new(true);
/// JNI 回调放的「这一下返回该干什么」，`update` 每帧取一次。
static ACTION: AtomicU8 = AtomicU8::new(NONE);

pub fn set_root(root: bool) {
    AT_ROOT.store(root, Ordering::Relaxed);
}

pub fn take() -> u8 {
    ACTION.swap(NONE, Ordering::AcqRel)
}

/// Kotlin 侧 `NativeBridge.onBack()` 的 JNI 实现。
///
/// 返回值是 `jboolean`（C 里就是 u8，1 表示已消费）。参数是两个指针（JNIEnv*、jclass），
/// 这里用不上——只是为了 ABI 对齐，所以没有引入 jni crate。
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_xarchive_app_NativeBridge_onBack(
    _env: *mut u8,
    _class: *mut u8,
) -> u8 {
    if AT_ROOT.load(Ordering::Relaxed) {
        ACTION.store(CLOSE, Ordering::Release);
        0
    } else {
        ACTION.store(POP, Ordering::Release);
        1
    }
}
