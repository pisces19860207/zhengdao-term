// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 平台层：伪终端创建 / 尺寸控制 / 子进程等待（POSIX / Linux 标准接口实现）。
//!
//! 对应 JNI 桥的 createSubprocess / setPtyWindowSize / setPtyUTF8Mode / waitFor / close：
//! - open `/dev/ptmx`（O_RDWR|O_CLOEXEC）→ grantpt/unlockpt/ptsname_r；
//! - termios：IUTF8 打开、关 IXON/IXOFF（防止 Ctrl+S 卡住显示）；
//! - TIOCSWINSZ 设初始行列 + 像素（列×单元格宽、行×单元格高，u16 截断）；
//! - fork：子进程解除被 Android JVM 屏蔽的信号 → close(ptm) → setsid() → open(pts) →
//!   dup2 到 0/1/2 → 关掉 >2 的 fd（保留 /proc/self/fd 的 dirfd）→ 设环境 →
//!   chdir(cwd)（失败写 stderr 后 _exit(1)，不在继承 cwd 里硬跑）→ execve(预解析路径, argv, envp)（失败写 stderr 后 _exit(1)）。
//!
//! ⚠️ fork 后子进程里**只调 libc 的异步信号安全函数**：不分配不析构不取锁（JVM 进程是多线程的，
//!    在子进程里碰 Rust 分配器/锁可能死锁）。可执行文件路径、argv/envp、错误提示在 fork 前备好；
//!    PATH 查找也在 fork 前完成，子进程直接 execve，不调用 execvp。

use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::RawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::winsize;

/// 子进程创建成功后返回给调用方的句柄。
///
/// 所有权契约：在调用 [`SpawnedPty::into_raw`] 之前，资源由 Rust 负责；如果句柄在交出前被丢弃
/// （例如 JNI 回写 pid 失败），Drop 会关闭 master fd、杀掉并回收子进程，避免泄漏孤儿/僵尸进程。
pub struct SpawnedPty {
    master_fd: RawFd,
    pid: libc::pid_t,
    owned: bool,
}

impl SpawnedPty {
    pub fn master_fd(&self) -> RawFd {
        self.master_fd
    }

    pub fn pid(&self) -> libc::pid_t {
        self.pid
    }

    /// 把 fd 与 pid 的所有权转交给调用方（调用方负责 close / wait）。
    pub fn into_raw(mut self) -> (RawFd, libc::pid_t) {
        self.owned = false;
        (self.master_fd, self.pid)
    }
}

impl Drop for SpawnedPty {
    fn drop(&mut self) {
        if self.owned {
            terminate_and_reap(self.pid);
            close_fd(self.master_fd);
        }
    }
}

/// 杀掉并回收子进程（用于启动失败/资源所有权未转交时的兜底）。
pub fn terminate_and_reap(pid: libc::pid_t) {
    if pid <= 0 {
        return;
    }
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
    // 阻塞回收避免僵尸；EINTR 在 wait_for 内重试，ECHILD 表示已被其他线程回收。
    let _ = wait_for(pid);
}

fn c_string(s: &str) -> io::Result<CString> {
    CString::new(s).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "string contains NUL"))
}

/// 只在调用方给的 `env_vars` 里找 PATH；没有就返回 None（**不回退宿主 PATH** ——
/// Android 上宿主 PATH 含 /system/bin，会把 guest 同名命令解析到宿主 toybox）。
fn env_path(env_vars: &[String]) -> Option<String> {
    for e in env_vars {
        if let Some(v) = e.strip_prefix("PATH=") {
            return Some(v.to_string());
        }
    }
    None
}

/// fork 前按 execvp 语义解析可执行文件路径（含 '/' 直接用；否则查 PATH）。
/// 失败时返回原始 cmd，让子进程 execve 按正常 errno 失败。
fn resolve_executable(cmd: &str, env_vars: &[String]) -> io::Result<CString> {
    if cmd.contains('/') {
        return c_string(cmd);
    }
    if let Some(path_var) = env_path(env_vars) {
        for dir in path_var.split(':') {
            let candidate = if dir.is_empty() {
                cmd.to_string()
            } else if dir.ends_with('/') {
                format!("{dir}{cmd}")
            } else {
                format!("{dir}/{cmd}")
            };
            let p = Path::new(&candidate);
            let is_file = std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false);
            if !is_file {
                continue;
            }
            let executable = std::fs::metadata(p)
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false);
            let c_cand = match c_string(&candidate) {
                Ok(c) => c,
                Err(_) => continue,
            };
            let access_ok = unsafe { libc::access(c_cand.as_ptr(), libc::X_OK) == 0 };
            if executable && access_ok {
                return Ok(c_cand);
            }
        }
    }
    c_string(cmd)
}

