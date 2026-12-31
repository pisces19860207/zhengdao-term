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
pub const O_RDONLY: i32 = 0;
pub const O_WRONLY: i32 = 1;
pub const O_RDWR: i32 = 2;
pub const O_EXCL: i32 = 0x80;
pub const S_IFREG: u32 = 0o100000;
pub const S_IFSOCK: u32 = 0o140000;
pub const S_IFCHR: u32 = 0o020000;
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
pub const E2BIG: i32 = 7;
pub const ECHILD: i32 = 10;
pub const EEXIST: i32 = 17;
pub const EINTR: i32 = 4;
pub const ENOMEM: i32 = 12;
pub const ENOTDIR: i32 = 20;
pub const ENOTSOCK: i32 = 88;
pub const ENOTTY: i32 = 25;
pub const EOPNOTSUPP: i32 = 95;
pub const EPERM: i32 = 1;
pub const ERANGE: i32 = 34;
pub const ESRCH: i32 = 3;
pub const EMSGSIZE: i32 = 90;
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
    /// 全零槽（M5 state.rs 静态初始化用）。
    pub const fn zeroed() -> BindEnt {
        BindEnt { guest: [0; 128], host: [0; 512], fd: 0, kind: 0 }
    }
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

impl ExecRegion {
    pub const fn zeroed() -> ExecRegion {
        ExecRegion { addr: 0, len: 0 }
    }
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

impl GuestSigaction {
    pub const fn zeroed() -> GuestSigaction {
        GuestSigaction { handler: 0, flags: 0, restorer: 0, mask: 0 }
    }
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

// ---------------------------------------------------------------------------
// M4.5 虚席 guest 桥共享布局镜像（C 侧 `struct zd_vseat_termios/winsize/statx`、
// `struct zd_vseat_pollfd/timespec/epoll_event`；布局由 `vseat_abi` 的 C 提取值
// 编译期断言，运行时再由 `sys::vseat_abi_ok()` 逐项回比 C 侧表达式）。
// ---------------------------------------------------------------------------

/// C `struct zd_vseat_termios`（zd_sv.c:517）：`4×u32 + u8 + u8[19]`（36 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VseatTermios {
    pub iflag: u32,
    pub oflag: u32,
    pub cflag: u32,
    pub lflag: u32,
    pub line: u8,
    pub cc: [u8; 19],
}

/// C `struct zd_vseat_winsize`（zd_sv.c:525）：4×u16（8 字节）。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VseatWinsize {
    pub ws_row: u16,
    pub ws_col: u16,
    pub ws_xpixel: u16,
    pub ws_ypixel: u16,
}

/// C `struct zd_vseat_statx_ts`（zd_sv.c:531）：16 字节。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VseatStatxTs {
    pub tv_sec: i64,
    pub tv_nsec: u32,
    pub pad: i32,
}

/// C `struct zd_vseat_statx`（zd_sv.c:536）：statx(2) 输出布局（256 字节）。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VseatStatx {
    pub stx_mask: u32,
    pub stx_blksize: u32,
    pub stx_attributes: u64,
    pub stx_nlink: u32,
    pub stx_uid: u32,
    pub stx_gid: u32,
    pub stx_mode: u16,
    pub spare0: u16,
    pub stx_ino: u64,
    pub stx_size: u64,
    pub stx_blocks: u64,
    pub stx_attributes_mask: u64,
    pub stx_atime: VseatStatxTs,
    pub stx_btime: VseatStatxTs,
    pub stx_ctime: VseatStatxTs,
    pub stx_mtime: VseatStatxTs,
    pub stx_rdev_major: u32,
    pub stx_rdev_minor: u32,
    pub stx_dev_major: u32,
    pub stx_dev_minor: u32,
    pub stx_mnt_id: u64,
    pub stx_dio_mem_align: u32,
    pub stx_dio_offset_align: u32,
    pub spare3: [u64; 12],
}

impl VseatStatx {
    pub fn zeroed() -> VseatStatx {
        VseatStatx {
            stx_mask: 0,
            stx_blksize: 0,
            stx_attributes: 0,
            stx_nlink: 0,
            stx_uid: 0,
            stx_gid: 0,
            stx_mode: 0,
            spare0: 0,
            stx_ino: 0,
            stx_size: 0,
            stx_blocks: 0,
            stx_attributes_mask: 0,
            stx_atime: VseatStatxTs::default(),
            stx_btime: VseatStatxTs::default(),
            stx_ctime: VseatStatxTs::default(),
            stx_mtime: VseatStatxTs::default(),
            stx_rdev_major: 0,
            stx_rdev_minor: 0,
            stx_dev_major: 0,
            stx_dev_minor: 0,
            stx_mnt_id: 0,
            stx_dio_mem_align: 0,
            stx_dio_offset_align: 0,
            spare3: [0; 12],
        }
    }
}

/// C `struct zd_vseat_pollfd`（zd_sv.c:3489）：`{ int fd; short events; short revents; }`。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VseatPollfd {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}

