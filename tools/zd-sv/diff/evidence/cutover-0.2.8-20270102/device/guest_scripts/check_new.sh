#!/bin/sh
OUT="${1:-/workspace/cutover/out_new.txt}"
{
echo "WHO=new_0.2.8"
echo "DATE=$(date 2>&1)"
echo "DEBIAN=$(cat /etc/debian_version 2>&1)"
echo "MARKER=$(cat /root/cutover_delta_marker.txt 2>&1)"
echo "PWD=$(pwd)"
echo "TTY=$(tty 2>&1)"
echo "STTY=$(stty size 2>&1)"
echo "MAPS_LIBZDSV=$(grep -c libzd_sv /proc/self/maps 2>/dev/null)"
echo "MAPS_LIBZDSV_LAUNCH=$(grep -c libzd_sv_launch /proc/self/maps 2>/dev/null)"
echo "MAPS_PROOT=$(grep -c proot /proc/self/maps 2>/dev/null)"
echo "MAPS_LINES_BEGIN"
grep libzd_sv /proc/self/maps 2>/dev/null | head -8
echo "MAPS_LINES_END"
echo "ROOTFS_MARKER=$(ls -la /.zhengdao-rootfs-ok 2>&1)"
echo "LD_PRELOAD=$(tr '\0' '\n' < /proc/self/environ 2>/dev/null | grep -i '^LD_PRELOAD=' | head -2)"
echo "CHECK_DONE=1"
} > "$OUT" 2>&1
cat "$OUT"
