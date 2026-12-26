#!/usr/bin/env bash
# 独立开发声明：本脚本为本项目原创。
#
# PRoot 真实行为集成测试（仅 aarch64 Linux；不依赖 Android 真机）。
# 覆盖：用户态 ELF loader（静态 busybox + 动态 host ELF）、execve 重写、
# fork/vfork/clone 与管道、openat/stat/rename/unlink、guest 软/硬链接、
# 相对路径与 cwd、shebang、-0 伪 root、-b 绑定挂载。
#
# 用法：在 aarch64 Linux 上执行
#   sudo apt-get install -y busybox-static gcc libc6-dev
#   bash tools/proot-integration-test.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

fail() {
  echo "::error::$1" >&2
  echo "FAIL: $1" >&2
  exit 1
}

BUSYBOX=""
for p in /bin/busybox /usr/bin/busybox; do
  if [ -x "$p" ]; then BUSYBOX="$p"; break; fi
done
[ -n "$BUSYBOX" ] || fail "缺少 busybox-static（请先 apt-get install -y busybox-static）"

echo "[1/7] 运行 aarch64 单元测试（页边界内存读取）并构建原生 zd_proot ..."
(cd rust/proot && cargo test --lib --locked && cargo build --release --locked)
PROOT="$ROOT/rust/proot/target/release/zd_proot"
[ -x "$PROOT" ] || fail "未生成 $PROOT"

WORK="$(mktemp -d /tmp/zd-proot-it.XXXXXX)"
ROOTFS="$WORK/rootfs"
HOST_BIND="$WORK/bind"
SHM_DIR=""
cleanup() {
  rm -rf "$WORK"
  if [ -n "${SHM_DIR:-}" ]; then rm -rf "$SHM_DIR"; fi
}
trap cleanup EXIT

mkdir -p "$ROOTFS/bin" "$ROOTFS/data" "$ROOTFS/work/sub" "$ROOTFS/tmp" "$ROOTFS/etc" \
         "$ROOTFS/run/zd-proc" "$HOST_BIND/inotify"
# 与 App 的 GuestIdentity / prepare_binds 保持同形：hostname、/proc 视图与合成 meminfo。
printf 'zhengdao\n' > "$ROOTFS/run/zd-proc/hostname"
printf 'zhengdao\n' > "$ROOTFS/etc/hostname"
cat > "$ROOTFS/run/zd-proc/meminfo" <<'MEM'
MemTotal:         786432 kB
MemFree:          393216 kB
MemAvailable:     589824 kB
SwapTotal:             0 kB
SwapFree:              0 kB
MEM
chmod 0444 "$ROOTFS/run/zd-proc/hostname" "$ROOTFS/run/zd-proc/meminfo"
cp "$BUSYBOX" "$ROOTFS/bin/busybox"
chmod 0755 "$ROOTFS/bin/busybox"
for app in sh cat echo mkdir mv rm test ln readlink stat id ls printf pwd touch \
           head wc env true false sed grep sleep seq find chmod awk uname; do
  ln -s busybox "$ROOTFS/bin/$app"
done
cp "$ROOT/rust/core/assets/zdcap.sh" "$ROOTFS/bin/zdcap"
chmod 0755 "$ROOTFS/bin/zdcap"

printf 'alpha\n' > "$ROOTFS/data/target.txt"
ln -s /data/target.txt "$ROOTFS/link.txt"
ln -s ../data/target.txt "$ROOTFS/work/rel-link.txt"
printf 'rel-content\n' > "$ROOTFS/work/rel.txt"
printf 'sub-content\n' > "$ROOTFS/work/sub/deep.txt"

cat > "$ROOTFS/bin/hello-script" <<'SH'
#!/bin/busybox sh
echo shebang-ok
SH
chmod 0755 "$ROOTFS/bin/hello-script"

printf 'bind-ok\n' > "$HOST_BIND/bound.txt"

