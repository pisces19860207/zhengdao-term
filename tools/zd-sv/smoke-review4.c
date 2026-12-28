// 证道终端第一方原型 · zd_sv 第四轮 review P1/P2 C 级真调用回归（仅测试，不入生产）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 覆盖：临时信号掩码/rt_sigreturn 清洗与线程终止；AF_UNIX 地址身份与 fd 生命周期；
//       并发 exec 串行化；sendmmsg vlen>1024；openat/openat2 O_EXCL；exec 参数/相对路径；
//       CLOEXEC 0/1/2 与高 fd；guest SIGSYS 虚拟 disposition；rt_sigprocmask 校验顺序；
//       close_range(UNSHARE)；newfstatat(AT_EMPTY_PATH) pipe/socket；bind 根 `..`。
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <spawn.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <sys/epoll.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/un.h>
#include <sys/wait.h>

#ifndef __NR_rt_sigaction
#if defined(__aarch64__)
#define __NR_rt_sigaction 134
#define __NR_rt_sigprocmask 135
#define __NR_rt_sigreturn 139
#define __NR_rt_sigtimedwait 137
#define __NR_rt_sigsuspend 133
#define __NR_ppoll 73
#define __NR_pselect6 72
#define __NR_epoll_pwait 22
#define __NR_execve 221
#define __NR_execveat 281
#else
#define __NR_rt_sigaction 13
#define __NR_rt_sigprocmask 14
#define __NR_rt_sigreturn 15
#define __NR_rt_sigtimedwait 128
#define __NR_rt_sigsuspend 130
#define __NR_ppoll 271
#define __NR_pselect6 270
#define __NR_epoll_pwait 281
#define __NR_execve 59
#define __NR_execveat 322
#endif
#endif
#ifndef __NR_epoll_pwait2
#define __NR_epoll_pwait2 441
#endif
#ifndef __NR_openat2
#define __NR_openat2 437
#endif
#ifndef __NR_close_range
#define __NR_close_range 436
#endif
#ifndef __NR_statx
#if defined(__aarch64__)
#define __NR_statx 291
#define __NR_faccessat2 439
#else
#define __NR_statx 332
#define __NR_faccessat2 439
#endif
#endif
#ifndef __NR_faccessat2
#define __NR_faccessat2 439
#endif

#ifndef CLOSE_RANGE_UNSHARE
#define CLOSE_RANGE_UNSHARE (1U << 1)
#endif
#ifndef CLOSE_RANGE_CLOEXEC
#define CLOSE_RANGE_CLOEXEC (1U << 2)
#endif
#ifndef AT_EMPTY_PATH
#define AT_EMPTY_PATH 0x1000
#endif
#ifndef AT_SYMLINK_NOFOLLOW
#define AT_SYMLINK_NOFOLLOW 0x100
#endif
#ifndef RESOLVE_NO_SYMLINKS
#define RESOLVE_NO_SYMLINKS 0x04ULL
#endif
#ifndef STATX_TYPE
#define STATX_TYPE 0x00000001U
#endif

#define ZD_TEST_SELF "/tmp/zd_sv_review4_test"
#define SIGSYS_BIT (1UL << (SIGSYS - 1))
#define SIGUSR1_BIT (1UL << (SIGUSR1 - 1))
#define SIGUSR2_BIT (1UL << (SIGUSR2 - 1))

static int g_fail;

static void report_fail(const char *name, const char *why)
{
    printf("FAIL %s: %s (errno=%d)\n", name, why, errno);
}

static int run_case(const char *name, int (*fn)(void))
{
    pid_t p = fork();
    if (p < 0) {
        report_fail(name, "fork");
        g_fail++;
        return 1;
    }
    if (p == 0) {
        alarm(30);
        int rc = fn();
        if (rc) {
            printf("CHILD_FAIL %s rc=%d\n", name, rc);
            fflush(stdout);
        }
        _exit(rc ? 1 : 0);
    }
    int st = 0;
    if (waitpid(p, &st, 0) < 0) {
        report_fail(name, "waitpid");
        g_fail++;
        return 1;
    }
    if (WIFEXITED(st) && WEXITSTATUS(st) == 0) {
        printf("PASS %s\n", name);
        return 0;
    }
    if (WIFSIGNALED(st)) {
        printf("FAIL %s: signal=%d\n", name, WTERMSIG(st));
    } else {
        printf("FAIL %s: exit=%d\n", name, WEXITSTATUS(st));
    }
    g_fail++;
    return 1;
}

