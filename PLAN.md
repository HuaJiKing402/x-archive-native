# x-archive-native 项目规划

用 Rust 原生 GUI 重做 X 点赞存档的界面层，Windows / macOS / Linux 同一份源码，产物是单个可执行文件，不需要浏览器、不需要系统 WebView、不需要 Node。

**结论先给**：核心逻辑（抓取、索引、下载队列、缩略图、Markdown）已经与 HTTP 层解耦，可以直接复用；要新写的只有界面。选 **eframe / egui 0.32.3 + OpenGL(glow)**，release 实测 3.52 MB，预计净新增代码 3000~3500 行，分 7 个里程碑，其中 M0（核心抽成 lib）不改变现有发布物。

---

## 1. 目标、不变量、非目标

### 目标

1. 与 Web 版**共享同一份核心代码**：同一套 `posts.json`、同一套磁盘布局、同一套下载与重试逻辑。
2. 界面为原生窗口，深色/浅色跟随系统，信息架构与当前 Web 版一致（库 / 作者 / 详情 / 导入 / 下载进度）。
3. 三平台可编译：Windows 10+、macOS 12+、Linux（X11 / Wayland）。
4. 单文件分发：Windows 一个 exe；macOS 一个 .app；Linux 一个 AppImage。
5. 现有 Web 版继续可用，不被替换、不回归（`cargo test` 与两份 e2e 脚本保持通过）。

### 不变量（不能破）

- 磁盘格式：`用户名/status/推文ID.md` + 媒体文件 + `_data/posts.json`，与现版本完全一致，旧库直接打开。
- 幂等：重复下载已存在的文件跳过；`.part` 续传；索引原子写。
- 纯本地：不解析媒体内容，不上传任何数据。

### 非目标

- 不做像素级复刻。CSS 的阴影、模糊、弹簧动画在自绘引擎里只能近似，目标是「同等的信息密度与交互手感」，不是截图 diff 为 0。
- 不内嵌视频播放器（见 §7.4）。
- 不做移动端、不做云同步、不做多用户。
- 不引入 WebView（排除 Tauri 的核心理由之一，见 §3）。

---

## 2. 现状可复用度（已实测）

| 现有模块 | 行数 | 依赖 HTTP / axum | 原生版处置 |
|---|---|---|---|
| `model.rs` | 349 | 否 | 原样复用 |
| `config.rs` | 168 | 否 | 复用，目录策略按平台分支（§9.1） |
| `store.rs` | 586 | 否 | 复用（1 处 `pub(crate)` 改 `pub`） |
| `queue.rs` | 827 | 否 | 复用，进度改为事件推送而非轮询 |
| `xapi.rs` | 490 | 否 | 原样复用 |
| `thumb.rs` | 238 | 是（handler 壳） | 拆成「取图逻辑」+「HTTP handler」，取图逻辑复用 |
| `util.rs` | 219 | 否 | 复用，`open_browser` 换成 `opener` crate |
| `api.rs` | 628 | — | 原生版不需要，Web 版保留 |
| `web/*` | ~1900 | — | 只服务 Web 版 |

实测：`eframe 0.32.3`（glow 后端）在本机全量编译通过并成功开窗，release 产物 3.52 MB；`image 0.25`、`rfd 0.18`、`arboard 3.7`、`dirs 7` 均可用。也就是说这条路不是纸面方案。

---

## 3. 技术选型

| 方案 | 渲染 | 系统依赖 | 包体 | 视觉上限 | 许可 | 结论 |
|---|---|---|---|---|---|---|
| **eframe / egui 0.32.3** | glow(OpenGL)，wgpu 可选 | 无（系统自带 GL） | 实测 ~8 MB（glow）/ ~14 MB（wgpu） | 中高 | MIT/Apache | **首选** |
| iced 0.14 | wgpu | 无 | ~16 MB | 高（圆角/阴影/动画更自然） | MIT | 备选 |
| Slint 1.x | 自绘 + 原生控件 | 无 | ~9 MB | 高 | GPL/LGPL/商业 | 许可风险，排除 |
| Tauri 2 | 系统 WebView | WebView2 / WebKitGTK | 5 MB + WebView | 最高（直接复用现有前端） | MIT/Apache | 不满足「原生」定义，排除 |
| gpui | Metal/DX | — | — | 高 | Apache | 跨平台不完整，排除 |
| Dioxus / Blitz | 自研 | 无 | — | 中 | MIT | 未成熟，排除 |

