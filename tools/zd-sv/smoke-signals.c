// 证道终端第一方原型 · zd_sv 信号语义 C 级回归（仅测试，不入生产）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 覆盖：signal handler 带非空 sa_mask（含 SIGSYS）时，被 trap 的 syscall 仍可翻译；
//       handler 内查询/设置信号掩码时，sa_mask/当前信号位不被影子掩码覆盖，
//       guest 可见掩码不包含 SIGSYS。
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#ifndef __NR_rt_sigprocmask
#error "need __NR_rt_sigprocmask"
#endif

static volatile sig_atomic_t g_got;
static volatile sig_atomic_t g_err;

static unsigned long bit_of(int sig)
{
    return 1UL << (sig - 1);
}

static void raw_query_mask(unsigned long *out)
{
    *out = 0;
    long r = syscall(__NR_rt_sigprocmask, SIG_BLOCK, NULL, out,
                     sizeof(*out));
    if (r != 0) g_err |= 1;
}

static void handler(int sig, siginfo_t *info, void *uc)
{
    (void)sig;
    (void)info;
    (void)uc;
    g_got = 1;

    // A trapped path syscall must still be translated while SIGSYS is in
    // sa_mask (rt_sigaction clears it from the installed handler mask).
    long fd = syscall(SYS_openat, AT_FDCWD, "/etc/debian_version",
                      O_RDONLY | O_CLOEXEC, 0);
    if (fd >= 0) {
        char buf[16];
        long n = syscall(SYS_read, (int)fd, buf, sizeof(buf));
        if (n <= 0) g_err |= 2;
        syscall(SYS_close, (int)fd);
    } else {
        g_err |= 4;
    }

    unsigned long cur = 0;
    raw_query_mask(&cur);
    // Default (no SA_NODEFER) handler mask has sa_mask (SIGUSR2 via
    // sigfillset) plus the delivered signal (SIGUSR1); SIGSYS is hidden.
    if (!(cur & bit_of(SIGUSR2))) g_err |= 8;
    if (!(cur & bit_of(SIGUSR1))) g_err |= 16;
    if (cur & bit_of(SIGSYS)) g_err |= 32;

    // Set/query from inside the handler must update this thread's kernel mask.
    unsigned long set = bit_of(SIGUSR2);
    long r = syscall(__NR_rt_sigprocmask, SIG_UNBLOCK, &set, NULL, sizeof(set));
    if (r != 0) g_err |= 64;
    unsigned long cur2 = 0;
    raw_query_mask(&cur2);
    if (cur2 & bit_of(SIGUSR2)) g_err |= 128;

    r = syscall(__NR_rt_sigprocmask, SIG_BLOCK, &set, NULL, sizeof(set));
    if (r != 0) g_err |= 256;
    cur2 = 0;
    raw_query_mask(&cur2);
    if (!(cur2 & bit_of(SIGUSR2))) g_err |= 512;
}

static int run_handler_case(void)
{
    pid_t p = fork();
    if (p < 0) return 1;
    if (p == 0) {
        alarm(10);
        g_got = 0;
        g_err = 0;
        // Android app runtimes may start with SIGUSR1/SIGUSR2 blocked.
        unsigned long clear = bit_of(SIGUSR1) | bit_of(SIGUSR2);
        syscall(__NR_rt_sigprocmask, SIG_UNBLOCK, &clear, NULL,
                sizeof(clear));
        struct sigaction sa;
        memset(&sa, 0, sizeof(sa));
        sa.sa_sigaction = handler;
        sigfillset(&sa.sa_mask);
        sa.sa_flags = SA_SIGINFO;
        if (sigaction(SIGUSR1, &sa, NULL) != 0) _exit(11);
        if (kill(getpid(), SIGUSR1) != 0) _exit(12);
        // Wait briefly for synchronous delivery to finish.
        for (int i = 0; i < 1000 && !g_got; i++) usleep(1000);
        if (!g_got) _exit(13);
        _exit(g_err ? (int)g_err : 0);
    }
    int st = 0;
    if (waitpid(p, &st, 0) < 0) return 1;
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("SIG_HANDLER_FAIL status=0x%x\n", st);
        return 1;
    }
    return 0;
}

static int run_mask_case(void)
{
    pid_t p = fork();
    if (p < 0) return 1;
    if (p == 0) {
        alarm(5);
        unsigned long set = bit_of(SIGUSR2);
        unsigned long cur = 0;
        if (syscall(__NR_rt_sigprocmask, SIG_BLOCK, &set, NULL,
                    sizeof(set)) != 0) _exit(21);
        raw_query_mask(&cur);
        if (!(cur & bit_of(SIGUSR2))) _exit(22);
        if (syscall(__NR_rt_sigprocmask, SIG_UNBLOCK, &set, NULL,
                    sizeof(set)) != 0) _exit(23);
        cur = 0;
        raw_query_mask(&cur);
        if (cur & bit_of(SIGUSR2)) _exit(24);
        _exit(0);
    }
    int st = 0;
    if (waitpid(p, &st, 0) < 0) return 1;
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        printf("SIG_MASK_FAIL status=0x%x\n", st);
        return 1;
    }
    return 0;
}

int main(void)
{
    int fail = 0;
    fail |= run_handler_case();
    fail |= run_mask_case();
    if (fail) {
        printf("ZD_SV_SIG_REGRESS_FAIL\n");
        return 1;
    }
    printf("ZD_SV_SIG_REGRESS_OK\n");
    return 0;
}