static int write_all_fd(int fd, const void *buf, size_t len)
{
    const char *p = (const char *)buf;
    while (len) {
        ssize_t n = write(fd, p, len);
        if (n < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        p += n;
        len -= (size_t)n;
    }
    return 0;
}

static int read_all_fd(int fd, char *out, size_t cap, size_t *outlen)
{
    size_t total = 0;
    while (total + 1 < cap) {
        ssize_t n = read(fd, out + total, cap - 1 - total);
        if (n < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        if (n == 0) break;
        total += (size_t)n;
    }
    out[total] = 0;
    if (outlen) *outlen = total;
    return 0;
}

static int copy_self_to(const char *dst)
{
    int in = open(ZD_TEST_SELF, O_RDONLY);
    if (in < 0) return -1;
    int out = open(dst, O_WRONLY | O_CREAT | O_TRUNC, 0755);
    if (out < 0) {
        close(in);
        return -1;
    }
    char buf[8192];
    int rc = 0;
    for (;;) {
        ssize_t n = read(in, buf, sizeof(buf));
        if (n < 0) {
            if (errno == EINTR) continue;
            rc = -1;
            break;
        }
        if (n == 0) break;
        if (write_all_fd(out, buf, (size_t)n) != 0) {
            rc = -1;
            break;
        }
    }
    close(in);
    close(out);
    if (rc == 0) chmod(dst, 0755);
    return rc;
}

static int unix_make_addr(const char *path, struct sockaddr_un *su, socklen_t *len)
{
    memset(su, 0, sizeof(*su));
    su->sun_family = AF_UNIX;
    size_t pl = strlen(path);
    if (pl + 1 > sizeof(su->sun_path)) return -1;
    memcpy(su->sun_path, path, pl + 1);
    *len = (socklen_t)(offsetof(struct sockaddr_un, sun_path) + pl + 1);
    return 0;
}

static int unix_bind_to(int fd, const char *path)
{
    struct sockaddr_un su;
    socklen_t len;
    if (unix_make_addr(path, &su, &len) != 0) {
        errno = ENAMETOOLONG;
        return -1;
    }
    return bind(fd, (struct sockaddr *)&su, len);
}

static int unix_getsockname_path(int fd, char *out, size_t cap)
{
    struct sockaddr_un su;
    socklen_t len = sizeof(su);
    memset(&su, 0, sizeof(su));
    if (getsockname(fd, (struct sockaddr *)&su, &len) != 0) return -1;
    if (su.sun_family != AF_UNIX) return -2;
    size_t off = offsetof(struct sockaddr_un, sun_path);
    if (len <= off) return -3;
    size_t n = (size_t)len - off;
    while (n > 0 && su.sun_path[n - 1] == 0) n--;
    if (n >= cap) n = cap - 1;
    memcpy(out, su.sun_path, n);
    out[n] = 0;
    return 0;
}

static int unix_getpeername_path(int fd, char *out, size_t cap)
{
    struct sockaddr_un su;
    socklen_t len = sizeof(su);
    memset(&su, 0, sizeof(su));
    if (getpeername(fd, (struct sockaddr *)&su, &len) != 0) return -1;
    if (su.sun_family != AF_UNIX) return -2;
    size_t off = offsetof(struct sockaddr_un, sun_path);
    if (len <= off) return -3;
    size_t n = (size_t)len - off;
    while (n > 0 && su.sun_path[n - 1] == 0) n--;
    if (n >= cap) n = cap - 1;
    memcpy(out, su.sun_path, n);
    out[n] = 0;
    return 0;
}

/* ---------------- P1-1 signal masks / rt_sigreturn / exec thread kill ----- */

static volatile sig_atomic_t g_sig_mask_done;
static volatile sig_atomic_t g_sig_mask_err;

static void temp_mask_handler(int sig, siginfo_t *si, void *uctx)
{
    (void)sig;
    (void)si;
    (void)uctx;
    unsigned long full = ~0UL;
    unsigned long old = 0;
    if (syscall(__NR_rt_sigprocmask, SIG_BLOCK, NULL, &old,
                sizeof(old)) != 0) g_sig_mask_err |= 1;
    if (syscall(__NR_rt_sigprocmask, SIG_SETMASK, &full, NULL,
                sizeof(full)) != 0) g_sig_mask_err |= 2;

    int fd = (int)syscall(__NR_openat, AT_FDCWD, "/etc/debian_version",
                          O_RDONLY | O_CLOEXEC, 0);
    if (fd >= 0) {
        close(fd);
    } else {
        g_sig_mask_err |= 4;
    }

    struct timespec zero = { 0, 0 };
    if (syscall(__NR_ppoll, NULL, 0, &zero, &full, sizeof(full)) != 0) {
        g_sig_mask_err |= 8;
    }

    struct { void *ss; size_t ss_len; } pss;
    pss.ss = &full;
    pss.ss_len = sizeof(full);
    if (syscall(__NR_pselect6, 0, NULL, NULL, NULL, &zero, &pss) != 0) {
        g_sig_mask_err |= 16;
    }

    int ep = epoll_create1(0);
    if (ep >= 0) {
        struct epoll_event ev;
        memset(&ev, 0, sizeof(ev));
        if (syscall(__NR_epoll_pwait, ep, &ev, 1, 0, &full, sizeof(full)) != 0) {
            g_sig_mask_err |= 32;
        }
        struct timespec et = { 0, 0 };
        long er2 = syscall(__NR_epoll_pwait2, ep, &ev, 1, &et, &full,
                           sizeof(full));
        if (er2 != 0 && errno != ENOSYS) g_sig_mask_err |= 64;
        close(ep);
    } else {
        g_sig_mask_err |= 128;
    }

    (void)syscall(__NR_rt_sigprocmask, SIG_SETMASK, &old, NULL,
                  sizeof(old));
    g_sig_mask_done = 1;
}

static void rt_sigreturn_mask_handler(int sig, siginfo_t *si, void *uctx)
{
    (void)sig;
    (void)si;
    // Directly poison the restored uc_sigmask with all bits set (including
    // SIGSYS); the rt_sigreturn trap must sanitize it before restoring.
    unsigned char *uc = (unsigned char *)uctx;
    unsigned long full = ~0UL;
    memcpy(uc + 40, &full, sizeof(full));
    g_sig_mask_done = 1;
}

static int fn_sig_temp_masks(void)
{
    unsigned long unblock = SIGUSR1_BIT | SIGUSR2_BIT;
    if (syscall(__NR_rt_sigprocmask, SIG_UNBLOCK, &unblock, NULL,
                sizeof(unblock)) != 0) return 1;

    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_sigaction = temp_mask_handler;
    sa.sa_sigaction = temp_mask_handler;
    sigfillset(&sa.sa_mask);
    sa.sa_flags = SA_SIGINFO;
    if (sigaction(SIGUSR1, &sa, NULL) != 0) return 2;

    g_sig_mask_done = 0;
    g_sig_mask_err = 0;
    if (kill(getpid(), SIGUSR1) != 0) return 3;
    for (int i = 0; i < 2000 && !g_sig_mask_done; i++) usleep(1000);
    if (!g_sig_mask_done) return 4;
    if (g_sig_mask_err) {
        printf("TEMP_MASK_ERR_BITS=0x%x\n", (int)g_sig_mask_err);
        return 5;
    }

    // After the handler's full-mask operation, SIGSYS must not stay blocked.
    unsigned long cur = 0;
    if (syscall(__NR_rt_sigprocmask, SIG_BLOCK, NULL, &cur,
                sizeof(cur)) != 0) return 6;
    if (cur & SIGSYS_BIT) return 7;
    int fd = (int)syscall(__NR_openat, AT_FDCWD, "/etc/debian_version",
                          O_RDONLY | O_CLOEXEC, 0);
    if (fd < 0) return 8;
    close(fd);

    // Modify a real guest signal frame's uc_sigmask to include SIGSYS and
    // return via rt_sigreturn; the frame must be sanitized.
    memset(&sa, 0, sizeof(sa));
    sa.sa_sigaction = rt_sigreturn_mask_handler;
    sa.sa_flags = SA_SIGINFO;
    if (sigaction(SIGUSR2, &sa, NULL) != 0) return 9;
    g_sig_mask_done = 0;
    if (kill(getpid(), SIGUSR2) != 0) return 10;
    for (int i = 0; i < 2000 && !g_sig_mask_done; i++) usleep(1000);
    if (!g_sig_mask_done) return 11;
    cur = 0;
    if (syscall(__NR_rt_sigprocmask, SIG_BLOCK, NULL, &cur,
                sizeof(cur)) != 0) return 12;
    if (cur & SIGSYS_BIT) {
        printf("RT_SIGRETURN_MASK_LEAK=1\n");
        return 13;
    }
    fd = (int)syscall(__NR_openat, AT_FDCWD, "/etc/debian_version",
                      O_RDONLY | O_CLOEXEC, 0);
    if (fd < 0) return 14;
    close(fd);
    return 0;
}

static void *sigsuspend_thread(void *arg)
{
    (void)arg;
    unsigned long full = ~0UL;
    syscall(__NR_rt_sigsuspend, &full, sizeof(full));
    return NULL;
}

static void *exec_after_suspend_thread(void *arg)
{
    (void)arg;
    usleep(60000);
    char *const argv[] = { "/bin/true", NULL };
    char *const envp[] = { "PATH=/bin:/usr/bin:/sbin:/bin", NULL };
    syscall(__NR_execve, "/bin/true", argv, envp);
    _exit(77);
    return NULL;
}

static int fn_sigsuspend_exec_kills_thread(void)
{
    pthread_t a, b;
    if (pthread_create(&a, NULL, sigsuspend_thread, NULL) != 0) return 1;
    usleep(20000);
    if (pthread_create(&b, NULL, exec_after_suspend_thread, NULL) != 0) return 2;
    pause();
    return 3;
}

static int helper_sig_after_exec(void)
{
    unsigned long cur = 0;
    if (syscall(__NR_rt_sigprocmask, SIG_BLOCK, NULL, &cur,
                sizeof(cur)) != 0) return 1;
    if (cur & SIGSYS_BIT) return 2;
    if (!(cur & SIGUSR2_BIT)) return 3;
    int fd = (int)syscall(__NR_openat, AT_FDCWD, "/etc/debian_version",
                          O_RDONLY | O_CLOEXEC, 0);
    if (fd < 0) return 4;
    close(fd);
    return 0;
}

static void exec_mask_poison_handler(int sig, siginfo_t *si, void *uctx)
{
    (void)sig;
    (void)si;
    // Poison the restored frame mask (including SIGSYS) so exec must force
    // the current thread's mask clean instead of relying on rt_sigprocmask.
    unsigned char *uc = (unsigned char *)uctx;
    unsigned long full = ~0UL;
    memcpy(uc + 40, &full, sizeof(full));
}

static int fn_exec_mask_cleared(void)
{
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_sigaction = exec_mask_poison_handler;
    sa.sa_flags = SA_SIGINFO;
    if (sigaction(SIGUSR2, &sa, NULL) != 0) return 1;
    if (kill(getpid(), SIGUSR2) != 0) return 2;
    char *const argv[] = { ZD_TEST_SELF, "sig_after_exec", NULL };
    char *const envp[] = { "PATH=/bin:/usr/bin:/sbin:/bin", NULL };
    syscall(__NR_execve, ZD_TEST_SELF, argv, envp);
    return 3;
}

static int fn_signal_bad_ptrs(void)
{
    long r;
    errno = 0;
    r = syscall(__NR_rt_sigsuspend, (void *)1, sizeof(unsigned long));
    if (r != -1 || errno != EFAULT) return 1;
    errno = 0;
    r = syscall(__NR_rt_sigsuspend, NULL, sizeof(unsigned long));
    if (r != -1 || errno != EFAULT) return 2;
    unsigned long dummy = 0;
    errno = 0;
    r = syscall(__NR_rt_sigsuspend, &dummy, 4);
    if (r != -1 || errno != EINVAL) return 3;
    errno = 0;
    r = syscall(__NR_rt_sigtimedwait, (void *)1, NULL, NULL,
                sizeof(unsigned long));
    if (r != -1 || errno != EFAULT) return 4;
    struct timespec zero = { 0, 0 };
    errno = 0;
    r = syscall(__NR_ppoll, NULL, 0, &zero, (void *)1,
                sizeof(unsigned long));
    if (r != -1 || errno != EFAULT) return 5;
    errno = 0;
    r = syscall(__NR_pselect6, 0, NULL, NULL, NULL, &zero, (void *)1);
    if (r != -1 || errno != EFAULT) return 6;
    struct { void *ss; size_t ss_len; } pss;
    pss.ss = (void *)1;
    pss.ss_len = sizeof(unsigned long);
    errno = 0;
    r = syscall(__NR_pselect6, 0, NULL, NULL, NULL, &zero, &pss);
    if (r != -1 || errno != EFAULT) return 7;
    pss.ss = &dummy;
    pss.ss_len = 4;
    errno = 0;
    r = syscall(__NR_pselect6, 0, NULL, NULL, NULL, &zero, &pss);
    if (r != -1 || errno != EINVAL) return 8;
    int ep = epoll_create1(0);
    if (ep < 0) return 9;
    struct epoll_event ev;
    memset(&ev, 0, sizeof(ev));
    errno = 0;
    r = syscall(__NR_epoll_pwait, ep, &ev, 1, 0, (void *)1,
                sizeof(unsigned long));
    if (r != -1 || errno != EFAULT) return 10;
    struct timespec et = { 0, 0 };
    errno = 0;
    r = syscall(__NR_epoll_pwait2, ep, &ev, 1, &et, (void *)1,
                sizeof(unsigned long));
    if (r != -1 || errno != EFAULT) return 11;
    close(ep);
    return 0;
}

/* ---------------- P1-2 AF_UNIX identity / fd lifecycle ------------------- */

static int fn_unix_accept_close_crossproc(void)
{
    const char *sp = "/tmp/zr4_srv.sock";
    const char *cp = "/tmp/zr4_cli.sock";
    unlink(sp);
    unlink(cp);
    int srv = socket(AF_UNIX, SOCK_STREAM, 0);
    if (srv < 0) return 1;
    if (unix_bind_to(srv, sp) != 0) return 2;
    if (listen(srv, 4) != 0) return 3;

    pid_t p = fork();
    if (p < 0) return 4;
    if (p == 0) {
        alarm(15);
        close(srv);
        int cli = socket(AF_UNIX, SOCK_STREAM, 0);
        if (cli < 0) _exit(11);
        if (unix_bind_to(cli, cp) != 0) _exit(12);
        struct sockaddr_un su;
        socklen_t sl;
        unix_make_addr(sp, &su, &sl);
        if (connect(cli, (struct sockaddr *)&su, sl) != 0) _exit(13);
        char peer[256];
        if (unix_getpeername_path(cli, peer, sizeof(peer)) != 0) _exit(14);
        if (strcmp(peer, sp) != 0) {
            printf("CROSS_PEER_CLIENT_GOT=%s\n", peer);
            _exit(15);
        }
        char c = 'x';
        if (write(cli, &c, 1) != 1) _exit(16);
        close(cli);
        _exit(0);
    }

    struct sockaddr_un peer;
    socklen_t plen = sizeof(peer);
    memset(&peer, 0, sizeof(peer));
    int acc = accept(srv, (struct sockaddr *)&peer, &plen);
    if (acc < 0) return 5;
    size_t poff = offsetof(struct sockaddr_un, sun_path);
    if (plen <= poff || strcmp(peer.sun_path, cp) != 0) {
        printf("ACCEPT_PEER_GOT=%s\n", peer.sun_path);
        return 6;
    }
    close(srv);  // accepted socket's identity must not depend on listener fd

    char self[256], p2[256];
    if (unix_getsockname_path(acc, self, sizeof(self)) != 0) return 7;
    if (strcmp(self, sp) != 0) {
        printf("ACCEPT_GETSOCKNAME_GOT=%s\n", self);
        return 8;
    }
    if (unix_getpeername_path(acc, p2, sizeof(p2)) != 0) return 9;
    if (strcmp(p2, cp) != 0) {
        printf("ACCEPT_GETPEERNAME_GOT=%s\n", p2);
        return 10;
    }
    char c;
    if (read(acc, &c, 1) != 1) return 17;
    close(acc);
    int st = 0;
    waitpid(p, &st, 0);
    unlink(sp);
    unlink(cp);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("CROSS_CHILD_STATUS=0x%x\n", st);
        return 18;
    }
    return 0;
}

static int fn_unix_dup_close_range_exec(void)
{
    char path[256];
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s < 0) return 1;
    unlink("/tmp/zr4_dup.sock");
    if (unix_bind_to(s, "/tmp/zr4_dup.sock") != 0) return 2;
    int d = dup(s);
    if (d < 0) return 3;
    close(s);
    if (unix_getsockname_path(d, path, sizeof(path)) != 0) return 4;
    if (strcmp(path, "/tmp/zr4_dup.sock") != 0) return 5;
    close(d);
    unlink("/tmp/zr4_dup.sock");

    unlink("/tmp/zr4_cr.sock");
    s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s < 0) return 6;
    if (unix_bind_to(s, "/tmp/zr4_cr.sock") != 0) return 7;
    if (dup2(s, 30) != 30) return 8;
    close(s);
    if (syscall(__NR_close_range, 25U, 35U, 0U) != 0) return 9;
    errno = 0;
    if (fcntl(30, F_GETFD) != -1 || errno != EBADF) return 10;
    int fd = (int)syscall(__NR_openat, AT_FDCWD, "/etc/debian_version",
                          O_RDONLY | O_CLOEXEC, 0);
    if (fd < 0) return 11;
    close(fd);
    unlink("/tmp/zr4_cr.sock");

    // close_range across all guest fds must keep internal fds alive.
    pid_t cp = fork();
    if (cp < 0) return 12;
    if (cp == 0) {
        int x = open("/dev/null", O_RDONLY);
        if (x < 0) _exit(1);
        if (syscall(__NR_close_range, 3U, ~0U, 0U) != 0) _exit(2);
        errno = 0;
        if (fcntl(x, F_GETFD) != -1 || errno != EBADF) _exit(3);
        int t = (int)syscall(__NR_openat, AT_FDCWD, "/etc/debian_version",
                             O_RDONLY | O_CLOEXEC, 0);
        if (t < 0) _exit(4);
        close(t);
        _exit(0);
    }
    int st = 0;
    waitpid(cp, &st, 0);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) return 13;

    // exec with an inherited bound socket fd: getsockname must still map.
    unlink("/tmp/zr4_exec.sock");
    s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s < 0) return 14;
    if (unix_bind_to(s, "/tmp/zr4_exec.sock") != 0) return 15;
    if (dup2(s, 40) != 40) return 16;
    close(s);
    fcntl(40, F_SETFD, 0);
    cp = fork();
    if (cp < 0) return 17;
    if (cp == 0) {
        char *const argv[] = { ZD_TEST_SELF, "inherit_fd", "40",
                               "/tmp/zr4_exec.sock", NULL };
        char *const envp[] = { "PATH=/bin:/usr/bin:/sbin:/bin", NULL };
        syscall(__NR_execve, ZD_TEST_SELF, argv, envp);
        _exit(77);
    }
    waitpid(cp, &st, 0);
    close(40);
    unlink("/tmp/zr4_exec.sock");
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("INHERIT_CHILD_STATUS=0x%x\n", st);
        return 18;
    }
    return 0;
}

