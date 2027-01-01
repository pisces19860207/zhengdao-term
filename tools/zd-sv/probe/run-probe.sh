#!/usr/bin/env bash
# 证道终端第一方原型 · zd_sv App 域真机/模拟器一键复验脚本
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 用法：ANDROID_SERIAL=<serial> bash tools/zd-sv/probe/run-probe.sh [out-dir]
# 流程：构建探针 APK（M6a 默认 ZD_ENGINE_IMPL=static：引擎静态内嵌启动器，无 LD_PRELOAD）-> 安装探针 -> 部署 smoke 脚本 ->
#       在 App 进程域触发 MainActivity -> 轮询 files/app_result.txt -> 校验标记并取回本地。
# 前置：设备已安装过 com.example.zdsvprobe（或允许 adb install 更新），
#       app files/rootfs 已存在（arm64 完整 Debian rootfs 或 x86_64 16KB 最小 rootfs）。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ZDSV_DIR="$(cd "$HERE/.." && pwd)"
OUT="${1:-$HERE/out}"
PKG="com.example.zdsvprobe"

host_path() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -m "$1"
  else
    printf '%s' "$1"
  fi
}

# 定位 adb
ADB="${ADB:-}"
if [ -z "$ADB" ] || [ ! -x "$ADB" ] && [ ! -f "$ADB" ]; then
  if command -v adb >/dev/null 2>&1; then
    ADB="$(command -v adb)"
  else
    for d in "${ANDROID_SDK_ROOT:-}" "${ANDROID_HOME:-}" \
             "$HOME/AppData/Local/Android/Sdk" "$HOME/Android/Sdk" "$HOME/Library/Android/sdk"; do
      if [ -n "$d" ] && [ -f "$d/platform-tools/adb" ]; then
        ADB="$d/platform-tools/adb"
        break
      elif [ -n "$d" ] && [ -f "$d/platform-tools/adb.exe" ]; then
        ADB="$d/platform-tools/adb.exe"
        break
      fi
    done
  fi
fi
if [ -z "$ADB" ] || { [ ! -x "$ADB" ] && [ ! -f "$ADB" ]; }; then
  echo "找不到 adb，请设置 ADB 或 ANDROID_SDK_ROOT" >&2
  exit 2
fi

SERIAL="${ANDROID_SERIAL:-}"
adb_() {
  if [ -n "$SERIAL" ]; then
    MSYS_NO_PATHCONV=1 "$ADB" -s "$SERIAL" "$@"
  else
    MSYS_NO_PATHCONV=1 "$ADB" "$@"
  fi
}

echo "== build probe from HEAD source"
ZD_ENGINE_IMPL="${ZD_ENGINE_IMPL:-static}"
export ZD_ENGINE_IMPL
bash "$HERE/build-probe.sh" "$OUT"
# M6a 静态内嵌引擎通道：无 LD_PRELOAD、无 files/libzd_sv.so；探针以 zd_static=true 运行。
STATIC_MODE=0
if [ "$ZD_ENGINE_IMPL" = "static" ]; then STATIC_MODE=1; fi

if [ -z "$SERIAL" ]; then
  mapfile -t DEVICES < <(adb_ devices | awk 'NR>1 && $2=="device" {print $1}')
  if [ "${#DEVICES[@]}" -eq 0 ]; then
    echo "没有在线 adb 设备" >&2
    exit 2
  elif [ "${#DEVICES[@]}" -gt 1 ]; then
    echo "检测到多台设备，请用 ANDROID_SERIAL 指定: ${DEVICES[*]}" >&2
    exit 2
  fi
  SERIAL="${DEVICES[0]}"
fi
echo "== device: $SERIAL"

ABI_RAW="$(adb_ shell getprop ro.product.cpu.abi | tr -d '\r\n')"
case "$ABI_RAW" in
  arm64*) ABI=arm64 ;;
  x86_64*) ABI=x86_64 ;;
  *) echo "不支持的设备 ABI: $ABI_RAW" >&2; exit 2 ;;
esac
PAGE_SIZE="$(adb_ shell getconf PAGE_SIZE | tr -d '\r\n' || true)"
echo "== abi=$ABI page_size=$PAGE_SIZE"

echo "== install probe APK"
adb_ install -r "$(host_path "$OUT/zdsv-probe.apk")" >/dev/null

