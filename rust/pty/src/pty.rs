// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! 平台层：伪终端创建 / 尺寸控制 / 子进程等待（POSIX / Android 实现）。
//!
//! 行为逐条对齐 `terminal-core/src/main/cpp/termux/termux.c` 的 create_subprocess /
//! setPtyWindowSize / setPtyUTF8Mode / waitFor / close：
//! - open `/dev/ptmx`（O_RDWR|O_CLOEXEC）→ grantpt/unlockpt/ptsname_r；
//! - termios：IUTF8 打开、关 IXON/IXOFF（防止 Ctrl+S 卡住显示）；
//! - TIOCSWINSZ 设初始行列 + 像素（列×单元格宽、行×单元格高，u16 截断）；
//! - fork：子进程解除被 Android JVM 屏蔽的信号 → close(ptm) → setsid() → open(pts) →
//!   dup2 到 0/1/2 → 关掉 >2 的 fd（保留 /proc/self/fd 的 dirfd）→ 清环境并写入 envVars →
//!   chdir(cwd)（失败只告警不退出）→ execvp(cmd, argv)（失败写 stderr 后 _exit(1)）。
//!
//! ⚠️ fork 后子进程里**只调 libc**：不分配不析构不取锁（JVM 进程是多线程的，
//!    在子进程里碰 Rust 分配器/锁可能死锁）。所有 CString/指针在 fork 前备好。

use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::RawFd;

use crate::winsize;

/// 子进程创建成功后返回给调用方的句柄。
pub struct SpawnedPty {
    /// `/dev/ptmx` 的 master 端 fd。
    pub master_fd: RawFd,
    /// 子进程 pid。
    pub pid: libc::pid_t,
}

extern "C" {
    /// libc 的 `environ`（bionic / glibc 同名符号）。子进程里直接改指针替换环境，
    /// 避免 `clearenv`/`putenv` 的 malloc（fork 后不安全）。
    #[link_name = "environ"]
    static mut ENVIRON: *mut *mut libc::c_char;
}

fn c_string(s: &str) -> io::Result<CString> {
    CString::new(s).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "string contains NUL"))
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
            if off + 19 > n {
                break;
            }
            // linux_dirent64: u64 d_ino; i64 d_off; u16 d_reclen; u8 d_type; char d_name[];
            let reclen = u16::from_ne_bytes([buf[off + 16], buf[off + 17]]) as usize;
            if reclen == 0 || off + reclen > n {
                break;
            }
            let name = &buf[off + 19..off + reclen];
            let mut fd: i32 = 0;
            let mut valid = true;
            for &b in name {
                if b == 0 {
                    break;
                }
                if !b.is_ascii_digit() {
                    valid = false;
                    break;
                }
                fd = fd * 10 + (b - b'0') as i32;
            }
            if valid && fd > 2 && fd != dir_fd {
                libc::close(fd);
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
    let c_cmd = c_string(cmd)?;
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
    // 空环境数组必须在 fork 前定义并存活到 execvp 调用之后；若定义在子作用域会悬垂。
    let empty_env: [*mut libc::c_char; 1] = [std::ptr::null_mut()];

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
        });
    }

    // ── 4. 子进程（只调 libc，永不返回）───────────────────────────────────
    unsafe {
        // Android JVM 可能屏蔽了信号：全部解除（与 C 的 sigfillset + SIG_UNBLOCK 一致）。
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut set);
        libc::sigprocmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());

        libc::close(ptm);
        libc::setsid();

        let pts = libc::open(c_pts.as_ptr(), libc::O_RDWR);
        if pts < 0 {
            libc::_exit(-1);
        }
        libc::dup2(pts, 0);
        libc::dup2(pts, 1);
        libc::dup2(pts, 2);

        // 关掉 >2 的 fd（保留 /proc/self/fd 的 dirfd），不调用 opendir/malloc。
        close_extra_fds();

        // 环境：C 的做法是 clearenv() 后逐条 putenv(*envp)。这里直接改 environ 指针，
        // 语义相同（envVars 非空=只剩这些；为空=空环境）且不在子进程里 malloc。
        if env_has {
            ENVIRON = envp_ptrs.as_mut_ptr();
        } else {
            ENVIRON = empty_env.as_ptr() as *mut *mut libc::c_char;
        }

        if libc::chdir(c_cwd.as_ptr()) != 0 {
            let _ = libc::write(2, chdir_err.as_ptr() as *const libc::c_void, chdir_err.len());
        }

        let argv_arg = if argv_has {
            argv_ptrs.as_ptr() as *const *const libc::c_char
        } else {
            std::ptr::null()
        };
        libc::execvp(c_cmd.as_ptr(), argv_arg);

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

/// 对应 C `waitFor`：阻塞等子进程；退出返回退出码，被信号杀返回负信号号，其他 0。
pub fn wait_for(pid: libc::pid_t) -> i32 {
    let mut status: libc::c_int = 0;
    loop {
        let r = unsafe { libc::waitpid(pid, &mut status, 0) };
        if r == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        break;
    }
    winsize::decode_wait_status(status)
}

/// 对应 C `close`：关闭 fd。
pub fn close_fd(fd: RawFd) {
    unsafe {
        libc::close(fd);
    }
}
