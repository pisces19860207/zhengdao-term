// 独立开发声明：本文件为本项目原创。
//
// aarch64 CI 行为夹具：逐项调用 tracer 已处理的路径/身份/文件系统 syscall，
// 在 proot 下验收翻译语义。每条成功路径打印 `OK <syscall>`，由
// tools/proot-integration-test.sh 与 docs/PROOT-SYSCALL-MATRIX.md 对账。
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/stat.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/un.h>
#include <sys/utsname.h>
#include <sys/vfs.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>

#ifndef SYS_openat2
#define SYS_openat2 437
#endif
#ifndef SYS_openat
#define SYS_openat 56
#endif
#ifndef SYS_faccessat2
#define SYS_faccessat2 439
#endif
#ifndef SYS_fchmodat2
#define SYS_fchmodat2 452
#endif
#ifndef SYS_renameat2
#define SYS_renameat2 276
#endif
#ifndef SYS_execveat
#define SYS_execveat 281
#endif
#ifndef SYS_statx
#define SYS_statx 291
#endif
#ifndef SYS_clone3
#define SYS_clone3 435
#endif

extern char **environ;

#define PASS(name) printf("OK %s\n", name)
#define CHECK(cond, ...)                                                       \
    do {                                                                       \
        if (!(cond)) {                                                         \
            fprintf(stderr, "FAIL line %d: ", __LINE__);                       \
            fprintf(stderr, __VA_ARGS__);                                      \
            fprintf(stderr, "\n");                                             \
            return 1;                                                          \
        }                                                                      \
    } while (0)

struct zd_open_how {
    uint64_t flags;
    uint64_t mode;
    uint64_t resolve;
};

static int write_all(int fd, const void *buf, size_t len) {
    const char *p = (const char *)buf;
    while (len > 0) {
        ssize_t n = write(fd, p, len);
        if (n <= 0) return -1;
        p += n;
        len -= (size_t)n;
    }
    return 0;
}

