#!/usr/bin/env bash
# 证道终端第一方原型 · zd_sv App 域验证探针构建脚本（仅测试用，APK 不入仓）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 用法：bash tools/zd-sv/probe/build-probe.sh [out-dir]
# 依赖：ANDROID_SDK_ROOT/ANDROID_HOME、NDK r27（ANDROID_NDK_HOME 或 SDK/ndk/27.2.12479018）、
#       JDK（javac/jar/keytool；未设 JAVA_HOME 时尝试 Android Studio JBR）、adb 调试签名 keystore。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ZDSV_DIR="$(cd "$HERE/.." && pwd)"
REPO_ROOT="$(cd "$ZDSV_DIR/../.." && pwd)"
OUT="${1:-$HERE/out}"
KEYSTORE="${ZD_SV_KEYSTORE:-$HOME/.android/debug.keystore}"

# 第一方声明头门禁：缺失即停止构建。
bash "$ZDSV_DIR/check-declarations.sh"

HOST=""
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) HOST=windows-x86_64 ;;
  Darwin) HOST=darwin-x86_64 ;;
  *) HOST=linux-x86_64 ;;
esac

# 本地路径转 Windows 形式（Git Bash 下原生工具链需要）
host_path() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -m "$1"
  else
    printf '%s' "$1"
  fi
}

SDK="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [ -z "$SDK" ]; then
  for d in \
    "$HOME/AppData/Local/Android/Sdk" \
    "$HOME/Library/Android/sdk" \
    "$HOME/Android/Sdk"; do
    if [ -d "$d" ]; then SDK="$d"; break; fi
  done
fi
if [ -z "$SDK" ] || [ ! -d "$SDK" ]; then
  echo "找不到 Android SDK，请设置 ANDROID_SDK_ROOT 或 ANDROID_HOME" >&2
  exit 2
fi

NDK="${ANDROID_NDK_HOME:-}"
if [ -z "$NDK" ]; then
  if [ -d "$SDK/ndk/27.2.12479018" ]; then
    NDK="$SDK/ndk/27.2.12479018"
  else
    NDK="$(ls -1d "$SDK"/ndk/* 2>/dev/null | sort | tail -1 || true)"
  fi
fi
if [ -z "$NDK" ] || [ ! -d "$NDK" ]; then
  echo "找不到 Android NDK，请设置 ANDROID_NDK_HOME" >&2
  exit 2
fi
CLANG="$NDK/toolchains/llvm/prebuilt/$HOST/bin/clang"
if [ ! -x "$CLANG" ] && [ ! -f "$CLANG" ]; then
  echo "找不到 clang: $CLANG" >&2
  exit 2
fi

BT_VER="${ZD_SV_BUILD_TOOLS_VERSION:-36.0.0}"
BT="$SDK/build-tools/$BT_VER"
if [ ! -d "$BT" ]; then
  BT="$(ls -1d "$SDK"/build-tools/* 2>/dev/null | sort | tail -1 || true)"
fi
if [ -z "$BT" ] || [ ! -d "$BT" ]; then
  echo "找不到 Android build-tools" >&2
  exit 2
fi
AAPT2="$BT/aapt2"
D8="$BT/d8"
ZIPALIGN="$BT/zipalign"
APKSIGNER="$BT/apksigner"
[ -x "$AAPT2" ] || AAPT2="$AAPT2.exe"
[ -f "$D8" ] || D8="$D8.bat"
[ -x "$ZIPALIGN" ] || ZIPALIGN="$ZIPALIGN.exe"
[ -f "$APKSIGNER" ] || APKSIGNER="$APKSIGNER.bat"

ANDROID_JAR=""
for jar in "$SDK/platforms/android-36/android.jar" \
           "$SDK/platforms/android-36.0/android.jar" \
           "$SDK/platforms/android-37.0/android.jar"; do
  if [ -f "$jar" ]; then ANDROID_JAR="$jar"; break; fi