STAGE="/data/local/tmp/zdsv-probe-stage"
adb_ shell "rm -rf $STAGE && mkdir -p $STAGE"
if [ "$STATIC_MODE" = "0" ]; then
  adb_ push "$(host_path "$OUT/$ABI/libzd_sv.so")" "$STAGE/libzd_sv.so" >/dev/null
fi
adb_ push "$(host_path "$OUT/$ABI/zd_sv_sigtest")" "$STAGE/zd_sv_sigtest" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_userptr_test")" "$STAGE/zd_sv_userptr_test" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_review4_test")" "$STAGE/zd_sv_review4_test" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_review5_test")" "$STAGE/zd_sv_review5_test" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_review6_test")" "$STAGE/zd_sv_review6_test" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_hotpath_test")" "$STAGE/zd_sv_hotpath_test" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_cloexec_raw")" "$STAGE/zd_sv_cloexec_raw" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_vseat_test")" "$STAGE/zd_sv_vseat_test" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_identity_test")" "$STAGE/zd_sv_identity_test" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_proc_test")" "$STAGE/zd_sv_proc_test" >/dev/null
adb_ push "$(host_path "$OUT/$ABI/zd_sv_argv_test")" "$STAGE/zd_sv_argv_test" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-debian.sh")" "$STAGE/smoke-debian.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-full.sh")" "$STAGE/smoke-full.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-mt.sh")" "$STAGE/smoke-mt.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-exec.sh")" "$STAGE/smoke-exec.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-gaps.sh")" "$STAGE/smoke-gaps.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-install.sh")" "$STAGE/smoke-install.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-paths.sh")" "$STAGE/smoke-paths.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-pathfuzz.sh")" "$STAGE/smoke-pathfuzz.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-policy.sh")" "$STAGE/smoke-policy.sh" >/dev/null
adb_ push "$(host_path "$ZDSV_DIR/smoke-vpath-prod-launch.sh")" "$STAGE/smoke-vpath-prod-launch.sh" >/dev/null
adb_ shell "chmod 644 $STAGE/*"

echo "== deploy lib + smoke scripts into app files"
# M6a：static 模式不部署 libzd_sv.so（引擎静态内嵌在探针 APK 的启动器中），
# 并先清理历史残留，随后断言 files/libzd_sv.so 不存在；非 static 为原 LD_PRELOAD 夹具通道。
if [ "$STATIC_MODE" = "1" ]; then
  adb_ shell "run-as $PKG sh -c 'rm -f files/libzd_sv.so && \
  mkdir -p files/rootfs/tmp && \
  cat $STAGE/zd_sv_sigtest > files/rootfs/tmp/zd_sv_sigtest && \
  chmod 755 files/rootfs/tmp/zd_sv_sigtest && \
  cat $STAGE/zd_sv_userptr_test > files/rootfs/tmp/zd_sv_userptr_test && \
  chmod 755 files/rootfs/tmp/zd_sv_userptr_test && \
  cat $STAGE/zd_sv_review4_test > files/rootfs/tmp/zd_sv_review4_test && \
  chmod 755 files/rootfs/tmp/zd_sv_review4_test && \
  cat $STAGE/zd_sv_review5_test > files/rootfs/tmp/zd_sv_review5_test && \
  chmod 755 files/rootfs/tmp/zd_sv_review5_test && \
  cat $STAGE/zd_sv_review6_test > files/rootfs/tmp/zd_sv_review6_test && \
  chmod 755 files/rootfs/tmp/zd_sv_review6_test && \
  cat $STAGE/zd_sv_hotpath_test > files/rootfs/tmp/zd_sv_hotpath_test && \
  chmod 755 files/rootfs/tmp/zd_sv_hotpath_test && \
  cat $STAGE/zd_sv_cloexec_raw > files/rootfs/tmp/zd_sv_cloexec_raw && \
  chmod 755 files/rootfs/tmp/zd_sv_cloexec_raw && \
  cat $STAGE/zd_sv_vseat_test > files/rootfs/tmp/zd_sv_vseat_test && \
  chmod 755 files/rootfs/tmp/zd_sv_vseat_test && \
  cat $STAGE/zd_sv_identity_test > files/rootfs/tmp/zd_sv_identity_test && \
  chmod 755 files/rootfs/tmp/zd_sv_identity_test && \
  cat $STAGE/zd_sv_proc_test > files/rootfs/tmp/zd_sv_proc_test && \
  chmod 755 files/rootfs/tmp/zd_sv_proc_test && \
  cat $STAGE/zd_sv_argv_test > files/rootfs/tmp/zd_sv_argv_test && \
  chmod 755 files/rootfs/tmp/zd_sv_argv_test && \
  cat $STAGE/smoke-debian.sh > files/rootfs/tmp/zd_sv_smoke.sh && \
  cat $STAGE/smoke-full.sh > files/rootfs/tmp/zd_sv_smoke_full.sh && \
  cat $STAGE/smoke-mt.sh > files/rootfs/tmp/zd_sv_smoke_mt.sh && \
  cat $STAGE/smoke-exec.sh > files/rootfs/tmp/zd_sv_smoke_exec.sh && \
  cat $STAGE/smoke-gaps.sh > files/rootfs/tmp/zd_sv_smoke_gaps.sh && \
  cat $STAGE/smoke-install.sh > files/rootfs/tmp/zd_sv_smoke_install.sh && \
  cat $STAGE/smoke-paths.sh > files/rootfs/tmp/zd_sv_smoke_paths.sh && \
  cat $STAGE/smoke-pathfuzz.sh > files/rootfs/tmp/zd_sv_smoke_pathfuzz.sh && \
  cat $STAGE/smoke-policy.sh > files/rootfs/tmp/zd_sv_smoke_policy.sh && \
  cat $STAGE/smoke-vpath-prod-launch.sh > files/rootfs/tmp/zd_sv_vpath_prod_suite.sh && \
  chmod 755 files/rootfs/tmp/zd_sv_vpath_prod_suite.sh && \
  rm -f files/app_result.txt files/zd_vseat_seat.bin'"
  adb_ shell "run-as $PKG sh -c 'test ! -e files/libzd_sv.so && echo STATIC_NO_PRELOAD_SO_OK'" | tr -d '\r'
