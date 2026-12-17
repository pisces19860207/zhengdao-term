// 独立开发声明：本 crate 为证道项目按公开规格独立编写的第一方实现，
// 不含 Termux terminal-emulator / terminal-view 或其他第三方终端源码的拷贝。
// 规格依据：ECMA-48、DEC VT100/VT220 用户手册、xterm 控制序列文档（ctlseqs）、
// terminfo(5)（xterm-256color）与 Unicode 字符数据库（UCD）。
//! zd_vt —— 证道终端仿真核心（Rust）。
//!
//! 模块划分：
//! - [`parser`]：输入字节流分帧（增量 UTF-8 解码 + ESC/CSI/OSC/DCS 状态机）；
//! - [`style`]：64 位单元格样式编码（与渲染层共用的位布局契约）；
//! - [`colors`]：调色板与 XParseColor 颜色解析；
//! - [`wcwidth`]：Unicode 显示宽度（区间表由 UCD 生成）；
//! - [`row`]：单行单元格模型（宽字符 / 组合字符 / 折行标志 / OSC 8 链接区间）；
//! - [`buffer`]：屏幕缓冲（回滚历史、滚动区、行插入删除、resize 重排）；
//! - [`termcap`]：DCS `+q`（XTGETTCAP）应答；
//! - [`emulator`]：VT 状态机语义与对外接口（[`emulator::Emulator`]）。

pub mod buffer;
pub mod colors;
pub mod emulator;
pub(crate) mod parser;
pub mod row;
pub mod style;
pub mod termcap;
pub mod wcwidth;

#[cfg(test)]
mod tests;