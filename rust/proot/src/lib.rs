// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 仅参考 Linux 内核 UAPI 与公开的 ptrace/seccomp 文档；不包含、不移植任何上游 proot 源码。
//! zd_proot —— 证道自研 Clean-room Rust proot 引擎（P3）。
//!
//! 结构：
//! - [`path`]：guest 路径 ↔ 宿主路径（rootfs + bind 最长前缀匹配 + guest 侧符号链接解析）
//! - [`elf`]：ELF64（aarch64）头/程序头/PT_INTERP 解析（tracer 与用户态 loader 共用）
//! - `loader`：用户态 ELF 加载器（把 guest 可执行文件 + 动态链接器映射进自身进程并跳转）
//! - `tracer`：ptrace 系统调用跟踪器（路径翻译、`-0` 伪 root、execve 重写、link2symlink）

pub mod elf;
pub mod path;
pub mod policy;
pub mod scratch;

#[cfg(all(unix, target_arch = "aarch64"))]
pub mod loader;

#[cfg(all(unix, target_arch = "aarch64"))]
pub mod tracer;

pub const VERSION: &str = "0.1.0";
