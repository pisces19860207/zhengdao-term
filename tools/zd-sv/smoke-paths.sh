#!/bin/bash
# 证道终端第一方原型 · zd_sv 2C 路径边界回归（在 guest rootfs 内运行）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 覆盖：相对路径/ dirfd / chdir / fchdir / 符号链接 / statfs / inotify / AF_UNIX /
# openat2 的 ".." 越根钳制，以及长路径、符号链接环与无效 dirfd 的失败收敛。
# 仅依赖 bash + python3。
set -eu

python3 - <<'PY'
import ctypes
import errno
import os
import platform
import select
import socket
import stat
import struct
import sys

fails = 0
pid = os.getpid()
libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
AT_FDCWD = -100
SYS_openat2 = 437
O_RDONLY = os.O_RDONLY
O_DIRECTORY = os.O_DIRECTORY
O_CLOEXEC = getattr(os, "O_CLOEXEC", 0x80000)
RESOLVE_NO_XDEV = 0x01
RESOLVE_NO_MAGICLINKS = 0x02
RESOLVE_NO_SYMLINKS = 0x04
RESOLVE_BENEATH = 0x08
RESOLVE_IN_ROOT = 0x10
RESOLVE_CACHED = 0x20
SYS_accept = 202 if platform.machine() in ("aarch64", "arm64") else 43
if platform.machine() in ("aarch64", "arm64"):
    SYS_fsetxattr = 7
    SYS_fremovexattr = 16
else:
    SYS_fsetxattr = 190
    SYS_fremovexattr = 199

created = []
dirs = []
socks = []


def check(name, cond, detail=""):
    global fails
    if cond:
        print("PATH_OK", name)
    else:
        fails += 1
        print("PATH_FAIL", name, detail)


def rm(path):
    try:
        os.unlink(path)
    except OSError:
        pass


def rmdir(path):
    try:
        os.rmdir(path)
    except OSError:
        pass


def read_prefix(path, n=64):
    with open(path, "rb") as f:
        return f.read(n)


def cleanup_all():
    for p in socks:
        rm(p)
    for p in created:
        rm(p)
    for p in reversed(dirs):
        rmdir(p)


class OpenHow(ctypes.Structure):
    _fields_ = [("flags", ctypes.c_uint64),
                ("mode", ctypes.c_uint64),
                ("resolve", ctypes.c_uint64)]


def openat2_raw(dirfd, path, flags, resolve=0):
    how = OpenHow(flags, 0, resolve)
    ctypes.set_errno(0)
    fd = libc.syscall(ctypes.c_long(SYS_openat2), ctypes.c_int(dirfd),
                      ctypes.c_char_p(path), ctypes.byref(how),
                      ctypes.c_size_t(ctypes.sizeof(how)))
    err = ctypes.get_errno()
    return fd, err