**为什么是 egui 而不是 iced**：这是一个「一屏上千条数据 + 状态高频变化」的工具型界面。egui 的即时模式省掉了状态同步样板，`ScrollArea::show_rows` 的虚拟滚动开箱即用，1105 条卡片能稳在 60fps；iced 的控件生态需要自己写虚拟网格，工期至少翻倍。代价是 egui 的排版细节不如 CSS 精致，靠自定义 `Frame` + 手工绘制弥补（§7.3）。

**为什么不用 Tauri**：Tauri 本质仍是 WebView + 前端，Windows 依赖 WebView2 运行时、Linux 依赖 WebKitGTK，与「单文件、零运行时依赖」的目标冲突。它是最省事的方案，但不是这次要的东西。

**版本钉在 0.32.3，不追 0.35（实测结论）**：egui 0.35 做了一轮不兼容重构——`eframe::App` 的入口从 `update(&Context, &mut Frame)` 换成了 `ui(&mut Ui, &mut Frame)` 并新增 `logic()`，`TopBottomPanel` / `SidePanel` 合并成了统一的 `Panel`，`Frame` 的构造方式也变了。这套新 API 的示例和文档还没铺开，现在采用等于边猜边写；0.32.3 是 `update(ctx)` + `TopBottomPanel` 的稳定线，我要画的卡片、虚拟网格、图片、主题都能实现。等 0.35 生态成熟再迁，迁移面集中在 `app.rs` 与 `views/`，核心库不受影响。

**依赖配置（实测通过）**：

```toml
[dependencies]
eframe = { version = "0.32", default-features = false, features = ["glow", "default_fonts"] }
# Linux 追加 "x11", "wayland"；需要读屏无障碍再加 "accesskit"
image = { version = "0.25", default-features = false, features = ["jpeg", "png", "webp"] }
rfd = "0.18"      # 文件夹选择 / 消息框
arboard = "3.7"   # 剪贴板读 cURL
opener = "0.8"    # 打开文件、目录、系统播放器
```

注意 eframe 0.32 的默认后端也是 **wgpu**（`default = ["accesskit", "default_fonts", "wayland", "web_screen_reader", "wgpu", "winit/default", "x11"]`），shader 编译与 Vulkan/D3D12 绑定会让编译时间与体积都上一个台阶。选 `glow` 需显式关闭默认特性。

另有一个本机环境坑：`~/.cargo/config.toml` 配了 `rustc-wrapper = "sccache"`，在受限环境里 sccache 会以退出码 5 失败，报错看起来像是"编译器坏了"。构建脚本里必须带 `RUSTC_WRAPPER=` 绕过，否则第一次编译就会卡住。

**探针实测（本机 Windows，2026-12-05）**：

| 项 | 结果 |
|---|---|
| 依赖解析 + 全量编译（glow 后端，debug） | 1 分 57 秒，无错误 |
| 窗口 + OpenGL 上下文 + 中文微软雅黑 | 正常打开，`exit 0` |
| `ScrollArea::show_rows` 虚拟滚动 | 正常 |
| release 产物（`lto="fat"` + `strip` + `panic="abort"` + `opt-level="s"`） | **3.52 MB** |
| 空载冷启动到首帧 | 582 ms |
| 40 张 jpg（320px，Lanczos3）**同步**解码 + 上传 | 2780 ms，约 70 ms/张 |

最后两行是这个方案的直接约束：冷启动的首帧预算里，**图片必须异步**。582 ms 已经是可接受的上限（字体 14 MB 的 ttc 解析占了大头，可再优化到 400 ms 内），而 40 张图同步解码会把首屏拖到 3.4 秒。所以 §8 的解码线程池不是优化项，是必需项：先出骨架与文字，占位图渐进替换，解码在 2 线程上跑，结果回主线程上传纹理（GL 上下文只能在主线程用）。

---

## 4. 架构

三层，核心与两个前端：

```
                    ┌──────────────────────┐
                    │  xarch (lib)         │
                    │  model store queue   │
                    │  xapi thumb config   │
                    └───────┬───────┬──────┘
                            │       │
              ┌─────────────┘       └──────────────┐
              ▼                                    ▼
   ┌────────────────────┐              ┌────────────────────┐
   │  web bin           │              │  native bin        │
   │  axum + 内嵌前端    │              │  eframe + 自绘 UI   │
   │  浏览器访问         │              │  桌面窗口           │
   └────────────────────┘              └────────────────────┘
```

