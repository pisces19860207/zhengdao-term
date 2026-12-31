// 证道终端第一方原型 · zd_sv M4 exec Rust 桥共享契约头（C↔Rust FFI）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 许可见仓库根 LICENSE（第一方保留所有权利）。
//
// 用途：`zd_sv.c` 在 `ZD_EXEC_RUST` 下把 exec/ELF 区（原 zd_sv.c:4562-6183）与 exec 依赖的
// userptr 函数（原 2654-2712、4500-4547）分发到 Rust 实现（`rust/zd_sv/src/exec.rs`、
// `rust/zd_sv/src/userptr.rs`，经 `rust/zd_sv/src/sys.rs` 导出 `zd_rs_*`）。
// - `enum zd_rs_exec_abi_const_id` 列出运行时自检（Rust `sys::exec_abi_ok()` 调
//   `zd_c_exec_abi_const()` 逐项比对）的常量/布局顺序，Rust `exec_abi::EXEC_ABI_EXPECT` 同序；
// - `zd_rs_*` 为 Rust 导出（`#[no_mangle] extern "C"`），签名与 C oracle 逐项一致。
#ifndef ZD_EXEC_BRIDGE_H
#define ZD_EXEC_BRIDGE_H

#include <stddef.h>
#include <stdint.h>
#include <ucontext.h>

#ifdef ZD_EXEC_RUST

