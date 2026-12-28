// 证道终端第一方原型 · zd_sv 用户指针坏地址 C 级回归（仅测试，不入生产）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 覆盖：传给被 trap syscall 的 guest 指针不可访问时返回 -EFAULT 而不是
//       在 SIGSYS handler 内 SIGSEGV；含路径、信号、AF_UNIX、openat2、
//       exec argv/envp、getcwd 写回等入口。
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>

#ifndef __NR_openat2
#define __NR_openat2 437
#endif

static int g_fail;

#define BADPTR ((void *)(uintptr_t)1)
#define EXPECT_EFAULT(expr) do { \
    errno = 0; \
    long _r = (long)(expr); \
    if (_r != -1 || errno != EFAULT) { \
        printf("USERPTR_FAIL %s r=%ld errno=%d\n", #expr, _r, errno); \
        g_fail++; \
    } \
} while (0)

static void check_paths(void)
{
    char *const envp[] = { NULL };
    EXPECT_EFAULT(syscall(SYS_openat, AT_FDCWD, BADPTR, O_RDONLY, 0));
    EXPECT_EFAULT(syscall(SYS_newfstatat, AT_FDCWD, BADPTR, &(struct stat){0}, 0));
    EXPECT_EFAULT(syscall(SYS_readlinkat, AT_FDCWD, BADPTR, &(char){0}, 1));
    EXPECT_EFAULT(syscall(SYS_statx, AT_FDCWD, BADPTR, 0, 0, &(char){0}));
    EXPECT_EFAULT(syscall(SYS_faccessat, AT_FDCWD, BADPTR, F_OK, 0));
    EXPECT_EFAULT(syscall(SYS_openat2, AT_FDCWD, BADPTR,
                          &(struct { uint64_t flags, mode, resolve; }){0}, 24));
    EXPECT_EFAULT(syscall(SYS_openat2, AT_FDCWD, "/etc/debian_version",
                          BADPTR, 24));
    struct statfs sfs;
    EXPECT_EFAULT(syscall(SYS_statfs, BADPTR, &sfs));
    EXPECT_EFAULT(syscall(SYS_inotify_add_watch, -1, BADPTR, IN_ALL_EVENTS));
    EXPECT_EFAULT(syscall(SYS_chdir, BADPTR));
    EXPECT_EFAULT(syscall(SYS_truncate, BADPTR, 0));
    EXPECT_EFAULT(syscall(SYS_unlinkat, AT_FDCWD, BADPTR, 0));
    EXPECT_EFAULT(syscall(SYS_mkdirat, AT_FDCWD, BADPTR, 0700));
    EXPECT_EFAULT(syscall(SYS_fchmodat, AT_FDCWD, BADPTR, 0600, 0));
    EXPECT_EFAULT(syscall(SYS_symlinkat, (const char *)1, AT_FDCWD, BADPTR));
    EXPECT_EFAULT(syscall(SYS_renameat, AT_FDCWD, BADPTR,
                          AT_FDCWD, (const char *)2));
    EXPECT_EFAULT(syscall(SYS_linkat, AT_FDCWD, BADPTR,
                          AT_FDCWD, (const char *)2, 0));
    EXPECT_EFAULT(syscall(SYS_getcwd, BADPTR, 64));
}

static void check_signals(void)
{
    unsigned long set = 0;
    EXPECT_EFAULT(syscall(SYS_rt_sigprocmask, SIG_BLOCK, BADPTR, &set, 8));
    EXPECT_EFAULT(syscall(SYS_rt_sigprocmask, SIG_BLOCK, NULL, BADPTR, 8));
    EXPECT_EFAULT(syscall(SYS_rt_sigaction, SIGUSR2, BADPTR, NULL, 8));
}

static void check_sockets(void)
{
    int fd = (int)syscall(SYS_socket, AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0);
    if (fd < 0) {
        printf("USERPTR_FAIL socket fd errno=%d\n", errno);
        g_fail++;
        return;
    }
    struct sockaddr_un sa;
    char buf[16];
    EXPECT_EFAULT(syscall(SYS_bind, fd, BADPTR, sizeof(sa)));
    EXPECT_EFAULT(syscall(SYS_connect, fd, BADPTR, sizeof(sa)));
    EXPECT_EFAULT(syscall(SYS_sendmsg, fd, BADPTR, 0));
    EXPECT_EFAULT(syscall(SYS_sendmmsg, fd, BADPTR, 1, 0));
    EXPECT_EFAULT(syscall(SYS_getsockname, fd, &sa, BADPTR));
    EXPECT_EFAULT(syscall(SYS_recvfrom, fd, buf, sizeof(buf), MSG_DONTWAIT,
                          &sa, BADPTR));
    EXPECT_EFAULT(syscall(SYS_recvmsg, fd, BADPTR, 0));
    EXPECT_EFAULT(syscall(SYS_accept4, fd, &sa, BADPTR, 0));
    syscall(SYS_close, fd);
}

static void check_exec(void)
{
    char *const envp[] = { NULL };
    char *const bad_vec[] = { (char *)(uintptr_t)1, NULL };
    EXPECT_EFAULT(syscall(SYS_execve, BADPTR, bad_vec, envp));
    EXPECT_EFAULT(syscall(SYS_execve, "/etc/debian_version",
                          (char *const *)(uintptr_t)1, envp));
    EXPECT_EFAULT(syscall(SYS_execve, "/etc/debian_version", bad_vec, envp));
    EXPECT_EFAULT(syscall(SYS_execve, "/etc/debian_version", envp,
                          (char *const *)(uintptr_t)1));
}

static void check_string_page_tail(void)
{
    long pg = sysconf(_SC_PAGESIZE);
    if (pg <= 0) pg = 4096;
    char *m = mmap(NULL, (size_t)pg * 2, PROT_READ | PROT_WRITE,
                   MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (m == MAP_FAILED) {
        printf("USERPTR_FAIL mmap errno=%d\n", errno);
        g_fail++;
        return;
    }
    munmap(m + pg, (size_t)pg);
    char *tail = m + pg - 3;
    memcpy(tail, "ab", 3);  // NUL is the last byte of the mapped page
    // Valid string ending at the mapped page boundary: resolver runs and
    // reports ENOENT (an unmapped next page must not be read past the NUL).
    errno = 0;
    long r = syscall(SYS_openat, AT_FDCWD, tail, O_RDONLY, 0);
    if (r != -1 || errno != ENOENT) {
        printf("USERPTR_FAIL page_tail r=%ld errno=%d\n", r, errno);
        g_fail++;
    }
    munmap(m, (size_t)pg);
}

int main(void)
{
    check_paths();
    check_signals();
    check_sockets();
    check_exec();
    check_string_page_tail();
    if (g_fail) {
        printf("ZD_SV_USERPTR_REGRESS_FAIL count=%d\n", g_fail);
        return 1;
    }
    printf("ZD_SV_USERPTR_REGRESS_OK\n");
    return 0;
}