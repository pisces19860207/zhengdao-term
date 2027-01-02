// 证道终端第一方原型 · zd_vseat host Unix/Android 运行时（socketpair/seat/fork-exec/回收）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 第一方 Rust，零第三方 crate；仅用于 T35 A vseat 原型候选验证。
#![cfg(unix)]

use crate::ldisc::{LineDiscipline, OutputPost, SIGWINCH};
use crate::output::{OutputQueue, TakeResult, DEFAULT_OUTPUT_CAP};
use crate::panes::{PaneBackend, PaneCommand, PaneError, PaneExit, PaneId, PaneSpawnSpec};
use crate::seat::{
    decode_page, encode_page, SeatState, Termios, Winsize, BOOTSTRAP_FD, FD_ENV, PAGE_SIZE,
    TERMIOS_SIZE, WINSIZE_SIZE,
};
use std::collections::VecDeque;
use std::ffi::c_char;
use std::ffi::c_int;
use std::ffi::c_void;
use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::ptr::{null_mut, read_volatile, write_volatile};
use std::sync::atomic::{fence, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

#[repr(C, align(8))]
struct SigInfo {
    _raw: [u8; 128],
}

const POLLIN: i16 = 0x1;
const POLLOUT: i16 = 0x4;
const POLLERR: i16 = 0x8;
const POLLHUP: i16 = 0x10;
const MSG_PEEK: c_int = 2;
const MSG_DONTWAIT: c_int = 0x40;
const SIGKILL: c_int = 9;
const P_PID: c_int = 1;
const WEXITED: c_int = 4;
const WNOWAIT: c_int = 0x0100_0000;

mod ffi {
    use super::{c_char, c_int, c_void, PollFd, SigInfo};
    use std::ffi::c_long;
    extern "C" {
        #[link_name = "memfd_create"]
        pub fn memfd_create(name: *const c_char, flags: u32) -> c_int;
        pub fn mmap(
            addr: *mut c_void,
            len: usize,
            prot: c_int,
            flags: c_int,
            fd: c_int,
            offset: i64,
        ) -> *mut c_void;
        pub fn munmap(addr: *mut c_void, len: usize) -> c_int;
        pub fn dup2(oldfd: c_int, newfd: c_int) -> c_int;
        pub fn setsid() -> c_int;
        pub fn setpgid(pid: c_int, pgid: c_int) -> c_int;
        pub fn kill(pid: c_int, sig: c_int) -> c_int;
        pub fn getpid() -> c_int;
        pub fn fork() -> c_int;
        pub fn pause() -> c_int;
        pub fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
        pub fn waitid(idtype: c_int, id: u32, infop: *mut SigInfo, options: c_int) -> c_int;
        pub fn poll(fds: *mut PollFd, nfds: u64, timeout: c_int) -> c_int;
        pub fn recv(fd: c_int, buf: *mut c_void, len: usize, flags: c_int) -> isize;
        pub fn send(fd: c_int, buf: *const c_void, len: usize, flags: c_int) -> isize;
        pub fn signal(signum: c_int, handler: usize) -> usize;
        pub fn close(fd: c_int) -> c_int;
        pub fn syscall(num: c_long, ...) -> c_long;
        pub fn _exit(status: c_int) -> !;
    }
}

extern "C" fn canary_on_winch_exit(_sig: c_int) {
    // Async-signal-safe exit: lets ownership tests observe a leaked SIGWINCH
    // even though the default SIGWINCH disposition is ignore.
    // SAFETY: _exit is async-signal-safe and takes no pointer arguments.
    unsafe { ffi::_exit(42) }
}

/// Host-side canary process created by fork (no exec, so it works under the
/// Android app domain without depending on /system/bin/sleep SELinux rules).
pub struct TestCanary {
    pid: i32,
    reaped: bool,
}

const WNOHANG: c_int = 1;
const ECHILD: i32 = 10;

impl TestCanary {
    pub fn id(&self) -> u32 {
        self.pid as u32
    }

    /// True only while the canary is a live process. A zombie is reaped by
    /// waitpid(WNOHANG) and reported dead, so kill(pid, 0) == 0 cannot mask a
    /// dead/zombie canary as "alive".
    pub fn is_alive(&mut self) -> bool {
        if self.reaped {
            return false;
        }
        let mut status: c_int = 0;
        loop {
            // SAFETY: status is a valid writable c_int; self.pid is our own child.
            let r = unsafe { ffi::waitpid(self.pid, &mut status, WNOHANG) };
            if r == 0 {
                return true;
            }
            if r == self.pid {
                self.reaped = true;
                return false;
            }
            if r < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                if e.raw_os_error() == Some(ECHILD) {
                    self.reaped = true;
                }
                return false;
            }
        }
    }

    pub fn wait(&mut self) -> io::Result<()> {
        if self.reaped {
            return Ok(());
        }
        let mut status: c_int = 0;
        loop {
            // SAFETY: status is a valid writable c_int; self.pid is our own child.
            let r = unsafe { ffi::waitpid(self.pid, &mut status, 0) };
            if r < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                if e.raw_os_error() == Some(ECHILD) {
                    self.reaped = true;
                    return Ok(());
                }
                return Err(e);
            }
            self.reaped = true;
            return Ok(());
        }
    }
}

const PROT_READ: c_int = 1;
const PROT_WRITE: c_int = 2;
const MAP_SHARED: c_int = 1;
const MFD_CLOEXEC: u32 = 1;

fn atomic_at(map: *mut u8, off: usize) -> &'static AtomicU32 {
    // SAFETY: map is page-aligned and all offsets passed here are 4-byte aligned.
    unsafe { &*(map.add(off) as *const AtomicU32) }
}

/// 读者重试上限：写者持锁/写序列可能被抢占，1024 次纯自旋在低端机上会误判 -EIO。
const SEAT_READ_RETRY: u32 = 16_384;
/// 写锁获取重试上限（含 owner 死亡恢复探测）。
const SEAT_LOCK_RETRY: u32 = 20_000;
/// 每隔多少次重试让出一次 CPU / 做一次 owner 存活探测。
const SEAT_YIELD_EVERY: u32 = 64;

/// 共享页写锁 owner 是否仍存活（`/proc/<pid>/stat` 状态非 Z/X）。
/// `pid <= 1`（含旧 0/1 锁值与 init）保守视为存活。只在 host 普通路径调用；
/// `pre_exec` 的子进程里不调用（避免 fork 后做文件 IO/分配）。
fn pid_owner_alive(pid: u32) -> bool {
    if pid <= 1 {
        return true;
    }
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(text) => match text.rfind(')') {
            Some(i) => match text[i + 1..].split_whitespace().next() {
                Some("Z") | Some("X") | None => false,
                Some(_) => true,
            },
            None => false,
        },
        Err(_) => false,
    }
}

pub struct SharedSeat {
    map: *mut u8,
    file: File,
    fallback_path: Option<PathBuf>,
}

// SAFETY: the mapped page is accessed only through atomic/volatile operations
// synchronized with the guest via the seqlock/CAS protocol.
unsafe impl Send for SharedSeat {}
unsafe impl Sync for SharedSeat {}

impl SharedSeat {
    pub fn create(fallback_path: &str) -> io::Result<Self> {
        let mut path_used = None;
        let name = CString::new("zd-vseat-seat").expect("static cstring");
        // SAFETY: name is a valid NUL-terminated C string; flags is a valid mask.
        let fd = unsafe { ffi::memfd_create(name.as_ptr(), MFD_CLOEXEC) };
        let file = if fd >= 0 {
            // SAFETY: fd is a freshly created memfd owned by us.
            unsafe { File::from_raw_fd(fd) }
        } else {
            path_used = Some(PathBuf::from(fallback_path));
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(fallback_path)?
        };
        // 失败路径要清理 fallback 文件（此时 SharedSeat 尚未构造，Drop 不会跑）。
        let setup = (|| -> io::Result<*mut u8> {
            file.set_len(PAGE_SIZE as u64)?;
            // SAFETY: mmap maps PAGE_SIZE bytes of the file we own; the returned
            // pointer is page-aligned and kept alive in SharedSeat until munmap.
            let ptr = unsafe {
                ffi::mmap(
                    null_mut(),
                    PAGE_SIZE,
                    PROT_READ | PROT_WRITE,
                    MAP_SHARED,
                    file.as_raw_fd(),
                    0,
                )
            };
            if ptr.is_null() || ptr == usize::MAX as *mut c_void {
                return Err(io::Error::last_os_error());
            }
            Ok(ptr as *mut u8)
        })();
        let map = match setup {
            Ok(p) => p,
            Err(e) => {
                drop(file);
                if let Some(p) = &path_used {
                    let _ = std::fs::remove_file(p);
                }
                return Err(e);
            }
        };
        let seat = SharedSeat {
            map,
            file,
            fallback_path: path_used,
        };
        seat.initialize_header()?;
        Ok(seat)
    }

    pub fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    fn initialize_header(&self) -> io::Result<()> {
        let st = SeatState::initial(std::process::id() as i32, 0);
        let page = encode_page(&st);
        // Before the child exists there is no concurrent reader; write raw bytes.
        for (i, b) in page.iter().enumerate() {
            // SAFETY: i < PAGE_SIZE, and map covers exactly PAGE_SIZE bytes.
            unsafe { write_volatile(self.map.add(i), *b) };
        }
        let seq = atomic_at(self.map, crate::seat::OFF_SEQ);
        let lock = atomic_at(self.map, crate::seat::OFF_LOCK);
        seq.store(0, Ordering::Release);
        lock.store(0, Ordering::Release);
        fence(Ordering::SeqCst);
        Ok(())
    }

