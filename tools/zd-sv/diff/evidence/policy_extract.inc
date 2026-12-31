static size_t zslen(const char *s)
{
    size_t n = 0;
    while (s && s[n]) n++;
    return n;
}

static int zscmp(const char *a, const char *b)
{
    while (*a && *a == *b) { a++; b++; }
    return (unsigned char)*a - (unsigned char)*b;
}

static int zsncmp(const char *a, const char *b, size_t n)
{
    for (size_t i = 0; i < n; i++) {
        unsigned char ca = (unsigned char)a[i], cb = (unsigned char)b[i];
        if (ca != cb) return (int)ca - (int)cb;
        if (ca == 0) return 0;
    }
    return 0;
}

static int zscpy(char *dst, size_t cap, const char *src)
{
    size_t i = 0;
    if (!cap) return -1;
    while (src[i] && i + 1 < cap) {
        dst[i] = src[i];
        i++;
    }
    dst[i] = 0;
    return src[i] ? -1 : 0;
}

static int zscat(char *dst, size_t cap, const char *src)
{
    size_t n = zslen(dst);
    if (n >= cap) return -1;
    return zscpy(dst + n, cap - n, src);
}

static void zmemcpy(void *dst, const void *src, size_t n);

// Lexically normalize an absolute path ("." and ".." collapsed, no trailing
// slash except root). Used only for the logical guest cwd fallback.
static int zlex_norm(const char *in, char *out, size_t outsz)
{
    if (!in || in[0] != '/' || outsz < 2) return -1;
    size_t o = 1;
    out[0] = '/';
    const char *p = in;
    while (*p) {
        while (*p == '/') p++;
        if (!*p) break;
        const char *s = p;
        while (*p && *p != '/') p++;
        size_t len = (size_t)(p - s);
        if (len == 1 && s[0] == '.') continue;
        if (len == 2 && s[0] == '.' && s[1] == '.') {
            if (o > 1) {
                o--;
                while (o > 1 && out[o - 1] != '/') o--;
                if (o > 1) o--;
            }
            continue;
        }
        if (o > 1) {
            if (o + 1 >= outsz) return -1;
            out[o++] = '/';
        }
        if (o + len >= outsz) return -1;
        zmemcpy(out + o, s, len);
        o += len;
    }
    out[o] = 0;
    return 0;
}

// Trim leading slashes; return pointer to first non-slash char.
static const char *skip_slashes(const char *p)
{
    while (*p == '/') p++;
    return p;
}

static int zfd_alive(int fd)
{
    if (fd < 0) return 0;
    long r = gate6(__NR_fcntl, fd, F_GETFD, 0, 0, 0, 0);
    return r >= 0;
}

