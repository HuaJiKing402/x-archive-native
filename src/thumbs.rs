//! 缩略图：核心库取字节 → 后台线程解码 → 主线程上传纹理。
//!
//! 为什么必须异步：40 张 jpg 同步解码实测 2780 ms（≈70 ms/张），首屏会卡成 3 秒。
//! 所以这里只有「解码」在后台线程，「上传纹理」留在主线程——egui 的 GL 上下文不在
//! 渲染线程之外，跨线程上传只会引入一类新的崩溃。
//!
//! 缓存策略：
//! - 只对当前视口里真正画到的卡片发请求（`want`），不去预取整库；
//! - 同时在飞的请求最多 [`IN_FLIGHT`] 个，超出的等下一帧（滚动时不会一口气打满网络）；
//! - 纹理按最近使用淘汰，上限 [`MAX_TEXTURES`]；淘汰只是丢掉 `TextureHandle`，GL 纹理跟着释放；
//! - 取不到图的条目记成 `Failed`，[`RETRY_AFTER`] 内不再重试（核心库那边还有 12 小时的 miss 标记）。

use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;

/// 同时在飞的请求数。解码占 CPU、取图占网络，两三个就够填满视口。
const IN_FLIGHT: usize = 6;
/// 纹理缓存上限（约 240 × 640px ≈ 60 MB 显存/内存）
const MAX_TEXTURES: usize = 240;
/// 解码目标边长：卡片最大也就 600pt 宽，再大是浪费
const MAX_EDGE: u32 = 640;
/// 失败后多久允许再试一次（核心库的 miss 标记更久，这里只是给「刚下完」留个机会）
const RETRY_AFTER: Duration = Duration::from_secs(45);
const WORKERS: usize = 2;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    id: String,
    idx: usize,
}

enum Entry {
    Loading,
    Ready {
        tex: egui::TextureHandle,
        last: u64,
    },
    Failed(Instant),
}

struct Request {
    key: Key,
    want_frame: bool,
}

struct Reply {
    key: Key,
    image: Option<egui::ColorImage>,
}

pub struct Thumbs {
    /// 解码完成时用它请求重绘——界面是事件驱动的，没人重绘就看不到图
    ctx: egui::Context,
    /// 缩略图专用的 runtime。worker 各持一个 Arc，进程退出时 runtime 会等它们
    /// 跑完当前这次取图再销毁——否则 `block_on` 里会撞上「runtime is shutting down」。
    #[allow(dead_code)]
    rt: Arc<tokio::runtime::Runtime>,
    entries: HashMap<Key, Entry>,
    /// 发请求用的通道；worker 线程常驻
    tx: tokio::sync::mpsc::UnboundedSender<Request>,
    rx: Receiver<Reply>,
    loading: usize,
    tick: u64,
    ready: usize,
    /// 连续多少帧处于「没有在飞请求」的状态；截图回归靠它判断真的稳定了
    idle_ticks: u32,
}

impl Thumbs {
    /// 启动 [`WORKERS`] 个解码线程。`rt` 用来在后台线程里跑核心库的异步取图。
    pub fn spawn(ctx: &egui::Context, app: Arc<crate::core::App>, threads: usize) -> Self {
        let rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(threads.max(1))
                .enable_all()
                .build()
                .expect("thumb runtime"),
        );
        let (tx, rx_req) = tokio::sync::mpsc::unbounded_channel::<Request>();
        let (tx_rep, rx_rep) = std::sync::mpsc::channel::<Reply>();
        let shared = Arc::new(std::sync::Mutex::new(rx_req));
        let worker_ctx = ctx.clone();

        for i in 0..WORKERS {
            let rx_req = shared.clone();
            let tx_rep = tx_rep.clone();
            let app = app.clone();
            let rt = rt.clone();
            let ctx = worker_ctx.clone();
            std::thread::Builder::new()
                .name(format!("thumb-{i}"))
                .spawn(move || loop {
                    // 从共享接收端取一个请求；所有 worker 都退出时通道关闭
                    let req = {
                        let mut guard = match rx_req.lock() {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                        match guard.blocking_recv() {
                            Some(r) => r,
                            None => return,
                        }
                    };
                    let t0 = std::time::Instant::now();
                    let bytes = rt.block_on(async {
                        crate::core::load_thumb(&app, &req.key.id, req.key.idx, false, req.want_frame)
                            .await
                    });
                    if std::env::var("XPM_DEBUG_SHOT").is_ok() {
                        eprintln!(
                            "thumb {} /{} -> {:?} in {} ms",
                            req.key.id,
                            req.key.idx,
                            bytes.as_ref().map(|t| t.source),
                            t0.elapsed().as_millis()
                        );
                    }
                    let image = bytes.as_ref().and_then(|t| decode(&t.bytes));
                    let dbg = std::env::var("XPM_DEBUG_SHOT").is_ok();
                    if tx_rep.send(Reply { key: req.key, image }).is_err() {
                        if dbg {
                            eprintln!("reply send failed");
                        }
                        return; // 界面已经关掉
                    }
                    if dbg {
                        eprintln!("reply sent");
                    }
                    ctx.request_repaint();
                })
                .ok();
        }

        Self {
            ctx: ctx.clone(),
            rt,
            entries: HashMap::new(),
            tx,
            rx: rx_rep,
            loading: 0,
            tick: 0,
            ready: 0,
            idle_ticks: 0,
        }
    }

