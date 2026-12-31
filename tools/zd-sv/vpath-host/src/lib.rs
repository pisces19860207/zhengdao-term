// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 证道终端虚径（zd_sv）生产等价会话宿主候选（P0-3，默认不接入生产）。
//!
//! 复用仓库第一方 `zd_pty` 做 PTY/fork/exec（与生产 `rust/session` 使用同一 `pty::spawn`），
//! 按生产 `SessionHost` 语义实现单 pane 会话生命周期：
//! - 初始 rows/cols/cell 像素经 `zd_pty::pty::spawn` 写入 TIOCSWINSZ；
//! - 读线程 200ms poll + 256 KiB 有界输出队列，EOF 可观测；
//! - 回收线程先 `waitid(WEXITED|WNOWAIT)` 等 leader 退出，再 SIGKILL 整个进程组，最后
//!   `waitpid` 回收，避免 `cmd &` 后台残留（`target_os = "linux" | "android"` 同语义）；
//! - `shutdown/destroy` 幂等：杀进程组、join 读/回收线程、关闭 fd，Drop 兜底；
//! - 退出码语义与生产一致：0..=255 正常退出，负值为信号号，`zd_pty::winsize::WAIT_FAILED`
//!   表示回收失败（调用方不得当成 exit 0）。
//!
//! 注意：本 crate 不改 `rust/session`（与下一单虚席接线共享的文件）；下一单可将
//! `zd_vpath_launch` 的 `LaunchPlan` 直接喂给 `rust/session`/虚席 host，或复用本候选会话层。
//! 与生产 `SessionHost` 的差异仅在范围：本候选单 pane；多 pane/split/focus 仍由会话管理层负责。

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use zd_vpath_launch as launch;
pub use zd_vpath_launch::{LaunchConfig, LaunchPlan, LaunchRequest};

pub const OUTPUT_QUEUE_CAP: usize = 256 * 1024;
pub const READER_POLL_MS: i32 = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    InvalidSpec(String),
    Spawn(String),
    Io(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostError::InvalidSpec(s) => write!(f, "invalid spec: {s}"),
            HostError::Spawn(s) => write!(f, "spawn: {s}"),
            HostError::Io(s) => write!(f, "io: {s}"),
        }
    }
}

impl std::error::Error for HostError {}

#[derive(Debug, Clone)]
pub struct SessionSpec {
    pub plan: LaunchPlan,
    pub cols: u16,
    pub rows: u16,
    pub cell_width: i32,
    pub cell_height: i32,
}

impl SessionSpec {
    pub fn from_plan(
        plan: LaunchPlan,
        cols: u16,
        rows: u16,
        cell_width: i32,
        cell_height: i32,
    ) -> Result<Self, HostError> {
        if cols == 0 || rows == 0 {
            return Err(HostError::InvalidSpec(format!(
                "rows/cols 必须 > 0，实际 rows={rows} cols={cols}"
            )));
        }
        if cell_width < 0 || cell_height < 0 {
            return Err(HostError::InvalidSpec(format!(
                "cell_width/cell_height 不能为负，实际 {cell_width}x{cell_height}"
            )));
        }
        Ok(Self {
            plan,
            cols,
            rows,
            cell_width,
            cell_height,
        })
    }

    pub fn cmd(&self) -> &str {
        &self.plan.cmd
    }
    pub fn cwd(&self) -> &str {
        &self.plan.cwd
    }
    pub fn args(&self) -> &[String] {
        &self.plan.args
    }
    pub fn env(&self) -> &[String] {
        &self.plan.env
    }
}

struct OutputQueue {
    state: Mutex<QueueState>,
    cv: Condvar,
    cap: usize,
}

struct QueueState {
    buf: VecDeque<u8>,
    eof: bool,
}

impl OutputQueue {
    fn new(cap: usize) -> Self {
        Self {
            state: Mutex::new(QueueState {
                buf: VecDeque::new(),
                eof: false,
            }),
            cv: Condvar::new(),
            cap: cap.max(1),
        }
    }

