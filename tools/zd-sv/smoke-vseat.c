/* 证道终端第一方原型 · zd_vseat guest 侧静态验收 helper（仅测试用）
 * 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
 * 仅用于 T35 A vseat 原型候选验证，不进入生产 APK／jniLibs。
 *
 * 所有 tty 身份/ioctl/stat/fstat/readlinkat/statx 检查均走 raw syscall()，
 * 不依赖 glibc/bionic 的 tty 包装函数；静态链接 bionic libc。
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <stdarg.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>
#include <poll.h>
#include <sys/epoll.h>

extern char **environ;

#define TCGETS 0x5401UL
#define TCSETS 0x5402UL
#define TCSETSW 0x5403UL
#define TCSETSF 0x5404UL
#define TIOCGWINSZ 0x5413UL
#define TIOCSWINSZ 0x5414UL
#define TIOCGPGRP 0x540FUL
#define TIOCSPGRP 0x5410UL
#define TIOCSCTTY 0x540EUL
#define TIOCGSID 0x5429UL
#define TIOCGPTN 0x80045430UL
#define TIOCSPTLCK 0x40045431UL
#define FIONBIO 0x5421UL
#define FIONREAD 0x541BUL
#ifndef TCFLSH
#define TCFLSH 0x540BUL
#endif
#ifndef TCSBRK
#define TCSBRK 0x5409UL
#endif
#ifndef TCXONC
#define TCXONC 0x540AUL
#endif
#ifndef TIOCSBRK
#define TIOCSBRK 0x5427UL
#endif
#ifndef TIOCCBRK
#define TIOCCBRK 0x5428UL
#endif
#define P0_IUTF8 0x4000U
#define P0_IXON 0x400U
#define P0_IXOFF 0x1000U
#ifndef __NR_nanosleep
#if defined(__aarch64__)
#define __NR_nanosleep 101
#else
#define __NR_nanosleep 35
#endif
#endif
#ifndef __NR_ppoll
#if defined(__aarch64__)
#define __NR_ppoll 73
#else
#define __NR_ppoll 271
#endif
#endif
#ifndef __NR_epoll_create1
#if defined(__aarch64__)
#define __NR_epoll_create1 20
#else
#define __NR_epoll_create1 291
#endif
#endif
#ifndef __NR_epoll_ctl
#if defined(__aarch64__)
#define __NR_epoll_ctl 21
#else
#define __NR_epoll_ctl 233
#endif
#endif
#ifndef __NR_epoll_pwait
#if defined(__aarch64__)
#define __NR_epoll_pwait 22
#else
#define __NR_epoll_pwait 281
#endif
#endif

#define ZD_S_IFMT 0170000U
#define ZD_S_IFCHR 0020000U
#define ZD_ST_RDEV 0x8800UL
#define ZD_ST_DEV 0x5aUL
#define ZD_ST_INO 1UL
#define ZD_STATX_BASIC_STATS 0x7ffU
#define ZD_VSEAT_FD 198
#ifndef __NR_close_range
#define __NR_close_range 436
#endif
#ifndef __NR_getdents64
#define __NR_getdents64 61
#endif

struct zd_termios {
    uint32_t iflag;
    uint32_t oflag;
    uint32_t cflag;
    uint32_t lflag;
    uint8_t line;
    uint8_t cc[19];
};

struct zd_winsize {
    uint16_t ws_row;
    uint16_t ws_col;
    uint16_t ws_xpixel;
    uint16_t ws_ypixel;
};

/* Linux arm64 asm-generic struct stat (128 bytes). */
struct zd_kstat {
    unsigned long st_dev;
    unsigned long st_ino;
    unsigned int st_mode;
    unsigned int st_nlink;
    unsigned int st_uid;
    unsigned int st_gid;
    unsigned long st_rdev;
    unsigned long __pad1;
    long st_size;
    int st_blksize;
    int __pad2;
    long st_blocks;
    long st_atime;
    unsigned long st_atime_nsec;
    long st_mtime;
    unsigned long st_mtime_nsec;
    long st_ctime;
    unsigned long st_ctime_nsec;
    unsigned int __unused4;
    unsigned int __unused5;
};
_Static_assert(sizeof(struct zd_kstat) == 128, "kernel struct stat ABI");
_Static_assert(sizeof(struct zd_termios) == 36, "kernel termios ABI");
_Static_assert(sizeof(struct zd_winsize) == 8, "winsize ABI");

/* Linux struct statx (256 bytes). */
struct zd_statx_ts {
    int64_t tv_sec;
    uint32_t tv_nsec;
    int32_t __pad;
};
struct zd_statx {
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
    struct zd_statx_ts stx_atime;
    struct zd_statx_ts stx_btime;
    struct zd_statx_ts stx_ctime;
    struct zd_statx_ts stx_mtime;
    uint32_t stx_rdev_major;
    uint32_t stx_rdev_minor;
    uint32_t stx_dev_major;
    uint32_t stx_dev_minor;
    uint64_t stx_mnt_id;
    uint32_t stx_dio_mem_align;
    uint32_t stx_dio_offset_align;
    uint64_t __spare3[12];
};
_Static_assert(sizeof(struct zd_statx) == 256, "statx ABI");

static long x_ioctl(int fd, unsigned long req, void *arg) {
    errno = 0;
    return syscall(__NR_ioctl, (long)fd, (long)req, (long)arg, 0L, 0L, 0L);
}

static long x_fstat(int fd, struct zd_kstat *st) {
    errno = 0;
    return syscall(__NR_fstat, (long)fd, (long)st, 0L, 0L, 0L, 0L);
}

static long x_newfstatat(int dirfd, const char *path, struct zd_kstat *st, int flags) {
    errno = 0;
    return syscall(__NR_newfstatat, (long)dirfd, (long)path, (long)st, (long)flags,
                   0L, 0L);
}

static long x_statx(int dirfd, const char *path, int flags, unsigned int mask,
                    struct zd_statx *stx) {
    errno = 0;
    return syscall(__NR_statx, (long)dirfd, (long)path, (long)flags, (long)mask,
                   (long)stx, 0L);
}

static long x_readlinkat(int dirfd, const char *path, char *buf, size_t sz) {
    errno = 0;
    return syscall(__NR_readlinkat, (long)dirfd, (long)path, (long)buf, (long)sz,
                   0L, 0L);
}

static long x_openat(int dirfd, const char *path, int flags, int mode) {
    errno = 0;
    return syscall(__NR_openat, (long)dirfd, (long)path, (long)flags, (long)mode,
                   0L, 0L);
}

static long x_close(int fd) {
    errno = 0;
    return syscall(__NR_close, (long)fd, 0L, 0L, 0L, 0L, 0L);
}

static long x_execve(const char *path, char *const argv[]) {
    errno = 0;
    return syscall(__NR_execve, (long)path, (long)argv, (long)environ, 0L, 0L, 0L);
}

static long x_fcntl(int fd, int cmd, long arg) {
    errno = 0;
    return syscall(__NR_fcntl, (long)fd, (long)cmd, arg, 0L, 0L, 0L);
}

static long x_read(int fd, void *buf, size_t count) {
    errno = 0;
    return syscall(__NR_read, (long)fd, (long)(uintptr_t)buf, (long)count,
                   0L, 0L, 0L);
}

static long x_write(int fd, const void *buf, size_t count) {
    errno = 0;
    return syscall(__NR_write, (long)fd, (long)(uintptr_t)buf, (long)count,
                   0L, 0L, 0L);
}

static long x_writev(int fd, const struct iovec *iov, int cnt) {
    errno = 0;
    return syscall(__NR_writev, (long)fd, (long)(uintptr_t)iov, (long)cnt,
                   0L, 0L, 0L);
}

static long x_readv(int fd, struct iovec *iov, int cnt) {
    errno = 0;
    return syscall(__NR_readv, (long)fd, (long)(uintptr_t)iov, (long)cnt,
                   0L, 0L, 0L);
}

static long x_dup3(int oldfd, int newfd) {
    errno = 0;
    return syscall(__NR_dup3, (long)oldfd, (long)newfd, 0L, 0L, 0L, 0L);
}

static long x_setsid(void) {
    errno = 0;
    return syscall(__NR_setsid, 0L, 0L, 0L, 0L, 0L, 0L);
}

static long x_getsid(int pid) {
    errno = 0;
    return syscall(__NR_getsid, (long)pid, 0L, 0L, 0L, 0L, 0L);
}

static long x_getpgid(int pid) {
    errno = 0;
    return syscall(__NR_getpgid, (long)pid, 0L, 0L, 0L, 0L, 0L);
}

/* T35 A batch 4: bypass the seat stream for diagnostic output when the seat
 * is intentionally failed. This uses a dedicated non-seat fd (199) prepared by
 * the host fixture, never fd 0/1/2. */
static void b4_emit(int fd, const char *fmt, ...) {
    char buf[512];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf, sizeof(buf), fmt, ap);
    va_end(ap);
    if (n <= 0) {
        return;
    }
    if (n > (int)sizeof(buf) - 1) {
        n = (int)sizeof(buf) - 1;
    }
    x_write(fd, buf, (size_t)n);
}

static int b4_check(int dfd, int *fails, const char *name, int ok, long a, long b,
                    int err) {
    if (!ok) {
        (*fails)++;
        b4_emit(dfd, "ZD_VSEAT_FAIL:%s a=%ld b=%ld errno=%d\n", name, a, b, err);
    } else {
        b4_emit(dfd, "ZD_VSEAT_OK:%s\n", name);
    }
    return ok;
}

static int fail_count = 0;
static void report(const char *name, int ok, long a, long b) {
    if (ok) {
        printf("ZD_VSEAT_OK:%s\n", name);
    } else {
        printf("ZD_VSEAT_FAIL:%s a=%ld b=%ld errno=%d\n", name, a, b, errno);
        fail_count++;
    }
}

static void print_guest_meta(void) {
    printf("ZD_VSEAT_GUEST_PID=%d\n", (int)getpid());
    printf("ZD_VSEAT_GUEST_PGRP=%d\n", (int)getpgrp());
    int fd = (int)x_openat(AT_FDCWD, "/proc/self/status", O_RDONLY, 0);
    if (fd >= 0) {
        char b[2048];
        long n = read(fd, b, sizeof(b) - 1);
        x_close(fd);
        if (n > 0) {
            b[n] = '\0';
            char *p = strstr(b, "Seccomp_filters:");
            if (p) {
                int v = 0;
                if (sscanf(p, "Seccomp_filters:%d", &v) == 1) {
                    printf("ZD_VSEAT_GUEST_SECCOMP_FILTERS=%d\n", v);
                }
            }
        }
    }
    printf("ZD_VSEAT_HELPER_STATIC=1\n");
    fflush(stdout);
}