else
adb_ shell "run-as $PKG sh -c 'cat $STAGE/libzd_sv.so > files/libzd_sv.so && \
  mkdir -p files/rootfs/tmp && \
  cat $STAGE/zd_sv_sigtest > files/rootfs/tmp/zd_sv_sigtest && \
  chmod 755 files/rootfs/tmp/zd_sv_sigtest && \
  cat $STAGE/zd_sv_userptr_test > files/rootfs/tmp/zd_sv_userptr_test && \
  chmod 755 files/rootfs/tmp/zd_sv_userptr_test && \
  cat $STAGE/zd_sv_review4_test > files/rootfs/tmp/zd_sv_review4_test && \
  chmod 755 files/rootfs/tmp/zd_sv_review4_test && \
  cat $STAGE/zd_sv_review5_test > files/rootfs/tmp/zd_sv_review5_test && \
  chmod 755 files/rootfs/tmp/zd_sv_review5_test && \
  cat $STAGE/zd_sv_review6_test > files/rootfs/tmp/zd_sv_review6_test && \
  chmod 755 files/rootfs/tmp/zd_sv_review6_test && \
  cat $STAGE/zd_sv_hotpath_test > files/rootfs/tmp/zd_sv_hotpath_test && \
  chmod 755 files/rootfs/tmp/zd_sv_hotpath_test && \
  cat $STAGE/zd_sv_cloexec_raw > files/rootfs/tmp/zd_sv_cloexec_raw && \
  chmod 755 files/rootfs/tmp/zd_sv_cloexec_raw && \
  cat $STAGE/zd_sv_vseat_test > files/rootfs/tmp/zd_sv_vseat_test && \
  chmod 755 files/rootfs/tmp/zd_sv_vseat_test && \
  cat $STAGE/zd_sv_identity_test > files/rootfs/tmp/zd_sv_identity_test && \
  chmod 755 files/rootfs/tmp/zd_sv_identity_test && \
  cat $STAGE/zd_sv_proc_test > files/rootfs/tmp/zd_sv_proc_test && \
  chmod 755 files/rootfs/tmp/zd_sv_proc_test && \
  cat $STAGE/zd_sv_argv_test > files/rootfs/tmp/zd_sv_argv_test && \
  chmod 755 files/rootfs/tmp/zd_sv_argv_test && \
  cat $STAGE/smoke-debian.sh > files/rootfs/tmp/zd_sv_smoke.sh && \
  cat $STAGE/smoke-full.sh > files/rootfs/tmp/zd_sv_smoke_full.sh && \
  cat $STAGE/smoke-mt.sh > files/rootfs/tmp/zd_sv_smoke_mt.sh && \
  cat $STAGE/smoke-exec.sh > files/rootfs/tmp/zd_sv_smoke_exec.sh && \
  cat $STAGE/smoke-gaps.sh > files/rootfs/tmp/zd_sv_smoke_gaps.sh && \
  cat $STAGE/smoke-install.sh > files/rootfs/tmp/zd_sv_smoke_install.sh && \
  cat $STAGE/smoke-paths.sh > files/rootfs/tmp/zd_sv_smoke_paths.sh && \
  cat $STAGE/smoke-pathfuzz.sh > files/rootfs/tmp/zd_sv_smoke_pathfuzz.sh && \
  cat $STAGE/smoke-policy.sh > files/rootfs/tmp/zd_sv_smoke_policy.sh && \
  cat $STAGE/smoke-vpath-prod-launch.sh > files/rootfs/tmp/zd_sv_vpath_prod_suite.sh && \
  chmod 755 files/rootfs/tmp/zd_sv_vpath_prod_suite.sh && \
  rm -f files/app_result.txt files/zd_vseat_seat.bin'"
