#!/bin/sh
echo "DEBIAN=$(cat /etc/debian_version)"
echo "MARKER=$(cat /root/e4v4_persist.txt 2>&1)"
echo "MAPS_LIBZDSV=$(grep -c libzd_sv /proc/self/maps 2>/dev/null)"
echo "MAPS_LIBZDSV_LAUNCH=$(grep -c libzd_sv_launch /proc/self/maps 2>/dev/null)"
echo "PERSIST_CHECK_DONE=1"
