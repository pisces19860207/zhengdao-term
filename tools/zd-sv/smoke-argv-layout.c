// 证道终端第一方原型 · zd_sv P0-4 初始栈 argv 连续布局 / libuv / Node 24+26 回归 helper
// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 用途：验证用户态 loader 生成的初始栈 argv 字符串/指针数组连续递增、envp/auxv
//       布局与生产 loader 约定一致，并模拟 libuv uv_setup_args/process.title 的
//       memset 容量边界；随后在 guest 内真实执行 Node 24 LTS 与 Node 26 的
//       process.title='npm'、npm --version、npx --version（含版本/退出/信号记录）。
// 参考行为：生产 rust/proot/src/loader.rs 的 argv 连续布局与
//       tools/proot-integration-test.sh 的 zd-argv-layout 夹具；自写实现，非拷贝。
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#ifndef AT_NULL
#define AT_NULL 0
#endif
#ifndef AT_PHDR
#define AT_PHDR 3
#endif
#ifndef AT_PHENT
#define AT_PHENT 4
#endif
#ifndef AT_PHNUM
#define AT_PHNUM 5
#endif
#ifndef AT_PAGESZ
#define AT_PAGESZ 6
#endif
#ifndef AT_BASE
#define AT_BASE 7
#endif
#ifndef AT_ENTRY
#define AT_ENTRY 9
#endif
#ifndef AT_UID
#define AT_UID 11
#endif
#ifndef AT_EUID
#define AT_EUID 12
#endif
#ifndef AT_GID
#define AT_GID 13
#endif
#ifndef AT_EGID
#define AT_EGID 14
#endif
#ifndef AT_PLATFORM
#define AT_PLATFORM 15
#endif
#ifndef AT_HWCAP
#define AT_HWCAP 16
#endif
#ifndef AT_CLKTCK
#define AT_CLKTCK 17
#endif
#ifndef AT_SECURE
#define AT_SECURE 23
#endif
#ifndef AT_RANDOM
#define AT_RANDOM 25
#endif
#ifndef AT_HWCAP2
#define AT_HWCAP2 26
#endif
#ifndef AT_EXECFN
#define AT_EXECFN 31
#endif
#ifndef AT_SYSINFO_EHDR
#define AT_SYSINFO_EHDR 33
#endif

extern char **environ;

static int g_layout_checks;
static int g_layout_fails;
static int g_node_checks;
static int g_node_fails;

static void check_layout(const char *name, int cond, const char *detail)
{
    g_layout_checks++;
    if (cond) {
        printf("ARGV_LAYOUT_OK %s\n", name);
    } else {
        g_layout_fails++;
        printf("ARGV_LAYOUT_FAIL %s %s\n", name, detail ? detail : "");
    }
}

static void check_node(const char *name, int cond, const char *detail)
{
    g_node_checks++;
    if (cond) {
        printf("ARGV_NODE_OK %s\n", name);
    } else {
        g_node_fails++;
        printf("ARGV_NODE_FAIL %s %s\n", name, detail ? detail : "");
    }
}

static int has_host_leak(const char *s)
{
    if (!s) return 1;
    return strstr(s, "rootfs") != NULL || strstr(s, "/data/") != NULL ||
           strstr(s, "libzd_sv") != NULL || strstr(s, "launcher") != NULL;
}

static size_t bounded_len(const char *s, size_t max)
{
    size_t n = 0;
    if (!s) return max;
    while (n < max && s[n]) n++;
    return n;
}

static void trim_newline(char *s)
{
    size_t n = strlen(s);
    while (n > 0 && (s[n - 1] == '\n' || s[n - 1] == '\r')) {
        s[--n] = 0;
    }
}

static void one_line(char *s)
{
    for (char *p = s; *p; p++) {
        if (*p == '\n' || *p == '\r') *p = ' ';
    }
}

static uint64_t fnv1a_update(uint64_t h, const void *p, size_t n)
{
    const unsigned char *b = (const unsigned char *)p;
    for (size_t i = 0; i < n; i++) {
        h ^= (uint64_t)b[i];
        h *= 1099511628211ULL;
    }
    return h;
}

static uint64_t hash_env_strings(char **envp, int envc)
{
    uint64_t h = 1469598103934665603ULL;
    for (int i = 0; i < envc; i++) {
        size_t n = strlen(envp[i]) + 1;
        h = fnv1a_update(h, envp[i], n);
    }
    return h;
}

