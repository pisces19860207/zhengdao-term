#!/bin/bash
# 证道终端第一方原型 · zd_sv /proc /sys 暴露面收敛与只读回归（在 guest rootfs 内运行）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 覆盖：/proc 白名单（self/thread-self/自身 pid/少量静态文件）、/sys 仅放
#       cpu online/present/possible，拒绝目录枚举与跨进程读取，拒绝写操作、
#       chdir/fchdir 进入受保护 bind，并确认 /proc/self/root 仍钳制到 guest root。
set -eu

python3 - <<'PY'
import ctypes
import errno
import os
import socket
import sys

fails = 0
checks = 0
DENY = (errno.ENOENT, errno.EACCES, errno.EROFS, errno.EPERM)


def check(name, cond, detail=""):
    global fails, checks
    checks += 1
    if cond:
        print("POLICY_OK", name)
    else:
        fails += 1
        print("POLICY_FAIL", name, detail)


def errno_of(fn):
    try:
        r = fn()
        if isinstance(r, int) and r >= 0 and fn is os.open:
            os.close(r)
        return 0
    except OSError as e:
        return e.errno


# 1) /proc 根与跨进程条目不可见/不可读。
check("proc_root_open_denied",
      errno_of(lambda: os.open("/proc", os.O_RDONLY | os.O_DIRECTORY)) in DENY)
check("proc_root_list_denied",
      errno_of(lambda: os.listdir("/proc")) in DENY)
check("proc_pid1_cmdline_denied",
      errno_of(lambda: os.open("/proc/1/cmdline", os.O_RDONLY)) in DENY)
check("proc_pid1_stat_denied",
      errno_of(lambda: os.stat("/proc/1")) in DENY)

# 2) 自身必需只读视图仍可用。
for path in ("/proc/self/status", "/proc/self/maps", "/proc/self/comm",
             "/proc/cpuinfo", "/proc/meminfo"):
    try:
        with open(path, "rb") as f:
            data = f.read(256)
        ok = len(data) > 0
        detail = "len=%d" % len(data)
    except OSError as e:
        ok = False
        detail = repr(e)
    check("proc_read_" + path.strip("/").replace("/", "_"), ok, detail)

try:
    tasks = os.listdir("/proc/self/task")
    check("proc_self_task_list", os.getpid() in [int(t) for t in tasks], repr(tasks[:8]))
except OSError as e:
    check("proc_self_task_list", False, repr(e))

check("proc_self_stat_allowed", errno_of(lambda: os.stat("/proc/self")) == 0)

# /proc/self/root 是 guest 视角的根，仍只能落到 rootfs 内的 guest 文件。
try:
    a = open("/etc/debian_version", "rb").read()
    b = open("/proc/self/root/etc/debian_version", "rb").read()
    check("proc_self_root_stays_guest", a == b and len(a) > 0,
          "a=%r b=%r" % (a[:32], b[:32]))
except OSError as e:
    check("proc_self_root_stays_guest", False, repr(e))

# /proc/self/fd 只读链接仍可用（fd 校验基础设施依赖）。
fd = os.open("/etc/debian_version", os.O_RDONLY | os.O_CLOEXEC)
try:
    link = os.readlink("/proc/self/fd/%d" % fd)
    check("proc_self_fd_readlink", link.startswith("/"), repr(link))
except OSError as e:
    check("proc_self_fd_readlink", False, repr(e))
finally:
    os.close(fd)

# 3) 自身 pid 中会泄漏宿主挂载表/宿主可执行文件路径的条目被隐藏。
for path in ("/proc/self/mounts", "/proc/self/mountinfo", "/proc/self/mountstats",
             "/proc/self/smaps", "/proc/self/numa_maps", "/proc/self/pagemap",
             "/proc/self/mem", "/proc/version",
             "/proc/uptime", "/proc/sys/kernel/hostname"):
    check("proc_hide_" + path.strip("/").replace("/", "_"),
          errno_of(lambda p=path: os.open(p, os.O_RDONLY)) in DENY)

