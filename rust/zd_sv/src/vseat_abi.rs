// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::vseat_abi` —— M4.5 虚席 guest 桥（`zd_sv::vseat`）的 C↔Rust 共享常量/布局镜像。
//!
//! 单一事实源：`tools/zd-sv/zd_vseat_seat.h`（共享页契约，宿主/guest 共用）、
//! `tools/zd-sv/zd_sv.c`（T35 A guest 桥宏/结构）与 `tools/zd-sv/zd_vseat_bridge.h`（索引表）。
//! 数值由 NDK clang 对同一 C 表达式编译提取；运行时 `sys::vseat_abi_ok()` 经
//! `zd_c_vabi_const(idx)` 逐项回比（失配 fail-closed 返回 `-EIO`），不允许静默错读共享页。

/// 共享页布局/常量/系统调用号等（与 seat.h 及 zd_sv.c 宏同值，见 `VSEAT_ABI_EXPECT`）。
pub const ZD_VSEAT_MAGIC_STRLEN: i64 = 8;
pub const ZD_VSEAT_MAGIC_SIZE: i64 = 8;
pub const ZD_VSEAT_VERSION: i64 = 1;
pub const ZD_VSEAT_PAGE_SIZE: i64 = 4096;
pub const ZD_VSEAT_FD: i64 = 198;
pub const ZD_VSEAT_TTY_MAJOR: i64 = 136;
pub const ZD_VSEAT_TTY_MINOR: i64 = 0;
pub const ZD_VSEAT_ST_DEV: i64 = 90;
pub const ZD_VSEAT_ST_INO: i64 = 1;
pub const OFF_MAGIC: i64 = 0;
pub const OFF_VERSION: i64 = 8;
pub const OFF_PAGE_SIZE: i64 = 12;
pub const OFF_SEQ: i64 = 16;
pub const OFF_LOCK: i64 = 20;
pub const OFF_TERMIOS: i64 = 64;
pub const OFF_WINSIZE: i64 = 104;
pub const OFF_FG_PGID: i64 = 112;
pub const OFF_FLUSH_SEQ: i64 = 116;
pub const OFF_HOST_PID: i64 = 120;
pub const OFF_GUEST_PID: i64 = 124;
pub const OFF_EOF_SEQ: i64 = 128;
pub const OFF_EOF_ACK: i64 = 132;
pub const OFF_OUTPUT_FLUSH_SEQ: i64 = 136;
pub const OFF_OUTPUT_FLUSH_ACK: i64 = 140;
pub const OFF_DRAIN_SEQ: i64 = 144;
pub const OFF_DRAIN_ACK: i64 = 148;
pub const OFF_OUTPUT_FLOW: i64 = 152;
pub const OFF_PENDING_LEN: i64 = 156;
pub const ZD_VSEAT_CONTROL_END: i64 = 160;
pub const ZD_VSEAT_EOF_FIELDS_SIZE: i64 = 8;
pub const ZD_VSEAT_TERMIOS_SIZE: i64 = 36;
pub const ZD_VSEAT_WINSIZE_SIZE: i64 = 8;
pub const VINTR: i64 = 0;
pub const VQUIT: i64 = 1;
pub const VERASE: i64 = 2;
pub const VKILL: i64 = 3;
pub const VEOF: i64 = 4;
pub const VTIME: i64 = 5;
pub const VMIN: i64 = 6;
pub const VSUSP: i64 = 10;
pub const VEOL: i64 = 11;
pub const VREPRINT: i64 = 12;
pub const VWERASE: i64 = 14;
pub const VLNEXT: i64 = 15;
pub const VEOL2: i64 = 16;
pub const ICRNL: i64 = 256;
pub const IXON: i64 = 1024;
pub const IXOFF: i64 = 4096;
pub const IUTF8: i64 = 16384;
pub const OPOST: i64 = 1;
pub const ONLCR: i64 = 4;
pub const ISIG: i64 = 1;
pub const ICANON: i64 = 2;
pub const ECHO: i64 = 8;
pub const ECHOE: i64 = 16;
pub const ECHOK: i64 = 32;
pub const ECHONL: i64 = 64;
pub const NOFLSH: i64 = 128;
pub const TOSTOP: i64 = 256;
pub const ECHOCTL: i64 = 512;
pub const ECHOKE: i64 = 2048;
pub const IEXTEN: i64 = 32768;
pub const SIZEOF_TERMIOS: i64 = 36;
pub const OFF_TERMIOS_LFLAG: i64 = 12;
pub const OFF_TERMIOS_CC: i64 = 17;
pub const SIZEOF_WINSIZE: i64 = 8;
pub const SIZEOF_STATX: i64 = 256;
pub const OFF_STATX_MASK: i64 = 0;
pub const OFF_STATX_BLKSIZE: i64 = 4;
pub const OFF_STATX_NLINK: i64 = 16;
pub const OFF_STATX_UID: i64 = 20;
pub const OFF_STATX_GID: i64 = 24;
pub const OFF_STATX_MODE: i64 = 28;
pub const OFF_STATX_INO: i64 = 32;
pub const OFF_STATX_RDEV_MAJOR: i64 = 128;
pub const OFF_STATX_RDEV_MINOR: i64 = 132;
pub const OFF_STATX_DEV_MAJOR: i64 = 136;
pub const OFF_STATX_DEV_MINOR: i64 = 140;
pub const SIZEOF_STAT: i64 = 128;
pub const OFF_STAT_DEV: i64 = 0;
pub const OFF_STAT_INO: i64 = 8;
pub const OFF_STAT_MODE: i64 = 16;
pub const OFF_STAT_NLINK: i64 = 20;
pub const OFF_STAT_UID: i64 = 24;
pub const OFF_STAT_GID: i64 = 28;
pub const OFF_STAT_RDEV: i64 = 32;
pub const OFF_STAT_BLKSIZE: i64 = 56;
pub const SIZEOF_POLLFD: i64 = 8;
pub const OFF_POLLFD_FD: i64 = 0;
pub const OFF_POLLFD_EVENTS: i64 = 4;
pub const OFF_POLLFD_REVENTS: i64 = 6;
pub const SIZEOF_TIMESPEC_L: i64 = 16;
pub const OFF_TS_SEC: i64 = 0;
pub const OFF_TS_NSEC: i64 = 8;
pub const SIZEOF_EPOLL_EVENT: i64 = 16;
pub const OFF_EPOLL_EVENT_EVENTS: i64 = 0;
pub const OFF_EPOLL_EVENT_DATA: i64 = 8;
pub const SIZEOF_DIRENT64: i64 = 24;
pub const OFF_DIRENT64_RECLEN: i64 = 16;
pub const OFF_DIRENT64_NAME: i64 = 19;
pub const SIZEOF_IOVEC: i64 = 16;
pub const OFF_IOVEC_BASE: i64 = 0;
pub const OFF_IOVEC_LEN: i64 = 8;
pub const SIZEOF_ULONG: i64 = 8;
pub const OFF_UCONTEXT_SIGMASK: i64 = 40;
pub const EPERM: i64 = 1;
pub const ENOENT: i64 = 2;
pub const ESRCH: i64 = 3;
pub const EINTR: i64 = 4;
pub const EIO: i64 = 5;
pub const ENXIO: i64 = 6;
pub const EBADF: i64 = 9;
pub const EAGAIN: i64 = 11;
pub const EWOULDBLOCK: i64 = 11;
pub const EFAULT: i64 = 14;
pub const EBUSY: i64 = 16;
pub const ENOTDIR: i64 = 20;
pub const EINVAL: i64 = 22;
pub const ENOTTY: i64 = 25;
pub const ENAMETOOLONG: i64 = 36;
pub const EOPNOTSUPP: i64 = 95;
pub const O_RDONLY: i64 = 0;
pub const O_RDWR: i64 = 2;
pub const O_CREAT: i64 = 64;
pub const O_EXCL: i64 = 128;
pub const O_NONBLOCK: i64 = 2048;
pub const O_DIRECTORY: i64 = 16384;
pub const O_NOFOLLOW: i64 = 32768;
pub const O_CLOEXEC: i64 = 524288;
pub const AT_FDCWD: i64 = -100;
pub const F_GETFL: i64 = 3;
pub const F_DUPFD: i64 = 0;
pub const F_DUPFD_CLOEXEC: i64 = 1030;
pub const TCGETS: i64 = 21505;
pub const TCSETS: i64 = 21506;
pub const TCSETSW: i64 = 21507;
pub const TCSETSF: i64 = 21508;
pub const TIOCGWINSZ: i64 = 21523;
pub const TIOCSWINSZ: i64 = 21524;
pub const TIOCGPGRP: i64 = 21519;
pub const TIOCSPGRP: i64 = 21520;
pub const TIOCGSID: i64 = 21545;
pub const TIOCSCTTY: i64 = 21518;
pub const TIOCGPTN: i64 = 2147767344;
pub const TIOCSPTLCK: i64 = 1074025521;
pub const FIONREAD: i64 = 21531;
pub const FIONBIO: i64 = 21537;
pub const FIOASYNC: i64 = 21586;
pub const FIOCLEX: i64 = 21585;
pub const FIONCLEX: i64 = 21584;
pub const TCFLSH: i64 = 21515;
pub const TCSBRK: i64 = 21513;
pub const TCXONC: i64 = 21514;
pub const TCOOFF: i64 = 0;
pub const TCOON: i64 = 1;
pub const TCIOFF: i64 = 2;
pub const TCION: i64 = 3;
pub const SIGTTIN: i64 = 21;
pub const SIGTTOU: i64 = 22;
pub const SIGWINCH: i64 = 28;
pub const SIGSYS: i64 = 31;
pub const SIG_IGN: i64 = 1;
pub const CLOCK_MONOTONIC: i64 = 1;
pub const PROT_READ: i64 = 1;
pub const PROT_WRITE: i64 = 2;
pub const MAP_SHARED: i64 = 1;
pub const MAP_PRIVATE: i64 = 2;
pub const MAP_ANONYMOUS: i64 = 32;
pub const MSG_DONTWAIT: i64 = 64;
pub const POLLIN: i64 = 1;
pub const POLLPRI: i64 = 2;
pub const POLLOUT: i64 = 4;
pub const POLLERR: i64 = 8;
pub const POLLHUP: i64 = 16;
pub const POLLRDNORM: i64 = 64;
pub const POLLWRNORM: i64 = 256;
pub const POLLRDHUP: i64 = 8192;
pub const ZD_EPOLLIN: i64 = 1;
pub const ZD_EPOLLPRI: i64 = 2;
pub const ZD_EPOLLOUT: i64 = 4;
pub const ZD_EPOLLERR: i64 = 8;
pub const ZD_EPOLLHUP: i64 = 16;
pub const ZD_EPOLLRDHUP: i64 = 8192;
pub const ZD_VSEAT_MAX_POLL_FDS: i64 = 4096;
pub const ZD_VSEAT_MAX_EPOLL_ENTRIES: i64 = 128;
pub const ZD_VSEAT_READV_SCRATCH: i64 = 4096;
pub const S_IFMT: i64 = 61440;
pub const S_IFCHR: i64 = 8192;
pub const S_IFSOCK: i64 = 49152;
pub const STATX_BASIC_STATS: i64 = 2047;
pub const ZD_MAX_PATH: i64 = 2048;
pub const ZD_INTERNAL_FD_MIN: i64 = 2048;
pub const NR_GETSID: i64 = 156;
pub const NR_OPENAT: i64 = 56;
pub const NR_GETDENTS64: i64 = 61;
pub const NR_READ: i64 = 63;
pub const NR_WRITE: i64 = 64;
pub const NR_READV: i64 = 65;
pub const NR_WRITEV: i64 = 66;
pub const NR_CLOSE: i64 = 57;
pub const NR_KILL: i64 = 129;
pub const NR_NANOSLEEP: i64 = 101;
pub const NR_GETPGID: i64 = 155;
pub const NR_GETPID: i64 = 172;
pub const NR_PPOLL: i64 = 73;
pub const NR_CLOCK_GETTIME: i64 = 113;
pub const NR_RECVFROM: i64 = 207;
pub const NR_FCNTL: i64 = 25;
pub const NR_IOCTL: i64 = 29;
pub const NR_MMAP: i64 = 222;
pub const NR_MUNMAP: i64 = 215;
pub const NR_FSTAT: i64 = 80;

