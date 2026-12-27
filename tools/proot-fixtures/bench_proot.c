// 独立开发声明：本文件为本项目原创。
//
// zd_proot 可复现性能基线夹具（Linux/aarch64 与 Android 真机通用）。
// 场景：单线程 openat+close、stat、readlink、open+read、2000 文件目录遍历、
// fork+exec、4 线程并发 openat。所有时间用 CLOCK_MONOTONIC 在夹具内测量，
// 输出格式固定为：BENCH <name> <ops> <nanoseconds>。
//
// 用法：
//   bench_proot --prepare --root <rootfs>             # 在 rootfs 里生成场景数据
//   bench_proot --noop                                # fork+exec 的目标桩
//   bench_proot --root <rootfs> --exec <fixture-path> # 运行全部场景
//   bench_proot --only <name> ...                     # 只运行指定场景（供逐场景统计）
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
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define BENCH_TREE_DIRS 20
#define BENCH_TREE_FILES 100
#define BENCH_TREE_TOTAL (BENCH_TREE_DIRS * BENCH_TREE_FILES)
#define BENCH_OPEN_OPS 10000
#define BENCH_STAT_OPS 10000
#define BENCH_READLINK_OPS 10000
#define BENCH_READ_OPS 3000
#define BENCH_WALK_PASSES 3
#define BENCH_EXEC_OPS 100
#define BENCH_MT_THREADS 4
#define BENCH_MT_PER_THREAD 3000
#define BENCH_PATH_MAX 4096

static void die(const char *what)
{
    fprintf(stderr, "FAIL %s: %s\n", what, strerror(errno));
    exit(1);
}

static uint64_t now_ns(void)
{
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) {
        die("clock_gettime");
    }
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
}

static void path_join(char *out, size_t cap, const char *root, const char *rel)
{
    size_t n = strlen(root);
    if (n == 0) {
        snprintf(out, cap, "/%s", rel);
    } else if (n == 1 && root[0] == '/') {
        snprintf(out, cap, "/%s", rel);
    } else if (root[n - 1] == '/') {
        snprintf(out, cap, "%s%s", root, rel);
    } else {
        snprintf(out, cap, "%s/%s", root, rel);
    }
}

static void emit(const char *name, uint64_t ops, uint64_t ns)
{
    printf("BENCH %s %llu %llu\n", name,
           (unsigned long long)ops, (unsigned long long)ns);
}

static void write_file(const char *path, const unsigned char *data, size_t len)
{
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) {
        die(path);
    }
    size_t off = 0;
    while (off < len) {
        ssize_t n = write(fd, data + off, len - off);
        if (n <= 0) {
            die("write fixture");
        }
        off += (size_t)n;
    }
    if (close(fd) != 0) {
        die("close fixture");
    }
}

static void prepare_rootfs(const char *root)
{
    char dir[BENCH_PATH_MAX];
    char path[BENCH_PATH_MAX];
    char sub[BENCH_PATH_MAX];

    path_join(dir, sizeof(dir), root, "data");
    if (mkdir(dir, 0755) != 0 && errno != EEXIST) {
        die("mkdir data");
    }
    path_join(path, sizeof(path), root, "data/open.txt");
    write_file(path, (const unsigned char *)"alpha\n", 6);

    path_join(path, sizeof(path), root, "data/read.bin");
    unsigned char page[4096];
    for (size_t i = 0; i < sizeof(page); i++) {
        page[i] = (unsigned char)('a' + (i % 26));
    }
    write_file(path, page, sizeof(page));

    path_join(path, sizeof(path), root, "data/link");
    unlink(path);
    if (symlink("open.txt", path) != 0) {
        die("symlink data/link");
    }

    path_join(dir, sizeof(dir), root, "tree");
    if (mkdir(dir, 0755) != 0 && errno != EEXIST) {
        die("mkdir tree");
    }
    for (int d = 0; d < BENCH_TREE_DIRS; d++) {
        snprintf(sub, sizeof(sub), "tree/d%02d", d);
        path_join(path, sizeof(path), root, sub);
        if (mkdir(path, 0755) != 0 && errno != EEXIST) {
            die("mkdir tree/dNN");
        }
        for (int f = 0; f < BENCH_TREE_FILES; f++) {
            char file[BENCH_PATH_MAX];
            snprintf(file, sizeof(file), "%s/f%03d.txt", path, f);
            write_file(file, (const unsigned char *)"zhengdao\n", 9);
        }
    }
    printf("PREPARED tree_files=%d\n", BENCH_TREE_TOTAL);
}