# P0 第 8 项回归树：多级目录 + 软链，供递归 find/grep 压测（根/绑定均经软链别名传入）。
mkdir -p "$ROOTFS/tree/a/b/c" "$HOST_BIND/tree/x/y/z"
for i in 1 2 3 4 5 6; do
  printf 'ZDNEEDLE root %s\n' "$i" > "$ROOTFS/tree/a/f$i.txt"
  printf 'ZDNEEDLE bind %s\n' "$i" > "$HOST_BIND/tree/x/y/f$i.txt"
done
ln -s ../a/f1.txt "$ROOTFS/tree/link-rel.txt"
ln -s f2.txt "$HOST_BIND/tree/x/link-rel.txt"
cat > "$ROOTFS/bin/zd-findgrep-stress.sh" <<'SH'
#!/bin/busybox sh
i=0
while [ "$i" -lt 15 ]; do
  /bin/busybox find /tree -type f > /dev/null || exit 11
  /bin/busybox find /mnt/tree -type f > /dev/null || exit 12
  /bin/busybox grep -R -q ZDNEEDLE /tree || exit 13
  /bin/busybox grep -R -q ZDNEEDLE /mnt/tree || exit 14
  i=$((i + 1))
done
echo find-grep-stress-ok
SH
chmod 0755 "$ROOTFS/bin/zd-findgrep-stress.sh"

