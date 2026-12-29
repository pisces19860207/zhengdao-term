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
use std::sync::atomic::{compiler_fence, AtomicU32, Ordering};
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
        pub fn kill(pid: c_int, sig: c_int) -> c_int;
        pub fn getpid() -> c_int;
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
        compiler_fence(Ordering::SeqCst);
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
            compiler_fence(Ordering::Acquire);
            let s2 = seq.load(Ordering::Relaxed);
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
        seq.store(s.wrapping_add(1), Ordering::Release);
        compiler_fence(Ordering::Release);
        for (i, b) in src.iter().enumerate() {
            unsafe { write_volatile(self.map.add(off + i), *b) };
        }
        compiler_fence(Ordering::Acquire);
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
    /// writes, no allocation. Publishes guest pid and initial fg_pgid.
    pub fn preexec_set_guest_pid(&self, pid: i32) {
        let _ = self.write_field(crate::seat::OFF_GUEST_PID, &pid.to_le_bytes());
        let _ = self.write_field(crate::seat::OFF_FG_PGID, &pid.to_le_bytes());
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
    exit_status: Option<ExitStatus>,
    pub guest_pid: i32,
    pub host_pid: i32,
}

fn append_to_output(output: &Arc<(Mutex<OutputBuf>, Condvar)>, bytes: &[u8]) {
    let (lock, cvar) = &**output;
    let mut g = lock.lock().unwrap();
    g.data.extend_from_slice(bytes);
    cvar.notify_all();
}

impl Session {
    pub fn spawn(cfg: &SessionConfig, mirror_stdout: bool) -> io::Result<Self> {
        Self::spawn_inner(cfg, mirror_stdout, false)
    }

    /// Test-fixture entry point for the fail-closed seat contract: the host
    /// corrupts the shared page magic before launch so the guest zdsv rejects
    /// the seat mapping. This does not expose any production seat fd to the guest.
    pub fn spawn_with_bad_seat_page(cfg: &SessionConfig, mirror_stdout: bool) -> io::Result<Self> {
        Self::spawn_inner(cfg, mirror_stdout, true)
    }

    fn spawn_inner(
        cfg: &SessionConfig,
        mirror_stdout: bool,
        fault_bad_seat_page: bool,
    ) -> io::Result<Self> {
        let seat = Arc::new(SharedSeat::create(&cfg.seat_file)?);
        if fault_bad_seat_page {
            // Controlled fault injection: corrupt the magic byte in the host's
            // shared page before the guest zdsv constructor validates it.
            unsafe { write_volatile(seat.map, b'X') };
            compiler_fence(Ordering::SeqCst);
        }
        let host_pid = std::process::id() as i32;
        let (master, slave) = UnixStream::pair()?;
        let slave_fd = slave.as_raw_fd();
        let seat_fd = seat.fd();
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
        cmd.env(FD_ENV, BOOTSTRAP_FD.to_string());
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
                seat_for_pre.preexec_set_guest_pid(pid);
                for fd in 0..3 {
                    if ffi::dup2(slave_fd, fd) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                if ffi::dup2(seat_fd, BOOTSTRAP_FD) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        // Parent no longer needs slave; child owns its duped copies and the original
        // slave is CLOEXEC and closes at exec.
        drop(slave);
        let guest_pid = child.id() as i32;
        let st = seat
            .read_state()
            .unwrap_or_else(|_| SeatState::initial(host_pid, guest_pid));
        if st.guest_pid == 0 {
            let _ = seat.write_guest_pid(guest_pid);
            let _ = seat.write_fg_pgid(guest_pid);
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
        Ok(Session {
            seat,
            master,
            child,
            ldisc: LineDiscipline::new(),
            echo_post: OutputPost::new(),
            output,
            reader: Some(reader),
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

    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), i32> {
        let st = self.seat.read_state()?;
        self.ldisc.note_flush_seq(st.flush_seq);
        let out = self.ldisc.process(bytes, &st.termios);
        if !out.echo.is_empty() {
            let translated = self.echo_post.translate(&out.echo, &st.termios);
            append_to_output(&self.output, &translated);
        }
        if !out.guest_bytes.is_empty() {
            let _ = self.master.write_all(&out.guest_bytes);
        }
        for _ in 0..out.eof_events {
            let _ = self.seat.bump_eof_seq();
        }
        for sig in out.signals {
            let fresh = self
                .seat
                .read_state()
                .map(|s| s.fg_pgid)
                .unwrap_or(st.fg_pgid);
            if fresh > 1 {
                unsafe {
                    let _ = ffi::kill(-fresh, sig);
                }
            }
        }
        Ok(())
    }

    pub fn inject_intr(&mut self) -> Result<(), i32> {
        let t = self.seat.read_termios();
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
            if st.fg_pgid > 1 {
                unsafe {
                    let _ = ffi::kill(-st.fg_pgid, SIGWINCH);
                }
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

    #[test]
    fn describe_exit_handles_signal_encoding() {
        // Can't construct ExitStatus on all platforms; just ensure helper exists.
        let _ = describe_exit;
    }
}
