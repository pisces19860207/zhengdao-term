// 证道终端第一方原型 · zd_sv P0-2 /proc 路径语义回归 helper（仅测试用，不进入生产 APK）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 覆盖：/proc/{self,thread-self,own-pid}/exe、cwd、root 的 readlink/readlinkat、
//       缓冲与错误语义、execve 自重解析、/dev/fd/exe 别名、cwd/root 精确重锚与
//       不可逃逸 guest root；BusyBox/Node 可用时补跑，否则明确打印 NOT_RUN。
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

static int g_checks;
static int g_fails;

static void check(const char *name, int cond, const char *detail)
{
    g_checks++;
    if (cond) {
        printf("PROC_OK %s\n", name);
    } else {
        g_fails++;
        printf("PROC_FAIL %s %s\n", name, detail ? detail : "");
    }
}

static int has_host_leak(const char *s)
{
    if (!s) return 1;
    return strstr(s, "rootfs") != NULL || strstr(s, "/data/") != NULL ||
           strstr(s, "libzd_sv") != NULL || strstr(s, "launcher") != NULL;
}

static int link_equals(const char *path, const char *want)
{
    char buf[1024];
    ssize_t n = readlink(path, buf, sizeof(buf) - 1);
    if (n < 0) return 0;
    buf[n] = 0;
    return strcmp(buf, want) == 0;
}

static ssize_t readlink_capture(const char *path, char *out, size_t cap)
{
    if (cap == 0) return -1;
    ssize_t n = readlink(path, out, cap - 1);
    if (n < 0) {
        out[0] = 0;
        return n;
    }
    out[n] = 0;
    return n;
}

static int read_file_equals(const char *path, const char *want)
{
    char buf[512];
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return 0;
    ssize_t n = read(fd, buf, sizeof(buf) - 1);
    close(fd);
    if (n < 0) return 0;
    buf[n] = 0;
    return strcmp(buf, want) == 0;
}

static int write_marker(const char *path, const char *text)
{
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) return 0;
    size_t len = strlen(text);
    ssize_t n = write(fd, text, len);
    close(fd);
    return n == (ssize_t)len;
}

