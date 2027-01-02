// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::vseat` —— M4.5/M5a：C oracle `tools/zd-sv/zd_sv.c` T35 A 虚席 guest 侧桥
//! （基线 2713-4309；当前树 vseat 区 `vseat_cpu_relax` … `vseat_handle_ioctl` +
//! `vseat_fd_is_seat`）的逐函数等价迁移。
//!
//! 迁移口径（与 M3 `resolve` / M4 `exec` 桥同一模式）：
//! - 共享页（`zd_vseat_seat.h`）读写按 C 的 seqlock/CAS 协议逐序对齐：读状态/字段
//!   seq 偶数快照 + acquire 校验，写字段 lock CAS + seq 奇偶 + release 栅栏；
//! - seat 身份、前台信号/前后台访问检查、canonical/VMIN/VTIME/VEOF、read/write/readv/
//!   writev、ppoll/epoll 合成可读、ioctl 族（TCGETS/TCSETS/TIOCGWINSZ/TIOCGPGRP/
//!   TIOCSPGRP/TIOCGSID/TIOCSCTTY/TIOCGPTN/TIOCSPTLCK/FIONREAD/TCFLSH/TCSBRK/TCXONC/
//!   FIONBIO 等）、/dev/tty 与 /dev/pts/0 虚拟流重开、fake stat/statx、exec 前后
//!   共享页解映射/重映射逐分支对齐 C oracle；
//! - 本模块零 `unsafe`；引擎宿主态（`g_vseat`/`g_uid`/`g_gid`/`g_guest_sigacts`）、
//!   共享页原子访问、guest 指针拷贝（`zd_sv::userptr`）与 raw syscall 门（`gate6`）
//!   全部经 `zd_sv::sys`（唯一 unsafe 边界）；
//! - 与 C 的差异仅限语言层（切片/索引表达指针遍历；`rd_*`/`wr_*` 显式小端读写；
//!   `AnonMap` 以 Drop 保证 munmap 与 C 各返回分支的 munmap 顺序一致）。

use crate::abi;
use crate::resolve;
use crate::sys;
use crate::userptr;
use crate::util::zlex_norm;
use crate::vseat_abi as v;
use core::sync::atomic::Ordering;

// --- 基本常量（值与 C 侧由 sys::vseat_abi_ok() 逐项回比） ---
const PAGE_SIZE: usize = v::ZD_VSEAT_PAGE_SIZE as usize;
const ZD_MAX_PATH: usize = abi::ZD_MAX_PATH;
const INTERNAL_FD_MIN: i32 = abi::ZD_INTERNAL_FD_MIN;

const EPERM: i32 = v::EPERM as i32;
const ENOENT: i32 = v::ENOENT as i32;
const ESRCH: i32 = v::ESRCH as i32;
const EINTR: i32 = v::EINTR as i32;
const EIO: i32 = v::EIO as i32;
const ENXIO: i32 = v::ENXIO as i32;
const EBADF: i32 = v::EBADF as i32;
const EAGAIN: i32 = v::EAGAIN as i32;
const EFAULT: i32 = v::EFAULT as i32;
const EBUSY: i32 = v::EBUSY as i32;
const ENOTDIR: i32 = v::ENOTDIR as i32;
const EINVAL: i32 = v::EINVAL as i32;
const ENOTTY: i32 = v::ENOTTY as i32;
const ENAMETOOLONG: i32 = v::ENAMETOOLONG as i32;
const EOPNOTSUPP: i32 = v::EOPNOTSUPP as i32;

const O_RDONLY: i64 = v::O_RDONLY;
const O_RDWR: i64 = v::O_RDWR;
const O_NONBLOCK: i64 = v::O_NONBLOCK;
const O_DIRECTORY: i64 = v::O_DIRECTORY;
const O_CLOEXEC: i64 = v::O_CLOEXEC;
const AT_FDCWD: i64 = v::AT_FDCWD;

const TCGETS: u32 = v::TCGETS as u32;
const TCSETS: u32 = v::TCSETS as u32;
const TCSETSW: u32 = v::TCSETSW as u32;
const TCSETSF: u32 = v::TCSETSF as u32;
const TIOCGWINSZ: u32 = v::TIOCGWINSZ as u32;
const TIOCSWINSZ: u32 = v::TIOCSWINSZ as u32;
const TIOCGPGRP: u32 = v::TIOCGPGRP as u32;
const TIOCSPGRP: u32 = v::TIOCSPGRP as u32;
const TIOCGSID: u32 = v::TIOCGSID as u32;
const TIOCSCTTY: u32 = v::TIOCSCTTY as u32;
const TIOCGPTN: u32 = v::TIOCGPTN as u32;
const TIOCSPTLCK: u32 = v::TIOCSPTLCK as u32;
const FIONREAD: u32 = v::FIONREAD as u32;
const FIONBIO: u32 = v::FIONBIO as u32;
const FIOASYNC: u32 = v::FIOASYNC as u32;
const FIOCLEX: u32 = v::FIOCLEX as u32;
const FIONCLEX: u32 = v::FIONCLEX as u32;
const TCFLSH: u32 = v::TCFLSH as u32;
const TCSBRK: u32 = v::TCSBRK as u32;
const TCXONC: u32 = v::TCXONC as u32;

const SIGTTIN: i32 = v::SIGTTIN as i32;
const SIGTTOU: i32 = v::SIGTTOU as i32;
const SIGWINCH: i32 = v::SIGWINCH as i32;
const SIGSYS: i32 = v::SIGSYS as i32;

const PROT_READ: i64 = v::PROT_READ;
const PROT_WRITE: i64 = v::PROT_WRITE;
const MAP_SHARED: i64 = v::MAP_SHARED;
const MSG_DONTWAIT: i64 = v::MSG_DONTWAIT;
const CLOCK_MONOTONIC: i64 = v::CLOCK_MONOTONIC;

const POLLIN: i16 = v::POLLIN as i16;
const POLLPRI: i16 = v::POLLPRI as i16;
const POLLOUT: i16 = v::POLLOUT as i16;
const POLLERR: i16 = v::POLLERR as i16;
const POLLHUP: i16 = v::POLLHUP as i16;
const POLLRDNORM: i16 = v::POLLRDNORM as i16;
const POLLWRNORM: i16 = v::POLLWRNORM as i16;
const POLLRDHUP: i16 = v::POLLRDHUP as i16;
const ZD_EPOLLIN: u32 = v::ZD_EPOLLIN as u32;
const ZD_EPOLLPRI: u32 = v::ZD_EPOLLPRI as u32;
const ZD_EPOLLOUT: u32 = v::ZD_EPOLLOUT as u32;
const ZD_EPOLLERR: u32 = v::ZD_EPOLLERR as u32;
const ZD_EPOLLHUP: u32 = v::ZD_EPOLLHUP as u32;
const ZD_EPOLLRDHUP: u32 = v::ZD_EPOLLRDHUP as u32;

const MAX_POLL_FDS: i64 = v::ZD_VSEAT_MAX_POLL_FDS;
const MAX_EPOLL_ENTRIES: usize = v::ZD_VSEAT_MAX_EPOLL_ENTRIES as usize;
const READV_SCRATCH: usize = v::ZD_VSEAT_READV_SCRATCH as usize;

const S_IFMT: u32 = v::S_IFMT as u32;
const S_IFCHR: u32 = v::S_IFCHR as u32;
const S_IFSOCK: u32 = v::S_IFSOCK as u32;

const OFF_TERMIOS: usize = v::OFF_TERMIOS as usize;
const OFF_WINSIZE: usize = v::OFF_WINSIZE as usize;
const OFF_FG_PGID: usize = v::OFF_FG_PGID as usize;
const OFF_FLUSH_SEQ: usize = v::OFF_FLUSH_SEQ as usize;
const OFF_GUEST_PID: usize = v::OFF_GUEST_PID as usize;
const OFF_EOF_SEQ: usize = v::OFF_EOF_SEQ as usize;
const OFF_EOF_ACK: usize = v::OFF_EOF_ACK as usize;
const OFF_OUTPUT_FLUSH_SEQ: usize = v::OFF_OUTPUT_FLUSH_SEQ as usize;
const OFF_OUTPUT_FLUSH_ACK: usize = v::OFF_OUTPUT_FLUSH_ACK as usize;
const OFF_DRAIN_SEQ: usize = v::OFF_DRAIN_SEQ as usize;
const OFF_DRAIN_ACK: usize = v::OFF_DRAIN_ACK as usize;
const OFF_OUTPUT_FLOW: usize = v::OFF_OUTPUT_FLOW as usize;
const OFF_PENDING_LEN: usize = v::OFF_PENDING_LEN as usize;
const OFF_SEQ: usize = v::OFF_SEQ as usize;
const OFF_LOCK: usize = v::OFF_LOCK as usize;

/// 共享页 64 字节快照起点（`OFF_TERMIOS`）：覆盖 termios/winsize/fg_pgid。
const STATE_REL_WINSIZE: usize = OFF_WINSIZE - OFF_TERMIOS;
const STATE_REL_FG_PGID: usize = OFF_FG_PGID - OFF_TERMIOS;

const TERMIOS_OFF_LFLAG: usize = v::OFF_TERMIOS_LFLAG as usize;
const TERMIOS_OFF_CC: usize = v::OFF_TERMIOS_CC as usize;

const DIRENT_OFF_RECLEN: usize = v::OFF_DIRENT64_RECLEN as usize;
const DIRENT_OFF_NAME: usize = v::OFF_DIRENT64_NAME as usize;

const VSEAT_MAGIC: &[u8; 8] = b"ZDVSEAT1";

fn syscall_err(r: i64) -> i32 {
    if r < 0 && r >= -4096 {
        r as i32
    } else {
        0
    }
}

fn rd_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn rd_i32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn close_fd(fd: i64) {
    let _ = sys::gate6(v::NR_CLOSE, fd, 0, 0, 0, 0, 0);
}

fn munmap(addr: usize, len: usize) {
    if addr != 0 && len != 0 {
        let _ = sys::gate6(v::NR_MUNMAP, addr as i64, len as i64, 0, 0, 0, 0);
    }
}

// ===========================================================================
// 共享页读写（seqlock/CAS 协议）
// ===========================================================================

/// aarch64 `__NR_sched_yield`（仅经 gate6 调用，不走翻译门）。
const NR_SCHED_YIELD: i64 = 124;
/// 读者重试上限：写者持锁/写序列最多被抢占若干次，1024 次纯自旋在单核/低端机上会
/// 误判 -EIO；放大重试并周期性让出 CPU。
const SEAT_READ_RETRY: u32 = 16_384;
/// 写锁获取重试上限（含 owner 死亡恢复探测）。
const SEAT_LOCK_RETRY: u32 = 20_000;
/// 每隔多少次重试让出一次 CPU / 做一次 owner 存活探测。
const SEAT_YIELD_EVERY: u32 = 64;

fn seat_yield() {
    let _ = sys::gate6(NR_SCHED_YIELD, 0, 0, 0, 0, 0, 0);
}