static int fn_unix_cap_300_sockets(void)
{
    struct rlimit rl;
    if (getrlimit(RLIMIT_NOFILE, &rl) == 0 && rl.rlim_cur < 1500) {
        rl.rlim_cur = rl.rlim_max < 1500 ? rl.rlim_max : 1500;
        setrlimit(RLIMIT_NOFILE, &rl);
    }
    enum { N = 270 };
    int fds[N];
    char want[256], got[256];
    for (int i = 0; i < N; i++) {
        snprintf(want, sizeof(want), "/tmp/zr4_c%03d.sock", i);
        unlink(want);
        fds[i] = socket(AF_UNIX, SOCK_STREAM, 0);
        if (fds[i] < 0) {
            printf("CAP_SOCKET_FAIL i=%d errno=%d\n", i, errno);
            return 1;
        }
        if (unix_bind_to(fds[i], want) != 0) {
            printf("CAP_BIND_FAIL i=%d errno=%d\n", i, errno);
            return 2;
        }
    }
    for (int i = 0; i < N; i++) {
        snprintf(want, sizeof(want), "/tmp/zr4_c%03d.sock", i);
        if (unix_getsockname_path(fds[i], got, sizeof(got)) != 0 ||
            strcmp(got, want) != 0) {
            printf("CAP_GETSOCKNAME_FAIL i=%d got=%s errno=%d\n", i, got,
                   errno);
            return 3;
        }
        close(fds[i]);
        unlink(want);
    }
    return 0;
}