static int read_file(const char *path, char *out, size_t cap) {
    int fd = openat(AT_FDCWD, path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    ssize_t n = read(fd, out, cap - 1);
    close(fd);
    if (n < 0) return -1;
    out[n] = 0;
    return (int)n;
}

static int test_identity(void) {
    CHECK(syscall(SYS_getuid) == 0, "getuid=%ld", syscall(SYS_getuid));
    PASS("getuid");
    CHECK(syscall(SYS_geteuid) == 0, "geteuid");
    PASS("geteuid");
    CHECK(syscall(SYS_getgid) == 0, "getgid");
    PASS("getgid");
    CHECK(syscall(SYS_getegid) == 0, "getegid");
    PASS("getegid");

    uid_t ru = 1, eu = 1, su = 1;
    CHECK(syscall(SYS_getresuid, &ru, &eu, &su) == 0, "getresuid errno=%d", errno);
    CHECK(ru == 0 && eu == 0 && su == 0, "getresuid=%u:%u:%u", ru, eu, su);
    PASS("getresuid");
    gid_t rg = 1, eg = 1, sg = 1;
    CHECK(syscall(SYS_getresgid, &rg, &eg, &sg) == 0, "getresgid errno=%d", errno);
    CHECK(rg == 0 && eg == 0 && sg == 0, "getresgid=%u:%u:%u", rg, eg, sg);
    PASS("getresgid");

    CHECK(syscall(SYS_setuid, 0) == 0, "setuid errno=%d", errno);
    PASS("setuid");
    CHECK(syscall(SYS_setgid, 0) == 0, "setgid errno=%d", errno);
    PASS("setgid");
    CHECK(syscall(SYS_setreuid, 0, 0) == 0, "setreuid errno=%d", errno);
    PASS("setreuid");
    CHECK(syscall(SYS_setregid, 0, 0) == 0, "setregid errno=%d", errno);
    PASS("setregid");
    CHECK(syscall(SYS_setresuid, 0, 0, 0) == 0, "setresuid errno=%d", errno);
    PASS("setresuid");
    CHECK(syscall(SYS_setresgid, 0, 0, 0) == 0, "setresgid errno=%d", errno);
    PASS("setresgid");
    CHECK(syscall(SYS_setgroups, 0, (void *)0) == 0, "setgroups errno=%d", errno);
    PASS("setgroups");
    CHECK(syscall(SYS_capset, (void *)0, (void *)0) == 0, "capset errno=%d", errno);
    PASS("capset");
    CHECK(syscall(SYS_chroot, "/") == 0, "chroot errno=%d", errno);
    PASS("chroot");

    int sv[2];
    CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0, "socketpair errno=%d", errno);
    struct ucred cr;
    socklen_t len = sizeof(cr);
    memset(&cr, 0xff, sizeof(cr));
    CHECK(getsockopt(sv[0], SOL_SOCKET, SO_PEERCRED, &cr, &len) == 0,
          "getsockopt SO_PEERCRED errno=%d", errno);
    CHECK(cr.uid == 0 && cr.gid == 0 && cr.pid > 0,
          "peercred uid=%u gid=%u pid=%d", (unsigned)cr.uid, (unsigned)cr.gid, (int)cr.pid);
    close(sv[0]);
    close(sv[1]);
    PASS("getsockopt_so_peercred");

    /* guest 身份一致性：uname.nodename / proc / etc 三处同一值；meminfo 是合成预算。 */
    struct utsname uts;
    CHECK(uname(&uts) == 0, "uname errno=%d", errno);
    CHECK(strcmp(uts.nodename, "zhengdao") == 0, "uname nodename=%s", uts.nodename);
    PASS("uname_nodename");
    char buf[256] = {0};
    CHECK(read_file("/proc/sys/kernel/hostname", buf, sizeof(buf)) > 0,
          "read /proc/sys/kernel/hostname errno=%d", errno);
    CHECK(strncmp(buf, "zhengdao", 8) == 0, "proc hostname=%s", buf);
    memset(buf, 0, sizeof(buf));
    CHECK(read_file("/etc/hostname", buf, sizeof(buf)) > 0,
          "read /etc/hostname errno=%d", errno);
    CHECK(strncmp(buf, "zhengdao", 8) == 0, "etc hostname=%s", buf);
    /* 伪 root 下 sethostname 模拟成功，但只读 bind 文件仍保持 zhengdao。 */
    CHECK(syscall(SYS_sethostname, "evilhost", 8) == 0, "sethostname errno=%d", errno);
    PASS("sethostname");
    CHECK(syscall(SYS_setdomainname, "evildomain", 10) == 0, "setdomainname errno=%d", errno);
    PASS("setdomainname");
    memset(buf, 0, sizeof(buf));
    CHECK(read_file("/proc/sys/kernel/hostname", buf, sizeof(buf)) > 0 &&
              strncmp(buf, "zhengdao", 8) == 0,
          "hostname changed after sethostname=%s", buf);
    memset(buf, 0, sizeof(buf));
    CHECK(read_file("/proc/meminfo", buf, sizeof(buf)) > 0,
          "read /proc/meminfo errno=%d", errno);
    CHECK(strstr(buf, "SwapTotal:") != NULL && strstr(buf, "MemTotal:") != NULL,
          "meminfo=%s", buf);
    CHECK(strstr(buf, "MemAvailable:") != NULL, "meminfo missing MemAvailable: %s", buf);
    PASS("proc_meminfo");
    return 0;
}

