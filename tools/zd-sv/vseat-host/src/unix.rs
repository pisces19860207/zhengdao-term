// 证道终端第一方原型 · zd_vseat host Unix/Android 运行时（socketpair/seat/fork-exec/回收）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 第一方 Rust，零第三方 crate；仅用于 T35 A vseat 原型候选验证。
#![cfg(unix)]

use crate::ldisc::{LineDiscipline, OutputPost, SIGWINCH};
use crate::seat::{
    decode_page, encode_page, SeatState, Termios, Winsize, BOOTSTRAP_FD, FD_ENV, PAGE_SIZE,
    TERMIOS_SIZE, WINSIZE_SIZE,
};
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

mod ffi {
    use super::{c_char, c_int, c_void};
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
        pub fn signal(signum: c_int, handler: usize) -> usize;
        pub fn _exit(status: c_int) -> !;
    }
}

extern "C" fn canary_on_winch_exit(_sig: c_int) {
    // Async-signal-safe exit: lets ownership tests observe a leaked SIGWINCH
    // even though the default SIGWINCH disposition is ignore.
    unsafe { ffi::_exit(42) }
}

/// Host-side canary process created by fork (no exec, so it works under the
/// Android app domain without depending on /system/bin/sleep SELinux rules).
pub struct TestCanary {
    pid: i32,
}

impl TestCanary {
    pub fn id(&self) -> u32 {
        self.pid as u32
    }

