#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
# evidence before cleanup
adb -s $S shell "ps -A | grep -Ei 'zhengdao|proot|libzd_sv'" > "$E/29_final_ps.txt"
adb -s $S shell dumpsys package com.example.zhengdao.term | grep -E "versionCode=|versionName=|firstInstallTime=|lastUpdateTime=" | head -6 > "$E/29_final_pkg.txt"
adb -s $S logcat -d -t 4000 | grep -iE "libzd_sv_launch|VSEAT|ENGINE_VSEAT" | tail -20 > "$E/29_final_logcat_vseat.txt"
# guest cleanup: remove test marker & temp scripts dirs
adb -s $S shell input text 'rm%s-f%s/root/cutover_delta_marker.txt%s/workspace/cutover/out_*.txt'
sleep 0.5
adb -s $S shell input keyevent 66
sleep 1.5
adb -s $S exec-out screencap -p > "$E/29_guest_cleanup.png"
# host-side temp cleanup
adb -s $S shell "rm -rf '/sdcard/Download/证道/cutover' '/sdcard/Download/证道/e4abv2' /sdcard/cutover_ui.xml /data/local/tmp/cutover_stage"
# final read-only state
{
echo "=== $(date -Iseconds) final state ==="
echo "--- packages ---"
adb -s $S shell "pm path com.example.zhengdao.term"
adb -s $S shell "dumpsys package com.example.zhengdao.term | grep -E 'versionCode=|versionName=|firstInstallTime=|lastUpdateTime='"
echo "--- apk shot ---"
adb -s $S exec-out screencap -p > "$E/30_final_screen.png"
echo "--- rootfs original ---"
adb -s $S shell "ls -l '/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst'"
adb -s $S shell "sha256sum '/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst'"
echo "--- leftover temp dirs (expect absent) ---"
adb -s $S shell "ls -d '/sdcard/Download/证道/cutover' '/sdcard/Download/证道/e4abv2' /sdcard/cutover_ui.xml /data/local/tmp/cutover_stage 2>&1"
echo "--- ps ---"
adb -s $S shell "ps -A | grep -Ei 'zhengdao|proot|libzd_sv'"
} > "$E/30_final_state.txt" 2>&1
cat "$E/30_final_state.txt"
echo "--- ps_final ---"; cat "$E/29_final_ps.txt"
echo "--- pkg_final ---"; cat "$E/29_final_pkg.txt"
echo "--- logcat_vseat ---"; cat "$E/29_final_logcat_vseat.txt" | head -10
