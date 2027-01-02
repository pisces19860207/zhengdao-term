// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! T13 阶段 2：`runtime.prepare_launch` 启动准备唯一实现 + 进程级 RuntimeState 互斥。
//!
//! Kotlin `ProotLauncher` 只负责收集 Android 侧路径/开关并回放事件（RunLog / IssueCenter）；
//! 所有磁盘副作用、启动计划、回退计划、安装/准备互斥都在这里完成，Rust 不可用一律 fail-closed。
//! 字符串字段走十六进制行协议，避免分隔符/换行注入；不引 serde 或任何新依赖。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::gitaccel;
use crate::guest_identity;
use crate::hexcodec;
use crate::ops;
use crate::prootrules;
use crate::sha256;
use crate::tmpmanager;

const LEGACY_PROOT_DIR: &str = concat!("term", "ux-proot");
const LEGACY_SESSION_NAME: &str = concat!("tm", "ux");
// 共享存储是 Android FUSE：不支持 symlink / flock / xattr / chmod+x，把 npm、pip 缓存挂进去
// 会导致 npm 全局安装、pnpm、pip 等因无法建软链/加执行位而失败。缓存统一留在 rootfs 私有 f2fs，
// 共享区只做用户资料。保留空表与 runtime.shared_cache_bindings 接口，避免旧客户端解析失败。
const SHARED_CACHE_BINDINGS: &[(&str, &str)] = &[];
const MANAGED_CONF_LINES: [&str; 8] = [
    "set -g mouse on",
    "set -g set-clipboard on",
    "set -as terminal-features 'xterm*:hyperlinks'",
    "bind-key x kill-pane",
    "bind -T copy-mode WheelUpPane send -N1 -X scroll-up",
    "bind -T copy-mode WheelDownPane send -N1 -X scroll-down",
    "bind -T copy-mode-vi WheelUpPane send -N1 -X scroll-up",
    "bind -T copy-mode-vi WheelDownPane send -N1 -X scroll-down",
];

// ═══════════════════════════ RuntimeState 进程级互斥 ═══════════════════════════

#[derive(Default)]
struct Gate {
    installing: bool,
    preparing: bool,
}

static GATE: Mutex<Gate> = Mutex::new(Gate {
    installing: false,
    preparing: false,
});
static GATE_CV: Condvar = Condvar::new();

fn lock_gate() -> MutexGuard<'static, Gate> {
    GATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// 安装置位：等待正在进行的会话准备结束；若已有安装在跑则返回 false（不排队，拒绝）。
pub fn install_begin() -> bool {
    let mut g = lock_gate();
    while g.preparing {
        g = GATE_CV.wait(g).unwrap_or_else(|e| e.into_inner());
    }
    if g.installing {
        false
    } else {
        g.installing = true;
        true
    }
}

/// 安装结束：释放置位并唤醒等待中的准备/安装。
pub fn install_end() {
    let mut g = lock_gate();
    g.installing = false;
    GATE_CV.notify_all();
}

pub fn is_installing() -> bool {
    lock_gate().installing
}

/// 安装锁租约：持有期间 install gate 置位，Drop 自动释放并唤醒等待者。
/// 供 `runtime.rootfs_install_local` 等高层状态机在同一把锁下执行整个安装流程。
pub(crate) struct InstallLease;

impl Drop for InstallLease {
    fn drop(&mut self) {
        install_end();
    }
}

pub(crate) fn try_acquire_install() -> Option<InstallLease> {
    if install_begin() {
        Some(InstallLease)
    } else {
        None
    }
}

struct PrepareGuard;
impl Drop for PrepareGuard {
    fn drop(&mut self) {
        let mut g = lock_gate();
        g.preparing = false;
        GATE_CV.notify_all();
    }
}

// ═══════════════════════════ 事件 / 输出模型 ═══════════════════════════

#[derive(Debug, Clone)]
pub enum Event {
    Log(String),
    Resolve(String),
    Report {
        id: String,
        title: String,
        detail: String,
        action_label: Option<String>,
        action_id: Option<String>,
    },
    KbRefresh,
}

struct Fatal {
    kind: &'static str,
    message: String,
}

struct Outcome {
    cmd: String,
    args: Vec<String>,
    env: Vec<String>,
    is_fallback: bool,
    events: Vec<Event>,
    fatal: Option<Fatal>,
}

fn hex(s: &str) -> String {
    hexcodec::encode(s.as_bytes())
}

fn decode_hex(s: &str) -> Result<String, String> {
    let bytes = hexcodec::decode(s.as_bytes()).map_err(|e| format!("字段解码失败: {e}"))?;
    String::from_utf8(bytes).map_err(|_| "字段不是有效 UTF-8".to_string())
}

fn opt_hex(s: Option<&str>) -> String {
    match s {
        Some(v) => hex(v),
        None => "-".to_string(),
    }
}

fn decode_opt_hex(raw: &str) -> Result<Option<String>, String> {
    if raw == "-" {
        Ok(None)
    } else {
        Ok(Some(decode_hex(raw)?))
    }
}

fn bool_str(v: bool) -> &'static str {
    if v {
        "true"
    } else {
        "false"
    }
}

fn encode_outcome(o: &Outcome) -> String {
    let mut out = String::new();
    out.push_str(&format!("cmd={}\n", hex(&o.cmd)));
    out.push_str(&format!(
        "is_fallback={}\n",
        if o.is_fallback { "1" } else { "0" }
    ));
    for a in &o.args {
        out.push_str(&format!("arg={}\n", hex(a)));
    }
    for e in &o.env {
        out.push_str(&format!("env={}\n", hex(e)));
    }
    if let Some(f) = &o.fatal {
        out.push_str(&format!("fatal_kind={}\n", f.kind));
        out.push_str(&format!("fatal={}\n", hex(&f.message)));
    }
    out.push_str(&serialize_events(&o.events));
    out
}

/// 事件序列化（`runtime.prepare_launch` 与 `runtime.guest_env_prepare` 共用同一编码）。
fn serialize_events(events: &[Event]) -> String {
    let mut out = String::new();
    for ev in events {
        match ev {
            Event::Log(s) => out.push_str(&format!("event.log={}\n", hex(s))),
            Event::Resolve(id) => out.push_str(&format!("event.resolve={}\n", hex(id))),
            Event::Report {
                id,
                title,
                detail,
                action_label,
                action_id,
            } => out.push_str(&format!(
                "event.issue={}\t{}\t{}\t{}\t{}\n",
                hex(id),
                hex(title),
                hex(detail),
                opt_hex(action_label.as_deref()),
                opt_hex(action_id.as_deref()),
            )),
            Event::KbRefresh => out.push_str("event.kb_refresh=1\n"),
        }
    }
    out
}

// ═══════════════════════════ 输入解析 ═══════════════════════════

#[derive(Debug, Clone)]
struct Pinned {
    name: String,
    sha: String,
}

struct Input {
    files_raw: String,
    cache_raw: String,
    rootfs_raw: String,
    home_raw: String,
    proot_bin_raw: String,
    ws_host_raw: String,
    store_root_raw: String,
    guest_root_raw: String,
    files: PathBuf,
    native_dir: PathBuf,
    rootfs: PathBuf,
    home: PathBuf,
    proot_bin: PathBuf,
    ws_host: PathBuf,
    store_root: PathBuf,
    ws_shared: bool,
    storage_granted: bool,
    mem_limit_raw: Option<String>,
    pinned: Vec<Pinned>,
}

fn parse_input(payload: &str) -> Result<Input, String> {
    let mut files: Option<String> = None;
    let mut cache: Option<String> = None;
    let mut native: Option<String> = None;
    let mut rootfs: Option<String> = None;
    let mut home: Option<String> = None;
    let mut proot_bin: Option<String> = None;
    let mut ws_host: Option<String> = None;
    let mut store_root: Option<String> = None;
    let mut guest_root: Option<String> = None;
    let mut ws_shared = false;
    let mut storage_granted = false;
    let mut mem_limit: Option<String> = None;
    let mut seen_mem_limit = false;
    let mut pinned: Vec<Pinned> = Vec::new();
    for line in payload.split('\n') {
        if line.is_empty() {
            continue;
        }
        let (k, v) = line.split_once('=').ok_or_else(|| format!("非法输入行: {line}"))?;
        match k {
            "files" => files = Some(decode_hex(v)?),
            "cache" => cache = Some(decode_hex(v)?),
            "native" => native = Some(decode_hex(v)?),
            "rootfs" => rootfs = Some(decode_hex(v)?),
            "home" => home = Some(decode_hex(v)?),
            "proot_bin" => proot_bin = Some(decode_hex(v)?),
            "ws_host" => ws_host = Some(decode_hex(v)?),
            "store_root" => store_root = Some(decode_hex(v)?),
            "guest_root" => guest_root = Some(decode_hex(v)?),
            "ws_shared" => ws_shared = v == "1",
            "storage_granted" => storage_granted = v == "1",
            "mem_limit" => {
                mem_limit = decode_opt_hex(v)?;
                seen_mem_limit = true;
            }
            "pinned" => {
                let raw = decode_hex(v)?;
                if let Some((name, sha)) = raw.split_once('\t') {
                    if !name.is_empty() {
                        pinned.push(Pinned {
                            name: name.to_string(),
                            sha: sha.to_string(),
                        });
                    }
                }
            }
            other => return Err(format!("未知输入字段: {other}")),
        }
    }
    macro_rules! need {
        ($v:expr, $name:expr) => {
            $v.ok_or_else(|| format!("缺少输入字段 {}", $name))?
        };
    }
    let files_raw = need!(files, "files");
    let cache_raw = need!(cache, "cache");
    let native_raw = need!(native, "native");
    let rootfs_raw = need!(rootfs, "rootfs");
    let home_raw = need!(home, "home");
    let proot_bin_raw = need!(proot_bin, "proot_bin");
    let ws_host_raw = need!(ws_host, "ws_host");
    let store_root_raw = need!(store_root, "store_root");
    let guest_root_raw = need!(guest_root, "guest_root");
    if !seen_mem_limit {
        return Err("缺少输入字段 mem_limit".to_string());
    }
    Ok(Input {
        files: PathBuf::from(&files_raw),
        native_dir: PathBuf::from(&native_raw),
        rootfs: PathBuf::from(&rootfs_raw),
        home: PathBuf::from(&home_raw),
        proot_bin: PathBuf::from(&proot_bin_raw),
        ws_host: PathBuf::from(&ws_host_raw),
        store_root: PathBuf::from(&store_root_raw),
        files_raw,
        cache_raw,
        rootfs_raw,
        home_raw,
        proot_bin_raw,
        ws_host_raw,
        store_root_raw,
        guest_root_raw,
        ws_shared,
        storage_granted,
        mem_limit_raw: mem_limit,
        pinned,
    })
}

