#!/usr/bin/env bash
# 证道终端第一方原型 · zd_sv 构建脚本（Android 原型，不产出 jniLibs）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# ANDROID_TARGET 默认 aarch64-linux-android35；16KB 页模拟器/验证可传 x86_64-linux-android35。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:-$HERE/out}"
# 第一方声明头门禁：缺失即停止构建。
bash "$HERE/check-declarations.sh"
CC_BIN="${CC:-}"
TARGET="${ANDROID_TARGET:-aarch64-linux-android35}"

if [[ -z "$CC_BIN" ]]; then
  NDK="${ANDROID_NDK_HOME:-}"
  if [[ -z "$NDK" ]]; then
    echo "用法: ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 $0 [out-dir]" >&2
    echo "或: CC=/path/to/clang $0 [out-dir]" >&2
    exit 2
  fi
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) HOST=windows-x86_64 ;;
    Darwin) HOST=darwin-x86_64 ;;
    *) HOST=linux-x86_64 ;;
  esac
  CC_BIN="$NDK/toolchains/llvm/prebuilt/$HOST/bin/clang"
fi
if [[ ! -x "$CC_BIN" && ! -f "$CC_BIN" ]]; then
  echo "找不到 clang: $CC_BIN" >&2
  exit 2
fi

mkdir -p "$OUT"
CFLAGS=("--target=$TARGET" -O2 -fno-stack-protector -fno-builtin -Wl,-z,max-page-size=16384)
"$CC_BIN" "${CFLAGS[@]}" -shared -fPIC -o "$OUT/libzd_sv.so" "$HERE/zd_sv.c"
"$CC_BIN" "${CFLAGS[@]}" -o "$OUT/zd_sv_launch" "$HERE/zd_sv_launch.c"
echo "已构建: $OUT/libzd_sv.so"
echo "已构建: $OUT/zd_sv_launch"
