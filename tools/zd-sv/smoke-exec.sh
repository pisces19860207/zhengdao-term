#!/bin/bash
# 证道终端第一方原型 · zd_sv 非交互/非 PTY exec 收尾 smoke
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 覆盖：execve/execveat（绝对/相对/dirfd/O_PATH/AT_EMPTY_PATH/symlink）、
#       畸形 ELF 确定性拒绝、多线程 exec 清理、重复自 exec（ET_EXEC 与 PIE）。
set -euo pipefail

PY=/tmp/zd_sv_exec_regress.py
cat > "$PY" <<'PY'
import ctypes
import errno
import os
import shutil
import signal
import struct
import subprocess
import sys
import threading
import time

PY_PATH = "/tmp/zd_sv_exec_regress.py"
SYS_execveat = 281
SYS_set_robust_list = (99 if os.uname().machine.startswith("aarch64")
                       else 273)
AT_FDCWD = -100
AT_EMPTY_PATH = 0x1000
AT_SYMLINK_NOFOLLOW = 0x100

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long


def call_execveat(dirfd, path, argv, flags=0):
    av = (ctypes.c_char_p * (len(argv) + 1))(
        *[a.encode() for a in argv], None)
    ev = [e for e in os.environb if not e.startswith(b"LD_PRELOAD=")]
    ep = (ctypes.c_char_p * (len(ev) + 1))(*ev, None)
    p = path.encode() if isinstance(path, str) else path
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(SYS_execveat), ctypes.c_int(dirfd),
                     ctypes.c_char_p(p), av, ep, ctypes.c_int(flags))
    e = ctypes.get_errno()
    if r < 0 and e:
        raise OSError(e, os.strerror(e))
    raise RuntimeError("execveat returned %d" % r)


def run_child(name, fn, expect_errno=None):
    # For expect_errno cases a matching error exits with a dedicated code so
    # that a successful exec (e.g. /bin/echo exiting 0) cannot masquerade as
    # "the expected error happened".
    expected_code = 77
    pid = os.fork()
    if pid == 0:
        try:
            fn()
        except OSError as e:
            if expect_errno is not None and e.errno == expect_errno:
                os._exit(expected_code)
            print("EXEC_CHILD_OSERROR %s errno=%d %s" % (name, e.errno, e.strerror),
                  flush=True)
            os._exit(22)
        except BaseException as e:
            print("EXEC_CHILD_ERROR %s %r" % (name, e), flush=True)
            os._exit(23)
        print("EXEC_CHILD_NO_EXEC %s" % name, flush=True)
        os._exit(21)
    _, st = os.waitpid(pid, 0)
    want_exit = expected_code if expect_errno is not None else 0
    if os.WIFEXITED(st) and os.WEXITSTATUS(st) == want_exit:
        print("EXEC_OK %s" % name, flush=True)
        return True
    if os.WIFSIGNALED(st):
        print("EXEC_FAIL %s signal=%d" % (name, os.WTERMSIG(st)), flush=True)
    else:
        print("EXEC_FAIL %s exit=%d" % (name, os.WEXITSTATUS(st)), flush=True)
    return False