# 动态 ELF 测试：把宿主 /bin/echo（动态 ELF）及其 ldd 依赖拷进 rootfs。
# 特意放到 /opt/zd-dyn-echo，避免占用 /bin/echo 这个指向 busybox 的 applet 软链。
DYN_ECHO="/opt/zd-dyn-echo"
copy_host_file_to_rootfs() {
  local src="$1"
  local rel="${2:-$1}"
  local dst="$ROOTFS$rel"
  rm -f "$dst"
  mkdir -p "$(dirname "$dst")"
  cp -pL "$src" "$dst"
}
install_dynamic_fixture() {
  local src="$1"
  local guest="$2"
  copy_host_file_to_rootfs "$src" "$guest"
  ldd "$src" | while read -r line; do
    case "$line" in
      *"=> /"*) lib="$(printf '%s\n' "$line" | awk '{print $3}')" ;;
      /*) lib="$(printf '%s\n' "$line" | awk '{print $1}')" ;;
      *) continue ;;
    esac
    [ -e "$lib" ] && copy_host_file_to_rootfs "$lib"
  done
}
if [ -x /bin/echo ] && command -v ldd >/dev/null 2>&1; then
  copy_host_file_to_rootfs /bin/echo "$DYN_ECHO"
  ldd /bin/echo | while read -r line; do
    case "$line" in
      *"=> /"*) lib="$(printf '%s\n' "$line" | awk '{print $3}')" ;;
      /*) lib="$(printf '%s\n' "$line" | awk '{print $1}')" ;;
      *) continue ;;
    esac
    [ -e "$lib" ] && copy_host_file_to_rootfs "$lib"
  done
  DYNAMIC_OK=1
else
  DYNAMIC_OK=0
fi
{
  echo "BUSYBOX=$BUSYBOX"
  ls -l "$ROOTFS/bin/cat" "$ROOTFS/bin/busybox" 2>&1
  readelf -l "$ROOTFS/bin/busybox" 2>&1 | grep -E 'INTERP|Type' | head -n 3 || true
} > "$WORK/fixture_info" 2>&1

run_guest() {
  # 与 App 的 ProotLaunchRules 默认参数保持一致：/dev /proc /sys 以 identity bind 透传宿主；
  # 再叠加 GuestIdentity 的精确文件 bind（更长前缀覆盖 /proc）与同一 ZD_GUEST_HOSTNAME。
  # 没有 /dev 绑定时，非交互 shell 给后台任务重定向 stdin 到 /dev/null 会因 rootfs 夹具缺设备节点而失败。
  env ZD_GUEST_HOSTNAME="${ZD_GUEST_HOSTNAME:-zhengdao}" PATH=/bin \
    "$PROOT" -r "$ROOTFS" -b /dev -b /proc -b /sys \
    -b "$ROOTFS/run/zd-proc/meminfo:/proc/meminfo" \
    -b "$ROOTFS/run/zd-proc/hostname:/proc/sys/kernel/hostname" \
    -b "$HOST_BIND/inotify:/mnt/inotify-a" \
    -b "$HOST_BIND/inotify:/mnt/inotify-b" "$@"
}

expect_guest() {
  local expected="$1"; shift
  local out errfile="$WORK/last_err"
  if ! out="$(run_guest "$@" 2>"$errfile")"; then
    fail "命令退出非零：$* [stderr=$(tr '\n' '|' < "$errfile" 2>/dev/null)] [fixture=$(tr '\n' '|' < "$WORK/fixture_info" 2>/dev/null)]"
  fi
  [ "$out" = "$expected" ] || fail "输出不符（期望 [$expected]，实际 [$(printf '%s' "$out" | tr '\n' '|')]）：$*"
}

echo "[2/7] 静态 ELF loader / 路径翻译 / shell / shebang ..."
expect_guest "hello-proot" -w / /bin/busybox sh -c 'echo hello-proot'
expect_guest "alpha" -w / /bin/busybox sh -c 'cat /data/target.txt'
expect_guest "rel-content" -w /work /bin/busybox cat ./rel.txt
expect_guest "rel-content" -w / /bin/busybox sh -c 'cd /work/sub && cat ../rel.txt'
expect_guest "sub-content" -w /work /bin/busybox cat sub/deep.txt
expect_guest "alpha" -w / /bin/busybox cat /link.txt
expect_guest "alpha" -w / /bin/busybox cat /work/rel-link.txt
expect_guest "/data/target.txt" -w / /bin/busybox readlink /link.txt
expect_guest "shebang-ok" -w / /bin/hello-script
expect_guest "alpha" -w / /bin/busybox sh -c 'exec /bin/cat /data/target.txt'

echo "[3/7] fork/exec、文件操作、软/硬链接、伪 root、绑定挂载 ..."
expect_guest "write-ok" -w / /bin/busybox sh -c \
  'mkdir -p /tmp/t && echo write-ok > /tmp/t/a && mv /tmp/t/a /tmp/t/b && cat /tmp/t/b && rm /tmp/t/b && test ! -e /tmp/t/b'
[ ! -e "$ROOTFS/tmp/t/b" ] || fail "guest 删除文件没有反映到 rootfs 宿主目录"

out="$(run_guest -w / /bin/busybox sh -c 'echo pipe-ok | cat; (echo bg-ok) & wait')" \
  || fail "管道/后台 fork 测试失败"
printf '%s\n' "$out" | grep -qx 'pipe-ok' || fail "管道输出缺少 pipe-ok（实际：$out）"
printf '%s\n' "$out" | grep -qx 'bg-ok' || fail "后台子进程输出缺少 bg-ok（实际：$out）"

run_guest -w / /bin/busybox sh -c \
  'ln /data/target.txt /tmp/hard && ln -s /data/target.txt /tmp/soft' \
  || fail "guest 创建硬/软链接失败"
expect_guest "alpha" -w / /bin/busybox cat /tmp/hard
expect_guest "alpha" -w / /bin/busybox cat /tmp/soft
expect_guest "/data/target.txt" -w / /bin/busybox readlink /tmp/soft
[ -f "$ROOTFS/tmp/hard" ] || fail "guest 硬链接未落在 rootfs 内"
[ -L "$ROOTFS/tmp/soft" ] || fail "guest 软链接未落在 rootfs 内"

expect_guest "6" -w / /bin/busybox stat -c '%s' /data/target.txt

expect_guest "0" -0 -w / /bin/busybox id -u
expect_guest "$(id -u)" -w / /bin/busybox id -u

expect_guest "bind-ok" -w / -b "$HOST_BIND:/mnt" /bin/busybox cat /mnt/bound.txt
expect_guest "guest-write" -w / -b "$HOST_BIND:/mnt" /bin/busybox sh -c \
  'echo guest-write > /mnt/out.txt && cat /mnt/out.txt'
grep -qx 'guest-write' "$HOST_BIND/out.txt" || fail "guest 写绑定目录没有落到宿主 $HOST_BIND/out.txt"

if run_guest -w / /bin/does-not-exist >/dev/null 2>&1; then
  fail "不存在的 guest 可执行文件应失败"
fi

if [ "$DYNAMIC_OK" = "1" ]; then
  echo "[4/7] 动态 ELF + 解释器（PT_INTERP）..."
  expect_guest "dyn-ok" -w / "$DYN_ECHO" dyn-ok
  expect_guest "dyn-nested" -w / /bin/busybox sh -c "exec $DYN_ECHO dyn-nested"
else
  echo "[4/7] 跳过动态 ELF 测试（缺少 /bin/echo 或 ldd）"
fi

echo "[5/7] dirfd 相对 syscall（openat/fstatat/readlinkat）+ 软链根路径 bind ..."
# 回归 P0 第 8 项（递归 find/grep EXDEV）：dirfd 反查依赖 /proc/<tid>/fd readlink
# 与 rootfs/bind 宿主路径前缀一致。binds 经软链路径传入时（如 Android 的 /data/data），
# 必须先规范化宿主路径，否则 fd 相对 syscall 全被误判越界。
CC_BIN="$(command -v cc || command -v gcc || true)"
[ -n "$CC_BIN" ] || fail "缺少 C 编译器（请先 apt-get install -y gcc libc6-dev）"
cat > "$WORK/zd-dirfd.c" <<'C'
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

int main(int argc, char **argv) {
  if (argc < 2) return 64;
  if (strcmp(argv[1], "--peer") == 0) {
    int sv[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) != 0) { perror("socketpair"); return 10; }
    struct ucred cr;
    socklen_t len = sizeof(cr);
    memset(&cr, 0xff, sizeof(cr));
    if (getsockopt(sv[0], SOL_SOCKET, SO_PEERCRED, &cr, &len) != 0) { perror("getsockopt"); return 11; }
    printf("peer_uid_gid=%u:%u\n", (unsigned)cr.uid, (unsigned)cr.gid);
    return 0;
  }
  int dfd = open(argv[1], O_RDONLY | O_DIRECTORY | O_CLOEXEC);
  if (dfd < 0) { perror("open dir"); return 1; }
  struct stat st;
  if (fstatat(dfd, "child.txt", &st, 0) != 0) { perror("fstatat"); return 2; }
  int fd = openat(dfd, "child.txt", O_RDONLY | O_CLOEXEC);
  if (fd < 0) { perror("openat"); return 3; }
  char buf[64] = {0};
  ssize_t n = read(fd, buf, sizeof(buf) - 1);
  close(fd);
  if (n <= 0) { perror("read"); return 4; }
  while (n > 0 && (buf[n - 1] == '\n' || buf[n - 1] == '\r')) buf[--n] = 0;
  char link[128] = {0};
  ssize_t ln = readlinkat(dfd, "link.txt", link, sizeof(link) - 1);
  if (ln <= 0) { perror("readlinkat"); return 5; }
  printf("size=%lld data=%.*s link=%s\n", (long long)st.st_size, (int)n, buf, link);
  return 0;
}
C
"$CC_BIN" -O2 -o "$WORK/zd-dirfd" "$WORK/zd-dirfd.c"
DIRFD_EXE="/opt/zd-dirfd"
copy_host_file_to_rootfs "$WORK/zd-dirfd" "$DIRFD_EXE"
if command -v ldd >/dev/null 2>&1; then
  ldd "$WORK/zd-dirfd" | while read -r line; do
    case "$line" in
      *"=> /"*) lib="$(printf '%s\n' "$line" | awk '{print $3}')" ;;
      /*) lib="$(printf '%s\n' "$line" | awk '{print $1}')" ;;
      *) continue ;;
    esac
    [ -e "$lib" ] && copy_host_file_to_rootfs "$lib"
  done
fi
mkdir -p "$ROOTFS/dirfd" "$WORK/realhome"
printf 'alpha\n' > "$ROOTFS/dirfd/child.txt"
ln -s /data/target.txt "$ROOTFS/dirfd/link.txt"
printf 'alpha\n' > "$WORK/realhome/child.txt"
ln -s /data/target.txt "$WORK/realhome/link.txt"
ln -s realhome "$WORK/home-alias"
expect_guest "size=6 data=alpha link=/data/target.txt" -w / "$DIRFD_EXE" /dirfd
# 软链路径作为 bind 宿主路径：规范化后仍须与 readlink 返回的规范路径对上。
expect_guest "size=6 data=alpha link=/data/target.txt" -w / -b "$WORK/home-alias:/root" "$DIRFD_EXE" /root
# 伪 root 下 SO_PEERCRED 改写：uid/gid 必须呈现为 0（真实 pid 保留不校验）。
expect_guest "peer_uid_gid=0:0" -0 -w / "$DIRFD_EXE" --peer

echo "[5b/7] guest 身份 / proc 视图 / zdcap 能力探针 ..."
CAP_OUT="$(run_guest -0 -w / /bin/zdcap 2>"$WORK/cap_err")" \
  || fail "zdcap 执行失败：[$(tr '\n' '|' < "$WORK/cap_err")]"
printf '%s\n' "$CAP_OUT" | grep -qx 'hostname=zhengdao' \
  || fail "zdcap hostname 不符：$CAP_OUT"
printf '%s\n' "$CAP_OUT" | grep -qx 'proc_hostname=zhengdao' \
  || fail "zdcap proc_hostname 不符：$CAP_OUT"
printf '%s\n' "$CAP_OUT" | grep -qx 'proc_mem_total_kb=786432' \
  || fail "zdcap meminfo 预算不符：$CAP_OUT"

echo "[6/7] aarch64 ptrace 行为夹具：SIGSYS 复位 / clone 线程 / syscall 矩阵 / link2symlink 回退 ..."
# P0 第 9 项 + P5 第 29/31① 项：所有夹具均直接运行在 ARM64 Linux runner 的 proot 下。
"$CC_BIN" -O2 -Wall -Wextra -o "$WORK/zd-seccomp" "$ROOT/tools/proot-fixtures/seccomp_reset.c"
install_dynamic_fixture "$WORK/zd-seccomp" /opt/zd-seccomp
if ! SEC_OUT="$(run_guest -w / /opt/zd-seccomp 2>"$WORK/seccomp_err")"; then
  fail "SIGSYS 模拟复位夹具失败：[$(tr '\n' '|' < "$WORK/seccomp_err")]"
fi
for token in set_robust_list_sigsys_reset sigsys_other_enosys_reset; do
  printf '%s\n' "$SEC_OUT" | grep -qx "OK $token" || fail "SIGSYS 夹具缺少 OK $token（实际：$SEC_OUT）"
done

"$CC_BIN" -O2 -Wall -Wextra -pthread -o "$WORK/zd-thread" "$ROOT/tools/proot-fixtures/thread_clone.c"
install_dynamic_fixture "$WORK/zd-thread" /opt/zd-thread
if ! THR_OUT="$(run_guest -w / /opt/zd-thread 2>"$WORK/thread_err")"; then
  fail "fork/clone 线程夹具失败：[$(tr '\n' '|' < "$WORK/thread_err")]"
fi
for token in fork_clone pthread_clone_threads; do
  printf '%s\n' "$THR_OUT" | grep -qx "OK $token" || fail "fork/clone 夹具缺少 OK $token（实际：$THR_OUT）"
done

"$CC_BIN" -O2 -Wall -Wextra -o "$WORK/zd-matrix" "$ROOT/tools/proot-fixtures/syscall_matrix.c"
install_dynamic_fixture "$WORK/zd-matrix" /opt/zd-matrix
if ! MATRIX_OUT="$(run_guest -0 -w / /opt/zd-matrix 2>"$WORK/matrix_err")"; then
  fail "syscall 矩阵夹具失败：[$(tr '\n' '|' < "$WORK/matrix_err")]"
fi
printf '%s\n' "$MATRIX_OUT" | grep -qx 'MATRIX-DONE' || fail "syscall 矩阵夹具未跑到 MATRIX-DONE"
for name in getuid geteuid getgid getegid getresuid getresgid \
  setuid setgid setreuid setregid setresuid setresgid setgroups capset chroot \
  getsockopt_so_peercred mkdirat mknodat openat openat_o_path openat2 faccessat faccessat2 \
  fchmodat fchmodat2 utimensat truncate statfs fchown fchownat fstat newfstatat \
  statx symlinkat readlinkat linkat renameat renameat2 unlinkat \
  setxattr getxattr listxattr removexattr lsetxattr lgetxattr llistxattr lremovexattr \
  inotify_add_watch inotify_alias_name chdir getcwd fchdir bind connect execveat clone3 \
  uname_nodename sethostname proc_meminfo; do
  printf '%s\n' "$MATRIX_OUT" | grep -qx "OK $name" || fail "syscall 矩阵缺少通过标记 OK $name"
done

# 初始栈 argv 布局回归：内核按 argv[0]..argv[argc-1] 地址递增且连续排列；
# libuv 的 uv_setup_args() 用 last_argv_end - argv[0] 算 process.title 容量，
# 旧 loader 逆序布局会让 Node 设置 process.title（npm/npx 启动必经）时 memset 写穿崩溃。
cat > "$WORK/zd-argv-layout.c" <<'C'
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
  if (argc < 3) return 64;
  size_t total = 0;
  for (int i = 0; i < argc; i++) {
    if (i > 0) {
      if (argv[i] <= argv[i - 1] || argv[i] != argv[i - 1] + strlen(argv[i - 1]) + 1) {
        puts("BAD argv order or contiguity");
        return 1;
      }
    }
    total += strlen(argv[i]) + 1;
  }
  char *first = argv[0];
  char *last = argv[argc - 1];
  size_t cap = (size_t)(last + strlen(last) + 1 - first);
  if (cap != total) {
    printf("BAD argv cap=%zu total=%zu\n", cap, total);
    return 2;
  }
  /* 模拟 libuv uv_set_process_title()：memcpy + memset(cap)，不得越过 argv 区 */
  memset(first, 'x', cap);
  memset(first, '\0', cap);
  memcpy(first, "npm", 3);
  if (argv[argc - 1] != last) return 3;
  printf("OK argv_layout %s\n", first);
  return 0;
}
C
"$CC_BIN" -O2 -Wall -Wextra -o "$WORK/zd-argv-layout" "$WORK/zd-argv-layout.c"
install_dynamic_fixture "$WORK/zd-argv-layout" /opt/zd-argv-layout
expect_guest "OK argv_layout npm" -w / /opt/zd-argv-layout alpha beta

