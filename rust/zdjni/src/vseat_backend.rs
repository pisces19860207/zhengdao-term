// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 虚席 host 生产等价适配层（候选，默认关闭）。
//!
//! 本模块复用第一方 `zd_vseat` crate（原 tools/zd-sv/vseat-host，收编后不改其行为），把主 pane + split pane
//! 的 seat/行规程/输出队列/重启/关闭语义适配成与 `zd_session::SessionHost` 同形的
//! 后端；JNI 层通过显式引擎选择开关决定走旧 SessionHost（默认）还是本候选。

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use zd_vseat::panes::{PaneBackend, PaneError, PaneExit, PaneId, PaneManager, PaneSpawnInfo};

pub const ENGINE_LEGACY: u8 = 0;
pub const ENGINE_VSEAT: u8 = 1;

/// 与 `zd_vseat::output::TakeResult` / 旧 `zd_session` 输出队列解耦的
/// 统一输出读取结果，供 JNI 层在 legacy / vseat / vseat-qa 三种构建下共用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakeResult {
    Data(Vec<u8>),
    Timeout,
    Eof,
}

/// 与旧 `zd_session::model::PaneGeometry` 字段一致的本地几何快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneGeometry {
    pub pane_id: u32,
    pub cols: u16,
    pub rows: u16,
}

fn convert_take_result(result: zd_vseat::output::TakeResult) -> TakeResult {
    match result {
        zd_vseat::output::TakeResult::Data(bytes) => TakeResult::Data(bytes),
        zd_vseat::output::TakeResult::Timeout => TakeResult::Timeout,
        zd_vseat::output::TakeResult::Eof => TakeResult::Eof,
    }
}

#[cfg(feature = "vseat-qa")]
const DEFAULT_ENGINE_MODE: u8 = ENGINE_VSEAT;
#[cfg(not(feature = "vseat-qa"))]
const DEFAULT_ENGINE_MODE: u8 = ENGINE_LEGACY;

static ENGINE_MODE: AtomicU8 = AtomicU8::new(DEFAULT_ENGINE_MODE);
static TRANSPORT: OnceLock<Mutex<Option<VseatTransport>>> = OnceLock::new();
static PLAN_CONFIG: OnceLock<Mutex<Option<PlanConfig>>> = OnceLock::new();
static PLAN_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
#[cfg(test)]
pub(crate) static ENGINE_TEST_LOCK: Mutex<()> = Mutex::new(());

/// 虚径 P0-3 生产启动规划库应提供的传输参数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VseatTransport {
    pub launcher: String,
    pub preload: String,
    pub root: String,
    pub binds: String,
    pub host_root: Option<String>,
    pub seat_file: String,
}

impl VseatTransport {
    pub fn new(
        launcher: impl Into<String>,
        preload: impl Into<String>,
        root: impl Into<String>,
        binds: impl Into<String>,
        host_root: Option<String>,
        seat_file: impl Into<String>,
    ) -> Result<Self, String> {
        let transport = Self {
            launcher: launcher.into(),
            preload: preload.into(),
            root: root.into(),
            binds: binds.into(),
            host_root,
            seat_file: seat_file.into(),
        };
        transport.validate()?;
        Ok(transport)
    }

    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("launcher", self.launcher.as_str()),
            ("preload", self.preload.as_str()),
            ("root", self.root.as_str()),
            ("binds", self.binds.as_str()),
            ("seat_file", self.seat_file.as_str()),
        ] {
            if value.is_empty() {
                return Err(format!("vseat transport {name} must not be empty"));
            }
            if value.contains('\0') {
                return Err(format!("vseat transport {name} contains NUL"));
            }
        }
        if let Some(host_root) = &self.host_root {
            if host_root.contains('\0') {
                return Err("vseat transport host_root contains NUL".to_string());
            }
        }
        Ok(())
    }
}

/// 由 `zd_vpath_launch::plan_launch` 生成的虚席启动配置模板。
/// 每次 `sessionHostCreate` 基于模板复制一份并分配独立 seat 路径。
#[derive(Clone, Debug)]
pub struct PlanConfig {
    pub config: zd_vseat::unix::SessionConfig,
    pub seat_dir: String,
}

pub fn engine_mode() -> u8 {
    ENGINE_MODE.load(Ordering::SeqCst)
}

