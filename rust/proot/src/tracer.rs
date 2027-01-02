// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//! ptrace 系统调用跟踪器（仅 aarch64 Unix/Android 编译）。
//!
//! 只依赖 Linux UAPI：PTRACE_* / 系统调用号 / arm64 结构体布局；不含任何上游 proot 代码。
//! 核心能力：
//! - 路径参数翻译（openat/stat/execve/...）：guest 路径 → rootfs/bind 宿主路径（含 guest 软链解析）；
//! - execve 重写：把 guest execve 改成 execve(自身 --zd-loader ...)，由 [`crate::loader`] 在用户态装载；
//! - `-0` 伪 root：getuid/getgid 等返回 0、chown/setuid 等吃掉、stat 的 uid/gid 改写为 0；
//! - `--link2symlink`：硬链失败时，普通文件降级为独立副本，符号链接按原目标重建（不再用软链冒充硬链，避免源被删除后悬空）；
//! - `--kill-on-exit`：初始进程正常退出时 SIGKILL 其余 tracee（PTRACE_O_EXITKILL 恒开，
//!   tracer 异常死亡时内核也会带走 tracee）。

#![allow(clippy::missing_safety_doc)]

use crate::elf;
use crate::loader::ZD_LOADER_MAGIC;
use crate::scratch::{self, SCRATCH_SLOTS};
use crate::path::{Rootfs, EINVAL, ENAMETOOLONG, ENOENT};
use std::collections::{HashMap, HashSet};
use std::ffi::{CString, OsStr};
use std::os::raw::{c_int, c_long, c_ulong, c_void};
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

#[path = "seccomp.rs"]
pub(crate) mod seccomp;

const E2BIG: i32 = 7;
const EIO: i32 = 5;
const EAGAIN: i32 = 11;
const ENOMEM: i32 = 12;
const EFAULT: i32 = 14;
const EXDEV: i32 = 18;

// ── ptrace / wait 常量 ──
const PTRACE_TRACEME: c_int = 0;
const PTRACE_PEEKDATA: c_int = 2;
const PTRACE_POKEDATA: c_int = 5;
const PTRACE_CONT: c_int = 7;
const PTRACE_SYSCALL: c_int = 24;
const PTRACE_SETOPTIONS: c_int = 0x4200;
const PTRACE_GETEVENTMSG: c_int = 0x4201;
const PTRACE_GETSIGINFO: c_int = 0x4202;
const PTRACE_GETREGSET: c_int = 0x4204;
const PTRACE_SETREGSET: c_int = 0x4205;
const NT_PRSTATUS: usize = 1;
const NT_ARM_SYSTEM_CALL: usize = 0x404;

const PTRACE_O_TRACESYSGOOD: usize = 0x0000_0001;
const PTRACE_O_TRACEFORK: usize = 0x0000_0002;
const PTRACE_O_TRACEVFORK: usize = 0x0000_0004;
const PTRACE_O_TRACECLONE: usize = 0x0000_0008;
const PTRACE_O_TRACEEXEC: usize = 0x0000_0010;
const PTRACE_O_TRACESECCOMP: usize = 0x0000_0080;
const PTRACE_O_EXITKILL: usize = 0x0010_0000;

const PTRACE_EVENT_FORK: usize = 1;
const PTRACE_EVENT_VFORK: usize = 2;
const PTRACE_EVENT_CLONE: usize = 3;
const PTRACE_EVENT_EXEC: usize = 4;
const PTRACE_EVENT_SECCOMP: usize = 7;

const __WALL: c_int = 0x4000_0000;

// ── arm64 syscall numbers（asm-generic/unistd.h） ──
const NR_SETXATTR: i64 = 5;
const NR_LSETXATTR: i64 = 6;
const NR_GETXATTR: i64 = 8;
const NR_LGETXATTR: i64 = 9;
const NR_LISTXATTR: i64 = 11;
const NR_LLISTXATTR: i64 = 12;
const NR_REMOVEXATTR: i64 = 14;
const NR_LREMOVEXATTR: i64 = 15;
const NR_GETCWD: i64 = 17;
const NR_INOTIFY_ADD_WATCH: i64 = 27;
const NR_MKNODAT: i64 = 33;
const NR_MKDIRAT: i64 = 34;
const NR_UNLINKAT: i64 = 35;
const NR_SYMLINKAT: i64 = 36;
const NR_LINKAT: i64 = 37;
const NR_RENAMEAT: i64 = 38;
const NR_STATFS: i64 = 43;
const NR_TRUNCATE: i64 = 45;
const NR_FACCESSAT: i64 = 48;
const NR_CHDIR: i64 = 49;
const NR_FCHDIR: i64 = 50;
const NR_CHROOT: i64 = 51;
const NR_FCHMODAT: i64 = 53;
const NR_FCHOWNAT: i64 = 54;
const NR_FCHOWN: i64 = 55;
const NR_OPENAT: i64 = 56;
const NR_READLINKAT: i64 = 78;
const NR_NEWFSTATAT: i64 = 79;
const NR_FSTAT: i64 = 80;
const NR_UTIMENSAT: i64 = 88;
const NR_CAPSET: i64 = 91;
const NR_SET_ROBUST_LIST: i64 = 99;
const NR_SETREGID: i64 = 143;
const NR_SETGID: i64 = 144;
const NR_SETREUID: i64 = 145;
const NR_SETUID: i64 = 146;
const NR_SETRESUID: i64 = 147;
const NR_GETRESUID: i64 = 148;
const NR_SETRESGID: i64 = 149;
const NR_GETRESGID: i64 = 150;
const NR_SETGROUPS: i64 = 159;
const NR_GETGROUPS: i64 = 158;
const NR_UNAME: i64 = 160;
const NR_SETHOSTNAME: i64 = 161;
const NR_SETDOMAINNAME: i64 = 162;
const NR_PRCTL: i64 = 167;
const NR_BIND: i64 = 200;
const NR_CONNECT: i64 = 203;
const NR_GETSOCKOPT: i64 = 209;
const SOL_SOCKET_LEVEL: u64 = 1;
const SO_PEERCRED_OPT: u64 = 17;
const NR_GETPID: i64 = 172;
const NR_GETUID: i64 = 174;
const NR_GETEUID: i64 = 175;
const NR_GETGID: i64 = 176;
const NR_GETEGID: i64 = 177;
const NR_EXECVE: i64 = 221;
const NR_CLONE: i64 = 220;
/// clone(2) 的 CLONE_THREAD 标志：带它才是同进程新线程（共享地址空间/线程组）。
const CLONE_THREAD_FLAG: u64 = 0x0001_0000;
const NR_RENAMEAT2: i64 = 276;
const NR_EXECVEAT: i64 = 281;
const NR_STATX: i64 = 291;
const NR_OPENAT2: i64 = 437;
const NR_FACCESSAT2: i64 = 439;
const NR_FCHMODAT2: i64 = 452;
// 未覆盖的新 syscall 策略（实现与跨宿主单测见 crate::policy）。
use crate::policy::{
    debug_enabled_from, link_fallback_errno_supported, sigsys_emulated_ret,
    unsupported_syscall_errno,
};

const SYS_PROCESS_VM_READV: c_long = 270;
const SYS_PROCESS_VM_WRITEV: c_long = 271;

const AT_FDCWD: i64 = -100;
const AT_SYMLINK_NOFOLLOW: u64 = 0x100;
const AT_SYMLINK_FOLLOW: u64 = 0x400;

const OFF_PATH1: usize = 0;
const OFF_PATH2: usize = 4096;
const OFF_STR: usize = scratch::SCRATCH_HEADER_SIZE;

// stat 结构体 uid/gid 偏移（asm-generic/stat.h）
const STAT_UID_OFF: usize = 24;
const STATX_UID_OFF: usize = 20;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub fake_root: bool,
    /// 初始进程正常退出后是否 SIGKILL 其余 tracee。
    /// 注意：PTRACE_O_EXITKILL 恒开（tracer 异常死亡时内核自动清场），本开关只管正常退出路径。
    pub kill_on_exit: bool,
    pub link2symlink: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct UserPtRegs {
    regs: [u64; 31],
    sp: u64,
    pc: u64,
    pstate: u64,
}

#[derive(Clone, Debug)]
enum Action {
    None,
    Override(i64),
    Stat(u64, bool /* statx */),
    Chdir(Vec<u8>),
    Fchdir,
    ReadlinkFix { buf: u64, bufsiz: u64 },
    LinkFallback { dest_host: Vec<u8>, source_host: Vec<u8>, source_guest: Vec<u8> },
    /// 伪 root 下 getsockopt(SO_PEERCRED)：退出时把 struct ucred 的 uid/gid 改写为 0。
    PeerCred { optval: u64, optlen_ptr: u64 },
    /// 伪 root 下 uname(2)：退出成功时改写 new_utsname.nodename（偏移 65，长 65）。
    Uname(u64),
}

/// 线程组共享的 guest cwd：gen 让热路径无锁判断“没变”，只有 chdir 后才拿锁克隆。
#[derive(Debug)]
struct SharedCwd {
    gen: AtomicU64,
    cwd: Mutex<Vec<u8>>,
}

impl SharedCwd {
    fn new(cwd: &[u8]) -> Self {
        SharedCwd {
            gen: AtomicU64::new(0),
            cwd: Mutex::new(cwd.to_vec()),
        }
    }

    fn set(&self, guest: Vec<u8>) -> u64 {
        if let Ok(mut g) = self.cwd.lock() {
            *g = guest;
        }
        self.gen.fetch_add(1, Ordering::Release) + 1
    }
}

#[derive(Clone, Debug)]
struct TaskState {
    in_syscall: bool,
    /// 本线程已继承/安装 seccomp 过滤器：syscall 只在 TRACE/USER_NOTIF 命中时停，不再逐个停。
    seccomp_active: bool,
    /// seccomp 模式下为该 syscall 发过 PTRACE_SYSCALL，正在等退出停点。
    expect_exit: bool,
    loader_mode: bool,
    /// 当前线程缓存的 guest cwd（原始字节，保留非 UTF-8）；进入 syscall 时按 gen 同步。
    cwd: Vec<u8>,
    cwd_gen: u64,
    /// 线程组（tgid）共享的 guest cwd。Linux 的 files_struct（cwd）由 CLONE_FS 线程共享，
    /// fork 出的子进程持有独立副本；这里以 tgid 区分：同 tgid 共享，新 tgid 复制一份。
    cwd_shared: Arc<SharedCwd>,
    tgid: i32,
    exe: Vec<u8>,
    scratch: Option<u64>,
    /// 本线程在本进程（tgid）scratch 里独占的槽号（见 `Tracer::ensure_slot`）。
    scratch_slot: Option<usize>,
    /// 最近一次 clone(2) 入口处记录的 flags（x0），供 PTRACE_EVENT_CLONE 判线程/进程用。
    last_clone_flags: u64,
    action: Action,
    suppress_stop: bool,
    pending_loader: bool,
    pending_exe: Option<Vec<u8>>,
    /// fail-closed：系统调用替换（PTRACE_SETREGSET 改 syscallno）失败时置位。
    /// 事件循环看到后不会 resume 该 tracee，而是直接 SIGKILL 整个线程组并收尸，
    /// 绝不让未翻译的原始系统调用继续执行。
    fatal: bool,
}

impl TaskState {
    fn new(cwd: &[u8], exe: &[u8], loader_mode: bool) -> Self {
        TaskState {
            in_syscall: false,
            seccomp_active: false,
            expect_exit: false,
            loader_mode,
            cwd: cwd.to_vec(),
            cwd_gen: 0,
            cwd_shared: Arc::new(SharedCwd::new(cwd)),
            tgid: 0,
            exe: exe.to_vec(),
            scratch: None,
            scratch_slot: None,
            last_clone_flags: 0,
            action: Action::None,
            suppress_stop: false,
            pending_loader: false,
            pending_exe: None,
            fatal: false,
        }
    }

    /// 进入系统调用前，把线程组最新 cwd 同步到本线程缓存；gen 未变时只做一次原子读。
    fn sync_cwd(&mut self) {
        let g = self.cwd_shared.gen.load(Ordering::Acquire);
        if g == self.cwd_gen {
            return;
        }
        if let Ok(shared) = self.cwd_shared.cwd.lock() {
            self.cwd = shared.clone();
            self.cwd_gen = self.cwd_shared.gen.load(Ordering::Acquire);
        }
    }

    /// 成功 chdir/fchdir 后更新共享 cwd（同线程组其他线程下一次进入 syscall 时可见）。
    fn update_cwd(&mut self, guest: Vec<u8>) {
        self.cwd = guest.clone();
        self.cwd_gen = self.cwd_shared.set(guest);
    }

    fn shared_cwd(&self) -> Vec<u8> {
        self.cwd_shared
            .cwd
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| self.cwd.clone())
    }

    fn shared_cwd_gen(&self) -> u64 {
        self.cwd_shared.gen.load(Ordering::Acquire)
    }
}

/// 读取 /proc/<tid>/status 的 Tgid（线程组 id）；失败返回 None。
fn proc_tgid(tid: i32) -> Option<i32> {
    let status = std::fs::read_to_string(format!("/proc/{tid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Tgid:") {
            return rest.trim().parse::<i32>().ok();
        }
    }
    None
}

/// 新建 tracee 刚被 PTRACE_EVENT_* 停下时 /proc 条目理论上已在，但读 status 偶有竞争：短暂重试。
/// 读取 /proc/<tid>/status 的 PPid；新 fork 子进程在父 PTRACE_EVENT_FORK 到达前即可反查。
fn proc_ppid(tid: i32) -> Option<i32> {
    let status = std::fs::read_to_string(format!("/proc/{tid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("PPid:") {
            return rest.trim().parse::<i32>().ok();
        }
    }
    None
}

fn proc_tgid_retry(tid: i32) -> Option<i32> {
    for attempt in 0..8 {
        if let Some(t) = proc_tgid(tid) {
            return Some(t);
        }
        if attempt < 7 {
            std::thread::yield_now();
        }
    }
    None
}

fn debug_enabled() -> bool {
    use std::sync::OnceLock;
    // 发布构建零开销：trace 仅调试构建 + 显式 ZD_PROOT_DEBUG 开关开启（P5 第 29 项）。
    if !debug_enabled_from(cfg!(debug_assertions), false) {
        return false;
    }
    static DBG: OnceLock<bool> = OnceLock::new();
    *DBG.get_or_init(|| debug_enabled_from(cfg!(debug_assertions), std::env::var_os("ZD_PROOT_DEBUG").is_some()))
}

macro_rules! trace {
    ($($arg:tt)*) => {
        if cfg!(debug_assertions) && debug_enabled() {
            let msg = format!($($arg)*);
            trace_raw(&msg);
        }
    };
}