关键决策：**不建 workspace、不移动现有文件**。给 `x-posts-manager` 增加一个 `[lib]` target（`src/lib.rs`，crate 名 `xarch`），`src/main.rs` 仍然是 Web 版的入口；新项目 `x-archive-native/` 通过 `xarch = { path = "../x-posts-manager" }` 依赖它。好处是现有部署脚本、`scripts/e2e.py`、`scripts/ui-check.js`、用户使用的 `X存档工具/x-archive.exe` 全部零改动。

---

## 5. 目录结构（目标态）

```
x-posts-manager/            Web 版 + 核心库（现有目录，扩两个文件）
  Cargo.toml                + [lib] name = "xarch"
  src/lib.rs                新增：模块声明 + App 结构 + pub use
  src/main.rs               改为 Web 入口（变薄）
  src/api.rs                不动
  src/{model,store,queue,xapi,thumb,config,util}.rs   不动

x-archive-native/           原生版（新增）
  Cargo.toml                见 §3 依赖配置（glow 后端）
  build.ps1 / build.sh      带 RUSTC_WRAPPER= 的构建脚本
  src/main.rs               桌面入口（一行：调用 run_desktop）
  src/lib.rs                模块声明 + 桌面 / Android 启动 + 窗口选项
  src/app.rs                NativeApp 状态、构造、eframe::App::update、Android 初始化
  src/chrome/               窗口骨架（实现时按区域拆开，见 README「目录」）
    top.rs                  标题行、搜索胶囊、窄屏筛选 chip
    side.rs                 宽屏左侧栏
    body.rs                 内容区装配 + 按页面分发
    nav.rs                  底部悬浮胶囊导航
  src/state.rs              UI 状态机（页面 / 筛选 / 作者聚合 / 导入导出阶段，无 egui 依赖）
  src/import.rs             导入编排：JSON / cURL / xarc → 预览 → 写库
  src/export.rs             导出编排：元数据 JSON 与 xarc 归档
  src/views/                各页面绘制（list / detail / authors / downloads /
                            import_page / export_page / settings，共用 widgets.rs）
  src/thumbs.rs             图片解码线程 + 纹理 LRU
  src/args.rs               命令行与截图回归开关
  src/back.rs               Android 返回键
  src/import_bridge.rs      Android SAF 选文件
  src/export_bridge.rs      Android SAF 写文件
  scripts/                  原生版自己的验证脚本（截图、基准）
```

---

## 6. 模块迁移映射

| 现位置 | 去向 | 改动 |
|---|---|---|
| `main.rs: App` | `lib.rs` 导出 `xarch::App` | 移动，加 `pub` |
| `api::build_client()` | `util::build_client()` | 移动（原生版也要建客户端） |
| `api::post_view / PostView` | 不需要 | UI 直接读 `Post` + `store`，少一次序列化 |
| `store::has_md_in` | `pub` | 原生版要做同样的过滤 |
| `thumb::get`（handler） | `thumb::resolve` 返回本地路径 | 去掉 HTTP 返回体；缓存文件复用 |
| `queue` 的状态 | `queue::open_jobs()` 已有快照接口 | UI 每帧只在该接口；另加 `watch` 通道实现「有变化才重绘」 |
| `web/app.js` 的 computed（筛选/排序/作者聚合） | `views/library.rs` 的纯函数 | 逻辑等价重写，用 Rust 迭代器 |
| `web/app.js` 的 toast/进度条 | `widgets/toast.rs` + 事件 | 改为事件驱动 |

**新增的核心能力（放 lib，两边都受益）**：

1. `queue::Watch`：任务状态变化时 `tokio::sync::watch` 通知，带宽 `Job` 快照。Web 版可以顺手从轮询改成 SSE（可选，不在本次范围）。
2. `store::snapshot()`：返回 `Arc<Vec<Post>>` 只读快照，避免 UI 每帧持锁 clone 1105 条。
3. `thumb::ensure_local(p, idx) -> Result<PathBuf>`：纯磁盘函数，不再与 HTTP 耦合。

---

## 7. UI 规格

### 7.1 布局

```
┌──────────────────────────────────────────────────────────────┐
│  X 点赞存档   [搜索]        [帖子|作者]  [导入] [设置]  ●●●   │ 56pt 工具栏
├───────────────┬──────────────────────────────┬───────────────┤
│ 全部 1105     │  ┌────┐ ┌────┐ ┌────┐ ┌────┐  │  详情面板      │
│ 未下载  95    │  │card│ │card│ │card│ │card│  │  （可折叠）    │
│ 已存档 1010   │  └────┘ └────┘ └────┘ └────┘  │  380pt        │
│ 有失败  63    │  ┌────┐ ┌────┐ ┌────┐          │  媒体/文本/   │
│ ─────────     │  │card│ │card│ │card│          │  统计/操作    │
│ 作者 659  ▸   │  └────┘ └────┘ └────┘          │               │
└───────────────┴──────────────────────────────┴───────────────┘
   220pt 可折叠          自适应网格 minmax 240pt
```

