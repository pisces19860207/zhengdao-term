// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! P2 Agent 管理页宿主侧纯逻辑：
//! - `~/.zhengdao/installed.json` 读写（来源渠道 / 版本 / 入口 / 文件与配置清单）
//! - 按安装清单安全卸载文件（可选清配置）
//! - 直下 tar/tar.gz/tar.zst 包的校验与解包（复用 `extract::extract_pipeline`）
//!
//! 不碰 JNI，由 `ops::dispatch` 以 `agent.*` 暴露给 Kotlin 薄桥。

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(unix)]
use std::ffi::{CStr, CString};
#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;

use crate::extract::extract_pipeline;

const CHANNELS: [&str; 3] = ["apt", "direct", "script"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledRecord {
    pub channel: String,
    pub version: String,
    pub entry: String,
    pub files: Vec<String>,
    pub configs: Vec<String>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && id != "."
        && id != ".."
}

fn valid_field(s: &str) -> bool {
    if s.len() > 1024 {
        return false;
    }
    !s.chars().any(|c| c.is_control() || c == '"' || c == '\\')
}

fn forbidden_shared_dir(p: &str) -> bool {
    matches!(
        p,
        "/usr" | "/usr/bin" | "/usr/sbin" | "/usr/lib" | "/usr/lib64" | "/usr/share"
            | "/usr/local" | "/usr/local/bin" | "/usr/local/lib" | "/etc" | "/etc/alternatives"
            | "/var" | "/var/lib" | "/var/cache" | "/bin" | "/lib" | "/lib64" | "/opt" | "/opt/zhengdao"
    )
}

fn valid_guest_path(p: &str) -> bool {
    if p.is_empty() || p.len() > 1024 || !p.starts_with('/') || p == "/" {
        return false;
    }
    if p.chars().any(|c| c.is_control() || c == '"' || c == '\\') {
        return false;
    }
    if p.split('/').any(|seg| seg == ".." || seg == ".") {
        return false;
    }
    if forbidden_shared_dir(p) {
        return false;
    }
    p == "/root"
        || p.starts_with("/root/")
        || ["/usr/", "/opt/", "/etc/", "/var/", "/bin/", "/lib/"]
            .iter()
            .any(|pref| p.starts_with(pref))
}

fn record_lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}

fn write_installed_atomic(path: &Path, raw: &[u8]) -> Result<(), String> {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let dir = path.parent().ok_or_else(|| "installed.json 没有父目录".to_string())?;
    fs::create_dir_all(dir).map_err(|e| format!("创建目录失败：{e}"))?;
    let mut last = String::new();
    for _ in 0..32 {
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let tmp = dir.join(format!(
            ".installed.json.tmp.{}.{}.{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0),
            n
        ));
        let mut f = match fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                last = e.to_string();
                continue;
            }
            Err(e) => return Err(format!("写入 installed.json 失败：{e}")),
        };
        let res = std::io::Write::write_all(&mut f, raw).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = res {
            let _ = fs::remove_file(&tmp);
            return Err(format!("写入 installed.json 失败：{e}"));
        }
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("落盘 installed.json 失败：{e}"));
        }
        return Ok(());
    }
    Err(format!("无法创建 installed.json 临时文件：{last}"))
}

fn installed_path(home: &Path) -> PathBuf {
    home.join(".zhengdao").join("installed.json")
}