static uint64_t hash_auxv(const unsigned long *aux, int pairs)
{
    uint64_t h = 1469598103934665603ULL;
    for (int i = 0; i < pairs; i++) {
        h = fnv1a_update(h, &aux[i * 2], sizeof(unsigned long));
        h = fnv1a_update(h, &aux[i * 2 + 1], sizeof(unsigned long));
    }
    return h;
}

static uint64_t hash_ptrs(char *const *v, int count, uint64_t h)
{
    for (int i = 0; i < count; i++) {
        h = fnv1a_update(h, &v[i], sizeof(v[i]));
    }
    return h;
}

static int aux_has(const unsigned long *aux, int pairs, unsigned long type)
{
    for (int i = 0; i < pairs; i++) {
        if (aux[i * 2] == type) return 1;
        if (aux[i * 2] == AT_NULL) break;
    }
    return 0;
}

static unsigned long aux_get(const unsigned long *aux, int pairs,
                             unsigned long type, int *found)
{
    for (int i = 0; i < pairs; i++) {
        if (aux[i * 2] == type) {
            if (found) *found = 1;
            return aux[i * 2 + 1];
        }
        if (aux[i * 2] == AT_NULL) break;
    }
    if (found) *found = 0;
    return 0;
}

static int overlaps(uintptr_t a, size_t alen, uintptr_t b, size_t blen)
{
    if (alen == 0 || blen == 0) return 0;
    return a < b + blen && b < a + alen;
}

static void __attribute__((noinline)) libuv_fill(void *p, int c, size_t n)
{
    memset(p, c, n);
}

static int run_capture_env(const char *exe, char *const argv[],
                           char *const envp[], char *out, size_t out_cap,
                           int *status_out)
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
        execve(exe, argv, envp);
        fprintf(stderr, "ARGV_NODE_EXEC_FAIL exe=%s errno=%d\n", exe, errno);
        _exit(127);
    }
    close(pp[1]);
    size_t used = 0;
    char tmp[1024];
    for (;;) {
        ssize_t r = read(pp[0], tmp, sizeof(tmp));
        if (r < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (r == 0) break;
        if (used + 1 < out_cap) {
            size_t avail = out_cap - 1 - used;
            size_t take = (size_t)r < avail ? (size_t)r : avail;
            memcpy(out + used, tmp, take);
            used += take;
        }
    }
    out[used] = 0;
    close(pp[0]);
    int st = 0;
    while (waitpid(pid, &st, 0) < 0) {
        if (errno != EINTR) break;
    }
    if (status_out) *status_out = st;
    return 1;
}

static char g_path24[] =
    "PATH=/opt/zd-node24/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
static char g_path26[] =
    "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

static int build_envp(char **dst, int cap, char *path_value)
{
    int n = 0;
    for (char **e = environ; e && *e; e++) {
        if (strncmp(*e, "PATH=", 5) == 0) continue;
        if (n >= cap - 2) break;
        dst[n++] = *e;
    }
    if (n >= cap - 1) return 0;
    dst[n++] = path_value;
    dst[n] = NULL;
    return 1;
}

static int output_has_version(const char *s)
{
    int digit = 0, dot = 0;
    if (!s || !*s) return 0;
    for (const char *p = s; *p; p++) {
        if (*p >= '0' && *p <= '9') digit = 1;
        if (*p == '.') dot = 1;
    }
    return digit && dot;
}