    fn read_field(&self, off: usize, dst: &mut [u8]) -> Result<(), i32> {
        let seq = atomic_at(self.map, crate::seat::OFF_SEQ);
        for iter in 0..SEAT_READ_RETRY {
            let s1 = seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                std::hint::spin_loop();
                if (iter + 1) % SEAT_YIELD_EVERY == 0 {
                    std::thread::yield_now();
                }
                continue;
            }
            for (i, slot) in dst.iter_mut().enumerate() {
                // SAFETY: off+i stays within the PAGE_SIZE mapping for known fields.
                *slot = unsafe { read_volatile(self.map.add(off + i)) };
            }
            // Hardware acquire fence + acquire load of the second sequence
            // word so data reads cannot be reordered after validation and
            // the validating load observes the writer's release store.
            fence(Ordering::Acquire);
            let s2 = seq.load(Ordering::Acquire);
            if s1 == s2 {
                return Ok(());
            }
            if (iter + 1) % SEAT_YIELD_EVERY == 0 {
                std::thread::yield_now();
            }
        }
        Err(-5) // -EIO
    }

    /// 取共享页写锁；锁值存 owner pid（0 = 空闲）。`recover` 为 true（普通路径）时
    /// 若 owner 进程已不存在/僵尸则强拆并把奇数 seq 补成偶数；`pre_exec` 子进程里
    /// `recover=false`，只做纯自旋（不做文件 IO/分配，保持 async-signal-safe）。
    fn acquire_lock(&self, recover: bool) -> Result<(), i32> {
        let lock = atomic_at(self.map, crate::seat::OFF_LOCK);
        let me = std::process::id().max(1);
        for iter in 0..SEAT_LOCK_RETRY {
            if lock
                .compare_exchange(0, me, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                return Ok(());
            }
            if recover && iter % SEAT_YIELD_EVERY == 0 {
                let cur = lock.load(Ordering::Acquire);
                if cur != 0
                    && cur != me
                    && !pid_owner_alive(cur)
                    && lock
                        .compare_exchange(cur, me, Ordering::AcqRel, Ordering::Relaxed)
                        .is_ok()
                {
                    // 持锁者死在写序列中途时 seq 可能停在奇数：补成偶数让读者恢复。
                    let seq = atomic_at(self.map, crate::seat::OFF_SEQ);
                    let s = seq.load(Ordering::Acquire);
                    if s & 1 != 0 {
                        seq.store(s.wrapping_add(1), Ordering::Release);
                    }
                    return Ok(());
                }
            } else {
                std::hint::spin_loop();
            }
            if recover && (iter + 1) % SEAT_YIELD_EVERY == 0 {
                std::thread::yield_now();
            }
        }
        Err(-16) // -EBUSY
    }

    fn write_field(&self, off: usize, src: &[u8]) -> Result<(), i32> {
        self.write_field_ex(off, src, true)
    }

    fn write_field_ex(&self, off: usize, src: &[u8], recover: bool) -> Result<(), i32> {
        self.acquire_lock(recover)?;
        let lock = atomic_at(self.map, crate::seat::OFF_LOCK);
        let seq = atomic_at(self.map, crate::seat::OFF_SEQ);
        let s = seq.load(Ordering::Relaxed);
        seq.store(s.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (i, b) in src.iter().enumerate() {
            // SAFETY: off+i stays within the PAGE_SIZE mapping for known fields.
            unsafe { write_volatile(self.map.add(off + i), *b) };
        }
        fence(Ordering::Release);
        seq.store(s.wrapping_add(2), Ordering::Release);
        lock.store(0, Ordering::Release);
        Ok(())
    }

    /// 锁内对 u32 字段 +1 并返回新值（单事务 CAS 读改写），用于 eof 等递增序号字段。
    fn bump_u32(&self, off: usize) -> Result<u32, i32> {
        self.acquire_lock(true)?;
        let lock = atomic_at(self.map, crate::seat::OFF_LOCK);
        let seq = atomic_at(self.map, crate::seat::OFF_SEQ);
        let s = seq.load(Ordering::Relaxed);
        seq.store(s.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        let cur = atomic_at(self.map, off).load(Ordering::Relaxed);
        let new = cur.wrapping_add(1);
        for (i, b) in new.to_le_bytes().iter().enumerate() {
            // SAFETY: off+i stays within the PAGE_SIZE mapping for known fields.
            unsafe { write_volatile(self.map.add(off + i), *b) };
        }
        fence(Ordering::Release);
        seq.store(s.wrapping_add(2), Ordering::Release);
        lock.store(0, Ordering::Release);
        Ok(new)
    }

    pub fn read_state(&self) -> Result<SeatState, i32> {
        // One seqlock read covers OFF_TERMIOS .. OFF_PENDING_LEN+4 (96 bytes).
        let mut buf = [0u8; 96];
        self.read_field(crate::seat::OFF_TERMIOS, &mut buf)?;
        let mut tb = [0u8; TERMIOS_SIZE];
        tb.copy_from_slice(&buf[0..TERMIOS_SIZE]);
        let mut wb = [0u8; WINSIZE_SIZE];
        wb.copy_from_slice(&buf[40..48]);
        let rd_i32 = |o: usize| i32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
        let rd_u32 = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
        Ok(SeatState {
            termios: Termios::from_bytes(&tb),
            winsize: Winsize::from_bytes(&wb),
            fg_pgid: rd_i32(48),
            flush_seq: rd_u32(52),
            host_pid: rd_i32(56),
            guest_pid: rd_i32(60),
            eof_seq: rd_u32(64),
            eof_ack: rd_u32(68),
            output_flush_seq: rd_u32(72),
            output_flush_ack: rd_u32(76),
            drain_seq: rd_u32(80),
            drain_ack: rd_u32(84),
            output_flow: rd_u32(88),
            pending_len: rd_u32(92),
        })
    }

    /// Publishes one empty-buffer VEOF event to the guest read trap. The guest
    /// consumes it by advancing OFF_EOF_ACK; ordering is seq==ack.
    pub fn bump_eof_seq(&self) -> Result<(), i32> {
        // 单事务读-改-写：两次独立事务在并发 EOF/关闭路径下可能写回同一个新值。
        self.bump_u32(crate::seat::OFF_EOF_SEQ).map(|_| ())
    }

    pub fn read_termios(&self) -> Termios {
        self.read_state()
            .map(|s| s.termios)
            .unwrap_or_else(|_| Termios::default_linux_tty())
    }

    pub fn write_termios(&self, t: &Termios) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_TERMIOS, &t.to_bytes())
    }

    pub fn write_winsize(&self, w: &Winsize) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_WINSIZE, &w.to_bytes())
    }

    pub fn write_fg_pgid(&self, pgrp: i32) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_FG_PGID, &pgrp.to_le_bytes())
    }

    pub fn write_guest_pid(&self, pid: i32) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_GUEST_PID, &pid.to_le_bytes())
    }

    pub fn write_output_flush_ack(&self, seq: u32) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_OUTPUT_FLUSH_ACK, &seq.to_le_bytes())
    }

    pub fn write_drain_ack(&self, seq: u32) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_DRAIN_ACK, &seq.to_le_bytes())
    }

    pub fn write_pending_len(&self, len: u32) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_PENDING_LEN, &len.to_le_bytes())
    }

    /// Runs in the forked child before exec: only async-signal-safe atomics/volatile
    /// writes, no allocation. Publishes guest pid and initial fg_pgid. A failed
    /// publication is returned to pre_exec so spawn fails instead of exec'ing a
    /// guest with an unowned/stale seat state.
    pub fn preexec_set_guest_pid(&self, pid: i32, partial: bool) -> Result<(), i32> {
        self.write_field_ex(crate::seat::OFF_GUEST_PID, &pid.to_le_bytes(), false)?;
        if !partial {
            self.write_field_ex(crate::seat::OFF_FG_PGID, &pid.to_le_bytes(), false)?;
        }
        Ok(())
    }

    /// Test-only shared-page fault injection: hold the seqlock lock so the
    /// next guest read/eof-ack or host publish must fail closed (EBUSY).
    pub fn fault_lock_page_for_test(&self) {
        let lock = atomic_at(self.map, crate::seat::OFF_LOCK);
        lock.store(1, Ordering::SeqCst);
        fence(Ordering::SeqCst);
    }

    /// Test-only fault injection for F2: publish one pending EOF event and
    /// hold the lock so the guest's ack write fails with -EBUSY.
    pub fn fault_eof_ack_lock_for_test(&self) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_EOF_SEQ, &1u32.to_le_bytes())?;
        self.write_field(crate::seat::OFF_EOF_ACK, &0u32.to_le_bytes())?;
        self.fault_lock_page_for_test();
        Ok(())
    }

    pub fn snapshot_page(&self) -> Result<[u8; PAGE_SIZE], i32> {
        let mut page = [0u8; PAGE_SIZE];
        self.read_field(0, &mut page)?;
        Ok(page)
    }

    pub fn snapshot_state(&self) -> Result<SeatState, i32> {
        let page = self.snapshot_page()?;
        decode_page(&page).ok_or(-5)
    }
}