# P0-2: /proc/self/exe now resolves to the guest executable path and open
# follows to the guest file, never to the host launcher/loader path.
try:
    exe_link = os.readlink("/proc/self/exe")
    root_env = os.environ.get("ZD_SV_ROOT", "")
    if not root_env and os.environ.get("ZD_SV_HOST_ROOT"):
        root_env = os.environ["ZD_SV_HOST_ROOT"]
    ok = (exe_link.startswith("/") and "rootfs" not in exe_link
          and not (root_env and exe_link.startswith(root_env))
          and not exe_link.startswith("/data/") and os.path.exists(exe_link))
    with open("/proc/self/exe", "rb") as f:
        ok = ok and f.read(4) == b"\x7fELF"
    check("proc_self_exe_readlink_guest", ok, repr(exe_link))
except OSError as e:
    check("proc_self_exe_readlink_guest", False, repr(e))
try:
    root_link = os.readlink("/proc/self/root")
    check("proc_self_root_readlink_root", root_link == "/", repr(root_link))
except OSError as e:
    check("proc_self_root_readlink_root", False, repr(e))

# 4) /proc 写操作与元数据变更必须被拒绝（seccomp 路径 trap + 只读策略）。
check("proc_comm_write_open_denied",
      errno_of(lambda: os.open("/proc/self/comm", os.O_WRONLY)) in DENY)
check("proc_status_write_open_denied",
      errno_of(lambda: os.open("/proc/self/status", os.O_WRONLY)) in DENY)
check("proc_status_truncate_denied",
      errno_of(lambda: os.truncate("/proc/self/status", 0)) in DENY)
check("proc_status_unlink_denied",
      errno_of(lambda: os.unlink("/proc/self/status")) in DENY)
check("proc_status_mkdir_denied",
      errno_of(lambda: os.mkdir("/proc/self/zd_newdir")) in DENY)
check("proc_status_rename_denied",
      errno_of(lambda: os.rename("/proc/self/status", "/proc/self/status2")) in DENY)
check("proc_status_symlink_denied",
      errno_of(lambda: os.symlink("x", "/proc/self/zd_link")) in DENY)
check("proc_status_chmod_denied",
      errno_of(lambda: os.chmod("/proc/self/status", 0o600)) in DENY)
if hasattr(os, "setxattr"):
    check("proc_status_xattr_denied",
          errno_of(lambda: os.setxattr("/proc/self/status", "user.zd", b"1")) in DENY)

# openat2 写 flags 也必须被拒，读 flags 正常。
libc = ctypes.CDLL(None, use_errno=True)
SYS_openat2 = 437
AT_FDCWD = -100
RESOLVE_NO_SYMLINKS = 0x04
O_RDONLY = 0
O_WRONLY = 1
O_CLOEXEC = 0x80000


class OpenHow(ctypes.Structure):
    _fields_ = [("flags", ctypes.c_uint64),
                ("mode", ctypes.c_uint64),
                ("resolve", ctypes.c_uint64)]


def openat2_fd(path, flags=O_RDONLY | O_CLOEXEC, resolve=0, dir_fd=AT_FDCWD):
    how = OpenHow(flags, 0, resolve)
    p = path.encode() if isinstance(path, str) else path
    ctypes.set_errno(0)
    fd = libc.syscall(ctypes.c_long(SYS_openat2), ctypes.c_int(dir_fd),
                      ctypes.c_char_p(p), ctypes.byref(how),
                      ctypes.c_size_t(ctypes.sizeof(how)))
    if fd < 0:
        e = ctypes.get_errno()
        raise OSError(e, os.strerror(e))
    return fd


def openat2_err(path, flags, resolve=0, dir_fd=AT_FDCWD):
    try:
        fd = openat2_fd(path, flags, resolve, dir_fd)
    except OSError as e:
        return e.errno
    os.close(fd)
    return 0


check("proc_openat2_read_allowed",
      openat2_err(b"/proc/self/status", O_RDONLY | O_CLOEXEC) == 0)
check("proc_openat2_write_denied",
      openat2_err(b"/proc/self/status", O_WRONLY | O_CLOEXEC) in DENY)