static int check_badptr(int fd) {
    int before = fail_count;
    struct zd_termios t;
    struct zd_winsize w;
    int p;
    errno = 0;
    long r = x_ioctl(fd, TCGETS, (void *)1);
    report("badptr_TCGETS_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TCSETS, (void *)1);
    report("badptr_TCSETS_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TCSETSW, (void *)1);
    report("badptr_TCSETSW_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TCSETSF, (void *)1);
    report("badptr_TCSETSF_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TIOCGWINSZ, (void *)1);
    report("badptr_TIOCGWINSZ_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TIOCSWINSZ, (void *)1);
    report("badptr_TIOCSWINSZ_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TIOCGPGRP, (void *)1);
    report("badptr_TIOCGPGRP_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TIOCSPGRP, (void *)1);
    report("badptr_TIOCSPGRP_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TIOCGPTN, (void *)1);
    report("badptr_TIOCGPTN_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TIOCSPTLCK, (void *)1);
    report("badptr_TIOCSPTLCK_EFAULT", r == -1 && errno == EFAULT, r, errno);
    errno = 0;
    r = x_ioctl(fd, TIOCSPGRP, NULL);
    report("nullptr_TIOCSPGRP_EFAULT", r == -1 && errno == EFAULT, r, errno);
    (void)t;
    (void)w;
    (void)p;
    return fail_count == before;
}

static int mode_check_basic(void) {
    int before = fail_count;
    print_guest_meta();
    struct zd_termios t;
    struct zd_winsize w;
    int pgrp = -1;
    int ptn = -1;
    memset(&t, 0, sizeof(t));
    memset(&w, 0, sizeof(w));

    long r = x_ioctl(0, TCGETS, &t);
    report("TCGETS", r == 0 && (t.lflag != 0 || t.cc[0] != 0), r, errno);
    r = x_ioctl(0, TIOCGWINSZ, &w);
    report("TIOCGWINSZ", r == 0 && w.ws_row > 0 && w.ws_col > 0, r, errno);
    printf("ZD_VSEAT_WINSIZE rows=%u cols=%u\n", w.ws_row, w.ws_col);
    r = x_ioctl(0, TIOCGPGRP, &pgrp);
    report("TIOCGPGRP", r == 0 && pgrp > 1, r, pgrp);
    r = x_ioctl(0, TIOCGPTN, &ptn);
    report("TIOCGPTN", r == 0 && ptn == 0, r, ptn);

    char linkbuf[128];
    memset(linkbuf, 0, sizeof(linkbuf));
    r = x_readlinkat(AT_FDCWD, "/proc/self/fd/0", linkbuf, sizeof(linkbuf) - 1);
    report("readlink_proc_self_fd0", r > 0 && strcmp(linkbuf, "/dev/pts/0") == 0, r, errno);
    printf("ZD_VSEAT_READLINK0=%s\n", linkbuf);

    struct zd_kstat st0, stpath, stproc;
    memset(&st0, 0, sizeof(st0));
    memset(&stpath, 0, sizeof(stpath));
    memset(&stproc, 0, sizeof(stproc));
    long rf = x_fstat(0, &st0);
    long rp = x_newfstatat(AT_FDCWD, "/dev/pts/0", &stpath, 0);
    int fstat_chr = rf == 0 && (st0.st_mode & ZD_S_IFMT) == ZD_S_IFCHR
                    && st0.st_rdev == ZD_ST_RDEV && st0.st_dev == ZD_ST_DEV
                    && st0.st_ino == ZD_ST_INO;
    int path_chr = rp == 0 && (stpath.st_mode & ZD_S_IFMT) == ZD_S_IFCHR
                   && stpath.st_rdev == ZD_ST_RDEV && stpath.st_dev == ZD_ST_DEV
                   && stpath.st_ino == ZD_ST_INO;
    report("fstat0_char_identity", fstat_chr, rf, st0.st_rdev);
    report("stat_pts0_char_identity", path_chr, rp, stpath.st_rdev);
    report("fstat_stat_identity_match",
           rf == 0 && rp == 0 && st0.st_dev == stpath.st_dev
               && st0.st_ino == stpath.st_ino && st0.st_rdev == stpath.st_rdev
               && st0.st_mode == stpath.st_mode,
           0, 0);
    printf("ZD_VSEAT_IDENTITY_MATCH=%d\n",
           (fstat_chr && path_chr && rf == 0 && rp == 0
            && st0.st_dev == stpath.st_dev && st0.st_ino == stpath.st_ino
            && st0.st_rdev == stpath.st_rdev) ? 1 : 0);

    long rproc = x_newfstatat(AT_FDCWD, "/proc/self/fd/0", &stproc, 0);
    report("stat_proc_self_fd0_identity",
           rproc == 0 && (stproc.st_mode & ZD_S_IFMT) == ZD_S_IFCHR
               && stproc.st_rdev == ZD_ST_RDEV && stproc.st_dev == ZD_ST_DEV
               && stproc.st_ino == ZD_ST_INO,
           rproc, stproc.st_rdev);

    struct zd_statx sx;
    memset(&sx, 0, sizeof(sx));
    long rx = x_statx(AT_FDCWD, "/dev/pts/0", 0, ZD_STATX_BASIC_STATS, &sx);
    int statx_ok = rx == 0 && (sx.stx_mode & ZD_S_IFMT) == ZD_S_IFCHR
                   && sx.stx_rdev_major == 136 && sx.stx_rdev_minor == 0
                   && sx.stx_dev_major == 0 && sx.stx_dev_minor == 0x5a
                   && sx.stx_ino == ZD_ST_INO
                   && (sx.stx_mask & ZD_STATX_BASIC_STATS) != 0;
    report("statx_pts0_identity", statx_ok, rx, sx.stx_mode);

    int proc_ok = check_badptr(0);

    errno = 0;
    r = x_ioctl(0, 0xdeadbeefUL, &t);
    report("unknown_seat_ioctl_ENOTTY", r == -1 && errno == ENOTTY, r, errno);

    int pipefd[2] = {-1, -1};
    int have_pipe = pipe(pipefd) == 0;
    if (have_pipe) {
        int nonblock = 1;
        errno = 0;
        r = x_ioctl(pipefd[0], FIONBIO, &nonblock);
        report("non_seat_FIONBIO_passthrough", r == 0, r, errno);
        errno = 0;
        r = x_ioctl(pipefd[0], TCGETS, &t);
        report("non_seat_TCGETS_kernel_ENOTTY", r == -1 && errno == ENOTTY, r, errno);
        x_close(pipefd[0]);
        x_close(pipefd[1]);
    } else {
        report("non_seat_pipe_create", 0, -1, errno);
    }

    char *tn = ttyname(0);
    printf("ZD_VSEAT_BIONIC_TTYNAME=%s\n", tn ? tn : "(null)");
    if (tn && strcmp(tn, "/dev/pts/0") == 0) {
        printf("ZD_VSEAT_BIONIC_TTYNAME_OK=1\n");
    } else {
        printf("ZD_VSEAT_BIONIC_TTYNAME_OK=0\n");
        fail_count++;
    }

    long tfd = x_openat(AT_FDCWD, "/dev/tty", O_RDWR | O_CLOEXEC, 0);
    if (tfd >= 0) {
        struct zd_kstat stt;
        memset(&stt, 0, sizeof(stt));
        long rft = x_fstat((int)tfd, &stt);
        char lb[64];
        char pathbuf[64];
        snprintf(pathbuf, sizeof(pathbuf), "/proc/self/fd/%ld", tfd);
        memset(lb, 0, sizeof(lb));
        long rl = x_readlinkat(AT_FDCWD, pathbuf, lb, sizeof(lb) - 1);
        int ok = rft == 0 && (stt.st_mode & ZD_S_IFMT) == ZD_S_IFCHR
                 && stt.st_rdev == ZD_ST_RDEV && rl > 0
                 && strcmp(lb, "/dev/pts/0") == 0;
        report("dev_tty_open_fstat_identity", ok, rft, rl);
        const char *tmsg = "ZD_VSEAT_DEVT_TTY_OPEN_OK=1\n";
        long wr = write((int)tfd, tmsg, strlen(tmsg));
        report("dev_tty_write", wr == (long)strlen(tmsg), wr, errno);
        x_close((int)tfd);
    } else {
        report("dev_tty_open", 0, tfd, errno);
    }

    long pfd = x_openat(AT_FDCWD, "/dev/pts/0", O_RDWR | O_CLOEXEC, 0);
    if (pfd >= 0) {
        struct zd_kstat stp;
        memset(&stp, 0, sizeof(stp));
        long rfp = x_fstat((int)pfd, &stp);
        int ok = rfp == 0 && (stp.st_mode & ZD_S_IFMT) == ZD_S_IFCHR
                 && stp.st_rdev == ZD_ST_RDEV;
        report("dev_pts0_open_fstat_identity", ok, rfp, stp.st_rdev);
        const char *pmsg = "ZD_VSEAT_DEVPTS0_OPEN_OK=1\n";
        long wr = write((int)pfd, pmsg, strlen(pmsg));
        report("dev_pts0_write", wr == (long)strlen(pmsg), wr, errno);
        x_close((int)pfd);
    } else {
        report("dev_pts0_open", 0, pfd, errno);
    }

    printf("ZD_VSEAT_BASIC_FAILS=%d\n", fail_count - before);
    printf("ZD_VSEAT_BASIC_PROCFD_BADPTR=%d\n", proc_ok ? 1 : 0);
    printf("ZD_VSEAT_BASIC_DONE=1\n");
    fflush(stdout);
    return (fail_count == before) ? 0 : 1;
}

static int mode_exec_chain(const char *stage_arg) {
    const char *self = "/tmp/zd_sv_vseat_test";
    int stage = stage_arg ? atoi(stage_arg) : 0;
    struct zd_termios t;
    struct zd_winsize w;
    int pgrp = -1;
    memset(&t, 0, sizeof(t));
    memset(&w, 0, sizeof(w));

    if (stage == 0) {
        long r = x_ioctl(0, TCGETS, &t);
        if (r != 0) {
            printf("ZD_VSEAT_FAIL:exec0_TCGETS errno=%d\n", errno);
            return 1;
        }
        t.cc[2] = 8; /* VERASE = Ctrl-H */
        r = x_ioctl(0, TCSETS, &t);
        if (r != 0) {
            printf("ZD_VSEAT_FAIL:exec0_TCSETS errno=%d\n", errno);
            return 1;
        }
        w.ws_row = 37;
        w.ws_col = 111;
        r = x_ioctl(0, TIOCSWINSZ, &w);
        if (r != 0) {
            printf("ZD_VSEAT_FAIL:exec0_TIOCSWINSZ errno=%d\n", errno);
            return 1;
        }
        pgrp = (int)getpgrp();
        r = x_ioctl(0, TIOCSPGRP, &pgrp);
        if (r != 0) {
            printf("ZD_VSEAT_FAIL:exec0_TIOCSPGRP pgrp=%d errno=%d\n", pgrp, errno);
            return 1;
        }
        printf("ZD_VSEAT_EXEC_STAGE0=set verase=%u rows=%u cols=%u pgrp=%d\n",
               t.cc[2], w.ws_row, w.ws_col, pgrp);
        fflush(stdout);
        char *argv[] = {(char *)self, (char *)"exec-chain", (char *)"1", NULL};
        x_execve(self, argv);
        printf("ZD_VSEAT_FAIL:exec0_execve errno=%d\n", errno);
        return 1;
    }
    if (stage == 1) {
        long r1 = x_ioctl(0, TCGETS, &t);
        long r2 = x_ioctl(0, TIOCGWINSZ, &w);
        long r3 = x_ioctl(0, TIOCGPGRP, &pgrp);
        int ok = r1 == 0 && r2 == 0 && r3 == 0 && t.cc[2] == 8
                 && w.ws_row == 37 && w.ws_col == 111 && pgrp > 1
                 && pgrp == (int)getpgrp();
        printf("ZD_VSEAT_EXEC_STAGE1_SEAT_OK=%d verase=%u rows=%u cols=%u pgrp=%d getpgrp=%d\n",
               ok ? 1 : 0, t.cc[2], w.ws_row, w.ws_col, pgrp, (int)getpgrp());
        if (!ok) {
            printf("ZD_VSEAT_EXEC_STAGE1_ERR r1=%ld r2=%ld r3=%ld errno=%d\n",
                   r1, r2, r3, errno);
            return 1;
        }
        t.cc[2] = 127;
        r1 = x_ioctl(0, TCSETS, &t);
        w.ws_row = 41;
        w.ws_col = 99;
        r2 = x_ioctl(0, TIOCSWINSZ, &w);
        if (r1 != 0 || r2 != 0) {
            printf("ZD_VSEAT_FAIL:exec1_update r1=%ld r2=%ld errno=%d\n", r1, r2, errno);
            return 1;
        }
        fflush(stdout);
        char *argv[] = {(char *)self, (char *)"exec-chain", (char *)"2", NULL};
        x_execve(self, argv);
        printf("ZD_VSEAT_FAIL:exec1_execve errno=%d\n", errno);
        return 1;
    }
    long r1 = x_ioctl(0, TCGETS, &t);
    long r2 = x_ioctl(0, TIOCGWINSZ, &w);
    long r3 = x_ioctl(0, TIOCGPGRP, &pgrp);
    int ok = r1 == 0 && r2 == 0 && r3 == 0 && t.cc[2] == 127
             && w.ws_row == 41 && w.ws_col == 99 && pgrp > 1
             && pgrp == (int)getpgrp();
    printf("ZD_VSEAT_EXEC_STAGE2_SEAT_OK=%d verase=%u rows=%u cols=%u pgrp=%d\n",
           ok ? 1 : 0, t.cc[2], w.ws_row, w.ws_col, pgrp);
    printf("ZD_VSEAT_EXEC_FINAL_VERASE=%u\n", t.cc[2]);
    printf("ZD_VSEAT_EXEC_FINAL_ROWS=%u\n", w.ws_row);
    printf("ZD_VSEAT_EXEC_FINAL_COLS=%u\n", w.ws_col);
    printf("ZD_VSEAT_EXEC_FINAL_PGRP=%d\n", pgrp);
    printf("ZD_VSEAT_EXEC_STAGE2_DONE=%d\n", ok ? 1 : 0);
    fflush(stdout);
    return ok ? 0 : 1;
}

struct zd_dirent64 {
    uint64_t d_ino;
    int64_t d_off;
    uint16_t d_reclen;
    uint8_t d_type;
    char d_name[];
};

/* Controlled fail-closed check: the host fixture corrupts the shared-page
 * magic before launch, so zdsv must reject the seat mapping and close the
 * bootstrap fd without exposing any production seat fd to the guest. */
static int mode_seat_fault_check(void) {
    int before = fail_count;
    int dfd = 1;
    const char *ds = getenv("ZD_VSEAT_TEST_DIAG_FD");
    if (ds && *ds) {
        int v = atoi(ds);
        if (v >= 0 && v != 1) {
            dfd = v;
        }
    }
    int fails = 0;
    errno = 0;
    long rf = x_fcntl(ZD_VSEAT_FD, F_GETFD, 0);
    b4_check(dfd, &fails, "lost_bridge_fd_closed", rf == -1 && errno == EBADF, rf, 0, errno);
    struct zd_termios t;
    struct zd_kstat st;
    struct zd_statx sx;
    char lb[64];
    char rb[8];
    char wb[1] = {'x'};
    memset(&t, 0, sizeof(t));
    memset(&st, 0, sizeof(st));
    memset(&sx, 0, sizeof(sx));
    errno = 0;
    long r = x_ioctl(0, TCGETS, &t);
    b4_check(dfd, &fails, "lost_TCGETS_EIO", r == -1 && errno == EIO, r, 0, errno);
    errno = 0;
    r = x_fstat(0, &st);
    b4_check(dfd, &fails, "lost_fstat_EIO", r == -1 && errno == EIO, r, 0, errno);
    errno = 0;
    r = x_readlinkat(AT_FDCWD, "/proc/self/fd/0", lb, sizeof(lb));
    b4_check(dfd, &fails, "lost_readlink_EIO", r == -1 && errno == EIO, r, 0, errno);
    errno = 0;
    r = x_newfstatat(AT_FDCWD, "/dev/pts/0", &st, 0);
    b4_check(dfd, &fails, "lost_stat_EIO", r == -1 && errno == EIO, r, 0, errno);
    errno = 0;
    r = x_statx(AT_FDCWD, "/dev/pts/0", 0, ZD_STATX_BASIC_STATS, &sx);
    b4_check(dfd, &fails, "lost_statx_EIO", r == -1 && errno == EIO, r, 0, errno);
    errno = 0;
    r = x_openat(AT_FDCWD, "/dev/tty", O_RDWR, 0);
    b4_check(dfd, &fails, "lost_open_devtty_EIO", r == -1 && errno == EIO, r, 0, errno);
    errno = 0;
    r = x_openat(AT_FDCWD, "/dev/pts/0", O_RDWR, 0);
    b4_check(dfd, &fails, "lost_open_pts0_EIO", r == -1 && errno == EIO, r, 0, errno);
    errno = 0;
    r = x_read(0, rb, sizeof(rb));
    b4_check(dfd, &fails, "lost_read_EIO", r == -1 && errno == EIO, r, 0, errno);
    {
        struct iovec iov = {rb, sizeof(rb)};
        errno = 0;
        r = x_readv(0, &iov, 1);
        b4_check(dfd, &fails, "lost_readv_EIO", r == -1 && errno == EIO, r, 0, errno);
    }
    errno = 0;
    r = x_write(1, wb, 1);
    b4_check(dfd, &fails, "lost_write_EIO", r == -1 && errno == EIO, r, 0, errno);
    {
        struct iovec iov = {wb, 1};
        errno = 0;
        r = x_writev(1, &iov, 1);
        b4_check(dfd, &fails, "lost_writev_EIO", r == -1 && errno == EIO, r, 0, errno);
    }
    {
        int sid = -1;
        errno = 0;
        r = x_ioctl(0, TIOCGSID, &sid);
        b4_check(dfd, &fails, "lost_TIOCGSID_EIO", r == -1 && errno == EIO, r, sid, errno);
    }
    errno = 0;
    r = x_ioctl(0, TIOCSCTTY, 0);
    b4_check(dfd, &fails, "lost_TIOCSCTTY_EIO", r == -1 && errno == EIO, r, 0, errno);
    b4_emit(dfd, "ZD_VSEAT_SEAT_LOST_FAILS=%d\n", fails);
    if (fails == 0 && fail_count == before) {
        b4_emit(dfd, "ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK\n");
        b4_emit(dfd, "ZD_VSEAT_B4_SEAT_FAULT_OK=1\n");
        return 0;
    }
    b4_emit(dfd, "ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK=0\n");
    return 1;
}

/* Stage 0: set observable termios/winsize/fg_pgid, close every guest fd > 2
 * with raw close_range(3, ~0), then exec an external shell command that hands
 * off to the raw post-exec verifier. */
static int mode_close_range_exec(void) {
    struct zd_termios t;
    memset(&t, 0, sizeof(t));
    if (x_ioctl(0, TCGETS, &t) != 0) {
        printf("ZD_VSEAT_FAIL:close_range_TCGETS errno=%d\n", errno);
        return 1;
    }
    t.cc[2] = 8; /* VERASE */
    if (x_ioctl(0, TCSETS, &t) != 0) {
        printf("ZD_VSEAT_FAIL:close_range_TCSETS errno=%d\n", errno);
        return 1;
    }
    struct zd_winsize w;
    memset(&w, 0, sizeof(w));
    w.ws_row = 37;
    w.ws_col = 111;
    if (x_ioctl(0, TIOCSWINSZ, &w) != 0) {
        printf("ZD_VSEAT_FAIL:close_range_TIOCSWINSZ errno=%d\n", errno);
        return 1;
    }
    int pgrp = (int)getpgrp();
    if (x_ioctl(0, TIOCSPGRP, &pgrp) != 0) {
        printf("ZD_VSEAT_FAIL:close_range_TIOCSPGRP pgrp=%d errno=%d\n", pgrp, errno);
        return 1;
    }
    printf("ZD_VSEAT_CLOSE_RANGE_PREP=1 verase=8 rows=37 cols=111 pgrp=%d\n", pgrp);
    fflush(stdout);
    errno = 0;
    long cr = syscall(__NR_close_range, 3L, (long)0xffffffffL, 0L, 0L, 0L, 0L);
    if (cr != 0) {
        printf("ZD_VSEAT_FAIL:close_range_rc r=%ld errno=%d\n", cr, errno);
        return 1;
    }
    printf("ZD_VSEAT_CLOSE_RANGE_RC=0\n");
    fflush(stdout);
    static const char sh_cmd[] =
        "test -t 0 && echo ZD_VSEAT_CLOSE_RANGE_SH_TTY_OK=1 && "
        "stty -a >/dev/null 2>&1 && echo ZD_VSEAT_CLOSE_RANGE_SH_STTY_OK=1 && "
        "exec /tmp/zd_sv_vseat_test close-range-check";
    char *argv[] = {
        (char *)"/bin/sh",
        (char *)"-c",
        (char *)sh_cmd,
        NULL,
    };
    x_execve("/bin/sh", argv);
    printf("ZD_VSEAT_FAIL:close_range_execve errno=%d\n", errno);
    return 1;
}

/* Post-exec stage: verify termios/winsize/fg_pgid survived close_range+exec. */
static int mode_close_range_check(void) {
    int before = fail_count;
    struct zd_termios t;
    struct zd_winsize w;
    int pgrp = -1;
    memset(&t, 0, sizeof(t));
    memset(&w, 0, sizeof(w));
    errno = 0;
    long r1 = x_ioctl(0, TCGETS, &t);
    long r2 = x_ioctl(0, TIOCGWINSZ, &w);
    long r3 = x_ioctl(0, TIOCGPGRP, &pgrp);
    int self = (int)getpgrp();
    report("close_range_TCGETS",
           r1 == 0 && t.cc[2] == 8,
           r1, t.cc[2]);
    report("close_range_winsize",
           r2 == 0 && w.ws_row == 37 && w.ws_col == 111,
           r2, ((long)w.ws_row << 16) | w.ws_col);
    report("close_range_fg_pgid",
           r3 == 0 && pgrp > 1 && pgrp == self,
           r3, pgrp);
    struct zd_kstat st;
    memset(&st, 0, sizeof(st));
    errno = 0;
    long r4 = x_fstat(0, &st);
    report("close_range_fstat0",
           r4 == 0 && ((st.st_mode & ZD_S_IFMT) == ZD_S_IFCHR) &&
               st.st_dev == ZD_ST_DEV && st.st_ino == ZD_ST_INO,
           r4, (long)st.st_mode);
    errno = 0;
    long ttyfd = x_openat(AT_FDCWD, "/dev/tty", O_RDWR | O_CLOEXEC, 0);
    report("close_range_open_devtty", ttyfd >= 0, ttyfd, errno);
    if (ttyfd >= 0) {
        long rr = x_ioctl((int)ttyfd, TCGETS, &t);
        report("close_range_devtty_TCGETS", rr == 0, rr, errno);
        x_close((int)ttyfd);
    }
    printf("ZD_VSEAT_CLOSE_RANGE_FINAL verase=%u rows=%u cols=%u pgrp=%d getpgrp=%d\n",
           t.cc[2], w.ws_row, w.ws_col, pgrp, self);
    printf("ZD_VSEAT_CLOSE_RANGE_FAILS=%d\n", fail_count - before);
    if (fail_count == before) {
        printf("ZD_VSEAT_CLOSE_RANGE_AFTER_OK=1\n");
        fflush(stdout);
        return 0;
    }
    fflush(stdout);
    return 1;
}

/* Verify the seat fd is hidden in the internal fd domain: /proc/self/fd does
 * not list it, bridge fd 198 is closed, and old-entry close/fcntl do not
 * affect the active seat. */
static int mode_check_seat_hidden(void) {
    int before = fail_count;
    int has0 = 0, has1 = 0, has2 = 0;
    int saw_198 = 0, saw_ge900 = 0, numeric = 0;
    char list[256];
    size_t list_len = 0;
    list[0] = '\0';
    errno = 0;
    long dfd = x_openat(AT_FDCWD, "/proc/self/fd",
                        O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0);
    report("hidden_open_proc_fd", dfd >= 0, dfd, errno);
    if (dfd >= 0) {
        unsigned char buf[4096] __attribute__((aligned(8)));
        for (;;) {
            errno = 0;
            long n = syscall(__NR_getdents64, (long)dfd,
                             (long)(uintptr_t)buf, (long)sizeof(buf), 0L, 0L, 0L);
            if (n < 0) {
                printf("ZD_VSEAT_FAIL:getdents64 errno=%d\n", errno);
                fail_count++;
                break;
            }
            if (n == 0) break;
            for (long pos = 0; pos < n;) {
                struct zd_dirent64 *d = (struct zd_dirent64 *)(buf + pos);
                if (d->d_reclen == 0) break;
                int alldig = 1;
                unsigned long val = 0;
                int digits = 0;
                for (size_t i = 0; d->d_name[i] != '\0'; i++) {
                    char c = d->d_name[i];
                    if (c >= '0' && c <= '9') {
                        digits++;
                        if (digits <= 9) val = val * 10UL + (unsigned long)(c - '0');
                    } else {
                        alldig = 0;
                        break;
                    }
                }
                if (alldig && digits > 0) {
                    numeric++;
                    if (val == 0) has0 = 1;
                    if (val == 1) has1 = 1;
                    if (val == 2) has2 = 1;
                    if (val == ZD_VSEAT_FD) saw_198 = 1;
                    if (val >= 900UL) saw_ge900 = 1;
                    int w = snprintf(list + list_len, sizeof(list) - list_len,
                                     "%s%lu", list_len ? "," : "", val);
                    if (w > 0 && (size_t)w < sizeof(list) - list_len) {
                        list_len += (size_t)w;
                    }
                }
                pos += d->d_reclen;
            }
        }
        x_close((int)dfd);
    }
    printf("ZD_VSEAT_PROC_FD_SCAN numeric=%d has0=%d has1=%d has2=%d sees198=%d sees_ge900=%d list=%s\n",
           numeric, has0, has1, has2, saw_198, saw_ge900, list);
    if (numeric < 3 || !has0 || !has1 || !has2 || saw_198 || saw_ge900) {
        printf("ZD_VSEAT_FAIL:proc_fd_visibility numeric=%d has0=%d has1=%d has2=%d sees198=%d sees_ge900=%d\n",
               numeric, has0, has1, has2, saw_198, saw_ge900);
        fail_count++;
    }
    const char *efd = getenv("ZD_VSEAT_FD");
    report("hidden_bootstrap_env_absent", efd == NULL, efd != NULL, 0);
    errno = 0;
    long rf = x_fcntl(ZD_VSEAT_FD, F_GETFD, 0);
    report("hidden_fcntl198_EBADF", rf == -1 && errno == EBADF, rf, errno);
    errno = 0;
    long rc = x_close(ZD_VSEAT_FD);
    report("hidden_close198_EBADF", rc == -1 && errno == EBADF, rc, errno);
    errno = 0;
    long rs = x_fcntl(ZD_VSEAT_FD, F_SETFD, FD_CLOEXEC);
    report("hidden_cloexec198_EBADF", rs == -1 && errno == EBADF, rs, errno);
    errno = 0;
    long rd = x_fcntl(ZD_VSEAT_FD, F_DUPFD_CLOEXEC, 3);
    report("hidden_dup198_EBADF", rd == -1 && errno == EBADF, rd, errno);
    errno = 0;
    char lb[64];
    long rl = x_readlinkat(AT_FDCWD, "/proc/self/fd/198", lb, sizeof(lb));
    report("hidden_proc_198_ENOENT", rl == -1 && errno == ENOENT, rl, errno);
    struct zd_termios t;
    struct zd_winsize w;
    int pgrp = -1;
    memset(&t, 0, sizeof(t));
    memset(&w, 0, sizeof(w));
    errno = 0;
    long r1 = x_ioctl(0, TCGETS, &t);
    long r2 = x_ioctl(0, TIOCGWINSZ, &w);
    long r3 = x_ioctl(0, TIOCGPGRP, &pgrp);
    report("hidden_seat_ioctl_after_198",
           r1 == 0 && r2 == 0 && r3 == 0 && pgrp > 1, r1, r2);
    struct zd_kstat st;
    memset(&st, 0, sizeof(st));
    long r4 = x_fstat(0, &st);
    report("hidden_seat_fstat_after_198",
           r4 == 0 && ((st.st_mode & ZD_S_IFMT) == ZD_S_IFCHR) &&
               st.st_dev == ZD_ST_DEV && st.st_ino == ZD_ST_INO,
           r4, (long)st.st_mode);
    printf("ZD_VSEAT_SEAT_FD_HIDDEN_FAILS=%d\n", fail_count - before);
    if (fail_count == before) {
        printf("ZD_VSEAT_SEAT_FD_HIDDEN_OK=1\n");
        fflush(stdout);
        return 0;
    }
    fflush(stdout);
    return 1;
}

static volatile sig_atomic_t winch_got = 0;
static volatile sig_atomic_t winch_timeout = 0;
static void on_winch(int sig) {
    (void)sig;
    winch_got = 1;
}
static void on_alarm(int sig) {
    (void)sig;
    winch_timeout = 2;
}

static int mode_winch(void) {
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_winch;
    sigaction(SIGWINCH, &sa, NULL);
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_alarm;
    sigaction(SIGALRM, &sa, NULL);
    alarm(5);
    printf("ZD_VSEAT_WINCH_READY=1 pid=%d pgrp=%d\n", (int)getpid(), (int)getpgrp());
    fflush(stdout);
    while (!winch_got && !winch_timeout) {
        pause();
    }
    if (!winch_got) {
        printf("ZD_VSEAT_FAIL:winch_timeout\n");
        return 1;
    }
    struct zd_winsize w;
    memset(&w, 0, sizeof(w));
    long r = x_ioctl(0, TIOCGWINSZ, &w);
    int ok = r == 0 && w.ws_row == 40 && w.ws_col == 100;
    printf("ZD_VSEAT_WINCH_OK=%d rows=%u cols=%u\n", ok ? 1 : 0, w.ws_row, w.ws_col);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_winch_ioctl(void) {
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_winch;
    sigaction(SIGWINCH, &sa, NULL);
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_alarm;
    sigaction(SIGALRM, &sa, NULL);
    alarm(5);
    int pgrp = (int)getpgrp();
    long r1 = x_ioctl(0, TIOCSPGRP, &pgrp);
    struct zd_winsize w;
    w.ws_row = 33;
    w.ws_col = 101;
    w.ws_xpixel = 0;
    w.ws_ypixel = 0;
    long r2 = x_ioctl(0, TIOCSWINSZ, &w);
    while (!winch_got && !winch_timeout) {
        pause();
    }
    struct zd_winsize w2;
    memset(&w2, 0, sizeof(w2));
    long r3 = x_ioctl(0, TIOCGWINSZ, &w2);
    int ok = r1 == 0 && r2 == 0 && winch_got && !winch_timeout && r3 == 0
             && w2.ws_row == 33 && w2.ws_col == 101;
    printf("ZD_VSEAT_WINCH_IOCTL_OK=%d got=%d timeout=%d rows=%u cols=%u r1=%ld r2=%ld\n",
           ok ? 1 : 0, (int)winch_got, (int)winch_timeout, w2.ws_row, w2.ws_col, r1, r2);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_read_line(void) {
    char buf[128];
    memset(buf, 0, sizeof(buf));
    ssize_t n = read(0, buf, sizeof(buf) - 1);
    if (n < 0) {
        printf("ZD_VSEAT_FAIL:read_line errno=%d\n", errno);
        return 1;
    }
    printf("ZD_VSEAT_READ_LINE_OK=%d len=%ld\n", strcmp(buf, "abY\n") == 0 ? 1 : 0, (long)n);
    printf("ZD_VSEAT_READ_LINE_VAL=[%s]\n", buf);
    fflush(stdout);
    return strcmp(buf, "abY\n") == 0 ? 0 : 1;
}

static int mode_crash(void) {
    printf("ZD_VSEAT_CRASHING=1\n");
    fflush(stdout);
    kill((int)getpid(), SIGSEGV);
    return 0;
}

/* ===== T35 A batch 2: termios / job-control helper modes ===== */
#define ZD_VSEAT_VINTR 0
#define ZD_VSEAT_VQUIT 1
#define ZD_VSEAT_VERASE 2
#define ZD_VSEAT_VKILL 3
#define ZD_VSEAT_VEOF 4
#define ZD_VSEAT_VTIME 5
#define ZD_VSEAT_VMIN 6
#define ZD_VSEAT_VSUSP 10
#define ZD_VSEAT_VREPRINT 12
#define ZD_VSEAT_VWERASE 14
#define ZD_VSEAT_ISIG 0x1U
#define ZD_VSEAT_ICANON 0x2U
#define ZD_VSEAT_ECHO 0x8U
#define ZD_VSEAT_ECHOE 0x10U
#define ZD_VSEAT_ECHOK 0x20U
#define ZD_VSEAT_ECHOCTL 0x200U
#define ZD_VSEAT_ECHOKE 0x800U
#define ZD_VSEAT_IEXTEN 0x8000U
#define ZD_VSEAT_ONLCR 0x4U
#define ZD_VSEAT_ECHONL 0x40U
#define ZD_VSEAT_NOFLSH 0x80U

static void print_hex_bytes(const char *tag, const unsigned char *b, ssize_t n) {
    printf("ZD_VSEAT_B2_%s_LEN=%ld HEX=", tag, (long)n);
    for (ssize_t i = 0; i < n; i++) printf("%02x", (unsigned)b[i]);
    printf("\n");
    fflush(stdout);
}

static int mode_termios_set(void) {
    struct zd_termios t, orig, back;
    memset(&orig, 0, sizeof(orig));
    if (x_ioctl(0, TCGETS, &orig) != 0) {
        printf("ZD_VSEAT_B2_TERMIOS_FAIL:TCGETS errno=%d\n", errno);
        return 1;
    }
    t = orig;
    t.cc[ZD_VSEAT_VMIN] = 3;
    t.cc[ZD_VSEAT_VTIME] = 2;
    t.cc[ZD_VSEAT_VEOF] = 5;
    t.cc[ZD_VSEAT_VERASE] = 8;
    t.cc[ZD_VSEAT_VKILL] = 21;
    t.cc[ZD_VSEAT_VWERASE] = 23;
    t.cc[ZD_VSEAT_VREPRINT] = 18;
    t.cc[ZD_VSEAT_VINTR] = 3;
    t.cc[ZD_VSEAT_VQUIT] = 28;
    t.cc[ZD_VSEAT_VSUSP] = 26;
    t.lflag &= ~(ZD_VSEAT_ECHOE | ZD_VSEAT_ECHOK | ZD_VSEAT_ECHOCTL |
                 ZD_VSEAT_ECHOKE | ZD_VSEAT_IEXTEN);
    t.oflag &= ~ZD_VSEAT_ONLCR;
    if (x_ioctl(0, TCSETS, &t) != 0) {
        printf("ZD_VSEAT_B2_TERMIOS_FAIL:TCSETS errno=%d\n", errno);
        return 1;
    }
    memset(&back, 0, sizeof(back));
    if (x_ioctl(0, TCGETS, &back) != 0) {
        printf("ZD_VSEAT_B2_TERMIOS_FAIL:TCGETS2 errno=%d\n", errno);
        return 1;
    }
    int ok = memcmp(&t, &back, sizeof(t)) == 0;
    printf("ZD_VSEAT_B2_TERMIOS_SET_OK=%d\n", ok ? 1 : 0);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_termios_edit(void) {
    char buf[128];
    for (int i = 0; i < 4; i++) {
        memset(buf, 0, sizeof(buf));
        ssize_t n = read(0, buf, sizeof(buf) - 1);
        if (n < 0 && errno == EINTR) { i--; continue; }
        if (n < 0) {
            printf("ZD_VSEAT_B2_EDIT_FAIL:read%d errno=%d\n", i, errno);
            return 1;
        }
        char tag[32];
        snprintf(tag, sizeof(tag), "EDIT_LINE_%d", i);
        print_hex_bytes(tag, (unsigned char *)buf, n);
    }
    struct zd_termios t;
    memset(&t, 0, sizeof(t));
    if (x_ioctl(0, TCGETS, &t) != 0) return 1;
    t.lflag &= ~ZD_VSEAT_ECHOCTL;
    if (x_ioctl(0, TCSETS, &t) != 0) return 1;
    printf("ZD_VSEAT_B2_EDIT_READY5=1\n");
    fflush(stdout);
    memset(buf, 0, sizeof(buf));
    ssize_t n = read(0, buf, sizeof(buf) - 1);
    if (n < 0) return 1;
    print_hex_bytes("EDIT_LINE_4", (unsigned char *)buf, n);
    printf("ZD_VSEAT_B2_TERMIOS_EDIT_OK=1\n");
    fflush(stdout);
    return 0;
}

static int mode_vmin_vtime(void) {
    struct zd_termios orig, t;
    memset(&orig, 0, sizeof(orig));
    if (x_ioctl(0, TCGETS, &orig) != 0) return 1;
    t = orig;
    t.lflag &= ~(ZD_VSEAT_ICANON | ZD_VSEAT_ECHO);
    char buf[32];
    memset(buf, 0, sizeof(buf));
    t.cc[ZD_VSEAT_VMIN] = 2;
    t.cc[ZD_VSEAT_VTIME] = 0;
    if (x_ioctl(0, TCSETS, &t) != 0) return 1;
    printf("ZD_VSEAT_B2_VT_READY=m2t0\n");
    fflush(stdout);
    ssize_t n = read(0, buf, sizeof(buf));
    print_hex_bytes("VT_M2T0", (unsigned char *)buf, n);

    t.cc[ZD_VSEAT_VMIN] = 0;
    t.cc[ZD_VSEAT_VTIME] = 1;
    if (x_ioctl(0, TCSETS, &t) != 0) return 1;
    printf("ZD_VSEAT_B2_VT_READY=m0t1\n");
    fflush(stdout);
    memset(buf, 0, sizeof(buf));
    n = read(0, buf, sizeof(buf));
    print_hex_bytes("VT_M0T1_EMPTY", (unsigned char *)buf, n);

    printf("ZD_VSEAT_B2_VT_READY=m0t1_data\n");
    fflush(stdout);
    memset(buf, 0, sizeof(buf));
    n = read(0, buf, sizeof(buf));
    print_hex_bytes("VT_M0T1_DATA", (unsigned char *)buf, n);

    t.cc[ZD_VSEAT_VMIN] = 2;
    t.cc[ZD_VSEAT_VTIME] = 2;
    if (x_ioctl(0, TCSETS, &t) != 0) return 1;
    printf("ZD_VSEAT_B2_VT_READY=m2t2\n");
    fflush(stdout);
    memset(buf, 0, sizeof(buf));
    n = read(0, buf, sizeof(buf));
    print_hex_bytes("VT_M2T2_PARTIAL", (unsigned char *)buf, n);

    if (x_ioctl(0, TCSETS, &orig) != 0) return 1;
    printf("ZD_VSEAT_B2_VMIN_VTIME_HELPER_OK=1\n");
    fflush(stdout);
    return 0;
}

static int mode_veof(void) {
    char buf[128];
    printf("ZD_VSEAT_B2_VEOF_READY=partial\n");
    fflush(stdout);
    memset(buf, 0, sizeof(buf));
    ssize_t n = read(0, buf, sizeof(buf) - 1);
    print_hex_bytes("VEOF_PARTIAL", (unsigned char *)buf, n);

    printf("ZD_VSEAT_B2_VEOF_READY=empty\n");
    fflush(stdout);
    memset(buf, 0, sizeof(buf));
    n = read(0, buf, sizeof(buf) - 1);
    print_hex_bytes("VEOF_EMPTY", (unsigned char *)buf, n);

    printf("ZD_VSEAT_B2_VEOF_READY=after\n");
    fflush(stdout);
    memset(buf, 0, sizeof(buf));
    n = read(0, buf, sizeof(buf) - 1);
    print_hex_bytes("VEOF_AFTER", (unsigned char *)buf, n);
    printf("ZD_VSEAT_B2_VEOF_HELPER_OK=1\n");
    fflush(stdout);
    return 0;
}

static volatile sig_atomic_t b2_quit_got = 0;
static void b2_on_quit(int sig) {
    (void)sig;
    b2_quit_got = 1;
}

static int mode_quit_wait(void) {
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = b2_on_quit;
    if (sigaction(SIGQUIT, &sa, NULL) != 0) return 1;
    printf("ZD_VSEAT_B2_QUIT_READY=1\n");
    fflush(stdout);
    while (!b2_quit_got) pause();
    printf("ZD_VSEAT_B2_QUIT_SIGNAL_OK=1\n");
    fflush(stdout);
    return 0;
}

static int mode_bg_read(void) {
    printf("ZD_VSEAT_B2_BG_READ_READY=1\n");
    fflush(stdout);
    char buf[128];
    for (;;) {
        memset(buf, 0, sizeof(buf));
        ssize_t n = read(0, buf, sizeof(buf) - 1);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) {
            printf("ZD_VSEAT_B2_BG_READ_FAIL errno=%d\n", errno);
            return 1;
        }
        print_hex_bytes("BG_READ", (unsigned char *)buf, n);
        printf("ZD_VSEAT_B2_BG_READ_RESUMED_OK=1\n");
        fflush(stdout);
        return 0;
    }
}

static int mode_bg_write(void) {
    struct zd_termios t;
    memset(&t, 0, sizeof(t));
    if (x_ioctl(0, TCGETS, &t) == 0) {
        t.lflag |= 0x100U; /* TOSTOP */
        (void)x_ioctl(0, TCSETS, &t);
    }
    const char msg[] = "ZD_VSEAT_B2_BG_WRITE_RESUMED_OK=1\n";
    for (;;) {
        errno = 0;
        long r = syscall(__NR_write, 1L, (long)msg, (long)(sizeof(msg) - 1),
                         0L, 0L, 0L);
        if (r < 0 && errno == EINTR) continue;
        if (r == (long)(sizeof(msg) - 1)) return 0;
        printf("ZD_VSEAT_B2_BG_WRITE_FAIL r=%ld errno=%d\n", r, errno);
        return 1;
    }
}

static int mode_bg_tcsetpgrp(void) {
    printf("ZD_VSEAT_B2_BG_TCSET_READY=1 pgrp=%d\n", (int)getpgrp());
    fflush(stdout);
    int pgrp = (int)getpgrp();
    for (;;) {
        errno = 0;
        long r = x_ioctl(0, TIOCSPGRP, &pgrp);
        if (r < 0 && errno == EINTR) continue;
        if (r == 0) {
            printf("ZD_VSEAT_B2_BG_TCSET_RESUMED_OK=1\n");
            fflush(stdout);
            return 0;
        }
        printf("ZD_VSEAT_B2_BG_TCSET_FAIL errno=%d\n", errno);
        return 1;
    }
}

/* ===== T35 A batch 3: session/ctty and multi-iovec readv boundary helpers ===== */

static int mode_session_ctty(void) {
    int before = fail_count;
    int pid = (int)getpid();
    long pgid = x_getpgid(0);
    long sid = x_getsid(0);
    long sid_pid = x_getsid(pid);
    printf("ZD_VSEAT_B3_SESSION_PID=%d\n", pid);
    printf("ZD_VSEAT_B3_SESSION_PGID=%ld\n", pgid);
    printf("ZD_VSEAT_B3_SESSION_SID=%ld\n", sid);
    printf("ZD_VSEAT_B3_SESSION_GETSID_PID=%ld\n", sid_pid);
    report("session_leader_sid_pgid_pid",
           pid > 1 && pgid == (long)pid && sid == (long)pid &&
               sid_pid == (long)pid,
           sid, pgid);

    errno = 0;
    long sr = x_setsid();
    int sr_err = errno;
    printf("ZD_VSEAT_B3_SESSION_SELF_SETSID_RET=%ld ERRNO=%d\n", sr, sr_err);
    report("setsid_denied_EPERM", sr == -1 && sr_err == EPERM, sr, sr_err);
    report("setsid_leaves_sid", x_getsid(0) == (long)pid, x_getsid(0), pid);

    errno = 0;
    long cr = x_ioctl(0, TIOCSCTTY, NULL);
    int cr_err = errno;
    printf("ZD_VSEAT_B3_SESSION_TIOCSCTTY_SELF_RET=%ld ERRNO=%d\n", cr, cr_err);
    report("tiocsctty_leader_idempotent", cr == 0, cr, cr_err);

    int raw_sid = -1;
    errno = 0;
    long gr = x_ioctl(0, TIOCGSID, &raw_sid);
    int gr_err = errno;
    printf("ZD_VSEAT_B3_SESSION_TIOCGSID_RAW_RET=%ld SID=%d ERRNO=%d\n",
           gr, raw_sid, gr_err);
    report("tiocgsid_matches_session",
           gr == 0 && raw_sid == pid, gr, raw_sid);
    pid_t libc_sid = tcgetsid(0);
    printf("ZD_VSEAT_B3_SESSION_TCGETSID_LIBC=%d\n", (int)libc_sid);
    report("tcgetsid_libc_matches_session", (int)libc_sid == pid, libc_sid, pid);

    long tfd = x_openat(AT_FDCWD, "/dev/tty", O_RDWR | O_CLOEXEC, 0);
    int tty_ok = 0, tty_sid = -1;
    struct zd_termios tt;
    memset(&tt, 0, sizeof(tt));
    if (tfd >= 0) {
        long tr = x_ioctl((int)tfd, TCGETS, &tt);
        long ts = x_ioctl((int)tfd, TIOCGSID, &tty_sid);
        tty_ok = tr == 0 && ts == 0 && tty_sid == pid;
        x_close((int)tfd);
    }
    printf("ZD_VSEAT_B3_SESSION_DEVT_TTY_FD=%ld OK=%d SID=%d\n",
           tfd, tty_ok ? 1 : 0, tty_sid);
    report("dev_tty_reopen_session_identity", tty_ok, tfd, tty_sid);

    int pgrp = -1;
    errno = 0;
    long pr = x_ioctl(0, TIOCGPGRP, &pgrp);
    printf("ZD_VSEAT_B3_SESSION_FG_PGID=%d\n", pgrp);
    report("fg_pgrp_is_session_leader", pr == 0 && pgrp == pid, pr, pgrp);

    pid_t child = fork();
    if (child == 0) {
        int cpid = (int)getpid();
        long csid = x_getsid(0);
        long cpgid = x_getpgid(0);
        printf("ZD_VSEAT_B3_SESSION_CHILD_PID=%d\n", cpid);
        printf("ZD_VSEAT_B3_SESSION_CHILD_SID=%ld\n", csid);
        printf("ZD_VSEAT_B3_SESSION_CHILD_PGID=%ld\n", cpgid);
        errno = 0;
        long csr = x_setsid();
        int csr_err = errno;
        printf("ZD_VSEAT_B3_SESSION_CHILD_SETSID_RET=%ld ERRNO=%d\n",
               csr, csr_err);
        errno = 0;
        long ccr = x_ioctl(0, TIOCSCTTY, NULL);
        int ccr_err = errno;
        printf("ZD_VSEAT_B3_SESSION_CHILD_TIOCSCTTY_RET=%ld ERRNO=%d\n",
               ccr, ccr_err);
        fflush(stdout);
        _exit(0);
    }
    if (child < 0) {
        report("session_fork", 0, child, errno);
    } else {
        int wstatus = 0;
        pid_t wr = waitpid(child, &wstatus, 0);
        report("session_child_reaped",
               wr == child && WIFEXITED(wstatus) && WEXITSTATUS(wstatus) == 0,
               wr, wstatus);
        int fg2 = -1;
        long r2 = x_ioctl(0, TIOCGPGRP, &fg2);
        report("session_parent_fg_unchanged_after_child",
               r2 == 0 && fg2 == pid && x_getsid(0) == (long)pid,
               r2, fg2);
    }

    printf("ZD_VSEAT_B3_SESSION_CTTY_HELPER_OK=%d\n",
           fail_count == before ? 1 : 0);
    fflush(stdout);
    return fail_count == before ? 0 : 1;
}

static int readv_set_mode(struct zd_termios *orig, int canonical,
                          unsigned char vmin, unsigned char vtime) {
    memset(orig, 0, sizeof(*orig));
    if (x_ioctl(0, TCGETS, orig) != 0) return -1;
    struct zd_termios t = *orig;
    t.lflag &= ~ZD_VSEAT_ECHO;
    if (canonical)
        t.lflag |= ZD_VSEAT_ICANON;
    else
        t.lflag &= ~ZD_VSEAT_ICANON;
    t.cc[ZD_VSEAT_VMIN] = vmin;
    t.cc[ZD_VSEAT_VTIME] = vtime;
    return (int)x_ioctl(0, TCSETS, &t);
}

static int mode_veof_multi(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 1, 1, 0) != 0) return 1;
    unsigned char buf[16];
    memset(buf, 0, sizeof(buf));
    printf("ZD_VSEAT_B3_VEOF_MULTI_READY=1\n");
    fflush(stdout);
    /* Give the host time to publish both empty-buffer VEOF events before the
     * first guest read consumes anything. */
    usleep(300000);
    errno = 0;
    long n1 = x_read(0, buf, sizeof(buf));
    int e1 = errno;
    printf("ZD_VSEAT_B3_VEOF_MULTI_FIRST_RET=%ld ERRNO=%d\n", n1, e1);
    fflush(stdout);
    errno = 0;
    long n2 = x_read(0, buf, sizeof(buf));
    int e2 = errno;
    printf("ZD_VSEAT_B3_VEOF_MULTI_SECOND_RET=%ld ERRNO=%d\n", n2, e2);
    fflush(stdout);
    memset(buf, 0, sizeof(buf));
    errno = 0;
    long n3 = x_read(0, buf, sizeof(buf));
    int e3 = errno;
    printf("ZD_VSEAT_B3_VEOF_MULTI_TAIL_RET=%ld ERRNO=%d TAIL=", n3, e3);
    for (long i = 0; i < (n3 > 0 ? n3 : 0); i++)
        printf("%02x", (unsigned)buf[i]);
    printf("\n");
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    int ok = n1 == 0 && e1 == 0 && n2 == 0 && e2 == 0 && n3 == 5 &&
             e3 == 0 && memcmp(buf, "tail\n", 5) == 0;
    printf("ZD_VSEAT_B3_VEOF_MULTI_HELPER_OK=%d\n", ok ? 1 : 0);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_readv_min(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 0, 2, 0) != 0) return 1;
    unsigned char a[4] = {0}, b[4] = {0};
    struct iovec iov[2] = {{a, 1}, {b, 3}};
    printf("ZD_VSEAT_B3_READV_MIN_READY=1\n");
    fflush(stdout);
    errno = 0;
    long n = x_readv(0, iov, 2);
    int e = errno;
    printf("ZD_VSEAT_B3_READV_MIN_RET=%ld ERRNO=%d A0=%02x B0=%02x B1=%02x\n",
           n, e, (unsigned)a[0], (unsigned)b[0], (unsigned)b[1]);
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    return (n == 2 && e == 0 && a[0] == 0x78 && b[0] == 0x79) ? 0 : 1;
}

static int mode_readv_timeout(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 0, 0, 1) != 0) return 1;
    unsigned char a[2] = {0}, b[2] = {0};
    struct iovec iov[2] = {{a, 1}, {b, 1}};
    printf("ZD_VSEAT_B3_READV_TIMEOUT_READY=1\n");
    fflush(stdout);
    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    errno = 0;
    long n = x_readv(0, iov, 2);
    int e = errno;
    clock_gettime(CLOCK_MONOTONIC, &t1);
    long ms = (t1.tv_sec - t0.tv_sec) * 1000L +
              (t1.tv_nsec - t0.tv_nsec) / 1000000L;
    printf("ZD_VSEAT_B3_READV_TIMEOUT_RET=%ld ERRNO=%d MS=%ld\n", n, e, ms);
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    return (n == 0 && e == 0) ? 0 : 1;
}

static int mode_readv_eof(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 1, 1, 0) != 0) return 1;
    unsigned char a[2] = {0}, b[2] = {0};
    struct iovec iov[2] = {{a, 1}, {b, 1}};
    printf("ZD_VSEAT_B3_READV_EOF_READY=empty\n");
    fflush(stdout);
    errno = 0;
    long n0 = x_readv(0, iov, 2);
    int e0 = errno;
    printf("ZD_VSEAT_B3_READV_EOF_RET=%ld ERRNO=%d\n", n0, e0);
    memset(a, 0, sizeof(a));
    memset(b, 0, sizeof(b));
    printf("ZD_VSEAT_B3_READV_EOF_READY=partial\n");
    fflush(stdout);
    errno = 0;
    long n1 = x_readv(0, iov, 2);
    int e1 = errno;
    printf("ZD_VSEAT_B3_READV_EOF_PARTIAL_RET=%ld ERRNO=%d A0=%02x B0=%02x\n",
           n1, e1, (unsigned)a[0], (unsigned)b[0]);
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    return (n0 == 0 && e0 == 0 && n1 == 2 && e1 == 0 &&
            a[0] == 'a' && b[0] == 'b') ? 0 : 1;
}

/* ===== T35 A batch 4: F2/F3/F4/F5/F6/F7 behavioral boundary helpers ===== */

static int mode_eof_ack_fault(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 1, 1, 0) != 0) return 1;
    unsigned char buf[8];
    memset(buf, 0, sizeof(buf));
    printf("ZD_VSEAT_B4_EOF_FAULT_READY=1\n");
    fflush(stdout);
    usleep(700000);
    alarm(3);
    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    errno = 0;
    long r = x_read(0, buf, sizeof(buf));
    int e = errno;
    clock_gettime(CLOCK_MONOTONIC, &t1);
    long ms = (t1.tv_sec - t0.tv_sec) * 1000L +
              (t1.tv_nsec - t0.tv_nsec) / 1000000L;
    printf("ZD_VSEAT_B4_EOF_FAULT_RET=%ld ERRNO=%d MS=%ld\n", r, e, ms);
    fflush(stdout);
    return (r == -1 && e == EBUSY && ms < 1000) ? 0 : 1;
}

static int mode_fd900_passthrough(void) {
    int before = fail_count;
    struct zd_termios t;
    memset(&t, 0, sizeof(t));
    errno = 0;
    long rt = x_ioctl(0, TCGETS, &t);
    int plain = (rt == -1 && errno == ENOTTY) ? 1 : 0;
    printf("ZD_VSEAT_B4_PLAIN_MODE=%d\n", plain);
    fflush(stdout);
    static const int targets[3] = {3, 900, 1000};
    for (int ti = 0; ti < 3; ti++) {
        for (int kind = 0; kind < 3; kind++) {
            int target = targets[ti];
            int sv[2] = {-1, -1};
            int peer = -1;
            long orig = -1;
            if (kind == 0 || kind == 1) {
                int cr = (kind == 0) ? pipe(sv) : socketpair(AF_UNIX, SOCK_STREAM, 0, sv);
                if (cr != 0) {
                    printf("ZD_VSEAT_FAIL:fd900_create kind=%d errno=%d\n", kind, errno);
                    fail_count++;
                    continue;
                }
                orig = sv[0];
                peer = sv[1];
            } else {
                const char *path = "/tmp/zd_vseat_b4_fd900_file";
                struct zd_termios dummy;
                (void)dummy;
                long f = x_openat(AT_FDCWD, path, O_RDWR | O_CREAT | O_TRUNC, 0600);
                if (f < 0) {
                    printf("ZD_VSEAT_FAIL:fd900_file_open errno=%d\n", errno);
                    fail_count++;
                    continue;
                }
                long wr = x_write((int)f, "abcdef", 6);
                x_close((int)f);
                if (wr != 6) {
                    printf("ZD_VSEAT_FAIL:fd900_file_write wr=%ld errno=%d\n", wr, errno);
                    fail_count++;
                    continue;
                }
                f = x_openat(AT_FDCWD, path, O_RDONLY, 0);
                if (f < 0) {
                    printf("ZD_VSEAT_FAIL:fd900_file_reopen errno=%d\n", errno);
                    fail_count++;
                    continue;
                }
                orig = f;
            }
            int moved = 0;
            if ((int)orig != target) {
                x_close(target);
                errno = 0;
                long dr = x_dup3((int)orig, target);
                if (dr != target) {
                    printf("ZD_VSEAT_FAIL:fd900_dup3 target=%d kind=%d r=%ld errno=%d\n",
                           target, kind, dr, errno);
                    fail_count++;
                    x_close((int)orig);
                    if (peer >= 0) x_close(peer);
                    continue;
                }
                x_close((int)orig);
                moved = 1;
            }
            (void)moved;
            if (peer >= 0) {
                long wr = x_write(peer, "abcdef", 6);
                if (wr != 6) {
                    printf("ZD_VSEAT_FAIL:fd900_peer_write target=%d kind=%d wr=%ld errno=%d\n",
                           target, kind, wr, errno);
                    fail_count++;
                }
            }
            struct zd_kstat st;
            memset(&st, 0, sizeof(st));
            errno = 0;
            long fr = x_fstat(target, &st);
            unsigned int want_type = (kind == 0) ? 0010000U
                                   : (kind == 1) ? 0140000U : 0100000U;
            unsigned int got_type = (unsigned int)(st.st_mode & 0170000U);
            char nm[80];
            snprintf(nm, sizeof(nm), "fd%d_k%d_fstat", target, kind);
            report(nm, fr == 0 && got_type == want_type, fr,
                   ((long)got_type << 16) | (long)(st.st_mode & 0777));
            int avail = -1;
            errno = 0;
            long ir = x_ioctl(target, FIONREAD, &avail);
            int ie = errno;
            int iok = (kind == 2) ? !(ir == -1 && ie == EBADF)
                                  : (ir == 0 && avail == 6);
            snprintf(nm, sizeof(nm), "fd%d_k%d_ioctl", target, kind);
            report(nm, iok, ir, (long)avail);
            unsigned char a[2] = {0}, b[4] = {0};
            struct iovec iov[2] = {{a, 2}, {b, 4}};
            errno = 0;
            long rv = x_readv(target, iov, 2);
            int re = errno;
            snprintf(nm, sizeof(nm), "fd%d_k%d_readv", target, kind);
            report(nm, rv == 6 && re == 0 && memcmp(a, "ab", 2) == 0 &&
                           memcmp(b, "cdef", 4) == 0,
                   rv, (long)re);
            x_close(target);
            if (peer >= 0) x_close(peer);
            if (kind == 2) {
                unlink("/tmp/zd_vseat_b4_fd900_file");
            }
        }
    }
    if (plain) {
        pid_t pid = fork();
        if (pid == 0) {
            errno = 0;
            long sr = x_setsid();
            int se = errno;
            long sid = x_getsid(0);
            printf("ZD_VSEAT_B4_PLAIN_SETSID_RET=%ld ERRNO=%d SID_EQ_PID=%d\n",
                   sr, se, sid == (long)getpid() ? 1 : 0);
            fflush(stdout);
            _exit(0);
        }
        int ws = 0;
        if (pid > 0) {
            waitpid(pid, &ws, 0);
        }
    }
    printf("ZD_VSEAT_B4_FD900_FAILS=%d\n", fail_count - before);
    if (fail_count == before) {
        printf("ZD_VSEAT_B4_FD900_HELPER_OK=1\n");
        fflush(stdout);
        return 0;
    }
    printf("ZD_VSEAT_B4_FD900_HELPER_OK=0\n");
    fflush(stdout);
    return 1;
}

static int mode_echonl(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 1, 1, 0) != 0) return 1;
    struct zd_termios t = orig;
    t.lflag &= ~(ZD_VSEAT_ECHO | ZD_VSEAT_ECHOE);
    t.lflag |= ZD_VSEAT_ECHONL;
    errno = 0;
    long sr = x_ioctl(0, TCSETS, &t);
    if (sr != 0) {
        printf("ZD_VSEAT_FAIL:echonl_set errno=%d\n", errno);
        return 1;
    }
    unsigned char buf[8] = {0};
    printf("ZD_VSEAT_B4_ECHONL_READY=1\n");
    fflush(stdout);
    errno = 0;
    long n = x_read(0, buf, sizeof(buf));
    int e = errno;
    printf("ZD_VSEAT_B4_ECHONL_RET=%ld ERRNO=%d HEX=", n, e);
    for (long i = 0; i < (n > 0 ? n : 0); i++)
        printf("%02x", (unsigned)buf[i]);
    printf("\n");
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    return (n == 5 && e == 0 && memcmp(buf, "line\n", 5) == 0) ? 0 : 1;
}