static int node_suite(const char *tag, const char *node_exe, const char *npm_exe,
                      const char *npx_exe, const char *want_prefix,
                      char *path_value)
{
    char *env[512];
    int ok_all = 1;
    if (!build_envp(env, (int)(sizeof(env) / sizeof(env[0])), path_value)) {
        char buf[256];
        snprintf(buf, sizeof(buf), "%s env_build_failed", tag);
        check_node(buf, 0, "too many environment entries");
        return 0;
    }

    int ok_bin = access(node_exe, X_OK) == 0 &&
                 access(npm_exe, X_OK) == 0 &&
                 access(npx_exe, X_OK) == 0;
    {
        char name[128];
        snprintf(name, sizeof(name), "%s_paths_executable", tag);
        check_node(name, ok_bin, node_exe);
    }
    if (!ok_bin) {
        printf("ARGV_NODE_NOT_RUN_%s missing executable\n", tag);
        return 0;
    }

    char out[4096];
    int st = 0;
    char *v_argv[] = {(char *)node_exe, (char *)"--version", NULL};
    memset(out, 0, sizeof(out));
    int ran = run_capture_env(node_exe, v_argv, env, out, sizeof(out), &st);
    trim_newline(out);
    {
        char detail[512];
        snprintf(detail, sizeof(detail), "ran=%d st=%d out=%s", ran, st, out);
        char name[128];
        snprintf(name, sizeof(name), "%s_version_exit0", tag);
        int ok = ran && WIFEXITED(st) && WEXITSTATUS(st) == 0 &&
                 strncmp(out, want_prefix, strlen(want_prefix)) == 0 &&
                 !has_host_leak(out);
        check_node(name, ok, detail);
        if (!ok) ok_all = 0;
        printf("NODE%s_VERSION=%s\n", tag, out);
        if (WIFSIGNALED(st)) printf("NODE%s_VERSION_SIGNAL=%d\n", tag, WTERMSIG(st));
    }

    char *title_argv[] = {
        (char *)node_exe,
        (char *)"-e",
        (char *)"process.title='npm'; console.log('TITLE_READ='+process.title+' PROCESS_VERSION='+process.version);",
        NULL
    };
    memset(out, 0, sizeof(out));
    st = 0;
    ran = run_capture_env(node_exe, title_argv, env, out, sizeof(out), &st);
    trim_newline(out);
    {
        char detail[600];
        int sig = WIFSIGNALED(st) ? WTERMSIG(st) : 0;
        int rc = WIFEXITED(st) ? WEXITSTATUS(st) : -1;
        snprintf(detail, sizeof(detail), "ran=%d rc=%d signal=%d out=%s",
                 ran, rc, sig, out);
        char name[128];
        snprintf(name, sizeof(name), "%s_process_title_npm_exit0_no_signal", tag);
        int ok = ran && WIFEXITED(st) && WEXITSTATUS(st) == 0 && sig == 0 &&
                 strstr(out, "TITLE_READ=npm") != NULL &&
                 strstr(out, "PROCESS_VERSION=") != NULL &&
                 strstr(out, want_prefix) != NULL;
        check_node(name, ok, detail);
        char ol[2048];
        snprintf(ol, sizeof(ol), "%s", out);
        one_line(ol);
        if (sig) printf("NODE%s_TITLE_EXIT=%d SIGNAL=%d OUT=%s\n", tag, rc, sig, ol);
        else printf("NODE%s_TITLE_EXIT=%d SIGNAL=none OUT=%s\n", tag, rc, ol);
        if (ok) {
            printf("ZD_SV_ARGV_NODE%s_TITLE_OK\n", tag);
        } else {
            ok_all = 0;
        }
    }

    char *npm_argv[] = {(char *)npm_exe, (char *)"--version", NULL};
    memset(out, 0, sizeof(out));
    st = 0;
    ran = run_capture_env(npm_exe, npm_argv, env, out, sizeof(out), &st);
    trim_newline(out);
    {
        char detail[600];
        int sig = WIFSIGNALED(st) ? WTERMSIG(st) : 0;
        int rc = WIFEXITED(st) ? WEXITSTATUS(st) : -1;
        snprintf(detail, sizeof(detail), "ran=%d rc=%d signal=%d out=%s",
                 ran, rc, sig, out);
        char name[128];
        snprintf(name, sizeof(name), "%s_npm_version_exit0_no_signal", tag);
        int ok = ran && WIFEXITED(st) && WEXITSTATUS(st) == 0 && sig == 0 &&
                 output_has_version(out);
        check_node(name, ok, detail);
        char ol[1024];
        snprintf(ol, sizeof(ol), "%s", out);
        one_line(ol);
        if (sig) printf("NODE%s_NPM_VERSION_EXIT=%d SIGNAL=%d OUT=%s\n", tag, rc, sig, ol);
        else printf("NODE%s_NPM_VERSION_EXIT=%d SIGNAL=none OUT=%s\n", tag, rc, ol);
        if (ok) printf("ZD_SV_ARGV_NODE%s_NPM_OK\n", tag);
        else ok_all = 0;
    }

    char *npx_argv[] = {(char *)npx_exe, (char *)"--version", NULL};
    memset(out, 0, sizeof(out));
    st = 0;
    ran = run_capture_env(npx_exe, npx_argv, env, out, sizeof(out), &st);
    trim_newline(out);
    {
        char detail[600];
        int sig = WIFSIGNALED(st) ? WTERMSIG(st) : 0;
        int rc = WIFEXITED(st) ? WEXITSTATUS(st) : -1;
        snprintf(detail, sizeof(detail), "ran=%d rc=%d signal=%d out=%s",
                 ran, rc, sig, out);
        char name[128];
        snprintf(name, sizeof(name), "%s_npx_version_exit0_no_signal", tag);
        int ok = ran && WIFEXITED(st) && WEXITSTATUS(st) == 0 && sig == 0 &&
                 output_has_version(out);
        check_node(name, ok, detail);
        char ol[1024];
        snprintf(ol, sizeof(ol), "%s", out);
        one_line(ol);
        if (sig) printf("NODE%s_NPX_VERSION_EXIT=%d SIGNAL=%d OUT=%s\n", tag, rc, sig, ol);
        else printf("NODE%s_NPX_VERSION_EXIT=%d SIGNAL=none OUT=%s\n", tag, rc, ol);
        if (ok) printf("ZD_SV_ARGV_NODE%s_NPX_OK\n", tag);
        else ok_all = 0;
    }

    if (ok_all) printf("ZD_SV_ARGV_NODE%s_OK\n", tag);
    return ok_all;
}