static int fn_unix_recvmmsg_peer(void)
{
    const char *sp = "/tmp/zr4_rv_srv.sock";
    const char *cp = "/tmp/zr4_rv_cli.sock";
    unlink(sp);
    unlink(cp);
    int srv = socket(AF_UNIX, SOCK_STREAM, 0);
    if (srv < 0) return 1;
    if (unix_bind_to(srv, sp) != 0 || listen(srv, 2) != 0) return 2;
    int cli = socket(AF_UNIX, SOCK_STREAM, 0);
    if (cli < 0) return 3;
    if (unix_bind_to(cli, cp) != 0) return 4;
    struct sockaddr_un su;
    socklen_t sl;
    unix_make_addr(sp, &su, &sl);
    if (connect(cli, (struct sockaddr *)&su, sl) != 0) return 5;
    int acc = accept(srv, NULL, NULL);
    if (acc < 0) return 6;
    char byte = 'Q';
    if (write(cli, &byte, 1) != 1) return 7;

    struct mmsghdr mm;
    struct iovec iov;
    struct sockaddr_un from;
    char data[4];
    memset(&mm, 0, sizeof(mm));
    memset(&from, 0, sizeof(from));
    memset(&iov, 0, sizeof(iov));
    iov.iov_base = data;
    iov.iov_len = sizeof(data);
    mm.msg_hdr.msg_name = &from;
    mm.msg_hdr.msg_namelen = sizeof(from);
    mm.msg_hdr.msg_iov = &iov;
    mm.msg_hdr.msg_iovlen = 1;
    struct timespec tv = { 5, 0 };
    long r = syscall(SYS_recvmmsg, acc, &mm, 1U, 0U, &tv);
    if (r != 1) {
        printf("RECVMMSG_RET=%ld errno=%d\n", r, errno);
        return 8;
    }
    if (mm.msg_len != 1 || data[0] != 'Q') return 9;
    size_t off = offsetof(struct sockaddr_un, sun_path);
    if (mm.msg_hdr.msg_namelen <= off ||
        strcmp(from.sun_path, cp) != 0) {
        printf("RECVMMSG_PEER_GOT=%s namelen=%u\n", from.sun_path,
               (unsigned)mm.msg_hdr.msg_namelen);
        return 10;
    }
    close(acc);
    close(cli);
    close(srv);
    unlink(sp);
    unlink(cp);
    return 0;
}

static int fn_unix_sendmmsg_host_sentinel(void)
{
    const char *guest_sent = "/tmp/zr4_mm_sentinel";
    const char *host_root = getenv("ZD_SV_HOST_ROOT");
    if (!host_root || !*host_root) {
        printf("HOST_ROOT_ENV_MISSING=1\n");
        return 1;
    }
    unlink(guest_sent);
    int sent = socket(AF_UNIX, SOCK_DGRAM, 0);
    if (sent < 0) return 2;
    if (unix_bind_to(sent, guest_sent) != 0) return 3;
    int fl = fcntl(sent, F_GETFL, 0);
    if (fl >= 0) fcntl(sent, F_SETFL, fl | O_NONBLOCK);

    int tx = socket(AF_UNIX, SOCK_DGRAM, 0);
    if (tx < 0) return 4;
    char hostpath[512];
    if (snprintf(hostpath, sizeof(hostpath), "%s%s", host_root,
                 guest_sent) >= (int)sizeof(hostpath)) return 5;

    enum { N = 1025 };
    struct mmsghdr *vec = calloc(N, sizeof(*vec));
    struct iovec *iov = calloc(N, sizeof(*iov));
    struct sockaddr_un *dst = calloc(N, sizeof(*dst));
    char *payload = strdup("H");
    if (!vec || !iov || !dst || !payload) return 6;
    socklen_t dlen = 0;
    if (unix_make_addr(hostpath, &dst[0], &dlen) != 0) return 7;
    for (int i = 0; i < N; i++) {
        memcpy(&dst[i], &dst[0], sizeof(*dst));
        iov[i].iov_base = payload;
        iov[i].iov_len = 1;
        vec[i].msg_hdr.msg_name = &dst[i];
        vec[i].msg_hdr.msg_namelen = dlen;
        vec[i].msg_hdr.msg_iov = &iov[i];
        vec[i].msg_hdr.msg_iovlen = 1;
    }
    long r = syscall(SYS_sendmmsg, tx, vec, (unsigned int)N, 0U);
    int leak = 0;
    char drain[8];
    long got = recv(sent, drain, sizeof(drain), 0);
    if (got >= 0) leak = 1;
    free(vec);
    free(iov);
    free(dst);
    free(payload);
    close(tx);
    close(sent);
    unlink(guest_sent);
    if (leak) {
        printf("SENDMMSG_HOST_SENTINEL_LEAK ret=%ld\n", r);
        return 8;
    }
    if (r >= 0) {
        printf("SENDMMSG_VLEN1025_RET=%ld (expected fail-closed)\n", r);
        return 9;
    }
    return 0;
}

static int fn_unix_bind_root_dotdot(void)
{
    const char *path = "/dev/../tmp/zr4_dotdot.sock";
    const char *want = "/tmp/zr4_dotdot.sock";
    unlink(want);
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s < 0) return 1;
    if (unix_bind_to(s, path) != 0) {
        printf("BIND_DOTDOT_FAIL errno=%d\n", errno);
        return 2;
    }
    char got[256];
    if (unix_getsockname_path(s, got, sizeof(got)) != 0) return 3;
    close(s);
    unlink(want);
    if (strcmp(got, want) != 0) {
        printf("BIND_DOTDOT_GOT=%s\n", got);
        return 4;
    }
    return 0;
}

/* ---------------- P1-3 concurrent exec ---------------------------------- */

static char *g_arg_a;
static char *g_arg_b;
static volatile int g_barrier;
static char *g_exec_env[] = { "PATH=/bin:/usr/bin:/sbin:/bin", NULL };

static char *make_long_arg(size_t len, char ch)
{
    char *p = malloc(len + 1);
    if (!p) return NULL;
    if (len > 2) {
        p[0] = ch;
        p[1] = ':';
        memset(p + 2, ch, len - 2);
    } else {
        memset(p, ch, len);
    }
    p[len] = 0;
    return p;
}

static void *two_exec_thread_a(void *arg)
{
    (void)arg;
    while (!g_barrier) sched_yield();
    char *const argv[] = { "echo", g_arg_a, NULL };
    long rr = syscall(__NR_execve, "/bin/echo", argv, g_exec_env);
    (void)rr;
    return NULL;
}

static void *two_exec_thread_b(void *arg)
{
    (void)arg;
    while (!g_barrier) sched_yield();
    char *const argv[] = { "echo", g_arg_b, NULL };
    long rr = syscall(__NR_execve, "/bin/echo", argv, g_exec_env);
    (void)rr;
    return NULL;
}

static int child_two_exec(void)
{
    g_barrier = 0;
    pthread_t a, b;
    if (pthread_create(&a, NULL, two_exec_thread_a, NULL) != 0) return 1;
    if (pthread_create(&b, NULL, two_exec_thread_b, NULL) != 0) return 2;
    g_barrier = 1;
    pthread_join(a, NULL);
    pthread_join(b, NULL);
    return 77;
}

static volatile int g_loop_stop;

static void *fork_loop_thread(void *arg)
{
    (void)arg;
    for (int i = 0; i < 50 && !g_loop_stop; i++) {
        pid_t p = fork();
        if (p == 0) _exit(0);
        if (p > 0) {
            int st = 0;
            waitpid(p, &st, 0);
        }
    }
    return NULL;
}

static void *spawn_loop_thread(void *arg)
{
    (void)arg;
    char *const argv[] = { "/bin/true", NULL };
    for (int i = 0; i < 30 && !g_loop_stop; i++) {
        pid_t p = 0;
        if (posix_spawn(&p, "/bin/true", NULL, NULL, argv, g_exec_env) == 0 && p > 0) {
            int st = 0;
            waitpid(p, &st, 0);
        }
    }
    return NULL;
}

static void signal_noop_handler(int sig)
{
    (void)sig;
}

static void *signal_loop_thread(void *arg)
{
    (void)arg;
    for (int i = 0; i < 200 && !g_loop_stop; i++) {
        kill(getpid(), SIGUSR1);
        usleep(500);
    }
    return NULL;
}

static int child_exec_fork(void)
{
    g_loop_stop = 0;
    pthread_t t;
    if (pthread_create(&t, NULL, fork_loop_thread, NULL) != 0) return 1;
    usleep(30000);
    g_loop_stop = 1;
    char *const argv[] = { "echo", g_arg_a, NULL };
    syscall(__NR_execve, "/bin/echo", argv, g_exec_env);
    return 77;
}

