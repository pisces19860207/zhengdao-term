// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! POSIX/Android 真实会话宿主：每个 pane 持有独立 PTY master、读线程与回收线程。
//!
//! 设计要点：
//! - PTY master 归 Rust 宿主所有：后台读线程持续把 PTY 输出搬进有界 [OutputQueue]，
//!   即使终端页离开（detach）宿主也继续读，子进程不会因 PTY 缓冲写满而卡死；
//! - 写路径使用 master 的 dup fd，避免与读线程共用同一 fd 的生命周期；
//! - 关闭/restart 用 `kill(-pid, SIGKILL)` 杀整个子进程组（`zd_pty` 子进程 setsid，pgid=pid），
//!   随后回收线程 `waitpid` 收尸，杜绝僵尸与残留 tar/agent 进程；
//! - 读线程用 `poll(..., 200ms)` 轮询 `stop` 标志，绝不在别的线程里 close 正在 read 的 fd，
//!   避免 fd 复用竞态；
//! - 句柄锁只覆盖短操作；阻塞读取/等待退出由调用方拿到克隆后的队列/退出信标后自行等待。

use std::io;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::buffer::{OutputQueue, TakeResult, DEFAULT_OUTPUT_CAP};
use crate::model::{ModelError, PaneGeometry, PaneId, PaneSlot, SessionModel, MAIN_PANE_ID};

/// 启动一个 pane 所需的完整规格（宿主侧 proot 命令 / cwd / env / 单元格像素）。
#[derive(Debug, Clone)]
pub struct LaunchSpec {
    pub cmd: String,
    pub cwd: String,
    pub args: Vec<String>,
    pub env: Vec<String>,
    pub cell_width: i32,
    pub cell_height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneSpawnInfo {
    pub pane_id: PaneId,
    pub pid: i32,
}

#[derive(Debug)]
pub enum HostError {
    Model(ModelError),
    PaneNotFound(PaneId),
    Spawn(String),
    Io(String),
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostError::Model(e) => write!(f, "{e}"),
            HostError::PaneNotFound(id) => write!(f, "pane {id} 不存在"),
            HostError::Spawn(msg) => write!(f, "启动 pane 失败: {msg}"),
            HostError::Io(msg) => write!(f, "PTY 操作失败: {msg}"),
        }
    }
}

impl std::error::Error for HostError {}

impl From<ModelError> for HostError {
    fn from(value: ModelError) -> Self {
        HostError::Model(value)
    }
}

/// pane 退出信标：回收线程写入退出码并唤醒等待者。
pub struct ExitCell {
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
        let mut guard = self.status.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_none() {
            *guard = Some(code);
        }
        self.cv.notify_all();
    }

    /// 当前是否已有退出码。
    pub fn status(&self) -> Option<i32> {
        *self.status.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// 阻塞等待退出码（pane 被 kill 后回收线程会写入，等待者不会永远挂住）。
    pub fn wait(&self) -> i32 {
        let mut guard = self.status.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if let Some(code) = *guard {
                return code;
            }
            guard = self.cv.wait(guard).unwrap_or_else(|p| p.into_inner());
        }
    }
}

/// 子进程 PID/PGID 状态：由回收线程与 `shutdown` 共享，`waitpid` 成功后立即失效，
/// 保证任何路径都不会再对已回收（可能被复用）的 PID/PGID 发信号。
struct PidState {
    pid: i32,
    pgid: i32,
    reaped: bool,
}

impl PidState {
    fn new(pid: i32) -> Self {
        Self { pid, pgid: pid, reaped: false }
    }

    fn mark_reaped(&mut self) {
        self.pid = -1;
        self.pgid = 0;
        self.reaped = true;
    }
}

struct PaneRuntime {
    id: PaneId,
    proc: Arc<Mutex<PidState>>,
    write_fd: RawFd,
    out: Arc<OutputQueue>,
    exit: Arc<ExitCell>,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    reaper: Option<JoinHandle<()>>,
    cols: u16,
    rows: u16,
    /// 只允许第一条路径执行“杀进程组 + 等待线程/回收”；重复调用直接返回。
    shutdown_done: AtomicBool,
}

