// 证道终端第一方原型 · zd_sv fake-root 虚拟身份回归测试（仅测试，不入生产）
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 用途：在 App 域 guest 内分别以 ZD_SV_FAKE_ROOT=1 与未开启状态运行，
// 验证生产 zd_proot -0 身份 parity：get/set UID/GID、getresuid/gid 安全写回
// 与坏指针 EFAULT、fchown/fchownat 模拟成功且不改宿主属主、fstat/newfstatat/
// statx 的 uid/gid 归零、SO_PEERCRED 仅改写 uid/gid 保留 pid、其他 getsockopt
// 原样透传、chroot/sethostname/setdomainname 模拟成功且不改宿主 UTS/root，
// 以及关闭开关时旧行为（真实宿主 UID/GID、set*/chown/chroot 失败）回归。
// 不实现或宣称动态 Linux 身份状态机（real/effective/saved/fs 状态转换）。
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/utsname.h>
#include <unistd.h>

#ifndef __NR_getuid
#if defined(__aarch64__)
#define __NR_getuid 174
#define __NR_geteuid 175
#define __NR_getgid 176
#define __NR_getegid 177
#define __NR_getresuid 148
#define __NR_getresgid 150
#define __NR_setuid 146
#define __NR_setgid 144
#define __NR_setreuid 145
#define __NR_setregid 143
#define __NR_setresuid 147
#define __NR_setresgid 149
#define __NR_setgroups 159
#define __NR_capset 91
#define __NR_sethostname 161
#define __NR_setdomainname 162
#define __NR_chroot 51
#define __NR_getsockopt 209
#define __NR_fstat 80
#elif defined(__x86_64__)
#define __NR_getuid 102
#define __NR_geteuid 107
#define __NR_getgid 104
#define __NR_getegid 108
#define __NR_getresuid 118
#define __NR_getresgid 120
#define __NR_setuid 105
#define __NR_setgid 106
#define __NR_setreuid 113
#define __NR_setregid 114
#define __NR_setresuid 117
#define __NR_setresgid 119
#define __NR_setgroups 116
#define __NR_capset 126
#define __NR_sethostname 170
#define __NR_setdomainname 171
#define __NR_chroot 161
#define __NR_getsockopt 55
#define __NR_fstat 5
#endif
#endif
#ifndef __NR_statx
#if defined(__aarch64__)
#define __NR_statx 291
#elif defined(__x86_64__)
#define __NR_statx 332
#endif
#endif
#ifndef __NR_fchownat
#if defined(__aarch64__)
#define __NR_fchownat 54
#else
#define __NR_fchownat 260
#endif
#endif
#ifndef __NR_newfstatat
#if defined(__aarch64__)
#define __NR_newfstatat 79
#else
#define __NR_newfstatat 262
#endif
#endif
#ifndef SO_PEERCRED
#define SO_PEERCRED 17
#endif

static const char *g_owner_path = "/tmp/zd_sv_identity_owner.txt";
static int g_checks;
static int g_fails;

static void check(const char *name, int cond)
{
    g_checks++;
    if (cond) {
        printf("IDENTITY_OK %s\n", name);
    } else {
        g_fails++;
        printf("IDENTITY_FAIL %s errno=%d\n", name, errno);
    }
}

static int read_status_ids(unsigned int u[4], unsigned int g[4])
{
    FILE *f = fopen("/proc/self/status", "r");
    if (!f) return -1;
    char line[256];
    memset(u, 0, 4 * sizeof(unsigned int));
    memset(g, 0, 4 * sizeof(unsigned int));
    int gotu = 0, gotg = 0;
    while (fgets(line, sizeof(line), f)) {
        if (strncmp(line, "Uid:", 4) == 0) {
            if (sscanf(line + 4, "%u %u %u %u",
                       &u[0], &u[1], &u[2], &u[3]) == 4) {
                gotu = 1;
            }
        } else if (strncmp(line, "Gid:", 4) == 0) {
            if (sscanf(line + 4, "%u %u %u %u",
                       &g[0], &g[1], &g[2], &g[3]) == 4) {
                gotg = 1;
            }
        }
    }
    fclose(f);
    return (gotu && gotg) ? 0 : -1;
}

