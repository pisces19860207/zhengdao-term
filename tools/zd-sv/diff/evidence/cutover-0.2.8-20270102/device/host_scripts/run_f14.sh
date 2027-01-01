#!/bin/bash
set -u
export MSYS_NO_PATHCONV=1
S=AD3J023824001723
E=D:/zd-wt/evidence-cutover/device
W="D:/zd-wt/wt-zd-vseat-release-20270102"
G="$W/docs/e4-ab-v4-20270101/scripts/guest"
adb -s $S push "$G/t14_bigout.sh" /data/local/tmp/cutover_stage/t14_bigout.sh >/dev/null
adb -s $S push "$G/t5_probe.sh" /data/local/tmp/cutover_stage/t5_probe.sh >/dev/null
adb -s $S push "$G/t6_cwd.sh" /data/local/tmp/cutover_stage/t6_cwd.sh >/dev/null
adb -s $S push "$G/t3_tty.sh" /data/local/tmp/cutover_stage/t3_tty.sh >/dev/null
adb -s $S shell "mkdir -p '/sdcard/Download/证道/e4abv2/scripts' '/sdcard/Download/证道/e4abv2/out' && cp /data/local/tmp/cutover_stage/t*.sh '/sdcard/Download/证道/e4abv2/scripts/' && ls '/sdcard/Download/证道/e4abv2/scripts/'"
echo "--- run t14 ---"
adb -s $S shell input text 'sh%s/workspace/e4abv2/scripts/t14_bigout.sh'
sleep 1
adb -s $S shell input keyevent 66
sleep 20
adb -s $S exec-out screencap -p > "$E/16_028_f14_bigout.png"
sleep 2
adb -s $S shell "wc -l '/sdcard/Download/证道/e4abv2/out/big_tee.txt'; sha256sum '/sdcard/Download/证道/e4abv2/out/big_tee.txt'" | tee "$E/16_028_f14_bigout_check.txt"
echo "--- host reference ---"
seq 1 100000 | sha256sum | tee -a "$E/16_028_f14_bigout_check.txt"
