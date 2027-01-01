#!/bin/sh
echo "PERSIST_MARKER_v4 $(cat /etc/debian_version) $(date +%s)" > /root/e4v4_persist.txt
echo "WROTE: $(cat /root/e4v4_persist.txt)"
