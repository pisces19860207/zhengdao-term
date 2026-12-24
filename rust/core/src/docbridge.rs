// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! T14 文档服务：全局文档会话注册表（UI / guest `zd` 共用同一 Rust TextDocument 状态）
//! + guest 容器内 `zd` 的 Unix Domain Socket HTTP/1.1 JSON 桥。
//!
//! 安全边界：
//! - UDS 只监听 App 私有目录 `filesDir/home/.zhengdao/zd.sock`，目录 0700、socket 0600；
//! - 连接用 SO_PEERCRED 校验对端 UID == 本 App UID；
//! - guest 路径经 `acpfs::resolve_guest_host` 逐段解析软链后，再限制到白名单根目录；
//! - 只允许 `.txt` / `.md` 普通文件；请求体、并发连接、响应大小均有上限。

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[cfg(test)]
use crate::acpfs::host_to_guest;
use crate::acpfs::{resolve_guest_host, GuestEnv};
use crate::providerstore::{parse_json, J};
use crate::textdoc::{
    is_supported_doc_path, jstr, json_bool_or, json_int_or, read_doc_file, DocState,
    MAX_DOC_BYTES, MAX_SEARCH_MATCHES,
};

const MAX_OPEN_DOCS: usize = 8;
const MAX_UDS_HEADER_BYTES: usize = 16 * 1024;
const MAX_UDS_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_UDS_CONNECTIONS: usize = 8;
const MAX_LIST_FILES: usize = 500;
const MAX_LIST_DEPTH: usize = 4;

// ── 全局注册表 ─────────────────────────────────────────────────────────────

#[derive(Clone)]
struct PendingOpen {
    host_path: PathBuf,
    guest_path: String,
    page_index: usize,
}

struct Registry {
    docs: Vec<DocState>,
    next_id: u64,
    pending_open: Option<PendingOpen>,
}

fn registry() -> &'static Mutex<Registry> {
    static REG: OnceLock<Mutex<Registry>> = OnceLock::new();
    REG.get_or_init(|| {
        Mutex::new(Registry {
            docs: Vec::new(),
            next_id: 1,
            pending_open: None,
        })
    })
}

fn lock_registry() -> std::sync::MutexGuard<'static, Registry> {
    registry().lock().unwrap_or_else(|p| p.into_inner())
}

fn next_doc_id(reg: &mut Registry) -> String {
    let id = format!("doc-{}", reg.next_id);
    reg.next_id = reg.next_id.saturating_add(1);
    id
}

fn canonical_existing(path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|e| format!("路径不可用（{}）：{e}", path.display()))
}

fn canonical_for_save(path: &Path) -> Result<PathBuf, String> {
    if let Ok(c) = fs::canonicalize(path) {
        return Ok(c);
    }
    let parent = path
        .parent()
        .ok_or_else(|| "目标路径没有父目录".to_string())?;
    let parent_c = fs::canonicalize(parent).map_err(|e| format!("目标目录不可用：{e}"))?;
    let name = path
        .file_name()
        .ok_or_else(|| "目标文件名非法".to_string())?;
    Ok(parent_c.join(name))
}

fn find_doc_by_path(reg: &Registry, canon: &Path) -> Option<usize> {
    reg.docs.iter().position(|d| {
        d.path
            .as_ref()
            .map(|p| canonical_for_save(p).map(|c| c == canon).unwrap_or(p == canon))
            .unwrap_or(false)
    })
}

/// 打开宿主文件进入注册表；UI 与 UDS 共用。
fn open_host_doc(path_str: &str, page_index: usize) -> Result<String, String> {
    if path_str.is_empty() || path_str.contains('\0') {
        return Err("文档路径为空或非法".to_string());
    }
    let path = PathBuf::from(path_str);
    let canon = canonical_existing(&path)?;
    if !is_supported_doc_path(&canon) {
        return Err("只支持 .txt / .md 文档".to_string());
    }
    let mut reg = lock_registry();
    if let Some(idx) = find_doc_by_path(&reg, &canon) {
        let total = reg.docs[idx].total_pages();
        let p = page_index.min(total.saturating_sub(1));
        return reg.docs[idx].page_json(p);
    }
    if reg.docs.len() >= MAX_OPEN_DOCS {
        return Err(format!("同时打开的文档过多（上限 {MAX_OPEN_DOCS}），请先关闭不用的文档"));
    }
    if reg.pending_open.is_some() {
        // UI 手动打开后清掉未被消费的 Agent 打开请求，避免稍后弹回旧文件。
        reg.pending_open = None;
    }
    let (text, fp) = read_doc_file(&canon)?;
    let id = next_doc_id(&mut reg);
    let mut doc = DocState::new(id, Some(canon.clone()), text, Some(fp));
    doc.guest_path = None;
    let total = doc.total_pages();
    let p = page_index.min(total.saturating_sub(1));
    let out = doc.page_json(p)?;
    reg.docs.push(doc);
    Ok(out)
}

fn create_doc() -> Result<String, String> {
    let mut reg = lock_registry();
    if reg.docs.len() >= MAX_OPEN_DOCS {
        return Err(format!("同时打开的文档过多（上限 {MAX_OPEN_DOCS}），请先关闭不用的文档"));
    }
    reg.pending_open = None;
    let id = next_doc_id(&mut reg);
    reg.docs.push(DocState::new(id, None, String::new(), None));
    let doc = reg.docs.last_mut().unwrap();
    doc.page_json(0)
}

fn with_doc<T>(
    id: &str,
    f: impl FnOnce(&mut DocState) -> Result<T, String>,
) -> Result<T, String> {
    let mut reg = lock_registry();
    let idx = reg
        .docs
        .iter()
        .position(|d| d.id == id)
        .ok_or_else(|| "文档会话不存在或已关闭".to_string())?;
    f(&mut reg.docs[idx])
}

fn close_doc(id: &str) -> Result<String, String> {
    let mut reg = lock_registry();
    let before = reg.docs.len();
    reg.docs.retain(|d| d.id != id);
    if reg.docs.len() == before {
        return Err("文档会话不存在或已关闭".to_string());
    }
    Ok("{\"ok\":true,\"status\":\"closed\"}".to_string())
}