done
if [ -z "$ANDROID_JAR" ]; then
  echo "找不到 android-36/android.jar（可设置 SDK 内对应平台）" >&2
  exit 2
fi

# JDK
JDK_BIN=""
if [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/javac" -o -f "$JAVA_HOME/bin/javac.exe" ]; then
  JDK_BIN="$JAVA_HOME/bin"
elif command -v javac >/dev/null 2>&1; then
  JDK_BIN="$(dirname "$(command -v javac)")"
else
  for d in \
    "/d/Program Files/Android/Android Studio1/jbr" \
    "/c/Program Files/Android/Android Studio/jbr" \
    "$HOME/AppData/Local/Programs/Android Studio/jbr" \
    "/Applications/Android Studio.app/Contents/jbr/Contents/Home"; do
    if [ -f "$d/bin/javac" ] || [ -f "$d/bin/javac.exe" ]; then
      JDK_BIN="$d/bin"
      break
    fi
  done
fi
if [ -z "$JDK_BIN" ]; then
  echo "找不到 JDK/javac，请设置 JAVA_HOME" >&2
  exit 2
fi
JAVAC="$JDK_BIN/javac"
JAR="$JDK_BIN/jar"
[ -x "$JAVAC" ] || JAVAC="$JAVAC.exe"
[ -x "$JAR" ] || JAR="$JAR.exe"

if [ ! -f "$KEYSTORE" ]; then
  echo "找不到调试 keystore: $KEYSTORE（可用 ZD_SV_KEYSTORE 指定）" >&2
  exit 2
fi

rm -rf "$OUT"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
mkdir -p "$OUT/arm64" "$OUT/x86_64" "$OUT/build/classes" "$OUT/build/dex" \
         "$OUT/build/apkroot/lib/arm64-v8a" "$OUT/build/apkroot/lib/x86_64"

echo "== build native libs + launcher"
# M3/M4/M4.5 实现选择：默认 rust（arm64 = C+Rust 混合构建，被测）；ZD_RESOLVE_IMPL /
# ZD_EXEC_IMPL / ZD_VSEAT_IMPL 可分别置 c 构建纯 C oracle（对照/基线复现）。
# x86_64 始终构建 C oracle（设备为 arm64）。
# M5 引擎构建选择：hybrid / pure / oracle 为历史测试夹具口径（可复现 M3-M5 读数，
# 仅测试夹具，不进入 QA/生产 jniLibs）；M6a 起默认 static：
# static = 仅构建 arm64 静态内嵌 M5 纯 Rust 引擎的启动器 libzd_sv_launch.so
#          （无 libzd_sv.so、无 LD_PRELOAD、不编译任何 C zd_sv/zd_sv_launch 对象）。
ZD_ENGINE_IMPL="${ZD_ENGINE_IMPL:-static}"
ZD_RESOLVE_IMPL="${ZD_RESOLVE_IMPL:-rust}"
ZD_EXEC_IMPL="${ZD_EXEC_IMPL:-rust}"
ZD_VSEAT_IMPL="${ZD_VSEAT_IMPL:-rust}"
case "$ZD_ENGINE_IMPL" in
  static|hybrid|pure|oracle) ;;
  *) echo "ZD_ENGINE_IMPL 只支持 static|hybrid|pure|oracle（当前 $ZD_ENGINE_IMPL）" >&2; exit 2 ;;
esac
if [ "$ZD_ENGINE_IMPL" = "static" ] || [ "$ZD_ENGINE_IMPL" = "pure" ]; then
  ZD_RESOLVE_IMPL=rust; ZD_EXEC_IMPL=rust; ZD_VSEAT_IMPL=rust
fi
if [ "$ZD_ENGINE_IMPL" = "oracle" ]; then
  ZD_RESOLVE_IMPL=c; ZD_EXEC_IMPL=c; ZD_VSEAT_IMPL=c