fn agents_object_span(text: &str) -> Option<(usize, usize)> {
    let key = text.find("\"agents\"")?;
    let after_key = &text[key + "\"agents\"".len()..];
    let colon = after_key.find(':')?;
    let bytes = text.as_bytes();
    let mut i = key + "\"agents\"".len() + colon + 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    let start = i + 1;
    let mut depth = 1i32;
    let mut in_str = false;
    let mut esc = false;
    i += 1;
    while i < bytes.len() {
        let c = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
        } else {
            match c {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((start, i));
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// 在 agents 对象中定位 `id` 对应记录的字节区间（含记录对象本身）。
fn record_span(text: &str, id: &str) -> Option<(usize, usize)> {
    let (start, end) = agents_object_span(text)?;
    let bytes = text.as_bytes();
    let mut i = start;
    let mut expect_key = true;
    let mut depth_obj = 0i32;
    let mut depth_arr = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut str_start = 0usize;
    while i < end {
        let c = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
                if expect_key && depth_obj == 0 && depth_arr == 0 {
                    let key = &text[str_start..i];
                    // 找到目标键后，下一段值对象就是该记录
                    if key == id {
                        let mut j = i + 1;
                        while j < end && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if bytes.get(j) == Some(&b':') {
                            j += 1;
                            while j < end && bytes[j].is_ascii_whitespace() {
                                j += 1;
                            }
                            if bytes.get(j) == Some(&b'{') {
                                let vstart = j;
                                let mut d = 0i32;
                                let mut s = false;
                                let mut e = false;
                                while j < end {
                                    let ch = bytes[j];
                                    if s {
                                        if e {
                                            e = false;
                                        } else if ch == b'\\' {
                                            e = true;
                                        } else if ch == b'"' {
                                            s = false;
                                        }
                                    } else {
                                        match ch {
                                            b'"' => s = true,
                                            b'{' => d += 1,
                                            b'}' => {
                                                d -= 1;
                                                if d == 0 {
                                                    return Some((vstart, j + 1));
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                    j += 1;
                                }
                            }
                        }
                        return None;
                    }
                    expect_key = false;
                }
            }
        } else {
            match c {
                b'"' => {
                    in_str = true;
                    str_start = i + 1;
                }
                b'{' => depth_obj += 1,
                b'}' => depth_obj -= 1,
                b'[' => depth_arr += 1,
                b']' => depth_arr -= 1,
                b',' => {
                    if depth_obj == 0 && depth_arr == 0 {
                        expect_key = true;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn extract_string(block: &str, key: &str) -> String {
    let needle = format!("\"{key}\"");
    let Some(pos) = block.find(&needle) else { return String::new() };
    let rest = &block[pos + needle.len()..];
    let Some(colon) = rest.find(':') else { return String::new() };
    let rest = rest[colon + 1..].trim_start();
    if !rest.starts_with('"') {
        return String::new();
    }
    let rest = &rest[1..];
    let mut out = String::new();
    let mut esc = false;
    for c in rest.chars() {
        if esc {
            out.push(match c { 'n' => '\n', 'r' => '\r', 't' => '\t', _ => c });
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == '"' {
            break;
        } else {
            out.push(c);
        }
    }
    out
}

fn extract_array(block: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let Some(pos) = block.find(&needle) else { return Vec::new() };
    let rest = &block[pos + needle.len()..];
    let Some(colon) = rest.find(':') else { return Vec::new() };
    let rest = rest[colon + 1..].trim_start();
    if !rest.starts_with('[') {
        return Vec::new();
    }
    let Some(end) = rest.find(']') else { return Vec::new() };
    let inner = &rest[1..end];
    let mut out = Vec::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        let mut esc = false;
        for d in chars.by_ref() {
            if esc {
                s.push(match d { 'n' => '\n', 'r' => '\r', 't' => '\t', _ => d });
                esc = false;
            } else if d == '\\' {
                esc = true;
            } else if d == '"' {
                break;
            } else {
                s.push(d);
            }
        }
        out.push(s);
    }
    out
}

fn parse_record(block: &str) -> InstalledRecord {
    InstalledRecord {
        channel: extract_string(block, "channel"),
        version: extract_string(block, "version"),
        entry: extract_string(block, "entry"),
        files: extract_array(block, "files"),
        configs: extract_array(block, "configs"),
    }
}

fn serialize_record(r: &InstalledRecord, installed_at: u64) -> String {
    fn arr(items: &[String]) -> String {
        let parts: Vec<String> = items
            .iter()
            .map(|s| format!("\"{}\"", crate::json::json_escape(s)))
            .collect();
        format!("[{}]", parts.join(","))
    }
    format!(
        "{{\"channel\":\"{}\",\"version\":\"{}\",\"entry\":\"{}\",\"files\":{},\"configs\":{},\"installedAt\":{}}}",
        crate::json::json_escape(&r.channel),
        crate::json::json_escape(&r.version),
        crate::json::json_escape(&r.entry),
        arr(&r.files),
        arr(&r.configs),
        installed_at,
    )
}

fn encode_lines(lines: &[String]) -> String {
    lines.join("\n")
}

fn parse_payload(payload: &str) -> Result<InstalledRecord, String> {
    let mut r = InstalledRecord::default();
    let mut section = 0u8; // 0 头部，1 files，2 configs
    for (idx, raw) in payload.lines().enumerate() {
        let line = raw.trim();
        match idx {
            0 => r.channel = line.to_string(),
            1 => r.version = line.to_string(),
            2 => r.entry = line.to_string(),
            _ => {
                if line == "--files" {
                    section = 1;
                    continue;
                }
                if line == "--configs" {
                    section = 2;
                    continue;
                }
                if line.is_empty() {
                    continue;
                }
                if section == 1 {
                    r.files.push(line.to_string());
                } else if section == 2 {
                    r.configs.push(line.to_string());
                }
            }
        }
    }
    if !CHANNELS.contains(&r.channel.as_str()) {
        return Err("channel 必须是 apt/direct/script".to_string());
    }
    if !valid_field(&r.version) || !valid_field(&r.entry) {
        return Err("版本或入口字段非法".to_string());
    }
    for p in r.files.iter().chain(r.configs.iter()) {
        if !valid_guest_path(p) {
            return Err(format!("清单路径非法：{p}"));
        }
    }
    Ok(r)
}

fn load_raw(home: &Path) -> String {
    fs::read_to_string(installed_path(home))
        .ok()
        .filter(|s| agents_object_span(s).is_some())
        .unwrap_or_else(|| "{\"schema\":1,\"agents\":{}}".to_string())
}

pub fn record_put(home: &Path, id: &str, payload: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("Agent id 非法".to_string());
    }
    let rec = parse_payload(payload)?;
    // 读改写全程串行化，避免两个并发安装互相覆盖 installed.json。
    let _guard = record_lock().lock().unwrap_or_else(|p| p.into_inner());
    let mut raw = load_raw(home);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let obj = serialize_record(&rec, now);
    let (start, end) = match agents_object_span(&raw) {
        Some(v) => v,
        None => return Err("installed.json 结构损坏".to_string()),
    };
    if let Some((rs, re)) = record_span(&raw, id) {
        raw.replace_range(rs..re, &obj);
    } else {
        let inner = &raw[start..end];
        let trimmed = inner.trim_end();
        let sep = if trimmed.is_empty() { "" } else { "," };
        let insert = format!("{sep}\"{id}\":{obj}");
        raw.insert_str(end - (inner.len() - trimmed.len()), &insert);
    }
    let path = installed_path(home);
    write_installed_atomic(&path, raw.as_bytes())
}

pub fn record_get(home: &Path, id: &str) -> Result<String, String> {
    if !valid_id(id) {
        return Err("Agent id 非法".to_string());
    }
    let raw = load_raw(home);
    let Some((start, end)) = record_span(&raw, id) else {
        return Ok(String::new());
    };
    let rec = parse_record(&raw[start..end]);
    let mut lines = vec![rec.channel, rec.version, rec.entry, "--files".to_string()];
    lines.extend(rec.files);
    lines.push("--configs".to_string());
    lines.extend(rec.configs);
    Ok(encode_lines(&lines))
}

fn record_delete_locked(home: &Path, id: &str) -> Result<(), String> {
    let mut raw = load_raw(home);
    let Some((rs, re)) = record_span(&raw, id) else {
        return Ok(());
    };
    let mut del_start = rs;
    let bytes = raw.as_bytes();
    // 回退到该条目 key 的起始引号
    let mut j = rs;
    while j > 0 {
        if bytes[j - 1] == b'"' {
            // 找到冒号前 key；再往前找 key 起始引号
            let mut k = j - 1;
            while k > 0 && bytes[k - 1] != b'"' {
                k -= 1;
            }
            if k > 0 {
                del_start = k - 1;
            }
            break;
        }
        j -= 1;
    }
    let mut del_end = re;
    while del_end < bytes.len() && matches!(bytes[del_end], b' ' | b'\t' | b'\r' | b'\n') {
        del_end += 1;
    }
    if bytes.get(del_end) == Some(&b',') {
        del_end += 1;
        while del_end < bytes.len() && matches!(bytes[del_end], b' ' | b'\t' | b'\r' | b'\n') {
            del_end += 1;
        }
    } else if del_start > 0 {
        let mut k = del_start;
        while k > 0 && matches!(bytes[k - 1], b' ' | b'\t' | b'\r' | b'\n') {
            k -= 1;
        }
        if k > 0 && bytes[k - 1] == b',' {
            del_start = k - 1;
        }
    }
    raw.replace_range(del_start..del_end, "");
    let path = installed_path(home);
    write_installed_atomic(&path, raw.as_bytes())
}

pub fn record_delete(home: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("Agent id 非法".to_string());
    }
    let _guard = record_lock().lock().unwrap_or_else(|p| p.into_inner());
    record_delete_locked(home, id)
}

fn resolve_guest_path(home: &Path, rootfs: &Path, guest: &str) -> Result<PathBuf, String> {
    if !valid_guest_path(guest) {
        return Err(format!("清单路径非法：{guest}"));
    }
    let mut parts = guest.split('/').filter(|s| !s.is_empty());
    let first = parts.next().ok_or("空路径")?;
    let base = match first {
        "root" => home,
        "usr" | "opt" | "etc" | "var" | "bin" | "lib" => rootfs,
        _ => return Err(format!("不在可卸载目录：{guest}")),
    };
    let mut out = base.to_path_buf();
    for seg in parts {
        let p = Path::new(seg);
        if p.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(format!("路径穿越：{guest}"));
        }
        out.push(seg);
    }
    if out == home || out == rootfs || out == base {
        return Err(format!("拒绝删除根目录：{guest}"));
    }
    Ok(out)
}

#[cfg(unix)]
fn open_dir_raw_maybe_missing(path: &Path) -> Result<Option<OwnedFd>, String> {
    let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| "路径包含 NUL".to_string())?;
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ENOENT) {
            return Ok(None);
        }
        return Err(format!("打开目录失败：{e}"));
    }
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
    Ok(Some(unsafe { OwnedFd::from_raw_fd(fd) }))
}

fn open_dir_raw(path: &Path) -> Result<OwnedFd, String> {
    open_dir_raw_maybe_missing(path)?.ok_or_else(|| "打开目录失败：目录不存在".to_string())
}

/// 以 home/rootfs 目录 fd 为根逐段 O_NOFOLLOW 打开父目录。
/// `create=false` 时任意一级父目录不存在返回 `Ok(None)`（卸载语义：目标已不存在）；
/// 软链、权限、非目录等其他错误仍返回 `Err`。
#[cfg(unix)]
fn guest_parent_fd(
    home: &Path,
    rootfs: &Path,
    guest: &str,
    create: bool,
) -> Result<Option<(OwnedFd, String)>, String> {
    if !valid_guest_path(guest) {
        return Err(format!("清单路径非法：{guest}"));
    }
    let parts: Vec<&str> = guest.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return Err(format!("拒绝操作根/共享目录：{guest}"));
    }
    let base = if parts[0] == "root" {
        open_dir_raw_maybe_missing(home)?
    } else {
        open_dir_raw_maybe_missing(rootfs)?
    };
    let Some(mut cur) = base else {
        return if create {
            Err(format!("打开目录失败：根目录不存在：{guest}"))
        } else {
            Ok(None)
        };
    };
    // /root/... 已由 home fd 承接；系统路径必须保留完整相对段（如 /usr/bin/tools -> rootfs/usr/bin/tools）。
    let dirs: Vec<&str> = if parts[0] == "root" { parts[1..parts.len() - 1].to_vec() } else { parts[..parts.len() - 1].to_vec() };
    let name = parts[parts.len() - 1].to_string();
    for seg in &dirs {
        let c = CString::new(*seg).map_err(|_| "路径段包含 NUL".to_string())?;
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
        let mut fd = unsafe {
            libc::openat(
                cur.as_raw_fd(),
                c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 && create {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::ENOENT) {
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
                let r = unsafe { libc::mkdirat(cur.as_raw_fd(), c.as_ptr(), 0o755) };
                if r < 0 {
                    let me = std::io::Error::last_os_error();
                    if me.raw_os_error() != Some(libc::EEXIST) {
                        return Err(format!("创建目录失败：{me}"));
                    }
                }
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
                fd = unsafe {
                    libc::openat(
                        cur.as_raw_fd(),
                        c.as_ptr(),
                        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                    )
                };
            }
        }
        if fd < 0 {
            let e = std::io::Error::last_os_error();
            if !create && e.raw_os_error() == Some(libc::ENOENT) {
                return Ok(None);
            }
            return Err(format!("打开父目录失败（拒绝软链/穿越）：{e}"));
        }
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
        cur = unsafe { OwnedFd::from_raw_fd(fd) };
    }
    Ok(Some((cur, name)))
}

/// 只删除文件 / 软链本身，目录最多 rmdir（必须为空）；绝不递归删除共享系统目录。
#[cfg(unix)]
fn delete_guest_path(home: &Path, rootfs: &Path, guest: &str) -> Result<bool, String> {
    let Some((parent, name)) = guest_parent_fd(home, rootfs, guest, false)? else {
        // 父目录任意一级不存在，说明目标本身早已不存在；不是删除失败。
        return Ok(false);
    };
    let c = CString::new(name).map_err(|_| "文件名包含 NUL".to_string())?;
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::fstatat(parent.as_raw_fd(), c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
    if r < 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ENOENT) {
            return Ok(false);
        }
        return Err(format!("读取待卸载路径失败：{e}"));
    }
    let ft = st.st_mode & libc::S_IFMT;
    let flags = if ft == libc::S_IFDIR { libc::AT_REMOVEDIR } else { 0 };
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
    let rr = unsafe { libc::unlinkat(parent.as_raw_fd(), c.as_ptr(), flags) };
    if rr == 0 {
        Ok(true)
    } else {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ENOENT) {
            Ok(false)
        } else {
            Err(format!("删除 {guest} 失败：{e}"))
        }
    }
}

#[cfg(unix)]
fn remove_dir_entries(dir_fd: libc::c_int, depth: u32) -> Result<(), String> {
    if depth >= 64 {
        return Err("目录层级过深，已停止递归卸载".to_string());
    }
// SAFETY: dir_fd 是已打开的目录 fd；dup 成功才交给 fdopendir 并由 closedir 释放，失败分支立即返回。
    let dup = unsafe { libc::dup(dir_fd) };
    if dup < 0 {
        return Err(format!("复制目录 fd 失败：{}", std::io::Error::last_os_error()));
    }
// SAFETY: dup 为有效目录 fd 且由当前函数独占；fdopendir 失败时手动关闭 dup。
    let dirp = unsafe { libc::fdopendir(dup) };
    if dirp.is_null() {
        let e = std::io::Error::last_os_error();
// SAFETY: fdopendir 失败时仍持有 dup，关闭避免泄漏。
        unsafe { libc::close(dup) };
        return Err(format!("遍历目录失败：{e}"));
    }
    let mut names: Vec<Vec<u8>> = Vec::new();
    loop {
// SAFETY: dirp 由 fdopendir 返回且未关闭；readdir 返回的内部 dirent 在其下次调用前有效，此处立即拷贝名字字节。
        let ent = unsafe { libc::readdir(dirp) };
        if ent.is_null() {
            break;
        }
// SAFETY: readdir 返回的 d_name 为 NUL 结尾字符串，仅在本轮读取并拷贝字节。
        let bytes = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) }.to_bytes();
        if bytes == b"." || bytes == b".." {
            continue;
        }
        names.push(bytes.to_vec());
    }
// SAFETY: dirp 来自 fdopendir，只关闭一次。
    unsafe { libc::closedir(dirp) };
    for raw in names {
        let c = CString::new(raw).map_err(|_| "目录项名称包含 NUL".to_string())?;
        // SAFETY: libc::stat 为 POD，零初始化后立即由下方 fstatat 填充。
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
// SAFETY: dir_fd 与 c 均有效；以 AT_SYMLINK_NOFOLLOW 仅取 metadata，不跟随软链。
        let r = unsafe { libc::fstatat(dir_fd, c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
        if r < 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::ENOENT) {
                continue;
            }
            return Err(format!("读取待卸载目录项失败：{e}"));
        }
        let is_dir = (st.st_mode & libc::S_IFMT) == libc::S_IFDIR;
        let flags = if is_dir {
// SAFETY: 仅对已确认是真实目录的项打开，使用 O_NOFOLLOW 防止软链替换；错误码立即处理。
            let fd = unsafe {
                libc::openat(
                    dir_fd,
                    c.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            };
            if fd < 0 {
                let e = std::io::Error::last_os_error();
                if e.raw_os_error() == Some(libc::ENOENT) {
                    continue;
                }
                return Err(format!("打开待卸载子目录失败：{e}"));
            }
// SAFETY: fd 来自 openat 且此处立即转移所有权为 OwnedFd；递归结束后自动关闭。
            let owned = unsafe { OwnedFd::from_raw_fd(fd) };
            remove_dir_entries(owned.as_raw_fd(), depth + 1)?;
            libc::AT_REMOVEDIR
        } else {
            0
        };
// SAFETY: dir_fd 与 c 有效；目录使用 AT_REMOVEDIR 仅删空目录，其他项不跟随软链直接 unlink。
        let rr = unsafe { libc::unlinkat(dir_fd, c.as_ptr(), flags) };
        if rr < 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::ENOENT) {
                return Err(format!("删除目录项失败：{e}"));
            }
        }
    }
    Ok(())
}