- 默认窗口 1180×780，最小 900×620；布局在三档宽度下重排（<1000 隐藏侧栏，<760 单列）。
- 卡片网格：列数 = `floor(可用宽 / 260)`，行高固定 300（含图 200 + 文本 100），虚拟滚动按行渲染。
- 详情用右侧 inspector 而不是模态：原生桌面里连续浏览更顺手，且不需要遮罩层。窄窗口下降级为全屏抽屉。

### 7.2 设计令牌（theme.rs）

| 项 | 浅色 | 深色 |
|---|---|---|
| 窗口底 | #FFFFFF | #1C1C1E |
| 卡片 | #FFFFFF / 1px #E5E5EA | #2C2C2E / 1px #3A3A3C |
| 主文本 | #1D1D1F | #F5F5F7 |
| 次文本 | #6E6E73 | #98989D |
| 强调 | #0071E3 | #0A84FF |
| 成功/警告/错误 | #34C759 / #FF9F0A / #FF3B30 | 同色提亮 8% |

字号阶梯 28 / 20 / 15 / 13 / 11；圆角 12（卡片）/ 8（按钮、输入框）/ 999（chip）；间距一律 4 的倍数；卡片阴影 `offset(0,1) blur 3 alpha 6%`（深色改为描边，不投影）。

字体：不内嵌字体文件（省 8~10 MB），运行时按平台栈加载 —— macOS `PingFang SC`、Windows `Microsoft YaHei UI`、Linux `Noto Sans CJK SC`，取不到时退到 egui 默认并记日志（会缺中文，属已知降级）。

### 7.3 egui 上的实现要点

- **卡片**：`egui::Frame` 自定义 `corner_radius` + `shadow` + `inner_margin`，hover 时 `animate_bool` 让阴影加深、`translate` 上移 1px。图片用 `Image` + `TextureHandle`，圆角裁切靠 `uv` + 外部 `Frame` 的 clip。
- **分段控件**：两个 `Button` 放进一个圆角 `Frame`，选中态用填充色块 + `animate_value_with_time` 滑动。
- **虚拟网格**：`ScrollArea::vertical().show_rows(ui, row_h, rows, |ui, range|)`，列数在每帧开头算，行宽不一致时按窗口宽重算 `columns`。
- **文本截断**：`Label::truncate()` + `wrap_mode(Truncate)`，多行正文用 `TextWrapMode::Wrap` 且限制 `max_rows`。
- **中文输入**：依赖 winit 的 IME，需要在 Windows / macOS 实测（§12 风险 R4）。

### 7.4 与 Web 版的能力差异（必须让用户知道）

| 能力 | Web 版 | 原生版 |
|---|---|---|
| 视频播放 | HTML5 `<video>`，内嵌播放 | **用系统默认播放器打开**（`opener`），界面里只显示缩略帧 |
| 文本选中复制 | 浏览器原生 | 支持（`Label::selectable`），但跨卡片多选不支持 |
| 页面缩放 | Ctrl +/- | 整体 UI scale 可调（设置里 80%~150%） |
| 深链接 | `?author=` / `?open=` | 不支持（无 URL 概念），可用命令行参数 `--open <id>` |
| 局域网访问 | 可以（其他设备开浏览器） | 不支持（无 HTTP 服务） |
| 图片高清查看 | 浏览器打开原图 | 双击用系统看图程序打开原文件 |

### 7.5 封面降级（官方图缺失时显示什么）

实测 `F:\x-likes`（1142 帖 / 1589 个媒体）：照片 1122（本来就不依赖官方 thumb，走 `best` 直链）、视频 464（**其中 367 个没有官方封面，79%**）、动图 3（全部没有）。所以视频封面缺失是**常态**，降级不是兜底而是主路径。

