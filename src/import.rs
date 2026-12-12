//! 导入编排：JSON 文件 / cURL 抓取 / xarc 归档三条来源，共用预览确认与写库。

use crate::app::NativeApp;
use crate::prelude::*;

impl NativeApp {
    /// 预览用的一行摘要：跟状态 cards 一样去掉 t.co 短链再截断。
    pub(crate) fn sample_of(p: &xarch::model::Post) -> (String, String) {
        let text = p
            .text
            .split_whitespace()
            .filter(|w| !w.starts_with("https://t.co/"))
            .collect::<Vec<_>>()
            .join(" ");
        (p.name.clone(), text.chars().take(40).collect())
    }

    /// 解析一批 JSON，得到待确认的预览。解析是 CPU 活，放 spawn_blocking。
    pub(crate) async fn parse_bundle(
        core: Arc<xarch::App>,
        label: String,
        raw: Option<String>,
        text: String,
    ) -> ImportResult {
        let posts = tokio::task::spawn_blocking(move || xarch::model::parse_text(&text))
            .await
            .map_err(|e| format!("解析任务异常：{e}"))??;
        let (added, in_store) = {
            let s = core.store.read().await;
            (
                posts
                    .iter()
                    .filter(|p| !s.posts.iter().any(|q| q.id == p.id))
                    .count(),
                s.posts.len(),
            )
        };
        let samples = posts.iter().take(3).map(Self::sample_of).collect();
        Ok(ImportBundle {
            label,
            raw,
            posts,
            added,
            total: in_store + added,
            samples,
        })
    }