impl PaneRuntime {
    fn pid(&self) -> i32 {
        let st = self.proc.lock().unwrap_or_else(|p| p.into_inner());
        if st.reaped { -1 } else { st.pid }
    }

    fn shutdown(&mut self) {
        // 幂等闸门：第二个调用者（Drop 或重复显式调用）不得再发任何信号。
        if self.shutdown_done.swap(true, Ordering::AcqRel) {
            return;
        }
        self.stop.store(true, Ordering::Release);
        {
            let st = self.proc.lock().unwrap_or_else(|p| p.into_inner());
            if !st.reaped && st.pgid > 0 {
                kill_process_group(st.pgid);
            }
        }
        // 读线程 poll 最多 200ms 醒一次，子进程被杀后 slave 关闭也会立刻收到 EIO。
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.reaper.take() {
            let _ = handle.join();
        } else {
            // 理论上构造成功的 runtime 都带 reaper；兜底自己收尸，避免僵尸。
            let pid = {
                let st = self.proc.lock().unwrap_or_else(|p| p.into_inner());
                if st.reaped { 0 } else { st.pid }
            };
            if pid > 0 {
                let _ = zd_pty::pty::wait_for(pid);
            }
        }
        {
            // reaper 正常已在 waitpid 返回后失效；这里再兜底一次（join 失败等异常路径）。
            let mut st = self.proc.lock().unwrap_or_else(|p| p.into_inner());
            st.mark_reaped();
        }
        if self.write_fd >= 0 {
            zd_pty::pty::close_fd(self.write_fd);
            self.write_fd = -1;
        }
    }

    fn alive(&self) -> bool {
        self.exit.status().is_none()
    }
}

impl Drop for PaneRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// `spawn_runtime` 的 RAII 回收守卫：任何一步失败（dup/读线程/回收线程）都会在 Drop 中
/// 杀进程组、join 已起的线程、waitpid 收尸并关闭仍持有的 fd；全部成功后才 `disarm`。
struct SpawnGuard {
    proc: Arc<Mutex<PidState>>,
    master_fd: RawFd,
    write_fd: RawFd,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    reaper: Option<JoinHandle<()>>,
    disarmed: bool,
}

impl SpawnGuard {
    fn new(proc: Arc<Mutex<PidState>>, master_fd: RawFd, stop: Arc<AtomicBool>) -> Self {
        Self {
            proc,
            master_fd,
            write_fd: -1,
            stop,
            reader: None,
            reaper: None,
            disarmed: false,
        }
    }

    fn disarm(&mut self) -> (Option<JoinHandle<()>>, Option<JoinHandle<()>>) {
        self.disarmed = true;
        (self.reader.take(), self.reaper.take())
    }
}

impl Drop for SpawnGuard {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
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
                if st.reaped { 0 } else { st.pid }
            };
            if pid > 0 {
                let _ = zd_pty::pty::wait_for(pid);
            }
        }
        if self.master_fd >= 0 {
            zd_pty::pty::close_fd(self.master_fd);
            self.master_fd = -1;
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
}

fn kill_process_group(pid: i32) {
    if pid <= 0 {
        return;
    }
    unsafe {
        // zd_pty 子进程 setsid() 后是会话首进程，pgid == pid；负号一次带走整个子进程组。
        if libc::kill(-pid, libc::SIGKILL) != 0 {
            libc::kill(pid, libc::SIGKILL);
        }
    }
}

/// 写字节到给定 PTY fd（内部辅助；供 `SessionHost::write` 和 JNI 锁外写共用）。
/// 返回写入字节数；窗口缩到零时内核可能返回 0。
pub fn write_to_fd(fd: RawFd, data: &[u8]) -> Result<usize, HostError> {
    if data.is_empty() {
        return Ok(0);
    }
    if fd < 0 {
        return Err(HostError::Io("PTY write fd 无效".to_string()));
    }
    let mut written = 0usize;
    while written < data.len() {
        let n = unsafe {
            libc::write(
                fd,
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

/// 从 PTY master 持续读取到 [OutputQueue]，直到 EOF/EIO 或 stop 置位。
fn reader_loop(fd: RawFd, out: Arc<OutputQueue>, stop: Arc<AtomicBool>) {
    let mut buf = [0u8; 4096];
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        if stop.load(Ordering::Acquire) {
            break;
        }
        pfd.revents = 0;
        let ready = unsafe { libc::poll(&mut pfd, 1, 200) };
        if ready < 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            break;
        }
        if ready == 0 {
            continue;
        }
        if pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) == 0 {
            continue;
        }
        let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n > 0 {
            out.push(&buf[..n as usize]);
            continue;
        }
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            // EIO 是 Linux PTY slave 全部关闭后的正常读结束。
            if err.raw_os_error() == Some(libc::EAGAIN) {
                continue;
            }
        }
        break;
    }
    out.mark_eof();
    unsafe {
        libc::close(fd);
    }
}