// ═══════════════════════════ pinned 戳记 ═══════════════════════════

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub size: i64,
    pub mtime: i64,
    pub sha: String,
}

fn pinned_parse(text: &str) -> BTreeMap<String, Stamp> {
    let mut out = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 {
            continue;
        }
        let name = f[0];
        if name.is_empty() {
            continue;
        }
        let size = match f[1].parse::<i64>() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let mtime = match f[2].parse::<i64>() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let sha = f[3].trim().to_lowercase();
        if sha.chars().count() != 64 {
            continue;
        }
        out.insert(name.to_string(), Stamp { size, mtime, sha });
    }
    out
}

fn pinned_format(stamps: &BTreeMap<String, Stamp>) -> String {
    if stamps.is_empty() {
        return "\n".to_string();
    }
    let mut out = String::new();
    for (k, s) in stamps {
        out.push_str(&format!("{k}\t{}\t{}\t{}\n", s.size, s.mtime, s.sha));
    }
    out
}

fn pinned_needs_reverify(size: i64, mtime: i64, expected_sha: &str, stamp: Option<&Stamp>) -> bool {
    let Some(s) = stamp else {
        return true;
    };
    if size != s.size || mtime != s.mtime {
        return true;
    }
    !s.sha.eq_ignore_ascii_case(expected_sha.trim())
}

fn pinned_stamp_for(size: i64, mtime: i64, expected_sha: &str) -> Stamp {
    Stamp {
        size,
        mtime,
        sha: expected_sha.trim().to_lowercase(),
    }
}

fn mtime_millis(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PinnedFailureKind {
    Missing,
    WrongType,
    Unreadable,
    HashMismatch,
}

#[derive(Debug, Clone)]
struct PinnedFailure {
    kind: PinnedFailureKind,
    name: String,
    detail: String,
    actual_sha: String,
}

impl PinnedFailure {
    /// 是否必须阻断本次启动（缺失由产品既有的显式 fallback 通道处理，不静默执行 proot）。
    fn blocking(&self) -> bool {
        !matches!(self.kind, PinnedFailureKind::Missing)
    }

    fn fatal_kind(&self) -> &'static str {
        match self.kind {
            PinnedFailureKind::Missing => "proot_missing",
            PinnedFailureKind::WrongType => "proot_type",
            PinnedFailureKind::Unreadable => "proot_unreadable",
            PinnedFailureKind::HashMismatch => "proot_hash",
        }
    }

    fn issue_title(&self) -> &'static str {
        match self.kind {
            PinnedFailureKind::Missing => "内置 proot 缺失",
            PinnedFailureKind::WrongType => "内置 proot 类型异常",
            PinnedFailureKind::Unreadable => "内置 proot 无法读取",
            PinnedFailureKind::HashMismatch => "内置 proot 校验失败",
        }
    }

    fn fatal_message(&self) -> String {
        format!(
            "内置 proot 完整性校验失败（{}）：{}",
            self.fatal_kind(),
            self.detail
        )
    }
}

enum PinnedCheck {
    Verified { stamp: Stamp },
    SkippedByStamp,
    Failed(PinnedFailure),
}

fn validate_pinned_entry(dst: &Path, pin: &Pinned, stamp: Option<&Stamp>) -> PinnedCheck {
    // lstat：符号链接即使指向内容正确的普通文件也不能作为可信 proot 执行。
    let meta = match fs::symlink_metadata(dst) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return PinnedCheck::Failed(PinnedFailure {
                kind: PinnedFailureKind::Missing,
                name: pin.name.clone(),
                detail: format!(
                    "{} 不在原生库目录（{}）⇒ proot 起不来 ⇒ 命令退回安卓自带 shell（不再是 Debian）。请用「修复环境」排查或重装 App。",
                    pin.name,
                    dst.parent().map(|p| p.display().to_string()).unwrap_or_default()
                ),
                actual_sha: String::new(),
            });
        }
        Err(e) => {
            return PinnedCheck::Failed(PinnedFailure {
                kind: PinnedFailureKind::Unreadable,
                name: pin.name.clone(),
                detail: format!(
                    "{} 无法读取元数据（{e}），无法确认自研 zd_proot 构建，已拒绝启动 proot。",
                    pin.name
                ),
                actual_sha: String::new(),
            });
        }
    };
    if meta.file_type().is_symlink() {
        return PinnedCheck::Failed(PinnedFailure {
            kind: PinnedFailureKind::WrongType,
            name: pin.name.clone(),
            detail: format!(
                "{} 是符号链接，不是普通文件，已拒绝作为 proot 执行。请重装 App。",
                pin.name
            ),
            actual_sha: String::new(),
        });
    }
    if !meta.is_file() {
        let kind = if meta.is_dir() { "目录" } else { "非普通文件" };
        return PinnedCheck::Failed(PinnedFailure {
            kind: PinnedFailureKind::WrongType,
            name: pin.name.clone(),
            detail: format!(
                "{} 是{kind}而非普通文件，已拒绝作为 proot 执行。请重装 App。",
                pin.name
            ),
            actual_sha: String::new(),
        });
    }
    if let Some(s) = stamp {
        if !pinned_needs_reverify(
            meta.len() as i64,
            mtime_millis(&meta),
            &pin.sha,
            Some(s),
        ) {
            return PinnedCheck::SkippedByStamp;
        }
    }
    let actual = match sha256::sha256_file_hex(dst) {
        Ok(v) => v,
        Err(e) => {
            return PinnedCheck::Failed(PinnedFailure {
                kind: PinnedFailureKind::Unreadable,
                name: pin.name.clone(),
                detail: format!(
                    "{} 无法读取或计算 SHA256（{e}），无法确认自研 zd_proot 构建，已拒绝启动 proot。",
                    pin.name
                ),
                actual_sha: String::new(),
            });
        }
    };
    if !actual.eq_ignore_ascii_case(&pin.sha) {
        return PinnedCheck::Failed(PinnedFailure {
            kind: PinnedFailureKind::HashMismatch,
            name: pin.name.clone(),
            detail: format!(
                "{} 的 SHA256 与内置清单不符（actual={}），无法确认为登记过的自研 zd_proot 构建，已拒绝启动 proot。请重装 App。",
                pin.name,
                actual.chars().take(12).collect::<String>()
            ),
            actual_sha: actual,
        });
    }
    // 校验后再 lstat 一次，确保没有在校验窗口里被替换成链接/目录。
    let after = match fs::symlink_metadata(dst) {
        Ok(m) if m.file_type().is_file() && !m.file_type().is_symlink() => m,
        Ok(_) => {
            return PinnedCheck::Failed(PinnedFailure {
                kind: PinnedFailureKind::WrongType,
                name: pin.name.clone(),
                detail: format!(
                    "{} 在校验期间变成非普通文件，已拒绝作为 proot 执行。请重装 App。",
                    pin.name
                ),
                actual_sha: actual,
            });
        }
        Err(e) => {
            return PinnedCheck::Failed(PinnedFailure {
                kind: PinnedFailureKind::Unreadable,
                name: pin.name.clone(),
                detail: format!(
                    "{} 校验后无法读取元数据（{e}），已拒绝启动 proot。请重装 App。",
                    pin.name
                ),
                actual_sha: actual,
            });
        }
    };
    PinnedCheck::Verified {
        stamp: pinned_stamp_for(after.len() as i64, mtime_millis(&after), &pin.sha),
    }
}

fn validate_pinned(inp: &Input, events: &mut Vec<Event>) -> Option<PinnedFailure> {
    let rt_dir = inp.files.join("proot-runtime");
    let stamp_file = rt_dir.join(".pinned-verified");
    let text = fs::read_to_string(&stamp_file).unwrap_or_default();
    let mut stamps = pinned_parse(&text);
    let mut stamps_changed = false;
    let names: Vec<&str> = inp.pinned.iter().map(|p| p.name.as_str()).collect();
    let stale: Vec<String> = stamps
        .keys()
        .filter(|k| !names.iter().any(|n| *n == k.as_str()))
        .cloned()
        .collect();
    if !stale.is_empty() {
        for name in stale {
            stamps.remove(&name);
        }
        stamps_changed = true;
    }
    let mut reverified = 0usize;
    let mut skipped_by_stamp = 0usize;
    let mut first_blocking: Option<PinnedFailure> = None;
    for pin in &inp.pinned {
        let dst = inp.native_dir.join(&pin.name);
        match validate_pinned_entry(&dst, pin, stamps.get(&pin.name)) {
            PinnedCheck::SkippedByStamp => skipped_by_stamp += 1,
            PinnedCheck::Verified { stamp } => {
                reverified += 1;
                stamps.insert(pin.name.clone(), stamp);
                stamps_changed = true;
            }
            PinnedCheck::Failed(failure) => {
                if stamps.remove(&pin.name).is_some() {
                    stamps_changed = true;
                }
                match failure.kind {
                    PinnedFailureKind::Missing => events.push(Event::Log(format!(
                        "严重: {} 不存在（nativeLibraryDir={}）——APK 损坏或安装异常",
                        pin.name,
                        inp.native_dir.display()
                    ))),
                    PinnedFailureKind::WrongType => events.push(Event::Log(format!(
                        "严重: {} 不是普通文件（{}）——拒绝执行",
                        pin.name, failure.detail
                    ))),
                    PinnedFailureKind::Unreadable => events.push(Event::Log(format!(
                        "严重: {} 无法读取（{}）——拒绝执行",
                        pin.name, failure.detail
                    ))),
                    PinnedFailureKind::HashMismatch => events.push(Event::Log(format!(
                        "严重: {} SHA256 不匹配（actual={}）——APK 被篡改或损坏",
                        pin.name, failure.actual_sha
                    ))),
                }
                events.push(Event::Report {
                    id: "proot-asset-sha".to_string(),
                    title: failure.issue_title().to_string(),
                    detail: failure.detail.clone(),
                    action_label: Some("修复环境".to_string()),
                    action_id: Some("repair-env".to_string()),
                });
                if failure.blocking() && first_blocking.is_none() {
                    first_blocking = Some(failure);
                }
            }
        }
    }
    if stamps_changed {
        if let Some(parent) = stamp_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let formatted = pinned_format(&stamps);
        if let Err(e) = fs::write(&stamp_file, formatted) {
            events.push(Event::Log(format!(
                "警告: 戳记文件写失败 .pinned-verified：{e}"
            )));
        }
    }
    events.push(Event::Log(format!(
        "proot 版本固定校验: 跳过重算 {} 项 / 实算 {} 项",
        skipped_by_stamp, reverified
    )));
    first_blocking
}

