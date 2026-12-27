# x-archive-native

X 点赞存档的桌面原生版。Rust + eframe/egui 自绘窗口，不依赖浏览器、不依赖系统 WebView。

当前进度：**M0 + M1 + M2 + M3/M4 界面**（核心库复用、原生窗口、真实缩略图与详情页；导入、下载队列、导出归档均已接入）。

## 和 Web 版的关系

```
x-post-core (crate "xarch")      ← 核心：模型/索引/下载队列/抓图/归档/配置
   ├── x-posts-manager (bin)      ← Web 版：axum + 内嵌 Vue
   └── x-archive-native (bin)     ← 本 crate：eframe 窗口
```

业务规则只写在 `x-post-core`（lib 名 `xarch`，已发布到 crates.io）里，
两端都通过 `xarch = { package = "x-post-core", version = "0.1" }` 按版本依赖引用它。
本 crate 不出现「什么算已存档」「失败怎么重试」这类判断——否则两个前端迟早跑偏。
所有 `xarch::` 调用都收口在 `src/core.rs` 适配层，其它模块只认 `crate::core::*`；
换核心库或改函数签名只动这一处。
核心库不含 axum/tower，native 的依赖树里也不会把它们编进来。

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
| `--page downloads\|authors\|settings\|about\|import\|export` | 直接落到对应页面，配合截图用 |
| `--enqueue` | 启动即把「未存档」的帖子排进下载队列（配合 `--page downloads` 截队列状态） |
| `--detail-video` | 直接打开第一条含视频的详情（检查「播放」按钮用） |
| `--import-file <json\|xarc>` | 启动即解析指定 JSON / 归档，配合 `--page import` 用 |
| `--export-file <json\|xarc>` | 启动即导出到指定路径，配合 `--page export` 用 |
| `--password <pwd>` | 导出加密 / 读取加密归档时的密码（回归用） |
| `--confirm` | 解析完自动确认导入，用于回归验证写库链路 |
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
| 列表 | 瀑布流（最多 7 列，整卡可点） | 瀑布流（2 列上下），整卡可点 |
| 筛选 | 标题下方一排毛玻璃胶囊（可横滑） | 同左 |
| 页面切换 | 底部悬浮胶囊导航（固定 360pt 上限，内容区居中） | 同左 |
| 详情 | 右侧 380pt 面板，网格保留 | 整页，顶部 ← 返回 |

- **胶囊筛选**（桌面与手机共用，不再有宽屏左侧栏）：全圆角、半透明、极淡描边的 chip，计数做成右上角小角标；选中项提亮。
  宽屏打开右侧详情时筛选栏仍在，列表在下面跟着筛选重排；窄屏详情是整页，不显示筛选栏
- **悬浮胶囊导航**：列表 / 推荐 / 下载 / 作者 / 设置五栏，浮在内容之上、不占布局，宽度不随窗口拉伸；
  未下载有积压（列表）、有任务在跑（下载）时点红点，当前页不点；选中项带下划线
- **推荐页**：「猜你想看」独立成页，在列表旁边。打分只用三样东西——点开过谁的帖子（作者亲密度）、
  时间新鲜度、互动热度；看过的帖子不立刻从当前这一屏消失（从详情返回时整屏保持原样、不跳位），
  下次「换一批」时再按最新信号重排并排除已看过的；从列表点开的帖子则在下次进推荐页时直接排除；
  同一作者先各留一条再放宽（不然一个人占满整屏）。
  「换一批」在没有新信号时只把候选整体轮转、不重新打分。浏览记忆只活在本次运行里，关掉应用即清空。
  详情从哪一页点开就退回哪一页（列表 / 推荐），不会一律回列表；宽屏从推荐点开详情时，
  左侧仍停在推荐页（详情只在右侧面板，筛选胶囊也不出现），不会跳回列表
- **下载页**：队列可视——状态胶囊（排队 / 下载中 / 部分 / 失败 / 已取消）、作者与进度 `n/N`、
  失败原因、已下字节；两个动作：把「未存档」全部入队、取消全部。
  队列跑完会自动重读库快照，列表里的「已存档」立刻更新