# chdir/fchdir 不得进入 /proc 或 /sys 视图。
check("chdir_proc_self_denied", errno_of(lambda: os.chdir("/proc/self")) in DENY)
check("chdir_sys_denied", errno_of(lambda: os.chdir("/sys")) in DENY)
fd_task = os.open("/proc/self/task", os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
try:
    check("fchdir_proc_task_denied",
          errno_of(lambda: os.fchdir(fd_task)) in DENY)
    check("openat_rel_hide_mounts",
          errno_of(lambda: os.open("../mounts", os.O_RDONLY, dir_fd=fd_task)) in DENY)
finally:
    os.close(fd_task)

# 5) /sys 仅放 CPU 静态枚举文件，其余不可见/不可写。
check("sys_root_open_denied",
      errno_of(lambda: os.open("/sys", os.O_RDONLY | os.O_DIRECTORY)) in DENY)
check("sys_root_list_denied", errno_of(lambda: os.listdir("/sys")) in DENY)
check("sys_cpu_dir_list_denied",
      errno_of(lambda: os.listdir("/sys/devices/system/cpu")) in DENY)
for path in ("/sys/kernel/osrelease", "/sys/kernel/uevent_seqnum",
             "/sys/class/net/lo/address", "/sys/devices/system/cpu/vulnerabilities"):
    check("sys_hide_" + path.strip("/").replace("/", "_"),
          errno_of(lambda p=path: os.open(p, os.O_RDONLY)) in DENY)

try:
    online = open("/sys/devices/system/cpu/online", "rb").read(64)
    check("sys_cpu_online_allowed", len(online) > 0, repr(online[:32]))
except OSError as e:
    check("sys_cpu_online_allowed", False, repr(e))

check("sys_cpu_online_write_denied",
      errno_of(lambda: os.open("/sys/devices/system/cpu/online", os.O_WRONLY)) in DENY)
check("sys_kernel_write_denied",
      errno_of(lambda: os.open("/sys/kernel/uevent_seqnum", os.O_WRONLY)) in DENY)

# 6) WP-4 minimal guest /proc/self/fd/<n> view: readlink maps rootfs/bind
#    file targets back to guest paths; non-path kernel strings stay non-path;
#    followed openat/openat2 re-resolve the guest path; internal fd stays hidden.
view_start_fails = fails
root_guard = os.environ.get("ZD_SV_ROOT", "")


def no_host_prefix(s):
    return (not root_guard or root_guard not in s) and "/data/data/" not in s \
        and "/data/user/" not in s


fd_root = os.open("/etc/debian_version", os.O_RDONLY | os.O_CLOEXEC)
try:
    link = os.readlink("/proc/self/fd/%d" % fd_root)
    check("proc_fd_view_rootfs_readlink",
          link == "/etc/debian_version" and no_host_prefix(link), repr(link))
    fd_re = os.open("/proc/self/fd/%d" % fd_root, os.O_RDONLY | os.O_CLOEXEC)
    try:
        same = os.pread(fd_root, 4096, 0) == os.read(fd_re, 4096)
        check("proc_fd_view_rootfs_reopen", same and len(os.pread(fd_root, 1, 0)) > 0,
              "same=%r" % (same,))
    finally:
        os.close(fd_re)
    check("proc_fd_view_openat2_rootfs_allowed",
          openat2_err(b"/proc/self/fd/%d" % fd_root,
                      O_RDONLY | O_CLOEXEC) == 0)
except OSError as e:
    check("proc_fd_view_rootfs_readlink", False, repr(e))

view_path = "/dev/shm/zd_sv_proc_fd_view_%d" % os.getpid()
try:
    with open(view_path, "wb") as f:
        f.write(b"ZD_SV_BIND_VIEW_OK\n")
    fdb = os.open(view_path, os.O_RDONLY | os.O_CLOEXEC)
    try:
        link = os.readlink("/proc/self/fd/%d" % fdb)
        check("proc_fd_view_bind_readlink",
              link == view_path and no_host_prefix(link), repr(link))
        fdb2 = os.open("/proc/self/fd/%d" % fdb, os.O_RDONLY | os.O_CLOEXEC)
        try:
            same = os.pread(fdb, 4096, 0) == os.read(fdb2, 4096)
            check("proc_fd_view_bind_reopen", same and same is not None,
                  "same=%r" % (same,))
        finally:
            os.close(fdb2)
    finally:
        os.close(fdb)
finally:
    try:
        os.unlink(view_path)
    except FileNotFoundError:
        pass

del_path = "/tmp/zd_sv_proc_fd_deleted_%d" % os.getpid()
try:
    with open(del_path, "wb") as f:
        f.write(b"deleted")
    fd_del = os.open(del_path, os.O_RDONLY | os.O_CLOEXEC)
    os.unlink(del_path)
    try:
        link = os.readlink("/proc/self/fd/%d" % fd_del)
        check("proc_fd_view_deleted_suffix",
              link == del_path + " (deleted)" and no_host_prefix(link), repr(link))
    finally:
        os.close(fd_del)
except OSError as e:
    check("proc_fd_view_deleted_suffix", False, repr(e))

s1, s2 = socket.socketpair()
try:
    link = os.readlink("/proc/self/fd/%d" % s1.fileno())
    check("proc_fd_view_socket_readlink",
          link.startswith("socket:[") and no_host_prefix(link), repr(link))
    eopen = errno_of(lambda: os.open("/proc/self/fd/%d" % s1.fileno(),
                                     os.O_RDONLY | os.O_CLOEXEC))
    check("proc_fd_view_socket_reopen_enxio", eopen == errno.ENXIO,
          "errno=%d want=ENXIO" % eopen)
finally:
    s1.close()
    s2.close()

pr, pw = os.pipe()
try:
    link = os.readlink("/proc/self/fd/%d" % pr)
    check("proc_fd_view_pipe_readlink",
          link.startswith("pipe:[") and no_host_prefix(link), repr(link))
    eopen = errno_of(lambda: os.open("/proc/self/fd/%d" % pr,
                                     os.O_RDONLY | os.O_CLOEXEC))
    check("proc_fd_view_pipe_reopen_enxio", eopen == errno.ENXIO,
          "errno=%d want=ENXIO" % eopen)
finally:
    os.close(pr)
    os.close(pw)

if hasattr(os, "memfd_create"):
    try:
        mfd = os.memfd_create("zd_sv_view", 0)
        try:
            os.ftruncate(mfd, 1)
            link = os.readlink("/proc/self/fd/%d" % mfd)
            check("proc_fd_view_memfd_readlink",
                  link.startswith("/memfd:") and no_host_prefix(link), repr(link))
            eopen = errno_of(lambda: os.open("/proc/self/fd/%d" % mfd,
                                             os.O_RDONLY | os.O_CLOEXEC))
            check("proc_fd_view_memfd_reopen_enxio", eopen == errno.ENXIO,
                  "errno=%d want=ENXIO" % eopen)
        finally:
            os.close(mfd)
    except OSError as e:
        check("proc_fd_view_memfd_readlink", e.errno in (errno.ENOSYS, errno.EPERM),
              "memfd_create errno=%d" % e.errno)

e_int_r = errno_of(lambda: os.readlink("/proc/self/fd/900"))
check("proc_fd_view_internal_900_readlink_denied", e_int_r == errno.ENOENT,
      "errno=%d want=ENOENT" % e_int_r)
e_int_o = errno_of(lambda: os.open("/proc/self/fd/900",
                                   os.O_RDONLY | os.O_CLOEXEC))
check("proc_fd_view_internal_900_open_denied", e_int_o == errno.ENOENT,
      "errno=%d want=ENOENT" % e_int_o)

try:
    with open("/proc/self/maps", "rb") as f:
        maps_data = f.read(128)
    check("proc_fd_view_maps_still_readable", len(maps_data) > 0,
          "len=%d" % len(maps_data))
except OSError as e:
    check("proc_fd_view_maps_still_readable", False, repr(e))
check("proc_fd_view_maps_still_readonly",
      errno_of(lambda: os.open("/proc/self/maps", os.O_WRONLY)) in DENY)

# 6b) WP-4 equivalent path forms: every path shape that resolves to a proc fd
#     magic link must use the same virtual readlink/reopen translation. The
#     test matrix covers dot segments, duplicate/trailing slashes, thread-self,
#     own-pid and dirfd-relative readlinkat/openat/openat2.
variant_start_fails = fails
pid = os.getpid()


def variant_list(n):
    return [
        ("self_dot", "/proc/self/fd/./%d" % n, None),
        ("self_dblslash", "/proc/self/fd//%d" % n, None),
        ("self_trailing", "/proc/self/fd/%d/" % n, None),
        ("thread_self_dot", "/proc/thread-self/fd/./%d" % n, None),
        ("thread_self_plain", "/proc/thread-self/fd/%d" % n, None),
        ("own_pid_dot", "/proc/%d/fd/./%d" % (pid, n), None),
        ("own_pid_plain", "/proc/%d/fd/%d" % (pid, n), None),
        ("dirfd_dot", "./%d" % n, fd_dir),
        ("dirfd_plain", "%d" % n, fd_dir),
    ]


def variant_readlink(path, dir_fd):
    if dir_fd is None:
        return os.readlink(path)
    return os.readlink(path, dir_fd=dir_fd)


def variant_open_read(path, dir_fd):
    flags = O_RDONLY | O_CLOEXEC
    fd = os.open(path, flags) if dir_fd is None else os.open(path, flags, dir_fd=dir_fd)
    try:
        return os.read(fd, 4096)
    finally:
        os.close(fd)


def variant_openat2_read(path, dir_fd):
    fd = openat2_fd(path, O_RDONLY | O_CLOEXEC, 0,
                    AT_FDCWD if dir_fd is None else dir_fd)
    try:
        return os.read(fd, 4096)
    finally:
        os.close(fd)


fd_dir = os.open("/proc/self/fd", os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
fd_vroot = os.open("/etc/debian_version", O_RDONLY | O_CLOEXEC)
root_data = os.pread(fd_vroot, 4096, 0)
variant_bind = "/dev/shm/zd_sv_proc_fd_variant_%d" % pid
try:
    with open(variant_bind, "wb") as f:
        f.write(b"ZD_SV_BIND_VARIANT_OK\n")
    fdbind = os.open(variant_bind, O_RDONLY | O_CLOEXEC)
    bind_data = os.pread(fdbind, 4096, 0)
    try:
        for label, pat, dfd in variant_list(fd_vroot):
            try:
                link = variant_readlink(pat, dfd)
                ok = link == "/etc/debian_version" and no_host_prefix(link)
                detail = repr(link)
            except OSError as e:
                ok = False
                detail = "errno=%d" % e.errno
            check("proc_fd_var_rootfs_readlink_" + label, ok, detail)
        for label, pat, dfd in variant_list(fdbind):
            try:
                link = variant_readlink(pat, dfd)
                ok = link == variant_bind and no_host_prefix(link)
                detail = repr(link)
            except OSError as e:
                ok = False
                detail = "errno=%d" % e.errno
            check("proc_fd_var_bind_readlink_" + label, ok, detail)
        for target, fd, want, path in (
                ("rootfs", fd_vroot, root_data, "/etc/debian_version"),
                ("bind", fdbind, bind_data, variant_bind)):
            for api, reader in (("open", variant_open_read),
                                ("openat2", variant_openat2_read)):
                bad = []
                for label, pat, dfd in variant_list(fd):
                    try:
                        got = reader(pat, dfd)
                        if got != want:
                            bad.append("%s:content" % label)
                    except OSError as e:
                        bad.append("%s:errno=%d" % (label, e.errno))
                check("proc_fd_var_%s_%s_variants" % (target, api),
                      not bad, ";".join(bad)[:300])
        # Non-path fds keep kernel strings and explicit reopen ENXIO on all
        # equivalent path forms.
        s1, s2 = socket.socketpair()
        pr, pw = os.pipe()
        try:
            nonpath_cases = [("socket", s1.fileno(), "socket:["),
                             ("pipe", pr, "pipe:[")]
            mfd = None
            if hasattr(os, "memfd_create"):
                try:
                    mfd = os.memfd_create("zd_sv_var", 0)
                    os.ftruncate(mfd, 1)
                    nonpath_cases.append(("memfd", mfd, "/memfd:"))
                except OSError as e:
                    if e.errno not in (errno.ENOSYS, errno.EPERM):
                        raise
            for obj, ofd, prefix in nonpath_cases:
                bad = []
                for label, pat, dfd in variant_list(ofd):
                    try:
                        link = variant_readlink(pat, dfd)
                        if not (link.startswith(prefix) and no_host_prefix(link)):
                            bad.append("%s:link=%r" % (label, link))
                    except OSError as e:
                        bad.append("%s:errno=%d" % (label, e.errno))
                check("proc_fd_var_%s_readlink_variants" % obj, not bad,
                      ";".join(bad)[:300])
                bad = []
                for label, pat, dfd in variant_list(ofd):
                    for api, reader in (("open", variant_open_read),
                                        ("openat2", variant_openat2_read)):
                        try:
                            reader(pat, dfd)
                            bad.append("%s:%s:opened" % (label, api))
                        except OSError as e:
                            if e.errno != errno.ENXIO:
                                bad.append("%s:%s:errno=%d" %
                                           (label, api, e.errno))
                check("proc_fd_var_%s_reopen_enxio_variants" % obj, not bad,
                      ";".join(bad)[:300])
            if mfd is not None:
                os.close(mfd)
        finally:
            s1.close()
            s2.close()
            os.close(pr)
            os.close(pw)
        # Internal fd 900 and a closed fd stay ENOENT for every path form.
        bad = []
        for label, pat, dfd in variant_list(900):
            try:
                variant_readlink(pat, dfd)
                bad.append("%s:readlink_ok" % label)
            except OSError as e:
                if e.errno != errno.ENOENT:
                    bad.append("%s:readlink_errno=%d" % (label, e.errno))
            try:
                fd_tmp = os.open(pat, O_RDONLY | O_CLOEXEC,
                                 dir_fd=dfd) if dfd is not None else os.open(
                                     pat, O_RDONLY | O_CLOEXEC)
                os.close(fd_tmp)
                bad.append("%s:open_ok" % label)
            except OSError as e:
                if e.errno != errno.ENOENT:
                    bad.append("%s:open_errno=%d" % (label, e.errno))
        check("proc_fd_var_internal_900_denied", not bad,
              ";".join(bad)[:300])
        fd_closed = os.open("/dev/null", O_RDONLY | O_CLOEXEC)
        os.close(fd_closed)
        bad = []
        for label, pat, dfd in variant_list(fd_closed):
            try:
                variant_readlink(pat, dfd)
                bad.append("%s:readlink_ok" % label)
            except OSError as e:
                if e.errno != errno.ENOENT:
                    bad.append("%s:readlink_errno=%d" % (label, e.errno))
        check("proc_fd_var_closed_denied", not bad, ";".join(bad)[:300])
        # O_NOFOLLOW / O_CREAT|O_EXCL keep the original canonical semantics
        # on a variant path (magic-link no-follow ELOOP; protected /proc write
        # EACCES takes precedence over EEXIST).
        vpath = "/proc/self/fd/./%d" % fd_vroot
        nofollow_flags = O_RDONLY | O_CLOEXEC | getattr(os, "O_NOFOLLOW", 0x20000)
        excl_flags = O_WRONLY | O_CLOEXEC | os.O_CREAT | os.O_EXCL
        e_nf_canon = errno_of(lambda: os.open("/proc/self/fd/%d" % fd_vroot,
                                              nofollow_flags))
        e_nf_var = errno_of(lambda: os.open(vpath, nofollow_flags))
        check("proc_fd_var_nofollow_eloop",
              e_nf_canon == errno.ELOOP and e_nf_var == errno.ELOOP,
              "canon=%d var=%d" % (e_nf_canon, e_nf_var))
        e_ex_canon = errno_of(lambda: os.open("/proc/self/fd/%d" % fd_vroot,
                                              excl_flags, 0o600))
        e_ex_var = errno_of(lambda: os.open(vpath, excl_flags, 0o600))
        check("proc_fd_var_excl_eacces",
              e_ex_canon == errno.EACCES and e_ex_var == errno.EACCES,
              "canon=%d var=%d" % (e_ex_canon, e_ex_var))
    finally:
        os.close(fdbind)
finally:
    try:
        os.unlink(variant_bind)
    except FileNotFoundError:
        pass
    os.close(fd_vroot)
    os.close(fd_dir)

if fails == variant_start_fails:
    print("ZD_SV_PROC_FD_VARIANT_OK")

if fails == view_start_fails:
    print("ZD_SV_PROC_FD_VIEW_OK")

print("POLICY_CHECKS=%d" % checks)
if fails == 0:
    print("ZD_SV_POLICY_SMOKE_OK")
else:
    print("POLICY_FAILS=%d" % fails)
    sys.exit(1)
PY