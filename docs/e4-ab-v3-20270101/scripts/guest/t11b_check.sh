#!/bin/sh
O=/workspace/e4abv2/out
PID=$(cat $O/bg_pid.txt)
{
echo "old_pid=$PID"
if [ -d /proc/$PID ]; then echo "old_proc_alive=yes"; else echo "old_proc_alive=no"; fi
echo "== ps_sleep =="
ps -ef | grep 'sleep 300' | grep -v grep
echo "grep_rc=$?"
} > $O/bgcheck.txt 2>&1
echo BGCHECK_DONE