    fn push(&self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        st.buf.extend(data.iter().copied());
        // 有界队列：溢出丢最旧的字节（与生产 OutputQueue 的截断方向保持可用性优先）。
        while st.buf.len() > self.cap {
            let overflow = st.buf.len() - self.cap;
            let drain_n = overflow.min(st.buf.len());
            st.buf.drain(..drain_n);
        }
        self.cv.notify_all();
    }

    fn mark_eof(&self) {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        st.eof = true;
        self.cv.notify_all();
    }

    fn is_eof(&self) -> bool {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).eof
    }

    /// 取最多 `max_len` 字节；队列空且未 EOF 时最多等 `timeout_ms`。
    fn take(&self, max_len: usize, timeout_ms: u64) -> Vec<u8> {
        if max_len == 0 {
            return Vec::new();
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if !st.buf.is_empty() || st.eof {
                break;
            }
            if timeout_ms == 0 {
                break;
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let wait = deadline - now;
            let (guard, _) = self
                .cv
                .wait_timeout(st, wait)
                .unwrap_or_else(|p| p.into_inner());
            st = guard;
        }
        let n = st.buf.len().min(max_len);
        let out: Vec<u8> = st.buf.drain(..n).collect();
        self.cv.notify_all();
        out
    }
}

struct ExitCell {
    status: Mutex<Option<i32>>,
    cv: Condvar,
}

impl ExitCell {
    fn new() -> Self {
        Self {
            status: Mutex::new(None),
            cv: Condvar::new(),
        }
    }

    fn set(&self, code: i32) {
        let mut st = self.status.lock().unwrap_or_else(|p| p.into_inner());
        if st.is_none() {
            *st = Some(code);
        }
        self.cv.notify_all();
    }

    fn status(&self) -> Option<i32> {
        *self.status.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn wait_for(&self, timeout_ms: u64) -> Option<i32> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut st = self.status.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if let Some(code) = *st {
                return Some(code);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let wait = deadline - now;
            let (guard, _) = self
                .cv
                .wait_timeout(st, wait)
                .unwrap_or_else(|p| p.into_inner());
            st = guard;
        }
    }
}

struct PidState {
    pid: i32,
    pgid: i32,
    reaped: bool,
}

impl PidState {
    fn new(pid: i32) -> Self {
        Self {
            pid,
            pgid: pid,
            reaped: false,
        }
    }

    fn mark_reaped(&mut self) {
        self.pid = -1;
        self.pgid = 0;
        self.reaped = true;
    }
}

fn kill_process_group(pid: i32) {
    if pid <= 0 {
        return;
    }
    unsafe {
        // zd_pty 子进程 setsid() 后是会话首进程，pgid == pid；负号清理同组后台残留。
        if libc::kill(-pid, libc::SIGKILL) != 0 {
            libc::kill(pid, libc::SIGKILL);
        }
    }
}

