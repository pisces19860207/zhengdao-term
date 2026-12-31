// 证道终端第一方原型 · zd_sv（Zhengdao Syscall Virtualizer）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 仅用于 aarch64 Android 原型验证（进程内 SECCOMP_RET_TRAP + SIGSYS 系统调用虚拟化），
// 不进入 APK 生产路径；许可见仓库根 LICENSE（保留所有权利）。
// 原型边界：绝对路径按 guest cwd/rootfs 解析并做根目录钳制；相对路径（含
// dirfd 相对与 AF_UNIX 相对路径）同样先映射到 guest 路径再解析并钳制在
// rootfs/bind 内，dirfd 越界返回 -EXDEV（fchdir 也走 trap 校验并同步 guest cwd）；
// 路径、exec、信号、事件、目录枚举、套接字与 fd 元数据相关 syscall 走 trap
// （trap 清单见 seccomp 安装处；legacy clone 另按 CLONE_VFORK 条件 trap；
// truncate/xattr 路径族/AF_UNIX sendto/sendmsg/sendmmsg 走翻译，
// recvfrom/recvmsg/accept/accept4 的 peer 地址回写为 guest 路径，
// open_tree/io_uring_setup/io_uring_enter/pidfd_getfd 返回 -ENOSYS 防止绕过路径
// 翻译或复制内部 fd）；
// clone3 回退 ENOSYS 让 glibc 用 legacy clone，vfork 风格
// clone/vfork 在 trap 内转为私有 mm 的 fork 并用共享页同步 exec 结果（兼容
// posix_spawn/subprocess）；进程内 execve/execveat 支持 ET_DYN/ET_EXEC + PT_INTERP，
// 脚本 shebang 由调用方按 ENOEXEC 回退处理；exec 前终止其他线程、清理旧 guest
// 映像/动态库映射并在跳转 trampoline 中回收旧栈；Android App 域叠加 seccomp 的外来
// trap 在最终兜底返回 -ENOSYS（set_robust_list 校验 len 后返回 0/no-op），不再重发未知 syscall。
#define _GNU_SOURCE
#include <elf.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/un.h>
#include <sys/uio.h>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>
#include <sys/wait.h>
#include "zd_vseat_seat.h"
#include "zd_resolve_bridge.h"
#include "zd_exec_bridge.h"
#include "zd_vseat_bridge.h"
#ifndef FUTEX_WAIT
#define FUTEX_WAIT 0
#endif
#ifndef FUTEX_WAKE
#define FUTEX_WAKE 1
#endif
#ifndef P_PID
#define P_PID 1
#endif
#ifndef SECCOMP_RET_KILL_PROCESS
#define SECCOMP_RET_KILL_PROCESS SECCOMP_RET_KILL
#endif

#ifndef AT_HWCAP2
#define AT_HWCAP2 26
#endif
#ifndef AT_SYSINFO_EHDR
#define AT_SYSINFO_EHDR 33
#endif
#ifndef AT_RANDOM
#define AT_RANDOM 25
#endif
#ifndef AT_EXECFN
#define AT_EXECFN 31
#endif
#ifndef AT_PLATFORM
#define AT_PLATFORM 15
#endif
#ifndef __NR_statx
#if defined(__aarch64__)
#define __NR_statx 291
#elif defined(__x86_64__)
#define __NR_statx 332
#endif
#endif
#ifndef __NR_faccessat2
#define __NR_faccessat2 439
#endif
#ifndef __NR_process_vm_readv
#if defined(__aarch64__)
#define __NR_process_vm_readv 270
#define __NR_process_vm_writev 271
#elif defined(__x86_64__)
#define __NR_process_vm_readv 310
#define __NR_process_vm_writev 311
#else
#define __NR_process_vm_readv -1
#define __NR_process_vm_writev -1
#endif
#endif
#ifndef __NR_process_vm_writev
#if defined(__aarch64__)
#define __NR_process_vm_writev 271
#elif defined(__x86_64__)
#define __NR_process_vm_writev 311
#else
#define __NR_process_vm_writev -1
#endif
#endif
#ifndef AT_SYMLINK_NOFOLLOW
#define AT_SYMLINK_NOFOLLOW 0x100
#endif
#ifndef AT_SYMLINK_FOLLOW
#define AT_SYMLINK_FOLLOW 0x400
#endif
#ifndef __NR_fchmodat2
#define __NR_fchmodat2 452
#endif
#ifndef __NR_clone3
#define __NR_clone3 435
#endif
#ifndef __NR_openat2
#define __NR_openat2 437
#endif
#ifndef __NR_statfs
#if defined(__aarch64__)
#define __NR_statfs 43
#elif defined(__x86_64__)
#define __NR_statfs 137
#endif
#endif
#ifndef __NR_inotify_add_watch
#if defined(__aarch64__)
#define __NR_inotify_add_watch 27
#elif defined(__x86_64__)
#define __NR_inotify_add_watch 254
#endif
#endif
#ifndef IN_DONT_FOLLOW
#define IN_DONT_FOLLOW 0x02000000
#endif
#ifndef __NR_open_tree
#define __NR_open_tree 428
#endif
#ifndef __NR_io_uring_setup
#define __NR_io_uring_setup 425
#endif
#ifndef __NR_close_range
#define __NR_close_range 436
#endif
#ifndef __NR_pidfd_getfd
#define __NR_pidfd_getfd 438
#endif
#ifndef __NR_io_uring_enter
#define __NR_io_uring_enter 426
#endif
#ifndef __NR_set_robust_list
#if defined(__aarch64__)
#define __NR_set_robust_list 99
#elif defined(__x86_64__)
#define __NR_set_robust_list 273
#endif
#endif
#ifndef __NR_fstatfs
#if defined(__aarch64__)
#define __NR_fstatfs 44
#elif defined(__x86_64__)
#define __NR_fstatfs 138
#endif
#endif
#ifndef __NR_ftruncate
#if defined(__aarch64__)
#define __NR_ftruncate 46
#elif defined(__x86_64__)
#define __NR_ftruncate 77
#endif
#endif
#ifndef __NR_fchmod
#if defined(__aarch64__)
#define __NR_fchmod 52
#elif defined(__x86_64__)
#define __NR_fchmod 91
#endif
#endif
#ifndef __NR_fchown
#if defined(__aarch64__)
#define __NR_fchown 55
#elif defined(__x86_64__)
#define __NR_fchown 93
#endif
#endif
#ifndef __NR_fsetxattr
#if defined(__aarch64__)
#define __NR_fsetxattr 7
#elif defined(__x86_64__)
#define __NR_fsetxattr 190
#endif
#endif
#ifndef __NR_fremovexattr
#if defined(__aarch64__)
#define __NR_fremovexattr 16
#elif defined(__x86_64__)
#define __NR_fremovexattr 199
#endif
#endif
#ifndef __NR_rt_sigsuspend
#if defined(__aarch64__)
#define __NR_rt_sigsuspend 133
#else
#define __NR_rt_sigsuspend 130
#endif
#endif
#ifndef __NR_ppoll
#if defined(__aarch64__)
#define __NR_ppoll 73
#else
#define __NR_ppoll 271
#endif
#endif
#ifndef __NR_pselect6
#if defined(__aarch64__)
#define __NR_pselect6 72
#else
#define __NR_pselect6 270
#endif
#endif
#ifndef __NR_epoll_pwait
#if defined(__aarch64__)
#define __NR_epoll_pwait 22
#else
#define __NR_epoll_pwait 281
#endif
#endif
#ifndef __NR_epoll_pwait2
#define __NR_epoll_pwait2 441
#endif
#ifndef __NR_rt_sigtimedwait
#if defined(__aarch64__)
#define __NR_rt_sigtimedwait 137
#else
#define __NR_rt_sigtimedwait 128
#endif
#endif
#ifndef __NR_recvmmsg
#if defined(__aarch64__)
#define __NR_recvmmsg 243
#else
#define __NR_recvmmsg 299
#endif
#endif
#ifndef __NR_getuid
#if defined(__aarch64__)
#define __NR_getuid 174
#define __NR_geteuid 175
#define __NR_getgid 176
#define __NR_getegid 177
#define __NR_getresuid 148
#define __NR_getresgid 150
#define __NR_setuid 146
#define __NR_setgid 144
#define __NR_setreuid 145
#define __NR_setregid 143
#define __NR_setresuid 147
#define __NR_setresgid 149
#define __NR_setgroups 159
#define __NR_capset 91
#define __NR_sethostname 161
#define __NR_setdomainname 162
#define __NR_chroot 51
#define __NR_getsockopt 209
#define __NR_fstat 80
#elif defined(__x86_64__)
#define __NR_getuid 102
#define __NR_geteuid 107
#define __NR_getgid 104
#define __NR_getegid 108
#define __NR_getresuid 118
#define __NR_getresgid 120
#define __NR_setuid 105
#define __NR_setgid 106
#define __NR_setreuid 113
#define __NR_setregid 114
#define __NR_setresuid 117
#define __NR_setresgid 119
#define __NR_setgroups 116
#define __NR_capset 126
#define __NR_sethostname 170
#define __NR_setdomainname 171
#define __NR_chroot 161
#define __NR_getsockopt 55
#define __NR_fstat 5
#endif
#endif
#ifndef __NR_dup3
#if defined(__aarch64__)
#define __NR_dup3 24
#elif defined(__x86_64__)
#define __NR_dup3 292
#endif
#endif
#ifndef __NR_timer_create
#if defined(__aarch64__)
#define __NR_timer_create 107
#define __NR_timer_delete 111
#define __NR_sigaltstack 132
#else
#define __NR_timer_create 222
#define __NR_timer_delete 226
#define __NR_sigaltstack 131
#endif
#endif
#ifndef CLOSE_RANGE_CLOEXEC
#define CLOSE_RANGE_CLOEXEC (1U << 2)
#endif
#ifndef CLOSE_RANGE_UNSHARE
#define CLOSE_RANGE_UNSHARE (1U << 1)
#endif
#ifndef RESOLVE_NO_SYMLINKS
#define RESOLVE_NO_SYMLINKS 0x04
#endif
#ifndef RESOLVE_BENEATH
#define RESOLVE_BENEATH 0x08
#endif
#ifndef RESOLVE_NO_XDEV
#define RESOLVE_NO_XDEV 0x01
#endif
#ifndef RESOLVE_NO_MAGICLINKS
#define RESOLVE_NO_MAGICLINKS 0x02
#endif
#ifndef RESOLVE_IN_ROOT
#define RESOLVE_IN_ROOT 0x10
#endif
#ifndef RESOLVE_CACHED
#define RESOLVE_CACHED 0x20
#endif
#ifndef __NR_clone
#if defined(__aarch64__)
#define __NR_clone 220
#elif defined(__x86_64__)
#define __NR_clone 56
#endif
#endif
#ifndef CLONE_VFORK
#define CLONE_VFORK 0x00004000
#endif
#ifndef __NR_execveat
#if defined(__aarch64__)
#define __NR_execveat 281
#elif defined(__x86_64__)
#define __NR_execveat 322
#endif
#endif
#ifndef AT_EMPTY_PATH
#define AT_EMPTY_PATH 0x1000
#endif
#ifndef TCFLSH
#define TCFLSH 0x540BUL
#endif
#ifndef TCSBRK
#define TCSBRK 0x5409UL
#endif
#ifndef TCXONC
#define TCXONC 0x540AUL
#endif
#ifndef TIOCINQ
#define TIOCINQ 0x541BUL
#endif
#ifndef TCOOFF
#define TCOOFF 0
#define TCOON 1
#define TCIOFF 2
#define TCION 3
#endif
#ifndef AT_EACCESS
#define AT_EACCESS 0x200
#endif
#ifndef __NR_getrandom
#if defined(__aarch64__)
#define __NR_getrandom 278
#elif defined(__x86_64__)
#define __NR_getrandom 318
#endif
#endif
#ifndef __NR_clock_gettime
#if defined(__aarch64__)
#define __NR_clock_gettime 113
#elif defined(__x86_64__)
#define __NR_clock_gettime 228
#endif
#endif
#ifndef SI_TKILL
#define SI_TKILL (-6)
#endif
#ifndef SYS_SECCOMP
#define SYS_SECCOMP 1
#endif
#ifndef ZD_NR_gettid
#if defined(__aarch64__)
#define ZD_NR_gettid 178
#define ZD_NR_tgkill 131
#define ZD_NR_getdents64 61
#define ZD_NR_exit 93
#define ZD_NR_getpid 172
#else
#define ZD_NR_gettid 186
#define ZD_NR_tgkill 234
#define ZD_NR_getdents64 217
#define ZD_NR_exit 60
#define ZD_NR_getpid 39
#endif
#endif

#ifndef AUDIT_ARCH_AARCH64
#define AUDIT_ARCH_AARCH64 0xC00000B7
#endif
#ifndef AUDIT_ARCH_X86_64
#define AUDIT_ARCH_X86_64 0xC000003E
#endif
#if defined(__aarch64__)
#define ZD_AUDIT_ARCH AUDIT_ARCH_AARCH64
#define ZD_ELF_MACHINE EM_AARCH64
#define ZD_PLATFORM "aarch64"
#else
#define ZD_AUDIT_ARCH AUDIT_ARCH_X86_64
#define ZD_ELF_MACHINE EM_X86_64
#define ZD_PLATFORM "x86_64"
#endif
#ifndef AT_SYMLINK_NOFOLLOW
#define AT_SYMLINK_NOFOLLOW 0x100
#endif
#ifndef AT_FDCWD
#define AT_FDCWD -100
#endif

#define ZD_MAX_PATH 2048
#define ZD_MAX_BINDS 16
#define ZD_MAX_LINKS 40
#define ZD_MAX_PHDR 32
#define ZD_MAX_EXEC_REGIONS 4
#define ZD_MAX_BASE_MAPS 512
#define ZD_MAX_RECLAIM_KEEP 8
#define ZD_ELF_SPAN_MAX (1ULL << 30)
#define ZD_INTERNAL_FD_MIN 2048
#define ZD_MAX_TIMERS 64
#define ZD_MAX_EXEC_VEC 16384
/* Logical per-vector limit: 16382 non-NULL items, matching the historical
 * `i + 2 >= ZD_MAX_EXEC_VEC` check (one NULL terminator plus one spare slot
 * are reserved in the static vector arrays). Shebang expansion consumes
 * slots from the same budget: interp + optional opt + script path. */
#define ZD_MAX_EXEC_ITEMS (ZD_MAX_EXEC_VEC - 2)
#define ZD_EXEC_STR_CAP (512 * 1024)
#define ZD_MAX_SHEBANG_DEPTH 5

/* T35 A vseat guest-side minimal tty/seat bridge (temporary C host bridge).
 * Disabled unless ZD_VSEAT_FD=198 is present in the launcher environment.
 * The bootstrap fd 198 is moved into the internal fd protection domain
 * (>= ZD_INTERNAL_FD_MIN) and removed from the guest fd table by vseat_init(). */
#ifndef TCGETS
#define TCGETS 0x5401u
#endif
#ifndef TCSETS
#define TCSETS 0x5402u
#endif
#ifndef TCSETSW
#define TCSETSW 0x5403u
#endif
#ifndef TCSETSF
#define TCSETSF 0x5404u
#endif
#ifndef TIOCGWINSZ
#define TIOCGWINSZ 0x5413u
#endif
#ifndef TIOCSWINSZ
#define TIOCSWINSZ 0x5414u
#endif
#ifndef TIOCGPGRP
#define TIOCGPGRP 0x540fu
#endif
#ifndef TIOCSPGRP
#define TIOCSPGRP 0x5410u
#endif
#ifndef TIOCSCTTY
#define TIOCSCTTY 0x540eu
#endif
#ifndef TIOCGSID
#define TIOCGSID 0x5429u
#endif
#ifndef TIOCGPTN
#define TIOCGPTN 0x80045430u
#endif
#ifndef TIOCSPTLCK
#define TIOCSPTLCK 0x40045431u
#endif
#ifndef FIONBIO
#define FIONBIO 0x5421u
#endif
#ifndef FIOASYNC
#define FIOASYNC 0x5452u
#endif
#ifndef FIONCLEX
#define FIONCLEX 0x5450u
#endif
#ifndef FIOCLEX
#define FIOCLEX 0x5451u
#endif
#ifndef FIONREAD
#define FIONREAD 0x541bu
#endif
#ifndef TIOCINQ
#define TIOCINQ 0x541bu
#endif
#ifndef F_DUPFD_CLOEXEC
#define F_DUPFD_CLOEXEC 1030
#endif
#ifndef STATX_BASIC_STATS
#define STATX_BASIC_STATS 0x7ffu
#endif

struct zd_vseat_termios {
    uint32_t iflag;
    uint32_t oflag;
    uint32_t cflag;
    uint32_t lflag;
    uint8_t line;
    uint8_t cc[19];
};
struct zd_vseat_winsize {
    uint16_t ws_row;
    uint16_t ws_col;
    uint16_t ws_xpixel;
    uint16_t ws_ypixel;
};
struct zd_vseat_statx_ts {
    int64_t tv_sec;
    uint32_t tv_nsec;
    int32_t __pad;
};
struct zd_vseat_statx {
    uint32_t stx_mask;
    uint32_t stx_blksize;
    uint64_t stx_attributes;
    uint32_t stx_nlink;
    uint32_t stx_uid;
    uint32_t stx_gid;
    uint16_t stx_mode;
    uint16_t __spare0;
    uint64_t stx_ino;
    uint64_t stx_size;
    uint64_t stx_blocks;
    uint64_t stx_attributes_mask;
    struct zd_vseat_statx_ts stx_atime;
    struct zd_vseat_statx_ts stx_btime;
    struct zd_vseat_statx_ts stx_ctime;
    struct zd_vseat_statx_ts stx_mtime;
    uint32_t stx_rdev_major;
    uint32_t stx_rdev_minor;
    uint32_t stx_dev_major;
    uint32_t stx_dev_minor;
    uint64_t stx_mnt_id;
    uint32_t stx_dio_mem_align;
    uint32_t stx_dio_offset_align;
    uint64_t __spare3[12];
};
_Static_assert(sizeof(struct zd_vseat_termios) == ZD_VSEAT_TERMIOS_SIZE,
               "zd_vseat termios ABI");
_Static_assert(sizeof(struct zd_vseat_winsize) == ZD_VSEAT_WINSIZE_SIZE,
               "zd_vseat winsize ABI");
_Static_assert(sizeof(struct zd_vseat_statx) == 256, "zd_vseat statx ABI");
#if defined(__aarch64__)
_Static_assert(sizeof(struct stat) == 128, "zd_vseat arm64 stat ABI");
#endif

struct zd_vseat_state {
    int configured;
    int active;
    int failed;
    int have_stream_id;
    int seat_fd; /* internal fd >= ZD_INTERNAL_FD_MIN; bootstrap fd 198 is closed */
    dev_t stream_dev;
    ino_t stream_ino;
    unsigned char *map;
};
static struct zd_vseat_state g_vseat = { .seat_fd = -1 };

static int g_timer_ids[ZD_MAX_TIMERS];
static int g_ntimers;
struct zd_guest_sigaction {
    uintptr_t handler;
    unsigned long flags;
    uintptr_t restorer;
    unsigned long mask;
};
static struct zd_guest_sigaction g_guest_sigacts[65];

struct exec_region {
    uint64_t addr;
    uint64_t len;
};

extern long zdsv_gate_start(long nr, long a0, long a1, long a2, long a3, long a4, long a5);
extern char zdsv_gate_end_sym[];
#if defined(__aarch64__)
extern void zdsv_gate_sigreturn(uintptr_t frame_sp) __attribute__((noreturn));
#endif

#if defined(__aarch64__)
__asm__(
    ".text\n"
    ".hidden zdsv_gate_start\n"
    ".global zdsv_gate_start\n"
    ".type zdsv_gate_start, %function\n"
    "zdsv_gate_start:\n"
    "mov x8, x0\n"
    "mov x0, x1\n"
    "mov x1, x2\n"
    "mov x2, x3\n"
    "mov x3, x4\n"
    "mov x4, x5\n"
    "mov x5, x6\n"
    "svc #0\n"
    "ret\n"
    ".hidden zdsv_gate_sigreturn\n"
    ".global zdsv_gate_sigreturn\n"
    ".type zdsv_gate_sigreturn, %function\n"
    "zdsv_gate_sigreturn:\n"
    "mov sp, x0\n"
    "mov x0, #139\n"            /* __NR_rt_sigreturn on aarch64 */
    "b zdsv_gate_start\n"
    ".global zdsv_gate_end_sym\n"
    "zdsv_gate_end_sym:\n"
    ".size zdsv_gate_start, .-zdsv_gate_start\n");
#else
__asm__(
    ".text\n"
    ".hidden zdsv_gate_start\n"
    ".global zdsv_gate_start\n"
    ".type zdsv_gate_start, @function\n"
    "zdsv_gate_start:\n"
    "movq %rdi, %rax\n"
    "movq %rsi, %rdi\n"
    "movq %rdx, %rsi\n"
    "movq %rcx, %rdx\n"
    "movq %r8, %r10\n"
    "movq %r9, %r8\n"
    "movq 8(%rsp), %r9\n"
    "syscall\n"
    "ret\n"
    ".global zdsv_gate_end_sym\n"
    "zdsv_gate_end_sym:\n"
    ".size zdsv_gate_start, .-zdsv_gate_start\n");
#endif

#define ZD_BIND_NORMAL 0
#define ZD_BIND_PROC 1
#define ZD_BIND_SYS 2

struct bind_ent {
    char guest[128];
    char host[512];
    int fd;
    int kind;
};

static int g_rootfd = -1;
static struct bind_ent g_binds[ZD_MAX_BINDS];
static int g_nbinds;
static int g_filter_ready;
// Opt-in fake-root virtual identity (ZD_SV_FAKE_ROOT=1). Disabled by default:
// when zero, no identity syscall is added to the seccomp trap table and all
// existing behavior remains unchanged. When enabled, observable identity
// calls match production zd_proot -0 semantics (static virtual root identity,
// not a dynamic Linux UID/GID state machine).
static int g_fake_root;
// vfork-child -> parent exec completion channel (MAP_SHARED anon page)
static volatile int *g_exec_notify_page;
static int g_exec_notify_active;
static int g_spawn_child;
// Regions mapped for the current in-process guest image (main + interpreter)
// and its guest stack; the next exec unmaps old images immediately and defers
// old stack unmap to zdsv_exec_trampoline (which runs on the new stack).
static struct exec_region g_exec_regions[ZD_MAX_EXEC_REGIONS];
static int g_exec_nregions;
static struct exec_region g_exec_stack_region;
static uint64_t g_pending_stack_addr;
static uint64_t g_pending_stack_len;
// Host/launcher mapping snapshot captured before the first guest image and
// refreshed just before the first in-process exec. Anonymous mappings outside
// this baseline (plus the active exec keep-set) are guest allocations left by
// the previous image and can be reclaimed at the next exec.
static struct exec_region g_base_maps[ZD_MAX_BASE_MAPS];
static int g_nbase_maps;
static int g_base_maps_ready;
static int g_base_maps_overflow;
static uint64_t g_base_brk;
static int g_base_brk_valid;
static struct exec_region g_reclaim_keep[ZD_MAX_RECLAIM_KEEP];
static int g_reclaim_nkeep;
// Packed (tgid << 32) | owner_tid while an exec is killing sibling threads.
// The tgid is part of the identity so a fork child that inherited this word
// can never mistake a thread-directed SIGSYS sent in the child (or in another
// process) for the parent's exec termination request.
static volatile uint64_t g_exec_kill_owner;
// One in-process exec at a time. Held across argument snapshot, sibling
// termination, mapping and image switch; a sibling waiting for the lock stays
// interruptible by our internal termination signal and exits with SYS_exit.
// After fork the child inherits a nonzero owner whose tid does not exist in
// its own task table; exec_lock_acquire verifies owner liveness in
// /proc/self/task and takes over via CAS instead of spinning forever.
static volatile int g_exec_lock_owner;
static int task_is_zombie(int tid);
static int exec_lock_acquire(void);
static void exec_lock_release(void);
static void exec_lock_reset_after_exec(void);
// Snapshot of guest argv/envp strings taken before the old guest image is
// unmapped. Some shells (e.g. dash's exec builtin) keep argv strings in heap
// memory that lives inside the old main image, so reading them after munmap
// faults. Serialized by the process-wide exec lock; the arrays are sized to
// the same large compatibility ceiling as Linux argv/envp (no 128-entry cap).
static char g_exec_arg_buf[ZD_EXEC_STR_CAP];
static char g_exec_user_buf[ZD_EXEC_STR_CAP];
static char *g_exec_user_argv[ZD_MAX_EXEC_VEC];
static char *g_exec_user_envp[ZD_MAX_EXEC_VEC];
static const char *g_exec_argv_copy[ZD_MAX_EXEC_VEC];
static const char *g_exec_env_copy[ZD_MAX_EXEC_VEC];
static uint64_t g_exec_new_argv[ZD_MAX_EXEC_VEC];
static uint64_t g_exec_new_env[ZD_MAX_EXEC_VEC];
static char *g_exec_shebang_argv[ZD_MAX_SHEBANG_DEPTH + 1][ZD_MAX_EXEC_VEC];
static char g_root_host[512];
static void sigsys_handler(int sig, siginfo_t *info, void *uctx);
static int zgettid(void);
static int fd_to_host_path(int fd, char *out, size_t cap);
static int cwd_to_guest_base(char *out, size_t cap);
static int proc_parse_fd_digits(const char *s, size_t n, int *out_fd);
static int proc_virtual_link_target_at(int dirfd, const char *comp,
                                       char *out, size_t cap, int *out_err);
// Logical guest cwd, used as a fallback when the host getcwd syscall is
// trapped by an outer (e.g. Android app) seccomp filter and returns -ENOSYS.
static char g_guest_cwd[ZD_MAX_PATH] = "/";
// Guest-visible executable path for /proc/self/exe, /proc/thread-self/exe,
// /proc/<own-pid>/exe and /proc/self/fd/exe. Populated from the resolved guest
// path on every successful execve and never from the host launcher/loader path.
static char g_guest_exe[ZD_MAX_PATH];
// Exec-path capture scratch kept in BSS so the vfork/posix_spawn emulation
// child does not add large stack frames to do_execve_fd()/resolve_abs_ex().
// zd_sv serializes in-process exec, so a single pending slot is sufficient.
static char g_exec_exe_host[ZD_MAX_PATH];
static char g_exec_exe_guest[ZD_MAX_PATH];

// Opt-in prototype statistics (ZD_SV_STATS=1). Disabled by default so normal
// paths carry only a predictable branch; counters are best-effort under
// concurrent traps. Emitted on exit_group so no production file is touched.
struct zd_stats {
    uint64_t traps;
    uint64_t resolve_calls;
    uint64_t resolve_steps;
    uint64_t symlinks;
    uint64_t fd_lookups;
    uint64_t policy_checks;
    uint64_t exec_calls;
    uint64_t vfork_emul;
    uint64_t clone3_enosys;
    uint64_t nr_counts[512];
};
static int g_stats_enabled;
static int g_stats_pid;
static struct zd_stats g_stats;

// Values captured before seccomp is installed, used to build a kernel-like
// auxv / stack for in-process execve.
static uint64_t g_pagesz = 4096;
static uint64_t g_hwcap;
static uint64_t g_hwcap2;
static uint64_t g_clktck;
static uint64_t g_sysinfo_ehdr;
static uint64_t g_uid, g_euid, g_gid, g_egid;
static unsigned char g_random[16];

extern void zdsv_jump_raw(uint64_t entry, uint64_t sp);
#if defined(__aarch64__)
__asm__(
    ".text\n"
    ".hidden zdsv_jump_raw\n"
    ".global zdsv_jump_raw\n"
    ".type zdsv_jump_raw, %function\n"
    "zdsv_jump_raw:\n"
    "mov x16, x0\n"
    "mov sp, x1\n"
    "mov x0, xzr\n"
    "mov x1, xzr\n"
    "mov x2, xzr\n"
    "mov x3, xzr\n"
    "mov x4, xzr\n"
    "mov x5, xzr\n"
    "mov x6, xzr\n"
    "mov x7, xzr\n"
    "mov x8, xzr\n"
    "mov x9, xzr\n"
    "mov x10, xzr\n"
    "mov x11, xzr\n"
    "mov x12, xzr\n"
    "mov x13, xzr\n"
    "mov x14, xzr\n"
    "mov x15, xzr\n"
    "mov x17, xzr\n"
    "mov x18, xzr\n"
    "mov x19, xzr\n"
    "mov x20, xzr\n"
    "mov x21, xzr\n"
    "mov x22, xzr\n"
    "mov x23, xzr\n"
    "mov x24, xzr\n"
    "mov x25, xzr\n"
    "mov x26, xzr\n"
    "mov x27, xzr\n"
    "mov x28, xzr\n"
    "mov x29, xzr\n"
    "mov x30, xzr\n"
    "br x16\n"
    ".size zdsv_jump_raw, .-zdsv_jump_raw\n");
#else
__asm__(
    ".text\n"
    ".hidden zdsv_jump_raw\n"
    ".global zdsv_jump_raw\n"
    ".type zdsv_jump_raw, @function\n"
    "zdsv_jump_raw:\n"
    "movq %rdi, %rax\n"
    "movq %rsi, %rsp\n"
    "xorq %rbx, %rbx\n"
    "xorq %rbp, %rbp\n"
    "xorq %rcx, %rcx\n"
    "xorq %rdx, %rdx\n"
    "xorq %rdi, %rdi\n"
    "xorq %rsi, %rsi\n"
    "xorq %r8, %r8\n"
    "xorq %r9, %r9\n"
    "xorq %r10, %r10\n"
    "xorq %r11, %r11\n"
    "xorq %r12, %r12\n"
    "xorq %r13, %r13\n"
    "xorq %r14, %r14\n"
    "xorq %r15, %r15\n"
    "jmp *%rax\n"
    ".size zdsv_jump_raw, .-zdsv_jump_raw\n");
#endif

#if defined(__x86_64__)
__attribute__((used, visibility("hidden"))) volatile uint64_t zdsv_tramp_entry;
#endif
extern void zdsv_exec_trampoline(void);
#if defined(__aarch64__)
__asm__(
    ".text\n"
    ".hidden zdsv_exec_trampoline\n"
    ".global zdsv_exec_trampoline\n"
    ".type zdsv_exec_trampoline, %function\n"
    "zdsv_exec_trampoline:\n"
    "cbz x19, 1f\n"
    "mov x0, x19\n"
    "mov x1, x20\n"
    "mov x8, #215\n"
    "svc #0\n"
    "1:\n"
    "mov x16, x21\n"
    "mov x0, xzr\n"
    "mov x1, xzr\n"
    "mov x2, xzr\n"
    "mov x3, xzr\n"
    "mov x4, xzr\n"
    "mov x5, xzr\n"
    "mov x6, xzr\n"
    "mov x7, xzr\n"
    "mov x8, xzr\n"
    "mov x9, xzr\n"
    "mov x10, xzr\n"
    "mov x11, xzr\n"
    "mov x12, xzr\n"
    "mov x13, xzr\n"
    "mov x14, xzr\n"
    "mov x15, xzr\n"
    "mov x17, xzr\n"
    "mov x18, xzr\n"
    "mov x19, xzr\n"
    "mov x20, xzr\n"
    "mov x21, xzr\n"
    "mov x22, xzr\n"
    "mov x23, xzr\n"
    "mov x24, xzr\n"
    "mov x25, xzr\n"
    "mov x26, xzr\n"
    "mov x27, xzr\n"
    "mov x28, xzr\n"
    "mov x29, xzr\n"
    "mov x30, xzr\n"
    "br x16\n"
    ".size zdsv_exec_trampoline, .-zdsv_exec_trampoline\n");
#else
__asm__(
    ".text\n"
    ".hidden zdsv_exec_trampoline\n"
    ".global zdsv_exec_trampoline\n"
    ".type zdsv_exec_trampoline, @function\n"
    "zdsv_exec_trampoline:\n"
    "testq %r12, %r12\n"
    "jz 1f\n"
    "movq %r12, %rdi\n"
    "movq %r13, %rsi\n"
    "movq $11, %rax\n"
    "syscall\n"
    "1:\n"
    "movq %r14, zdsv_tramp_entry(%rip)\n"
    "xorq %rax, %rax\n"
    "xorq %rbx, %rbx\n"
    "xorq %rcx, %rcx\n"
    "xorq %rdx, %rdx\n"
    "xorq %rsi, %rsi\n"
    "xorq %rdi, %rdi\n"
    "xorq %rbp, %rbp\n"
    "xorq %r8, %r8\n"
    "xorq %r9, %r9\n"
    "xorq %r10, %r10\n"
    "xorq %r11, %r11\n"
    "xorq %r12, %r12\n"
    "xorq %r13, %r13\n"
    "xorq %r14, %r14\n"
    "xorq %r15, %r15\n"
    "jmp *zdsv_tramp_entry(%rip)\n"
    ".size zdsv_exec_trampoline, .-zdsv_exec_trampoline\n");
#endif
static inline long gate6(long nr, long a0, long a1, long a2, long a3, long a4, long a5)
{
    return zdsv_gate_start(nr, a0, a1, a2, a3, a4, a5);
}

static inline long gate5(long nr, long a0, long a1, long a2, long a3)
{
    return zdsv_gate_start(nr, a0, a1, a2, a3, 0, 0);
}
static size_t zslen(const char *s)
{
    size_t n = 0;
    while (s && s[n]) n++;
    return n;
}

static int zscmp(const char *a, const char *b)
{
    while (*a && *a == *b) { a++; b++; }
    return (unsigned char)*a - (unsigned char)*b;
}

static int zsncmp(const char *a, const char *b, size_t n)
{
    for (size_t i = 0; i < n; i++) {
        unsigned char ca = (unsigned char)a[i], cb = (unsigned char)b[i];
        if (ca != cb) return (int)ca - (int)cb;
        if (ca == 0) return 0;
    }
    return 0;
}

static int zscpy(char *dst, size_t cap, const char *src)
{
    size_t i = 0;
    if (!cap) return -1;
    while (src[i] && i + 1 < cap) {
        dst[i] = src[i];
        i++;
    }
    dst[i] = 0;
    return src[i] ? -1 : 0;
}

static int zscat(char *dst, size_t cap, const char *src)
{
    size_t n = zslen(dst);
    if (n >= cap) return -1;
    return zscpy(dst + n, cap - n, src);
}

static void zmemcpy(void *dst, const void *src, size_t n);

// Lexically normalize an absolute path ("." and ".." collapsed, no trailing
// slash except root). Used only for the logical guest cwd fallback.
static int zlex_norm(const char *in, char *out, size_t outsz)
{
    if (!in || in[0] != '/' || outsz < 2) return -1;
    size_t o = 1;
    out[0] = '/';
    const char *p = in;
    while (*p) {
        while (*p == '/') p++;
        if (!*p) break;
        const char *s = p;
        while (*p && *p != '/') p++;
        size_t len = (size_t)(p - s);
        if (len == 1 && s[0] == '.') continue;
        if (len == 2 && s[0] == '.' && s[1] == '.') {
            if (o > 1) {
                o--;
                while (o > 1 && out[o - 1] != '/') o--;
                if (o > 1) o--;
            }
            continue;
        }
        if (o > 1) {
            if (o + 1 >= outsz) return -1;
            out[o++] = '/';
        }
        if (o + len >= outsz) return -1;
        zmemcpy(out + o, s, len);
        o += len;
    }
    out[o] = 0;
    return 0;
}

// Trim leading slashes; return pointer to first non-slash char.
static const char *skip_slashes(const char *p)
{
    while (*p == '/') p++;
    return p;
}

static int zfd_alive(int fd)
{
    if (fd < 0) return 0;
    long r = gate6(__NR_fcntl, fd, F_GETFD, 0, 0, 0, 0);
    return r >= 0;
}

static int zfd_is_socket(int fd)
{
    if (fd < 0 || !zfd_alive(fd)) return 0;
    long fl = gate6(__NR_fcntl, fd, F_GETFL, 0, 0, 0, 0);
    if (fl < 0) return 0;
#ifdef O_PATH
    if ((fl & O_PATH) != 0) return 0; // O_PATH fd has no socket f_op
#endif
    struct stat st;
    long fr = gate6(__NR_fstat, fd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    return fr == 0 && S_ISSOCK(st.st_mode);
}

static int is_internal_fd(int fd)
{
    if (fd < 0) return 0;
    if (fd == g_rootfd) return 1;
    if (g_vseat.seat_fd >= 0 && fd == g_vseat.seat_fd) return 1;
    for (int i = 0; i < g_nbinds; i++) {
        if (fd == g_binds[i].fd) return 1;
    }
    return 0;
}

/* T35 A: guest fd is the vseat seat stream (0/1/2 socket or a dup of it).
 * Identity is the socket dev/ino recorded once at vseat_init(); this survives
 * dup/open(/dev/tty) and does not depend on the descriptor number. */
#ifdef ZD_VSEAT_RUST
#define vseat_fd_is_seat vseat_fd_is_seat_oracle_c
#endif
static int vseat_fd_is_seat(int fd)
{
    if (!g_vseat.configured || !g_vseat.have_stream_id) return 0;
    if (fd < 0 || is_internal_fd(fd)) return 0;
    struct stat st;
    long fr = gate6(__NR_fstat, fd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    return fr == 0 && S_ISSOCK(st.st_mode) &&
           st.st_dev == g_vseat.stream_dev && st.st_ino == g_vseat.stream_ino;
}
#ifdef ZD_VSEAT_RUST
#undef vseat_fd_is_seat
/* M4.5：vseat_fd_is_seat 迁到 Rust（zd_sv::vseat::fd_is_seat）；同名分发转调 zd_rs_*。 */
static int vseat_fd_is_seat(int fd)
{
    return zd_rs_vseat_fd_is_seat(fd);
}
#endif /* ZD_VSEAT_RUST */

static int zclaim_internal_fd_raw(long fd)
{
    if (fd < 0) return (int)fd;
    if (fd >= ZD_INTERNAL_FD_MIN) return (int)fd;
    long nf = gate6(__NR_fcntl, fd, F_DUPFD_CLOEXEC, ZD_INTERNAL_FD_MIN, 0, 0, 0);
    if (nf < 0) {
        gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return -1;
    }
    gate6(__NR_close, fd, 0, 0, 0, 0, 0);
    return (int)nf;
}

static void ensure_rootfd(void)
{
    if (g_rootfd >= 0 && zfd_alive(g_rootfd)) return;
    long nf = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)g_root_host,
                    O_PATH | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (nf >= 0) g_rootfd = zclaim_internal_fd_raw(nf);
}

static void ensure_bindfd(struct bind_ent *b)
{
    if (!b) return;
    if (b->fd >= 0 && zfd_alive(b->fd)) return;
    long nf = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)b->host,
                    O_PATH | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (nf >= 0) b->fd = zclaim_internal_fd_raw(nf);
}

static int match_bind(const char *path, const struct bind_ent **out, size_t *out_skip)
{
    // Select the most specific (longest guest prefix) bind so a nested bind
    // such as /dev/shm=... overrides /dev=... regardless of env order.
    int best = -1;
    size_t best_len = 0;
    for (int i = 0; i < g_nbinds; i++) {
        size_t n = zslen(g_binds[i].guest);
        if (n == 0 || n <= best_len) continue;
        if (zsncmp(path, g_binds[i].guest, n) == 0 &&
            (path[n] == 0 || path[n] == '/')) {
            best = i;
            best_len = n;
        }
    }
    if (best < 0) return -1;
    ensure_bindfd(&g_binds[best]);
    if (g_binds[best].fd < 0) return -1;
    *out = &g_binds[best];
    *out_skip = best_len;
    return 0;
}

static int fd_to_host_path(int fd, char *out, size_t cap);
static int proc_fd_target_to_guest(const char *raw, char *out, size_t cap,
                                   int *out_is_path, int *out_deleted);
static int proc_fd_dir_comp_is_magic(const struct bind_ent *b, int dirfd,
                                     const char *comp, int *out_fd);
static int proc_fd_guest_path_parse(const char *abs, int *out_fd);

static int zgetpid(void)
{
    return (int)gate6(__NR_getpid, 0, 0, 0, 0, 0, 0);
}

static char *zd_stats_append_str(char *p, char *end, const char *s)
{
    while (s && *s && p < end) *p++ = *s++;
    return p;
}

static char *zd_stats_append_u64(char *p, char *end, uint64_t v)
{
    char tmp[24];
    int n = 0;
    if (v == 0) tmp[n++] = '0';
    while (v > 0 && n < (int)sizeof(tmp)) {
        tmp[n++] = (char)('0' + (v % 10));
        v /= 10;
    }
    while (n > 0 && p < end) *p++ = tmp[--n];
    return p;
}

static char *zd_stats_field(char *p, char *end, const char *name, uint64_t v)
{
    if (p < end) *p++ = ' ';
    p = zd_stats_append_str(p, end, name);
    if (p < end) *p++ = '=';
    return zd_stats_append_u64(p, end, v);
}

static void stats_emit(void)
{
    if (!g_stats_enabled) return;
    // Forked children inherit the counters but should not spam stderr during
    // exec-heavy workloads; only the original process emits its snapshot.
    if (zgetpid() != g_stats_pid) return;
    char buf[1536];
    char *p = buf;
    char *end = buf + sizeof(buf) - 2;
    p = zd_stats_append_str(p, end, "ZD_SV_STATS");
    p = zd_stats_field(p, end, "pid", (uint64_t)zgetpid());
    p = zd_stats_field(p, end, "traps", g_stats.traps);
    p = zd_stats_field(p, end, "resolve", g_stats.resolve_calls);
    p = zd_stats_field(p, end, "steps", g_stats.resolve_steps);
    p = zd_stats_field(p, end, "symlinks", g_stats.symlinks);
    p = zd_stats_field(p, end, "fdlookup", g_stats.fd_lookups);
    p = zd_stats_field(p, end, "polchk", g_stats.policy_checks);
    p = zd_stats_field(p, end, "exec", g_stats.exec_calls);
    p = zd_stats_field(p, end, "vfork", g_stats.vfork_emul);
    p = zd_stats_field(p, end, "clone3", g_stats.clone3_enosys);
    static const struct { const char *name; int nr; } named[] = {
        { "openat", __NR_openat }, { "newfstatat", __NR_newfstatat },
        { "readlinkat", __NR_readlinkat }, { "statx", __NR_statx },
        { "faccessat", __NR_faccessat }, { "faccessat2", __NR_faccessat2 },
        { "openat2", __NR_openat2 }, { "statfs", __NR_statfs },
        { "chdir", __NR_chdir }, { "fchdir", __NR_fchdir },
        { "getcwd", __NR_getcwd }, { "execve", __NR_execve },
        { "execveat", __NR_execveat }, { "clone", __NR_clone },
        { "clone3", __NR_clone3 }, { "rt_sigaction", __NR_rt_sigaction },
        { "rt_sigprocmask", __NR_rt_sigprocmask },
        { "unlinkat", __NR_unlinkat }, { "mkdirat", __NR_mkdirat },
        { "renameat", __NR_renameat }, { "renameat2", __NR_renameat2 },
        { "linkat", __NR_linkat }, { "sendto", __NR_sendto },
        { "sendmsg", __NR_sendmsg }, { "sendmmsg", __NR_sendmmsg },
        { "recvfrom", __NR_recvfrom }, { "recvmsg", __NR_recvmsg },
        { "accept", __NR_accept }, { "accept4", __NR_accept4 },
        { "open_tree", __NR_open_tree }, { "io_uring_setup", __NR_io_uring_setup },
    };
    for (unsigned i = 0; i < sizeof(named) / sizeof(named[0]); i++) {
        int nr = named[i].nr;
        uint64_t v = (nr >= 0 && nr < (int)(sizeof(g_stats.nr_counts) /
                                             sizeof(g_stats.nr_counts[0])))
                         ? g_stats.nr_counts[nr] : 0;
        p = zd_stats_field(p, end, named[i].name, v);
    }
    *p++ = '\n';
    size_t left = (size_t)(p - buf);
    const char *wp = buf;
    while (left > 0) {
        long n = gate6(__NR_write, 2, (long)(uintptr_t)wp, (long)left, 0, 0, 0);
        if (n <= 0) break;
        wp += n;
        left -= (size_t)n;
    }
}

static int policy_comp_eq(const char *s, size_t n, const char *lit)
{
    size_t ll = zslen(lit);
    return n == ll && zsncmp(s, lit, ll) == 0;
}

static int proc_self_subpath_allowed(const char *sub)
{
    if (!sub || !*sub) return 1;
    const char *p = sub;
    while (*p == '/') p++;
    if (!*p) return 1;
    const char *e = p;
    while (*e && *e != '/') e++;
    size_t n = (size_t)(e - p);
    const char *rest = e;
    if (policy_comp_eq(p, n, "status") || policy_comp_eq(p, n, "maps") ||
        policy_comp_eq(p, n, "comm") ||
        policy_comp_eq(p, n, "root") || policy_comp_eq(p, n, "exe") ||
        policy_comp_eq(p, n, "cwd")) {
        return *rest == 0;
    }
    if (policy_comp_eq(p, n, "task")) {
        if (*rest == 0) return 1;
        if (*rest != '/') return 0;
        const char *t = rest + 1;
        const char *te = t;
        while (*te >= '0' && *te <= '9') te++;
        int tid = 0;
        if (te == t || *te != '/' ||
            !proc_parse_fd_digits(t, (size_t)(te - t), &tid) ||
            tid != zgettid()) {
            return 0;
        }
        const char *leaf = te + 1;
        return zscmp(leaf, "exe") == 0 || zscmp(leaf, "cwd") == 0 ||
               zscmp(leaf, "root") == 0;
    }
    if (policy_comp_eq(p, n, "fd")) {
        if (*rest == 0) return 1;
        if (*rest != '/') return 0;
        const char *q = rest + 1;
        if (!*q) return 0;
        // /dev/fd/exe resolves through /proc/self/fd/exe to the same virtual
        // guest executable link handled by proc_virtual_link_target_at().
        if (zscmp(q, "exe") == 0) return 1;
        for (const char *t = q; *t; t++) {
            if (*t < '0' || *t > '9') return 0;
        }
        return 1;
    }
    return 0;
}

static int proc_suffix_allowed(const char *suf)
{
    if (!suf || suf[0] != '/') return 0;
    // Never expose zd_sv's own directory fds through /proc/self/fd/<n>.
    {
        const char *q = suf;
        while (*q) {
            while (*q == '/') q++;
            const char *cs = q;
            while (*q && *q != '/') q++;
            size_t cl = (size_t)(q - cs);
            if (policy_comp_eq(cs, cl, "fd")) {
                while (*q == '/') q++;
                int fdn = 0, digits = 0;
                while (*q >= '0' && *q <= '9') {
                    if (++digits > 9) return 0;
                    fdn = fdn * 10 + (*q - '0');
                    q++;
                }
                if (digits && *q == 0 && is_internal_fd(fdn)) return 0;
                break;
            }
        }
    }
    const char *p = suf + 1;
    if (!*p) return 0;
    const char *slash = p;
    while (*slash && *slash != '/') slash++;
    size_t c1 = (size_t)(slash - p);
    const char *rest = slash;
    if (policy_comp_eq(p, c1, "self") || policy_comp_eq(p, c1, "thread-self")) {
        if (*rest == 0) return 1;
        return proc_self_subpath_allowed(rest + 1);
    }
    static const char *static_files[] = {
        "cpuinfo", "meminfo", "stat", "loadavg",
    };
    if (*rest == 0) {
        for (unsigned i = 0; i < sizeof(static_files) / sizeof(static_files[0]); i++) {
            if (policy_comp_eq(p, c1, static_files[i])) return 1;
        }
    }
    int pid = 0, digits = 0;
    for (size_t i = 0; i < c1; i++) {
        if (p[i] < '0' || p[i] > '9') return 0;
        if (++digits > 9) return 0;
        pid = pid * 10 + (p[i] - '0');
    }
    if (digits == 0 || pid != zgetpid()) return 0;
    if (*rest == 0) return 1;
    if (*rest != '/') return 0;
    return proc_self_subpath_allowed(rest + 1);
}

static int sys_suffix_allowed(const char *suf)
{
    static const char *allowed[] = {
        "/devices/system/cpu/online",
        "/devices/system/cpu/present",
        "/devices/system/cpu/possible",
    };
    if (!suf) return 0;
    for (unsigned i = 0; i < sizeof(allowed) / sizeof(allowed[0]); i++) {
        if (zscmp(suf, allowed[i]) == 0) return 1;
    }
    return 0;
}

// Enforce the /proc and /sys exposure policy on a resolved target. Returns 0
// when allowed (and marks the resolution read-only for protected binds), or
// -ENOENT when hidden; fail closed if the host path cannot be derived.
static int policy_check_resolved(const struct bind_ent *b, int dirfd,
                                 const char *name, int *out_ro)
{
    if (!b || b->kind == ZD_BIND_NORMAL) return 0;
    if (g_stats_enabled) g_stats.policy_checks++;
    char dir[1024];
    if (fd_to_host_path(dirfd, dir, sizeof(dir)) != 0) return -ENOENT;
    size_t dl = zslen(dir);
    while (dl > 1 && dir[dl - 1] == '/') dir[--dl] = 0;
    char host[2048];
    int dot = (!name || !name[0] || zscmp(name, ".") == 0);
    if (!dot) {
        size_t nl = zslen(name);
        if (dl + 1 + nl + 1 > sizeof(host)) return -ENOENT;
        zmemcpy(host, dir, dl);
        host[dl] = '/';
        zmemcpy(host + dl + 1, name, nl + 1);
    } else {
        if (dl + 1 > sizeof(host)) return -ENOENT;
        zmemcpy(host, dir, dl);
        host[dl] = 0;
    }
    size_t bh = zslen(b->host);
    while (bh > 1 && b->host[bh - 1] == '/') bh--;
    if (bh == 0 || zslen(host) < bh || zsncmp(host, b->host, bh) != 0) {
        return -ENOENT;
    }
    if (host[bh] != 0 && host[bh] != '/') return -ENOENT;
    const char *suf = host + bh;
    int ok = (b->kind == ZD_BIND_PROC) ? proc_suffix_allowed(suf)
                                       : sys_suffix_allowed(suf);
    if (!ok) return -ENOENT;
    if (out_ro) *out_ro = 1;
    return 0;
}

static int open_flags_need_write(int flags)
{
    if ((flags & O_ACCMODE) != O_RDONLY) return 1;
    if (flags & (O_CREAT | O_TRUNC | O_APPEND)) return 1;
#ifdef O_TMPFILE
    if ((flags & O_TMPFILE) == O_TMPFILE) return 1;
#endif
    return 0;
}

static int policy_guest_path_protected(const char *gp)
{
    if (!gp) return 0;
    if (zsncmp(gp, "/proc", 5) == 0 && (gp[5] == 0 || gp[5] == '/')) return 1;
    if (zsncmp(gp, "/sys", 4) == 0 && (gp[4] == 0 || gp[4] == '/')) return 1;
    return 0;
}


#ifdef ZD_RESOLVE_RUST
/* M3 resolve Rust 桥：oracle C 区（本文件 1395-2631 原代码原样保留）逐函数改名为
 * <name>_oracle_c 保留编译作为 oracle 参照；调用点改经紧随本区之后定义的同名
 * 分发函数进入 Rust（zd_rs_*，见 zd_resolve_bridge.h / rust/zd_sv/src/resolve.rs）。
 * 未定义 ZD_RESOLVE_RUST 时（C oracle 构建）本段不生效，zd_sv.c 原样即 oracle。 */
#define resolve_abs_ex resolve_abs_ex_oracle_c
#define resolve_abs resolve_abs_oracle_c
#define fd_to_host_path fd_to_host_path_oracle_c
#define fd_proc_path fd_proc_path_oracle_c
#define resolution_proc_path resolution_proc_path_oracle_c
#define open_pinned_final open_pinned_final_oracle_c
#define open_final_atomic open_final_atomic_oracle_c
#define final_is_symlink_at final_is_symlink_at_oracle_c
#define fd_is_memfd fd_is_memfd_oracle_c
#define host_path_to_guest host_path_to_guest_oracle_c
#define capture_exec_guest_path capture_exec_guest_path_oracle_c
#define fd_to_guest_path fd_to_guest_path_oracle_c
#define proc_comp_is proc_comp_is_oracle_c
#define proc_parse_fd_digits proc_parse_fd_digits_oracle_c
#define proc_fd_target_to_guest proc_fd_target_to_guest_oracle_c
#define proc_fd_guest_path_parse proc_fd_guest_path_parse_oracle_c
#define proc_lex_trim_dots proc_lex_trim_dots_oracle_c
#define proc_fd_readlink_view proc_fd_readlink_view_oracle_c
#define proc_fd_dir_path_comp_is_magic proc_fd_dir_path_comp_is_magic_oracle_c
#define proc_fd_dir_comp_is_magic proc_fd_dir_comp_is_magic_oracle_c
#define proc_virtual_link_target_at proc_virtual_link_target_at_oracle_c
#define proc_virtual_readlink_try proc_virtual_readlink_try_oracle_c
#define cwd_to_guest_base cwd_to_guest_base_oracle_c
#define guest_abs_for_at guest_abs_for_at_oracle_c
#define resolve_at_ex_flags_xdev resolve_at_ex_flags_xdev_oracle_c
#define resolve_at_ex_flags resolve_at_ex_flags_oracle_c
#define resolve_at_ex resolve_at_ex_oracle_c
#define resolve_at resolve_at_oracle_c
#define guest_base_for_dirfd guest_base_for_dirfd_oracle_c
#define guest_matches_bind guest_matches_bind_oracle_c
#define guest_is_under_any_bind guest_is_under_any_bind_oracle_c
#define guest_mount_index guest_mount_index_oracle_c
#define guest_is_bind_root guest_is_bind_root_oracle_c
#define guest_path_from_resolution guest_path_from_resolution_oracle_c
#define resolve_rooted_ex resolve_rooted_ex_oracle_c
#define make_guest_abs make_guest_abs_oracle_c
/* oracle 函数前向声明（宏改名后原区内的相互调用按 _oracle_c 解析）。 */
static int resolve_abs_ex_oracle_c(const char *path, int follow_final, int reject_symlinks,
                          int no_magiclinks, int no_xdev,
                          int *out_dirfd, int *out_owned,
                          char *out_name, size_t out_cap, int *out_ro);
static int resolve_abs_oracle_c(const char *path, int follow_final,
                       int *out_dirfd, int *out_owned,
                       char *out_name, size_t out_cap);
static int fd_to_host_path_oracle_c(int fd, char *out, size_t cap);
static int fd_proc_path_oracle_c(int fd, char *out, size_t cap);
static int resolution_proc_path_oracle_c(int dfd, const char *name, int with_name,
                                char *out, size_t cap);
static int open_pinned_final_oracle_c(int dfd, const char *name, int *out_fd);
static long open_final_atomic_oracle_c(int dfd, const char *name, int flags,
                              unsigned long mode, int follow, int *retry);
static int final_is_symlink_at_oracle_c(int dfd, const char *name);
static int fd_is_memfd_oracle_c(int fd);
static int host_path_to_guest_oracle_c(const char *host, char *out, size_t cap);
static int capture_exec_guest_path_oracle_c(int fd, const char *guest_path);
static int fd_to_guest_path_oracle_c(int fd, char *out, size_t cap);
static int proc_comp_is_oracle_c(const char *p, size_t n, const char *lit);
static int proc_parse_fd_digits_oracle_c(const char *s, size_t n, int *out_fd);
static int proc_fd_target_to_guest_oracle_c(const char *raw, char *out, size_t cap,
                                   int *out_is_path, int *out_deleted);
static int proc_fd_guest_path_parse_oracle_c(const char *abs, int *out_fd);
static int proc_lex_trim_dots_oracle_c(const char *in, char *out, size_t outsz);
static long proc_fd_readlink_view_oracle_c(int pvfd, void *ubuf, size_t ubufsz);
static int proc_fd_dir_path_comp_is_magic_oracle_c(int dirfd, const char *comp,
                                          int *out_fd);
static int proc_fd_dir_comp_is_magic_oracle_c(const struct bind_ent *b, int dirfd,
                                     const char *comp, int *out_fd);
static int proc_virtual_link_target_at_oracle_c(int dirfd, const char *comp,
                                       char *out, size_t cap, int *out_err);
static __attribute__((noinline)) int proc_virtual_readlink_try_oracle_c(
    int dirfd, const char *comp, void *ubuf, size_t ubufsz, long *out_ret);
static int cwd_to_guest_base_oracle_c(char *out, size_t cap);
static int guest_abs_for_at_oracle_c(int dirfd, const char *path, char *out, size_t cap);
static int resolve_at_ex_flags_xdev_oracle_c(int dirfd, const char *path, int follow_final,
                                    int reject_symlinks, int no_magiclinks,
                                    int no_xdev,
                                    int *out_dirfd, int *out_owned,
                                    char *out_name, size_t out_cap, int *out_ro);
static int resolve_at_ex_flags_oracle_c(int dirfd, const char *path, int follow_final,
                               int reject_symlinks, int no_magiclinks,
                               int *out_dirfd, int *out_owned,
                               char *out_name, size_t out_cap, int *out_ro);
static int resolve_at_ex_oracle_c(int dirfd, const char *path, int follow_final,
                         int reject_symlinks,
                         int *out_dirfd, int *out_owned,
                         char *out_name, size_t out_cap, int *out_ro);
static int resolve_at_oracle_c(int dirfd, const char *path, int follow_final,
                      int *out_dirfd, int *out_owned,
                      char *out_name, size_t out_cap, int *out_ro);
static int guest_base_for_dirfd_oracle_c(int dirfd, char *out, size_t cap);
static int guest_matches_bind_oracle_c(const char *gp, const char *bguest);
static int guest_is_under_any_bind_oracle_c(const char *gp);
static int guest_mount_index_oracle_c(const char *gp);
static int guest_is_bind_root_oracle_c(const char *gp);
static int guest_path_from_resolution_oracle_c(int dfd, const char *name,
                                      char *out, size_t cap);
static int resolve_rooted_ex_oracle_c(int dirfd, int in_root, const char *path,
                             int follow_final, int reject_symlinks,
                             int no_magiclinks,
                             int *out_dirfd, int *out_owned,
                             char *out_name, size_t out_cap, int *out_ro);
static int make_guest_abs_oracle_c(const char *base, const char *rel,
                          char *out, size_t cap);
#endif /* ZD_RESOLVE_RUST */

// Resolve an absolute guest path into (dirfd, final component).
// On success returns 0 and sets *out_owned to 1 if caller must close *out_dirfd.
static int resolve_abs_ex(const char *path, int follow_final, int reject_symlinks,
                          int no_magiclinks, int no_xdev,
                          int *out_dirfd, int *out_owned,
                          char *out_name, size_t out_cap, int *out_ro)
{
    char work[ZD_MAX_PATH];
    char tmp[ZD_MAX_PATH];
    char linkbuf[ZD_MAX_PATH];
    int links = 0;
    int ro = 0;
    int err = 0;
    if (out_ro) *out_ro = 0;

    if (!path || path[0] != '/') return -ENOENT;
    if (g_stats_enabled) g_stats.resolve_calls++;
    ensure_rootfd();
    if (g_rootfd < 0) return -EBADF;

    const struct bind_ent *b = NULL;
    size_t skip = 0;
    int base_fd = g_rootfd;
    if (match_bind(path, &b, &skip) == 0 && b != NULL) {
        base_fd = b->fd;
    } else {
        b = NULL;
        skip = 0;
    }
    const char *p = skip_slashes(path + skip);
    if (zscpy(work, sizeof(work), p) != 0) return -ENAMETOOLONG;

    const struct bind_ent *cur_bind = b;
    int cur_mount = b ? (int)(b - g_binds) : -1;
    int cur_fd = base_fd;
    int owned = 0;
    int depth = 0;

    for (;;) {
        if (g_stats_enabled) g_stats.resolve_steps++;
        char *s = work;
        while (*s == '/') s++;
        if (*s == 0) {
            // path resolves to current directory
            int pr = policy_check_resolved(cur_bind, cur_fd, ".", &ro);
            if (pr != 0) { err = pr; goto fail; }
            int cr = zscpy(out_name, out_cap, ".");
            if (cr != 0) { err = cr; goto fail; }
            if (out_ro) *out_ro = ro;
            if (out_owned) *out_owned = owned;
            *out_dirfd = cur_fd;
            return 0;
        }

        // extract component
        char comp[256];
        size_t clen = 0;
        while (s[clen] && s[clen] != '/') {
            if (clen + 1 >= sizeof(comp)) { err = -ENAMETOOLONG; goto fail; }
            comp[clen] = s[clen];
            clen++;
        }
        comp[clen] = 0;
        const char *rest = s + clen;
        while (*rest == '/') rest++;
        int has_more = (*rest != 0);

        if (zscmp(comp, ".") == 0) {
            if (zscpy(work, sizeof(work), rest) != 0) { err = -ENAMETOOLONG; goto fail; }
            continue;
        }
        if (zscmp(comp, "..") == 0) {
            if (owned && depth > 0) {
                long nfd = gate6(__NR_openat, cur_fd, (long)(uintptr_t)"..",
                                 O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW, 0, 0, 0);
                if (nfd < 0) { err = (int)nfd; goto fail; }
                gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
                cur_fd = (int)nfd;
                depth--;
            } else if (cur_bind && depth == 0 &&
                       zscmp(cur_bind->guest, "/") != 0) {
                // ".." at a bind root crosses back to the guest parent mount
                // (e.g. /dev/.. -> /), matching kernel mount semantics instead
                // of clamping inside the bind. RESOLVE_NO_XDEV fails closed.
                if (no_xdev) { err = -EXDEV; goto fail; }
                char parent[128];
                if (zscpy(parent, sizeof(parent), cur_bind->guest) != 0) {
                    err = -ENAMETOOLONG; goto fail;
                }
                int slash = -1;
                for (int i = 0; parent[i]; i++) if (parent[i] == '/') slash = i;
                if (slash <= 0) zscpy(parent, sizeof(parent), "/");
                else parent[slash] = 0;
                const struct bind_ent *nb = NULL;
                size_t nskip = 0;
                if (match_bind(parent, &nb, &nskip) != 0) {
                    nb = NULL;
                    nskip = 0;
                }
                if (owned) {
                    gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
                    owned = 0;
                }
                cur_bind = nb;
                cur_mount = nb ? (int)(nb - g_binds) : -1;
                cur_fd = nb ? nb->fd : g_rootfd;
                depth = 0;
                const char *rem = skip_slashes(parent + nskip);
                char nw[ZD_MAX_PATH];
                if (zscpy(nw, sizeof(nw), rem) != 0) {
                    err = -ENAMETOOLONG; goto fail;
                }
                if (*rest) {
                    if (*rem) {
                        if (zscat(nw, sizeof(nw), "/") != 0) {
                            err = -ENAMETOOLONG; goto fail;
                        }
                    }
                    if (zscat(nw, sizeof(nw), rest) != 0) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                }
                if (zscpy(work, sizeof(work), nw) != 0) {
                    err = -ENAMETOOLONG; goto fail;
                }
                continue;
            }
            if (zscpy(work, sizeof(work), rest) != 0) { err = -ENAMETOOLONG; goto fail; }
            continue;
        }

        if (!has_more) {
            // final component
            if (!follow_final) {
                int pr = policy_check_resolved(cur_bind, cur_fd, comp, &ro);
                if (pr != 0) { err = pr; goto fail; }
                int cr = zscpy(out_name, out_cap, comp);
                if (cr != 0) { err = cr; goto fail; }
                if (out_ro) *out_ro = ro;
                if (out_owned) *out_owned = owned;
                *out_dirfd = cur_fd;
                return 0;
            }
            int final_magic_fd = -1;
            int final_is_magic = proc_fd_dir_comp_is_magic(cur_bind, cur_fd, comp,
                                                            &final_magic_fd);
            if (final_is_magic && is_internal_fd(final_magic_fd)) {
                err = -ENOENT; goto fail;
            }
            long rl;
            {
                int verr = 0;
                if (cur_bind && cur_bind->kind == ZD_BIND_PROC &&
                    proc_virtual_link_target_at(cur_fd, comp, linkbuf,
                                                sizeof(linkbuf), &verr)) {
                    if (verr != 0) { err = verr; goto fail; }
                    size_t vl = zslen(linkbuf);
                    if (vl == 0 || vl >= sizeof(linkbuf)) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                    rl = (long)vl;
                } else {
                    rl = gate6(__NR_readlinkat, cur_fd, (long)(uintptr_t)comp,
                               (long)(uintptr_t)linkbuf, sizeof(linkbuf) - 1, 0, 0);
                }
            }
            if (rl > 0) {
                if (reject_symlinks) { err = -ELOOP; goto fail; }
                if (no_magiclinks && cur_bind && cur_bind->kind == ZD_BIND_PROC) {
                    err = -ELOOP; goto fail;
                }
                if (g_stats_enabled) g_stats.symlinks++;
                linkbuf[rl] = 0;
                if (++links > ZD_MAX_LINKS) { err = -ELOOP; goto fail; }
                if (final_is_magic) {
                    char gview[ZD_MAX_PATH];
                    int vpath = 0, vdel = 0;
                    int vr = proc_fd_target_to_guest(linkbuf, gview, sizeof(gview),
                                                     &vpath, &vdel);
                    if (vr != 0) { err = vr; goto fail; }
                    if (!vpath) { err = -ENXIO; goto fail; }
                    if (vdel) { err = -ENOENT; goto fail; }
                    if (zscpy(linkbuf, sizeof(linkbuf), gview) != 0) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                }
                if (linkbuf[0] == '/') {
                    const struct bind_ent *nb = NULL;
                    size_t nskip = 0;
                    if (match_bind(linkbuf, &nb, &nskip) == 0 && nb != NULL) {
                        // keep nb
                    } else {
                        nb = NULL;
                        nskip = 0;
                    }
                    int nmount = nb ? (int)(nb - g_binds) : -1;
                    if (no_xdev && nmount != cur_mount) { err = -EXDEV; goto fail; }
                    if (owned) {
                        gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
                        owned = 0;
                    }
                    cur_bind = nb;
                    cur_mount = nmount;
                    cur_fd = nb ? nb->fd : g_rootfd;
                    depth = 0;
                    const char *np = skip_slashes(linkbuf + nskip);
                    if (zscpy(work, sizeof(work), np) != 0) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                } else {
                    if (zscpy(work, sizeof(work), linkbuf) != 0) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                }
                continue;
            }
            {
                int pr = policy_check_resolved(cur_bind, cur_fd, comp, &ro);
                if (pr != 0) { err = pr; goto fail; }
            }
            int cr = zscpy(out_name, out_cap, comp);
            if (cr != 0) { err = cr; goto fail; }
            if (out_ro) *out_ro = ro;
            if (out_owned) *out_owned = owned;
            *out_dirfd = cur_fd;
            return 0;
        }

        // intermediate component
        int mid_magic_fd = -1;
        int mid_is_magic = proc_fd_dir_comp_is_magic(cur_bind, cur_fd, comp,
                                                      &mid_magic_fd);
        if (mid_is_magic && is_internal_fd(mid_magic_fd)) {
            err = -ENOENT; goto fail;
        }
        long rl;
        {
            int verr = 0;
            if (cur_bind && cur_bind->kind == ZD_BIND_PROC &&
                proc_virtual_link_target_at(cur_fd, comp, linkbuf,
                                            sizeof(linkbuf), &verr)) {
                if (verr != 0) { err = verr; goto fail; }
                size_t vl = zslen(linkbuf);
                if (vl == 0 || vl >= sizeof(linkbuf)) {
                    err = -ENAMETOOLONG; goto fail;
                }
                rl = (long)vl;
            } else {
                rl = gate6(__NR_readlinkat, cur_fd, (long)(uintptr_t)comp,
                           (long)(uintptr_t)linkbuf, sizeof(linkbuf) - 1, 0, 0);
            }
        }
        if (rl > 0) {
            if (reject_symlinks || (no_magiclinks && cur_bind &&
                                    cur_bind->kind == ZD_BIND_PROC)) {
                err = -ELOOP; goto fail;
            }
            if (g_stats_enabled) g_stats.symlinks++;
            linkbuf[rl] = 0;
            if (++links > ZD_MAX_LINKS) { err = -ELOOP; goto fail; }
            if (mid_is_magic) {
                char gview[ZD_MAX_PATH];
                int vpath = 0, vdel = 0;
                int vr = proc_fd_target_to_guest(linkbuf, gview, sizeof(gview),
                                                 &vpath, &vdel);
                if (vr != 0) { err = vr; goto fail; }
                if (!vpath) { err = -ENXIO; goto fail; }
                if (vdel) { err = -ENOENT; goto fail; }
                if (zscpy(linkbuf, sizeof(linkbuf), gview) != 0) {
                    err = -ENAMETOOLONG; goto fail;
                }
            }
            if (linkbuf[0] == '/') {
                const struct bind_ent *nb = NULL;
                size_t nskip = 0;
                if (match_bind(linkbuf, &nb, &nskip) == 0 && nb != NULL) {
                    // keep nb
                } else {
                    nb = NULL;
                    nskip = 0;
                }
                int nmount = nb ? (int)(nb - g_binds) : -1;
                if (no_xdev && nmount != cur_mount) { err = -EXDEV; goto fail; }
                if (owned) {
                    gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
                    owned = 0;
                }
                cur_bind = nb;
                cur_mount = nmount;
                cur_fd = nb ? nb->fd : g_rootfd;
                depth = 0;
                const char *np = skip_slashes(linkbuf + nskip);
                if (zscpy(tmp, sizeof(tmp), np) != 0) {
                    err = -ENAMETOOLONG; goto fail;
                }
            } else {
                if (zscpy(tmp, sizeof(tmp), linkbuf) != 0) {
                    err = -ENAMETOOLONG; goto fail;
                }
            }
            // append remaining components
            if (*rest) {
                if (zscat(tmp, sizeof(tmp), "/") != 0 ||
                    zscat(tmp, sizeof(tmp), rest) != 0) {
                    err = -ENAMETOOLONG; goto fail;
                }
            }
            if (zscpy(work, sizeof(work), tmp) != 0) {
                err = -ENAMETOOLONG; goto fail;
            }
            continue;
        }

        long nfd = gate6(__NR_openat, cur_fd, (long)(uintptr_t)comp,
                         O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW, 0, 0, 0);
        if (nfd < 0) { err = (int)nfd; goto fail; }
        if (owned) gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
        cur_fd = (int)nfd;
        owned = 1;
        depth++;
        if (zscpy(work, sizeof(work), rest) != 0) {
            err = -ENAMETOOLONG; goto fail;
        }
    }

fail:
    if (owned) gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
    return err;
}

static int resolve_abs(const char *path, int follow_final,
                       int *out_dirfd, int *out_owned,
                       char *out_name, size_t out_cap)
{
    return resolve_abs_ex(path, follow_final, 0, 0, 0, out_dirfd, out_owned,
                          out_name, out_cap, NULL);
}

// Convert a host fd into its current host path via /proc/self/fd.
static int fd_to_host_path(int fd, char *out, size_t cap)
{
    if (fd < 0 || cap < 2) return -EBADF;
    if (g_stats_enabled) g_stats.fd_lookups++;
    char proc[48];
    zscpy(proc, sizeof(proc), "/proc/self/fd/");
    char num[16];
    int ni = 0, v = fd;
    if (v == 0) num[ni++] = '0';
    while (v > 0 && ni < (int)sizeof(num) - 1) {
        num[ni++] = (char)('0' + (v % 10));
        v /= 10;
    }
    if (ni == 0) return -EBADF;
    for (int i = 0; i < ni / 2; i++) {
        char t = num[i]; num[i] = num[ni - 1 - i]; num[ni - 1 - i] = t;
    }
    num[ni] = 0;
    if (zscat(proc, sizeof(proc), num) != 0) return -ENAMETOOLONG;
    long n = gate6(__NR_readlinkat, AT_FDCWD, (long)(uintptr_t)proc,
                   (long)(uintptr_t)out, (long)(cap - 1), 0, 0);
    if (n < 0) return (int)n;
    out[n] = 0;
    return 0;
}

static int fd_proc_path(int fd, char *out, size_t cap)
{
    if (fd < 0 || cap < 20) return -EINVAL;
    const char *pfx = "/proc/self/fd/";
    size_t p = 0;
    while (pfx[p] && p + 12 < cap) { out[p] = pfx[p]; p++; }
    char num[16];
    int n = 0, v = fd;
    if (v == 0) num[n++] = '0';
    while (v > 0 && n < (int)sizeof(num) - 1) {
        num[n++] = (char)('0' + (v % 10));
        v /= 10;
    }
    if (n == 0 || p + (size_t)n + 1 > cap) return -ENAMETOOLONG;
    for (int i = n - 1; i >= 0; i--) out[p++] = num[i];
    out[p] = 0;
    return 0;
}

static int resolution_proc_path(int dfd, const char *name, int with_name,
                                char *out, size_t cap)
{
    int rr = fd_proc_path(dfd, out, cap);
    if (rr != 0) return rr;
    if (!with_name || !name || !name[0]) return 0;
    // A resolved "." means the syscall targets the directory itself (for
    // example "/tmp/." or "/tmp/").  Append "/." so l*xattr and DONT_FOLLOW
    // inotify operate on the directory, not on the /proc/self/fd magic link.
    const char *tail = (zscmp(name, ".") == 0) ? "/." : name;
    int need_slash = (tail[0] != '/');
    size_t l = zslen(out);
    size_t nl = zslen(tail);
    if (l + (need_slash ? 1 : 0) + nl + 1 > cap) return -ENAMETOOLONG;
    if (need_slash) out[l++] = '/';
    zmemcpy(out + l, tail, nl + 1);
    return 0;
}

// Open the resolved final component with O_PATH|O_NOFOLLOW and verify it is
// not a symlink. A race that swaps in a symlink yields -EAGAIN so the caller
// re-resolves from the guest path instead of following a host symlink.
static int open_pinned_final(int dfd, const char *name, int *out_fd)
{
    long pfd = gate6(__NR_openat, dfd, (long)(uintptr_t)name,
                     O_PATH | O_NOFOLLOW | O_CLOEXEC, 0, 0, 0);
    if (pfd < 0) return (int)pfd;
    struct stat st;
    long fr = gate6(__NR_fstat, pfd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    if (fr < 0) {
        gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
        return (int)fr;
    }
    if (S_ISLNK(st.st_mode)) {
        gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
        return -EAGAIN;
    }
    *out_fd = (int)pfd;
    return 0;
}

// Open a resolved final component atomically: when following symlinks was
// already done by the resolver, O_NOFOLLOW prevents a racing final-component
// symlink from escaping the guest. O_PATH needs an explicit fstat check
// because Linux opens a symlink itself with O_PATH|O_NOFOLLOW.
static long open_final_atomic(int dfd, const char *name, int flags,
                              unsigned long mode, int follow, int *retry)
{
    int use = flags | (follow ? O_NOFOLLOW : 0);
    long fd = gate6(__NR_openat, dfd, (long)(uintptr_t)name,
                    (long)use, (long)mode, 0, 0);
    *retry = 0;
    if (follow && fd >= 0 && (flags & O_PATH)) {
        struct stat st;
        long fr = gate6(__NR_fstat, fd, (long)(uintptr_t)&st, 0, 0, 0, 0);
        if (fr == 0 && S_ISLNK(st.st_mode)) {
            gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            *retry = 1;
            return -EAGAIN;
        }
    }
    return fd;
}

static int final_is_symlink_at(int dfd, const char *name)
{
    struct stat st;
    long r = gate6(__NR_newfstatat, dfd, (long)(uintptr_t)name,
                   (long)(uintptr_t)&st, AT_SYMLINK_NOFOLLOW, 0, 0);
    return r == 0 && S_ISLNK(st.st_mode);
}

static int fd_is_memfd(int fd)
{
    char host[256];
    if (fd_to_host_path(fd, host, sizeof(host)) != 0) return 0;
    return zsncmp(host, "/memfd:", 7) == 0;
}

// Map a canonical host path under the rootfs or a bind back to its guest path.
static int host_path_to_guest(const char *host, char *out, size_t cap)
{
    if (!host || host[0] != '/' || cap < 2) return -ENOENT;
    int best = -1; // -2 = rootfs, >=0 = bind index
    size_t best_len = 0;
    size_t rl = zslen(g_root_host);
    if (rl > 0 && zsncmp(host, g_root_host, rl) == 0 &&
        (host[rl] == 0 || host[rl] == '/')) {
        best = -2;
        best_len = rl;
    }
    for (int i = 0; i < g_nbinds; i++) {
        size_t hl = zslen(g_binds[i].host);
        if (hl == 0 || zsncmp(host, g_binds[i].host, hl) != 0) continue;
        if (host[hl] != 0 && host[hl] != '/') continue;
        // A more specific bind (e.g. /dev/shm backed by a rootfs subdir)
        // must win over the shorter rootfs or parent bind prefix. Equal-length
        // ties keep the first declared bind, matching match_bind(); ambiguous
        // duplicate guest/host or rootfs-alias binds are rejected at startup.
        if (best == -1 || hl > best_len) {
            best = i;
            best_len = hl;
        }
    }
    if (best == -2) {
        if (host[rl] == 0) return zscpy(out, cap, "/");
        return zscpy(out, cap, host + rl);
    }
    if (best >= 0) {
        char tmp[ZD_MAX_PATH];
        if (zscpy(tmp, sizeof(tmp), g_binds[best].guest) != 0) return -ENAMETOOLONG;
        if (host[best_len] == '/') {
            if (zscat(tmp, sizeof(tmp), host + best_len) != 0) return -ENAMETOOLONG;
        }
        return zscpy(out, cap, tmp);
    }
    return -ENOENT;
}

// Minimal-stack variant of fd_to_guest_path() used on the exec critical path
// (including vfork/posix_spawn emulation children, whose stack margin is small).
// Stores the resolved guest executable path in g_exec_exe_guest.
static int capture_exec_guest_path(int fd, const char *guest_path)
{
    g_exec_exe_guest[0] = 0;
    if (fd >= 0) {
        char proc[48];
        if (zscpy(proc, sizeof(proc), "/proc/self/fd/") == 0) {
            char num[16];
            int ni = 0, v = fd;
            if (v == 0) num[ni++] = '0';
            while (v > 0 && ni < (int)sizeof(num) - 1) {
                num[ni++] = (char)('0' + (v % 10));
                v /= 10;
            }
            for (int i = 0; i < ni / 2; i++) {
                char t = num[i]; num[i] = num[ni - 1 - i]; num[ni - 1 - i] = t;
            }
            num[ni] = 0;
            if (ni > 0 && zscat(proc, sizeof(proc), num) == 0) {
                long n = gate6(__NR_readlinkat, AT_FDCWD,
                               (long)(uintptr_t)proc,
                               (long)(uintptr_t)g_exec_exe_host,
                               (long)(sizeof(g_exec_exe_host) - 1), 0, 0);
                if (n > 0 && n < (long)sizeof(g_exec_exe_host)) {
                    g_exec_exe_host[n] = 0;
                    size_t rl = zslen(g_root_host);
                    if (rl > 0 && zsncmp(g_exec_exe_host, g_root_host, rl) == 0 &&
                        (g_exec_exe_host[rl] == 0 ||
                         g_exec_exe_host[rl] == '/')) {
                        (void)zscpy(g_exec_exe_guest, sizeof(g_exec_exe_guest),
                                    g_exec_exe_host[rl] == 0
                                        ? "/"
                                        : g_exec_exe_host + rl);
                    } else {
                        int best = -1;
                        size_t best_len = 0;
                        for (int i = 0; i < g_nbinds; i++) {
                            size_t hl = zslen(g_binds[i].host);
                            if (hl == 0 ||
                                zsncmp(g_exec_exe_host, g_binds[i].host, hl) != 0)
                                continue;
                            if (g_exec_exe_host[hl] != 0 &&
                                g_exec_exe_host[hl] != '/')
                                continue;
                            if (best == -1 || hl > best_len) {
                                best = i;
                                best_len = hl;
                            }
                        }
                        if (best >= 0 &&
                            zscpy(g_exec_exe_guest, sizeof(g_exec_exe_guest),
                                  g_binds[best].guest) == 0) {
                            if (g_exec_exe_host[best_len] == '/') {
                                (void)zscat(g_exec_exe_guest,
                                            sizeof(g_exec_exe_guest),
                                            g_exec_exe_host + best_len);
                            }
                        } else if (best >= 0) {
                            g_exec_exe_guest[0] = 0;
                        }
                    }
                }
            }
        }
    }
    if (g_exec_exe_guest[0] == '/') return 1;
    g_exec_exe_guest[0] = 0;
    if (guest_path && guest_path[0] == '/' &&
        zsncmp(guest_path, "/proc/", 6) != 0 &&
        zsncmp(guest_path, "/dev/fd", 7) != 0 &&
        zscpy(g_exec_exe_guest, sizeof(g_exec_exe_guest), guest_path) == 0) {
        return 1;
    }
    return 0;
}

// Convert a host fd pointing inside the guest rootfs/binds back to a guest
// path using /proc/self/fd (host path is read directly through the gate).
static int fd_to_guest_path(int fd, char *out, size_t cap)
{
    if (fd < 0 || cap < 2) return -EBADF;
    if (g_stats_enabled) g_stats.fd_lookups++;
    char proc[48];
    zscpy(proc, sizeof(proc), "/proc/self/fd/");
    char num[16];
    int ni = 0, v = fd;
    if (v == 0) num[ni++] = '0';
    while (v > 0 && ni < (int)sizeof(num) - 1) {
        num[ni++] = (char)('0' + (v % 10));
        v /= 10;
    }
    if (ni == 0) return -EBADF;
    for (int i = 0; i < ni / 2; i++) {
        char t = num[i]; num[i] = num[ni - 1 - i]; num[ni - 1 - i] = t;
    }
    num[ni] = 0;
    if (zscat(proc, sizeof(proc), num) != 0) return -ENAMETOOLONG;
    char host[ZD_MAX_PATH];
    long n = gate6(__NR_readlinkat, AT_FDCWD, (long)(uintptr_t)proc,
                   (long)(uintptr_t)host, (long)(sizeof(host) - 1), 0, 0);
    if (n < 0) return (int)n;
    host[n] = 0;
    return host_path_to_guest(host, out, cap);
}

static int proc_comp_is(const char *p, size_t n, const char *lit)
{
    size_t l = zslen(lit);
    return n == l && zsncmp(p, lit, l) == 0;
}

static int proc_parse_fd_digits(const char *s, size_t n, int *out_fd)
{
    if (!s || n == 0 || n > 10) return 0;
    long v = 0;
    for (size_t i = 0; i < n; i++) {
        if (s[i] < '0' || s[i] > '9') return 0;
        v = v * 10 + (s[i] - '0');
        if (v > 0x7fffffffL) return 0;
    }
    *out_fd = (int)v;
    return 1;
}

// Translate the raw host readlink() content of a /proc/self/fd/<n> magic
// link into the guest-visible view. Rootfs/bind file paths are mapped back
// to their guest path and keep the kernel's " (deleted)" suffix; non-path
// objects (socket/pipe/anon/memfd) keep their kernel string. Absolute host
// paths outside rootfs/binds are failed closed instead of being leaked.
static int proc_fd_target_to_guest(const char *raw, char *out, size_t cap,
                                   int *out_is_path, int *out_deleted)
{
    if (out_is_path) *out_is_path = 0;
    if (out_deleted) *out_deleted = 0;
    if (!raw || !*raw) return -ENOENT;
    const char *suffix = " (deleted)";
    size_t sl = sizeof(" (deleted)") - 1;
    size_t len = zslen(raw);
    int deleted = 0;
    if (len > sl && zsncmp(raw + len - sl, suffix, sl) == 0) {
        deleted = 1;
        len -= sl;
    }
    if (raw[0] != '/') {
        if (zscpy(out, cap, raw) != 0) return -ENAMETOOLONG;
        return 0;
    }
    if (zsncmp(raw, "/memfd:", 7) == 0) {
        if (zscpy(out, cap, raw) != 0) return -ENAMETOOLONG;
        if (out_deleted) *out_deleted = deleted;
        return 0;
    }
    char base[ZD_MAX_PATH];
    if (len == 0 || len >= sizeof(base)) return -ENAMETOOLONG;
    zmemcpy(base, raw, len);
    base[len] = 0;
    char mapped[ZD_MAX_PATH];
    int mr = host_path_to_guest(base, mapped, sizeof(mapped));
    if (mr != 0) return -EACCES;
    if (deleted) {
        size_t need = zslen(mapped) + sl + 1;
        if (need > cap) return -ENAMETOOLONG;
        if (zscpy(out, cap, mapped) != 0 ||
            zscat(out, cap, suffix) != 0) {
            return -ENAMETOOLONG;
        }
    } else if (zscpy(out, cap, mapped) != 0) {
        return -ENAMETOOLONG;
    }
    if (out_is_path) *out_is_path = 1;
    if (out_deleted) *out_deleted = deleted;
    return 0;
}

// Parse an exact guest /proc/self/fd/<n>, /proc/thread-self/fd/<n> or
// /proc/<own-pid>/fd/<n> path for the minimal fd magic-link view.
static int proc_fd_guest_path_parse(const char *abs, int *out_fd)
{
    if (!abs || abs[0] != '/') return 0;
    if (zsncmp(abs, "/proc/", 6) != 0) return 0;
    const char *p = abs + 6;
    const char *e = p;
    while (*e && *e != '/') e++;
    size_t n = (size_t)(e - p);
    int self = proc_comp_is(p, n, "self") ||
               proc_comp_is(p, n, "thread-self");
    if (!self) {
        int pid = 0;
        if (!proc_parse_fd_digits(p, n, &pid) || pid != zgetpid()) return 0;
    }
    if (*e != '/') return 0;
    p = e + 1;
    if (zsncmp(p, "fd/", 3) != 0) return 0;
    p += 3;
    if (!*p) return 0;
    e = p;
    while (*e >= '0' && *e <= '9') e++;
    if (*e != 0) return 0;
    return proc_parse_fd_digits(p, (size_t)(e - p), out_fd);
}

// Normalize only "." components, repeated slashes and trailing slashes for
// matching equivalent /proc fd path spellings. It deliberately does not
// collapse ".." or resolve symlinks; callers fall back to the full component
// resolver when this rejects a path.
static int proc_lex_trim_dots(const char *in, char *out, size_t outsz)
{
    if (!in || in[0] != '/' || outsz < 2) return -1;
    size_t o = 1;
    out[0] = '/';
    const char *p = in;
    while (*p) {
        while (*p == '/') p++;
        if (!*p) break;
        const char *s = p;
        while (*p && *p != '/') p++;
        size_t len = (size_t)(p - s);
        if (len == 1 && s[0] == '.') continue;
        if (len == 2 && s[0] == '.' && s[1] == '.') return -1;
        if (o > 1) {
            if (o + 1 >= outsz) return -1;
            out[o++] = '/';
        }
        if (o + len >= outsz) return -1;
        zmemcpy(out + o, s, len);
        o += len;
    }
    out[o] = 0;
    return 0;
}

static int zdsv_user_write(void *udst, const void *src, size_t len);

// Translate fd magic link readlink content and write it to the guest buffer.
// Used by both the normalized direct-path fast branch and the final-component
// resolver fallback so every equivalent path spelling shares one contract.
static long proc_fd_readlink_view(int pvfd, void *ubuf, size_t ubufsz)
{
    if (is_internal_fd(pvfd) || !zfd_alive(pvfd)) return -ENOENT;
    if (g_vseat.configured && vseat_fd_is_seat(pvfd)) {
        if (!g_vseat.active || g_vseat.failed) return -EIO;
        if (ubufsz == 0) return -EINVAL;
        if (ubuf == NULL) return -EFAULT;
        const char *view = ZD_VSEAT_TTY_PATH;
        size_t vlen = sizeof(ZD_VSEAT_TTY_PATH) - 1;
        size_t copy = vlen < ubufsz ? vlen : ubufsz;
        if (zdsv_user_write(ubuf, view, copy) != 0) return -EFAULT;
        return (long)copy;
    }
    char raw[ZD_MAX_PATH], view[ZD_MAX_PATH];
    int fr = fd_to_host_path(pvfd, raw, sizeof(raw));
    if (fr != 0) return fr;
    int vpath = 0, vdel = 0;
    int tr = proc_fd_target_to_guest(raw, view, sizeof(view), &vpath, &vdel);
    if (tr != 0) return tr;
    size_t vlen = zslen(view);
    if (ubufsz == 0) return -EINVAL;
    if (ubuf == NULL) return -EFAULT;
    size_t copy = vlen < ubufsz ? vlen : ubufsz;
    if (zdsv_user_write(ubuf, view, copy) != 0) return -EFAULT;
    return (long)copy;
}

// Identify an intermediate/final component that is the digit under a procfs
// .../fd directory, so resolve_abs_ex and the generic readlinkat fallback can
// treat its magic link as a guest fd target rather than a host absolute symlink.
static int proc_fd_dir_path_comp_is_magic(int dirfd, const char *comp,
                                          int *out_fd)
{
    if (!comp || !*comp) return 0;
    int fd = -1;
    if (!proc_parse_fd_digits(comp, zslen(comp), &fd)) return 0;
    char hp[256];
    if (fd_to_host_path(dirfd, hp, sizeof(hp)) != 0) return 0;
    size_t l = zslen(hp);
    if (l < 4 || zscmp(hp + l - 3, "/fd") != 0) return 0;
    if (zsncmp(hp, "/proc/", 6) != 0) return 0;
    if (out_fd) *out_fd = fd;
    return 1;
}

static int proc_fd_dir_comp_is_magic(const struct bind_ent *b, int dirfd,
                                     const char *comp, int *out_fd)
{
    if (!b || b->kind != ZD_BIND_PROC) return 0;
    return proc_fd_dir_path_comp_is_magic(dirfd, comp, out_fd);
}

// Resolve the P0-2 virtual proc links for this process only:
//   /proc/{self|thread-self|<own-pid>}{exe,cwd,root}
//   /proc/<own-pid>/task/<own-tid>/{exe,cwd,root}
//   /proc/{self|thread-self|<own-pid>}/fd/exe (also reached via /dev/fd/exe)
// Returns 1 when comp is recognized (and fills out/out_err), 0 otherwise so
// callers take the normal host symlink path. Host launcher/loader paths are
// never returned; a missing guest exe fails closed with -ENOENT.
static int proc_virtual_link_target_at(int dirfd, const char *comp,
                                       char *out, size_t cap, int *out_err)
{
    if (out_err) *out_err = 0;
    if (!comp || !*comp) return 0;
    int is_exe = (zscmp(comp, "exe") == 0);
    int is_cwd = (zscmp(comp, "cwd") == 0);
    int is_root = (zscmp(comp, "root") == 0);
    if (!is_exe && !is_cwd && !is_root) return 0;
    char hp[256];
    if (fd_to_host_path(dirfd, hp, sizeof(hp)) != 0) return 0;
    if (zsncmp(hp, "/proc/", 6) != 0) return 0;
    const char *p = hp + 6;
    const char *e = p;
    while (*e >= '0' && *e <= '9') e++;
    int pid = 0;
    if (e == p || !proc_parse_fd_digits(p, (size_t)(e - p), &pid)) return 0;
    if (pid != zgetpid()) {
        // Other guest PIDs are out of P0-2 scope; fail closed instead of
        // letting the resolver follow host /proc/<pid>/exe and leak host paths.
        if (out_err) *out_err = -ENOENT;
        return 1;
    }
    int is_fd_dir = 0;
    if (*e == 0) {
        // /proc/<own-pid>
    } else if (zscmp(e, "/fd") == 0) {
        is_fd_dir = 1;
    } else if (zsncmp(e, "/task/", 6) == 0) {
        const char *t = e + 6;
        const char *te = t;
        while (*te >= '0' && *te <= '9') te++;
        int tid = 0;
        if (te == t || *te != 0 ||
            !proc_parse_fd_digits(t, (size_t)(te - t), &tid)) {
            return 0;
        }
        if (tid != zgettid()) {
            if (out_err) *out_err = -ENOENT;
            return 1;
        }
    } else {
        return 0;
    }
    if (is_fd_dir && !is_exe) return 0;
    if (is_root) {
        if (!out || cap < 2) {
            if (out_err) *out_err = -ENAMETOOLONG;
            return 1;
        }
        out[0] = '/';
        out[1] = 0;
        return 1;
    }
    if (is_cwd) {
        if (!out || cap < 2) {
            if (out_err) *out_err = -ENAMETOOLONG;
            return 1;
        }
        if (cwd_to_guest_base(out, cap) != 0) {
            out[0] = '/';
            out[1] = 0;
        }
        return 1;
    }
    if (!g_guest_exe[0] || g_guest_exe[0] != '/') {
        if (out_err) *out_err = -ENOENT;
        return 1;
    }
    if (!out || zscpy(out, cap, g_guest_exe) != 0) {
        if (out_err) *out_err = -ENAMETOOLONG;
        return 1;
    }
    return 1;
}

// Write a virtual proc link target to the guest buffer with Linux readlink
// semantics: return bytes copied without NUL termination, never write past
// bufsiz, EINVAL for bufsiz == 0, EFAULT for a bad buffer. Returns 1 when the
// component was a virtual proc leaf, 0 when the caller should use host readlink.
static __attribute__((noinline)) int proc_virtual_readlink_try(
    int dirfd, const char *comp, void *ubuf, size_t ubufsz, long *out_ret)
{
    char tgt[ZD_MAX_PATH];
    int verr = 0;
    if (!proc_virtual_link_target_at(dirfd, comp, tgt, sizeof(tgt), &verr)) {
        return 0;
    }
    if (verr != 0) {
        *out_ret = verr;
        return 1;
    }
    if (ubufsz == 0) {
        *out_ret = -EINVAL;
        return 1;
    }
    if (ubuf == NULL) {
        *out_ret = -EFAULT;
        return 1;
    }
    size_t vlen = zslen(tgt);
    size_t copy = vlen < ubufsz ? vlen : ubufsz;
    if (copy && zdsv_user_write(ubuf, tgt, copy) != 0) {
        *out_ret = -EFAULT;
        return 1;
    }
    *out_ret = (long)copy;
    return 1;
}

// Return the logical guest cwd for AT_FDCWD-relative path resolution.
// Prefer the real host cwd mapped back into the guest; fall back to the
// tracked guest cwd when an outer seccomp filter blocks getcwd or the host cwd
// is no longer inside rootfs/binds.
static int cwd_to_guest_base(char *out, size_t cap)
{
    char cwd[ZD_MAX_PATH];
    long gr = gate6(__NR_getcwd, (long)(uintptr_t)cwd, sizeof(cwd), 0, 0, 0, 0);
    if (gr >= 0 && host_path_to_guest(cwd, out, cap) == 0) return 0;
    return zscpy(out, cap, (g_guest_cwd[0] == '/') ? g_guest_cwd : "/");
}

// Build a guest-absolute path from dirfd/AT_FDCWD and a relative path without
// lexical normalization: resolve_abs_ex walks components, follows symlinks,
// and clamps ".." at the rootfs/bind boundary. A dirfd outside the guest is
// rejected with -EXDEV (or -EBADF when the descriptor is closed).
static int guest_abs_for_at(int dirfd, const char *path, char *out, size_t cap)
{
    if (!path) return -EFAULT;
    if (path[0] == '/') {
        if (zslen(path) + 1 > cap) return -ENAMETOOLONG;
        return zscpy(out, cap, path);
    }
    char base[ZD_MAX_PATH];
    int br;
    if (dirfd == AT_FDCWD) {
        br = cwd_to_guest_base(base, sizeof(base));
    } else {
        br = fd_to_guest_path(dirfd, base, sizeof(base));
        if (br != 0) return zfd_alive(dirfd) ? -EXDEV : -EBADF;
    }
    if (br != 0) return br;
    if (base[0] != '/') return -ENOENT;
    size_t bl = zslen(base), pl = zslen(path);
    size_t need = bl + ((bl > 0 && base[bl - 1] == '/') ? 0 : 1) + pl + 1;
    if (need > cap) return -ENAMETOOLONG;
    zmemcpy(out, base, bl);
    size_t o = bl;
    if (o > 0 && out[o - 1] != '/' && pl > 0) out[o++] = '/';
    zmemcpy(out + o, path, pl + 1);
    return 0;
}

static int resolve_at_ex_flags_xdev(int dirfd, const char *path, int follow_final,
                                    int reject_symlinks, int no_magiclinks,
                                    int no_xdev,
                                    int *out_dirfd, int *out_owned,
                                    char *out_name, size_t out_cap, int *out_ro)
{
    if (!path) return -EFAULT;
    if (path[0] == 0) return -ENOENT;
    char abs[ZD_MAX_PATH];
    int rr = guest_abs_for_at(dirfd, path, abs, sizeof(abs));
    if (rr != 0) return rr;
    return resolve_abs_ex(abs, follow_final, reject_symlinks, no_magiclinks, no_xdev,
                          out_dirfd, out_owned, out_name, out_cap, out_ro);
}

static int resolve_at_ex_flags(int dirfd, const char *path, int follow_final,
                               int reject_symlinks, int no_magiclinks,
                               int *out_dirfd, int *out_owned,
                               char *out_name, size_t out_cap, int *out_ro)
{
    return resolve_at_ex_flags_xdev(dirfd, path, follow_final, reject_symlinks,
                                    no_magiclinks, 0, out_dirfd, out_owned,
                                    out_name, out_cap, out_ro);
}

static int resolve_at_ex(int dirfd, const char *path, int follow_final,
                         int reject_symlinks,
                         int *out_dirfd, int *out_owned,
                         char *out_name, size_t out_cap, int *out_ro)
{
    return resolve_at_ex_flags(dirfd, path, follow_final, reject_symlinks, 0,
                               out_dirfd, out_owned, out_name, out_cap, out_ro);
}

static int resolve_at(int dirfd, const char *path, int follow_final,
                      int *out_dirfd, int *out_owned,
                      char *out_name, size_t out_cap, int *out_ro)
{
    return resolve_at_ex(dirfd, path, follow_final, 0,
                         out_dirfd, out_owned, out_name, out_cap, out_ro);
}

static int guest_base_for_dirfd(int dirfd, char *out, size_t cap)
{
    if (dirfd == AT_FDCWD) return cwd_to_guest_base(out, cap);
    int r = fd_to_guest_path(dirfd, out, cap);
    if (r != 0) return zfd_alive(dirfd) ? -EXDEV : -EBADF;
    return r;
}

static int guest_matches_bind(const char *gp, const char *bguest)
{
    size_t bl = zslen(bguest);
    if (bl == 0) return 0;
    if (bl == 1 && bguest[0] == '/') return 1;
    if (zsncmp(gp, bguest, bl) != 0) return 0;
    return gp[bl] == 0 || gp[bl] == '/';
}

static int guest_is_under_any_bind(const char *gp)
{
    for (int i = 0; i < g_nbinds; i++) {
        if (guest_matches_bind(gp, g_binds[i].guest)) return 1;
    }
    return 0;
}

static int guest_mount_index(const char *gp)
{
    for (int i = 0; i < g_nbinds; i++) {
        if (guest_matches_bind(gp, g_binds[i].guest)) return i;
    }
    return -1;
}

static int guest_is_bind_root(const char *gp)
{
    for (int i = 0; i < g_nbinds; i++) {
        if (zscmp(gp, g_binds[i].guest) == 0) return 1;
    }
    return 0;
}

static int guest_path_from_resolution(int dfd, const char *name,
                                      char *out, size_t cap)
{
    char dir[1024];
    char host[2048];
    int rr = fd_to_host_path(dfd, dir, sizeof(dir));
    if (rr != 0) return rr;
    size_t dl = zslen(dir), nl = zslen(name);
    size_t need = dl + ((dl > 0 && dir[dl - 1] == '/') ? 0 : 1) + nl + 1;
    if (need > sizeof(host)) return -ENAMETOOLONG;
    zmemcpy(host, dir, dl);
    size_t p = dl;
    if (p == 0 || host[p - 1] != '/') host[p++] = '/';
    zmemcpy(host + p, name, nl + 1);
    return host_path_to_guest(host, out, cap);
}

// Resolve an openat2 path with RESOLVE_BENEATH or RESOLVE_IN_ROOT relative to
// dirfd itself. This resolver intentionally stays inside the rootfs tree and
// refuses bind roots/protected binds instead of crossing mount points; paths
// that hit a guest bind root from "/" fail closed with -EXDEV.
static int resolve_rooted_ex(int dirfd, int in_root, const char *path,
                             int follow_final, int reject_symlinks,
                             int no_magiclinks,
                             int *out_dirfd, int *out_owned,
                             char *out_name, size_t out_cap, int *out_ro)
{
    if (!path) return -EFAULT;
    if (path[0] == 0) return -ENOENT;
    if (!in_root && path[0] == '/') return -EXDEV;
    char base_guest[ZD_MAX_PATH];
    int br = guest_base_for_dirfd(dirfd, base_guest, sizeof(base_guest));
    if (br != 0) return br;
    if (guest_is_under_any_bind(base_guest)) return -EACCES;
    long bfd = gate6(__NR_openat, dirfd, (long)(uintptr_t)".",
                     O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW, 0, 0, 0);
    if (bfd < 0) return (int)bfd;
    int base_fd = (int)bfd;
    char work[ZD_MAX_PATH];
    const char *start = in_root ? skip_slashes(path) : path;
    if (zscpy(work, sizeof(work), start) != 0) {
        gate6(__NR_close, base_fd, 0, 0, 0, 0, 0);
        return -ENAMETOOLONG;
    }
    if (g_stats_enabled) g_stats.resolve_calls++;
    int cur_fd = base_fd;
    int cur_owned = 0;
    int depth = 0;
    int links = 0;
    int err = 0;
    for (;;) {
        if (g_stats_enabled) g_stats.resolve_steps++;
        char *s = work;
        while (*s == '/') s++;
        if (*s == 0) {
            if (out_ro) *out_ro = 0;
            if (out_owned) *out_owned = 1;
            if (cur_owned) {
                gate6(__NR_close, base_fd, 0, 0, 0, 0, 0);
                *out_dirfd = cur_fd;
            } else {
                *out_dirfd = base_fd;
            }
            return zscpy(out_name, out_cap, ".");
        }
        char comp[256];
        size_t clen = 0;
        while (s[clen] && s[clen] != '/') {
            if (clen + 1 >= sizeof(comp)) { err = -ENAMETOOLONG; goto fail; }
            comp[clen] = s[clen];
            clen++;
        }
        comp[clen] = 0;
        const char *rest = s + clen;
        while (*rest == '/') rest++;
        int has_more = (*rest != 0);
        if (zscmp(comp, ".") == 0) {
            if (zscpy(work, sizeof(work), rest) != 0) {
                err = -ENAMETOOLONG; goto fail;
            }
            continue;
        }
        if (zscmp(comp, "..") == 0) {
            if (depth == 0) {
                if (in_root) {
                    if (zscpy(work, sizeof(work), rest) != 0) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                    continue;
                }
                err = -EXDEV; goto fail;
            }
            long nfd = gate6(__NR_openat, cur_fd, (long)(uintptr_t)"..",
                             O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW,
                             0, 0, 0);
            if (nfd < 0) { err = (int)nfd; goto fail; }
            if (cur_owned) gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
            cur_fd = (int)nfd;
            cur_owned = 1;
            depth--;
            if (zscpy(work, sizeof(work), rest) != 0) {
                err = -ENAMETOOLONG; goto fail;
            }
            continue;
        }
        if (depth == 0 && zscmp(base_guest, "/") == 0) {
            char cand[260];
            size_t cl = zslen(comp);
            if (cl + 2 > sizeof(cand)) { err = -ENAMETOOLONG; goto fail; }
            cand[0] = '/';
            zmemcpy(cand + 1, comp, cl + 1);
            if (guest_is_bind_root(cand)) { err = -EXDEV; goto fail; }
        }
        int try_follow = has_more || follow_final;
        if (try_follow) {
            char linkbuf[ZD_MAX_PATH];
            long rl = gate6(__NR_readlinkat, cur_fd, (long)(uintptr_t)comp,
                            (long)(uintptr_t)linkbuf,
                            (long)(sizeof(linkbuf) - 1), 0, 0);
            if (rl > 0) {
                if (reject_symlinks) { err = -ELOOP; goto fail; }
                linkbuf[rl] = 0;
                if (no_magiclinks && zsncmp(linkbuf, "/proc", 5) == 0 &&
                    (linkbuf[5] == 0 || linkbuf[5] == '/')) {
                    err = -ELOOP; goto fail;
                }
                if (++links > ZD_MAX_LINKS) { err = -ELOOP; goto fail; }
                if (g_stats_enabled) g_stats.symlinks++;
                if (linkbuf[0] == '/') {
                    if (!in_root) { err = -EXDEV; goto fail; }
                    if (cur_owned) {
                        gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
                        cur_fd = base_fd;
                        cur_owned = 0;
                    }
                    depth = 0;
                    if (zscpy(work, sizeof(work), skip_slashes(linkbuf)) != 0) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                } else {
                    char tmp[ZD_MAX_PATH];
                    if (zscpy(tmp, sizeof(tmp), linkbuf) != 0) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                    if (*rest) {
                        if (zscat(tmp, sizeof(tmp), "/") != 0 ||
                            zscat(tmp, sizeof(tmp), rest) != 0) {
                            err = -ENAMETOOLONG; goto fail;
                        }
                    }
                    if (zscpy(work, sizeof(work), tmp) != 0) {
                        err = -ENAMETOOLONG; goto fail;
                    }
                }
                continue;
            }
        }
        if (!has_more) {
            if (out_ro) *out_ro = 0;
            if (out_owned) *out_owned = 1;
            if (cur_owned) {
                gate6(__NR_close, base_fd, 0, 0, 0, 0, 0);
                *out_dirfd = cur_fd;
            } else {
                *out_dirfd = base_fd;
            }
            return zscpy(out_name, out_cap, comp);
        }
        long nfd = gate6(__NR_openat, cur_fd, (long)(uintptr_t)comp,
                         O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW,
                         0, 0, 0);
        if (nfd < 0) { err = (int)nfd; goto fail; }
        if (cur_owned) gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
        cur_fd = (int)nfd;
        cur_owned = 1;
        depth++;
        if (zscpy(work, sizeof(work), rest) != 0) {
            err = -ENAMETOOLONG; goto fail;
        }
    }
fail:
    if (cur_owned) gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
    gate6(__NR_close, base_fd, 0, 0, 0, 0, 0);
    return err;
}

static int make_guest_abs(const char *base, const char *rel,
                          char *out, size_t cap)
{
    if (!rel || !*rel) return -ENOENT;
    if (rel[0] == '/') {
        if (zslen(rel) + 1 > cap) return -ENAMETOOLONG;
        return zscpy(out, cap, rel);
    }
    char tmp[ZD_MAX_PATH * 2];
    if (zscpy(tmp, sizeof(tmp), base && base[0] ? base : "/") != 0) return -ENAMETOOLONG;
    if (zscat(tmp, sizeof(tmp), "/") != 0 ||
        zscat(tmp, sizeof(tmp), rel) != 0) return -ENAMETOOLONG;
    // Do NOT lexically collapse ".." here: execve/execveat relative paths
    // must resolve symlinks component-by-component like the kernel, so
    // "symlink/../prog" follows "symlink" before applying "..".
    return zscpy(out, cap, tmp) != 0 ? -ENAMETOOLONG : 0;
}

#ifdef ZD_RESOLVE_RUST
/* ===== M3 resolve 分发函数（同名替代 oracle C）：转调 Rust 导出 zd_rs_* ===== */
#undef resolve_abs_ex
#undef resolve_abs
#undef fd_to_host_path
#undef fd_proc_path
#undef resolution_proc_path
#undef open_pinned_final
#undef open_final_atomic
#undef final_is_symlink_at
#undef fd_is_memfd
#undef host_path_to_guest
#undef capture_exec_guest_path
#undef fd_to_guest_path
#undef proc_comp_is
#undef proc_parse_fd_digits
#undef proc_fd_target_to_guest
#undef proc_fd_guest_path_parse
#undef proc_lex_trim_dots
#undef proc_fd_readlink_view
#undef proc_fd_dir_path_comp_is_magic
#undef proc_fd_dir_comp_is_magic
#undef proc_virtual_link_target_at
#undef proc_virtual_readlink_try
#undef cwd_to_guest_base
#undef guest_abs_for_at
#undef resolve_at_ex_flags_xdev
#undef resolve_at_ex_flags
#undef resolve_at_ex
#undef resolve_at
#undef guest_base_for_dirfd
#undef guest_matches_bind
#undef guest_is_under_any_bind
#undef guest_mount_index
#undef guest_is_bind_root
#undef guest_path_from_resolution
#undef resolve_rooted_ex
#undef make_guest_abs

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int resolve_abs_ex(const char *path, int follow_final, int reject_symlinks,
                          int no_magiclinks, int no_xdev,
                          int *out_dirfd, int *out_owned,
                          char *out_name, size_t out_cap, int *out_ro)
{
    return zd_rs_resolve_abs_ex(path, follow_final, reject_symlinks, no_magiclinks, no_xdev, out_dirfd, out_owned, out_name, out_cap, out_ro);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int resolve_abs(const char *path, int follow_final,
                       int *out_dirfd, int *out_owned,
                       char *out_name, size_t out_cap)
{
    return zd_rs_resolve_abs(path, follow_final, out_dirfd, out_owned, out_name, out_cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int fd_to_host_path(int fd, char *out, size_t cap)
{
    return zd_rs_fd_to_host_path(fd, out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int fd_proc_path(int fd, char *out, size_t cap)
{
    return zd_rs_fd_proc_path(fd, out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int resolution_proc_path(int dfd, const char *name, int with_name,
                                char *out, size_t cap)
{
    return zd_rs_resolution_proc_path(dfd, name, with_name, out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int open_pinned_final(int dfd, const char *name, int *out_fd)
{
    return zd_rs_open_pinned_final(dfd, name, out_fd);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static long open_final_atomic(int dfd, const char *name, int flags,
                              unsigned long mode, int follow, int *retry)
{
    return zd_rs_open_final_atomic(dfd, name, flags, mode, follow, retry);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int final_is_symlink_at(int dfd, const char *name)
{
    return zd_rs_final_is_symlink_at(dfd, name);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int fd_is_memfd(int fd)
{
    return zd_rs_fd_is_memfd(fd);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int host_path_to_guest(const char *host, char *out, size_t cap)
{
    return zd_rs_host_path_to_guest(host, out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int capture_exec_guest_path(int fd, const char *guest_path)
{
    return zd_rs_capture_exec_guest_path(fd, guest_path);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int fd_to_guest_path(int fd, char *out, size_t cap)
{
    return zd_rs_fd_to_guest_path(fd, out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int proc_comp_is(const char *p, size_t n, const char *lit)
{
    return zd_rs_proc_comp_is(p, n, lit);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int proc_parse_fd_digits(const char *s, size_t n, int *out_fd)
{
    return zd_rs_proc_parse_fd_digits(s, n, out_fd);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int proc_fd_target_to_guest(const char *raw, char *out, size_t cap,
                                   int *out_is_path, int *out_deleted)
{
    return zd_rs_proc_fd_target_to_guest(raw, out, cap, out_is_path, out_deleted);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int proc_fd_guest_path_parse(const char *abs, int *out_fd)
{
    return zd_rs_proc_fd_guest_path_parse(abs, out_fd);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int proc_lex_trim_dots(const char *in, char *out, size_t outsz)
{
    return zd_rs_proc_lex_trim_dots(in, out, outsz);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static long proc_fd_readlink_view(int pvfd, void *ubuf, size_t ubufsz)
{
    return zd_rs_proc_fd_readlink_view(pvfd, ubuf, ubufsz);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int proc_fd_dir_path_comp_is_magic(int dirfd, const char *comp,
                                          int *out_fd)
{
    return zd_rs_proc_fd_dir_path_comp_is_magic(dirfd, comp, out_fd);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int proc_fd_dir_comp_is_magic(const struct bind_ent *b, int dirfd,
                                     const char *comp, int *out_fd)
{
    return zd_rs_proc_fd_dir_comp_is_magic(b ? (int)(b - g_binds) : -1,
                                          dirfd, comp, out_fd);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int proc_virtual_link_target_at(int dirfd, const char *comp,
                                       char *out, size_t cap, int *out_err)
{
    return zd_rs_proc_virtual_link_target_at(dirfd, comp, out, cap, out_err);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static __attribute__((noinline)) int proc_virtual_readlink_try(
    int dirfd, const char *comp, void *ubuf, size_t ubufsz, long *out_ret)
{
    return zd_rs_proc_virtual_readlink_try(dirfd, comp, ubuf, ubufsz, out_ret);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int cwd_to_guest_base(char *out, size_t cap)
{
    return zd_rs_cwd_to_guest_base(out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int guest_abs_for_at(int dirfd, const char *path, char *out, size_t cap)
{
    return zd_rs_guest_abs_for_at(dirfd, path, out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int resolve_at_ex_flags_xdev(int dirfd, const char *path, int follow_final,
                                    int reject_symlinks, int no_magiclinks,
                                    int no_xdev,
                                    int *out_dirfd, int *out_owned,
                                    char *out_name, size_t out_cap, int *out_ro)
{
    return zd_rs_resolve_at_ex_flags_xdev(dirfd, path, follow_final, reject_symlinks, no_magiclinks, no_xdev, out_dirfd, out_owned, out_name, out_cap, out_ro);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int resolve_at_ex_flags(int dirfd, const char *path, int follow_final,
                               int reject_symlinks, int no_magiclinks,
                               int *out_dirfd, int *out_owned,
                               char *out_name, size_t out_cap, int *out_ro)
{
    return zd_rs_resolve_at_ex_flags(dirfd, path, follow_final, reject_symlinks, no_magiclinks, out_dirfd, out_owned, out_name, out_cap, out_ro);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int resolve_at_ex(int dirfd, const char *path, int follow_final,
                         int reject_symlinks,
                         int *out_dirfd, int *out_owned,
                         char *out_name, size_t out_cap, int *out_ro)
{
    return zd_rs_resolve_at_ex(dirfd, path, follow_final, reject_symlinks, out_dirfd, out_owned, out_name, out_cap, out_ro);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int resolve_at(int dirfd, const char *path, int follow_final,
                      int *out_dirfd, int *out_owned,
                      char *out_name, size_t out_cap, int *out_ro)
{
    return zd_rs_resolve_at(dirfd, path, follow_final, out_dirfd, out_owned, out_name, out_cap, out_ro);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int guest_base_for_dirfd(int dirfd, char *out, size_t cap)
{
    return zd_rs_guest_base_for_dirfd(dirfd, out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int guest_matches_bind(const char *gp, const char *bguest)
{
    return zd_rs_guest_matches_bind(gp, bguest);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int guest_is_under_any_bind(const char *gp)
{
    return zd_rs_guest_is_under_any_bind(gp);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int guest_mount_index(const char *gp)
{
    return zd_rs_guest_mount_index(gp);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int guest_is_bind_root(const char *gp)
{
    return zd_rs_guest_is_bind_root(gp);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int guest_path_from_resolution(int dfd, const char *name,
                                      char *out, size_t cap)
{
    return zd_rs_guest_path_from_resolution(dfd, name, out, cap);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int resolve_rooted_ex(int dirfd, int in_root, const char *path,
                             int follow_final, int reject_symlinks,
                             int no_magiclinks,
                             int *out_dirfd, int *out_owned,
                             char *out_name, size_t out_cap, int *out_ro)
{
    return zd_rs_resolve_rooted_ex(dirfd, in_root, path, follow_final, reject_symlinks, no_magiclinks, out_dirfd, out_owned, out_name, out_cap, out_ro);
}

/** 独立开发声明：本分发函数为本项目原创（M3 resolve Rust 桥）。 */
static int make_guest_abs(const char *base, const char *rel,
                          char *out, size_t cap)
{
    return zd_rs_make_guest_abs(base, rel, out, cap);
}

#endif /* ZD_RESOLVE_RUST */

struct mapped_obj {
    uint64_t base;
    uint64_t entry;
    uint64_t phdr;
    uint16_t phnum;
    uint16_t phent;
    uint64_t interp[64];
};

struct elf_plan {
    Elf64_Ehdr eh;
    Elf64_Phdr ph[ZD_MAX_PHDR];
    int is_exec;
    int has_interp;
    char interp[64];
    uint64_t min_v;
    uint64_t max_v;
    uint64_t span;
    uint64_t phdr_vaddr;
};

static uint64_t align_down_u(uint64_t v, uint64_t a)
{
    return v & ~(a - 1);
}

static uint64_t align_up_u(uint64_t v, uint64_t a)
{
    return (v + a - 1) & ~(a - 1);
}

static int syscall_err(long r)
{
    return ((unsigned long)r >= (unsigned long)-4095) ? (int)r : 0;
}

static void zmemcpy(void *dst, const void *src, size_t n)
{
    unsigned char *d = (unsigned char *)dst;
    const unsigned char *s = (const unsigned char *)src;
    for (size_t i = 0; i < n; i++) d[i] = s[i];
}

// Guest pointers are untrusted copy-from/to-user arguments: dereferencing a
// dangling/unmapped guest pointer directly would raise SIGSEGV inside the
// SIGSYS handler and kill the process instead of returning -EFAULT. Route all
// guest-memory reads/writes through process_vm_readv/writev on self, whose
// kernel copy checks fault safely.
struct zdsv_iovec_u {
    void *iov_base;
    size_t iov_len;
};

// Use this thread's own TID: after an in-process exec from a worker thread
// the dead group leader can remain as a zombie with no mm, so addressing
// process_vm_* by tgid would resolve to the zombie and fail EFAULT.
#ifdef ZD_EXEC_RUST
/* M4 exec Rust 桥（userptr 组）：oracle 原函数改名 *_oracle_c 保留编译；同名分发
 * 函数紧随定义之后转调 Rust（zd_rs_*，见 zd_exec_bridge.h）。 */
#define zdsv_user_read zdsv_user_read_oracle_c
#define zdsv_user_write zdsv_user_write_oracle_c
#endif /* ZD_EXEC_RUST */
static int zdsv_user_read(void *dst, const void *usrc, size_t len)
{
    if (len == 0) return 0;
    if (!usrc || !dst) return -EFAULT;
    struct zdsv_iovec_u li = { dst, len };
    struct zdsv_iovec_u ri = { (void *)usrc, len };
    long self_tid = gate6(ZD_NR_gettid, 0, 0, 0, 0, 0, 0);
    long n = gate6(__NR_process_vm_readv, self_tid, (long)(uintptr_t)&li, 1,
                   (long)(uintptr_t)&ri, 1, 0);
    return n == (long)len ? 0 : -EFAULT;
}

static int zdsv_user_write(void *udst, const void *src, size_t len)
{
    if (len == 0) return 0;
    if (!udst || !src) return -EFAULT;
    struct zdsv_iovec_u li = { (void *)src, len };
    struct zdsv_iovec_u ri = { udst, len };
    long self_tid = gate6(ZD_NR_gettid, 0, 0, 0, 0, 0, 0);
    long n = gate6(__NR_process_vm_writev, self_tid, (long)(uintptr_t)&li, 1,
                   (long)(uintptr_t)&ri, 1, 0);
    return n == (long)len ? 0 : -EFAULT;
}

#ifdef ZD_EXEC_RUST
#undef zdsv_user_read
#undef zdsv_user_write
/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static int zdsv_user_read(void *dst, const void *usrc, size_t len)
{
    return zd_rs_zdsv_user_read(dst, usrc, len);
}
/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static int zdsv_user_write(void *udst, const void *src, size_t len)
{
    return zd_rs_zdsv_user_write(udst, src, len);
}
#endif /* ZD_EXEC_RUST */

#ifdef ZD_VSEAT_RUST
/* M4.5 虚席 guest 桥 Rust 桥：oracle C 区（本文件 T35 A vseat 段原代码逐字符保留）
 * 逐函数改名为 <name>_oracle_c 保留编译作为 oracle 参照；调用点改经本区尾的同名
 * 分发函数进入 Rust（zd_rs_vseat_*，见 zd_vseat_bridge.h / rust/zd_sv/src/vseat.rs）。
 * 未定义 ZD_VSEAT_RUST 时（C oracle 构建）本段不生效，zd_sv.c 原样即 oracle。 */
#define vseat_cpu_relax vseat_cpu_relax_oracle_c
#define vseat_seat_read_state vseat_seat_read_state_oracle_c
#define vseat_seat_write_field vseat_seat_write_field_oracle_c
#define vseat_parse_pid_name vseat_parse_pid_name_oracle_c
#define vseat_parse_proc_stat vseat_parse_proc_stat_oracle_c
#define vseat_make_pid_stat_rel vseat_make_pid_stat_rel_oracle_c
#define vseat_pgid_session_status vseat_pgid_session_status_oracle_c
#define vseat_send_fg_signal vseat_send_fg_signal_oracle_c
#define vseat_seat_read_field vseat_seat_read_field_oracle_c
#define vseat_seat_u32_get vseat_seat_u32_get_oracle_c
#define vseat_seat_u32_set vseat_seat_u32_set_oracle_c
#define vseat_seat_eof_raw vseat_seat_eof_raw_oracle_c
#define vseat_seat_shared_readable vseat_seat_shared_readable_oracle_c
#define vseat_wait_ack vseat_wait_ack_oracle_c
#define vseat_current_pgid vseat_current_pgid_oracle_c
#define vseat_sig_ignored_or_blocked vseat_sig_ignored_or_blocked_oracle_c
#define vseat_check_bg_access vseat_check_bg_access_oracle_c
#define vseat_seat_eof_pending vseat_seat_eof_pending_oracle_c
#define vseat_poll_readable vseat_poll_readable_oracle_c
#define vseat_monotonic_ms vseat_monotonic_ms_oracle_c
#define vseat_recv_nonblock vseat_recv_nonblock_oracle_c
#define vseat_wait_recv_until vseat_wait_recv_until_oracle_c
#define vseat_fd_nonblock vseat_fd_nonblock_oracle_c
#define vseat_tiocin_q vseat_tiocin_q_oracle_c
#define vseat_discard_guest_input vseat_discard_guest_input_oracle_c
#define vseat_epoll_to_poll vseat_epoll_to_poll_oracle_c
#define vseat_poll_to_epoll vseat_poll_to_epoll_oracle_c
#define vseat_handle_ppoll_syscall vseat_handle_ppoll_syscall_oracle_c
#define vseat_epoll_read_fdinfo vseat_epoll_read_fdinfo_oracle_c
#define vseat_handle_epoll_syscall vseat_handle_epoll_syscall_oracle_c
#define vseat_read_core vseat_read_core_oracle_c
#define vseat_handle_read vseat_handle_read_oracle_c
#define vseat_handle_write vseat_handle_write_oracle_c
#define vseat_fill_fake_stat vseat_fill_fake_stat_oracle_c
#define vseat_fill_fake_statx vseat_fill_fake_statx_oracle_c
#define vseat_try_map_fd vseat_try_map_fd_oracle_c
#define vseat_proc_fd_path vseat_proc_fd_path_oracle_c
#define vseat_init vseat_init_oracle_c
#define vseat_seat_pre_exec vseat_seat_pre_exec_oracle_c
#define vseat_seat_remap_after_exec vseat_seat_remap_after_exec_oracle_c
#define vseat_guest_norm vseat_guest_norm_oracle_c
#define vseat_find_seat_stream_fd vseat_find_seat_stream_fd_oracle_c
#define vseat_open_seat_stream vseat_open_seat_stream_oracle_c
#define vseat_handle_ioctl vseat_handle_ioctl_oracle_c
#endif /* ZD_VSEAT_RUST */

/* ===== T35 A vseat guest-side minimal tty/seat bridge ===== */

static void vseat_cpu_relax(void)
{
#if defined(__aarch64__)
    __asm__ volatile("yield" ::: "memory");
#else
    __asm__ volatile("" ::: "memory");
#endif
}

static int vseat_seat_read_state(unsigned char out[64])
{
    if (!g_vseat.configured || !g_vseat.active || !g_vseat.map) return -EIO;
    volatile uint32_t *seq =
        (volatile uint32_t *)(g_vseat.map + ZD_VSEAT_OFF_SEQ);
    for (int attempt = 0; attempt < 1024; attempt++) {
        uint32_t s1 = __atomic_load_n(seq, __ATOMIC_ACQUIRE);
        if (s1 & 1u) {
            vseat_cpu_relax();
            continue;
        }
        volatile uint8_t *src = g_vseat.map + ZD_VSEAT_OFF_TERMIOS;
        for (size_t i = 0; i < 64; i++) out[i] = src[i];
        __atomic_thread_fence(__ATOMIC_ACQUIRE);
        uint32_t s2 = __atomic_load_n(seq, __ATOMIC_ACQUIRE);
        if (s1 == s2) return 0;
    }
    return -EIO;
}

static int vseat_seat_write_field(size_t off, const void *src, size_t len)
{
    if (!g_vseat.configured || !g_vseat.active || !g_vseat.map) return -EIO;
    if (off + len > ZD_VSEAT_PAGE_SIZE) return -EINVAL;
    uint32_t *lock = (uint32_t *)(g_vseat.map + ZD_VSEAT_OFF_LOCK);
    int got = 0;
    for (int attempt = 0; attempt < 10000; attempt++) {
        uint32_t expected = 0;
        if (__atomic_compare_exchange_n(lock, &expected, 1u, 0,
                                        __ATOMIC_ACQ_REL, __ATOMIC_RELAXED)) {
            got = 1;
            break;
        }
        vseat_cpu_relax();
    }
    if (!got) return -EBUSY;
    uint32_t *seq = (uint32_t *)(g_vseat.map + ZD_VSEAT_OFF_SEQ);
    uint32_t s = __atomic_load_n(seq, __ATOMIC_RELAXED);
    __atomic_store_n(seq, s + 1u, __ATOMIC_RELAXED);
    __atomic_thread_fence(__ATOMIC_RELEASE);
    volatile uint8_t *dst = g_vseat.map + off;
    const uint8_t *sp = (const uint8_t *)src;
    for (size_t i = 0; i < len; i++) dst[i] = sp[i];
    __atomic_thread_fence(__ATOMIC_RELEASE);
    __atomic_store_n(seq, s + 2u, __ATOMIC_RELEASE);
    __atomic_store_n(lock, 0u, __ATOMIC_RELEASE);
    return 0;
}

static int vseat_send_fg_signal(int sig);

struct zd_vseat_dirent64 {
    uint64_t d_ino;
    int64_t d_off;
    unsigned short d_reclen;
    unsigned char d_type;
    char d_name[];
};

static int vseat_parse_pid_name(const char *name)
{
    if (!name || !*name) return -1;
    long v = 0;
    int digits = 0;
    for (size_t i = 0; name[i]; i++) {
        if (name[i] < '0' || name[i] > '9') return -1;
        v = v * 10 + (name[i] - '0');
        digits++;
        if (digits > 9 || v > 2147483647L) return -1;
    }
    return digits > 0 ? (int)v : -1;
}

static int vseat_parse_proc_stat(const char *buf, long n, int *pgrp, int *sid)
{
    long end = -1;
    for (long i = 0; i < n; i++) {
        if (buf[i] == ')') end = i;
    }
    if (end < 0 || end + 2 >= n) return -1;
    long i = end + 2;
    while (i < n && buf[i] != ' ') i++; /* state */
    int vals[3] = {0, 0, 0};
    for (int f = 0; f < 3; f++) {
        while (i < n && buf[i] == ' ') i++;
        long v = 0;
        int any = 0;
        while (i < n && buf[i] >= '0' && buf[i] <= '9') {
            v = v * 10 + (buf[i] - '0');
            any = 1;
            i++;
        }
        if (!any || v > 2147483647L) return -1;
        vals[f] = (int)v;
    }
    *pgrp = vals[1];
    *sid = vals[2];
    return 0;
}

static int vseat_make_pid_stat_rel(char *out, size_t cap, int pid)
{
    char digits[16];
    int nd = 0;
    unsigned int v = (unsigned int)pid;
    if (pid <= 0) return -1;
    while (v > 0 && nd < (int)sizeof(digits)) {
        digits[nd++] = (char)('0' + (v % 10u));
        v /= 10u;
    }
    if (v != 0 || nd + 6 > (int)cap) return -1;
    int k = 0;
    for (int i = nd - 1; i >= 0; i--) out[k++] = digits[i];
    out[k++] = '/';
    out[k++] = 's';
    out[k++] = 't';
    out[k++] = 'a';
    out[k++] = 't';
    out[k] = '\0';
    return 0;
}

/* 0 = no such process group, 1 = group has a member in our current session,
 * 2 = group exists only outside our session (or attribution could not be
 * verified; callers must reject). Scans host /proc via raw gate syscalls so
 * the guest's own /proc path virtualization cannot alter the answer. */
static int vseat_pgid_session_status(int pgid)
{
    if (pgid <= 1) return 0;
    long sid_l = gate6(__NR_getsid, 0, 0, 0, 0, 0, 0);
    if (sid_l <= 1) return 2;
    int want_sid = (int)sid_l;
    long dfd = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)"/proc",
                     O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (dfd < 0) return 2;
    int in_session = 0;
    int other = 0;
    unsigned char buf[4096] __attribute__((aligned(8)));
    for (;;) {
        long n = gate6(ZD_NR_getdents64, dfd, (long)(uintptr_t)buf,
                       sizeof(buf), 0, 0, 0);
        if (n < 0) {
            if (n == -EINTR) continue;
            other = 1;
            break;
        }
        if (n == 0) break;
        long off = 0;
        while (off < n) {
            struct zd_vseat_dirent64 *de =
                (struct zd_vseat_dirent64 *)(buf + off);
            if (de->d_reclen == 0 || off + (long)de->d_reclen > n) break;
            int pid = vseat_parse_pid_name(de->d_name);
            if (pid > 0) {
                char rel[32];
                if (vseat_make_pid_stat_rel(rel, sizeof(rel), pid) != 0) {
                    off += de->d_reclen;
                    continue;
                }
                long pfd = gate6(__NR_openat, (long)dfd,
                                 (long)(uintptr_t)rel,
                                 O_RDONLY | O_CLOEXEC, 0, 0, 0);
                if (pfd >= 0) {
                    char sb[512];
                    long sr = gate6(__NR_read, pfd, (long)(uintptr_t)sb,
                                    sizeof(sb), 0, 0, 0);
                    (void)gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
                    if (sr > 0) {
                        int pg = 0, sid = 0;
                        if (vseat_parse_proc_stat(sb, sr, &pg, &sid) == 0 &&
                            pg == pgid) {
                            if (sid == want_sid)
                                in_session = 1;
                            else
                                other = 1;
                        }
                    }
                }
            }
            off += de->d_reclen;
        }
        if (in_session) break;
    }
    (void)gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
    if (in_session) return 1;
    if (other) return 2;
    return 0;
}

static int vseat_send_fg_signal(int sig)
{
    unsigned char buf[64];
    int rr = vseat_seat_read_state(buf);
    if (rr != 0) return rr;
    int32_t pgid = 0;
    zmemcpy(&pgid, buf + 48, sizeof(pgid));
    if (pgid <= 1) return 0;
    int status = vseat_pgid_session_status(pgid);
    if (status != 1) return status == 2 ? -EPERM : -ESRCH;
    long kr = gate6(__NR_kill, -(long)pgid, (long)sig, 0, 0, 0, 0);
    if (kr < 0) return (int)kr;
    return 0;
}

static int vseat_seat_read_field(size_t off, void *dst, size_t len)
{
    if (!g_vseat.configured || !g_vseat.active || !g_vseat.map) return -EIO;
    if (off + len > ZD_VSEAT_PAGE_SIZE) return -EINVAL;
    volatile uint32_t *seq =
        (volatile uint32_t *)(g_vseat.map + ZD_VSEAT_OFF_SEQ);
    for (int attempt = 0; attempt < 1024; attempt++) {
        uint32_t s1 = __atomic_load_n(seq, __ATOMIC_ACQUIRE);
        if (s1 & 1u) {
            vseat_cpu_relax();
            continue;
        }
        volatile uint8_t *src = g_vseat.map + off;
        uint8_t *dp = (uint8_t *)dst;
        for (size_t i = 0; i < len; i++) dp[i] = src[i];
        __atomic_thread_fence(__ATOMIC_ACQUIRE);
        uint32_t s2 = __atomic_load_n(seq, __ATOMIC_ACQUIRE);
        if (s1 == s2) return 0;
    }
    return -EIO;
}

static long long vseat_monotonic_ms(void);

static int vseat_seat_u32_get(size_t off, uint32_t *out)
{
    uint32_t v = 0;
    int rr = vseat_seat_read_field(off, &v, sizeof(v));
    if (rr != 0) return rr;
    *out = v;
    return 0;
}

static int vseat_seat_u32_set(size_t off, uint32_t v)
{
    return vseat_seat_write_field(off, &v, sizeof(v));
}

static int vseat_seat_eof_raw(uint32_t *seq, uint32_t *ack)
{
    uint8_t raw[ZD_VSEAT_EOF_FIELDS_SIZE];
    int rr = vseat_seat_read_field(ZD_VSEAT_OFF_EOF_SEQ, raw, sizeof(raw));
    if (rr != 0) return rr < 0 ? rr : -EIO;
    zmemcpy(seq, raw, sizeof(*seq));
    zmemcpy(ack, raw + 4, sizeof(*ack));
    return 0;
}

/* 1 = shared page shows readable input (canonical pending bytes or an
 * unconsumed empty-buffer VEOF event), 0 = none, negative errno = fail closed. */
static int vseat_seat_shared_readable(void)
{
    uint32_t pending = 0;
    int rr = vseat_seat_u32_get(ZD_VSEAT_OFF_PENDING_LEN, &pending);
    if (rr != 0) return rr;
    if (pending != 0) return 1;
    uint32_t seq = 0, ack = 0;
    rr = vseat_seat_eof_raw(&seq, &ack);
    if (rr != 0) return rr;
    return seq != ack ? 1 : 0;
}

static int vseat_wait_ack(size_t seq_off, size_t ack_off, uint32_t want,
                          int timeout_ms)
{
    long long deadline = vseat_monotonic_ms();
    if (deadline < 0) return -EIO;
    deadline += (long long)timeout_ms;
    for (;;) {
        uint32_t ack = 0;
        int rr = vseat_seat_u32_get(ack_off, &ack);
        if (rr != 0) return rr;
        if (ack == want) return 0;
        long long now = vseat_monotonic_ms();
        if (now < 0) return -EIO;
        if (now >= deadline) return -EIO;
        struct { long tv_sec; long tv_nsec; } ts;
        ts.tv_sec = 0;
        ts.tv_nsec = 2 * 1000000L;
        (void)gate6(__NR_nanosleep, (long)(uintptr_t)&ts, 0, 0, 0, 0, 0);
    }
}

static int vseat_current_pgid(void)
{
    long pg = gate6(__NR_getpgid, 0, 0, 0, 0, 0, 0);
    return pg > 0 ? (int)pg : -1;
}

/* True when the guest has SIG_IGN or the signal blocked in this thread. */
static int vseat_sig_ignored_or_blocked(int sig, const ucontext_t *uc)
{
    if (sig <= 0 || sig > 64) return 0;
    if (g_guest_sigacts[sig].handler == (uintptr_t)SIG_IGN) return 1;
    if (uc) {
        unsigned long sm = 0;
        zmemcpy(&sm, (const void *)&uc->uc_sigmask, sizeof(sm));
        if (sm & (1UL << (sig - 1))) return 1;
    }
    return 0;
}

/* Returns 0 if allowed, -EIO if fail-closed for an ignored/blocked SIGTTIN,
 * -EINTR after signaling the calling process group to stop. */
static int vseat_check_bg_access(const unsigned char st[64], int writing,
                                 const ucontext_t *uc)
{
    int32_t fg = 0;
    zmemcpy(&fg, st + 48, sizeof(fg));
    if (fg <= 1) return 0;
    int my = vseat_current_pgid();
    if (my <= 1 || my == (int)fg) return 0;
    int sig = writing ? SIGTTOU : SIGTTIN;
    if (vseat_sig_ignored_or_blocked(sig, uc)) {
        return writing ? 0 : -EIO;
    }
    (void)gate6(__NR_kill, -(long)my, (long)sig, 0, 0, 0, 0);
    return -EINTR;
}

/* 1 = one pending empty-buffer VEOF consumed, 0 = none, negative errno =
 * fail-closed seat read/ack failure (never report failure as "no EOF"). */
static int vseat_seat_eof_pending(void)
{
    uint8_t raw[ZD_VSEAT_EOF_FIELDS_SIZE];
    int rr = vseat_seat_read_field(ZD_VSEAT_OFF_EOF_SEQ, raw, sizeof(raw));
    if (rr != 0) return rr < 0 ? rr : -EIO;
    uint32_t seq = 0, ack = 0;
    zmemcpy(&seq, raw, sizeof(seq));
    zmemcpy(&ack, raw + 4, sizeof(ack));
    if (seq == ack) return 0;
    /* Consume exactly one published empty-buffer VEOF event per read(0)==0.
     * Advancing ack by one (not jumping to seq) preserves N queued EOF
     * events as N zero-length reads instead of coalescing them. */
    uint32_t next = ack + 1u;
    rr = vseat_seat_write_field(ZD_VSEAT_OFF_EOF_ACK, &next, sizeof(next));
    if (rr != 0) return rr < 0 ? rr : -EIO;
    return 1;
}

struct zd_vseat_pollfd {
    int fd;
    short events;
    short revents;
};
struct zd_vseat_timespec {
    long tv_sec;
    long tv_nsec;
};

/* 1 readable, 0 timeout, negative errno on interruption/error. */
static int vseat_poll_readable(int fd, int timeout_ms)
{
    struct zd_vseat_pollfd p;
    p.fd = fd;
    p.events = 1; /* POLLIN */
    p.revents = 0;
    struct zd_vseat_timespec ts;
    if (timeout_ms < 0) timeout_ms = 0;
    ts.tv_sec = timeout_ms / 1000;
    ts.tv_nsec = (long)(timeout_ms % 1000) * 1000000L;
    long r = gate6(__NR_ppoll, (long)(uintptr_t)&p, 1,
                   (long)(uintptr_t)&ts, 0, 0, 0);
    if (r < 0) return (int)r;
    return r > 0 ? 1 : 0;
}

static long long vseat_monotonic_ms(void)
{
    struct zd_vseat_timespec ts;
    ts.tv_sec = 0;
    ts.tv_nsec = 0;
    long r = gate6(__NR_clock_gettime, CLOCK_MONOTONIC,
                   (long)(uintptr_t)&ts, 0, 0, 0, 0);
    if (r != 0) return -1;
    return (long long)ts.tv_sec * 1000LL + (long long)(ts.tv_nsec / 1000000L);
}

static long vseat_recv_nonblock(int fd, void *buf, size_t count)
{
    long r = gate6(__NR_recvfrom, fd, (long)(uintptr_t)buf, (long)count,
                   MSG_DONTWAIT, 0, 0);
    if (r == -EAGAIN || r == -EWOULDBLOCK) return -EAGAIN;
    return r;
}

/* Wait for one non-blocking recv until an absolute monotonic deadline. A
 * poll-readable wake can be consumed by another reader/thread before our
 * recvfrom; MSG_DONTWAIT turns that into EAGAIN and we keep waiting only for
 * the remaining time instead of blocking forever past VTIME. */
static long vseat_wait_recv_until(int fd, void *buf, size_t count,
                                  long long deadline_ms, int *timed_out)
{
    *timed_out = 0;
    for (;;) {
        long long now = vseat_monotonic_ms();
        if (now < 0) return -EIO;
        long long rem = deadline_ms - now;
        if (rem <= 0) {
            *timed_out = 1;
            return -EAGAIN;
        }
        int slice = rem > 1000 ? 1000 : (int)rem;
        int pr = vseat_poll_readable(fd, slice);
        if (pr < 0) return pr;
        if (pr == 0) continue;
        long r = vseat_recv_nonblock(fd, buf, count);
        if (r == -EAGAIN) continue;
        return r;
    }
}

#ifndef POLLIN
#define POLLIN 0x0001
#define POLLPRI 0x0002
#define POLLOUT 0x0004
#define POLLERR 0x0008
#define POLLHUP 0x0010
#define POLLRDNORM 0x0040
#define POLLWRNORM 0x0100
#define POLLRDHUP 0x2000
#endif
#define ZD_EPOLLIN 0x001u
#define ZD_EPOLLPRI 0x002u
#define ZD_EPOLLOUT 0x004u
#define ZD_EPOLLERR 0x008u
#define ZD_EPOLLHUP 0x010u
#define ZD_EPOLLRDHUP 0x2000u
#define ZD_VSEAT_MAX_POLL_FDS 4096
#define ZD_VSEAT_MAX_EPOLL_ENTRIES 128
#if defined(__x86_64__)
#define ZD_VSEAT_EPOLL_EVENT_SIZE 12u
struct zd_vseat_epoll_event {
    uint32_t events;
    uint64_t data;
} __attribute__((packed));
#else
/* Linux arm64 (and most non-x86_64) keeps 4 bytes of padding between
 * events and data; x86_64 is the packed-12 exception in the kernel UAPI. */
#define ZD_VSEAT_EPOLL_EVENT_SIZE 16u
struct zd_vseat_epoll_event {
    uint32_t events;
    uint32_t pad;
    uint64_t data;
};
#endif
_Static_assert(sizeof(struct zd_vseat_epoll_event) == ZD_VSEAT_EPOLL_EVENT_SIZE,
               "epoll_event kernel UAPI ABI");

struct zd_vseat_epoll_entry {
    int fd;
    uint32_t events;
    uint64_t data;
};

static int vseat_fd_nonblock(int fd)
{
    long fl = gate6(__NR_fcntl, fd, F_GETFL, 0, 0, 0, 0);
    return fl >= 0 && (fl & O_NONBLOCK) ? 1 : 0;
}

/* TIOCINQ/FIONREAD for a seat fd: bytes queued in the kernel socket receive
 * buffer (host feed data) + canonical pending bytes published in the seat
 * shared page + one readable unit for an unconsumed empty-buffer VEOF. */
static long vseat_tiocin_q(int fd, void *arg)
{
    if (!arg) return -EFAULT;
    int avail = 0;
    long r = gate6(__NR_ioctl, fd, FIONREAD,
                   (long)(uintptr_t)&avail, 0, 0, 0);
    if (r < 0) return r;
    if (avail < 0) avail = 0;
    uint32_t pending = 0;
    int rr = vseat_seat_u32_get(ZD_VSEAT_OFF_PENDING_LEN, &pending);
    if (rr != 0) return rr;
    uint32_t seq = 0, ack = 0;
    rr = vseat_seat_eof_raw(&seq, &ack);
    if (rr != 0) return rr;
    unsigned long long total = (unsigned long long)avail +
                               (unsigned long long)pending +
                               (seq != ack ? 1ULL : 0ULL);
    int out = total > 0x7fffffffull ? 0x7fffffff : (int)total;
    if (zdsv_user_write(arg, &out, sizeof(out)) != 0) return -EFAULT;
    return 0;
}

static long vseat_discard_guest_input(int fd)
{
    unsigned char tmp[512];
    for (;;) {
        long r = gate6(__NR_recvfrom, fd, (long)(uintptr_t)tmp,
                       (long)sizeof(tmp), MSG_DONTWAIT, 0, 0);
        if (r > 0) continue;
        if (r == 0) return 0;
        if (r == -EAGAIN || r == -EWOULDBLOCK || r == -EINTR) return 0;
        return r;
    }
}

static short vseat_epoll_to_poll(uint32_t ev)
{
    short p = 0;
    if (ev & ZD_EPOLLIN) p |= POLLIN;
    if (ev & ZD_EPOLLPRI) p |= POLLPRI;
    if (ev & ZD_EPOLLOUT) p |= POLLOUT;
    if (ev & ZD_EPOLLRDHUP) p |= POLLRDHUP;
    return p;
}

static uint32_t vseat_poll_to_epoll(short revents, uint32_t want)
{
    uint32_t ev = 0;
    if ((revents & (POLLIN | POLLRDNORM)) && (want & ZD_EPOLLIN))
        ev |= ZD_EPOLLIN;
    if ((revents & POLLPRI) && (want & ZD_EPOLLPRI))
        ev |= ZD_EPOLLPRI;
    if ((revents & (POLLOUT | POLLWRNORM)) && (want & ZD_EPOLLOUT))
        ev |= ZD_EPOLLOUT;
    if (revents & POLLERR) ev |= ZD_EPOLLERR;
    if (revents & POLLHUP) ev |= ZD_EPOLLHUP;
    if ((revents & (POLLRDHUP | POLLHUP)) && (want & ZD_EPOLLRDHUP))
        ev |= ZD_EPOLLRDHUP;
    return ev;
}

static long vseat_handle_ppoll_syscall(long fds_u, long nfds_l, long tmo_u,
                                       long sig_u, long sigsize, int *handled)
{
    *handled = 0;
    if (!g_vseat.configured) return 0;
    if (nfds_l <= 0 || nfds_l > ZD_VSEAT_MAX_POLL_FDS) return 0;
    size_t nfds = (size_t)nfds_l;
    size_t bytes = nfds * sizeof(struct zd_vseat_pollfd);
    size_t map_len = (bytes + ZD_VSEAT_PAGE_SIZE - 1) & ~(size_t)(ZD_VSEAT_PAGE_SIZE - 1);
    long mp = gate6(__NR_mmap, 0, (long)map_len, PROT_READ | PROT_WRITE,
                    MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (mp < 0 && mp > -4096) return 0;
    struct zd_vseat_pollfd *arr = (struct zd_vseat_pollfd *)(uintptr_t)mp;
    if (zdsv_user_read(arr, (const void *)(uintptr_t)fds_u, bytes) != 0) {
        (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
        return 0;
    }
    int have_seat = 0;
    int want_shared = 0;
    for (size_t i = 0; i < nfds; i++) {
        arr[i].revents = 0;
        if (arr[i].fd >= 0 && vseat_fd_is_seat(arr[i].fd)) {
            have_seat = 1;
            if (arr[i].events & (POLLIN | POLLRDNORM)) want_shared = 1;
        }
    }
    if (!have_seat) {
        (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
        return 0;
    }
    *handled = 1;
    if (!g_vseat.active || g_vseat.failed) {
        (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
        return -EIO;
    }
    struct zd_vseat_timespec tspec;
    long long deadline = -1;
    if (tmo_u) {
        if (zdsv_user_read(&tspec, (const void *)(uintptr_t)tmo_u,
                           sizeof(tspec)) != 0) {
            (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
            return -EFAULT;
        }
        if (tspec.tv_sec < 0 || tspec.tv_nsec < 0 ||
            tspec.tv_nsec >= 1000000000L) {
            (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
            return -EINVAL;
        }
        long long now = vseat_monotonic_ms();
        if (now < 0) {
            (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
            return -EIO;
        }
        long long sec = tspec.tv_sec > 1000000000L ? 1000000000L : tspec.tv_sec;
        long long ms = sec * 1000LL + (tspec.tv_nsec + 999999L) / 1000000L;
        deadline = now + ms;
    }
    unsigned long setv = 0;
    int use_sig = 0;
    if (sig_u) {
        if (sigsize != (long)sizeof(setv)) {
            (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
            return -EINVAL;
        }
        if (zdsv_user_read(&setv, (const void *)(uintptr_t)sig_u,
                           sizeof(setv)) != 0) {
            (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
            return -EFAULT;
        }
        setv &= ~(1UL << (SIGSYS - 1));
        use_sig = 1;
    }
    long res = 0;
    for (;;) {
        int shared = 0;
        if (want_shared) {
            shared = vseat_seat_shared_readable();
            if (shared < 0) {
                res = shared;
                break;
            }
        }
        long long now = vseat_monotonic_ms();
        if (now < 0) {
            res = -EIO;
            break;
        }
        int slice = 0;
        if (deadline < 0) {
            slice = shared > 0 ? 0 : 10;
        } else {
            long long rem = deadline - now;
            if (rem <= 0) slice = 0;
            else if (shared > 0) slice = 0;
            else slice = rem > 10 ? 10 : (int)rem;
        }
        for (size_t i = 0; i < nfds; i++) arr[i].revents = 0;
        struct zd_vseat_timespec st;
        st.tv_sec = slice / 1000;
        st.tv_nsec = (long)(slice % 1000) * 1000000L;
        long kr = gate6(__NR_ppoll, (long)(uintptr_t)arr, nfds_l,
                        (long)(uintptr_t)&st,
                        use_sig ? (long)(uintptr_t)&setv : 0,
                        use_sig ? (long)sizeof(setv) : 0, 0);
        if (kr < 0) {
            res = kr;
            break;
        }
        long ready = 0;
        for (size_t i = 0; i < nfds; i++) {
            if (arr[i].fd >= 0 && vseat_fd_is_seat(arr[i].fd) &&
                (arr[i].events & (POLLIN | POLLRDNORM))) {
                if (shared > 0) arr[i].revents |= POLLIN;
                if (arr[i].revents & (POLLHUP | POLLERR))
                    arr[i].revents |= POLLIN;
            }
            if (arr[i].revents != 0) ready++;
        }
        if (ready > 0) {
            res = ready;
            break;
        }
        long long after = vseat_monotonic_ms();
        if (after < 0) {
            res = -EIO;
            break;
        }
        if (deadline >= 0 && after >= deadline) {
            res = 0;
            break;
        }
    }
    if (res >= 0) {
        if (zdsv_user_write((void *)(uintptr_t)fds_u, arr, bytes) != 0)
            res = -EFAULT;
    }
    (void)gate6(__NR_munmap, mp, (long)map_len, 0, 0, 0, 0);
    return res;
}

static int vseat_epoll_read_fdinfo(int epfd, struct zd_vseat_epoll_entry *ents,
                                   int cap, int *count)
{
    *count = 0;
    if (epfd < 0) return -1;
    char path[48];
    static const char pfx[] = "/proc/self/fdinfo/";
    size_t o = 0;
    for (size_t i = 0; i < sizeof(pfx) - 1u; i++) path[o++] = pfx[i];
    char digits[16];
    int nd = 0;
    unsigned int v = (unsigned int)epfd;
    do {
        digits[nd++] = (char)('0' + (v % 10u));
        v /= 10u;
    } while (v != 0u && nd < (int)sizeof(digits));
    while (nd > 0) path[o++] = digits[--nd];
    path[o] = '\0';
    long fd = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)path,
                    O_RDONLY | O_CLOEXEC, 0, 0, 0);
    if (fd < 0) return -1;
    long mp = gate6(__NR_mmap, 0, ZD_VSEAT_PAGE_SIZE, PROT_READ | PROT_WRITE,
                    MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (mp < 0 && mp > -4096) {
        (void)gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return -1;
    }
    char *buf = (char *)(uintptr_t)mp;
    size_t off = 0;
    for (;;) {
        if (off >= ZD_VSEAT_PAGE_SIZE - 1u) break;
        long n = gate6(__NR_read, fd, (long)(uintptr_t)(buf + off),
                       (long)(ZD_VSEAT_PAGE_SIZE - 1u - off), 0, 0, 0);
        if (n < 0) {
            if (n == -EINTR) continue;
            break;
        }
        if (n == 0) break;
        off += (size_t)n;
    }
    (void)gate6(__NR_close, fd, 0, 0, 0, 0, 0);
    buf[off] = '\0';
    int found = 0;
    char *p = buf;
    while (*p && found < cap) {
        char *line_end = p;
        while (*line_end && *line_end != '\n') line_end++;
        /* Locate "tfd:" within this line. */
        char *q = p;
        while (q + 4 <= line_end && !(q[0] == 't' && q[1] == 'f' && q[2] == 'd' && q[3] == ':'))
            q++;
        if (q + 4 <= line_end) {
            q += 4;
            while (q < line_end && *q == ' ') q++;
            int tfd = 0;
            int any = 0;
            while (q < line_end && *q >= '0' && *q <= '9') {
                tfd = tfd * 10 + (*q - '0');
                any = 1;
                q++;
            }
            char *evp = q;
            while (evp + 7 <= line_end &&
                   !(evp[0] == 'e' && evp[1] == 'v' && evp[2] == 'e' && evp[3] == 'n' &&
                     evp[4] == 't' && evp[5] == 's' && evp[6] == ':'))
                evp++;
            if (any && evp + 7 <= line_end) {
                evp += 7;
                while (evp < line_end && *evp == ' ') evp++;
                uint32_t ev = 0;
                int evany = 0;
                while (evp < line_end) {
                    int c = *evp;
                    int d;
                    if (c >= '0' && c <= '9') d = c - '0';
                    else if (c >= 'a' && c <= 'f') d = c - 'a' + 10;
                    else if (c >= 'A' && c <= 'F') d = c - 'A' + 10;
                    else break;
                    ev = (ev << 4) | (uint32_t)d;
                    evany = 1;
                    evp++;
                }
                char *dp = evp;
                while (dp + 5 <= line_end &&
                       !(dp[0] == 'd' && dp[1] == 'a' && dp[2] == 't' && dp[3] == 'a' && dp[4] == ':'))
                    dp++;
                if (evany && dp + 5 <= line_end) {
                    dp += 5;
                    while (dp < line_end && *dp == ' ') dp++;
                    uint64_t data = 0;
                    int dany = 0;
                    while (dp < line_end) {
                        int c = *dp;
                        int d;
                        if (c >= '0' && c <= '9') d = c - '0';
                        else if (c >= 'a' && c <= 'f') d = c - 'a' + 10;
                        else if (c >= 'A' && c <= 'F') d = c - 'A' + 10;
                        else break;
                        data = (data << 4) | (uint64_t)d;
                        dany = 1;
                        dp++;
                    }
                    if (dany) {
                        ents[found].fd = tfd;
                        ents[found].events = ev;
                        ents[found].data = data;
                        found++;
                    }
                }
            }
        }
        if (!*line_end) break;
        p = line_end + 1;
    }
    (void)gate6(__NR_munmap, mp, ZD_VSEAT_PAGE_SIZE, 0, 0, 0, 0);
    *count = found;
    return found > 0 ? 0 : -1;
}

static long vseat_handle_epoll_syscall(long epfd_l, long events_u,
                                       long maxevents_l, long timeout_arg,
                                       long sig_u, long sigsize, int is_pwait2,
                                       int *handled)
{
    *handled = 0;
    if (!g_vseat.configured) return 0;
    int epfd = (int)epfd_l;
    if (epfd < 0 || is_internal_fd(epfd)) return 0;
    struct zd_vseat_epoll_entry ents[ZD_VSEAT_MAX_EPOLL_ENTRIES];
    int nent = 0;
    if (vseat_epoll_read_fdinfo(epfd, ents, ZD_VSEAT_MAX_EPOLL_ENTRIES, &nent) != 0)
        return 0;
    int have_seat = 0;
    int any_seat_in = 0;
    for (int i = 0; i < nent; i++) {
        if (ents[i].fd >= 0 && vseat_fd_is_seat(ents[i].fd)) {
            have_seat = 1;
            if (ents[i].events & ZD_EPOLLIN) any_seat_in = 1;
        }
    }
    if (!have_seat) return 0;
    *handled = 1;
    if (!g_vseat.active || g_vseat.failed) return -EIO;
    if (maxevents_l <= 0) return -EINVAL;
    size_t maxevents = maxevents_l > 1000000L ? 1000000u : (size_t)maxevents_l;
    if (!events_u) return -EFAULT;
    long long deadline = -1;
    if (is_pwait2) {
        if (timeout_arg) {
            struct zd_vseat_timespec ts;
            if (zdsv_user_read(&ts, (const void *)(uintptr_t)timeout_arg,
                               sizeof(ts)) != 0)
                return -EFAULT;
            if (ts.tv_sec < 0 || ts.tv_nsec < 0 || ts.tv_nsec >= 1000000000L)
                return -EINVAL;
            long long now = vseat_monotonic_ms();
            if (now < 0) return -EIO;
            long long sec = ts.tv_sec > 1000000000L ? 1000000000L : ts.tv_sec;
            deadline = now + sec * 1000LL +
                       (ts.tv_nsec + 999999L) / 1000000L;
        }
    } else {
        int tms = (int)timeout_arg;
        if (tms >= 0) {
            long long now = vseat_monotonic_ms();
            if (now < 0) return -EIO;
            deadline = now + (long long)tms;
        }
    }
    unsigned long setv = 0;
    int use_sig = 0;
    if (sig_u) {
        if (sigsize != (long)sizeof(setv)) return -EINVAL;
        if (zdsv_user_read(&setv, (const void *)(uintptr_t)sig_u,
                           sizeof(setv)) != 0)
            return -EFAULT;
        setv &= ~(1UL << (SIGSYS - 1));
        use_sig = 1;
    }
    struct zd_vseat_pollfd pfds[ZD_VSEAT_MAX_EPOLL_ENTRIES];
    for (int i = 0; i < nent; i++) {
        pfds[i].fd = ents[i].fd;
        pfds[i].events = ents[i].fd >= 0 && vseat_fd_is_seat(ents[i].fd)
                             ? (short)(vseat_epoll_to_poll(ents[i].events) |
                                       (ents[i].events & ZD_EPOLLIN
                                            ? (POLLIN | POLLRDNORM)
                                            : 0) |
                                       POLLHUP | POLLERR)
                             : vseat_epoll_to_poll(ents[i].events);
        pfds[i].revents = 0;
    }
    long res = 0;
    for (;;) {
        int shared = 0;
        if (any_seat_in) {
            shared = vseat_seat_shared_readable();
            if (shared < 0) { res = shared; break; }
        }
        long long now = vseat_monotonic_ms();
        if (now < 0) { res = -EIO; break; }
        int slice = 0;
        if (deadline < 0) slice = shared > 0 ? 0 : 10;
        else {
            long long rem = deadline - now;
            if (rem <= 0) slice = 0;
            else if (shared > 0) slice = 0;
            else slice = rem > 10 ? 10 : (int)rem;
        }
        for (int i = 0; i < nent; i++) pfds[i].revents = 0;
        struct zd_vseat_timespec st;
        st.tv_sec = slice / 1000;
        st.tv_nsec = (long)(slice % 1000) * 1000000L;
        long kr = gate6(__NR_ppoll, (long)(uintptr_t)pfds, (long)nent,
                        (long)(uintptr_t)&st,
                        use_sig ? (long)(uintptr_t)&setv : 0,
                        use_sig ? (long)sizeof(setv) : 0, 0);
        if (kr < 0) { res = kr; break; }
        int ready = 0;
        for (int i = 0; i < nent; i++) {
            if (pfds[i].fd >= 0 && vseat_fd_is_seat(pfds[i].fd) &&
                (ents[i].events & ZD_EPOLLIN)) {
                if (shared > 0) pfds[i].revents |= POLLIN;
                if (pfds[i].revents & (POLLHUP | POLLERR))
                    pfds[i].revents |= POLLIN;
            }
            if (pfds[i].revents != 0) ready++;
        }
        if (ready > 0) { res = ready; break; }
        long long after = vseat_monotonic_ms();
        if (after < 0) { res = -EIO; break; }
        if (deadline >= 0 && after >= deadline) { res = 0; break; }
    }
    if (res > 0) {
        size_t cap = maxevents < (size_t)ZD_VSEAT_MAX_EPOLL_ENTRIES
                         ? maxevents
                         : (size_t)ZD_VSEAT_MAX_EPOLL_ENTRIES;
        struct zd_vseat_epoll_event out[ZD_VSEAT_MAX_EPOLL_ENTRIES];
        size_t cnt = 0;
        for (int i = 0; i < nent && cnt < cap; i++) {
            if (pfds[i].revents == 0) continue;
            uint32_t ev = vseat_poll_to_epoll(pfds[i].revents, ents[i].events);
            if (ev == 0) continue;
            out[cnt].events = ev;
#if !defined(__x86_64__)
            out[cnt].pad = 0;
#endif
            out[cnt].data = ents[i].data;
            cnt++;
        }
        if (cnt > 0) {
            if (zdsv_user_write((void *)(uintptr_t)events_u, out,
                                cnt * sizeof(out[0])) != 0)
                res = -EFAULT;
            else
                res = (long)cnt;
        } else {
            res = 0;
        }
    } else if (res == 0) {
        res = 0;
    }
    return res;
}

static long vseat_read_core(int fd, void *buf, size_t count,
                            const ucontext_t *uc)
{
    unsigned char st[64];
    int rr = vseat_seat_read_state(st);
    if (rr != 0) return rr;
    int jc = vseat_check_bg_access(st, 0, uc);
    if (jc != 0) return jc;
    if (count == 0) return 0;
    int ep = vseat_seat_eof_pending();
    if (ep < 0) return ep;
    if (ep > 0) return 0;
    int nonblock = vseat_fd_nonblock(fd);
    uint32_t lflag = 0;
    zmemcpy(&lflag, st + 12, sizeof(lflag));
    if (lflag & ZD_VSEAT_ICANON) {
        if (nonblock) {
            long r = vseat_recv_nonblock(fd, buf, count);
            if (r == -EAGAIN) return -EAGAIN;
            return r;
        }
        /* Canonical reads wait for either socket data or a host-published
         * empty-buffer VEOF event (shared seq/ack), so a guest read that
         * blocks before VEOF arrives still returns 0. */
        for (;;) {
            ep = vseat_seat_eof_pending();
            if (ep < 0) return ep;
            if (ep > 0) return 0;
            int pr = vseat_poll_readable(fd, 50);
            if (pr < 0) return pr;
            if (pr == 0) continue;
            ep = vseat_seat_eof_pending();
            if (ep < 0) return ep;
            if (ep > 0) return 0;
            long r = vseat_recv_nonblock(fd, buf, count);
            if (r == -EAGAIN) continue;
            return r;
        }
    }
    unsigned char vmin = st[17 + ZD_VSEAT_VMIN];
    unsigned char vtime = st[17 + ZD_VSEAT_VTIME];
    if (nonblock) {
        /* O_NONBLOCK overrides every VMIN/VTIME wait: return queued bytes or
         * -EAGAIN immediately, never enter the blocking first-byte/timer paths. */
        long r = vseat_recv_nonblock(fd, buf, count);
        if (r == -EAGAIN) return -EAGAIN;
        return r;
    }
    if (vmin == 0 && vtime == 0) {
        long r = vseat_recv_nonblock(fd, buf, count);
        if (r == -EAGAIN) return 0;
        return r;
    }
    if (vmin == 0) {
        long long now = vseat_monotonic_ms();
        if (now < 0) return -EIO;
        int timed_out = 0;
        long r = vseat_wait_recv_until(fd, buf, count,
                                       now + (long long)vtime * 100LL,
                                       &timed_out);
        if (r == -EAGAIN && timed_out) return 0;
        return r;
    }
    size_t target = count < (size_t)vmin ? count : (size_t)vmin;
    if (target == 0) return 0;
    if (vtime == 0) {
        size_t got = 0;
        while (got < target) {
            long r = gate6(__NR_read, fd,
                           (long)(uintptr_t)((unsigned char *)buf + got),
                           (long)(count - got), 0, 0, 0);
            if (r < 0) return got ? (long)got : r;
            if (r == 0) return (long)got;
            got += (size_t)r;
        }
        return (long)got;
    }
    /* VMIN > 0 && VTIME > 0: the VTIME timer starts only after the first
     * byte arrives (POSIX/Linux). Block for the first byte without any
     * VTIME deadline, responding only to signals/errors; start the VTIME
     * deadline only when collecting the remaining VMIN bytes. */
    long first = gate6(__NR_read, fd, (long)(uintptr_t)buf,
                       (long)count, 0, 0, 0);
    if (first <= 0) return first;
    size_t got = (size_t)first;
    long long now;
    int timed_out;
    while (got < target) {
        now = vseat_monotonic_ms();
        if (now < 0) return got ? (long)got : -EIO;
        timed_out = 0;
        long r = vseat_wait_recv_until(
            fd, (unsigned char *)buf + got, count - got,
            now + (long long)vtime * 100LL, &timed_out);
        if (r == -EAGAIN && timed_out) break;
        if (r < 0) return got ? (long)got : r;
        if (r == 0) break;
        got += (size_t)r;
    }
    return (long)got;
}

/* Multi-iovec readv on the seat is one read of the summed length, scattered
 * over guest iovecs. Use a bounded 4 KiB staging buffer and cap the bytes
 * returned by one multi-iovec readv to that size (short reads are valid for a
 * terminal stream); canonical/VMIN/VTIME/VEOF all run through vseat_read_core. */
#define ZD_VSEAT_READV_SCRATCH 4096u
static long vseat_handle_read(int fd, void *buf, size_t count,
                              const ucontext_t *uc, int is_readv, long a3)
{
    if (!g_vseat.configured || !vseat_fd_is_seat(fd)) {
        if (is_readv)
            return gate6(__NR_readv, fd, (long)(uintptr_t)buf, a3, 0, 0, 0);
        return gate6(__NR_read, fd, (long)(uintptr_t)buf, (long)count, 0, 0, 0);
    }
    if (!g_vseat.active || g_vseat.failed) return -EIO;
    if (!is_readv)
        return vseat_read_core(fd, buf, count, uc);
    if (a3 <= 0 || a3 > 1024) return -EINVAL;
    const unsigned char *uvec = (const unsigned char *)buf;
    if (a3 == 1) {
        struct iovec iov;
        if (zdsv_user_read(&iov, uvec, sizeof(iov)) != 0) return -EFAULT;
        return vseat_read_core(fd, iov.iov_base, iov.iov_len, uc);
    }
    size_t total = 0;
    for (long i = 0; i < a3; i++) {
        struct iovec iov;
        if (zdsv_user_read(&iov, uvec + (size_t)i * sizeof(iov),
                           sizeof(iov)) != 0)
            return -EFAULT;
        if (iov.iov_len >= ZD_VSEAT_READV_SCRATCH - total)
            total = ZD_VSEAT_READV_SCRATCH;
        else
            total += iov.iov_len;
    }
    if (total == 0) return vseat_read_core(fd, NULL, 0, uc);
    /* Heap-allocate the staging buffer: a 4 KiB stack array in this SIGSYS
     * handler overflows small child stacks (e.g. glibc posix_spawn). */
    long sm = gate6(__NR_mmap, 0, (long)ZD_VSEAT_READV_SCRATCH,
                    PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (sm < 0 && sm > -4096) return sm;
    unsigned char *scratch = (unsigned char *)(uintptr_t)sm;
    long n = vseat_read_core(fd, scratch, total, uc);
    if (n <= 0) {
        (void)gate6(__NR_munmap, (long)(uintptr_t)scratch,
                    (long)ZD_VSEAT_READV_SCRATCH, 0, 0, 0, 0);
        return n;
    }
    size_t remaining = (size_t)n;
    size_t off = 0;
    long ret = n;
    for (long i = 0; i < a3 && remaining > 0; i++) {
        struct iovec iov;
        if (zdsv_user_read(&iov, uvec + (size_t)i * sizeof(iov),
                           sizeof(iov)) != 0) {
            ret = -EFAULT;
            break;
        }
        size_t take = iov.iov_len < remaining ? iov.iov_len : remaining;
        if (take != 0 &&
            zdsv_user_write(iov.iov_base, scratch + off, take) != 0) {
            ret = -EFAULT;
            break;
        }
        off += take;
        remaining -= take;
    }
    (void)gate6(__NR_munmap, (long)(uintptr_t)scratch,
                (long)ZD_VSEAT_READV_SCRATCH, 0, 0, 0, 0);
    return ret;
}

static long vseat_handle_write(int fd, const void *buf, size_t count,
                               const ucontext_t *uc, int is_writev, long a3)
{
    if (!g_vseat.configured || !vseat_fd_is_seat(fd)) {
        if (is_writev)
            return gate6(__NR_writev, fd, (long)(uintptr_t)buf, a3, 0, 0, 0);
        return gate6(__NR_write, fd, (long)(uintptr_t)buf, (long)count,
                     0, 0, 0);
    }
    if (!g_vseat.active || g_vseat.failed) return -EIO;
    unsigned char st[64];
    int rr = vseat_seat_read_state(st);
    if (rr != 0) return rr;
    uint32_t lflag = 0;
    zmemcpy(&lflag, st + 12, sizeof(lflag));
    if (lflag & ZD_VSEAT_TOSTOP) {
        int jc = vseat_check_bg_access(st, 1, uc);
        if (jc != 0) return jc;
    }
    if (is_writev)
        return gate6(__NR_writev, fd, (long)(uintptr_t)buf, a3, 0, 0, 0);
    return gate6(__NR_write, fd, (long)(uintptr_t)buf, (long)count, 0, 0, 0);
}

static void vseat_fill_fake_stat(struct stat *st)
{
    memset(st, 0, sizeof(*st));
    st->st_dev = (dev_t)ZD_VSEAT_ST_DEV;
    st->st_ino = (ino_t)ZD_VSEAT_ST_INO;
    st->st_mode = (mode_t)(S_IFCHR | 0620);
    st->st_nlink = 1;
    st->st_uid = (uid_t)g_uid;
    st->st_gid = (gid_t)g_gid;
    st->st_rdev = (dev_t)(((ZD_VSEAT_TTY_MAJOR & 0xfffu) << 8) |
                          (ZD_VSEAT_TTY_MINOR & 0xffu));
    st->st_blksize = 4096;
}

static void vseat_fill_fake_statx(struct zd_vseat_statx *sx)
{
    memset(sx, 0, sizeof(*sx));
    sx->stx_mask = STATX_BASIC_STATS;
    sx->stx_blksize = 4096;
    sx->stx_nlink = 1;
    sx->stx_uid = (uint32_t)g_uid;
    sx->stx_gid = (uint32_t)g_gid;
    sx->stx_mode = (uint16_t)(S_IFCHR | 0620);
    sx->stx_ino = (uint64_t)ZD_VSEAT_ST_INO;
    sx->stx_rdev_major = ZD_VSEAT_TTY_MAJOR;
    sx->stx_rdev_minor = ZD_VSEAT_TTY_MINOR;
    sx->stx_dev_major = 0;
    sx->stx_dev_minor = (uint32_t)ZD_VSEAT_ST_DEV;
}

static int vseat_try_map_fd(int fd, unsigned char **out_map)
{
    long mp = gate6(__NR_mmap, 0, ZD_VSEAT_PAGE_SIZE,
                    PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (syscall_err(mp)) return -1;
    volatile unsigned char *m = (volatile unsigned char *)(uintptr_t)mp;
    int magic_ok = 1;
    for (size_t i = 0; i < ZD_VSEAT_MAGIC_SIZE; i++) {
        if (m[i] != (unsigned char)ZD_VSEAT_MAGIC[i]) {
            magic_ok = 0;
            break;
        }
    }
    uint32_t version = (uint32_t)m[ZD_VSEAT_OFF_VERSION] |
                       ((uint32_t)m[ZD_VSEAT_OFF_VERSION + 1] << 8) |
                       ((uint32_t)m[ZD_VSEAT_OFF_VERSION + 2] << 16) |
                       ((uint32_t)m[ZD_VSEAT_OFF_VERSION + 3] << 24);
    uint32_t pagesz = (uint32_t)m[ZD_VSEAT_OFF_PAGE_SIZE] |
                      ((uint32_t)m[ZD_VSEAT_OFF_PAGE_SIZE + 1] << 8) |
                      ((uint32_t)m[ZD_VSEAT_OFF_PAGE_SIZE + 2] << 16) |
                      ((uint32_t)m[ZD_VSEAT_OFF_PAGE_SIZE + 3] << 24);
    if (!magic_ok || version != ZD_VSEAT_VERSION ||
        pagesz != ZD_VSEAT_PAGE_SIZE) {
        (void)gate6(__NR_munmap, (long)(uintptr_t)m, ZD_VSEAT_PAGE_SIZE,
                    0, 0, 0, 0);
        return -1;
    }
    *out_map = (unsigned char *)(uintptr_t)m;
    return 0;
}

static int vseat_proc_fd_path(int fd, char *out, size_t cap)
{
    static const char pfx[] = "/proc/self/fd/";
    char digits[16];
    int n = 0;
    unsigned int v = (fd < 0) ? 0u : (unsigned int)fd;
    do {
        digits[n++] = (char)('0' + (v % 10u));
        v /= 10u;
    } while (v != 0u && n < (int)sizeof(digits));
    size_t need = (sizeof(pfx) - 1u) + (size_t)n + 1u;
    if (need > cap) return -1;
    size_t o = 0;
    for (size_t i = 0; i < sizeof(pfx) - 1u; i++) out[o++] = pfx[i];
    while (n > 0) out[o++] = digits[--n];
    out[o] = '\0';
    return 0;
}

static void vseat_init(void)
{
    const char *efd = getenv("ZD_VSEAT_FD");
    if (!efd) return;
    g_vseat.configured = 1;
    g_vseat.active = 0;
    g_vseat.failed = 1;
    g_vseat.map = NULL;
    g_vseat.seat_fd = -1;
    struct stat st;
    if (gate6(__NR_fstat, 0, (long)(uintptr_t)&st, 0, 0, 0, 0) == 0 &&
        S_ISSOCK(st.st_mode)) {
        g_vseat.stream_dev = st.st_dev;
        g_vseat.stream_ino = st.st_ino;
        g_vseat.have_stream_id = 1;
    }
    int valid_env = (zscmp(efd, "198") == 0);
    /* Move the launch-bridge fd into the internal protection domain (>=2048)
     * and close fd 198 before any guest code runs. From here on, guest fd
     * close/dup/fcntl/close_range and exec CLOEXEC scans cannot touch it. */
    int ifd = zclaim_internal_fd_raw(ZD_VSEAT_FD);
    (void)unsetenv("ZD_VSEAT_FD");
    if (!valid_env || ifd < ZD_INTERNAL_FD_MIN) {
        if (ifd >= 0) (void)gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
        return;
    }
    g_vseat.seat_fd = ifd;
    unsigned char *map = NULL;
    if (vseat_try_map_fd(g_vseat.seat_fd, &map) != 0) {
        (void)gate6(__NR_close, g_vseat.seat_fd, 0, 0, 0, 0, 0);
        g_vseat.seat_fd = -1;
        return;
    }
    g_vseat.map = map;
    g_vseat.active = 1;
    g_vseat.failed = 0;
}

static void vseat_seat_pre_exec(void)
{
    if (!g_vseat.configured) return;
    if (g_vseat.map) {
        (void)gate6(__NR_munmap, (long)(uintptr_t)g_vseat.map,
                    ZD_VSEAT_PAGE_SIZE, 0, 0, 0, 0);
        g_vseat.map = NULL;
    }
    g_vseat.active = 0;
    g_vseat.failed = 1;
}

static void vseat_seat_remap_after_exec(void)
{
    if (!g_vseat.configured) return;
    if (g_vseat.map) {
        (void)gate6(__NR_munmap, (long)(uintptr_t)g_vseat.map,
                    ZD_VSEAT_PAGE_SIZE, 0, 0, 0, 0);
        g_vseat.map = NULL;
    }
    g_vseat.active = 0;
    g_vseat.failed = 1;
    if (g_vseat.seat_fd < ZD_INTERNAL_FD_MIN || !zfd_alive(g_vseat.seat_fd))
        return;
    unsigned char *map = NULL;
    if (vseat_try_map_fd(g_vseat.seat_fd, &map) == 0) {
        g_vseat.map = map;
        g_vseat.active = 1;
        g_vseat.failed = 0;
        return;
    }
    char pbuf[48];
    if (vseat_proc_fd_path(g_vseat.seat_fd, pbuf, sizeof(pbuf)) == 0) {
        long ofd = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)pbuf,
                         O_RDWR | O_CLOEXEC, 0, 0, 0);
        if (ofd >= 0) {
            int ok = (vseat_try_map_fd((int)ofd, &map) == 0);
            (void)gate6(__NR_close, ofd, 0, 0, 0, 0, 0);
            if (ok) {
                g_vseat.map = map;
                g_vseat.active = 1;
                g_vseat.failed = 0;
                return;
            }
        }
    }
    g_vseat.active = 0;
    g_vseat.failed = 1;
}

static int vseat_guest_norm(int dirfd, const char *path, char *out, size_t cap)
{
    char abs[ZD_MAX_PATH];
    int rr = guest_abs_for_at(dirfd, path, abs, sizeof(abs));
    if (rr != 0) return rr;
    if (zlex_norm(abs, out, cap) != 0) return -ENAMETOOLONG;
    return 0;
}

static long vseat_find_seat_stream_fd(void)
{
    long dfd = gate6(__NR_openat, AT_FDCWD,
                     (long)(uintptr_t)"/proc/self/fd",
                     O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (dfd < 0) return -1;
    long found = -1;
    unsigned char buf[4096] __attribute__((aligned(8)));
    for (;;) {
        long n = gate6(ZD_NR_getdents64, dfd, (long)(uintptr_t)buf,
                       sizeof(buf), 0, 0, 0);
        if (n < 0) {
            if (n == -EINTR) continue;
            break;
        }
        if (n == 0) break;
        long off = 0;
        while (off < n) {
            struct zd_vseat_dirent64 *de =
                (struct zd_vseat_dirent64 *)(buf + off);
            if (de->d_reclen == 0 || off + (long)de->d_reclen > n) break;
            int fd = vseat_parse_pid_name(de->d_name);
            if (fd >= 0 && (long)fd != dfd && !is_internal_fd(fd) &&
                vseat_fd_is_seat(fd)) {
                found = fd;
                break;
            }
            off += de->d_reclen;
        }
        if (found >= 0) break;
    }
    (void)gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
    return found;
}

static long vseat_open_seat_stream(int oflags)
{
    if (!g_vseat.configured) return -ENOENT;
    if (!g_vseat.active || g_vseat.failed) return -EIO;
    if (oflags & O_DIRECTORY) return -ENOTDIR;
    long src = vseat_find_seat_stream_fd();
    if (src < 0) return -ENXIO;
    int cmd = (oflags & O_CLOEXEC) ? F_DUPFD_CLOEXEC : F_DUPFD;
    return gate6(__NR_fcntl, src, (long)cmd, 0, 0, 0, 0);
}

static long vseat_handle_ioctl(int fd, unsigned long request, void *arg,
                               const ucontext_t *uc)
{
    if (fd < 0 || is_internal_fd(fd)) return -EBADF;
    if (!g_vseat.configured || !vseat_fd_is_seat(fd)) {
        return gate6(__NR_ioctl, (long)fd, (long)request,
                     (long)(uintptr_t)arg, 0, 0, 0);
    }
    unsigned int req = (unsigned int)request;
    int seat_failed = (!g_vseat.active || g_vseat.failed);
    switch (req) {
    case TCGETS: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        unsigned char buf[64];
        int rr = vseat_seat_read_state(buf);
        if (rr != 0) return rr;
        if (zdsv_user_write(arg, buf, ZD_VSEAT_TERMIOS_SIZE) != 0) return -EFAULT;
        return 0;
    }
    case TCSETS:
    case TCSETSW:
    case TCSETSF: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        struct zd_vseat_termios t;
        if (zdsv_user_read(&t, arg, sizeof(t)) != 0) return -EFAULT;
        int rr = vseat_seat_write_field(ZD_VSEAT_OFF_TERMIOS, &t, sizeof(t));
        if (rr != 0) return rr;
        if (req == TCSETSF) {
            unsigned char buf[64];
            rr = vseat_seat_read_state(buf);
            if (rr != 0) return rr;
            uint32_t flush = 0;
            zmemcpy(&flush, buf + 52, sizeof(flush));
            flush++;
            rr = vseat_seat_write_field(ZD_VSEAT_OFF_FLUSH_SEQ, &flush,
                                       sizeof(flush));
            if (rr != 0) return rr;
        }
        return 0;
    }
    case TIOCGWINSZ: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        unsigned char buf[64];
        int rr = vseat_seat_read_state(buf);
        if (rr != 0) return rr;
        if (zdsv_user_write(arg, buf + 40, ZD_VSEAT_WINSIZE_SIZE) != 0) {
            return -EFAULT;
        }
        return 0;
    }
    case TIOCSWINSZ: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        struct zd_vseat_winsize w;
        if (zdsv_user_read(&w, arg, sizeof(w)) != 0) return -EFAULT;
        unsigned char buf[64];
        int rr = vseat_seat_read_state(buf);
        if (rr != 0) return rr;
        int changed = 0;
        const unsigned char *wb = (const unsigned char *)&w;
        for (size_t i = 0; i < ZD_VSEAT_WINSIZE_SIZE; i++) {
            if (buf[40 + i] != wb[i]) {
                changed = 1;
                break;
            }
        }
        rr = vseat_seat_write_field(ZD_VSEAT_OFF_WINSIZE, &w, sizeof(w));
        if (rr != 0) return rr;
        if (changed) {
            rr = vseat_send_fg_signal(SIGWINCH);
            if (rr != 0) return rr;
        }
        return 0;
    }
    case TIOCGPGRP: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        unsigned char buf[64];
        int rr = vseat_seat_read_state(buf);
        if (rr != 0) return rr;
        if (zdsv_user_write(arg, buf + 48, 4) != 0) return -EFAULT;
        return 0;
    }
    case TIOCSPGRP: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        int32_t pgid = 0;
        if (zdsv_user_read(&pgid, arg, sizeof(pgid)) != 0) return -EFAULT;
        if (pgid <= 1) return -EINVAL;
        int status = vseat_pgid_session_status(pgid);
        if (status == 2) return -EPERM;
        if (status != 1) return -ESRCH;
        unsigned char st[64];
        int rr = vseat_seat_read_state(st);
        if (rr != 0) return rr;
        int32_t fg = 0;
        zmemcpy(&fg, st + 48, sizeof(fg));
        int my = vseat_current_pgid();
        if (my > 1 && fg > 1 && my != (int)fg &&
            !vseat_sig_ignored_or_blocked(SIGTTOU, uc)) {
            (void)gate6(__NR_kill, -(long)my, (long)SIGTTOU, 0, 0, 0, 0);
            return -EINTR;
        }
        return vseat_seat_write_field(ZD_VSEAT_OFF_FG_PGID, &pgid,
                                     sizeof(pgid));
    }
    case TIOCGSID: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        int32_t sid = 0;
        int rr = vseat_seat_read_field(ZD_VSEAT_OFF_GUEST_PID, &sid,
                                       sizeof(sid));
        if (rr != 0) return rr;
        if (sid <= 1) return -EIO;
        if (zdsv_user_write(arg, &sid, sizeof(sid)) != 0) return -EFAULT;
        return 0;
    }
    case TIOCSCTTY: {
        /* Minimal single-seat control-terminal contract: the initial guest
         * process is the seat session leader (host setsid), so only that
         * leader may idempotently claim the seat as its controlling tty.
         * Descendants in the same session get -EPERM; no new sessions or
         * cross-session stealing are supported. arg is ignored. */
        if (seat_failed) return -EIO;
        int32_t seat_sid = 0;
        int rr = vseat_seat_read_field(ZD_VSEAT_OFF_GUEST_PID, &seat_sid,
                                       sizeof(seat_sid));
        if (rr != 0) return rr;
        long pid = gate6(__NR_getpid, 0, 0, 0, 0, 0, 0);
        long pgid = vseat_current_pgid();
        long sid = gate6(__NR_getsid, 0, 0, 0, 0, 0, 0);
        if (seat_sid <= 1 || pid != (long)seat_sid ||
            pgid != (long)seat_sid || sid != (long)seat_sid)
            return -EPERM;
        return 0;
    }
    case TIOCGPTN: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        int32_t ptn = 0;
        if (zdsv_user_write(arg, &ptn, sizeof(ptn)) != 0) return -EFAULT;
        return 0;
    }
    case TIOCSPTLCK: {
        if (seat_failed) return -EIO;
        if (!arg) return -EFAULT;
        int32_t lockval = 0;
        if (zdsv_user_read(&lockval, arg, sizeof(lockval)) != 0) {
            return -EFAULT;
        }
        return 0;
    }
    case FIONREAD: {
        /* FIONREAD == TIOCINQ (0x541B) on Linux/arm64. */
        if (seat_failed) return -EIO;
        return vseat_tiocin_q(fd, arg);
    }
    case TCFLSH: {
        if (seat_failed) return -EIO;
        int sel = (int)(long)arg;
        if (sel < 0 || sel > 2) return -EINVAL;
        int rr = 0;
        if (sel == 0 || sel == 2) {
            long dr = vseat_discard_guest_input(fd);
            if (dr < 0) return dr;
            uint32_t fseq = 0;
            rr = vseat_seat_u32_get(ZD_VSEAT_OFF_FLUSH_SEQ, &fseq);
            if (rr != 0) return rr;
            rr = vseat_seat_u32_set(ZD_VSEAT_OFF_FLUSH_SEQ, fseq + 1u);
            if (rr != 0) return rr;
            rr = vseat_seat_u32_set(ZD_VSEAT_OFF_PENDING_LEN, 0u);
            if (rr != 0) return rr;
            uint32_t es = 0, ea = 0;
            rr = vseat_seat_eof_raw(&es, &ea);
            if (rr != 0) return rr;
            if (es != ea) {
                rr = vseat_seat_u32_set(ZD_VSEAT_OFF_EOF_ACK, es);
                if (rr != 0) return rr;
            }
        }
        if (sel == 1 || sel == 2) {
            uint32_t oseq = 0;
            rr = vseat_seat_u32_get(ZD_VSEAT_OFF_OUTPUT_FLUSH_SEQ, &oseq);
            if (rr != 0) return rr;
            uint32_t want = oseq + 1u;
            rr = vseat_seat_u32_set(ZD_VSEAT_OFF_OUTPUT_FLUSH_SEQ, want);
            if (rr != 0) return rr;
            rr = vseat_wait_ack(ZD_VSEAT_OFF_OUTPUT_FLUSH_SEQ,
                                ZD_VSEAT_OFF_OUTPUT_FLUSH_ACK, want, 500);
            if (rr != 0) return rr;
        }
        return 0;
    }
    case TCSBRK: {
        if (seat_failed) return -EIO;
        long n = (long)arg;
        if (n < 0) return -EINVAL;
        if (n == 0) return -EOPNOTSUPP;
        uint32_t dseq = 0;
        int rr = vseat_seat_u32_get(ZD_VSEAT_OFF_DRAIN_SEQ, &dseq);
        if (rr != 0) return rr;
        uint32_t want = dseq + 1u;
        rr = vseat_seat_u32_set(ZD_VSEAT_OFF_DRAIN_SEQ, want);
        if (rr != 0) return rr;
        return vseat_wait_ack(ZD_VSEAT_OFF_DRAIN_SEQ,
                              ZD_VSEAT_OFF_DRAIN_ACK, want, 500);
    }
    case TCXONC: {
        if (seat_failed) return -EIO;
        int cmd = (int)(long)arg;
        if (cmd == TCOOFF) {
            return vseat_seat_u32_set(ZD_VSEAT_OFF_OUTPUT_FLOW, 1u);
        }
        if (cmd == TCOON) {
            return vseat_seat_u32_set(ZD_VSEAT_OFF_OUTPUT_FLOW, 0u);
        }
        if (cmd == TCIOFF || cmd == TCION) return -EOPNOTSUPP;
        return -EINVAL;
    }
    case FIONBIO:
    case FIOASYNC:
    case FIOCLEX:
    case FIONCLEX:
        return gate6(__NR_ioctl, (long)fd, (long)request,
                     (long)(uintptr_t)arg, 0, 0, 0);
    default:
        return -ENOTTY;
    }
}

#ifdef ZD_VSEAT_RUST
#undef vseat_cpu_relax
#undef vseat_seat_read_state
#undef vseat_seat_write_field
#undef vseat_parse_pid_name
#undef vseat_parse_proc_stat
#undef vseat_make_pid_stat_rel
#undef vseat_pgid_session_status
#undef vseat_send_fg_signal
#undef vseat_seat_read_field
#undef vseat_seat_u32_get
#undef vseat_seat_u32_set
#undef vseat_seat_eof_raw
#undef vseat_seat_shared_readable
#undef vseat_wait_ack
#undef vseat_current_pgid
#undef vseat_sig_ignored_or_blocked
#undef vseat_check_bg_access
#undef vseat_seat_eof_pending
#undef vseat_poll_readable
#undef vseat_monotonic_ms
#undef vseat_recv_nonblock
#undef vseat_wait_recv_until
#undef vseat_fd_nonblock
#undef vseat_tiocin_q
#undef vseat_discard_guest_input
#undef vseat_epoll_to_poll
#undef vseat_poll_to_epoll
#undef vseat_handle_ppoll_syscall
#undef vseat_epoll_read_fdinfo
#undef vseat_handle_epoll_syscall
#undef vseat_read_core
#undef vseat_handle_read
#undef vseat_handle_write
#undef vseat_fill_fake_stat
#undef vseat_fill_fake_statx
#undef vseat_try_map_fd
#undef vseat_proc_fd_path
#undef vseat_init
#undef vseat_seat_pre_exec
#undef vseat_seat_remap_after_exec
#undef vseat_guest_norm
#undef vseat_find_seat_stream_fd
#undef vseat_open_seat_stream
#undef vseat_handle_ioctl

/* 同名分发：C 引擎调用点保持不变，被测执行体为 Rust（zd_sv::vseat）。 */
static void vseat_fill_fake_stat(struct stat *st)
{
    zd_rs_vseat_fill_fake_stat(st);
}
static void vseat_fill_fake_statx(struct zd_vseat_statx *sx)
{
    zd_rs_vseat_fill_fake_statx(sx);
}
static void vseat_init(void)
{
    zd_rs_vseat_init();
}
static void vseat_seat_pre_exec(void)
{
    zd_rs_vseat_seat_pre_exec();
}
static void vseat_seat_remap_after_exec(void)
{
    zd_rs_vseat_seat_remap_after_exec();
}
static long vseat_handle_ppoll_syscall(long fds_u, long nfds_l, long tmo_u,
                                       long sig_u, long sigsize, int *handled)
{
    return zd_rs_vseat_handle_ppoll_syscall(fds_u, nfds_l, tmo_u, sig_u, sigsize,
                                            handled);
}
static long vseat_handle_epoll_syscall(long epfd_l, long events_u,
                                       long maxevents_l, long timeout_arg,
                                       long sig_u, long sigsize, int is_pwait2,
                                       int *handled)
{
    return zd_rs_vseat_handle_epoll_syscall(epfd_l, events_u, maxevents_l,
                                            timeout_arg, sig_u, sigsize, is_pwait2,
                                            handled);
}
static long vseat_handle_read(int fd, void *buf, size_t count,
                              const ucontext_t *uc, int is_readv, long a3)
{
    return zd_rs_vseat_handle_read(fd, buf, count, uc, is_readv, a3);
}
static long vseat_handle_write(int fd, const void *buf, size_t count,
                               const ucontext_t *uc, int is_writev, long a3)
{
    return zd_rs_vseat_handle_write(fd, buf, count, uc, is_writev, a3);
}
static int vseat_guest_norm(int dirfd, const char *path, char *out, size_t cap)
{
    return zd_rs_vseat_guest_norm(dirfd, path, out, cap);
}
static long vseat_open_seat_stream(int oflags)
{
    return zd_rs_vseat_open_seat_stream(oflags);
}
static long vseat_handle_ioctl(int fd, unsigned long request, void *arg,
                               const ucontext_t *uc)
{
    return zd_rs_vseat_handle_ioctl(fd, request, arg, uc);
}
#endif /* ZD_VSEAT_RUST */

// ===== opt-in fake-root virtual identity helpers =====
// Only called from the SIGSYS handler when g_fake_root is enabled (or from
// the fast stat path, which checks g_fake_root before zeroing). Guest memory
// is always accessed through zdsv_user_read/write so a bad guest pointer
// returns -EFAULT instead of raising SIGSEGV in the handler.

static int identity_zero_guest_u32(void *base, size_t off)
{
    uintptr_t a = (uintptr_t)base;
    if (a != 0 && a > UINTPTR_MAX - off) return -EFAULT;
    uint32_t zero = 0;
    if (zdsv_user_write((void *)(a + off), &zero, sizeof(zero)) != 0) {
        return -EFAULT;
    }
    return 0;
}

static long identity_getresx(long p0, long p1, long p2)
{
    if (p0 == 0 || p1 == 0 || p2 == 0) return -EFAULT;
    uint32_t zero = 0;
    if (zdsv_user_write((void *)(uintptr_t)p0, &zero, sizeof(zero)) != 0 ||
        zdsv_user_write((void *)(uintptr_t)p1, &zero, sizeof(zero)) != 0 ||
        zdsv_user_write((void *)(uintptr_t)p2, &zero, sizeof(zero)) != 0) {
        return -EFAULT;
    }
    return 0;
}

static long identity_fixup_stat_result(long nr, long ret, unsigned long guest_ptr)
{
    if (!g_fake_root || ret != 0) return ret;
    if (nr == __NR_newfstatat) {
        if (identity_zero_guest_u32((void *)(uintptr_t)guest_ptr,
                                    offsetof(struct stat, st_uid)) != 0 ||
            identity_zero_guest_u32((void *)(uintptr_t)guest_ptr,
                                    offsetof(struct stat, st_gid)) != 0) {
            return -EFAULT;
        }
    } else if (nr == __NR_statx) {
        if (identity_zero_guest_u32((void *)(uintptr_t)guest_ptr,
                                    offsetof(struct statx, stx_uid)) != 0 ||
            identity_zero_guest_u32((void *)(uintptr_t)guest_ptr,
                                    offsetof(struct statx, stx_gid)) != 0) {
            return -EFAULT;
        }
    }
    return ret;
}

static long identity_validate_setgroups(unsigned long size, unsigned long listp)
{
    // Production zd_proot -0 treats a well-formed setgroups call as success.
    // Keep the same success result for valid input, while rejecting malformed
    // pointers/counts instead of silently accepting them.
    if (size > 65536UL) return -EINVAL;
    if (size == 0) return 0;
    if (listp == 0) return -EFAULT;
    for (unsigned long i = 0; i < size; i++) {
        uintptr_t off = (uintptr_t)i * sizeof(uint32_t);
        if (listp > UINTPTR_MAX - off) return -EFAULT;
        uint32_t gid = 0;
        if (zdsv_user_read(&gid, (const void *)(uintptr_t)(listp + off),
                           sizeof(gid)) != 0) {
            return -EFAULT;
        }
    }
    return 0;
}

struct zd_cap_header_local {
    uint32_t version;
    int32_t pid;
};
struct zd_cap_data_local {
    uint32_t effective;
    uint32_t permitted;
    uint32_t inheritable;
};

static long identity_validate_capset(unsigned long hdr, unsigned long data)
{
    // capset(NULL, NULL) is exercised by the production identity fixture and
    // must remain a successful no-op. Non-null arguments are only checked for
    // guest-memory readability; no host capability change is attempted.
    if (hdr != 0) {
        struct zd_cap_header_local h;
        if (zdsv_user_read(&h, (const void *)(uintptr_t)hdr, sizeof(h)) != 0) {
            return -EFAULT;
        }
    }
    if (data != 0) {
        struct zd_cap_data_local d[2];
        if (zdsv_user_read(d, (const void *)(uintptr_t)data, sizeof(d)) != 0) {
            return -EFAULT;
        }
    }
    return 0;
}

static int identity_fd_is_unix(int fd)
{
    struct sockaddr_storage ss;
    socklen_t sl = (socklen_t)sizeof(ss);
    memset(&ss, 0, sizeof(ss));
    long gr = gate6(__NR_getsockname, fd, (long)(uintptr_t)&ss,
                    (long)(uintptr_t)&sl, 0, 0, 0);
    return gr == 0 && sl >= (socklen_t)sizeof(ss.ss_family) &&
           ss.ss_family == AF_UNIX;
}

static long identity_getsockopt(unsigned long *r)
{
    int level = (int)r[1];
    int optname = (int)r[2];
    if (level != SOL_SOCKET || optname != SO_PEERCRED) {
        // Every other getsockopt is an untouched direct pass-through.
        return gate6(__NR_getsockopt, (long)r[0], (long)r[1], (long)r[2],
                     (long)r[3], (long)r[4], 0);
    }
    // For SO_PEERCRED, if optlen itself is unreadable let the kernel produce
    // the exact error for the original call (including EBADF ordering).
    int in_len = 0;
    if (r[4] == 0 ||
        zdsv_user_read(&in_len, (const void *)(uintptr_t)r[4], sizeof(in_len)) != 0) {
        return gate6(__NR_getsockopt, (long)r[0], (long)r[1], (long)r[2],
                     (long)r[3], (long)r[4], 0);
    }
    if (in_len < 0) return -EINVAL;
    unsigned char buf[128];
    memset(buf, 0, sizeof(buf));
    int out_len = in_len;
    if (out_len > (int)sizeof(buf)) out_len = (int)sizeof(buf);
    long rr = gate6(__NR_getsockopt, (long)r[0], level, optname,
                    (long)(uintptr_t)buf, (long)(uintptr_t)&out_len, 0);
    if (rr != 0) return rr;
    if (out_len < 0 || out_len > (int)sizeof(buf)) return -EINVAL;
    if (identity_fd_is_unix((int)r[0])) {
        // Linux copies min(optlen, sizeof(struct ucred)) bytes: bytes 0..3
        // are pid, bytes 4..11 are uid/gid. Keep pid and clear every returned
        // uid/gid byte, including short buffers (e.g. optlen 5..11).
        int clear_start = (int)offsetof(struct ucred, uid);
        int clear_end = out_len < (int)sizeof(struct ucred)
                            ? out_len
                            : (int)sizeof(struct ucred);
        if (clear_end > clear_start) {
            memset(buf + clear_start, 0, (size_t)(clear_end - clear_start));
        }
    }
    if (out_len > 0 &&
        zdsv_user_write((void *)(uintptr_t)r[3], buf, (size_t)out_len) != 0) {
        return -EFAULT;
    }
    if (zdsv_user_write((void *)(uintptr_t)r[4], &out_len,
                        sizeof(out_len)) != 0) {
        return -EFAULT;
    }
    return 0;
}

static long identity_fstat_guest(int fd, unsigned long ustat)
{
    if (fd < 0 || is_internal_fd(fd) || !zfd_alive(fd)) return -EBADF;
    /* T35 A/E4 收口：fake_root 下 fstat 走本分支，此前只做 raw fstat+uid 改写，
     * 使 seat fd 在 glibc ttyname_r() 的 fstat-vs-stat("/dev/pts/0") rdev 校验
     * 中露出宿主 socket 真身（真机实测 ttyname 失败根因）。这里先于 raw fstat
     * 应用虚拟 tty 身份，与路径 stat("/dev/pts/0") 的合成身份保持一致。 */
    if (g_vseat.configured && vseat_fd_is_seat(fd)) {
        if (!g_vseat.active || g_vseat.failed) return -EIO;
        struct stat st;
        vseat_fill_fake_stat(&st);
        if (zdsv_user_write((void *)(uintptr_t)ustat, &st, sizeof(st)) != 0) {
            return -EFAULT;
        }
        return 0;
    }
    struct stat st;
    long rr = gate6(__NR_fstat, fd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    if (rr != 0) return rr;
    st.st_uid = 0;
    st.st_gid = 0;
    if (zdsv_user_write((void *)(uintptr_t)ustat, &st, sizeof(st)) != 0) {
        return -EFAULT;
    }
    return 0;
}

// Page-granular copy of a NUL-terminated guest string. Reading up to the next
// page boundary first avoids faulting on an unmapped page right after a valid
// string that ends at the end of a mapped page.
#ifdef ZD_EXEC_RUST
/* M4 exec Rust 桥（exec/ELF 组）：oracle 原函数改名 *_oracle_c 保留编译（原区文本零改动）；
 * 同名分发函数在 emulate_vfork_clone 之后定义并转调 Rust（zd_rs_*）。 */
#define zdsv_user_strcpy zdsv_user_strcpy_oracle_c
#define zdsv_copy_user_vec zdsv_copy_user_vec_oracle_c
#define pread_exact pread_exact_oracle_c
#define open_guest_file_follow open_guest_file_follow_oracle_c
#define parse_elf_fd parse_elf_fd_oracle_c
#define map_parsed_elf map_parsed_elf_oracle_c
#define unmap_exec_regions unmap_exec_regions_oracle_c
#define hex_val hex_val_oracle_c
#define maps_line_guest_target maps_line_guest_target_oracle_c
#define find_first_guest_mapping find_first_guest_mapping_oracle_c
#define unmap_guest_file_mappings unmap_guest_file_mappings_oracle_c
#define scan_self_maps scan_self_maps_oracle_c
#define maps_line_range maps_line_range_oracle_c
#define base_snap_cb base_snap_cb_oracle_c
#define snapshot_base_maps snapshot_base_maps_oracle_c
#define range_overlaps_list range_overlaps_list_oracle_c
#define find_addr_cb find_addr_cb_oracle_c
#define find_mapping_containing find_mapping_containing_oracle_c
#define current_thread_pointer current_thread_pointer_oracle_c
#define map_path_has_prefix map_path_has_prefix_oracle_c
#define guest_map_reclaimable_path guest_map_reclaimable_path_oracle_c
#define guest_map_find_cb guest_map_find_cb_oracle_c
#define reclaim_guest_anon_mappings reclaim_guest_anon_mappings_oracle_c
#define zgettid zgettid_oracle_c
#define exec_lock_acquire exec_lock_acquire_oracle_c
#define exec_lock_release exec_lock_release_oracle_c
#define exec_lock_reset_after_exec exec_lock_reset_after_exec_oracle_c
#define parse_tid_name parse_tid_name_oracle_c
#define task_is_zombie task_is_zombie_oracle_c
#define scan_task_tids scan_task_tids_oracle_c
#define terminate_other_threads terminate_other_threads_oracle_c
#define has_prefix has_prefix_oracle_c
#define push_bytes push_bytes_oracle_c
#define read_shebang read_shebang_oracle_c
#define zd_notify_exec_parent zd_notify_exec_parent_oracle_c
#define zd_close_cloexec_fds zd_close_cloexec_fds_oracle_c
#define zd_force_sigsys_unblocked zd_force_sigsys_unblocked_oracle_c
#define zd_reset_guest_signals zd_reset_guest_signals_oracle_c
#define zd_mix64 zd_mix64_oracle_c
#define refresh_exec_random refresh_exec_random_oracle_c
#define exec_mode_bits_ok exec_mode_bits_ok_oracle_c
#define check_exec_permission_fd check_exec_permission_fd_oracle_c
#define do_execve_fd do_execve_fd_oracle_c
#define do_execve_path_depth do_execve_path_depth_oracle_c
#define zd_exec_success zd_exec_success_oracle_c
#define zd_exec_success_trampoline zd_exec_success_trampoline_oracle_c
#define set_saved_sp set_saved_sp_oracle_c
#define emulate_vfork_clone emulate_vfork_clone_oracle_c
/* oracle 区内部前向声明（exec_lock_acquire 先于 task_is_zombie 定义调用）。 */
static int task_is_zombie_oracle_c(int tid);
#endif /* ZD_EXEC_RUST */
static int zdsv_user_strcpy(char *dst, size_t cap, const void *usrc)
{
    if (!usrc) return -EFAULT;
    if (cap <= 1) return -ENAMETOOLONG;
    const size_t pg = (size_t)(g_pagesz ? g_pagesz : 4096);
    size_t off = 0;
    while (off + 1 < cap) {
        uintptr_t addr = (uintptr_t)usrc + off;
        size_t page_left = pg - (size_t)(addr & (pg - 1));
        size_t want = cap - 1 - off;
        if (want > page_left) want = page_left;
        int rr = zdsv_user_read(dst + off, (const void *)addr, want);
        if (rr != 0) return rr;
        for (size_t i = 0; i < want; i++) {
            if (dst[off + i] == 0) return 0;
        }
        off += want;
    }
    return -ENAMETOOLONG;
}

// Copy a guest argv/envp pointer array and its strings into our static buffer.
static int zdsv_copy_user_vec(char *const *uvec, char **out, size_t max_out,
                              char *buf, size_t cap, size_t *used)
{
    memset(out, 0, max_out * sizeof(char *));
    if (!uvec) return 0;
    for (size_t i = 0; i < max_out; i++) {
        char *up = NULL;
        int rr = zdsv_user_read(&up, (const char *)uvec + i * sizeof(char *),
                                sizeof(up));
        if (rr != 0) return rr;
        if (!up) return 0;
        if (i + 1 >= max_out) return -E2BIG;
        if (*used >= cap) return -E2BIG;
        rr = zdsv_user_strcpy(buf + *used, cap - *used, up);
        // Linux reports an overlong argv/envp string or total argument copy
        // as E2BIG rather than ENAMETOOLONG. This prototype's fixed copy cap
        // is 512 KiB shared by argv+envp and cannot represent full Linux
        // ARG_MAX; keep the documented cap and align the error code.
        if (rr == -ENAMETOOLONG) return -E2BIG;
        if (rr != 0) return rr;
        out[i] = buf + *used;
        *used += zslen(out[i]) + 1;
    }
    return -E2BIG;
}

static int pread_exact(int fd, void *buf, size_t len, uint64_t off)
{
    unsigned char *p = (unsigned char *)buf;
    size_t done = 0;
    while (done < len) {
        long r = gate6(__NR_pread64, fd, (long)(uintptr_t)(p + done),
                       (long)(len - done), (long)off, 0, 0);
        if (r <= 0) return (r < 0) ? (int)r : -EIO;
        done += (size_t)r;
        off += (uint64_t)r;
    }
    return 0;
}

static int open_guest_file_follow(const char *guest_path, int follow)
{
    if (!guest_path || guest_path[0] != '/') return -ENOENT;
    for (int attempt = 0; attempt < 8; attempt++) {
        int dfd = -1, owned = 0;
        char name[256];
        int rr = resolve_abs(guest_path, follow, &dfd, &owned, name, sizeof(name));
        if (rr != 0) return rr;
        int retry = 0;
        long fd = open_final_atomic(dfd, name,
                                    O_RDONLY | O_CLOEXEC | (follow ? 0 : O_NOFOLLOW),
                                    0, follow, &retry);
        if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
        if (follow && (fd == -ELOOP || (fd == -EAGAIN && retry))) continue;
        return (int)fd;
    }
    return -ELOOP;
}


static int parse_elf_fd(int fd, struct elf_plan *pl)
{
    memset(pl, 0, sizeof(*pl));
    long cur = gate6(__NR_lseek, fd, 0, SEEK_CUR, 0, 0, 0);
    long fsz = gate6(__NR_lseek, fd, 0, SEEK_END, 0, 0, 0);
    if (cur >= 0) gate6(__NR_lseek, fd, cur, SEEK_SET, 0, 0, 0);
    if (fsz < 0) return (int)fsz;
    if (fsz < (long)sizeof(Elf64_Ehdr)) return -ENOEXEC;

    long hn = gate6(__NR_pread64, fd, (long)(uintptr_t)&pl->eh,
                    (long)sizeof(pl->eh), 0, 0, 0);
    if (hn < 0) return (int)hn;
    if (hn != (long)sizeof(pl->eh)) return -ENOEXEC;
    Elf64_Ehdr *eh = &pl->eh;
    if (eh->e_ident[0] != 0x7f || eh->e_ident[1] != 'E' ||
        eh->e_ident[2] != 'L' || eh->e_ident[3] != 'F' ||
        eh->e_ident[EI_CLASS] != ELFCLASS64 ||
        eh->e_machine != ZD_ELF_MACHINE ||
        (eh->e_type != ET_DYN && eh->e_type != ET_EXEC) ||
        eh->e_phentsize != sizeof(Elf64_Phdr) ||
        eh->e_phnum == 0 || eh->e_phnum > ZD_MAX_PHDR) {
        return -ENOEXEC;
    }
    uint64_t phbytes = (uint64_t)eh->e_phnum * sizeof(Elf64_Phdr);
    if (eh->e_phoff > (uint64_t)fsz || phbytes > (uint64_t)fsz - eh->e_phoff) {
        return -ENOEXEC;
    }
    int r = pread_exact(fd, pl->ph, (size_t)phbytes, eh->e_phoff);
    if (r != 0) return r;

    pl->is_exec = (eh->e_type == ET_EXEC);
    uint64_t min_v = ~0ULL, max_v = 0;
    int loads = 0, entry_ok = 0, have_phdr = 0;
    uint64_t phdr_vaddr = 0;
    for (uint16_t i = 0; i < eh->e_phnum; i++) {
        Elf64_Phdr *p = &pl->ph[i];
        if (p->p_type == PT_LOAD) {
            if (p->p_filesz > p->p_memsz) return -ENOEXEC;
            if (p->p_memsz == 0) continue;
            if (p->p_offset > (uint64_t)fsz ||
                p->p_filesz > (uint64_t)fsz - p->p_offset) return -ENOEXEC;
            if (p->p_vaddr > UINT64_MAX - p->p_memsz) return -ENOEXEC;
            uint64_t vend = p->p_vaddr + p->p_memsz;
            if (vend > UINT64_MAX - g_pagesz) return -ENOEXEC;
            uint64_t a = align_down_u(p->p_vaddr, g_pagesz);
            uint64_t b = align_up_u(vend, g_pagesz);
            if (b <= a || b < vend) return -ENOEXEC;
            if (p->p_align && (p->p_align & (p->p_align - 1)) != 0) return -ENOEXEC;
            if (a < min_v) min_v = a;
            if (b > max_v) max_v = b;
            loads++;
            if ((p->p_flags & PF_X) && eh->e_entry >= p->p_vaddr &&
                eh->e_entry - p->p_vaddr < p->p_memsz) {
                entry_ok = 1;
            }
        } else if (p->p_type == PT_INTERP) {
            if (pl->has_interp) return -ENOEXEC;
            if (p->p_filesz < 2 || p->p_filesz >= sizeof(pl->interp)) return -ENOEXEC;
            if (p->p_offset > (uint64_t)fsz ||
                p->p_filesz > (uint64_t)fsz - p->p_offset) return -ENOEXEC;
            char ibuf[64];
            r = pread_exact(fd, ibuf, (size_t)p->p_filesz, p->p_offset);
            if (r != 0) return r;
            if (ibuf[0] != '/' || ibuf[p->p_filesz - 1] != 0) return -ENOEXEC;
            zmemcpy(pl->interp, ibuf, (size_t)p->p_filesz);
            pl->interp[p->p_filesz - 1] = 0;
            pl->has_interp = 1;
        } else if (p->p_type == PT_PHDR) {
            if (have_phdr) return -ENOEXEC;
            phdr_vaddr = p->p_vaddr;
            have_phdr = 1;
        }
    }
    if (loads == 0 || min_v >= max_v || !entry_ok) return -ENOEXEC;
    if (!have_phdr) {
        for (uint16_t i = 0; i < eh->e_phnum; i++) {
            Elf64_Phdr *p = &pl->ph[i];
            if (p->p_type == PT_LOAD && eh->e_phoff >= p->p_offset &&
                eh->e_phoff - p->p_offset < p->p_filesz) {
                phdr_vaddr = p->p_vaddr + (eh->e_phoff - p->p_offset);
                have_phdr = 1;
                break;
            }
        }
    }
    if (!have_phdr) return -ENOEXEC;
    int phdr_ok = 0;
    for (uint16_t i = 0; i < eh->e_phnum; i++) {
        Elf64_Phdr *p = &pl->ph[i];
        if (p->p_type != PT_LOAD || p->p_memsz == 0) continue;
        if (phdr_vaddr >= p->p_vaddr && phdr_vaddr - p->p_vaddr < p->p_memsz &&
            p->p_memsz - (phdr_vaddr - p->p_vaddr) >= phbytes) {
            phdr_ok = 1;
            break;
        }
    }
    if (!phdr_ok) return -ENOEXEC;
    uint64_t span = max_v - min_v;
    if (span > ZD_ELF_SPAN_MAX) return -ENOMEM;
    if (pl->is_exec && min_v < g_pagesz) return -ENOEXEC;
    pl->min_v = min_v;
    pl->max_v = max_v;
    pl->span = span;
    pl->phdr_vaddr = phdr_vaddr;
    return 0;
}

static int map_parsed_elf(int fd, const struct elf_plan *pl,
                          struct mapped_obj *out, struct exec_region *reg)
{
    uint64_t min_v = pl->min_v, max_v = pl->max_v, span = pl->span;
    uint64_t map_start, map_base, map_alloc;
    if (pl->is_exec) {
        long m = gate6(__NR_mmap, (long)min_v, (long)span,
                       PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE,
                       -1, 0);
        int se = syscall_err(m);
        if (se) return se;
        if ((uint64_t)m != min_v) return -EEXIST;
        map_base = min_v;
        map_start = min_v;
        map_alloc = span;
    } else {
        // Isolate ET_DYN images with PROT_NONE guard pages on both sides.
        // Without this, the fresh mapping can merge with a neighboring
        // anonymous VMA (e.g. a stack or earlier image mapping), and on
        // Android 17 a later mprotect(PROT_EXEC) on the merged VMA can fail
        // with EACCES.
        map_alloc = span + 2 * (uint64_t)g_pagesz;
        long m = gate6(__NR_mmap, 0, (long)map_alloc, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        int se = syscall_err(m);
        if (se) return se;
        map_base = (uint64_t)m;
        map_start = map_base + (uint64_t)g_pagesz;
        long g1 = gate6(__NR_mprotect, (long)map_base, (long)g_pagesz,
                        PROT_NONE, 0, 0, 0);
        long g2 = gate6(__NR_mprotect, (long)(map_base + (uint64_t)g_pagesz + span),
                        (long)g_pagesz, PROT_NONE, 0, 0, 0);
        if (syscall_err(g1) || syscall_err(g2)) {
            gate6(__NR_munmap, (long)map_base, (long)map_alloc, 0, 0, 0, 0);
            return -EACCES;
        }
    }

    for (uint16_t i = 0; i < pl->eh.e_phnum; i++) {
        const Elf64_Phdr *p = &pl->ph[i];
        if (p->p_type != PT_LOAD || p->p_memsz == 0) continue;
        unsigned char *dst = (unsigned char *)(uintptr_t)(map_start + (p->p_vaddr - min_v));
        if (p->p_filesz > 0) {
            int r = pread_exact(fd, dst, (size_t)p->p_filesz, p->p_offset);
            if (r != 0) {
                gate6(__NR_munmap, (long)map_base, (long)map_alloc, 0, 0, 0, 0);
                return r;
            }
        }
        if (p->p_memsz > p->p_filesz) {
            memset(dst + p->p_filesz, 0, (size_t)(p->p_memsz - p->p_filesz));
        }
    }

    for (uint64_t pg = min_v; pg < max_v; pg += g_pagesz) {
        int prot = 0;
        for (uint16_t i = 0; i < pl->eh.e_phnum; i++) {
            const Elf64_Phdr *p = &pl->ph[i];
            if (p->p_type != PT_LOAD || p->p_memsz == 0) continue;
            uint64_t a = align_down_u(p->p_vaddr, g_pagesz);
            uint64_t b = align_up_u(p->p_vaddr + p->p_memsz, g_pagesz);
            if (pg < a || pg >= b) continue;
            if (p->p_flags & PF_R) prot |= PROT_READ;
            if (p->p_flags & PF_W) prot |= PROT_WRITE;
            if (p->p_flags & PF_X) prot |= PROT_EXEC;
        }
        if (prot == 0) prot = PROT_READ;
        long pm = gate6(__NR_mprotect, (long)(map_start + (pg - min_v)),
                        (long)g_pagesz, prot, 0, 0, 0);
        int se = syscall_err(pm);
        if (se) {
            gate6(__NR_munmap, (long)map_base, (long)map_alloc, 0, 0, 0, 0);
            return se;
        }
    }

    uint64_t load_bias = map_start - min_v;
    out->base = load_bias;
    out->entry = load_bias + pl->eh.e_entry;
    out->phdr = load_bias + pl->phdr_vaddr;
    out->phnum = pl->eh.e_phnum;
    out->phent = pl->eh.e_phentsize;
    memset(out->interp, 0, sizeof(out->interp));
    if (pl->has_interp) zmemcpy(out->interp, pl->interp, sizeof(pl->interp));
    reg->addr = map_base;
    reg->len = map_alloc;
    return 0;
}

static void unmap_exec_regions(void)
{
    for (int i = 0; i < g_exec_nregions; i++) {
        if (g_exec_regions[i].addr && g_exec_regions[i].len) {
            gate6(__NR_munmap, (long)g_exec_regions[i].addr,
                  (long)g_exec_regions[i].len, 0, 0, 0, 0);
        }
    }
    g_exec_nregions = 0;
}

static uint64_t hex_val(const char *p, const char **end)
{
    uint64_t v = 0;
    int n = 0;
    while (*p) {
        int d;
        if (*p >= '0' && *p <= '9') d = *p - '0';
        else if (*p >= 'a' && *p <= 'f') d = *p - 'a' + 10;
        else if (*p >= 'A' && *p <= 'F') d = *p - 'A' + 10;
        else break;
        v = (v << 4) | (uint64_t)d;
        p++; n++;
        if (n > 16) break;
    }
    if (end) *end = p;
    return v;
}

static int maps_line_guest_target(const char *line, uint64_t *out_a, uint64_t *out_b)
{
    const char *p = line;
    const char *q = NULL;
    uint64_t a = hex_val(p, &q);
    if (q == p || *q != '-') return 0;
    p = q + 1;
    uint64_t b = hex_val(p, &q);
    if (q == p || b <= a) return 0;
    p = q;
    // Skip perms, offset, dev, inode; treat remaining text as pathname.
    for (int i = 0; i < 4; i++) {
        while (*p == ' ') p++;
        while (*p && *p != ' ') p++;
    }
    while (*p == ' ') p++;
    if (!*p) return 0;
    size_t rl = zslen(g_root_host);
    if (rl == 0 || zsncmp(p, g_root_host, rl) != 0) return 0;
    if (p[rl] != 0 && p[rl] != '/') return 0;
    uintptr_t gate_lo = (uintptr_t)&zdsv_gate_start;
    uintptr_t gate_hi = (uintptr_t)&zdsv_gate_end_sym;
    uintptr_t handler = (uintptr_t)&sigsys_handler;
    uintptr_t tramp = (uintptr_t)&zdsv_exec_trampoline;
    uint64_t protected_lo = gate_lo < handler ? gate_lo : handler;
    uint64_t protected_hi = gate_hi > handler ? gate_hi : handler;
    if (a <= protected_lo && protected_lo < b) return 0;
    if (a <= protected_hi && protected_hi < b) return 0;
    if (a <= tramp && tramp < b) return 0;
    *out_a = a;
    *out_b = b;
    return 1;
}

static int find_first_guest_mapping(uint64_t *out_a, uint64_t *out_b)
{
    long fd = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)"/proc/self/maps",
                    O_RDONLY | O_CLOEXEC, 0, 0, 0);
    if (fd < 0) return 0;
    char buf[4096];
    char line[1024];
    size_t ll = 0;
    int found = 0;
    for (;;) {
        long n = gate6(__NR_read, fd, (long)(uintptr_t)buf, sizeof(buf), 0, 0, 0);
        if (n <= 0) break;
        for (long i = 0; i < n && !found; i++) {
            char c = buf[i];
            if (c == '\n') {
                line[ll] = 0;
                if (maps_line_guest_target(line, out_a, out_b)) found = 1;
                ll = 0;
            } else if (ll + 1 < sizeof(line)) {
                line[ll++] = c;
            }
        }
        if (found) break;
    }
    if (!found && ll > 0) {
        line[ll] = 0;
        if (maps_line_guest_target(line, out_a, out_b)) found = 1;
    }
    gate6(__NR_close, fd, 0, 0, 0, 0, 0);
    return found;
}

static void unmap_guest_file_mappings(void)
{
    for (int i = 0; i < 512; i++) {
        uint64_t a = 0, b = 0;
        if (!find_first_guest_mapping(&a, &b)) break;
        gate6(__NR_munmap, (long)a, (long)(b - a), 0, 0, 0, 0);
    }
}

typedef int (*zd_maps_cb)(const char *line, void *ctx);

static void scan_self_maps(zd_maps_cb cb, void *ctx)
{
    long fd = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)"/proc/self/maps",
                    O_RDONLY | O_CLOEXEC, 0, 0, 0);
    if (fd < 0) return;
    char buf[4096];
    char line[1024];
    size_t ll = 0;
    int stop = 0;
    while (!stop) {
        long n = gate6(__NR_read, fd, (long)(uintptr_t)buf, sizeof(buf), 0, 0, 0);
        if (n <= 0) break;
        for (long i = 0; i < n && !stop; i++) {
            char c = buf[i];
            if (c == '\n') {
                line[ll] = 0;
                if (cb(line, ctx)) stop = 1;
                ll = 0;
            } else if (ll + 1 < sizeof(line)) {
                line[ll++] = c;
            }
        }
    }
    if (!stop && ll > 0) {
        line[ll] = 0;
        (void)cb(line, ctx);
    }
    gate6(__NR_close, fd, 0, 0, 0, 0, 0);
}

// Parse "start-end perms offset dev inode [pathname]" into range and the
// remaining pathname pointer (possibly pointing at an empty string).
static int maps_line_range(const char *line, uint64_t *out_a, uint64_t *out_b,
                           const char **out_path)
{
    const char *p = line;
    const char *q = NULL;
    uint64_t a = hex_val(p, &q);
    if (q == p || *q != '-') return 0;
    p = q + 1;
    uint64_t b = hex_val(p, &q);
    if (q == p || b <= a) return 0;
    p = q;
    for (int i = 0; i < 4; i++) {
        while (*p == ' ') p++;
        while (*p && *p != ' ') p++;
    }
    while (*p == ' ') p++;
    *out_a = a;
    *out_b = b;
    if (out_path) *out_path = p;
    return 1;
}

struct zd_base_snap_ctx {
    int n;
    int overflow;
};

static int base_snap_cb(const char *line, void *vctx)
{
    struct zd_base_snap_ctx *c = (struct zd_base_snap_ctx *)vctx;
    uint64_t a = 0, b = 0;
    if (!maps_line_range(line, &a, &b, NULL)) return 0;
    if (c->n >= ZD_MAX_BASE_MAPS) {
        c->overflow = 1;
        return 1;
    }
    g_base_maps[c->n].addr = a;
    g_base_maps[c->n].len = b - a;
    c->n++;
    return 0;
}

static void snapshot_base_maps(void)
{
    g_base_maps_ready = 0;
    g_base_maps_overflow = 0;
    g_nbase_maps = 0;
    long cur = gate6(__NR_brk, 0, 0, 0, 0, 0, 0);
    if (!syscall_err(cur)) {
        g_base_brk = (uint64_t)cur;
        g_base_brk_valid = 1;
    } else {
        g_base_brk_valid = 0;
    }
    struct zd_base_snap_ctx c;
    c.n = 0;
    c.overflow = 0;
    scan_self_maps(base_snap_cb, &c);
    if (!c.overflow && c.n > 0) {
        g_nbase_maps = c.n;
        g_base_maps_ready = 1;
    } else {
        g_base_maps_overflow = c.overflow;
    }
}

static int range_overlaps_list(uint64_t a, uint64_t b,
                               const struct exec_region *list, int n)
{
    for (int i = 0; i < n; i++) {
        if (!list[i].addr || !list[i].len) continue;
        uint64_t x = list[i].addr;
        uint64_t y = x + list[i].len;
        if (a < y && x < b) return 1;
    }
    return 0;
}

struct zd_anon_find_ctx {
    uint64_t a;
    uint64_t b;
    int found;
};

struct zd_find_addr_ctx {
    uint64_t addr;
    uint64_t a;
    uint64_t b;
    int found;
};

static int find_addr_cb(const char *line, void *vctx)
{
    struct zd_find_addr_ctx *c = (struct zd_find_addr_ctx *)vctx;
    uint64_t a = 0, b = 0;
    if (!maps_line_range(line, &a, &b, NULL)) return 0;
    if (a <= c->addr && c->addr < b) {
        c->a = a;
        c->b = b;
        c->found = 1;
        return 1;
    }
    return 0;
}

static int find_mapping_containing(uint64_t addr, uint64_t *out_a, uint64_t *out_b)
{
    struct zd_find_addr_ctx c;
    c.addr = addr;
    c.a = 0;
    c.b = 0;
    c.found = 0;
    scan_self_maps(find_addr_cb, &c);
    if (!c.found) return 0;
    *out_a = c.a;
    *out_b = c.b;
    return 1;
}

static uint64_t current_thread_pointer(void)
{
#if defined(__aarch64__)
    uint64_t tp;
    __asm__ volatile("mrs %0, tpidr_el0" : "=r"(tp));
    return tp;
#elif defined(__x86_64__)
    uint64_t tp;
    __asm__ volatile("mov %%fs:0, %0" : "=r"(tp));
    return tp;
#else
    return 0;
#endif
}

static int map_path_has_prefix(const char *path, const char *prefix)
{
    size_t pl = zslen(prefix);
    if (pl == 0 || zsncmp(path, prefix, pl) != 0) return 0;
    return path[pl] == 0 || path[pl] == '/' || path[pl] == ' ' || path[pl] == ':';
}

static int guest_map_reclaimable_path(const char *path)
{
    if (!path || path[0] == 0) return 1; // unnamed anonymous mapping
    if (path[0] == '[' && zsncmp(path, "[anon:", 6) == 0) return 1;
    // Guest memfd / /dev/zero mappings are not under the rootfs path but are
    // file-backed allocations owned by the previous guest image.
    if (zsncmp(path, "/memfd:", 7) == 0) return 1;
    if (map_path_has_prefix(path, "/dev/zero")) return 1;
    if (g_root_host[0] && map_path_has_prefix(path, g_root_host)) return 1;
    for (int i = 0; i < g_nbinds; i++) {
        if (g_binds[i].host[0] && map_path_has_prefix(path, g_binds[i].host))
            return 1;
    }
    return 0;
}

static int guest_map_find_cb(const char *line, void *vctx)
{
    struct zd_anon_find_ctx *c = (struct zd_anon_find_ctx *)vctx;
    uint64_t a = 0, b = 0;
    const char *path = NULL;
    if (!maps_line_range(line, &a, &b, &path)) return 0;
    // Reclaim unknown anonymous mappings, [anon:*], guest memfd//dev/zero
    // mappings, and mappings under rootfs/binds. [heap] is handled separately
    // by restoring the baseline brk; [stack]/[vdso]/[vvar]/[sigpage] belong to
    // the host or are protected by the baseline snapshot.
    if (!guest_map_reclaimable_path(path)) return 0;
    if (range_overlaps_list(a, b, g_base_maps, g_nbase_maps)) return 0;
    if (range_overlaps_list(a, b, g_reclaim_keep, g_reclaim_nkeep)) return 0;
    c->a = a;
    c->b = b;
    c->found = 1;
    return 1;
}

// Reclaim mappings that belong to the previous guest image. Called only when
// an image was already running (old_was_mapped), after the old ELF regions and
// rootfs file mappings have been removed, and with every mapping needed by the
// new image / current handler / baseline host runtime in g_reclaim_keep. Fails
// closed: if the baseline snapshot is unavailable or overflowed, nothing is
// reclaimed.
static void reclaim_guest_anon_mappings(void)
{
    if (!g_base_maps_ready || g_base_maps_overflow || g_nbase_maps <= 0) return;
    if (g_base_brk_valid) {
        long cur = gate6(__NR_brk, 0, 0, 0, 0, 0, 0);
        if (!syscall_err(cur) && (uint64_t)cur > g_base_brk) {
            (void)gate6(__NR_brk, (long)g_base_brk, 0, 0, 0, 0, 0);
        }
    }
    for (int i = 0; i < 2048; i++) {
        struct zd_anon_find_ctx c;
        memset(&c, 0, sizeof(c));
        scan_self_maps(guest_map_find_cb, &c);
        if (!c.found) break;
        long r = gate6(__NR_munmap, (long)c.a, (long)(c.b - c.a), 0, 0, 0, 0);
        if (r != 0) break;
    }
}

struct zd_dirent64 {
    uint64_t d_ino;
    int64_t d_off;
    unsigned short d_reclen;
    unsigned char d_type;
    char d_name[];
};

static int zgettid(void)
{
    return (int)gate6(ZD_NR_gettid, 0, 0, 0, 0, 0, 0);
}

static int exec_lock_acquire(void)
{
    int self = zgettid();
    if (self <= 0) return -EAGAIN;
    for (;;) {
        int expected = 0;
        if (__atomic_compare_exchange_n(&g_exec_lock_owner, &expected, self, 0,
                                        __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
            return 0;
        }
        if (expected == self) {
            // Same-thread reentry (SA_NODEFER lets a guest signal handler run
            // while this thread holds the exec lock). Fail closed: never let
            // the nested exec overwrite shared argv/envp buffers or release
            // the outer exec's lock. Only the outermost exec may finish.
            return -EAGAIN;
        }
        // A fork/posix_spawn child inherits the parent's owner value even
        // though that tid does not exist in the child's task table. Treat a
        // missing/zombie owner as stale and take over with a CAS so the child
        // can exec instead of spinning forever; a live sibling owner remains
        // exclusive.
        if (expected > 0 && task_is_zombie(expected)) {
            int stale = expected;
            if (__atomic_compare_exchange_n(&g_exec_lock_owner, &stale, self, 0,
                                            __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
                // Any kill_owner inherited from a parent forked mid-sweep is
                // stale in this child; clear it before this exec starts.
                __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
                return 0;
            }
            continue;
        }
        struct timespec ts;
        ts.tv_sec = 0;
        ts.tv_nsec = 2 * 1000 * 1000;
        (void)gate6(__NR_nanosleep, (long)(uintptr_t)&ts, 0, 0, 0, 0, 0);
    }
}

static void exec_lock_release(void)
{
    if (__atomic_load_n(&g_exec_lock_owner, __ATOMIC_ACQUIRE) == zgettid()) {
        __atomic_store_n(&g_exec_lock_owner, 0, __ATOMIC_RELEASE);
    }
}

static void exec_lock_reset_after_exec(void)
{
    __atomic_store_n(&g_exec_lock_owner, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
}

static int parse_tid_name(const char *name)
{
    int v = 0, digits = 0;
    for (const char *p = name; *p; p++) {
        if (*p < '0' || *p > '9') return -1;
        if (++digits > 9) return -1;
        v = v * 10 + (*p - '0');
    }
    return digits ? v : -1;
}

// An exited thread-group leader stays visible in /proc/self/task as a zombie
// while other threads are still alive, and cannot be reaped from inside the
// group. Treat Z/X entries as already dead so exec's sibling sweep converges.
static int task_is_zombie(int tid)
{
    char path[64];
    size_t o = 0;
    const char prefix[] = "/proc/self/task/";
    for (size_t i = 0; i < sizeof(prefix) - 1; i++) path[o++] = prefix[i];
    char digits[16];
    int nd = 0, v = tid;
    if (v <= 0) return 0;
    while (v > 0 && nd < (int)sizeof(digits)) {
        digits[nd++] = (char)('0' + (v % 10));
        v /= 10;
    }
    while (nd > 0) path[o++] = digits[--nd];
    const char suffix[] = "/stat";
    for (size_t i = 0; i < sizeof(suffix) - 1; i++) path[o++] = suffix[i];
    path[o] = 0;
    long fd = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)path,
                    O_RDONLY | O_CLOEXEC, 0, 0, 0);
    if (fd == -ENOENT || fd == -ESRCH) return 1;
    if (fd < 0) return 0;
    char buf[256];
    long n = gate6(__NR_read, fd, (long)(uintptr_t)buf, sizeof(buf) - 1, 0, 0, 0);
    gate6(__NR_close, fd, 0, 0, 0, 0, 0);
    if (n <= 0) return 0;
    int rp = -1;
    for (long i = 0; i < n; i++) {
        if (buf[i] == ')') rp = (int)i;
    }
    if (rp < 0 || rp + 2 >= n) return 0;
    char st = buf[rp + 2];
    return st == 'Z' || st == 'X' || st == 'x';
}

static int scan_task_tids(int send_sig, long tgid, int *out_rem, int *out_sent)
{
    int self = zgettid();
    long fd = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)"/proc/self/task",
                    O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (fd < 0) return (int)fd;
    unsigned char buf[4096] __attribute__((aligned(8)));
    int rem = 0;
    for (;;) {
        long n = gate6(ZD_NR_getdents64, fd, (long)(uintptr_t)buf, sizeof(buf), 0, 0, 0);
        if (n < 0) {
            if (n == -EINTR) continue;
            gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            return (int)n;
        }
        if (n == 0) break;
        long off = 0;
        while (off < n) {
            struct zd_dirent64 *de = (struct zd_dirent64 *)(buf + off);
            if (de->d_reclen == 0 || off + (long)de->d_reclen > n) break;
            int tid = parse_tid_name(de->d_name);
            if (tid > 0 && tid != self && !task_is_zombie(tid)) {
                rem++;
                if (send_sig && tgid > 0) {
                    long tr = gate6(ZD_NR_tgkill, tgid, tid, SIGSYS, 0, 0, 0);
                    if (tr >= 0 || tr == -ESRCH) {
                        if (out_sent) *out_sent = 1;
                    }
                }
            }
            off += de->d_reclen;
        }
    }
    gate6(__NR_close, fd, 0, 0, 0, 0, 0);
    if (out_rem) *out_rem = rem;
    return 0;
}

// Linux execve kills all sibling threads before replacing the address space.
// In-process exec cannot ask the kernel to do that, so terminate siblings via
// a thread-directed SIGSYS (our reserved handler) that makes only that thread
// invoke the per-thread exit syscall.
static int terminate_other_threads(void)
{
    // No exec owns a kill window here: clear any stale value inherited from
    // a parent forked mid-sweep before any early return (including gettid).
    __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
    int self = zgettid();
    if (self <= 0) return -EAGAIN;
    int rem = 0;
    int r = scan_task_tids(0, 0, &rem, NULL);
    if (r < 0) {
        __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
        return r;
    }
    if (rem == 0) {
        __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
        return 0;
    }
    long tgid = gate6(ZD_NR_getpid, 0, 0, 0, 0, 0, 0);
    if (tgid <= 0) {
        __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
        return -EAGAIN;
    }
    uint64_t kill_owner = ((uint64_t)(uint32_t)tgid << 32) | (uint32_t)self;
    __atomic_store_n(&g_exec_kill_owner, kill_owner, __ATOMIC_RELEASE);
    int sent = 0;
    for (int i = 0; i < 500; i++) {
        r = scan_task_tids(1, tgid, &rem, &sent);
        if (r == 0 && rem == 0) {
            __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
            return 0;
        }
        struct timespec ts;
        ts.tv_sec = 0;
        ts.tv_nsec = 2 * 1000 * 1000;
        gate6(__NR_nanosleep, (long)(uintptr_t)&ts, 0, 0, 0, 0, 0);
    }
    // An exited leader can remain as a zombie task while this thread runs;
    // scan_task_tids ignores Z/X entries rather than waiting for them.
    __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
    return -EAGAIN;
}

static int has_prefix(const char *s, const char *p)
{
    while (*p) {
        if (*s != *p) return 0;
        s++;
        p++;
    }
    return 1;
}

static uint64_t push_bytes(uint64_t sp, const void *src, size_t n)
{
    sp -= n;
    zmemcpy((void *)(uintptr_t)sp, src, n);
    return sp;
}

static int read_shebang(int fd, char *interp, size_t interp_cap,
                        char *opt, size_t opt_cap)
{
    char buf[256];
    long n = gate6(__NR_pread64, fd, (long)(uintptr_t)buf,
                   (long)(sizeof(buf) - 1), 0, 0, 0);
    if (n < 3 || buf[0] != '#' || buf[1] != '!') return 0;
    buf[n] = 0;
    char *p = buf + 2;
    while (*p == ' ' || *p == '\t') p++;
    char *start = p;
    while (*p && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
    size_t ilen = (size_t)(p - start);
    if (ilen == 0 || ilen >= interp_cap) return 0;
    for (size_t i = 0; i < ilen; i++) interp[i] = start[i];
    interp[ilen] = 0;
    while (*p == ' ' || *p == '\t') p++;
    size_t olen = 0;
    while (*p && *p != '\n' && *p != '\r') {
        if (olen + 1 < opt_cap) opt[olen++] = *p;
        p++;
    }
    while (olen > 0 && (opt[olen - 1] == ' ' || opt[olen - 1] == '\t')) olen--;
    opt[olen] = 0;
    return 1;
}

static void zd_notify_exec_parent(int er)
{
    if (!g_exec_notify_active) return;
    volatile int *sh = g_exec_notify_page;
    g_exec_notify_active = 0;
    g_exec_notify_page = NULL;
    if (sh) {
        *sh = (er == 0) ? 1 : (int)er;
        gate6(__NR_futex, (long)(uintptr_t)sh, FUTEX_WAKE, 1, 0, 0, 0);
        gate6(__NR_munmap, (long)(uintptr_t)sh, 4096, 0, 0, 0, 0);
    }
}

static void zd_close_cloexec_fds(void)
{
    // Two passes over /proc/self/fd: count numeric descriptors, then collect
    // every CLOEXEC descriptor including 0/1/2 and descriptors above 2048.
    // There is no fixed 2048-entry cap, so a high fd can never be skipped
    // silently. Single-threaded here (exec already terminated siblings).
    int cap = 0;
    for (int pass = 0; pass < 2; pass++) {
        long dfd = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)"/proc/self/fd",
                         O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
        if (dfd < 0) return;
        int *closelist = NULL;
        int nclose = 0;
        if (pass == 1) {
            size_t bytes = ((size_t)cap + 1) * sizeof(int);
            long mem = gate6(__NR_mmap, 0, (long)bytes, PROT_READ | PROT_WRITE,
                             MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
            if (syscall_err(mem)) {
                gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                return;
            }
            closelist = (int *)(uintptr_t)mem;
        }
        unsigned char buf[4096] __attribute__((aligned(8)));
        for (;;) {
            long n = gate6(ZD_NR_getdents64, dfd, (long)(uintptr_t)buf,
                           sizeof(buf), 0, 0, 0);
            if (n < 0) {
                if (n == -EINTR) continue;
                break;
            }
            if (n == 0) break;
            long off = 0;
            while (off < n) {
                struct zd_dirent64 *de = (struct zd_dirent64 *)(buf + off);
                if (de->d_reclen == 0 || off + (long)de->d_reclen > n) break;
                int fd = parse_tid_name(de->d_name);
                if (fd >= 0 && fd != (int)dfd && !is_internal_fd(fd)) {
                    if (pass == 0) {
                        cap++;
                    } else if (nclose < cap) {
                        long fl = gate6(__NR_fcntl, fd, F_GETFD, 0, 0, 0, 0);
                        if (fl >= 0 && (fl & FD_CLOEXEC)) closelist[nclose++] = fd;
                    }
                }
                off += de->d_reclen;
            }
        }
        gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
        if (pass == 1) {
            for (int i = 0; i < nclose; i++) {
                if (!is_internal_fd(closelist[i])) {
                    (void)gate6(__NR_close, closelist[i], 0, 0, 0, 0, 0);
                }
            }
            if (closelist) {
                gate6(__NR_munmap, (long)(uintptr_t)closelist,
                      (long)(((size_t)cap + 1) * sizeof(int)), 0, 0, 0, 0);
            }
        }
    }
}

struct zd_ksigaction {
    void (*handler)(int);
    unsigned long flags;
    void (*restorer)(void);
    unsigned long mask;
};

static void zd_force_sigsys_unblocked(void)
{
    const unsigned long sigsys_bit = 1UL << (SIGSYS - 1);
    unsigned long cur = 0;
    long qr = gate6(__NR_rt_sigprocmask, 0, 0, (long)(uintptr_t)&cur,
                    (long)sizeof(cur), 0, 0);
    if (qr == 0 && (cur & sigsys_bit)) {
        unsigned long actual = cur & ~sigsys_bit;
        (void)gate6(__NR_rt_sigprocmask, SIG_SETMASK,
                    (long)(uintptr_t)&actual, 0,
                    (long)sizeof(actual), 0, 0);
    }
}

static void zd_reset_guest_signals(void)
{
    for (int sig = 1; sig <= 64; sig++) {
        if (sig == SIGKILL || sig == SIGSTOP) continue;
        if (sig == SIGSYS) {
            // Kernel SIGSYS action is permanently ours; only the virtual
            // guest disposition is reset to SIG_DFL on exec. POSIX/Linux
            // preserves SIG_IGN across exec, so keep an ignored SIGSYS.
            if (g_guest_sigacts[SIGSYS].handler != (uintptr_t)SIG_IGN) {
                memset(&g_guest_sigacts[SIGSYS], 0,
                       sizeof(g_guest_sigacts[SIGSYS]));
            }
            continue;
        }
        uintptr_t h = g_guest_sigacts[sig].handler;
        if (h == 0 || h == (uintptr_t)SIG_IGN) continue;
        struct zd_ksigaction ksa;
        memset(&ksa, 0, sizeof(ksa));
        ksa.handler = SIG_DFL;
        (void)gate6(__NR_rt_sigaction, sig, (long)(uintptr_t)&ksa, 0,
                    (long)sizeof(unsigned long), 0, 0);
        memset(&g_guest_sigacts[sig], 0, sizeof(g_guest_sigacts[sig]));
    }
    stack_t ss;
    memset(&ss, 0, sizeof(ss));
    ss.ss_flags = SS_DISABLE;
    (void)gate6(__NR_sigaltstack, (long)(uintptr_t)&ss, 0, 0, 0, 0, 0);
    for (int i = 0; i < g_ntimers; i++) {
        (void)gate6(__NR_timer_delete, g_timer_ids[i], 0, 0, 0, 0, 0);
    }
    g_ntimers = 0;
    zd_force_sigsys_unblocked();
}

static int do_execve_path_depth(const char *guest_path, int follow,
                                char *const argv[], char *const envp[],
                                uint64_t *out_entry, uint64_t *out_sp, int depth);

static unsigned long long g_exec_random_counter;

static uint64_t zd_mix64(uint64_t x)
{
    x += 0x9e3779b97f4a7c15ULL;
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
    return x ^ (x >> 31);
}

// Refresh AT_RANDOM for every new exec image. Prefer getrandom(2), then
// /dev/urandom (opened nonblocking), and finally a time/pid/tid/counter mix
// fallback. This must never fail or block exec: the 16-byte stack layout is
// always produced, with degraded entropy only when both kernel sources fail.
static void refresh_exec_random(void)
{
    unsigned char buf[16];
    int got = 0;
    long gr = gate6(__NR_getrandom, (long)(uintptr_t)buf,
                    (long)sizeof(buf), 0, 0, 0, 0);
    if (gr == (long)sizeof(buf)) {
        got = 1;
    } else if (gr > 0) {
        size_t off = (size_t)gr;
        while (off < sizeof(buf)) {
            long n = gate6(__NR_getrandom, (long)(uintptr_t)(buf + off),
                           (long)(sizeof(buf) - off), 0, 0, 0, 0);
            if (n == -EINTR) continue;
            if (n <= 0) break;
            off += (size_t)n;
        }
        if (off == sizeof(buf)) got = 1;
    }
    if (!got) {
        long fd = gate6(__NR_openat, AT_FDCWD,
                        (long)(uintptr_t)"/dev/urandom",
                        O_RDONLY | O_CLOEXEC | O_NONBLOCK, 0, 0, 0);
        if (fd >= 0) {
            size_t off = 0;
            while (off < sizeof(buf)) {
                long n = gate6(__NR_read, fd, (long)(uintptr_t)(buf + off),
                               (long)(sizeof(buf) - off), 0, 0, 0);
                if (n == -EINTR) continue;
                if (n <= 0) break;
                off += (size_t)n;
            }
            (void)gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            if (off == sizeof(buf)) got = 1;
        }
    }
    if (!got) {
        struct timespec ts;
        memset(&ts, 0, sizeof(ts));
        long tr = gate6(__NR_clock_gettime, CLOCK_MONOTONIC,
                        (long)(uintptr_t)&ts, 0, 0, 0, 0);
        uint64_t tv = (tr == 0)
                          ? ((uint64_t)ts.tv_sec * 1000000000ULL +
                             (uint64_t)ts.tv_nsec)
                          : 0;
        uint64_t ctr = (uint64_t)++g_exec_random_counter;
        uint64_t pid = (uint64_t)(uint32_t)zgetpid();
        uint64_t tid = (uint64_t)(uint32_t)zgettid();
        uint64_t addr = (uint64_t)(uintptr_t)&ts;
        uint64_t a = zd_mix64(tv ^ (ctr * 0x9e3779b97f4a7c15ULL));
        a ^= zd_mix64((pid << 32) ^ tid ^ ctr ^ addr ^
                      (uint64_t)(uintptr_t)&g_exec_random_counter);
        uint64_t b = zd_mix64(a ^ 0xd1b54a32d192ed03ULL ^ ctr ^
                              ((uint64_t)tr & 0xffffULL));
        for (int i = 0; i < 8; i++) buf[i] = (unsigned char)(a >> (8 * i));
        for (int i = 0; i < 8; i++) buf[8 + i] = (unsigned char)(b >> (8 * i));
    }
    zmemcpy(g_random, buf, sizeof(g_random));
}

// Enforce guest execute permission before ELF/script parsing. The App domain
// may trap faccessat2 as ENOSYS; in that case use fstat owner/group/other
// execute bits as the documented equivalent fallback (supplementary groups
// and ACLs are not represented by this fallback).
static int exec_mode_bits_ok(const struct stat *st)
{
    mode_t m = st->st_mode;
    if (g_euid == 0) return (m & (S_IXUSR | S_IXGRP | S_IXOTH)) != 0;
    if ((uint64_t)st->st_uid == g_euid) return (m & S_IXUSR) != 0;
    if ((uint64_t)st->st_gid == g_egid) return (m & S_IXGRP) != 0;
    return (m & S_IXOTH) != 0;
}

static int check_exec_permission_fd(int fd)
{
    long ar = gate6(__NR_faccessat2, fd, (long)(uintptr_t)"", X_OK,
                    AT_EMPTY_PATH | AT_EACCESS, 0, 0);
    if (ar == 0) return 0;
    struct stat st;
    memset(&st, 0, sizeof(st));
    long fr = gate6(__NR_fstat, fd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    if (ar == -ENOSYS) {
        if (fr < 0) return (int)fr;
        return exec_mode_bits_ok(&st) ? 0 : -EACCES;
    }
    if (ar < 0 && fr == 0 && !S_ISREG(st.st_mode)) {
        // For FIFOs and other non-regular types the kernel may reject X_OK
        // from access(2) even when the execute mode bits are set; preserve
        // the existing exec-path behavior for those targets based on mode bits.
        return exec_mode_bits_ok(&st) ? 0 : -EACCES;
    }
    return (int)ar;
}

static int do_execve_fd(int fd, int close_fd, const char *guest_path,
                        char *const argv[], char *const envp[],
                        uint64_t *out_entry, uint64_t *out_sp, int depth)
{
    if (depth > 4) {
        if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return -ELOOP;
    }
    if (!guest_path) guest_path = "/dev/fd";
    int xr = check_exec_permission_fd(fd);
    if (xr != 0) {
        if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return xr;
    }
    struct elf_plan mplan;
    int r = parse_elf_fd(fd, &mplan);
    if (r == -ENOEXEC) {
        char interp[256], opt[256];
        if (read_shebang(fd, interp, sizeof(interp), opt, sizeof(opt)) == 1) {
            if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            if (depth < 0 || depth >= ZD_MAX_SHEBANG_DEPTH) return -ELOOP;
            char **nargv = g_exec_shebang_argv[depth];
            size_t n = 0;
            if (ZD_MAX_EXEC_VEC < 4) return -E2BIG;
            nargv[n++] = interp;
            if (opt[0]) nargv[n++] = opt;
            nargv[n++] = (char *)guest_path;
            if (argv) {
                for (size_t i = 1; argv[i]; i++) {
                    if (n >= ZD_MAX_EXEC_ITEMS) return -E2BIG;
                    nargv[n++] = argv[i];
                }
            }
            nargv[n] = NULL;
            return do_execve_path_depth(interp, 1, nargv, envp, out_entry, out_sp,
                                        depth + 1);
        }
    }
    if (r != 0) {
        if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return r;
    }

    struct elf_plan iplan;
    memset(&iplan, 0, sizeof(iplan));
    int ifd = -1, has_interp = 0;
    if (mplan.has_interp) {
        ifd = open_guest_file_follow(mplan.interp, 1);
        if (ifd < 0) {
            if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            return ifd;
        }
        r = parse_elf_fd(ifd, &iplan);
        if (r != 0) {
            gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
            if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            return r;
        }
        has_interp = 1;
    }

    size_t argc = 0, envc = 0;
    if (argv) {
        for (size_t i = 0; argv[i]; i++) {
            if (i >= ZD_MAX_EXEC_ITEMS) {
                if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
                if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
                return -E2BIG;
            }
            argc++;
        }
    }
    if (envp) {
        for (size_t i = 0; envp[i]; i++) {
            if (i >= ZD_MAX_EXEC_ITEMS) {
                if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
                if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
                return -E2BIG;
            }
            if (has_prefix(envp[i], "LD_PRELOAD=")) continue;
            envc++;
        }
    }
    const char plat[] = ZD_PLATFORM;
    size_t need = zslen(guest_path) + 1 + sizeof(plat) + sizeof(g_random) + 64;
    if (envp) {
        for (size_t i = 0; envp[i]; i++) {
            if (has_prefix(envp[i], "LD_PRELOAD=")) continue;
            need += zslen(envp[i]) + 1;
        }
    }
    for (size_t i = 0; i < argc; i++) need += zslen(argv[i]) + 1;
    if (need > ZD_EXEC_STR_CAP) {
        if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
        if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return -E2BIG;
    }
    // Copy all guest pointers' contents before unmapping the old image.
    const char *gpath_copy;
    size_t argused = 0;
    {
        size_t n = zslen(guest_path) + 1;
        if (argused + n > sizeof(g_exec_arg_buf)) {
            if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
            if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            return -E2BIG;
        }
        memcpy(g_exec_arg_buf + argused, guest_path, n);
        gpath_copy = g_exec_arg_buf + argused;
        argused += n;
        size_t ei = 0;
        if (envp) {
            for (size_t i = 0; envp[i]; i++) {
                if (has_prefix(envp[i], "LD_PRELOAD=")) continue;
                n = zslen(envp[i]) + 1;
                if (argused + n > sizeof(g_exec_arg_buf)) {
                    if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
                    if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
                    return -E2BIG;
                }
                memcpy(g_exec_arg_buf + argused, envp[i], n);
                g_exec_env_copy[ei++] = g_exec_arg_buf + argused;
                argused += n;
            }
        }
        for (size_t i = 0; i < argc; i++) {
            n = zslen(argv[i]) + 1;
            if (argused + n > sizeof(g_exec_arg_buf)) {
                if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
                if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
                return -E2BIG;
            }
            memcpy(g_exec_arg_buf + argused, argv[i], n);
            g_exec_argv_copy[i] = g_exec_arg_buf + argused;
            argused += n;
        }
    }

    // Linux execve terminates all other threads first; do this before touching
    // the old address space so a pre-unmap failure leaves the old image usable.
    zd_force_sigsys_unblocked();
    r = terminate_other_threads();
    if (r != 0) {
        if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
        if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return r;
    }

    struct mapped_obj main_obj, interp_obj;
    struct exec_region mreg, ireg;
    memset(&main_obj, 0, sizeof(main_obj));
    memset(&interp_obj, 0, sizeof(interp_obj));
    memset(&mreg, 0, sizeof(mreg));
    memset(&ireg, 0, sizeof(ireg));
    int main_is_exec = mplan.is_exec;
    int interp_is_exec = has_interp && iplan.is_exec;
    int main_mapped = 0, interp_mapped = 0;
    int old_was_mapped = g_exec_nregions > 0;
    // Refresh the host baseline on the first actual exec, after launcher/libc
    // lazy setup has settled and before any guest image is mapped. Later execs
    // reuse it (including across fork children) to distinguish host mappings
    // from guest anonymous mappings.
    if (!old_was_mapped) snapshot_base_maps();

    // Stage ET_DYN mappings and the new stack before freeing the old guest
    // image, so ordinary allocation/mprotect failures can still return errno
    // to the still-live old program. ET_EXEC images need their fixed virtual
    // address and are mapped after the old image is unmapped.
    if (!main_is_exec) {
        r = map_parsed_elf(fd, &mplan, &main_obj, &mreg);
        if (r != 0) {
            if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
            if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            return r;
        }
        main_mapped = 1;
    }
    if (has_interp && !interp_is_exec) {
        r = map_parsed_elf(ifd, &iplan, &interp_obj, &ireg);
        if (r != 0) {
            gate6(__NR_munmap, (long)mreg.addr, (long)mreg.len, 0, 0, 0, 0);
            gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
            if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            return r;
        }
        interp_mapped = 1;
    }

    size_t stk_total = 1024 * 1024 + 2 * (size_t)g_pagesz;
    long stk = gate6(__NR_mmap, 0, (long)stk_total, PROT_READ | PROT_WRITE,
                     MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    int se = syscall_err(stk);
    if (se != 0) {
        if (main_mapped) gate6(__NR_munmap, (long)mreg.addr, (long)mreg.len, 0, 0, 0, 0);
        if (interp_mapped) gate6(__NR_munmap, (long)ireg.addr, (long)ireg.len, 0, 0, 0, 0);
        if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
        if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return se;
    }
    uint64_t stk_usable = (uint64_t)stk + (uint64_t)g_pagesz;
    // Isolate the usable 1 MB stack with PROT_NONE guard pages on both sides
    // so it cannot merge with a neighboring image mapping; on Android 17 a
    // later mprotect(PROT_EXEC) on a merged anonymous VMA intermittently
    // fails with EACCES.
    long gm1 = gate6(__NR_mprotect, (long)stk, (long)g_pagesz,
                     PROT_NONE, 0, 0, 0);
    long gm2 = gate6(__NR_mprotect,
                     (long)(stk_usable + 1024 * 1024),
                     (long)g_pagesz, PROT_NONE, 0, 0, 0);
    if (syscall_err(gm1) || syscall_err(gm2)) {
        gate6(__NR_munmap, (long)stk, (long)stk_total, 0, 0, 0, 0);
        if (main_mapped) gate6(__NR_munmap, (long)mreg.addr, (long)mreg.len, 0, 0, 0, 0);
        if (interp_mapped) gate6(__NR_munmap, (long)ireg.addr, (long)ireg.len, 0, 0, 0, 0);
        if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
        if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return -EACCES;
    }

    // From here the old image may be gone. Any failure must not return into
    // unmapped old code; when an old image was present, terminate instead.
    if (old_was_mapped) vseat_seat_pre_exec();
    unmap_exec_regions();
    if (main_is_exec) {
        r = map_parsed_elf(fd, &mplan, &main_obj, &mreg);
        if (r != 0) {
            if (has_interp) gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
            if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            gate6(__NR_munmap, (long)stk, (long)stk_total, 0, 0, 0, 0);
            if (interp_mapped) gate6(__NR_munmap, (long)ireg.addr, (long)ireg.len, 0, 0, 0, 0);
            if (old_was_mapped) {
                zd_notify_exec_parent(r);
                gate6(__NR_exit_group, 127, 0, 0, 0, 0, 0);
                for (;;) { }
            }
            return r;
        }
        main_mapped = 1;
    }
    if (has_interp && interp_is_exec) {
        r = map_parsed_elf(ifd, &iplan, &interp_obj, &ireg);
        if (r != 0) {
            gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
            if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);
            gate6(__NR_munmap, (long)stk, (long)stk_total, 0, 0, 0, 0);
            if (main_mapped) gate6(__NR_munmap, (long)mreg.addr, (long)mreg.len, 0, 0, 0, 0);
            if (old_was_mapped) {
                zd_notify_exec_parent(r);
                gate6(__NR_exit_group, 127, 0, 0, 0, 0, 0);
                for (;;) { }
            }
            return r;
        }
        interp_mapped = 1;
    }
    // Resolve the final executed guest file path while fd is still open. Uses
    // BSS scratch (no extra KB-sized stack frame in a vfork-style child). The
    // guest /proc/self/exe view must never expose the host launcher path.
    int have_final_exe = capture_exec_guest_path(fd, guest_path);
    if (has_interp) {
        gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
        ifd = -1;
    }
    if (close_fd) gate6(__NR_close, fd, 0, 0, 0, 0, 0);

    int is_static = !has_interp;
    if (!has_interp) {
        interp_obj.base = 0;
        interp_obj.entry = main_obj.entry;
    }

    // Drop file-backed mappings of the previous guest image (old ld.so/libc).
    // New main/interp/stack mappings are anonymous and are not touched.
    unmap_guest_file_mappings();

    if (old_was_mapped) {
        g_reclaim_nkeep = 0;
#define ZD_KEEP_REGION(ra, rl) do { \
            if (g_reclaim_nkeep < ZD_MAX_RECLAIM_KEEP) { \
                g_reclaim_keep[g_reclaim_nkeep].addr = (uint64_t)(ra); \
                g_reclaim_keep[g_reclaim_nkeep].len = (uint64_t)(rl); \
                g_reclaim_nkeep++; \
            } \
        } while (0)
        if (main_mapped) ZD_KEEP_REGION(mreg.addr, mreg.len);
        if (interp_mapped) ZD_KEEP_REGION(ireg.addr, ireg.len);
        ZD_KEEP_REGION((uint64_t)stk, stk_total);
        if (g_exec_stack_region.addr) {
            ZD_KEEP_REGION(g_exec_stack_region.addr, g_exec_stack_region.len);
        }
        if (g_exec_notify_active && g_exec_notify_page) {
            ZD_KEEP_REGION((uint64_t)(uintptr_t)g_exec_notify_page, g_pagesz);
        }
        // Protect the calling thread's current stack and TLS mapping. On the
        // main guest thread the stack is g_exec_stack_region, while its TLS is
        // a separate anonymous mapping; a guest pthread calling exec (e.g. a
        // fork child from a worker thread) has its own anonymous stack and TLS
        // outside the baseline. Unmapping either would kill the handler mid-exec
        // (observed as SMOKE_MT SIGSEGV and uv glibc detection failure).
        {
            volatile unsigned char stack_probe = 0;
            uint64_t ka = 0, kb = 0;
            if (find_mapping_containing((uint64_t)(uintptr_t)&stack_probe, &ka, &kb)) {
                ZD_KEEP_REGION(ka, kb - ka);
            }
            uint64_t tp = current_thread_pointer();
            if (tp && find_mapping_containing(tp, &ka, &kb)) {
                ZD_KEEP_REGION(ka, kb - ka);
            }
        }
#undef ZD_KEEP_REGION
        // Reclaim anonymous mappings left by the old guest image (its heap via
        // brk reset, libc/malloc anonymous bss, mmap allocations, thread
        // stacks). Host mappings in the baseline snapshot and the active
        // new-image/old-stack/notify-page ranges stay untouched.
        reclaim_guest_anon_mappings();
    }

    refresh_exec_random();
    uint64_t sp = align_down_u(stk_usable + 1024 * 1024, 16);

    uint64_t *new_argv = g_exec_new_argv;
    uint64_t *new_env = g_exec_new_env;
    for (size_t i = envc; i > 0; i--) {
        const char *s = g_exec_env_copy[i - 1];
        size_t n = zslen(s) + 1;
        sp = push_bytes(sp, s, n);
        new_env[i - 1] = sp;
    }
    for (size_t i = argc; i > 0; i--) {
        const char *s = g_exec_argv_copy[i - 1];
        size_t n = zslen(s) + 1;
        sp = push_bytes(sp, s, n);
        new_argv[i - 1] = sp;
    }
    sp = push_bytes(sp, gpath_copy, zslen(gpath_copy) + 1);
    uint64_t execfn_ptr = sp;
    sp = push_bytes(sp, plat, sizeof(plat));
    uint64_t platform_ptr = sp;
    sp = push_bytes(sp, g_random, sizeof(g_random));
    uint64_t random_ptr = sp;

    uint64_t at[24], av[24];
    int na = 0;
#define ADD_AUX(t, v) do { at[na] = (uint64_t)(t); av[na] = (uint64_t)(v); na++; } while (0)
    ADD_AUX(AT_PHDR, main_obj.phdr);
    ADD_AUX(AT_PHENT, main_obj.phent);
    ADD_AUX(AT_PHNUM, main_obj.phnum);
    ADD_AUX(AT_PAGESZ, g_pagesz);
    ADD_AUX(AT_BASE, is_static ? 0 : interp_obj.base);
    ADD_AUX(AT_FLAGS, 0);
    ADD_AUX(AT_ENTRY, main_obj.entry);
    ADD_AUX(AT_UID, g_uid);
    ADD_AUX(AT_EUID, g_euid);
    ADD_AUX(AT_GID, g_gid);
    ADD_AUX(AT_EGID, g_egid);
    ADD_AUX(AT_PLATFORM, platform_ptr);
    ADD_AUX(AT_HWCAP, g_hwcap);
    ADD_AUX(AT_CLKTCK, g_clktck);
    ADD_AUX(AT_SECURE, 0);
    ADD_AUX(AT_RANDOM, random_ptr);
    ADD_AUX(AT_HWCAP2, g_hwcap2);
    ADD_AUX(AT_EXECFN, execfn_ptr);
    if (g_sysinfo_ehdr) ADD_AUX(AT_SYSINFO_EHDR, g_sysinfo_ehdr);
#undef ADD_AUX

    sp = align_down_u(sp, 16);
    uint64_t total_words = 2ULL * (uint64_t)(na + 1) + (1ULL + envc) + (1ULL + argc) + 1ULL;
    if (total_words & 1ULL) sp -= 8;

    uint64_t zero = 0;
    sp = push_bytes(sp, &zero, 8);
    sp = push_bytes(sp, &zero, 8); // AT_NULL pair
    for (int i = na - 1; i >= 0; i--) {
        sp = push_bytes(sp, &av[i], 8);
        sp = push_bytes(sp, &at[i], 8);
    }
    sp = push_bytes(sp, &zero, 8);
    for (size_t i = envc; i > 0; i--) sp = push_bytes(sp, &new_env[i - 1], 8);
    sp = push_bytes(sp, &zero, 8);
    for (size_t i = argc; i > 0; i--) sp = push_bytes(sp, &new_argv[i - 1], 8);
    uint64_t argc64 = argc;
    sp = push_bytes(sp, &argc64, 8);

    g_exec_nregions = 0;
    g_exec_regions[g_exec_nregions++] = mreg;
    if (has_interp && g_exec_nregions < ZD_MAX_EXEC_REGIONS) {
        g_exec_regions[g_exec_nregions++] = ireg;
    }
    uint64_t old_stk_addr = g_exec_stack_region.addr;
    uint64_t old_stk_len = g_exec_stack_region.len;
    g_exec_stack_region.addr = (uint64_t)stk;
    g_exec_stack_region.len = stk_total;
    g_pending_stack_addr = old_stk_addr;
    g_pending_stack_len = old_stk_addr ? old_stk_len : 0;

    // Kernel exec semantics: close FD_CLOEXEC descriptors, reset caught signal
    // handlers to SIG_DFL (preserve SIG_IGN), drop alternate signal stack and
    // POSIX timers. Internal zd_sv directory fds are protected from the scan.
    zd_close_cloexec_fds();
    vseat_seat_remap_after_exec();
    zd_reset_guest_signals();
    if (have_final_exe && g_exec_exe_guest[0] == '/') {
        (void)zscpy(g_guest_exe, sizeof(g_guest_exe), g_exec_exe_guest);
    }

    *out_entry = interp_obj.entry;
    *out_sp = sp;
    return 0;
}

static int do_execve_path_depth(const char *guest_path, int follow,
                                char *const argv[], char *const envp[],
                                uint64_t *out_entry, uint64_t *out_sp, int depth)
{
    if (!guest_path || guest_path[0] != '/') return -ENOENT;
    int fd = open_guest_file_follow(guest_path, follow);
    if (fd < 0) return fd;
    return do_execve_fd(fd, 1, guest_path, argv, envp, out_entry, out_sp, depth);
}


static void zd_exec_success(ucontext_t *uc, unsigned long *r,
                            uint64_t entry, uint64_t newsp)
{
#if defined(__x86_64__)
    (void)r;
    greg_t *g = uc->uc_mcontext.gregs;
    g[REG_RAX] = 0; g[REG_RBX] = 0; g[REG_RCX] = 0; g[REG_RDX] = 0;
    g[REG_RSI] = 0; g[REG_RDI] = 0; g[REG_RBP] = 0;
    g[REG_R8] = 0; g[REG_R9] = 0; g[REG_R10] = 0; g[REG_R11] = 0;
    g[REG_R12] = 0; g[REG_R13] = 0; g[REG_R14] = 0; g[REG_R15] = 0;
    g[REG_RIP] = (greg_t)entry;
    g[REG_RSP] = (greg_t)newsp;
#else
    for (int i = 0; i < 31; i++) r[i] = 0;
    uc->uc_mcontext.sp = newsp;
    uc->uc_mcontext.pc = entry;
#endif
}

static void zd_exec_success_trampoline(ucontext_t *uc, unsigned long *r,
                                       uint64_t entry, uint64_t newsp,
                                       uint64_t unmap_addr, uint64_t unmap_len)
{
#if defined(__x86_64__)
    (void)r;
    greg_t *g = uc->uc_mcontext.gregs;
    g[REG_RAX] = 0; g[REG_RBX] = 0; g[REG_RCX] = 0; g[REG_RDX] = 0;
    g[REG_RSI] = 0; g[REG_RDI] = 0; g[REG_RBP] = 0;
    g[REG_R8] = 0; g[REG_R9] = 0; g[REG_R10] = 0; g[REG_R11] = 0;
    g[REG_R12] = (greg_t)unmap_addr;
    g[REG_R13] = (greg_t)unmap_len;
    g[REG_R14] = (greg_t)entry;
    g[REG_R15] = 0;
    g[REG_RIP] = (greg_t)(uintptr_t)&zdsv_exec_trampoline;
    g[REG_RSP] = (greg_t)newsp;
#else
    for (int i = 0; i < 31; i++) r[i] = 0;
    r[19] = unmap_addr;
    r[20] = unmap_len;
    r[21] = entry;
    uc->uc_mcontext.sp = newsp;
    uc->uc_mcontext.pc = (uintptr_t)&zdsv_exec_trampoline;
#endif
}

static void set_saved_sp(ucontext_t *uc, uint64_t sp)
{
#if defined(__x86_64__)
    uc->uc_mcontext.gregs[REG_RSP] = (greg_t)sp;
#else
    uc->uc_mcontext.sp = sp;
#endif
}

// Emulate a vfork-style clone/vfork as a private-mm fork. The parent waits
// until the child's in-process execve completes (or the child exits) using a
// MAP_SHARED page + futex; this restores posix_spawn's synchronous exec-error
// reporting without CLONE_VM/CLONE_VFORK shared address space semantics.
static void emulate_vfork_clone(ucontext_t *uc, unsigned long *r, int set_sp)
{
    long shm = gate6(__NR_mmap, 0, 4096, PROT_READ | PROT_WRITE,
                     MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    int se = syscall_err(shm);
    volatile int *sh = (se == 0) ? (volatile int *)(uintptr_t)shm : NULL;
    if (sh) *sh = 0;

    long pid = gate6(__NR_clone, SIGCHLD, 0, 0, 0, 0, 0);
    if (pid < 0) {
        if (sh) gate6(__NR_munmap, (long)(uintptr_t)sh, 4096, 0, 0, 0, 0);
        r[0] = (unsigned long)pid;
        return;
    }
    if (pid == 0) {
        // A vfork emulation child must not inherit in-flight exec
        // coordination state from sibling threads in the parent. The child
        // owns a fresh process image for exec purposes.
        __atomic_store_n(&g_exec_lock_owner, 0, __ATOMIC_RELEASE);
        __atomic_store_n(&g_exec_kill_owner, 0, __ATOMIC_RELEASE);
        g_exec_notify_page = sh;
        g_exec_notify_active = (sh != NULL);
        g_spawn_child = 1;
        if (set_sp && r[1] != 0) set_saved_sp(uc, r[1]);
        r[0] = 0;
        return;
    }

    if (!sh) {
        r[0] = (unsigned long)pid;
        return;
    }

    int child_gone = 0;
    for (;;) {
        if (*sh != 0) break;
        struct timespec ts;
        ts.tv_sec = 0;
        ts.tv_nsec = 10 * 1000 * 1000;
        gate6(__NR_futex, (long)(uintptr_t)sh, FUTEX_WAIT, 0, (long)(uintptr_t)&ts, 0, 0);
        if (*sh != 0) break;
        siginfo_t si;
        memset(&si, 0, sizeof(si));
        long wi = gate6(__NR_waitid, P_PID, pid, (long)(uintptr_t)&si,
                        WEXITED | WNOHANG | WNOWAIT, 0, 0);
        if (wi == -ECHILD) {
            child_gone = 1;
            break;
        }
        if (wi == 0 && si.si_pid == pid) {
            child_gone = 1;
            break;
        }
    }
    int v = *sh;
    gate6(__NR_munmap, (long)(uintptr_t)sh, 4096, 0, 0, 0, 0);
    if (v < 0) {
        int st = 0;
        gate6(__NR_wait4, pid, (long)(uintptr_t)&st, 0, 0, 0, 0);
        r[0] = (unsigned long)v;
    } else if (v == 0 && child_gone) {
        int st = 0;
        gate6(__NR_wait4, pid, (long)(uintptr_t)&st, 0, 0, 0, 0);
        r[0] = (unsigned long)-EIO;
    } else {
        r[0] = (unsigned long)pid;
    }
}

#ifdef ZD_EXEC_RUST
#undef zdsv_user_strcpy
#undef zdsv_copy_user_vec
#undef pread_exact
#undef open_guest_file_follow
#undef parse_elf_fd
#undef map_parsed_elf
#undef unmap_exec_regions
#undef hex_val
#undef maps_line_guest_target
#undef find_first_guest_mapping
#undef unmap_guest_file_mappings
#undef scan_self_maps
#undef maps_line_range
#undef base_snap_cb
#undef snapshot_base_maps
#undef range_overlaps_list
#undef find_addr_cb
#undef find_mapping_containing
#undef current_thread_pointer
#undef map_path_has_prefix
#undef guest_map_reclaimable_path
#undef guest_map_find_cb
#undef reclaim_guest_anon_mappings
#undef zgettid
#undef exec_lock_acquire
#undef exec_lock_release
#undef exec_lock_reset_after_exec
#undef parse_tid_name
#undef task_is_zombie
#undef scan_task_tids
#undef terminate_other_threads
#undef has_prefix
#undef push_bytes
#undef read_shebang
#undef zd_notify_exec_parent
#undef zd_close_cloexec_fds
#undef zd_force_sigsys_unblocked
#undef zd_reset_guest_signals
#undef zd_mix64
#undef refresh_exec_random
#undef exec_mode_bits_ok
#undef check_exec_permission_fd
#undef do_execve_fd
#undef do_execve_path_depth
#undef zd_exec_success
#undef zd_exec_success_trampoline
#undef set_saved_sp
#undef emulate_vfork_clone
/* ===== M4 exec 分发函数（同名替代 oracle C）：转调 Rust 导出 zd_rs_* ===== */
/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static int zdsv_user_strcpy(char *dst, size_t cap, const void *usrc)
{
    return zd_rs_zdsv_user_strcpy(dst, cap, usrc);
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static int zdsv_copy_user_vec(char *const *uvec, char **out, size_t max_out,
                              char *buf, size_t cap, size_t *used)
{
    return zd_rs_zdsv_copy_user_vec(uvec, out, max_out, buf, cap, used);
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static int open_guest_file_follow(const char *guest_path, int follow)
{
    return zd_rs_open_guest_file_follow(guest_path, follow);
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static int zgettid(void)
{
    return zd_rs_zgettid();
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static void snapshot_base_maps(void)
{
    zd_rs_snapshot_base_maps();
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static int exec_lock_acquire(void)
{
    return zd_rs_exec_lock_acquire();
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static void exec_lock_release(void)
{
    zd_rs_exec_lock_release();
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static void exec_lock_reset_after_exec(void)
{
    zd_rs_exec_lock_reset_after_exec();
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static void zd_notify_exec_parent(int er)
{
    zd_rs_zd_notify_exec_parent(er);
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static int do_execve_fd(int fd, int close_fd, const char *guest_path,
                        char *const argv[], char *const envp[],
                        uint64_t *out_entry, uint64_t *out_sp, int depth)
{
    return zd_rs_do_execve_fd(fd, close_fd, guest_path, argv, envp, out_entry, out_sp, depth);
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static void zd_exec_success(ucontext_t *uc, unsigned long *r,
                            uint64_t entry, uint64_t newsp)
{
    zd_rs_zd_exec_success(uc, r, entry, newsp);
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static void zd_exec_success_trampoline(ucontext_t *uc, unsigned long *r,
                                       uint64_t entry, uint64_t newsp,
                                       uint64_t unmap_addr, uint64_t unmap_len)
{
    zd_rs_zd_exec_success_trampoline(uc, r, entry, newsp, unmap_addr, unmap_len);
}

/* 独立开发声明：本分发函数为本项目原创（M4 exec Rust 桥）。 */
static void emulate_vfork_clone(ucontext_t *uc, unsigned long *r, int set_sp)
{
    zd_rs_emulate_vfork_clone(uc, r, set_sp);
}

#endif /* ZD_EXEC_RUST */
struct zd_open_how {
    uint64_t flags;
    uint64_t mode;
    uint64_t resolve;
};

// Linux 64-bit struct msghdr / mmsghdr layouts for AF_UNIX destination
// translation in sendto/sendmsg/sendmmsg.
struct zd_msghdr {
    void *msg_name;
    socklen_t msg_namelen;
    unsigned int __zd_pad1;
    void *msg_iov;
    size_t msg_iovlen;
    void *msg_control;
    size_t msg_controllen;
    unsigned int msg_flags;
    unsigned int __zd_pad2;
};

struct zd_mmsghdr {
    struct zd_msghdr msg;
    unsigned int msg_len;
    unsigned int __zd_pad;
};

struct zd_iovec {
    void *iov_base;
    size_t iov_len;
};

// Compute the total byte length covered by an iovec array. sendmmsg must
// stop after a partial first message, which requires comparing the byte
// count returned by sendmsg against the request's total iov length.
static int zdsv_msghdr_iov_total(const struct zd_msghdr *mh, size_t *total)
{
    *total = 0;
    if (!mh->msg_iovlen) return 0;
    if (mh->msg_iovlen > 1024) return -EMSGSIZE; // UIO_MAXIOV
    if (!mh->msg_iov) return -EFAULT;
    size_t off = 0, rem = mh->msg_iovlen;
    while (rem) {
        struct zd_iovec iov[16];
        size_t cnt = rem > 16 ? 16 : rem;
        if (zdsv_user_read(iov,
                           (const char *)mh->msg_iov + off * sizeof(iov[0]),
                           cnt * sizeof(iov[0])) != 0) {
            return -EFAULT;
        }
        for (size_t i = 0; i < cnt; i++) {
            if (SIZE_MAX - *total < iov[i].iov_len) return -EMSGSIZE;
            *total += iov[i].iov_len;
        }
        off += cnt;
        rem -= cnt;
    }
    return 0;
}

// Translate an AF_UNIX pathname sockaddr (absolute or relative) into a host
// address. bind uses a stable real host path (parent fd resolved to its host
// path plus final name) so stored socket identities do not depend on any
// process's fd table; connect/send use an O_PATH pinned final socket fd via
// /proc/self/fd/N only as a transient syscall argument. Returns 0 on
// translation, 1 when the address should be passed through (non-UNIX,
// abstract, unnamed), negative errno on failure (fail-closed).
static int translate_unix_sockaddr(const struct sockaddr *uaddr, socklen_t ulen,
                                   int is_bind, int follow_final,
                                   struct sockaddr_un *out, socklen_t *outlen,
                                   int *out_pin_fd)
{
    if (out_pin_fd) *out_pin_fd = -1;
    if (!uaddr) return -EFAULT;
    if (ulen < (socklen_t)sizeof(sa_family_t)) return 1;
    sa_family_t fam = 0;
    if (zdsv_user_read(&fam, uaddr, sizeof(fam)) != 0) return -EFAULT;
    if (fam != AF_UNIX) return 1;
    const size_t off = offsetof(struct sockaddr_un, sun_path);
    if (ulen <= (socklen_t)off) return 1;
    if (ulen > (socklen_t)sizeof(struct sockaddr_un)) return -EINVAL;
    struct sockaddr_un raw;
    memset(&raw, 0, sizeof(raw));
    if (zdsv_user_read(&raw, uaddr, (size_t)ulen) != 0) return -EFAULT;
    char path[sizeof(((struct sockaddr_un *)0)->sun_path) + 1];
    size_t plen = (size_t)ulen - off;
    if (plen > sizeof(path) - 1) return -EINVAL;
    zmemcpy(path, raw.sun_path, plen);
    path[plen] = 0;
    if (path[0] == 0) return 1;       // abstract namespace or unnamed

    char abspath[ZD_MAX_PATH];
    int rr;
    if (path[0] == '/') {
        rr = zscpy(abspath, sizeof(abspath), path);
    } else {
        rr = guest_abs_for_at(AT_FDCWD, path, abspath, sizeof(abspath));
    }
    if (rr != 0) return rr;

    if (is_bind) {
        int dfd = -1, owned = 0, ro = 0;
        char name[256];
        rr = resolve_abs_ex(abspath, 0, 0, 0, 0, &dfd, &owned,
                            name, sizeof(name), &ro);
        if (rr != 0) return rr;
        if (ro) {
            if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            return -EACCES;
        }
        char dirhost[ZD_MAX_PATH];
        rr = fd_to_host_path(dfd, dirhost, sizeof(dirhost));
        if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
        if (rr != 0) return rr;
        if (dirhost[0] != '/') return -EACCES;
        char spath[ZD_MAX_PATH];
        if (zscpy(spath, sizeof(spath), dirhost) != 0 ||
            zscat(spath, sizeof(spath), "/") != 0 ||
            zscat(spath, sizeof(spath), name) != 0) {
            return -ENAMETOOLONG;
        }
        size_t hl = zslen(spath);
        if (hl + 1 > sizeof(out->sun_path)) return -ENAMETOOLONG;
        memset(out, 0, sizeof(*out));
        out->sun_family = AF_UNIX;
        zmemcpy(out->sun_path, spath, hl + 1);
        *outlen = (socklen_t)(off + hl + 1);
        return 0;
    }

    for (int attempt = 0; attempt < 8; attempt++) {
        int dfd = -1, owned = 0, ro = 0;
        char name[256];
        rr = resolve_abs_ex(abspath, follow_final, 0, 0, 0, &dfd, &owned,
                            name, sizeof(name), &ro);
        if (rr != 0) return rr;
        if (ro) {
            if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            return -EACCES;
        }
        int pfd = -1;
        int pin = open_pinned_final(dfd, name, &pfd);
        if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
        if (pin == -EAGAIN) continue;
        if (pin != 0) return pin;
        char spath[64];
        int pn = fd_proc_path(pfd, spath, sizeof(spath));
        if (pn != 0) {
            gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
            return pn;
        }
        size_t hl = zslen(spath);
        if (hl + 1 > sizeof(out->sun_path)) {
            gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
            return -ENAMETOOLONG;
        }
        memset(out, 0, sizeof(*out));
        out->sun_family = AF_UNIX;
        zmemcpy(out->sun_path, spath, hl + 1);
        *outlen = (socklen_t)(off + hl + 1);
        if (out_pin_fd) *out_pin_fd = pfd;
        else gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
        return 0;
    }
    return -ELOOP;
}

// Map a stored AF_UNIX host address back to its guest path. Stored addresses
// are real host paths under rootfs/binds; never consult the receiving
// process's fd table (which breaks cross-process peers and leaks internal
// /proc/self/fd/N strings). Fail-closed when the host path is not mappable.
static int unix_stored_to_guest(const char *stored, char *out, size_t cap)
{
    if (!stored || stored[0] != '/') return -EACCES;
    // Reject only procfs fd-magic strings; a literal rootfs filename ending
    // in " (deleted)" is a valid guest socket name and must still map back.
    if (zsncmp(stored, "/proc/self/fd/", 14) == 0) return -EACCES;
    int rr = host_path_to_guest(stored, out, cap);
    return rr == 0 ? 0 : (rr < 0 ? rr : -EACCES);
}

// Rewrite a locally staged AF_UNIX sockaddr to its guest-visible path.
// Returns 1 when no rewrite is needed (non-UNIX/abstract/unnamed), 0 when
// rewritten, or negative errno when the stored address cannot be mapped.
static int unix_rewrite_local(const struct sockaddr *rawp, socklen_t rawlen,
                              struct sockaddr_un *out, socklen_t *outlen)
{
    const size_t off = offsetof(struct sockaddr_un, sun_path);
    if (!rawp || rawlen < (socklen_t)sizeof(sa_family_t)) return 1;
    sa_family_t fam = AF_UNSPEC;
    zmemcpy(&fam, rawp, sizeof(fam));
    if (fam != AF_UNIX) return 1;
    if (rawlen <= (socklen_t)off) return 1;
    if (rawlen > (socklen_t)sizeof(struct sockaddr_un)) {
        rawlen = (socklen_t)sizeof(struct sockaddr_un);
    }
    const struct sockaddr_un *raw = (const struct sockaddr_un *)rawp;
    size_t maxp = (size_t)rawlen - off;
    if (maxp > sizeof(raw->sun_path)) maxp = sizeof(raw->sun_path);
    const char *p = raw->sun_path;
    if (p[0] == 0) return 1;
    size_t plen = 0;
    while (plen < maxp && p[plen]) plen++;
    if (plen == 0) return -EACCES;
    char stored[sizeof(raw->sun_path) + 1];
    zmemcpy(stored, p, plen);
    stored[plen] = 0;
    char guest[ZD_MAX_PATH];
    int rr = unix_stored_to_guest(stored, guest, sizeof(guest));
    if (rr != 0) return rr;
    size_t gl = zslen(guest);
    if (gl + 1 > sizeof(out->sun_path)) return -ENAMETOOLONG;
    memset(out, 0, sizeof(*out));
    out->sun_family = AF_UNIX;
    zmemcpy(out->sun_path, guest, gl + 1);
    *outlen = (socklen_t)(off + gl + 1);
    return 0;
}

// Copy a locally captured getsockname/getpeername/accept/recv address back to
// guest memory, rewriting host paths to guest paths. Writeback failures are
// propagated (never swallowed) and unmappable addresses fail closed without
// exposing the raw host/procfs string.
static int unix_copy_addr_to_guest(void *ubuf, void *ulenp, socklen_t cap,
                                   const struct sockaddr *rawp, socklen_t rawlen)
{
    if (!ubuf || !ulenp) return -EFAULT;
    struct sockaddr_un out;
    socklen_t outlen = rawlen;
    int rw = unix_rewrite_local(rawp, rawlen, &out, &outlen);
    if (rw < 0) return rw;
    const void *src = (rw == 0) ? (const void *)&out : (const void *)rawp;
    socklen_t srclen = (rw == 0) ? outlen : rawlen;
    size_t cp = (size_t)srclen < (size_t)cap ? (size_t)srclen : (size_t)cap;
    if (cp && zdsv_user_write(ubuf, src, cp) != 0) return -EFAULT;
    socklen_t nl = outlen;
    if (zdsv_user_write(ulenp, &nl, sizeof(nl)) != 0) return -EFAULT;
    return 0;
}

// Fallback for hardlinks denied by the Android app-domain SELinux policy
// (untrusted_app cannot create hardlinks in app-private storage). Copy the
// source into a new inode, preserving mode; symlinks are recreated as symlinks.
static int copy_link_fallback(int odfd, const char *oname,
                              int ndfd, const char *nname, int flags)
{
    if (!oname || !nname || !oname[0] || !nname[0]) return -EACCES;
    int follow_old = ((flags & AT_SYMLINK_FOLLOW) != 0);
    if (!follow_old) {
        char lbuf[1024];
        long ln = gate6(__NR_readlinkat, odfd, (long)(uintptr_t)oname,
                        (long)(uintptr_t)lbuf, (long)(sizeof(lbuf) - 1), 0, 0);
        if (ln > 0) {
            if (ln >= (long)sizeof(lbuf) - 1) return -ENAMETOOLONG;
            lbuf[ln] = 0;
            return (int)gate6(__NR_symlinkat, (long)(uintptr_t)lbuf,
                              ndfd, (long)(uintptr_t)nname, 0, 0, 0);
        }
        if (ln < 0 && ln != -EINVAL && ln != -ENOENT) return (int)ln;
    }
    int oflags = O_RDONLY | O_CLOEXEC | (follow_old ? 0 : O_NOFOLLOW);
    long sfd = gate6(__NR_openat, odfd, (long)(uintptr_t)oname, oflags, 0, 0, 0);
    if (sfd < 0) return (int)sfd;
    struct stat st;
    long fr = gate6(__NR_fstat, sfd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    if (fr < 0) {
        gate6(__NR_close, sfd, 0, 0, 0, 0, 0);
        return (int)fr;
    }
    if ((st.st_mode & S_IFMT) != S_IFREG) {
        gate6(__NR_close, sfd, 0, 0, 0, 0, 0);
        return -EPERM;
    }
    long dfd = gate6(__NR_openat, ndfd, (long)(uintptr_t)nname,
                     O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW,
                     (long)(st.st_mode & 07777), 0, 0);
    if (dfd < 0) {
        gate6(__NR_close, sfd, 0, 0, 0, 0, 0);
        return (int)dfd;
    }
    int err = 0;
    uint64_t off = 0;
    unsigned char buf[8192];
    while (off < (uint64_t)st.st_size) {
        size_t want = (size_t)((uint64_t)st.st_size - off);
        if (want > sizeof(buf)) want = sizeof(buf);
        long rn = gate6(__NR_pread64, sfd, (long)(uintptr_t)buf,
                        (long)want, (long)off, 0, 0);
        if (rn < 0 && rn == -EINTR) continue;
        if (rn <= 0) { err = (rn < 0) ? (int)rn : -EIO; break; }
        size_t done = 0;
        while (done < (size_t)rn) {
            long wn = gate6(__NR_pwrite64, dfd, (long)(uintptr_t)(buf + done),
                            (long)((size_t)rn - done), (long)(off + done), 0, 0);
            if (wn < 0 && wn == -EINTR) continue;
            if (wn <= 0) { err = (wn < 0) ? (int)wn : -EIO; break; }
            done += (size_t)wn;
        }
        if (err) break;
        off += (uint64_t)rn;
    }
    if (!err) {
        long cr = gate6(__NR_fchmodat, ndfd, (long)(uintptr_t)nname,
                        (long)(st.st_mode & 07777), 0, 0, 0);
        if (cr < 0) err = (int)cr;
    }
    gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
    gate6(__NR_close, sfd, 0, 0, 0, 0, 0);
    if (err) {
        gate6(__NR_unlinkat, ndfd, (long)(uintptr_t)nname, 0, 0, 0, 0);
        return err;
    }
    return 0;
}

static long close_range_skip_internal(unsigned int first, unsigned int last,
                                      unsigned int flags)
{
    unsigned int internal[ZD_MAX_BINDS + 3];
    int n = 0;
    if (first > last) {
        return gate6(__NR_close_range, first, last, flags, 0, 0, 0);
    }
    if (flags & ~(CLOSE_RANGE_CLOEXEC | CLOSE_RANGE_UNSHARE)) {
        return -EINVAL;
    }
    if (g_rootfd >= 0 && (unsigned int)g_rootfd >= first &&
        (unsigned int)g_rootfd <= last) internal[n++] = (unsigned int)g_rootfd;
    if (g_vseat.seat_fd >= 0 && (unsigned int)g_vseat.seat_fd >= first &&
        (unsigned int)g_vseat.seat_fd <= last) {
        internal[n++] = (unsigned int)g_vseat.seat_fd;
    }
    for (int i = 0; i < g_nbinds; i++) {
        if (g_binds[i].fd >= 0 && (unsigned int)g_binds[i].fd >= first &&
            (unsigned int)g_binds[i].fd <= last) {
            internal[n++] = (unsigned int)g_binds[i].fd;
        }
    }
    if (n == 0) return gate6(__NR_close_range, first, last, flags, 0, 0, 0);
    if (flags & CLOSE_RANGE_UNSHARE) {
        // Crossing internal fds forces us to split the close into subranges.
        // Trigger the kernel's files_struct unshare up front via CLOEXEC on an
        // internal fd that is already CLOEXEC, so UNSHARE always takes effect
        // even when the requested range contains only internal fds.
        ensure_rootfd();
        if (g_rootfd < 0) return -EBADF;
        long ur = gate6(__NR_close_range, g_rootfd, g_rootfd,
                        CLOSE_RANGE_UNSHARE | CLOSE_RANGE_CLOEXEC, 0, 0, 0);
        if (ur < 0) return ur;
        flags &= ~CLOSE_RANGE_UNSHARE;
    }
    for (int i = 0; i < n; i++) {
        for (int j = i + 1; j < n; j++) {
            if (internal[j] < internal[i]) {
                unsigned int t = internal[i];
                internal[i] = internal[j];
                internal[j] = t;
            }
        }
    }
    unsigned int cur = first;
    long rr = 0;
    for (int i = 0; i < n; i++) {
        unsigned int fd = internal[i];
        if (fd < cur) continue;
        if (fd > last) break;
        if (cur < fd) {
            rr = gate6(__NR_close_range, cur, fd - 1, flags, 0, 0, 0);
            if (rr < 0) return rr;
        }
        if (fd == last) {
            return rr;
        }
        cur = fd + 1;
    }
    if (cur <= last) {
        rr = gate6(__NR_close_range, cur, last, flags, 0, 0, 0);
    }
    return rr;
}

static long getdents64_filter(int fd, void *buf, size_t count)
{
    char hp[2048];
    int filter = 0;
    if (fd_to_host_path(fd, hp, sizeof(hp)) == 0) {
        size_t hl = zslen(hp);
        if (hl >= 9 && zsncmp(hp, "/proc/", 6) == 0 &&
            zscmp(hp + hl - 3, "/fd") == 0) {
            filter = 1;
        }
    }
    for (;;) {
        long n = gate6(ZD_NR_getdents64, fd, (long)(uintptr_t)buf,
                       (long)count, 0, 0, 0);
        if (n <= 0 || !filter) return n;
        size_t pos = 0, out = 0;
        while (pos + offsetof(struct zd_dirent64, d_name) <= (size_t)n) {
            struct zd_dirent64 *d =
                (struct zd_dirent64 *)((char *)buf + pos);
            if (d->d_reclen < offsetof(struct zd_dirent64, d_name) + 1 ||
                pos + d->d_reclen > (size_t)n) {
                break;
            }
            int keep = 1;
            int val = 0, digits = 0, alldig = 1;
            size_t maxn = d->d_reclen - offsetof(struct zd_dirent64, d_name);
            for (size_t i = 0; i < maxn && d->d_name[i]; i++) {
                char c = d->d_name[i];
                if (c >= '0' && c <= '9') {
                    digits++;
                    if (digits <= 9) val = val * 10 + (c - '0');
                } else {
                    alldig = 0;
                    break;
                }
            }
            if (alldig && digits > 0 && digits <= 9 && is_internal_fd(val)) {
                keep = 0;
            }
            if (keep) {
                if (out != pos) {
                    for (size_t k = 0; k < d->d_reclen; k++) {
                        ((char *)buf)[out + k] = ((char *)buf)[pos + k];
                    }
                }
                out += d->d_reclen;
            }
            pos += d->d_reclen;
        }
        if (out > 0) return (long)out;
    }
}

// ===== 热路径快速解析（v2）：简单绝对路径的内核 openat2 预检 =====
// 只对规范、无 . / .. / 重复或尾随斜杠、且不落在 /proc /sys 保护 bind
// 的绝对 guest 路径做一次快速尝试。RESOLVE_NO_SYMLINKS / NO_MAGICLINKS /
// NO_XDEV / BENEATH 保证成功路径没有越界、符号链接或挂载点穿越；任何失败
// （包括 symlink、缺失、权限、非法 flags、内核不支持）都返回 0 回退原有
// resolve_at() 逐组件解析器，保持原有错误码与路径/exec 语义不变。
static int zd_fast_simple_rel(const char *path, int *out_base_fd,
                              const char **out_rel, size_t *out_comp_count)
{
    if (!path || path[0] != '/' || path[1] == 0) return 0;
    size_t plen = zslen(path);
    if (plen >= ZD_MAX_PATH || path[plen - 1] == '/') return 0;
    size_t comps = 0;
    const char *p = path + 1;
    while (*p) {
        const char *cs = p;
        while (*p && *p != '/') p++;
        size_t cl = (size_t)(p - cs);
        if (cl == 0 || cl > 255) return 0;
        if ((cl == 1 && cs[0] == '.') ||
            (cl == 2 && cs[0] == '.' && cs[1] == '.')) return 0;
        comps++;
        if (*p == '/') {
            if (p[1] == 0 || p[1] == '/') return 0;
            p++;
        }
    }
    ensure_rootfd();
    if (g_rootfd < 0) return 0;
    const struct bind_ent *b = NULL;
    size_t skip = 0;
    int base_fd = g_rootfd;
    const char *rel = path + 1;
    if (match_bind(path, &b, &skip) == 0 && b != NULL) {
        if (b->kind != ZD_BIND_NORMAL) return 0;
        if (b->fd < 0 || path[skip] != '/' || path[skip + 1] == 0) return 0;
        base_fd = b->fd;
        rel = path + skip + 1;
    }
    if (!*rel) return 0;
    *out_base_fd = base_fd;
    *out_rel = rel;
    *out_comp_count = comps;
    return 1;
}

static int zd_fast_open_simple(const char *path, int flags, unsigned long mode,
                               long *out_fd)
{
    int base_fd;
    const char *rel;
    size_t comps;
    if (!zd_fast_simple_rel(path, &base_fd, &rel, &comps)) return 0;
    int need_mode = ((flags & O_CREAT) != 0);
#ifdef O_TMPFILE
    if ((flags & O_TMPFILE) == O_TMPFILE) need_mode = 1;
#endif
    struct zd_open_how how;
    how.flags = (uint64_t)(unsigned int)flags;
    how.mode = need_mode ? (uint64_t)(mode & 07777) : 0;
    how.resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
                  RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV;
    long fd = gate6(__NR_openat2, base_fd, (long)(uintptr_t)rel,
                    (long)(uintptr_t)&how, (long)sizeof(how), 0, 0);
    if (fd < 0) return 0;
    if (g_stats_enabled) {
        g_stats.resolve_calls++;
        g_stats.resolve_steps += comps;
    }
    *out_fd = fd;
    return 1;
}

static int zd_fast_stat_simple(const char *path, int follow, long guest_flags,
                               void *guest_st, long *out_ret)
{
    unsigned long known_flags = (unsigned long)(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH);
    if (((unsigned long)guest_flags & ~known_flags) != 0) return 0;
    int base_fd;
    const char *rel;
    size_t comps;
    if (!zd_fast_simple_rel(path, &base_fd, &rel, &comps)) return 0;
    struct zd_open_how how;
    // follow=0（lstat）用 O_NOFOLLOW 取得 symlink 本身；follow=1 不带
    // O_NOFOLLOW，让内核 NO_SYMLINKS 在最终分量是 symlink 时返回 ELOOP 并回退
    // 原解析器（不能像 O_PATH|O_NOFOLLOW 那样直接 stat symlink 而绕过跟随/限制）。
    how.flags = O_PATH | O_CLOEXEC | (follow ? 0 : O_NOFOLLOW);
    how.mode = 0;
    how.resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
                  RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV;
    long pfd = gate6(__NR_openat2, base_fd, (long)(uintptr_t)rel,
                     (long)(uintptr_t)&how, (long)sizeof(how), 0, 0);
    if (pfd < 0) return 0;
    struct stat st;
    long fr = gate6(__NR_fstat, pfd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
    if (fr < 0) return 0;
    if (g_fake_root) {
        st.st_uid = 0;
        st.st_gid = 0;
    }
    if (zdsv_user_write(guest_st, &st, sizeof(st)) != 0) {
        *out_ret = -EFAULT;
    } else {
        *out_ret = 0;
    }
    if (g_stats_enabled) {
        g_stats.resolve_calls++;
        g_stats.resolve_steps += comps;
    }
    return 1;
}

static int zd_fast_readlink_simple(const char *path, void *guest_buf,
                                   size_t bufsiz, long *out_ret)
{
    int base_fd;
    const char *rel;
    size_t comps;
    if (!zd_fast_simple_rel(path, &base_fd, &rel, &comps)) return 0;
    const char *slash = NULL;
    for (const char *q = rel; *q; q++) {
        if (*q == '/') slash = q;
    }
    int pfd = -1;
    const char *name = rel;
    if (slash) {
        size_t plen = (size_t)(slash - rel);
        if (plen == 0 || plen >= ZD_MAX_PATH) return 0;
        char parent[ZD_MAX_PATH];
        zmemcpy(parent, rel, plen);
        parent[plen] = 0;
        struct zd_open_how how;
        how.flags = O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW;
        how.mode = 0;
        how.resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
                      RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV;
        long fd = gate6(__NR_openat2, base_fd, (long)(uintptr_t)parent,
                        (long)(uintptr_t)&how, (long)sizeof(how), 0, 0);
        if (fd < 0) return 0;
        pfd = (int)fd;
        name = slash + 1;
    }
    long rr = gate5(__NR_readlinkat, pfd >= 0 ? pfd : base_fd,
                    (long)(uintptr_t)name, (long)(uintptr_t)guest_buf,
                    (long)bufsiz);
    if (pfd >= 0) gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
    if (g_stats_enabled) {
        g_stats.resolve_calls++;
        g_stats.resolve_steps += comps;
    }
    *out_ret = rr;
    return 1;
}

static void handle_syscall(ucontext_t *uc, unsigned long *r, long nr, int *jumped)
{
    *jumped = 0;
    long ret = -ENOSYS;

    // Opt-in fake-root virtual identity (ZD_SV_FAKE_ROOT=1). This block is
    // only reachable when the identity syscalls are present in the trap table
    // installed by install_filter(); with the switch off the table and old
    // behavior are untouched. It matches production zd_proot -0's static
    // virtual root identity and never changes host credentials/files/UTS.
    if (g_fake_root) {
        if (nr == __NR_getuid || nr == __NR_geteuid ||
            nr == __NR_getgid || nr == __NR_getegid) {
            r[0] = 0;
            return;
        }
        if (nr == __NR_getresuid || nr == __NR_getresgid) {
            r[0] = (unsigned long)identity_getresx((long)r[0], (long)r[1],
                                                   (long)r[2]);
            return;
        }
        if (nr == __NR_setuid || nr == __NR_setgid ||
            nr == __NR_setreuid || nr == __NR_setregid ||
            nr == __NR_setresuid || nr == __NR_setresgid) {
            r[0] = 0;
            return;
        }
        if (nr == __NR_setgroups) {
            r[0] = (unsigned long)identity_validate_setgroups(r[0], r[1]);
            return;
        }
        if (nr == __NR_capset) {
            r[0] = (unsigned long)identity_validate_capset(r[0], r[1]);
            return;
        }
        if (nr == __NR_fchown || nr == __NR_fchownat) {
            r[0] = 0;
            return;
        }
        if (nr == __NR_chroot || nr == __NR_sethostname ||
            nr == __NR_setdomainname) {
            r[0] = 0;
            return;
        }
        if (nr == __NR_fstat) {
            r[0] = (unsigned long)identity_fstat_guest((int)r[0], r[1]);
            return;
        }
        if (nr == __NR_getsockopt) {
            r[0] = (unsigned long)identity_getsockopt(r);
            return;
        }
    }

    if (nr == ZD_NR_getdents64) {
        if (is_internal_fd((int)r[0])) {
            r[0] = (unsigned long)-EBADF;
            return;
        }
        ret = getdents64_filter((int)r[0], (void *)(uintptr_t)r[1],
                                (size_t)r[2]);
        r[0] = (unsigned long)ret;
        return;
    }
    if (nr == __NR_close) {
        int fd = (int)r[0];
        if (is_internal_fd(fd)) {
            r[0] = (unsigned long)-EBADF;
            return;
        }
        ret = gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        r[0] = (unsigned long)ret;
        return;
    }
    if (nr == __NR_dup) {
        if (is_internal_fd((int)r[0])) {
            r[0] = (unsigned long)-EBADF;
            return;
        }
        r[0] = (unsigned long)gate6(__NR_dup, (long)r[0], 0, 0, 0, 0, 0);
        return;
    }
#ifdef __NR_dup2
    if (nr == __NR_dup2) {
        if (is_internal_fd((int)r[0]) || is_internal_fd((int)r[1])) {
            r[0] = (unsigned long)-EBADF;
            return;
        }
        r[0] = (unsigned long)gate6(__NR_dup2, (long)r[0], (long)r[1],
                                    0, 0, 0, 0);
        return;
    }
#endif
    if (nr == __NR_dup3) {
        if (is_internal_fd((int)r[0]) || is_internal_fd((int)r[1])) {
            r[0] = (unsigned long)-EBADF;
            return;
        }
        r[0] = (unsigned long)gate6(__NR_dup3, (long)r[0], (long)r[1],
                                    (long)r[2], 0, 0, 0);
        return;
    }
    if (nr == __NR_fstat) {
        int fd = (int)r[0];
        if (fd < 0 || is_internal_fd(fd)) {
            r[0] = (unsigned long)-EBADF;
            return;
        }
        if (g_vseat.configured && vseat_fd_is_seat(fd)) {
            if (!g_vseat.active || g_vseat.failed) {
                r[0] = (unsigned long)-EIO;
                return;
            }
            struct stat st;
            vseat_fill_fake_stat(&st);
            if (zdsv_user_write((void *)(uintptr_t)r[1], &st, sizeof(st)) != 0) {
                r[0] = (unsigned long)-EFAULT;
                return;
            }
            r[0] = 0;
            return;
        }
        r[0] = (unsigned long)gate6(__NR_fstat, (long)fd, (long)r[1],
                                    0, 0, 0, 0);
        return;
    }
    if (nr == __NR_ioctl) {
        r[0] = (unsigned long)vseat_handle_ioctl(
            (int)r[0], r[1], (void *)(uintptr_t)r[2], uc);
        return;
    }
#ifdef __NR_setsid
    if (nr == __NR_setsid) {
        if (!g_vseat.configured) {
            ret = gate6(__NR_setsid, 0, 0, 0, 0, 0, 0);
            r[0] = (unsigned long)ret;
            return;
        }
        /* Single-seat/single-session boundary: guest code may not create a
         * new kernel session and escape the seat's session ownership. */
        r[0] = (unsigned long)-EPERM;
        return;
    }
#endif
    if (nr == __NR_read) {
        r[0] = (unsigned long)vseat_handle_read(
            (int)r[0], (void *)(uintptr_t)r[1], (size_t)r[2], uc, 0, 0);
        return;
    }
    if (nr == __NR_readv) {
        r[0] = (unsigned long)vseat_handle_read(
            (int)r[0], (void *)(uintptr_t)r[1], (size_t)r[2], uc, 1, r[2]);
        return;
    }
    if (nr == __NR_write) {
        r[0] = (unsigned long)vseat_handle_write(
            (int)r[0], (const void *)(uintptr_t)r[1], (size_t)r[2], uc, 0, 0);
        return;
    }
    if (nr == __NR_writev) {
        r[0] = (unsigned long)vseat_handle_write(
            (int)r[0], (const void *)(uintptr_t)r[1], (size_t)r[2], uc, 1, r[2]);
        return;
    }
    if (nr == __NR_fcntl) {
        if (is_internal_fd((int)r[0])) {
            r[0] = (unsigned long)-EBADF;
            return;
        }
        r[0] = (unsigned long)gate6(__NR_fcntl, (long)r[0], (long)r[1],
                                    (long)r[2], 0, 0, 0);
        return;
    }
    if (nr == __NR_close_range) {
        r[0] = (unsigned long)close_range_skip_internal(
            (unsigned int)r[0], (unsigned int)r[1], (unsigned int)r[2]);
        return;
    }
    if (nr == __NR_exit_group) {
        if (g_exec_notify_active) zd_notify_exec_parent(-EIO);
        if (g_stats_enabled) stats_emit();
        ret = gate6(__NR_exit_group, (long)r[0], 0, 0, 0, 0, 0);
        r[0] = (unsigned long)ret;
        return;
    }
    if (nr == __NR_exit) {
        if (g_exec_notify_active) zd_notify_exec_parent(-EIO);
        ret = gate6(__NR_exit, (long)r[0], 0, 0, 0, 0, 0);
        r[0] = (unsigned long)ret;
        return;
    }
    if (nr == __NR_timer_create) {
        long rr = gate6(nr, (long)r[0], (long)r[1], (long)r[2], 0, 0, 0);
        if (rr == 0 && r[2] && g_ntimers < ZD_MAX_TIMERS) {
            int id = 0;
            if (zdsv_user_read(&id, (const void *)(uintptr_t)r[2], sizeof(id)) == 0) {
                g_timer_ids[g_ntimers++] = id;
            }
        }
        r[0] = (unsigned long)rr;
        return;
    }
    if (nr == __NR_timer_delete) {
        int id = (int)r[0];
        long rr = gate6(nr, (long)r[0], 0, 0, 0, 0, 0);
        if (rr == 0 || rr == -EINVAL) {
            for (int i = 0; i < g_ntimers; i++) {
                if (g_timer_ids[i] == id) {
                    g_timer_ids[i] = g_timer_ids[--g_ntimers];
                    break;
                }
            }
        }
        r[0] = (unsigned long)rr;
        return;
    }

    // Force glibc to fall back from clone3; convert vfork-style process creation
    // into a private-mm fork, then let sigreturn resume the child exactly where
    // the guest expected (SP=child_stack, x0=0).
    if (nr == __NR_clone3) {
        if (g_stats_enabled) g_stats.clone3_enosys++;
        r[0] = (unsigned long)-ENOSYS;
        return;
    }
    if (nr == __NR_clone) {
        unsigned long flags = r[0];
        if ((flags & CLONE_VFORK) != 0) {
            if (g_stats_enabled) g_stats.vfork_emul++;
            emulate_vfork_clone(uc, r, 1);
            return;
        }
    }
#ifdef __NR_vfork
    if (nr == __NR_vfork) {
        if (g_stats_enabled) g_stats.vfork_emul++;
        emulate_vfork_clone(uc, r, 0);
        return;
    }
#endif

    if (nr == __NR_sendto) {
        if (!r[4] || r[5] == 0) {
            ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                        (long)r[4], (long)r[5]);
        } else {
            struct sockaddr_un su;
            socklen_t sul = 0;
            int pin = -1;
            int tr = translate_unix_sockaddr((const struct sockaddr *)(uintptr_t)r[4],
                                             (socklen_t)r[5], 0, 1, &su, &sul,
                                             &pin);
            if (tr == 0) {
                ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                            (long)(uintptr_t)&su, (long)sul);
                if (pin >= 0) gate6(__NR_close, pin, 0, 0, 0, 0, 0);
            } else if (tr < 0) {
                ret = tr;
            } else {
                ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                            (long)r[4], (long)r[5]);
            }
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_sendmsg) {
        if (!r[1]) {
            ret = gate6(nr, (long)r[0], 0, (long)r[2], 0, 0, 0);
        } else {
            struct zd_msghdr mh;
            if (zdsv_user_read(&mh, (const void *)(uintptr_t)r[1], sizeof(mh)) != 0) {
                r[0] = (unsigned long)-EFAULT;
                return;
            }
            int tr = 1;
            struct sockaddr_un su;
            socklen_t sul = 0;
            int pin = -1;
            if (mh.msg_name && mh.msg_namelen) {
                tr = translate_unix_sockaddr((const struct sockaddr *)mh.msg_name,
                                             mh.msg_namelen, 0, 1, &su, &sul,
                                             &pin);
            }
            if (tr == 0) {
                mh.msg_name = &su;
                mh.msg_namelen = sul;
                ret = gate6(nr, (long)r[0], (long)(uintptr_t)&mh, (long)r[2], 0, 0, 0);
                if (pin >= 0) gate6(__NR_close, pin, 0, 0, 0, 0, 0);
            } else if (tr < 0) {
                ret = tr;
            } else {
                ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2], 0, 0, 0);
            }
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_sendmmsg) {
        unsigned int vlen = (unsigned int)r[2];
        struct zd_mmsghdr *arr = (struct zd_mmsghdr *)(uintptr_t)r[1];
        int fd = (int)r[0];
        // Match __sys_sendmmsg error ordering: resolve the fd before reading
        // the mmsghdr vector, so a bad fd reports EBADF even with a bad mvec.
        if (fd < 0 || is_internal_fd(fd) || !zfd_alive(fd)) {
            ret = -EBADF;
        } else if (!zfd_is_socket(fd)) {
            ret = -ENOTSOCK;
        } else if (vlen == 0) {
            // __sys_sendmmsg zeroes/loops after socket lookup without ever
            // dereferencing mmsg when vlen == 0, even if mvec is NULL.
            ret = 0;
        } else if (!arr) {
            ret = -EFAULT;
        } else {
            // Kernel sendmmsg clamps vlen to UIO_MAXIOV (1024). Translate
            // every processed entry and never pass the whole vector raw:
            // that would skip AF_UNIX path translation for vlen > 1024.
            unsigned int n = vlen > 1024 ? 1024 : vlen;
            int sent = 0;
            ret = 0;
            for (unsigned int i = 0; i < n; i++) {
                struct zd_mmsghdr mm;
                if (zdsv_user_read(&mm, &arr[i], sizeof(mm)) != 0) {
                    ret = sent ? sent : -EFAULT;
                    break;
                }
                size_t total_iov = 0;
                int tiov = zdsv_msghdr_iov_total(&mm.msg, &total_iov);
                if (tiov != 0) {
                    ret = sent ? sent : tiov;
                    break;
                }
                struct sockaddr_un su;
                socklen_t sul = 0;
                int pin = -1;
                int tr = 1;
                if (mm.msg.msg_name && mm.msg.msg_namelen) {
                    tr = translate_unix_sockaddr(
                        (const struct sockaddr *)mm.msg.msg_name,
                        mm.msg.msg_namelen, 0, 1, &su, &sul, &pin);
                }
                if (tr < 0) {
                    ret = sent ? sent : tr;
                    break;
                }
                if (tr == 0) {
                    mm.msg.msg_name = &su;
                    mm.msg.msg_namelen = sul;
                }
                long sr = gate6(__NR_sendmsg, (long)r[0],
                                (long)(uintptr_t)&mm.msg, (long)r[3], 0, 0, 0);
                if (pin >= 0) gate6(__NR_close, pin, 0, 0, 0, 0, 0);
                if (sr < 0) {
                    ret = sent ? sent : (int)sr;
                    break;
                }
                unsigned int ulen = (unsigned int)sr;
                if (zdsv_user_write(&arr[i].msg_len, &ulen, sizeof(ulen)) != 0) {
                    ret = sent ? sent : -EFAULT;
                    break;
                }
                sent++;
                ret = sent;
                // A partial first message on a stream socket terminates the
                // batch; do not attempt subsequent entries (and do not let a
                // later zero-length/unrelated entry increment the count).
                if ((size_t)sr < total_iov) break;
            }
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_bind || nr == __NR_connect) {
        struct sockaddr_un su;
        socklen_t sul = 0;
        int pin = -1;
        int is_bind = (nr == __NR_bind);
        int tr = translate_unix_sockaddr((const struct sockaddr *)(uintptr_t)r[1],
                                         (socklen_t)r[2],
                                         is_bind, is_bind ? 0 : 1,
                                         &su, &sul, &pin);
        if (tr == 0) {
            ret = gate6(nr, (long)r[0], (long)(uintptr_t)&su, (long)sul, 0, 0, 0);
            if (pin >= 0) gate6(__NR_close, pin, 0, 0, 0, 0, 0);
        } else if (tr < 0) {
            ret = tr;
        } else {
            ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2], 0, 0, 0);
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_getsockname || nr == __NR_getpeername) {
        if (!r[1] || !r[2]) {
            r[0] = (unsigned long)gate6(nr, (long)r[0], (long)r[1],
                                        (long)r[2], 0, 0, 0);
            return;
        }
        socklen_t cap = 0;
        if (zdsv_user_read(&cap, (const void *)(uintptr_t)r[2], sizeof(cap)) != 0) {
            r[0] = (unsigned long)-EFAULT;
            return;
        }
        struct sockaddr_un sbuf;
        memset(&sbuf, 0, sizeof(sbuf));
        // Always give the kernel a full sockaddr_un buffer; the guest's
        // smaller addrlen only truncates the final guest-path copy-back.
        socklen_t sl = (socklen_t)sizeof(sbuf);
        long rr = gate6(nr, (long)r[0], (long)(uintptr_t)&sbuf, (long)(uintptr_t)&sl,
                        0, 0, 0);
        if (rr == 0) {
            int ur = unix_copy_addr_to_guest((void *)(uintptr_t)r[1],
                                             (void *)(uintptr_t)r[2], cap,
                                             (const struct sockaddr *)&sbuf, sl);
            if (ur != 0) rr = ur;
        }
        r[0] = (unsigned long)rr;
        return;
    }

    if (nr == __NR_recvfrom) {
        if (!r[4] || !r[5]) {
            r[0] = (unsigned long)gate6(nr, (long)r[0], (long)r[1], (long)r[2],
                                        (long)r[3], (long)r[4], (long)r[5]);
            return;
        }
        socklen_t cap = 0;
        if (zdsv_user_read(&cap, (const void *)(uintptr_t)r[5], sizeof(cap)) != 0) {
            r[0] = (unsigned long)-EFAULT;
            return;
        }
        struct sockaddr_un sbuf;
        memset(&sbuf, 0, sizeof(sbuf));
        // Capture the complete stored host/guest address first; truncate it
        // to the caller's addrlen only after rewriting to the guest pathname.
        socklen_t sl = (socklen_t)sizeof(sbuf);
        long rr = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                        (long)(uintptr_t)&sbuf, (long)(uintptr_t)&sl);
        if (rr >= 0) {
            int ur = unix_copy_addr_to_guest((void *)(uintptr_t)r[4],
                                             (void *)(uintptr_t)r[5], cap,
                                             (const struct sockaddr *)&sbuf, sl);
            if (ur != 0) rr = ur;
        }
        r[0] = (unsigned long)rr;
        return;
    }

    if (nr == __NR_recvmsg) {
        if (!r[1]) {
            r[0] = (unsigned long)gate6(nr, (long)r[0], (long)r[1],
                                        (long)r[2], 0, 0, 0);
            return;
        }
        struct zd_msghdr mh;
        if (zdsv_user_read(&mh, (const void *)(uintptr_t)r[1], sizeof(mh)) != 0) {
            r[0] = (unsigned long)-EFAULT;
            return;
        }
        struct zd_msghdr lmh = mh;
        struct sockaddr_un sbuf;
        memset(&sbuf, 0, sizeof(sbuf));
        socklen_t cap = 0;
        int has_name = (mh.msg_name && mh.msg_namelen);
        if (has_name) {
            cap = mh.msg_namelen;
            lmh.msg_name = &sbuf;
            // Full kernel buffer so the stored path is never truncated before
            // it can be mapped back to the guest path.
            lmh.msg_namelen = (socklen_t)sizeof(sbuf);
        } else {
            lmh.msg_name = NULL;
            lmh.msg_namelen = 0;
        }
        long rr = gate6(nr, (long)r[0], (long)(uintptr_t)&lmh, (long)r[2],
                        0, 0, 0);
        if (rr >= 0) {
            unsigned char *gh = (unsigned char *)(uintptr_t)r[1];
            if (has_name) {
                int ur = unix_copy_addr_to_guest(
                    mh.msg_name,
                    gh + offsetof(struct zd_msghdr, msg_namelen), cap,
                    (const struct sockaddr *)&sbuf, lmh.msg_namelen);
                if (ur != 0) {
                    r[0] = (unsigned long)ur;
                    return;
                }
            } else {
                socklen_t nl = lmh.msg_namelen;
                if (zdsv_user_write(gh + offsetof(struct zd_msghdr, msg_namelen),
                                    &nl, sizeof(nl)) != 0) {
                    r[0] = (unsigned long)-EFAULT;
                    return;
                }
            }
            unsigned int fl = lmh.msg_flags;
            size_t cl = lmh.msg_controllen;
            if (zdsv_user_write(gh + offsetof(struct zd_msghdr, msg_flags),
                                &fl, sizeof(fl)) != 0 ||
                zdsv_user_write(gh + offsetof(struct zd_msghdr, msg_controllen),
                                &cl, sizeof(cl)) != 0) {
                r[0] = (unsigned long)-EFAULT;
                return;
            }
        }
        r[0] = (unsigned long)rr;
        return;
    }

    if (nr == __NR_recvmmsg) {
        unsigned int vlen = (unsigned int)r[2];
        struct zd_mmsghdr *arr = (struct zd_mmsghdr *)(uintptr_t)r[1];
        if (!arr) {
            r[0] = (unsigned long)-EFAULT;
            return;
        }
        if (vlen == 0) {
            r[0] = 0;
            return;
        }
        unsigned int n = vlen > 1024 ? 1024 : vlen;
        struct zd_mm_orig {
            void *name;
            socklen_t cap;
            unsigned int __pad;
        };
        size_t sz_mm = (size_t)n * sizeof(struct zd_mmsghdr);
        size_t sz_un = (size_t)n * sizeof(struct sockaddr_un);
        size_t sz_or = (size_t)n * sizeof(struct zd_mm_orig);
        size_t off_un = (sz_mm + 7) & ~(size_t)7;
        size_t off_or = (off_un + sz_un + 7) & ~(size_t)7;
        size_t total = off_or + sz_or;
        long mem = gate6(__NR_mmap, 0, (long)total, PROT_READ | PROT_WRITE,
                         MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (syscall_err(mem)) {
            r[0] = (unsigned long)(syscall_err(mem) ? (int)mem : -ENOMEM);
            return;
        }
        unsigned char *mb = (unsigned char *)(uintptr_t)mem;
        struct zd_mmsghdr *lm = (struct zd_mmsghdr *)mb;
        struct sockaddr_un *names = (struct sockaddr_un *)(mb + off_un);
        struct zd_mm_orig *orig = (struct zd_mm_orig *)(mb + off_or);
        memset(lm, 0, sz_mm);
        for (unsigned int i = 0; i < n; i++) {
            struct zd_mmsghdr gm;
            if (zdsv_user_read(&gm, &arr[i], sizeof(gm)) != 0) {
                gate6(__NR_munmap, (long)(uintptr_t)mb, (long)total, 0, 0, 0, 0);
                r[0] = (unsigned long)-EFAULT;
                return;
            }
            orig[i].name = NULL;
            orig[i].cap = 0;
            lm[i].msg = gm.msg;
            lm[i].msg_len = 0;
            if (gm.msg.msg_name && gm.msg.msg_namelen) {
                orig[i].name = gm.msg.msg_name;
                orig[i].cap = gm.msg.msg_namelen;
                lm[i].msg.msg_name = &names[i];
                lm[i].msg.msg_namelen = (socklen_t)sizeof(struct sockaddr_un);
                memset(&names[i], 0, sizeof(names[i]));
            } else {
                lm[i].msg.msg_name = NULL;
                lm[i].msg.msg_namelen = 0;
            }
        }
        long rr = gate6(__NR_recvmmsg, (long)r[0], (long)(uintptr_t)lm,
                        (long)n, (long)r[3], (long)r[4], 0);
        if (rr < 0) {
            gate6(__NR_munmap, (long)(uintptr_t)mb, (long)total, 0, 0, 0, 0);
            r[0] = (unsigned long)rr;
            return;
        }
        int done = 0;
        int werr = 0;
        for (int i = 0; i < (int)rr; i++) {
            unsigned char *gh = (unsigned char *)arr + (size_t)i * sizeof(struct zd_mmsghdr);
            if (orig[i].name && orig[i].cap) {
                int ur = unix_copy_addr_to_guest(
                    orig[i].name,
                    gh + offsetof(struct zd_mmsghdr, msg) +
                        offsetof(struct zd_msghdr, msg_namelen),
                    orig[i].cap,
                    (const struct sockaddr *)&names[i],
                    lm[i].msg.msg_namelen);
                if (ur != 0) { werr = ur; break; }
            } else {
                socklen_t nl = lm[i].msg.msg_namelen;
                if (zdsv_user_write(gh + offsetof(struct zd_mmsghdr, msg) +
                                        offsetof(struct zd_msghdr, msg_namelen),
                                    &nl, sizeof(nl)) != 0) {
                    werr = -EFAULT;
                    break;
                }
            }
            unsigned int fl = lm[i].msg.msg_flags;
            size_t cl = lm[i].msg.msg_controllen;
            unsigned int ml = lm[i].msg_len;
            if (zdsv_user_write(gh + offsetof(struct zd_mmsghdr, msg) +
                                    offsetof(struct zd_msghdr, msg_flags),
                                &fl, sizeof(fl)) != 0 ||
                zdsv_user_write(gh + offsetof(struct zd_mmsghdr, msg) +
                                    offsetof(struct zd_msghdr, msg_controllen),
                                &cl, sizeof(cl)) != 0 ||
                zdsv_user_write(gh + offsetof(struct zd_mmsghdr, msg_len),
                                &ml, sizeof(ml)) != 0) {
                werr = -EFAULT;
                break;
            }
            done++;
        }
        gate6(__NR_munmap, (long)(uintptr_t)mb, (long)total, 0, 0, 0, 0);
        if (werr != 0 && done == 0) r[0] = (unsigned long)werr;
        else r[0] = (unsigned long)done;
        return;
    }

    if (nr == __NR_accept || nr == __NR_accept4) {
        int has_addr = (r[1] && r[2]);
        socklen_t cap = 0;
        if (has_addr &&
            zdsv_user_read(&cap, (const void *)(uintptr_t)r[2], sizeof(cap)) != 0) {
            r[0] = (unsigned long)-EFAULT;
            return;
        }
        long flags = (nr == __NR_accept4) ? (long)r[3] : 0;
        struct sockaddr_un sbuf;
        memset(&sbuf, 0, sizeof(sbuf));
        socklen_t sl = has_addr ? (socklen_t)sizeof(sbuf) : 0;
        long rr;
        if (has_addr) {
            rr = gate6(__NR_accept4, (long)r[0], (long)(uintptr_t)&sbuf,
                       (long)(uintptr_t)&sl, flags, 0, 0);
        } else {
            rr = gate6(__NR_accept4, (long)r[0], (long)r[1], (long)r[2],
                       flags, 0, 0);
        }
        if (rr >= 0 && has_addr) {
            int ur = unix_copy_addr_to_guest((void *)(uintptr_t)r[1],
                                             (void *)(uintptr_t)r[2], cap,
                                             (const struct sockaddr *)&sbuf, sl);
            // accept already succeeded: if address write-back fails, keep the
            // accepted fd open instead of closing it and discarding the
            // established connection. The caller still receives the fd.
            (void)ur;
        }
        r[0] = (unsigned long)rr;
        return;
    }

    if (nr == __NR_statfs) {
        char pathbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(pathbuf, sizeof(pathbuf),
                                    (const void *)(uintptr_t)r[0]);
        ret = uerr ? uerr : -EFAULT;
        const char *path = pathbuf;
        if (uerr == 0 && path[0]) {
            ret = -ENOENT;
            for (int attempt = 0; attempt < 8; attempt++) {
                int dfd = -1, owned = 0, ro = 0;
                char name[256];
                int rr = resolve_at(AT_FDCWD, path, 1, &dfd, &owned, name,
                                    sizeof(name), &ro);
                if (rr != 0) { ret = rr; break; }
                int pfd = -1;
                int pin = open_pinned_final(dfd, name, &pfd);
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                if (pin == -EAGAIN) continue;
                if (pin != 0) { ret = pin; break; }
                char host[ZD_MAX_PATH];
                fd_proc_path(pfd, host, sizeof(host));
                ret = (int)gate6(__NR_statfs, (long)(uintptr_t)host,
                                  (long)r[1], 0, 0, 0, 0);
                gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
                break;
            }
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_inotify_add_watch) {
        char pathbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(pathbuf, sizeof(pathbuf),
                                    (const void *)(uintptr_t)r[1]);
        ret = uerr ? uerr : -EFAULT;
        const char *path = pathbuf;
        if (uerr == 0 && path[0]) {
            int follow = ((r[2] & IN_DONT_FOLLOW) == 0);
            ret = -ENOENT;
            int attempts = follow ? 8 : 1;
            for (int attempt = 0; attempt < attempts; attempt++) {
                int dfd = -1, owned = 0, ro = 0;
                char name[256];
                int rr = resolve_at(AT_FDCWD, path, follow, &dfd, &owned,
                                    name, sizeof(name), &ro);
                if (rr != 0) { ret = rr; break; }
                if (!follow) {
                    char host[ZD_MAX_PATH];
                    int pr = resolution_proc_path(dfd, name, 1, host,
                                                  sizeof(host));
                    if (pr != 0) ret = pr;
                    else ret = (int)gate6(__NR_inotify_add_watch, (long)r[0],
                                           (long)(uintptr_t)host, (long)r[2],
                                           0, 0, 0);
                    if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                    break;
                }
                int pfd = -1;
                int pin = open_pinned_final(dfd, name, &pfd);
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                if (pin == -EAGAIN) continue;
                if (pin != 0) { ret = pin; break; }
                char host[ZD_MAX_PATH];
                fd_proc_path(pfd, host, sizeof(host));
                ret = (int)gate6(__NR_inotify_add_watch, (long)r[0],
                                  (long)(uintptr_t)host,
                                  (long)(r[2] & ~IN_DONT_FOLLOW), 0, 0, 0);
                gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
                break;
            }
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_openat2) {
        char pathbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(pathbuf, sizeof(pathbuf),
                                    (const void *)(uintptr_t)r[1]);
        const char *path = pathbuf;
        struct zd_open_how how;
        const uint64_t known_resolve =
            RESOLVE_NO_XDEV | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS |
            RESOLVE_BENEATH | RESOLVE_IN_ROOT | RESOLVE_CACHED;
        if (r[3] < sizeof(how)) {
            ret = -EINVAL;
        } else if (r[3] > sizeof(how)) {
            ret = -E2BIG;
        } else if (!r[2]) {
            ret = -EFAULT;
        } else if (zdsv_user_read(&how, (const void *)(uintptr_t)r[2],
                                  sizeof(how)) != 0) {
            ret = -EFAULT;
        } else if (uerr != 0) {
            ret = uerr;
        } else {
            int in_root = ((how.resolve & RESOLVE_IN_ROOT) != 0);
            int beneath = ((how.resolve & RESOLVE_BENEATH) != 0);
            if (path[0] == 0) {
                ret = -ENOENT;
            } else if ((how.resolve & ~known_resolve) != 0 ||
                       (in_root && beneath)) {
                ret = -EINVAL;
            } else if ((how.resolve & RESOLVE_CACHED) != 0) {
                // No kernel dcache visibility in the in-process resolver;
                // claiming a cache-only lookup is unsafe, so tell callers to
                // retry without RESOLVE_CACHED.
                ret = -EAGAIN;
            } else {
                int excl = ((how.flags & (O_CREAT | O_EXCL)) == (O_CREAT | O_EXCL));
                int follow = ((how.flags & O_NOFOLLOW) == 0) && !excl &&
                             ((how.resolve & RESOLVE_NO_SYMLINKS) == 0);
                int reject = ((how.resolve & RESOLVE_NO_SYMLINKS) != 0);
                int check_xdev = ((how.resolve & RESOLVE_NO_XDEV) != 0);
                int no_magic = ((how.resolve & RESOLVE_NO_MAGICLINKS) != 0);
                char base_guest[ZD_MAX_PATH];
                int rr = 0;
                if (check_xdev) {
                    if (path[0] == '/' && !in_root) {
                        rr = zscpy(base_guest, sizeof(base_guest), "/");
                    } else {
                        rr = guest_base_for_dirfd((int)r[0], base_guest,
                                                  sizeof(base_guest));
                    }
                }
                if (rr != 0) {
                    ret = rr;
                } else {
                    int done = 0;
                    int attempts = follow ? 8 : 1;
                    for (int attempt = 0; attempt < attempts && !done; attempt++) {
                        int dfd = -1, owned = 0, ro = 0;
                        char name[256];
                        rr = (in_root || beneath)
                                 ? resolve_rooted_ex((int)r[0], in_root, path,
                                                     follow, reject, no_magic,
                                                     &dfd, &owned, name,
                                                     sizeof(name), &ro)
                                 : resolve_at_ex_flags_xdev(
                                       (int)r[0], path, follow, reject,
                                       no_magic, check_xdev, &dfd, &owned,
                                       name, sizeof(name), &ro);
                        if (rr != 0) {
                            ret = rr;
                            done = 1;
                            break;
                        }
                        int xdev_fail = 0;
                        if (check_xdev) {
                            char final_guest[ZD_MAX_PATH];
                            int fr = guest_path_from_resolution(dfd, name,
                                                                final_guest,
                                                                sizeof(final_guest));
                            if (fr != 0 ||
                                guest_mount_index(base_guest) !=
                                    guest_mount_index(final_guest)) {
                                xdev_fail = 1;
                            }
                        }
                        if (xdev_fail) {
                            ret = -EXDEV;
                            done = 1;
                        } else if (ro && open_flags_need_write((int)how.flags)) {
                            ret = -EACCES;
                            done = 1;
                        } else if (excl && final_is_symlink_at(dfd, name)) {
                            // O_CREAT|O_EXCL must never follow a final
                            // symlink: both dangling and existing targets
                            // yield EEXIST, matching kernel lookup.
                            ret = -EEXIST;
                            done = 1;
                        } else {
                            struct zd_open_how how2 = how;
                            if (follow) how2.resolve |= RESOLVE_NO_SYMLINKS;
                            long oret = gate6(nr, dfd, (long)(uintptr_t)name,
                                              (long)(uintptr_t)&how2,
                                              (long)sizeof(how2), 0, 0);
                            if (follow && oret == -ELOOP) {
                                // final component raced into a symlink; retry
                                // from the guest path instead of following it.
                                ret = -ELOOP;
                            } else {
                                ret = oret;
                                done = 1;
                            }
                        }
                        if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                    }
                }
            }
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_truncate || nr == __NR_setxattr || nr == __NR_lsetxattr ||
        nr == __NR_getxattr || nr == __NR_lgetxattr || nr == __NR_listxattr ||
        nr == __NR_llistxattr || nr == __NR_removexattr || nr == __NR_lremovexattr) {
        char pathbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(pathbuf, sizeof(pathbuf),
                                    (const void *)(uintptr_t)r[0]);
        if (uerr != 0) {
            r[0] = (unsigned long)uerr;
            return;
        }
        const char *path = pathbuf;
        if (path[0] == 0) {
            r[0] = (unsigned long)-ENOENT;
            return;
        }
        int follow = 1;
        if (nr == __NR_lsetxattr || nr == __NR_lgetxattr ||
            nr == __NR_llistxattr || nr == __NR_lremovexattr) {
            follow = 0;
        }
        int is_write = (nr == __NR_truncate || nr == __NR_setxattr ||
                        nr == __NR_lsetxattr || nr == __NR_removexattr ||
                        nr == __NR_lremovexattr);
        int attempts = follow ? 8 : 1;
        ret = -ENOENT;
        for (int attempt = 0; attempt < attempts; attempt++) {
            int dfd = -1, owned = 0, ro = 0;
            char name[256];
            int rr = resolve_at(AT_FDCWD, path, follow, &dfd, &owned, name,
                                sizeof(name), &ro);
            if (rr != 0) { ret = rr; break; }
            if (ro && is_write) {
                ret = -EACCES;
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                break;
            }
            char host[ZD_MAX_PATH];
            int pfd = -1;
            int pr = 0;
            if (follow) {
                int pin = open_pinned_final(dfd, name, &pfd);
                if (pin == -EAGAIN) {
                    if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                    continue;
                }
                if (pin != 0) {
                    ret = pin;
                    if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                    break;
                }
                pr = fd_proc_path(pfd, host, sizeof(host));
            } else {
                pr = resolution_proc_path(dfd, name, 1, host, sizeof(host));
            }
            if (pr != 0) {
                ret = pr;
            } else if (nr == __NR_truncate) {
                ret = gate6(nr, (long)(uintptr_t)host, (long)r[1], 0, 0, 0, 0);
            } else if (nr == __NR_setxattr || nr == __NR_lsetxattr) {
                ret = gate6(nr, (long)(uintptr_t)host, (long)r[1], (long)r[2],
                            (long)r[3], (long)r[4], 0);
            } else if (nr == __NR_getxattr || nr == __NR_lgetxattr) {
                ret = gate6(nr, (long)(uintptr_t)host, (long)r[1], (long)r[2],
                            (long)r[3], 0, 0);
            } else if (nr == __NR_listxattr || nr == __NR_llistxattr) {
                ret = gate6(nr, (long)(uintptr_t)host, (long)r[1], (long)r[2],
                            0, 0, 0);
            } else {
                ret = gate6(nr, (long)(uintptr_t)host, (long)r[1], 0, 0, 0, 0);
            }
            if (pfd >= 0) gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
            if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            break;
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_fstatfs || nr == __NR_fchmod || nr == __NR_fchown ||
        nr == __NR_ftruncate || nr == __NR_fsetxattr ||
        nr == __NR_fremovexattr) {
        // fd 型元数据 syscall：先拒绝非法/内部 fd，再对变更类入口校验 guest
        // 路径是否命中受保护 /proc、/sys；fstatfs 为只读查询，与路径 statfs
        // 一致允许透传只读结果。其余合法 fd（rootfs/bind、memfd、pipe、
        // socket 等）原样交给内核，保留其正常语义与错误码。
        int meta_fd = (int)r[0];
        if (meta_fd < 0 || is_internal_fd(meta_fd) || !zfd_alive(meta_fd)) {
            r[0] = (unsigned long)-EBADF;
            return;
        }
        if (nr != __NR_fstatfs) {
            char meta_guest[ZD_MAX_PATH];
            if (fd_to_guest_path(meta_fd, meta_guest, sizeof(meta_guest)) == 0 &&
                policy_guest_path_protected(meta_guest)) {
                r[0] = (unsigned long)-EACCES;
                return;
            }
        }
        r[0] = (unsigned long)gate6(nr, (long)r[0], (long)r[1], (long)r[2],
                                    (long)r[3], (long)r[4], (long)r[5]);
        return;
    }

    if (nr == __NR_open_tree || nr == __NR_io_uring_setup ||
        nr == __NR_io_uring_enter || nr == __NR_pidfd_getfd) {
        // These syscalls can bypass seccomp path translation or duplicate an
        // internal fd into a low-numbered guest fd: open_tree() returns an
        // O_PATH fd to an arbitrary host path resolved by the kernel,
        // io_uring submits path operations after seccomp (and io_uring_enter
        // can carry a temporary sigset), and pidfd_getfd() can copy an internal
        // rootfd/bindfd. Fail closed with ENOSYS so callers use checked paths.
        r[0] = (unsigned long)-ENOSYS;
        return;
    }

    // T35 A parity P0: seat-aware poll/epoll. For fd arrays / epoll sets that
    // contain the seat socket, synthesize POLLIN/EPOLLIN from shared-page
    // canonical pending bytes and empty-buffer VEOF (seq != ack) instead of
    // relying only on the socket's own readiness; arrays without a seat fd
    // fall through to the original path below unchanged.
    if (g_vseat.configured && nr == __NR_ppoll) {
        int vh = 0;
        long vr = vseat_handle_ppoll_syscall((long)r[0], (long)r[1],
                                             (long)r[2], (long)r[3],
                                             (long)r[4], &vh);
        if (vh) {
            r[0] = (unsigned long)vr;
            return;
        }
    }
    if (g_vseat.configured &&
        (nr == __NR_epoll_pwait || nr == __NR_epoll_pwait2)) {
        int vh = 0;
        long vr = vseat_handle_epoll_syscall(
            (long)r[0], (long)r[1], (long)r[2], (long)r[3], (long)r[4],
            (long)r[5], nr == __NR_epoll_pwait2, &vh);
        if (vh) {
            r[0] = (unsigned long)vr;
            return;
        }
    }

    // Temporary signal masks supplied to these syscalls are copied and have
    // SIGSYS stripped before forwarding, otherwise a handler blocking all
    // signals could mask the internal trap and disable translation.
    if (nr == __NR_rt_sigsuspend || nr == __NR_rt_sigtimedwait ||
        nr == __NR_ppoll || nr == __NR_pselect6 ||
        nr == __NR_epoll_pwait || nr == __NR_epoll_pwait2
#ifdef __NR_io_pgetevents
        || nr == __NR_io_pgetevents
#endif
        ) {
        const unsigned long sigsys_bit = 1UL << (SIGSYS - 1);
        unsigned long setv = 0;
        size_t ssz = (size_t)sizeof(setv);
        struct zd_pselect6_sigsetp {
            void *ss;
            size_t ss_len;
        };
        struct zd_pselect6_sigsetp pss;
        struct zd_aio_sigset_arg {
            void *sigmask;
            size_t sigsetsize;
        };
        struct zd_aio_sigset_arg ausig;
        memset(&ausig, 0, sizeof(ausig));
        int use_copy = 0;
        if (nr == __NR_rt_sigsuspend) {
            if (!r[0]) { r[0] = (unsigned long)-EFAULT; return; }
            if (r[1] != ssz) { r[0] = (unsigned long)-EINVAL; return; }
            if (zdsv_user_read(&setv, (const void *)(uintptr_t)r[0], ssz) != 0) {
                r[0] = (unsigned long)-EFAULT; return;
            }
            use_copy = 1;
        } else if (nr == __NR_rt_sigtimedwait) {
            if (!r[0]) { r[0] = (unsigned long)-EFAULT; return; }
            if (r[3] != ssz) { r[0] = (unsigned long)-EINVAL; return; }
            if (zdsv_user_read(&setv, (const void *)(uintptr_t)r[0], ssz) != 0) {
                r[0] = (unsigned long)-EFAULT; return;
            }
            use_copy = 1;
        } else if (nr == __NR_ppoll) {
            if (r[3]) {
                if (r[4] != ssz) { r[0] = (unsigned long)-EINVAL; return; }
                if (zdsv_user_read(&setv, (const void *)(uintptr_t)r[3], ssz) != 0) {
                    r[0] = (unsigned long)-EFAULT; return;
                }
                use_copy = 1;
            }
        } else if (nr == __NR_pselect6) {
            if (r[5]) {
                if (zdsv_user_read(&pss, (const void *)(uintptr_t)r[5],
                                   sizeof(pss)) != 0) {
                    r[0] = (unsigned long)-EFAULT; return;
                }
                if (pss.ss) {
                    if (pss.ss_len != ssz) { r[0] = (unsigned long)-EINVAL; return; }
                    if (zdsv_user_read(&setv, pss.ss, ssz) != 0) {
                        r[0] = (unsigned long)-EFAULT; return;
                    }
                    use_copy = 2;
                }
            }
        }
#ifdef __NR_io_pgetevents
        else if (nr == __NR_io_pgetevents) {
            // Linux copies/validates the timeout before reading the 6th
            // __aio_sigset argument. Match that priority in the trap: a bad
            // timeout pointer must win with EFAULT over bad sigsetsize EINVAL.
            if (r[4]) {
                unsigned char tbuf[16];
                if (zdsv_user_read(tbuf, (const void *)(uintptr_t)r[4],
                                   sizeof(tbuf)) != 0) {
                    r[0] = (unsigned long)-EFAULT;
                    return;
                }
            }
            // 6th arg is a struct __aio_sigset __user * (nested sigset
            // pointer + sigsetsize), not a bare sigset: copy the wrapper and
            // the pointed-to 8-byte kernel sigset, validate the size, clear
            // SIGSYS, then forward a sanitized local pair.
            if (r[5]) {
                if (zdsv_user_read(&ausig, (const void *)(uintptr_t)r[5],
                                   sizeof(ausig)) != 0) {
                    r[0] = (unsigned long)-EFAULT; return;
                }
                if (ausig.sigmask) {
                    if (ausig.sigsetsize != ssz) {
                        r[0] = (unsigned long)-EINVAL; return;
                    }
                    if (zdsv_user_read(&setv, ausig.sigmask, ssz) != 0) {
                        r[0] = (unsigned long)-EFAULT; return;
                    }
                    use_copy = 3;
                } else {
                    use_copy = 3; // preserve a NULL sigmask explicitly
                }
            }
        }
#endif
        else { // epoll_pwait / epoll_pwait2
            if (r[4]) {
                if (r[5] != ssz) { r[0] = (unsigned long)-EINVAL; return; }
                if (zdsv_user_read(&setv, (const void *)(uintptr_t)r[4], ssz) != 0) {
                    r[0] = (unsigned long)-EFAULT; return;
                }
                use_copy = 1;
            }
        }
        if (use_copy == 0) {
            r[0] = (unsigned long)gate6(nr, (long)r[0], (long)r[1], (long)r[2],
                                        (long)r[3], (long)r[4], (long)r[5]);
            return;
        }
        setv &= ~sigsys_bit;
        long rr;
        if (nr == __NR_rt_sigsuspend || nr == __NR_rt_sigtimedwait) {
            rr = gate6(nr, (long)(uintptr_t)&setv, (long)r[1], (long)r[2],
                       (long)r[3], (long)r[4], (long)r[5]);
        } else if (nr == __NR_ppoll) {
            rr = gate6(nr, (long)r[0], (long)r[1], (long)r[2],
                       (long)(uintptr_t)&setv, (long)r[4], 0);
        } else if (nr == __NR_pselect6) {
            pss.ss = &setv;
            pss.ss_len = ssz;
            rr = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                       (long)r[4], (long)(uintptr_t)&pss);
        }
#ifdef __NR_io_pgetevents
        else if (nr == __NR_io_pgetevents) {
            if (ausig.sigmask) ausig.sigmask = &setv;
            rr = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                       (long)r[4], (long)(uintptr_t)&ausig);
        }
#endif
        else {
            rr = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                       (long)(uintptr_t)&setv, (long)r[5]);
        }
        r[0] = (unsigned long)rr;
        return;
    }

    if (nr == __NR_rt_sigprocmask) {
        // Validate size/how/set and read the new set before writing oldset, so
        // EINVAL/EFAULT cannot partially overwrite the caller's old mask.
        if (r[3] != (unsigned long)sizeof(unsigned long)) {
            r[0] = (unsigned long)-EINVAL;
            return;
        }
        const unsigned long sigsys_bit = 1UL << (SIGSYS - 1);
        int how = (int)r[0];
        unsigned long setv = 0;
        int has_set = (r[1] != 0);
        if (has_set) {
            if (how != SIG_BLOCK && how != SIG_UNBLOCK && how != SIG_SETMASK) {
                r[0] = (unsigned long)-EINVAL;
                return;
            }
            if (zdsv_user_read(&setv, (const void *)(uintptr_t)r[1],
                               sizeof(setv)) != 0) {
                r[0] = (unsigned long)-EFAULT;
                return;
            }
            setv &= ~sigsys_bit;
        }
        unsigned long kcur = 0;
        long qr = gate6(__NR_rt_sigprocmask, 0, 0,
                        (long)(uintptr_t)&kcur, (long)sizeof(kcur), 0, 0);
        if (qr < 0) {
            r[0] = (unsigned long)qr;
            return;
        }
        unsigned long cur = kcur & ~sigsys_bit;
        if (r[2] &&
            zdsv_user_write((void *)(uintptr_t)r[2], &cur, sizeof(cur)) != 0) {
            r[0] = (unsigned long)-EFAULT;
            return;
        }
        if (!has_set) {
            r[0] = 0;
            return;
        }
        unsigned long nm = cur;
        if (how == SIG_BLOCK) nm = cur | setv;
        else if (how == SIG_UNBLOCK) nm = cur & ~setv;
        else nm = setv;
        unsigned long actual = nm & ~sigsys_bit;
        long rr = gate6(__NR_rt_sigprocmask, SIG_SETMASK,
                        (long)(uintptr_t)&actual, 0,
                        (long)sizeof(actual), 0, 0);
        if (rr == 0) {
            zmemcpy((void *)&uc->uc_sigmask, &actual, sizeof(actual));
            r[0] = 0;
        } else {
            r[0] = (unsigned long)rr;
        }
        return;
    }

    if (nr == __NR_execve || nr == __NR_execveat) {
        if (g_stats_enabled) g_stats.exec_calls++;
        const char *rawpath = NULL;
        char *const *eargv = NULL;
        char *const *eenvp = NULL;
        char gpath[ZD_MAX_PATH];
        char upath[ZD_MAX_PATH];
        gpath[0] = 0;
        int follow = 1, open_fd = -1, direct_fd = -1, have_gp = 0;
        long er = -EINVAL;
        uint64_t entry = 0, newsp = 0;
        size_t eused = 0;
        int ev = 0;
        int held_exec_lock = 0;
        er = exec_lock_acquire();
        if (er != 0) {
            // Fail closed before touching g_spawn_child / vfork notify state
            // or the shared exec argument buffers. For same-thread reentry via
            // a signal handler this is -EAGAIN and leaves the outer exec
            // (including its lock) intact.
            r[0] = (unsigned long)er;
            return;
        }
        held_exec_lock = 1;
        er = -EINVAL;
        if (nr == __NR_execve) {
            rawpath = (const char *)(uintptr_t)r[0];
            eargv = (char *const *)(uintptr_t)r[1];
            eenvp = (char *const *)(uintptr_t)r[2];
            if (!rawpath) {
                er = -EFAULT;
                goto exec_finish;
            }
            ev = zdsv_user_strcpy(upath, sizeof(upath), rawpath);
            if (ev != 0) {
                er = ev;
                goto exec_finish;
            }
            rawpath = upath;
            if (eargv) {
                ev = zdsv_copy_user_vec(eargv, g_exec_user_argv, ZD_MAX_EXEC_ITEMS + 1,
                                        g_exec_user_buf, sizeof(g_exec_user_buf),
                                        &eused);
                if (ev != 0) { er = ev; goto exec_finish; }
                eargv = g_exec_user_argv;
            }
            if (eenvp) {
                ev = zdsv_copy_user_vec(eenvp, g_exec_user_envp, ZD_MAX_EXEC_ITEMS + 1,
                                        g_exec_user_buf, sizeof(g_exec_user_buf),
                                        &eused);
                if (ev != 0) { er = ev; goto exec_finish; }
                eenvp = g_exec_user_envp;
            }
            int rr;
            if (rawpath[0] == '/') rr = zscpy(gpath, sizeof(gpath), rawpath);
            else rr = make_guest_abs(g_guest_cwd, rawpath, gpath, sizeof(gpath));
            if (rr != 0) {
                er = rr;
                goto exec_finish;
            }
            open_fd = open_guest_file_follow(gpath, 1);
            if (open_fd < 0) {
                er = open_fd;
                goto exec_finish;
            }
        } else {
            int dirfd = (int)r[0];
            rawpath = (const char *)(uintptr_t)r[1];
            eargv = (char *const *)(uintptr_t)r[2];
            eenvp = (char *const *)(uintptr_t)r[3];
            int flags = (int)r[4];
            if (!rawpath) {
                er = -EFAULT;
                goto exec_finish;
            }
            ev = zdsv_user_strcpy(upath, sizeof(upath), rawpath);
            if (ev != 0) {
                er = ev;
                goto exec_finish;
            }
            rawpath = upath;
            if (eargv) {
                ev = zdsv_copy_user_vec(eargv, g_exec_user_argv, ZD_MAX_EXEC_ITEMS + 1,
                                        g_exec_user_buf, sizeof(g_exec_user_buf),
                                        &eused);
                if (ev != 0) { er = ev; goto exec_finish; }
                eargv = g_exec_user_argv;
            }
            if (eenvp) {
                ev = zdsv_copy_user_vec(eenvp, g_exec_user_envp, ZD_MAX_EXEC_ITEMS + 1,
                                        g_exec_user_buf, sizeof(g_exec_user_buf),
                                        &eused);
                if (ev != 0) { er = ev; goto exec_finish; }
                eenvp = g_exec_user_envp;
            }
            if (rawpath[0] == 0) {
                if (!(flags & AT_EMPTY_PATH)) {
                    er = -ENOENT;
                    goto exec_finish;
                }
                if (dirfd < 0) {
                    er = -EBADF;
                    goto exec_finish;
                }
                if (!zfd_alive(dirfd)) {
                    er = -EBADF;
                    goto exec_finish;
                }
                direct_fd = dirfd;
                have_gp = (fd_to_guest_path(dirfd, gpath, sizeof(gpath)) == 0);
                if (!have_gp) {
                    if (is_internal_fd(dirfd) || !fd_is_memfd(dirfd)) {
                        er = -EACCES;
                        goto exec_finish;
                    }
                    zscpy(gpath, sizeof(gpath), "/memfd");
                }
            } else {
                follow = ((flags & AT_SYMLINK_NOFOLLOW) == 0);
                int rr;
                if (rawpath[0] == '/') {
                    rr = zscpy(gpath, sizeof(gpath), rawpath);
                } else if (dirfd == AT_FDCWD) {
                    rr = make_guest_abs(g_guest_cwd, rawpath, gpath, sizeof(gpath));
                } else {
                    char base[ZD_MAX_PATH];
                    int rr2 = fd_to_guest_path(dirfd, base, sizeof(base));
                    rr = rr2 ? rr2 : make_guest_abs(base, rawpath, gpath, sizeof(gpath));
                }
                if (rr != 0) {
                    er = rr;
                    goto exec_finish;
                }
                open_fd = open_guest_file_follow(gpath, follow);
                if (open_fd < 0) {
                    er = open_fd;
                    goto exec_finish;
                }
            }
        }
        if (g_spawn_child) {
            ensure_rootfd();
            for (int bi = 0; bi < g_nbinds; bi++) ensure_bindfd(&g_binds[bi]);
        }
        if (direct_fd >= 0) {
            er = do_execve_fd(direct_fd, 0, gpath, eargv, eenvp, &entry, &newsp, 0);
            if (er == -EBADF && have_gp) {
                int f2 = open_guest_file_follow(gpath, 1);
                if (f2 >= 0) {
                    er = do_execve_fd(f2, 1, gpath, eargv, eenvp, &entry, &newsp, 0);
                }
            }
        } else {
            er = do_execve_fd(open_fd, 1, gpath, eargv, eenvp, &entry, &newsp, 0);
        }
    exec_finish:
        g_spawn_child = 0;
        zd_notify_exec_parent(er);
        if (er == 0) {
            const unsigned long sigsys_bit = 1UL << (SIGSYS - 1);
            unsigned long sm = 0;
            zmemcpy(&sm, (const void *)&uc->uc_sigmask, sizeof(sm));
            sm &= ~sigsys_bit;
            zmemcpy((void *)&uc->uc_sigmask, &sm, sizeof(sm));
            uint64_t ua = g_pending_stack_addr, ul = g_pending_stack_len;
            g_pending_stack_addr = 0;
            g_pending_stack_len = 0;
            if (ua && ul) zd_exec_success_trampoline(uc, r, entry, newsp, ua, ul);
            else zd_exec_success(uc, r, entry, newsp);
            exec_lock_reset_after_exec();
            held_exec_lock = 0;
            *jumped = 1;
            return;
        }
        if (held_exec_lock) exec_lock_release();
        r[0] = (unsigned long)er;
        return;
    }

    if (nr == __NR_rt_sigaction) {
        // The kernel SIGSYS action is permanently our internal trap handler.
        // SIGSYS uses a virtual guest disposition here so neither setting nor
        // querying ever replaces or leaks the internal handler address. Other
        // signals pass through; remember dispositions so exec can reset them.
        int sig = (int)r[0];
        if (r[3] != (unsigned long)sizeof(unsigned long)) {
            r[0] = (unsigned long)-EINVAL;
            return;
        }
        if (sig < 1 || sig > 64) {
            r[0] = (unsigned long)gate6(__NR_rt_sigaction, (long)r[0],
                                        (long)r[1], (long)r[2], (long)r[3],
                                        0, 0);
            return;
        }
        struct zd_ksigaction newact;
        int has_new = (r[1] != 0);
        if (has_new) {
            if (zdsv_user_read(&newact, (const void *)(uintptr_t)r[1],
                               sizeof(newact)) != 0) {
                r[0] = (unsigned long)-EFAULT;
                return;
            }
            newact.mask &= ~(1UL << (SIGSYS - 1));
        }
        if (sig == SIGSYS) {
            if (r[2] != 0) {
                struct zd_ksigaction olda;
                memset(&olda, 0, sizeof(olda));
                struct zd_guest_sigaction *ga = &g_guest_sigacts[SIGSYS];
                uintptr_t h = ga->handler, rr = ga->restorer;
                zmemcpy(&olda.handler, &h, sizeof(olda.handler));
                olda.flags = ga->flags;
                zmemcpy(&olda.restorer, &rr, sizeof(olda.restorer));
                olda.mask = ga->mask;
                if (zdsv_user_write((void *)(uintptr_t)r[2], &olda,
                                    sizeof(olda)) != 0) {
                    r[0] = (unsigned long)-EFAULT;
                    return;
                }
            }
            if (has_new) {
                struct zd_guest_sigaction *ga = &g_guest_sigacts[SIGSYS];
                uintptr_t h = 0, rs = 0;
                zmemcpy(&h, &newact.handler, sizeof(h));
                zmemcpy(&rs, &newact.restorer, sizeof(rs));
                ga->handler = h;
                ga->flags = newact.flags;
                ga->restorer = rs;
                ga->mask = newact.mask & ~(1UL << (SIGSYS - 1));
            }
            r[0] = 0;
            return;
        }
        const void *actp = has_new ? (const void *)&newact
                                   : (const void *)(uintptr_t)r[1];
        long rr = gate6(__NR_rt_sigaction, (long)r[0],
                        (long)(uintptr_t)actp, (long)r[2],
                        (long)r[3], 0, 0);
        if (rr == 0 && has_new) {
            uintptr_t h = 0, rs = 0;
            zmemcpy(&h, &newact.handler, sizeof(h));
            zmemcpy(&rs, &newact.restorer, sizeof(rs));
            g_guest_sigacts[sig].handler = h;
            g_guest_sigacts[sig].flags = newact.flags;
            g_guest_sigacts[sig].restorer = rs;
            g_guest_sigacts[sig].mask = newact.mask;
        }
        r[0] = (unsigned long)rr;
        return;
    }

    if (nr == __NR_unlinkat || nr == __NR_mkdirat || nr == __NR_mknodat ||
        nr == __NR_fchmodat || nr == __NR_fchmodat2 || nr == __NR_fchownat ||
        nr == __NR_utimensat) {
        char pathbuf[ZD_MAX_PATH];
        const char *path = NULL;
        if (r[1] != 0) {
            int uerr = zdsv_user_strcpy(pathbuf, sizeof(pathbuf),
                                        (const void *)(uintptr_t)r[1]);
            if (uerr != 0) {
                r[0] = (unsigned long)uerr;
                return;
            }
            path = pathbuf;
        }
        if (path == NULL) {
            if (nr == __NR_utimensat) {
                int dfd = (int)r[0];
                int fdok = 0;
                char gp[ZD_MAX_PATH];
                if (dfd == AT_FDCWD) {
                    fdok = 1;
                } else if (!is_internal_fd(dfd)) {
                    int gr = fd_to_guest_path(dfd, gp, sizeof(gp));
                    if (gr == 0) {
                        if (policy_guest_path_protected(gp)) {
                            ret = -EACCES;
                            fdok = -1;
                        } else {
                            fdok = 1;
                        }
                    } else if (fd_is_memfd(dfd)) {
                        fdok = 1;
                    }
                }
                if (fdok < 0) {
                    ret = -EACCES;
                } else if (!fdok) {
                    ret = -EBADF;
                } else {
                    ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2],
                                (long)r[3], 0, 0);
                }
                r[0] = (unsigned long)ret;
                return;
            }
            r[0] = (unsigned long)-EFAULT;
            return;
        }
        if (path[0] == 0) {
            int empty_fd = 0;
            if (nr == __NR_fchmodat2) empty_fd = ((r[3] & AT_EMPTY_PATH) != 0);
            else if (nr == __NR_fchownat) empty_fd = ((r[4] & AT_EMPTY_PATH) != 0);
            else if (nr == __NR_utimensat) empty_fd = ((r[3] & AT_EMPTY_PATH) != 0);
            if (empty_fd) {
                int dfd = (int)r[0];
                int fdok = 0;
                char gp[ZD_MAX_PATH];
                if (!is_internal_fd(dfd)) {
                    int gr = fd_to_guest_path(dfd, gp, sizeof(gp));
                    if (gr == 0) {
                        if (policy_guest_path_protected(gp)) {
                            fdok = -1;
                        } else {
                            fdok = 1;
                        }
                    } else if (fd_is_memfd(dfd)) {
                        fdok = 1;
                    }
                }
                if (fdok < 0) ret = -EACCES;
                else if (!fdok) ret = -EBADF;
                else ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2],
                                 (long)r[3], (long)r[4], 0);
                r[0] = (unsigned long)ret;
                return;
            }
        }
        int follow = 1;
        if (nr == __NR_fchmodat2) {
            follow = ((r[3] & AT_SYMLINK_NOFOLLOW) == 0);
        } else if (nr == __NR_fchownat) {
            follow = ((r[4] & AT_SYMLINK_NOFOLLOW) == 0);
        } else if (nr == __NR_utimensat) {
            follow = ((r[3] & AT_SYMLINK_NOFOLLOW) == 0);
        } else if (nr == __NR_unlinkat || nr == __NR_mkdirat || nr == __NR_mknodat) {
            follow = 0;
        }
        int attempts = follow ? 8 : 1;
        ret = -ENOENT;
        for (int attempt = 0; attempt < attempts; attempt++) {
            int dfd = -1, owned = 0, ro = 0;
            char name[256];
            int rr = resolve_at((int)r[0], path, follow, &dfd, &owned, name,
                                sizeof(name), &ro);
            if (rr != 0) { ret = rr; break; }
            if (ro) {
                ret = -EACCES;
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                break;
            }
            int pfd = -1;
            char host[ZD_MAX_PATH];
            if (follow) {
                int pin = open_pinned_final(dfd, name, &pfd);
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                if (pin == -EAGAIN) continue;
                if (pin != 0) { ret = pin; break; }
                if (fd_proc_path(pfd, host, sizeof(host)) != 0) {
                    ret = -ENAMETOOLONG;
                } else if (nr == __NR_fchmodat) {
                    ret = gate6(__NR_fchmodat, AT_FDCWD,
                                (long)(uintptr_t)host, (long)r[2], 0, 0, 0);
                } else if (nr == __NR_fchmodat2) {
                    ret = gate6(__NR_fchmodat2, AT_FDCWD,
                                (long)(uintptr_t)host, (long)r[2],
                                (long)(r[3] & ~(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH)),
                                0, 0);
                } else if (nr == __NR_fchownat) {
                    ret = gate6(__NR_fchownat, AT_FDCWD,
                                (long)(uintptr_t)host, (long)r[2],
                                (long)r[3],
                                (long)(r[4] & ~(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH)),
                                0);
                } else {
                    ret = gate6(__NR_utimensat, AT_FDCWD,
                                (long)(uintptr_t)host, (long)r[2],
                                (long)(r[3] & ~(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH)),
                                0, 0);
                }
                gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
            } else {
                if (nr == __NR_unlinkat) {
                    ret = gate6(__NR_unlinkat, dfd, (long)(uintptr_t)name, (long)r[2], 0, 0, 0);
                } else if (nr == __NR_mkdirat) {
                    ret = gate6(__NR_mkdirat, dfd, (long)(uintptr_t)name, (long)r[2], 0, 0, 0);
                } else if (nr == __NR_mknodat) {
                    ret = gate6(__NR_mknodat, dfd, (long)(uintptr_t)name, (long)r[2], (long)r[3], 0, 0);
                } else if (nr == __NR_fchmodat) {
                    ret = gate6(__NR_fchmodat, dfd, (long)(uintptr_t)name, (long)r[2], 0, 0, 0);
                } else if (nr == __NR_fchmodat2) {
                    ret = gate6(__NR_fchmodat2, dfd, (long)(uintptr_t)name, (long)r[2], (long)r[3], 0, 0);
                } else if (nr == __NR_fchownat) {
                    ret = gate6(__NR_fchownat, dfd, (long)(uintptr_t)name, (long)r[2], (long)r[3], (long)r[4], 0);
                } else {
                    ret = gate6(__NR_utimensat, dfd, (long)(uintptr_t)name, (long)r[2], (long)r[3], 0, 0);
                }
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            }
            break;
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_symlinkat) {
        char pathbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(pathbuf, sizeof(pathbuf),
                                    (const void *)(uintptr_t)r[2]);
        if (uerr != 0) {
            r[0] = (unsigned long)uerr;
            return;
        }
        const char *linkpath = pathbuf;
        int dfd = -1, owned = 0, ro = 0;
        char name[256];
        int rr = resolve_at((int)r[1], linkpath, 0, &dfd, &owned, name, sizeof(name), &ro);
        if (rr != 0) {
            ret = rr;
        } else if (ro) {
            ret = -EACCES;
        } else {
            ret = gate6(__NR_symlinkat, (long)r[0], dfd, (long)(uintptr_t)name, 0, 0, 0);
        }
        if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_renameat || nr == __NR_renameat2) {
        char oldbuf[ZD_MAX_PATH], newbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(oldbuf, sizeof(oldbuf),
                                    (const void *)(uintptr_t)r[1]);
        if (uerr == 0) {
            uerr = zdsv_user_strcpy(newbuf, sizeof(newbuf),
                                    (const void *)(uintptr_t)r[3]);
        }
        if (uerr != 0) {
            r[0] = (unsigned long)uerr;
            return;
        }
        const char *oldp = oldbuf;
        const char *newp = newbuf;
        int odfd = -1, oowned = 0, ndfd = -1, nowned = 0;
        char oname[256], nname[256];
        int ro1 = 0, ro2 = 0;
        int rr1 = resolve_at((int)r[0], oldp, 0, &odfd, &oowned, oname, sizeof(oname), &ro1);
        if (rr1 != 0) {
            ret = rr1;
        } else if (ro1) {
            ret = -EACCES;
        } else {
            int rr2 = resolve_at((int)r[2], newp, 0, &ndfd, &nowned, nname, sizeof(nname), &ro2);
            if (rr2 != 0) {
                ret = rr2;
            } else if (ro2) {
                ret = -EACCES;
            } else if (nr == __NR_renameat) {
                ret = gate6(__NR_renameat, odfd, (long)(uintptr_t)oname,
                            ndfd, (long)(uintptr_t)nname, 0, 0);
            } else {
                ret = gate6(__NR_renameat2, odfd, (long)(uintptr_t)oname,
                            ndfd, (long)(uintptr_t)nname, (long)r[4], 0);
            }
        }
        if (oowned) gate6(__NR_close, odfd, 0, 0, 0, 0, 0);
        if (nowned) gate6(__NR_close, ndfd, 0, 0, 0, 0, 0);
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_linkat) {
        char oldbuf[ZD_MAX_PATH], newbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(oldbuf, sizeof(oldbuf),
                                    (const void *)(uintptr_t)r[1]);
        if (uerr == 0) {
            uerr = zdsv_user_strcpy(newbuf, sizeof(newbuf),
                                    (const void *)(uintptr_t)r[3]);
        }
        if (uerr != 0) {
            r[0] = (unsigned long)uerr;
            return;
        }
        const char *oldp = oldbuf;
        const char *newp = newbuf;
        int flags = (int)r[4];
        if (oldp[0] == 0 && (flags & AT_EMPTY_PATH)) {
            int ofd = (int)r[0];
            char ogp[ZD_MAX_PATH];
            int fdok = 0;
            if (!is_internal_fd(ofd)) {
                int gr = fd_to_guest_path(ofd, ogp, sizeof(ogp));
                if (gr == 0) {
                    if (policy_guest_path_protected(ogp)) fdok = -1;
                    else fdok = 1;
                } else if (fd_is_memfd(ofd)) {
                    fdok = 1;
                }
            }
            if (fdok < 0) {
                r[0] = (unsigned long)-EACCES;
                return;
            }
            if (!fdok) {
                r[0] = (unsigned long)-EBADF;
                return;
            }
            int ndfd = -1, nowned = 0, ro = 0;
            char nname[256];
            int rr = resolve_at((int)r[2], newp, 0, &ndfd, &nowned, nname, sizeof(nname), &ro);
            if (rr != 0) {
                ret = rr;
            } else if (ro) {
                ret = -EACCES;
            } else {
                ret = gate6(__NR_linkat, (long)r[0], (long)(uintptr_t)oldp,
                            ndfd, (long)(uintptr_t)nname, (long)flags, 0);
            }
            if (nowned) gate6(__NR_close, ndfd, 0, 0, 0, 0, 0);
            r[0] = (unsigned long)ret;
            return;
        }
        int odfd = -1, oowned = 0, ndfd = -1, nowned = 0;
        char oname[256], nname[256];
        int follow_old = ((flags & AT_SYMLINK_FOLLOW) != 0);
        int ro1 = 0, ro2 = 0;
        int old_pin = -1;
        char old_host[ZD_MAX_PATH];
        int old_arg_dfd = -1;
        const char *old_arg_path = oname;
        int old_done = 0;
        ret = -ENOENT;
        int old_attempts = follow_old ? 8 : 1;
        for (int oa = 0; oa < old_attempts; oa++) {
            odfd = -1; oowned = 0; ro1 = 0;
            int rr1 = resolve_at((int)r[0], oldp, follow_old, &odfd,
                                 &oowned, oname, sizeof(oname), &ro1);
            if (rr1 != 0) { ret = rr1; old_done = 1; break; }
            if (ro1) {
                ret = -EACCES;
                if (oowned) gate6(__NR_close, odfd, 0, 0, 0, 0, 0);
                old_done = 1;
                break;
            }
            if (follow_old) {
                old_pin = -1;
                int pin = open_pinned_final(odfd, oname, &old_pin);
                if (oowned) gate6(__NR_close, odfd, 0, 0, 0, 0, 0);
                oowned = 0;
                odfd = -1;
                if (pin == -EAGAIN) continue;
                if (pin != 0) { ret = pin; old_done = 1; break; }
                if (fd_proc_path(old_pin, old_host, sizeof(old_host)) != 0) {
                    ret = -ENAMETOOLONG;
                    old_done = 1;
                    break;
                }
                old_arg_dfd = AT_FDCWD;
                old_arg_path = old_host;
            } else {
                old_arg_dfd = odfd;
                old_arg_path = oname;
            }
            old_done = 1;
            break;
        }
        if (!old_done) ret = -ELOOP;
        if (ret == -ENOENT && (oowned || old_pin >= 0 || follow_old)) {
            // fall through to new-side resolution only when old side succeeded
        }
        if (old_done && ret == -ENOENT && old_arg_dfd == -1 && old_pin < 0) {
            // old resolve failed and set ret; keep it
        } else if (old_done && old_arg_dfd != -1) {
            ret = 0;
            int rr2 = resolve_at((int)r[2], newp, 0, &ndfd, &nowned, nname, sizeof(nname), &ro2);
            if (rr2 != 0) {
                ret = rr2;
            } else if (ro2) {
                ret = -EACCES;
            } else {
                ret = gate6(__NR_linkat, old_arg_dfd, (long)(uintptr_t)old_arg_path,
                            ndfd, (long)(uintptr_t)nname, (long)flags, 0);
                if (ret == -EACCES || ret == -EPERM) {
                    ret = copy_link_fallback(old_arg_dfd, old_arg_path, ndfd, nname, flags);
                }
            }
        }
        if (oowned && odfd >= 0) gate6(__NR_close, odfd, 0, 0, 0, 0, 0);
        if (old_pin >= 0) gate6(__NR_close, old_pin, 0, 0, 0, 0, 0);
        if (nowned && ndfd >= 0) gate6(__NR_close, ndfd, 0, 0, 0, 0, 0);
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_fchdir) {
        int fd = (int)r[0];
        char gp[ZD_MAX_PATH];
        int rr = fd_to_guest_path(fd, gp, sizeof(gp));
        if (rr != 0) {
            ret = zfd_alive(fd) ? -EXDEV : -EBADF;
        } else if (policy_guest_path_protected(gp)) {
            ret = -EACCES;
        } else {
            ret = gate6(__NR_fchdir, fd, 0, 0, 0, 0, 0);
            if (ret == 0) (void)zscpy(g_guest_cwd, sizeof(g_guest_cwd), gp);
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_chdir) {
        char pathbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(pathbuf, sizeof(pathbuf),
                                    (const void *)(uintptr_t)r[0]);
        if (uerr != 0) {
            r[0] = (unsigned long)uerr;
            return;
        }
        const char *path = pathbuf;
        if (path[0] == 0) {
            r[0] = (unsigned long)-ENOENT;
            return;
        }
        char logical[ZD_MAX_PATH];
        int have_logical = 0;
        {
            char raw[ZD_MAX_PATH];
            if (guest_abs_for_at(AT_FDCWD, path, raw, sizeof(raw)) == 0 &&
                zlex_norm(raw, logical, sizeof(logical)) == 0) {
                have_logical = 1;
            }
        }
        long fd = -ELOOP;
        for (int attempt = 0; attempt < 8; attempt++) {
            int dfd = -1, owned = 0, ro = 0;
            char name[256];
            int rr = resolve_at(AT_FDCWD, path, 1, &dfd, &owned, name,
                                sizeof(name), &ro);
            if (rr != 0) { fd = rr; break; }
            if (ro) {
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                fd = -EACCES;
                break;
            }
            int ofd = -1, retry = 0;
            long orr = open_final_atomic(dfd, name,
                                         O_RDONLY | O_DIRECTORY | O_CLOEXEC,
                                         0, 1, &retry);
            if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            if (retry || orr == -ELOOP) continue;
            if (orr < 0) { fd = (int)orr; break; }
            ofd = (int)orr;
            fd = ofd;
            break;
        }
        if (fd < 0) {
            r[0] = (unsigned long)fd;
            return;
        }
        long cr = gate6(__NR_fchdir, fd, 0, 0, 0, 0, 0);
        gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        if (cr == 0) {
            int updated = 0;
            char real[ZD_MAX_PATH];
            long gr = gate6(__NR_getcwd, (long)(uintptr_t)real, sizeof(real), 0, 0, 0, 0);
            if (gr >= 0 && host_path_to_guest(real, g_guest_cwd, sizeof(g_guest_cwd)) == 0) {
                updated = 1;
            }
            if (!updated) {
                if (!have_logical ||
                    zscpy(g_guest_cwd, sizeof(g_guest_cwd), logical) != 0) {
                    (void)zscpy(g_guest_cwd, sizeof(g_guest_cwd), "/");
                }
            }
        }
        r[0] = (unsigned long)cr;
        return;
    }

    if (nr == __NR_getcwd) {
        char *ubuf = (char *)(uintptr_t)r[0];
        size_t usize = (size_t)r[1];
        char tmp[2048];
        char rewritten[2048];
        const char *out = tmp;
        long gr = gate6(__NR_getcwd, (long)(uintptr_t)tmp, sizeof(tmp), 0, 0, 0, 0);
        if (gr < 0) {
            if (gr != -ENOSYS) {
                r[0] = (unsigned long)gr;
                return;
            }
            // Outer seccomp filter traps the host getcwd syscall; serve the
            // tracked logical guest cwd instead of failing the guest.
            out = g_guest_cwd;
        } else if (host_path_to_guest(tmp, rewritten, sizeof(rewritten)) == 0) {
            out = rewritten;
        } else {
            // Host cwd is outside rootfs/binds: never leak the host path.
            out = g_guest_cwd;
        }
        size_t ol = zslen(out) + 1;
        if (ubuf == NULL) {
            r[0] = (unsigned long)-EFAULT;
        } else if (ol > usize) {
            r[0] = (unsigned long)-ERANGE;
        } else if (zdsv_user_write(ubuf, out, ol) != 0) {
            r[0] = (unsigned long)-EFAULT;
        } else {
            // The getcwd syscall ABI returns the length including the NUL.
            r[0] = (unsigned long)ol;
        }
        return;
    }

    if (nr == __NR_openat || nr == __NR_newfstatat || nr == __NR_readlinkat ||
        nr == __NR_statx || nr == __NR_faccessat || nr == __NR_faccessat2) {
        char pathbuf[ZD_MAX_PATH];
        int uerr = zdsv_user_strcpy(pathbuf, sizeof(pathbuf),
                                    (const void *)(uintptr_t)r[1]);
        if (uerr != 0) {
            r[0] = (unsigned long)uerr;
            return;
        }
        const char *path = pathbuf;
        int empty_fd_op = 0;
        if (path[0] == 0) {
            if (nr == __NR_newfstatat && (r[3] & AT_EMPTY_PATH)) empty_fd_op = 1;
            else if (nr == __NR_statx && (r[2] & AT_EMPTY_PATH)) empty_fd_op = 1;
            else if (nr == __NR_faccessat2 && (r[3] & AT_EMPTY_PATH)) empty_fd_op = 1;
        }
        if (empty_fd_op) {
            int fd = (int)r[0];
            if (g_vseat.configured && vseat_fd_is_seat(fd) &&
                (nr == __NR_newfstatat || nr == __NR_statx)) {
                if (!g_vseat.active || g_vseat.failed) {
                    r[0] = (unsigned long)-EIO;
                    return;
                }
                long vr = 0;
                if (nr == __NR_newfstatat) {
                    struct stat st;
                    vseat_fill_fake_stat(&st);
                    vr = zdsv_user_write((void *)(uintptr_t)r[2],
                                         &st, sizeof(st)) == 0 ? 0 : -EFAULT;
                } else {
                    struct zd_vseat_statx sx;
                    vseat_fill_fake_statx(&sx);
                    vr = zdsv_user_write((void *)(uintptr_t)r[4],
                                         &sx, sizeof(sx)) == 0 ? 0 : -EFAULT;
                }
                r[0] = (unsigned long)vr;
                return;
            }
            int fdok = (fd == AT_FDCWD) ||
                       (fd >= 0 && !is_internal_fd(fd) && zfd_alive(fd));
            ret = fdok ? gate6(nr, (long)r[0], (long)(uintptr_t)path, (long)r[2],
                               (long)r[3], (long)r[4], (long)r[5])
                       : -EBADF;
            if (nr == __NR_newfstatat) {
                ret = identity_fixup_stat_result(nr, ret, r[2]);
            } else if (nr == __NR_statx) {
                ret = identity_fixup_stat_result(nr, ret, r[4]);
            }
            r[0] = (unsigned long)ret;
            return;
        }
        /* T35 A vseat virtual tty identity / path contract. Handled before
         * the generic proc-fd and fast-path resolvers so /dev/pts/0,
         * /dev/tty and /proc/self/fd/<seat> never leak host paths. */
        if (g_vseat.configured && path[0]) {
            char vnorm[ZD_MAX_PATH];
            if (vseat_guest_norm((int)r[0], path, vnorm, sizeof(vnorm)) == 0) {
                int is_pts0 = (zscmp(vnorm, ZD_VSEAT_TTY_PATH) == 0);
                int is_devtty = (zscmp(vnorm, "/dev/tty") == 0);
                int is_tty_node = (is_pts0 || is_devtty);
                if (nr == __NR_openat && is_tty_node) {
                    r[0] = (unsigned long)vseat_open_seat_stream((int)r[2]);
                    return;
                }
                if ((nr == __NR_newfstatat || nr == __NR_statx) && is_tty_node) {
                    if (!g_vseat.active || g_vseat.failed) {
                        r[0] = (unsigned long)-EIO;
                        return;
                    }
                    long vr = 0;
                    if (nr == __NR_newfstatat) {
                        struct stat st;
                        vseat_fill_fake_stat(&st);
                        vr = zdsv_user_write((void *)(uintptr_t)r[2],
                                             &st, sizeof(st)) == 0 ? 0 : -EFAULT;
                    } else {
                        struct zd_vseat_statx sx;
                        vseat_fill_fake_statx(&sx);
                        vr = zdsv_user_write((void *)(uintptr_t)r[4],
                                             &sx, sizeof(sx)) == 0 ? 0 : -EFAULT;
                    }
                    r[0] = (unsigned long)vr;
                    return;
                }
                if ((nr == __NR_faccessat || nr == __NR_faccessat2) && is_tty_node) {
                    if (!g_vseat.active || g_vseat.failed) {
                        r[0] = (unsigned long)-EIO;
                        return;
                    }
                    int mode = (int)r[2];
                    if (mode & ~(R_OK | W_OK | X_OK)) {
                        r[0] = (unsigned long)-EINVAL;
                    } else if (mode & X_OK) {
                        r[0] = (unsigned long)-EACCES;
                    } else {
                        r[0] = 0;
                    }
                    return;
                }
                if (nr == __NR_readlinkat && is_tty_node) {
                    r[0] = (unsigned long)-EINVAL;
                    return;
                }
                int pvfd = -1;
                if (proc_fd_guest_path_parse(vnorm, &pvfd)) {
                    if (nr == __NR_openat && vseat_fd_is_seat(pvfd)) {
                        int oflags = (int)r[2];
                        int ofollow = ((oflags & O_NOFOLLOW) == 0);
                        if ((oflags & (O_CREAT | O_EXCL)) == (O_CREAT | O_EXCL)) {
                            ofollow = 0;
                        }
                        if (!ofollow) {
                            r[0] = (unsigned long)-ELOOP;
                            return;
                        }
                        r[0] = (unsigned long)vseat_open_seat_stream(oflags);
                        return;
                    }
                    int follow_flag = 1;
                    if (nr == __NR_newfstatat) {
                        follow_flag = ((r[3] & AT_SYMLINK_NOFOLLOW) == 0);
                    } else if (nr == __NR_statx) {
                        follow_flag = ((r[2] & AT_SYMLINK_NOFOLLOW) == 0);
                    }
                    if ((nr == __NR_newfstatat || nr == __NR_statx) &&
                        follow_flag && vseat_fd_is_seat(pvfd)) {
                        if (!g_vseat.active || g_vseat.failed) {
                            r[0] = (unsigned long)-EIO;
                            return;
                        }
                        long vr = 0;
                        if (nr == __NR_newfstatat) {
                            struct stat st;
                            vseat_fill_fake_stat(&st);
                            vr = zdsv_user_write((void *)(uintptr_t)r[2],
                                                 &st, sizeof(st)) == 0 ? 0 : -EFAULT;
                        } else {
                            struct zd_vseat_statx sx;
                            vseat_fill_fake_statx(&sx);
                            vr = zdsv_user_write((void *)(uintptr_t)r[4],
                                                 &sx, sizeof(sx)) == 0 ? 0 : -EFAULT;
                        }
                        r[0] = (unsigned long)vr;
                        return;
                    }
                }
            }
        }
        if ((nr == __NR_readlinkat || nr == __NR_openat) && path[0]) {
            char pview[ZD_MAX_PATH], pnorm[ZD_MAX_PATH];
            int pvfd = -1;
            int pvok = 0;
            if (guest_abs_for_at((int)r[0], path, pview, sizeof(pview)) == 0 &&
                proc_lex_trim_dots(pview, pnorm, sizeof(pnorm)) == 0) {
                pvok = proc_fd_guest_path_parse(pnorm, &pvfd);
            }
            if (pvok) {
                if (nr == __NR_readlinkat) {
                    r[0] = (unsigned long)proc_fd_readlink_view(
                        pvfd, (void *)(uintptr_t)r[2], (size_t)r[3]);
                    return;
                }
                if (is_internal_fd(pvfd) || !zfd_alive(pvfd)) {
                    r[0] = (unsigned long)-ENOENT;
                    return;
                }
                // openat on /proc/self/fd/<n>: for followed opens translate the
                // magic-link host path back to its guest path and run the
                // existing guest resolution chain. O_NOFOLLOW/O_EXCL keep the
                // existing no-follow behavior below.
                int oflags = (int)r[2];
                int ofollow = ((oflags & O_NOFOLLOW) == 0);
                if ((oflags & (O_CREAT | O_EXCL)) == (O_CREAT | O_EXCL)) {
                    ofollow = 0;
                }
                if (ofollow) {
                    char raw[ZD_MAX_PATH], view[ZD_MAX_PATH];
                    int fr = fd_to_host_path(pvfd, raw, sizeof(raw));
                    if (fr != 0) { r[0] = (unsigned long)fr; return; }
                    int vpath = 0, vdel = 0;
                    int tr = proc_fd_target_to_guest(raw, view, sizeof(view),
                                                     &vpath, &vdel);
                    if (tr != 0) { r[0] = (unsigned long)tr; return; }
                    if (!vpath) { r[0] = (unsigned long)-ENXIO; return; }
                    if (vdel) { r[0] = (unsigned long)-ENOENT; return; }
                    if (zscpy(pathbuf, sizeof(pathbuf), view) != 0) {
                        r[0] = (unsigned long)-ENAMETOOLONG;
                        return;
                    }
                    path = pathbuf;
                }
            }
        }
        // v2 热路径：简单绝对路径直接尝试一次内核 openat2；失败/符号链接等
        // 回退原有 resolve_at()，不改变语义与错误码。
        if (nr == __NR_openat) {
            long ffd = -1;
            if (zd_fast_open_simple(path, (int)r[2], (unsigned long)r[3], &ffd)) {
                r[0] = (unsigned long)ffd;
                return;
            }
        } else if (nr == __NR_newfstatat) {
            long fret = -ENOENT;
            int stat_follow = ((r[3] & AT_SYMLINK_NOFOLLOW) == 0);
            if (zd_fast_stat_simple(path, stat_follow, (long)r[3],
                                    (void *)(uintptr_t)r[2], &fret)) {
                r[0] = (unsigned long)fret;
                return;
            }
        } else if (nr == __NR_readlinkat) {
            long rret = -ENOENT;
            if (zd_fast_readlink_simple(path, (void *)(uintptr_t)r[2],
                                        (size_t)r[3], &rret)) {
                r[0] = (unsigned long)rret;
                return;
            }
        }
        int follow = 1;
        if (nr == __NR_openat) {
            follow = ((r[2] & O_NOFOLLOW) == 0);
            if ((r[2] & (O_CREAT | O_EXCL)) == (O_CREAT | O_EXCL)) {
                // O_EXCL disables following a final symlink; resolve the
                // parent only and let the final component check fail EEXIST.
                follow = 0;
            }
        } else if (nr == __NR_newfstatat) {
            follow = ((r[3] & AT_SYMLINK_NOFOLLOW) == 0);
        } else if (nr == __NR_readlinkat) {
            follow = 0;
        } else if (nr == __NR_statx) {
            follow = ((r[2] & AT_SYMLINK_NOFOLLOW) == 0);
        } else if (nr == __NR_faccessat2) {
            follow = ((r[3] & AT_SYMLINK_NOFOLLOW) == 0);
        }
        int attempts = follow ? 8 : 1;
        ret = -ENOENT;
        for (int attempt = 0; attempt < attempts; attempt++) {
            int dfd = -1, owned = 0, ro = 0;
            char name[256];
            int rr = resolve_at((int)r[0], path, follow, &dfd, &owned, name,
                                sizeof(name), &ro);
            if (rr != 0) { ret = rr; break; }
            if (nr == __NR_readlinkat) {
                long vret = -ENOENT;
                int magic_fd = -1;
                int maybe_vlink = (zscmp(name, "exe") == 0 ||
                    zscmp(name, "cwd") == 0 || zscmp(name, "root") == 0);
                if (maybe_vlink &&
                    proc_virtual_readlink_try(dfd, name,
                                              (void *)(uintptr_t)r[2],
                                              (size_t)r[3], &vret)) {
                    ret = vret;
                } else if (proc_fd_dir_path_comp_is_magic(dfd, name, &magic_fd)) {
                    ret = proc_fd_readlink_view(magic_fd,
                                                (void *)(uintptr_t)r[2],
                                                (size_t)r[3]);
                } else {
                    ret = gate5(__NR_readlinkat, dfd, (long)(uintptr_t)name,
                                (long)r[2], (long)r[3]);
                }
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                break;
            }
            if (nr == __NR_openat && !follow) {
                if (ro && open_flags_need_write((int)r[2])) {
                    ret = -EACCES;
                } else if ((r[2] & (O_CREAT | O_EXCL)) == (O_CREAT | O_EXCL) &&
                           final_is_symlink_at(dfd, name)) {
                    ret = -EEXIST;
                } else {
                    ret = gate5(__NR_openat, dfd, (long)(uintptr_t)name,
                                (long)r[2], (long)r[3]);
                }
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                break;
            }
            if (nr == __NR_openat && follow) {
                if (ro && open_flags_need_write((int)r[2])) {
                    ret = -EACCES;
                    if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                    break;
                }
                int retry = 0;
                long ofd = open_final_atomic(dfd, name, (int)r[2],
                                             (unsigned long)r[3], 1, &retry);
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                if (retry || ofd == -ELOOP) continue;
                ret = ofd;
                break;
            }
            if (follow) {
                int pfd = -1;
                int pin = open_pinned_final(dfd, name, &pfd);
                if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
                if (pin == -EAGAIN) continue;
                if (pin != 0) { ret = pin; break; }
                char host[ZD_MAX_PATH];
                int pr = fd_proc_path(pfd, host, sizeof(host));
                if (pr != 0) {
                    ret = pr;
                } else if (nr == __NR_newfstatat) {
                    ret = gate5(__NR_newfstatat, AT_FDCWD,
                                (long)(uintptr_t)host, (long)r[2],
                                (long)(r[3] & ~AT_SYMLINK_NOFOLLOW & ~AT_EMPTY_PATH));
                } else if (nr == __NR_statx) {
                    ret = gate6(__NR_statx, AT_FDCWD, (long)(uintptr_t)host,
                                (long)(r[2] & ~AT_SYMLINK_NOFOLLOW & ~AT_EMPTY_PATH),
                                (long)r[3], (long)r[4], 0);
                } else if (nr == __NR_faccessat) {
                    ret = gate6(__NR_faccessat, AT_FDCWD,
                                (long)(uintptr_t)host, (long)r[2], 0, 0, 0);
                } else {
                    ret = gate6(__NR_faccessat2, AT_FDCWD,
                                (long)(uintptr_t)host, (long)r[2],
                                (long)(r[3] & ~AT_SYMLINK_NOFOLLOW & ~AT_EMPTY_PATH),
                                0, 0);
                }
                gate6(__NR_close, pfd, 0, 0, 0, 0, 0);
                break;
            }
            // follow == 0 (non-openat): final component is intentionally not
            // followed; dfd is pinned so only the final component can race.
            if (nr == __NR_newfstatat) {
                ret = gate5(__NR_newfstatat, dfd, (long)(uintptr_t)name,
                            (long)r[2], (long)r[3]);
            } else if (nr == __NR_statx) {
                ret = gate6(__NR_statx, dfd, (long)(uintptr_t)name,
                            (long)r[2], (long)r[3], (long)r[4], 0);
            } else if (nr == __NR_faccessat) {
                ret = gate6(__NR_faccessat, dfd, (long)(uintptr_t)name,
                            (long)r[2], 0, 0, 0);
            } else {
                ret = gate6(__NR_faccessat2, dfd, (long)(uintptr_t)name,
                            (long)r[2], (long)r[3], 0, 0);
            }
            if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            break;
        }
        if (nr == __NR_newfstatat) {
            ret = identity_fixup_stat_result(nr, ret, r[2]);
        } else if (nr == __NR_statx) {
            ret = identity_fixup_stat_result(nr, ret, r[4]);
        }
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_set_robust_list) {
        // Guest static/dynamic runtimes call set_robust_list during startup.
        // The prototype cannot install a real robust list under the App-domain
        // outer seccomp policy, so validate the 64-bit ABI length (24 bytes =
        // three pointers) and accept a valid call as an explicit no-op.
        // Robust-futex owner-death cleanup is NOT provided; invalid lengths
        // fail with -EINVAL instead of being silently accepted.
        struct zd_robust_list_head {
            void *next;
            long futex_offset;
            void *list_op_pending;
        };
        _Static_assert(sizeof(struct zd_robust_list_head) == 24,
                       "64-bit robust_list_head ABI size");
        r[0] = (r[1] == sizeof(struct zd_robust_list_head))
                   ? 0UL
                   : (unsigned long)-EINVAL;
        return;
    }

    // Foreign seccomp traps (e.g. Android app policy) stay -ENOSYS so the
    // guest runtime can fall back without recursing or escaping the jail.
    r[0] = (unsigned long)ret;
}

// Deliver a non-seccomp SIGSYS (kill/tgkill/sigqueue/raise) according to the
// guest-visible virtual disposition. The kernel action for SIGSYS is always
// our internal trap handler, so guest handlers are invoked synchronously with
// a synthetic siginfo/ucontext and the guest's sa_mask applied for the call.
static void dispatch_guest_sigsys(siginfo_t *info, ucontext_t *uc)
{
    const unsigned long sigsys_bit = 1UL << (SIGSYS - 1);
    struct zd_guest_sigaction ga = g_guest_sigacts[SIGSYS];
    if (ga.handler == (uintptr_t)SIG_IGN) return;
    if (ga.handler == 0) {
        // Default action: terminate with SIGSYS, like the kernel. Restore the
        // kernel disposition to SIG_DFL and re-raise SIGSYS on this thread.
        struct zd_ksigaction ksa;
        memset(&ksa, 0, sizeof(ksa));
        ksa.handler = SIG_DFL;
        (void)gate6(__NR_rt_sigaction, SIGSYS, (long)(uintptr_t)&ksa, 0,
                    (long)sizeof(unsigned long), 0, 0);
        unsigned long cur = 0;
        if (gate6(__NR_rt_sigprocmask, 0, 0, (long)(uintptr_t)&cur,
                  (long)sizeof(cur), 0, 0) == 0) {
            cur &= ~sigsys_bit;
            (void)gate6(__NR_rt_sigprocmask, SIG_SETMASK,
                        (long)(uintptr_t)&cur, 0, (long)sizeof(cur), 0, 0);
        }
        long tgid = gate6(ZD_NR_getpid, 0, 0, 0, 0, 0, 0);
        long tid = zgettid();
        if (tgid > 0 && tid > 0) {
            (void)gate6(ZD_NR_tgkill, tgid, tid, SIGSYS, 0, 0, 0);
        }
        gate6(__NR_exit_group, 128 + SIGSYS, 0, 0, 0, 0, 0);
        gate6(ZD_NR_exit, 128 + SIGSYS, 0, 0, 0, 0, 0);
        return;
    }
    if (ga.flags & SA_RESETHAND) {
        memset(&g_guest_sigacts[SIGSYS], 0, sizeof(g_guest_sigacts[SIGSYS]));
    }
    unsigned long oldmask = 0;
    if (gate6(__NR_rt_sigprocmask, 0, 0, (long)(uintptr_t)&oldmask,
              (long)sizeof(oldmask), 0, 0) != 0) {
        oldmask = 0;
    }
    unsigned long newmask = (oldmask | ga.mask) & ~sigsys_bit;
    (void)gate6(__NR_rt_sigprocmask, SIG_SETMASK,
                (long)(uintptr_t)&newmask, 0, (long)sizeof(newmask), 0, 0);
    ucontext_t guc;
    zmemcpy(&guc, uc, sizeof(guc));
    unsigned long sm = 0;
    zmemcpy(&sm, (const void *)&guc.uc_sigmask, sizeof(sm));
    sm = newmask;
    zmemcpy((void *)&guc.uc_sigmask, &sm, sizeof(sm));
    uintptr_t h = ga.handler;
    if (ga.flags & SA_SIGINFO) {
        ((void (*)(int, siginfo_t *, void *))h)(SIGSYS, info, &guc);
    } else {
        ((void (*)(int))h)(SIGSYS);
    }
    (void)gate6(__NR_rt_sigprocmask, SIG_SETMASK,
                (long)(uintptr_t)&oldmask, 0, (long)sizeof(oldmask), 0, 0);
}

#if defined(__aarch64__)
// Guest rt_sigreturn restores its sigmask straight from the signal frame;
// a crafted or modified frame could put SIGSYS back into the mask and blind
// the trap. Sanitize the frame's uc_sigmask in place, then execute the real
// rt_sigreturn through the gate so seccomp allows it once.
// Fail closed if the guest rt_sigreturn frame cannot be read or its
// sanitized mask cannot be written back completely. Continuing would restore
// an attacker-controlled mask that may contain SIGSYS and blind the trap
// handler, so terminate the addressing process instead of returning.
static void zdsv_sigreturn_fail_closed(void)
{
    (void)gate6(__NR_exit_group, 128 + SIGSEGV, 0, 0, 0, 0, 0);
    for (;;) { }
}

static void zdsv_sanitize_rt_sigreturn(ucontext_t *uc)
{
    const unsigned long sigsys_bit = 1UL << (SIGSYS - 1);
    // arm64 kernel rt_sigframe: siginfo (128) + ucontext;
    // ucontext uc_sigmask sits at offset 40 (after flags/link/stack).
    const uintptr_t off = 128 + 40;
    uintptr_t sp = (uintptr_t)uc->uc_mcontext.sp;
    unsigned long sm = 0;
    if (!sp || zdsv_user_read(&sm, (const void *)(sp + off), sizeof(sm)) != 0) {
        zdsv_sigreturn_fail_closed();
    }
    if (sm & sigsys_bit) {
        sm &= ~sigsys_bit;
        if (zdsv_user_write((void *)(sp + off), &sm, sizeof(sm)) != 0) {
            // Write-back must cover all 8 bytes; a read-only page or a
            // cross-page partially writable frame is not acceptable.
            zdsv_sigreturn_fail_closed();
        }
    }
    zdsv_gate_sigreturn(sp);
}
#endif

static void sigsys_handler(int sig, siginfo_t *info, void *uctx)
{
    (void)sig;
    ucontext_t *uc = (ucontext_t *)uctx;
    const unsigned long sigsys_bit = 1UL << (SIGSYS - 1);
    {
        unsigned long sm = 0;
        zmemcpy(&sm, (const void *)&uc->uc_sigmask, sizeof(sm));
        sm &= ~sigsys_bit;
        zmemcpy((void *)&uc->uc_sigmask, &sm, sizeof(sm));
    }
    // A sibling thread being terminated for in-process exec gets a
    // thread-directed SIGSYS (SI_TKILL); exit only that thread via SYS_exit.
    // The owner is packed with the originating tgid so a fork child that
    // copied the word mid-exec never treats its own signals as exec kills.
    uint64_t kill_owner = __atomic_load_n(&g_exec_kill_owner, __ATOMIC_ACQUIRE);
    if (kill_owner && info && info->si_signo == SIGSYS &&
        info->si_code != SYS_SECCOMP &&
        (info->si_code == SI_TKILL || info->si_code == SI_USER)) {
        int kill_tgid = (int)(uint32_t)(kill_owner >> 32);
        int kill_tid = (int)(uint32_t)kill_owner;
        int my_tid = zgettid();
        long my_tgid = gate6(ZD_NR_getpid, 0, 0, 0, 0, 0, 0);
        if (kill_tid != my_tid && my_tgid > 0 && (long)kill_tgid == my_tgid) {
            gate6(ZD_NR_exit, 0, 0, 0, 0, 0, 0);
            for (;;) { }
        }
    }
    // Only SECCOMP_RET_TRAP carries a syscall to translate. Guest-generated
    // SIGSYS (kill/tgkill/raise) follows the virtual guest disposition.
    if (!info || info->si_code != SYS_SECCOMP) {
        dispatch_guest_sigsys(info, uc);
        return;
    }
#if defined(__aarch64__)
    if ((long)info->si_syscall == __NR_rt_sigreturn) {
        zdsv_sanitize_rt_sigreturn(uc);
        return;
    }
#endif
    // SA_NODEFER lets a trap raised while gate6 is forwarding a syscall
    // re-enter this handler instead of killing the process. A trap whose
    // instruction pointer is inside the gate can only come from an outer
    // (e.g. Android app) seccomp filter; never re-translate it, fail it.
    uintptr_t gate_lo = (uintptr_t)&zdsv_gate_start;
    uintptr_t gate_hi = (uintptr_t)&zdsv_gate_end_sym;
#if defined(__x86_64__)
    greg_t *g = uc->uc_mcontext.gregs;
    uintptr_t gate_ip = (uintptr_t)g[REG_RIP];
#else
    unsigned long *r = (unsigned long *)uc->uc_mcontext.regs;
    uintptr_t gate_ip = (uintptr_t)uc->uc_mcontext.pc;
#endif
    if (gate_ip >= gate_lo && gate_ip < gate_hi) {
#if defined(__x86_64__)
        g[REG_RAX] = (greg_t)(-ENOSYS);
#else
        r[0] = (unsigned long)(-ENOSYS);
#endif
        return;
    }
#if defined(__x86_64__)
    unsigned long rb[6] = {
        (unsigned long)g[REG_RDI], (unsigned long)g[REG_RSI],
        (unsigned long)g[REG_RDX], (unsigned long)g[REG_R10],
        (unsigned long)g[REG_R8], (unsigned long)g[REG_R9],
    };
    long nr = (long)info->si_syscall;
    int jumped = 0;
    if (g_stats_enabled) {
        g_stats.traps++;
        if (nr >= 0 && nr < 512) g_stats.nr_counts[nr]++;
    }
    handle_syscall(uc, rb, nr, &jumped);
    if (!jumped) g[REG_RAX] = (greg_t)rb[0];
#else
    (void)info;
    long nr = (long)r[8];
    int jumped = 0;
    if (g_stats_enabled) {
        g_stats.traps++;
        if (nr >= 0 && nr < 512) g_stats.nr_counts[nr]++;
    }
    handle_syscall(uc, r, nr, &jumped);
#endif
}

static int install_filter(void)
{
    unsigned long gs = (unsigned long)&zdsv_gate_start;
    unsigned long ge = (unsigned long)&zdsv_gate_end_sym;
    uint32_t gate_lo = (uint32_t)gs;
    uint32_t gate_hi = (uint32_t)(gs >> 32);
    uint32_t gate_end_lo = (uint32_t)ge;

    if ((gs >> 32) != ((ge - 1) >> 32) || gate_end_lo <= gate_lo) {
        return -1;
    }

    struct sock_filter filter[192];
    int n = 0, ntrap = 0;
    int trap_jeq[192];

    filter[n++] = (struct sock_filter){ .code = BPF_LD | BPF_W | BPF_ABS,
                                         .k = offsetof(struct seccomp_data, arch) };
    int arch_jeq = n;
    filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JEQ | BPF_K,
                                         .jt = 0, .jf = 0, .k = ZD_AUDIT_ARCH };
    filter[n++] = (struct sock_filter){ .code = BPF_LD | BPF_W | BPF_ABS,
                                         .k = offsetof(struct seccomp_data, instruction_pointer) + 4 };
    int gate_hi_jeq = n;
    filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JEQ | BPF_K,
                                         .jt = 0, .jf = 0, .k = gate_hi };
    filter[n++] = (struct sock_filter){ .code = BPF_LD | BPF_W | BPF_ABS,
                                         .k = offsetof(struct seccomp_data, instruction_pointer) };
    int gate_lo_jge = n;
    filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JGE | BPF_K,
                                         .jt = 0, .jf = 0, .k = gate_lo };
    filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JGE | BPF_K,
                                         .jt = 1, .jf = 0, .k = gate_end_lo };
    int gate_allow = n;
    filter[n++] = (struct sock_filter){ .code = BPF_RET | BPF_K, .k = SECCOMP_RET_ALLOW };
    int normal_ld_nr = n;
    filter[n++] = (struct sock_filter){ .code = BPF_LD | BPF_W | BPF_ABS,
                                         .k = offsetof(struct seccomp_data, nr) };
    static const int trapped[] = {
        __NR_openat, __NR_newfstatat, __NR_readlinkat, __NR_statx,
        __NR_faccessat, __NR_faccessat2, __NR_unlinkat, __NR_mkdirat,
        __NR_mknodat, __NR_fchmodat, __NR_fchmodat2, __NR_fchownat,
        __NR_utimensat, __NR_symlinkat, __NR_renameat, __NR_renameat2,
        __NR_linkat, __NR_chdir, __NR_fchdir, __NR_getcwd, __NR_execve, __NR_execveat,
        __NR_rt_sigaction, __NR_rt_sigprocmask, __NR_rt_sigreturn, __NR_clone3,
        __NR_rt_sigsuspend, __NR_rt_sigtimedwait, __NR_ppoll,
        __NR_pselect6, __NR_epoll_pwait, __NR_epoll_pwait2,
#ifdef __NR_io_pgetevents
        __NR_io_pgetevents,
#endif
        __NR_openat2, __NR_statfs, __NR_inotify_add_watch,
        __NR_bind, __NR_connect, __NR_getsockname, __NR_getpeername,
        __NR_truncate, __NR_setxattr, __NR_lsetxattr, __NR_getxattr,
        __NR_lgetxattr, __NR_listxattr, __NR_llistxattr, __NR_removexattr,
        __NR_lremovexattr, __NR_sendto, __NR_sendmsg, __NR_sendmmsg,
        __NR_recvfrom, __NR_recvmsg, __NR_recvmmsg,
        __NR_accept, __NR_accept4,
        __NR_open_tree, __NR_io_uring_setup, __NR_io_uring_enter,
        __NR_pidfd_getfd, __NR_set_robust_list,
        __NR_fstatfs, __NR_fchmod, __NR_fchown, __NR_ftruncate,
        __NR_fsetxattr, __NR_fremovexattr,
        __NR_close, __NR_close_range, __NR_dup, __NR_dup3, __NR_fcntl,
        __NR_fstat, __NR_ioctl,
#ifdef __NR_setsid
        __NR_setsid,
#endif
        __NR_read, __NR_readv, __NR_write, __NR_writev,
        ZD_NR_getdents64,
        __NR_exit, __NR_exit_group, __NR_timer_create, __NR_timer_delete,
#ifdef __NR_vfork
        __NR_vfork,
#endif
    };
    for (unsigned i = 0; i < sizeof(trapped) / sizeof(trapped[0]); i++) {
        if (ntrap >= 192) {
            return -1;
        }
        trap_jeq[ntrap++] = n;
        filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JEQ | BPF_K,
                                             .jt = 0, .jf = 0, .k = (uint32_t)trapped[i] };
    }
    if (g_fake_root) {
        // Identity syscalls are trapped only when ZD_SV_FAKE_ROOT=1 so the
        // default filter table and old behavior are bit-for-bit unchanged.
        static const int trapped_identity[] = {
            __NR_getuid, __NR_geteuid, __NR_getgid, __NR_getegid,
            __NR_getresuid, __NR_getresgid,
            __NR_setuid, __NR_setgid, __NR_setreuid, __NR_setregid,
            __NR_setresuid, __NR_setresgid, __NR_setgroups, __NR_capset,
            __NR_fstat, __NR_getsockopt,
            __NR_chroot, __NR_sethostname, __NR_setdomainname,
        };
        for (unsigned i = 0; i < sizeof(trapped_identity) / sizeof(trapped_identity[0]); i++) {
            if (ntrap >= 192) {
                return -1;
            }
            trap_jeq[ntrap++] = n;
            filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JEQ | BPF_K,
                                                 .jt = 0, .jf = 0,
                                                 .k = (uint32_t)trapped_identity[i] };
        }
    }
    // Legacy clone: only vfork-style (CLONE_VFORK) creation is trapped and
    // emulated as a plain fork; threads/coroutines and plain fork pass through.
    int clone_jeq = -1, clone_vfork_js = -1;
    {
        clone_jeq = n;
        filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JEQ | BPF_K,
                                             .jt = 0, .jf = 0, .k = (uint32_t)__NR_clone };
        filter[n++] = (struct sock_filter){ .code = BPF_LD | BPF_W | BPF_ABS,
                                             .k = offsetof(struct seccomp_data, args[0]) };
        clone_vfork_js = n;
        filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JSET | BPF_K,
                                             .jt = 0, .jf = 0, .k = (uint32_t)CLONE_VFORK };
    }
    int trap_idx = n;
    filter[n++] = (struct sock_filter){ .code = BPF_RET | BPF_K, .k = SECCOMP_RET_TRAP };
    int allow2_idx = n;
    filter[n++] = (struct sock_filter){ .code = BPF_RET | BPF_K, .k = SECCOMP_RET_ALLOW };
    int kill_idx = n;
    filter[n++] = (struct sock_filter){ .code = BPF_RET | BPF_K,
                                        .k = SECCOMP_RET_KILL_PROCESS };

    // Any arch mismatch must fail closed: no translation table exists for a
    // foreign ABI, so never fall through to ALLOW.
    filter[arch_jeq].jf = (uint8_t)(kill_idx - arch_jeq - 1);
    filter[gate_hi_jeq].jf = (uint8_t)(normal_ld_nr - gate_hi_jeq - 1);
    filter[gate_lo_jge].jf = (uint8_t)(normal_ld_nr - gate_lo_jge - 1);
    for (int i = 0; i < ntrap; i++) {
        filter[trap_jeq[i]].jt = (uint8_t)(trap_idx - trap_jeq[i] - 1);
    }
    if (clone_jeq >= 0) {
        filter[clone_jeq].jf = (uint8_t)(allow2_idx - clone_jeq - 1);
        filter[clone_vfork_js].jt = (uint8_t)(trap_idx - clone_vfork_js - 1);
        filter[clone_vfork_js].jf = (uint8_t)(allow2_idx - clone_vfork_js - 1);
    }
    (void)gate_allow;

    struct sock_fprog prog = {
        .len = (unsigned short)n,
        .filter = filter,
    };
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) {
        return -1;
    }
    if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) != 0) {
        return -1;
    }
    g_filter_ready = 1;
    return 0;
}

__attribute__((constructor))
static void zdsv_init(void)
{
    const char *root = getenv("ZD_SV_ROOT");
    if (!root || !*root) return;
#if !defined(__aarch64__)
    // The seccomp trap table and syscall translation are only validated on
    // aarch64; refuse to initialize on other architectures instead of running
    // with an incomplete filter (legacy x86_64 syscalls are not trapped).
    _exit(127);
#endif

    {
        const char *st = getenv("ZD_SV_STATS");
        if (st && st[0] == '1' && st[1] == 0) {
            g_stats_enabled = 1;
            g_stats_pid = (int)getpid();
        }
    }
    {
        const char *fr = getenv("ZD_SV_FAKE_ROOT");
        if (fr && fr[0] == '1' && fr[1] == 0) {
            g_fake_root = 1;
        }
    }

    g_pagesz = getauxval(AT_PAGESZ);
    if (!g_pagesz) g_pagesz = 4096;
    g_hwcap = getauxval(AT_HWCAP);
    g_hwcap2 = getauxval(AT_HWCAP2);
    g_clktck = getauxval(AT_CLKTCK);
    if (!g_clktck) g_clktck = 100;
    g_sysinfo_ehdr = getauxval(AT_SYSINFO_EHDR);
    g_uid = (uint64_t)getuid();
    g_euid = (uint64_t)geteuid();
    g_gid = (uint64_t)getgid();
    g_egid = (uint64_t)getegid();
    const unsigned char *rnd = (const unsigned char *)(uintptr_t)getauxval(AT_RANDOM);
    if (rnd) zmemcpy(g_random, rnd, sizeof(g_random));
    else memset(g_random, 0x5a, sizeof(g_random));

    if (zscpy(g_root_host, sizeof(g_root_host), root) != 0) _exit(127);
    {
        // Canonicalize the root path so host getcwd() output (which resolves
        // aliases such as /data/user/0 -> /data/data) can be stripped back to
        // a guest-relative cwd.
        char realroot[2048];
        if (!realpath(root, realroot) ||
            zscpy(g_root_host, sizeof(g_root_host), realroot) != 0) {
            _exit(127);
        }
    }
    {
        int rfd = open(g_root_host, O_PATH | O_DIRECTORY | O_CLOEXEC);
        if (rfd < 0) _exit(127);
        g_rootfd = zclaim_internal_fd_raw(rfd);
        if (g_rootfd < 0) _exit(127);
    }
    {
        char hc[2048];
        long gr = gate6(__NR_getcwd, (long)(uintptr_t)hc, sizeof(hc), 0, 0, 0, 0);
        int in_root = 0;
        if (gr >= 0) {
            size_t cl = zslen(hc), rl = zslen(g_root_host);
            in_root = (rl > 0 && cl >= rl && (cl == rl || hc[rl] == '/'));
            for (size_t i = 0; in_root && i < rl; i++) {
                if (hc[i] != g_root_host[i]) in_root = 0;
            }
            if (in_root && cl > rl) {
                (void)zscpy(g_guest_cwd, sizeof(g_guest_cwd), hc + rl);
            }
        }
        // The launcher may start outside the rootfs (e.g. App process cwd "/").
        // Anchor the host cwd at the rootfs so relative syscalls resolve inside
        // the guest instead of hitting the Android host root.
        if (!in_root) {
            (void)gate6(__NR_fchdir, g_rootfd, 0, 0, 0, 0, 0);
            (void)zscpy(g_guest_cwd, sizeof(g_guest_cwd), "/");
        }
    }

    const char *binds = getenv("ZD_SV_BINDS");
    if (binds && *binds) {
        char buf[1024];
        if (zscpy(buf, sizeof(buf), binds) != 0) _exit(127);
        char *p = buf;
        while (*p) {
            if (g_nbinds >= ZD_MAX_BINDS) _exit(127);
            char *comma = p;
            while (*comma && *comma != ',') comma++;
            if (*comma) *comma++ = 0;
            char *eq = p;
            while (*eq && *eq != '=') eq++;
            char *guest = p;
            char *host = NULL;
            if (*eq == '=') {
                *eq = 0;
                host = eq + 1;
            }
            if (!*guest || !host || !*host || guest[0] != '/') _exit(127);
            size_t gl = zslen(guest);
            while (gl > 1 && guest[gl - 1] == '/') guest[--gl] = 0;
            char realhost[2048];
            if (!realpath(host, realhost)) _exit(127);
            // Reject ambiguous bind configurations: duplicate guest prefixes
            // break match_bind/host_path_to_guest symmetry, duplicate host
            // paths are equal-length reverse-mapping ties, and a bind of the
            // rootfs itself is an equal-length tie with the rootfs mapping.
            if (zscmp(realhost, g_root_host) == 0) _exit(127);
            for (int bi = 0; bi < g_nbinds; bi++) {
                if (zscmp(guest, g_binds[bi].guest) == 0 ||
                    zscmp(realhost, g_binds[bi].host) == 0) {
                    _exit(127);
                }
            }
            int fd = open(realhost, O_PATH | O_DIRECTORY | O_CLOEXEC);
            if (fd < 0) _exit(127);
            fd = zclaim_internal_fd_raw(fd);
            if (fd < 0) _exit(127);
            if (zscpy(g_binds[g_nbinds].guest, sizeof(g_binds[g_nbinds].guest), guest) != 0 ||
                zscpy(g_binds[g_nbinds].host, sizeof(g_binds[g_nbinds].host), realhost) != 0) {
                _exit(127);
            }
            g_binds[g_nbinds].fd = fd;
            if (zscmp(guest, "/proc") == 0) g_binds[g_nbinds].kind = ZD_BIND_PROC;
            else if (zscmp(guest, "/sys") == 0) g_binds[g_nbinds].kind = ZD_BIND_SYS;
            else g_binds[g_nbinds].kind = ZD_BIND_NORMAL;
            g_nbinds++;
            if (!*comma) break;
            p = comma;
        }
    }

    {
        // If the guest ELF was launched directly with LD_PRELOAD (rather than
        // through the host launcher), seed /proc/self/exe from the host ELF
        // path only when it maps inside the guest rootfs/binds. Launcher paths
        // outside the guest are intentionally left unset (fail closed).
        char hx[ZD_MAX_PATH], gx[ZD_MAX_PATH];
        long xn = gate6(__NR_readlinkat, AT_FDCWD,
                        (long)(uintptr_t)"/proc/self/exe",
                        (long)(uintptr_t)hx, (long)(sizeof(hx) - 1), 0, 0);
        if (xn > 0 && xn < (long)sizeof(hx)) {
            hx[xn] = 0;
            if (host_path_to_guest(hx, gx, sizeof(gx)) == 0 &&
                gx[0] == '/') {
                (void)zscpy(g_guest_exe, sizeof(g_guest_exe), gx);
            }
        }
    }

    {
        unsigned long initmask = 0;
        long mr = gate6(__NR_rt_sigprocmask, 0, 0, (long)(uintptr_t)&initmask,
                        (long)sizeof(initmask), 0, 0);
        if (mr == 0) {
            unsigned long actual = initmask & ~(1UL << (SIGSYS - 1));
            (void)gate6(__NR_rt_sigprocmask, SIG_SETMASK,
                        (long)(uintptr_t)&actual,
                        (long)sizeof(actual), 0, 0, 0);
        }
    }

    // Capture the initial host mapping baseline; it is refreshed once more
    // right before the first guest exec after any launcher lazy setup.
    snapshot_base_maps();

    vseat_init();

    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_sigaction = sigsys_handler;
    sa.sa_flags = SA_SIGINFO | SA_RESTART | SA_NODEFER;
    sigemptyset(&sa.sa_mask);
    if (sigaction(SIGSYS, &sa, NULL) != 0) _exit(127);
    if (install_filter() != 0) _exit(127);
}

/* ===========================================================================
 * M3 resolve Rust 桥：C 引擎态 -> Rust 的 glue（仅 ZD_RESOLVE_RUST 混合构建编译）
 * 独立开发声明：本段为本项目原创，不含对第三方源码的拷贝。
 * 说明：Rust 侧（rust/zd_sv/src/sys.rs）经 zd_c_* 读取/受限写入引擎宿主态；
 * gate6 必须经本段 zd_c_gate6 走引擎私有 raw syscall 门（不得自行发 svc）。
 * 函数与 const 顺序与 zd_resolve_bridge.h / abi::ABI_EXPECT 逐项对应。
 * M3/M4 Rust 桥：C 引擎态 -> Rust 的 glue（ZD_RESOLVE_RUST / ZD_EXEC_RUST 任一开启即编译共享段；
 * resolve/exec 各自专属 glue 由子开关分别编译）
 * =========================================================================== */
#if defined(ZD_RESOLVE_RUST) || defined(ZD_EXEC_RUST) || defined(ZD_VSEAT_RUST)
_Static_assert(sizeof(struct zd_rs_bind_ent) == sizeof(struct bind_ent) &&
                   offsetof(struct zd_rs_bind_ent, guest) == offsetof(struct bind_ent, guest) &&
                   offsetof(struct zd_rs_bind_ent, host) == offsetof(struct bind_ent, host) &&
                   offsetof(struct zd_rs_bind_ent, fd) == offsetof(struct bind_ent, fd) &&
                   offsetof(struct zd_rs_bind_ent, kind) == offsetof(struct bind_ent, kind),
               "zd_rs_bind_ent must mirror struct bind_ent");
#if defined(__aarch64__)
_Static_assert(sizeof(struct zd_rs_stat) == sizeof(struct stat) &&
                   offsetof(struct zd_rs_stat, st_mode) == offsetof(struct stat, st_mode),
               "zd_rs_stat must mirror arm64 struct stat");
#endif

long zd_c_gate6(long nr, long a0, long a1, long a2, long a3, long a4, long a5)
{
    return gate6(nr, a0, a1, a2, a3, a4, a5);
}

/* Rust no_std staticlib 的 .eh_frame 引用该符号（panic=abort，从不展开）；空桩满足
 * BIND_NOW 加载期解析，不提供任何异常展开行为。 */
void rust_eh_personality(void)
{
}

void zd_c_abort(void)
{
    gate6(__NR_exit_group, 127, 0, 0, 0, 0, 0);
    for (;;) {
    }
}

void zd_c_stat_inc(int which)
{
    if (!g_stats_enabled) return;
    switch (which) {
    case 0: g_stats.resolve_calls++; break;
    case 1: g_stats.resolve_steps++; break;
    case 2: g_stats.symlinks++; break;
    case 3: g_stats.fd_lookups++; break;
    case 4: g_stats.policy_checks++; break;
    default: break;
    }
}

long zd_c_abi_const(int idx)
{
    switch (idx) {
    case ZD_RS_ABI_ZD_MAX_PATH: return (long)ZD_MAX_PATH;
    case ZD_RS_ABI_ZD_MAX_BINDS: return (long)ZD_MAX_BINDS;
    case ZD_RS_ABI_ZD_MAX_LINKS: return (long)ZD_MAX_LINKS;
    case ZD_RS_ABI_ZD_INTERNAL_FD_MIN: return (long)ZD_INTERNAL_FD_MIN;
    case ZD_RS_ABI_ZD_BIND_NORMAL: return (long)ZD_BIND_NORMAL;
    case ZD_RS_ABI_ZD_BIND_PROC: return (long)ZD_BIND_PROC;
    case ZD_RS_ABI_ZD_BIND_SYS: return (long)ZD_BIND_SYS;
    case ZD_RS_ABI_O_PATH: return (long)O_PATH;
    case ZD_RS_ABI_O_DIRECTORY: return (long)O_DIRECTORY;
    case ZD_RS_ABI_O_NOFOLLOW: return (long)O_NOFOLLOW;
    case ZD_RS_ABI_O_CLOEXEC: return (long)O_CLOEXEC;
    case ZD_RS_ABI_O_ACCMODE: return (long)O_ACCMODE;
    case ZD_RS_ABI_O_CREAT: return (long)O_CREAT;
    case ZD_RS_ABI_O_TRUNC: return (long)O_TRUNC;
    case ZD_RS_ABI_O_APPEND: return (long)O_APPEND;
    case ZD_RS_ABI_O_TMPFILE: return (long)O_TMPFILE;
    case ZD_RS_ABI_AT_FDCWD: return (long)AT_FDCWD;
    case ZD_RS_ABI_AT_SYMLINK_NOFOLLOW: return (long)AT_SYMLINK_NOFOLLOW;
    case ZD_RS_ABI_NR_OPENAT: return (long)__NR_openat;
    case ZD_RS_ABI_NR_CLOSE: return (long)__NR_close;
    case ZD_RS_ABI_NR_FSTAT: return (long)__NR_fstat;
    case ZD_RS_ABI_NR_READLINKAT: return (long)__NR_readlinkat;
    case ZD_RS_ABI_NR_NEWFSTATAT: return (long)__NR_newfstatat;
    case ZD_RS_ABI_NR_GETCWD: return (long)__NR_getcwd;
    case ZD_RS_ABI_NR_GETPID: return (long)__NR_getpid;
    case ZD_RS_ABI_NR_GETTID: return (long)__NR_gettid;
    case ZD_RS_ABI_ENOENT: return (long)ENOENT;
    case ZD_RS_ABI_EBADF: return (long)EBADF;
    case ZD_RS_ABI_EACCES: return (long)EACCES;
    case ZD_RS_ABI_ENXIO: return (long)ENXIO;
    case ZD_RS_ABI_ENAMETOOLONG: return (long)ENAMETOOLONG;
    case ZD_RS_ABI_ELOOP: return (long)ELOOP;
    case ZD_RS_ABI_EXDEV: return (long)EXDEV;
    case ZD_RS_ABI_EINVAL: return (long)EINVAL;
    case ZD_RS_ABI_EFAULT: return (long)EFAULT;
    case ZD_RS_ABI_EIO: return (long)EIO;
    case ZD_RS_ABI_EAGAIN: return (long)EAGAIN;
    case ZD_RS_ABI_SIZEOF_BIND_ENT: return (long)sizeof(struct zd_rs_bind_ent);
    case ZD_RS_ABI_OFF_BIND_ENT_FD: return (long)offsetof(struct zd_rs_bind_ent, fd);
    case ZD_RS_ABI_SIZEOF_STAT: return (long)sizeof(struct zd_rs_stat);
    case ZD_RS_ABI_OFF_STAT_MODE: return (long)offsetof(struct zd_rs_stat, st_mode);
    case ZD_RS_ABI_LEN_VSEAT_TTY_PATH: return (long)(sizeof(ZD_VSEAT_TTY_PATH) - 1);
    case ZD_RS_ABI_S_IFMT: return (long)S_IFMT;
    case ZD_RS_ABI_S_IFLNK: return (long)S_IFLNK;
    default: return -1;
    }
}

int zd_c_nbinds(void)
{
    return g_nbinds;
}

const struct zd_rs_bind_ent *zd_c_binds_ptr(void)
{
    return (const struct zd_rs_bind_ent *)g_binds;
}

void zd_c_ensure_bindfd(int idx)
{
    if (idx >= 0 && idx < g_nbinds) ensure_bindfd(&g_binds[idx]);
}

int zd_c_rootfd(void)
{
    return g_rootfd;
}

void zd_c_ensure_rootfd(void)
{
    ensure_rootfd();
}

const char *zd_c_root_host_ptr(void)
{
    return g_root_host;
}

const char *zd_c_guest_cwd_ptr(void)
{
    return g_guest_cwd;
}

const char *zd_c_guest_exe_ptr(void)
{
    return g_guest_exe;
}

char *zd_c_exec_exe_host_ptr(void)
{
    return g_exec_exe_host;
}

char *zd_c_exec_exe_guest_ptr(void)
{
    return g_exec_exe_guest;
}

int zd_c_is_internal_fd(int fd)
{
    return is_internal_fd(fd);
}

int zd_c_zfd_alive(int fd)
{
    return zfd_alive(fd);
}

int zd_c_vseat_fd_is_seat(int fd)
{
    return vseat_fd_is_seat(fd);
}

int zd_c_vseat_configured(void)
{
    return g_vseat.configured;
}

int zd_c_vseat_active_ok(void)
{
    return g_vseat.active && !g_vseat.failed;
}

int zd_c_zgetpid(void)
{
    return (int)gate6(ZD_NR_getpid, 0, 0, 0, 0, 0, 0);
}

int zd_c_zgettid(void)
{
    return (int)gate6(ZD_NR_gettid, 0, 0, 0, 0, 0, 0);
}

int zd_c_user_write(void *udst, const void *src, size_t len)
{
    return zdsv_user_write(udst, src, len);
}

#ifdef ZD_RESOLVE_RUST
/* oracle C 区保留锚点：把 36 个 *_oracle_c 入口钉进 used 表，防止 -O2 丢弃未被
 * 调用的 static 函数（oracle 源码保留编译，供差分/回溯对照；不参与分发路径）。 */
void (*const zd_resolve_oracle_anchor[])(void) __attribute__((used)) = {
    (void (*)(void))resolve_abs_ex_oracle_c,
    (void (*)(void))resolve_abs_oracle_c,
    (void (*)(void))fd_to_host_path_oracle_c,
    (void (*)(void))fd_proc_path_oracle_c,
    (void (*)(void))resolution_proc_path_oracle_c,
    (void (*)(void))open_pinned_final_oracle_c,
    (void (*)(void))open_final_atomic_oracle_c,
    (void (*)(void))final_is_symlink_at_oracle_c,
    (void (*)(void))fd_is_memfd_oracle_c,
    (void (*)(void))host_path_to_guest_oracle_c,
    (void (*)(void))capture_exec_guest_path_oracle_c,
    (void (*)(void))fd_to_guest_path_oracle_c,
    (void (*)(void))proc_comp_is_oracle_c,
    (void (*)(void))proc_parse_fd_digits_oracle_c,
    (void (*)(void))proc_fd_target_to_guest_oracle_c,
    (void (*)(void))proc_fd_guest_path_parse_oracle_c,
    (void (*)(void))proc_lex_trim_dots_oracle_c,
    (void (*)(void))proc_fd_readlink_view_oracle_c,
    (void (*)(void))proc_fd_dir_path_comp_is_magic_oracle_c,
    (void (*)(void))proc_fd_dir_comp_is_magic_oracle_c,
    (void (*)(void))proc_virtual_link_target_at_oracle_c,
    (void (*)(void))proc_virtual_readlink_try_oracle_c,
    (void (*)(void))cwd_to_guest_base_oracle_c,
    (void (*)(void))guest_abs_for_at_oracle_c,
    (void (*)(void))resolve_at_ex_flags_xdev_oracle_c,
    (void (*)(void))resolve_at_ex_flags_oracle_c,
    (void (*)(void))resolve_at_ex_oracle_c,
    (void (*)(void))resolve_at_oracle_c,
    (void (*)(void))guest_base_for_dirfd_oracle_c,
    (void (*)(void))guest_matches_bind_oracle_c,
    (void (*)(void))guest_is_under_any_bind_oracle_c,
    (void (*)(void))guest_mount_index_oracle_c,
    (void (*)(void))guest_is_bind_root_oracle_c,
    (void (*)(void))guest_path_from_resolution_oracle_c,
    (void (*)(void))resolve_rooted_ex_oracle_c,
    (void (*)(void))make_guest_abs_oracle_c,
};
#endif /* ZD_RESOLVE_RUST */

#ifdef ZD_EXEC_RUST
/* ===== M4 exec Rust 桥：C 引擎 exec 区态 -> Rust 的 glue =====
 * 独立开发声明：本段为本项目原创，不含对第三方源码的拷贝。
 * Rust 侧（rust/zd_sv/src/sys.rs）经 zd_c_exec_* / zd_c_aux_* / zd_c_uc_* 访问引擎
 * exec 区全局态与 ucontext；常量表与 zd_exec_bridge.h / exec_abi::EXEC_ABI_EXPECT 同序。 */
_Static_assert(sizeof(struct exec_region) == 16 && offsetof(struct exec_region, len) == 8,
               "zd exec_region layout");
_Static_assert(sizeof(struct zd_guest_sigaction) == 32, "zd guest_sigaction layout");
_Static_assert(sizeof(struct zd_ksigaction) == 32, "zd ksigaction layout");
_Static_assert(sizeof(stack_t) == 24 && offsetof(stack_t, ss_flags) == 8, "zd stack_t layout");
_Static_assert(sizeof(siginfo_t) == 128 && offsetof(siginfo_t, si_pid) == 16, "zd siginfo layout");
_Static_assert(sizeof(struct timespec) == 16, "zd timespec layout");

long zd_c_exec_abi_const(int idx)
{
    switch (idx) {
    case ZD_RS_EABI_ZD_MAX_PATH: return (long)(ZD_MAX_PATH);
    case ZD_RS_EABI_ZD_MAX_PHDR: return (long)(ZD_MAX_PHDR);
    case ZD_RS_EABI_ZD_MAX_EXEC_REGIONS: return (long)(ZD_MAX_EXEC_REGIONS);
    case ZD_RS_EABI_ZD_MAX_BASE_MAPS: return (long)(ZD_MAX_BASE_MAPS);
    case ZD_RS_EABI_ZD_MAX_RECLAIM_KEEP: return (long)(ZD_MAX_RECLAIM_KEEP);
    case ZD_RS_EABI_ZD_ELF_SPAN_MAX: return (long)(ZD_ELF_SPAN_MAX);
    case ZD_RS_EABI_ZD_MAX_TIMERS: return (long)(ZD_MAX_TIMERS);
    case ZD_RS_EABI_ZD_MAX_EXEC_VEC: return (long)(ZD_MAX_EXEC_VEC);
    case ZD_RS_EABI_ZD_MAX_EXEC_ITEMS: return (long)(ZD_MAX_EXEC_ITEMS);
    case ZD_RS_EABI_ZD_EXEC_STR_CAP: return (long)(ZD_EXEC_STR_CAP);
    case ZD_RS_EABI_ZD_MAX_SHEBANG_DEPTH: return (long)(ZD_MAX_SHEBANG_DEPTH);
    case ZD_RS_EABI_ZD_ELF_MACHINE: return (long)(ZD_ELF_MACHINE);
    case ZD_RS_EABI_SIZEOF_EHDR: return (long)(sizeof(Elf64_Ehdr));
    case ZD_RS_EABI_OFF_EHDR_ENTRY: return (long)(offsetof(Elf64_Ehdr, e_entry));
    case ZD_RS_EABI_OFF_EHDR_PHOFF: return (long)(offsetof(Elf64_Ehdr, e_phoff));
    case ZD_RS_EABI_OFF_EHDR_PHENTSIZE: return (long)(offsetof(Elf64_Ehdr, e_phentsize));
    case ZD_RS_EABI_OFF_EHDR_PHNUM: return (long)(offsetof(Elf64_Ehdr, e_phnum));
    case ZD_RS_EABI_SIZEOF_PHDR: return (long)(sizeof(Elf64_Phdr));
    case ZD_RS_EABI_OFF_PHDR_TYPE: return (long)(offsetof(Elf64_Phdr, p_type));
    case ZD_RS_EABI_OFF_PHDR_FLAGS: return (long)(offsetof(Elf64_Phdr, p_flags));
    case ZD_RS_EABI_OFF_PHDR_OFFSET: return (long)(offsetof(Elf64_Phdr, p_offset));
    case ZD_RS_EABI_OFF_PHDR_VADDR: return (long)(offsetof(Elf64_Phdr, p_vaddr));
    case ZD_RS_EABI_OFF_PHDR_FILESZ: return (long)(offsetof(Elf64_Phdr, p_filesz));
    case ZD_RS_EABI_OFF_PHDR_MEMSZ: return (long)(offsetof(Elf64_Phdr, p_memsz));
    case ZD_RS_EABI_OFF_PHDR_ALIGN: return (long)(offsetof(Elf64_Phdr, p_align));
    case ZD_RS_EABI_ELFCLASS64: return (long)(ELFCLASS64);
    case ZD_RS_EABI_ET_EXEC: return (long)(ET_EXEC);
    case ZD_RS_EABI_ET_DYN: return (long)(ET_DYN);
    case ZD_RS_EABI_PT_LOAD: return (long)(PT_LOAD);
    case ZD_RS_EABI_PT_INTERP: return (long)(PT_INTERP);
    case ZD_RS_EABI_PT_PHDR: return (long)(PT_PHDR);
    case ZD_RS_EABI_PF_X: return (long)(PF_X);
    case ZD_RS_EABI_PF_W: return (long)(PF_W);
    case ZD_RS_EABI_PF_R: return (long)(PF_R);
    case ZD_RS_EABI_EI_CLASS: return (long)(EI_CLASS);
    case ZD_RS_EABI_PROT_NONE: return (long)(PROT_NONE);
    case ZD_RS_EABI_PROT_READ: return (long)(PROT_READ);
    case ZD_RS_EABI_PROT_WRITE: return (long)(PROT_WRITE);
    case ZD_RS_EABI_PROT_EXEC: return (long)(PROT_EXEC);
    case ZD_RS_EABI_MAP_SHARED: return (long)(MAP_SHARED);
    case ZD_RS_EABI_MAP_PRIVATE: return (long)(MAP_PRIVATE);
    case ZD_RS_EABI_MAP_ANONYMOUS: return (long)(MAP_ANONYMOUS);
    case ZD_RS_EABI_MAP_FIXED_NOREPLACE: return (long)(MAP_FIXED_NOREPLACE);
    case ZD_RS_EABI_SEEK_SET: return (long)(SEEK_SET);
    case ZD_RS_EABI_SEEK_CUR: return (long)(SEEK_CUR);
    case ZD_RS_EABI_SEEK_END: return (long)(SEEK_END);
    case ZD_RS_EABI_NR_LSEEK: return (long)(__NR_lseek);
    case ZD_RS_EABI_NR_PREAD64: return (long)(__NR_pread64);
    case ZD_RS_EABI_NR_MMAP: return (long)(__NR_mmap);
    case ZD_RS_EABI_NR_MPROTECT: return (long)(__NR_mprotect);
    case ZD_RS_EABI_NR_MUNMAP: return (long)(__NR_munmap);
    case ZD_RS_EABI_NR_BRK: return (long)(__NR_brk);
    case ZD_RS_EABI_NR_GETRANDOM: return (long)(__NR_getrandom);
    case ZD_RS_EABI_NR_CLOCK_GETTIME: return (long)(__NR_clock_gettime);
    case ZD_RS_EABI_NR_OPENAT: return (long)(__NR_openat);
    case ZD_RS_EABI_NR_READ: return (long)(__NR_read);
    case ZD_RS_EABI_NR_CLOSE: return (long)(__NR_close);
    case ZD_RS_EABI_NR_GETDENTS64: return (long)(ZD_NR_getdents64);
    case ZD_RS_EABI_NR_TGKILL: return (long)(ZD_NR_tgkill);
    case ZD_RS_EABI_NR_GETPID: return (long)(ZD_NR_getpid);
    case ZD_RS_EABI_NR_GETTID: return (long)(ZD_NR_gettid);
    case ZD_RS_EABI_NR_NANOSLEEP: return (long)(__NR_nanosleep);
    case ZD_RS_EABI_NR_FUTEX: return (long)(__NR_futex);
    case ZD_RS_EABI_NR_WAITID: return (long)(__NR_waitid);
    case ZD_RS_EABI_NR_WAIT4: return (long)(__NR_wait4);
    case ZD_RS_EABI_NR_CLONE: return (long)(__NR_clone);
    case ZD_RS_EABI_NR_RT_SIGPROCMASK: return (long)(__NR_rt_sigprocmask);
    case ZD_RS_EABI_NR_RT_SIGACTION: return (long)(__NR_rt_sigaction);
    case ZD_RS_EABI_NR_SIGALTSTACK: return (long)(__NR_sigaltstack);
    case ZD_RS_EABI_NR_TIMER_DELETE: return (long)(__NR_timer_delete);
    case ZD_RS_EABI_NR_FACCESSAT2: return (long)(__NR_faccessat2);
    case ZD_RS_EABI_NR_FSTAT: return (long)(__NR_fstat);
    case ZD_RS_EABI_NR_FCNTL: return (long)(__NR_fcntl);
    case ZD_RS_EABI_NR_EXIT_GROUP: return (long)(__NR_exit_group);
    case ZD_RS_EABI_NR_EXIT: return (long)(ZD_NR_exit);
    case ZD_RS_EABI_NR_PROCESS_VM_READV: return (long)(__NR_process_vm_readv);
    case ZD_RS_EABI_NR_PROCESS_VM_WRITEV: return (long)(__NR_process_vm_writev);
    case ZD_RS_EABI_AT_FDCWD: return (long)(AT_FDCWD);
    case ZD_RS_EABI_O_RDONLY: return (long)(O_RDONLY);
    case ZD_RS_EABI_O_CLOEXEC: return (long)(O_CLOEXEC);
    case ZD_RS_EABI_O_NOFOLLOW: return (long)(O_NOFOLLOW);
    case ZD_RS_EABI_O_DIRECTORY: return (long)(O_DIRECTORY);
    case ZD_RS_EABI_O_NONBLOCK: return (long)(O_NONBLOCK);
    case ZD_RS_EABI_X_OK: return (long)(X_OK);
    case ZD_RS_EABI_AT_EMPTY_PATH: return (long)(AT_EMPTY_PATH);
    case ZD_RS_EABI_AT_EACCESS: return (long)(AT_EACCESS);
    case ZD_RS_EABI_S_IFMT: return (long)(S_IFMT);
    case ZD_RS_EABI_S_IFREG: return (long)(S_IFREG);
    case ZD_RS_EABI_S_IXUSR: return (long)(S_IXUSR);
    case ZD_RS_EABI_S_IXGRP: return (long)(S_IXGRP);
    case ZD_RS_EABI_S_IXOTH: return (long)(S_IXOTH);
    case ZD_RS_EABI_E2BIG: return (long)(E2BIG);
    case ZD_RS_EABI_ENOEXEC: return (long)(ENOEXEC);
    case ZD_RS_EABI_ECHILD: return (long)(ECHILD);
    case ZD_RS_EABI_EINTR: return (long)(EINTR);
    case ZD_RS_EABI_ESRCH: return (long)(ESRCH);
    case ZD_RS_EABI_EEXIST: return (long)(EEXIST);
    case ZD_RS_EABI_ENOMEM: return (long)(ENOMEM);
    case ZD_RS_EABI_ENOSYS: return (long)(ENOSYS);
    case ZD_RS_EABI_ENOENT: return (long)(ENOENT);
    case ZD_RS_EABI_EIO: return (long)(EIO);
    case ZD_RS_EABI_EACCES: return (long)(EACCES);
    case ZD_RS_EABI_EFAULT: return (long)(EFAULT);
    case ZD_RS_EABI_EPERM: return (long)(EPERM);
    case ZD_RS_EABI_EAGAIN: return (long)(EAGAIN);
    case ZD_RS_EABI_ELOOP: return (long)(ELOOP);
    case ZD_RS_EABI_EBADF: return (long)(EBADF);
    case ZD_RS_EABI_EINVAL: return (long)(EINVAL);
    case ZD_RS_EABI_AT_PHDR: return (long)(AT_PHDR);
    case ZD_RS_EABI_AT_PHENT: return (long)(AT_PHENT);
    case ZD_RS_EABI_AT_PHNUM: return (long)(AT_PHNUM);
    case ZD_RS_EABI_AT_PAGESZ: return (long)(AT_PAGESZ);
    case ZD_RS_EABI_AT_BASE: return (long)(AT_BASE);
    case ZD_RS_EABI_AT_FLAGS: return (long)(AT_FLAGS);
    case ZD_RS_EABI_AT_ENTRY: return (long)(AT_ENTRY);
    case ZD_RS_EABI_AT_UID: return (long)(AT_UID);
    case ZD_RS_EABI_AT_EUID: return (long)(AT_EUID);
    case ZD_RS_EABI_AT_GID: return (long)(AT_GID);
    case ZD_RS_EABI_AT_EGID: return (long)(AT_EGID);
    case ZD_RS_EABI_AT_PLATFORM: return (long)(AT_PLATFORM);
    case ZD_RS_EABI_AT_HWCAP: return (long)(AT_HWCAP);
    case ZD_RS_EABI_AT_CLKTCK: return (long)(AT_CLKTCK);
    case ZD_RS_EABI_AT_SECURE: return (long)(AT_SECURE);
    case ZD_RS_EABI_AT_RANDOM: return (long)(AT_RANDOM);
    case ZD_RS_EABI_AT_HWCAP2: return (long)(AT_HWCAP2);
    case ZD_RS_EABI_AT_EXECFN: return (long)(AT_EXECFN);
    case ZD_RS_EABI_AT_SYSINFO_EHDR: return (long)(AT_SYSINFO_EHDR);
    case ZD_RS_EABI_SIGCHLD: return (long)(SIGCHLD);
    case ZD_RS_EABI_SIGSYS: return (long)(SIGSYS);
    case ZD_RS_EABI_SIGKILL: return (long)(SIGKILL);
    case ZD_RS_EABI_SIGSTOP: return (long)(SIGSTOP);
    case ZD_RS_EABI_SIG_DFL: return (long)(SIG_DFL);
    case ZD_RS_EABI_SIG_IGN: return (long)(SIG_IGN);
    case ZD_RS_EABI_F_GETFD: return (long)(F_GETFD);
    case ZD_RS_EABI_FD_CLOEXEC: return (long)(FD_CLOEXEC);
    case ZD_RS_EABI_WEXITED: return (long)(WEXITED);
    case ZD_RS_EABI_WNOHANG: return (long)(WNOHANG);
    case ZD_RS_EABI_WNOWAIT: return (long)(WNOWAIT);
    case ZD_RS_EABI_P_PID: return (long)(P_PID);
    case ZD_RS_EABI_FUTEX_WAIT: return (long)(FUTEX_WAIT);
    case ZD_RS_EABI_FUTEX_WAKE: return (long)(FUTEX_WAKE);
    case ZD_RS_EABI_CLOCK_MONOTONIC: return (long)(CLOCK_MONOTONIC);
    case ZD_RS_EABI_SS_DISABLE: return (long)(SS_DISABLE);
    case ZD_RS_EABI_SIG_SETMASK: return (long)(SIG_SETMASK);
    case ZD_RS_EABI_SIZEOF_EXEC_REGION: return (long)(sizeof(struct exec_region));
    case ZD_RS_EABI_OFF_EXEC_REGION_LEN: return (long)(offsetof(struct exec_region, len));
    case ZD_RS_EABI_SIZEOF_GUEST_SIGACT: return (long)(sizeof(struct zd_guest_sigaction));
    case ZD_RS_EABI_SIZEOF_KSIGACTION: return (long)(sizeof(struct zd_ksigaction));
    case ZD_RS_EABI_SIZEOF_STACK_T: return (long)(sizeof(stack_t));
    case ZD_RS_EABI_OFF_STACK_T_FLAGS: return (long)(offsetof(stack_t, ss_flags));
    case ZD_RS_EABI_SIZEOF_SIGINFO: return (long)(sizeof(siginfo_t));
    case ZD_RS_EABI_OFF_SIGINFO_PID: return (long)(offsetof(siginfo_t, si_pid));
    case ZD_RS_EABI_SIZEOF_TIMESPEC: return (long)(sizeof(struct timespec));
    case ZD_RS_EABI_SIZEOF_STAT: return (long)(sizeof(struct stat));
    case ZD_RS_EABI_OFF_STAT_MODE: return (long)(offsetof(struct stat, st_mode));
    case ZD_RS_EABI_OFF_STAT_UID: return (long)(offsetof(struct stat, st_uid));
    case ZD_RS_EABI_OFF_STAT_GID: return (long)(offsetof(struct stat, st_gid));
    case ZD_RS_EABI_SIZEOF_IOVEC_U: return (long)(sizeof(struct zdsv_iovec_u));
    case ZD_RS_EABI_SIZEOF_PLAT: return (long)(sizeof(ZD_PLATFORM));
    case ZD_RS_EABI_SIZEOF_DIRENT64: return (long)(sizeof(struct zd_dirent64));
    case ZD_RS_EABI_OFF_DIRENT64_RECLEN: return (long)(offsetof(struct zd_dirent64, d_reclen));
    case ZD_RS_EABI_OFF_DIRENT64_NAME: return (long)(offsetof(struct zd_dirent64, d_name));
    default: return -1;
    }
}

int *zd_c_exec_nregions_ptr(void) { return &g_exec_nregions; }
struct exec_region *zd_c_exec_regions_ptr(void) { return g_exec_regions; }
struct exec_region *zd_c_exec_stack_region_ptr(void) { return &g_exec_stack_region; }
uint64_t *zd_c_pending_stack_addr_ptr(void) { return &g_pending_stack_addr; }
uint64_t *zd_c_pending_stack_len_ptr(void) { return &g_pending_stack_len; }
struct exec_region *zd_c_base_maps_ptr(void) { return g_base_maps; }
int *zd_c_nbase_maps_ptr(void) { return &g_nbase_maps; }
int *zd_c_base_maps_ready_ptr(void) { return &g_base_maps_ready; }
int *zd_c_base_maps_overflow_ptr(void) { return &g_base_maps_overflow; }
uint64_t *zd_c_base_brk_ptr(void) { return &g_base_brk; }
int *zd_c_base_brk_valid_ptr(void) { return &g_base_brk_valid; }
struct exec_region *zd_c_reclaim_keep_ptr(void) { return g_reclaim_keep; }
int *zd_c_reclaim_nkeep_ptr(void) { return &g_reclaim_nkeep; }
uint64_t *zd_c_exec_kill_owner_ptr(void) { return (uint64_t *)(void *)&g_exec_kill_owner; }
int *zd_c_exec_lock_owner_ptr(void) { return (int *)(void *)&g_exec_lock_owner; }
uintptr_t *zd_c_exec_notify_page_ptr(void) { return (uintptr_t *)(void *)&g_exec_notify_page; }
int *zd_c_exec_notify_active_ptr(void) { return &g_exec_notify_active; }
int *zd_c_spawn_child_ptr(void) { return &g_spawn_child; }
char *zd_c_exec_arg_buf_ptr(void) { return g_exec_arg_buf; }
const char **zd_c_exec_argv_copy_ptr(void) { return (const char **)g_exec_argv_copy; }
const char **zd_c_exec_env_copy_ptr(void) { return (const char **)g_exec_env_copy; }
uint64_t *zd_c_exec_new_argv_ptr(void) { return g_exec_new_argv; }
uint64_t *zd_c_exec_new_env_ptr(void) { return g_exec_new_env; }
char **zd_c_exec_shebang_row_ptr(int depth)
{
    if (depth < 0 || depth > ZD_MAX_SHEBANG_DEPTH) return NULL;
    return g_exec_shebang_argv[depth];
}
unsigned char *zd_c_random_ptr(void) { return g_random; }
unsigned long zd_c_aux_pagesz(void) { return (unsigned long)g_pagesz; }
unsigned long zd_c_aux_hwcap(void) { return (unsigned long)g_hwcap; }
unsigned long zd_c_aux_hwcap2(void) { return (unsigned long)g_hwcap2; }
unsigned long zd_c_aux_clktck(void) { return (unsigned long)g_clktck; }
unsigned long zd_c_aux_sysinfo_ehdr(void) { return (unsigned long)g_sysinfo_ehdr; }
unsigned long zd_c_aux_uid(void) { return (unsigned long)g_uid; }
unsigned long zd_c_aux_euid(void) { return (unsigned long)g_euid; }
unsigned long zd_c_aux_gid(void) { return (unsigned long)g_gid; }
unsigned long zd_c_aux_egid(void) { return (unsigned long)g_egid; }
struct zd_guest_sigaction *zd_c_guest_sigacts_ptr(void) { return g_guest_sigacts; }
int *zd_c_ntimers_ptr(void) { return &g_ntimers; }
int *zd_c_timer_ids_ptr(void) { return g_timer_ids; }
char *zd_c_guest_exe_mut_ptr(void) { return g_guest_exe; }

unsigned long zd_c_addr_gate_start(void) { return (unsigned long)(uintptr_t)&zdsv_gate_start; }
unsigned long zd_c_addr_gate_end(void) { return (unsigned long)(uintptr_t)&zdsv_gate_end_sym; }
unsigned long zd_c_addr_sigsys_handler(void) { return (unsigned long)(uintptr_t)&sigsys_handler; }
unsigned long zd_c_addr_exec_trampoline(void) { return (unsigned long)(uintptr_t)&zdsv_exec_trampoline; }

void zd_c_vseat_seat_pre_exec(void) { vseat_seat_pre_exec(); }
void zd_c_vseat_seat_remap_after_exec(void) { vseat_seat_remap_after_exec(); }

void zd_c_uc_set_sp(void *ucp, uint64_t sp)
{
    ucontext_t *uc = (ucontext_t *)ucp;
#if defined(__aarch64__)
    uc->uc_mcontext.sp = sp;
#else
    uc->uc_mcontext.gregs[REG_RSP] = (greg_t)sp;
#endif
}

void zd_c_uc_set_pc(void *ucp, uint64_t pc)
{
    ucontext_t *uc = (ucontext_t *)ucp;
#if defined(__aarch64__)
    uc->uc_mcontext.pc = pc;
#else
    uc->uc_mcontext.gregs[REG_RIP] = (greg_t)pc;
#endif
}

/* exec oracle 区保留锚点：把 50 个 *_oracle_c 入口钉进 used 表，防止 -O2 丢弃未被
 * 调用的 static 函数（oracle 源码保留编译，供差分/回溯对照；不参与分发路径）。 */
void (*const zd_exec_oracle_anchor[])(void) __attribute__((used)) = {
    (void (*)(void))zdsv_user_strcpy_oracle_c,
    (void (*)(void))zdsv_copy_user_vec_oracle_c,
    (void (*)(void))pread_exact_oracle_c,
    (void (*)(void))open_guest_file_follow_oracle_c,
    (void (*)(void))parse_elf_fd_oracle_c,
    (void (*)(void))map_parsed_elf_oracle_c,
    (void (*)(void))unmap_exec_regions_oracle_c,
    (void (*)(void))hex_val_oracle_c,
    (void (*)(void))maps_line_guest_target_oracle_c,
    (void (*)(void))find_first_guest_mapping_oracle_c,
    (void (*)(void))unmap_guest_file_mappings_oracle_c,
    (void (*)(void))scan_self_maps_oracle_c,
    (void (*)(void))maps_line_range_oracle_c,
    (void (*)(void))base_snap_cb_oracle_c,
    (void (*)(void))snapshot_base_maps_oracle_c,
    (void (*)(void))range_overlaps_list_oracle_c,
    (void (*)(void))find_addr_cb_oracle_c,
    (void (*)(void))find_mapping_containing_oracle_c,
    (void (*)(void))current_thread_pointer_oracle_c,
    (void (*)(void))map_path_has_prefix_oracle_c,
    (void (*)(void))guest_map_reclaimable_path_oracle_c,
    (void (*)(void))guest_map_find_cb_oracle_c,
    (void (*)(void))reclaim_guest_anon_mappings_oracle_c,
    (void (*)(void))zgettid_oracle_c,
    (void (*)(void))exec_lock_acquire_oracle_c,
    (void (*)(void))exec_lock_release_oracle_c,
    (void (*)(void))exec_lock_reset_after_exec_oracle_c,
    (void (*)(void))parse_tid_name_oracle_c,
    (void (*)(void))task_is_zombie_oracle_c,
    (void (*)(void))scan_task_tids_oracle_c,
    (void (*)(void))terminate_other_threads_oracle_c,
    (void (*)(void))has_prefix_oracle_c,
    (void (*)(void))push_bytes_oracle_c,
    (void (*)(void))read_shebang_oracle_c,
    (void (*)(void))zd_notify_exec_parent_oracle_c,
    (void (*)(void))zd_close_cloexec_fds_oracle_c,
    (void (*)(void))zd_force_sigsys_unblocked_oracle_c,
    (void (*)(void))zd_reset_guest_signals_oracle_c,
    (void (*)(void))zd_mix64_oracle_c,
    (void (*)(void))refresh_exec_random_oracle_c,
    (void (*)(void))exec_mode_bits_ok_oracle_c,
    (void (*)(void))check_exec_permission_fd_oracle_c,
    (void (*)(void))do_execve_fd_oracle_c,
    (void (*)(void))do_execve_path_depth_oracle_c,
    (void (*)(void))zd_exec_success_oracle_c,
    (void (*)(void))zd_exec_success_trampoline_oracle_c,
    (void (*)(void))set_saved_sp_oracle_c,
    (void (*)(void))emulate_vfork_clone_oracle_c,
};
#endif /* ZD_EXEC_RUST */

#ifdef ZD_VSEAT_RUST
/* ===== M4.45 vseat guest 桥 Rust glue：C 引擎虚席宿主态/共享页/环境 =====
 * 独立开发声明：本段为本项目原创，不含对第三方源码的拷贝。
 * Rust 侧（rust/zd_sv/src/sys.rs）经 zd_c_vabi_const / zd_c_vseat_field* /
 * zd_c_vseat_getenv/unsetenv / zd_c_uc_sigmask_get 访问引擎态；常量表与
 * zd_vseat_bridge.h / vseat_abi::VSEAT_ABI_EXPECT 同序。 */
_Static_assert(sizeof(struct stat) == 128 &&
                   offsetof(struct stat, st_mode) == 16 &&
                   offsetof(struct stat, st_dev) == 0 &&
                   offsetof(struct stat, st_ino) == 8 &&
                   offsetof(struct stat, st_nlink) == 20 &&
                   offsetof(struct stat, st_uid) == 24 &&
                   offsetof(struct stat, st_gid) == 28 &&
                   offsetof(struct stat, st_rdev) == 32 &&
                   offsetof(struct stat, st_blksize) == 56,
               "zd vseat stat layout");
_Static_assert(sizeof(struct zd_vseat_termios) == 36 &&
                   offsetof(struct zd_vseat_termios, lflag) == 12 &&
                   offsetof(struct zd_vseat_termios, cc) == 17,
               "zd vseat termios layout");
_Static_assert(sizeof(struct zd_vseat_winsize) == 8, "zd vseat winsize layout");
_Static_assert(sizeof(struct zd_vseat_statx) == 256 &&
                   offsetof(struct zd_vseat_statx, stx_mask) == 0 &&
                   offsetof(struct zd_vseat_statx, stx_blksize) == 4 &&
                   offsetof(struct zd_vseat_statx, stx_nlink) == 16 &&
                   offsetof(struct zd_vseat_statx, stx_uid) == 20 &&
                   offsetof(struct zd_vseat_statx, stx_gid) == 24 &&
                   offsetof(struct zd_vseat_statx, stx_mode) == 28 &&
                   offsetof(struct zd_vseat_statx, stx_ino) == 32 &&
                   offsetof(struct zd_vseat_statx, stx_rdev_major) == 128 &&
                   offsetof(struct zd_vseat_statx, stx_rdev_minor) == 132 &&
                   offsetof(struct zd_vseat_statx, stx_dev_major) == 136 &&
                   offsetof(struct zd_vseat_statx, stx_dev_minor) == 140,
               "zd vseat statx layout");
_Static_assert(sizeof(struct zd_vseat_pollfd) == 8 &&
                   offsetof(struct zd_vseat_pollfd, fd) == 0 &&
                   offsetof(struct zd_vseat_pollfd, events) == 4 &&
                   offsetof(struct zd_vseat_pollfd, revents) == 6,
               "zd vseat pollfd layout");
_Static_assert(sizeof(struct zd_vseat_timespec) == 16 &&
                   offsetof(struct zd_vseat_timespec, tv_sec) == 0 &&
                   offsetof(struct zd_vseat_timespec, tv_nsec) == 8,
               "zd vseat timespec layout");
_Static_assert(sizeof(struct zd_vseat_epoll_event) == ZD_VSEAT_EPOLL_EVENT_SIZE &&
                   offsetof(struct zd_vseat_epoll_event, events) == 0 &&
                   offsetof(struct zd_vseat_epoll_event, data) == 8,
               "zd vseat epoll_event layout");
_Static_assert(sizeof(struct zd_vseat_dirent64) == 24 &&
                   offsetof(struct zd_vseat_dirent64, d_reclen) == 16 &&
                   offsetof(struct zd_vseat_dirent64, d_name) == 19,
               "zd vseat dirent64 layout");
_Static_assert(ZD_VSEAT_OFF_WINSIZE - ZD_VSEAT_OFF_TERMIOS == 40 &&
                   ZD_VSEAT_OFF_FG_PGID - ZD_VSEAT_OFF_TERMIOS == 48 &&
                   ZD_VSEAT_OFF_FLUSH_SEQ - ZD_VSEAT_OFF_TERMIOS == 52,
               "zd vseat state-snapshot relative offsets");

long zd_c_vabi_const(int idx)
{
    switch (idx) {
    case ZD_RS_VABI_ZD_VSEAT_MAGIC_STRLEN: return (long)(sizeof(ZD_VSEAT_MAGIC) - 1);
    case ZD_RS_VABI_ZD_VSEAT_MAGIC_SIZE: return (long)(ZD_VSEAT_MAGIC_SIZE);
    case ZD_RS_VABI_ZD_VSEAT_VERSION: return (long)(ZD_VSEAT_VERSION);
    case ZD_RS_VABI_ZD_VSEAT_PAGE_SIZE: return (long)(ZD_VSEAT_PAGE_SIZE);
    case ZD_RS_VABI_ZD_VSEAT_FD: return (long)(ZD_VSEAT_FD);
    case ZD_RS_VABI_ZD_VSEAT_TTY_MAJOR: return (long)(ZD_VSEAT_TTY_MAJOR);
    case ZD_RS_VABI_ZD_VSEAT_TTY_MINOR: return (long)(ZD_VSEAT_TTY_MINOR);
    case ZD_RS_VABI_ZD_VSEAT_ST_DEV: return (long)(ZD_VSEAT_ST_DEV);
    case ZD_RS_VABI_ZD_VSEAT_ST_INO: return (long)(ZD_VSEAT_ST_INO);
    case ZD_RS_VABI_OFF_MAGIC: return (long)(ZD_VSEAT_OFF_MAGIC);
    case ZD_RS_VABI_OFF_VERSION: return (long)(ZD_VSEAT_OFF_VERSION);
    case ZD_RS_VABI_OFF_PAGE_SIZE: return (long)(ZD_VSEAT_OFF_PAGE_SIZE);
    case ZD_RS_VABI_OFF_SEQ: return (long)(ZD_VSEAT_OFF_SEQ);
    case ZD_RS_VABI_OFF_LOCK: return (long)(ZD_VSEAT_OFF_LOCK);
    case ZD_RS_VABI_OFF_TERMIOS: return (long)(ZD_VSEAT_OFF_TERMIOS);
    case ZD_RS_VABI_OFF_WINSIZE: return (long)(ZD_VSEAT_OFF_WINSIZE);
    case ZD_RS_VABI_OFF_FG_PGID: return (long)(ZD_VSEAT_OFF_FG_PGID);
    case ZD_RS_VABI_OFF_FLUSH_SEQ: return (long)(ZD_VSEAT_OFF_FLUSH_SEQ);
    case ZD_RS_VABI_OFF_HOST_PID: return (long)(ZD_VSEAT_OFF_HOST_PID);
    case ZD_RS_VABI_OFF_GUEST_PID: return (long)(ZD_VSEAT_OFF_GUEST_PID);
    case ZD_RS_VABI_OFF_EOF_SEQ: return (long)(ZD_VSEAT_OFF_EOF_SEQ);
    case ZD_RS_VABI_OFF_EOF_ACK: return (long)(ZD_VSEAT_OFF_EOF_ACK);
    case ZD_RS_VABI_OFF_OUTPUT_FLUSH_SEQ: return (long)(ZD_VSEAT_OFF_OUTPUT_FLUSH_SEQ);
    case ZD_RS_VABI_OFF_OUTPUT_FLUSH_ACK: return (long)(ZD_VSEAT_OFF_OUTPUT_FLUSH_ACK);
    case ZD_RS_VABI_OFF_DRAIN_SEQ: return (long)(ZD_VSEAT_OFF_DRAIN_SEQ);
    case ZD_RS_VABI_OFF_DRAIN_ACK: return (long)(ZD_VSEAT_OFF_DRAIN_ACK);
    case ZD_RS_VABI_OFF_OUTPUT_FLOW: return (long)(ZD_VSEAT_OFF_OUTPUT_FLOW);
    case ZD_RS_VABI_OFF_PENDING_LEN: return (long)(ZD_VSEAT_OFF_PENDING_LEN);
    case ZD_RS_VABI_ZD_VSEAT_CONTROL_END: return (long)(ZD_VSEAT_CONTROL_END);
    case ZD_RS_VABI_ZD_VSEAT_EOF_FIELDS_SIZE: return (long)(ZD_VSEAT_EOF_FIELDS_SIZE);
    case ZD_RS_VABI_ZD_VSEAT_TERMIOS_SIZE: return (long)(ZD_VSEAT_TERMIOS_SIZE);
    case ZD_RS_VABI_ZD_VSEAT_WINSIZE_SIZE: return (long)(ZD_VSEAT_WINSIZE_SIZE);
    case ZD_RS_VABI_VINTR: return (long)(ZD_VSEAT_VINTR);
    case ZD_RS_VABI_VQUIT: return (long)(ZD_VSEAT_VQUIT);
    case ZD_RS_VABI_VERASE: return (long)(ZD_VSEAT_VERASE);
    case ZD_RS_VABI_VKILL: return (long)(ZD_VSEAT_VKILL);
    case ZD_RS_VABI_VEOF: return (long)(ZD_VSEAT_VEOF);
    case ZD_RS_VABI_VTIME: return (long)(ZD_VSEAT_VTIME);
    case ZD_RS_VABI_VMIN: return (long)(ZD_VSEAT_VMIN);
    case ZD_RS_VABI_VSUSP: return (long)(ZD_VSEAT_VSUSP);
    case ZD_RS_VABI_VEOL: return (long)(ZD_VSEAT_VEOL);
    case ZD_RS_VABI_VREPRINT: return (long)(ZD_VSEAT_VREPRINT);
    case ZD_RS_VABI_VWERASE: return (long)(ZD_VSEAT_VWERASE);
    case ZD_RS_VABI_VLNEXT: return (long)(ZD_VSEAT_VLNEXT);
    case ZD_RS_VABI_VEOL2: return (long)(ZD_VSEAT_VEOL2);
    case ZD_RS_VABI_ICRNL: return (long)(ZD_VSEAT_ICRNL);
    case ZD_RS_VABI_IXON: return (long)(ZD_VSEAT_IXON);
    case ZD_RS_VABI_IXOFF: return (long)(ZD_VSEAT_IXOFF);
    case ZD_RS_VABI_IUTF8: return (long)(ZD_VSEAT_IUTF8);
    case ZD_RS_VABI_OPOST: return (long)(ZD_VSEAT_OPOST);
    case ZD_RS_VABI_ONLCR: return (long)(ZD_VSEAT_ONLCR);
    case ZD_RS_VABI_ISIG: return (long)(ZD_VSEAT_ISIG);
    case ZD_RS_VABI_ICANON: return (long)(ZD_VSEAT_ICANON);
    case ZD_RS_VABI_ECHO: return (long)(ZD_VSEAT_ECHO);
    case ZD_RS_VABI_ECHOE: return (long)(ZD_VSEAT_ECHOE);
    case ZD_RS_VABI_ECHOK: return (long)(ZD_VSEAT_ECHOK);
    case ZD_RS_VABI_ECHONL: return (long)(ZD_VSEAT_ECHONL);
    case ZD_RS_VABI_NOFLSH: return (long)(ZD_VSEAT_NOFLSH);
    case ZD_RS_VABI_TOSTOP: return (long)(ZD_VSEAT_TOSTOP);
    case ZD_RS_VABI_ECHOCTL: return (long)(ZD_VSEAT_ECHOCTL);
    case ZD_RS_VABI_ECHOKE: return (long)(ZD_VSEAT_ECHOKE);
    case ZD_RS_VABI_IEXTEN: return (long)(ZD_VSEAT_IEXTEN);
    case ZD_RS_VABI_SIZEOF_TERMIOS: return (long)(sizeof(struct zd_vseat_termios));
    case ZD_RS_VABI_OFF_TERMIOS_LFLAG: return (long)(offsetof(struct zd_vseat_termios, lflag));
    case ZD_RS_VABI_OFF_TERMIOS_CC: return (long)(offsetof(struct zd_vseat_termios, cc));
    case ZD_RS_VABI_SIZEOF_WINSIZE: return (long)(sizeof(struct zd_vseat_winsize));
    case ZD_RS_VABI_SIZEOF_STATX: return (long)(sizeof(struct zd_vseat_statx));
    case ZD_RS_VABI_OFF_STATX_MASK: return (long)(offsetof(struct zd_vseat_statx, stx_mask));
    case ZD_RS_VABI_OFF_STATX_BLKSIZE: return (long)(offsetof(struct zd_vseat_statx, stx_blksize));
    case ZD_RS_VABI_OFF_STATX_NLINK: return (long)(offsetof(struct zd_vseat_statx, stx_nlink));
    case ZD_RS_VABI_OFF_STATX_UID: return (long)(offsetof(struct zd_vseat_statx, stx_uid));
    case ZD_RS_VABI_OFF_STATX_GID: return (long)(offsetof(struct zd_vseat_statx, stx_gid));
    case ZD_RS_VABI_OFF_STATX_MODE: return (long)(offsetof(struct zd_vseat_statx, stx_mode));
    case ZD_RS_VABI_OFF_STATX_INO: return (long)(offsetof(struct zd_vseat_statx, stx_ino));
    case ZD_RS_VABI_OFF_STATX_RDEV_MAJOR: return (long)(offsetof(struct zd_vseat_statx, stx_rdev_major));
    case ZD_RS_VABI_OFF_STATX_RDEV_MINOR: return (long)(offsetof(struct zd_vseat_statx, stx_rdev_minor));
    case ZD_RS_VABI_OFF_STATX_DEV_MAJOR: return (long)(offsetof(struct zd_vseat_statx, stx_dev_major));
    case ZD_RS_VABI_OFF_STATX_DEV_MINOR: return (long)(offsetof(struct zd_vseat_statx, stx_dev_minor));
    case ZD_RS_VABI_SIZEOF_STAT: return (long)(sizeof(struct stat));
    case ZD_RS_VABI_OFF_STAT_DEV: return (long)(offsetof(struct stat, st_dev));
    case ZD_RS_VABI_OFF_STAT_INO: return (long)(offsetof(struct stat, st_ino));
    case ZD_RS_VABI_OFF_STAT_MODE: return (long)(offsetof(struct stat, st_mode));
    case ZD_RS_VABI_OFF_STAT_NLINK: return (long)(offsetof(struct stat, st_nlink));
    case ZD_RS_VABI_OFF_STAT_UID: return (long)(offsetof(struct stat, st_uid));
    case ZD_RS_VABI_OFF_STAT_GID: return (long)(offsetof(struct stat, st_gid));
    case ZD_RS_VABI_OFF_STAT_RDEV: return (long)(offsetof(struct stat, st_rdev));
    case ZD_RS_VABI_OFF_STAT_BLKSIZE: return (long)(offsetof(struct stat, st_blksize));
    case ZD_RS_VABI_SIZEOF_POLLFD: return (long)(sizeof(struct zd_vseat_pollfd));
    case ZD_RS_VABI_OFF_POLLFD_FD: return (long)(offsetof(struct zd_vseat_pollfd, fd));
    case ZD_RS_VABI_OFF_POLLFD_EVENTS: return (long)(offsetof(struct zd_vseat_pollfd, events));
    case ZD_RS_VABI_OFF_POLLFD_REVENTS: return (long)(offsetof(struct zd_vseat_pollfd, revents));
    case ZD_RS_VABI_SIZEOF_TIMESPEC_L: return (long)(sizeof(struct zd_vseat_timespec));
    case ZD_RS_VABI_OFF_TS_SEC: return (long)(offsetof(struct zd_vseat_timespec, tv_sec));
    case ZD_RS_VABI_OFF_TS_NSEC: return (long)(offsetof(struct zd_vseat_timespec, tv_nsec));
    case ZD_RS_VABI_SIZEOF_EPOLL_EVENT: return (long)(sizeof(struct zd_vseat_epoll_event));
    case ZD_RS_VABI_OFF_EPOLL_EVENT_EVENTS: return (long)(offsetof(struct zd_vseat_epoll_event, events));
    case ZD_RS_VABI_OFF_EPOLL_EVENT_DATA: return (long)(offsetof(struct zd_vseat_epoll_event, data));
    case ZD_RS_VABI_SIZEOF_DIRENT64: return (long)(sizeof(struct zd_vseat_dirent64));
    case ZD_RS_VABI_OFF_DIRENT64_RECLEN: return (long)(offsetof(struct zd_vseat_dirent64, d_reclen));
    case ZD_RS_VABI_OFF_DIRENT64_NAME: return (long)(offsetof(struct zd_vseat_dirent64, d_name));
    case ZD_RS_VABI_SIZEOF_IOVEC: return (long)(sizeof(struct iovec));
    case ZD_RS_VABI_OFF_IOVEC_BASE: return (long)(offsetof(struct iovec, iov_base));
    case ZD_RS_VABI_OFF_IOVEC_LEN: return (long)(offsetof(struct iovec, iov_len));
    case ZD_RS_VABI_SIZEOF_ULONG: return (long)(sizeof(unsigned long));
    case ZD_RS_VABI_OFF_UCONTEXT_SIGMASK: return (long)(offsetof(ucontext_t, uc_sigmask));
    case ZD_RS_VABI_EPERM: return (long)(EPERM);
    case ZD_RS_VABI_ENOENT: return (long)(ENOENT);
    case ZD_RS_VABI_ESRCH: return (long)(ESRCH);
    case ZD_RS_VABI_EINTR: return (long)(EINTR);
    case ZD_RS_VABI_EIO: return (long)(EIO);
    case ZD_RS_VABI_ENXIO: return (long)(ENXIO);
    case ZD_RS_VABI_EBADF: return (long)(EBADF);
    case ZD_RS_VABI_EAGAIN: return (long)(EAGAIN);
    case ZD_RS_VABI_EWOULDBLOCK: return (long)(EWOULDBLOCK);
    case ZD_RS_VABI_EFAULT: return (long)(EFAULT);
    case ZD_RS_VABI_EBUSY: return (long)(EBUSY);
    case ZD_RS_VABI_ENOTDIR: return (long)(ENOTDIR);
    case ZD_RS_VABI_EINVAL: return (long)(EINVAL);
    case ZD_RS_VABI_ENOTTY: return (long)(ENOTTY);
    case ZD_RS_VABI_ENAMETOOLONG: return (long)(ENAMETOOLONG);
    case ZD_RS_VABI_EOPNOTSUPP: return (long)(EOPNOTSUPP);
    case ZD_RS_VABI_O_RDONLY: return (long)(O_RDONLY);
    case ZD_RS_VABI_O_RDWR: return (long)(O_RDWR);
    case ZD_RS_VABI_O_CREAT: return (long)(O_CREAT);
    case ZD_RS_VABI_O_EXCL: return (long)(O_EXCL);
    case ZD_RS_VABI_O_NONBLOCK: return (long)(O_NONBLOCK);
    case ZD_RS_VABI_O_DIRECTORY: return (long)(O_DIRECTORY);
    case ZD_RS_VABI_O_NOFOLLOW: return (long)(O_NOFOLLOW);
    case ZD_RS_VABI_O_CLOEXEC: return (long)(O_CLOEXEC);
    case ZD_RS_VABI_AT_FDCWD: return (long)(AT_FDCWD);
    case ZD_RS_VABI_F_GETFL: return (long)(F_GETFL);
    case ZD_RS_VABI_F_DUPFD: return (long)(F_DUPFD);
    case ZD_RS_VABI_F_DUPFD_CLOEXEC: return (long)(F_DUPFD_CLOEXEC);
    case ZD_RS_VABI_TCGETS: return (long)(TCGETS);
    case ZD_RS_VABI_TCSETS: return (long)(TCSETS);
    case ZD_RS_VABI_TCSETSW: return (long)(TCSETSW);
    case ZD_RS_VABI_TCSETSF: return (long)(TCSETSF);
    case ZD_RS_VABI_TIOCGWINSZ: return (long)(TIOCGWINSZ);
    case ZD_RS_VABI_TIOCSWINSZ: return (long)(TIOCSWINSZ);
    case ZD_RS_VABI_TIOCGPGRP: return (long)(TIOCGPGRP);
    case ZD_RS_VABI_TIOCSPGRP: return (long)(TIOCSPGRP);
    case ZD_RS_VABI_TIOCGSID: return (long)(TIOCGSID);
    case ZD_RS_VABI_TIOCSCTTY: return (long)(TIOCSCTTY);
    case ZD_RS_VABI_TIOCGPTN: return (long)(TIOCGPTN);
    case ZD_RS_VABI_TIOCSPTLCK: return (long)(TIOCSPTLCK);
    case ZD_RS_VABI_FIONREAD: return (long)(FIONREAD);
    case ZD_RS_VABI_FIONBIO: return (long)(FIONBIO);
    case ZD_RS_VABI_FIOASYNC: return (long)(FIOASYNC);
    case ZD_RS_VABI_FIOCLEX: return (long)(FIOCLEX);
    case ZD_RS_VABI_FIONCLEX: return (long)(FIONCLEX);
    case ZD_RS_VABI_TCFLSH: return (long)(TCFLSH);
    case ZD_RS_VABI_TCSBRK: return (long)(TCSBRK);
    case ZD_RS_VABI_TCXONC: return (long)(TCXONC);
    case ZD_RS_VABI_TCOOFF: return (long)(TCOOFF);
    case ZD_RS_VABI_TCOON: return (long)(TCOON);
    case ZD_RS_VABI_TCIOFF: return (long)(TCIOFF);
    case ZD_RS_VABI_TCION: return (long)(TCION);
    case ZD_RS_VABI_SIGTTIN: return (long)(SIGTTIN);
    case ZD_RS_VABI_SIGTTOU: return (long)(SIGTTOU);
    case ZD_RS_VABI_SIGWINCH: return (long)(SIGWINCH);
    case ZD_RS_VABI_SIGSYS: return (long)(SIGSYS);
    case ZD_RS_VABI_SIG_IGN: return (long)(SIG_IGN);
    case ZD_RS_VABI_CLOCK_MONOTONIC: return (long)(CLOCK_MONOTONIC);
    case ZD_RS_VABI_PROT_READ: return (long)(PROT_READ);
    case ZD_RS_VABI_PROT_WRITE: return (long)(PROT_WRITE);
    case ZD_RS_VABI_MAP_SHARED: return (long)(MAP_SHARED);
    case ZD_RS_VABI_MAP_PRIVATE: return (long)(MAP_PRIVATE);
    case ZD_RS_VABI_MAP_ANONYMOUS: return (long)(MAP_ANONYMOUS);
    case ZD_RS_VABI_MSG_DONTWAIT: return (long)(MSG_DONTWAIT);
    case ZD_RS_VABI_POLLIN: return (long)(POLLIN);
    case ZD_RS_VABI_POLLPRI: return (long)(POLLPRI);
    case ZD_RS_VABI_POLLOUT: return (long)(POLLOUT);
    case ZD_RS_VABI_POLLERR: return (long)(POLLERR);
    case ZD_RS_VABI_POLLHUP: return (long)(POLLHUP);
    case ZD_RS_VABI_POLLRDNORM: return (long)(POLLRDNORM);
    case ZD_RS_VABI_POLLWRNORM: return (long)(POLLWRNORM);
    case ZD_RS_VABI_POLLRDHUP: return (long)(POLLRDHUP);
    case ZD_RS_VABI_ZD_EPOLLIN: return (long)(ZD_EPOLLIN);
    case ZD_RS_VABI_ZD_EPOLLPRI: return (long)(ZD_EPOLLPRI);
    case ZD_RS_VABI_ZD_EPOLLOUT: return (long)(ZD_EPOLLOUT);
    case ZD_RS_VABI_ZD_EPOLLERR: return (long)(ZD_EPOLLERR);
    case ZD_RS_VABI_ZD_EPOLLHUP: return (long)(ZD_EPOLLHUP);
    case ZD_RS_VABI_ZD_EPOLLRDHUP: return (long)(ZD_EPOLLRDHUP);
    case ZD_RS_VABI_ZD_VSEAT_MAX_POLL_FDS: return (long)(ZD_VSEAT_MAX_POLL_FDS);
    case ZD_RS_VABI_ZD_VSEAT_MAX_EPOLL_ENTRIES: return (long)(ZD_VSEAT_MAX_EPOLL_ENTRIES);
    case ZD_RS_VABI_ZD_VSEAT_READV_SCRATCH: return (long)(ZD_VSEAT_READV_SCRATCH);
    case ZD_RS_VABI_S_IFMT: return (long)(S_IFMT);
    case ZD_RS_VABI_S_IFCHR: return (long)(S_IFCHR);
    case ZD_RS_VABI_S_IFSOCK: return (long)(S_IFSOCK);
    case ZD_RS_VABI_STATX_BASIC_STATS: return (long)(STATX_BASIC_STATS);
    case ZD_RS_VABI_ZD_MAX_PATH: return (long)(ZD_MAX_PATH);
    case ZD_RS_VABI_ZD_INTERNAL_FD_MIN: return (long)(ZD_INTERNAL_FD_MIN);
    case ZD_RS_VABI_NR_GETSID: return (long)(__NR_getsid);
    case ZD_RS_VABI_NR_OPENAT: return (long)(__NR_openat);
    case ZD_RS_VABI_NR_GETDENTS64: return (long)(ZD_NR_getdents64);
    case ZD_RS_VABI_NR_READ: return (long)(__NR_read);
    case ZD_RS_VABI_NR_WRITE: return (long)(__NR_write);
    case ZD_RS_VABI_NR_READV: return (long)(__NR_readv);
    case ZD_RS_VABI_NR_WRITEV: return (long)(__NR_writev);
    case ZD_RS_VABI_NR_CLOSE: return (long)(__NR_close);
    case ZD_RS_VABI_NR_KILL: return (long)(__NR_kill);
    case ZD_RS_VABI_NR_NANOSLEEP: return (long)(__NR_nanosleep);
    case ZD_RS_VABI_NR_GETPGID: return (long)(__NR_getpgid);
    case ZD_RS_VABI_NR_GETPID: return (long)(__NR_getpid);
    case ZD_RS_VABI_NR_PPOLL: return (long)(__NR_ppoll);
    case ZD_RS_VABI_NR_CLOCK_GETTIME: return (long)(__NR_clock_gettime);
    case ZD_RS_VABI_NR_RECVFROM: return (long)(__NR_recvfrom);
    case ZD_RS_VABI_NR_FCNTL: return (long)(__NR_fcntl);
    case ZD_RS_VABI_NR_IOCTL: return (long)(__NR_ioctl);
    case ZD_RS_VABI_NR_MMAP: return (long)(__NR_mmap);
    case ZD_RS_VABI_NR_MUNMAP: return (long)(__NR_munmap);
    case ZD_RS_VABI_NR_FSTAT: return (long)(__NR_fstat);
    default: return -1;
    }
}

/* g_vseat 宿主态字段访问器（index 顺序与 rust/zd_sv/src/sys.rs 注释一致）。 */
long zd_c_vseat_field(int idx)
{
    switch (idx) {
    case 0: return g_vseat.configured;
    case 1: return g_vseat.active;
    case 2: return g_vseat.failed;
    case 3: return g_vseat.have_stream_id;
    case 4: return g_vseat.seat_fd;
    case 5: return (long)g_vseat.stream_dev;
    case 6: return (long)g_vseat.stream_ino;
    case 7: return (long)(uintptr_t)g_vseat.map;
    default: return 0;
    }
}

void zd_c_vseat_set_field(int idx, long v)
{
    switch (idx) {
    case 0: g_vseat.configured = (int)v; break;
    case 1: g_vseat.active = (int)v; break;
    case 2: g_vseat.failed = (int)v; break;
    case 3: g_vseat.have_stream_id = (int)v; break;
    case 4: g_vseat.seat_fd = (int)v; break;
    case 5: g_vseat.stream_dev = (dev_t)v; break;
    case 6: g_vseat.stream_ino = (ino_t)v; break;
    case 7: g_vseat.map = (unsigned char *)(uintptr_t)v; break;
    default: break;
    }
}

const char *zd_c_vseat_getenv(const char *name)
{
    return getenv(name);
}

int zd_c_vseat_unsetenv(const char *name)
{
    return unsetenv(name);
}

unsigned long zd_c_uc_sigmask_get(const void *ucp)
{
    const ucontext_t *uc = (const ucontext_t *)ucp;
    unsigned long sm = 0;
    zmemcpy(&sm, (const void *)&uc->uc_sigmask, sizeof(sm));
    return sm;
}

/* vseat oracle 区保留锚点：44 个 *_oracle_c + vseat_fd_is_seat_oracle_c 钉进 used 表，
 * 防止 -O2 丢弃未调用的 static 函数（oracle 源码保留编译，不参与分发路径）。 */
void (*const zd_vseat_oracle_anchor[])(void) __attribute__((used)) = {
    (void (*)(void))vseat_cpu_relax_oracle_c,
    (void (*)(void))vseat_seat_read_state_oracle_c,
    (void (*)(void))vseat_seat_write_field_oracle_c,
    (void (*)(void))vseat_parse_pid_name_oracle_c,
    (void (*)(void))vseat_parse_proc_stat_oracle_c,
    (void (*)(void))vseat_make_pid_stat_rel_oracle_c,
    (void (*)(void))vseat_pgid_session_status_oracle_c,
    (void (*)(void))vseat_send_fg_signal_oracle_c,
    (void (*)(void))vseat_seat_read_field_oracle_c,
    (void (*)(void))vseat_seat_u32_get_oracle_c,
    (void (*)(void))vseat_seat_u32_set_oracle_c,
    (void (*)(void))vseat_seat_eof_raw_oracle_c,
    (void (*)(void))vseat_seat_shared_readable_oracle_c,
    (void (*)(void))vseat_wait_ack_oracle_c,
    (void (*)(void))vseat_current_pgid_oracle_c,
    (void (*)(void))vseat_sig_ignored_or_blocked_oracle_c,
    (void (*)(void))vseat_check_bg_access_oracle_c,
    (void (*)(void))vseat_seat_eof_pending_oracle_c,
    (void (*)(void))vseat_poll_readable_oracle_c,
    (void (*)(void))vseat_monotonic_ms_oracle_c,
    (void (*)(void))vseat_recv_nonblock_oracle_c,
    (void (*)(void))vseat_wait_recv_until_oracle_c,
    (void (*)(void))vseat_fd_nonblock_oracle_c,
    (void (*)(void))vseat_tiocin_q_oracle_c,
    (void (*)(void))vseat_discard_guest_input_oracle_c,
    (void (*)(void))vseat_epoll_to_poll_oracle_c,
    (void (*)(void))vseat_poll_to_epoll_oracle_c,
    (void (*)(void))vseat_handle_ppoll_syscall_oracle_c,
    (void (*)(void))vseat_epoll_read_fdinfo_oracle_c,
    (void (*)(void))vseat_handle_epoll_syscall_oracle_c,
    (void (*)(void))vseat_read_core_oracle_c,
    (void (*)(void))vseat_handle_read_oracle_c,
    (void (*)(void))vseat_handle_write_oracle_c,
    (void (*)(void))vseat_fill_fake_stat_oracle_c,
    (void (*)(void))vseat_fill_fake_statx_oracle_c,
    (void (*)(void))vseat_try_map_fd_oracle_c,
    (void (*)(void))vseat_proc_fd_path_oracle_c,
    (void (*)(void))vseat_init_oracle_c,
    (void (*)(void))vseat_seat_pre_exec_oracle_c,
    (void (*)(void))vseat_seat_remap_after_exec_oracle_c,
    (void (*)(void))vseat_guest_norm_oracle_c,
    (void (*)(void))vseat_find_seat_stream_fd_oracle_c,
    (void (*)(void))vseat_open_seat_stream_oracle_c,
    (void (*)(void))vseat_handle_ioctl_oracle_c,
    (void (*)(void))vseat_fd_is_seat_oracle_c,
};
#endif /* ZD_VSEAT_RUST */

#ifndef ZD_RESOLVE_RUST
__attribute__((used)) const char zd_resolve_impl_id[] = "ZD_RESOLVE_IMPL=oracle-c";
#endif
#ifndef ZD_EXEC_RUST
__attribute__((used)) const char zd_exec_impl_id[] = "ZD_EXEC_IMPL=oracle-c";
#endif
#ifndef ZD_VSEAT_RUST
__attribute__((used)) const char zd_vseat_impl_id[] = "ZD_VSEAT_IMPL=oracle-c";
#endif
#else
/* C oracle 构建的构建标识（与 Rust 混合构建的 ZD_RESOLVE_IMPL / ZD_EXEC_IMPL 区分）。 */
__attribute__((used)) const char zd_resolve_impl_id[] = "ZD_RESOLVE_IMPL=oracle-c";
__attribute__((used)) const char zd_exec_impl_id[] = "ZD_EXEC_IMPL=oracle-c";
__attribute__((used)) const char zd_vseat_impl_id[] = "ZD_VSEAT_IMPL=oracle-c";
#endif