/* 运行时 ABI 自检常量/布局顺序：Rust `exec_abi::EXEC_ABI_EXPECT[idx]` 必须逐项相等。 */
enum zd_rs_exec_abi_const_id {
    ZD_RS_EABI_ZD_MAX_PATH = 0,
    ZD_RS_EABI_ZD_MAX_PHDR = 1,
    ZD_RS_EABI_ZD_MAX_EXEC_REGIONS = 2,
    ZD_RS_EABI_ZD_MAX_BASE_MAPS = 3,
    ZD_RS_EABI_ZD_MAX_RECLAIM_KEEP = 4,
    ZD_RS_EABI_ZD_ELF_SPAN_MAX = 5,
    ZD_RS_EABI_ZD_MAX_TIMERS = 6,
    ZD_RS_EABI_ZD_MAX_EXEC_VEC = 7,
    ZD_RS_EABI_ZD_MAX_EXEC_ITEMS = 8,
    ZD_RS_EABI_ZD_EXEC_STR_CAP = 9,
    ZD_RS_EABI_ZD_MAX_SHEBANG_DEPTH = 10,
    ZD_RS_EABI_ZD_ELF_MACHINE = 11,
    ZD_RS_EABI_SIZEOF_EHDR = 12,
    ZD_RS_EABI_OFF_EHDR_ENTRY = 13,
    ZD_RS_EABI_OFF_EHDR_PHOFF = 14,
    ZD_RS_EABI_OFF_EHDR_PHENTSIZE = 15,
    ZD_RS_EABI_OFF_EHDR_PHNUM = 16,
    ZD_RS_EABI_SIZEOF_PHDR = 17,
    ZD_RS_EABI_OFF_PHDR_TYPE = 18,
    ZD_RS_EABI_OFF_PHDR_FLAGS = 19,
    ZD_RS_EABI_OFF_PHDR_OFFSET = 20,
    ZD_RS_EABI_OFF_PHDR_VADDR = 21,
    ZD_RS_EABI_OFF_PHDR_FILESZ = 22,
    ZD_RS_EABI_OFF_PHDR_MEMSZ = 23,
    ZD_RS_EABI_OFF_PHDR_ALIGN = 24,
    ZD_RS_EABI_ELFCLASS64 = 25,
    ZD_RS_EABI_ET_EXEC = 26,
    ZD_RS_EABI_ET_DYN = 27,
    ZD_RS_EABI_PT_LOAD = 28,
    ZD_RS_EABI_PT_INTERP = 29,
    ZD_RS_EABI_PT_PHDR = 30,
    ZD_RS_EABI_PF_X = 31,
    ZD_RS_EABI_PF_W = 32,
    ZD_RS_EABI_PF_R = 33,
    ZD_RS_EABI_EI_CLASS = 34,
    ZD_RS_EABI_PROT_NONE = 35,
    ZD_RS_EABI_PROT_READ = 36,
    ZD_RS_EABI_PROT_WRITE = 37,
    ZD_RS_EABI_PROT_EXEC = 38,
    ZD_RS_EABI_MAP_SHARED = 39,
    ZD_RS_EABI_MAP_PRIVATE = 40,
    ZD_RS_EABI_MAP_ANONYMOUS = 41,
    ZD_RS_EABI_MAP_FIXED_NOREPLACE = 42,
    ZD_RS_EABI_SEEK_SET = 43,
    ZD_RS_EABI_SEEK_CUR = 44,
    ZD_RS_EABI_SEEK_END = 45,
    ZD_RS_EABI_NR_LSEEK = 46,
    ZD_RS_EABI_NR_PREAD64 = 47,
    ZD_RS_EABI_NR_MMAP = 48,
    ZD_RS_EABI_NR_MPROTECT = 49,
    ZD_RS_EABI_NR_MUNMAP = 50,
    ZD_RS_EABI_NR_BRK = 51,
    ZD_RS_EABI_NR_GETRANDOM = 52,
    ZD_RS_EABI_NR_CLOCK_GETTIME = 53,
    ZD_RS_EABI_NR_OPENAT = 54,
    ZD_RS_EABI_NR_READ = 55,
    ZD_RS_EABI_NR_CLOSE = 56,
    ZD_RS_EABI_NR_GETDENTS64 = 57,
    ZD_RS_EABI_NR_TGKILL = 58,
    ZD_RS_EABI_NR_GETPID = 59,
    ZD_RS_EABI_NR_GETTID = 60,
    ZD_RS_EABI_NR_NANOSLEEP = 61,
    ZD_RS_EABI_NR_FUTEX = 62,
    ZD_RS_EABI_NR_WAITID = 63,
    ZD_RS_EABI_NR_WAIT4 = 64,
    ZD_RS_EABI_NR_CLONE = 65,
    ZD_RS_EABI_NR_RT_SIGPROCMASK = 66,
    ZD_RS_EABI_NR_RT_SIGACTION = 67,
    ZD_RS_EABI_NR_SIGALTSTACK = 68,
    ZD_RS_EABI_NR_TIMER_DELETE = 69,
    ZD_RS_EABI_NR_FACCESSAT2 = 70,
    ZD_RS_EABI_NR_FSTAT = 71,
    ZD_RS_EABI_NR_FCNTL = 72,
    ZD_RS_EABI_NR_EXIT_GROUP = 73,
    ZD_RS_EABI_NR_EXIT = 74,
    ZD_RS_EABI_NR_PROCESS_VM_READV = 75,
    ZD_RS_EABI_NR_PROCESS_VM_WRITEV = 76,
    ZD_RS_EABI_AT_FDCWD = 77,
    ZD_RS_EABI_O_RDONLY = 78,
    ZD_RS_EABI_O_CLOEXEC = 79,
    ZD_RS_EABI_O_NOFOLLOW = 80,
    ZD_RS_EABI_O_DIRECTORY = 81,
    ZD_RS_EABI_O_NONBLOCK = 82,
    ZD_RS_EABI_X_OK = 83,
    ZD_RS_EABI_AT_EMPTY_PATH = 84,
    ZD_RS_EABI_AT_EACCESS = 85,
    ZD_RS_EABI_S_IFMT = 86,
    ZD_RS_EABI_S_IFREG = 87,
    ZD_RS_EABI_S_IXUSR = 88,
    ZD_RS_EABI_S_IXGRP = 89,
    ZD_RS_EABI_S_IXOTH = 90,
    ZD_RS_EABI_E2BIG = 91,
    ZD_RS_EABI_ENOEXEC = 92,
    ZD_RS_EABI_ECHILD = 93,
    ZD_RS_EABI_EINTR = 94,
    ZD_RS_EABI_ESRCH = 95,
    ZD_RS_EABI_EEXIST = 96,
    ZD_RS_EABI_ENOMEM = 97,
    ZD_RS_EABI_ENOSYS = 98,
    ZD_RS_EABI_ENOENT = 99,
    ZD_RS_EABI_EIO = 100,
    ZD_RS_EABI_EACCES = 101,
    ZD_RS_EABI_EFAULT = 102,
    ZD_RS_EABI_EPERM = 103,
    ZD_RS_EABI_EAGAIN = 104,
    ZD_RS_EABI_ELOOP = 105,
    ZD_RS_EABI_EBADF = 106,
    ZD_RS_EABI_EINVAL = 107,
    ZD_RS_EABI_AT_PHDR = 108,
    ZD_RS_EABI_AT_PHENT = 109,
    ZD_RS_EABI_AT_PHNUM = 110,
    ZD_RS_EABI_AT_PAGESZ = 111,
    ZD_RS_EABI_AT_BASE = 112,
    ZD_RS_EABI_AT_FLAGS = 113,
    ZD_RS_EABI_AT_ENTRY = 114,
    ZD_RS_EABI_AT_UID = 115,
    ZD_RS_EABI_AT_EUID = 116,
    ZD_RS_EABI_AT_GID = 117,
    ZD_RS_EABI_AT_EGID = 118,
    ZD_RS_EABI_AT_PLATFORM = 119,
    ZD_RS_EABI_AT_HWCAP = 120,
    ZD_RS_EABI_AT_CLKTCK = 121,
    ZD_RS_EABI_AT_SECURE = 122,
    ZD_RS_EABI_AT_RANDOM = 123,
    ZD_RS_EABI_AT_HWCAP2 = 124,
    ZD_RS_EABI_AT_EXECFN = 125,
    ZD_RS_EABI_AT_SYSINFO_EHDR = 126,
    ZD_RS_EABI_SIGCHLD = 127,
    ZD_RS_EABI_SIGSYS = 128,
    ZD_RS_EABI_SIGKILL = 129,
    ZD_RS_EABI_SIGSTOP = 130,
    ZD_RS_EABI_SIG_DFL = 131,
    ZD_RS_EABI_SIG_IGN = 132,
    ZD_RS_EABI_F_GETFD = 133,
    ZD_RS_EABI_FD_CLOEXEC = 134,
    ZD_RS_EABI_WEXITED = 135,
    ZD_RS_EABI_WNOHANG = 136,
    ZD_RS_EABI_WNOWAIT = 137,
    ZD_RS_EABI_P_PID = 138,
    ZD_RS_EABI_FUTEX_WAIT = 139,
    ZD_RS_EABI_FUTEX_WAKE = 140,
    ZD_RS_EABI_CLOCK_MONOTONIC = 141,
    ZD_RS_EABI_SS_DISABLE = 142,
    ZD_RS_EABI_SIG_SETMASK = 143,
    ZD_RS_EABI_SIZEOF_EXEC_REGION = 144,
    ZD_RS_EABI_OFF_EXEC_REGION_LEN = 145,
    ZD_RS_EABI_SIZEOF_GUEST_SIGACT = 146,
    ZD_RS_EABI_SIZEOF_KSIGACTION = 147,
    ZD_RS_EABI_SIZEOF_STACK_T = 148,
    ZD_RS_EABI_OFF_STACK_T_FLAGS = 149,
    ZD_RS_EABI_SIZEOF_SIGINFO = 150,
    ZD_RS_EABI_OFF_SIGINFO_PID = 151,
    ZD_RS_EABI_SIZEOF_TIMESPEC = 152,
    ZD_RS_EABI_SIZEOF_STAT = 153,
    ZD_RS_EABI_OFF_STAT_MODE = 154,
    ZD_RS_EABI_OFF_STAT_UID = 155,
    ZD_RS_EABI_OFF_STAT_GID = 156,
    ZD_RS_EABI_SIZEOF_IOVEC_U = 157,
    ZD_RS_EABI_SIZEOF_PLAT = 158,
    ZD_RS_EABI_SIZEOF_DIRENT64 = 159,
    ZD_RS_EABI_OFF_DIRENT64_RECLEN = 160,
    ZD_RS_EABI_OFF_DIRENT64_NAME = 161,
    ZD_RS_EABI_COUNT = 162,
};