static int zfd_is_socket(int fd)
{
    if (fd < 0 || !zfd_alive(fd)) return 0;
    long fl = gate6(__NR_fcntl, fd, F_GETFL, 0, 0, 0, 0);
    if (fl < 0) return 0;
#ifdef O_PATH
    if ((fl & O_PATH) != 0) return 0; // O_PATH fd has no socket f_op
#endif
    struct stat st;
    long fr = gate6(__NR_fstat, fd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    return fr == 0 && S_ISSOCK(st.st_mode);
}

static int is_internal_fd(int fd)
{
    if (fd < 0) return 0;
    if (fd == g_rootfd) return 1;
    if (g_vseat.seat_fd >= 0 && fd == g_vseat.seat_fd) return 1;
    for (int i = 0; i < g_nbinds; i++) {
        if (fd == g_binds[i].fd) return 1;
    }
    return 0;
}

/* T35 A: guest fd is the vseat seat stream (0/1/2 socket or a dup of it).
 * Identity is the socket dev/ino recorded once at vseat_init(); this survives
 * dup/open(/dev/tty) and does not depend on the descriptor number. */
static int vseat_fd_is_seat(int fd)
{
    if (!g_vseat.configured || !g_vseat.have_stream_id) return 0;
    if (fd < 0 || is_internal_fd(fd)) return 0;
    struct stat st;
    long fr = gate6(__NR_fstat, fd, (long)(uintptr_t)&st, 0, 0, 0, 0);
    return fr == 0 && S_ISSOCK(st.st_mode) &&
           st.st_dev == g_vseat.stream_dev && st.st_ino == g_vseat.stream_ino;
}

static int zclaim_internal_fd_raw(long fd)
{
    if (fd < 0) return (int)fd;
    if (fd >= ZD_INTERNAL_FD_MIN) return (int)fd;
    long nf = gate6(__NR_fcntl, fd, F_DUPFD_CLOEXEC, ZD_INTERNAL_FD_MIN, 0, 0, 0);
    if (nf < 0) {
        gate6(__NR_close, fd, 0, 0, 0, 0, 0);
        return -1;
    }
    gate6(__NR_close, fd, 0, 0, 0, 0, 0);
    return (int)nf;
}

static void ensure_rootfd(void)
{
    if (g_rootfd >= 0 && zfd_alive(g_rootfd)) return;
    long nf = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)g_root_host,
                    O_PATH | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (nf >= 0) g_rootfd = zclaim_internal_fd_raw(nf);
}

static void ensure_bindfd(struct bind_ent *b)
{
    if (!b) return;
    if (b->fd >= 0 && zfd_alive(b->fd)) return;
    long nf = gate6(__NR_openat, AT_FDCWD, (long)(uintptr_t)b->host,
                    O_PATH | O_DIRECTORY | O_CLOEXEC, 0, 0, 0);
    if (nf >= 0) b->fd = zclaim_internal_fd_raw(nf);
}

static int match_bind(const char *path, const struct bind_ent **out, size_t *out_skip)
{
    // Select the most specific (longest guest prefix) bind so a nested bind
    // such as /dev/shm=... overrides /dev=... regardless of env order.
    int best = -1;
    size_t best_len = 0;
    for (int i = 0; i < g_nbinds; i++) {
        size_t n = zslen(g_binds[i].guest);
        if (n == 0 || n <= best_len) continue;
        if (zsncmp(path, g_binds[i].guest, n) == 0 &&
            (path[n] == 0 || path[n] == '/')) {
            best = i;
            best_len = n;
        }
    }
    if (best < 0) return -1;
    ensure_bindfd(&g_binds[best]);
    if (g_binds[best].fd < 0) return -1;
    *out = &g_binds[best];
    *out_skip = best_len;
    return 0;
}

static int proc_parse_fd_digits(const char *s, size_t n, int *out_fd)
{
    if (!s || n == 0 || n > 10) return 0;
    long v = 0;
    for (size_t i = 0; i < n; i++) {
        if (s[i] < '0' || s[i] > '9') return 0;
        v = v * 10 + (s[i] - '0');
        if (v > 0x7fffffffL) return 0;
    }
    *out_fd = (int)v;
    return 1;
}

static int proc_lex_trim_dots(const char *in, char *out, size_t outsz)
{
    if (!in || in[0] != '/' || outsz < 2) return -1;
    size_t o = 1;
    out[0] = '/';
    const char *p = in;
    while (*p) {
        while (*p == '/') p++;
        if (!*p) break;
        const char *s = p;
        while (*p && *p != '/') p++;
        size_t len = (size_t)(p - s);
        if (len == 1 && s[0] == '.') continue;
        if (len == 2 && s[0] == '.' && s[1] == '.') return -1;
        if (o > 1) {
            if (o + 1 >= outsz) return -1;
            out[o++] = '/';
        }
        if (o + len >= outsz) return -1;
        zmemcpy(out + o, s, len);
        o += len;
    }
    out[o] = 0;
    return 0;
}


static int policy_comp_eq(const char *s, size_t n, const char *lit)
{
    size_t ll = zslen(lit);
    return n == ll && zsncmp(s, lit, ll) == 0;
}

