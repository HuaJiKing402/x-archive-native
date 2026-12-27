//! 界面状态：把库里 1105 条帖子压成一份轻量快照，供每帧直接读，不去碰锁和磁盘。

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::core::Post;

/// 当前页面。窄屏时详情是整页；宽屏时详情是右侧面板，但状态是同一个。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Library,
    /// 「猜你想看」：按看过的作者与热度排的一屏候选，独立成页挂在列表旁边。
    Recs,
    Detail(usize),
    Downloads,
    Authors,
    Settings,
    /// 设置下的「关于」子页：原来的目录 / 统计 / 渲染信息都收在这里。
    About,
    /// 设置下的「导入数据」子页：JSON 文件 / cURL 抓取 / xarc 归档。
    Import,
    /// 设置下的「导出数据」子页：元数据 JSON / xarc 归档。
    Export,
    /// 设置下的「统计」子页：时间分布、作者榜、媒体构成。
    Stats,
}

impl Page {
    /// 底部胶囊导航用的页面标签；详情页算在「列表」里，关于/导入算在「设置」里。
    pub fn tab_label(self) -> &'static str {
        match self {
            Page::Library | Page::Detail(_) => "列表",
            Page::Recs => "推荐",
            Page::Downloads => "下载",
            Page::Authors => "作者",
            Page::Settings | Page::About | Page::Import | Page::Export | Page::Stats => "设置",
        }
    }

    /// 工具栏标题。与 `tab_label` 不同：导入 / 关于虽然算在「设置」栏下，
    /// 标题要写清楚自己是哪一页。
    pub fn title(self) -> &'static str {
        match self {
            Page::Library | Page::Detail(_) => "X 点赞存档",
            Page::Recs => "推荐",
            Page::Downloads => "下载",
            Page::Authors => "作者",
            Page::Settings => "设置",
            Page::About => "关于",
            Page::Import => "导入数据",
            Page::Export => "导出数据",
            Page::Stats => "统计",
        }
    }

    /// 这一页的返回键该退到哪；`None` 表示已经在根页面，再退就退出应用。
    pub fn back_target(self) -> Option<Page> {
        match self {
            Page::Library => None,
            // 关于 / 统计 / 导入 / 导出都是设置的子页，退一步回设置而不是直接回列表
            Page::About | Page::Import | Page::Export | Page::Stats => Some(Page::Settings),
            _ => Some(Page::Library),
        }
    }
}

// Filter / BadgeKind 由核心库统一定义，两端共用；这里只 re-export。
pub(crate) use crate::core::{BadgeKind, Filter, PostState};

/// 一张卡片需要的全部信息。刻意不含 `Post` 本体：列表里不需要媒体直链。
pub struct Row {
    pub id: String,
    pub sn: String,
    pub name: String,
    /// 列表用的单行摘要
    pub text: String,
    /// 详情用的全文
    pub full: String,
    pub date: String,
    pub iso: String,
    pub media: usize,
    pub dl: usize,
    pub bytes: u64,
    pub md: bool,
    pub fav: u64,
    pub rt: u64,
    pub reply: u64,
    pub views: u64,
    /// 第一个媒体的类型与分辨率，详情页展示用
    pub kind: String,
    /// 第一项媒体的分辨率（卡片用）
    pub res: Option<(u64, u64)>,
    /// 每一项媒体的分辨率，与 `media` 一一对应。详情页要按各自比例排高度，
    /// 只有第一项的宽高是不够的（17 张图的帖子每张比例都可能不同）。
    pub media_res: Vec<(u64, u64)>,
    /// 每一项媒体的类型（`photo` / `video` / `gif`），与 `media` 一一对应。
    /// 详情页靠它决定哪些项要出「播放」按钮。
    pub media_kinds: Vec<String>,
    /// 媒体已从 X 下架（下载时 403）。列表里单独一档筛选，也不再进下载队列。
    pub gone: bool,
}

impl Row {
    /// 用核心库的统一规则现算状态（判定只有几次比较，开销可忽略）。
    pub fn state(&self) -> PostState {
        PostState::of(self.media, self.dl, self.md, self.gone)
    }

    pub fn archived(&self) -> bool {
        self.state().is_archived()
    }

    /// 还值得下吗：失效的帖子重试多少次都是 403。
    pub fn downloadable(&self) -> bool {
        self.state().is_downloadable()
    }

    /// 卡片右上角的徽章：已存档 / 未下载 / 纯文字
    pub fn badge(&self) -> (&'static str, BadgeKind) {
        self.state().badge()
    }

