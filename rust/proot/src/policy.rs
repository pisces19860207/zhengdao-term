//! 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! tracer 的架构无关策略（在宿主 Linux 单测与 aarch64 集成测试中共同覆盖）：
//! - 未纳入翻译的新 syscall 的 fail-closed 错误码；
//! - link2symlink 回退触发的内核 errno 集合；
//! - SIGSYS（seccomp RET_TRAP）模拟返回值；
//! - 调试 trace 开关的编译期/运行期组合。
//!
//! 架构相关部分（aarch64 syscall 号 / ptrace 寄存器 / 路径翻译）仍在 `tracer.rs`，
//! 由 aarch64 CI 行为夹具覆盖。

/// aarch64 `clone3(2)` 系统调用号（asm-generic 435）。
pub const NR_CLONE3: i64 = 435;

/// Linux `ENOSYS`（asm-generic 38）。策略层用字面量保持本模块可跨宿主编译。
pub const ENOSYS: i32 = 38;

/// 未覆盖的新 syscall 策略：明确 fail-closed（返回 ENOSYS，由调用方走兼容路径或失败），
/// 绝不静默透传给宿主内核绕过翻译。新增条目必须同步 docs/PROOT-SYSCALL-MATRIX.md。
pub fn unsupported_syscall_errno(nr: i64) -> Option<i32> {
    match nr {
        // clone3 的 flags 放在结构体里，当前状态交接依赖 clone(2) 的 x0，让 libc/pthread 回退。
        NR_CLONE3 => Some(ENOSYS),
        _ => None,
    }
}

/// `linkat` 失败后是否应回退为普通文件独立复制（`--link2symlink`）。
/// EPERM/EACCES 覆盖 Android SELinux 拒绝，EXDEV 覆盖跨挂载点，EROFS/ENOSYS/EOPNOTSUPP
/// 覆盖只读挂载、内核未实现与文件系统不支持硬链接。
pub fn link_fallback_errno_supported(e: i64) -> bool {
    matches!(e, 1 | 13 | 18 | 30 | 38 | 95)
}

/// seccomp TRAP（SIGSYS）模拟返回值：glibc 启动阶段的 `set_robust_list` 视为成功，
/// 其余被过滤器拦截的系统调用返回 `-ENOSYS`（如 rseq 见到 ENOSYS 会自动关闭）。
pub fn sigsys_emulated_ret(syscall_nr: i64, set_robust_list_nr: i64) -> i64 {
    if syscall_nr == set_robust_list_nr {
        0
    } else {
        -(ENOSYS as i64)
    }
}

/// trace 仅在 debug 构建且显式设置 `ZD_PROOT_DEBUG` 时开启；发布构建恒为 false（零开销）。
pub fn debug_enabled_from(debug_build: bool, env_set: bool) -> bool {
    debug_build && env_set
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone3_fails_closed_with_enosys_and_known_syscalls_pass_through_policy() {
        assert_eq!(unsupported_syscall_errno(NR_CLONE3), Some(ENOSYS));
        // 已处理的路径类 syscall 不在 fail-closed 名单内，由 tracer 正常翻译。
        assert_eq!(unsupported_syscall_errno(437), None); // openat2
        assert_eq!(unsupported_syscall_errno(56), None); // openat
        assert_eq!(unsupported_syscall_errno(220), None); // clone
    }

    #[test]
    fn link_fallback_covers_selinux_and_cross_mount_errors_only() {
        for e in [1, 13, 18, 30, 38, 95] {
            assert!(link_fallback_errno_supported(e), "errno {e} should fallback");
        }
        for e in [0, 2, 17, 22, 28, 36] {
            assert!(!link_fallback_errno_supported(e), "errno {e} must not fallback");
        }
    }

    #[test]
    fn sigsys_emulation_matches_robust_list_success_and_enosys_fallback() {
        const NR_SET_ROBUST_LIST: i64 = 99;
        assert_eq!(sigsys_emulated_ret(NR_SET_ROBUST_LIST, NR_SET_ROBUST_LIST), 0);
        assert_eq!(sigsys_emulated_ret(226, NR_SET_ROBUST_LIST), -38); // rseq
        assert_eq!(sigsys_emulated_ret(172, NR_SET_ROBUST_LIST), -38); // getppid
    }

    #[test]
    fn debug_trace_requires_debug_build_and_explicit_env() {
        assert!(!debug_enabled_from(false, false));
        assert!(!debug_enabled_from(false, true));
        assert!(!debug_enabled_from(true, false));
        assert!(debug_enabled_from(true, true));
    }
}