/// 切换后端引擎。生产构建默认恒为 `ENGINE_LEGACY`；`vseat-qa` 构建取消
/// legacy 引擎（编译期强制虚席），任何回退 legacy 的请求都 fail-closed。
pub fn set_engine_mode(mode: i32) -> Result<(), String> {
    match mode {
        0 => {
            #[cfg(feature = "vseat-qa")]
            {
                let _ = ENGINE_LEGACY;
                return Err("legacy engine is disabled in vseat-qa build".to_string());
            }
            #[cfg(not(feature = "vseat-qa"))]
            {
                ENGINE_MODE.store(ENGINE_LEGACY, Ordering::SeqCst);
                Ok(())
            }
        }
        1 => {
            if !cfg!(unix) {
                return Err("vseat backend is only available on unix targets".to_string());
            }
            if current_transport().is_none() && current_plan().is_none() {
                return Err("vseat transport is not configured".to_string());
            }
            ENGINE_MODE.store(ENGINE_VSEAT, Ordering::SeqCst);
            Ok(())
        }
        other => Err(format!("unknown session host engine mode {other}")),
    }
}

pub fn configure_transport(transport: VseatTransport) -> Result<(), String> {
    #[cfg(feature = "vseat-qa")]
    {
        let _ = transport;
        return Err("manual vseat transport is disabled in vseat-qa build; use sessionHostConfigureVseatPlan".to_string());
    }
    #[cfg(not(feature = "vseat-qa"))]
    {
        transport.validate()?;
        let slot = TRANSPORT.get_or_init(|| Mutex::new(None));
        let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
        *guard = Some(transport);
        Ok(())
    }
}

pub fn configure_plan(mut plan: PlanConfig) -> Result<(), String> {
    if plan.seat_dir.is_empty() || plan.seat_dir.contains('\0') {
        return Err("vseat seat_dir must not be empty or contain NUL".to_string());
    }
    plan.config.seat_file = build_seat_file(&plan.seat_dir);
    let slot = PLAN_CONFIG.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
    *guard = Some(plan);
    Ok(())
}

fn build_seat_file(seat_dir: &str) -> String {
    let seq = PLAN_SEQ.fetch_add(1, Ordering::SeqCst);
    format!(
        "{}/vseat-seat-{}-{}.bin",
        seat_dir.trim_end_matches('/'),
        std::process::id(),
        seq
    )
}

pub fn current_plan() -> Option<PlanConfig> {
    PLAN_CONFIG
        .get()
        .and_then(|slot| slot.lock().unwrap_or_else(|p| p.into_inner()).clone())
}

/// 为一次新建会话生成带独立 seat 文件路径的 `SessionConfig`。
pub fn plan_session_config() -> Result<zd_vseat::unix::SessionConfig, String> {
    let plan = current_plan().ok_or_else(|| "vseat plan is not configured".to_string())?;
    let mut cfg = plan.config.clone();
    cfg.seat_file = build_seat_file(&plan.seat_dir);
    Ok(cfg)
}

pub fn current_transport() -> Option<VseatTransport> {
    TRANSPORT
        .get()
        .and_then(|slot| slot.lock().unwrap_or_else(|p| p.into_inner()).clone())
}

/// 解析生产 LaunchSpec 的环境变量数组（`KEY=VALUE`）并拒绝覆盖虚席传输保留键。
pub fn parse_extra_env(env: &[String]) -> Result<Vec<(String, String)>, String> {
    const RESERVED: &[&str] = &[
        "LD_PRELOAD",
        "ZD_SV_ROOT",
        "ZD_SV_BINDS",
        "ZD_SV_HOST_ROOT",
        "ZD_VSEAT_FD",
    ];
    let mut out = Vec::with_capacity(env.len());
    for entry in env {
        let Some((key, value)) = entry.split_once('=') else {
            return Err("invalid env entry (missing '=')".to_string());
        };
        if key.is_empty() {
            return Err("invalid env entry (empty key)".to_string());
        }
        if key.contains('\0') || value.contains('\0') {
            return Err("invalid env entry (contains NUL)".to_string());
        }
        if RESERVED.contains(&key) {
            return Err(format!("reserved env key {key} cannot be overridden"));
        }
        out.push((key.to_string(), value.to_string()));
    }
    Ok(out)
}

#[cfg(all(unix, feature = "legacy-pty"))]
pub fn session_config_from_launch(
    transport: &VseatTransport,
    spec: &zd_session::host::LaunchSpec,
) -> Result<zd_vseat::unix::SessionConfig, String> {
    transport.validate()?;
    if spec.cmd.is_empty() {
        return Err("launch cmd must not be empty".to_string());
    }
    if spec.cmd.contains('\0') || spec.args.iter().any(|a| a.contains('\0')) {
        return Err("launch cmd/args contains NUL".to_string());
    }
    let extra_env = parse_extra_env(&spec.env)?;
    let cwd = if spec.cwd.is_empty() {
        "/".to_string()
    } else {
        spec.cwd.clone()
    };
    Ok(zd_vseat::unix::SessionConfig {
        launcher: transport.launcher.clone(),
        preload: transport.preload.clone(),
        root: transport.root.clone(),
        binds: transport.binds.clone(),
        host_root: transport.host_root.clone().unwrap_or_default(),
        seat_file: transport.seat_file.clone(),
        guest_path: spec.cmd.clone(),
        guest_args: spec.args.clone(),
        extra_env,
        cwd,
        cell_width: spec.cell_width,
        cell_height: spec.cell_height,
    })
}

