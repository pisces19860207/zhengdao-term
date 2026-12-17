// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! Linux/Android 真机能力探测实现。
//!
//! ⚠️ fork 后的子进程里只允许：栈上固定大小数组 + libc 调用 + `_exit`。
//! 不分配（Vec/String/format!）、不拿锁、不碰 std 的 IO——调用方可能是多线程 JVM。

use crate::ProbeResult;
use std::ffi::CStr;

/// 每项能力的结果位（子进程用退出码把位图带回父进程，<= 8 位）。
const BIT_NO_NEW_PRIVS: u32 = 1 << 0;
const BIT_SECCOMP_FILTER: u32 = 1 << 1;
const BIT_SECCOMP_NOTIF: u32 = 1 << 2;
const BIT_SECCOMP_ADDFD: u32 = 1 << 3;
const BIT_PTRACE_SEIZE: u32 = 1 << 4;
const BIT_PTRACE_SYSINFO: u32 = 1 << 5;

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
const PTRACE_GET_SYSCALL_INFO: libc::c_int = 0x420e;

// BPF 指令码
const BPF_LD_W_ABS: u16 = 0x20;
const BPF_JMP_JEQ_K: u16 = 0x15;
const BPF_RET_K: u16 = 0x06;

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

/// 对外入口：探测全部能力（每项都在独立子进程里跑，绝不污染调用方）。
pub fn probe_all() -> ProbeResult {
    let kernel = kernel_release();
    let bits = run_child(probe_process);
    ProbeResult {
        no_new_privs: bits & BIT_NO_NEW_PRIVS != 0,
        seccomp_filter: bits & BIT_SECCOMP_FILTER != 0,
        seccomp_notif: bits & BIT_SECCOMP_NOTIF != 0,
        seccomp_addfd: bits & BIT_SECCOMP_ADDFD != 0,
        ptrace_seize: bits & BIT_PTRACE_SEIZE != 0,
        ptrace_syscall_info: bits & BIT_PTRACE_SYSINFO != 0,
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

/// 在 fork 出来的子进程里执行 `f`，用退出码把结果位图带回；任何异常/被信号杀都算 0。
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
            if w < 0 && errno() == libc::EINTR {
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

fn errno() -> libc::c_int {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// 子进程里的总探测：先 NNP → seccomp 族；ptrace 需要再起一个被追踪的子进程。
fn probe_process() -> u32 {
    let mut bits = 0u32;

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
        let filter = [
            libc::sock_filter {
                code: BPF_LD_W_ABS,
                jt: 0,
                jf: 0,
                k: 0,
            },
            libc::sock_filter {
                code: BPF_JMP_JEQ_K,
                jt: 0,
                jf: 1,
                k: target,
            },
            libc::sock_filter {
                code: BPF_RET_K,
                jt: 0,
                jf: 0,
                k: SECCOMP_RET_USER_NOTIF,
            },
            libc::sock_filter {
                code: BPF_RET_K,
                jt: 0,
                jf: 0,
                k: SECCOMP_RET_ALLOW,
            },
        ];
        let prog = libc::sock_fprog {
            len: filter.len() as u16,
            filter: filter.as_ptr() as *mut libc::sock_filter,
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
            if w < 0 && errno() == libc::EINTR {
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

/// ptrace 族探测：fork 空闲孙进程 → `PTRACE_SEIZE` → `PTRACE_INTERRUPT` + wait →
/// `PTRACE_GET_SYSCALL_INFO`。
fn probe_ptrace() -> u32 {
    unsafe {
        let child = libc::fork();
        if child == 0 {
            // 孙进程：pause 等被 seize；被追踪后由父进程 kill
            loop {
                libc::pause();
            }
        }
        if child < 0 {
            return 0;
        }
        let mut bits = 0u32;
        let null: *mut libc::c_void = std::ptr::null_mut();
        let rc = libc::ptrace(PTRACE_SEIZE as _, child, null, null);
        if rc == 0 {
            bits |= BIT_PTRACE_SEIZE;
            if libc::ptrace(PTRACE_INTERRUPT as _, child, null, null) == 0 {
                let mut status: libc::c_int = 0;
                let mut stopped = false;
                loop {
                    let w = libc::waitpid(child, &mut status, 0);
                    if w < 0 {
                        if errno() == libc::EINTR {
                            continue;
                        }
                        break;
                    }
                    if libc::WIFSTOPPED(status) {
                        stopped = true;
                        break;
                    }
                    if libc::WIFEXITED(status) || libc::WIFSIGNALED(status) {
                        break;
                    }
                }
                if stopped {
                    // struct ptrace_syscall_info 在 64 位下 88 字节（UAPI 定义）
                    let mut info = [0u8; 88];
                    let r = libc::ptrace(
                        PTRACE_GET_SYSCALL_INFO as _,
                        child,
                        info.len() as *mut libc::c_void,
                        info.as_mut_ptr() as *mut libc::c_void,
                    );
                    if r >= 0 {
                        bits |= BIT_PTRACE_SYSINFO;
                    }
                    let _ = libc::ptrace(libc::PTRACE_CONT as _, child, null, null);
                }
            }
        }
        libc::kill(child, libc::SIGKILL);
        let mut status: libc::c_int = 0;
        loop {
            let w = libc::waitpid(child, &mut status, 0);
            if w < 0 && errno() == libc::EINTR {
                continue;
            }
            break;
        }
        bits
    }
}
