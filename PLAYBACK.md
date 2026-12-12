# 视频内嵌播放设计（桌面 Vulkan Video / Android MediaCodec）

## 结论先给

| | 桌面（Windows） | Android |
|---|---|---|
| 解码 | `gpu-video` 0.5 的 `BytesDecoderH264`（Vulkan Video，H.264） | Kotlin `MediaCodec`（`video/avc`）+ `ImageReader` |
| 声音 | `ffmpeg` 侧车管道 → `cpal` | `MediaCodec`（AAC）→ `AudioTrack` |
| 帧到屏幕 | NV12 → RGBA（CPU）→ `egui::TextureHandle` | YUV_420_888 → RGBA（CPU）→ 同一条纹理路径 |
| 时钟 | 音频已播采样数；无音轨退回墙钟 | `AudioTrack.getPlaybackHeadPosition()` |
| 共同点 | 一帧一个 RGBA 纹理、`ui.painter().image()` 画；只有一个播放器实例 | 同左 |

**关键取舍：不切 eframe 的 wgpu 后端。** `gpu-video` 的零拷贝路径需要 wgpu 30，而 eframe 0.32 钉的是 wgpu 25；
为了一个视频把整个渲染后端换掉不划算。v1 用 `BytesDecoderH264`（输出 `RawFrameData { frame: Vec<u8> (NV12), width, height }`），
在 CPU 上转成 RGBA 再交给 egui——720p30 的成本约 1~2 ms/帧，完全够用。真到不够再考虑零拷贝。

---

## 1. 现状与事实基线

- 目前**没有播放能力**：`xarch::thumb::load(..., want_frame=true)` 取第 1 秒一帧当封面，视频块画个播放三角。
  详情页 `views/detail.rs` 也只是把每个媒体按比例纵向排开。
- 真实库 **507 条视频，全部 mp4，URL 里全是 `/avc1/`（H.264）**，分辨率 720×1280 或 1280×720，码率 ~2.1 Mbps。没有 HEVC/AV1。
- 本机 Vulkan 能力已实测（`vulkaninfo`）：
  - AMD Radeon RX 5700 XT，驱动 26.11.2 → 有 `VK_KHR_video_decode_h264` rev 9
  - Intel UHD 770，驱动 101.7088 → 有 h264/h265/av1
  - 两台设备都满足 Vulkan Video 的前提；但**扩展存在 ≠ 能解这个 profile**，M0 要用 `VideoDevice::decode_capabilities()` 再确认。
- 存档里已经有原文件：`<root>/<sn>/status/<id>_NN.mp4`；`Store::post_dir/media_name/names` 能定位。
- `gpu-video` 0.5 的现实约束：
  - 解码**只支持 H.264**（HEVC 解码 ❌、AV1 解码 ❌）；正好覆盖我们的库。
  - 输入是**Annex-B 字节流**（官方示例用 `ffmpeg -bsf:v h264_mp4toannexb` 转），mp4 里是 AVCC，需要自己转。
  - 依赖 `ash` + `vk-mem`，Windows/Linux/macOS 都支持；API 仍是 0.x，锁定版本。

## 2. 总体架构

```
                    ┌─────────────── UI（egui 主线程）───────────────┐
                    │ views/video.rs   详情页里的视频块 + 控制条      │
                    │ player::PlayerUi 播放状态 / 纹理 / 错误         │
                    └───────▲──────────────────────────┬────────────┘
                            │ PlayerEvent::Frame        │ Cmd::Play/Pause/Seek
                    ┌───────┴──────────┐      ┌─────────▼──────────┐
                    │  帧队列(最多 6)   │      │   命令通道(mpsc)    │
                    └───────▲──────────┘      └─────────┬──────────┘
        ┌───────────────────┴─────────┐       ┌─────────▼──────────────────┐
        │ 桌面：player/desktop.rs      │       │ Android：player/android.rs  │
        │  mp4 解封装 → AVCC→Annex-B   │       │  JNI → Kotlin McPlayer      │
        │  → gpu-video 解码（独立线程）│       │  MediaCodec → ImageReader   │
        │  NV12 → RGBA                 │       │  YUV → RGBA                 │
        │  音频：ffmpeg 管道 → cpal    │       │  音频：MediaCodec → AudioTrack│
        └──────────────────────────────┘       └────────────────────────────┘
```

