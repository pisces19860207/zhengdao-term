// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 仅参考 Linux 内核 UAPI 与公开的 seccomp/ptrace 文档；不包含、不移植任何上游 proot 源码。
//! seccomp-BPF 过滤与 `openat` 用户通知 supervisor（仅 aarch64 Unix/Android）。
//!
//! 设计：
//! - 过滤器由 loader 在跳到 guest 前安装；只对需要路径翻译/模拟的 syscall 返回
//!   `SECCOMP_RET_TRACE`，其余全部 `SECCOMP_RET_ALLOW`，由内核原生执行。
//! - 最热的 `openat` 走 `SECCOMP_RET_USER_NOTIF`：tracer 起 2 个 supervisor 线程
//!   并发读路径、翻译、在宿主执行 openat，再用 `SECCOMP_IOCTL_NOTIF_ADDFD` 注入 fd。
//!   若内核/Android 不允许 listener，自动降级为 `openat` 也走 TRACE 的过滤器。
//! - 若 seccomp 完全不可用（或 `ZD_PROOT_NO_SECCOMP` 显式关闭），loader 不装过滤器，
//!   tracer 保持原有全 ptrace 模式，行为不变。
//! - listener 通过 fork 前建立的 socketpair 用 SCM_RIGHTS 交给 tracer；环境变量
//!   `ZD_PROOT_NOTIFY_FD` 只给 loader 用，不会透传进 guest。

use super::{
    AT_FDCWD, EIO, EXDEV, NR_BIND, NR_CAPSET, NR_CHDIR, NR_CHROOT, NR_CLONE, NR_CONNECT,
    NR_EXECVE, NR_EXECVEAT, NR_FACCESSAT, NR_FACCESSAT2, NR_FCHDIR, NR_FCHMODAT, NR_FCHMODAT2,
    NR_FCHOWN, NR_FCHOWNAT, NR_FSTAT, NR_GETCWD, NR_GETEGID, NR_GETEUID, NR_GETGID, NR_GETGROUPS,
    NR_GETRESUID, NR_GETRESGID, NR_GETSOCKOPT, NR_GETUID, NR_GETXATTR, NR_INOTIFY_ADD_WATCH,
    NR_LGETXATTR, NR_LINKAT,
    NR_LISTXATTR, NR_LLISTXATTR, NR_LREMOVEXATTR, NR_LSETXATTR, NR_MKDIRAT, NR_MKNODAT,
    NR_NEWFSTATAT, NR_OPENAT, NR_OPENAT2, NR_PRCTL, NR_READLINKAT, NR_REMOVEXATTR, NR_RENAMEAT,
    NR_RENAMEAT2, NR_SETDOMAINNAME, NR_SETGID, NR_SETGROUPS, NR_SETHOSTNAME, NR_SETREGID,
    NR_SETRESGID, NR_SETRESUID, NR_SETREUID, NR_SETUID, NR_SETXATTR, NR_STATFS, NR_STATX,
    NR_SYMLINKAT, NR_TRUNCATE, NR_UNAME, NR_UNLINKAT, NR_UTIMENSAT, Rootfs, ENOENT, ZD_LOADER_MAGIC,
};
use crate::policy::NR_CLONE3;
use std::collections::HashSet;
use std::os::raw::{c_int, c_long, c_uint};
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

// ── seccomp / BPF UAPI 常量（linux/seccomp.h, linux/filter.h） ──

const SECCOMP_SET_MODE_FILTER: c_uint = 1;
const SECCOMP_FILTER_FLAG_NEW_LISTENER: c_uint = 1 << 3;
const SECCOMP_MODE_FILTER: c_uint = 2;
const PR_SET_NO_NEW_PRIVS: c_int = 38;
const PR_SET_SECCOMP: c_int = 22;
const SYS_SECCOMP: c_long = 277;
const SYS_PROCESS_VM_READV: c_long = 270;
const SYS_IOCTL: c_long = 29;

const SECCOMP_RET_KILL_THREAD: u32 = 0x0000_0000;
const SECCOMP_RET_USER_NOTIF: u32 = 0x7fc0_0000;
const SECCOMP_RET_TRACE: u32 = 0x7ff0_0000;
const SECCOMP_RET_ALLOW: u32 = 0x7fff_0000;

const AUDIT_ARCH_AARCH64: u32 = 0xc000_00b7;

const BPF_LD: u16 = 0x00;
const BPF_W: u16 = 0x00;
const BPF_ABS: u16 = 0x20;
const BPF_JMP: u16 = 0x05;
const BPF_JEQ: u16 = 0x10;
const BPF_JGE: u16 = 0x30;
const BPF_JSET: u16 = 0x40;
const BPF_JA: u16 = 0x00;
const BPF_K: u16 = 0x00;
/// Linux `O_PATH`（aarch64 与通用架构一致）：此类 fd 不能经 `SECCOMP_IOCTL_NOTIF_ADDFD`
/// 注入（内核 `fget` 拒绝 `FMODE_PATH` 并回 `EBADF`），必须改走 `SECCOMP_RET_TRACE`。
const O_PATH_FLAG: u32 = 0o10000000;
const BPF_RET: u16 = 0x06;

const SOL_SOCKET_LEVEL: u32 = super::SOL_SOCKET_LEVEL as u32;
const SO_PEERCRED_OPT: u32 = super::SO_PEERCRED_OPT as u32;