/// 把 `pid` 写成十进制到 `dst`，返回写的字节数。
fn write_pid_digits(pid: u32, dst: &mut [u8]) -> usize {
    let mut tmp = [0u8; 10];
    let mut n = 0usize;
    let mut v = pid;
    loop {
        tmp[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 || n >= tmp.len() {
            break;
        }
    }
    for i in 0..n {
        dst[i] = tmp[n - 1 - i];
    }
    n
}

/// 锁 owner 是否仍存活：经 gate6 直接读宿主 `/proc/<pid>/stat`（gate 地址在 filter 的
/// ALLOW 区间，不会被再次 trap），状态 Z/X 或读取失败视为已死。
/// `pid <= 1` 保守视为存活（旧 0/1 锁值与 init 进程）。
fn owner_alive(pid: u32) -> bool {
    if pid <= 1 {
        return true;
    }
    let mut path = [0u8; 32];
    path[..6].copy_from_slice(b"/proc/");
    let d = write_pid_digits(pid, &mut path[6..]);
    let mut n = 6 + d;
    path[n..n + 5].copy_from_slice(b"/stat");
    n += 5;
    path[n] = 0;
    let fd = sys::gate6(
        v::NR_OPENAT,
        v::AT_FDCWD,
        path.as_ptr() as i64,
        0, // O_RDONLY
        0,
        0,
        0,
    );
    if fd < 0 {
        return false;
    }
    let mut buf = [0u8; 64];
    let r = sys::gate6(
        v::NR_READ,
        fd,
        buf.as_mut_ptr() as i64,
        buf.len() as i64,
        0,
        0,
        0,
    );
    let _ = sys::gate6(v::NR_CLOSE, fd, 0, 0, 0, 0, 0);
    if r <= 0 {
        return false;
    }
    let n = r as usize;
    // state 在最后一个 ')' 后的第一个非空格字符（comm 可能含空格/括号）。
    let mut close = n;
    while close > 0 {
        close -= 1;
        if buf[close] == b')' {
            break;
        }
    }
    let mut j = close + 1;
    while j < n && buf[j] == b' ' {
        j += 1;
    }
    !(j < n && (buf[j] == b'Z' || buf[j] == b'X'))
}

fn current_pid() -> u32 {
    sys::gate6(v::NR_GETPID, 0, 0, 0, 0, 0, 0) as u32
}

/// 取共享页写锁；锁值存 owner pid（0 = 空闲）。owner 进程已死（持锁时被 SIGKILL
/// 等）时强拆并把奇数 seq 补成偶数，避免当前会话的 seat 操作永久 -EBUSY/-EIO。
fn seat_lock(map: usize) -> Result<(), i32> {
    let me = current_pid().max(1);
    for iter in 0..SEAT_LOCK_RETRY {
        if sys::seat_map_cas_u32(map, OFF_LOCK, 0, me, Ordering::AcqRel, Ordering::Relaxed) {
            return Ok(());
        }
        if iter % SEAT_YIELD_EVERY == 0 {
            let cur = sys::seat_map_load_u32(map, OFF_LOCK, Ordering::Acquire);
            if cur != 0
                && cur != me
                && !owner_alive(cur)
                && sys::seat_map_cas_u32(map, OFF_LOCK, cur, me, Ordering::AcqRel, Ordering::Relaxed)
            {
                let s = sys::seat_map_load_u32(map, OFF_SEQ, Ordering::Acquire);
                if s & 1 != 0 {
                    sys::seat_map_store_u32(
                        map,
                        OFF_SEQ,
                        s.wrapping_add(1),
                        Ordering::Release,
                    );
                }
                return Ok(());
            }
        } else {
            sys::cpu_relax();
        }
        if (iter + 1) % SEAT_YIELD_EVERY == 0 {
            seat_yield();
        }
    }
    Err(-EBUSY)
}

fn seat_unlock(map: usize) {
    sys::seat_map_store_u32(map, OFF_LOCK, 0, Ordering::Release);
}

/// C `vseat_seat_read_state`（zd_sv.c:3145）：seqlock 读 64 字节状态快照。
fn seat_read_state(out: &mut [u8; 64]) -> i32 {
    let map = sys::vseat_map();
    if !sys::vseat_cfg() || !sys::vseat_active() || map == 0 {
        return -EIO;
    }
    for iter in 0..SEAT_READ_RETRY {
        let s1 = sys::seat_map_load_u32(map, OFF_SEQ, Ordering::Acquire);
        if s1 & 1 != 0 {
            sys::cpu_relax();
            if (iter + 1) % SEAT_YIELD_EVERY == 0 {
                seat_yield();
            }
            continue;
        }
        sys::seat_map_read_bytes(map, OFF_TERMIOS, out);
        sys::fence(Ordering::Acquire);
        let s2 = sys::seat_map_load_u32(map, OFF_SEQ, Ordering::Acquire);
        if s1 == s2 {
            return 0;
        }
        if (iter + 1) % SEAT_YIELD_EVERY == 0 {
            seat_yield();
        }
    }
    -EIO
}

/// C `vseat_seat_write_field`（zd_sv.c:3165）：锁内写字段 + seq 奇偶。
fn seat_write_field(off: usize, src: &[u8]) -> i32 {
    let map = sys::vseat_map();
    if !sys::vseat_cfg() || !sys::vseat_active() || map == 0 {
        return -EIO;
    }
    if off + src.len() > PAGE_SIZE {
        return -EINVAL;
    }
    if let Err(e) = seat_lock(map) {
        return e;
    }
    let s = sys::seat_map_load_u32(map, OFF_SEQ, Ordering::Relaxed);
    sys::seat_map_store_u32(map, OFF_SEQ, s.wrapping_add(1), Ordering::Relaxed);
    sys::fence(Ordering::Release);
    sys::seat_map_write_bytes(map, off, src);
    sys::fence(Ordering::Release);
    sys::seat_map_store_u32(map, OFF_SEQ, s.wrapping_add(2), Ordering::Release);
    seat_unlock(map);
    0
}

/// 锁内对 u32 字段做 +1 并返回新值（单事务 CAS 读改写）。
/// 用于 flush/drain/eof 这类「递增序号」字段：`seat_u32_get` + `seat_u32_set` 两次独立
/// 事务会在并发调用时读到同一旧值并写回同一新值，丢事件。
fn seat_bump_u32(off: usize) -> Result<u32, i32> {
    let map = sys::vseat_map();
    if !sys::vseat_cfg() || !sys::vseat_active() || map == 0 {
        return Err(-EIO);
    }
    if off + 4 > PAGE_SIZE {
        return Err(-EINVAL);
    }
    seat_lock(map)?;
    let old = sys::seat_map_load_u32(map, off, Ordering::Relaxed);
    let new = old.wrapping_add(1);
    let s = sys::seat_map_load_u32(map, OFF_SEQ, Ordering::Relaxed);
    sys::seat_map_store_u32(map, OFF_SEQ, s.wrapping_add(1), Ordering::Relaxed);
    sys::fence(Ordering::Release);
    sys::seat_map_store_u32(map, off, new, Ordering::Relaxed);
    sys::fence(Ordering::Release);
    sys::seat_map_store_u32(map, OFF_SEQ, s.wrapping_add(2), Ordering::Release);
    seat_unlock(map);
    Ok(new)
}

/// C `vseat_seat_read_field`（zd_sv.c:3349）：seqlock 读任意字段。
fn seat_read_field(off: usize, dst: &mut [u8]) -> i32 {
    let map = sys::vseat_map();
    if !sys::vseat_cfg() || !sys::vseat_active() || map == 0 {
        return -EIO;
    }
    if off + dst.len() > PAGE_SIZE {
        return -EINVAL;
    }
    for iter in 0..SEAT_READ_RETRY {
        let s1 = sys::seat_map_load_u32(map, OFF_SEQ, Ordering::Acquire);
        if s1 & 1 != 0 {
            sys::cpu_relax();
            if (iter + 1) % SEAT_YIELD_EVERY == 0 {
                seat_yield();
            }
            continue;
        }
        sys::seat_map_read_bytes(map, off, dst);
        sys::fence(Ordering::Acquire);
        let s2 = sys::seat_map_load_u32(map, OFF_SEQ, Ordering::Acquire);
        if s1 == s2 {
            return 0;
        }
        if (iter + 1) % SEAT_YIELD_EVERY == 0 {
            seat_yield();
        }
    }
    -EIO
}

/// C `vseat_seat_u32_get`（zd_sv.c:3373）。
fn seat_u32_get(off: usize) -> Result<u32, i32> {
    let mut raw = [0u8; 4];
    let rr = seat_read_field(off, &mut raw);
    if rr != 0 {
        return Err(rr);
    }
    Ok(u32::from_le_bytes(raw))
}

/// C `vseat_seat_u32_set`（zd_sv.c:3382）。
fn seat_u32_set(off: usize, val: u32) -> i32 {
    seat_write_field(off, &val.to_le_bytes())
}

/// C `vseat_seat_eof_raw`（zd_sv.c:3387）：读 (eof_seq, eof_ack) 原始对。
fn seat_eof_raw() -> Result<(u32, u32), i32> {
    let mut raw = [0u8; 8];
    let rr = seat_read_field(OFF_EOF_SEQ, &mut raw);
    if rr != 0 {
        return Err(if rr < 0 { rr } else { -EIO });
    }
    Ok((rd_u32(&raw, 0), rd_u32(&raw, 4)))
}

/// C `vseat_seat_shared_readable`（zd_sv.c:3399）：共享页显示可读输入。
fn seat_shared_readable() -> i32 {
    let pending = match seat_u32_get(OFF_PENDING_LEN) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if pending != 0 {
        return 1;
    }
    let (seq, ack) = match seat_eof_raw() {
        Ok(x) => x,
        Err(e) => return e,
    };
    if seq != ack {
        1
    } else {
        0
    }
}

/// C `vseat_monotonic_ms`（zd_sv.c:3516）。
fn monotonic_ms() -> i64 {
    let mut ts = abi::VseatTimespecL::default();
    let r = sys::gate6(
        v::NR_CLOCK_GETTIME,
        CLOCK_MONOTONIC,
        &mut ts as *mut abi::VseatTimespecL as i64,
        0,
        0,
        0,
        0,
    );
    if r != 0 {
        return -1;
    }
    ts.tv_sec * 1000 + ts.tv_nsec / 1_000_000
}

/// C `vseat_wait_ack`（zd_sv.c:3411）：等待 ack 字段追上 want，2ms 轮询至超时。
fn wait_ack(seq_off: usize, ack_off: usize, want: u32, timeout_ms: i32) -> i32 {
    let _ = seq_off;
    let mut deadline = monotonic_ms();
    if deadline < 0 {
        return -EIO;
    }
    deadline += timeout_ms as i64;
    loop {
        let ack = match seat_u32_get(ack_off) {
            Ok(x) => x,
            Err(e) => return e,
        };
        if ack == want {
            return 0;
        }
        let now = monotonic_ms();
        if now < 0 {
            return -EIO;
        }
        if now >= deadline {
            return -EIO;
        }
        let ts = abi::VseatTimespecL {
            tv_sec: 0,
            tv_nsec: 2 * 1_000_000,
        };
        let _ = sys::gate6(
            v::NR_NANOSLEEP,
            &ts as *const abi::VseatTimespecL as i64,
            0,
            0,
            0,
            0,
            0,
        );
    }
}

// ===========================================================================
// 进程/会话/信号辅助
// ===========================================================================

/// C `vseat_parse_pid_name`（zd_sv.c:3204）：纯数字名 → 非负整数；否则 -1。
pub fn parse_pid_name(name: &[u8]) -> i32 {
    if name.is_empty() || name[0] == 0 {
        return -1;
    }
    let mut val: i64 = 0;
    let mut digits = 0usize;
    for &c in name {
        if c == 0 {
            break;
        }
        if !c.is_ascii_digit() {
            return -1;
        }
        val = val * 10 + (c - b'0') as i64;
        digits += 1;
        if digits > 9 || val > 2_147_483_647 {
            return -1;
        }
    }
    if digits > 0 {
        val as i32
    } else {
        -1
    }
}

/// C `vseat_parse_proc_stat`（zd_sv.c:3218）：解析 `/proc/<pid>/stat` 的 pgrp/sid。
pub fn parse_proc_stat(buf: &[u8], n: usize, pgrp: &mut i32, sid: &mut i32) -> i32 {
    let n = if n > buf.len() { buf.len() } else { n };
    let mut end: i64 = -1;
    for i in 0..n {
        if buf[i] == b')' {
            end = i as i64;
        }
    }
    if end < 0 || (end as usize) + 2 >= n {
        return -1;
    }
    let mut i = end as usize + 2;
    while i < n && buf[i] != b' ' {
        i += 1;
    }
    let mut vals = [0i32; 3];
    for f in 0..3 {
        while i < n && buf[i] == b' ' {
            i += 1;
        }
        let mut val: i64 = 0;
        let mut any = false;
        while i < n && buf[i].is_ascii_digit() {
            val = val * 10 + (buf[i] - b'0') as i64;
            any = true;
            i += 1;
        }
        if !any || val > 2_147_483_647 {
            return -1;
        }
        vals[f] = val as i32;
    }
    *pgrp = vals[1];
    *sid = vals[2];
    0
}

/// C `vseat_make_pid_stat_rel`（zd_sv.c:3245）：`<pid>/stat\0` 写入缓冲。
pub fn make_pid_stat_rel(out: &mut [u8], pid: i32) -> i32 {
    if pid <= 0 {
        return -1;
    }
    let mut digits = [0u8; 16];
    let mut nd = 0usize;
    let mut val = pid as u32;
    while val > 0 && nd < 16 {
        digits[nd] = b'0' + (val % 10) as u8;
        val /= 10;
        nd += 1;
    }
    if val != 0 || nd + 6 > out.len() {
        return -1;
    }
    let mut k = 0usize;
    for i in (0..nd).rev() {
        out[k] = digits[i];
        k += 1;
    }
    out[k..k + 6].copy_from_slice(b"/stat\0");
    0
}

/// C `vseat_pgid_session_status`（zd_sv.c:3271）：0 不存在 / 1 本会话成员 /
/// 2 仅存在于会话外（或无法确认 → 调用方必须拒绝）。经 raw gate syscall 扫宿主 /proc。
fn pgid_session_status(pgid: i32) -> i32 {
    if pgid <= 1 {
        return 0;
    }
    let sid_l = sys::gate6(v::NR_GETSID, 0, 0, 0, 0, 0, 0);
    if sid_l <= 1 {
        return 2;
    }
    let want_sid = sid_l as i32;
    let dfd = sys::gate6(
        v::NR_OPENAT,
        AT_FDCWD,
        b"/proc\0".as_ptr() as i64,
        O_RDONLY | O_DIRECTORY | O_CLOEXEC,
        0,
        0,
        0,
    );
    if dfd < 0 {
        return 2;
    }
    let mut in_session = false;
    let mut other = false;
    let mut buf = sys::Aligned4096::new();
    'outer: loop {
        let n = sys::gate6(
            v::NR_GETDENTS64,
            dfd,
            buf.as_mut_ptr() as i64,
            buf.len() as i64,
            0,
            0,
            0,
        );
        if n < 0 {
            if n == -(EINTR as i64) {
                continue;
            }
            other = true;
            break;
        }
        if n == 0 {
            break;
        }
        let n = n as usize;
        let bytes = buf.as_slice();
        let mut off = 0usize;
        while off < n {
            let reclen = rd_u16(bytes, off + DIRENT_OFF_RECLEN) as usize;
            if reclen == 0 || off + reclen > n {
                break;
            }
            let name_end = if off + reclen <= bytes.len() {
                off + reclen
            } else {
                bytes.len()
            };
            let pid = parse_pid_name(&bytes[off + DIRENT_OFF_NAME..name_end]);
            if pid > 0 {
                let mut rel = [0u8; 32];
                if make_pid_stat_rel(&mut rel, pid) != 0 {
                    off += reclen;
                    continue;
                }
                let pfd = sys::gate6(
                    v::NR_OPENAT,
                    dfd,
                    rel.as_ptr() as i64,
                    O_RDONLY | O_CLOEXEC,
                    0,
                    0,
                    0,
                );
                if pfd >= 0 {
                    let mut sb = [0u8; 512];
                    let sr = sys::gate6(
                        v::NR_READ,
                        pfd,
                        sb.as_mut_ptr() as i64,
                        sb.len() as i64,
                        0,
                        0,
                        0,
                    );
                    close_fd(pfd);
                    if sr > 0 {
                        let mut pg = 0i32;
                        let mut sid = 0i32;
                        if parse_proc_stat(&sb, sr as usize, &mut pg, &mut sid) == 0
                            && pg == pgid
                        {
                            if sid == want_sid {
                                in_session = true;
                            } else {
                                other = true;
                            }
                        }
                    }
                }
            }
            off += reclen;
        }
        if in_session {
            break 'outer;
        }
    }
    close_fd(dfd);
    if in_session {
        return 1;
    }
    if other {
        return 2;
    }
    0
}

