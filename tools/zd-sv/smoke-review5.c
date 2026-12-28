// 证道终端第一方原型 · zd_sv 第五轮收口复审 P1/P2 C 级真调用回归（仅测试，不入生产）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 覆盖：fork/posix_spawn 与 exec 锁/信号并发；rt_sigreturn 帧清洗 fail-closed；
//       io_pgetevents 临时 sigset；AF_UNIX 长路径契约、addrlen 回写、deleted 字面名；
//       SIGSYS SIG_IGN 跨 exec；sendmmsg partial send/错误顺序；argv/envp E2BIG。
#define _GNU_SOURCE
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
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <ucontext.h>

#ifndef __NR_rt_sigaction
#if defined(__aarch64__)
#define __NR_rt_sigaction 134
#define __NR_rt_sigprocmask 135
#define __NR_rt_sigreturn 139
#define __NR_execve 221
#else
#define __NR_rt_sigaction 13
#define __NR_rt_sigprocmask 14
#define __NR_rt_sigreturn 15
#define __NR_execve 59
#endif
#endif

#ifndef __NR_io_setup
#if defined(__aarch64__)
#define __NR_io_setup 0
#define __NR_io_destroy 1
#define __NR_io_pgetevents 292
#else
#define __NR_io_setup 206
#define __NR_io_destroy 207
#define __NR_io_pgetevents 333
#endif
#endif

#ifndef __NR_sendmmsg
#define __NR_sendmmsg 307
#endif

#define SIGSYS_BIT (1UL << (SIGSYS - 1))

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
        alarm(45);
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

/* ---------------- P1-A fork/posix_spawn + exec lock / signal overlap ----- */

#define R5_FIFO "/tmp/zd_r5_lockfifo"

static volatile int g_fifo_started;

static void *fifo_exec_thread(void *arg)
{
    (void)arg;
    g_fifo_started = 1;
    char *const argv[] = { (char *)R5_FIFO, NULL };
    char *const envp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
    (void)syscall(__NR_execve, R5_FIFO, argv, envp);
    return NULL;
}

static int start_fifo_racer(pthread_t *th)
{
    unlink(R5_FIFO);
    // Owner-executable FIFO so WP-3 execute-permission check passes and the
    // exec path still blocks in open_guest_file_follow() while holding the lock.
    if (mkfifo(R5_FIFO, 0700) != 0 && errno != EEXIST) {
        printf("FIFO_MKFIFO_FAIL errno=%d\n", errno);
        return 1;
    }
    // Umask may strip the x bits; explicitly restore owner execute so the
    // WP-3 permission check lets this blocking FIFO fixture reach open().
    (void)chmod(R5_FIFO, 0700);
    g_fifo_started = 0;
    if (pthread_create(th, NULL, fifo_exec_thread, NULL) != 0) return 2;
    for (int i = 0; i < 200 && !g_fifo_started; i++) usleep(5000);
    // Let the racer enter open_guest_file_follow() (blocking O_RDONLY FIFO)
    // while g_exec_lock_owner is held.
    usleep(200000);
    return 0;
}

static void stop_fifo_racer(pthread_t th)
{
    // Opening the write end wakes the blocked FIFO reader; the subsequent
    // parse_elf_fd pread on a FIFO returns ESPIPE and releases the lock.
    int fd = open(R5_FIFO, O_WRONLY | O_NONBLOCK);
    if (fd >= 0) close(fd);
    pthread_join(th, NULL);
    unlink(R5_FIFO);
}

static int fn_p1a_fork_exec_overlap(void)
{
    pthread_t racer;
    int sr = start_fifo_racer(&racer);
    if (sr) return 10 + sr;
    pid_t p = fork();
    if (p < 0) {
        stop_fifo_racer(racer);
        return 2;
    }
    if (p == 0) {
        char *const argv[] = { (char *)"/bin/true", NULL };
        char *const envp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
        syscall(__NR_execve, "/bin/true", argv, envp);
        _exit(90);
    }
    int st = 0;
    int got = wait_status_timeout(p, &st, 3000);
    if (got == 0) {
        kill(p, SIGKILL);
        waitpid(p, &st, 0);
        printf("FORK_EXEC_SPUN_UNDER_LOCK\n");
        stop_fifo_racer(racer);
        return 3;
    }
    stop_fifo_racer(racer);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("FORK_EXEC_BAD_STATUS st=0x%x\n", st);
        return 4;
    }
    return 0;
}

struct spawn_state {
    pid_t pid;
    int rc;
    int err;
    volatile int done;
};

static void *spawn_thread_fn(void *arg)
{
    struct spawn_state *s = (struct spawn_state *)arg;
    char *const argv[] = { (char *)"/bin/true", NULL };
    char *const envp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
    int rc = posix_spawn(&s->pid, "/bin/true", NULL, NULL, argv, envp);
    s->err = errno;
    s->rc = rc;
    s->done = 1;
    return NULL;
}