def test_execveat():
    ok = True
    ok &= run_child("execveat_abs", lambda: call_execveat(
        AT_FDCWD, "/bin/echo", ["/bin/echo", "EVAT_ABS_OK"], 0))

    def t_fd():
        fd = os.open("/bin/echo", os.O_RDONLY | os.O_CLOEXEC)
        call_execveat(fd, b"", ["/bin/echo", "EVAT_FD_OK"], AT_EMPTY_PATH)
    ok &= run_child("execveat_empty_fd", t_fd)

    def t_opath():
        fd = os.open("/bin/echo", getattr(os, "O_PATH", 0x200000) | os.O_CLOEXEC)
        call_execveat(fd, b"", ["/bin/echo", "EVAT_OPATH_OK"], AT_EMPTY_PATH)
    ok &= run_child("execveat_empty_opath", t_opath)

    def t_rel():
        os.chdir("/bin")
        call_execveat(AT_FDCWD, "echo", ["/bin/echo", "EVAT_REL_OK"], 0)
    ok &= run_child("execveat_rel_cwd", t_rel)

    def t_dirfd():
        dfd = os.open("/bin", os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
        call_execveat(dfd, "echo", ["/bin/echo", "EVAT_DIRFD_OK"], 0)
    ok &= run_child("execveat_dirfd", t_dirfd)

    link = "/tmp/zd_sv_exec_link"
    try:
        os.unlink(link)
    except FileNotFoundError:
        pass
    os.symlink("/bin/echo", link)
    ok &= run_child("execveat_symlink_follow", lambda: call_execveat(
        AT_FDCWD, link, ["/bin/echo", "EVAT_SYM_OK"], 0))
    ok &= run_child("execveat_symlink_nofollow", lambda: call_execveat(
        AT_FDCWD, link, ["/bin/echo", "SHOULD_NOT_RUN"], AT_SYMLINK_NOFOLLOW),
        expect_errno=errno.ELOOP)
    ok &= run_child("execveat_missing", lambda: call_execveat(
        AT_FDCWD, "/no/such/zd_sv_exec_bin", ["x"], 0),
        expect_errno=errno.ENOENT)
    ok &= run_child("execveat_badfd", lambda: call_execveat(
        9999, b"", ["x"], AT_EMPTY_PATH), expect_errno=errno.EBADF)

    def t_execve_rel():
        os.chdir("/bin")
        os.execv("echo", ["echo", "EVEC_REL_OK"])
    ok &= run_child("execve_relative_path", t_execve_rel)
    try:
        os.unlink(link)
    except FileNotFoundError:
        pass
    return ok


def make_elf(name, etype=2, machine=None, phnum=None, phoff=64,
             phentsize=56, entry=0x400000, phdrs=(), extra=b"", pad_to=0,
             ident_tail=None, phnum_override=None):
    if machine is None:
        m = os.uname().machine
        machine = 183 if m.startswith("aarch64") else 62
    ident = b"\x7fELF\x02\x01\x01" + b"\0" * 9
    if ident_tail is not None:
        ident = ident_tail
    if phnum_override is not None:
        phnum = phnum_override
    if phnum is None:
        phnum = len(phdrs)
    eh = struct.pack("<16sHHIQQQIHHHHHH", ident, etype, machine, 1, entry,
                     phoff, 0, 0, 64, phentsize, phnum, 64, 0, 0)
    body = eh + b"".join(phdrs) + extra
    if pad_to > len(body):
        body += b"\0" * (pad_to - len(body))
    path = "/tmp/zd_sv_bad_" + name
    with open(path, "wb") as f:
        f.write(body)
    os.chmod(path, 0o755)
    return path


def phdr(ptype, flags, off, va, filesz, memsz, align=0x1000, pa=0):
    return struct.pack("<IIQQQQQQ", ptype, flags, off, va, pa,
                       filesz, memsz, align)


def test_malformed_elf():
    PT_LOAD, PT_INTERP, PT_NOTE = 1, 3, 4
    PF_X, PF_W, PF_R = 1, 2, 4
    cases = []
    cases.append(("empty", b"", errno.ENOEXEC))
    cases.append(("bad_magic", b"NOPE" + b"\0" * 124, errno.ENOEXEC))
    cases.append(("truncated_ehdr", b"\x7fELF" + b"\0" * 32, errno.ENOEXEC))

    cases.append(("bad_class", make_elf(
        "bad_class", ident_tail=b"\x7fELF\x01\x01\x01" + b"\0" * 9,
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0, 0x400000, 0x1000, 0x1000)]),
        errno.ENOEXEC))

    cases.append(("bad_machine", make_elf(
        "bad_machine", machine=0,
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0, 0x400000, 0x1000, 0x1000)]),
        errno.ENOEXEC))
    cases.append(("bad_phentsize", make_elf(
        "bad_phentsize", phentsize=32,
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0, 0x400000, 0x1000, 0x1000)]),
        errno.ENOEXEC))
    cases.append(("zero_phnum", make_elf(
        "zero_phnum", phnum_override=0, phdrs=[]), errno.ENOEXEC))
    cases.append(("too_many_phnum", make_elf(
        "too_many_phnum", phnum_override=64,
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0, 0x400000, 0x1000, 0x1000)]),
        errno.ENOEXEC))
    cases.append(("phoff_oob", make_elf(
        "phoff_oob", phoff=0x1000,
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0, 0x400000, 0x1000, 0x1000)]),
        errno.ENOEXEC))
    cases.append(("no_load", make_elf(
        "no_load", phdrs=[phdr(PT_NOTE, 0, 0x100, 0x400000, 1, 1)]),
        errno.ENOEXEC))
    cases.append(("filesz_gt_memsz", make_elf(
        "filesz_gt_memsz",
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0x100, 0x400000, 0x200, 0x100)],
        pad_to=0x300), errno.ENOEXEC))
    cases.append(("offset_oob", make_elf(
        "offset_oob",
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0x10000, 0x400000, 1, 0x1000)],
        pad_to=0x300), errno.ENOEXEC))
    cases.append(("bad_align", make_elf(
        "bad_align",
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0x100, 0x400000, 1, 0x1000,
                    align=3)], pad_to=0x300), errno.ENOEXEC))
    cases.append(("entry_not_exec", make_elf(
        "entry_not_exec",
        phdrs=[phdr(PT_LOAD, PF_R | PF_W, 0, 0x400000, 0x1000, 0x1000)],
        pad_to=0x1000), errno.ENOEXEC))
    cases.append(("phdr_outside_load", make_elf(
        "phdr_outside_load",
        phdrs=[phdr(PT_LOAD, PF_R | PF_X, 0x100, 0x400000, 0x200, 0x1000)],
        entry=0x400100, pad_to=0x400), errno.ENOEXEC))

    def two_phdrs(interp_data, dup=False):
        # 头两个 phdr 只占 0x40 + 2*56；正文留到 0x200 放 interp 字符串。
        if dup:
            phs = [phdr(PT_LOAD, PF_R | PF_X, 0, 0x400000, 0x1000, 0x1000),
                   phdr(PT_INTERP, PF_R, 0x200, 0x400000,
                        len(interp_data), len(interp_data)),
                   phdr(PT_INTERP, PF_R, 0x200, 0x400000,
                        len(interp_data), len(interp_data))]
        else:
            phs = [phdr(PT_LOAD, PF_R | PF_X, 0, 0x400000, 0x1000, 0x1000),
                   phdr(PT_INTERP, PF_R, 0x200, 0x400000,
                        len(interp_data), len(interp_data))]
        extra = b"\0" * (0x200 - (64 + 56 * len(phs)))
        extra += interp_data
        return make_elf("interp_" + str(len(interp_data)) + ("_dup" if dup else ""),
                        phdrs=phs, extra=extra, pad_to=0x1000)

    cases.append(("interp_relative", two_phdrs(b"lib/ld.so\0"), errno.ENOEXEC))
    cases.append(("interp_no_nul", two_phdrs(b"/lib/ld.so!"), errno.ENOEXEC))
    cases.append(("interp_dup", two_phdrs(b"/lib/ld.so\0", dup=True),
                  errno.ENOEXEC))

    span_phdrs = [
        phdr(PT_LOAD, PF_R, 0, 0x300000, 0x200, 0x200),
        phdr(PT_LOAD, PF_R | PF_X, 0x200, 0x400000, 1, 0x80000000),
    ]
    span_path = make_elf("span_too_large", phdrs=span_phdrs,
                         extra=b"\0" * (0x200 - 64 - 2 * 56) + b"\xc3",
                         pad_to=0x300)
    cases.append(("span_too_large", span_path, errno.ENOMEM))

    ok = True
    for name, item, want in cases:
        path = item if isinstance(item, str) else "/tmp/zd_sv_bad_" + name
        if isinstance(item, bytes):
            with open(path, "wb") as f:
                f.write(item)
            os.chmod(path, 0o755)
        def run_bad(p=path):
            os.execv(p, [p])
        if not run_child("malformed_" + name, run_bad, expect_errno=want):
            ok = False
        try:
            os.unlink(path)
        except FileNotFoundError:
            pass
    return ok


