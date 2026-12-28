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
             "/proc/self/mem", "/proc/self/exe", "/proc/version",
             "/proc/uptime", "/proc/sys/kernel/hostname"):
    check("proc_hide_" + path.strip("/").replace("/", "_"),
          errno_of(lambda p=path: os.open(p, os.O_RDONLY)) in DENY)

try:
    os.readlink("/proc/self/exe")
    check("proc_self_exe_readlink_denied", False, "readlink succeeded")
except OSError as e:
    check("proc_self_exe_readlink_denied", e.errno in DENY, "errno=%d" % e.errno)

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


def openat2_err(path, flags, resolve=0):
    how = OpenHow(flags, 0, resolve)
    ctypes.set_errno(0)
    fd = libc.syscall(ctypes.c_long(SYS_openat2), ctypes.c_int(AT_FDCWD),
                      ctypes.c_char_p(path), ctypes.byref(how),
                      ctypes.c_size_t(ctypes.sizeof(how)))
    if fd >= 0:
        os.close(fd)
        return 0
    return ctypes.get_errno()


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

if fails == view_start_fails:
    print("ZD_SV_PROC_FD_VIEW_OK")

print("POLICY_CHECKS=%d" % checks)
if fails == 0:
    print("ZD_SV_POLICY_SMOKE_OK")
else:
    print("POLICY_FAILS=%d" % fails)
    sys.exit(1)
PY