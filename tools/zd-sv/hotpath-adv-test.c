// 证道终端第一方原型 · zd_sv 热路径快速解析对抗回归（仅测试用）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 用途：在真实 App 域 guest 进程内验证 v2 openat2 快速路径及其回退：
// 改名、删除、软链接变更、bind、相对 dirfd、多线程、越界路径、错误与 EFAULT。
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

static int g_checks;
static int g_fails;

static void check(const char *name, int ok, const char *detail)
{
    g_checks++;
    if (ok) {
        printf("HOTPATH_PASS %s\n", name);
    } else {
        g_fails++;
        printf("HOTPATH_FAIL %s %s\n", name, detail ? detail : "");
    }
}

static int write_file(const char *path, const char *text)
{
    int fd = open(path, O_CREAT | O_TRUNC | O_WRONLY | O_CLOEXEC, 0600);
    if (fd < 0) return -1;
    size_t len = strlen(text);
    ssize_t n = write(fd, text, len);
    int cr = close(fd);
    return (n == (ssize_t)len && cr == 0) ? 0 : -1;
}

static int read_file_eq(const char *path, const char *want)
{
    char buf[128];
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    ssize_t n = read(fd, buf, sizeof(buf) - 1);
    close(fd);
    if (n < 0) return 0;
    buf[n] = 0;
    return strcmp(buf, want) == 0;
}

struct thread_arg {
    int id;
    int fails;
    int checks;
};

static void tcheck(struct thread_arg *a, const char *name, int ok)
{
    a->checks++;
    if (!ok) {
        a->fails++;
        printf("HOTPATH_FAIL mt_%d_%s\n", a->id, name);
    }
}

static void *worker(void *arg)
{
    struct thread_arg *a = (struct thread_arg *)arg;
    char dir[128], sub[160], file[192], file2[192], link[192];
    snprintf(dir, sizeof(dir), "/tmp/zd_hot_adv/mt%d", a->id);
    snprintf(sub, sizeof(sub), "%s/sub", dir);
    snprintf(file, sizeof(file), "%s/f", sub);
    snprintf(file2, sizeof(file2), "%s/f2", sub);
    snprintf(link, sizeof(link), "%s/l", sub);
    if (mkdir(dir, 0700) != 0) { tcheck(a, "mkdir_dir", 0); return NULL; }
    if (mkdir(sub, 0700) != 0) { tcheck(a, "mkdir_sub", 0); return NULL; }
    for (int i = 0; i < 120; i++) {
        char want[32], got[32];
        snprintf(want, sizeof(want), "v%d", i);
        int fd = open(file, O_CREAT | O_TRUNC | O_WRONLY | O_CLOEXEC, 0600);
        if (fd < 0) { tcheck(a, "create", 0); break; }
        ssize_t wn = write(fd, want, strlen(want));
        close(fd);
        if (wn != (ssize_t)strlen(want)) { tcheck(a, "write", 0); break; }
        struct stat st;
        if (stat(file, &st) != 0 || !S_ISREG(st.st_mode) || st.st_size != (off_t)strlen(want)) {
            tcheck(a, "fast_stat", 0); break;
        }
        if (rename(file, file2) != 0) { tcheck(a, "rename", 0); break; }
        if (stat(file, &st) != -1 || errno != ENOENT) { tcheck(a, "renamed_old_enoent", 0); break; }
        fd = open(file2, O_RDONLY | O_CLOEXEC);
        if (fd < 0) { tcheck(a, "open_renamed", 0); break; }
        ssize_t rn = read(fd, got, sizeof(got) - 1);
        close(fd);
        if (rn < 0) { tcheck(a, "read_renamed", 0); break; }
        got[rn] = 0;
        if (strcmp(got, want) != 0) { tcheck(a, "renamed_content", 0); break; }
        unlink(link);
        if (symlink("f2", link) != 0) { tcheck(a, "symlink", 0); break; }
        char lbuf[32];
        ssize_t ln = readlink(link, lbuf, sizeof(lbuf) - 1);
        if (ln != 2 || memcmp(lbuf, "f2", 2) != 0) { tcheck(a, "readlink_link", 0); break; }
        if (!read_file_eq(link, want)) { tcheck(a, "open_via_link", 0); break; }
        if (rename(file2, file) != 0) { tcheck(a, "rename_back", 0); break; }
        if (stat(link, &st) != -1 || errno != ENOENT) { tcheck(a, "link_stale_after_rename", 0); break; }
        if (unlink(link) != 0 || symlink("f", link) != 0) { tcheck(a, "symlink_relink", 0); break; }
        if (!read_file_eq(link, want)) { tcheck(a, "open_via_relinked", 0); break; }
        if (unlink(file) != 0) { tcheck(a, "unlink", 0); break; }
        if (stat(file, &st) != -1 || errno != ENOENT) { tcheck(a, "deleted_enoent", 0); break; }
        unlink(link);
        a->checks++;
    }
    unlink(file);
    unlink(file2);
    unlink(link);
    rmdir(sub);
    rmdir(dir);
    return NULL;
}

