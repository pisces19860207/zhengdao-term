#!/usr/bin/env bash
# 证道终端第一方 · zd_sv 静态内嵌引擎启动器构建（M6a 生产候选注入/启动链）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
#
# 产物：`<out>/libzd_sv_launch.so` = rust/zd_sv_launch 启动器二进制，静态内嵌 M5 纯 Rust
#       zd_sv 引擎（rust/zd_sv `--no-default-features --features ffi,pure` 的 libzd_sv.a）。
#       引擎 `.init_array` 构造器在启动器 main 之前安装 seccomp filter（进程内 SIGSYS），
#       **无 LD_PRELOAD、无 libzd_sv.so 独立注入通道、不编译任何 C 对象**。
# 用法：ANDROID_NDK_HOME=... bash tools/zd-sv/build-embedded-launcher.sh <out-dir> [out-name]
#       环境变量 ZD_SV_EMBED_SKIP_ENGINE_LIB=1 时不重建 zd_sv 静态库（复用已有产物）。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$HERE/../.." && pwd)"
OUT="${1:-$HERE/out}"
OUT_NAME="${2:-libzd_sv_launch.so}"
TARGET="${ANDROID_TARGET:-aarch64-linux-android35}"

# 第一方声明头门禁：缺失即停止构建。
bash "$HERE/check-declarations.sh" >/dev/null

NDK="${ANDROID_NDK_HOME:-}"
if [[ -z "$NDK" ]]; then
  echo "需要 ANDROID_NDK_HOME 指向 NDK r27（如 27.2.12479018）" >&2
  exit 2
fi
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) HOST=windows-x86_64 ;;
  Darwin) HOST=darwin-x86_64 ;;
  *) HOST=linux-x86_64 ;;
esac

host_path() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -m "$1"
  else
    printf '%s' "$1"
  fi
}

# 产物去个人/构建机路径（与 rust/build-android.sh 同一口径）：$HOME、rustup/cargo 家目录、仓库根
# 依次映射为中性前缀；多条同时命中时 rustc 以靠后的为准（已实测 1.101），所以宽前缀在前、具体在后。
CARGO_HOME_P="$(host_path "${CARGO_HOME:-$HOME/.cargo}")"
RUSTUP_HOME_P="$(host_path "${RUSTUP_HOME:-$HOME/.rustup}")"
HOME_P="$(host_path "$HOME")"
REPO_ROOT_P="$(host_path "$REPO_ROOT")"
REMAP_FLAGS="--remap-path-prefix=$HOME_P=/build --remap-path-prefix=$RUSTUP_HOME_P=/rustup --remap-path-prefix=$CARGO_HOME_P=/cargo --remap-path-prefix=$REPO_ROOT_P=/src"

CLANG="$NDK/toolchains/llvm/prebuilt/$HOST/bin/clang"
if [[ ! -x "$CLANG" && ! -f "$CLANG" ]]; then
  echo "找不到 clang: $CLANG" >&2
  exit 2
fi
# NDK 的 aarch64-linux-android35-clang 才能给 cargo 当交叉链接器。
CLANG_TARGET="$NDK/toolchains/llvm/prebuilt/$HOST/bin/aarch64-linux-android35-clang"
if [[ ! -x "$CLANG_TARGET" && ! -f "$CLANG_TARGET" ]]; then
  echo "找不到 $CLANG_TARGET" >&2
  exit 2
fi
CLANG_TARGET_HOST="$(host_path "$CLANG_TARGET")"
if [[ "$CLANG_TARGET_HOST" != *.exe && -f "$CLANG_TARGET_HOST.cmd" ]]; then
  CLANG_TARGET_HOST="$CLANG_TARGET_HOST.cmd"
elif [[ -f "$CLANG_TARGET_HOST.exe" ]]; then
  CLANG_TARGET_HOST="$CLANG_TARGET_HOST.exe"
fi

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
TMP_DIR="$OUT/.embed-tmp"
mkdir -p "$TMP_DIR"
TMP_HOST="$(host_path "$TMP_DIR")"

ENGINE_STATIC="$REPO_ROOT/rust/zd_sv/target/aarch64-linux-android/release/libzd_sv.a"
if [[ "${ZD_SV_EMBED_SKIP_ENGINE_LIB:-0}" != "1" ]]; then
  echo "== build zd_sv pure Rust staticlib (ffi,pure, arm64)"
  (
    cd "$REPO_ROOT/rust/zd_sv"
    TMP="$TMP_HOST" TEMP="$TMP_HOST" TMPDIR="$TMP_HOST" \
    RUSTFLAGS="-C linker=$CLANG_TARGET_HOST -C link-arg=--target=$TARGET -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-as-needed -C link-arg=-lc -C link-arg=-Wl,--as-needed $REMAP_FLAGS" \
    cargo build --lib --no-default-features --features ffi,pure,embed --release --offline --locked \
      --target aarch64-linux-android -j 2
  )
fi
if [[ ! -f "$ENGINE_STATIC" ]]; then
  echo "缺少 zd_sv 纯 Rust 静态库: $ENGINE_STATIC" >&2
  exit 2
fi
echo "== zd_sv staticlib: $(wc -c < "$ENGINE_STATIC") bytes"

echo "== build zd_sv_launch (embedded engine, arm64)"
(
  cd "$REPO_ROOT/rust/zd_sv_launch"
  TMP="$TMP_HOST" TEMP="$TMP_HOST" TMPDIR="$TMP_HOST" \
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CLANG_TARGET_HOST" \
  ZD_SV_EMBED_STATICLIB="$(host_path "$ENGINE_STATIC")" \
  RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384 -C link-arg=-Wl,--no-as-needed -C link-arg=-lc -C link-arg=-Wl,--as-needed $REMAP_FLAGS" \
  cargo build --bin zd_sv_launch --release --offline --locked \
    --target aarch64-linux-android -j 2
)
LAUNCHER_BIN="$REPO_ROOT/rust/zd_sv_launch/target/aarch64-linux-android/release/zd_sv_launch"
if [[ ! -f "$LAUNCHER_BIN" ]]; then
  echo "缺少启动器产物: $LAUNCHER_BIN" >&2
  exit 2
fi
cp "$LAUNCHER_BIN" "$OUT/$OUT_NAME"
rm -rf "$TMP_DIR"

# 构建期证明：内嵌引擎标识在位、无 C oracle 符号。
echo "== embedded engine identification"
grep -ao 'ZD_ENGINE_IMPL=[a-z0-9-]*' "$OUT/$OUT_NAME" | sort -u || true
echo "EMBEDDED_ENGINE_ID_COUNT=$(grep -aoc 'ZD_ENGINE_IMPL=rust-m5' "$OUT/$OUT_NAME" || true)"
if ! grep -aq 'ZD_ENGINE_IMPL=rust-m5' "$OUT/$OUT_NAME"; then
  echo "启动器未内嵌 rust-m5 引擎标识" >&2
  exit 1
fi
if grep -aq '_oracle_c' "$OUT/$OUT_NAME"; then
  echo "启动器出现 C oracle 符号（应为纯 Rust 引擎）" >&2
  exit 1
fi
echo "OUT=$OUT/$OUT_NAME bytes=$(wc -c < "$OUT/$OUT_NAME")"
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "$OUT/$OUT_NAME"
fi