impl Drop for SharedSeat {
    fn drop(&mut self) {
        if !self.map.is_null() {
            // SAFETY: map is a live PAGE_SIZE mapping we own; freed exactly once here.
            unsafe {
                ffi::munmap(self.map as *mut c_void, PAGE_SIZE);
            }
            self.map = null_mut();
        }
        if let Some(p) = &self.fallback_path {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub launcher: String,
    pub preload: String,
    pub root: String,
    pub binds: String,
    pub host_root: String,
    pub seat_file: String,
    pub guest_path: String,
    pub guest_args: Vec<String>,
    pub extra_env: Vec<(String, String)>,
    /// 宿主侧 cwd 锚点（`LaunchPlan.cwd`）；子进程 `Command::current_dir` 真正使用。
    pub cwd: String,
    /// 单元格像素宽高（用于 winsize 的 xpixel/ypixel；0 表示未知）。
    pub cell_width: i32,
    pub cell_height: i32,
}

/// 有界输入队列上限（按 pane 计）：限制行规程已接受但尚未写入 master 的数据。
pub const INPUT_QUEUE_CAP_BYTES: usize = 64 * 1024;
const INPUT_WRITE_CHUNK_BYTES: usize = 16 * 1024;
const INPUT_POLL_TIMEOUT_MS: c_int = 10;

struct InputQueueState {
    /// 已由行规程处理、尚待 writer 线程写到 master 的 guest stdin 字节。
    pending: VecDeque<u8>,
    closed: bool,
    failed: Option<i32>,
}

struct InputQueue {
    state: Mutex<InputQueueState>,
    ready: Condvar,
    drained: Condvar,
}

impl InputQueue {
    fn new() -> Self {
        Self {
            state: Mutex::new(InputQueueState {
                pending: VecDeque::new(),
                closed: false,
                failed: None,
            }),
            ready: Condvar::new(),
            drained: Condvar::new(),
        }
    }
}

fn input_queue_lock(queue: &InputQueue) -> std::sync::MutexGuard<'_, InputQueueState> {
    queue.state.lock().unwrap_or_else(|p| p.into_inner())
}

fn input_queue_close(queue: &InputQueue) {
    let mut st = input_queue_lock(queue);
    st.closed = true;
    queue.ready.notify_all();
    queue.drained.notify_all();
}

fn input_queue_fail(queue: &InputQueue, code: i32) {
    let mut st = input_queue_lock(queue);
    if !st.closed && st.failed.is_none() {
        st.failed = Some(code);
    }
    st.pending.clear();
    queue.ready.notify_all();
    queue.drained.notify_all();
}

fn input_writer_loop(stream: UnixStream, queue: Arc<InputQueue>) {
    let fd = stream.as_raw_fd();
    // Keep the cloned stream alive for the loop; writes use MSG_DONTWAIT so a
    // stalled guest can never park this thread inside the kernel.
    let _stream = stream;
    'writer: loop {
        let chunk = {
            let mut st = input_queue_lock(&queue);
            loop {
                if st.closed || st.failed.is_some() {
                    break 'writer;
                }
                if !st.pending.is_empty() {
                    break;
                }
                let (ng, _) = queue
                    .ready
                    .wait_timeout(st, Duration::from_millis(50))
                    .unwrap_or_else(|p| p.into_inner());
                st = ng;
            }
            let n = st.pending.len().min(INPUT_WRITE_CHUNK_BYTES);
            st.pending.iter().take(n).copied().collect::<Vec<u8>>()
        };
        let mut off = 0usize;
        while off < chunk.len() {
            {
                let st = input_queue_lock(&queue);
                if st.closed || st.failed.is_some() {
                    break 'writer;
                }
            }
            // SAFETY: fd is the live master socket; the pointer/len slice is valid
            // for the duration of the call and MSG_DONTWAIT is a valid flag.
            let r = unsafe {
                ffi::send(
                    fd,
                    chunk[off..].as_ptr() as *const c_void,
                    chunk.len() - off,
                    MSG_DONTWAIT,
                )
            };
            if r > 0 {
                let n = r as usize;
                let mut st = input_queue_lock(&queue);
                let pop = n.min(st.pending.len());
                st.pending.drain(..pop);
                let empty = st.pending.is_empty();
                drop(st);
                if empty {
                    queue.drained.notify_all();
                }
                off += n;
                continue;
            }
            if r == 0 {
                input_queue_fail(&queue, -5);
                break 'writer;
            }
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            if err.kind() == io::ErrorKind::WouldBlock {
                let mut pfd = PollFd {
                    fd,
                    events: POLLOUT | POLLERR | POLLHUP,
                    revents: 0,
                };
                // SAFETY: pfd is a valid stack PollFd with nfds=1 and a positive timeout.
                let pr = unsafe { ffi::poll(&mut pfd as *mut PollFd, 1, INPUT_POLL_TIMEOUT_MS) };
                if pr < 0 {
                    let pe = io::Error::last_os_error();
                    if pe.kind() != io::ErrorKind::Interrupted {
                        let closed = input_queue_lock(&queue).closed;
                        if !closed {
                            let code = pe.raw_os_error().unwrap_or(5).abs();
                            input_queue_fail(&queue, -code);
                            break 'writer;
                        }
                    }
                }
                continue;
            }
            let code = err.raw_os_error().unwrap_or(5).abs();
            input_queue_fail(&queue, -code);
            break 'writer;
        }
    }
}

#[derive(Default)]
struct ExitCell {
    status: Option<ExitStatus>,
    done: bool,
}

pub struct Session {
    seat: Arc<SharedSeat>,
    master: UnixStream,
    ldisc: LineDiscipline,
    echo_post: OutputPost,
    output: Arc<OutputQueue>,
    reader: Option<JoinHandle<()>>,
    diag_reader: Option<JoinHandle<()>>,
    reaper: Option<JoinHandle<()>>,
    exit_state: Arc<(Mutex<ExitCell>, Condvar)>,
    exit_status: Option<ExitStatus>,
    shutdown_done: bool,
    input: Arc<InputQueue>,
    writer: Option<JoinHandle<()>>,
    pending_published: usize,
    flush_seq_seen: u32,
    pub guest_pid: i32,
    pub host_pid: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpawnMode {
    Normal,
    BadSeatPage,
    PartialPreExecPublish,
    LockedBeforeSpawn,
    NoVseat,
    ReaperThreadFail,
}

fn parse_proc_stat_pgrp_sid(text: &str) -> Option<(i32, i32)> {
    let close = text.rfind(')')?;
    let mut parts = text[close + 1..].split_whitespace();
    let _state = parts.next()?;
    let _ppid = parts.next()?;
    let pgrp = parts.next()?.parse::<i32>().ok()?;
    let sid = parts.next()?.parse::<i32>().ok()?;
    Some((pgrp, sid))
}

fn proc_has_session_pgrp(pgid: i32, session: i32) -> bool {
    let dir = match std::fs::read_dir("/proc") {
        Ok(d) => d,
        Err(_) => return false,
    };
    for ent in dir.flatten() {
        let name = ent.file_name();
        let name = name.to_string_lossy();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let path = format!("/proc/{}/stat", name);
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => continue,
        };
        if let Some((p, s)) = parse_proc_stat_pgrp_sid(&text) {
            if p == pgid && s == session {
                return true;
            }
        }
    }
    false
}

#[derive(Clone, Copy)]
struct ProcEntry {
    pid: i32,
    pgrp: i32,
    sid: i32,
    state: u8,
    start_time: u64,
}

/// 解析 `/proc/<pid>/stat` 中定位与防 pid 复用所需字段：
/// state(3)、pgrp(5)、session(6)、starttime(22)。字段序号按 proc_pid_stat(5)；
/// 进程名含 `)` 时从最后一个 `)` 之后切分，与既有 pgid/sid 解析一致。
fn parse_proc_stat_entry(text: &str) -> Option<ProcEntry> {
    let close = text.rfind(')')?;
    let mut parts = text[close + 1..].split_whitespace();
    let state = parts.next()?.bytes().next()?;
    let _ppid = parts.next()?;
    let pgrp = parts.next()?.parse::<i32>().ok()?;
    let sid = parts.next()?.parse::<i32>().ok()?;
    // 后面还有 tty_nr..itrealvalue 共 15 项，starttime 位于 `)` 后第 20 个字段（下标 19）。
    let start_time = parts.nth(15)?.parse::<u64>().ok()?;
    Some(ProcEntry {
        pid: 0,
        pgrp,
        sid,
        state,
        start_time,
    })
}

fn session_members(session: i32, host_pid: i32) -> Vec<ProcEntry> {
    let mut out = Vec::new();
    if session <= 1 || session == host_pid {
        return out;
    }
    let dir = match std::fs::read_dir("/proc") {
        Ok(d) => d,
        Err(_) => return out,
    };
    for ent in dir.flatten() {
        let name = ent.file_name();
        let name = name.to_string_lossy();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let pid = match name.parse::<i32>() {
            Ok(p) if p > 1 && p != host_pid => p,
            _ => continue,
        };
        let path = format!("/proc/{}/stat", pid);
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => continue,
        };
        if let Some(mut entry) = parse_proc_stat_entry(&text) {
            if entry.sid == session {
                entry.pid = pid;
                out.push(entry);
            }
        }
    }
    out
}

/// Kill only processes proven (via /proc stat) to belong to this guest's
/// session `guest_pid` (created by setsid in pre_exec), never host/App/canary
/// or unrelated groups. Returns true if any member was observed.
fn signal_guest_session_kill(guest_pid: i32, host_pid: i32) -> bool {
    if guest_pid <= 1 || guest_pid == host_pid {
        return false;
    }
    let members = session_members(guest_pid, host_pid);
    if members.is_empty() {
        // Only fall back to the leader pid if its /proc entry still exists
        // (it has not been reaped, so its pid cannot have been recycled).
        if std::path::Path::new(&format!("/proc/{}", guest_pid)).exists() {
            // SAFETY: kill takes plain ints; guest_pid is a verified live pid.
            unsafe {
                let _ = ffi::kill(guest_pid, SIGKILL);
            }
            return true;
        }
        return false;
    }
    let mut pgrps: Vec<i32> = Vec::new();
    for m in &members {
        if m.pgrp > 1 && !pgrps.contains(&m.pgrp) {
            pgrps.push(m.pgrp);
        }
    }
    for pg in pgrps {
        // SAFETY: kill takes plain ints; pg is a pgrp observed in this session.
        unsafe {
            let _ = ffi::kill(-pg, SIGKILL);
        }
    }
    for m in &members {
        if m.state != b'Z' && m.state != b'X' {
            // SAFETY: kill takes plain ints; m.pid is a session member pid.
            unsafe {
                let _ = ffi::kill(m.pid, SIGKILL);
            }
        }
    }
    true
}

