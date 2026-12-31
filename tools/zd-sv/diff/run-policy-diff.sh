#!/usr/bin/env bash
# 证道终端第一方原型 · M2 policy/util C-vs-Rust 真机差分
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
# 用途：从 tools/zd-sv/zd_sv.c 逐行原样提取 oracle 函数文本（不改语义）编译 C
# harness，与 rust/zd_sv 的 Rust 移植在真机上按同一语料逐例对比；任一例不一致
# 即非 0。无 NDK/设备时明确 NOT_RUN，不伪称通过。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$HERE/../../.." && pwd)"
OUT="${1:-$HERE/out}"
mkdir -p "$OUT"
CORPUS="$HERE/policy-corpus.txt"

NDK="${ANDROID_NDK_HOME:-}"
if [[ -z "$NDK" ]]; then
  echo "POLICY_DIFF_NOT_RUN reason=no-ANDROID_NDK_HOME" >&2
  exit 3
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "POLICY_DIFF_NOT_RUN reason=no-cargo" >&2
  exit 3
fi
if ! command -v adb >/dev/null 2>&1; then
  echo "POLICY_DIFF_NOT_RUN reason=no-adb" >&2
  exit 3
fi
if ! adb get-state >/dev/null 2>&1; then
  echo "POLICY_DIFF_NOT_RUN reason=no-device" >&2
  exit 3
fi

case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) HOST=windows-x86_64; CLANG_SUFFIX=.cmd; AR_SUFFIX=.exe ;;
  Darwin) HOST=darwin-x86_64; CLANG_SUFFIX=""; AR_SUFFIX="" ;;
  *) HOST=linux-x86_64; CLANG_SUFFIX=""; AR_SUFFIX="" ;;
esac
CLANG_DIR="$NDK/toolchains/llvm/prebuilt/$HOST/bin"
TARGET="aarch64-linux-android35"
CC_BIN="$CLANG_DIR/${TARGET}-clang${CLANG_SUFFIX}"
if [[ ! -f "$CC_BIN" ]]; then
  echo "找不到 NDK clang: $CC_BIN" >&2
  exit 2
fi

# git-bash 下转 Windows 形式（clang.cmd/adb.exe 需要）；远端路径由 MSYS_NO_PATHCONV 保护
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) command -v cygpath >/dev/null 2>&1 && REPO_ROOT="$(cygpath -m "$REPO_ROOT")" && OUT="$(cygpath -m "$OUT")";; esac

echo "== extract oracle function text from zd_sv.c (verbatim)"
ZDSV_C="$REPO_ROOT/tools/zd-sv/zd_sv.c"
{
  sed -n '935,1116p'  "$ZDSV_C"   # zslen..match_bind（词法/内部 fd/match_bind）
  echo
  sed -n '2009,2020p' "$ZDSV_C"   # proc_parse_fd_digits
  echo
  sed -n '2103,2128p' "$ZDSV_C"   # proc_lex_trim_dots
  echo
  sed -n '1213,1391p' "$ZDSV_C"   # policy 族
  echo
  sed -n '6465,6582p' "$ZDSV_C"   # close_range_skip_internal + getdents64_filter
} > "$OUT/policy_extract.inc"
grep -q "proc_suffix_allowed" "$OUT/policy_extract.inc"
grep -q "close_range_skip_internal" "$OUT/policy_extract.inc"
grep -q "getdents64_filter" "$OUT/policy_extract.inc"

echo "== build C oracle harness"
TMPDIR_H="$OUT/tmp"; mkdir -p "$TMPDIR_H"
cp "$HERE/policy-harness.c" "$OUT/policy-harness-main.c"
TMP="$TMPDIR_H" TEMP="$TMPDIR_H" TMPDIR="$TMPDIR_H" \
  "$CC_BIN" -O1 -w -I "$OUT" -o "$OUT/policy_c" "$OUT/policy-harness-main.c"

echo "== build Rust driver"
LINKER="$CLANG_DIR/${TARGET}-clang${CLANG_SUFFIX}"
AR_BIN="$CLANG_DIR/llvm-ar${AR_SUFFIX}"
(
  cd "$REPO_ROOT/rust/zd_sv"
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$LINKER" \
  CC_aarch64_linux_android="$LINKER" \
  AR_aarch64_linux_android="$AR_BIN" \
  CARGO_TARGET_AARCH64_LINUX_ANDROID_AR="$AR_BIN" \
  RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384" \
  RUSTC_STAGE=1 \
  cargo build --release --locked --offline --target aarch64-linux-android -j 2 --bin zd_sv_policy_driver
)
cp "$REPO_ROOT/rust/zd_sv/target/aarch64-linux-android/release/zd_sv_policy_driver" \
   "$OUT/policy_rust"

echo "== push to device"
MSYS_NO_PATHCONV=1 adb push "$OUT/policy_c" /data/local/tmp/policy_c >/dev/null
MSYS_NO_PATHCONV=1 adb push "$OUT/policy_rust" /data/local/tmp/policy_rust >/dev/null
MSYS_NO_PATHCONV=1 adb push "$(cygpath -m "$CORPUS" 2>/dev/null || printf %s "$CORPUS")" /data/local/tmp/policy_corpus.txt >/dev/null
MSYS_NO_PATHCONV=1 adb shell chmod 755 /data/local/tmp/policy_c /data/local/tmp/policy_rust

echo "== run differential"
MSYS_NO_PATHCONV=1 adb shell "/data/local/tmp/policy_c < /data/local/tmp/policy_corpus.txt" | tr -d '\r' > "$OUT/c_result.txt"
MSYS_NO_PATHCONV=1 adb shell "/data/local/tmp/policy_rust < /data/local/tmp/policy_corpus.txt" | tr -d '\r' > "$OUT/rust_result.txt"

cases=$(grep -c '^[^#]' "$CORPUS" || true)
set_cases=$(grep -c $'^SET\t' "$CORPUS" || true)
cases=$((cases - set_cases))
if cmp -s "$OUT/c_result.txt" "$OUT/rust_result.txt"; then
  echo "POLICY_DIFF_OK cases=$cases"
else
  echo "POLICY_DIFF_FAIL cases=$cases（差异如下）" >&2
  diff "$OUT/c_result.txt" "$OUT/rust_result.txt" >&2 || true
  exit 1
fi
