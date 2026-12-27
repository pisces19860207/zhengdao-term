#!/bin/bash
# 证道终端第一方原型 · zd_sv 非交互/非 PTY 并发 smoke
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 覆盖：多线程并发路径翻译（open/stat/read/rename/unlink/symlink/readlink）+
#       多线程并发 fork/exec 子进程 + shell 并行作业。非法信号、无 PTY。
set -euo pipefail

echo "== shell parallel jobs"
rm -rf /tmp/zd_sv_mt_shell
mkdir -p /tmp/zd_sv_mt_shell
pids=""
for i in 1 2 3 4 5 6 7 8; do
  (
    d="/tmp/zd_sv_mt_shell/j$i"
    mkdir -p "$d/sub"
    k=1
    while [ "$k" -le 20 ]; do
      printf '%s-%s\n' "$i" "$k" > "$d/sub/f$k"
      [ "$(cat "$d/sub/f$k")" = "$i-$k" ]
      k=$((k + 1))
    done
    rm -rf "$d"
    /bin/echo "SHELL_JOB_OK $i"
  ) &
  pids="$pids $!"
done
fail=0
for p in $pids; do
  wait "$p" || fail=1
done
[ "$fail" -eq 0 ]
rm -rf /tmp/zd_sv_mt_shell

echo "== python threads + concurrent exec"
if command -v python3 >/dev/null 2>&1; then
python3 - <<'PY'
import concurrent.futures
import os
import shutil
import subprocess
import time

root = "/tmp/zd_sv_mt_py"
shutil.rmtree(root, ignore_errors=True)
os.makedirs(root, exist_ok=True)

def worker(tid):
    d = os.path.join(root, "t%d" % tid)
    os.makedirs(d, exist_ok=True)
    for i in range(60):
        p = os.path.join(d, "f%d" % i)
        body = "t%d-%d\n" % (tid, i)
        with open(p, "w") as f:
            f.write(body)
        st = os.stat(p)
        assert st.st_size == len(body)
        with open(p) as f:
            assert f.read().strip() == "t%d-%d" % (tid, i)
        lp = os.path.join(d, "l%d" % i)
        try:
            os.unlink(lp)
        except FileNotFoundError:
            pass
        os.symlink("f%d" % i, lp)
        assert os.readlink(lp) == "f%d" % i
        rp = os.path.join(d, "r%d" % i)
        os.rename(p, rp)
        os.unlink(lp)
        os.unlink(rp)
    # 保留普通 fork+execv 路径，覆盖非 posix_spawn 的进程创建路径。
    for i in range(12):
        want = "MT_EXEC_OK_%d_%d" % (tid, i)
        pid = os.fork()
        if pid == 0:
            fd = os.open("/dev/null", os.O_WRONLY)
            os.dup2(fd, 1)
            os.close(fd)
            os.execv("/bin/echo", ["/bin/echo", want])
            os._exit(127)
        _, status = os.waitpid(pid, 0)
        assert os.WIFEXITED(status) and os.WEXITSTATUS(status) == 0, status
    return tid

with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
    done = list(ex.map(worker, range(8)))
assert sorted(done) == list(range(8))

# posix_spawn/vfork 路径：默认 subprocess（含 closefrom/管道）、Popen 不阻塞父进程、
# exec 失败错误码回传。
r = subprocess.run(["/bin/echo", "MT_SPAWN_OK"], capture_output=True, text=True, timeout=10)
assert r.returncode == 0 and r.stdout.strip() == "MT_SPAWN_OK", r
t0 = time.time()
p = subprocess.Popen(["/bin/sleep", "1"])
t1 = time.time()
assert t1 - t0 < 0.5, ("Popen blocked on vfork child", t1 - t0)
assert p.wait() == 0
try:
    subprocess.run(["/nonexistent/zd_no_such_cmd"], capture_output=True, timeout=10)
    raise AssertionError("missing command did not raise")
except FileNotFoundError:
    pass
print("MT_SPAWN_OK threads=8")

shutil.rmtree(root, ignore_errors=True)
print("MT_PY_OK threads=8")
PY
else
  echo "MT_PY_SKIP no python3"
fi

echo ZD_SV_MT_SMOKE_OK