#!/usr/bin/env bash
# 证道终端第一方原型 · proc_lex_trim_dots C-vs-Rust 真机差分
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝，也未链接 PRoot 或其衍生组件。
# 用途：从 tools/zd-sv/zd_sv.c 原样提取 oracle 函数文本（不做语义改写）编译 C 驱动，
# 与 rust/zd_sv 的 Rust 移植在真机上跑同一语料逐行对比；任一行不一致即非 0。
# 无 NDK/设备时明确 NOT_RUN，不伪称通过。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$HERE/../../.." && pwd)"
# Git Bash 下把本仓根转成 Windows 形式（adb.exe/clang.cmd 需要），远端路径由 MSYS_NO_PATHCONV 保护。
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) command -v cygpath >/dev/null 2>&1 && REPO_ROOT="$(cygpath -m "$REPO_ROOT")";; esac
OUT="${1:-$HERE/out}"
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) command -v cygpath >/dev/null 2>&1 && OUT="$(cygpath -m "$OUT")";; esac
mkdir -p "$OUT"
CORPUS="$HERE/lextrim-corpus.txt"

NDK="${ANDROID_NDK_HOME:-}"
if [[ -z "$NDK" ]]; then
  echo "LEXTRIM_DIFF_NOT_RUN reason=no-ANDROID_NDK_HOME" >&2
  exit 3
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "LEXTRIM_DIFF_NOT_RUN reason=no-cargo" >&2
  exit 3
fi
if ! command -v adb >/dev/null 2>&1; then
  echo "LEXTRIM_DIFF_NOT_RUN reason=no-adb" >&2
  exit 3
fi
if ! adb get-state >/dev/null 2>&1; then
  echo "LEXTRIM_DIFF_NOT_RUN reason=no-device" >&2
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

echo "== extract oracle function text from zd_sv.c (verbatim)"
awk '/^static int proc_lex_trim_dots\(const char \*in/{flag=1} flag{print} flag&&/^\}/{exit}' \
  "$REPO_ROOT/tools/zd-sv/zd_sv.c" > "$OUT/proc_lex_trim_dots.extracted.c"
grep -q "proc_lex_trim_dots" "$OUT/proc_lex_trim_dots.extracted.c"

cat > "$OUT/lextrim_driver_c.c" <<'EOF'
/* C 差分驱动：函数体为 zd_sv.c 原样提取文本，本文件只提供 zmemcpy 别名与 main。 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static void zmemcpy(void *dst, const void *src, size_t n) { memcpy(dst, src, n); }

#include "proc_lex_trim_dots.extracted.c"

int main(void) {
    char *line = NULL;
    size_t cap = 0;
    ssize_t n;
    char out[2048];
    unsigned long idx = 0;
    while ((n = getline(&line, &cap, stdin)) >= 0) {
        idx++;
        while (n > 0 && (line[n - 1] == '\n' || line[n - 1] == '\r')) line[--n] = '\0';
        int ret = proc_lex_trim_dots(line, out, sizeof(out));
        if (ret == 0) {
            printf("%lu\t%d\t%s\n", idx, ret, out);
        } else {
            printf("%lu\t%d\t-\n", idx, ret);
        }
    }
    free(line);
    return 0;
}
EOF

echo "== build C driver (oracle)"
"$CC_BIN" -O2 -I "$OUT" -o "$OUT/lextrim_c" "$OUT/lextrim_driver_c.c"

echo "== build Rust driver (candidate)"
LINKER="$CLANG_DIR/${TARGET}-clang${CLANG_SUFFIX}"
AR_BIN="$CLANG_DIR/llvm-ar${AR_SUFFIX}"
(
  cd "$REPO_ROOT/rust/zd_sv"
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$LINKER" \
  CC_aarch64_linux_android="$LINKER" \
  AR_aarch64_linux_android="$AR_BIN" \
  CARGO_TARGET_AARCH64_LINUX_ANDROID_AR="$AR_BIN" \
  RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384" \
  RUSTC_STAGE=1 \
  cargo build --release --locked --offline --target aarch64-linux-android -j 2 --bin zd_sv_lextrim_driver
)
cp "$REPO_ROOT/rust/zd_sv/target/aarch64-linux-android/release/zd_sv_lextrim_driver" \
   "$OUT/lextrim_rust"

echo "== push to device"
MSYS_NO_PATHCONV=1 adb push "$OUT/lextrim_c" /data/local/tmp/lextrim_c >/dev/null
MSYS_NO_PATHCONV=1 adb push "$OUT/lextrim_rust" /data/local/tmp/lextrim_rust >/dev/null
MSYS_NO_PATHCONV=1 MSYS_NO_PATHCONV=1 adb push "$(cygpath -m "$CORPUS" 2>/dev/null || printf %s "$CORPUS")" /data/local/tmp/lextrim_corpus.txt >/dev/null
MSYS_NO_PATHCONV=1 adb shell chmod 755 /data/local/tmp/lextrim_c /data/local/tmp/lextrim_rust

echo "== run differential"
MSYS_NO_PATHCONV=1 adb shell "/data/local/tmp/lextrim_c < /data/local/tmp/lextrim_corpus.txt" | tr -d '\r' > "$OUT/c_result.txt"
MSYS_NO_PATHCONV=1 adb shell "/data/local/tmp/lextrim_rust < /data/local/tmp/lextrim_corpus.txt" | tr -d '\r' > "$OUT/rust_result.txt"

if cmp -s "$OUT/c_result.txt" "$OUT/rust_result.txt"; then
  lines=$(wc -l < "$OUT/c_result.txt" | tr -d ' ')
  echo "LEXTRIM_DIFF_OK cases=$lines"
else
  echo "LEXTRIM_DIFF_FAIL（差异行如下）" >&2
  diff "$OUT/c_result.txt" "$OUT/rust_result.txt" >&2 || true
  exit 1
fi
