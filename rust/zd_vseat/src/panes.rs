// 证道终端第一方原型 · zd_vseat host 双 pane/双 seat 管理器（纯 std，候选）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! Host-side two-pane manager aligned with the current production App shape:
//! one main pane plus at most one split pane. Each pane owns an independent
//! backend instance (guest session, socketpair, shared seat page, line
//! discipline/termios, winsize/fg_pgid, output queue, reader/reaper and
//! shutdown lifecycle). The manager keeps only safe metadata: pane IDs, focus
//! and per-pane geometry. It never shares termios, input/output queues or
//! process cleanup state between panes.

use crate::output::TakeResult;
use std::fmt;
use std::time::{Duration, Instant};

pub const MAX_PANES: usize = 2;
pub const MAIN_PANE_ID: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PaneId(pub u32);

impl PaneId {
    pub const MAIN: Self = Self(MAIN_PANE_ID);

    pub fn raw(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneExit {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

impl PaneExit {
    pub fn is_success(self) -> bool {
        self.code == Some(0) && self.signal.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneError {
    PaneNotFound,
    DuplicatePaneId,
    CapacityExceeded,
    CannotCloseMain,
    ManagerClosed,
    Backend(i32),
}

impl fmt::Display for PaneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PaneError::PaneNotFound => write!(f, "pane not found"),
            PaneError::DuplicatePaneId => write!(f, "duplicate pane id"),
            PaneError::CapacityExceeded => write!(f, "pane capacity exceeded"),
            PaneError::CannotCloseMain => write!(f, "cannot close main pane"),
            PaneError::ManagerClosed => write!(f, "pane manager closed"),
            PaneError::Backend(rc) => write!(f, "pane backend error {}", rc),
        }
    }
}

impl std::error::Error for PaneError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneSpawnSpec {
    pub pane_id: PaneId,
    pub rows: u16,
    pub cols: u16,
    pub cell_width: i32,
    pub cell_height: i32,
}

/// Explicit command override for `restart_pane` (maps to `guest_path` +
/// `guest_args` in the `unix::Session` backend; vseat launcher/preload/rootfs
/// transport fields remain owned by the manager config clone).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneCommand {
    pub cmd: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneSpawnInfo {
    pub pane_id: PaneId,
    pub pid: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneSnapshot {
    pub id: PaneId,
    pub focused: bool,
    pub alive: bool,
    pub exit: Option<PaneExit>,
    pub rows: u16,
    pub cols: u16,
    pub guest_pid: i32,
}

/// Minimal backend contract used by `PaneManager`. The real implementation is
/// `unix::Session`; tests use a deterministic fake so manager routing,
/// isolation, focus, close and error semantics are exercised as behavior.
pub trait PaneBackend: Sized {
    type Config;

    fn spawn(
        config: &Self::Config,
        spec: &PaneSpawnSpec,
        command: Option<&PaneCommand>,
    ) -> Result<Self, PaneError>;
    fn feed(&mut self, bytes: &[u8]) -> Result<(), PaneError>;
    /// Try to accept input without unbounded blocking. Default preserves old
    /// all-or-nothing backends (`FakePane` and other blocking test doubles).
    fn try_feed(&mut self, bytes: &[u8]) -> Result<usize, PaneError> {
        self.feed(bytes)?;
        Ok(bytes.len())
    }
    fn resize(&mut self, rows: u16, cols: u16) -> Result<(), PaneError>;
    /// Resize plus cell pixel dimensions. Default delegates to `resize` for
    /// test doubles that do not model pixel geometry.
    fn resize_with_cells(
        &mut self,
        rows: u16,
        cols: u16,
        _cell_width: i32,
        _cell_height: i32,
    ) -> Result<(), PaneError> {
        self.resize(rows, cols)
    }
    fn output_bytes(&self) -> Vec<u8>;
    fn take_output(&self, max: usize, timeout_ms: i32) -> TakeResult;
    fn exit_status(&self) -> Option<PaneExit>;
    fn wait_exit(&mut self, timeout: Duration) -> Option<PaneExit>;
    fn is_alive(&self) -> bool;
    fn shutdown(&mut self);
    fn guest_pid(&self) -> i32;
}

struct PaneSlot<B> {
    id: PaneId,
    backend: B,
    rows: u16,
    cols: u16,
}

/// Owns at most two independent panes. `PaneId(1)` is the main pane and must
/// remain open until manager shutdown; split pane IDs are monotonically
/// allocated and are not reused after close.
pub struct PaneManager<B: PaneBackend> {
    config: B::Config,
    panes: Vec<PaneSlot<B>>,
    focus: Option<PaneId>,
    next_id: u32,
    shutdown_done: bool,
    cell_width: i32,
    cell_height: i32,
}

impl<B: PaneBackend> PaneManager<B> {
    /// Create the manager and spawn the main pane (ID 1).
    pub fn new(config: B::Config, rows: u16, cols: u16) -> Result<Self, PaneError> {
        Self::new_with_cells(config, rows, cols, 0, 0)
    }

    /// Create the manager with cell pixel dimensions for initial winsize
    /// `xpixel`/`ypixel` propagation.
    pub fn new_with_cells(
        config: B::Config,
        rows: u16,
        cols: u16,
        cell_width: i32,
        cell_height: i32,
    ) -> Result<Self, PaneError> {
        let main_id = PaneId(MAIN_PANE_ID);
        let spec = PaneSpawnSpec {
            pane_id: main_id,
            rows,
            cols,
            cell_width,
            cell_height,
        };
        let backend = B::spawn(&config, &spec, None)?;
        Ok(Self {
            config,
            panes: vec![PaneSlot {
                id: main_id,
                backend,
                rows,
                cols,
            }],
            focus: Some(main_id),
            next_id: MAIN_PANE_ID + 1,
            shutdown_done: false,
            cell_width,
            cell_height,
        })
    }

    pub fn pane_count(&self) -> usize {
        self.panes.len()
    }

    pub fn pane_ids(&self) -> Vec<PaneId> {
        self.panes.iter().map(|p| p.id).collect()
    }

    pub fn focused(&self) -> Option<PaneId> {
        self.focus
    }

    pub fn focus_pane(&mut self, id: PaneId) -> Result<(), PaneError> {
        if self.index_of(id).is_some() {
            self.focus = Some(id);
            Ok(())
        } else {
            Err(PaneError::PaneNotFound)
        }
    }

    /// Create the split pane (second and only allowed extra pane). Focus moves
    /// to the new split pane, matching production split-pane behavior.
    pub fn split_pane(&mut self, rows: u16, cols: u16) -> Result<PaneId, PaneError> {
        if self.shutdown_done {
            return Err(PaneError::ManagerClosed);
        }
        if self.panes.len() >= MAX_PANES {
            return Err(PaneError::CapacityExceeded);
        }
        // Reserve/validate the next ID before spawning anything: an ID
        // exhaustion error must not spawn a backend or mutate manager state.
        let raw_id = self.next_id;
        let next_id = raw_id.checked_add(1).ok_or(PaneError::CapacityExceeded)?;
        let id = PaneId(raw_id);
        if self.panes.iter().any(|p| p.id == id) {
            return Err(PaneError::DuplicatePaneId);
        }
        let spec = PaneSpawnSpec {
            pane_id: id,
            rows,
            cols,
            cell_width: self.cell_width,
            cell_height: self.cell_height,
        };
        let backend = B::spawn(&self.config, &spec, None)?;
        self.next_id = next_id;
        self.panes.push(PaneSlot {
            id,
            backend,
            rows,
            cols,
        });
        self.focus = Some(id);
        Ok(id)
    }

    /// Restart an existing pane with a new guest command, preserving its
    /// pane ID, geometry, focus and slot position. The old backend is shut
    /// down (kill session/process group + reap + join) before the new guest is
    /// spawned, matching production `SessionHost::restart_pane`: on spawn
    /// failure the old process is already cleaned and the slot remains present
    /// in an exited state so a later retry can reuse the same pane ID.
    pub fn restart_pane(
        &mut self,
        id: PaneId,
        cmd: &str,
        args: &[String],
    ) -> Result<PaneSpawnInfo, PaneError> {
        if self.shutdown_done {
            return Err(PaneError::ManagerClosed);
        }
        let idx = self.index_of(id).ok_or(PaneError::PaneNotFound)?;
        let rows = self.panes[idx].rows;
        let cols = self.panes[idx].cols;
        self.panes[idx].backend.shutdown();
        let spec = PaneSpawnSpec {
            pane_id: id,
            rows,
            cols,
            cell_width: self.cell_width,
            cell_height: self.cell_height,
        };
        let command = PaneCommand {
            cmd: cmd.to_string(),
            args: args.to_vec(),
        };
        let backend = B::spawn(&self.config, &spec, Some(&command))?;
        let pid = backend.guest_pid();
        self.panes[idx].backend = backend;
        Ok(PaneSpawnInfo { pane_id: id, pid })
    }

    /// Close a split pane only. The main pane cannot be closed individually
    /// (production contract); use `shutdown()` to close the whole manager.
    pub fn close_pane(&mut self, id: PaneId) -> Result<(), PaneError> {
        if id == PaneId::MAIN {
            return Err(PaneError::CannotCloseMain);
        }
        let idx = self.index_of(id).ok_or(PaneError::PaneNotFound)?;
        let mut slot = self.panes.remove(idx);
        slot.backend.shutdown();
        if self.focus == Some(id) {
            self.focus = self.panes.first().map(|p| p.id);
        }
        Ok(())
    }

    pub fn pane(&self, id: PaneId) -> Result<&B, PaneError> {
        self.panes
            .iter()
            .find(|p| p.id == id)
            .map(|p| &p.backend)
            .ok_or(PaneError::PaneNotFound)
    }

    /// Direct mutable backend access for host probes/tests. Lifecycle still
    /// belongs to the manager; callers must not drop or replace the pane here.
    pub fn pane_mut(&mut self, id: PaneId) -> Result<&mut B, PaneError> {
        self.panes
            .iter_mut()
            .find(|p| p.id == id)
            .map(|p| &mut p.backend)
            .ok_or(PaneError::PaneNotFound)
    }

    pub fn snapshot(&self, id: PaneId) -> Result<PaneSnapshot, PaneError> {
        let slot = self.slot_of(id)?;
        Ok(PaneSnapshot {
            id: slot.id,
            focused: self.focus == Some(slot.id),
            alive: slot.backend.is_alive(),
            exit: slot.backend.exit_status(),
            rows: slot.rows,
            cols: slot.cols,
            guest_pid: slot.backend.guest_pid(),
        })
    }

    pub fn write_input(&mut self, id: PaneId, bytes: &[u8]) -> Result<(), PaneError> {
        let slot = self.slot_mut(id)?;
        slot.backend.feed(bytes)
    }

    /// Bounded input acceptance used by the vseat JNI adapter: returns the
    /// accepted prefix length; `0` means queue backpressure.
    pub fn try_write_input(&mut self, id: PaneId, bytes: &[u8]) -> Result<usize, PaneError> {
        let slot = self.slot_mut(id)?;
        slot.backend.try_feed(bytes)
    }

    pub fn resize_pane(&mut self, id: PaneId, rows: u16, cols: u16) -> Result<(), PaneError> {
        self.resize_pane_with_cells(id, rows, cols, self.cell_width, self.cell_height)
    }

    pub fn resize_pane_with_cells(
        &mut self,
        id: PaneId,
        rows: u16,
        cols: u16,
        cell_width: i32,
        cell_height: i32,
    ) -> Result<(), PaneError> {
        let slot = self.slot_mut(id)?;
        slot.backend.resize_with_cells(rows, cols, cell_width, cell_height)?;
        slot.rows = rows;
        slot.cols = cols;
        self.cell_width = cell_width;
        self.cell_height = cell_height;
        Ok(())
    }

    pub fn take_output(
        &self,
        id: PaneId,
        max: usize,
        timeout_ms: i32,
    ) -> Result<TakeResult, PaneError> {
        let slot = self.slot_of(id)?;
        Ok(slot.backend.take_output(max, timeout_ms))
    }

    /// Non-blocking per-pane output read with explicit result semantics:
    /// `Data(bytes)`, `Timeout` (no data yet, not EOF) or `Eof` (drained and
    /// peer closed). Keeps `take_output`'s `TakeResult` contract visible.
    pub fn try_take_output(&self, id: PaneId, max: usize) -> Result<TakeResult, PaneError> {
        let slot = self.slot_of(id)?;
        Ok(slot.backend.take_output(max, 0))
    }

    pub fn output_bytes(&self, id: PaneId) -> Result<Vec<u8>, PaneError> {
        let slot = self.slot_of(id)?;
        Ok(slot.backend.output_bytes())
    }

    pub fn wait_output_contains(
        &self,
        id: PaneId,
        needle: &str,
        timeout: Duration,
    ) -> Result<bool, PaneError> {
        let slot = self.slot_of(id)?;
        let n = needle.as_bytes();
        if n.is_empty() {
            return Ok(true);
        }
        let deadline = Instant::now() + timeout;
        loop {
            let snap = slot.backend.output_bytes();
            if snap.len() >= n.len() && snap.windows(n.len()).any(|w| w == n) {
                return Ok(true);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(false);
            }
            std::thread::sleep((deadline - now).min(Duration::from_millis(10)));
        }
    }

    pub fn wait_exit(
        &mut self,
        id: PaneId,
        timeout: Duration,
    ) -> Result<Option<PaneExit>, PaneError> {
        let slot = self.slot_mut(id)?;
        Ok(slot.backend.wait_exit(timeout))
    }

    /// Close every pane (including main), idempotently. Drop also calls this.
    pub fn shutdown(&mut self) {
        if self.shutdown_done {
            return;
        }
        self.shutdown_done = true;
        for mut slot in self.panes.drain(..) {
            slot.backend.shutdown();
        }
        self.focus = None;
    }

    fn index_of(&self, id: PaneId) -> Option<usize> {
        self.panes.iter().position(|p| p.id == id)
    }

    fn slot_of(&self, id: PaneId) -> Result<&PaneSlot<B>, PaneError> {
        self.panes
            .iter()
            .find(|p| p.id == id)
            .ok_or(PaneError::PaneNotFound)
    }

    fn slot_mut(&mut self, id: PaneId) -> Result<&mut PaneSlot<B>, PaneError> {
        self.panes
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(PaneError::PaneNotFound)
    }
}

impl<B: PaneBackend> Drop for PaneManager<B> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::OutputQueue;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct FakeConfig {
        log: Arc<Mutex<Vec<String>>>,
        fail_spawn_pane: Arc<Mutex<Option<u32>>>,
        next_restart_pid: Arc<AtomicI32>,
    }

    struct FakePane {
        id: PaneId,
        pid: i32,
        output: OutputQueue,
        alive: bool,
        exit: Option<PaneExit>,
        rows: u16,
        cols: u16,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl FakePane {
        fn log(&self, ev: String) {
            self.log.lock().unwrap().push(ev);
        }
    }

    impl PaneBackend for FakePane {
        type Config = FakeConfig;

        fn spawn(
            config: &Self::Config,
            spec: &PaneSpawnSpec,
            command: Option<&PaneCommand>,
        ) -> Result<Self, PaneError> {
            if *config.fail_spawn_pane.lock().unwrap() == Some(spec.pane_id.raw()) {
                return Err(PaneError::Backend(-11));
            }
            let cmd_suffix = command
                .map(|c| format!(":cmd={}:{}", c.cmd, c.args.join(",")))
                .unwrap_or_default();
            config.log.lock().unwrap().push(format!(
                "spawn:{}{}:{}x{}{}",
                spec.pane_id.raw(),
                if spec.pane_id == PaneId::MAIN {
                    ":main"
                } else {
                    ":split"
                },
                spec.rows,
                spec.cols,
                cmd_suffix
            ));
            let pid = if command.is_some() {
                config.next_restart_pid.fetch_add(1, Ordering::SeqCst)
            } else {
                1000 + spec.pane_id.raw() as i32
            };
            Ok(Self {
                id: spec.pane_id,
                pid,
                output: OutputQueue::new(4096),
                alive: true,
                exit: None,
                rows: spec.rows,
                cols: spec.cols,
                log: Arc::clone(&config.log),
            })
        }

        fn feed(&mut self, bytes: &[u8]) -> Result<(), PaneError> {
            if !self.alive {
                return Err(PaneError::Backend(-3));
            }
            self.log(format!(
                "feed:{}:{}",
                self.id.raw(),
                String::from_utf8_lossy(bytes)
            ));
            self.output.push(
                format!("ECHO[{}]{}", self.id.raw(), String::from_utf8_lossy(bytes)).as_bytes(),
            );
            Ok(())
        }

        fn resize(&mut self, rows: u16, cols: u16) -> Result<(), PaneError> {
            if !self.alive {
                return Err(PaneError::Backend(-3));
            }
            self.rows = rows;
            self.cols = cols;
            self.log(format!("resize:{}:{}x{}", self.id.raw(), rows, cols));
            Ok(())
        }

        fn output_bytes(&self) -> Vec<u8> {
            self.output.snapshot()
        }

        fn take_output(&self, max: usize, timeout_ms: i32) -> TakeResult {
            self.output.take(max, timeout_ms)
        }

        fn exit_status(&self) -> Option<PaneExit> {
            self.exit
        }

        fn wait_exit(&mut self, timeout: Duration) -> Option<PaneExit> {
            if self.exit.is_some() {
                return self.exit;
            }
            if timeout.is_zero() {
                return None;
            }
            // Test hook: no asynchronous fake exit; a zero/done exit is set
            // explicitly by fake_finish() through a dedicated config path.
            None
        }

        fn is_alive(&self) -> bool {
            self.alive
        }

        fn shutdown(&mut self) {
            if !self.alive {
                self.log(format!("shutdown-idempotent:{}", self.id.raw()));
                return;
            }
            self.alive = false;
            self.exit = Some(PaneExit {
                code: None,
                signal: Some(9),
            });
            self.output
                .push(format!("EOF:{}", self.id.raw()).as_bytes());
            self.log(format!("shutdown:{}", self.id.raw()));
        }

        fn guest_pid(&self) -> i32 {
            self.pid
        }
    }

    fn cfg() -> FakeConfig {
        FakeConfig {
            log: Arc::new(Mutex::new(Vec::new())),
            fail_spawn_pane: Arc::new(Mutex::new(None)),
            next_restart_pid: Arc::new(AtomicI32::new(5000)),
        }
    }

    fn set_fail_spawn_pane(c: &FakeConfig, pane: Option<u32>) {
        *c.fail_spawn_pane.lock().unwrap() = pane;
    }

    #[test]
    fn two_panes_have_independent_input_output_and_geometry() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        let main = PaneId::MAIN;
        let split = m.split_pane(12, 80).unwrap();
        assert_eq!(m.focused(), Some(split));
        assert_eq!(m.pane_count(), 2);
        assert_eq!(m.snapshot(main).unwrap().guest_pid, 1001);
        assert_eq!(m.snapshot(split).unwrap().guest_pid, 1002);
        assert_ne!(
            m.snapshot(main).unwrap().guest_pid,
            m.snapshot(split).unwrap().guest_pid
        );

        m.write_input(main, b"MAIN-ONLY").unwrap();
        m.write_input(split, b"SPLIT-ONLY").unwrap();
        let main_out = m.output_bytes(main).unwrap();
        let split_out = m.output_bytes(split).unwrap();
        assert!(String::from_utf8_lossy(&main_out).contains("ECHO[1]MAIN-ONLY"));
        assert!(!String::from_utf8_lossy(&main_out).contains("SPLIT-ONLY"));
        assert!(String::from_utf8_lossy(&split_out).contains("ECHO[2]SPLIT-ONLY"));
        assert!(!String::from_utf8_lossy(&split_out).contains("MAIN-ONLY"));
        assert_eq!(m.snapshot(main).unwrap().rows, 24);
        assert_eq!(m.snapshot(split).unwrap().rows, 12);

        m.resize_pane(main, 40, 120).unwrap();
        m.resize_pane(split, 10, 60).unwrap();
        assert_eq!(
            (
                m.snapshot(main).unwrap().rows,
                m.snapshot(main).unwrap().cols
            ),
            (40, 120)
        );
        assert_eq!(
            (
                m.snapshot(split).unwrap().rows,
                m.snapshot(split).unwrap().cols
            ),
            (10, 60)
        );
        m.focus_pane(main).unwrap();
        assert_eq!(m.focused(), Some(main));
        assert!(m.snapshot(main).unwrap().focused);
        assert!(!m.snapshot(split).unwrap().focused);
    }

    #[test]
    fn close_split_keeps_main_alive_and_cleans_only_split() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        let split = m.split_pane(12, 80).unwrap();
        m.write_input(PaneId::MAIN, b"main-before").unwrap();
        m.write_input(split, b"split-before").unwrap();
        m.close_pane(split).unwrap();
        assert_eq!(m.pane_count(), 1);
        assert_eq!(m.focused(), Some(PaneId::MAIN));
        assert!(matches!(m.pane(split), Err(PaneError::PaneNotFound)));
        assert!(m.snapshot(PaneId::MAIN).unwrap().alive);
        m.write_input(PaneId::MAIN, b"main-after").unwrap();
        let out = String::from_utf8_lossy(&m.output_bytes(PaneId::MAIN).unwrap()).into_owned();
        assert!(out.contains("main-before"));
        assert!(out.contains("main-after"));
        let log = c.log.lock().unwrap().clone();
        assert!(log.iter().any(|e| e == "shutdown:2"));
        assert!(!log.iter().any(|e| e == "shutdown:1"));
        // Re-split gets a fresh monotonic ID, never the closed ID 2.
        let split2 = m.split_pane(12, 80).unwrap();
        assert_eq!(split2, PaneId(3));
        assert_eq!(m.pane_count(), 2);
    }

    #[test]
    fn invalid_ids_capacity_and_main_close_fail_closed() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c, 24, 80).unwrap();
        assert_eq!(m.close_pane(PaneId::MAIN), Err(PaneError::CannotCloseMain));
        assert_eq!(m.focus_pane(PaneId(99)), Err(PaneError::PaneNotFound));
        assert_eq!(
            m.write_input(PaneId(99), b"x"),
            Err(PaneError::PaneNotFound)
        );
        assert_eq!(
            m.resize_pane(PaneId(99), 10, 10),
            Err(PaneError::PaneNotFound)
        );
        assert_eq!(
            m.take_output(PaneId(99), 8, 0),
            Err(PaneError::PaneNotFound)
        );
        assert_eq!(
            m.try_take_output(PaneId(99), 8),
            Err(PaneError::PaneNotFound)
        );
        assert_eq!(
            m.restart_pane(PaneId(99), "/bin/x", &[]),
            Err(PaneError::PaneNotFound)
        );
        assert_eq!(m.snapshot(PaneId(99)), Err(PaneError::PaneNotFound));
        let split = m.split_pane(12, 80).unwrap();
        assert_eq!(m.split_pane(12, 80), Err(PaneError::CapacityExceeded));
        m.close_pane(split).unwrap();
        assert_eq!(m.close_pane(split), Err(PaneError::PaneNotFound));
        assert_eq!(m.focus_pane(split), Err(PaneError::PaneNotFound));
        assert_eq!(
            m.restart_pane(split, "/bin/x", &[]),
            Err(PaneError::PaneNotFound)
        );
    }

    #[test]
    fn split_spawn_failure_keeps_main_and_focus_intact() {
        let c = cfg();
        set_fail_spawn_pane(&c, Some(2));
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        assert_eq!(m.split_pane(12, 80), Err(PaneError::Backend(-11)));
        assert_eq!(m.pane_count(), 1);
        assert_eq!(m.focused(), Some(PaneId::MAIN));
        assert!(m.snapshot(PaneId::MAIN).unwrap().alive);
        // Failed spawn must not advance next_id.
        assert_eq!(m.next_id, 2);
        // Retry on the same manager after fault clears uses the same fresh ID.
        set_fail_spawn_pane(&c, None);
        let split = m.split_pane(12, 80).unwrap();
        assert_eq!(split, PaneId(2));
        assert_eq!(m.pane_count(), 2);
        assert_eq!(m.focused(), Some(split));
        assert_eq!(m.snapshot(PaneId::MAIN).unwrap().guest_pid, 1001);
        assert_eq!(m.snapshot(split).unwrap().guest_pid, 1002);
        let log = c.log.lock().unwrap().clone();
        assert_eq!(
            log.iter()
                .filter(|e| e.as_str() == "spawn:2:split:12x80")
                .count(),
            1
        );
    }

    #[test]
    fn shutdown_rejects_new_split_and_restart_without_spawning() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        let split = m.split_pane(12, 80).unwrap();
        m.shutdown();
        assert_eq!(m.pane_count(), 0);
        assert_eq!(m.focused(), None);
        let log_len = c.log.lock().unwrap().len();
        assert_eq!(m.split_pane(12, 80), Err(PaneError::ManagerClosed));
        assert_eq!(
            m.restart_pane(PaneId::MAIN, "/bin/true", &[]),
            Err(PaneError::ManagerClosed)
        );
        assert_eq!(
            m.restart_pane(split, "/bin/true", &[]),
            Err(PaneError::ManagerClosed)
        );
        assert_eq!(m.pane_count(), 0);
        assert_eq!(m.focused(), None);
        assert_eq!(c.log.lock().unwrap().len(), log_len);
        // Repeated shutdown stays idempotent and cannot spawn anything else.
        m.shutdown();
        let log = c.log.lock().unwrap().clone();
        assert_eq!(log.iter().filter(|e| e.as_str() == "shutdown:1").count(), 1);
        assert_eq!(log.iter().filter(|e| e.as_str() == "shutdown:2").count(), 1);
        assert_eq!(log.iter().filter(|e| e.starts_with("spawn:")).count(), 2);
    }

    #[test]
    fn try_take_output_distinguishes_timeout_data_and_eof() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c, 24, 80).unwrap();
        assert_eq!(m.try_take_output(PaneId::MAIN, 64), Ok(TakeResult::Timeout));
        m.write_input(PaneId::MAIN, b"hello").unwrap();
        let out = m.try_take_output(PaneId::MAIN, 64).unwrap();
        match out {
            TakeResult::Data(bytes) => {
                assert!(String::from_utf8_lossy(&bytes).contains("ECHO[1]hello"));
            }
            other => panic!("expected Data, got {:?}", other),
        }
        assert_eq!(m.try_take_output(PaneId::MAIN, 64), Ok(TakeResult::Timeout));
        m.pane_mut(PaneId::MAIN).unwrap().output.mark_eof();
        assert_eq!(m.try_take_output(PaneId::MAIN, 64), Ok(TakeResult::Eof));
    }

    #[test]
    fn next_id_overflow_is_rejected_before_spawn_without_mutation() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        m.next_id = u32::MAX;
        let log_len = c.log.lock().unwrap().len();
        assert_eq!(m.split_pane(12, 80), Err(PaneError::CapacityExceeded));
        assert_eq!(m.next_id, u32::MAX);
        assert_eq!(m.pane_count(), 1);
        assert_eq!(m.focused(), Some(PaneId::MAIN));
        assert_eq!(c.log.lock().unwrap().len(), log_len);
        assert!(m.snapshot(PaneId::MAIN).unwrap().alive);
    }

    #[test]
    fn restart_pane_preserves_identity_geometry_focus_and_replaces_backend() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        let split = m.split_pane(12, 100).unwrap();
        m.resize_pane(PaneId::MAIN, 30, 90).unwrap();
        let old_main_pid = m.snapshot(PaneId::MAIN).unwrap().guest_pid;
        let old_split_pid = m.snapshot(split).unwrap().guest_pid;
        // Focus main, restart main while split remains focused target after
        // switching back, then restart split while main keeps focus.
        m.focus_pane(PaneId::MAIN).unwrap();
        let main_info = m
            .restart_pane(
                PaneId::MAIN,
                "/bin/alt",
                &["one".to_string(), "two".to_string()],
            )
            .unwrap();
        assert_eq!(main_info.pane_id, PaneId::MAIN);
        assert_ne!(main_info.pid, old_main_pid);
        let main_snap = m.snapshot(PaneId::MAIN).unwrap();
        assert!(main_snap.alive);
        assert_eq!(main_snap.guest_pid, main_info.pid);
        assert_eq!((main_snap.rows, main_snap.cols), (30, 90));
        assert!(main_snap.focused);
        assert_eq!(m.focused(), Some(PaneId::MAIN));
        assert_eq!(m.pane_count(), 2);
        assert_eq!(m.next_id, 3);
        let split_snap = m.snapshot(split).unwrap();
        assert!(split_snap.alive);
        assert_eq!(split_snap.guest_pid, old_split_pid);
        assert_eq!((split_snap.rows, split_snap.cols), (12, 100));
        assert!(!split_snap.focused);

        // Repeated restart of main yields another fresh backend/pid and keeps
        // geometry/focus.
        let main_info2 = m.restart_pane(PaneId::MAIN, "/bin/alt2", &[]).unwrap();
        assert_eq!(main_info2.pane_id, PaneId::MAIN);
        assert_ne!(main_info2.pid, main_info.pid);
        assert_eq!(m.snapshot(PaneId::MAIN).unwrap().guest_pid, main_info2.pid);
        assert_eq!(
            (
                m.snapshot(PaneId::MAIN).unwrap().rows,
                m.snapshot(PaneId::MAIN).unwrap().cols
            ),
            (30, 90)
        );
        assert_eq!(m.focused(), Some(PaneId::MAIN));

        // Focus split, restart split: geometry and focus stay, main untouched.
        m.focus_pane(split).unwrap();
        let split_info = m.restart_pane(split, "/bin/split-alt", &[]).unwrap();
        assert_eq!(split_info.pane_id, split);
        assert_ne!(split_info.pid, old_split_pid);
        let split_snap2 = m.snapshot(split).unwrap();
        assert!(split_snap2.alive);
        assert_eq!(split_snap2.guest_pid, split_info.pid);
        assert_eq!((split_snap2.rows, split_snap2.cols), (12, 100));
        assert!(split_snap2.focused);
        assert_eq!(m.focused(), Some(split));
        let main_snap2 = m.snapshot(PaneId::MAIN).unwrap();
        assert!(main_snap2.alive);
        assert_eq!(main_snap2.guest_pid, main_info2.pid);
        assert!(!main_snap2.focused);

        // Restarting split while main is focused must not steal focus.
        m.focus_pane(PaneId::MAIN).unwrap();
        let split_info2 = m.restart_pane(split, "/bin/split-alt2", &[]).unwrap();
        assert_ne!(split_info2.pid, split_info.pid);
        assert_eq!(m.focused(), Some(PaneId::MAIN));
        assert!(m.snapshot(PaneId::MAIN).unwrap().focused);
        assert!(!m.snapshot(split).unwrap().focused);
        let log = c.log.lock().unwrap().clone();
        assert!(log
            .iter()
            .any(|e| { e == "spawn:1:main:30x90:cmd=/bin/alt:one,two" }));
        assert!(log.iter().any(|e| e == "shutdown:1"));
        assert!(log.iter().any(|e| e == "shutdown:2"));
    }

    #[test]
    fn restart_pane_failure_keeps_dead_slot_and_allows_same_id_retry() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        m.resize_pane(PaneId::MAIN, 30, 90).unwrap();
        let split = m.split_pane(12, 100).unwrap();
        m.focus_pane(split).unwrap();
        let old_main_pid = m.snapshot(PaneId::MAIN).unwrap().guest_pid;
        set_fail_spawn_pane(&c, Some(PaneId::MAIN.raw()));
        assert_eq!(
            m.restart_pane(PaneId::MAIN, "/bin/fail", &[]),
            Err(PaneError::Backend(-11))
        );
        let main_snap = m.snapshot(PaneId::MAIN).unwrap();
        assert!(!main_snap.alive);
        assert_eq!(main_snap.exit.unwrap().signal, Some(9));
        assert_eq!(main_snap.guest_pid, old_main_pid);
        assert_eq!((main_snap.rows, main_snap.cols), (30, 90));
        assert!(!main_snap.focused);
        assert_eq!(m.focused(), Some(split));
        assert_eq!(m.pane_count(), 2);
        assert!(m.snapshot(split).unwrap().alive);
        assert_eq!(m.snapshot(split).unwrap().guest_pid, 1002);
        let log = c.log.lock().unwrap().clone();
        assert_eq!(log.iter().filter(|e| e.as_str() == "shutdown:1").count(), 1);
        assert_eq!(log.iter().filter(|e| e.starts_with("spawn:1:")).count(), 1);
        assert!(log.iter().any(|e| e == "spawn:1:main:24x80"));
        // Retry on the SAME manager after fault clears reuses same id/slot.
        set_fail_spawn_pane(&c, None);
        let info = m.restart_pane(PaneId::MAIN, "/bin/recover", &[]).unwrap();
        assert_eq!(info.pane_id, PaneId::MAIN);
        assert_ne!(info.pid, old_main_pid);
        let recovered = m.snapshot(PaneId::MAIN).unwrap();
        assert!(recovered.alive);
        assert_eq!(recovered.guest_pid, info.pid);
        assert_eq!((recovered.rows, recovered.cols), (30, 90));
        assert_eq!(m.focused(), Some(split));
        assert_eq!(m.next_id, 3);

        // Failure on split keeps main alive and preserves split slot geometry.
        set_fail_spawn_pane(&c, Some(split.raw()));
        let split_old_pid = m.snapshot(split).unwrap().guest_pid;
        assert_eq!(
            m.restart_pane(split, "/bin/split-fail", &[]),
            Err(PaneError::Backend(-11))
        );
        let split_snap = m.snapshot(split).unwrap();
        assert!(!split_snap.alive);
        assert_eq!(split_snap.guest_pid, split_old_pid);
        assert_eq!((split_snap.rows, split_snap.cols), (12, 100));
        assert_eq!(m.focused(), Some(split));
        assert!(m.snapshot(PaneId::MAIN).unwrap().alive);
        assert_eq!(m.snapshot(PaneId::MAIN).unwrap().guest_pid, info.pid);
    }

    #[test]
    fn manager_shutdown_and_drop_clean_all_panes_idempotently() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        let split = m.split_pane(12, 80).unwrap();
        assert!(m.snapshot(PaneId::MAIN).unwrap().alive);
        assert!(m.snapshot(split).unwrap().alive);
        m.shutdown();
        assert_eq!(m.pane_count(), 0);
        assert_eq!(m.focused(), None);
        assert_eq!(m.snapshot(PaneId::MAIN), Err(PaneError::PaneNotFound));
        assert_eq!(m.snapshot(split), Err(PaneError::PaneNotFound));
        m.shutdown();
        let log = c.log.lock().unwrap().clone();
        assert_eq!(log.iter().filter(|e| e.as_str() == "shutdown:1").count(), 1);
        assert_eq!(log.iter().filter(|e| e.as_str() == "shutdown:2").count(), 1);

        // Drop path with a live manager closes remaining panes.
        let c2 = cfg();
        {
            let mut m2 = PaneManager::<FakePane>::new(c2.clone(), 24, 80).unwrap();
            let _ = m2.split_pane(12, 80).unwrap();
        }
        let log2 = c2.log.lock().unwrap().clone();
        assert_eq!(
            log2.iter().filter(|e| e.as_str() == "shutdown:1").count(),
            1
        );
        assert_eq!(
            log2.iter().filter(|e| e.as_str() == "shutdown:2").count(),
            1
        );
    }

    #[test]
    fn wait_exit_and_exit_query_are_per_pane() {
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c, 24, 80).unwrap();
        let split = m.split_pane(12, 80).unwrap();
        // Simulate only main exiting while split stays alive.
        {
            let main = m.pane_mut(PaneId::MAIN).unwrap();
            main.alive = false;
            main.exit = Some(PaneExit {
                code: Some(7),
                signal: None,
            });
        }
        assert!(!m.snapshot(PaneId::MAIN).unwrap().alive);
        assert_eq!(
            m.snapshot(PaneId::MAIN).unwrap().exit.unwrap().code,
            Some(7)
        );
        assert!(m.snapshot(split).unwrap().alive);
        assert_eq!(m.wait_exit(split, Duration::from_millis(1)).unwrap(), None);
        assert_eq!(
            m.wait_exit(PaneId::MAIN, Duration::from_millis(1))
                .unwrap()
                .unwrap()
                .code,
            Some(7)
        );
    }

    #[test]
    fn fake_config_is_not_shared_between_manager_and_panes() {
        // Sanity check: each fake backend owns its own queue; check via map
        // that handles are distinct and output never aliases.
        let c = cfg();
        let mut m = PaneManager::<FakePane>::new(c, 24, 80).unwrap();
        let split = m.split_pane(12, 80).unwrap();
        let mut seen: HashMap<PaneId, usize> = HashMap::new();
        for id in [PaneId::MAIN, split] {
            let len = m.output_bytes(id).unwrap().len();
            assert!(seen.insert(id, len).is_none());
        }
        m.write_input(split, b"only-split").unwrap();
        assert!(m.output_bytes(PaneId::MAIN).unwrap().is_empty());
        assert!(!m.output_bytes(split).unwrap().is_empty());
    }
}