fn trace_raw(msg: &str) {
    let mut v = msg.as_bytes().to_vec();
    v.push(b'\n');
    unsafe {
        libc::write(2, v.as_ptr() as *const c_void, v.len());
    }
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// `--link2symlink` 的硬链降级实现。
///
/// Android SELinux 会拒绝非 root 应用的 `linkat`（EPERM）。老实现直接建一条指向源路径的
/// 软链并假装成功，但 `link(tmp, target)` 后立刻 `unlink(tmp)` 的原子锁/发布模式会把软链
/// 对象删掉，留下悬空软链（Hermes update marker、git pack 都踩过）。这里改为：
/// - 普通文件：先在同目录写临时文件（复制内容、fchmod 权限、fsync），再用
///   `renameat2(RENAME_NOREPLACE)` 原子发布到目标；目标已存在时返回 `EEXIST`，
///   不会覆盖已有内容；任何失败路径都清理临时文件；
/// - 符号链接（linkat 未要求跟随源）：先 `symlink` 到同目录临时名，再 `renameat2(NOREPLACE)`
///   发布（目标已存在返回 `EEXIST`），失败清理临时软链；
/// - 内核/文件系统不支持 `renameat2` 时退回“先 link 临时文件再删临时名”（文件）或直接
///   `symlink` 目标（软链），保持不覆盖语义；文件 link 也失败（如 SELinux）才退回独占复制。
/// - 其它类型：保持原行为，退化为指向 guest 路径的符号链接。
fn link_fallback(dest_host: &[u8], source_host: &[u8], source_guest: &[u8]) -> Result<(), i32> {
    use std::fs::{self, File, OpenOptions};
    use std::io;
    use std::os::unix::fs::{symlink, OpenOptionsExt, PermissionsExt};
    use std::path::{Path, PathBuf};

    const RENAME_NOREPLACE: c_ulong = 1;

    fn io_err(e: io::Error) -> i32 {
        e.raw_os_error().unwrap_or(EIO).abs()
    }

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_candidate(parent: &Path) -> PathBuf {
        let n = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        parent.join(format!(".zzlink.{}.{}", std::process::id(), n))
    }

    fn parent_of(dst: &Path) -> PathBuf {
        match dst.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        }
    }

    fn path_to_c(p: &Path) -> Result<CString, i32> {
        CString::new(p.as_os_str().as_bytes()).map_err(|_| EINVAL)
    }

    /// `renameat2(tmp, dst, RENAME_NOREPLACE)`；成功 Ok(true)，不支持返回 Ok(false)，其它错误原样返回。
    fn rename_noreplace(tmp: &Path, dst: &Path) -> Result<bool, i32> {
        let c_tmp = path_to_c(tmp)?;
        let c_dst = path_to_c(dst)?;
        let r = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD as c_long,
                c_tmp.as_ptr(),
                libc::AT_FDCWD as c_long,
                c_dst.as_ptr(),
                RENAME_NOREPLACE as c_long,
            )
        };
        if r == 0 {
            return Ok(true);
        }
        let e = errno().abs();
        if e == libc::ENOSYS || e == libc::EINVAL {
            return Ok(false);
        }
        Err(e)
    }

    /// 从临时文件独占复制到 dst（仅 renameat2 与 link 都不可用时的最后兜底）。
    fn copy_exclusive_from_temp(tmp: &Path, dst: &Path, mode: u32) -> Result<(), i32> {
        let mut input = File::open(tmp).map_err(io_err)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(dst)
            .map_err(io_err)?;
        if let Err(e) = io::copy(&mut input, &mut output) {
            let code = io_err(e);
            drop(output);
            let _ = fs::remove_file(dst);
            return Err(code);
        }
        if let Err(e) = output.set_permissions(fs::Permissions::from_mode(mode)) {
            let code = io_err(e);
            drop(output);
            let _ = fs::remove_file(dst);
            return Err(code);
        }
        if let Err(e) = output.sync_all() {
            let code = io_err(e);
            drop(output);
            let _ = fs::remove_file(dst);
            return Err(code);
        }
        Ok(())
    }

    let src = Path::new(OsStr::from_bytes(source_host));
    let dst = Path::new(OsStr::from_bytes(dest_host));
    let meta = fs::symlink_metadata(src).map_err(io_err)?;
    let parent = parent_of(dst);

    if meta.file_type().is_symlink() {
        let target = fs::read_link(src).map_err(io_err)?;
        // 先生成临时软链，再原子发布，避免目标名短暂出现/覆盖已存在目标。
        let mut tmp_path: Option<PathBuf> = None;
        for _ in 0..64 {
            let cand = temp_candidate(&parent);
            match symlink(&target, &cand) {
                Ok(()) => {
                    tmp_path = Some(cand);
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_err(e)),
            }
        }
        let tmp_path = tmp_path.ok_or(EIO)?;
        match rename_noreplace(&tmp_path, dst) {
            Ok(true) => return Ok(()),
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(e);
            }
            Ok(false) => {
                // 不支持 renameat2：直接 symlink 目标（本身就是原子且不覆盖）。
                let _ = fs::remove_file(&tmp_path);
                return symlink(&target, dst).map_err(io_err);
            }
        }
    }
    if meta.file_type().is_file() {
        let mut input = File::open(src).map_err(io_err)?;
        let mode = meta.permissions().mode() & 0o7777;
        // 1) 同目录创建唯一临时文件并完整写入。
        let mut tmp_path: Option<PathBuf> = None;
        let mut output: Option<File> = None;
        for _ in 0..64 {
            let cand = temp_candidate(&parent);
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(&cand)
            {
                Ok(f) => {
                    tmp_path = Some(cand);
                    output = Some(f);
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_err(e)),
            }
        }
        let tmp_path = match tmp_path {
            Some(p) => p,
            None => return Err(EIO),
        };
        let mut output = output.ok_or(EIO)?;
        let write_result = (|| -> Result<(), i32> {
            io::copy(&mut input, &mut output).map_err(io_err)?;
            // O_CREAT 的 mode 受 umask 影响；用 fchmod 补回源文件权限位（相对已打开 fd，避免路径竞态）。
            output
                .set_permissions(fs::Permissions::from_mode(mode))
                .map_err(io_err)?;
            output.sync_all().map_err(io_err)?;
            Ok(())
        })();
        drop(output);
        if let Err(code) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(code);
        }
        // 2) 不覆盖发布：优先 renameat2(RENAME_NOREPLACE)。
        match rename_noreplace(&tmp_path, dst) {
            Ok(true) => return Ok(()),
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(e);
            }
            Ok(false) => {}
        }
        // 3) 老内核/文件系统不支持 renameat2：先 link 临时名到目标（同为不覆盖），再删临时名。
        match fs::hard_link(&tmp_path, dst) {
            Ok(()) => {
                let _ = fs::remove_file(&tmp_path);
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&tmp_path);
                return Err(libc::EEXIST);
            }
            Err(_) => {}
        }
        // 4) SELinux 连 link 也拒绝时的最后兜底：从完整临时文件独占复制，再删临时文件。
        let res = copy_exclusive_from_temp(&tmp_path, dst, mode);
        let _ = fs::remove_file(&tmp_path);
        return res;
    }
    let target = CString::new(source_guest).map_err(|_| EINVAL)?;
    let link = CString::new(dest_host).map_err(|_| EINVAL)?;
    if unsafe { libc::symlink(target.as_ptr(), link.as_ptr()) } == 0 {
        Ok(())
    } else {
        Err(errno().abs())
    }
}

unsafe fn ptraced(req: c_int, pid: i32, addr: usize, data: usize) -> c_long {
    libc::ptrace(
        req as _,
        pid,
        addr as *mut c_void,
        data as *mut c_void,
    )
}

/// Android bionic 导出 `__errno()`，Linux glibc/musl 使用 `__errno_location()`。
unsafe fn clear_errno() {
    #[cfg(target_os = "android")]
    {
        *libc::__errno() = 0;
    }
    #[cfg(not(target_os = "android"))]
    {
        *libc::__errno_location() = 0;
    }
}

fn get_regs(pid: i32) -> Result<UserPtRegs, i32> {
    let mut regs = UserPtRegs::default();
    let mut iov = libc::iovec {
        iov_base: &mut regs as *mut _ as *mut c_void,
        iov_len: std::mem::size_of::<UserPtRegs>(),
    };
    let r = unsafe {
        ptraced(
            PTRACE_GETREGSET,
            pid,
            NT_PRSTATUS,
            &mut iov as *mut _ as usize,
        )
    };
    if r == 0 {
        Ok(regs)
    } else {
        Err(errno())
    }
}

