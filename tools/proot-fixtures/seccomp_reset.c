// 独立开发声明：本文件为本项目原创。
//
// aarch64 CI 行为夹具：验证 proot 对 seccomp RET_TRAP（SIGSYS）的模拟复位。
// 自行安装一个只拦 set_robust_list / getppid 的 BPF 过滤器：
// 1) set_robust_list 触发 SIGSYS，tracer 模拟返回 0 并跳过 svc 指令；
// 2) 若 in_syscall 未复位，紧接着的 openat 不再翻译路径，读取 /data/target.txt 会失败；
// 3) getppid 触发 SIGSYS 模拟返回 ENOSYS，随后路径翻译仍必须正常。
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <unistd.h>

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

static int check_target_file(void) {
    int fd = open("/data/target.txt", O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    char buf[16] = {0};
    ssize_t n = read(fd, buf, sizeof(buf) - 1);
    close(fd);
    if (n != 6 || memcmp(buf, "alpha\n", 6) != 0) return -1;
    return 0;
}

int main(void) {
    struct sock_filter filter[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_set_robust_list, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_TRAP),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_getppid, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_TRAP),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    struct sock_fprog prog = {
        .len = (unsigned short)(sizeof(filter) / sizeof(filter[0])),
        .filter = filter,
    };
    CHECK(prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0, "no_new_privs errno=%d", errno);
    CHECK(prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) == 0,
          "PR_SET_SECCOMP errno=%d", errno);

    char dummy_head[64] __attribute__((aligned(8))) = {0};
    long r = syscall(SYS_set_robust_list, dummy_head, sizeof(dummy_head));
    CHECK(r == 0, "set_robust_list sigsys emulation r=%ld errno=%d", r, errno);
    CHECK(check_target_file() == 0, "path translation after SIGSYS trap failed errno=%d", errno);
    PASS("set_robust_list_sigsys_reset");

    errno = 0;
    r = syscall(SYS_getppid);
    CHECK(r == -1 && errno == ENOSYS, "getppid trap r=%ld errno=%d", r, errno);
    CHECK(check_target_file() == 0, "path translation after ENOSYS trap failed errno=%d", errno);
    PASS("sigsys_other_enosys_reset");
    return 0;
}