def run_child_signal(name, fn, expect_signal):
    pid = os.fork()
    if pid == 0:
        try:
            fn()
        except BaseException as e:
            print("EXEC_CHILD_ERROR %s %r" % (name, e), flush=True)
            os._exit(23)
        os._exit(21)
    _, st = os.waitpid(pid, 0)
    if os.WIFSIGNALED(st) and os.WTERMSIG(st) == expect_signal:
        print("EXEC_OK %s" % name, flush=True)
        return True
    if os.WIFSIGNALED(st):
        print("EXEC_FAIL %s signal=%d want=%d" %
              (name, os.WTERMSIG(st), expect_signal), flush=True)
    else:
        print("EXEC_FAIL %s exit=%d" % (name, os.WEXITSTATUS(st)), flush=True)
    return False


def test_exec_semantics():
    ok = True

    def t_cloexec():
        fd = os.open("/etc/debian_version", os.O_RDONLY | os.O_CLOEXEC)
        code = ("import os,sys\n"
                "try:\n"
                " os.fstat(int(sys.argv[1]))\n"
                "except OSError as e:\n"
                " sys.exit(0 if e.errno==9 else 2)\n"
                "sys.exit(3)\n")
        os.execv("/usr/bin/python3", ["/usr/bin/python3", "-c", code,
                                      str(fd)])
    ok &= run_child("exec_closes_cloexec_fd", t_cloexec)

    def t_sigreset():
        signal.signal(signal.SIGUSR2, lambda s, f: None)
        os.execv("/bin/sh", ["/bin/sh", "-c", "kill -USR2 $$"])
    ok &= run_child_signal("exec_resets_sigaction", t_sigreset,
                           signal.SIGUSR2)

    def t_mask_block():
        signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGUSR2})
        os.execv("/bin/sh", ["/bin/sh", "-c",
                             "kill -USR2 $$; exit 0"])
    ok &= run_child("exec_preserves_sigmask_block", t_mask_block)

    def t_mask_unblock():
        signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGUSR2})
        signal.pthread_sigmask(signal.SIG_UNBLOCK, {signal.SIGUSR2})
        os.execv("/bin/sh", ["/bin/sh", "-c", "kill -USR2 $$"])
    ok &= run_child_signal("exec_sigmask_unblock_persists",
                           t_mask_unblock, signal.SIGUSR2)

    def t_spawn_error():
        try:
            subprocess.run(["/no/such/zd_sv_spawn_missing"],
                           stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, timeout=10)
        except FileNotFoundError:
            os._exit(0)
        except OSError as e:
            os._exit(0 if e.errno == errno.ENOENT else 42)
        os._exit(43)
    ok &= run_child("vfork_spawn_error_reported", t_spawn_error)

    def t_thread_masks():
        barrier = threading.Barrier(2)
        errs = []
        details = []
        # The Android app runtime may start with SIGUSR1/SIGUSR2 masked;
        # clear them in the test process first so each worker starts clean.
        signal.pthread_sigmask(signal.SIG_UNBLOCK,
                               {signal.SIGUSR1, signal.SIGUSR2})
        base = signal.pthread_sigmask(signal.SIG_BLOCK, set())

        def worker(block, other):
            old = signal.pthread_sigmask(signal.SIG_BLOCK, {block})
            barrier.wait(timeout=10)
            cur = signal.pthread_sigmask(signal.SIG_BLOCK, set())
            details.append((threading.get_ident(), int(block), int(other),
                            sorted(int(x) for x in old),
                            sorted(int(x) for x in cur)))
            if block not in cur or other in cur:
                errs.append((block, other, sorted(cur)))
            signal.pthread_sigmask(signal.SIG_UNBLOCK, {block})

        t1 = threading.Thread(target=worker, args=(signal.SIGUSR1, signal.SIGUSR2))
        t2 = threading.Thread(target=worker, args=(signal.SIGUSR2, signal.SIGUSR1))
        t1.start()
        t2.start()
        t1.join(timeout=10)
        t2.join(timeout=10)
        after = signal.pthread_sigmask(signal.SIG_BLOCK, set())
        if signal.SIGUSR1 in after or signal.SIGUSR2 in after or after != base:
            errs.append(("main", sorted(after)))
        if errs:
            print("SIGMASK_DETAILS %r" % (details,), flush=True)
            print("SIGMASK_ERRS %r" % (errs,), flush=True)
        os._exit(0 if not errs else 1)
    ok &= run_child("sigmask_per_thread_independent", t_thread_masks)
    return ok