/// C `struct zd_vseat_timespec`（zd_sv.c:3494）：`{ long tv_sec; long tv_nsec; }`。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VseatTimespecL {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}

/// C `struct zd_vseat_epoll_event`（arm64 分支，zd_sv.c:3589）：`u32 events; u32 pad; u64 data`。
/// 注：x86_64 C 侧为 packed 12 字节（仅 C oracle 构建）；Rust 混合构建只面向 arm64。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VseatEpollEvent {
    pub events: u32,
    pub pad: u32,
    pub data: u64,
}

const _: () = assert!(core::mem::size_of::<VseatTermios>() == crate::vseat_abi::SIZEOF_TERMIOS as usize);
const _: () = assert!(core::mem::offset_of!(VseatTermios, lflag) == crate::vseat_abi::OFF_TERMIOS_LFLAG as usize);
const _: () = assert!(core::mem::offset_of!(VseatTermios, cc) == crate::vseat_abi::OFF_TERMIOS_CC as usize);
const _: () = assert!(core::mem::size_of::<VseatWinsize>() == crate::vseat_abi::SIZEOF_WINSIZE as usize);
const _: () = assert!(core::mem::size_of::<VseatStatx>() == crate::vseat_abi::SIZEOF_STATX as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_mask) == crate::vseat_abi::OFF_STATX_MASK as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_blksize) == crate::vseat_abi::OFF_STATX_BLKSIZE as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_nlink) == crate::vseat_abi::OFF_STATX_NLINK as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_uid) == crate::vseat_abi::OFF_STATX_UID as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_gid) == crate::vseat_abi::OFF_STATX_GID as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_mode) == crate::vseat_abi::OFF_STATX_MODE as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_ino) == crate::vseat_abi::OFF_STATX_INO as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_rdev_major) == crate::vseat_abi::OFF_STATX_RDEV_MAJOR as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_rdev_minor) == crate::vseat_abi::OFF_STATX_RDEV_MINOR as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_dev_major) == crate::vseat_abi::OFF_STATX_DEV_MAJOR as usize);
const _: () = assert!(core::mem::offset_of!(VseatStatx, stx_dev_minor) == crate::vseat_abi::OFF_STATX_DEV_MINOR as usize);
const _: () = assert!(core::mem::size_of::<VseatPollfd>() == crate::vseat_abi::SIZEOF_POLLFD as usize);
const _: () = assert!(core::mem::offset_of!(VseatPollfd, fd) == crate::vseat_abi::OFF_POLLFD_FD as usize);
const _: () = assert!(core::mem::offset_of!(VseatPollfd, events) == crate::vseat_abi::OFF_POLLFD_EVENTS as usize);
const _: () = assert!(core::mem::offset_of!(VseatPollfd, revents) == crate::vseat_abi::OFF_POLLFD_REVENTS as usize);
const _: () = assert!(core::mem::size_of::<VseatTimespecL>() == crate::vseat_abi::SIZEOF_TIMESPEC_L as usize);
const _: () = assert!(core::mem::offset_of!(VseatTimespecL, tv_sec) == crate::vseat_abi::OFF_TS_SEC as usize);
const _: () = assert!(core::mem::offset_of!(VseatTimespecL, tv_nsec) == crate::vseat_abi::OFF_TS_NSEC as usize);
const _: () = assert!(core::mem::size_of::<VseatEpollEvent>() == crate::vseat_abi::SIZEOF_EPOLL_EVENT as usize);
const _: () = assert!(core::mem::offset_of!(VseatEpollEvent, events) == crate::vseat_abi::OFF_EPOLL_EVENT_EVENTS as usize);
const _: () = assert!(core::mem::offset_of!(VseatEpollEvent, data) == crate::vseat_abi::OFF_EPOLL_EVENT_DATA as usize);
const _: () = assert!(core::mem::size_of::<Stat>() == crate::vseat_abi::SIZEOF_STAT as usize);
const _: () = assert!(core::mem::offset_of!(Stat, st_dev) == crate::vseat_abi::OFF_STAT_DEV as usize);
const _: () = assert!(core::mem::offset_of!(Stat, st_ino) == crate::vseat_abi::OFF_STAT_INO as usize);
const _: () = assert!(core::mem::offset_of!(Stat, st_mode) == crate::vseat_abi::OFF_STAT_MODE as usize);
const _: () = assert!(core::mem::offset_of!(Stat, st_nlink) == crate::vseat_abi::OFF_STAT_NLINK as usize);
const _: () = assert!(core::mem::offset_of!(Stat, st_uid) == crate::vseat_abi::OFF_STAT_UID as usize);
const _: () = assert!(core::mem::offset_of!(Stat, st_gid) == crate::vseat_abi::OFF_STAT_GID as usize);
const _: () = assert!(core::mem::offset_of!(Stat, st_rdev) == crate::vseat_abi::OFF_STAT_RDEV as usize);
const _: () = assert!(core::mem::offset_of!(Stat, st_blksize) == crate::vseat_abi::OFF_STAT_BLKSIZE as usize);