fi
case "$ZD_RESOLVE_IMPL" in
  rust|c) ;;
  *) echo "ZD_RESOLVE_IMPL 只支持 rust|c（当前 $ZD_RESOLVE_IMPL）" >&2; exit 2 ;;
esac
case "$ZD_EXEC_IMPL" in
  rust|c) ;;
  *) echo "ZD_EXEC_IMPL 只支持 rust|c（当前 $ZD_EXEC_IMPL）" >&2; exit 2 ;;
esac
case "$ZD_VSEAT_IMPL" in
  rust|c) ;;
  *) echo "ZD_VSEAT_IMPL 只支持 rust|c（当前 $ZD_VSEAT_IMPL）" >&2; exit 2 ;;
esac
echo "== impl selectors: ZD_ENGINE_IMPL=$ZD_ENGINE_IMPL ZD_RESOLVE_IMPL=$ZD_RESOLVE_IMPL ZD_EXEC_IMPL=$ZD_EXEC_IMPL ZD_VSEAT_IMPL=$ZD_VSEAT_IMPL (arm64)"
RUST_ZDSV_A="$REPO_ROOT/rust/zd_sv/target/aarch64-linux-android/release/libzd_sv.a"
RUST_NEEDED=0
if [ "$ZD_ENGINE_IMPL" = "static" ]; then
  # M6a 生产注入/启动链：静态内嵌 M5 纯 Rust zd_sv 引擎的启动器（arm64）。
  # 不构建 libzd_sv.so、不编译 C zd_sv.c / zd_sv_launch.c。
  echo "== build embedded-engine launcher (static, arm64; no C, no LD_PRELOAD)"
  ANDROID_NDK_HOME="$NDK" bash "$ZDSV_DIR/build-embedded-launcher.sh" "$OUT/embed" libzd_sv_launch.so
  cp "$OUT/embed/libzd_sv_launch.so" "$OUT/arm64/libzd_sv_launch.so"
  rm -rf "$OUT/embed"
  ZD_RESOLVE_IMPL=rust; ZD_EXEC_IMPL=rust; ZD_VSEAT_IMPL=rust
  RUST_NEEDED=0
elif [ "$ZD_RESOLVE_IMPL" = "rust" ] || [ "$ZD_EXEC_IMPL" = "rust" ] || [ "$ZD_VSEAT_IMPL" = "rust" ]; then
  RUST_NEEDED=1
  if ! command -v cargo >/dev/null 2>&1; then
    echo "找不到 cargo（resolve/exec/vseat impl=rust 需要 Rust 工具链）" >&2
    exit 2
  fi
  mkdir -p "$OUT/.rust-tmp"
  echo "== build zd_sv Rust no_std staticlib (ffi, arm64)"
  (
    cd "$REPO_ROOT/rust/zd_sv"
    TMP="$(host_path "$OUT/.rust-tmp")" TEMP="$(host_path "$OUT/.rust-tmp")" \
    TMPDIR="$(host_path "$OUT/.rust-tmp")" \
    RUSTFLAGS="-C linker=$CLANG -C link-arg=--target=aarch64-linux-android35 -C link-arg=-Wl,-z,max-page-size=16384" \
    cargo build --lib --no-default-features --features ffi --release --offline --locked \
      --target aarch64-linux-android -j 2
  )
  if [ ! -f "$RUST_ZDSV_A" ]; then
    echo "缺少 Rust staticlib: $RUST_ZDSV_A" >&2
    exit 2
  fi
  echo "== zd_sv Rust staticlib: $(ls -l "$RUST_ZDSV_A" | awk '{print $5}') bytes"
