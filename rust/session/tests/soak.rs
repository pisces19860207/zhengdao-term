// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//!
//! 会话宿主长跑回归：反复 spawn/输出/退出/重建，确认 PTY master/write fd、
//! 读线程、回收线程与内存不随会话次数增长；真实 Android 生命周期（phantom killer）
//! 仍由真机验收覆盖，这里固化可在 CI/Linux 复现的资源不泄漏基线。
#![cfg(unix)]

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use zd_session::buffer::TakeResult;
use zd_session::host::{LaunchSpec, SessionHost};
use zd_session::PaneId;

/// 多个用例都要读全进程的 `/proc/self/fd`、`Threads:`、`VmRSS:`；测试二进制默认并行跑，
/// 会互相把对方当时打开的 PTY/fd 算进自己的基线（CI 曾出现 `before=8 after=10` 假泄漏）。
/// 进程级读数串行化：同一时刻只允许一个用例做 spawn/退出计量。
static PROC_SNAPSHOT_LOCK: Mutex<()> = Mutex::new(());

fn lock_proc_snapshot() -> MutexGuard<'static, ()> {
    PROC_SNAPSHOT_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn test_spec(script: &str) -> LaunchSpec {
    LaunchSpec {
        cmd: "/bin/sh".to_string(),
        cwd: "/".to_string(),
        args: vec!["sh".to_string(), "-c".to_string(), script.to_string()],
        env: vec!["PATH=/usr/bin:/bin".to_string()],
        cell_width: 8,
        cell_height: 16,
    }
}

fn read_until_eof(host: &SessionHost, pane: PaneId, timeout_ms: i32) -> Vec<u8> {
    let mut out = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1) as u64);
    loop {
        let remain = deadline.saturating_duration_since(Instant::now());
        let wait = (remain.as_millis() as i32).clamp(1, 100);
        match host.take_output(pane, 4096, wait) {
            Some(TakeResult::Data(bytes)) => out.extend_from_slice(&bytes),
            Some(TakeResult::Timeout) => {
                if Instant::now() >= deadline {
                    break;
                }
            }
            Some(TakeResult::Eof) | None => break,
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn proc_fd_count() -> Option<usize> {
    std::fs::read_dir("/proc/self/fd").ok().map(|rd| rd.count())
}

#[cfg(not(target_os = "linux"))]
fn proc_fd_count() -> Option<usize> {
    None
}

#[cfg(target_os = "linux")]
fn proc_status_value(key: &str) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    text.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?;
        rest.split_whitespace().next()?.parse::<u64>().ok()
    })
}

#[cfg(not(target_os = "linux"))]
fn proc_status_value(_key: &str) -> Option<u64> {
    None
}

fn one_round(script: &str) {
    let (host, info) = SessionHost::new(test_spec(script), 80, 24).unwrap();
    assert_eq!(host.wait_exit(info.pane_id), Some(0));
    drop(host);
}

#[test]
fn repeated_spawn_exit_does_not_leak_fds_or_threads() {
    let _serial = lock_proc_snapshot();
    // 预热：把测试框架首次分配的 fd、线程栈缓存排除在基线之外。
    one_round("printf warm; exit 0");

    let fd_before = proc_fd_count();
    let threads_before = proc_status_value("Threads:");
    for i in 0..24 {
        let (host, info) = SessionHost::new(test_spec("printf ok; exit 0"), 80, 24).unwrap();
        let out = read_until_eof(&host, info.pane_id, 3000);
        assert_eq!(String::from_utf8_lossy(&out), "ok", "第 {i} 轮输出异常");
        assert_eq!(host.wait_exit(info.pane_id), Some(0), "第 {i} 轮退出码异常");
        assert!(!host.pane_alive(info.pane_id));
        drop(host);
    }
    if let (Some(before), Some(after)) = (fd_before, proc_fd_count()) {
        assert!(
            after <= before + 1,
            "反复 spawn/退出后 fd 泄漏：before={before} after={after}"
        );
    }
    if let (Some(before), Some(after)) = (threads_before, proc_status_value("Threads:")) {
        assert!(
            after <= before + 1,
            "反复 spawn/退出后线程泄漏：before={before} after={after}"
        );
    }
}