    pub fn wait(&mut self) -> io::Result<()> {
        let mut status: c_int = 0;
        loop {
            let r = unsafe { ffi::waitpid(self.pid, &mut status, 0) };
            if r < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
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
        file.set_len(PAGE_SIZE as u64)?;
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
        let seat = SharedSeat {
            map: ptr as *mut u8,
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
        for _ in 0..1024 {
            let s1 = seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            for (i, slot) in dst.iter_mut().enumerate() {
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
        }
        Err(-5) // -EIO
    }

    fn write_field(&self, off: usize, src: &[u8]) -> Result<(), i32> {
        let lock = atomic_at(self.map, crate::seat::OFF_LOCK);
        let mut got = false;
        for _ in 0..10000 {
            if lock
                .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                got = true;
                break;
            }
            std::hint::spin_loop();
        }
        if !got {
            return Err(-16); // -EBUSY
        }
        let seq = atomic_at(self.map, crate::seat::OFF_SEQ);
        let s = seq.load(Ordering::Relaxed);
        seq.store(s.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (i, b) in src.iter().enumerate() {
            unsafe { write_volatile(self.map.add(off + i), *b) };
        }
        fence(Ordering::Release);
        seq.store(s.wrapping_add(2), Ordering::Release);
        lock.store(0, Ordering::Release);
        Ok(())
    }

    pub fn read_state(&self) -> Result<SeatState, i32> {
        // One seqlock read covers offsets OFF_TERMIOS .. OFF_EOF_ACK+4 (72 bytes).
        let mut buf = [0u8; 72];
        self.read_field(crate::seat::OFF_TERMIOS, &mut buf)?;
        let mut tb = [0u8; TERMIOS_SIZE];
        tb.copy_from_slice(&buf[0..TERMIOS_SIZE]);
        let mut wb = [0u8; WINSIZE_SIZE];
        wb.copy_from_slice(&buf[40..48]);
        let rd_i32 = |o: usize| i32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
        Ok(SeatState {
            termios: Termios::from_bytes(&tb),
            winsize: Winsize::from_bytes(&wb),
            fg_pgid: rd_i32(48),
            flush_seq: u32::from_le_bytes(buf[52..56].try_into().unwrap()),
            host_pid: rd_i32(56),
            guest_pid: rd_i32(60),
            eof_seq: u32::from_le_bytes(buf[64..68].try_into().unwrap()),
            eof_ack: u32::from_le_bytes(buf[68..72].try_into().unwrap()),
        })
    }

    /// Publishes one empty-buffer VEOF event to the guest read trap. The guest
    /// consumes it by advancing OFF_EOF_ACK; ordering is seq==ack.
    pub fn bump_eof_seq(&self) -> Result<(), i32> {
        let st = self.read_state()?;
        self.write_field(
            crate::seat::OFF_EOF_SEQ,
            &st.eof_seq.wrapping_add(1).to_le_bytes(),
        )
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

    /// Runs in the forked child before exec: only async-signal-safe atomics/volatile
    /// writes, no allocation. Publishes guest pid and initial fg_pgid. A failed
    /// publication is returned to pre_exec so spawn fails instead of exec'ing a
    /// guest with an unowned/stale seat state.
    pub fn preexec_set_guest_pid(&self, pid: i32, partial: bool) -> Result<(), i32> {
        self.write_field(crate::seat::OFF_GUEST_PID, &pid.to_le_bytes())?;
        if !partial {
            self.write_field(crate::seat::OFF_FG_PGID, &pid.to_le_bytes())?;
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
}

struct OutputBuf {
    data: Vec<u8>,
    closed: bool,
}

pub struct Session {
    seat: Arc<SharedSeat>,
    master: UnixStream,
    child: Child,
    ldisc: LineDiscipline,
    echo_post: OutputPost,
    output: Arc<(Mutex<OutputBuf>, Condvar)>,
    reader: Option<JoinHandle<()>>,
    diag_reader: Option<JoinHandle<()>>,
    exit_status: Option<ExitStatus>,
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
}

fn append_to_output(output: &Arc<(Mutex<OutputBuf>, Condvar)>, bytes: &[u8]) {
    let (lock, cvar) = &**output;
    let mut g = lock.lock().unwrap();
    g.data.extend_from_slice(bytes);
    cvar.notify_all();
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

/// Spawn a host-side canary process in its own process group within the host
/// session (not the guest session), used by signal-ownership tests. The child
/// only calls async-signal-safe setpgid/pause after fork.
pub fn spawn_test_canary() -> io::Result<TestCanary> {
    let pid = unsafe { ffi::fork() };
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    if pid == 0 {
        unsafe {
            let _ = ffi::setpgid(0, 0);
            let _ = ffi::signal(SIGWINCH, canary_on_winch_exit as *const () as usize);
            loop {
                let _ = ffi::pause();
            }
        }
    }
    Ok(TestCanary { pid })
}

pub fn test_kill(pid: i32, sig: i32) -> i32 {
    unsafe { ffi::kill(pid, sig) }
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

    fn spawn_inner(cfg: &SessionConfig, mirror_stdout: bool, mode: SpawnMode) -> io::Result<Self> {
        let seat = Arc::new(SharedSeat::create(&cfg.seat_file)?);
        match mode {
            SpawnMode::BadSeatPage => {
                // Controlled fault injection: corrupt the magic byte in the host's
                // shared page before the guest zdsv constructor validates it.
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
        cmd.env("LD_PRELOAD", &cfg.preload);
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
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::from_raw_os_error(-e));
        }
        let output = Arc::new((
            Mutex::new(OutputBuf {
                data: Vec::new(),
                closed: false,
            }),
            Condvar::new(),
        ));
        let master_read = master.try_clone()?;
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
                        Ok(n) => append_to_output(&output_diag, &buf[..n]),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })
        });
        Ok(Session {
            seat,
            master,
            child,
            ldisc: LineDiscipline::new(),
            echo_post: OutputPost::new(),
            output,
            reader: Some(reader),
            diag_reader,
            exit_status: None,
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

    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), i32> {
        let st = self.seat.read_state()?;
        self.ldisc.note_flush_seq(st.flush_seq);
        let out = self.ldisc.process(bytes, &st.termios);
        if !out.echo.is_empty() {
            let translated = self.echo_post.translate(&out.echo, &st.termios);
            append_to_output(&self.output, &translated);
        }
        if !out.guest_bytes.is_empty() {
            self.master
                .write_all(&out.guest_bytes)
                .map_err(|e| -(e.raw_os_error().unwrap_or(5)))?;
        }
        for _ in 0..out.eof_events {
            self.seat.bump_eof_seq()?;
        }
        for sig in out.signals {
            let fresh = self.seat.read_state()?.fg_pgid;
            self.check_guest_signal_target(fresh)?;
            let rc = unsafe { ffi::kill(-fresh, sig) };
            if rc < 0 {
                return Err(-(io::Error::last_os_error().raw_os_error().unwrap_or(5)));
            }
        }
        Ok(())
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
        if new_w != st.winsize {
            self.seat.write_winsize(&new_w)?;
            let fresh = self.seat.read_state()?.fg_pgid;
            self.check_guest_signal_target(fresh)?;
            let rc = unsafe { ffi::kill(-fresh, SIGWINCH) };
            if rc < 0 {
                return Err(-(io::Error::last_os_error().raw_os_error().unwrap_or(5)));
            }
        }
        Ok(())
    }

    pub fn output_bytes(&self) -> Vec<u8> {
        let (lock, _) = &*self.output;
        lock.lock().unwrap().data.clone()
    }

    pub fn output_len(&self) -> usize {
        let (lock, _) = &*self.output;
        lock.lock().unwrap().data.len()
    }

    pub fn output_since(&self, start: usize) -> Vec<u8> {
        let (lock, _) = &*self.output;
        let g = lock.lock().unwrap();
        if start >= g.data.len() {
            Vec::new()
        } else {
            g.data[start..].to_vec()
        }
    }

    pub fn output_text(&self) -> String {
        String::from_utf8_lossy(&self.output_bytes()).into_owned()
    }

    pub fn wait_for_any(&self, needles: &[&str], timeout: Duration) -> Option<usize> {
        let deadline = Instant::now() + timeout;
        let (lock, cvar) = &*self.output;
        let mut g = lock.lock().unwrap();
        loop {
            let text = String::from_utf8_lossy(&g.data);
            for (i, n) in needles.iter().enumerate() {
                if text.contains(n) {
                    return Some(i);
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (ng, _) = cvar.wait_timeout(g, deadline - now).unwrap();
            g = ng;
        }
    }

    pub fn wait_for(&self, needle: &str, timeout: Duration) -> bool {
        self.wait_for_any(&[needle], timeout).is_some()
    }

    pub fn wait_for_after(&self, start: usize, needle: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let (lock, cvar) = &*self.output;
        let mut g = lock.lock().unwrap();
        loop {
            if g.data.len() > start {
                let slice = String::from_utf8_lossy(&g.data[start..]);
                if slice.contains(needle) {
                    return true;
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (ng, _) = cvar.wait_timeout(g, deadline - now).unwrap();
            g = ng;
        }
    }

    pub fn wait_closed(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let (lock, cvar) = &*self.output;
        let mut g = lock.lock().unwrap();
        loop {
            if g.closed {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (ng, _) = cvar.wait_timeout(g, deadline - now).unwrap();
            g = ng;
        }
    }

    pub fn wait_exit(&mut self, timeout: Duration) -> Option<ExitStatus> {
        if let Some(st) = self.exit_status {
            return Some(st);
        }
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.try_wait() {
                Ok(Some(st)) => {
                    self.exit_status = Some(st);
                    if let Some(h) = self.diag_reader.take() {
                        let _ = h.join();
                    }
                    return Some(st);
                }
                Ok(None) => {}
                Err(_) => return None,
            }
            if Instant::now() >= deadline {
                return None;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn exit_status(&self) -> Option<ExitStatus> {
        self.exit_status
    }
}

fn reader_loop(
    mut stream: UnixStream,
    seat: Arc<SharedSeat>,
    output: Arc<(Mutex<OutputBuf>, Condvar)>,
    mirror_stdout: bool,
) {
    let mut post = OutputPost::new();
    let mut buf = [0u8; 4096];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let t = seat.read_termios();
                let translated = post.translate(&buf[..n], &t);
                if mirror_stdout {
                    let mut out = io::stdout();
                    let _ = out.write_all(&translated);
                    let _ = out.flush();
                }
                append_to_output(&output, &translated);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let (lock, cvar) = &*output;
    let mut g = lock.lock().unwrap();
    g.closed = true;
    cvar.notify_all();
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.exit_status.is_none() {
            if let Ok(None) = self.child.try_wait() {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
        let _ = self.master.shutdown(std::net::Shutdown::Both);
        if let Some(h) = self.reader.take() {
            let _ = h.join();
        }
        if let Some(h) = self.diag_reader.take() {
            let _ = h.join();
        }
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
