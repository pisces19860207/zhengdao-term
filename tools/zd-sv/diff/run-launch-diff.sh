#!/usr/bin/env bash
# 证道终端第一方原型 · zd_sv_launch C-vs-Rust 真机差分
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
# 用途：同真机（adb shell 域）同输入逐例对比 C 与 Rust 启动器的 exit code 与
# stdout/stderr 合并输出；任一不一致即非 0。无 NDK/设备时明确 NOT_RUN，不伪称通过。
# 注：usage 契约含 argv[0]，两侧二进制名不同属预期，对比前把二进制名归一化为 BIN。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$HERE/../../.." && pwd)"
# Git Bash 下把本仓根转成 Windows 形式（adb.exe/clang.cmd 需要），远端路径由 MSYS_NO_PATHCONV 保护。
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) command -v cygpath >/dev/null 2>&1 && REPO_ROOT="$(cygpath -m "$REPO_ROOT")";; esac
OUT="${1:-$HERE/out}"
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) command -v cygpath >/dev/null 2>&1 && OUT="$(cygpath -m "$OUT")";; esac
mkdir -p "$OUT"

NDK="${ANDROID_NDK_HOME:-}"
if [[ -z "$NDK" ]]; then
  echo "LAUNCH_DIFF_NOT_RUN reason=no-ANDROID_NDK_HOME" >&2
  exit 3
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "LAUNCH_DIFF_NOT_RUN reason=no-cargo" >&2
  exit 3
fi
if ! command -v adb >/dev/null 2>&1; then
  echo "LAUNCH_DIFF_NOT_RUN reason=no-adb" >&2
  exit 3
fi
if ! adb get-state >/dev/null 2>&1; then
  echo "LAUNCH_DIFF_NOT_RUN reason=no-device" >&2
  exit 3
fi

TARGET="aarch64-linux-android35"
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) HOST=windows-x86_64; CLANG_SUFFIX=.cmd; AR_SUFFIX=.exe ;;
  Darwin) HOST=darwin-x86_64; CLANG_SUFFIX=""; AR_SUFFIX="" ;;
  *) HOST=linux-x86_64; CLANG_SUFFIX=""; AR_SUFFIX="" ;;
esac
CLANG_DIR="$NDK/toolchains/llvm/prebuilt/$HOST/bin"
CC_BIN="$CLANG_DIR/${TARGET}-clang${CLANG_SUFFIX}"
if [[ ! -f "$CC_BIN" ]]; then
  echo "找不到 NDK clang: $CC_BIN" >&2
  exit 2
fi

echo "== build C launcher (oracle)"
"$CC_BIN" -O2 -fno-stack-protector -fno-builtin \
  -Wl,-z,max-page-size=16384 -o "$OUT/zd_sv_launch_c" \
  "$REPO_ROOT/tools/zd-sv/zd_sv_launch.c"

echo "== build Rust launcher (candidate)"
LINKER="$CLANG_DIR/${TARGET}-clang${CLANG_SUFFIX}"
AR_BIN="$CLANG_DIR/llvm-ar${AR_SUFFIX}"
(
  cd "$REPO_ROOT/rust/zd_sv_launch"
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$LINKER" \
  CC_aarch64_linux_android="$LINKER" \
  AR_aarch64_linux_android="$AR_BIN" \
  CARGO_TARGET_AARCH64_LINUX_ANDROID_AR="$AR_BIN" \
  RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384" \
  RUSTC_STAGE=1 \
  cargo build --release --locked --offline --target aarch64-linux-android -j 2
)
cp "$REPO_ROOT/rust/zd_sv_launch/target/aarch64-linux-android/release/zd_sv_launch" \
   "$OUT/zd_sv_launch_rust"

echo "== push to device"
MSYS_NO_PATHCONV=1 adb push "$OUT/zd_sv_launch_c" /data/local/tmp/zd_sv_launch_c >/dev/null
MSYS_NO_PATHCONV=1 adb push "$OUT/zd_sv_launch_rust" /data/local/tmp/zd_sv_launch_rust >/dev/null
MSYS_NO_PATHCONV=1 adb shell chmod 755 /data/local/tmp/zd_sv_launch_c /data/local/tmp/zd_sv_launch_rust

norm() { sed -e 's|zd_sv_launch_c|BIN|g' -e 's|zd_sv_launch_rust|BIN|g' | tr -d '\r'; }

run_case() {
  local label="$1"; shift
  local c_raw r_raw c_out r_out c_rc r_rc
  c_raw="$(MSYS_NO_PATHCONV=1 adb shell "/data/local/tmp/zd_sv_launch_c $* 2>&1"; echo "rc=$?")"
  r_raw="$(MSYS_NO_PATHCONV=1 adb shell "/data/local/tmp/zd_sv_launch_rust $* 2>&1"; echo "rc=$?")"
  c_rc="$(printf '%s' "$c_raw" | sed -n 's/.*rc=\([0-9]*\)$/\1/p' | tail -1)"
  r_rc="$(printf '%s' "$r_raw" | sed -n 's/.*rc=\([0-9]*\)$/\1/p' | tail -1)"
  c_out="$(printf '%s\n' "$c_raw" | norm)"
  r_out="$(printf '%s\n' "$r_raw" | norm)"
  # 防假 PASS：两侧输出都为空也判失败（无法证明跑到了真实启动器）。
  if [[ -z "$c_out" || -z "$r_out" ]]; then
    echo "FAIL $label（空输出，疑似设备侧未执行）" >&2
    return 1
  fi
  if [[ -n "$c_rc" && "$c_out" == "$r_out" && "$c_rc" == "$r_rc" ]]; then
    echo "PASS $label rc=$c_rc"
    return 0
  fi
  echo "FAIL $label" >&2
  echo "  C    rc=[$c_rc] out=<<$c_out>>" >&2
  echo "  RUST rc=[$r_rc] out=<<$r_out>>" >&2
  return 1
}

fails=0
if [[ "$(MSYS_NO_PATHCONV=1 adb shell '/data/local/tmp/zd_sv_launch_c' >/dev/null 2>&1; echo $?)" != "2" ]]; then
  echo "LAUNCH_DIFF_FAIL 前置自检失败：oracle no-args 退出码非 2（设备侧执行异常）" >&2
  exit 1
fi
run_case "no-args" || fails=$((fails+1))
run_case "missing-target" "/data/local/tmp/does-not-exist-zd-diff" || fails=$((fails+1))
run_case "empty-path" '""' || fails=$((fails+1))
run_case "exec-true" "/system/bin/true" || fails=$((fails+1))
run_case "exec-argv-passthrough" "/system/bin/sh -c 'echo \$0; exit 7' myname extra1 extra2" || fails=$((fails+1))

if (( fails > 0 )); then
  echo "LAUNCH_DIFF_FAIL cases=$fails" >&2
  exit 1
fi
echo "LAUNCH_DIFF_OK"
