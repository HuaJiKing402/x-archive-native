# native 导出方案（定稿待实现）

## 结论

只做两种产物，共用同一份元数据：

1. **元数据 JSON**（`.json`）：轻量、秒级、可原样导回，用于迁移和备份，**不加密**。
2. **自定义归档**（`.xarc`）：单个流式压缩文件，内含**元文件 + md + 全部媒体（含封面）**，
   用于完整离线归档与整机迁移。

两者不重复实现：归档的第一个条目就是元数据 JSON，独立 JSON 只是把它单独写出来。

`.xarc` 的加密是**可选**的：导出页勾上「加密」并输入密码才加密，不勾就是明文归档。
不用密钥文件、不用设备绑定，密码忘了就打不开 —— UI 必须明确提示。

Bandizip 打不开 `.xarc`（magic 是 `XARC` 不是 `PK`，也没有 ZIP 中央目录），改扩展名也没用。

> **实现状态：已完成（2026-12-09）**。桌面端到端验证：974 条帖子的明文/加密归档都能回导，
> 错误密码被拒，媒体字节原样还原；45+3 项核心测试全绿。Android APK 构建通过，
> 但手机未连 adb，SAF 输出流尚未真机验证。
>
> 实现与本文的两处细节差异：加密分块上限取 **65519B**（密文 + 16B tag 才不会撑爆 u16 长度前缀）；
> 流式媒体条目的帧头 CRC 为 0，真实 CRC 写在 index 里，回导时按 index 对照。

---

## 现状与约束

- 真实库实测：**3012 个文件 / 8.28 GB**（1308 jpg、481 mp4、1213 md、10 png）。
  索引在 `<root>/_data/posts.json`，md 与媒体在 `<root>/<用户名>/status/<id>.md` / `<id>_NN.*`。
- 当前导入端只认 X 原始 JSON（`rest_id` + `legacy`），不认我们自己规范化后的 `Post`。
  要让两种产物都能导回，核心库需要增加对 `x-likes-meta` 结构的解析（小改动）。
- Android 没有"写任意路径"的能力，只能用 SAF `ACTION_CREATE_DOCUMENT` 建一个输出流；
  该流**不可 seek**，所以容器不能有"写完后回头补中央目录"的结构（普通 ZIP 的痛点）。
- 全库导出 8 GB 级，必须流式、有进度、可取消；不能在内存里攒，也不该先落一份完整临时文件。

---

## 产物一：元数据 JSON

文件名 `x-likes-<YYYYMMDD-HHMM>.json`，UTF-8、无 BOM、约 1~2 MB。

```json
{
  "schema": "x-likes-meta",
  "version": 1,
  "exported_at": "2026-12-09T21:50:00+08:00",
  "app_version": "0.1.0",
  "post_count": 1142,
  "posts": [
    { "id": "...", "sn": "...", "name": "...", "text": "...", "iso": "...",
      "date": "...", "fav": 0, "rt": 0, "reply": 0, "views": 0,
      "media": [], "imported_at": "..." }
  ]
}
```

- `posts` 就是 `store.posts` 的快照，字段与 `_data/posts.json` 一致，不额外造字段。
- **可回导**：核心库 `model::parse_value` 识别 `schema == "x-likes-meta"`（或数组元素带
  `id`+`text`+`sn`），直接映射为 `Post`，`imported_at` 原样保留。
- 不含媒体、不含 cURL 令牌 / Cookie / 请求模板字段。
- 范围支持：全部 / 当前筛选 / 选中单条（默认全部）。

---

## 产物二：自定义归档 `.xarc`

### 格式总览（XARC v1）

所有整数小端。整个文件**顺序写、顺序读**，没有中央目录，适合直接写 SAF 流。

```
[文件头 80B，明文]
  magic "XARC" | version u16 | header_size u16 | flags u32
  kdf_id u8 | kdf_mem_kib u32 | kdf_time u32 | kdf_parallel u8
  salt [16B] | base_nonce [16B] | key_check [8B]
  volume_index u16 | volume_total u16 | reserved [2B]

[meta 条目]      元数据 JSON（上面那个对象），deflate 压缩，排在最前
[md / media 条目] 逐条帖子：md + 媒体 + 封面，按 <用户名>/status/<id>_NN.ext 存相对路径
[index 条目]     完整条目表（path / kind / size / crc32 / post_id），deflate 压缩
[尾标记 32B]     0x58414345 | entry_count | total_orig | total_stored | meta_crc32
```

