#!/bin/sh
O=/workspace/e4abv2/out
{
echo "== exit_code_42 =="
sh -c 'exit 42'
echo "code=$?"
echo "== kill_bg_by_pid =="
sleep 100 &
J=$!
echo "started_pid=$J"
kill $J 2>&1
wait $J 2>/dev/null
echo "wait_rc=$?"
} > $O/codes.txt 2>&1
echo CODES_DONE
