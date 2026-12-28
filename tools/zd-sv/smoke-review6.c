// 证道终端第一方原型 · zd_sv 第七轮限定复审回归（仅测试，不入生产）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 覆盖：P1-1 同线程信号重入 exec fail-closed；P1-C io_pgetevents 错误优先级；
//       P2-C kill_owner 全路径清零行为；P2-D accept 写回边角契约；
//       P2-E bind 正反向一致；P2-F sendmmsg 边角；P2-G argv/envp 上限。
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#ifndef __NR_execve
#if defined(__aarch64__)
#define __NR_execve 221
#else
#define __NR_execve 59
#endif
#endif
#ifndef __NR_sendmmsg
#define __NR_sendmmsg 307
#endif
#ifndef __NR_io_pgetevents
#if defined(__aarch64__)
#define __NR_io_pgetevents 292
#else
#define __NR_io_pgetevents 333
#endif
#endif

static int g_fail;

static int run_case(const char *name, int (*fn)(void))
{
    pid_t p = fork();
    if (p < 0) {
        printf("FAIL %s: fork errno=%d\n", name, errno);
        g_fail++;
        return 1;
    }
    if (p == 0) {
        alarm(120);
        int rc = fn();
        if (rc) {
            printf("CHILD_FAIL %s rc=%d\n", name, rc);
            fflush(stdout);
        }
        _exit(rc ? 1 : 0);
    }
    int st = 0;
    if (waitpid(p, &st, 0) < 0) {
        printf("FAIL %s: waitpid errno=%d\n", name, errno);
        g_fail++;
        return 1;
    }
    if (WIFEXITED(st) && WEXITSTATUS(st) == 0) {
        printf("PASS %s\n", name);
        return 0;
    }
    if (WIFSIGNALED(st)) {
        printf("FAIL %s: child signal=%d\n", name, WTERMSIG(st));
    } else {
        printf("FAIL %s: child exit=%d\n", name, WEXITSTATUS(st));
    }
    g_fail++;
    return 1;
}