/// 将虚径 P0-3 `LaunchPlan` 映射为虚席 `SessionConfig`。
/// `plan.args[0]` 必须是 launcher 自身，`args[1]` 为 guest program。
#[cfg(unix)]
pub fn session_config_from_plan(
    plan: &zd_vpath_launch::LaunchPlan,
    seat_file: &str,
    cell_width: i32,
    cell_height: i32,
) -> Result<zd_vseat::unix::SessionConfig, String> {
    if plan.cmd.is_empty() || plan.args.len() < 2 {
        return Err("launch plan missing launcher/guest program".to_string());
    }
    if plan.args[0] != plan.cmd {
        return Err("launch plan args[0] must equal plan.cmd (launcher itself)".to_string());
    }
    if plan.guest_program.is_empty() || plan.args[1] != plan.guest_program {
        return Err("launch plan guest_program mismatch with args[1]".to_string());
    }
    if seat_file.is_empty() || seat_file.contains('\0') {
        return Err("vseat seat_file must not be empty or contain NUL".to_string());
    }
    let launcher = plan.args[0].clone();
    let guest_path = plan.args[1].clone();
    let guest_args = plan.args[2..].to_vec();
    if launcher.contains('\0')
        || guest_path.contains('\0')
        || guest_args.iter().any(|a| a.contains('\0'))
    {
        return Err("launch plan args contains NUL".to_string());
    }
    // M6a 生产链：启动器静态内嵌 Rust 引擎，launch plan 不含 LD_PRELOAD；
    // preload 为空字符串 ⇒ SessionConfig 不设置 LD_PRELOAD（无注入通道）。
    // preload 非空只可能来自测试夹具的旧 LD_PRELOAD 计划，原样传递（不得进入生产默认）。
    let preload = plan.env_value("LD_PRELOAD").unwrap_or("").to_string();
    let root = plan
        .env_value("ZD_SV_ROOT")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "launch plan missing ZD_SV_ROOT".to_string())?
        .to_string();
    let binds = plan
        .env_value("ZD_SV_BINDS")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "launch plan missing ZD_SV_BINDS".to_string())?
        .to_string();
    let host_root = plan
        .env_value("ZD_SV_HOST_ROOT")
        .unwrap_or("")
        .to_string();
    const RESERVED: &[&str] = &[
        "LD_PRELOAD",
        "ZD_SV_ROOT",
        "ZD_SV_BINDS",
        "ZD_SV_HOST_ROOT",
        "ZD_VSEAT_FD",
    ];
    let mut extra_env = Vec::new();
    for entry in &plan.env {
        let Some((key, value)) = entry.split_once('=') else {
            return Err("invalid plan env entry (missing '=')".to_string());
        };
        if key.is_empty() || key.contains('\0') || value.contains('\0') {
            return Err("invalid plan env entry".to_string());
        }
        if RESERVED.contains(&key) {
            continue;
        }
        extra_env.push((key.to_string(), value.to_string()));
    }
    if plan.cwd.is_empty() || plan.cwd.contains('\0') {
        return Err("launch plan cwd must not be empty or contain NUL".to_string());
    }
    if cell_width < 0 || cell_height < 0 {
        return Err("cell dimensions must not be negative".to_string());
    }
    Ok(zd_vseat::unix::SessionConfig {
        launcher,
        preload,
        root,
        binds,
        host_root,
        seat_file: seat_file.to_string(),
        guest_path,
        guest_args,
        extra_env,
        cwd: plan.cwd.clone(),
        cell_width,
        cell_height,
    })
}

/// 适配后的虚席双 pane 会话。所有 pane 状态都只经由 `PaneManager` 修改。
pub struct VseatHost<B: PaneBackend> {
    manager: PaneManager<B>,
    total_cols: u16,
    total_rows: u16,
}

impl<B: PaneBackend> VseatHost<B> {
    pub fn new(
        config: B::Config,
        rows: u16,
        cols: u16,
        cell_width: i32,
        cell_height: i32,
    ) -> Result<(Self, PaneSpawnInfo), PaneError> {
        let rows = rows.max(1);
        let cols = cols.max(1);
        let manager = PaneManager::new_with_cells(config, rows, cols, cell_width, cell_height)?;
        let snapshot = manager.snapshot(PaneId::MAIN)?;
        let spawned = PaneSpawnInfo {
            pane_id: PaneId::MAIN,
            pid: snapshot.guest_pid,
        };
        Ok((
            Self {
                manager,
                total_cols: cols,
                total_rows: rows,
            },
            spawned,
        ))
    }

