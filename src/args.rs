//! 命令行参数与截图回归开关。
//!
//! 这些参数只服务于「造一帧可复现的画面」：`--size` / `--theme` / `--page` /
//! `--shot` 等，正式使用时一个都不需要。

/// 纯开关参数（不带值），比如 `--enqueue`。
pub(crate) fn has_flag(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

pub(crate) fn arg_value(name: &str) -> Option<String> {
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
pub(crate) fn root_arg() -> Option<std::path::PathBuf> {
    let mut args = std::env::args().skip(1);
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
pub(crate) fn short_path(p: &str) -> String {
    let parts: Vec<&str> = p.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    if parts.len() <= 2 {
        p.to_string()
    } else {
        format!("…\\{}", parts[parts.len() - 2..].join("\\"))
    }
}

