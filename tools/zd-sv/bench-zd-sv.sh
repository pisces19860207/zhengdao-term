#!/usr/bin/env bash
# 证道终端第一方原型 · zd_sv 第 3 步真机基准驱动（App 域，原生 vs zd_sv）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 用法：ANDROID_SERIAL=<serial> bash tools/zd-sv/bench-zd-sv.sh [out-dir]
# 环境：ZD_SV_BENCH_ROUNDS（默认 5，另含 1 轮预热）、ZD_SV_BENCH_KEEP_OUT=1 保留 out-dir。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT_ARG="${1:-}"
CLEAN_OUT=0
if [ -n "$OUT_ARG" ]; then
  OUT="$OUT_ARG"
else
  OUT="$(mktemp -d "${TMPDIR:-/tmp}/zd-sv-bench.XXXXXX")"
  CLEAN_OUT=1
fi
PKG="com.example.zdsvprobe"
ROUNDS="${ZD_SV_BENCH_ROUNDS:-5}"
case "$ROUNDS" in
  ''|*[!0-9]*) echo "ZD_SV_BENCH_ROUNDS 必须是正整数" >&2; exit 2 ;;
esac
[ "$ROUNDS" -ge 1 ] || { echo "ZD_SV_BENCH_ROUNDS 必须 >= 1" >&2; exit 2; }
if [ "$ROUNDS" -gt 20 ]; then ROUNDS=20; fi

host_path() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s' "$1"; fi
}

cleanup() {
  if [ "$CLEAN_OUT" = 1 ] && [ "${ZD_SV_BENCH_KEEP_OUT:-0}" != "1" ]; then
    rm -rf "$OUT"
  fi
}
trap cleanup EXIT

ADB="${ADB:-}"
if [ -z "$ADB" ] || { [ ! -x "$ADB" ] && [ ! -f "$ADB" ]; }; then
  if command -v adb >/dev/null 2>&1; then
    ADB="$(command -v adb)"
  else
    for d in "${ANDROID_SDK_ROOT:-}" "${ANDROID_HOME:-}" \
             "$HOME/AppData/Local/Android/Sdk" "$HOME/Android/Sdk"; do
      if [ -n "$d" ] && [ -f "$d/platform-tools/adb" ]; then ADB="$d/platform-tools/adb"; break; fi
      if [ -n "$d" ] && [ -f "$d/platform-tools/adb.exe" ]; then ADB="$d/platform-tools/adb.exe"; break; fi
    done
  fi
fi
if [ -z "$ADB" ] || { [ ! -x "$ADB" ] && [ ! -f "$ADB" ]; }; then
  echo "找不到 adb，请设置 ADB 或 ANDROID_SDK_ROOT" >&2; exit 2
fi
SERIAL="${ANDROID_SERIAL:-}"
adb_() {
  if [ -n "$SERIAL" ]; then MSYS_NO_PATHCONV=1 "$ADB" -s "$SERIAL" "$@";
  else MSYS_NO_PATHCONV=1 "$ADB" "$@"; fi
}

echo "== build probe + bench fixture"
bash "$HERE/probe/build-probe.sh" "$OUT"

if [ -z "$SERIAL" ]; then
  mapfile -t DEVICES < <(adb_ devices | awk 'NR>1 && $2=="device" {print $1}')
  if [ "${#DEVICES[@]}" -eq 0 ]; then echo "没有在线 adb 设备" >&2; exit 2; fi
  if [ "${#DEVICES[@]}" -gt 1 ]; then echo "检测到多台设备，请用 ANDROID_SERIAL 指定" >&2; exit 2; fi
  SERIAL="${DEVICES[0]}"
fi
echo "== device: $SERIAL"
ABI_RAW="$(adb_ shell getprop ro.product.cpu.abi | tr -d '\r\n')"
case "$ABI_RAW" in
  arm64*) ABI=arm64 ;;
  x86_64*) ABI=x86_64 ;;
  *) echo "不支持的设备 ABI: $ABI_RAW" >&2; exit 2 ;;
esac
echo "== abi=$ABI rounds=$ROUNDS"

adb_ install -r "$(host_path "$OUT/zdsv-probe.apk")" >/dev/null
STAGE="/data/local/tmp/zdsv-bench-stage"
adb_ shell "rm -rf $STAGE && mkdir -p $STAGE"
adb_ push "$(host_path "$OUT/$ABI/libzd_sv.so")" "$STAGE/libzd_sv.so" >/dev/null
adb_ shell "chmod 644 $STAGE/libzd_sv.so && run-as $PKG sh -c 'mkdir -p files && cat $STAGE/libzd_sv.so > files/libzd_sv.so && rm -f files/bench_result.txt files/app_result.txt'"
adb_ shell "run-as $PKG sha256sum files/libzd_sv.so" | tr -d '\r'

adb_ logcat -c >/dev/null 2>&1 || true
adb_ shell "am force-stop $PKG; sleep 1; am start -n $PKG/.MainActivity --es zd_mode bench --ei zd_rounds $ROUNDS" >/dev/null

echo "== wait for bench result (timeout 600s)"
RESULT=""
for _ in $(seq 1 300); do
  RESULT="$(adb_ shell "run-as $PKG sh -c 'cat files/bench_result.txt 2>/dev/null'" | tr -d '\r' || true)"
  if printf '%s\n' "$RESULT" | grep -q '^BENCH_SUITE_DONE=1$'; then break; fi
  sleep 2
done
printf '%s\n' "$RESULT" > "$OUT/bench_result.txt"
adb_ shell "rm -rf $STAGE" >/dev/null 2>&1 || true

if ! printf '%s\n' "$RESULT" | grep -q '^BENCH_SUITE_DONE=1$'; then
  echo "基准超时，当前结果:" >&2
  printf '%s\n' "$RESULT" >&2
  adb_ shell "am force-stop $PKG" >/dev/null 2>&1 || true
  exit 1
fi

PY=""
for cand in "${PYTHON:-}" python3 python; do
  if [ -n "$cand" ] && command -v "$cand" >/dev/null 2>&1; then PY="$cand"; break; fi
done
if [ -z "$PY" ]; then echo "找不到 python3/python 以汇总结果" >&2; exit 2; fi
"$PY" "$HERE/bench_summary.py" "$OUT/bench_result.txt" | tee "$OUT/bench_summary.txt"

if grep -q '^BENCH_SUMMARY_OK=1$' "$OUT/bench_summary.txt"; then
  adb_ shell "run-as $PKG rm -rf files/rootfs/bench files/rootfs/tmp/zd_sv_bench files/bench_result.txt" >/dev/null 2>&1 || true
  echo "ZD_SV_BENCH_OK"
else
  echo "ZD_SV_BENCH_FAILED" >&2
  exit 1
fi