adb_ shell "run-as $PKG sha256sum files/libzd_sv.so" | tr -d '\r'
fi
HOTPATH_DEPLOY_CHECK="$(adb_ shell "run-as $PKG sh -c 'test -x files/rootfs/tmp/zd_sv_hotpath_test && echo HOTPATH_TEST_DEPLOY_OK'" | tr -d '\r')"
if [ "$HOTPATH_DEPLOY_CHECK" != "HOTPATH_TEST_DEPLOY_OK" ]; then
  echo "hotpath 测试二进制未部署到位" >&2
  exit 1
fi
echo "== hotpath test deployed: files/rootfs/tmp/zd_sv_hotpath_test"
CLOEXEC_DEPLOY_CHECK="$(adb_ shell "run-as $PKG sh -c 'test -x files/rootfs/tmp/zd_sv_cloexec_raw && echo CLOEXEC_RAW_DEPLOY_OK'" | tr -d '\r')"
if [ "$CLOEXEC_DEPLOY_CHECK" != "CLOEXEC_RAW_DEPLOY_OK" ]; then
  echo "cloexec 裸 helper 未部署到位" >&2
  exit 1
fi
echo "== cloexec raw helper deployed: files/rootfs/tmp/zd_sv_cloexec_raw"
ZD_VSEAT_DEPLOY_CHECK="$(adb_ shell "run-as $PKG sh -c 'test -x files/rootfs/tmp/zd_sv_vseat_test && echo ZD_VSEAT_TEST_DEPLOY_OK'" | tr -d '\r')"
if [ "$ZD_VSEAT_DEPLOY_CHECK" != "ZD_VSEAT_TEST_DEPLOY_OK" ]; then
  echo "vseat 测试二进制未部署到位" >&2
  exit 1
fi
echo "== vseat test deployed: files/rootfs/tmp/zd_sv_vseat_test"
IDENTITY_DEPLOY_CHECK="$(adb_ shell "run-as $PKG sh -c 'test -x files/rootfs/tmp/zd_sv_identity_test && echo IDENTITY_TEST_DEPLOY_OK'" | tr -d '\r')"
if [ "$IDENTITY_DEPLOY_CHECK" != "IDENTITY_TEST_DEPLOY_OK" ]; then
  echo "identity 测试二进制未部署到位" >&2
  exit 1
fi
echo "== identity test deployed: files/rootfs/tmp/zd_sv_identity_test"
PROC_DEPLOY_CHECK="$(adb_ shell "run-as $PKG sh -c 'test -x files/rootfs/tmp/zd_sv_proc_test && echo PROC_TEST_DEPLOY_OK'" | tr -d '\r')"
if [ "$PROC_DEPLOY_CHECK" != "PROC_TEST_DEPLOY_OK" ]; then
  echo "proc 测试二进制未部署到位" >&2
  exit 1
