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
    _d: Option<&str>,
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