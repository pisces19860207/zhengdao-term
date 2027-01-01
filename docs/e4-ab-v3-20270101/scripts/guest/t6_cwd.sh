#!/bin/sh
O=/workspace/e4abv2/out
{
echo "== pwd =="; pwd
echo "== cd_workspace =="; cd /workspace && pwd
echo "== ls_workspace =="; ls /workspace | head -5
} > $O/cwd.txt 2>&1
echo CWD_DONE