fi
if [ "$ZD_ENGINE_IMPL" = "pure" ]; then
  # M5 纯 Rust 引擎：cdylib 直接产出 arm64 libzd_sv.so（无 C 对象/无 oracle 符号）。
  echo "== build zd_sv pure Rust cdylib (ffi,pure, arm64)"
  (
    cd "$REPO_ROOT/rust/zd_sv"
    TMP="$(host_path "$OUT/.rust-tmp")" TEMP="$(host_path "$OUT/.rust-tmp")" \
    TMPDIR="$(host_path "$OUT/.rust-tmp")" \
    # 显式 DT_NEEDED libc.so：保证 LD_PRELOAD .init_array 执行时 bionic environ 已就绪。
    RUSTFLAGS="-C linker=$CLANG -C link-arg=--target=aarch64-linux-android35 -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-as-needed -C link-arg=-lc -C link-arg=-Wl,--as-needed" \
    cargo build --lib --no-default-features --features ffi,pure --release --offline --locked \
      --target aarch64-linux-android -j 2
  )
  RUST_ZDSV_SO="$REPO_ROOT/rust/zd_sv/target/aarch64-linux-android/release/libzd_sv.so"
  if [ ! -f "$RUST_ZDSV_SO" ]; then
    echo "缺少纯 Rust cdylib: $RUST_ZDSV_SO" >&2
    exit 2
  fi
  echo "== zd_sv pure Rust cdylib: $(ls -l "$RUST_ZDSV_SO" | awk '{print $5}') bytes"
