// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::abi` —— M3 resolve 桥的 C↔Rust 共享 ABI 镜像（布局 + 常量）。
//!
//! 单一事实源：`tools/zd-sv/zd_resolve_bridge.h`（C 侧镜像 + `_Static_assert`）。
//! 本模块逐项镜像该头文件；两侧常量在运行时由 `sys::abi_ok()` 通过
//! `zd_c_abi_const()` 逐项比对（`zd_rs_resolve_abi_selfcheck` 可单独查询），
//! 任一失配即 fail-closed（resolve 入口返回 `-EIO`），不允许静默错读共享状态。

/// C `ZD_MAX_PATH`（zd_sv.c:431）。
pub const ZD_MAX_PATH: usize = 2048;
/// C `ZD_MAX_LINKS`（zd_sv.c:433）。
pub const ZD_MAX_LINKS: usize = 40;
/// C `ZD_MAX_BINDS`（zd_sv.c:432）。
pub const ZD_MAX_BINDS: usize = 16;
/// C `ZD_INTERNAL_FD_MIN`（zd_sv.c:439）。
pub const ZD_INTERNAL_FD_MIN: i32 = 2048;
/// C `ZD_BIND_*`（zd_sv.c:649-651）。
pub const ZD_BIND_NORMAL: i32 = 0;
pub const ZD_BIND_PROC: i32 = 1;
pub const ZD_BIND_SYS: i32 = 2;

/// arm64 `<fcntl.h>`（asm-generic，已由 NDK clang 探测，C 侧同口径比对）。
pub const O_ACCMODE: i32 = 3;
pub const O_CREAT: i32 = 0x40;
pub const O_TRUNC: i32 = 0x200;
pub const O_APPEND: i32 = 0x400;
pub const O_DIRECTORY: i32 = 0x4000;
pub const O_NOFOLLOW: i32 = 0x8000;
pub const O_CLOEXEC: i32 = 0x80000;
pub const O_PATH: i32 = 0x200000;
pub const O_TMPFILE: i32 = 0x404000;
/// `<fcntl.h>`。
pub const AT_FDCWD: i32 = -100;
pub const AT_SYMLINK_NOFOLLOW: i32 = 0x100;

/// arm64 系统调用号（`__NR_*`）。
#[cfg(target_arch = "aarch64")]
pub const NR_OPENAT: i64 = 56;
#[cfg(target_arch = "aarch64")]
pub const NR_CLOSE: i64 = 57;
#[cfg(target_arch = "aarch64")]
pub const NR_READLINKAT: i64 = 78;
#[cfg(target_arch = "aarch64")]
pub const NR_NEWFSTATAT: i64 = 79;
#[cfg(target_arch = "aarch64")]
pub const NR_FSTAT: i64 = 80;
#[cfg(target_arch = "aarch64")]
pub const NR_GETCWD: i64 = 17;
#[cfg(target_arch = "aarch64")]
pub const NR_GETPID: i64 = 172;
#[cfg(target_arch = "aarch64")]
pub const NR_GETTID: i64 = 178;
#[cfg(not(target_arch = "aarch64"))]
pub const NR_OPENAT: i64 = 257;
#[cfg(not(target_arch = "aarch64"))]
pub const NR_CLOSE: i64 = 3;
#[cfg(not(target_arch = "aarch64"))]
pub const NR_READLINKAT: i64 = 267;
#[cfg(not(target_arch = "aarch64"))]
pub const NR_NEWFSTATAT: i64 = 262;
#[cfg(not(target_arch = "aarch64"))]
pub const NR_FSTAT: i64 = 5;
#[cfg(not(target_arch = "aarch64"))]
pub const NR_GETCWD: i64 = 79;
#[cfg(not(target_arch = "aarch64"))]
pub const NR_GETPID: i64 = 39;
#[cfg(not(target_arch = "aarch64"))]
pub const NR_GETTID: i64 = 186;