fn set_regs(pid: i32, regs: &UserPtRegs) -> Result<(), i32> {
    let mut copy = *regs;
    let mut iov = libc::iovec {
        iov_base: &mut copy as *mut _ as *mut c_void,
        iov_len: std::mem::size_of::<UserPtRegs>(),
    };
    let r = unsafe {
        ptraced(
            PTRACE_SETREGSET,
            pid,
            NT_PRSTATUS,
            &mut iov as *mut _ as usize,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(errno())
    }
}

fn resume(pid: i32, sig: i32) {
    unsafe {
        ptraced(PTRACE_SYSCALL, pid, 0, sig as usize);
    }
}

fn resume_cont(pid: i32, sig: i32) {
    unsafe {
        ptraced(PTRACE_CONT, pid, 0, sig as usize);
    }
}

// ── 进程内存访问（process_vm_* 优先，失败回退 ptrace PEEK/POKE） ──

fn vm_read(pid: i32, addr: u64, len: usize) -> Option<Vec<u8>> {
    if len == 0 {
        return Some(Vec::new());
    }
    let end = addr.checked_add(len as u64)?;
    let mut buf = vec![0u8; len];
    let local = libc::iovec {
        iov_base: buf.as_mut_ptr() as *mut c_void,
        iov_len: len,
    };
    let remote = libc::iovec {
        iov_base: addr as *mut c_void,
        iov_len: len,
    };
    let n = loop {
        let n = unsafe {
            libc::syscall(
                SYS_PROCESS_VM_READV,
                pid,
                &local as *const libc::iovec,
                1usize,
                &remote as *const libc::iovec,
                1usize,
                0usize,
            )
        };
        if n < 0 && errno() == libc::EINTR {
            continue;
        }
        break n;
    };
    if n > 0 && (n as usize) <= len {
        // process_vm_readv 允许部分成功：字符串靠近映射末尾时只读回有效页内字节，
        // 不能要求必须一次读满 128 字节，否则会把正常路径误判成 EFAULT。
        buf.truncate(n as usize);
        return Some(buf);
    }
    // fallback: ptrace PEEKDATA
    let mut out = Vec::with_capacity(len);
    let start = addr & !7u64;
    let mut word_addr = start;
    while word_addr < end {
        unsafe {
            clear_errno();
        }
        let w = unsafe { ptraced(PTRACE_PEEKDATA, pid, word_addr as usize, 0) };
        if w == -1 && errno() != 0 {
            if out.is_empty() {
                return None;
            }
            return Some(out);
        }
        let bytes = w.to_ne_bytes();
        for i in 0..8 {
            let a = word_addr + i as u64;
            if a >= addr && a < end {
                out.push(bytes[i]);
            }
        }
        match word_addr.checked_add(8) {
            Some(next) => word_addr = next,
            None => break,
        }
    }
    Some(out)
}

fn vm_write(pid: i32, addr: u64, data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    let Some(end) = addr.checked_add(data.len() as u64) else {
        return false;
    };
    let local = libc::iovec {
        iov_base: data.as_ptr() as *mut c_void,
        iov_len: data.len(),
    };
    let remote = libc::iovec {
        iov_base: addr as *mut c_void,
        iov_len: data.len(),
    };
    let n = loop {
        let n = unsafe {
            libc::syscall(
                SYS_PROCESS_VM_WRITEV,
                pid,
                &local as *const libc::iovec,
                1usize,
                &remote as *const libc::iovec,
                1usize,
                0usize,
            )
        };
        if n < 0 && errno() == libc::EINTR {
            continue;
        }
        break n;
    };
    if n == data.len() as c_long {
        return true;
    }
    // fallback: ptrace POKEDATA（read-modify-write）
    let start = addr & !7u64;
    let mut word_addr = start;
    let mut idx = 0usize;
    while word_addr < end {
        // 与 vm_read 对齐：PEEK 返回 -1 既可能是合法数据也可能是错误，必须先清 errno。
        unsafe {
            clear_errno();
        }
        let mut word = unsafe { ptraced(PTRACE_PEEKDATA, pid, word_addr as usize, 0) };
        if word == -1 && errno() != 0 {
            return false;
        }
        let mut bytes = word.to_ne_bytes();
        for i in 0..8 {
            let a = word_addr + i as u64;
            if a >= addr && a < end {
                bytes[i] = data[idx];
                idx += 1;
            }
        }
        word = i64::from_ne_bytes(bytes);
        let r = unsafe { ptraced(PTRACE_POKEDATA, pid, word_addr as usize, word as usize) };
        if r != 0 {
            return false;
        }
        match word_addr.checked_add(8) {
            Some(next) => word_addr = next,
            None => break,
        }
    }
    true
}

/// 路径用 cstring：Linux 路径上限 PATH_MAX = 4096。
fn read_cstring(pid: i32, addr: u64) -> Result<Vec<u8>, i32> {
    read_cstring_limit(pid, addr, 4096, 36)
}

/// argv 用 cstring：允许长参数（内核语义 `MAX_ARG_STRLEN = 32 × 实际页大小`），
/// 超限按内核语义返回 E2BIG（不改写成 PATH_MAX）。
fn read_arg_cstring(pid: i32, addr: u64) -> Result<Vec<u8>, i32> {
    read_cstring_limit(pid, addr, scratch::max_arg_strlen(), 7)
}

fn read_cstring_limit(pid: i32, addr: u64, limit: usize, overflow_errno: i32) -> Result<Vec<u8>, i32> {
    if addr == 0 {
        return Err(14); // EFAULT
    }
    let mut out = Vec::new();
    let mut off = 0u64;
    // 首块 128 字节保住常见短路径的单次小拷贝；未命中 NUL 后改用 2 KiB 大块，
    // 长路径/长 argv 减少 process_vm_readv 次数。
    const FIRST_CHUNK: usize = 128;
    const NEXT_CHUNK: usize = 2048;
    while out.len() < limit {
        let cur = addr.checked_add(off).ok_or(14i32)?;
        let remaining = limit - out.len();
        let want = if out.is_empty() {
            FIRST_CHUNK.min(remaining)
        } else {
            NEXT_CHUNK.min(remaining)
        };
        let chunk = vm_read(pid, cur, want).ok_or(14i32)?;
        if chunk.is_empty() {
            break;
        }
        if let Some(pos) = chunk.iter().position(|&b| b == 0) {
            out.extend_from_slice(&chunk[..pos]);
            return Ok(out);
        }
        out.extend_from_slice(&chunk);
        off += chunk.len() as u64;
    }
    if out.len() >= limit {
        Err(overflow_errno)
    } else {
        Ok(out)
    }
}

fn read_u64(pid: i32, addr: u64) -> Result<u64, i32> {
    let b = vm_read(pid, addr, 8).ok_or(14i32)?;
    if b.len() < 8 {
        return Err(14);
    }
    Ok(u64::from_le_bytes(b[..8].try_into().unwrap()))
}

// scratch 地址由 loader 通过 prctl(ZD_LOADER_MAGIC, scratch_addr) 内部握手交付，
// 所有权记录在 TaskState::scratch 中；不再从 /proc/<pid>/maps 文本反查。

// 槽位分配（ensure_slot / release_slot）属于 Tracer：按 tgid 维护独占归属表，见 impl Tracer。

// ── 路径翻译 ──

struct Translated {
    scratch_addr: u64,
    guest: Vec<u8>,
}

fn fd_to_guest(tid: i32, fd: i64, rootfs: &Rootfs, cwd: &[u8]) -> Option<Vec<u8>> {
    let link = format!("/proc/{tid}/fd/{fd}");
    let host = match std::fs::read_link(&link) {
        Ok(p) => p,
        Err(e) => {
            trace!("tid={tid} dirfd={fd} readlink {link} failed: {e}");
            return None;
        }
    };
    let host_bytes = host.as_os_str().as_bytes();
    if let Some(g) = rootfs.reverse_host_bytes(host_bytes) {
        Some(g)
    } else {
        trace!(
            "tid={tid} dirfd={fd} host={} outside rootfs/binds",
            String::from_utf8_lossy(host_bytes)
        );
        let _ = cwd;
        None
    }
}

fn base_guest_for(tid: i32, dirfd: i64, raw: &[u8], st: &TaskState, rootfs: &Rootfs) -> Option<Vec<u8>> {
    if raw.starts_with(b"/") {
        return Some(b"/".to_vec());
    }
    if dirfd == AT_FDCWD {
        return Some(st.cwd.clone());
    }
    if dirfd < 0 {
        return Some(st.cwd.clone());
    }
    fd_to_guest(tid, dirfd, rootfs, &st.cwd)
}

// translate_path / translate_unix_sockaddr / translate_and_apply 需要槽位分配器，作为 Tracer 方法实现。

fn apply_path(regs: &mut UserPtRegs, arg_idx: usize, tr: &Option<Translated>) {
    if let Some(t) = tr {
        regs.regs[arg_idx] = t.scratch_addr;
    }
}

/// 把一次“替换当前 syscall + 退出覆写返回值”的结果写进任务状态。
///
/// 成功：记下 Override(ret)，等 syscall-exit 停时覆写 x0；
/// 失败：**fail-closed**——清掉 Override、置 fatal，由事件循环在 resume 前杀掉 tracee，
/// 原始未替换的 syscall 绝不会被恢复执行。
fn apply_skip_result(st: &mut TaskState, result: Result<(), i32>, ret: i64) -> Result<(), i32> {
    match result {
        Ok(()) => {
            st.action = Action::Override(ret);
            Ok(())
        }
        Err(e) => {
            st.action = Action::None;
            st.fatal = true;
            Err(e)
        }
    }
}

/// 让当前 syscall 以指定 errno 失败（翻译失效时的 fail-closed 出口：宁可终止 tracee，
/// 也不把未翻译的 guest 路径交给宿主内核执行）。
fn skip_with_errno(tid: i32, st: &mut TaskState, regs: &mut UserPtRegs, err: i32) {
    let ret = -(err as i64);
    let _ = apply_skip_result(st, skip_syscall(tid, regs, ret), ret);
}

/// 将当前 syscall 替换成无害的 getpid 并在退出时返回 `ret`；替换失败同样 fail-closed。
fn override_ret(tid: i32, st: &mut TaskState, regs: &mut UserPtRegs, ret: i64) {
    let _ = apply_skip_result(st, skip_syscall(tid, regs, ret), ret);
}

fn set_syscallno(tid: i32, nr: i64) -> Result<(), i32> {
    let mut val = nr as i32;
    let mut iov = libc::iovec {
        iov_base: &mut val as *mut _ as *mut c_void,
        iov_len: 4,
    };
    let r = unsafe {
        ptraced(
            PTRACE_SETREGSET,
            tid,
            NT_ARM_SYSTEM_CALL,
            &mut iov as *mut _ as usize,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(errno())
    }
}

fn skip_syscall(tid: i32, _regs: &mut UserPtRegs, _ret: i64) -> Result<(), i32> {
    // arm64 的当前系统调用号在内核 pt_regs.syscallno 里，改 user_pt_regs 的 x8 不生效；
    // 必须走 NT_ARM_SYSTEM_CALL 才能把当前 syscall 换成无害的 getpid，随后在 exit 覆写 x0。
    set_syscallno(tid, NR_GETPID)?;
    Ok(())
}

// ── Tracer 主体 ──

pub struct Tracer {
    rootfs: Arc<Rootfs>,
    opts: Options,
    loader_path: String,
    /// 当前处于 loader 阶段、需要 supervisor 对 openat 回复 CONTINUE 的 tid。
    loader_tids: Arc<RwLock<HashSet<i32>>>,
    tasks: HashMap<i32, TaskState>,
    /// scratch 槽位归属表：键 = (tgid, scratch 基址)，值 = 每槽当前占用的 tid。
    /// fork 出的新进程各有独立地址空间，按 tgid 分开记；同 tgid 线程共享一张表、独占槽位。
    slot_owners: HashMap<(i32, u64), Vec<Option<i32>>>,
    initial_pid: i32,
    /// guest 的 nodename；由 main 从 ZD_GUEST_HOSTNAME 读取并规范化。
    hostname: [u8; 65],
}

fn guest_hostname_bytes() -> [u8; 65] {
    let mut out = [0u8; 65];
    let fallback = b"zhengdao";
    let raw = std::env::var_os("ZD_GUEST_HOSTNAME").map(|v| v.as_bytes().to_vec());
    let candidate = raw
        .as_deref()
        .filter(|b| {
            !b.is_empty()
                && b.len() < out.len()
                && b.iter()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        })
        .unwrap_or(fallback);
    out[..candidate.len()].copy_from_slice(candidate);
    out
}

/// `guest_cwd` 按原始字节给出（非 UTF-8 的 `-w` 路径不在入口被有损转写）。
pub fn run(options: Options, rootfs: Rootfs, guest_cwd: &[u8], command: Vec<Vec<u8>>) -> i32 {
    if command.is_empty() {
        eprintln!("zd_proot: missing command");
        return 127;
    }
    let loader_path = match std::fs::read_link("/proc/self/exe") {
        Ok(p) => p.to_string_lossy().into_owned(),
        Err(e) => {
            eprintln!("zd_proot: read /proc/self/exe: {e}");
            return 127;
        }
    };

    // 解析初始 guest 命令（含 shebang / PT_INTERP）并构造 loader argv
    let initial = match prepare_initial_exec(&rootfs, &options, &loader_path, guest_cwd, &command) {
        Ok(v) => v,
        Err(err) => {
            eprintln!("zd_proot: cannot execute {}: errno {err}", String::from_utf8_lossy(&command[0]));
            return 127;
        }
    };

    // 构造 C 字符串（fork 前完成）
    let mut c_argv: Vec<CString> = Vec::with_capacity(initial.loader_argv.len());
    for a in &initial.loader_argv {
        // 参数中不可能有 NUL；有则截断
        let clean: Vec<u8> = a.iter().copied().filter(|&b| b != 0).collect();
        c_argv.push(CString::new(clean).unwrap_or_else(|_| CString::new("").unwrap()));
    }
    let mut argv_ptrs: Vec<*const libc::c_char> = c_argv.iter().map(|c| c.as_ptr()).collect();
    argv_ptrs.push(std::ptr::null());
    let exe_c = CString::new(loader_path.clone()).unwrap();
    // 把初始 guest cwd 落到 tracee 的真实宿主 cwd：openat/USER_NOTIF 的 worker 依赖
    // /proc/<tid>/cwd 反查 guest 相对路径，后续 guest chdir/fchdir 也会真实改宿主 cwd，
    // 这样初始态与运行态始终一致（旧实现只在 TaskState 里记虚拟 cwd，worker 会误判 EXDEV）。
    let guest_cwd_abs = Rootfs::join_guest_path_bytes(b"/", guest_cwd);
    let host_cwd = rootfs.host_path_bytes(&guest_cwd_abs);
    let host_cwd_c = match CString::new(host_cwd) {
        Ok(c) => c,
        Err(_) => {
            eprintln!("zd_proot: invalid cwd");
            return 127;
        }
    };

    // 初始 loader argv：[loader_path, --zd-loader, ...]；argv[0] 直接用 loader_path 亦可
    // 首次 loader 安装 seccomp 后通过这个 socketpair 把 listener fd 交给 tracer。
    let mut notify_sv = [-1i32; 2];
    // SAFETY: notify_sv 是本栈上 [i32; 2] 数组，长度与对齐符合 socketpair 输出要求，成功后填充两个 fd。
    let notify_ok = unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET,
            0,
            notify_sv.as_mut_ptr(),
        ) == 0
    };
    let notify_env_c = if notify_ok {
        Some(CString::new(format!("ZD_PROOT_NOTIFY_FD={}", notify_sv[1])).unwrap())
    } else {
        None
    };
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        if notify_ok {
            unsafe {
                libc::close(notify_sv[0]);
                libc::close(notify_sv[1]);
            }
        }
        eprintln!("zd_proot: fork failed: {}", std::io::Error::last_os_error());
        return 127;
    }
    if pid == 0 {
        unsafe {
            if notify_ok {
                libc::close(notify_sv[0]);
            }
            if libc::chdir(host_cwd_c.as_ptr()) != 0 {
                eprintln!("zd_proot: chdir failed: {}", std::io::Error::last_os_error());
                libc::_exit(127);
            }
            ptraced(PTRACE_TRACEME, 0, 0, 0);
            libc::raise(libc::SIGSTOP);
            // envp 用当前 environ
            let mut env_ptrs: Vec<*const libc::c_char> = Vec::new();
            extern "C" {
                static environ: *const *const libc::c_char;
            }
            if !environ.is_null() {
                let mut p = environ;
                while !(*p).is_null() {
                    env_ptrs.push(*p);
                    p = p.add(1);
                }
            }
            if let Some(env) = &notify_env_c {
                env_ptrs.push(env.as_ptr());
            }
            env_ptrs.push(std::ptr::null());
            libc::execve(exe_c.as_ptr(), argv_ptrs.as_ptr(), env_ptrs.as_ptr());
            libc::_exit(127);
        }
    }
    if notify_ok {
        unsafe {
            libc::close(notify_sv[1]);
        }
    }
    // tracer 的 umask 置 0：USER_NOTIF openat 在 tracer 里执行，由 worker 按 tracee 的
    // /proc/<tid>/status Umask 预掩码；若保留 tracer 自身 umask 会二次剥权限。
    // SAFETY: umask 无指针参数，调用前无并发线程访问本进程 umask；返回旧值供 worker 兜底使用。
    let default_umask = unsafe { libc::umask(0) } as u32;

    // 等初始 SIGSTOP
    let mut status: c_int = 0;
    loop {
        let w = unsafe { libc::waitpid(pid, &mut status, __WALL) };
        if w < 0 && errno() == libc::EINTR {
            continue;
        }
        break;
    }
    if !libc::WIFSTOPPED(status) {
        return 127;
    }
    let options_bits = PTRACE_O_TRACESYSGOOD
        | PTRACE_O_TRACEFORK
        | PTRACE_O_TRACEVFORK
        | PTRACE_O_TRACECLONE
        | PTRACE_O_TRACEEXEC
        | PTRACE_O_TRACESECCOMP
        | PTRACE_O_EXITKILL;
    unsafe {
        if ptraced(PTRACE_SETOPTIONS, pid, 0, options_bits) != 0 {
            eprintln!("zd_proot: PTRACE_SETOPTIONS failed: {}", std::io::Error::last_os_error());
            libc::kill(pid, libc::SIGKILL);
            return 127;
        }
    }

    let rootfs = Arc::new(rootfs);
    let loader_tids: Arc<RwLock<HashSet<i32>>> = Arc::new(RwLock::new(HashSet::new()));
    if let Ok(mut s) = loader_tids.write() {
        s.insert(pid);
    }
    let mut tracer = Tracer {
        rootfs: rootfs.clone(),
        opts: options,
        loader_path,
        loader_tids: loader_tids.clone(),
        tasks: HashMap::new(),
        slot_owners: HashMap::new(),
        initial_pid: pid,
        hostname: guest_hostname_bytes(),
    };
    // 初始子进程在 loader 阶段：先直通它自己的（bootstrap loader 的）execve，直到 loader magic
    let mut init_state = TaskState::new(guest_cwd, initial.guest_exe.as_slice(), true);
    init_state.tgid = pid;
    tracer.tasks.insert(pid, init_state);
    if notify_ok {
        seccomp::spawn_notify_supervisor(notify_sv[0], rootfs, loader_tids, default_umask);
    }
    resume(pid, 0);

    let code = tracer.event_loop();
    code
}

impl Tracer {
    /// fail-closed 致命出口：tracee 处于 syscall-entry 停点，发送 SIGKILL 终止它所在线程组。
    /// 不调用 resume，因此原始未翻译 syscall 没有机会执行；后续 waitpid 会报告进程退出并
    /// 由事件循环的 remove_task 路径清理 tasks / slot_owners，不会遗留僵尸。
    fn kill_fatal_task(&mut self, pid: i32, st: &TaskState) {
        let tgid = if st.tgid > 0 { st.tgid } else { pid };
        trace!("tid={pid} fatal fail-closed: killing tgid={tgid}");
        unsafe {
            if tgid != pid {
                libc::syscall(libc::SYS_tgkill, tgid, pid, libc::SIGKILL);
            }
            libc::kill(tgid, libc::SIGKILL);
        }
    }

    /// 为 tid 取得本进程（tgid）内独占的 scratch 槽位基址。
    ///
    /// - 首次调用从拟定的 `tid & 255` 起环形找空闲槽，找不到再顺手找别的空槽；
    /// - 槽位被别的活跃线程占着时**绝不覆盖**；256 槽全满返回 `EAGAIN`；
    /// - scratch 映射不存在或 `/proc/<tid>/maps` 读不到返回 `ENOMEM`（并在 debug 日志写明原因）。
    ///
    /// fork 子进程复制了 scratch 页表（独立地址空间），可沿用原槽号并登记到自己的 tgid 表；
    /// 同进程新线程（共享地址空间）必须重新分配独立槽位。
    fn ensure_slot(&mut self, tid: i32, st: &mut TaskState) -> Result<u64, i32> {
        let Some(scratch) = st.scratch else {
            trace!("tid={tid} scratch missing: loader 尚未通过 ZD_LOADER_MAGIC 交付 scratch 地址");
            return Err(ENOMEM);
        };
        let slot_size = scratch::scratch_slot_size() as u64;
        if let Some(slot) = st.scratch_slot {
            return Ok(scratch + slot as u64 * slot_size);
        }
        let tgid = if st.tgid != 0 {
            st.tgid
        } else {
            proc_tgid(tid).unwrap_or(tid)
        };
        st.tgid = tgid;
        let owners = self
            .slot_owners
            .entry((tgid, scratch))
            .or_insert_with(|| vec![None; SCRATCH_SLOTS]);
        let start = (tid as usize) & (SCRATCH_SLOTS - 1);
        let Some(slot) = scratch::pick_free_slot(owners, tid, start) else {
            trace!("tid={tid} scratch slots exhausted (tgid={tgid}, slots={SCRATCH_SLOTS})");
            return Err(EAGAIN);
        };
        st.scratch_slot = Some(slot);
        Ok(scratch + slot as u64 * slot_size)
    }

