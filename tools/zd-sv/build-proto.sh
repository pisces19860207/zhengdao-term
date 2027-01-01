#!/usr/bin/env bash
# 证道终端第一方 · zd_sv 构建脚本（Android 生产候选注入/启动链，M6a）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 用法：ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash tools/zd-sv/build-proto.sh [out-dir]
#
# M6a（见 docs/ZD-VSEAT-RUSTIFY-PHASE6-20270101.md）：官方构建入口只产出**静态内嵌
# M5 纯 Rust 引擎的启动器**（`libzd_sv_launch.so`，构造器自装 seccomp filter、进程内
# SIGSYS，无 LD_PRELOAD、无独立 libzd_sv.so 注入通道、不编译任何 C 对象）。
# `tools/zd-sv/zd_sv.c`、`zd_sv_launch.c` 仅保留为 oracle/档案，本脚本不编译它们；
# C oracle 构建只允许在 `tools/zd-sv/probe/build-probe.sh` 的显式 `oracle` 测试夹具
# 模式中进行，不进入本构建入口、不进入 APK/jniLibs。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:-$HERE/out}"

# 第一方声明头门禁：缺失即停止构建。
bash "$HERE/check-declarations.sh"

mkdir -p "$OUT"
# 官方产物：libzd_sv_launch.so（嵌入式引擎启动器，arm64）。
bash "$HERE/build-embedded-launcher.sh" "$OUT" libzd_sv_launch.so
cp "$OUT/libzd_sv_launch.so" "$OUT/zd_sv_launch"
echo "已构建（纯 Rust 静态内嵌引擎，无 LD_PRELOAD）: $OUT/libzd_sv_launch.so"
echo "兼容名副本: $OUT/zd_sv_launch"
