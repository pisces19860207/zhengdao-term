#!/usr/bin/env bash
# 独立开发声明：本脚本为本项目原创。
#
# PRoot 真实行为集成测试（仅 aarch64 Linux；不依赖 Android 真机）。
# 覆盖：用户态 ELF loader（静态 busybox + 动态 host ELF）、execve 重写、
# fork/vfork/clone 与管道、openat/stat/rename/unlink、guest 软/硬链接、
# 相对路径与 cwd、shebang、-0 伪 root、-b 绑定挂载。
#
# 用法：在 aarch64 Linux 上执行
#   sudo apt-get install -y busybox-static
#   bash tools/proot-integration-test.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DIAG=""
fail() {
  echo "::error::$1${DIAG:+; DEBUG: $DIAG}" >&2
  echo "FAIL: $1" >&2
  [ -z "$DIAG" ] || echo "DEBUG: $DIAG" >&2
  exit 1
}

BUSYBOX=""
for p in /bin/busybox /usr/bin/busybox; do
  if [ -x "$p" ]; then BUSYBOX="$p"; break; fi
done
[ -n "$BUSYBOX" ] || fail "缺少 busybox-static（请先 apt-get install -y busybox-static）"

echo "[1/4] 构建原生 aarch64 zd_proot ..."
(cd rust/proot && cargo build --release --locked)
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

# 动态 ELF 测试：把 /bin/echo 及其 ldd 依赖按宿主绝对路径拷进 rootfs。
if [ -x /bin/echo ] && command -v ldd >/dev/null 2>&1; then
  cp -L --parents /bin/echo "$ROOTFS"
  ldd /bin/echo | while read -r line; do
    case "$line" in
      *"=> /"*) lib="$(printf '%s\n' "$line" | awk '{print $3}')" ;;
      /*) lib="$(printf '%s\n' "$line" | awk '{print $1}')" ;;
      *) continue ;;
    esac
    [ -e "$lib" ] && cp -L --parents "$lib" "$ROOTFS"
  done
  DYNAMIC_OK=1
else
  DYNAMIC_OK=0
fi

run_guest() {
  "$PROOT" -r "$ROOTFS" "$@"
}

expect_guest() {
  local expected="$1"; shift
  local out
  if ! out="$(run_guest "$@")"; then
    fail "命令退出非零：$*"
  fi
  [ "$out" = "$expected" ] || fail "输出不符（期望 [$expected]，实际 [$out]）：$*"
}

echo "[2/4] 静态 ELF loader / 路径翻译 / shell / shebang ..."
HOST_SH="$("$BUSYBOX" sh -c 'echo hello-proot' 2>&1 | tr '\n' '|' || true)"
HOST_ECHO="$("$BUSYBOX" echo hello-proot 2>&1 | tr '\n' '|' || true)"
HOST_TYPE="$(readelf -h "$BUSYBOX" 2>/dev/null | grep -m1 'Type:' | tr -s ' ' || true)"
DIAG="type=[$HOST_TYPE] host_sh=[$HOST_SH] host_echo=[$HOST_ECHO] $(ZD_PROOT_DEBUG=1 "$PROOT" -r "$ROOTFS" -w / /bin/busybox sh -c 'echo hello-proot' 2>&1 \
  | grep -E 'loader guest|stack sp|main:' | tr '\n' '|' || true)"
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

echo "[3/4] fork/exec、文件操作、软/硬链接、伪 root、绑定挂载 ..."
expect_guest "write-ok" -w / /bin/busybox sh -c \
  'mkdir -p /tmp/t && echo write-ok > /tmp/t/a && mv /tmp/t/a /tmp/t/b && cat /tmp/t/b && rm /tmp/t/b && test ! -e /tmp/t/b'
[ ! -e "$ROOTFS/tmp/t/b" ] || fail "guest 删除文件没有反映到 rootfs 宿主目录"

out="$(run_guest -w / /bin/busybox sh -c 'echo pipe-ok | cat; (echo bg-ok) & wait')" \
  || fail "管道/后台 fork 测试失败"
printf '%s\n' "$out" | grep -qx 'pipe-ok' || fail "管道输出缺少 pipe-ok（实际：$out）"
printf '%s\n' "$out" | grep -qx 'bg-ok' || fail "后台子进程输出缺少 bg-ok（实际：$out）"

expect_guest "alpha" -w / /bin/busybox sh -c \
  'ln /data/target.txt /tmp/hard && ln -s /data/target.txt /tmp/soft && cat /tmp/hard && cat /tmp/soft'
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
  echo "[4/4] 动态 ELF + 解释器（PT_INTERP）..."
  expect_guest "dyn-ok" -w / /bin/echo dyn-ok
  expect_guest "dyn-nested" -w / /bin/busybox sh -c 'exec /bin/echo dyn-nested'
else
  echo "[4/4] 跳过动态 ELF 测试（缺少 /bin/echo 或 ldd）"
fi

echo "[通过] PRoot aarch64 集成测试全部通过"