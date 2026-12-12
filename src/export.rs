//! 导出编排：元数据 JSON 与 xarc 归档，桌面直接写文件、Android 走 SAF 输出流。

use crate::app::NativeApp;
use crate::prelude::*;

impl NativeApp {
    pub(crate) fn pick_export_target(&mut self, json_mode: bool) {
        self.export.pending_json = json_mode;
        let ext = if json_mode { "json" } else { "xarc" };
        let name = format!(
            "x-likes-{}.{}",
            chrono::Local::now().format("%Y%m%d-%H%M"),
            ext
        );
        #[cfg(not(target_os = "android"))]
        {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("X 存档", &[ext])
                .set_file_name(&name)
                .save_file()
            {
                self.start_export(p.to_string_lossy().into_owned());
            }
        }
        #[cfg(target_os = "android")]
        {
            let _ = name;
            if let Err(e) = export_bridge::pick(json_mode) {
                self.say(format!("打不开保存对话框：{e}"));
            }
        }
    }

    pub(crate) fn open_export_sink(path: &str) -> std::io::Result<Box<dyn std::io::Write + Send>> {
        #[cfg(not(target_os = "android"))]
        {
            Ok(Box::new(std::fs::File::create(path)?))
        }
        #[cfg(target_os = "android")]
        {
            let _ = path;
            Ok(Box::new(export_bridge::JniWriter::new()?))
        }
    }