    pub fn size_text(&self) -> String {
        if self.bytes == 0 {
            String::new()
        } else if self.bytes >= 1024 * 1024 {
            format!("{:.1} MB", self.bytes as f64 / 1048576.0)
        } else {
            format!("{} KB", (self.bytes / 1024).max(1))
        }
    }
}

pub struct Author {
    pub sn: String,
    pub name: String,
    /// 帖子总数
    pub count: usize,
    /// 其中已存档的条数（列表里显示存档进度）
    pub archived: usize,
    /// 累计喜欢 / 浏览——作者页用它当「谁值得先看」的依据
    pub fav_sum: u64,
    pub views_sum: u64,
    /// 最近一条帖子的 ISO 时间（行里只取日期部分）
    pub last_iso: String,
    /// 失效条数（有才在行里点一个红点）
    pub gone: usize,
}

/// 作者页的排序方式。存在 `UiState` 里，切页不丢。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthorSort {
    /// 按作者名首字母 A-Z（中文/emoji 归 '#'，排在最后）
    Alpha,
    /// 按帖子数（多在前）
    Count,
    /// 按猜你想看的点开次数——`Rec::affinity`
    Affinity,
}

/// 媒体占用：帖子里已下载媒体的字节合计，设置页展示用。
pub fn media_bytes(rows: &[Row]) -> u64 {
    rows.iter().map(|r| r.bytes).sum()
}

/// 全库统计快照。数字全部来自 `rows`，`recount()` 时一起算，
/// 页面上不再做二次遍历——1142 条的页面每帧扫一遍纯属浪费。
#[derive(Default)]
pub struct Stats {
    pub posts: usize,
    pub authors: usize,
    /// 带媒体的帖子数（其余是纯文字）
    pub with_media: usize,
    pub media: usize,
    pub photos: usize,
    pub videos: usize,
    pub gifs: usize,
    /// 已落盘的媒体项数
    pub downloaded: usize,
    /// 媒体已失效（下载时 403）的帖子数
    pub gone: usize,
    pub bytes: u64,
    pub fav: u64,
    pub rt: u64,
    pub reply: u64,
    pub views: u64,
    /// 最早 / 最晚一条的日期（`YYYY-MM-DD`），空库为空串
    pub first: String,
    pub last: String,
    /// 按年分布，年份升序
    pub by_year: Vec<(i32, usize)>,
    /// 作者榜前几名：(handle, 显示名, 条数)
    pub top: Vec<(String, String, usize)>,
}

/// 「猜你想看」的会话内记忆。
///
/// 没有服务端、也不该偷偷存浏览记录：这些都只活在本次运行里，
/// 关掉应用就忘了。`seen` 负责去重，`affinity` 负责「点开过谁的帖子」。
#[derive(Default)]
pub struct Rec {
    pub seen: std::collections::HashSet<String>,
    pub affinity: BTreeMap<String, f32>,
    /// 候选行下标，按分数降序，最多 [`REC_POOL`] 条。
    /// 「换一批」直接轮转这个列表，不用再记偏移。
    pub picks: Vec<usize>,
    /// 需要重算：库重读之后行下标可能整体变了，必须重算。
    dirty: bool,
    /// 推荐页里点开过帖子：信号先攒着，等「换一批」再应用。
    /// 这样从详情返回时当前这一屏保持原样，不会一进一出就换一屏。
    pending: bool,
}

/// 候选池大小：够「换一批」转几圈，又不至于把冷门内容也排进来。
const REC_POOL: usize = 24;

/// 见过多少条之后就不再影响推荐（防止长时间使用后集合无限涨）。
const REC_SEEN_CAP: usize = 400;

pub struct UiState {
    pub rows: Vec<Row>,
    pub authors: Vec<Author>,
    /// 作者页当前排序方式（切页/返回不丢）
    pub author_sort: AuthorSort,
    pub counts: [usize; 4],
    /// 全库统计（设置 → 统计页用），随 `recount()` 一起刷新
    pub stats: Stats,
    /// 「猜你想看」的浏览记忆与候选
    pub rec: Rec,
    pub root: String,
    pub q: String,
    pub filter: Filter,
    pub page: Page,
    /// 从哪一页点进详情的。返回键要退回「来路」而不是永远回列表——
    /// 推荐页点开一条，退出来还在推荐页，否则一翻就丢位置。
    pub detail_from: Page,
    pub selected: Option<usize>,
    pub notice: Option<String>,
    /// 底部轻提示：文案 + 到期时刻。`notice` 只在宽屏顶栏显示，手机上看不到，
    /// 所以「点了播放没反应」这类即时反馈走这条通道。
    pub toast: Option<(String, std::time::Instant)>,
}

