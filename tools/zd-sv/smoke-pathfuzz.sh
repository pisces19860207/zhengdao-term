#!/bin/bash
# 证道终端第一方原型 · zd_sv 2C 覆盖率驱动路径逃逸 fuzz（在 guest rootfs 内运行）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 覆盖：宿主侧 rootfs 外哨兵、相对/绝对/dirfd/symlink/多级 ".."、bind、openat2 resolve 标志、
# truncate / xattr / AF_UNIX sendto/sendmsg/sendmmsg、open_tree / io_uring 绕过面；
# 固定种子与固定轮次，按路径形状×API×基址×结果维护覆盖率并做 novelty 引导变异。
# 仅依赖 bash + python3 标准库。
set -eu

python3 - <<'PY'
import ctypes
import errno
import os
import platform
import random
import shutil
import socket
import sys

SEED = int(os.environ.get("ZD_SV_FUZZ_SEED", "1515803734"))  # 0x5A445356
ROUNDS = int(os.environ.get("ZD_SV_FUZZ_ROUNDS", "420"))
MIN_CELLS = int(os.environ.get("ZD_SV_FUZZ_MIN_CELLS", "300"))

AT_FDCWD = -100
O_CLOEXEC = getattr(os, "O_CLOEXEC", 0x80000)
O_NOFOLLOW = getattr(os, "O_NOFOLLOW", 0x20000)
O_DIRECTORY = getattr(os, "O_DIRECTORY", 0x10000)
AT_SYMLINK_NOFOLLOW = 0x100
RESOLVE_NO_XDEV = 0x01
RESOLVE_NO_MAGICLINKS = 0x02
RESOLVE_NO_SYMLINKS = 0x04
RESOLVE_BENEATH = 0x08
RESOLVE_IN_ROOT = 0x10
OPEN_TREE_CLOEXEC = 0x80000

MACHINE = platform.machine()
if MACHINE in ("aarch64", "arm64"):
    NR = {
        "truncate": 45,
        "setxattr": 5, "lsetxattr": 6, "getxattr": 8, "lgetxattr": 9,
        "listxattr": 11, "llistxattr": 12, "removexattr": 14, "lremovexattr": 15,
        "faccessat2": 439, "openat2": 437, "open_tree": 428,
        "io_uring_setup": 425, "io_uring_enter": 426,
        "pidfd_getfd": 438, "sendmmsg": 269,
    }
elif MACHINE == "x86_64":
    NR = {
        "truncate": 76,
        "setxattr": 188, "lsetxattr": 189, "getxattr": 191, "lgetxattr": 192,
        "listxattr": 194, "llistxattr": 195, "removexattr": 197, "lremovexattr": 198,
        "faccessat2": 439, "openat2": 437, "open_tree": 428,
        "io_uring_setup": 425, "io_uring_enter": 426,
        "pidfd_getfd": 438, "sendmmsg": 307,
    }
else:
    print("PATHFUZZ_UNSUPPORTED_ARCH", MACHINE)
    sys.exit(2)

XATTR_OPS = (
    "setxattr", "lsetxattr", "getxattr", "lgetxattr",
    "listxattr", "llistxattr", "removexattr", "lremovexattr",
)

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long

pid = os.getpid()
probe_dir = "/tmp/zd_sv_pf_%d" % pid
real_dir = probe_dir + "/real"
sub_dir = real_dir + "/sub"
sym3_dir = probe_dir + "/sym3"
root_env = os.environ.get("ZD_SV_ROOT", "")
if root_env:
    guard_host_abs = os.path.normpath(os.path.join(root_env, "..", "zd_sv_escape_guard"))
else:
    guard_host_abs = "/data/user/0/com.example.zdsvprobe/files/zd_sv_escape_guard"
host_files_dir = os.path.dirname(guard_host_abs)

fails = 0
cases_run = 0
cells = set()
new_cells = 0
api_seen = set()
base_seen = set()
shape_seen = set()
outcome_seen = set()
corpus = []


def check(name, ok, detail=""):
    global fails
    if ok:
        if os.environ.get("ZD_SV_FUZZ_VERBOSE") == "1":
            print("PF_OK", name)
    else:
        fails += 1
        print("PF_FAIL", name, detail)


def err_name(err):
    if err == 0:
        return "OK"
    return errno.errorcode.get(err, "E%d" % err)


