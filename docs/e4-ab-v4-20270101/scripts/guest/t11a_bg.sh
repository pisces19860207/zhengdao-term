#!/bin/sh
O=/workspace/e4abv2/out
mkdir -p $O
sleep 300 &
echo $! > $O/bg_pid.txt
echo "BG_PID=$(cat $O/bg_pid.txt)"
echo BG_STARTED