三件事必须分开线程：**解码**（阻塞）、**音频输出**（实时回调）、**UI**（16 ms 一帧）。
UI 线程只做两件轻活：把最新一帧 `TextureHandle::set()` 上传、按音频时钟决定"现在该显示哪一帧"。

## 3. 桌面流水线

### 3.1 解封装（`mp4` crate）

不用 ffmpeg 解封装，因为需要 PTS 与关键帧表用于 seek：

- `Mp4Reader::read_header` → 找 `video/avc` 轨道，取 `avcC`（SPS/PPS）、`stts/stss/stsz`（每帧 PTS 与关键帧）。
- 逐帧读 `sample_bytes`，得到 AVCC 格式（4 字节长度前缀）的 NAL 序列 + `pts`（`Timescale` 换算成 ms）。
- **AVCC → Annex-B**：每个 NAL 前换成 `00 00 00 01`；在第一个 IDR 前插入 `avcC` 里的 SPS/PPS（同样带起始码）。
  这是 `h264_mp4toannexb` 做的事，自己写约 30 行。
- 兜底：若 mp4 是分片（moof）或解析失败，退回 `ffmpeg -i in.mp4 -c:v copy -bsf:v h264_mp4toannexb -f h264 -` 管道，代价是没有 PTS（按帧率推算）。

### 3.2 解码（`gpu-video`）

```rust
let instance = VideoInstance::new()?;
let adapter  = instance.create_adapter(&VulkanAdapterDescriptor::default())?;
let device   = adapter.create_device(&VulkanDeviceDescriptor::default())?;
// M0 探针：device.decode_capabilities().h264 里是否有 baseline/main/high
let mut dec  = device.create_bytes_decoder_h264(
    DecoderParameters::default(),
    move |f| { let _ = tx.try_send(f); },   // 回调里只搬运，不做重活（官方明确警告）
)?;
```

- 解码线程循环：`dec.decode(EncodedInputChunk { data: &annexb, pts: Some(pts) })`，EOS 后 `dec.flush()`。
- `max_in_flight_submissions` 默认值会让 `decode` 在队列满时阻塞——正好当背压用，但必须在独立线程。
- **seek**：重建 decoder（毫秒级），从目标点前最近的关键帧开始送，丢弃 PTS 小于目标的帧。
- 错误（profile 不支持 / 驱动拒绝）：整条链路降级到 §7 的回退。

### 3.3 NV12 → RGBA

`RawFrameData.frame` 是 `w*h*3/2` 的 NV12。转换要点：

- BT.709 limited range（X 的 mp4 基本都是），整数近似：
  `R = 1.164(Y-16) + 1.793(V-128)`、`G = 1.164(Y-16) - 0.213(U-128) - 0.533(V-128)`、`B = 1.164(Y-16) + 2.112(U-128)`。
- 输出 `Vec<u8>` RGBA（alpha 恒 255，egui 要 premultiplied? `ColorImage::from_rgba_unmultiplied` 会处理）。
- 720p 一帧 921k 像素，单线程约 1~2 ms；先不做 SIMD，慢的话再用 `std::simd` 或查表。
- 顺带在这里做**缩放**：目标宽超过显示宽度 2 倍时才降采样（手机上 720p 正好，不缩）。

### 3.4 声音（ffmpeg 侧车 + cpal）

- 命令：`ffmpeg -ss <seek_s> -i in.mp4 -vn -ac 2 -ar 48000 -f s16le pipe:1`，stdout 读进环形缓冲。
  理由：aac 解码 + 重采样 + seek 全部交给 ffmpeg，代码量最小；ffmpeg 本项目已在用（抽帧），
  打包版是否自带再单独决定，没有就静音播放并在控制条上标出来。