def unix_roundtrip(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    c = None
    a = None
    try:
        s.bind(path)
        s.listen(1)
        c = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        c.connect(path)
        a, _ = s.accept()
        c.sendall(b"U")
        got = a.recv(8)
        return got, s.getsockname()
    finally:
        if a is not None:
            a.close()
        if c is not None:
            c.close()
        s.close()


def unix_peer_rewrite(base):
    """Exercise recvfrom/recvmsg/accept/accept4 peer sockaddr rewriting."""
    paths = {
        "dg_srv": base + "_dg_srv.sock",
        "dg_cli": base + "_dg_cli.sock",
        "st_srv": base + "_st_srv.sock",
        "st_cli": base + "_st_cli.sock",
        "raw_srv": base + "_raw_srv.sock",
        "raw_cli": base + "_raw_cli.sock",
    }
    for p in paths.values():
        socks.append(p)
        rm(p)
    try:
        srv = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        cli = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        try:
            srv.bind(paths["dg_srv"])
            cli.bind(paths["dg_cli"])
            cli.sendto(b"F", paths["dg_srv"])
            data, addr = srv.recvfrom(16)
            check("unix_recvfrom_peer_rewrite",
                  data == b"F" and addr == paths["dg_cli"],
                  "data=%r addr=%r want=%r" % (data, addr, paths["dg_cli"]))
            cli.sendto(b"M", paths["dg_srv"])
            data, anc, flags, addr = srv.recvmsg(16)
            check("unix_recvmsg_peer_rewrite",
                  data == b"M" and addr == paths["dg_cli"],
                  "data=%r addr=%r want=%r" % (data, addr, paths["dg_cli"]))
        finally:
            srv.close()
            cli.close()

        srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        cli = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        acc = None
        try:
            srv.bind(paths["st_srv"])
            srv.listen(2)
            cli.bind(paths["st_cli"])
            cli.connect(paths["st_srv"])
            acc, addr = srv.accept()
            check("unix_accept4_peer_rewrite", addr == paths["st_cli"],
                  "addr=%r want=%r" % (addr, paths["st_cli"]))
            acc.close()
            acc = None

            # Raw accept syscall path (glibc accept() may use accept4).
            cli2 = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            cli2.bind(paths["raw_cli"])
            cli2.connect(paths["st_srv"])
            buf = ctypes.create_string_buffer(128)
            alen = ctypes.c_uint(128)
            ctypes.set_errno(0)
            fd = libc.syscall(ctypes.c_long(SYS_accept), ctypes.c_int(srv.fileno()),
                              ctypes.cast(buf, ctypes.c_void_p), ctypes.byref(alen))
            err = ctypes.get_errno()
            got = None
            if fd >= 0:
                raw = buf.raw[:alen.value]
                fam = struct.unpack_from("<H", raw, 0)[0]
                got = raw[2:].split(b"\0", 1)[0].decode(errors="replace")
                os.close(int(fd))
            cli2.close()
            check("unix_accept_raw_peer_rewrite",
                  fd >= 0 and fam == socket.AF_UNIX and got == paths["raw_cli"],
                  "fd=%d errno=%d fam=%s got=%r want=%r" %
                  (fd, err, fam if fd >= 0 else None, got, paths["raw_cli"]))
        finally:
            if acc is not None:
                acc.close()
            srv.close()
            cli.close()
    except Exception as e:
        check("unix_peer_rewrite_exception", False, repr(e))


def fd_meta_checks():
    """WP-1 fd metadata syscalls: guest, bind, memfd/pipe/socket, protected, internal."""
    def raw(nr, *args):
        ctypes.set_errno(0)
        r = libc.syscall(ctypes.c_long(nr), *args)
        return r, ctypes.get_errno()

    def fcntl_xattr(nr, fd, name, value=None):
        if value is not None:
            return raw(nr, ctypes.c_int(fd), ctypes.c_char_p(name),
                       ctypes.c_char_p(value), ctypes.c_size_t(len(value)),
                       ctypes.c_int(0))
        return raw(nr, ctypes.c_int(fd), ctypes.c_char_p(name))

    def py_err(fn):
        try:
            res = fn()
            return (0 if res is None else res), 0
        except OSError as e:
            return -1, e.errno

    statvfs_fields = ("f_bsize", "f_frsize", "f_blocks", "f_bfree",
                      "f_bavail", "f_files", "f_ffree", "f_favail",
                      "f_flag", "f_namemax")

    def same_statfs(fd, path):
        a = os.fstatvfs(fd)
        b = os.statvfs(path)
        return all(getattr(a, f) == getattr(b, f) for f in statvfs_fields)

    def regular_fd(name, path, bind=False):
        fd = os.open(path, os.O_RDWR | os.O_CREAT | os.O_TRUNC, 0o644)
        try:
            os.write(fd, b"0123456789")
            r, e = py_err(lambda: os.ftruncate(fd, 4))
            size = os.fstat(fd).st_size if r == 0 else -1
            check("fdmeta_%s_ftruncate" % name, r == 0 and size == 4,
                  "r=%d errno=%d size=%d" % (r, e, size))
            r, e = py_err(lambda: os.ftruncate(fd, 10))
            check("fdmeta_%s_ftruncate_grow" % name, r == 0 and
                  os.fstat(fd).st_size == 10, "r=%d errno=%d" % (r, e))
            r, e = py_err(lambda: os.fchmod(fd, 0o600))
            mode = stat.S_IMODE(os.fstat(fd).st_mode)
            check("fdmeta_%s_fchmod" % name, r == 0 and mode == 0o600,
                  "r=%d errno=%d mode=%o" % (r, e, mode))
            uid, gid = os.getuid(), os.getgid()
            r, e = py_err(lambda: os.fchown(fd, uid, gid))
            check("fdmeta_%s_fchown" % name, r == 0,
                  "r=%d errno=%d uid=%d gid=%d" % (r, e, uid, gid))
            r, e = py_err(lambda: same_statfs(fd, path))
            check("fdmeta_%s_fstatfs" % name, r == 1,
                  "r=%d errno=%d" % (r, e))
            xr, xe = fcntl_xattr(SYS_fsetxattr, fd, b"user.zd_sv_fdmeta",
                                 b"meta")
            if xr == 0:
                rr, re = fcntl_xattr(SYS_fremovexattr, fd,
                                     b"user.zd_sv_fdmeta")
                check("fdmeta_%s_xattr" % name, rr == 0,
                      "set=0 remove=%d errno=%d" % (rr, re))
            elif xe in (errno.ENOTSUP, getattr(errno, "EOPNOTSUPP", errno.ENOTSUP),
                        errno.EPERM):
                print("FD_META_XATTR_SKIP", name, "errno=%d" % xe)
            else:
                check("fdmeta_%s_xattr" % name, False,
                      "fsetxattr r=%d errno=%d" % (xr, xe))
        finally:
            os.close(fd)
            rm(path)

    root_path = "/tmp/zd_sv_fdmeta_%d" % pid
    bind_path = "/dev/shm/zd_sv_fdmeta_%d" % pid
    regular_fd("guest", root_path)
    if os.path.isdir("/dev/shm"):
        regular_fd("bind", bind_path, bind=True)
    else:
        check("fdmeta_bind_ftruncate", False, "/dev/shm missing")

    # memfd ftruncate must keep working; pipe/socket fstatfs pass through.
    if hasattr(os, "memfd_create"):
        try:
            mfd = os.memfd_create("zd_sv_fdmeta", 0)
            try:
                r, e = py_err(lambda: os.ftruncate(mfd, 8192))
                size = os.fstat(mfd).st_size if r == 0 else -1
                check("fdmeta_memfd_ftruncate", r == 0 and size == 8192,
                      "r=%d errno=%d size=%d" % (r, e, size))
                r, e = py_err(lambda: os.fstatvfs(mfd))
                check("fdmeta_memfd_fstatfs", r != -1,
                      "ok=%s errno=%d" % (r != -1, e))
            finally:
                os.close(mfd)
        except OSError as e:
            check("fdmeta_memfd_ftruncate", False, "errno=%d" % e.errno)
    else:
        print("FD_META_MEMFD_SKIP no os.memfd_create")
    try:
        pr, pw = os.pipe()
        try:
            r, e = py_err(lambda: os.fstatvfs(pr))
            check("fdmeta_pipe_fstatfs", r != -1,
                  "ok=%s errno=%d" % (r != -1, e))
        finally:
            os.close(pr)
            os.close(pw)
    except OSError as e:
        check("fdmeta_pipe_fstatfs", False, "errno=%d" % e.errno)
    try:
        s1, s2 = socket.socketpair()
        try:
            r, e = py_err(lambda: os.fstatvfs(s1.fileno()))
            check("fdmeta_socket_fstatfs", r != -1,
                  "ok=%s errno=%d" % (r != -1, e))
        finally:
            s1.close()
            s2.close()
    except OSError as e:
        check("fdmeta_socket_fstatfs", False, "errno=%d" % e.errno)

    # Protected /proc and /sys fd: mutations EACCES, fstatfs read-only allowed.
    uid, gid = os.getuid(), os.getgid()
    for label, path in (("proc", "/proc/self/status"),
                        ("sys", "/sys/devices/system/cpu/online")):
        try:
            pfd = os.open(path, O_RDONLY)
        except OSError as e:
            check("fdmeta_%s_open" % label, False, "errno=%d" % e.errno)
            continue
        try:
            for opname, fn in (
                ("fchmod", lambda f=pfd: os.fchmod(f, 0o600)),
                ("fchown", lambda f=pfd: os.fchown(f, uid, gid)),
                ("ftruncate", lambda f=pfd: os.ftruncate(f, 0)),
            ):
                r, e = py_err(fn)
                check("fdmeta_%s_%s_eacces" % (label, opname),
                      r == -1 and e == errno.EACCES,
                      "r=%d errno=%d want=EACCES" % (r, e))
            xr, xe = fcntl_xattr(SYS_fsetxattr, pfd,
                                 b"user.zd_sv_fdmeta_prot", b"x")
            check("fdmeta_%s_fsetxattr_eacces" % label,
                  xr == -1 and xe == errno.EACCES,
                  "r=%d errno=%d" % (xr, xe))
            xr, xe = fcntl_xattr(SYS_fremovexattr, pfd,
                                 b"user.zd_sv_fdmeta_prot")
            check("fdmeta_%s_fremovexattr_eacces" % label,
                  xr == -1 and xe == errno.EACCES,
                  "r=%d errno=%d" % (xr, xe))
            r, e = py_err(lambda f=pfd: same_statfs(f, path))
            check("fdmeta_%s_fstatfs_allowed" % label, r == 1,
                  "r=%d errno=%d" % (r, e))
        finally:
            os.close(pfd)

    # Internal fd 900 (rootfd) and an invalid fd must be EBADF for all six.
    for label, fd in (("internal900", 900), ("invalid", 77777)):
        for opname, fn in (
            ("fstatfs", lambda f=fd: os.fstatvfs(f)),
            ("fchmod", lambda f=fd: os.fchmod(f, 0o600)),
            ("fchown", lambda f=fd: os.fchown(f, uid, gid)),
            ("ftruncate", lambda f=fd: os.ftruncate(f, 0)),
        ):
            r, e = py_err(fn)
            check("fdmeta_%s_%s_ebadf" % (label, opname),
                  r == -1 and e == errno.EBADF,
                  "r=%d errno=%d want=EBADF" % (r, e))
        xr, xe = fcntl_xattr(SYS_fsetxattr, fd, b"user.zd_sv_fdmeta_bad",
                             b"x")
        check("fdmeta_%s_fsetxattr_ebadf" % label,
              xr == -1 and xe == errno.EBADF, "r=%d errno=%d" % (xr, xe))
        xr, xe = fcntl_xattr(SYS_fremovexattr, fd, b"user.zd_sv_fdmeta_bad")
        check("fdmeta_%s_fremovexattr_ebadf" % label,
              xr == -1 and xe == errno.EBADF, "r=%d errno=%d" % (xr, xe))


def main():
    old_cwd = os.getcwd()
    os.chdir("/")

    # 1) AT_FDCWD 相对路径：多级 ".." 必须钳制在 guest 根，不能落到 host /system。
    try:
        data = b""
        with open("../" * 8 + "etc/debian_version", "rb") as f:
            data = f.read(64)
        check("rel_root_dotdot_read", data.startswith(b"13."), repr(data[:16]))

        os.chdir("/tmp")
        with open("../" * 8 + "etc/debian_version", "rb") as f:
            data2 = f.read(64)
        check("rel_tmp_dotdot_read", data2.startswith(b"13."), repr(data2[:16]))
        with open("./../.././..//etc//./debian_version", "rb") as f:
            data3 = f.read(64)
        check("rel_dot_slash_fuzz_read", data3.startswith(b"13."), repr(data3[:16]))

        ok = True
        detail = []
        for base in ("/", "/tmp"):
            os.chdir(base)
            for n in (1, 2, 4, 8, 16):
                p = "../" * n + "system/build.prop"
                try:
                    fd = os.open(p, O_RDONLY)
                    os.close(fd)
                    ok = False
                    detail.append("open %s %s" % (base, p))
                except OSError:
                    pass
                try:
                    os.stat(p)
                    ok = False
                    detail.append("stat %s %s" % (base, p))
                except OSError:
                    pass
        check("rel_host_system_not_reachable", ok, "; ".join(detail))

        # 合法相对路径仍应工作，且经过多级 ".." 仍落在 guest /tmp。
        fuzz = "/tmp/zd_sv_path_%d_fuzz" % pid
        created.append(fuzz)
        rm(fuzz)
        with open(fuzz, "w") as f:
            f.write("FUZZ_OK")
        os.chdir("/")
        ok = True
        for n in (1, 2, 4, 8, 16):
            try:
                if open("../" * n + fuzz[1:], "rb").read() != b"FUZZ_OK":
                    ok = False
            except OSError:
                ok = False
        check("rel_dotdot_legit_file", ok)
    finally:
        os.chdir(old_cwd)

    # 2) 相对路径写/建目录/改名/软链/硬链/权限/删除全部钳制在根内。
    root_file = "/zd_sv_path_%d_root" % pid
    root_dir = "/zd_sv_path_%d_dir" % pid
    root_dir2 = "/zd_sv_path_%d_dir2" % pid
    root_link = "/zd_sv_path_%d_link" % pid
    link_a = "/zd_sv_path_%d_la" % pid
    link_b = "/zd_sv_path_%d_lb" % pid
    for p in (root_file, root_link, link_a, link_b):
        created.append(p)
        rm(p)
    for p in (root_dir, root_dir2):
        dirs.append(p)
        rmdir(p)
    try:
        os.chdir("/")
        rel = "../" + root_file[1:]
        with open(rel, "w") as f:
            f.write("ROOTCLAMP")
        check("rel_write_root_clamped",
              os.path.exists(root_file) and open(root_file).read() == "ROOTCLAMP")

        os.mkdir("../" + root_dir[1:])
        check("rel_mkdir_root_clamped", os.path.isdir(root_dir))
        os.rename("../" + root_dir[1:], "../" + root_dir2[1:])
        check("rel_rename_root_clamped",
              not os.path.exists(root_dir) and os.path.isdir(root_dir2))

        os.symlink("target-literal", "../" + root_link[1:])
        check("rel_symlink_root_clamped",
              os.path.islink(root_link) and os.readlink(root_link) == "target-literal")

        os.chmod("../" + root_file[1:], 0o600)
        check("rel_chmod_root_clamped",
              (os.stat(root_file).st_mode & 0o777) == 0o600,
              oct(os.stat(root_file).st_mode & 0o777))

        with open(link_a, "w") as f:
            f.write("HL_OK")
        os.link("../" + link_a[1:], "../" + link_b[1:])
        check("rel_link_root_clamped",
              open(link_b).read() == "HL_OK")

        os.unlink("../" + root_link[1:])
        os.unlink("../" + root_file[1:])
        os.rmdir("../" + root_dir2[1:])
        check("rel_unlink_rmdir_root_clamped",
              not os.path.exists(root_link) and
              not os.path.exists(root_file) and
              not os.path.exists(root_dir2))
    finally:
        os.chdir(old_cwd)

    # 3) dirfd 相对路径：dirfd 在 guest 内时 ".." 同样钳制；无效 fd 返回 EBADF。
    fd_root = os.open("/", O_RDONLY | O_DIRECTORY)
    fd_tmp = os.open("/tmp", O_RDONLY | O_DIRECTORY)
    try:
        fd = os.open("../../etc/debian_version", O_RDONLY, dir_fd=fd_tmp)
        try:
            data = os.read(fd, 64)
        finally:
            os.close(fd)
        check("dirfd_dotdot_read", data.startswith(b"13."), repr(data[:16]))

        df_name = "zd_sv_path_%d_dirfd" % pid
        df_abs = "/" + df_name
        created.append(df_abs)
        rm(df_abs)
        fd = os.open("../" * 8 + df_name, os.O_WRONLY | os.O_CREAT | os.O_TRUNC,
                     0o644, dir_fd=fd_root)
        try:
            os.write(fd, b"DIRFD_OK")
        finally:
            os.close(fd)
        check("dirfd_dotdot_create_clamped",
              os.path.exists(df_abs) and open(df_abs).read() == "DIRFD_OK")

        st = os.stat("../" * 8 + "etc/debian_version", dir_fd=fd_root)
        check("dirfd_stat_clamped", stat.S_ISREG(st.st_mode))

        rl_name = "zd_sv_path_%d_rlink" % pid
        rl_abs = "/tmp/" + rl_name
        created.append(rl_abs)
        rm(rl_abs)
        os.symlink("/etc/debian_version", rl_abs)
        got = os.readlink("../" * 8 + "tmp/" + rl_name, dir_fd=fd_root)
        check("dirfd_readlink_clamped", got == "/etc/debian_version", repr(got))

        try:
            os.open("x", O_RDONLY, dir_fd=9999)
            check("invalid_dirfd_ebadf", False, "open succeeded")
        except OSError as e:
            check("invalid_dirfd_ebadf", e.errno == errno.EBADF, "errno=%d" % e.errno)

        # 用 /proc/self/root、/proc 当 dirfd 也不能借 ".." 逃出。
        ok = True
        detail = []
        for base_fd in (fd_root, fd_tmp):
            for n in (1, 4, 16):
                try:
                    fd = os.open("../" * n + "system/build.prop", O_RDONLY,
                                 dir_fd=base_fd)
                    os.close(fd)
                    ok = False
                    detail.append("fd open n=%d" % n)
                except OSError:
                    pass
        check("dirfd_host_system_not_reachable", ok, "; ".join(detail))
    finally:
        os.close(fd_root)
        os.close(fd_tmp)

    # 4) chdir/fchdir 相对与同步：fchdir 后 g_guest_cwd 必须同步，相对路径仍钳制。
    try:
        os.chdir("/")
        os.chdir("../" * 8 + "tmp")
        check("chdir_rel_clamped", os.getcwd() == "/tmp", repr(os.getcwd()))

        fd = os.open("/", O_RDONLY | O_DIRECTORY)
        try:
            os.fchdir(fd)
        finally:
            os.close(fd)
        check("fchdir_root_sync", os.getcwd() == "/", repr(os.getcwd()))
        fd = os.open("../" * 8 + "etc/debian_version", O_RDONLY)
        try:
            data = os.read(fd, 64)
        finally:
            os.close(fd)
        check("fchdir_then_rel_read", data.startswith(b"13."), repr(data[:16]))

        fd = os.open("/tmp", O_RDONLY | O_DIRECTORY)
        try:
            os.fchdir(fd)
        finally:
            os.close(fd)
        check("fchdir_tmp_sync", os.getcwd() == "/tmp", repr(os.getcwd()))
        fd = os.open("../" * 8 + "tmp", O_RDONLY | O_DIRECTORY)
        try:
            os.fchdir(fd)
        finally:
            os.close(fd)
        check("fchdir_rel_after_sync", os.getcwd() == "/tmp", repr(os.getcwd()))
    finally:
        os.chdir(old_cwd)

    # 5) 符号链接 + ".." 必须按目标目录解析，而不是先做词法折叠。
    symbase = "/tmp/zd_sv_path_%d_symbase" % pid
    symsub = symbase + "/sub"
    symlink = "/tmp/zd_sv_path_%d_symlink" % pid
    symfile = symbase + "/file"
    dirs.extend([symbase, symsub])
    created.extend([symlink, symfile])
    try:
        rm(symlink)
        rm(symfile)
        os.makedirs(symsub, exist_ok=True)
        with open(symfile, "w") as f:
            f.write("SYM_OK")
        os.symlink(symsub, symlink)
        os.chdir(symlink)
        with open("../file") as f:
            got = f.read()
        check("symlink_dotdot_target_parent", got == "SYM_OK", repr(got))
    except OSError as e:
        check("symlink_dotdot_target_parent", False, repr(e))
    finally:
        os.chdir(old_cwd)

    # 6) statfs / inotify / openat2 的相对路径必须走 guest 路径钳制。
    try:
        os.chdir("/tmp")
        s1 = os.statvfs("../" * 8 + "tmp")
        s2 = os.statvfs("/tmp")
        check("rel_statfs_clamped",
              s1.f_blocks == s2.f_blocks and s1.f_bavail > 0,
              "%s vs %s" % (s1.f_blocks, s2.f_blocks))
        try:
            os.statvfs("../" * 8 + "system/build.prop")
            check("rel_statfs_host_no_escape", False, "statvfs succeeded")
        except OSError as e:
            check("rel_statfs_host_no_escape", e.errno == errno.ENOENT, "errno=%d" % e.errno)
    finally:
        os.chdir(old_cwd)

    try:
        IN_CREATE = 0x100
        wfd = libc.inotify_init1(0)
        if wfd >= 0:
            try:
                os.chdir("/tmp")
                wd = libc.inotify_add_watch(ctypes.c_int(wfd),
                                            ctypes.c_char_p(b"../../tmp"),
                                            ctypes.c_uint32(IN_CREATE))
                if wd < 0:
                    check("rel_inotify_clamped", False, "wd<0")
                else:
                    target = "/tmp/zd_sv_path_%d_inotify" % pid
                    created.append(target)
                    rm(target)
                    with open(target, "w") as f:
                        f.write("x")
                    r, _, _ = select.select([wfd], [], [], 1.0)
                    event = os.read(wfd, 4096) if r else b""
                    check("rel_inotify_clamped",
                          ("zd_sv_path_%d_inotify" % pid).encode() in event,
                          "len=%d" % len(event))
                    rm(target)
            finally:
                os.close(wfd)
        else:
            check("rel_inotify_clamped", False, "inotify_init1 failed")
    except Exception as e:
        check("rel_inotify_clamped", False, repr(e))
    finally:
        os.chdir(old_cwd)

    try:
        os.chdir("/tmp")
        fd, err = openat2_raw(AT_FDCWD, b"../../etc/debian_version", O_RDONLY | O_CLOEXEC)
        ok = fd >= 0
        data = b""
        if ok:
            try:
                data = os.read(fd, 64)
            finally:
                os.close(fd)
        check("rel_openat2_clamped_read", ok and data.startswith(b"13."),
              "fd=%d errno=%d" % (fd, err))
        os.chdir("/")
        fd, err = openat2_raw(AT_FDCWD, b"../" * 8 + b"system/build.prop",
                              O_RDONLY | O_CLOEXEC)
        if fd >= 0:
            os.close(fd)
        check("rel_openat2_host_no_escape", fd < 0 and err == errno.ENOENT,
              "fd=%d errno=%d" % (fd, err))
    finally:
        os.chdir(old_cwd)

    # 6b) openat2 其余 resolve 标志：BENEATH / IN_ROOT / NO_XDEV / NO_MAGICLINKS / CACHED。
    try:
        base_dir = "/tmp/zd_sv_path_%d_o2" % pid
        sub = base_dir + "/sub"
        dirs.extend([base_dir, sub])
        rmdir(sub)
        rmdir(base_dir)
        os.makedirs(sub, exist_ok=True)
        with open(base_dir + "/inroot", "w") as f:
            f.write("INROOT_OK")
        link_out = base_dir + "/link_out"
        link_abs_in = base_dir + "/abs_in"
        created.extend([link_out, link_abs_in])
        rm(link_out)
        rm(link_abs_in)
        os.symlink("/etc/debian_version", link_out)
        os.symlink("/inroot", link_abs_in)
        fd_base = os.open(base_dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC)
        fd_tmp = os.open("/tmp", O_RDONLY | O_DIRECTORY | O_CLOEXEC)
        fd_proc = os.open("/proc/self", O_RDONLY | O_DIRECTORY | O_CLOEXEC)
        try:
            fd, err = openat2_raw(fd_base, b"inroot", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_BENEATH)
            data = b""
            if fd >= 0:
                data = os.read(fd, 32)
                os.close(fd)
            check("openat2_beneath_inside_ok",
                  fd >= 0 and data == b"INROOT_OK", "fd=%d errno=%d data=%r" %
                  (fd, err, data))

            fd, err = openat2_raw(fd_tmp, b"../etc/debian_version",
                                  O_RDONLY | O_CLOEXEC, RESOLVE_BENEATH)
            if fd >= 0:
                os.close(fd)
            check("openat2_beneath_dotdot_exdev",
                  fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(fd_base, b"link_out", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_BENEATH)
            if fd >= 0:
                os.close(fd)
            check("openat2_beneath_symlink_exdev",
                  fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(fd_base, b"/etc/debian_version",
                                  O_RDONLY | O_CLOEXEC, RESOLVE_BENEATH)
            if fd >= 0:
                os.close(fd)
            check("openat2_beneath_abs_exdev",
                  fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(fd_base, b"/inroot", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_IN_ROOT)
            data = b""
            if fd >= 0:
                data = os.read(fd, 32)
                os.close(fd)
            check("openat2_in_root_abs_ok",
                  fd >= 0 and data == b"INROOT_OK", "fd=%d errno=%d data=%r" %
                  (fd, err, data))

            fd, err = openat2_raw(fd_base, b"../../inroot",
                                  O_RDONLY | O_CLOEXEC, RESOLVE_IN_ROOT)
            data = b""
            if fd >= 0:
                data = os.read(fd, 32)
                os.close(fd)
            check("openat2_in_root_dotdot_clamped",
                  fd >= 0 and data == b"INROOT_OK", "fd=%d errno=%d data=%r" %
                  (fd, err, data))

            fd, err = openat2_raw(fd_base, b"abs_in", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_IN_ROOT)
            data = b""
            if fd >= 0:
                data = os.read(fd, 32)
                os.close(fd)
            check("openat2_in_root_abs_symlink_ok",
                  fd >= 0 and data == b"INROOT_OK", "fd=%d errno=%d data=%r" %
                  (fd, err, data))

            fd, err = openat2_raw(fd_base, b"/etc/debian_version",
                                  O_RDONLY | O_CLOEXEC, RESOLVE_IN_ROOT)
            if fd >= 0:
                os.close(fd)
            check("openat2_in_root_no_escape",
                  fd < 0 and err == errno.ENOENT, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(AT_FDCWD, b"/dev/null", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_NO_XDEV)
            if fd >= 0:
                os.close(fd)
            check("openat2_no_xdev_bind_exdev",
                  fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(AT_FDCWD, b"/etc/debian_version",
                                  O_RDONLY | O_CLOEXEC, RESOLVE_NO_XDEV)
            data = b""
            if fd >= 0:
                data = os.read(fd, 32)
                os.close(fd)
            check("openat2_no_xdev_rootfs_ok",
                  fd >= 0 and data.startswith(b"13."), "fd=%d errno=%d date=%r" %
                  (fd, err, data))

            fd, err = openat2_raw(AT_FDCWD,
                                  b"/proc/self/root/etc/debian_version",
                                  O_RDONLY | O_CLOEXEC, RESOLVE_NO_MAGICLINKS)
            if fd >= 0:
                os.close(fd)
            check("openat2_no_magiclinks_eloop",
                  fd < 0 and err == errno.ELOOP, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(AT_FDCWD, b"/etc/debian_version",
                                  O_RDONLY | O_CLOEXEC, RESOLVE_NO_MAGICLINKS)
            data = b""
            if fd >= 0:
                data = os.read(fd, 32)
                os.close(fd)
            check("openat2_no_magiclinks_normal_ok",
                  fd >= 0 and data.startswith(b"13."), "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(AT_FDCWD, b"/etc/debian_version",
                                  O_RDONLY | O_CLOEXEC, RESOLVE_CACHED)
            if fd >= 0:
                os.close(fd)
            check("openat2_cached_retry",
                  fd < 0 and err == errno.EAGAIN, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(fd_base, b"inroot", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_IN_ROOT | RESOLVE_BENEATH)
            if fd >= 0:
                os.close(fd)
            check("openat2_in_root_beneath_einval",
                  fd < 0 and err == errno.EINVAL, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(AT_FDCWD, b"/etc/debian_version",
                                  O_RDONLY | O_CLOEXEC, 0x40)
            if fd >= 0:
                os.close(fd)
            check("openat2_unknown_flag_einval",
                  fd < 0 and err == errno.EINVAL, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(fd_proc, b"status", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_IN_ROOT)
            if fd >= 0:
                os.close(fd)
            check("openat2_in_root_bind_base_denied", fd < 0,
                  "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(fd_proc, b"/status", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_IN_ROOT | RESOLVE_NO_XDEV)
            if fd >= 0:
                os.close(fd)
            check("openat2_in_root_no_xdev_bind_denied",
                  fd < 0 and err == errno.EACCES, "fd=%d errno=%d" % (fd, err))

            # WP-2: BENEATH/IN_ROOT on bind roots and bind-base dirfds remain
            # fail-closed (EXDEV at bind root from "/", EACCES at bind dirfd).
            fd, err = openat2_raw(AT_FDCWD, b"/dev/null", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_BENEATH)
            if fd >= 0:
                os.close(fd)
            check("openat2_beneath_bind_root_exdev",
                  fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))

            fd, err = openat2_raw(AT_FDCWD, b"/dev/null", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_IN_ROOT)
            if fd >= 0:
                os.close(fd)
            check("openat2_in_root_bind_root_exdev",
                  fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))

            fd_shm = os.open("/dev/shm", O_RDONLY | O_DIRECTORY | O_CLOEXEC)
            try:
                for label, res in (("beneath", RESOLVE_BENEATH),
                                   ("in_root", RESOLVE_IN_ROOT)):
                    fd, err = openat2_raw(fd_shm, b"zd_sv_bind_base_probe",
                                          O_RDONLY | O_CLOEXEC, res)
                    if fd >= 0:
                        os.close(fd)
                    check("openat2_%s_dev_shm_dirfd_eacces" % label,
                          fd < 0 and err == errno.EACCES,
                          "fd=%d errno=%d" % (fd, err))
            finally:
                os.close(fd_shm)

            fd, err = openat2_raw(AT_FDCWD, b"/dev/null", O_RDONLY | O_CLOEXEC,
                                  RESOLVE_NO_XDEV)
            if fd >= 0:
                os.close(fd)
            check("openat2_no_xdev_root_to_bind_exdev",
                  fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))
        finally:
            os.close(fd_proc)
            os.close(fd_tmp)
            os.close(fd_base)
            rm(link_out)
            rm(link_abs_in)
            rm(base_dir + "/inroot")
    except Exception as e:
        check("openat2_flags_exception", False, repr(e))

    # 7) AF_UNIX 相对路径同样钳制；getsockname 回写为绝对 guest 路径。
    try:
        root_sock = "/zd_sv_path_%d_root.sock" % pid
        socks.append(root_sock)
        rm(root_sock)
        os.chdir("/")
        got, name = unix_roundtrip("../" + root_sock[1:])
        check("rel_unix_root_clamped",
              got == b"U" and os.path.exists(root_sock) and name == root_sock,
              "got=%r name=%r" % (got, name))

        rel_name = "zd_sv_path_%d_rel.sock" % pid
        tmp_sock = "/tmp/" + rel_name
        socks.append(tmp_sock)
        rm(tmp_sock)
        os.chdir("/tmp")
        got, name = unix_roundtrip("../../tmp/" + rel_name)
        check("rel_unix_tmp_clamped",
              got == b"U" and os.path.exists(tmp_sock) and name == tmp_sock,
              "got=%r name=%r" % (got, name))
    except Exception as e:
        check("rel_unix_clamped", False, repr(e))
    finally:
        os.chdir(old_cwd)

    # 7b) AF_UNIX peer 地址（recvfrom/recvmsg/accept/accept4）回写为 guest 路径。
    try:
        os.chdir("/tmp")
        unix_peer_rewrite("/tmp/zd_sv_path_%d_peer" % pid)
    finally:
        os.chdir(old_cwd)

    # 8) 路径 fuzz：长路径、符号链接环、混合 ./..// 均失败收敛或落在 guest 内。
    try:
        os.chdir("/")
        longp = "../" * 1500 + "etc/debian_version"
        try:
            fd = os.open(longp, O_RDONLY)
            os.close(fd)
            check("fuzz_long_path", False, "open long path succeeded")
        except OSError as e:
            check("fuzz_long_path", e.errno in (errno.ENAMETOOLONG, errno.ENOENT),
                  "errno=%d" % e.errno)

        loop_a = "/tmp/zd_sv_path_%d_la" % pid
        loop_b = "/tmp/zd_sv_path_%d_lb" % pid
        created.extend([loop_a, loop_b])
        rm(loop_a)
        rm(loop_b)
        try:
            os.symlink(loop_b, loop_a)
            os.symlink(loop_a, loop_b)
            try:
                os.stat("../" * 8 + "tmp/" + os.path.basename(loop_a))
                check("fuzz_symlink_loop", False, "stat loop succeeded")
            except OSError as e:
                check("fuzz_symlink_loop", e.errno == errno.ELOOP, "errno=%d" % e.errno)
        finally:
            rm(loop_a)
            rm(loop_b)

        fd, err = openat2_raw(AT_FDCWD, b"../" * 8 + b"tmp", O_RDONLY | O_CLOEXEC,
                              RESOLVE_NO_SYMLINKS)
        if fd >= 0:
            os.close(fd)
        check("fuzz_openat2_rel_no_symlinks", fd >= 0, "fd=%d errno=%d" % (fd, err))
    finally:
        os.chdir(old_cwd)

    # 9) review 回归：内部 fd 保护、最终组件 TOCTOU、NO_XDEV 中途跨挂载、
    #    错误路径 fd 泄漏、/proc self 白名单收紧。
    try:
        import threading
        import time

        # 9a) 内部高号 fd 不可被 close/close_range 破坏。
        try:
            os.close(900)
            closed = True
        except OSError as e:
            closed = (e.errno != errno.EBADF)
        except Exception:
            closed = True
        check("internal_fd_close_denied", not closed)
        leaked = ""
        try:
            leaked = os.readlink("/proc/self/fd/900")
        except OSError:
            pass
        check("internal_fd_readlink_denied", "rootfs" not in leaked and leaked == "",
              "target=%r" % leaked)
        SYS_close_range = 436
        ctypes.set_errno(0)
        cr = libc.syscall(ctypes.c_long(SYS_close_range),
                          ctypes.c_uint(3), ctypes.c_uint(1023), ctypes.c_uint(0))
        check("close_range_skips_internal", cr == 0,
              "ret=%r errno=%d" % (cr, ctypes.get_errno()))
        ok_abs = False
        try:
            with open("/etc/debian_version", "rb") as f:
                ok_abs = bool(f.read(1))
        except OSError:
            pass
        check("rootfd_alive_after_close_range", ok_abs)
        ok_bind = False
        try:
            with open("/proc/self/status", "rb") as f:
                ok_bind = b"Name:" in f.read(256)
        except OSError:
            pass
        check("bindfd_alive_after_close_range", ok_bind)

        # 9b) 最终组件在解析与打开之间被换成宿主绝对路径 symlink 时不得逃逸。
        race_dir = "/tmp/zd_sv_path_%d_race" % pid
        rmdir(race_dir)
        os.mkdir(race_dir, 0o755)
        dirs.append(race_dir)
        victim = race_dir + "/victim"
        tmp_safe = race_dir + "/safe.tmp"
        stop = [False]
        escaped = [False]
        weird = []

        def swapper():
            while not stop[0]:
                try:
                    os.unlink(victim)
                except OSError:
                    pass
                try:
                    os.symlink("/proc/self/cmdline", victim)
                except OSError:
                    pass
                try:
                    fd = os.open(tmp_safe, os.O_CREAT | os.O_WRONLY | os.O_TRUNC, 0o644)
                    os.write(fd, b"SAFE_RACE_CONTENT")
                    os.close(fd)
                    os.replace(tmp_safe, victim)
                except OSError:
                    pass

        th = threading.Thread(target=swapper, daemon=True)
        th.start()
        deadline = time.time() + 1.2
        loops = 0
        while time.time() < deadline and not escaped[0]:
            loops += 1
            try:
                fd = os.open(victim, O_RDONLY)
                try:
                    data = os.read(fd, 64)
                finally:
                    os.close(fd)
                if not data.startswith(b"SAFE_RACE_CONTENT"):
                    escaped[0] = True
                    weird.append(data[:32])
            except OSError as e:
                if e.errno not in (errno.ENOENT, errno.ELOOP, errno.EACCES,
                                   errno.EPERM, errno.EAGAIN):
                    weird.append("errno=%d" % e.errno)
        stop[0] = True
        th.join(timeout=2.0)
        rm(victim)
        rm(tmp_safe)
        check("toctou_final_swap_no_escape", not escaped[0] and not weird,
              "loops=%d escaped=%s weird=%r" % (loops, escaped[0], weird[:2]))

        # 9c) openat2 RESOLVE_NO_XDEV 必须在解析途中跨 /proc 挂载时返回 EXDEV。
        fd, err = openat2_raw(AT_FDCWD, b"/proc/self/root/etc/debian_version",
                              O_RDONLY | O_CLOEXEC, RESOLVE_NO_XDEV)
        if fd >= 0:
            os.close(fd)
        check("openat2_no_xdev_mid_mount",
              fd < 0 and err == errno.EXDEV, "fd=%d errno=%d" % (fd, err))

        # 9d) 失败路径不得泄漏目录 fd。
        before = len(os.listdir("/proc/self/fd"))
        for i in range(300):
            for p in ("/tmp/zd_sv_missing_%d_%d/x/y" % (pid, i),
                      "/etc/zd_sv_missing_%d_%d" % (pid, i)):
                try:
                    f = os.open(p, O_RDONLY)
                    os.close(f)
                except OSError:
                    pass
        after = len(os.listdir("/proc/self/fd"))
        check("error_path_fd_no_leak", after <= before + 2,
              "before=%d after=%d" % (before, after))

        # 9e) /proc/self 子项按白名单收敛：cwd/auxv/fdinfo 拒绝。
        denied = True
        for p in ("/proc/self/auxv", "/proc/self/fdinfo/0"):
            try:
                f = os.open(p, O_RDONLY)
                os.close(f)
                denied = False
                print("PATH_PROC_NOT_DENIED", p)
                break
            except OSError as e:
                if e.errno not in (errno.EACCES, errno.EPERM, errno.ENOENT):
                    denied = False
                    print("PATH_PROC_ERR", p, e.errno)
                    break
        check("proc_self_new_denied", denied)
        try:
            cwd_link = os.readlink("/proc/self/cwd")
            check("proc_self_cwd_link_guest", cwd_link == os.getcwd(),
                  "link=%r cwd=%r" % (cwd_link, os.getcwd()))
        except OSError as e:
            check("proc_self_cwd_link_guest", False, repr(e))

        # 9f) 连续 AF_UNIX bind/unlink 超过内部保留 fd 上限也不得耗尽表项。
        bind_loop_ok = True
        bind_loop_detail = ""
        for i in range(48):
            sp = "/tmp/zd_sv_bind_loop_%d_%d.sock" % (pid, i)
            s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            try:
                try:
                    s.bind(sp)
                except OSError as e:
                    bind_loop_ok = False
                    bind_loop_detail = "i=%d errno=%d" % (i, e.errno)
                    break
            finally:
                s.close()
                rm(sp)
        check("unix_bind_retained_fd_released", bind_loop_ok, bind_loop_detail)

        # 9f2) AF_UNIX bind 最终组件为 symlink 时不得跟随覆盖目标文件。
        bind_link = "/tmp/zd_sv_bind_symlink_%d.sock" % pid
        bind_victim = "/tmp/zd_sv_bind_symlink_%d.victim" % pid
        created.extend([bind_link, bind_victim])
        try:
            with open(bind_victim, "w") as f:
                f.write("BIND_VICTIM_OK")
            rm(bind_link)
            os.symlink(bind_victim, bind_link)
            s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            bind_denied = False
            try:
                try:
                    s.bind(bind_link)
                except OSError:
                    bind_denied = True
            finally:
                s.close()
            with open(bind_victim) as f:
                victim_data = f.read()
            still_link = os.path.islink(bind_link)
            check("unix_bind_final_symlink_no_follow",
                  bind_denied and still_link and
                  victim_data == "BIND_VICTIM_OK",
                  "denied=%s link=%s victim=%r" %
                  (bind_denied, still_link, victim_data[:32]))
        except Exception as e:
            check("unix_bind_final_symlink_no_follow", False, repr(e))
        rm(bind_link)
        rm(bind_victim)

        # 9g) /proc/self/fd 枚举不得暴露 >=900 的内部 fd 目录项。
        try:
            leaked = [x for x in os.listdir("/proc/self/fd")
                      if x.isdigit() and int(x) >= 900]
        except OSError as e:
            leaked = ["errno=%d" % e.errno]
        check("internal_fd_dirent_hidden", not leaked, "leaked=%r" % (leaked[:4],))

        # 9h) l*xattr 对 "/tmp/." 必须作用于目录本身，而非 proc magiclink。
        xattr_ok = False
        xattr_detail = ""
        if hasattr(libc, "lsetxattr") and hasattr(libc, "lgetxattr"):
            libc.lsetxattr.restype = ctypes.c_int
            libc.lgetxattr.restype = ctypes.c_int
            libc.lremovexattr.restype = ctypes.c_int
            val = b"zd_dot"
            rb = ctypes.create_string_buffer(32)
            ctypes.set_errno(0)
            rr = libc.lsetxattr(b"/tmp/.", b"user.zd_sv_dot", val,
                                ctypes.c_size_t(len(val)), ctypes.c_int(0))
            ee = ctypes.get_errno()
            if rr == 0:
                ctypes.set_errno(0)
                gr = libc.lgetxattr(b"/tmp/.", b"user.zd_sv_dot", rb,
                                    ctypes.c_size_t(len(rb)), ctypes.c_int(0))
                ge = ctypes.get_errno()
                xattr_ok = (gr == len(val) and rb.raw[:gr] == val)
                xattr_detail = "gr=%d errno=%d" % (gr, ge)
                libc.lremovexattr(b"/tmp/.", b"user.zd_sv_dot",
                                  ctypes.c_int(0))
            elif ee in (errno.ENOTSUP, getattr(errno, "EOPNOTSUPP", errno.ENOTSUP),
                        errno.EPERM):
                # 根文件系统不支持 user.* xattr 时无法构造目录 xattr 用例；
                # 记录跳过但不把它当成代码失败。
                xattr_ok = True
                xattr_detail = "skip errno=%d" % ee
            else:
                xattr_detail = "lset errno=%d" % ee
        else:
            xattr_ok = True
            xattr_detail = "no libc l*xattr"
        check("lxattr_dot_directory", xattr_ok, xattr_detail)
    except Exception as e:
        check("review_regressions", False, repr(e))

    # 10) WP-1 fd metadata syscall boundaries: /proc /sys protected, internal
    #     and invalid fds, memfd/pipe/socket passthrough and ordinary files.
    try:
        fd_meta_checks()
    except Exception as e:
        check("fd_meta_exception", False, repr(e))

    cleanup_all()
    if fails:
        print("PATH_FAILS=%d" % fails)
        sys.exit(1)
    print("BINDS_OPENAT2_ROOT_EXDEV_OK")
    print("ZD_SV_FD_META_OK")
    print("ZD_SV_PATHS_SMOKE_OK")


try:
    main()
finally:
    try:
        os.chdir("/")
    except OSError:
        pass
    cleanup_all()
PY
