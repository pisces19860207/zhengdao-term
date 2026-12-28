/* 证道终端第一方原型 · zd_vpty guest 侧静态验收 helper（仅测试用）
 * 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
 * 仅用于 T35 A vPTY 原型候选验证，不进入生产 APK／jniLibs。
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
#include <unistd.h>

extern char **environ;

#define TCGETS 0x5401UL
#define TCSETS 0x5402UL
#define TCSETSW 0x5403UL
#define TCSETSF 0x5404UL
#define TIOCGWINSZ 0x5413UL
#define TIOCSWINSZ 0x5414UL
#define TIOCGPGRP 0x540FUL
#define TIOCSPGRP 0x5410UL
#define TIOCGPTN 0x80045430UL
#define TIOCSPTLCK 0x40045431UL
#define FIONBIO 0x5421UL
#define FIONREAD 0x541BUL

#define ZD_S_IFMT 0170000U
#define ZD_S_IFCHR 0020000U
#define ZD_ST_RDEV 0x8800UL
#define ZD_ST_DEV 0x5aUL
#define ZD_ST_INO 1UL
#define ZD_STATX_BASIC_STATS 0x7ffU
#define ZD_SEAT_FD 198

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

static int fail_count = 0;
static void report(const char *name, int ok, long a, long b) {
    if (ok) {
        printf("VPty_OK:%s\n", name);
    } else {
        printf("VPty_FAIL:%s a=%ld b=%ld errno=%d\n", name, a, b, errno);
        fail_count++;
    }
}

static void print_guest_meta(void) {
    printf("VPty_GUEST_PID=%d\n", (int)getpid());
    printf("VPty_GUEST_PGRP=%d\n", (int)getpgrp());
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
                    printf("VPty_GUEST_SECCOMP_FILTERS=%d\n", v);
                }
            }
        }
    }
    printf("VPty_HELPER_STATIC=1\n");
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
    printf("VPty_WINSIZE rows=%u cols=%u\n", w.ws_row, w.ws_col);
    r = x_ioctl(0, TIOCGPGRP, &pgrp);
    report("TIOCGPGRP", r == 0 && pgrp > 1, r, pgrp);
    r = x_ioctl(0, TIOCGPTN, &ptn);
    report("TIOCGPTN", r == 0 && ptn == 0, r, ptn);

    char linkbuf[128];
    memset(linkbuf, 0, sizeof(linkbuf));
    r = x_readlinkat(AT_FDCWD, "/proc/self/fd/0", linkbuf, sizeof(linkbuf) - 1);
    report("readlink_proc_self_fd0", r > 0 && strcmp(linkbuf, "/dev/pts/0") == 0, r, errno);
    printf("VPty_READLINK0=%s\n", linkbuf);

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
    printf("VPty_IDENTITY_MATCH=%d\n",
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
    printf("VPty_BIONIC_TTYNAME=%s\n", tn ? tn : "(null)");
    if (tn && strcmp(tn, "/dev/pts/0") == 0) {
        printf("VPty_BIONIC_TTYNAME_OK=1\n");
    } else {
        printf("VPty_BIONIC_TTYNAME_OK=0\n");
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
        const char *tmsg = "VPty_DEVT_TTY_OPEN_OK=1\n";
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
        const char *pmsg = "VPty_DEVPTS0_OPEN_OK=1\n";
        long wr = write((int)pfd, pmsg, strlen(pmsg));
        report("dev_pts0_write", wr == (long)strlen(pmsg), wr, errno);
        x_close((int)pfd);
    } else {
        report("dev_pts0_open", 0, pfd, errno);
    }

    printf("VPty_BASIC_FAILS=%d\n", fail_count - before);
    printf("VPty_BASIC_PROCFD_BADPTR=%d\n", proc_ok ? 1 : 0);
    printf("VPty_BASIC_DONE=1\n");
    fflush(stdout);
    return (fail_count == before) ? 0 : 1;
}

static int mode_exec_chain(const char *stage_arg) {
    const char *self = "/tmp/zd_sv_vpty_test";
    int stage = stage_arg ? atoi(stage_arg) : 0;
    struct zd_termios t;
    struct zd_winsize w;
    int pgrp = -1;
    memset(&t, 0, sizeof(t));
    memset(&w, 0, sizeof(w));

    if (stage == 0) {
        long r = x_ioctl(0, TCGETS, &t);
        if (r != 0) {
            printf("VPty_FAIL:exec0_TCGETS errno=%d\n", errno);
            return 1;
        }
        t.cc[2] = 8; /* VERASE = Ctrl-H */
        r = x_ioctl(0, TCSETS, &t);
        if (r != 0) {
            printf("VPty_FAIL:exec0_TCSETS errno=%d\n", errno);
            return 1;
        }
        w.ws_row = 37;
        w.ws_col = 111;
        r = x_ioctl(0, TIOCSWINSZ, &w);
        if (r != 0) {
            printf("VPty_FAIL:exec0_TIOCSWINSZ errno=%d\n", errno);
            return 1;
        }
        pgrp = (int)getpgrp();
        r = x_ioctl(0, TIOCSPGRP, &pgrp);
        if (r != 0) {
            printf("VPty_FAIL:exec0_TIOCSPGRP pgrp=%d errno=%d\n", pgrp, errno);
            return 1;
        }
        printf("VPty_EXEC_STAGE0=set verase=%u rows=%u cols=%u pgrp=%d\n",
               t.cc[2], w.ws_row, w.ws_col, pgrp);
        fflush(stdout);
        char *argv[] = {(char *)self, (char *)"exec-chain", (char *)"1", NULL};
        x_execve(self, argv);
        printf("VPty_FAIL:exec0_execve errno=%d\n", errno);
        return 1;
    }
    if (stage == 1) {
        long r1 = x_ioctl(0, TCGETS, &t);
        long r2 = x_ioctl(0, TIOCGWINSZ, &w);
        long r3 = x_ioctl(0, TIOCGPGRP, &pgrp);
        int ok = r1 == 0 && r2 == 0 && r3 == 0 && t.cc[2] == 8
                 && w.ws_row == 37 && w.ws_col == 111 && pgrp > 1
                 && pgrp == (int)getpgrp();
        printf("VPty_EXEC_STAGE1_SEAT_OK=%d verase=%u rows=%u cols=%u pgrp=%d getpgrp=%d\n",
               ok ? 1 : 0, t.cc[2], w.ws_row, w.ws_col, pgrp, (int)getpgrp());
        if (!ok) {
            printf("VPty_EXEC_STAGE1_ERR r1=%ld r2=%ld r3=%ld errno=%d\n",
                   r1, r2, r3, errno);
            return 1;
        }
        t.cc[2] = 127;
        r1 = x_ioctl(0, TCSETS, &t);
        w.ws_row = 41;
        w.ws_col = 99;
        r2 = x_ioctl(0, TIOCSWINSZ, &w);
        if (r1 != 0 || r2 != 0) {
            printf("VPty_FAIL:exec1_update r1=%ld r2=%ld errno=%d\n", r1, r2, errno);
            return 1;
        }
        fflush(stdout);
        char *argv[] = {(char *)self, (char *)"exec-chain", (char *)"2", NULL};
        x_execve(self, argv);
        printf("VPty_FAIL:exec1_execve errno=%d\n", errno);
        return 1;
    }
    long r1 = x_ioctl(0, TCGETS, &t);
    long r2 = x_ioctl(0, TIOCGWINSZ, &w);
    long r3 = x_ioctl(0, TIOCGPGRP, &pgrp);
    int ok = r1 == 0 && r2 == 0 && r3 == 0 && t.cc[2] == 127
             && w.ws_row == 41 && w.ws_col == 99 && pgrp > 1
             && pgrp == (int)getpgrp();
    printf("VPty_EXEC_STAGE2_SEAT_OK=%d verase=%u rows=%u cols=%u pgrp=%d\n",
           ok ? 1 : 0, t.cc[2], w.ws_row, w.ws_col, pgrp);
    printf("VPty_EXEC_FINAL_VERASE=%u\n", t.cc[2]);
    printf("VPty_EXEC_FINAL_ROWS=%u\n", w.ws_row);
    printf("VPty_EXEC_FINAL_COLS=%u\n", w.ws_col);
    printf("VPty_EXEC_FINAL_PGRP=%d\n", pgrp);
    printf("VPty_EXEC_STAGE2_DONE=%d\n", ok ? 1 : 0);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_exec_lose_seat(const char *stage_arg) {
    const char *self = "/tmp/zd_sv_vpty_test";
    int lost = stage_arg && strcmp(stage_arg, "lost") == 0;
    if (!lost) {
        long r = x_fcntl(ZD_SEAT_FD, 2 /* F_SETFD */, 1 /* FD_CLOEXEC */);
        if (r != 0) {
            printf("VPty_FAIL:lose_seat_fcntl r=%ld errno=%d\n", r, errno);
            return 1;
        }
        printf("VPty_LOSE_SEAT_CLOEXEC_SET=1\n");
        fflush(stdout);
        char *argv[] = {(char *)self, (char *)"exec-lose-seat", (char *)"lost", NULL};
        x_execve(self, argv);
        printf("VPty_FAIL:lose_seat_execve errno=%d\n", errno);
        return 1;
    }
    int before = fail_count;
    struct zd_termios t;
    struct zd_kstat st;
    char lb[64];
    struct zd_statx sx;
    memset(&t, 0, sizeof(t));
    memset(&st, 0, sizeof(st));
    memset(&sx, 0, sizeof(sx));
    errno = 0;
    long r = x_ioctl(0, TCGETS, &t);
    report("lost_TCGETS_EIO", r == -1 && errno == EIO, r, errno);
    errno = 0;
    r = x_fstat(0, &st);
    report("lost_fstat_EIO", r == -1 && errno == EIO, r, errno);
    errno = 0;
    r = x_readlinkat(AT_FDCWD, "/proc/self/fd/0", lb, sizeof(lb));
    report("lost_readlink_EIO", r == -1 && errno == EIO, r, errno);
    errno = 0;
    r = x_newfstatat(AT_FDCWD, "/dev/pts/0", &st, 0);
    report("lost_stat_EIO", r == -1 && errno == EIO, r, errno);
    errno = 0;
    r = x_statx(AT_FDCWD, "/dev/pts/0", 0, ZD_STATX_BASIC_STATS, &sx);
    report("lost_statx_EIO", r == -1 && errno == EIO, r, errno);
    errno = 0;
    r = x_openat(AT_FDCWD, "/dev/tty", O_RDWR, 0);
    report("lost_open_devtty_EIO", r == -1 && errno == EIO, r, errno);
    errno = 0;
    r = x_openat(AT_FDCWD, "/dev/pts/0", O_RDWR, 0);
    report("lost_open_pts0_EIO", r == -1 && errno == EIO, r, errno);
    printf("VPty_SEAT_LOST_FAILS=%d\n", fail_count - before);
    if (fail_count == before) {
        printf("ZD_VPTY_SEAT_LOST_FAIL_CLOSED_OK\n");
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
    printf("VPty_WINCH_READY=1 pid=%d pgrp=%d\n", (int)getpid(), (int)getpgrp());
    fflush(stdout);
    while (!winch_got && !winch_timeout) {
        pause();
    }
    if (!winch_got) {
        printf("VPty_FAIL:winch_timeout\n");
        return 1;
    }
    struct zd_winsize w;
    memset(&w, 0, sizeof(w));
    long r = x_ioctl(0, TIOCGWINSZ, &w);
    int ok = r == 0 && w.ws_row == 40 && w.ws_col == 100;
    printf("VPty_WINCH_OK=%d rows=%u cols=%u\n", ok ? 1 : 0, w.ws_row, w.ws_col);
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
    printf("VPty_WINCH_IOCTL_OK=%d got=%d timeout=%d rows=%u cols=%u r1=%ld r2=%ld\n",
           ok ? 1 : 0, (int)winch_got, (int)winch_timeout, w2.ws_row, w2.ws_col, r1, r2);
    fflush(stdout);
    return ok ? 0 : 1;
}

static int mode_read_line(void) {
    char buf[128];
    memset(buf, 0, sizeof(buf));
    ssize_t n = read(0, buf, sizeof(buf) - 1);
    if (n < 0) {
        printf("VPty_FAIL:read_line errno=%d\n", errno);
        return 1;
    }
    printf("VPty_READ_LINE_OK=%d len=%ld\n", strcmp(buf, "abY\n") == 0 ? 1 : 0, (long)n);
    printf("VPty_READ_LINE_VAL=[%s]\n", buf);
    fflush(stdout);
    return strcmp(buf, "abY\n") == 0 ? 0 : 1;
}

static int mode_crash(void) {
    printf("VPty_CRASHING=1\n");
    fflush(stdout);
    kill((int)getpid(), SIGSEGV);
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
    if (strcmp(mode, "exec-lose-seat") == 0) {
        return mode_exec_lose_seat(argc > 2 ? argv[2] : NULL);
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
    printf("VPty_FAIL:unknown_mode=%s\n", mode);
    return 2;
}