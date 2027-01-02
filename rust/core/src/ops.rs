// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
//! 通用纯逻辑 / 文件系统操作层（2026-12 第 2 轮 Rust 化）。
//!
//! Kotlin 侧通过 `CoreNative.op(op, a, b, c, d)` 调用；每个 op 都是「值进值出」，
//! 不依赖 Android API，PC 上 `cargo test` 可直接验证。失败不 panic，JNI 层统一包成
//! `{"ok":false,"error":"..."}`。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Result<String, String> {
    if let Some(r) = crate::zdhttp::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::kb::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::prootrules::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::gitaccel::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::rootfscache::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::runtime_policy::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::runtime_launch::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::runtime_install::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::runtime_delta::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::runtime_archive::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::runtime_rootfs::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::storageaudit::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::docx::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::pure::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::rules::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::workbench::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::software::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::agentstore::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::providerstore::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::acpsession::dispatch(op, a, b, c, d) {
        return r;
    }
    if let Some(r) = crate::docbridge::dispatch(op, a, b) {
        return r;
    }
    if let Some(r) = crate::agents::dispatch(op, a, b, c, d) {
        return r;
    }
    match op {
        // ── 文件系统：删除 / 统计 / 残留扫描 ──────────────────────────────
        "fs.delete_tree_counted" => {
            let path = req(a, "path")?;
            let st = delete_tree_counted(Path::new(path));
            Ok(format!(
                "{{\"files\":{},\"dirs\":{},\"bytes\":{}}}",
                st.files, st.dirs, st.bytes
            ))
        }
        "fs.file_lengths" => {
            let path = req(a, "path")?;
            Ok(file_lengths(Path::new(path)).to_string())
        }
        "fs.stale_temps" => {
            let tmp = req(a, "tmp")?;
            let now: i64 = req(b, "now")?.parse().map_err(|_| "now 非整数".to_string())?;
            let min_age: i64 = req(c, "minAge")?
                .parse()
                .map_err(|_| "minAge 非整数".to_string())?;
            let list = stale_temp_files(Path::new(tmp), now, min_age);
            Ok(list
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "fs.clone_tree" => {
            let src = req(a, "src")?;
            let dst = req(b, "dst")?;
            clone_tree(Path::new(src), Path::new(dst)).map_err(|e| format!("克隆目录树失败: {e}"))?;
            Ok("1".to_string())
        }
        "fs.delete_relative" => {
            let root = req(a, "root")?;
            let rel = req(b, "rel")?;
            delete_relative(Path::new(root), rel).map_err(|e| format!("删除失败: {e}"))?;
            Ok("1".to_string())
        }
        "hermes.patch_gateway" => {
            let path = req(a, "path")?;
            Ok(ensure_gateway_patched(Path::new(path)).to_string())
        }
        "hermes.py314_prefix" => Ok(hermes_py314_prefix().to_string()),
        "hermes.stage_ladder" => {
            let script = req(a, "script")?;
            let wrap = req(b, "wrap")?;
            Ok(hermes_stage_ladder(script, wrap))
        }
        "hermes.uv_wrap_script" => {
            let shim = a.filter(|s| !s.is_empty()).unwrap_or(HERMES_UV_WRAPPER_SCRIPT);
            Ok(hermes_uv_wrap_script(shim))
        }
        "hermes.uv_wrapper_script" => Ok(HERMES_UV_WRAPPER_SCRIPT.to_string()),
        "hermes.repair_script" => Ok(HERMES_ENV_REPAIR_SCRIPT.to_string()),
        "cache.zzclean_script" => Ok(cache_zzclean_script()),
        "cache.guest_command" => Ok(cache_guest_command()),
        "proot.startup_script" => proot_startup_script(a.unwrap_or(""), b),
        // ── 环境自愈 ────────────────────────────────────────────────────
        "env.ensure_dns" => {
            let resolv = req(a, "resolv")?;
            let hosts = req(b, "hosts")?;
            let changed = ensure_dns_files(Path::new(resolv), Path::new(hosts))
                .map_err(|e| format!("DNS 修复失败: {e}"))?;
            Ok(if changed { "1" } else { "0" }.to_string())
        }
        "env.ensure_timezone" => {
            let root = req(a, "rootfs")?;
            let changed = ensure_timezone(Path::new(root)).map_err(|e| format!("时区修复失败: {e}"))?;
            Ok(if changed { "1" } else { "0" }.to_string())
        }
        "env.ensure_uv" => {
            let root = req(a, "rootfs")?;
            let changed = ensure_uv_config(Path::new(root)).map_err(|e| format!("uv 配置修复失败: {e}"))?;
            Ok(if changed { "1" } else { "0" }.to_string())
        }
        "env.ensure_hermes_wrappers" => {
            let home = req(a, "home")?;
            let script = b
                .filter(|s| !s.is_empty())
                .unwrap_or(HERMES_UV_WRAPPER_SCRIPT);
            let changed = ensure_hermes_uv_wrappers(Path::new(home), script)
                .map_err(|e| format!("hermes uv 包装巡检失败: {e}"))?;
            Ok(if changed { "1" } else { "0" }.to_string())
        }
        // ── 链接策略 / 扫描 ──────────────────────────────────────────────
        "link.classify" => {
            let url = req(a, "url")?;
            let trusted = b.unwrap_or("");
            Ok(classify_link(url, trusted).to_string())
        }
        "link.scheme" => Ok(scheme_of(req(a, "url")?).unwrap_or_default()),
        "link.host" => Ok(host_of(req(a, "url")?).unwrap_or_default()),
        "link.scan" => {
            let line = a.unwrap_or("");
            let mut out = String::new();
            for (s, e, u) in scan_links(line) {
                out.push_str(&format!("{s}\t{e}\t{u}\n"));
            }
            Ok(out)
        }
        // ── rootfs 标记 / 补丁元数据 / 索引解析 ─────────────────────────
        "marker.parse" => {
            let text = a.unwrap_or("");
            let d = parse_marker(text);
            Ok(marker_lines(&d))
        }
        "marker.render" => Ok(render_marker(a, b, c, d)),
        "marker.read_file" => {
            let rootfs = req(a, "rootfs")?;
            let Some(d) = read_marker_file(Path::new(rootfs)) else {
                return Ok(String::new());
            };
            Ok(marker_lines(&d))
        }
        "marker.write_file" => {
            let rootfs = req(a, "rootfs")?;
            let packed = b.unwrap_or("");
            let fields: Vec<&str> = packed.split('\n').collect();
            if fields.len() < 4 {
                return Err("marker.write_file 字段数不足".to_string());
            }
            let distro = decode_opt_hex(fields[0])?;
            let env = decode_opt_hex(fields[1])?;
            let installed_at = decode_opt_hex(fields[2])?;
            let archive_sha = decode_opt_hex(fields[3])?;
            let root = Path::new(rootfs);
            fs::create_dir_all(root).map_err(|e| format!("创建 rootfs 目录失败: {e}"))?;
            let body = render_marker(
                distro.as_deref(),
                env.as_deref(),
                installed_at.as_deref(),
                archive_sha.as_deref(),
            );
            fs::write(root.join(crate::install::MARKER_NAME), body)
                .map_err(|e| format!("写标记失败: {e}"))?;
            Ok("1".to_string())
        }
        "marker.installed_env" => {
            let rootfs = req(a, "rootfs")?;
            let Some(d) = read_marker_file(Path::new(rootfs)) else {
                return Ok(String::new());
            };
            let v = d
                .env
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .unwrap_or_default();
            Ok(v)
        }
        "marker.installed_sha" => {
            let rootfs = req(a, "rootfs")?;
            let Some(d) = read_marker_file(Path::new(rootfs)) else {
                return Ok(String::new());
            };
            let v = d
                .archive_sha256
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .unwrap_or_default();
            Ok(v)
        }
        "marker.read_last_sha" => {
            let files_dir = req(a, "filesDir")?;
            Ok(read_last_archive_sha(Path::new(files_dir)).unwrap_or_default())
        }
        "marker.remembered_sha" => {
            let files_dir = req(a, "filesDir")?;
            let dir = Path::new(files_dir);
            let from_marker = read_marker_file(&dir.join("rootfs"))
                .and_then(|d| d.archive_sha256)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
            Ok(from_marker
                .or_else(|| read_last_archive_sha(dir))
                .unwrap_or_default())
        }
        "patchinfo.parse" => {
            let text = a.unwrap_or("");
            match parse_patch_info(text) {
                None => Ok(String::new()),
                Some(p) => {
                    let mut out = String::new();
                    out.push_str(&p.base);
                    out.push('\n');
                    out.push_str(&p.new_id);
                    for del in p.deletes {
                        out.push('\n');
                        out.push_str(&del);
                    }
                    Ok(out)
                }
            }
        }
        "patchinfo.parse_deletes" => {
            let text = a.unwrap_or("");
            let lines: Vec<&str> = text.lines().collect();
            Ok(parse_deletes(&lines).join("\n"))
        }
        "rootfs_index.parse" => {
            let text = a.unwrap_or("");
            match parse_rootfs_index(text) {
                None => Ok(String::new()),
                Some(idx) => Ok(encode_rootfs_index(&idx)),
            }
        }
        // ── hermes 依赖代清理 ─────────────────────────────────────────────
        "hermes.prunable" => {
            let root = req(a, "root")?;
            let keep: i32 = req(b, "keepExtra")?
                .parse()
                .map_err(|_| "keepExtra 非整数".to_string())?;
            let list = prunable_generations(Path::new(root), keep);
            Ok(list
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "hermes.prune" => {
            let root = req(a, "root")?;
            let keep: i32 = req(b, "keepExtra")?
                .parse()
                .map_err(|_| "keepExtra 非整数".to_string())?;
            let (n, freed) = prune_generations(Path::new(root), keep);
            Ok(format!("{n}\t{freed}"))
        }
        // ── rootfs /tmp 管理（P0 第 7 项）────────────────────────────────
        "tmp.ensure" => {
            let rootfs = req(a, "rootfs")?;
            let now = opt_u64(b).unwrap_or_else(crate::tmpmanager::current_time_secs);
            let max_age = opt_u64(c);
            let max_bytes = opt_u64(d);
            let policy = crate::tmpmanager::policy_from_args(max_age, max_bytes);
            let (_, _, stats) = crate::tmpmanager::ensure_and_clean_rootfs_tmp(
                Path::new(rootfs),
                now,
                &policy,
            )?;
            Ok(crate::tmpmanager::encode_stats(&stats))
        }
        "tmp.clean" => {
            let tmp = req(a, "tmp")?;
            let now = opt_u64(b).unwrap_or_else(crate::tmpmanager::current_time_secs);
            let max_age = opt_u64(c);
            let max_bytes = opt_u64(d);
            let policy = crate::tmpmanager::policy_from_args(max_age, max_bytes);
            let stats = crate::tmpmanager::clean_tmp(Path::new(tmp), now, &policy)?;
            Ok(crate::tmpmanager::encode_stats(&stats))
        }
        "tmp.env" => Ok(crate::tmpmanager::tmp_env_entries().join("\n")),
        // ── proot 启动规则 ───────────────────────────────────────────────
        "proot.env" => {
            let tz = req(a, "tz")?;
            Ok(proot_env_entries(tz).join("\n"))
        }
        "proot.fallback_env" => {
            let files = req(a, "filesDir")?;
            let cache = req(b, "cacheDir")?;
            Ok(proot_fallback_env(files, cache).join("\n"))
        }
        // ── /proc 采样 ────────────────────────────────────────────────────
        "proc.agent_scan" => {
            let proc_root = req(a, "procRoot")?;
            let self_pid: i32 = req(b, "selfPid")?
                .parse()
                .map_err(|_| "selfPid 非整数".to_string())?;
            Ok(scan_agent_processes(Path::new(proc_root), self_pid).join("\n"))
        }
        "proc.res_sample" => {
            let proc_root = req(a, "procRoot")?;
            let uid: i32 = req(b, "uid")?.parse().map_err(|_| "uid 非整数".to_string())?;
            let self_pid: i32 = req(c, "selfPid")?
                .parse()
                .map_err(|_| "selfPid 非整数".to_string())?;
            let window_ms: i64 = req(d, "windowMs")?
                .parse()
                .map_err(|_| "windowMs 非整数".to_string())?;
            Ok(res_sample(Path::new(proc_root), uid, self_pid, window_ms)
                .map(|(rss_kb, cpu, procs)| format!("{rss_kb}\t{cpu}\t{procs}"))
                .unwrap_or_default())
        }
        _ => Err(format!("未知 op: {op}")),
    }
}

fn req<'a>(v: Option<&'a str>, what: &str) -> Result<&'a str, String> {
    v.filter(|s| !s.is_empty()).ok_or_else(|| format!("参数 {what} 为空"))
}

fn opt_u64(v: Option<&str>) -> Option<u64> {
    v.and_then(|s| s.trim().parse::<u64>().ok())
}

// ═══════════════════════════ 文件系统 ═══════════════════════════

#[derive(Default, Clone, Copy)]
struct DeleteStat {
    files: u64,
    dirs: u64,
    bytes: u64,
}

fn delete_tree_counted(root: &Path) -> DeleteStat {
    let mut st = DeleteStat::default();
    let meta = match fs::symlink_metadata(root) {
        Ok(m) => m,
        Err(_) => return st,
    };
    if meta.file_type().is_dir() {
        // 只读目录也允许删空：先补上属主写位（与 OldTreeCleaner 旧逻辑一致）。
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(m) = fs::metadata(root) {
                let mode = m.permissions().mode();
                if mode & 0o700 != 0o700 {
                    let _ = fs::set_permissions(root, fs::Permissions::from_mode(mode | 0o700));
                }
            }
        }
        if let Ok(rd) = fs::read_dir(root) {
            for entry in rd.flatten() {
                let child = entry.path();
                let child_meta = match fs::symlink_metadata(&child) {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                if child_meta.file_type().is_dir() {
                    let sub = delete_tree_counted(&child);
                    st.files += sub.files;
                    st.dirs += sub.dirs;
                    st.bytes += sub.bytes;
                } else if fs::remove_file(&child).is_ok() {
                    st.files += 1;
                    if !child_meta.file_type().is_symlink() {
                        st.bytes += child_meta.len();
                    }
                }
            }
        }
        if fs::remove_dir(root).is_ok() {
            st.dirs += 1;
        }
    } else if fs::remove_file(root).is_ok() {
        st.files += 1;
        if !meta.file_type().is_symlink() {
            st.bytes += meta.len();
        }
    }
    st
}

fn file_lengths(dir: &Path) -> u64 {
    let meta = match fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(_) => return 0,
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            total = total.saturating_add(file_lengths(&entry.path()));
        }
    }
    total
}