static int wait_status_timeout(pid_t p, int *out_st, int timeout_ms)
{
    int waited = 0;
    for (;;) {
        int st = 0;
        pid_t w = waitpid(p, &st, WNOHANG);
        if (w == p) {
            if (out_st) *out_st = st;
            return 1;
        }
        if (w < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        if (waited >= timeout_ms) return 0;
        usleep(10 * 1000);
        waited += 10;
    }
}

/* ---------------- P1-1 nested signal handler reenters exec -------------- */

#define R6_FIFO_A "/tmp/zd_r6_exec_fifo_a"
#define R6_FIFO_B "/tmp/zd_r6_exec_fifo_b"

static volatile sig_atomic_t g_nested_done;
static volatile long g_nested_r;
static volatile int g_nested_errno;
static volatile int g_a_started;
static volatile int g_a_done;
static volatile int g_a_errno;
static volatile int g_b_started;
static volatile int g_b_done;
static volatile int g_b_errno;
static char *const g_outer_argv[] = {
    (char *)"OUTER_ARG_MARKER", (char *)"OUTER_ARG_SECOND", NULL
};
static char *const g_outer_envp[] = {
    (char *)"ZD_OUTER_ENV=outer_marker", NULL
};

static void nested_exec_handler(int sig)
{
    (void)sig;
    char *const nargv[] = { (char *)"/no/such/file", NULL };
    char *const nenvp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
    errno = 0;
    long r = syscall(__NR_execve, "/no/such/file", nargv, nenvp);
    int e = errno;
    g_nested_r = r;
    g_nested_errno = e;
    g_nested_done = 1;
}

static void *exec_a_thread(void *arg)
{
    (void)arg;
    g_a_started = 1;
    errno = 0;
    syscall(__NR_execve, R6_FIFO_A, g_outer_argv, g_outer_envp);
    g_a_errno = errno;
    g_a_done = 1;
    return NULL;
}

static void *exec_b_thread(void *arg)
{
    (void)arg;
    char *const bargv[] = {
        (char *)R6_FIFO_B, (char *)"B_ARG_MARKER", NULL
    };
    char *const benvp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
    g_b_started = 1;
    errno = 0;
    syscall(__NR_execve, R6_FIFO_B, bargv, benvp);
    g_b_errno = errno;
    g_b_done = 1;
    return NULL;
}

static int fifo_has_reader(const char *path)
{
    int fd = open(path, O_WRONLY | O_NONBLOCK);
    if (fd >= 0) {
        close(fd);
        return 1;
    }
    return 0;
}

static int fn_p1_1_nested_signal_exec_lock(void)
{
    unlink(R6_FIFO_A);
    unlink(R6_FIFO_B);
    // Owner-executable FIFOs so the WP-3 execute-permission check passes and
    // the exec path still blocks in open() until a writer appears (ESPIPE).
    if (mkfifo(R6_FIFO_A, 0700) != 0 || mkfifo(R6_FIFO_B, 0700) != 0) {
        printf("P1_1_MKFIFO_FAIL errno=%d\n", errno);
        return 1;
    }
    // Umask may strip execute bits; restore mode 0700 explicitly so the
    // WP-3 execute check passes before the blocking FIFO open.
    (void)chmod(R6_FIFO_A, 0700);
    (void)chmod(R6_FIFO_B, 0700);
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = nested_exec_handler;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = SA_RESTART;
    if (sigaction(SIGUSR1, &sa, NULL) != 0) {
        printf("P1_1_SIGACTION_FAIL errno=%d\n", errno);
        return 2;
    }
    sigset_t zero;
    sigemptyset(&zero);
    pthread_sigmask(SIG_SETMASK, &zero, NULL);

    g_nested_done = 0;
    g_nested_r = 0;
    g_nested_errno = 0;
    g_a_started = g_a_done = g_a_errno = 0;
    g_b_started = g_b_done = g_b_errno = 0;

    pthread_t ta, tb;
    if (pthread_create(&ta, NULL, exec_a_thread, NULL) != 0) return 3;
    for (int i = 0; i < 400 && !g_a_started; i++) usleep(1000);
    // Let A acquire the exec lock and block in open(FIFO_A) after copying args.
    usleep(150 * 1000);

    if (pthread_kill(ta, SIGUSR1) != 0) return 4;
    for (int i = 0; i < 500 && !g_nested_done; i++) usleep(1000);
    if (!g_nested_done) {
        printf("P1_1_NESTED_NOT_RUN a_done=%d a_errno=%d\n",
               g_a_done, g_a_errno);
        return 5;
    }
    int failed = 0;
    if (g_nested_r != -1 || g_nested_errno != EAGAIN) {
        printf("P1_1_NESTED_BAD r=%ld errno=%d want=EAGAIN\n",
               (long)g_nested_r, g_nested_errno);
        failed = 1;
    }
    if (g_a_done) {
        printf("P1_1_OUTER_UNBLOCKED_EARLY errno=%d\n", g_a_errno);
        failed = 1;
    }

    // B must not enter exec while A still holds the lock. If B had entered it
    // would block in open(FIFO_B), making FIFO_B briefly have a reader.
    if (pthread_create(&tb, NULL, exec_b_thread, NULL) != 0) return 6;
    for (int i = 0; i < 400 && !g_b_started; i++) usleep(1000);
    usleep(150 * 1000);
    if (fifo_has_reader(R6_FIFO_B)) {
        printf("P1_1_B_ENTERED_WHILE_A_HELD_LOCK\n");
        failed = 1;
    }

    // Release A by opening FIFO_A for writing. A's open succeeds, pread on the
    // FIFO fails ESPIPE, and only then may A release the lock.
    int wa = open(R6_FIFO_A, O_WRONLY | O_NONBLOCK);
    if (wa < 0) {
        printf("P1_1_FIFO_A_WRITER_OPEN_FAIL errno=%d\n", errno);
        failed = 1;
    }
    for (int i = 0; i < 500 && !g_a_done; i++) usleep(1000);
    if (!g_a_done) {
        printf("P1_1_A_DID_NOT_FINISH\n");
        failed = 1;
    }
    if (wa >= 0) close(wa);

    // After A releases, B should enter exec(FIFO_B) and block in open; make a
    // writer appear so B finishes with ESPIPE too.
    int wb = -1;
    for (int i = 0; i < 500; i++) {
        wb = open(R6_FIFO_B, O_WRONLY | O_NONBLOCK);
        if (wb >= 0) break;
        usleep(2000);
    }
    for (int i = 0; i < 500 && !g_b_done; i++) usleep(1000);
    if (wb >= 0) close(wb);
    if (!g_b_done) {
        printf("P1_1_B_DID_NOT_FINISH\n");
        failed = 1;
    } else if (g_b_errno != ESPIPE) {
        // FIFO exec must fail with ESPIPE once open succeeds.
        printf("P1_1_B_BAD_ERRNO=%d\n", g_b_errno);
        failed = 1;
    }

    pthread_join(ta, NULL);
    pthread_join(tb, NULL);
    if (strcmp(g_outer_argv[0], "OUTER_ARG_MARKER") != 0 ||
        strcmp(g_outer_argv[1], "OUTER_ARG_SECOND") != 0 ||
        strcmp(g_outer_envp[0], "ZD_OUTER_ENV=outer_marker") != 0) {
        printf("P1_1_OUTER_ARG_MUTATED\n");
        failed = 1;
    }
    unlink(R6_FIFO_A);
    unlink(R6_FIFO_B);
    if (!failed) {
        printf("P1_1_NESTED_EAGAIN_LOCK_HELD_AND_RELEASED_OK "
               "nested_errno=%d a_errno=%d b_errno=%d\n",
               g_nested_errno, g_a_errno, g_b_errno);
    }
    return failed ? 7 : 0;
}

/* ---------------- P1-C io_pgetevents error priority --------------------- */

struct r6_aio_usig {
    void *sigmask;
    size_t sigsetsize;
};

static int fn_p1c_io_pgetevents_priority(void)
{
    int failed = 0;
    unsigned long mask = 0;
    struct r6_aio_usig bad_size = { &mask, 4 };
    struct r6_aio_usig good = { &mask, sizeof(mask) };

    // Bad timeout pointer + bad sigsetsize: Linux validates/copies timeout
    // first -> EFAULT, not EINVAL.
    errno = 0;
    long r1 = syscall(__NR_io_pgetevents, 0UL, 0, 0, NULL, (void *)0x1UL,
                      &bad_size);
    int e1 = errno;
    if (r1 != -1 || e1 != EFAULT) {
        printf("P1C_PRIO_BAD_TIMEOUT_BAD_SIZE_BAD r=%ld errno=%d want=EFAULT\n",
               r1, e1);
        failed = 1;
    }
    // Bad timeout + bad usig wrapper pointer: timeout still first -> EFAULT.
    errno = 0;
    long r2 = syscall(__NR_io_pgetevents, 0UL, 0, 0, NULL, (void *)0x1UL,
                      (void *)0x1UL);
    int e2 = errno;
    if (r2 != -1 || e2 != EFAULT) {
        printf("P1C_PRIO_BAD_TIMEOUT_BAD_USIG_BAD r=%ld errno=%d want=EFAULT\n",
               r2, e2);
        failed = 1;
    }
    // Valid NULL timeout + bad sigsetsize still EINVAL.
    errno = 0;
    long r3 = syscall(__NR_io_pgetevents, 0UL, 0, 0, NULL, NULL, &bad_size);
    int e3 = errno;
    if (r3 != -1 || e3 != EINVAL) {
        printf("P1C_BAD_SIZE_BAD r=%ld errno=%d want=EINVAL\n", r3, e3);
        failed = 1;
    }
    // Valid NULL timeout + bad usig pointer still EFAULT.
    errno = 0;
    long r5 = syscall(__NR_io_pgetevents, 0UL, 0, 0, NULL, NULL,
                      (void *)0x1UL);
    int e5 = errno;
    if (r5 != -1 || e5 != EFAULT) {
        printf("P1C_BAD_USIG_BAD r=%ld errno=%d want=EFAULT\n", r5, e5);
        failed = 1;
    }
    if (!failed) printf("P1C_IO_PGETEVENTS_PRIORITY_OK\n");
    return failed ? 1 : 0;
}

/* ---------------- P2-C fork during kill window -------------------------- */

static volatile int g_forker_run = 1;

static void *fork_spammer(void *arg)
{
    int wfd = (int)(intptr_t)arg;
    while (g_forker_run) {
        pid_t p = fork();
        if (p == 0) {
            struct sigaction sa;
            memset(&sa, 0, sizeof(sa));
            sa.sa_handler = SIG_IGN;
            sigemptyset(&sa.sa_mask);
            sigaction(SIGSYS, &sa, NULL);
            char *const argv[] = {
                (char *)"/bin/sh", (char *)"-c",
                (char *)"kill -31 $$; echo K >&3; exit 0", NULL
            };
            char *const envp[] = {
                (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL
            };
            if (wfd != 3) dup2(wfd, 3);
            syscall(__NR_execve, "/bin/sh", argv, envp);
            _exit(91);
        }
        if (p > 0) waitpid(p, NULL, WNOHANG);
        usleep(1500);
    }
    return NULL;
}

static int fn_p2c_fork_kill_window(void)
{
    int pp[2];
    if (pipe(pp) != 0) return 1;
    pid_t o = fork();
    if (o < 0) return 2;
    if (o == 0) {
        close(pp[0]);
        // Keep write end open across execve so forked grandchildren can report.
        pthread_t th;
        if (pthread_create(&th, NULL, fork_spammer, (void *)(intptr_t)pp[1]) != 0)
            _exit(70);
        for (int i = 0; i < 12; i++) usleep(2000); // let fork loop get in-flight children
        char *const argv[] = { (char *)"/bin/true", NULL };
        char *const envp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
        syscall(__NR_execve, "/bin/true", argv, envp);
        _exit(71);
    }
    close(pp[1]);
    int st = 0;
    if (wait_status_timeout(o, &st, 8000) != 1 ||
        !WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("P2C_PARENT_EXEC_BAD st=0x%x\n", st);
        close(pp[0]);
        return 3;
    }
    int alive = 0;
    char buf[64];
    for (int i = 0; i < 300; i++) {
        ssize_t n = read(pp[0], buf, sizeof(buf));
        if (n > 0) {
            for (ssize_t j = 0; j < n; j++) if (buf[j] == 'K') alive++;
            continue;
        }
        if (n == 0) break;
        if (errno == EINTR) continue;
        if (errno == EAGAIN) { usleep(5000); continue; }
        break;
    }
    close(pp[0]);
    if (alive <= 0) {
        printf("P2C_NO_SURVIVING_CHILD\n");
        return 4;
    }
    printf("P2C_FORK_KILL_WINDOW_OK children=%d\n", alive);
    return 0;
}

/* ---------------- P2-D accept writeback edges --------------------------- */

static int connect_client(const char *path)
{
    int c = socket(AF_UNIX, SOCK_STREAM, 0);
    if (c < 0) return -1;
    struct sockaddr_un a;
    memset(&a, 0, sizeof(a));
    a.sun_family = AF_UNIX;
    strncpy(a.sun_path, path, sizeof(a.sun_path) - 1);
    socklen_t al = (socklen_t)(offsetof(struct sockaddr_un, sun_path) +
                               strlen(path) + 1);
    if (connect(c, (struct sockaddr *)&a, al) != 0) {
        close(c);
        return -1;
    }
    return c;
}

static int stream_works(int srv_conn, int cli)
{
    char c = 'Q', got = 0;
    if (send(cli, &c, 1, 0) != 1) return 0;
    if (recv(srv_conn, &got, 1, 0) != 1 || got != 'Q') return 0;
    return 1;
}

static int fn_p2d_accept_writeback_edges(void)
{
    const char *path = "/tmp/zd_r6_accept.sock";
    unlink(path);
    int srv = socket(AF_UNIX, SOCK_STREAM, 0);
    if (srv < 0) return 1;
    struct sockaddr_un sa;
    memset(&sa, 0, sizeof(sa));
    sa.sun_family = AF_UNIX;
    strncpy(sa.sun_path, path, sizeof(sa.sun_path) - 1);
    socklen_t sal = (socklen_t)(offsetof(struct sockaddr_un, sun_path) +
                                strlen(path) + 1);
    if (bind(srv, (struct sockaddr *)&sa, sal) != 0 || listen(srv, 8) != 0) {
        close(srv);
        return 2;
    }
    int failed = 0;

    // (1) Bad addrlen pointer before accept -> EFAULT; pending client remains
    // in backlog for a subsequent valid accept.
    int c0 = connect_client(path);
    if (c0 < 0) return 3;
    char abuf[sizeof(struct sockaddr_un)];
    memset(abuf, 0, sizeof(abuf));
    errno = 0;
    int a0 = accept(srv, (struct sockaddr *)abuf, (socklen_t *)0x1UL);
    int e0 = errno;
    if (a0 != -1 || e0 != EFAULT) {
        printf("P2D_BAD_ADDRLEN_PTR_BAD r=%d errno=%d\n", a0, e0);
        failed = 1;
    }
    socklen_t al = (socklen_t)sizeof(abuf);
    int a0b = accept(srv, (struct sockaddr *)abuf, &al);
    if (a0b < 0) {
        printf("P2D_BACKLOG_LOST_BAD r=%d errno=%d\n", a0b, errno);
        failed = 1;
    } else {
        if (!stream_works(a0b, c0)) {
            printf("P2D_BACKLOG_FD_UNUSABLE\n");
            failed = 1;
        }
        close(a0b);
    }
    close(c0);

    // (2) Unmapped addr buffer after accept succeeds: current contract keeps
    // accepted fd and returns success (unlike native Linux EFAULT).
    int c1 = connect_client(path);
    if (c1 < 0) return 4;
    al = (socklen_t)sizeof(struct sockaddr_un);
    errno = 0;
    int a1 = accept(srv, (struct sockaddr *)0x1UL, &al);
    int e1 = errno;
    if (a1 < 0) {
        printf("P2D_UNMAPPED_ADDR_BAD r=%d errno=%d\n", a1, e1);
        failed = 1;
    } else {
        if (!stream_works(a1, c1)) {
            printf("P2D_UNMAPPED_ADDR_FD_UNUSABLE\n");
            failed = 1;
        }
        close(a1);
    }
    close(c1);

    // (3) Read-only addrlen after accept succeeds: keep accepted fd, return
    // success (writeback to ro addrlen fails and is ignored).
    int c2 = connect_client(path);
    if (c2 < 0) return 5;
    size_t ps = 4096;
    void *ro_page = mmap(NULL, ps, PROT_READ | PROT_WRITE,
                         MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (ro_page == MAP_FAILED) return 6;
    socklen_t *ro_alen = (socklen_t *)ro_page;
    *ro_alen = (socklen_t)sizeof(struct sockaddr_un);
    if (mprotect(ro_page, ps, PROT_READ) != 0) return 7;
    memset(abuf, 0, sizeof(abuf));
    errno = 0;
    int a2 = accept(srv, (struct sockaddr *)abuf, ro_alen);
    int e2 = errno;
    if (a2 < 0) {
        printf("P2D_RO_ADDRLEN_BAD r=%d errno=%d\n", a2, e2);
        failed = 1;
    } else {
        if (!stream_works(a2, c2)) {
            printf("P2D_RO_ADDRLEN_FD_UNUSABLE\n");
            failed = 1;
        }
        close(a2);
    }
    close(c2);
    munmap(ro_page, ps);
    close(srv);
    unlink(path);
    if (!failed) printf("P2D_ACCEPT_WRITEBACK_EDGES_OK\n");
    return failed ? 8 : 0;
}

/* ---------------- P2-E forward/reverse bind consistency ----------------- */

static int fn_p2e_bind_roundtrip(void)
{
    const char *path = "/dev/shm/zd_r6_bound.sock";
    unlink(path);
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s < 0) return 1;
    struct sockaddr_un a;
    memset(&a, 0, sizeof(a));
    a.sun_family = AF_UNIX;
    strncpy(a.sun_path, path, sizeof(a.sun_path) - 1);
    socklen_t al = (socklen_t)(offsetof(struct sockaddr_un, sun_path) +
                               strlen(path) + 1);
    if (bind(s, (struct sockaddr *)&a, al) != 0) {
        printf("P2E_BIND_FAIL errno=%d\n", errno);
        close(s);
        return 2;
    }
    char got[sizeof(struct sockaddr_un)];
    socklen_t gl = (socklen_t)sizeof(got);
    if (getsockname(s, (struct sockaddr *)got, &gl) != 0) {
        printf("P2E_GETSOCKNAME_FAIL errno=%d\n", errno);
        close(s);
        unlink(path);
        return 3;
    }
    struct sockaddr_un *g = (struct sockaddr_un *)got;
    if (g->sun_family != AF_UNIX || strncmp(g->sun_path, path, strlen(path)) != 0 ||
        g->sun_path[strlen(path)] != 0) {
        printf("P2E_ROUNDTRIP_MISMATCH got=%.*s\n",
               (int)strnlen(g->sun_path, sizeof(g->sun_path)), g->sun_path);
        close(s);
        unlink(path);
        return 4;
    }
    close(s);
    unlink(path);
    printf("P2E_BIND_ROUNDTRIP_OK\n");
    return 0;
}

/* ---------------- P2-E bind peer address rewriting ---------------------- */

static int bind_sock(struct sockaddr_un *sa, const char *path)
{
    memset(sa, 0, sizeof(*sa));
    sa->sun_family = AF_UNIX;
    if (strlen(path) >= sizeof(sa->sun_path)) return -1;
    strncpy(sa->sun_path, path, sizeof(sa->sun_path) - 1);
    return 0;
}

static socklen_t bind_sock_len(const char *path)
{
    return (socklen_t)(offsetof(struct sockaddr_un, sun_path) +
                       strlen(path) + 1);
}

static int peer_is_guest_path(const struct sockaddr_un *sa, socklen_t len,
                              const char *want)
{
    if (!sa || len <= offsetof(struct sockaddr_un, sun_path)) return 0;
    if (sa->sun_family != AF_UNIX) return 0;
    if (strncmp(sa->sun_path, want, strlen(want)) != 0) return 0;
    if (sa->sun_path[strlen(want)] != '\0') return 0;
    if (strstr(sa->sun_path, "rootfs") != NULL) return 0;
    if (strstr(sa->sun_path, "/data/") != NULL) return 0;
    return 1;
}

static int fn_p2e_bind_peer_rewrite(void)
{
    char srv_dg[64], cli_dg[64], srv_st[64], cli_st[64];
    snprintf(srv_dg, sizeof(srv_dg), "/dev/shm/ds%d", (int)getpid());
    snprintf(cli_dg, sizeof(cli_dg), "/dev/shm/dc%d", (int)getpid());
    snprintf(srv_st, sizeof(srv_st), "/dev/shm/ss%d", (int)getpid());
    snprintf(cli_st, sizeof(cli_st), "/dev/shm/sc%d", (int)getpid());
    unlink(srv_dg);
    unlink(cli_dg);
    unlink(srv_st);
    unlink(cli_st);
    int failed = 0;

    // DGRAM: recvfrom / recvmsg must return the guest /dev/shm path, never the
    // host rootfs/run/zd-shm prefix.
    int srv = socket(AF_UNIX, SOCK_DGRAM, 0);
    int cli = socket(AF_UNIX, SOCK_DGRAM, 0);
    if (srv < 0 || cli < 0) {
        if (srv >= 0) close(srv);
        if (cli >= 0) close(cli);
        return 1;
    }
    struct sockaddr_un sa_srv, sa_cli, peer;
    if (bind_sock(&sa_srv, srv_dg) != 0 || bind_sock(&sa_cli, cli_dg) != 0 ||
        bind(srv, (struct sockaddr *)&sa_srv, bind_sock_len(srv_dg)) != 0 ||
        bind(cli, (struct sockaddr *)&sa_cli, bind_sock_len(cli_dg)) != 0) {
        printf("P2E_PEER_DG_BIND_FAIL errno=%d\n", errno);
        close(srv); close(cli);
        unlink(srv_dg); unlink(cli_dg);
        return 2;
    }
    if (sendto(cli, "F", 1, 0, (struct sockaddr *)&sa_srv,
               bind_sock_len(srv_dg)) != 1) {
        printf("P2E_PEER_DG_SEND_FAIL errno=%d\n", errno);
        failed = 1;
    } else {
        char buf[16];
        memset(&peer, 0, sizeof(peer));
        socklen_t pl = (socklen_t)sizeof(peer);
        ssize_t n = recvfrom(srv, buf, sizeof(buf), 0,
                             (struct sockaddr *)&peer, &pl);
        if (n != 1 || buf[0] != 'F' ||
            !peer_is_guest_path(&peer, pl, cli_dg)) {
            printf("P2E_PEER_RECVFROM_BAD n=%zd peer=%.*s want=%s\n",
                   n, (int)strnlen(peer.sun_path, sizeof(peer.sun_path)),
                   peer.sun_path, cli_dg);
            failed = 1;
        }
    }
    if (!failed) {
        if (sendto(cli, "M", 1, 0, (struct sockaddr *)&sa_srv,
                   bind_sock_len(srv_dg)) != 1) {
            printf("P2E_PEER_DG_SEND2_FAIL errno=%d\n", errno);
            failed = 1;
        } else {
            char buf[16];
            struct iovec iov = { .iov_base = buf, .iov_len = sizeof(buf) };
            memset(&peer, 0, sizeof(peer));
            struct msghdr mh;
            memset(&mh, 0, sizeof(mh));
            mh.msg_name = &peer;
            mh.msg_namelen = (socklen_t)sizeof(peer);
            mh.msg_iov = &iov;
            mh.msg_iovlen = 1;
            ssize_t n = recvmsg(srv, &mh, 0);
            if (n != 1 || buf[0] != 'M' ||
                !peer_is_guest_path(&peer, mh.msg_namelen, cli_dg)) {
                printf("P2E_PEER_RECVMSG_BAD n=%zd peer=%.*s want=%s\n",
                       n, (int)strnlen(peer.sun_path, sizeof(peer.sun_path)),
                       peer.sun_path, cli_dg);
                failed = 1;
            }
        }
    }
    close(srv);
    close(cli);
    unlink(srv_dg);
    unlink(cli_dg);

    // STREAM: accept() must return the client's guest /dev/shm path and the
    // accepted fd must stay usable.
    srv = socket(AF_UNIX, SOCK_STREAM, 0);
    if (srv < 0) return 3;
    if (bind_sock(&sa_srv, srv_st) != 0 ||
        bind(srv, (struct sockaddr *)&sa_srv, bind_sock_len(srv_st)) != 0 ||
        listen(srv, 4) != 0) {
        printf("P2E_PEER_ST_LISTEN_FAIL errno=%d\n", errno);
        close(srv); unlink(srv_st);
        return 4;
    }
    cli = socket(AF_UNIX, SOCK_STREAM, 0);
    if (cli < 0) {
        close(srv); unlink(srv_st);
        return 5;
    }
    if (bind_sock(&sa_cli, cli_st) != 0 ||
        bind(cli, (struct sockaddr *)&sa_cli, bind_sock_len(cli_st)) != 0 ||
        connect(cli, (struct sockaddr *)&sa_srv, bind_sock_len(srv_st)) != 0) {
        printf("P2E_PEER_ST_CONNECT_FAIL errno=%d\n", errno);
        close(cli); close(srv); unlink(srv_st); unlink(cli_st);
        return 6;
    }
    memset(&peer, 0, sizeof(peer));
    socklen_t pl = (socklen_t)sizeof(peer);
    int acc = accept(srv, (struct sockaddr *)&peer, &pl);
    if (acc < 0) {
        printf("P2E_PEER_ACCEPT_FAIL errno=%d\n", errno);
        failed = 1;
    } else {
        if (!peer_is_guest_path(&peer, pl, cli_st)) {
            printf("P2E_PEER_ACCEPT_BAD peer=%.*s want=%s\n",
                   (int)strnlen(peer.sun_path, sizeof(peer.sun_path)),
                   peer.sun_path, cli_st);
            failed = 1;
        }
        if (!stream_works(acc, cli)) {
            printf("P2E_PEER_ACCEPT_STREAM_UNUSABLE\n");
            failed = 1;
        }
        close(acc);
    }
    close(cli);
    close(srv);
    unlink(srv_st);
    unlink(cli_st);
    if (!failed) printf("P2E_BIND_PEER_OK\n");
    return failed ? 7 : 0;
}

/* ---------------- P2-F sendmmsg edge ordering --------------------------- */

static int fn_p2f_sendmmsg_edges(void)
{
    int failed = 0;
    int sv[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) != 0) return 1;

    // Valid socket + NULL mvec + vlen=0 -> 0 (mvec never dereferenced).
    errno = 0;
    long r0 = syscall(__NR_sendmmsg, sv[0], (void *)NULL, 0, 0);
    int e0 = errno;
    if (r0 != 0) {
        printf("P2F_NULL_MVEC_VLEN0_BAD r=%ld errno=%d\n", r0, e0);
        failed = 1;
    }
    // Regular file + bad mvec -> ENOTSOCK (socket lookup precedes mvec read).
    const char *rf = "/tmp/zd_r6_regfile";
    unlink(rf);
    int fd = open(rf, O_CREAT | O_RDWR | O_TRUNC, 0600);
    if (fd < 0) return 2;
    errno = 0;
    long r1 = syscall(__NR_sendmmsg, fd, (void *)0x1UL, 1, 0);
    int e1 = errno;
    if (r1 != -1 || e1 != ENOTSOCK) {
        printf("P2F_REGFILE_BAD_MVEC_BAD r=%ld errno=%d want=ENOTSOCK\n", r1, e1);
        failed = 1;
    }
    // Regular file + vlen=0 still ENOTSOCK (fd/socket lookup wins).
    errno = 0;
    long r2 = syscall(__NR_sendmmsg, fd, NULL, 0, 0);
    int e2 = errno;
    if (r2 != -1 || e2 != ENOTSOCK) {
        printf("P2F_REGFILE_VLEN0_BAD r=%ld errno=%d want=ENOTSOCK\n", r2, e2);
        failed = 1;
    }
    close(fd);
    unlink(rf);
    close(sv[0]);
    close(sv[1]);
    if (!failed) printf("P2F_SENDMMSG_EDGES_OK\n");
    return failed ? 3 : 0;
}

/* ---------------- P2-G argv/envp exact limit + shebang ------------------ */

static int exec_many_items(int count, int as_env, int shebang,
                           int expect_e2big)
{
    pid_t p = fork();
    if (p < 0) return 1;
    if (p == 0) {
        static const char *script = "/tmp/zd_r6_shebang";
        const char *target = shebang ? script : "/bin/true";
        char **vec = (char **)calloc((size_t)count + 1, sizeof(char *));
        if (!vec) _exit(90);
        if (as_env) {
            static char envitem[] = "A=1";
            for (int i = 0; i < count; i++) vec[i] = envitem;
            vec[count] = NULL;
            char *const argv[] = { (char *)target, NULL };
            syscall(__NR_execve, target, argv, vec);
        } else {
            vec[0] = (char *)target;
            static char argitem[] = "x";
            for (int i = 1; i < count; i++) vec[i] = argitem;
            vec[count] = NULL;
            char *const envp[] = {
                (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL
            };
            syscall(__NR_execve, target, vec, envp);
        }
        int e = errno;
        _exit(e);
    }
    int st = 0;
    if (wait_status_timeout(p, &st, 20000) != 1) {
        kill(p, SIGKILL);
        waitpid(p, &st, 0);
        printf("P2G_TIMEOUT count=%d env=%d shebang=%d\n", count, as_env, shebang);
        return 2;
    }
    if (!WIFEXITED(st)) {
        printf("P2G_SIGNALED count=%d env=%d shebang=%d st=0x%x\n", count,
               as_env, shebang, st);
        return 3;
    }
    int code = WEXITSTATUS(st);
    if (expect_e2big) {
        if (code != E2BIG) {
            printf("P2G_EXPECT_E2BIG_GOT count=%d env=%d shebang=%d exit=%d\n",
                   count, as_env, shebang, code);
            return 4;
        }
    } else if (code != 0) {
        printf("P2G_EXPECT_OK_GOT count=%d env=%d shebang=%d exit=%d\n",
               count, as_env, shebang, code);
        return 5;
    }
    return 0;
}

static int fn_p2g_argv_envp_limits(void)
{
    int failed = 0;
    const char *script = "/tmp/zd_r6_shebang";
    unlink(script);
    int fd = open(script, O_CREAT | O_WRONLY | O_TRUNC, 0755);
    if (fd < 0) return 1;
    const char body[] = "#!/bin/true\n";
    if (write(fd, body, sizeof(body) - 1) != (ssize_t)(sizeof(body) - 1)) {
        close(fd);
        return 2;
    }
    close(fd);

    // Direct argv/envp exact logical limit is 16382 items (16383 -> E2BIG).
    if (exec_many_items(16382, 0, 0, 0) != 0) failed = 1;
    if (exec_many_items(16383, 0, 0, 1) != 0) failed = 1;
    if (exec_many_items(16382, 1, 0, 0) != 0) failed = 1;
    if (exec_many_items(16383, 1, 0, 1) != 0) failed = 1;
    // Shebang prefix consumes interp + script path (2 slots without opt), so
    // original argc max 16381; 16382 -> E2BIG.
    if (exec_many_items(16381, 0, 1, 0) != 0) failed = 1;
    if (exec_many_items(16382, 0, 1, 1) != 0) failed = 1;
    unlink(script);
    if (!failed) {
        printf("P2G_ARGV_ENVP_LIMITS_OK direct=16382/16383 "
               "shebang=16381/16382\n");
    }
    return failed ? 3 : 0;
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    run_case("p1_1_nested_signal_exec_lock",
             fn_p1_1_nested_signal_exec_lock);
    run_case("p1c_io_pgetevents_priority",
             fn_p1c_io_pgetevents_priority);
    run_case("p2c_fork_kill_window", fn_p2c_fork_kill_window);
    run_case("p2d_accept_writeback_edges", fn_p2d_accept_writeback_edges);
    run_case("p2e_bind_roundtrip", fn_p2e_bind_roundtrip);
    run_case("p2e_bind_peer_rewrite", fn_p2e_bind_peer_rewrite);
    run_case("p2f_sendmmsg_edges", fn_p2f_sendmmsg_edges);
    run_case("p2g_argv_envp_limits", fn_p2g_argv_envp_limits);

    if (g_fail) {
        printf("ZD_SV_REVIEW6_REGRESS_FAIL fails=%d\n", g_fail);
        return 1;
    }
    printf("ZD_SV_REVIEW6_REGRESS_OK\n");
    return 0;
}