fn parse_obj(text: &str, what: &str) -> Result<Vec<(String, J)>, String> {
    match parse_json(text, what)? {
        J::Obj(fields) => Ok(fields),
        _ => Err(format!("{what} 必须是 JSON 对象")),
    }
}

fn obj_get<'a>(obj: &'a [(String, J)], key: &str) -> Option<&'a J> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn obj_str<'a>(obj: &'a [(String, J)], key: &str) -> Option<&'a str> {
    match obj_get(obj, key) {
        Some(J::Str(s)) => Some(s),
        _ => None,
    }
}

fn require_str(obj: &[(String, J)], key: &str) -> Result<String, String> {
    obj_str(obj, key)
        .map(|s| s.to_string())
        .ok_or_else(|| format!("缺少字符串字段 {key}"))
}

fn optional_bool(obj: &[(String, J)], key: &str, default: bool) -> bool {
    json_bool_or(obj, key, default)
}

fn optional_int(obj: &[(String, J)], key: &str) -> Option<i64> {
    json_int_or(obj, key)
}

// ── 文件列表（UI 用）───────────────────────────────────────────────────────

fn collect_doc_files(
    dir: &Path,
    guest_dir: &str,
    label: &str,
    depth: usize,
    out: &mut Vec<(String, String, String, i64, i64)>,
    seen: &mut HashSet<PathBuf>,
) {
    if out.len() >= MAX_LIST_FILES || depth > MAX_LIST_DEPTH {
        return;
    }
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        if out.len() >= MAX_LIST_FILES {
            break;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        if matches!(
            name_str.as_ref(),
            "node_modules" | "target" | "build" | "dist" | "__pycache__" | ".git"
        ) {
            continue;
        }
        let path = entry.path();
        let md = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if md.file_type().is_symlink() {
            continue;
        }
        if md.is_dir() {
            let next_guest = if guest_dir.is_empty() {
                name_str.to_string()
            } else {
                format!("{}/{}", guest_dir.trim_end_matches('/'), name_str)
            };
            collect_doc_files(&path, &next_guest, label, depth + 1, out, seen);
        } else if md.is_file() && is_supported_doc_path(&path) {
            let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !seen.insert(canon) {
                continue;
            }
            let guest = if guest_dir.is_empty() {
                name_str.to_string()
            } else {
                format!("{}/{}", guest_dir.trim_end_matches('/'), name_str)
            };
            let mtime_ms = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            out.push((
                path.to_string_lossy().to_string(),
                guest,
                name_str.to_string(),
                md.len() as i64,
                mtime_ms,
            ));
            // 这里用 label 作为首列附带的排序/展示信息由调用方拼接；为了简单，label 暂存在 seen 外不可见。
            let _ = label;
        }
    }
}

fn list_host_docs(roots_json: &str) -> Result<String, String> {
    let roots = parse_obj(roots_json, "roots")?;
    let arr = match obj_get(&roots, "roots") {
        Some(J::Arr(a)) => a,
        _ => return Err("roots 缺少 roots 数组".to_string()),
    };
    if arr.len() > 12 {
        return Err("roots 过多".to_string());
    }
    let mut rows: Vec<(String, String, String, i64, i64, String)> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for root in arr {
        let J::Obj(fields) = root else {
            continue;
        };
        let Some(host) = obj_str(fields, "host") else {
            continue;
        };
        let label = obj_str(fields, "label").unwrap_or("文档").to_string();
        let guest = obj_str(fields, "guest").unwrap_or("").to_string();
        let root_path = PathBuf::from(host);
        if !root_path.is_absolute() {
            continue;
        }
        let mut items = Vec::new();
        collect_doc_files(
            &root_path,
            &guest,
            &label,
            0,
            &mut items,
            &mut seen,
        );
        for (host, guest, name, size, mtime) in items {
            rows.push((host, guest, name, size, mtime, label.clone()));
        }
    }
    rows.sort_by(|a, b| b.4.cmp(&a.4).then_with(|| a.2.cmp(&b.2)));
    let items: Vec<String> = rows
        .into_iter()
        .map(|(host, guest, name, size, mtime, label)| {
            format!(
                "{{\"host\":{},\"guest\":{},\"name\":{},\"size\":{},\"mtimeMs\":{},\"label\":{}}}",
                jstr(&host),
                jstr(&guest),
                jstr(&name),
                size,
                mtime,
                jstr(&label)
            )
        })
        .collect();
    Ok(format!(
        "{{\"ok\":true,\"status\":\"ok\",\"count\":{},\"files\":[{}]}}",
        items.len(),
        items.join(",")
    ))
}

// ── ops::dispatch 入口 ─────────────────────────────────────────────────────

pub fn dispatch(op: &str, a: Option<&str>, b: Option<&str>) -> Option<Result<String, String>> {
    if !op.starts_with("doc.") {
        return None;
    }
    let res = (|| -> Result<String, String> {
        match op {
        "doc.open" => {
            let path = a.unwrap_or("");
            let page = b
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(0);
            open_host_doc(path, page)
        }
        "doc.create" => create_doc(),
        "doc.close" => close_doc(a.unwrap_or("")),
        "doc.page" => {
            let id = a.unwrap_or("");
            let page = b
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(0);
            with_doc(id, |d| d.page_json(page))
        }
        "doc.patch" => {
            let id = a.unwrap_or("");
            let fields = parse_obj(b.unwrap_or("{}"), "patch 参数")?;
            let rev = optional_int(&fields, "rev")
                .ok_or_else(|| "缺少 rev".to_string())?
                .max(0) as u64;
            let start = optional_int(&fields, "start")
                .ok_or_else(|| "缺少 start".to_string())?
                .max(0) as usize;
            let end = optional_int(&fields, "end")
                .ok_or_else(|| "缺少 end".to_string())?
                .max(0) as usize;
            let text = obj_str(&fields, "text").unwrap_or("").to_string();
            with_doc(id, |d| d.apply_patch(rev, start, end, &text))
        }
        "doc.save" => {
            let id = a.unwrap_or("");
            let force = matches!(b, Some("1") | Some("true"));
            with_doc(id, |d| d.save_json(force))
        }
        "doc.save_as" => {
            let id = a.unwrap_or("");
            let fields = parse_obj(b.unwrap_or("{}"), "save_as 参数")?;
            let path = require_str(&fields, "path")?;
            let overwrite = optional_bool(&fields, "overwrite", false);
            let target = canonical_for_save(Path::new(&path))?;
            with_doc(id, |d| d.save_as_json(&target, overwrite))
        }
        "doc.reload" => {
            let id = a.unwrap_or("");
            with_doc(id, |d| d.reload_json())
        }
        "doc.check" => {
            let id = a.unwrap_or("");
            with_doc(id, |d| d.check_json())
        }
        "doc.search" => {
            let id = a.unwrap_or("");
            let fields = parse_obj(b.unwrap_or("{}"), "search 参数")?;
            let query = require_str(&fields, "query")?;
            let case_sensitive = optional_bool(&fields, "caseSensitive", true);
            let max = optional_int(&fields, "max").unwrap_or(100).clamp(1, MAX_SEARCH_MATCHES as i64) as usize;
            let from = optional_int(&fields, "fromByte").unwrap_or(0).max(0) as usize;
            with_doc(id, |d| d.search_json(&query, case_sensitive, max, from))
        }
        "doc.replace_one" => {
            let id = a.unwrap_or("");
            let fields = parse_obj(b.unwrap_or("{}"), "replace_one 参数")?;
            let query = require_str(&fields, "query")?;
            let replacement = require_str(&fields, "replacement")?;
            let case_sensitive = optional_bool(&fields, "caseSensitive", true);
            let from = optional_int(&fields, "fromByte").unwrap_or(0).max(0) as usize;
            with_doc(id, |d| d.replace_first_json(&query, &replacement, case_sensitive, from))
        }
        "doc.replace_all" => {
            let id = a.unwrap_or("");
            let fields = parse_obj(b.unwrap_or("{}"), "replace_all 参数")?;
            let query = require_str(&fields, "query")?;
            let replacement = require_str(&fields, "replacement")?;
            let case_sensitive = optional_bool(&fields, "caseSensitive", true);
            with_doc(id, |d| d.replace_all_json(&query, &replacement, case_sensitive))
        }
        "doc.list_host" => list_host_docs(a.unwrap_or("{}")),
        "doc.take_open_request" => take_pending_open(),
        "doc.bridge_start" => bridge_start(a.unwrap_or("{}")),
        "doc.bridge_stop" => bridge_stop(),
        "doc.bridge_status" => bridge_status(),
        _ => Err(format!("未知文档操作：{op}")),
        }
    })();
    Some(res)
}

fn take_pending_open() -> Result<String, String> {
    let mut reg = lock_registry();
    match reg.pending_open.take() {
        Some(p) => Ok(format!(
            "{{\"ok\":true,\"pending\":true,\"hostPath\":{},\"guestPath\":{},\"pageIndex\":{}}}",
            jstr(&p.host_path.to_string_lossy()),
            jstr(&p.guest_path),
            p.page_index
        )),
        None => Ok("{\"ok\":true,\"pending\":false}".to_string()),
    }
}

// ── UDS 文档桥（Unix / Android）─────────────────────────────────────────────

struct BridgeConfig {
    env: GuestEnv,
    roots: Vec<PathBuf>,
    uid: u32,
    socket: PathBuf,
}

struct BridgeHandle {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
    socket: PathBuf,
}

fn bridge_slot() -> &'static Mutex<Option<BridgeHandle>> {
    static SLOT: OnceLock<Mutex<Option<BridgeHandle>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn bridge_status() -> Result<String, String> {
    let guard = bridge_slot().lock().unwrap_or_else(|p| p.into_inner());
    match guard.as_ref() {
        Some(h) => Ok(format!(
            "{{\"ok\":true,\"running\":true,\"socket\":{}}}",
            jstr(&h.socket.to_string_lossy())
        )),
        None => Ok("{\"ok\":true,\"running\":false}".to_string()),
    }
}

fn stop_bridge_locked(slot: &mut Option<BridgeHandle>) {
    if let Some(mut h) = slot.take() {
        h.stop.store(true, Ordering::SeqCst);
        if let Some(join) = h.join.take() {
            let _ = join.join();
        }
        let _ = fs::remove_file(&h.socket);
    }
}

fn bridge_stop() -> Result<String, String> {
    let mut guard = bridge_slot().lock().unwrap_or_else(|p| p.into_inner());
    stop_bridge_locked(&mut guard);
    Ok("{\"ok\":true,\"status\":\"stopped\"}".to_string())
}

#[cfg(not(unix))]
fn bridge_start(_config_json: &str) -> Result<String, String> {
    Err("当前平台不支持 Unix Domain Socket 文档桥".to_string())
}

#[cfg(not(unix))]
fn take_pending_open_unused() {}

#[cfg(unix)]
mod unix_bridge {
    use super::*;
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};

    fn normalize_root(p: &Path) -> PathBuf {
        fs::canonicalize(p).unwrap_or_else(|_| {
            let mut out = PathBuf::new();
            for c in p.components() {
                match c {
                    std::path::Component::ParentDir => {
                        out.pop();
                    }
                    std::path::Component::CurDir => {}
                    other => out.push(other.as_os_str()),
                }
            }
            out
        })
    }

    fn build_config(config_json: &str) -> Result<BridgeConfig, String> {
        let fields = parse_obj(config_json, "bridge_start 参数")?;
        let uid_i = optional_int(&fields, "uid").ok_or_else(|| "缺少 uid".to_string())?;
        if uid_i <= 0 || uid_i > i32::MAX as i64 {
            return Err("uid 非法".to_string());
        }
        let home = require_str(&fields, "home")?;
        let rootfs = obj_str(&fields, "rootfs").unwrap_or("").to_string();
        let workspace = obj_str(&fields, "workspace").map(|s| s.to_string());
        let store = obj_str(&fields, "store").map(|s| s.to_string());
        let shared = optional_bool(&fields, "shared", false);

        let home_path = PathBuf::from(&home);
        if !home_path.is_absolute() {
            return Err("home 必须是绝对路径".to_string());
        }
        let zd_dir = home_path.join(".zhengdao");
        fs::create_dir_all(&zd_dir).map_err(|e| format!("创建 .zhengdao 目录失败：{e}"))?;
        fs::set_permissions(&zd_dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("设置 .zhengdao 权限失败：{e}"))?;

        let env = GuestEnv::new(
            &rootfs,
            &home,
            workspace.as_deref(),
            store.as_deref(),
            shared,
        );

        let mut roots: Vec<PathBuf> = Vec::new();
        let private_root = normalize_root(&env.home.join(".zhengdao"));
        roots.push(private_root);
        if let Some(ws) = &env.workspace {
            let r = normalize_root(ws);
            if !roots.contains(&r) {
                roots.push(r);
            }
        }
        if shared {
            // 共享存储整盘可读：文档页签在 App 内直接浏览 /sdcard（宿主即
            // /storage/emulated/0），不再依赖系统文件选择器（SAF）。仍只允许
            // .txt / .md 普通文件，且路径必须通过白名单与软链解析。
            for shared_doc_root in [
                PathBuf::from("/storage/emulated/0"),
                PathBuf::from("/storage/emulated/0/Download/证道"),
            ] {
                let r = normalize_root(&shared_doc_root);
                if !roots.contains(&r) {
                    roots.push(r);
                }
            }
        }
        let socket = zd_dir.join("zd.sock");
        Ok(BridgeConfig {
            env,
            roots,
            uid: uid_i as u32,
            socket,
        })
    }

    pub(super) fn path_under_roots(canon: &Path, roots: &[PathBuf]) -> bool {
        roots.iter().any(|r| canon == r || canon.starts_with(r))
    }

    /// guest 路径 → 规范化宿主路径，并强制落在白名单根目录内。
    fn resolve_allowed(cfg: &BridgeConfig, input: &str) -> Result<(String, PathBuf), String> {
        let (guest_norm, host) = resolve_guest_host(&cfg.env, input)?;
        if !is_supported_doc_path(&host) {
            return Err("只支持 .txt / .md 文档".to_string());
        }
        let canon = if host.exists() {
            fs::canonicalize(&host).map_err(|e| format!("解析路径失败：{e}"))?
        } else {
            canonical_for_save(&host)?
        };
        if !path_under_roots(&canon, &cfg.roots) {
            return Err(format!(
                "路径不在允许的文档目录内（仅允许 /sdcard、/workspace、/root/.zhengdao）：{guest_norm}"
            ));
        }
        Ok((guest_norm, canon))
    }

    fn resolve_existing_doc(cfg: &BridgeConfig, input: &str) -> Result<(String, PathBuf), String> {
        let (guest, canon) = resolve_allowed(cfg, input)?;
        let md = fs::metadata(&canon).map_err(|e| format!("文档不存在或不可读：{e}"))?;
        if !md.is_file() {
            return Err("目标不是普通文件".to_string());
        }
        if md.len() as usize > MAX_DOC_BYTES {
            return Err(format!(
                "文档过大（{} 字节，上限 {} MB）",
                md.len(),
                MAX_DOC_BYTES / (1024 * 1024)
            ));
        }
        Ok((guest, canon))
    }

    fn list_root_files(
        dir: &Path,
        guest_dir: &str,
        depth: usize,
        out: &mut Vec<(String, String, String, i64, i64)>,
        seen: &mut HashSet<PathBuf>,
    ) {
        if out.len() >= MAX_LIST_FILES || depth > MAX_LIST_DEPTH {
            return;
        }
        let rd = match fs::read_dir(dir) {
            Ok(r) => r,
            Err(_) => return,
        };
        for entry in rd.flatten() {
            if out.len() >= MAX_LIST_FILES {
                break;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with('.') {
                continue;
            }
            if matches!(
                name_str.as_ref(),
                "node_modules" | "target" | "build" | "dist" | "__pycache__"
            ) {
                continue;
            }
            let path = entry.path();
            let md = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if md.file_type().is_symlink() {
                continue;
            }
            if md.is_dir() {
                let next_guest = if guest_dir.is_empty() {
                    name_str.to_string()
                } else {
                    format!("{}/{}", guest_dir.trim_end_matches('/'), name_str)
                };
                list_root_files(&path, &next_guest, depth + 1, out, seen);
            } else if md.is_file() && is_supported_doc_path(&path) {
                let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if !seen.insert(canon) {
                    continue;
                }
                let guest = if guest_dir.is_empty() {
                    name_str.to_string()
                } else {
                    format!("{}/{}", guest_dir.trim_end_matches('/'), name_str)
                };
                let mtime_ms = md
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                out.push((
                    path.to_string_lossy().to_string(),
                    guest,
                    name_str.to_string(),
                    md.len() as i64,
                    mtime_ms,
                ));
            }
        }
    }

    fn list_root_for(cfg: &BridgeConfig, dir: Option<&str>) -> Result<Vec<(PathBuf, String)>, String> {
        if let Some(d) = dir {
            let (guest_norm, host) = resolve_guest_host(&cfg.env, d)?;
            let canon = if host.exists() {
                fs::canonicalize(&host).map_err(|e| format!("解析目录失败：{e}"))?
            } else {
                canonical_for_save(&host)?
            };
            if !path_under_roots(&canon, &cfg.roots) {
                return Err("目录不在允许的文档根目录内".to_string());
            }
            if !canon.is_dir() {
                return Err("目标不是目录".to_string());
            }
            return Ok(vec![(canon, guest_norm)]);
        }
        let mut roots: Vec<(PathBuf, String)> = Vec::new();
        let public_root = normalize_root(Path::new("/storage/emulated/0/Download/证道"));
        if path_under_roots(&public_root, &cfg.roots) && public_root.is_dir() {
            roots.push((public_root, "/sdcard/Download/证道".to_string()));
        }
        if let Some(ws) = &cfg.env.workspace {
            let r = normalize_root(ws);
            if r.is_dir() && !roots.iter().any(|(p, _)| p == &r) {
                roots.push((r, "/workspace".to_string()));
            }
        }
        let private = normalize_root(&cfg.env.home.join(".zhengdao"));
        if private.is_dir() && !roots.iter().any(|(p, _)| p == &private) {
            roots.push((private, "/root/.zhengdao".to_string()));
        }
        Ok(roots)
    }

    fn uds_list(cfg: &BridgeConfig, fields: &[(String, J)]) -> Result<String, String> {
        let dir = obj_str(fields, "dir");
        let roots = list_root_for(cfg, dir)?;
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        for (root, guest_base) in roots {
            list_root_files(&root, &guest_base, 0, &mut rows, &mut seen);
        }
        rows.sort_by(|a, b| b.4.cmp(&a.4).then_with(|| a.2.cmp(&b.2)));
        let items: Vec<String> = rows
            .into_iter()
            .map(|(host, guest, name, size, mtime)| {
                format!(
                    "{{\"path\":{},\"hostPath\":{},\"name\":{},\"size\":{},\"mtimeMs\":{}}}",
                    jstr(&guest),
                    jstr(&host),
                    jstr(&name),
                    size,
                    mtime
                )
            })
            .collect();
        Ok(format!(
            "{{\"ok\":true,\"count\":{},\"files\":[{}]}}",
            items.len(),
            items.join(",")
        ))
    }

    fn doc_or_temp<R>(
        canon: &Path,
        f: impl FnOnce(&mut DocState) -> Result<R, String>,
    ) -> Result<(bool, R), String> {
        let mut reg = lock_registry();
        if let Some(idx) = find_doc_by_path(&reg, canon) {
            let r = f(&mut reg.docs[idx])?;
            return Ok((true, r));
        }
        drop(reg);
        let (text, fp) = read_doc_file(canon)?;
        let mut temp = DocState::new("zd-temp".to_string(), Some(canon.to_path_buf()), text, Some(fp));
        let r = f(&mut temp)?;
        Ok((false, r))
    }

    fn strip_doc_id(json: &str) -> String {
        // 临时文档的 docId 不应泄露给 guest；把 `"docId":"zd-temp",` 去掉即可。
        json.replace("\"docId\":\"zd-temp\",", "")
    }

    fn remove_top_level_string_field(json: &str, key: &str) -> String {
        let needle = format!("\"{key}\":");
        let Some(pos) = json.find(&needle) else {
            return json.to_string();
        };
        let bytes = json.as_bytes();
        let mut i = pos + needle.len();
        if i >= bytes.len() || bytes[i] != b'"' {
            return json.to_string();
        }
        i += 1;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                i += 1;
                break;
            }
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        }
        let mut out = String::with_capacity(json.len());
        out.push_str(&json[..pos]);
        out.push_str(&json[i.min(bytes.len())..]);
        out
    }

    fn add_path_fields(json: String, guest: &str, host: &Path) -> String {
        // 宿主 DocState 的 page_json 已带宿主路径 `path`；对 guest 统一改写成 guest 路径，
        // 并另附 hostPath，避免同一 JSON 中出现两个同名 `path` 键。
        let mut clean = remove_top_level_string_field(&json, "path");
        if clean.ends_with('}') {
            clean.pop();
            clean.push_str(&format!(
                ",\"path\":{},\"hostPath\":{}}}",
                jstr(guest),
                jstr(&host.to_string_lossy())
            ));
        }
        clean
    }

    fn uds_read(cfg: &BridgeConfig, fields: &[(String, J)]) -> Result<String, String> {
        let input = require_str(fields, "path")?;
        let (guest, canon) = resolve_existing_doc(cfg, &input)?;
        let page = optional_int(fields, "page").unwrap_or(1).max(1) as usize - 1;
        let line = optional_int(fields, "line");
        let count = optional_int(fields, "count").unwrap_or(50).clamp(1, 500) as usize;
        let start_byte = optional_int(fields, "startByte");
        let end_byte = optional_int(fields, "endByte");
        let (_, mut out) = doc_or_temp(&canon, |d| {
            if let (Some(s), Some(e)) = (start_byte, end_byte) {
                let s = s.max(0) as usize;
                let e = e.max(0) as usize;
                if e < s || e - s > 128 * 1024 {
                    return Err("字节范围非法（单次上限 128 KiB）".to_string());
                }
                d.byte_range(s, e)
            } else if let Some(l) = line {
                let l = l.max(1) as usize;
                d.line_range(l, count)
            } else {
                d.page_json(page)
            }
        })?;
        out = strip_doc_id(&out);
        out = add_path_fields(out, &guest, &canon);
        Ok(out)
    }

    fn uds_search(cfg: &BridgeConfig, fields: &[(String, J)]) -> Result<String, String> {
        let input = require_str(fields, "path")?;
        let query = require_str(fields, "query")?;
        let case_sensitive = optional_bool(fields, "caseSensitive", true);
        let max = optional_int(fields, "max")
            .unwrap_or(100)
            .clamp(1, MAX_SEARCH_MATCHES as i64) as usize;
        let from = optional_int(fields, "fromByte").unwrap_or(0).max(0) as usize;
        let (guest, canon) = resolve_existing_doc(cfg, &input)?;
        let (_, mut out) = doc_or_temp(&canon, |d| {
            d.search_json(&query, case_sensitive, max, from)
        })?;
        out = strip_doc_id(&out);
        out = add_path_fields(out, &guest, &canon);
        Ok(out)
    }

    fn uds_replace(cfg: &BridgeConfig, fields: &[(String, J)]) -> Result<String, String> {
        let input = require_str(fields, "path")?;
        let query = require_str(fields, "query")?;
        if query.is_empty() {
            return Err("query 不能为空".to_string());
        }
        let replacement = require_str(fields, "replacement")?;
        let case_sensitive = optional_bool(fields, "caseSensitive", true);
        let all = optional_bool(fields, "all", false);
        let from = optional_int(fields, "fromByte").unwrap_or(0).max(0) as usize;
        let (guest, canon) = resolve_existing_doc(cfg, &input)?;
        let mut reg = lock_registry();
        let shared_idx = find_doc_by_path(&reg, &canon);
        if let Some(idx) = shared_idx {
            let d = &mut reg.docs[idx];
            if d.dirty {
                return Err(
                    "文档页签有未保存改动，请先在文档页签保存或关闭后再由 Agent 替换".to_string(),
                );
            }
            let check = d.check_json()?;
            if check.contains("\"changed\":true") {
                return Err("磁盘文件在文档打开后已被外部修改，请先在文档页签重新加载或保存".to_string());
            }
            let mut out = if all {
                d.replace_all_json(&query, &replacement, case_sensitive)?
            } else {
                d.replace_first_json(&query, &replacement, case_sensitive, from)?
            };
            let replaced = extract_replaced(&out);
            if replaced > 0 {
                let saved = d.save_json(false)?;
                if saved.contains("\"status\":\"conflict\"") {
                    return Err(format!(
                        "保存冲突：磁盘文件在打开后已被修改，未覆盖。{}",
                        saved
                    ));
                }
            }
            out = strip_doc_id(&out);
            out = add_path_fields(out, &guest, &canon);
            return Ok(out);
        }
        drop(reg);
        let (text, fp) = read_doc_file(&canon)?;
        let mut temp = DocState::new("zd-temp".to_string(), Some(canon.clone()), text, Some(fp));
        let mut out = if all {
            temp.replace_all_json(&query, &replacement, case_sensitive)?
        } else {
            temp.replace_first_json(&query, &replacement, case_sensitive, from)?
        };
        if extract_replaced(&out) > 0 {
            let saved = temp.save_json(false)?;
            if saved.contains("\"status\":\"conflict\"") {
                return Err(format!("保存冲突，未覆盖：{saved}"));
            }
        }
        out = strip_doc_id(&out);
        out = add_path_fields(out, &guest, &canon);
        Ok(out)
    }

    fn extract_replaced(json: &str) -> usize {
        json.split("\"replaced\":")
            .nth(1)
            .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
    }

    fn uds_open(cfg: &BridgeConfig, fields: &[(String, J)]) -> Result<String, String> {
        let input = require_str(fields, "path")?;
        let (guest, canon) = resolve_existing_doc(cfg, &input)?;
        let page = optional_int(fields, "page").unwrap_or(1).max(1) as usize - 1;
        let mut reg = lock_registry();
        reg.pending_open = Some(PendingOpen {
            host_path: canon.clone(),
            guest_path: guest.clone(),
            page_index: page,
        });
        Ok(format!(
            "{{\"ok\":true,\"status\":\"pending\",\"path\":{},\"hostPath\":{},\"pageIndex\":{}}}",
            jstr(&guest),
            jstr(&canon.to_string_lossy()),
            page
        ))
    }

    fn uds_save(cfg: &BridgeConfig, fields: &[(String, J)]) -> Result<String, String> {
        let input = require_str(fields, "path")?;
        let (guest, canon) = resolve_existing_doc(cfg, &input)?;
        let mut reg = lock_registry();
        if let Some(idx) = find_doc_by_path(&reg, &canon) {
            let d = &mut reg.docs[idx];
            if !d.dirty {
                return Ok(format!(
                    "{{\"ok\":true,\"status\":\"clean\",\"saved\":false,\"rev\":{},\"path\":{}}}",
                    d.rev,
                    jstr(&guest)
                ));
            }
            let mut out = d.save_json(false)?;
            if out.contains("\"status\":\"conflict\"") {
                return Err(format!("保存冲突：磁盘文件已被修改，未覆盖。{out}"));
            }
            out = strip_doc_id(&out);
            out = add_path_fields(out, &guest, &canon);
            return Ok(out);
        }
        drop(reg);
        let (_text, _fp) = read_doc_file(&canon)?;
        Ok(format!(
            "{{\"ok\":true,\"status\":\"clean\",\"saved\":false,\"path\":{}}}",
            jstr(&guest)
        ))
    }

    fn uds_status(cfg: &BridgeConfig, fields: &[(String, J)]) -> Result<String, String> {
        let input = require_str(fields, "path")?;
        let (guest, canon) = resolve_existing_doc(cfg, &input)?;
        let mut reg = lock_registry();
        if let Some(idx) = find_doc_by_path(&reg, &canon) {
            let d = &mut reg.docs[idx];
            let mut out = d.meta_json();
            out = strip_doc_id(&out);
            if out.ends_with('}') {
                out.pop();
                out.push_str(&format!(
                    ",\"open\":true,\"path\":{},\"hostPath\":{}}}",
                    jstr(&guest),
                    jstr(&canon.to_string_lossy())
                ));
            }
            return Ok(out);
        }
        drop(reg);
        let (text, fp) = read_doc_file(&canon)?;
        let mut temp = DocState::new("zd-temp".to_string(), Some(canon.clone()), text, Some(fp));
        let mut out = temp.meta_json();
        out = strip_doc_id(&out);
        if out.ends_with('}') {
            out.pop();
            out.push_str(&format!(
                ",\"open\":false,\"path\":{},\"hostPath\":{}}}",
                jstr(&guest),
                jstr(&canon.to_string_lossy())
            ));
        }
        Ok(out)
    }

    fn uds_dispatch(cfg: &BridgeConfig, body: &str) -> Result<String, String> {
        let fields = parse_obj(body, "请求体")?;
        let op = require_str(&fields, "op")?;
        let res = match op.as_str() {
            "list" => uds_list(cfg, &fields),
            "read" => uds_read(cfg, &fields),
            "search" => uds_search(cfg, &fields),
            "replace" => uds_replace(cfg, &fields),
            "open" => uds_open(cfg, &fields),
            "save" => uds_save(cfg, &fields),
            "status" => uds_status(cfg, &fields),
            _ => Err(format!("未知 op：{op}")),
        };
        match res {
            Ok(json) => Ok(json),
            Err(e) => Ok(format!("{{\"ok\":false,\"error\":{}}}", jstr(&e))),
        }
    }

    fn read_http_request(stream: &mut UnixStream) -> Result<String, String> {
        let mut buf: Vec<u8> = Vec::with_capacity(1024);
        let mut tmp = [0u8; 1024];
        let header_end = loop {
            if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                break pos + 4;
            }
            if buf.len() > MAX_UDS_HEADER_BYTES {
                return Err("请求头过大".to_string());
            }
            let n = stream.read(&mut tmp).map_err(|e| format!("读取请求失败：{e}"))?;
            if n == 0 {
                return Err("连接提前关闭".to_string());
            }
            buf.extend_from_slice(&tmp[..n]);
        };
        let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
        let mut lines = head.split("\r\n");
        let req_line = lines.next().unwrap_or("");
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let _path = parts.next().unwrap_or("");
        if method != "POST" {
            return Err("只支持 POST /rpc".to_string());
        }
        let mut content_length: Option<usize> = None;
        let mut expect_continue = false;
        for line in lines {
            if line.is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim().to_ascii_lowercase();
                let v = v.trim();
                if k == "content-length" {
                    content_length = v.parse::<usize>().ok();
                } else if k == "expect" && v.eq_ignore_ascii_case("100-continue") {
                    expect_continue = true;
                }
            }
        }
        let len = content_length.ok_or_else(|| "缺少 Content-Length".to_string())?;
        if len > MAX_UDS_BODY_BYTES {
            return Err("请求体过大".to_string());
        }
        if expect_continue {
            let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        }
        let mut body = buf[header_end..].to_vec();
        while body.len() < len {
            let want = (len - body.len()).min(tmp.len());
            let n = stream
                .read(&mut tmp[..want])
                .map_err(|e| format!("读取请求体失败：{e}"))?;
            if n == 0 {
                return Err("请求体不完整".to_string());
            }
            body.extend_from_slice(&tmp[..n]);
        }
        body.truncate(len);
        String::from_utf8(body).map_err(|_| "请求体不是合法 UTF-8".to_string())
    }

    fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    fn write_http_response(stream: &mut UnixStream, status: &str, body: &str) {
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
    }

    fn handle_connection(mut stream: UnixStream, cfg: Arc<BridgeConfig>) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        match crate::docpeer::peer_uid(&stream) {
            Ok(uid) if uid == cfg.uid => {}
            _ => {
                let _ = stream.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                return;
            }
        }
        let body = match read_http_request(&mut stream) {
            Ok(b) => b,
            Err(e) => {
                let json = format!("{{\"ok\":false,\"error\":{}}}", jstr(&e));
                write_http_response(&mut stream, "400 Bad Request", &json);
                return;
            }
        };
        let resp = match uds_dispatch(&cfg, &body) {
            Ok(json) => json,
            Err(e) => format!("{{\"ok\":false,\"error\":{}}}", jstr(&e)),
        };
        write_http_response(&mut stream, "200 OK", &resp);
    }

    pub(super) fn start(config_json: &str) -> Result<String, String> {
        let cfg = build_config(config_json)?;
        let socket = cfg.socket.clone();
        let mut guard = bridge_slot().lock().unwrap_or_else(|p| p.into_inner());
        // 先停旧桥并删掉旧 socket，再绑定新 socket。反过来的话，旧句柄退出时
        // `stop_bridge_locked` 会把刚绑定的同一个路径删掉，留下“线程在听、socket 不在”的死桥。
        stop_bridge_locked(&mut guard);

        match fs::symlink_metadata(&socket) {
            Ok(meta) if meta.is_dir() => return Err("zd.sock 位置被目录占用".to_string()),
            Ok(_) => {
                fs::remove_file(&socket).map_err(|e| format!("清理旧 zd.sock 失败：{e}"))?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("检查旧 zd.sock 失败：{e}")),
        }
        let listener = UnixListener::bind(&socket).map_err(|e| format!("监听 zd.sock 失败：{e}"))?;
        if let Err(e) = fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)) {
            let _ = fs::remove_file(&socket);
            return Err(format!("设置 zd.sock 权限失败：{e}"));
        }
        if let Err(e) = listener.set_nonblocking(true) {
            let _ = fs::remove_file(&socket);
            return Err(format!("设置监听非阻塞失败：{e}"));
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let cfg = Arc::new(cfg);
        let cfg_thread = cfg.clone();
        let active = Arc::new(AtomicUsize::new(0));
        let join = match std::thread::Builder::new()
            .name("zd-doc-uds".to_string())
            .spawn(move || {
                while !stop_thread.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let cur = active.fetch_add(1, Ordering::SeqCst);
                            if cur >= MAX_UDS_CONNECTIONS {
                                active.fetch_sub(1, Ordering::SeqCst);
                                drop(stream);
                                continue;
                            }
                            let conn_cfg = cfg_thread.clone();
                            let active2 = active.clone();
                            let _ = stream.set_nonblocking(false);
                            let spawned = std::thread::Builder::new()
                                .name("zd-doc-conn".to_string())
                                .spawn(move || {
                                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        handle_connection(stream, conn_cfg);
                                    }));
                                    active2.fetch_sub(1, Ordering::SeqCst);
                                });
                            if spawned.is_err() {
                                // 线程创建失败时闭包（连同 stream）已被丢弃，必须补回 active 计数，
                                // 否则极端资源不足会永久占满 MAX_UDS_CONNECTIONS。
                                active.fetch_sub(1, Ordering::SeqCst);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(40));
                        }
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(80));
                        }
                    }
                }
            }) {
            Ok(join) => join,
            Err(e) => {
                let _ = fs::remove_file(&socket);
                return Err(format!("启动 zd-doc-uds 线程失败：{e}"));
            }
        };
        *guard = Some(BridgeHandle {
            stop,
            join: Some(join),
            socket: socket.clone(),
        });
        let roots: Vec<String> = cfg
            .roots
            .iter()
            .map(|r| jstr(&r.to_string_lossy()))
            .collect();
        Ok(format!(
            "{{\"ok\":true,\"status\":\"listening\",\"socket\":{},\"roots\":[{}]}}",
            jstr(&socket.to_string_lossy()),
            roots.join(",")
        ))
    }
}