static int child_exec_spawn(void)
{
    g_loop_stop = 0;
    pthread_t t;
    if (pthread_create(&t, NULL, spawn_loop_thread, NULL) != 0) return 1;
    usleep(30000);
    g_loop_stop = 1;
    char *const argv[] = { "echo", g_arg_a, NULL };
    syscall(__NR_execve, "/bin/echo", argv, g_exec_env);
    return 77;
}

static int child_exec_signal(void)
{
    g_loop_stop = 0;
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = signal_noop_handler;
    sigemptyset(&sa.sa_mask);
    if (sigaction(SIGUSR1, &sa, NULL) != 0) return 1;
    pthread_t t;
    if (pthread_create(&t, NULL, signal_loop_thread, NULL) != 0) return 2;
    usleep(30000);
    g_loop_stop = 1;
    char *const argv[] = { "echo", g_arg_a, NULL };
    syscall(__NR_execve, "/bin/echo", argv, g_exec_env);
    return 77;
}

static int run_echo_child(const char *name, int (*child_fn)(void), int two_args)
{
    int pfd[2];
    if (pipe(pfd) != 0) return 1;
    pid_t p = fork();
    if (p < 0) return 1;
    if (p == 0) {
        alarm(20);
        close(pfd[0]);
        if (dup2(pfd[1], 1) != 1) _exit(90);
        close(pfd[1]);
        int rc = child_fn();
        _exit(rc ? rc : 77);
    }
    close(pfd[1]);
    char out[32768];
    size_t n = 0;
    read_all_fd(pfd[0], out, sizeof(out), &n);
    close(pfd[0]);
    int st = 0;
    waitpid(p, &st, 0);
    char expa[9000], expb[9000];
    snprintf(expa, sizeof(expa), "%s\n", g_arg_a);
    snprintf(expb, sizeof(expb), "%s\n", g_arg_b);
    int ok = WIFEXITED(st) && WEXITSTATUS(st) == 0 &&
             (strcmp(out, expa) == 0 || (two_args && strcmp(out, expb) == 0));
    if (!ok) {
        printf("EXEC_STRESS_%s_FAIL status=0x%x outlen=%zu ret=%d\n", name,
               st, n, WEXITSTATUS(st));
        fflush(stdout);
        return 1;
    }
    return 0;
}

static int fn_exec_concurrent_stress(void)
{
    g_arg_a = make_long_arg(4096, 'A');
    g_arg_b = make_long_arg(8192, 'B');
    if (!g_arg_a || !g_arg_b) return 1;
    int fails = 0;
    for (int i = 0; i < 12; i++)
        fails += run_echo_child("TWO", child_two_exec, 1);
    for (int i = 0; i < 6; i++)
        fails += run_echo_child("FORK", child_exec_fork, 0);
    for (int i = 0; i < 6; i++)
        fails += run_echo_child("SPAWN", child_exec_spawn, 0);
    for (int i = 0; i < 6; i++)
        fails += run_echo_child("SIG", child_exec_signal, 0);
    free(g_arg_a);
    free(g_arg_b);
    return fails ? 1 : 0;
}

/* ---------------- P2-1 openat/openat2 O_EXCL symlink -------------------- */

struct zr4_open_how {
    uint64_t flags;
    uint64_t mode;
    uint64_t resolve;
};

static int fn_open_excl_symlink(void)
{
    const char *target = "/tmp/zr4_excl_target";
    const char *exists = "/tmp/zr4_excl_exists";
    const char *dangle = "/tmp/zr4_excl_dangle";
    const char *missing = "/tmp/zr4_excl_missing";
    unlink(exists);
    unlink(dangle);
    unlink(missing);
    unlink(target);
    int fd = open(target, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (fd < 0) return 1;
    if (write(fd, "KEEP", 4) != 4) return 2;
    close(fd);
    if (symlink(target, exists) != 0) return 3;
    if (symlink(missing, dangle) != 0) return 4;

    const char *paths[2] = { exists, dangle };
    for (int i = 0; i < 2; i++) {
        errno = 0;
        long r = syscall(SYS_openat, AT_FDCWD, paths[i],
                         O_WRONLY | O_CREAT | O_EXCL, 0600);
        if (r != -1 || errno != EEXIST) {
            printf("OPENAT_EXCL i=%d ret=%ld errno=%d\n", i, r, errno);
            if (r >= 0) close((int)r);
            return 5;
        }
        struct zr4_open_how how;
        memset(&how, 0, sizeof(how));
        how.flags = O_WRONLY | O_CREAT | O_EXCL;
        how.mode = 0600;
        errno = 0;
        r = syscall(__NR_openat2, AT_FDCWD, paths[i], &how, sizeof(how));
        if (r != -1 || errno != EEXIST) {
            printf("OPENAT2_EXCL i=%d ret=%ld errno=%d\n", i, r, errno);
            if (r >= 0) close((int)r);
            return 6;
        }
        how.resolve = RESOLVE_NO_SYMLINKS;
        errno = 0;
        r = syscall(__NR_openat2, AT_FDCWD, paths[i], &how, sizeof(how));
        if (r != -1 || errno != EEXIST) {
            printf("OPENAT2_EXCL_NSYML i=%d ret=%ld errno=%d\n", i, r, errno);
            if (r >= 0) close((int)r);
            return 7;
        }
    }
    // Target untouched; dangling target not created.
    char buf[8] = { 0 };
    fd = open(target, O_RDONLY);
    if (fd < 0) return 8;
    ssize_t n = read(fd, buf, sizeof(buf));
    close(fd);
    if (n != 4 || memcmp(buf, "KEEP", 4) != 0) return 9;
    errno = 0;
    if (syscall(SYS_faccessat, AT_FDCWD, missing, F_OK, 0) == 0 ||
        errno != ENOENT) return 10;

    // Normal O_EXCL creation still works.
    const char *fresh = "/tmp/zr4_excl_fresh";
    unlink(fresh);
    fd = (int)syscall(SYS_openat, AT_FDCWD, fresh,
                      O_WRONLY | O_CREAT | O_EXCL, 0600);
    if (fd < 0) return 11;
    close(fd);
    unlink(fresh);
    unlink(exists);
    unlink(dangle);
    unlink(target);
    return 0;
}

/* ---------------- P2-2/3 exec argv, envp, shebang, relative path -------- */

static int run_exec_wait(char *const argv[], char *const envp[])
{
    pid_t p = fork();
    if (p < 0) return -1;
    if (p == 0) {
        alarm(20);
        syscall(__NR_execve, argv[0], argv, envp);
        _exit(77);
    }
    int st = 0;
    waitpid(p, &st, 0);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("EXEC_WAIT_FAIL status=0x%x\n", st);
        return -1;
    }
    return 0;
}

static int fn_exec_many_args_and_env(void)
{
    char *envp[] = { "PATH=/bin:/usr/bin:/sbin:/bin", NULL };
    char exp[32];
    // 129 args total argc = 129, and 1000 args total argc = 1000.
    const int totals[2] = { 129, 1000 };
    for (int k = 0; k < 2; k++) {
        int total = totals[k];
        char **argv = calloc((size_t)total + 1, sizeof(char *));
        if (!argv) return 1;
        char pad[64];
        snprintf(pad, sizeof(pad), "pad_%d", k);
        snprintf(exp, sizeof(exp), "%d", total);
        argv[0] = ZD_TEST_SELF;
        argv[1] = "argc";
        argv[2] = exp;
        for (int i = 3; i < total; i++) argv[i] = pad;
        argv[total] = NULL;
        int rc = run_exec_wait(argv, envp);
        free(argv);
        if (rc != 0) return 2;
    }

    // envp beyond 128 entries (300 entries).
    enum { EC = 300 };
    char *envbig[EC + 1];
    char **store = calloc(EC, sizeof(char *));
    if (!store) return 3;
    for (int i = 0; i < EC; i++) {
        store[i] = malloc(64);
        if (!store[i]) return 4;
        if (i == EC - 1) snprintf(store[i], 64, "ZR4_LAST=OK");
        else snprintf(store[i], 64, "ZR4_ENV_%03d=v", i);
        envbig[i] = store[i];
    }
    envbig[EC] = NULL;
    char *argv[] = { ZD_TEST_SELF, "envcheck", NULL };
    int rc = run_exec_wait(argv, envbig);
    for (int i = 0; i < EC; i++) free(store[i]);
    free(store);
    if (rc != 0) return 5;

    // Shebang interpreter with >128 arguments.
    const char *script = "/tmp/zr4_shebang_test";
    unlink(script);
    int sfd = open(script, O_WRONLY | O_CREAT | O_TRUNC, 0755);
    if (sfd < 0) return 6;
    const char *body = "#!/tmp/zd_sv_review4_test shebang\n";
    if (write(sfd, body, strlen(body)) != (ssize_t)strlen(body)) return 7;
    close(sfd);
    chmod(script, 0755);
    int user_pad = 199;  // original argc = 1 + 1 + 199 = 201 -> after = 203
    int after_argc = 3 + (2 + user_pad);  // 204? 1+1+user_pad = 201; 3+200=203
    after_argc = 3 + (1 + user_pad);
    char **sargv = calloc((size_t)(2 + user_pad) + 1, sizeof(char *));
    if (!sargv) return 8;
    char expbuf[32];
    snprintf(expbuf, sizeof(expbuf), "%d", after_argc);
    char pad2[32];
    snprintf(pad2, sizeof(pad2), "spad");
    sargv[0] = (char *)script;
    sargv[1] = expbuf;
    for (int i = 0; i < user_pad; i++) sargv[2 + i] = pad2;
    sargv[2 + user_pad] = NULL;
    // argv[0] is the script path; execve replaces it.
    int srd = run_exec_wait(sargv, envp);
    free(sargv);
    unlink(script);
    if (srd != 0) return 9;
    return 0;
}