fi
for abi_target in \
  "arm64:aarch64-linux-android35" \
  "x86_64:x86_64-linux-android35"; do
  abi="${abi_target%%:*}"
  target="${abi_target#*:}"
  if [ "$ZD_ENGINE_IMPL" = "static" ] && [ "$abi" = "x86_64" ]; then
    # static 模式只构建真机 arm64（M6a 设备为 arm64）；x86_64 无内嵌引擎产物。
    continue
  fi
  if [ "$ZD_ENGINE_IMPL" = "static" ] && [ "$abi" = "arm64" ]; then
    # libzd_sv.so 与 libzd_sv_launch.so 已在上面由内嵌引擎启动器构建；仅补测试夹具。
    :
  elif [ "$abi" = "arm64" ] && [ "$ZD_ENGINE_IMPL" = "pure" ]; then
    echo "== install arm64 libzd_sv.so: pure Rust cdylib (ZD_ENGINE_IMPL=pure)"
    cp "$RUST_ZDSV_SO" "$OUT/$abi/libzd_sv.so"
  elif [ "$abi" = "arm64" ] && [ "$RUST_NEEDED" = "1" ]; then
    RUST_DEFS=""
    if [ "$ZD_RESOLVE_IMPL" = "rust" ]; then RUST_DEFS="$RUST_DEFS -DZD_RESOLVE_RUST"; fi
    if [ "$ZD_EXEC_IMPL" = "rust" ]; then RUST_DEFS="$RUST_DEFS -DZD_EXEC_RUST"; fi
    if [ "$ZD_VSEAT_IMPL" = "rust" ]; then RUST_DEFS="$RUST_DEFS -DZD_VSEAT_RUST"; fi
    echo "== link arm64 libzd_sv.so: C engine + Rust resolve=$ZD_RESOLVE_IMPL exec=$ZD_EXEC_IMPL vseat=$ZD_VSEAT_IMPL ($RUST_DEFS )"
    "$CLANG" "--target=$target" -O2 -fno-stack-protector -fno-builtin \
      -Wl,-z,max-page-size=16384 -shared -fPIC $RUST_DEFS \
      -o "$OUT/$abi/libzd_sv.so" "$ZDSV_DIR/zd_sv.c" "$RUST_ZDSV_A"
  else
    echo "== link $abi libzd_sv.so: C oracle (no ZD_RESOLVE_RUST/ZD_EXEC_RUST/ZD_VSEAT_RUST)"
    "$CLANG" "--target=$target" -O2 -fno-stack-protector -fno-builtin \
      -Wl,-z,max-page-size=16384 -shared -fPIC \
      -o "$OUT/$abi/libzd_sv.so" "$ZDSV_DIR/zd_sv.c"
  fi
  if [ "$ZD_ENGINE_IMPL" != "static" ]; then
    # 仅历史测试夹具模式（hybrid/pure/oracle）才编译 C 启动器；M6a static 模式不触碰 C。
    "$CLANG" "--target=$target" -O2 -fno-stack-protector -fno-builtin \
      -Wl,-z,max-page-size=16384 \
      -o "$OUT/$abi/libzd_sv_launch.so" "$ZDSV_DIR/zd_sv_launch.c"
  fi
  # 第 1 方静态基准夹具（复用 proot 夹具源码，仅测试包使用，不入 jniLibs）
  "$CLANG" "--target=$target" -O2 -static -pthread -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/libzd_bench.so" "$REPO_ROOT/tools/proot-fixtures/bench_proot.c"
  "$CLANG" "--target=$target" -O2 -static -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_sigtest" "$ZDSV_DIR/smoke-signals.c"
  "$CLANG" "--target=$target" -O2 -static -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_userptr_test" "$ZDSV_DIR/smoke-userptr.c"
  "$CLANG" "--target=$target" -O2 -static -pthread -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_review4_test" "$ZDSV_DIR/smoke-review4.c"
  "$CLANG" "--target=$target" -O2 -static -pthread -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_review5_test" "$ZDSV_DIR/smoke-review5.c"
  "$CLANG" "--target=$target" -O2 -static -pthread -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_review6_test" "$ZDSV_DIR/smoke-review6.c"
  # v2 热路径快速解析对抗回归（固定探针接线；仅测试二进制，不改冻结库）
  "$CLANG" "--target=$target" -O2 -static -pthread -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_hotpath_test" "$ZDSV_DIR/hotpath-adv-test.c"
  # 裸 ELF CLOEXEC 回归 helper（不链接 libc；arm64/x86_64 均编译）
  "$CLANG" "--target=$target" -O2 -nostdlib -static \
    -fno-stack-protector -fno-builtin \
    -Wl,-e,_start -Wl,-z,max-page-size=16384 -Wl,--build-id=none \
    -o "$OUT/$abi/zd_sv_cloexec_raw" "$ZDSV_DIR/smoke-cloexec-raw.c"
  # T35 A vseat 静态 guest helper（仅测试二进制；所有 tty 检查走 raw syscall）
  "$CLANG" "--target=$target" -O2 -static -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_vseat_test" "$ZDSV_DIR/smoke-vseat.c"
  # P0-1 fake-root 虚拟身份回归 helper（仅测试二进制，不入生产）
  "$CLANG" "--target=$target" -O2 -static -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_identity_test" "$ZDSV_DIR/smoke-identity.c"
  # P0-2 /proc 路径语义回归 helper（仅测试二进制，不入生产）
  "$CLANG" "--target=$target" -O2 -static -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_proc_test" "$ZDSV_DIR/smoke-proc.c"
  # P0-4 初始栈 argv 连续布局 / libuv / Node 24+26 回归 helper（仅测试二进制，不入生产）
  "$CLANG" "--target=$target" -O2 -static -s \
    -Wl,-z,max-page-size=16384 \
    -o "$OUT/$abi/zd_sv_argv_test" "$ZDSV_DIR/smoke-argv-layout.c"
done

echo "== build zd_vseat Rust host (first-party, zero third-party crates, arm64; 探针套件 feature=suite)"
HOST_CRATE="$REPO_ROOT/rust/zd_vseat"
if ! command -v cargo >/dev/null 2>&1; then
  echo "找不到 cargo（T35 A vseat host 需要 Rust 工具链）" >&2
  exit 2
fi
# 注意：NDK 的通用 clang 包装器不是 cargo 的交叉链接器；必须显式选
# aarch64-linux-android35-clang（Windows 下要 .cmd，否则 cygpath 会解析成宿主 clang.exe）。
CLANG_BIN_DIR="$(host_path "$NDK")/toolchains/llvm/prebuilt/$HOST/bin"
HOST_LINKER="$CLANG_BIN_DIR/aarch64-linux-android35-clang.cmd"
if [ ! -f "$HOST_LINKER" ]; then
  HOST_LINKER="$CLANG_BIN_DIR/clang.cmd"
