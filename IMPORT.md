# native 导入流程设计（M3）

> **实现状态（2026-12-09）**：下列设计已实现。入口在设置页「导入数据」；
> 回归参数 `--page import` / `--import-file <json|xarc>` / `--password` / `--confirm`
> （解析完自动确认，用于截图验证写库链路）。桌面端到端实测：样本库 47 条 → 导入 929 条 → 976 条，
> 备份文件生成。随后增加第三种来源**归档文件（.xarc）**，可读回 meta + md + 全部媒体，
> 974 条明文/加密归档往返与错误密码拒绝均已验证；格式见 `EXPORT.md`。
> Android SAF 桥已编译进 APK，真机验证待设备连接。

## 结论先给

- **入口**：设置页 → 「导入数据」一行 → **导入页**。不新增底部导航项（底部五栏为列表 / 推荐 / 下载 / 作者 / 设置）。
- **两种来源**：`JSON 文件`（离线、确定性）和 `cURL 抓取`（在线、带进度）。两者共用
  「准备 → 预览 → 确认 → 结果」四段式；抓取只是把"解析"前的那一步换成了网络请求。
- **核心库不改**：`xarch::model::parse_text`、`store.merge/backup_import/save`、
  `xarch::xapi::parse_input/fetch_all`、`app.sync` 都已具备，原生侧只负责文件获取、状态机与界面。
- **预览必须确认**：任何写入前都先告诉用户「解析 N 条 / 已存在 K / 将新增 M」，确认后才落库。

---

## 1. 用户旅程

### 1.1 JSON 文件（主路径）

1. 设置页 → 导入数据 → 导入页，默认停在「JSON 文件」。
2. 顶部说明：*从 X 的导出数据或第三方导出的 likes JSON 里选一个文件*。
3. 选择来源（三选一，优先级从高到低）：
   - 桌面：按钮「选择 JSON 文件」→ 系统文件对话框（`rfd`）；也支持把文件拖到窗口里。
   - 桌面 / Android：**候选文件列表**——扫描 `config::downloads_dir()`（桌面）
     或应用私有 `files/`（Android）里的 `*.json > 512B`，按修改时间倒序，点一下即选中。
   - 兜底：路径输入框（桌面）或"粘贴 JSON 文本"多行框（两端可用，适合小文件）。
4. 选中/粘贴后进入**解析中**：`parse_text` 放到 `spawn_blocking`，界面显示转圈/进度条；几 MB 的 JSON 不卡 UI。
5. **预览卡**显示：文件名、大小、解析条数、库内已存在条数、将新增条数、前 3 条作者 + 摘要。
6. 按钮「确认导入」→ 写库 → 结果页：*新增 M 条，库内共 T 条*；附按钮「去下载」（跳下载页）。
7. 失败（JSON 坏 / 0 条）：红色内联错误 + 原文前 200 字，允许换文件重试。

### 1.2 cURL 抓取（次路径）

1. 导入页切到「cURL 抓取」，粘贴浏览器开发者工具复制的 cURL（带 Bearer / ct0）。
2. `xapi::parse_input` 立刻解析；**解析成功后马上把输入框原文清空**——令牌不留在界面上。
3. 点「开始抓取」→ `rt.spawn(async move { xapi::fetch_all(&client, &spec, app.sync.clone()).await })`。
4. UI 每 300ms 读一次 `app.sync`：`running / pages / posts / msg`，显示「已抓到第 N 页 · M 条」。
5. 成功后与 JSON 路径共用**预览 → 确认 → 写库**：因为抓到的 posts 也走 `store.merge`，
   行为完全一致（重复 id 不覆盖下载状态）。
6. 失败：显示 `sync.error`；不缓存模板、不清空用户原文以外的任何数据。

> v1 不做"抓取中取消"：`fetch_all` 目前没有取消令牌，硬做只能杀任务，容易留下半截状态。
> 如需要，后续给核心库的循环加 `AtomicBool` 检查再接 UI。

---

## 2. 页面结构

```
导入页
├─ 来源切换（两个胶囊 tab）        JSON 文件 | cURL 抓取
├─ 说明行（灰色小字）
├─ 来源区
│   ├─ JSON：选文件按钮 / 候选列表 / 粘贴框（折叠）
│   └─ cURL：多行输入框 + 「清空」
├─ 预览卡（解析/抓取成功后出现）
│   ├─ 统计：解析 N · 已存在 K · 将新增 M
│   ├─ 前 3 条预览
│   └─ [确认导入]  [取消]
├─ 进度区（抓取时）：细进度条 + 第 N 页 / M 条 / msg
└─ 结果卡：新增 M 条，库内共 T 条  →  [去下载]  [完成]
```

视觉沿用本版语言：分组卡片圆角 18、行高 52、彩色圆角图标、主按钮用 `t.accent`、
错误文字 `Color32::from_rgb(0xF0, 0x6A, 0x5E)`，不用系统弹窗打断流程。

---

## 3. 状态机

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Reading: 选中文件 / 粘贴文本
    Idle --> Editing: 粘贴 cURL
    Editing --> Fetching: 开始抓取
    Reading --> Parsing: 文本已到手
    Parsing --> Preview: parse_text 成功
    Fetching --> Preview: fetch_all 成功
    Parsing --> Error: 解析失败 / 0 条
    Fetching --> Error: 网络 / 接口错误
    Preview --> Writing: 用户点确认导入
    Writing --> Done: merge + backup + save 成功
    Writing --> Error: 写库失败
    Done --> Idle: 完成 / 去下载
    Error --> Idle: 换文件重试