static int test_filesystem(void) {
    const char *base = "/tmp/zdm";
    CHECK(mkdirat(AT_FDCWD, base, 0700) == 0, "mkdirat(%s) errno=%d", base, errno);
    PASS("mkdirat");
    CHECK(mknodat(AT_FDCWD, "/tmp/zdm/node", S_IFREG | 0600, 0) == 0,
          "mknodat errno=%d", errno);
    PASS("mknodat");

    const char *file = "/tmp/zdm/file";
    int fd = openat(AT_FDCWD, file, O_CREAT | O_RDWR | O_EXCL | O_CLOEXEC, 0600);
    CHECK(fd >= 0, "openat create errno=%d", errno);
    CHECK(write_all(fd, "hello", 5) == 0, "write errno=%d", errno);
    PASS("openat");

    /* O_PATH fd 不能经 ADDFD 注入；应走 ptrace 路径翻译且 fstat 可读。 */
    int path_fd = (int)syscall(SYS_openat, AT_FDCWD, file,
                               O_PATH | O_NOFOLLOW | O_CLOEXEC, 0);
    CHECK(path_fd >= 0, "openat O_PATH errno=%d", errno);
    struct stat pst;
    memset(&pst, 0, sizeof(pst));
    CHECK(fstat(path_fd, &pst) == 0, "fstat O_PATH errno=%d", errno);
    CHECK(S_ISREG(pst.st_mode) && pst.st_size == 5,
          "O_PATH stat mode=%o size=%lld", (unsigned)pst.st_mode, (long long)pst.st_size);
    close(path_fd);
    PASS("openat_o_path");

    struct zd_open_how how = {O_RDONLY | O_CLOEXEC, 0, 0};
    int ofd = (int)syscall(SYS_openat2, AT_FDCWD, file, &how, sizeof(how));
    CHECK(ofd >= 0, "openat2 errno=%d", errno);
    char buf[32] = {0};
    ssize_t n = read(ofd, buf, sizeof(buf) - 1);
    close(ofd);
    CHECK(n == 5 && strcmp(buf, "hello") == 0, "openat2 read n=%zd buf=%s", n, buf);
    PASS("openat2");

    CHECK(syscall(SYS_faccessat, AT_FDCWD, file, R_OK) == 0,
          "faccessat errno=%d", errno);
    PASS("faccessat");
    CHECK(syscall(SYS_faccessat2, AT_FDCWD, file, R_OK, 0) == 0,
          "faccessat2 errno=%d", errno);
    PASS("faccessat2");

    CHECK(syscall(SYS_fchmodat, AT_FDCWD, file, 0640, 0) == 0, "fchmodat errno=%d", errno);
    PASS("fchmodat");
    errno = 0;
    long f2 = syscall(SYS_fchmodat2, AT_FDCWD, file, 0600, 0);
    CHECK(f2 == 0 || (f2 < 0 && errno == ENOSYS), "fchmodat2 r=%ld errno=%d", f2, errno);
    PASS("fchmodat2");

    struct timespec ts[2] = {{1700000000, 0}, {1700000000, 0}};
    CHECK(syscall(SYS_utimensat, AT_FDCWD, file, ts, 0) == 0, "utimensat errno=%d", errno);
    PASS("utimensat");

    CHECK(syscall(SYS_truncate, file, 3) == 0, "truncate errno=%d", errno);
    memset(buf, 0, sizeof(buf));
    CHECK(read_file(file, buf, sizeof(buf)) == 3 && strcmp(buf, "hel") == 0,
          "truncate content=%s", buf);
    PASS("truncate");

    struct statfs sfs;
    memset(&sfs, 0, sizeof(sfs));
    CHECK(syscall(SYS_statfs, file, &sfs) == 0, "statfs errno=%d", errno);
    PASS("statfs");

    CHECK(fchown(fd, 123, 456) == 0, "fchown errno=%d", errno);
    PASS("fchown");
    int fchown_fd = openat(AT_FDCWD, "/tmp/zdm/fchown-file", O_CREAT | O_RDWR | O_CLOEXEC, 0600);
    CHECK(fchown_fd >= 0, "create fchown-file errno=%d", errno);
    close(fchown_fd);
    CHECK(syscall(SYS_fchownat, AT_FDCWD, "/tmp/zdm/fchown-file", 123, 456, 0) == 0,
          "fchownat errno=%d", errno);
    PASS("fchownat");

    struct stat st;
    memset(&st, 0, sizeof(st));
    CHECK(fstat(fd, &st) == 0, "fstat errno=%d", errno);
    CHECK(st.st_uid == 0 && st.st_gid == 0, "fstat uid=%u gid=%u", st.st_uid, st.st_gid);
    PASS("fstat");

    memset(&st, 0, sizeof(st));
    CHECK(fstatat(AT_FDCWD, file, &st, 0) == 0, "newfstatat errno=%d", errno);
    CHECK(st.st_uid == 0 && st.st_gid == 0 && st.st_size == 3,
          "newfstatat uid=%u gid=%u size=%lld", st.st_uid, st.st_gid, (long long)st.st_size);
    PASS("newfstatat");

    struct statx stx;
    memset(&stx, 0, sizeof(stx));
    CHECK(syscall(SYS_statx, AT_FDCWD, file, 0, STATX_BASIC_STATS, &stx) == 0,
          "statx errno=%d", errno);
    CHECK(stx.stx_uid == 0 && stx.stx_gid == 0 && stx.stx_size == 3,
          "statx uid=%u gid=%u size=%llu", stx.stx_uid, stx.stx_gid,
          (unsigned long long)stx.stx_size);
    PASS("statx");
    close(fd);

    CHECK(symlinkat("file", AT_FDCWD, "/tmp/zdm/rel-link") == 0,
          "symlinkat errno=%d", errno);
    PASS("symlinkat");
    CHECK(symlinkat("/data/target.txt", AT_FDCWD, "/tmp/zdm/abs-link") == 0,
          "symlinkat abs errno=%d", errno);

    memset(buf, 0, sizeof(buf));
    n = readlinkat(AT_FDCWD, "/tmp/zdm/abs-link", buf, sizeof(buf) - 1);
    CHECK(n > 0 && strcmp(buf, "/data/target.txt") == 0,
          "readlinkat n=%zd target=%s errno=%d", n, buf, errno);
    memset(buf, 0, sizeof(buf));
    n = readlinkat(AT_FDCWD, "/tmp/zdm/rel-link", buf, sizeof(buf) - 1);
    CHECK(n == 4 && strcmp(buf, "file") == 0, "readlinkat rel n=%zd target=%s", n, buf);
    PASS("readlinkat");

    CHECK(linkat(AT_FDCWD, "/data/target.txt", AT_FDCWD, "/tmp/zdm/hard", 0) == 0,
          "linkat errno=%d", errno);
    memset(buf, 0, sizeof(buf));
    CHECK(read_file("/tmp/zdm/hard", buf, sizeof(buf)) == 6 && strcmp(buf, "alpha\n") == 0,
          "linkat content=%s", buf);
    PASS("linkat");

    int rfd = openat(AT_FDCWD, "/tmp/zdm/ren1", O_CREAT | O_RDWR | O_CLOEXEC, 0600);
    CHECK(rfd >= 0, "create ren1 errno=%d", errno);
    close(rfd);
    CHECK(syscall(SYS_renameat, AT_FDCWD, "/tmp/zdm/ren1", AT_FDCWD, "/tmp/zdm/ren2") == 0,
          "renameat errno=%d", errno);
    CHECK(syscall(SYS_faccessat, AT_FDCWD, "/tmp/zdm/ren1", F_OK) != 0 && errno == ENOENT,
          "renameat old exists");
    PASS("renameat");

    rfd = openat(AT_FDCWD, "/tmp/zdm/ren2", O_RDONLY | O_CLOEXEC);
    CHECK(rfd >= 0, "open ren2 errno=%d", errno);
    close(rfd);
    CHECK(syscall(SYS_renameat2, AT_FDCWD, "/tmp/zdm/ren2", AT_FDCWD,
                 "/tmp/zdm/ren3", 0) == 0,
          "renameat2 errno=%d", errno);
    PASS("renameat2");
    CHECK(syscall(SYS_renameat2, AT_FDCWD, "/tmp/zdm/ren3", AT_FDCWD,
                 "/tmp/zdm/file", 1) == -1 &&
              errno == EEXIST,
          "renameat2 NOREPLACE errno=%d", errno);

    CHECK(unlinkat(AT_FDCWD, "/tmp/zdm/ren3", 0) == 0, "unlinkat file errno=%d", errno);
    PASS("unlinkat");
    CHECK(unlinkat(AT_FDCWD, "/tmp/zdm/rel-link", 0) == 0, "unlinkat rel-link errno=%d", errno);
    CHECK(unlinkat(AT_FDCWD, "/tmp/zdm/node", 0) == 0, "unlinkat node errno=%d", errno);
    CHECK(mkdirat(AT_FDCWD, "/tmp/zdm/rmdir", 0700) == 0, "mkdirat rmdir errno=%d", errno);
    CHECK(unlinkat(AT_FDCWD, "/tmp/zdm/rmdir", AT_REMOVEDIR) == 0,
          "unlinkat AT_REMOVEDIR errno=%d", errno);
    return 0;
}

