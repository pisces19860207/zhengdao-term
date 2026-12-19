// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 证道自研会话宿主（替代 tmux 的地基）。
//!
//! - [`model`]：纯 pane 模型（主 pane + 至多一个副 pane、焦点、上下几何）——全平台可测；
//! - [`buffer`]：有上限的字节输出缓冲——全平台可测；
//! - [`host`]：POSIX/Android 下的真实 PTY 宿主（spawn / 读写 / resize / 回收 / restart）。

pub mod buffer;
pub mod model;

#[cfg(unix)]
pub mod host;

pub use buffer::OutputQueue;
pub use model::{PaneGeometry, PaneId, PaneSlot, SessionModel, MAIN_PANE_ID, MAX_PANES};