    fn release_slot(&mut self, tid: i32, st: &TaskState) {
        if let (Some(scratch), Some(slot)) = (st.scratch, st.scratch_slot) {
            if let Some(owners) = self.slot_owners.get_mut(&(st.tgid, scratch)) {
                if owners.get(slot).copied().flatten() == Some(tid) {
                    owners[slot] = None;
                }
            }
        }
    }

    fn set_loader_shared(&self, tid: i32, loader: bool) {
        if let Ok(mut s) = self.loader_tids.write() {
            if loader {
                s.insert(tid);
            } else {
                s.remove(&tid);
            }
        } else {
            eprintln!("zd_proot: loader_tids lock poisoned while updating tid={tid} loader={loader}");
        }
    }

    /// 任务退出：移出 tasks 并归还它占的槽位；该 tgid 已无存活任务时顺手丢掉它的归属表。
    fn remove_task(&mut self, tid: i32) {
        if let Some(st) = self.tasks.remove(&tid) {
            self.release_slot(tid, &st);
        }
        self.set_loader_shared(tid, false);
        let live_tgids: Vec<i32> = self.tasks.values().map(|s| s.tgid).collect();
        self.slot_owners
            .retain(|(tgid, _), _| live_tgids.contains(tgid));
    }

    fn slot_addr(st: &TaskState) -> Option<u64> {
        match (st.scratch, st.scratch_slot) {
            (Some(base), Some(slot)) => Some(base + slot as u64 * scratch::scratch_slot_size() as u64),
            _ => None,
        }
    }