/// C `vseat_send_fg_signal`（zd_sv.c:3334）：向共享页 fg_pgid 发送信号。
fn send_fg_signal(sig: i32) -> i32 {
    let mut buf = [0u8; 64];
    let rr = seat_read_state(&mut buf);
    if rr != 0 {
        return rr;
    }
    let pgid = rd_i32(&buf, STATE_REL_FG_PGID);
    if pgid <= 1 {
        return 0;
    }
    let status = pgid_session_status(pgid);
    if status != 1 {
        return if status == 2 { -EPERM } else { -ESRCH };
    }
    let kr = sys::gate6(v::NR_KILL, -(pgid as i64), sig as i64, 0, 0, 0, 0);
    if kr < 0 {
        return kr as i32;
    }
    0
}

/// C `vseat_current_pgid`（zd_sv.c:3432）。
fn current_pgid() -> i32 {
    let pg = sys::gate6(v::NR_GETPGID, 0, 0, 0, 0, 0, 0);
    if pg > 0 {
        pg as i32
    } else {
        -1
    }
}

/// C `vseat_sig_ignored_or_blocked`（zd_sv.c:3439）：SIG_IGN 或本线程阻塞。
fn sig_ignored_or_blocked(sig: i32, uc: usize) -> bool {
    if sig <= 0 || sig > 64 {
        return false;
    }
    let acts = sys::guest_sigacts();
    if acts.get(sig as usize).handler == v::SIG_IGN as usize {
        return true;
    }
    if uc != 0 {
        let sm = sys::uc_sigmask_get(uc);
        if sm & (1u64 << (sig - 1)) != 0 {
            return true;
        }
    }
    false
}

/// C `vseat_check_bg_access`（zd_sv.c:3453）：0 允许；SIGTTIN 被忽略/阻塞 fail-closed；
/// 否则给本进程组发 SIGTTIN/SIGTTOU 并 -EINTR。
fn check_bg_access(st: &[u8; 64], writing: bool, uc: usize) -> i32 {
    let fg = rd_i32(st, STATE_REL_FG_PGID);
    if fg <= 1 {
        return 0;
    }
    let my = current_pgid();
    if my <= 1 || my == fg {
        return 0;
    }
    let sig = if writing { SIGTTOU } else { SIGTTIN };
    if sig_ignored_or_blocked(sig, uc) {
        return if writing { 0 } else { -EIO };
    }
    let _ = sys::gate6(v::NR_KILL, -(my as i64), sig as i64, 0, 0, 0, 0);
    -EINTR
}

/// C `vseat_seat_eof_pending`（zd_sv.c:3471）：消费一个空缓冲 VEOF 事件（ack+1）。
fn seat_eof_pending() -> i32 {
    let mut raw = [0u8; 8];
    let rr = seat_read_field(OFF_EOF_SEQ, &mut raw);
    if rr != 0 {
        return if rr < 0 { rr } else { -EIO };
    }
    let seq = rd_u32(&raw, 0);
    let ack = rd_u32(&raw, 4);
    if seq == ack {
        return 0;
    }
    let next = ack.wrapping_add(1);
    let rr = seat_write_field(OFF_EOF_ACK, &next.to_le_bytes());
    if rr != 0 {
        return if rr < 0 { rr } else { -EIO };
    }
    1
}

// ===========================================================================
// poll/recv/ioctl 辅助
// ===========================================================================

/// C `vseat_poll_readable`（zd_sv.c:3500）：1 可读 / 0 超时 / 负 errno。
fn poll_readable(fd: i32, timeout_ms: i32) -> i32 {
    let mut p = abi::VseatPollfd {
        fd,
        events: 1,
        revents: 0,
    };
    let tmo = if timeout_ms < 0 { 0 } else { timeout_ms };
    let ts = abi::VseatTimespecL {
        tv_sec: (tmo / 1000) as i64,
        tv_nsec: ((tmo % 1000) as i64) * 1_000_000,
    };
    let r = sys::gate6(
        v::NR_PPOLL,
        &mut p as *mut abi::VseatPollfd as i64,
        1,
        &ts as *const abi::VseatTimespecL as i64,
        0,
        0,
        0,
    );
    if r < 0 {
        return r as i32;
    }
    if r > 0 {
        1
    } else {
        0
    }
}

/// C `vseat_recv_nonblock`（zd_sv.c:3527）：向 guest 地址 `addr` 非阻塞收数。
fn recv_nonblock(fd: i32, addr: usize, count: usize) -> i64 {
    let r = sys::gate6(
        v::NR_RECVFROM,
        fd as i64,
        addr as i64,
        count as i64,
        MSG_DONTWAIT,
        0,
        0,
    );
    if r == -(EAGAIN as i64) || r == -(v::EWOULDBLOCK) {
        return -(EAGAIN as i64);
    }
    r
}

/// C `vseat_wait_recv_until`（zd_sv.c:3539）：等待一次非阻塞 recv 至绝对单调截止。
fn wait_recv_until(
    fd: i32,
    addr: usize,
    count: usize,
    deadline_ms: i64,
    timed_out: &mut i32,
) -> i64 {
    *timed_out = 0;
    loop {
        let now = monotonic_ms();
        if now < 0 {
            return -(EIO as i64);
        }
        let rem = deadline_ms - now;
        if rem <= 0 {
            *timed_out = 1;
            return -(EAGAIN as i64);
        }
        let slice = if rem > 1000 { 1000 } else { rem as i32 };
        let pr = poll_readable(fd, slice);
        if pr < 0 {
            return pr as i64;
        }
        if pr == 0 {
            continue;
        }
        let r = recv_nonblock(fd, addr, count);
        if r == -(EAGAIN as i64) {
            continue;
        }
        return r;
    }
}

/// C `vseat_fd_nonblock`（zd_sv.c:3604）。
fn fd_nonblock(fd: i32) -> bool {
    let fl = sys::gate6(v::NR_FCNTL, fd as i64, v::F_GETFL, 0, 0, 0, 0);
    fl >= 0 && (fl & O_NONBLOCK) != 0
}