def test_robust_list_abi():
    head = ctypes.create_string_buffer(24)
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(SYS_set_robust_list),
                     ctypes.c_void_p(ctypes.addressof(head)),
                     ctypes.c_size_t(24))
    e = ctypes.get_errno()
    if r != 0:
        print("ROBUST_LIST_OK_LEN_BAD r=%d errno=%d" % (r, e), flush=True)
        return False
    ok = True
    for bad_len in (0, 16, 32):
        ctypes.set_errno(0)
        r = libc.syscall(ctypes.c_long(SYS_set_robust_list),
                         ctypes.c_void_p(ctypes.addressof(head)),
                         ctypes.c_size_t(bad_len))
        e = ctypes.get_errno()
        if r != -1 or e != errno.EINVAL:
            print("ROBUST_LIST_BAD_LEN r=%d errno=%d len=%d want=EINVAL" %
                  (r, e, bad_len), flush=True)
            ok = False
    if ok:
        print("SET_ROBUST_LIST_ABI_OK", flush=True)
    return ok


def test_exec_at_random_fresh():
    code = ("import ctypes\n"
            "l=ctypes.CDLL(None)\n"
            "l.getauxval.restype=ctypes.c_ulong\n"
            "p=l.getauxval(25)\n"
            "print(ctypes.string_at(p,16).hex())\n")
    got = []
    for i in range(2):
        try:
            r = subprocess.run(["/usr/bin/python3", "-c", code],
                               capture_output=True, text=True, timeout=25)
        except Exception as e:
            print("EXEC_AT_RANDOM_ERROR run=%d %r" % (i, e), flush=True)
            return False
        val = r.stdout.strip()
        if r.returncode != 0 or len(val) != 32:
            print("EXEC_AT_RANDOM_BAD run=%d rc=%d out=%r err=%r" %
                  (i, r.returncode, val, r.stderr[-120:]), flush=True)
            return False
        got.append(val)
    if got[0] == got[1]:
        print("EXEC_AT_RANDOM_NOT_FRESH both=%s" % got[0], flush=True)
        return False
    print("EXEC_AT_RANDOM_FRESH_OK", flush=True)
    return True


