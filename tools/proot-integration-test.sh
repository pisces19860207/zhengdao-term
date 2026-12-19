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

echo "[1/5] 运行 aarch64 单元测试（页边界内存读取）并构建原生 zd_proot ..."
(cd rust/proot && cargo test --lib --locked && cargo build --release --locked)
PROOT="$ROOT/rust/proot/target/release/zd_proot"
[ -x "$PROOT" ] || fail "未生成 $PROOT"

WORK="$(mktemp -d /tmp/zd-proot-it.XXXXXX)"
ROOTFS="$WORK/rootfs"
HOST_BIND="$WORK/bind"
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

mkdir -p "$ROOTFS/bin" "$ROOTFS/data" "$ROOTFS/work/sub" "$ROOTFS/tmp" "$HOST_BIND"
cp "$BUSYBOX" "$ROOTFS/bin/busybox"
chmod 0755 "$ROOTFS/bin/busybox"
for app in sh cat echo mkdir mv rm test ln readlink stat id ls printf pwd touch \
           head wc env true false sed grep sleep seq; do
  ln -s busybox "$ROOTFS/bin/$app"
done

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
  # 与 App 的 ProotLaunchRules 默认参数保持一致：/dev /proc /sys 以 identity bind 透传宿主。
  # 没有 /dev 绑定时，非交互 shell 给后台任务重定向 stdin 到 /dev/null 会因 rootfs 夹具缺设备节点而失败。
  "$PROOT" -r "$ROOTFS" -b /dev -b /proc -b /sys "$@"
}

expect_guest() {
  local expected="$1"; shift
  local out errfile="$WORK/last_err"
  if ! out="$(run_guest "$@" 2>"$errfile")"; then
    fail "命令退出非零：$* [stderr=$(tr '\n' '|' < "$errfile" 2>/dev/null)] [fixture=$(tr '\n' '|' < "$WORK/fixture_info" 2>/dev/null)]"
  fi
  [ "$out" = "$expected" ] || fail "输出不符（期望 [$expected]，实际 [$(printf '%s' "$out" | tr '\n' '|')]）：$*"
}

echo "[2/5] 静态 ELF loader / 路径翻译 / shell / shebang ..."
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

echo "[3/5] fork/exec、文件操作、软/硬链接、伪 root、绑定挂载 ..."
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
  echo "[4/5] 动态 ELF + 解释器（PT_INTERP）..."
  expect_guest "dyn-ok" -w / "$DYN_ECHO" dyn-ok
  expect_guest "dyn-nested" -w / /bin/busybox sh -c "exec $DYN_ECHO dyn-nested"
else
  echo "[4/5] 跳过动态 ELF 测试（缺少 /bin/echo 或 ldd）"
fi

echo "[5/5] dirfd 相对 syscall（openat/fstatat/readlinkat）+ 软链根路径 bind ..."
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
echo "[通过] PRoot aarch64 集成测试全部通过"