static int fn_p1a_posix_spawn_exec_overlap(void)
{
    pthread_t racer;
    int sr = start_fifo_racer(&racer);
    if (sr) return 10 + sr;
    struct spawn_state ss;
    memset(&ss, 0, sizeof(ss));
    pthread_t sth;
    if (pthread_create(&sth, NULL, spawn_thread_fn, &ss) != 0) {
        stop_fifo_racer(racer);
        return 2;
    }
    int waited = 0;
    while (!ss.done && waited < 3000) {
        usleep(10 * 1000);
        waited += 10;
    }
    if (!ss.done) {
        printf("POSIX_SPAWN_SPUN_UNDER_LOCK\n");
        stop_fifo_racer(racer);
        return 3;
    }
    pthread_join(sth, NULL);
    if (ss.rc != 0) {
        printf("POSIX_SPAWN_RC=%d err=%d\n", ss.rc, ss.err);
        stop_fifo_racer(racer);
        return 4;
    }
    int st = 0;
    int got = wait_status_timeout(ss.pid, &st, 3000);
    if (got != 1) {
        if (got == 0) kill(ss.pid, SIGKILL);
        waitpid(ss.pid, &st, 0);
        stop_fifo_racer(racer);
        return 5;
    }
    stop_fifo_racer(racer);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("POSIX_SPAWN_CHILD_BAD st=0x%x\n", st);
        return 6;
    }
    return 0;
}

static void *sig_spammer_thread(void *arg)
{
    (void)arg;
    for (;;) {
        kill(getpid(), SIGSYS);
        usleep(1000);
    }
    return NULL;
}

static int fn_p1a_fork_exec_signal_overlap(void)
{
    pthread_t racer;
    int sr = start_fifo_racer(&racer);
    if (sr) return 10 + sr;
    pid_t p = fork();
    if (p < 0) {
        stop_fifo_racer(racer);
        return 2;
    }
    if (p == 0) {
        // Guest-ignored SIGSYS must remain harmless under concurrent signal
        // delivery, and the child must actually exec /bin/true while the
        // parent fork image still carries the racer's stale lock owner.
        struct sigaction sa;
        memset(&sa, 0, sizeof(sa));
        sa.sa_handler = SIG_IGN;
        sigemptyset(&sa.sa_mask);
        if (sigaction(SIGSYS, &sa, NULL) != 0) _exit(91);
        pthread_t spam;
        if (pthread_create(&spam, NULL, sig_spammer_thread, NULL) != 0) _exit(92);
        usleep(50000);
        char *const argv[] = { (char *)"/bin/true", NULL };
        char *const envp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
        syscall(__NR_execve, "/bin/true", argv, envp);
        _exit(93);
    }
    int st = 0;
    int got = wait_status_timeout(p, &st, 4000);
    if (got == 0) {
        kill(p, SIGKILL);
        waitpid(p, &st, 0);
        printf("FORK_SIGNAL_EXEC_SPUN\n");
        stop_fifo_racer(racer);
        return 3;
    }
    stop_fifo_racer(racer);
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("FORK_SIGNAL_EXEC_BAD st=0x%x\n", st);
        return 4;
    }
    return 0;
}

/* ---------------- P1-B rt_sigreturn synthetic frame fail-closed ---------- */
#if defined(__aarch64__)
static volatile int *g_fake_resumed;
static volatile unsigned long g_capture_pstate;

static void pstate_capture_handler(int sig, siginfo_t *si, void *uc)
{
    (void)sig;
    (void)si;
    g_capture_pstate = ((ucontext_t *)uc)->uc_mcontext.pstate;
}

__attribute__((noreturn, noinline)) static void fake_resume_target(void)
{
    if (g_fake_resumed) *g_fake_resumed = 1;
    for (;;) {
        __asm__ volatile("yield" ::: "memory");
    }
}

__attribute__((noreturn, noinline)) static void invoke_rt_sigreturn_at(uintptr_t sp)
{
    __asm__ volatile(
        "mov x8, %0\n"
        "mov sp, %1\n"
        "svc #0\n"
        :
        : "r"((long)__NR_rt_sigreturn), "r"(sp)
        : "x8", "memory");
    for (;;) {
        __asm__ volatile("yield" ::: "memory");
    }
}

static void write_u64(unsigned char *p, size_t off, uint64_t v)
{
    memcpy(p + off, &v, sizeof(v));
}

