// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! Linux/Android 真机能力探测实现。
//!
//! ⚠️ fork 后的子进程里只允许：栈上固定大小数组 + libc 调用 + `_exit`。
//! 不分配（Vec/String/format!）、不拿锁、不碰 std 的 IO——调用方可能是多线程 JVM；
//! 连 errno 也直接用 libc 的线程局部槽，不走 `std::io::Error`。

use crate::ProbeResult;
use std::ffi::CStr;

/// 每项能力的结果位（子进程用退出码把位图带回父进程，<= 8 位）。
const BIT_NO_NEW_PRIVS: u32 = 1 << 0;
const BIT_SECCOMP_FILTER: u32 = 1 << 1;
const BIT_SECCOMP_NOTIF: u32 = 1 << 2;
const BIT_SECCOMP_ADDFD: u32 = 1 << 3;
const BIT_PTRACE_SEIZE: u32 = 1 << 4;
const BIT_PTRACE_SYSINFO: u32 = 1 << 5;
/// 探测本身跑完了的标记：fork 失败/子进程被信号杀/中途异常退出时没有这一位，
/// 用来区分「探测没跑成」与「探测跑了但全不支持」（旧实现两者退出码都是 0）。
const BIT_PROBE_OK: u32 = 1 << 6;

const PR_SET_NO_NEW_PRIVS: libc::c_int = 38;
const SECCOMP_SET_MODE_FILTER: libc::c_ulong = 1;
const SECCOMP_FILTER_FLAG_NEW_LISTENER: libc::c_ulong = 8;
const SECCOMP_RET_ALLOW: u32 = 0x7fff_0000;
const SECCOMP_RET_USER_NOTIF: u32 = 0x7fc0_0000;

// ioctl 号（Linux UAPI _IOC 编码，固定值，结构体尺寸见下方 #[repr(C)] 定义）
// 注：Android(bionic) 的 ioctl request 是 c_int，桌面 Linux 是 c_ulong ⇒ 调用处 `as _`。
const SECCOMP_IOCTL_NOTIF_RECV: u32 = 0xc050_2100;
const SECCOMP_IOCTL_NOTIF_SEND: u32 = 0xc018_2101;
const SECCOMP_IOCTL_NOTIF_ADDFD: u32 = 0x4018_2103;

const PTRACE_SEIZE: libc::c_int = 0x4206;
const PTRACE_INTERRUPT: libc::c_int = 0x4207;
const PTRACE_SYSCALL: libc::c_int = 24;
const PTRACE_GET_SYSCALL_INFO: libc::c_int = 0x420e;
/// SEIZE 选项：让 syscall-stop 的报告信号变成 `SIGTRAP | 0x80`，与普通 SIGTRAP 停点区分开。
const PTRACE_O_TRACESYSGOOD: usize = 1;

// BPF 指令码
const BPF_LD_W_ABS: u16 = 0x20;
const BPF_JMP_JEQ_K: u16 = 0x15;
const BPF_RET_K: u16 = 0x06;

/// `struct seccomp_data` 里的字段偏移（Linux UAPI）：
/// nr: int @0, arch: __u32 @4, instruction_pointer @8, args[6] @16。
const SECCOMP_DATA_ARCH_OFF: u32 = 4;
const SECCOMP_DATA_NR_OFF: u32 = 0;

// seccomp BPF 头部的 arch 校验：只拦本架构的系统调用（标准 seccomp 写法）。
#[cfg(target_arch = "aarch64")]
const AUDIT_ARCH_CURRENT: u32 = 0xc000_00b7; // EM_AARCH64 | 64BIT | LITTLE_ENDIAN
#[cfg(target_arch = "x86_64")]
const AUDIT_ARCH_CURRENT: u32 = 0xc000_003e; // EM_X86_64 | 64BIT | LITTLE_ENDIAN
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
const AUDIT_ARCH_CURRENT: u32 = 0; // 未知架构：过滤器不命中任何 syscall（安全侧）

