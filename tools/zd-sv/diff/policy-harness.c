/* 证道终端第一方原型 · M2 policy/util C oracle 差分 harness（preamble + main）
 * 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
 * 用途：oracle 函数文本由 run-policy-diff.sh 从 tools/zd-sv/zd_sv.c 逐行原样
 * 提取（不改语义）拼入 policy_extract.inc；本文件只提供全局态 stub、gate6
 * 记录器与语料分发 main。与 rust/zd_sv/src/bin/policy_driver.rs 协议逐字节镜像。
 */
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <stdint.h>
#include <stddef.h>
#include <errno.h>
#include <fcntl.h>
#include <sys/stat.h>

#ifndef O_PATH
#define O_PATH 020000000
#endif
#ifndef O_TMPFILE
#define O_TMPFILE 041000000
#endif
#ifndef F_DUPFD_CLOEXEC
#define F_DUPFD_CLOEXEC 1030
#endif
#ifndef CLOSE_RANGE_CLOEXEC
#define CLOSE_RANGE_CLOEXEC (1U << 2)
#endif
#ifndef CLOSE_RANGE_UNSHARE
#define CLOSE_RANGE_UNSHARE (1U << 1)
#endif

#define ZD_MAX_BINDS 16
#define ZD_INTERNAL_FD_MIN 2048
#define ZD_BIND_NORMAL 0
#define ZD_BIND_PROC 1
#define ZD_BIND_SYS 2
#define ZD_NR_getdents64 61
#define ZD_NR_gettid 178
#define ZD_NR_getpid 172
#define __NR_openat 56
#define __NR_close 57
#define __NR_fcntl 25
#define __NR_close_range 436
#define F_GETFD 1
#define __NR_fstat 80
#define AT_FDCWD -100

struct bind_ent {
    char guest[128];
    char host[512];
    int fd;
    int kind;
};

struct zd_vseat_state {
    int seat_fd;
    int configured;
    int have_stream_id;
    unsigned long long stream_dev;
    unsigned long long stream_ino;
};

struct zd_dirent64 {
    uint64_t d_ino;
    int64_t d_off;
    unsigned short d_reclen;
    unsigned char d_type;
    char d_name[];
};

struct zd_stats_h {
    long policy_checks;
};

/* ---- 全局态（与 zd_sv.c 命名一致，供提取文本引用） ---- */
static int g_rootfd = -1;
static struct bind_ent g_binds[ZD_MAX_BINDS];
static int g_nbinds;
static struct zd_vseat_state g_vseat = { .seat_fd = -1, .configured = 0,
                                         .have_stream_id = 0,
                                         .stream_dev = 0,
                                         .stream_ino = 0 };
static int g_stats_enabled;
static struct zd_stats_h g_stats;
static int g_tid = 0;
static int g_pid = 0;
static char g_root_host[512] = "/";

/* ---- gate6 记录器：脚本化返回值 + close_range/fcntl 记录 ---- */
static long g_dupret = -1;   /* F_DUPFD_CLOEXEC 脚本化结果；<0 = 失败 */
static char g_recbuf[65536];
static size_t g_reclen;
static char g_getd_replay[4096];
static size_t g_getd_replay_n;
static int g_getd_served;
static void rec_reset(void) { g_reclen = 0; g_recbuf[0] = 0; }
static void rec(long nr, long a0, long a1, long a2) {
    if (g_reclen) g_recbuf[g_reclen++] = ';';
    g_reclen += (size_t)snprintf(g_recbuf + g_reclen, sizeof(g_recbuf) - g_reclen,
                                 "%ld:%ld:%ld:%ld", nr, a0, a1, a2);
}
static long gate6(long nr, long a0, long a1, long a2, long a3, long a4, long a5) {
    (void)a3; (void)a4; (void)a5;
    if (nr == ZD_NR_gettid) { return g_tid; }
    if (nr == ZD_NR_getpid) { return g_pid; }
    if (nr == ZD_NR_getdents64) {
        if (!g_getd_served && g_getd_replay_n) {
            /* zd_sv.c: getdents64 经 gate6(ZD_NR_getdents64, fd, buf, count,...)
             * 传入 → buf 在 a1。 */
            memcpy((void *)(uintptr_t)a1, g_getd_replay, g_getd_replay_n);
            g_getd_served = 1;
            return (long)g_getd_replay_n;
        }
        return 0;
    }
    if (nr == __NR_close_range) {
        rec(nr, a0, a1, a2);
        return 0;
    }
    if (nr == __NR_fcntl) {
        if (a1 == F_DUPFD_CLOEXEC) {
            rec(nr, a0, a1, a2);
            return g_dupret;
        }
        return 0; /* F_GETFD → 存活 */
    }
    if (nr == __NR_close) {
        rec(nr, a0, a1, a2);
        return 0;
    }
    if (nr == __NR_openat) {
        rec(nr, a0, a1, a2);
        return 0;
    }
    return 0;
}

