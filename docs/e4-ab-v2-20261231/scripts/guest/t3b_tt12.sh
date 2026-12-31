#!/bin/sh
# 不经重定向：直接向终端 stdout/stderr 输出 tty 判定（供截屏取证）
[ -t 0 ] && echo T0_OK || echo T0_NO
[ -t 1 ] && echo T1_OK || echo T1_NO
[ -t 2 ] && echo T2_OK || echo T2_NO
echo T12_DONE
