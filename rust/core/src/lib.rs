// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! 证道 Rust Core（v2.0 R1，架构文档 §2.3「演化，不并存」）。
//!
//! 把核心模块收编为单一 `zhengdao_core` 纯逻辑 rlib（JNI 出口统一在 `rust/zdjni` → `libzd_jni.so`）：
//! 一次 `System.loadLibrary("zhengdao_core")`、共享 sha2/zstd 依赖、多模块注册，
//! 取代此前 `libsha256poc.so` + `libextract.so` 两个 .so 并存的形态。
//!
//! 分层（R2 已固化的纪律，收编后不变）：
//! - 纯逻辑层：[`sha256`]（原 sha256poc）、[`extract`]（原 extract）、[`dirsize`]（R3 新增）
//!   ——不碰 JNI，PC 上 `cargo test` 即可验证；
//! - JNI 薄层已迁至 `rust/zdjni`（`core_api.rs`）；错误统一为 `ZdError` JSON，
//!   **绝不 panic 跨 FFI**。
//!
//! Kotlin 对应物：`com.example.zhengdao.rust.CoreNative`（旧 `Sha256Native` /
//! `ExtractNative` 两个对象已随本次收编删除，回退纪律不变：native 不可用时
//! 一律走平台实现，调用方无感知）。

pub mod acpfs;
#[cfg(target_os = "android")]
pub mod android_jni;
pub mod acpsession;
pub mod aptrepo;
pub mod acpterm;
pub mod dirsize;
pub mod docx;
pub mod ed25519;
pub mod extract;
pub mod gitaccel;
pub mod guest_identity;
pub mod hexcodec;
pub mod zdhttp;
pub mod install;
pub mod json;
pub mod kb;
pub mod ops;
pub mod progress_hook;
pub mod vseat_exec;
pub mod prootrules;
pub mod providerstore;
pub mod pure;
pub mod rootfscache;
pub mod rootfs_overlay;
pub mod rules;
pub mod runtime_archive;
pub mod runtime_delta;
pub mod runtime_install;
pub mod runtime_policy;
pub mod runtime_launch;
pub mod runtime_rootfs;
pub mod sha256;
pub mod agentstore;
pub mod guestexec;
pub mod agents;
pub mod software;
pub mod storageaudit;
pub mod tmpmanager;
pub mod workbench;
pub mod textdoc;
pub mod docbridge;
pub mod docpeer;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