int main(int argc, char **argv, char **envp)
{
    printf("ARGV_LAYOUT_START argc=%d\n", argc);
    if (argc < 3) {
        check_layout("argc_at_least_3", 0, "need at least two guest arguments");
        printf("ZD_SV_ARGV_LAYOUT_CHECKS=%d\nZD_SV_ARGV_LAYOUT_FAILS=%d\n",
               g_layout_checks, g_layout_fails);
        return 1;
    }

    size_t lens[256];
    size_t total = 0;
    int contig = 1;
    int lengths_ok = 1;
    for (int i = 0; i < argc && i < 256; i++) {
        size_t n = bounded_len(argv[i], 1 << 20);
        if (n >= (1u << 20)) lengths_ok = 0;
        lens[i] = n;
        total += n + 1;
        printf("ARGV_ADDR i=%d ptr=%p len=%zu\n", i, (void *)argv[i], n);
    }
    if (argc > 256) lengths_ok = 0;
    check_layout("argv_strings_bounded", lengths_ok, "arg string too long or argc > 256");

    for (int i = 1; i < argc; i++) {
        uintptr_t prev = (uintptr_t)argv[i - 1];
        uintptr_t cur = (uintptr_t)argv[i];
        int ok = cur > prev && cur == prev + lens[i - 1] + 1;
        if (!ok) contig = 0;
        char detail[256];
        snprintf(detail, sizeof(detail),
                 "i=%d prev=%p cur=%p expected=%p", i, (void *)prev,
                 (void *)cur, (void *)(prev + lens[i - 1] + 1));
        char name[64];
        snprintf(name, sizeof(name), "argv_string_contiguous_i%d", i);
        check_layout(name, ok, detail);
    }

    uintptr_t first = (uintptr_t)argv[0];
    uintptr_t last = (uintptr_t)argv[argc - 1];
    uintptr_t argv_end = last + lens[argc - 1] + 1;
    size_t cap = contig && argv_end > first ? (size_t)(argv_end - first) : 0;
    {
        char detail[256];
        snprintf(detail, sizeof(detail), "cap=%zu total=%zu first=%p end=%p",
                 cap, total, (void *)first, (void *)argv_end);
        check_layout("argv_total_span_matches_sum", contig && cap == total, detail);
        printf("ARGV_RANGE first=%p end=%p total=%zu cap=%zu\n",
               (void *)first, (void *)argv_end, total, cap);
    }
    check_layout("argv_null_terminator", argv[argc] == NULL, "");
    check_layout("argv_pointer_array_not_overlapping_strings",
                 (uintptr_t)(argv + argc + 1) <= first,
                 "argv pointer array overlaps string block");

    int ptr_contig = 1;
    for (int i = 1; i <= argc; i++) {
        uintptr_t expect = (uintptr_t)argv + (size_t)i * sizeof(char *);
        if ((uintptr_t)&argv[i] != expect) ptr_contig = 0;
    }
    check_layout("argv_pointer_array_contiguous", ptr_contig, "");
    printf("ARGV_PTR_ARRAY start=%p end_after_null=%p entries=%d\n",
           (void *)argv, (void *)(argv + argc + 1), argc);

    int envc = 0;
    int env_overflow = 0;
    if (!envp) {
        check_layout("envp_non_null", 0, "envp is null");
    } else {
        while (envp[envc]) {
            if (envc >= 4096) {
                env_overflow = 1;
                break;
            }
            envc++;
        }
        check_layout("envp_null_terminated", !env_overflow, "envp not null terminated");
        check_layout("envp_pointer_position_after_argv_null",
                     (uintptr_t)envp == (uintptr_t)(argv + argc + 1), "");
    }

    int env_contig = 1;
    int env_bounded = 1;
    size_t env_total = 0;
    for (int i = 0; i < envc; i++) {
        size_t n = bounded_len(envp[i], 1 << 20);
        if (n >= (1u << 20)) env_bounded = 0;
        env_total += n + 1;
        if (i == 0 && (uintptr_t)envp[0] != argv_end) env_contig = 0;
        if (i > 0) {
            uintptr_t prev = (uintptr_t)envp[i - 1];
            uintptr_t cur = (uintptr_t)envp[i];
            if (!(cur > prev && cur == prev + bounded_len(envp[i - 1], 1 << 20) + 1)) {
                env_contig = 0;
            }
        }
    }
    check_layout("envp_strings_bounded", env_bounded, "");
    check_layout("envp_first_string_follows_argv_block",
                 envc > 0 ? ((uintptr_t)envp[0] == argv_end) : 1, "");
    check_layout("envp_strings_ascending_contiguous", env_contig, "");
    uintptr_t env_end = envc > 0 ? (uintptr_t)envp[envc - 1] +
                                      bounded_len(envp[envc - 1], 1 << 20) + 1
                                : argv_end;
    printf("ENVP_RANGE ptr_array=%p end_after_null=%p first_str=%p end=%p count=%d total=%zu\n",
           (void *)envp, (void *)(envp ? envp + envc + 1 : NULL),
           envc > 0 ? (void *)envp[0] : NULL, (void *)env_end, envc, env_total);

    unsigned long *aux = NULL;
    int aux_pairs = 0;
    int aux_found_null = 0;
    if (envp && !env_overflow) {
        aux = (unsigned long *)(envp + envc + 1);
        for (int i = 0; i < 64; i++) {
            aux_pairs++;
            if (aux[i * 2] == AT_NULL) {
                aux_found_null = 1;
                break;
            }
        }
    }
    check_layout("auxv_null_terminated", aux != NULL && aux_found_null, "");
    check_layout("auxv_after_envp_null", aux != NULL &&
                 (uintptr_t)aux == (uintptr_t)(envp + envc + 1), "");
    check_layout("stack_regions_ordered",
                 aux != NULL &&
                 (uintptr_t)(argv + argc + 1) <= (uintptr_t)aux &&
                 (uintptr_t)(aux + (size_t)aux_pairs * 2) <= first,
                 "expected pointer arrays < auxv < argv strings");

    const unsigned long required_aux[] = {
        AT_PHDR, AT_PHENT, AT_PHNUM, AT_PAGESZ, AT_BASE, AT_ENTRY,
        AT_UID, AT_EUID, AT_GID, AT_EGID, AT_PLATFORM, AT_HWCAP,
        AT_CLKTCK, AT_SECURE, AT_RANDOM, AT_HWCAP2, AT_EXECFN
    };
    if (aux && aux_found_null) {
        for (size_t i = 0; i < sizeof(required_aux) / sizeof(required_aux[0]); i++) {
            char name[64];
            snprintf(name, sizeof(name), "auxv_has_%lu", required_aux[i]);
            check_layout(name, aux_has(aux, aux_pairs, required_aux[i]), "");
        }
        int f = 0;
        unsigned long pagesz = aux_get(aux, aux_pairs, AT_PAGESZ, &f);
        check_layout("auxv_pagesz_matches_sysconf",
                     f && pagesz == (unsigned long)sysconf(_SC_PAGESIZE), "");
        unsigned long phdr = aux_get(aux, aux_pairs, AT_PHDR, &f);
        check_layout("auxv_phdr_nonzero", f && phdr != 0, "");
        unsigned long phnum = aux_get(aux, aux_pairs, AT_PHNUM, &f);
        check_layout("auxv_phnum_nonzero", f && phnum != 0, "");
        unsigned long entry = aux_get(aux, aux_pairs, AT_ENTRY, &f);
        check_layout("auxv_entry_nonzero", f && entry != 0, "");
        unsigned long clktck = aux_get(aux, aux_pairs, AT_CLKTCK, &f);
        check_layout("auxv_clktck_nonzero", f && clktck != 0, "");
        unsigned long secure = aux_get(aux, aux_pairs, AT_SECURE, &f);
        check_layout("auxv_secure_zero", f && secure == 0, "");

        unsigned long platform = aux_get(aux, aux_pairs, AT_PLATFORM, &f);
        const char *plat = (const char *)(uintptr_t)platform;
        int plat_ok = f && plat && strcmp(plat, "aarch64") == 0;
        check_layout("auxv_platform_aarch64", plat_ok, plat ? plat : "(null)");
        printf("AUXV_PLATFORM=%s\n", plat ? plat : "(null)");

        unsigned long random_ptr = aux_get(aux, aux_pairs, AT_RANDOM, &f);
        int random_ok = f && random_ptr != 0 &&
                        !overlaps((uintptr_t)random_ptr, 16, first, total) &&
                        !overlaps((uintptr_t)random_ptr, 16, (uintptr_t)aux,
                                  (size_t)aux_pairs * 2 * sizeof(unsigned long));
        check_layout("auxv_at_random_ptr_outside_argv_auxv", random_ok, "");
        unsigned char rnd_before[16];
        memset(rnd_before, 0, sizeof(rnd_before));
        if (random_ok) memcpy(rnd_before, (const void *)(uintptr_t)random_ptr, 16);
        check_layout("auxv_at_random_16_bytes_readable", random_ok, "");
        printf("AUXV_AT_RANDOM=%p\n", (void *)(uintptr_t)random_ptr);

        unsigned long execfn = aux_get(aux, aux_pairs, AT_EXECFN, &f);
        const char *execfn_s = (const char *)(uintptr_t)execfn;
        size_t execfn_len = execfn_s ? bounded_len(execfn_s, 4096) : 4096;
        int execfn_ok = f && execfn_s && execfn_len < 4096 &&
                        execfn_s[0] == '/' && !has_host_leak(execfn_s);
        check_layout("auxv_at_execfn_guest_abs_path", execfn_ok,
                     execfn_s ? execfn_s : "(null)");
        check_layout("auxv_at_execfn_matches_argv0",
                     execfn_ok && strcmp(execfn_s, argv[0]) == 0,
                     execfn_s ? execfn_s : "(null)");
        char exebuf[1024];
        ssize_t en = readlink("/proc/self/exe", exebuf, sizeof(exebuf) - 1);
        if (en > 0) {
            exebuf[en] = 0;
            check_layout("auxv_at_execfn_matches_proc_self_exe",
                         execfn_ok && strcmp(execfn_s, exebuf) == 0, exebuf);
        } else {
            printf("ARGV_INFO proc_self_exe_readlink_unavailable errno=%d\n", errno);
        }
        printf("AUXV_AT_EXECFN=%p path=%s\n", (void *)(uintptr_t)execfn,
               execfn_s ? execfn_s : "(null)");
        printf("AUXV_RANGE start=%p pairs=%d end_after_null=%p\n",
               (void *)aux, aux_pairs,
               (void *)(aux + (size_t)aux_pairs * 2));

        // libuv-style process.title overwrite capacity and boundary preservation.
        if (contig && cap == total && cap > 0) {
            unsigned char before_guard[16];
            unsigned char after_guard[16];
            memcpy(before_guard, (const void *)(first - 16), sizeof(before_guard));
            memcpy(after_guard, (const void *)(first + cap), sizeof(after_guard));
            uint64_t env_h = hash_env_strings(envp, envc);
            uint64_t aux_h = hash_auxv(aux, aux_pairs);
            uint64_t ptr_h = hash_ptrs(argv, argc + 1, 1469598103934665603ULL);
            ptr_h = hash_ptrs(envp, envc + 1, ptr_h);
            char *last_ptr = argv[argc - 1];

            char name[64];
            libuv_fill((void *)first, 'X', cap);
            int fill_ok = 1;
            for (size_t i = 0; i < cap; i++) {
                if (((unsigned char *)first)[i] != (unsigned char)'X') fill_ok = 0;
            }
            check_layout("libuv_memset_fill_within_argv_cap", fill_ok, "");
            snprintf(name, sizeof(name), "libuv_memset_keeps_before_guard");
            check_layout(name, memcmp(before_guard, (const void *)(first - 16),
                                      sizeof(before_guard)) == 0, "");
            snprintf(name, sizeof(name), "libuv_memset_keeps_after_env_guard");
            check_layout(name, memcmp(after_guard, (const void *)(first + cap),
                                      sizeof(after_guard)) == 0, "");
            snprintf(name, sizeof(name), "libuv_memset_keeps_env_strings");
            check_layout(name, hash_env_strings(envp, envc) == env_h, "");
            snprintf(name, sizeof(name), "libuv_memset_keeps_auxv");
            check_layout(name, hash_auxv(aux, aux_pairs) == aux_h, "");
            snprintf(name, sizeof(name), "libuv_memset_keeps_pointer_arrays");
            uint64_t ptr_h2 = hash_ptrs(argv, argc + 1, 1469598103934665603ULL);
            ptr_h2 = hash_ptrs(envp, envc + 1, ptr_h2);
            check_layout(name, ptr_h2 == ptr_h && argv[argc] == NULL, "");

            libuv_fill((void *)first, '\0', cap);
            int zero_ok = 1;
            for (size_t i = 0; i < cap; i++) {
                if (((unsigned char *)first)[i] != 0) zero_ok = 0;
            }
            check_layout("libuv_memset_zero_within_argv_cap", zero_ok, "");
            memcpy((void *)first, "npm", 3);
            check_layout("libuv_title_first_arg_is_npm",
                         strcmp(argv[0], "npm") == 0, argv[0]);
            check_layout("libuv_title_last_arg_ptr_unchanged",
                         argv[argc - 1] == last_ptr, "");
            check_layout("libuv_title_keeps_env_and_auxv",
                         hash_env_strings(envp, envc) == env_h &&
                         hash_auxv(aux, aux_pairs) == aux_h &&
                         memcmp(after_guard, (const void *)(first + cap),
                                sizeof(after_guard)) == 0, "");
            check_layout("libuv_title_keeps_random_16_bytes",
                         random_ok &&
                         memcmp(rnd_before, (const void *)(uintptr_t)random_ptr,
                                16) == 0, "");
            printf("ARGV_MEMSET_OK first=%p cap=%zu title=%s\n",
                   (void *)first, cap, argv[0]);
        } else {
            printf("ARGV_MEMSET_SKIPPED invalid_argv_layout contig=%d cap=%zu total=%zu\n",
                   contig, cap, total);
        }
    }

    // Real Node 24 LTS and Node 26 process.title/npm/npx within the guest.
    int node24 = node_suite("24", "/opt/zd-node24/bin/node",
                            "/opt/zd-node24/bin/npm",
                            "/opt/zd-node24/bin/npx", "v24.", g_path24);
    int node26 = node_suite("26", "/usr/bin/node",
                            "/usr/bin/npm",
                            "/usr/bin/npx", "v26.", g_path26);
    (void)node24;
    (void)node26;

    printf("ZD_SV_ARGV_LAYOUT_CHECKS=%d\n", g_layout_checks);
    printf("ZD_SV_ARGV_LAYOUT_FAILS=%d\n", g_layout_fails);
    printf("ZD_SV_ARGV_NODE_CHECKS=%d\n", g_node_checks);
    printf("ZD_SV_ARGV_NODE_FAILS=%d\n", g_node_fails);
    if (g_layout_fails == 0) printf("ZD_SV_ARGV_LAYOUT_OK\n");
    if (g_node_fails == 0) printf("ZD_SV_ARGV_NODE_OK\n");
    if (g_layout_fails == 0 && g_node_fails == 0) {
        printf("ZD_SV_ARGV_P0_4_OK\n");
        fflush(stdout);
        return 0;
    }
    fflush(stdout);
    return 1;
}