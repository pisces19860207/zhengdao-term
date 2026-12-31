#!/bin/sh
O=/workspace/e4abv2/out
mkdir -p $O
{
echo "== tty_cmd =="
tty
echo "== ttyname0 =="
python3 -c "import os; print(os.ttyname(0))" 2>&1
echo "== t_flags =="
[ -t 0 ] && echo "t0=yes" || echo "t0=no"
[ -t 1 ] && echo "t1=yes" || echo "t1=no"
[ -t 2 ] && echo "t2=yes" || echo "t2=no"
echo "== stty_size =="
stty size 2>&1
echo "== devtty_open =="
python3 -c "
import os
try:
    fd = os.open('/dev/tty', os.O_RDWR)
    print('open=ok fd=%d' % fd)
    os.close(fd)
except Exception as e:
    print('open=fail %r' % e)"
echo "== identity =="
python3 -c "
import os, stat as S
fs = os.fstat(0)
lnk = os.readlink('/proc/self/fd/0')
f1 = os.fstat(1); f2 = os.fstat(2)
l1 = os.readlink('/proc/self/fd/1'); l2 = os.readlink('/proc/self/fd/2')
print('fd0_link=', lnk, 'fd1_link=', l1, 'fd2_link=', l2)
print('fstat0=', (fs.st_dev, fs.st_ino, S.S_IFMT(fs.st_mode), fs.st_rdev))
try:
    st = os.stat(lnk)
    sp = (st.st_dev, st.st_ino, S.S_IFMT(st.st_mode), st.st_rdev)
    print('stat_pts=', sp)
    print('identity_match=', (fs.st_dev, fs.st_ino, S.S_IFMT(fs.st_mode), fs.st_rdev) == sp)
except Exception as e:
    print('stat_pts_err=', repr(e))"
} > $O/tty.txt 2>&1
echo TTY_DONE
