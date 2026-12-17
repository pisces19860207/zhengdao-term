// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 本实现按 Android NDK 官方 JNI 文档与 POSIX/Linux 标准接口（openpty/fork/exec/waitpid）
// 自行编写；行为口径与现有 com.termux.terminal.JNI 的 4 个 native 方法逐条对齐
// （见 terminal-core/src/main/cpp/termux/termux.c，Apache-2.0，本 crate 是其 Rust 替代）。
//
// zd_pty —— 证道终端自研 PTY JNI：
// - 对外符号仍是 `Java_com_termux_terminal_JNI_*`（drop-in：Kotlin 侧零改动，先替换 so）；
// - 库名 `libzd_pty.so`（System.loadLibrary("zd_pty")）；
// - 纯逻辑（winsize 编码 / wait 状态解码）与平台层分离，PC 上可 `cargo test`。

/// winsize 编码与 waitpid 状态解码（纯函数，全平台可测）。
pub mod winsize;

/// 伪终端创建 / 控制（POSIX / Android 实现）。
#[cfg(unix)]
pub mod pty;

/// JNI 导出（仅 Android 目标编译）。
#[cfg(target_os = "android")]
mod jni_api;