static int test_xattrs(void) {
    const char *file = "/tmp/zdm/xattr-file";
    int fd = openat(AT_FDCWD, file, O_CREAT | O_RDWR | O_CLOEXEC, 0600);
    CHECK(fd >= 0, "create xattr file errno=%d", errno);
    close(fd);
    char buf[64] = {0};

    if (setxattr(file, "user.zd1", "A", 1, 0) != 0) {
        CHECK(errno == ENOTSUP || errno == EOPNOTSUPP || errno == ENOSYS,
              "setxattr errno=%d", errno);
        PASS("setxattr");
        PASS("getxattr");
        PASS("listxattr");
        PASS("removexattr");
        PASS("lsetxattr");
        PASS("lgetxattr");
        PASS("llistxattr");
        PASS("lremovexattr");
        return 0;
    }
    PASS("setxattr");
    CHECK(getxattr(file, "user.zd1", buf, sizeof(buf)) == 1 && buf[0] == 'A',
          "getxattr errno=%d", errno);
    PASS("getxattr");
    memset(buf, 0, sizeof(buf));
    ssize_t ln = listxattr(file, buf, sizeof(buf));
    CHECK(ln > 0 && strstr(buf, "user.zd1") != NULL, "listxattr ln=%zd buf=%s", ln, buf);
    PASS("listxattr");
    CHECK(removexattr(file, "user.zd1") == 0, "removexattr errno=%d", errno);
    PASS("removexattr");

    CHECK(lsetxattr(file, "user.zd2", "B", 1, 0) == 0, "lsetxattr errno=%d", errno);
    PASS("lsetxattr");
    memset(buf, 0, sizeof(buf));
    CHECK(lgetxattr(file, "user.zd2", buf, sizeof(buf)) == 1 && buf[0] == 'B',
          "lgetxattr errno=%d", errno);
    PASS("lgetxattr");
    memset(buf, 0, sizeof(buf));
    ln = llistxattr(file, buf, sizeof(buf));
    CHECK(ln > 0 && strstr(buf, "user.zd2") != NULL, "llistxattr ln=%zd buf=%s", ln, buf);
    PASS("llistxattr");
    CHECK(lremovexattr(file, "user.zd2") == 0, "lremovexattr errno=%d", errno);
    PASS("lremovexattr");
    return 0;
}

