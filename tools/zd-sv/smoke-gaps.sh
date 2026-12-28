#!/bin/bash
# 证道终端第一方原型 · zd_sv 2A 能力/边界回归（在 guest rootfs 内运行）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 覆盖：启动 cwd 锚定、statfs、openat2、inotify_add_watch、AF_UNIX 路径、
# SELinux 拒绝硬链后的复制兜底。仅依赖 bash + python3。
set -eu

python3 - <<'PY'
import ctypes
import errno
import os
import select
import socket
import sys

fails = 0
pid = os.getpid()

def check(name, cond, detail=""):
    global fails
    if cond:
        print("GAP_OK", name)
    else:
        fails += 1
        print("GAP_FAIL", name, detail)

def cleanup(paths):
    for p in paths:
        try:
            os.unlink(p)
        except OSError:
            pass

# 1) launcher 从 rootfs 外启动时，guest cwd 应锚定到 rootfs，相对路径可用。
relp = "/zd_sv_rel_start.tmp"
try:
    try:
        os.unlink(relp)
    except OSError:
        pass
    cwd = os.getcwd()
    with open("zd_sv_rel_start.tmp", "w") as f:
        f.write("REL_OK")
    ok = os.path.exists(relp) and open(relp).read() == "REL_OK"
    check("cwd_relative_at_start", ok and cwd == "/", "cwd=%r" % cwd)
except OSError as e:
    check("cwd_relative_at_start", False, repr(e))
finally:
    cleanup([relp])

# 2) statfs 必须解析到 guest 路径：/、/tmp、/etc/debian_version 同一文件系统，
# 且可用空间 > 0（未被宿主 / 或宿主 tmpfs 污染）。
try:
    sr = os.statvfs("/")
    st = os.statvfs("/tmp")
    se = os.statvfs("/etc/debian_version")
    check("statfs_root_tmp_same_fs",
          sr.f_blocks == st.f_blocks and sr.f_frsize == st.f_frsize,
          "root=%d/%d tmp=%d/%d" % (sr.f_blocks, sr.f_frsize, st.f_blocks, st.f_frsize))
    check("statfs_root_space_available", sr.f_bavail > 0, "bavail=%d" % sr.f_bavail)
    check("statfs_guest_file_path",
          se.f_blocks == sr.f_blocks and se.f_frsize == sr.f_frsize,
          "etc=%d/%d" % (se.f_blocks, se.f_frsize))
except OSError as e:
    check("statfs_guest_paths", False, repr(e))

# 3) openat2：绝对 guest 路径、.. 归一化、拒绝宿主路径、resolve 标志。
libc = ctypes.CDLL(None, use_errno=True)
SYS_openat2 = 437
AT_FDCWD = -100
O_RDONLY = 0
O_CLOEXEC = 0x80000
RESOLVE_NO_SYMLINKS = 0x04
RESOLVE_BENEATH = 0x08

class OpenHow(ctypes.Structure):
    _fields_ = [("flags", ctypes.c_uint64),
                ("mode", ctypes.c_uint64),
                ("resolve", ctypes.c_uint64)]

def openat2(path, flags=O_RDONLY | O_CLOEXEC, resolve=0):
    how = OpenHow(flags, 0, resolve)
    ctypes.set_errno(0)
    fd = libc.syscall(ctypes.c_long(SYS_openat2), ctypes.c_int(AT_FDCWD),
                      ctypes.c_char_p(path), ctypes.byref(how),
                      ctypes.c_size_t(ctypes.sizeof(how)))
    err = ctypes.get_errno()
    return fd, err

def read_all(fd):
    data = b""
    while True:
        chunk = os.read(fd, 4096)
        if not chunk:
            return data
        data += chunk

try:
    fd, err = openat2(b"/etc/debian_version")
    ok = fd >= 0
    data = b""
    if ok:
        try:
            data = read_all(fd)
        finally:
            os.close(fd)
    check("openat2_abs_guest", ok and data.startswith(b"13."), "errno=%d data=%r" % (err, data[:16]))

    fd, err = openat2(b"/tmp/../etc/debian_version")
    if fd >= 0:
        os.close(fd)
    check("openat2_dotdot_normalized", fd >= 0, "errno=%d" % err)

    fd, err = openat2(b"/system/build.prop")
    if fd >= 0:
        os.close(fd)
    check("openat2_no_host_escape", fd < 0 and err == errno.ENOENT, "fd=%d errno=%d" % (fd, err))

    fd, err = openat2(b"/tmp", resolve=RESOLVE_BENEATH)
    if fd >= 0:
        os.close(fd)
    check("openat2_beneath_abs_exdev", fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))

    linkp = "/tmp/zd_sv_gap_link_%d" % pid
    try:
        os.symlink("/etc/debian_version", linkp)
        fd, err = openat2(linkp.encode())
        if fd >= 0:
            os.close(fd)
        check("openat2_symlink_allowed", fd >= 0, "errno=%d" % err)
        fd, err = openat2(linkp.encode(), resolve=RESOLVE_NO_SYMLINKS)
        if fd >= 0:
            os.close(fd)
        check("openat2_no_symlinks", fd < 0 and err == errno.ELOOP, "fd=%d errno=%d" % (fd, err))
    finally:
        cleanup([linkp])