    /// 系统文件选择器。桌面用 rfd（同步模态对话框），Android 走 SAF 异步桥。
    #[cfg(not(target_os = "android"))]
    pub(crate) fn pick_import_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
        {
            self.start_read_path(path.to_string_lossy().into_owned());
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn pick_import_file(&mut self) {
        if let Err(e) = crate::import_bridge::pick() {
            self.say(format!("打不开文件选择器：{e}"));
        }
    }

    /// 扫描候选 JSON：桌面看下载目录，Android 看应用私有 files 目录。
    pub(crate) fn scan_candidates(&mut self) {
        #[cfg(target_os = "android")]
        let dir = xarch::android_thumb::files_dir()
            .unwrap_or_else(|| self.core.downloads.clone());
        #[cfg(not(target_os = "android"))]
        let dir = self.core.downloads.clone();

        let mut found = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let path = e.path();
                if path.extension().and_then(|s| s.to_str()) != Some("json") {
                    continue;
                }
                let Ok(md) = e.metadata() else { continue };
                if md.len() < 512 {
                    continue;
                }
                found.push(state::ImportCandidate {
                    path: path.to_string_lossy().into_owned(),
                    name: e.file_name().to_string_lossy().into_owned(),
                    size: md.len(),
                    modified: String::new(),
                });
            }
        }
        found.sort_by(|a, b| b.name.cmp(&a.name));
        found.truncate(6);
        self.import.candidates = found;
    }

    pub(crate) fn start_read_path(&mut self, path: String) {
        let name = std::path::Path::new(&path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        if let Err(e) = std::fs::metadata(&path) {
            self.import.phase = ImportPhase::Error(format!("读不到文件：{e}"));
            return;
        }
        let slot = Arc::new(Mutex::new(None));
        self.import.pending = Some(slot.clone());
        self.import.phase = ImportPhase::Reading(name.clone());
        let core = self.core.clone();
        self.rt.spawn(async move {
            let res: ImportResult = async {
                let text = tokio::fs::read_to_string(&path)
                    .await
                    .map_err(|e| format!("读取文件失败：{e}"))?;
                Self::parse_bundle(core, name, Some(text.clone()), text).await
            }
            .await;
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
        });
    }

    pub(crate) fn start_read_text(&mut self) {
        let text = std::mem::take(&mut self.import.text);
        let text = text.trim_start_matches('\u{feff}').to_string();
        let slot = Arc::new(Mutex::new(None));
        self.import.pending = Some(slot.clone());
        self.import.phase = ImportPhase::Reading("粘贴的文本".into());
        let core = self.core.clone();
        self.rt.spawn(async move {
            let res = Self::parse_bundle(core, "粘贴的 JSON".into(), Some(text.clone()), text).await;
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
        });
    }

    pub(crate) fn start_fetch(&mut self) {
        // 原文先拿出来，解析成功就 drop —— 令牌不留在 UI 状态里
        let curl = std::mem::take(&mut self.import.curl);
        let spec = match xarch::xapi::parse_input(&curl, xarch::config::cached_spec().as_ref()) {
            Ok(s) => s,
            Err(e) => {
                self.import.phase = ImportPhase::Error(e);
                return;
            }
        };
        drop(curl);
        {
            let mut s = self.core.sync.lock().unwrap_or_else(|e| e.into_inner());
            if s.running {
                self.import.phase = ImportPhase::Error("正在抓取中，稍等".into());
                return;
            }
            *s = xarch::xapi::Sync {
                running: true,
                msg: "连接接口…".into(),
                ..Default::default()
            };
        }
        let slot = Arc::new(Mutex::new(None));
        self.import.pending = Some(slot.clone());
        self.import.phase = ImportPhase::Fetching;
        self.import.status = "连接接口…".into();
        let core = self.core.clone();
        self.rt.spawn(async move {
            let res: ImportResult = async {
                let posts = xarch::xapi::fetch_all(&core.client, &spec, core.sync.clone()).await?;
                // save_spec 只存 path/variables/features，不含 auth_token / ct0
                xarch::config::save_spec(&spec);
                let (added, in_store) = {
                    let s = core.store.read().await;
                    (
                        posts
                            .iter()
                            .filter(|p| !s.posts.iter().any(|q| q.id == p.id))
                            .count(),
                        s.posts.len(),
                    )
                };
                let samples = posts.iter().take(3).map(Self::sample_of).collect();
                Ok(ImportBundle {
                    label: "cURL 抓取".into(),
                    raw: None,
                    posts,
                    added,
                    total: in_store + added,
                    samples,
                })
            }
            .await;
            {
                let mut s = core.sync.lock().unwrap_or_else(|e| e.into_inner());
                s.running = false;
                match &res {
                    Ok(b) => {
                        s.done = true;
                        s.msg = format!("抓取完成：{} 条", b.posts.len());
                    }
                    Err(e) => s.error = e.clone(),
                }
            }
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
        });
    }

    pub(crate) fn confirm_import(&mut self) {
        if self.import.archive.is_some() {
            self.confirm_archive_import();
            return;
        }
        let (posts, raw) = match &self.import.phase {
            ImportPhase::Preview(b) => (b.posts.clone(), b.raw.clone()),
            _ => return,
        };
        self.import.phase = ImportPhase::Writing;
        let outcome = self.rt.block_on(async {
            let mut s = self.core.store.write().await;
            let r = s.merge(posts, &xarch::util::now_stamp());
            // 与 Web 版一致：只有真新增才留备份，重复导入不反复占磁盘
            if r.0 > 0 {
                if let Some(raw) = raw {
                    s.backup_import(&raw);
                }
            }
            s.save().map(|_| r)
        });
        match outcome {
            Ok((added, total)) => {
                self.reload_rows();
                self.import.phase = ImportPhase::Done { added, total };
            }
            Err(e) => self.import.phase = ImportPhase::Error(format!("写库失败：{e}")),
        }
    }

    /// 每帧推进导入状态：异步结果、系统文件选择器的返回、抓取进度。
    pub(crate) fn poll_import(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "android")]
        if self.st.page == Page::Import {
            if let Some(path) = crate::import_bridge::take_picked() {
                self.import.picked = Some(path);
            }
        }
        if let Some(path) = self.import.picked.take() {
            self.start_read_path(path);
        }
        let ready = self
            .import
            .pending
            .as_ref()
            .and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(res) = ready {
            self.import.pending = None;
            if self.import.archive_writing {
                self.import.archive_writing = false;
                self.import.phase = match res {
                    Ok(b) => ImportPhase::Done {
                        added: b.added,
                        total: b.total,
                    },
                    Err(e) => ImportPhase::Error(e),
                };
            } else {
                self.import.phase = match res {
                    Ok(b) => ImportPhase::Preview(b),
                    Err(e) => ImportPhase::Error(e),
                };
            }
            // `--confirm`：截图回归用，解析完自动点确认，验证写库链路
            if has_flag("--confirm") && matches!(self.import.phase, ImportPhase::Preview(_)) {
                self.confirm_import();
            }
        }
        if matches!(self.import.phase, ImportPhase::Fetching) {
            if let Ok(s) = self.core.sync.lock() {
                self.import.status = if s.running {
                    format!("已抓到第 {} 页 · {} 条 · {}", s.pages, s.posts, s.msg)
                } else {
                    s.msg.clone()
                };
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }

    pub(crate) fn pick_archive_file(&mut self) {
        #[cfg(not(target_os = "android"))]
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("XARC 归档", &["xarc"])
            .pick_file()
        {
            self.import.archive_path = p.to_string_lossy().into_owned();
        }
        #[cfg(target_os = "android")]
        if let Err(e) = crate::import_bridge::pick_archive() {
            self.say(format!("打不开文件选择器：{e}"));
        }
    }

    pub(crate) fn start_read_archive(&mut self, path: String, password: String) {
        if let Err(e) = std::fs::metadata(&path) {
            self.import.phase = ImportPhase::Error(format!("读不到归档：{e}"));
            return;
        }
        let total = self.rt.block_on(async { self.core.store.read().await.posts.len() });
        let known: std::collections::HashSet<String> = self.rt.block_on(async {
            self.core
                .store
                .read()
                .await
                .posts
                .iter()
                .map(|p| p.id.clone())
                .collect()
        });
        let slot = Arc::new(Mutex::new(None));
        self.import.pending = Some(slot.clone());
        self.import.phase = ImportPhase::Reading("xarc 归档".into());
        self.import.archive = Some((path.clone(), password.clone()));
        self.rt.spawn(async move {
            let res: ImportResult = async {
                let joined = tokio::task::spawn_blocking(move || -> std::io::Result<ImportBundle> {
                use xarch::archive::{ArchiveReader, ReadOptions};
                let f = std::fs::File::open(&path)?;
                let pw = if password.is_empty() {
                    None
                } else {
                    Some(password)
                };
                let (_r, meta) = ArchiveReader::open(
                    f,
                    ReadOptions {
                        password: pw,
                    },
                )?;
                let added = meta
                    .posts
                    .iter()
                    .filter(|p| !known.contains(&p.id))
                    .count();
                let samples = meta.posts.iter().take(3).map(Self::sample_of).collect();
                Ok(ImportBundle {
                    label: "xarc 归档".into(),
                    raw: None,
                    posts: meta.posts,
                    added,
                    total: total + added,
                    samples,
                })
                })
                .await
                .map_err(|e| e.to_string())?;
                joined.map_err(|e| e.to_string())
            }.await;
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
        });
    }

    pub(crate) fn confirm_archive_import(&mut self) {
        let Some((path, password)) = self.import.archive.take() else {
            return;
        };
        self.import.phase = ImportPhase::Writing;
        self.import.archive_writing = true;
        let slot = Arc::new(Mutex::new(None));
        self.import.pending = Some(slot.clone());
        let core = self.core.clone();
        let (root, known, total) = self.rt.block_on(async {
            let s = core.store.read().await;
            (
                s.root.clone(),
                s.posts.iter().map(|p| p.id.clone()).collect::<std::collections::HashSet<_>>(),
                s.posts.len(),
            )
        });
        self.rt.spawn(async move {
            let read_res = async {
                let joined = tokio::task::spawn_blocking(move || -> std::io::Result<ImportBundle> {
                use xarch::archive::{ArchiveReader, EntryIndex, ReadOptions, KIND_INDEX, KIND_META};
                let f = std::fs::File::open(&path)?;
                let pw = if password.is_empty() {
                    None
                } else {
                    Some(password)
                };
                let (mut r, meta) = ArchiveReader::open(f, ReadOptions { password: pw })?;
                let mut index: Vec<EntryIndex> = Vec::new();
                while let Some(e) = r.next_entry()? {
                    if e.kind == KIND_META {
                        continue;
                    }
                    if e.kind == KIND_INDEX {
                        let mut buf = Vec::new();
                        r.read_entry_data(&e, &mut buf)?;
                        index = serde_json::from_slice(&buf).map_err(|er| {
                            std::io::Error::new(std::io::ErrorKind::InvalidData, format!("归档索引损坏：{er}"))
                        })?;
                        continue;
                    }
                    let base = std::path::Path::new(&e.name)
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("非法条目路径：{}", e.name)))?;
                    if base.contains("..") || base.contains('/') || base.contains('\\') {
                        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("非法条目路径：{}", e.name)));
                    }
                    let post = meta
                        .posts
                        .iter()
                        .find(|p| base == format!("{}.md", p.id) || base.starts_with(&format!("{}_", p.id)))
                        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("归档条目不属于任何帖子：{base}")))?;
                    let dir = root.join(&post.sn).join("status");
                    std::fs::create_dir_all(&dir)?;
                    let dst = dir.join(&base);
                    let mut buf = Vec::new();
                    r.read_entry_data(&e, &mut buf)?;
                    let crc = r.last_crc();
                    let exist = std::fs::metadata(&dst)
                        .map(|m| m.len() == buf.len() as u64)
                        .unwrap_or(false);
                    if !exist {
                        let tmp = dir.join(format!("{base}.part"));
                        std::fs::write(&tmp, &buf)?;
                        std::fs::rename(&tmp, &dst)?;
                    }
                    if let (Some(c), Some(ix)) = (
                        crc,
                        index.iter().find(|x| x.path.ends_with(&base)),
                    ) {
                        if ix.crc32 != c {
                            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("归档条目校验失败：{base}")));
                        }
                    }
                }
                let added = meta
                    .posts
                    .iter()
                    .filter(|p| !known.contains(&p.id))
                    .count();
                Ok(ImportBundle {
                    label: "xarc 归档".into(),
                    raw: None,
                    posts: meta.posts,
                    added,
                    total: total + added,
                    samples: Vec::new(),
                })
                })
                .await
                .map_err(|e| e.to_string())?;
                joined.map_err(|e| e.to_string())
            }.await;
            // 写库返回主线程侧执行（需要 tokio 的 RwLock）
            let res = match read_res {
                Ok(b) => {
                    let mut s = core.store.write().await;
                    let r = s.merge(b.posts.clone(), &xarch::util::now_stamp());
                    s.save()
                        .map(|_| ImportBundle {
                            added: r.0,
                            total: r.1,
                            ..b
                        })
                        .map_err(|e| format!("写库失败：{e}"))
                }
                Err(e) => Err(e),
            };
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
        });
    }
}
