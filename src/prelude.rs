//! 模块内共用的导入。
//!
//! 拆分模块后每处都写一长串 `use` 太啰嗦，统一 `use crate::prelude::*;`；
//! 用 glob 也不会在某个模块里冒出「未使用的 import」警告。

pub(crate) use crate::core::*;
pub(crate) use crate::state::*;
pub(crate) use crate::theme::*;
pub(crate) use crate::args::{arg_value, has_flag, root_arg, short_path};
pub(crate) use crate::thumbs::Thumbs;
pub(crate) use crate::{back, state, theme, thumbs, views};
pub(crate) use eframe::egui;
pub(crate) use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, UiBuilder, Vec2,
};
pub(crate) use std::sync::{Arc, Mutex};
#[cfg(target_os = "android")]
pub(crate) use crate::export_bridge;