- `flags` bit0 = 1 表示文件头之后的所有内容（含尾标记）加密；未加密时 KDF 字段 / salt /
  nonce / key_check 全为 0。
- KDF 参数写进文件头，将来调参不影响旧归档读取；v1 固定 **Argon2id m=32768 KiB, t=3, p=2**
  （约 32 MiB 内存、百毫秒级，桌面与手机都能跑）。

**条目帧**（变长）：

```
kind u8 | method u8 | flags u16 | name_len u16 | name UTF-8
orig_size u64 | stored_size u64 | crc32 u32 | payload[stored_size]
```

- `kind`：1=meta，2=md，3=media，4=thumb，5=index。
- `method`：0=store（jpg/png/mp4 已压缩，直接存，省 CPU），1=deflate（meta / md / index / thumb）。
- `crc32` 针对**解压后**的字节；读完即校验，损坏立刻报出具体条目名。
- 每个条目按 64~256 KB 分块读写；取消标志在分块循环里检查。

**为什么 meta 在最前、index 在最后**：导入时先读明文文件头；若加密则要求输入密码、验证
`key_check`，然后只读第一个 meta 条目（几百 KB）就能出预览，不必扫完 8 GB；index 最后写，
因为它的 crc32/大小要等所有条目写完才知道，用于校验与"跳过已存在"。

**尾标记**是完整性判据：没有它就判为"归档未完成/被截断"，并提示已处理到哪一条。
`volume_index/volume_total` 预留给分卷（FAT32 4 GB 限制）；v1 默认单文件，不拆分，
但字段已在格式里，后续加分卷不用改版本号。

### 可选密码加密

- 导出页：勾选「加密」→ 出现密码 + 确认两栏 + 「忘记密码无法恢复」勾选项。
  不勾则直接明文导出，没有多余交互。
- 勾选时密码必须非空且两次一致（少于 8 位只警告不拦截）；密码**不存文件、不写日志、
  不进配置**，派生完密钥立刻清空内存中的字符串。
- 密钥派生：`Argon2id(password, salt)` → 32 字节密钥；`key_check = HMAC-SHA256(K, "xarc-check")[0..8]`
  写入明文文件头，导入时先比它，密码错能立刻报错，不用读 8 GB。
- 分块加密：**XChaCha20-Poly1305**，每 64 KB 一块，nonce = `base_nonce`(16B) + 块计数(8B，小端)，
  AAD = 整个 80B 文件头 —— 改版本号、标志或 KDF 参数都会导致认证失败。
  每块输出密文 + 16B tag；8 GB 约 13 万块，远低于计数器上限。
- 未加密时只有 CRC32（能查损坏，查不出故意篡改）；加密后 AEAD 同时提供完整性。
- 导入加密归档时，在导入页内输入密码（不是系统弹窗），成功后本次会话内复用；重启应用要重输。

### 归档里放什么

- `meta`：与独立 JSON 相同，另加 `source`、`scope`、`media_count`、`missing_media` 摘要。
- `md`：优先读磁盘上已有的 `<id>.md`（保留用户改动）；没有则用 `store.md_body` 现生成，
  其中未下载的媒体会写成"未下载：视频 N"，不会造假链接。
- `media`：`<id>_NN.jpg/png/mp4` 全部收；`.part`、临时文件不收。
- `thumb`：`<id>_NN_thumb.jpg` 默认收（总量很小，便于离线显示封面）。
- 不收 `_data/posts.json` 本身：`meta` 已是它的超集，避免两份索引不一致。

### 写入流程

1. 取 `store.posts` 快照后**释放锁**，不做长时间持锁 IO。
2. 若加密：生成 salt/base_nonce，后台派生密钥并算 `key_check`；否则跳过。
3. 按范围筛出帖子 → 预扫描每条的文件名与大小 → 边写边更新进度（已处理条数 / 已写字节 / 速度 / 预计剩余）。
4. 依次写明文 header → meta → 每帖的 md 与媒体 → index → 尾标记；每条/每块检查取消；
   加密时每 64 KB 一块做 AEAD 并递增块计数。
5. 结果页：文件体积、帖子数、媒体数、缺失媒体数；若加密，显示"已加密，请记住密码"；
   提供"校验归档"按钮（重读 CRC + AEAD tag，8 GB 要几十秒，默认不跑）。