/// C `vseat_tiocin_q`（zd_sv.c:3613）：内核接收队列 + 共享页 pending + 未消费 VEOF。
fn tiocin_q(fd: i32, arg: usize) -> i64 {
    if arg == 0 {
        return -(EFAULT as i64);
    }
    let mut avail: i32 = 0;
    let r = sys::gate6(
        v::NR_IOCTL,
        fd as i64,
        FIONREAD as i64,
        &mut avail as *mut i32 as i64,
        0,
        0,
        0,
    );
    if r < 0 {
        return r;
    }
    if avail < 0 {
        avail = 0;
    }
    let pending = match seat_u32_get(OFF_PENDING_LEN) {
        Ok(x) => x,
        Err(e) => return e as i64,
    };
    let (seq, ack) = match seat_eof_raw() {
        Ok(x) => x,
        Err(e) => return e as i64,
    };
    let total = avail as u64 + pending as u64 + if seq != ack { 1 } else { 0 };
    let out: i32 = if total > 0x7fff_ffff {
        0x7fff_ffff
    } else {
        total as i32
    };
    if userptr::user_write(arg, &out.to_le_bytes()) != 0 {
        return -(EFAULT as i64);
    }
    0
}

/// C `vseat_discard_guest_input`（zd_sv.c:3635）。
fn discard_guest_input(fd: i32) -> i64 {
    let mut tmp = [0u8; 512];
    loop {
        let r = sys::gate6(
            v::NR_RECVFROM,
            fd as i64,
            tmp.as_mut_ptr() as i64,
            tmp.len() as i64,
            MSG_DONTWAIT,
            0,
            0,
        );
        if r > 0 {
            continue;
        }
        if r == 0 {
            return 0;
        }
        if r == -(EAGAIN as i64) || r == -(v::EWOULDBLOCK) || r == -(EINTR as i64) {
            return 0;
        }
        return r;
    }
}

/// C `vseat_epoll_to_poll`（zd_sv.c:3648）。
pub fn epoll_to_poll(ev: u32) -> i16 {
    let mut p: i16 = 0;
    if ev & ZD_EPOLLIN != 0 {
        p |= POLLIN;
    }
    if ev & ZD_EPOLLPRI != 0 {
        p |= POLLPRI;
    }
    if ev & ZD_EPOLLOUT != 0 {
        p |= POLLOUT;
    }
    if ev & ZD_EPOLLRDHUP != 0 {
        p |= POLLRDHUP;
    }
    p
}

/// C `vseat_poll_to_epoll`（zd_sv.c:3658）。
pub fn poll_to_epoll(revents: i16, want: u32) -> u32 {
    let mut ev: u32 = 0;
    if (revents & (POLLIN | POLLRDNORM)) != 0 && (want & ZD_EPOLLIN) != 0 {
        ev |= ZD_EPOLLIN;
    }
    if (revents & POLLPRI) != 0 && (want & ZD_EPOLLPRI) != 0 {
        ev |= ZD_EPOLLPRI;
    }
    if (revents & (POLLOUT | POLLWRNORM)) != 0 && (want & ZD_EPOLLOUT) != 0 {
        ev |= ZD_EPOLLOUT;
    }
    if (revents & POLLERR) != 0 {
        ev |= ZD_EPOLLERR;
    }
    if (revents & POLLHUP) != 0 {
        ev |= ZD_EPOLLHUP;
    }
    if (revents & (POLLRDHUP | POLLHUP)) != 0 && (want & ZD_EPOLLRDHUP) != 0 {
        ev |= ZD_EPOLLRDHUP;
    }
    ev
}

// ===========================================================================
// ppoll / epoll 合成可读
// ===========================================================================