/// `clear_config=true` 时只允许递归清理每个 Agent 自己的配置目录：
/// `/root/<name>` 或 `/root/.config/<name>`，并排除共享目录本身。
fn config_dir_recursive_allowed(guest: &str) -> bool {
    if !guest.starts_with("/root/") {
        return false;
    }
    let parts: Vec<&str> = guest.split('/').filter(|s| !s.is_empty()).collect();
    let own_shape = parts.len() == 2 || (parts.len() == 3 && parts[1] == ".config");
    if !own_shape {
        return false;
    }
    !matches!(
        parts[1],
        ".local" | ".zhengdao" | ".config" | ".cache" | ".ssh" | ".gnupg"
    )
}

/// 受控递归删除：仅供 direct 渠道的默认安装根 `/root/.zhengdao/agents/<id>` 与清单登记的配置目录使用；
/// 不跟随软链，逐层仅删除文件/软链与空目录，路径穿越由父目录逐段 O_NOFOLLOW 保证。
#[cfg(unix)]
fn delete_guest_tree(home: &Path, rootfs: &Path, guest: &str) -> Result<bool, String> {
    let Some((parent, name)) = guest_parent_fd(home, rootfs, guest, false)? else {
        return Ok(false);
    };
    let c = CString::new(name).map_err(|_| "文件名包含 NUL".to_string())?;
    // SAFETY: libc::stat 为 POD，零初始化后立即由下方 fstatat 填充。
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
// SAFETY: parent 为目录 fd，c 为无 NUL 文件名；AT_SYMLINK_NOFOLLOW 不跟随软链。
    let r = unsafe { libc::fstatat(parent.as_raw_fd(), c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
    if r < 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ENOENT) {
            return Ok(false);
        }
        return Err(format!("读取待卸载路径失败：{e}"));
    }
    if (st.st_mode & libc::S_IFMT) != libc::S_IFDIR {
// SAFETY: 已确认目标非目录（文件或软链）；unlinkat 删除自身不跟随软链。
        let rr = unsafe { libc::unlinkat(parent.as_raw_fd(), c.as_ptr(), 0) };
        if rr < 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::ENOENT) {
                return Ok(false);
            }
            return Err(format!("删除 {guest} 失败：{e}"));
        }
        return Ok(true);
    }
// SAFETY: 目标已确认为目录；O_NOFOLLOW 防止竞态被替换为软链。
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            c.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ENOENT) {
            return Ok(false);
        }
        return Err(format!("打开待卸载目录失败：{e}"));
    }
// SAFETY: fd 来自 openat 且立即包装为 OwnedFd，只在递归期间持有目录引用，防止目录被外部替换。
    let dir = unsafe { OwnedFd::from_raw_fd(fd) };
    remove_dir_entries(dir.as_raw_fd(), 0)?;
    drop(dir);
// SAFETY: parent 与 c 有效；此时目录已清空，AT_REMOVEDIR 仅能删空目录。
    let rr = unsafe { libc::unlinkat(parent.as_raw_fd(), c.as_ptr(), libc::AT_REMOVEDIR) };
    if rr == 0 {
        Ok(true)
    } else {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ENOENT) {
            Ok(false)
        } else {
            Err(format!("删除目录 {guest} 失败：{e}"))
        }
    }
}

