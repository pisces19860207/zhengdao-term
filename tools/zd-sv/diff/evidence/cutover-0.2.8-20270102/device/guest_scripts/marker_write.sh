#!/bin/sh
echo "CUTOVER_DELTA_MARKER $(cat /etc/debian_version 2>&1) $(date +%s)" > /root/cutover_delta_marker.txt
cat /root/cutover_delta_marker.txt