static int run_capture(const char *exe, char *const argv[], char *out,
                       size_t out_cap, int *out_status)
{
    int pp[2];
    if (pipe(pp) != 0) return 0;
    pid_t pid = fork();
    if (pid < 0) {
        close(pp[0]);
        close(pp[1]);
        return 0;
    }
    if (pid == 0) {
        close(pp[0]);
        dup2(pp[1], STDOUT_FILENO);
        dup2(pp[1], STDERR_FILENO);
        close(pp[1]);
        execve(exe, argv, environ);
        printf("PROC_CAPTURE_EXEC_FAIL exe=%s errno=%d\n", exe, errno);
        _exit(127);
    }
    close(pp[1]);
    size_t used = 0;
    for (;;) {
        if (used + 1 >= out_cap) break;
        ssize_t r = read(pp[0], out + used, out_cap - 1 - used);
        if (r < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (r == 0) break;
        used += (size_t)r;
    }
    out[used] = 0;
    close(pp[0]);
    int st = 0;
    while (waitpid(pid, &st, 0) < 0 && errno == EINTR) { }
    if (out_status) *out_status = st;
    return 1;
}

static int run_reexec(const char *tag, int mode, const char *expected_exe)
{
    int pp[2];
    if (pipe(pp) != 0) return 0;
    pid_t pid = fork();
    if (pid < 0) {
        close(pp[0]);
        close(pp[1]);
        return 0;
    }
    if (pid == 0) {
        close(pp[0]);
        dup2(pp[1], STDOUT_FILENO);
        dup2(pp[1], STDERR_FILENO);
        close(pp[1]);
        char pathbuf[128];
        const char *ep;
        if (mode == 0) {
            ep = "/proc/self/exe";
        } else if (mode == 1) {
            ep = "/proc/thread-self/exe";
        } else {
            snprintf(pathbuf, sizeof(pathbuf), "/proc/%d/exe", (int)getpid());
            ep = pathbuf;
        }
        char *av[5];
        av[0] = (char *)"zd_proc_child";
        av[1] = (char *)"--reexec";
        av[2] = (char *)tag;
        av[3] = (char *)expected_exe;
        av[4] = NULL;
        execve(ep, av, environ);
        printf("PROC_CHILD_EXECVE_FAIL tag=%s path=%s errno=%d\n", tag, ep, errno);
        _exit(127);
    }
    close(pp[1]);
    char out[2048];
    size_t used = 0;
    for (;;) {
        if (used + 1 >= sizeof(out)) break;
        ssize_t r = read(pp[0], out + used, sizeof(out) - 1 - used);
        if (r < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (r == 0) break;
        used += (size_t)r;
    }
    out[used] = 0;
    close(pp[0]);
    int st = 0;
    while (waitpid(pid, &st, 0) < 0 && errno == EINTR) { }
    int ok = WIFEXITED(st) && WEXITSTATUS(st) == 0 &&
             strstr(out, "PROC_REEXEC_OK") != NULL &&
             strstr(out, tag) != NULL &&
             strstr(out, expected_exe) != NULL &&
             !has_host_leak(strstr(out, "exe="));
    char name[128];
    snprintf(name, sizeof(name), "execve_proc_%s_exe", tag);
    char detail[256];
    snprintf(detail, sizeof(detail), "status=%d out=%s", st, out);
    check(name, ok, detail);
    return ok;
}

static void trim_newline(char *s)
{
    size_t n = strlen(s);
    while (n > 0 && (s[n - 1] == '\n' || s[n - 1] == '\r')) s[--n] = 0;
}

int main(int argc, char **argv)
{
    if (argc >= 4 && strcmp(argv[1], "--reexec") == 0) {
        char exe[1024];
        ssize_t n = readlink_capture("/proc/self/exe", exe, sizeof(exe));
        int ok = n > 0 && strcmp(exe, argv[3]) == 0;
        if (ok) {
            printf("PROC_REEXEC_OK tag=%s exe=%s\n", argv[2], exe);
        } else {
            printf("PROC_REEXEC_FAIL tag=%s exe=%s want=%s n=%ld\n",
                   argv[2], exe, argv[3], (long)n);
        }
        fflush(stdout);
        return ok ? 0 : 1;
    }

    char guest_exe[1024];
    ssize_t exe_n = readlink_capture("/proc/self/exe", guest_exe,
                                     sizeof(guest_exe));
    printf("PROC_SELF_EXE=%s\n", exe_n > 0 ? guest_exe : "(error)");
    check("readlink_self_exe_nonempty",
          exe_n > 0 && guest_exe[0] == '/' && !has_host_leak(guest_exe),
          guest_exe);
    check("readlink_self_exe_is_deployed_guest_path",
          exe_n > 0 && strcmp(guest_exe, "/tmp/zd_sv_proc_test") == 0,
          guest_exe);

    char pbuf[1024];
    snprintf(pbuf, sizeof(pbuf), "/proc/%d/exe", (int)getpid());
    check("readlink_thread_self_exe", link_equals("/proc/thread-self/exe", guest_exe), "");
    check("readlink_own_pid_exe", link_equals(pbuf, guest_exe), pbuf);
    check("readlink_dev_fd_exe",
          link_equals("/dev/fd/exe", guest_exe), "");

    // Followed open of /proc/self/exe must read the guest ELF, not host proc.
    {
        unsigned char magic[4] = {0, 0, 0, 0};
        int ok = 0;
        int fd = open("/proc/self/exe", O_RDONLY | O_CLOEXEC);
        if (fd >= 0) {
            ssize_t r = read(fd, magic, sizeof(magic));
            close(fd);
            ok = (r == 4 && magic[0] == 0x7f && magic[1] == 'E' &&
                  magic[2] == 'L' && magic[3] == 'F');
        }
        check("open_self_exe_reads_guest_elf", ok, "");
        struct stat a, b;
        int same_size = (stat("/proc/self/exe", &a) == 0 &&
                         stat(guest_exe, &b) == 0 &&
                         a.st_size == b.st_size && a.st_ino == b.st_ino);
        check("stat_self_exe_same_guest_inode", same_size, "");
    }

    // Buffer and pointer semantics for virtual readlink.
    {
        size_t L = strlen(guest_exe);
        char buf[512];
        unsigned char tail = 0x5a;
        int ok_short = 1, ok_exact = 1, ok_large = 1, ok_sentinel = 1;
        memset(buf, tail, sizeof(buf));
        ssize_t n = readlink("/proc/self/exe", buf, 5);
        ok_short = (n == 5 && memcmp(buf, guest_exe, 5) == 0);
        ssize_t r0 = readlink("/proc/self/exe", buf, L);
        ok_exact = (r0 == (ssize_t)L && memcmp(buf, guest_exe, L) == 0 &&
                    (unsigned char)buf[L] == tail);
        memset(buf, tail, sizeof(buf));
        ssize_t r1 = readlink("/proc/self/exe", buf, L + 16);
        ok_large = (r1 == (ssize_t)L && memcmp(buf, guest_exe, L) == 0 &&
                    (unsigned char)buf[L] == tail &&
                    (unsigned char)buf[L + 1] == tail);
        for (size_t i = L; i < sizeof(buf); i++) {
            if ((unsigned char)buf[i] != tail) ok_sentinel = 0;
        }
        char detail[256];
        snprintf(detail, sizeof(detail), "L=%zu r0=%ld r1=%ld", L, (long)r0,
                 (long)r1);
        check("readlink_short_buffer", ok_short, detail);
        check("readlink_exact_buffer", ok_exact, detail);
        check("readlink_larger_buffer_no_nul_tail", ok_large && ok_sentinel,
              detail);

        errno = 0;
        ssize_t z = readlink("/proc/self/exe", buf, 0);
        check("readlink_bufsiz_zero_einval",
              z == -1 && errno == EINVAL, "");
        char *volatile nullp = NULL;
        errno = 0;
        ssize_t nb = readlink("/proc/self/exe", nullp, 32);
        check("readlink_null_buf_efault",
              nb == -1 && errno == EFAULT, "");
        errno = 0;
        ssize_t bp = readlink("/proc/self/exe", (char *)(uintptr_t)1, 32);
        check("readlink_bad_ptr_efault",
              bp == -1 && errno == EFAULT, "");
        errno = 0;
        ssize_t n0 = readlink("/proc/self/exe", nullp, 0);
        check("readlink_null_zero_einval",
              n0 == -1 && errno == EINVAL, "");

        // Sentinel bytes after a short buffer must stay untouched.
        memset(buf, tail, sizeof(buf));
        ssize_t rs = readlink("/proc/self/exe", buf, 7);
        int intact = (rs == 7 && memcmp(buf, guest_exe, 7) == 0);
        for (size_t i = 7; i < sizeof(buf); i++) {
            if ((unsigned char)buf[i] != tail) intact = 0;
        }
        check("readlink_short_buffer_tail_intact", intact, "");
    }

    // readlinkat forms, both AT_FDCWD and dirfd-relative.
    {
        char buf[1024];
        ssize_t n = readlinkat(AT_FDCWD, "/proc/self/exe", buf, sizeof(buf) - 1);
        if (n > 0) buf[n] = 0;
        else buf[0] = 0;
        check("readlinkat_at_fdcwd_self_exe",
              n > 0 && strcmp(buf, guest_exe) == 0, buf);
        char sbuf[16];
        memset(sbuf, 0x5a, sizeof(sbuf));
        ssize_t sr = readlinkat(AT_FDCWD, "/proc/self/exe", sbuf, 5);
        check("readlinkat_short_buffer_tail_intact",
              sr == 5 && memcmp(sbuf, guest_exe, 5) == 0 &&
                  (unsigned char)sbuf[5] == 0x5a, "");
        errno = 0;
        ssize_t szr = readlinkat(AT_FDCWD, "/proc/self/exe", sbuf, 0);
        check("readlinkat_bufsiz_zero_einval",
              szr == -1 && errno == EINVAL, "");
        errno = 0;
        ssize_t sbr = readlinkat(AT_FDCWD, "/proc/self/exe",
                                 (char *)(uintptr_t)1, 16);
        check("readlinkat_bad_ptr_efault",
              sbr == -1 && errno == EFAULT, "");
        int dfd = open("/proc/self", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
        check("open_proc_self_dir_for_readlinkat", dfd >= 0, "");
        if (dfd >= 0) {
            n = readlinkat(dfd, "exe", buf, sizeof(buf) - 1);
            if (n > 0) buf[n] = 0;
            else buf[0] = 0;
            check("readlinkat_dirfd_self_exe",
                  n > 0 && strcmp(buf, guest_exe) == 0, buf);
            n = readlinkat(dfd, "root", buf, sizeof(buf) - 1);
            if (n > 0) buf[n] = 0;
            else buf[0] = 0;
            check("readlinkat_dirfd_self_root",
                  n > 0 && strcmp(buf, "/") == 0, buf);
            close(dfd);
        }
    }

    // cwd/root virtual links and precise re-anchoring.
    {
        char orig[1024];
        if (getcwd(orig, sizeof(orig)) == NULL) strcpy(orig, "/");
        check("chdir_tmp", chdir("/tmp") == 0, "");
        check("readlink_self_cwd_tmp",
              link_equals("/proc/self/cwd", "/tmp"), "");
        check("readlink_thread_self_cwd_tmp",
              link_equals("/proc/thread-self/cwd", "/tmp"), "");
        snprintf(pbuf, sizeof(pbuf), "/proc/%d/cwd", (int)getpid());
        check("readlink_own_pid_cwd_tmp", link_equals(pbuf, "/tmp"), pbuf);
        check("readlink_self_root",
              link_equals("/proc/self/root", "/"), "");
        check("readlink_thread_self_root",
              link_equals("/proc/thread-self/root", "/"), "");
        snprintf(pbuf, sizeof(pbuf), "/proc/%d/root", (int)getpid());
        check("readlink_own_pid_root", link_equals(pbuf, "/"), pbuf);

        int dfd = open("/proc/self", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
        if (dfd >= 0) {
            char b[64];
            ssize_t n = readlinkat(dfd, "cwd", b, sizeof(b) - 1);
            if (n > 0) b[n] = 0;
            else b[0] = 0;
            check("readlinkat_dirfd_self_cwd",
                  n > 0 && strcmp(b, "/tmp") == 0, b);
            close(dfd);
        }

        char rp[1024];
        char *rr = realpath("/proc/self/cwd/../usr/lib", rp);
        struct stat ulst;
        int usr_lib_exists = (stat("/usr/lib", &ulst) == 0);
        if (usr_lib_exists) {
            check("realpath_self_cwd_dotdot_usr_lib",
                  rr && strcmp(rp, "/usr/lib") == 0, rr ? rp : "NULL");
        } else {
            printf("PROC_NOT_RUN usr_lib_absent\n");
        }

        char base[256], sub[256], marker[256];
        snprintf(base, sizeof(base), "/tmp/zd_proc_p02_%d", (int)getpid());
        snprintf(sub, sizeof(sub), "%s/sub", base);
        snprintf(marker, sizeof(marker), "%s/marker", base);
        mkdir(base, 0755);
        mkdir(sub, 0755);
        int wm = write_marker(marker, "GUEST_MARKER_OK");
        check("setup_guest_marker", wm, marker);
        check("chdir_guest_sub", chdir(sub) == 0, sub);
        check("readlink_self_cwd_guest_sub",
              link_equals("/proc/self/cwd", sub), sub);
        check("open_self_cwd_dotdot_marker",
              read_file_equals("/proc/self/cwd/../marker", "GUEST_MARKER_OK"),
              marker);
        check("open_thread_self_cwd_dotdot_marker",
              read_file_equals("/proc/thread-self/cwd/../marker",
                               "GUEST_MARKER_OK"), marker);
        snprintf(pbuf, sizeof(pbuf), "/proc/%d/cwd/../marker", (int)getpid());
        check("open_own_pid_cwd_dotdot_marker",
              read_file_equals(pbuf, "GUEST_MARKER_OK"), pbuf);
        char root_marker[512];
        snprintf(root_marker, sizeof(root_marker),
                 "/proc/self/root/tmp/zd_proc_p02_%d/marker", (int)getpid());
        check("open_self_root_guest_marker",
              read_file_equals(root_marker, "GUEST_MARKER_OK"), root_marker);
        snprintf(root_marker, sizeof(root_marker),
                 "/proc/thread-self/root/tmp/zd_proc_p02_%d/marker",
                 (int)getpid());
        check("open_thread_self_root_guest_marker",
              read_file_equals(root_marker, "GUEST_MARKER_OK"), root_marker);
        snprintf(root_marker, sizeof(root_marker),
                 "/proc/%d/root/tmp/zd_proc_p02_%d/marker", (int)getpid(),
                 (int)getpid());
        check("open_own_pid_root_guest_marker",
              read_file_equals(root_marker, "GUEST_MARKER_OK"), root_marker);

        char deb[512];
        int dfd2 = open("/etc/debian_version", O_RDONLY | O_CLOEXEC);
        int have_deb = (dfd2 >= 0);
        if (dfd2 >= 0) close(dfd2);
        if (have_deb) {
            char b1[256], b2[256];
            int f1 = open("/etc/debian_version", O_RDONLY | O_CLOEXEC);
            ssize_t l1 = f1 >= 0 ? read(f1, b1, sizeof(b1) - 1) : -1;
            if (f1 >= 0) close(f1);
            if (l1 > 0) b1[l1] = 0;
            int f2 = open("/proc/self/root/etc/debian_version",
                          O_RDONLY | O_CLOEXEC);
            ssize_t l2 = f2 >= 0 ? read(f2, b2, sizeof(b2) - 1) : -1;
            if (f2 >= 0) close(f2);
            if (l2 > 0) b2[l2] = 0;
            check("open_self_root_etc_debian_version",
                  l1 > 0 && l2 == l1 && memcmp(b1, b2, (size_t)l1) == 0, "");
            int f3 = open("/proc/self/root/../../../../etc/debian_version",
                          O_RDONLY | O_CLOEXEC);
            ssize_t l3 = f3 >= 0 ? read(f3, deb, sizeof(deb) - 1) : -1;
            if (f3 >= 0) close(f3);
            if (l3 > 0) deb[l3] = 0;
            check("open_self_root_dotdot_dotdot_clamped",
                  l1 > 0 && l3 == l1 && memcmp(b1, deb, (size_t)l1) == 0, "");
            char *rrr = realpath("/proc/self/root/etc/debian_version", rp);
            check("realpath_self_root_debian_version",
                  rrr && strcmp(rp, "/etc/debian_version") == 0,
                  rrr ? rp : "NULL");
        } else {
            printf("PROC_NOT_RUN debian_version_absent\n");
        }
        const char *hostroot = getenv("ZD_SV_HOST_ROOT");
        if (hostroot && hostroot[0] == '/') {
            char escape[1024];
            snprintf(escape, sizeof(escape), "/proc/self/root%s/etc/debian_version",
                     hostroot);
            int efd = open(escape, O_RDONLY | O_CLOEXEC);
            int got = (efd >= 0);
            if (efd >= 0) close(efd);
            check("proc_self_root_host_abs_escaped_denied", !got, escape);
        }

        // cd /proc/self/root/usr && pwd -P equivalence.
        if (chdir("/proc/self/root/usr") == 0) {
            char cwd[512];
            int ok = getcwd(cwd, sizeof(cwd)) != NULL &&
                     strcmp(cwd, "/usr") == 0 &&
                     link_equals("/proc/self/cwd", "/usr");
            check("chdir_proc_self_root_usr_pwd_physical", ok,
                  ok ? "" : (getcwd(cwd, sizeof(cwd)) ? cwd : "getcwd_err"));
        } else {
            check("chdir_proc_self_root_usr_pwd_physical", 0,
                  "chdir /proc/self/root/usr failed");
        }

        chdir(orig);
        unlink(marker);
        rmdir(sub);
        rmdir(base);
    }

    // Self-exec through all three proc exe forms: must restart guest helper.
    run_reexec("self", 0, guest_exe);
    run_reexec("thread-self", 1, guest_exe);
    run_reexec("own-pid", 2, guest_exe);

    // Unknown/other PID proc paths fail closed and never return host paths.
    {
        char buf[256];
        errno = 0;
        ssize_t n = readlink("/proc/1/exe", buf, sizeof(buf));
        check("other_pid_exe_denied",
              n == -1 && (errno == ENOENT || errno == EACCES), "");
        errno = 0;
        n = readlink("/proc/self/exe_extra", buf, sizeof(buf));
        check("unknown_proc_leaf_denied",
              n == -1 && (errno == ENOENT || errno == EACCES), "");
        int fd = open("/proc/self/mounts", O_RDONLY | O_CLOEXEC);
        int blocked = (fd < 0);
        if (fd >= 0) close(fd);
        check("proc_self_mounts_still_denied", blocked, "");
    }

    // Optional BusyBox applet and Node process.execPath when present in rootfs.
    if (access("/bin/busybox", X_OK) == 0) {
        char out[1024];
        int st = 0;
        char *av[] = {(char *)"busybox", (char *)"readlink",
                      (char *)"/proc/self/exe", NULL};
        int ok = run_capture("/bin/busybox", av, out, sizeof(out), &st);
        trim_newline(out);
        char bb_real[1024];
        const char *bb_want = "/bin/busybox";
        if (realpath("/bin/busybox", bb_real) != NULL &&
            strcmp(bb_real, "/usr/bin/busybox") == 0) {
            bb_want = bb_real;
        }
        int good = ok && WIFEXITED(st) && WEXITSTATUS(st) == 0 &&
                   strcmp(out, bb_want) == 0 && !has_host_leak(out);
        char detail[1100];
        snprintf(detail, sizeof(detail), "st=%d out=%s want=%s", st, out,
                 bb_want);
        check("busybox_readlink_proc_self_exe", good, detail);
    } else {
        printf("PROC_NOT_RUN busybox\n");
    }
    if (access("/usr/bin/node", X_OK) == 0) {
        char out[1024];
        int st = 0;
        char *av[] = {(char *)"node", (char *)"-p", (char *)"process.execPath",
                      NULL};
        int ok = run_capture("/usr/bin/node", av, out, sizeof(out), &st);
        trim_newline(out);
        int good = ok && WIFEXITED(st) && WEXITSTATUS(st) == 0 &&
                   strcmp(out, "/usr/bin/node") == 0 && !has_host_leak(out);
        char detail[1100];
        snprintf(detail, sizeof(detail), "st=%d out=%s", st, out);
        check("node_process_execpath", good, detail);
    } else {
        printf("PROC_NOT_RUN node\n");
    }

    printf("ZD_SV_PROC_P0_2_CHECKS=%d\n", g_checks);
    printf("ZD_SV_PROC_P0_2_FAILS=%d\n", g_fails);
    if (g_fails == 0) {
        printf("ZD_SV_PROC_P0_2_OK\n");
        fflush(stdout);
        return 0;
    }
    fflush(stdout);
    return 1;
}