    /// tracee 还没登记时（fork/clone 事件先于父的第一个 syscall-stop、或新 tracee 初始 SIGSTOP）
    /// 从 `/proc/<pid>` 反查真实 tgid 与 cwd（宿主 cwd 反译回 guest），不要一律当成 `/`。
    fn task_from_proc(&self, pid: i32) -> TaskState {
        let mut st = TaskState::new(b"/", b"/", false);
        st.tgid = proc_tgid_retry(pid).unwrap_or(pid);
        if let Ok(cwd) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
            if let Some(g) = self.rootfs.reverse_host_bytes(cwd.as_os_str().as_bytes()) {
                st.cwd = g.clone();
                st.cwd_shared = Arc::new(SharedCwd::new(&g));
                st.cwd_gen = 0;
            }
        }
        st
    }

    /// 新 tracee 的初始 SIGSTOP / 首个 syscall-stop 可能早于父进程的 PTRACE_EVENT_FORK 到达。
    /// 此时 `task_from_proc` 拿不到 loader 握手写入的 scratch 地址；但 fork/clone 已复制
    /// （或线程共享）父进程的 scratch 映射，必须从已知父/线程组状态继承，否则 execve 路径
    /// 翻译会因 scratch 缺失返回 ENOMEM（实测首屏 profile 的 `cat` 偶发 Cannot allocate memory）。
    fn adopt_clone_state(&mut self, pid: i32, st: &mut TaskState) {
        let is_thread = st.tgid != 0 && st.tgid != pid;
        if is_thread {
            let leader = self.tasks.get(&st.tgid).cloned().or_else(|| {
                self.tasks
                    .values()
                    .find(|ps| ps.tgid == st.tgid)
                    .cloned()
            });
            if let Some(ps) = leader {
                st.cwd = ps.shared_cwd();
                st.cwd_shared = ps.cwd_shared.clone();
                st.cwd_gen = ps.shared_cwd_gen();
                st.seccomp_active = ps.seccomp_active;
                st.expect_exit = false;
                if st.scratch.is_none() {
                    st.scratch = ps.scratch;
                }
                st.scratch_slot = None;
                st.loader_mode = ps.loader_mode;
                if ps.loader_mode {
                    self.set_loader_shared(pid, true);
                }
            }
            return;
        }
        if st.scratch.is_some() {
            return;
        }
        let Some(ppid) = proc_ppid(pid) else {
            return;
        };
        let Some(ps) = self.tasks.get(&ppid).cloned() else {
            return;
        };
        st.seccomp_active = ps.seccomp_active;
        st.expect_exit = false;
        st.loader_mode = ps.loader_mode;
        if ps.loader_mode {
            self.set_loader_shared(pid, true);
        }
        if let Some(scratch) = ps.scratch {
            st.scratch = Some(scratch);
            st.scratch_slot = ps.scratch_slot;
            if let (Some(slot), Some(scratch)) = (st.scratch_slot, st.scratch) {
                let owners = self
                    .slot_owners
                    .entry((st.tgid, scratch))
                    .or_insert_with(|| vec![None; SCRATCH_SLOTS]);
                owners[slot] = Some(pid);
            }
            let cwd = ps.shared_cwd();
            st.cwd = cwd.clone();
            st.cwd_shared = Arc::new(SharedCwd::new(&cwd));
            st.cwd_gen = 0;
        }
    }

    fn translate_path(
        &mut self,
        tid: i32,
        st: &mut TaskState,
        dirfd: Option<i64>,
        path_addr: u64,
        follow_final: bool,
        path_off: usize,
    ) -> Result<Option<Translated>, i32> {
        let raw = read_cstring(tid, path_addr)?;
        let base_owned;
        let base_guest: &[u8] = match dirfd {
            Some(fd) if fd != AT_FDCWD && fd >= 0 => {
                base_owned = match base_guest_for(tid, fd, &raw, st, &self.rootfs) {
                    Some(b) => b,
                    // 收紧边界：dirfd 指向 rootfs/binds 之外的宿主目录时不再放行给内核按宿主相对路径解析。
                    None => {
                        trace!("tid={tid} dirfd={fd} outside rootfs mapping");
                        return Err(EXDEV);
                    }
                };
                &base_owned
            }
            _ => {
                if raw.starts_with(b"/") {
                    b"/"
                } else {
                    &st.cwd
                }
            }
        };
        let (host, guest) = self.rootfs.resolve_bytes(&raw, base_guest, follow_final)?;
        let slot_base = self.ensure_slot(tid, st)?;
        let dst = slot_base + path_off as u64;
        let mut bytes = host;
        bytes.push(0);
        if bytes.len() > 4096 {
            return Err(ENAMETOOLONG);
        }
        if !vm_write(tid, dst, &bytes) {
            trace!("tid={tid} write translated path to scratch {dst:#x} failed");
            return Err(EIO);
        }
        Ok(Some(Translated {
            scratch_addr: dst,
            guest,
        }))
    }

    /// 翻译 AF_UNIX 套接字地址里的路径（bind/connect）。
    ///
    /// guest 里各类守护进程会把 `/tmp/...`、`/run/...` 作为 sun_path；
    /// 原样交给宿主内核会因为宿主没有对应路径而返回 ENOENT。这里把 sun_path
    /// 按 rootfs 规则翻译后放进 tracee 的 scratch 槽，再改写地址指针和长度。
    /// 仅处理**路径名套接字**（sun_path[0] != 0）；抽象命名空间与空路径不碰。
    fn translate_unix_sockaddr(
        &mut self,
        tid: i32,
        st: &mut TaskState,
        regs: &mut UserPtRegs,
    ) -> Result<bool, i32> {
        let addr_ptr = regs.regs[1];
        let addr_len = regs.regs[2] as usize;
        if addr_ptr == 0 || addr_len < 3 {
            return Ok(false);
        }
        // sockaddr_un 的最大合法长度是 2 + 108；内核也只看这么多。
        let raw = vm_read(tid, addr_ptr, addr_len.min(110)).ok_or(EFAULT)?;
        if raw.len() < 3 {
            return Ok(false);
        }
        if u16::from_ne_bytes([raw[0], raw[1]]) != libc::AF_UNIX as u16 {
            return Ok(false);
        }
        let sun = &raw[2..];
        if sun[0] == 0 {
            return Ok(false);
        }
        let path_len = sun.iter().position(|&b| b == 0).unwrap_or(sun.len());
        if path_len == 0 || path_len >= 108 {
            return Ok(false);
        }

        let base = self.ensure_slot(tid, st)?;
        let guest_addr = base + OFF_PATH1 as u64;
        let mut guest_c = Vec::with_capacity(path_len + 1);
        guest_c.extend_from_slice(&sun[..path_len]);
        guest_c.push(0);
        if !vm_write(tid, guest_addr, &guest_c) {
            return Err(EIO);
        }

        let translated = self.translate_path(tid, st, None, guest_addr, false, OFF_PATH2)?;
        if translated.is_none() {
            return Ok(false);
        }
        let host_path = read_cstring(tid, base + OFF_PATH2 as u64)?;
        // Linux sun_path 共 108 字节（含结尾 NUL）；超过时无法塞进 sockaddr_un，交回内核按原样处理。
        if host_path.len() > 107 {
            return Ok(false);
        }

        let mut sock = Vec::with_capacity(2 + host_path.len() + 1);
        sock.extend_from_slice(&(libc::AF_UNIX as u16).to_ne_bytes());
        sock.extend_from_slice(&host_path);
        sock.push(0);
        let dst = base + OFF_PATH2 as u64;
        if !vm_write(tid, dst, &sock) {
            return Err(EIO);
        }
        regs.regs[1] = dst;
        regs.regs[2] = sock.len() as u64;
        Ok(true)
    }

    fn translate_and_apply(
        &mut self,
        tid: i32,
        st: &mut TaskState,
        regs: &mut UserPtRegs,
        dirfd_arg: Option<usize>,
        path_arg: usize,
        follow_final: bool,
        path_off: usize,
    ) -> Result<Option<Translated>, i32> {
        let dirfd = dirfd_arg.map(|i| regs.regs[i] as i32 as i64);
        let addr = regs.regs[path_arg];
        let tr = self.translate_path(tid, st, dirfd, addr, follow_final, path_off)?;
        apply_path(regs, path_arg, &tr);
        Ok(tr)
    }

    /// 取出任务状态做原地处理（避免每个 syscall stop 克隆 TaskState）；未知 tracee 才现场建档。
    fn take_task(&mut self, pid: i32) -> TaskState {
        match self.tasks.remove(&pid) {
            Some(s) => s,
            None => {
                let mut s = self.task_from_proc(pid);
                self.adopt_clone_state(pid, &mut s);
                s
            }
        }
    }

    fn resume_task(&self, pid: i32, sig: i32) {
        let (active, expect_exit) = self
            .tasks
            .get(&pid)
            .map_or((false, false), |s| (s.seccomp_active, s.expect_exit));
        if active {
            if expect_exit {
                // 正在等被 TRACE 的 syscall 退出修复；中途来信号也必须继续 PTRACE_SYSCALL，
                // 否则会丢掉 syscall-exit 停点，让 action 残留到下一个无关 syscall。
                resume(pid, sig);
            } else {
                resume_cont(pid, sig);
            }
        } else {
            resume(pid, sig);
        }
    }

    fn event_loop(&mut self) -> i32 {
        let mut initial_exit: Option<i32> = None;
        loop {
            let mut status: c_int = 0;
            let pid = unsafe { libc::waitpid(-1, &mut status, __WALL) };
            if pid < 0 {
                let e = errno();
                if e == libc::EINTR {
                    continue;
                }
                if e == libc::ECHILD {
                    break;
                }
                break;
            }
            if libc::WIFEXITED(status) || libc::WIFSIGNALED(status) {
                let code = if libc::WIFEXITED(status) {
                    libc::WEXITSTATUS(status)
                } else {
                    trace!("tid={pid} killed by signal {}", libc::WTERMSIG(status));
                    128 + libc::WTERMSIG(status)
                };
                trace!("tid={pid} exit code={code} exit={}", libc::WIFEXITED(status));
                self.remove_task(pid);
                if pid == self.initial_pid {
                    initial_exit = Some(code);
                    if self.opts.kill_on_exit {
                        let pids: Vec<i32> = self.tasks.keys().copied().collect();
                        for p in pids {
                            unsafe {
                                libc::kill(p, libc::SIGKILL);
                            }
                        }
                    }
                }
                if self.tasks.is_empty() {
                    break;
                }
                continue;
            }
            if !libc::WIFSTOPPED(status) {
                continue;
            }
            let sig = libc::WSTOPSIG(status);
            let event = ((status >> 16) & 0xffff) as usize;

            if sig == (libc::SIGTRAP | 0x80) {
                let mut st = self.take_task(pid);
                if st.seccomp_active {
                    // seccomp 模式：只会在 TRACE 命中后主动 PTRACE_SYSCALL 时收到退出停点
                    // （以及 execve 事件后的残留退出停点）。不再有逐 syscall 的 entry 停点。
                    st.in_syscall = false;
                    st.expect_exit = false;
                    self.on_syscall_exit(pid, &mut st);
                    self.tasks.insert(pid, st);
                    resume_cont(pid, 0);
                    continue;
                }
                if !st.in_syscall {
                    st.in_syscall = true;
                    self.on_syscall_entry(pid, &mut st);
                    if st.fatal {
                        // 替换 syscall 失败：tracee 仍停在 syscall-entry，尚未执行原始 syscall。
                        // 绝不 resume；直接杀掉整个线程组，由 waitpid 收尸并走正常清理路径。
                        self.kill_fatal_task(pid, &st);
                        self.tasks.insert(pid, st);
                        continue;
                    }
                } else {
                    st.in_syscall = false;
                    self.on_syscall_exit(pid, &mut st);
                }
                self.tasks.insert(pid, st);
                resume(pid, 0);
                continue;
            }

            if sig == libc::SIGTRAP && event != 0 {
                match event {
                    PTRACE_EVENT_FORK | PTRACE_EVENT_VFORK | PTRACE_EVENT_CLONE => {
                        let mut msg: c_ulong = 0;
                        let r = unsafe {
                            ptraced(
                                PTRACE_GETEVENTMSG,
                                pid,
                                0,
                                &mut msg as *mut c_ulong as usize,
                            )
                        };
                        if r == 0 && msg != 0 {
                            let new_pid = msg as i32;
                            // 父线程此刻可能还没登记：fork/clone 事件可以早于父自身的第一个
                            // syscall-stop 到达（execve 重写出的 loader 刚跳进 guest 就 fork 时最常见）。
                            // 此时**必须**给父补一份状态，否则下面的 `if let Some` 整段跳过，
                            // 子进程永远不进 tasks，它的初始 SIGSTOP 就会被投递成真实停止。
                            let parent_state = match self.tasks.get(&pid).cloned() {
                                Some(ps) => Some(ps),
                                None => {
                                    // 反查 /proc/<pid> 的真实 tgid 与 cwd，别当成 "/"
                                    let mut st = self.task_from_proc(pid);
                                    self.adopt_clone_state(pid, &mut st);
                                    self.tasks.insert(pid, st.clone());
                                    Some(st)
                                }
                            };
                            if let Some(ps) = parent_state {
                                // 线程组内（clone CLONE_THREAD）共享 cwd；fork/vfork 子进程复制一份。
                                // 读 /proc/<new_pid>/status 偶有竞争：重试几次；仍读不到就以 clone 入口记下的
                                // CLONE_THREAD 位为准（不把新进程误并进父线程组，也不把新线程误当独立进程）。
                                let parent_cwd = ps.shared_cwd();
                                let parent_cwd_shared = ps.cwd_shared.clone();
                                let parent_cwd_gen = ps.shared_cwd_gen();
                                let parent_seccomp = ps.seccomp_active;
                                let parent_loader = ps.loader_mode;
                                let parent_tgid = ps.tgid;
                                let clone_flags = ps.last_clone_flags;
                                let child_tgid = match proc_tgid_retry(new_pid) {
                                    Some(t) => t,
                                    None => {
                                        let assume_thread = event == PTRACE_EVENT_CLONE
                                            && (clone_flags & CLONE_THREAD_FLAG) != 0
                                            && parent_tgid != 0;
                                        trace!("tid={new_pid} proc_tgid unavailable, assume {}", if assume_thread { "thread" } else { "new process" });
                                        if assume_thread { parent_tgid } else { new_pid }
                                    }
                                };
                                let is_thread = child_tgid == parent_tgid && child_tgid != 0;
                                if let Some(mut ns) = self.tasks.get(&new_pid).cloned() {
                                    // 子进程的初始 SIGSTOP 或首个 syscall-stop 可能比父的 PTRACE_EVENT_* 先到：
                                    // 保留子进程已有的 in_syscall / action / scratch / 槽位，绝不能拿父状态覆盖；
                                    // 但先到时子状态是从 /proc 反查的（scratch=None），必须从父补回继承映射。
                                    if ns.tgid == 0 {
                                        ns.tgid = child_tgid;
                                    }
                                    if ns.scratch.is_none() {
                                        ns.scratch = ps.scratch;
                                    }
                                    ns.seccomp_active = parent_seccomp;
                                    ns.expect_exit = false;
                                    ns.loader_mode = parent_loader;
                                    if parent_loader {
                                        self.set_loader_shared(new_pid, true);
                                    }
                                    if is_thread {
                                        if ns.tgid == parent_tgid && ns.cwd == parent_cwd {
                                            // 子线程还没改过 cwd：接回父线程共享的 Arc，chdir 才能互通
                                            ns.cwd = parent_cwd;
                                            ns.cwd_shared = parent_cwd_shared;
                                            ns.cwd_gen = parent_cwd_gen;
                                        }
                                        ns.scratch_slot = None;
                                    } else {
                                        if ns.scratch_slot.is_none() {
                                            ns.scratch_slot = ps.scratch_slot;
                                        }
                                        if let (Some(scratch), Some(slot)) = (ns.scratch, ns.scratch_slot) {
                                            let owners = self
                                                .slot_owners
                                                .entry((child_tgid, scratch))
                                                .or_insert_with(|| vec![None; SCRATCH_SLOTS]);
                                            owners[slot] = Some(new_pid);
                                        }
                                    }
                                    self.tasks.insert(new_pid, ns);
                                } else {
                                    let mut ns = ps;
                                    ns.in_syscall = false;
                                    ns.expect_exit = false;
                                    ns.suppress_stop = true;
                                    ns.action = Action::None;
                                    ns.pending_loader = false;
                                    ns.pending_exe = None;
                                    ns.last_clone_flags = 0;
                                    ns.seccomp_active = parent_seccomp;
                                    ns.loader_mode = parent_loader;
                                    if parent_loader {
                                        self.set_loader_shared(new_pid, true);
                                    }
                                    if is_thread {
                                        // 共享父线程的 Arc；先把父线程最新 cwd 同步进缓存。
                                        ns.tgid = child_tgid;
                                        ns.cwd = parent_cwd;
                                        ns.cwd_shared = parent_cwd_shared;
                                        ns.cwd_gen = parent_cwd_gen;
                                        // 同线程组共享地址空间：新线程必须另分配独占槽位，不能沿用父线程的槽。
                                        ns.scratch_slot = None;
                                    } else {
                                        ns.tgid = child_tgid;
                                        ns.cwd = parent_cwd.clone();
                                        ns.cwd_shared = Arc::new(SharedCwd::new(&parent_cwd));
                                        ns.cwd_gen = 0;
                                        // fork/vfork 子进程有独立地址空间（scratch 页表已复制）：沿用槽号并登记归属。
                                        if let (Some(scratch), Some(slot)) = (ns.scratch, ns.scratch_slot) {
                                            let owners = self
                                                .slot_owners
                                                .entry((child_tgid, scratch))
                                                .or_insert_with(|| vec![None; SCRATCH_SLOTS]);
                                            owners[slot] = Some(new_pid);
                                        }
                                    }
                                    self.tasks.insert(new_pid, ns);
                                }
                            }
                        }
                        self.resume_task(pid, 0);
                    }
                    PTRACE_EVENT_EXEC => {
                        let mut stale_owner_key: Option<(i32, u64)> = None;
                        let mut active = false;
                        let mut now_loader = false;
                        if let Some(st) = self.tasks.get_mut(&pid) {
                            if let Some(scratch) = st.scratch {
                                stale_owner_key = Some((st.tgid, scratch));
                            }
                            st.scratch = None;
                            // exec 换掉了整个地址空间：旧 scratch 映射与槽位归属都作废，等新 loader 重建后再分配。
                            st.scratch_slot = None;
                            st.action = Action::None;
                            st.expect_exit = false;
                            if st.pending_loader {
                                st.loader_mode = true;
                                st.pending_loader = false;
                            }
                            if st.loader_mode {
                                now_loader = true;
                            }
                            if let Some(exe) = st.pending_exe.take() {
                                st.exe = exe;
                            }
                            active = st.seccomp_active;
                        }
                        if let Some(key) = stale_owner_key {
                            self.slot_owners.remove(&key);
                        }
                        if now_loader {
                            self.set_loader_shared(pid, true);
                        }
                        if active {
                            resume_cont(pid, 0);
                        } else {
                            resume(pid, 0);
                        }
                    }
                    PTRACE_EVENT_SECCOMP => {
                        // seccomp RET_TRACE 停点：与普通 syscall-entry 相同地处理入口，但只有
                        // 需要退出修复或 execve 时才 PTRACE_SYSCALL 拿退出停点，其余直接 CONT。
                        let mut st = self.take_task(pid);
                        st.seccomp_active = true;
                        st.in_syscall = false;
                        st.expect_exit = false;
                        self.on_syscall_entry(pid, &mut st);
                        if st.fatal {
                            self.kill_fatal_task(pid, &st);
                            self.tasks.insert(pid, st);
                            continue;
                        }
                        let need_exit = !matches!(st.action, Action::None) || st.pending_loader;
                        st.expect_exit = need_exit;
                        self.tasks.insert(pid, st);
                        if need_exit {
                            resume(pid, 0);
                        } else {
                            resume_cont(pid, 0);
                        }
                    }
                    _ => {
                        self.resume_task(pid, 0);
                    }
                }
                continue;
            }

            if sig == libc::SIGSTOP {
                let suppress = match self.tasks.get_mut(&pid) {
                    Some(st) => {
                        if st.suppress_stop {
                            st.suppress_stop = false;
                            true
                        } else {
                            false
                        }
                    }
                    None => {
                        // 从没见过这个 pid 却收到 SIGSTOP ⇒ 这是内核为 TRACEFORK/TRACECLONE 新
                        // tracee 发的初始停止（父漏登记时的表现）。照原样 `resume(pid, SIGSTOP)`
                        // 会把它投递下去：进程停在 t，而它仍是 tracee，于是同一停止反复上报，
                        // tracer 在 waitpid 里空转、guest 再也回不来（真机表现为 bash 报
                        // `Stopped (signal)` 且 `fg` 无效）。这里登记并抑制这一次。
                        // 已登记的 pid 仍走上面的分支，`kill -STOP` 语义不受影响。
                        let mut st = self.task_from_proc(pid);
                        self.adopt_clone_state(pid, &mut st);
                        self.tasks.insert(pid, st);
                        true
                    }
                };
                if suppress {
                    self.resume_task(pid, 0);
                } else {
                    self.resume_task(pid, sig);
                }
                continue;
            }

            // seccomp TRAP（Android App 域过滤器的默认处置）会把被拦系统调用变成 SIGSYS。
            // glibc 启动时会调 set_robust_list（app 域 seccomp 拦截），这里把它模拟成成功；
            // 其余被拦系统调用按 ENOSYS 处理（如 rseq 在 glibc 里见到 ENOSYS 会自动关闭）。
            if sig == libc::SIGSYS {
                if let Ok(mut regs) = get_regs(pid) {
                    let mut si = [0u8; 128];
                    let r = unsafe {
                        ptraced(PTRACE_GETSIGINFO, pid, 0, si.as_mut_ptr() as usize)
                    };
                    let si_code = i32::from_ne_bytes([si[8], si[9], si[10], si[11]]);
                    if r == 0 && si_code == 1 {
                        let nr = regs.regs[8] as i64;
                        let ret: i64 = sigsys_emulated_ret(nr, NR_SET_ROBUST_LIST);
                        if let Some(insn) = vm_read(pid, regs.pc, 4) {
                            if insn.len() == 4 {
                                let word = u32::from_le_bytes([insn[0], insn[1], insn[2], insn[3]]);
                                if word == 0xd400_0001 {
                                    regs.pc += 4;
                                }
                            }
                        }
                        regs.regs[0] = ret as u64;
                        if set_regs(pid, &regs).is_ok() {
                            trace!("tid={pid} seccomp-trap nr={nr} emulated ret={ret}");
                            // seccomp TRAP 不产生 syscall-exit 停：这里必须把该线程的
                            // 进出配对复位，否则下一次 syscall-entry 会被误当成 exit，
                            // 之后整条线程的“进/出”判断全部错位——路径翻译在入口不再生效
                            // （如守护进程的 bind 拿到未翻译的 /tmp/... → ENOENT），
                            // 退出覆写还会落到下一个系统调用的参数上。
                            if let Some(st) = self.tasks.get_mut(&pid) {
                                st.in_syscall = false;
                                st.expect_exit = false;
                                st.action = Action::None;
                            }
                            self.resume_task(pid, 0);
                            continue;
                        }
                    }
                }
            }
            // 信号投递给 tracee
            if (sig == libc::SIGSEGV || sig == libc::SIGBUS || sig == libc::SIGSYS || sig == libc::SIGILL) && debug_enabled() {
                if let Ok(regs) = get_regs(pid) {
                    let mut si = [0u8; 128];
                    let r = unsafe {
                        ptraced(PTRACE_GETSIGINFO, pid, 0, si.as_mut_ptr() as usize)
                    };
                    let si_code = i32::from_ne_bytes([si[8], si[9], si[10], si[11]]);
                    let si_addr = u64::from_ne_bytes([
                        si[16], si[17], si[18], si[19], si[20], si[21], si[22], si[23],
                    ]);
                    let map_line = std::fs::read_to_string(format!("/proc/{pid}/maps"))
                        .ok()
                        .and_then(|m| {
                            m.lines()
                                .find(|l| {
                                    let mut it = l.split('-');
                                    let start = it.next().and_then(|s| u64::from_str_radix(s, 16).ok());
                                    let end = it
                                        .next()
                                        .and_then(|s| s.split_whitespace().next())
                                        .and_then(|s| u64::from_str_radix(s, 16).ok());
                                    match (start, end) {
                                        (Some(a), Some(b)) => regs.pc >= a && regs.pc < b,
                                        _ => false,
                                    }
                                })
                                .map(|s| s.to_string())
                        })
                        .unwrap_or_default();
                    trace!(
                        "tid={pid} FAULT sig={sig} pc={:#x} sp={:#x} lr={:#x} x0={:#x} x1={:#x} x8={} r={r} si_code={si_code} si_addr={si_addr:#x} map=[{map_line}]",
                        regs.pc, regs.sp, regs.regs[30], regs.regs[0], regs.regs[1], regs.regs[8]
                    );
                }
            }
            self.resume_task(pid, sig);
        }
        initial_exit.unwrap_or(127)
    }

    fn on_syscall_entry(&mut self, tid: i32, st: &mut TaskState) {
        st.sync_cwd();
        let mut regs = match get_regs(tid) {
            Ok(r) => r,
            Err(_) => {
                // 读不到寄存器就无法做任何翻译/替换：fail-closed，交给主循环终止该 tracee。
                st.fatal = true;
                return;
            }
        };
        let nr = regs.regs[8] as i64;
        trace!("tid={tid} entry nr={nr} a0={:#x} a1={:#x} a2={:#x} loader={}", regs.regs[0], regs.regs[1], regs.regs[2], st.loader_mode);
        st.action = Action::None;

        if st.loader_mode {
            // loader 阶段：所有系统调用直通；magic prctl 交付 scratch 地址并切到 guest 模式
            if nr == NR_PRCTL && regs.regs[0] == ZD_LOADER_MAGIC {
                let scratch_addr = regs.regs[1];
                let page = scratch::page_size() as u64;
                if scratch_addr == 0 || page == 0 || scratch_addr % page != 0 {
                    trace!("tid={tid} invalid scratch handshake addr={scratch_addr:#x}");
                    st.fatal = true;
                    return;
                }
                st.scratch = Some(scratch_addr);
                st.scratch_slot = None;
                st.loader_mode = false;
                // 告诉并发 supervisor：这个 tid 已进入 guest，openat 要按 guest 路径规则翻译。
                self.set_loader_shared(tid, false);
            }
            // 注意：loader 自己也可能 execve? 不会。
            return;
        }
        if let Some(err) = unsupported_syscall_errno(nr) {
            skip_with_errno(tid, st, &mut regs, err);
            return;
        }
        if nr == NR_CLONE {
            // 记下 clone flags：PTRACE_EVENT_CLONE 到来时若 /proc/<child>/status 读不到 tgid，
            // 靠 CLONE_THREAD 位区分「新线程」还是「新进程」，不靠猜。
            st.last_clone_flags = regs.regs[0];
        }

        let opts = self.opts;
        let fake = opts.fake_root;

        // 伪 root / 忽略 syscall
        match nr {
            NR_GETUID | NR_GETEUID | NR_GETGID | NR_GETEGID => {
                if fake {
                    override_ret(tid, st, &mut regs, 0);
                }
                return;
            }
            NR_GETGROUPS => {
                if fake {
                    let size = regs.regs[0];
                    let listp = regs.regs[1];
                    let need_write = (size as u32 as i32) > 0 && listp != 0;
                    let wrote = !need_write || vm_write(tid, listp, &[0u8; 4]);
                    override_ret(tid, st, &mut regs, fake_getgroups_reply(size, listp, wrote));
                }
                return;
            }
            NR_GETRESUID | NR_GETRESGID => {
                if fake {
                    for i in 0..3 {
                        let p = regs.regs[i];
                        if p != 0 {
                            let _ = vm_write(tid, p, &[0u8; 4]);
                        }
                    }
                    override_ret(tid, st, &mut regs, 0);
                }
                return;
            }
            NR_SETUID | NR_SETGID | NR_SETREUID | NR_SETREGID | NR_SETRESUID | NR_SETRESGID
            | NR_SETGROUPS | NR_CAPSET => {
                if fake {
                    override_ret(tid, st, &mut regs, 0);
                }
                return;
            }
            NR_FCHOWN | NR_FCHOWNAT => {
                if fake {
                    override_ret(tid, st, &mut regs, 0);
                    return;
                }
                if nr == NR_FCHOWNAT {
                    let flags = regs.regs[4];
                    let follow = (flags & AT_SYMLINK_NOFOLLOW) == 0;
                    let dirfd = Some(0usize);
                    match self.translate_and_apply(tid, st, &mut regs, dirfd, 1, follow, OFF_PATH1) {
                        Ok(Some(_)) => {
                            if set_regs(tid, &regs).is_err() {
                                skip_with_errno(tid, st, &mut regs, EFAULT);
                            }
                        }
                        Ok(None) => {}
                        Err(e) => skip_with_errno(tid, st, &mut regs, e),
                    }
                }
                return;
            }
            NR_SETHOSTNAME | NR_SETDOMAINNAME => {
                // 宿主内核不允许改 hostname；伪 root 下按成功处理，保持一致视图。
                if fake {
                    override_ret(tid, st, &mut regs, 0);
                }
                return;
            }
            NR_UNAME => {
                if fake {
                    st.action = Action::Uname(regs.regs[0]);
                }
                return;
            }
            NR_CHROOT => {
                if fake {
                    override_ret(tid, st, &mut regs, 0);
                    return;
                }
            }
            NR_GETCWD => {
                // 完全模拟：把 guest cwd 写入 tracee 缓冲区
                let buf = regs.regs[0];
                let size = regs.regs[1];
                let cwd = st.cwd.clone();
                trace!("getcwd emulate cwd={} buf={buf:#x} size={size}", String::from_utf8_lossy(&cwd));
                let ret: i64 = if buf == 0 {
                    -14 // EFAULT
                } else if size == 0 {
                    -EINVAL as i64
                } else if (cwd.len() + 1) as u64 > size {
                    -(34i64) // ERANGE
                } else {
                    let mut data = cwd;
                    data.push(0);
                    if vm_write(tid, buf, &data) {
                        data.len() as i64
                    } else {
                        -14
                    }
                };
                override_ret(tid, st, &mut regs, ret);
                return;
            }
            NR_CHDIR => {
                match self.translate_and_apply(tid, st, &mut regs, None, 0, true, OFF_PATH1) {
                    Ok(Some(tr)) => {
                        if set_regs(tid, &regs).is_err() {
                            skip_with_errno(tid, st, &mut regs, EFAULT);
                        } else {
                            st.action = Action::Chdir(tr.guest);
                        }
                    }
                    Ok(None) => {}
                    Err(e) => skip_with_errno(tid, st, &mut regs, e),
                }
                return;
            }
            NR_FCHDIR => {
                st.action = Action::Fchdir;
                return;
            }
            NR_EXECVE => {
                self.handle_execve(tid, st, &mut regs, false);
                return;
            }
            NR_EXECVEAT => {
                self.handle_execve(tid, st, &mut regs, true);
                return;
            }
            NR_BIND | NR_CONNECT => {
                match self.translate_unix_sockaddr(tid, st, &mut regs) {
                    Ok(true) => {
                        if set_regs(tid, &regs).is_err() {
                            skip_with_errno(tid, st, &mut regs, EFAULT);
                        }
                    }
                    Ok(false) => {}
                    Err(e) => skip_with_errno(tid, st, &mut regs, e),
                }
                return;
            }
            NR_GETSOCKOPT => {
                // 伪 root 口径统一：内核返回的 SO_PEERCRED 里带的是宿主 uid（如 10240），
                // 与 guest 的 os.getuid()==0 不一致，会让按 uid 校验对端的本机守护进程
                // （如 hermes gateway 的 unsafe_control_peer）拒绝连接。退出时改写。
                if fake
                    && regs.regs[1] == SOL_SOCKET_LEVEL
                    && regs.regs[2] == SO_PEERCRED_OPT
                {
                    st.action = Action::PeerCred {
                        optval: regs.regs[3],
                        optlen_ptr: regs.regs[4],
                    };
                }
                return;
            }
            NR_FSTAT => {
                if fake {
                    st.action = Action::Stat(regs.regs[1], false);
                }
                return;
            }
            _ => {}
        }

        // 常规路径类 syscall
        macro_rules! one_path {
            ($dirfd_arg:expr, $path_arg:expr, $follow:expr) => {{
                match self.translate_and_apply(
                    tid,
                    st,
                    &mut regs,
                    $dirfd_arg,
                    $path_arg,
                    $follow,
                    OFF_PATH1,
                ) {
                    Ok(tr) => {
                        if tr.is_some() && set_regs(tid, &regs).is_err() {
                            // 翻译结果写不回 tracee 寄存器：fail-closed，宁可报 EFAULT 也不能把
                            // 未翻译的 guest 原始路径放给宿主内核执行。
                            skip_with_errno(tid, st, &mut regs, EFAULT);
                            return;
                        }
                    }
                    Err(e) => {
                        skip_with_errno(tid, st, &mut regs, e);
                        return;
                    }
                }
            }};
        }

        match nr {
            NR_OPENAT => {
                let flags = regs.regs[2] as i32;
                let follow = (flags & libc::O_NOFOLLOW) == 0;
                one_path!(Some(0), 1, follow);
            }
            NR_OPENAT2 => one_path!(Some(0), 1, true),
            NR_NEWFSTATAT => {
                let flags = regs.regs[3];
                let follow = (flags & AT_SYMLINK_NOFOLLOW) == 0;
                one_path!(Some(0), 1, follow);
                if fake {
                    st.action = Action::Stat(regs.regs[2], false);
                }
            }
            NR_STATX => {
                let flags = regs.regs[2];
                let follow = (flags & AT_SYMLINK_NOFOLLOW) == 0;
                one_path!(Some(0), 1, follow);
                if fake {
                    st.action = Action::Stat(regs.regs[4], true);
                }
            }
            NR_FACCESSAT => one_path!(Some(0), 1, true),
            NR_FACCESSAT2 => {
                let flags = regs.regs[3];
                let follow = (flags & AT_SYMLINK_NOFOLLOW) == 0;
                one_path!(Some(0), 1, follow);
            }
            NR_READLINKAT => {
                let dirfd = Some(0usize);
                let raw = match read_cstring(tid, regs.regs[1]) {
                    Ok(r) => r,
                    Err(e) => {
                        skip_with_errno(tid, st, &mut regs, e);
                        return;
                    }
                };
                let raw_str = raw.as_slice();
                if self.handle_proc_readlink(tid, st, raw_str, &mut regs) {
                    return;
                }
                // 普通 readlink：翻译路径，exits 时把宿主绝对目标反译回 guest
                match self.translate_and_apply(tid, st, &mut regs, dirfd, 1, false, OFF_PATH1) {
                    Ok(_) => {
                        if set_regs(tid, &regs).is_err() {
                            skip_with_errno(tid, st, &mut regs, EFAULT);
                            return;
                        }
                        st.action = Action::ReadlinkFix {
                            buf: regs.regs[2],
                            bufsiz: regs.regs[3],
                        };
                    }
                    Err(e) => skip_with_errno(tid, st, &mut regs, e),
                }
            }
            NR_UNLINKAT => one_path!(Some(0), 1, false),
            NR_MKDIRAT => one_path!(Some(0), 1, false),
            NR_MKNODAT => one_path!(Some(0), 1, false),
            NR_FCHMODAT => one_path!(Some(0), 1, true),
            NR_FCHMODAT2 => {
                let flags = regs.regs[3];
                let follow = (flags & AT_SYMLINK_NOFOLLOW) == 0;
                one_path!(Some(0), 1, follow);
            }
            NR_UTIMENSAT => {
                if regs.regs[1] == 0 {
                    return;
                }
                let flags = regs.regs[3];
                let follow = (flags & AT_SYMLINK_NOFOLLOW) == 0;
                one_path!(Some(0), 1, follow);
            }
            NR_SYMLINKAT => {
                // x0 = target（不翻译），x1 = newdirfd，x2 = linkpath
                let newdirfd = Some(1usize);
                match self.translate_and_apply(tid, st, &mut regs, newdirfd, 2, false, OFF_PATH1) {
                    Ok(_) => {
                        if set_regs(tid, &regs).is_err() {
                            skip_with_errno(tid, st, &mut regs, EFAULT);
                            return;
                        }
                    }
                    Err(e) => {
                        skip_with_errno(tid, st, &mut regs, e);
                        return;
                    }
                }
            }
            NR_RENAMEAT => {
                if let Err(e) = self.translate_and_apply(tid, st, &mut regs, Some(0), 1, false, OFF_PATH1) {
                    skip_with_errno(tid, st, &mut regs, e);
                    return;
                }
                match self.translate_and_apply(tid, st, &mut regs, Some(2), 3, false, OFF_PATH2) {
                    Ok(_) => {
                        if set_regs(tid, &regs).is_err() {
                            skip_with_errno(tid, st, &mut regs, EFAULT);
                            return;
                        }
                    }
                    Err(e) => skip_with_errno(tid, st, &mut regs, e),
                }
            }
            NR_RENAMEAT2 => {
                if let Err(e) = self.translate_and_apply(tid, st, &mut regs, Some(0), 1, false, OFF_PATH1) {
                    skip_with_errno(tid, st, &mut regs, e);
                    return;
                }
                match self.translate_and_apply(tid, st, &mut regs, Some(2), 3, false, OFF_PATH2) {
                    Ok(_) => {
                        if set_regs(tid, &regs).is_err() {
                            skip_with_errno(tid, st, &mut regs, EFAULT);
                            return;
                        }
                    }
                    Err(e) => skip_with_errno(tid, st, &mut regs, e),
                }
            }
            NR_LINKAT => {
                let flags = regs.regs[4];
                let follow_old = (flags & AT_SYMLINK_FOLLOW) != 0;
                let old = match self.translate_and_apply(
                    tid,
                    st,
                    &mut regs,
                    Some(0),
                    1,
                    follow_old,
                    OFF_PATH1,
                ) {
                    Ok(Some(t)) => t,
                    Ok(None) => {
                        return;
                    }
                    Err(e) => {
                        skip_with_errno(tid, st, &mut regs, e);
                        return;
                    }
                };
                let new_tr = match self.translate_and_apply(
                    tid,
                    st,
                    &mut regs,
                    Some(2),
                    3,
                    false,
                    OFF_PATH2,
                ) {
                    Ok(t) => t,
                    Err(e) => {
                        skip_with_errno(tid, st, &mut regs, e);
                        return;
                    }
                };
                if set_regs(tid, &regs).is_err() {
                    skip_with_errno(tid, st, &mut regs, EFAULT);
                    return;
                }
                if self.opts.link2symlink {
                    if new_tr.is_some() {
                        if let Some(base) = Self::slot_addr(st) {
                            let dst = base + OFF_PATH2 as u64;
                            if let (Ok(bytes), Ok(src)) = (
                                read_cstring(tid, dst),
                                read_cstring(tid, old.scratch_addr),
                            ) {
                                st.action = Action::LinkFallback {
                                    dest_host: bytes,
                                    source_host: src,
                                    source_guest: old.guest,
                                };
                            }
                        }
                    }
                }
            }
            NR_TRUNCATE => one_path!(None, 0, true),
            NR_STATFS => one_path!(None, 0, true),
            NR_CHDIR => {}
            NR_GETXATTR | NR_SETXATTR | NR_REMOVEXATTR | NR_LISTXATTR => one_path!(None, 0, true),
            NR_LGETXATTR | NR_LSETXATTR | NR_LREMOVEXATTR | NR_LLISTXATTR => {
                one_path!(None, 0, false)
            }
            NR_INOTIFY_ADD_WATCH => one_path!(None, 1, true),
            _ => {}
        }
    }

    fn on_syscall_exit(&mut self, tid: i32, st: &mut TaskState) {
        let action = std::mem::replace(&mut st.action, Action::None);
        st.expect_exit = false;
        if st.loader_mode {
            return;
        }
        if matches!(action, Action::None) {
            // 热路径：纯入口翻译（或 seccomp 模式下未翻译的 syscall）的退出停点没有任何收尾工作，
            // 直接返回，省掉一次 PTRACE_GETREGSET + 两次 vm_read/vm_write。
            // 唯一例外：execve 失败（没有 PTRACE_EVENT_EXEC）时清掉 pending_loader。
            if st.pending_loader {
                if let Ok(regs) = get_regs(tid) {
                    if (regs.regs[0] as i64) < 0 {
                        st.pending_loader = false;
                    }
                }
            }
            return;
        }
        let mut regs = match get_regs(tid) {
            Ok(r) => r,
            Err(_) => return,
        };
        trace!("tid={tid} exit nr={} ret={:#x}", regs.regs[8] as i64, regs.regs[0] as i64);
        match action {
            Action::None => {}
            Action::Override(ret) => {
                trace!("tid={tid} override exit ret={ret}");
                regs.regs[0] = ret as u64;
                let _ = set_regs(tid, &regs);
            }
            Action::Stat(buf, is_statx) => {
                let ret = regs.regs[0] as i64;
                if ret == 0 && buf != 0 {
                    if is_statx {
                        let _ = vm_write(tid, buf + STATX_UID_OFF as u64, &[0u8; 8]);
                    } else {
                        let _ = vm_write(tid, buf + STAT_UID_OFF as u64, &[0u8; 8]);
                    }
                }
            }
            Action::Chdir(guest) => {
                trace!("tid={tid} chdir exit ret={} guest={}", regs.regs[0] as i64, String::from_utf8_lossy(&guest));
                if regs.regs[0] as i64 == 0 {
                    st.update_cwd(guest);
                }
            }
            Action::Fchdir => {
                if regs.regs[0] as i64 == 0 {
                    if let Ok(target) = std::fs::read_link(format!("/proc/{tid}/cwd")) {
                        if let Some(g) = self.rootfs.reverse_host_bytes(target.as_os_str().as_bytes()) {
                            st.update_cwd(g);
                        }
                    }
                }
            }
            Action::ReadlinkFix { buf, bufsiz } => {
                let ret = regs.regs[0] as i64;
                if ret > 0 && buf != 0 && ret <= 4096 {
                    let len = ret as usize;
                    if let Some(t) = vm_read(tid, buf, len) {
                        if t.starts_with(b"/") {
                            if let Some(g) = self.rootfs.reverse_host_bytes(&t) {
                                let mut gb = g;
                                let max = bufsiz as usize;
                                if gb.len() > max {
                                    gb.truncate(max);
                                }
                                if vm_write(tid, buf, &gb) {
                                    regs.regs[0] = gb.len() as u64;
                                    let _ = set_regs(tid, &regs);
                                }
                            }
                        }
                    }
                }
            }
            Action::LinkFallback {
                dest_host,
                source_host,
                source_guest,
            } => {
                let ret = regs.regs[0] as i64;
                if ret < 0 && self.opts.link2symlink {
                    let e = -ret;
                    if link_fallback_errno_supported(e) {
                        match link_fallback(&dest_host, &source_host, &source_guest) {
                            Ok(()) => {
                                regs.regs[0] = 0;
                                let _ = set_regs(tid, &regs);
                            }
                            Err(code) => {
                                // 保留内核原错误码更贴近真实失败；只有目标已存在时改成 EEXIST，
                                // 让调用方按硬链“独占创建”语义走（例如回退到 O_CREAT|O_EXCL）。
                                let out = if code == libc::EEXIST { code } else { e as i32 };
                                regs.regs[0] = (-(out as i64)) as u64;
                                let _ = set_regs(tid, &regs);
                            }
                        }
                    }
                }
            }
            Action::PeerCred {
                optval,
                optlen_ptr,
            } => {
                let ret = regs.regs[0] as i64;
                if ret == 0 && optval != 0 {
                    let mut len = 12usize;
                    if optlen_ptr != 0 {
                        if let Some(b) = vm_read(tid, optlen_ptr, 4) {
                            if b.len() == 4 {
                                len = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                            }
                        }
                    }
                    // struct ucred { pid_t pid; uid_t uid; gid_t gid; }：保留 pid，uid/gid 归零
                    if len >= 12 {
                        let _ = vm_write(tid, optval + 4, &[0u8; 8]);
                    }
                }
            }
            Action::Uname(buf) => {
                let ret = regs.regs[0] as i64;
                if ret == 0 && buf != 0 {
                    // struct new_utsname: sysname[65], nodename[65], ...
                    if vm_write(tid, buf + 65, &self.hostname) {
                        trace!(
                            "tid={tid} uname nodename -> {}",
                            String::from_utf8_lossy(&self.hostname)
                                .trim_end_matches('\0')
                        );
                    } else {
                        regs.regs[0] = (-(EFAULT as i64)) as u64;
                        let _ = set_regs(tid, &regs);
                    }
                }
            }
        }
    }

    /// readlinkat 特殊路径模拟：/proc/self/exe、/proc/self/cwd、/proc/self/root、/dev/fd?
    fn handle_proc_readlink(
        &mut self,
        tid: i32,
        st: &mut TaskState,
        raw_path: &[u8],
        regs: &mut UserPtRegs,
    ) -> bool {
        let norm = if raw_path.starts_with(b"/") {
            crate::path::Rootfs::join_guest_path_bytes(b"/", raw_path)
        } else {
            crate::path::Rootfs::join_guest_path_bytes(&st.cwd, raw_path)
        };
        let target: Option<Vec<u8>> = if norm == b"/proc/self/exe"
            || norm == b"/proc/thread-self/exe"
            || norm == b"/dev/fd/exe"
        {
            Some(st.exe.clone())
        } else if norm == b"/proc/self/cwd" || norm == b"/proc/thread-self/cwd" {
            Some(st.shared_cwd())
        } else if norm == b"/proc/self/root" || norm == b"/proc/thread-self/root" {
            Some(b"/".to_vec())
        } else if let Some(rest) = norm.strip_prefix(b"/proc/".as_slice()) {
            let rest_str = String::from_utf8_lossy(rest);
            if let Some(pid_part) = rest_str.strip_suffix("/exe") {
                if let Ok(pid) = pid_part.parse::<i32>() {
                    self.tasks.get(&pid).map(|t| t.exe.clone())
                } else {
                    None
                }
            } else if let Some(pid_part) = rest_str.strip_suffix("/cwd") {
                if let Ok(pid) = pid_part.parse::<i32>() {
                    self.tasks.get(&pid).map(|t| t.shared_cwd())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        if let Some(target) = target {
            let buf = regs.regs[2];
            let bufsiz = regs.regs[3] as usize;
            let mut bytes = target;
            if bytes.len() > bufsiz {
                bytes.truncate(bufsiz);
            }
            let ret = if buf == 0 {
                -(14i64)
            } else if bufsiz == 0 {
                -(22i64)
            } else if vm_write(tid, buf, &bytes) {
                bytes.len() as i64
            } else {
                -(14i64)
            };
            override_ret(tid, st, regs, ret);
            return true;
        }
        false
    }

    fn handle_execve(&mut self, tid: i32, st: &mut TaskState, regs: &mut UserPtRegs, is_execveat: bool) {
        let (dirfd, path_addr, argv_addr, envp_addr) = if is_execveat {
            let fd = regs.regs[0] as i32 as i64;
            (Some(fd), regs.regs[1], regs.regs[2], regs.regs[3])
        } else {
            (None, regs.regs[0], regs.regs[1], regs.regs[2])
        };

        let program = match self.prepare_exec_from_tracee(tid, st, dirfd, path_addr, argv_addr) {
            Ok(p) => p,
            Err(e) => {
                skip_with_errno(tid, st, regs, e);
                return;
            }
        };

        // 写 scratch：路径 = loader_path；argv = [loader_path, --zd-loader, host_exe, host_interp, fake_root, guest_exe, guest_argv...]
        let base = match self.ensure_slot(tid, st) {
            Ok(b) => b,
            Err(e) => {
                skip_with_errno(tid, st, regs, e);
                return;
            }
        };
        let mut str_cursor = OFF_STR;
        let off_str_end = scratch::off_str_end();
        let off_argv = scratch::off_argv();
        let off_slot_end = scratch::off_slot_end();
        let mut alloc_str = |bytes: &[u8]| -> Option<u64> {
            let end = str_cursor.checked_add(bytes.len() + 1)?;
            if end > off_str_end {
                return None;
            }
            let ptr = base + str_cursor as u64;
            if !vm_write(tid, ptr, bytes) {
                return None;
            }
            if !vm_write(tid, ptr + bytes.len() as u64, &[0u8]) {
                return None;
            }
            str_cursor = end;
            Some(ptr)
        };

        let fake_flag = if self.opts.fake_root { b"1".as_slice() } else { b"0".as_slice() };
        let mut arg_ptrs: Vec<u64> = Vec::new();
        let Some(p_loader) = alloc_str(self.loader_path.as_bytes()) else {
            skip_with_errno(tid, st, regs, E2BIG);
            return;
        };
        arg_ptrs.push(p_loader);
        let fixed_args: [&[u8]; 5] = [
            b"--zd-loader",
            &program.host_exe,
            program.host_interp.as_deref().unwrap_or(b"-"),
            fake_flag,
            &program.guest_exe,
        ];
        for a in fixed_args {
            match alloc_str(a) {
                Some(p) => arg_ptrs.push(p),
                None => {
                    skip_with_errno(tid, st, regs, E2BIG);
                    return;
                }
            }
        }
        for a in &program.argv {
            match alloc_str(a) {
                Some(p) => arg_ptrs.push(p),
                None => {
                    skip_with_errno(tid, st, regs, E2BIG);
                    return;
                }
            }
        }
        // argv 指针数组（+ 可选 envp 指针数组），共享 off_argv 之后的 16KB 指针保留区
        let max_ptrs = (off_slot_end - off_argv) / 8;
        let mut env_ptrs: Vec<u64> = Vec::new();
        let mut envp_new_addr = envp_addr;
        if st.seccomp_active {
            let Some(p_marker) = alloc_str(seccomp::ACTIVE_ENV.as_bytes()) else {
                skip_with_errno(tid, st, regs, E2BIG);
                return;
            };
            match read_u64_array(tid, envp_addr, 4096) {
                Ok(mut ptrs) => {
                    // 防止重复注入（多次 exec 后环境里已有标记）
                    ptrs.retain(|p| {
                        read_cstring(tid, *p)
                            .map(|s| !(s.starts_with(b"ZD_PROOT_SECCOMP_ACTIVE=")
                                || s.starts_with(b"ZD_PROOT_NOTIFY_FD=")))
                            .unwrap_or(true)
                    });
                    env_ptrs.extend(ptrs);
                }
                Err(e) => {
                    skip_with_errno(tid, st, regs, e);
                    return;
                }
            }
            env_ptrs.push(p_marker);
            if arg_ptrs.len() + 1 + env_ptrs.len() + 1 > max_ptrs {
                skip_with_errno(tid, st, regs, E2BIG);
                return;
            }
            envp_new_addr = base + (off_argv + (arg_ptrs.len() + 1) * 8) as u64;
        } else if arg_ptrs.len() + 1 > max_ptrs {
            skip_with_errno(tid, st, regs, E2BIG);
            return;
        }
        let mut arr_bytes = Vec::with_capacity((arg_ptrs.len() + env_ptrs.len() + 2) * 8);
        for p in &arg_ptrs {
            arr_bytes.extend_from_slice(&p.to_le_bytes());
        }
        arr_bytes.extend_from_slice(&0u64.to_le_bytes());
        if st.seccomp_active {
            for p in &env_ptrs {
                arr_bytes.extend_from_slice(&p.to_le_bytes());
            }
            arr_bytes.extend_from_slice(&0u64.to_le_bytes());
        }
        if !vm_write(tid, base + off_argv as u64, &arr_bytes) {
            skip_with_errno(tid, st, regs, EFAULT);
            return;
        }
        let path_ptr = base + OFF_PATH1 as u64;
        if self.loader_path.len() >= 4096
            || !vm_write(tid, path_ptr, self.loader_path.as_bytes())
            || !vm_write(tid, path_ptr + self.loader_path.len() as u64, &[0u8])
        {
            skip_with_errno(tid, st, regs, EFAULT);
            return;
        }

        regs.regs[8] = NR_EXECVE as u64;
        regs.regs[0] = path_ptr;
        regs.regs[1] = base + off_argv as u64;
        regs.regs[2] = envp_new_addr;
        if set_regs(tid, regs).is_err() || set_syscallno(tid, NR_EXECVE).is_err() {
            // fail-closed：改写 execve 失败时不能把原始 guest 路径留给宿主内核执行。
            skip_with_errno(tid, st, regs, EFAULT);
            return;
        }
        st.pending_loader = true;
        st.pending_exe = Some(program.guest_exe);
        st.action = Action::None;
    }

    fn prepare_exec_from_tracee(
        &self,
        tid: i32,
        st: &TaskState,
        dirfd: Option<i64>,
        path_addr: u64,
        argv_addr: u64,
    ) -> Result<ExecPlan, i32> {
        let raw = read_cstring(tid, path_addr)?;
        let base_guest = match dirfd {
            Some(fd) => base_guest_for(tid, fd, &raw, st, &self.rootfs).ok_or(ENOENT)?,
            None => {
                if raw.starts_with(b"/") {
                    b"/".to_vec()
                } else {
                    st.cwd.clone()
                }
            }
        };
        // `/proc/self/exe`（及 /proc/thread-self/exe、/proc/<pid>/exe）是进程自身的软链。
        // 不能把宿主 /proc/self/exe 交给 tracer 解析——那会指向 tracer 自己（zd_proot 宿主 ELF）。
        // BusyBox 独立 shell 模式执行 applet 时正是 execve("/proc/self/exe", ["cat", ...])。
        let norm = Rootfs::join_guest_path_bytes(&base_guest, &raw);
        let proc_exe: Option<Vec<u8>> = if norm == b"/proc/self/exe"
            || norm == b"/proc/thread-self/exe"
        {
            Some(st.exe.clone())
        } else if let Some(rest) = norm.strip_prefix(b"/proc/".as_slice()) {
            if let Some(pid_part) = rest.strip_suffix(b"/exe") {
                if let Ok(pid_str) = std::str::from_utf8(pid_part) {
                    if let Ok(pid) = pid_str.parse::<i32>() {
                        self.tasks.get(&pid).map(|t| t.exe.clone()).or_else(|| {
                            // 当前任务已被 take_task 暂时移出 tasks，自己的 /proc/<pid>/exe 直接用它缓存的 exe。
                            if pid == tid || pid == st.tgid {
                                Some(st.exe.clone())
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        let (host, guest) = if let Some(exe_guest) = proc_exe {
            self.rootfs.resolve_bytes(&exe_guest, b"/", true)?
        } else {
            self.rootfs.resolve_bytes(&raw, &base_guest, true)?
        };
        let argv = read_argv(tid, argv_addr)?;
        prepare_exec_inner(&self.rootfs, &self.opts, &host, &guest, argv)
    }
}

#[derive(Clone, Debug)]
struct ExecPlan {
    host_exe: Vec<u8>,
    host_interp: Option<Vec<u8>>,
    guest_exe: Vec<u8>,
    argv: Vec<Vec<u8>>,
    loader_argv: Vec<Vec<u8>>,
}

/// 初始 spawn 用：命令来自 CLI（guest 路径）。
fn prepare_initial_exec(
    rootfs: &Rootfs,
    opts: &Options,
    loader_path: &str,
    cwd: &[u8],
    command: &[Vec<u8>],
) -> Result<ExecPlan, i32> {
    let raw_path: &[u8] = &command[0];
    let base = if raw_path.starts_with(b"/") {
        b"/".to_vec()
    } else {
        cwd.to_vec()
    };
    let (host, guest) = rootfs.resolve_bytes(raw_path, &base, true)?;
    let argv: Vec<Vec<u8>> = command.to_vec();
    let mut plan = prepare_exec_inner(rootfs, opts, &host, &guest, argv)?;
    plan.loader_argv = build_loader_argv(opts, loader_path, &plan);
    Ok(plan)
}

const EACCES: i32 = 13;

/// 模拟内核 execve 的权限/类型检查（目录、非普通文件、无执行位、noexec 挂载均返回 EACCES）。
fn check_exec_permission(host: &[u8]) -> Result<(), i32> {
    let path = OsStr::from_bytes(host);
    let meta = std::fs::metadata(path).map_err(|e| e.raw_os_error().unwrap_or(ENOENT))?;
    if meta.is_dir() || !meta.is_file() {
        return Err(EACCES);
    }
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return Err(EACCES);
        }
        if let Ok(c) = CString::new(host) {
            let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
            if unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0
                && (s.f_flag as u64) & (libc::ST_NOEXEC as u64) != 0
            {
                return Err(EACCES);
            }
        }
    }
    Ok(())
}

/// 核心：解析 shebang / ELF PT_INTERP，构造 guest argv 与宿主可执行路径。
fn prepare_exec_inner(
    rootfs: &Rootfs,
    opts: &Options,
    host_exe: &[u8],
    guest_exe: &[u8],
    mut argv: Vec<Vec<u8>>,
) -> Result<ExecPlan, i32> {
    let mut host = host_exe.to_vec();
    let mut guest = guest_exe.to_vec();
    let mut shebang_depth = 0;
    loop {
        // 按内核 execve 语义先校验目标：不存在/不可访问返回对应 errno；
        // 目录或非普通文件返回 EACCES（不是 EISDIR）；无任何执行位返回 EACCES；
        // noexec 挂载点上的文件同样返回 EACCES。shebang 解释器在下一轮循环同样受检。
        check_exec_permission(&host)?;
        let bytes = std::fs::read(OsStr::from_bytes(&host)).map_err(|e| {
            e.raw_os_error().unwrap_or(ENOENT)
        })?;
        if bytes.len() >= 2 && bytes[0] == b'#' && bytes[1] == b'!' {
            shebang_depth += 1;
            if shebang_depth > 4 {
                return Err(8);
            }
            let line_end = bytes.iter().position(|&b| b == b'\n').unwrap_or(bytes.len());
            let raw_line = &bytes[2..line_end];
            let start = raw_line
                .iter()
                .position(|&b| b != b' ' && b != b'\t')
                .unwrap_or(raw_line.len());
            let line = &raw_line[start..];
            let (interp, optional) = match line.iter().position(|&b| b == b' ' || b == b'\t') {
                Some(pos) => {
                    let mut rest = &line[pos..];
                    while let Some((&f, r)) = rest.split_first() {
                        if f == b' ' || f == b'\t' {
                            rest = r;
                        } else {
                            break;
                        }
                    }
                    (&line[..pos], if rest.is_empty() { None } else { Some(rest) })
                }
                None => (line, None),
            };
            if interp.is_empty() {
                return Err(8);
            }
            let (interp_host, interp_guest) = rootfs.resolve_bytes(interp, b"/", true)?;
            let mut new_argv: Vec<Vec<u8>> = Vec::new();
            // 与内核一致：argv[0] 保留 shebang 里写的解释器路径，而不是解析软链后的真实路径。
            // 例如 `#!/bin/sh` 指向 busybox 时，argv[0] 必须是 `/bin/sh` 才会走 sh applet；
            // 若写成 `/bin/busybox`，busybox 会把下一个参数（脚本路径）当成 applet 名报错。
            new_argv.push(interp.to_vec());
            if let Some(arg) = optional {
                new_argv.push(arg.to_vec());
            }
            new_argv.push(guest.clone());
            for a in argv.iter().skip(1) {
                new_argv.push(a.clone());
            }
            argv = new_argv;
            host = interp_host;
            guest = interp_guest;
            continue;
        }
        // 普通 ELF
        let info = elf::parse(&bytes).map_err(|_| 8i32)?;
        let host_interp = match &info.interp {
            Some(interp) => {
                let (h, _) = rootfs.resolve_bytes(interp, b"/", true)?;
                Some(h)
            }
            None => None,
        };
        let plan = ExecPlan {
            host_exe: host,
            host_interp,
            guest_exe: guest,
            argv,
            loader_argv: Vec::new(),
        };
        let _ = opts;
        return Ok(plan);
    }
}

fn build_loader_argv(opts: &Options, loader_path: &str, plan: &ExecPlan) -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = Vec::new();
    v.push(loader_path.as_bytes().to_vec());
    v.push(b"--zd-loader".to_vec());
    v.push(plan.host_exe.clone());
    v.push(plan.host_interp.clone().unwrap_or_else(|| b"-".to_vec()));
    v.push(if opts.fake_root { b"1".to_vec() } else { b"0".to_vec() });
    v.push(plan.guest_exe.clone());
    for a in &plan.argv {
        v.push(a.clone());
    }
    v
}

/// 读 argv 指针数组；超过上限（1024 项仍未见 NULL 结尾）按内核语义返回 E2BIG，绝不静默截断。
fn read_u64_array(pid: i32, addr: u64, max: usize) -> Result<Vec<u64>, i32> {
    let mut out = Vec::new();
    if addr == 0 {
        return Ok(out);
    }
    for i in 0..=max {
        let slot = (i as u64)
            .checked_mul(8)
            .and_then(|off| addr.checked_add(off))
            .ok_or(EFAULT)?;
        let ptr = read_u64(pid, slot)?;
        if ptr == 0 {
            return Ok(out);
        }
        if i == max {
            return Err(E2BIG);
        }
        out.push(ptr);
    }
    Err(E2BIG)
}

fn read_argv(pid: i32, argv_addr: u64) -> Result<Vec<Vec<u8>>, i32> {
    const MAX_ARGV: usize = 1024;
    let mut out = Vec::new();
    if argv_addr == 0 {
        return Ok(out);
    }
    for i in 0..=MAX_ARGV {
        let slot = (i as u64)
            .checked_mul(8)
            .and_then(|off| argv_addr.checked_add(off))
            .ok_or(EFAULT)?;
        let ptr = read_u64(pid, slot)?;
        if ptr == 0 {
            return Ok(out);
        }
        if i == MAX_ARGV {
            return Err(E2BIG);
        }
        out.push(read_arg_cstring(pid, ptr)?);
    }
    Err(E2BIG)
}

/// 伪 root getgroups(2) 语义：只虚拟出 gid 0 一个补充组。
/// size==0 查询组数返回 1；负 size → EINVAL；空 list/写回失败 → EFAULT；成功返回 1。
fn fake_getgroups_reply(size: u64, listp: u64, wrote: bool) -> i64 {
    let n = size as u32 as i32;
    if n < 0 {
        -(EINVAL as i64)
    } else if n == 0 {
        1
    } else if listp == 0 || !wrote {
        -(EFAULT as i64)
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::NR_CLONE3;

    // 这些用例都 mmap/munmap 本进程地址空间，而 cargo test 默认并行：一个线程刚 munmap 的地址
    // 可能立刻被另一个线程的 mmap 拿去（匿名页全 0）⇒ unmap 用例读到 0，误报 Ok([])（CI #108）。
    // 凡动 TwoPages / mmap 的用例先拿这把锁，串行化。
    static MMAP_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn mmap_test_guard() -> std::sync::MutexGuard<'static, ()> {
        MMAP_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    struct TwoPages {
        base: *mut u8,
        page: usize,
        total: usize,
    }

    impl TwoPages {
        fn new() -> Self {
            let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
            assert!(page >= 4096);
            let total = page * 2;
            let base = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    total,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                    -1,
                    0,
                )
            };
            assert_ne!(base, libc::MAP_FAILED, "mmap failed");
            Self {
                base: base as *mut u8,
                page,
                total,
            }
        }

        fn protect_second_none(&self) {
            let r = unsafe {
                libc::mprotect(
                    self.base.add(self.page) as *mut libc::c_void,
                    self.page,
                    libc::PROT_NONE,
                )
            };
            assert_eq!(r, 0, "mprotect failed");
        }

        fn addr(&self, offset: usize) -> u64 {
            unsafe { self.base.add(offset) as u64 }
        }
    }

    impl Drop for TwoPages {
        fn drop(&mut self) {
            unsafe {
                libc::munmap(self.base as *mut libc::c_void, self.total);
            }
        }
    }

    fn self_pid() -> i32 {
        std::process::id() as i32
    }

    fn write_bytes(addr: u64, data: &[u8]) {
        // SAFETY: 仅测试用：调用方保证 addr 指向本测试映射且可写至少 data.len() 字节，区间不重叠。
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), addr as *mut u8, data.len());
        }
    }

    #[test]
    fn vm_read_keeps_partial_bytes_before_unreadable_page() {
        let _mmap_guard = mmap_test_guard();
        let pages = TwoPages::new();
        pages.protect_second_none();
        let addr = pages.addr(pages.page - 8);
        write_bytes(addr, b"abcdefg\0");

        let got = vm_read(self_pid(), addr, 128).expect("partial read should succeed");
        assert_eq!(got, b"abcdefg\0");
    }

    #[test]
    fn read_cstring_terminated_at_last_byte_before_unreadable_page() {
        let _mmap_guard = mmap_test_guard();
        let pages = TwoPages::new();
        pages.protect_second_none();

        let addr = pages.addr(pages.page - 8);
        write_bytes(addr, b"edge-ok\0");
        assert_eq!(read_cstring(self_pid(), addr).unwrap(), b"edge-ok");

        // 字符串为空且 NUL 恰在最后一字节，同样不能跨入不可读页误报 EFAULT。
        let empty = pages.addr(pages.page - 1);
        write_bytes(empty, &[0u8]);
        assert_eq!(read_cstring(self_pid(), empty).unwrap(), b"");
    }

    #[test]
    fn read_cstring_crosses_two_readable_pages() {
        let _mmap_guard = mmap_test_guard();
        let pages = TwoPages::new();
        let addr = pages.addr(pages.page - 4);
        write_bytes(addr, b"cross-page\0");
        assert_eq!(read_cstring(self_pid(), addr).unwrap(), b"cross-page");
    }

    #[test]
    fn read_arg_cstring_accepts_long_argv_beyond_path_max() {
        let mut s = vec![b'a'; 8000];
        s.push(0);
        assert_eq!(read_arg_cstring(self_pid(), s.as_ptr() as u64).unwrap().len(), 8000);
        // 同一条字符串当路径仍按 PATH_MAX 报 ENAMETOOLONG。
        assert_eq!(read_cstring(self_pid(), s.as_ptr() as u64), Err(36));
    }

    #[test]
    fn read_cstring_without_nul_is_efault_not_silent_truncation() {
        let _mmap_guard = mmap_test_guard();
        let pages = TwoPages::new();
        pages.protect_second_none();
        let addr = pages.addr(pages.page - 6);
        write_bytes(addr, b"no-nul");
        assert_eq!(read_cstring(self_pid(), addr), Err(14));
        assert_eq!(vm_read(self_pid(), pages.addr(pages.page), 16), None);
    }

    #[test]
    fn read_cstring_after_unmap_is_efault() {
        let _mmap_guard = mmap_test_guard();
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        // 同进程其它测试线程可能在这页 munmap 后立刻复用同一地址（malloc/线程栈等），
        // 此时读到的是新映射的 0 页，会误判成 Ok([])。重试若干次拿一个未被复用的窗口。
        let mut last = None;
        for _ in 0..32 {
            let base = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    page,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                    -1,
                    0,
                )
            };
            assert_ne!(base, libc::MAP_FAILED);
            let addr = (base as usize + page - 8) as u64;
            write_bytes(addr, b"gone-ok\0");
            assert_eq!(read_cstring(self_pid(), addr).unwrap(), b"gone-ok");
            // SAFETY: base/page 是本测试刚 mmap 成功且尚未解除映射的区间，此处首次 munmap。
            unsafe {
                libc::munmap(base, page);
            }
            let got = read_cstring(self_pid(), addr);
            if got == Err(14) {
                return;
            }
            last = Some(got);
        }
        panic!("munmap 后的地址持续被其它线程复用，无法验证 EFAULT: {last:?}");
    }

    #[test]
    fn syscall_rewrite_failure_is_fail_closed_not_override() {
        // 故障注入：模拟 PTRACE_SETREGSET 改 syscallno 失败。必须进入 fatal，且不能保留
        // Override（否则事件循环会照常 resume，让原始未翻译 syscall 执行）。
        let mut st = TaskState::new(b"/", b"/", false);
        st.action = Action::Override(123);
        let r = apply_skip_result(&mut st, Err(1), -14);
        assert_eq!(r, Err(1));
        assert!(st.fatal, "替换失败必须置 fatal，由主循环终止 tracee");
        assert!(matches!(st.action, Action::None), "不得留下会照常 resume 的 Override");

        // 正常路径：替换成功才允许 Override 并在 exit 覆写 errno。
        let mut ok = TaskState::new(b"/", b"/", false);
        assert_eq!(apply_skip_result(&mut ok, Ok(()), -14), Ok(()));
        assert!(!ok.fatal);
        assert!(matches!(ok.action, Action::Override(-14)));
    }

    fn link_fallback_tmp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zd-proot-link-fallback-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn link_fallback_copies_regular_file_and_survives_source_unlink() {
        use std::os::unix::fs::PermissionsExt;
        let dir = link_fallback_tmp("copy");
        let src = dir.join("marker.tmp");
        let dst = dir.join("marker");
        std::fs::write(&src, b"9919\n1760000000\n").unwrap();
        std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o600)).unwrap();
        let src_b = src.as_os_str().as_bytes().to_vec();
        let dst_b = dst.as_os_str().as_bytes().to_vec();
        link_fallback(&dst_b, &src_b, b"/root/.hermes/marker.tmp").unwrap();
        // 模拟 os.link(tmp, path) 后 finally: tmp.unlink()。
        std::fs::remove_file(&src).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"9919\n1760000000\n");
        assert_eq!(
            std::fs::metadata(&dst).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // 目标已存在时必须按独占创建失败，不能覆盖已有 marker。
        let another = dir.join("another.tmp");
        std::fs::write(&another, b"other").unwrap();
        let another_b = another.as_os_str().as_bytes().to_vec();
        assert_eq!(link_fallback(&dst_b, &another_b, b"/tmp/another.tmp"), Err(libc::EEXIST));
        assert_eq!(std::fs::read(&dst).unwrap(), b"9919\n1760000000\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn link_fallback_recreates_symlink_source() {
        let dir = link_fallback_tmp("symlink");
        let src = dir.join("src-link");
        let dst = dir.join("dst-link");
        std::os::unix::fs::symlink("/root/.hermes/target", &src).unwrap();
        let src_b = src.as_os_str().as_bytes().to_vec();
        let dst_b = dst.as_os_str().as_bytes().to_vec();
        link_fallback(&dst_b, &src_b, b"/root/.hermes/src-link").unwrap();
        assert!(std::fs::symlink_metadata(&dst).unwrap().file_type().is_symlink());
        assert_eq!(
            std::fs::read_link(&dst).unwrap(),
            std::path::PathBuf::from("/root/.hermes/target")
        );
        // 目标已存在：必须返回 EEXIST，既不覆盖已有软链，也不留下临时软链。
        let other = dir.join("other-link");
        std::os::unix::fs::symlink("/root/.hermes/other-target", &other).unwrap();
        let other_b = other.as_os_str().as_bytes().to_vec();
        assert_eq!(
            link_fallback(&dst_b, &other_b, b"/root/.hermes/other-link"),
            Err(libc::EEXIST)
        );
        assert_eq!(
            std::fs::read_link(&dst).unwrap(),
            std::path::PathBuf::from("/root/.hermes/target")
        );
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".zzlink."))
            .collect();
        assert!(leftovers.is_empty(), "失败/成功路径不得遗留临时文件: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fake_root_getgroups_matches_zero_gid_contract() {
        assert_eq!(fake_getgroups_reply(0, 0, false), 1);
        assert_eq!(fake_getgroups_reply(0xFFFF_FFFF, 0, false), -(libc::EINVAL as i64));
        assert_eq!(fake_getgroups_reply(1, 0, false), -(libc::EFAULT as i64));
        assert_eq!(fake_getgroups_reply(1, 0x1000, false), -(libc::EFAULT as i64));
        assert_eq!(fake_getgroups_reply(1, 0x1000, true), 1);
        assert_eq!(fake_getgroups_reply(4, 0x1000, true), 1);
    }

    #[test]
    fn clone3_is_explicitly_unsupported_with_enosys() {
        assert_eq!(unsupported_syscall_errno(NR_CLONE3), Some(libc::ENOSYS));
        assert_eq!(unsupported_syscall_errno(NR_OPENAT), None);
        assert_eq!(unsupported_syscall_errno(NR_CLONE), None);
    }

    #[test]
    fn link_fallback_leaves_no_temp_files_after_publish() {
        let dir = link_fallback_tmp("publish");
        let src = dir.join("src.bin");
        let dst = dir.join("dst.bin");
        std::fs::write(&src, b"payload").unwrap();
        let src_b = src.as_os_str().as_bytes().to_vec();
        let dst_b = dst.as_os_str().as_bytes().to_vec();
        link_fallback(&dst_b, &src_b, b"/tmp/src.bin").unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"payload");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".zzlink."))
            .collect();
        assert!(leftovers.is_empty(), "发布成功后不得遗留临时文件: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