static void bench_open_close(const char *path)
{
    uint64_t t0, t1;
    int ok = 1;
    t0 = now_ns();
    for (int i = 0; i < BENCH_OPEN_OPS; i++) {
        int fd = open(path, O_RDONLY | O_CLOEXEC);
        if (fd < 0) {
            ok = 0;
            break;
        }
        if (close(fd) != 0) {
            ok = 0;
            break;
        }
    }
    t1 = now_ns();
    if (!ok) {
        die("open_close");
    }
    emit("open_close", BENCH_OPEN_OPS, t1 - t0);
}

static void bench_stat(const char *path)
{
    struct stat st;
    uint64_t t0, t1;
    t0 = now_ns();
    for (int i = 0; i < BENCH_STAT_OPS; i++) {
        if (fstatat(AT_FDCWD, path, &st, 0) != 0) {
            die("fstatat");
        }
    }
    t1 = now_ns();
    emit("stat", BENCH_STAT_OPS, t1 - t0);
}

static void bench_readlink(const char *path)
{
    char buf[256];
    uint64_t t0, t1;
    t0 = now_ns();
    for (int i = 0; i < BENCH_READLINK_OPS; i++) {
        ssize_t n = readlinkat(AT_FDCWD, path, buf, sizeof(buf));
        if (n <= 0) {
            die("readlinkat");
        }
    }
    t1 = now_ns();
    emit("readlink", BENCH_READLINK_OPS, t1 - t0);
}

static void bench_read(const char *path)
{
    unsigned char buf[4096];
    uint64_t t0, t1;
    t0 = now_ns();
    for (int i = 0; i < BENCH_READ_OPS; i++) {
        int fd = open(path, O_RDONLY | O_CLOEXEC);
        if (fd < 0) {
            die("open read.bin");
        }
        ssize_t n = read(fd, buf, sizeof(buf));
        if (n <= 0) {
            die("read read.bin");
        }
        if (close(fd) != 0) {
            die("close read.bin");
        }
    }
    t1 = now_ns();
    emit("open_read_close", BENCH_READ_OPS, t1 - t0);
}

static long walk_dir(const char *dir)
{
    DIR *dp = opendir(dir);
    if (!dp) {
        die(dir);
    }
    long files = 0;
    struct dirent *de;
    while ((de = readdir(dp)) != NULL) {
        if (strcmp(de->d_name, ".") == 0 || strcmp(de->d_name, "..") == 0) {
            continue;
        }
        char child[BENCH_PATH_MAX];
        if (snprintf(child, sizeof(child), "%s/%s", dir, de->d_name) >= (int)sizeof(child)) {
            fprintf(stderr, "FAIL path too long: %s/%s\n", dir, de->d_name);
            exit(1);
        }
        struct stat st;
        if (lstat(child, &st) != 0) {
            die("lstat walk");
        }
        if (S_ISDIR(st.st_mode)) {
            files += walk_dir(child);
        } else if (S_ISREG(st.st_mode)) {
            files += 1;
        }
    }
    closedir(dp);
    return files;
}

static void bench_walk(const char *root)
{
    char tree[BENCH_PATH_MAX];
    path_join(tree, sizeof(tree), root, "tree");
    long seen = 0;
    uint64_t t0 = now_ns();
    for (int i = 0; i < BENCH_WALK_PASSES; i++) {
        seen = walk_dir(tree);
        if (seen != BENCH_TREE_TOTAL) {
            fprintf(stderr, "FAIL walk expected %d files, got %ld\n",
                    BENCH_TREE_TOTAL, seen);
            exit(1);
        }
    }
    uint64_t t1 = now_ns();
    emit("walk_2000", (uint64_t)BENCH_TREE_TOTAL * BENCH_WALK_PASSES, t1 - t0);
}

static void bench_exec(const char *self)
{
    uint64_t t0, t1;
    t0 = now_ns();
    for (int i = 0; i < BENCH_EXEC_OPS; i++) {
        pid_t pid = fork();
        if (pid < 0) {
            die("fork");
        }
        if (pid == 0) {
            execl(self, self, "--noop", (char *)NULL);
            _exit(127);
        }
        int status = 0;
        if (waitpid(pid, &status, 0) != pid) {
            die("waitpid");
        }
        if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
            fprintf(stderr, "FAIL exec child status=%d\n", status);
            exit(1);
        }
    }
    t1 = now_ns();
    emit("exec_100", BENCH_EXEC_OPS, t1 - t0);
}