- **搜索框**：全圆角胶囊 + 左侧手画放大镜 + 无边框输入（`TextEdit::vertical_align(Center)`，否则单行框会贴顶）
- **作者页**：首字母圆形头像 + 名字 + @handle + 帖子数，点一行回到列表并按该作者过滤；窄屏与宽屏都能进
- **设置页**：照系统设置的分组卡片——圆角 18 的卡片、彩色圆角图标、右侧值 + 箭头、分隔线从文字左边起；
  「数据 / 外观」两组 + 「关于本应用」子页。卡片宽度写死为 360 宽窗口下的内容区宽度（340），
  宽屏把空白均分到两侧居中，不随窗口拉伸（行高与长值折行都按这个宽度调）
- 顶部一排胶囊（导入来源 / 导出范围）也是固定宽度 `PILL_W = 96`，同样不随窗口变化
- **设置下的所有页面**（设置 / 关于 / 导入 / 导出）共用同一条版心：宽度 `PANE_W = 340`，
  宽屏居中、空白均分两侧，输入框与粘贴框也跟随版心而不是拉满窗口（窄于 360 时回退可用宽度）
- **导入数据**（设置页入口，流程见 `IMPORT.md`）：JSON 文件（桌面文件对话框 / 拖拽 / 候选文件 / 粘贴）
  或 cURL 抓取 → 预览确认 → 写库；Android 用 SAF 选文件，内容复制到应用 cache 后读取。
  令牌解析后即清空，缓存模板不含令牌；导入后不自动下载；「归档文件」来源可读 xarc 并还原 md/媒体
- **导出数据**（设置页入口，格式见 `EXPORT.md`）：元数据 JSON（可原样导回）或自定义 `.xarc` 归档；
  xarc 含 meta + md + 全部媒体/封面，可选密码，流式写、有进度可取消；Bandizip 打不开（非 ZIP）
- **关于页**：存档目录（长路径折行）、库统计、渲染信息；从关于返回是回设置，不是直接回列表
- **统计页**（设置 → 主题下方）：总览、按年分布、最常出现的作者、媒体构成、互动总量，
  数字都在 `recount()` 时一次算好；分布用横条而不是表格——看的是形状，不是逐格对数字
- **视频**：详情页视频块右上角「播放」→ 交给系统播放器打开原文件（桌面走 `start`，
  Android 走 `content://` + `ACTION_VIEW`）；本地还没有文件时按钮显示「下载」，点了直接入队。
  应用内不做解码，内嵌方案见 `PLAYBACK.md`
- 面板分隔线全部关掉（`show_separator_line(false)`）：egui 默认会在标题栏下、筛选栏下各画一条
  `faint_bg_color` 的 1px 亮线，深色主题里非常显眼
- 读真实库并统计：全部 / 未下载 / 已存档 / 已失效
- **首页是瀑布流**（小红书那种）：列宽固定（最小 200pt，390 宽 → 2 列，1180 宽 → 5 列，更宽最多 7 列），每张按图片自身比例占高，高矮错落
- 排布是纯算术：每张放进当前最矮的一列，图片没解码也能先定好位置，加载完不跳动
- 卡片组成：图（圆角 12，未存档的视频标「视频/动图」，多图标 `+N`）→ 作者名 → 2 行摘要 → 小头像 + @handle + 喜欢数；卡片不画底色，靠图片和留白分隔
- **已失效**：只有服务器回 **404 / 410**（这条媒体确实没了）才把帖子标成「已失效」并写进 `posts.json`
  （`Post.gone`，旧索引没有这个字段时默认为 false）。列表徽章变红、筛选单开一档，
  「下载未存档」和批量入队都会跳过它们。
  **403 不算失效**——那是「不让你取」（限流、节点被 pbs 拦），当普通失败重试，帖子留在「未下载」；
  这一档顶部有「重新检查并重下」，按旧规则误标过的帖子在那里能一键恢复，整条下成功时标记也会自动清掉
- 纯文字帖是浅色便签卡，高度按正文长度变化（1~5 行），避免整个筛选下全是等高卡片
- 虚拟滚动按每张卡的实际偏移自绘，视口外只跳过不绘制；各列交错所以不能提前 break
- 搜索：正文、作者名、@handle、推文 ID
- 作者页：按帖子数排序，点作者回到列表并按该作者过滤（桌面与手机都有入口；原宽屏左侧作者栏已移除）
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