### 读取 / 回导流程

1. 导入页新增「归档文件」来源；读明文 header → 若 `flags` bit0=1，要求输入密码，
   Argon2id 派生后先比 `key_check`；验证通过才读 meta → 立即显示预览：
   解析 N 条 / 已存在 K / 将新增 M / 媒体 X 个 / 缺失 Y 个。
2. 确认后按条目顺序写：
   - 目标目录**由 meta 里的 post id 反查 store 的 `post_dir` 决定**，不信任归档里的路径串；
     只取 basename，拒绝 `..`、绝对路径、反斜杠、NUL、重复名。
   - 用 `*.part` + CRC 校验后再原子改名；已存在且 size+crc 一致则跳过（天然支持重复导入）。
3. 全部成功后一次性 `merge` 帖子 → 有新增才 `backup_import` → `save` + 重建 `index.md` → 重载 UI。
4. 归档里标记缺失的媒体保持"未下载"，结果页列出条数，用户可再去「下载」页补。

---

## 平台落点

| | 桌面 | Android |
|---|---|---|
| 选目标 | `rfd::SaveFile`（json / xarc 两种过滤器） | SAF `ACTION_CREATE_DOCUMENT`，MIME `application/octet-stream`，建议文件名带扩展名 |
| 密码输入 | 导出页 / 导入页内的 TextEdit（密码模式） | 同一套控件，走 egui 输入法 |
| 写入 | 直接 `std::fs::File` | Kotlin `ExportBridge` 持有 `OutputStream`，Rust 侧 `impl Write` 分块 JNI 回调；不 seek、不落完整临时文件 |
| 取消 | 关闭文件，保留已写部分并明确提示"部分导出" | Kotlin 关闭流；Rust 收到写错误即停，提示部分文件路径 |
| 进度 | `ExportTask` 状态每 200ms 轮询，独立后台线程 | 同一套状态，UI 不变 |

`ArchiveWriter<W: Write>` / `ArchiveReader<R: Read>` 放在核心库 `src/archive.rs`，
桌面与 Android 共用；native 只负责文件对话框、SAF 桥、状态机与界面。

---

## 改动清单（实施时）

**核心库 `x-posts-manager`**
- `Cargo.toml` 加 `flate2`、`crc32fast`、`argon2`、`chacha20poly1305`、`rand`、`hmac`、`sha2`（可选 `zeroize`）。
- 新增 `src/archive.rs`：header / 条目帧 / deflate / CRC / trailer / KDF / 加密分块 / 读写器 / meta 结构。
- `src/model.rs`：解析 `x-likes-meta`（含兼容裸数组）。
- 测试：头尾往返、store/deflate 条目、CRC 不匹配、截断归档、路径穿越、重复名、
  meta-only 解码、大条目分块、分卷头解析、**密码加密往返 / 错误密码 / 篡改 header 或密文被拒 / 明文归档可读**。

**原生端 `x-archive-native`**
- `src/views.rs`：设置页「导出」入口 + 导出页（方案 / 范围 / 密码 / 进度 / 结果）+ 导入页加归档来源与密码输入。
- `src/lib.rs`：导出任务状态机、取消、轮询、与核心库 writer 对接；KDF 放 `spawn_blocking`。
- `src/export_bridge.rs`（新）：Android SAF 输出流 JNI 适配。
- `android/.../ExportBridge.kt`（新）：`ACTION_CREATE_DOCUMENT`、持有流、分块写、关闭。
- 桌面 `rfd` 保存对话框复用已有的依赖。

**验证**
- 桌面：夹具库导出 json/xarc（明文与加密各一份）→ 全新空库导入 → 条数、媒体字节、md 内容逐一比对。
- 真机：SAF 建文件 → 写小夹具归档 → 在"文件"应用里可见；加密包输错密码有明确报错；取消路径不崩。
- 真实库全量导出只做一次（8 GB），确认进度与内存占用稳定。

---

## 明确不做（v1）

- 密钥文件、设备绑定、"只有本机能解"这类方案（太麻烦，统一用用户密码）。
- 密码找回 / 恢复机制（没有后门，忘记密码不可恢复）。
- 增量导出 / 差量归档（每次全量）。
- 导出中跨进程续跑：关掉应用即取消，已写部分保留并提示。
- 相册导出、HTML 阅读页：本轮不实现。
