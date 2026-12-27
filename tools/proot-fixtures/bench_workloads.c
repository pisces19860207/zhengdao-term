// 独立开发声明：本文件为本项目原创。
//
// zd_proot 剩余基线夹具（Linux/aarch64 与 Android 通用）：
//  - --prepare-tree --root DIR   生成 2000 个文件（20 目录 x 100 文件）
//  - --synth --root DIR          2000 个不同文件各 open+close 一次、16MiB 文件写/读、
//                                16MiB stdout 输出（重定向 /dev/null 后恢复输出）
//  - --spawn NAME RUNS CWD PROG [ARGS...]
//                                运行 RUNS 次 PROG（fork+exec+wait），输出 BENCH
// 统一输出：BENCH <name> <ops> <nanoseconds>；--spawn 的 ops = RUNS。
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define WL_TREE_DIRS 20
#define WL_TREE_FILES 100
#define WL_TREE_TOTAL (WL_TREE_DIRS * WL_TREE_FILES)
#define WL_BIG_BYTES (16u * 1024u * 1024u)
#define WL_CHUNK 65536
#define WL_PATH_MAX 4096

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
    if (n == 0 || (n == 1 && root[0] == '/')) {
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

static void write_text(const char *path, const char *text)
{
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) {
        die(path);
    }
    size_t len = strlen(text);
    if (write(fd, text, len) != (ssize_t)len) {
        die("write fixture");
    }
    if (close(fd) != 0) {
        die("close fixture");
    }
}

static void prepare_tree(const char *root)
{
    char dir[WL_PATH_MAX];
    char path[WL_PATH_MAX];
    char sub[WL_PATH_MAX];

    path_join(dir, sizeof(dir), root, "data");
    if (mkdir(dir, 0755) != 0 && errno != EEXIST) {
        die("mkdir data");
    }
    path_join(dir, sizeof(dir), root, "data/tree");
    if (mkdir(dir, 0755) != 0 && errno != EEXIST) {
        die("mkdir data/tree");
    }
    for (int d = 0; d < WL_TREE_DIRS; d++) {
        snprintf(sub, sizeof(sub), "data/tree/d%02d", d);
        path_join(path, sizeof(path), root, sub);
        if (mkdir(path, 0755) != 0 && errno != EEXIST) {
            die("mkdir data/tree/dNN");
        }
        for (int f = 0; f < WL_TREE_FILES; f++) {
            char file[WL_PATH_MAX];
            snprintf(file, sizeof(file), "%s/f%03d.txt", path, f);
            write_text(file, "zhengdao\n");
        }
    }
    printf("PREPARED tree_files=%d\n", WL_TREE_TOTAL);
}

static void bench_unique_open(const char *root)
{
    char base[WL_PATH_MAX];
    path_join(base, sizeof(base), root, "data/tree");
    char path[WL_PATH_MAX];
    uint64_t t0, t1;
    int ok = 1;

    t0 = now_ns();
    for (int d = 0; d < WL_TREE_DIRS && ok; d++) {
        for (int f = 0; f < WL_TREE_FILES; f++) {
            snprintf(path, sizeof(path), "%s/d%02d/f%03d.txt", base, d, f);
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
    }
    t1 = now_ns();
    if (!ok) {
        die("unique_open");
    }
    emit("open_unique_2000", WL_TREE_TOTAL, t1 - t0);
}

static void bench_bigio(const char *root)
{
    char path[WL_PATH_MAX];
    char buf[WL_CHUNK];
    path_join(path, sizeof(path), root, "data/big.bin");
    memset(buf, 0x5a, sizeof(buf));

    uint64_t t0 = now_ns();
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) {
        die("open big.bin write");
    }
    size_t total = 0;
    while (total < WL_BIG_BYTES) {
        size_t want = sizeof(buf);
        if (WL_BIG_BYTES - total < want) {
            want = WL_BIG_BYTES - total;
        }
        ssize_t n = write(fd, buf, want);
        if (n <= 0) {
            die("write big.bin");
        }
        total += (size_t)n;
    }
    if (close(fd) != 0) {
        die("close big.bin write");
    }
    uint64_t t1 = now_ns();
    emit("write_16m", 1, t1 - t0);

    t0 = now_ns();
    fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) {
        die("open big.bin read");
    }
    total = 0;
    for (;;) {
        ssize_t n = read(fd, buf, sizeof(buf));
        if (n < 0) {
            die("read big.bin");
        }
        if (n == 0) {
            break;
        }
        total += (size_t)n;
    }
    if (close(fd) != 0) {
        die("close big.bin read");
    }
    t1 = now_ns();
    if (total != WL_BIG_BYTES) {
        fprintf(stderr, "FAIL big read expected %u bytes, got %zu\n", WL_BIG_BYTES, total);
        exit(1);
    }
    emit("read_16m", 1, t1 - t0);
}