fi
echo "== proc test deployed: files/rootfs/tmp/zd_sv_proc_test"
ARGV_DEPLOY_CHECK="$(adb_ shell "run-as $PKG sh -c 'test -x files/rootfs/tmp/zd_sv_argv_test && echo ARGV_TEST_DEPLOY_OK'" | tr -d '\r')"
if [ "$ARGV_DEPLOY_CHECK" != "ARGV_TEST_DEPLOY_OK" ]; then
  echo "argv 测试二进制未部署到位" >&2
  exit 1
fi
echo "== argv test deployed: files/rootfs/tmp/zd_sv_argv_test"
VPATH_SUITE_DEPLOY_CHECK="$(adb_ shell "run-as $PKG sh -c 'test -x files/rootfs/tmp/zd_sv_vpath_prod_suite.sh && echo VPATH_SUITE_DEPLOY_OK'" | tr -d '\r')"
if [ "$VPATH_SUITE_DEPLOY_CHECK" != "VPATH_SUITE_DEPLOY_OK" ]; then
  echo "vpath P0-3 工具链套件未部署到位" >&2
  exit 1
fi
echo "== vpath P0-3 suite deployed: files/rootfs/tmp/zd_sv_vpath_prod_suite.sh"

adb_ logcat -c >/dev/null 2>&1 || true
if [ "$STATIC_MODE" = "1" ]; then
  adb_ shell "am force-stop $PKG; sleep 1; am start -n $PKG/.MainActivity --ez zd_static true" >/dev/null
else
  adb_ shell "am force-stop $PKG; sleep 1; am start -n $PKG/.MainActivity" >/dev/null
fi

echo "== wait for probe result (timeout 1800s)"
RESULT=""
for _ in $(seq 1 900); do
  RESULT="$(adb_ shell "run-as $PKG sh -c 'cat files/app_result.txt 2>/dev/null'" | tr -d '\r' || true)"
  if printf '%s\n' "$RESULT" | grep -q '^PROBE_DONE=1$'; then
    break
  fi
  sleep 2
done

printf '%s\n' "$RESULT" > "$OUT/app_result.txt"
adb_ shell "rm -rf $STAGE" >/dev/null 2>&1 || true

if ! printf '%s\n' "$RESULT" | grep -q '^PROBE_DONE=1$'; then
  echo "探针超时，当前结果:" >&2
  printf '%s\n' "$RESULT" >&2
  adb_ shell "am force-stop $PKG" >/dev/null 2>&1 || true
  exit 1
fi

echo "== result (saved to $OUT/app_result.txt)"
printf '%s\n' "$RESULT"