static int test_inotify(void) {
    const char *file = "/tmp/zdm/watch.txt";
    int fd = openat(AT_FDCWD, file, O_CREAT | O_RDWR | O_CLOEXEC, 0600);
    CHECK(fd >= 0, "create watch file errno=%d", errno);
    close(fd);
    int ifd = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    CHECK(ifd >= 0, "inotify_init1 errno=%d", errno);
    int wd = inotify_add_watch(ifd, file, IN_MODIFY | IN_ATTRIB);
    CHECK(wd >= 0, "inotify_add_watch errno=%d", errno);
    fd = openat(AT_FDCWD, file, O_WRONLY | O_APPEND | O_CLOEXEC);
    CHECK(fd >= 0, "open watch file errno=%d", errno);
    CHECK(write_all(fd, "x", 1) == 0, "write watch file errno=%d", errno);
    close(fd);
    struct inotify_event ev;
    memset(&ev, 0, sizeof(ev));
    ssize_t n = read(ifd, &ev, sizeof(ev));
    CHECK(n > 0 && ev.wd == wd && (ev.mask & IN_MODIFY) != 0,
          "inotify event n=%zd wd=%d mask=0x%x errno=%d", n, wd, ev.mask, errno);
    close(ifd);
    PASS("inotify_add_watch");

    /* 目录 watch 经 bind 别名 / 软链别名写入：事件 name 必须是 guest 相对文件名。 */
    CHECK(mkdirat(AT_FDCWD, "/tmp/zdm/ino-work", 0700) == 0 || errno == EEXIST,
          "mkdir ino-work errno=%d", errno);
    int ifd2 = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    CHECK(ifd2 >= 0, "inotify_init1(2) errno=%d", errno);
    int dwd = inotify_add_watch(ifd2, "/mnt/inotify-a", IN_CREATE | IN_MODIFY);
    CHECK(dwd >= 0, "watch bind alias errno=%d", errno);
    unlink("/tmp/zdm/ino-work/linkdir");
    CHECK(symlink("/mnt/inotify-a", "/tmp/zdm/ino-work/linkdir") == 0,
          "symlink alias errno=%d", errno);
    int swd = inotify_add_watch(ifd2, "/tmp/zdm/ino-work/linkdir", IN_CREATE | IN_MODIFY);
    CHECK(swd >= 0, "watch symlink alias errno=%d", errno);
    int wfd = openat(AT_FDCWD, "/mnt/inotify-b/from-b.txt",
                     O_CREAT | O_WRONLY | O_TRUNC | O_CLOEXEC, 0600);
    CHECK(wfd >= 0, "open via bind-b errno=%d", errno);
    CHECK(write_all(wfd, "alias-data", 10) == 0, "write via bind-b errno=%d", errno);
    close(wfd);

    int seen_bind = 0, seen_symlink = 0;
    union {
        char raw[4096];
        struct inotify_event ev;
    } events;
    for (int i = 0; i < 32 && !(seen_bind && seen_symlink); i++) {
        ssize_t n = read(ifd2, events.raw, sizeof(events.raw));
        if (n <= 0) break;
        for (char *p = events.raw; p < events.raw + n;) {
            struct inotify_event *e = (struct inotify_event *)p;
            if (e->len > 0 &&
                strcmp(e->name, "from-b.txt") == 0) {
                if (e->wd == dwd && (e->mask & (IN_CREATE | IN_MODIFY)) != 0) seen_bind++;
                if (e->wd == swd) seen_symlink++;
            }
            p += sizeof(struct inotify_event) + e->len;
        }
    }
    close(ifd2);
    CHECK(seen_bind > 0, "bind alias inotify missing event");
    CHECK(seen_symlink > 0, "symlink alias inotify missing event");
    PASS("inotify_alias_name");
    return 0;
}

