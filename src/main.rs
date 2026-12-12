#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

//! 桌面入口。界面与任务编排都在 lib 里（`app` / `chrome` / `views`），
//! Android 编译的是同一份代码，只是入口换成 `android_main`。

fn main() -> eframe::Result<()> {
    x_archive_native::run_desktop()
}