/// `sys::vseat_abi_ok()` 与 C `zd_c_vabi_const(idx)` 逐项比对的期望值；索引与
/// `tools/zd-sv/zd_vseat_bridge.h` 的 `ZD_RS_VABI_*` 枚举一一对应。
pub const VSEAT_ABI_EXPECT: [i64; 212] = [
    8, // ZD_VSEAT_MAGIC_STRLEN: sizeof(ZD_VSEAT_MAGIC) - 1
    8, // ZD_VSEAT_MAGIC_SIZE: ZD_VSEAT_MAGIC_SIZE
    1, // ZD_VSEAT_VERSION: ZD_VSEAT_VERSION
    4096, // ZD_VSEAT_PAGE_SIZE: ZD_VSEAT_PAGE_SIZE
    198, // ZD_VSEAT_FD: ZD_VSEAT_FD
    136, // ZD_VSEAT_TTY_MAJOR: ZD_VSEAT_TTY_MAJOR
    0, // ZD_VSEAT_TTY_MINOR: ZD_VSEAT_TTY_MINOR
    90, // ZD_VSEAT_ST_DEV: ZD_VSEAT_ST_DEV
    1, // ZD_VSEAT_ST_INO: ZD_VSEAT_ST_INO
    0, // OFF_MAGIC: ZD_VSEAT_OFF_MAGIC
    8, // OFF_VERSION: ZD_VSEAT_OFF_VERSION
    12, // OFF_PAGE_SIZE: ZD_VSEAT_OFF_PAGE_SIZE
    16, // OFF_SEQ: ZD_VSEAT_OFF_SEQ
    20, // OFF_LOCK: ZD_VSEAT_OFF_LOCK
    64, // OFF_TERMIOS: ZD_VSEAT_OFF_TERMIOS
    104, // OFF_WINSIZE: ZD_VSEAT_OFF_WINSIZE
    112, // OFF_FG_PGID: ZD_VSEAT_OFF_FG_PGID
    116, // OFF_FLUSH_SEQ: ZD_VSEAT_OFF_FLUSH_SEQ
    120, // OFF_HOST_PID: ZD_VSEAT_OFF_HOST_PID
    124, // OFF_GUEST_PID: ZD_VSEAT_OFF_GUEST_PID
    128, // OFF_EOF_SEQ: ZD_VSEAT_OFF_EOF_SEQ
    132, // OFF_EOF_ACK: ZD_VSEAT_OFF_EOF_ACK
    136, // OFF_OUTPUT_FLUSH_SEQ: ZD_VSEAT_OFF_OUTPUT_FLUSH_SEQ
    140, // OFF_OUTPUT_FLUSH_ACK: ZD_VSEAT_OFF_OUTPUT_FLUSH_ACK
    144, // OFF_DRAIN_SEQ: ZD_VSEAT_OFF_DRAIN_SEQ
    148, // OFF_DRAIN_ACK: ZD_VSEAT_OFF_DRAIN_ACK
    152, // OFF_OUTPUT_FLOW: ZD_VSEAT_OFF_OUTPUT_FLOW
    156, // OFF_PENDING_LEN: ZD_VSEAT_OFF_PENDING_LEN
    160, // ZD_VSEAT_CONTROL_END: ZD_VSEAT_CONTROL_END
    8, // ZD_VSEAT_EOF_FIELDS_SIZE: ZD_VSEAT_EOF_FIELDS_SIZE
    36, // ZD_VSEAT_TERMIOS_SIZE: ZD_VSEAT_TERMIOS_SIZE
    8, // ZD_VSEAT_WINSIZE_SIZE: ZD_VSEAT_WINSIZE_SIZE
    0, // VINTR: ZD_VSEAT_VINTR
    1, // VQUIT: ZD_VSEAT_VQUIT
    2, // VERASE: ZD_VSEAT_VERASE
    3, // VKILL: ZD_VSEAT_VKILL
    4, // VEOF: ZD_VSEAT_VEOF
    5, // VTIME: ZD_VSEAT_VTIME
    6, // VMIN: ZD_VSEAT_VMIN
    10, // VSUSP: ZD_VSEAT_VSUSP
    11, // VEOL: ZD_VSEAT_VEOL
    12, // VREPRINT: ZD_VSEAT_VREPRINT
    14, // VWERASE: ZD_VSEAT_VWERASE
    15, // VLNEXT: ZD_VSEAT_VLNEXT
    16, // VEOL2: ZD_VSEAT_VEOL2
    256, // ICRNL: ZD_VSEAT_ICRNL
    1024, // IXON: ZD_VSEAT_IXON
    4096, // IXOFF: ZD_VSEAT_IXOFF
    16384, // IUTF8: ZD_VSEAT_IUTF8
    1, // OPOST: ZD_VSEAT_OPOST
    4, // ONLCR: ZD_VSEAT_ONLCR
    1, // ISIG: ZD_VSEAT_ISIG
    2, // ICANON: ZD_VSEAT_ICANON
    8, // ECHO: ZD_VSEAT_ECHO
    16, // ECHOE: ZD_VSEAT_ECHOE
    32, // ECHOK: ZD_VSEAT_ECHOK
    64, // ECHONL: ZD_VSEAT_ECHONL
    128, // NOFLSH: ZD_VSEAT_NOFLSH
    256, // TOSTOP: ZD_VSEAT_TOSTOP
    512, // ECHOCTL: ZD_VSEAT_ECHOCTL
    2048, // ECHOKE: ZD_VSEAT_ECHOKE
    32768, // IEXTEN: ZD_VSEAT_IEXTEN
    36, // SIZEOF_TERMIOS: sizeof(struct zd_vseat_termios)
    12, // OFF_TERMIOS_LFLAG: offsetof(struct zd_vseat_termios, lflag)
    17, // OFF_TERMIOS_CC: offsetof(struct zd_vseat_termios, cc)
    8, // SIZEOF_WINSIZE: sizeof(struct zd_vseat_winsize)
    256, // SIZEOF_STATX: sizeof(struct zd_vseat_statx)
    0, // OFF_STATX_MASK: offsetof(struct zd_vseat_statx, stx_mask)
    4, // OFF_STATX_BLKSIZE: offsetof(struct zd_vseat_statx, stx_blksize)
    16, // OFF_STATX_NLINK: offsetof(struct zd_vseat_statx, stx_nlink)
    20, // OFF_STATX_UID: offsetof(struct zd_vseat_statx, stx_uid)
    24, // OFF_STATX_GID: offsetof(struct zd_vseat_statx, stx_gid)
    28, // OFF_STATX_MODE: offsetof(struct zd_vseat_statx, stx_mode)
    32, // OFF_STATX_INO: offsetof(struct zd_vseat_statx, stx_ino)
    128, // OFF_STATX_RDEV_MAJOR: offsetof(struct zd_vseat_statx, stx_rdev_major)
    132, // OFF_STATX_RDEV_MINOR: offsetof(struct zd_vseat_statx, stx_rdev_minor)
    136, // OFF_STATX_DEV_MAJOR: offsetof(struct zd_vseat_statx, stx_dev_major)
    140, // OFF_STATX_DEV_MINOR: offsetof(struct zd_vseat_statx, stx_dev_minor)
    128, // SIZEOF_STAT: sizeof(struct stat)
    0, // OFF_STAT_DEV: offsetof(struct stat, st_dev)
    8, // OFF_STAT_INO: offsetof(struct stat, st_ino)
    16, // OFF_STAT_MODE: offsetof(struct stat, st_mode)
    20, // OFF_STAT_NLINK: offsetof(struct stat, st_nlink)
    24, // OFF_STAT_UID: offsetof(struct stat, st_uid)
    28, // OFF_STAT_GID: offsetof(struct stat, st_gid)
    32, // OFF_STAT_RDEV: offsetof(struct stat, st_rdev)
    56, // OFF_STAT_BLKSIZE: offsetof(struct stat, st_blksize)
    8, // SIZEOF_POLLFD: sizeof(struct zd_vseat_pollfd)
    0, // OFF_POLLFD_FD: offsetof(struct zd_vseat_pollfd, fd)
    4, // OFF_POLLFD_EVENTS: offsetof(struct zd_vseat_pollfd, events)
    6, // OFF_POLLFD_REVENTS: offsetof(struct zd_vseat_pollfd, revents)
    16, // SIZEOF_TIMESPEC_L: sizeof(struct zd_vseat_timespec)
    0, // OFF_TS_SEC: offsetof(struct zd_vseat_timespec, tv_sec)
    8, // OFF_TS_NSEC: offsetof(struct zd_vseat_timespec, tv_nsec)
    16, // SIZEOF_EPOLL_EVENT: sizeof(struct zd_vseat_epoll_event)
    0, // OFF_EPOLL_EVENT_EVENTS: offsetof(struct zd_vseat_epoll_event, events)
    8, // OFF_EPOLL_EVENT_DATA: offsetof(struct zd_vseat_epoll_event, data)
    24, // SIZEOF_DIRENT64: sizeof(struct zd_vseat_dirent64)
    16, // OFF_DIRENT64_RECLEN: offsetof(struct zd_vseat_dirent64, d_reclen)
    19, // OFF_DIRENT64_NAME: offsetof(struct zd_vseat_dirent64, d_name)
    16, // SIZEOF_IOVEC: sizeof(struct iovec)
    0, // OFF_IOVEC_BASE: offsetof(struct iovec, iov_base)
    8, // OFF_IOVEC_LEN: offsetof(struct iovec, iov_len)
    8, // SIZEOF_ULONG: sizeof(unsigned long)
    40, // OFF_UCONTEXT_SIGMASK: offsetof(ucontext_t, uc_sigmask)
    1, // EPERM: EPERM
    2, // ENOENT: ENOENT
    3, // ESRCH: ESRCH
    4, // EINTR: EINTR
    5, // EIO: EIO
    6, // ENXIO: ENXIO
    9, // EBADF: EBADF
    11, // EAGAIN: EAGAIN
    11, // EWOULDBLOCK: EWOULDBLOCK
    14, // EFAULT: EFAULT
    16, // EBUSY: EBUSY
    20, // ENOTDIR: ENOTDIR
    22, // EINVAL: EINVAL
    25, // ENOTTY: ENOTTY
    36, // ENAMETOOLONG: ENAMETOOLONG
    95, // EOPNOTSUPP: EOPNOTSUPP
    0, // O_RDONLY: O_RDONLY
    2, // O_RDWR: O_RDWR
    64, // O_CREAT: O_CREAT
    128, // O_EXCL: O_EXCL
    2048, // O_NONBLOCK: O_NONBLOCK
    16384, // O_DIRECTORY: O_DIRECTORY
    32768, // O_NOFOLLOW: O_NOFOLLOW
    524288, // O_CLOEXEC: O_CLOEXEC
    -100, // AT_FDCWD: AT_FDCWD
    3, // F_GETFL: F_GETFL
    0, // F_DUPFD: F_DUPFD
    1030, // F_DUPFD_CLOEXEC: F_DUPFD_CLOEXEC
    21505, // TCGETS: TCGETS
    21506, // TCSETS: TCSETS
    21507, // TCSETSW: TCSETSW
    21508, // TCSETSF: TCSETSF
    21523, // TIOCGWINSZ: TIOCGWINSZ
    21524, // TIOCSWINSZ: TIOCSWINSZ
    21519, // TIOCGPGRP: TIOCGPGRP
    21520, // TIOCSPGRP: TIOCSPGRP
    21545, // TIOCGSID: TIOCGSID
    21518, // TIOCSCTTY: TIOCSCTTY
    2147767344, // TIOCGPTN: TIOCGPTN
    1074025521, // TIOCSPTLCK: TIOCSPTLCK
    21531, // FIONREAD: FIONREAD
    21537, // FIONBIO: FIONBIO
    21586, // FIOASYNC: FIOASYNC
    21585, // FIOCLEX: FIOCLEX
    21584, // FIONCLEX: FIONCLEX
    21515, // TCFLSH: TCFLSH
    21513, // TCSBRK: TCSBRK
    21514, // TCXONC: TCXONC
    0, // TCOOFF: TCOOFF
    1, // TCOON: TCOON
    2, // TCIOFF: TCIOFF
    3, // TCION: TCION
    21, // SIGTTIN: SIGTTIN
    22, // SIGTTOU: SIGTTOU
    28, // SIGWINCH: SIGWINCH
    31, // SIGSYS: SIGSYS
    1, // SIG_IGN: SIG_IGN
    1, // CLOCK_MONOTONIC: CLOCK_MONOTONIC
    1, // PROT_READ: PROT_READ
    2, // PROT_WRITE: PROT_WRITE
    1, // MAP_SHARED: MAP_SHARED
    2, // MAP_PRIVATE: MAP_PRIVATE
    32, // MAP_ANONYMOUS: MAP_ANONYMOUS
    64, // MSG_DONTWAIT: MSG_DONTWAIT
    1, // POLLIN: POLLIN
    2, // POLLPRI: POLLPRI
    4, // POLLOUT: POLLOUT
    8, // POLLERR: POLLERR
    16, // POLLHUP: POLLHUP
    64, // POLLRDNORM: POLLRDNORM
    256, // POLLWRNORM: POLLWRNORM
    8192, // POLLRDHUP: POLLRDHUP
    1, // ZD_EPOLLIN: ZD_EPOLLIN
    2, // ZD_EPOLLPRI: ZD_EPOLLPRI
    4, // ZD_EPOLLOUT: ZD_EPOLLOUT
    8, // ZD_EPOLLERR: ZD_EPOLLERR
    16, // ZD_EPOLLHUP: ZD_EPOLLHUP
    8192, // ZD_EPOLLRDHUP: ZD_EPOLLRDHUP
    4096, // ZD_VSEAT_MAX_POLL_FDS: ZD_VSEAT_MAX_POLL_FDS
    128, // ZD_VSEAT_MAX_EPOLL_ENTRIES: ZD_VSEAT_MAX_EPOLL_ENTRIES
    4096, // ZD_VSEAT_READV_SCRATCH: ZD_VSEAT_READV_SCRATCH
    61440, // S_IFMT: S_IFMT
    8192, // S_IFCHR: S_IFCHR
    49152, // S_IFSOCK: S_IFSOCK
    2047, // STATX_BASIC_STATS: STATX_BASIC_STATS
    2048, // ZD_MAX_PATH: ZD_MAX_PATH
    2048, // ZD_INTERNAL_FD_MIN: ZD_INTERNAL_FD_MIN
    156, // NR_GETSID: __NR_getsid
    56, // NR_OPENAT: __NR_openat
    61, // NR_GETDENTS64: ZD_NR_getdents64
    63, // NR_READ: __NR_read
    64, // NR_WRITE: __NR_write
    65, // NR_READV: __NR_readv
    66, // NR_WRITEV: __NR_writev
    57, // NR_CLOSE: __NR_close
    129, // NR_KILL: __NR_kill
    101, // NR_NANOSLEEP: __NR_nanosleep
    155, // NR_GETPGID: __NR_getpgid
    172, // NR_GETPID: __NR_getpid
    73, // NR_PPOLL: __NR_ppoll
    113, // NR_CLOCK_GETTIME: __NR_clock_gettime
    207, // NR_RECVFROM: __NR_recvfrom
    25, // NR_FCNTL: __NR_fcntl
    29, // NR_IOCTL: __NR_ioctl
    222, // NR_MMAP: __NR_mmap
    215, // NR_MUNMAP: __NR_munmap
    80, // NR_FSTAT: __NR_fstat
];
