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
    Backend(i32),
}

impl fmt::Display for PaneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PaneError::PaneNotFound => write!(f, "pane not found"),
            PaneError::DuplicatePaneId => write!(f, "duplicate pane id"),
            PaneError::CapacityExceeded => write!(f, "pane capacity exceeded"),
            PaneError::CannotCloseMain => write!(f, "cannot close main pane"),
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

    fn spawn(config: &Self::Config, spec: &PaneSpawnSpec) -> Result<Self, PaneError>;
    fn feed(&mut self, bytes: &[u8]) -> Result<(), PaneError>;
    fn resize(&mut self, rows: u16, cols: u16) -> Result<(), PaneError>;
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
}

impl<B: PaneBackend> PaneManager<B> {
    /// Create the manager and spawn the main pane (ID 1).
    pub fn new(config: B::Config, rows: u16, cols: u16) -> Result<Self, PaneError> {
        let main_id = PaneId(MAIN_PANE_ID);
        let spec = PaneSpawnSpec {
            pane_id: main_id,
            rows,
            cols,
        };
        let backend = B::spawn(&config, &spec)?;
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
        if self.panes.len() >= MAX_PANES {
            return Err(PaneError::CapacityExceeded);
        }
        let id = PaneId(self.next_id);
        if self.panes.iter().any(|p| p.id == id) {
            return Err(PaneError::DuplicatePaneId);
        }
        let spec = PaneSpawnSpec {
            pane_id: id,
            rows,
            cols,
        };
        let backend = B::spawn(&self.config, &spec)?;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(PaneError::CapacityExceeded)?;
        self.panes.push(PaneSlot {
            id,
            backend,
            rows,
            cols,
        });
        self.focus = Some(id);
        Ok(id)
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

    pub fn resize_pane(&mut self, id: PaneId, rows: u16, cols: u16) -> Result<(), PaneError> {
        let slot = self.slot_mut(id)?;
        slot.backend.resize(rows, cols)?;
        slot.rows = rows;
        slot.cols = cols;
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

    pub fn try_take_output(&self, id: PaneId, max: usize) -> Result<Vec<u8>, PaneError> {
        let slot = self.slot_of(id)?;
        match slot.backend.take_output(max, 0) {
            TakeResult::Data(d) => Ok(d),
            TakeResult::Timeout | TakeResult::Eof => Ok(Vec::new()),
        }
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
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct FakeConfig {
        log: Arc<Mutex<Vec<String>>>,
        fail_spawn_pane: Option<u32>,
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

        fn spawn(config: &Self::Config, spec: &PaneSpawnSpec) -> Result<Self, PaneError> {
            if config.fail_spawn_pane == Some(spec.pane_id.raw()) {
                return Err(PaneError::Backend(-11));
            }
            config.log.lock().unwrap().push(format!(
                "spawn:{}{}:{}x{}",
                spec.pane_id.raw(),
                if spec.pane_id == PaneId::MAIN {
                    ":main"
                } else {
                    ":split"
                },
                spec.rows,
                spec.cols
            ));
            Ok(Self {
                id: spec.pane_id,
                pid: 1000 + spec.pane_id.raw() as i32,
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
            fail_spawn_pane: None,
        }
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
        assert_eq!(m.snapshot(PaneId(99)), Err(PaneError::PaneNotFound));
        let split = m.split_pane(12, 80).unwrap();
        assert_eq!(m.split_pane(12, 80), Err(PaneError::CapacityExceeded));
        m.close_pane(split).unwrap();
        assert_eq!(m.close_pane(split), Err(PaneError::PaneNotFound));
        assert_eq!(m.focus_pane(split), Err(PaneError::PaneNotFound));
    }

    #[test]
    fn split_spawn_failure_keeps_main_and_focus_intact() {
        let c = FakeConfig {
            log: Arc::new(Mutex::new(Vec::new())),
            fail_spawn_pane: Some(2),
        };
        let mut m = PaneManager::<FakePane>::new(c.clone(), 24, 80).unwrap();
        assert_eq!(m.split_pane(12, 80), Err(PaneError::Backend(-11)));
        assert_eq!(m.pane_count(), 1);
        assert_eq!(m.focused(), Some(PaneId::MAIN));
        assert!(m.snapshot(PaneId::MAIN).unwrap().alive);
        // Retry after fault clears uses next fresh split id.
        let c2 = FakeConfig {
            log: Arc::clone(&c.log),
            fail_spawn_pane: None,
        };
        let mut m2 = PaneManager::<FakePane>::new(c2, 24, 80).unwrap();
        assert_eq!(m2.split_pane(12, 80).unwrap(), PaneId(2));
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