struct mt_arg {
    const char *path;
    int loops;
    int failed;
};

static void *mt_worker(void *opaque)
{
    struct mt_arg *arg = (struct mt_arg *)opaque;
    for (int i = 0; i < arg->loops; i++) {
        int fd = open(arg->path, O_RDONLY | O_CLOEXEC);
        if (fd < 0) {
            arg->failed = 1;
            return NULL;
        }
        if (close(fd) != 0) {
            arg->failed = 1;
            return NULL;
        }
    }
    return NULL;
}

static void bench_mt(const char *path)
{
    pthread_t threads[BENCH_MT_THREADS];
    struct mt_arg args[BENCH_MT_THREADS];
    uint64_t t0 = now_ns();
    for (int i = 0; i < BENCH_MT_THREADS; i++) {
        args[i].path = path;
        args[i].loops = BENCH_MT_PER_THREAD;
        args[i].failed = 0;
        int rc = pthread_create(&threads[i], NULL, mt_worker, &args[i]);
        if (rc != 0) {
            errno = rc;
            die("pthread_create");
        }
    }
    for (int i = 0; i < BENCH_MT_THREADS; i++) {
        pthread_join(threads[i], NULL);
        if (args[i].failed) {
            fprintf(stderr, "FAIL mt worker open/close\n");
            exit(1);
        }
    }
    uint64_t t1 = now_ns();
    emit("mt_open_4x", (uint64_t)BENCH_MT_THREADS * BENCH_MT_PER_THREAD, t1 - t0);
}

int main(int argc, char **argv)
{
    const char *root = "/";
    const char *self = NULL;
    const char *only = NULL;
    int prepare = 0;

    setvbuf(stdout, NULL, _IOLBF, 0);
    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--noop") == 0) {
            return 0;
        } else if (strcmp(argv[i], "--prepare") == 0) {
            prepare = 1;
        } else if (strcmp(argv[i], "--root") == 0 && i + 1 < argc) {
            root = argv[++i];
        } else if (strcmp(argv[i], "--exec") == 0 && i + 1 < argc) {
            self = argv[++i];
        } else if (strcmp(argv[i], "--only") == 0 && i + 1 < argc) {
            only = argv[++i];
        } else {
            fprintf(stderr, "usage: %s [--prepare] [--root DIR] [--exec PATH] [--only SCENARIO] [--noop]\n", argv[0]);
            return 2;
        }
    }
    if (prepare) {
        prepare_rootfs(root);
        return 0;
    }
    if (only && strcmp(only, "open_close") != 0 && strcmp(only, "stat") != 0 &&
        strcmp(only, "readlink") != 0 && strcmp(only, "open_read_close") != 0 &&
        strcmp(only, "walk_2000") != 0 && strcmp(only, "exec_100") != 0 &&
        strcmp(only, "mt_open_4x") != 0) {
        fprintf(stderr, "FAIL unknown scenario: %s\n", only);
        return 2;
    }
    if (!self) {
        self = argv[0];
    }

    char open_path[BENCH_PATH_MAX];
    char read_path[BENCH_PATH_MAX];
    char link_path[BENCH_PATH_MAX];
    path_join(open_path, sizeof(open_path), root, "data/open.txt");
    path_join(read_path, sizeof(read_path), root, "data/read.bin");
    path_join(link_path, sizeof(link_path), root, "data/link");

    printf("BENCH_INFO root=%s exec=%s\n", root, self);
    if (!only || strcmp(only, "open_close") == 0) bench_open_close(open_path);
    if (!only || strcmp(only, "stat") == 0) bench_stat(open_path);
    if (!only || strcmp(only, "readlink") == 0) bench_readlink(link_path);
    if (!only || strcmp(only, "open_read_close") == 0) bench_read(read_path);
    if (!only || strcmp(only, "walk_2000") == 0) bench_walk(root);
    if (!only || strcmp(only, "exec_100") == 0) bench_exec(self);
    if (!only || strcmp(only, "mt_open_4x") == 0) bench_mt(open_path);
    printf("BENCH_DONE\n");
    return 0;
}