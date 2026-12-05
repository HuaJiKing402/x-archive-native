# x-archive-native

X 点赞存档的桌面原生版。Rust + eframe/egui 自绘窗口，不依赖浏览器、不依赖系统 WebView。

当前进度：**M0 + M1 + M2**（核心库复用、原生窗口、真实缩略图与详情页）。导入/下载/设置在 M4~M6。

## 和 Web 版的关系

```
x-posts-manager (crate "xarch")  ← 核心：模型/索引/下载队列/抓图/配置
   ├── x-posts-manager (bin)      ← Web 版：axum + 内嵌 Vue
   └── x-archive-native (bin)     ← 本 crate：eframe 窗口
```

业务逻辑只写在 `xarch` 里。本 crate 不出现「什么算已存档」「失败怎么重试」这类判断——否则两个前端迟早跑偏。

## 构建

```bash
# 本机 ~/.cargo/config.toml 配了 sccache 作为 rustc-wrapper，
# 在不允许它的环境里会报「编译器 exit code 5」，所以构建时显式清空：
RUSTC_WRAPPER= cargo build --release
```

产物：`target/release/x-archive-native.exe`（release 配置为 fat LTO + strip + panic=abort，实测 3.5 MB 量级）。

依赖：`eframe 0.32`（`glow` 后端，**必须关掉默认的 wgpu**，否则体积和编译时间都翻倍）、`image 0.25`、`xarch`。

## 运行

```bash
x-archive-native.exe --root "F:\x-likes"
```

| 参数 | 说明 |
|---|---|
| `--root <path>` | 存档目录；省略时按 `XPM_ROOT` 环境变量 → `xpm-config.json` → exe 旁 `x-likes` 的顺序找 |
| `--theme light\|dark` | 强制深浅色，默认跟随系统（仅用于截图回归） |
| `--size 1180x780` | 指定窗口尺寸，用于验证重排 |
| `--page detail` | 直接打开第一条的详情页，配合截图用 |
| `--page authors\|settings\|about` | 直接落到作者页 / 设置页 / 关于页，配合截图用 |
| `--filter all\|pending\|archived\|text` | 直接切到某个筛选，用于抓特定形态的截图 |
| `--scroll <px>` | 列表初始滚动位置，用于验证虚拟滚动在列表中部是否正确 |
| `--search <q>` | 预填搜索词，配合截图抓特定帖子 |
| `--shot <png>` | 跑几帧后把窗口内容存成 PNG 再退出，用于无人值守的界面回归 |

例：`x-archive-native.exe --root "F:\x-likes" --theme light --size 900x620 --shot out.png`

`--shot` 用的是 egui 自己的截图命令（`ViewportCommand::Screenshot`），不依赖桌面截屏，也不受窗口遮挡影响。

截图前会等窗口尺寸稳定 3 帧：窗口还没拿到 surface 时请求截图，eframe 会按 `inner_size = 0` 去 `read_pixels`，在 `chunks_exact(0)` 上 panic。截图模式也会自己保持重绘，否则事件驱动界面停下后帧数永远涨不到阈值。

## 当前能力（M1 界面 + M2 真实缩略图）

**两种形态，按窗口宽度自动切换（阈值 760pt）**：

| | 宽屏（桌面） | 窄屏（手机 / 小窗） |
|---|---|---|
| 列表 | 侧栏 + 瀑布流（4 列上下） | 瀑布流（2 列上下），整卡可点 |
| 筛选 | 左侧栏 | 标题下方一排毛玻璃胶囊（可横滑） |
| 页面切换 | 底部悬浮胶囊导航（固定 360pt 上限，内容区居中） | 同左 |
| 详情 | 右侧 380pt 面板，网格保留 | 整页，顶部 ← 返回 |

- **胶囊筛选**（窄屏）：全圆角、半透明、极淡描边的 chip，计数做成右上角小角标；选中项提亮
- **悬浮胶囊导航**：列表 / 作者 / 设置三栏，浮在内容之上、不占布局，宽度不随窗口拉伸；未下载有积压且在非列表页时点红点；选中项带下划线
- **搜索框**：全圆角胶囊 + 左侧手画放大镜 + 无边框输入（`TextEdit::vertical_align(Center)`，否则单行框会贴顶）
- **作者页**：首字母圆形头像 + 名字 + @handle + 帖子数，点一行回到列表并按该作者过滤；窄屏与宽屏都能进
- **设置页**：照系统设置的分组卡片——圆角 18 的卡片、彩色圆角图标、右侧值 + 箭头、分隔线从文字左边起；
  「数据 / 外观」两组 + 「关于本应用」子页
- **关于页**：存档目录（长路径折行）、库统计、渲染信息；从关于返回是回设置，不是直接回列表
- 面板分隔线全部关掉（`show_separator_line(false)`）：egui 默认会在标题栏下、筛选栏下各画一条
  `faint_bg_color` 的 1px 亮线，深色主题里非常显眼
