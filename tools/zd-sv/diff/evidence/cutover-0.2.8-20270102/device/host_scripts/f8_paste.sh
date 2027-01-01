#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
adb -s $S shell input swipe 250 446 250 446 900
sleep 1.2
adb -s $S exec-out screencap -p > "$E/26_f8_sel_for_paste.png"
adb -s $S shell input tap 656 464
sleep 0.7
adb -s $S exec-out screencap -p > "$E/27_f8_paste_toast.png"
sleep 0.8
adb -s $S logcat -d -t 400 | grep -iE "getPrimaryClip|HnCollectCenter.*F8_DELTA|Clipboard" | tail -8 > "$E/27_f8_logcat_paste.txt"
adb -s $S shell input keyevent 66
sleep 2
adb -s $S exec-out screencap -p > "$E/28_f8_result.png"
cat "$E/27_f8_logcat_paste.txt"
echo done