/// Linux errno（asm-generic）。
pub const ENOENT: i32 = 2;
pub const EIO: i32 = 5;
pub const ENXIO: i32 = 6;
pub const EBADF: i32 = 9;
pub const EAGAIN: i32 = 11;
pub const EACCES: i32 = 13;
pub const EFAULT: i32 = 14;
pub const EXDEV: i32 = 18;
pub const EINVAL: i32 = 22;
pub const ENAMETOOLONG: i32 = 36;
pub const ELOOP: i32 = 40;
pub const ENOSYS: i32 = 38;

/// `ZD_VSEAT_TTY_PATH`（`tools/zd-sv/zd_vseat_seat.h:16`）。
pub const ZD_VSEAT_TTY_PATH: &[u8] = b"/dev/pts/0";

/// `S_IFMT` / `S_IFLNK`（`<sys/stat.h>`）。`S_ISLNK(m) = (m & S_IFMT) == S_IFLNK`。
pub const S_IFMT: u32 = 0o170000;
pub const S_IFLNK: u32 = 0o120000;

/// C `struct bind_ent`（zd_sv.c:653-658）逐布局镜像：
/// `char guest[128]; char host[512]; int fd; int kind;`（648 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BindEnt {
    pub guest: [u8; 128],
    pub host: [u8; 512],
    pub fd: i32,
    pub kind: i32,
}

impl BindEnt {
    /// guest 路径（NUL 前内容）。
    pub fn guest_str(&self) -> &[u8] {
        crate::util::zslen_slice(&self.guest)
    }
    /// host 路径（NUL 前内容）。
    pub fn host_str(&self) -> &[u8] {
        crate::util::zslen_slice(&self.host)
    }
}

/// arm64 `struct stat`（内核/Android bionic ABI，128 字节；`st_mode` 偏移 16）。
/// Rust 侧仅用 `st_mode` 判 `S_ISLNK`；其余字段保持布局占位。
#[repr(C)]
pub struct Stat {
    pub st_dev: u64,
    pub st_ino: u64,
    pub st_mode: u32,
    pub st_nlink: u32,
    pub st_uid: u32,
    pub st_gid: u32,
    pub st_rdev: u64,
    pub pad1: u64,
    pub st_size: i64,
    pub st_blksize: i32,
    pub pad2: i32,
    pub st_blocks: i64,
    pub st_atime: i64,
    pub st_atime_nsec: u64,
    pub st_mtime: i64,
    pub st_mtime_nsec: u64,
    pub st_ctime: i64,
    pub st_ctime_nsec: u64,
    pub unused4: u32,
    pub unused5: u32,
}

const _: () = assert!(core::mem::size_of::<BindEnt>() == 648);
const _: () = assert!(core::mem::offset_of!(BindEnt, fd) == 640);
const _: () = assert!(core::mem::offset_of!(BindEnt, host) == 128);
const _: () = assert!(core::mem::size_of::<Stat>() == 128);
const _: () = assert!(core::mem::offset_of!(Stat, st_mode) == 16);
const _: () = assert!(core::mem::offset_of!(Stat, st_uid) == 24);
const _: () = assert!(core::mem::offset_of!(Stat, st_gid) == 28);

// ---------------------------------------------------------------------------
// M4 exec 桥共享布局镜像（C 侧 `struct exec_region` / `zd_guest_sigaction` /
// `zd_ksigaction` / `stack_t` / `siginfo_t` / `struct timespec`；见 zd_exec_bridge.h）
// ---------------------------------------------------------------------------

/// C `struct exec_region`（zd_sv.c:591）：`{ uint64_t addr; uint64_t len; }`（16 字节）。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ExecRegion {
    pub addr: u64,
    pub len: u64,
}

/// C `struct zd_guest_sigaction`（zd_sv.c:583）：4×8 字节（32 字节）。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GuestSigaction {
    pub handler: usize,
    pub flags: usize,
    pub restorer: usize,
    pub mask: usize,
}

/// C `struct zd_ksigaction`（zd_sv.c:5835）：内核 rt_sigaction ABI（32 字节）。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Ksigaction {
    pub handler: usize,
    pub flags: usize,
    pub restorer: usize,
    pub mask: usize,
}