/// 从 `/proc/self/fd` 里的目录项名解析 fd；纯数字才算，溢出/非数字返回 None（绝不 panic）。
fn parse_fd_name(name: &[u8]) -> Option<i32> {
    let mut fd: i32 = 0;
    let mut any = false;
    for &b in name {
        if b == 0 {
            break;
        }
        if !b.is_ascii_digit() {
            return None;
        }
        any = true;
        fd = fd.checked_mul(10)?.checked_add((b - b'0') as i32)?;
    }
    if any { Some(fd) } else { None }
}

/// fork 后的子进程里关闭除 0/1/2 与内部目录 fd 以外的所有 fd。
/// 直接用 open/getdents64/close（不经 opendir/malloc），避免在子进程里触碰堆或 stdio 锁。
unsafe fn close_extra_fds() {
    let dir_fd = libc::open(c"/proc/self/fd".as_ptr(), libc::O_RDONLY);
    if dir_fd < 0 {
        return;
    }
    let mut buf = [0u8; 1024];
    loop {
        let n = libc::syscall(
            libc::SYS_getdents64,
            dir_fd,
            buf.as_mut_ptr(),
            buf.len(),
        ) as isize;
        if n <= 0 {
            break;
        }
        let n = n as usize;
        let mut off = 0usize;
        while off + 19 <= n {
            // linux_dirent64: u64 d_ino; i64 d_off; u16 d_reclen; u8 d_type; char d_name[];
            let reclen = u16::from_ne_bytes([buf[off + 16], buf[off + 17]]) as usize;
            if reclen == 0 || off + reclen > n {
                break;
            }
            let name = &buf[off + 19..off + reclen];
            if let Some(fd) = parse_fd_name(name) {
                if fd > 2 && fd != dir_fd {
                    libc::close(fd);
                }
            }
            off += reclen;
        }
    }
    libc::close(dir_fd);
}