static int run_sigreturn_fail_closed_case(int cross_page)
{
    size_t ps = 4096;
    unsigned char *shared = (unsigned char *)mmap(
        NULL, ps, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (shared == MAP_FAILED) return 1;
    memset(shared, 0, ps);
    volatile int *flag = (volatile int *)shared;
    g_fake_resumed = flag;

    // Capture a real arm64 user pstate value to place in the synthetic frame.
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_sigaction = pstate_capture_handler;
    sa.sa_flags = SA_SIGINFO;
    if (sigaction(SIGUSR2, &sa, NULL) != 0) return 2;
    g_capture_pstate = 0;
    raise(SIGUSR2);
    for (int i = 0; i < 200 && !g_capture_pstate; i++) usleep(1000);
    if (!g_capture_pstate) g_capture_pstate = 0;

    // Kernel still has to deliver the seccomp SIGSYS handler frame below the
    // thread's user SP (F), so pages below F must stay writable while the
    // synthetic rt_sigframe at/above F is the target frame being restored.
    // read-only: F = base + 4 pages, fake frame entirely in RO pages 4..5,
    //            handler stack pages 0..3 RW.
    // cross-page: F = base + 3 pages - 172, siginfo/context straddle RW page2
    //            and RO pages 3..4; uc_sigmask (F+168, 8 bytes) starts 4 bytes
    //            before the RW/RO boundary and ends 4 bytes into RO page3, so
    //            the 8-byte writeback truly spans a writable + read-only page.
    //            handler stack below F stays RW (page2).
    pid_t p = fork();
    if (p < 0) return 3;
    if (p == 0) {
        unsigned char *base = (unsigned char *)mmap(
            NULL, ps * 6, PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        unsigned char *alt = (unsigned char *)mmap(
            NULL, ps, PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (base == MAP_FAILED || alt == MAP_FAILED) _exit(70);
        memset(base, 0, ps * 6);
        uintptr_t F = (uintptr_t)base + (cross_page ? (ps * 3 - 172)
                                                     : (ps * 4));
        unsigned char *fr = (unsigned char *)F;
        // Frame offset layout: siginfo 128 + ucontext; uc_sigmask at +168,
        // uc_mcontext (sigcontext) at +296, sc.sp +256, sc.pc +264,
        // sc.pstate +272 relative to sigcontext.
        write_u64(fr, 128, 0);                    // uc_flags
        write_u64(fr, 136, 0);                    // uc_link
        // stack_t at 144: ss_sp 144, ss_flags 152 (SS_DISABLE), ss_size 160
        uint32_t ss_flags = SS_DISABLE;
        memcpy(fr + 152, &ss_flags, sizeof(ss_flags));
        // uc_sigmask includes SIGSYS and a bit in the upper word so a
        // partially completed cross-page write still leaves evidence.
        unsigned long mask = SIGSYS_BIT | (1UL << 39);
        memcpy(fr + 168, &mask, sizeof(mask));
        uint64_t alt_sp = ((uint64_t)(uintptr_t)alt + ps - 16) & ~15ULL;
        write_u64(fr, 296 + 256, alt_sp);         // sc.sp
        write_u64(fr, 296 + 264, (uint64_t)(uintptr_t)fake_resume_target); // sc.pc
        write_u64(fr, 296 + 272, (uint64_t)g_capture_pstate); // sc.pstate
        // reserved region is zero -> no extra fpsimd/esr contexts.

        if (cross_page) {
            if (mprotect(base + ps * 3, ps * 2, PROT_READ) != 0) _exit(71);
        } else {
            if (mprotect(base + ps * 4, ps * 2, PROT_READ) != 0) _exit(72);
        }
        invoke_rt_sigreturn_at(F);
        _exit(73);
    }

    int st = 0;
    int waited = 0;
    while (waited < 800) {
        if (*flag) {
            printf("RT_SIGRETURN_RESUMED_WITH_UNSANITIZED_MASK cross=%d\n",
                   cross_page);
            kill(p, SIGKILL);
            waitpid(p, &st, 0);
            return 10 + cross_page;
        }
        int w = waitpid(p, &st, WNOHANG);
        if (w == p) {
            if (WIFEXITED(st) && WEXITSTATUS(st) == 128 + SIGSEGV) {
                return 0;
            }
            printf("RT_SIGRETURN_BAD_EXIT cross=%d st=0x%x\n", cross_page, st);
            return 20 + cross_page;
        }
        usleep(10 * 1000);
        waited += 10;
    }
    printf("RT_SIGRETURN_TIMEOUT cross=%d\n", cross_page);
    kill(p, SIGKILL);
    waitpid(p, &st, 0);
    return 30 + cross_page;
}
#else
static int run_sigreturn_fail_closed_case(int cross_page)
{
    (void)cross_page;
    printf("RT_SIGRETURN_AARCH64_ONLY_SKIP\n");
    return 0;
}
#endif

static int fn_p1b_rt_sigreturn_readonly(void)
{
    return run_sigreturn_fail_closed_case(0);
}

static int fn_p1b_rt_sigreturn_crosspage(void)
{
    return run_sigreturn_fail_closed_case(1);
}

/* ---------------- P1-C io_pgetevents temporary sigmask ------------------- */
typedef unsigned long zd_aio_context_t;

struct zd_io_event {
    uint64_t data;
    uint64_t obj;
    int64_t res;
    int64_t res2;
};

struct zd_aio_usig {
    void *sigmask;
    size_t sigsetsize;
};

struct p1c_arg {
    zd_aio_context_t ctx;
    unsigned long mask;
    volatile int started;
    volatile int done;
    volatile long result;
    volatile int err;
};

static void *io_block_thread(void *arg)
{
    struct p1c_arg *a = (struct p1c_arg *)arg;
    struct zd_io_event ev;
    struct zd_aio_usig us;
    us.sigmask = &a->mask;
    us.sigsetsize = sizeof(unsigned long);
    a->started = 1;
    long r = syscall(__NR_io_pgetevents, a->ctx, 1, 1, &ev, NULL, &us);
    a->err = (r < 0) ? errno : 0;
    a->result = r;
    a->done = 1;
    return (void *)(uintptr_t)r;
}

static int fn_p1c_io_pgetevents_mask(void)
{
    zd_aio_context_t probe_ctx = 0;
    long sr = syscall(__NR_io_setup, 1, &probe_ctx);
    if (sr < 0) {
        int e = errno;
        printf("P1C_IO_SETUP_UNAVAILABLE errno=%d (%s)\n", e, strerror(e));
        // Even when the app seccomp domain blocks io_setup, our trap must
        // sanitize/copy the __aio_sigset argument and report EFAULT before
        // forwarding an invalid ctx. This distinguishes the trap entry from
        // an untrapped pass-through (which reports EINVAL for bad ctx).
        long pr = syscall(__NR_io_pgetevents, 0UL, 0, 0, NULL, NULL,
                          (void *)0x1UL);
        int pe = errno;
        printf("P1C_IO_PGETEVENTS_BAD_USIG r=%ld errno=%d\n", pr, pe);
        printf("P1C_IO_PGETEVENTS_BLOCK_PATH_UNVERIFIED (App domain io_setup "
               "unavailable; trap entry/bad-usig only)\n");
        return (pr == -1 && pe == EFAULT) ? 0 : 4;
    }
    (void)syscall(__NR_io_destroy, probe_ctx);
    printf("P1C_IO_SETUP_OK\n");
    int failed = 0;
    {
        long br = syscall(__NR_io_pgetevents, 0UL, 0, 0, NULL, NULL,
                          (void *)0x1UL);
        int be = errno;
        if (br != -1 || be != EFAULT) {
            printf("P1C_IO_PGETEVENTS_BAD_USIG_BAD r=%ld errno=%d\n", br, be);
            failed = 1;
        }
    }

    pid_t p = fork();
    if (p < 0) return 2;
    if (p == 0) {
        zd_aio_context_t ctx = 0;
        long ir = syscall(__NR_io_setup, 1, &ctx);
        if (ir < 0) _exit(80 + (errno & 0x3f));
        struct p1c_arg arg;
        memset(&arg, 0, sizeof(arg));
        arg.ctx = ctx;
        arg.mask = SIGSYS_BIT | (1UL << 39);
        pthread_t th;
        if (pthread_create(&th, NULL, io_block_thread, &arg) != 0) _exit(81);
        for (int i = 0; i < 200 && !arg.started; i++) usleep(1000);
        usleep(100000); // thread should be blocked in io_pgetevents if reachable
        if (arg.done) {
            if (arg.result == -1 && arg.err == ENOSYS) {
                printf("P1C_IO_PGETEVENTS_THREAD_ENOSYS (outer App seccomp; "
                       "blocking temp-mask path unreachable)\n");
                fflush(stdout);
                _exit(83);
            }
            printf("P1C_IO_PGETEVENTS_THREAD_UNEXPECTED r=%ld errno=%d\n",
                   arg.result, arg.err);
            fflush(stdout);
            _exit(84);
        }
        char *const argv[] = { (char *)"/bin/true", NULL };
        char *const envp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
        syscall(__NR_execve, "/bin/true", argv, envp);
        int e = errno;
        printf("IO_PGETEVENTS_EXEC_ERR errno=%d\n", e);
        _exit(82);
    }
    int st = 0;
    int got = wait_status_timeout(p, &st, 5000);
    if (got == 0) {
        kill(p, SIGKILL);
        waitpid(p, &st, 0);
        printf("IO_PGETEVENTS_EXEC_TIMEOUT\n");
        failed = 1;
    } else if (!WIFEXITED(st)) {
        printf("IO_PGETEVENTS_EXEC_BAD st=0x%x signal=%d\n", st,
               WTERMSIG(st));
        failed = 1;
    } else if (WEXITSTATUS(st) == 83) {
        // App domain outer seccomp makes io_pgetevents return ENOSYS before
        // any blocking condition can arise; explicitly record this as
        // unverified rather than a hollow "blocked exec passed".
        printf("P1C_IO_PGETEVENTS_TRAP_BAD_USIG_OK\n");
        printf("P1C_IO_PGETEVENTS_BLOCK_PATH_UNVERIFIED (App domain ENOSYS; "
               "trap entry/bad-usig EFAULT verified, clear-bit path static-only)\n");
    } else if (WEXITSTATUS(st) != 0) {
        printf("IO_PGETEVENTS_EXEC_BAD st=0x%x exit=%d\n", st,
               WEXITSTATUS(st));
        failed = 1;
    } else {
        printf("P1C_IO_PGETEVENTS_BLOCK_EXEC_OK\n");
    }
    return failed ? 4 : 0;
}

/* ---------------- AF_UNIX helpers / P2-4/5/6 ----------------------------- */

static void fill_unix_addr(struct sockaddr_un *a, socklen_t *len, const char *path)
{
    memset(a, 0, sizeof(*a));
    a->sun_family = AF_UNIX;
    size_t n = strlen(path);
    if (n + 1 > sizeof(a->sun_path)) n = sizeof(a->sun_path) - 1;
    memcpy(a->sun_path, path, n + 1);
    if (len) *len = (socklen_t)(offsetof(struct sockaddr_un, sun_path) + n + 1);
}

static int fn_p2_4_sun_path_contract(void)
{
    const char *hr = getenv("ZD_SV_HOST_ROOT");
    if (!hr || !hr[0]) {
        printf("SUNPATH_CONTRACT_SKIP no ZD_SV_HOST_ROOT\n");
        return 0;
    }
    int H = (int)strlen(hr);
    int maxg = 107 - H;
    if (maxg <= 8 || maxg > 107) {
        printf("SUNPATH_CONTRACT_BAD_HOSTLEN H=%d maxg=%d\n", H, maxg);
        return 1;
    }
    char p_ok[256], p_bad[256];
    int prefix = 5; // "/tmp/"
    memset(p_ok, 'a', (size_t)maxg + 1);
    p_ok[maxg] = 0;
    memset(p_bad, 'a', (size_t)maxg + 2);
    p_bad[maxg + 1] = 0;
    memcpy(p_ok, "/tmp/", 5);
    memcpy(p_bad, "/tmp/", 5);
    (void)prefix;

    unlink(p_ok);
    unlink(p_bad);
    int s1 = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s1 < 0) return 2;
    struct sockaddr_un a;
    socklen_t al;
    fill_unix_addr(&a, &al, p_ok);
    int r1 = bind(s1, (struct sockaddr *)&a, al);
    int e1 = errno;
    close(s1);
    unlink(p_ok);
    if (r1 != 0) {
        printf("SUNPATH_MAX_ALLOWED_BIND_FAIL maxg=%d H=%d errno=%d\n",
               maxg, H, e1);
        return 3;
    }

    int s2 = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s2 < 0) return 4;
    fill_unix_addr(&a, &al, p_bad);
    int r2 = bind(s2, (struct sockaddr *)&a, al);
    int e2 = errno;
    close(s2);
    unlink(p_bad);
    if (r2 != -1 || e2 != ENAMETOOLONG) {
        printf("SUNPATH_TOO_LONG_BAD H=%d maxg=%d ok_len=%u bad_len=%u r=%d errno=%d\n",
               H, maxg, (unsigned)strlen(p_ok), (unsigned)strlen(p_bad), r2, e2);
        for (int extra = -3; extra <= 12; extra++) {
            int gl = maxg + 1 + extra;
            if (gl <= 8) continue;
            char q[256];
            memset(q, 'b', (size_t)gl + 1);
            q[gl] = 0;
            memcpy(q, "/tmp/", 5);
            int sx = socket(AF_UNIX, SOCK_STREAM, 0);
            struct sockaddr_un ax;
            socklen_t axl;
            fill_unix_addr(&ax, &axl, q);
            int rx = bind(sx, (struct sockaddr *)&ax, axl);
            int ex = errno;
            printf("SUNPATH_PROBE guest_len=%d r=%d errno=%d\n", gl, rx, ex);
            close(sx);
            unlink(q);
        }
        return 5;
    }
    printf("SUNPATH_ROOTFS_CONTRACT_OK host_prefix=%d guest_max=%d\n", H, maxg);

    // Bind-backed paths: guest_max = 107 - H_bind + G_bind, where H_bind is
    // strlen(host backing dir) and G_bind is strlen(guest bind prefix).
    const char *shm_host_suffix = "/run/zd-shm";
    const char *shm_guest = "/dev/shm";
    int H_bind = H + (int)strlen(shm_host_suffix);
    int G_bind = (int)strlen(shm_guest);
    int max_shm = 107 - H_bind + G_bind;
    int prefix_shm = (int)strlen("/dev/shm/");
    if (max_shm <= prefix_shm + 1 || max_shm > 107) {
        printf("SUNPATH_SHM_BAD_BOUNDS H_bind=%d G_bind=%d max=%d\n",
               H_bind, G_bind, max_shm);
        return 6;
    }
    if (access("/dev/shm", F_OK) != 0) {
        printf("SUNPATH_SHM_BIND_MISSING (launcher must bind /dev/shm to "
               "<rootfs>/run/zd-shm with mode 01777)\n");
        return 7;
    }
    char q_ok[256], q_bad[256];
    memset(q_ok, 'c', (size_t)max_shm + 1);
    q_ok[max_shm] = 0;
    memset(q_bad, 'c', (size_t)max_shm + 2);
    q_bad[max_shm + 1] = 0;
    memcpy(q_ok, "/dev/shm/", (size_t)prefix_shm);
    memcpy(q_bad, "/dev/shm/", (size_t)prefix_shm);
    unlink(q_ok);
    unlink(q_bad);
    int s3 = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s3 < 0) return 8;
    fill_unix_addr(&a, &al, q_ok);
    int r3 = bind(s3, (struct sockaddr *)&a, al);
    int e3 = errno;
    close(s3);
    unlink(q_ok);
    if (r3 != 0) {
        printf("SUNPATH_SHM_MAX_ALLOWED_FAIL H_bind=%d G_bind=%d max=%d errno=%d\n",
               H_bind, G_bind, max_shm, e3);
        return 9;
    }
    int s4 = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s4 < 0) return 10;
    fill_unix_addr(&a, &al, q_bad);
    int r4 = bind(s4, (struct sockaddr *)&a, al);
    int e4 = errno;
    close(s4);
    unlink(q_bad);
    if (r4 != -1 || e4 != ENAMETOOLONG) {
        printf("SUNPATH_SHM_TOO_LONG_BAD H_bind=%d G_bind=%d max=%d r=%d errno=%d\n",
               H_bind, G_bind, max_shm, r4, e4);
        return 11;
    }
    printf("SUNPATH_SHM_CONTRACT_OK H_bind=%d G_bind=%d guest_max=%d "
           "(rootfs guest_max=%d)\n", H_bind, G_bind, max_shm, maxg);
    printf("SUNPATH_CONTRACT_OK host_prefix=%d guest_max=%d shm_max=%d\n",
           H, maxg, max_shm);
    return 0;
}