static int proc_self_subpath_allowed(const char *sub)
{
    if (!sub || !*sub) return 1;
    const char *p = sub;
    while (*p == '/') p++;
    if (!*p) return 1;
    const char *e = p;
    while (*e && *e != '/') e++;
    size_t n = (size_t)(e - p);
    const char *rest = e;
    if (policy_comp_eq(p, n, "status") || policy_comp_eq(p, n, "maps") ||
        policy_comp_eq(p, n, "comm") ||
        policy_comp_eq(p, n, "root") || policy_comp_eq(p, n, "exe") ||
        policy_comp_eq(p, n, "cwd")) {
        return *rest == 0;
    }
    if (policy_comp_eq(p, n, "task")) {
        if (*rest == 0) return 1;
        if (*rest != '/') return 0;
        const char *t = rest + 1;
        const char *te = t;
        while (*te >= '0' && *te <= '9') te++;
        int tid = 0;
        if (te == t || *te != '/' ||
            !proc_parse_fd_digits(t, (size_t)(te - t), &tid) ||
            tid != zgettid()) {
            return 0;
        }
        const char *leaf = te + 1;
        return zscmp(leaf, "exe") == 0 || zscmp(leaf, "cwd") == 0 ||
               zscmp(leaf, "root") == 0;
    }
    if (policy_comp_eq(p, n, "fd")) {
        if (*rest == 0) return 1;
        if (*rest != '/') return 0;
        const char *q = rest + 1;
        if (!*q) return 0;
        // /dev/fd/exe resolves through /proc/self/fd/exe to the same virtual
        // guest executable link handled by proc_virtual_link_target_at().
        if (zscmp(q, "exe") == 0) return 1;
        for (const char *t = q; *t; t++) {
            if (*t < '0' || *t > '9') return 0;
        }
        return 1;
    }
    return 0;
}

static int proc_suffix_allowed(const char *suf)
{
    if (!suf || suf[0] != '/') return 0;
    // Never expose zd_sv's own directory fds through /proc/self/fd/<n>.
    {
        const char *q = suf;
        while (*q) {
            while (*q == '/') q++;
            const char *cs = q;
            while (*q && *q != '/') q++;
            size_t cl = (size_t)(q - cs);
            if (policy_comp_eq(cs, cl, "fd")) {
                while (*q == '/') q++;
                int fdn = 0, digits = 0;
                while (*q >= '0' && *q <= '9') {
                    if (++digits > 9) return 0;
                    fdn = fdn * 10 + (*q - '0');
                    q++;
                }
                if (digits && *q == 0 && is_internal_fd(fdn)) return 0;
                break;
            }
        }
    }
    const char *p = suf + 1;
    if (!*p) return 0;
    const char *slash = p;
    while (*slash && *slash != '/') slash++;
    size_t c1 = (size_t)(slash - p);
    const char *rest = slash;
    if (policy_comp_eq(p, c1, "self") || policy_comp_eq(p, c1, "thread-self")) {
        if (*rest == 0) return 1;
        return proc_self_subpath_allowed(rest + 1);
    }
    static const char *static_files[] = {
        "cpuinfo", "meminfo", "stat", "loadavg",
    };
    if (*rest == 0) {
        for (unsigned i = 0; i < sizeof(static_files) / sizeof(static_files[0]); i++) {
            if (policy_comp_eq(p, c1, static_files[i])) return 1;
        }
    }
    int pid = 0, digits = 0;
    for (size_t i = 0; i < c1; i++) {
        if (p[i] < '0' || p[i] > '9') return 0;
        if (++digits > 9) return 0;
        pid = pid * 10 + (p[i] - '0');
    }
    if (digits == 0 || pid != zgetpid()) return 0;
    if (*rest == 0) return 1;
    if (*rest != '/') return 0;
    return proc_self_subpath_allowed(rest + 1);
}