fi
if [ ! -f "$HOST_LINKER" ]; then
  HOST_LINKER="$(host_path "$CLANG")"
fi
echo "== vseat host linker: $HOST_LINKER"
(
  cd "$HOST_CRATE"
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$HOST_LINKER" \
  RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384" \
  cargo build --locked --release --offline --target aarch64-linux-android --features suite
)
cp "$HOST_CRATE/target/aarch64-linux-android/release/zd_vseat_host" "$OUT/arm64/zd_vseat_host"
cp "$OUT/arm64/zd_vseat_host" "$OUT/build/apkroot/lib/arm64-v8a/libzd_vseat_host.so"

echo "== build zd_vpath Rust host (first-party, P0-3 prod-launch candidate, arm64)"
VPATH_HOST_CRATE="$ZDSV_DIR/vpath-host"
if [ ! -f "$VPATH_HOST_CRATE/Cargo.lock" ]; then
  echo "找不到 vpath-host Cargo.lock（P0-3 需要锁定依赖）" >&2
  exit 2
fi
(
  cd "$VPATH_HOST_CRATE"
  CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$HOST_LINKER" \
  RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384" \
  cargo build --locked --release --offline --target aarch64-linux-android
)
cp "$VPATH_HOST_CRATE/target/aarch64-linux-android/release/zd_vpath_host" "$OUT/arm64/zd_vpath_host"
cp "$OUT/arm64/zd_vpath_host" "$OUT/build/apkroot/lib/arm64-v8a/libzd_vpath_host.so"

cp "$OUT/arm64/libzd_sv_launch.so" "$OUT/build/apkroot/lib/arm64-v8a/libzd_sv_launch.so"
cp "$OUT/arm64/libzd_bench.so" "$OUT/build/apkroot/lib/arm64-v8a/libzd_bench.so"
if [ "$ZD_ENGINE_IMPL" != "static" ]; then
  cp "$OUT/x86_64/libzd_sv_launch.so" "$OUT/build/apkroot/lib/x86_64/libzd_sv_launch.so"
  cp "$OUT/x86_64/libzd_bench.so" "$OUT/build/apkroot/lib/x86_64/libzd_bench.so"
fi

echo "== build probe dex"
"$JAVAC" -encoding UTF-8 --release 11 -classpath "$(host_path "$ANDROID_JAR")" \
  -d "$(host_path "$OUT/build/classes")" \
  "$(host_path "$HERE/src/com/example/zdsvprobe/MainActivity.java")"
CLASS_FILES=()
while IFS= read -r -d '' f; do
  CLASS_FILES+=("$f")
done < <(find "$OUT/build/classes" -name '*.class' -print0)
"$D8" --min-api 36 --lib "$(host_path "$ANDROID_JAR")" \
  --output "$(host_path "$OUT/build/dex")" "${CLASS_FILES[@]}"

echo "== package and sign APK"
"$AAPT2" link -o "$(host_path "$OUT/build/base.apk")" \
  -I "$(host_path "$ANDROID_JAR")" \
  --manifest "$(host_path "$HERE/AndroidManifest.xml")" \
  --min-sdk-version 36 --target-sdk-version 36
cp "$OUT/build/base.apk" "$OUT/build/unsigned.apk"
cp "$OUT/build/dex/classes.dex" "$OUT/build/apkroot/classes.dex"
if command -v zip >/dev/null 2>&1; then
  (cd "$OUT/build/apkroot" && zip -qr "$(host_path "$OUT/build/unsigned.apk")" .)