#[repr(C)]
#[derive(Clone, Copy)]
struct SockFilter {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

#[repr(C)]
struct SockFprog {
    len: u16,
    filter: *const SockFilter,
}

fn stmt(code: u16, k: u32) -> SockFilter {
    SockFilter { code, jt: 0, jf: 0, k }
}

fn jump(code: u16, k: u32, jt: u8, jf: u8) -> SockFilter {
    SockFilter { code, jt, jf, k }
}

fn ld_abs(off: u32) -> SockFilter {
    stmt(BPF_LD | BPF_W | BPF_ABS, off)
}

fn jeq(k: u32, jt: u8, jf: u8) -> SockFilter {
    jump(BPF_JMP | BPF_JEQ | BPF_K, k, jt, jf)
}

fn jset(k: u32, jt: u8, jf: u8) -> SockFilter {
    jump(BPF_JMP | BPF_JSET | BPF_K, k, jt, jf)
}

fn jge(k: u32, jt: u8, jf: u8) -> SockFilter {
    jump(BPF_JMP | BPF_JGE | BPF_K, k, jt, jf)
}

fn ja(offset: u32) -> SockFilter {
    SockFilter {
        code: BPF_JMP | BPF_JA,
        jt: 0,
        jf: 0,
        k: offset,
    }
}

/// openat 过滤规则：普通 openat 走 USER_NOTIF；`O_PATH` 走 TRACE 交给 ptrace 翻译，
/// 否则 ADDFD 注入 O_PATH fd 时内核返回 EBADF（Python/Hermes 的 `_chmod_pinned_inode` 会踩到）。
fn push_openat_filter(prog: &mut Vec<SockFilter>, user_notif_openat: bool) {
    if !user_notif_openat {
        push_eq_ret(prog, NR_OPENAT, SECCOMP_RET_TRACE);
        return;
    }
    prog.push(jeq(NR_OPENAT as u32, 0, 4));
    prog.push(ld_abs(32)); // args[2]（flags）低 32 位
    prog.push(jset(O_PATH_FLAG, 0, 1)); // 有 O_PATH → TRACE，否则 USER_NOTIF
    prog.push(ret(SECCOMP_RET_TRACE));
    prog.push(ret(SECCOMP_RET_USER_NOTIF));
}

fn ret(k: u32) -> SockFilter {
    stmt(BPF_RET | BPF_K, k)
}

fn push_eq_ret(prog: &mut Vec<SockFilter>, nr: i64, action: u32) {
    prog.push(jeq(nr as u32, 0, 1));
    prog.push(ret(action));
}

/// loader magic prctl：只在 option == ZD_LOADER_MAGIC 时陷入 tracer，普通 prctl 原生放行。
fn push_prctl_magic(prog: &mut Vec<SockFilter>) {
    prog.push(jeq(NR_PRCTL as u32, 0, 4));
    prog.push(ld_abs(16)); // args[0] 低 32 位
    prog.push(jeq(ZD_LOADER_MAGIC as u32, 0, 1));
    prog.push(ret(SECCOMP_RET_TRACE));
    prog.push(ret(SECCOMP_RET_ALLOW));
}

/// 伪 root 的 getsockopt(SO_PEERCRED) 改写；其他 getsockopt 原生放行。
fn push_getsockopt_peercred(prog: &mut Vec<SockFilter>) {
    prog.push(jeq(NR_GETSOCKOPT as u32, 0, 6));
    prog.push(ld_abs(24)); // args[1]（level）低 32 位
    prog.push(jeq(SOL_SOCKET_LEVEL, 0, 3));
    prog.push(ld_abs(32)); // args[2]（optname）低 32 位
    prog.push(jeq(SO_PEERCRED_OPT, 0, 1));
    prog.push(ret(SECCOMP_RET_TRACE));
    prog.push(ret(SECCOMP_RET_ALLOW));
}

/// 始终翻译/模拟的路径类、进程与套接字 syscall。
const TRACE_SYSCALLS: &[i64] = &[
    NR_SETXATTR,
    NR_LSETXATTR,
    NR_GETXATTR,
    NR_LGETXATTR,
    NR_LISTXATTR,
    NR_LLISTXATTR,
    NR_REMOVEXATTR,
    NR_LREMOVEXATTR,
    NR_GETCWD,
    NR_INOTIFY_ADD_WATCH,
    NR_MKNODAT,
    NR_MKDIRAT,
    NR_UNLINKAT,
    NR_SYMLINKAT,
    NR_LINKAT,
    NR_RENAMEAT,
    NR_STATFS,
    NR_TRUNCATE,
    NR_FACCESSAT,
    NR_CHDIR,
    NR_FCHDIR,
    NR_FCHMODAT,
    NR_FCHOWNAT,
    NR_READLINKAT,
    NR_NEWFSTATAT,
    NR_UTIMENSAT,
    NR_BIND,
    NR_CONNECT,
    NR_EXECVE,
    NR_EXECVEAT,
    NR_CLONE,
    NR_RENAMEAT2,
    NR_STATX,
    NR_OPENAT2,
    NR_FACCESSAT2,
    NR_FCHMODAT2,
    NR_CLONE3,
];

/// 伪 root 专属：非伪 root 下这些调用行为与宿主一致，允许原生执行。
const FAKE_ROOT_TRACE_SYSCALLS: &[i64] = &[
    NR_GETUID,
    NR_GETEUID,
    NR_GETGID,
    NR_GETEGID,
    NR_GETGROUPS,
    NR_GETRESUID,
    NR_GETRESGID,
    NR_SETUID,
    NR_SETGID,
    NR_SETREUID,
    NR_SETREGID,
    NR_SETRESUID,
    NR_SETRESGID,
    NR_SETGROUPS,
    NR_CAPSET,
    NR_FCHOWN,
    NR_SETHOSTNAME,
    NR_SETDOMAINNAME,
    NR_UNAME,
    NR_CHROOT,
    NR_FSTAT,
];

/// 对已排序且去重的 syscall 号生成平衡比较树：
/// 命中返回 `action`，未命中顺序落到树后的下一条指令（调用方接 ALLOW）。
/// 相比逐项线性 `jeq`，普通放行 syscall 只需 O(log N) 次比较。
fn push_syscall_lookup(prog: &mut Vec<SockFilter>, nrs: &[i64], action: u32) {
    fn emit(prog: &mut Vec<SockFilter>, items: &[i64], action: u32) {
        match items.len() {
            0 => {}
            1 => push_eq_ret(prog, items[0], action),
            _ => {
                let mid = items.len() / 2;
                let entry = prog.len();
                // A >= pivot 跳到右子树；A < pivot 顺序进入左子树。
                prog.push(jge(items[mid] as u32, 0, 0));
                emit(prog, &items[..mid], action);
                // 左子树未命中时跳过右子树，直接回到本层末尾。
                let skip = prog.len();
                prog.push(ja(0));
                let right_start = prog.len();
                emit(prog, &items[mid..], action);
                let right_delta = right_start - (entry + 1);
                assert!(right_delta <= u8::MAX as usize, "BPF jt offset overflow");
                prog[entry].jt = right_delta as u8;
                let after_right = prog.len();
                prog[skip].k = (after_right - (skip + 1)) as u32;
            }
        }
    }
    let mut sorted = nrs.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    emit(prog, &sorted, action);
}

/// 构造 seccomp-BPF 程序。
/// `user_notif_openat` 为真时 `openat` 返回 USER_NOTIF，否则返回 TRACE（降级路径）。
fn build_filter(fake_root: bool, user_notif_openat: bool) -> Vec<SockFilter> {
    let mut p = Vec::with_capacity(200);
    // arch 校验：仅接受 aarch64；其它 ABI 直接杀掉当前线程，避免未翻译 syscall 漏给宿主。
    p.push(ld_abs(4));
    p.push(jeq(AUDIT_ARCH_AARCH64, 1, 0));
    p.push(ret(SECCOMP_RET_KILL_THREAD));
    p.push(ld_abs(0)); // seccomp_data.nr

    // 最热 openat 放最前：普通路径走 USER_NOTIF + supervisor；O_PATH 走 TRACE。
    push_openat_filter(&mut p, user_notif_openat);

    // loader 握手 prctl 始终需要陷入 tracer（只在 magic option 时）。
    push_prctl_magic(&mut p);

    // 伪 root 专属 getsockopt(SO_PEERCRED) 改写；其他 getsockopt 原生放行。
    if fake_root {
        push_getsockopt_peercred(&mut p);
    }

    // 其余需要翻译的 syscall 走平衡比较树，未命中落到末尾 ALLOW。
    let mut trace_nrs: Vec<i64> = TRACE_SYSCALLS.to_vec();
    if fake_root {
        trace_nrs.extend_from_slice(FAKE_ROOT_TRACE_SYSCALLS);
    }
    push_syscall_lookup(&mut p, &trace_nrs, SECCOMP_RET_TRACE);

    p.push(ret(SECCOMP_RET_ALLOW));
    p
}

fn set_no_new_privs() -> bool {
    // SAFETY: prctl(PR_SET_NO_NEW_PRIVS) 为只写当前线程安全标志的固定参数调用，无指针参数。
    unsafe { libc::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0 }
}

fn install_trace_filter(prog: &[SockFilter]) -> bool {
    let fprog = SockFprog {
        len: prog.len() as u16,
        filter: prog.as_ptr(),
    };
    // SAFETY: fprog 指向本栈帧内有效且长度匹配的 SockFilter 切片，prctl 在返回前读毕。
    unsafe {
        libc::prctl(
            PR_SET_SECCOMP,
            SECCOMP_MODE_FILTER as libc::c_ulong,
            &fprog as *const SockFprog as libc::c_ulong,
            0,
            0,
        ) == 0
    }
}

fn install_listener_filter(prog: &[SockFilter]) -> Option<i32> {
    let fprog = SockFprog {
        len: prog.len() as u16,
        filter: prog.as_ptr(),
    };
    // SAFETY: seccomp 系统调用按内核 ABI 读取本栈上有效的 SockFprog 及其切片；参数与常量类型正确。
    let r = unsafe {
        libc::syscall(
            SYS_SECCOMP,
            SECCOMP_SET_MODE_FILTER,
            SECCOMP_FILTER_FLAG_NEW_LISTENER,
            &fprog as *const SockFprog,
        )
    };
    if r >= 0 {
        Some(r as i32)
    } else {
        None
    }
}

// ── 环境开关 ──

pub(crate) fn seccomp_disabled() -> bool {
    match std::env::var_os("ZD_PROOT_NO_SECCOMP") {
        Some(v) => {
            let b = v.as_os_str().as_bytes();
            !(b.is_empty() || b == b"0")
        }
        None => false,
    }
}

pub(crate) fn notify_sock_fd() -> Option<i32> {
    let v = std::env::var_os("ZD_PROOT_NOTIFY_FD")?;
    std::str::from_utf8(v.as_os_str().as_bytes())
        .ok()?
        .parse::<i32>()
        .ok()
}

/// 把 listener fd 送给 tracer 的 SCM_RIGHTS 发送端（在 loader 里调用）。
///
/// 调用时 socketpair 与 fd 都是 loader 继承来的；成功后立即关闭本地 listener fd 与 socket，
/// 内核/对端队列仍持有引用。发送失败视为装配失败，直接 `_exit(127)`，避免“过滤器已装但无人服务”
/// 令 guest 的 openat 永久挂起或返回错误。
fn send_fd(sock: i32, fd: i32) -> bool {
    const CMSG_LEN_FD: usize = 20;
    const CMSG_SPACE_FD: usize = 24;
    #[repr(C, align(8))]
    struct CMsg([u8; 32]);
    let mut cmsg = CMsg([0u8; 32]);
    let mut iov_data = [b'F'; 1];
    let mut iov = libc::iovec {
        iov_base: iov_data.as_mut_ptr() as *mut libc::c_void,
        iov_len: 1,
    };
    // SAFETY: msghdr 是 C 结构体，零值初始化后有明确有效布局，随后填好指针与长度再传给内核。
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = cmsg.0.as_mut_ptr() as *mut libc::c_void;
    msg.msg_controllen = CMSG_SPACE_FD as _;
    // SAFETY: cmsg 缓冲区至少 32 字节且 8 字节对齐，足够放下 cmsghdr 与一个 i32 fd；iov 与 msg 生命周期覆盖调用。
    unsafe {
        let hdr = cmsg.0.as_mut_ptr() as *mut libc::cmsghdr;
        (*hdr).cmsg_level = libc::SOL_SOCKET;
        (*hdr).cmsg_type = libc::SCM_RIGHTS;
        (*hdr).cmsg_len = CMSG_LEN_FD as _;
        // cmsghdr 16 字节，fd 位于对齐后的 CMSG_DATA（aarch64 64-bit）。
        let data = cmsg.0.as_mut_ptr().add(16) as *mut i32;
        *data = fd;
        libc::sendmsg(sock, &msg, libc::MSG_NOSIGNAL) == 1
    }
}

/// 接收端：阻塞等待 loader 发来的 listener fd；EOF（loader 走 TRACE 降级）直接退出。
fn recv_fd(sock: i32) -> Option<i32> {
    #[repr(C, align(8))]
    struct CMsg([u8; 64]);
    let mut cmsg = CMsg([0u8; 64]);
    let mut data = [0u8; 1];
    let mut iov = libc::iovec {
        iov_base: data.as_mut_ptr() as *mut libc::c_void,
        iov_len: 1,
    };
    // SAFETY: msghdr 是 C 结构体，零值初始化合法，接着设置指向本栈缓冲区的 iov/control。
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = cmsg.0.as_mut_ptr() as *mut libc::c_void;
    msg.msg_controllen = cmsg.0.len() as _;
    // SAFETY: recvmsg 写入本栈上的 data/cmsg/msg 缓冲区，长度与对齐已设置且缓冲区足够容纳单个 fd。
    let n = loop {
        let n = unsafe { libc::recvmsg(sock, &mut msg, 0) };
        if n < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        break n;
    };
    if n <= 0 || msg.msg_controllen < 16 {
        return None;
    }
    // SAFETY: recvmsg 已返回至少 16 字节控制数据，cmsg 按 8 字节对齐，偏移 16 处可读一个 i32。
    unsafe {
        let hdr = cmsg.0.as_ptr() as *const libc::cmsghdr;
        if (*hdr).cmsg_level == libc::SOL_SOCKET && (*hdr).cmsg_type == libc::SCM_RIGHTS {
            let fd = *(cmsg.0.as_ptr().add(16) as *const i32);
            if fd >= 0 {
                return Some(fd);
            }
        }
    }
    None
}

/// 在 loader 末尾调用：安装过滤器（或按环境降级），不产生任何 guest 可见状态。
pub(crate) fn install(fake_root: bool, notify_sock: Option<i32>) {
    let cleanup = |sock: Option<i32>| {
        if let Some(s) = sock {
            // SAFETY: s 是本进程持有的通知 socket fd，此处只关闭一次，不与非拥有者共享。
            unsafe {
                libc::close(s);
            }
        }
    };
    if seccomp_disabled() {
        cleanup(notify_sock);
        return;
    }
    if !set_no_new_privs() {
        cleanup(notify_sock);
        return;
    }
    if let Some(sock) = notify_sock {
        let prog = build_filter(fake_root, true);
        if let Some(listener) = install_listener_filter(&prog) {
            if !send_fd(sock, listener) {
                const MSG: &[u8] = b"zd_proot loader: cannot hand seccomp listener to tracer\n";
                // SAFETY: MSG 是静态字节串，指针与长度有效；write fd 2 失败路径随后立即 _exit，不依赖返回值。
                unsafe {
                    libc::write(2, MSG.as_ptr() as *const libc::c_void, MSG.len());
                    libc::_exit(127);
                }
            }
            // SAFETY: listener 与 sock 均为本路径独占持有的有效 fd，关闭一次后不再使用。
            unsafe {
                libc::close(listener);
                libc::close(sock);
            }
            return;
        }
        // NEW_LISTENER 不支持（旧内核/被策略拒绝）：降级为 openat 也 TRACE。
        cleanup(Some(sock));
    }
    let prog = build_filter(fake_root, false);
    if !install_trace_filter(&prog) {
        // 完全不可用：loader 不装过滤器，tracer 仍可走全 ptrace 模式。
    }
}

// ── USER_NOTIF 结构体与 ioctl 常量 ──

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SeccompData {
    nr: i32,
    arch: u32,
    instruction_pointer: u64,
    args: [u64; 6],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SeccompNotif {
    id: u64,
    pid: u32,
    flags: u32,
    data: SeccompData,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SeccompNotifResp {
    id: u64,
    val: i64,
    error: i32,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SeccompNotifAddFd {
    id: u64,
    flags: u32,
    srcfd: u32,
    newfd: u32,
    newfd_flags: u32,
}

const fn ioc(dir: u32, ty: u8, nr: u8, size: usize) -> u64 {
    ((dir << 30) | (((size as u32) & 0x3fff) << 16) | ((ty as u32) << 8) | nr as u32) as u64
}

const SECCOMP_IOCTL_NOTIF_RECV: u64 = ioc(3, b'!', 0, std::mem::size_of::<SeccompNotif>());
const SECCOMP_IOCTL_NOTIF_SEND: u64 = ioc(3, b'!', 1, std::mem::size_of::<SeccompNotifResp>());
const SECCOMP_IOCTL_NOTIF_ID_VALID: u64 = ioc(1, b'!', 2, std::mem::size_of::<u64>());
const SECCOMP_IOCTL_NOTIF_ADDFD: u64 = ioc(1, b'!', 3, std::mem::size_of::<SeccompNotifAddFd>());

const SECCOMP_USER_NOTIF_FLAG_CONTINUE: u32 = 1;
/// 把 ADDFD 与 NOTIF_SEND 合并为一次 ioctl（Linux 5.14+）；老内核回退两步流程。
const SECCOMP_ADDFD_FLAG_SEND: u32 = 1 << 1;

/// 0 = 未探测，1 = 支持 FLAG_SEND，2 = 不支持（后续直接走两步回退）。
static ADDFD_SEND_STATE: AtomicU8 = AtomicU8::new(0);
const ADDFD_SEND_UNKNOWN: u8 = 0;
const ADDFD_SEND_SUPPORTED: u8 = 1;
const ADDFD_SEND_UNSUPPORTED: u8 = 2;
/// `loader_tids` 锁中毒只打一次日志，避免每个 openat 刷屏。
static LOADER_LOCK_POISON_LOGGED: AtomicBool = AtomicBool::new(false);

/// 判断 ADDFD_FLAG_SEND 失败是否说明内核不认该标志（旧内核回退条件）。
fn addfd_send_unsupported(err: i32) -> bool {
    matches!(
        err,
        libc::EINVAL | libc::ENOTTY | libc::EOPNOTSUPP | libc::ENOSYS
    )
}

/// 专用 supervisor 线程屏蔽全部可捕获信号：进程级信号留在 tracer 主线程处理，
/// 避免落到 worker 上打断 NOTIF/ADDFD/openat 等阻塞调用。
fn block_supervisor_signals() {
    // SAFETY: set 仅在本线程栈上初始化并被 pthread_sigmask 读取，不跨线程共享。
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut set);
        let _ = libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
}

/// 后续 exec 继承已有过滤器时写给新 loader 的环境标记（loader 读取后从 guest 环境过滤掉）。
pub(crate) const ACTIVE_ENV: &str = "ZD_PROOT_SECCOMP_ACTIVE=1";

fn ioctl_notif(listener: i32, req: u64, arg: *mut libc::c_void) -> i32 {
    loop {
        // SAFETY: 调用方保证 arg 指向与 req 对应的 ioctl 结构体且可写；syscall 参数按 UAPI 传 int/ulong/指针。
        let r = unsafe { libc::syscall(SYS_IOCTL, listener, req, arg) as i32 };
        if r < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        return r;
    }
}

fn notif_id_valid(listener: i32, id: u64) -> bool {
    let mut copy = id;
    ioctl_notif(
        listener,
        SECCOMP_IOCTL_NOTIF_ID_VALID,
        &mut copy as *mut u64 as *mut libc::c_void,
    ) == 0
}

fn send_continue(listener: i32, id: u64) {
    let resp = SeccompNotifResp {
        id,
        val: 0,
        error: 0,
        flags: SECCOMP_USER_NOTIF_FLAG_CONTINUE,
    };
    let mut r = resp;
    ioctl_notif(
        listener,
        SECCOMP_IOCTL_NOTIF_SEND,
        &mut r as *mut SeccompNotifResp as *mut libc::c_void,
    );
}

fn send_reply(listener: i32, id: u64, val: i64, err: i32) {
    let mut resp = SeccompNotifResp {
        id,
        val,
        error: err,
        flags: 0,
    };
    ioctl_notif(
        listener,
        SECCOMP_IOCTL_NOTIF_SEND,
        &mut resp as *mut SeccompNotifResp as *mut libc::c_void,
    );
}

fn send_errno(listener: i32, id: u64, err: i32) {
    send_reply(listener, id, 0, -(err.abs() as i32));
}

// 仅 process_vm_readv，不调用 ptrace（worker 线程不是 ptrace 主线程）。
// 保留真实 errno 并对 EINTR 重试；返回短读长度（可能小于 buf.len()）。
fn vm_read_remote_into(tid: i32, addr: u64, buf: &mut [u8]) -> Result<usize, i32> {
    if buf.is_empty() {
        return Ok(0);
    }
    loop {
        let local = libc::iovec {
            iov_base: buf.as_mut_ptr() as *mut libc::c_void,
            iov_len: buf.len(),
        };
        let remote = libc::iovec {
            iov_base: addr as *mut libc::c_void,
            iov_len: buf.len(),
        };
        // SAFETY: buf/local/remote 均在本次调用期间存活，长度与指针匹配；process_vm_readv 只写 buf。
        let n = unsafe {
            libc::syscall(
                SYS_PROCESS_VM_READV,
                tid,
                &local as *const libc::iovec,
                1usize,
                &remote as *const libc::iovec,
                1usize,
                0usize,
            )
        };
        if n < 0 {
            let e = std::io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(EFAULT)
                .abs();
            if e == libc::EINTR {
                continue;
            }
            return Err(e);
        }
        if n == 0 {
            return Err(EFAULT);
        }
        return Ok((n as usize).min(buf.len()));
    }
}

const REMOTE_PATH_LIMIT: usize = 4096;

fn read_remote_cstring(tid: i32, addr: u64) -> Result<Vec<u8>, i32> {
    if addr == 0 {
        return Err(EFAULT);
    }
    // 首个分块保持 256 字节（常见短路径只拷一小块），未命中 NUL 后一次性读满剩余上限：
    // 长路径少很多次 process_vm_readv，短路径不增加拷贝量；跨页短读时循环续读。
    const FIRST_CHUNK: usize = 256;
    let mut out = Vec::new();
    let mut scratch = [0u8; REMOTE_PATH_LIMIT];
    let mut off = 0u64;
    while out.len() < REMOTE_PATH_LIMIT {
        let cur = addr.checked_add(off).ok_or(EFAULT)?;
        let remaining = REMOTE_PATH_LIMIT - out.len();
        let want = if off == 0 {
            FIRST_CHUNK.min(remaining)
        } else {
            remaining
        };
        let n = vm_read_remote_into(tid, cur, &mut scratch[..want])?;
        let chunk = &scratch[..n];
        if let Some(pos) = chunk.iter().position(|&b| b == 0) {
            out.extend_from_slice(&chunk[..pos]);
            return Ok(out);
        }
        out.extend_from_slice(chunk);
        off += chunk.len() as u64;
    }
    Err(ENAMETOOLONG)
}

const EFAULT: i32 = 14;
const EBADF: i32 = 9;
const ENAMETOOLONG: i32 = 36;
const ENOSYS: i32 = 38;

fn read_proc_host_path(tid: i32, suffix: &str) -> Result<Vec<u8>, i32> {
    let link = format!("/proc/{tid}/{suffix}");
    match std::fs::read_link(&link) {
        Ok(p) => Ok(p.as_os_str().as_bytes().to_vec()),
        Err(e) => {
            let code = e.raw_os_error().unwrap_or(ENOENT).abs();
            Err(if suffix.starts_with("fd/") && code == ENOENT { EBADF } else { code })
        }
    }
}

fn tracee_base_guest(tid: i32, dirfd: i64, rootfs: &Rootfs) -> Result<Vec<u8>, i32> {
    let host = if dirfd == AT_FDCWD {
        read_proc_host_path(tid, "cwd")?
    } else if dirfd < 0 {
        return Err(EBADF);
    } else {
        read_proc_host_path(tid, &format!("fd/{dirfd}"))?
    };
    rootfs.reverse_host_bytes(&host).ok_or(EXDEV)
}

/// 将宿主 `/proc/self`、`/proc/thread-self`、`/dev/fd` 等 tracee 自身的魔法路径
/// 改写成 supervisor 视角下指向 tracee 的 `/proc/<tid>/...`，避免 openat 在 tracer 进程里
/// 解析成 supervisor 自己的 fd/cwd/exe。
fn rewrite_self_path(host: Vec<u8>, tid: i32) -> Vec<u8> {
    let replace = |prefix: &[u8], repl: Vec<u8>| -> Option<Vec<u8>> {
        if host == prefix || host.starts_with(prefix) && host.get(prefix.len()) == Some(&b'/') {
            let mut out = repl;
            out.extend_from_slice(&host[prefix.len()..]);
            Some(out)
        } else {
            None
        }
    };
    if let Some(v) = replace(b"/proc/self", format!("/proc/{tid}").into_bytes()) {
        return v;
    }
    if let Some(v) = replace(b"/proc/thread-self", format!("/proc/{tid}/task/{tid}").into_bytes()) {
        return v;
    }
    if let Some(rest) = host.strip_prefix(b"/dev/fd/") {
        let mut out = format!("/proc/{tid}/fd/").into_bytes();
        out.extend_from_slice(rest);
        return out;
    }
    if host == b"/dev/stdin" || host == b"/dev/stdout" || host == b"/dev/stderr" {
        let n: &[u8] = match host.as_slice() {
            b"/dev/stdin" => b"0",
            b"/dev/stdout" => b"1",
            _ => b"2",
        };
        let mut out = format!("/proc/{tid}/fd/").into_bytes();
        out.extend_from_slice(n);
        return out;
    }
    host
}

fn tracee_umask(tid: i32, fallback: u32) -> u32 {
    let status = match std::fs::read_to_string(format!("/proc/{tid}/status")) {
        Ok(s) => s,
        Err(_) => return fallback,
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Umask:") {
            if let Ok(v) = u32::from_str_radix(rest.trim(), 8) {
                return v;
            }
        }
    }
    fallback
}

/// worker 对单个 openat 通知的处理。
/// 返回 `Ok(Some(fd))` 时调用方还需 `NOTIF_SEND`；`Ok(None)` 表示 `ADDFD_FLAG_SEND`
/// 已把 fd 注入并完成了通知回复。失败返回正 errno。
fn handle_openat_notif(
    tid: i32,
    req: &SeccompNotif,
    rootfs: &Rootfs,
    listener: i32,
    default_umask: u32,
) -> Result<Option<i32>, i32> {
    let dirfd = req.data.args[0] as i32 as i64;
    let path_addr = req.data.args[1];
    let raw = read_remote_cstring(tid, path_addr)?;
    if raw.is_empty() {
        return Err(ENOENT);
    }
    let flags = req.data.args[2] as i32;
    let follow = (flags & libc::O_NOFOLLOW) == 0;
    let base_owned;
    let base_guest: &[u8] = if raw.starts_with(b"/") {
        b"/"
    } else {
        base_owned = tracee_base_guest(tid, dirfd, rootfs)?;
        &base_owned
    };
    let (host, _guest) = rootfs.resolve_bytes(&raw, base_guest, follow)?;
    let host = rewrite_self_path(host, tid);
    if host.is_empty() || host.len() >= 4096 {
        return Err(ENAMETOOLONG);
    }
    let mut cpath = host;
    cpath.push(0);
    // tracer 自己 umask 已置 0；在 O_CREAT/O_TMPFILE 时按 tracee 当前 umask 预掩码，保证权限一致。
    let mut mode = (req.data.args[3] as u32) & 0o7777;
    if flags & libc::O_CREAT != 0 || flags & libc::O_TMPFILE != 0 {
        let um = tracee_umask(tid, default_umask);
        mode &= !um;
    } else {
        mode = 0;
    }
    let host_fd = loop {
        // SAFETY: cpath 是已补 NUL 结尾的字节串且长度 < 4096，作为 C 字符串指针传给内核 openat 合法。
        let fd = unsafe {
            libc::openat(
                libc::AT_FDCWD,
                cpath.as_ptr() as *const libc::c_char,
                flags | libc::O_CLOEXEC,
                mode as libc::c_uint,
            )
        };
        if fd < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        break fd;
    };
    if host_fd < 0 {
        return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(EIO).abs());
    }
    if !notif_id_valid(listener, req.id) {
        // SAFETY: host_fd 是本函数刚 openat 得到且尚未注入/转交的宿主 fd，此处关闭避免泄漏。
        unsafe {
            libc::close(host_fd);
        }
        return Err(ESRCH);
    }
    let newfd_flags = if flags & libc::O_CLOEXEC != 0 {
        libc::O_CLOEXEC as u32
    } else {
        0
    };
    // 优先用 ADDFD_FLAG_SEND 一步完成注入+回复；老内核不认该标志(EINVAL/ENOTTY)时
    // 原子地禁用并回退两步流程。
    if ADDFD_SEND_STATE.load(Ordering::Relaxed) != ADDFD_SEND_UNSUPPORTED {
        let mut addfd = SeccompNotifAddFd {
            id: req.id,
            flags: SECCOMP_ADDFD_FLAG_SEND,
            srcfd: host_fd as u32,
            newfd: 0,
            newfd_flags,
        };
        let ret = ioctl_notif(
            listener,
            SECCOMP_IOCTL_NOTIF_ADDFD,
            &mut addfd as *mut SeccompNotifAddFd as *mut libc::c_void,
        );
        if ret == 0 {
            if ADDFD_SEND_STATE
                .compare_exchange(
                    ADDFD_SEND_UNKNOWN,
                    ADDFD_SEND_SUPPORTED,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                )
                .is_ok()
            {
                eprintln!("zd_proot: seccomp ADDFD_FLAG_SEND enabled");
            }
            // SAFETY: host_fd 已由内核复制到 tracee，关闭 supervisor 自己的副本。
            unsafe {
                libc::close(host_fd);
            }
            return Ok(None);
        }
        let err = std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(EIO)
            .abs();
        if addfd_send_unsupported(err) {
            // 内核不支持合并回复：该次通知仍未回复，继续走下面的两步路径。
            if ADDFD_SEND_STATE.swap(ADDFD_SEND_UNSUPPORTED, Ordering::Relaxed)
                != ADDFD_SEND_UNSUPPORTED
            {
                eprintln!(
                    "zd_proot: seccomp ADDFD_FLAG_SEND unsupported (errno={err}); falling back to ADDFD + NOTIF_SEND"
                );
            }
        } else {
            // SAFETY: host_fd 尚未注入，关闭 supervisor 的副本避免泄漏。
            unsafe {
                libc::close(host_fd);
            }
            return Err(err);
        }
    }
    let mut addfd = SeccompNotifAddFd {
        id: req.id,
        flags: 0,
        srcfd: host_fd as u32,
        newfd: 0,
        newfd_flags,
    };
    let ret = ioctl_notif(
        listener,
        SECCOMP_IOCTL_NOTIF_ADDFD,
        &mut addfd as *mut SeccompNotifAddFd as *mut libc::c_void,
    );
    let err = if ret < 0 {
        std::io::Error::last_os_error().raw_os_error().unwrap_or(EIO).abs()
    } else {
        0
    };
    // SAFETY: host_fd 在 ADDFD 调用后已由内核复制到 tracee（或调用失败），此处关闭 supervisor 自己的副本。
    unsafe {
        libc::close(host_fd);
    }
    if ret < 0 {
        Err(err)
    } else {
        Ok(Some(ret))
    }
}

const ESRCH: i32 = 3;

/// 最后一个 supervisor worker 退出（致命错误或 unwind）时 fail-fast 终止 tracer：
/// 没有 worker 的 listener 会让后续 guest openat 永久等不到回复；退出进程后
/// PTRACE_O_EXITKILL 会一并清掉 tracee，比留下半死不活的 supervisor 安全。
struct WorkerGuard {
    active: Arc<AtomicUsize>,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        if self.active.fetch_sub(1, Ordering::AcqRel) == 1 {
            eprintln!("zd_proot: all seccomp supervisor workers exited; terminating tracer");
            // SAFETY: 只执行 _exit，立即结束整个 tracer 进程；无 fd/锁清理依赖。
            unsafe {
                libc::_exit(127);
            }
        }
    }
}