static int fn_exec_relative_symlink_dotdot(void)
{
    const char *base = "/tmp/zr4_path";
    const char *prog = "/tmp/zr4_path/real/prog";
    const char *sub = "/tmp/zr4_path/real/sub";
    const char *linkp = "/tmp/zr4_path/link";
    const char *wrong = "/tmp/zr4_path/prog";
    unlink(linkp);
    unlink(wrong);
    unlink(prog);
    rmdir(sub);
    rmdir("/tmp/zr4_path/real");
    rmdir(base);
    if (mkdir(base, 0755) != 0) return 1;
    if (mkdir("/tmp/zr4_path/real", 0755) != 0) return 2;
    if (mkdir(sub, 0755) != 0) return 3;
    if (copy_self_to(prog) != 0) return 4;
    if (symlink("real/sub", linkp) != 0) return 5;
    int wf = open(wrong, O_WRONLY | O_CREAT | O_TRUNC, 0755);
    if (wf < 0) return 6;
    const char *wrongscript = "#!/bin/sh\nexit 42\n";
    if (write(wf, wrongscript, strlen(wrongscript)) != (ssize_t)strlen(wrongscript))
        return 7;
    close(wf);
    chmod(wrong, 0755);

    char *envp[] = { "PATH=/bin:/usr/bin:/sbin:/bin", NULL };
    int rc = 0;
    pid_t p = fork();
    if (p < 0) return 8;
    if (p == 0) {
        alarm(15);
        if (chdir(base) != 0) _exit(1);
        char *argv[] = { "./link/../prog", "relok", NULL };
        syscall(__NR_execve, "link/../prog", argv, envp);
        _exit(77);
    }
    int st = 0;
    waitpid(p, &st, 0);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("EXEC_REL_SYMLINK_STATUS=0x%x\n", st);
        rc = 9;
    }

    int dfd = open(base, O_RDONLY | O_DIRECTORY);
    if (dfd < 0) return 10;
    p = fork();
    if (p < 0) return 11;
    if (p == 0) {
        alarm(15);
        char *argv[] = { "link/../prog", "relok", NULL };
        syscall(__NR_execveat, dfd, "link/../prog", argv, envp, 0);
        _exit(77);
    }
    close(dfd);
    st = 0;
    waitpid(p, &st, 0);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("EXECVEAT_REL_SYMLINK_STATUS=0x%x\n", st);
        rc = 12;
    }

    unlink(linkp);
    unlink(wrong);
    unlink(prog);
    rmdir(sub);
    rmdir("/tmp/zr4_path/real");
    rmdir(base);
    return rc;
}

/* ---------------- P2-4 CLOEXEC 0/1/2 and >2048 -------------------------- */

static int helper_cloexec_check(int fd)
{
    errno = 0;
    int r = fcntl(fd, F_GETFD);
    if (r == -1) return errno == EBADF ? 0 : 2;
    // Bionic's static/dynamic libc startup reopens closed std fds 0/1/2 on
    // /dev/null before main(); distinguish that refill from a leaked original
    // descriptor by requiring the fd to point at /dev/null.
    if (fd >= 0 && fd <= 2) {
        char p[32], lp[128];
        snprintf(p, sizeof(p), "/proc/self/fd/%d", fd);
        ssize_t ll = readlink(p, lp, sizeof(lp) - 1);
        if (ll > 0) {
            lp[ll] = 0;
            if (strcmp(lp, "/dev/null") == 0) return 0;
        }
    }
    return 1;
}

static int fn_cloexec_low_high_fds(void)
{
    for (int target = 0; target < 3; target++) {
        pid_t p = fork();
        if (p < 0) return 1;
        if (p == 0) {
            alarm(20);
            char path[64];
            snprintf(path, sizeof(path), "/tmp/zr4_clo_tgt_%d", target);
            int fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0600);
            if (fd < 0) _exit(1);
            if (dup2(fd, target) != target) _exit(2);
            if (fd != target) close(fd);
            if (fcntl(target, F_SETFD, FD_CLOEXEC) != 0) _exit(3);
            char fdbuf[16];
            snprintf(fdbuf, sizeof(fdbuf), "%d", target);
            char *const argv[] = { ZD_TEST_SELF, "cloexec_check", fdbuf, NULL };
            char *const envp[] = { "PATH=/bin:/usr/bin", NULL };
            syscall(__NR_execve, ZD_TEST_SELF, argv, envp);
            _exit(77);
        }
        int st = 0;
        waitpid(p, &st, 0);
        char path[64];
        snprintf(path, sizeof(path), "/tmp/zr4_clo_tgt_%d", target);
        unlink(path);
        if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
            printf("CLOEXEC_FD%d_FAIL status=0x%x\n", target, st);
            return 2;
        }
    }

    // Open >2100 fds with CLOEXEC; the highest one must be closed by exec
    // (old fixed 2048 list truncated the scan and left high fds open).
    struct rlimit rl;
    if (getrlimit(RLIMIT_NOFILE, &rl) == 0 && rl.rlim_cur < 4096) {
        rl.rlim_cur = rl.rlim_max < 4096 ? rl.rlim_max : 4096;
        setrlimit(RLIMIT_NOFILE, &rl);
    }
    pid_t p = fork();
    if (p < 0) return 3;
    if (p == 0) {
        alarm(25);
        int maxfd = -1;
        for (int i = 0; i < 2300; i++) {
            int fd = open("/dev/null", O_RDONLY | O_CLOEXEC);
            if (fd < 0) break;
            if (fd > maxfd) maxfd = fd;
        }
        if (maxfd < 2100) {
            printf("CLOEXEC_HIGH_OPEN_FAIL maxfd=%d errno=%d\n", maxfd, errno);
            _exit(1);
        }
        char fdbuf[32];
        snprintf(fdbuf, sizeof(fdbuf), "%d", maxfd);
        char *const argv[] = { ZD_TEST_SELF, "cloexec_check", fdbuf, NULL };
        char *const envp[] = { "PATH=/bin:/usr/bin", NULL };
        syscall(__NR_execve, ZD_TEST_SELF, argv, envp);
        _exit(77);
    }
    int st = 0;
    waitpid(p, &st, 0);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("CLOEXEC_HIGH_FAIL status=0x%x\n", st);
        return 4;
    }
    return 0;
}

static int fn_cloexec_raw_helper(void)
{
    const char *helper = "/tmp/zd_sv_cloexec_raw";
    if (access(helper, X_OK) != 0) {
        printf("CLOEXEC_RAW_HELPER_MISSING path=%s errno=%d\n", helper, errno);
        return 1;
    }
    pid_t p = fork();
    if (p < 0) return 2;
    if (p == 0) {
        alarm(20);
        struct rlimit rl;
        if (getrlimit(RLIMIT_NOFILE, &rl) == 0 && rl.rlim_cur < 4096) {
            rl.rlim_cur = rl.rlim_max < 4096 ? rl.rlim_max : 4096;
            setrlimit(RLIMIT_NOFILE, &rl);
        }
        static const int targets[4] = { 0, 1, 2, 2300 };
        for (int i = 0; i < 4; i++) {
            int fd = open("/dev/null", O_RDONLY);
            if (fd < 0) _exit(10 + i);
            if (dup2(fd, targets[i]) != targets[i]) _exit(20 + i);
            if (fd != targets[i]) close(fd);
            if (fcntl(targets[i], F_SETFD, FD_CLOEXEC) != 0) _exit(30 + i);
        }
        char *const argv[] = { (char *)helper, NULL };
        char *const envp[] = { NULL };
        syscall(__NR_execve, helper, argv, envp);
        _exit(77);
    }
    int st = 0;
    if (waitpid(p, &st, 0) < 0) return 3;
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("CLOEXEC_RAW_FAIL status=0x%x\n", st);
        return 4;
    }
    printf("ZD_SV_CLOEXEC_RAW_OK\n");
    return 0;
}