```

Rust 侧状态放在 `UiState`：

```rust
enum ImportState {
    Idle,
    Reading { name: String },
    Parsing { name: String },
    Fetching { msg: String, pages: usize, posts: usize },
    Preview { name: String, raw: String, posts: Vec<Post>, added: usize, total: usize },
    Writing,
    Done { added: usize, total: usize },
    Error(String),
}
```

异步结果统一写到 `Arc<Mutex<Option<ImportResult>>>`，UI 每帧取一次；
`ctx.request_repaint_after(300ms)` 在 `Parsing/Fetching/Writing` 期间保持刷新。

---

## 4. 写库顺序（与 Web 版逐字一致）

```rust
// 1. 解析（离线）或抓取（在线），都得到 Vec<Post> + 原始文本 raw
let posts = xarch::model::parse_text(&raw)?;            // 内部按 id 去重

// 2. 预览：只读比较，不写任何东西
let added = {
    let s = store.read().await;
    posts.iter().filter(|p| !s.posts.iter().any(|q| q.id == p.id)).count()
};

// 3. 用户确认后
let (added, total) = {
    let mut s = store.write().await;
    let r = s.merge(posts, &xarch::util::now_stamp());  // 已存在保持下载状态
    if r.0 > 0 { s.backup_import(&raw); }              // 只有真新增才备份
    s.save()?;                                          // 原子写 _data/posts.json
    r
};

// 4. 刷新 UI 快照（复用现有 UiState::load）
let fresh = rt.block_on(UiState::load(&core));
```

抓取成功另加 `xarch::config::save_spec(&spec)`——它只保存 `path/variables/features`，
**不保存 `auth_token` / `ct0`**，这点核心库已经做对，原生照调即可。

---

## 5. 平台差异

| | 桌面（Windows） | Android |
|---|---|---|
| 选文件 | `rfd::AsyncFileDialog::pick_file()`（target 专属依赖） | SAF `ACTION_OPEN_DOCUMENT`，Kotlin `ContentResolver` 把内容写到 `cacheDir/import-*.json`，Rust 读路径 |
| 拖拽 | egui 0.32 的 `i.raw.dropped_files` 直接拿路径 | 不支持 |
| 候选文件 | `config::downloads_dir()` 下 `*.json` | app `files/` 下 `*.json`（用户自行拷入） |
| 路径输入 | 可用 | 无意义，隐藏 |
| 粘贴文本 | 可用 | 可用（小文件兜底） |
| 权限 | 无 | SAF 单次授权，不需要长期读外部存储 |
| 临时文件 | 无 | 导入/解析完成后立即删除 cache 文件 |

Android 桥的做法：在 `NativeBridge` 加 `pickImport(): String`，Kotlin 起 SAF 意图、
在 `onActivityResult` 里把 URI 内容复制进 cache 并把路径存到静态字段；Rust 每帧轮询
`pickImport()`，拿到非空路径就进入 `Reading`。与现有 `Insets` / `Thumbnailer` 同一套 JNI 模式，
不引入新框架。

---

## 6. 边界情况与明确决策

| 情况 | 处理 |
|---|---|
| JSON > 128 MB | 直接拒收，提示"文件太大，请先拆分"；与 Web 版 body limit 对齐 |
| JSON 合法但 0 条推文 | 报"没找到推文，确认导出的是点赞列表原始数据"，不写库 |
| BOM / CRLF | `trim_start_matches('\u{feff}')` 后交给 `parse_text` |
| 重复导入同一文件 | `added == 0`，不备份、不写索引（`merge` 幂等），结果页说明"没有新增" |
| 解析失败 | 保留原文在内存供重试，不落盘 |
| 令牌 | 解析后立刻清空输入框；不写日志、不写配置；缓存的 Spec 不含令牌 |
| 抓取中关窗 | tokio 任务随 runtime 丢弃，不落库；不会留下半截 posts.json |
| 抓取中再点开始 | `sync.running` 为 true 时按钮禁用（核心库已有该状态） |
| 写入中途失败 | `save()` 是原子写，旧索引不动；错误页展示原因，可重试 |
| 导入后是否自动下载 | **不自动**。下载要花流量和时间，结果页给「去下载」按钮，由用户显式触发 |
| 覆盖已有媒体 | 不会；`merge` 只加索引，`queue` 对已存在文件跳过 |

---

## 7. 实施拆解（文件级）

1. `state.rs`：`Page::Import`、`ImportState`、预览项结构。
2. `views.rs`：`import_page()` —— 来源切换、候选列表、预览卡、进度、结果卡、错误。
3. `lib.rs`：编排函数 `begin_read / begin_fetch / confirm_import`；
   每帧轮询异步结果；导入完成后 `reload_rows()`（已有，下载页也用）。
4. `Cargo.toml`：`rfd = "0.18"` 放到 `[target.'cfg(not(target_os = "android"))'.dependencies]`。
5. `android/app/src/main/kotlin/.../NativeBridge.kt`：新增 `pickImport()`，SAF → cache 文件路径。
6. 回归参数（与 `--shot/--page/--enqueue` 同类）：
   `--page import` 直接打开导入页；`--import-file <path>` 预填一个 JSON 供截图。
7. 测试：核心库解析/合并/备份已有单测；原生侧用截图回归覆盖四种状态
   （Idle / Preview / Fetching / Done），Android 真机验 SAF 选文件一条路径。

## 8. 验收标准

- [ ] 1105 条 JSON 导入时界面不卡（解析在 `spawn_blocking`），导入后列表显示 1105 条
- [ ] 同一文件导入两次，第二次 `added == 0` 且不生成新备份
- [ ] 坏 JSON / 0 条推文给出可读错误，库不被改动
- [ ] cURL 抓取过程能看到页数与条数，令牌不出现在日志、配置或截图里
- [ ] Android 上能通过系统文件选择器选中 JSON 并解析；临时文件已清理
- [ ] 导入结果页能一键跳到下载页，下载不会自动启动
