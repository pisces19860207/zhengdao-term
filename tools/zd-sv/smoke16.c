// 证道终端第一方原型 · zd_sv 16KB 页环境烟雾测试 guest
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
// 以 NDK bionic 静态链接构建（-static），在 16KB 宿主页的 Android 模拟器 App 域内运行；
// 覆盖 zd_sv 的路径类 syscall 翻译、信号/execve 与根目录钳制。
// 编译为 -DSMOKE16_EXEC_TARGET 时作为 execve 目标程序。
// 许可见仓库根 LICENSE（保留所有权利）。
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#ifdef SMOKE16_EXEC_TARGET
int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("EXEC16_OK\n");
    return 0;
}
#else
static int fails;
static void check(const char *what, int ok)
{
    int e = errno;
    printf("%s %s errno=%d\n", ok ? "PASS" : "FAIL", what, ok ? 0 : e);
    if (!ok) fails++;
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    long pagesz = sysconf(_SC_PAGESIZE);
    printf("SMOKE16_START uid=%d pagesz=%ld\n", (int)getuid(), pagesz);

    int fd = open("/tmp/zd16_file", O_CREAT | O_TRUNC | O_RDWR, 0644);
    check("openat_creat", fd >= 0);
    if (fd >= 0) {
        check("write", write(fd, "ZD16", 4) == 4);
        close(fd);
    }

    char buf[64];
    memset(buf, 0, sizeof(buf));
    fd = open("/tmp/zd16_file", O_RDONLY);
    int n = fd >= 0 ? (int)read(fd, buf, 3) : -1;
    if (fd >= 0) close(fd);
    check("openat_read", n == 3 && memcmp(buf, "ZD1", 3) == 0);

    struct stat st;
    memset(&st, 0, sizeof(st));
    check("stat_abs", stat("/tmp/zd16_file", &st) == 0 && st.st_size == 4);
    memset(&st, 0, sizeof(st));
    check("newfstatat_abs", fstatat(AT_FDCWD, "/etc/zd16_marker", &st, 0) == 0);

    mkdir("/tmp/zd16_dir", 0755);
    unlink("/tmp/zd16_dir/l");
    unlink("/tmp/zd16_dir/l2");
    unlink("/tmp/zd16_dir/h");
    check("symlinkat", symlink("/tmp/zd16_file", "/tmp/zd16_dir/l") == 0);
    memset(buf, 0, sizeof(buf));
    ssize_t rl = readlink("/tmp/zd16_dir/l", buf, sizeof(buf) - 1);
    check("readlinkat", rl == (ssize_t)strlen("/tmp/zd16_file") &&
                        strcmp(buf, "/tmp/zd16_file") == 0);
    check("renameat", rename("/tmp/zd16_dir/l", "/tmp/zd16_dir/l2") == 0);
    errno = 0;
    int lr = link("/tmp/zd16_file", "/tmp/zd16_dir/h");
    if (lr == 0) {
        check("linkat", 1);
    } else if (errno == EACCES || errno == EPERM) {
        printf("PASS linkat_policy_denied errno=%d\n", errno);
    } else {
        check("linkat", 0);
    }
    errno = 0;
    check("faccessat", access("/tmp/zd16_file", F_OK) == 0);
#ifdef __NR_faccessat2
    errno = 0;
    long a2 = syscall(__NR_faccessat2, AT_FDCWD, "/tmp/zd16_file", F_OK, 0);
    int a2e = errno;
    if (a2 == 0 || a2e == ENOSYS || a2e == EPERM || a2e == EACCES) {
        printf("PASS faccessat2_graceful rc=%ld errno=%d\n", a2, a2e);
    } else {
        errno = a2e;
        check("faccessat2", 0);
    }
#endif
    errno = 0;
    check("fchmodat", chmod("/tmp/zd16_file", 0600) == 0);
#ifdef __NR_fchmodat2
    errno = 0;
    long f2 = syscall(__NR_fchmodat2, AT_FDCWD, "/tmp/zd16_file", 0600, 0);
    int f2e = errno;
    if (f2 == 0 || f2e == ENOSYS || f2e == EPERM || f2e == EACCES) {
        printf("PASS fchmodat2_graceful rc=%ld errno=%d\n", f2, f2e);
    } else {
        errno = f2e;
        check("fchmodat2", 0);
    }
#endif
    struct timespec ts[2] = { { 1700000000, 0 }, { 1700000000, 0 } };
    check("utimensat", utimensat(AT_FDCWD, "/tmp/zd16_file", ts, 0) == 0);
#ifdef __NR_statx
    struct statx sx;
    memset(&sx, 0, sizeof(sx));
    check("statx", syscall(__NR_statx, AT_FDCWD, "/tmp/zd16_file", 0,
                           STATX_SIZE, &sx) == 0 && sx.stx_size == 4);
#endif

    check("chdir_abs", chdir("/tmp/zd16_dir") == 0);
    char cwd[256];
    memset(cwd, 0, sizeof(cwd));
    check("getcwd_dir", getcwd(cwd, sizeof(cwd)) != NULL &&
                        strcmp(cwd, "/tmp/zd16_dir") == 0);
    check("chdir_root", chdir("/") == 0);
    memset(cwd, 0, sizeof(cwd));
    check("getcwd_root", getcwd(cwd, sizeof(cwd)) != NULL &&
                         strcmp(cwd, "/") == 0);

    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = SIG_IGN;
    check("rt_sigaction", sigaction(SIGUSR1, &sa, NULL) == 0);
    sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR1);
    check("rt_sigprocmask", sigprocmask(SIG_BLOCK, &set, NULL) == 0);
    sigprocmask(SIG_UNBLOCK, &set, NULL);

    int cfd = open("/../etc/zd16_marker", O_RDONLY);
    check("root_clamp_ok", cfd >= 0);
    if (cfd >= 0) close(cfd);
    int bad = open("/../../definitely_not_here_zd16", O_RDONLY);
    check("root_clamp_missing", bad < 0);

    unlink("/tmp/zd16_dir/h");
    unlink("/tmp/zd16_dir/l2");
    rmdir("/tmp/zd16_dir");
    unlink("/tmp/zd16_file");

    if (fails == 0) {
        printf("SMOKE16_OK\n");
        fflush(stdout);
        char *nargv[] = { "/bin/exec16", NULL };
        char *nenvp[] = { NULL };
        execve("/bin/exec16", nargv, nenvp);
        printf("FAIL exec16 errno=%d\n", errno);
        return 2;
    }
    printf("SMOKE16_FAIL fails=%d\n", fails);
    return 1;
}
#endif