/// 对应 C `createSubprocess`：建 pty、fork、exec。
///
/// `args` 为空时与 C 的 `argv == NULL` 等价（一般调用方都会带 argv[0]）；
/// `env_vars` 为空时清空环境（与 C 的 `clearenv()` + 无 `putenv` 等价）。
pub fn spawn(
    cmd: &str,
    cwd: &str,
    args: &[String],
    env_vars: &[String],
    rows: i32,
    cols: i32,
    cell_width: i32,
    cell_height: i32,
) -> io::Result<SpawnedPty> {
    let c_cmd = resolve_executable(cmd, env_vars)?;
    let c_cwd = c_string(cwd)?;

    let c_args: Vec<CString> = args
        .iter()
        .map(|a| c_string(a))
        .collect::<io::Result<Vec<_>>>()?;
    let mut argv_ptrs: Vec<*mut libc::c_char> = c_args
        .iter()
        .map(|s| s.as_ptr() as *mut libc::c_char)
        .collect();
    let argv_has = !argv_ptrs.is_empty();
    argv_ptrs.push(std::ptr::null_mut());

    let c_env: Vec<CString> = env_vars
        .iter()
        .map(|e| c_string(e))
        .collect::<io::Result<Vec<_>>>()?;
    let mut envp_ptrs: Vec<*mut libc::c_char> = c_env
        .iter()
        .map(|s| s.as_ptr() as *mut libc::c_char)
        .collect();
    let env_has = !envp_ptrs.is_empty();
    envp_ptrs.push(std::ptr::null_mut());

    // fork 前把失败提示都准备好（子进程里不能格式化/分配）。
    let chdir_err = format!("zd_pty: chdir(\"{cwd}\") failed\n").into_bytes();
    let exec_err = format!("zd_pty: exec(\"{cmd}\") failed\n").into_bytes();
    // 空环境数组必须在 fork 前定义并存活到 execve 调用之后；若定义在子作用域会悬垂。
    let empty_env: [*mut libc::c_char; 1] = [std::ptr::null_mut()];
    let envp_arg: *const *const libc::c_char = if env_has {
        envp_ptrs.as_ptr() as *const *const libc::c_char
    } else {
        empty_env.as_ptr() as *const *const libc::c_char
    };

    // ── 1. master：open /dev/ptmx + grantpt/unlockpt/ptsname_r ──────────────
    let ptm = unsafe {
        libc::open(
            c"/dev/ptmx".as_ptr(),
            libc::O_RDWR | libc::O_CLOEXEC,
        )
    };
    if ptm < 0 {
        return Err(io::Error::last_os_error());
    }

    let mut name_buf = [0 as libc::c_char; 64];
    let setup_ok = unsafe {
        libc::grantpt(ptm) == 0
            && libc::unlockpt(ptm) == 0
            && libc::ptsname_r(ptm, name_buf.as_mut_ptr(), name_buf.len()) == 0
    };
    if !setup_ok {
        let err = io::Error::last_os_error();
        unsafe { libc::close(ptm) };
        return Err(err);
    }
    let c_pts = unsafe { CStr::from_ptr(name_buf.as_ptr()) }.to_owned();

    // ── 2. termios + 初始 winsize ──────────────────────────────────────────
    unsafe {
        let mut tios: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(ptm, &mut tios) == 0 {
            tios.c_iflag |= libc::IUTF8;
            tios.c_iflag &= !(libc::IXON | libc::IXOFF);
            libc::tcsetattr(ptm, libc::TCSANOW, &tios);
        }
        let (r, c, xp, yp) = winsize::encode(rows, cols, cell_width, cell_height);
        let ws = libc::winsize {
            ws_row: r,
            ws_col: c,
            ws_xpixel: xp,
            ws_ypixel: yp,
        };
        libc::ioctl(ptm, libc::TIOCSWINSZ, &ws);
    }

    // ── 3. fork ───────────────────────────────────────────────────────────
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        let err = io::Error::last_os_error();
        unsafe { libc::close(ptm) };
        return Err(err);
    }
    if pid > 0 {
        return Ok(SpawnedPty {
            master_fd: ptm,
            pid,
            owned: true,
        });
    }

    // ── 4. 子进程（只调 libc 异步信号安全函数，永不返回）──────────────────
    unsafe {
        // Android JVM 可能屏蔽了信号：全部解除（与 C 的 sigfillset + SIG_UNBLOCK 一致）。
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut set);
        libc::sigprocmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());

        libc::close(ptm);
        if libc::setsid() < 0 {
            let msg = b"zd_pty: setsid failed\n";
            let _ = libc::write(2, msg.as_ptr() as *const libc::c_void, msg.len());
            libc::_exit(1);
        }

        let pts = libc::open(c_pts.as_ptr(), libc::O_RDWR);
        if pts < 0 {
            let msg = b"zd_pty: open slave pts failed\n";
            let _ = libc::write(2, msg.as_ptr() as *const libc::c_void, msg.len());
            libc::_exit(1);
        }
        if libc::dup2(pts, 0) < 0 || libc::dup2(pts, 1) < 0 || libc::dup2(pts, 2) < 0 {
            let msg = b"zd_pty: dup2 slave pts failed\n";
            let _ = libc::write(2, msg.as_ptr() as *const libc::c_void, msg.len());
            libc::_exit(1);
        }
        if pts > 2 {
            libc::close(pts);
        }

        // 关掉 >2 的 fd（保留 /proc/self/fd 的 dirfd），不调用 opendir/malloc。
        close_extra_fds();

        if libc::chdir(c_cwd.as_ptr()) != 0 {
            let _ = libc::write(2, chdir_err.as_ptr() as *const libc::c_void, chdir_err.len());
            libc::_exit(1);
        }

        let argv_arg = if argv_has {
            argv_ptrs.as_ptr() as *const *const libc::c_char
        } else {
            std::ptr::null()
        };
        libc::execve(c_cmd.as_ptr(), argv_arg, envp_arg);

        let _ = libc::write(2, exec_err.as_ptr() as *const libc::c_void, exec_err.len());
        libc::_exit(1);
    }
}

