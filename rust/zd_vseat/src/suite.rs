// 证道终端第一方原型 · zd_vseat T35 A 真机探针套件（host 侧观察端/行规程驱动）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 第一方 Rust，零第三方 crate；仅用于 T35 A vseat 原型候选验证。
#![cfg(unix)]

use crate::ldisc::{LineDiscipline, OutputPost};
use crate::output::{TakeResult, DEFAULT_OUTPUT_CAP};
use crate::panes::{PaneError, PaneId, PaneManager};
use crate::seat::{
    Termios, ECHO, ECHOCTL, ECHOE, ECHOK, ECHOKE, ICANON, IEXTEN, ISIG, IUTF8, IXOFF, IXON, ONLCR,
    OPOST, VEOF, VERASE, VINTR, VKILL, VMIN, VQUIT, VREPRINT, VSUSP, VTIME, VWERASE,
};
use crate::unix::{
    describe_exit, read_self_seccomp_filters, spawn_test_canary, test_kill, Session, SessionConfig,
};
use std::os::unix::process::ExitStatusExt;
use std::time::{Duration, Instant};

pub struct BaseConfig {
    pub launcher: String,
    pub preload: String,
    pub root: String,
    pub binds: String,
    pub host_root: String,
    pub seat_file: String,
}

pub struct Suite {
    base: BaseConfig,
    host_filters: Option<u32>,
    failures: usize,
}

fn cfg_for(base: &BaseConfig, guest: &str, args: &[&str]) -> SessionConfig {
    SessionConfig {
        launcher: base.launcher.clone(),
        preload: base.preload.clone(),
        root: base.root.clone(),
        binds: base.binds.clone(),
        host_root: base.host_root.clone(),
        seat_file: base.seat_file.clone(),
        guest_path: guest.to_string(),
        guest_args: args.iter().map(|s| s.to_string()).collect(),
        extra_env: Vec::new(),
        cwd: "/".to_string(),
        cell_width: 0,
        cell_height: 0,
    }
}

fn sanitize(bytes: &[u8]) -> String {
    let raw = String::from_utf8_lossy(bytes).replace('\r', "");
    let mut out = String::with_capacity(raw.len());
    let mut it = raw.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            if it.peek() == Some(&'[') {
                it.next();
                for n in it.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && hay.len() >= needle.len()
        && hay.windows(needle.len()).any(|w| w == needle)
}

fn p0s_assert(ok: &mut bool, case: &str, name: &str, cond: bool) {
    if !cond {
        println!("ZD_VSEAT_ASSERT_FAIL {}:{}", case, name);
        *ok = false;
    }
}

/// True only for a live/non-zombie process whose session id matches `sid`.
/// `/proc/<pid>` existence alone cannot distinguish a zombie from a running
/// descendant, so alive checks must parse `/proc/<pid>/stat`.
fn p0s_proc_running_in_session(pid: i32, sid: i32) -> bool {
    if pid <= 1 || sid <= 1 {
        return false;
    }
    let text = match std::fs::read_to_string(format!("/proc/{}/stat", pid)) {
        Ok(t) => t,
        Err(_) => return false,
    };
    let close = match text.rfind(')') {
        Some(c) => c,
        None => return false,
    };
    let mut parts = text[close + 1..].split_whitespace();
    let state = parts.next().and_then(|s| s.bytes().next());
    let _ppid = parts.next();
    let _pgrp = parts.next();
    let psid = parts.next().and_then(|s| s.parse::<i32>().ok());
    matches!(state, Some(b'R' | b'S' | b'D' | b'T' | b't')) && psid == Some(sid)
}

fn p0s_zombie_children_of_self() -> usize {
    let self_pid = std::process::id() as i32;
    let mut n = 0usize;
    let dir = match std::fs::read_dir("/proc") {
        Ok(d) => d,
        Err(_) => return 0,
    };
    for ent in dir.flatten() {
        let name = ent.file_name();
        let name = name.to_string_lossy();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let text = match std::fs::read_to_string(format!("/proc/{}/stat", name)) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let close = match text.rfind(')') {
            Some(c) => c,
            None => continue,
        };
        let mut parts = text[close + 1..].split_whitespace();
        let state = parts.next().and_then(|s| s.bytes().next());
        let ppid = parts.next().and_then(|s| s.parse::<i32>().ok());
        if state == Some(b'Z') && ppid == Some(self_pid) {
            n += 1;
        }
    }
    n
}

fn parse_value_u32(text: &str, prefix: &str) -> Option<u32> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(prefix) {
            let tok = rest.split_whitespace().next()?;
            if let Ok(v) = tok.parse::<u32>() {
                return Some(v);
            }
        }
    }
    None
}

fn parse_value_i32(text: &str, prefix: &str) -> Option<i32> {
    parse_value_u32(text, prefix).map(|v| v as i32)
}

fn output_line<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.lines().find(|line| line.starts_with(prefix))
}

fn output_line_value(line: Option<&str>, line_prefix: &str) -> Option<i64> {
    let rest = line?.strip_prefix(line_prefix)?;
    rest.split_whitespace().next()?.parse::<i64>().ok()
}

fn output_line_field(line: Option<&str>, key: &str) -> Option<i64> {
    let line = line?;
    line.split_whitespace()
        .find_map(|tok| tok.strip_prefix(key)?.parse::<i64>().ok())
}

fn dump_transcript(name: &str, bytes: &[u8]) {
    println!("--ZD_VSEAT_TRANSCRIPT {}--", name);
    for line in sanitize(bytes).split('\n') {
        let l = line.trim_end();
        if !l.is_empty() {
            println!("{}", l);
        }
    }
    println!("--ZD_VSEAT_TRANSCRIPT_END {}--", name);
}

fn run_cmd_wait(s: &mut Session, cmd: &str, marker: &str, timeout_secs: u64) -> bool {
    let start = s.output_len();
    if s.feed(cmd.as_bytes()).is_err() || s.feed(b"\n").is_err() {
        return false;
    }
    s.wait_for_after(start, marker, Duration::from_secs(timeout_secs))
}

fn has_alt_enter(bytes: &[u8]) -> bool {
    contains_bytes(bytes, b"\x1b[?1049h")
        || contains_bytes(bytes, b"\x1b[?1047h")
        || contains_bytes(bytes, b"\x1b[?47h")
        || contains_bytes(bytes, b"\x1b[2J")
}

fn has_alt_exit(bytes: &[u8]) -> bool {
    contains_bytes(bytes, b"\x1b[?1049l")
        || contains_bytes(bytes, b"\x1b[?1047l")
        || contains_bytes(bytes, b"\x1b[?47l")
}