impl UiState {
    pub async fn load(core: &crate::core::App) -> Self {
        let (root, rows) = {
            let s = core.store.read().await;
            let rows = s
                .posts
                .iter()
                .map(|p| {
                    let (dl, bytes) = s.downloaded(p);
                    Row {
                        id: p.id.clone(),
                        sn: p.sn.clone(),
                        name: p.name.clone(),
                        text: head(&p.text, 180),
                        full: p.text.clone(),
                        date: p.date.clone(),
                        iso: p.iso.clone(),
                        media: p.media.len(),
                        dl,
                        bytes,
                        md: s.has_md(p),
                        fav: p.fav,
                        rt: p.rt,
                        reply: p.reply,
                        views: p.views,
                        kind: p.media.first().map(|m| m.kind.clone()).unwrap_or_default(),
                        res: p
                            .media
                            .first()
                            .map(|m| (m.w, m.h))
                            .filter(|(w, h)| *w > 0 && *h > 0),
                        media_res: p.media.iter().map(|m| (m.w, m.h)).collect(),
                        media_kinds: p.media.iter().map(|m| m.kind.clone()).collect(),
                        gone: p.gone,
                    }
                })
                .collect::<Vec<_>>();
            (s.root.display().to_string(), rows)
        };

        let mut rows = rows;
        // 与 Web 版一致：新的在前
        rows.sort_by(|a, b| b.iso.cmp(&a.iso));

        // 作者页要的六个数字都在这一趟里算齐，不为它单独再扫一遍 rows。
        #[derive(Default)]
        struct Agg<'a> {
            name: &'a str,
            count: usize,
            archived: usize,
            fav: u64,
            views: u64,
            last: &'a str,
            gone: usize,
        }
        let mut by_author: BTreeMap<&str, Agg<'_>> = BTreeMap::new();
        for r in &rows {
            let e = by_author.entry(r.sn.as_str()).or_insert_with(|| Agg {
                name: r.name.as_str(),
                last: r.iso.as_str(),
                ..Agg::default()
            });
            e.count += 1;
            if r.archived() {
                e.archived += 1;
            }
            e.fav += r.fav;
            e.views += r.views;
            if r.gone {
                e.gone += 1;
            }
            if r.iso.as_str() > e.last {
                e.last = r.iso.as_str();
            }
        }
        let mut authors: Vec<Author> = by_author
            .into_iter()
            .map(|(sn, a)| Author {
                sn: sn.to_string(),
                name: a.name.to_string(),
                count: a.count,
                archived: a.archived,
                fav_sum: a.fav,
                views_sum: a.views,
                last_iso: a.last.to_string(),
                gone: a.gone,
            })
            .collect();
        authors.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.sn.cmp(&b.sn)));

        let mut st = Self {
            counts: [0; 4],
            rows,
            authors,
            author_sort: AuthorSort::Alpha,
            stats: Stats::default(),
            rec: Rec::default(),
            root,
            q: String::new(),
            filter: Filter::All,
            page: Page::Library,
            detail_from: Page::Library,
            selected: None,
            notice: None,
            toast: None,
        };
        st.recount();
        st
    }

    pub fn recount(&mut self) {
        let mut c = [0usize; 4];
        let mut s = Stats {
            authors: self.authors.len(),
            ..Stats::default()
        };
        let mut years: BTreeMap<i32, usize> = BTreeMap::new();
        for r in &self.rows {
            c[0] += 1;
            if r.gone {
                c[3] += 1;
            } else if r.archived() {
                c[2] += 1;
            } else if r.media > 0 {
                c[1] += 1;
            }

            s.posts += 1;
            if r.gone {
                s.gone += 1;
            }
            s.media += r.media;
            s.downloaded += r.dl;
            s.bytes += r.bytes;
            s.fav += r.fav;
            s.rt += r.rt;
            s.reply += r.reply;
            s.views += r.views;
            if r.media > 0 {
                s.with_media += 1;
            }
            for k in &r.media_kinds {
                match k.as_str() {
                    "video" => s.videos += 1,
                    "animated_gif" => s.gifs += 1,
                    _ => s.photos += 1,
                }
            }
            if let Some(y) = r.iso.get(0..4).and_then(|v| v.parse::<i32>().ok()) {
                *years.entry(y).or_insert(0) += 1;
            }
        }
        s.by_year = years.into_iter().collect();
        // rows 已按时间倒序：首条最新、末条最早
        s.last = self.rows.first().map(|r| r.date.clone()).unwrap_or_default();
        s.first = self.rows.last().map(|r| r.date.clone()).unwrap_or_default();
        s.top = self
            .authors
            .iter()
            .take(8)
            .map(|a| (a.sn.clone(), a.name.clone(), a.count))
            .collect();

        self.counts = c;
        self.stats = s;
        // 行下标可能整体变了（重读库之后），推荐候选必须重算
        self.rec.dirty = true;
    }

    pub fn count_of(&self, f: Filter) -> usize {
        match f {
            Filter::All => self.counts[0],
            Filter::Pending => self.counts[1],
            Filter::Archived => self.counts[2],
            Filter::Gone => self.counts[3],
        }
    }

    /// 当前屏幕上是否正显示推荐页。
    ///
    /// 除了推荐页本身，宽屏从推荐点开的详情也保留推荐页在左侧——详情只是右侧面板，
    /// 左侧不该掉回列表。窄屏详情是整页，不算。
    pub fn recs_in_view(&self, wide: bool) -> bool {
        self.page == Page::Recs
            || (wide && matches!(self.page, Page::Detail(_)) && self.detail_from == Page::Recs)
    }

    /// 当前筛选 + 搜索命中的行下标（保持排序）。
    pub fn visible(&self) -> Vec<usize> {
        let q = self.q.trim().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| match self.filter {
                Filter::All => true,
                Filter::Pending => r.downloadable(),
                Filter::Archived => r.archived(),
                Filter::Gone => r.gone,
            })
            .filter(|(_, r)| {
                q.is_empty()
                    || r.text.to_lowercase().contains(&q)
                    || r.name.to_lowercase().contains(&q)
                    || r.sn.to_lowercase().contains(&q)
                    || r.id.contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    // ——— 猜你想看 ——————————————————————————————————————————————
    //
    // 1100 条的量级不需要召回/粗排那一套：一条线性打分 + 作者打散就够了。
    // 三个信号，按重要性排：点开过谁的帖子（亲密度）> 时间新鲜 > 互动热度。

    /// 记下「这条被打开过」：标记已看、给作者加亲密度、让候选下次重算。
    ///
    /// 从列表点开时置 `dirty`：下次进推荐页会按新信号重算，看过的直接排除。
    /// 从推荐页点开走 [`observe_from_recs`](Self::observe_from_recs)，当前这一屏不重算。
    pub fn observe(&mut self, i: usize) {
        self.record_view(i);
        self.rec.dirty = true;
    }

    /// 从推荐页点开一条：只记浏览信号，不动当前候选。
    ///
    /// 从详情返回推荐页时整屏必须保持原样（内容、顺序、滚动位置都不变），
    /// 否则点开一条再退出来就换了一屏；新信号等「换一批」或库重读时再生效。
    pub fn observe_from_recs(&mut self, i: usize) {
        self.record_view(i);
        self.rec.pending = true;
    }

    /// 只记信号，不决定当前候选要不要重算。
    fn record_view(&mut self, i: usize) {
        let Some(r) = self.rows.get(i) else {
            return;
        };
        let (id, sn) = (r.id.clone(), r.sn.clone());
        if !self.rec.seen.contains(&id) && self.rec.seen.len() < REC_SEEN_CAP {
            self.rec.seen.insert(id);
            *self.rec.affinity.entry(sn).or_insert(0.0) += 1.0;
        }
    }

    /// 从作者页点进某人的列表：比「点开一条帖子」更强的兴趣信号。
    pub fn observe_author(&mut self, sn: &str) {
        *self.rec.affinity.entry(sn.to_string()).or_insert(0.0) += 2.0;
        self.rec.dirty = true;
    }

    /// 重算候选（仅在脏标记置位时真的计算）。
    ///
    /// 推荐页里点开帖子只置 `pending`，不会触发这里——从详情返回时候选必须原样不动。
    pub fn refresh_recs(&mut self) {
        if !self.rec.dirty {
            // 队列在后台把某条标成失效时，dirty 不会变（那是下载线程干的事），
            // 所以每帧顺手看一眼候选里还有没有失效的——有就重算，别让红徽章留在推荐页。
            let stale = self
                .rec
                .picks
                .iter()
                .any(|&i| self.rows.get(i).map(|r| r.gone).unwrap_or(true));
            if !stale {
                return;
            }
        }
        self.rec.dirty = false;
        self.rec.pending = false;

        let now = chrono::Utc::now().timestamp() as f64;
        self.rec.picks = pick_recs(&self.rows, &self.rec.seen, &self.rec.affinity, now);
    }

    /// 换一批：有新浏览信号时先按最新信号重算（看过的被排除、亲密度生效），
    /// 再把候选整体左旋三条；没有新信号时只轮转，不重新打分。
    ///
    /// 不重算的理由：分数没变，重算也只会得到同一个顺序（那是「刷新」不是「换一批」）。
    pub fn shuffle_recs(&mut self) {
        if self.rec.pending || self.rec.dirty {
            self.rec.dirty = false;
            self.rec.pending = false;
            let now = chrono::Utc::now().timestamp() as f64;
            self.rec.picks = pick_recs(&self.rows, &self.rec.seen, &self.rec.affinity, now);
        }
        if self.rec.picks.len() > 3 {
            self.rec.picks.rotate_left(3);
        }
    }
}

/// 打分 + 挑选。独立成纯函数：不碰 `self`，测试里能直接喂几行数据看结果。
///
/// 三条规则，按优先级：
/// 1. 看过的直接排除；
/// 2. 按 [`rec_score`] 降序；
/// 3. 每作者最多一条，不够再放宽到两条、最后不限——避免一个人占满整屏。
fn pick_recs(
    rows: &[Row],
    seen: &std::collections::HashSet<String>,
    affinity: &BTreeMap<String, f32>,
    now: f64,
) -> Vec<usize> {
    let mut scored: Vec<(f32, usize)> = rows
        .iter()
        .enumerate()
        // 只推「已存档」的：没下载的帖子没有本地画面（网络取不到就是一片灰），
        // 推过来等于让用户点开一屏占位块；纯文字帖同理（缩略图位本来是空的）。
        // 已失效（404）也排除——点了也下不回来。
        .filter(|(_, r)| r.archived() && !r.gone && !seen.contains(&r.id))
        .map(|(i, r)| {
            let a = affinity.get(&r.sn).copied().unwrap_or(0.0);
            (rec_score(r, a, now), i)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut picks: Vec<usize> = Vec::with_capacity(REC_POOL);
    let mut taken = vec![false; rows.len()];
    for cap in [1u8, 2, u8::MAX] {
        if picks.len() >= REC_POOL {
            break;
        }
        let mut used: BTreeMap<&str, u8> = BTreeMap::new();
        for &i in &picks {
            *used.entry(rows[i].sn.as_str()).or_insert(0) += 1;
        }
        for &(_, i) in &scored {
            if picks.len() >= REC_POOL {
                break;
            }
            if taken[i] {
                continue;
            }
            let n = used.entry(rows[i].sn.as_str()).or_insert(0);
            if *n >= cap {
                continue;
            }
            *n += 1;
            taken[i] = true;
            picks.push(i);
        }
    }
    // 兜底：见过的都排掉了（库小 / 全看过）时，退化成「按热度排的带图帖子」
    if picks.is_empty() {
        picks = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.archived() && !r.gone)
            .map(|(i, _)| i)
            .take(REC_POOL)
            .collect();
    }
    picks
}

/// 单条打分。`affinity` 是作者亲密度（点开过他几条帖子）。
fn rec_score(r: &Row, affinity: f32, now: f64) -> f32 {
    let ts = chrono::DateTime::parse_from_rfc3339(&r.iso)
        .map(|d| d.timestamp() as f64)
        // 日期缺失/坏掉时当作两年前：还能进候选，但排在后面
        .unwrap_or(now - 730.0 * 86400.0);
    let age_days = ((now - ts) / 86400.0).max(0.0);
    let recency = ((-age_days / 560.0).exp()) as f32;
    let eng = (r.fav as f32 * 2.0 + r.rt as f32 * 3.0 + r.reply as f32 * 1.5).ln_1p();
    let reach = (r.views as f32).ln_1p() * 0.12;
    let video = if r.kind == "video" { 0.22 } else { 0.0 };
    let gallery = if r.media > 1 { 0.12 } else { 0.0 };
    recency * 1.2 + eng * 0.55 + reach + affinity * 2.2 + video + gallery
}

// ——— 导入数据：UI 状态与异步结果 ———————————————————————————————

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ImportSource {
    File,
    Curl,
    Archive,
}

/// 候选 JSON 文件（下载目录 / 应用私有目录），由 `import` 模块扫描填充。
pub struct ImportCandidate {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified: String,
}

/// 解析完成、等用户确认的一批帖子。
pub struct ImportBundle {
    pub label: String,
    /// 原始 JSON 文本；cURL 抓取没有原始文件，写库时不备份
    pub raw: Option<String>,
    pub posts: Vec<Post>,
    pub added: usize,
    pub total: usize,
    pub samples: Vec<(String, String)>,
}

pub type ImportResult = Result<ImportBundle, String>;

pub enum ImportPhase {
    Idle,
    Reading(String),
    Fetching,
    Preview(ImportBundle),
    Writing,
    Done { added: usize, total: usize },
    Error(String),
}

pub struct ImportUi {
    pub source: ImportSource,
    pub phase: ImportPhase,
    pub curl: String,
    pub text: String,
    pub path: String,
    pub candidates: Vec<ImportCandidate>,
    /// 抓取时的实时文案（第几页 / 多少条）
    pub status: String,
    /// 系统文件选择器返回的路径（Android 上异步到达）
    pub picked: Option<String>,
    /// xarc 归档的密码与目标路径；确认写库时还要再用一次
    pub archive_path: String,
    pub archive_password: String,
    pub archive: Option<(String, String)>,
    /// 正在回导归档（异步结果应落到 Done 而不是 Preview）
    pub archive_writing: bool,
    /// 异步任务的出口，UI 每帧取一次
    pub pending: Option<Arc<Mutex<Option<ImportResult>>>>,
}

impl Default for ImportUi {
    fn default() -> Self {
        Self {
            source: ImportSource::File,
            phase: ImportPhase::Idle,
            curl: String::new(),
            text: String::new(),
            path: String::new(),
            candidates: Vec::new(),
            status: String::new(),
            picked: None,
            archive_path: String::new(),
            archive_password: String::new(),
            archive: None,
            archive_writing: false,
            pending: None,
        }
    }
}

impl ImportUi {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

// ——— 导出数据：UI 状态与异步结果 ———————————————————————————————

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExportScope {
    All,
    Filter,
    Selected,
}

impl ExportScope {
    pub fn label(self) -> &'static str {
        match self {
            ExportScope::All => "全部",
            ExportScope::Filter => "当前筛选",
            ExportScope::Selected => "选中单条",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExportProgress {
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
}

#[derive(Clone, Debug)]
pub struct ExportSummary {
    pub path: String,
    pub posts: usize,
    pub media: usize,
    pub bytes: u64,
    pub encrypted: bool,
    pub json_mode: bool,
}

pub type ExportResult = Result<ExportSummary, String>;

pub enum ExportPhase {
    Idle,
    Running,
    Done(ExportSummary),
    Error(String),
}

pub struct ExportUi {
    pub scope: ExportScope,
    pub encrypt: bool,
    pub password: String,
    pub confirm: String,
    pub acknowledge: bool,
    pub phase: ExportPhase,
    /// 保存对话框选完后知道是 JSON 还是 xarc
    pub pending_json: bool,
    /// Android SAF 返回的目标 URI / 桌面保存路径（桌面端不用）
    #[allow(dead_code)]
    pub picked: Option<String>,
    pub pending: Option<Arc<Mutex<Option<ExportResult>>>>,
    pub progress: Arc<Mutex<ExportProgress>>,
    pub cancel: Arc<AtomicBool>,
}

impl Default for ExportUi {
    fn default() -> Self {
        Self {
            scope: ExportScope::All,
            encrypt: false,
            password: String::new(),
            confirm: String::new(),
            acknowledge: false,
            phase: ExportPhase::Idle,
            pending_json: false,
            picked: None,
            pending: None,
            progress: Arc::new(Mutex::new(ExportProgress::default())),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl ExportUi {
    pub fn busy(&self) -> bool {
        matches!(self.phase, ExportPhase::Running) || self.pending.is_some()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// 正文压成单行短摘要：t.co 链接与多余空白都去掉，按字符数截断（不切坏 UTF-8）。
fn head(text: &str, max_chars: usize) -> String {
    let joined = text
        .split_whitespace()
        .filter(|w| !w.starts_with("https://t.co/"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = joined.chars();
    let s: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        s + "…"
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// 造一行。只填影响推荐的那几个字段：正文、互动细节都与打分无关。
    fn row(id: &str, sn: &str, iso: &str, media: usize, fav: u64) -> Row {
        Row {
            id: id.into(),
            sn: sn.into(),
            name: sn.into(),
            text: String::new(),
            full: String::new(),
            date: iso[..10].to_string(),
            iso: iso.into(),
            media,
            // 推荐只从已存档里挑，所以夹具默认就是下全的；
            // 要造「未下载」的行，调用方把 dl / md 改回去
            dl: media,
            bytes: 0,
            md: media > 0,
            fav,
            rt: 0,
            reply: 0,
            views: 0,
            kind: "photo".into(),
            res: Some((1200, 800)),
            media_res: vec![(1200, 800); media],
            media_kinds: vec!["photo".to_string(); media],
            gone: false,
        }
    }

    fn now() -> f64 {
        chrono::DateTime::parse_from_rfc3339("2026-12-01T00:00:00Z")
            .unwrap()
            .timestamp() as f64
    }

    /// 带 8 条已存档帖子的推荐页状态：作者各不相同、热度递减，候选顺序就是行序。
    fn rec_state() -> UiState {
        let rows = (0..8)
            .map(|i| {
                row(
                    &format!("p{i}"),
                    &format!("author{i}"),
                    "2026-11-30T00:00:00Z",
                    1,
                    100 - i as u64,
                )
            })
            .collect();
        let mut st = UiState {
            rows,
            authors: Vec::new(),
            author_sort: AuthorSort::Alpha,
            counts: [0; 4],
            stats: Stats::default(),
            rec: Rec::default(),
            root: String::new(),
            q: String::new(),
            filter: Filter::All,
            page: Page::Recs,
            detail_from: Page::Recs,
            selected: None,
            notice: None,
            toast: None,
        };
        // 与正常加载一致：recount 置 dirty，首次 refresh 才会算出候选
        st.recount();
        st
    }

    #[test]
    fn recs_stays_on_screen_under_wide_detail() {
        let mut st = rec_state();
        assert!(st.recs_in_view(true), "推荐页本身要显示推荐");
        assert!(st.recs_in_view(false));

        st.page = Page::Detail(0);
        st.detail_from = Page::Recs;
        assert!(st.recs_in_view(true), "宽屏从推荐点开详情时，左侧仍是推荐页");
        assert!(!st.recs_in_view(false), "窄屏详情是整页，不算推荐页");

        st.detail_from = Page::Library;
        assert!(!st.recs_in_view(true), "从列表点开的详情，左侧仍是列表");
    }

    #[test]
    fn opening_a_rec_post_keeps_the_batch_on_return() {
        let mut st = rec_state();
        st.refresh_recs();
        let before = st.rec.picks.clone();
        assert!(before.len() > 3);
        let clicked = before[0];

        // 推荐页点开 → 退回来：refresh_recs 不能把这一屏重排
        st.observe_from_recs(clicked);
        st.refresh_recs();
        assert_eq!(st.rec.picks, before, "从详情返回推荐页时，候选不该刷新");
    }

    #[test]
    fn shuffle_applies_seen_from_recs() {
        let mut st = rec_state();
        st.refresh_recs();
        let before = st.rec.picks.clone();
        let clicked = before[0];

        st.observe_from_recs(clicked);
        st.shuffle_recs();
        assert!(!st.rec.picks.contains(&clicked), "换一批时已看过的帖子该被排除");
        // 重算后剩 7 条（p1..p7），再左旋 3：p4 打头
        assert_eq!(st.rec.picks[0], 4);
        assert_eq!(st.rec.picks.len(), 7);
    }

    #[test]
    fn shuffle_without_new_signals_only_rotates() {
        let mut st = rec_state();
        st.refresh_recs();
        let before = st.rec.picks.clone();
        st.shuffle_recs();
        let mut expect = before.clone();
        expect.rotate_left(3);
        assert_eq!(st.rec.picks, expect, "没有新信号时「换一批」只轮转，不重排");
    }

    #[test]
    fn viewing_from_library_still_refreshes_the_next_batch() {
        let mut st = rec_state();
        st.refresh_recs();
        let viewed = st.rec.picks[0];
        st.observe(viewed);
        st.refresh_recs();
        assert!(!st.rec.picks.contains(&viewed), "列表里看过的帖子，再进推荐页该被排除");
    }

    #[test]
    fn seen_posts_do_not_come_back() {
        let rows = vec![
            row("a", "alice", "2026-11-30T00:00:00Z", 1, 10),
            row("b", "bob", "2026-11-30T00:00:00Z", 1, 10),
        ];
        let mut seen = HashSet::new();
        seen.insert("a".to_string());
        let picks = pick_recs(&rows, &seen, &BTreeMap::new(), now());
        assert_eq!(picks, vec![1], "看过的那条不该再出现");
    }

    #[test]
    fn text_only_posts_are_skipped() {
        let rows = vec![
            row("a", "alice", "2026-11-30T00:00:00Z", 0, 999),
            row("b", "bob", "2026-11-30T00:00:00Z", 1, 0),
        ];
        let picks = pick_recs(&rows, &HashSet::new(), &BTreeMap::new(), now());
        assert_eq!(picks, vec![1], "纯文字帖没有封面，不进推荐");
    }

    #[test]
    fn undownloaded_posts_are_not_recommended() {
        // 没下到本地的帖子本地没有画面，推过来只是一屏灰块——推荐只从已存档里挑
        let mut pending = row("a", "alice", "2026-11-30T00:00:00Z", 1, 9000);
        pending.dl = 0;
        pending.md = false;
        let rows = vec![pending, row("b", "bob", "2026-11-01T00:00:00Z", 1, 0)];
        let picks = pick_recs(&rows, &HashSet::new(), &BTreeMap::new(), now());
        assert_eq!(picks, vec![1], "未下载的不进推荐");
    }

    #[test]
    fn half_downloaded_posts_are_not_recommended_either() {
        // 组图只下了一部分也算「未下载」：详情里仍有缺口
        let mut half = row("a", "alice", "2026-11-30T00:00:00Z", 3, 9000);
        half.dl = 2;
        let rows = vec![half, row("b", "bob", "2026-11-01T00:00:00Z", 1, 0)];
        let picks = pick_recs(&rows, &HashSet::new(), &BTreeMap::new(), now());
        assert_eq!(picks, vec![1], "没下全的不进推荐");
    }

    #[test]
    fn gone_posts_are_never_recommended() {
        let mut dead = row("a", "alice", "2026-11-30T00:00:00Z", 1, 9000);
        dead.gone = true;
        let rows = vec![dead, row("b", "bob", "2026-11-01T00:00:00Z", 1, 0)];
        let picks = pick_recs(&rows, &HashSet::new(), &BTreeMap::new(), now());
        assert_eq!(picks, vec![1], "失效的帖子再热也不进推荐");
    }

    #[test]
    fn gone_posts_are_skipped_by_the_fallback_too() {
        // 全是失效帖时候选为空，会走兜底——兜底同样不能把它们捞回来
        // （兜底本来就会无视「看过」，只按热度捞带图帖子，所以这里只验失效这一条）
        let mut a = row("a", "alice", "2026-11-30T00:00:00Z", 1, 9000);
        let mut b = row("b", "bob", "2026-11-01T00:00:00Z", 1, 0);
        a.gone = true;
        b.gone = true;
        let picks = pick_recs(&[a, b], &HashSet::new(), &BTreeMap::new(), now());
        assert!(picks.is_empty(), "兜底也不该出现失效帖：{picks:?}");
    }

    #[test]
    fn affinity_outranks_heat() {
        // bob 的新帖热度低一个数量级，但用户点开过他三条：
        // 属于「持续关注」，应该盖过一条爆款。只看一条时只算轻微加权，
        // 不该让一次误点就改掉整屏推荐。
        let rows = vec![
            row("a", "alice", "2026-11-29T00:00:00Z", 1, 5000),
            row("b", "bob", "2026-11-20T00:00:00Z", 1, 3),
        ];
        let mut aff = BTreeMap::new();
        aff.insert("bob".to_string(), 3.0);
        let picks = pick_recs(&rows, &HashSet::new(), &aff, now());
        assert_eq!(picks[0], 1, "反复看过的作者要盖过热度的差距");
    }

    #[test]
    fn one_author_cannot_fill_the_page() {
        // 一个人 20 条、另外 5 人各 1 条：前六个位置必须五个作者都上来
        let mut rows = Vec::new();
        for i in 0..20 {
            rows.push(row(&format!("x{i}"), "loud", "2026-11-30T00:00:00Z", 3, 900));
        }
        for sn in ["a", "b", "c", "d", "e"] {
            rows.push(row(&format!("{sn}0"), sn, "2026-11-01T00:00:00Z", 1, 0));
        }
        let picks = pick_recs(&rows, &HashSet::new(), &BTreeMap::new(), now());
        let front: HashSet<&str> = picks[..6].iter().map(|&i| rows[i].sn.as_str()).collect();
        assert_eq!(front.len(), 6, "前六个位置应当来自六个不同作者");
    }

    #[test]
    fn gone_posts_are_a_separate_bucket() {
        let mut r = row("a", "x", "2026-11-30T00:00:00Z", 2, 0);
        r.dl = 0;
        r.md = false;
        assert!(r.downloadable(), "正常的未下载帖是可以下的");
        r.gone = true;
        assert!(!r.downloadable(), "失效的帖子不该再进队列");
        assert_eq!(r.badge(), ("已失效", BadgeKind::Err));
        assert!(!r.archived(), "失效不等于已存档");
    }

    #[test]
    fn score_prefers_newer_and_hotter() {
        let fresh_cold = rec_score(&row("a", "x", "2026-11-25T00:00:00Z", 1, 0), 0.0, now());
        let old_hot = rec_score(&row("b", "x", "2021-01-01T00:00:00Z", 1, 9000), 0.0, now());
        let fresh_hot = rec_score(&row("c", "x", "2026-11-25T00:00:00Z", 1, 9000), 0.0, now());
        assert!(fresh_hot > fresh_cold);
        assert!(fresh_hot > old_hot, "又新又热应当排最前");
    }
}