static int uname_snapshot(struct utsname *u)
{
    memset(u, 0, sizeof(*u));
    return syscall(__NR_uname, u) == 0 ? 0 : -1;
}

static int run_fake(unsigned int expected_uid)
{
    unsigned int u0[4], g0[4], u1[4], g1[4];
    int st_status = read_status_ids(u0, g0);
    check("status_read_before", st_status == 0);
    unsigned int real_uid = (st_status == 0) ? u0[0] : 0;
    unsigned int real_gid = (st_status == 0) ? g0[0] : 0;
    printf("IDENTITY_HOST_UID=%u\n", real_uid);
    printf("IDENTITY_HOST_GID=%u\n", real_gid);
    check("host_uid_nonzero", real_uid != 0);
    check("host_uid_matches_probe", real_uid == expected_uid);

    check("fake_getuid_0", syscall(__NR_getuid) == 0);
    check("fake_geteuid_0", syscall(__NR_geteuid) == 0);
    check("fake_getgid_0", syscall(__NR_getgid) == 0);
    check("fake_getegid_0", syscall(__NR_getegid) == 0);

    uid_t ru = 99, re = 99, rs = 99;
    gid_t rg = 99, reg = 99, rsg = 99;
    check("fake_getresuid_zero", syscall(__NR_getresuid, &ru, &re, &rs) == 0 &&
          ru == 0 && re == 0 && rs == 0);
    check("fake_getresgid_zero", syscall(__NR_getresgid, &rg, &reg, &rsg) == 0 &&
          rg == 0 && reg == 0 && rsg == 0);

    errno = 0;
    long rc = syscall(__NR_getresuid, &ru, (uid_t *)(uintptr_t)1, &rs);
    check("fake_getresuid_badptr_efault", rc == -1 && errno == EFAULT);
    errno = 0;
    rc = syscall(__NR_getresgid, &rg, &reg, (gid_t *)(uintptr_t)1);
    check("fake_getresgid_badptr_efault", rc == -1 && errno == EFAULT);
    errno = 0;
    rc = syscall(__NR_getresuid, NULL, NULL, NULL);
    check("fake_getresuid_null_efault", rc == -1 && errno == EFAULT);
    errno = 0;
    rc = syscall(__NR_getresgid, NULL, NULL, NULL);
    check("fake_getresgid_null_efault", rc == -1 && errno == EFAULT);

    // Production identity fixture calls these exact forms and expects success.
    check("fake_setuid_0", syscall(__NR_setuid, 0) == 0);
    check("fake_setgid_0", syscall(__NR_setgid, 0) == 0);
    check("fake_setreuid_0", syscall(__NR_setreuid, 0, 0) == 0);
    check("fake_setregid_0", syscall(__NR_setregid, 0, 0) == 0);
    check("fake_setresuid_0", syscall(__NR_setresuid, 0, 0, 0) == 0);
    check("fake_setresgid_0", syscall(__NR_setresgid, 0, 0, 0) == 0);
    check("fake_setgroups_0_null", syscall(__NR_setgroups, 0, NULL) == 0);
    gid_t one_gid = 0;
    check("fake_setgroups_1_valid", syscall(__NR_setgroups, 1, &one_gid) == 0);
    // Hardened negative validation for malformed arguments.
    errno = 0;
    rc = syscall(__NR_setgroups, 1, (gid_t *)(uintptr_t)1);
    check("fake_setgroups_badptr_efault", rc == -1 && errno == EFAULT);
    errno = 0;
    rc = syscall(__NR_setgroups, 65537UL, &one_gid);
    check("fake_setgroups_toobig_einval", rc == -1 && errno == EINVAL);
    check("fake_capset_null_null_0", syscall(__NR_capset, NULL, NULL) == 0);
    errno = 0;
    rc = syscall(__NR_capset, (void *)(uintptr_t)1, (void *)(uintptr_t)1);
    check("fake_capset_badptr_efault", rc == -1 && errno == EFAULT);
    uint32_t cap_hdr[2] = {0x20080522u, 0}; // valid readable header
    errno = 0;
    rc = syscall(__NR_capset, (void *)cap_hdr, (void *)(uintptr_t)1);
    check("fake_capset_header_bad_data_efault", rc == -1 && errno == EFAULT);

    // No set* call may modify the host App credentials.
    check("status_read_after", read_status_ids(u1, g1) == 0);
    check("host_uid_gid_unchanged",
          st_status == 0 && memcmp(u0, u1, sizeof(u0)) == 0 &&
          memcmp(g0, g1, sizeof(g0)) == 0);
    printf("IDENTITY_HOST_STATUS_UNCHANGED=%d\n",
           (st_status == 0 && memcmp(u0, u1, sizeof(u0)) == 0 &&
            memcmp(g0, g1, sizeof(g0)) == 0) ? 1 : 0);

    int fd = open(g_owner_path, O_RDWR);
    check("owner_file_open", fd >= 0);
    if (fd >= 0) {
        struct stat st;
        memset(&st, 0, sizeof(st));
        check("fake_fstat_owner_zero",
              syscall(__NR_fstat, fd, &st) == 0 &&
              st.st_uid == 0 && st.st_gid == 0);
        check("fake_fchown_fd_0", syscall(__NR_fchown, fd, 123, 456) == 0);
        check("fake_fchownat_path_0",
              syscall(__NR_fchownat, AT_FDCWD, g_owner_path, 456, 789, 0) == 0);
        check("fake_fchownat_empty_0",
              syscall(__NR_fchownat, fd, "", 111, 222, AT_EMPTY_PATH) == 0);
        memset(&st, 0, sizeof(st));
        check("fake_fstat_after_chown_zero",
              syscall(__NR_fstat, fd, &st) == 0 &&
              st.st_uid == 0 && st.st_gid == 0);

        memset(&st, 0, sizeof(st));
        check("fake_newfstatat_owner_zero",
              syscall(__NR_newfstatat, AT_FDCWD, g_owner_path, &st, 0) == 0 &&
              st.st_uid == 0 && st.st_gid == 0);
        memset(&st, 0, sizeof(st));
        check("fake_newfstatat_empty_zero",
              syscall(__NR_newfstatat, fd, "", &st, AT_EMPTY_PATH) == 0 &&
              st.st_uid == 0 && st.st_gid == 0);

        struct statx sx;
        memset(&sx, 0, sizeof(sx));
        long sxr = syscall(__NR_statx, AT_FDCWD, g_owner_path, 0,
                           STATX_UID | STATX_GID, &sx);
        check("fake_statx_owner_zero",
              sxr == 0 && sx.stx_uid == 0 && sx.stx_gid == 0);

        errno = 0;
        rc = syscall(__NR_fstat, -1, &st);
        check("fake_fstat_badfd_ebadf", rc == -1 && errno == EBADF);
        errno = 0;
        rc = syscall(__NR_fstat, fd, NULL);
        check("fake_fstat_null_efault", rc == -1 && errno == EFAULT);
        errno = 0;
        rc = syscall(__NR_newfstatat, AT_FDCWD, "/tmp/zd_identity_no_such",
                     &st, 0);
        check("fake_newfstatat_missing_enoent", rc == -1 && errno == ENOENT);
        errno = 0;
        rc = syscall(__NR_newfstatat, AT_FDCWD, g_owner_path, NULL, 0);
        check("fake_newfstatat_null_efault", rc == -1 && errno == EFAULT);
        errno = 0;
        rc = syscall(__NR_statx, AT_FDCWD, "/tmp/zd_identity_no_such", 0,
                     STATX_UID | STATX_GID, &sx);
        check("fake_statx_missing_enoent", rc == -1 && errno == ENOENT);
        errno = 0;
        rc = syscall(__NR_statx, AT_FDCWD, g_owner_path, 0,
                     STATX_UID | STATX_GID, NULL);
        check("fake_statx_null_efault", rc == -1 && errno == EFAULT);

        // SO_PEERCRED and non-peercred getsockopt behavior.
        int sv[2] = {-1, -1};
        struct ucred cr;
        pid_t expected_pid = 0;
        check("socketpair_ok", socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0);
        if (sv[0] >= 0 && sv[1] >= 0) {
            memset(&cr, 0xff, sizeof(cr));
            socklen_t clen = (socklen_t)sizeof(cr);
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                         &cr, &clen);
            check("fake_peercred_zero_uid_gid_pid",
                  rc == 0 && clen == sizeof(cr) &&
                  cr.uid == 0 && cr.gid == 0 && cr.pid > 0);
            if (rc == 0) expected_pid = cr.pid;
            memset(&cr, 0xff, sizeof(cr));
            clen = (socklen_t)sizeof(cr);
            rc = syscall(__NR_getsockopt, sv[1], SOL_SOCKET, SO_PEERCRED,
                         &cr, &clen);
            check("fake_peercred_peer_direction",
                  rc == 0 && clen == sizeof(cr) &&
                  cr.uid == 0 && cr.gid == 0 && expected_pid > 0 &&
                  cr.pid == expected_pid);

            int so_type = 0;
            socklen_t tlen = (socklen_t)sizeof(so_type);
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_TYPE,
                         &so_type, &tlen);
            check("fake_nonpeercred_so_type_unchanged",
                  rc == 0 && tlen == sizeof(so_type) && so_type == SOCK_STREAM);
            int sndbuf = 0;
            socklen_t blen = (socklen_t)sizeof(sndbuf);
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_SNDBUF,
                         &sndbuf, &blen);
            check("fake_nonpeercred_so_sndbuf_ok",
                  rc == 0 && blen == sizeof(sndbuf) && sndbuf > 0);

            errno = 0;
            memset(&cr, 0xff, sizeof(cr));
            socklen_t small = 4;
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                         &cr, &small);
            check("fake_peercred_short_len_no_uid_leak",
                  rc == 0 && small == 4 && cr.pid > 0 &&
                  cr.uid == 0xffffffffu && cr.gid == 0xffffffffu);

            // optlen=8: kernel copies pid + uid only; gid tail stays sentinel.
            errno = 0;
            memset(&cr, 0xff, sizeof(cr));
            socklen_t len8 = 8;
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                         &cr, &len8);
            check("fake_peercred_len8_uid_zero_gid_sentinel",
                  rc == 0 && len8 == 8 && expected_pid > 0 &&
                  cr.pid == expected_pid && cr.uid == 0 &&
                  cr.gid == 0xffffffffu);

            // optlen=5: only pid + first uid byte are returned; that uid byte
            // must be zero while unwritten tail bytes keep the sentinel.
            unsigned char raw5[12];
            memset(raw5, 0xa5, sizeof(raw5));
            socklen_t len5 = 5;
            int pid5 = 0;
            int tail5_ok = 1;
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                         raw5, &len5);
            if (rc == 0) memcpy(&pid5, raw5, sizeof(pid5));
            for (int k = 5; k < (int)sizeof(raw5); k++) {
                if (raw5[k] != 0xa5) tail5_ok = 0;
            }
            check("fake_peercred_len5_uid_prefix_zero_tail_sentinel",
                  rc == 0 && len5 == 5 && expected_pid > 0 &&
                  pid5 == (int)expected_pid && raw5[4] == 0 && tail5_ok);

            // optlen=11: pid + full uid + low 3 gid bytes returned; all
            // returned uid/gid bytes must be zero, last gid byte untouched.
            unsigned char raw11[12];
            memset(raw11, 0x5a, sizeof(raw11));
            socklen_t len11 = 11;
            int pid11 = 0;
            int mid11_ok = 1;
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                         raw11, &len11);
            if (rc == 0) memcpy(&pid11, raw11, sizeof(pid11));
            for (int k = 4; k < 11; k++) {
                if (raw11[k] != 0) mid11_ok = 0;
            }
            check("fake_peercred_len11_uid_gid_zero_tail_sentinel",
                  rc == 0 && len11 == 11 && expected_pid > 0 &&
                  pid11 == (int)expected_pid && mid11_ok &&
                  raw11[11] == 0x5a);

            // optlen=1..3: kernel returns only the first 1..3 pid bytes.
            // No uid/gid byte may appear; unwritten tail keeps sentinel;
            // optlen is written back as the actual truncated length.
            unsigned char pid_bytes[sizeof(expected_pid)];
            memcpy(pid_bytes, &expected_pid, sizeof(pid_bytes));
            for (socklen_t slen = 1; slen <= 3; slen++) {
                unsigned char raw_short[12];
                memset(raw_short, 0xa5, sizeof(raw_short));
                socklen_t got_len = slen;
                errno = 0;
                rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                             raw_short, &got_len);
                int short_ok = rc == 0 && got_len == slen && expected_pid > 0;
                if (short_ok) {
                    for (socklen_t k = 0; k < slen; k++) {
                        if (raw_short[k] != pid_bytes[k]) short_ok = 0;
                    }
                    for (socklen_t k = slen;
                         k < (socklen_t)sizeof(raw_short); k++) {
                        if (raw_short[k] != 0xa5) short_ok = 0;
                    }
                }
                char name[64];
                snprintf(name, sizeof(name),
                         "fake_peercred_len%u_pid_prefix_tail_sentinel",
                         (unsigned)slen);
                check(name, short_ok);
            }

            errno = 0;
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                         NULL, &small);
            check("fake_peercred_null_optval_efault",
                  rc == -1 && errno == EFAULT);
            errno = 0;
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                         &cr, (socklen_t *)(uintptr_t)1);
            check("fake_peercred_bad_optlen_efault",
                  rc == -1 && errno == EFAULT);
            close(sv[0]);
            close(sv[1]);
        }
        errno = 0;
        rc = syscall(__NR_getsockopt, fd, SOL_SOCKET, SO_PEERCRED, &cr,
                     &(socklen_t){sizeof(cr)});
        check("fake_peercred_non_socket_denied", rc == -1 && errno == ENOTSOCK);
        close(fd);
    }

    // chroot is a production-style virtual success: host root must not change.
    check("fake_chroot_root_0", syscall(__NR_chroot, "/") == 0);
    check("fake_chroot_tmp_0", syscall(__NR_chroot, "/tmp") == 0);
    struct stat vst;
    check("fake_chroot_view_unchanged",
          syscall(__NR_newfstatat, AT_FDCWD, "/bin/sh", &vst, 0) == 0 &&
          S_ISREG(vst.st_mode));

    // sethostname/setdomainname must succeed without touching host UTS.
    struct utsname ua, ub;
    check("uname_before", uname_snapshot(&ua) == 0);
    check("fake_sethostname_0", syscall(__NR_sethostname, "evilhost", 8) == 0);
    check("fake_setdomainname_0",
          syscall(__NR_setdomainname, "evildomain", 10) == 0);
    check("uname_after", uname_snapshot(&ub) == 0);
    check("host_uts_unchanged", memcmp(&ua, &ub, sizeof(ua)) == 0);

    printf("IDENTITY_CHECKS=%d\n", g_checks);
    printf("IDENTITY_FAILS=%d\n", g_fails);
    if (g_fails == 0) printf("ZD_SV_IDENTITY_FAKE_OK\n");
    return g_fails == 0 ? 0 : 1;
}