/// Kill and wait until no live member (and no orphan zombie besides
/// `ignore_pid`, the unreaped leader held by waitid WNOWAIT) remains in the
/// guest session, bounded by `budget`.
fn sweep_guest_session(guest_pid: i32, host_pid: i32, ignore_pid: Option<i32>, budget: Duration) {
    if guest_pid <= 1 || guest_pid == host_pid {
        return;
    }
    let deadline = Instant::now() + budget;
    loop {
        let members = session_members(guest_pid, host_pid);
        let relevant: Vec<ProcEntry> = members
            .into_iter()
            .filter(|m| Some(m.pid) != ignore_pid)
            .collect();
        if relevant.is_empty() {
            return;
        }
        let live: Vec<ProcEntry> = relevant
            .iter()
            .copied()
            .filter(|m| m.state != b'Z' && m.state != b'X')
            .collect();
        if live.is_empty() {
            // Orphan zombies are reaped by init/subreaper shortly; wait bounded.
            if Instant::now() >= deadline {
                return;
            }
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        signal_guest_session_kill(guest_pid, host_pid);
        if Instant::now() >= deadline {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn reaper_loop(
    mut child: Child,
    guest_pid: i32,
    host_pid: i32,
    exit_state: Arc<(Mutex<ExitCell>, Condvar)>,
) {
    if guest_pid > 1 && guest_pid != host_pid {
        let mut info = SigInfo { _raw: [0u8; 128] };
        loop {
            // SAFETY: info is a writable stack buffer; guest_pid is our child.
            let r = unsafe {
                ffi::waitid(
                    P_PID,
                    guest_pid as u32,
                    &mut info as *mut SigInfo,
                    WEXITED | WNOWAIT,
                )
            };
            if r == 0 {
                break;
            }
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        // Leader is zombie (still holds pid/pgid); clean the rest of its
        // session before reaping so PID/PGID cannot be recycled in between.
        sweep_guest_session(
            guest_pid,
            host_pid,
            Some(guest_pid),
            Duration::from_millis(2000),
        );
    }
    let status = child.wait().ok();
    if status.is_some() {
        sweep_guest_session(guest_pid, host_pid, None, Duration::from_millis(500));
    }
    let (lock, cv) = &*exit_state;
    let mut g = lock.lock().unwrap_or_else(|p| p.into_inner());
    g.status = status;
    g.done = true;
    cv.notify_all();
}

/// Spawn a host-side canary process in its own process group within the host
/// session (not the guest session), used by signal-ownership tests. The child
/// only calls async-signal-safe setpgid/pause after fork.
pub fn spawn_test_canary() -> io::Result<TestCanary> {
    // SAFETY: fork is safe here; both branches below use async-signal-safe calls
    // and the parent immediately wraps the pid in TestCanary.
    let pid = unsafe { ffi::fork() };
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    if pid == 0 {
        // SAFETY: child branch only calls async-signal-safe setpgid/signal/pause.
        unsafe {
            let _ = ffi::setpgid(0, 0);
            let _ = ffi::signal(SIGWINCH, canary_on_winch_exit as *const () as usize);
            loop {
                let _ = ffi::pause();
            }
        }
    }
    Ok(TestCanary { pid, reaped: false })
}

pub fn test_kill(pid: i32, sig: i32) -> i32 {
    // SAFETY: kill takes plain int arguments with no pointer lifetime concerns.
    unsafe { ffi::kill(pid, sig) }
}

/// Saturating `cells * cell_pixels` into the 16-bit winsize pixel field.
fn cell_pixels(cells: u16, cell: i32) -> u16 {
    if cell <= 0 {
        return 0;
    }
    let product = cells as i64 * cell as i64;
    product.min(u16::MAX as i64) as u16
}

impl Session {
    pub fn spawn(cfg: &SessionConfig, mirror_stdout: bool) -> io::Result<Self> {
        Self::spawn_inner(cfg, mirror_stdout, SpawnMode::Normal)
    }

    /// Test-fixture entry point for the fail-closed seat contract: the host
    /// corrupts the shared page magic before launch so the guest zdsv rejects
    /// the seat mapping. This does not expose any production seat fd to the guest.
    pub fn spawn_with_bad_seat_page(cfg: &SessionConfig, mirror_stdout: bool) -> io::Result<Self> {
        Self::spawn_inner(cfg, mirror_stdout, SpawnMode::BadSeatPage)
    }

    /// Test fixture: simulate pre_exec publishing guest_pid but failing to
    /// publish fg_pgid; the parent must unconditionally repair and verify both.
    pub fn spawn_with_partial_preexec_publish(
        cfg: &SessionConfig,
        mirror_stdout: bool,
    ) -> io::Result<Self> {
        Self::spawn_inner(cfg, mirror_stdout, SpawnMode::PartialPreExecPublish)
    }

    /// Test fixture: hold the seat page lock before spawn so pre_exec
    /// publication fails and spawn must fail closed without exec'ing a guest.
    pub fn spawn_with_locked_seat_page(
        cfg: &SessionConfig,
        mirror_stdout: bool,
    ) -> io::Result<Self> {
        Self::spawn_inner(cfg, mirror_stdout, SpawnMode::LockedBeforeSpawn)
    }

    /// Test fixture: launch through the same launcher/preload path without
    /// ZD_VSEAT_FD or the bootstrap seat fd, exercising the unconfigured guest.
    pub fn spawn_without_vseat(cfg: &SessionConfig, mirror_stdout: bool) -> io::Result<Self> {
        Self::spawn_inner(cfg, mirror_stdout, SpawnMode::NoVseat)
    }

    /// Test fixture: inject a failure at the reaper-thread creation boundary
    /// after the guest has been spawned. The spawn-failure cleanup path must
    /// kill the guest session, reap the leader and leave no zombie behind.
    /// This injects the error at the thread::Builder::spawn call boundary; it
    /// does not exhaust OS thread resources to induce a real EAGAIN.
    pub fn spawn_with_reaper_thread_failure(
        cfg: &SessionConfig,
        mirror_stdout: bool,
    ) -> io::Result<Self> {
        Self::spawn_inner(cfg, mirror_stdout, SpawnMode::ReaperThreadFail)
    }

    fn spawn_inner(cfg: &SessionConfig, mirror_stdout: bool, mode: SpawnMode) -> io::Result<Self> {
        if cfg.cwd.is_empty() || cfg.cwd.contains('\0') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "session cwd must not be empty or contain NUL",
            ));
        }
        if cfg.cell_width < 0 || cfg.cell_height < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "session cell dimensions must not be negative",
            ));
        }
        let seat = Arc::new(SharedSeat::create(&cfg.seat_file)?);
        match mode {
            SpawnMode::BadSeatPage => {
                // Controlled fault injection: corrupt the magic byte in the host's
                // shared page before the guest zdsv constructor validates it.
                // SAFETY: seat.map is a live PAGE_SIZE mapping owned by this host.
                unsafe { write_volatile(seat.map, b'X') };
                fence(Ordering::SeqCst);
            }
            SpawnMode::LockedBeforeSpawn => {
                seat.fault_lock_page_for_test();
            }
            _ => {}
        }
        let host_pid = std::process::id() as i32;
        let (master, slave) = UnixStream::pair()?;
        let (diag_read, diag_write) = if mode == SpawnMode::BadSeatPage {
            let (r, w) = UnixStream::pair()?;
            (Some(r), Some(w))
        } else {
            (None, None)
        };
        let slave_fd = slave.as_raw_fd();
        let seat_fd = seat.fd();
        let diag_fd = diag_write.as_ref().map(|w| w.as_raw_fd());
        let seat_for_pre = Arc::clone(&seat);
        let mut cmd = Command::new(&cfg.launcher);
        cmd.arg(&cfg.guest_path);
        cmd.args(&cfg.guest_args);
        cmd.current_dir(&cfg.cwd);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::null());
        cmd.env_clear();
        cmd.env(
            "PATH",
            "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        );
        cmd.env("HOME", "/root");
        cmd.env("TERM", "xterm-256color");
        cmd.env("LANG", "C.UTF-8");
        cmd.env("LC_ALL", "C.UTF-8");
        cmd.env("ZD_SV_ROOT", &cfg.root);
        cmd.env("ZD_SV_BINDS", &cfg.binds);
        // M6a 静态内嵌引擎链：preload 为空 ⇒ 不设置 LD_PRELOAD（引擎在启动器内）。
        if !cfg.preload.is_empty() {
            cmd.env("LD_PRELOAD", &cfg.preload);
        }
        if mode != SpawnMode::NoVseat {
            cmd.env(FD_ENV, BOOTSTRAP_FD.to_string());
        }
        if mode == SpawnMode::BadSeatPage {
            // Independent non-seat diagnostic fd: after the seat is failed the
            // guest cannot use stdout/stderr (seat stream must return -EIO).
            cmd.env("ZD_VSEAT_TEST_DIAG_FD", "199");
        }
        if !cfg.host_root.is_empty() {
            cmd.env("ZD_SV_HOST_ROOT", &cfg.host_root);
        }
        for (k, v) in &cfg.extra_env {
            cmd.env(k, v);
        }
        // SAFETY: pre_exec runs between fork and exec in the child; it only calls
        // async-signal-safe libc funcs and publishes the child pid to the shared page.
        unsafe {
            cmd.pre_exec(move || {
                // T35 A batch 3: the guest launcher becomes a dedicated session
                // and process-group leader (sid == pgid == pid == guest_pid), aligning
                // the virtual seat's control-terminal owner with zd_pty's setsid+pts
                // launch without implementing a kernel tty stack.
                if ffi::setsid() < 0 {
                    return Err(io::Error::last_os_error());
                }
                let pid = ffi::getpid();
                let partial = mode == SpawnMode::PartialPreExecPublish;
                seat_for_pre
                    .preexec_set_guest_pid(pid, partial)
                    .map_err(|e| io::Error::from_raw_os_error(-e))?;
                for fd in 0..3 {
                    if ffi::dup2(slave_fd, fd) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                if mode != SpawnMode::NoVseat && ffi::dup2(seat_fd, BOOTSTRAP_FD) < 0 {
                    return Err(io::Error::last_os_error());
                }
                if let Some(dfd) = diag_fd {
                    if ffi::dup2(dfd, 199) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;
        // Parent no longer needs slave; child owns its duped copies and the original
        // slave is CLOEXEC and closes at exec.
        drop(slave);
        if let Some(dw) = diag_write {
            drop(dw);
        }
        let guest_pid = child.id() as i32;
        // F8: never trust the child's publication blindly. Overwrite both fields
        // unconditionally, read them back, and kill/reap on failure.
        let repair = (|| -> Result<(), i32> {
            seat.write_guest_pid(guest_pid)?;
            seat.write_fg_pgid(guest_pid)?;
            let st = seat.read_state()?;
            if st.guest_pid != guest_pid || st.fg_pgid != guest_pid {
                return Err(-5);
            }
            Ok(())
        })();
        if let Err(e) = repair {
            if guest_pid > 1 && guest_pid != host_pid {
                // SAFETY: kill takes plain ints; guest_pid is the child we spawned.
                unsafe {
                    let _ = ffi::kill(-guest_pid, SIGKILL);
                    let _ = ffi::kill(guest_pid, SIGKILL);
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            sweep_guest_session(guest_pid, host_pid, None, Duration::from_millis(500));
            return Err(io::Error::from_raw_os_error(-e));
        }
        let output = Arc::new(OutputQueue::new(DEFAULT_OUTPUT_CAP));
        let exit_state: Arc<(Mutex<ExitCell>, Condvar)> =
            Arc::new((Mutex::new(ExitCell::default()), Condvar::new()));
        let master_read = match master.try_clone() {
            Ok(m) => m,
            Err(e) => {
                signal_guest_session_kill(guest_pid, host_pid);
                let _ = child.kill();
                let _ = child.wait();
                sweep_guest_session(guest_pid, host_pid, None, Duration::from_millis(500));
                return Err(e);
            }
        };
        let output_reader = Arc::clone(&output);
        let seat_reader = Arc::clone(&seat);
        let reader = thread::spawn(move || {
            reader_loop(master_read, seat_reader, output_reader, mirror_stdout);
        });
        let diag_reader = diag_read.map(|mut dr| {
            let output_diag = Arc::clone(&output);
            thread::spawn(move || {
                let mut buf = [0u8; 512];
                loop {
                    match dr.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => output_diag.push(&buf[..n]),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })
        });
        let exit_for_reaper = Arc::clone(&exit_state);
        let child_slot = Arc::new(Mutex::new(Some(child)));
        let reaper = if mode == SpawnMode::ReaperThreadFail {
            // Test-only synchronization: let the injected-failure test wait
            // until the guest has launched its background descendant before
            // forcing reaper thread creation to fail.
            if let Some(ready) = cfg
                .extra_env
                .iter()
                .find(|(k, _)| k == "ZD_VSEAT_REAPER_FAIL_READY")
                .map(|(_, v)| PathBuf::from(v))
            {
                let deadline = Instant::now() + Duration::from_secs(5);
                while !ready.exists() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            Err(io::Error::new(
                io::ErrorKind::Other,
                "injected reaper thread spawn failure",
            ))
        } else {
            let child_for_reaper = Arc::clone(&child_slot);
            thread::Builder::new()
                .name("vseat-reaper".into())
                .spawn(move || {
                    let child = child_for_reaper
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .take()
                        .expect("reaper thread owns the child");
                    reaper_loop(child, guest_pid, host_pid, exit_for_reaper)
                })
        };
        let reaper = match reaper {
            Ok(h) => h,
            Err(e) => {
                signal_guest_session_kill(guest_pid, host_pid);
                let _ = master.shutdown(std::net::Shutdown::Both);
                // On Builder::spawn failure the closure (and its Arc clone) is
                // dropped before spawn returns, so the parent still owns the
                // only Child handle. Reap the leader here instead of leaking a
                // zombie until host exit.
                let mut slot = child_slot.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(mut orphan) = slot.take() {
                    let _ = orphan.kill();
                    let _ = orphan.wait();
                }
                drop(slot);
                if let Some(h) = diag_reader {
                    let _ = h.join();
                }
                let _ = reader.join();
                sweep_guest_session(guest_pid, host_pid, None, Duration::from_millis(500));
                return Err(e);
            }
        };
        Ok(Session {
            seat,
            master,
            ldisc: LineDiscipline::new(),
            echo_post: OutputPost::new(),
            output,
            reader: Some(reader),
            diag_reader,
            reaper: Some(reaper),
            exit_state,
            exit_status: None,
            shutdown_done: false,
            input: Arc::new(InputQueue::new()),
            writer: None,
            pending_published: 0,
            flush_seq_seen: 0,
            guest_pid,
            host_pid,
        })
    }

    pub fn seat(&self) -> &Arc<SharedSeat> {
        &self.seat
    }

    pub fn snapshot_state(&self) -> Result<SeatState, i32> {
        self.seat.read_state()
    }

    pub fn fault_eof_ack_lock(&self) -> Result<(), i32> {
        self.seat.fault_eof_ack_lock_for_test()
    }

    pub fn fault_lock_page(&self) -> Result<(), i32> {
        self.seat.fault_lock_page_for_test();
        Ok(())
    }

    pub fn set_fg_pgid_for_test(&self, pgid: i32) -> Result<(), i32> {
        self.seat.write_fg_pgid(pgid)
    }

    /// True only when at least one live process group member belongs to the
    /// guest session created for this seat (setsid at spawn, guest cannot
    /// create another session while seat-configured).
    pub fn pgid_belongs_to_guest(&self, pgid: i32) -> bool {
        pgid > 1 && proc_has_session_pgrp(pgid, self.guest_pid)
    }

    fn check_guest_signal_target(&self, pgid: i32) -> Result<(), i32> {
        if pgid <= 1 {
            return Err(-3); // -ESRCH
        }
        if !self.pgid_belongs_to_guest(pgid) {
            return Err(-1); // -EPERM
        }
        Ok(())
    }

    /// 向归属于 guest session 的目标进程组发信号：逐成员 pidfd_open →
    /// 复核 starttime/pgrp/sid（防 pid 复用）→ pidfd_send_signal，消除
    /// `/proc` 归属检查与 `kill(-pgid)` 之间的 TOCTOU（目标被换成宿主/别的
    /// 会话进程组时不会误杀）。内核不支持 pidfd_open（ENOSYS）时才退回旧路径。
    fn signal_guest_pgid(&self, pgid: i32, sig: i32) -> Result<(), i32> {
        const SYS_PIDFD_SEND_SIGNAL: std::ffi::c_long = 424;
        const SYS_PIDFD_OPEN: std::ffi::c_long = 434;
        if pgid <= 1 {
            return Err(-3); // -ESRCH
        }
        let targets: Vec<ProcEntry> = session_members(self.guest_pid, self.host_pid)
            .into_iter()
            .filter(|m| m.pgrp == pgid)
            .collect();
        if targets.is_empty() {
            return Err(-1); // -EPERM
        }
        if targets
            .iter()
            .all(|m| m.state == b'Z' || m.state == b'X')
        {
            // 与旧 kill(-pgid, sig) 对仅剩僵尸成员的组返回成功保持兼容。
            return Ok(());
        }
        let mut sent = false;
        let mut last_err = -3i32; // -ESRCH
        let mut need_fallback = false;
        for m in &targets {
            if m.state == b'Z' || m.state == b'X' {
                continue;
            }
            // SAFETY: 传入 pid/0 两个标量参数；pidfd_open 不接触用户指针。
            let fd = unsafe {
                ffi::syscall(SYS_PIDFD_OPEN, m.pid as std::ffi::c_long, 0 as std::ffi::c_long)
            } as c_int;
            if fd < 0 {
                let errno = io::Error::last_os_error().raw_os_error().unwrap_or(5);
                if errno == 38 {
                    // ENOSYS：极旧内核无 pidfd_open，退回旧检查+kill 路径。
                    need_fallback = true;
                    break;
                }
                if errno == 3 {
                    // ESRCH：成员在枚举后已退出，继续尝试同组其它成员。
                    continue;
                }
                last_err = -errno;
                continue;
            }
            let recheck = std::fs::read_to_string(format!("/proc/{}/stat", m.pid))
                .ok()
                .and_then(|text| parse_proc_stat_entry(&text));
            let valid = matches!(
                recheck,
                Some(now)
                    if now.start_time == m.start_time
                        && now.pgrp == pgid
                        && now.sid == self.guest_pid
                        && now.state != b'Z'
                        && now.state != b'X'
            );
            if valid {
                // SAFETY: fd 是本函数刚打开的 pidfd；info 为 NULL、flags=0 合法。
                let rc = unsafe {
                    ffi::syscall(
                        SYS_PIDFD_SEND_SIGNAL,
                        fd as std::ffi::c_long,
                        sig as std::ffi::c_long,
                        null_mut::<c_void>(),
                        0 as std::ffi::c_long,
                    )
                } as c_int;
                if rc == 0 {
                    sent = true;
                } else {
                    let errno = io::Error::last_os_error().raw_os_error().unwrap_or(5);
                    if errno != 3 {
                        last_err = -errno;
                    }
                }
            }
            // SAFETY: fd 有效且只在本函数内持有。
            unsafe {
                ffi::close(fd);
            }
        }
        if need_fallback {
            self.check_guest_signal_target(pgid)?;
            // SAFETY: pgid 已通过 guest session 归属检查；回退路径只用于无 pidfd 的旧内核。
            let rc = unsafe { ffi::kill(-pgid, sig) };
            if rc < 0 {
                return Err(-(io::Error::last_os_error().raw_os_error().unwrap_or(5)));
            }
            return Ok(());
        }
        if sent {
            Ok(())
        } else {
            Err(last_err)
        }
    }

    fn ensure_input_writer(&mut self) -> Result<(), i32> {
        if self.writer.is_some() {
            return Ok(());
        }
        if self.shutdown_done {
            return Err(-5);
        }
        let stream = self
            .master
            .try_clone()
            .map_err(|e| -(e.raw_os_error().unwrap_or(5).abs()))?;
        let queue = Arc::clone(&self.input);
        let name = format!("vseat-w-{}", self.guest_pid);
        let handle = thread::Builder::new()
            .name(name)
            .spawn(move || input_writer_loop(stream, queue))
            .map_err(|e| -(e.raw_os_error().unwrap_or(11).abs()))?;
        self.writer = Some(handle);
        Ok(())
    }

    /// 非阻塞接受输入：行规程立即处理本次前缀，guest stdin 字节进入每 pane
    /// 有界队列，由独立 writer 线程用 `MSG_DONTWAIT` 写 master。返回实际接受
    /// 的字节数（0 表示队列满背压，部分值表示前缀已接受、调用方需重发余下）。
    pub fn try_feed_input(&mut self, bytes: &[u8]) -> Result<usize, i32> {
        if bytes.is_empty() {
            return Ok(0);
        }
        if self.shutdown_done {
            return Err(-5);
        }
        {
            let st = input_queue_lock(&self.input);
            if st.closed {
                return Err(-5);
            }
            if let Some(err) = st.failed {
                return Err(err);
            }
        }
        self.ensure_input_writer()?;
        let used = {
            let st = input_queue_lock(&self.input);
            if st.closed {
                return Err(-5);
            }
            if let Some(err) = st.failed {
                return Err(err);
            }
            st.pending.len().saturating_add(self.ldisc.pending_len())
        };
        if used >= INPUT_QUEUE_CAP_BYTES {
            return Ok(0);
        }
        let take = bytes.len().min(INPUT_QUEUE_CAP_BYTES - used);
        let slice = &bytes[..take];
        let st = self.seat.read_state()?;
        if st.flush_seq != self.flush_seq_seen {
            self.flush_seq_seen = st.flush_seq;
            // Guest TCFLSH/TCSETSF discarded the canonical line; force the
            // next pending_len publish even if the new length equals the old.
            self.pending_published = 0;
        }
        self.ldisc.note_flush_seq(st.flush_seq);
        let out = self.ldisc.process(slice, &st.termios);
        if !out.echo.is_empty() {
            let translated = self.echo_post.translate(&out.echo, &st.termios);
            self.output.push(&translated);
        }
        let pending = self.ldisc.pending_len();
        if pending != self.pending_published {
            self.seat.write_pending_len(pending as u32)?;
            self.pending_published = pending;
        }
        if !out.guest_bytes.is_empty() {
            let mut q = input_queue_lock(&self.input);
            if q.closed {
                return Err(-5);
            }
            if let Some(err) = q.failed {
                return Err(err);
            }
            q.pending.extend(out.guest_bytes.iter().copied());
            drop(q);
            self.input.ready.notify_one();
        }
        for _ in 0..out.eof_events {
            self.seat.bump_eof_seq()?;
        }
        for sig in out.signals {
            let fresh = self.seat.read_state()?.fg_pgid;
            self.signal_guest_pgid(fresh, sig)?;
        }
        Ok(take)
    }

    /// 阻塞兼容入口（旧 host 探针/测试使用）：循环接受全部输入并等待 writer
    /// 将已接受字节实际写入 master。JNI 候选路径使用 `try_feed_input`，不在
    /// 持有 SharedHost 锁期间调用本方法。
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), i32> {
        if bytes.is_empty() {
            let st = self.seat.read_state()?;
            if st.flush_seq != self.flush_seq_seen {
                self.flush_seq_seen = st.flush_seq;
                self.pending_published = 0;
            }
            self.ldisc.note_flush_seq(st.flush_seq);
            let _out = self.ldisc.process(&[], &st.termios);
            let pending = self.ldisc.pending_len();
            if pending != self.pending_published {
                self.seat.write_pending_len(pending as u32)?;
                self.pending_published = pending;
            }
            return Ok(());
        }
        let mut off = 0usize;
        while off < bytes.len() {
            let accepted = self.try_feed_input(&bytes[off..])?;
            if accepted > 0 {
                off += accepted;
                continue;
            }
            let mut st = input_queue_lock(&self.input);
            loop {
                if let Some(err) = st.failed {
                    return Err(err);
                }
                if st.closed || self.shutdown_done {
                    return Err(-5);
                }
                let used = st.pending.len().saturating_add(self.ldisc.pending_len());
                if used < INPUT_QUEUE_CAP_BYTES {
                    break;
                }
                let (ng, _) = self
                    .input
                    .drained
                    .wait_timeout(st, Duration::from_millis(10))
                    .unwrap_or_else(|p| p.into_inner());
                st = ng;
            }
        }
        let mut st = input_queue_lock(&self.input);
        loop {
            if let Some(err) = st.failed {
                return Err(err);
            }
            if st.closed || self.shutdown_done {
                return Err(-5);
            }
            if st.pending.is_empty() {
                return Ok(());
            }
            let (ng, _) = self
                .input
                .drained
                .wait_timeout(st, Duration::from_millis(10))
                .unwrap_or_else(|p| p.into_inner());
            st = ng;
        }
    }

    pub fn inject_intr(&mut self) -> Result<(), i32> {
        let t = self.seat.read_state()?.termios;
        let byte = if t.cc[crate::seat::VINTR] != 0 {
            t.cc[crate::seat::VINTR]
        } else {
            3
        };
        self.feed(&[byte])
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<(), i32> {
        let st = self.seat.read_state()?;
        let new_w = Winsize {
            rows,
            cols,
            xpixel: st.winsize.xpixel,
            ypixel: st.winsize.ypixel,
        };
        self.apply_winsize(st, new_w)
    }

    /// Resize while propagating cell pixel dimensions to the seat winsize
    /// (`xpixel = cols * cell_width`, `ypixel = rows * cell_height`).
    pub fn resize_with_cells(
        &mut self,
        rows: u16,
        cols: u16,
        cell_width: i32,
        cell_height: i32,
    ) -> Result<(), i32> {
        if cell_width < 0 || cell_height < 0 {
            return Err(-22);
        }
        let st = self.seat.read_state()?;
        let new_w = Winsize {
            rows,
            cols,
            xpixel: cell_pixels(cols, cell_width),
            ypixel: cell_pixels(rows, cell_height),
        };
        self.apply_winsize(st, new_w)
    }

    fn apply_winsize(&mut self, st: crate::seat::SeatState, new_w: Winsize) -> Result<(), i32> {
        if new_w != st.winsize {
            // Validate the guest signal target BEFORE mutating seat winsize:
            // if guest-tampered fg_pgid is invalid, fail closed without
            // leaving the seat geometry diverged from PaneManager's snapshot.
            self.check_guest_signal_target(st.fg_pgid)?;
            self.seat.write_winsize(&new_w)?;
            let fresh = match self.seat.read_state() {
                Ok(state) => state.fg_pgid,
                Err(rc) => {
                    // Roll back geometry on post-write read failure as well,
                    // so a failed resize never leaves seat winsize diverged
                    // from PaneManager's slot snapshot.
                    let _ = self.seat.write_winsize(&st.winsize);
                    return Err(rc);
                }
            };
            if let Err(rc) = self.signal_guest_pgid(fresh, SIGWINCH) {
                // Defensive rollback if fg_pgid is no longer a valid guest
                // target; keep fail-closed and preserve the old geometry.
                let _ = self.seat.write_winsize(&st.winsize);
                return Err(rc);
            }
        }
        Ok(())
    }

    pub fn output_bytes(&self) -> Vec<u8> {
        self.output.snapshot()
    }

    pub fn output_len(&self) -> usize {
        self.output.len()
    }

    pub fn output_cap(&self) -> usize {
        self.output.cap()
    }

    pub fn output_eof(&self) -> bool {
        self.output.is_eof()
    }

    pub fn take_output(&self, max: usize, timeout_ms: i32) -> TakeResult {
        self.output.take(max, timeout_ms)
    }

    pub fn try_take_output(&self, max: usize) -> TakeResult {
        self.output.take(max, 0)
    }

    pub fn output_since(&self, start: usize) -> Vec<u8> {
        let snap = self.output.snapshot();
        if start >= snap.len() {
            Vec::new()
        } else {
            snap[start..].to_vec()
        }
    }

    pub fn output_text(&self) -> String {
        String::from_utf8_lossy(&self.output_bytes()).into_owned()
    }

    pub fn wait_for_any(&self, needles: &[&str], timeout: Duration) -> Option<usize> {
        let deadline = Instant::now() + timeout;
        loop {
            let snap = self.output.snapshot();
            let text = String::from_utf8_lossy(&snap);
            for (i, n) in needles.iter().enumerate() {
                if text.contains(n) {
                    return Some(i);
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let left = deadline - now;
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
    }

    pub fn wait_for(&self, needle: &str, timeout: Duration) -> bool {
        self.wait_for_any(&[needle], timeout).is_some()
    }

    pub fn wait_for_after(&self, start: usize, needle: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let snap = self.output.snapshot();
            if snap.len() > start {
                let slice = String::from_utf8_lossy(&snap[start..]);
                if slice.contains(needle) {
                    return true;
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let left = deadline - now;
            std::thread::sleep(left.min(Duration::from_millis(10)));
        }
    }

    pub fn wait_closed(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.output.is_eof() {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let left = deadline - now;
            std::thread::sleep(left.min(Duration::from_millis(5)));
        }
    }

    fn exit_done(&self) -> bool {
        self.exit_state
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .done
    }

    pub fn wait_exit(&mut self, timeout: Duration) -> Option<ExitStatus> {
        if let Some(st) = self.exit_status {
            return Some(st);
        }
        let deadline = Instant::now() + timeout;
        let (lock, cv) = &*self.exit_state;
        let mut g = lock.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if g.done {
                let st = g.status;
                self.exit_status = st;
                drop(g);
                if let Some(h) = self.diag_reader.take() {
                    let _ = h.join();
                }
                return st;
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let left = deadline - now;
            let (ng, _) = cv.wait_timeout(g, left).unwrap_or_else(|p| p.into_inner());
            g = ng;
        }
    }

    pub fn exit_status(&self) -> Option<ExitStatus> {
        if self.exit_status.is_some() {
            return self.exit_status;
        }
        let g = self.exit_state.0.lock().unwrap_or_else(|p| p.into_inner());
        if g.done {
            g.status
        } else {
            None
        }
    }

    /// Kill the whole guest process group/session, stop the input writer,
    /// reap the leader and join reader/writer/diag/reaper threads. Idempotent;
    /// called by explicit shutdown and Drop.
    pub fn shutdown(&mut self) {
        if self.shutdown_done {
            return;
        }
        self.shutdown_done = true;
        input_queue_close(&self.input);
        if let Some(h) = self.writer.take() {
            let _ = h.join();
        }
        if !self.exit_done() {
            signal_guest_session_kill(self.guest_pid, self.host_pid);
        }
        let _ = self.master.shutdown(std::net::Shutdown::Both);
        if let Some(h) = self.reader.take() {
            let _ = h.join();
        }
        if let Some(h) = self.diag_reader.take() {
            let _ = h.join();
        }
        if let Some(h) = self.reaper.take() {
            let _ = h.join();
        }
        if self.exit_status.is_none() {
            let g = self.exit_state.0.lock().unwrap_or_else(|p| p.into_inner());
            if g.done {
                self.exit_status = g.status;
            }
        }
    }
}

fn exit_status_to_pane(st: ExitStatus) -> PaneExit {
    PaneExit {
        code: st.code(),
        signal: st.signal(),
    }
}

fn pane_seat_file(base: &str, id: PaneId) -> String {
    if base.is_empty() {
        format!("zd_vseat_pane{}.bin", id.raw())
    } else {
        format!("{}.pane{}", base, id.raw())
    }
}

impl PaneBackend for Session {
    type Config = SessionConfig;

    fn spawn(
        config: &Self::Config,
        spec: &PaneSpawnSpec,
        command: Option<&PaneCommand>,
    ) -> Result<Self, PaneError> {
        let mut cfg = config.clone();
        cfg.seat_file = pane_seat_file(&config.seat_file, spec.pane_id);
        if let Some(command) = command {
            cfg.guest_path = command.cmd.clone();
            cfg.guest_args = command.args.clone();
        }
        let mut session = Session::spawn_inner(&cfg, false, SpawnMode::Normal)
            .map_err(|e| PaneError::Backend(e.raw_os_error().unwrap_or(-5)))?;
        if let Err(rc) = session.resize_with_cells(
            spec.rows,
            spec.cols,
            spec.cell_width,
            spec.cell_height,
        ) {
            session.shutdown();
            return Err(PaneError::Backend(rc));
        }
        Ok(session)
    }

    fn feed(&mut self, bytes: &[u8]) -> Result<(), PaneError> {
        Session::feed(self, bytes).map_err(PaneError::Backend)
    }

    fn try_feed(&mut self, bytes: &[u8]) -> Result<usize, PaneError> {
        Session::try_feed_input(self, bytes).map_err(PaneError::Backend)
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<(), PaneError> {
        Session::resize(self, rows, cols).map_err(PaneError::Backend)
    }

    fn resize_with_cells(
        &mut self,
        rows: u16,
        cols: u16,
        cell_width: i32,
        cell_height: i32,
    ) -> Result<(), PaneError> {
        Session::resize_with_cells(self, rows, cols, cell_width, cell_height)
            .map_err(PaneError::Backend)
    }

    fn output_bytes(&self) -> Vec<u8> {
        Session::output_bytes(self)
    }

    fn take_output(&self, max: usize, timeout_ms: i32) -> TakeResult {
        Session::take_output(self, max, timeout_ms)
    }

    fn exit_status(&self) -> Option<PaneExit> {
        Session::exit_status(self).map(exit_status_to_pane)
    }

    fn wait_exit(&mut self, timeout: Duration) -> Option<PaneExit> {
        Session::wait_exit(self, timeout).map(exit_status_to_pane)
    }

    fn is_alive(&self) -> bool {
        Session::exit_status(self).is_none()
    }

    fn shutdown(&mut self) {
        Session::shutdown(self)
    }

    fn guest_pid(&self) -> i32 {
        self.guest_pid
    }
}

fn discard_socket_fd(fd: RawFd) {
    let mut buf = [0u8; 4096];
    loop {
        // SAFETY: fd is a live socket; buf is a valid stack buffer of buf.len().
        let n = unsafe { ffi::recv(fd, buf.as_mut_ptr() as *mut c_void, buf.len(), MSG_DONTWAIT) };
        if n <= 0 {
            break;
        }
    }
}

fn drain_socket_to_output(
    fd: RawFd,
    post: &mut OutputPost,
    seat: &SharedSeat,
    output: &OutputQueue,
    mirror_stdout: bool,
) {
    let mut buf = [0u8; 4096];
    loop {
        // SAFETY: fd is a live socket; buf is a valid stack buffer of buf.len().
        let n = unsafe { ffi::recv(fd, buf.as_mut_ptr() as *mut c_void, buf.len(), MSG_DONTWAIT) };
        if n <= 0 {
            break;
        }
        let t = seat.read_termios();
        let translated = post.translate(&buf[..n as usize], &t);
        if mirror_stdout {
            let mut out = io::stdout();
            let _ = out.write_all(&translated);
            let _ = out.flush();
        }
        output.push(&translated);
    }
}

fn reader_loop(
    mut stream: UnixStream,
    seat: Arc<SharedSeat>,
    output: Arc<OutputQueue>,
    mirror_stdout: bool,
) {
    let fd = stream.as_raw_fd();
    let mut post = OutputPost::new();
    let mut buf = [0u8; 4096];
    loop {
        if let Ok(st) = seat.read_state() {
            if st.output_flush_seq != st.output_flush_ack {
                output.clear();
                discard_socket_fd(fd);
                if seat.write_output_flush_ack(st.output_flush_seq).is_err() {
                    thread::sleep(Duration::from_millis(5));
                }
                continue;
            }
            if st.drain_seq != st.drain_ack {
                drain_socket_to_output(fd, &mut post, &seat, &output, mirror_stdout);
                if seat.write_drain_ack(st.drain_seq).is_err() {
                    thread::sleep(Duration::from_millis(5));
                }
                continue;
            }
            if st.output_flow != 0 {
                // TCXONC(TCOOFF): keep queued/socket output unread, but notice
                // peer close/HUP so Drop or guest exit cannot hang.
                let mut pfd = PollFd {
                    fd,
                    events: POLLIN | POLLHUP | POLLERR,
                    revents: 0,
                };
                // SAFETY: pfd is a valid stack PollFd with nfds=1 and zero timeout.
                let pr = unsafe { ffi::poll(&mut pfd as *mut PollFd, 1, 0) };
                if pr > 0 && (pfd.revents & (POLLHUP | POLLERR)) != 0 {
                    break;
                }
                let mut peek = [0u8; 1];
                // SAFETY: fd is a live socket; peek is a valid 1-byte stack buffer.
                let n = unsafe {
                    ffi::recv(
                        fd,
                        peek.as_mut_ptr() as *mut c_void,
                        1,
                        MSG_PEEK | MSG_DONTWAIT,
                    )
                };
                if n == 0 {
                    break;
                }
                if n < 0 {
                    let e = io::Error::last_os_error().raw_os_error();
                    if e != Some(11) && e != Some(4) {
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(10));
                continue;
            }
        }
        let mut pfd = PollFd {
            fd,
            events: POLLIN | POLLHUP | POLLERR,
            revents: 0,
        };
        // SAFETY: pfd is a valid stack PollFd with nfds=1 and a positive timeout.
        let pr = unsafe { ffi::poll(&mut pfd as *mut PollFd, 1, 20) };
        if pr < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if pr == 0 {
            continue;
        }
        // Re-check control state after poll before consuming data: TCOOFF or
        // TCOFLUSH/TCSBRK requested while data became readable must win.
        let st2 = seat.read_state().ok();
        if let Some(st2) = &st2 {
            if st2.output_flush_seq != st2.output_flush_ack
                || st2.drain_seq != st2.drain_ack
                || st2.output_flow != 0
            {
                continue;
            }
        }
        if (pfd.revents & POLLIN) != 0 {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let t = st2
                        .as_ref()
                        .map(|s| s.termios)
                        .unwrap_or_else(|| seat.read_termios());
                    let translated = post.translate(&buf[..n], &t);
                    if mirror_stdout {
                        let mut out = io::stdout();
                        let _ = out.write_all(&translated);
                        let _ = out.flush();
                    }
                    output.push(&translated);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        } else if (pfd.revents & (POLLHUP | POLLERR)) != 0 {
            break;
        }
    }
    output.mark_eof();
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Parse a raw Linux wait status into a human-readable token used in evidence.
pub fn describe_exit(st: ExitStatus) -> String {
    if let Some(code) = st.code() {
        format!("exit={}", code)
    } else if let Some(sig) = st.signal() {
        format!("signal={}", sig)
    } else {
        format!("raw={:?}", st.into_raw())
    }
}

/// Read the host process's own /proc/self/status seccomp summary.
pub fn read_self_seccomp_filters() -> Option<u32> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Seccomp_filters:") {
            return rest.trim().parse::<u32>().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::PaneManager;
    use std::sync::Arc;

    #[test]
    fn describe_exit_handles_signal_encoding() {
        // Can't construct ExitStatus on all platforms; just ensure helper exists.
        let _ = describe_exit;
    }

    #[test]
    fn bump_eof_seq_propagates_write_failure() {
        let seat = SharedSeat::create("/tmp/zd_vseat_test_seat_bump").unwrap();
        seat.fault_lock_page_for_test();
        assert_eq!(seat.bump_eof_seq(), Err(-16));
    }

    #[test]
    fn reaper_spawn_failure_kills_and_reaps_leader_no_zombie() {
        fn zombie_children_of_self() -> usize {
            let self_pid = std::process::id() as i32;
            let mut n = 0usize;
            let dir = match std::fs::read_dir("/proc") {
                Ok(d) => d,
                Err(_) => return 0,
            };
            for ent in dir.flatten() {
                let name = ent.file_name();
                let name = name.to_string_lossy();
                if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                let text = match std::fs::read_to_string(format!("/proc/{}/stat", name)) {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                let close = match text.rfind(')') {
                    Some(c) => c,
                    None => continue,
                };
                let mut parts = text[close + 1..].split_whitespace();
                let state = parts.next().and_then(|s| s.bytes().next());
                let ppid = parts.next().and_then(|s| s.parse::<i32>().ok());
                if state == Some(b'Z') && ppid == Some(self_pid) {
                    n += 1;
                }
            }
            n
        }
        let before = zombie_children_of_self();
        let shell = if cfg!(target_os = "android") {
            "/system/bin/sh"
        } else {
            "/bin/sh"
        };
        let cfg = SessionConfig {
            launcher: shell.to_string(),
            preload: String::new(),
            root: String::new(),
            binds: String::new(),
            host_root: String::new(),
            seat_file: format!("/tmp/zd_vseat_reaper_fail_{}.bin", std::process::id()),
            guest_path: "-c".to_string(),
            guest_args: vec!["sleep 30".to_string()],
            extra_env: Vec::new(),
            cwd: "/".to_string(),
            cell_width: 0,
            cell_height: 0,
        };
        let err = Session::spawn_with_reaper_thread_failure(&cfg, false)
            .err()
            .expect("injected reaper thread failure must fail spawn");
        assert!(err.to_string().contains("injected reaper thread"));
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if zombie_children_of_self() <= before {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "reaper spawn failure leaked a zombie child"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn resize_rejects_tampered_fg_pgid_and_preserves_geometry() {
        let shell = if cfg!(target_os = "android") {
            "/system/bin/sh"
        } else {
            "/bin/sh"
        };
        let cfg = SessionConfig {
            launcher: shell.to_string(),
            preload: String::new(),
            root: String::new(),
            binds: String::new(),
            host_root: String::new(),
            seat_file: format!("/tmp/zd_vseat_resize_{}.bin", std::process::id()),
            guest_path: "-c".to_string(),
            guest_args: vec!["sleep 30".to_string()],
            extra_env: Vec::new(),
            cwd: "/".to_string(),
            cell_width: 0,
            cell_height: 0,
        };
        let mut session = Session::spawn(&cfg, false).expect("spawn session");
        session.resize(20, 70).expect("initial resize");
        let before = session.snapshot_state().expect("snapshot");
        assert_eq!((before.winsize.rows, before.winsize.cols), (20, 70));
        session.set_fg_pgid_for_test(0).expect("tamper fg_pgid");
        assert_eq!(session.resize(33, 101), Err(-3));
        let after = session.snapshot_state().expect("snapshot after fail");
        assert_eq!((after.winsize.rows, after.winsize.cols), (20, 70));
        assert_eq!(after.winsize.xpixel, before.winsize.xpixel);
        assert_eq!(after.winsize.ypixel, before.winsize.ypixel);
        assert_eq!(after.fg_pgid, 0);
        // Remaining fail-closed, then restore legitimate ownership and resize.
        session
            .set_fg_pgid_for_test(session.guest_pid)
            .expect("restore fg_pgid");
        session.resize(33, 101).expect("resize after restore");
        let restored = session.snapshot_state().expect("snapshot after restore");
        assert_eq!((restored.winsize.rows, restored.winsize.cols), (33, 101));
        session.shutdown();
    }

    #[test]
    fn reaper_spawn_failure_cleans_guest_session_descendants() {
        fn proc_stat_sid(pid: i32) -> Option<i32> {
            let text = std::fs::read_to_string(format!("/proc/{}/stat", pid)).ok()?;
            let close = text.rfind(')')?;
            let mut parts = text[close + 1..].split_whitespace();
            let _state = parts.next()?;
            let _ppid = parts.next()?;
            let _pgrp = parts.next()?;
            parts.next()?.parse::<i32>().ok()
        }
        fn proc_alive_in_session(pid: i32, sid: i32) -> bool {
            let text = match std::fs::read_to_string(format!("/proc/{}/stat", pid)) {
                Ok(t) => t,
                Err(_) => return false,
            };
            let close = match text.rfind(')') {
                Some(c) => c,
                None => return false,
            };
            let mut parts = text[close + 1..].split_whitespace();
            let state = parts.next().and_then(|s| s.bytes().next());
            let _ppid = parts.next();
            let _pgrp = parts.next();
            let psid = parts.next().and_then(|s| s.parse::<i32>().ok());
            matches!(state, Some(b'R' | b'S' | b'D' | b'T' | b't')) && psid == Some(sid)
        }
        fn environ_contains(token: &str) -> bool {
            let dir = match std::fs::read_dir("/proc") {
                Ok(d) => d,
                Err(_) => return false,
            };
            for ent in dir.flatten() {
                let name = ent.file_name();
                let name = name.to_string_lossy();
                if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                if let Ok(env) = std::fs::read(format!("/proc/{}/environ", name)) {
                    if env
                        .split(|b| *b == 0)
                        .any(|entry| entry.starts_with(token.as_bytes()))
                    {
                        return true;
                    }
                }
            }
            false
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let token = format!("ZD_REAPER_DESC_{}_{}", std::process::id(), stamp);
        let base = std::env::temp_dir().join(format!(
            "zd_vseat_reaper_desc_{}_{}",
            std::process::id(),
            stamp
        ));
        let ready_path = base.with_extension("ready");
        let pid_path = base.with_extension("pid");
        let _ = std::fs::remove_file(&ready_path);
        let _ = std::fs::remove_file(&pid_path);
        let shell = if cfg!(target_os = "android") {
            "/system/bin/sh"
        } else {
            "/bin/sh"
        };
        let script = format!("sleep 30 & echo $! > {}; wait", pid_path.to_string_lossy());
        let cfg = SessionConfig {
            launcher: shell.to_string(),
            preload: String::new(),
            root: String::new(),
            binds: String::new(),
            host_root: String::new(),
            seat_file: format!("/tmp/zd_vseat_reaper_desc_{}.bin", std::process::id()),
            guest_path: "-c".to_string(),
            guest_args: vec![script],
            extra_env: vec![
                (
                    "ZD_VSEAT_REAPER_FAIL_READY".to_string(),
                    ready_path.to_string_lossy().into_owned(),
                ),
                ("ZD_VSEAT_REAPER_DESC_MARK".to_string(), token.clone()),
            ],
            cwd: "/".to_string(),
            cell_width: 0,
            cell_height: 0,
        };
        let spawn_thread = std::thread::spawn(move || {
            Session::spawn_with_reaper_thread_failure(&cfg, false)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let bg_pid = loop {
            if let Ok(text) = std::fs::read_to_string(&pid_path) {
                if let Ok(pid) = text.trim().parse::<i32>() {
                    break pid;
                }
            }
            assert!(
                Instant::now() < deadline,
                "guest did not launch background descendant before deadline"
            );
            thread::sleep(Duration::from_millis(10));
        };
        let sid = proc_stat_sid(bg_pid).expect("bg descendant stat");
        assert!(sid > 1);
        assert!(
            proc_alive_in_session(bg_pid, sid),
            "background descendant should be alive before injected failure"
        );
        assert!(
            environ_contains(&format!("ZD_VSEAT_REAPER_DESC_MARK={}", token)),
            "descendant environment marker should be present before failure"
        );
        std::fs::write(&ready_path, b"go").expect("release reaper failure hook");
        let result = spawn_thread.join().expect("spawn thread panicked");
        let err = result.expect_err("injected reaper failure must fail spawn");
        assert!(err.contains("injected reaper thread"));
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let still_alive = proc_alive_in_session(bg_pid, sid);
            let marker_left = environ_contains(&format!("ZD_VSEAT_REAPER_DESC_MARK={}", token));
            if !still_alive && !marker_left {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "reaper spawn failure left descendant pid={} alive={} marker={}",
                bg_pid,
                still_alive,
                marker_left
            );
            thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_file(&ready_path);
        let _ = std::fs::remove_file(&pid_path);
    }

    #[test]
    fn real_session_restart_failure_keeps_dead_slot_and_retries() {
        fn wait_proc_gone(pid: i32) -> bool {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                if !std::path::Path::new(&format!("/proc/{}", pid)).exists() {
                    return true;
                }
                if Instant::now() >= deadline {
                    return false;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        let shell = if cfg!(target_os = "android") {
            "/system/bin/sh"
        } else {
            "/bin/sh"
        };
        let cfg = SessionConfig {
            launcher: shell.to_string(),
            preload: String::new(),
            root: String::new(),
            binds: String::new(),
            host_root: String::new(),
            seat_file: format!("/tmp/zd_vseat_restart_real_{}.bin", std::process::id()),
            guest_path: "-c".to_string(),
            guest_args: vec!["sleep 30".to_string()],
            extra_env: Vec::new(),
            cwd: "/".to_string(),
            cell_width: 0,
            cell_height: 0,
        };
        let mut m = PaneManager::<Session>::new(cfg, 24, 80).expect("manager spawn");
        let main = PaneId::MAIN;
        let pid0 = m.snapshot(main).expect("snapshot").guest_pid;
        assert!(m.resize_pane(main, 30, 90).is_ok());
        // NUL in an argv string makes Command::spawn fail before any child is
        // created, exercising the real backend spawn-failure branch after the
        // old pane was shut down.
        let err = m.restart_pane(main, "bad\0cmd", &[]);
        assert_eq!(err, Err(PaneError::Backend(-5)));
        let snap = m.snapshot(main).expect("dead slot snapshot");
        assert!(!snap.alive);
        assert_eq!(snap.exit.and_then(|e| e.signal), Some(9));
        assert_eq!(snap.guest_pid, pid0);
        assert_eq!((snap.rows, snap.cols), (30, 90));
        assert!(snap.focused);
        assert_eq!(m.focused(), Some(main));
        assert_eq!(m.pane_count(), 1);
        assert!(
            wait_proc_gone(pid0),
            "old leader must be reaped before spawn failure returns"
        );
        // Retry on the same manager after the transient failure.
        let info = m
            .restart_pane(main, "-c", &["sleep 30".to_string()])
            .expect("retry restart");
        assert_eq!(info.pane_id, main);
        assert_ne!(info.pid, pid0);
        let snap2 = m.snapshot(main).expect("recovered snapshot");
        assert!(snap2.alive);
        assert_eq!(snap2.guest_pid, info.pid);
        assert_eq!((snap2.rows, snap2.cols), (30, 90));
        assert_eq!(m.focused(), Some(main));
        m.shutdown();
        assert!(wait_proc_gone(info.pid), "restarted leader must be reaped");
    }

    #[test]
    fn parse_proc_stat_entry_extracts_state_pgrp_sid_starttime() {
        let line = "1234 (sh) S 1200 1300 1301 34816 1300 4194304 1 0 0 0 1 2 0 0 20 0 1 0 987654321 12345 67890";
        let e = parse_proc_stat_entry(line).expect("parse stat");
        assert_eq!(e.state, b'S');
        assert_eq!(e.pgrp, 1300);
        assert_eq!(e.sid, 1301);
        assert_eq!(e.start_time, 987654321);
        // 进程名里带 ")" 仍按最后一个 ")" 切分。
        let weird = "77 (a)b) R 1 77 77 0 -1 4194304 0 0 0 0 0 0 0 0 20 0 1 0 42 0 0";
        let w = parse_proc_stat_entry(weird).expect("parse weird comm");
        assert_eq!((w.state, w.pgrp, w.sid, w.start_time), (b'R', 77, 77, 42));
    }

    #[test]
    fn pidfd_signal_rejects_foreign_pgid_and_accepts_guest_pgid() {
        let shell = if cfg!(target_os = "android") {
            "/system/bin/sh"
        } else {
            "/bin/sh"
        };
        let cfg = SessionConfig {
            launcher: shell.to_string(),
            preload: String::new(),
            root: String::new(),
            binds: String::new(),
            host_root: String::new(),
            seat_file: format!("/tmp/zd_vseat_pidfd_{}.bin", std::process::id()),
            guest_path: "-c".to_string(),
            guest_args: vec!["sleep 30".to_string()],
            extra_env: Vec::new(),
            cwd: "/".to_string(),
            cell_width: 0,
            cell_height: 0,
        };
        let mut session = Session::spawn(&cfg, false).expect("spawn session");
        let mut canary = spawn_test_canary().expect("spawn canary");
        let cpid = canary.id() as i32;
        // 给宿主侧的 canary 设成前景组也不得被当成 guest 成员发信号。
        assert_eq!(session.signal_guest_pgid(cpid, 0), Err(-1));
        assert!(canary.is_alive(), "foreign canary must not receive guest signal");
        // 0 号信号只做存在/权限检查，验证 guest 组走 pidfd 路径成功。
        assert_eq!(session.signal_guest_pgid(session.guest_pid, 0), Ok(()));
        assert_eq!(test_kill(cpid, 9), 0);
        let _ = canary.wait();
        session.shutdown();
    }

    #[test]
    fn canary_is_alive_reaps_zombie_as_dead() {
        let mut canary = spawn_test_canary().expect("spawn canary");
        assert!(canary.is_alive());
        let pid = canary.id() as i32;
        assert_eq!(test_kill(pid, 9), 0);
        // Poll briefly for exit; zombie must be reported dead via WNOHANG reap.
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut alive = true;
        while Instant::now() < deadline {
            if !canary.is_alive() {
                alive = false;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive, "zombie/live canary was not reported dead");
        assert!(!canary.is_alive());
        canary
            .wait()
            .expect("wait after WNOHANG reap is idempotent");
    }

    #[test]
    fn seqlock_concurrent_writer_reader_never_torn() {
        let seat = Arc::new(SharedSeat::create("/tmp/zd_vseat_test_seat_seq").unwrap());
        // Make the pre-thread state satisfy the same invariant as every writer
        // iteration; otherwise the first validated read can observe the seat's
        // heterogeneous default termios and fail spuriously.
        let mut init = Termios::default_linux_tty();
        init.iflag = 0x5a5a_a5a5;
        init.lflag = init.iflag;
        seat.write_termios(&init).unwrap();
        let writer = Arc::clone(&seat);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_w = Arc::clone(&stop);
        let t = std::thread::spawn(move || {
            for i in 0..20000u32 {
                let mut t = Termios::default_linux_tty();
                let marker = i.wrapping_mul(2654435761);
                t.iflag = marker;
                t.lflag = marker;
                t.cc[0] = (i & 0xff) as u8;
                let _ = writer.write_field(crate::seat::OFF_TERMIOS, &t.to_bytes());
            }
            stop_w.store(true, Ordering::Release);
        });
        let mut reads = 0u32;
        while !stop.load(Ordering::Acquire) || reads < 2000 {
            if let Ok(st) = seat.read_state() {
                // Both fields are written from one 36-byte field payload; a
                // validated seqlock read must observe a consistent payload.
                assert_eq!(st.termios.iflag, st.termios.lflag);
                reads += 1;
            }
            if reads >= 4000 && stop.load(Ordering::Acquire) {
                break;
            }
        }
        t.join().unwrap();
        assert!(reads > 0);
    }
}