def test_exec_mode_check():
    os.makedirs("/tmp", exist_ok=True)
    tag = "/tmp/zd_sv_exec_mode_%d" % os.getpid()
    elf0644 = tag + "_elf_0644"
    elf0755 = tag + "_elf_0755"
    sh0644 = tag + "_sh_0644"
    sh0755 = tag + "_sh_0755"
    ok = True
    try:
        shutil.copyfile("/bin/echo", elf0644)
        shutil.copyfile("/bin/echo", elf0755)
        os.chmod(elf0644, 0o644)
        os.chmod(elf0755, 0o755)
        with open(sh0644, "w") as f:
            f.write("#!/bin/sh\nexec /bin/echo MODE_SCRIPT_OK\n")
        with open(sh0755, "w") as f:
            f.write("#!/bin/sh\nexec /bin/echo MODE_SCRIPT_OK\n")
        os.chmod(sh0644, 0o644)
        os.chmod(sh0755, 0o755)

        ok &= run_child("exec_mode_elf_0644_denied",
                        lambda: os.execv(elf0644, [elf0644, "NO"]),
                        expect_errno=errno.EACCES)
        ok &= run_child("exec_mode_elf_0755_allowed",
                        lambda: os.execv(elf0755, [elf0755, "MODE_ELF_OK"]))
        ok &= run_child("exec_mode_shebang_0644_denied",
                        lambda: os.execv(sh0644, [sh0644]),
                        expect_errno=errno.EACCES)
        ok &= run_child("exec_mode_shebang_0755_allowed",
                        lambda: os.execv(sh0755, [sh0755]))
        ok &= run_child("exec_mode_execveat_path_0644_denied",
                        lambda: call_execveat(
                            AT_FDCWD, elf0644, [elf0644, "NO"], 0),
                        expect_errno=errno.EACCES)
        ok &= run_child("exec_mode_execveat_path_0755_allowed",
                        lambda: call_execveat(
                            AT_FDCWD, elf0755, [elf0755, "MODE_EVAT_OK"], 0))

        def t_empty_denied():
            mfd = os.open(elf0644, os.O_RDONLY | os.O_CLOEXEC)
            call_execveat(mfd, b"", [elf0644, "NO"], AT_EMPTY_PATH)
        ok &= run_child("exec_mode_execveat_empty_fd_0644_denied",
                        t_empty_denied, expect_errno=errno.EACCES)

        def t_empty_opath_denied():
            mfd = os.open(elf0644,
                          getattr(os, "O_PATH", 0x200000) | os.O_CLOEXEC)
            call_execveat(mfd, b"", [elf0644, "NO"], AT_EMPTY_PATH)
        ok &= run_child("exec_mode_execveat_empty_opath_0644_denied",
                        t_empty_opath_denied, expect_errno=errno.EACCES)

        def t_empty_allowed():
            mfd = os.open(elf0755, os.O_RDONLY | os.O_CLOEXEC)
            call_execveat(mfd, b"", [elf0755, "MODE_EMPTY_OK"], AT_EMPTY_PATH)
        ok &= run_child("exec_mode_execveat_empty_fd_0755_allowed",
                        t_empty_allowed)
    finally:
        for p in (elf0644, elf0755, sh0644, sh0755):
            try:
                os.unlink(p)
            except FileNotFoundError:
                pass
    if ok:
        print("EXEC_MODE_CHECK_OK", flush=True)
    else:
        print("EXEC_MODE_CHECK_FAIL", flush=True)
    return ok