- `cpal` 以 48 kHz 立体声开输出流，回调从环形缓冲取样本；**时钟 = 已写出的样本数 − 输出缓冲延迟**。
- 暂停：停止从管道读（让 ffmpeg 阻塞在写），时钟冻结；恢复时继续读。
- 无音轨：静音 + 墙钟。

### 3.5 音画同步

- **音频为主时钟**。解码线程产出的帧进 `VecDeque<Frame>`（上限 6 帧）。
- UI 每帧取"PTS ≤ 时钟 + 16 ms 的最新一帧"；落后超过 80 ms 的帧直接丢（避免追帧时快进感）。
- 暂停/拖动时清空队列，时钟同步跳变。

## 4. Android 流水线（MediaCodec）

架构：**Java 侧负责解码与音频输出，Rust 只收帧与时钟**——比在 Rust 里手写 JNI 调 MediaCodec 稳得多。

### 4.1 Kotlin `McPlayer`

`android/app/src/main/kotlin/com/xarchive/app/player/McPlayer.kt`

1. `MediaExtractor` 设数据源（本地 mp4 路径）。
2. 视频：选 `video/avc` 轨道 → `MediaCodec.createDecoderByType` →
   `ImageReader.newInstance(w, h, ImageFormat.YUV_420_888, 3)` → `configure(format, imageReader.surface, null, 0)` → `start()`。
   一个专用 `HandlerThread` 收 `onImageAvailable`，把 Y/U/V 三个 plane（含 `rowStride`/`pixelStride`）
   拷进一个复用的 direct ByteBuffer，回调 Rust：`nativeOnFrame(ptr, w, h, strideY, strideUV, ptsUs)`。
   > 为什么不用 SurfaceTexture 零拷贝：那需要把 OES 纹理画进 eframe 的 GL 上下文（paint callback + 线程内建纹理），
   > 是 v2 的优化项。ImageReader 每帧 720p 约 1.4 MB 拷贝，手机上完全可接受。
3. 音频：选 `audio/mp4a-latm` → `MediaCodec` → PCM 16bit → `AudioTrack`（`MODE_STREAM`，48 kHz 立体声），
   `write()` 阻塞写自带节流。
4. 时钟：`AudioTrack.getPlaybackHeadPosition() / sampleRate`；无音轨用 `System.nanoTime()` 基准。
5. 控制：`play/pause/seekTo/release/setVolume`；`seekTo` 用 `MediaExtractor.seekTo(us, SEEK_TO_PREVIOUS_SYNC)` + `codec.flush()`。

### 4.2 JNI 契约（与 `import_bridge`/`export_bridge` 同一套模式）

Rust → Kotlin（静态方法，`ndk-context` 拿 `JavaVM`）：

| 方法 | 说明 |
|---|---|
| `open(String path) -> long` | 返回原生句柄，内部建 extractor/codec/audio |
| `play(long h)` / `pause(long h)` | |
| `seek(long h, long ms)` | |
| `volume(long h, float v)` | |
| `close(long h)` | 释放 codec / ImageReader / AudioTrack |
| `position(long h) -> long` | 音频时钟（ms） |
| `duration(long h) -> long` | |

Kotlin → Rust（`external fun`）：`nativeOnFrame(...)`、`nativeOnPrepared(durMs, w, h)`、`nativeOnEos()`、`nativeOnError(msg)`。
帧回调只做「拷进 `Mutex<VecDeque<Frame>>` + `request_repaint`」，不碰 GL。

### 4.3 生命周期

- 进入详情页并点播放才创建；离开详情、切页、应用 `onPause` 一律 `close`（手机硬件解码器只有 2~4 个实例）。
- 屏幕旋转：宽高变化 → 重建 ImageReader（v1 直接 close 再 open，回到 0 位置）。
- 音频焦点：v1 不申请 focus，`onPause` 即暂停——避免和别人抢。

## 5. 与 egui 的集成

- **纹理**：一个 `egui::TextureHandle`，`set(ColorImage, TextureOptions::LINEAR)` 原地更新；
  尺寸变化时重建。`ui.painter().image(tex.id(), rect, uv, Color32::WHITE)` 按 cover/fit 画。
