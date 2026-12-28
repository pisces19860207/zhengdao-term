// 证道终端第一方原型 · zd_vpty T35 A 真机探针套件（host 侧观察端/行规程驱动）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 第一方 Rust，零第三方 crate；仅用于 T35 A vPTY 原型候选验证。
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
    println!("--VPty_TRANSCRIPT {}--", name);
    for line in sanitize(bytes).split('\n') {
        let l = line.trim_end();
        if !l.is_empty() {
            println!("{}", l);
        }
    }
    println!("--VPty_TRANSCRIPT_END {}--", name);
}

impl Suite {
    pub fn new(base: BaseConfig) -> Self {
        let host_filters = read_self_seccomp_filters();
        println!(
            "ZD_VPTY_HOST_SECCOMP_FILTERS={}",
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
        println!("VPty_CASE {}={}", name, if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failures += 1;
        }
        ok
    }

    fn session(&self, guest: &str, args: &[&str]) -> Result<Session, String> {
        let cfg = cfg_for(&self.base, guest, args);
        Session::spawn(&cfg, false).map_err(|e| format!("spawn {}: {}", guest, e))
    }

    pub fn run_basic_and_static(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vpty_test", &["check-basic"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(500));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("static_raw_basic", &bytes);
                let exit_ok = st.map(|e| e.success()).unwrap_or(false);
                let guest_filters = parse_value_u32(&text, "VPty_GUEST_SECCOMP_FILTERS=");
                let guest_pid = parse_value_i32(&text, "VPty_GUEST_PID=").unwrap_or(-1);
                let mut checks: Vec<(&str, bool)> = vec![
                    ("exit0", exit_ok),
                    ("basic_fails0", text.contains("VPty_BASIC_FAILS=0")),
                    ("basic_done", text.contains("VPty_BASIC_DONE=1")),
                    ("identity_match", text.contains("VPty_IDENTITY_MATCH=1")),
                    ("readlink0", text.contains("VPty_READLINK0=/dev/pts/0")),
                    ("bionic_ttyname", text.contains("VPty_BIONIC_TTYNAME_OK=1")),
                    ("dev_tty_open", text.contains("VPty_DEVT_TTY_OPEN_OK=1")),
                    ("dev_pts0_open", text.contains("VPty_DEVPTS0_OPEN_OK=1")),
                    (
                        "stat_proc_fd",
                        text.contains("VPty_OK:stat_proc_self_fd0_identity"),
                    ),
                    ("statx", text.contains("VPty_OK:statx_pts0_identity")),
                    ("badptr_efault", text.contains("VPty_BASIC_PROCFD_BADPTR=1")),
                    (
                        "unknown_ioctl_enotty",
                        text.contains("VPty_OK:unknown_seat_ioctl_ENOTTY"),
                    ),
                    (
                        "non_seat_ioctl",
                        text.contains("VPty_OK:non_seat_FIONBIO_passthrough"),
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
                // Every VPty_OK line must be present for key raw-syscall markers.
                for key in [
                    "VPty_OK:TCGETS",
                    "VPty_OK:TIOCGWINSZ",
                    "VPty_OK:TIOCGPGRP",
                    "VPty_OK:TIOCGPTN",
                    "VPty_OK:readlink_proc_self_fd0",
                    "VPty_OK:fstat0_char_identity",
                    "VPty_OK:stat_pts0_char_identity",
                    "VPty_OK:fstat_stat_identity_match",
                ] {
                    checks.push((key, text.contains(key)));
                }
                for (n, v) in &checks {
                    if !*v {
                        println!("VPty_ASSERT_FAIL static_raw_basic:{}", n);
                        ok = false;
                    }
                }
                println!(
                    "ZD_VPTY_STATIC_RAW_READINGS exit_ok={} basic_fails={} guest_filters={} host_filters={} guest_pid={} host_pid={}",
                    exit_ok,
                    parse_value_u32(&text, "VPty_BASIC_FAILS=").unwrap_or(999),
                    guest_filters.map(|v| v.to_string()).unwrap_or_else(|| "none".into()),
                    self.host_filters.map(|v| v.to_string()).unwrap_or_else(|| "none".into()),
                    guest_pid,
                    s.host_pid
                );
                if ok {
                    println!("ZD_VPTY_STATIC_RAW_OK");
                    println!("ZD_VPTY_TTY_IDENTITY_OK");
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL static_raw_basic spawn:{}", e);
                ok = false;
            }
        }
        self.case("static_raw_basic", ok)
    }

    pub fn run_crash_reap(&mut self) -> bool {
        let mut ok = true;
        let mut crash_status = String::from("none");
        match self.session("/tmp/zd_sv_vpty_test", &["crash"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                crash_status = match st {
                    Some(e) => {
                        let d = describe_exit(e);
                        println!("VPty_CRASH_EXIT={}", d);
                        d
                    }
                    None => {
                        println!("VPty_ASSERT_FAIL crash_reap: no exit status");
                        ok = false;
                        "none".into()
                    }
                };
                if !crash_status.starts_with("signal=") {
                    println!("VPty_ASSERT_FAIL crash_reap: expected signal status");
                    ok = false;
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL crash_reap spawn:{}", e);
                ok = false;
            }
        }
        // Host process must still be able to start/reap a normal guest after the crash.
        match self.session("/bin/echo", &["VPty_AFTER_CRASH_OK"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let text = sanitize(&s.output_bytes());
                if !(st.map(|e| e.success()).unwrap_or(false)
                    && text.contains("VPty_AFTER_CRASH_OK"))
                {
                    println!("VPty_ASSERT_FAIL crash_reap: follow-up guest failed");
                    ok = false;
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL crash_reap follow-up spawn:{}", e);
                ok = false;
            }
        }
        println!(
            "VPty_CRASH_REAP_OK={} crash_status={}",
            if ok { 1 } else { 0 },
            crash_status
        );
        if ok {
            println!("ZD_VPTY_HOST_SURVIVED_OK");
        }
        self.case("crash_reap", ok)
    }

    pub fn run_exec_seat(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vpty_test", &["exec-chain", "0"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(500));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("exec_seat", &bytes);
                let exit_ok = st.map(|e| e.success()).unwrap_or(false);
                let mut checks = vec![
                    ("exit0", exit_ok),
                    ("stage1", text.contains("VPty_EXEC_STAGE1_SEAT_OK=1")),
                    ("stage2", text.contains("VPty_EXEC_STAGE2_SEAT_OK=1")),
                    ("stage2_done", text.contains("VPty_EXEC_STAGE2_DONE=1")),
                    ("final_verase", text.contains("VPty_EXEC_FINAL_VERASE=127")),
                    ("final_rows", text.contains("VPty_EXEC_FINAL_ROWS=41")),
                    ("final_cols", text.contains("VPty_EXEC_FINAL_COLS=99")),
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
                let guest_pid = parse_value_i32(&text, "VPty_GUEST_PID=").unwrap_or(-1);
                if guest_pid > 1 && guest_pid == s.host_pid {
                    checks.push(("host_guest_pid_diff", false));
                }
                for (n, v) in &checks {
                    if !*v {
                        println!("VPty_ASSERT_FAIL exec_seat:{}", n);
                        ok = false;
                    }
                }
                match snap {
                    Ok(se) => println!(
                        "VPty_HOST_SEAT_SNAPSHOT rows={} cols={} verase={} fg_pgid={}",
                        se.winsize.rows, se.winsize.cols, se.termios.cc[VERASE], se.fg_pgid
                    ),
                    Err(e) => println!("VPty_HOST_SEAT_SNAPSHOT_ERR={}", e),
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL exec_seat spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VPTY_EXEC_SEAT_OK");
        }
        self.case("exec_seat", ok)
    }

    pub fn run_seat_lost(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vpty_test", &["exec-lose-seat"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(8));
                let _ = s.wait_closed(Duration::from_millis(500));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("seat_lost", &bytes);
                let checks = vec![
                    ("exit0", st.map(|e| e.success()).unwrap_or(false)),
                    ("cloexec_set", text.contains("VPty_LOSE_SEAT_CLOEXEC_SET=1")),
                    ("fails0", text.contains("VPty_SEAT_LOST_FAILS=0")),
                    ("ioctl_eio", text.contains("VPty_OK:lost_TCGETS_EIO")),
                    ("fstat_eio", text.contains("VPty_OK:lost_fstat_EIO")),
                    ("readlink_eio", text.contains("VPty_OK:lost_readlink_EIO")),
                    ("stat_eio", text.contains("VPty_OK:lost_stat_EIO")),
                    ("statx_eio", text.contains("VPty_OK:lost_statx_EIO")),
                    (
                        "open_devtty_eio",
                        text.contains("VPty_OK:lost_open_devtty_EIO"),
                    ),
                    ("open_pts0_eio", text.contains("VPty_OK:lost_open_pts0_EIO")),
                    (
                        "helper_marker",
                        text.contains("ZD_VPTY_SEAT_LOST_FAIL_CLOSED_OK"),
                    ),
                ];
                for (n, v) in &checks {
                    if !*v {
                        println!("VPty_ASSERT_FAIL seat_lost:{}", n);
                        ok = false;
                    }
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL seat_lost spawn:{}", e);
                ok = false;
            }
        }
        if ok {
            println!("ZD_VPTY_SEAT_LOST_FAIL_CLOSED_OK");
        }
        self.case("seat_lost", ok)
    }

    pub fn run_winch(&mut self) -> bool {
        let mut ok = true;
        let mut host_winch_ok = false;
        match self.session("/tmp/zd_sv_vpty_test", &["winch"]) {
            Ok(mut s) => {
                if s.wait_for("VPty_WINCH_READY=1", Duration::from_secs(5)) {
                    if let Err(e) = s.resize(40, 100) {
                        println!("VPty_ASSERT_FAIL winch resize err={}", e);
                        ok = false;
                    }
                } else {
                    println!("VPty_ASSERT_FAIL winch: READY timeout");
                    ok = false;
                }
                if !s.wait_for("VPty_WINCH_OK=1", Duration::from_secs(5)) {
                    println!("VPty_ASSERT_FAIL winch: WINCH_OK timeout");
                    ok = false;
                }
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("winch_host", &bytes);
                if !(st.map(|e| e.success()).unwrap_or(false)
                    && text.contains("VPty_WINCH_OK=1 rows=40 cols=100"))
                {
                    ok = false;
                }
                let snap_ok = s
                    .snapshot_state()
                    .map(|se| se.winsize.rows == 40 && se.winsize.cols == 100)
                    .unwrap_or(false);
                if !snap_ok {
                    ok = false;
                    println!("VPty_ASSERT_FAIL winch: host snapshot mismatch");
                }
                host_winch_ok = ok;
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL winch spawn:{}", e);
                ok = false;
            }
        }
        match self.session("/tmp/zd_sv_vpty_test", &["winch-ioctl"]) {
            Ok(mut s) => {
                let st = s.wait_exit(Duration::from_secs(6));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("winch_ioctl", &bytes);
                if !(st.map(|e| e.success()).unwrap_or(false)
                    && text.contains("VPty_WINCH_IOCTL_OK=1"))
                {
                    println!("VPty_ASSERT_FAIL winch_ioctl");
                    ok = false;
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL winch_ioctl spawn:{}", e);
                ok = false;
            }
        }
        if host_winch_ok && ok {
            println!("ZD_VPTY_WINCH_OK");
            println!("VPty_WINCH_IOCTL_PASS=1");
        }
        self.case("winch", ok)
    }

    pub fn run_bash_interactive(&mut self) -> bool {
        let mut ok = true;
        match self.session("/bin/bash", &["-i"]) {
            Ok(mut s) => {
                let mut transcript = Vec::new();
                let prompt_seen = s.wait_for_any(&["# ", "$ ", "bash-"], Duration::from_secs(5));
                println!("VPty_BASH_PROMPT_SEEN={}", prompt_seen.is_some());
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
                if !step(&mut s, "echo VPty_BASH_I_OK=1", "VPty_BASH_I_OK=1", 4) {
                    println!("VPty_ASSERT_FAIL bash: echo marker");
                    ok = false;
                }
                if !step(
                    &mut s,
                    "test -t 0 && echo VPty_BASH_ISATTY_OK=1",
                    "VPty_BASH_ISATTY_OK=1",
                    4,
                ) {
                    println!("VPty_ASSERT_FAIL bash: test -t 0");
                    ok = false;
                }
                let tty_start = s.output_len();
                let _ = s.feed(b"echo \"VPty_TTY_CMD=$(tty)\"\n");
                if !s.wait_for_after(tty_start, "VPty_TTY_CMD=/dev/pts/0", Duration::from_secs(4)) {
                    println!("VPty_ASSERT_FAIL bash: tty");
                    ok = false;
                }
                let stty_start = s.output_len();
                let _ = s.feed(b"stty -a\n");
                let stty_ok = s.wait_for_after(stty_start, "icanon", Duration::from_secs(4))
                    && s.wait_for_after(stty_start, "isig", Duration::from_secs(2))
                    && s.wait_for_after(stty_start, "echo", Duration::from_secs(2));
                if !stty_ok {
                    println!("VPty_ASSERT_FAIL bash: stty -a");
                    ok = false;
                }
                let py_start = s.output_len();
                let _ = s.feed(
                    b"/usr/bin/python3 -c \"import os; print('VPty_PYTTY', os.isatty(0), os.ttyname(0), os.tcgetpgrp(0))\"\n",
                );
                let py_ok = s.wait_for_after(
                    py_start,
                    "VPty_PYTTY True /dev/pts/0 ",
                    Duration::from_secs(5),
                );
                let py_deadline = Instant::now() + Duration::from_secs(5);
                let py_pgrp_ok = loop {
                    let t = sanitize(&s.output_since(py_start));
                    if t.lines()
                        .find_map(|l| {
                            l.trim()
                                .strip_prefix("VPty_PYTTY True /dev/pts/0 ")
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
                    println!("VPty_ASSERT_FAIL bash: python tty");
                    ok = false;
                }
                // read with backspace editing: host canonical ldisc echoes and erases.
                let read_start = s.output_len();
                let _ = s.feed(b"read x; printf 'VPty_READ_RESULT=[%s]\\n' \"$x\"\n");
                std::thread::sleep(Duration::from_millis(250));
                let _ = s.feed(b"abX\x7fY\n");
                if !s.wait_for_after(read_start, "VPty_READ_RESULT=[abY]", Duration::from_secs(5)) {
                    println!("VPty_ASSERT_FAIL bash: read result");
                    ok = false;
                }
                let read_chunk = s.output_since(read_start);
                let echo_ok = contains_bytes(&read_chunk, b"abX\x08 \x08Y");
                if !echo_ok {
                    println!("VPty_ASSERT_FAIL bash: read echo/erase pattern");
                    ok = false;
                }
                if !step(
                    &mut s,
                    "echo VPty_DEVT_TTY_SHELL_OK=1 > /dev/tty",
                    "VPty_DEVT_TTY_SHELL_OK=1",
                    4,
                ) {
                    println!("VPty_ASSERT_FAIL bash: /dev/tty write");
                    ok = false;
                }
                // Background job before Ctrl-C: must not be killed by foreground SIGINT.
                let bg_start = s.output_len();
                let _ = s.feed(b"sleep 20 & echo VPty_BG_STARTED=$!\n");
                if !s.wait_for_after(bg_start, "VPty_BG_STARTED=", Duration::from_secs(4)) {
                    println!("VPty_ASSERT_FAIL bash: bg start");
                    ok = false;
                }
                let jobs_start = s.output_len();
                let _ = s.feed(b"jobs | sed 's/^/VPty_JOB: /'\n");
                let jobs_ok = s.wait_for_after(jobs_start, "VPty_JOB:", Duration::from_secs(4))
                    && s.wait_for_after(jobs_start, "sleep 20", Duration::from_secs(2));
                if !jobs_ok {
                    println!("VPty_ASSERT_FAIL bash: jobs");
                    ok = false;
                }
                // Foreground sleep then Ctrl-C.
                let intr_start = s.output_len();
                let _ = s.feed(b"sleep 30\n");
                std::thread::sleep(Duration::from_millis(400));
                let t0 = Instant::now();
                let _ = s.feed(&[3]);
                std::thread::sleep(Duration::from_millis(400));
                let _ = s.feed(b"echo VPty_AFTER_INTR_OK=1\n");
                if !s.wait_for_after(intr_start, "VPty_AFTER_INTR_OK=1", Duration::from_secs(5)) {
                    println!("VPty_ASSERT_FAIL bash: ctrl-c did not return prompt");
                    ok = false;
                }
                println!("VPty_INTR_ELAPSED_MS={}", t0.elapsed().as_millis());
                let after_start = s.output_len();
                let _ = s.feed(b"kill -0 %1 2>/dev/null && echo VPty_BG_ALIVE_AFTER_INTR=1\n");
                if !s.wait_for_after(
                    after_start,
                    "VPty_BG_ALIVE_AFTER_INTR=1",
                    Duration::from_secs(4),
                ) {
                    println!("VPty_ASSERT_FAIL bash: background job killed by foreground SIGINT");
                    ok = false;
                }
                let clean_start = s.output_len();
                let _ = s.feed(b"kill %1 2>/dev/null; wait 2>/dev/null; echo VPty_BG_CLEANED=1\n");
                let _ = s.wait_for_after(clean_start, "VPty_BG_CLEANED=1", Duration::from_secs(4));
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(400));
                if !st.map(|e| e.success()).unwrap_or(false) {
                    println!("VPty_ASSERT_FAIL bash: exit status");
                    ok = false;
                }
                transcript.extend_from_slice(&s.output_bytes());
                let text = sanitize(&transcript);
                if text.contains("no job control")
                    || text.contains("cannot set terminal process group")
                    || text.contains("can't access tty")
                {
                    println!("VPty_ASSERT_FAIL bash: job control warning present");
                    ok = false;
                }
                dump_transcript("bash_interactive", &transcript);
                if ok {
                    println!("ZD_VPTY_BASH_I_OK");
                    println!("ZD_VPTY_INTR_OK");
                    println!("ZD_VPTY_JOBS_OK");
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL bash spawn:{}", e);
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
                let _ = s.feed(b"echo VPty_DASH_I_OK=1\n");
                if !s.wait_for_after(a, "VPty_DASH_I_OK=1", Duration::from_secs(4)) {
                    println!("VPty_ASSERT_FAIL dash: echo");
                    ok = false;
                }
                let b = s.output_len();
                let _ = s.feed(b"test -t 0 && echo VPty_DASH_ISATTY_OK=1\n");
                if !s.wait_for_after(b, "VPty_DASH_ISATTY_OK=1", Duration::from_secs(4)) {
                    println!("VPty_ASSERT_FAIL dash: test -t 0");
                    ok = false;
                }
                let c = s.output_len();
                let _ = s.feed(b"echo \"VPty_DASH_TTY=$(tty)\"\n");
                if !s.wait_for_after(c, "VPty_DASH_TTY=/dev/pts/0", Duration::from_secs(4)) {
                    println!("VPty_ASSERT_FAIL dash: tty");
                    ok = false;
                }
                let _ = s.feed(b"exit\n");
                let st = s.wait_exit(Duration::from_secs(4));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                dump_transcript("dash_interactive", &bytes);
                if text.contains("job control") {
                    println!("VPty_ASSERT_FAIL dash: job control warning");
                    ok = false;
                }
                if !st.map(|e| e.success()).unwrap_or(false) {
                    println!("VPty_ASSERT_FAIL dash: exit status");
                    ok = false;
                }
                if ok {
                    println!("ZD_VPTY_DASH_I_OK");
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL dash spawn:{}", e);
                ok = false;
            }
        }
        self.case("dash_interactive", ok)
    }

    pub fn run_read_line_static(&mut self) -> bool {
        let mut ok = true;
        match self.session("/tmp/zd_sv_vpty_test", &["read-line"]) {
            Ok(mut s) => {
                std::thread::sleep(Duration::from_millis(200));
                let _ = s.feed(b"abX\x7fY\n");
                let st = s.wait_exit(Duration::from_secs(5));
                let _ = s.wait_closed(Duration::from_millis(300));
                let bytes = s.output_bytes();
                let text = sanitize(&bytes);
                let echo_ok = contains_bytes(&bytes, b"abX\x08 \x08Y");
                let val_ok = text.contains("VPty_READ_LINE_VAL=[abY\n]")
                    && text.contains("VPty_READ_LINE_OK=1");
                if !(st.map(|e| e.success()).unwrap_or(false) && echo_ok && val_ok) {
                    println!(
                        "VPty_ASSERT_FAIL read_line_static echo={} val={}",
                        echo_ok, val_ok
                    );
                    ok = false;
                }
                dump_transcript("read_line_static", &bytes);
                if ok {
                    println!("ZD_VPTY_READ_LINE_OK");
                }
            }
            Err(e) => {
                println!("VPty_ASSERT_FAIL read_line_static spawn:{}", e);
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
        println!(
            "ZD_VPTY_SUITE failed_cases={} all_pass={}",
            self.failures,
            if all && self.failures == 0 { 1 } else { 0 }
        );
        if all && self.failures == 0 {
            println!("ZD_VPTY_T35A_BATCH1_OK");
            true
        } else {
            println!("ZD_VPTY_T35A_BATCH1_FAIL=1");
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
