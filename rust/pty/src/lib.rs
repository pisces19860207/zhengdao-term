// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 本实现按 Android NDK 官方 JNI 文档与 POSIX/Linux 标准接口（openpty/fork/exec/waitpid）
// 独立编写，不依赖任何第三方 PTY 实现。
//
// zd_pty —— 证道终端自研 PTY 核心：
// - 纯 rlib，经统一桥 `rust/zdjni`（`Java_com_example_zhengdao_zdjni_ZdJni_*`）导出到 `libzd_jni.so`；
// - 纯逻辑（winsize 编码 / wait 状态解码）与平台层分离，PC 上可 `cargo test`。

/// winsize 编码与 waitpid 状态解码（纯函数，全平台可测）。
pub mod winsize;

/// 伪终端创建 / 控制（POSIX / Android 实现）。
#[cfg(unix)]
pub mod pty;