fn reader_loop(fd: RawFd, out: Arc<OutputQueue>, stop: Arc<AtomicBool>) {
    let mut buf = [0u8; 4096];
    loop {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let pr = unsafe { libc::poll(&mut pfd, 1, READER_POLL_MS) };
        if pr < 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            break;
        }
        if pr == 0 {
            continue;
        }
        if pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            let n = unsafe {
                libc::read(
                    fd,
                    buf.as_mut_ptr() as *mut libc::c_void,
                    buf.len(),
                )
            };
            if n > 0 {
                out.push(&buf[..n as usize]);
                continue;
            }
            if n == 0 {
                break;
            }
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) || err.raw_os_error() == Some(libc::EAGAIN) {
                continue;
            }
            // PTY slave 全部关闭时 read 返回 EIO，按 EOF 处理。
            break;
        }
    }
    out.mark_eof();
    unsafe {
        libc::close(fd);
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn wait_leader_then_cleanup_group(pid: i32, proc: &Arc<Mutex<PidState>>) -> Option<i32> {
    loop {
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let r = unsafe {
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if r == 0 {
            break;
        }
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        return None;
    }
    // leader 尚未回收，PID 不会复用；按登记的 pgid 清掉同组后台任务。
    {
        let st = proc.lock().unwrap_or_else(|p| p.into_inner());
        if !st.reaped && st.pgid > 0 {
            kill_process_group(st.pgid);
        }
    }
    let mut status: libc::c_int = 0;
    loop {
        let r = unsafe { libc::waitpid(pid, &mut status, 0) };
        if r == -1 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return None;
        }
        if r > 0 {
            return Some(zd_pty::winsize::decode_wait_status(status));
        }
        return None;
    }
}

fn wait_reader_loop(pid: i32, exit: Arc<ExitCell>, proc: Arc<Mutex<PidState>>) {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let code = match wait_leader_then_cleanup_group(pid, &proc) {
        Some(code) => code,
        // waitid 异常路径回退旧 waitpid；正常 Android/Linux 不会走到。
        None => zd_pty::pty::wait_for(pid),
    };
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let code = zd_pty::pty::wait_for(pid);

    {
        let mut st = proc.lock().unwrap_or_else(|p| p.into_inner());
        if st.pid == pid || st.pid > 0 {
            st.mark_reaped();
        }
    }
    exit.set(code);
}

/// 与生产 `SessionHost` 单 pane 等价的会话实例（候选）。
pub struct VpathSession {
    id: i32,
    write_fd: RawFd,
    cols: u16,
    rows: u16,
    cell_width: i32,
    cell_height: i32,
    out: Arc<OutputQueue>,
    exit: Arc<ExitCell>,
    stop: Arc<AtomicBool>,
    proc: Arc<Mutex<PidState>>,
    reader: Option<JoinHandle<()>>,
    reaper: Option<JoinHandle<()>>,
    shutdown_done: bool,
}

impl VpathSession {
    pub fn start(spec: SessionSpec) -> Result<Self, HostError> {
        if spec.cols == 0 || spec.rows == 0 {
            return Err(HostError::InvalidSpec("rows/cols 必须 > 0".to_string()));
        }
        if spec.cell_width < 0 || spec.cell_height < 0 {
            return Err(HostError::InvalidSpec("cell 尺寸不能为负".to_string()));
        }
        let spawned = zd_pty::pty::spawn(
            &spec.plan.cmd,
            &spec.plan.cwd,
            &spec.plan.args,
            &spec.plan.env,
            spec.rows as i32,
            spec.cols as i32,
            spec.cell_width,
            spec.cell_height,
        )
        .map_err(|e| HostError::Spawn(e.to_string()))?;
        let (fd, pid) = spawned.into_raw();
        if fd < 0 || pid <= 0 {
            if fd >= 0 {
                zd_pty::pty::close_fd(fd);
            }
            if pid > 0 {
                kill_process_group(pid);
                let _ = zd_pty::pty::wait_for(pid);
            }
            return Err(HostError::Spawn(format!(
                "PTY 返回非法 fd={fd} pid={pid}"
            )));
        }

        let out = Arc::new(OutputQueue::new(OUTPUT_QUEUE_CAP));
        let exit = Arc::new(ExitCell::new());
        let stop = Arc::new(AtomicBool::new(false));
        let proc_state = Arc::new(Mutex::new(PidState::new(pid)));

        let write_fd = unsafe { libc::dup(fd) };
        if write_fd < 0 {
            let err = io::Error::last_os_error();
            kill_process_group(pid);
            let _ = zd_pty::pty::wait_for(pid);
            zd_pty::pty::close_fd(fd);
            return Err(HostError::Io(format!("dup(master fd) 失败: {err}")));
        }

        let reader = {
            let out2 = out.clone();
            let stop2 = stop.clone();
            match thread::Builder::new()
                .name("zd-vpath-read".to_string())
                .spawn(move || reader_loop(fd, out2, stop2))
            {
                Ok(h) => h,
                Err(e) => {
                    stop.store(true, Ordering::Release);
                    kill_process_group(pid);
                    let _ = zd_pty::pty::wait_for(pid);
                    zd_pty::pty::close_fd(fd);
                    zd_pty::pty::close_fd(write_fd);
                    return Err(HostError::Io(format!("创建读线程失败: {e}")));
                }
            }
        };
        let reaper = {
            let exit2 = exit.clone();
            let proc2 = proc_state.clone();
            match thread::Builder::new()
                .name("zd-vpath-wait".to_string())
                .spawn(move || wait_reader_loop(pid, exit2, proc2))
            {
                Ok(h) => h,
                Err(e) => {
                    stop.store(true, Ordering::Release);
                    kill_process_group(pid);
                    let _ = zd_pty::pty::wait_for(pid);
                    zd_pty::pty::close_fd(write_fd);
                    // reader 持有原 master fd；杀组后最多 200ms poll 退出，join 防泄漏。
                    let _ = reader.join();
                    return Err(HostError::Io(format!("创建回收线程失败: {e}")));
                }
            }
        };

        Ok(Self {
            id: 1,
            write_fd,
            cols: spec.cols,
            rows: spec.rows,
            cell_width: spec.cell_width,
            cell_height: spec.cell_height,
            out,
            exit,
            stop,
            proc: proc_state,
            reader: Some(reader),
            reaper: Some(reaper),
            shutdown_done: false,
        })
    }

    pub fn pane_id(&self) -> i32 {
        self.id
    }

    pub fn pid(&self) -> i32 {
        let st = self.proc.lock().unwrap_or_else(|p| p.into_inner());
        if st.reaped {
            -1
        } else {
            st.pid
        }
    }

    pub fn read_output(&self, max_len: usize, timeout_ms: u64) -> Vec<u8> {
        self.out.take(max_len, timeout_ms)
    }

    pub fn output_eof(&self) -> bool {
        self.out.is_eof()
    }

    pub fn exit_status(&self) -> Option<i32> {
        self.exit.status()
    }

    pub fn wait_exit_for(&self, timeout_ms: u64) -> Option<i32> {
        self.exit.wait_for(timeout_ms)
    }

    pub fn wait_exit(&self) -> i32 {
        let mut waited: u64 = 0;
        loop {
            if let Some(code) = self.wait_exit_for(1000) {
                return code;
            }
            waited = waited.saturating_add(1000);
            if waited > 86_400_000 {
                return zd_pty::winsize::WAIT_FAILED;
            }
        }
    }

    pub fn write_input(&self, data: &[u8]) -> Result<usize, HostError> {
        if data.is_empty() {
            return Ok(0);
        }
        if self.write_fd < 0 {
            return Err(HostError::Io("PTY write fd 无效".to_string()));
        }
        let mut written = 0usize;
        while written < data.len() {
            let n = unsafe {
                libc::write(
                    self.write_fd,
                    data[written..].as_ptr() as *const libc::c_void,
                    data.len() - written,
                )
            };
            if n > 0 {
                written += n as usize;
                continue;
            }
            if n == 0 {
                break;
            }
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            if written > 0 {
                break;
            }
            return Err(HostError::Io(format!("write(pty) 失败: {err}")));
        }
        Ok(written)
    }

    /// P0-3 加固：带截止时间的 `--input-file` 写入。`write_input` 的阻塞写循环
    /// 在 PTY 缓冲满且 guest 不消费时会无限阻塞；这里用 `poll(POLLOUT)` 限界，
    /// 且写入窗口内临时把 fd 置为非阻塞，保证 poll 返回后的 `write` 也不会
    /// 越过 deadline 继续阻塞。只有把 `data` **全部**写完才返回 `Ok`；
    /// 超时 / EIO / revents 异常一律返回 `Err`（错误信息带已写字节数），
    /// 调用方不得把部分写入当成功。
    pub fn write_input_until(&self, data: &[u8], budget: Duration) -> Result<usize, HostError> {
        if data.is_empty() {
            return Ok(0);
        }
        if self.write_fd < 0 {
            return Err(HostError::Io("PTY write fd 无效".to_string()));
        }
        // 临时置 O_NONBLOCK：poll 报告可写后，write 仍可能在剩余缓冲收敛时阻塞
        // （评审阻断 1 的根因之一）。O_NONBLOCK 属 open file description，
        // reader 线程经 dup 共享同一描述；读线程先 poll 再 read 且已处理
        // EAGAIN，本窗口内非阻塞不改变其语义。结束时恢复原 flags，
        // `write_input` 的阻塞语义不变。
        let flags = unsafe { libc::fcntl(self.write_fd, libc::F_GETFL) };
        if flags < 0 {
            let err = io::Error::last_os_error();
            return Err(HostError::Io(format!("fcntl(F_GETFL) 失败: {err}")));
        }
        if unsafe { libc::fcntl(self.write_fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            let err = io::Error::last_os_error();
            return Err(HostError::Io(format!(
                "fcntl(F_SETFL O_NONBLOCK) 失败: {err}"
            )));
        }
        let r = self.write_input_until_nb(data, budget);
        // 无论成败都恢复原 flags；恢复失败按 IO 错误上报，避免留下半非阻塞状态。
        if unsafe { libc::fcntl(self.write_fd, libc::F_SETFL, flags) } < 0 {
            let err = io::Error::last_os_error();
            return Err(HostError::Io(format!(
                "fcntl(F_SETFL 恢复 flags) 失败: {err}"
            )));
        }
        r
    }

    /// 前提：fd 已置 O_NONBLOCK。deadline 内有界的写循环，见 `write_input_until`。
    fn write_input_until_nb(&self, data: &[u8], budget: Duration) -> Result<usize, HostError> {
        let deadline = Instant::now() + budget;
        let timeout_err = |written: usize| {
            HostError::Io(format!(
                "write(pty) 超时：{budget:?} 内仅写入 {written}/{} 字节（guest 未消费）",
                data.len()
            ))
        };
        let mut written = 0usize;
        while written < data.len() {
            let now = Instant::now();
            if now >= deadline {
                return Err(timeout_err(written));
            }
            let mut pfd = libc::pollfd {
                fd: self.write_fd,
                events: libc::POLLOUT,
                revents: 0,
            };
            let remain_ms =
                (deadline - now).as_millis().min(i32::MAX as u128) as libc::c_int;
            let pr = unsafe { libc::poll(&mut pfd, 1, remain_ms) };
            if pr < 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return Err(HostError::Io(format!("poll(pty) 失败: {err}")));
            }
            if pr == 0 {
                // 剩余时间内不可写：超时失败，绝不返回部分成功。
                return Err(timeout_err(written));
            }
            // revents 必须检查：POLLERR/POLLHUP/POLLNVAL 时 POLLOUT 不可信，
            // 继续写只会拿到 EIO 或在坏 fd 上打转（评审阻断 1 根因之一）。
            if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                return Err(HostError::Io(format!(
                    "poll(pty) revents 异常: {:#x}（已写 {written}/{} 字节）",
                    pfd.revents,
                    data.len()
                )));
            }
            if pfd.revents & libc::POLLOUT == 0 {
                continue;
            }
            let n = unsafe {
                libc::write(
                    self.write_fd,
                    data[written..].as_ptr() as *const libc::c_void,
                    data.len() - written,
                )
            };
            if n > 0 {
                written += n as usize;
                continue;
            }
            if n == 0 {
                // write 返回 0 不是成功也不是部分成功，按错误收尾。
                return Err(HostError::Io(format!(
                    "write(pty) 返回 0（已写 {written}/{} 字节）",
                    data.len()
                )));
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::EINTR) => continue,
                // 非阻塞 fd 缓冲满：回 poll 等剩余时间，不忙等。
                // （Linux 上 EWOULDBLOCK == EAGAIN，单臂即可。）
                Some(libc::EAGAIN) => continue,
                _ => {
                    return Err(HostError::Io(format!(
                        "write(pty) 失败: {err}（已写 {written}/{} 字节）",
                        data.len()
                    )))
                }
            }
        }
        debug_assert_eq!(written, data.len());
        Ok(written)
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<(), HostError> {
        if cols == 0 || rows == 0 {
            return Err(HostError::InvalidSpec("rows/cols 必须 > 0".to_string()));
        }
        if self.write_fd < 0 {
            return Err(HostError::Io("PTY write fd 无效".to_string()));
        }
        zd_pty::pty::set_window_size(
            self.write_fd,
            rows as i32,
            cols as i32,
            self.cell_width,
            self.cell_height,
        );
        self.cols = cols;
        self.rows = rows;
        Ok(())
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    /// 幂等关闭：杀进程组、join 读/回收线程、关闭写端 fd。
    pub fn shutdown(&mut self) {
        if self.shutdown_done {
            return;
        }
        self.shutdown_done = true;
        self.stop.store(true, Ordering::Release);
        {
            let st = self.proc.lock().unwrap_or_else(|p| p.into_inner());
            if !st.reaped && st.pgid > 0 {
                kill_process_group(st.pgid);
            }
        }
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.reaper.take() {
            let _ = handle.join();
        } else {
            let pid = {
                let st = self.proc.lock().unwrap_or_else(|p| p.into_inner());
                if st.reaped {
                    0
                } else {
                    st.pid
                }
            };
            if pid > 0 {
                let _ = zd_pty::pty::wait_for(pid);
            }
        }
        {
            let mut st = self.proc.lock().unwrap_or_else(|p| p.into_inner());
            st.mark_reaped();
        }
        if self.write_fd >= 0 {
            zd_pty::pty::close_fd(self.write_fd);
            self.write_fd = -1;
        }
    }

    pub fn destroy(mut self) {
        self.shutdown();
    }
}

impl Drop for VpathSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 把生产 `SessionHost` 的 wait 返回值映射为 shell 风格退出码（信号 -> 128+sig）。
/// `WAIT_FAILED` 返回 125，调用方应同时检查 `wait_failed()`，不得把失败当 0。
pub fn shell_exit_code(wait_status: i32) -> i32 {
    if wait_status == zd_pty::winsize::WAIT_FAILED {
        125
    } else if wait_status < 0 {
        128 + (-wait_status)
    } else {
        wait_status
    }
}

/// 负值表示被信号杀时的信号号；正常退出或失败返回 0。
pub fn signal_of(wait_status: i32) -> i32 {
    if wait_status < 0 && wait_status != zd_pty::winsize::WAIT_FAILED {
        -wait_status
    } else {
        0
    }
}

/// 生产等价启动规划：从配置/请求生成 `SessionSpec`（不启动进程）。
pub fn prepare_session(
    cfg: &LaunchConfig,
    req: &LaunchRequest,
    cols: u16,
    rows: u16,
    cell_width: i32,
    cell_height: i32,
) -> Result<SessionSpec, HostError> {
    let plan = zd_vpath_launch::plan_launch(cfg, req).map_err(|e| HostError::InvalidSpec(e.0))?;
    SessionSpec::from_plan(plan, cols, rows, cell_width, cell_height)
}

#[cfg(all(test, unix))]
mod input_deadline_tests {
    use super::*;
    use std::time::Duration;

    /// 直接构造宿主侧会话（不经过 plan_launch/rootfs），
    /// 用于验证带截止时间的输入写入。
    fn spec_for(cmd: &str, arg: &str) -> SessionSpec {
        let plan = zd_vpath_launch::LaunchPlan {
            cmd: cmd.to_string(),
            cwd: std::env::temp_dir().to_string_lossy().to_string(),
            args: vec![cmd.to_string(), arg.to_string()],
            env: vec!["PATH=/usr/bin:/bin".to_string()],
            guest_program: cmd.to_string(),
            guest_cwd: "/tmp".to_string(),
            rootfs: "/".to_string(),
            home: "/root".to_string(),
            binds: Vec::new(),
            binds_spec: String::new(),
            identity: zd_vpath_launch::GuestIdentity {
                hostname: "test".to_string(),
                hostname_file: std::path::PathBuf::from("/dev/null"),
                meminfo_file: std::path::PathBuf::from("/dev/null"),
                mem_budget_kb: 0,
            },
            warnings: Vec::new(),
        };
        SessionSpec {
            plan,
            cols: 80,
            rows: 24,
            cell_width: 0,
            cell_height: 0,
        }
    }

    fn sleep_spec() -> SessionSpec {
        spec_for("/bin/sleep", "30")
    }

    /// 构造 canonical tty 下能真实反压的输入：每行 64 字节、成行才入队。
    /// 纯无换行流会被内核 n_tty 的 canonical 溢出路径直接丢弃（永不反压），
    /// 那样超时场景根本不成立——评审阻断 1 的实测 Ok(524288) 即此假象。
    fn line_input(len: usize) -> Vec<u8> {
        let mut data = Vec::with_capacity(len + 64);
        while data.len() < len {
            data.extend_from_slice(&[b'a'; 63]);
            data.push(b'\n');
        }
        data
    }

    /// P0-3 加固回归：guest 不消费输入且 PTY 缓冲写满时，write_input_until 必须在
    /// 截止时间内返回错误（而不是像 write_input 一样无限阻塞在超时计时之前），
    /// 且错误不能是"全量写入成功"的假成功（评审阻断 1）。
    #[test]
    fn write_input_until_times_out_when_guest_not_consuming() {
        let mut s = VpathSession::start(sleep_spec()).expect("启动 sleep 会话");
        // 512 KiB 成行输入远超 PTY 输入队列（4 KiB 级）+ flip 缓冲；sleep 不读
        // stdin，反压后非阻塞写应拿 EAGAIN，poll 无可写直至超时。
        let data = line_input(512 * 1024);
        let started = std::time::Instant::now();
        let r = s.write_input_until(&data, Duration::from_millis(400));
        let elapsed = started.elapsed();
        match r {
            Err(HostError::Io(m)) => {
                assert!(m.contains("超时"), "应报超时: {m}");
                // 超时必须是"未写完"的超时：消息里的已写字节数必须少于总量，
                // 防止把全量写完（含内核丢弃输入的假象）误判为超时。
                assert!(
                    !m.contains(&format!("{}/{}", data.len(), data.len())),
                    "超时消息不应声称写完全部字节: {m}"
                );
            }
            other => panic!("应超时失败，实际 {:?}", other.map(|n| n)),
        }
        assert!(
            elapsed >= Duration::from_millis(300) && elapsed < Duration::from_secs(5),
            "应在预算附近返回，实际 {elapsed:?}"
        );
        s.shutdown();
    }

    /// 正常消费路径：小额输入写入成功。
    #[test]
    fn write_input_until_ok_when_buffer_has_room() {
        let mut s = VpathSession::start(sleep_spec()).expect("启动 sleep 会话");
        let r = s.write_input_until(b"hello", Duration::from_millis(2000));
        assert!(matches!(r, Ok(5)), "应写入 5 字节: {r:?}");
        s.shutdown();
    }

    /// revents/EOF 错误路径回归：guest 退出（PTY slave 全部关闭）后，master 写
    /// 必须报错（POLLHUP → revents 异常，或 EIO），不得返回 Ok、不得挂死。
    /// 同时覆盖"deadline 到仍未写完必须 Err"契约的错误侧实现。
    #[test]
    fn write_input_until_errors_after_guest_exit() {
        let mut s = VpathSession::start(spec_for("/bin/true", "")).expect("启动 true 会话");
        assert!(s.wait_exit_for(5000).is_some(), "/bin/true 应立即退出并被回收");
        let r = s.write_input_until(b"hi", Duration::from_millis(1000));
        assert!(r.is_err(), "guest 退出后写入应报错，实际 {r:?}");
        s.shutdown();
    }
}
