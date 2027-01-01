#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
adb -s $S shell input swipe 250 446 250 446 900
sleep 1.2
adb -s $S exec-out screencap -p > "$E/24_f8_sel2.png"
adb -s $S shell "uiautomator dump /sdcard/cutover_ui.xml" >/dev/null 2>&1
adb -s $S exec-out cat /sdcard/cutover_ui.xml > "$E/24_f8_sel2_ui.xml"
grep -o 'text="复制"[^>]*bounds="[^"]*"' "$E/24_f8_sel2_ui.xml" | head -3
adb -s $S shell input tap 467 464
sleep 0.6
adb -s $S exec-out screencap -p > "$E/25_f8_copy2_toast.png"
sleep 0.8
adb -s $S logcat -d -t 600 | grep -iE "Clipboard|PrimaryClip|com.example.zhengdao.term" | tail -15 > "$E/25_f8_logcat.txt"
cat "$E/25_f8_logcat.txt"
