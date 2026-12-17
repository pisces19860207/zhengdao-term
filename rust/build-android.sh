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
# NDK r27 默认 4KB 页对齐；16KB 页设备上必须同时给 max/common-page-size=16384。
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

cd "$ROOT"
for crate in core pty probe term proot; do
  echo "== build rust/$crate =="
  (cd "rust/$crate" && cargo build --release --locked --target aarch64-linux-android)
done

install -m 0644 rust/core/target/aarch64-linux-android/release/libzhengdao_core.so \
  native-core/src/main/jniLibs/arm64-v8a/libzhengdao_core.so
install -m 0644 rust/pty/target/aarch64-linux-android/release/libzd_pty.so \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_pty.so
install -m 0644 rust/probe/target/aarch64-linux-android/release/libzd_probe.so \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_probe.so
install -m 0644 rust/term/target/aarch64-linux-android/release/libzd_term.so \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_term.so
install -m 0644 rust/proot/target/aarch64-linux-android/release/zd_proot \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so

sha256sum \
  native-core/src/main/jniLibs/arm64-v8a/libzhengdao_core.so \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_pty.so \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_probe.so \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_term.so \
  terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so