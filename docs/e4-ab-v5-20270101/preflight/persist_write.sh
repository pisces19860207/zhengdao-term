#!/bin/sh
# E4 v5 preflight: write a persistent marker in guest /root
echo "PERSIST_MARKER_v5 $(cat /etc/debian_version 2>&1) $(date +%s)" > /root/e4v5_persist.txt
echo "WROTE: $(cat /root/e4v5_persist.txt)"
