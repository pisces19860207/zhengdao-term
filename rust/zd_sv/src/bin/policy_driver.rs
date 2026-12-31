// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! M2 policy/util 真机差分驱动（Rust 侧）。与 `tools/zd-sv/diff/run-policy-diff.sh`
//! 生成的 C harness（`zd_sv.c` 原样提取函数文本）按同一语料逐例对比。
//!
//! 语料协议（TAB 分隔；SET=配置行，其余为用例，按出现顺序编号）：
//! ```text
//! SET  rootfd=<int> | seatfd=<int> | pid=<int> | tid=<int> | dupret=<int|x>
//! SET  bind=<guest>|<host>|<fd>|<kind n|p|s>
//! SET  f2h=<fd>|<path-or-!>
//! self | <sub>                    → proc_self_subpath_allowed
//! suf  | <suf>                    → proc_suffix_allowed
//! sys  | <suf>                    → sys_suffix_allowed
//! flags| <int>                    → open_flags_need_write
//! gprot| <gp>                     → policy_guest_path_protected
//! lexnorm | <in>                  → zlex_norm        → ret|out
//! ltrim | <in>                    → proc_lex_trim_dots → ret|out
//! digits| <s>                     → proc_parse_fd_digits → ret|val
//! iint | <fd>                     → is_internal_fd   → 0|1
//! mbind| <path>                   → match_bind       → ret|idx|skip
//! claim| <fd>                     → claim_internal_fd_raw → ret|calls
//! pres | <kind>|<hostbind>|<name>|<dirfd> → policy_check_resolved → ret|ro
//! crange| <first>,<last>,<flags>  → close_range_skip_internal → ret|calls
//! gd64 | <fd>|<name1>,<name2>,... → getdents64_filter → out|names
//! ```

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use zd_sv::policy::{
    open_flags_need_write, policy_check_resolved, policy_guest_path_protected,
    proc_self_subpath_allowed, proc_suffix_allowed, sys_suffix_allowed,
};
use zd_sv::util::{
    claim_internal_fd_raw, close_range_skip_internal, getdents64_filter, proc_lex_trim_dots,
    proc_parse_fd_digits, zlex_norm, BindEntry, BindTable, ZD_BIND_NORMAL, ZD_BIND_PROC,
    ZD_BIND_SYS,
};

const DIRENT_NAME_OFF: usize = 19;

fn build_dirent_buffer(names: &[&[u8]], buf: &mut [u8]) -> usize {
    let mut off = 0usize;
    for (i, name) in names.iter().enumerate() {
        let reclen = (DIRENT_NAME_OFF + name.len() + 1) as u16;
        buf[off..off + 8].copy_from_slice(&(i as u64 + 1).to_le_bytes());
        buf[off + 8..off + 16].copy_from_slice(&(i as i64 + 1).to_le_bytes());
        buf[off + 16..off + 18].copy_from_slice(&reclen.to_le_bytes());
        buf[off + 18] = 4; // DT_DIR
        buf[off + DIRENT_NAME_OFF..off + DIRENT_NAME_OFF + name.len()]
            .copy_from_slice(name);
        buf[off + DIRENT_NAME_OFF + name.len()] = 0;
        off += reclen as usize;
    }
    off
}

fn parse_dirent_names(buf: &[u8], n: usize) -> Vec<String> {
    let mut names = Vec::new();
    let mut pos = 0usize;
    while pos + DIRENT_NAME_OFF <= n {
        let reclen =
            u16::from_le_bytes([buf[pos + 16], buf[pos + 17]]) as usize;
        if reclen < DIRENT_NAME_OFF + 1 || pos + reclen > n {
            break;
        }
        let end = pos + reclen;
        let mut j = pos + DIRENT_NAME_OFF;
        let start = j;
        while j < end && buf[j] != 0 {
            j += 1;
        }
        names.push(String::from_utf8_lossy(&buf[start..j]).into_owned());
        pos += reclen;
    }
    names
}

