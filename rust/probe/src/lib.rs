// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! zd_probe —— 证道终端内核能力探测（P0）。
//!
//! 目的：在真机（尤其 App 进程内）确认自研 proot 依赖的几项内核能力：
//! - `prctl(PR_SET_NO_NEW_PRIVS)`：装 seccomp 过滤器的前置条件；
//! - `seccomp(SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_NEW_LISTENER)`：
//!   user-notify 快路径（监听的 fd 可被 ioctl 读写）；
//! - `SECCOMP_IOCTL_NOTIF_RECV` / `SEND`：通知往返（端到端验证）；
//! - `SECCOMP_IOCTL_NOTIF_ADDFD`：把 supervisor 的 fd 注入被拦截进程（5.9+）；
//! - `PTRACE_SEIZE` + `PTRACE_GET_SYSCALL_INFO`：纯 ptrace 慢路径（5.3+ 系统调用信息）。
//!
//! 设计：所有探测都在 **fork 出来的子进程** 里做（不污染调用方进程的 NNP/seccomp 状态），
//! 子进程里只调 libc（不碰 Rust 堆/锁，多线程 JVM 里 fork 也安全）。

/// 探测结果（平台无关的数据形状，便于 JNI/selftest 统一输出）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProbeResult {
    pub no_new_privs: bool,
    pub seccomp_filter: bool,
    pub seccomp_notif: bool,
    pub seccomp_addfd: bool,
    pub ptrace_seize: bool,
    pub ptrace_syscall_info: bool,
    pub kernel: String,
}

impl ProbeResult {
    /// 单行可读输出（logcat / selftest / RunLog 通用）：
    /// `ZD_PROBE nnp=1 seccomp_filter=1 seccomp_notif=1 seccomp_addfd=1 ptrace_seize=1 ptrace_sysinfo=1 kernel=6.6.xx`
    pub fn line(&self) -> String {
        fn b(v: bool) -> u8 {
            if v {
                1
            } else {
                0
            }
        }
        format!(
            "ZD_PROBE nnp={} seccomp_filter={} seccomp_notif={} seccomp_addfd={} ptrace_seize={} ptrace_sysinfo={} kernel={}",
            b(self.no_new_privs),
            b(self.seccomp_filter),
            b(self.seccomp_notif),
            b(self.seccomp_addfd),
            b(self.ptrace_seize),
            b(self.ptrace_syscall_info),
            self.kernel
        )
    }
}

/// 平台相关探测实现（Linux / Android）。
#[cfg(unix)]
pub mod linux;

/// JNI 导出层（仅 Android 目标编译）。
#[cfg(target_os = "android")]
mod jni_api;

#[cfg(test)]
mod tests {
    use super::ProbeResult;

    #[test]
    fn line_format_is_stable() {
        let r = ProbeResult {
            no_new_privs: true,
            seccomp_filter: true,
            seccomp_notif: true,
            seccomp_addfd: false,
            ptrace_seize: true,
            ptrace_syscall_info: false,
            kernel: "6.6.0-test".to_string(),
        };
        assert_eq!(
            r.line(),
            "ZD_PROBE nnp=1 seccomp_filter=1 seccomp_notif=1 seccomp_addfd=0 ptrace_seize=1 ptrace_sysinfo=0 kernel=6.6.0-test"
        );
    }

    #[test]
    fn line_format_defaults_are_zero() {
        let line = ProbeResult::default().line();
        assert!(line.contains("nnp=0"));
        assert!(line.contains("seccomp_notif=0"));
        assert!(line.ends_with("kernel="));
    }
}