/// arm64/bionic `stack_t`：`{ void *ss_sp; int ss_flags; <pad>; size_t ss_size; }`（24 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct StackT {
    pub ss_sp: *mut u8,
    pub ss_flags: i32,
    pub ss_size: usize,
}

/// arm64 Linux `siginfo_t`（128 字节；`si_pid` 在偏移 16）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Siginfo {
    pub head: [u8; 16],
    pub si_pid: i32,
    pub rest: [u8; 108],
}

/// `struct timespec`（16 字节）。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Timespec {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}

const _: () = assert!(core::mem::size_of::<ExecRegion>() == 16);
const _: () = assert!(core::mem::offset_of!(ExecRegion, len) == 8);
const _: () = assert!(core::mem::size_of::<GuestSigaction>() == 32);
const _: () = assert!(core::mem::size_of::<Ksigaction>() == 32);
const _: () = assert!(core::mem::size_of::<StackT>() == 24);
const _: () = assert!(core::mem::offset_of!(StackT, ss_flags) == 8);
const _: () = assert!(core::mem::size_of::<Siginfo>() == 128);
const _: () = assert!(core::mem::offset_of!(Siginfo, si_pid) == 16);
const _: () = assert!(core::mem::size_of::<Timespec>() == 16);

impl Stat {
    /// 全零 `struct stat`（作为 fstat/newfstatat 输出缓冲；内核只写有效字段）。
    pub fn zeroed() -> Stat {
        Stat {
            st_dev: 0,
            st_ino: 0,
            st_mode: 0,
            st_nlink: 0,
            st_uid: 0,
            st_gid: 0,
            st_rdev: 0,
            pad1: 0,
            st_size: 0,
            st_blksize: 0,
            pad2: 0,
            st_blocks: 0,
            st_atime: 0,
            st_atime_nsec: 0,
            st_mtime: 0,
            st_mtime_nsec: 0,
            st_ctime: 0,
            st_ctime_nsec: 0,
            unused4: 0,
            unused5: 0,
        }
    }
}

/// `sys::abi_ok()` 与 C `zd_c_abi_const(idx)` 逐项比对的期望值；索引与
/// `tools/zd-sv/zd_resolve_bridge.h` 的 `ZD_RS_ABI_*` 枚举一一对应。
pub const ABI_EXPECT: [i64; 44] = [
    ZD_MAX_PATH as i64,
    ZD_MAX_BINDS as i64,
    ZD_MAX_LINKS as i64,
    ZD_INTERNAL_FD_MIN as i64,
    ZD_BIND_NORMAL as i64,
    ZD_BIND_PROC as i64,
    ZD_BIND_SYS as i64,
    O_PATH as i64,
    O_DIRECTORY as i64,
    O_NOFOLLOW as i64,
    O_CLOEXEC as i64,
    O_ACCMODE as i64,
    O_CREAT as i64,
    O_TRUNC as i64,
    O_APPEND as i64,
    O_TMPFILE as i64,
    AT_FDCWD as i64,
    AT_SYMLINK_NOFOLLOW as i64,
    NR_OPENAT,
    NR_CLOSE,
    NR_FSTAT,
    NR_READLINKAT,
    NR_NEWFSTATAT,
    NR_GETCWD,
    NR_GETPID,
    NR_GETTID,
    ENOENT as i64,
    EBADF as i64,
    EACCES as i64,
    ENXIO as i64,
    ENAMETOOLONG as i64,
    ELOOP as i64,
    EXDEV as i64,
    EINVAL as i64,
    EFAULT as i64,
    EIO as i64,
    EAGAIN as i64,
    core::mem::size_of::<BindEnt>() as i64,
    core::mem::offset_of!(BindEnt, fd) as i64,
    core::mem::size_of::<Stat>() as i64,
    core::mem::offset_of!(Stat, st_mode) as i64,
    ZD_VSEAT_TTY_PATH.len() as i64,
    S_IFMT as i64,
    S_IFLNK as i64,
];