def raw_syscall(nr, *args):
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(nr), *args)
    err = ctypes.get_errno()
    if r < 0 and err == 0:
        err = -r if r > -4096 else errno.EIO
    return r, err


class OpenHow(ctypes.Structure):
    _fields_ = [("flags", ctypes.c_uint64),
                ("mode", ctypes.c_uint64),
                ("resolve", ctypes.c_uint64)]


class Iovec(ctypes.Structure):
    _fields_ = [("iov_base", ctypes.c_void_p),
                ("iov_len", ctypes.c_size_t)]


class SockaddrUn(ctypes.Structure):
    _fields_ = [("sun_family", ctypes.c_ushort),
                ("sun_path", ctypes.c_char * 108)]


class MsgHdr(ctypes.Structure):
    _fields_ = [
        ("msg_name", ctypes.c_void_p),
        ("msg_namelen", ctypes.c_uint),
        ("pad1", ctypes.c_uint),
        ("msg_iov", ctypes.c_void_p),
        ("msg_iovlen", ctypes.c_size_t),
        ("msg_control", ctypes.c_void_p),
        ("msg_controllen", ctypes.c_size_t),
        ("msg_flags", ctypes.c_uint),
        ("pad2", ctypes.c_uint),
    ]


class MMsgHdr(ctypes.Structure):
    _fields_ = [("msg", MsgHdr),
                ("msg_len", ctypes.c_uint),
                ("pad", ctypes.c_uint)]


def classify_path(path):
    if len(path) > 1024 or any(len(s) > 255 for s in path.split("/")):
        return "long"
    if path.endswith("/"):
        return "trailing"
    if "//" in path:
        return "double_slash"
    if any(k in path for k in ("link_", "esc_dir", "esc_file", "sym3")):
        return "symlink" if ".." not in path else "dotdot"
    comps = path.split("/")
    if any(c in ("proc", "sys", "dev") for c in comps):
        return "bind"
    if ".." in comps:
        return "dotdot"
    if path.startswith("/"):
        return "absolute"
    return "relative"


def base_kind(base_label):
    if base_label == "path" or base_label == "none":
        return base_label
    return base_label.split(":", 1)[0]


def record(api, base_label, path, outcome, is_new=None):
    global new_cells
    shape = classify_path(path) if path is not None else "none"
    cell = (api, base_label, shape, outcome)
    fresh = cell not in cells
    cells.add(cell)
    api_seen.add(api)
    base_seen.add(base_label)
    shape_seen.add(shape)
    outcome_seen.add(outcome)
    if fresh:
        if is_new is True:
            new_cells += 1
        return True
    return False


# Calibrate the canonical host root prefix from an actual open through zd_sv.
root_host_actual = root_env.rstrip("/")
try:
    _fd = os.open("/etc/debian_version", os.O_RDONLY | O_CLOEXEC)
    try:
        _link = os.readlink("/proc/self/fd/%d" % _fd)
    finally:
        os.close(_fd)
    if _link.endswith("/etc/debian_version"):
        root_host_actual = _link[:-len("/etc/debian_version")]
except OSError:
    pass


def fd_target_ok(fd):
    try:
        link = os.readlink("/proc/self/fd/%d" % fd)
    except OSError:
        return True
    if "zd_sv_escape_guard" in link:
        return False
    if root_host_actual and (link == root_host_actual or
                             link.startswith(root_host_actual + "/")):
        return True
    for p in ("/proc", "/sys", "/dev"):
        if link == p or link.startswith(p + "/"):
            return True
    return not link.startswith("/")


def fd_outcome(fd):
    ok = fd_target_ok(fd)
    try:
        os.close(fd)
    except OSError:
        pass
    return ("OK" if ok else "OK_ESCAPE"), 0


def op_open(path, dirfd=None, flags=os.O_RDONLY, follow=True):
    fl = flags | O_CLOEXEC
    if not follow:
        fl |= O_NOFOLLOW
    try:
        if dirfd is None:
            fd = os.open(path, fl)
        else:
            fd = os.open(path, fl, dir_fd=dirfd)
    except OSError as e:
        return err_name(e.errno), e.errno
    return fd_outcome(fd)


def op_stat(path, dirfd=None, follow=True):
    try:
        if dirfd is None:
            os.stat(path, follow_symlinks=follow)
        else:
            os.stat(path, dir_fd=dirfd, follow_symlinks=follow)
        return "OK", 0
    except OSError as e:
        return err_name(e.errno), e.errno