/// 与 `struct sock_filter` 二进制布局一致；单独定义是为了让过滤器构造逻辑在非 Unix 也能单测。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BpfInsn {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SeccompNotif {
    id: u64,
    pid: u32,
    flags: u32,
    nr: i32,
    arch: u32,
    instruction_pointer: u64,
    args: [u64; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SeccompNotifResp {
    id: u64,
    val: i64,
    error: i32,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SeccompNotifAddfd {
    id: u64,
    flags: u32,
    srcfd: u32,
    newfd: u32,
    newfd_flags: u32,
}

fn insn(code: u16, jt: u8, jf: u8, k: u32) -> BpfInsn {
    BpfInsn { code, jt, jf, k }
}

/// 构造 seccomp 过滤器：
/// 1) 先校验 `seccomp_data.arch == arch`，不是本架构直接 ALLOW（不拦截其它 ABI 的 syscall）；
/// 2) 再比对 `nr == nr`，命中返回 USER_NOTIF，否则 ALLOW。
fn seccomp_filter_insns(arch: u32, nr: u32) -> [BpfInsn; 7] {
    [
        insn(BPF_LD_W_ABS, 0, 0, SECCOMP_DATA_ARCH_OFF),
        insn(BPF_JMP_JEQ_K, 1, 0, arch), // 相等 → 跳到 nr 检查（索引 3）
        insn(BPF_RET_K, 0, 0, SECCOMP_RET_ALLOW), // 架构不符 → 放行
        insn(BPF_LD_W_ABS, 0, 0, SECCOMP_DATA_NR_OFF),
        insn(BPF_JMP_JEQ_K, 0, 1, nr), // 相等 → 下一条 USER_NOTIF；否则跳过它到 ALLOW
        insn(BPF_RET_K, 0, 0, SECCOMP_RET_USER_NOTIF),
        insn(BPF_RET_K, 0, 0, SECCOMP_RET_ALLOW),
    ]
}

/// 把子进程带回的位图解码成 6 个能力位；缺少 `BIT_PROBE_OK` 时一律按「探测未成功」返回全 false。
fn capabilities_from_bits(bits: u32) -> [bool; 6] {
    if bits & BIT_PROBE_OK == 0 {
        return [false; 6];
    }
    [
        bits & BIT_NO_NEW_PRIVS != 0,
        bits & BIT_SECCOMP_FILTER != 0,
        bits & BIT_SECCOMP_NOTIF != 0,
        bits & BIT_SECCOMP_ADDFD != 0,
        bits & BIT_PTRACE_SEIZE != 0,
        bits & BIT_PTRACE_SYSINFO != 0,
    ]
}

/// 对外入口：探测全部能力（每项都在独立子进程里跑，绝不污染调用方）。
pub fn probe_all() -> ProbeResult {
    let kernel = kernel_release();
    let bits = run_child(probe_process);
    let caps = capabilities_from_bits(bits);
    ProbeResult {
        no_new_privs: caps[0],
        seccomp_filter: caps[1],
        seccomp_notif: caps[2],
        seccomp_addfd: caps[3],
        ptrace_seize: caps[4],
        ptrace_syscall_info: caps[5],
        kernel,
    }
}

fn kernel_release() -> String {
    unsafe {
        let mut uts: libc::utsname = std::mem::zeroed();
        if libc::uname(&mut uts) != 0 {
            return String::new();
        }
        CStr::from_ptr(uts.release.as_ptr())
            .to_string_lossy()
            .into_owned()
    }
}

/// 在 fork 出来的子进程里执行 `f`，用退出码把结果位图带回；fork 失败/被信号杀/异常退出都算 0。
fn run_child(f: fn() -> u32) -> u32 {
    unsafe {
        let pid = libc::fork();
        if pid == 0 {
            // 子进程
            let bits = f();
            libc::_exit((bits & 0xff) as libc::c_int);
        }
        if pid < 0 {
            return 0;
        }
        let mut status: libc::c_int = 0;
        loop {
            let w = libc::waitpid(pid, &mut status, 0);
            if w < 0 && child_errno() == libc::EINTR {
                continue;
            }
            break;
        }
        if libc::WIFEXITED(status) {
            libc::WEXITSTATUS(status) as u32
        } else {
            0
        }
    }
}

/// 直接读 libc 的线程局部 errno 槽，不构造 `std::io::Error`（fork 后子进程不碰 std）。
#[cfg(target_os = "android")]
unsafe fn child_errno() -> libc::c_int {
    *libc::__errno()
}

#[cfg(not(target_os = "android"))]
unsafe fn child_errno() -> libc::c_int {
    *libc::__errno_location()
}

/// 子进程里的总探测：先 NNP → seccomp 族；ptrace 需要再起一个被追踪的子进程。
fn probe_process() -> u32 {
    // 先打上「探测跑到了这里」标记：只有正常走完本函数才会带着它退出
    let mut bits = BIT_PROBE_OK;

    // 1) no_new_privs
    unsafe {
        if libc::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0 {
            bits |= BIT_NO_NEW_PRIVS;
        }
    }

    // 2) seccomp 族（装完过滤器后本进程已受影响，但本函数只再 fork 一个孙进程做通知测试）
    bits |= probe_seccomp();

    // 3) ptrace 族：当前进程当 tracer，再 fork 一个被追踪的孙进程
    bits |= probe_ptrace();
    bits
}

/// seccomp user-notify 端到端探测：
/// 装过滤器拦截 `getppid` → fork 孙进程调 `getppid` → 本进程 `NOTIF_RECV` 收到通知 →
/// 优先试 `NOTIF_ADDFD` 注入 /dev/null 的 fd（失败则 `NOTIF_SEND` 回 4242）→
/// 校验孙进程拿到的返回值确实是受控值。
fn probe_seccomp() -> u32 {
    unsafe {
        if libc::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
            return 0;
        }
        let target = libc::SYS_getppid as u32;
        let insns = seccomp_filter_insns(AUDIT_ARCH_CURRENT, target);
        let mut filter = [libc::sock_filter {
            code: 0,
            jt: 0,
            jf: 0,
            k: 0,
        }; 7];
        for (dst, src) in filter.iter_mut().zip(insns.iter()) {
            dst.code = src.code;
            dst.jt = src.jt;
            dst.jf = src.jf;
            dst.k = src.k;
        }
        let prog = libc::sock_fprog {
            len: filter.len() as u16,
            filter: filter.as_mut_ptr(),
        };
        let listener = libc::syscall(
            libc::SYS_seccomp,
            SECCOMP_SET_MODE_FILTER,
            SECCOMP_FILTER_FLAG_NEW_LISTENER,
            &prog as *const libc::sock_fprog,
        );
        if listener < 0 {
            return 0;
        }
        let listener = listener as libc::c_int;
        let mut bits = BIT_SECCOMP_FILTER;

        let mut pipe_fds = [-1i32; 2];
        if libc::pipe(pipe_fds.as_mut_ptr()) != 0 {
            libc::close(listener);
            return bits;
        }

        let grandchild = libc::fork();
        if grandchild == 0 {
            // 孙进程：调 getppid 触发通知，把返回值写回管道
            libc::close(pipe_fds[0]);
            let ret = libc::syscall(libc::SYS_getppid) as i64 as i32;
            let bytes = ret.to_ne_bytes();
            let _ = libc::write(pipe_fds[1], bytes.as_ptr() as *const libc::c_void, bytes.len());
            libc::_exit(0);
        }
        if grandchild < 0 {
            libc::close(pipe_fds[0]);
            libc::close(pipe_fds[1]);
            libc::close(listener);
            return bits;
        }
        libc::close(pipe_fds[1]);

        let mut req = SeccompNotif {
            id: 0,
            pid: 0,
            flags: 0,
            nr: 0,
            arch: 0,
            instruction_pointer: 0,
            args: [0; 6],
        };
        let recv_rc = libc::ioctl(listener, SECCOMP_IOCTL_NOTIF_RECV as _, &mut req as *mut SeccompNotif);
        let mut injected_fd_ok = false;
        let mut responded = false;
        if recv_rc == 0 {
            let null_fd = libc::open(
                b"/dev/null\0".as_ptr() as *const libc::c_char,
                libc::O_RDONLY | libc::O_CLOEXEC,
            );
            let mut new_fd: i64 = -1;
            if null_fd >= 0 {
                let mut addfd = SeccompNotifAddfd {
                    id: req.id,
                    // flags=0：只注入 fd，**不**自动回通知；下面还要 SEND 响应
                    flags: 0,
                    srcfd: null_fd as u32,
                    newfd: 0,
                    newfd_flags: libc::O_CLOEXEC as u32,
                };
                let rc = libc::ioctl(
                    listener,
                    SECCOMP_IOCTL_NOTIF_ADDFD as _,
                    &mut addfd as *mut SeccompNotifAddfd,
                );
                if rc >= 0 {
                    injected_fd_ok = true;
                    new_fd = rc as i64;
                }
                libc::close(null_fd);
            }
            // 无论 ADDFD 成不成，都要回 SEND 响应把孙进程的系统调用放行：
            // 成功 ⇒ 返回注入的 fd 号；失败 ⇒ 返回哨兵值 4242。
            let mut resp = SeccompNotifResp {
                id: req.id,
                val: if injected_fd_ok { new_fd } else { 4242 },
                error: 0,
                flags: 0,
            };
            let send_rc = libc::ioctl(
                listener,
                SECCOMP_IOCTL_NOTIF_SEND as _,
                &mut resp as *mut SeccompNotifResp,
            );
            responded = send_rc == 0;
        }
        // 关闭 listener；没能正常放行就杀掉孙进程，避免被通知卡住造成孤儿进程/死等
        libc::close(listener);
        if recv_rc != 0 || !responded {
            libc::kill(grandchild, libc::SIGKILL);
        }

        let mut buf = [0u8; 4];
        let mut got = 0usize;
        while got < buf.len() {
            let n = libc::read(
                pipe_fds[0],
                buf.as_mut_ptr().add(got) as *mut libc::c_void,
                buf.len() - got,
            );
            if n <= 0 {
                break;
            }
            got += n as usize;
        }
        libc::close(pipe_fds[0]);
        let mut status: libc::c_int = 0;
        loop {
            let w = libc::waitpid(grandchild, &mut status, 0);
            if w < 0 && child_errno() == libc::EINTR {
                continue;
            }
            break;
        }

        if recv_rc == 0 && got == buf.len() {
            let ret = i32::from_ne_bytes(buf);
            if injected_fd_ok {
                if ret >= 0 {
                    bits |= BIT_SECCOMP_NOTIF | BIT_SECCOMP_ADDFD;
                }
            } else if ret == 4242 {
                bits |= BIT_SECCOMP_NOTIF;
            }
        }
        bits
    }
}

/// 等子进程停住（跳过 EINTR）；停在 WIFSTOPPED 返回 true，退出/被杀返回 false。
unsafe fn wait_stopped(child: libc::pid_t) -> bool {
    let mut status: libc::c_int = 0;
    loop {
        let w = libc::waitpid(child, &mut status, 0);
        if w < 0 {
            if child_errno() == libc::EINTR {
                continue;
            }
            return false;
        }
        if libc::WIFSTOPPED(status) {
            return true;
        }
        if libc::WIFEXITED(status) || libc::WIFSIGNALED(status) {
            return false;
        }
    }
}

/// ptrace 族探测：fork 循环调 `getpid` 的孙进程 → `PTRACE_SEIZE`（带 TRACESYSGOOD）→
/// `PTRACE_INTERRUPT` 等它停住 → `PTRACE_SYSCALL` 让它跑到下一站 syscall-stop →
/// 此时才调 `PTRACE_GET_SYSCALL_INFO`。
///
/// 旧实现的两个坑：(1) SEIZE 后直接 `PTRACE_SYSCALL` 会 ESRCH（SEIZE 不使 tracee 停下），
/// (2) 在 `PTRACE_INTERRUPT` 的 stop 上调 `PTRACE_GET_SYSCALL_INFO` 只能得到 op=NONE。
fn probe_ptrace() -> u32 {
    unsafe {
        let child = libc::fork();
        if child == 0 {
            // 孙进程：不断调无害 syscall，保证父进程 PTRACE_SYSCALL 能立刻等到 syscall-stop
            loop {
                let _ = libc::syscall(libc::SYS_getpid);
            }
        }
        if child < 0 {
            return 0;
        }
        let mut bits = 0u32;
        let null: *mut libc::c_void = std::ptr::null_mut();
        let rc = libc::ptrace(
            PTRACE_SEIZE as _,
            child,
            null,
            PTRACE_O_TRACESYSGOOD as *mut libc::c_void,
        );
        if rc == 0 {
            bits |= BIT_PTRACE_SEIZE;
            if libc::ptrace(PTRACE_INTERRUPT as _, child, null, null) == 0
                && wait_stopped(child)
                && libc::ptrace(PTRACE_SYSCALL as _, child, null, null) == 0
                && wait_stopped(child)
            {
                // struct ptrace_syscall_info 在 64 位下 88 字节（UAPI 定义）；
                // 首字节是 op（0=NONE, 1=ENTRY, 2=EXIT, 3=SECCOMP），必须非 0 才算真拿到信息。
                let mut info = [0u8; 88];
                let r = libc::ptrace(
                    PTRACE_GET_SYSCALL_INFO as _,
                    child,
                    info.len() as *mut libc::c_void,
                    info.as_mut_ptr() as *mut libc::c_void,
                );
                if r > 0 && info[0] != 0 {
                    bits |= BIT_PTRACE_SYSINFO;
                }
                let _ = libc::ptrace(libc::PTRACE_CONT as _, child, null, null);
            }
        }
        libc::kill(child, libc::SIGKILL);
        let mut status: libc::c_int = 0;
        loop {
            let w = libc::waitpid(child, &mut status, 0);
            if w < 0 && child_errno() == libc::EINTR {
                continue;
            }
            break;
        }
        bits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_checks_arch_before_nr() {
        let f = seccomp_filter_insns(AUDIT_ARCH_CURRENT, libc::SYS_getppid as u32);
        // 第一条：读 seccomp_data.arch（偏移 4），不是先读 nr
        assert_eq!(f[0].k, SECCOMP_DATA_ARCH_OFF);
        assert_eq!(f[0].code, BPF_LD_W_ABS);
        // 第二条：与期望 arch 比较，相等时跳过 1 条（到索引 3 的 LD nr）
        assert_eq!(f[1].code, BPF_JMP_JEQ_K);
        assert_eq!(f[1].k, AUDIT_ARCH_CURRENT);
        assert_eq!(f[1].jt, 1);
        assert_eq!(f[1].jf, 0);
        // 第三条：架构不符 → ALLOW（不拦截）
        assert_eq!(f[2].code, BPF_RET_K);
        assert_eq!(f[2].k, SECCOMP_RET_ALLOW);
        // 第四条：读 nr（偏移 0）；第五条比较 nr，命中落到下一条 USER_NOTIF，否则跳 1 条到 ALLOW
        assert_eq!(f[3].k, SECCOMP_DATA_NR_OFF);
        assert_eq!(f[4].k, libc::SYS_getppid as u32);
        assert_eq!(f[4].jt, 0);
        assert_eq!(f[4].jf, 1);
        assert_eq!(f[5].k, SECCOMP_RET_USER_NOTIF);
        assert_eq!(f[6].k, SECCOMP_RET_ALLOW);
        assert_eq!(f.len(), 7);
    }

    #[test]
    fn bits_fit_exit_code_and_probe_ok_is_distinct() {
        let all = BIT_NO_NEW_PRIVS
            | BIT_SECCOMP_FILTER
            | BIT_SECCOMP_NOTIF
            | BIT_SECCOMP_ADDFD
            | BIT_PTRACE_SEIZE
            | BIT_PTRACE_SYSINFO
            | BIT_PROBE_OK;
        assert_eq!(all & !0xff, 0, "位图必须塞进 8 位退出码");
        assert_eq!(BIT_PROBE_OK, 1 << 6);
        assert_eq!(all & (!BIT_PROBE_OK & 0xff), 0x3f);
    }

    #[test]
    fn bits_without_probe_ok_decode_as_all_false() {
        // 「探测没跑成」与「全不支持」必须同值为全 false，且没有 OK 位时任何位都不认
        assert_eq!(capabilities_from_bits(0), [false; 6]);
        assert_eq!(
            capabilities_from_bits(BIT_NO_NEW_PRIVS | BIT_SECCOMP_FILTER | BIT_PTRACE_SYSINFO),
            [false; 6]
        );
    }

    #[test]
    fn decode_capabilities_with_probe_ok() {
        let bits = BIT_PROBE_OK | BIT_PTRACE_SEIZE | BIT_PTRACE_SYSINFO | BIT_SECCOMP_FILTER;
        assert_eq!(
            capabilities_from_bits(bits),
            [false, true, false, false, true, true]
        );
        let all = BIT_PROBE_OK | 0x3f;
        assert_eq!(capabilities_from_bits(all), [true; 6]);
    }
}