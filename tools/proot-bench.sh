#!/usr/bin/env bash
# 独立开发声明：本脚本为本项目原创。
#
# zd_proot 可复现性能基线（仅 aarch64 Linux；不依赖 Android 真机）。
# 对比同一夹具在原生机与 zd_proot 下的耗时：单线程 openat+close、stat、
# readlink、open+read、2000 文件目录遍历、fork+exec、4 线程并发 openat。
# 输出每个场景的原生/PRoot 中位数（ns/op 与总耗时）及倍数。
#
# 用法：在 aarch64 Linux 上执行（需要 cc/gcc、python3、cargo）：
#   bash tools/proot-bench.sh
# 可选环境变量：
#   PROOT_BENCH_ROUNDS=3   记录轮数（默认 3，取中位数）
#   PROOT_BENCH_WARMUP=1   首轮预热后丢弃（默认 1）
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

fail() {
  echo "::error::$1" >&2
  echo "FAIL: $1" >&2
  exit 1
}

[ "$(uname -m)" = "aarch64" ] || fail "本基线脚本需在 aarch64 Linux 上运行（当前 $(uname -m)）"
CC_BIN="$(command -v cc || command -v gcc || true)"
[ -n "$CC_BIN" ] || fail "缺少 C 编译器（请先安装 gcc / libc6-dev）"
command -v python3 >/dev/null 2>&1 || fail "缺少 python3（用于汇总中位数）"

echo "[1/4] 构建 zd_proot 与基准夹具 ..."
(cd rust/proot && cargo build --release --locked)
PROOT="$ROOT/rust/proot/target/release/zd_proot"
[ -x "$PROOT" ] || fail "未生成 $PROOT"

WORK="$(mktemp -d /tmp/zd-proot-bench.XXXXXX)"
trap 'rm -rf "$WORK"' EXIT
ROOTFS="$WORK/rootfs"
mkdir -p "$ROOTFS/opt" "$ROOTFS/data" "$ROOTFS/tree"

"$CC_BIN" -O2 -Wall -Wextra -pthread -o "$WORK/zd-bench" \
  "$ROOT/tools/proot-fixtures/bench_proot.c"

copy_host_file_to_rootfs() {
  local src="$1" rel="$2"
  local dst="$ROOTFS$rel"
  rm -f "$dst"
  mkdir -p "$(dirname "$dst")"
  cp -pL "$src" "$dst"
  chmod 0755 "$dst"
}

# 夹具本身是动态 ELF：把宿主 ELF 解释器与共享库按原路径拷进最小 rootfs。
copy_host_file_to_rootfs "$WORK/zd-bench" /opt/zd-bench
ldd "$WORK/zd-bench" | while read -r line; do
  case "$line" in
    *"=> /"*) lib="$(printf '%s\n' "$line" | awk '{print $3}')" ;;
    /*) lib="$(printf '%s\n' "$line" | awk '{print $1}')" ;;
    *) continue ;;
  esac
  if [ -e "$lib" ]; then
    copy_host_file_to_rootfs "$lib" "$lib"
  fi
done

echo "[2/4] 生成 rootfs 场景数据（2000 文件树等）..."
"$ROOTFS/opt/zd-bench" --prepare --root "$ROOTFS" >/dev/null

run_native() {
  "$ROOTFS/opt/zd-bench" --root "$ROOTFS" --exec "$ROOTFS/opt/zd-bench"
}
run_proot() {
  "$PROOT" -r "$ROOTFS" -w / /opt/zd-bench --root / --exec /opt/zd-bench
}

ROUNDS="${PROOT_BENCH_ROUNDS:-3}"
case "$ROUNDS" in
  ''|*[!0-9]*) fail "PROOT_BENCH_ROUNDS 必须是正整数" ;;
esac
[ "$ROUNDS" -ge 1 ] || fail "PROOT_BENCH_ROUNDS 必须 >= 1"

if [ "${PROOT_BENCH_WARMUP:-1}" != "0" ]; then
  echo "[3/4] 预热 1 轮（丢弃）..."
  run_native >/dev/null
  run_proot >/dev/null
else
  echo "[3/4] 跳过预热（PROOT_BENCH_WARMUP=0）..."
fi

for r in $(seq 1 "$ROUNDS"); do
  run_native >"$WORK/native.$r"
  run_proot >"$WORK/proot.$r"
done

echo "[4/4] 汇总（$ROUNDS 轮中位数）..."
python3 - "$WORK" "$ROUNDS" <<'PY'
import statistics
import sys
from pathlib import Path

work = Path(sys.argv[1])
rounds = int(sys.argv[2])

def load(prefix: str):
    data = {}
    for r in range(1, rounds + 1):
        for line in (work / f"{prefix}.{r}").read_text().splitlines():
            parts = line.split()
            if len(parts) == 4 and parts[0] == "BENCH":
                _, name, ops, ns = parts
                data.setdefault(name, []).append((int(ops), int(ns)))
    return data

native = load("native")
proot = load("proot")
names = list(native)
if set(names) != set(proot) or not names:
    print("ERROR: native/proot 场景集合不一致或为空", file=sys.stderr)
    sys.exit(1)

print(f"{'scenario':<16} {'native_ns/op':>14} {'proot_ns/op':>14} {'ratio':>8}  {'native_total_ms':>15} {'proot_total_ms':>14}")
for name in names:
    n_pairs = native[name]
    p_pairs = proot[name]
    n_per = statistics.median(ns / ops for ops, ns in n_pairs)
    p_per = statistics.median(ns / ops for ops, ns in p_pairs)
    n_tot = statistics.median(ns / 1e6 for _, ns in n_pairs)
    p_tot = statistics.median(ns / 1e6 for _, ns in p_pairs)
    print(f"{name:<16} {n_per:>14.1f} {p_per:>14.1f} {p_per / n_per:>7.2f}x  {n_tot:>15.1f} {p_tot:>14.1f}")
PY