static volatile sig_atomic_t g_b4_intr_count = 0;

static void b4_intr_handler(int sig) {
    (void)sig;
    g_b4_intr_count++;
}

static int mode_noflsh(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 1, 1, 0) != 0) return 1;
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = b4_intr_handler;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGINT, &sa, NULL);
    g_b4_intr_count = 0;
    struct zd_termios t = orig;
    t.lflag &= ~(ZD_VSEAT_ECHO | ZD_VSEAT_ECHOE);
    t.lflag |= ZD_VSEAT_NOFLSH | ZD_VSEAT_ISIG;
    errno = 0;
    long sr = x_ioctl(0, TCSETS, &t);
    if (sr != 0) {
        printf("ZD_VSEAT_FAIL:noflsh_set errno=%d\n", errno);
        return 1;
    }
    unsigned char buf[16] = {0};
    printf("ZD_VSEAT_B4_NOFLSH_READY=1\n");
    fflush(stdout);
    errno = 0;
    long n = -1;
    int e = 0;
    for (int i = 0; i < 8; i++) {
        errno = 0;
        n = x_read(0, buf, sizeof(buf));
        e = errno;
        if (!(n == -1 && e == EINTR)) {
            break;
        }
    }
    printf("ZD_VSEAT_B4_NOFLSH_RET=%ld ERRNO=%d INTR=%d HEX=", n, e,
           (int)g_b4_intr_count);
    for (long i = 0; i < (n > 0 ? n : 0); i++)
        printf("%02x", (unsigned)buf[i]);
    printf("\n");
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    return (n == 5 && e == 0 && memcmp(buf, "keep\n", 5) == 0 &&
            g_b4_intr_count >= 1)
               ? 0
               : 1;
}

