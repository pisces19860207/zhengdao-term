// 证道终端第一方原型 · zd_sv 裸 ELF CLOEXEC 回归 helper（仅测试，不入生产）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 不链接 libc，不使用 bionic 启动代码：exec 后直接以原始 syscall 对 fd
// 0/1/2/2300 调 fcntl(F_GETFD)，全部返回 -EBADF 才以 exit_group(0) 退出；
// 任一 fd 仍存活返回非 0。用于证明 zd_sv 的 CLOEXEC 清理对低号与高号 fd
// 都做到裸 EBADF，而不是被 libc 启动阶段重开 /dev/null 所掩盖。
#if defined(__aarch64__)
__attribute__((naked, noreturn)) void _start(void)
{
    __asm__ volatile(
        "mov x20, #0\n\t"
        "mov x0, #0\n\t"
        "mov x1, #1\n\t"
        "mov x2, #0\n\t"
        "mov x8, #25\n\t"
        "svc #0\n\t"
        "cmn x0, #9\n\t"
        "b.eq .Lfd_ok0\n\t"
        "mov x20, #1\n\t"
        ".Lfd_ok0:\n\t"
        "mov x0, #1\n\t"
        "mov x1, #1\n\t"
        "mov x2, #0\n\t"
        "mov x8, #25\n\t"
        "svc #0\n\t"
        "cmn x0, #9\n\t"
        "b.eq .Lfd_ok1\n\t"
        "mov x20, #1\n\t"
        ".Lfd_ok1:\n\t"
        "mov x0, #2\n\t"
        "mov x1, #1\n\t"
        "mov x2, #0\n\t"
        "mov x8, #25\n\t"
        "svc #0\n\t"
        "cmn x0, #9\n\t"
        "b.eq .Lfd_ok2\n\t"
        "mov x20, #1\n\t"
        ".Lfd_ok2:\n\t"
        "mov x0, #2300\n\t"
        "mov x1, #1\n\t"
        "mov x2, #0\n\t"
        "mov x8, #25\n\t"
        "svc #0\n\t"
        "cmn x0, #9\n\t"
        "b.eq .Lfd_ok2300\n\t"
        "mov x20, #1\n\t"
        ".Lfd_ok2300:\n\t"
        "mov x0, x20\n\t"
        "mov x8, #94\n\t"
        "svc #0\n\t"
        "b .\n\t"
    );
}
#elif defined(__x86_64__)
__attribute__((naked, noreturn)) void _start(void)
{
    __asm__ volatile(
        "xor %r12d, %r12d\n\t"
        "mov $72, %eax\n\t"
        "xor %edi, %edi\n\t"
        "mov $1, %esi\n\t"
        "xor %edx, %edx\n\t"
        "syscall\n\t"
        "cmp $-9, %rax\n\t"
        "je .Lfd_ok0\n\t"
        "mov $1, %r12d\n\t"
        ".Lfd_ok0:\n\t"
        "mov $72, %eax\n\t"
        "mov $1, %edi\n\t"
        "mov $1, %esi\n\t"
        "xor %edx, %edx\n\t"
        "syscall\n\t"
        "cmp $-9, %rax\n\t"
        "je .Lfd_ok1\n\t"
        "mov $1, %r12d\n\t"
        ".Lfd_ok1:\n\t"
        "mov $72, %eax\n\t"
        "mov $2, %edi\n\t"
        "mov $1, %esi\n\t"
        "xor %edx, %edx\n\t"
        "syscall\n\t"
        "cmp $-9, %rax\n\t"
        "je .Lfd_ok2\n\t"
        "mov $1, %r12d\n\t"
        ".Lfd_ok2:\n\t"
        "mov $72, %eax\n\t"
        "mov $2300, %edi\n\t"
        "mov $1, %esi\n\t"
        "xor %edx, %edx\n\t"
        "syscall\n\t"
        "cmp $-9, %rax\n\t"
        "je .Lfd_ok2300\n\t"
        "mov $1, %r12d\n\t"
        ".Lfd_ok2300:\n\t"
        "mov %r12d, %edi\n\t"
        "mov $231, %eax\n\t"
        "syscall\n\t"
        "ud2\n\t"
    );
}
#else
#error "smoke-cloexec-raw.c supports aarch64 and x86_64 only"
#endif