#!/bin/sh
O=/workspace/e4abv2/out
python3 -c "
import fcntl, struct, termios
r = fcntl.ioctl(0, termios.TIOCGWINSZ, b'\0'*8)
rows, cols, xp, yp = struct.unpack('HHHH', r)
print('winsize rows=%d cols=%d xpixel=%d ypixel=%d' % (rows, cols, xp, yp))
" > $O/winsize_probe.txt 2>&1
echo PROBE_DONE