fn is_stale_temp_name(name: &str) -> bool {
    if name.starts_with("mat-debug-") && name.ends_with(".log") {
        return true;
    }
    if !name.starts_with('.') || !name.ends_with(".so") {
        return false;
    }
    let core = &name[1..name.len() - 3];
    let b = core.as_bytes();
    if b.len() != 25 || b[16] != b'-' {
        return false;
    }
    b[..16].iter().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
        && b[17..].iter().all(|c| c.is_ascii_digit())
}

fn stale_temp_files(tmp: &Path, now: i64, min_age_ms: i64) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let rd = match fs::read_dir(tmp) {
        Ok(r) => r,
        Err(_) => return out,
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let meta = match fs::metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_stale_temp_name(&name) {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if now - mtime >= min_age_ms {
            out.push(path);
        }
    }
    out.sort();
    out
}

// ═══════════════════════════ 目录克隆 / 相对删除 ═══════════════════════════

fn copy_mode(src: &Path, dst: &Path) {
    #[cfg(unix)]
    {
        if let Ok(meta) = fs::metadata(src) {
            let _ = fs::set_permissions(dst, meta.permissions());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (src, dst);
    }
}

pub(crate) fn clone_tree(src: &Path, dst: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(src)
        .map_err(|e| format!("读取 {} 失败: {e}", src.display()))?;
    if meta.file_type().is_symlink() {
        let target = fs::read_link(src).map_err(|e| format!("读取软链 {} 失败: {e}", src.display()))?;
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        if let Ok(dm) = fs::symlink_metadata(dst) {
            if dm.file_type().is_dir() {
                fs::remove_dir_all(dst).map_err(|e| e.to_string())?;
            } else {
                fs::remove_file(dst).map_err(|e| e.to_string())?;
            }
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, dst).map_err(|e| e.to_string())?;
        }
        #[cfg(not(unix))]
        {
            let _ = (&target, dst);
        }
        return Ok(());
    }
    if meta.is_dir() {
        if let Ok(dm) = fs::symlink_metadata(dst) {
            if !dm.is_dir() {
                fs::remove_file(dst).map_err(|e| e.to_string())?;
            }
        }
        fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        let rd = fs::read_dir(src).map_err(|e| format!("遍历 {} 失败: {e}", src.display()))?;
        for entry in rd {
            let entry = entry.map_err(|e| format!("遍历 {} 失败: {e}", src.display()))?;
            clone_tree(&entry.path(), &dst.join(entry.file_name()))?;
        }
        copy_mode(src, dst);
    } else if meta.is_file() {
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        if let Ok(dm) = fs::symlink_metadata(dst) {
            if dm.file_type().is_dir() {
                fs::remove_dir_all(dst).map_err(|e| e.to_string())?;
            } else {
                fs::remove_file(dst).map_err(|e| e.to_string())?;
            }
        }
        if fs::hard_link(src, dst).is_err() {
            fs::copy(src, dst).map_err(|e| e.to_string())?;
        }
        copy_mode(src, dst);
    }
    Ok(())
}

pub(crate) fn delete_relative(root: &Path, rel: &str) -> Result<(), String> {
    let raw = rel.trim();
    if raw.is_empty() {
        return Err("删除路径为空".into());
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err("删除路径不能是绝对路径".into());
    }
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err("删除路径不能带盘符".into());
    }
    let cleaned = normalized
        .strip_prefix("./")
        .unwrap_or(&normalized)
        .trim_end_matches('/');
    if cleaned.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return Err("删除路径含非法段".into());
    }
    let root_canon = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let target = root.join(cleaned);
    let exists = fs::symlink_metadata(&target).is_ok();
    let target_canon = if exists {
        fs::canonicalize(&target).unwrap_or_else(|_| target.clone())
    } else {
        target.clone()
    };
    let root_s = root_canon.to_string_lossy().to_string();
    let target_s = target_canon.to_string_lossy().to_string();
    if target_s == root_s || !target_s.starts_with(&format!("{root_s}{}", std::path::MAIN_SEPARATOR)) {
        // Android 使用 '/' 分隔；上面的 canonicalize 在宿主上给出本机分隔符。
        let alt = format!("{root_s}/");
        if target_s == root_s || !target_s.starts_with(&alt) {
            return Err("删除路径越界".into());
        }
    }
    if exists {
        delete_tree_counted(&target);
        if fs::symlink_metadata(&target).is_err() {
            return Ok(());
        }
        // 部分 Windows 环境（POSIX 延迟删除）下文件删除成功后目录项仍会短暂可见；
        // 以系统删除调用的结果为准，而不是立刻用 symlink_metadata 反查。
        match fs::remove_file(&target) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("删除未完成（{e}）")),
        }
    }
    Ok(())
}

// ═══════════════════════════ Hermes 安装补丁脚本 ═══════════════════════════

const GATEWAY_FAIL_TAIL: &str = "|| fail \"gateway installation failed\"";
const GATEWAY_WARN_TAIL: &str = "|| log_warn \"gateway service not installable here (no systemd inside proot); start it by hand if you need it: hermes gateway run\"";

fn ensure_gateway_patched(path: &Path) -> &'static str {
    if !path.is_file() {
        return "NO_FILE";
    }
    let before = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(_) => return "NO_FILE",
    };
    if before.contains(GATEWAY_WARN_TAIL) {
        return "ALREADY";
    }
    if !before.contains(GATEWAY_FAIL_TAIL) {
        return "ANCHOR_MISSING";
    }
    let after = before.replace(GATEWAY_FAIL_TAIL, GATEWAY_WARN_TAIL);
    if fs::write(path, after).is_ok() {
        "PATCHED"
    } else {
        "NO_FILE"
    }
}

fn hermes_py314_prefix() -> &'static str {
    "PY314=\"\"; for d in /root/.local/share/uv/python/cpython-3.14-*/bin; do [ -x \"$d/python3.14\" ] && PY314=\"$d\" && break; done; if [ -z \"$PY314\" ]; then UV_HTTP_TIMEOUT=15 UV_HTTP_CONNECT_TIMEOUT=6 UV_HTTP_RETRIES=6 UV_CONCURRENT_DOWNLOADS=4 uv python install 3.14 >/dev/null 2>&1 || true; for d in /root/.local/share/uv/python/cpython-3.14-*/bin; do [ -x \"$d/python3.14\" ] && PY314=\"$d\" && break; done; fi; if [ -n \"$PY314\" ]; then mkdir -p /root/.hermes/tools/.py314bin; ln -sf \"$PY314/python3.14\" /root/.hermes/tools/.py314bin/python3; export PATH=/root/.hermes/tools/.py314bin:$PATH; fi; "
}

fn hermes_stage_ladder(script: &str, wrap: &str) -> String {
    let mut s = String::new();
    s.push_str(&format!("__zd_wrap() {{ bash \"{wrap}\"; }}; "));
    s.push_str("__zd_tree_ok() { R=/root/.hermes/hermes-agent; ");
    s.push_str("[ -f \"$R/pm/lock.json\" ] && [ -f \"$R/pm/uv.lock\" ] && ");
    s.push_str("[ -f \"$R/uv.lock\" ] && [ -f \"$R/pyproject.toml\" ]; }; ");
    s.push_str("__zd_repair() { R=/root/.hermes/hermes-agent; [ -d \"$R/.git\" ] || return 1; ");
    s.push_str("git -C \"$R\" ls-files -d -z 2>/dev/null | xargs -0 -r git -C \"$R\" checkout --; }; ");
    s.push_str("__zd_broken() { R=/root/.hermes/hermes-agent; [ -d \"$R\" ] || return 1; ");
    s.push_str("[ -f \"$R/pm/lock.json\" ] || return 1; ");
    s.push_str("git -C \"$R\" rev-parse --verify HEAD >/dev/null 2>&1 || return 0; ");
    s.push_str("for f in \"$R\"/.git/objects/pack/pack-*.pack; do ");
    s.push_str("[ -L \"$f\" ] || continue; [ -e \"$f\" ] && continue; return 0; done; return 1; }; ");
    s.push_str("__zd_stage() { s=\"$1\"; ");
    s.push_str("if [ \"$s\" = repository ]; then ");
    s.push_str("__zd_repair; ");
    s.push_str("if __zd_broken && __zd_tree_ok; then ");
    s.push_str("echo \"[证道] 仓库对象库已损坏（proot 把硬链接降级成了悬空软链），跳过 repository 阶段、沿用盘上源码树；hermes update 暂时不可用\"; return 0; fi; fi; ");
    s.push_str("__zd_wrap; ");
    s.push_str(&format!("bash \"{script}\" --stage \"$s\" --non-interactive --no-gateway-service; rc=$?; "));
    s.push_str("if [ $rc -ne 0 ]; then ");
    s.push_str("echo \"[证道] 阶段 $s 失败（rc=$rc），重新包 uv 后重试一次…\"; ");
    s.push_str("__zd_wrap; ");
    s.push_str(&format!("bash \"{script}\" --stage \"$s\" --non-interactive --no-gateway-service; rc=$?; fi; "));
    s.push_str("if [ \"$s\" = repository ] && [ $rc -eq 0 ]; then ");
    s.push_str("__zd_repair; ");
    s.push_str("if ! __zd_tree_ok; then echo \"[证道] 仓库工作树不完整（缺 pm/uv.lock 或 uv.lock），请检查网络后重试\"; rc=1; fi; fi; ");
    s.push_str("return $rc; }; ");
    s.push_str("__zd_rc=0; ");
    s.push_str("for s in prerequisites repository venv python-deps config products complete; do ");
    s.push_str("__zd_stage \"$s\" || { __zd_rc=$?; echo \"[证道] 阶段 $s 失败，停止安装\"; break; }; ");
    s.push_str("done; ");
    s
}