| 方案 | 做法 | 额外依赖 | 覆盖 | 短板 |
|---|---|---|---|---|
| A 元信息卡 | 播放图标 + 分辨率 + 类型 + 大小 | 无 | 全部 | 没有画面 |
| B 同帖首图 | 多媒帖用同帖第一张已下载图片 | 无 | 268 个多媒帖 | 只覆盖多媒帖 |
| C 动图首帧 | `image` 解 GIF 第一帧，缩到 320 | 无（纯 Rust） | 全部 gif | 只对 gif 有效 |
| D 作者主色 | 取作者已下载图主色做底 | 需算色并缓存 | 所有 | 纯装饰，与内容无关 |
| E 抽帧 | 桌面 `ffmpeg` 进程 / Android 系统解码器 | 桌面需装 ffmpeg | 已下载视频 | 没装或未下载时无效 |

推荐链路（真实画面优先，其次真实信息，最后才是装饰）：

```
官方图 → B 同帖首图 → E 抽帧 → C 动图首帧 → A 元信息卡 → 纯色占位
```

D 不默认开启：纯色会让人以为「有图」，点开却是空的，不如老实显示参数。
A 的「时长」目前拿不到（`Media` 只有 `w/h/bitrate`），要显示需纯 Rust 解析 mp4 `moov`（约 0.5 天），首版先只显示分辨率与大小。

**为什么不引入 `ffmpeg-next`**：实测 `ffmpeg-sys-next 8.1.0` 在本机第一步就因缺 `pkg-config` panic；更硬的阻碍是——本机 gyan `full_build` 带 `--enable-gpl`，链接即传染 GPL；核心 7 个 DLL 合计 223 MB，单文件分发不成立；Android 交叉编译 FFmpeg 成本远高于收益（系统自带解码器）。因此：桌面继续走进程调用，Android 走 JNI（§9.3）。

---

## 8. 线程模型与数据流

```
主线程 (GUI, eframe::App::update)
  ├─ 读 UI 状态（无锁）
  ├─ 每帧取 queue 快照 + store 快照（Arc，不 clone）
  ├─ 处理事件队列（下载完成 / 抓取进度 / 图片解码完成）
  └─ request_repaint 只在有事件时触发（省电）

tokio runtime (2~4 worker)
  ├─ queue: 3 个下载 worker
  ├─ xapi: 分页抓取
  └─ thumb: 官方图下载 / ffmpeg 截帧

解码线程池 (2 线程, 仅 CPU)
  └─ image::open → 缩放到 ≤320px → RGBA bytes → channel

GPU 纹理
  └─ 主线程 ctx.load_texture()，LRU 上限 128 张（≈52 MB）
```

事件用 `crossbeam-channel` 或 `std::sync::mpsc`（GUI 侧无 async），tokio 侧用 `tokio::sync::mpsc::UnboundedSender` + `ctx.request_repaint()` 唤醒。**不做 900ms 轮询**——这是原生版相对 Web 版的直接收益：下载进度是推送的，空闲时 CPU 占用为 0。

---

## 9. 跨平台

### 9.1 目录策略

| 平台 | 配置/实例文件 | 默认存档目录 |
|---|---|---|
| Windows | exe 同目录（保持便携） | `文档/X 点赞存档` 或用户上次选择 |
| macOS | `~/Library/Application Support/XArchive/`（.app 内只读） | 同上 |
| Linux | `$XDG_CONFIG_HOME/x-archive/` | `~/X 点赞存档` |

现有 `xpm-config.json` 若存在于 exe 旁，优先读取（迁移友好）。

### 9.2 平台差异处理

| 事项 | 处理 |
|---|---|
| 打开文件/目录 | `opener` crate，替代现在的 `cmd /c start` |
| 文件名非法字符 | 沿用 `dir_safe`，额外过滤 Windows 保留名（CON/PRN/AUX/NUL/COM1-9/LPT1-9） |
| 单实例 | 沿用端口锁 47831；二次启动时尝试激活已有窗口（Windows `SetForegroundWindow`、macOS `NSRunningApplication`，Linux 尽力而为），失败则提示后退出 |
| 视频封面 | 找系统 ffmpeg（现逻辑），找不到就只用官方图 + 占位 |
| 高 DPI | 用 `pixels_per_point`，图片按 DPR×2 取纹理 |
| 打包 | Windows: exe + zip；macOS: `cargo-bundle` + 未签名（用户右键打开）；Linux: AppImage |

---

### 9.3 Android

这是本轮新增的硬约束，不是「顺手也编一个」。它改变三件事：交互形态、文件访问、构建链。

**交互形态（重新设计，信息量不变）**