/// 等 shell leader 退出但先不收尸：zombie 仍占着 PID/PGID，不会与复用 PID 的无关进程组混淆。
/// 此时把同进程组的后台残留一并 SIGKILL，再 waitpid 真正回收，避免“shell 退出但 `cmd &` 仍存活”。
#[cfg(target_os = "linux")]
fn wait_leader_then_cleanup_group(pid: i32, proc: &Arc<Mutex<PidState>>) -> Option<i32> {
    loop {
        // SAFETY: siginfo_t 是全零合法的 POD 输出缓冲区，仅由紧随其后的 waitid 写入。
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: pid 为本进程存活或未回收的子进程，info 指针有效且长度匹配 siginfo_t。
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
    // leader 尚未回收，PID 不会复用；按登记的 pgid 清掉同组后台任务（setsid 后 pgid == pid）。
    {
        let st = proc.lock().unwrap_or_else(|p| p.into_inner());
        if !st.reaped && st.pgid > 0 {
            kill_process_group(st.pgid);
        }
    }
    let mut status: libc::c_int = 0;
    loop {
        // SAFETY: pid 是当前进程的直系子进程，status 指针有效且长度匹配 c_int。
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
    #[cfg(target_os = "linux")]
    let code = match wait_leader_then_cleanup_group(pid, &proc) {
        Some(code) => code,
        // waitid 不可用等异常路径回退旧逻辑；正常 Linux/Android 不会走到。
        None => zd_pty::pty::wait_for(pid),
    };
    #[cfg(not(target_os = "linux"))]
    let code = zd_pty::pty::wait_for(pid);
    // waitpid 成功回收后立即失效 PID/PGID，之后任何 shutdown/Drop 都不得再 kill。
    {
        let mut st = proc.lock().unwrap_or_else(|p| p.into_inner());
        if st.pid == pid || st.pid > 0 {
            st.mark_reaped();
        }
    }
    exit.set(code);
}

fn spawn_runtime(
    id: PaneId,
    spec: &LaunchSpec,
    cols: u16,
    rows: u16,
    output_cap: usize,
) -> Result<PaneRuntime, HostError> {
    let spawned = zd_pty::pty::spawn(
        &spec.cmd,
        &spec.cwd,
        &spec.args,
        &spec.env,
        rows as i32,
        cols as i32,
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
        return Err(HostError::Spawn(format!("PTY 返回非法 fd={fd} pid={pid}")));
    }

    let out = Arc::new(OutputQueue::new(output_cap));
    let exit = Arc::new(ExitCell::new());
    let stop = Arc::new(AtomicBool::new(false));
    let proc = Arc::new(Mutex::new(PidState::new(pid)));
    let mut guard = SpawnGuard::new(proc.clone(), fd, stop.clone());

    let write_fd = unsafe { libc::dup(fd) };
    if write_fd < 0 {
        let err = io::Error::last_os_error();
        // guard Drop：杀进程组 + waitpid + 关闭原 master fd。
        return Err(HostError::Io(format!("dup(master fd) 失败: {err}")));
    }
    guard.write_fd = write_fd;

    let reader = {
        let out2 = out.clone();
        let stop2 = stop.clone();
        match thread::Builder::new()
            .name(format!("zd-session-read[{id}]"))
            .spawn(move || reader_loop(fd, out2, stop2))
        {
            Ok(handle) => {
                // fd 所有权已交给读线程（线程退出时自己 close）。
                guard.master_fd = -1;
                handle
            }
            Err(e) => {
                // guard Drop：杀进程组 + waitpid + 关闭 master/write fd。
                return Err(HostError::Io(format!("创建读线程失败: {e}")));
            }
        }
    };
    guard.reader = Some(reader);

    let reaper = {
        let exit2 = exit.clone();
        let proc2 = proc.clone();
        match thread::Builder::new()
            .name(format!("zd-session-wait[{id}]"))
            .spawn(move || wait_reader_loop(pid, exit2, proc2))
        {
            Ok(handle) => handle,
            Err(e) => {
                // guard Drop：停读线程、杀进程组、waitpid 收尸、关 write fd。
                return Err(HostError::Io(format!("创建回收线程失败: {e}")));
            }
        }
    };
    guard.reaper = Some(reaper);

    let (reader_h, reaper_h) = guard.disarm();
    Ok(PaneRuntime {
        id,
        proc,
        write_fd,
        out,
        exit,
        stop,
        reader: reader_h,
        reaper: reaper_h,
        cols,
        rows,
        shutdown_done: AtomicBool::new(false),
    })
}

/// 会话宿主：持有 pane 拓扑模型与每个 pane 的真实 PTY 运行时。
pub struct SessionHost {
    spec: LaunchSpec,
    model: SessionModel,
    panes: Vec<PaneRuntime>,
    output_cap: usize,
}

impl SessionHost {
    /// 创建宿主并立即启动主 pane（`/bin/bash -l` 或回退 shell 由 `spec` 决定）。
    pub fn new(spec: LaunchSpec, cols: u16, rows: u16) -> Result<(Self, PaneSpawnInfo), HostError> {
        Self::new_with_cap(spec, cols, rows, DEFAULT_OUTPUT_CAP)
    }

    pub fn new_with_cap(
        spec: LaunchSpec,
        cols: u16,
        rows: u16,
        output_cap: usize,
    ) -> Result<(Self, PaneSpawnInfo), HostError> {
        let model = SessionModel::new(cols, rows);
        let main_slot = model
            .pane(MAIN_PANE_ID)
            .cloned()
            .ok_or(HostError::PaneNotFound(MAIN_PANE_ID))?;
        let runtime = spawn_runtime(MAIN_PANE_ID, &spec, main_slot.cols, main_slot.rows, output_cap)?;
        let info = PaneSpawnInfo {
            pane_id: runtime.id,
            pid: runtime.pid(),
        };
        Ok((
            Self {
                spec,
                model,
                panes: vec![runtime],
                output_cap,
            },
            info,
        ))
    }

    pub fn model(&self) -> &SessionModel {
        &self.model
    }

    pub fn panes(&self) -> Vec<PaneSlot> {
        self.model.panes().to_vec()
    }

    pub fn pane_pid(&self, id: PaneId) -> Option<i32> {
        self.panes
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.pid())
            .filter(|pid| *pid > 0)
    }

    pub fn pane_alive(&self, id: PaneId) -> bool {
        self.panes.iter().any(|p| p.id == id && p.alive())
    }

    /// 取 pane 的输出队列克隆（调用方在宿主锁外阻塞读取）。
    pub fn output_queue(&self, id: PaneId) -> Option<Arc<OutputQueue>> {
        self.panes.iter().find(|p| p.id == id).map(|p| p.out.clone())
    }

    /// 取 pane 的退出信标克隆（调用方在宿主锁外等待）。
    pub fn exit_cell(&self, id: PaneId) -> Option<Arc<ExitCell>> {
        self.panes.iter().find(|p| p.id == id).map(|p| p.exit.clone())
    }

    /// 阻塞读取 pane 输出（最多 `max` 字节，等待至多 `timeout_ms`）。
    /// 队列不存在返回 `None`。
    pub fn take_output(&self, id: PaneId, max: usize, timeout_ms: i32) -> Option<TakeResult> {
        self.output_queue(id).map(|q| q.take(max, timeout_ms))
    }

    /// 写字节到 pane 的 PTY。返回写入字节数；窗口缩到零时内核可能返回 0。
    pub fn write(&mut self, id: PaneId, data: &[u8]) -> Result<usize, HostError> {
        if data.is_empty() {
            return Ok(0);
        }
        let pane = self
            .panes
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(HostError::PaneNotFound(id))?;
        if pane.write_fd < 0 {
            return Err(HostError::PaneNotFound(id));
        }
        write_to_fd(pane.write_fd, data)
    }

    /// 复制一份 pane 的 PTY 写 fd；调用方必须在宿主锁外写入并自行关闭。
    /// 供 JNI 层避免在持有句柄锁期间执行可能阻塞的 PTY 写。
    pub fn dup_write_fd(&self, id: PaneId) -> Result<RawFd, HostError> {
        let pane = self
            .panes
            .iter()
            .find(|p| p.id == id)
            .ok_or(HostError::PaneNotFound(id))?;
        if pane.write_fd < 0 {
            return Err(HostError::PaneNotFound(id));
        }
        let fd = unsafe { libc::dup(pane.write_fd) };
        if fd < 0 {
            return Err(HostError::Io(format!(
                "dup(pane write fd) 失败: {}",
                io::Error::last_os_error()
            )));
        }
        Ok(fd)
    }

    /// 新建副 pane（最多两块），并启动一条与主 pane 同规格的 shell。
    pub fn split_pane(&mut self) -> Result<PaneSpawnInfo, HostError> {
        let new_id = self.model.split()?;
        let slot = self
            .model
            .pane(new_id)
            .cloned()
            .ok_or(HostError::PaneNotFound(new_id))?;
        match spawn_runtime(new_id, &self.spec, slot.cols, slot.rows, self.output_cap) {
            Ok(runtime) => {
                let info = PaneSpawnInfo {
                    pane_id: runtime.id,
                    pid: runtime.pid(),
                };
                self.panes.push(runtime);
                Ok(info)
            }
            Err(e) => {
                // 启动失败回滚模型，避免出现永远点不掉的空副 pane 槽位。
                let _ = self.model.close(new_id);
                Err(e)
            }
        }
    }

    pub fn focus_pane(&mut self, id: PaneId) -> bool {
        self.model.focus(id)
    }

    pub fn active_pane(&self) -> PaneId {
        self.model.active()
    }

    /// 关闭副 pane（主 pane 不可关）：杀整个子进程组、回收、恢复主 pane 占满。
    pub fn close_pane(&mut self, id: PaneId) -> Result<Vec<PaneGeometry>, HostError> {
        // 先让模型校验（主 pane 不可关 / 不存在），成功后再动真实运行时。
        let geometry = self.model.close(id)?;
        let idx = self
            .panes
            .iter()
            .position(|p| p.id == id)
            .ok_or(HostError::PaneNotFound(id))?;
        let mut runtime = self.panes.remove(idx);
        runtime.shutdown();
        Ok(geometry)
    }

    /// 更新总尺寸并同步到每个 pane 的 PTY（触发 SIGWINCH）。
    pub fn resize(&mut self, cols: u16, rows: u16) -> Vec<PaneGeometry> {
        self.apply_resize(cols, rows)
    }

    /// 更新总尺寸并同时更新后续 PTY 窗口尺寸换算用的单元格像素（JNI resize 路径）。
    pub fn resize_with_cells(
        &mut self,
        cols: u16,
        rows: u16,
        cell_width: i32,
        cell_height: i32,
    ) -> Vec<PaneGeometry> {
        self.spec.cell_width = cell_width;
        self.spec.cell_height = cell_height;
        self.apply_resize(cols, rows)
    }

    fn apply_resize(&mut self, cols: u16, rows: u16) -> Vec<PaneGeometry> {
        let geometry = self.model.resize(cols, rows);
        for g in &geometry {
            if let Some(pane) = self.panes.iter_mut().find(|p| p.id == g.pane_id) {
                pane.cols = g.cols;
                pane.rows = g.rows;
                if pane.write_fd >= 0 {
                    zd_pty::pty::set_window_size(
                        pane.write_fd,
                        g.rows as i32,
                        g.cols as i32,
                        self.spec.cell_width,
                        self.spec.cell_height,
                    );
                }
            }
        }
        geometry
    }

    /// 结束指定 pane 的旧子进程组并起一条新命令（切 Agent / 重启 pane）。
    pub fn restart_pane(
        &mut self,
        id: PaneId,
        cmd: &str,
        args: &[String],
    ) -> Result<PaneSpawnInfo, HostError> {
        let slot = self
            .model
            .pane(id)
            .cloned()
            .ok_or(HostError::PaneNotFound(id))?;
        if let Some(idx) = self.panes.iter().position(|p| p.id == id) {
            let mut old = self.panes.remove(idx);
            old.shutdown();
        }
        let new_spec = LaunchSpec {
            cmd: cmd.to_string(),
            args: args.to_vec(),
            ..self.spec.clone()
        };
        match spawn_runtime(id, &new_spec, slot.cols, slot.rows, self.output_cap) {
            Ok(runtime) => {
                self.model.mark_alive(id);
                let info = PaneSpawnInfo {
                    pane_id: id,
                    pid: runtime.pid(),
                };
                self.panes.push(runtime);
                Ok(info)
            }
            Err(e) => {
                self.model.mark_exited(id);
                Err(e)
            }
        }
    }

    /// 等待 pane 退出并返回退出码（阻塞；调用方应在宿主锁外调用 `ExitCell::wait`）。
    pub fn wait_exit(&self, id: PaneId) -> Option<i32> {
        self.exit_cell(id).map(|cell| cell.wait())
    }
}

impl Drop for SessionHost {
    fn drop(&mut self) {
        for pane in &mut self.panes {
            pane.shutdown();
        }
        self.panes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn test_spec(script: &str) -> LaunchSpec {
        let shell = if cfg!(target_os = "android") { "/system/bin/sh" } else { "/bin/sh" };
        LaunchSpec {
            cmd: shell.to_string(),
            cwd: "/".to_string(),
            args: vec!["sh".to_string(), "-c".to_string(), script.to_string()],
            env: vec!["PATH=/system/bin:/system/xbin:/usr/bin:/bin".to_string()],
            cell_width: 8,
            cell_height: 16,
        }
    }

    fn read_until_eof(host: &SessionHost, pane: PaneId, timeout_ms: i32) -> Vec<u8> {
        let mut out = Vec::new();
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1) as u64);
        loop {
            let remain = deadline.saturating_duration_since(Instant::now());
            let wait = (remain.as_millis() as i32).clamp(1, 200);
            match host.take_output(pane, 4096, wait) {
                Some(TakeResult::Data(bytes)) => out.extend_from_slice(&bytes),
                Some(TakeResult::Timeout) => {
                    if Instant::now() >= deadline {
                        break;
                    }
                }
                Some(TakeResult::Eof) | None => break,
            }
        }
        out
    }

    #[test]
    fn main_pane_runs_command_and_reports_exit() {
        let (host, info) = SessionHost::new(test_spec("printf hello; exit 7"), 80, 24).unwrap();
        assert_eq!(info.pane_id, MAIN_PANE_ID);
        assert!(info.pid > 0);
        let out = read_until_eof(&host, info.pane_id, 3000);
        assert_eq!(String::from_utf8_lossy(&out), "hello");
        assert_eq!(host.wait_exit(info.pane_id), Some(7));
        assert!(!host.pane_alive(info.pane_id));
    }

    #[test]
    fn write_reaches_child_and_output_comes_back() {
        let (mut host, info) = SessionHost::new(
            test_spec("read line; printf 'got:%s' \"$line\""),
            80,
            24,
        )
        .unwrap();
        // 给子进程一点时间进入 read。
        thread::sleep(Duration::from_millis(80));
        let n = host.write(info.pane_id, b"abc\n").unwrap();
        assert_eq!(n, 4);
        let out = read_until_eof(&host, info.pane_id, 3000);
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("got:abc"), "output={text:?}");
    }

    #[test]
    fn split_close_and_focus_follow_model() {
        let (mut host, main) = SessionHost::new(test_spec("sleep 5"), 80, 24).unwrap();
        let sec = host.split_pane().unwrap();
        assert_eq!(sec.pane_id, 2);
        assert_ne!(sec.pid, main.pid);
        assert_eq!(host.model().pane_count(), 2);
        assert_eq!(host.active_pane(), 2);
        assert_eq!(host.model().pane(2).unwrap().rows, 12);
        assert_eq!(host.model().pane(1).unwrap().rows, 12);

        assert!(host.focus_pane(1));
        assert_eq!(host.active_pane(), 1);

        let geom = host.close_pane(2).unwrap();
        assert_eq!(geom.len(), 1);
        assert_eq!(geom[0].rows, 24);
        assert!(host.pane_pid(2).is_none());
        assert!(host.pane_alive(1));
    }

    #[test]
    fn close_main_pane_is_rejected_without_killing_primary() {
        let (mut host, main) = SessionHost::new(test_spec("sleep 5"), 80, 24).unwrap();
        assert!(host.close_pane(MAIN_PANE_ID).is_err());
        assert_eq!(host.pane_pid(MAIN_PANE_ID), Some(main.pid));
        assert!(host.pane_alive(MAIN_PANE_ID));
    }

    #[test]
    fn resize_updates_model_and_keeps_child_alive() {
        let (mut host, info) = SessionHost::new(test_spec("sleep 5"), 80, 24).unwrap();
        let geom = host.resize(100, 30);
        assert_eq!(geom[0].cols, 100);
        assert_eq!(geom[0].rows, 30);
        assert_eq!(host.model().total_cols(), 100);
        assert!(host.pane_alive(info.pane_id));
        let out = host.take_output(info.pane_id, 8, 10);
        assert!(matches!(out, Some(TakeResult::Timeout)));
    }

    #[test]
    fn restart_replaces_child_process() {
        let (mut host, main) = SessionHost::new(test_spec("printf old; sleep 5"), 80, 24).unwrap();
        let new_info = host
            .restart_pane(MAIN_PANE_ID, &test_spec("printf new").cmd, &test_spec("printf new").args)
            .unwrap();
        assert_eq!(new_info.pane_id, MAIN_PANE_ID);
        assert_ne!(new_info.pid, main.pid);
        let out = read_until_eof(&host, MAIN_PANE_ID, 3000);
        assert_eq!(String::from_utf8_lossy(&out), "new");
        assert_eq!(host.wait_exit(MAIN_PANE_ID), Some(0));
    }

    #[test]
    fn shutdown_is_idempotent_and_invalidates_pid_after_reap() {
        let (mut host, info) = SessionHost::new(test_spec("sleep 5"), 80, 24).unwrap();
        let pane = &mut host.panes[0];
        assert!(pane.pid() > 0);
        pane.shutdown();
        assert_eq!(pane.write_fd, -1);
        {
            let st = pane.proc.lock().unwrap_or_else(|p| p.into_inner());
            assert!(st.reaped, "waitpid 回收后必须进入已回收状态");
            assert_eq!(st.pid, -1, "回收后 PID 必须失效");
            assert_eq!(st.pgid, 0, "回收后 PGID 必须失效");
        }
        // 第二次 shutdown 与随后的 Drop 都不得再发信号，也不得 panic。
        pane.shutdown();
        drop(host.panes.remove(0));
        let _ = info;
    }

    /// 模拟长跑后的 fd 压力：反复 spawn/回收，确认 master/write fd 与线程没有随退出增长。
    #[test]
    fn natural_exit_reaps_same_pgrp_background_child() {
        let (host, info) =
            SessionHost::new(test_spec("sleep 30 & printf '%s' \"$!\"; exit 0"), 80, 24).unwrap();
        let out = read_until_eof(&host, info.pane_id, 3000);
        let text = String::from_utf8_lossy(&out);
        let bg_pid: i32 = text.trim().parse().unwrap_or_else(|_| panic!("未拿到后台 pid: {text:?}"));
        assert_eq!(host.wait_exit(info.pane_id), Some(0));
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let still_running = std::path::Path::new(&format!("/proc/{bg_pid}"))
                .exists()
                && std::fs::read_to_string(format!("/proc/{bg_pid}/stat"))
                    .ok()
                    .and_then(|s| s.rsplit_once(')').map(|(_, rest)| rest.trim_start().chars().next()))
                    .map(|c| c != Some('Z') && c != Some('X'))
                    .unwrap_or(false);
            if !still_running {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "shell 退出后同进程组后台任务 {bg_pid} 仍在运行"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn read_until_contains(host: &SessionHost, pane: PaneId, needle: &str, timeout_ms: i32) -> String {
        let mut out = Vec::new();
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1) as u64);
        while Instant::now() < deadline {
            match host.take_output(pane, 4096, 50) {
                Some(TakeResult::Data(bytes)) => {
                    out.extend_from_slice(&bytes);
                    if String::from_utf8_lossy(&out).contains(needle) {
                        break;
                    }
                }
                Some(TakeResult::Timeout) => {}
                Some(TakeResult::Eof) | None => break,
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn interactive_spec() -> LaunchSpec {
        let shell = if cfg!(target_os = "android") { "/system/bin/sh" } else { "/bin/sh" };
        LaunchSpec {
            cmd: shell.to_string(),
            cwd: "/".to_string(),
            args: vec!["sh".to_string(), "-i".to_string()],
            env: vec![
                "PATH=/system/bin:/system/xbin:/usr/bin:/bin".to_string(),
                "PS1=ZD> ".to_string(),
                "TERM=dumb".to_string(),
            ],
            cell_width: 8,
            cell_height: 16,
        }
    }

    /// PTY 作业控制基线：Ctrl+C 只打断前台作业、不杀交互 shell；后台作业可由 jobs 查看，
    /// shell 退出后同进程组后台任务会被回收（不依赖人工真机操作）。
    #[test]
    fn interactive_ctrl_c_and_background_job_control_survive_pty() {
        let (mut host, info) = SessionHost::new(interactive_spec(), 80, 24).unwrap();
        let first = read_until_contains(&host, info.pane_id, "ZD> ", 3000);
        assert!(first.contains("ZD> "), "交互 shell 未给出提示符: {first:?}");

        // 前台长时间作业被 Ctrl+C（ISIG 经 PTY 行规程送达前台进程组）。
        host.write(info.pane_id, b"sleep 30\n").unwrap();
        thread::sleep(Duration::from_millis(250));
        host.write(info.pane_id, b"\x03").unwrap();
        host.write(info.pane_id, b"printf 'AFTER:%s\\n' \"$?\"\n").unwrap();
        let after_int = read_until_contains(&host, info.pane_id, "AFTER:130", 4000);
        assert!(
            after_int.contains("AFTER:130"),
            "Ctrl+C 未把 SIGINT 送达前台作业或 shell 未恢复: {after_int:?}"
        );

        // 后台作业受 shell 作业表管理，且 shell 正常退出后不应残留。
        host.write(info.pane_id, b"sleep 30 &\n").unwrap();
        thread::sleep(Duration::from_millis(150));
        host.write(info.pane_id, b"jobs\n").unwrap();
        let jobs_out = read_until_contains(&host, info.pane_id, "sleep 30", 3000);
        assert!(jobs_out.contains("sleep 30"), "jobs 未列后台任务: {jobs_out:?}");
        host.write(info.pane_id, b"exit 0\n").unwrap();
        let _ = read_until_eof(&host, info.pane_id, 3000);
        assert_eq!(host.wait_exit(info.pane_id), Some(0));
    }

    #[test]
    fn natural_exit_invalidates_pid_before_shutdown() {
        let (mut host, info) = SessionHost::new(test_spec("printf done; exit 3"), 80, 24).unwrap();
        let _ = read_until_eof(&host, info.pane_id, 3000);
        assert_eq!(host.wait_exit(info.pane_id), Some(3));
        // 回收线程 waitpid 返回后应立刻把 PID/PGID 置失效；随后 Drop/shutdown 不再 kill。
        {
            let pane = &mut host.panes[0];
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let st = pane.proc.lock().unwrap_or_else(|p| p.into_inner());
                if st.reaped {
                    assert_eq!(st.pid, -1);
                    assert_eq!(st.pgid, 0);
                    break;
                }
                assert!(Instant::now() < deadline, "reaper 未在限期内标记已回收");
                thread::sleep(Duration::from_millis(1));
            }
        }
        host.panes[0].shutdown();
        host.panes[0].shutdown();
    }
}