static int sys_suffix_allowed(const char *suf)
{
    static const char *allowed[] = {
        "/devices/system/cpu/online",
        "/devices/system/cpu/present",
        "/devices/system/cpu/possible",
    };
    if (!suf) return 0;
    for (unsigned i = 0; i < sizeof(allowed) / sizeof(allowed[0]); i++) {
        if (zscmp(suf, allowed[i]) == 0) return 1;
    }
    return 0;
}

// Enforce the /proc and /sys exposure policy on a resolved target. Returns 0
// when allowed (and marks the resolution read-only for protected binds), or
// -ENOENT when hidden; fail closed if the host path cannot be derived.
static int policy_check_resolved(const struct bind_ent *b, int dirfd,
                                 const char *name, int *out_ro)
{
    if (!b || b->kind == ZD_BIND_NORMAL) return 0;
    if (g_stats_enabled) g_stats.policy_checks++;
    char dir[1024];
    if (fd_to_host_path(dirfd, dir, sizeof(dir)) != 0) return -ENOENT;
    size_t dl = zslen(dir);
    while (dl > 1 && dir[dl - 1] == '/') dir[--dl] = 0;
    char host[2048];
    int dot = (!name || !name[0] || zscmp(name, ".") == 0);
    if (!dot) {
        size_t nl = zslen(name);
        if (dl + 1 + nl + 1 > sizeof(host)) return -ENOENT;
        zmemcpy(host, dir, dl);
        host[dl] = '/';
        zmemcpy(host + dl + 1, name, nl + 1);
    } else {
        if (dl + 1 > sizeof(host)) return -ENOENT;
        zmemcpy(host, dir, dl);
        host[dl] = 0;
    }
    size_t bh = zslen(b->host);
    while (bh > 1 && b->host[bh - 1] == '/') bh--;
    if (bh == 0 || zslen(host) < bh || zsncmp(host, b->host, bh) != 0) {
        return -ENOENT;
    }
    if (host[bh] != 0 && host[bh] != '/') return -ENOENT;
    const char *suf = host + bh;
    int ok = (b->kind == ZD_BIND_PROC) ? proc_suffix_allowed(suf)
                                       : sys_suffix_allowed(suf);
    if (!ok) return -ENOENT;
    if (out_ro) *out_ro = 1;
    return 0;
}

static int open_flags_need_write(int flags)
{
    if ((flags & O_ACCMODE) != O_RDONLY) return 1;
    if (flags & (O_CREAT | O_TRUNC | O_APPEND)) return 1;
#ifdef O_TMPFILE
    if ((flags & O_TMPFILE) == O_TMPFILE) return 1;
#endif
    return 0;
}

static int policy_guest_path_protected(const char *gp)
{
    if (!gp) return 0;
    if (zsncmp(gp, "/proc", 5) == 0 && (gp[5] == 0 || gp[5] == '/')) return 1;
    if (zsncmp(gp, "/sys", 4) == 0 && (gp[4] == 0 || gp[4] == '/')) return 1;
    return 0;
}