| 形态 | 桌面（≥860pt） | 手机（<600pt） |
|---|---|---|
| 主视图 | 侧栏 + 卡片网格 + 右侧详情 | 单列列表 + 顶部搜索 + 底部筛选 chips |
| 详情 | 右侧 inspector | 全屏页面栈，返回键 / 手势返回 |
| 作者 | 侧栏列表 | 独立页面 |
| hover | 卡片抬升 | 改为按下态高亮 |
| 点击区 | 36~40pt | ≥48dp，卡片整块可点 |
| 滚动 | 滚轮 | 触摸拖动 + 惯性 |

好消息是 M1 的列数算法（`floor(可用宽 / 260)`）在 360dp 宽度下自然退化成单列，不需要第二套布局代码；要补的是「详情从侧栏换成页面栈」这一层导航。

**文件访问（真正的难点）**

Android 11+ 的分区存储不允许直接 `std::fs` 写公共目录。三个选项：

| 方案 | 能否直接 `std::fs` | 用户成本 | 上架 Google Play | 结论 |
|---|---|---|---|---|
| app 私有目录 `Android/data/<pkg>/files` | 能 | 零权限，但文件管理器/其他 App 访问受限，卸载即删 | 可以 | **Android 首版用这个 + 导出** |
| `MANAGE_EXTERNAL_STORAGE` 全盘权限 | 能 | 用户要去系统设置手动授权 | 受限（需申请豁免） | 侧载版可选 |
| SAF 选目录（`ACTION_OPEN_DOCUMENT_TREE`） | 不能，每个文件走 `ContentResolver` | 一次授权，可长期访问 | 可以 | 合规路线，但要写 JNI 桥，+3~4 天 |

**已定（2026-12-05）**：私有目录 + 导出。Obsidian 把该目录加进库即可，先不啃 SAF 全量读写。

**已实现（代码就位，待真机验证）**：

| 文件 | 作用 |
|---|---|
| `x-posts-manager/src/android_thumb.rs` | Rust 侧：`install()` 保存 JavaVM/Activity 全局引用，`frame()` 经 JNI 调桥，`files_dir()` 取私有目录 |
| `x-archive-native/android/app/src/main/kotlin/com/xarchive/app/Thumbnailer.kt` | Kotlin 侧：`MediaMetadataRetriever` 取帧 → 缩放 → 写 `.part` 再改名 |
| `x-posts-manager/src/thumb.rs` | `extract_frame` 分两个 cfg 实现：桌面 ffmpeg 进程 / Android JNI |
| `x-posts-manager/src/config.rs` | 新增 `set_runtime_root()`：Android 上把根目录指到私有目录，不写只读的 exe 目录 |
| `x-archive-native/src/main.rs` | `android_setup()`：窗口创建后立刻 install 桥 + 设置根目录 |

两个容易踩的接线点：Manifest 里 `android:hasCode` 必须为 `true`（Kotlin 类才可见），`android.app.lib_name` 必须等于 `x_archive_native`（对应 `libx_archive_native.so`）。Rust 侧不能直接 `FindClass`——后台线程的 class loader 不对，得走 Activity 的 `getClassLoader().loadClass()`，代码里已经这么写。

类型层面已用 `jni 0.21` 在桌面探针验证过（`call_static_method` 的 `JClass` 转换、`JValue` 移出、`get_string` 的临时借用都踩过一遍），但**没有真机/模拟器实测**。

**其他平台差异**

- 字体：`/system/fonts/NotoSansCJK-Regular.ttc` + `NotoColorEmoji.ttf`，不内嵌。
- 权限：`INTERNET`；Android 13+ 若写公共媒体目录还需 `READ_MEDIA_IMAGES`。
- 生命周期：`onPause` 暂停下载（后台被系统杀会留 `.part`，续传逻辑本来就是为这个设计的）。
- 渲染：`glow` 走 GLES，`eframe` 的 `android-native-activity` feature + `NativeActivity`。
- 目标 ABI：`arm64-v8a` 为主。
- 构建链：Android SDK 34 + NDK 26 + `cargo-ndk` + Gradle。**本机没有装（`ANDROID_HOME` 为空、无 adb、无 android target），这一环我无法实测**，只能把脚本和清单写好，由你在有 SDK 的机器或 CI 上跑。

### 9.4 由 Android 反推的两条桌面约束

1. 所有业务逻辑不能碰「窗口/鼠标」概念（M0 已经做到），否则手机端要重写。
2. 详情、导入、设置这三块从 M3 起就按「可独立成页」的组件写，桌面把它放进侧栏，手机放进页面栈——同一份代码两种挂载方式。

## 10. 性能预算

