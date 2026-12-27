//! 视频的外部播放：定位本地文件 → 交给系统播放器。
//!
//! 应用内不做解码（内嵌播放器的方案见 `PLAYBACK.md`），这里只回答两个问题：
//! 「这条帖子的第 i 个媒体在哪」和「怎么让系统去播它」。
//!
//! 定位逻辑两端共用，也是内嵌方案将来要用的同一段代码——先把这条路打通，
//! 后面换解码器时不用再碰路径。

use std::path::{Path, PathBuf};

use crate::app::NativeApp;

/// 从帖子 id + 媒体序号找到本地文件；文件不存在（未下载 / 被清理）返回 `None`。
///
/// `Store` 在 tokio 的 `RwLock` 里，UI 线程不持有锁，交给调用方传进来的 runtime
/// 执行一次短读——只读索引和一次 `exists()`，不会卡帧。
pub fn locate(
    rt: &tokio::runtime::Runtime,
    core: &crate::core::App,
    id: &str,
    idx: usize,
) -> Option<PathBuf> {
    rt.block_on(async {
        let s = core.store.read().await;
        let p = s.posts.iter().find(|p| p.id == id)?;
        let m = p.media.get(idx)?;
        let path = s.post_dir(p).join(s.media_name(p, idx, &m.ext));
        path.exists().then_some(path)
    })
}

impl NativeApp {
    /// 点视频块上的按钮：已下载就交给系统播放器，没下到本地就先入队。
    ///
    /// `dl` 是这条帖子已经下载的媒体数——0 表示一项都没有，这时候连试都不用试，
    /// 直接入队，省掉一次必然失败的定位。
    ///
    /// 结果一律走轻提示：以前只写日志，手机上点了没反应也看不出是「没下载」
    /// 还是「播放器打不开」，等于没法排查。
    pub(crate) fn open_video(&mut self, id: &str, idx: usize, dl: usize) {
        if dl > 0 {
            if let Some(path) = locate(&self.rt, &self.core, id, idx) {
                match open(&path) {
                    Ok(()) => {
                        crate::core::log(&format!("外部播放：{}", path.display()));
                        self.say("已交给系统播放器");
                    }
                    Err(e) => {
                        crate::core::log(&format!("外部播放失败：{e}"));
                        self.say(e);
                    }
                }
                return;
            }
            // 索引说下载过，文件却不在（清理工具删了 / 手动移动了）
            self.say("本地文件已不在，重新加入下载");
        } else {
            self.say("还没下载到本地，已加入下载队列");
        }
        let n = self.core.queue.enqueue(&[id.to_string()]);
        crate::core::log(&format!("加入队列：{id}（{n} 条）"));
    }
}

/// 把文件交给系统默认播放器；默认关联打不开时退回已安装的桌面播放器。
///
/// 为什么要有退路：本机 `.mp4` 的默认关联是 UWP「媒体播放器」
/// （`AppXqj98…` / Microsoft.ZuneMusic），在受限会话里 `ShellExecuteW` 直接返回
/// 5（拒绝访问），用户看到的就是「系统播放器打不开」。VLC 这类 Win32 播放器
/// 不经过 UWP 激活，直接 `Command::spawn` 带文件路径最稳。
#[cfg(target_os = "windows")]
pub fn open(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("视频文件不存在：{}", path.display()));
    }
    // 先走系统默认关联：用户自己设了什么默认播放器就用什么
    let shell_err = match shell_open(path) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    let Some((exe, extra)) = find_desktop_player() else {
        return Err(format!(
            "{shell_err}；也没找到可用的桌面播放器（VLC / PotPlayer / mpv / MPC-HC）"
        ));
    };
    crate::core::log(&format!(
        "默认关联打不开（{shell_err}），改用桌面播放器：{}",
        exe.display()
    ));
    let mut cmd = std::process::Command::new(&exe);
    cmd.args(extra);
    cmd.arg(path);
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("{shell_err}；改用 {} 也失败：{e}", exe.display()))
}

/// 走系统默认关联打开。
#[cfg(target_os = "windows")]
fn shell_open(path: &Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    let file = wide(path.as_os_str());
    let verb = wide(OsStr::new("open"));
    // 走 Win32 而不是 cmd：不用自己处理路径里的空格 / 中文 / &
    let ret = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // 返回值 > 32 才算成功，小于等于 32 是错误码（0 = 内存不足，2 = 找不到文件，
    // 5 = 拒绝访问，31 = 没有关联…）
    let code = ret as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("系统播放器打不开（ShellExecute 返回 {code}）"))
    }
}

/// 桌面播放器候选：可执行文件名、附加参数、常见安装位置（相对 Program Files）。
///
/// 顺序按「格式覆盖 + 稳定性」排：VLC 最稳；PotPlayer / mpv / MPC-HC 次之。
#[cfg(target_os = "windows")]
const DESKTOP_PLAYERS: &[(&str, &[&str], &[&str])] = &[
    (
        "vlc.exe",
        &["--no-qt-updates-notif"],
        &["VideoLAN\\VLC\\vlc.exe"],
    ),
    (
        "PotPlayerMini64.exe",
        &[],
        &["DAUM\\PotPlayer\\PotPlayerMini64.exe"],
    ),
    (
        "PotPlayerMini.exe",
        &[],
        &["DAUM\\PotPlayer\\PotPlayerMini.exe"],
    ),
    ("mpv.exe", &[], &["mpv\\mpv.exe"]),
    ("mpc-hc64.exe", &[], &["MPC-HC\\mpc-hc64.exe"]),
    ("mpc-hc.exe", &[], &["MPC-HC\\mpc-hc.exe"]),
    (
        "ffplay.exe",
        &["-loglevel", "error"],
        &["ffmpeg\\bin\\ffplay.exe"],
    ),
];