pub const HERMES_ENV_REPAIR_SCRIPT: &str = include_str!("../assets/hermes_env_repair.sh");
pub const ZD_CLI_SCRIPT: &str = include_str!("../assets/zd_cli.sh");
pub const ZDCAP_SCRIPT: &str = include_str!("../assets/zdcap.sh");

pub fn zd_cli_script() -> String {
    ZD_CLI_SCRIPT.to_string()
}

pub fn zdcap_script() -> String {
    ZDCAP_SCRIPT.to_string()
}

pub(crate) fn proot_startup_script(kind: &str, arg: Option<&str>) -> Result<String, String> {
    match kind {
        "cursor" => Ok("printf '\\u001B[6 q'\n".to_string()),
        "npm_registry" => Ok(
            "export NPM_CONFIG_REGISTRY=https://registry.npmmirror.com\n".to_string(),
        ),
        "local_bin_path" => Ok("export PATH=\"/root/.local/bin:$PATH\"\n".to_string()),
        "colors" => Ok(PROOT_COLORS_SCRIPT.to_string()),
        "osc133" => Ok(PROOT_OSC133_SCRIPT.to_string()),
        "banner" => Ok(PROOT_BANNER_SCRIPT.to_string()),
        "banner_text" => {
            let notice = arg.unwrap_or("").trim();
            Ok(format!(
                "[提示] 不要执行 apt upgrade（可能损坏环境）；优先用 pip / npm 装依赖\n[网络] 安装失败时：检查代理 App 的「分应用代理」是否已勾选证道\n{}",
                if notice.is_empty() { String::new() } else { format!("[环境] {notice}\n") }
            ))
        }
        "hermes_link" => Ok("/root/.local/bin/hermes".to_string()),
        other => Err(format!("未知 proot.startup_script: {other}")),
    }
}

pub const HERMES_UV_WRAPPER_SCRIPT: &str = r#"#!/bin/sh
# zhengdao: proot 无硬链接；hermes pm 会剥 UV_* 环境变量，只能在这里注入
export UV_LINK_MODE=copy
# 手机弱网/切网：uv 默认并发 50 路下载 + 单次读超时 30s + 仅 3 次重试，
# 在移动网络下容易打满带宽或一条卡死连接拖住整个更新；这里限并发、缩短假死检测并加重试。
export UV_CONCURRENT_DOWNLOADS="${UV_CONCURRENT_DOWNLOADS:-4}"
export UV_HTTP_TIMEOUT="${UV_HTTP_TIMEOUT:-15}"
export UV_HTTP_CONNECT_TIMEOUT="${UV_HTTP_CONNECT_TIMEOUT:-6}"
export UV_HTTP_RETRIES="${UV_HTTP_RETRIES:-6}"
export TMPDIR="${TMPDIR:-/root/tmp}"
R="$(dirname "$0")/uv.real"
if [ ! -x "$R" ]; then
  if [ -x /usr/local/bin/uv ]; then exec /usr/local/bin/uv "$@"; fi
  echo "[zhengdao] uv wrapper: uv.real missing" >&2
  exit 127
fi
exec "$R" "$@"
"#;

pub const PROOT_COLORS_SCRIPT: &str = r#"# 证道终端：彩色提示符与彩色常用命令输出（App 启动时注入，按内容比对重写）
if [ "$(id -u)" = "0" ]; then
  PS1='\[\e[1;31m\]\u@\h\[\e[0m\]:\[\e[1;36m\]\w\[\e[0m\]# '
else
  PS1='\[\e[1;32m\]\u@\h\[\e[0m\]:\[\e[1;36m\]\w\[\e[0m\]$ '
fi
alias ls='ls --color=auto'
alias ll='ls -alF --color=auto'
alias la='ls -A --color=auto'
alias grep='grep --color=auto'
alias egrep='egrep --color=auto'
alias fgrep='fgrep --color=auto'
alias diff='diff --color=auto'
export GREP_COLORS='mt=01;31:fn=35:ln=32:se=36'
export CLICOLOR=1
"#;

pub const PROOT_OSC133_SCRIPT: &str = r#"# 证道终端：bash OSC 133 / FinalTerm shell integration（App 启动时注入，按内容比对重写）
# 仅提示符/命令生命周期提示，不参与安全判定；保留用户已有 PROMPT_COMMAND 与 PS1 主题。
if [ -n "${__ZD_OSC133_LOADED:-}" ]; then
  return 0 2>/dev/null || exit 0
fi
__ZD_OSC133_LOADED=1
case "$-" in
  *i*) ;;
  *) return 0 2>/dev/null || exit 0 ;;
esac
if [ -z "${BASH_VERSION:-}" ]; then
  return 0 2>/dev/null || exit 0
fi

__zd_osc133_status=0

__zd_osc133_precmd() {
  local __zd_st=$?
  __zd_osc133_status=$__zd_st
  printf '\033]133;D;%d\007\033]133;A\007' "$__zd_st"
  return "$__zd_st"
}

__zd_osc133_postcmd() {
  local __zd_major=${BASH_VERSINFO[0]:-0}
  local __zd_minor=${BASH_VERSINFO[1]:-0}
  # PS0 需要 bash 4.4+；旧版只发 A/B/D，宿主对缺少 C 的 D 会自动忽略。
  if [ "$__zd_major" -gt 4 ] || { [ "$__zd_major" -eq 4 ] && [ "$__zd_minor" -ge 4 ]; }; then
    case "${PS0-}" in
      *"133;C"*) ;;
      *) PS0='\[\e]133;C\a\]'"${PS0-}" ;;
    esac
  fi
  case "${PS1-}" in
    *"133;B"*) ;;
    *) PS1="${PS1-}\[\e]133;B\a\]" ;;
  esac
  return "${__zd_osc133_status:-0}"
}

if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
  PROMPT_COMMAND=( __zd_osc133_precmd "${PROMPT_COMMAND[@]}" __zd_osc133_postcmd )
elif [ -n "${PROMPT_COMMAND-}" ]; then
  PROMPT_COMMAND="__zd_osc133_precmd; ${PROMPT_COMMAND}; __zd_osc133_postcmd"
else
  PROMPT_COMMAND="__zd_osc133_precmd; __zd_osc133_postcmd"
fi
"#;

pub const PROOT_BANNER_SCRIPT: &str = r#"# 证道启动横幅：首个 shell 打印即删
if [ -f /tmp/.zhengdao-banner-pending ]; then
  cat /tmp/.zhengdao-banner-pending
  rm -f /tmp/.zhengdao-banner-pending
fi
"#;

pub const CACHE_TIER1_ACTIONS: [(&str, &str); 5] = [
    ("npm 缓存", "npm cache clean --force 2>/dev/null"),
    ("uv 缓存", "uv cache prune 2>/dev/null"),
    ("pip 缓存", "pip cache purge 2>/dev/null"),
    ("apt 缓存", "apt-get clean 2>/dev/null; apt-get autoclean 2>/dev/null"),
    ("Agent 升级残留", "rm -rf /root/.hermes/tools/*.tmp 2>/dev/null"),
];

pub const CACHE_GUEST_PATHS: [(&str, &str); 6] = [
    ("npm", "/root/.npm/_cacache"),
    ("uv（默认路径）", "/root/.cache/uv"),
    ("uv（hermes 重定位）", "/root/.hermes/cache/uv"),
    ("pip", "/root/.cache/pip"),
    ("apt archives", "/var/cache/apt/archives"),
    ("apt lists", "/var/lib/apt/lists"),
];

pub fn cache_guest_command() -> String {
    let mut parts: Vec<String> = Vec::new();
    for (name, cmd) in CACHE_TIER1_ACTIONS {
        parts.push(format!("echo '[清理] {name}…'"));
        parts.push(cmd.to_string());
    }
    parts.push("echo '[清理] 完成（三档白名单：tools/rootfs/home 用户数据永不清）'".to_string());
    parts.join("; ")
}

pub fn cache_zzclean_script() -> String {
    let status = CACHE_GUEST_PATHS
        .iter()
        .map(|(name, path)| {
            format!(
                "  if [ -d \"{path}\" ]; then printf '%-8s %s\\n' \"$(du -sh \"{path}\" 2>/dev/null | cut -f1)\" \"{name}\"; else printf '%-8s %s\\n' '-' \"{name}（不存在）\"; fi"
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let clean = CACHE_TIER1_ACTIONS
        .iter()
        .map(|(name, cmd)| format!("  echo \"[清理] {name}…\"\n  {cmd}"))
        .collect::<Vec<_>>()
        .join("\n");
    let body = r#"#!/bin/sh
# zhengdao zzclean —— 终端内缓存清理（由 App 在每次启动会话前写入；手改会在下次启动被覆盖）
#
# 用法：
#   zzclean            清理一档缓存（npm / uv / pip / apt 官方命令 + Agent 升级残留）
#   zzclean --status   只看占用，不删任何东西
#
# 边界（与 App「设置 → 缓存清理」同一套三档白名单）：
#   一档 = 官方 CLI 缓存，可清；
#   二档 = rootfs/tmp 里的残留，**本命令不碰**——指纹判定在 App 侧，guest 里看不到规则；
#   三档 = .hermes/tools、rootfs 系统层、home 用户数据，**永远不清**。
set -u

status() {
  echo "=== 证道缓存占用（只读，未删任何文件）==="
__STATUS__
  echo "（不含「安装包缓存」：它只存在于 App 侧，环境里没有这个路径）"
}

clean() {
  echo "=== 开始清理一档缓存 ==="
__CLEAN__
  echo "[清理] 完成（三档白名单：tools / rootfs 系统层 / home 用户数据 永不清）"
}

case "${1:-}" in
  -h|--help)   sed -n '2,/^set -u/{/^set -u/d;p}' "$0" ;;
  -s|--status) status ;;
  "")          clean ;;
  *)           echo "未知参数：$1（用 zzclean --help 看用法）"; exit 2 ;;
esac
"#;
    body.replace("__STATUS__", &status).replace("__CLEAN__", &clean)
}

fn hermes_uv_wrap_script(shim: &str) -> String {
    let mut s = String::new();
    s.push_str("#!/bin/sh\n");
    s.push_str("# zhengdao: 阶段前重新包 hermes 自带的 uv（pm 会按 pm/lock.json 的哈希把 shim 覆盖回真二进制）\n");
    s.push_str("for d in /root/.hermes/tools/uv-*; do\n");
    s.push_str("  [ -d \"$d\" ] || continue\n");
    s.push_str("  [ -x \"$d/uv\" ] || continue\n");
    s.push_str("  magic=\"$(head -c 4 \"$d/uv\" 2>/dev/null | od -An -tx1 | tr -d ' \\n')\"\n");
    s.push_str("  [ \"$magic\" = 7f454c46 ] || continue\n");
    s.push_str("  mv -f \"$d/uv\" \"$d/uv.real\" || continue\n");
    s.push_str("  cat > \"$d/uv\" <<'ZD_UV_SHIM'\n");
    s.push_str(shim);
    s.push_str("ZD_UV_SHIM\n");
    s.push_str("  chmod 755 \"$d/uv\"\n");
    s.push_str("  echo \"[证道] uv 已重新包装：$d\"\n");
    s.push_str("done\n");
    s
}

// ═══════════════════════════ 环境自愈 ═══════════════════════════

const RESOLV_MARKER: &str = "# zhengdao-dns-v2";
const RESOLV_OPTIONS: &str = "options timeout:1 attempts:3 rotate\n";
const RESOLV_STATIC_DNS: [&str; 4] = ["223.5.5.5", "119.29.29.29", "1.1.1.1", "8.8.8.8"];
/// 旧版固定写入的完整内容：升级后识别并补上托管标记，才能跟随 Wi-Fi/蜂窝/VPN 的 DNS 变化。
const RESOLV_CONF_LEGACY: &str = "options timeout:1 attempts:3 rotate\nnameserver 223.5.5.5\nnameserver 119.29.29.29\nnameserver 1.1.1.1\nnameserver 8.8.8.8\n";
const RESOLV_MAX_SERVERS: usize = 3;