    pub fn split_pane(&mut self) -> Result<PaneSpawnInfo, PaneError> {
        let split_rows = split_geometry(self.total_rows).1;
        let pane_id = self.manager.split_pane(split_rows, self.total_cols)?;
        let snapshot = self.manager.snapshot(pane_id)?;
        Ok(PaneSpawnInfo {
            pane_id,
            pid: snapshot.guest_pid,
        })
    }

    pub fn close_pane(&mut self, pane_id: u32) -> Result<(), PaneError> {
        self.manager.close_pane(PaneId(pane_id))
    }

    pub fn focus_pane(&mut self, pane_id: u32) -> bool {
        self.manager.focus_pane(PaneId(pane_id)).is_ok()
    }

    pub fn resize_with_cells(
        &mut self,
        cols: u16,
        rows: u16,
        cell_width: i32,
        cell_height: i32,
    ) -> Result<Vec<PaneGeometry>, PaneError> {
        if cell_width < 0 || cell_height < 0 {
            return Err(PaneError::Backend(-22));
        }
        let cols = cols.max(1);
        let rows = rows.max(1);
        self.total_cols = cols;
        self.total_rows = rows;
        let ids: Vec<PaneId> = self.manager.pane_ids();
        match ids.as_slice() {
            [] => Ok(Vec::new()),
            [main] => {
                self.manager
                    .resize_pane_with_cells(*main, rows, cols, cell_width, cell_height)?;
                Ok(vec![PaneGeometry {
                    pane_id: main.raw(),
                    cols,
                    rows,
                }])
            }
            [main, split] => {
                let (top, bottom) = split_geometry(rows);
                let old_main = self.manager.snapshot(*main)?;
                self.manager
                    .resize_pane_with_cells(*main, top, cols, cell_width, cell_height)?;
                if let Err(err) = self
                    .manager
                    .resize_pane_with_cells(*split, bottom, cols, cell_width, cell_height)
                {
                    let _ = self.manager.resize_pane_with_cells(
                        *main,
                        old_main.rows,
                        old_main.cols,
                        cell_width,
                        cell_height,
                    );
                    return Err(err);
                }
                Ok(vec![
                    PaneGeometry {
                        pane_id: main.raw(),
                        cols,
                        rows: top,
                    },
                    PaneGeometry {
                        pane_id: split.raw(),
                        cols,
                        rows: bottom,
                    },
                ])
            }
            _ => Ok(Vec::new()),
        }
    }

    pub fn write_input(&mut self, pane_id: u32, bytes: &[u8]) -> Result<usize, PaneError> {
        if bytes.is_empty() {
            return Ok(0);
        }
        // Bounded non-blocking acceptance: 0 means queue backpressure, a
        // smaller-than-requested count means only that prefix was accepted.
        self.manager.try_write_input(PaneId(pane_id), bytes)
    }

    pub fn poll_output(&self, pane_id: u32, max: usize) -> Result<TakeResult, PaneError> {
        self.manager
            .try_take_output(PaneId(pane_id), max)
            .map(convert_take_result)
    }

    pub fn poll_exit(&mut self, pane_id: u32) -> Result<Option<i32>, PaneError> {
        self.manager
            .wait_exit(PaneId(pane_id), Duration::ZERO)
            .map(|exit| exit.map(exit_code))
    }

    pub fn restart_pane(
        &mut self,
        pane_id: u32,
        cmd: &str,
        args: &[String],
    ) -> Result<PaneSpawnInfo, PaneError> {
        self.manager.restart_pane(PaneId(pane_id), cmd, args)
    }

    pub fn active_pane(&self) -> Option<u32> {
        self.manager.focused().map(PaneId::raw)
    }

    pub fn pane_pid(&self, pane_id: u32) -> Option<i32> {
        let snapshot = self.manager.snapshot(PaneId(pane_id)).ok()?;
        if snapshot.alive && snapshot.guest_pid > 0 {
            Some(snapshot.guest_pid)
        } else {
            None
        }
    }

    pub fn shutdown(&mut self) {
        self.manager.shutdown();
    }
}

impl<B: PaneBackend> Drop for VseatHost<B> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn split_geometry(total_rows: u16) -> (u16, u16) {
    let usable = total_rows.max(2);
    let top = (usable / 2).max(1);
    let bottom = (usable - top).max(1);
    (top, bottom)
}

