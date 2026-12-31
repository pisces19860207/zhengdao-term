// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//! `zd_sv::exec_abi` —— M4 exec 桥的 C↔Rust 共享常量（与 C 宏/结构逐项 parity）。
//!
//! 单一事实源：`tools/zd-sv/zd_sv.c`（宏与结构）与 `tools/zd-sv/zd_exec_bridge.h`（索引表）。
//! 数值由 NDK clang 对同一 C 表达式编译提取；运行时 `sys::exec_abi_ok()` 经
//! `zd_c_exec_abi_const(idx)` 逐项回比（失配 fail-closed 返回 `-EIO`）。

pub const ZD_MAX_PATH: i64 = 2048;
pub const ZD_MAX_PHDR: i64 = 32;
pub const ZD_MAX_EXEC_REGIONS: i64 = 4;
pub const ZD_MAX_BASE_MAPS: i64 = 512;
pub const ZD_MAX_RECLAIM_KEEP: i64 = 8;
pub const ZD_ELF_SPAN_MAX: i64 = 1073741824;
pub const ZD_MAX_TIMERS: i64 = 64;
pub const ZD_MAX_EXEC_VEC: i64 = 16384;
pub const ZD_MAX_EXEC_ITEMS: i64 = 16382;
pub const ZD_EXEC_STR_CAP: i64 = 524288;
pub const ZD_MAX_SHEBANG_DEPTH: i64 = 5;
pub const ZD_ELF_MACHINE: i64 = 183;
pub const SIZEOF_EHDR: i64 = 64;
pub const OFF_EHDR_ENTRY: i64 = 24;
pub const OFF_EHDR_PHOFF: i64 = 32;
pub const OFF_EHDR_PHENTSIZE: i64 = 54;
pub const OFF_EHDR_PHNUM: i64 = 56;
pub const SIZEOF_PHDR: i64 = 56;
pub const OFF_PHDR_TYPE: i64 = 0;
pub const OFF_PHDR_FLAGS: i64 = 4;
pub const OFF_PHDR_OFFSET: i64 = 8;
pub const OFF_PHDR_VADDR: i64 = 16;
pub const OFF_PHDR_FILESZ: i64 = 32;
pub const OFF_PHDR_MEMSZ: i64 = 40;
pub const OFF_PHDR_ALIGN: i64 = 48;
pub const ELFCLASS64: i64 = 2;
pub const ET_EXEC: i64 = 2;
pub const ET_DYN: i64 = 3;
pub const PT_LOAD: i64 = 1;
pub const PT_INTERP: i64 = 3;
pub const PT_PHDR: i64 = 6;
pub const PF_X: i64 = 1;
pub const PF_W: i64 = 2;
pub const PF_R: i64 = 4;
pub const EI_CLASS: i64 = 4;
pub const PROT_NONE: i64 = 0;
pub const PROT_READ: i64 = 1;
pub const PROT_WRITE: i64 = 2;
pub const PROT_EXEC: i64 = 4;
pub const MAP_SHARED: i64 = 1;
pub const MAP_PRIVATE: i64 = 2;
pub const MAP_ANONYMOUS: i64 = 32;
pub const MAP_FIXED_NOREPLACE: i64 = 1048576;
pub const SEEK_SET: i64 = 0;
pub const SEEK_CUR: i64 = 1;
pub const SEEK_END: i64 = 2;
pub const NR_LSEEK: i64 = 62;
pub const NR_PREAD64: i64 = 67;
pub const NR_MMAP: i64 = 222;
pub const NR_MPROTECT: i64 = 226;
pub const NR_MUNMAP: i64 = 215;
pub const NR_BRK: i64 = 214;
pub const NR_GETRANDOM: i64 = 278;
pub const NR_CLOCK_GETTIME: i64 = 113;
pub const NR_OPENAT: i64 = 56;
pub const NR_READ: i64 = 63;
pub const NR_CLOSE: i64 = 57;
pub const NR_GETDENTS64: i64 = 61;
pub const NR_TGKILL: i64 = 131;
pub const NR_GETPID: i64 = 172;
pub const NR_GETTID: i64 = 178;
pub const NR_NANOSLEEP: i64 = 101;
pub const NR_FUTEX: i64 = 98;
pub const NR_WAITID: i64 = 95;
pub const NR_WAIT4: i64 = 260;
pub const NR_CLONE: i64 = 220;
pub const NR_RT_SIGPROCMASK: i64 = 135;
pub const NR_RT_SIGACTION: i64 = 134;
pub const NR_SIGALTSTACK: i64 = 132;
pub const NR_TIMER_DELETE: i64 = 111;
pub const NR_FACCESSAT2: i64 = 439;
pub const NR_FSTAT: i64 = 80;
pub const NR_FCNTL: i64 = 25;
pub const NR_EXIT_GROUP: i64 = 94;
pub const NR_EXIT: i64 = 93;
pub const NR_PROCESS_VM_READV: i64 = 270;
pub const NR_PROCESS_VM_WRITEV: i64 = 271;
pub const AT_FDCWD: i64 = -100;
pub const O_RDONLY: i64 = 0;
pub const O_CLOEXEC: i64 = 524288;
pub const O_NOFOLLOW: i64 = 32768;
pub const O_DIRECTORY: i64 = 16384;
pub const O_NONBLOCK: i64 = 2048;
pub const X_OK: i64 = 1;
pub const AT_EMPTY_PATH: i64 = 4096;
pub const AT_EACCESS: i64 = 512;
pub const S_IFMT: i64 = 61440;
pub const S_IFREG: i64 = 32768;
pub const S_IXUSR: i64 = 64;
pub const S_IXGRP: i64 = 8;
pub const S_IXOTH: i64 = 1;
pub const E2BIG: i64 = 7;
pub const ENOEXEC: i64 = 8;
pub const ECHILD: i64 = 10;
pub const EINTR: i64 = 4;
pub const ESRCH: i64 = 3;
pub const EEXIST: i64 = 17;
pub const ENOMEM: i64 = 12;
pub const ENOSYS: i64 = 38;
pub const ENOENT: i64 = 2;
pub const EIO: i64 = 5;
pub const EACCES: i64 = 13;
pub const EFAULT: i64 = 14;
pub const EPERM: i64 = 1;
pub const EAGAIN: i64 = 11;
pub const ELOOP: i64 = 40;
pub const EBADF: i64 = 9;
pub const EINVAL: i64 = 22;
pub const AT_PHDR: i64 = 3;
pub const AT_PHENT: i64 = 4;
pub const AT_PHNUM: i64 = 5;
pub const AT_PAGESZ: i64 = 6;
pub const AT_BASE: i64 = 7;
pub const AT_FLAGS: i64 = 8;
pub const AT_ENTRY: i64 = 9;
pub const AT_UID: i64 = 11;
pub const AT_EUID: i64 = 12;
pub const AT_GID: i64 = 13;
pub const AT_EGID: i64 = 14;
pub const AT_PLATFORM: i64 = 15;
pub const AT_HWCAP: i64 = 16;
pub const AT_CLKTCK: i64 = 17;
pub const AT_SECURE: i64 = 23;
pub const AT_RANDOM: i64 = 25;
pub const AT_HWCAP2: i64 = 26;
pub const AT_EXECFN: i64 = 31;
pub const AT_SYSINFO_EHDR: i64 = 33;
pub const SIGCHLD: i64 = 17;
pub const SIGSYS: i64 = 31;
pub const SIGKILL: i64 = 9;
pub const SIGSTOP: i64 = 19;
pub const SIG_DFL: i64 = 0;
pub const SIG_IGN: i64 = 1;
pub const F_GETFD: i64 = 1;
pub const FD_CLOEXEC: i64 = 1;
pub const WEXITED: i64 = 4;
pub const WNOHANG: i64 = 1;
pub const WNOWAIT: i64 = 16777216;
pub const P_PID: i64 = 1;
pub const FUTEX_WAIT: i64 = 0;
pub const FUTEX_WAKE: i64 = 1;
pub const CLOCK_MONOTONIC: i64 = 1;
pub const SS_DISABLE: i64 = 2;
pub const SIG_SETMASK: i64 = 2;
pub const SIZEOF_EXEC_REGION: i64 = 16;
pub const OFF_EXEC_REGION_LEN: i64 = 8;
pub const SIZEOF_GUEST_SIGACT: i64 = 32;
pub const SIZEOF_KSIGACTION: i64 = 32;
pub const SIZEOF_STACK_T: i64 = 24;
pub const OFF_STACK_T_FLAGS: i64 = 8;
pub const SIZEOF_SIGINFO: i64 = 128;
pub const OFF_SIGINFO_PID: i64 = 16;
pub const SIZEOF_TIMESPEC: i64 = 16;
pub const SIZEOF_STAT: i64 = 128;
pub const OFF_STAT_MODE: i64 = 16;
pub const OFF_STAT_UID: i64 = 24;
pub const OFF_STAT_GID: i64 = 28;
pub const SIZEOF_IOVEC_U: i64 = 16;
pub const SIZEOF_PLAT: i64 = 8;
pub const SIZEOF_DIRENT64: i64 = 24;
pub const OFF_DIRENT64_RECLEN: i64 = 16;
pub const OFF_DIRENT64_NAME: i64 = 19;

