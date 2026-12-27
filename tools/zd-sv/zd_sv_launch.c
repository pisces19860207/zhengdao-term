// 证道终端第一方原型 · zd_sv_launch（aarch64 Android/bionic 启动器）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 用途：先以 Android bionic 进程启动并预加载 libzd_sv.so，让其 execve 被 SIGSYS
// 拦截，再由进程内 ELF loader 装载 Debian/guest 的 ELF。
#include <stdio.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s <guest-path> [args...]\n", argv[0]);
        return 2;
    }
    execv(argv[1], &argv[1]);
    perror("zd_sv_launch: execv");
    return 127;
}