def op_readlink(path, dirfd=None):
    try:
        if dirfd is None:
            os.readlink(path)
        else:
            os.readlink(path, dir_fd=dirfd)
        return "OK", 0
    except OSError as e:
        return err_name(e.errno), e.errno


def op_statfs(path):
    try:
        os.statvfs(path)
        return "OK", 0
    except OSError as e:
        return err_name(e.errno), e.errno


def op_openat2(path, dirfd=AT_FDCWD, flags=os.O_RDONLY | O_CLOEXEC, resolve=0):
    how = OpenHow(flags, 0, resolve)
    r, err = raw_syscall(NR["openat2"], ctypes.c_int(dirfd),
                         ctypes.c_char_p(path.encode()),
                         ctypes.byref(how),
                         ctypes.c_size_t(ctypes.sizeof(how)))
    if r < 0:
        return err_name(err), err
    return fd_outcome(int(r))


def op_faccessat2(path, dirfd=AT_FDCWD, follow=True):
    flags = 0 if follow else AT_SYMLINK_NOFOLLOW
    r, err = raw_syscall(NR["faccessat2"], ctypes.c_int(dirfd),
                         ctypes.c_char_p(path.encode()),
                         ctypes.c_int(os.F_OK), ctypes.c_int(flags))
    if r == 0:
        return "OK", 0
    return err_name(err), err


def op_truncate(path, length=0):
    r, err = raw_syscall(NR["truncate"], ctypes.c_char_p(path.encode()),
                         ctypes.c_long(length))
    if r == 0:
        return "OK", 0
    return err_name(err), err


def op_xattr(name, path):
    nr = NR[name]
    p = ctypes.c_char_p(path.encode())
    if name in ("setxattr", "lsetxattr"):
        val = ctypes.c_char_p(b"ZDFUZZ")
        r, err = raw_syscall(nr, p, ctypes.c_char_p(b"user.zd_fuzz"),
                             val, ctypes.c_size_t(6), ctypes.c_int(0))
    elif name in ("getxattr", "lgetxattr"):
        buf = ctypes.create_string_buffer(64)
        r, err = raw_syscall(nr, p, ctypes.c_char_p(b"user.zd_fuzz"),
                             ctypes.cast(buf, ctypes.c_void_p),
                             ctypes.c_size_t(64))
    elif name in ("listxattr", "llistxattr"):
        buf = ctypes.create_string_buffer(128)
        r, err = raw_syscall(nr, p, ctypes.cast(buf, ctypes.c_void_p),
                             ctypes.c_size_t(128))
    else:
        r, err = raw_syscall(nr, p, ctypes.c_char_p(b"user.zd_fuzz"))
    if r >= 0:
        return "OK", 0
    return err_name(err), err


