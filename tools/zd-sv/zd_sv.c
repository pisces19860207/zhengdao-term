// 证道终端第一方原型 · zd_sv（Zhengdao Syscall Virtualizer）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 仅用于 aarch64 Android 原型验证（进程内 SECCOMP_RET_TRAP + SIGSYS 系统调用虚拟化），
// 不进入 APK 生产路径；许可见仓库根 LICENSE（保留所有权利）。
// 原型边界：路径按 guest cwd/rootfs 解析并做根目录钳制；22 个路径、exec 与信号
// 相关 syscall 走 trap；clone3 回退 ENOSYS 让 glibc 用 legacy clone，vfork 风格
// clone/vfork 在 trap 内转为私有 mm 的 fork 并用共享页同步 exec 结果（兼容
// posix_spawn/subprocess）；进程内 execve 仅支持 ET_DYN/ET_EXEC + PT_INTERP，脚本
// shebang 由调用方按 ENOEXEC 回退处理；Android App 域叠加 seccomp 的外来 trap
// 在最终兜底返回 -ENOSYS（set_robust_list 返回 0），不再重发未知 syscall。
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
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>
#include <sys/wait.h>
#ifndef FUTEX_WAIT
#define FUTEX_WAIT 0
#endif
#ifndef FUTEX_WAKE
#define FUTEX_WAKE 1
#endif
#ifndef P_PID
#define P_PID 1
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

extern long zdsv_gate_start(long nr, long a0, long a1, long a2, long a3, long a4, long a5);
extern char zdsv_gate_end_sym[];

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

struct bind_ent {
    char guest[128];
    char host[512];
    int fd;
};

static int g_rootfd = -1;
static struct bind_ent g_binds[ZD_MAX_BINDS];
static int g_nbinds;
static int g_filter_ready;
// vfork-child -> parent exec completion channel (MAP_SHARED anon page)
static volatile int *g_exec_notify_page;
static int g_exec_notify_active;
static int g_spawn_child;
static char g_root_host[512];
// Logical guest cwd, used as a fallback when the host getcwd syscall is
// trapped by an outer (e.g. Android app) seccomp filter and returns -ENOSYS.
static char g_guest_cwd[ZD_MAX_PATH] = "/";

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

// After a child closes inherited descriptors (e.g. posix_spawn CLOSEFROM),
// reopen its private copy of the rootfs/bind directory fds. Under the
// fork-emulated spawn model the child has a private mm, so updating these
// globals cannot leak back into the parent.
static void ensure_rootfd(void)
{
    if (zfd_alive(g_rootfd)) return;
    long nf = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)g_root_host,
                    O_PATH | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (nf >= 0) g_rootfd = (int)nf;
}

static void ensure_bindfd(struct bind_ent *b)
{
    if (!b || zfd_alive(b->fd)) return;
    long nf = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)b->host,
                    O_PATH | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (nf >= 0) b->fd = (int)nf;
}

static int match_bind(const char *path, const struct bind_ent **out, size_t *out_skip)
{
    for (int i = 0; i < g_nbinds; i++) {
        size_t n = zslen(g_binds[i].guest);
        if (n == 0) continue;
        if (zsncmp(path, g_binds[i].guest, n) == 0 &&
            (path[n] == 0 || path[n] == '/')) {
            if (g_spawn_child) ensure_bindfd(&g_binds[i]);
            *out = &g_binds[i];
            *out_skip = n;
            return 0;
        }
    }
    return -1;
}