fn fmt_calls(calls: &[zd_sv::util::Gate6Call]) -> String {
    if calls.is_empty() {
        return "-".to_string();
    }
    calls
        .iter()
        .map(|c| format!("{}:{}:{}:{}", c.nr, c.a0, c.a1, c.a2))
        .collect::<Vec<_>>()
        .join(";")
}

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut w = std::io::BufWriter::new(stdout.lock());

    let mut table = BindTable {
        root_fd: -1,
        seat_fd: -1,
        binds: Vec::new(),
    };
    let mut pid: i32 = 0;
    let mut tid: i32 = 0;
    // dupret: None = 脚本化失败；Some(v) = fcntl 返回值
    let mut dupret: Option<i32> = None;
    let mut f2h: BTreeMap<i32, Option<Vec<u8>>> = BTreeMap::new();
    let mut case_no: usize = 0;

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts[0] == "SET" {
            let kv: Vec<&str> = parts[1].splitn(2, '=').collect();
            match kv[0] {
                "rootfd" => table.root_fd = kv[1].parse().unwrap_or(-1),
                "seatfd" => table.seat_fd = kv[1].parse().unwrap_or(-1),
                "pid" => pid = kv[1].parse().unwrap_or(0),
                "tid" => tid = kv[1].parse().unwrap_or(0),
                "dupret" => {
                    dupret = if kv[1] == "x" {
                        None
                    } else {
                        kv[1].parse().ok()
                    }
                }
                "bind" => {
                    let f: Vec<&str> = kv[1].split('|').collect();
                    table.binds.push(BindEntry {
                        guest: f[0].as_bytes().to_vec(),
                        host: f[1].as_bytes().to_vec(),
                        fd: f[2].parse().unwrap_or(-1),
                        kind: match f[3] {
                            "p" => ZD_BIND_PROC,
                            "s" => ZD_BIND_SYS,
                            _ => ZD_BIND_NORMAL,
                        },
                    });
                }
                "f2h" => {
                    let f: Vec<&str> = kv[1].splitn(2, '|').collect();
                    let fd: i32 = f[0].parse().unwrap_or(-1);
                    let val = if f[1] == "!" {
                        None
                    } else {
                        Some(f[1].as_bytes().to_vec())
                    };
                    f2h.insert(fd, val);
                }
                _ => {}
            }
            continue;
        }
        case_no += 1;
        let op = parts[0];
        let arg = parts.get(1).copied().unwrap_or("");
        let result = match op {
            "self" => {
                format!("{}", proc_self_subpath_allowed(arg.as_bytes(), tid))
            }
            "suf" => format!(
                "{}",
                proc_suffix_allowed(arg.as_bytes(), pid, tid, &table)
            ),
            "sys" => format!("{}", sys_suffix_allowed(arg.as_bytes())),
            "flags" => format!("{}", open_flags_need_write(arg.parse().unwrap_or(0))),
            "gprot" => format!("{}", policy_guest_path_protected(arg.as_bytes())),
            "lexnorm" | "ltrim" => {
                let mut out = [0u8; 2048];
                let ret = if op == "lexnorm" {
                    zlex_norm(arg.as_bytes(), &mut out)
                } else {
                    proc_lex_trim_dots(arg.as_bytes(), &mut out)
                };
                if ret == 0 {
                    let len = out.iter().position(|&b| b == 0).unwrap_or(out.len());
                    format!("{}|{}", ret, String::from_utf8_lossy(&out[..len]))
                } else {
                    format!("{}|-", ret)
                }
            }
            "digits" => match proc_parse_fd_digits(arg.as_bytes()) {
                Some(v) => format!("1|{}", v),
                None => "0|-1".to_string(),
            },
            "iint" => format!(
                "{}",
                table.is_internal_fd(arg.parse().unwrap_or(-1)) as i32
            ),
            "mbind" => match table.match_bind(arg.as_bytes()) {
                Some((idx, skip)) => format!("0|{}|{}", idx, skip),
                None => "-1|-1|0".to_string(),
            },
            "claim" => {
                let fd: i32 = arg.parse().unwrap_or(-1);
                let (ret, calls) = claim_internal_fd_raw(fd, dupret);
                format!("{}|{}", ret, fmt_calls(&calls))
            }
            "pres" => {
                let f: Vec<&str> = arg.split('|').collect();
                let kind = match f[0] {
                    "p" => ZD_BIND_PROC,
                    "s" => ZD_BIND_SYS,
                    _ => ZD_BIND_NORMAL,
                };
                let entry = BindEntry {
                    guest: b"/proc".to_vec(),
                    host: f[1].as_bytes().to_vec(),
                    fd: -1,
                    kind,
                };
                let name = f[2].as_bytes().to_vec();
                let dirfd: i32 = f[3].parse().unwrap_or(-1);
                let dir_host = f2h.get(&dirfd).cloned().flatten();
                match policy_check_resolved(&entry, dir_host.as_deref(), &name, &table) {
                    zd_sv::policy::PolicyCheck::Allowed { out_ro } => {
                        format!("0|{}", out_ro)
                    }
                    zd_sv::policy::PolicyCheck::Hidden => "-2|0".to_string(),
                }
            }
            "crange" => {
                let f: Vec<&str> = arg.split(',').collect();
                let first: u32 = f[0].parse().unwrap_or(0);
                let last: u32 = f[1].parse().unwrap_or(0);
                let flags: u32 = f[2].parse().unwrap_or(0);
                match close_range_skip_internal(&table, first, last, flags) {
                    zd_sv::util::CloseRangePlan::ErrEinval => "-22|-".to_string(),
                    zd_sv::util::CloseRangePlan::ErrEbadf => "-13|-".to_string(),
                    zd_sv::util::CloseRangePlan::Sequence(calls, ret) => {
                        format!("{}|{}", ret, fmt_calls(&calls))
                    }
                }
            }
            "gd64" => {
                let f: Vec<&str> = arg.splitn(2, '|').collect();
                let fd: i32 = f[0].parse().unwrap_or(-1);
                let names: Vec<&[u8]> = if f.len() > 1 && !f[1].is_empty() {
                    f[1].split(',').map(|s| s.as_bytes()).collect()
                } else {
                    Vec::new()
                };
                let host_path = f2h.get(&fd).cloned().flatten();
                let mut buf = vec![0u8; 4096];
                let mut built: Option<usize> = None;
                let out = getdents64_filter(host_path.as_deref(), &mut buf, &table, |b| {
                    match built.take() {
                        Some(n) => {
                            for (i, byte) in b.iter_mut().enumerate().take(4096) {
                                *byte = 0;
                            }
                            0
                        }
                        None => {
                            let n = build_dirent_buffer(&names, b);
                            built = Some(n);
                            n as isize
                        }
                    }
                });
                if out <= 0 {
                    format!("{}|-", out)
                } else {
                    let kept = parse_dirent_names(&buf, out as usize);
                    format!("{}|{}", out, kept.join(","))
                }
            }
            _ => "UNSUPPORTED".to_string(),
        };
        let _ = writeln!(w, "{}\t{}", case_no, result);
    }
}
