//! 窗口骨架：顶栏 / 侧栏 / 导航 / 内容区。
//!
//! 只放「框架」——具体页面由 `views` 画，`body` 负责把页面的返回值翻译成跳转与任务。

mod body;
mod nav;
mod side;
mod toast;
mod top;