- **重绘节奏**：播放中 `ctx.request_repaint_after(Duration::from_millis(16))`；暂停时停止请求。
- **只有一个播放器**：`NativeApp.player: Option<Player>`，key 为 `(post_id, media_idx)`；换 key 先 `close` 旧的。
- **不引入新页面**：视频块就在详情页里；"全屏"= `PlayerUi.fullscreen`，此时详情页只画视频 + 控制条，导航隐藏。

## 6. UI 与交互

详情页每个视频块（`views/video.rs`）：

```
┌──────────────────────────────┐
│                              │
│         [封面/首帧]           │  ← 未开始：中间一个播放圆钮 + 时长
│              ▶  0:42         │
│ ▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁ │  ← 播放中：底部 44pt 控制条（进度/时间/音量/全屏）
└──────────────────────────────┘
```

- 点击画面 = 播放/暂停；控制条拖动 = seek（拖动时只更新数字，松手才 `seek` 到目标）。
- 未下载：整块显示"下载后可播放"+ 一个「加入下载」按钮（复用 `queue.enqueue`）。
- 解码失败：显示原因 + 「用系统播放器打开」兜底（桌面 `ShellExecute`、Android `ACTION_VIEW`）。
- 键盘：空格播放/暂停、←/→ 5 秒、Esc 退出全屏。

## 7. 回退与错误

| 情况 | 行为 |
|---|---|
| GPU 无 `VK_KHR_video_decode_h264` 或 profile 不支持 | 桌面退回 `ffmpeg -i in.mp4 -f rawvideo -pix_fmt rgba -` 软解管道（帧率不受控，但能看） |
| 非 H.264（HEVC/AV1） | 同上，走 ffmpeg 软解；UI 标"软解" |
| Android 机型解不了（`MediaCodec` 创建失败） | 提示 + 转 §7.1 外部播放器 |
| 文件缺失 / 校验不符 | 提示「需要重新下载」并入队 |
| 音频解码失败 | 静音播放，控制条上标「无声音」 |

能力探测做一次、缓存结果：`--probe-video` 子命令打印各 adapter 的 h264 支持与 profile，日志里也写一行。

### 7.1 外部播放器（旁路 + 兜底）

> **实现状态（2026-12-10 01:35）**：本条已落地，作为当前唯一可用的播放方式，
> **已在荣耀 AAK-AN00 真机跑通**（拉起 `com.hihonor.hnvideoplayer` 正常播放，返回应用状态无异常）。
> 入口是详情页视频块右上角的按钮（未下载时文案为「下载」）；`--detail-video` 可直接截到这条。
> 桌面 `src/player.rs`（`locate` + `open`），Android 侧 `OpenBridge.kt` + `VideoProvider.kt`
> （自写 ContentProvider，不引 androidx）。内嵌播放器（§3~§5）尚未开始。
>
> **真机上踩到的三个坑（改这块代码前务必看）：**
>
> 1. **存档根目录不是 `context.filesDir`。** Kotlin 侧用 `filesDir` 拼出的是内部私有目录
>    `/data/user/0/<pkg>/files`，而用户把库拷在外部目录
>    `/sdcard/Android/data/<pkg>/files`（= `getExternalFilesDir(null)`），
>    Rust 侧 `xarch::android_thumb::files_dir()` 用的正是后者。前缀校验于是永远不成立，
>    每个视频都被判「越界」而静默失败。现在**只传相对路径**，两边各用 `getExternalFilesDir()` 算根。
> 2. **`NewStringUTF` 会被残留的挂起异常毒死。** 只要线程上有一个没清的 pending exception，
>    之后每次 `env.new_string` 都失败，报错只有一句 "Java exception was thrown"。
>    赃物来自 `android_thumb::load_class()`——`loadClass` 抛 `ClassNotFoundException` 时
>    直接 `?` 返回、没清异常。修法：`load_class` 里 `exception_check` + `exception_clear`，
>    并且 `player::open` 进场先清一次，失败时把异常 `toString()` 读出来当错误文案。
> 3. **不能靠 `FindClass` 找应用类。** 从 native 线程发起时用的是启动类加载器，`com.xarchive.app.*`
>    不在搜索范围内。必须走 `Activity.getClassLoader().loadClass(...)` 再 `CallStaticMethod`。
>
> 另外：`openVideo` 的返回值从 `Boolean` 改成了 `String?`（null = 成功，否则是失败原因），
> 配合新加的底部轻提示（`chrome/toast.rs`）把原因直接显示给用户——以前只写日志，
> 手机上点了没反应根本没法排查。