static int mode_sigttin_fail(const char *how) {
    int is_ignore = (strcmp(how, "ignore") == 0);
    const char *tag = is_ignore ? "IGNORE" : "BLOCK";
    if (is_ignore) {
        signal(SIGTTIN, SIG_IGN);
    } else {
        sigset_t set;
        sigemptyset(&set);
        sigaddset(&set, SIGTTIN);
        if (sigprocmask(SIG_BLOCK, &set, NULL) != 0) {
            printf("ZD_VSEAT_FAIL:sigttin_block errno=%d\n", errno);
            return 1;
        }
    }
    printf("ZD_VSEAT_B4_SIGTTIN_%s_READY=1\n", tag);
    fflush(stdout);
    unsigned char c = 0;
    errno = 0;
    long r = x_read(0, &c, 1);
    int e = errno;
    printf("ZD_VSEAT_B4_SIGTTIN_%s_RET=%ld ERRNO=%d\n", tag, r, e);
    fflush(stdout);
    return (r == -1 && e == EIO) ? 0 : 1;
}

static int mode_readv_badargs(void) {
    int before = fail_count;
    unsigned char buf[4] = {0};
    struct iovec iov[1] = {{buf, 1}};
    errno = 0;
    long r0 = x_readv(0, iov, 0);
    report("readv_iovcnt0_EINVAL", r0 == -1 && errno == EINVAL, r0, errno);
    errno = 0;
    long rn = x_readv(0, iov, -1);
    report("readv_iovcnt_neg_EINVAL", rn == -1 && errno == EINVAL, rn, errno);
    errno = 0;
    long rl = x_readv(0, iov, 1025);
    report("readv_iovcnt1025_EINVAL", rl == -1 && errno == EINVAL, rl, errno);
    errno = 0;
    long rp = x_readv(0, (struct iovec *)(uintptr_t)1, 1);
    report("readv_bad_iov_EFAULT", rp == -1 && errno == EFAULT, rp, errno);
    printf("ZD_VSEAT_B4_READV_BADARGS_FAILS=%d\n", fail_count - before);
    if (fail_count == before) {
        printf("ZD_VSEAT_B4_READV_BADARGS_HELPER_OK=1\n");
        fflush(stdout);
        return 0;
    }
    printf("ZD_VSEAT_B4_READV_BADARGS_HELPER_OK=0\n");
    fflush(stdout);
    return 1;
}