/// 生成 resolv.conf：当前网络/VPN 下发的 DNS 优先（去掉回环/链路本地等 guest 不可用地址），
/// 不足 3 个时用公共 DNS 兜底；没有动态 DNS 时保持旧的四个公共 DNS。
///
/// glibc/musl/Go 通常只读取前 3 个 nameserver，所以动态场景严格控制在 3 个以内，
/// 而不是把网络 DNS 和 4 个兜底全堆进去导致后面的兜底永远不生效。
fn render_resolv(network_dns: &[String]) -> String {
    let mut servers: Vec<String> = Vec::new();
    for raw in network_dns {
        let s = raw.trim();
        let Ok(ip) = s.parse::<std::net::IpAddr>() else {
            continue;
        };
        let link_local = match ip {
            std::net::IpAddr::V4(v4) => v4.is_link_local(),
            std::net::IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
        };
        if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || link_local {
            continue;
        }
        let canonical = ip.to_string();
        if !servers.contains(&canonical) {
            servers.push(canonical);
        }
        if servers.len() >= RESOLV_MAX_SERVERS {
            break;
        }
    }
    if servers.is_empty() {
        servers.extend(RESOLV_STATIC_DNS.iter().map(|s| s.to_string()));
    } else {
        for fb in RESOLV_STATIC_DNS {
            if servers.len() >= RESOLV_MAX_SERVERS {
                break;
            }
            if !servers.iter().any(|s| s == fb) {
                servers.push(fb.to_string());
            }
        }
    }
    let mut out = String::from(RESOLV_MARKER);
    out.push('\n');
    out.push_str(RESOLV_OPTIONS);
    for s in servers {
        out.push_str("nameserver ");
        out.push_str(&s);
        out.push('\n');
    }
    out
}
const HOSTS_BASE: &str = "127.0.0.1 localhost\n::1 localhost ip6-localhost ip6-loopback\n";
const HOSTS_PINS: [&str; 4] = [
    "0.0.0.0 statsig.anthropic.com",
    "0.0.0.0 statsig.com",
    "0.0.0.0 telemetry.opencode.ai",
    "0.0.0.0 telemetry.anthropic.com",
];
const HOSTS_UNPINS: [&str; 1] = ["opencode.ai"];

fn strip_obsolete_pins(text: &str) -> (String, usize) {
    let lines: Vec<&str> = text.split('\n').collect();
    let kept: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            f.len() < 2 || !HOSTS_UNPINS.contains(&f[1])
        })
        .collect();
    let removed = lines.len() - kept.len();
    (kept.join("\n"), removed)
}

fn hosts_tokens(text: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    for raw in text.split('\n') {
        let line = raw.split('#').next().unwrap_or("");
        if line.trim().is_empty() {
            continue;
        }
        for tok in line.split_whitespace() {
            set.insert(tok.to_string());
        }
    }
    set
}

fn ensure_hosts(hosts: &Path) -> Result<bool, String> {
    if !hosts.is_file() || fs::metadata(hosts).map(|m| m.len()).unwrap_or(0) == 0 {
        if let Some(p) = hosts.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut body = String::from(HOSTS_BASE);
        body.push_str(&HOSTS_PINS.join("\n"));
        body.push('\n');
        fs::write(hosts, body).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    let cur = fs::read_to_string(hosts).map_err(|e| e.to_string())?;
    let (stripped, removed) = strip_obsolete_pins(&cur);
    let mut text = if removed > 0 { stripped } else { cur };
    let changed_strip = removed > 0;
    let present = hosts_tokens(&text);
    let missing: Vec<&str> = HOSTS_PINS
        .iter()
        .copied()
        .filter(|pin| {
            let dom = pin.split_once(' ').map(|x| x.1).unwrap_or(pin);
            !present.contains(dom)
        })
        .collect();
    if missing.is_empty() {
        if changed_strip {
            if !text.ends_with('\n') {
                text.push('\n');
            }
            fs::write(hosts, text).map_err(|e| e.to_string())?;
        }
        return Ok(changed_strip);
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&missing.join("\n"));
    text.push('\n');
    fs::write(hosts, text).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn is_writable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o200 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_writable(path: &Path) -> bool {
    fs::metadata(path).map(|m| !m.permissions().readonly()).unwrap_or(false)
}

/// 按给定网络 DNS 写入/刷新 resolv.conf 与 hosts（幂等）。
pub(crate) fn ensure_dns_files_with(
    resolv: &Path,
    hosts: &Path,
    network_dns: &[String],
) -> Result<bool, String> {
    let mut changed = false;
    let exists = resolv.is_file();
    let resolv_text = if exists {
        fs::read_to_string(resolv).map_err(|e| e.to_string())?
    } else {
        String::new()
    };
    let desired = render_resolv(network_dns);
    let stale = if exists {
        if resolv_text == desired {
            false
        } else if resolv_text.starts_with(RESOLV_MARKER) || resolv_text == RESOLV_CONF_LEGACY {
            true
        } else {
            !resolv_text.contains("223.5.5.5") || !resolv_text.contains("options timeout")
        }
    } else {
        false
    };
    if !exists || fs::metadata(resolv).map(|m| m.len()).unwrap_or(0) == 0 || stale {
        if let Some(p) = resolv.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let locked = exists && !is_writable(resolv);
        if locked {
            set_mode(resolv, 0o644)?;
        }
        let write_res = fs::write(resolv, &desired).map_err(|e| e.to_string());
        if locked {
            let _ = set_mode(resolv, 0o444);
        }
        write_res?;
        changed = true;
    }
    if resolv.is_file() && is_writable(resolv) {
        set_mode(resolv, 0o444)?;
        changed = true;
    }
    if ensure_hosts(hosts)? {
        changed = true;
    }
    Ok(changed)
}

/// 使用 Rust 网络快照里的当前网络 DNS 刷新 guest 配置。
pub(crate) fn ensure_dns_files(resolv: &Path, hosts: &Path) -> Result<bool, String> {
    let network_dns = crate::zdhttp::netstate::dns_servers();
    ensure_dns_files_with(resolv, hosts, &network_dns)
}

pub(crate) fn ensure_timezone(rootfs: &Path) -> Result<bool, String> {
    let localtime = rootfs.join("etc/localtime");
    let wanted = "/usr/share/zoneinfo/Asia/Shanghai";
    if !rootfs.join("usr/share/zoneinfo/Asia/Shanghai").is_file() {
        return Ok(false);
    }
    let cur = fs::read_link(&localtime)
        .ok()
        .map(|p| p.to_string_lossy().to_string());
    if cur.as_deref() == Some(wanted) {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        let _ = fs::remove_file(&localtime);
        if let Some(p) = localtime.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        std::os::unix::fs::symlink(wanted, &localtime).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    {
        let _ = (&localtime, wanted);
    }
    let tz = rootfs.join("etc/timezone");
    if let Some(p) = tz.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(tz, "Asia/Shanghai\n").map_err(|e| e.to_string())?;
    Ok(true)
}

pub(crate) fn ensure_uv_config(rootfs: &Path) -> Result<bool, String> {
    let dir = rootfs.join("etc/uv");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let f = dir.join("uv.toml");
    let needs = match fs::read_to_string(&f) {
        Ok(s) => !s.contains("link-mode"),
        Err(_) => true,
    };
    if needs {
        fs::write(
            &f,
            "# 证道预置：Android/proot 无硬链接可用（SELinux 拒绝 + bind 边界）\nlink-mode = \"copy\"\n",
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(needs)
}

fn is_elf(path: &Path) -> bool {
    let meta = match fs::metadata(path) {
        Ok(m) if m.is_file() => m,
        _ => return false,
    };
    if meta.len() < 4 {
        return false;
    }
    let mut head = [0u8; 4];
    match fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)) {
        Ok(()) => head == [0x7f, b'E', b'L', b'F'],
        Err(_) => false,
    }
}

pub(crate) fn ensure_hermes_uv_wrappers(home: &Path, script: &str) -> Result<bool, String> {
    let tools = home.join(".hermes/tools");
    let rd = match fs::read_dir(&tools) {
        Ok(r) => r,
        Err(_) => return Ok(false),
    };
    let mut dirs: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            p.is_dir() && name.starts_with("uv-") && p.join("uv").is_file()
        })
        .collect();
    dirs.sort();
    let mut changed = false;
    for d in dirs {
        let uv = d.join("uv");
        let real = d.join("uv.real");
        if is_elf(&uv) && !real.is_file() {
            fs::rename(&uv, &real).map_err(|e| e.to_string())?;
        }
        if !uv.is_file() || is_elf(&uv) {
            fs::write(&uv, script).map_err(|e| e.to_string())?;
            let _ = set_mode(&uv, 0o755);
            changed = true;
        } else if fs::read_to_string(&uv).ok().as_deref() != Some(script) {
            // 旧版 shim 也要升级（例如新增 uv 弱网超时/重试/并发参数），否则老设备永远停在旧配置。
            fs::write(&uv, script).map_err(|e| e.to_string())?;
            let _ = set_mode(&uv, 0o755);
            changed = true;
        }
    }
    Ok(changed)
}

// ═══════════════════════════ 链接策略 / 扫描 ═══════════════════════════

/// 链接原文长度上限（OSC 8 自身有更小上限；按 UTF-16 code unit 计，与 Kotlin 侧一致）。
const MAX_URL_LENGTH: usize = 8192;

/// 明确禁止出现在链接里的字符：控制字符、空白、反斜杠、双向控制/零宽字符。
fn has_unsafe_url_chars(url: &str) -> bool {
    if url.is_empty() || url.encode_utf16().count() > MAX_URL_LENGTH {
        return true;
    }
    url.chars().any(|ch| {
        ch.is_control()
            || ch.is_whitespace()
            || ch == '\\'
            || matches!(
                ch,
                '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{200E}'
                    | '\u{200F}'
                    | '\u{FEFF}'
            )
    })
}

/// scheme 纯解析（RFC 3986：ASCII 字母开头，后接 ASCII 字母/数字/`+`/`-`/`.`）。
fn scheme_of(url: &str) -> Option<String> {
    if has_unsafe_url_chars(url) {
        return None;
    }
    let i = url.find(':')?;
    if i == 0 {
        return None;
    }
    let s = &url[..i];
    let bytes = s.as_bytes();
    let first = *bytes.first()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'+' | b'-' | b'.'))
    {
        return None;
    }
    Some(s.to_ascii_lowercase())
}

fn valid_port(part: &str) -> bool {
    let Some(digits) = part.strip_prefix(':') else {
        return false;
    };
    if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    matches!(digits.parse::<u32>(), Ok(1..=65535))
}

fn valid_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    host.split('.').all(|label| {
        let bytes = label.as_bytes();
        !bytes.is_empty()
            && bytes.len() <= 63
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
            && bytes[0] != b'-'
            && bytes[bytes.len() - 1] != b'-'
    })
}

fn valid_ipv6_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 45 || !host.contains(':') {
        return false;
    }
    host.bytes()
        .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
}

/// host 纯解析（不含端口、不含 userinfo；信任簿按 host 记，端口不影响信任）。
///
/// 覆盖 `host` / `host:port` / `user@host:port` / `[::1]:8080`；严格拒绝控制字符、
/// 空白、反斜杠、双向控制字符、非 ASCII host、空标签、前后点、连续点、非法端口与
/// 畸形 IPv6 字面量。宁可拒绝让用户复制地址，也不接受宿主与系统浏览器解析不一致的 URL。
fn host_of(url: &str) -> Option<String> {
    if has_unsafe_url_chars(url) {
        return None;
    }
    let marker = "://";
    let start = url.find(marker)?;
    scheme_of(url)?;
    if url.find(':') != Some(start) {
        return None;
    }
    let mut authority = &url[start + marker.len()..];
    if let Some(end) = authority.find(|c| c == '/' || c == '?' || c == '#') {
        authority = &authority[..end];
    }
    if authority.is_empty() {
        return None;
    }
    if let Some(at) = authority.rfind('@') {
        authority = &authority[at + 1..];
    }
    if authority.is_empty() {
        return None;
    }
    if authority.starts_with('[') {
        let close = authority.find(']')?;
        if close <= 1 {
            return None;
        }
        let host = &authority[1..close];
        if !valid_ipv6_host(host) {
            return None;
        }
        let rest = &authority[close + 1..];
        if !rest.is_empty() && !valid_port(rest) {
            return None;
        }
        return Some(host.to_string());
    }
    if let Some(colon) = authority.find(':') {
        if authority[colon + 1..].contains(':') {
            return None;
        }
        if !valid_port(&authority[colon..]) {
            return None;
        }
        authority = &authority[..colon];
    }
    if !valid_hostname(authority) {
        return None;
    }
    Some(authority.to_string())
}