/* Rust 导出：exec 区 / userptr 逐函数（实现与安全边界见 rust/zd_sv/src/{exec,userptr,sys}.rs）。 */
int zd_rs_zgettid(void);
int zd_rs_zdsv_user_read(void *dst, const void *usrc, size_t len);
int zd_rs_zdsv_user_write(void *udst, const void *src, size_t len);
int zd_rs_zdsv_user_strcpy(char *dst, size_t cap, const void *usrc);
int zd_rs_zdsv_copy_user_vec(char *const *uvec, char **out, size_t max_out,
                             char *buf, size_t cap, size_t *used);
int zd_rs_open_guest_file_follow(const char *guest_path, int follow);
void zd_rs_snapshot_base_maps(void);
int zd_rs_exec_lock_acquire(void);
void zd_rs_exec_lock_release(void);
void zd_rs_exec_lock_reset_after_exec(void);
void zd_rs_zd_notify_exec_parent(int er);
int zd_rs_do_execve_fd(int fd, int close_fd, const char *guest_path,
                       char *const argv[], char *const envp[],
                       uint64_t *out_entry, uint64_t *out_sp, int depth);
void zd_rs_zd_exec_success(ucontext_t *uc, unsigned long *r, uint64_t entry,
                           uint64_t newsp);
void zd_rs_zd_exec_success_trampoline(ucontext_t *uc, unsigned long *r,
                                      uint64_t entry, uint64_t newsp,
                                      uint64_t unmap_addr, uint64_t unmap_len);
void zd_rs_emulate_vfork_clone(ucontext_t *uc, unsigned long *r, int set_sp);
int zd_rs_exec_abi_selfcheck(void);

#endif /* ZD_EXEC_RUST */

#endif /* ZD_EXEC_BRIDGE_H */