static int mode_readv_partial(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 0, 1, 0) != 0) return 1;
    unsigned char a[1] = {0}, b[2] = {0}, c[3] = {0};
    struct iovec iov[3] = {{a, 1}, {b, 2}, {c, 3}};
    printf("ZD_VSEAT_B4_READV_PARTIAL_READY=1\n");
    fflush(stdout);
    errno = 0;
    long n = x_readv(0, iov, 3);
    int e = errno;
    printf("ZD_VSEAT_B4_READV_PARTIAL_RET=%ld ERRNO=%d A=%02x%02x%02x\n", n, e,
           (unsigned)a[0], (unsigned)b[0], (unsigned)b[1]);
    printf("ZD_VSEAT_B4_READV_PARTIAL_TAIL=%02x%02x%02x\n",
           (unsigned)c[0], (unsigned)c[1], (unsigned)c[2]);
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    return (n == 6 && e == 0 && a[0] == 'a' && b[0] == 'b' &&
            b[1] == 'c' && c[0] == 'd' && c[1] == 'e' && c[2] == 'f')
               ? 0
               : 1;
}

static int mode_readv_badptr(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 0, 1, 0) != 0) return 1;
    unsigned char a[2] = {0};
    struct iovec iov[2] = {{a, 2}, {(void *)(uintptr_t)1, 2}};
    printf("ZD_VSEAT_B4_READV_BADPTR_READY=1\n");
    fflush(stdout);
    errno = 0;
    long n = x_readv(0, iov, 2);
    int e = errno;
    printf("ZD_VSEAT_B4_READV_BADPTR_RET=%ld ERRNO=%d A0=%02x\n", n, e,
           (unsigned)a[0]);
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    return (n == -1 && e == EFAULT) ? 0 : 1;
}