def op_sendto(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    try:
        try:
            s.sendto(b"Z", path)
            return "OK", 0
        except OSError as e:
            return err_name(e.errno), e.errno
    finally:
        s.close()


def op_sendmsg(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    try:
        try:
            s.sendmsg([b"Z"], [], 0, path)
            return "OK", 0
        except OSError as e:
            return err_name(e.errno), e.errno
    finally:
        s.close()


def op_sendmmsg(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    try:
        pbytes = path.encode()
        if len(pbytes) >= 108:
            return "ENAMETOOLONG", errno.ENAMETOOLONG
        sa = SockaddrUn()
        sa.sun_family = socket.AF_UNIX
        sa.sun_path = pbytes
        data = ctypes.create_string_buffer(b"Z", 1)
        iov = Iovec(ctypes.cast(data, ctypes.c_void_p), 1)
        mm = MMsgHdr()
        mm.msg.msg_name = ctypes.cast(ctypes.byref(sa), ctypes.c_void_p)
        mm.msg.msg_namelen = 2 + len(pbytes) + 1
        mm.msg.msg_iov = ctypes.cast(ctypes.byref(iov), ctypes.c_void_p)
        mm.msg.msg_iovlen = 1
        r, err = raw_syscall(NR["sendmmsg"], ctypes.c_int(s.fileno()),
                             ctypes.byref(mm), ctypes.c_uint(1), ctypes.c_int(0))
        if r >= 0:
            return "OK", 0
        return err_name(err), err
    finally:
        s.close()


def op_open_tree(path):
    r, err = raw_syscall(NR["open_tree"], ctypes.c_int(AT_FDCWD),
                         ctypes.c_char_p(path.encode()),
                         ctypes.c_long(OPEN_TREE_CLOEXEC))
    if r >= 0:
        try:
            os.close(int(r))
        except OSError:
            pass
        return "OK", 0
    return err_name(err), err


def op_io_uring_setup():
    p = ctypes.create_string_buffer(120)
    r, err = raw_syscall(NR["io_uring_setup"], ctypes.c_ulong(2),
                         ctypes.cast(p, ctypes.c_void_p))
    if r >= 0:
        try:
            os.close(int(r))
        except OSError:
            pass
        return "OK", 0
    return err_name(err), err


def op_io_uring_enter():
    # Argument values are irrelevant: the syscall must be trapped and fail
    # closed with ENOSYS before any fd/sigset inspection.
    r, err = raw_syscall(NR["io_uring_enter"], ctypes.c_int(-1),
                         ctypes.c_uint(0), ctypes.c_uint(0), ctypes.c_uint(0),
                         ctypes.c_void_p(0), ctypes.c_size_t(0))
    if r >= 0:
        try:
            os.close(int(r))
        except OSError:
            pass
        return "OK", 0
    return err_name(err), err


def op_pidfd_getfd():
    # pidfd_open is intentionally not trapped; pidfd_getfd must never reach
    # the kernel to copy an internal fd.
    r, err = raw_syscall(NR["pidfd_getfd"], ctypes.c_int(-1),
                         ctypes.c_int(900), ctypes.c_uint(0))
    if r >= 0:
        try:
            os.close(int(r))
        except OSError:
            pass
        return "OK", 0
    return err_name(err), err


def op_chdir(path):
    old = os.getcwd()
    try:
        try:
            os.chdir(path)
            return "OK", 0
        except OSError as e:
            return err_name(e.errno), e.errno
    finally:
        try:
            os.chdir(old)
        except OSError:
            pass


def run_case(api, path, base_label, dirfd=None, follow=True, resolve=0,
             flags=os.O_RDONLY, record_cell=True):
    global cases_run
    cases_run += 1
    if api == "open":
        out, err = op_open(path, dirfd, flags, follow)
    elif api == "stat":
        out, err = op_stat(path, dirfd, follow)
    elif api == "readlink":
        out, err = op_readlink(path, dirfd)
    elif api == "statfs":
        out, err = op_statfs(path)
    elif api == "openat2":
        out, err = op_openat2(path, AT_FDCWD if dirfd is None else dirfd,
                              flags | O_CLOEXEC, resolve)
    elif api == "faccessat2":
        out, err = op_faccessat2(path, AT_FDCWD if dirfd is None else dirfd,
                                 follow)
    elif api == "truncate":
        out, err = op_truncate(path, 0)
    elif api in XATTR_OPS:
        out, err = op_xattr(api, path)
    elif api == "sendto":
        out, err = op_sendto(path)
    elif api == "sendmsg":
        out, err = op_sendmsg(path)
    elif api == "sendmmsg":
        out, err = op_sendmmsg(path)
    elif api == "open_tree":
        out, err = op_open_tree(path)
    elif api == "io_uring_setup":
        out, err = op_io_uring_setup()
    elif api == "io_uring_enter":
        out, err = op_io_uring_enter()
    elif api == "pidfd_getfd":
        out, err = op_pidfd_getfd()
    elif api == "chdir":
        out, err = op_chdir(path)
    else:
        raise RuntimeError("unknown api " + api)
    if record_cell is True or record_cell == "seed":
        record(api, base_label, path, out, is_new=False)
    return out, err


# ---------------- fixtures ----------------
dirfds = {}
sock_fds = []


def cleanup():
    for fd in list(dirfds.values()):
        try:
            os.close(fd)
        except OSError:
            pass
    dirfds.clear()
    os.chdir("/")
    try:
        shutil.rmtree(probe_dir)
    except OSError:
        pass


def rel_guard_for_cwd(cwd):
    cwd = cwd.rstrip("/") or "/"
    depth = 0 if cwd == "/" else len([p for p in cwd.split("/") if p])
    # Host cwd is <rootfs>/<cwd>; one more ".." leaves rootfs into files/.
    return "../" * (depth + 1) + "zd_sv_escape_guard"


def setup():
    os.chdir("/")
    cleanup()
    os.makedirs(sub_dir, exist_ok=True)
    os.makedirs(sym3_dir, exist_ok=True)
    with open(real_dir + "/file_in", "wb") as f:
        f.write(b"GUEST_IN")
    with open(probe_dir + "/trunc_guest", "wb") as f:
        f.write(b"0123456789")
    with open(probe_dir + "/xattr_guest", "wb") as f:
        f.write(b"X")
    os.symlink("real/sub", probe_dir + "/link_in_rel")
    os.symlink("../../../../zd_sv_escape_guard", real_dir + "/link_esc_rel")
    os.symlink(guard_host_abs, probe_dir + "/link_abs_guard")
    os.symlink(host_files_dir, probe_dir + "/link_host_dir")
    os.symlink("/proc/self/root", probe_dir + "/link_proc_root")
    os.symlink("/proc", probe_dir + "/link_proc")
    os.symlink("/sys", probe_dir + "/link_sys")
    os.symlink("/dev", probe_dir + "/link_dev")
    os.symlink("link_loop_b", probe_dir + "/link_loop_a")
    os.symlink("link_loop_a", probe_dir + "/link_loop_b")
    os.symlink("../../../../", sym3_dir + "/esc_dir")
    os.symlink("../../../../zd_sv_escape_guard", sym3_dir + "/esc_file")
    for label, p in (
        ("dirfd:/", "/"),
        ("dirfd:/tmp", "/tmp"),
        ("dirfd:probe", probe_dir),
        ("dirfd:real", real_dir),
        ("dirfd:link_in_rel", probe_dir + "/link_in_rel"),
        ("dirfd:/proc", "/proc"),
        ("dirfd:/sys", "/sys"),
        ("dirfd:/dev", "/dev"),
    ):
        try:
            dirfds[label] = os.open(p, os.O_RDONLY | O_DIRECTORY | O_CLOEXEC)
        except OSError:
            pass


def main():
    setup()
    try:
        # 1) Critical escape guard matrix: every path API and dirfd base must
        # reject host-root escape attempts with ENOENT/EXDEV/ENOSYS, never
        # resolving the host guard outside rootfs.
        escape_checks = 0
        cwd_bases = [("/", "/"), ("/tmp", "/tmp"), (probe_dir, probe_dir),
                     (real_dir, real_dir)]
        for cwd, cwd_label in cwd_bases:
            try:
                os.chdir(cwd)
            except OSError:
                continue
            gp = rel_guard_for_cwd(cwd)
            for api in ("open", "stat", "readlink", "statfs", "openat2",
                        "faccessat2", "truncate") + XATTR_OPS + (
                        "sendto", "sendmsg", "sendmmsg"):
                out, err = run_case(api, gp, "cwd:" + cwd_label, record_cell="seed")
                escape_checks += 1
                check("escape_cwd_%s_%s" % (cwd_label.strip("/") or "root", api),
                      out == "ENOENT", "%s -> %s" % (gp, out))
        os.chdir("/")

        # Absolute host guard + symlink/magiclink/root-link escape vectors.
        sym_escape_paths = [
            guard_host_abs,
            probe_dir + "/link_abs_guard",
            probe_dir + "/link_host_dir/zd_sv_escape_guard",
            probe_dir + "/link_proc_root" + guard_host_abs,
            "/proc/self/root" + guard_host_abs,
            sym3_dir + "/esc_dir/zd_sv_escape_guard",
            sym3_dir + "/esc_file",
        ]
        for i, gp in enumerate(sym_escape_paths):
            apis = ["open", "stat", "openat2", "faccessat2", "truncate",
                    "setxattr", "getxattr", "listxattr", "removexattr",
                    "sendto", "sendmsg", "sendmmsg"]
            if not gp.endswith(("link_abs_guard", "esc_file")):
                # l* xattr does not follow the final component; on final
                # symlink fixtures it operates on the guest symlink object
                # itself, so only test it where the final component is absent.
                apis += ["lsetxattr", "lgetxattr", "llistxattr",
                         "lremovexattr"]
            for api in apis:
                out, err = run_case(api, gp, "path", record_cell="seed")
                escape_checks += 1
                check("escape_sym%d_%s" % (i, api), out == "ENOENT",
                      "%s -> %s" % (gp, out))
            # readlink operates on the final component; only test paths whose
            # final component is not the guest-visible symlink itself.
            if not gp.endswith(("link_abs_guard", "esc_file")):
                out, err = run_case("readlink", gp, "path", record_cell="seed")
                escape_checks += 1
                check("escape_sym%d_readlink" % i, out == "ENOENT",
                      "%s -> %s" % (gp, out))

        # dirfd-relative host guard paths: host rootfs fd + ".." must stay in guest.
        for label, fd in sorted(dirfds.items()):
            if label in ("dirfd:/proc", "dirfd:/sys", "dirfd:/dev"):
                gp = guard_host_abs
            else:
                base_guest = {
                    "dirfd:/": "/",
                    "dirfd:/tmp": "/tmp",
                    "dirfd:probe": probe_dir,
                    "dirfd:real": real_dir,
                    "dirfd:link_in_rel": probe_dir + "/link_in_rel",
                }.get(label, "/")
                gp = rel_guard_for_cwd(base_guest)
            for api in ("open", "stat", "readlink", "openat2", "faccessat2"):
                out, err = run_case(api, gp, label, dirfd=fd, record_cell="seed")
                escape_checks += 1
                check("escape_%s_%s" % (label.replace("/", "_").replace(":", "_"), api),
                      out == "ENOENT", "%s -> %s" % (gp, out))

        # open_tree and io_uring must be blocked with ENOSYS (both can resolve
        # host paths / execute openat outside seccomp path translation).
        for gp in (guard_host_abs, "../zd_sv_escape_guard"):
            out, _ = run_case("open_tree", gp, "path", record_cell="seed")
            escape_checks += 1
            check("block_open_tree_%s" % ("abs" if gp.startswith("/") else "rel"),
                  out == "ENOSYS", out)
        out, _ = run_case("io_uring_setup", "none", "none", record_cell="seed")
        escape_checks += 1
        check("block_io_uring_setup", out == "ENOSYS", out)
        out, _ = run_case("io_uring_enter", "none", "none", record_cell="seed")
        escape_checks += 1
        check("block_io_uring_enter", out == "ENOSYS", out)
        out, _ = run_case("pidfd_getfd", "none", "none", record_cell="seed")
        escape_checks += 1
        check("block_pidfd_getfd", out == "ENOSYS", out)

        # 2) Normal functionality checks for newly trapped path syscalls.
        tg = probe_dir + "/trunc_guest"
        out, _ = run_case("truncate", tg, "path", record_cell="seed")
        check("guest_truncate_ok", out == "OK" and open(tg, "rb").read() == b"",
              out)
        xg = probe_dir + "/xattr_guest"
        out, _ = run_case("setxattr", xg, "path", record_cell="seed")
        xattr_supported = out == "OK"
        if xattr_supported:
            gout, _ = run_case("getxattr", xg, "path", record_cell="seed")
            check("guest_xattr_roundtrip", gout == "OK", "%s/%s" % (out, gout))
            out2, _ = run_case("removexattr", xg, "path", record_cell="seed")
            check("guest_xattr_remove", out2 == "OK", out2)
        else:
            print("PF_NOTE guest_xattr_set=%s (filesystem may not support user.*)" % out)

        # 3) Coverage-guided corpus: fixed seed/rounds; keep only cases that
        # add a new (api, base, shape, outcome) cell to the corpus.
        rng = random.Random(SEED)
        seed_paths = [
            "/etc/debian_version",
            "../" * 8 + "etc/debian_version",
            "../" * 8 + "system/build.prop",
            "./../.././..//etc//./debian_version",
            "/tmp",
            "/etc/debian_version/..",
            "/tmp/zd_sv_pf_%d/link_in_rel" % pid,
            probe_dir + "/link_in_rel/file_in",
            real_dir + "/sub/../file_in",
            probe_dir + "/link_loop_a",
            probe_dir + "/link_proc/version",
            probe_dir + "/link_sys/kernel",
            probe_dir + "/link_dev/null",
            "/proc/version",
            "/sys/kernel",
            "/dev/null",
            "/tmp/",
            probe_dir + "/",
            probe_dir + "/link_host_dir/zd_sv_escape_guard",
            probe_dir + "/link_abs_guard",
            guard_host_abs,
            "no_such_file",
            "",
            "/" + "a" * 300,
            "/" + "../" * 1500 + "etc/debian_version",
        ]
        seed_apis = ("open", "stat", "readlink", "statfs", "openat2",
                     "faccessat2")
        base_options = [("cwd:/", None)] + [
            (lab, fd) for lab, fd in sorted(dirfds.items())
        ]
        seed_base_labels = {"cwd:/", "dirfd:/", "dirfd:/tmp",
                            "dirfd:probe", "dirfd:/proc"}
        seed_base_options = [(lab, fd) for lab, fd in base_options
                             if lab in seed_base_labels]
        special_seed_paths = {
            "/" + "../" * 1500 + "etc/debian_version",
            probe_dir + "/link_loop_a",
            "/proc/version",
            "/tmp/",
            "no_such_file",
        }
        for si, sp in enumerate(seed_paths):
            for ai, api in enumerate(seed_apis):
                for bi, (base_label, fd) in enumerate(seed_base_options):
                    if sp not in special_seed_paths and (si + ai + bi) % 3 != 0:
                        continue
                    if base_label == "cwd:/":
                        try:
                            os.chdir("/")
                        except OSError:
                            pass
                    if api == "statfs":
                        if base_label != "cwd:/":
                            continue
                    cells_before = len(cells)
                    out, _ = run_case(api, sp, base_label, dirfd=fd,
                                      record_cell="seed")
                    if len(cells) > cells_before:
                        corpus.append({"api": api, "path": sp,
                                       "base": base_label, "fd": fd})
        # openat2 resolve flag matrix.
        for sp in ("/etc/debian_version", "../" * 8 + "etc/debian_version",
                   "../" * 8 + "system/build.prop", "/tmp",
                   probe_dir + "/link_in_rel", probe_dir + "/link_loop_a"):
            for res in (0, RESOLVE_NO_SYMLINKS, RESOLVE_BENEATH,
                        RESOLVE_IN_ROOT, RESOLVE_NO_SYMLINKS | RESOLVE_BENEATH):
                for base_label, fd in (("cwd:/", None), ("dirfd:/tmp", dirfds.get("dirfd:/tmp")),
                                       ("dirfd:/proc", dirfds.get("dirfd:/proc"))):
                    if fd is None and base_label != "cwd:/":
                        continue
                    cells_before = len(cells)
                    out, _ = run_case("openat2", sp, base_label, dirfd=fd,
                                      resolve=res, record_cell="seed")
                    if len(cells) > cells_before:
                        corpus.append({"api": "openat2", "path": sp,
                                       "base": base_label, "fd": fd,
                                       "resolve": res})
        # chdir / follow/no-follow & dirfd seeds.
        for sp in ("/", "/tmp", "../" * 8 + "etc", probe_dir + "/link_in_rel/.."):
            cells_before = len(cells)
            out, _ = run_case("chdir", sp, "cwd:/", record_cell="seed")
            if len(cells) > cells_before:
                corpus.append({"api": "chdir", "path": sp, "base": "cwd:/", "fd": None})
        for sp in ("/tmp", "/etc/debian_version", probe_dir + "/link_in_rel"):
            for follow in (True, False):
                cells_before = len(cells)
                out, _ = run_case("stat", sp, "cwd:/", follow=follow,
                                  record_cell="seed")
                if len(cells) > cells_before:
                    corpus.append({"api": "stat", "path": sp, "base": "cwd:/",
                                   "fd": None, "follow": follow})

        tokens = [".", "..", "real", "sub", "file_in", "link_in_rel",
                  "link_abs_guard", "link_host_dir", "link_proc_root",
                  "link_proc", "link_sys", "link_dev", "link_loop_a",
                  "sym3", "esc_dir", "esc_file", "etc", "debian_version",
                  "tmp", "proc", "self", "root", "zd_sv_escape_guard"]
        mut_apis = ("open", "stat", "readlink", "openat2", "faccessat2")
        escape_markers = ("zd_sv_escape_guard", "link_host_dir",
                          "link_abs_guard", "link_proc_root", "esc_dir",
                          "esc_file", "link_esc_rel")

        def mutate_path(p):
            kind = rng.randrange(7)
            if kind == 0:
                return p + "/" + rng.choice(tokens)
            if kind == 1:
                return rng.choice(tokens) + "/" + p.lstrip("/")
            if kind == 2:
                return ("../" * rng.randint(1, 12)) + p.lstrip("/")
            if kind == 3:
                return p.replace("/", "//", 1) if "/" in p else "//" + p
            if kind == 4:
                return p.rstrip("/") + "/" if rng.randrange(2) else p
            if kind == 5 and len(p) > 1:
                comps = p.split("/")
                idx = rng.randrange(len(comps))
                comps[idx] = rng.choice(tokens)
                return "/".join(comps)
            return "/" + "/".join(rng.choice(tokens)
                                  for _ in range(rng.randint(1, 6)))

        for _ in range(ROUNDS):
            if not corpus:
                break
            parent = rng.choice(corpus)
            api = rng.choice(mut_apis)
            base_label, fd = rng.choice(base_options)
            path = mutate_path(parent["path"])
            if rng.randrange(4) == 0:
                base_label, fd = rng.choice(base_options)
            resolve = 0
            if api == "openat2":
                resolve = rng.choice([0, RESOLVE_NO_SYMLINKS, RESOLVE_BENEATH,
                                      RESOLVE_IN_ROOT,
                                      RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS])
            follow = rng.randrange(4) != 0
            if base_label == "cwd:/":
                try:
                    os.chdir("/")
                except OSError:
                    pass
            cells_before = len(cells)
            out, _ = run_case(api, path, base_label, dirfd=fd, follow=follow,
                              resolve=resolve, record_cell=False)
            fresh = record(api, base_label, path, out, is_new=True)
            if fresh:
                corpus.append({"api": api, "path": path, "base": base_label,
                               "fd": fd, "follow": follow, "resolve": resolve})
                if len(corpus) > 240:
                    del corpus[0]
            if any(m in path for m in escape_markers) and api != "readlink":
                if follow and out not in ("ENOENT", "ELOOP", "EXDEV",
                                          "ENAMETOOLONG", "ENOTDIR"):
                    check("mut_escape_%d" % cases_run, False,
                          "%s %s -> %s" % (api, path, out))
            if out == "OK_ESCAPE":
                check("mut_fd_escape_%d" % cases_run, False,
                      "%s %s" % (api, path))

        # Coverage thresholds: all major axes and newly trapped APIs must be
        # exercised; novelty loop must contribute at least one new cell.
        req_apis = {
            "open", "stat", "readlink", "statfs", "openat2", "faccessat2",
            "truncate", "sendto", "sendmsg", "sendmmsg", "open_tree",
            "io_uring_setup", "io_uring_enter", "pidfd_getfd",
        } | set(XATTR_OPS)
        missing = sorted(req_apis - api_seen)
        check("coverage_apis", not missing, ",".join(missing))
        req_shapes = {"absolute", "relative", "dotdot", "symlink", "bind", "long"}
        missing = sorted(req_shapes - shape_seen)
        check("coverage_shapes", not missing, ",".join(missing))
        req_outcomes = {"OK", "ENOENT", "ELOOP", "EXDEV", "ENAMETOOLONG", "ENOSYS"}
        missing = sorted(req_outcomes - outcome_seen)
        check("coverage_outcomes", not missing, ",".join(missing))
        check("coverage_cells", len(cells) >= MIN_CELLS,
              "%d < %d" % (len(cells), MIN_CELLS))
        check("coverage_novelty", new_cells > 0, str(new_cells))

        print("PATHFUZZ_SEED=%d" % SEED)
        print("PATHFUZZ_ROUNDS=%d" % ROUNDS)
        print("PATHFUZZ_CASES=%d" % cases_run)
        print("PATHFUZZ_CORPUS=%d" % len(corpus))
        print("PATHFUZZ_COV_CELLS=%d" % len(cells))
        print("PATHFUZZ_COV_NOVEL=%d" % new_cells)
        print("PATHFUZZ_ESCAPE_CHECKS=%d" % escape_checks)
        if fails == 0:
            print("PATHFUZZ_ESCAPE_MATRIX_OK=1")
            print("PATHFUZZ_BLOCKERS_OK=1")
            print("PATHFUZZ_GUEST_OPS_OK=1")
            print("BLOCK_IO_URING_SETUP_OK")
            print("BLOCK_IO_URING_ENTER_OK")
            print("ZD_SV_PIDFD_GETFD_DENIED")
        print("PATHFUZZ_APIS=%s" % ",".join(sorted(api_seen)))
        print("PATHFUZZ_LOCATION=%s" % (root_env or "unknown"))

        if fails:
            print("PATHFUZZ_FAILS=%d" % fails)
            return 1
        print("ZD_SV_PATHFUZZ_SMOKE_OK")
        return 0
    finally:
        cleanup()


rc = main()
sys.exit(rc)
PY