static void remove_tree(const char *path)
{
    DIR *d = opendir(path);
    if (d) {
        struct dirent *de;
        while ((de = readdir(d)) != NULL) {
            if (strcmp(de->d_name, ".") == 0 || strcmp(de->d_name, "..") == 0) continue;
            char child[512];
            snprintf(child, sizeof(child), "%s/%s", path, de->d_name);
            struct stat st;
            if (lstat(child, &st) == 0 && S_ISDIR(st.st_mode)) {
                remove_tree(child);
            } else {
                unlink(child);
            }
        }
        closedir(d);
    }
    rmdir(path);
}

int main(void)
{
    char p[256], q[256], r[256], l[256], s[256];
    struct stat st;

    remove_tree("/tmp/zd_hot_adv");
    if (mkdir("/tmp/zd_hot_adv", 0700) != 0) {
        printf("HOTPATH_FAIL setup_mkdir errno=%d\n", errno);
        printf("HOTPATH_ADV_FAILS=1\n");
        return 1;
    }

    /* 1) 快路径基本语义：open/stat/lstat/readlink 与特殊 flags */
    snprintf(p, sizeof(p), "/tmp/zd_hot_adv/file.txt");
    snprintf(q, sizeof(q), "/tmp/zd_hot_adv/other.txt");
    snprintf(l, sizeof(l), "/tmp/zd_hot_adv/link");
    check("fast_write", write_file(p, "alpha") == 0, NULL);
    check("fast_open_read", read_file_eq(p, "alpha"), NULL);
    check("fast_stat", stat(p, &st) == 0 && S_ISREG(st.st_mode) && st.st_size == 5, NULL);
    check("fast_lstat", lstat(p, &st) == 0 && S_ISREG(st.st_mode), NULL);
    check("fast_creat_excl_fail", open(p, O_CREAT | O_EXCL | O_WRONLY, 0600) == -1 && errno == EEXIST, NULL);
    check("fast_dot_component", stat("/tmp/zd_hot_adv/./file.txt", &st) == 0, NULL);
    check("fast_dotdot_component", stat("/tmp/zd_hot_adv/../zd_hot_adv/file.txt", &st) == 0, NULL);
    check("fast_double_slash", stat("/tmp//zd_hot_adv//file.txt", &st) == 0, NULL);
    int ts_rc = stat("/tmp/zd_hot_adv/file.txt/", &st);
    int ts_err = errno;
    printf("HOTPATH_INFO trailing_slash_legacy_parity rc=%d errno=%d\n", ts_rc, ts_err);
    /* 冻结版 zd_sv 的词法归一化会去掉尾随斜杠，v1/v2 均返回成功；此处核验快路径不改变既有语义。 */
    check("fast_trailing_slash_legacy_parity", ts_rc == 0 && S_ISREG(st.st_mode), NULL);
    check("fast_root_stat", stat("/", &st) == 0 && S_ISDIR(st.st_mode), NULL);

    /* 2) 软链接变更、dangling、循环、O_NOFOLLOW、O_EXCL */
    check("symlink_create", symlink("file.txt", l) == 0, NULL);
    check("symlink_open_follow", read_file_eq(l, "alpha"), NULL);
    check("symlink_stat_follow", stat(l, &st) == 0 && S_ISREG(st.st_mode), NULL);
    check("symlink_lstat_link", lstat(l, &st) == 0 && S_ISLNK(st.st_mode), NULL);
    check("symlink_readlink", ({
        char b[32];
        ssize_t n = readlink(l, b, sizeof(b) - 1);
        n == 8 && memcmp(b, "file.txt", 8) == 0;
    }), NULL);
    check("symlink_o_nofollow", open(l, O_RDONLY | O_NOFOLLOW) == -1 && errno == ELOOP, NULL);
    check("symlink_o_excl", open(l, O_CREAT | O_EXCL | O_RDONLY, 0600) == -1 && errno == EEXIST, NULL);
    check("symlink_change_target", write_file(q, "beta") == 0 &&
          unlink(l) == 0 && symlink("other.txt", l) == 0 && read_file_eq(l, "beta"), NULL);
    check("symlink_to_regular", unlink(l) == 0 && write_file(l, "plain") == 0 &&
          lstat(l, &st) == 0 && !S_ISLNK(st.st_mode) && read_file_eq(l, "plain"), NULL);
    check("readlink_nonsymlink_einval", ({
        char b[32];
        ssize_t n = readlink(l, b, sizeof(b));
        n == -1 && errno == EINVAL;
    }), NULL);
    check("symlink_dangling_setup", unlink(l) == 0 && symlink("missing.txt", l) == 0, NULL);
    check("symlink_dangling_open_enoent", open(l, O_RDONLY) == -1 && errno == ENOENT, NULL);
    check("symlink_dangling_stat_enoent", stat(l, &st) == -1 && errno == ENOENT, NULL);
    check("symlink_dangling_lstat_ok", lstat(l, &st) == 0 && S_ISLNK(st.st_mode), NULL);
    check("symlink_loop_setup", ({
        snprintf(q, sizeof(q), "/tmp/zd_hot_adv/loop2");
        unlink(l) == 0 && symlink("loop2", l) == 0 && symlink("link", q) == 0;
    }), NULL);
    check("symlink_loop_open_eloop", open(l, O_RDONLY) == -1 && errno == ELOOP, NULL);
    check("symlink_loop_stat_eloop", stat(l, &st) == -1 && errno == ELOOP, NULL);
    check("symlink_loop_lstat_ok", lstat(l, &st) == 0 && S_ISLNK(st.st_mode), NULL);

    /* 3) 改名 / 删除失效与目录改名 */
    snprintf(p, sizeof(p), "/tmp/zd_hot_adv/d1");
    snprintf(q, sizeof(q), "/tmp/zd_hot_adv/d2");
    snprintf(r, sizeof(r), "/tmp/zd_hot_adv/d1/f");
    snprintf(s, sizeof(s), "/tmp/zd_hot_adv/d2/f");
    snprintf(l, sizeof(l), "/tmp/zd_hot_adv/dlink");
    check("mkdir_d1", mkdir(p, 0700) == 0 && write_file(r, "dirfile") == 0, NULL);
    check("dir_file_fast", read_file_eq(r, "dirfile"), NULL);
    check("dir_rename", rename(p, q) == 0, NULL);
    check("dir_rename_old_enoent", open(r, O_RDONLY) == -1 && errno == ENOENT &&
          stat(r, &st) == -1 && errno == ENOENT, NULL);
    check("dir_rename_new_ok", read_file_eq(s, "dirfile"), NULL);
    check("dir_symlink_ref_change", symlink("d1", l) == 0 &&
          open(l, O_RDONLY) == -1 && stat(l, &st) == -1 && errno == ENOENT &&
          unlink(l) == 0 && symlink("d2", l) == 0 &&
          stat(l, &st) == 0 && S_ISDIR(st.st_mode) &&
          read_file_eq("/tmp/zd_hot_adv/dlink/f", "dirfile"), NULL);
    check("dir_delete", unlink(s) == 0 && rmdir(q) == 0 &&
          open(r, O_RDONLY) == -1 && errno == ENOENT &&
          open(l, O_RDONLY) == -1 && errno == ENOENT, NULL);

    /* 4) bind：/dev/shm、/dev/null、/proc 策略与 bind 路径 */
    snprintf(p, sizeof(p), "/dev/shm/zd_hot_adv_shm_%d", (int)getpid());
    check("bind_shm_create_open", write_file(p, "shmok") == 0 && read_file_eq(p, "shmok"), NULL);
    check("bind_shm_stat", stat(p, &st) == 0 && st.st_size == 5, NULL);
    unlink(p);
    check("bind_dev_null", ({
        int fd = open("/dev/null", O_RDWR | O_CLOEXEC);
        fd >= 0 && write(fd, "x", 1) == 1 && close(fd) == 0;
    }), NULL);
    check("bind_proc_status_allowed", stat("/proc/self/status", &st) == 0 && S_ISREG(st.st_mode), NULL);
    check("bind_proc_attr_denied", open("/proc/self/attr/current", O_RDONLY) == -1 &&
          (errno == ENOENT || errno == EACCES), NULL);
    check("bind_dotdot_back_to_root", stat("/dev/../etc/debian_version", &st) == 0, NULL);

    /* 5) 相对 dirfd：openat/fstatat/readlinkat 与 dirfd 内的 symlink/.. */
    snprintf(p, sizeof(p), "/tmp/zd_hot_adv/rel");
    mkdir(p, 0700);
    snprintf(q, sizeof(q), "%s/f", p);
    write_file(q, "relfile");
    snprintf(l, sizeof(l), "%s/l", p);
    symlink("f", l);
    int dfd = open(p, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    check("dirfd_open", dfd >= 0, NULL);
    if (dfd >= 0) {
        int fd = openat(dfd, "f", O_RDONLY | O_CLOEXEC);
        check("dirfd_openat_read", fd >= 0, NULL);
        if (fd >= 0) close(fd);
        check("dirfd_fstatat", fstatat(dfd, "f", &st, 0) == 0 && st.st_size == 7, NULL);
        check("dirfd_lstat_link", fstatat(dfd, "l", &st, AT_SYMLINK_NOFOLLOW) == 0 && S_ISLNK(st.st_mode), NULL);
        char b[16];
        ssize_t n = readlinkat(dfd, "l", b, sizeof(b) - 1);
        check("dirfd_readlinkat", n == 1 && b[0] == 'f', NULL);
        fd = openat(dfd, "l", O_RDONLY | O_CLOEXEC);
        check("dirfd_openat_symlink", fd >= 0, NULL);
        if (fd >= 0) close(fd);
        check("dirfd_relative_dotdot", ({
            int fd2 = openat(dfd, "../rel/f", O_RDONLY | O_CLOEXEC);
            int ok = fd2 >= 0;
            if (fd2 >= 0) close(fd2);
            ok;
        }), NULL);
        check("dirfd_symlink_change", unlink(l) == 0 && symlink("missing", l) == 0 &&
              openat(dfd, "l", O_RDONLY) == -1 && errno == ENOENT, NULL);
        unlink(l);
        close(dfd);
    }

    /* 6) 越界/宿主哨兵与长路径；符号链接逃逸必须被钳制/拒绝 */
    check("escape_dotdot_guard_enoent", open("/../zd_sv_escape_guard", O_RDONLY) == -1 &&
          errno == ENOENT && stat("/../zd_sv_escape_guard", &st) == -1 && errno == ENOENT, NULL);
    check("escape_many_dotdot_clamped", stat("/../../../../../../etc/debian_version", &st) == 0, NULL);
    check("escape_host_path_enoent", open("/system/build.prop", O_RDONLY) == -1 &&
          errno == ENOENT, NULL);
    snprintf(l, sizeof(l), "/tmp/zd_hot_adv/esc_link");
    unlink(l);
    symlink("../../../../../../zd_sv_escape_guard", l);
    check("escape_symlink_guard_enoent", open(l, O_RDONLY) == -1 && errno == ENOENT &&
          stat(l, &st) == -1 && errno == ENOENT, NULL);
    unlink(l);
    symlink("/system/build.prop", l);
    check("escape_symlink_abs_host_enoent", open(l, O_RDONLY) == -1 && errno == ENOENT, NULL);
    unlink(l);
    char longp[600];
    memset(longp, 'a', sizeof(longp) - 1);
    longp[0] = '/';
    longp[sizeof(longp) - 1] = 0;
    check("escape_long_component_enametoolong", open(longp, O_RDONLY) == -1 &&
          (errno == ENAMETOOLONG || errno == ENOENT), NULL);
    snprintf(longp, sizeof(longp), "/tmp/zd_hot_adv/");
    size_t base = strlen(longp);
    for (int i = 0; i < 40 && base + 2 < sizeof(longp); i++) {
        strcat(longp, "x/");
    }
    check("escape_deep_missing_enoent", stat(longp, &st) == -1 &&
          (errno == ENOENT || errno == ENAMETOOLONG), NULL);

    /* 7) 错误 guest 指针 EFAULT（快速 stat/readlink/open 路径） */
    snprintf(p, sizeof(p), "/dev/null");
    check("badptr_stat_efault", fstatat(AT_FDCWD, p, (struct stat *)(uintptr_t)1, 0) == -1 &&
          errno == EFAULT, NULL);
    snprintf(p, sizeof(p), "/tmp/zd_hot_adv/symlink_target");
    snprintf(q, sizeof(q), "/tmp/zd_hot_adv/badptr_link");
    unlink(q);
    symlink("symlink_target", q);
    check("badptr_readlink_efault", readlink(q, (char *)(uintptr_t)1, 16) == -1 &&
          errno == EFAULT, NULL);
    check("badptr_open_efault", open((const char *)(uintptr_t)1, O_RDONLY) == -1 &&
          errno == EFAULT, NULL);

    /* 8) 多线程并发快速路径 + 改名/删除/软链接变更 */
    {
        pthread_t th[8];
        struct thread_arg args[8];
        for (int i = 0; i < 8; i++) {
            memset(&args[i], 0, sizeof(args[i]));
            args[i].id = i;
            if (pthread_create(&th[i], NULL, worker, &args[i]) != 0) {
                args[i].fails++;
                args[i].checks++;
            }
        }
        for (int i = 0; i < 8; i++) pthread_join(th[i], NULL);
        int tf = 0, tc = 0;
        for (int i = 0; i < 8; i++) { tf += args[i].fails; tc += args[i].checks; }
        g_checks += tc;
        g_fails += tf;
        printf("HOTPATH_MT checks=%d fails=%d\n", tc, tf);
    }

    /* 清理测试目录 */
    remove_tree("/tmp/zd_hot_adv");
    printf("HOTPATH_ADV_CHECKS=%d\n", g_checks);
    printf("HOTPATH_ADV_FAILS=%d\n", g_fails);
    printf(g_fails == 0 ? "HOTPATH_ADV_OK\n" : "HOTPATH_ADV_BAD\n");
    return g_fails == 0 ? 0 : 1;
}