fn classify_link(url: &str, trusted_nl: &str) -> &'static str {
    let scheme = match scheme_of(url) {
        Some(s) => s,
        None => return "REJECT",
    };
    match scheme.as_str() {
        "http" | "https" => {
            let host = match host_of(url) {
                Some(h) => h.to_ascii_lowercase(),
                None => return "REJECT",
            };
            let hit = trusted_nl
                .lines()
                .any(|t| !t.is_empty() && t.to_ascii_lowercase() == host);
            if hit {
                "OPEN_IN_APP"
            } else {
                "CONFIRM"
            }
        }
        "mailto" | "tel" | "sms" | "geo" => "OPEN_SYSTEM",
        _ => "REJECT",
    }
}

fn scan_links(line: &str) -> Vec<(usize, usize, String)> {
    // 按字符索引（Kotlin String 索引是 UTF-16 code unit！）——这里必须用 UTF-16 偏移，
    // 与 Kotlin 调用方保持同一坐标系。
    let units: Vec<u16> = line.encode_utf16().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < units.len() {
        // 直接按 UTF-16 子串搜索 "http://" / "https://"，偏移与 Kotlin String 索引一致。
        let found = find_ascii(&units, i, "http://").or_else(|| find_ascii(&units, i, "https://"));
        let Some(start) = found else { break };
        i = start;
        let mut end = start;
        while end < units.len() {
            let c = units[end];
            let ch = char::from_u32(c as u32).unwrap_or('\0');
            let excluded = ch.is_whitespace()
                || matches!(c, 0x3c | 0x3e | 0x22 | 0x27 | 0x60 | 0x29 | 0x5d | 0x7d)
                || ch == '，'
                || ch == '。'
                || ch == '；'
                || ch == '！';
            if excluded {
                break;
            }
            end += 1;
        }
        let raw_end = end;
        let trailing = |c: u16| matches!(c, 0x2c | 0x2e | 0x3b | 0x3a | 0x21 | 0x3f);
        while end > start && trailing(units[end - 1]) {
            end -= 1;
        }
        if end < raw_end {
            if let Some(&next) = units.get(raw_end) {
                let next_ch = char::from_u32(next as u32).unwrap_or('\0');
                if !next_ch.is_whitespace() && !matches!(next as u8, b')' | b']' | b'}') {
                    end = raw_end;
                }
            }
        }
        if end > start {
            let seg: Vec<u16> = units[start..end].to_vec();
            let url = String::from_utf16_lossy(&seg);
            if scan_link_boundary_ok(&units, start)
                && scan_link_host_ok(&units, start, raw_end)
                && !scan_link_source_literal(&units, start, raw_end)
            {
                out.push((start, end, url));
            }
            i = end;
            continue;
        }
        i = start + 1;
    }
    out
}

/// URL 起点不得紧贴路径/标识符拼接字符（如 `/tmp/https://…`、`xhttps://…`）。
fn scan_link_boundary_ok(units: &[u16], start: usize) -> bool {
    let Some(&prev) = start.checked_sub(1).and_then(|i| units.get(i)) else {
        return true;
    };
    !matches!(prev, 0x30..=0x39 | 0x41..=0x5a | 0x61..=0x7a | 0x5f | 0x2e | 0x2f | 0x2d | 0x3a)
}

/// 校验 authority 主机部分，过滤 `https://...`、`https:///path` 等占位符/畸形串。
fn scan_link_host_ok(units: &[u16], start: usize, raw_end: usize) -> bool {
    let scheme_len = if units.get(start + 4) == Some(&0x73) { 8 } else { 7 };
    let host_start = start + scheme_len;
    if host_start >= raw_end {
        return false;
    }
    let mut auth_end = raw_end;
    for (idx, &c) in units[host_start..raw_end].iter().enumerate() {
        if matches!(c, 0x2f | 0x3f | 0x23) {
            auth_end = host_start + idx;
            break;
        }
    }
    let authority: Vec<u16> = units[host_start..auth_end].to_vec();
    let authority = String::from_utf16_lossy(&authority);
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        match rest.split_once(']') {
            Some((inside, _)) => inside,
            None => return false,
        }
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.starts_with('-')
        || host.ends_with('-')
    {
        return false;
    }
    host.chars().any(|c| c.is_alphanumeric())
}

/// 源码/配置中的字符串字面量赋值（`url = "https://…"`、`"url": "https://…"`、`f("https://…")`）。
fn scan_link_source_literal(units: &[u16], start: usize, raw_end: usize) -> bool {
    let Some(&quote) = start.checked_sub(1).and_then(|i| units.get(i)) else {
        return false;
    };
    if quote != 0x22 && quote != 0x27 {
        return false;
    }
    if units.get(raw_end) != Some(&quote) {
        return false;
    }
    let prefix: Vec<u16> = units[..start - 1].to_vec();
    let prefix = String::from_utf16_lossy(&prefix);
    let trimmed = prefix.trim_end();
    trimmed.ends_with('=')
        || trimmed.ends_with(':')
        || trimmed.ends_with('(')
        || trimmed.ends_with(',')
        || trimmed.ends_with("=>")
        || trimmed.ends_with("return")
}

fn find_ascii(units: &[u16], from: usize, needle: &str) -> Option<usize> {
    let n: Vec<u16> = needle.encode_utf16().collect();
    if n.is_empty() || from + n.len() > units.len() {
        return None;
    }
    (from..=units.len() - n.len()).find(|&i| units[i..i + n.len()] == n[..])
}

// ═══════════════════════════ rootfs 标记 / 补丁 / 索引 ═══════════════════════════

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarkerData {
    pub(crate) distro: Option<String>,
    pub(crate) env: Option<String>,
    pub(crate) installed_at: Option<String>,
    pub(crate) archive_sha256: Option<String>,
}

pub(crate) fn parse_marker(text: &str) -> MarkerData {
    let mut distro = None;
    let mut env = None;
    let mut at = None;
    let mut sha = None;
    for raw in text.split('\n') {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(i) = line.find('=') else { continue };
        if i == 0 {
            continue;
        }
        let key = line[..i].trim();
        let value = {
            let v = line[i + 1..].trim();
            if v.is_empty() { None } else { Some(v.to_string()) }
        };
        match key {
            "distro" => distro = value,
            "env" => env = value,
            "installed-at" => at = value,
            "archive-sha256" => sha = value,
            _ => {}
        }
    }
    let sha = sha.and_then(|s| {
        let low = s.trim().to_ascii_lowercase();
        if low.len() == 64 && low.bytes().all(|b| b.is_ascii_hexdigit()) {
            Some(low)
        } else {
            None
        }
    });
    MarkerData {
        distro,
        env,
        installed_at: at,
        archive_sha256: sha,
    }
}

fn render_marker(
    distro: Option<&str>,
    env: Option<&str>,
    installed_at: Option<&str>,
    archive_sha: Option<&str>,
) -> String {
    let mut out = String::new();
    fn clean_marker(v: Option<&str>) -> Option<&str> {
        v.map(|s| s.trim()).filter(|s| !s.is_empty())
    }
    let clean = clean_marker;
    if let Some(d) = clean(distro) {
        out.push_str("distro=");
        out.push_str(d);
        out.push('\n');
    }
    if let Some(e) = clean(env) {
        out.push_str("env=");
        out.push_str(e);
        out.push('\n');
    }
    if let Some(s) = clean(archive_sha) {
        out.push_str("archive-sha256=");
        out.push_str(s);
        out.push('\n');
    }
    out.push_str("installed-by=zhengdao\n");
    if let Some(t) = clean(installed_at) {
        out.push_str("installed-at=");
        out.push_str(t);
        out.push('\n');
    }
    out
}

fn marker_lines(d: &MarkerData) -> String {
    format!(
        "{}\n{}\n{}\n{}",
        d.distro.as_deref().unwrap_or(""),
        d.env.as_deref().unwrap_or(""),
        d.installed_at.as_deref().unwrap_or(""),
        d.archive_sha256.as_deref().unwrap_or("")
    )
}

pub(crate) fn read_marker_file(rootfs: &Path) -> Option<MarkerData> {
    let text = fs::read_to_string(rootfs.join(crate::install::MARKER_NAME)).ok()?;
    Some(parse_marker(&text))
}

fn read_last_archive_sha(files_dir: &Path) -> Option<String> {
    let text = fs::read_to_string(files_dir.join(crate::install::LAST_ARCHIVE_NAME)).ok()?;
    let low = text.trim().to_ascii_lowercase();
    if low.len() == 64 && low.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(low)
    } else {
        None
    }
}

fn decode_hex_text(raw: &str) -> Result<String, String> {
    if raw.len() % 2 != 0 {
        return Err("hex 长度非法".to_string());
    }
    let b = raw.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len() / 2);
    let mut i = 0;
    while i < b.len() {
        let hi = (b[i] as char).to_digit(16).ok_or("hex 非法")?;
        let lo = (b[i + 1] as char).to_digit(16).ok_or("hex 非法")?;
        bytes.push((hi * 16 + lo) as u8);
        i += 2;
    }
    String::from_utf8(bytes).map_err(|_| "hex 不是 UTF-8".to_string())
}

fn decode_opt_hex(raw: &str) -> Result<Option<String>, String> {
    if raw == "-" {
        Ok(None)
    } else {
        decode_hex_text(raw).map(Some)
    }
}

pub(crate) struct PatchInfo {
    pub(crate) base: String,
    pub(crate) new_id: String,
    pub(crate) deletes: Vec<String>,
}

fn parse_deletes(lines: &[&str]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in lines {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cleaned = line
            .strip_prefix("./")
            .unwrap_or(line)
            .trim_end_matches('/');
        if cleaned.is_empty() || cleaned == "." {
            continue;
        }
        if seen.insert(cleaned.to_string()) {
            out.push(cleaned.to_string());
        }
    }
    out
}

