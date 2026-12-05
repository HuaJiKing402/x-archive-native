# Android 工程（M7 起步）

用系统 `MediaMetadataRetriever` 抽视频首帧，替代桌面端的外部 `ffmpeg`。Rust 侧对应
`x-posts-manager/src/android_thumb.rs`，Kotlin 侧是 `Thumbnailer.kt`。

## 为什么不用 ffmpeg

- `ffmpeg-next` 要链接 C 库：本机那份 gyan `full_build` 是 `--enable-gpl`，链接即传染 GPL；动态库 223 MB，静态库不提供。
- Android 交叉编译 FFmpeg 是另一个工程（每个 ABI 单独编），而系统自带解码器一行就能取帧。
- 同一条抽帧语义，桌面走进程、Android 走 JNI，核心库只在 `thumb.rs` 里分了两个 `extract_frame`。

## 前置

| 组件 | 版本 | 说明 |
|---|---|---|
| Android SDK | platform 34 + build-tools | `ANDROID_HOME` 指过去 |
| NDK | 26+ | `ANDROID_NDK_HOME`；或用 `$ANDROID_HOME/ndk/<ver>` |
| Rust target | `aarch64-linux-android` | `rustup target add aarch64-linux-android` |
| cargo-ndk | 最新 | `cargo install cargo-ndk` |
| Gradle | 8.x | 仓库没带 wrapper，用系统 `gradle` 或 Android Studio 打开 |

## 构建

```bash
./android/build.sh
# 产物：android/app/build/outputs/apk/release/app-release.apk
adb install -r android/app/build/outputs/apk/release/app-release.apk
```

`build.sh` 做两件事：`cargo ndk ... build --release` 产出 `libx_archive_native.so` 到
`jniLibs/arm64-v8a/`，再交给 Gradle 打包。

## 接线要点（改坏了会直接打不开）

1. **`android:hasCode="true"`**：`Thumbnailer` 是 Kotlin 类，声明 false 时系统不挂载应用
   class loader，Rust 的 `loadClass` 会抛 `ClassNotFoundException`。
2. **`android.app.lib_name` 必须等于 `x_archive_native`**：对应 `libx_archive_native.so`，
   写错表现为启动即退出、logcat 有 `Unable to find native library`。
3. **存档根目录**：Android 上 `exe_dir()` 是只读的 `.so` 目录，`android_setup()` 会把
   `config::set_runtime_root()` 指到 `getExternalFilesDir(null)/x-likes`，不写配置文件。
4. **抽帧时序**：`install()` 必须早于第一次抽帧。现在放在 `NativeApp::new` 开头，
   此时 `ndk-context` 已被 android-activity 填好。

## 验证抽帧是否真的通了

```bash
# 1. 启动应用，日志里应看到：
adb logcat -s x-archive | grep -E "抽帧|存档目录"
#    期望：Android 抽帧桥已就绪 / Android 存档目录：/storage/emulated/0/Android/data/com.xarchive.app/files/x-likes

# 2. 打开库，滚动到任一视频卡片（先让它请求一次封面对应的缩略图）
# 3. 看缓存目录有没有新的 jpg：
adb shell ls -l /storage/emulated/0/Android/data/com.xarchive.app/files/x-likes/_data/thumbs | tail
```

若 `_data/thumbs` 里出现 `<推文ID>_01.jpg` 且大小 > 1 KB，说明 JNI 抽帧成功。
若日志有「抽帧桥初始化失败」或 `ClassNotFoundException`，先检查上面第 1、2 条。

## 已知限制

- **只处理本地文件**：未下载的视频返回 false（`setDataSource` 对 pbs 直链还要 UA/Referer，
  成功率低），由上层退回官方图或占位。
- **HEVC/AV1**：取决于设备解码器，老机器可能取不到帧；Kotlin 侧失败会退回第 0 帧再试一次。
- **未签名发布**：当前 release 用 debug 签名，便于侧载；上架需换正式签名。
- **本机未实测**：开发机没有 SDK/NDK，以上代码通过 `jni 0.21` 的类型检查，但没在真机跑过。