else
  # jar uf 需要显式列出实际存在的 apkroot 文件（static 模式无 x86_64 库）。
  (cd "$OUT/build/apkroot" && JAR_FILES="$(find . -type f | sed 's|^\./||' | tr '\n' ' ')" && \
    "$JAR" uf "$(host_path "$OUT/build/unsigned.apk")" $JAR_FILES)
fi
"$ZIPALIGN" -f 4 "$(host_path "$OUT/build/unsigned.apk")" "$(host_path "$OUT/build/aligned.apk")"
"$APKSIGNER" sign --ks "$(host_path "$KEYSTORE")" \
  --ks-pass pass:android --key-pass pass:android \
  --ks-key-alias androiddebugkey \
  --out "$(host_path "$OUT/zdsv-probe.apk")" \
  "$(host_path "$OUT/build/aligned.apk")"

echo "== resolve/exec/vseat build identification"
echo "ZD_RESOLVE_IMPL_SELECTOR=$ZD_RESOLVE_IMPL"
echo "ZD_EXEC_IMPL_SELECTOR=$ZD_EXEC_IMPL"
echo "ZD_VSEAT_IMPL_SELECTOR=$ZD_VSEAT_IMPL"
if [ "$ZD_ENGINE_IMPL" = "static" ]; then
  echo "ZD_ENGINE_IMPL_SELECTOR=static"
  echo "ZD_ENGINE_IMPL_MARKER=$(grep -ao 'ZD_ENGINE_IMPL=[a-z0-9-]*' "$OUT/arm64/libzd_sv_launch.so" | sort -u | tr '\n' ' ')"
  echo "ZD_STATIC_LAUNCHER_BYTES=$(wc -c < "$OUT/arm64/libzd_sv_launch.so")"
  if grep -aq '_oracle_c' "$OUT/arm64/libzd_sv_launch.so"; then
    echo "ZD_ORACLE_C_SYMBOLS=PRESENT_BAD"
  else
    echo "ZD_ORACLE_C_SYMBOLS=0"
  fi
  echo "ZD_LIBZD_SV_SO_PRESENT=$([ -f "$OUT/arm64/libzd_sv.so" ] && echo 1 || echo 0)"
else
  grep -ao 'ZD_RESOLVE_IMPL=[a-z0-9-]*' "$OUT/arm64/libzd_sv.so" | sort -u || true
  grep -ao 'ZD_EXEC_IMPL=[a-z0-9-]*' "$OUT/arm64/libzd_sv.so" | sort -u || true
  grep -ao 'ZD_VSEAT_IMPL=[a-z0-9-]*' "$OUT/arm64/libzd_sv.so" | sort -u || true
fi
# 符号证据：Rust 导出 zd_rs_* 与 C oracle 保留函数 _oracle_c 是否在位。
CLANG_BIN_DIR_NM="$(dirname "$CLANG")"
if [ -f "$CLANG_BIN_DIR_NM/llvm-nm.exe" ]; then NM_BIN="$CLANG_BIN_DIR_NM/llvm-nm.exe";
elif [ -f "$CLANG_BIN_DIR_NM/llvm-nm" ]; then NM_BIN="$CLANG_BIN_DIR_NM/llvm-nm";
else NM_BIN=""; fi
if [ -n "$NM_BIN" ] && [ "$ZD_ENGINE_IMPL" != "static" ]; then
  ZD_RS_SYMS="$("$NM_BIN" --defined-only "$OUT/arm64/libzd_sv.so" 2>/dev/null | grep -c ' zd_rs_' || true)"
  ZD_ORACLE_SYMS="$("$NM_BIN" --defined-only "$OUT/arm64/libzd_sv.so" 2>/dev/null | grep -c '_oracle_c$' || true)"
  echo "ZD_RS_EXPORTED_SYMBOLS=$ZD_RS_SYMS"
  echo "ZD_ORACLE_C_SYMBOLS=$ZD_ORACLE_SYMS"
  if [ "$ZD_ENGINE_IMPL" = "pure" ]; then
    ZD_C_GLUE="$("$NM_BIN" --defined-only "$OUT/arm64/libzd_sv.so" 2>/dev/null | grep -c ' zd_c_' || true)"
    ZD_ENGINE_SELF="$("$NM_BIN" --defined-only "$OUT/arm64/libzd_sv.so" 2>/dev/null | grep -c ' zd_rs_engine_selfcheck' || true)"
    echo "ZD_ENGINE_IMPL_SELECTOR=pure"
    echo "ZD_C_GLUE_SYMBOLS=$ZD_C_GLUE"
    echo "ZD_ENGINE_SELFCHECK_SYMBOL=$ZD_ENGINE_SELF"
  fi
