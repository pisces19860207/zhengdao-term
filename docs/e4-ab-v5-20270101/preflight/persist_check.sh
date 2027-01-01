#!/bin/sh
# E4 v5 preflight: read debian version, marker, launch maps, rootfs marker, LD_PRELOAD
OUT="${1:-/workspace/e4abv5/out/check.txt}"
{
echo "DEBIAN=$(cat /etc/debian_version 2>&1)"
echo "MARKER=$(cat /root/e4v5_persist.txt 2>&1)"
echo "MAPS_LIBZDSV=$(grep -c libzd_sv /proc/self/maps 2>/dev/null)"
echo "MAPS_LIBZDSV_LAUNCH=$(grep -c libzd_sv_launch /proc/self/maps 2>/dev/null)"
echo "MAPS_LINES_BEGIN"
grep libzd_sv /proc/self/maps 2>/dev/null | head -8
echo "MAPS_LINES_END"
echo "ROOTFS_MARKER=$(ls -la /.zhengdao-rootfs-ok 2>&1)"
echo "LD_PRELOAD=$(tr '\0' '\n' < /proc/self/environ 2>/dev/null | grep -i '^LD_PRELOAD=' | head -2)"
echo "PERSIST_CHECK_DONE=1"
} > "$OUT" 2>&1
cat "$OUT"