| 指标 | 目标 | 手段 |
|---|---|---|
| 冷启动到首屏 | < 600 ms（实测空载 582 ms） | 索引读取与字体加载放后台；首帧先画骨架与计数 |
| 首张图出现 | < 200 ms 后逐张补齐 | 异步解码 + 占位图；先解可见区前 12 张 |
| 单张解码 | < 25 ms（实测 Lanczos3 单线程 70 ms） | 2~4 线程 + 缩放改 `Triangle`，320px 上限 |
| 1105 条滚动 | 60 fps | 虚拟行渲染，只画可见 ~40 张卡 |
| 内存 | < 350 MB | 纹理 LRU 128 张；文本用 `Arc<str>` 共享 |
| 空闲 CPU | ~0% | 事件驱动重绘，无定时轮询 |
| 二进制体积 | < 9 MB（实测 3.52 MB） | `lto = "fat"`、`strip = true`、`panic = "abort"`、`opt-level = "s"` |

---

## 11. 里程碑

### M0 核心抽 lib（已完成 2026-12-05）
- 新建 `src/lib.rs` 导出模块与 `App`、`App::open`、`build_client`；`main.rs` 改薄；`has_md_in` 提为 `pub`。
- 结果：`cargo test --offline` **39 项全绿**（核心库 36 + Web 层 3），release 构建通过，Web 版行为未变。这 36 项测试就是原生版的免费回归网。

### M1 窗口骨架（已完成 2026-12-05，Windows）
- eframe 0.32 + glow、主题令牌、中西日韩字体回退、侧栏 + 工具栏 + 卡片网格（虚拟滚动）、`--root` / `--theme` / `--size` / `--shot` 参数。
- 结果：打开真实库显示 **1142 条**（1058 已存档 / 52 未下载 / 32 纯文字），深浅色跟随系统，1180 与 900 两档宽度布局正常，单张卡片选中/hover 正常，未出现 panic。
- 已知缺口：老挝文变音符等极冷门字符仍显示方块（字体覆盖问题，非代码缺陷）。

### M2 卡片与图片（1.5 天）
- 纹理缓存、解码线程池、缩略图四级回退（本地图 → 缓存封面 → 官方图 → 占位）、两行正文、hover 动效。
- 验收：1105 条滚动稳定 60fps（`--bench-scroll`）；内存 < 350MB；缩略图缺失不刷屏重试。

### M3 详情与作者（1 天）
- 右侧 inspector、媒体轮播（图片）+ 系统播放器打开视频、文本、统计、复制链接、打开所在文件夹、删除。
- 作者视图：659 位作者聚合、点击筛选。
- 验收：与 Web 版逐项功能对照表全部打勾。

### M4 导入与抓取（1 天）
- 粘贴 cURL（全局剪贴板监听 / 快捷键）、抓取进度、JSON 导入、目录切换。
- 验收：真实账号抓 1 页 + 导入 1105 条不卡界面。

### M5 下载与队列联动（1 天）
- 事件驱动进度条、单帖进度、停止全部/停止单帖、失败原因展示、完成后局部刷新。
- 验收：与 Web 版对照，同一批 20 条帖子的最终磁盘结果字节级一致。

### M6 打磨与打包（1.5 天）
- 快捷键（⌘/Ctrl+F、空格预览、Esc、↑↓ 选择）、空状态、toast、设置页、UI scale、错误对话框。
- Windows release 打包；macOS/Linux 给出构建脚本（无机器则标记未实测）。
- 验收：三档窗口宽度无溢出；10 次启停无泄漏；打包产物在干净目录可独立运行。

### M7 Android（3 天 + 环境成本）
- 前置：Android SDK 34、NDK 26、`cargo-ndk`、Gradle（本机缺，需另备）。
- 内容：`android-native-activity` feature 接入、单列列表 + 页面栈导航、触摸点击区与惯性滚动、生命周期暂停下载、私有目录读写 + 导出、APK 打包与 arm64 安装包。
- **部分已完成**：JNI 抽帧桥（Rust + Kotlin）、私有目录根目录切换、Manifest / Gradle / `build.sh` 骨架；**触摸形态已落地**——窄屏单列列表 + 底部筛选 + 整页详情（阈值 760pt），宽屏保持侧栏 + 右侧面板，两种形态共用同一份详情组件。剩下的是打包联调与系统返回键。
- 待办：**Android 系统返回键**。`android-activity` 把 `BackPressed` 放在输入队列里，eframe 0.32 没有透出；需要自定义 `MainActivity : NativeActivity` 覆写 `onBackPressed`，再通过 `#[no_mangle] extern "system"` 导出的 JNI 函数回调 Rust（返回 true 表示已消费）。这段无法在本机验证，先记为 M7 待办，不硬塞进当前构建。
- 验收：真机（或模拟器）能打开一份从桌面拷贝过去的库、能滚动 1000+ 条不卡、能下载一条帖子并写出 md。
- 说明：工具链已装在 `F://Codes//android`（见 `android/README.md`），`cargo ndk` + Gradle 已跑通并产出 arm64 APK；仍缺真机/模拟器，因此「安装后能运行」未验证。SAF 全量读写按需追加 +3~4 天。

