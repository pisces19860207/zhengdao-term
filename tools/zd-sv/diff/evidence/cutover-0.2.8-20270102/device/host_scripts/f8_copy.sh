#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
adb -s $S logcat -c
adb -s $S shell input tap 467 464
sleep 0.6
adb -s $S exec-out screencap -p > "$E/22_f8_copy_toast.png"
sleep 0.8
adb -s $S logcat -d -t 400 | grep -iE "setPrimaryClip|getPrimaryClip|zhengdao" | tail -20 > "$E/22_f8_logcat_copy.txt"
cat "$E/22_f8_logcat_copy.txt"
echo "--- type echo space ---"
adb -s $S shell input text 'echo%s'
sleep 1
adb -s $S exec-out screencap -p > "$E/23_f8_typed_echo.png"