// Resolve an absolute guest path into (dirfd, final component).
// On success returns 0 and sets *out_owned to 1 if caller must close *out_dirfd.
static int resolve_abs(const char *path, int follow_final,
                       int *out_dirfd, int *out_owned,
                       char *out_name, size_t out_cap)
{
    char work[ZD_MAX_PATH];
    char tmp[ZD_MAX_PATH];
    char linkbuf[ZD_MAX_PATH];
    int links = 0;

    if (!path || path[0] != '/') return -ENOENT;
    if (g_spawn_child) ensure_rootfd();

    const struct bind_ent *b = NULL;
    size_t skip = 0;
    int base_fd = g_rootfd;
    if (match_bind(path, &b, &skip) == 0 && b != NULL) {
        base_fd = b->fd;
    } else {
        skip = 0;
    }
    const char *p = skip_slashes(path + skip);
    if (zscpy(work, sizeof(work), p) != 0) return -ENAMETOOLONG;

    int cur_fd = base_fd;
    int owned = 0;
    int depth = 0;

    for (;;) {
        char *s = work;
        while (*s == '/') s++;
        if (*s == 0) {
            // path resolves to current directory
            if (out_owned) *out_owned = owned;
            *out_dirfd = cur_fd;
            return zscpy(out_name, out_cap, ".");
        }

        // extract component
        char comp[256];
        size_t clen = 0;
        while (s[clen] && s[clen] != '/') {
            if (clen + 1 >= sizeof(comp)) return -ENAMETOOLONG;
            comp[clen] = s[clen];
            clen++;
        }
        comp[clen] = 0;
        const char *rest = s + clen;
        while (*rest == '/') rest++;
        int has_more = (*rest != 0);

        if (zscmp(comp, ".") == 0) {
            if (zscpy(work, sizeof(work), rest) != 0) return -ENAMETOOLONG;
            continue;
        }
        if (zscmp(comp, "..") == 0) {
            if (owned && depth > 0) {
                long nfd = gate6(__NR_openat, cur_fd, (long)(uintptr_t)"..",
                                 O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW, 0, 0, 0);
                if (nfd < 0) return (int)nfd;
                gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
                cur_fd = (int)nfd;
                depth--;
            }
            if (zscpy(work, sizeof(work), rest) != 0) return -ENAMETOOLONG;
            continue;
        }

        if (!has_more) {
            // final component
            if (!follow_final) {
                if (out_owned) *out_owned = owned;
                *out_dirfd = cur_fd;
                return zscpy(out_name, out_cap, comp);
            }
            long rl = gate6(__NR_readlinkat, cur_fd, (long)(uintptr_t)comp,
                            (long)(uintptr_t)linkbuf, sizeof(linkbuf) - 1, 0, 0);
            if (rl > 0) {
                linkbuf[rl] = 0;
                if (++links > ZD_MAX_LINKS) return -ELOOP;
                if (linkbuf[0] == '/') {
                    if (owned) {
                        gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
                        owned = 0;
                    }
                    const struct bind_ent *nb = NULL;
                    size_t nskip = 0;
                    if (match_bind(linkbuf, &nb, &nskip) == 0 && nb != NULL) {
                        base_fd = nb->fd;
                    } else {
                        nskip = 0;
                    }
                    base_fd = (nb != NULL) ? nb->fd : g_rootfd;
                    cur_fd = base_fd;
                    depth = 0;
                    const char *np = skip_slashes(linkbuf + nskip);
                    if (zscpy(work, sizeof(work), np) != 0) return -ENAMETOOLONG;
                } else {
                    if (zscpy(work, sizeof(work), linkbuf) != 0) return -ENAMETOOLONG;
                }
                continue;
            }
            if (out_owned) *out_owned = owned;
            *out_dirfd = cur_fd;
            return zscpy(out_name, out_cap, comp);
        }

        // intermediate component
        long rl = gate6(__NR_readlinkat, cur_fd, (long)(uintptr_t)comp,
                        (long)(uintptr_t)linkbuf, sizeof(linkbuf) - 1, 0, 0);
        if (rl > 0) {
            linkbuf[rl] = 0;
            if (++links > ZD_MAX_LINKS) return -ELOOP;
            if (linkbuf[0] == '/') {
                if (owned) {
                    gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
                    owned = 0;
                }
                const struct bind_ent *nb = NULL;
                size_t nskip = 0;
                if (match_bind(linkbuf, &nb, &nskip) == 0 && nb != NULL) {
                    base_fd = nb->fd;
                } else {
                    base_fd = g_rootfd;
                    nskip = 0;
                }
                cur_fd = base_fd;
                depth = 0;
                const char *np = skip_slashes(linkbuf + nskip);
                if (zscpy(tmp, sizeof(tmp), np) != 0) return -ENAMETOOLONG;
            } else {
                if (zscpy(tmp, sizeof(tmp), linkbuf) != 0) return -ENAMETOOLONG;
            }
            // append remaining components
            if (*rest) {
                if (zscat(tmp, sizeof(tmp), "/") != 0 ||
                    zscat(tmp, sizeof(tmp), rest) != 0) return -ENAMETOOLONG;
            }
            if (zscpy(work, sizeof(work), tmp) != 0) return -ENAMETOOLONG;
            continue;
        }

        long nfd = gate6(__NR_openat, cur_fd, (long)(uintptr_t)comp,
                         O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW, 0, 0, 0);
        if (nfd < 0) return (int)nfd;
        if (owned) gate6(__NR_close, cur_fd, 0, 0, 0, 0, 0);
        cur_fd = (int)nfd;
        owned = 1;
        depth++;
        if (zscpy(work, sizeof(work), rest) != 0) return -ENAMETOOLONG;
    }
}

