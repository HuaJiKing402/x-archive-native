//! 各页面的绘制。
//!
//! 页面之间只共享 `widgets` 里的几个小构件，业务状态一律从 `state` 传入，
//! 所以每个文件都是「给定状态 → 画一屏」，回调用枚举（`ImportAction` /
//! `ExportAction` / `DlAction`）交回 `app` 去执行副作用。

mod authors;
mod detail;
mod downloads;
mod export_page;
mod import_page;
mod list;
mod recs;
mod settings;
mod stats_page;
mod widgets;
// 按钮 / 胶囊 / 版心这些构件也让窗口骨架（`chrome`）能用，否则顶栏的返回键又得自己画一遍
pub(crate) use widgets::*;

pub use authors::authors_page;
pub use detail::detail_content;
pub use downloads::{downloads_page, DlAction};
pub use export_page::{export_page, ExportAction};
pub use import_page::{import_page, ImportAction};
pub use list::{gone_banner, masonry};
pub use recs::{recs_page, RecHit};
pub use settings::{about_page, settings_page};
pub use stats_page::stats_page;