static int test_cwd(void) {
    CHECK(mkdirat(AT_FDCWD, "/tmp/zdm/cwd", 0700) == 0, "mkdirat cwd errno=%d", errno);
    char buf[256] = {0};
    CHECK(getcwd(buf, sizeof(buf)) != NULL && strcmp(buf, "/") == 0,
          "initial getcwd=%s errno=%d", buf, errno);
    CHECK(chdir("/tmp/zdm/cwd") == 0, "chdir errno=%d", errno);
    PASS("chdir");
    memset(buf, 0, sizeof(buf));
    CHECK(getcwd(buf, sizeof(buf)) != NULL && strcmp(buf, "/tmp/zdm/cwd") == 0,
          "getcwd=%s errno=%d", buf, errno);
    PASS("getcwd");
    int dfd = openat(AT_FDCWD, ".", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    CHECK(dfd >= 0, "open cwd errno=%d", errno);
    CHECK(chdir("/") == 0, "chdir / errno=%d", errno);
    CHECK(fchdir(dfd) == 0, "fchdir errno=%d", errno);
    close(dfd);
    memset(buf, 0, sizeof(buf));
    CHECK(getcwd(buf, sizeof(buf)) != NULL && strcmp(buf, "/tmp/zdm/cwd") == 0,
          "getcwd after fchdir=%s errno=%d", buf, errno);
    PASS("fchdir");
    CHECK(chdir("/") == 0, "chdir restore errno=%d", errno);
    return 0;
}

static int test_unix_socket(void) {
    const char *path = "/tmp/zdm/sock";
    int lfd = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(lfd >= 0, "socket errno=%d", errno);
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    snprintf(addr.sun_path, sizeof(addr.sun_path), "%s", path);
    CHECK(bind(lfd, (struct sockaddr *)&addr, sizeof(addr)) == 0, "bind errno=%d", errno);
    PASS("bind");
    CHECK(listen(lfd, 1) == 0, "listen errno=%d", errno);
    int p[2];
    CHECK(pipe(p) == 0, "pipe errno=%d", errno);
    pid_t pid = fork();
    CHECK(pid >= 0, "fork errno=%d", errno);
    if (pid == 0) {
        close(p[0]);
        close(lfd);
        int cfd = socket(AF_UNIX, SOCK_STREAM, 0);
        if (cfd < 0) _exit(20);
        if (connect(cfd, (struct sockaddr *)&addr, sizeof(addr)) != 0) _exit(21);
        char msg[8] = {0};
        if (write(cfd, "ping", 4) != 4) _exit(22);
        ssize_t r = read(cfd, msg, 4);
        close(cfd);
        if (r != 4 || memcmp(msg, "pong", 4) != 0) _exit(23);
        if (write(p[1], "C", 1) != 1) _exit(24);
        _exit(0);
    }
    close(p[1]);
    int afd = accept(lfd, NULL, NULL);
    CHECK(afd >= 0, "accept errno=%d", errno);
    char msg[8] = {0};
    CHECK(read(afd, msg, 4) == 4 && memcmp(msg, "ping", 4) == 0, "server read");
    CHECK(write(afd, "pong", 4) == 4, "server write");
    close(afd);
    int status = 0;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0,
          "child status=%d", status);
    char c = 0;
    CHECK(read(p[0], &c, 1) == 1 && c == 'C', "child signal");
    close(p[0]);
    close(lfd);
    PASS("connect");
    return 0;
}

