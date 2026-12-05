//! 界面状态：把库里 1105 条帖子压成一份轻量快照，供每帧直接读，不去碰锁和磁盘。

use std::collections::BTreeMap;

/// 当前页面。窄屏时详情是整页；宽屏时详情是右侧面板，但状态是同一个。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Library,
    Detail(usize),
    Authors,
    Settings,
    /// 设置下的「关于」子页：原来的目录 / 统计 / 渲染信息都收在这里。
    About,
}

impl Page {
    /// 底部胶囊导航用的页面标签；详情页算在「列表」里，关于页算在「设置」里。
    pub fn tab_label(self) -> &'static str {
        match self {
            Page::Library | Page::Detail(_) => "列表",
            Page::Authors => "作者",
            Page::Settings | Page::About => "设置",
        }
    }

    /// 这一页的返回键该退到哪；`None` 表示已经在根页面，再退就退出应用。
    pub fn back_target(self) -> Option<Page> {
        match self {
            Page::Library => None,
            // 关于是设置的子页，退一步回设置而不是直接回列表
            Page::About => Some(Page::Settings),
            _ => Some(Page::Library),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Pending,
    Archived,
    TextOnly,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "全部",
            Filter::Pending => "未下载",
            Filter::Archived => "已存档",
            Filter::TextOnly => "纯文字",
        }
    }
}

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
}

impl Row {
    pub fn archived(&self) -> bool {
        self.media > 0 && self.dl >= self.media && self.md
    }

    /// 卡片右上角的徽章：已存档 / 未下载 / 纯文字
    pub fn badge(&self) -> (&'static str, BadgeKind) {
        if self.media == 0 {
            ("纯文字", BadgeKind::Neutral)
        } else if self.archived() {
            ("已存档", BadgeKind::Ok)
        } else if self.dl > 0 {
            ("部分", BadgeKind::Warn)
        } else {
            ("未下载", BadgeKind::Neutral)
        }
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeKind {
    Ok,
    Warn,
    Neutral,
}

#[allow(dead_code)]
pub struct Author {
    pub sn: String,
    pub name: String,
    pub count: usize,
}

/// 媒体占用：帖子里已下载媒体的字节合计，设置页展示用。
pub fn media_bytes(rows: &[Row]) -> u64 {
    rows.iter().map(|r| r.bytes).sum()
}

pub struct UiState {
    pub rows: Vec<Row>,
    pub authors: Vec<Author>,
    pub counts: [usize; 4],
    pub root: String,
    pub q: String,
    pub filter: Filter,
    pub page: Page,
    pub selected: Option<usize>,
    pub notice: Option<String>,
}

impl UiState {
    pub async fn load(core: &xarch::App) -> Self {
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
                    }
                })
                .collect::<Vec<_>>();
            (s.root.display().to_string(), rows)
        };

        let mut rows = rows;
        // 与 Web 版一致：新的在前
        rows.sort_by(|a, b| b.iso.cmp(&a.iso));

        let mut by_author: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
        for r in &rows {
            let e = by_author.entry(r.sn.as_str()).or_insert((r.name.as_str(), 0));
            e.1 += 1;
        }
        let mut authors: Vec<Author> = by_author
            .into_iter()
            .map(|(sn, (name, count))| Author {
                sn: sn.to_string(),
                name: name.to_string(),
                count,
            })
            .collect();
        authors.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.sn.cmp(&b.sn)));

        let mut st = Self {
            counts: [0; 4],
            rows,
            authors,
            root,
            q: String::new(),
            filter: Filter::All,
            page: Page::Library,
            selected: None,
            notice: None,
        };
        st.recount();
        st
    }

    pub fn recount(&mut self) {
        let mut c = [0usize; 4];
        for r in &self.rows {
            c[0] += 1;
            if r.media == 0 {
                c[3] += 1;
            } else if r.archived() {
                c[2] += 1;
            } else {
                c[1] += 1;
            }
        }
        self.counts = c;
    }

    pub fn count_of(&self, f: Filter) -> usize {
        match f {
            Filter::All => self.counts[0],
            Filter::Pending => self.counts[1],
            Filter::Archived => self.counts[2],
            Filter::TextOnly => self.counts[3],
        }
    }

    /// 当前筛选 + 搜索命中的行下标（保持排序）。
    pub fn visible(&self) -> Vec<usize> {
        let q = self.q.trim().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| match self.filter {
                Filter::All => true,
                Filter::Pending => r.media > 0 && !r.archived(),
                Filter::Archived => r.archived(),
                Filter::TextOnly => r.media == 0,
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