def mode_main():
    print("EXEC_REGRESS_START", flush=True)
    ok = True
    ok &= test_execveat()
    ok &= test_malformed_elf()
    ok &= test_exec_semantics()
    ok &= test_robust_list_abi()
    ok &= test_exec_at_random_fresh()
    ok &= test_exec_mode_check()
    print("EXEC_TESTS_FAIL=%d" % (0 if ok else 1), flush=True)
    return 0 if ok else 1


def mode_chain(n):
    root = os.environ.get("ZD_SV_ROOT", "")
    lines = open("/proc/self/maps").read().splitlines()
    rcount = sum(1 for l in lines if root and root in l)
    anon = 0
    memfd_maps = 0
    for l in lines:
        if "/memfd:" in l or "/dev/zero" in l:
            memfd_maps += 1
        parts = l.split(None, 5)
        if len(parts) < 6 or parts[5].startswith("[anon:"):
            anon += 1
    vmsize = 0
    for l in open("/proc/self/status"):
        if l.startswith("VmSize:"):
            vmsize = int(l.split()[1])
            break
    print("EXEC_CHAIN n=%d total_maps=%d rootfs_maps=%d anon_maps=%d "
          "file_maps=%d vmsize_kb=%d" %
          (n, len(lines), rcount, anon, memfd_maps, vmsize), flush=True)
    if n > 0:
        # Keep four 1 MiB private anonymous mappings and one 1 MiB memfd
        # mapping alive across exec in each generation; without reclamation
        # these would accumulate every round.
        mm = ctypes.CDLL(None, use_errno=True).mmap
        mm.restype = ctypes.c_void_p
        mm.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_int,
                       ctypes.c_int, ctypes.c_int, ctypes.c_long]
        leak = []
        for _ in range(4):
            p = mm(None, 1 << 20, 3, 0x22, -1, 0)  # PROT_RW, PRIVATE|ANON
            if not p or p == ctypes.c_void_p(-1).value:
                raise OSError(ctypes.get_errno(), "mmap anonymous")
            ctypes.memset(p, 0x5A, 4096)
            leak.append(p)
        if hasattr(os, "memfd_create"):
            try:
                mfd = os.memfd_create("zd_sv_leak", 0)
                try:
                    os.ftruncate(mfd, 1 << 20)
                    p = mm(None, 1 << 20, 3, 0x02, mfd, 0)  # PROT_RW, PRIVATE
                finally:
                    os.close(mfd)
                if p and p != ctypes.c_void_p(-1).value:
                    ctypes.memset(p, 0x5A, 4096)
                    leak.append(p)
            except OSError as e:
                print("EXEC_CHAIN_MEMFD_SKIP errno=%d" % e.errno, flush=True)
        os.execv("/usr/bin/python3",
                 ["/usr/bin/python3", PY_PATH, "chain", str(n - 1)])
    print("EXEC_CHAIN_DONE", flush=True)
    return 0