    /// 每帧调用：收解码结果、上传纹理。
    pub fn poll(&mut self, ctx: &egui::Context) {
        let _ = &self.ctx;
        let dbg = std::env::var("XPM_DEBUG_SHOT").is_ok();
        self.idle_ticks = if self.loading == 0 {
            self.idle_ticks.saturating_add(1)
        } else {
            0
        };
        self.tick += 1;
        while let Ok(rep) = self.rx.try_recv() {
            if dbg {
                eprintln!("poll got reply {}", rep.key.id);
            }
            self.loading = self.loading.saturating_sub(1);
            match rep.image {
                Some(img) => {
                    self.evict_if_needed();
                    let tex = ctx.load_texture(
                        format!("thumb-{}-{}", rep.key.id, rep.key.idx),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    let last = self.tick;
                    self.entries.insert(rep.key, Entry::Ready { tex, last });
                    self.ready += 1;
                }
                None => {
                    self.entries.insert(rep.key, Entry::Failed(Instant::now()));
                }
            }
        }
    }

    /// 取一张图：已就绪直接返回纹理，否则按需发请求（去重 + 限流）。
    /// 返回克隆的句柄（内部是 Arc，克隆很便宜）：这样调用方不必一直借着缓存。
pub fn want(&mut self, id: &str, idx: usize, want_frame: bool) -> Option<egui::TextureHandle> {
        let key = Key {
            id: id.to_owned(),
            idx,
        };
        let tick = self.tick;
        // 已就绪：更新最近使用时间后立刻返回（这条路径之后不再借用 entries，NLL 允许）
        if let Some(Entry::Ready { tex, last }) = self.entries.get_mut(&key) {
            *last = tick;
            return Some(tex.clone());
        }
        // 正在取 / 刚失败过 / 已排满：都不重复发
        let blocked = match self.entries.get(&key) {
            Some(Entry::Loading) => true,
            Some(Entry::Failed(at)) => at.elapsed() < RETRY_AFTER,
            _ => false,
        };
        if blocked || self.loading >= IN_FLIGHT {
            return None;
        }
        if self.tx.send(Request { key: key.clone(), want_frame }).is_ok() {
            self.loading += 1;
            self.entries.insert(key, Entry::Loading);
        }
        None
    }

    /// 这条媒体是不是已经确认「没有任何画面」——界面据此换成元信息卡。
    pub fn failed(&self, id: &str, idx: usize) -> bool {
        matches!(
            self.entries.get(&Key {
                id: id.to_owned(),
                idx
            }),
            Some(Entry::Failed(_))
        )
    }

    /// 已就绪的纹理数量。
    pub fn ready_count(&self) -> usize {
        self.ready
    }

    /// 已经连续 3 帧没有在飞的请求。要求「连续」是因为：最后一帧的请求可能
    /// 刚刚失败、界面还没来得及按失败状态重画，早一帧拍就会拍到占位色块。
    pub fn idle(&self) -> bool {
        self.loading == 0 && self.idle_ticks >= 3
    }

    /// (已就绪, 在飞, 失败) —— 调试与回归用
    pub fn stats(&self) -> (usize, usize, usize) {
        let failed = self
            .entries
            .values()
            .filter(|e| matches!(e, Entry::Failed(_)))
            .count();
        (self.ready, self.loading, failed)
    }

    fn evict_if_needed(&mut self) {
        if self.entries.len() <= MAX_TEXTURES {
            return;
        }
        // 找最久没被画到的若干条丢掉；丢 TextureHandle 即释放 GL 纹理
        let mut old: Vec<(u64, Key)> = self
            .entries
            .iter()
            .filter_map(|(k, e)| match e {
                Entry::Ready { last, .. } => Some((*last, k.clone())),
                _ => None,
            })
            .collect();
        old.sort_by_key(|(last, _)| *last);
        for (_, key) in old.into_iter().take(self.entries.len() - MAX_TEXTURES) {
            self.entries.remove(&key);
        }
    }
}

/// 解码 + 缩放到 [`MAX_EDGE`]，统一转 RGBA。gif 只取第一帧（`image` 的默认行为）。
fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let longest = w.max(h);
    let img = if longest > MAX_EDGE {
        let scale = MAX_EDGE as f32 / longest as f32;
        let (nw, nh) = (
            ((w as f32 * scale) as u32).max(1),
            ((h as f32 * scale) as u32).max(1),
        );
        img.resize(nw, nh, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}
