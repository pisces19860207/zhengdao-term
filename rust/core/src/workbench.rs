// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
//! 通用工作台纯逻辑（2026-12 新增）：
//! - `proc.snapshot`：按 UID 汇总 `/proc` 进程快照（任务中心用，不限 Agent 类型）；
//! - `net.listen_ports`：读取 `/proc/net/tcp{,6}` 的 LISTEN 端口（本地服务面板用）；
//! - `term.command_risk`：危险命令静态识别（终端回车保护用）。
//!
//! 只做值进值出的纯逻辑，PC 上 `cargo test` 可直接验证。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// 扫描 `/proc` 下属于 `uid` 的进程，排除 `self_pid` 与内核线程。
/// 每行格式：`pid\tname\trss_kb\tcpu_ticks\tcmdline`。
pub fn snapshot_proc(proc_root: &Path, uid: u32, self_pid: i32) -> String {
    let mut rows: Vec<(u64, i32, String)> = Vec::new();
    let rd = match fs::read_dir(proc_root) {
        Ok(v) => v,
        Err(_) => return String::new(),
    };
    for entry in rd.flatten() {
        let fname = entry.file_name();
        let Some(name_str) = fname.to_str() else { continue };
        if !name_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(pid) = name_str.parse::<i32>() else { continue };
        if pid <= 1 || pid == self_pid {
            continue;
        }
        let dir = entry.path();
        let status = match fs::read_to_string(dir.join("status")) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let mut proc_name = String::new();
        let mut rss_kb: u64 = 0;
        let mut proc_uid: Option<u32> = None;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Name:") {
                proc_name = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("VmRSS:") {
                rss_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("Uid:") {
                proc_uid = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u32>().ok());
            }
        }
        if proc_uid != Some(uid) {
            continue;
        }
        let cpu_ticks = read_cpu_ticks(&dir);
        let cmdline = read_cmdline(&dir).unwrap_or_else(|| proc_name.clone());
        let row = format!(
            "{pid}\t{}\t{rss_kb}\t{cpu_ticks}\t{}",
            escape_field(&proc_name),
            escape_field(&truncate_chars(&cmdline, 200)),
        );
        rows.push((rss_kb, pid, row));
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    rows.into_iter().map(|r| r.2).collect::<Vec<_>>().join("\n")
}

/// 详细进程列表（管理面板 进程页用）：
/// 每行 `pid\tppid\tpgrp\tuid\tstate\tcpu_ticks\trss_kb\tcmdline`。
pub fn list_processes(proc_root: &Path, uid: u32, self_pid: i32) -> String {
    let mut rows: Vec<(u64, i32, String)> = Vec::new();
    let Ok(rd) = fs::read_dir(proc_root) else {
        return String::new();
    };
    for entry in rd.flatten() {
        let fname = entry.file_name();
        let Some(name_str) = fname.to_str() else { continue };
        if !name_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(pid) = name_str.parse::<i32>() else { continue };
        if pid <= 1 || pid == self_pid {
            continue;
        }
        let dir = entry.path();
        let Ok(stat) = fs::read_to_string(dir.join("stat")) else { continue };
        let (Some(lp), Some(rp)) = (stat.find('('), stat.rfind(')')) else { continue };
        if rp <= lp {
            continue;
        }
        let comm = &stat[lp + 1..rp];
        let rest: Vec<&str> = stat[rp + 1..].split_whitespace().collect();
        if rest.len() < 13 {
            continue;
        }
        let state = rest[0].chars().next().unwrap_or('?');
        let ppid = rest[1].parse::<i32>().unwrap_or(0);
        let pgrp = rest[2].parse::<i32>().unwrap_or(0);
        let utime = rest[11].parse::<u64>().unwrap_or(0);
        let stime = rest[12].parse::<u64>().unwrap_or(0);
        let Ok(status) = fs::read_to_string(dir.join("status")) else { continue };
        let mut rss_kb: u64 = 0;
        let mut proc_uid: Option<u32> = None;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                rss_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("Uid:") {
                proc_uid = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u32>().ok());
            }
        }
        if proc_uid != Some(uid) {
            continue;
        }
        let cmdline = read_cmdline(&dir).unwrap_or_else(|| comm.to_string());
        let row = format!(
            "{pid}\t{ppid}\t{pgrp}\t{uid}\t{}\t{}\t{rss_kb}\t{}",
            escape_field(&state.to_string()),
            utime.saturating_add(stime),
            escape_field(&truncate_chars(&cmdline, 300)),
        );
        rows.push((rss_kb, pid, row));
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    rows.into_iter().map(|r| r.2).collect::<Vec<_>>().join("\n")
}