**合计约 9 个工作日（M0~M6，Windows 可实测）+ Android 3 天（需 SDK 环境）**。M0、M1 已完成。

---

## 12. 风险登记册

| # | 风险 | 影响 | 对策 |
|---|---|---|---|
| R1 | egui 视觉精致度不及 CSS，「Apple 风格」打折 | 中 | 设计令牌 + 手工绘制卡片；接受近似，不追求像素一致 |
| R2 | 纹理内存失控 | 中 | LRU 128 张 + 320px 上限；提供 `--mem-report` |
| R3 | 中文输入法在 winit/egui 下异常 | 高 | M1 就实测；必要时降级为「在系统文本框输入后粘贴」 |
| R4 | macOS 未签名 .app 被 Gatekeeper 拦 | 中 | 文档给出右键打开说明；不做公证（无开发者账号） |
| R5 | Linux 上 GL 驱动差异（虚拟机/远程桌面） | 中 | 提供 `--wgpu` 后端开关；文档说明 |
| R6 | 与 Web 版行为漂移（两套 UI 同一逻辑） | 高 | 核心逻辑只在 lib 里改，UI 层零业务规则；共用 e2e 夹具 |
| R7 | 虚拟网格在列数变化时滚动跳动 | 低 | 记住锚点帖子 id，重排后 scroll_to |
| R8 | 无 GUI 的 CI 无法跑界面测试 | 中 | 用 `egui_kittest` 做无窗口快照（逻辑与布局），真实窗口靠本机截图 |
| R9 | 现有 Web 版回归 | 高 | M0 之后每步都跑 `scripts/e2e.py` + `ui-check.js` |
| R10 | 依赖体积/许可 | 低 | 只用 MIT/Apache 依赖；避开 Slint(GPL)、ffmpeg 库(分发 LGPL/GPL) |

---

## 13. 验证方案

1. **核心回归**：`cargo test --offline`（39 项）；`scripts/e2e.py`；`scripts/ui-check.js`——每次里程碑都跑，确保 Web 版不掉。
2. **原生逻辑测试**：筛选/排序/作者聚合做成纯函数，补齐单测（目标 +15 项）。
3. **界面快照**：已内建 `--shot <png>`，支持 `--theme light|dark` 与 `--size WxH` 组合，可在无人在场时批量出图做像素回归（M1 已用它验证深浅色 × 两档宽度）。
4. **人工验收**：三档宽度 × 深浅色，对照 §7.4 差异表逐项确认。
5. **性能基准**：`--bench-scroll` 输出帧时间 p95；`--bench-start` 输出首屏耗时；连续 10 次启停测句柄/内存。
6. **数据一致性**：同一份 cURL 分别在 Web 版和原生版下载同样 20 条帖子，比对目录树 + 文件哈希 + md 正文。

---

## 14. 已定的三件事

1. **框架**：eframe / egui 0.32.3 + OpenGL(glow)。已实测编译、开窗、中文、虚拟滚动、release 3.52 MB。
2. **视觉**：同等信息量，可以重新设计（不追求 CSS 像素复刻）。设计令牌已落在 `theme.rs`，颜色/字号/圆角集中在那一处。
3. **范围**：本轮先做 M0 + M1，已交付可开窗、能读真实库的原生原型；M2 起按里程碑推进。

**新增约束**：要同时支持 Android（见 §9.3）。为此交互形态按「桌面侧栏 / 手机页面栈」双挂载设计，文件访问首版走 app 私有目录 + 导出。

### 还需要你确认的两点

- **Android 文件策略**：首版「私有目录 + 导出」（无需权限，但 Obsidian 要手动加目录）还是直接上 `MANAGE_EXTERNAL_STORAGE`（能写公共目录，Android 11+ 需用户去设置里授权）？
- **是否继续 M2**：接真实缩略图需要决定「视频封面」怎么办——沿用系统 ffmpeg 截帧，还是只显示官方封面/占位。