#[cfg(not(unix))]
fn delete_guest_tree(home: &Path, rootfs: &Path, guest: &str) -> Result<bool, String> {
    let path = resolve_guest_path(home, rootfs, guest)?;
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("读取待卸载路径失败：{e}")),
    };
    if meta.is_dir() {
        fs::remove_dir_all(&path).map_err(|e| format!("删除目录 {guest} 失败：{e}"))?;
        Ok(true)
    } else {
        delete_path(&path)
    }
}

/// 为 direct 渠道创建入口软链（如 `/root/.local/bin/hermes` 指向包内 wrapper）。
/// 只创建/替换软链，拒绝覆盖普通文件或目录；父目录逐段 O_NOFOLLOW 创建。
#[cfg(unix)]
fn link_direct_entry(home: &Path, rootfs: &Path, entry: &str, target: &str) -> Result<String, String> {
    if !valid_guest_path(entry) || !valid_guest_path(target) {
        return Err(format!("入口路径非法：{entry} -> {target}"));
    }
    let Some((parent, name)) = guest_parent_fd(home, rootfs, entry, true)? else {
        return Err(format!("无法创建入口父目录：{entry}"));
    };
    let name_c = CString::new(name).map_err(|_| "入口名称包含 NUL".to_string())?;
    // SAFETY: libc::stat 为 POD，零初始化后立即由下方 fstatat 填充。
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
// SAFETY: parent 为目录 fd，name_c 为无 NUL 名称；仅查询软链自身 metadata。
    let r = unsafe { libc::fstatat(parent.as_raw_fd(), name_c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
    if r == 0 {
        if (st.st_mode & libc::S_IFMT) != libc::S_IFLNK {
            return Err(format!("入口已存在且不是软链，请先卸载旧版本：{entry}"));
        }
        let mut buf = [0u8; 4096];
// SAFETY: parent 与 name_c 有效；buf 大小足够，readlinkat 不写 NUL 并返回写入字节数。
        let n = unsafe {
            libc::readlinkat(
                parent.as_raw_fd(),
                name_c.as_ptr(),
                buf.as_mut_ptr() as *mut libc::c_char,
                buf.len(),
            )
        };
        if n >= 0 && &buf[..n as usize] == target.as_bytes() {
            return Ok(format!("入口已存在：{entry} -> {target}"));
        }
// SAFETY: 已确认是软链；unlinkat 仅删软链自身，不触碰目标。
        let ur = unsafe { libc::unlinkat(parent.as_raw_fd(), name_c.as_ptr(), 0) };
        if ur < 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::ENOENT) {
                return Err(format!("替换入口软链失败：{e}"));
            }
        }
    } else {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::ENOENT) {
            return Err(format!("检查入口路径失败：{e}"));
        }
    }
    let target_c = CString::new(target).map_err(|_| "入口目标包含 NUL".to_string())?;
// SAFETY: parent 为目录 fd，name_c/target_c 均为无 NUL C 字符串；symlinkat 只在父目录内创建软链。
    let sr = unsafe { libc::symlinkat(target_c.as_ptr(), parent.as_raw_fd(), name_c.as_ptr()) };
    if sr < 0 {
        return Err(format!("创建入口软链失败：{}", std::io::Error::last_os_error()));
    }
    Ok(format!("入口已创建：{entry} -> {target}"))
}

#[cfg(not(unix))]
fn link_direct_entry(home: &Path, rootfs: &Path, entry: &str, _target: &str) -> Result<String, String> {
    let _ = (home, rootfs, entry);
    Err("当前平台不支持创建入口软链".to_string())
}

#[cfg(unix)]
fn ensure_guest_dir_fd(home: &Path, rootfs: &Path, guest: &str) -> Result<OwnedFd, String> {
    if !valid_guest_path(guest) || guest == "/root" {
        return Err(format!("解包目标路径非法：{guest}"));
    }
    let parts: Vec<&str> = guest.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return Err("空路径".into());
    }
    let mut cur = if parts[0] == "root" {
        open_dir_raw(home)?
    } else {
        open_dir_raw(rootfs)?
    };
    let dir_parts: Vec<&str> = if parts[0] == "root" { parts[1..].to_vec() } else { parts.clone() };
    for seg in dir_parts {
        let c = CString::new(seg).map_err(|_| "路径段包含 NUL".to_string())?;
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::fstatat(cur.as_raw_fd(), c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
        if r == 0 {
            let ft = st.st_mode & libc::S_IFMT;
            if ft == libc::S_IFLNK {
                return Err(format!("解包目标路径含软链，已拒绝：{guest}"));
            }
            if ft != libc::S_IFDIR {
                return Err(format!("解包目标路径不是目录：{guest}"));
            }
        } else {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::ENOENT) {
                return Err(format!("检查解包目标失败：{e}"));
            }
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
            let r = unsafe { libc::mkdirat(cur.as_raw_fd(), c.as_ptr(), 0o755) };
            if r < 0 {
                let me = std::io::Error::last_os_error();
                if me.raw_os_error() != Some(libc::EEXIST) {
                    return Err(format!("创建解包目标失败：{me}"));
                }
            }
        }
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
        let fd = unsafe {
            libc::openat(
                cur.as_raw_fd(),
                c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(format!("打开解包目标失败（拒绝软链）：{}", std::io::Error::last_os_error()));
        }
// SAFETY: 仅对经 valid_guest_path 校验的路径与已打开的目录 fd 调用 libc syscall；CString 无 NUL、fd 由 OwnedFd 持有，错误码立即处理。
        cur = unsafe { OwnedFd::from_raw_fd(fd) };
    }
    Ok(cur)
}

fn delete_path(path: &Path) -> Result<bool, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("读取待卸载路径 {} 失败：{e}", path.display())),
    };
    let res = if meta.file_type().is_symlink() || meta.is_file() {
        fs::remove_file(path)
    } else if meta.is_dir() {
        // 目录仅允许删除空目录，避免一条记录触发递归清空共享系统目录。
        fs::remove_dir(path)
    } else {
        return Err(format!("不支持的卸载文件类型：{}", path.display()));
    };
    match res {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("删除 {} 失败：{e}", path.display())),
    }
}

/// 按 installed.json 删除记录中声明的文件；`clear_config=true` 时同时清 configs。
/// 整个卸载过程持有安装记录互斥锁；只有全部目标成功删除/确认不存在时才移除安装记录，
/// 任何实质性删除失败都返回错误并保留记录（已删部分下次重试按不存在跳过）。
pub fn uninstall(home: &Path, rootfs: &Path, id: &str, clear_config: bool) -> Result<String, String> {
    if !valid_id(id) {
        return Err("Agent id 非法".to_string());
    }
    let _guard = record_lock().lock().unwrap_or_else(|p| p.into_inner());
    let raw = load_raw(home);
    let Some((s, e)) = record_span(&raw, id) else {
        return Err("未找到该 Agent 的安装记录".to_string());
    };
    let rec = parse_record(&raw[s..e]);
    let mut removed = Vec::new();
    let mut failures = Vec::new();
    let direct_root = format!("/root/.zhengdao/agents/{id}");
    let direct_channel = rec.channel == "direct";
    let mut delete_one = |guest: &str, kind: &str| {
        let result = if (direct_channel && guest == direct_root)
            || (kind == "config" && config_dir_recursive_allowed(guest))
        {
            delete_guest_tree(home, rootfs, guest)
        } else {
            #[cfg(unix)]
            {
                delete_guest_path(home, rootfs, guest)
            }
            #[cfg(not(unix))]
            {
                resolve_guest_path(home, rootfs, guest).and_then(|p| delete_path(&p))
            }
        };
        match result {
            Ok(true) => removed.push(format!("{kind}\t{guest}")),
            Ok(false) => {}
            Err(e) => failures.push(format!("{kind}\t{guest}: {e}")),
        }
    };
    for guest in &rec.files {
        delete_one(guest, "file");
    }
    if clear_config {
        for guest in &rec.configs {
            delete_one(guest, "config");
        }
    }
    if !failures.is_empty() {
        return Err(format!(
            "卸载未完成，已保留安装记录以便重试：{}",
            failures.join("; ")
        ));
    }
    record_delete_locked(home, id)?;
    Ok(removed.join("\n"))
}

