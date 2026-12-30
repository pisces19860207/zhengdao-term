// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 证道统一 JNI 桥（`zd_jni` → `libzd_jni.so`）。Kotlin 侧只有一个 `ZdJni` 对象
//! 负责 `System.loadLibrary("zd_jni")` 与全部 `external` 声明；原 `CoreNative` /
//! `ZdTermNative` / `ZdPtyJni` / `ZdCapabilities` / `WcWidth` 只保留薄转发。
//!
//! 分层：
//! - [`error`]：统一 `ZdError` / `ErrorCode` 与 JSON 错误封壳；
//! - [`handles`]：统一资源句柄表（终端仿真器等原生对象）；
//! - [`dispatch`]：统一核心模块调度（`nativeOp` 单入口 → core ops）；
//! - `jni_support` / `callback`（仅 Android）：JNI 参数转换、panic 拦截、
//!   异常清理、线程附着与进度回调（目标 `ZdJni.onProgress`）。

pub mod dispatch;
pub mod error;
pub mod event_pump;
pub mod handles;
#[cfg(target_os = "android")]
mod jni_compat;
#[cfg(target_os = "android")]
pub mod http_api;

/// 当前 Rust 源码树（zdjni/core/term/pty/probe 源码与 Cargo 锁文件）的 SHA-256 指纹。
/// 由 `build.rs` 注入；二进制内的 `SOURCE_MARKER` 供 CI 校验入库 `.so` 是否与源码一致。
pub const SOURCE_DIGEST: &str = env!("ZD_JNI_SOURCE_DIGEST");
pub(crate) const SOURCE_MARKER: &str = concat!("zd-jni-source:", env!("ZD_JNI_SOURCE_DIGEST"));

mod budgets;
mod vseat_backend;
#[cfg(target_os = "android")]
mod callback;
#[cfg(target_os = "android")]
mod core_api;
#[cfg(target_os = "android")]
mod jni_support;
#[cfg(target_os = "android")]
mod probe_api;
#[cfg(all(target_os = "android", feature = "legacy-pty"))]
mod prootexec_api;
#[cfg(all(target_os = "android", feature = "legacy-pty"))]
mod pty_api;
#[cfg(target_os = "android")]
mod scene_api;
#[cfg(target_os = "android")]
mod session_api;
#[cfg(target_os = "android")]
mod term_api;