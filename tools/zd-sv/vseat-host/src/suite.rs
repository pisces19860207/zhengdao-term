// 证道终端第一方原型 · zd_vseat T35 A 真机探针套件（host 侧观察端/行规程驱动）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 第一方 Rust，零第三方 crate；仅用于 T35 A vseat 原型候选验证。
#![cfg(unix)]

use crate::ldisc::{LineDiscipline, OutputPost};
use crate::seat::{Termios, VERASE};
use crate::unix::{describe_exit, read_self_seccomp_filters, Session, SessionConfig};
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
        && hay
            .windows(needle.len().min(hay.len()))
            .any(|w| w == needle)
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
                    (
                        "helper_marker",
                        text.contains("ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK"),
                    ),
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
        println!(
            "ZD_VSEAT_SUITE failed_cases={} all_pass={}",
            self.failures,
            if all && self.failures == 0 { 1 } else { 0 }
        );
        if all && self.failures == 0 {
            println!("ZD_VSEAT_T35A_BATCH1_OK");
            true
        } else {
            println!("ZD_VSEAT_T35A_BATCH1_FAIL=1");
            false
        }
    }
}

/// Keep pure symbols referenced so host-side unit tests/lints cover imports.
#[allow(dead_code)]
fn _keep_imports() {
    let _ = LineDiscipline::new();
    let _ = OutputPost::new();
    let _ = Termios::default_linux_tty();
}
