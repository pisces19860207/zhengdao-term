#!/bin/sh
O=/workspace/e4abv2/out
python3 /workspace/e4abv2/scripts/t13py.py
echo "curses_rc=$?" > $O/curses_rc.txt
echo CURSES_SCRIPT_DONE