struct mapped_obj {
    uint64_t base;
    uint64_t entry;
    uint64_t phdr;
    uint16_t phnum;
    uint16_t phent;
    uint64_t interp[64];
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

static int open_guest_file(const char *guest_path)
{
    if (!guest_path || guest_path[0] != '/') return -ENOENT;
    int dfd = -1, owned = 0;
    char name[256];
    int rr = resolve_abs(guest_path, 1, &dfd, &owned, name, sizeof(name));
    if (rr != 0) return rr;
    long fd = gate6(__NR_openat, dfd, (long)(uintptr_t)name,
                    O_RDONLY | O_CLOEXEC, 0, 0, 0);
    if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
    if (fd < 0) return (int)fd;
    return (int)fd;
}

static int map_elf_fd(int fd, struct mapped_obj *out)
{
    Elf64_Ehdr eh;
    // Short files (e.g. scripts) must report ENOEXEC, not EIO: a single
    // pread that returns fewer bytes than an ELF header means "not an ELF".
    memset(&eh, 0, sizeof(eh));
    long hdr_n = gate6(__NR_pread64, fd, (long)(uintptr_t)&eh,
                       (long)sizeof(eh), 0, 0, 0);
    if (hdr_n != (long)sizeof(eh)) return -ENOEXEC;
    int r;
    if (eh.e_ident[0] != 0x7f || eh.e_ident[1] != 'E' ||
        eh.e_ident[2] != 'L' || eh.e_ident[3] != 'F' ||
        eh.e_ident[EI_CLASS] != ELFCLASS64 ||
        eh.e_machine != ZD_ELF_MACHINE ||
        (eh.e_type != ET_DYN && eh.e_type != ET_EXEC) ||
        eh.e_phentsize != sizeof(Elf64_Phdr) || eh.e_phnum > 32) {
        return -ENOEXEC;
    }
    int is_exec = (eh.e_type == ET_EXEC);
    Elf64_Phdr ph[32];
    r = pread_exact(fd, ph, (size_t)eh.e_phnum * sizeof(Elf64_Phdr), eh.e_phoff);
    if (r != 0) return r;

    uint64_t min_v = ~0ULL, max_v = 0;
    for (uint16_t i = 0; i < eh.e_phnum; i++) {
        if (ph[i].p_type != PT_LOAD) continue;
        uint64_t a = align_down_u(ph[i].p_vaddr, g_pagesz);
        uint64_t b = align_up_u(ph[i].p_vaddr + ph[i].p_memsz, g_pagesz);
        if (a < min_v) min_v = a;
        if (b > max_v) max_v = b;
    }
    if (min_v >= max_v) return -ENOEXEC;
    // ET_EXEC (non-PIE, e.g. Debian python3.13) must load at fixed link-time
    // addresses; MAP_FIXED_NOREPLACE refuses to overwrite existing mappings.
    if (is_exec && min_v < g_pagesz) return -ENOEXEC;
    uint64_t span = max_v - min_v;
    uint64_t map_start;
    if (is_exec) {
        long m = gate6(__NR_mmap, (long)min_v, (long)span,
                       PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE,
                       -1, 0);
        int se = syscall_err(m);
        if (se) return se;
        if ((uint64_t)m != min_v) return -EEXIST;
        map_start = min_v;
    } else {
        long m = gate6(__NR_mmap, 0, (long)span, PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        int se = syscall_err(m);
        if (se) return se;
        map_start = (uint64_t)m;
    }

    // Map the whole load span once and copy each segment into its place.
    // Guest binaries may be linked with 4 KB p_align while the host kernel
    // uses 16 KB pages; separate per-segment mappings would let adjacent
    // segments overwrite each other inside a shared host page.
    for (uint16_t i = 0; i < eh.e_phnum; i++) {
        if (ph[i].p_type != PT_LOAD || ph[i].p_memsz == 0) continue;
        if (ph[i].p_filesz > ph[i].p_memsz) return -ENOEXEC;
        uint64_t dst_off = ph[i].p_vaddr - min_v;
        unsigned char *dst = (unsigned char *)(uintptr_t)(map_start + dst_off);
        if (ph[i].p_filesz > 0) {
            r = pread_exact(fd, dst, (size_t)ph[i].p_filesz, ph[i].p_offset);
            if (r != 0) return r;
        }
        if (ph[i].p_memsz > ph[i].p_filesz) {
            memset(dst + ph[i].p_filesz, 0,
                   (size_t)(ph[i].p_memsz - ph[i].p_filesz));
        }
    }

    // A host page shared by two guest segments gets the union of their
    // protections (e.g. R + RX -> RX, RX + RW -> RWX). On a 4 KB host this
    // normally degenerates to the original per-segment permissions.
    for (uint64_t pg = min_v; pg < max_v; pg += g_pagesz) {
        int prot = 0;
        for (uint16_t i = 0; i < eh.e_phnum; i++) {
            if (ph[i].p_type != PT_LOAD || ph[i].p_memsz == 0) continue;
            uint64_t a = align_down_u(ph[i].p_vaddr, g_pagesz);
            uint64_t b = align_up_u(ph[i].p_vaddr + ph[i].p_memsz, g_pagesz);
            if (pg < a || pg >= b) continue;
            if (ph[i].p_flags & PF_R) prot |= PROT_READ;
            if (ph[i].p_flags & PF_W) prot |= PROT_WRITE;
            if (ph[i].p_flags & PF_X) prot |= PROT_EXEC;
        }
        if (prot == 0) prot = PROT_READ;
        long pm = gate6(__NR_mprotect, (long)(map_start + (pg - min_v)),
                        (long)g_pagesz, prot, 0, 0, 0);
        int se = syscall_err(pm);
        if (se) return se;
    }

    uint64_t load_bias = map_start - min_v;
    uint64_t phdr_vaddr = 0;
    int have_phdr = 0;
    for (uint16_t i = 0; i < eh.e_phnum; i++) {
        if (ph[i].p_type == PT_PHDR) {
            phdr_vaddr = ph[i].p_vaddr;
            have_phdr = 1;
            break;
        }
    }
    if (!have_phdr) {
        for (uint16_t i = 0; i < eh.e_phnum; i++) {
            if (ph[i].p_type == PT_LOAD &&
                eh.e_phoff >= ph[i].p_offset &&
                eh.e_phoff < ph[i].p_offset + ph[i].p_filesz) {
                phdr_vaddr = ph[i].p_vaddr + (eh.e_phoff - ph[i].p_offset);
                have_phdr = 1;
                break;
            }
        }
    }
    if (!have_phdr) return -ENOEXEC;

    out->base = load_bias;
    out->entry = load_bias + eh.e_entry;
    out->phdr = load_bias + phdr_vaddr;
    out->phnum = eh.e_phnum;
    out->phent = eh.e_phentsize;
    out->interp[0] = 0;
    for (uint16_t i = 0; i < eh.e_phnum; i++) {
        if (ph[i].p_type == PT_INTERP && ph[i].p_filesz > 1 &&
            ph[i].p_filesz < sizeof(out->interp)) {
            r = pread_exact(fd, out->interp, (size_t)ph[i].p_filesz, ph[i].p_offset);
            if (r != 0) return r;
            out->interp[sizeof(out->interp) - 1] = 0;
            break;
        }
    }
    return 0;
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

static int do_execve_depth(const char *guest_path, char *const argv[],
                           char *const envp[], uint64_t *out_entry,
                           uint64_t *out_sp, int depth)
{
    if (depth > 4) return -ELOOP;
    int tfd = open_guest_file(guest_path);
    if (tfd < 0) return tfd;
    struct mapped_obj main_obj;
    int r = map_elf_fd(tfd, &main_obj);
    if (r == -ENOEXEC) {
        // Kernel binfmt_script equivalent: rewrite "#!interp [arg]" into
        // [interp, (arg), guest_path, argv[1]...] and load interp in-process.
        char interp[256], opt[256];
        if (read_shebang(tfd, interp, sizeof(interp), opt, sizeof(opt)) == 1) {
            gate6(__NR_close, tfd, 0, 0, 0, 0, 0);
            char *nargv[132];
            size_t n = 0;
            nargv[n++] = interp;
            if (opt[0]) nargv[n++] = opt;
            nargv[n++] = (char *)guest_path;
            if (argv) {
                for (size_t i = 1; argv[i] && n < 131; i++) nargv[n++] = argv[i];
            }
            nargv[n] = NULL;
            return do_execve_depth(interp, nargv, envp, out_entry, out_sp,
                                   depth + 1);
        }
    }
    gate6(__NR_close, tfd, 0, 0, 0, 0, 0);
    if (r != 0) return r;
    int is_static = (main_obj.interp[0] == 0);
    struct mapped_obj interp_obj;
    memset(&interp_obj, 0, sizeof(interp_obj));
    if (is_static) {
        interp_obj.base = 0;
        interp_obj.entry = main_obj.entry;
    } else {
        int ifd = open_guest_file((const char *)main_obj.interp);
        if (ifd < 0) return ifd;
        r = map_elf_fd(ifd, &interp_obj);
        gate6(__NR_close, ifd, 0, 0, 0, 0, 0);
        if (r != 0) return r;
    }

    size_t argc = 0, envc = 0;
    const char *env_src[128];
    while (argv && argv[argc] && argc < 128) argc++;
    if (envp) {
        for (size_t i = 0; envp[i] && i < 128; i++) {
            if (has_prefix(envp[i], "LD_PRELOAD=")) continue;
            env_src[envc++] = envp[i];
        }
        if (envp[envc] && envc == 128) return -E2BIG;
    }
    if (argv && argv[argc]) return -E2BIG;

    long stk = gate6(__NR_mmap, 0, 1024 * 1024, PROT_READ | PROT_WRITE,
                     MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    int se = syscall_err(stk);
    if (se) return se;
    uint64_t sp = align_down_u((uint64_t)stk + 1024 * 1024, 16);

    uint64_t new_argv[128], new_env[128];
    for (size_t i = envc; i > 0; i--) {
        const char *s = env_src[i - 1];
        size_t n = zslen(s) + 1;
        sp = push_bytes(sp, s, n);
        new_env[i - 1] = sp;
    }
    for (size_t i = argc; i > 0; i--) {
        const char *s = argv[i - 1];
        size_t n = zslen(s) + 1;
        sp = push_bytes(sp, s, n);
        new_argv[i - 1] = sp;
    }
    sp = push_bytes(sp, guest_path, zslen(guest_path) + 1);
    uint64_t execfn_ptr = sp;
    const char plat[] = ZD_PLATFORM;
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

    *out_entry = interp_obj.entry;
    *out_sp = sp;
    return 0;
}

static int do_execve(const char *guest_path, char *const argv[],
                     char *const envp[], uint64_t *out_entry, uint64_t *out_sp)
{
    return do_execve_depth(guest_path, argv, envp, out_entry, out_sp, 0);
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
        if (wi > 0 || wi == -ECHILD) break;
    }
    int v = *sh;
    gate6(__NR_munmap, (long)(uintptr_t)sh, 4096, 0, 0, 0, 0);
    if (v < 0) {
        int st = 0;
        gate6(__NR_wait4, pid, (long)(uintptr_t)&st, 0, 0, 0, 0);
        r[0] = (unsigned long)v;
    } else {
        r[0] = (unsigned long)pid;
    }
}

static void handle_syscall(ucontext_t *uc, unsigned long *r, long nr, int *jumped)
{
    *jumped = 0;
    long ret = -ENOSYS;

    // Force glibc to fall back from clone3; convert vfork-style process creation
    // into a private-mm fork, then let sigreturn resume the child exactly where
    // the guest expected (SP=child_stack, x0=0).
    if (nr == __NR_clone3) {
        r[0] = (unsigned long)-ENOSYS;
        return;
    }
    if (nr == __NR_clone) {
        unsigned long flags = r[0];
        if ((flags & CLONE_VFORK) != 0) {
            emulate_vfork_clone(uc, r, 1);
            return;
        }
    }
#ifdef __NR_vfork
    if (nr == __NR_vfork) {
        emulate_vfork_clone(uc, r, 0);
        return;
    }
#endif

    if (nr == __NR_rt_sigprocmask) {
        // Forward inside the handler, then let the signal frame restore the
        // pre-trap mask (minus SIGSYS), so guest mask changes cannot block
        // the SIGSYS traps that drive path translation.
        long rr = gate6(__NR_rt_sigprocmask, (long)r[0], (long)r[1], (long)r[2], (long)r[3], 0, 0);
        r[0] = (unsigned long)rr;
        return;
    }

    if (nr == __NR_execve) {
        const char *epath = (const char *)(uintptr_t)r[0];
        char *const *eargv = (char *const *)(uintptr_t)r[1];
        char *const *eenvp = (char *const *)(uintptr_t)r[2];
        if (epath != NULL && epath[0] == '/') {
            uint64_t entry = 0, newsp = 0;
            if (g_spawn_child) {
                ensure_rootfd();
                for (int bi = 0; bi < g_nbinds; bi++) ensure_bindfd(&g_binds[bi]);
            }
            long er = do_execve(epath, eargv, eenvp, &entry, &newsp);
            g_spawn_child = 0;
            if (g_exec_notify_active) {
                volatile int *sh = g_exec_notify_page;
                g_exec_notify_active = 0;
                g_exec_notify_page = NULL;
                if (sh) {
                    *sh = (er == 0) ? 1 : (int)er;
                    gate6(__NR_futex, (long)(uintptr_t)sh, FUTEX_WAKE, 1, 0, 0, 0);
                    gate6(__NR_munmap, (long)(uintptr_t)sh, 4096, 0, 0, 0, 0);
                }
            }
            if (er == 0) {
                zd_exec_success(uc, r, entry, newsp);
                *jumped = 1;
                return;
            }
            r[0] = (unsigned long)er;
            return;
        }
        r[0] = (unsigned long)-ENOENT;
        return;
    }

    if (nr == __NR_rt_sigaction) {
        // Guest code must not replace the SIGSYS handler that drives path
        // translation. Other signals are passed straight through.
        if (r[0] == SIGSYS && r[1] != 0) {
            r[0] = 0;
            return;
        }
        long rr = gate6(__NR_rt_sigaction, (long)r[0], (long)r[1], (long)r[2],
                        (long)r[3], 0, 0);
        r[0] = (unsigned long)rr;
        return;
    }

    if (nr == __NR_unlinkat || nr == __NR_mkdirat || nr == __NR_mknodat ||
        nr == __NR_fchmodat || nr == __NR_fchmodat2 || nr == __NR_fchownat ||
        nr == __NR_utimensat) {
        const char *path = (const char *)(uintptr_t)r[1];
        if (path != NULL && path[0] == '/') {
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
            int dfd = -1, owned = 0;
            char name[256];
            int rr = resolve_abs(path, follow, &dfd, &owned, name, sizeof(name));
            if (rr != 0) {
                ret = rr;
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
            }
            if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            r[0] = (unsigned long)ret;
            return;
        }
        ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3], (long)r[4], 0);
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_symlinkat) {
        const char *linkpath = (const char *)(uintptr_t)r[2];
        if (linkpath != NULL && linkpath[0] == '/') {
            int dfd = -1, owned = 0;
            char name[256];
            int rr = resolve_abs(linkpath, 0, &dfd, &owned, name, sizeof(name));
            if (rr != 0) {
                ret = rr;
            } else {
                ret = gate6(__NR_symlinkat, (long)r[0], dfd, (long)(uintptr_t)name, 0, 0, 0);
            }
            if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            r[0] = (unsigned long)ret;
            return;
        }
        ret = gate6(__NR_symlinkat, (long)r[0], (long)r[1], (long)r[2], 0, 0, 0);
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_renameat || nr == __NR_renameat2) {
        const char *oldp = (const char *)(uintptr_t)r[1];
        const char *newp = (const char *)(uintptr_t)r[3];
        if (oldp != NULL && newp != NULL && oldp[0] == '/' && newp[0] == '/') {
            int odfd = -1, oowned = 0, ndfd = -1, nowned = 0;
            char oname[256], nname[256];
            int rr1 = resolve_abs(oldp, 0, &odfd, &oowned, oname, sizeof(oname));
            int rr2 = rr1 ? rr1 : resolve_abs(newp, 0, &ndfd, &nowned, nname, sizeof(nname));
            if (rr1 != 0 || rr2 != 0) {
                ret = rr1 ? rr1 : rr2;
            } else if (nr == __NR_renameat) {
                ret = gate6(__NR_renameat, odfd, (long)(uintptr_t)oname,
                            ndfd, (long)(uintptr_t)nname, 0, 0);
            } else {
                ret = gate6(__NR_renameat2, odfd, (long)(uintptr_t)oname,
                            ndfd, (long)(uintptr_t)nname, (long)r[4], 0);
            }
            if (oowned) gate6(__NR_close, odfd, 0, 0, 0, 0, 0);
            if (nowned) gate6(__NR_close, ndfd, 0, 0, 0, 0, 0);
            r[0] = (unsigned long)ret;
            return;
        }
        ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3], (long)r[4], 0);
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_linkat) {
        const char *oldp = (const char *)(uintptr_t)r[1];
        const char *newp = (const char *)(uintptr_t)r[3];
        if (oldp != NULL && newp != NULL && oldp[0] == '/' && newp[0] == '/') {
            int odfd = -1, oowned = 0, ndfd = -1, nowned = 0;
            char oname[256], nname[256];
            int follow_old = ((r[4] & AT_SYMLINK_FOLLOW) != 0);
            int rr1 = resolve_abs(oldp, follow_old, &odfd, &oowned, oname, sizeof(oname));
            int rr2 = rr1 ? rr1 : resolve_abs(newp, 0, &ndfd, &nowned, nname, sizeof(nname));
            if (rr1 != 0 || rr2 != 0) {
                ret = rr1 ? rr1 : rr2;
            } else {
                ret = gate6(__NR_linkat, odfd, (long)(uintptr_t)oname,
                            ndfd, (long)(uintptr_t)nname, (long)r[4], 0);
            }
            if (oowned) gate6(__NR_close, odfd, 0, 0, 0, 0, 0);
            if (nowned) gate6(__NR_close, ndfd, 0, 0, 0, 0, 0);
            r[0] = (unsigned long)ret;
            return;
        }
        ret = gate6(__NR_linkat, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                    (long)r[4], 0);
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_chdir) {
        const char *path = (const char *)(uintptr_t)r[0];
        if (path == NULL || path[0] == 0) {
            r[0] = (unsigned long)-ENOENT;
            return;
        }
        char abs[2048];
        size_t pl = zslen(path);
        if (path[0] == '/') {
            if (pl + 1 > sizeof(abs)) {
                r[0] = (unsigned long)-ENAMETOOLONG;
                return;
            }
            zmemcpy(abs, path, pl + 1);
        } else {
            char cwd[2048];
            long gr = gate6(__NR_getcwd, (long)(uintptr_t)cwd, sizeof(cwd), 0, 0, 0, 0);
            const char *gcwd = g_guest_cwd;
            if (gr >= 0) {
                size_t cl = zslen(cwd), rl = zslen(g_root_host);
                int in_root = (rl > 0 && cl >= rl && (cl == rl || cwd[rl] == '/'));
                for (size_t i = 0; in_root && i < rl; i++) {
                    if (cwd[i] != g_root_host[i]) in_root = 0;
                }
                gcwd = (in_root && cl > rl) ? cwd + rl : "/";
            } else if (gr != -ENOSYS) {
                r[0] = (unsigned long)gr;
                return;
            }
            size_t gl = zslen(gcwd);
            if (gl + 1 + pl + 1 > sizeof(abs)) {
                r[0] = (unsigned long)-ENAMETOOLONG;
                return;
            }
            zmemcpy(abs, gcwd, gl);
            size_t pos = gl;
            if (abs[pos - 1] != '/') abs[pos++] = '/';
            zmemcpy(abs + pos, path, pl + 1);
        }
        int dfd = -1, owned = 0;
        char name[256];
        int rr = resolve_abs(abs, 1, &dfd, &owned, name, sizeof(name));
        if (rr != 0) {
            r[0] = (unsigned long)rr;
            return;
        }
        long fd = gate6(__NR_openat, dfd, (long)(uintptr_t)name,
                        O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
        if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
        if (fd < 0) {
            r[0] = (unsigned long)fd;
            return;
        }
        long cr = gate6(__NR_fchdir, fd, 0, 0, 0, 0, 0);
        gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        if (cr == 0) {
            char real[2048];
            long gr = gate6(__NR_getcwd, (long)(uintptr_t)real, sizeof(real), 0, 0, 0, 0);
            int updated = 0;
            if (gr >= 0) {
                size_t cl = zslen(real), rl = zslen(g_root_host);
                int in_root = (rl > 0 && cl >= rl && (cl == rl || real[rl] == '/'));
                for (size_t i = 0; in_root && i < rl; i++) {
                    if (real[i] != g_root_host[i]) in_root = 0;
                }
                if (in_root) {
                    updated = (cl == rl) ? (zscpy(g_guest_cwd, sizeof(g_guest_cwd), "/") == 0)
                                         : (zscpy(g_guest_cwd, sizeof(g_guest_cwd), real + rl) == 0);
                }
            }
            if (!updated) {
                if (zlex_norm(abs, g_guest_cwd, sizeof(g_guest_cwd)) != 0) {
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
        } else {
            size_t tl = zslen(tmp), rl = zslen(g_root_host);
            int match = (rl > 0 && tl >= rl && (tl == rl || tmp[rl] == '/'));
            for (size_t i = 0; match && i < rl; i++) {
                if (tmp[i] != g_root_host[i]) match = 0;
            }
            if (match) {
                if (tl == rl) {
                    rewritten[0] = '/';
                    rewritten[1] = 0;
                    out = rewritten;
                } else {
                    out = tmp + rl;
                }
            }
        }
        size_t ol = zslen(out) + 1;
        if (ubuf == NULL) {
            r[0] = (unsigned long)-EFAULT;
        } else if (ol > usize) {
            r[0] = (unsigned long)-ERANGE;
        } else {
            zmemcpy(ubuf, out, ol);
            // The getcwd syscall ABI returns the length including the NUL.
            r[0] = (unsigned long)ol;
        }
        return;
    }

    if (nr == __NR_openat || nr == __NR_newfstatat || nr == __NR_readlinkat ||
        nr == __NR_statx || nr == __NR_faccessat || nr == __NR_faccessat2) {
        const char *path = (const char *)(uintptr_t)r[1];

        if (path != NULL && path[0] == '/') {
            int dfd = -1, owned = 0;
            char name[256];
            int follow = 1;
            if (nr == __NR_openat) {
                follow = ((r[2] & O_NOFOLLOW) == 0);
            } else if (nr == __NR_newfstatat) {
                follow = ((r[3] & AT_SYMLINK_NOFOLLOW) == 0);
            } else if (nr == __NR_readlinkat) {
                follow = 0;
            } else if (nr == __NR_statx) {
                follow = ((r[2] & AT_SYMLINK_NOFOLLOW) == 0);
            } else if (nr == __NR_faccessat2) {
                follow = ((r[3] & AT_SYMLINK_NOFOLLOW) == 0);
            }
            int rr = resolve_abs(path, follow, &dfd, &owned, name, sizeof(name));
            if (rr != 0) {
                ret = rr;
            } else if (nr == __NR_openat) {
                ret = gate5(__NR_openat, dfd, (long)(uintptr_t)name, (long)r[2], (long)r[3]);
            } else if (nr == __NR_newfstatat) {
                ret = gate5(__NR_newfstatat, dfd, (long)(uintptr_t)name, (long)r[2], (long)r[3]);
            } else if (nr == __NR_readlinkat) {
                ret = gate5(__NR_readlinkat, dfd, (long)(uintptr_t)name, (long)r[2], (long)r[3]);
            } else if (nr == __NR_statx) {
                ret = gate6(__NR_statx, dfd, (long)(uintptr_t)name, (long)r[2],
                            (long)r[3], (long)r[4], 0);
            } else if (nr == __NR_faccessat) {
                ret = gate6(__NR_faccessat, dfd, (long)(uintptr_t)name, (long)r[2], 0, 0, 0);
            } else {
                ret = gate6(__NR_faccessat2, dfd, (long)(uintptr_t)name, (long)r[2],
                            (long)r[3], 0, 0);
            }
            if (owned) gate6(__NR_close, dfd, 0, 0, 0, 0, 0);
            r[0] = (unsigned long)ret;
            return;
        }

        // Relative path: dirfd-relative or AT_FDCWD. The fd/cwd already
        // points inside rootfs in the common cases; let the gate resolve it.
        ret = gate6(nr, (long)r[0], (long)r[1], (long)r[2], (long)r[3],
                    (long)r[4], (long)r[5]);
        r[0] = (unsigned long)ret;
        return;
    }

    if (nr == __NR_set_robust_list) {
        // Android app domains trap set_robust_list; guest static/dynamic
        // runtimes may call it during startup, so accept as a no-op.
        r[0] = 0;
        return;
    }

    // Foreign seccomp traps (e.g. Android app policy) stay -ENOSYS so the
    // guest runtime can fall back without recursing or escaping the jail.
    r[0] = (unsigned long)ret;
}

static void sigsys_handler(int sig, siginfo_t *info, void *uctx)
{
    (void)sig;
    ucontext_t *uc = (ucontext_t *)uctx;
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
    handle_syscall(uc, rb, nr, &jumped);
    if (!jumped) g[REG_RAX] = (greg_t)rb[0];
#else
    (void)info;
    long nr = (long)r[8];
    int jumped = 0;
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

    struct sock_filter filter[80];
    int n = 0, ntrap = 0;
    int trap_jeq[32];
    int sigret_jeq = -1;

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
        __NR_linkat, __NR_chdir, __NR_getcwd, __NR_execve, __NR_rt_sigaction,
        __NR_rt_sigprocmask, __NR_clone3,
#ifdef __NR_vfork
        __NR_vfork,
#endif
    };
    for (unsigned i = 0; i < sizeof(trapped) / sizeof(trapped[0]); i++) {
        trap_jeq[ntrap++] = n;
        filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JEQ | BPF_K,
                                             .jt = 0, .jf = 0, .k = (uint32_t)trapped[i] };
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
    sigret_jeq = n;
    filter[n++] = (struct sock_filter){ .code = BPF_JMP | BPF_JEQ | BPF_K,
                                         .jt = 0, .jf = 0, .k = __NR_rt_sigreturn };
    filter[n++] = (struct sock_filter){ .code = BPF_RET | BPF_K, .k = SECCOMP_RET_ALLOW };
    int trap_idx = n;
    filter[n++] = (struct sock_filter){ .code = BPF_RET | BPF_K, .k = SECCOMP_RET_TRAP };
    int allow2_idx = n;
    filter[n++] = (struct sock_filter){ .code = BPF_RET | BPF_K, .k = SECCOMP_RET_ALLOW };

    filter[arch_jeq].jf = (uint8_t)(allow2_idx - arch_jeq - 1);
    filter[gate_hi_jeq].jf = (uint8_t)(normal_ld_nr - gate_hi_jeq - 1);
    filter[gate_lo_jge].jf = (uint8_t)(normal_ld_nr - gate_lo_jge - 1);
    for (int i = 0; i < ntrap; i++) {
        filter[trap_jeq[i]].jt = (uint8_t)(trap_idx - trap_jeq[i] - 1);
    }
    filter[sigret_jeq].jt = (uint8_t)(allow2_idx - sigret_jeq - 1);
    if (clone_jeq >= 0) {
        filter[clone_jeq].jf = (uint8_t)(clone_vfork_js + 1 - clone_jeq - 1);
        filter[clone_vfork_js].jt = (uint8_t)(trap_idx - clone_vfork_js - 1);
        filter[clone_vfork_js].jf = (uint8_t)(allow2_idx - clone_vfork_js - 1);
    }
    (void)gate_allow;

    struct sock_fprog prog = {
        .len = (unsigned short)n,
        .filter = filter,
    };
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) return -1;
    if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) != 0) return -1;
    g_filter_ready = 1;
    return 0;
}

