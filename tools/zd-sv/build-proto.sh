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
# M5：官方 libzd_sv.so 一律为纯 Rust 构建（rust/zd_sv cdylib，ffi,pure feature）；
# zd_sv.c 仅保留为 oracle/档案参照，不再参与官方库构建。
if [[ ! -x "$CC_BIN" ]]; then echo "找不到 clang: $CC_BIN" >&2; exit 2; fi
CLANG_HOST="$CC_BIN"
if [[ "$CLANG_HOST" != *.exe && -f "$CLANG_HOST.exe" ]]; then CLANG_HOST="$CLANG_HOST.exe"; fi
echo "== build zd_sv pure Rust cdylib (ffi,pure, arm64)"
(
  cd "$HERE/../../rust/zd_sv"
  # 显式 DT_NEEDED libc.so：否则 bionic 加载 LD_PRELOAD cdylib 时 .init_array
  # 早于 libc environ 初始化，zdsv_init 内 getenv("ZD_SV_ROOT") 恒为 NULL。
  RUSTFLAGS="-C linker=$CLANG_HOST -C link-arg=--target=$TARGET -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-as-needed -C link-arg=-lc -C link-arg=-Wl,--as-needed" \
  cargo build --lib --no-default-features --features ffi,pure --release --offline --locked \
    --target aarch64-linux-android -j 2
)
RUST_SO="$HERE/../../rust/zd_sv/target/aarch64-linux-android/release/libzd_sv.so"
if [[ ! -f "$RUST_SO" ]]; then echo "缺少纯 Rust cdylib: $RUST_SO" >&2; exit 2; fi
cp "$RUST_SO" "$OUT/libzd_sv.so"
"$CC_BIN" --target=$TARGET -O2 -fno-stack-protector -fno-builtin -Wl,-z,max-page-size=16384 \
  -o "$OUT/zd_sv_launch" "$HERE/zd_sv_launch.c"
echo "已构建（纯 Rust）: $OUT/libzd_sv.so"
echo "已构建: $OUT/zd_sv_launch"