fn exit_code(exit: PaneExit) -> i32 {
    if let Some(code) = exit.code {
        return code;
    }
    if let Some(signal) = exit.signal {
        return -signal;
    }
    -1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering as AtomicOrdering};
    use std::sync::{Arc, Mutex};
    use zd_vseat::panes::{PaneCommand, PaneSpawnSpec};

    #[derive(Clone)]
    struct FakeConfig {
        spawn_fail: Arc<AtomicBool>,
        next_pid: Arc<AtomicI32>,
        log: Arc<Mutex<Vec<String>>>,
    }

    struct FakePane {
        id: u32,
        pid: i32,
        alive: bool,
        exit: Option<PaneExit>,
        rows: u16,
        cols: u16,
        output: Arc<Mutex<Vec<u8>>>,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl PaneBackend for FakePane {
        type Config = FakeConfig;

        fn spawn(
            config: &Self::Config,
            spec: &PaneSpawnSpec,
            command: Option<&PaneCommand>,
        ) -> Result<Self, PaneError> {
            if config.spawn_fail.load(AtomicOrdering::SeqCst) {
                return Err(PaneError::Backend(-1));
            }
            let pid = config.next_pid.fetch_add(1, AtomicOrdering::SeqCst);
            config.log.lock().unwrap().push(format!(
                "spawn:{}:{}",
                spec.pane_id.raw(),
                command.map(|c| c.cmd.as_str()).unwrap_or("config")
            ));
            Ok(Self {
                id: spec.pane_id.raw(),
                pid,
                alive: true,
                exit: None,
                rows: spec.rows,
                cols: spec.cols,
                output: Arc::new(Mutex::new(Vec::new())),
                log: config.log.clone(),
            })
        }

        fn feed(&mut self, bytes: &[u8]) -> Result<(), PaneError> {
            if !self.alive {
                return Err(PaneError::Backend(-2));
            }
            self.output.lock().unwrap().extend_from_slice(bytes);
            self.log
                .lock()
                .unwrap()
                .push(format!("feed:{}:{}", self.id, bytes.len()));
            Ok(())
        }

        fn resize(&mut self, rows: u16, cols: u16) -> Result<(), PaneError> {
            self.rows = rows;
            self.cols = cols;
            self.log
                .lock()
                .unwrap()
                .push(format!("resize:{}:{rows}x{cols}", self.id));
            Ok(())
        }

        fn output_bytes(&self) -> Vec<u8> {
            self.output.lock().unwrap().clone()
        }

        fn take_output(&self, max: usize, _timeout_ms: i32) -> zd_vseat::output::TakeResult {
            let mut out = self.output.lock().unwrap();
            if !out.is_empty() {
                let n = out.len().min(max);
                let data: Vec<u8> = out.drain(..n).collect();
                return zd_vseat::output::TakeResult::Data(data);
            }
            if !self.alive {
                return zd_vseat::output::TakeResult::Eof;
            }
            zd_vseat::output::TakeResult::Timeout
        }

        fn exit_status(&self) -> Option<PaneExit> {
            self.exit
        }

        fn wait_exit(&mut self, _timeout: Duration) -> Option<PaneExit> {
            if !self.alive {
                return self.exit;
            }
            None
        }

        fn is_alive(&self) -> bool {
            self.alive
        }

        fn shutdown(&mut self) {
            if self.alive {
                self.alive = false;
                self.exit = Some(PaneExit {
                    code: None,
                    signal: Some(9),
                });
            }
            self.log
                .lock()
                .unwrap()
                .push(format!("shutdown:{}", self.id));
        }

        fn guest_pid(&self) -> i32 {
            self.pid
        }
    }

    fn fake_config() -> FakeConfig {
        FakeConfig {
            spawn_fail: Arc::new(AtomicBool::new(false)),
            next_pid: Arc::new(AtomicI32::new(100)),
            log: Arc::new(Mutex::new(Vec::new())),
        }
    }

    #[test]
    fn env_parsing_rejects_bad_and_reserved_entries() {
        let ok = parse_extra_env(&["FOO=bar=baz".to_string(), "HOME=/root".to_string()])
            .expect("valid env");
        assert_eq!(
            ok,
            vec![
                ("FOO".to_string(), "bar=baz".to_string()),
                ("HOME".to_string(), "/root".to_string())
            ]
        );
        assert!(parse_extra_env(&["NO_EQUALS".to_string()]).is_err());
        assert!(parse_extra_env(&["=value".to_string()]).is_err());
        assert!(parse_extra_env(&["LD_PRELOAD=/evil.so".to_string()]).is_err());
        assert!(parse_extra_env(&["ZD_VSEAT_FD=7".to_string()]).is_err());
        assert!(parse_extra_env(&["ZD_SV_ROOT=/x".to_string()]).is_err());
    }

    #[test]
    fn transport_validation_fails_closed() {
        assert!(VseatTransport::new("", "/p.so", "/root", "b", None, "/seat").is_err());
        assert!(VseatTransport::new("/l", "/p\0.so", "/root", "b", None, "/seat").is_err());
        assert!(VseatTransport::new("/l", "/p.so", "/root", "b", None, "/seat").is_ok());
    }

    #[test]
    fn engine_gate_default_is_legacy_and_validates_before_enable() {
        let _guard = ENGINE_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(ENGINE_LEGACY, 0);
        assert_eq!(engine_mode(), ENGINE_LEGACY);
        assert!(set_engine_mode(99).is_err());
        assert_eq!(engine_mode(), ENGINE_LEGACY);
        // 未配置传输参数时拒绝切到虚席（非 Unix 平台也恒拒绝）。
        assert!(set_engine_mode(1).is_err());
        assert_eq!(engine_mode(), ENGINE_LEGACY);
        #[cfg(unix)]
        {
            configure_transport(
                VseatTransport::new("/l", "/p.so", "/root", "/a:/b", None, "/seat").unwrap(),
            )
            .unwrap();
            assert!(set_engine_mode(1).is_ok());
            assert_eq!(engine_mode(), ENGINE_VSEAT);
            assert!(set_engine_mode(0).is_ok());
            assert_eq!(engine_mode(), ENGINE_LEGACY);
        }
    }

    #[cfg(all(unix, feature = "legacy-pty"))]
    #[test]
    fn session_config_from_launch_maps_fields_and_rejects_reserved_env() {
        let transport = VseatTransport::new(
            "/l",
            "/p.so",
            "/root",
            "/a:/b",
            Some("/host".into()),
            "/seat",
        )
        .unwrap();
        let spec = zd_session::host::LaunchSpec {
            cmd: "/bin/sh".to_string(),
            cwd: "/tmp".to_string(),
            args: vec!["-c".to_string(), "true".to_string()],
            env: vec!["FOO=bar".to_string(), "HOME=/root".to_string()],
            cell_width: 9,
            cell_height: 18,
        };
        let cfg = session_config_from_launch(&transport, &spec).expect("config");
        assert_eq!(cfg.launcher, "/l");
        assert_eq!(cfg.preload, "/p.so");
        assert_eq!(cfg.root, "/root");
        assert_eq!(cfg.binds, "/a:/b");
        assert_eq!(cfg.host_root, "/host");
        assert_eq!(cfg.seat_file, "/seat");
        assert_eq!(cfg.guest_path, "/bin/sh");
        assert_eq!(cfg.guest_args, vec!["-c", "true"]);
        assert_eq!(
            cfg.extra_env,
            vec![
                ("FOO".to_string(), "bar".to_string()),
                ("HOME".to_string(), "/root".to_string())
            ]
        );

        let mut bad = spec.clone();
        bad.env.push("LD_PRELOAD=/evil.so".to_string());
        assert!(session_config_from_launch(&transport, &bad).is_err());
    }

    #[test]
    fn split_resize_focus_close_restart_semantics() {
        let cfg = fake_config();
        let (mut host, spawned) =
            VseatHost::<FakePane>::new(cfg.clone(), 40, 100, 0, 0).expect("spawn");
        assert_eq!(spawned.pane_id, PaneId::MAIN);
        assert_eq!(spawned.pid, 100);
        assert_eq!(host.active_pane(), Some(1));
        assert_eq!(host.pane_pid(1), Some(100));

        let split = host.split_pane().expect("split");
        assert_eq!(split.pane_id.raw(), 2);
        assert_eq!(split.pid, 101);
        assert_eq!(host.active_pane(), Some(2));

        let geo = host.resize_with_cells(120, 41, 9, 18).expect("resize");
        assert_eq!(
            geo,
            vec![
                PaneGeometry {
                    pane_id: 1,
                    cols: 120,
                    rows: 20
                },
                PaneGeometry {
                    pane_id: 2,
                    cols: 120,
                    rows: 21
                }
            ]
        );
        let snap1 = host.manager.snapshot(PaneId(1)).unwrap();
        let snap2 = host.manager.snapshot(PaneId(2)).unwrap();
        assert_eq!((snap1.rows, snap1.cols), (20, 120));
        assert_eq!((snap2.rows, snap2.cols), (21, 120));

        assert_eq!(host.write_input(2, b"echo hi\n").unwrap(), 8);
        match host.poll_output(2, 1024).unwrap() {
            TakeResult::Data(data) => assert_eq!(data, b"echo hi\n"),
            other => panic!("unexpected take result: {other:?}"),
        }
        assert!(host.write_input(99, b"x").is_err());
        assert!(host.poll_output(99, 8).is_err());

        assert!(host.focus_pane(1));
        assert_eq!(host.active_pane(), Some(1));
        assert!(!host.focus_pane(99));

        let restarted = host
            .restart_pane(2, "/bin/sh", &["-c".to_string(), "true".to_string()])
            .expect("restart");
        assert_eq!(restarted.pane_id.raw(), 2);
        assert_eq!(restarted.pid, 102);
        assert_eq!(host.active_pane(), Some(1));

        host.close_pane(2).expect("close split");
        assert_eq!(host.manager.pane_ids(), vec![PaneId::MAIN]);
        let geo = host.resize_with_cells(80, 24, 0, 0).expect("resize main");
        assert_eq!(geo.len(), 1);
        assert_eq!((geo[0].cols, geo[0].rows), (80, 24));

        host.shutdown();
        host.shutdown();
        assert_eq!(host.manager.pane_ids(), Vec::<PaneId>::new());
    }

    #[test]
    fn close_main_and_restart_failure_are_errors_not_fake_success() {
        let cfg = fake_config();
        let (mut host, _) = VseatHost::<FakePane>::new(cfg.clone(), 24, 80, 0, 0).expect("spawn");
        assert!(host.close_pane(1).is_err());
        assert!(host.restart_pane(99, "/bin/sh", &[]).is_err());

        cfg.spawn_fail.store(true, AtomicOrdering::SeqCst);
        assert_eq!(
            host.restart_pane(1, "/bin/sh", &[]).unwrap_err(),
            PaneError::Backend(-1)
        );
        let snap = host.manager.snapshot(PaneId::MAIN).unwrap();
        assert!(!snap.alive, "旧 backend 已关闭，槽位保留为 exited");
        assert_eq!(host.pane_pid(1), None);

        cfg.spawn_fail.store(false, AtomicOrdering::SeqCst);
        let restarted = host
            .restart_pane(1, "/bin/sh", &["-c".to_string(), "true".to_string()])
            .expect("retry restart reuses pane id");
        assert_eq!(restarted.pane_id.raw(), 1);
        assert_eq!(restarted.pid, 101);
        assert_eq!(host.active_pane(), Some(1));
        host.shutdown();
    }

    #[test]
    fn eof_and_exit_status_mapping() {
        let cfg = fake_config();
        let (mut host, _) = VseatHost::<FakePane>::new(cfg.clone(), 24, 80, 0, 0).expect("spawn");
        host.manager
            .pane_mut(PaneId::MAIN)
            .unwrap()
            .feed(b"tail")
            .expect("feed");
        host.manager.pane_mut(PaneId::MAIN).unwrap().shutdown();
        match host.poll_output(1, 8).unwrap() {
            TakeResult::Data(data) => assert_eq!(data, b"tail"),
            other => panic!("expected drained data, got {other:?}"),
        }
        assert!(matches!(host.poll_output(1, 8).unwrap(), TakeResult::Eof));
        assert_eq!(host.poll_exit(1).unwrap(), Some(-9));
        assert_eq!(host.pane_pid(1), None);
        assert_eq!(
            host.write_input(1, b"x").unwrap_err(),
            PaneError::Backend(-2)
        );
        host.shutdown();
    }

    #[cfg(target_os = "android")]
    #[test]
    fn real_vseat_session_adapter_split_io_resize_close_restart_exit() {
        use std::fs;
        use std::time::Instant;
        use zd_vseat::unix::{Session, SessionConfig};

        let dir = std::path::PathBuf::from("/data/local/tmp")
            .join(format!("zd-vseat-it-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        let seat = dir.join("seat.bin");
        let cfg = SessionConfig {
            launcher: "/system/bin/env".to_string(),
            preload: "/system/lib64/liblog.so".to_string(),
            root: "/data/local/tmp/zd-vseat-root".to_string(),
            binds: "/data/local/tmp:/data/local/tmp".to_string(),
            host_root: String::new(),
            seat_file: seat.to_string_lossy().into_owned(),
            guest_path: "/system/bin/sh".to_string(),
            guest_args: vec![
                "-c".to_string(),
                "while IFS= read -r line; do echo \"M:$line\"; [ \"$line\" = quit ] && exit 3; done"
                    .to_string(),
            ],
            extra_env: vec![("FOO".to_string(), "bar".to_string())],
            cwd: "/".to_string(),
            cell_width: 9,
            cell_height: 18,
        };
        let (mut host, spawned) =
            VseatHost::<Session>::new(cfg, 24, 80, 9, 18).expect("spawn real vseat session");
        let main_pid = spawned.pid;
        assert_eq!(spawned.pane_id, PaneId::MAIN);
        assert!(main_pid > 0);
        assert_eq!(host.pane_pid(1), Some(main_pid));

        let split = host.split_pane().expect("split");
        assert_eq!(split.pane_id.raw(), 2);
        assert!(split.pid > 0 && split.pid != main_pid);
        assert_eq!(host.active_pane(), Some(2));

        let geo = host.resize_with_cells(100, 40, 11, 22).expect("resize");
        assert_eq!(
            geo,
            vec![
                PaneGeometry {
                    pane_id: 1,
                    cols: 100,
                    rows: 20
                },
                PaneGeometry {
                    pane_id: 2,
                    cols: 100,
                    rows: 20
                }
            ]
        );
        let snap1 = host.manager.snapshot(PaneId(1)).expect("main snapshot");
        let snap2 = host.manager.snapshot(PaneId(2)).expect("split snapshot");
        assert_eq!((snap1.rows, snap1.cols), (20, 100));
        assert_eq!((snap2.rows, snap2.cols), (20, 100));

        fn collect_until(
            host: &mut VseatHost<Session>,
            pane: u32,
            needle: &str,
            timeout: std::time::Duration,
        ) -> String {
            let deadline = Instant::now() + timeout;
            let mut all = Vec::new();
            loop {
                match host.poll_output(pane, 4096).expect("poll output") {
                    TakeResult::Data(bytes) => all.extend_from_slice(&bytes),
                    TakeResult::Eof => break,
                    TakeResult::Timeout => {
                        if String::from_utf8_lossy(&all).contains(needle) {
                            break;
                        }
                        if Instant::now() >= deadline {
                            panic!(
                                "timeout waiting for {needle:?}, got {:?}",
                                String::from_utf8_lossy(&all)
                            );
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
                if String::from_utf8_lossy(&all).contains(needle) {
                    break;
                }
            }
            String::from_utf8_lossy(&all).into_owned()
        }

        assert_eq!(
            host.write_input(2, b"split-hello\n").expect("write split"),
            12
        );
        let split_out = collect_until(
            &mut host,
            2,
            "M:split-hello",
            std::time::Duration::from_secs(3),
        );
        assert!(
            split_out.contains("M:split-hello"),
            "split output missing: {split_out:?}"
        );

        assert!(host.focus_pane(1));
        assert_eq!(host.active_pane(), Some(1));
        assert_eq!(
            host.write_input(1, b"main-hello\n").expect("write main"),
            11
        );
        let main_out = collect_until(
            &mut host,
            1,
            "M:main-hello",
            std::time::Duration::from_secs(3),
        );
        assert!(
            main_out.contains("M:main-hello"),
            "main output missing: {main_out:?}"
        );

        let exited = host.poll_exit(1).expect("poll main exit");
        assert_eq!(exited, None, "main shell still running before quit");

        host.close_pane(2).expect("close split");
        assert_eq!(host.manager.pane_ids(), vec![PaneId::MAIN]);
        assert_eq!(host.active_pane(), Some(1));
        // 副 pane 关闭后进程组必须已清理。
        assert!(!std::path::Path::new(&format!("/proc/{}", split.pid)).exists());

        let restarted = host
            .restart_pane(
                1,
                "/system/bin/sh",
                &["-c".to_string(), "exit 5".to_string()],
            )
            .expect("restart main");
        assert_eq!(restarted.pane_id.raw(), 1);
        assert_eq!(restarted.pid, host.pane_pid(1).unwrap());

        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        let code = loop {
            match host.poll_exit(1).expect("poll restarted exit") {
                Some(code) => break code,
                None if Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                None => panic!("restarted child did not exit"),
            }
        };
        assert_eq!(code, 5);
        let restarted_pid = restarted.pid;
        host.shutdown();
        assert!(host.manager.pane_ids().is_empty());
        assert!(!std::path::Path::new(&format!("/proc/{restarted_pid}")).exists());
        assert!(!std::path::Path::new(&format!("/proc/{main_pid}")).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resize_after_close_restores_main_full_height() {
        let cfg = fake_config();
        let (mut host, _) = VseatHost::<FakePane>::new(cfg, 24, 80, 0, 0).expect("spawn");
        let _ = host.split_pane().expect("split");
        host.close_pane(2).expect("close split");
        let geo = host.resize_with_cells(90, 30, 0, 0).expect("resize");
        assert_eq!(geo.len(), 1);
        assert_eq!((geo[0].rows, geo[0].cols), (30, 90));
        host.shutdown();
    }
}
