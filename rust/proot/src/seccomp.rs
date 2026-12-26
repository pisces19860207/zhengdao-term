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
    NR_FCHOWN, NR_FCHOWNAT, NR_FSTAT, NR_GETCWD, NR_GETEGID, NR_GETEUID, NR_GETGID, NR_GETRESUID,
    NR_GETRESGID, NR_GETSOCKOPT, NR_GETUID, NR_GETXATTR, NR_INOTIFY_ADD_WATCH, NR_LGETXATTR, NR_LINKAT,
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
use std::sync::{Arc, RwLock};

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
const BPF_JSET: u16 = 0x40;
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

/// 构造 seccomp-BPF 程序。
/// `user_notif_openat` 为真时 `openat` 返回 USER_NOTIF，否则返回 TRACE（降级路径）。
fn build_filter(fake_root: bool, user_notif_openat: bool) -> Vec<SockFilter> {
    let mut p = Vec::with_capacity(160);
    // arch 校验：仅接受 aarch64；其它 ABI 直接杀掉当前线程，避免未翻译 syscall 漏给宿主。
    p.push(ld_abs(4));
    p.push(jeq(AUDIT_ARCH_AARCH64, 1, 0));
    p.push(ret(SECCOMP_RET_KILL_THREAD));
    p.push(ld_abs(0)); // seccomp_data.nr

    // 始终翻译/模拟的路径类、进程与套接字 syscall。
    for nr in [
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
    ] {
        push_eq_ret(&mut p, nr, SECCOMP_RET_TRACE);
    }

    // 最热 openat：普通路径走 USER_NOTIF + 多线程 supervisor；O_PATH 走 TRACE。
    push_openat_filter(&mut p, user_notif_openat);

    // loader 握手 prctl 始终需要陷入 tracer（只在 magic option 时）。
    push_prctl_magic(&mut p);

    // 伪 root 专属：非伪 root 下这些调用行为与宿主一致，允许原生执行。
    if fake_root {
        for nr in [
            NR_GETUID,
            NR_GETEUID,
            NR_GETGID,
            NR_GETEGID,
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
        ] {
            push_eq_ret(&mut p, nr, SECCOMP_RET_TRACE);
        }
        push_getsockopt_peercred(&mut p);
    }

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
        libc::sendmsg(sock, &msg, 0) == 1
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
    let n = unsafe { libc::recvmsg(sock, &mut msg, 0) };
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

/// 后续 exec 继承已有过滤器时写给新 loader 的环境标记（loader 读取后从 guest 环境过滤掉）。
pub(crate) const ACTIVE_ENV: &str = "ZD_PROOT_SECCOMP_ACTIVE=1";

fn ioctl_notif(listener: i32, req: u64, arg: *mut libc::c_void) -> i32 {
    // SAFETY: 调用方保证 arg 指向与 req 对应的 ioctl 结构体且可写；syscall 参数按 UAPI 传 int/ulong/指针。
    unsafe { libc::syscall(SYS_IOCTL, listener, req, arg) as i32 }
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
fn vm_read_remote(tid: i32, addr: u64, len: usize) -> Option<Vec<u8>> {
    if len == 0 {
        return Some(Vec::new());
    }
    let mut buf = vec![0u8; len];
    let local = libc::iovec {
        iov_base: buf.as_mut_ptr() as *mut libc::c_void,
        iov_len: len,
    };
    let remote = libc::iovec {
        iov_base: addr as *mut libc::c_void,
        iov_len: len,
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
    if n > 0 && (n as usize) <= len {
        buf.truncate(n as usize);
        return Some(buf);
    }
    None
}

fn read_remote_cstring(tid: i32, addr: u64) -> Result<Vec<u8>, i32> {
    if addr == 0 {
        return Err(EFAULT);
    }
    const LIMIT: usize = 4096;
    let mut out = Vec::new();
    let mut off = 0u64;
    while out.len() < LIMIT {
        let cur = addr.checked_add(off).ok_or(EFAULT)?;
        let chunk = vm_read_remote(tid, cur, 128).ok_or(EFAULT)?;
        if chunk.is_empty() {
            break;
        }
        if let Some(pos) = chunk.iter().position(|&b| b == 0) {
            out.extend_from_slice(&chunk[..pos]);
            return Ok(out);
        }
        out.extend_from_slice(&chunk);
        off += chunk.len() as u64;
    }
    if out.len() >= LIMIT {
        Err(36) // ENAMETOOLONG
    } else {
        Ok(out)
    }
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

/// worker 对单个 openat 通知的处理。成功返回注入到 tracee 的新 fd，失败返回正 errno。
fn handle_openat_notif(
    tid: i32,
    req: &SeccompNotif,
    rootfs: &Rootfs,
    listener: i32,
    default_umask: u32,
) -> Result<i32, i32> {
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
    // SAFETY: cpath 是已补 NUL 结尾的字节串且长度 < 4096，作为 C 字符串指针传给内核 openat 合法。
    let host_fd = unsafe {
        libc::openat(
            libc::AT_FDCWD,
            cpath.as_ptr() as *const libc::c_char,
            flags | libc::O_CLOEXEC,
            mode as libc::c_uint,
        )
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
    // SAFETY: host_fd 在 ADDFD 调用后已由内核复制到 tracee，此处只关闭 supervisor 自己的副本。
    unsafe {
        libc::close(host_fd);
    }
    if ret < 0 {
        Err(err)
    } else {
        Ok(ret)
    }
}

const ESRCH: i32 = 3;

fn worker_loop(listener: i32, rootfs: Arc<Rootfs>, loader_tids: Arc<RwLock<HashSet<i32>>>, default_umask: u32) {
    loop {
        let mut req = SeccompNotif::default();
        let r = ioctl_notif(
            listener,
            SECCOMP_IOCTL_NOTIF_RECV,
            &mut req as *mut SeccompNotif as *mut libc::c_void,
        );
        if r != 0 {
            let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if e == libc::EINTR {
                continue;
            }
            return;
        }
        let tid = req.pid as i32;
        // loader 阶段：首轮/后续 exec 的 loader 自己用宿主路径读 ELF，原样放行。
        if loader_tids.read().map(|s| s.contains(&tid)).unwrap_or(true) {
            send_continue(listener, req.id);
            continue;
        }
        if req.data.nr != NR_OPENAT as i32 {
            send_errno(listener, req.id, ENOSYS);
            continue;
        }
        if !notif_id_valid(listener, req.id) {
            continue;
        }
        match handle_openat_notif(tid, &req, &rootfs, listener, default_umask) {
            Ok(fd) => send_reply(listener, req.id, fd as i64, 0),
            Err(ESRCH) => {
                // tracee 已消失：不发回复（或发 ENOENT），避免给已退出 tid 添乱。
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
    let _ = std::thread::Builder::new()
        .name("zd-notif-recv".into())
        .spawn(move || {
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
            for i in 0..workers {
                let rf = rootfs.clone();
                let lt = loader_tids.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("zd-notif-{i}"))
                    .spawn(move || worker_loop(listener, rf, lt, default_umask));
            }
        });
}