if [ "$ABI" = "arm64" ]; then
  for marker in ZD_SV_DEBIAN_SMOKE_OK ZD_SV_FULL_ROOTFS_SMOKE_OK ZD_SV_MT_SMOKE_OK ZD_SV_EXEC_SMOKE_OK SET_ROBUST_LIST_ABI_OK EXEC_AT_RANDOM_FRESH_OK EXEC_MODE_CHECK_OK ZD_SV_GAPS_SMOKE_OK ZD_SV_INSTALL_SMOKE_OK ZD_SV_PATHS_SMOKE_OK BINDS_OPENAT2_ROOT_EXDEV_OK ZD_SV_FD_META_OK ZD_SV_PATHFUZZ_SMOKE_OK BLOCK_IO_URING_SETUP_OK BLOCK_IO_URING_ENTER_OK ZD_SV_PIDFD_GETFD_DENIED ZD_SV_PROC_FD_VARIANT_OK ZD_SV_PROC_FD_VIEW_OK ZD_SV_POLICY_SMOKE_OK ZD_SV_REVIEW4_REGRESS_OK ZD_SV_CLOEXEC_RAW_OK ZD_SV_REVIEW5_REGRESS_OK ZD_SV_REVIEW6_REGRESS_OK P2E_BIND_PEER_OK HOTPATH_ADV_OK HOTPATH_ADV_FAILS=0 ZD_SV_HOTPATH_REGRESS_OK ZD_VSEAT_T35A_BATCH1_OK ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK ZD_VSEAT_HOST_SURVIVED_OK ZD_VSEAT_STATIC_RAW_OK ZD_VSEAT_TTY_IDENTITY_OK ZD_VSEAT_EXEC_SEAT_OK ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK ZD_VSEAT_BASH_I_OK ZD_VSEAT_DASH_I_OK ZD_VSEAT_INTR_OK ZD_VSEAT_JOBS_OK ZD_VSEAT_WINCH_OK ZD_VSEAT_READ_LINE_OK ZD_VSEAT_CLOSE_RANGE_EXEC_OK ZD_VSEAT_PY_SUBPROCESS_OK ZD_VSEAT_SEAT_FD_HIDDEN_OK ZD_VSEAT_T35A_B2_OK ZD_VSEAT_T35A_B2_HARD_GATE_OK ZD_VSEAT_B2_TERMIOS_ROUNDTRIP_OK ZD_VSEAT_B2_TERMIOS_EDIT_OK ZD_VSEAT_B2_VMIN_VTIME_OK ZD_VSEAT_B2_VEOF_OK ZD_VSEAT_B2_SIGNALS_OK ZD_VSEAT_B2_JOB_CONTROL_OK ZD_VSEAT_B2_SIGTTIN_OK ZD_VSEAT_B2_SIGTTOU_TOSTOP_OK ZD_VSEAT_B2_BG_TCSETPGRP_OK ZD_VSEAT_B2_TUI_WATCH_OK ZD_VSEAT_B2_TUI_LESS_OK ZD_VSEAT_T35A_B3_OK ZD_VSEAT_T35A_B3_HARD_GATE_OK ZD_VSEAT_B3_SESSION_CTTY_OK ZD_VSEAT_B3_VEOF_MULTI_OK ZD_VSEAT_B3_READV_SEMANTICS_OK ZD_VSEAT_T35A_B4_OK ZD_VSEAT_T35A_B4_HARD_GATE_OK ZD_VSEAT_B4_EOF_ACK_FAULT_OK ZD_VSEAT_B4_SEAT_LOST_RW_OK ZD_VSEAT_B4_FD900_PASSTHROUGH_OK ZD_VSEAT_B4_ECHONL_OK ZD_VSEAT_B4_NOFLSH_OK ZD_VSEAT_B4_SIGTTIN_IGNORE_BLOCK_OK ZD_VSEAT_B4_READV_EDGES_OK ZD_VSEAT_B4_VTIME_RACE_OK ZD_VSEAT_B4_VTIME_FIRST_BYTE_OK ZD_VSEAT_B4_SIGNALS_OWNERSHIP_OK ZD_VSEAT_B4_PREEXEC_PUBLISH_OK ZD_VSEAT_B4_HOST_EOF_PUBLISH_FAIL_OK ZD_VSEAT_T35A_PARITY_P0_OK ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_OK ZD_VSEAT_P0_TERMIOS_DEFAULT_OK ZD_VSEAT_P0_TCFLSH_INQ_OK ZD_VSEAT_P0_TCFLSH_OUT_OK ZD_VSEAT_P0_TCSBRK_OK ZD_VSEAT_P0_TCXONC_OK ZD_VSEAT_P0_NONBLOCK_OK ZD_VSEAT_P0_POLL_EPOLL_OK ZD_VSEAT_P0_OUTPUT_QUEUE_OK ZD_VSEAT_P0_PROCESS_GROUP_OK ZD_VSEAT_T35A_P0S_SPLIT_OK ZD_VSEAT_T35A_P0S_SPLIT_HARD_GATE_OK ZD_VSEAT_P0S_SPLIT_ISOLATION_OK ZD_VSEAT_P0S_SPLIT_LIFECYCLE_OK ZD_VSEAT_P0S_SPLIT_ERRORS_OK ZD_VSEAT_T35A_P0S_CLOSEOUT_OK ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_OK ZD_VSEAT_P0S_CLOSEOUT_GUARDS_OK ZD_VSEAT_P0S_RESTART_OK ALL_EXIT_OK=1 ZD_SV_IDENTITY_FAKE_OK ZD_SV_IDENTITY_OFF_OK ZD_SV_IDENTITY_OK ZD_SV_PROC_P0_2_OK ZD_SV_PROC_P0_2_FAILS=0 ZD_SV_ARGV_LAYOUT_OK ZD_SV_ARGV_LAYOUT_FAILS=0 ZD_SV_ARGV_NODE_FAILS=0 ZD_SV_ARGV_NODE24_TITLE_OK ZD_SV_ARGV_NODE24_NPM_OK ZD_SV_ARGV_NODE24_NPX_OK ZD_SV_ARGV_NODE26_TITLE_OK ZD_SV_ARGV_NODE26_NPM_OK ZD_SV_ARGV_NODE26_NPX_OK ZD_SV_ARGV_NODE_OK ZD_SV_ARGV_P0_4_OK ZD_VPATH_P0_3_PLAN_OK ZD_VPATH_P0_3_SUITE_OK ZD_VPATH_P0_3_TOOLCHAIN_OK ZD_VPATH_P0_3_GAPS_RECORDED=1 ZD_VPATH_P0_3_NODE24_PROCESS_TITLE_OK ZD_VPATH_P0_3_NODE26_PROCESS_TITLE_OK ZD_VPATH_P0_3_NODE24_DIRECT_NPX_OK ZD_VPATH_P0_3_NODE26_DIRECT_NPX_OK ZD_VPATH_P0_3_NODE24_TITLE_OK ZD_VPATH_P0_3_NODE24_NPM_OK ZD_VPATH_P0_3_NODE24_NPX_OK ZD_VPATH_P0_3_NODE26_TITLE_OK ZD_VPATH_P0_3_NODE26_NPM_OK ZD_VPATH_P0_3_NODE26_NPX_OK ZD_VPATH_P0_3_NPM_INSTALL_OK ZD_VPATH_P0_3_PYTHON_OK ZD_VPATH_P0_3_UV_OK ZD_VPATH_P0_3_GIT_OK ZD_VPATH_P0_3_DPKG_DATA_INSTALL_OK ZD_VPATH_P0_3_APT_SIM_OK ZD_SV_VPATH_PROD_SUITE_OK ZD_VPATH_P0_3_EXIT_CODE_OK ZD_VPATH_P0_3_SIGNAL_OK ZD_VPATH_P0_3_CLEANUP_OK ZD_VPATH_P0_3_TIMEOUT_OK ZD_VPATH_P0_3_PERSIST_OK ZD_VPATH_P0_3_LOGIN_SHELL_OK ZD_VPATH_P0_3_HARD_GATE_OK ZD_VPATH_P0_3_ALL_OK; do
    if ! grep -qF -- "$marker" "$OUT/app_result.txt"; then
      echo "缺少标记: $marker" >&2
      exit 1
    fi
  done
  if ! grep -qE '^SMOKE_INSTALL_POSTINST_(OK|UNVERIFIED)$' "$OUT/app_result.txt"; then
    echo "缺少标记: SMOKE_INSTALL_POSTINST_OK 或 SMOKE_INSTALL_POSTINST_UNVERIFIED" >&2
    exit 1
  fi
  HOTPATH_CHECKS="$(printf '%s\n' "$RESULT" | sed -n 's/^HOTPATH_ADV_CHECKS=\([0-9][0-9]*\)$/\1/p' | tail -n 1)"
  if [ -z "$HOTPATH_CHECKS" ] || [ "$HOTPATH_CHECKS" -lt 1019 ]; then
    echo "缺少或不足的标记: HOTPATH_ADV_CHECKS>=1019 (got '${HOTPATH_CHECKS:-none}')" >&2
    exit 1
  fi
  HOTPATH_MT_CHECKS="$(printf '%s\n' "$RESULT" | sed -n 's/^HOTPATH_MT checks=\([0-9][0-9]*\) fails=0$/\1/p' | tail -n 1)"
  if [ -z "$HOTPATH_MT_CHECKS" ] || [ "$HOTPATH_MT_CHECKS" -lt 960 ]; then
    echo "缺少或不足的标记: HOTPATH_MT checks>=960 fails=0 (got '${HOTPATH_MT_CHECKS:-none}')" >&2
    exit 1
  fi
  PROC_P0_2_CHECKS="$(printf '%s\n' "$RESULT" | sed -n 's/^ZD_SV_PROC_P0_2_CHECKS=\([0-9][0-9]*\)$/\1/p' | tail -n 1)"
  if [ -z "$PROC_P0_2_CHECKS" ] || [ "$PROC_P0_2_CHECKS" -lt 53 ]; then
    echo "缺少或不足的标记: ZD_SV_PROC_P0_2_CHECKS>=53 (got '${PROC_P0_2_CHECKS:-none}')" >&2
    exit 1
  fi
  ARGV_LAYOUT_CHECKS="$(printf '%s\n' "$RESULT" | sed -n 's/^ZD_SV_ARGV_LAYOUT_CHECKS=\([0-9][0-9]*\)$/\1/p' | tail -n 1)"
  if [ -z "$ARGV_LAYOUT_CHECKS" ] || [ "$ARGV_LAYOUT_CHECKS" -lt 55 ]; then
    echo "缺少或不足的标记: ZD_SV_ARGV_LAYOUT_CHECKS>=55 (got '${ARGV_LAYOUT_CHECKS:-none}')" >&2
    exit 1
  fi
  ARGV_NODE_CHECKS="$(printf '%s\n' "$RESULT" | sed -n 's/^ZD_SV_ARGV_NODE_CHECKS=\([0-9][0-9]*\)$/\1/p' | tail -n 1)"
  if [ -z "$ARGV_NODE_CHECKS" ] || [ "$ARGV_NODE_CHECKS" -lt 10 ]; then
    echo "缺少或不足的标记: ZD_SV_ARGV_NODE_CHECKS>=10 (got '${ARGV_NODE_CHECKS:-none}')" >&2
    exit 1
  fi
  if ! grep -qE '^NODE24_VERSION=v24\.' "$OUT/app_result.txt"; then
    echo "缺少或版本不符: ^NODE24_VERSION=v24\." >&2
    exit 1
  fi
  if ! grep -qE '^NODE26_VERSION=v26\.' "$OUT/app_result.txt"; then
    echo "缺少或版本不符: ^NODE26_VERSION=v26\." >&2
    exit 1
  fi
  # M6a：static 内嵌链不写 LD_PRELOAD，plan env 由 18 降为 17（其余字段不变）。
  EXPECT_PLAN_ENV_COUNT=18
  if [ "$STATIC_MODE" = "1" ]; then EXPECT_PLAN_ENV_COUNT=17; fi
  for marker in "ZD_VPATH_P0_3_PLAN_ENV_COUNT=$EXPECT_PLAN_ENV_COUNT" 'ZD_VPATH_P0_3_PLAN_BINDS_COUNT=7' 'ZD_VPATH_P0_3_PLAN_MEM_LIMIT_MB=' 'ZD_VPATH_P0_3_GAPS_RECORDED=1'; do
    if ! grep -qF -- "$marker" "$OUT/app_result.txt"; then
      echo "缺少标记: $marker" >&2
      exit 1
    fi
  done
  if ! grep -qE '^ZD_VPATH_P0_3_NODE24_VERSION=v24\.' "$OUT/app_result.txt"; then
    echo "缺少或版本不符: ^ZD_VPATH_P0_3_NODE24_VERSION=v24\." >&2
    exit 1
  fi
  if ! grep -qE '^ZD_VPATH_P0_3_NODE26_VERSION=v26\.' "$OUT/app_result.txt"; then
    echo "缺少或版本不符: ^ZD_VPATH_P0_3_NODE26_VERSION=v26\." >&2
    exit 1
  fi
  if ! grep -qE '^ZD_VPATH_P0_3_PYTHON_VERSION=Python 3\.(1[3-9]|[2-9][0-9])\.' "$OUT/app_result.txt"; then
    echo "缺少或版本不符: ^ZD_VPATH_P0_3_PYTHON_VERSION=Python 3.13+" >&2
    exit 1
  fi
  if ! grep -qE '^ZD_VPATH_P0_3_AGENT_CLI=' "$OUT/app_result.txt"; then
    echo "缺少标记: ^ZD_VPATH_P0_3_AGENT_CLI=" >&2
    exit 1
  fi
  if ! grep -qE '^ZD_VPATH_P0_3_BG_STOPPED=1$' "$OUT/app_result.txt"; then
    echo "缺少标记: ^ZD_VPATH_P0_3_BG_STOPPED=1$" >&2
    exit 1
  fi
else
  for marker in 'SMOKE16_EXIT=0' 'TARGET16_EXIT=0'; do
    if ! grep -qF -- "$marker" "$OUT/app_result.txt"; then
      echo "缺少标记: $marker" >&2
      exit 1
    fi
  done
fi
echo "ZD_SV_APP_DOMAIN_PROBE_OK"