- 读真实库并统计：全部 / 未下载 / 已存档 / 纯文字
- **首页是瀑布流**（小红书那种）：列宽固定（最小 200pt，390 宽 → 2 列，1180 宽 → 4 列），每张按图片自身比例占高，高矮错落
- 排布是纯算术：每张放进当前最矮的一列，图片没解码也能先定好位置，加载完不跳动
- 卡片组成：图（圆角 12，未存档的视频标「视频/动图」，多图标 `+N`）→ 作者名 → 2 行摘要 → 小头像 + @handle + 喜欢数；卡片不画底色，靠图片和留白分隔
- 纯文字帖是浅色便签卡，高度按正文长度变化（1~5 行），避免整个筛选下全是等高卡片
- 虚拟滚动按每张卡的实际偏移自绘，视口外只跳过不绘制；各列交错所以不能提前 break
- 搜索：正文、作者名、@handle、推文 ID
- 作者列表：按帖子数排序，点击填入搜索框（宽屏）
- **真实缩略图**：后台 2 线程解码 + 主线程上传纹理；只对画到的卡片发请求（同时最多 6 个），纹理按最近使用淘汰（上限 240 张）
- 取图顺序：本地图片文件 → 视频官方封面 → 此前的缓存 → 同帖首图 → 官方缩略图 → 截帧；都没有才显示元信息卡（类型 + 分辨率 + 大小 + 「暂无画面」）
- 详情页：作者 + 全文在前，媒体**按原始顺序纵向排开、全部显示**（17 张也一张不少，每张带 `n / N` 序号）；高度按每一项自己的比例算，上限是「一屏能完整看到一张」；最后是喜欢/转发/回复/浏览与媒体数、大小
- 返回：桌面 Esc / 窄屏左上角 ← / Android 系统返回键（不在列表页时退回列表，在列表页才退出应用）
  - Android 13+ 的预测式返回不再保证调用 `Activity.onBackPressed`，真机上实测那条路是死的；
    主路径改成直接吃输入事件：winit 把 `KEYCODE_BACK` 映射成 `NamedKey::BrowserBack`，
    egui 再映射成 `Key::BrowserBack`。Kotlin 那条 JNI（`src/back.rs`）保留做兜底。
- 深浅色跟随系统；卡片 hover / 选中态；触屏可拖动滚动
- 字体：中文（微软雅黑）+ emoji（Segoe UI Emoji）+ 日文（Yu Gothic）+ 韩文（Malgun Gothic）逐级回退

## 已知限制

- 导入、下载还没做（M3/M4）：现在只能看，不能下发任务；设置页里把这几项明确标成「尚未接入」。
- **远端截帧只在详情页做**：列表页对「没下载、也没有官方封面」的视频显示元信息卡，而不是替每个视频跑一次 ffmpeg（一屏十几张会把后台 worker 堵死几十秒）。
- **Android 已在真机跑通**（荣耀 AAK-AN00 / Android 17 / 1142 条真实库）：状态栏与手势条 inset、胶囊筛选、悬浮导航、作者页、设置页、详情页纵向媒体、返回键均实测通过。**视频抽帧（JNI `MediaMetadataRetriever`）尚未验证**——真实库里视频帖少，需要专门造一条用例。
- 平台注意：这台机器 `adb install` 前必须先 `adb shell am force-stop com.xarchive.app`，否则报 `INSTALL_FAILED_ABORTED: User rejected permissions`；屏幕熄灭时安装也会被拒，先 `svc power stayon true`。
- 平台注意：荣耀把 logcat 输出加密成 `HKS` 块，`adb logcat --pid` 读不到内容，调试只能靠截图。
- 极冷门字符（如老挝文变音符 `໊`）仍显示方块，属系统字体覆盖问题。
- 调试构建里图片解码慢（`image` crate 未优化时 8MP 要几秒）；`Cargo.toml` 已给 `image` / `zune-jpeg` 单独开 opt-level，release 正常。

## 目录

```
src/main.rs    窗口、参数、顶层布局、截图模式
src/theme.rs   设计令牌（颜色/字号/圆角/间距）与字体加载
src/state.rs   库快照、筛选、搜索、作者聚合（纯 Rust，无 UI 依赖）
src/views.rs   瀑布流首页、详情（纵向媒体流）
src/thumbs.rs  缩略图缓存：后台解码线程 + 纹理 LRU + 按视口请求
src/back.rs    返回键（Esc / Android：Key::BrowserBack 为主，onBackPressed JNI 兜底）
android/       Android 工程骨架（JNI 抽帧桥，见 android/README.md）
PLAN.md        完整方案：选型、架构、Android、里程碑、风险、验证
```