def mode_mt():
    stop = [False]

    def spin():
        while not stop[0]:
            pass

    ts = [threading.Thread(target=spin, daemon=True) for _ in range(4)]
    for t in ts:
        t.start()
    time.sleep(0.2)
    print("EXEC_MT_BEFORE=%d" % len(os.listdir("/proc/self/task")), flush=True)
    os.execv("/bin/sh", ["/bin/sh", "-c",
                         "echo EXEC_MT_AFTER=$(ls /proc/self/task | wc -l); "
                         "echo EXEC_MT_DONE"])
    return 1


if __name__ == "__main__":
    op = sys.argv[1] if len(sys.argv) > 1 else "main"
    if op == "main":
        sys.exit(mode_main())
    if op == "chain":
        sys.exit(mode_chain(int(sys.argv[2])))
    if op == "mt":
        sys.exit(mode_mt())
    sys.exit(2)
PY
chmod 644 "$PY"

echo "== execveat / execve"
if ! python3 "$PY" main; then
  echo "EXEC_MATRIX_FAILED" >&2
  exit 1
fi

echo "== signal handler / mask regressions"
if [ ! -x /tmp/zd_sv_sigtest ]; then
  echo "ZD_SV_SIG_REGRESS_MISSING" >&2
  exit 1
fi
if ! /tmp/zd_sv_sigtest; then
  echo "ZD_SV_SIG_REGRESS_FAILED" >&2
  exit 1
fi

echo "== bad guest pointer EFAULT regressions"
if [ ! -x /tmp/zd_sv_userptr_test ]; then
  echo "ZD_SV_USERPTR_REGRESS_MISSING" >&2
  exit 1
fi
if ! /tmp/zd_sv_userptr_test; then
  echo "ZD_SV_USERPTR_REGRESS_FAILED" >&2
  exit 1
fi

echo "== review4 P1/P2 regressions"
if [ ! -x /tmp/zd_sv_review4_test ]; then
  echo "ZD_SV_REVIEW4_REGRESS_MISSING" >&2
  exit 1
fi
if ! /tmp/zd_sv_review4_test; then
  echo "ZD_SV_REVIEW4_REGRESS_FAILED" >&2
  exit 1
fi

echo "== review5 P1/P2 regressions"
if [ ! -x /tmp/zd_sv_review5_test ]; then
  echo "ZD_SV_REVIEW5_REGRESS_MISSING" >&2
  exit 1
fi
if ! /tmp/zd_sv_review5_test; then
  echo "ZD_SV_REVIEW5_REGRESS_FAILED" >&2
  exit 1
fi

echo "== review6 P1/P2 regressions"
if [ ! -x /tmp/zd_sv_review6_test ]; then
  echo "ZD_SV_REVIEW6_REGRESS_MISSING" >&2
  exit 1
fi
if ! /tmp/zd_sv_review6_test; then
  echo "ZD_SV_REVIEW6_REGRESS_FAILED" >&2
  exit 1
fi

echo "== shebang script exec"
printf '#!/bin/sh\nexec /bin/echo EXEC_SCRIPT_OK\n' > /tmp/zd_sv_exec_script.sh
chmod 755 /tmp/zd_sv_exec_script.sh
out=$(/tmp/zd_sv_exec_script.sh)
[ "$out" = "EXEC_SCRIPT_OK" ]
echo "EXEC_SHEBANG_OK"

echo "== bash exec builtin"
out=$(/bin/bash --noprofile --norc -c 'exec /bin/echo EXEC_BUILTIN_OK')
[ "$out" = "EXEC_BUILTIN_OK" ]
echo "EXEC_BUILTIN_OK"