#[test]
fn large_output_and_split_close_cycles_stay_responsive() {
    let _serial = lock_proc_snapshot();
    // 2000 行 × 约 100B，远超 4KiB 输出队列容量；读线程必须持续搬走、队列丢最旧但
    // 保留最新尾部（SOAK-END），且子进程不能因 PTY 写满而卡死。
    let chunk_script = "i=0; while [ $i -lt 2000 ]; do printf '%0100d\\n' \"$i\"; i=$((i+1)); done; printf 'SOAK-END\\n'; exit 0";
    for _ in 0..3 {
        let (host, info) = SessionHost::new_with_cap(test_spec(chunk_script), 80, 24, 4096).unwrap();
        let out = read_until_eof(&host, info.pane_id, 5000);
        let text = String::from_utf8_lossy(&out);
        assert!(!out.is_empty(), "大输出没有收到任何字节");
        assert!(text.contains("SOAK-END"), "大输出丢失最新尾部：tail={:?}", &text[text.len().saturating_sub(80)..]);
        assert_eq!(host.wait_exit(info.pane_id), Some(0));
    }

    // 副 pane 反复创建/关闭，主 pane 保持存活，fd/线程回到基线。
    let (mut host, _main) = SessionHost::new(test_spec("sleep 30"), 80, 24).unwrap();
    for _ in 0..8 {
        let sec = host.split_pane().unwrap();
        assert!(sec.pid > 0);
        let _ = host.close_pane(sec.pane_id).unwrap();
    }
    let fd_mid = proc_fd_count();
    let threads_mid = proc_status_value("Threads:");
    drop(host);
    if let (Some(before), Some(after)) = (fd_mid, proc_fd_count()) {
        assert!(
            after <= before,
            "关闭宿主后 fd 未回落：before={before} after={after}"
        );
    }
    if let (Some(before), Some(after)) = (threads_mid, proc_status_value("Threads:")) {
        assert!(
            after <= before,
            "关闭宿主后线程未回落：before={before} after={after}"
        );
    }
}

/// 显式长跑（默认 `cargo test` 不跑）：CI 用 `--ignored --test-threads=1 soak_` 触发。
#[test]
#[ignore]
fn soak_sustained_spawn_exit_fd_thread_rss_stable() {
    let _serial = lock_proc_snapshot();
    one_round("printf warm; exit 0");
    let fd_before = proc_fd_count();
    let threads_before = proc_status_value("Threads:");
    let rss_before = proc_status_value("VmRSS:");
    let cycles = 200u32;
    for i in 0..cycles {
        let (host, info) = SessionHost::new(test_spec("printf soak; exit 0"), 80, 24).unwrap();
        let out = read_until_eof(&host, info.pane_id, 3000);
        assert_eq!(String::from_utf8_lossy(&out), "soak", "第 {i} 轮输出异常");
        assert_eq!(host.wait_exit(info.pane_id), Some(0), "第 {i} 轮退出码异常");
        drop(host);
    }
    if let (Some(before), Some(after)) = (fd_before, proc_fd_count()) {
        assert!(after <= before + 1, "长跑 fd 泄漏：{before} -> {after}");
    }
    if let (Some(before), Some(after)) = (threads_before, proc_status_value("Threads:")) {
        assert!(after <= before + 1, "长跑线程泄漏：{before} -> {after}");
    }
    if let (Some(before), Some(after)) = (rss_before, proc_status_value("VmRSS:")) {
        // 200 轮之后 RSS 仍应稳定在同一量级（允许 64MiB 分配器波动）。
        assert!(
            after <= before + 64 * 1024,
            "长跑 RSS 异常增长：{before} kB -> {after} kB"
        );
    }
}