/// 与 C `zd_c_exec_abi_const(idx)` 逐项比对的期望值（顺序与 `ZD_RS_EABI_*` 枚举一致）。
pub const EXEC_ABI_EXPECT: [i64; 162] = [
    2048, // ZD_MAX_PATH
    32, // ZD_MAX_PHDR
    4, // ZD_MAX_EXEC_REGIONS
    512, // ZD_MAX_BASE_MAPS
    8, // ZD_MAX_RECLAIM_KEEP
    1073741824, // ZD_ELF_SPAN_MAX
    64, // ZD_MAX_TIMERS
    16384, // ZD_MAX_EXEC_VEC
    16382, // ZD_MAX_EXEC_ITEMS
    524288, // ZD_EXEC_STR_CAP
    5, // ZD_MAX_SHEBANG_DEPTH
    183, // ZD_ELF_MACHINE
    64, // SIZEOF_EHDR
    24, // OFF_EHDR_ENTRY
    32, // OFF_EHDR_PHOFF
    54, // OFF_EHDR_PHENTSIZE
    56, // OFF_EHDR_PHNUM
    56, // SIZEOF_PHDR
    0, // OFF_PHDR_TYPE
    4, // OFF_PHDR_FLAGS
    8, // OFF_PHDR_OFFSET
    16, // OFF_PHDR_VADDR
    32, // OFF_PHDR_FILESZ
    40, // OFF_PHDR_MEMSZ
    48, // OFF_PHDR_ALIGN
    2, // ELFCLASS64
    2, // ET_EXEC
    3, // ET_DYN
    1, // PT_LOAD
    3, // PT_INTERP
    6, // PT_PHDR
    1, // PF_X
    2, // PF_W
    4, // PF_R
    4, // EI_CLASS
    0, // PROT_NONE
    1, // PROT_READ
    2, // PROT_WRITE
    4, // PROT_EXEC
    1, // MAP_SHARED
    2, // MAP_PRIVATE
    32, // MAP_ANONYMOUS
    1048576, // MAP_FIXED_NOREPLACE
    0, // SEEK_SET
    1, // SEEK_CUR
    2, // SEEK_END
    62, // NR_LSEEK
    67, // NR_PREAD64
    222, // NR_MMAP
    226, // NR_MPROTECT
    215, // NR_MUNMAP
    214, // NR_BRK
    278, // NR_GETRANDOM
    113, // NR_CLOCK_GETTIME
    56, // NR_OPENAT
    63, // NR_READ
    57, // NR_CLOSE
    61, // NR_GETDENTS64
    131, // NR_TGKILL
    172, // NR_GETPID
    178, // NR_GETTID
    101, // NR_NANOSLEEP
    98, // NR_FUTEX
    95, // NR_WAITID
    260, // NR_WAIT4
    220, // NR_CLONE
    135, // NR_RT_SIGPROCMASK
    134, // NR_RT_SIGACTION
    132, // NR_SIGALTSTACK
    111, // NR_TIMER_DELETE
    439, // NR_FACCESSAT2
    80, // NR_FSTAT
    25, // NR_FCNTL
    94, // NR_EXIT_GROUP
    93, // NR_EXIT
    270, // NR_PROCESS_VM_READV
    271, // NR_PROCESS_VM_WRITEV
    -100, // AT_FDCWD
    0, // O_RDONLY
    524288, // O_CLOEXEC
    32768, // O_NOFOLLOW
    16384, // O_DIRECTORY
    2048, // O_NONBLOCK
    1, // X_OK
    4096, // AT_EMPTY_PATH
    512, // AT_EACCESS
    61440, // S_IFMT
    32768, // S_IFREG
    64, // S_IXUSR
    8, // S_IXGRP
    1, // S_IXOTH
    7, // E2BIG
    8, // ENOEXEC
    10, // ECHILD
    4, // EINTR
    3, // ESRCH
    17, // EEXIST
    12, // ENOMEM
    38, // ENOSYS
    2, // ENOENT
    5, // EIO
    13, // EACCES
    14, // EFAULT
    1, // EPERM
    11, // EAGAIN
    40, // ELOOP
    9, // EBADF
    22, // EINVAL
    3, // AT_PHDR
    4, // AT_PHENT
    5, // AT_PHNUM
    6, // AT_PAGESZ
    7, // AT_BASE
    8, // AT_FLAGS
    9, // AT_ENTRY
    11, // AT_UID
    12, // AT_EUID
    13, // AT_GID
    14, // AT_EGID
    15, // AT_PLATFORM
    16, // AT_HWCAP
    17, // AT_CLKTCK
    23, // AT_SECURE
    25, // AT_RANDOM
    26, // AT_HWCAP2
    31, // AT_EXECFN
    33, // AT_SYSINFO_EHDR
    17, // SIGCHLD
    31, // SIGSYS
    9, // SIGKILL
    19, // SIGSTOP
    0, // SIG_DFL
    1, // SIG_IGN
    1, // F_GETFD
    1, // FD_CLOEXEC
    4, // WEXITED
    1, // WNOHANG
    16777216, // WNOWAIT
    1, // P_PID
    0, // FUTEX_WAIT
    1, // FUTEX_WAKE
    1, // CLOCK_MONOTONIC
    2, // SS_DISABLE
    2, // SIG_SETMASK
    16, // SIZEOF_EXEC_REGION
    8, // OFF_EXEC_REGION_LEN
    32, // SIZEOF_GUEST_SIGACT
    32, // SIZEOF_KSIGACTION
    24, // SIZEOF_STACK_T
    8, // OFF_STACK_T_FLAGS
    128, // SIZEOF_SIGINFO
    16, // OFF_SIGINFO_PID
    16, // SIZEOF_TIMESPEC
    128, // SIZEOF_STAT
    16, // OFF_STAT_MODE
    24, // OFF_STAT_UID
    28, // OFF_STAT_GID
    16, // SIZEOF_IOVEC_U
    8, // SIZEOF_PLAT
    24, // SIZEOF_DIRENT64
    16, // OFF_DIRENT64_RECLEN
    19, // OFF_DIRENT64_NAME
];