/// 读取归档头 11 字节识别 AppImage（ELF + 偏移 8 的 `AI\x01`/`AI\x02` 魔数）。
fn detect_appimage(path: &Path) -> Result<bool, String> {
    use std::io::Read;
    let mut f = fs::File::open(path).map_err(|e| format!("打开直下包失败：{e}"))?;
    let mut head = [0u8; 11];
    match f.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
        Err(e) => return Err(format!("读取直下包头部失败：{e}")),
    }
    Ok(&head[..4] == b"\x7fELF" && (&head[8..11] == b"AI\x02" || &head[8..11] == b"AI\x01"))
}

/// 校验 AppImage 位于宿主 `<home>/.zhengdao/downloads/` 且不是符号链接，返回其 guest 路径。
fn validate_appimage_host_path(home: &Path, archive: &Path) -> Result<String, String> {
    for dir in [home.join(".zhengdao"), home.join(".zhengdao/downloads")] {
        let md = fs::symlink_metadata(&dir)
            .map_err(|e| format!("直下包目录不可用：{}（{e}）", dir.display()))?;
        if md.file_type().is_symlink() || !md.is_dir() {
            return Err(format!("直下包目录类型异常：{}", dir.display()));
        }
    }
    let rel = archive
        .strip_prefix(home)
        .map_err(|_| "AppImage 直下包不在应用 home 目录内".to_string())?;
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err("AppImage 直下包路径包含非法分量".to_string());
    }
    let rel_str = rel
        .to_str()
        .ok_or_else(|| "AppImage 直下包路径不是 UTF-8".to_string())?;
    if !rel_str.starts_with(".zhengdao/downloads/") {
        return Err("AppImage 直下包不在 /root/.zhengdao/downloads/ 内".to_string());
    }
    let guest = format!("/root/{rel_str}");
    crate::guestexec::validate_appimage_guest_path(&guest)?;
    let md = fs::symlink_metadata(archive).map_err(|e| format!("AppImage 直下包不可读：{e}"))?;
    if md.file_type().is_symlink() || !md.is_file() {
        return Err("AppImage 直下包必须是普通文件（拒绝符号链接）".to_string());
    }
    Ok(guest)
}

#[cfg(not(unix))]
fn extract_appimage_direct(
    _home: &Path,
    _rootfs: &Path,
    _archive: &Path,
    _dest_guest: &str,
    _sha: &str,
    _launcher_bin: &str,
    _workspace_host: &str,
    _store_root: &str,
    _shared_storage: bool,
) -> Result<String, String> {
    Err("AppImage 直下解包仅支持 Android/Unix（需在虚径 guest 内执行 --appimage-extract）".to_string())
}

#[cfg(unix)]
fn extract_appimage_direct(
    home: &Path,
    rootfs: &Path,
    archive: &Path,
    dest_guest: &str,
    sha: &str,
    launcher_bin: &str,
    workspace_host: &str,
    store_root: &str,
    shared_storage: bool,
) -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;
    if launcher_bin.trim().is_empty() {
        return Err("AppImage 直下解包缺少虚径启动器路径".to_string());
    }
    let guest_archive = validate_appimage_host_path(home, archive)?;
    // 执行前必须完成 SHA-256 对账，绝不把未校验的下载物交给虚径启动器执行。
    let actual = crate::sha256::sha256_file_hex(archive)
        .map_err(|e| format!("直下包校验/解包失败：无法计算 SHA-256（{e}）"))?;
    if !actual.eq_ignore_ascii_case(sha) {
        return Err(format!(
            "直下包校验/解包失败：AppImage SHA-256 不匹配（actual={}），已拒绝执行",
            actual.chars().take(12).collect::<String>()
        ));
    }
    let launcher = launcher_bin.trim();
    let launcher_path = Path::new(launcher);
    let pmd = fs::symlink_metadata(launcher_path)
        .map_err(|e| format!("AppImage 直下解包找不到虚径启动器：{launcher}（{e}）"))?;
    if pmd.file_type().is_symlink() || !pmd.is_file() {
        return Err(format!("AppImage 直下解包虚径启动器不是普通文件：{launcher}"));
    }
    let fd = ensure_guest_dir_fd(home, rootfs, dest_guest)?;
    let dest = PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()));
    // AppImage 运行时需要可执行位；文件本身位于应用私有 downloads 且已经过 SHA 校验。
    let mut perm = fs::metadata(archive)
        .map_err(|e| format!("读取 AppImage 权限失败：{e}"))?
        .permissions();
    perm.set_mode(0o755);
    fs::set_permissions(archive, perm).map_err(|e| format!("设置 AppImage 可执行权限失败：{e}"))?;
    let plan = crate::guestexec::build_appimage_extract_plan(
        launcher,
        &rootfs.to_string_lossy(),
        &home.to_string_lossy(),
        workspace_host.trim(),
        store_root.trim(),
        shared_storage,
        &guest_archive,
        dest_guest,
        300_000,
    )?;
    let timeout_ms = plan.timeout_ms;
    let captured = std::sync::Arc::new(Mutex::new(String::new()));
    let captured_cb = captured.clone();
    let output = std::sync::Arc::new(move |chunk: &str| {
        if let Ok(mut guard) = captured_cb.lock() {
            if guard.len() < 8192 {
                guard.push_str(chunk);
            }
        }
    });
    let (tx, rx) = std::sync::mpsc::channel();
    crate::guestexec::spawn_exec(
        plan,
        crate::guestexec::ExecControl::new(),
        output,
        move |outcome| {
            let _ = tx.send(outcome);
        },
    )?;
    let outcome = rx
        .recv_timeout(std::time::Duration::from_millis(timeout_ms + 10_000))
        .map_err(|_| "AppImage 自解包等待结果超时".to_string())?;
    if outcome.timed_out || outcome.cancelled || outcome.code != 0 {
        let tail = captured
            .lock()
            .map(|g| g.trim().chars().rev().take(400).collect::<String>().chars().rev().collect::<String>())
            .unwrap_or_default();
        return Err(format!(
            "AppImage 自解包失败（code={}，timedOut={}，cancelled={}）：{}",
            outcome.code,
            outcome.timed_out,
            outcome.cancelled,
            tail.replace('\r', " ").replace('\n', " ")
        ));
    }
    if !dest.join("squashfs-root").is_dir() {
        return Err("AppImage 自解包结束但未生成 squashfs-root 目录".to_string());
    }
    Ok(format!("appimage 0 0 {}", dest.display()))
}

/// 直下包校验 SHA256 后解包到 guest 路径（仅允许 /root/... 与系统安装目录）。
/// 兼容旧调用（tar 直下包无需虚径启动器）；AppImage 需用 `extract_direct_with_launcher`。
pub fn extract_direct(home: &Path, rootfs: &Path, archive: &Path, dest_guest: &str, sha: &str) -> Result<String, String> {
    extract_direct_with_launcher(home, rootfs, archive, dest_guest, sha, "", "", "", false)
}