except Exception as e:
    check("openat2_exception", False, repr(e))

# 4) inotify_add_watch：必须 watch 到 guest /tmp，而不是宿主目录。
try:
    IN_CREATE = 0x100
    wfd = libc.inotify_init1(0)
    if wfd < 0:
        e = ctypes.get_errno()
        check("inotify_init", False, "errno=%d" % e)
    else:
        try:
            wd = libc.inotify_add_watch(ctypes.c_int(wfd), ctypes.c_char_p(b"/tmp"),
                                        ctypes.c_uint32(IN_CREATE))
            if wd < 0:
                e = ctypes.get_errno()
                check("inotify_add_watch", False, "errno=%d" % e)
            else:
                target = "/tmp/zd_sv_gap_inotify_%d" % pid
                try:
                    with open(target, "w") as f:
                        f.write("x")
                    r, _, _ = select.select([wfd], [], [], 1.0)
                    event = os.read(wfd, 4096) if r else b""
                    check("inotify_guest_event",
                          len(event) > 0 and ("zd_sv_gap_inotify_%d" % pid).encode() in event,
                          "len=%d" % len(event))
                finally:
                    cleanup([target])
        finally:
            os.close(wfd)
except Exception as e:
    check("inotify_exception", False, repr(e))

# 5) AF_UNIX pathname：绝对/相对路径 bind/connect，getsockname 回写 guest 路径。
def unix_roundtrip(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        s.bind(path)
        s.listen(1)
        c = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            c.connect(path)
            a, _ = s.accept()
            try:
                c.sendall(b"UNIX_OK")
                got = a.recv(16)
            finally:
                a.close()
            return True, got, s.getsockname()
        finally:
            c.close()
    finally:
        s.close()

try:
    abs_sock = "/tmp/zd_sv_gap_sock_%d" % pid
    try:
        cleanup([abs_sock])
        ok, got, name = unix_roundtrip(abs_sock)
        check("unix_abs_bind_connect",
              ok and got == b"UNIX_OK" and name == abs_sock and os.path.exists(abs_sock),
              "name=%r exists=%r" % (name, os.path.exists(abs_sock)))
    finally:
        cleanup([abs_sock])

    rel_sock = "zd_sv_gap_rel_%d.sock" % pid
    old_cwd = os.getcwd()
    try:
        os.chdir("/tmp")
        cleanup(["/tmp/" + rel_sock])
        ok, got, _ = unix_roundtrip(rel_sock)
        check("unix_rel_bind_connect",
              ok and got == b"UNIX_OK" and os.path.exists("/tmp/" + rel_sock))
    finally:
        os.chdir(old_cwd)
        cleanup(["/tmp/" + rel_sock])
except Exception as e:
    check("unix_exception", False, repr(e))

# 6) SELinux 拒绝硬链时复制兜底；普通文件保留内容/权限，目标存在仍 EEXIST；
#    符号链接硬链保持为符号链接。
try:
    a = "/tmp/zd_sv_gap_link_a_%d" % pid
    b = "/tmp/zd_sv_gap_link_b_%d" % pid
    c = "/tmp/zd_sv_gap_link_c_%d" % pid
    d = "/tmp/zd_sv_gap_link_d_%d" % pid
    cleanup([a, b, c, d])
    try:
        with open(a, "w") as f:
            f.write("LINK_CONTENT")
        os.chmod(a, 0o750)
        os.link(a, b)
        st = os.stat(b)
        check("hardlink_fallback_copy",
              open(b).read() == "LINK_CONTENT" and (st.st_mode & 0o777) == 0o750,
              "mode=%o" % (st.st_mode & 0o777))
        try:
            os.link(a, b)
            check("hardlink_eexist", False, "second link succeeded")
        except OSError as e:
            check("hardlink_eexist", e.errno == errno.EEXIST, "errno=%d" % e.errno)

        os.symlink("a", c)
        os.link(c, d, follow_symlinks=False)
        check("hardlink_symlink_fallback",
              os.path.islink(d) and os.readlink(d) == "a",
              "islink=%r target=%r" % (os.path.islink(d), os.readlink(d) if os.path.islink(d) else None))
    finally:
        cleanup([a, b, c, d])
except Exception as e:
    check("hardlink_exception", False, repr(e))

if fails:
    print("GAP_FAILS=%d" % fails)
    sys.exit(1)
print("ZD_SV_GAPS_SMOKE_OK")
PY