/// 找第一个装了的桌面播放器。
#[cfg(target_os = "windows")]
fn find_desktop_player() -> Option<(PathBuf, &'static [&'static str])> {
    let dirs = program_dirs();
    for &(exe, args, rels) in DESKTOP_PLAYERS {
        // 安装器登记的 App Paths：VLC 装在 D 盘等非默认目录时靠它
        if let Some(p) = app_paths(exe) {
            return Some((p, args));
        }
        for base in &dirs {
            for &rel in rels {
                let p = base.join(rel);
                if p.is_file() {
                    return Some((p, args));
                }
            }
        }
    }
    None
}

/// `Program Files` / `Program Files (x86)`：App Paths 没登记（便携版）时的兜底。
#[cfg(target_os = "windows")]
fn program_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(v) = std::env::var(var) {
            let p = PathBuf::from(v);
            if p.is_dir() && !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    dirs
}

/// 读 `App Paths\<exe>` 的默认值：HKLM（32/64 位视图）与 HKCU，返回第一个存在的文件。
#[cfg(target_os = "windows")]
fn app_paths(exe: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let sub = format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe}");
    let wow = format!("SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe}");
    for (root, key) in [
        (HKEY_LOCAL_MACHINE, sub.as_str()),
        (HKEY_CURRENT_USER, sub.as_str()),
        (HKEY_LOCAL_MACHINE, wow.as_str()),
    ] {
        if let Some(p) = reg_default(root, key) {
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// 读注册表某个键的默认字符串值；键不存在 / 读失败返回 `None`。
#[cfg(target_os = "windows")]
fn reg_default(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: &str,
) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW};
    let sub: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = [0u16; 1024];
    let mut bytes = (buf.len() * std::mem::size_of::<u16>()) as u32;
    // lpvalue = null 读默认值；不传 RRF_NOEXPAND，REG_EXPAND_SZ 由系统展开环境变量
    let rc = unsafe {
        RegGetValueW(
            root,
            sub.as_ptr(),
            std::ptr::null(),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if rc != 0 || bytes == 0 {
        return None;
    }
    let n = (bytes as usize / 2).saturating_sub(1).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..n]);
    let s = s.trim().trim_matches('"').trim();
    (!s.is_empty()).then(|| PathBuf::from(s))
}

#[cfg(target_os = "macos")]
pub fn open(path: &Path) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("拉起播放器失败：{e}"))
}

// Android 也算 unix，必须显式排掉，否则和下面那份定义撞名
#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
pub fn open(path: &Path) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("拉起播放器失败：{e}"))
}

/// Android：通过 JNI 让 Kotlin 用 `ACTION_VIEW` + 自定义 `ContentProvider` 打开。
///
/// 文件在应用私有目录里，别的应用读不到，必须经 provider 授权（`FLAG_GRANT_READ_URI_PERMISSION`）。
///
/// 传给 Kotlin 的是**相对存档根目录**的路径，不是绝对路径：Kotlin 侧的根目录要用
/// `getExternalFilesDir()` 自己算（Rust 这边同样的来源），两边各自拼各自的前缀，
/// 就不怕 `filesDir`（内部目录）与外部目录不是同一棵树这种坑。
#[cfg(target_os = "android")]
pub fn open(path: &Path) -> Result<(), String> {
    use crate::android_jni::{call_static, find_app_class, take_string, with_env};
    use jni::objects::JValue;

    let root = crate::core::root();
    let rel = path
        .strip_prefix(&root)
        .map_err(|_| format!("文件不在存档目录内：{}", path.display()))?
        .to_string_lossy()
        .replace('\\', "/");

    with_env(|env| {
        let cls = find_app_class(env, "com.xarchive.app.OpenBridge")?;
        let jrel = env
            .new_string(&rel)
            .map_err(|e| format!("路径转 JNI 字符串失败（{rel}）：{e}"))?;
        // 返回 String?：null = 已经交给系统播放器，非 null = 失败原因（直接显示给用户）
        let v = call_static(
            env,
            &cls,
            "openVideo",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&jrel)],
        )?;
        match take_string(env, v)? {
            None => Ok(()),
            Some(msg) => Err(msg),
        }
    })
}

#[cfg(test)]
mod tests {
    /// `ShellExecuteW` 的返回码判定：不存在的文件应当返回错误而不是静默成功。
    /// 这条不弹窗口（0/2 都是"没打开"），可以在无人值守的构建里跑。
    #[cfg(windows)]
    #[test]
    fn missing_file_is_an_error() {
        let err = super::open(std::path::Path::new("C:/__x_archive_no_such_dir__/x.mp4"));
        assert!(err.is_err(), "不存在的文件不该被当成打开成功");
    }

    /// 能找到的桌面播放器必须是真的存在的文件；没有装播放器时允许找不到。
    #[cfg(windows)]
    #[test]
    fn discovered_player_is_an_existing_file() {
        if let Some((p, _)) = super::find_desktop_player() {
            assert!(p.is_file(), "探测到的播放器路径不存在：{}", p.display());
        }
    }
}