pub(crate) fn parse_patch_info(text: &str) -> Option<PatchInfo> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if lines.first().copied() != Some("zhengdao-patch v1") {
        return None;
    }
    let mut base: Option<String> = None;
    let mut new_id: Option<String> = None;
    let mut declared: Option<usize> = None;
    let mut deletes_raw: Vec<&str> = Vec::new();
    let mut header_done = false;
    for line in &lines[1..] {
        if !header_done {
            if let Some(v) = line.strip_prefix("base=") {
                let v = v.trim();
                base = if v.is_empty() { None } else { Some(v.to_string()) };
            } else if let Some(v) = line.strip_prefix("new=") {
                let v = v.trim();
                new_id = if v.is_empty() { None } else { Some(v.to_string()) };
            } else if let Some(v) = line.strip_prefix("deletes=") {
                declared = v.trim().parse::<usize>().ok();
                header_done = true;
            } else {
                return None;
            }
        } else {
            deletes_raw.push(line);
        }
    }
    let count = declared?;
    let base = base?.to_ascii_lowercase();
    let new_id = new_id?.to_ascii_lowercase();
    // 截断判定按原始删除行数，不能用去重后的条数：合法清单允许重复路径与注释行。
    // 同时要求非注释行数与声明数完全相等：旧写法只查 `<`，会让「声明 1 条、实际多塞几行」
    // 的畸形元数据蒙混过关（多出来的行若不存在还会被静默忽略）。
    let delete_lines = deletes_raw
        .iter()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('#')
        })
        .count();
    if delete_lines != count {
        return None;
    }
    if deletes_raw.iter().any(|l| l.contains('\0')) {
        return None;
    }
    let deletes = parse_deletes(&deletes_raw);
    Some(PatchInfo {
        base,
        new_id,
        deletes,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IndexPatch {
    pub(crate) from: String,
    pub(crate) url: String,
    pub(crate) sha256: String,
    pub(crate) size: i64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IndexData {
    pub(crate) schema: i64,
    pub(crate) distro: String,
    pub(crate) version: String,
    pub(crate) env: Option<String>,
    pub(crate) url: String,
    pub(crate) sha256: String,
    pub(crate) size: i64,
    pub(crate) manifest_url: Option<String>,
    pub(crate) patch: Option<IndexPatch>,
}

fn opt_str(v: Option<&JsonVal>) -> Option<String> {
    match v {
        Some(JsonVal::Str(s)) => {
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        }
        _ => None,
    }
}
fn long_val(v: Option<&JsonVal>) -> i64 {
    match v {
        Some(JsonVal::Num(n)) => *n as i64,
        Some(JsonVal::Str(s)) => s.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    }
}
fn field<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a JsonVal> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

pub(crate) fn parse_rootfs_index(text: &str) -> Option<IndexData> {
    let mut parser = JsonParser::new(text);
    let root = parser.parse_root()?;
    let obj = match root {
        JsonVal::Obj(o) => o,
        _ => return None,
    };
    let url = opt_str(field(&obj, "url"))?;
    let patch = if let Some(JsonVal::Obj(p)) = field(&obj, "patch") {
        let from = opt_str(field(p, "from")).map(|s| s.to_ascii_lowercase());
        let purl = opt_str(field(p, "url"));
        let psha = opt_str(field(p, "sha256"));
        match (from, purl, psha) {
            (Some(from), Some(url), Some(sha256)) => Some(IndexPatch {
                from,
                url,
                sha256,
                size: long_val(field(p, "size")),
            }),
            _ => None,
        }
    } else {
        None
    };
    Some(IndexData {
        schema: long_val(field(&obj, "schema")) as i64,
        distro: opt_str(field(&obj, "distro")).unwrap_or_default(),
        version: opt_str(field(&obj, "version")).unwrap_or_default(),
        env: opt_str(field(&obj, "env")).map(|s| s.to_ascii_lowercase()),
        url,
        sha256: opt_str(field(&obj, "sha256")).unwrap_or_default(),
        size: long_val(field(&obj, "size")),
        manifest_url: opt_str(field(&obj, "manifestUrl")),
        patch,
    })
}

fn hex_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn opt_hex(v: Option<&str>) -> String {
    match v {
        Some(s) => hex_encode(s),
        None => "-".to_string(),
    }
}

fn encode_rootfs_index(idx: &IndexData) -> String {
    let mut out = String::new();
    out.push_str(&format!("{}\n", idx.schema));
    out.push_str(&format!("{}\n", hex_encode(&idx.distro)));
    out.push_str(&format!("{}\n", hex_encode(&idx.version)));
    out.push_str(&format!("{}\n", opt_hex(idx.env.as_deref())));
    out.push_str(&format!("{}\n", hex_encode(&idx.url)));
    out.push_str(&format!("{}\n", hex_encode(&idx.sha256)));
    out.push_str(&format!("{}\n", idx.size));
    out.push_str(&format!("{}\n", opt_hex(idx.manifest_url.as_deref())));
    match &idx.patch {
        Some(p) => {
            out.push_str("1\n");
            out.push_str(&format!("{}\n", hex_encode(&p.from)));
            out.push_str(&format!("{}\n", hex_encode(&p.url)));
            out.push_str(&format!("{}\n", hex_encode(&p.sha256)));
            out.push_str(&format!("{}", p.size));
        }
        None => {
            out.push_str("0\n\n\n\n");
        }
    }
    out
}

// ── 极简 JSON 解析器（RFC 8259 子集，与 Kotlin JsonReader 容错口径一致）──

enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

struct JsonParser<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self { s: src.as_bytes(), i: 0, depth: 0 }
    }
    fn parse_root(&mut self) -> Option<JsonVal> {
        let v = self.value()?;
        self.skip_ws();
        if self.i != self.s.len() {
            return None;
        }
        if matches!(v, JsonVal::Obj(_)) {
            Some(v)
        } else {
            None
        }
    }
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
                self.i += 1;
            } else {
                break;
            }
        }
    }
    fn value(&mut self) -> Option<JsonVal> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(JsonVal::Str),
            b't' => {
                self.expect(b"true")?;
                Some(JsonVal::Bool(true))
            }
            b'f' => {
                self.expect(b"false")?;
                Some(JsonVal::Bool(false))
            }
            b'n' => {
                self.expect(b"null")?;
                Some(JsonVal::Null)
            }
            c if c == b'-' || c.is_ascii_digit() => self.number(),
            _ => None,
        }
    }
    fn object(&mut self) -> Option<JsonVal> {
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        self.i += 1;
        let mut map = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            self.depth -= 1;
            return Some(JsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.i += 1;
            let val = self.value()?;
            map.push((key, val));
            self.skip_ws();
            match self.peek()? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    self.depth -= 1;
                    return Some(JsonVal::Obj(map));
                }
                _ => return None,
            }
        }
    }
    fn array(&mut self) -> Option<JsonVal> {
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        self.i += 1;
        let mut list = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            self.depth -= 1;
            return Some(JsonVal::Arr(list));
        }
        loop {
            list.push(self.value()?);
            self.skip_ws();
            match self.peek()? {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    self.depth -= 1;
                    return Some(JsonVal::Arr(list));
                }
                _ => return None,
            }
        }
    }
    fn string(&mut self) -> Option<String> {
        self.i += 1;
        let mut out = String::new();
        while self.i < self.s.len() {
            let c = self.s[self.i];
            self.i += 1;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            if self.i + 4 > self.s.len() {
                                return None;
                            }
                            let hex = std::str::from_utf8(&self.s[self.i..self.i + 4]).ok()?;
                            let code = u16::from_str_radix(hex, 16).ok()?;
                            self.i += 4;
                            out.push(char::from_u32(code as u32)?);
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // 处理多字节 UTF-8：从原字节回溯解一个 char
                    let start = self.i - 1;
                    let len = utf8_len(c);
                    if len == 1 {
                        out.push(c as char);
                    } else {
                        if start + len > self.s.len() {
                            return None;
                        }
                        let ch = std::str::from_utf8(&self.s[start..start + len]).ok()?.chars().next()?;
                        out.push(ch);
                        self.i = start + len;
                    }
                }
            }
        }
        None
    }
    fn number(&mut self) -> Option<JsonVal> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).ok()?;
        text.parse::<f64>().ok().map(JsonVal::Num)
    }
    fn expect(&mut self, lit: &[u8]) -> Option<()> {
        if self.s.len() >= self.i + lit.len() && &self.s[self.i..self.i + lit.len()] == lit {
            self.i += lit.len();
            Some(())
        } else {
            None
        }
    }
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else if b >> 3 == 0b11110 {
        4
    } else {
        1
    }
}

// ═══════════════════════════ hermes 依赖代清理 ═══════════════════════════

fn read_venv_env(facts: &Path) -> Option<String> {
    let text = fs::read_to_string(facts).ok()?;
    let mut p = JsonParser::new(&text);
    let root = p.parse_root()?;
    let JsonVal::Obj(obj) = root else { return None };
    let Some(JsonVal::Obj(packages)) = field(&obj, "packages") else { return None };
    let Some(JsonVal::Obj(venv)) = field(packages, "venv") else { return None };
    opt_str(field(venv, "environment"))
}

/// 把 guest 侧环境路径映射回宿主路径。`env` 来自 guest 可写的 facts.json，属于不可信输入：
/// 只接受 `/root` 或 `/root/...`，且逐段拒绝 `..`；不合法返回 `None`（调用方跳过本次清理判断），
/// 不能把任意宿主路径塞进 keep 集合造成漏删或越界读目录。
fn host_file_for_guest(env: &str, root: &Path) -> Option<PathBuf> {
    let norm = env.replace('\\', "/");
    if norm.contains('\0') {
        return None;
    }
    if norm == "/root" {
        return root.parent().map(|p| p.to_path_buf());
    }
    let rel = norm.strip_prefix("/root/")?;
    let home = root.parent()?;
    let mut out = home.to_path_buf();
    for comp in rel.split('/') {
        match comp {
            "" | "." => continue,
            ".." => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

fn canonical(p: &Path) -> String {
    fs::canonicalize(p)
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_else(|_| p.to_string_lossy().to_string())
}

fn is_complete_generation(gen: &Path) -> bool {
    gen.join("venv/pyvenv.cfg").is_file() && gen.join("workspace/uv.lock").is_file()
}

fn prunable_generations(root: &Path, keep_extra: i32) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let installs = root.join("installs");
    let Ok(rd) = fs::read_dir(&installs) else { return out };
    let mut dirs: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    for dir in dirs {
        let Some(env) = read_venv_env(&dir.join("facts.json")) else { continue };
        let envs_dir = dir.join("environments");
        let Ok(erd) = fs::read_dir(&envs_dir) else { continue };
        let gens: Vec<PathBuf> = erd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        let mut keep = HashSet::new();
        let Some(parent) = host_file_for_guest(&env, root).and_then(|p| p.parent().map(|p| p.to_path_buf())) else {
            // 环境路径不合法（穿越/非 /root）：跳过整个安装目录的清理判断，不把可疑路径当 keep。
            continue;
        };
        keep.insert(canonical(&parent));
        let mut sorted = gens.clone();
        sorted.sort_by(|a, b| {
            let mt = fs::metadata(b).and_then(|m| m.modified()).ok();
            let ma = fs::metadata(a).and_then(|m| m.modified()).ok();
            mt.cmp(&ma).then_with(|| {
                b.file_name()
                    .and_then(|s| s.to_str())
                    .cmp(&a.file_name().and_then(|s| s.to_str()))
            })
        });
        for g in sorted.into_iter().take(keep_extra.max(0) as usize) {
            keep.insert(canonical(&g));
        }
        let survivors: Vec<&PathBuf> = gens.iter().filter(|g| keep.contains(&canonical(g))).collect();
        if !survivors.iter().any(|g| is_complete_generation(g)) {
            continue;
        }
        for g in &gens {
            if keep.contains(&canonical(g)) {
                continue;
            }
            if g.join("venv").is_dir() || g.join("workspace").is_dir() {
                out.push(g.clone());
            }
        }
    }
    out
}

fn prune_generations(root: &Path, keep_extra: i32) -> (i32, u64) {
    let mut n = 0;
    let mut freed = 0u64;
    for gen in prunable_generations(root, keep_extra) {
        let before = file_lengths(&gen);
        let st = delete_tree_counted(&gen);
        if st.files > 0 || st.dirs > 0 {
            n += 1;
            freed += before;
        }
    }
    (n, freed)
}

// ═══════════════════════════ proot 启动规则 ═══════════════════════════

pub(crate) fn proot_env_entries(tz: &str) -> Vec<String> {
    vec![
        "PATH=/root/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_string(),
        "HOME=/root".to_string(),
        "TERM=xterm-256color".to_string(),
        "COLORTERM=truecolor".to_string(),
        // App 终端背景恒为深色：15(白字);0(黑底)，供无法走 OSC 查询的程序推断明暗。
        "COLORFGBG=15;0".to_string(),
        "LANG=C.UTF-8".to_string(),
        format!("TZ={tz}"),
        "UV_LINK_MODE=copy".to_string(),
        "BUN_FEATURE_FLAG_DISABLE_IPV6=1".to_string(),
        "DISABLE_TELEMETRY=1".to_string(),
        "DISABLE_ERROR_REPORTING=1".to_string(),
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1".to_string(),
        "NO_PROXY=localhost,127.0.0.1,::1".to_string(),
        "no_proxy=localhost,127.0.0.1,::1".to_string(),
        format!("ZD_GUEST_HOSTNAME={}", crate::guest_identity::GUEST_HOSTNAME),
    ]
}

pub(crate) fn proot_fallback_env(files_dir: &str, cache_dir: &str) -> Vec<String> {
    vec![
        "PATH=/system/bin:/system/xbin:/vendor/bin".to_string(),
        format!("HOME={files_dir}"),
        format!("TMPDIR={cache_dir}"),
        "TERM=xterm-256color".to_string(),
        "COLORTERM=truecolor".to_string(),
        "COLORFGBG=15;0".to_string(),
        "LANG=C.UTF-8".to_string(),
    ]
}

// ═══════════════════════════ /proc 采样 ═══════════════════════════

const GUARD_TOKENS: [&str; 20] = [
    "uv", "npm", "npx", "yarn", "pnpm", "pip", "pip3", "apt", "apt-get", "dpkg", "git", "cargo",
    "make", "gcc", "clang", "cc1", "hermes", "python", "python3", "node",
];

fn boundary_match(token: &str, guard: &str) -> bool {
    if !token.starts_with(guard) {
        return false;
    }
    if token.len() == guard.len() {
        return true;
    }
    !token[guard.len()..].chars().next().map(|c| c.is_alphabetic()).unwrap_or(false)
}

fn tokens_of(raw: &str) -> Vec<String> {
    raw.split(|c: char| c == '\0' || c.is_whitespace())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.rsplit('/').next().unwrap_or(s))
        .map(|s| s.strip_suffix(".real").unwrap_or(s).to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn scan_agent_processes(proc_root: &Path, self_pid: i32) -> Vec<String> {
    let mut found = Vec::new();
    let Ok(rd) = fs::read_dir(proc_root) else { return found };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(pid) = name.parse::<i32>() else { continue };
        if pid == self_pid {
            continue;
        }
        let raw = match fs::read(entry.path().join("cmdline")) {
            Ok(b) if !b.is_empty() => String::from_utf8_lossy(&b).to_string(),
            _ => continue,
        };
        let tokens = tokens_of(&raw);
        let mut hits: Vec<&str> = Vec::new();
        for t in &tokens {
            for g in GUARD_TOKENS {
                if boundary_match(t, g) && !hits.contains(&g) {
                    hits.push(g);
                }
            }
        }
        // 按守卫表顺序去重
        let mut ordered = Vec::new();
        for g in GUARD_TOKENS {
            if hits.contains(&g) && !ordered.contains(&g) {
                ordered.push(g);
            }
        }
        if !ordered.is_empty() {
            let first = tokens.first().cloned().unwrap_or_default();
            found.push(format!("{pid} {first}（{}）", ordered.join(",")));
        }
    }
    found.sort();
    found
}

fn read_proc(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn pids_of_uid(proc_root: &Path, uid: i32) -> Vec<i32> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(proc_root) else { return out };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(pid) = name.parse::<i32>() else { continue };
        let Some(status) = read_proc(&entry.path().join("status")) else { continue };
        let Some(line) = status.lines().find(|l| l.starts_with("Uid:")) else { continue };
        let real = line
            .trim_start_matches("Uid:")
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<i32>().ok());
        if real == Some(uid) {
            out.push(pid);
        }
    }
    out
}