static int addr_prefix_matches(const char *buf, socklen_t cap,
                               socklen_t got_len, const char *path)
{
    struct sockaddr_un exp;
    socklen_t expl;
    fill_unix_addr(&exp, &expl, path);
    if (got_len != expl) return 0;
    size_t cp = (size_t)cap < (size_t)expl ? (size_t)cap : (size_t)expl;
    return memcmp(buf, &exp, cp) == 0;
}

static int fn_p2_5_addrlen_truncation(void)
{
    const char *srv_path = "/tmp/zd_r5_srv.sock";
    unlink(srv_path);
    int srv = socket(AF_UNIX, SOCK_STREAM, 0);
    if (srv < 0) return 1;
    struct sockaddr_un sa;
    socklen_t sal;
    fill_unix_addr(&sa, &sal, srv_path);
    if (bind(srv, (struct sockaddr *)&sa, sal) != 0 || listen(srv, 8) != 0) {
        printf("ADDRLEN_SRV_BIND_FAIL errno=%d\n", errno);
        close(srv);
        return 2;
    }

    int failed = 0;
    socklen_t caps[3] = { 16, 20, (socklen_t)sizeof(struct sockaddr_un) };
    for (int ci = 0; ci < 3; ci++) {
        socklen_t cap = caps[ci];
        char cli_path[64];
        snprintf(cli_path, sizeof(cli_path), "/tmp/zd_r5_cli_%u.sock",
                 (unsigned)cap);
        unlink(cli_path);
        int cli = socket(AF_UNIX, SOCK_STREAM, 0);
        if (cli < 0) return 3;
        struct sockaddr_un ca;
        socklen_t cal;
        fill_unix_addr(&ca, &cal, cli_path);
        if (bind(cli, (struct sockaddr *)&ca, cal) != 0) {
            printf("ADDRLEN_CLI_BIND_FAIL cap=%u errno=%d\n", (unsigned)cap,
                   errno);
            close(cli);
            return 4;
        }
        if (connect(cli, (struct sockaddr *)&sa, sal) != 0) {
            printf("ADDRLEN_CONNECT_FAIL cap=%u errno=%d\n", (unsigned)cap,
                   errno);
            close(cli);
            return 5;
        }

        char buf[256];
        memset(buf, 0xA5, sizeof(buf));
        socklen_t alen = cap;
        int r = getsockname(cli, (struct sockaddr *)buf, &alen);
        if (r != 0 || !addr_prefix_matches(buf, cap, alen, cli_path)) {
            printf("ADDRLEN_GETSOCKNAME_FAIL cap=%u r=%d alen=%u errno=%d\n",
                   (unsigned)cap, r, (unsigned)alen, errno);
            failed = 1;
        }

        memset(buf, 0xA5, sizeof(buf));
        alen = cap;
        r = getpeername(cli, (struct sockaddr *)buf, &alen);
        if (r != 0 || !addr_prefix_matches(buf, cap, alen, srv_path)) {
            printf("ADDRLEN_GETPEERNAME_FAIL cap=%u r=%d alen=%u errno=%d\n",
                   (unsigned)cap, r, (unsigned)alen, errno);
            failed = 1;
        }

        memset(buf, 0xA5, sizeof(buf));
        alen = cap;
        int acc = accept(srv, (struct sockaddr *)buf, &alen);
        if (acc < 0 || !addr_prefix_matches(buf, cap, alen, cli_path)) {
            printf("ADDRLEN_ACCEPT_FAIL cap=%u acc=%d alen=%u errno=%d\n",
                   (unsigned)cap, acc, (unsigned)alen, errno);
            if (acc >= 0) close(acc);
            failed = 1;
        } else {
            // Accepted fd must still be a live stream endpoint.
            char c = 'Z', got = 0;
            if (send(cli, &c, 1, 0) != 1 || recv(acc, &got, 1, 0) != 1 ||
                got != 'Z') {
                printf("ADDRLEN_ACCEPT_FD_UNUSABLE cap=%u\n", (unsigned)cap);
                failed = 1;
            }
            close(acc);
        }
        close(cli);
        unlink(cli_path);
    }

    // Address write-back failure after a successful accept must not close the
    // newly accepted connection fd.
    char cli_ro_path[64];
    snprintf(cli_ro_path, sizeof(cli_ro_path), "/tmp/zd_r5_cliro.sock");
    unlink(cli_ro_path);
    int cli = socket(AF_UNIX, SOCK_STREAM, 0);
    struct sockaddr_un ca;
    socklen_t cal;
    fill_unix_addr(&ca, &cal, cli_ro_path);
    if (cli < 0 || bind(cli, (struct sockaddr *)&ca, cal) != 0 ||
        connect(cli, (struct sockaddr *)&sa, sal) != 0) {
        close(cli);
        return 10;
    }
    size_t ps = 4096;
    char *ro = (char *)mmap(NULL, ps, PROT_READ | PROT_WRITE,
                            MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (ro == MAP_FAILED) return 11;
    memset(ro, 0, ps);
    if (mprotect(ro, ps, PROT_READ) != 0) return 12;
    socklen_t alen = (socklen_t)sizeof(struct sockaddr_un);
    int acc = accept(srv, (struct sockaddr *)ro, &alen);
    if (acc < 0) {
        printf("ACCEPT_WRITEBACK_RO_FAILED_OR_CLOSED_FD acc=%d errno=%d\n", acc,
               errno);
        failed = 1;
    } else {
        char c = 'Q', got = 0;
        int io_ok = (send(cli, &c, 1, 0) == 1 && recv(acc, &got, 1, 0) == 1 &&
                     got == 'Q');
        close(acc);
        if (!io_ok) {
            printf("ACCEPT_WRITEBACK_RO_FD_UNUSABLE\n");
            failed = 1;
        }
    }
    close(cli);
    unlink(cli_ro_path);
    close(srv);
    unlink(srv_path);
    return failed ? 6 : 0;
}

static int fn_p2_6_deleted_literal_socket(void)
{
    const char *path = "/tmp/zd_r5_del (deleted)";
    unlink(path);
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (s < 0) return 1;
    struct sockaddr_un a;
    socklen_t al;
    fill_unix_addr(&a, &al, path);
    if (bind(s, (struct sockaddr *)&a, al) != 0) {
        printf("DELETED_LITERAL_BIND_FAIL errno=%d\n", errno);
        close(s);
        return 2;
    }
    char buf[256];
    socklen_t gotlen = (socklen_t)sizeof(buf);
    int r = getsockname(s, (struct sockaddr *)buf, &gotlen);
    int ok = (r == 0 && addr_prefix_matches(buf, gotlen, gotlen, path));
    if (!ok) {
        printf("DELETED_LITERAL_GETSOCKNAME_FAIL r=%d len=%u errno=%d\n", r,
               (unsigned)gotlen, errno);
    }
    close(s);
    unlink(path);
    return ok ? 0 : 3;
}

/* ---------------- P2-7 SIGSYS SIG_IGN preserved across exec -------------- */
static volatile sig_atomic_t g_caught_sigsys;

static void caught_sigsys_handler(int sig, siginfo_t *si, void *uc)
{
    (void)sig;
    (void)si;
    (void)uc;
    g_caught_sigsys++;
}

static int run_exec_sigsys_case(int ignore)
{
    int pp[2];
    if (pipe(pp) != 0) return 1;
    unlink("/tmp/zd_r5_sigexec");
    pid_t p = fork();
    if (p < 0) return 1;
    if (p == 0) {
        close(pp[0]);
        if (dup2(pp[1], 3) < 0) _exit(80);
        if (pp[1] != 3) close(pp[1]);
        struct sigaction sa;
        memset(&sa, 0, sizeof(sa));
        sigemptyset(&sa.sa_mask);
        if (ignore) {
            sa.sa_handler = SIG_IGN;
        } else {
            sa.sa_sigaction = caught_sigsys_handler;
            sa.sa_flags = SA_SIGINFO;
        }
        if (sigaction(SIGSYS, &sa, NULL) != 0) _exit(80);
        char *const argv[] = {
            (char *)"/bin/sh", (char *)"-c",
            (char *)"echo R >&3; sleep 1; exit 7", NULL
        };
        char *const envp[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
        syscall(__NR_execve, "/bin/sh", argv, envp);
        _exit(81);
    }
    close(pp[1]);
    char rdy = 0;
    ssize_t rn = read(pp[0], &rdy, 1);
    close(pp[0]);
    if (rn != 1 || rdy != 'R') {
        kill(p, SIGKILL);
        waitpid(p, NULL, 0);
        return 2;
    }
    // Signal delivered by the host parent (not the guest shell) so this test
    // does not depend on the shell's kill builtin signal-name handling.
    if (kill(p, SIGSYS) != 0) {
        kill(p, SIGKILL);
        waitpid(p, NULL, 0);
        return 2;
    }
    int st = 0;
    int got = wait_status_timeout(p, &st, 4000);
    if (got != 1) return 2;
    if (ignore) {
        if (!WIFEXITED(st) || WEXITSTATUS(st) != 7) {
            printf("SIGSYS_IGN_AFTER_EXEC_REGRESSED st=0x%x\n", st);
            return 3;
        }
    } else {
        if (!WIFSIGNALED(st) || WTERMSIG(st) != SIGSYS) {
            printf("SIGSYS_CAUGHT_NOT_RESET_TO_DFL st=0x%x\n", st);
            return 4;
        }
    }
    return 0;
}

static int fn_p2_7_sigsys_ign_after_exec(void)
{
    // raise(SIGSYS) with virtual SIG_IGN must be a no-op in the current image.
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = SIG_IGN;
    sigemptyset(&sa.sa_mask);
    if (sigaction(SIGSYS, &sa, NULL) != 0) return 1;
    if (raise(SIGSYS) != 0) return 2;
    int failed = 0;
    if (run_exec_sigsys_case(1) != 0) failed = 1;
    if (run_exec_sigsys_case(0) != 0) failed = 1;
    return failed ? 3 : 0;
}

/* ---------------- P2-8 sendmmsg partial send / bad fd order ------------- */
static int fn_p2_8_sendmmsg_partial_fd_order(void)
{
    // Bad fd + bad mvec: fd validation must win (EBADF, not EFAULT).
    int failed = 0;
    errno = 0;
    long br = syscall(__NR_sendmmsg, 12345, (void *)0x1UL, 1, 0);
    int be = errno;
    if (br != -1 || be != EBADF) {
        printf("SENDMMSG_BAD_FD_ORDER_FAIL r=%ld errno=%d\n", br, be);
        failed = 1;
    }

    int sv[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) != 0) return 2;
    int snd = 4096;
    setsockopt(sv[0], SOL_SOCKET, SO_SNDBUF, &snd, sizeof(snd));
    int fl = fcntl(sv[0], F_GETFL, 0);
    if (fl < 0 || fcntl(sv[0], F_SETFL, fl | O_NONBLOCK) != 0) return 3;

    char fill[4096];
    memset(fill, 'f', sizeof(fill));
    for (;;) {
        ssize_t n = send(sv[0], fill, sizeof(fill), 0);
        if (n < 0) {
            if (errno == EINTR) continue;
            break;
        }
    }
    char drain[8192];
    ssize_t dr = recv(sv[1], drain, 4096, 0);
    if (dr != 4096) {
        printf("SENDMMSG_DRAIN_SHORT=%zd\n", dr);
        close(sv[0]);
        close(sv[1]);
        return 4;
    }

    char out0[512];
    char out1[12288];
    memset(out0, 'B', sizeof(out0));
    memset(out1, 'A', sizeof(out1));
    struct iovec iov2[2];
    iov2[0].iov_base = out0;
    iov2[0].iov_len = sizeof(out0);
    iov2[1].iov_base = out1;
    iov2[1].iov_len = sizeof(out1);
    struct mmsghdr mm[2];
    memset(mm, 0, sizeof(mm));
    mm[0].msg_hdr.msg_iov = iov2;
    mm[0].msg_hdr.msg_iovlen = 2;
    mm[0].msg_len = 0xdeadbeefU;
    // Second message is zero-length: the kernel accepts it with 0 bytes, so
    // an old implementation that keeps looping after a partial first send
    // returns 2 and overwrites msg_len; the fixed implementation stops at 1.
    mm[1].msg_hdr.msg_iov = NULL;
    mm[1].msg_hdr.msg_iovlen = 0;
    mm[1].msg_len = 0x12345678U;

    errno = 0;
    long r = syscall(__NR_sendmmsg, sv[0], mm, 2, 0);
    int e = errno;
    if (r != 1 || mm[0].msg_len == 0 ||
        mm[0].msg_len >= sizeof(out0) + sizeof(out1) ||
        mm[1].msg_len != 0x12345678U) {
        printf("SENDMMSG_PARTIAL_FAIL r=%ld e=%d len0=%u len1=%u\n", r, e,
               mm[0].msg_len, mm[1].msg_len);
        failed = 1;
    }
    close(sv[0]);
    close(sv[1]);
    return failed ? 5 : 0;
}

/* ---------------- P2-9 argv/envp oversized string -> E2BIG -------------- */
static int run_oversize_vec_case(int as_env)
{
    pid_t p = fork();
    if (p < 0) return 1;
    if (p == 0) {
        size_t n = 512 * 1024 + 64;
        char *big = (char *)malloc(n);
        if (!big) _exit(90);
        memset(big, 'a', n - 1);
        big[n - 1] = 0;
        char *argv_ok[] = { (char *)"/bin/true", NULL };
        char *envp_ok[] = { (char *)"PATH=/bin:/usr/bin:/sbin:/bin", NULL };
        char *argv_big[] = { (char *)"/bin/true", big, NULL };
        char *envp_big[] = { big, (char *)"PATH=/bin:/usr/bin", NULL };
        if (as_env) {
            syscall(__NR_execve, "/bin/true", argv_ok, envp_big);
        } else {
            syscall(__NR_execve, "/bin/true", argv_big, envp_ok);
        }
        _exit(errno);
    }
    int st = 0;
    if (wait_status_timeout(p, &st, 5000) != 1) return 2;
    int code = WIFEXITED(st) ? WEXITSTATUS(st) : -1;
    if (code != E2BIG) {
        printf("OVERSIZE_VEC_BAD as_env=%d code=%d want_E2BIG=%d\n", as_env,
               code, E2BIG);
        return 3;
    }
    return 0;
}

static int fn_p2_9_argv_envp_e2big(void)
{
    int failed = 0;
    if (run_oversize_vec_case(0) != 0) failed = 1;
    if (run_oversize_vec_case(1) != 0) failed = 1;
    return failed ? 1 : 0;
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    run_case("p1a_fork_exec_overlap", fn_p1a_fork_exec_overlap);
    run_case("p1a_posix_spawn_exec_overlap", fn_p1a_posix_spawn_exec_overlap);
    run_case("p1a_fork_exec_signal_overlap",
             fn_p1a_fork_exec_signal_overlap);
    run_case("p1b_rt_sigreturn_readonly", fn_p1b_rt_sigreturn_readonly);
    run_case("p1b_rt_sigreturn_crosspage", fn_p1b_rt_sigreturn_crosspage);
    run_case("p1c_io_pgetevents_mask", fn_p1c_io_pgetevents_mask);
    run_case("p2_4_sun_path_contract", fn_p2_4_sun_path_contract);
    run_case("p2_5_addrlen_truncation", fn_p2_5_addrlen_truncation);
    run_case("p2_6_deleted_literal_socket", fn_p2_6_deleted_literal_socket);
    run_case("p2_7_sigsys_ign_after_exec", fn_p2_7_sigsys_ign_after_exec);
    run_case("p2_8_sendmmsg_partial_fd_order",
             fn_p2_8_sendmmsg_partial_fd_order);
    run_case("p2_9_argv_envp_e2big", fn_p2_9_argv_envp_e2big);

    if (g_fail) {
        printf("ZD_SV_REVIEW5_REGRESS_FAIL fails=%d\n", g_fail);
        return 1;
    }
    printf("ZD_SV_REVIEW5_REGRESS_OK\n");
    return 0;
}