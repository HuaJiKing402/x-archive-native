//! Android 文件选择器桥（SAF）。
//!
//! Rust 侧通过 JNI 调 Kotlin 的 `ImportBridge.pick()` 打开系统文档选择器；
//! 用户选完文件后 Kotlin 把内容复制进应用 cache，这边每帧 `take_picked()` 取一次路径。
//! 走 JNI 而不是给 Activity 加 View：整个 UI 都是 egui 自绘的，没有原生控件可挂。

use crate::android_jni::{call_static, find_app_class, take_string, with_env};

const CLASS: &str = "com.xarchive.app.ImportBridge";

/// 打开系统文件选择器。结果异步到达，由 `take_picked()` 在后续帧取。
pub fn pick() -> Result<(), String> {
    with_env(|env| {
        let cls = find_app_class(env, CLASS)?;
        call_static(env, &cls, "pick", "()V", &[])?;
        Ok(())
    })
}

/// 选择 xarc 归档；结果与 JSON 一样从 `take_picked()` 取。
pub fn pick_archive() -> Result<(), String> {
    with_env(|env| {
        let cls = find_app_class(env, CLASS)?;
        call_static(env, &cls, "pickArchive", "()V", &[])?;
        Ok(())
    })
}

/// 取走 Kotlin 侧准备好的 JSON / 归档路径；没有结果时返回 `None`。
pub fn take_picked() -> Option<String> {
    with_env(|env| {
        let cls = find_app_class(env, CLASS)?;
        let v = call_static(env, &cls, "takePicked", "()Ljava/lang/String;", &[])?;
        take_string(env, v)
    })
    .ok()
    .flatten()
}
