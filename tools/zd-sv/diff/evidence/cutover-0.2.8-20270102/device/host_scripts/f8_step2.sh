#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
adb -s $S shell input tap 656 1563
sleep 3
adb -s $S exec-out screencap -p > "$E/20_term_clean.png"
adb -s $S shell "dumpsys window | grep -E 'mCurrentFocus'"
adb -s $S shell input text 'echo%sF8_DELTA_CHECK'
sleep 0.5
adb -s $S shell input keyevent 66
sleep 2
adb -s $S exec-out screencap -p > "$E/20_f8_echo.png"
adb -s $S shell "dumpsys input_method | grep -E 'mInputShown' | head -1"
echo done