static int mode_readv_cap(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 0, 1, 0) != 0) return 1;
    static unsigned char a[4096];
    static unsigned char b[4096];
    memset(a, 0, sizeof(a));
    memset(b, 0, sizeof(b));
    struct iovec iov[2] = {{a, sizeof(a)}, {b, sizeof(b)}};
    printf("ZD_VSEAT_B4_READV_CAP_READY=1\n");
    fflush(stdout);
    errno = 0;
    long n = x_readv(0, iov, 2);
    int e = errno;
    printf("ZD_VSEAT_B4_READV_CAP_RET=%ld ERRNO=%d A0=%02x ALAST=%02x B0=%02x\n",
           n, e, (unsigned)a[0], (unsigned)a[4095], (unsigned)b[0]);
    (void)x_ioctl(0, TCSETS, &orig);
    fflush(stdout);
    return (n == 4096 && e == 0 && a[0] == 'A' && a[4095] == 'A' && b[0] == 0)
               ? 0
               : 1;
}

static int mode_vtime_race(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 0, 0, 2) != 0) return 1;
    printf("ZD_VSEAT_B4_VTIME_RACE_READY=1\n");
    fflush(stdout);
    pid_t ch = fork();
    if (ch == 0) {
        usleep(400000);
        alarm(4);
        unsigned char b[4] = {0};
        errno = 0;
        long r = x_read(0, b, sizeof(b));
        int e = errno;
        printf("ZD_VSEAT_B4_VTIME_RACE_CHILD_RET=%ld ERRNO=%d\n", r, e);
        fflush(stdout);
        _exit(0);
    }
    if (ch < 0) {
        printf("ZD_VSEAT_FAIL:vtime_fork errno=%d\n", errno);
        return 1;
    }
    usleep(400000);
    alarm(4);
    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    unsigned char b[4] = {0};
    errno = 0;
    long r = x_read(0, b, sizeof(b));
    int e = errno;
    clock_gettime(CLOCK_MONOTONIC, &t1);
    long ms = (t1.tv_sec - t0.tv_sec) * 1000L +
              (t1.tv_nsec - t0.tv_nsec) / 1000000L;
    int ws = 0;
    waitpid(ch, &ws, 0);
    alarm(0);
    (void)x_ioctl(0, TCSETS, &orig);
    printf("ZD_VSEAT_B4_VTIME_RACE_PARENT_RET=%ld ERRNO=%d MS=%ld\n", r, e, ms);
    fflush(stdout);
    if (r < 0 || e != 0 || ms > 900) {
        return 1;
    }
    return 0;
}

static int mode_vtime_first_byte(void) {
    struct zd_termios orig;
    if (readv_set_mode(&orig, 0, 2, 2) != 0) return 1;
    unsigned char b[4] = {0};
    printf("ZD_VSEAT_B4_VTIME_FIRST_READY=1\n");
    fflush(stdout);
    alarm(4);
    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    errno = 0;
    long r = x_read(0, b, sizeof(b));
    int e = errno;
    clock_gettime(CLOCK_MONOTONIC, &t1);
    long ms = (t1.tv_sec - t0.tv_sec) * 1000L +
              (t1.tv_nsec - t0.tv_nsec) / 1000000L;
    alarm(0);
    (void)x_ioctl(0, TCSETS, &orig);
    printf("ZD_VSEAT_B4_VTIME_FIRST_RET=%ld ERRNO=%d BYTE=%u MS=%ld\n",
           r, e, (unsigned)b[0], ms);
    fflush(stdout);
    return (r == 1 && e == 0 && b[0] == 'x' && ms <= 2500) ? 0 : 1;
}

static int mode_tiocspgrp_invalid(void) {
    int before = fail_count;
    int bad_host = (int)getppid();
    int bad_host_pgid = (int)x_getpgid(bad_host);
    int bad_any = 2147480000;
    int self = (int)getpgrp();
    struct zd_termios orig;
    if (readv_set_mode(&orig, 1, 1, 0) != 0) return 1;
    errno = 0;
    long r = x_ioctl(0, TIOCSPGRP, &self);
    report("tiocspgrp_valid_ok", r == 0, r, errno);
    errno = 0;
    r = x_ioctl(0, TIOCSPGRP, &bad_host);
    report("tiocspgrp_host_pid_EPERM", r == -1 && (errno == EPERM || errno == ESRCH),
           r, errno);
    errno = 0;
    r = x_ioctl(0, TIOCSPGRP, &bad_host_pgid);
    report("tiocspgrp_host_pgid_EPERM",
           r == -1 && (errno == EPERM || errno == ESRCH), r, errno);
    errno = 0;
    r = x_ioctl(0, TIOCSPGRP, &bad_any);
    report("tiocspgrp_nonexistent_ESRCH", r == -1 && errno == ESRCH, r, errno);
    (void)x_ioctl(0, TCSETS, &orig);
    printf("ZD_VSEAT_B4_TIOCSPGRP_INVALID_FAILS=%d\n", fail_count - before);
    if (fail_count == before) {
        printf("ZD_VSEAT_B4_TIOCSPGRP_INVALID_OK=1\n");
        fflush(stdout);
        return 0;
    }
    printf("ZD_VSEAT_B4_TIOCSPGRP_INVALID_OK=0\n");
    fflush(stdout);
    return 1;
}

