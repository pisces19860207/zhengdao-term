#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
adb -s $S shell input text 'clear'
sleep 0.4
adb -s $S shell input keyevent 66
sleep 1.5
adb -s $S shell input text 'echo%sF8_DELTA_CHECK'
sleep 0.4
adb -s $S shell input keyevent 66
sleep 2
adb -s $S exec-out screencap -p > "$E/17_028_f8_pre.png"
echo done