static long close_range_skip_internal(unsigned int first, unsigned int last,
                                      unsigned int flags)
{
    unsigned int internal[ZD_MAX_BINDS + 3];
    int n = 0;
    if (first > last) {
        return gate6(__NR_close_range, first, last, flags, 0, 0, 0);
    }
    if (flags & ~(CLOSE_RANGE_CLOEXEC | CLOSE_RANGE_UNSHARE)) {
        return -EINVAL;
    }
    if (g_rootfd >= 0 && (unsigned int)g_rootfd >= first &&
        (unsigned int)g_rootfd <= last) internal[n++] = (unsigned int)g_rootfd;
    if (g_vseat.seat_fd >= 0 && (unsigned int)g_vseat.seat_fd >= first &&
        (unsigned int)g_vseat.seat_fd <= last) {
        internal[n++] = (unsigned int)g_vseat.seat_fd;
    }
    for (int i = 0; i < g_nbinds; i++) {
        if (g_binds[i].fd >= 0 && (unsigned int)g_binds[i].fd >= first &&
            (unsigned int)g_binds[i].fd <= last) {
            internal[n++] = (unsigned int)g_binds[i].fd;
        }
    }
    if (n == 0) return gate6(__NR_close_range, first, last, flags, 0, 0, 0);
    if (flags & CLOSE_RANGE_UNSHARE) {
        // Crossing internal fds forces us to split the close into subranges.
        // Trigger the kernel's files_struct unshare up front via CLOEXEC on an
        // internal fd that is already CLOEXEC, so UNSHARE always takes effect
        // even when the requested range contains only internal fds.
        ensure_rootfd();
        if (g_rootfd < 0) return -EBADF;
        long ur = gate6(__NR_close_range, g_rootfd, g_rootfd,
                        CLOSE_RANGE_UNSHARE | CLOSE_RANGE_CLOEXEC, 0, 0, 0);
        if (ur < 0) return ur;
        flags &= ~CLOSE_RANGE_UNSHARE;
    }
    for (int i = 0; i < n; i++) {
        for (int j = i + 1; j < n; j++) {
            if (internal[j] < internal[i]) {
                unsigned int t = internal[i];
                internal[i] = internal[j];
                internal[j] = t;
            }
        }
    }
    unsigned int cur = first;
    long rr = 0;
    for (int i = 0; i < n; i++) {
        unsigned int fd = internal[i];
        if (fd < cur) continue;
        if (fd > last) break;
        if (cur < fd) {
            rr = gate6(__NR_close_range, cur, fd - 1, flags, 0, 0, 0);
            if (rr < 0) return rr;
        }
        if (fd == last) {
            return rr;
        }
        cur = fd + 1;
    }
    if (cur <= last) {
        rr = gate6(__NR_close_range, cur, last, flags, 0, 0, 0);
    }
    return rr;
}

static long getdents64_filter(int fd, void *buf, size_t count)
{
    char hp[2048];
    int filter = 0;
    if (fd_to_host_path(fd, hp, sizeof(hp)) == 0) {
        size_t hl = zslen(hp);
        if (hl >= 9 && zsncmp(hp, "/proc/", 6) == 0 &&
            zscmp(hp + hl - 3, "/fd") == 0) {
            filter = 1;
        }
    }
    for (;;) {
        long n = gate6(ZD_NR_getdents64, fd, (long)(uintptr_t)buf,
                       (long)count, 0, 0, 0);
        if (n <= 0 || !filter) return n;
        size_t pos = 0, out = 0;
        while (pos + offsetof(struct zd_dirent64, d_name) <= (size_t)n) {
            struct zd_dirent64 *d =
                (struct zd_dirent64 *)((char *)buf + pos);
            if (d->d_reclen < offsetof(struct zd_dirent64, d_name) + 1 ||
                pos + d->d_reclen > (size_t)n) {
                break;
            }
            int keep = 1;
            int val = 0, digits = 0, alldig = 1;
            size_t maxn = d->d_reclen - offsetof(struct zd_dirent64, d_name);
            for (size_t i = 0; i < maxn && d->d_name[i]; i++) {
                char c = d->d_name[i];
                if (c >= '0' && c <= '9') {
                    digits++;
                    if (digits <= 9) val = val * 10 + (c - '0');
                } else {
                    alldig = 0;
                    break;
                }
            }
            if (alldig && digits > 0 && digits <= 9 && is_internal_fd(val)) {
                keep = 0;
            }
            if (keep) {
                if (out != pos) {
                    for (size_t k = 0; k < d->d_reclen; k++) {
                        ((char *)buf)[out + k] = ((char *)buf)[pos + k];
                    }
                }
                out += d->d_reclen;
            }
            pos += d->d_reclen;
        }
        if (out > 0) return (long)out;
    }
}
