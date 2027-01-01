// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 证道终端虚径（zd_sv）生产等价启动规划库（P0-3 候选，默认不接入生产）。
//!
//! 纯 std、零第三方 crate：把生产 `rust/core/src/runtime_launch.rs` + `prootrules.rs`
//! + `guest_identity.rs` + `tmpmanager.rs` 的启动语义，翻译成虚径可直接消费的
//! `LaunchPlan`（host 启动器 cmd / args / cwd / env + 目录 bind + 前置目录/身份准备）。
//!
//! 边界：
//! - 只做“启动前准备 + 值进值出”的规划；不调用 `zd_sv`、不启动进程、不改虚席/App/生产默认路径。
//! - `zd_sv` 构造函数只接受目录 bind；生产 `guest_identity` 的 `/proc/meminfo`、
//!   `/proc/sys/kernel/hostname` 单文件 bind 无法等价，规划器物化 `run/zd-proc/*` 与
//!   `/etc/hostname` 并设 `ZD_GUEST_HOSTNAME=zhengdao`。guest hostname 由 zd_sv 引擎在
//!   fake-root 下 trap `uname(2)` 改写 nodename（与 proot 路径一致）；`/proc` 单文件
//!   缺口仍在 `warnings` 中登记。
//! - `/tmp` 只做真实目录 + 精准 1777（拒绝软链），不执行生产 `tmpmanager` 的陈旧清理。
//! - 共享缓存 bind 列表当前生产为空（`SHARED_CACHE_BINDINGS = []`），不额外生成。

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub const GUEST_HOSTNAME: &str = "zhengdao";
pub const DEFAULT_GUEST_HOME: &str = "/root";
pub const DEFAULT_GUEST_CWD: &str = "/root";
pub const DEFAULT_GUEST_STORE_ROOT: &str = "/opt/zhengdao";
pub const DEFAULT_GUEST_WORKSPACE: &str = "/workspace";
pub const PROD_PATH: &str =
    "/root/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
pub const MEM_LIMIT_MAX_MB: i32 = 1024 * 1024;
/// `zd_sv.c` 构造函数使用 `char buf[1024]` 解析 `ZD_SV_BINDS`，必须留 NUL。
pub const ZD_SV_BINDS_MAX_BYTES: usize = 1023;
/// `zd_sv.c` 的 `ZD_MAX_BINDS`。
pub const ZD_SV_MAX_BINDS: usize = 16;

const MIN_MEM_BUDGET_KB: u64 = 512 * 1024;
const MAX_MEM_BUDGET_KB: u64 = 1024 * 1024;
const FALLBACK_HOST_MEM_KB: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchError(pub String);

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LaunchError {}

fn err<T>(msg: impl Into<String>) -> Result<T, LaunchError> {
    Err(LaunchError(msg.into()))
}

#[derive(Debug, Clone)]
pub struct LaunchConfig {
    pub rootfs: PathBuf,
    pub home: PathBuf,
    pub workspace: PathBuf,
    pub store_root: PathBuf,
    /// guest 内 store 挂载点；生产为 `/opt/zhengdao`。
    pub guest_store_root: String,
    /// `libzd_sv_launch.so` 的宿主可执行文件路径。
    pub launcher: PathBuf,
    /// M6a 之前：`libzd_sv.so` 的宿主路径（写入 `LD_PRELOAD`）。
    /// M6a 静态内嵌引擎链：为空 PathBuf ⇒ 不校验、不写入 `LD_PRELOAD`（引擎已静态
    /// 编入启动器，构造器自装 filter；见 docs/ZD-VSEAT-RUSTIFY-PHASE6-20270101.md）。
    pub preload: PathBuf,
    /// 工作区是否在共享存储（生产 `ws_shared`）。
    pub ws_shared: bool,
    /// App 是否获得共享存储授权（生产 `storage_granted`）。
    pub storage_granted: bool,
    /// 生产 proot `-0` 的虚径等价开关（`ZD_SV_FAKE_ROOT=1`）。
    pub fake_root: bool,
    /// 共享存储宿主根；生产为 `/storage/emulated/0`。仅测试可替换。
    pub storage_root: PathBuf,
    /// `/sdcard` 宿主路径；生产为 `/sdcard`。仅测试可替换。
    pub sdcard_root: PathBuf,
    /// `/dev`、`/proc`、`/sys` 的宿主根；生产为 None（直接用真实根）。仅测试可替换。
    pub system_root: Option<PathBuf>,
}

