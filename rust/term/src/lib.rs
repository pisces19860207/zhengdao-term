// 独立开发声明：本 crate 为证道项目原创的 Rust 实现，但行为与数据结构移植自
// Termux terminal-emulator（Apache-2.0，上游 v0.119.0-beta.3，仓库 PROVENANCE.md §3）。
// 移植过程中按本项目已有补丁对齐（DECSLRM+BS 光标钳制、行换行标志清理、DCS/OSC 超限整条丢弃、
// OSC 8 超链接、OSC 52 长度上限、行复用清链接等）。
//! zd_term —— 证道终端 Rust 终端仿真核心（P2）。
//!
//! 目标：接管 `com.termux.terminal` 的仿真内核（`TerminalEmulator` / `TerminalBuffer` /
//! `TerminalRow` / `TextStyle` / `TerminalColors` / `WcWidth`），Kotlin/Java 侧只保留
//! 渲染、IME、选区与 PTY 会话 IO。
//!
//! 结构：
//! - [`style`]：64 位样式编码（与 Java TextStyle 位布局逐位一致）
//! - [`colors`]：256 色调色板 + 前景/背景/光标/选区 + OSC 4/10/11/12/104 解析
//! - [`wcwidth`]：Unicode 15 显示宽度（区间表由 WcWidth.java 转写）
//! - [`row`]：单行文本（宽字符/组合字符/换行标志/OSC 8 链接区间）
//! - [`buffer`]：环形行缓冲（回滚历史、滚动区、块拷贝、resize 重排、文本提取）
//! - [`termcap`]：DCS `+q` 查询用的 termcap/terminfo 名字 → 按键序列映射
//! - [`emulator`]：VT 状态机（CSI/OSC/DCS/ESC/UTF-8 解码/鼠标/粘贴/标题）

pub mod buffer;
pub mod colors;
pub mod emulator;
pub mod row;
pub mod style;
pub mod termcap;
pub mod wcwidth;

/// JNI 导出层（仅 Android 目标编译）。
#[cfg(target_os = "android")]
mod jni_api;

#[cfg(test)]
mod tests;