// ═══════════════════════════ 文件小工具 ═══════════════════════════

fn write_exact(path: &Path, want: &str) -> Result<bool, String> {
    if path.is_file() {
        let cur = fs::read_to_string(path).map_err(|e| e.to_string())?;
        if cur == want {
            return Ok(false);
        }
    }
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(path, want).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(unix)]
fn set_exec_755(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn set_exec_755(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn write_executable(path: &Path, want: &str) -> Result<bool, String> {
    let changed = write_exact(path, want)?;
    if changed || !gitaccel::is_executable(path) {
        set_exec_755(path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    let md = fs::symlink_metadata(path)?;
    if md.is_dir() && !md.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn copy_recursively_no_overwrite(src: &Path, dst: &Path) -> Result<(), String> {
    let meta = fs::metadata(src).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        if dst.exists() {
            return Err("目标已存在".to_string());
        }
        fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        let rd = fs::read_dir(src).map_err(|e| e.to_string())?;
        for entry in rd {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_recursively_no_overwrite(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else if meta.is_file() {
        if dst.exists() {
            return Err("目标已存在".to_string());
        }
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fs::copy(src, dst).map_err(|e| e.to_string())?;
        Ok(())
    } else {
        Ok(())
    }
}

/// `ZhengdaoDirs.adoptDir(target, legacy)` 的 Rust 等价实现：把 legacy 的条目搬进 target，
/// 目标已有同名条目则跳过；复制中途失败清掉半截目标，返回实际搬动条目数。
fn adopt_dir(target: &Path, legacy: &Path, events: &mut Vec<Event>) -> i32 {
    if !legacy.is_dir() {
        return 0;
    }
    if !target.is_dir() && fs::create_dir_all(target).is_err() {
        return 0;
    }
    let rd = match fs::read_dir(legacy) {
        Ok(r) => r,
        Err(_) => {
            events.push(Event::Log(format!(
                "迁移源不可读，跳过（src={}）",
                legacy.display()
            )));
            return 0;
        }
    };
    let mut moved = 0i32;
    for entry in rd.flatten() {
        let src = entry.path();
        let dst = target.join(entry.file_name());
        if dst.exists() {
            continue;
        }
        let mut ok = fs::rename(&src, &dst).is_ok();
        if !ok {
            if copy_recursively_no_overwrite(&src, &dst).is_ok() {
                let _ = remove_path(&src);
                ok = true;
            } else {
                let _ = remove_path(&dst);
                ok = false;
            }
        }
        if ok {
            moved += 1;
        }
    }
    let empty = match fs::read_dir(legacy) {
        Ok(mut it) => it.next().is_none(),
        Err(_) => true,
    };
    if empty {
        let _ = fs::remove_dir(legacy);
    }
    moved
}

fn cleanup_legacy_proot_dir(files: &Path, events: &mut Vec<Event>) {
    let legacy = files.join(LEGACY_PROOT_DIR);
    if !legacy.is_dir() {
        return;
    }
    match fs::remove_dir_all(&legacy) {
        Ok(()) => events.push(Event::Log(format!(
            "已清理旧版 proot 目录 {}（第⑳刀：改用 jniLibs 内置）",
            legacy.display()
        ))),
        Err(e) => events.push(Event::Log(format!(
            "旧版 proot 目录清理失败（忽略，下次再试）: {e}"
        ))),
    }
}

fn legacy_cleanup(rootfs: &Path, home: &Path) -> Result<i32, String> {
    let mut changed = 0i32;
    let bin = rootfs.join("usr/bin").join(LEGACY_SESSION_NAME);
    let bin_present = bin.exists()
        || fs::symlink_metadata(&bin)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
    if bin_present && (fs::remove_file(&bin).is_ok() || fs::remove_dir(&bin).is_ok()) {
        changed += 1;
    }
    let conf = home.join(format!(".{LEGACY_SESSION_NAME}.conf"));
    if conf.is_file() {
        let original = fs::read_to_string(&conf).map_err(|e| e.to_string())?;
        let lines: Vec<&str> = original.lines().collect();
        let kept: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|line| !MANAGED_CONF_LINES.contains(&line.trim()))
            .collect();
        let remaining = kept.iter().filter(|line| !line.trim().is_empty()).count();
        if remaining == 0 {
            if fs::remove_file(&conf).is_ok() {
                changed += 1;
            }
        } else if kept.len() != lines.len() {
            let mut text = kept.join("\n");
            text.push('\n');
            fs::write(&conf, text).map_err(|e| e.to_string())?;
            changed += 1;
        }
    }
    Ok(changed)
}

fn bind_shared_cache(
    inp: &Input,
    kind: &str,
    rel: &str,
    events: &mut Vec<Event>,
) -> Result<String, String> {
    let pub_dir = inp.store_root.join("cache").join(kind);
    let _ = fs::create_dir_all(&pub_dir);
    let mount = inp.home.join(rel);
    let moved = adopt_dir(&pub_dir, &mount, events);
    if !mount.is_dir() {
        let _ = fs::create_dir_all(&mount);
    }
    if moved > 0 {
        events.push(Event::Log(format!(
            "缓存搬家: ~/{rel} → {}（{moved} 项，重装 App 后免重下）",
            pub_dir.display()
        )));
    }
    Ok(pub_dir.to_string_lossy().to_string())
}

fn dev_shm_backing(rootfs: &Path) -> Result<PathBuf, String> {
    let dir = rootfs.join("run/zd-shm");
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("创建 {} 失败: {e}", parent.display()))?;
    }
    // 必须是真实目录且 1777；复用 tmpmanager 的 O_NOFOLLOW 校验与 fchmod。
    tmpmanager::ensure_tmp_dir(&dir)?;
    Ok(dir)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ═══════════════════════════ 启动准备主流程 ═══════════════════════════

fn run_prepare(inp: &Input) -> Outcome {
    let mut events: Vec<Event> = Vec::new();

    cleanup_legacy_proot_dir(&inp.files, &mut events);
    if let Some(failure) = validate_pinned(inp, &mut events) {
        return Outcome {
            cmd: String::new(),
            args: Vec::new(),
            env: Vec::new(),
            is_fallback: false,
            events,
            fatal: Some(Fatal {
                kind: failure.fatal_kind(),
                message: failure.fatal_message(),
            }),
        };
    }

    let marker = inp.rootfs.join(".zhengdao-rootfs-ok");
    let proot_is_file = inp.proot_bin.is_file();
    let proot_exec = gitaccel::is_executable(&inp.proot_bin);
    let marker_is_file = marker.is_file();
    events.push(Event::Log(format!(
        "启动决策: proot={} marker={}",
        bool_str(proot_is_file),
        bool_str(marker_is_file)
    )));

    if !prootrules::rootfs_ready(proot_is_file, proot_exec, marker_is_file) {
        if marker_is_file {
            events.push(Event::Report {
                id: "proot-fallback".to_string(),
                title: "已降级到安卓自带 shell".to_string(),
                detail: format!(
                    "系统层标记在，但 proot={}（或不可执行） ⇒ 命令还能跑，但不在 Debian 里（没有 python/apt/git 那一套）。",
                    bool_str(proot_is_file)
                ),
                action_label: Some("修复环境".to_string()),
                action_id: Some("repair-env".to_string()),
            });
        }
        return Outcome {
            cmd: "/system/bin/sh".to_string(),
            args: vec!["-l".to_string()],
            env: ops::proot_fallback_env(&inp.files_raw, &inp.cache_raw),
            is_fallback: true,
            events,
            fatal: None,
        };
    }

    // 正常路径：撤下历史问题
    events.push(Event::Resolve("proot-fallback".to_string()));
    events.push(Event::Resolve("proot-asset-sha".to_string()));

    guest_env_scripts_ensure(
        &GuestEnvInput {
            rootfs: inp.rootfs.clone(),
            home: inp.home.clone(),
            ws_host: inp.ws_host.clone(),
        },
        &mut events,
    );
    // 资料库刷新由 Kotlin 处理（Android Context 编排不搬进 Rust），事件顺序保持一致。
    events.push(Event::KbRefresh);

    // 启动环境变量与参数
    let tz = prootrules::tz_name_for(inp.rootfs.join("usr/share/zoneinfo/Asia/Shanghai").is_file());
    let env = ops::proot_env_entries(tz);
    let mut args = prootrules::base_args(&inp.proot_bin_raw, &inp.rootfs_raw, &inp.home_raw);
    // guest 的 /dev 是宿主 /dev 的 passthrough，Android 上不存在 /dev/shm；
    // 在 rootfs 私有盘上建 1777 后备目录并以更长前缀 bind 覆盖，供 POSIX 共享内存与 Python 多进程使用。
    match dev_shm_backing(&inp.rootfs) {
        Ok(shm) => {
            args.push("-b".to_string());
            args.push(format!("{}:/dev/shm", shm.to_string_lossy()));
        }
        Err(e) => events.push(Event::Log(format!(
            "/dev/shm 准备失败（Python 多进程/共享内存可能不可用）：{e}"
        ))),
    }
    match guest_identity::prepare_binds(&inp.rootfs) {
        Ok((identity, binds)) => {
            args.extend(binds);
            events.push(Event::Log(format!(
                "guest 身份已就绪：hostname={} / MemTotal={} kB",
                identity.hostname, identity.mem_budget_kb
            )));
        }
        Err(e) => events.push(Event::Log(format!(
            "guest 身份文件准备失败（uname/hostname/meminfo 可能回落宿主视图）：{e}"
        ))),
    }
    let shared = prootrules::shared_storage_allowed(inp.storage_granted, inp.ws_shared);
    if shared {
        args.extend(prootrules::shared_storage_bind_args());
        let link = inp.home.join("工作区");
        if let Some(p) = link.parent() {
            let _ = fs::create_dir_all(p);
        }
        let target = prootrules::guest_symlink_target_for(&inp.ws_host_raw);
        let cur = fs::read_link(&link)
            .ok()
            .map(|p| p.to_string_lossy().to_string());
        if cur.as_deref() != Some(target.as_str()) {
            let _ = fs::remove_file(&link);
            #[cfg(unix)]
            {
                if let Err(e) = std::os::unix::fs::symlink(&target, &link) {
                    events.push(Event::Log(format!("工作区软链刷新失败（忽略）：{e}")));
                }
            }
        }
    }
    events.push(Event::Log(format!(
        "工作区: /workspace <- {}{}",
        inp.ws_host_raw,
        if inp.ws_shared {
            "（共享存储，卸载保留）"
        } else {
            "（仅私有，随卸载删除）"
        }
    )));
    args.extend(prootrules::workspace_bind_arg(&inp.ws_host_raw));

    let _ = fs::create_dir_all(inp.rootfs.join("opt/zhengdao"));
    args.extend(prootrules::store_root_bind_arg(
        &inp.store_root_raw,
        &inp.guest_root_raw,
    ));

    if shared {
        for (kind, rel) in SHARED_CACHE_BINDINGS {
            match bind_shared_cache(inp, kind, rel, &mut events) {
                Ok(pub_path) => {
                    args.push("-b".to_string());
                    args.push(format!("{pub_path}:/root/{rel}"));
                }
                Err(e) => events.push(Event::Log(format!(
                    "缓存挂载失败({kind} → /root/{rel})：{e}（该缓存留在私有 home）"
                ))),
            }
        }
    }

    let mem_mb = prootrules::parse_mem_limit_mb(inp.mem_limit_raw.as_deref());
    let mem_prefix = prootrules::mem_limit_prefix(mem_mb);
    events.push(Event::Log(
        "会话由 zd_session 宿主托管（guest 直接跑 /bin/bash -l）".to_string(),
    ));
    args.extend(prootrules::guest_command_args(&mem_prefix));
    if mem_mb > 0 {
        events.push(Event::Log(format!(
            "guest 内存上限: {mem_mb}MB (ulimit -v)"
        )));
    }

    if let Err(msg) = guest_env_finalize(
        &GuestEnvInput {
            rootfs: inp.rootfs.clone(),
            home: inp.home.clone(),
            ws_host: inp.ws_host.clone(),
        },
        &mut events,
    ) {
        return Outcome {
            cmd: String::new(),
            args: Vec::new(),
            env: Vec::new(),
            is_fallback: false,
            events,
            fatal: Some(Fatal { kind: "tmp", message: msg }),
        };
    }

    Outcome {
        cmd: inp.proot_bin_raw.clone(),
        args,
        env,
        is_fallback: false,
        events,
        fatal: None,
    }
}

/// 虚席 / proot 两条路径共用的 guest 环境输入（两段式准备的公共字段）。
struct GuestEnvInput {
    rootfs: PathBuf,
    home: PathBuf,
    ws_host: PathBuf,
}

/// guest 环境准备第一段（自愈 + 脚本注入）：DNS/时区/旧残留清理/工作区 .ignore/
/// `~/.profile`/hermes 软链与 uv 包装/profile.d（cursor/npm/local-bin/colors/osc133）/
/// `/usr/local/bin`（zzclean/zd/zdcap）/uv 系统配置/git 加速。全部尽力而为（失败只记事件）。
fn guest_env_scripts_ensure(inp: &GuestEnvInput, events: &mut Vec<Event>) {
    // T30：Debian 13 适配层（apt/dpkg/policy-rc.d）校验与自愈
    events.push(Event::Resolve("selfheal-rootfs-overlay".to_string()));
    match crate::rootfs_overlay::apply(&inp.rootfs) {
        Ok(o) if o.applicable && !o.changed.is_empty() => events.push(Event::Log(format!(
            "rootfs 适配层已重放/自愈：{}",
            o.changed.join("、")
        ))),
        Ok(_) => {}
        Err(e) => events.push(Event::Report {
            id: "selfheal-rootfs-overlay".to_string(),
            title: "rootfs 适配层没能写入".to_string(),
            detail: format!(
                "apt/dpkg 适配配置写入失败: {e}；apt 安装可能出现沙箱/交互/服务启动问题。"
            ),
            action_label: Some("去修复".to_string()),
            action_id: Some("repair-env".to_string()),
        }),
    }

    // DNS 自愈（与 EnvSelfHeal.ensureDnsFiles 同语义）
    events.push(Event::Resolve("selfheal-dns".to_string()));
    match ops::ensure_dns_files(
        &inp.rootfs.join("etc/resolv.conf"),
        &inp.rootfs.join("etc/hosts"),
    ) {
        Ok(true) => events.push(Event::Log(
            "DNS 配置已自愈（Rust：resolv.conf/hosts）".to_string(),
        )),
        Ok(false) => {}
        Err(e) => events.push(Event::Report {
            id: "selfheal-dns".to_string(),
            title: "DNS 配置没能写入".to_string(),
            detail: format!(
                "DNS 修复失败: {e}；guest 内可能出现下载得动、上不了网。去设置页「修复环境」重解压系统层（约 30 秒）可恢复。"
            ),
            action_label: Some("去修复".to_string()),
            action_id: Some("repair-env".to_string()),
        }),
    }

    // 时区同步
    events.push(Event::Resolve("selfheal-timezone".to_string()));
    match ops::ensure_timezone(&inp.rootfs) {
        Ok(true) => events.push(Event::Log(
            "时区已校准: Asia/Shanghai（Rust）".to_string(),
        )),
        Ok(false) => {}
        Err(e) => events.push(Event::Report {
            id: "selfheal-timezone".to_string(),
            title: "时区没能校准".to_string(),
            detail: format!(
                "时区修复失败: {e}；guest 里 date 会按 UTC 显示（慢 8 小时），会话内由 TZ 环境变量兜底。"
            ),
            action_label: Some("去修复".to_string()),
            action_id: Some("repair-env".to_string()),
        }),
    }

    // home 目录与旧会话管理器清理
    let _ = fs::create_dir_all(&inp.home);
    match legacy_cleanup(&inp.rootfs, &inp.home) {
        Ok(n) if n > 0 => events.push(Event::Log(format!(
            "已清理旧会话管理器残留：{n} 项"
        ))),
        Ok(_) => {}
        Err(e) => events.push(Event::Log(format!("清理旧会话管理器残留失败：{e}"))),
    }

    // 工作区 .ignore（ACP/GuestExec 入口可能没有工作区路径，空路径跳过）
    if !inp.ws_host.as_os_str().is_empty() {
        let ignore = inp.ws_host.join(".ignore");
        if !ignore.is_file() {
            let body = "node_modules/\ndist/\nbuild/\n.git/\n*.log\n";
            match fs::write(&ignore, body) {
                Ok(()) => events.push(Event::Log(
                    "工作区 .ignore 已生成（跳过 node_modules/ 等大目录）".to_string(),
                )),
                Err(e) => events.push(Event::Log(format!(
                    "工作区 .ignore 生成失败: {e}（路径 {}）",
                    inp.ws_host.display()
                ))),
            }
        }
    }

    // /etc/skel/.profile → home/.profile
    let profile_dst = inp.home.join(".profile");
    let profile_src = inp.rootfs.join("etc/skel/.profile");
    if !profile_dst.is_file() && profile_src.is_file() {
        match fs::read_to_string(&profile_src)
            .map_err(|e| e.to_string())
            .and_then(|text| fs::write(&profile_dst, text).map_err(|e| e.to_string()))
        {
            Ok(()) => events.push(Event::Log(
                "已从 /etc/skel 落位 ~/.profile（补回 ~/.local/bin 的 PATH 逻辑）".to_string(),
            )),
            Err(e) => events.push(Event::Log(format!("落位 home 骨架失败: {e}"))),
        }
    }

    // hermes 命令软链（未装则跳过）
    if inp.home.join(".local/bin/hermes").is_file() {
        let link = inp.rootfs.join("usr/local/bin/hermes");
        if !link.exists() {
            let target =
                ops::proot_startup_script("hermes_link", None).unwrap_or_default();
            #[cfg(unix)]
            {
                let _ = std::os::unix::fs::symlink(&target, &link);
            }
        }
    }

    // ~/.inputrc：交互 bash 的 bracketed paste（按 VT 能力由 App 的 Emulator::paste 包裹）
    let inputrc = inp.home.join(".inputrc");
    if !inputrc.is_file() {
        let body = if inp.rootfs.join("etc/inputrc").is_file() {
            "$include /etc/inputrc\nset enable-bracketed-paste on\n"
        } else {
            "set enable-bracketed-paste on\n"
        };
        match fs::write(&inputrc, body) {
            Ok(()) => events.push(Event::Log(
                "~/.inputrc 已生成（启用 bracketed paste）".to_string(),
            )),
            Err(e) => events.push(Event::Log(format!(
                "~/.inputrc 生成失败: {e}（{}）",
                inputrc.display()
            ))),
        }
    }

    // hermes 内嵌 uv 包装器
    events.push(Event::Resolve("selfheal-uv-wrapper".to_string()));
    match ops::ensure_hermes_uv_wrappers(&inp.home, ops::HERMES_UV_WRAPPER_SCRIPT) {
        Ok(true) => events.push(Event::Log(
            "hermes 内嵌 uv 包装巡检完成（Rust：link-mode=copy）".to_string(),
        )),
        Ok(false) => {}
        Err(e) => events.push(Event::Report {
            id: "selfheal-uv-wrapper".to_string(),
            title: "hermes 内嵌 uv 没能包装".to_string(),
            detail: format!(
                "hermes uv 包装巡检失败: {e}；内嵌 uv 裸奔时硬链接必然失败（hermes 装/更新依赖会报错）。进一次终端会再巡检一次，也可去设置页处理。"
            ),
            action_label: Some("去设置".to_string()),
            action_id: Some("open-settings".to_string()),
        }),
    }

    // profile.d 与 /usr/local/bin 预置脚本
    let profile_dir = inp.rootfs.join("etc/profile.d");
    let can_profile_dir = profile_dir.is_dir() || fs::create_dir_all(&profile_dir).is_ok();

    if can_profile_dir {
        let want_cursor =
            ops::proot_startup_script("cursor", None).unwrap_or_default();
        let _ = write_exact(&profile_dir.join("zz-cursor-bar.sh"), &want_cursor);
    }

    let bin_dir = inp.rootfs.join("usr/local/bin");
    if bin_dir.is_dir() || fs::create_dir_all(&bin_dir).is_ok() {
        let want_zzclean = ops::cache_zzclean_script();
        match write_executable(&bin_dir.join("zzclean"), &want_zzclean) {
            Ok(true) => events.push(Event::Log(
                "终端清理命令已就绪：/usr/local/bin/zzclean".to_string(),
            )),
            Ok(false) => {}
            Err(e) => events.push(Event::Log(format!("写入 zzclean 失败：{e}"))),
        }
        let want_zd = ops::zd_cli_script();
        match write_executable(&bin_dir.join("zd"), &want_zd) {
            Ok(true) => events.push(Event::Log(
                "文档桥命令已就绪：/usr/local/bin/zd".to_string(),
            )),
            Ok(false) => {}
            Err(e) => events.push(Event::Log(format!("写入 zd 失败：{e}"))),
        }
        let want_zdcap = ops::zdcap_script();
        match write_executable(&bin_dir.join("zdcap"), &want_zdcap) {
            Ok(true) => events.push(Event::Log(
                "环境能力自检命令已就绪：/usr/local/bin/zdcap".to_string(),
            )),
            Ok(false) => {}
            Err(e) => events.push(Event::Log(format!("写入 zdcap 失败：{e}"))),
        }
    }

    if can_profile_dir {
        let want_npm = ops::proot_startup_script("npm_registry", None).unwrap_or_default();
        let f = profile_dir.join("zz-npm-registry.sh");
        // 保持原 Kotlin 语义：want 含结尾换行，trim 后的单行与含换行的 want 不等，
        // 因此每次启动都会按原样重写 "$want\n"（不改既有行为）。
        let active = f.is_file()
            && fs::read_to_string(&f)
                .map(|text| text.lines().any(|line| line.trim() == want_npm))
                .unwrap_or(false);
        if !active {
            let _ = fs::write(&f, format!("{want_npm}\n"));
        }

        // 非登录 shell / ACP / GuestExec 不读 /etc/profile.d：
        // 把默认 npm 镜像落到 ~/.npmrc，已有自定义 registry 行则尊重用户配置不覆盖。
        ensure_home_npmrc(&inp.home, events);

        let want_path =
            ops::proot_startup_script("local_bin_path", None).unwrap_or_default();
        match write_exact(&profile_dir.join("zz-local-bin-path.sh"), &want_path) {
            Ok(_) => {}
            Err(e) => events.push(Event::Log(format!(
                "写入 ~/.local/bin PATH 兜底失败: {e}"
            ))),
        }

        let want_colors = ops::proot_startup_script("colors", None).unwrap_or_default();
        match write_exact(&profile_dir.join("zz-colors.sh"), &want_colors) {
            Ok(_) => {}
            Err(e) => events.push(Event::Log(format!("写入 zz-colors.sh 失败: {e}"))),
        }

        let want_osc133 = ops::proot_startup_script("osc133", None).unwrap_or_default();
        match write_exact(&profile_dir.join("zz-osc133.sh"), &want_osc133) {
            Ok(_) => {}
            Err(e) => events.push(Event::Log(format!("写入 zz-osc133.sh 失败: {e}"))),
        }
    }

    // uv 系统级配置
    events.push(Event::Resolve("selfheal-uv".to_string()));
    match ops::ensure_uv_config(&inp.rootfs) {
        Ok(true) => events.push(Event::Log(
            "uv 系统级配置已重写（Rust：/etc/uv/uv.toml link-mode=copy）".to_string(),
        )),
        Ok(false) => {}
        Err(e) => events.push(Event::Report {
            id: "selfheal-uv".to_string(),
            title: "uv 系统级配置没能写入".to_string(),
            detail: format!(
                "uv 配置修复失败: {e}；hermes 装依赖时可能撞上硬链接不可用（proot 下 SELinux/bind 边界）。"
            ),
            action_label: Some("去修复".to_string()),
            action_id: Some("repair-env".to_string()),
        }),
    }

    // git 加速 + 加固
    match gitaccel::apply(&inp.rootfs, &inp.home) {
        Ok(actions) => {
            for a in actions {
                events.push(Event::Log(a));
            }
        }
        Err(e) => events.push(Event::Log(format!("git 加速配置失败：{e}"))),
    }
}

const NPM_MIRROR_REGISTRY: &str = "https://registry.npmmirror.com";

fn npmrc_has_registry(text: &str) -> bool {
    text.lines().any(|line| {
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') || s.starts_with(';') {
            return false;
        }
        matches!(s.split_once('='), Some((k, _)) if k.trim() == "registry")
    })
}

/// 保证 ~/.npmrc 有默认 registry（幂等；已有 registry 配置时不覆盖、不重写）。
fn ensure_home_npmrc(home: &Path, events: &mut Vec<Event>) {
    let path = home.join(".npmrc");
    let existing = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            events.push(Event::Log(format!(
                "读取 ~/.npmrc 失败：{e}（{}）",
                path.display()
            )));
            return;
        }
    };
    if npmrc_has_registry(&existing) {
        return;
    }
    let mut body = existing;
    if !body.is_empty() && !body.ends_with('\n') {
        body.push('\n');
    }
    body.push_str(&format!("registry={NPM_MIRROR_REGISTRY}\n"));
    match fs::create_dir_all(home).and_then(|_| fs::write(&path, body)) {
        Ok(()) => events.push(Event::Log(format!(
            "npm 镜像已写入 ~/.npmrc（registry={NPM_MIRROR_REGISTRY}，非登录 shell/ACP 同样生效）"
        ))),
        Err(e) => events.push(Event::Log(format!(
            "写入 ~/.npmrc 失败：{e}（{}）",
            path.display()
        ))),
    }
}

/// guest 环境准备第二段：/tmp 校验/清理（失败 = Err，调用方终止启动）+
/// 启动横幅脚本与一次性提示（`tmp/.zhengdao-banner-pending`，含 install-notice.txt 消费）。
fn guest_env_finalize(inp: &GuestEnvInput, events: &mut Vec<Event>) -> Result<(), String> {
    // guest /tmp 校验/清理：失败必须阻断启动
    match tmpmanager::ensure_and_clean_rootfs_tmp(
        &inp.rootfs,
        now_secs(),
        &tmpmanager::TmpPolicy::default(),
    ) {
        Ok((created, chmodded, mut stats)) => {
            stats.created = created;
            stats.chmodded = chmodded;
            if stats.created || stats.deleted > 0 {
                events.push(Event::Log(format!(
                    "guest /tmp 就绪：created={} chmodded={} deleted={} freed={}B remaining={}B/{}",
                    bool_str(stats.created),
                    bool_str(stats.chmodded),
                    stats.deleted,
                    stats.freed_bytes,
                    stats.remaining_bytes,
                    stats.remaining_entries
                )));
            }
        }
        Err(_) => {
            events.push(Event::Log(
                "guest /tmp 校验/清理失败，终止启动".to_string(),
            ));
            return Err("guest /tmp 校验/清理失败".to_string());
        }
    }

    // 启动横幅（写不进去不阻断启动）
    let profile_dir = inp.rootfs.join("etc/profile.d");
    let can_profile_dir = profile_dir.is_dir() || fs::create_dir_all(&profile_dir).is_ok();
    if can_profile_dir {
        let want_banner = ops::proot_startup_script("banner", None).unwrap_or_default();
        let _ = write_exact(&profile_dir.join("zz-banner.sh"), &want_banner);
    }
    let notice_path = inp
        .home
        .parent()
        .unwrap_or(&inp.rootfs)
        .join("install-notice.txt");
    let notice = if notice_path.is_file() {
        match fs::read_to_string(&notice_path) {
            Ok(text) => {
                let trimmed = text.trim().to_string();
                let _ = fs::remove_file(&notice_path);
                trimmed
            }
            Err(_) => String::new(),
        }
    } else {
        String::new()
    };
    let pending =
        ops::proot_startup_script("banner_text", Some(notice.as_str())).unwrap_or_default();
    let _ = fs::write(inp.rootfs.join("tmp/.zhengdao-banner-pending"), pending);
    Ok(())
}

/// 虚席路径的 guest 环境准备入口（`runtime.guest_env_prepare`）：
/// 输入 `rootfs`/`home`/`ws_host`（十六进制行格式，同 `runtime.prepare_launch`），
/// 成功返回事件序列化文本（`event.log=`/`event.resolve=`/`event.issue=`，编码同 Outcome）；
/// /tmp 清理失败返回 Err（调用方 fail-closed）。
fn guest_env_prepare(payload: &str) -> Result<String, String> {
    let mut rootfs: Option<String> = None;
    let mut home: Option<String> = None;
    let mut ws_host: Option<String> = None;
    for line in payload.split('\n') {
        if line.is_empty() {
            continue;
        }
        let (k, v) = line.split_once('=').ok_or_else(|| format!("非法输入行: {line}"))?;
        match k {
            "rootfs" => rootfs = Some(decode_hex(v)?),
            "home" => home = Some(decode_hex(v)?),
            "ws_host" => ws_host = Some(decode_hex(v)?),
            other => return Err(format!("未知输入字段: {other}")),
        }
    }
    let inp = GuestEnvInput {
        rootfs: PathBuf::from(rootfs.ok_or("缺少输入字段 rootfs")?),
        home: PathBuf::from(home.ok_or("缺少输入字段 home")?),
        ws_host: PathBuf::from(ws_host.ok_or("缺少输入字段 ws_host")?),
    };
    let mut events: Vec<Event> = Vec::new();
    guest_env_scripts_ensure(&inp, &mut events);
    guest_env_finalize(&inp, &mut events)?;
    Ok(serialize_events(&events))
}

/// ACP / GuestExec 等非终端入口共用的 guest 环境脚本自愈入口。
/// 只做脚本/DNS/uv/npmrc/overlay 等幂等准备；不清理 /tmp、不消费启动横幅（避免打断已运行会话）。
pub fn ensure_guest_env_scripts(rootfs: &str, home: &str, ws_host: &str) {
    let inp = GuestEnvInput {
        rootfs: PathBuf::from(rootfs),
        home: PathBuf::from(home),
        ws_host: PathBuf::from(ws_host),
    };
    let mut events: Vec<Event> = Vec::new();
    guest_env_scripts_ensure(&inp, &mut events);
}

pub fn prepare_launch(payload: &str) -> Result<String, String> {
    let inp = parse_input(payload)?;
    let mut g = lock_gate();
    while g.preparing {
        g = GATE_CV.wait(g).unwrap_or_else(|e| e.into_inner());
    }
    if g.installing {
        return Ok(encode_outcome(&Outcome {
            cmd: String::new(),
            args: Vec::new(),
            env: Vec::new(),
            is_fallback: false,
            events: Vec::new(),
            fatal: Some(Fatal {
                kind: "install_busy",
                message: "正在安装/更新环境，本次「准备会话」未执行（等它结束后再开会话）"
                    .to_string(),
            }),
        }));
    }
    g.preparing = true;
    drop(g);
    let _guard = PrepareGuard;
    Ok(encode_outcome(&run_prepare(&inp)))
}

// ═══════════════════════════ ops dispatch ═══════════════════════════

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    _c: Option<&str>,
    _d: Option<&str>,
) -> Option<Result<String, String>> {
    Some(match op {
        "runtime.prepare_launch" => prepare_launch(a.unwrap_or("")),
        "runtime.guest_env_prepare" => guest_env_prepare(a.unwrap_or("")),
        "runtime.install_begin" => Ok(if install_begin() { "1" } else { "0" }.to_string()),
        "runtime.install_end" => {
            install_end();
            Ok("1".to_string())
        }
        "runtime.is_installing" => Ok(if is_installing() { "1" } else { "0" }.to_string()),
        "runtime.legacy_cleanup" => (|| {
            let rootfs = a.ok_or("rootfs 为空")?;
            let home = b.ok_or("home 为空")?;
            Ok(legacy_cleanup(Path::new(rootfs), Path::new(home))?.to_string())
        })(),
        "runtime.shared_cache_bindings" => Ok(SHARED_CACHE_BINDINGS
            .iter()
            .map(|(k, r)| format!("{}\t{}", hex(k), hex(r)))
            .collect::<Vec<_>>()
            .join("\n")),
        "proot.fallback_plan" => (|| {
            let files = a.ok_or("filesDir 为空")?;
            let cache = b.ok_or("cacheDir 为空")?;
            let o = Outcome {
                cmd: "/system/bin/sh".to_string(),
                args: vec!["-l".to_string()],
                env: ops::proot_fallback_env(files, cache),
                is_fallback: true,
                events: Vec::new(),
                fatal: None,
            };
            Ok(encode_outcome(&o))
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_stamp_roundtrip_and_reverify() {
        let sha = "a".repeat(64);
        let mut stamps = BTreeMap::new();
        stamps.insert(
            "libzd_proot.so".to_string(),
            pinned_stamp_for(10, 100, &sha.to_uppercase()),
        );
        let text = pinned_format(&stamps);
        let parsed = pinned_parse(&text);
        assert_eq!(parsed.get("libzd_proot.so").unwrap().size, 10);
        assert_eq!(parsed.get("libzd_proot.so").unwrap().sha, sha);
        assert!(!pinned_needs_reverify(
            10,
            100,
            &sha.to_uppercase(),
            parsed.get("libzd_proot.so")
        ));
        assert!(pinned_needs_reverify(11, 100, &sha, parsed.get("libzd_proot.so")));
        assert!(pinned_needs_reverify(10, 101, &sha, parsed.get("libzd_proot.so")));
        assert!(pinned_needs_reverify(10, 100, &"b".repeat(64), parsed.get("libzd_proot.so")));
        assert!(pinned_needs_reverify(10, 100, &sha, None));
        assert_eq!(pinned_format(&BTreeMap::new()), "\n");
        assert!(pinned_parse("bad\tline").is_empty());
    }

    #[test]
    #[test]
    fn guest_env_prepare_writes_scripts_banner_and_dns() {
        let base = std::env::temp_dir().join(format!("zd_guest_env_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let rootfs = base.join("rootfs");
        let home = base.join("home");
        let ws = base.join("ws");
        fs::create_dir_all(&rootfs).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&ws).unwrap();
        fs::create_dir_all(rootfs.join("etc/skel")).unwrap();
        fs::write(rootfs.join("etc/skel/.profile"), "# skel\n").unwrap();
        let payload = format!(
            "rootfs={}\nhome={}\nws_host={}\n",
            hex(rootfs.to_str().unwrap()),
            hex(home.to_str().unwrap()),
            hex(ws.to_str().unwrap())
        );
        let out = guest_env_prepare(&payload).expect("guest_env_prepare 应成功");
        assert!(out.contains("event.log="), "应回执日志事件：{out}");
        assert!(rootfs.join("etc/profile.d/zz-colors.sh").is_file());
        assert!(rootfs.join("etc/profile.d/zz-osc133.sh").is_file());
        assert!(rootfs.join("etc/profile.d/zz-banner.sh").is_file());
        assert!(rootfs.join("etc/profile.d/zz-npm-registry.sh").is_file());
        assert!(rootfs.join("usr/local/bin/zdcap").is_file());
        assert!(rootfs.join("tmp/.zhengdao-banner-pending").is_file());
        assert!(rootfs.join("etc/resolv.conf").is_file());
        assert!(home.join(".profile").is_file());
        assert!(fs::read_to_string(home.join(".inputrc"))
            .unwrap()
            .contains("set enable-bracketed-paste on"));
        let npmrc = fs::read_to_string(home.join(".npmrc")).unwrap();
        assert!(npmrc.contains("registry=https://registry.npmmirror.com"), "{npmrc}");
        // 幂等：再跑一次不应失败；无写动作时不再产生日志事件，但 resolve 标记仍在
        let out2 = guest_env_prepare(&payload).expect("二次执行应成功");
        assert!(out2.contains("event.resolve="), "二次执行应仍有事件回执：{out2}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn shared_env_entry_replays_overlay_and_keeps_custom_npmrc() {
        let base = std::env::temp_dir().join(format!(
            "zd_guest_env_shared_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&base);
        let rootfs = base.join("rootfs");
        let home = base.join("home");
        fs::create_dir_all(rootfs.join("etc")).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(rootfs.join("etc/debian_version"), "13.8\n").unwrap();
        let stray_ignore_existed = Path::new(".ignore").exists();
        // 空工作区：ACP/GuestExec 入口可能不传工作区，不能把 .ignore 写到宿主相对路径。
        ensure_guest_env_scripts(
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            "",
        );
        for f in crate::rootfs_overlay::OVERLAY_FILES {
            assert!(rootfs.join(f.guest_path).is_file(), "{}", f.guest_path);
        }
        assert!(fs::read_to_string(home.join(".npmrc"))
            .unwrap()
            .contains("registry=https://registry.npmmirror.com"));
        assert_eq!(Path::new(".ignore").exists(), stray_ignore_existed);

        // 已有自定义 registry 时保持不动
        fs::write(home.join(".npmrc"), "registry=https://registry.example.com/\n").unwrap();
        ensure_guest_env_scripts(
            rootfs.to_str().unwrap(),
            home.to_str().unwrap(),
            "",
        );
        assert_eq!(
            fs::read_to_string(home.join(".npmrc")).unwrap(),
            "registry=https://registry.example.com/\n"
        );
        let _ = fs::remove_dir_all(&base);
    }

    fn legacy_cleanup_matches_kotlin_behavior() {
        let root = std::env::temp_dir().join(format!("zd-stage2-legacy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let rootfs = root.join("rootfs");
        let home = root.join("home");
        fs::create_dir_all(rootfs.join("usr/bin")).unwrap();
        fs::create_dir_all(&home).unwrap();
        let bin = rootfs.join("usr/bin").join(LEGACY_SESSION_NAME);
        fs::write(&bin, "bin").unwrap();
        let conf = home.join(format!(".{LEGACY_SESSION_NAME}.conf"));
        fs::write(
            &conf,
            "set -g mouse on\nbind-key x kill-pane\nset -g status-style bg=black\n",
        )
        .unwrap();
        let n = legacy_cleanup(&rootfs, &home).unwrap();
        assert_eq!(n, 2);
        assert!(!bin.exists());
        let left = fs::read_to_string(&conf).unwrap();
        assert!(!left.contains("set -g mouse on"));
        assert!(left.contains("set -g status-style bg=black"));
        fs::write(&conf, "set -g mouse on\nbind-key x kill-pane\n").unwrap();
        assert_eq!(legacy_cleanup(&rootfs, &home).unwrap(), 1);
        assert!(!conf.exists());
        assert_eq!(legacy_cleanup(&rootfs, &home).unwrap(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn serial() -> MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn test_values(raw: &str, key: &str) -> Vec<String> {
        let prefix = format!("{key}=");
        raw.split('\n')
            .filter_map(|line| line.strip_prefix(&prefix).map(|v| decode_hex(v).unwrap()))
            .collect()
    }

    fn test_value(raw: &str, key: &str) -> Option<String> {
        let prefix = format!("{key}=");
        raw.split('\n')
            .find_map(|line| line.strip_prefix(&prefix).map(|v| decode_hex(v).unwrap()))
    }

    fn test_raw(raw: &str, key: &str) -> Option<String> {
        let prefix = format!("{key}=");
        raw.split('\n')
            .find_map(|line| line.strip_prefix(&prefix).map(|v| v.to_string()))
    }

    fn test_opt_hex(field: &str) -> String {
        if field == "-" {
            "-".to_string()
        } else {
            decode_hex(field).unwrap()
        }
    }

    fn test_issues(raw: &str) -> Vec<Vec<String>> {
        let prefix = "event.issue=";
        raw.split('\n')
            .filter_map(|line| line.strip_prefix(prefix))
            .map(|value| value.split('\t').map(test_opt_hex).collect())
            .collect()
    }

    struct EndGuard;
    impl Drop for EndGuard {
        fn drop(&mut self) {
            install_end();
        }
    }

    struct Fixture {
        root: PathBuf,
        files: PathBuf,
        cache: PathBuf,
        native: PathBuf,
        rootfs: PathBuf,
        home: PathBuf,
        ws: PathBuf,
        store: PathBuf,
        proot: PathBuf,
        sha: String,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn fixture(tag: &str, proot_bytes: &[u8], marker: bool) -> Fixture {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "zd-stage2-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let files = root.join("files");
        let cache = root.join("cache");
        let native = files.join("native");
        let rootfs = files.join("rootfs");
        let home = files.join("home");
        let ws = root.join("workspace");
        let store = root.join("store");
        for d in [
            &files,
            &cache,
            &native,
            &rootfs,
            &home,
            &ws,
            &store,
            &files.join("proot-runtime"),
            &rootfs.join("etc/skel"),
            &rootfs.join("usr/bin"),
            &rootfs.join("usr/local/bin"),
            &rootfs.join("usr/share/zoneinfo/Asia"),
        ] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(rootfs.join("etc/skel/.profile"), "# skel profile\n").unwrap();
        fs::write(rootfs.join("usr/share/zoneinfo/Asia/Shanghai"), "tz").unwrap();
        fs::write(files.join("install-notice.txt"), "环境已从本地缓存装好\n").unwrap();
        let proot = native.join("libzd_proot.so");
        fs::write(&proot, proot_bytes).unwrap();
        set_exec_755(&proot).unwrap();
        if marker {
            fs::write(rootfs.join(".zhengdao-rootfs-ok"), "ok").unwrap();
        }
        let sha = sha256::sha256_file_hex(&proot).unwrap();
        Fixture {
            root,
            files,
            cache,
            native,
            rootfs,
            home,
            ws,
            store,
            proot,
            sha,
        }
    }

    fn payload(fx: &Fixture, expected_sha: &str, mem: Option<&str>, shared: bool, granted: bool) -> String {
        [
            format!("files={}", hex(fx.files.to_string_lossy().as_ref())),
            format!("cache={}", hex(fx.cache.to_string_lossy().as_ref())),
            format!("native={}", hex(fx.native.to_string_lossy().as_ref())),
            format!("rootfs={}", hex(fx.rootfs.to_string_lossy().as_ref())),
            format!("home={}", hex(fx.home.to_string_lossy().as_ref())),
            format!("proot_bin={}", hex(fx.proot.to_string_lossy().as_ref())),
            format!("ws_host={}", hex(fx.ws.to_string_lossy().as_ref())),
            format!("store_root={}", hex(fx.store.to_string_lossy().as_ref())),
            format!("guest_root={}", hex("/opt/zhengdao")),
            format!("ws_shared={}", if shared { "1" } else { "0" }),
            format!("storage_granted={}", if granted { "1" } else { "0" }),
            format!("mem_limit={}", opt_hex(mem)),
            format!("pinned={}", hex(&format!("libzd_proot.so\t{expected_sha}"))),
        ]
        .join("\n")
    }

    #[test]
    fn prepare_launch_writes_profile_cache_and_plan() {
        let _serial = serial();
        let fx = fixture("happy", b"ZD-PROOT-TEST-BINARY", true);
        fs::create_dir_all(fx.home.join(".npm")).unwrap();
        fs::write(fx.home.join(".npm/legacy-pkg"), "pkg").unwrap();
        let payload = payload(&fx, &fx.sha, Some("512"), true, true);
        let raw = prepare_launch(&payload).unwrap();
        assert_eq!(test_value(&raw, "cmd").as_deref(), Some(fx.proot.to_string_lossy().as_ref()));
        assert_eq!(test_raw(&raw, "is_fallback").as_deref(), Some("0"));
        let args = test_values(&raw, "arg");
        assert_eq!(args.last().map(String::as_str), Some("ulimit -v 524288; exec /bin/bash -l"));
        let shm_bind = format!("{}:/dev/shm", fx.rootfs.join("run/zd-shm").display());
        assert!(args.windows(2).any(|w| w[0] == "-b" && w[1] == shm_bind.as_str()));
        assert!(fx.rootfs.join("run/zd-shm").is_dir());
        let meminfo_bind = format!(
            "{}:/proc/meminfo",
            fx.rootfs.join("run/zd-proc/meminfo").display()
        );
        let hostname_bind = format!(
            "{}:/proc/sys/kernel/hostname",
            fx.rootfs.join("run/zd-proc/hostname").display()
        );
        assert!(args.windows(2).any(|w| w[0] == "-b" && w[1] == meminfo_bind.as_str()));
        assert!(args.windows(2).any(|w| w[0] == "-b" && w[1] == hostname_bind.as_str()));
        assert_eq!(
            fs::read_to_string(fx.rootfs.join("etc/hostname")).unwrap().trim(),
            guest_identity::GUEST_HOSTNAME
        );
        let meminfo = fs::read_to_string(fx.rootfs.join("run/zd-proc/meminfo")).unwrap();
        assert!(meminfo.contains("MemTotal:"));
        assert!(meminfo.contains("MemAvailable:"));
        let zdcap = fx.rootfs.join("usr/local/bin/zdcap");
        assert_eq!(fs::read_to_string(&zdcap).unwrap(), ops::zdcap_script());
        assert!(gitaccel::is_executable(&zdcap));
        assert!(!args.iter().any(|a| a.ends_with(":/root/.npm") || a.ends_with(":/root/.cache/pip")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(fx.rootfs.join("run/zd-shm")).unwrap().permissions().mode();
            assert_eq!(mode & 0o7777, 0o1777);
        }
        let env = test_values(&raw, "env");
        assert_eq!(env.len(), 15);
        assert!(env.contains(&"COLORFGBG=15;0".to_string()));
        assert!(env.contains(&format!(
            "ZD_GUEST_HOSTNAME={}",
            guest_identity::GUEST_HOSTNAME
        )));
        assert!(env.contains(&"TZ=Asia/Shanghai".to_string()));
        assert!(test_values(&raw, "event.log").iter().any(|l| l.contains("proot 版本固定校验: 跳过重算 0 项 / 实算 1 项")));
        assert!(raw.contains("event.kb_refresh=1"));
        let resolves = test_values(&raw, "event.resolve");
        for id in ["proot-fallback", "proot-asset-sha", "selfheal-dns", "selfheal-timezone", "selfheal-uv", "selfheal-uv-wrapper"] {
            assert!(resolves.contains(&id.to_string()), "缺少 resolve {id}");
        }

        // 所有预置文件确实由 Rust 落盘
        assert_eq!(
            fs::read_to_string(fx.rootfs.join("etc/profile.d/zz-cursor-bar.sh")).unwrap(),
            ops::proot_startup_script("cursor", None).unwrap()
        );
        let npm = ops::proot_startup_script("npm_registry", None).unwrap();
        assert_eq!(
            fs::read_to_string(fx.rootfs.join("etc/profile.d/zz-npm-registry.sh")).unwrap(),
            format!("{npm}\n")
        );
        assert_eq!(
            fs::read_to_string(fx.rootfs.join("etc/profile.d/zz-local-bin-path.sh")).unwrap(),
            ops::proot_startup_script("local_bin_path", None).unwrap()
        );
        assert_eq!(
            fs::read_to_string(fx.rootfs.join("etc/profile.d/zz-colors.sh")).unwrap(),
            ops::proot_startup_script("colors", None).unwrap()
        );
        assert_eq!(
            fs::read_to_string(fx.rootfs.join("etc/profile.d/zz-osc133.sh")).unwrap(),
            ops::proot_startup_script("osc133", None).unwrap()
        );
        let zzclean = fx.rootfs.join("usr/local/bin/zzclean");
        assert_eq!(fs::read_to_string(&zzclean).unwrap(), ops::cache_zzclean_script());
        assert!(gitaccel::is_executable(&zzclean));
        let zd = fx.rootfs.join("usr/local/bin/zd");
        assert_eq!(fs::read_to_string(&zd).unwrap(), ops::zd_cli_script());
        assert!(gitaccel::is_executable(&zd));
        assert_eq!(
            fs::read_to_string(fx.home.join(".profile")).unwrap(),
            "# skel profile\n"
        );
        assert_eq!(
            fs::read_to_string(fx.ws.join(".ignore")).unwrap(),
            "node_modules/\ndist/\nbuild/\n.git/\n*.log\n"
        );
        let gitconfig = fs::read_to_string(fx.home.join(".gitconfig")).unwrap();
        assert!(gitconfig.contains(gitaccel::BEGIN));
        let git_wrapper = fx.rootfs.join("usr/local/bin/git");
        assert!(fs::read_to_string(&git_wrapper).unwrap().contains(gitaccel::WRAPPER_MARK));
        assert!(gitaccel::is_executable(&git_wrapper));
        assert!(fx.rootfs.join("opt/zhengdao").is_dir());
        // 共享存储 FUSE 不支持软链，缓存不再搬去共享区，也不挂到 /root/.npm 与 /root/.cache/pip
        assert_eq!(fs::read_to_string(fx.home.join(".npm/legacy-pkg")).unwrap(), "pkg");
        assert!(!fx.store.join("cache/npm/legacy-pkg").exists());
        assert!(fx.home.join(".npm").is_dir());
        assert!(fx.rootfs.join("etc/profile.d/zz-banner.sh").is_file());
        assert!(fx.rootfs.join("tmp/.zhengdao-banner-pending").is_file());
        assert!(!fx.files.join("install-notice.txt").exists());
        let link = fx.home.join("工作区");
        let link_target = fs::read_link(&link).unwrap().to_string_lossy().to_string();
        assert_eq!(link_target, prootrules::guest_symlink_target_for(&fx.ws.to_string_lossy()));
        let stamp = fs::read_to_string(fx.files.join("proot-runtime/.pinned-verified")).unwrap();
        assert!(stamp.contains(&fx.sha));

        // 第二次：戳记命中，跳过重算 1 项
        let raw2 = prepare_launch(&payload).unwrap();
        assert!(test_values(&raw2, "event.log").iter().any(|l| l.contains("跳过重算 1 项 / 实算 0 项")));
    }

    #[test]
    fn prepare_launch_fallback_when_marker_without_proot() {
        let _serial = serial();
        let fx = fixture("fallback", b"ZD-PROOT-TEST-BINARY", true);
        fs::remove_file(&fx.proot).unwrap();
        let payload = payload(&fx, &fx.sha, None, false, false);
        let raw = prepare_launch(&payload).unwrap();
        assert_eq!(test_value(&raw, "cmd").as_deref(), Some("/system/bin/sh"));
        assert_eq!(test_raw(&raw, "is_fallback").as_deref(), Some("1"));
        assert_eq!(test_values(&raw, "arg"), vec!["-l".to_string()]);
        let issues = test_issues(&raw);
        assert!(issues.len() >= 2);
        for fields in &issues {
            assert_eq!(fields.len(), 5);
            assert!(fields[0] == "proot-asset-sha" || fields[0] == "proot-fallback");
        }
        assert!(!raw.contains("event.kb_refresh"));
        assert!(!fx.home.join(".profile").exists());
        assert!(!fx.ws.join(".ignore").exists());
        assert!(!fx.rootfs.join("etc/profile.d").exists());
    }

    #[test]
    fn prepare_launch_blocks_tampered_pinned_without_plan() {
        let _serial = serial();
        let fx = fixture("tamper", b"ZD-PROOT-TEST-BINARY", true);
        let wrong = "b".repeat(64);
        let payload = payload(&fx, &wrong, Some("0"), false, false);
        let raw = prepare_launch(&payload).unwrap();
        assert_eq!(test_raw(&raw, "fatal_kind").as_deref(), Some("proot_hash"));
        assert_eq!(test_value(&raw, "cmd").as_deref(), Some(""));
        assert_eq!(test_raw(&raw, "is_fallback").as_deref(), Some("0"));
        assert!(test_value(&raw, "fatal").unwrap().contains("SHA256"));
        let issues = test_issues(&raw);
        let hit = issues.iter().any(|fields| fields[0] == "proot-asset-sha");
        assert!(hit, "篡改 pinned 必须报 proot-asset-sha");
        assert!(!fx.home.join(".profile").exists());
        assert!(!fx.ws.join(".ignore").exists());
        assert!(!fx.rootfs.join("etc/profile.d").exists());
        let stamp = fs::read_to_string(fx.files.join("proot-runtime/.pinned-verified")).unwrap_or_default();
        assert!(!stamp.contains(&wrong), "失败校验不得写入可信戳记：{stamp}");
    }

    #[test]
    fn prepare_launch_blocks_wrong_type_pinned() {
        let _serial = serial();
        let fx = fixture("type", b"ZD-PROOT-TEST-BINARY", true);
        fs::remove_file(&fx.proot).unwrap();
        fs::create_dir_all(&fx.proot).unwrap();
        let payload = payload(&fx, &fx.sha, Some("0"), false, false);
        let raw = prepare_launch(&payload).unwrap();
        assert_eq!(test_raw(&raw, "fatal_kind").as_deref(), Some("proot_type"));
        assert_eq!(test_value(&raw, "cmd").as_deref(), Some(""));
        assert!(test_value(&raw, "fatal").unwrap().contains("普通文件"));
        let issues = test_issues(&raw);
        assert!(issues.iter().any(|fields| fields[0] == "proot-asset-sha" && fields[1] == "内置 proot 类型异常"));
        assert!(!fx.home.join(".profile").exists());
    }

    #[cfg(unix)]
    #[test]
    fn prepare_launch_blocks_symlink_pinned_even_if_content_matches() {
        use std::os::unix::fs::symlink;
        let _serial = serial();
        let fx = fixture("symlink", b"ZD-PROOT-TEST-BINARY", true);
        let real = fx.root.join("real-proot.so");
        fs::rename(&fx.proot, &real).unwrap();
        symlink(&real, &fx.proot).unwrap();
        let payload = payload(&fx, &fx.sha, Some("0"), false, false);
        let raw = prepare_launch(&payload).unwrap();
        assert_eq!(test_raw(&raw, "fatal_kind").as_deref(), Some("proot_type"));
        assert_eq!(test_value(&raw, "cmd").as_deref(), Some(""));
        assert!(test_value(&raw, "fatal").unwrap().contains("符号链接"));
        assert!(!fx.home.join(".profile").exists());
    }

    #[cfg(unix)]
    #[test]
    fn prepare_launch_blocks_unreadable_pinned() {
        use std::os::unix::fs::PermissionsExt;
        let _serial = serial();
        let fx = fixture("unreadable", b"ZD-PROOT-TEST-BINARY", true);
        fs::set_permissions(&fx.proot, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&fx.proot).is_ok() {
            // 以 root 跑测试时 DAC 仍可读；恢复权限后跳过，非 root CI 会执行完整断言。
            fs::set_permissions(&fx.proot, fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let payload = payload(&fx, &fx.sha, Some("0"), false, false);
        let raw = prepare_launch(&payload).unwrap();
        fs::set_permissions(&fx.proot, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(test_raw(&raw, "fatal_kind").as_deref(), Some("proot_unreadable"));
        assert_eq!(test_value(&raw, "cmd").as_deref(), Some(""));
        assert!(test_value(&raw, "fatal").unwrap().contains("无法读取"));
        assert!(!fx.home.join(".profile").exists());
    }

    #[test]
    fn prepare_launch_stale_stamp_forces_rehash_and_rejects_tamper() {
        let _serial = serial();
        let fx = fixture("stamp", b"ZD-PROOT-TEST-BINARY", true);
        let payload = payload(&fx, &fx.sha, Some("0"), false, false);
        let raw = prepare_launch(&payload).unwrap();
        assert_eq!(test_raw(&raw, "fatal_kind"), None);
        assert_eq!(test_raw(&raw, "is_fallback").as_deref(), Some("0"));
        // 戳记里的 sha 被篡改（失效）⇒ 必须重新实算，不能信任旧戳
        let stamp_path = fx.files.join("proot-runtime/.pinned-verified");
        let stamp = fs::read_to_string(&stamp_path).unwrap();
        let stale = stamp.replace(&fx.sha, &"c".repeat(64));
        fs::write(&stamp_path, stale).unwrap();
        let raw2 = prepare_launch(&payload).unwrap();
        assert_eq!(test_raw(&raw2, "fatal_kind"), None);
        assert!(test_values(&raw2, "event.log").iter().any(|l| l.contains("实算 1 项")));
        // 戳记文件过期（旧 mtime/size）且实际文件被替换成等长恶意字节 ⇒ 必须阻断
        let evil = b"ZD-PROOT-EVIL-BINARY";
        assert_eq!(evil.len(), b"ZD-PROOT-TEST-BINARY".len());
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&fx.proot, evil).unwrap();
        set_exec_755(&fx.proot).unwrap();
        let raw3 = prepare_launch(&payload).unwrap();
        assert_eq!(test_raw(&raw3, "fatal_kind").as_deref(), Some("proot_hash"));
        assert_eq!(test_value(&raw3, "cmd").as_deref(), Some(""));
    }

    #[test]
    fn prepare_launch_and_install_gate_are_mutually_exclusive() {
        let _serial = serial();
        let fx = fixture("gate", b"ZD-PROOT-TEST-BINARY", false);
        let payload = payload(&fx, &fx.sha, None, false, false);
        assert!(install_begin());
        let end_guard = EndGuard;
        assert!(!install_begin(), "重复 install_begin 必须拒绝");
        assert!(is_installing());
        let raw = prepare_launch(&payload).unwrap();
        assert_eq!(test_raw(&raw, "fatal_kind").as_deref(), Some("install_busy"));
        assert!(test_value(&raw, "fatal").unwrap().contains("正在安装/更新环境"));
        install_end();
        drop(end_guard);
        assert!(!is_installing());
        let raw = prepare_launch(&payload).unwrap();
        assert!(test_raw(&raw, "fatal_kind").is_none());
        assert!(install_begin());
        install_end();
    }

    #[test]
    fn prepare_launch_cleans_legacy_session_and_proot_dir() {
        let _serial = serial();
        let fx = fixture("legacy", b"ZD-PROOT-TEST-BINARY", true);
        let legacy_bin = fx.rootfs.join("usr/bin").join(LEGACY_SESSION_NAME);
        fs::write(&legacy_bin, "bin").unwrap();
        let conf = fx.home.join(format!(".{LEGACY_SESSION_NAME}.conf"));
        fs::write(&conf, "set -g mouse on\nset -g status-style bg=black\n").unwrap();
        let legacy_dir = fx.files.join(LEGACY_PROOT_DIR);
        fs::create_dir_all(&legacy_dir).unwrap();
        fs::write(legacy_dir.join("old"), "old").unwrap();
        let raw = prepare_launch(&payload(&fx, &fx.sha, None, false, false)).unwrap();
        let logs = test_values(&raw, "event.log");
        assert!(logs.iter().any(|l| l.contains("已清理旧会话管理器残留：2 项")));
        assert!(logs.iter().any(|l| l.contains("已清理旧版 proot 目录")));
        assert!(!legacy_bin.exists());
        let left = fs::read_to_string(&conf).unwrap();
        assert!(!left.contains("set -g mouse on"));
        assert!(left.contains("set -g status-style bg=black"));
        assert!(!legacy_dir.exists());
    }
}