    pub(crate) fn start_export(&mut self, path: String) {
        let json_mode = self.export.pending_json;
        let ids: Vec<String> = match self.export.scope {
            ExportScope::All => self.st.rows.iter().map(|r| r.id.clone()).collect(),
            ExportScope::Filter => self
                .st
                .visible()
                .into_iter()
                .filter_map(|i| self.st.rows.get(i).map(|r| r.id.clone()))
                .collect(),
            ExportScope::Selected => self
                .st
                .selected
                .and_then(|i| self.st.rows.get(i))
                .map(|r| vec![r.id.clone()])
                .unwrap_or_default(),
        };
        if ids.is_empty() {
            self.export.phase = ExportPhase::Error("当前范围没有帖子".into());
            return;
        }

        // 在异步线程里拿锁、读盘，UI 不阻塞；取完就释放锁。
        let core = self.core.clone();
        let (plan, media_count) = self.rt.block_on(async {
            let s = core.store.read().await;
            let wanted: std::collections::HashSet<&str> =
                ids.iter().map(String::as_str).collect();
            let mut out = Vec::new();
            let mut total = 0usize;
            for p in s.posts.iter().filter(|p| wanted.contains(p.id.as_str())) {
                let dir = s.post_dir(p);
                let md = std::fs::read(dir.join(format!("{}.md", p.id)))
                    .unwrap_or_else(|_| s.md_body(p).into_bytes());
                let mut files = Vec::new();
                for (i, name) in s.names(p).into_iter().enumerate() {
                    let fp = dir.join(&name);
                    if let Ok(m) = std::fs::metadata(&fp) {
                        if m.is_file() {
                            files.push((name, fp, m.len()));
                        }
                    }
                    let thumb = s.thumb_name(p, i);
                    let tp = dir.join(&thumb);
                    if let Ok(m) = std::fs::metadata(&tp) {
                        if m.is_file() {
                            files.push((thumb, tp, m.len()));
                        }
                    }
                }
                total += files.len();
                out.push((p.clone(), p.sn.clone(), md, files));
            }
            (out, total)
        });

        let meta = xarch::archive::Meta {
            schema: "x-likes-meta".into(),
            version: 1,
            exported_at: chrono::Local::now().to_rfc3339(),
            app_version: "0.1.0".into(),
            post_count: plan.len(),
            posts: plan.iter().map(|p| p.0.clone()).collect(),
            missing_media: Vec::new(),
            source: Some(self.st.root.clone()),
            scope: Some(self.export.scope.label().into()),
            media_count: Some(media_count),
        };

        let slot = Arc::new(Mutex::new(None));
        self.export.pending = Some(slot.clone());
        self.export.phase = ExportPhase::Running;
        self.export.cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        {
            let mut p = self
                .export
                .progress
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *p = state::ExportProgress {
                total: plan.len(),
                ..Default::default()
            };
        }

        let password = if self.export.encrypt {
            Some(std::mem::take(&mut self.export.password))
        } else {
            None
        };
        self.export.confirm.clear();
        self.export.acknowledge = false;
        let progress = self.export.progress.clone();
        let cancel = self.export.cancel.clone();
        let path2 = path.clone();

        self.rt.spawn(async move {
            let res: ExportResult = async {
                if json_mode {
                    let joined = tokio::task::spawn_blocking(
                        move || -> std::io::Result<state::ExportSummary> {
                            use std::io::Write as _;
                            let bytes = serde_json::to_vec_pretty(&meta)
                                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
                            // 一律走 sink：Android 的落点是 SAF 的 `content://` URI，
                            // std::fs::write 只会拿到 ENOENT（那个字符串不是文件路径）。
                            let mut sink = Self::open_export_sink(&path2)?;
                            sink.write_all(&bytes)?;
                            sink.flush()?;
                            Ok(state::ExportSummary {
                                path: path2,
                                posts: meta.post_count,
                                media: 0,
                                bytes: bytes.len() as u64,
                                encrypted: false,
                                json_mode: true,
                            })
                        },
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                    joined.map_err(|e| e.to_string())
                } else {
                    let joined = tokio::task::spawn_blocking(
                        move || -> std::io::Result<state::ExportSummary> {
                            let mut sink = Self::open_export_sink(&path2)?;
                            let mut w = xarch::archive::ArchiveWriter::new(
                                &mut sink,
                                xarch::archive::WriteOptions { password },
                            )?;
                            let encrypted = w.encrypted();
                            let meta_json = serde_json::to_vec(&meta)
                                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
                            w.write_bytes(
                                xarch::archive::KIND_META,
                                xarch::archive::METHOD_DEFLATE,
                                "meta.json",
                                &meta_json,
                                true,
                            )?;
                            let mut media = 0usize;
                            for (post, sn, md, files) in &plan {
                                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                                    return Err(std::io::Error::new(
                                        std::io::ErrorKind::Interrupted,
                                        "已取消",
                                    ));
                                }
                                let entry = format!("{}/status/{}.md", sn, post.id);
                                w.write_bytes(
                                    xarch::archive::KIND_MD,
                                    xarch::archive::METHOD_DEFLATE,
                                    &entry,
                                    md,
                                    true,
                                )?;
                                for (name, fp, size) in files {
                                    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                                        return Err(std::io::Error::new(
                                            std::io::ErrorKind::Interrupted,
                                            "已取消",
                                        ));
                                    }
                                    let base = fp
                                        .file_name()
                                        .map(|x| x.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| name.clone());
                                    let ename = format!("{}/status/{}", sn, base);
                                    let kind = if base.contains("_thumb") {
                                        xarch::archive::KIND_THUMB
                                    } else {
                                        xarch::archive::KIND_MEDIA
                                    };
                                    let mut f = std::fs::File::open(fp)?;
                                    w.write_stream(kind, &ename, &mut f, *size)?;
                                    media += 1;
                                    let mut pg = progress
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    pg.bytes += *size;
                                }
                                let mut pg = progress.lock().unwrap_or_else(|e| e.into_inner());
                                pg.done += 1;
                            }
                            w.finish()?;
                            drop(sink);
                            // Android 上 path2 是 URI，拿不到元数据；用实际写出的字节数。
                            let n = progress.lock().map(|p| p.bytes).unwrap_or(0);
                            Ok(state::ExportSummary {
                                path: path2,
                                posts: plan.len(),
                                media,
                                bytes: n,
                                encrypted,
                                json_mode: false,
                            })
                        },
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                    joined.map_err(|e| e.to_string())
                }
            }
            .await;
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
        });
    }

    pub(crate) fn poll_export(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "android")]
        if self.st.page == Page::Export {
            if let Some(path) = export_bridge::take_picked() {
                self.start_export(path);
            }
        }
        let ready = self
            .export
            .pending
            .as_ref()
            .and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(res) = ready {
            self.export.pending = None;
            self.export.phase = match res {
                Ok(s) => ExportPhase::Done(s),
                Err(e) => ExportPhase::Error(e),
            };
        }
        if matches!(self.export.phase, ExportPhase::Running) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}
