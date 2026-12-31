// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! 证道终端第一方 · zd_sv guest 引擎 Rust 底座（目标：**替换** C 版
//! `tools/zd-sv/zd_sv.c` 的生产实现，不是直译后继续以 C 为保底）。
//!
//! 迁移期定位（见 docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md §6）：
//! - C `zd_sv.c` 与 `zd_vseat_seat.h` 保留为 oracle / 冻结契约参照，仅用于差分；
//!   其代码头与共享布局**不等于最终生产接口**；
//! - 本 crate 按 §2 模块映射逐族搬迁，每族须过对应 smoke/probe 真机硬门 + 差分语料；
//! - 全部族迁移并重建后，C 版才降为纯 oracle、最终从 APK/构建路径移除；
//!   在此之前不得宣称"虚径已 Rust 化"或"已可替换 C 版 zd_sv"。
//!
//! 代码头边界说明（逐条对应 `tools/zd-sv/zd_sv.c:1-19`，迁移中不得丢失）：
//! - aarch64 Android 原型（进程内 SECCOMP_RET_TRAP + SIGSYS 系统调用虚拟化）；
//!   生产注入/启动链是否沿用 LD_PRELOAD 由设计论证决定（见设计文档 §7），不默认沿用；
//! - 绝对/相对路径按 guest cwd/rootfs 解析并做根目录钳制；dirfd 相对与 AF_UNIX
//!   相对路径先映射 guest 路径再钳制在 rootfs/bind 内，dirfd 越界 -EXDEV；
//!   fchdir 走 trap 校验并同步 guest cwd；
//! - trap 清单见 seccomp 安装处；legacy clone 按 CLONE_VFORK 条件 trap；
//!   truncate/xattr 路径族/AF_UNIX sendto/sendmsg/sendmmsg 走翻译；
//!   recvfrom/recvmsg/accept/accept4 peer 地址回写为 guest 路径；
//!   open_tree/io_uring_setup/io_uring_enter/pidfd_getfd 返回 -ENOSYS 防绕过；
//! - clone3 回退 ENOSYS 让 libc 用 legacy clone；vfork 风格 clone/vfork 在 trap 内
//!   转为私有 mm 的 fork 并用共享页同步 exec 结果（兼容 posix_spawn/subprocess）；
//! - 进程内 execve/execveat 支持 ET_DYN/ET_EXEC + PT_INTERP，脚本 shebang 由调用方
//!   按 ENOEXEC 回退；exec 前终止其他线程、清理旧 guest 映像/动态库映射并在
//!   trampoline 回收旧栈；
//! - Android App 域叠加 seccomp 的外来 trap 最终兜底返回 -ENOSYS
//!   （set_robust_list 校验 len 后返回 0/no-op），不再重发未知 syscall；
//! - fail-closed：初始化/安装 filter 失败退出 127 或 SECCOMP_RET_KILL_PROCESS，
//!   不降级为 ALLOW。

#![cfg_attr(not(feature = "std"), no_std)]

pub mod abi;
pub mod m5abi;
pub mod exec;
pub mod exec_abi;
pub mod policy;
pub mod util;
pub mod userptr;

pub mod resolve;
pub mod sys;
pub mod vseat;
pub mod vseat_abi;

// M5 剩余模块（dispatch/signal/filter/init/identity/unixsock/fastpath/stats/state/
// tramp）：host 测试（std）与纯 Rust 构建（pure）编译；混合构建（仅 ffi）不编译，
// 以免 LTO 把新增 zd_c_* 引用带进 C+Rust 混合 staticlib。
#[cfg(any(feature = "std", feature = "pure"))]
pub mod state;
#[cfg(any(feature = "std", feature = "pure"))]
pub mod stats;
#[cfg(any(feature = "std", feature = "pure"))]
pub mod identity;
#[cfg(any(feature = "std", feature = "pure"))]
pub mod unixsock;
#[cfg(any(feature = "std", feature = "pure"))]
pub mod fastpath;
#[cfg(any(feature = "std", feature = "pure"))]
pub mod dispatch;
#[cfg(any(feature = "std", feature = "pure"))]
pub mod signal;
#[cfg(any(feature = "std", feature = "pure"))]
pub mod filter;
#[cfg(any(feature = "std", feature = "pure"))]
pub mod init;
#[cfg(all(feature = "pure", target_os = "android"))]
pub mod tramp;
#[cfg(all(feature = "pure", target_os = "android"))]
pub mod pure;

pub use policy::{
    open_flags_need_write, policy_check_resolved_raw, policy_comp_eq, policy_guest_path_protected,
    proc_self_subpath_allowed, proc_suffix_allowed_with, sys_suffix_allowed, PolicyCheck,
};
#[cfg(feature = "std")]
pub use policy::{policy_check_resolved, proc_suffix_allowed};
pub use util::{
    proc_lex_trim_dots, zlex_norm, zscat, zscmp, zscpy, zslen, zsncmp, Gate6Call, ZD_MAX_BINDS,
    ZD_MAX_PATH,
};
#[cfg(feature = "std")]
pub use util::{
    claim_internal_fd_raw, close_range_skip_internal, getdents64_filter, BindEntry, BindTable,
    CloseRangePlan,
};

/// no_std（引擎内嵌 staticlib）下的 panic 兜底：fail-closed 直接退出 127，
/// 不允许展开/回落到未定义行为。
#[cfg(not(feature = "std"))]
#[panic_handler]
fn zd_rs_panic(_info: &core::panic::PanicInfo) -> ! {
    sys::abort()
}
