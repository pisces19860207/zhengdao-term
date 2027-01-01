#!/usr/bin/env bash
# 证道终端 Rust 原生库可复现构建脚本（aarch64-linux-android，NDK r27+）。
# 用法：ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash rust/build-android.sh
# 产物写入各模块 jniLibs，并打印 SHA-256（应与 PROVENANCE.md §4 登记一致）。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
: "${ANDROID_NDK_HOME:?需要设置 ANDROID_NDK_HOME 指向 NDK r27 目录}"
HOST_TAG="linux-x86_64"
[ "$(uname -s)" = "Darwin" ] && HOST_TAG="darwin-x86_64"
TOOLCHAIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$HOST_TAG/bin"
CLANG="$TOOLCHAIN/aarch64-linux-android35-clang"
AR="$TOOLCHAIN/llvm-ar"

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CLANG"
export CC_aarch64_linux_android="$CLANG"
export AR_aarch64_linux_android="$AR"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_AR="$AR"

# 产物去个人/构建机路径：把 $HOME、rustup/cargo 家目录与仓库根映射成中性前缀。
# 多条 remap 同时命中时 rustc 以「靠后的那条」为准（已实测 1.101），所以宽前缀在前、具体前缀在后；
# 即使换版本改成先匹配优先，所有路径也仍被第一条 $HOME 规则覆盖，不会回落出用户名。
# Git Bash 下用 cygpath -m 转成 C:/... 形式给 rustc。
host_path() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s' "$1"; fi
}
ROOT_P="$(host_path "$ROOT")"
CARGO_HOME_P="$(host_path "${CARGO_HOME:-$HOME/.cargo}")"
RUSTUP_HOME_P="$(host_path "${RUSTUP_HOME:-$HOME/.rustup}")"
HOME_P="$(host_path "$HOME")"
# NDK r27 默认 4KB 页对齐；16KB 页设备上必须同时给 max/common-page-size=16384。
# 符号表与调试信息由各 crate [profile.release] 的 strip = "symbols" 去掉（JNI 导出在 .dynsym 保留）。
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384 --remap-path-prefix=$HOME_P=/build --remap-path-prefix=$RUSTUP_HOME_P=/rustup --remap-path-prefix=$CARGO_HOME_P=/cargo --remap-path-prefix=$ROOT_P=/src"

cd "$ROOT"
for crate in zdjni proot; do
  echo "== build rust/$crate =="
  (cd "rust/$crate" && cargo build --release --locked --target aarch64-linux-android)
done

install -m 0644 rust/zdjni/target/aarch64-linux-android/release/libzd_jni.so \
  native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so
install -m 0644 rust/proot/target/aarch64-linux-android/release/zd_proot \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so

sha256sum \
  native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so