/* ---------------- P2-5 guest SIGSYS virtual disposition ----------------- */

static volatile sig_atomic_t g_sigsys_seen;
static volatile int g_sigsys_code;
static volatile int g_sigsys_ok_trap;

static void guest_sigsys_handler(int sig, siginfo_t *si, void *uc)
{
    (void)sig;
    (void)uc;
    g_sigsys_seen++;
    g_sigsys_code = si ? si->si_code : -1;
}

static int trapped_open_ok(void)
{
    int fd = (int)syscall(__NR_openat, AT_FDCWD, "/etc/debian_version",
                          O_RDONLY | O_CLOEXEC, 0);
    if (fd < 0) return 0;
    close(fd);
    return 1;
}

static int fn_guest_sigsys_virtual(void)
{
    struct sigaction old;
    memset(&old, 0x5a, sizeof(old));
    if (sigaction(SIGSYS, NULL, &old) != 0) return 1;
    if (old.sa_handler != SIG_DFL || old.sa_flags != 0) {
        printf("SIGSYS_QUERY_LEAK handler=%p flags=%d\n",
               (void *)old.sa_handler, old.sa_flags);
        return 2;
    }
    if (trapped_open_ok() != 1) return 3;

    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_sigaction = guest_sigsys_handler;
    sigfillset(&sa.sa_mask);
    sa.sa_flags = SA_SIGINFO;
    if (sigaction(SIGSYS, &sa, NULL) != 0) return 4;
    struct sigaction got;
    memset(&got, 0, sizeof(got));
    if (sigaction(SIGSYS, NULL, &got) != 0) return 5;
    if (got.sa_sigaction != guest_sigsys_handler) {
        printf("SIGSYS_QUERY_SET_MISMATCH\n");
        return 6;
    }
    g_sigsys_seen = 0;
    g_sigsys_code = 0;
    if (raise(SIGSYS) != 0) return 7;
    for (int i = 0; i < 1000 && !g_sigsys_seen; i++) usleep(1000);
    if (g_sigsys_seen != 1) {
        printf("SIGSYS_GUEST_HANDLER_NOT_RUN seen=%d\n", (int)g_sigsys_seen);
        return 8;
    }
    if (g_sigsys_code == SYS_SECCOMP) {
        printf("SIGSYS_GUEST_CODE_IS_SECCOMP\n");
        return 9;
    }
    if (trapped_open_ok() != 1) return 10;

    // SIG_IGN
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = SIG_IGN;
    if (sigaction(SIGSYS, &sa, NULL) != 0) return 11;
    g_sigsys_seen = 0;
    if (raise(SIGSYS) != 0) return 12;
    usleep(20000);
    if (g_sigsys_seen != 0) return 13;
    if (trapped_open_ok() != 1) return 14;

    // Default disposition must terminate with SIGSYS.
    pid_t p = fork();
    if (p < 0) return 15;
    if (p == 0) {
        alarm(5);
        struct sigaction dfl;
        memset(&dfl, 0, sizeof(dfl));
        dfl.sa_handler = SIG_DFL;
        sigemptyset(&dfl.sa_mask);
        syscall(__NR_rt_sigaction, SIGSYS, &dfl, NULL,
                sizeof(unsigned long));
        unsigned long unblock = SIGSYS_BIT;
        syscall(__NR_rt_sigprocmask, SIG_UNBLOCK, &unblock, NULL,
                sizeof(unblock));
        raise(SIGSYS);
        _exit(0);
    }
    int st = 0;
    waitpid(p, &st, 0);
    if (!WIFSIGNALED(st) || WTERMSIG(st) != SIGSYS) {
        printf("SIGSYS_DEFAULT_NOT_KILLED status=0x%x\n", st);
        return 16;
    }
    if (trapped_open_ok() != 1) return 17;
    return 0;
}

/* ---------------- P2-6 remaining semantics ------------------------------ */

static int fn_sigprocmask_validate_order(void)
{
    unsigned long oldset = 0x123456789abcdef0UL;
    unsigned long set = SIGUSR1_BIT;
    errno = 0;
    long r = syscall(__NR_rt_sigprocmask, SIG_BLOCK, (void *)1, &oldset,
                     sizeof(oldset));
    if (r != -1 || errno != EFAULT || oldset != 0x123456789abcdef0UL) {
        printf("PROCMASK_BADPTR r=%ld errno=%d old=%lx\n", r, errno, oldset);
        return 1;
    }
    oldset = 0x123456789abcdef0UL;
    errno = 0;
    r = syscall(__NR_rt_sigprocmask, 99, &set, &oldset, sizeof(oldset));
    if (r != -1 || errno != EINVAL || oldset != 0x123456789abcdef0UL) {
        printf("PROCMASK_BADHOW r=%ld errno=%d old=%lx\n", r, errno, oldset);
        return 2;
    }
    oldset = 0x123456789abcdef0UL;
    errno = 0;
    r = syscall(__NR_rt_sigprocmask, SIG_BLOCK, &set, &oldset, 4);
    if (r != -1 || errno != EINVAL || oldset != 0x123456789abcdef0UL) {
        printf("PROCMASK_BADSIZE r=%ld errno=%d old=%lx\n", r, errno, oldset);
        return 3;
    }
    return 0;
}

static int fn_unix_writeback_error(void)
{
    const char *srvp = "/tmp/zr4_wb_srv";
    const char *clip = "/tmp/zr4_wb_cli";
    unlink(srvp);
    unlink(clip);
    int s = socket(AF_UNIX, SOCK_DGRAM, 0);
    if (s < 0) return 1;
    if (unix_bind_to(s, srvp) != 0) {
        close(s);
        return 2;
    }
    pid_t p = fork();
    if (p < 0) { close(s); return 3; }
    if (p == 0) {
        alarm(10);
        int c = socket(AF_UNIX, SOCK_DGRAM, 0);
        if (c < 0) _exit(11);
        if (unix_bind_to(c, clip) != 0) _exit(12);
        struct sockaddr_un dst;
        socklen_t dlen = 0;
        if (unix_make_addr(srvp, &dst, &dlen) != 0) _exit(13);
        if (sendto(c, "A", 1, 0, (struct sockaddr *)&dst, dlen) != 1) _exit(14);
        if (sendto(c, "B", 1, 0, (struct sockaddr *)&dst, dlen) != 1) _exit(15);
        usleep(100000);
        close(c);
        _exit(0);
    }
    char buf[8];
    struct sockaddr_un from;
    socklen_t len = sizeof(from);
    memset(&from, 0, sizeof(from));
    ssize_t vr = recvfrom(s, buf, sizeof(buf), 0, (struct sockaddr *)&from,
                          &len);
    if (vr != 1) {
        printf("RECVFROM_VALID r=%zd errno=%d\n", vr, errno);
        close(s);
        return 4;
    }
    if (strcmp(from.sun_path, clip) != 0) {
        printf("RECVFROM_PEER_LEAK=%s\n", from.sun_path);
        close(s);
        return 5;
    }
    len = sizeof(struct sockaddr_un);
    errno = 0;
    ssize_t r = recvfrom(s, buf, sizeof(buf), 0, (struct sockaddr *)1, &len);
    if (r != -1 || errno != EFAULT) {
        printf("RECVFROM_WRITEBACK r=%zd errno=%d\n", r, errno);
        close(s);
        return 6;
    }
    len = sizeof(struct sockaddr_un);
    errno = 0;
    if (getsockname(s, (struct sockaddr *)1, &len) != -1 || errno != EFAULT) {
        printf("GETSOCKNAME_WRITEBACK errno=%d\n", errno);
        close(s);
        return 7;
    }
    close(s);
    int st = 0;
    waitpid(p, &st, 0);
    unlink(srvp);
    unlink(clip);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("WRITEBACK_CHILD status=0x%x\n", st);
        return 8;
    }
    return 0;
}

static volatile int g_unshare_go;
static volatile int g_unshare_b_valid;

static void *unshare_peer_thread(void *arg)
{
    int fd = *(int *)arg;
    while (!g_unshare_go) sched_yield();
    errno = 0;
    int r = fcntl(fd, F_GETFD);
    g_unshare_b_valid = (r >= 0);
    return NULL;
}