/// 受保护的进程：init、面板自身，或调用方传入的关键 pid（会话宿主、guest shell 及其祖先链）。
///
/// 注意：自研 proot 的用户态 ELF loader 让 guest 内所有进程的 `/proc/<pid>/cmdline`
/// 可能都包含虚径启动器 `libzd_sv_launch.so`，不能按 cmdline 一刀切判定——那会把 guest 子进程也全部锁死。
/// 引擎相关进程另行用 [`is_session_engine_process`] 按「本进程直接拉起的根引擎 + 其直接子进程」识别。
pub fn is_protected_process(pid: i32, self_pid: i32, _cmdline: &str, protected: &[i32]) -> bool {
    pid <= 1 || pid == self_pid || protected.contains(&pid)
}

fn is_engine_cmdline(cmdline: &str) -> bool {
    cmdline.contains("libzd_sv_launch.so") || cmdline.contains("zd_sv_launch")
}

fn proc_ppid(proc_root: &Path, pid: i32) -> Option<i32> {
    let st = fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?;
    let tail = st.rfind(')').map(|i| &st[i + 1..])?;
    tail.split_whitespace().nth(1)?.parse::<i32>().ok()
}

/// 会话引擎进程：本应用直接拉起的根 proot 进程，或该根进程的直接子进程（guest shell）。
/// 普通 guest 命令是 shell 的子进程，不在此列，可被管家结束。
fn is_session_engine_process(proc_root: &Path, self_pid: i32, pid: i32, cmdline: &str) -> bool {
    if !is_engine_cmdline(cmdline) {
        return false;
    }
    let Some(ppid) = proc_ppid(proc_root, pid) else { return false };
    if ppid == self_pid {
        return true;
    }
    if ppid <= 1 {
        return false;
    }
    let parent_cmd = fs::read(proc_root.join(ppid.to_string()).join("cmdline"))
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    proc_ppid(proc_root, ppid) == Some(self_pid) && is_engine_cmdline(&parent_cmd)
}

pub fn parse_pid_list(csv: &str) -> Vec<i32> {
    csv.split(',')
        .filter_map(|s| s.trim().parse::<i32>().ok())
        .filter(|p| *p > 1)
        .collect()
}

fn proc_gone(proc_root: &Path, pid: i32, group: bool) -> bool {
    if group {
        return !proc_root.join(pid.to_string()).exists();
    }
    let stat = fs::read_to_string(proc_root.join(pid.to_string()).join("stat"));
    match stat {
        Ok(s) => {
            let state = s
                .rfind(')')
                .map(|i| s[i + 1..].split_whitespace().next().unwrap_or(""))
                .unwrap_or("");
            state == "Z" || state.is_empty()
        }
        Err(_) => true,
    }
}