/// C `vseat_handle_ppoll_syscall`（zd_sv.c:3674）。
pub fn handle_ppoll_syscall(
    fds_u: i64,
    nfds_l: i64,
    tmo_u: i64,
    sig_u: i64,
    sigsize: i64,
    handled: &mut i32,
) -> i64 {
    *handled = 0;
    if !sys::vseat_cfg() {
        return 0;
    }
    if nfds_l <= 0 || nfds_l > MAX_POLL_FDS {
        return 0;
    }
    let nfds = nfds_l as usize;
    let bytes = nfds * 8;
    let map_len = (bytes + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
    let mut map = match sys::anon_map(map_len) {
        Ok(m) => m,
        Err(_) => return 0,
    };
    if userptr::user_read(map.as_mut_slice(), fds_u as usize, bytes) != 0 {
        return 0;
    }
    let mut have_seat = false;
    let mut want_shared = false;
    {
        let arr = map.as_mut_slice();
        for i in 0..nfds {
            let o = i * 8;
            wr_pfd_revents(arr, o, 0);
            let fd = rd_i32(arr, o);
            let events = rd_u16(arr, o + 4) as i16;
            if fd >= 0 && fd_is_seat(fd) != 0 {
                have_seat = true;
                if events & (POLLIN | POLLRDNORM) != 0 {
                    want_shared = true;
                }
            }
        }
    }
    if !have_seat {
        return 0;
    }
    *handled = 1;
    if !sys::vseat_active() || sys::vseat_failed() {
        return -(EIO as i64);
    }
    let mut deadline: i64 = -1;
    if tmo_u != 0 {
        let mut tspec = abi::VseatTimespecL::default();
        if userptr::user_read(
            sys::bytes_mut_of(&mut tspec),
            tmo_u as usize,
            core::mem::size_of::<abi::VseatTimespecL>(),
        ) != 0
        {
            return -(EFAULT as i64);
        }
        if tspec.tv_sec < 0 || tspec.tv_nsec < 0 || tspec.tv_nsec >= 1_000_000_000 {
            return -(EINVAL as i64);
        }
        let now = monotonic_ms();
        if now < 0 {
            return -(EIO as i64);
        }
        let sec = if tspec.tv_sec > 1_000_000_000 {
            1_000_000_000
        } else {
            tspec.tv_sec
        };
        let ms = sec * 1000 + (tspec.tv_nsec + 999_999) / 1_000_000;
        deadline = now + ms;
    }
    let mut setv: u64 = 0;
    let mut use_sig = false;
    if sig_u != 0 {
        if sigsize != 8 {
            return -(EINVAL as i64);
        }
        if userptr::user_read(
            sys::bytes_mut_of(&mut setv),
            sig_u as usize,
            core::mem::size_of::<u64>(),
        ) != 0
        {
            return -(EFAULT as i64);
        }
        setv &= !(1u64 << (SIGSYS - 1));
        use_sig = true;
    }
    let mut res: i64;
    loop {
        let mut shared = 0;
        if want_shared {
            shared = seat_shared_readable();
            if shared < 0 {
                res = shared as i64;
                break;
            }
        }
        let now = monotonic_ms();
        if now < 0 {
            res = -(EIO as i64);
            break;
        }
        let slice: i32;
        if deadline < 0 {
            slice = if shared > 0 { 0 } else { 10 };
        } else {
            let rem = deadline - now;
            if rem <= 0 {
                slice = 0;
            } else if shared > 0 {
                slice = 0;
            } else {
                slice = if rem > 10 { 10 } else { rem as i32 };
            }
        }
        {
            let arr = map.as_mut_slice();
            for i in 0..nfds {
                wr_pfd_revents(arr, i * 8, 0);
            }
        }
        let st = abi::VseatTimespecL {
            tv_sec: (slice / 1000) as i64,
            tv_nsec: ((slice % 1000) as i64) * 1_000_000,
        };
        let setv_ptr = if use_sig {
            &setv as *const u64 as i64
        } else {
            0
        };
        let kr = sys::gate6(
            v::NR_PPOLL,
            map.addr() as i64,
            nfds_l,
            &st as *const abi::VseatTimespecL as i64,
            setv_ptr,
            if use_sig { 8 } else { 0 },
            0,
        );
        if kr < 0 {
            res = kr;
            break;
        }
        let mut ready: i64 = 0;
        {
            let arr = map.as_mut_slice();
            for i in 0..nfds {
                let o = i * 8;
                let fd = rd_i32(arr, o);
                let events = rd_u16(arr, o + 4) as i16;
                if fd >= 0
                    && fd_is_seat(fd) != 0
                    && (events & (POLLIN | POLLRDNORM)) != 0
                {
                    if shared > 0 {
                        let rev = rd_u16(arr, o + 6) as i16;
                        wr_pfd_revents(arr, o, rev | POLLIN);
                    }
                    let rev = rd_u16(arr, o + 6) as i16;
                    if rev & (POLLHUP | POLLERR) != 0 {
                        wr_pfd_revents(arr, o, rev | POLLIN);
                    }
                }
                if rd_u16(arr, o + 6) != 0 {
                    ready += 1;
                }
            }
        }
        if ready > 0 {
            res = ready;
            break;
        }
        let after = monotonic_ms();
        if after < 0 {
            res = -(EIO as i64);
            break;
        }
        if deadline >= 0 && after >= deadline {
            res = 0;
            break;
        }
    }
    if res >= 0 {
        // 只回写 nfds*sizeof(pollfd) 字节（C `zdsv_user_write(fds_u, arr, bytes)`）；
        // 不得写整个 mmap 页（会越界覆盖 guest 栈并 EFAULT）。
        if userptr::user_write(fds_u as usize, &map.as_slice()[..bytes]) != 0 {
            res = -(EFAULT as i64);
        }
    }
    res
}

fn wr_pfd_revents(b: &mut [u8], o: usize, val: i16) {
    b[o + 6..o + 8].copy_from_slice(&(val as u16).to_le_bytes());
}

// ===========================================================================
// epoll fdinfo 解析
// ===========================================================================

#[derive(Clone, Copy, Default)]
struct EpollEntry {
    fd: i32,
    events: u32,
    data: u64,
}

/// C `vseat_epoll_read_fdinfo`（zd_sv.c:3814）：从 `/proc/self/fdinfo/<epfd>` 解析
/// `tfd:` / `events:` / `data:`。返回 0 成功（至少一项），-1 失败。
fn epoll_read_fdinfo(epfd: i32, ents: &mut [EpollEntry], count: &mut i32) -> i32 {
    *count = 0;
    if epfd < 0 {
        return -1;
    }
    let mut path = [0u8; 48];
    let pfx = b"/proc/self/fdinfo/";
    let mut o = 0usize;
    path[..pfx.len()].copy_from_slice(pfx);
    o += pfx.len();
    let mut digits = [0u8; 16];
    let mut nd = 0usize;
    let mut val = epfd as u32;
    loop {
        digits[nd] = b'0' + (val % 10) as u8;
        nd += 1;
        val /= 10;
        if val == 0 || nd >= 16 {
            break;
        }
    }
    while nd > 0 {
        nd -= 1;
        path[o] = digits[nd];
        o += 1;
    }
    path[o] = 0;
    let fd = sys::gate6(
        v::NR_OPENAT,
        AT_FDCWD,
        path.as_ptr() as i64,
        O_RDONLY | O_CLOEXEC,
        0,
        0,
        0,
    );
    if fd < 0 {
        return -1;
    }
    let mut map = match sys::anon_map(PAGE_SIZE) {
        Ok(m) => m,
        Err(_) => {
            close_fd(fd);
            return -1;
        }
    };
    let mut off = 0usize;
    loop {
        if off >= PAGE_SIZE - 1 {
            break;
        }
        let n = sys::gate6(
            v::NR_READ,
            fd,
            map.addr() as i64 + off as i64,
            (PAGE_SIZE - 1 - off) as i64,
            0,
            0,
            0,
        );
        if n < 0 {
            if n == -(EINTR as i64) {
                continue;
            }
            break;
        }
        if n == 0 {
            break;
        }
        off += n as usize;
    }
    close_fd(fd);
    let cap = ents.len();
    let buf = map.as_mut_slice();
    buf[off] = 0;
    let mut found = 0usize;
    let mut p = 0usize;
    while p < buf.len() && buf[p] != 0 && found < cap {
        let mut line_end = p;
        while line_end < buf.len() && buf[line_end] != 0 && buf[line_end] != b'\n' {
            line_end += 1;
        }
        // Locate "tfd:" within this line.
        let mut q = p;
        while q + 4 <= line_end
            && !(buf[q] == b't' && buf[q + 1] == b'f' && buf[q + 2] == b'd' && buf[q + 3] == b':')
        {
            q += 1;
        }
        if q + 4 <= line_end {
            q += 4;
            while q < line_end && buf[q] == b' ' {
                q += 1;
            }
            let mut tfd: i32 = 0;
            let mut any = false;
            while q < line_end && buf[q].is_ascii_digit() {
                tfd = tfd.wrapping_mul(10).wrapping_add((buf[q] - b'0') as i32);
                any = true;
                q += 1;
            }
            let mut evp = q;
            while evp + 7 <= line_end
                && !(buf[evp] == b'e'
                    && buf[evp + 1] == b'v'
                    && buf[evp + 2] == b'e'
                    && buf[evp + 3] == b'n'
                    && buf[evp + 4] == b't'
                    && buf[evp + 5] == b's'
                    && buf[evp + 6] == b':')
            {
                evp += 1;
            }
            if any && evp + 7 <= line_end {
                evp += 7;
                while evp < line_end && buf[evp] == b' ' {
                    evp += 1;
                }
                let mut ev: u32 = 0;
                let mut evany = false;
                while evp < line_end {
                    let c = buf[evp];
                    let d: u32;
                    if c.is_ascii_digit() {
                        d = (c - b'0') as u32;
                    } else if (b'a'..=b'f').contains(&c) {
                        d = (c - b'a' + 10) as u32;
                    } else if (b'A'..=b'F').contains(&c) {
                        d = (c - b'A' + 10) as u32;
                    } else {
                        break;
                    }
                    ev = (ev << 4) | d;
                    evany = true;
                    evp += 1;
                }
                let mut dp = evp;
                while dp + 5 <= line_end
                    && !(buf[dp] == b'd'
                        && buf[dp + 1] == b'a'
                        && buf[dp + 2] == b't'
                        && buf[dp + 3] == b'a'
                        && buf[dp + 4] == b':')
                {
                    dp += 1;
                }
                if evany && dp + 5 <= line_end {
                    dp += 5;
                    while dp < line_end && buf[dp] == b' ' {
                        dp += 1;
                    }
                    let mut data: u64 = 0;
                    let mut dany = false;
                    while dp < line_end {
                        let c = buf[dp];
                        let d: u64;
                        if c.is_ascii_digit() {
                            d = (c - b'0') as u64;
                        } else if (b'a'..=b'f').contains(&c) {
                            d = (c - b'a' + 10) as u64;
                        } else if (b'A'..=b'F').contains(&c) {
                            d = (c - b'A' + 10) as u64;
                        } else {
                            break;
                        }
                        data = (data << 4) | d;
                        dany = true;
                        dp += 1;
                    }
                    if dany {
                        ents[found] = EpollEntry {
                            fd: tfd,
                            events: ev,
                            data,
                        };
                        found += 1;
                    }
                }
            }
        }
        if line_end >= buf.len() || buf[line_end] == 0 {
            break;
        }
        p = line_end + 1;
    }
    *count = found as i32;
    if found > 0 {
        0
    } else {
        -1
    }
}

/// C `vseat_handle_epoll_syscall`（zd_sv.c:3933）。
#[allow(clippy::too_many_arguments)]
pub fn handle_epoll_syscall(
    epfd_l: i64,
    events_u: i64,
    maxevents_l: i64,
    timeout_arg: i64,
    sig_u: i64,
    sigsize: i64,
    is_pwait2: bool,
    handled: &mut i32,
) -> i64 {
    *handled = 0;
    if !sys::vseat_cfg() {
        return 0;
    }
    let epfd = epfd_l as i32;
    if epfd < 0 || sys::is_internal_fd(epfd) {
        return 0;
    }
    let mut ents = [EpollEntry::default(); MAX_EPOLL_ENTRIES];
    let mut nent: i32 = 0;
    if epoll_read_fdinfo(epfd, &mut ents, &mut nent) != 0 {
        return 0;
    }
    let nent = nent as usize;
    let mut have_seat = false;
    let mut any_seat_in = false;
    for i in 0..nent {
        if ents[i].fd >= 0 && fd_is_seat(ents[i].fd) != 0 {
            have_seat = true;
            if ents[i].events & ZD_EPOLLIN != 0 {
                any_seat_in = true;
            }
        }
    }
    if !have_seat {
        return 0;
    }
    *handled = 1;
    if !sys::vseat_active() || sys::vseat_failed() {
        return -(EIO as i64);
    }
    if maxevents_l <= 0 {
        return -(EINVAL as i64);
    }
    let maxevents = if maxevents_l > 1_000_000 {
        1_000_000usize
    } else {
        maxevents_l as usize
    };
    if events_u == 0 {
        return -(EFAULT as i64);
    }
    let mut deadline: i64 = -1;
    if is_pwait2 {
        if timeout_arg != 0 {
            let mut ts = abi::VseatTimespecL::default();
            if userptr::user_read(
                sys::bytes_mut_of(&mut ts),
                timeout_arg as usize,
                core::mem::size_of::<abi::VseatTimespecL>(),
            ) != 0
            {
                return -(EFAULT as i64);
            }
            if ts.tv_sec < 0 || ts.tv_nsec < 0 || ts.tv_nsec >= 1_000_000_000 {
                return -(EINVAL as i64);
            }
            let now = monotonic_ms();
            if now < 0 {
                return -(EIO as i64);
            }
            let sec = if ts.tv_sec > 1_000_000_000 {
                1_000_000_000
            } else {
                ts.tv_sec
            };
            deadline = now + sec * 1000 + (ts.tv_nsec + 999_999) / 1_000_000;
        }
    } else {
        let tms = timeout_arg as i32;
        if tms >= 0 {
            let now = monotonic_ms();
            if now < 0 {
                return -(EIO as i64);
            }
            deadline = now + tms as i64;
        }
    }
    let mut setv: u64 = 0;
    let mut use_sig = false;
    if sig_u != 0 {
        if sigsize != 8 {
            return -(EINVAL as i64);
        }
        if userptr::user_read(
            sys::bytes_mut_of(&mut setv),
            sig_u as usize,
            core::mem::size_of::<u64>(),
        ) != 0
        {
            return -(EFAULT as i64);
        }
        setv &= !(1u64 << (SIGSYS - 1));
        use_sig = true;
    }
    let mut pfds = [abi::VseatPollfd::default(); MAX_EPOLL_ENTRIES];
    for i in 0..nent {
        let fd = ents[i].fd;
        let events = if fd >= 0 && fd_is_seat(fd) != 0 {
            let mut e = epoll_to_poll(ents[i].events);
            if ents[i].events & ZD_EPOLLIN != 0 {
                e |= POLLIN | POLLRDNORM;
            }
            e |= POLLHUP | POLLERR;
            e
        } else {
            epoll_to_poll(ents[i].events)
        };
        pfds[i] = abi::VseatPollfd {
            fd,
            events,
            revents: 0,
        };
    }
    let mut res: i64;
    loop {
        let mut shared = 0;
        if any_seat_in {
            shared = seat_shared_readable();
            if shared < 0 {
                res = shared as i64;
                break;
            }
        }
        let now = monotonic_ms();
        if now < 0 {
            res = -(EIO as i64);
            break;
        }
        let slice: i32;
        if deadline < 0 {
            slice = if shared > 0 { 0 } else { 10 };
        } else {
            let rem = deadline - now;
            if rem <= 0 {
                slice = 0;
            } else if shared > 0 {
                slice = 0;
            } else {
                slice = if rem > 10 { 10 } else { rem as i32 };
            }
        }
        for i in 0..nent {
            pfds[i].revents = 0;
        }
        let st = abi::VseatTimespecL {
            tv_sec: (slice / 1000) as i64,
            tv_nsec: ((slice % 1000) as i64) * 1_000_000,
        };
        let setv_ptr = if use_sig {
            &setv as *const u64 as i64
        } else {
            0
        };
        let kr = sys::gate6(
            v::NR_PPOLL,
            pfds.as_mut_ptr() as i64,
            nent as i64,
            &st as *const abi::VseatTimespecL as i64,
            setv_ptr,
            if use_sig { 8 } else { 0 },
            0,
        );
        if kr < 0 {
            res = kr;
            break;
        }
        let mut ready: i64 = 0;
        for i in 0..nent {
            if pfds[i].fd >= 0
                && fd_is_seat(pfds[i].fd) != 0
                && (ents[i].events & ZD_EPOLLIN) != 0
            {
                if shared > 0 {
                    pfds[i].revents |= POLLIN;
                }
                if pfds[i].revents & (POLLHUP | POLLERR) != 0 {
                    pfds[i].revents |= POLLIN;
                }
            }
            if pfds[i].revents != 0 {
                ready += 1;
            }
        }
        if ready > 0 {
            res = ready;
            break;
        }
        let after = monotonic_ms();
        if after < 0 {
            res = -(EIO as i64);
            break;
        }
        if deadline >= 0 && after >= deadline {
            res = 0;
            break;
        }
    }
    if res > 0 {
        let cap = if maxevents < MAX_EPOLL_ENTRIES {
            maxevents
        } else {
            MAX_EPOLL_ENTRIES
        };
        let mut out = [abi::VseatEpollEvent::default(); MAX_EPOLL_ENTRIES];
        let mut cnt = 0usize;
        for i in 0..nent {
            if cnt >= cap {
                break;
            }
            if pfds[i].revents == 0 {
                continue;
            }
            let ev = poll_to_epoll(pfds[i].revents, ents[i].events);
            if ev == 0 {
                continue;
            }
            out[cnt] = abi::VseatEpollEvent {
                events: ev,
                pad: 0,
                data: ents[i].data,
            };
            cnt += 1;
        }
        if cnt > 0 {
            let nbytes = cnt * core::mem::size_of::<abi::VseatEpollEvent>();
            if userptr::user_write(events_u as usize, &sys::bytes_of(&out)[..nbytes]) != 0 {
                res = -(EFAULT as i64);
            } else {
                res = cnt as i64;
            }
        } else {
            res = 0;
        }
    } else if res == 0 {
        res = 0;
    }
    res
}

// ===========================================================================
// read / write（含 canonical / VMIN / VTIME / VEOF）
// ===========================================================================

/// C `vseat_read_core`（zd_sv.c:4078）。`buf_addr` 为 guest 缓冲地址。
pub fn read_core(fd: i32, buf_addr: usize, count: usize, uc: usize) -> i64 {
    let mut st = [0u8; 64];
    let rr = seat_read_state(&mut st);
    if rr != 0 {
        return rr as i64;
    }
    let jc = check_bg_access(&st, false, uc);
    if jc != 0 {
        return jc as i64;
    }
    if count == 0 {
        return 0;
    }
    let mut ep = seat_eof_pending();
    if ep < 0 {
        return ep as i64;
    }
    if ep > 0 {
        return 0;
    }
    let nonblock = fd_nonblock(fd);
    let lflag = rd_u32(&st, TERMIOS_OFF_LFLAG);
    if lflag & (v::ICANON as u32) != 0 {
        if nonblock {
            let r = recv_nonblock(fd, buf_addr, count);
            if r == -(EAGAIN as i64) {
                return -(EAGAIN as i64);
            }
            return r;
        }
        // Canonical reads wait for either socket data or a host-published
        // empty-buffer VEOF event (shared seq/ack).
        loop {
            ep = seat_eof_pending();
            if ep < 0 {
                return ep as i64;
            }
            if ep > 0 {
                return 0;
            }
            let pr = poll_readable(fd, 50);
            if pr < 0 {
                return pr as i64;
            }
            if pr == 0 {
                continue;
            }
            ep = seat_eof_pending();
            if ep < 0 {
                return ep as i64;
            }
            if ep > 0 {
                return 0;
            }
            let r = recv_nonblock(fd, buf_addr, count);
            if r == -(EAGAIN as i64) {
                continue;
            }
            return r;
        }
    }
    let vmin = st[TERMIOS_OFF_CC + v::VMIN as usize];
    let vtime = st[TERMIOS_OFF_CC + v::VTIME as usize];
    if nonblock {
        let r = recv_nonblock(fd, buf_addr, count);
        if r == -(EAGAIN as i64) {
            return -(EAGAIN as i64);
        }
        return r;
    }
    if vmin == 0 && vtime == 0 {
        let r = recv_nonblock(fd, buf_addr, count);
        if r == -(EAGAIN as i64) {
            return 0;
        }
        return r;
    }
    if vmin == 0 {
        let now = monotonic_ms();
        if now < 0 {
            return -(EIO as i64);
        }
        let mut timed_out = 0;
        let r = wait_recv_until(
            fd,
            buf_addr,
            count,
            now + (vtime as i64) * 100,
            &mut timed_out,
        );
        if r == -(EAGAIN as i64) && timed_out != 0 {
            return 0;
        }
        return r;
    }
    let target = if count < vmin as usize {
        count
    } else {
        vmin as usize
    };
    if target == 0 {
        return 0;
    }
    if vtime == 0 {
        let mut got = 0usize;
        while got < target {
            let r = sys::gate6(
                v::NR_READ,
                fd as i64,
                (buf_addr + got) as i64,
                (count - got) as i64,
                0,
                0,
                0,
            );
            if r < 0 {
                return if got != 0 { got as i64 } else { r };
            }
            if r == 0 {
                return got as i64;
            }
            got += r as usize;
        }
        return got as i64;
    }
    // VMIN > 0 && VTIME > 0: timer starts only after the first byte arrives.
    let first = sys::gate6(
        v::NR_READ,
        fd as i64,
        buf_addr as i64,
        count as i64,
        0,
        0,
        0,
    );
    if first <= 0 {
        return first;
    }
    let mut got = first as usize;
    while got < target {
        let now = monotonic_ms();
        if now < 0 {
            return if got != 0 { got as i64 } else { -(EIO as i64) };
        }
        let mut timed_out = 0;
        let r = wait_recv_until(
            fd,
            buf_addr + got,
            count - got,
            now + (vtime as i64) * 100,
            &mut timed_out,
        );
        if r == -(EAGAIN as i64) && timed_out != 0 {
            break;
        }
        if r < 0 {
            return if got != 0 { got as i64 } else { r };
        }
        if r == 0 {
            break;
        }
        got += r as usize;
    }
    got as i64
}

fn read_iov(uvec: usize, i: usize) -> Option<(usize, usize)> {
    let mut raw = [0u8; 16];
    if userptr::user_read(&mut raw, uvec + i * 16, 16) != 0 {
        return None;
    }
    let base = usize::from_le_bytes([
        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
    ]);
    let len = usize::from_le_bytes([
        raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
    ]);
    Some((base, len))
}

/// C `vseat_handle_read`（zd_sv.c:4185）。
pub fn handle_read(
    fd: i32,
    buf_addr: usize,
    count: usize,
    uc: usize,
    is_readv: bool,
    a3: i64,
) -> i64 {
    if !sys::vseat_cfg() || fd_is_seat(fd) == 0 {
        if is_readv {
            return sys::gate6(
                v::NR_READV,
                fd as i64,
                buf_addr as i64,
                a3,
                0,
                0,
                0,
            );
        }
        return sys::gate6(
            v::NR_READ,
            fd as i64,
            buf_addr as i64,
            count as i64,
            0,
            0,
            0,
        );
    }
    if !sys::vseat_active() || sys::vseat_failed() {
        return -(EIO as i64);
    }
    if !is_readv {
        return read_core(fd, buf_addr, count, uc);
    }
    if a3 <= 0 || a3 > 1024 {
        return -(EINVAL as i64);
    }
    let uvec = buf_addr;
    if a3 == 1 {
        let (base, len) = match read_iov(uvec, 0) {
            Some(x) => x,
            None => return -(EFAULT as i64),
        };
        return read_core(fd, base, len, uc);
    }
    let mut total = 0usize;
    for i in 0..(a3 as usize) {
        let (_, len) = match read_iov(uvec, i) {
            Some(x) => x,
            None => return -(EFAULT as i64),
        };
        if len >= READV_SCRATCH - total {
            total = READV_SCRATCH;
        } else {
            total += len;
        }
    }
    if total == 0 {
        return read_core(fd, 0, 0, uc);
    }
    let scratch = match sys::anon_map(READV_SCRATCH) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let n = read_core(fd, scratch.addr(), total, uc);
    if n <= 0 {
        return n;
    }
    let mut remaining = n as usize;
    let mut off = 0usize;
    let mut ret = n;
    for i in 0..(a3 as usize) {
        if remaining == 0 {
            break;
        }
        let (base, len) = match read_iov(uvec, i) {
            Some(x) => x,
            None => {
                ret = -(EFAULT as i64);
                break;
            }
        };
        let take = if len < remaining { len } else { remaining };
        if take != 0 {
            let s = &scratch.as_slice()[off..off + take];
            if userptr::user_write(base, s) != 0 {
                ret = -(EFAULT as i64);
                break;
            }
        }
        off += take;
        remaining -= take;
    }
    ret
}

/// C `vseat_handle_write`（zd_sv.c:4251）。
pub fn handle_write(
    fd: i32,
    buf_addr: usize,
    count: usize,
    uc: usize,
    is_writev: bool,
    a3: i64,
) -> i64 {
    if !sys::vseat_cfg() || fd_is_seat(fd) == 0 {
        if is_writev {
            return sys::gate6(
                v::NR_WRITEV,
                fd as i64,
                buf_addr as i64,
                a3,
                0,
                0,
                0,
            );
        }
        return sys::gate6(
            v::NR_WRITE,
            fd as i64,
            buf_addr as i64,
            count as i64,
            0,
            0,
            0,
        );
    }
    if !sys::vseat_active() || sys::vseat_failed() {
        return -(EIO as i64);
    }
    let mut st = [0u8; 64];
    let rr = seat_read_state(&mut st);
    if rr != 0 {
        return rr as i64;
    }
    let lflag = rd_u32(&st, TERMIOS_OFF_LFLAG);
    if lflag & (v::TOSTOP as u32) != 0 {
        let jc = check_bg_access(&st, true, uc);
        if jc != 0 {
            return jc as i64;
        }
    }
    if is_writev {
        return sys::gate6(
            v::NR_WRITEV,
            fd as i64,
            buf_addr as i64,
            a3,
            0,
            0,
            0,
        );
    }
    sys::gate6(
        v::NR_WRITE,
        fd as i64,
        buf_addr as i64,
        count as i64,
        0,
        0,
        0,
    )
}

// ===========================================================================
// fake stat / statx
// ===========================================================================

/// C `vseat_fill_fake_stat`（zd_sv.c:4275）。
pub fn fill_fake_stat(st: &mut abi::Stat) {
    *st = abi::Stat::zeroed();
    st.st_dev = v::ZD_VSEAT_ST_DEV as u64;
    st.st_ino = v::ZD_VSEAT_ST_INO as u64;
    st.st_mode = S_IFCHR | 0o620;
    st.st_nlink = 1;
    st.st_uid = sys::uid() as u32;
    st.st_gid = sys::gid() as u32;
    let major = (v::ZD_VSEAT_TTY_MAJOR & 0xfff) as u64;
    let minor = (v::ZD_VSEAT_TTY_MINOR & 0xff) as u64;
    st.st_rdev = (major << 8) | minor;
    st.st_blksize = 4096;
}

/// C `vseat_fill_fake_statx`（zd_sv.c:4289）。
pub fn fill_fake_statx(sx: &mut abi::VseatStatx) {
    *sx = abi::VseatStatx::zeroed();
    sx.stx_mask = v::STATX_BASIC_STATS as u32;
    sx.stx_blksize = 4096;
    sx.stx_nlink = 1;
    sx.stx_uid = sys::uid() as u32;
    sx.stx_gid = sys::gid() as u32;
    sx.stx_mode = (S_IFCHR | 0o620) as u16;
    sx.stx_ino = v::ZD_VSEAT_ST_INO as u64;
    sx.stx_rdev_major = v::ZD_VSEAT_TTY_MAJOR as u32;
    sx.stx_rdev_minor = v::ZD_VSEAT_TTY_MINOR as u32;
    sx.stx_dev_major = 0;
    sx.stx_dev_minor = v::ZD_VSEAT_ST_DEV as u32;
}

// ===========================================================================
// seat 共享页映射 / 身份 / 重开
// ===========================================================================

/// C `vseat_try_map_fd`（zd_sv.c:4305）：MAP_SHARED 映射 seat fd 并校验共享页头。
/// 成功返回页地址（调用方负责后续 munmap）；失败返回 Err(-1)（C 失败返回 -1）。
fn try_map_fd(fd: i32) -> Result<usize, i32> {
    let mp = sys::gate6(
        v::NR_MMAP,
        0,
        v::ZD_VSEAT_PAGE_SIZE,
        PROT_READ | PROT_WRITE,
        MAP_SHARED,
        fd as i64,
        0,
    );
    if syscall_err(mp) != 0 {
        return Err(-1);
    }
    let addr = mp as usize;
    let mut magic = [0u8; 8];
    sys::seat_map_read_bytes(addr, v::OFF_MAGIC as usize, &mut magic);
    let mut vb = [0u8; 4];
    sys::seat_map_read_bytes(addr, v::OFF_VERSION as usize, &mut vb);
    let version = u32::from_le_bytes(vb);
    sys::seat_map_read_bytes(addr, v::OFF_PAGE_SIZE as usize, &mut vb);
    let pagesz = u32::from_le_bytes(vb);
    if &magic != VSEAT_MAGIC
        || version != v::ZD_VSEAT_VERSION as u32
        || pagesz != v::ZD_VSEAT_PAGE_SIZE as u32
    {
        munmap(addr, PAGE_SIZE);
        return Err(-1);
    }
    Ok(addr)
}

/// C `vseat_proc_fd_path`（zd_sv.c:4336）：`/proc/self/fd/<fd>\0` 写入缓冲。
pub fn proc_fd_path(fd: i32, out: &mut [u8]) -> i32 {
    let pfx = b"/proc/self/fd/";
    let mut digits = [0u8; 16];
    let mut n = 0usize;
    let mut val = if fd < 0 { 0u32 } else { fd as u32 };
    loop {
        digits[n] = b'0' + (val % 10) as u8;
        n += 1;
        val /= 10;
        if val == 0 || n >= 16 {
            break;
        }
    }
    let need = pfx.len() + n + 1;
    if need > out.len() {
        return -1;
    }
    let mut o = 0usize;
    out[..pfx.len()].copy_from_slice(pfx);
    o += pfx.len();
    while n > 0 {
        n -= 1;
        out[o] = digits[n];
        o += 1;
    }
    out[o] = 0;
    0
}

/// C `zclaim_internal_fd_raw`（zd_sv.c:1065）的 syscall 版：把启动桥 fd 移入内部
/// fd 保护区（>= ZD_INTERNAL_FD_MIN）并关闭原 fd。
fn claim_internal_fd_raw(fd: i64) -> i32 {
    if fd < 0 {
        return fd as i32;
    }
    if fd >= INTERNAL_FD_MIN as i64 {
        return fd as i32;
    }
    let nf = sys::gate6(
        v::NR_FCNTL,
        fd,
        v::F_DUPFD_CLOEXEC,
        INTERNAL_FD_MIN as i64,
        0,
        0,
        0,
    );
    if nf < 0 {
        close_fd(fd);
        return -1;
    }
    close_fd(fd);
    nf as i32
}

/// C `vseat_init`（zd_sv.c:4355）：ZD_VSEAT_FD=198 启动桥初始化。
pub fn init() {
    let efd_opt = sys::vseat_getenv(b"ZD_VSEAT_FD\0");
    let efd: &[u8] = match efd_opt {
        Some(s) => s,
        None => return,
    };
    sys::vseat_set_cfg(true);
    sys::vseat_set_active(false);
    sys::vseat_set_failed(true);
    sys::vseat_set_map(0);
    sys::vseat_set_seat_fd(-1);
    let mut st = abi::Stat::zeroed();
    if sys::gate6(
        v::NR_FSTAT,
        0,
        &mut st as *mut abi::Stat as i64,
        0,
        0,
        0,
        0,
    ) == 0
        && (st.st_mode & S_IFMT) == S_IFSOCK
    {
        sys::vseat_set_stream_dev(st.st_dev);
        sys::vseat_set_stream_ino(st.st_ino);
        sys::vseat_set_have_stream_id(true);
    }
    let valid_env = crate::util::zscmp(efd, b"198") == 0;
    let ifd = claim_internal_fd_raw(v::ZD_VSEAT_FD);
    let _ = sys::vseat_unsetenv(b"ZD_VSEAT_FD\0");
    if !valid_env || ifd < INTERNAL_FD_MIN {
        if ifd >= 0 {
            close_fd(ifd as i64);
        }
        return;
    }
    sys::vseat_set_seat_fd(ifd);
    match try_map_fd(ifd) {
        Ok(map) => {
            sys::vseat_set_map(map);
            sys::vseat_set_active(true);
            sys::vseat_set_failed(false);
        }
        Err(_) => {
            close_fd(ifd as i64);
            sys::vseat_set_seat_fd(-1);
        }
    }
}

/// C `vseat_seat_pre_exec`（zd_sv.c:4393）。
pub fn seat_pre_exec() {
    if !sys::vseat_cfg() {
        return;
    }
    let map = sys::vseat_map();
    if map != 0 {
        munmap(map, PAGE_SIZE);
        sys::vseat_set_map(0);
    }
    sys::vseat_set_active(false);
    sys::vseat_set_failed(true);
}

/// C `vseat_seat_remap_after_exec`（zd_sv.c:4405）。
pub fn seat_remap_after_exec() {
    if !sys::vseat_cfg() {
        return;
    }
    let map = sys::vseat_map();
    if map != 0 {
        munmap(map, PAGE_SIZE);
        sys::vseat_set_map(0);
    }
    sys::vseat_set_active(false);
    sys::vseat_set_failed(true);
    let seat_fd = sys::vseat_seat_fd();
    if seat_fd < INTERNAL_FD_MIN || !sys::zfd_alive(seat_fd) {
        return;
    }
    if let Ok(map) = try_map_fd(seat_fd) {
        sys::vseat_set_map(map);
        sys::vseat_set_active(true);
        sys::vseat_set_failed(false);
        return;
    }
    let mut pbuf = [0u8; 48];
    if proc_fd_path(seat_fd, &mut pbuf) == 0 {
        let ofd = sys::gate6(
            v::NR_OPENAT,
            AT_FDCWD,
            pbuf.as_ptr() as i64,
            O_RDWR | O_CLOEXEC,
            0,
            0,
            0,
        );
        if ofd >= 0 {
            let r = try_map_fd(ofd as i32);
            close_fd(ofd);
            if let Ok(map) = r {
                sys::vseat_set_map(map);
                sys::vseat_set_active(true);
                sys::vseat_set_failed(false);
                return;
            }
        }
    }
    sys::vseat_set_active(false);
    sys::vseat_set_failed(true);
}

/// C `vseat_guest_norm`（zd_sv.c:4443）：guest 路径规范化（dirfd 相对 → 绝对 + 词法折叠）。
pub fn guest_norm(dirfd: i32, path: &[u8], out: &mut [u8]) -> i32 {
    let mut abs = [0u8; ZD_MAX_PATH];
    let rr = resolve::guest_abs_for_at(dirfd, Some(path), &mut abs);
    if rr != 0 {
        return rr;
    }
    let abs_len = match abs.iter().position(|&b| b == 0) {
        Some(n) => n,
        None => abs.len(),
    };
    if zlex_norm(&abs[..abs_len], out) != 0 {
        return -ENAMETOOLONG;
    }
    0
}

/// C `vseat_find_seat_stream_fd`（zd_sv.c:4452）：在 /proc/self/fd 中找现有 seat 流 fd。
fn find_seat_stream_fd() -> i64 {
    let dfd = sys::gate6(
        v::NR_OPENAT,
        AT_FDCWD,
        b"/proc/self/fd\0".as_ptr() as i64,
        O_RDONLY | O_DIRECTORY | O_CLOEXEC,
        0,
        0,
        0,
    );
    if dfd < 0 {
        return -1;
    }
    let mut found: i64 = -1;
    let mut buf = sys::Aligned4096::new();
    loop {
        let n = sys::gate6(
            v::NR_GETDENTS64,
            dfd,
            buf.as_mut_ptr() as i64,
            buf.len() as i64,
            0,
            0,
            0,
        );
        if n < 0 {
            if n == -(EINTR as i64) {
                continue;
            }
            break;
        }
        if n == 0 {
            break;
        }
        let n = n as usize;
        let bytes = buf.as_slice();
        let mut off = 0usize;
        while off < n {
            let reclen = rd_u16(bytes, off + DIRENT_OFF_RECLEN) as usize;
            if reclen == 0 || off + reclen > n {
                break;
            }
            let name_end = off + reclen;
            let fd = parse_pid_name(&bytes[off + DIRENT_OFF_NAME..name_end]);
            if fd >= 0
                && fd as i64 != dfd
                && !sys::is_internal_fd(fd)
                && fd_is_seat(fd) != 0
            {
                found = fd as i64;
                break;
            }
            off += reclen;
        }
        if found >= 0 {
            break;
        }
    }
    close_fd(dfd);
    found
}

/// C `vseat_open_seat_stream`（zd_sv.c:4487）：/dev/tty、/dev/pts/0 重开为 seat 流 dup。
pub fn open_seat_stream(oflags: i32) -> i64 {
    if !sys::vseat_cfg() {
        return -(ENOENT as i64);
    }
    if !sys::vseat_active() || sys::vseat_failed() {
        return -(EIO as i64);
    }
    if (oflags as i64) & O_DIRECTORY != 0 {
        return -(ENOTDIR as i64);
    }
    let src = find_seat_stream_fd();
    if src < 0 {
        return -(ENXIO as i64);
    }
    let cmd = if (oflags as i64) & O_CLOEXEC != 0 {
        v::F_DUPFD_CLOEXEC
    } else {
        v::F_DUPFD
    };
    sys::gate6(v::NR_FCNTL, src, cmd, 0, 0, 0, 0)
}

/// C `vseat_fd_is_seat`（zd_sv.c:1053）：guest fd 是否为 seat 流（socket dev/ino 身份）。
pub fn fd_is_seat(fd: i32) -> i32 {
    if !sys::vseat_cfg() || !sys::vseat_have_stream_id() {
        return 0;
    }
    if fd < 0 || sys::is_internal_fd(fd) {
        return 0;
    }
    let mut st = abi::Stat::zeroed();
    let fr = sys::gate6(
        v::NR_FSTAT,
        fd as i64,
        &mut st as *mut abi::Stat as i64,
        0,
        0,
        0,
        0,
    );
    if fr == 0
        && (st.st_mode & S_IFMT) == S_IFSOCK
        && st.st_dev == sys::vseat_stream_dev()
        && st.st_ino == sys::vseat_stream_ino()
    {
        1
    } else {
        0
    }
}

// ===========================================================================
// ioctl 族
// ===========================================================================

fn ioctl_user_read(dst: &mut [u8], arg: usize) -> bool {
    userptr::user_read(dst, arg, dst.len()) == 0
}

fn ioctl_user_write(arg: usize, src: &[u8]) -> bool {
    userptr::user_write(arg, src) == 0
}

/// C `vseat_handle_ioctl`（zd_sv.c:4498）。
pub fn handle_ioctl(fd: i32, request: u64, arg: usize, uc: usize) -> i64 {
    if fd < 0 || sys::is_internal_fd(fd) {
        return -(EBADF as i64);
    }
    if !sys::vseat_cfg() || fd_is_seat(fd) == 0 {
        return sys::gate6(
            v::NR_IOCTL,
            fd as i64,
            request as i64,
            arg as i64,
            0,
            0,
            0,
        );
    }
    let req = request as u32;
    let seat_failed = !sys::vseat_active() || sys::vseat_failed();
    match req {
        TCGETS => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let mut buf = [0u8; 64];
            let rr = seat_read_state(&mut buf);
            if rr != 0 {
                return rr as i64;
            }
            if !ioctl_user_write(arg, &buf[..v::ZD_VSEAT_TERMIOS_SIZE as usize]) {
                return -(EFAULT as i64);
            }
            0
        }
        TCSETS | TCSETSW | TCSETSF => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let mut t = abi::VseatTermios {
                iflag: 0,
                oflag: 0,
                cflag: 0,
                lflag: 0,
                line: 0,
                cc: [0u8; 19],
            };
            if userptr::user_read(
                sys::bytes_mut_of(&mut t),
                arg,
                core::mem::size_of::<abi::VseatTermios>(),
            ) != 0
            {
                return -(EFAULT as i64);
            }
            let rr = seat_write_field(OFF_TERMIOS, sys::bytes_of(&t));
            if rr != 0 {
                return rr as i64;
            }
            if req == TCSETSF {
                if let Err(e) = seat_bump_u32(OFF_FLUSH_SEQ) {
                    return e as i64;
                }
            }
            0
        }
        TIOCGWINSZ => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let mut buf = [0u8; 64];
            let rr = seat_read_state(&mut buf);
            if rr != 0 {
                return rr as i64;
            }
            if !ioctl_user_write(
                arg,
                &buf[STATE_REL_WINSIZE..STATE_REL_WINSIZE + v::ZD_VSEAT_WINSIZE_SIZE as usize],
            ) {
                return -(EFAULT as i64);
            }
            0
        }
        TIOCSWINSZ => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let mut w = abi::VseatWinsize::default();
            if userptr::user_read(
                sys::bytes_mut_of(&mut w),
                arg,
                core::mem::size_of::<abi::VseatWinsize>(),
            ) != 0
            {
                return -(EFAULT as i64);
            }
            let mut buf = [0u8; 64];
            let rr = seat_read_state(&mut buf);
            if rr != 0 {
                return rr as i64;
            }
            let wb = sys::bytes_of(&w);
            let mut changed = false;
            for i in 0..wb.len() {
                if buf[STATE_REL_WINSIZE + i] != wb[i] {
                    changed = true;
                    break;
                }
            }
            let rr = seat_write_field(OFF_WINSIZE, sys::bytes_of(&w));
            if rr != 0 {
                return rr as i64;
            }
            if changed {
                let rr = send_fg_signal(SIGWINCH);
                if rr != 0 {
                    return rr as i64;
                }
            }
            0
        }
        TIOCGPGRP => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let mut buf = [0u8; 64];
            let rr = seat_read_state(&mut buf);
            if rr != 0 {
                return rr as i64;
            }
            if !ioctl_user_write(arg, &buf[STATE_REL_FG_PGID..STATE_REL_FG_PGID + 4]) {
                return -(EFAULT as i64);
            }
            0
        }
        TIOCSPGRP => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let mut pb = [0u8; 4];
            if !ioctl_user_read(&mut pb, arg) {
                return -(EFAULT as i64);
            }
            let pgid = rd_i32(&pb, 0);
            if pgid <= 1 {
                return -(EINVAL as i64);
            }
            let status = pgid_session_status(pgid);
            if status == 2 {
                return -(EPERM as i64);
            }
            if status != 1 {
                return -(ESRCH as i64);
            }
            let mut st = [0u8; 64];
            let rr = seat_read_state(&mut st);
            if rr != 0 {
                return rr as i64;
            }
            let fg = rd_i32(&st, STATE_REL_FG_PGID);
            let my = current_pgid();
            if my > 1 && fg > 1 && my != fg && !sig_ignored_or_blocked(SIGTTOU, uc) {
                let _ = sys::gate6(v::NR_KILL, -(my as i64), SIGTTOU as i64, 0, 0, 0, 0);
                return -(EINTR as i64);
            }
            seat_write_field(OFF_FG_PGID, &pgid.to_le_bytes()) as i64
        }
        TIOCGSID => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let mut sb = [0u8; 4];
            let rr = seat_read_field(OFF_GUEST_PID, &mut sb);
            if rr != 0 {
                return rr as i64;
            }
            let sid = rd_i32(&sb, 0);
            if sid <= 1 {
                return -(EIO as i64);
            }
            if !ioctl_user_write(arg, &sid.to_le_bytes()) {
                return -(EFAULT as i64);
            }
            0
        }
        TIOCSCTTY => {
            if seat_failed {
                return -(EIO as i64);
            }
            let mut sb = [0u8; 4];
            let rr = seat_read_field(OFF_GUEST_PID, &mut sb);
            if rr != 0 {
                return rr as i64;
            }
            let seat_sid = rd_i32(&sb, 0);
            let pid = sys::gate6(v::NR_GETPID, 0, 0, 0, 0, 0, 0);
            let pgid = current_pgid() as i64;
            let sid = sys::gate6(v::NR_GETSID, 0, 0, 0, 0, 0, 0);
            if seat_sid <= 1
                || pid != seat_sid as i64
                || pgid != seat_sid as i64
                || sid != seat_sid as i64
            {
                return -(EPERM as i64);
            }
            0
        }
        TIOCGPTN => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let ptn: i32 = 0;
            if !ioctl_user_write(arg, &ptn.to_le_bytes()) {
                return -(EFAULT as i64);
            }
            0
        }
        TIOCSPTLCK => {
            if seat_failed {
                return -(EIO as i64);
            }
            if arg == 0 {
                return -(EFAULT as i64);
            }
            let mut lb = [0u8; 4];
            if !ioctl_user_read(&mut lb, arg) {
                return -(EFAULT as i64);
            }
            0
        }
        FIONREAD => {
            if seat_failed {
                return -(EIO as i64);
            }
            tiocin_q(fd, arg)
        }
        TCFLSH => {
            if seat_failed {
                return -(EIO as i64);
            }
            let sel = arg as i32;
            if sel < 0 || sel > 2 {
                return -(EINVAL as i64);
            }
            let mut rr: i32 = 0;
            if sel == 0 || sel == 2 {
                let dr = discard_guest_input(fd);
                if dr < 0 {
                    return dr;
                }
                let fseq = match seat_bump_u32(OFF_FLUSH_SEQ) {
                    Ok(x) => x,
                    Err(e) => return e as i64,
                };
                let _ = fseq;
                rr = seat_u32_set(OFF_PENDING_LEN, 0);
                if rr != 0 {
                    return rr as i64;
                }
                let (es, ea) = match seat_eof_raw() {
                    Ok(x) => x,
                    Err(e) => return e as i64,
                };
                if es != ea {
                    rr = seat_u32_set(OFF_EOF_ACK, es);
                    if rr != 0 {
                        return rr as i64;
                    }
                }
            }
            if sel == 1 || sel == 2 {
                let want = match seat_bump_u32(OFF_OUTPUT_FLUSH_SEQ) {
                    Ok(x) => x,
                    Err(e) => return e as i64,
                };
                rr = wait_ack(OFF_OUTPUT_FLUSH_SEQ, OFF_OUTPUT_FLUSH_ACK, want, 500);
                if rr != 0 {
                    return rr as i64;
                }
            }
            let _ = rr;
            0
        }
        TCSBRK => {
            if seat_failed {
                return -(EIO as i64);
            }
            let n = arg as i64;
            if n < 0 {
                return -(EINVAL as i64);
            }
            if n == 0 {
                return -(EOPNOTSUPP as i64);
            }
            let want = match seat_bump_u32(OFF_DRAIN_SEQ) {
                Ok(x) => x,
                Err(e) => return e as i64,
            };
            wait_ack(OFF_DRAIN_SEQ, OFF_DRAIN_ACK, want, 500) as i64
        }
        TCXONC => {
            if seat_failed {
                return -(EIO as i64);
            }
            let cmd = arg as i32;
            if cmd == v::TCOOFF as i32 {
                return seat_u32_set(OFF_OUTPUT_FLOW, 1) as i64;
            }
            if cmd == v::TCOON as i32 {
                return seat_u32_set(OFF_OUTPUT_FLOW, 0) as i64;
            }
            if cmd == v::TCIOFF as i32 || cmd == v::TCION as i32 {
                return -(EOPNOTSUPP as i64);
            }
            -(EINVAL as i64)
        }
        FIONBIO | FIOASYNC | FIOCLEX | FIONCLEX => sys::gate6(
            v::NR_IOCTL,
            fd as i64,
            request as i64,
            arg as i64,
            0,
            0,
            0,
        ),
        _ => -(ENOTTY as i64),
    }
}

