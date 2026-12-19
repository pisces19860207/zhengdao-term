// 独立开发声明：本文件为本项目原创。
//
// aarch64 CI 行为夹具：fork 与 pthread_create（clone CLONE_THREAD）状态交接、
// scratch 槽位独占与父/子 PTRACE_EVENT 竞争。线程各自反复走 guest 路径翻译，
// 任何一条线程进/出配对错位或槽位互相覆盖都会导致内容/内容校验失败。
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#define THREADS 24
#define LOOPS 80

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

static int thread_failures = 0;

static void *worker(void *arg) {
    int id = (int)(long)arg;
    for (int i = 0; i < LOOPS; i++) {
        int fd = openat(AT_FDCWD, "/data/target.txt", O_RDONLY | O_CLOEXEC);
        if (fd < 0) {
            __sync_fetch_and_add(&thread_failures, 1);
            return NULL;
        }
        char buf[16] = {0};
        ssize_t n = read(fd, buf, sizeof(buf) - 1);
        close(fd);
        if (n != 6 || memcmp(buf, "alpha\n", 6) != 0) {
            __sync_fetch_and_add(&thread_failures, 1);
            return NULL;
        }
        char path[64];
        snprintf(path, sizeof(path), "/tmp/zd-clone/t%d-%d", id, i);
        int out = openat(AT_FDCWD, path, O_CREAT | O_RDWR | O_EXCL | O_CLOEXEC, 0600);
        if (out < 0) {
            __sync_fetch_and_add(&thread_failures, 1);
            return NULL;
        }
        if (write(out, "ok", 2) != 2) {
            close(out);
            __sync_fetch_and_add(&thread_failures, 1);
            return NULL;
        }
        close(out);
        struct stat st;
        if (fstatat(AT_FDCWD, path, &st, 0) != 0 || st.st_size != 2) {
            __sync_fetch_and_add(&thread_failures, 1);
            return NULL;
        }
        if (unlinkat(AT_FDCWD, path, 0) != 0) {
            __sync_fetch_and_add(&thread_failures, 1);
            return NULL;
        }
    }
    return NULL;
}

int main(void) {
    if (mkdir("/tmp/zd-clone", 0700) != 0 && errno != EEXIST) {
        fprintf(stderr, "FAIL mkdir errno=%d\n", errno);
        return 1;
    }

    // fork 子进程路径翻译与退出码。
    int p[2];
    CHECK(pipe(p) == 0, "pipe errno=%d", errno);
    pid_t pid = fork();
    CHECK(pid >= 0, "fork errno=%d", errno);
    if (pid == 0) {
        close(p[0]);
        int fd = openat(AT_FDCWD, "/data/target.txt", O_RDONLY | O_CLOEXEC);
        if (fd < 0) _exit(11);
        char buf[8] = {0};
        ssize_t n = read(fd, buf, sizeof(buf) - 1);
        close(fd);
        if (n != 6 || memcmp(buf, "alpha\n", 6) != 0) _exit(12);
        if (write(p[1], "F", 1) != 1) _exit(13);
        _exit(0);
    }
    close(p[1]);
    char c = 0;
    CHECK(read(p[0], &c, 1) == 1 && c == 'F', "fork child signal");
    close(p[0]);
    int status = 0;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0,
          "fork child status=%d", status);
    PASS("fork_clone");

    // pthread_create：同 tgid 多线程并发进入 syscall，验证状态交接与 scratch 独占。
    pthread_t tids[THREADS];
    for (int i = 0; i < THREADS; i++) {
        CHECK(pthread_create(&tids[i], NULL, worker, (void *)(long)i) == 0,
              "pthread_create %d errno=%d", i, errno);
    }
    for (int i = 0; i < THREADS; i++) {
        CHECK(pthread_join(tids[i], NULL) == 0, "pthread_join %d errno=%d", i, errno);
    }
    CHECK(thread_failures == 0, "thread failures=%d", thread_failures);
    PASS("pthread_clone_threads");
    return 0;
}