fn wait_parse_i32(s: &Session, start: usize, prefix: &str, timeout: Duration) -> Option<i32> {
    let deadline = Instant::now() + timeout;
    loop {
        let text = sanitize(&s.output_since(start));
        if let Some(v) = parse_value_i32(&text, prefix) {
            return Some(v);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

impl Suite {
    pub fn new(base: BaseConfig) -> Self {
        let host_filters = read_self_seccomp_filters();
        println!(
            "ZD_VSEAT_HOST_SECCOMP_FILTERS={}",
            host_filters
                .map(|v| v.to_string())
                .unwrap_or_else(|| "unknown".to_string())
        );
        Suite {
            base,
            host_filters,
            failures: 0,
        }
    }

    fn case(&mut self, name: &str, ok: bool) -> bool {
        println!(
            "ZD_VSEAT_CASE {}={}",
            name,
            if ok { "PASS" } else { "FAIL" }
        );
        if !ok {
            self.failures += 1;
        }
        ok
    }

    fn session(&self, guest: &str, args: &[&str]) -> Result<Session, String> {
        let cfg = cfg_for(&self.base, guest, args);
        Session::spawn(&cfg, false).map_err(|e| format!("spawn {}: {}", guest, e))
    }

    fn session_with_bad_seat(&self, guest: &str, args: &[&str]) -> Result<Session, String> {
        let cfg = cfg_for(&self.base, guest, args);
        Session::spawn_with_bad_seat_page(&cfg, false)
            .map_err(|e| format!("spawn {}: {}", guest, e))
    }

    fn session_with_partial_publish(&self, guest: &str, args: &[&str]) -> Result<Session, String> {
        let cfg = cfg_for(&self.base, guest, args);
        Session::spawn_with_partial_preexec_publish(&cfg, false)
            .map_err(|e| format!("spawn {}: {}", guest, e))
    }

    fn session_with_locked_seat(
        &self,
        guest: &str,
        args: &[&str],
    ) -> Result<Session, std::io::Error> {
        let cfg = cfg_for(&self.base, guest, args);
        Session::spawn_with_locked_seat_page(&cfg, false)
    }

    fn session_without_vseat(&self, guest: &str, args: &[&str]) -> Result<Session, String> {
        let cfg = cfg_for(&self.base, guest, args);
        Session::spawn_without_vseat(&cfg, false).map_err(|e| format!("spawn {}: {}", guest, e))
    }

    pub fn run_basic_and_static(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["check-basic"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(500));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("static_raw_basic", &bytes);
                let exit_ok = st.map(|e| e.success()).unwrap_or(false);
                let guest_filters = parse_value_u32(&text, "ZD_VSEAT_GUEST_SECCOMP_FILTERS=");
                let guest_pid = parse_value_i32(&text, "ZD_VSEAT_GUEST_PID=").unwrap_or(-1);
                let mut checks: Vec<(&str, bool)> = vec![
                    ("exit0", exit_ok),
                    ("basic_fails0", text.contains("ZD_VSEAT_BASIC_FAILS=0")),
                    ("basic_done", text.contains("ZD_VSEAT_BASIC_DONE=1")),
                    ("identity_match", text.contains("ZD_VSEAT_IDENTITY_MATCH=1")),
                    ("readlink0", text.contains("ZD_VSEAT_READLINK0=/dev/pts/0")),
                    (
                        "bionic_ttyname",
                        text.contains("ZD_VSEAT_BIONIC_TTYNAME_OK=1"),
                    ),
                    ("dev_tty_open", text.contains("ZD_VSEAT_DEVT_TTY_OPEN_OK=1")),
                    ("dev_pts0_open", text.contains("ZD_VSEAT_DEVPTS0_OPEN_OK=1")),
                    (
                        "stat_proc_fd",
                        text.contains("ZD_VSEAT_OK:stat_proc_self_fd0_identity"),
                    ),
                    ("statx", text.contains("ZD_VSEAT_OK:statx_pts0_identity")),
                    (
                        "badptr_efault",
                        text.contains("ZD_VSEAT_BASIC_PROCFD_BADPTR=1"),
                    ),
                    (
                        "unknown_ioctl_enotty",
                        text.contains("ZD_VSEAT_OK:unknown_seat_ioctl_ENOTTY"),
                    ),
                    (
                        "non_seat_ioctl",
                        text.contains("ZD_VSEAT_OK:non_seat_FIONBIO_passthrough"),
                    ),
                    (
                        "host_guest_pid_diff",
                        guest_pid > 1 && guest_pid != s.host_pid,
                    ),
                    (
                        "guest_seccomp_added",
                        match (guest_filters, self.host_filters) {
                            (Some(g), Some(h)) => g == h + 1,
                            _ => false,
                        },
                    ),
                    (
                        "no_host_root_leak",
                        !text.contains("/data/user/") && !text.contains("/data/app/"),
                    ),
                ];
                // Every ZD_VSEAT_OK line must be present for key raw-syscall markers.
                for key in [
                    "ZD_VSEAT_OK:TCGETS",
                    "ZD_VSEAT_OK:TIOCGWINSZ",
                    "ZD_VSEAT_OK:TIOCGPGRP",
                    "ZD_VSEAT_OK:TIOCGPTN",
                    "ZD_VSEAT_OK:readlink_proc_self_fd0",
                    "ZD_VSEAT_OK:fstat0_char_identity",
                    "ZD_VSEAT_OK:stat_pts0_char_identity",
                    "ZD_VSEAT_OK:fstat_stat_identity_match",
                ] {
                    checks.push((key, text.contains(key)));
                }
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL static_raw_basic:{}", n);
                        ok = false;
                    }
                }
                println!(
                    "ZD_VSEAT_STATIC_RAW_READINGS exit_ok={} basic_fails={} guest_filters={} host_filters={} guest_pid={} host_pid={}",
                    exit_ok,
                    parse_value_u32(&text, "ZD_VSEAT_BASIC_FAILS=").unwrap_or(999),
                    guest_filters.map(|v| v.to_string()).unwrap_or_else(|| "none".into()),
                    self.host_filters.map(|v| v.to_string()).unwrap_or_else(|| "none".into()),
                    guest_pid,
                    s.host_pid
                );
                if ok {
                    println!("ZD_VSEAT_STATIC_RAW_OK");
                    println!("ZD_VSEAT_TTY_IDENTITY_OK");
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL static_raw_basic spawn:{}", e);
                ok = false;
            }
        }
        self.case("static_raw_basic", ok)
    }

    pub fn run_crash_reap(&mut self) -> bool {
        let mut ok = true;
        let mut crash_status = String::from("none");
        match self.session("/tmp/zd_sv_vseat_test", &["crash"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                crash_status = match st {
                    Some(e) => {
                        let d = describe_exit(e);
                        println!("ZD_VSEAT_CRASH_EXIT={}", d);
                        d
                    }
                    None => {
                        println!("ZD_VSEAT_ASSERT_FAIL crash_reap: no exit status");
                        ok = false;
                        "none".into()
                    }
                };
                if !crash_status.starts_with("signal=") {
                    println!("ZD_VSEAT_ASSERT_FAIL crash_reap: expected signal status");
                    ok = false;
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL crash_reap spawn:{}", e);
                ok = false;
            }
        }
        // Host process must still be able to start/reap a normal guest after the crash.
        match self.session("/bin/echo", &["ZD_VSEAT_AFTER_CRASH_OK"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                if !(st.map(|e| e.success()).unwrap_or(false)
                    && text.contains("ZD_VSEAT_AFTER_CRASH_OK"))
                {
                    println!("ZD_VSEAT_ASSERT_FAIL crash_reap: follow-up guest failed");
                    ok = false;
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL crash_reap follow-up spawn:{}", e);
                ok = false;
            }
        }
        println!(
            "ZD_VSEAT_CRASH_REAP_OK={} crash_status={}",
            if ok { 1 } else { 0 },
            crash_status
        );
        if ok {
            println!("ZD_VSEAT_HOST_SURVIVED_OK");
        }
        self.case("crash_reap", ok)
    }

    pub fn run_exec_seat(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["exec-chain", "0"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(500));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("exec_seat", &bytes);
                let exit_ok = st.map(|e| e.success()).unwrap_or(false);
                let mut checks = vec![
                    ("exit0", exit_ok),
                    ("stage1", text.contains("ZD_VSEAT_EXEC_STAGE1_SEAT_OK=1")),
                    ("stage2", text.contains("ZD_VSEAT_EXEC_STAGE2_SEAT_OK=1")),
                    ("stage2_done", text.contains("ZD_VSEAT_EXEC_STAGE2_DONE=1")),
                    (
                        "final_verase",
                        text.contains("ZD_VSEAT_EXEC_FINAL_VERASE=127"),
                    ),
                    ("final_rows", text.contains("ZD_VSEAT_EXEC_FINAL_ROWS=41")),
                    ("final_cols", text.contains("ZD_VSEAT_EXEC_FINAL_COLS=99")),
                ];
                let snap = s.snapshot_state();
                let snap_ok = match &snap {
                    Ok(se) => {
                        se.winsize.rows == 41
                            && se.winsize.cols == 99
                            && se.termios.cc[VERASE] == 127
                    }
                    Err(_) => false,
                };
                checks.push(("host_seat_snapshot", snap_ok));
                let guest_pid = parse_value_i32(&text, "ZD_VSEAT_GUEST_PID=").unwrap_or(-1);
                if guest_pid > 1 && guest_pid == s.host_pid {
                    checks.push(("host_guest_pid_diff", false));
                }
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL exec_seat:{}", n);
                        ok = false;
                    }
                }
                match snap {
                    Ok(se) => println!(
                        "ZD_VSEAT_HOST_SEAT_SNAPSHOT rows={} cols={} verase={} fg_pgid={}",
                        se.winsize.rows, se.winsize.cols, se.termios.cc[VERASE], se.fg_pgid
                    ),
                    Err(e) => println!("ZD_VSEAT_HOST_SEAT_SNAPSHOT_ERR={}", e),
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL exec_seat spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_EXEC_SEAT_OK");
        }
        self.case("exec_seat", ok)
    }

    pub fn run_seat_lost(&mut self) -> bool {
        let mut ok = true;
        match self.session_with_bad_seat("/tmp/zd_sv_vseat_test", &["seat-fault-check"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(500));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("seat_lost_fault_injected", &bytes);
                let checks = vec![
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    (
                        "bridge_fd_closed",
                        text.contains("ZD_VSEAT_OK:lost_bridge_fd_closed"),
                    ),
                    ("fails0", text.contains("ZD_VSEAT_SEAT_LOST_FAILS=0")),
                    ("ioctl_eio", text.contains("ZD_VSEAT_OK:lost_TCGETS_EIO")),
                    ("fstat_eio", text.contains("ZD_VSEAT_OK:lost_fstat_EIO")),
                    (
                        "readlink_eio",
                        text.contains("ZD_VSEAT_OK:lost_readlink_EIO"),
                    ),
                    ("stat_eio", text.contains("ZD_VSEAT_OK:lost_stat_EIO")),
                    ("statx_eio", text.contains("ZD_VSEAT_OK:lost_statx_EIO")),
                    (
                        "open_devtty_eio",
                        text.contains("ZD_VSEAT_OK:lost_open_devtty_EIO"),
                    ),
                    (
                        "open_pts0_eio",
                        text.contains("ZD_VSEAT_OK:lost_open_pts0_EIO"),
                    ),
                    ("read_eio", text.contains("ZD_VSEAT_OK:lost_read_EIO")),
                    ("readv_eio", text.contains("ZD_VSEAT_OK:lost_readv_EIO")),
                    ("write_eio", text.contains("ZD_VSEAT_OK:lost_write_EIO")),
                    ("writev_eio", text.contains("ZD_VSEAT_OK:lost_writev_EIO")),
                    (
                        "tiocgsid_eio",
                        text.contains("ZD_VSEAT_OK:lost_TIOCGSID_EIO"),
                    ),
                    (
                        "tiocsctty_eio",
                        text.contains("ZD_VSEAT_OK:lost_TIOCSCTTY_EIO"),
                    ),
                    (
                        "helper_marker",
                        text.contains("ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK"),
                    ),
                    ("b4_fault_ok", text.contains("ZD_VSEAT_B4_SEAT_FAULT_OK=1")),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ];
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL seat_lost:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL seat_lost spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK");
        }
        self.case("seat_lost", ok)
    }

    pub fn run_close_range_exec(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["close-range-exec"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(10));
                let _ = s.wait_closed(Duration::from_millis(500));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("seat_close_range_exec", &bytes);
                let mut checks = vec![
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    (
                        "prep",
                        text.contains("ZD_VSEAT_CLOSE_RANGE_PREP=1 verase=8 rows=37 cols=111"),
                    ),
                    (
                        "close_range_rc0",
                        text.contains("ZD_VSEAT_CLOSE_RANGE_RC=0"),
                    ),
                    ("sh_tty", text.contains("ZD_VSEAT_CLOSE_RANGE_SH_TTY_OK=1")),
                    (
                        "sh_stty",
                        text.contains("ZD_VSEAT_CLOSE_RANGE_SH_STTY_OK=1"),
                    ),
                    ("after_ok", text.contains("ZD_VSEAT_CLOSE_RANGE_AFTER_OK=1")),
                    ("fails0", text.contains("ZD_VSEAT_CLOSE_RANGE_FAILS=0")),
                    ("tcgets_ok", text.contains("ZD_VSEAT_OK:close_range_TCGETS")),
                    (
                        "winsize_ok",
                        text.contains("ZD_VSEAT_OK:close_range_winsize"),
                    ),
                    (
                        "fg_pgid_ok",
                        text.contains("ZD_VSEAT_OK:close_range_fg_pgid"),
                    ),
                    (
                        "devtty_ok",
                        text.contains("ZD_VSEAT_OK:close_range_open_devtty"),
                    ),
                ];
                let snap_ok = s
                    .snapshot_state()
                    .map(|se| {
                        se.winsize.rows == 37
                            && se.winsize.cols == 111
                            && se.termios.cc[VERASE] == 8
                    })
                    .unwrap_or(false);
                checks.push(("host_snapshot", snap_ok));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL close_range_exec:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL close_range_exec spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_CLOSE_RANGE_EXEC_OK");
        }
        self.case("seat_close_range_exec", ok)
    }

    pub fn run_python_subprocess(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let prompt_seen = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                if prompt_seen.is_none() {
                    println!("ZD_VSEAT_ASSERT_FAIL py_subprocess: prompt timeout");
                    ok = false;
                }
                let cmd = r#"/usr/bin/python3 -c "import os, subprocess; p = subprocess.run(['/bin/sh', '-c', 'test -t 0 && echo ZD_VSEAT_SUBPROC_ISATTY_OK=1; tty | sed s/^/ZD_VSEAT_SUBPROC_CHILD_TTY=/; stty -a | grep -q icanon && echo ZD_VSEAT_SUBPROC_STTY_OK=1'], capture_output=True, text=True); print('ZD_VSEAT_SUBPROC_PARENT_TTY', os.isatty(0), os.ttyname(0)); print('ZD_VSEAT_SUBPROC_RC=' + str(p.returncode)); print(p.stdout)""#;
                let start = s.output_len();
                if s.feed(cmd.as_bytes()).is_err() || s.feed(b"\n").is_err() {
                    println!("ZD_VSEAT_ASSERT_FAIL py_subprocess: feed command");
                    ok = false;
                }
                let rc_seen =
                    s.wait_for_after(start, "ZD_VSEAT_SUBPROC_RC=0", Duration::from_secs(10));
                let child_seen =
                    s.wait_for_after(start, "ZD_VSEAT_SUBPROC_STTY_OK=1", Duration::from_secs(6));
                if !rc_seen || !child_seen {
                    println!(
                        "ZD_VSEAT_ASSERT_FAIL py_subprocess: rc_seen={} child_seen={}",
                        rc_seen, child_seen
                    );
                    ok = false;
                }
                let piece = sanitize(&s.output_since(start));
                let checks = [
                    (
                        "parent_tty",
                        piece.contains("ZD_VSEAT_SUBPROC_PARENT_TTY True /dev/pts/0"),
                    ),
                    (
                        "child_isatty",
                        piece.contains("ZD_VSEAT_SUBPROC_ISATTY_OK=1"),
                    ),
                    (
                        "child_ttyname",
                        piece.contains("ZD_VSEAT_SUBPROC_CHILD_TTY=/dev/pts/0"),
                    ),
                    ("child_stty", piece.contains("ZD_VSEAT_SUBPROC_STTY_OK=1")),
                    ("child_rc0", piece.contains("ZD_VSEAT_SUBPROC_RC=0")),
                ];
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL py_subprocess:{}", n);
                        ok = false;
                    }
                }
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                if !st.map(|e| e.success()).unwrap_or(false) {
                    println!("ZD_VSEAT_ASSERT_FAIL py_subprocess: bash exit");
                    ok = false;
                }
                let bytes = s.output_bytes();
                dump_transcript("seat_py_subprocess", &bytes);
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL py_subprocess spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_PY_SUBPROCESS_OK");
        }
        self.case("seat_py_subprocess", ok)
    }

    pub fn run_seat_fd_hidden(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["check-seat-hidden"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(500));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("seat_fd_hidden", &bytes);
                let checks = vec![
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("proc_fd_scan", text.contains("sees198=0 sees_ge900=0")),
                    (
                        "hidden_open",
                        text.contains("ZD_VSEAT_OK:hidden_open_proc_fd"),
                    ),
                    (
                        "env_absent",
                        text.contains("ZD_VSEAT_OK:hidden_bootstrap_env_absent"),
                    ),
                    (
                        "fcntl198_ebadf",
                        text.contains("ZD_VSEAT_OK:hidden_fcntl198_EBADF"),
                    ),
                    (
                        "close198_ebadf",
                        text.contains("ZD_VSEAT_OK:hidden_close198_EBADF"),
                    ),
                    (
                        "cloexec198_ebadf",
                        text.contains("ZD_VSEAT_OK:hidden_cloexec198_EBADF"),
                    ),
                    (
                        "dup198_ebadf",
                        text.contains("ZD_VSEAT_OK:hidden_dup198_EBADF"),
                    ),
                    (
                        "proc198_enoent",
                        text.contains("ZD_VSEAT_OK:hidden_proc_198_ENOENT"),
                    ),
                    (
                        "ioctl_after",
                        text.contains("ZD_VSEAT_OK:hidden_seat_ioctl_after_198"),
                    ),
                    (
                        "fstat_after",
                        text.contains("ZD_VSEAT_OK:hidden_seat_fstat_after_198"),
                    ),
                    ("fails0", text.contains("ZD_VSEAT_SEAT_FD_HIDDEN_FAILS=0")),
                    (
                        "helper_marker",
                        text.contains("ZD_VSEAT_SEAT_FD_HIDDEN_OK=1"),
                    ),
                ];
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL seat_fd_hidden:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL seat_fd_hidden spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_SEAT_FD_HIDDEN_OK");
        }
        self.case("seat_fd_hidden", ok)
    }

    pub fn run_winch(&mut self) -> bool {
        let mut ok = true;
        let mut host_winch_ok = false;
        match self.session("/tmp/zd_sv_vseat_test", &["winch"]) {
            Ok(mut s) => {
                if s.wait_for("ZD_VSEAT_WINCH_READY=1", Duration::from_secs(5)) {
                    if let Err(e) = s.resize(40, 100) {
                        println!("ZD_VSEAT_ASSERT_FAIL winch resize err={}", e);
                        ok = false;
                    }
                } else {
                    println!("ZD_VSEAT_ASSERT_FAIL winch: READY timeout");
                    ok = false;
                }
                if !s.wait_for("ZD_VSEAT_WINCH_OK=1", Duration::from_secs(5)) {
                    println!("ZD_VSEAT_ASSERT_FAIL winch: WINCH_OK timeout");
                    ok = false;
                }
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("winch_host", &bytes);
                if !(st.map(|e| e.success()).unwrap_or(false)
                    && text.contains("ZD_VSEAT_WINCH_OK=1 rows=40 cols=100"))
                {
                    ok = false;
                }
                let snap_ok = s
                    .snapshot_state()
                    .map(|se| se.winsize.rows == 40 && se.winsize.cols == 100)
                    .unwrap_or(false);
                if !snap_ok {
                    ok = false;
                    println!("ZD_VSEAT_ASSERT_FAIL winch: host snapshot mismatch");
                }
                host_winch_ok = ok;
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL winch spawn:{}", e);
                ok = false;
            }
        }
        match self.session("/tmp/zd_sv_vseat_test", &["winch-ioctl"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(6));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("winch_ioctl", &bytes);
                if !(st.map(|e| e.success()).unwrap_or(false)
                    && text.contains("ZD_VSEAT_WINCH_IOCTL_OK=1"))
                {
                    println!("ZD_VSEAT_ASSERT_FAIL winch_ioctl");
                    ok = false;
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL winch_ioctl spawn:{}", e);
                ok = false;
            }
        }
        if host_winch_ok && ok {
            println!("ZD_VSEAT_WINCH_OK");
            println!("ZD_VSEAT_WINCH_IOCTL_PASS=1");
        }
        self.case("winch", ok)
    }

    pub fn run_bash_interactive(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let mut transcript = Vec::new();
                let prompt_seen = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                println!("ZD_VSEAT_BASH_PROMPT_SEEN={}", prompt_seen.is_some());
                let step = |s: &mut Session, cmd: &str, wait: &str, t: u64| -> bool {
                    let start = s.output_len();
                    if s.feed(cmd.as_bytes()).is_err() {
                        return false;
                    }
                    if s.feed(b"\n").is_err() {
                        return false;
                    }
                    s.wait_for_after(start, wait, Duration::from_secs(t))
                };
                if !step(
                    &mut s,
                    "echo ZD_VSEAT_BASH_I_OK=1",
                    "ZD_VSEAT_BASH_I_OK=1",
                    4,
                ) {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: echo marker");
                    ok = false;
                }
                if !step(
                    &mut s,
                    "test -t 0 && echo ZD_VSEAT_BASH_ISATTY_OK=1",
                    "ZD_VSEAT_BASH_ISATTY_OK=1",
                    4,
                ) {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: test -t 0");
                    ok = false;
                }
                let tty_start = s.output_len();
                let _ = s.feed(b"echo \"ZD_VSEAT_TTY_CMD=$(tty)\"\n");
                if !s.wait_for_after(
                    tty_start,
                    "ZD_VSEAT_TTY_CMD=/dev/pts/0",
                    Duration::from_secs(4),
                ) {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: tty");
                    ok = false;
                }
                let stty_start = s.output_len();
                let _ = s.feed(b"stty -a\n");
                let stty_ok = s.wait_for_after(stty_start, "icanon", Duration::from_secs(4))
                    && s.wait_for_after(stty_start, "isig", Duration::from_secs(2))
                    && s.wait_for_after(stty_start, "echo", Duration::from_secs(2));
                if !stty_ok {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: stty -a");
                    ok = false;
                }
                let py_start = s.output_len();
                let _ = s.feed(
                    b"/usr/bin/python3 -c \"import os; print('ZD_VSEAT_PYTTY', os.isatty(0), os.ttyname(0), os.tcgetpgrp(0))\"\n",
                );
                let py_ok = s.wait_for_after(
                    py_start,
                    "ZD_VSEAT_PYTTY True /dev/pts/0 ",
                    Duration::from_secs(5),
                );
                let py_deadline = Instant::now() + Duration::from_secs(5);
                let py_pgrp_ok = loop {
                    let t = sanitize(&s.output_since(py_start));
                    if t.lines()
                        .find_map(|l| {
                            l.trim()
                                .strip_prefix("ZD_VSEAT_PYTTY True /dev/pts/0 ")
                                .and_then(|v| v.trim().parse::<i32>().ok())
                        })
                        .map(|p| p > 1)
                        .unwrap_or(false)
                    {
                        break true;
                    }
                    if Instant::now() >= py_deadline {
                        break false;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                };
                if !py_ok || !py_pgrp_ok {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: python tty");
                    ok = false;
                }
                // read with backspace editing: host canonical ldisc echoes and erases.
                let read_start = s.output_len();
                let _ = s.feed(b"read x; printf 'ZD_VSEAT_READ_RESULT=[%s]\\n' \"$x\"\n");
                std::thread::sleep(Duration::from_millis(250));
                let _ = s.feed(b"abX\x7fY\n");
                if !s.wait_for_after(
                    read_start,
                    "ZD_VSEAT_READ_RESULT=[abY]",
                    Duration::from_secs(5),
                ) {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: read result");
                    ok = false;
                }
                let read_chunk = s.output_since(read_start);
                let echo_ok = contains_bytes(&read_chunk, b"abX\x08 \x08Y");
                if !echo_ok {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: read echo/erase pattern");
                    ok = false;
                }
                if !step(
                    &mut s,
                    "echo ZD_VSEAT_DEVT_TTY_SHELL_OK=1 > /dev/tty",
                    "ZD_VSEAT_DEVT_TTY_SHELL_OK=1",
                    4,
                ) {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: /dev/tty write");
                    ok = false;
                }
                // Background job before Ctrl-C: must not be killed by foreground SIGINT.
                let bg_start = s.output_len();
                let _ = s.feed(b"sleep 20 & echo ZD_VSEAT_BG_STARTED=$!\n");
                if !s.wait_for_after(bg_start, "ZD_VSEAT_BG_STARTED=", Duration::from_secs(4)) {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: bg start");
                    ok = false;
                }
                let jobs_start = s.output_len();
                let _ = s.feed(b"jobs | sed 's/^/ZD_VSEAT_JOB: /'\n");
                let jobs_ok = s.wait_for_after(jobs_start, "ZD_VSEAT_JOB:", Duration::from_secs(4))
                    && s.wait_for_after(jobs_start, "sleep 20", Duration::from_secs(2));
                if !jobs_ok {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: jobs");
                    ok = false;
                }
                // Foreground sleep then Ctrl-C.
                let intr_start = s.output_len();
                let _ = s.feed(b"sleep 30\n");
                std::thread::sleep(Duration::from_millis(400));
                let t0 = Instant::now();
                let _ = s.feed(&[3]);
                std::thread::sleep(Duration::from_millis(400));
                let _ = s.feed(b"echo ZD_VSEAT_AFTER_INTR_OK=1\n");
                if !s.wait_for_after(
                    intr_start,
                    "ZD_VSEAT_AFTER_INTR_OK=1",
                    Duration::from_secs(5),
                ) {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: ctrl-c did not return prompt");
                    ok = false;
                }
                println!("ZD_VSEAT_INTR_ELAPSED_MS={}", t0.elapsed().as_millis());
                let after_start = s.output_len();
                let _ = s.feed(b"kill -0 %1 2>/dev/null && echo ZD_VSEAT_BG_ALIVE_AFTER_INTR=1\n");
                if !s.wait_for_after(
                    after_start,
                    "ZD_VSEAT_BG_ALIVE_AFTER_INTR=1",
                    Duration::from_secs(4),
                ) {
                    println!(
                        "ZD_VSEAT_ASSERT_FAIL bash: background job killed by foreground SIGINT"
                    );
                    ok = false;
                }
                let clean_start = s.output_len();
                let _ =
                    s.feed(b"kill %1 2>/dev/null; wait 2>/dev/null; echo ZD_VSEAT_BG_CLEANED=1\n");
                let _ =
                    s.wait_for_after(clean_start, "ZD_VSEAT_BG_CLEANED=1", Duration::from_secs(4));
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(400));
                if !st.map(|e| e.success()).unwrap_or(false) {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: exit status");
                    ok = false;
                }
                transcript.extend_from_slice(&s.output_bytes());
                let text = sanitize(&transcript);
                if text.contains("no job control")
                    || text.contains("cannot set terminal process group")
                    || text.contains("can't access tty")
                {
                    println!("ZD_VSEAT_ASSERT_FAIL bash: job control warning present");
                    ok = false;
                }
                dump_transcript("bash_interactive", &transcript);
                if ok {
                    println!("ZD_VSEAT_BASH_I_OK");
                    println!("ZD_VSEAT_INTR_OK");
                    println!("ZD_VSEAT_JOBS_OK");
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL bash spawn:{}", e);
                ok = false;
            }
        }
        self.case("bash_interactive", ok)
    }

    pub fn run_dash_interactive(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/dash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ "], Duration::from_secs(4));
                let a = s.output_len();
                let _ = s.feed(b"echo ZD_VSEAT_DASH_I_OK=1\n");
                if !s.wait_for_after(a, "ZD_VSEAT_DASH_I_OK=1", Duration::from_secs(4)) {
                    println!("ZD_VSEAT_ASSERT_FAIL dash: echo");
                    ok = false;
                }
                let b = s.output_len();
                let _ = s.feed(b"test -t 0 && echo ZD_VSEAT_DASH_ISATTY_OK=1\n");
                if !s.wait_for_after(b, "ZD_VSEAT_DASH_ISATTY_OK=1", Duration::from_secs(4)) {
                    println!("ZD_VSEAT_ASSERT_FAIL dash: test -t 0");
                    ok = false;
                }
                let c = s.output_len();
                let _ = s.feed(b"echo \"ZD_VSEAT_DASH_TTY=$(tty)\"\n");
                if !s.wait_for_after(c, "ZD_VSEAT_DASH_TTY=/dev/pts/0", Duration::from_secs(4)) {
                    println!("ZD_VSEAT_ASSERT_FAIL dash: tty");
                    ok = false;
                }
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("dash_interactive", &bytes);
                if text.contains("job control") {
                    println!("ZD_VSEAT_ASSERT_FAIL dash: job control warning");
                    ok = false;
                }
                if !st.map(|e| e.success()).unwrap_or(false) {
                    println!("ZD_VSEAT_ASSERT_FAIL dash: exit status");
                    ok = false;
                }
                if ok {
                    println!("ZD_VSEAT_DASH_I_OK");
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL dash spawn:{}", e);
                ok = false;
            }
        }
        self.case("dash_interactive", ok)
    }

    pub fn run_read_line_static(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["read-line"]) {
            Ok(mut s) => {
                std::thread::sleep(Duration::from_millis(200));
                let _ = s.feed(b"abX\x7fY\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                let echo_ok = contains_bytes(&bytes, b"abX\x08 \x08Y");
                let val_ok = text.contains("ZD_VSEAT_READ_LINE_VAL=[abY\n]")
                    && text.contains("ZD_VSEAT_READ_LINE_OK=1");
                if !(st.map(|e| e.success()).unwrap_or(false) && echo_ok && val_ok) {
                    println!(
                        "ZD_VSEAT_ASSERT_FAIL read_line_static echo={} val={}",
                        echo_ok, val_ok
                    );
                    ok = false;
                }
                dump_transcript("read_line_static", &bytes);
                if ok {
                    println!("ZD_VSEAT_READ_LINE_OK");
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL read_line_static spawn:{}", e);
                ok = false;
            }
        }
        self.case("read_line_static", ok)
    }

    pub fn run_termios_roundtrip(&mut self) -> bool {
        let mut ok = true;
        // 1) stty -a observable roundtrip via interactive bash.
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let start = s.output_len();
                let cmd = b"m1='ZD_VSEAT_B2_STTY_'MOD=; m2='ZD_VSEAT_B2_STTY_'REST=; saved=$(stty -g); stty min 3 time 2 -echoctl; stty -a | tr '\\n' ' ' | sed \"s/^/$m1 /\"; stty \"$saved\"; stty -a | tr '\\n' ' ' | sed \"s/^/$m2 /\"\n";
                let _ = s.feed(cmd);
                let got_mod =
                    s.wait_for_after(start, "ZD_VSEAT_B2_STTY_MOD= ", Duration::from_secs(5));
                let got_rest =
                    s.wait_for_after(start, "ZD_VSEAT_B2_STTY_REST= ", Duration::from_secs(5));
                let text = sanitize(&s.output_since(start));
                let mod_line = text
                    .lines()
                    .find(|l| l.contains("ZD_VSEAT_B2_STTY_MOD= "))
                    .unwrap_or("");
                let rest_line = text
                    .lines()
                    .find(|l| l.contains("ZD_VSEAT_B2_STTY_REST= "))
                    .unwrap_or("");
                let mod_ok = mod_line.contains("min = 3")
                    && mod_line.contains("time = 2")
                    && mod_line.contains("-echoctl");
                let rest_ok = rest_line.contains("min = 1")
                    && rest_line.contains("time = 0")
                    && rest_line.contains("echoctl");
                println!(
                    "ZD_VSEAT_B2_STTY_READING mod_seen={} rest_seen={} mod_ok={} rest_ok={} mod_len={} rest_len={}",
                    got_mod, got_rest, mod_ok, rest_ok, mod_line.len(), rest_line.len()
                );
                if !(got_mod && got_rest && mod_ok && rest_ok) {
                    println!("ZD_VSEAT_ASSERT_FAIL b2_termios_roundtrip:stty");
                    ok = false;
                }
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                if !st.map(|e| e.success()).unwrap_or(false) {
                    ok = false;
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_termios_roundtrip bash spawn:{}", e);
                ok = false;
            }
        }
        // 2) Raw ioctl roundtrip of every batch-2 cc field and flag; host snapshot oracle.
        match self.session("/tmp/zd_sv_vseat_test", &["termios-set"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("b2_termios_set", &bytes);
                let exit_ok = st.map(|e| e.success()).unwrap_or(false);
                let set_ok = text.contains("ZD_VSEAT_B2_TERMIOS_SET_OK=1");
                let raw_nl_ok = contains_bytes(&bytes, b"ZD_VSEAT_B2_TERMIOS_SET_OK=1\n")
                    && !contains_bytes(&bytes, b"ZD_VSEAT_B2_TERMIOS_SET_OK=1\r\n");
                let snap = s.snapshot_state();
                let snap_ok = match &snap {
                    Ok(se) => {
                        let t = &se.termios;
                        let l = t.lflag;
                        t.cc[VMIN] == 3
                            && t.cc[VTIME] == 2
                            && t.cc[VEOF] == 5
                            && t.cc[VERASE] == 8
                            && t.cc[VKILL] == 21
                            && t.cc[VWERASE] == 23
                            && t.cc[VREPRINT] == 18
                            && t.cc[VINTR] == 3
                            && t.cc[VQUIT] == 28
                            && t.cc[VSUSP] == 26
                            && (l & (ISIG | ICANON | ECHO)) == (ISIG | ICANON | ECHO)
                            && (l & (ECHOE | ECHOK | ECHOCTL | ECHOKE | IEXTEN)) == 0
                            && (t.oflag & OPOST) != 0
                            && (t.oflag & ONLCR) == 0
                    }
                    Err(_) => false,
                };
                for (n, v) in [
                    ("exit0", exit_ok),
                    ("set_ok", set_ok),
                    ("onlcr_off_raw_nl", raw_nl_ok),
                    ("host_snapshot", snap_ok),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_termios_roundtrip:{}", n);
                        ok = false;
                    }
                }
                if let Ok(se) = snap {
                    println!(
                        "ZD_VSEAT_B2_TERMIOS_SNAPSHOT vmin={} vtime={} vEOF={} verase={} vkill={} vwerase={} vrprnt={} lflag=0x{:x} oflag=0x{:x}",
                        se.termios.cc[VMIN],
                        se.termios.cc[VTIME],
                        se.termios.cc[VEOF],
                        se.termios.cc[VERASE],
                        se.termios.cc[VKILL],
                        se.termios.cc[VWERASE],
                        se.termios.cc[VREPRINT],
                        se.termios.lflag,
                        se.termios.oflag
                    );
                }
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL b2_termios_roundtrip helper spawn:{}",
                    e
                );
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_TERMIOS_ROUNDTRIP_OK");
        }
        self.case("b2_termios_roundtrip", ok)
    }

    pub fn run_termios_edit(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["termios-edit"]) {
            Ok(mut s) => {
                let mut checks: Vec<(&str, bool)> = Vec::new();
                let expect = [
                    (
                        b"abX\x7fY\n".as_slice(),
                        "ZD_VSEAT_B2_EDIT_LINE_0_LEN=4 HEX=6162590a",
                        "line0_erase",
                    ),
                    (
                        b"junk\x15ok\n".as_slice(),
                        "ZD_VSEAT_B2_EDIT_LINE_1_LEN=3 HEX=6f6b0a",
                        "line1_kill",
                    ),
                    (
                        b"one two\x17three\n".as_slice(),
                        "ZD_VSEAT_B2_EDIT_LINE_2_LEN=10 HEX=6f6e652074687265650a",
                        "line2_werase",
                    ),
                    (
                        b"par\x12tial\n".as_slice(),
                        "ZD_VSEAT_B2_EDIT_LINE_3_LEN=8 HEX=7061727469616c0a",
                        "line3_reprint",
                    ),
                ];
                let mut chunks: Vec<Vec<u8>> = Vec::new();
                for (idx, (feed, marker, name)) in expect.iter().enumerate() {
                    let start = s.output_len();
                    let _ = s.feed(feed);
                    let seen = s.wait_for_after(start, marker, Duration::from_secs(4));
                    chunks.push(s.output_since(start));
                    checks.push((name, seen));
                    if !seen {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_termios_edit:{} idx={}", name, idx);
                    }
                }
                checks.push((
                    "echo_erase_pattern",
                    contains_bytes(&chunks[0], b"abX\x08 \x08Y"),
                ));
                checks.push((
                    "echo_kill_pattern",
                    contains_bytes(&chunks[1], b"\x08 \x08\x08 \x08"),
                ));
                checks.push((
                    "echo_werase_pattern",
                    contains_bytes(&chunks[2], b"\x08 \x08"),
                ));
                checks.push((
                    "echo_reprint_pattern",
                    contains_bytes(&chunks[3], b"^R\r\npar"),
                ));
                let ready5 = s.wait_for("ZD_VSEAT_B2_EDIT_READY5=1", Duration::from_secs(4));
                let start5 = s.output_len();
                let _ = s.feed(&[1, b'\n']);
                let seen5 = s.wait_for_after(
                    start5,
                    "ZD_VSEAT_B2_EDIT_LINE_4_LEN=2 HEX=010a",
                    Duration::from_secs(4),
                );
                let chunk5 = s.output_since(start5);
                checks.push(("ready5", ready5));
                checks.push(("line4_echoctl_off_guest", seen5));
                checks.push((
                    "line4_echoctl_off_raw_echo",
                    contains_bytes(&chunk5, &[1]) && !contains_bytes(&chunk5, b"^A"),
                ));
                let st = s.wait_exit(Duration::from_secs(6));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("b2_termios_edit", &bytes);
                checks.push(("exit0", st.map(|e| e.success()).unwrap_or(false)));
                checks.push(("helper_ok", text.contains("ZD_VSEAT_B2_TERMIOS_EDIT_OK=1")));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_termios_edit:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_termios_edit spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_TERMIOS_EDIT_OK");
        }
        self.case("b2_termios_edit", ok)
    }

    pub fn run_vmin_vtime(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["vmin-vtime"]) {
            Ok(mut s) => {
                let mut checks: Vec<(&str, bool)> = Vec::new();
                checks.push((
                    "ready_m2t0",
                    s.wait_for("ZD_VSEAT_B2_VT_READY=m2t0", Duration::from_secs(4)),
                ));
                let _ = s.feed(b"a");
                std::thread::sleep(Duration::from_millis(180));
                let early = s.wait_for("ZD_VSEAT_B2_VT_M2T0_LEN", Duration::from_millis(20));
                checks.push(("m2t0_waits_for_min", !early));
                let _ = s.feed(b"b");
                checks.push((
                    "m2t0_two_bytes",
                    s.wait_for("ZD_VSEAT_B2_VT_M2T0_LEN=2 HEX=6162", Duration::from_secs(4)),
                ));
                checks.push((
                    "ready_m0t1",
                    s.wait_for("ZD_VSEAT_B2_VT_READY=m0t1", Duration::from_secs(4)),
                ));
                let t0 = Instant::now();
                let empty_ok = s.wait_for(
                    "ZD_VSEAT_B2_VT_M0T1_EMPTY_LEN=0 HEX=",
                    Duration::from_secs(4),
                );
                let empty_ms = t0.elapsed().as_millis() as u64;
                checks.push(("m0t1_timeout_zero", empty_ok && empty_ms >= 60));
                checks.push(("m0t1_timeout_not_huge", empty_ms <= 1500));
                println!("ZD_VSEAT_B2_VT_M0T1_EMPTY_MS={}", empty_ms);
                checks.push((
                    "ready_m0t1_data",
                    s.wait_for("ZD_VSEAT_B2_VT_READY=m0t1_data", Duration::from_secs(4)),
                ));
                let _ = s.feed(b"Z");
                checks.push((
                    "m0t1_data_returns",
                    s.wait_for(
                        "ZD_VSEAT_B2_VT_M0T1_DATA_LEN=1 HEX=5a",
                        Duration::from_secs(4),
                    ),
                ));
                checks.push((
                    "ready_m2t2",
                    s.wait_for("ZD_VSEAT_B2_VT_READY=m2t2", Duration::from_secs(4)),
                ));
                let t1 = Instant::now();
                let _ = s.feed(b"x");
                let partial_ok = s.wait_for(
                    "ZD_VSEAT_B2_VT_M2T2_PARTIAL_LEN=1 HEX=78",
                    Duration::from_secs(4),
                );
                let partial_ms = t1.elapsed().as_millis() as u64;
                checks.push(("m2t2_partial", partial_ok && partial_ms >= 120));
                checks.push(("m2t2_partial_not_huge", partial_ms <= 2000));
                println!("ZD_VSEAT_B2_VT_M2T2_PARTIAL_MS={}", partial_ms);
                checks.push((
                    "helper_ok",
                    s.wait_for("ZD_VSEAT_B2_VMIN_VTIME_HELPER_OK=1", Duration::from_secs(4)),
                ));
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                dump_transcript("b2_vmin_vtime", &bytes);
                checks.push(("exit0", st.map(|e| e.success()).unwrap_or(false)));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_vmin_vtime:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_vmin_vtime spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_VMIN_VTIME_OK");
        }
        self.case("b2_vmin_vtime", ok)
    }

    pub fn run_veof(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["veof"]) {
            Ok(mut s) => {
                let mut checks: Vec<(&str, bool)> = Vec::new();
                checks.push((
                    "ready_partial",
                    s.wait_for("ZD_VSEAT_B2_VEOF_READY=partial", Duration::from_secs(4)),
                ));
                let _ = s.feed(b"abc");
                std::thread::sleep(Duration::from_millis(80));
                let _ = s.feed(&[4]);
                checks.push((
                    "partial_eof_no_nl",
                    s.wait_for(
                        "ZD_VSEAT_B2_VEOF_PARTIAL_LEN=3 HEX=616263",
                        Duration::from_secs(4),
                    ),
                ));
                checks.push((
                    "ready_empty",
                    s.wait_for("ZD_VSEAT_B2_VEOF_READY=empty", Duration::from_secs(4)),
                ));
                let t0 = Instant::now();
                let _ = s.feed(&[4]);
                let empty_ok =
                    s.wait_for("ZD_VSEAT_B2_VEOF_EMPTY_LEN=0 HEX=", Duration::from_secs(4));
                let empty_ms = t0.elapsed().as_millis() as u64;
                checks.push(("empty_eof_returns_zero", empty_ok && empty_ms < 1000));
                println!("ZD_VSEAT_B2_VEOF_EMPTY_MS={}", empty_ms);
                checks.push((
                    "ready_after",
                    s.wait_for("ZD_VSEAT_B2_VEOF_READY=after", Duration::from_secs(4)),
                ));
                let _ = s.feed(b"after\n");
                checks.push((
                    "after_empty_eof_usable",
                    s.wait_for(
                        "ZD_VSEAT_B2_VEOF_AFTER_LEN=6 HEX=61667465720a",
                        Duration::from_secs(4),
                    ),
                ));
                checks.push((
                    "helper_ok",
                    s.wait_for("ZD_VSEAT_B2_VEOF_HELPER_OK=1", Duration::from_secs(4)),
                ));
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                dump_transcript("b2_veof", &bytes);
                checks.push(("exit0", st.map(|e| e.success()).unwrap_or(false)));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_veof:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_veof spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_VEOF_OK");
        }
        self.case("b2_veof", ok)
    }

    pub fn run_signals_b2(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["quit-wait"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B2_QUIT_READY=1", Duration::from_secs(4));
                let _ = s.feed(&[28]);
                let got = s.wait_for("ZD_VSEAT_B2_QUIT_SIGNAL_OK=1", Duration::from_secs(4));
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                dump_transcript("b2_signals_quit", &bytes);
                let checks = [
                    ("ready", ready),
                    ("vquit_signal", got),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                ];
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_signals:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_signals spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_SIGNALS_OK");
        }
        self.case("b2_signals", ok)
    }

    pub fn run_job_control(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let mut checks: Vec<(&str, bool)> = Vec::new();

                let pstart = s.output_len();
                let _ = s.feed(b"echo ZD_VSEAT_B2_BASH_PID=$$\n");
                let bash_pid =
                    wait_parse_i32(&s, pstart, "ZD_VSEAT_B2_BASH_PID=", Duration::from_secs(4))
                        .unwrap_or(-1);
                checks.push(("bash_pid", bash_pid > 1));
                checks.push((
                    "idle_fg_is_bash",
                    s.snapshot_state()
                        .map(|se| se.fg_pgid == bash_pid)
                        .unwrap_or(false),
                ));

                let bstart = s.output_len();
                let _ = s.feed(b"sleep 30 & echo ZD_VSEAT_B2_BG1=$!\n");
                let bg1 = wait_parse_i32(&s, bstart, "ZD_VSEAT_B2_BG1=", Duration::from_secs(4))
                    .unwrap_or(-1);
                checks.push(("bg_pid", bg1 > 1));
                checks.push((
                    "bg_keeps_bash_fg",
                    s.snapshot_state()
                        .map(|se| se.fg_pgid == bash_pid)
                        .unwrap_or(false),
                ));

                let fstart = s.output_len();
                let _ = s.feed(b"sh -c 'echo ZD_VSEAT_B2_FG_PID=$$; exec sleep 30'\n");
                let fg_pid =
                    wait_parse_i32(&s, fstart, "ZD_VSEAT_B2_FG_PID=", Duration::from_secs(4))
                        .unwrap_or(-1);
                std::thread::sleep(Duration::from_millis(250));
                checks.push(("fg_pid", fg_pid > 1 && fg_pid != bash_pid));
                checks.push((
                    "fg_switch_shared_pgid",
                    s.snapshot_state()
                        .map(|se| se.fg_pgid == fg_pid)
                        .unwrap_or(false),
                ));

                // Ctrl-Z: VSUSP -> host SIGTSTP to shared fg_pgid -> bash stops job & reclaims tty.
                let zpos = s.output_len();
                let _ = s.feed(&[26]);
                std::thread::sleep(Duration::from_millis(450));
                let after_susp = run_cmd_wait(
                    &mut s,
                    "echo ZD_VSEAT_B2_AFTER_\"SUSP=1\"",
                    "ZD_VSEAT_B2_AFTER_SUSP=1",
                    5,
                );
                checks.push(("ctrl_z_returns_shell", after_susp));
                std::thread::sleep(Duration::from_millis(120));
                checks.push((
                    "shell_reclaims_fg_after_stop",
                    s.snapshot_state()
                        .map(|se| se.fg_pgid == bash_pid)
                        .unwrap_or(false),
                ));
                let jstart = s.output_len();
                let _ = s.feed(b"jobs; echo ZD_VSEAT_B2_JOBS_\"DONE=1\"\n");
                let _ = s.wait_for_after(jstart, "ZD_VSEAT_B2_JOBS_DONE=1", Duration::from_secs(4));
                let jchunk = sanitize(&s.output_since(jstart));
                let stopped_seen = jchunk.contains("Stopped");
                println!(
                    "ZD_VSEAT_B2_JOB_JOBS_AFTER_SUSP stopped={} chunk_len={}",
                    stopped_seen,
                    jchunk.len()
                );
                checks.push(("jobs_shows_stopped", stopped_seen));

                let bgpos = s.output_len();
                let _ = s.feed(b"bg %+\n");
                std::thread::sleep(Duration::from_millis(450));
                let _ = s.feed(b"jobs; echo ZD_VSEAT_B2_JOBS_\"RUN=1\"\n");
                let _ = s.wait_for_after(bgpos, "ZD_VSEAT_B2_JOBS_RUN=1", Duration::from_secs(4));
                let runchunk = sanitize(&s.output_since(bgpos));
                let running_seen = runchunk.contains("Running");
                println!("ZD_VSEAT_B2_JOB_JOBS_AFTER_BG running={}", running_seen);
                checks.push(("bg_resumes_background", running_seen));
                checks.push((
                    "bg_keeps_bash_fg2",
                    s.snapshot_state()
                        .map(|se| se.fg_pgid == bash_pid)
                        .unwrap_or(false),
                ));

                let fgpos = s.output_len();
                let _ = s.feed(b"fg %+\n");
                std::thread::sleep(Duration::from_millis(300));
                checks.push((
                    "fg_resumes_shared_pgid",
                    s.snapshot_state()
                        .map(|se| se.fg_pgid == fg_pid)
                        .unwrap_or(false),
                ));
                let _ = s.feed(&[3]);
                std::thread::sleep(Duration::from_millis(400));
                let after_intr = run_cmd_wait(
                    &mut s,
                    "echo ZD_VSEAT_B2_AFTER_FG_\"INTR=1\"",
                    "ZD_VSEAT_B2_AFTER_FG_INTR=1",
                    5,
                );
                checks.push(("fg_ctrl_c_returns_shell", after_intr));
                std::thread::sleep(Duration::from_millis(120));
                checks.push((
                    "shell_reclaims_fg_after_intr",
                    s.snapshot_state()
                        .map(|se| se.fg_pgid == bash_pid)
                        .unwrap_or(false),
                ));
                let _ = s.feed(
                    b"kill %1 2>/dev/null; wait 2>/dev/null; echo ZD_VSEAT_B2_JOB_\"CLEAN=1\"\n",
                );
                let _ = s.wait_for_after(fgpos, "ZD_VSEAT_B2_JOB_CLEAN=1", Duration::from_secs(4));
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("b2_job_control", &bytes);
                checks.push(("exit0", st.map(|e| e.success()).unwrap_or(false)));
                checks.push((
                    "no_job_control_warning",
                    !text.contains("no job control")
                        && !text.contains("cannot set terminal process group"),
                ));
                let _ = zpos;
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_job_control:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_job_control spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_JOB_CONTROL_OK");
        }
        self.case("b2_job_control", ok)
    }

    pub fn run_bg_read_sigttin(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let mut checks: Vec<(&str, bool)> = Vec::new();
                let brace_start = s.output_len();
                run_cmd_wait(
                    &mut s,
                    "echo ZD_VSEAT_B2_BGREAD_\"BASH=$$\"",
                    "ZD_VSEAT_B2_BGREAD_BASH=",
                    4,
                );
                let bash_pid = wait_parse_i32(
                    &s,
                    brace_start,
                    "ZD_VSEAT_B2_BGREAD_BASH=",
                    Duration::from_secs(4),
                )
                .unwrap_or(-1);
                let start = s.output_len();
                let _ = s.feed(
                    b"/tmp/zd_sv_vseat_test bg-read & echo ZD_VSEAT_B2_BGREAD_\"STARTED=$!\"\n",
                );
                let started =
                    s.wait_for_after(start, "ZD_VSEAT_B2_BGREAD_STARTED=", Duration::from_secs(4));
                let ready = s.wait_for("ZD_VSEAT_B2_BG_READ_READY=1", Duration::from_secs(4));
                std::thread::sleep(Duration::from_millis(450));
                let jstart = s.output_len();
                let _ = s.feed(b"jobs; echo ZD_VSEAT_B2_BGREAD_\"JOBS=1\"\n");
                let _ =
                    s.wait_for_after(jstart, "ZD_VSEAT_B2_BGREAD_JOBS=1", Duration::from_secs(4));
                let jchunk = sanitize(&s.output_since(jstart));
                let stopped = jchunk.contains("Stopped");
                println!("ZD_VSEAT_B2_SIGTTIN_JOBS stopped={}", stopped);
                checks.push(("started", started));
                checks.push(("helper_ready", ready));
                checks.push(("background_read_stopped", stopped));
                checks.push((
                    "fg_still_bash",
                    s.snapshot_state()
                        .map(|se| se.fg_pgid == bash_pid)
                        .unwrap_or(false),
                ));
                let fstart = s.output_len();
                let _ = s.feed(b"fg %+\n");
                std::thread::sleep(Duration::from_millis(350));
                let _ = s.feed(b"hello\n");
                let resumed = s.wait_for_after(
                    fstart,
                    "ZD_VSEAT_B2_BG_READ_RESUMED_OK=1",
                    Duration::from_secs(5),
                );
                let data_ok = s.wait_for_after(
                    fstart,
                    "ZD_VSEAT_B2_BG_READ_LEN=6 HEX=68656c6c6f0a",
                    Duration::from_secs(4),
                );
                checks.push(("fg_resumes_read", resumed && data_ok));
                let done = run_cmd_wait(
                    &mut s,
                    "echo ZD_VSEAT_B2_BGREAD_\"DONE=1\"",
                    "ZD_VSEAT_B2_BGREAD_DONE=1",
                    5,
                );
                checks.push(("shell_after_job", done));
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                dump_transcript("b2_bg_read_sigttin", &bytes);
                checks.push(("exit0", st.map(|e| e.success()).unwrap_or(false)));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_sigttin:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_sigttin spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_SIGTTIN_OK");
        }
        self.case("b2_sigttin", ok)
    }

    pub fn run_tostop_sigttou(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let mut checks: Vec<(&str, bool)> = Vec::new();
                let start = s.output_len();
                let _ = s.feed(
                    b"/tmp/zd_sv_vseat_test bg-write & echo ZD_VSEAT_B2_TOSTOP_\"STARTED=$!\"\n",
                );
                let started =
                    s.wait_for_after(start, "ZD_VSEAT_B2_TOSTOP_STARTED=", Duration::from_secs(4));
                std::thread::sleep(Duration::from_millis(500));
                let snap = s.snapshot_state();
                let tostop_set = snap
                    .as_ref()
                    .map(|se| (se.termios.lflag & crate::seat::TOSTOP) != 0)
                    .unwrap_or(false);
                let fg_bash = snap.as_ref().map(|se| se.fg_pgid > 1).unwrap_or(false);
                println!(
                    "ZD_VSEAT_B2_TOSTOP_SNAPSHOT tostop={} fg={}",
                    tostop_set,
                    snap.as_ref().map(|se| se.fg_pgid).unwrap_or(-1)
                );
                let jstart = s.output_len();
                let _ = s.feed(b"jobs; echo ZD_VSEAT_B2_TOSTOP_\"JOBS=1\"\n");
                let _ =
                    s.wait_for_after(jstart, "ZD_VSEAT_B2_TOSTOP_JOBS=1", Duration::from_secs(4));
                let jchunk = sanitize(&s.output_since(jstart));
                let stopped = jchunk.contains("Stopped");
                println!("ZD_VSEAT_B2_SIGTTOU_JOBS stopped={}", stopped);
                checks.push(("started", started));
                checks.push(("tostop_visible_in_seat", tostop_set));
                checks.push(("fg_pgid_valid", fg_bash));
                checks.push(("background_write_stopped", stopped));
                let fstart = s.output_len();
                let _ = s.feed(b"fg %+\n");
                let resumed = s.wait_for_after(
                    fstart,
                    "ZD_VSEAT_B2_BG_WRITE_RESUMED_OK=1",
                    Duration::from_secs(5),
                );
                checks.push(("fg_resumes_write", resumed));
                let done = run_cmd_wait(
                    &mut s,
                    "echo ZD_VSEAT_B2_TOSTOP_\"DONE=1\"",
                    "ZD_VSEAT_B2_TOSTOP_DONE=1",
                    5,
                );
                checks.push(("shell_after_job", done));
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                dump_transcript("b2_tostop_sigttou", &bytes);
                checks.push(("exit0", st.map(|e| e.success()).unwrap_or(false)));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_sigttou_tostop:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_sigttou_tostop spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_SIGTTOU_TOSTOP_OK");
        }
        self.case("b2_sigttou_tostop", ok)
    }

    pub fn run_bg_tcsetpgrp(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let mut checks: Vec<(&str, bool)> = Vec::new();
                let start = s.output_len();
                let _ = s.feed(
                    b"/tmp/zd_sv_vseat_test bg-tcsetpgrp & echo ZD_VSEAT_B2_TCSET_\"STARTED=$!\"\n",
                );
                let started =
                    s.wait_for_after(start, "ZD_VSEAT_B2_TCSET_STARTED=", Duration::from_secs(4));
                let ready = s.wait_for("ZD_VSEAT_B2_BG_TCSET_READY=1", Duration::from_secs(4));
                std::thread::sleep(Duration::from_millis(450));
                let jstart = s.output_len();
                let _ = s.feed(b"jobs; echo ZD_VSEAT_B2_TCSET_\"JOBS=1\"\n");
                let _ =
                    s.wait_for_after(jstart, "ZD_VSEAT_B2_TCSET_JOBS=1", Duration::from_secs(4));
                let jchunk = sanitize(&s.output_since(jstart));
                let stopped = jchunk.contains("Stopped");
                println!("ZD_VSEAT_B2_BG_TCSET_JOBS stopped={}", stopped);
                checks.push(("started", started));
                checks.push(("helper_ready", ready));
                checks.push(("background_tcsetpgrp_stopped", stopped));
                let fstart = s.output_len();
                let _ = s.feed(b"fg %+\n");
                let resumed = s.wait_for_after(
                    fstart,
                    "ZD_VSEAT_B2_BG_TCSET_RESUMED_OK=1",
                    Duration::from_secs(5),
                );
                checks.push(("fg_resumes_tcsetpgrp", resumed));
                let done = run_cmd_wait(
                    &mut s,
                    "echo ZD_VSEAT_B2_TCSET_\"DONE=1\"",
                    "ZD_VSEAT_B2_TCSET_DONE=1",
                    5,
                );
                checks.push(("shell_after_job", done));
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                dump_transcript("b2_bg_tcsetpgrp", &bytes);
                checks.push(("exit0", st.map(|e| e.success()).unwrap_or(false)));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_bg_tcsetpgrp:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_bg_tcsetpgrp spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B2_BG_TCSETPGRP_OK");
        }
        self.case("b2_bg_tcsetpgrp", ok)
    }

    fn run_tui_program(&mut self, kind: &str, duration_ms: u64) -> bool {
        let label = kind.to_uppercase();
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let mut checks: Vec<(String, bool)> = Vec::new();
                let bash_start = s.output_len();
                run_cmd_wait(
                    &mut s,
                    "echo ZD_VSEAT_B2_TUI_\"BASH=$$\"",
                    "ZD_VSEAT_B2_TUI_BASH=",
                    4,
                );
                let bash_pid = wait_parse_i32(
                    &s,
                    bash_start,
                    "ZD_VSEAT_B2_TUI_BASH=",
                    Duration::from_secs(4),
                )
                .unwrap_or(-1);
                checks.push(("bash_pid".into(), bash_pid > 1));
                if kind == "less" {
                    let setup = "i=1; while [ $i -le 400 ]; do echo ZD_VSEAT_B2_LESS_LINE_$i; i=$((i+1)); done > /tmp/zd_vseat_b2_less.txt; echo ZD_VSEAT_B2_LESS_FILE_\"READY=1\"\n";
                    let _ = s.feed(setup.as_bytes());
                    let ready = s.wait_for("ZD_VSEAT_B2_LESS_FILE_READY=1", Duration::from_secs(6));
                    checks.push(("less_file_ready".into(), ready));
                }
                let launch = if kind == "watch" {
                    "watch -n 1 -t 'echo ZD_VSEAT_B2_WATCH_$(date +%s%N)'\n"
                } else {
                    "less /tmp/zd_vseat_b2_less.txt\n"
                };
                let t_start = Instant::now();
                let start = s.output_len();
                let _ = s.feed(launch.as_bytes());
                std::thread::sleep(Duration::from_secs(2));
                let raw_initial = s.output_since(start);
                let enter_ok = has_alt_enter(&raw_initial);
                let initial_len = raw_initial.len();
                let snap = s.snapshot_state();
                let tui_pgid = snap.as_ref().map(|se| se.fg_pgid).unwrap_or(-1);
                let fg_tui = tui_pgid > 1 && tui_pgid != bash_pid;
                let lflag_snap = snap.as_ref().map(|se| se.termios.lflag).unwrap_or(0);
                println!(
                    "ZD_VSEAT_B2_TUI_{}_START enter_fullscreen={} initial_bytes={} fg_pgid={} bash_pid={} lflag=0x{:x} isig={}",
                    label,
                    enter_ok,
                    initial_len,
                    tui_pgid,
                    bash_pid,
                    lflag_snap,
                    (lflag_snap & ISIG) != 0
                );
                checks.push(("tui_fg_pgid".into(), fg_tui));
                checks.push(("fullscreen_enter".into(), enter_ok));
                checks.push(("initial_output".into(), initial_len > 32));
                if kind == "watch" {
                    checks.push((
                        "watch_frame_initial".into(),
                        contains_bytes(&raw_initial, b"ZD_VSEAT_B2_WATCH_"),
                    ));
                }

                // Ctrl-Z suspend and fg resume while full-screen program is running.
                let susp_start = s.output_len();
                let _ = s.feed(&[26]);
                std::thread::sleep(Duration::from_millis(500));
                let susp_cmd = run_cmd_wait(
                    &mut s,
                    "jobs; echo ZD_VSEAT_B2_TUI_SUSP_\"OK=1\"",
                    "ZD_VSEAT_B2_TUI_SUSP_OK=1",
                    5,
                );
                let susp_chunk = sanitize(&s.output_since(susp_start));
                let stopped = susp_chunk.contains("Stopped");
                std::thread::sleep(Duration::from_millis(120));
                let reclaim_ok = s
                    .snapshot_state()
                    .map(|se| se.fg_pgid == bash_pid)
                    .unwrap_or(false);
                println!(
                    "ZD_VSEAT_B2_TUI_{}_SUSPEND shell={} stopped={} reclaim={}",
                    label, susp_cmd, stopped, reclaim_ok
                );
                checks.push(("ctrl_z_prompt".into(), susp_cmd));
                checks.push(("ctrl_z_stopped".into(), stopped));
                checks.push(("ctrl_z_reclaim_fg".into(), reclaim_ok));

                let resume_start = s.output_len();
                let _ = s.feed(b"fg %+\n");
                std::thread::sleep(Duration::from_millis(1200));
                let resume_bytes = s.output_since(resume_start);
                let resume_fg_ok = s
                    .snapshot_state()
                    .map(|se| se.fg_pgid == tui_pgid)
                    .unwrap_or(false);
                let resume_output_ok = !resume_bytes.is_empty();
                println!(
                    "ZD_VSEAT_B2_TUI_{}_RESUME bytes={} fg_ok={}",
                    label,
                    resume_bytes.len(),
                    resume_fg_ok
                );
                checks.push(("resume_output".into(), resume_output_ok));
                checks.push(("resume_fg_pgid".into(), resume_fg_ok));

                let mut keys_sent = 0u32;
                let mut key_output_growth = 0u32;
                let mut resizes = 0u32;
                let mut resize_snap_ok = 0u32;
                let mut resize_grew = 0u32;
                let mut last_resize = Instant::now();
                let mut step = 0u32;
                while t_start.elapsed() < Duration::from_millis(duration_ms) {
                    let before = s.output_len();
                    if kind == "less" {
                        let _ = s.feed(if step.is_multiple_of(2) { b" " } else { b"b" });
                        keys_sent += 1;
                    }
                    std::thread::sleep(Duration::from_millis(1500));
                    if s.output_len() > before {
                        key_output_growth += 1;
                    }
                    if last_resize.elapsed() >= Duration::from_secs(16) {
                        let sizes = [(30u16, 100u16), (34, 108), (28, 92), (38, 118)];
                        let (r, c) = sizes[(resizes as usize) % sizes.len()];
                        let rbefore = s.output_len();
                        let _ = s.resize(r, c);
                        std::thread::sleep(Duration::from_millis(1000));
                        let sok = s
                            .snapshot_state()
                            .map(|se| se.winsize.rows == r && se.winsize.cols == c)
                            .unwrap_or(false);
                        let grew = s.output_len() > rbefore;
                        if sok {
                            resize_snap_ok += 1;
                        }
                        if grew {
                            resize_grew += 1;
                        }
                        resizes += 1;
                        last_resize = Instant::now();
                        println!(
                            "ZD_VSEAT_B2_TUI_{}_RESIZE n={} rows={} cols={} snap={} grew={}",
                            label, resizes, r, c, sok, grew
                        );
                    }
                    step += 1;
                }
                let elapsed_ms = t_start.elapsed().as_millis() as u64;
                checks.push(("duration_ge_2min".into(), elapsed_ms >= 120_000));
                if kind == "less" {
                    checks.push(("keys_sent".into(), keys_sent >= 10));
                }
                checks.push(("output_growth".into(), key_output_growth >= 5));
                checks.push(("resizes".into(), resizes >= 3));
                checks.push(("resize_snapshot".into(), resize_snap_ok == resizes));
                checks.push(("resize_redraw".into(), resize_grew >= 2));

                let qpos = s.output_len();
                let exit_key: &[u8] = if kind == "watch" { &[3] } else { b"q" };
                let _ = s.feed(exit_key);
                std::thread::sleep(Duration::from_millis(800));
                let exit_ok = run_cmd_wait(
                    &mut s,
                    "echo ZD_VSEAT_B2_TUI_EXIT_\"OK=1\"",
                    "ZD_VSEAT_B2_TUI_EXIT_OK=1",
                    6,
                );
                std::thread::sleep(Duration::from_millis(120));
                let exit_fg_ok = s
                    .snapshot_state()
                    .map(|se| se.fg_pgid == bash_pid)
                    .unwrap_or(false);
                let raw_all = s.output_bytes();
                let exit_bytes = s.output_since(qpos);
                let alt_exit = has_alt_exit(&exit_bytes) || has_alt_exit(&raw_all);
                let text_all = sanitize(&raw_all);
                let max_less_line = text_all
                    .split("ZD_VSEAT_B2_LESS_LINE_")
                    .skip(1)
                    .filter_map(|r| {
                        r.chars()
                            .take_while(|c| c.is_ascii_digit())
                            .collect::<String>()
                            .parse::<u32>()
                            .ok()
                    })
                    .max()
                    .unwrap_or(0);
                if kind == "less" {
                    println!("ZD_VSEAT_B2_TUI_LESS_MAX_LINE={}", max_less_line);
                    checks.push(("less_input_scrolled".into(), max_less_line >= 40));
                }
                println!(
                    "ZD_VSEAT_B2_TUI_{}_SUMMARY elapsed_ms={} keys={} key_growth={} resizes={} snap_ok={} resize_grew={} exit_fullscreen={} max_less_line={}",
                    label,
                    elapsed_ms,
                    keys_sent,
                    key_output_growth,
                    resizes,
                    resize_snap_ok,
                    resize_grew,
                    alt_exit,
                    max_less_line
                );
                checks.push(("q_returns_shell".into(), exit_ok));
                checks.push(("exit_reclaims_fg".into(), exit_fg_ok));
                checks.push(("exit_fullscreen_restore".into(), alt_exit));
                let _ = s.wait_for_after(qpos, "ZD_VSEAT_B2_TUI_EXIT_OK=1", Duration::from_secs(2));
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                checks.push((
                    "bash_exit0".into(),
                    st.map(|e| e.success()).unwrap_or(false),
                ));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b2_tui_{}:{}", kind, n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b2_tui_{} spawn:{}", kind, e);
                ok = false;
            }
        }
        self.case(&format!("b2_tui_{}", kind), ok)
    }

    pub fn run_tui_watch(&mut self) -> bool {
        let ok = self.run_tui_program("watch", 125_000);
        if ok {
            println!("ZD_VSEAT_B2_TUI_WATCH_OK");
        }
        ok
    }

    pub fn run_tui_less(&mut self) -> bool {
        let ok = self.run_tui_program("less", 125_000);
        if ok {
            println!("ZD_VSEAT_B2_TUI_LESS_OK");
        }
        ok
    }

    pub fn run_b3_session_ctty(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["session-ctty"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                dump_transcript("b3_session_ctty", &bytes);
                let text = sanitize(&bytes);
                let pid = parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_PID=").unwrap_or(-1);
                let pgid = parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_PGID=").unwrap_or(-1);
                let sid = parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_SID=").unwrap_or(-1);
                let sid_pid =
                    parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_GETSID_PID=").unwrap_or(-1);
                let raw_sid =
                    parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_TIOCGSID_RAW_RET=").unwrap_or(-1);
                let libc_sid =
                    parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_TCGETSID_LIBC=").unwrap_or(-1);
                let fg_pgid = parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_FG_PGID=").unwrap_or(-1);
                let child_pid =
                    parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_CHILD_PID=").unwrap_or(-1);
                let child_sid =
                    parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_CHILD_SID=").unwrap_or(-1);
                let child_pgid =
                    parse_value_i32(&text, "ZD_VSEAT_B3_SESSION_CHILD_PGID=").unwrap_or(-1);
                let mut checks: Vec<(&str, bool)> = vec![
                    ("pid_gt1", pid > 1),
                    (
                        "pid_pgid_sid_getsid",
                        pid > 1 && pid == pgid && pid == sid && pid == sid_pid,
                    ),
                    (
                        "self_setsid_eperm",
                        text.contains("ZD_VSEAT_B3_SESSION_SELF_SETSID_RET=-1 ERRNO=1"),
                    ),
                    (
                        "self_tiocsctty_ok",
                        text.contains("ZD_VSEAT_B3_SESSION_TIOCSCTTY_SELF_RET=0 ERRNO=0"),
                    ),
                    (
                        "tiocgsid_raw",
                        raw_sid == 0 && text.contains(&format!("SID={} ERRNO=0", pid)),
                    ),
                    ("tcgetsid_libc", libc_sid == pid),
                    (
                        "dev_tty_reopen",
                        text.contains("ZD_VSEAT_B3_SESSION_DEVT_TTY_FD=")
                            && text.contains(&format!("OK=1 SID={}", pid)),
                    ),
                    ("fg_pgrp", fg_pgid == pid),
                    (
                        "fg_report_ok",
                        text.contains("ZD_VSEAT_OK:fg_pgrp_is_session_leader"),
                    ),
                    (
                        "child_same_session",
                        child_pid > 1 && child_pid != pid && child_sid == pid,
                    ),
                    ("child_inherits_parent_pgrp", child_pgid == pid),
                    (
                        "child_setsid_eperm",
                        text.contains("ZD_VSEAT_B3_SESSION_CHILD_SETSID_RET=-1 ERRNO=1"),
                    ),
                    (
                        "child_tiocsctty_eperm",
                        text.contains("ZD_VSEAT_B3_SESSION_CHILD_TIOCSCTTY_RET=-1 ERRNO=1"),
                    ),
                    ("no_helper_fail", !text.contains("ZD_VSEAT_FAIL:")),
                    (
                        "helper_ok",
                        text.contains("ZD_VSEAT_B3_SESSION_CTTY_HELPER_OK=1"),
                    ),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                ];
                for name in [
                    "session_leader_sid_pgid_pid",
                    "setsid_denied_EPERM",
                    "setsid_leaves_sid",
                    "tiocsctty_leader_idempotent",
                    "tiocgsid_matches_session",
                    "tcgetsid_libc_matches_session",
                    "dev_tty_reopen_session_identity",
                    "session_child_reaped",
                    "session_parent_fg_unchanged_after_child",
                ] {
                    checks.push((name, text.contains(&format!("ZD_VSEAT_OK:{}", name))));
                }
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b3_session_ctty:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b3_session_ctty spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B3_SESSION_CTTY_OK");
        }
        self.case("b3_session_ctty", ok)
    }

    pub fn run_b3_veof_multi(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let mut checks: Vec<(&str, bool)> = Vec::new();
                let start = s.output_len();
                let _ = s.feed(b"/tmp/zd_sv_vseat_test veof-multi\n");
                checks.push((
                    "helper_ready",
                    s.wait_for_after(
                        start,
                        "ZD_VSEAT_B3_VEOF_MULTI_READY=1",
                        Duration::from_secs(4),
                    ),
                ));
                let _ = s.feed(&[4, 4]);
                let first = s.wait_for_after(
                    start,
                    "ZD_VSEAT_B3_VEOF_MULTI_FIRST_RET=0 ERRNO=0",
                    Duration::from_secs(3),
                );
                let second = s.wait_for_after(
                    start,
                    "ZD_VSEAT_B3_VEOF_MULTI_SECOND_RET=0 ERRNO=0",
                    Duration::from_secs(3),
                );
                checks.push(("first_empty_eof", first));
                checks.push(("second_empty_eof_not_coalesced", second));
                let _ = s.feed(b"tail\n");
                checks.push((
                    "tail_after_two_eof",
                    s.wait_for_after(
                        start,
                        "ZD_VSEAT_B3_VEOF_MULTI_TAIL_RET=5 ERRNO=0 TAIL=7461696c0a",
                        Duration::from_secs(4),
                    ),
                ));
                checks.push((
                    "helper_ok",
                    s.wait_for("ZD_VSEAT_B3_VEOF_MULTI_HELPER_OK=1", Duration::from_secs(4)),
                ));
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                dump_transcript("b3_veof_multi", &bytes);
                checks.push(("exit0", st.map(|e| e.success()).unwrap_or(false)));
                for (n, v) in &checks {
                    if !*v {
                        println!("ZD_VSEAT_ASSERT_FAIL b3_veof_multi:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b3_veof_multi spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B3_VEOF_MULTI_OK");
        }
        self.case("b3_veof_multi", ok)
    }

    pub fn run_b3_readv_semantics(&mut self) -> bool {
        let mut ok = true;

        // 1) non-canonical VMIN=2 VTIME=0 across two iovecs: wait for both bytes.
        let mut min_ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let start = s.output_len();
                let _ = s.feed(b"/tmp/zd_sv_vseat_test readv-min\n");
                let ready = s.wait_for_after(
                    start,
                    "ZD_VSEAT_B3_READV_MIN_READY=1",
                    Duration::from_secs(4),
                );
                let rstart = s.output_len();
                let _ = s.feed(b"x");
                std::thread::sleep(Duration::from_millis(180));
                let early =
                    sanitize(&s.output_since(rstart)).contains("ZD_VSEAT_B3_READV_MIN_RET=");
                let _ = s.feed(b"y");
                let got2 = s.wait_for_after(
                    rstart,
                    "ZD_VSEAT_B3_READV_MIN_RET=2 ERRNO=0 A0=78 B0=79",
                    Duration::from_secs(4),
                );
                let chunk = sanitize(&s.output_since(rstart));
                println!(
                    "ZD_VSEAT_B3_READV_MIN ready={} waited={} ret2={}",
                    ready, !early, got2
                );
                for (n, v) in [
                    ("ready", ready),
                    ("vmin_waits_for_second_byte", !early),
                    ("scatter_2_bytes", got2),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b3_readv_semantics:min:{}", n);
                        min_ok = false;
                    }
                }
                let _ = chunk;
                let _ = s.feed(b"exit\n");
                let _ = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(200));
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b3_readv_semantics:min spawn:{}", e);
                min_ok = false;
            }
        }
        if !min_ok {
            ok = false;
        }

        // 2) non-canonical VMIN=0 VTIME=1 across two iovecs: ~100ms timeout -> 0.
        let mut timeout_ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let start = s.output_len();
                let _ = s.feed(b"/tmp/zd_sv_vseat_test readv-timeout\n");
                let ready = s.wait_for_after(
                    start,
                    "ZD_VSEAT_B3_READV_TIMEOUT_READY=1",
                    Duration::from_secs(4),
                );
                let t0 = Instant::now();
                let got = s.wait_for_after(
                    start,
                    "ZD_VSEAT_B3_READV_TIMEOUT_RET=0 ERRNO=0",
                    Duration::from_millis(900),
                );
                let elapsed_ms = t0.elapsed().as_millis() as u64;
                let fast = (60..=700).contains(&elapsed_ms);
                println!(
                    "ZD_VSEAT_B3_READV_TIMEOUT ready={} ret0={} elapsed_ms={}",
                    ready, got, elapsed_ms
                );
                for (n, v) in [
                    ("ready", ready),
                    ("vtime_returns_zero", got),
                    ("timeout_window", fast),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b3_readv_semantics:timeout:{}", n);
                        timeout_ok = false;
                    }
                }
                // If the old/bypassed path blocked, dropping s kills the child.
                let _ = s.feed(b"exit\n");
                let _ = s.wait_exit(Duration::from_millis(800));
                let _ = s.wait_closed(Duration::from_millis(200));
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL b3_readv_semantics:timeout spawn:{}",
                    e
                );
                timeout_ok = false;
            }
        }
        if !timeout_ok {
            ok = false;
        }

        // 3) canonical multi-iovec readv: empty-buffer VEOF while blocked, then partial line+VEOF.
        let mut eof_ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                let start = s.output_len();
                let _ = s.feed(b"/tmp/zd_sv_vseat_test readv-eof\n");
                let ready_empty = s.wait_for_after(
                    start,
                    "ZD_VSEAT_B3_READV_EOF_READY=empty",
                    Duration::from_secs(4),
                );
                std::thread::sleep(Duration::from_millis(120));
                let _ = s.feed(&[4]);
                let n0 = s.wait_for_after(
                    start,
                    "ZD_VSEAT_B3_READV_EOF_RET=0 ERRNO=0",
                    Duration::from_secs(2),
                );
                let ready_partial = s.wait_for_after(
                    start,
                    "ZD_VSEAT_B3_READV_EOF_READY=partial",
                    Duration::from_secs(2),
                );
                let pstart = s.output_len();
                let _ = s.feed(b"ab");
                std::thread::sleep(Duration::from_millis(60));
                let _ = s.feed(&[4]);
                let n1 = s.wait_for_after(
                    pstart,
                    "ZD_VSEAT_B3_READV_EOF_PARTIAL_RET=2 ERRNO=0 A0=61 B0=62",
                    Duration::from_secs(3),
                );
                println!(
                    "ZD_VSEAT_B3_READV_EOF ready_empty={} eof0={} ready_partial={} partial2={}",
                    ready_empty, n0, ready_partial, n1
                );
                for (n, v) in [
                    ("ready_empty", ready_empty),
                    ("blocked_readv_woken_by_veof", n0),
                    ("ready_partial", ready_partial),
                    ("partial_scatter_2", n1),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b3_readv_semantics:eof:{}", n);
                        eof_ok = false;
                    }
                }
                let _ = s.feed(b"exit\n");
                let _ = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(200));
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b3_readv_semantics:eof spawn:{}", e);
                eof_ok = false;
            }
        }
        if !eof_ok {
            ok = false;
        }

        if ok {
            println!("ZD_VSEAT_B3_READV_SEMANTICS_OK");
        }
        self.case("b3_readv_semantics", ok)
    }

    pub fn run_b4_eof_ack_fault(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["eof-ack-fault"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B4_EOF_FAULT_READY=1", Duration::from_secs(4));
                let inj = s.fault_eof_ack_lock().is_ok();
                let got = s.wait_for(
                    "ZD_VSEAT_B4_EOF_FAULT_RET=-1 ERRNO=16",
                    Duration::from_secs(4),
                );
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                let ms = text
                    .split("ZD_VSEAT_B4_EOF_FAULT_RET=")
                    .nth(1)
                    .and_then(|l| l.split("MS=").nth(1))
                    .and_then(|x| x.split_whitespace().next())
                    .and_then(|x| x.parse::<i64>().ok())
                    .unwrap_or(-1);
                let checks = vec![
                    ("ready", ready),
                    ("inject", inj),
                    ("returns_EBUSY", got),
                    ("bounded_ms", (0..1000).contains(&ms)),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ];
                for (n, v) in checks {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_eof_ack_fault:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_eof_ack_fault spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_EOF_ACK_FAULT_OK");
        }
        self.case("b4_eof_ack_fault", ok)
    }

    pub fn run_b4_seat_lost_rw(&mut self) -> bool {
        let mut ok = true;
        match self.session_with_bad_seat("/tmp/zd_sv_vseat_test", &["seat-fault-check"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(500));
                let text = sanitize(&s.output_bytes());
                let checks = vec![
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("fault_ok", text.contains("ZD_VSEAT_B4_SEAT_FAULT_OK=1")),
                    ("fails0", text.contains("ZD_VSEAT_SEAT_LOST_FAILS=0")),
                    ("read_eio", text.contains("ZD_VSEAT_OK:lost_read_EIO")),
                    ("readv_eio", text.contains("ZD_VSEAT_OK:lost_readv_EIO")),
                    ("write_eio", text.contains("ZD_VSEAT_OK:lost_write_EIO")),
                    ("writev_eio", text.contains("ZD_VSEAT_OK:lost_writev_EIO")),
                    (
                        "tiocgsid_eio",
                        text.contains("ZD_VSEAT_OK:lost_TIOCGSID_EIO"),
                    ),
                    (
                        "tiocsctty_eio",
                        text.contains("ZD_VSEAT_OK:lost_TIOCSCTTY_EIO"),
                    ),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ];
                for (n, v) in checks {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_seat_lost_rw:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_seat_lost_rw spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_SEAT_LOST_RW_OK");
        }
        self.case("b4_seat_lost_rw", ok)
    }

    pub fn run_b4_fd900_passthrough(&mut self) -> bool {
        let mut ok = true;
        for plain in [false, true] {
            let label = if plain { "plain" } else { "configured" };
            let res = if plain {
                self.session_without_vseat("/tmp/zd_sv_vseat_test", &["fd900-passthrough"])
            } else {
                self.session("/tmp/zd_sv_vseat_test", &["fd900-passthrough"])
            };
            match res {
                Ok(mut s) => {
                    let st = s.wait_exit(Duration::from_secs(15));
                    let _ = s.wait_closed(Duration::from_millis(400));
                    let text = sanitize(&s.output_bytes());
                    if !st.map(|e| e.success()).unwrap_or(false) {
                        dump_transcript(&format!("b4_fd900_{}", label), &s.output_bytes());
                    }
                    let mut checks: Vec<(String, bool)> = vec![
                        ("exit0".into(), st.map(|e| e.success()).unwrap_or(false)),
                        (
                            "plain_mode".into(),
                            text.contains(&format!(
                                "ZD_VSEAT_B4_PLAIN_MODE={}",
                                if plain { 1 } else { 0 }
                            )),
                        ),
                        ("fails0".into(), text.contains("ZD_VSEAT_B4_FD900_FAILS=0")),
                        (
                            "helper_ok".into(),
                            text.contains("ZD_VSEAT_B4_FD900_HELPER_OK=1"),
                        ),
                        ("no_fail".into(), !text.contains("ZD_VSEAT_FAIL:")),
                    ];
                    for target in [3, 900, 1000] {
                        for kind in 0..3 {
                            for field in ["fstat", "ioctl", "readv"] {
                                checks.push((
                                    format!("fd{}_k{}_{}", target, kind, field),
                                    text.contains(&format!(
                                        "ZD_VSEAT_OK:fd{}_k{}_{}",
                                        target, kind, field
                                    )),
                                ));
                            }
                        }
                    }
                    if plain {
                        checks.push((
                            "plain_setsid_passthrough".into(),
                            text.contains("ZD_VSEAT_B4_PLAIN_SETSID_RET=")
                                && text.contains("ERRNO=0 SID_EQ_PID=1"),
                        ));
                    } else {
                        checks.push((
                            "configured_no_plain_setsid".into(),
                            !text.contains("ZD_VSEAT_B4_PLAIN_SETSID_RET="),
                        ));
                    }
                    for (n, v) in checks {
                        if !v {
                            println!("ZD_VSEAT_ASSERT_FAIL b4_fd900:{}:{}", label, n);
                            ok = false;
                        }
                    }
                }
                Err(e) => {
                    println!("ZD_VSEAT_ASSERT_FAIL b4_fd900:{} spawn:{}", label, e);
                    ok = false;
                }
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_FD900_PASSTHROUGH_OK");
        }
        self.case("b4_fd900_passthrough", ok)
    }

    pub fn run_b4_echonl(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["echonl"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B4_ECHONL_READY=1", Duration::from_secs(4));
                let estart = s.output_len();
                let _ = s.feed(b"line\n");
                let got = s.wait_for(
                    "ZD_VSEAT_B4_ECHONL_RET=5 ERRNO=0 HEX=6c696e650a",
                    Duration::from_secs(4),
                );
                let chunk = s.output_since(estart);
                let echo_nl = chunk.windows(2).any(|w| w == b"\r\n");
                let no_line_echo = !chunk.windows(4).any(|w| w == b"line");
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("ready", ready),
                    ("ret8", got),
                    ("echo_newline", echo_nl),
                    ("no_line_echo", no_line_echo),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_echonl:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_echonl spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_ECHONL_OK");
        }
        self.case("b4_echonl", ok)
    }

    pub fn run_b4_noflsh(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["noflsh"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B4_NOFLSH_READY=1", Duration::from_secs(4));
                let _ = s.feed(b"keep");
                std::thread::sleep(Duration::from_millis(80));
                let _ = s.feed(&[3]);
                std::thread::sleep(Duration::from_millis(150));
                let _ = s.feed(b"\n");
                let got = s.wait_for(
                    "ZD_VSEAT_B4_NOFLSH_RET=5 ERRNO=0 INTR=1 HEX=6b6565700a",
                    Duration::from_secs(4),
                );
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("ready", ready),
                    ("kept_and_intr", got),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_noflsh:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_noflsh spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_NOFLSH_OK");
        }
        self.case("b4_noflsh", ok)
    }

    pub fn run_b4_sigttin_ignore_block(&mut self) -> bool {
        let mut ok = true;
        for (mode, tag) in [("sigttin-ignore", "IGNORE"), ("sigttin-block", "BLOCK")] {
            match self.session("/bin/bash", &["-i"]) {
                Ok(mut s) => {
                    let _ = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                    let start = s.output_len();
                    let cmd = format!(
                        "/tmp/zd_sv_vseat_test {} & echo ZD_VSEAT_B4_BG_{}=\"$!\"\n",
                        mode, tag
                    );
                    let _ = s.feed(cmd.as_bytes());
                    let ready = s.wait_for_after(
                        start,
                        &format!("ZD_VSEAT_B4_SIGTTIN_{}_READY=1", tag),
                        Duration::from_secs(4),
                    );
                    let got = s.wait_for_after(
                        start,
                        &format!("ZD_VSEAT_B4_SIGTTIN_{}_RET=-1 ERRNO=5", tag),
                        Duration::from_secs(4),
                    );
                    let jstart = s.output_len();
                    let _ = s.feed(
                        format!("jobs; echo ZD_VSEAT_B4_SIGTTIN_{}_JOBS=1\n", tag).as_bytes(),
                    );
                    let _ = s.wait_for_after(
                        jstart,
                        &format!("ZD_VSEAT_B4_SIGTTIN_{}_JOBS=1", tag),
                        Duration::from_secs(4),
                    );
                    let jchunk = sanitize(&s.output_since(jstart));
                    let not_stopped = !jchunk.contains("Stopped");
                    for (n, v) in [("ready", ready), ("eio", got), ("not_stopped", not_stopped)] {
                        if !v {
                            println!("ZD_VSEAT_ASSERT_FAIL b4_sigttin_ignore_block:{}:{}", tag, n);
                            ok = false;
                        }
                    }
                    let _ = s.feed(b"exit\n");
                    let st = s.wait_exit(Duration::from_secs(5));
                    let _ = s.wait_closed(Duration::from_millis(300));
                    if !st.map(|e| e.success()).unwrap_or(false) {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_sigttin_ignore_block:{}:exit0", tag);
                        ok = false;
                    }
                }
                Err(e) => {
                    println!(
                        "ZD_VSEAT_ASSERT_FAIL b4_sigttin_ignore_block:{} spawn:{}",
                        tag, e
                    );
                    ok = false;
                }
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_SIGTTIN_IGNORE_BLOCK_OK");
        }
        self.case("b4_sigttin_ignore_block", ok)
    }

    pub fn run_b4_readv_edges(&mut self) -> bool {
        let mut ok = true;
        // bad iovcnt / bad iovec pointer
        match self.session("/tmp/zd_sv_vseat_test", &["readv-badargs"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(6));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("badargs_exit0", st.map(|e| e.success()).unwrap_or(false)),
                    (
                        "badargs_ok",
                        text.contains("ZD_VSEAT_B4_READV_BADARGS_HELPER_OK=1")
                            && text.contains("ZD_VSEAT_B4_READV_BADARGS_FAILS=0"),
                    ),
                    (
                        "b0_einval",
                        text.contains("ZD_VSEAT_OK:readv_iovcnt0_EINVAL"),
                    ),
                    (
                        "bneg_einval",
                        text.contains("ZD_VSEAT_OK:readv_iovcnt_neg_EINVAL"),
                    ),
                    (
                        "b1025_einval",
                        text.contains("ZD_VSEAT_OK:readv_iovcnt1025_EINVAL"),
                    ),
                    (
                        "badptr_efault",
                        text.contains("ZD_VSEAT_OK:readv_bad_iov_EFAULT"),
                    ),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_readv_edges:badargs:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_readv_edges:badargs spawn:{}", e);
                ok = false;
            }
        }
        // partial scatter
        match self.session("/tmp/zd_sv_vseat_test", &["readv-partial"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B4_READV_PARTIAL_READY=1", Duration::from_secs(4));
                let _ = s.feed(b"abcdef");
                let got = s.wait_for(
                    "ZD_VSEAT_B4_READV_PARTIAL_RET=6 ERRNO=0 A=616263",
                    Duration::from_secs(4),
                );
                let tail = s.wait_for(
                    "ZD_VSEAT_B4_READV_PARTIAL_TAIL=646566",
                    Duration::from_millis(500),
                );
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                for (n, v) in [
                    ("partial_ready", ready),
                    ("partial_ret", got),
                    ("partial_tail", tail),
                    ("partial_exit0", st.map(|e| e.success()).unwrap_or(false)),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_readv_edges:partial:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_readv_edges:partial spawn:{}", e);
                ok = false;
            }
        }
        // bad second iovec pointer
        match self.session("/tmp/zd_sv_vseat_test", &["readv-badptr"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B4_READV_BADPTR_READY=1", Duration::from_secs(4));
                let _ = s.feed(b"abcd");
                let got = s.wait_for(
                    "ZD_VSEAT_B4_READV_BADPTR_RET=-1 ERRNO=14 A0=61",
                    Duration::from_secs(4),
                );
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                for (n, v) in [
                    ("badptr_ready", ready),
                    ("badptr_efault", got),
                    ("badptr_exit0", st.map(|e| e.success()).unwrap_or(false)),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_readv_edges:badptr:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_readv_edges:badptr spawn:{}", e);
                ok = false;
            }
        }
        // 4096 byte cap across two large iovecs
        match self.session("/tmp/zd_sv_vseat_test", &["readv-cap"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B4_READV_CAP_READY=1", Duration::from_secs(4));
                let _ = s.feed(&vec![b'A'; 5000]);
                let got = s.wait_for(
                    "ZD_VSEAT_B4_READV_CAP_RET=4096 ERRNO=0 A0=41 ALAST=41 B0=00",
                    Duration::from_secs(4),
                );
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                for (n, v) in [
                    ("cap_ready", ready),
                    ("cap_4096", got),
                    ("cap_exit0", st.map(|e| e.success()).unwrap_or(false)),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_readv_edges:cap:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_readv_edges:cap spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_READV_EDGES_OK");
        }
        self.case("b4_readv_edges", ok)
    }

    pub fn run_b4_vtime_race(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["vtime-race"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B4_VTIME_RACE_READY=1", Duration::from_secs(4));
                std::thread::sleep(Duration::from_millis(480));
                let _ = s.feed(b"x");
                let pgot = s.wait_for("ZD_VSEAT_B4_VTIME_RACE_PARENT_RET=", Duration::from_secs(4));
                let cgot = s.wait_for("ZD_VSEAT_B4_VTIME_RACE_CHILD_RET=", Duration::from_secs(4));
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                let parent_line = output_line(&text, "ZD_VSEAT_B4_VTIME_RACE_PARENT_RET=");
                let child_line = output_line(&text, "ZD_VSEAT_B4_VTIME_RACE_CHILD_RET=");
                let p_ret = output_line_value(parent_line, "ZD_VSEAT_B4_VTIME_RACE_PARENT_RET=")
                    .unwrap_or(-9) as i32;
                let c_ret = output_line_value(child_line, "ZD_VSEAT_B4_VTIME_RACE_CHILD_RET=")
                    .unwrap_or(-9) as i32;
                let p_err = output_line_field(parent_line, "ERRNO=").unwrap_or(-9);
                let c_err = output_line_field(child_line, "ERRNO=").unwrap_or(-9);
                let sum_ok = p_ret >= 0 && c_ret >= 0 && p_ret + c_ret == 1;
                let no_err =
                    parent_line.is_some() && child_line.is_some() && p_err == 0 && c_err == 0;
                let ms = output_line_field(parent_line, "MS=").unwrap_or(99999);
                for (n, v) in [
                    ("ready", ready),
                    ("parent_got", pgot),
                    ("child_got", cgot),
                    ("one_reader_only", sum_ok),
                    ("errno0", no_err),
                    ("bounded_ms", (0..=900).contains(&ms)),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                ] {
                    if !v {
                        println!(
                            "ZD_VSEAT_ASSERT_FAIL b4_vtime_race:{} p={} c={} ms={}",
                            n, p_ret, c_ret, ms
                        );
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_vtime_race spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_VTIME_RACE_OK");
        }
        self.case("b4_vtime_race", ok)
    }

    pub fn run_b4_vtime_first_byte(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["vtime-first-byte"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_B4_VTIME_FIRST_READY=1", Duration::from_secs(4));
                std::thread::sleep(Duration::from_millis(600));
                let before_text = sanitize(&s.output_bytes());
                let no_early_marker = !before_text.contains("ZD_VSEAT_B4_VTIME_FIRST_RET=");
                let still_running = s.wait_exit(Duration::from_millis(0)).is_none();
                let t_feed = std::time::Instant::now();
                let feed_ok = matches!(s.feed(b"x"), Ok(()));
                let got = s.wait_for("ZD_VSEAT_B4_VTIME_FIRST_RET=", Duration::from_secs(3));
                let after_feed_ms = t_feed.elapsed().as_millis() as i64;
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                let line = output_line(&text, "ZD_VSEAT_B4_VTIME_FIRST_RET=");
                let ret = output_line_value(line, "ZD_VSEAT_B4_VTIME_FIRST_RET=").unwrap_or(-9);
                let err = output_line_field(line, "ERRNO=").unwrap_or(-9);
                let byte = output_line_field(line, "BYTE=").unwrap_or(-1);
                let ms = output_line_field(line, "MS=").unwrap_or(99999);
                for (n, v) in [
                    ("ready", ready),
                    (
                        "blocked_past_vtime_without_first_byte",
                        no_early_marker && still_running,
                    ),
                    ("feed_ok", feed_ok),
                    ("ret_marker", got),
                    ("ret1", ret == 1),
                    ("errno0", err == 0),
                    ("byte_x", byte == 120),
                    (
                        "post_first_byte_vtime_bound",
                        (120..=900).contains(&after_feed_ms),
                    ),
                    ("total_ms_bound", (650..=2500).contains(&ms)),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                ] {
                    if !v {
                        println!(
                            "ZD_VSEAT_ASSERT_FAIL b4_vtime_first_byte:{} ret={} err={} byte={} ms={} after_feed_ms={}",
                            n, ret, err, byte, ms, after_feed_ms
                        );
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_vtime_first_byte spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_VTIME_FIRST_BYTE_OK");
        }
        self.case("b4_vtime_first_byte", ok)
    }

    pub fn run_b4_signals_ownership(&mut self) -> bool {
        let mut ok = true;
        // Host-side fg_pgid ownership validation for feed/resize.
        match self.session("/tmp/zd_sv_vseat_test", &["read-line"]) {
            Ok(mut s) => {
                std::thread::sleep(Duration::from_millis(120));
                let st = s.snapshot_state();
                let guest = s.guest_pid;
                let init_ok = st
                    .map(|x| x.guest_pid == guest && x.fg_pgid == guest)
                    .unwrap_or(false);
                let mut canary = match spawn_test_canary() {
                    Ok(c) => c,
                    Err(e) => {
                        println!(
                            "ZD_VSEAT_ASSERT_FAIL b4_signals_ownership:canary_spawn:{}",
                            e
                        );
                        return self.case("b4_signals_ownership", false);
                    }
                };
                let cpid = canary.id() as i32;
                std::thread::sleep(Duration::from_millis(80));
                let mut checks: Vec<(&str, bool)> = vec![("init_fg", init_ok)];
                let _ = s.set_fg_pgid_for_test(cpid);
                std::thread::sleep(Duration::from_millis(30));
                let r_sig = s.feed(&[3]);
                checks.push(("feed_canary_err", matches!(r_sig, Err(-1))));
                checks.push(("canary_alive_after_feed", canary.is_alive()));
                let r_resz = s.resize(44, 120);
                checks.push(("resize_canary_err", matches!(r_resz, Err(-1))));
                checks.push(("canary_alive_after_resize", canary.is_alive()));
                let _ = s.set_fg_pgid_for_test(2147480000);
                checks.push(("feed_arbitrary_err", matches!(s.feed(&[3]), Err(-1))));
                checks.push(("resize_arbitrary_err", matches!(s.resize(45, 121), Err(-1))));
                checks.push(("canary_alive_after_resize_arbitrary", canary.is_alive()));
                let _ = s.set_fg_pgid_for_test(0);
                checks.push(("feed_zero_err", matches!(s.feed(&[3]), Err(-3))));
                checks.push(("resize_zero_err", matches!(s.resize(46, 122), Err(-3))));
                checks.push(("canary_alive_after_resize_zero", canary.is_alive()));
                let _ = s.set_fg_pgid_for_test(-7);
                checks.push(("feed_negative_err", matches!(s.feed(&[3]), Err(-3))));
                checks.push(("resize_negative_err", matches!(s.resize(47, 123), Err(-3))));
                checks.push(("canary_alive_after_resize_negative", canary.is_alive()));
                let _ = s.set_fg_pgid_for_test(guest);
                let r_ok = s.feed(&[3]);
                checks.push(("feed_valid_ok", matches!(r_ok, Ok(()))));
                checks.push(("canary_alive_after_all", canary.is_alive()));
                let _ = test_kill(cpid, 9);
                let _ = canary.wait();
                let st_exit = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                checks.push((
                    "guest_intr_exit",
                    st_exit
                        .map(|e| describe_exit(e).contains("signal=2"))
                        .unwrap_or(false),
                ));
                for (n, v) in checks {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_signals_ownership:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_signals_ownership spawn:{}", e);
                ok = false;
            }
        }
        // Guest TIOCSPGRP rejects host/foreign/nonexistent target pgrps.
        match self.session("/tmp/zd_sv_vseat_test", &["tiocspgrp-invalid"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(6));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("tiocspgrp_exit0", st.map(|e| e.success()).unwrap_or(false)),
                    (
                        "tiocspgrp_ok",
                        text.contains("ZD_VSEAT_B4_TIOCSPGRP_INVALID_OK=1")
                            && text.contains("ZD_VSEAT_B4_TIOCSPGRP_INVALID_FAILS=0"),
                    ),
                    (
                        "tiocspgrp_valid",
                        text.contains("ZD_VSEAT_OK:tiocspgrp_valid_ok"),
                    ),
                    (
                        "tiocspgrp_host",
                        text.contains("ZD_VSEAT_OK:tiocspgrp_host_pid_EPERM"),
                    ),
                    (
                        "tiocspgrp_host_pgid",
                        text.contains("ZD_VSEAT_OK:tiocspgrp_host_pgid_EPERM"),
                    ),
                    (
                        "tiocspgrp_esrch",
                        text.contains("ZD_VSEAT_OK:tiocspgrp_nonexistent_ESRCH"),
                    ),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_signals_ownership:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL b4_signals_ownership:tiocspgrp spawn:{}",
                    e
                );
                ok = false;
            }
        }
        // Guest TIOCSWINSZ with foreign fg_pgid must fail and not signal canary.
        match self.session("/tmp/zd_sv_vseat_test", &["tiocswinsz-invalid-fg"]) {
            Ok(mut s) => {
                let ready = s.wait_for(
                    "ZD_VSEAT_B4_TIOCSWINSZ_INVALID_READY=1",
                    Duration::from_secs(4),
                );
                let mut canary = match spawn_test_canary() {
                    Ok(c) => c,
                    Err(e) => {
                        println!(
                            "ZD_VSEAT_ASSERT_FAIL b4_signals_ownership:canary2_spawn:{}",
                            e
                        );
                        return self.case("b4_signals_ownership", false);
                    }
                };
                let cpid = canary.id() as i32;
                let _ = s.set_fg_pgid_for_test(cpid);
                let got = s.wait_for(
                    "ZD_VSEAT_B4_TIOCSWINSZ_INVALID_RET=-1 ERRNO=1",
                    Duration::from_secs(4),
                );
                let alive = canary.is_alive();
                let _ = test_kill(cpid, 9);
                let _ = canary.wait();
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                for (n, v) in [
                    ("winsz_ready", ready),
                    ("winsz_eperm", got),
                    ("winsz_canary_alive", alive),
                    ("winsz_exit0", st.map(|e| e.success()).unwrap_or(false)),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_signals_ownership:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL b4_signals_ownership:winsz spawn:{}",
                    e
                );
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_SIGNALS_OWNERSHIP_OK");
        }
        self.case("b4_signals_ownership", ok)
    }

    pub fn run_b4_preexec_publish(&mut self) -> bool {
        let mut ok = true;
        match self.session_with_partial_publish("/tmp/zd_sv_vseat_test", &["publish-check"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(6));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                let guest = s.guest_pid;
                let snap = s.snapshot_state();
                let repaired = snap
                    .map(|x| x.guest_pid == guest && x.fg_pgid == guest)
                    .unwrap_or(false);
                for (n, v) in [
                    ("partial_exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("publish_ok", text.contains("ZD_VSEAT_B4_PUBLISH_OK=1")),
                    ("parent_repaired", repaired),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL b4_preexec_publish:partial:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL b4_preexec_publish:partial spawn:{}",
                    e
                );
                ok = false;
            }
        }
        match self.session_with_locked_seat("/tmp/zd_sv_vseat_test", &["publish-check"]) {
            Err(e) => {
                let raw = e.raw_os_error();
                if raw != Some(16) {
                    println!(
                        "ZD_VSEAT_ASSERT_FAIL b4_preexec_publish:locked_err expected16 got {:?} ({})",
                        raw, e
                    );
                    ok = false;
                }
            }
            Ok(mut s) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_preexec_publish:locked_spawn_unexpected_ok");
                let _ = s.wait_exit(Duration::from_millis(500));
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_PREEXEC_PUBLISH_OK");
        }
        self.case("b4_preexec_publish", ok)
    }

    pub fn run_b4_host_eof_publish_fail(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["read-line"]) {
            Ok(mut s) => {
                std::thread::sleep(Duration::from_millis(120));
                let lock = s.fault_lock_page().is_ok();
                let r = s.feed(&[4]);
                let err_ok = matches!(r, Err(-16));
                if !lock || !err_ok {
                    println!(
                        "ZD_VSEAT_ASSERT_FAIL b4_host_eof_publish_fail:lock={} r={:?}",
                        lock, r
                    );
                    ok = false;
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL b4_host_eof_publish_fail spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_B4_HOST_EOF_PUBLISH_FAIL_OK");
        }
        self.case("b4_host_eof_publish_fail", ok)
    }

    fn p0_wait_pid_gone(pid: i32, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if pid <= 1 {
                return false;
            }
            if !std::path::Path::new(&format!("/proc/{}", pid)).exists() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn run_p0_termios_default_utf8_edit(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["p0-termios-default"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_P0_TERMIOS_READY=1", Duration::from_secs(4));
                let snap = s.snapshot_state().ok();
                let host_iutf8 = snap
                    .map(|st| (st.termios.iflag & IUTF8) != 0)
                    .unwrap_or(false);
                let host_no_flow = snap
                    .map(|st| (st.termios.iflag & (IXON | IXOFF)) == 0)
                    .unwrap_or(false);
                let guest_def = s.wait_for("DEF_OK=1", Duration::from_secs(2))
                    && s.wait_for("ZD_VSEAT_P0_DEFAULT_RET=0 ERRNO=0", Duration::from_secs(2));
                let start1 = s.output_len();
                let mut in1 = Vec::new();
                in1.extend_from_slice("中".as_bytes());
                in1.push(0x7f);
                in1.extend_from_slice(b"A\n");
                let _ = s.feed(&in1);
                let edit1 = s.wait_for("ZD_VSEAT_P0_EDIT1_RET=2 HEX=410a", Duration::from_secs(4));
                let echo1 = s.output_since(start1);
                let erase1 = echo1
                    .windows(6)
                    .any(|w| w == [0xE4, 0xB8, 0xAD, 0x08, 0x20, 0x08]);
                let start2 = s.output_len();
                let mut in2 = Vec::new();
                in2.extend_from_slice("😀".as_bytes());
                in2.push(0x7f);
                in2.extend_from_slice(b"B\n");
                let _ = s.feed(&in2);
                let edit2 = s.wait_for("ZD_VSEAT_P0_EDIT2_RET=2 HEX=420a", Duration::from_secs(4));
                let echo2 = s.output_since(start2);
                let erase2 = echo2
                    .windows(7)
                    .any(|w| w == [0xF0, 0x9F, 0x98, 0x80, 0x08, 0x20, 0x08]);
                let _ = s.feed(b"x\x13y\n");
                let edit3 = s.wait_for(
                    "ZD_VSEAT_P0_EDIT3_RET=4 HEX=7813790a",
                    Duration::from_secs(4),
                );
                let helper_ok =
                    s.wait_for("ZD_VSEAT_P0_TERMIOS_HELPER_OK=1", Duration::from_secs(2));
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("ready", ready),
                    ("host_iutf8", host_iutf8),
                    ("host_no_flow", host_no_flow),
                    ("guest_def", guest_def),
                    ("edit1", edit1),
                    ("erase1_single_codepoint_echo", erase1),
                    ("edit2", edit2),
                    ("erase2_single_codepoint_echo", erase2),
                    ("edit3_ctrl_s_as_data", edit3),
                    ("helper_ok", helper_ok),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_termios_default_utf8_edit:{}", n);
                        ok = false;
                    }
                }
                if !ok {
                    for line in text.lines() {
                        if line.starts_with("ZD_VSEAT_P0_") || line.starts_with("ZD_VSEAT_FAIL") {
                            println!("ZD_VSEAT_DIAG {}", line);
                        }
                    }
                }
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL p0_termios_default_utf8_edit spawn:{}",
                    e
                );
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_P0_TERMIOS_DEFAULT_OK");
        }
        self.case("p0_termios_default_utf8_edit", ok)
    }

    pub fn run_p0_tcflush_input_inq(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["p0-tcflush-inq"]) {
            Ok(mut s) => {
                let s1 = s.wait_for("ZD_VSEAT_P0_INQ_STAGE=1", Duration::from_secs(4));
                let _ = s.feed(b"abc");
                let inq1 = s.wait_for("ZD_VSEAT_P0_INQ1=3", Duration::from_secs(4));
                let fl1 = s.wait_for(
                    "ZD_VSEAT_P0_TCFLUSH_IN_RET=0 ERRNO=0",
                    Duration::from_secs(4),
                );
                let inq2 = s.wait_for("ZD_VSEAT_P0_INQ2=0", Duration::from_secs(2));
                let rd = s.wait_for(
                    "ZD_VSEAT_P0_READ_AFTER_FLUSH=-1 ERRNO=11",
                    Duration::from_secs(4),
                );
                let s2 = s.wait_for("ZD_VSEAT_P0_INQ_STAGE=2", Duration::from_secs(4));
                let _ = s.feed(&[4]);
                let inq3 = s.wait_for("ZD_VSEAT_P0_INQ3=1", Duration::from_secs(4));
                let fl2 = s.wait_for(
                    "ZD_VSEAT_P0_TCFLUSH_VEOF_RET=0 ERRNO=0",
                    Duration::from_secs(4),
                );
                let inq4 = s.wait_for("ZD_VSEAT_P0_INQ4=0", Duration::from_secs(2));
                let s3 = s.wait_for("ZD_VSEAT_P0_INQ_STAGE=3", Duration::from_secs(4));
                let _ = s.feed(b"ok\n");
                let inq5 = s.wait_for("ZD_VSEAT_P0_INQ5=3", Duration::from_secs(4));
                let bad = s.wait_for("ZD_VSEAT_P0_TCFLSH_BAD=-1 ERRNO=22", Duration::from_secs(4));
                let badp = s.wait_for("ZD_VSEAT_P0_INQ_BADPTR=-1 ERRNO=14", Duration::from_secs(4));
                let helper_ok = s.wait_for("ZD_VSEAT_P0_INQ_HELPER_OK=1", Duration::from_secs(2));
                let done = s.wait_for("ZD_VSEAT_P0_INQ_DONE=1", Duration::from_secs(2));
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("stage1", s1),
                    ("inq1_pending_canonical", inq1),
                    ("tcflush_in", fl1),
                    ("inq2_zero", inq2),
                    ("nonblock_eagain_after_flush", rd),
                    ("stage2", s2),
                    ("inq3_veof_unit", inq3),
                    ("tcflush_veof", fl2),
                    ("inq4_zero", inq4),
                    ("stage3", s3),
                    ("inq5_socket_bytes", inq5),
                    ("tcflush_bad_einval", bad),
                    ("inq_badptr_efault", badp),
                    ("helper_ok", helper_ok),
                    ("done", done),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_tcflush_input_inq:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL p0_tcflush_input_inq spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_P0_TCFLSH_INQ_OK");
        }
        self.case("p0_tcflush_input_inq", ok)
    }

    pub fn run_p0_tcflush_output(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["p0-tcflush-out"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_P0_OUT_READY=1", Duration::from_secs(4));
                let before = s.wait_for("ZD_VSEAT_P0_OUT_TOKEN_BEFORE", Duration::from_secs(4));
                let _ = s.feed(b"go\n");
                let flush1 = s.wait_for(
                    "ZD_VSEAT_P0_OUT_TCOFLUSH_RET=0 ERRNO=0",
                    Duration::from_secs(4),
                );
                let after = s.wait_for("ZD_VSEAT_P0_OUT_TOKEN_AFTER", Duration::from_secs(4));
                let token2 = s.wait_for("ZD_VSEAT_P0_OUT_TOKEN2", Duration::from_secs(4));
                let mid = sanitize(&s.output_bytes());
                let mid_clear = !mid.contains("ZD_VSEAT_P0_OUT_TOKEN_BEFORE");
                let _ = s.feed(b"go2\n");
                let flush2 = s.wait_for(
                    "ZD_VSEAT_P0_OUT_TCIOFLUSH_RET=0 ERRNO=0",
                    Duration::from_secs(4),
                );
                let after2 = s.wait_for("ZD_VSEAT_P0_OUT_TOKEN_AFTER2", Duration::from_secs(4));
                let bad = s.wait_for(
                    "ZD_VSEAT_P0_OUT_TCFLSH_BAD=-1 ERRNO=22",
                    Duration::from_secs(4),
                );
                let done = s.wait_for("ZD_VSEAT_P0_OUT_DONE=1", Duration::from_secs(4));
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                let clear2 = !text.contains("ZD_VSEAT_P0_OUT_TOKEN_AFTER\n")
                    && !text.contains("ZD_VSEAT_P0_OUT_TOKEN2\n");
                for (n, v) in [
                    ("ready", ready),
                    ("before", before),
                    ("flush1", flush1),
                    ("after", after),
                    ("token2", token2),
                    ("mid_clear_drop_old", mid_clear),
                    ("flush2", flush2),
                    ("after2", after2),
                    ("bad_einval", bad),
                    ("done", done),
                    ("second_clear", clear2),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_tcflush_output:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL p0_tcflush_output spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_P0_TCFLSH_OUT_OK");
        }
        self.case("p0_tcflush_output", ok)
    }

    pub fn run_p0_tcsbrk_tcdrain(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["p0-tcsbrk"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_P0_TCSBRK_READY=1", Duration::from_secs(4));
                let drain = s.wait_for(
                    "ZD_VSEAT_P0_TCSBRK_DRAIN_RET=0 ERRNO=0",
                    Duration::from_secs(4),
                );
                let brk = s.wait_for(
                    "ZD_VSEAT_P0_TCSBRK_BREAK_RET=-1 ERRNO=95",
                    Duration::from_secs(4),
                );
                let sb = s.wait_for(
                    "ZD_VSEAT_P0_TIOCSBRK_RET=-1 ERRNO=25",
                    Duration::from_secs(2),
                );
                let cb = s.wait_for(
                    "ZD_VSEAT_P0_TIOCCBRK_RET=-1 ERRNO=25",
                    Duration::from_secs(2),
                );
                let neg = s.wait_for(
                    "ZD_VSEAT_P0_TCSBRK_NEG_RET=-1 ERRNO=22",
                    Duration::from_secs(2),
                );
                let arg2 = s.wait_for(
                    "ZD_VSEAT_P0_TCSBRK_ARG2_RET=0 ERRNO=0",
                    Duration::from_secs(2),
                );
                let done = s.wait_for("ZD_VSEAT_P0_TCSBRK_DONE=1", Duration::from_secs(4));
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                let token = text.contains("ZD_VSEAT_P0_DRAIN_TOKEN");
                for (n, v) in [
                    ("ready", ready),
                    ("drain", drain),
                    ("break_eopnotsupp", brk),
                    ("tiocsbrk_enotty", sb),
                    ("tioccbrk_enotty", cb),
                    ("neg_einval", neg),
                    ("arg2_drain", arg2),
                    ("done", done),
                    ("drain_token_output_present", token),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_tcsbrk_tcdrain:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL p0_tcsbrk_tcdrain spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_P0_TCSBRK_OK");
        }
        self.case("p0_tcsbrk_tcdrain", ok)
    }

    pub fn run_p0_tcxonc_flow(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["p0-tcxonc"]) {
            Ok(mut s) => {
                std::thread::sleep(Duration::from_millis(300));
                let paused_text = sanitize(&s.output_bytes());
                let paused = !paused_text.contains("ZD_VSEAT_P0_FLOW_PAUSED_TOKEN");
                let _ = s.feed(b"go\n");
                let on = s.wait_for(
                    "ZD_VSEAT_P0_FLOW_OFF_RET=0 ERRNO=0 ON_RET=0 ON_ERRNO=0",
                    Duration::from_secs(4),
                );
                let ready = s.wait_for("ZD_VSEAT_P0_FLOW_READY=1", Duration::from_secs(4));
                let resumed = s.wait_for("ZD_VSEAT_P0_FLOW_PAUSED_TOKEN", Duration::from_secs(4));
                let ioff = s.wait_for(
                    "ZD_VSEAT_P0_FLOW_TCIOFF=-1 ERRNO=95",
                    Duration::from_secs(2),
                );
                let ion = s.wait_for("ZD_VSEAT_P0_FLOW_TCION=-1 ERRNO=95", Duration::from_secs(2));
                let bad = s.wait_for("ZD_VSEAT_P0_FLOW_BAD=-1 ERRNO=22", Duration::from_secs(2));
                let done = s.wait_for("ZD_VSEAT_P0_FLOW_DONE=1", Duration::from_secs(2));
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("ready", ready),
                    ("tcooff_paused_output", paused),
                    ("tcoon_resumed", on),
                    ("paused_token_resumed", resumed),
                    ("tcioff_eopnotsupp", ioff),
                    ("tcion_eopnotsupp", ion),
                    ("bad_einval", bad),
                    ("done", done),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_tcxonc_flow:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL p0_tcxonc_flow spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_P0_TCXONC_OK");
        }
        self.case("p0_tcxonc_flow", ok)
    }

    pub fn run_p0_nonblock_read(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["p0-nonblock"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_P0_NB_READY=1", Duration::from_secs(4));
                let empty = s.wait_for(
                    "ZD_VSEAT_P0_NB_EMPTY_RET=-1 ERRNO=11 FAST=1",
                    Duration::from_secs(2),
                );
                let sp = s.wait_for("ZD_VSEAT_P0_NB_STAGE_PARTIAL=1", Duration::from_secs(4));
                let _ = s.feed(b"abc");
                let partial = s.wait_for(
                    "ZD_VSEAT_P0_NB_PARTIAL_INQ=3 RET=-1 ERRNO=11",
                    Duration::from_secs(4),
                );
                let nbf = s.wait_for("ZD_VSEAT_P0_NB_FLUSH_RET=0 ERRNO=0", Duration::from_secs(2));
                let sl = s.wait_for("ZD_VSEAT_P0_NB_STAGE_LINE=1", Duration::from_secs(4));
                let _ = s.feed(b"go\n");
                let line = s.wait_for(
                    "ZD_VSEAT_P0_NB_LINE_INQ=3 RET=3 ERRNO=0 HEX=676f0a",
                    Duration::from_secs(4),
                );
                let vboth = s.wait_for(
                    "ZD_VSEAT_P0_NB_VBOTH_RET=-1 ERRNO=11 FAST=1",
                    Duration::from_secs(2),
                );
                let v0t2 = s.wait_for(
                    "ZD_VSEAT_P0_NB_V0T2_RET=-1 ERRNO=11 FAST=1",
                    Duration::from_secs(2),
                );
                let v0t0 = s.wait_for(
                    "ZD_VSEAT_P0_NB_V0T0_RET=-1 ERRNO=11 FAST=1",
                    Duration::from_secs(2),
                );
                let bs = s.wait_for("ZD_VSEAT_P0_NB_BLOCK_STAGE=1", Duration::from_secs(4));
                std::thread::sleep(Duration::from_millis(100));
                let _ = s.feed(b"Z");
                let block = s.wait_for(
                    "ZD_VSEAT_P0_NB_BLOCK_RET=1 ERRNO=0 HEX=5a",
                    Duration::from_secs(4),
                );
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("ready", ready),
                    ("empty_eagain", empty),
                    ("stage_partial", sp),
                    ("partial_canonical_eagain", partial),
                    ("flush_input_before_line", nbf),
                    ("stage_line", sl),
                    ("line_nonblock_data", line),
                    ("vmin1_vtime1_eagain", vboth),
                    ("vmin0_vtime2_eagain", v0t2),
                    ("vmin0_vtime0_eagain", v0t0),
                    ("block_stage", bs),
                    ("blocking_read_after_clear", block),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_nonblock_read:{}", n);
                        ok = false;
                    }
                }
                if !ok {
                    for line in text.lines() {
                        if line.starts_with("ZD_VSEAT_P0_") || line.starts_with("ZD_VSEAT_FAIL") {
                            println!("ZD_VSEAT_DIAG {}", line);
                        }
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL p0_nonblock_read spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_P0_NONBLOCK_OK");
        }
        self.case("p0_nonblock_read", ok)
    }

    pub fn run_p0_poll_epoll(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["p0-poll-epoll"]) {
            Ok(mut s) => {
                let ready = s.wait_for("ZD_VSEAT_P0_POLL_READY=1", Duration::from_secs(4));
                let empty = s.wait_for(
                    "ZD_VSEAT_P0_POLL_EMPTY_RET=0 REVENTS=0",
                    Duration::from_secs(2),
                );
                let eempty = s.wait_for(
                    "ZD_VSEAT_P0_EPOLL_EMPTY_RET=0 CTL=0",
                    Duration::from_secs(2),
                );
                let sp = s.wait_for("ZD_VSEAT_P0_POLL_STAGE_PARTIAL=1", Duration::from_secs(4));
                let _ = s.feed(b"abc");
                let pending = s.wait_for(
                    "ZD_VSEAT_P0_POLL_PENDING_RET=1 REVENTS=1",
                    Duration::from_secs(4),
                );
                let epending = s.wait_for(
                    "ZD_VSEAT_P0_EPOLL_PENDING_RET=1 EVENTS=1 DATA=12345678",
                    Duration::from_secs(4),
                );
                let after_flush = s.wait_for(
                    "ZD_VSEAT_P0_POLL_AFTER_INPUT_FLUSH=0",
                    Duration::from_secs(4),
                );
                let sv = s.wait_for("ZD_VSEAT_P0_POLL_STAGE_VEOF=1", Duration::from_secs(4));
                let fr1 = s.feed(&[4]);
                let st1 = s.snapshot_state().ok();
                let t_feed = std::time::Instant::now();
                let pveof = s.wait_for(
                    "ZD_VSEAT_P0_POLL_VEOF_RET=1 REVENTS=1",
                    Duration::from_secs(4),
                );
                if !pveof {
                    let st2 = s.snapshot_state().ok();
                    println!(
                        "ZD_VSEAT_DIAG feed1={:?} st1={:?} st2={:?} elapsed={:?}",
                        fr1,
                        st1.map(|x| (x.eof_seq, x.eof_ack, x.pending_len)),
                        st2.map(|x| (x.eof_seq, x.eof_ack, x.pending_len)),
                        t_feed.elapsed()
                    );
                }
                let rveof = s.wait_for(
                    "ZD_VSEAT_P0_VEOF_READ_RET=0 ERRNO=0",
                    Duration::from_secs(4),
                );
                let after_veof_p =
                    s.wait_for("ZD_VSEAT_P0_POLL_AFTER_VEOF=0", Duration::from_secs(2));
                let after_veof_e =
                    s.wait_for("ZD_VSEAT_P0_EPOLL_AFTER_VEOF=0", Duration::from_secs(2));
                let sv2 = s.wait_for("ZD_VSEAT_P0_POLL_STAGE_VEOF2=1", Duration::from_secs(4));
                let _ = s.feed(&[4]);
                let eveof = s.wait_for(
                    "ZD_VSEAT_P0_EPOLL_VEOF_RET=1 EVENTS=1 DATA=12345678",
                    Duration::from_secs(4),
                );
                let rveof2 = s.wait_for(
                    "ZD_VSEAT_P0_VEOF2_READ_RET=0 ERRNO=0",
                    Duration::from_secs(4),
                );
                let after_veof2 =
                    s.wait_for("ZD_VSEAT_P0_EPOLL_AFTER_VEOF2=0", Duration::from_secs(2));
                let epipe = s.wait_for(
                    "ZD_VSEAT_P0_EPOLL_PIPE_RET=1 EVENTS=1 DATA=abcdef",
                    Duration::from_secs(4),
                );
                let pmixed = s.wait_for(
                    "ZD_VSEAT_P0_POLL_MIXED_RET=1 SEAT_REVENTS=0 PIPE_REVENTS=1",
                    Duration::from_secs(4),
                );
                let done = s.wait_for("ZD_VSEAT_P0_POLL_DONE=1", Duration::from_secs(2));
                let st = s.wait_exit(Duration::from_secs(3));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                for (n, v) in [
                    ("ready", ready),
                    ("poll_empty_timeout", empty),
                    ("epoll_empty_timeout", eempty),
                    ("stage_partial", sp),
                    ("poll_pending_readable", pending),
                    ("epoll_pending_readable", epending),
                    ("poll_after_input_flush", after_flush),
                    ("stage_veof", sv),
                    ("poll_veof_readable", pveof),
                    ("read_veof_zero", rveof),
                    ("poll_after_veof_timeout", after_veof_p),
                    ("epoll_after_veof_timeout", after_veof_e),
                    ("stage_veof2", sv2),
                    ("epoll_veof_readable", eveof),
                    ("read_veof2_zero", rveof2),
                    ("epoll_after_veof2_timeout", after_veof2),
                    ("epoll_pipe_mixed", epipe),
                    ("poll_mixed_seat_pipe", pmixed),
                    ("done", done),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_poll_epoll:{}", n);
                        ok = false;
                    }
                }
                if !ok {
                    for line in text.lines() {
                        if line.starts_with("ZD_VSEAT_P0_") || line.starts_with("ZD_VSEAT_FAIL") {
                            println!("ZD_VSEAT_DIAG {}", line);
                        }
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL p0_poll_epoll spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_P0_POLL_EPOLL_OK");
        }
        self.case("p0_poll_epoll", ok)
    }

    pub fn run_p0_output_queue(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vseat_test", &["p0-output-queue"]) {
            Ok(mut s) => {
                let begin = s.wait_for("ZD_VSEAT_P0_OUTQ_BEGIN", Duration::from_secs(4));
                let _ = s.feed(b"g\n");
                let done = s.wait_for("ZD_VSEAT_P0_OUTQ_DONE=1", Duration::from_secs(8));
                let st = s.wait_exit(Duration::from_secs(5));
                let closed = s.wait_closed(Duration::from_secs(1));
                let cap = s.output_cap();
                let len = s.output_len();
                let eof = s.output_eof();
                let snap = s.output_bytes();
                let marker = b"ZD_VSEAT_P0_OUTQ_DONE=1\r\n";
                let ends = snap.ends_with(marker);
                let no_begin = !String::from_utf8_lossy(&snap).contains("ZD_VSEAT_P0_OUTQ_BEGIN");
                let digits_ok = if ends && snap.len() > marker.len() {
                    let pre = &snap[..snap.len() - marker.len()];
                    pre.iter().all(|b| (b'0'..=b'9').contains(b))
                        && pre.windows(2).all(|w| {
                            let a = w[0] - b'0';
                            let b = w[1] - b'0';
                            b == (a + 1) % 10
                        })
                } else {
                    false
                };
                let mut take_ok = true;
                let first_take = s.take_output(4096, 0);
                match &first_take {
                    TakeResult::Data(d) => {
                        if d.len() != 4096 || &snap[..4096] != &d[..] {
                            take_ok = false;
                        }
                    }
                    _ => take_ok = false,
                }
                let rest_len = snap.len().saturating_sub(4096);
                let rest_take = s.take_output(DEFAULT_OUTPUT_CAP, 0);
                match &rest_take {
                    TakeResult::Data(d) => {
                        if d.len() != rest_len || &snap[4096..] != &d[..] {
                            take_ok = false;
                        }
                    }
                    _ => take_ok = false,
                }
                let eof_take = s.take_output(16, 50) == TakeResult::Eof;
                let zero_max = s.take_output(0, 50) == TakeResult::Timeout;
                let text = String::from_utf8_lossy(&snap);
                for (n, v) in [
                    ("begin", begin),
                    ("done_marker", done),
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("closed_eof", closed),
                    ("cap_256k", cap == DEFAULT_OUTPUT_CAP && cap == 262144),
                    ("len_capped", len == cap),
                    ("eof_flag", eof),
                    ("snap_len_cap", snap.len() == cap),
                    ("ends_with_done", ends),
                    ("drop_oldest_no_begin", no_begin),
                    ("tail_pattern_continuous", digits_ok),
                    ("take_data_prefix_and_rest", take_ok),
                    ("take_eof_after_drain", eof_take),
                    ("take_zero_max_timeout_compat", zero_max),
                    ("no_fail", !text.contains("ZD_VSEAT_FAIL:")),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_output_queue:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL p0_output_queue spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VSEAT_P0_OUTPUT_QUEUE_OK");
        }
        self.case("p0_output_queue", ok)
    }

    pub fn run_p0_process_group_cleanup(&mut self) -> bool {
        let mut ok = true;
        let mut canary = spawn_test_canary().ok();
        // 1) Normal leader exit: background child in the guest session must be reaped.
        match self.session("/tmp/zd_sv_vseat_test", &["p0-bg-cleanup", "normal"]) {
            Ok(mut s) => {
                let start = s.output_len();
                let bg = wait_parse_i32(&s, start, "ZD_VSEAT_P0_BG_PID=", Duration::from_secs(4));
                let gpid = s.guest_pid;
                let mode = s.wait_for("ZD_VSEAT_P0_BG_MODE_NORMAL=1", Duration::from_secs(4));
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bg_gone = bg
                    .map(|p| Self::p0_wait_pid_gone(p, Duration::from_secs(2)))
                    .unwrap_or(false);
                let leader_gone = Self::p0_wait_pid_gone(gpid, Duration::from_secs(2));
                for (n, v) in [
                    ("normal_bg_pid", bg.is_some()),
                    ("normal_mode", mode),
                    ("normal_exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("normal_bg_gone", bg_gone),
                    ("normal_leader_reaped", leader_gone),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_process_group_cleanup:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL p0_process_group_cleanup:normal spawn:{}",
                    e
                );
                ok = false;
            }
        }
        // 2) Leader killed by SIGKILL (abnormal exit): background child still reaped.
        match self.session("/tmp/zd_sv_vseat_test", &["p0-bg-cleanup", "kill"]) {
            Ok(mut s) => {
                let start = s.output_len();
                let bg = wait_parse_i32(&s, start, "ZD_VSEAT_P0_BG_PID=", Duration::from_secs(4));
                let gpid = s.guest_pid;
                let mode = s.wait_for("ZD_VSEAT_P0_BG_MODE_KILL=1", Duration::from_secs(4));
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bg_gone = bg
                    .map(|p| Self::p0_wait_pid_gone(p, Duration::from_secs(2)))
                    .unwrap_or(false);
                let leader_gone = Self::p0_wait_pid_gone(gpid, Duration::from_secs(2));
                let sigkill = st.map(|e| e.signal() == Some(9)).unwrap_or(false);
                for (n, v) in [
                    ("kill_bg_pid", bg.is_some()),
                    ("kill_mode", mode),
                    ("kill_leader_sigkill", sigkill),
                    ("kill_bg_gone", bg_gone),
                    ("kill_leader_reaped", leader_gone),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_process_group_cleanup:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL p0_process_group_cleanup:kill spawn:{}",
                    e
                );
                ok = false;
            }
        }
        // 3) Drop/shutdown while guest leader and background child are alive.
        match self.session("/tmp/zd_sv_vseat_test", &["p0-bg-cleanup", "stay"]) {
            Ok(s) => {
                let start = s.output_len();
                let bg = wait_parse_i32(&s, start, "ZD_VSEAT_P0_BG_PID=", Duration::from_secs(4));
                let gpid = s.guest_pid;
                let mode = s.wait_for("ZD_VSEAT_P0_BG_MODE_STAY=1", Duration::from_secs(4));
                let bg_alive_before = bg
                    .map(|p| p0s_proc_running_in_session(p, gpid))
                    .unwrap_or(false);
                drop(s);
                let bg_gone = bg
                    .map(|p| Self::p0_wait_pid_gone(p, Duration::from_secs(3)))
                    .unwrap_or(false);
                let leader_gone = Self::p0_wait_pid_gone(gpid, Duration::from_secs(3));
                for (n, v) in [
                    ("drop_bg_pid", bg.is_some()),
                    ("drop_mode", mode),
                    ("drop_bg_alive_before_drop", bg_alive_before),
                    ("drop_bg_gone_after_drop", bg_gone),
                    ("drop_leader_reaped_after_drop", leader_gone),
                ] {
                    if !v {
                        println!("ZD_VSEAT_ASSERT_FAIL p0_process_group_cleanup:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!(
                    "ZD_VSEAT_ASSERT_FAIL p0_process_group_cleanup:drop spawn:{}",
                    e
                );
                ok = false;
            }
        }
        // 4) Non-seat host-session canary must not be killed by group cleanup.
        let canary_alive = match canary.as_mut() {
            Some(c) => c.is_alive(),
            None => false,
        };
        if !canary_alive {
            println!("ZD_VSEAT_ASSERT_FAIL p0_process_group_cleanup:canary_alive");
            ok = false;
        }
        if let Some(mut c) = canary.take() {
            let cpid = c.id() as i32;
            let _ = test_kill(cpid, 9);
            let _ = c.wait();
        }
        if ok {
            println!("ZD_VSEAT_P0_PROCESS_GROUP_OK");
        }
        self.case("p0_process_group_cleanup", ok)
    }

    pub fn run_p0s_split_dual_seat_isolation(&mut self) -> bool {
        let case = "p0s_split_dual_seat_isolation";
        let mut ok = true;
        let cfg = cfg_for(&self.base, "/tmp/zd_sv_vseat_test", &["p0s-pane"]);
        let mut m = match PaneManager::<Session>::new(cfg, 24, 80) {
            Ok(m) => m,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:main_spawn:{}", case, e);
                return self.case(case, false);
            }
        };
        let main = PaneId::MAIN;
        let main_ready = m
            .wait_output_contains(main, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "main_ready", main_ready);
        let split = match m.split_pane(12, 100) {
            Ok(id) => id,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:split_spawn:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let split_ready = m
            .wait_output_contains(split, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "split_ready", split_ready);
        p0s_assert(&mut ok, case, "pane_count_2", m.pane_count() == 2);
        p0s_assert(
            &mut ok,
            case,
            "focus_moves_to_split",
            m.focused() == Some(split),
        );

        let sm = m.snapshot(main).ok();
        let ss = m.snapshot(split).ok();
        let main_pid = sm.as_ref().map(|s| s.guest_pid).unwrap_or(-1);
        let split_pid = ss.as_ref().map(|s| s.guest_pid).unwrap_or(-1);
        let host_pid = std::process::id() as i32;
        p0s_assert(
            &mut ok,
            case,
            "distinct_guest_pids",
            main_pid > 1 && split_pid > 1 && main_pid != split_pid,
        );
        p0s_assert(
            &mut ok,
            case,
            "guests_not_host",
            main_pid != host_pid && split_pid != host_pid,
        );
        let seats_distinct = match (m.pane(main), m.pane(split)) {
            (Ok(a), Ok(b)) => !std::sync::Arc::ptr_eq(a.seat(), b.seat()),
            _ => false,
        };
        p0s_assert(&mut ok, case, "independent_seat_pages", seats_distinct);

        // Independent input/output routing: tokens must never cross panes.
        let _ = m.write_input(main, b"PING MAINTOKEN\n");
        let _ = m.write_input(split, b"PING SPLITTOKEN\n");
        let main_pong = m
            .wait_output_contains(main, "P0S_PONG=", Duration::from_secs(5))
            .unwrap_or(false)
            && m.wait_output_contains(main, "MAINTOKEN", Duration::from_secs(5))
                .unwrap_or(false);
        let split_pong = m
            .wait_output_contains(split, "P0S_PONG=", Duration::from_secs(5))
            .unwrap_or(false)
            && m.wait_output_contains(split, "SPLITTOKEN", Duration::from_secs(5))
                .unwrap_or(false);
        let main_out =
            String::from_utf8_lossy(&m.output_bytes(main).unwrap_or_default()).into_owned();
        let split_out =
            String::from_utf8_lossy(&m.output_bytes(split).unwrap_or_default()).into_owned();
        p0s_assert(&mut ok, case, "main_pong", main_pong);
        p0s_assert(&mut ok, case, "split_pong", split_pong);
        p0s_assert(
            &mut ok,
            case,
            "main_no_split_token",
            !main_out.contains("SPLITTOKEN"),
        );
        p0s_assert(
            &mut ok,
            case,
            "split_no_main_token",
            !split_out.contains("MAINTOKEN"),
        );

        // Independent winsize + per-pane resize.
        let _ = m.write_input(main, b"SIZE\n");
        let _ = m.write_input(split, b"SIZE\n");
        let main_size_initial = m
            .wait_output_contains(main, "P0S_SIZE=24:80", Duration::from_secs(5))
            .unwrap_or(false);
        let split_size_initial = m
            .wait_output_contains(split, "P0S_SIZE=12:100", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "main_size_initial", main_size_initial);
        p0s_assert(&mut ok, case, "split_size_initial", split_size_initial);
        let _ = m.resize_pane(main, 30, 90);
        let _ = m.write_input(main, b"SIZE\n");
        let main_resized = m
            .wait_output_contains(main, "P0S_SIZE=30:90", Duration::from_secs(5))
            .unwrap_or(false);
        let _ = m.write_input(split, b"SIZE\n");
        let split_unchanged = m
            .wait_output_contains(split, "P0S_SIZE=12:100", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "main_resized", main_resized);
        p0s_assert(&mut ok, case, "split_resize_isolated", split_unchanged);
        let main_snap = m.snapshot(main).ok();
        let split_snap = m.snapshot(split).ok();
        p0s_assert(
            &mut ok,
            case,
            "snapshot_geometry",
            matches!(main_snap, Some(ref s) if s.rows == 30 && s.cols == 90)
                && matches!(split_snap, Some(ref s) if s.rows == 12 && s.cols == 100),
        );

        // Independent termios: ECHO off on split must not change main.
        let _ = m.write_input(split, b"ECHO_OFF\n");
        let split_echo_off = m
            .wait_output_contains(split, "P0S_ECHO=0", Duration::from_secs(5))
            .unwrap_or(false);
        let split_no_echo = m
            .pane(split)
            .ok()
            .and_then(|s| s.snapshot_state().ok())
            .map(|st| !st.termios.is_echo())
            .unwrap_or(false);
        let main_still_echo = m
            .pane(main)
            .ok()
            .and_then(|s| s.snapshot_state().ok())
            .map(|st| st.termios.is_echo())
            .unwrap_or(false);
        p0s_assert(
            &mut ok,
            case,
            "split_echo_off",
            split_echo_off && split_no_echo,
        );
        p0s_assert(&mut ok, case, "main_echo_unaffected", main_still_echo);
        let _ = m.write_input(split, b"ECHO_ON\n");
        let split_echo_on = m
            .wait_output_contains(split, "P0S_ECHO=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "split_echo_restored", split_echo_on);

        // Focus switching keeps both panes addressable and isolated.
        let focus_main = m.focus_pane(main).is_ok();
        let main_focus_snap = m.snapshot(main).ok();
        let split_focus_snap = m.snapshot(split).ok();
        let focus_flags = matches!(main_focus_snap, Some(ref s) if s.focused)
            && matches!(split_focus_snap, Some(ref s) if !s.focused);
        let _ = m.write_input(split, b"PING AFTERFOCUS\n");
        let split_after_focus = m
            .wait_output_contains(split, "AFTERFOCUS", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "focus_main", focus_main && focus_flags);
        p0s_assert(&mut ok, case, "nonfocused_split_input", split_after_focus);

        m.shutdown();
        let main_gone = Self::p0_wait_pid_gone(main_pid, Duration::from_secs(3));
        let split_gone = Self::p0_wait_pid_gone(split_pid, Duration::from_secs(3));
        p0s_assert(&mut ok, case, "shutdown_reaps_main", main_gone);
        p0s_assert(&mut ok, case, "shutdown_reaps_split", split_gone);
        p0s_assert(
            &mut ok,
            case,
            "shutdown_snapshot_closed",
            matches!(m.snapshot(main), Err(PaneError::PaneNotFound))
                && matches!(m.snapshot(split), Err(PaneError::PaneNotFound)),
        );
        if ok {
            println!("ZD_VSEAT_P0S_SPLIT_ISOLATION_OK");
        }
        self.case(case, ok)
    }

    pub fn run_p0s_split_close_group_lifecycle(&mut self) -> bool {
        let case = "p0s_split_close_group_lifecycle";
        let mut ok = true;

        // Reaper thread creation failure injection: spawn must fail and leave no zombie.
        let cfg_fail = cfg_for(&self.base, "/tmp/zd_sv_vseat_test", &["p0s-pane"]);
        let z_before = p0s_zombie_children_of_self();
        let reaper_fail = Session::spawn_with_reaper_thread_failure(&cfg_fail, false).is_err();
        let z_after = p0s_zombie_children_of_self();
        p0s_assert(
            &mut ok,
            case,
            "reaper_spawn_failure_reaped",
            reaper_fail && z_after <= z_before,
        );

        let cfg = cfg_for(&self.base, "/tmp/zd_sv_vseat_test", &["p0s-pane"]);
        let mut m = match PaneManager::<Session>::new(cfg, 24, 80) {
            Ok(m) => m,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:main_spawn:{}", case, e);
                return self.case(case, false);
            }
        };
        let main = PaneId::MAIN;
        let main_ready = m
            .wait_output_contains(main, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        let split = match m.split_pane(12, 80) {
            Ok(id) => id,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:split_spawn:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let split_ready = m
            .wait_output_contains(split, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "ready", main_ready && split_ready);
        let main_pid = m.snapshot(main).map(|s| s.guest_pid).unwrap_or(-1);
        let split_pid = m.snapshot(split).map(|s| s.guest_pid).unwrap_or(-1);

        // Background children in both guest sessions.
        let main_start = m.output_bytes(main).map(|v| v.len()).unwrap_or(0);
        let split_start = m.output_bytes(split).map(|v| v.len()).unwrap_or(0);
        let _ = m.write_input(main, b"SPAWN_BG\n");
        let _ = m.write_input(split, b"SPAWN_BG\n");
        let main_bg = m
            .pane(main)
            .ok()
            .and_then(|s| wait_parse_i32(s, main_start, "P0S_BG=", Duration::from_secs(5)));
        let split_bg = m
            .pane(split)
            .ok()
            .and_then(|s| wait_parse_i32(s, split_start, "P0S_BG=", Duration::from_secs(5)));
        p0s_assert(
            &mut ok,
            case,
            "both_bg_pids",
            main_bg.is_some() && split_bg.is_some(),
        );

        // SIGKILL only the split guest: main and its background child stay alive.
        let _ = m.write_input(split, b"KILL_SELF\n");
        let split_exit = m.wait_exit(split, Duration::from_secs(5));
        let split_sigkill = matches!(split_exit, Ok(Some(e)) if e.signal == Some(9));
        let split_leader_gone = Self::p0_wait_pid_gone(split_pid, Duration::from_secs(3));
        let main_alive_after_kill = m.snapshot(main).map(|s| s.alive).unwrap_or(false);
        let main_bg_alive = main_bg
            .map(|p| p0s_proc_running_in_session(p, main_pid))
            .unwrap_or(false);
        let split_bg_gone = split_bg
            .map(|p| Self::p0_wait_pid_gone(p, Duration::from_secs(3)))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "split_sigkill_status", split_sigkill);
        p0s_assert(&mut ok, case, "split_leader_reaped", split_leader_gone);
        p0s_assert(
            &mut ok,
            case,
            "main_alive_after_split_kill",
            main_alive_after_kill,
        );
        p0s_assert(
            &mut ok,
            case,
            "main_bg_alive_after_split_kill",
            main_bg_alive,
        );
        p0s_assert(&mut ok, case, "split_bg_cleaned", split_bg_gone);

        // Closing exited split keeps main alive and its guest/background alive.
        let close_split_ok = m.close_pane(split).is_ok();
        let main_still_alive = m.snapshot(main).map(|s| s.alive).unwrap_or(false);
        let main_bg_still_alive = main_bg
            .map(|p| p0s_proc_running_in_session(p, main_pid))
            .unwrap_or(false);
        let _ = m.write_input(main, b"PING MAIN_ALIVE\n");
        let main_answers = m
            .wait_output_contains(main, "MAIN_ALIVE", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "close_split_ok", close_split_ok);
        p0s_assert(
            &mut ok,
            case,
            "main_alive_after_close_split",
            main_still_alive,
        );
        p0s_assert(
            &mut ok,
            case,
            "main_bg_alive_after_close_split",
            main_bg_still_alive,
        );
        p0s_assert(
            &mut ok,
            case,
            "main_answers_after_close_split",
            main_answers,
        );
        p0s_assert(
            &mut ok,
            case,
            "focus_back_to_main",
            m.focused() == Some(main),
        );

        // Re-split gets a fresh ID, then close while alive cleans only split.
        let split2 = match m.split_pane(12, 80) {
            Ok(id) => id,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:resplit:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        p0s_assert(&mut ok, case, "resplit_fresh_id", split2 == PaneId(3));
        let split2_ready = m
            .wait_output_contains(split2, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "split2_ready", split2_ready);
        let split2_pid = m.snapshot(split2).map(|s| s.guest_pid).unwrap_or(-1);
        let split2_start = m.output_bytes(split2).map(|v| v.len()).unwrap_or(0);
        let _ = m.write_input(split2, b"SPAWN_BG\n");
        let split2_bg = m
            .pane(split2)
            .ok()
            .and_then(|s| wait_parse_i32(s, split2_start, "P0S_BG=", Duration::from_secs(5)));
        let close_alive_split = m.close_pane(split2).is_ok();
        let split2_gone = Self::p0_wait_pid_gone(split2_pid, Duration::from_secs(3));
        let split2_bg_gone = split2_bg
            .map(|p| Self::p0_wait_pid_gone(p, Duration::from_secs(3)))
            .unwrap_or(false);
        let main_bg_survived_second_close = main_bg
            .map(|p| p0s_proc_running_in_session(p, main_pid))
            .unwrap_or(false);
        p0s_assert(
            &mut ok,
            case,
            "close_alive_split_ok",
            close_alive_split && split2_gone && split2_bg_gone,
        );
        p0s_assert(
            &mut ok,
            case,
            "main_bg_survives_second_close",
            main_bg_survived_second_close,
        );

        // Main cannot be closed individually; manager shutdown/drop cleans all.
        p0s_assert(
            &mut ok,
            case,
            "close_main_rejected",
            matches!(m.close_pane(main), Err(PaneError::CannotCloseMain)),
        );
        let before_shutdown_alive = m.snapshot(main).map(|s| s.alive).unwrap_or(false);
        m.shutdown();
        m.shutdown();
        let main_gone = Self::p0_wait_pid_gone(main_pid, Duration::from_secs(3));
        let main_bg_gone = main_bg
            .map(|p| Self::p0_wait_pid_gone(p, Duration::from_secs(3)))
            .unwrap_or(false);
        p0s_assert(
            &mut ok,
            case,
            "manager_shutdown_before_alive",
            before_shutdown_alive,
        );
        p0s_assert(
            &mut ok,
            case,
            "manager_shutdown_cleans_all",
            main_gone && main_bg_gone && m.pane_count() == 0 && m.focused().is_none(),
        );
        if ok {
            println!("ZD_VSEAT_P0S_SPLIT_LIFECYCLE_OK");
        }
        self.case(case, ok)
    }

    pub fn run_p0s_split_invalid_ops_fail_closed(&mut self) -> bool {
        let case = "p0s_split_invalid_ops_fail_closed";
        let mut ok = true;

        // Main pane spawn failure returns error rather than fabricating a manager.
        // Point the host-side launcher at a path that does not exist: a missing
        // guest_path alone would only make the launcher guest exit, not make
        // Command::spawn() in the host fail.
        let mut bad_cfg = cfg_for(&self.base, "/tmp/zd_sv_vseat_missing", &["p0s-pane"]);
        bad_cfg.host_root = self.base.host_root.clone();
        bad_cfg.launcher = "/tmp/zd_sv_vseat_missing_launcher".to_string();
        let bad = PaneManager::<Session>::new(bad_cfg, 24, 80);
        p0s_assert(
            &mut ok,
            case,
            "main_spawn_failure_is_error",
            matches!(bad, Err(PaneError::Backend(_))),
        );

        let cfg = cfg_for(&self.base, "/tmp/zd_sv_vseat_test", &["p0s-pane"]);
        let mut m = match PaneManager::<Session>::new(cfg, 24, 80) {
            Ok(m) => m,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:main_spawn:{}", case, e);
                return self.case(case, false);
            }
        };
        let main = PaneId::MAIN;
        let main_ready = m
            .wait_output_contains(main, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "main_ready", main_ready);
        let split = match m.split_pane(12, 80) {
            Ok(id) => id,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:split_spawn:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let _ = m.wait_output_contains(split, "P0S_READY=1", Duration::from_secs(5));

        let invalid = PaneId(99);
        p0s_assert(
            &mut ok,
            case,
            "focus_invalid",
            matches!(m.focus_pane(invalid), Err(PaneError::PaneNotFound)),
        );
        p0s_assert(
            &mut ok,
            case,
            "input_invalid",
            matches!(m.write_input(invalid, b"x"), Err(PaneError::PaneNotFound)),
        );
        p0s_assert(
            &mut ok,
            case,
            "resize_invalid",
            matches!(m.resize_pane(invalid, 10, 10), Err(PaneError::PaneNotFound)),
        );
        p0s_assert(
            &mut ok,
            case,
            "take_invalid",
            matches!(m.take_output(invalid, 8, 0), Err(PaneError::PaneNotFound)),
        );
        p0s_assert(
            &mut ok,
            case,
            "snapshot_invalid",
            matches!(m.snapshot(invalid), Err(PaneError::PaneNotFound)),
        );
        p0s_assert(
            &mut ok,
            case,
            "close_invalid",
            matches!(m.close_pane(invalid), Err(PaneError::PaneNotFound)),
        );
        p0s_assert(
            &mut ok,
            case,
            "close_main_rejected",
            matches!(m.close_pane(main), Err(PaneError::CannotCloseMain)),
        );
        p0s_assert(
            &mut ok,
            case,
            "capacity_exceeded",
            matches!(m.split_pane(12, 80), Err(PaneError::CapacityExceeded)),
        );
        let close_split = m.close_pane(split).is_ok();
        let closed_ops = matches!(m.focus_pane(split), Err(PaneError::PaneNotFound))
            && matches!(m.write_input(split, b"x"), Err(PaneError::PaneNotFound))
            && matches!(m.snapshot(split), Err(PaneError::PaneNotFound))
            && matches!(m.close_pane(split), Err(PaneError::PaneNotFound));
        let main_focus_restored =
            m.focused() == Some(main) && m.snapshot(main).map(|s| s.focused).unwrap_or(false);
        p0s_assert(&mut ok, case, "close_split_ok", close_split);
        p0s_assert(&mut ok, case, "closed_pane_ops_fail", closed_ops);
        p0s_assert(&mut ok, case, "focus_restored_main", main_focus_restored);
        m.shutdown();
        p0s_assert(
            &mut ok,
            case,
            "post_shutdown_closed",
            m.pane_count() == 0
                && m.focused().is_none()
                && matches!(m.snapshot(main), Err(PaneError::PaneNotFound)),
        );
        if ok {
            println!("ZD_VSEAT_P0S_SPLIT_ERRORS_OK");
        }
        self.case(case, ok)
    }

    pub fn run_p0s_closeout_guards(&mut self) -> bool {
        let case = "p0s_closeout_guards";
        let mut ok = true;
        let cfg = cfg_for(&self.base, "/tmp/zd_sv_vseat_test", &["p0s-pane"]);
        let mut m = match PaneManager::<Session>::new(cfg, 24, 80) {
            Ok(m) => m,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:main_spawn:{}", case, e);
                return self.case(case, false);
            }
        };
        let main = PaneId::MAIN;
        let main_ready = m
            .wait_output_contains(main, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "main_ready", main_ready);
        let split = match m.split_pane(12, 100) {
            Ok(id) => id,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:split_spawn:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let split_ready = m
            .wait_output_contains(split, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "split_ready", split_ready);
        let main_pid = m.snapshot(main).map(|s| s.guest_pid).unwrap_or(-1);
        let split_pid = m.snapshot(split).map(|s| s.guest_pid).unwrap_or(-1);

        // Guest-tampered fg_pgid: resize must fail closed (-ESRCH/-3) and
        // leave both PaneManager snapshot and seat winsize unchanged.
        let tamper = m
            .pane(main)
            .ok()
            .map(|s| s.set_fg_pgid_for_test(0).is_ok())
            .unwrap_or(false);
        let tampered_resize = m.resize_pane(main, 33, 101);
        let snap_after_fail = m.snapshot(main).ok();
        let seat_after_fail = m.pane(main).ok().and_then(|s| s.snapshot_state().ok());
        p0s_assert(&mut ok, case, "tamper_fg_pgid_set", tamper);
        p0s_assert(
            &mut ok,
            case,
            "tampered_resize_rejected",
            matches!(tampered_resize, Err(PaneError::Backend(-3))),
        );
        p0s_assert(
            &mut ok,
            case,
            "snapshot_geometry_unchanged_after_failed_resize",
            matches!(snap_after_fail, Some(ref s) if s.alive && s.rows == 24 && s.cols == 80),
        );
        p0s_assert(
            &mut ok,
            case,
            "seat_winsize_unchanged_after_failed_resize",
            matches!(seat_after_fail, Some(ref st) if st.winsize.rows == 24 && st.winsize.cols == 80 && st.fg_pgid == 0),
        );
        let restore_fg = m
            .pane(main)
            .ok()
            .map(|s| s.set_fg_pgid_for_test(main_pid).is_ok())
            .unwrap_or(false);
        let resize_ok = m.resize_pane(main, 33, 101).is_ok();
        let snap_after_ok = m.snapshot(main).ok();
        let seat_after_ok = m.pane(main).ok().and_then(|s| s.snapshot_state().ok());
        p0s_assert(
            &mut ok,
            case,
            "restore_fg_and_resize_ok",
            restore_fg && resize_ok,
        );
        p0s_assert(
            &mut ok,
            case,
            "snapshot_and_seat_updated_consistently",
            matches!(snap_after_ok, Some(ref s) if s.rows == 33 && s.cols == 101)
                && matches!(seat_after_ok, Some(ref st) if st.winsize.rows == 33 && st.winsize.cols == 101 && st.fg_pgid == main_pid),
        );

        // try_take_output explicit Timeout/Data distinction on a live pane.
        let mut drained = true;
        for _ in 0..32 {
            match m.take_output(split, 4096, 0) {
                Ok(TakeResult::Data(_)) => continue,
                Ok(TakeResult::Timeout) => break,
                _ => {
                    drained = false;
                    break;
                }
            }
        }
        let try_timeout = matches!(m.try_take_output(split, 64), Ok(TakeResult::Timeout));
        let _ = m.write_input(split, b"PING TRYTAKE\n");
        let try_data = m
            .wait_output_contains(split, "TRYTAKE", Duration::from_secs(5))
            .unwrap_or(false)
            && matches!(
                m.try_take_output(split, 4096),
                Ok(TakeResult::Data(ref b)) if String::from_utf8_lossy(b).contains("TRYTAKE")
            );
        p0s_assert(
            &mut ok,
            case,
            "try_take_timeout_explicit",
            drained && try_timeout,
        );
        p0s_assert(&mut ok, case, "try_take_data_explicit", try_data);

        // Shutdown must reject new split/restart deterministically without
        // spawning anything, remain idempotent and reap both panes.
        m.shutdown();
        m.shutdown();
        let shutdown_split = matches!(m.split_pane(12, 80), Err(PaneError::ManagerClosed));
        let shutdown_restart = matches!(
            m.restart_pane(main, "/tmp/zd_sv_vseat_test", &["p0s-pane".to_string()]),
            Err(PaneError::ManagerClosed)
        );
        let shutdown_take = matches!(m.try_take_output(main, 8), Err(PaneError::PaneNotFound));
        let main_gone = Self::p0_wait_pid_gone(main_pid, Duration::from_secs(3));
        let split_gone = Self::p0_wait_pid_gone(split_pid, Duration::from_secs(3));
        p0s_assert(&mut ok, case, "shutdown_rejects_split", shutdown_split);
        p0s_assert(&mut ok, case, "shutdown_rejects_restart", shutdown_restart);
        p0s_assert(&mut ok, case, "shutdown_take_not_found", shutdown_take);
        p0s_assert(
            &mut ok,
            case,
            "shutdown_idempotent_and_empty",
            m.pane_count() == 0 && m.focused().is_none(),
        );
        p0s_assert(
            &mut ok,
            case,
            "shutdown_reaped_guests",
            main_gone && split_gone,
        );
        if ok {
            println!("ZD_VSEAT_P0S_CLOSEOUT_GUARDS_OK");
        }
        self.case(case, ok)
    }

    pub fn run_p0s_restart_pane(&mut self) -> bool {
        let case = "p0s_restart_pane";
        let mut ok = true;
        let guest = "/tmp/zd_sv_vseat_test";
        let cfg = cfg_for(&self.base, guest, &["p0s-pane"]);
        let mut m = match PaneManager::<Session>::new(cfg, 24, 80) {
            Ok(m) => m,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:main_spawn:{}", case, e);
                return self.case(case, false);
            }
        };
        let main = PaneId::MAIN;
        let main_ready = m
            .wait_output_contains(main, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "main_ready", main_ready);
        let split = match m.split_pane(12, 100) {
            Ok(id) => id,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:split_spawn:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let split_ready = m
            .wait_output_contains(split, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(&mut ok, case, "split_ready", split_ready);
        let main_pid0 = m.snapshot(main).map(|s| s.guest_pid).unwrap_or(-1);
        let split_pid0 = m.snapshot(split).map(|s| s.guest_pid).unwrap_or(-1);
        let main_seat0 = m.pane(main).ok().map(|s| std::sync::Arc::clone(s.seat()));
        let split_seat0 = m.pane(split).ok().map(|s| std::sync::Arc::clone(s.seat()));
        let _ = m.resize_pane(main, 30, 90);
        let _ = m.focus_pane(main);
        // Background child in old main guest session must be cleaned by restart.
        let main_start = m.output_bytes(main).map(|v| v.len()).unwrap_or(0);
        let _ = m.write_input(main, b"SPAWN_BG\n");
        let old_main_bg = m
            .pane(main)
            .ok()
            .and_then(|s| wait_parse_i32(s, main_start, "P0S_BG=", Duration::from_secs(5)));

        // Restart main with a different guest command: same id/geometry/focus,
        // new guest+seat, old leader/background cleaned, split untouched.
        let main_info = match m.restart_pane(main, guest, &["p0s-pane-alt".to_string()]) {
            Ok(info) => info,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:restart_main:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let main_pid1 = main_info.pid;
        let alt_ready = m
            .wait_output_contains(main, "P0S_ALT_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        let _ = m.write_input(main, b"SIZE\n");
        let main_size_alt = m
            .wait_output_contains(main, "P0S_ALT_SIZE=30:90", Duration::from_secs(5))
            .unwrap_or(false);
        let _ = m.write_input(main, b"PING RESTART_MAIN\n");
        let main_pong = m
            .wait_output_contains(main, "P0S_ALT_PONG=", Duration::from_secs(5))
            .unwrap_or(false)
            && m.wait_output_contains(main, "RESTART_MAIN", Duration::from_secs(5))
                .unwrap_or(false);
        let old_main_gone = Self::p0_wait_pid_gone(main_pid0, Duration::from_secs(3));
        let old_main_bg_gone = old_main_bg
            .map(|p| Self::p0_wait_pid_gone(p, Duration::from_secs(3)))
            .unwrap_or(false);
        let main_snap1 = m.snapshot(main).ok();
        let split_snap1 = m.snapshot(split).ok();
        let main_seat_replaced = match (&main_seat0, m.pane(main)) {
            (Some(old), Ok(newp)) => !std::sync::Arc::ptr_eq(old, newp.seat()),
            _ => false,
        };
        let main_new_seat_pid = m
            .pane(main)
            .ok()
            .and_then(|s| s.snapshot_state().ok())
            .map(|st| st.guest_pid == main_pid1)
            .unwrap_or(false);
        let split_seat_unchanged = match (&split_seat0, m.pane(split)) {
            (Some(old), Ok(cur)) => std::sync::Arc::ptr_eq(old, cur.seat()),
            _ => false,
        };
        p0s_assert(
            &mut ok,
            case,
            "restart_main_identity_geometry_focus",
            main_info.pane_id == main
                && main_pid1 > 1
                && main_pid1 != main_pid0
                && matches!(main_snap1, Some(ref s) if s.alive && s.guest_pid == main_pid1 && s.rows == 30 && s.cols == 90 && s.focused)
                && m.focused() == Some(main),
        );
        p0s_assert(
            &mut ok,
            case,
            "restart_main_new_guest_and_seat",
            alt_ready && main_size_alt && main_pong && main_seat_replaced && main_new_seat_pid,
        );
        p0s_assert(
            &mut ok,
            case,
            "restart_main_cleans_old_guest_and_bg",
            old_main_gone && old_main_bg.is_some() && old_main_bg_gone,
        );
        p0s_assert(
            &mut ok,
            case,
            "restart_main_keeps_split_untouched",
            matches!(split_snap1, Some(ref s) if s.alive && s.guest_pid == split_pid0 && s.rows == 12 && s.cols == 100 && !s.focused)
                && split_seat_unchanged
                && m.pane_count() == 2,
        );

        // Repeated restart of main restores the original p0s-pane command.
        let main_info2 = match m.restart_pane(main, guest, &["p0s-pane".to_string()]) {
            Ok(info) => info,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:restart_main_again:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let main_pid2 = main_info2.pid;
        let repeat_ready = m
            .wait_output_contains(main, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        let _ = m.write_input(main, b"SIZE\n");
        let repeat_size = m
            .wait_output_contains(main, "P0S_SIZE=30:90", Duration::from_secs(5))
            .unwrap_or(false);
        let _ = m.write_input(main, b"PING SECOND_MAIN\n");
        let repeat_pong = m
            .wait_output_contains(main, "P0S_PONG=", Duration::from_secs(5))
            .unwrap_or(false)
            && m.wait_output_contains(main, "SECOND_MAIN", Duration::from_secs(5))
                .unwrap_or(false);
        let main_pid1_gone = Self::p0_wait_pid_gone(main_pid1, Duration::from_secs(3));
        let main_snap2 = m.snapshot(main).ok();
        let main_seat1 = m.pane(main).ok().map(|s| std::sync::Arc::clone(s.seat()));
        p0s_assert(
            &mut ok,
            case,
            "restart_main_repeat_same_geometry_focus",
            main_info2.pane_id == main
                && main_pid2 > 1
                && main_pid2 != main_pid1
                && repeat_ready
                && repeat_size
                && repeat_pong
                && main_pid1_gone
                && matches!(main_snap2, Some(ref s) if s.alive && s.guest_pid == main_pid2 && s.rows == 30 && s.cols == 90 && s.focused)
                && m.focused() == Some(main),
        );
        let split_still_alive_after_main_restarts = m
            .snapshot(split)
            .map(|s| s.alive && s.guest_pid == split_pid0)
            .unwrap_or(false);
        p0s_assert(
            &mut ok,
            case,
            "split_still_same_after_main_restarts",
            split_still_alive_after_main_restarts,
        );

        // Focus split, restart split with alt command: preserves id/geometry/
        // focus, cleans old split session, leaves main/seat untouched.
        let _ = m.focus_pane(split);
        let split_info = match m.restart_pane(split, guest, &["p0s-pane-alt".to_string()]) {
            Ok(info) => info,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:restart_split:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let split_pid1 = split_info.pid;
        let split_alt_ready = m
            .wait_output_contains(split, "P0S_ALT_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        let _ = m.write_input(split, b"SIZE\n");
        let split_size_alt = m
            .wait_output_contains(split, "P0S_ALT_SIZE=12:100", Duration::from_secs(5))
            .unwrap_or(false);
        let _ = m.write_input(split, b"PING SPLIT_RESTART\n");
        let split_pong = m
            .wait_output_contains(split, "P0S_ALT_PONG=", Duration::from_secs(5))
            .unwrap_or(false)
            && m.wait_output_contains(split, "SPLIT_RESTART", Duration::from_secs(5))
                .unwrap_or(false);
        let old_split_gone = Self::p0_wait_pid_gone(split_pid0, Duration::from_secs(3));
        let split_snap2 = m.snapshot(split).ok();
        let split_seat_replaced = match (&split_seat0, m.pane(split)) {
            (Some(old), Ok(newp)) => !std::sync::Arc::ptr_eq(old, newp.seat()),
            _ => false,
        };
        let main_seat_same_after_split_restart = match (&main_seat1, m.pane(main)) {
            (Some(old), Ok(cur)) => std::sync::Arc::ptr_eq(old, cur.seat()),
            _ => false,
        };
        let split_new_seat_pid = m
            .pane(split)
            .ok()
            .and_then(|s| s.snapshot_state().ok())
            .map(|st| st.guest_pid == split_pid1)
            .unwrap_or(false);
        let _ = m.write_input(main, b"PING MAIN_AFTER_SPLIT\n");
        let main_answers_after_split_restart = m
            .wait_output_contains(main, "MAIN_AFTER_SPLIT", Duration::from_secs(5))
            .unwrap_or(false);
        p0s_assert(
            &mut ok,
            case,
            "restart_split_identity_geometry_focus",
            split_info.pane_id == split
                && split_pid1 > 1
                && split_pid1 != split_pid0
                && matches!(split_snap2, Some(ref s) if s.alive && s.guest_pid == split_pid1 && s.rows == 12 && s.cols == 100 && s.focused)
                && m.focused() == Some(split)
                && split_alt_ready
                && split_size_alt
                && split_pong,
        );
        p0s_assert(
            &mut ok,
            case,
            "restart_split_cleans_old_guest_and_replaces_seat",
            old_split_gone && split_seat_replaced && split_new_seat_pid,
        );
        p0s_assert(
            &mut ok,
            case,
            "restart_split_keeps_main_untouched",
            main_seat_same_after_split_restart
                && main_answers_after_split_restart
                && m.snapshot(main)
                    .map(|s| s.alive && s.guest_pid == main_pid2 && !s.focused)
                    .unwrap_or(false),
        );

        // Invalid/closed/single-pane relations.
        let nonexistent_restart = matches!(
            m.restart_pane(PaneId(99), guest, &["p0s-pane".to_string()]),
            Err(PaneError::PaneNotFound)
        );
        let close_split = m.close_pane(split).is_ok();
        let closed_split_restart = matches!(
            m.restart_pane(split, guest, &["p0s-pane".to_string()]),
            Err(PaneError::PaneNotFound)
        );
        let focus_main_after_close = m.focused() == Some(main);
        p0s_assert(
            &mut ok,
            case,
            "restart_nonexistent_rejected",
            nonexistent_restart,
        );
        p0s_assert(
            &mut ok,
            case,
            "restart_closed_split_rejected_and_focus_main",
            close_split && closed_split_restart && focus_main_after_close,
        );
        let main_info3 = match m.restart_pane(main, guest, &["p0s-pane".to_string()]) {
            Ok(info) => info,
            Err(e) => {
                println!("ZD_VSEAT_ASSERT_FAIL {}:restart_main_only_pane:{}", case, e);
                m.shutdown();
                return self.case(case, false);
            }
        };
        let main_pid3 = main_info3.pid;
        let only_ready = m
            .wait_output_contains(main, "P0S_READY=1", Duration::from_secs(5))
            .unwrap_or(false);
        let main_pid2_gone = Self::p0_wait_pid_gone(main_pid2, Duration::from_secs(3));
        p0s_assert(
            &mut ok,
            case,
            "restart_only_main_preserves_focus_geometry",
            only_ready
                && main_pid3 != main_pid2
                && main_pid2_gone
                && m.pane_count() == 1
                && m.focused() == Some(main)
                && m.snapshot(main)
                    .map(|s| s.alive && s.rows == 30 && s.cols == 90 && s.focused)
                    .unwrap_or(false),
        );

        // Shutdown closes everything; post-shutdown split/restart fail closed.
        m.shutdown();
        m.shutdown();
        let shutdown_restart = matches!(
            m.restart_pane(main, guest, &["p0s-pane".to_string()]),
            Err(PaneError::ManagerClosed)
        );
        let shutdown_split = matches!(m.split_pane(12, 80), Err(PaneError::ManagerClosed));
        let main_pid3_gone = Self::p0_wait_pid_gone(main_pid3, Duration::from_secs(3));
        let split_pid1_gone = Self::p0_wait_pid_gone(split_pid1, Duration::from_secs(3));
        p0s_assert(
            &mut ok,
            case,
            "shutdown_rejects_restart_and_split",
            shutdown_restart && shutdown_split && m.pane_count() == 0 && m.focused().is_none(),
        );
        p0s_assert(
            &mut ok,
            case,
            "restart_and_close_leave_no_residual_procs",
            main_pid3_gone && split_pid1_gone,
        );
        if ok {
            println!("ZD_VSEAT_P0S_RESTART_OK");
        }
        self.case(case, ok)
    }

    pub fn run(&mut self) -> bool {
        let mut all = true;
        all &= self.run_basic_and_static();
        all &= self.run_crash_reap();
        all &= self.run_exec_seat();
        all &= self.run_seat_lost();
        all &= self.run_winch();
        all &= self.run_bash_interactive();
        all &= self.run_dash_interactive();
        all &= self.run_read_line_static();
        all &= self.run_close_range_exec();
        all &= self.run_python_subprocess();
        all &= self.run_seat_fd_hidden();
        all &= self.run_termios_roundtrip();
        all &= self.run_termios_edit();
        all &= self.run_vmin_vtime();
        all &= self.run_veof();
        all &= self.run_signals_b2();
        all &= self.run_job_control();
        all &= self.run_bg_read_sigttin();
        all &= self.run_tostop_sigttou();
        all &= self.run_bg_tcsetpgrp();
        all &= self.run_tui_watch();
        all &= self.run_tui_less();
        all &= self.run_b3_session_ctty();
        all &= self.run_b3_veof_multi();
        all &= self.run_b3_readv_semantics();
        all &= self.run_b4_eof_ack_fault();
        all &= self.run_b4_seat_lost_rw();
        all &= self.run_b4_fd900_passthrough();
        all &= self.run_b4_echonl();
        all &= self.run_b4_noflsh();
        all &= self.run_b4_sigttin_ignore_block();
        all &= self.run_b4_readv_edges();
        all &= self.run_b4_vtime_race();
        all &= self.run_b4_vtime_first_byte();
        all &= self.run_b4_signals_ownership();
        all &= self.run_b4_preexec_publish();
        all &= self.run_b4_host_eof_publish_fail();
        all &= self.run_p0_termios_default_utf8_edit();
        all &= self.run_p0_tcflush_input_inq();
        all &= self.run_p0_tcflush_output();
        all &= self.run_p0_tcsbrk_tcdrain();
        all &= self.run_p0_tcxonc_flow();
        all &= self.run_p0_nonblock_read();
        all &= self.run_p0_poll_epoll();
        all &= self.run_p0_output_queue();
        all &= self.run_p0_process_group_cleanup();
        all &= self.run_p0s_split_dual_seat_isolation();
        all &= self.run_p0s_split_close_group_lifecycle();
        all &= self.run_p0s_split_invalid_ops_fail_closed();
        all &= self.run_p0s_closeout_guards();
        all &= self.run_p0s_restart_pane();
        println!(
            "ZD_VSEAT_SUITE failed_cases={} all_pass={}",
            self.failures,
            if all && self.failures == 0 { 1 } else { 0 }
        );
        if all && self.failures == 0 {
            println!("ZD_VSEAT_T35A_BATCH1_OK");
            println!("ZD_VSEAT_T35A_B2_OK");
            println!("ZD_VSEAT_T35A_B3_OK");
            println!("ZD_VSEAT_T35A_B4_OK");
            println!("ZD_VSEAT_T35A_PARITY_P0_OK");
            println!("ZD_VSEAT_T35A_P0S_SPLIT_OK");
            println!("ZD_VSEAT_T35A_P0S_CLOSEOUT_OK");
            true
        } else {
            println!("ZD_VSEAT_T35A_BATCH1_FAIL=1");
            println!("ZD_VSEAT_T35A_B2_FAIL=1");
            println!("ZD_VSEAT_T35A_B3_FAIL=1");
            println!("ZD_VSEAT_T35A_B4_FAIL=1");
            println!("ZD_VSEAT_T35A_PARITY_P0_FAIL=1");
            println!("ZD_VSEAT_T35A_P0S_SPLIT_FAIL=1");
            println!("ZD_VSEAT_T35A_P0S_CLOSEOUT_FAIL=1");
            false
        }
    }
}
#[allow(dead_code)]
fn _keep_imports() {
    let _ = LineDiscipline::new();
    let _ = OutputPost::new();
    let _ = Termios::default_linux_tty();
}