fi

echo "== done"
if [ "$ZD_ENGINE_IMPL" = "static" ]; then
  ls -l "$OUT/zdsv-probe.apk" "$OUT/arm64/libzd_sv_launch.so" "$OUT/arm64/libzd_bench.so" \
        "$OUT/arm64/zd_vseat_host" "$OUT/arm64/zd_vpath_host" "$OUT/arm64/zd_sv_vseat_test" \
        "$OUT/arm64/zd_sv_sigtest" "$OUT/arm64/zd_sv_hotpath_test" \
        "$OUT/arm64/zd_sv_identity_test" "$OUT/arm64/zd_sv_proc_test" "$OUT/arm64/zd_sv_argv_test"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$OUT/arm64/libzd_sv_launch.so" \
              "$OUT/arm64/zd_vseat_host" "$OUT/arm64/zd_vpath_host" "$OUT/arm64/zd_sv_vseat_test" \
              "$OUT/arm64/libzd_bench.so" \
              "$OUT/arm64/zd_sv_hotpath_test" \
              "$OUT/arm64/zd_sv_identity_test" "$OUT/arm64/zd_sv_proc_test" \
              "$OUT/arm64/zd_sv_argv_test" "$OUT/zdsv-probe.apk"
  fi
  exit 0
fi
ls -l "$OUT/zdsv-probe.apk" \
      "$OUT/arm64/libzd_sv.so" "$OUT/arm64/libzd_sv_launch.so" "$OUT/arm64/libzd_bench.so" \
      "$OUT/arm64/zd_vseat_host" "$OUT/arm64/zd_vpath_host" "$OUT/arm64/zd_sv_vseat_test" \
      "$OUT/x86_64/libzd_sv.so" "$OUT/x86_64/libzd_sv_launch.so" "$OUT/x86_64/libzd_bench.so" \
      "$OUT/arm64/zd_sv_sigtest" "$OUT/x86_64/zd_sv_sigtest" \
      "$OUT/arm64/zd_sv_hotpath_test" "$OUT/x86_64/zd_sv_hotpath_test" \
      "$OUT/arm64/zd_sv_identity_test" "$OUT/x86_64/zd_sv_identity_test" \
      "$OUT/arm64/zd_sv_proc_test" "$OUT/x86_64/zd_sv_proc_test" \
      "$OUT/arm64/zd_sv_argv_test" "$OUT/x86_64/zd_sv_argv_test"
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "$OUT/arm64/libzd_sv.so" "$OUT/x86_64/libzd_sv.so" \
            "$OUT/arm64/zd_vseat_host" "$OUT/arm64/zd_vpath_host" "$OUT/arm64/zd_sv_vseat_test" \
            "$OUT/arm64/libzd_bench.so" "$OUT/x86_64/libzd_bench.so" \
            "$OUT/arm64/zd_sv_hotpath_test" "$OUT/x86_64/zd_sv_hotpath_test" \
            "$OUT/arm64/zd_sv_identity_test" "$OUT/x86_64/zd_sv_identity_test" \
            "$OUT/arm64/zd_sv_proc_test" "$OUT/x86_64/zd_sv_proc_test" \
            "$OUT/arm64/zd_sv_argv_test" "$OUT/x86_64/zd_sv_argv_test" \
            "$OUT/zdsv-probe.apk"
fi