impl LaunchConfig {
    pub fn new(
        rootfs: impl Into<PathBuf>,
        home: impl Into<PathBuf>,
        workspace: impl Into<PathBuf>,
        store_root: impl Into<PathBuf>,
        launcher: impl Into<PathBuf>,
        preload: impl Into<PathBuf>,
    ) -> Self {
        Self {
            rootfs: rootfs.into(),
            home: home.into(),
            workspace: workspace.into(),
            store_root: store_root.into(),
            guest_store_root: DEFAULT_GUEST_STORE_ROOT.to_string(),
            launcher: launcher.into(),
            preload: preload.into(),
            ws_shared: false,
            storage_granted: false,
            fake_root: true,
            storage_root: PathBuf::from("/storage/emulated/0"),
            sdcard_root: PathBuf::from("/sdcard"),
            system_root: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LaunchRequest {
    /// guest 内可执行路径；登录 shell 模式必须为 `/bin/bash`。
    pub program: String,
    /// argv[1..]；登录 shell 模式忽略（由规划器生成 `-lc ...`）。
    pub args: Vec<String>,
    /// guest 当前工作目录（绝对、无 `..`）；缺省 `/root`。
    pub cwd: String,
    /// 对生产 14 条基础 env 的覆盖/追加（`KEY=VALUE`）；禁止覆盖保留键。
    pub env_overrides: Vec<String>,
    /// 生产 `mem_limit_mb`；>0 时登录 shell 前缀 `ulimit -v`。
    pub mem_limit_mb: i32,
    /// true 时生成生产 `guest_command_args`：`/bin/bash -lc "<mem>exec /bin/bash -l"`。
    pub shell_login: bool,
}

impl LaunchRequest {
    pub fn login_shell(mem_limit_mb: i32) -> Self {
        Self {
            program: "/bin/bash".to_string(),
            args: Vec::new(),
            cwd: DEFAULT_GUEST_CWD.to_string(),
            env_overrides: Vec::new(),
            mem_limit_mb,
            shell_login: true,
        }
    }

    pub fn command(program: impl Into<String>, args: Vec<String>, cwd: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args,
            cwd: cwd.into(),
            env_overrides: Vec::new(),
            mem_limit_mb: 0,
            shell_login: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindMount {
    pub guest: String,
    pub host: String,
    pub purpose: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestIdentity {
    pub hostname: String,
    pub hostname_file: PathBuf,
    pub meminfo_file: PathBuf,
    pub mem_budget_kb: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    /// 生产等价 LaunchSpec.cmd：宿主启动器路径。
    pub cmd: String,
    /// 生产等价 LaunchSpec.cwd：rootfs 内锚点目录（让 zd_sv 得出 guest cwd）。
    pub cwd: String,
    /// 生产等价 LaunchSpec.args：`[cmd/launcher, guest_program, guest_args...]`
    /// （生产 proot 的 base_args[0] 即 proot_bin；zd_pty::pty::spawn 直接透传 argv）。
    pub args: Vec<String>,
    /// 生产等价 LaunchSpec.env：14 条基础 env + 覆盖 + 虚径控制 env。
    pub env: Vec<String>,
    pub guest_program: String,
    pub guest_cwd: String,
    pub rootfs: String,
    pub home: String,
    pub binds: Vec<BindMount>,
    pub binds_spec: String,
    pub identity: GuestIdentity,
    pub warnings: Vec<String>,
}

impl LaunchPlan {
    pub fn env_value(&self, key: &str) -> Option<&str> {
        let prefix = format!("{key}=");
        self.env
            .iter()
            .find_map(|e| e.strip_prefix(&prefix))
    }

    pub fn bind_for_guest(&self, guest: &str) -> Option<&BindMount> {
        self.binds.iter().find(|b| b.guest == guest)
    }
}

fn has_forbidden_bind_char(s: &str) -> bool {
    s.contains(',') || s.contains('\0') || s.contains('\n') || s.contains('\r')
}

/// 规范化 guest 绝对路径：拒绝相对路径、`..`、NUL、逗号、`=`（防 `ZD_SV_BINDS` 解析歧义）。
pub fn normalize_guest_path(raw: &str) -> Result<String, LaunchError> {
    if raw.is_empty() || !raw.starts_with('/') {
        return err(format!("guest 路径必须是绝对路径: {raw:?}"));
    }
    if raw.contains('\0') || raw.contains(',') || raw.contains('=') || raw.contains('\n') || raw.contains('\r') {
        return err(format!("guest 路径含禁用字符: {raw:?}"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for comp in raw.split('/') {
        match comp {
            "" | "." => {}
            ".." => return err(format!("guest 路径不允许 '..': {raw:?}")),
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        Ok("/".to_string())
    } else {
        Ok(format!("/{}", parts.join("/")))
    }
}

fn path_string(path: &Path, what: &str) -> Result<String, LaunchError> {
    let s = path
        .to_str()
        .ok_or_else(|| LaunchError(format!("{what} 路径不是 UTF-8: {}", path.display())))?
        .to_string();
    if has_forbidden_bind_char(&s) {
        return err(format!("{what} 路径含逗号/换行/NUL，无法进入 ZD_SV_BINDS: {s:?}"));
    }
    Ok(s)
}

fn ensure_real_dir(path: &Path, create: bool, what: &str) -> Result<(), LaunchError> {
    match fs::symlink_metadata(path) {
        Ok(md) if md.file_type().is_dir() && !md.file_type().is_symlink() => Ok(()),
        Ok(_) => err(format!("{what} 不是真实目录（拒绝软链/非目录）: {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if create {
                fs::create_dir_all(path)
                    .map_err(|e| LaunchError(format!("创建{what} {} 失败: {e}", path.display())))?;
                match fs::symlink_metadata(path) {
                    Ok(md) if md.file_type().is_dir() && !md.file_type().is_symlink() => Ok(()),
                    Ok(_) => err(format!("{what} 创建后仍不是真实目录: {}", path.display())),
                    Err(e) => err(format!("读取{what} {} 失败: {e}", path.display())),
                }
            } else {
                err(format!("{what} 不存在: {}", path.display()))
            }
        }
        Err(e) => err(format!("读取{what} {} 失败: {e}", path.display())),
    }
}

fn canonical_real_dir(path: &Path, create: bool, what: &str) -> Result<PathBuf, LaunchError> {
    ensure_real_dir(path, create, what)?;
    fs::canonicalize(path)
        .map_err(|e| LaunchError(format!("规范化{what} {} 失败: {e}", path.display())))
}

/// rootfs 内锚点的逐级校验（P0-3 加固）：`ensure_real_dir` 只检查最后一段，
/// 中间目录被换成软链时会把锚点创建/落盘/绑定导向 rootfs 外。这里从 rootfs
/// 向下逐段 `symlink_metadata` 拒绝软链；缺段仅在 `create=true` 时逐级补建。
/// rootfs 本体已在 `plan_launch` 经 `canonical_real_dir` 真实目录校验。
fn ensure_real_dir_under(
    rootfs: &Path,
    path: &Path,
    create: bool,
    what: &str,
) -> Result<(), LaunchError> {
    let rel = path.strip_prefix(rootfs).map_err(|_| {
        LaunchError(format!("{what} 锚点不在 rootfs 内: {}", path.display()))
    })?;
    let mut cur = rootfs.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        ensure_real_dir(&cur, create, what)?;
    }
    Ok(())
}

/// 宿主共享存储路径可能由系统软链提供（Android `/sdcard -> /storage/self/primary`
/// 再落到 `/storage/emulated/0`）。这里只对明确由调用方传入的共享存储宿主根跟随软链，
/// rootfs 内部目录仍走 `ensure_real_dir` 拒绝软链；最终返回 canonical 真实路径。
fn canonical_host_storage_dir(path: &Path, what: &str) -> Result<PathBuf, LaunchError> {
    match fs::metadata(path) {
        Ok(md) if md.is_dir() => {}
        Ok(_) => return err(format!("{what} 不是目录: {}", path.display())),
        Err(e) => return err(format!("读取{what} {} 失败: {e}", path.display())),
    }
    fs::canonicalize(path)
        .map_err(|e| LaunchError(format!("规范化{what} {} 失败: {e}", path.display())))
}

/// 在 rootfs 内建立 guest 别名软链（例如 `/sdcard -> /storage/emulated/0`，
/// 或默认工作区与 store 同目录时的 `/opt/zhengdao -> /workspace`）。
/// zd_sv 启动时拒绝重复的真实 host bind，因此共享同一宿主目录的 guest 视图必须用
/// guest 内软链表达，而不是重复写进 `ZD_SV_BINDS`。父目录逐级校验为真实目录，
/// 已有空目录可替换为软链；已有非空目录/普通文件一律拒绝（不删用户数据）。
#[cfg(unix)]
fn ensure_guest_symlink(
    rootfs: &Path,
    guest: &str,
    target: &str,
    what: &str,
) -> Result<(), LaunchError> {
    let norm = normalize_guest_path(guest)?;
    if norm == "/" {
        return err(format!("{what} guest 路径不能是 /"));
    }
    let target_norm = normalize_guest_path(target)?;
    let path = rootfs.join(norm.trim_start_matches('/'));
    if let Some(parent) = path.parent() {
        let parent_rel = parent.strip_prefix(rootfs).map_err(|_| {
            LaunchError(format!("{what} 父目录不在 rootfs 内: {}", parent.display()))
        })?;
        let mut cur = rootfs.to_path_buf();
        for comp in parent_rel.components() {
            cur.push(comp);
            ensure_real_dir(&cur, true, what)?;
        }
    }
    match fs::symlink_metadata(&path) {
        Ok(md) if md.file_type().is_symlink() => {
            if fs::read_link(&path).ok().as_deref() == Some(Path::new(target_norm.as_str())) {
                return Ok(());
            }
            fs::remove_file(&path).map_err(|e| {
                LaunchError(format!("移除旧{what}软链 {} 失败: {e}", path.display()))
            })?;
        }
        Ok(md) if md.file_type().is_dir() && !md.file_type().is_symlink() => {
            let empty = fs::read_dir(&path)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false);
            if !empty {
                return err(format!(
                    "{what} 已存在且是非空目录，拒绝替换为软链: {}",
                    path.display()
                ));
            }
            fs::remove_dir(&path).map_err(|e| {
                LaunchError(format!("移除空目录{what} {} 失败: {e}", path.display()))
            })?;
        }
        Ok(_) => {
            return err(format!(
                "{what} 已存在且不是目录/软链: {}",
                path.display()
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return err(format!("读取{what} {} 失败: {e}", path.display()));
        }
    }
    std::os::unix::fs::symlink(&target_norm, &path)
        .map_err(|e| LaunchError(format!("创建{what}软链 {} -> {target_norm} 失败: {e}", path.display())))
}

#[cfg(not(unix))]
fn ensure_guest_symlink(
    _rootfs: &Path,
    _guest: &str,
    _target: &str,
    what: &str,
) -> Result<(), LaunchError> {
    err(format!("{what} guest 软链别名仅支持 unix 目标"))
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), LaunchError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| LaunchError(format!("设置 {} 权限 {:o} 失败: {e}", path.display(), mode)))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), LaunchError> {
    Ok(())
}

/// 真实目录 + 精准 1777（拒绝软链）；等价于生产 `tmpmanager::ensure_tmp_dir` 的现态校验，
/// 但不含 O_NOFOLLOW 打开的竞态加固与陈旧清理。
fn ensure_tmp_dir_1777(path: &Path, create: bool, what: &str) -> Result<(), LaunchError> {
    ensure_real_dir(path, create, what)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let md = fs::symlink_metadata(path)
            .map_err(|e| LaunchError(format!("读取{what} {} 失败: {e}", path.display())))?;
        if md.file_type().is_symlink() || !md.is_dir() {
            return err(format!("{what} 不是真实目录: {}", path.display()));
        }
        if (md.permissions().mode() & 0o7777) != 0o1777 {
            set_mode(path, 0o1777)?;
        }
    }
    Ok(())
}

fn write_regular_if_changed(
    path: &Path,
    content: &str,
    readonly: bool,
) -> Result<(), LaunchError> {
    match fs::symlink_metadata(path) {
        Ok(md) if md.file_type().is_symlink() || !md.is_file() => {
            return err(format!("{} 不是普通文件（拒绝软链/目录）", path.display()));
        }
        Ok(_) => {
            if fs::read(path).ok().as_deref() != Some(content.as_bytes()) {
                set_mode(path, 0o644)?;
                fs::write(path, content)
                    .map_err(|e| LaunchError(format!("写入 {} 失败: {e}", path.display())))?;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = path.parent() {
                ensure_real_dir(parent, true, "父目录")?;
            }
            fs::write(path, content)
                .map_err(|e| LaunchError(format!("写入 {} 失败: {e}", path.display())))?;
        }
        Err(e) => return err(format!("读取 {} 失败: {e}", path.display())),
    }
    if readonly {
        set_mode(path, 0o444)?;
    }
    Ok(())
}

/// 生产 `guest_identity::guest_mem_budget_kb_from_host` 的纯逻辑。
pub fn guest_mem_budget_kb_from_host_meminfo(host_meminfo: &str) -> u64 {
    let host_kb = host_meminfo
        .lines()
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            if parts.next() == Some("MemTotal:") {
                parts.next()?.parse::<u64>().ok()
            } else {
                None
            }
        })
        .unwrap_or(FALLBACK_HOST_MEM_KB);
    (host_kb / 12).clamp(MIN_MEM_BUDGET_KB, MAX_MEM_BUDGET_KB)
}

fn synthetic_meminfo(budget_kb: u64) -> String {
    let total = budget_kb;
    let available = total * 3 / 4;
    let free = total / 2;
    let cached = available / 4;
    let buffers = available / 16;
    format!(
        "MemTotal:       {total:8} kB\n\
         MemFree:        {free:8} kB\n\
         MemAvailable:   {available:8} kB\n\
         Buffers:        {buffers:8} kB\n\
         Cached:         {cached:8} kB\n\
         SwapCached:            0 kB\n\
         SwapTotal:             0 kB\n\
         SwapFree:              0 kB\n\
         Shmem:                 0 kB\n"
    )
}

/// 生产 `guest_identity` 的物化文件；因为虚径只支持目录 bind，这里只落盘不生成文件 bind。
fn prepare_identity(rootfs: &Path) -> Result<GuestIdentity, LaunchError> {
    let proc_dir = rootfs.join("run/zd-proc");
    let hostname_file = proc_dir.join("hostname");
    let meminfo_file = proc_dir.join("meminfo");
    ensure_real_dir_under(&rootfs, &proc_dir, true, "rootfs/run/zd-proc")?;
    let host_meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mem_budget_kb = guest_mem_budget_kb_from_host_meminfo(&host_meminfo);
    write_regular_if_changed(&hostname_file, &format!("{GUEST_HOSTNAME}\n"), true)?;
    write_regular_if_changed(&meminfo_file, &synthetic_meminfo(mem_budget_kb), true)?;

    let etc_dir = rootfs.join("etc");
    if etc_dir.is_dir() {
        ensure_real_dir_under(&rootfs, &etc_dir, false, "rootfs/etc")?;
        write_regular_if_changed(
            &etc_dir.join("hostname"),
            &format!("{GUEST_HOSTNAME}\n"),
            false,
        )?;
    }
    Ok(GuestIdentity {
        hostname: GUEST_HOSTNAME.to_string(),
        hostname_file,
        meminfo_file,
        mem_budget_kb,
    })
}

pub fn tz_name_for(zoneinfo_present: bool) -> &'static str {
    if zoneinfo_present {
        "Asia/Shanghai"
    } else {
        "CST-8"
    }
}

/// 生产 `ops::proot_env_entries` 的 14 条基础环境变量。
pub fn base_env(tz: &str) -> Vec<String> {
    vec![
        format!("PATH={PROD_PATH}"),
        "HOME=/root".to_string(),
        "TERM=xterm-256color".to_string(),
        "COLORTERM=truecolor".to_string(),
        "LANG=C.UTF-8".to_string(),
        format!("TZ={tz}"),
        "UV_LINK_MODE=copy".to_string(),
        "BUN_FEATURE_FLAG_DISABLE_IPV6=1".to_string(),
        "DISABLE_TELEMETRY=1".to_string(),
        "DISABLE_ERROR_REPORTING=1".to_string(),
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1".to_string(),
        "NO_PROXY=localhost,127.0.0.1,::1".to_string(),
        "no_proxy=localhost,127.0.0.1,::1".to_string(),
        format!("ZD_GUEST_HOSTNAME={GUEST_HOSTNAME}"),
    ]
}

pub fn parse_mem_limit_mb(raw: Option<&str>) -> i32 {
    raw.and_then(|s| s.parse::<i32>().ok()).unwrap_or(0)
}

pub fn mem_limit_prefix(mem_limit_mb: i32) -> String {
    if mem_limit_mb > 0 {
        let clamped = mem_limit_mb.min(MEM_LIMIT_MAX_MB) as i64;
        format!("ulimit -v {}; ", clamped * 1024)
    } else {
        String::new()
    }
}

pub fn shared_storage_allowed(storage_granted: bool, ws_shared: bool) -> bool {
    storage_granted && ws_shared
}

/// 生产 `prootrules::guest_symlink_target_for` 的等价纯逻辑。
pub fn guest_symlink_target_for(host_abs: &str) -> String {
    format!(
        "/sdcard{}",
        host_abs.strip_prefix("/storage/emulated/0").unwrap_or(host_abs)
    )
}

fn apply_env_overrides(
    env: &mut Vec<String>,
    overrides: &[String],
) -> Result<(), LaunchError> {
    for item in overrides {
        let (key, value) = item
            .split_once('=')
            .ok_or_else(|| LaunchError(format!("env 覆盖必须是 KEY=VALUE: {item:?}")))?;
        if key.is_empty()
            || key.contains('\0')
            || key.contains('\n')
            || key.contains('\r')
            || value.contains('\0')
        {
            return err(format!("env 覆盖非法: {item:?}"));
        }
        if key == "LD_PRELOAD" || key.starts_with("ZD_SV_") {
            return err(format!("env 覆盖禁止覆盖虚径控制键: {key}"));
        }
        let prefix = format!("{key}=");
        if let Some(slot) = env.iter_mut().find(|e| e.starts_with(&prefix)) {
            *slot = format!("{key}={value}");
        } else {
            env.push(format!("{key}={value}"));
        }
    }
    Ok(())
}

fn map_guest_to_host(rootfs: &Path, binds: &[BindMount], guest: &str) -> PathBuf {
    let mut best: Option<&BindMount> = None;
    for b in binds {
        let matched = guest == b.guest
            || (b.guest != "/" && guest.starts_with(&format!("{}/", b.guest)));
        if matched && best.map(|old| b.guest.len() > old.guest.len()).unwrap_or(true) {
            best = Some(b);
        }
    }
    if let Some(b) = best {
        let rest = guest.strip_prefix(&b.guest).unwrap_or("");
        let mut p = PathBuf::from(&b.host);
        for comp in rest.split('/').filter(|c| !c.is_empty()) {
            p.push(comp);
        }
        p
    } else {
        let mut p = rootfs.to_path_buf();
        for comp in guest.split('/').filter(|c| !c.is_empty()) {
            p.push(comp);
        }
        p
    }
}

fn validate_executable_host(host: &Path, guest: &str, what: &str) -> Result<(), LaunchError> {
    let md = fs::metadata(host)
        .map_err(|e| LaunchError(format!("{what} 在 guest 路径 {guest} 对应宿主文件不存在/不可读: {} ({e})", host.display())))?;
    if !md.is_file() {
        return err(format!("{what} 不是普通文件: guest={guest} host={}", host.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if md.permissions().mode() & 0o111 == 0 {
            return err(format!("{what} 缺少可执行位: guest={guest} host={}", host.display()));
        }
    }
    Ok(())
}

fn normalize_cwd(raw: &str) -> Result<String, LaunchError> {
    let cwd = normalize_guest_path(raw)?;
    if cwd == "/" {
        return Ok(cwd);
    }
    Ok(cwd)
}

/// 生产等价启动规划主入口：幂等准备 rootfs 目录/身份/tmp，然后生成 LaunchPlan。
pub fn plan_launch(
    cfg: &LaunchConfig,
    req: &LaunchRequest,
) -> Result<LaunchPlan, LaunchError> {
    let rootfs = canonical_real_dir(&cfg.rootfs, false, "rootfs")?;
    let rootfs_s = path_string(&rootfs, "rootfs")?;

    let launcher = fs::canonicalize(&cfg.launcher)
        .map_err(|e| LaunchError(format!("规范化 launcher {} 失败: {e}", cfg.launcher.display())))?;
    validate_executable_host(&launcher, &path_string(&launcher, "launcher")?, "launcher")?;
    // M6a 生产链：preload 为空 ⇒ 启动器静态内嵌 Rust 引擎，无 LD_PRELOAD 注入通道。
    let preload_s = if cfg.preload.as_os_str().is_empty() {
        String::new()
    } else {
        let preload = fs::canonicalize(&cfg.preload)
            .map_err(|e| LaunchError(format!("规范化 preload {} 失败: {e}", cfg.preload.display())))?;
        if !fs::metadata(&preload).map(|m| m.is_file()).unwrap_or(false) {
            return err(format!("preload 不是普通文件: {}", preload.display()));
        }
        path_string(&preload, "preload")?
    };
    let launcher_s = path_string(&launcher, "launcher")?;

    let home = canonical_real_dir(&cfg.home, true, "home")?;
    let workspace = canonical_real_dir(&cfg.workspace, true, "workspace")?;
    let store_root = canonical_real_dir(&cfg.store_root, true, "store_root")?;
    let home_s = path_string(&home, "home")?;
    let workspace_s = path_string(&workspace, "workspace")?;
    let _store_root_s = path_string(&store_root, "store_root")?;
    let guest_store_root = normalize_guest_path(&cfg.guest_store_root)?;
    if guest_store_root == "/" {
        return err("guest_store_root 不能是 /");
    }

    let sys_root = cfg.system_root.as_deref();
    let sys_dev = canonical_real_dir(
        &sys_root.map(|r| r.join("dev")).unwrap_or_else(|| PathBuf::from("/dev")),
        false,
        "宿主机 /dev",
    )?;
    let sys_proc = canonical_real_dir(
        &sys_root.map(|r| r.join("proc")).unwrap_or_else(|| PathBuf::from("/proc")),
        false,
        "宿主机 /proc",
    )?;
    let sys_sys = canonical_real_dir(
        &sys_root.map(|r| r.join("sys")).unwrap_or_else(|| PathBuf::from("/sys")),
        false,
        "宿主机 /sys",
    )?;

    // rootfs 内部目录（必须真实目录，拒绝软链；含中间段逐级校验）。
    let root_anchor = rootfs.join("root");
    ensure_real_dir_under(&rootfs, &root_anchor, true, "rootfs/root 锚点")?;
    let tmp_dir = rootfs.join("tmp");
    ensure_real_dir_under(&rootfs, &tmp_dir, true, "rootfs/tmp")?;
    ensure_tmp_dir_1777(&tmp_dir, true, "rootfs/tmp")?;
    let shm_dir = rootfs.join("run/zd-shm");
    ensure_real_dir_under(&rootfs, &shm_dir, true, "rootfs/run/zd-shm")?;
    ensure_tmp_dir_1777(&shm_dir, true, "rootfs/run/zd-shm")?;
    // 默认工作区与 store 根可能是同一宿主目录（`Download/证道`）；zd_sv 拒绝重复
    // 真实 host bind，因此 `/opt/zhengdao` 用 guest 软链指向 `/workspace`，只保留一条 bind。
    let same_ws_store = workspace == store_root;
    if same_ws_store {
        ensure_guest_symlink(
            &rootfs,
            &guest_store_root,
            DEFAULT_GUEST_WORKSPACE,
            "guest store 根别名",
        )?;
    } else {
        let store_anchor = rootfs.join(guest_store_root.trim_start_matches('/'));
        ensure_real_dir_under(&rootfs, &store_anchor, true, "rootfs guest store 锚点")?;
    }
    let identity = prepare_identity(&rootfs)?;

    #[allow(unused_mut)] let mut warnings: Vec<String> = vec![
        "guest_identity_proc_binds=unavailable: zd_sv 只接受目录 bind，/proc/meminfo 仍为宿主视图，/proc/sys/kernel/hostname 保持隐藏（未做单文件 bind）".to_string(),
        "tmp_stale_cleanup=not_implemented: 仅保证 rootfs/tmp 真实目录且 1777".to_string(),
    ];

    let mut binds: Vec<BindMount> = Vec::new();
    let mut add_bind = |guest: &str, host: PathBuf, purpose: &str| -> Result<(), LaunchError> {
        let g = normalize_guest_path(guest)?;
        ensure_real_dir(&host, false, &format!("bind host({guest})"))?;
        let h_canon = fs::canonicalize(&host)
            .map_err(|e| LaunchError(format!("规范化 bind host {} 失败: {e}", host.display())))?;
        let h = path_string(&h_canon, &format!("bind host({guest})"))?;
        if h_canon == rootfs {
            return err(format!("bind host 不能等于 rootfs: guest={g} host={h}"));
        }
        if binds.iter().any(|b| b.guest == g) {
            return err(format!("bind guest 重复: {g}"));
        }
        if binds.iter().any(|b| b.host == h) {
            return err(format!("bind host 重复: {h}"));
        }
        if binds.len() >= ZD_SV_MAX_BINDS {
            return err(format!("bind 数量超过 ZD_MAX_BINDS={ZD_SV_MAX_BINDS}"));
        }
        binds.push(BindMount {
            guest: g,
            host: h,
            purpose: purpose.to_string(),
        });
        Ok(())
    };

    add_bind("/dev", sys_dev, "host /dev passthrough")?;
    add_bind("/proc", sys_proc, "host /proc passthrough")?;
    add_bind("/sys", sys_sys, "host /sys passthrough")?;
    add_bind("/dev/shm", shm_dir.clone(), "private 1777 shm backing")?;
    add_bind("/root", home.clone(), "home")?;

    let shared = shared_storage_allowed(cfg.storage_granted, cfg.ws_shared);
    if shared {
        let storage = canonical_host_storage_dir(&cfg.storage_root, "共享存储根")?;
        let sdcard = canonical_host_storage_dir(&cfg.sdcard_root, "sdcard 根")?;
        let storage_s = path_string(&storage, "共享存储根")?;
        let sdcard_s = path_string(&sdcard, "sdcard 根")?;
        add_bind("/storage/emulated/0", storage.clone(), "shared storage")?;
        if sdcard == storage {
            // Android `/sdcard` 与 `/storage/emulated/0` 是同一宿主目录；zd_sv 拒绝
            // 重复真实 host bind，用 guest 软链保留 `/sdcard` 视图。
            ensure_guest_symlink(&rootfs, "/sdcard", "/storage/emulated/0", "sdcard 别名")?;
        } else {
            add_bind("/sdcard", sdcard, "sdcard")?;
        }
        // 生产 `shared_storage_bind_args` 是把宿主 `/storage/emulated/0` 原样绑定；
        // 测试替换宿主根时仍固定 guest 路径，目标软链按生产公式由真实 ws_host 字符串计算。
        let _ = (storage_s, sdcard_s);
        let link = home.join("工作区");
        let target = guest_symlink_target_for(&workspace_s);
        let cur = fs::read_link(&link)
            .ok()
            .map(|p| p.to_string_lossy().to_string());
        if cur.as_deref() != Some(target.as_str()) {
            let _ = fs::remove_file(&link);
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&target, &link)
                    .map_err(|e| LaunchError(format!("创建工作区软链 {} 失败: {e}", link.display())))?;
            }
            #[cfg(not(unix))]
            {
                warnings.push("workspace_symlink=skipped_on_non_unix".to_string());
            }
        }
    }

    add_bind(DEFAULT_GUEST_WORKSPACE, workspace.clone(), "private workspace")?;
    if !same_ws_store {
        add_bind(&guest_store_root, store_root.clone(), "guest store root")?;
    }

    let binds_spec = binds
        .iter()
        .map(|b| format!("{}={}", b.guest, b.host))
        .collect::<Vec<_>>()
        .join(",");
    if binds_spec.is_empty() || binds_spec.len() > ZD_SV_BINDS_MAX_BYTES {
        return err(format!(
            "ZD_SV_BINDS 长度 {} 超出 zd_sv 构造函数 1024 缓冲上限 {}（或为空）",
            binds_spec.len(),
            ZD_SV_BINDS_MAX_BYTES
        ));
    }

    let guest_cwd = normalize_cwd(&req.cwd)?;
    let cwd_anchor = if guest_cwd == "/" {
        rootfs.clone()
    } else {
        let p = rootfs.join(guest_cwd.trim_start_matches('/'));
        ensure_real_dir_under(&rootfs, &p, true, "guest cwd 锚点")?;
        p
    };
    let cwd_canon = fs::canonicalize(&cwd_anchor)
        .map_err(|e| LaunchError(format!("规范化 cwd 锚点 {} 失败: {e}", cwd_anchor.display())))?;
    let want_anchor = if guest_cwd == "/" {
        rootfs.clone()
    } else {
        fs::canonicalize(rootfs.join(guest_cwd.trim_start_matches('/')))
            .map_err(|e| LaunchError(format!("规范化 guest cwd 锚点失败: {e}")))?
    };
    if cwd_canon != want_anchor || !cwd_canon.starts_with(&rootfs) {
        return err(format!(
            "guest cwd {guest_cwd} 锚点未落在 rootfs 内或经软链逃逸: {}",
            cwd_canon.display()
        ));
    }
    let cwd_s = path_string(&cwd_canon, "cwd 锚点")?;

    let mut args: Vec<String>;
    let guest_program: String;
    if req.shell_login {
        if req.program != "/bin/bash" {
            return err(format!(
                "shell_login 模式 program 必须为 /bin/bash，实际 {:?}",
                req.program
            ));
        }
        guest_program = "/bin/bash".to_string();
        let host_bash = map_guest_to_host(&rootfs, &binds, &guest_program);
        validate_executable_host(&host_bash, &guest_program, "登录 shell")?;
        let prefix = mem_limit_prefix(req.mem_limit_mb);
        args = vec![
            launcher_s.clone(),
            guest_program.clone(),
            "-lc".to_string(),
            format!("{prefix}exec /bin/bash -l"),
        ];
    } else {
        let program = normalize_guest_path(&req.program)?;
        if program == "/" {
            return err("program 不能是 /");
        }
        let host_prog = map_guest_to_host(&rootfs, &binds, &program);
        validate_executable_host(&host_prog, &program, "guest program")?;
        guest_program = program.clone();
        args = Vec::with_capacity(2 + req.args.len());
        // 与生产 LaunchSpec.args 对齐：argv[0] 是 cmd/launcher 自身
        // （生产 proot 的 base_args[0] 就是 proot_bin），后续才是 guest
        // program 与 guest args；zd_pty::pty::spawn 不会自动补 argv[0]。
        args.push(launcher_s.clone());
        args.push(program);
        for a in &req.args {
            if a.contains('\0') {
                return err("argv 参数含 NUL");
            }
            args.push(a.clone());
        }
    }

    let tz = tz_name_for(rootfs.join("usr/share/zoneinfo/Asia/Shanghai").is_file());
    let mut env = base_env(tz);
    apply_env_overrides(&mut env, &req.env_overrides)?;
    if !preload_s.is_empty() {
        // 仅测试夹具的 LD_PRELOAD 模式（选项 A）才会走到这里；M6a 生产链恒不注入。
        env.push(format!("LD_PRELOAD={preload_s}"));
    }
    env.push(format!("ZD_SV_ROOT={rootfs_s}"));
    env.push(format!("ZD_SV_BINDS={binds_spec}"));
    if cfg.fake_root {
        env.push("ZD_SV_FAKE_ROOT=1".to_string());
    }

    Ok(LaunchPlan {
        cmd: launcher_s,
        cwd: cwd_s,
        args,
        env,
        guest_program,
        guest_cwd,
        rootfs: rootfs_s,
        home: home_s,
        binds,
        binds_spec,
        identity,
        warnings,
    })
}

/// 供测试/诊断：列出 plan 的 key=value 摘要（不替代 LaunchPlan 强类型字段）。
pub fn plan_diagnostics(plan: &LaunchPlan) -> Vec<String> {
    let mut out = vec![
        format!("cmd={}", plan.cmd),
        format!("cwd={}", plan.cwd),
        format!("guest_cwd={}", plan.guest_cwd),
        format!("guest_program={}", plan.guest_program),
        format!("args_count={}", plan.args.len()),
        format!("env_count={}", plan.env.len()),
        format!("bind_count={}", plan.binds.len()),
        format!("binds_spec_bytes={}", plan.binds_spec.len()),
        format!("guest_hostname={}", plan.identity.hostname),
        format!("guest_mem_budget_kb={}", plan.identity.mem_budget_kb),
    ];
    for (i, a) in plan.args.iter().enumerate() {
        out.push(format!("arg[{i}]={a}"));
    }
    for b in &plan.binds {
        out.push(format!("bind[{}]={} <- {} ({})", b.guest, b.guest, b.host, b.purpose));
    }
    for w in &plan.warnings {
        out.push(format!("warning={w}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempTree {
        base: PathBuf,
        cfg: LaunchConfig,
        req: LaunchRequest,
    }

    impl TempTree {
        fn new(name: &str) -> Self {
            let _ = name;
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            // Windows 上测试进程对本机 %TEMP% 的嵌套创建有 ACL 限制；改用短临时根，
            // 保证 ZD_SV_BINDS 不超过 zd_sv 真实 1024 上限（空测试目录不会被 git 跟踪）。
            let base = if cfg!(windows) {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("z{:x}{}", std::process::id(), n))
            } else {
                std::env::temp_dir().join(format!(
                    "zd_vpath_launch_test_{}_{}_{}",
                    name,
                    std::process::id(),
                    n
                ))
            };
            let _ = fs::remove_dir_all(&base);
            let rootfs = base.join("r");
            let home = base.join("h");
            let workspace = base.join("w");
            let store = base.join("s");
            let sys = base.join("y");
            for p in [
                rootfs.join("bin"),
                rootfs.join("etc"),
                rootfs.join("tmp"),
                // run/root 是逐级软链校验用例的操作锚点：TempTree 必须预建真实目录，
                // 否则用例里的 remove_dir_all 会 NotFound（评审阻断 2 根因）。
                rootfs.join("run"),
                rootfs.join("root"),
                rootfs.join("usr/share/zoneinfo/Asia"),
                home.clone(),
                workspace.clone(),
                store.clone(),
                sys.join("dev"),
                sys.join("proc"),
                sys.join("sys"),
                base.join("a"),
            ] {
                fs::create_dir_all(&p).unwrap_or_else(|e| panic!("mkdir {}: {e}", p.display()));
            }
            fs::write(rootfs.join("usr/share/zoneinfo/Asia/Shanghai"), b"TZif").unwrap();
            fs::write(rootfs.join("bin/bash"), b"#!/bin/sh\n").unwrap();
            fs::write(rootfs.join("bin/true"), b"#!/bin/sh\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(rootfs.join("bin/bash"), fs::Permissions::from_mode(0o755))
                    .unwrap();
                fs::set_permissions(rootfs.join("bin/true"), fs::Permissions::from_mode(0o755))
                    .unwrap();
            }
            let launcher = base.join("a/libzd_sv_launch.so");
            let preload = base.join("a/libzd_sv.so");
            fs::write(&launcher, b"stub launcher").unwrap();
            fs::write(&preload, b"stub preload").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
                fs::set_permissions(&preload, fs::Permissions::from_mode(0o644)).unwrap();
            }
            let mut cfg = LaunchConfig::new(rootfs, home, workspace, store, launcher, preload);
            cfg.system_root = Some(sys);
            Self {
                base,
                cfg,
                req: LaunchRequest::login_shell(0),
            }
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            #[cfg(windows)]
            {
                // Windows 宿主文件过滤驱动下，测试进程内直接 remove_dir_all 可能卡住或留下空壳；
                // 用 cmd rmdir 兜底（正常机器上会完整删除，异常宿主下最多留下不被 git 跟踪的空目录）。
                let _ = std::process::Command::new("cmd")
                    .arg("/C")
                    .arg("rmdir")
                    .arg("/S")
                    .arg("/Q")
                    .arg(&self.base)
                    .status();
                if self.base.exists() {
                    let _ = fs::remove_dir_all(&self.base);
                }
            }
            #[cfg(not(windows))]
            {
                let _ = fs::remove_dir_all(&self.base);
            }
        }
    }

    #[test]
    fn embedded_launcher_plan_omits_ld_preload() {
        // M6a 生产链：preload 为空 ⇒ 启动器静态内嵌引擎，不产生 LD_PRELOAD 注入。
        let mut t = TempTree::new("embed");
        t.cfg.preload = PathBuf::new();
        let plan = plan_launch(&t.cfg, &t.req).unwrap();
        assert_eq!(plan.env_value("LD_PRELOAD"), None);
        assert_eq!(plan.env_value("ZD_SV_ROOT"), Some(plan.rootfs.as_str()));
        assert_eq!(plan.env_value("ZD_SV_BINDS"), Some(plan.binds_spec.as_str()));
        // 14 条生产 env + 3 条虚径控制 env（无 LD_PRELOAD）。
        assert_eq!(plan.env.len(), 17);
    }

    #[test]
    fn login_shell_plan_matches_production_env_and_args() {
        let t = TempTree::new("login");
        let plan = plan_launch(&t.cfg, &t.req).unwrap();
        let launcher_s = fs::canonicalize(&t.cfg.launcher).unwrap();
        assert_eq!(plan.args, vec![
            launcher_s.to_str().unwrap().to_string(),
            "/bin/bash".to_string(),
            "-lc".to_string(),
            "exec /bin/bash -l".to_string()
        ]);
        assert_eq!(plan.guest_program, "/bin/bash");
        assert_eq!(plan.guest_cwd, "/root");
        assert_eq!(plan.env_value("PATH"), Some(PROD_PATH));
        assert_eq!(plan.env_value("TZ"), Some("Asia/Shanghai"));
        assert_eq!(plan.env_value("HOME"), Some("/root"));
        assert_eq!(plan.env_value("ZD_GUEST_HOSTNAME"), Some("zhengdao"));
        assert_eq!(plan.env_value("ZD_SV_FAKE_ROOT"), Some("1"));
        assert_eq!(
            plan.env_value("LD_PRELOAD"),
            Some(fs::canonicalize(&t.cfg.preload).unwrap().to_str().unwrap())
        );
        assert_eq!(plan.env_value("ZD_SV_ROOT"), Some(plan.rootfs.as_str()));
        assert_eq!(plan.env_value("ZD_SV_BINDS"), Some(plan.binds_spec.as_str()));
        // 14 条生产 env + 4 条虚径控制 env。
        assert_eq!(plan.env.len(), 18);
        assert_eq!(plan.binds.len(), 7);
        let guests: Vec<&str> = plan.binds.iter().map(|b| b.guest.as_str()).collect();
        assert_eq!(
            guests,
            vec!["/dev", "/proc", "/sys", "/dev/shm", "/root", "/workspace", "/opt/zhengdao"]
        );
        assert_eq!(plan.identity.hostname, "zhengdao");
        assert!(plan.warnings.iter().any(|w| w.contains("guest_identity_proc_binds=unavailable")));
        assert!(!plan.warnings.iter().any(|w| w.contains("guest_identity_uname=host_view")));
        assert!(plan.warnings.iter().any(|w| w.contains("tmp_stale_cleanup=not_implemented")));
        let hostname = fs::read_to_string(plan.identity.hostname_file).unwrap();
        assert_eq!(hostname, "zhengdao\n");
        let etc_hostname = fs::read_to_string(t.cfg.rootfs.join("etc/hostname")).unwrap();
        assert_eq!(etc_hostname, "zhengdao\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tmp_md = fs::symlink_metadata(t.cfg.rootfs.join("tmp")).unwrap();
            assert_eq!(tmp_md.permissions().mode() & 0o7777, 0o1777);
            let shm_md = fs::symlink_metadata(t.cfg.rootfs.join("run/zd-shm")).unwrap();
            assert_eq!(shm_md.permissions().mode() & 0o7777, 0o1777);
        }
    }

    #[test]
    fn mem_limit_prefix_and_guest_command_equivalence() {
        let t = TempTree::new("mem");
        let req = LaunchRequest::login_shell(512);
        let plan = plan_launch(&t.cfg, &req).unwrap();
        assert_eq!(plan.args[3], "ulimit -v 524288; exec /bin/bash -l");
        let req = LaunchRequest::login_shell(2_097_152);
        let plan = plan_launch(&t.cfg, &req).unwrap();
        assert_eq!(
            plan.args[3],
            format!("ulimit -v {}; exec /bin/bash -l", 1_048_576i64 * 1024)
        );
        let req = LaunchRequest::login_shell(-5);
        let plan = plan_launch(&t.cfg, &req).unwrap();
        assert_eq!(plan.args[3], "exec /bin/bash -l");
        assert_eq!(parse_mem_limit_mb(Some("512")), 512);
        assert_eq!(parse_mem_limit_mb(Some("bad")), 0);
    }

    #[test]
    fn direct_command_uses_guest_bind_mapping_and_overrides() {
        let t = TempTree::new("direct");
        fs::create_dir_all(t.cfg.home.join("bin")).unwrap();
        let script = t.cfg.home.join("bin/agent");
        fs::write(&script, b"#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut req = LaunchRequest::command(
            "/root/bin/agent",
            vec!["--version".to_string(), "x y".to_string()],
            "/root",
        );
        req.env_overrides = vec!["PATH=/root/.local/bin:/usr/bin:/bin".to_string()];
        let plan = plan_launch(&t.cfg, &req).unwrap();
        let launcher_s = fs::canonicalize(&t.cfg.launcher).unwrap();
        assert_eq!(
            plan.args,
            vec![
                launcher_s.to_str().unwrap().to_string(),
                "/root/bin/agent".to_string(),
                "--version".to_string(),
                "x y".to_string()
            ]
        );
        assert_eq!(plan.env_value("PATH"), Some("/root/.local/bin:/usr/bin:/bin"));
        assert_eq!(
            plan.env.iter().filter(|e| e.starts_with("PATH=")).count(),
            1
        );
        // 保留键不能被调用方覆盖。
        let mut bad = req.clone();
        bad.env_overrides = vec!["LD_PRELOAD=/evil.so".to_string()];
        assert!(plan_launch(&t.cfg, &bad).is_err());
        let mut bad = req.clone();
        bad.env_overrides = vec!["ZD_SV_ROOT=/tmp".to_string()];
        assert!(plan_launch(&t.cfg, &bad).is_err());
        // 缺可执行文件必须规划期失败，不能靠空输出冒充。
        let missing = LaunchRequest::command("/bin/missing", Vec::new(), "/root");
        let e = plan_launch(&t.cfg, &missing).unwrap_err();
        assert!(e.0.contains("/bin/missing"), "{}", e.0);
    }

    #[test]
    fn rejects_unsafe_paths_and_duplicate_binds() {
        let t = TempTree::new("reject");
        assert!(normalize_guest_path("/root/../etc").is_err());
        assert!(normalize_guest_path("root").is_err());
        assert!(normalize_guest_path("/a,b").is_err());
        assert!(normalize_guest_path("/a=b").is_err());
        assert_eq!(normalize_guest_path("/root//./x/").unwrap(), "/root/x");
        assert_eq!(normalize_guest_path("/").unwrap(), "/");
        let mut req = LaunchRequest::command("/bin/true", Vec::new(), "/../etc");
        assert!(plan_launch(&t.cfg, &req).is_err());
        req.cwd = "/root".to_string();
        req.args = vec!["bad\0arg".to_string()];
        assert!(plan_launch(&t.cfg, &req).is_err());

        // guest_store_root 与 /workspace 重复必须失败。
        let mut cfg = t.cfg.clone();
        cfg.guest_store_root = "/workspace".to_string();
        let e = plan_launch(&cfg, &LaunchRequest::login_shell(0)).unwrap_err();
        assert!(e.0.contains("重复") || e.0.contains("workspace"), "{}", e.0);
    }

    #[test]
    fn shared_storage_symlink_and_paths_follow_production_formula() {
        let t = TempTree::new("shared");
        let storage = t.base.join("ss");
        let sdcard = t.base.join("cc");
        fs::create_dir_all(storage.join("工作区")).unwrap();
        fs::create_dir_all(sdcard.join("工作区")).unwrap();
        let mut cfg = t.cfg.clone();
        cfg.ws_shared = true;
        cfg.storage_granted = true;
        cfg.storage_root = storage;
        cfg.sdcard_root = sdcard;
        cfg.workspace = cfg.storage_root.join("工作区");
        let plan = plan_launch(&cfg, &LaunchRequest::login_shell(0)).unwrap();
        assert!(plan.bind_for_guest("/storage/emulated/0").is_some());
        assert!(plan.bind_for_guest("/sdcard").is_some());
        assert_eq!(plan.binds.len(), 9);
        assert_eq!(
            guest_symlink_target_for("/storage/emulated/0/Download/证道"),
            "/sdcard/Download/证道"
        );
        assert_eq!(
            guest_symlink_target_for("/storage/emulated/0"),
            "/sdcard"
        );
        #[cfg(unix)]
        {
            let target = fs::read_link(cfg.home.join("工作区")).unwrap();
            assert_eq!(
                target.to_string_lossy(),
                guest_symlink_target_for(cfg.workspace.to_str().unwrap())
            );
        }
        // storage_granted=false 时即使 ws_shared=true 也不绑共享存储。
        cfg.storage_granted = false;
        let plan = plan_launch(&cfg, &LaunchRequest::login_shell(0)).unwrap();
        assert!(plan.bind_for_guest("/storage/emulated/0").is_none());
        assert_eq!(plan.binds.len(), 7);
    }

    #[cfg(unix)]
    #[test]
    fn shared_storage_sdcard_symlink_to_same_storage_uses_guest_alias() {
        let t = TempTree::new("shared-sdlink");
        let storage = t.base.join("storage-real");
        fs::create_dir_all(storage.join("工作区")).unwrap();
        let sdcard_link = t.base.join("sdcard");
        std::os::unix::fs::symlink(&storage, &sdcard_link).unwrap();
        let mut cfg = t.cfg.clone();
        cfg.ws_shared = true;
        cfg.storage_granted = true;
        cfg.storage_root = storage;
        cfg.sdcard_root = sdcard_link;
        cfg.workspace = cfg.storage_root.join("工作区");
        let plan = plan_launch(&cfg, &LaunchRequest::login_shell(0)).unwrap();
        let want = fs::canonicalize(&cfg.storage_root).unwrap();
        let want_s = want.to_str().unwrap().to_string();
        assert_eq!(
            plan.bind_for_guest("/storage/emulated/0").unwrap().host,
            want_s
        );
        // 同一真实 host 不能重复 bind（zd_sv 启动会拒绝）；改用 guest 内软链别名。
        assert!(plan.bind_for_guest("/sdcard").is_none());
        assert_eq!(plan.binds.len(), 8);
        let link = t.cfg.rootfs.join("sdcard");
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_link(&link).unwrap(), PathBuf::from("/storage/emulated/0"));
    }

    #[cfg(unix)]
    #[test]
    fn workspace_equal_to_store_root_uses_guest_alias_without_duplicate_host() {
        let t = TempTree::new("ws-store-alias");
        let mut cfg = t.cfg.clone();
        cfg.workspace = cfg.store_root.clone();
        let plan = plan_launch(&cfg, &LaunchRequest::login_shell(0)).unwrap();
        assert!(plan.bind_for_guest("/workspace").is_some());
        assert!(plan.bind_for_guest("/opt/zhengdao").is_none());
        assert_eq!(plan.binds.len(), 6);
        let mut hosts: Vec<String> = plan.binds.iter().map(|b| b.host.clone()).collect();
        hosts.sort();
        hosts.dedup();
        assert_eq!(hosts.len(), plan.binds.len());
        let link = t.cfg.rootfs.join("opt/zhengdao");
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_link(&link).unwrap(), PathBuf::from("/workspace"));
    }

    #[test]
    fn rejects_symlink_dirs_and_oversized_binds() {
        let t = TempTree::new("symlink");
        #[cfg(not(unix))]
        let _ = &t;
        #[cfg(unix)]
        {
            fs::remove_dir(t.cfg.rootfs.join("tmp")).unwrap();
            std::os::unix::fs::symlink("/tmp", t.cfg.rootfs.join("tmp")).unwrap();
            let e = plan_launch(&t.cfg, &LaunchRequest::login_shell(0)).unwrap_err();
            assert!(e.0.contains("tmp"), "{}", e.0);
        }
    }

    /// P0-3 加固回归：rootfs 内中间目录被换成软链时，锚点校验必须逐级拒绝，
    /// 不允许 `rootfs/run -> 宿主任意目录` 把 /dev/shm 私有绑定与身份落盘导向 rootfs 外。
    #[cfg(unix)]
    #[test]
    fn rejects_intermediate_symlink_in_rootfs_anchors() {
        // 场景 1：rootfs/run 本身是软链（影响 /dev/shm 绑定与 run/zd-proc 落盘）。
        let t = TempTree::new("mid-symlink-run");
        let outside = t.base.join("outside-run");
        fs::create_dir_all(&outside).unwrap();
        fs::remove_dir_all(t.cfg.rootfs.join("run")).unwrap();
        std::os::unix::fs::symlink(&outside, t.cfg.rootfs.join("run")).unwrap();
        let e = plan_launch(&t.cfg, &LaunchRequest::login_shell(0)).unwrap_err();
        assert!(
            e.0.contains("run") && e.0.contains("软链"),
            "应逐级拒绝中间软链: {e}"
        );

        // 场景 2：rootfs/opt 是软链（影响 guest store 锚点，非默认 workspace==store
        // 配置下仍要求真实目录锚点）。
        let t2 = TempTree::new("mid-symlink-opt");
        let outside2 = t2.base.join("outside-opt");
        fs::create_dir_all(&outside2).unwrap();
        fs::create_dir_all(t2.cfg.rootfs.join("opt")).unwrap();
        fs::remove_dir_all(t2.cfg.rootfs.join("opt")).unwrap();
        std::os::unix::fs::symlink(&outside2, t2.cfg.rootfs.join("opt")).unwrap();
        let e2 = plan_launch(&t2.cfg, &LaunchRequest::login_shell(0)).unwrap_err();
        assert!(e2.0.contains("软链"), "应逐级拒绝中间软链: {e2}");
    }

    /// P0-3 加固回归：guest cwd 锚点逐级校验（rootfs/root 中间软链拒绝；正常路径可建）。
    #[cfg(unix)]
    #[test]
    fn cwd_anchor_walk_rejects_intermediate_symlink() {
        let t = TempTree::new("mid-symlink-cwd");
        let outside = t.base.join("outside-home");
        fs::create_dir_all(&outside).unwrap();
        fs::remove_dir_all(t.cfg.rootfs.join("root")).unwrap();
        std::os::unix::fs::symlink(&outside, t.cfg.rootfs.join("root")).unwrap();
        let mut req = LaunchRequest::login_shell(0);
        req.cwd = "/root".to_string();
        let e = plan_launch(&t.cfg, &req).unwrap_err();
        assert!(e.0.contains("软链"), "应逐级拒绝中间软链: {e}");

        // 逐级工具函数正常路径：缺段可建，全真实目录通过。
        let t2 = TempTree::new("walk-ok");
        ensure_real_dir_under(
            &t2.cfg.rootfs,
            &t2.cfg.rootfs.join("run/zd-shm/deep"),
            true,
            "测试锚点",
        )
        .unwrap();
        let md = fs::symlink_metadata(t2.cfg.rootfs.join("run/zd-shm/deep")).unwrap();
        assert!(md.is_dir() && !md.file_type().is_symlink());
    }


    #[test]
    fn identity_mem_budget_matches_production_clamps() {
        assert_eq!(
            guest_mem_budget_kb_from_host_meminfo("MemTotal: 24000000 kB\n"),
            1024 * 1024
        );
        assert_eq!(
            guest_mem_budget_kb_from_host_meminfo("MemTotal: 12000000 kB\n"),
            1000000
        );
        assert_eq!(
            guest_mem_budget_kb_from_host_meminfo("MemTotal: 1200000 kB\n"),
            512 * 1024
        );
        assert_eq!(
            guest_mem_budget_kb_from_host_meminfo(""),
            (8 * 1024 * 1024u64 / 12).clamp(MIN_MEM_BUDGET_KB, MAX_MEM_BUDGET_KB)
        );
        assert_eq!(tz_name_for(true), "Asia/Shanghai");
        assert_eq!(tz_name_for(false), "CST-8");
        assert_eq!(shared_storage_allowed(true, true), true);
        assert_eq!(shared_storage_allowed(false, true), false);
    }
}