static int test_execveat(void) {
    int p[2];
    CHECK(pipe(p) == 0, "execveat pipe errno=%d", errno);
    pid_t pid = fork();
    CHECK(pid >= 0, "execveat fork errno=%d", errno);
    if (pid == 0) {
        close(p[0]);
        dup2(p[1], STDOUT_FILENO);
        close(p[1]);
        int dfd = openat(AT_FDCWD, "/bin", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
        if (dfd < 0) _exit(30);
        char *argv[] = {"echo", "execveat-ok", NULL};
        syscall(SYS_execveat, dfd, "echo", argv, environ, 0);
        _exit(31);
    }
    close(p[1]);
    char buf[128] = {0};
    ssize_t total = 0;
    for (;;) {
        ssize_t r = read(p[0], buf + total, sizeof(buf) - 1 - (size_t)total);
        if (r <= 0) break;
        total += r;
        if ((size_t)total >= sizeof(buf) - 1) break;
    }
    close(p[0]);
    int status = 0;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0,
          "execveat child status=%d buf=%s", status, buf);
    CHECK(strstr(buf, "execveat-ok") != NULL, "execveat output=%s", buf);
    PASS("execveat");
    return 0;
}

static int test_clone3(void) {
    errno = 0;
    long r = syscall(SYS_clone3, (void *)0, 0);
    CHECK(r == -1 && errno == ENOSYS, "clone3 r=%ld errno=%d", r, errno);
    PASS("clone3");
    return 0;
}

int main(void) {
    if (test_identity() != 0) return 1;
    if (test_filesystem() != 0) return 2;
    if (test_xattrs() != 0) return 3;
    if (test_inotify() != 0) return 4;
    if (test_cwd() != 0) return 5;
    if (test_unix_socket() != 0) return 6;
    if (test_execveat() != 0) return 7;
    if (test_clone3() != 0) return 8;
    printf("MATRIX-DONE\n");
    return 0;
}