static int fn_close_range_unshare(void)
{
    int p[2];
    if (pipe(p) != 0) return 1;
    g_unshare_go = 0;
    g_unshare_b_valid = 0;
    pthread_t t;
    if (pthread_create(&t, NULL, unshare_peer_thread, &p[0]) != 0) return 2;
    usleep(10000);
    if (syscall(__NR_close_range, 3U, ~0U,
                CLOSE_RANGE_UNSHARE) != 0) return 3;
    g_unshare_go = 1;
    pthread_join(t, NULL);
    errno = 0;
    int own = fcntl(p[0], F_GETFD);
    if (own != -1 || errno != EBADF) {
        printf("UNSHARE_OWN_FD_STILL_OPEN\n");
        return 4;
    }
    if (!g_unshare_b_valid) {
        printf("UNSHARE_PEER_FD_CLOSED (no kernel UNSHARE side effect)\n");
        return 5;
    }
    close(p[0]);
    close(p[1]);

    // A range covering only an internal fd (root dir fd starts at 900) must
    // still trigger the kernel's files_struct unshare side effect.
    int q[2];
    if (pipe(q) != 0) return 8;
    g_unshare_go = 0;
    g_unshare_b_valid = 0;
    if (pthread_create(&t, NULL, unshare_peer_thread, &q[0]) != 0) return 9;
    usleep(10000);
    long ur = syscall(__NR_close_range, 900U, 900U, CLOSE_RANGE_UNSHARE);
    if (ur != 0) {
        printf("UNSHARE_INTERNAL_ONLY_RET=%ld errno=%d\n", ur, errno);
        return 10;
    }
    // If the kernel unshared the fd table above, closing q[0] in this thread
    // must not affect the peer thread's copy.
    close(q[0]);
    g_unshare_go = 1;
    pthread_join(t, NULL);
    close(q[1]);
    if (!g_unshare_b_valid) {
        printf("UNSHARE_INTERNAL_ONLY_PEER_FD_CLOSED\n");
        return 11;
    }
    int fd = (int)syscall(__NR_openat, AT_FDCWD, "/etc/debian_version",
                          O_RDONLY | O_CLOEXEC, 0);
    if (fd < 0) return 6;
    close(fd);
    errno = 0;
    if (syscall(__NR_close_range, 3U, 10U, 0x40000000U) != -1 ||
        errno != EINVAL) return 7;
    return 0;
}

static int fn_empty_path_pipe_socket(void)
{
    int p[2];
    if (pipe(p) != 0) return 1;
    struct stat st;
    memset(&st, 0, sizeof(st));
    if (syscall(SYS_newfstatat, p[0], "", &st, AT_EMPTY_PATH) != 0 ||
        !S_ISFIFO(st.st_mode)) {
        printf("FSTATAT_PIPE_FAIL errno=%d\n", errno);
        return 2;
    }
    int sv[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) != 0) return 3;
    memset(&st, 0, sizeof(st));
    if (syscall(SYS_newfstatat, sv[0], "", &st, AT_EMPTY_PATH) != 0 ||
        !S_ISSOCK(st.st_mode)) {
        printf("FSTATAT_SOCKET_FAIL errno=%d\n", errno);
        return 4;
    }
    struct {
        uint32_t mask;
        uint32_t blksize;
        uint64_t attributes;
        uint32_t nlink;
        uint32_t uid;
        uint32_t gid;
        uint16_t mode;
        uint16_t spare0;
        uint64_t ino;
        uint64_t size;
        uint64_t blocks;
        uint64_t attrmask;
        uint32_t spare2[4];
        int64_t atime_sec;
        uint32_t atime_nsec;
        int32_t spare3;
        int64_t btime_sec;
        uint32_t btime_nsec;
        uint32_t spare4;
        int64_t ctime_sec;
        uint32_t ctime_nsec;
        uint32_t spare5;
        int64_t mtime_sec;
        uint32_t mtime_nsec;
        uint32_t spare6;
        uint32_t rdev_major;
        uint32_t rdev_minor;
        uint32_t dev_major;
        uint32_t dev_minor;
        uint64_t mnt_id;
        uint32_t dio_mem_align;
        uint32_t dio_offset_align;
        uint64_t spare7[12];
    } stx;
    memset(&stx, 0, sizeof(stx));
    if (syscall(__NR_statx, sv[0], "", AT_EMPTY_PATH, STATX_TYPE, &stx) != 0 ||
        (stx.mode & S_IFMT) != S_IFSOCK) {
        printf("STATX_SOCKET_FAIL errno=%d\n", errno);
        return 5;
    }
    close(p[0]);
    close(p[1]);
    close(sv[0]);
    close(sv[1]);
    return 0;
}

/* ---------------- helper modes ------------------------------------------ */

static int helper_argc(int argc, char **argv)
{
    if (argc < 3) return 2;
    if (strcmp(argv[1], "argc") != 0) return 3;
    int want = atoi(argv[2]);
    if (argc != want) return 4;
    return 0;
}

static int helper_envcheck(void)
{
    extern char **environ;
    const char *v = getenv("ZR4_LAST");
    if (!v || strcmp(v, "OK") != 0) return 1;
    int n = 0;
    for (char **e = environ; e && *e; e++) {
        if (strncmp(*e, "ZR4_ENV_", 8) == 0) n++;
    }
    if (n < 250) return 2;
    return 0;
}

static int helper_inherit_fd(int fd, const char *want)
{
    char got[256];
    if (unix_getsockname_path(fd, got, sizeof(got)) != 0) return 1;
    if (strcmp(got, want) != 0) return 2;
    return 0;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc >= 2) {
        if (strcmp(argv[1], "argc") == 0) return helper_argc(argc, argv);
        if (strcmp(argv[1], "sig_after_exec") == 0)
            return helper_sig_after_exec();
        if (strcmp(argv[1], "shebang") == 0) {
            if (argc < 4) return 1;
            if (argc <= 130) return 2;
            if (atoi(argv[3]) != argc) {
                printf("SHEBANG_ARGC=%d want=%d\n", argc, atoi(argv[3]));
                return 3;
            }
            return 0;
        }
        if (strcmp(argv[1], "relok") == 0) return 0;
        if (strcmp(argv[1], "cloexec_check") == 0) {
            if (argc < 3) return 1;
            return helper_cloexec_check(atoi(argv[2]));
        }
        if (strcmp(argv[1], "inherit_fd") == 0) {
            if (argc < 4) return 1;
            return helper_inherit_fd(atoi(argv[2]), argv[3]);
        }
        if (strcmp(argv[1], "envcheck") == 0) return helper_envcheck();
        return 99;
    }

    run_case("sig_temp_masks", fn_sig_temp_masks);
    run_case("sigsuspend_exec_kills_thread", fn_sigsuspend_exec_kills_thread);
    run_case("exec_mask_cleared", fn_exec_mask_cleared);
    run_case("signal_bad_ptrs", fn_signal_bad_ptrs);
    run_case("unix_accept_close_crossproc", fn_unix_accept_close_crossproc);
    run_case("unix_dup_close_range_exec", fn_unix_dup_close_range_exec);
    run_case("unix_cap_300_sockets", fn_unix_cap_300_sockets);
    run_case("unix_recvmmsg_peer", fn_unix_recvmmsg_peer);
    run_case("unix_sendmmsg_vlen1025_sentinel", fn_unix_sendmmsg_host_sentinel);
    run_case("unix_bind_root_dotdot", fn_unix_bind_root_dotdot);
    run_case("exec_concurrent_stress", fn_exec_concurrent_stress);
    run_case("open_excl_symlink", fn_open_excl_symlink);
    run_case("exec_many_args_env_shebang", fn_exec_many_args_and_env);
    run_case("exec_relative_symlink_dotdot", fn_exec_relative_symlink_dotdot);
    run_case("cloexec_low_high_fds", fn_cloexec_low_high_fds);
    run_case("cloexec_raw_helper", fn_cloexec_raw_helper);
    run_case("guest_sigsys_virtual", fn_guest_sigsys_virtual);
    run_case("sigprocmask_validate_order", fn_sigprocmask_validate_order);
    run_case("unix_writeback_error", fn_unix_writeback_error);
    run_case("close_range_unshare", fn_close_range_unshare);
    run_case("empty_path_pipe_socket", fn_empty_path_pipe_socket);

    if (g_fail) {
        printf("ZD_SV_REVIEW4_REGRESS_FAIL fails=%d\n", g_fail);
        return 1;
    }
    printf("ZD_SV_REVIEW4_REGRESS_OK\n");
    return 0;
}