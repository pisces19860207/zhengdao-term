// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! zd_pty 真机自测（不依赖 JNI）：`cargo build --bin zd_pty_selftest --target aarch64-linux-android`
//! 后 `adb push` 到 `/data/local/tmp/` 执行，验证 fork/openpty/exec/读写/等待/退出码。
//! 1) 双向 PTY：sh 读一行输入并回显 GOT:<line>，exit 7 → wait_for 必须返回 7；
//! 2) 信号退出：sh 自杀 SIGTERM → wait_for 必须返回 -15；
//! 3) set_window_size 可调用不崩。

#[cfg(unix)]
fn main() {
    use std::io::Write;

    let shell = if cfg!(target_os = "android") {
        "/system/bin/sh"
    } else {
        "/bin/sh"
    };
    let args = vec![
        "sh".to_string(),
        "-c".to_string(),
        "read line; echo GOT:$line; exit 7".to_string(),
    ];
    let env = vec!["PATH=/system/bin:/system/xbin:/usr/bin:/bin".to_string()];

    let pty = match zd_pty::pty::spawn(shell, "/", &args, &env, 24, 80, 8, 16) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("SPAWN_FAILED: {e}");
            std::process::exit(2);
        }
    };
    let (master_fd, pid) = pty.into_raw();
    zd_pty::pty::set_window_size(master_fd, 30, 100, 8, 16);

    // 往 master 写一行（给 sh 的 read）
    let msg = b"hello\n";
    let _ = unsafe {
        libc::write(
            master_fd,
            msg.as_ptr() as *const libc::c_void,
            msg.len(),
        )
    };

    // 读回所有输出（子进程退出后 slave 全关，Linux/Android 读 master 返回 EIO → 结束）
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = unsafe {
            libc::read(
                master_fd,
                buf.as_mut_ptr() as *mut libc::c_void,
                buf.len(),
            )
        };
        if n > 0 {
            out.extend_from_slice(&buf[..n as usize]);
        } else {
            break;
        }
    }
    let code = zd_pty::pty::wait_for(pid);
    zd_pty::pty::close_fd(master_fd);

    let text = String::from_utf8_lossy(&out);
    println!("--- pty output ---\n{}------------------", text);
    println!("exit_code={code} (expect 7)");
    let ok1 = text.contains("GOT:hello") && code == 7;
    if !ok1 {
        eprintln!("SELFTEST_FAILED: pty echo/exit mismatch");
        std::process::exit(1);
    }

    // 信号退出：wait_for 返回 -signal
    let args2 = vec![
        "sh".to_string(),
        "-c".to_string(),
        "kill -TERM $$".to_string(),
    ];
    let p2 = match zd_pty::pty::spawn(shell, "/", &args2, &env, 24, 80, 8, 16) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("SPAWN2_FAILED: {e}");
            std::process::exit(2);
        }
    };
    let (master_fd2, pid2) = p2.into_raw();
    loop {
        let n = unsafe {
            libc::read(
                master_fd2,
                buf.as_mut_ptr() as *mut libc::c_void,
                buf.len(),
            )
        };
        if n <= 0 {
            break;
        }
    }
    let code2 = zd_pty::pty::wait_for(pid2);
    zd_pty::pty::close_fd(master_fd2);
    println!("exit_code2={code2} (expect -15)");
    if code2 != -15 {
        eprintln!("SELFTEST_FAILED: signal exit mismatch");
        std::process::exit(1);
    }

    let _ = std::io::stdout().flush();
    println!("ZD_PTY_SELFTEST_OK");
}

#[cfg(not(unix))]
fn main() {
    eprintln!("zd_pty_selftest: only unix targets");
}