/// 直下包入口：普通 tar/tar.gz/tar.zst 走原解包流水线；AppImage 在虚径 guest 内自解包。
pub fn extract_direct_with_launcher(
    home: &Path,
    rootfs: &Path,
    archive: &Path,
    dest_guest: &str,
    sha: &str,
    launcher_bin: &str,
    workspace_host: &str,
    store_root: &str,
    shared_storage: bool,
) -> Result<String, String> {
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("sha256 格式非法".to_string());
    }
    if detect_appimage(archive)? {
        return extract_appimage_direct(
            home,
            rootfs,
            archive,
            dest_guest,
            sha,
            launcher_bin,
            workspace_host,
            store_root,
            shared_storage,
        );
    }
    #[cfg(unix)]
    let (dest, _keep_fd) = {
        let fd = ensure_guest_dir_fd(home, rootfs, dest_guest)?;
        let p = PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()));
        (p, fd)
    };
    #[cfg(not(unix))]
    let dest = {
        let dest = resolve_guest_path(home, rootfs, dest_guest)?;
        fs::create_dir_all(&dest).map_err(|e| format!("创建目标目录失败：{e}"))?;
        dest
    };
    let report = extract_pipeline(archive, &dest, Some(sha), &mut |_| {})
        .map_err(|e| format!("直下包校验/解包失败：{e}"))?;
    Ok(format!("{} {} {}", report.entries, report.bytes_written, dest.display()))
}

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    match op {
        "agent.record.get" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let id = b.filter(|s| !s.is_empty()).ok_or("id 为空")?;
            record_get(Path::new(home), id)
        })()),
        "agent.record.put" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let id = b.filter(|s| !s.is_empty()).ok_or("id 为空")?;
            let payload = c.ok_or("payload 为空")?;
            record_put(Path::new(home), id, payload).map(|_| "ok".to_string())
        })()),
        "agent.record.delete" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let id = b.filter(|s| !s.is_empty()).ok_or("id 为空")?;
            record_delete(Path::new(home), id).map(|_| "ok".to_string())
        })()),
        "agent.uninstall" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let rootfs = b.filter(|s| !s.is_empty()).ok_or("rootfs 为空")?;
            let id = c.filter(|s| !s.is_empty()).ok_or("id 为空")?;
            let clear = matches!(d, Some("1" | "true"));
            uninstall(Path::new(home), Path::new(rootfs), id, clear)
        })()),
        "agent.entry.link" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let rootfs = b.filter(|s| !s.is_empty()).ok_or("rootfs 为空")?;
            let entry = c.filter(|s| !s.is_empty()).ok_or("entry 为空")?;
            let target = d.filter(|s| !s.is_empty()).ok_or("target 为空")?;
            link_direct_entry(Path::new(home), Path::new(rootfs), entry, target)
        })()),
        "agent.extract" => Some((|| {
            let home = a.filter(|s| !s.is_empty()).ok_or("home 为空")?;
            let rootfs = b.filter(|s| !s.is_empty()).ok_or("rootfs 为空")?;
            let archive = c.filter(|s| !s.is_empty()).ok_or("archive 为空")?;
            let dest_and_sha = d.ok_or("缺少目标路径与 sha256")?;
            let mut lines = dest_and_sha.split('\n');
            let dest = lines.next().ok_or("目标路径与 sha256 格式非法")?;
            let sha = lines.next().ok_or("目标路径与 sha256 格式非法")?;
            let launcher_bin = lines.next().unwrap_or("");
            let workspace_host = lines.next().unwrap_or("");
            let store_root = lines.next().unwrap_or("");
            let shared_storage = lines.next().unwrap_or("").trim() == "1";
            extract_direct_with_launcher(
                Path::new(home),
                Path::new(rootfs),
                Path::new(archive),
                dest.trim(),
                sha.trim(),
                launcher_bin.trim(),
                workspace_host.trim(),
                store_root.trim(),
                shared_storage,
            )
        })()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("zd_agent_{name}_{n}"));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn record_roundtrip_update_and_preserve_other_ids() {
        let home = tmp("rec");
        let p1 = "script\n1.0.0\nclaude\n--files\n/root/.local/bin/claude\n--configs\n/root/.claude";
        record_put(&home, "claude-code", p1).unwrap();
        let p2 = "direct\n2.0.0\ncodex\n--files\n/root/.local/bin/codex\n--configs\n/root/.codex";
        record_put(&home, "codex", p2).unwrap();
        let got = record_get(&home, "claude-code").unwrap();
        assert!(got.contains("script\n1.0.0\nclaude"));
        assert!(got.contains("/root/.local/bin/claude"));
        assert!(got.contains("/root/.claude"));
        record_put(&home, "claude-code", "apt\n1.1.0\nclaude\n--files\n/usr/bin/claude\n--configs\n").unwrap();
        let got = record_get(&home, "claude-code").unwrap();
        assert!(got.starts_with("apt\n1.1.0\nclaude"));
        assert!(record_get(&home, "codex").unwrap().starts_with("direct\n2.0.0\ncodex"));
        record_delete(&home, "codex").unwrap();
        assert_eq!(record_get(&home, "codex").unwrap(), "");
        assert!(record_get(&home, "claude-code").unwrap().starts_with("apt"));
    }

    #[test]
    fn uninstall_only_removes_listed_paths_and_optional_configs() {
        let base = tmp("uninst");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(home.join(".claude")).unwrap();
        fs::create_dir_all(&rootfs).unwrap();
        fs::write(home.join(".local/bin/tool"), b"x").unwrap();
        fs::write(home.join(".claude/config"), b"cfg").unwrap();
        fs::write(home.join("keep.txt"), b"keep").unwrap();
        record_put(&home, "tool", "script\n1\n/root/.local/bin/tool\n--files\n/root/.local/bin/tool\n--configs\n/root/.claude").unwrap();
        let removed = uninstall(&home, &rootfs, "tool", false).unwrap();
        assert!(removed.contains("/root/.local/bin/tool"));
        #[cfg(not(windows))]
        assert!(!home.join(".local/bin/tool").exists());
        assert!(home.join(".claude/config").exists());
        assert!(home.join("keep.txt").exists());
        assert_eq!(record_get(&home, "tool").unwrap(), "");
    }

    #[test]
    fn rejects_traversal_and_missing_sha() {
        let home = tmp("bad");
        let rootfs = home.join("rootfs");
        assert!(record_put(&home, "../x", "script\n1\nx\n--files\n--configs").is_err());
        assert!(record_put(&home, "x", "script\n1\nx\n--files\n/root/../etc\n--configs").is_err());
        assert!(extract_direct(&home, &rootfs, Path::new("no"), "/root/a", "abc").is_err());
        // 共享系统目录本身不能进入安装记录，更不能作为卸载目标。
        for p in ["/usr", "/usr/bin", "/etc", "/var", "/bin", "/lib"] {
            let payload = format!("script\n1\nx\n--files\n{p}\n--configs\n");
            assert!(record_put(&home, "sysdir", &payload).is_err(), "应拒绝 {p}");
        }
    }

    #[test]
    fn uninstall_never_recursively_deletes_dirs_or_follows_parent_symlink() {
        let base = tmp("safe_uninstall");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        let outside = base.join("outside");
        fs::create_dir_all(home.join("tools")).unwrap();
        fs::create_dir_all(rootfs.join("usr/bin/tools")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(rootfs.join("usr/bin/tools/keep"), b"keep").unwrap();
        fs::write(outside.join("secret"), b"secret").unwrap();
        // 非空目录只允许 rmdir，拒绝递归清空。
        record_put(&home, "dirtool", "script\n1\nx\n--files\n/usr/bin/tools\n--configs\n").unwrap();
        let err = uninstall(&home, &rootfs, "dirtool", false).unwrap_err();
        assert!(err.contains("已保留安装记录"), "err={err}");
        assert!(rootfs.join("usr/bin/tools/keep").is_file());
        assert!(!record_get(&home, "dirtool").unwrap().is_empty(), "删除失败不得丢安装记录");
        // 清掉非空目录内容后重试成功，才移除记录。
        fs::remove_file(rootfs.join("usr/bin/tools/keep")).unwrap();
        let removed = uninstall(&home, &rootfs, "dirtool", false).unwrap();
        assert!(removed.contains("/usr/bin/tools"));
        assert_eq!(record_get(&home, "dirtool").unwrap(), "");
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            // /root/link -> 宿主 outside：卸载必须拒绝跟随中间软链。
            symlink(&outside, home.join("link")).unwrap();
            record_put(&home, "linktool", "script\n1\nx\n--files\n/root/link/secret\n--configs\n").unwrap();
            let err = uninstall(&home, &rootfs, "linktool", false);
            assert!(err.is_err(), "应拒绝经软链卸载：{err:?}");
            assert!(outside.join("secret").is_file(), "软链外目标被误删");
            assert!(!record_get(&home, "linktool").unwrap().is_empty(), "拒绝卸载也必须保留记录");
            // 解包目标含软链也必须拒绝。
            symlink(&outside, rootfs.join("usr/evil")).unwrap();
            let sha = "0".repeat(64);
            let err = extract_direct(&home, &rootfs, Path::new("missing.tar"), "/usr/evil", &sha);
            assert!(err.is_err());
            assert!(!outside.join("evil.txt").exists());
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn concurrent_record_put_and_delete_do_not_lose_updates() {
        let home = tmp("concurrent");
        let n = 16usize;
        let mut handles = Vec::new();
        for i in 0..n {
            let home = home.clone();
            handles.push(std::thread::spawn(move || {
                let id = format!("agent-{i}");
                let payload = format!("direct\n1.{i}\n{id}\n--files\n/root/.local/bin/{id}\n--configs\n");
                for _ in 0..10 {
                    record_put(&home, &id, &payload).unwrap();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let raw = fs::read_to_string(installed_path(&home)).unwrap();
        for i in 0..n {
            let id = format!("agent-{i}");
            assert!(record_get(&home, &id).unwrap().starts_with("direct\n"), "{id} 记录丢失");
        }
        // 并发删除一半，其余记录必须完整保留。
        let mut dels = Vec::new();
        for i in (0..n).step_by(2) {
            let home = home.clone();
            dels.push(std::thread::spawn(move || {
                record_delete(&home, &format!("agent-{i}")).unwrap();
            }));
        }
        for h in dels {
            h.join().unwrap();
        }
        for i in 0..n {
            let id = format!("agent-{i}");
            let got = record_get(&home, &id).unwrap();
            if i % 2 == 0 {
                assert!(got.is_empty(), "{id} 应已删除");
            } else {
                assert!(!got.is_empty(), "{id} 被并发删除误伤");
            }
        }
        assert!(raw.contains("agents"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn uninstall_partial_failure_keeps_record_and_retry_succeeds() {
        let base = tmp("partial_uninstall");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(rootfs.join("opt/tool/sub")).unwrap();
        fs::write(home.join(".local/bin/tool"), b"bin").unwrap();
        fs::write(rootfs.join("opt/tool/sub/keep"), b"busy").unwrap();
        record_put(
            &home,
            "part",
            "script\n1\nx\n--files\n/root/.local/bin/tool\n/opt/tool\n--configs\n",
        )
        .unwrap();
        let err = uninstall(&home, &rootfs, "part", false).unwrap_err();
        assert!(err.contains("/opt/tool") && err.contains("已保留安装记录"), "err={err}");
        #[cfg(not(windows))]
        assert!(!home.join(".local/bin/tool").exists(), "已删文件应保留已删状态");
        assert!(!record_get(&home, "part").unwrap().is_empty(), "部分失败不得删除记录");
        // 文件占用/目录非空解除后重试：已删文件按不存在跳过，剩余目标删掉后才删记录。
        fs::remove_file(rootfs.join("opt/tool/sub/keep")).unwrap();
        fs::remove_dir(rootfs.join("opt/tool/sub")).unwrap();
        let removed = uninstall(&home, &rootfs, "part", false).unwrap();
        assert!(removed.contains("/opt/tool"));
        assert!(!removed.contains("/root/.local/bin/tool"));
        assert_eq!(record_get(&home, "part").unwrap(), "");
    }

    #[test]
    fn uninstall_missing_file_is_not_treated_as_failure() {
        let base = tmp("missing_uninstall");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(&rootfs).unwrap();
        fs::write(home.join(".local/bin/present"), b"x").unwrap();
        record_put(
            &home,
            "already-gone",
            "script\n1\nx\n--files\n/root/.local/bin/missing\n/root/.local/bin/present\n--configs\n",
        )
        .unwrap();
        let removed = uninstall(&home, &rootfs, "already-gone", false).unwrap();
        assert!(removed.contains("/root/.local/bin/present"));
        assert_eq!(record_get(&home, "already-gone").unwrap(), "");
    }

    #[test]
    fn uninstall_serializes_against_record_put_for_other_agents() {
        let base = tmp("uninstall_race");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(&rootfs).unwrap();
        for i in 0..8 {
            let id = format!("old-{i}");
            let path = format!("/root/.local/bin/{id}");
            fs::write(home.join(".local/bin").join(&id), b"x").unwrap();
            record_put(&home, &id, &format!("script\n1\nx\n--files\n{path}\n--configs\n")).unwrap();
        }
        let h = home.clone();
        let r = rootfs.clone();
        let un = std::thread::spawn(move || {
            for i in 0..8 {
                uninstall(&h, &r, &format!("old-{i}"), false).unwrap();
            }
        });
        let h2 = home.clone();
        let puts = std::thread::spawn(move || {
            for i in 0..8 {
                let id = format!("new-{i}");
                record_put(&h2, &id, &format!("direct\n1\nx\n--files\n/root/.local/bin/{id}\n--configs\n")).unwrap();
            }
        });
        un.join().unwrap();
        puts.join().unwrap();
        for i in 0..8 {
            assert!(record_get(&home, &format!("old-{i}")).unwrap().is_empty());
            assert!(record_get(&home, &format!("new-{i}")).unwrap().starts_with("direct\n"));
        }
    }

    #[test]
    fn uninstall_missing_parent_directories_are_absent_not_failure() {
        let base = tmp("missing_parents");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&rootfs).unwrap();
        // /root/old/bin 与 /opt/agent/bin 的整条父目录链都不存在：应视为目标已不存在并清掉记录。
        record_put(
            &home,
            "gone-parents",
            "script\n1\nx\n--files\n/root/old/bin/tool\n/opt/agent/bin/tool\n--configs\n",
        )
        .unwrap();
        let removed = uninstall(&home, &rootfs, "gone-parents", true).unwrap();
        assert!(removed.is_empty(), "removed={removed}");
        assert_eq!(record_get(&home, "gone-parents").unwrap(), "");

        // 连 rootfs 根目录也已不存在时，同样按目标不存在处理。
        fs::remove_dir(&rootfs).unwrap();
        record_put(
            &home,
            "gone-rootfs",
            "script\n1\nx\n--files\n/usr/bin/tool\n--configs\n",
        )
        .unwrap();
        uninstall(&home, &rootfs, "gone-rootfs", false).unwrap();
        assert_eq!(record_get(&home, "gone-rootfs").unwrap(), "");

        // 非目录/权限类错误仍必须失败并保留记录（用普通文件挡住父目录路径触发 ENOTDIR）。
        #[cfg(unix)]
        {
            fs::create_dir_all(rootfs.join("opt")).unwrap();
            fs::write(rootfs.join("opt/blocked"), b"not-a-dir").unwrap();
            record_put(
                &home,
                "not-dir",
                "script\n1\nx\n--files\n/opt/blocked/tool\n--configs\n",
            )
            .unwrap();
            let err = uninstall(&home, &rootfs, "not-dir", false).unwrap_err();
            assert!(err.contains("已保留安装记录"), "err={err}");
            assert!(!record_get(&home, "not-dir").unwrap().is_empty());
        }
    }

    #[test]
    fn appimage_magic_detection_and_host_path_validation() {
        let home = tmp("appimg").join("home");
        let dl = home.join(".zhengdao/downloads");
        fs::create_dir_all(&dl).unwrap();
        let app = dl.join("hermes-hermes.AppImage");
        let mut bytes = b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec();
        bytes.extend_from_slice(b"fake-squashfs-payload");
        fs::write(&app, &bytes).unwrap();
        assert!(detect_appimage(&app).unwrap());
        assert_eq!(
            validate_appimage_host_path(&home, &app).unwrap(),
            "/root/.zhengdao/downloads/hermes-hermes.AppImage"
        );
        // 非 AppImage 保持原直下归档判定
        let plain = dl.join("agent.tar");
        fs::write(&plain, b"not-an-elf-archive").unwrap();
        assert!(!detect_appimage(&plain).unwrap());
        let short = dl.join("short.bin");
        fs::write(&short, b"AI").unwrap();
        assert!(!detect_appimage(&short).unwrap());
        // 不在 downloads 内的 AppImage 拒绝
        let outside = home.join("evil.AppImage");
        fs::write(&outside, &bytes).unwrap();
        assert!(validate_appimage_host_path(&home, &outside).is_err());
        // 非法的 guest 目标目录
        let sha = "0".repeat(64);
        let err = extract_direct_with_launcher(
            &home,
            &home.join("rootfs"),
            &app,
            "/root/../etc",
            &sha,
            "/bin/true",
            "",
            "",
            false,
        )
        .unwrap_err();
        assert!(err.contains("SHA-256 不匹配") || err.contains("目标安装目录非法"), "{err}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let real = home.join("real.AppImage");
            fs::write(&real, &bytes).unwrap();
            let link = dl.join("link.AppImage");
            symlink(&real, &link).unwrap();
            let err = validate_appimage_host_path(&home, &link).unwrap_err();
            assert!(err.contains("符号链接"), "{err}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn extract_direct_appimage_sha_checked_before_launcher_and_extracts_squashfs_root() {
        use std::os::unix::fs::PermissionsExt;
        let base = tmp("appimg_exec");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        let dl = home.join(".zhengdao/downloads");
        fs::create_dir_all(&dl).unwrap();
        fs::create_dir_all(rootfs.join("root")).unwrap();
        fs::create_dir_all(&rootfs).unwrap();
        let app = dl.join("hermes-hermes.AppImage");
        let mut bytes = b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec();
        bytes.extend_from_slice(b"fake-squashfs-payload");
        fs::write(&app, &bytes).unwrap();
        let sha = crate::sha256::sha256_file_hex(&app).unwrap();
        let host_dest = home.join(".zhengdao/agents/hermes");
        let make_launcher = |log: &Path, ok: bool| -> PathBuf {
            let p = base.join(format!("launcher-{}", log.file_name().unwrap().to_string_lossy()));
            let body = format!(
                "#!/bin/sh\necho ran > '{}'\nif [ \"{}\" = \"1\" ]; then mkdir -p '{}/squashfs-root' && echo AppRun > '{}/squashfs-root/AppRun'; fi\nexit 0\n",
                log.display(),
                if ok { "1" } else { "0" },
                host_dest.display(),
                host_dest.display()
            );
            fs::write(&p, body).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let ran_ok = base.join("ran-ok");
        let launcher = make_launcher(&ran_ok, true);
        let out = extract_direct_with_launcher(
            &home,
            &rootfs,
            &app,
            "/root/.zhengdao/agents/hermes",
            &sha,
            launcher.to_str().unwrap(),
            "",
            "",
            false,
        )
        .unwrap();
        assert!(out.starts_with("appimage "), "{out}");
        assert!(ran_ok.is_file(), "成功路径必须真正调用虚径启动器");
        assert!(home.join(".zhengdao/agents/hermes/squashfs-root/AppRun").is_file());
        assert_ne!(fs::metadata(&app).unwrap().permissions().mode() & 0o111, 0, "AppImage 需具备可执行位");

        // SHA 不匹配：必须在校验阶段拒绝，绝不启动启动器
        let ran_bad = base.join("ran-bad");
        let launcher_bad = make_launcher(&ran_bad, true);
        let err = extract_direct_with_launcher(
            &home,
            &rootfs,
            &app,
            "/root/.zhengdao/agents/hermes",
            &"0".repeat(64),
            launcher_bad.to_str().unwrap(),
            "",
            "",
            false,
        )
        .unwrap_err();
        assert!(err.contains("SHA-256 不匹配"), "{err}");
        assert!(!ran_bad.exists(), "未通过 SHA 校验的 AppImage 不得交给启动器执行");

        // 启动器缺失：明确失败
        let err = extract_direct_with_launcher(
            &home,
            &rootfs,
            &app,
            "/root/.zhengdao/agents/hermes",
            &sha,
            "",
            "",
            "",
            false,
        )
        .unwrap_err();
        assert!(err.contains("缺少虚径启动器"), "{err}");

        // 启动器成功退出但没有产出 squashfs-root：不能误报成功
        let ran_empty = base.join("ran-empty");
        let launcher_empty = make_launcher(&ran_empty, false);
        let err = extract_direct_with_launcher(
            &home,
            &rootfs,
            &app,
            "/root/.zhengdao/agents/empty",
            &sha,
            launcher_empty.to_str().unwrap(),
            "",
            "",
            false,
        )
        .unwrap_err();
        assert!(err.contains("未生成 squashfs-root"), "{err}");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn direct_entry_link_and_tree_uninstall_roundtrip() {
        let base = tmp("direct_link");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(home.join(".zhengdao/agents/hermes/bin")).unwrap();
        fs::create_dir_all(home.join(".zhengdao/agents/hermes/share/nested")).unwrap();
        fs::create_dir_all(&rootfs).unwrap();
        fs::write(home.join(".zhengdao/agents/hermes/bin/hermes"), b"#!/bin/sh\nexit 0\n").unwrap();
        fs::write(home.join(".zhengdao/agents/hermes/share/nested/data"), b"x").unwrap();

        let out = link_direct_entry(
            &home,
            &rootfs,
            "/root/.local/bin/hermes",
            "/root/.zhengdao/agents/hermes/bin/hermes",
        )
        .unwrap();
        assert!(out.contains("入口已创建"), "{out}");
        let link = home.join(".local/bin/hermes");
        assert_eq!(
            fs::read_link(&link).unwrap(),
            PathBuf::from("/root/.zhengdao/agents/hermes/bin/hermes")
        );
        // 幂等
        link_direct_entry(
            &home,
            &rootfs,
            "/root/.local/bin/hermes",
            "/root/.zhengdao/agents/hermes/bin/hermes",
        )
        .unwrap();

        let payload = "direct\n1.0.8\n/root/.local/bin/hermes\n--files\n/root/.local/bin/hermes\n/root/.zhengdao/agents/hermes\n--configs\n/root/.hermes";
        record_put(&home, "hermes", payload).unwrap();
        uninstall(&home, &rootfs, "hermes", false).unwrap();
        assert!(!link.exists(), "入口软链应被删除");
        assert!(!home.join(".zhengdao/agents/hermes").exists(), "direct 默认安装根应递归删除");
        assert!(record_get(&home, "hermes").unwrap_or_default().is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn direct_uninstall_clear_config_removes_nested_config_and_keeps_shared_dirs() {
        use std::os::unix::fs::symlink;
        let base = tmp("direct_clear_config");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        let outside = base.join("outside");
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(home.join(".zhengdao/agents/hermes/bin")).unwrap();
        fs::create_dir_all(home.join(".hermes/sessions/deep")).unwrap();
        fs::create_dir_all(home.join(".local/share/other")).unwrap();
        fs::create_dir_all(&rootfs).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(home.join(".zhengdao/agents/hermes/bin/hermes"), b"x").unwrap();
        fs::write(home.join(".hermes/config.yaml"), b"cfg").unwrap();
        fs::write(home.join(".hermes/sessions/deep/log"), b"log").unwrap();
        fs::write(outside.join("secret"), b"s").unwrap();
        symlink(&outside, home.join(".hermes/escape")).unwrap();
        link_direct_entry(
            &home,
            &rootfs,
            "/root/.local/bin/hermes",
            "/root/.zhengdao/agents/hermes/bin/hermes",
        )
        .unwrap();
        let payload = "direct\n1.0.8\n/root/.local/bin/hermes\n--files\n/root/.local/bin/hermes\n/root/.zhengdao/agents/hermes\n--configs\n/root/.hermes";
        record_put(&home, "hermes", payload).unwrap();
        uninstall(&home, &rootfs, "hermes", true).unwrap();
        assert!(!home.join(".hermes").exists(), "配置目录应递归清理");
        assert!(outside.join("secret").is_file(), "不得跟随配置目录内软链删除外部文件");
        assert!(record_get(&home, "hermes").unwrap_or_default().is_empty());
        // 共享目录本身不允许被当作配置目录递归清空。
        record_put(&home, "shared", "direct\n1\nx\n--files\n--configs\n/root/.local").unwrap();
        assert!(uninstall(&home, &rootfs, "shared", true).is_err());
        assert!(home.join(".local/share/other").is_dir(), "共享目录内容必须保留");
        assert!(!record_get(&home, "shared").unwrap_or_default().is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn direct_entry_link_refuses_regular_file_and_keeps_other_tree() {
        let base = tmp("direct_link_safe");
        let home = base.join("home");
        let rootfs = base.join("rootfs");
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(&rootfs).unwrap();
        fs::write(home.join(".local/bin/hermes"), b"old-wrapper").unwrap();
        let err = link_direct_entry(
            &home,
            &rootfs,
            "/root/.local/bin/hermes",
            "/root/.zhengdao/agents/hermes/bin/hermes",
        )
        .unwrap_err();
        assert!(err.contains("不是软链"), "{err}");
        assert_eq!(fs::read(home.join(".local/bin/hermes")).unwrap(), b"old-wrapper");

        // 非 direct 或非默认安装根目录不触发递归删除
        fs::create_dir_all(home.join(".zhengdao/agents/other")).unwrap();
        fs::write(home.join(".zhengdao/agents/other/keep"), b"keep").unwrap();
        let payload = "script\n1\n/root/.local/bin/hermes\n--files\n/root/.zhengdao/agents/other\n--configs\n";
        record_put(&home, "hermes", payload).unwrap();
        let err = uninstall(&home, &rootfs, "hermes", false).unwrap_err();
        assert!(err.contains("卸载未完成"), "{err}");
        assert!(home.join(".zhengdao/agents/other/keep").is_file());
        let _ = fs::remove_dir_all(&base);
    }
}