static int zgettid(void) { return g_tid; }
static int zgetpid(void) { return g_pid; }
static void zmemcpy(void *dst, const void *src, size_t n) { memcpy(dst, src, n); }

/* ---- fd_to_host_path stub：语料注入的 (fd → 宿主路径) 映射 ---- */
static int g_f2h_fd[64];
static char g_f2h_path[64][2048];
static int g_f2h_have[64];
static int g_f2h_n;
static int fd_to_host_path(int fd, char *out, size_t cap) {
    for (int i = 0; i < g_f2h_n; i++) {
        if (g_f2h_fd[i] == fd && g_f2h_have[i]) {
            size_t l = strlen(g_f2h_path[i]);
            if (l + 1 > cap) return -1;
            memcpy(out, g_f2h_path[i], l + 1);
            return 0;
        }
    }
    return -1;
}

static int proc_parse_fd_digits(const char *s, size_t n, int *out_fd);
static int proc_lex_trim_dots(const char *in, char *out, size_t outsz);

/* ---- oracle 函数文本（zd_sv.c 原样提取，勿改） ---- */
#include "policy_extract.inc"

/* ---- 语料分发 main（与 Rust policy_driver.rs 逐字节镜像） ---- */
static void print_names(char *buf, size_t n) {
    size_t pos = 0;
    int first = 1;
    while (pos + 19 <= n) {
        unsigned short reclen;
        memcpy(&reclen, buf + pos + 16, 2);
        if (reclen < 20 || pos + reclen > n) break;
        if (!first) putchar(',');
        fputs(buf + pos + 19, stdout);
        first = 0;
        pos += reclen;
    }
}