fn ticks_of(proc_root: &Path, pid: i32) -> Option<i64> {
    let text = read_proc(&proc_root.join(pid.to_string()).join("stat"))?;
    let after = text.rsplit_once(')')?.1.trim();
    let f: Vec<&str> = after.split_whitespace().collect();
    if f.len() < 13 {
        return None;
    }
    let utime = f[11].parse::<i64>().ok()?;
    let stime = f[12].parse::<i64>().ok()?;
    Some(utime + stime)
}

fn rss_kb_of(proc_root: &Path, pid: i32) -> i64 {
    let Some(text) = read_proc(&proc_root.join(pid.to_string()).join("status")) else { return 0 };
    let Some(line) = text.lines().find(|l| l.starts_with("VmRSS:")) else { return 0 };
    line.trim_start_matches("VmRSS:")
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
}

fn res_sample(proc_root: &Path, uid: i32, self_pid: i32, window_ms: i64) -> Option<(i64, f64, usize)> {
    let pids: Vec<i32> = pids_of_uid(proc_root, uid)
        .into_iter()
        .filter(|p| *p != self_pid)
        .collect();
    if pids.is_empty() {
        return None;
    }
    let t0: HashMap<i32, i64> = pids
        .iter()
        .filter_map(|p| ticks_of(proc_root, *p).map(|t| (*p, t)))
        .collect();
    let rss: i64 = pids.iter().map(|p| rss_kb_of(proc_root, *p)).sum();
    if t0.is_empty() {
        return None;
    }
    if window_ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(window_ms as u64));
    }
    let t1: HashMap<i32, i64> = pids
        .iter()
        .filter_map(|p| ticks_of(proc_root, *p).map(|t| (*p, t)))
        .collect();
    if t1.is_empty() {
        return None;
    }
    let mut delta = 0i64;
    for (pid, t1v) in &t1 {
        if let Some(t0v) = t0.get(pid) {
            delta += (*t1v - *t0v).max(0);
        }
    }
    let cpu = if window_ms > 0 {
        delta as f64 * 1000.0 / window_ms as f64
    } else {
        0.0
    };
    Some((rss / 1024, cpu, pids.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_temp_name_matches_kotlin_rules() {
        assert!(is_stale_temp_name("mat-debug-1234.log"));
        assert!(is_stale_temp_name(".0123456789abcdef-12345678.so"));
        assert!(!is_stale_temp_name("agent-0"));
        assert!(!is_stale_temp_name(".task.123.so"));
    }

    #[test]
    fn strip_and_tokens_only_effective_lines() {
        let (s, n) = strip_obsolete_pins("1.2.3.4 opencode.ai\n1.2.3.4 telemetry.opencode.ai\n");
        assert_eq!(n, 1);
        assert!(!s.contains("1.2.3.4 opencode.ai"));
        assert!(s.contains("telemetry.opencode.ai"));
        let toks = hosts_tokens("1.2.3.4 foo # 1.2.3.4 opencode.ai\n");
        assert!(toks.contains("foo"));
        assert!(!toks.contains("opencode.ai"));
    }

    #[test]
    fn link_policy_and_scan() {
        assert_eq!(classify_link("https://example.com/a", ""), "CONFIRM");
        assert_eq!(classify_link("https://example.com/a", "example.com"), "OPEN_IN_APP");
        assert_eq!(classify_link("mailto:a@b.c", ""), "OPEN_SYSTEM");
        assert_eq!(classify_link("file:///etc/passwd", ""), "REJECT");
        assert_eq!(scheme_of("HTTPS://x"), Some("https".into()));
        assert_eq!(host_of("https://u@Host:443/x"), Some("Host".into()));
        let links = scan_links("see https://example.com/a, now");
        assert_eq!(links, vec![(4, 25, "https://example.com/a".to_string())]);
    }

    #[test]
    fn link_host_strict_parsing() {
        // 正常形态：去端口、去 userinfo、保留 host 大小写（信任比较时统一小写）
        assert_eq!(host_of("https://example.com/a?b#c"), Some("example.com".into()));
        assert_eq!(host_of("https://example.com:8443/a"), Some("example.com".into()));
        assert_eq!(host_of("https://example.com:443/x"), Some("example.com".into()));
        assert_eq!(host_of("https://user:pw@example.com:8443/a"), Some("example.com".into()));
        assert_eq!(host_of("https://a@b@example.com/x"), Some("example.com".into()));
        assert_eq!(host_of("https://u@Host:443/x"), Some("Host".into()));
        assert_eq!(host_of("http://[::1]:8080/x"), Some("::1".into()));
        assert_eq!(host_of("http://[2001:db8::1]/x"), Some("2001:db8::1".into()));

        // 无 authorities / 危险字符 / 畸形域名与端口
        for url in [
            "mailto:a@b.com",
            "no-scheme-here",
            "https:///only/path",
            "https://trusted.com\\@evil.com",
            "https://trusted.com/path\\@evil.com",
            "https://trusted.com\u{0}.evil.com",
            "https://trusted.com\n.evil.com",
            "https://trusted.com\t.evil.com",
            "https://trusted.com /x",
            "https://trusted.com\u{202E}.evil.com",
            "https://.evil.com/x",
            "https://evil..com/x",
            "https://evil.com./x",
            "https://-evil.com/x",
            "https://evil-.com/x",
            "https://evil_host/x",
            "https://example.com%2f.evil/x",
            "https://example.com:abc/x",
            "https://example.com:/x",
            "https://example.com:0/x",
            "https://example.com:65536/x",
            "https://2001:db8::1/x",
            "https://例子.com/x",
            "https://ｅxample.com/x",
            "http://[::1/x",
        ] {
            assert_eq!(host_of(url), None, "应拒绝畸形 host: {url:?}");
        }

        // scheme 严格 RFC 3986 ASCII 形状
        assert_eq!(scheme_of("HTTPS://EXAMPLE.COM"), Some("https".into()));
        assert_eq!(scheme_of("mailto:a@b.com"), Some("mailto".into()));
        assert_eq!(scheme_of("a+b-c.d://x"), Some("a+b-c.d".into()));
        assert_eq!(scheme_of("hТtp://x"), None);
        assert_eq!(scheme_of("https:\\\\example.com"), None);
        assert_eq!(scheme_of("1http://x"), None);
        assert_eq!(scheme_of("plain text"), None);
        assert_eq!(scheme_of(":x"), None);
        assert_eq!(scheme_of("ht tp://x"), None);
    }

    #[test]
    fn link_policy_rejects_dangerous_inputs_even_trusted() {
        for url in [
            "https://trusted.com\\@evil.com",
            "https://trusted.com\u{0}.evil.com",
            "https://trusted.com\n.evil.com",
            "https://trusted.com:99999/x",
            "https://trusted.com./x",
            "https://trusted.com%2f.evil/x",
        ] {
            assert_eq!(
                classify_link(url, "trusted.com"),
                "REJECT",
                "危险/歧义链接不能因信任域名放行: {url:?}"
            );
        }
        assert_eq!(classify_link("https://trusted.com/x", "trusted.com"), "OPEN_IN_APP");
        assert_eq!(classify_link("https://GITHUB.com/x", "github.com"), "OPEN_IN_APP");
        assert_eq!(classify_link("https://github.com/x", "GitHub.COM"), "OPEN_IN_APP");
        for url in [
            "file://evil.com/x",
            "intent://evil.com/x#Intent;end",
            "content://evil.com/x",
            "android-app://evil.com",
        ] {
            assert_eq!(classify_link(url, "evil.com\nlocalhost"), "REJECT");
        }
        for url in ["https://", "http://", "https:///path"] {
            assert_eq!(classify_link(url, ""), "REJECT");
        }
        assert_eq!(classify_link("tel:10086", "10086"), "OPEN_SYSTEM");
    }

    #[test]
    fn link_scan_filters_source_paths_and_bad_hosts() {
        for line in [
            "xhttps://example.com/a",
            "/tmp/https://example.com/a",
            "const url = \"https://example.com/api\";",
            "\"url\": \"https://api.example.com/v1\",",
            "open(\"https://example.com/x\")",
            "https://...",
            "https:///path",
            "https://.bad/x",
        ] {
            assert!(scan_links(line).is_empty(), "应过滤: {line}");
        }
        assert_eq!(
            scan_links("git clone https://example.com/repo.git").len(),
            1
        );
        assert_eq!(
            scan_links("echo \"https://example.com/a\"").len(),
            1
        );
        let links = scan_links("见 [https://example.com/a]");
        assert_eq!(links, vec![(3, 24, "https://example.com/a".to_string())]);
    }

    #[test]
    fn marker_roundtrip() {
        let text = render_marker(Some("debian-13.7"), Some("51e1cc0c32f099aa"), Some("2026-01-01T00:00:00+08:00"), Some(&"a".repeat(64)));
        let d = parse_marker(&text);
        assert_eq!(d.distro.as_deref(), Some("debian-13.7"));
        assert_eq!(d.env.as_deref(), Some("51e1cc0c32f099aa"));
        assert_eq!(d.archive_sha256.as_deref(), Some("a".repeat(64).as_str()));
        assert!(parse_marker("").distro.is_none());
    }

    #[test]
    fn patchinfo_parse() {
        let p = parse_patch_info("zhengdao-patch v1\nbase=ABCDEF0123456789\nnew=1111222233334444\ndeletes=2\n./usr/lib/a/\n# c\nusr/share/b\n").unwrap();
        assert_eq!(p.base, "abcdef0123456789");
        assert_eq!(p.new_id, "1111222233334444");
        assert_eq!(p.deletes, vec!["usr/lib/a", "usr/share/b"]);
        assert!(parse_patch_info("wrong").is_none());
        assert!(parse_patch_info("zhengdao-patch v1\nbase=a\nnew=b\ndeletes=2\nx\n").is_none());
        // 声明数与实际非注释删除行必须严格一致：多出来的行不能被静默忽略
        assert!(parse_patch_info(
            "zhengdao-patch v1\nbase=a\nnew=b\ndeletes=1\nonly/one\nextra/two\n"
        )
        .is_none());
        // 注释与空行仍允许，且不计入声明数
        assert!(parse_patch_info(
            "zhengdao-patch v1\nbase=a\nnew=b\ndeletes=1\n# note\n\nonly/one\n"
        )
        .is_some());
        // 删除路径中出现 NUL 属于畸形元数据，整条拒绝
        assert!(parse_patch_info(
            "zhengdao-patch v1\nbase=a\nnew=b\ndeletes=1\nbad\0path\n"
        )
        .is_none());
    }

    #[test]
    fn rootfs_index_parse_and_encode() {
        let json = r#"{"schema":"1","distro":"debian-13.7","version":"13.7","env":"ABCDEF0123456789","url":"https://x/y","sha256":"aa","size":"123","patch":{"from":"ABCDEF0123456789","url":"https://x/p","sha256":"bb","size":10}}"#;
        let idx = parse_rootfs_index(json).unwrap();
        assert_eq!(idx.schema, 1);
        assert_eq!(idx.distro, "debian-13.7");
        assert_eq!(idx.env.as_deref(), Some("abcdef0123456789"));
        assert_eq!(idx.size, 123);
        let p = idx.patch.as_ref().unwrap();
        assert_eq!(p.from, "abcdef0123456789");
        let enc = encode_rootfs_index(&idx);
        assert!(enc.starts_with("1\n"));
        assert!(parse_rootfs_index("{bad").is_none());
        assert!(parse_rootfs_index("{}").is_none());
    }

    #[test]
    fn fs_delete_and_lengths() {
        let base = std::env::temp_dir().join(format!("zd_ops_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("a/b")).unwrap();
        fs::write(base.join("a/f.txt"), b"hello").unwrap();
        fs::write(base.join("a/b/g.txt"), b"world!").unwrap();
        assert_eq!(file_lengths(&base.join("a")), 11);
        let st = delete_tree_counted(&base.join("a"));
        assert_eq!(st.files, 2);
        assert_eq!(st.dirs, 2);
        assert_eq!(st.bytes, 11);
        assert!(!base.join("a").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn host_file_for_guest_rejects_traversal_and_foreign_paths() {
        let root = Path::new("/data/rootfs/root");
        let home = root.parent().unwrap();
        assert_eq!(
            host_file_for_guest("/root/installs/a/environments/g1", root),
            Some(home.join("installs").join("a").join("environments").join("g1"))
        );
        assert_eq!(host_file_for_guest("/root", root), Some(home.to_path_buf()));
        assert_eq!(host_file_for_guest("/root/./a//b", root), Some(home.join("a").join("b")));
        assert!(host_file_for_guest("/root/../../etc", root).is_none());
        assert!(host_file_for_guest("/root/a/../../../b", root).is_none());
        assert!(host_file_for_guest("/etc/passwd", root).is_none());
        assert!(host_file_for_guest("/root/a\0b", root).is_none());
    }

    #[test]
    fn proot_env_has_truecolor() {
        let env = proot_env_entries("Asia/Shanghai");
        assert_eq!(env.len(), 15);
        assert!(env.contains(&"TERM=xterm-256color".to_string()));
        assert!(env.contains(&"COLORTERM=truecolor".to_string()));
        // G3 色彩链路回归：明暗背景兜底（App 终端背景恒深色 → 白字黑底）。
        assert!(env.contains(&"COLORFGBG=15;0".to_string()));
        assert!(env.contains(&"TZ=Asia/Shanghai".to_string()));
        assert!(env.contains(&"ZD_GUEST_HOSTNAME=zhengdao".to_string()));
    }

    #[test]
    fn proot_fallback_env_has_truecolor_and_colorfgbg() {
        let env = proot_fallback_env("/data/files", "/data/cache");
        assert_eq!(env.len(), 7);
        assert!(env.contains(&"TERM=xterm-256color".to_string()));
        assert!(env.contains(&"COLORTERM=truecolor".to_string()));
        assert!(env.contains(&"COLORFGBG=15;0".to_string()));
        assert!(env.contains(&"TMPDIR=/data/cache".to_string()));
    }

    #[test]
    fn clone_tree_and_delete_relative() {
        let base = std::env::temp_dir().join(format!("zd_clone_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src/sub")).unwrap();
        fs::write(base.join("src/a.txt"), b"abc").unwrap();
        fs::write(base.join("src/sub/b.txt"), b"defg").unwrap();
        clone_tree(&base.join("src"), &base.join("dst")).unwrap();
        assert_eq!(fs::read(base.join("dst/a.txt")).unwrap(), b"abc");
        assert_eq!(fs::read(base.join("dst/sub/b.txt")).unwrap(), b"defg");
        // 硬链接成功时共享 inode；删除 dst 里的条目不能影响 src
        delete_relative(&base.join("dst"), "sub").unwrap();
        assert!(!base.join("dst/sub").exists());
        assert!(base.join("src/sub/b.txt").exists());
        assert!(delete_relative(&base.join("dst"), "../src").is_err());
        assert!(delete_relative(&base.join("dst"), "/etc").is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn gateway_patch_is_idempotent_and_strict() {
        let base = std::env::temp_dir().join(format!("zd_gw_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let f = base.join("install.sh");
        fs::write(&f, "x || fail \"gateway installation failed\" y").unwrap();
        assert_eq!(ensure_gateway_patched(&f), "PATCHED");
        let after = fs::read_to_string(&f).unwrap();
        assert!(after.contains("log_warn"));
        assert!(!after.contains(GATEWAY_FAIL_TAIL));
        assert_eq!(ensure_gateway_patched(&f), "ALREADY");
        fs::write(&f, "nothing here").unwrap();
        assert_eq!(ensure_gateway_patched(&f), "ANCHOR_MISSING");
        assert_eq!(ensure_gateway_patched(&base.join("none")), "NO_FILE");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn hermes_scripts_keep_key_anchors() {
        let p = hermes_py314_prefix();
        assert!(p.starts_with("PY314=\"\"; for d in /root/.local/share/uv/python/cpython-3.14-*/bin; do "));
        assert!(p.contains("ln -sf \"$PY314/python3.14\" /root/.hermes/tools/.py314bin/python3;"));
        assert!(p.contains("UV_HTTP_TIMEOUT=15 UV_HTTP_CONNECT_TIMEOUT=6 UV_HTTP_RETRIES=6 UV_CONCURRENT_DOWNLOADS=4"));
        assert!(p.ends_with("fi; "));
        let s = hermes_stage_ladder("/root/s.sh", "/root/wrap.sh");
        assert!(s.contains("__zd_wrap() { bash \"/root/wrap.sh\"; }; "));
        assert!(s.contains("bash \"/root/s.sh\" --stage \"$s\" --non-interactive --no-gateway-service; rc=$?; "));
        assert!(s.contains("for s in prerequisites repository venv python-deps config products complete; do "));
        assert!(s.ends_with("done; "));
        for key in [
            "UV_CONCURRENT_DOWNLOADS=\"${UV_CONCURRENT_DOWNLOADS:-4}\"",
            "UV_HTTP_TIMEOUT=\"${UV_HTTP_TIMEOUT:-15}\"",
            "UV_HTTP_CONNECT_TIMEOUT=\"${UV_HTTP_CONNECT_TIMEOUT:-6}\"",
            "UV_HTTP_RETRIES=\"${UV_HTTP_RETRIES:-6}\"",
        ] {
            assert!(HERMES_UV_WRAPPER_SCRIPT.contains(key), "wrapper missing {key}");
        }
        let u = hermes_uv_wrap_script("SHIM-BODY");
        assert!(u.starts_with("#!/bin/sh\n"));
        assert!(u.contains("tr -d ' \\n')"));
        assert!(u.contains("ZD_UV_SHIM'\nSHIM-BODYZD_UV_SHIM\n"));
        assert!(u.ends_with("done\n"));
    }

    #[test]
    fn agent_boundary_matching() {
        assert!(boundary_match("uv.real", "uv"));
        assert!(boundary_match("python3.14", "python3"));
        assert!(!boundary_match("uvicorn", "uv"));
        let toks = tokens_of("/usr/bin/uv.real\0--flag\0");
        assert_eq!(toks, vec!["uv", "--flag"]);
    }
    #[test]
    fn dns_files_are_self_healed_and_idempotent() {
        let base = std::env::temp_dir().join(format!("zd-ops-dns-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let resolv = base.join("etc/resolv.conf");
        let hosts = base.join("etc/hosts");
        let first = ensure_dns_files_with(&resolv, &hosts, &[]).unwrap();
        assert!(first, "首次应写入");
        let text = fs::read_to_string(&resolv).unwrap();
        assert!(text.contains("223.5.5.5") && text.contains("options timeout"));
        assert!(text.starts_with(RESOLV_MARKER), "应带托管标记");
        let second = ensure_dns_files_with(&resolv, &hosts, &[]).unwrap();
        assert!(!second, "第二次不应重复改写");
        // 当前网络/VPN 下发 DNS：优先写网络 DNS，再用公共 DNS 补足 3 个（glibc/Go 只看前 3 个）
        let vpn = vec!["10.8.0.1".to_string(), "10.8.0.2".to_string()];
        let third = ensure_dns_files_with(&resolv, &hosts, &vpn).unwrap();
        assert!(third, "DNS 变化应重写");
        let text3 = fs::read_to_string(&resolv).unwrap();
        let ns: Vec<&str> = text3
            .lines()
            .filter_map(|l| l.strip_prefix("nameserver "))
            .collect();
        assert_eq!(ns, vec!["10.8.0.1", "10.8.0.2", "223.5.5.5"]);
        // 回环/未指定地址不能写进 guest resolv.conf
        let mixed = vec![
            "127.0.0.1".to_string(),
            "::1".to_string(),
            "192.168.1.1".to_string(),
            "not-an-ip".to_string(),
        ];
        assert!(ensure_dns_files_with(&resolv, &hosts, &mixed).unwrap());
        let text4 = fs::read_to_string(&resolv).unwrap();
        assert!(text4.contains("nameserver 192.168.1.1"));
        assert!(!text4.contains("127.0.0.1"));
        assert!(!ensure_dns_files_with(&resolv, &hosts, &mixed).unwrap(), "同 DNS 再刷应幂等");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&resolv).unwrap().permissions().mode() & 0o222, 0);
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn legacy_resolv_is_upgraded_to_managed_format() {
        let base = std::env::temp_dir().join(format!("zd-ops-dns-legacy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let resolv = base.join("etc/resolv.conf");
        let hosts = base.join("etc/hosts");
        fs::create_dir_all(resolv.parent().unwrap()).unwrap();
        fs::write(&resolv, RESOLV_CONF_LEGACY).unwrap();
        assert!(ensure_dns_files_with(&resolv, &hosts, &[]).unwrap());
        let text = fs::read_to_string(&resolv).unwrap();
        assert!(text.starts_with(RESOLV_MARKER));
        assert!(!ensure_dns_files_with(&resolv, &hosts, &[]).unwrap());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn hermes_uv_elf_wrapper_is_replaced_once_without_losing_real_binary() {
        let home = std::env::temp_dir().join(format!("zd-ops-uv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let dir = home.join(".hermes/tools/uv-0.1.0");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("uv"), b"\x7fELFfake").unwrap();
        let changed = ensure_hermes_uv_wrappers(&home, "#!/bin/sh\nexec uv.real \"$@\"\n").unwrap();
        assert!(changed);
        assert!(dir.join("uv.real").is_file(), "原始 ELF 应保留为 uv.real");
        let wrapper = fs::read_to_string(dir.join("uv")).unwrap();
        assert!(wrapper.starts_with("#!/bin/sh"));
        assert!(!ensure_hermes_uv_wrappers(&home, wrapper.as_str()).unwrap(), "已包装后应幂等");
        // 旧 shim 内容变更（如新增 UV 弱网参数）应被升级覆盖，同时不动 uv.real。
        assert!(ensure_hermes_uv_wrappers(&home, "#!/bin/sh\n# new weak-net shim\nexec uv.real \"$@\"\n").unwrap());
        assert_eq!(
            fs::read_to_string(dir.join("uv")).unwrap(),
            "#!/bin/sh\n# new weak-net shim\nexec uv.real \"$@\"\n"
        );
        assert!(dir.join("uv.real").is_file());
        let _ = fs::remove_dir_all(&home);
    }

}
