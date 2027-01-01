#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
adb -s $S shell "dumpsys window | grep -E 'mCurrentFocus|mFocusedApp'" | tee "$E/diag_focus.txt"
adb -s $S shell "dumpsys input_method | grep -E 'mInputShown' | head -1" | tee -a "$E/diag_focus.txt"
adb -s $S shell input keyevent 4
sleep 1
adb -s $S shell input text 'echo%sHELLO_F8'
sleep 0.5
adb -s $S shell input keyevent 66
sleep 2
adb -s $S exec-out screencap -p > "$E/diag_f8_1.png"
adb -s $S shell "dumpsys window | grep -E 'mCurrentFocus'" | tee -a "$E/diag_focus.txt"
echo done
