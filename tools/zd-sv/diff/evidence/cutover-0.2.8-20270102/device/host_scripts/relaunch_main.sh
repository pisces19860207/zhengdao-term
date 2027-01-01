#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
adb -s $S shell "am force-stop com.phoenix.read" 2>&1 | tee "$E/19_stop_float.txt"
adb -s $S shell am start -W -n com.example.zhengdao.term/com.example.zhengdao.term.MainActivity 2>&1 | tee "$E/19_relaunch_main.txt"
sleep 2
adb -s $S exec-out screencap -p > "$E/19_main_after_relaunch.png"
adb -s $S shell "uiautomator dump /sdcard/cutover_ui.xml" >/dev/null 2>&1
adb -s $S exec-out cat /sdcard/cutover_ui.xml > "$E/19_main_ui.xml"
python - <<'PY'
import re
t=open(r"D:/zd-wt/evidence-cutover/device/19_main_ui.xml",encoding="utf-8",errors="replace").read()
for m in re.finditer(r'<node[^>]*?text="([^"]*)"[^>]*?bounds="([^"]*)"', t):
    if m.group(1).strip(): print(repr(m.group(1))[:60], m.group(2))
PY