static void bench_stdout_big(void)
{
    char buf[WL_CHUNK];
    memset(buf, 'x', sizeof(buf));
    int devnull = open("/dev/null", O_WRONLY | O_CLOEXEC);
    if (devnull < 0) {
        die("open /dev/null");
    }
    int saved = dup(STDOUT_FILENO);
    if (saved < 0) {
        die("dup stdout");
    }
    if (dup2(devnull, STDOUT_FILENO) < 0) {
        die("dup2 stdout");
    }
    uint64_t t0 = now_ns();
    size_t total = 0;
    while (total < WL_BIG_BYTES) {
        size_t want = sizeof(buf);
        if (WL_BIG_BYTES - total < want) {
            want = WL_BIG_BYTES - total;
        }
        ssize_t n = write(STDOUT_FILENO, buf, want);
        if (n <= 0) {
            die("write stdout");
        }
        total += (size_t)n;
    }
    uint64_t t1 = now_ns();
    if (dup2(saved, STDOUT_FILENO) < 0) {
        die("restore stdout");
    }
    close(saved);
    close(devnull);
    emit("stdout_16m", 1, t1 - t0);
}

static void bench_spawn(const char *name, int runs, const char *cwd,
                        int arg_index, char **argv)
{
    const char *program = argv[arg_index];
    int verbose = getenv("BENCH_VERBOSE") != NULL;
    uint64_t t0 = now_ns();
    for (int i = 0; i < runs; i++) {
        pid_t pid = fork();
        if (pid < 0) {
            die("fork");
        }
        if (pid == 0) {
            if (cwd && chdir(cwd) != 0) {
                _exit(126);
            }
            if (!verbose) {
                int devnull = open("/dev/null", O_WRONLY);
                if (devnull >= 0) {
                    dup2(devnull, STDOUT_FILENO);
                    dup2(devnull, STDERR_FILENO);
                    if (devnull > STDERR_FILENO) {
                        close(devnull);
                    }
                }
            }
            execv(program, &argv[arg_index]);
            _exit(127);
        }
        int status = 0;
        if (waitpid(pid, &status, 0) != pid) {
            die("waitpid");
        }
        if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
            fprintf(stderr, "FAIL spawn %s run %d status=%d\n", name, i, status);
            exit(1);
        }
    }
    uint64_t t1 = now_ns();
    emit(name, (uint64_t)runs, t1 - t0);
}

int main(int argc, char **argv)
{
    const char *root = "/";
    int prepare_tree_mode = 0;
    int synth = 0;
    const char *spawn_name = NULL;
    int spawn_runs = 0;
    const char *spawn_cwd = NULL;
    int spawn_prog_idx = -1;

    setvbuf(stdout, NULL, _IOLBF, 0);
    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--root") == 0 && i + 1 < argc) {
            root = argv[++i];
        } else if (strcmp(argv[i], "--prepare-tree") == 0) {
            prepare_tree_mode = 1;
        } else if (strcmp(argv[i], "--synth") == 0) {
            synth = 1;
        } else if (strcmp(argv[i], "--spawn") == 0) {
            if (i + 4 >= argc) {
                fprintf(stderr, "usage: %s --spawn NAME RUNS CWD PROG [ARGS...]\n", argv[0]);
                return 2;
            }
            spawn_name = argv[++i];
            spawn_runs = atoi(argv[++i]);
            spawn_cwd = argv[++i];
            spawn_prog_idx = ++i;
            i = argc; // rest are program args
        } else {
            fprintf(stderr, "usage: %s [--prepare-tree|--synth|--spawn ...] [--root DIR]\n", argv[0]);
            return 2;
        }
    }
    if (prepare_tree_mode) {
        prepare_tree(root);
        return 0;
    }
    if (spawn_name) {
        if (spawn_runs < 1) {
            fprintf(stderr, "FAIL spawn runs must be >= 1\n");
            return 2;
        }
        bench_spawn(spawn_name, spawn_runs, spawn_cwd, spawn_prog_idx, argv);
        return 0;
    }
    if (synth) {
        bench_unique_open(root);
        bench_bigio(root);
        bench_stdout_big();
        return 0;
    }
    fprintf(stderr, "usage: %s [--prepare-tree|--synth|--spawn ...] [--root DIR]\n", argv[0]);
    return 2;
}