fn worker_loop(listener: i32, rootfs: Arc<Rootfs>, loader_tids: Arc<RwLock<HashSet<i32>>>, default_umask: u32) {
    block_supervisor_signals();
    loop {
        let mut req = SeccompNotif::default();
        let r = ioctl_notif(
            listener,
            SECCOMP_IOCTL_NOTIF_RECV,
            &mut req as *mut SeccompNotif as *mut libc::c_void,
        );
        if r != 0 {
            let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            match e {
                libc::EINTR | libc::ENOENT | libc::EAGAIN => continue,
                libc::EBADF | libc::EINVAL | libc::ENOSYS | libc::ENOTTY => {
                    eprintln!("zd_proot: seccomp supervisor stopping: NOTIF_RECV errno={e}");
                    return;
                }
                _ => {
                    // 其他瞬态错误不应减员 worker（两个都退出会让后续 openat 无回复挂起）。
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
            }
        }
        let tid = req.pid as i32;
        // loader 阶段：首轮/后续 exec 的 loader 自己用宿主路径读 ELF，原样放行。
        // loader_tids 锁异常必须 fail-closed，不能把未知 tid 当 loader 放行未翻译路径。
        match loader_tids.read() {
            Ok(s) if s.contains(&tid) => {
                send_continue(listener, req.id);
                continue;
            }
            Ok(_) => {}
            Err(_) => {
                if !LOADER_LOCK_POISON_LOGGED.swap(true, Ordering::Relaxed) {
                    eprintln!(
                        "zd_proot: seccomp supervisor: loader_tids lock poisoned; failing openat with EIO"
                    );
                }
                send_errno(listener, req.id, EIO);
                continue;
            }
        }
        if req.data.nr != NR_OPENAT as i32 {
            send_errno(listener, req.id, ENOSYS);
            continue;
        }
        if !notif_id_valid(listener, req.id) {
            continue;
        }
        match handle_openat_notif(tid, &req, &rootfs, listener, default_umask) {
            Ok(Some(fd)) => send_reply(listener, req.id, fd as i64, 0),
            Ok(None) => {}
            Err(ESRCH) => {
                // tracee 已消失：发送 ESRCH 失败也无副作用，避免静默吞掉错误路径。
                send_errno(listener, req.id, ESRCH);
            }
            Err(e) => send_errno(listener, req.id, e),
        }
    }
}

/// tracer 端启动 receiver 线程；收到 listener 后拉起 2 个 supervisor worker。
pub(crate) fn spawn_notify_supervisor(
    parent_sock: i32,
    rootfs: Arc<Rootfs>,
    loader_tids: Arc<RwLock<HashSet<i32>>>,
    default_umask: u32,
) {
    let spawned = std::thread::Builder::new()
        .name("zd-notif-recv".into())
        .spawn(move || {
            block_supervisor_signals();
            let Some(listener) = recv_fd(parent_sock) else {
                // SAFETY: parent_sock 是 tracer fork 前创建并由本线程接管的 socketpair 端，仅关闭一次。
                unsafe {
                    libc::close(parent_sock);
                }
                return;
            };
            // SAFETY: parent_sock 已由本线程接管且不再使用，关闭避免 fd 泄漏。
            unsafe {
                libc::close(parent_sock);
            }
            let workers = 2usize;
            let active = Arc::new(AtomicUsize::new(0));
            let mut worker_count = 0usize;
            for i in 0..workers {
                let rf = rootfs.clone();
                let lt = loader_tids.clone();
                let active_for_worker = active.clone();
                active.fetch_add(1, Ordering::AcqRel);
                match std::thread::Builder::new()
                    .name(format!("zd-notif-{i}"))
                    .spawn(move || {
                        let _guard = WorkerGuard {
                            active: active_for_worker,
                        };
                        worker_loop(listener, rf, lt, default_umask)
                    })
                {
                    Ok(_) => worker_count += 1,
                    Err(e) => {
                        active.fetch_sub(1, Ordering::AcqRel);
                        eprintln!("zd_proot: failed to spawn zd-notif-{i}: {e}");
                    }
                }
            }
            if worker_count == 0 {
                // 一个 worker 都没有：不能只关 listener 让 guest 在无 supervisor 下继续跑，
                // 直接 fail-fast 退出 tracer，由 PTRACE_O_EXITKILL 清掉 tracee。
                eprintln!("zd_proot: seccomp supervisor has no worker; terminating tracer");
                // SAFETY: 仅执行 _exit，立即结束整个 tracer 进程。
                unsafe {
                    libc::_exit(127);
                }
            }
        });
    if let Err(e) = spawned {
        eprintln!("zd_proot: failed to spawn seccomp listener receiver: {e}");
        // SAFETY: receiver 未起，关闭 tracer 侧 socket 端；loader 的 send_fd 会得到 EPIPE 并退出。
        unsafe {
            libc::close(parent_sock);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(prog: &[SockFilter], arch: u32, nr: i64, args: [u64; 6]) -> u32 {
        let mut a = 0u32;
        let mut pc = 0usize;
        let mut steps = 0usize;
        while pc < prog.len() {
            steps += 1;
            assert!(steps <= 4096, "BPF program did not terminate");
            let ins = prog[pc];
            match ins.code {
                0x20 => {
                    // BPF_LD | BPF_W | BPF_ABS
                    a = match ins.k {
                        0 => nr as u32,
                        4 => arch,
                        16..=56 if (ins.k - 16) % 8 == 0 => {
                            (args[((ins.k - 16) / 8) as usize] & 0xffff_ffff) as u32
                        }
                        _ => panic!("unsupported seccomp load offset {}", ins.k),
                    };
                    pc += 1;
                }
                0x15 => {
                    // BPF_JMP | BPF_JEQ | BPF_K
                    pc += 1 + if a == ins.k { ins.jt as usize } else { ins.jf as usize };
                }
                0x45 => {
                    // BPF_JMP | BPF_JSET | BPF_K
                    pc += 1 + if (a & ins.k) != 0 { ins.jt as usize } else { ins.jf as usize };
                }
                0x35 => {
                    // BPF_JMP | BPF_JGE | BPF_K
                    pc += 1 + if a >= ins.k { ins.jt as usize } else { ins.jf as usize };
                }
                0x05 => {
                    // BPF_JMP | BPF_JA
                    pc += 1 + ins.k as usize;
                }
                0x06 => return ins.k, // BPF_RET | BPF_K
                _ => panic!("unsupported BPF opcode {:#x} at pc {}", ins.code, pc),
            }
        }
        panic!("BPF program fell off the end");
    }

    fn args_at(idx: usize, value: u64) -> [u64; 6] {
        let mut args = [0u64; 6];
        args[idx] = value;
        args
    }

    fn assert_jumps_in_range(prog: &[SockFilter]) {
        assert!(prog.len() <= u16::MAX as usize);
        for (i, ins) in prog.iter().enumerate() {
            match ins.code {
                0x15 | 0x45 | 0x35 => {
                    let jt = i + 1 + ins.jt as usize;
                    let jf = i + 1 + ins.jf as usize;
                    assert!(jt <= prog.len(), "jt target out of range at {i}");
                    assert!(jf <= prog.len(), "jf target out of range at {i}");
                }
                0x05 => {
                    let target = i + 1 + ins.k as usize;
                    assert!(target <= prog.len(), "ja target out of range at {i}");
                }
                _ => {}
            }
        }
    }

    #[test]
    fn bpf_filter_rules_match_policy() {
        let read = libc::SYS_read as i64;
        let write = libc::SYS_write as i64;
        let openat = NR_OPENAT;
        let prctl = NR_PRCTL;
        let getsockopt = NR_GETSOCKOPT;
        for fake_root in [false, true] {
            for user_notif_openat in [false, true] {
                let prog = build_filter(fake_root, user_notif_openat);
                assert_jumps_in_range(&prog);

                // 非伪 root 下宿主一致的调用必须放行。
                assert_eq!(eval(&prog, AUDIT_ARCH_AARCH64, read, [0; 6]), SECCOMP_RET_ALLOW);
                assert_eq!(eval(&prog, AUDIT_ARCH_AARCH64, write, [0; 6]), SECCOMP_RET_ALLOW);

                // 始终翻译的 syscall。
                for &nr in TRACE_SYSCALLS {
                    assert_eq!(
                        eval(&prog, AUDIT_ARCH_AARCH64, nr, [0; 6]),
                        SECCOMP_RET_TRACE,
                        "trap syscall {nr} fake_root={fake_root} notif={user_notif_openat}"
                    );
                }
                // 伪 root 专属 syscall。
                for &nr in FAKE_ROOT_TRACE_SYSCALLS {
                    let expected = if fake_root { SECCOMP_RET_TRACE } else { SECCOMP_RET_ALLOW };
                    assert_eq!(
                        eval(&prog, AUDIT_ARCH_AARCH64, nr, [0; 6]),
                        expected,
                        "fake-root syscall {nr} fake_root={fake_root}"
                    );
                }

                // openat：普通路径走 USER_NOTIF（或降级 TRACE），O_PATH 永远走 TRACE。
                let normal = args_at(2, (libc::O_RDONLY | libc::O_CLOEXEC) as u64);
                let expected_normal = if user_notif_openat {
                    SECCOMP_RET_USER_NOTIF
                } else {
                    SECCOMP_RET_TRACE
                };
                assert_eq!(
                    eval(&prog, AUDIT_ARCH_AARCH64, openat, normal),
                    expected_normal
                );
                for flags in [
                    O_PATH_FLAG as u64,
                    (O_PATH_FLAG | libc::O_NOFOLLOW as u32 | libc::O_CLOEXEC as u32) as u64,
                ] {
                    assert_eq!(
                        eval(&prog, AUDIT_ARCH_AARCH64, openat, args_at(2, flags)),
                        SECCOMP_RET_TRACE
                    );
                }
                // seccomp 只看 flags 低 32 位。
                let high_only = args_at(2, (1u64 << 32) | libc::O_RDONLY as u64);
                assert_eq!(
                    eval(&prog, AUDIT_ARCH_AARCH64, openat, high_only),
                    expected_normal
                );

                // prctl 只有 loader magic 才陷入。
                assert_eq!(
                    eval(
                        &prog,
                        AUDIT_ARCH_AARCH64,
                        prctl,
                        args_at(0, ZD_LOADER_MAGIC as u64)
                    ),
                    SECCOMP_RET_TRACE
                );
                assert_eq!(
                    eval(
                        &prog,
                        AUDIT_ARCH_AARCH64,
                        prctl,
                        args_at(0, libc::PR_SET_NAME as u64)
                    ),
                    SECCOMP_RET_ALLOW
                );

                // getsockopt(SO_PEERCRED) 只在伪 root 下改写。
                let peercred = {
                    let mut a = [0u64; 6];
                    a[1] = SOL_SOCKET_LEVEL as u64;
                    a[2] = SO_PEERCRED_OPT as u64;
                    a
                };
                assert_eq!(
                    eval(&prog, AUDIT_ARCH_AARCH64, getsockopt, peercred),
                    if fake_root { SECCOMP_RET_TRACE } else { SECCOMP_RET_ALLOW }
                );
                let other_opt = {
                    let mut a = [0u64; 6];
                    a[1] = SOL_SOCKET_LEVEL as u64;
                    a[2] = (SO_PEERCRED_OPT + 1) as u64;
                    a
                };
                assert_eq!(
                    eval(&prog, AUDIT_ARCH_AARCH64, getsockopt, other_opt),
                    SECCOMP_RET_ALLOW
                );

                // 错误 ABI 必须杀线程，不能放给宿主。
                assert_eq!(
                    eval(
                        &prog,
                        AUDIT_ARCH_AARCH64.wrapping_add(1),
                        openat,
                        normal
                    ),
                    SECCOMP_RET_KILL_THREAD
                );
            }
        }
    }

    #[test]
    fn seccomp_uapi_struct_sizes() {
        assert_eq!(std::mem::size_of::<SeccompData>(), 64);
        assert_eq!(std::mem::size_of::<SeccompNotif>(), 80);
        assert_eq!(std::mem::size_of::<SeccompNotifResp>(), 24);
        assert_eq!(std::mem::size_of::<SeccompNotifAddFd>(), 24);
    }

    #[test]
    fn addfd_send_fallback_covers_old_kernel_errnos() {
        for err in [libc::EINVAL, libc::ENOTTY, libc::EOPNOTSUPP, libc::ENOSYS] {
            assert!(addfd_send_unsupported(err), "errno {err} should fall back");
        }
        for err in [libc::EPERM, libc::EBADF, libc::EACCES, libc::EIO] {
            assert!(!addfd_send_unsupported(err), "errno {err} must not disable FLAG_SEND");
        }
    }

    #[test]
    fn remote_cstring_reads_long_path_and_enforces_limit() {
        // SAFETY: gettid 无指针参数，只读取调用线程的 tid，用于 process_vm_readv 的目标 tid。
        let tid = unsafe { libc::syscall(libc::SYS_gettid) as i32 };
        let mut long = vec![b'x'; 1200];
        long.push(0);
        assert_eq!(
            read_remote_cstring(tid, long.as_ptr() as u64).unwrap(),
            vec![b'x'; 1200]
        );
        let mut too_long = vec![b'y'; REMOTE_PATH_LIMIT + 1];
        too_long.push(0);
        assert_eq!(
            read_remote_cstring(tid, too_long.as_ptr() as u64),
            Err(ENAMETOOLONG)
        );
    }
}