定位：不是主路径，但**建议先做**——它只要几十行，却能把「从帖子 id 定位本地 mp4」这段最容易出错的前置逻辑先验证掉；
后面内嵌播放器读的是同一段路径解析。

**路径解析（两端共用，`player/locate.rs`）**

```rust
// 输入：帖子 id + 媒体序号；输出：本地 mp4 路径
let store = core.store.read().await;
let post  = store.posts.iter().find(|p| p.id == id)?;   // 未下载/被清理 → None
let dir   = store.post_dir(post);
store.names(post)                                        // 目录里的文件名
    .into_iter()
    .find(|n| n.starts_with(&format!("{id}_{:02}", idx + 1)) && n.ends_with(".mp4"))
    .map(|n| dir.join(n))
```

**桌面**

- 依赖 `opener`（一个 crate，Windows 走 `ShellExecuteW`，不闪黑框，路径含空格/中文都稳）。
- `opener::open(path)` 一行；失败时把错误写进 `PlayerUi.error`。
- 系统播放器由用户自己定（影音、PotPlayer、Films & TV 都行），不需要我们管格式。

**Android**

- `FileProvider.getUriForFile(ctx, "com.xarchive.app.fileprovider", file)`
  → `Intent(ACTION_VIEW).setDataAndType(uri, "video/mp4").addFlags(FLAG_GRANT_READ_URI_PERMISSION)`。
- 需要在 `AndroidManifest.xml` 加 `<provider android:name="androidx.core.content.FileProvider" android:authorities="com.xarchive.app.fileprovider" android:exported="false" android:grantUriPermissions="true">`，
  配 `res/xml/file_paths.xml` 暴露 `<files-path name="xlikes" path="x-likes/"/>`。
  这会给 build 引入 `androidx.core:core`（约 1 MB 的 aar，只用到 FileProvider）。
- 不引 androidx 的替代：自己写 ~40 行 `ContentProvider` + `ParcelFileDescriptor.open`，`getType` 返回 `video/mp4`。
  v1 建议先用官方实现，省得踩 `openFile` 的 flags 细节。
- `ActivityNotFoundException`（有些机型的系统镜像没有视频播放器）→ 提示「没有可用的播放器」，不要静默失败。

**入口与交互**

- 详情页视频块右上角一个 `↗`（"用系统播放器打开"），与中间的播放键分开，全屏时也在。
- 未下载时该按钮变成「加入下载」；下载完成后回到 `↗`。
- 播放期间应用不做任何暂停/隐藏处理——我们只是把文件交给别人打开。

**代价（这也是它只能当旁路的原因）**

离开应用、无进度记忆、无时间轴与逐帧、Android 可能没装播放器、桌面会多一个窗口。
好处是**零解码依赖、任何编码都能播**，在驱动不支持、文件是 HEVC 或 `MediaCodec` 创建失败时，
它是唯一能让用户"看到内容"的手段。

**验收**：详情页点 `↗` 1 秒内拉起系统播放器并开始播放；文件缺失时按钮显示「加入下载」而不是报错。

## 8. 性能预算（720p30 基准）

| 环节 | 成本 |
|---|---|
| Vulkan 解码 + GPU→CPU 回读（NV12 1.4 MB/帧） | 回读 ~42 MB/s，解码本身硬件 |
| NV12→RGBA | ~1.5 ms/帧（单线程） |
| 纹理上传（RGBA 3.7 MB/帧） | ~110 MB/s，GPU 带宽足够 |
| 音频（48k 立体声 s16） | 192 KB/s，可忽略 |
| 目标 | 播放时单核占用 < 15%，UI 仍保持 60 fps |

