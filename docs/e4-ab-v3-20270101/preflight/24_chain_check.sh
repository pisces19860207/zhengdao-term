#!/bin/sh
echo "CHK_CMDLINE=$(tr '\0' ' ' < /proc/self/cmdline)"
echo "CHK_MAPS_LIBZDSV=$(grep -c libzd_sv /proc/self/maps 2>/dev/null)"
grep libzd_sv /proc/self/maps 2>/dev/null | head -8
echo "CHK_LD_PRELOAD=$(tr '\0' '\n' < /proc/self/environ 2>/dev/null | grep -i '^LD_PRELOAD=' | head -3)"
echo "CHK_DEBIAN=$(cat /etc/debian_version)"
echo "CHK_DONE=1"
