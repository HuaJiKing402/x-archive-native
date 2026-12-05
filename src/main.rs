#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

//! 桌面入口：所有界面代码在 `lib.rs` 里，Android 也从那一份编译。

fn main() -> eframe::Result<()> {
    x_archive_native::run_desktop()
}