/// 结束进程或进程组：先 SIGTERM，等待最多 1.2s，仍存活则 SIGKILL。
/// 只允许结束当前应用 UID 的进程；关键进程与自身进程一律拒绝。
pub fn kill_process(
    proc_root: &Path,
    pid: i32,
    group: bool,
    protected_csv: &str,
    self_pid: i32,
) -> Result<String, String> {
    if pid <= 1 {
        return Err("拒绝对 init 或非法 pid 操作".to_string());
    }
    let protected = parse_pid_list(protected_csv);
    if is_protected_process(pid, self_pid, "", &protected) {
        return Err("该进程受保护，不能结束".to_string());
    }
    let dir = proc_root.join(pid.to_string());
    let status = fs::read_to_string(dir.join("status")).map_err(|_| "进程不存在或已退出".to_string())?;
    let mut proc_uid: Option<u32> = None;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            proc_uid = rest.split_whitespace().next().and_then(|s| s.parse::<u32>().ok());
            break;
        }
    }
    let cmdline = read_cmdline(&dir).unwrap_or_default();
    if is_protected_process(pid, self_pid, &cmdline, &protected) {
        return Err("该进程受保护（会话/引擎/面板自身），不能结束".to_string());
    }
    let stat_text = fs::read_to_string(dir.join("stat")).map_err(|_| "进程状态不可读".to_string())?;
    let stat_tail = stat_text.rfind(')').map(|i| &stat_text[i + 1..]).unwrap_or("");
    let pgrp = stat_tail
        .split_whitespace()
        .nth(2)
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);
    if is_session_engine_process(proc_root, self_pid, pid, &cmdline) {
        return Err("该进程受保护（会话/引擎/面板自身），不能结束".to_string());
    }
    #[cfg(unix)]
    {
        let euid = unsafe { libc::geteuid() } as u32;
        if proc_uid != Some(euid) {
            return Err("只允许结束本应用 UID 的进程".to_string());
        }
        if group && pgrp <= 1 {
            return Err("进程组号非法".to_string());
        }
        if group {
            if let Ok(rd) = fs::read_dir(proc_root) {
                for entry in rd.flatten() {
                    let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
                    let Ok(other) = name.parse::<i32>() else { continue };
                    if other <= 1 {
                        continue;
                    }
                    let od = entry.path();
                    let Ok(st) = fs::read_to_string(od.join("stat")) else { continue };
                    let Some(rp) = st.rfind(')') else { continue };
                    let cols: Vec<&str> = st[rp + 1..].split_whitespace().collect();
                    if cols.get(2).and_then(|s| s.parse::<i32>().ok()) != Some(pgrp) {
                        continue;
                    }
                    let ocmd = read_cmdline(&od).unwrap_or_default();
                    let ouid = fs::read_to_string(od.join("status"))
                        .ok()
                        .and_then(|text| {
                            text.lines()
                                .find_map(|l| l.strip_prefix("Uid:"))
                                .and_then(|r| r.split_whitespace().next())
                                .and_then(|s| s.parse::<u32>().ok())
                        });
                    if ouid == Some(euid)
                        && (is_protected_process(other, self_pid, &ocmd, &protected)
                            || is_session_engine_process(proc_root, self_pid, other, &ocmd))
                    {
                        return Err("该进程组包含受保护进程，不能整组结束".to_string());
                    }
                }
            }
        }
        let target: libc::pid_t = if group { -pgrp } else { pid };
        let rc = unsafe { libc::kill(target, libc::SIGTERM) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!("发送 SIGTERM 失败: {err}"));
        }
        let mut forced = false;
        for _ in 0..48 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            if group {
                let alive = unsafe { libc::kill(-pgrp, 0) } == 0;
                if !alive {
                    break;
                }
            } else if proc_gone(proc_root, pid, false) {
                break;
            }
        }
        let still_alive = if group {
            let group_alive = unsafe { libc::kill(-pgrp, 0) } == 0;
            group_alive
        } else {
            !proc_gone(proc_root, pid, false)
        };
        if still_alive {
            forced = true;
            let _ = unsafe { libc::kill(target, libc::SIGKILL) };
        }
        Ok(if forced { "KILL".to_string() } else { "TERM".to_string() })
    }
    #[cfg(not(unix))]
    {
        let _ = (proc_root, group);
        Err("仅 Android/Unix 支持结束进程".to_string())
    }
}

fn read_cpu_ticks(proc_dir: &Path) -> u64 {
    let Ok(stat) = fs::read_to_string(proc_dir.join("stat")) else {
        return 0;
    };
    let Some(end) = stat.rfind(')') else { return 0 };
    let rest: Vec<&str> = stat[end + 1..].split_whitespace().collect();
    // rest[0] = state(field 3)，utime 为 field 14 → rest[11]，stime 为 field 15 → rest[12]。
    let utime = rest.get(11).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let stime = rest.get(12).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    utime.saturating_add(stime)
}