// ===========================================================================
// 纯函数 host 单测（不触引擎态 / syscall）
// ===========================================================================
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_pid_name_rules() {
        assert_eq!(parse_pid_name(b"123"), 123);
        assert_eq!(parse_pid_name(b"0"), 0);
        assert_eq!(parse_pid_name(b""), -1);
        assert_eq!(parse_pid_name(b"12a"), -1);
        assert_eq!(parse_pid_name(b"1234567890"), -1); // 10 位（C digits > 9）
        assert_eq!(parse_pid_name(b"2147483648"), -1);
        assert_eq!(parse_pid_name(b"2147483647"), -1); // 10 位同样被拒（与 C 一致）
        assert_eq!(parse_pid_name(b"999999999"), 999999999);
        assert_eq!(parse_pid_name(b"21474836"), 21474836);
    }

    #[test]
    fn parse_proc_stat_pgrp_sid() {
        let line = b"1234 (bash) S 1 5 6 34816 1234 4194560 0 0 0 0 0 0 0 0 20 0 1 0 10 0 0";
        let mut pg = 0;
        let mut sid = 0;
        assert_eq!(parse_proc_stat(line, line.len(), &mut pg, &mut sid), 0);
        assert_eq!(pg, 5);
        assert_eq!(sid, 6);
        // 无 ')' 或 ')' 后结构不足 → -1
        let mut pg2 = 0;
        let mut sid2 = 0;
        assert_eq!(parse_proc_stat(b"no-paren", 8, &mut pg2, &mut sid2), -1);
        assert_eq!(parse_proc_stat(b"x) S", 4, &mut pg2, &mut sid2), -1);
    }

    #[test]
    fn make_pid_stat_rel_formats() {
        let mut out = [0xaa; 32];
        assert_eq!(make_pid_stat_rel(&mut out, 123), 0);
        assert_eq!(&out[..9], b"123/stat\0");
        assert_eq!(out[8], 0);
        assert_eq!(make_pid_stat_rel(&mut out, 0), -1);
        assert_eq!(make_pid_stat_rel(&mut out, -5), -1);
        let mut tiny = [0u8; 7]; // "1/stat\0" 需要 7 字节
        assert_eq!(make_pid_stat_rel(&mut tiny, 1), 0);
        let mut toosmall = [0u8; 6];
        assert_eq!(make_pid_stat_rel(&mut toosmall, 1), -1);
    }

    #[test]
    fn proc_fd_path_formats_and_bounds() {
        let mut out = [0u8; 48];
        assert_eq!(proc_fd_path(7, &mut out), 0);
        assert_eq!(&out[..16], b"/proc/self/fd/7\0");
        assert_eq!(proc_fd_path(-1, &mut out), 0);
        assert_eq!(&out[..16], b"/proc/self/fd/0\0");
        let mut tiny = [0u8; 16];
        assert_eq!(proc_fd_path(12345, &mut tiny), -1);
    }

    #[test]
    fn epoll_poll_flag_mapping() {
        assert_eq!(epoll_to_poll(ZD_EPOLLIN), POLLIN);
        assert_eq!(epoll_to_poll(ZD_EPOLLOUT | ZD_EPOLLRDHUP), POLLOUT | POLLRDHUP);
        assert_eq!(epoll_to_poll(0), 0);
        assert_eq!(poll_to_epoll(POLLIN, ZD_EPOLLIN), ZD_EPOLLIN);
        // want 不含对应位 → 不回报可读写
        assert_eq!(poll_to_epoll(POLLIN | POLLOUT, ZD_EPOLLIN), ZD_EPOLLIN);
        // ERR/HUP 总是回报
        assert_eq!(poll_to_epoll(POLLERR, 0), ZD_EPOLLERR);
        assert_eq!(poll_to_epoll(POLLHUP, ZD_EPOLLRDHUP), ZD_EPOLLHUP | ZD_EPOLLRDHUP);
        assert_eq!(poll_to_epoll(POLLRDNORM, ZD_EPOLLIN), ZD_EPOLLIN);
        assert_eq!(poll_to_epoll(0, ZD_EPOLLIN), 0);
    }

    #[test]
    fn fd_is_seat_fails_closed_when_unconfigured() {
        // host 上 vseat_cfg 读取 C 桩返回 0 → 所有入口 fail-closed（0 / -EIO / -ENOENT）。
        sys::vseat_set_cfg(false);
        assert_eq!(fd_is_seat(0), 0);
        assert_eq!(handle_ioctl(-1, TCGETS as u64, 0, 0), -(EBADF as i64));
        // 非 seat fd 透明转发到 gate6(ioctl)；host 桩 gate6 返回 -ENOSYS。
        assert_eq!(handle_ioctl(0, TCGETS as u64, 0, 0), -(abi::ENOSYS as i64));
        assert_eq!(open_seat_stream(0), -(ENOENT as i64));
    }
}