/// 对应 C `setPtyWindowSize`：改 pty 尺寸（行列 + 像素，u16 截断口径同 [`winsize::encode`]）。
pub fn set_window_size(fd: RawFd, rows: i32, cols: i32, cell_width: i32, cell_height: i32) {
    let (r, c, xp, yp) = winsize::encode(rows, cols, cell_width, cell_height);
    let ws = libc::winsize {
        ws_row: r,
        ws_col: c,
        ws_xpixel: xp,
        ws_ypixel: yp,
    };
    unsafe {
        libc::ioctl(fd, libc::TIOCSWINSZ, &ws);
    }
}

/// 对应 C `setPtyUTF8Mode`：确保 IUTF8 打开（幂等）。
pub fn set_utf8_mode(fd: RawFd) {
    unsafe {
        let mut tios: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut tios) == 0 && (tios.c_iflag & libc::IUTF8) == 0 {
            tios.c_iflag |= libc::IUTF8;
            libc::tcsetattr(fd, libc::TCSANOW, &tios);
        }
    }
}

/// 对应 C `waitFor`：阻塞等子进程；退出返回退出码，被信号杀返回负信号号，
/// 其他状态 0；`waitpid` 失败（如 ECHILD，已被别处回收）返回 [`winsize::WAIT_FAILED`]，
/// 不再把 status=0 冒充成"正常退出 0"。
pub fn wait_for(pid: libc::pid_t) -> i32 {
    let mut status: libc::c_int = 0;
    loop {
        let r = unsafe { libc::waitpid(pid, &mut status, 0) };
        if r == -1 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return winsize::WAIT_FAILED;
        }
        if r > 0 {
            return winsize::decode_wait_status(status);
        }
        return winsize::WAIT_FAILED;
    }
}

/// 对应 C `close`：关闭 fd。
pub fn close_fd(fd: RawFd) {
    unsafe {
        libc::close(fd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn resolve_executable_with_slash_keeps_path() {
        let c = resolve_executable("/bin/sh", &[]).unwrap();
        assert_eq!(c.to_str().unwrap(), "/bin/sh");
    }

    #[test]
    fn resolve_executable_without_path_does_not_use_host_path() {
        // 空环境没有 PATH：不许回退宿主 PATH 去搜 /usr/bin/sh
        assert_eq!(env_path(&[]), None);
        let c = resolve_executable("sh", &[]).unwrap();
        assert_eq!(c.to_str().unwrap(), "sh");
    }

    #[test]
    fn parse_fd_name_rejects_overflow_and_garbage() {
        assert_eq!(parse_fd_name(b"12\0"), Some(12));
        assert_eq!(parse_fd_name(b"999999999999999999999\0"), None);
        assert_eq!(parse_fd_name(b"1a\0"), None);
        assert_eq!(parse_fd_name(b"\0"), None);
    }

    #[test]
    fn wait_for_reaped_child_returns_wait_failed_not_zero() {
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0, "fork failed");
        if pid == 0 {
            unsafe { libc::_exit(3) };
        }
        let mut st: libc::c_int = 0;
        let r = unsafe { libc::waitpid(pid, &mut st, 0) };
        assert_eq!(r, pid);
        assert_eq!(wait_for(pid), crate::winsize::WAIT_FAILED);
    }

    #[test]
    fn spawn_chdir_failure_exits_nonzero() {
        let shell = if cfg!(target_os = "android") { "/system/bin/sh" } else { "/bin/sh" };
        let env = vec!["PATH=/system/bin:/system/xbin:/usr/bin:/bin".to_string()];
        let p = spawn(shell, "/definitely/not/a/dir", &["sh".to_string()], &env, 24, 80, 8, 16)
            .expect("fork 本身应成功");
        let (fd, pid) = p.into_raw();
        // 排空 pty 输出（子进程会写 chdir 失败提示后 _exit(1)）
        let mut buf = [0u8; 256];
        loop {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n <= 0 {
                break;
            }
        }
        let code = wait_for(pid);
        close_fd(fd);
        assert_eq!(code, 1, "chdir 失败应在继承 cwd 里硬跑之前就 _exit(1)");
    }

    #[test]
    fn resolve_executable_searches_configured_path_before_host_path() {
        let dir = std::env::temp_dir().join(format!("zd_pty_resolve_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("zd-test-tool");
        std::fs::write(&exe, b"#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();

        let env = vec![format!("PATH={}", dir.display())];
        let c = resolve_executable("zd-test-tool", &env).unwrap();
        assert_eq!(c.to_str().unwrap(), exe.to_str().unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