- 加密归档忘记密码不可恢复（无后门）；不加密的归档只有 CRC32，不能防篡改。
- 下载只能整批入队（「下载未存档 · N」），还没有在列表里逐条勾选的入口。
- Android 的 SAF 导出流与归档回导已构建通过，但手机当时未连 adb，**尚未真机验证**；桌面已端到端跑通。
- 真机上未实测下载：验证过的是「入队 → 队列展示 → 状态流转」的界面与调用链，
  下载本身由核心库的测试覆盖（`queue.rs` 里的 9 项：下载+生成 md、重试、死链不连坐、Range 续传、截断拒收、取消、纯文字、已存在跳过）。
- **远端截帧只在详情页做**：列表页对「没下载、也没有官方封面」的视频显示元信息卡，而不是替每个视频跑一次 ffmpeg（一屏十几张会把后台 worker 堵死几十秒）。
- **Android 已在真机跑通**（荣耀 AAK-AN00 / Android 17 / 1142 条真实库）：状态栏与手势条 inset、胶囊筛选、悬浮导航、作者页、设置页、详情页纵向媒体、返回键均实测通过。**视频抽帧（JNI `MediaMetadataRetriever`）尚未验证**——真实库里视频帖少，需要专门造一条用例。
- 平台注意：这台机器 `adb install` 前必须先 `adb shell am force-stop com.xarchive.app`，否则报 `INSTALL_FAILED_ABORTED: User rejected permissions`；屏幕熄灭时安装也会被拒，先 `svc power stayon true`。
- 平台注意：荣耀把 logcat 输出加密成 `HKS` 块，`adb logcat --pid` 读不到内容，调试只能靠截图。
- 极冷门字符（如老挝文变音符 `໊`）仍显示方块，属系统字体覆盖问题。
- 调试构建里图片解码慢（`image` crate 未优化时 8MP 要几秒）；`Cargo.toml` 已给 `image` / `zune-jpeg` 单独开 opt-level，release 正常。

## 目录

```
src/lib.rs                入口：模块声明 + 桌面 / Android 启动 + 窗口选项
src/app.rs                NativeApp 状态、构造、eframe::App::update
src/chrome/             窗口骨架：顶栏、搜索、筛选胶囊、悬浮导航、内容区装配（body/nav/top/toast）
src/args.rs               命令行与截图回归开关（--size / --page / --shot …）
src/prelude.rs            模块内共用的 use（`use crate::prelude::*;`）
src/state.rs              UI 状态机：页面、筛选、作者聚合、导入导出阶段（无 UI 依赖）
src/import.rs             导入编排：JSON / cURL / xarc 三条来源 → 预览 → 写库
src/export.rs             导出编排：元数据 JSON 与 xarc 归档（桌面写文件 / Android 写 SAF 流）
src/views/                各页面绘制
  mod.rs                  统一 re-export
  list.rs                 瀑布流 + 卡片 + 封面取图 + 作者行
  detail.rs               详情页（正文排版 + 纵向媒体）
  authors.rs              作者页
  downloads.rs            下载页（队列行、状态胶囊）
  import_page.rs          导入页
  export_page.rs          导出页
  settings.rs             设置页 / 关于页（分组卡片、图标、分隔线）
  widgets.rs              胶囊、固定宽度居中列、进度块、文本截断与体积格式化
src/thumbs.rs             缩略图缓存：后台解码线程 + 纹理 LRU + 按视口请求
src/player.rs             视频外部播放：按帖子 id 定位本地文件并交给系统播放器
src/back.rs               返回键（Esc / Android：Key::BrowserBack 为主，onBackPressed JNI 兜底）
src/import_bridge.rs      Android SAF 选文件（JNI）
src/export_bridge.rs      Android SAF 写文件（JNI OutputStream 分块写）
android/                  Android 工程骨架（JNI 抽帧桥，见 android/README.md）
IMPORT.md / EXPORT.md     导入与导出的流程与格式设计
PLAN.md                   完整方案：选型、架构、Android、里程碑、风险、验证
```

分层原则：`views` 只做「状态 → 一屏」，把意图用枚举（`ImportAction` / `ExportAction` / `DlAction`）
交回 `chrome`；异步与落盘集中在 `import` / `export`；`state` 不依赖 egui，可单测。