int main(void) {
    char line[8192];
    int case_no = 0;
    while (fgets(line, sizeof(line), stdin)) {
        size_t l = strlen(line);
        while (l && (line[l - 1] == '\n' || line[l - 1] == '\r')) line[--l] = 0;
        if (line[0] == '#' || line[0] == 0) continue;
        char *tab = strchr(line, '\t');
        char arg[8192] = "";
        char *op = line;
        if (tab) { *tab = 0; snprintf(arg, sizeof(arg), "%s", tab + 1); }
        if (strcmp(op, "SET") == 0) {
            char *eq = strchr(arg, '=');
            if (!eq) continue;
            *eq = 0;
            char *val = eq + 1;
            if (strcmp(arg, "rootfd") == 0) g_rootfd = atoi(val);
            else if (strcmp(arg, "seatfd") == 0) g_vseat.seat_fd = atoi(val);
            else if (strcmp(arg, "pid") == 0) g_pid = atoi(val);
            else if (strcmp(arg, "tid") == 0) g_tid = atoi(val);
            else if (strcmp(arg, "dupret") == 0) g_dupret = (strcmp(val, "x") == 0) ? -1 : atoi(val);
            else if (strcmp(arg, "bind") == 0) {
                /* guest|host|fd|kind */
                char *f1 = strchr(val, '|'); *f1 = 0;
                char *f2 = strchr(f1 + 1, '|'); *f2 = 0;
                char *f3 = strchr(f2 + 1, '|'); *f3 = 0;
                struct bind_ent *b = &g_binds[g_nbinds++];
                snprintf(b->guest, sizeof(b->guest), "%s", val);
                snprintf(b->host, sizeof(b->host), "%s", f1 + 1);
                b->fd = atoi(f2 + 1);
                b->kind = (f3[1] == 'p') ? ZD_BIND_PROC
                          : (f3[1] == 's') ? ZD_BIND_SYS : ZD_BIND_NORMAL;
            } else if (strcmp(arg, "f2h") == 0) {
                char *bar = strchr(val, '|');
                if (!bar) continue;
                *bar = 0;
                g_f2h_fd[g_f2h_n] = atoi(val);
                if (strcmp(bar + 1, "!") == 0) g_f2h_have[g_f2h_n] = 0;
                else { g_f2h_have[g_f2h_n] = 1; snprintf(g_f2h_path[g_f2h_n], 2048, "%s", bar + 1); }
                g_f2h_n++;
            }
            continue;
        }
        case_no++;
        if (strcmp(op, "self") == 0) {
            printf("%d\t%d\n", case_no, proc_self_subpath_allowed(arg));
        } else if (strcmp(op, "suf") == 0) {
            printf("%d\t%d\n", case_no, proc_suffix_allowed(arg));
        } else if (strcmp(op, "sys") == 0) {
            printf("%d\t%d\n", case_no, sys_suffix_allowed(arg));
        } else if (strcmp(op, "flags") == 0) {
            printf("%d\t%d\n", case_no, open_flags_need_write(atoi(arg)));
        } else if (strcmp(op, "gprot") == 0) {
            printf("%d\t%d\n", case_no, policy_guest_path_protected(arg));
        } else if (strcmp(op, "lexnorm") == 0 || strcmp(op, "ltrim") == 0) {
            char out[2048];
            int ret = (op[0] == 'l' && op[1] == 'e') ? zlex_norm(arg, out, sizeof(out))
                                                     : proc_lex_trim_dots(arg, out, sizeof(out));
            if (ret == 0) printf("%d\t%d|%s\n", case_no, ret, out);
            else printf("%d\t%d|-\n", case_no, ret);
        } else if (strcmp(op, "digits") == 0) {
            int fd = -1;
            int r = proc_parse_fd_digits(arg, strlen(arg), &fd);
            printf("%d\t%d|%d\n", case_no, r, r ? fd : -1);
        } else if (strcmp(op, "iint") == 0) {
            printf("%d\t%d\n", case_no, is_internal_fd(atoi(arg)));
        } else if (strcmp(op, "mbind") == 0) {
            const struct bind_ent *b = NULL;
            size_t skip = 0;
            int r = match_bind(arg, &b, &skip);
            if (r == 0) printf("%d\t0|%ld|%zu\n", case_no, (long)(b - g_binds), skip);
            else printf("%d\t-1|-1|0\n", case_no);
        } else if (strcmp(op, "claim") == 0) {
            rec_reset();
            int ret = zclaim_internal_fd_raw(atoi(arg));
            printf("%d\t%d|%s\n", case_no, ret, g_reclen ? g_recbuf : "-");
        } else if (strcmp(op, "pres") == 0) {
            /* kind|hostbind|name|dirfd */
            char kind = arg[0];
            char *f1 = strchr(arg, '|'); if (!f1) { printf("%d\tPARSE\n", case_no); continue; }
            *f1 = 0;
            char *f2 = strchr(f1 + 1, '|'); if (!f2) { printf("%d\tPARSE\n", case_no); continue; }
            *f2 = 0;
            char *f3 = strchr(f2 + 1, '|'); if (!f3) { printf("%d\tPARSE\n", case_no); continue; }
            *f3 = 0;
            struct bind_ent b;
            memset(&b, 0, sizeof(b));
            snprintf(b.guest, sizeof(b.guest), "/proc");
            snprintf(b.host, sizeof(b.host), "%s", f1 + 1);
            b.fd = -1;
            b.kind = (kind == 'p') ? ZD_BIND_PROC : (kind == 's') ? ZD_BIND_SYS : ZD_BIND_NORMAL;
            int ro = 0;
            int r = policy_check_resolved(&b, atoi(f3 + 1), f2 + 1, &ro);
            printf("%d\t%d|%d\n", case_no, r, r == 0 ? ro : 0);
        } else if (strcmp(op, "crange") == 0) {
            /* first,last,flags */
            char *c1 = strchr(arg, ','); if (!c1) { printf("%d\tPARSE\n", case_no); continue; }
            *c1 = 0;
            char *c2 = strchr(c1 + 1, ','); if (!c2) { printf("%d\tPARSE\n", case_no); continue; }
            *c2 = 0;
            rec_reset();
            long r = close_range_skip_internal(
                (unsigned int)strtoul(arg, NULL, 10),
                (unsigned int)strtoul(c1 + 1, NULL, 10),
                (unsigned int)strtoul(c2 + 1, NULL, 10));
            printf("%d\t%ld|%s\n", case_no, r, g_reclen ? g_recbuf : "-");
        } else if (strcmp(op, "gd64") == 0) {
            /* fd|name1,name2,... */
            char *bar = strchr(arg, '|');
            int fd = atoi(arg);
            char *names[256];
            int nnames = 0;
            if (bar) {
                char *tok = strtok(bar + 1, ",");
                while (tok && nnames < 256) { names[nnames++] = tok; tok = strtok(NULL, ","); }
            }
            char replay[4096];
            memset(replay, 0, sizeof(replay));
            size_t off = 0;
            for (int i = 0; i < nnames; i++) {
                size_t nl = strlen(names[i]);
                unsigned short reclen = (unsigned short)(19 + nl + 1);
                uint64_t ino = (uint64_t)i + 1;
                int64_t offv = (int64_t)i + 1;
                memcpy(replay + off, &ino, 8);
                memcpy(replay + off + 8, &offv, 8);
                memcpy(replay + off + 16, &reclen, 2);
                replay[off + 18] = 4;
                memcpy(replay + off + 19, names[i], nl + 1);
                off += reclen;
            }
            memcpy(g_getd_replay, replay, sizeof(replay));
            g_getd_replay_n = off;
            g_getd_served = 0;
            char buf[4096];
            memset(buf, 0, sizeof(buf));
            long out = getdents64_filter(fd, buf, sizeof(buf));
            if (out <= 0) printf("%d\t%ld|-\n", case_no, out);
            else {
                printf("%d\t%ld|", case_no, out);
                print_names(buf, (size_t)out);
                putchar('\n');
            }
        } else {
            printf("%d\tUNSUPPORTED\n", case_no);
        }
    }
    return 0;
}