# P5 第 29/31①：--link2symlink 下同文件系统保持内核硬链接语义；
# 跨文件系统 linkat 返回 EXDEV 时回退为普通文件独立复制（非软链），且不覆盖已存在目标。
[ -d /dev/shm ] && [ -w /dev/shm ] || fail "缺少可写 /dev/shm（需要独立 tmpfs 触发 linkat EXDEV 回退）"
SHM_DIR="$(mktemp -d /dev/shm/zd-proot-shm.XXXXXX)"
[ "$(stat -c %d "$WORK")" != "$(stat -c %d "$SHM_DIR")" ] \
  || fail "rootfs 与 /dev/shm 位于同一文件系统，无法触发 EXDEV 回退夹具"
run_link2symlink_guest() {
  "$PROOT" --link2symlink -r "$ROOTFS" -b /dev -b /proc -b /sys -b "$SHM_DIR:/shm" "$@"
}
if ! SAME_OUT="$(run_link2symlink_guest -w / /bin/busybox sh -c \
  'ln /data/target.txt /tmp/link2same && cat /tmp/link2same' 2>"$WORK/link2same_err")"; then
  fail "link2symlink 同文件系统硬链接失败：[$(tr '\n' '|' < "$WORK/link2same_err")]"
fi
[ "$SAME_OUT" = "alpha" ] || fail "link2symlink 同文件系统硬链接内容异常：$SAME_OUT"
[ "$(stat -c %i "$ROOTFS/data/target.txt")" = "$(stat -c %i "$ROOTFS/tmp/link2same")" ] \
  || fail "link2symlink 不应把同文件系统硬链接退化为复制"