static int mode_publish_check(void) {
    usleep(250000);
    int pid = (int)getpid();
    int pgid = (int)getpgrp();
    int sid = (int)x_getsid(0);
    int fg = -1;
    errno = 0;
    long r = x_ioctl(0, TIOCGPGRP, &fg);
    int e = errno;
    printf("ZD_VSEAT_B4_PUBLISH_PID=%d FG=%d R=%ld ERRNO=%d\n", pid, fg, r, e);
    int ok = (r == 0 && fg == pid && pgid == pid && sid == pid);
    printf("ZD_VSEAT_B4_PUBLISH_OK=%d\n", ok ? 1 : 0);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_tiocswinsz_invalid_fg(void) {
    printf("ZD_VSEAT_B4_TIOCSWINSZ_INVALID_READY=1\n");
    fflush(stdout);
    usleep(700000);
    struct zd_winsize w;
    memset(&w, 0, sizeof(w));
    w.ws_row = 33;
    w.ws_col = 101;
    errno = 0;
    long r = x_ioctl(0, TIOCSWINSZ, &w);
    int e = errno;
    printf("ZD_VSEAT_B4_TIOCSWINSZ_INVALID_RET=%ld ERRNO=%d\n", r, e);
    fflush(stdout);
    return (r == -1 && (e == EPERM || e == ESRCH)) ? 0 : 1;
}

/* ===== T35 A parity P0 guest helpers ===== */
static void p0_sleep_ms(int ms) {
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (long)(ms % 1000) * 1000000L;
    (void)syscall(__NR_nanosleep, (long)&ts, 0L, 0L, 0L, 0L, 0L);
}
static long long p0_now_ms(void) {
    struct timespec ts;
    ts.tv_sec = 0;
    ts.tv_nsec = 0;
    if (syscall(__NR_clock_gettime, (long)CLOCK_MONOTONIC, (long)&ts, 0L, 0L,
                0L, 0L) != 0)
        return -1;
    return (long long)ts.tv_sec * 1000LL + (long long)(ts.tv_nsec / 1000000L);
}
static void p0_hex(char *out, size_t cap, const unsigned char *b, size_t n) {
    static const char hd[] = "0123456789abcdef";
    size_t o = 0;
    if (cap == 0) return;
    for (size_t i = 0; i < n && o + 2 < cap; i++) {
        out[o++] = hd[(b[i] >> 4) & 0xf];
        out[o++] = hd[b[i] & 0xf];
    }
    out[o] = '\0';
}
static long p0_inq(int *out) {
    int v = -1;
    long r = x_ioctl(0, FIONREAD, &v);
    if (out) *out = v;
    return r;
}
static int p0_wait_inq_at_least(int want, int timeout_ms) {
    int last = -1;
    long long dl = p0_now_ms() + (long long)timeout_ms;
    for (;;) {
        if (p0_inq(&last) == 0 && last >= want) return last;
        if (p0_now_ms() >= dl) return last;
        p0_sleep_ms(10);
    }
}
static long p0_set_vmin_vtime(int vmin, int vtime, int canon) {
    struct zd_termios t;
    memset(&t, 0, sizeof(t));
    if (x_ioctl(0, TCGETS, &t) != 0) return -1;
    if (canon) t.lflag |= ZD_VSEAT_ICANON;
    else t.lflag &= ~(ZD_VSEAT_ICANON | ZD_VSEAT_ECHO);
    t.cc[ZD_VSEAT_VTIME] = (uint8_t)vtime;
    t.cc[ZD_VSEAT_VMIN] = (uint8_t)vmin;
    return x_ioctl(0, TCSETS, &t);
}

static int mode_p0_termios_default(void) {
    struct zd_termios t;
    memset(&t, 0, sizeof(t));
    errno = 0;
    long r = x_ioctl(0, TCGETS, &t);
    int e = errno;
    int defok = (r == 0) && ((t.iflag & P0_IUTF8) != 0) &&
                ((t.iflag & (P0_IXON | P0_IXOFF)) == 0);
    printf("ZD_VSEAT_P0_DEFAULT_RET=%ld ERRNO=%d IFLAG=%x DEF_OK=%d\n", r, e,
           t.iflag, defok);
    printf("ZD_VSEAT_P0_TERMIOS_READY=1\n");
    fflush(stdout);
    unsigned char b[64];
    char hx[192];
    long n1 = x_read(0, b, sizeof(b));
    p0_hex(hx, sizeof(hx), b, n1 > 0 ? (size_t)n1 : 0);
    printf("ZD_VSEAT_P0_EDIT1_RET=%ld HEX=%s\n", n1, hx);
    int ok1 = n1 == 2 && b[0] == 'A' && b[1] == '\n';
    fflush(stdout);
    long n2 = x_read(0, b, sizeof(b));
    p0_hex(hx, sizeof(hx), b, n2 > 0 ? (size_t)n2 : 0);
    printf("ZD_VSEAT_P0_EDIT2_RET=%ld HEX=%s\n", n2, hx);
    int ok2 = n2 == 2 && b[0] == 'B' && b[1] == '\n';
    fflush(stdout);
    long n3 = x_read(0, b, sizeof(b));
    p0_hex(hx, sizeof(hx), b, n3 > 0 ? (size_t)n3 : 0);
    printf("ZD_VSEAT_P0_EDIT3_RET=%ld HEX=%s\n", n3, hx);
    int ok3 = n3 == 4 && b[0] == 'x' && b[1] == 0x13 && b[2] == 'y' &&
              b[3] == '\n';
    int ok = defok && ok1 && ok2 && ok3;
    printf("ZD_VSEAT_P0_TERMIOS_HELPER_OK=%d\n", ok);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_p0_tcflush_inq(void) {
    printf("ZD_VSEAT_P0_INQ_STAGE=1\n");
    fflush(stdout);
    int i1 = p0_wait_inq_at_least(3, 3000);
    printf("ZD_VSEAT_P0_INQ1=%d\n", i1);
    errno = 0;
    long fr = x_ioctl(0, TCFLSH, (void *)0L);
    int fe = errno;
    printf("ZD_VSEAT_P0_TCFLUSH_IN_RET=%ld ERRNO=%d\n", fr, fe);
    int i2 = -1;
    (void)p0_inq(&i2);
    printf("ZD_VSEAT_P0_INQ2=%d\n", i2);
    long fl = x_fcntl(0, F_GETFL, 0);
    (void)x_fcntl(0, F_SETFL, fl | O_NONBLOCK);
    unsigned char b[16];
    errno = 0;
    long rr = x_read(0, b, sizeof(b));
    int re = errno;
    printf("ZD_VSEAT_P0_READ_AFTER_FLUSH=%ld ERRNO=%d\n", rr, re);
    (void)x_fcntl(0, F_SETFL, fl);
    fflush(stdout);
    printf("ZD_VSEAT_P0_INQ_STAGE=2\n");
    fflush(stdout);
    int i3 = p0_wait_inq_at_least(1, 3000);
    printf("ZD_VSEAT_P0_INQ3=%d\n", i3);
    errno = 0;
    long fr2 = x_ioctl(0, TCFLSH, (void *)0L);
    int fe2 = errno;
    printf("ZD_VSEAT_P0_TCFLUSH_VEOF_RET=%ld ERRNO=%d\n", fr2, fe2);
    int i4 = -1;
    (void)p0_inq(&i4);
    printf("ZD_VSEAT_P0_INQ4=%d\n", i4);
    fflush(stdout);
    printf("ZD_VSEAT_P0_INQ_STAGE=3\n");
    fflush(stdout);
    int i5 = p0_wait_inq_at_least(3, 3000);
    printf("ZD_VSEAT_P0_INQ5=%d\n", i5);
    errno = 0;
    long br = x_ioctl(0, TCFLSH, (void *)3L);
    int be = errno;
    printf("ZD_VSEAT_P0_TCFLSH_BAD=%ld ERRNO=%d\n", br, be);
    errno = 0;
    long bp = x_ioctl(0, FIONREAD, (void *)1L);
    int bpe = errno;
    printf("ZD_VSEAT_P0_INQ_BADPTR=%ld ERRNO=%d\n", bp, bpe);
    printf("ZD_VSEAT_P0_INQ_DONE=1\n");
    fflush(stdout);
    int ok = i1 == 3 && fr == 0 && fe == 0 && i2 == 0 && rr == -1 &&
             re == EAGAIN && i3 == 1 && fr2 == 0 && i4 == 0 && i5 == 3 &&
             br == -1 && be == EINVAL && bp == -1 && bpe == EFAULT;
    printf("ZD_VSEAT_P0_INQ_HELPER_OK=%d\n", ok);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_p0_tcflush_out(void) {
    printf("ZD_VSEAT_P0_OUT_READY=1\n");
    fflush(stdout);
    printf("ZD_VSEAT_P0_OUT_TOKEN_BEFORE\n");
    fflush(stdout);
    unsigned char b[32];
    (void)x_read(0, b, sizeof(b));
    errno = 0;
    long fr = x_ioctl(0, TCFLSH, (void *)1L);
    int fe = errno;
    printf("ZD_VSEAT_P0_OUT_TCOFLUSH_RET=%ld ERRNO=%d\n", fr, fe);
    printf("ZD_VSEAT_P0_OUT_TOKEN_AFTER\n");
    printf("ZD_VSEAT_P0_OUT_TOKEN2\n");
    fflush(stdout);
    memset(b, 0, sizeof(b));
    (void)x_read(0, b, sizeof(b));
    errno = 0;
    long fr2 = x_ioctl(0, TCFLSH, (void *)2L);
    int fe2 = errno;
    printf("ZD_VSEAT_P0_OUT_TCIOFLUSH_RET=%ld ERRNO=%d\n", fr2, fe2);
    printf("ZD_VSEAT_P0_OUT_TOKEN_AFTER2\n");
    errno = 0;
    long br = x_ioctl(0, TCFLSH, (void *)7L);
    int be = errno;
    printf("ZD_VSEAT_P0_OUT_TCFLSH_BAD=%ld ERRNO=%d\n", br, be);
    printf("ZD_VSEAT_P0_OUT_DONE=1\n");
    fflush(stdout);
    int ok = fr == 0 && fe == 0 && fr2 == 0 && fe2 == 0 && br == -1 &&
             be == EINVAL;
    return ok ? 0 : 1;
}

static int mode_p0_tcsbrk(void) {
    printf("ZD_VSEAT_P0_TCSBRK_READY=1\n");
    fflush(stdout);
    const char *tok = "ZD_VSEAT_P0_DRAIN_TOKEN\n";
    (void)x_write(1, tok, strlen(tok));
    errno = 0;
    long d = x_ioctl(0, TCSBRK, (void *)1L);
    int de = errno;
    printf("ZD_VSEAT_P0_TCSBRK_DRAIN_RET=%ld ERRNO=%d\n", d, de);
    errno = 0;
    long b0 = x_ioctl(0, TCSBRK, (void *)0L);
    int b0e = errno;
    printf("ZD_VSEAT_P0_TCSBRK_BREAK_RET=%ld ERRNO=%d\n", b0, b0e);
    errno = 0;
    long sb = x_ioctl(0, TIOCSBRK, (void *)0L);
    int sbe = errno;
    printf("ZD_VSEAT_P0_TIOCSBRK_RET=%ld ERRNO=%d\n", sb, sbe);
    errno = 0;
    long cb = x_ioctl(0, TIOCCBRK, (void *)0L);
    int cbe = errno;
    printf("ZD_VSEAT_P0_TIOCCBRK_RET=%ld ERRNO=%d\n", cb, cbe);
    errno = 0;
    long neg = x_ioctl(0, TCSBRK, (void *)-1L);
    int nege = errno;
    printf("ZD_VSEAT_P0_TCSBRK_NEG_RET=%ld ERRNO=%d\n", neg, nege);
    errno = 0;
    long d2 = x_ioctl(0, TCSBRK, (void *)2L);
    int d2e = errno;
    printf("ZD_VSEAT_P0_TCSBRK_ARG2_RET=%ld ERRNO=%d\n", d2, d2e);
    printf("ZD_VSEAT_P0_TCSBRK_DONE=1\n");
    fflush(stdout);
    int ok = d == 0 && de == 0 && b0 == -1 && b0e == EOPNOTSUPP &&
             sb == -1 && sbe == ENOTTY && cb == -1 && cbe == ENOTTY &&
             neg == -1 && nege == EINVAL && d2 == 0 && d2e == 0;
    return ok ? 0 : 1;
}

static int mode_p0_tcxonc(void) {
    printf("ZD_VSEAT_P0_FLOW_READY=1\n");
    fflush(stdout);
    errno = 0;
    long off = x_ioctl(0, TCXONC, (void *)0L);
    int offe = errno;
    /* Give the host reader a bounded chance to observe output_flow=1 before
     * the paused token enters the seat stream. */
    p0_sleep_ms(50);
    const char *tok = "ZD_VSEAT_P0_FLOW_PAUSED_TOKEN\n";
    (void)x_write(1, tok, strlen(tok));
    unsigned char b[32];
    (void)x_read(0, b, sizeof(b));
    errno = 0;
    long on = x_ioctl(0, TCXONC, (void *)1L);
    int one = errno;
    printf("ZD_VSEAT_P0_FLOW_OFF_RET=%ld ERRNO=%d ON_RET=%ld ON_ERRNO=%d\n",
           off, offe, on, one);
    printf("ZD_VSEAT_P0_FLOW_PAUSED_TOKEN\n");
    errno = 0;
    long ioff = x_ioctl(0, TCXONC, (void *)2L);
    int ioffe = errno;
    printf("ZD_VSEAT_P0_FLOW_TCIOFF=%ld ERRNO=%d\n", ioff, ioffe);
    errno = 0;
    long ion = x_ioctl(0, TCXONC, (void *)3L);
    int ione = errno;
    printf("ZD_VSEAT_P0_FLOW_TCION=%ld ERRNO=%d\n", ion, ione);
    errno = 0;
    long bad = x_ioctl(0, TCXONC, (void *)9L);
    int bade = errno;
    printf("ZD_VSEAT_P0_FLOW_BAD=%ld ERRNO=%d\n", bad, bade);
    printf("ZD_VSEAT_P0_FLOW_DONE=1\n");
    fflush(stdout);
    int ok = off == 0 && offe == 0 && on == 0 && one == 0 &&
             ioff == -1 && ioffe == EOPNOTSUPP && ion == -1 &&
             ione == EOPNOTSUPP && bad == -1 && bade == EINVAL;
    return ok ? 0 : 1;
}

static int mode_p0_nonblock(void) {
    printf("ZD_VSEAT_P0_NB_READY=1\n");
    fflush(stdout);
    long flags = x_fcntl(0, F_GETFL, 0);
    if (flags < 0) return 1;
    (void)x_fcntl(0, F_SETFL, flags | O_NONBLOCK);
    unsigned char b[64];
    char hx[192];
    long long t0 = p0_now_ms();
    errno = 0;
    long r = x_read(0, b, sizeof(b));
    int e = errno;
    long long dt = p0_now_ms() - t0;
    printf("ZD_VSEAT_P0_NB_EMPTY_RET=%ld ERRNO=%d FAST=%d\n", r, e,
           dt < 500 ? 1 : 0);
    fflush(stdout);
    printf("ZD_VSEAT_P0_NB_STAGE_PARTIAL=1\n");
    fflush(stdout);
    int piq = p0_wait_inq_at_least(3, 3000);
    errno = 0;
    long pr = x_read(0, b, sizeof(b));
    int pe = errno;
    printf("ZD_VSEAT_P0_NB_PARTIAL_INQ=%d RET=%ld ERRNO=%d\n", piq, pr, pe);
    fflush(stdout);
    errno = 0;
    long nbf = x_ioctl(0, TCFLSH, (void *)0L);
    int nbfe = errno;
    printf("ZD_VSEAT_P0_NB_FLUSH_RET=%ld ERRNO=%d\n", nbf, nbfe);
    fflush(stdout);
    printf("ZD_VSEAT_P0_NB_STAGE_LINE=1\n");
    fflush(stdout);
    int liq = p0_wait_inq_at_least(3, 3000);
    memset(b, 0, sizeof(b));
    errno = 0;
    long lr = x_read(0, b, sizeof(b));
    int le = errno;
    p0_hex(hx, sizeof(hx), b, lr > 0 ? (size_t)lr : 0);
    printf("ZD_VSEAT_P0_NB_LINE_INQ=%d RET=%ld ERRNO=%d HEX=%s\n", liq, lr, le,
           hx);
    fflush(stdout);
    (void)p0_set_vmin_vtime(1, 1, 0);
    t0 = p0_now_ms();
    errno = 0;
    r = x_read(0, b, sizeof(b));
    e = errno;
    dt = p0_now_ms() - t0;
    printf("ZD_VSEAT_P0_NB_VBOTH_RET=%ld ERRNO=%d FAST=%d\n", r, e,
           dt < 500 ? 1 : 0);
    (void)p0_set_vmin_vtime(0, 2, 0);
    t0 = p0_now_ms();
    errno = 0;
    r = x_read(0, b, sizeof(b));
    e = errno;
    dt = p0_now_ms() - t0;
    printf("ZD_VSEAT_P0_NB_V0T2_RET=%ld ERRNO=%d FAST=%d\n", r, e,
           dt < 500 ? 1 : 0);
    (void)p0_set_vmin_vtime(0, 0, 0);
    t0 = p0_now_ms();
    errno = 0;
    r = x_read(0, b, sizeof(b));
    e = errno;
    dt = p0_now_ms() - t0;
    printf("ZD_VSEAT_P0_NB_V0T0_RET=%ld ERRNO=%d FAST=%d\n", r, e,
           dt < 500 ? 1 : 0);
    (void)p0_set_vmin_vtime(1, 0, 0);
    (void)x_fcntl(0, F_SETFL, flags & ~O_NONBLOCK);
    printf("ZD_VSEAT_P0_NB_BLOCK_STAGE=1\n");
    fflush(stdout);
    memset(b, 0, sizeof(b));
    errno = 0;
    long br = x_read(0, b, sizeof(b));
    int be = errno;
    p0_hex(hx, sizeof(hx), b, br > 0 ? (size_t)br : 0);
    printf("ZD_VSEAT_P0_NB_BLOCK_RET=%ld ERRNO=%d HEX=%s\n", br, be, hx);
    fflush(stdout);
    return (br == 1 && be == 0 && b[0] == 'Z') ? 0 : 1;
}

#if defined(__x86_64__)
struct p0_epoll_event {
    uint32_t events;
    uint64_t data;
} __attribute__((packed));
_Static_assert(sizeof(struct p0_epoll_event) == 12, "epoll_event packed");
#else
struct p0_epoll_event {
    uint32_t events;
    uint32_t pad;
    uint64_t data;
};
_Static_assert(sizeof(struct p0_epoll_event) == 16,
               "epoll_event arm64 kernel ABI");
#endif

static long p0_ppoll_one(int fd, short events, int timeout_ms, short *revents) {
    struct pollfd p;
    p.fd = fd;
    p.events = events;
    p.revents = 0;
    struct timespec ts;
    ts.tv_sec = timeout_ms / 1000;
    ts.tv_nsec = (long)(timeout_ms % 1000) * 1000000L;
    errno = 0;
    long r = syscall(__NR_ppoll, (long)&p, 1L, (long)&ts, 0L, 0L, 0L);
    if (revents) *revents = p.revents;
    return r;
}
static long p0_ppoll_mixed(struct pollfd *p, int n, int timeout_ms) {
    struct timespec ts;
    ts.tv_sec = timeout_ms / 1000;
    ts.tv_nsec = (long)(timeout_ms % 1000) * 1000000L;
    errno = 0;
    return syscall(__NR_ppoll, (long)p, (long)n, (long)&ts, 0L, 0L, 0L);
}
static long p0_epoll_wait(int ep, struct p0_epoll_event *ev, int max,
                          int timeout_ms) {
    errno = 0;
    return syscall(__NR_epoll_pwait, (long)ep, (long)ev, (long)max,
                   (long)timeout_ms, 0L, 0L);
}

static int mode_p0_poll_epoll(void) {
    printf("ZD_VSEAT_P0_POLL_READY=1\n");
    fflush(stdout);
    short rev = 0;
    long r = p0_ppoll_one(0, POLLIN, 0, &rev);
    printf("ZD_VSEAT_P0_POLL_EMPTY_RET=%ld REVENTS=%d\n", r, rev);
    long ep = syscall(__NR_epoll_create1, 0L, 0L, 0L, 0L, 0L, 0L);
    if (ep < 0) {
        printf("ZD_VSEAT_P0_EPOLL_CREATE_FAIL errno=%d\n", errno);
        fflush(stdout);
        return 1;
    }
    struct p0_epoll_event cev;
    memset(&cev, 0, sizeof(cev));
    cev.events = EPOLLIN;
    cev.data = 0x12345678ULL;
    long cr = syscall(__NR_epoll_ctl, ep, (long)EPOLL_CTL_ADD, 0L,
                      (long)&cev, 0L, 0L);
    struct p0_epoll_event ev;
    memset(&ev, 0, sizeof(ev));
    long er = p0_epoll_wait((int)ep, &ev, 1, 0);
    printf("ZD_VSEAT_P0_EPOLL_EMPTY_RET=%ld CTL=%ld\n", er, cr);
    fflush(stdout);
    printf("ZD_VSEAT_P0_POLL_STAGE_PARTIAL=1\n");
    fflush(stdout);
    long pr = 0;
    rev = 0;
    long long dl = p0_now_ms() + 3000;
    do {
        pr = p0_ppoll_one(0, POLLIN, 50, &rev);
    } while (pr == 0 && p0_now_ms() < dl);
    printf("ZD_VSEAT_P0_POLL_PENDING_RET=%ld REVENTS=%d\n", pr, rev);
    memset(&ev, 0, sizeof(ev));
    er = p0_epoll_wait((int)ep, &ev, 1, 0);
    printf("ZD_VSEAT_P0_EPOLL_PENDING_RET=%ld EVENTS=%x DATA=%llx\n", er,
           ev.events, (unsigned long long)ev.data);
    (void)x_ioctl(0, TCFLSH, (void *)0L);
    rev = 0;
    r = p0_ppoll_one(0, POLLIN, 0, &rev);
    printf("ZD_VSEAT_P0_POLL_AFTER_INPUT_FLUSH=%ld\n", r);
    fflush(stdout);
    printf("ZD_VSEAT_P0_POLL_STAGE_VEOF=1\n");
    fflush(stdout);
    pr = 0;
    rev = 0;
    dl = p0_now_ms() + 3000;
    do {
        pr = p0_ppoll_one(0, POLLIN, 50, &rev);
    } while (pr == 0 && p0_now_ms() < dl);
    printf("ZD_VSEAT_P0_POLL_VEOF_RET=%ld REVENTS=%d\n", pr, rev);
    unsigned char b[16];
    errno = 0;
    long rr = x_read(0, b, sizeof(b));
    int re = errno;
    printf("ZD_VSEAT_P0_VEOF_READ_RET=%ld ERRNO=%d\n", rr, re);
    rev = 0;
    r = p0_ppoll_one(0, POLLIN, 0, &rev);
    printf("ZD_VSEAT_P0_POLL_AFTER_VEOF=%ld\n", r);
    memset(&ev, 0, sizeof(ev));
    er = p0_epoll_wait((int)ep, &ev, 1, 0);
    printf("ZD_VSEAT_P0_EPOLL_AFTER_VEOF=%ld\n", er);
    fflush(stdout);
    printf("ZD_VSEAT_P0_POLL_STAGE_VEOF2=1\n");
    fflush(stdout);
    er = 0;
    memset(&ev, 0, sizeof(ev));
    dl = p0_now_ms() + 3000;
    do {
        memset(&ev, 0, sizeof(ev));
        er = p0_epoll_wait((int)ep, &ev, 1, 50);
    } while (er == 0 && p0_now_ms() < dl);
    printf("ZD_VSEAT_P0_EPOLL_VEOF_RET=%ld EVENTS=%x DATA=%llx\n", er,
           ev.events, (unsigned long long)ev.data);
    errno = 0;
    rr = x_read(0, b, sizeof(b));
    re = errno;
    printf("ZD_VSEAT_P0_VEOF2_READ_RET=%ld ERRNO=%d\n", rr, re);
    memset(&ev, 0, sizeof(ev));
    er = p0_epoll_wait((int)ep, &ev, 1, 0);
    printf("ZD_VSEAT_P0_EPOLL_AFTER_VEOF2=%ld\n", er);
    int pp[2] = {-1, -1};
    int made = 0;
    if (pipe(pp) == 0) {
        (void)write(pp[1], "P", 1);
        struct p0_epoll_event pev;
        memset(&pev, 0, sizeof(pev));
        pev.events = EPOLLIN;
        pev.data = 0xABCDEFULL;
        (void)syscall(__NR_epoll_ctl, ep, (long)EPOLL_CTL_ADD, (long)pp[0],
                      (long)&pev, 0L, 0L);
        memset(&ev, 0, sizeof(ev));
        er = p0_epoll_wait((int)ep, &ev, 1, 0);
        printf("ZD_VSEAT_P0_EPOLL_PIPE_RET=%ld EVENTS=%x DATA=%llx\n", er,
               ev.events, (unsigned long long)ev.data);
        struct pollfd mp[2];
        memset(mp, 0, sizeof(mp));
        mp[0].fd = 0;
        mp[0].events = POLLIN;
        mp[1].fd = pp[0];
        mp[1].events = POLLIN;
        long mr = p0_ppoll_mixed(mp, 2, 0);
        printf("ZD_VSEAT_P0_POLL_MIXED_RET=%ld SEAT_REVENTS=%d PIPE_REVENTS=%d\n",
               mr, mp[0].revents, mp[1].revents);
        made = 1;
    }
    printf("ZD_VSEAT_P0_POLL_DONE=1\n");
    fflush(stdout);
    (void)x_close((int)ep);
    if (made) {
        x_close(pp[0]);
        x_close(pp[1]);
    }
    return 0;
}

static int mode_p0_output_queue(void) {
    printf("ZD_VSEAT_P0_OUTQ_BEGIN\n");
    fflush(stdout);
    unsigned char b[16];
    (void)x_read(0, b, sizeof(b));
    unsigned char chunk[4096];
    const size_t total = 400u * 1024u;
    size_t off = 0;
    while (off < total) {
        size_t n = sizeof(chunk);
        if (n > total - off) n = total - off;
        for (size_t i = 0; i < n; i++)
            chunk[i] = (unsigned char)('0' + ((off + i) % 10u));
        long wr = x_write(1, chunk, n);
        if (wr != (long)n) {
            printf("ZD_VSEAT_FAIL:outq_write off=%zu wr=%ld errno=%d\n", off, wr,
                   errno);
            fflush(stdout);
            return 1;
        }
        off += n;
    }
    printf("ZD_VSEAT_P0_OUTQ_DONE=1\n");
    fflush(stdout);
    return 0;
}

static int mode_p0_bg_cleanup(const char *which) {
    pid_t bg = fork();
    if (bg < 0) {
        printf("ZD_VSEAT_FAIL:p0_bg_fork errno=%d\n", errno);
        fflush(stdout);
        return 1;
    }
    if (bg == 0) {
        for (;;) pause();
        _exit(0);
    }
    printf("ZD_VSEAT_P0_BG_PID=%d\n", (int)bg);
    if (strcmp(which, "normal") == 0) {
        printf("ZD_VSEAT_P0_BG_MODE_NORMAL=1\n");
        fflush(stdout);
        _exit(0);
    }
    if (strcmp(which, "kill") == 0) {
        printf("ZD_VSEAT_P0_BG_MODE_KILL=1\n");
        fflush(stdout);
        (void)kill((int)getpid(), SIGKILL);
        _exit(1);
    }
    printf("ZD_VSEAT_P0_BG_MODE_STAY=1\n");
    fflush(stdout);
    for (;;) pause();
    return 0;
}
static int p0s_set_echo(int enable) {
    struct zd_termios t;
    if (x_ioctl(0, TCGETS, &t) != 0) return -1;
    if (enable)
        t.lflag |= ZD_VSEAT_ECHO;
    else
        t.lflag &= ~ZD_VSEAT_ECHO;
    if (x_ioctl(0, TCSETS, &t) != 0) return -1;
    if (x_ioctl(0, TCGETS, &t) != 0) return -1;
    return (t.lflag & ZD_VSEAT_ECHO) ? 1 : 0;
}

static int mode_p0s_pane(void) {
    printf("P0S_READY=1 pid=%d\n", (int)getpid());
    fflush(stdout);
    char line[512];
    size_t len = 0;
    for (;;) {
        char ch = 0;
        long n = x_read(0, &ch, 1);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        if (ch == '\r') continue;
        if (ch != '\n') {
            if (len + 1 < sizeof(line)) line[len++] = ch;
            continue;
        }
        line[len] = 0;
        len = 0;
        if (strcmp(line, "QUIT") == 0) {
            printf("P0S_QUIT=1\n");
            fflush(stdout);
            break;
        }
        if (strcmp(line, "SIZE") == 0) {
            struct zd_winsize w;
            long r = x_ioctl(0, TIOCGWINSZ, &w);
            if (r == 0) {
                printf("P0S_SIZE=%u:%u\n", (unsigned)w.ws_row, (unsigned)w.ws_col);
            } else {
                printf("P0S_SIZE_FAIL errno=%d\n", errno);
            }
            fflush(stdout);
            continue;
        }
        if (strcmp(line, "ECHO_OFF") == 0 || strcmp(line, "ECHO_ON") == 0) {
            int want = strcmp(line, "ECHO_ON") == 0;
            int r = p0s_set_echo(want);
            if (r >= 0) {
                printf("P0S_ECHO=%d\n", r);
            } else {
                printf("P0S_ECHO_FAIL errno=%d\n", errno);
            }
            fflush(stdout);
            continue;
        }
        if (strcmp(line, "SPAWN_BG") == 0) {
            pid_t bg = fork();
            if (bg < 0) {
                printf("P0S_BG_FAIL errno=%d\n", errno);
            } else if (bg == 0) {
                for (;;) pause();
                _exit(0);
            } else {
                printf("P0S_BG=%d\n", (int)bg);
            }
            fflush(stdout);
            continue;
        }
        if (strcmp(line, "KILL_SELF") == 0) {
            printf("P0S_KILLING_SELF=1\n");
            fflush(stdout);
            (void)kill((int)getpid(), SIGKILL);
            _exit(1);
        }
        if (strcmp(line, "EXIT0") == 0) {
            printf("P0S_EXIT0=1\n");
            fflush(stdout);
            return 0;
        }
        if (strncmp(line, "PING ", 5) == 0) {
            printf("P0S_PONG=%d:%s\n", (int)getpid(), line + 5);
            fflush(stdout);
            continue;
        }
        printf("P0S_UNKNOWN=%s\n", line);
        fflush(stdout);
    }
    return 0;
}

static int mode_p0s_pane_alt(void) {
    printf("P0S_ALT_READY=1 pid=%d\n", (int)getpid());
    fflush(stdout);
    char line[512];
    size_t len = 0;
    for (;;) {
        char ch = 0;
        long n = x_read(0, &ch, 1);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        if (ch == '\r') continue;
        if (ch != '\n') {
            if (len + 1 < sizeof(line)) line[len++] = ch;
            continue;
        }
        line[len] = 0;
        len = 0;
        if (strcmp(line, "QUIT") == 0) {
            printf("P0S_ALT_QUIT=1\n");
            fflush(stdout);
            break;
        }
        if (strcmp(line, "SIZE") == 0) {
            struct zd_winsize w;
            long r = x_ioctl(0, TIOCGWINSZ, &w);
            if (r == 0) {
                printf("P0S_ALT_SIZE=%u:%u\n", (unsigned)w.ws_row, (unsigned)w.ws_col);
            } else {
                printf("P0S_ALT_SIZE_FAIL errno=%d\n", errno);
            }
            fflush(stdout);
            continue;
        }
        if (strcmp(line, "SPAWN_BG") == 0) {
            pid_t bg = fork();
            if (bg < 0) {
                printf("P0S_ALT_BG_FAIL errno=%d\n", errno);
            } else if (bg == 0) {
                for (;;) pause();
                _exit(0);
            } else {
                printf("P0S_ALT_BG=%d\n", (int)bg);
            }
            fflush(stdout);
            continue;
        }
        if (strcmp(line, "KILL_SELF") == 0) {
            printf("P0S_ALT_KILLING_SELF=1\n");
            fflush(stdout);
            (void)kill((int)getpid(), SIGKILL);
            _exit(1);
        }
        if (strcmp(line, "EXIT0") == 0) {
            printf("P0S_ALT_EXIT0=1\n");
            fflush(stdout);
            return 0;
        }
        if (strncmp(line, "PING ", 5) == 0) {
            printf("P0S_ALT_PONG=%d:%s\n", (int)getpid(), line + 5);
            fflush(stdout);
            continue;
        }
        printf("P0S_ALT_UNKNOWN=%s\n", line);
        fflush(stdout);
    }
    return 0;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc < 2) {
        return mode_check_basic();
    }
    const char *mode = argv[1];
    if (strcmp(mode, "check-basic") == 0) {
        return mode_check_basic();
    }
    if (strcmp(mode, "exec-chain") == 0) {
        return mode_exec_chain(argc > 2 ? argv[2] : "0");
    }
    if (strcmp(mode, "seat-fault-check") == 0) {
        return mode_seat_fault_check();
    }
    if (strcmp(mode, "close-range-exec") == 0) {
        return mode_close_range_exec();
    }
    if (strcmp(mode, "close-range-check") == 0) {
        return mode_close_range_check();
    }
    if (strcmp(mode, "check-seat-hidden") == 0) {
        return mode_check_seat_hidden();
    }
    if (strcmp(mode, "winch") == 0) {
        return mode_winch();
    }
    if (strcmp(mode, "winch-ioctl") == 0) {
        return mode_winch_ioctl();
    }
    if (strcmp(mode, "read-line") == 0) {
        return mode_read_line();
    }
    if (strcmp(mode, "crash") == 0) {
        return mode_crash();
    }
    if (strcmp(mode, "termios-set") == 0) {
        return mode_termios_set();
    }
    if (strcmp(mode, "termios-edit") == 0) {
        return mode_termios_edit();
    }
    if (strcmp(mode, "vmin-vtime") == 0) {
        return mode_vmin_vtime();
    }
    if (strcmp(mode, "veof") == 0) {
        return mode_veof();
    }
    if (strcmp(mode, "quit-wait") == 0) {
        return mode_quit_wait();
    }
    if (strcmp(mode, "bg-read") == 0) {
        return mode_bg_read();
    }
    if (strcmp(mode, "bg-write") == 0) {
        return mode_bg_write();
    }
    if (strcmp(mode, "bg-tcsetpgrp") == 0) {
        return mode_bg_tcsetpgrp();
    }
    if (strcmp(mode, "session-ctty") == 0) {
        return mode_session_ctty();
    }
    if (strcmp(mode, "readv-min") == 0) {
        return mode_readv_min();
    }
    if (strcmp(mode, "readv-timeout") == 0) {
        return mode_readv_timeout();
    }
    if (strcmp(mode, "readv-eof") == 0) {
        return mode_readv_eof();
    }
    if (strcmp(mode, "veof-multi") == 0) {
        return mode_veof_multi();
    }
    if (strcmp(mode, "eof-ack-fault") == 0) {
        return mode_eof_ack_fault();
    }
    if (strcmp(mode, "fd900-passthrough") == 0) {
        return mode_fd900_passthrough();
    }
    if (strcmp(mode, "echonl") == 0) {
        return mode_echonl();
    }
    if (strcmp(mode, "noflsh") == 0) {
        return mode_noflsh();
    }
    if (strcmp(mode, "sigttin-ignore") == 0) {
        return mode_sigttin_fail("ignore");
    }
    if (strcmp(mode, "sigttin-block") == 0) {
        return mode_sigttin_fail("block");
    }
    if (strcmp(mode, "readv-badargs") == 0) {
        return mode_readv_badargs();
    }
    if (strcmp(mode, "readv-partial") == 0) {
        return mode_readv_partial();
    }
    if (strcmp(mode, "readv-badptr") == 0) {
        return mode_readv_badptr();
    }
    if (strcmp(mode, "readv-cap") == 0) {
        return mode_readv_cap();
    }
    if (strcmp(mode, "vtime-race") == 0) {
        return mode_vtime_race();
    }
    if (strcmp(mode, "vtime-first-byte") == 0) {
        return mode_vtime_first_byte();
    }
    if (strcmp(mode, "tiocspgrp-invalid") == 0) {
        return mode_tiocspgrp_invalid();
    }
    if (strcmp(mode, "tiocswinsz-invalid-fg") == 0) {
        return mode_tiocswinsz_invalid_fg();
    }
    if (strcmp(mode, "publish-check") == 0) {
        return mode_publish_check();
    }
    if (strcmp(mode, "p0-termios-default") == 0) {
        return mode_p0_termios_default();
    }
    if (strcmp(mode, "p0-tcflush-inq") == 0) {
        return mode_p0_tcflush_inq();
    }
    if (strcmp(mode, "p0-tcflush-out") == 0) {
        return mode_p0_tcflush_out();
    }
    if (strcmp(mode, "p0-tcsbrk") == 0) {
        return mode_p0_tcsbrk();
    }
    if (strcmp(mode, "p0-tcxonc") == 0) {
        return mode_p0_tcxonc();
    }
    if (strcmp(mode, "p0-nonblock") == 0) {
        return mode_p0_nonblock();
    }
    if (strcmp(mode, "p0-poll-epoll") == 0) {
        return mode_p0_poll_epoll();
    }
    if (strcmp(mode, "p0-output-queue") == 0) {
        return mode_p0_output_queue();
    }
    if (strcmp(mode, "p0-bg-cleanup") == 0) {
        return mode_p0_bg_cleanup(argc > 2 ? argv[2] : "normal");
    }
    if (strcmp(mode, "p0s-pane") == 0) {
        return mode_p0s_pane();
    }
    if (strcmp(mode, "p0s-pane-alt") == 0) {
        return mode_p0s_pane_alt();
    }
    printf("ZD_VSEAT_FAIL:unknown_mode=%s\n", mode);
    return 2;
}