echo "== repeated self-exec (ET_EXEC python)"
out=$(python3 "$PY" chain 8)
printf '%s\n' "$out"
printf '%s\n' "$out" | grep -q '^EXEC_CHAIN_DONE$'
uniq_count=$(printf '%s\n' "$out" | awk -F'rootfs_maps=' '/rootfs_maps=/{split($2,a," "); print a[1]}' | sort -u | wc -l)
[ "$uniq_count" -eq 1 ]
for field in total_maps anon_maps; do
  vals=$(printf '%s\n' "$out" | awk -F"${field}=" -v f="$field" '$0 ~ (f "="){split($2,a," "); print a[1]}')
  min=$(printf '%s\n' "$vals" | sort -n | head -1)
  max=$(printf '%s\n' "$vals" | sort -n | tail -1)
  spread=$((max - min))
  echo "EXEC_CHAIN_${field}_SPREAD=$spread"
  [ "$spread" -le 4 ]
done
vmvals=$(printf '%s\n' "$out" | awk -F'vmsize_kb=' '/vmsize_kb=/{split($2,a," "); print a[1]}')
vmmin=$(printf '%s\n' "$vmvals" | sort -n | head -1)
vmmax=$(printf '%s\n' "$vmvals" | sort -n | tail -1)
vmspread=$((vmmax - vmmin))
echo "EXEC_CHAIN_vmsize_kb_SPREAD=$vmspread"
[ "$vmspread" -le 12288 ]
fvals=$(printf '%s\n' "$out" | awk -F'file_maps=' '/file_maps=/{split($2,a," "); print a[1]}')
fmax=$(printf '%s\n' "$fvals" | sort -n | tail -1)
echo "EXEC_CHAIN_file_maps_MAX=$fmax"
[ "$fmax" -le 1 ]
echo "EXEC_CHAIN_MAPS_STABLE=1"

echo "== repeated self-exec (PIE bash)"
cat > /tmp/zd_sv_bash_chain.sh <<'SH'
#!/bin/bash
n="$1"
m=0
while IFS= read -r _; do m=$((m + 1)); done < /proc/self/maps
echo "BASH_CHAIN n=$n maps=$m"
if [ "$n" -gt 0 ]; then
  exec /bin/bash /tmp/zd_sv_bash_chain.sh $((n - 1))
fi
echo BASH_CHAIN_DONE
SH
chmod 755 /tmp/zd_sv_bash_chain.sh
out=$(/bin/bash /tmp/zd_sv_bash_chain.sh 8)
printf '%s\n' "$out" | tail -2
printf '%s\n' "$out" | grep -q '^BASH_CHAIN_DONE$'
bvals=$(printf '%s\n' "$out" | awk -F'maps=' '/^BASH_CHAIN /{print $2}')
bmin=$(printf '%s\n' "$bvals" | sort -n | head -1)
bmax=$(printf '%s\n' "$bvals" | sort -n | tail -1)
bspread=$((bmax - bmin))
echo "BASH_CHAIN_MAPS_SPREAD=$bspread"
[ "$bspread" -le 4 ]
echo "BASH_CHAIN_MAPS_STABLE=1"

echo "== multi-thread exec cleanup"
out=$(python3 "$PY" mt)
printf '%s\n' "$out"
printf '%s\n' "$out" | grep -q '^EXEC_MT_AFTER=1$'
printf '%s\n' "$out" | grep -q '^EXEC_MT_DONE$'

rm -f "$PY" /tmp/zd_sv_exec_script.sh /tmp/zd_sv_bash_chain.sh \
      /tmp/zd_sv_exec_link /tmp/zd_sv_bad_* \
      /tmp/zr4_* /tmp/zd_sv_review4_test /tmp/zd_sv_review5_test \
      /tmp/zd_sv_review6_test \
      /tmp/zd_r5_lockfifo /tmp/zd_r5_srv.sock /tmp/zd_r5_cli*.sock \
      "/tmp/zd_r5_del (deleted)" \
      /tmp/zd_r6_*
echo ZD_SV_EXEC_SMOKE_OK