fn read_cmdline(proc_dir: &Path) -> Option<String> {
    let bytes = fs::read(proc_dir.join("cmdline")).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let parts: Vec<String> = bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn escape_field(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// 读取 `/proc/net/tcp` 与 `/proc/net/tcp6` 中状态为 LISTEN(0A) 的端口，升序去重。
pub fn listening_ports(proc_root: &Path) -> String {
    let mut ports = BTreeSet::new();
    for name in ["tcp", "tcp6"] {
        let Ok(text) = fs::read_to_string(proc_root.join("net").join(name)) else {
            continue;
        };
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 4 || cols[3] != "0A" {
                continue;
            }
            if let Some(port_hex) = cols[1].rsplit(':').next() {
                if let Ok(port) = u16::from_str_radix(port_hex, 16) {
                    if port > 0 {
                        ports.insert(port);
                    }
                }
            }
        }
    }
    ports.into_iter().map(|p| p.to_string()).collect::<Vec<_>>().join("\n")
}

/// 危险命令静态识别：返回风险码（空串 = 未命中）。
pub fn command_risk(command: &str) -> String {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains(":(){") {
        return "fork_bomb".to_string();
    }
    for segment in lower.split([';', '&', '|', '\n']) {
        let seg = segment.trim();
        if seg.is_empty() {
            continue;
        }
        let risk = segment_risk(seg);
        if !risk.is_empty() {
            return risk;
        }
    }
    String::new()
}

fn segment_risk(seg: &str) -> String {
    let mut tokens: Vec<&str> = seg.split_whitespace().collect();
    loop {
        match tokens.first().copied() {
            Some("sudo") | Some("doas") | Some("env") => {
                tokens.remove(0);
                while tokens.first().is_some_and(|t| t.starts_with('-')) {
                    tokens.remove(0);
                }
            }
            _ => break,
        }
    }
    let Some(first) = tokens.first().copied() else {
        return String::new();
    };
    if first == "rm" || first.ends_with("/rm") {
        let recursive = tokens.iter().skip(1).any(|t| t.starts_with('-') && t.contains('r'));
        let force = tokens.iter().skip(1).any(|t| t.starts_with('-') && t.contains('f'));
        let has_root_target = tokens.iter().any(|t| matches!(*t, "/" | "/*" | "~" | "~/")) ||
            seg.contains("$home") ||
            tokens.iter().any(|t| t.trim_matches(|c| c == '"' || c == '\'') == "/");
        if recursive && force && has_root_target {
            return "rm_root".to_string();
        }
    }
    if first.starts_with("mkfs") || first.ends_with("/mkfs") {
        return "disk_write".to_string();
    }
    if matches!(first, "shutdown" | "reboot" | "poweroff" | "halt" | "init") {
        return "shutdown".to_string();
    }
    if (seg.contains("dd ") || seg.contains("dd\t")) && seg.contains("of=/dev/") {
        return "disk_write".to_string();
    }
    if first == "chmod" || first.ends_with("/chmod") {
        let recursive = tokens.iter().skip(1).any(|t| t.starts_with('-') && t.contains('r'));
        let has_root_target = tokens.iter().any(|t| matches!(*t, "/" | "/*" | "~"));
        if recursive && has_root_target {
            return "chmod_root".to_string();
        }
    }
    if seg.contains("> /dev/sd") || seg.contains(">/dev/sd") {
        return "disk_write".to_string();
    }
    String::new()
}

/// `ops::dispatch` 的统一子分发入口。
pub fn dispatch(
    op: &str,
    a: Option<&str>,
    b: Option<&str>,
    c: Option<&str>,
    d: Option<&str>,
) -> Option<Result<String, String>> {
    match op {
        "proc.snapshot" => Some((|| {
            let proc_root = a.filter(|s| !s.is_empty()).ok_or("procRoot 为空")?;
            let uid: u32 = b
                .filter(|s| !s.is_empty())
                .ok_or("uid 为空")?
                .parse()
                .map_err(|_| "uid 非整数".to_string())?;
            let self_pid: i32 = c
                .filter(|s| !s.is_empty())
                .unwrap_or("-1")
                .parse()
                .map_err(|_| "selfPid 非整数".to_string())?;
            Ok(snapshot_proc(Path::new(proc_root), uid, self_pid))
        })()),
        "proc.list" => Some((|| {
            let proc_root = a.filter(|s| !s.is_empty()).unwrap_or("/proc");
            let uid: u32 = b
                .filter(|s| !s.is_empty())
                .ok_or("uid 为空")?
                .parse()
                .map_err(|_| "uid 非整数".to_string())?;
            let self_pid: i32 = c
                .filter(|s| !s.is_empty())
                .unwrap_or("-1")
                .parse()
                .map_err(|_| "selfPid 非整数".to_string())?;
            Ok(list_processes(Path::new(proc_root), uid, self_pid))
        })()),
        "proc.kill" => Some((|| {
            let proc_root = a.filter(|s| !s.is_empty()).unwrap_or("/proc");
            let pid: i32 = b
                .filter(|s| !s.is_empty())
                .ok_or("pid 为空")?
                .parse()
                .map_err(|_| "pid 非整数".to_string())?;
            let group = matches!(c, Some("1" | "true" | "group"));
            let protected = d.unwrap_or("");
            let self_pid = std::process::id() as i32;
            kill_process(Path::new(proc_root), pid, group, protected, self_pid)
        })()),
        "net.listen_ports" => Some((|| {
            let proc_root = a.filter(|s| !s.is_empty()).unwrap_or("/proc");
            Ok(listening_ports(Path::new(proc_root)))
        })()),
        "term.command_risk" => Some((|| {
            let command = a.unwrap_or("");
            Ok(command_risk(command))
        })()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp(name: &str) -> std::path::PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("zd_wb_{name}_{n}"))
    }

    #[test]
    fn command_risk_flags_common_dangerous_commands() {
        assert_eq!(command_risk("rm -rf /"), "rm_root");
        assert_eq!(command_risk("rm -rf /*"), "rm_root");
        assert_eq!(command_risk("rm -rf ~"), "rm_root");
        assert_eq!(command_risk("sudo mkfs.ext4 /dev/sda1"), "disk_write");
        assert_eq!(command_risk("dd if=/dev/zero of=/dev/sda bs=1M"), "disk_write");
        assert_eq!(command_risk("chmod -R 777 /"), "chmod_root");
        assert_eq!(command_risk("shutdown -h now"), "shutdown");
        assert_eq!(command_risk(":(){ :|:& };:"), "fork_bomb");
        assert_eq!(command_risk(""), "");
        assert_eq!(command_risk("rm -rf /tmp/foo"), "");
        assert_eq!(command_risk("ls -la /"), "");
        assert_eq!(command_risk("chmod +x run.sh"), "");
        assert_eq!(command_risk("echo hello"), "");
    }

    #[test]
    fn listening_ports_reads_listen_only() {
        let root = tmp("net");
        fs::create_dir_all(root.join("net")).unwrap();
        let tcp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
 0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1 1 0\n\
 1: 0100007F:0CEA 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 2 1 0\n\
 2: 00000000:0050 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 3 1 0\n";
        fs::write(root.join("net/tcp"), tcp).unwrap();
        let ports = listening_ports(&root);
        assert_eq!(ports, "80\n8080");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn snapshot_proc_filters_uid_and_self() {
        let root = tmp("proc");
        let p1 = root.join("100");
        fs::create_dir_all(&p1).unwrap();
        fs::write(
            p1.join("status"),
            "Name:\tpython3\nUid:\t10123\t10123\t10123\t10123\nVmRSS:\t  2048 kB\n",
        )
        .unwrap();
        fs::write(
            p1.join("stat"),
            "100 (python3) S 1 100 100 0 -1 0 0 0 0 0 12 34 0 0 20 0 1 0 1 0 0 0\n",
        )
        .unwrap();
        fs::write(&p1.join("cmdline"), b"python3\0-m\0http.server\0").unwrap();
        let p2 = root.join("101");
        fs::create_dir_all(&p2).unwrap();
        fs::write(
            p2.join("status"),
            "Name:\tother\nUid:\t50000\t50000\t50000\t50000\nVmRSS:\t  4096 kB\n",
        )
        .unwrap();
        let out = snapshot_proc(&root, 10123, 999);
        assert_eq!(out, "100\tpython3\t2048\t46\tpython3 -m http.server");
        assert_eq!(snapshot_proc(&root, 10123, 100), "");
        let _ = fs::remove_dir_all(&root);
    }
}