#[cfg(unix)]
fn bridge_start(config_json: &str) -> Result<String, String> {
    unix_bridge::start(config_json)
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::*;
    #[cfg(unix)]
    use super::unix_bridge::path_under_roots;
    #[cfg(unix)]
    use std::io::Read;

    #[cfg(unix)]
    fn temp_base(tag: &str) -> PathBuf {
        use std::sync::atomic::AtomicU64;
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "zd-docbridge-{tag}-{}-{n}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn http_post(socket: &Path, body: &str) -> String {
        use std::os::unix::net::UnixStream;
        let mut s = UnixStream::connect(socket).unwrap();
        let req = format!(
            "POST /rpc HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out.split("\r\n\r\n").nth(1).unwrap_or("").to_string()
    }

    #[cfg(unix)]
    #[test]
    fn uds_bridge_enforces_whitelist_and_serves_doc_ops() {
        let base = temp_base("uds");
        let home = base.join("home");
        let ws = base.join("workspace");
        fs::create_dir_all(home.join(".zhengdao")).unwrap();
        fs::create_dir_all(&ws).unwrap();
        fs::write(ws.join("demo.md"), "hello world\n").unwrap();
        fs::write(home.join("secret.txt"), "not allowed\n").unwrap();
        use std::os::unix::fs::MetadataExt;
        let uid = fs::metadata(&base).unwrap().uid() as i64;
        let cfg = format!(
            "{{\"uid\":{},\"rootfs\":{},\"home\":{},\"workspace\":{},\"store\":{},\"shared\":false}}",
            uid,
            jstr(&base.join("rootfs").to_string_lossy()),
            jstr(&home.to_string_lossy()),
            jstr(&ws.to_string_lossy()),
            jstr(&base.join("store").to_string_lossy()),
        );
        let started = bridge_start(&cfg).unwrap();
        assert!(started.contains("\"status\":\"listening\""), "{started}");
        let socket = home.join(".zhengdao/zd.sock");

        let list = http_post(&socket, r#"{"op":"list"}"#);
        assert!(list.contains("/workspace/demo.md"), "{list}");
        assert!(!list.contains("secret.txt"), "{list}");

        // 白名单外的 /root/secret.txt 必须被拒绝。
        let denied = http_post(&socket, r#"{"op":"read","path":"/root/secret.txt"}"#);
        assert!(denied.contains("\"ok\":false"), "{denied}");

        // 路径穿越必须被拒绝。
        let deny2 = http_post(&socket, r#"{"op":"read","path":"/workspace/../home/secret.txt"}"#);
        assert!(deny2.contains("\"ok\":false"), "{deny2}");

        let read = http_post(&socket, r#"{"op":"read","path":"/workspace/demo.md","page":1}"#);
        assert!(read.contains("hello world"), "{read}");

        let rep = http_post(
            &socket,
            r#"{"op":"replace","path":"/workspace/demo.md","query":"world","replacement":"zd","all":true}"#,
        );
        assert!(rep.contains("\"replaced\":1"), "{rep}");
        assert_eq!(fs::read_to_string(ws.join("demo.md")).unwrap(), "hello zd\n");

        let st = http_post(&socket, r#"{"op":"status","path":"/workspace/demo.md"}"#);
        assert!(st.contains("\"dirty\":false"), "{st}");

        // open 请求进 pending，供 UI 消费。
        let op = http_post(&socket, r#"{"op":"open","path":"/workspace/demo.md","page":1}"#);
        assert!(op.contains("\"status\":\"pending\""), "{op}");
        let pending = take_pending_open().unwrap();
        assert!(pending.contains("\"pending\":true"), "{pending}");
        assert!(pending.contains("demo.md"), "{pending}");

        // 重启（如共享存储授权变化）：停旧桥时必须先于新 bind，绝不能把新 socket 文件删掉。
        let restarted = bridge_start(&cfg).unwrap();
        assert!(restarted.contains("\"status\":\"listening\""), "{restarted}");
        assert!(socket.exists(), "重启后 zd.sock 必须仍然存在");
        let list_after_restart = http_post(&socket, r#"{"op":"list"}"#);
        assert!(
            list_after_restart.contains("/workspace/demo.md"),
            "重启后新监听必须可用：{list_after_restart}"
        );

        let stopped = bridge_stop().unwrap();
        assert!(stopped.contains("\"status\":\"stopped\""), "{stopped}");
        assert!(!socket.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn ui_open_and_shared_replace_keep_state_consistent() {
        let base = temp_base("shared");
        let ws = base.join("workspace");
        fs::create_dir_all(&ws).unwrap();
        let file = ws.join("shared.txt");
        fs::write(&file, "alpha\nbeta\n").unwrap();
        let opened = open_host_doc(&file.to_string_lossy(), 0).unwrap();
        assert!(opened.contains("alpha"), "{opened}");
        let id = opened
            .split("\"docId\":\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .unwrap()
            .to_string();
        let patched = with_doc(&id, |d| d.apply_patch(d.rev, 6, 10, "BETA")).unwrap();
        assert!(patched.contains("BETA"), "{patched}");
        let saved = with_doc(&id, |d| d.save_json(false)).unwrap();
        assert!(saved.contains("\"status\":\"saved\""), "{saved}");
        let check = with_doc(&id, |d| d.check_json()).unwrap();
        assert!(check.contains("\"changed\":false"), "{check}");
        let _ = close_doc(&id);
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn list_root_scan_filters_extensions_and_hidden() {
        let base = temp_base("list");
        let root = base.join("root");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.md"), "md").unwrap();
        fs::write(root.join("sub/b.txt"), "txt").unwrap();
        fs::write(root.join("c.log"), "log").unwrap();
        fs::write(root.join(".hidden.md"), "hidden").unwrap();
        let roots = format!(
            "{{\"roots\":[{{\"host\":{},\"label\":\"测试\",\"guest\":\"/workspace\"}}]}}",
            jstr(&root.to_string_lossy())
        );
        let out = list_host_docs(&roots).unwrap();
        assert!(out.contains("a.md"), "{out}");
        assert!(out.contains("/workspace/sub/b.txt"), "{out}");
        assert!(!out.contains("c.log"), "{out}");
        assert!(!out.contains(".hidden.md"), "{out}");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn shared_storage_root_covers_sdcard_documents() {
        let roots = vec![
            PathBuf::from("/storage/emulated/0"),
            PathBuf::from("/storage/emulated/0/Download/证道"),
        ];
        assert!(path_under_roots(Path::new("/storage/emulated/0/Books/a.txt"), &roots));
        assert!(path_under_roots(Path::new("/storage/emulated/0/Download/证道/b.md"), &roots));
        assert!(!path_under_roots(Path::new("/sdcard/Books/a.txt"), &roots));
        assert!(!path_under_roots(Path::new("/storage/emulated/1/a.txt"), &roots));
    }

    #[test]
    fn unused_helpers_compile_without_unix() {
        let _ = |obj: &[(String, J)]| {
            let _ = obj_get(obj, "x");
            let _ = obj_str(obj, "x");
            let _ = optional_int(obj, "x");
            let _ = optional_bool(obj, "x", false);
        };
    }
}