如果上传成为瓶颈：把上传尺寸压到显示像素的 1.5 倍以内（720p 在手机上本来就是 1:1）。

## 9. 代码落点

```
src/player/mod.rs         Player trait、PlayerUi、命令/事件枚举、帧结构
src/player/locate.rs      从帖子 id 找本地媒体文件（内嵌与外部播放器共用）
src/player/external.rs    交给系统播放器（桌面 opener / Android FileProvider）
src/player/desktop.rs     mp4 解封装、AVCC→Annex-B、gpu-video 解码、NV12→RGBA、ffmpeg 音频、cpal
src/player/android.rs     JNI 调用与帧队列（cfg(target_os="android")）
src/views/video.rs        视频块绘制 + 控制条（纯绘制，返回 VideoAction）
src/views/detail.rs       把视频块接进去（替换现在的静止帧 + 序号）
src/chrome/body.rs        处理 VideoAction（播放/暂停/seek/全屏/入队）
src/state.rs              PlayerUi 字段（播放中位置、时长、错误、全屏）
src/args.rs               --probe-video
Cargo.toml                gpu-video(0.5, default-features=false)、mp4、cpal
android/…/player/McPlayer.kt、PlayerBridge.kt、native-lib 注册
```

核心库 `xarch` 不需要改（`store` 已有定位文件的接口）；只可能在 `thumb`/`util` 里补一个"取这个帖子第 i 个媒体的本地路径"的小助手。

## 10. 里程碑与验收

| | 内容 | 验收 |
|---|---|---|
| M0 | 能力探针 + 解封装 spike | `--probe-video` 在本机打印 AMD/Intel 的 h264 caps；能打印 mp4 的帧数与关键帧 |
| M0.5 ✅ | 外部播放器 + 路径解析 | 详情页点按钮能拉起系统播放器；未下载时按钮变「下载」并入队 |
| M1 | 桌面静音播放 | 详情页点视频能连续播放、暂停、拖动；帧率不掉（无音频时钟时用墙钟） |
| M2 | 桌面音频与同步 | 有声音、口型对得上；暂停/继续不漂；seek 后 200 ms 内出画面 |
| M3 | 桌面打磨 | 全屏、键盘、错误态、软解回退；720p30 单核 < 15% |
| M4 | Android 播放 | 真机（荣耀 AAK-AN00）能播、能暂停、能拖；切页立即停并释放 |
| M5 | 回退与边界 | 无 GPU 支持机型走软解/系统播放器；未下载、损坏文件都有明确提示 |

## 11. 风险

| 风险 | 影响 | 应对 |
|---|---|---|
| `gpu-video` 仍是 0.x，三次破坏性升级 | 升级要改代码 | 锁 `=0.5`，封装在自己的 `player::desktop` 里 |
| Windows 驱动报扩展但不支持具体 profile | 解码失败 | M0 就 probe；失败切 ffmpeg 软解 |
| `mp4` crate 读不了分片 mp4 | 少数文件不能播 | 退回 ffmpeg 解封装管道（无 PTS，按帧率推算） |
| 音频依赖外部 ffmpeg | 没装就没声音 | 静音 + 提示；后续可换纯 Rust（symphonia） |
| 手机 ImageReader 走 CPU 转换较慢 | 掉帧 | 降分辨率解码（`MediaFormat.KEY_MAX_WIDTH/HEIGHT`）；v2 换 SurfaceTexture 零拷贝 |
| 硬件解码器实例有限 | 多个播放器会失败 | 全局单实例，切走即释放 |

## 12. 明确不做

- 字幕、倍速、循环、画中画、投屏。
- 边下边播（HTTP 流式）、HLS/DASH。
- HDR / 10bit / AV1 解码（`gpu-video` 目前不支持解码侧）。
- 视频编辑、逐帧导出。