if ! LINKFB_OUT="$(run_link2symlink_guest -w / /bin/busybox sh -c \
  'set -e; mkdir -p /tmp/linkfb; printf "fallback-payload\n" > /tmp/linkfb/src; chmod 600 /tmp/linkfb/src; ln /tmp/linkfb/src /shm/copied; rm /tmp/linkfb/src; test -f /shm/copied; test ! -L /shm/copied; cat /shm/copied' \
  2>"$WORK/linkfb_err")"; then
  fail "link2symlink 跨文件系统回退失败：[$(tr '\n' '|' < "$WORK/linkfb_err")]"
fi
[ "$LINKFB_OUT" = "fallback-payload" ] || fail "link2symlink 回退内容异常：$LINKFB_OUT"
[ -f "$SHM_DIR/copied" ] && [ ! -L "$SHM_DIR/copied" ] || fail "回退产物不是宿主上的普通文件"
[ "$(stat -c %a "$SHM_DIR/copied")" = "600" ] || fail "回退产物权限不是 600：$(stat -c %a "$SHM_DIR/copied")"
if run_link2symlink_guest -w / /bin/busybox ln /data/target.txt /shm/copied >/dev/null 2>&1; then
  fail "link2symlink 回退覆盖了已存在的目标文件"
fi
grep -qx 'fallback-payload' "$SHM_DIR/copied" || fail "已存在目标内容被 link2symlink 回退破坏"

echo "[7/7] P0 第 8 项显式回归：软链 rootfs/bind 路径下递归 find/grep 反复跑（禁止 EXDEV）..."
ln -s "$ROOTFS" "$WORK/rootfs-alias"
ln -s "$HOST_BIND" "$WORK/bind-alias"
if ! STRESS_OUT="$("$PROOT" -r "$WORK/rootfs-alias" -b /dev -b /proc -b /sys \
  -b "$WORK/bind-alias:/mnt" -w / /bin/zd-findgrep-stress.sh 2>"$WORK/stress_err")"; then
  fail "递归 find/grep 压测失败：[$(tr '\n' '|' < "$WORK/stress_err")]"
fi
[ "$STRESS_OUT" = "find-grep-stress-ok" ] || fail "递归 find/grep 压测输出异常：$STRESS_OUT"
if grep -Eqi 'EXDEV|cross-device' "$WORK/stress_err"; then
  fail "递归 find/grep 出现 EXDEV：[$(tr '\n' '|' < "$WORK/stress_err")]"
fi
echo "[通过] PRoot aarch64 集成测试全部通过"