static int run_off(unsigned int expected_uid)
{
    unsigned int u0[4], g0[4];
    int st_status = read_status_ids(u0, g0);
    check("off_status_read", st_status == 0);
    unsigned int real_uid = (st_status == 0) ? u0[0] : 0;
    unsigned int real_gid = (st_status == 0) ? g0[0] : 0;
    printf("IDENTITY_OFF_HOST_UID=%u\n", real_uid);
    printf("IDENTITY_OFF_HOST_GID=%u\n", real_gid);
    check("off_host_uid_nonzero", real_uid != 0 && real_uid == expected_uid);

    check("off_getuid_real", (uid_t)syscall(__NR_getuid) == (uid_t)real_uid);
    check("off_geteuid_real", (uid_t)syscall(__NR_geteuid) == (uid_t)real_uid);
    check("off_getgid_real", (gid_t)syscall(__NR_getgid) == (gid_t)real_gid);
    check("off_getegid_real", (gid_t)syscall(__NR_getegid) == (gid_t)real_gid);

    uid_t ru = 0, re = 0, rs = 0;
    gid_t rg = 0, reg = 0, rsg = 0;
    check("off_getresuid_real",
          syscall(__NR_getresuid, &ru, &re, &rs) == 0 &&
          ru == (uid_t)real_uid && re == (uid_t)real_uid &&
          rs == (uid_t)real_uid);
    check("off_getresgid_real",
          syscall(__NR_getresgid, &rg, &reg, &rsg) == 0 &&
          rg == (gid_t)real_gid && reg == (gid_t)real_gid &&
          rsg == (gid_t)real_gid);
    errno = 0;
    long rc = syscall(__NR_getresuid, &ru, (uid_t *)(uintptr_t)1, &rs);
    check("off_getresuid_badptr_efault", rc == -1 && errno == EFAULT);

    errno = 0;
    rc = syscall(__NR_setuid, 0);
    check("off_setuid_denied", rc == -1);
    errno = 0;
    rc = syscall(__NR_setgid, 0);
    check("off_setgid_denied", rc == -1);
    errno = 0;
    rc = syscall(__NR_setgroups, 0, NULL);
    check("off_setgroups_denied", rc == -1);
    errno = 0;
    rc = syscall(__NR_capset, NULL, NULL);
    check("off_capset_denied", rc == -1);

    int fd = open(g_owner_path, O_RDWR);
    check("off_owner_file_open", fd >= 0);
    if (fd >= 0) {
        errno = 0;
        rc = syscall(__NR_fchown, fd, 123, 456);
        check("off_fchown_denied", rc == -1);
        errno = 0;
        rc = syscall(__NR_fchownat, AT_FDCWD, g_owner_path, 456, 789, 0);
        check("off_fchownat_denied", rc == -1);
        struct stat st;
        memset(&st, 0, sizeof(st));
        check("off_fstat_real_uid_gid",
              syscall(__NR_fstat, fd, &st) == 0 &&
              st.st_uid == (uid_t)real_uid && st.st_gid == (gid_t)real_gid &&
              st.st_uid != 0);
        memset(&st, 0, sizeof(st));
        check("off_newfstatat_real_uid_gid",
              syscall(__NR_newfstatat, AT_FDCWD, g_owner_path, &st, 0) == 0 &&
              st.st_uid == (uid_t)real_uid && st.st_gid == (gid_t)real_gid);
        struct statx sx;
        memset(&sx, 0, sizeof(sx));
        check("off_statx_real_uid_gid",
              syscall(__NR_statx, AT_FDCWD, g_owner_path, 0,
                      STATX_UID | STATX_GID, &sx) == 0 &&
              sx.stx_uid == real_uid && sx.stx_gid == real_gid);
        int sv[2] = {-1, -1};
        check("off_socketpair_ok", socketpair(AF_UNIX, SOCK_STREAM, 0, sv) == 0);
        if (sv[0] >= 0 && sv[1] >= 0) {
            struct ucred cr;
            memset(&cr, 0xff, sizeof(cr));
            socklen_t clen = (socklen_t)sizeof(cr);
            rc = syscall(__NR_getsockopt, sv[0], SOL_SOCKET, SO_PEERCRED,
                         &cr, &clen);
            check("off_peercred_real_uid_gid",
                  rc == 0 && clen == sizeof(cr) &&
                  cr.uid == (uid_t)real_uid && cr.gid == (gid_t)real_gid &&
                  cr.pid > 0);
            close(sv[0]);
            close(sv[1]);
        }
        close(fd);
    }

    errno = 0;
    rc = syscall(__NR_sethostname, "evilhost", 8);
    check("off_sethostname_denied", rc == -1);
    errno = 0;
    rc = syscall(__NR_setdomainname, "evildomain", 10);
    check("off_setdomainname_denied", rc == -1);
    errno = 0;
    rc = syscall(__NR_chroot, "/");
    check("off_chroot_denied", rc == -1);

    printf("IDENTITY_OFF_CHECKS=%d\n", g_checks);
    printf("IDENTITY_OFF_FAILS=%d\n", g_fails);
    if (g_fails == 0) printf("ZD_SV_IDENTITY_OFF_OK\n");
    return g_fails == 0 ? 0 : 1;
}

int main(int argc, char **argv)
{
    if (argc < 3) {
        fprintf(stderr, "usage: %s fake|off <expected-host-uid>\n", argv[0]);
        return 2;
    }
    unsigned long v = strtoul(argv[2], NULL, 10);
    if (strcmp(argv[1], "fake") == 0) return run_fake((unsigned int)v);
    if (strcmp(argv[1], "off") == 0) return run_off((unsigned int)v);
    fprintf(stderr, "unknown mode: %s\n", argv[1]);
    return 2;
}