__attribute__((constructor))
static void zdsv_init(void)
{
    const char *root = getenv("ZD_SV_ROOT");
    if (!root || !*root) return;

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

    if (zslen(root) < sizeof(g_root_host)) zscpy(g_root_host, sizeof(g_root_host), root);
    {
        // Canonicalize the root path so host getcwd() output (which resolves
        // aliases such as /data/user/0 -> /data/data) can be stripped back to
        // a guest-relative cwd.
        char realroot[2048];
        if (realpath(root, realroot) && zslen(realroot) < sizeof(g_root_host)) {
            zscpy(g_root_host, sizeof(g_root_host), realroot);
        }
    }
    g_rootfd = open(root, O_PATH | O_DIRECTORY | O_CLOEXEC);
    if (g_rootfd < 0) return;
    {
        char hc[2048];
        long gr = gate6(__NR_getcwd, (long)(uintptr_t)hc, sizeof(hc), 0, 0, 0, 0);
        if (gr >= 0) {
            size_t cl = zslen(hc), rl = zslen(g_root_host);
            int in_root = (rl > 0 && cl >= rl && (cl == rl || hc[rl] == '/'));
            for (size_t i = 0; in_root && i < rl; i++) {
                if (hc[i] != g_root_host[i]) in_root = 0;
            }
            if (in_root && cl > rl) {
                (void)zscpy(g_guest_cwd, sizeof(g_guest_cwd), hc + rl);
            }
        }
    }

    const char *binds = getenv("ZD_SV_BINDS");
    if (binds && *binds) {
        char buf[1024];
        if (zscpy(buf, sizeof(buf), binds) == 0) {
            char *p = buf;
            while (*p && g_nbinds < ZD_MAX_BINDS) {
                char *comma = p;
                while (*comma && *comma != ',') comma++;
                if (*comma) *comma++ = 0;
                char *eq = p;
                while (*eq && *eq != '=') eq++;
                char *host = p;
                if (*eq == '=') {
                    *eq = 0;
                    host = eq + 1;
                }
                if (*p && *host) {
                    int fd = open(host, O_PATH | O_DIRECTORY | O_CLOEXEC);
                    if (fd >= 0) {
                        zscpy(g_binds[g_nbinds].guest, sizeof(g_binds[g_nbinds].guest), p);
                        zscpy(g_binds[g_nbinds].host, sizeof(g_binds[g_nbinds].host), host);
                        g_binds[g_nbinds].fd = fd;
                        g_nbinds++;
                    }
                }
                if (!*comma) break;
                p = comma;
            }
        }
    }

    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_sigaction = sigsys_handler;
    sa.sa_flags = SA_SIGINFO | SA_RESTART | SA_NODEFER;
    sigemptyset(&sa.sa_mask);
    if (sigaction(SIGSYS, &sa, NULL) != 0) return;
    (void)install_filter();
}
