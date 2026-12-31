import curses
def m(scr):
    scr.clear()
    h, w = scr.getmaxyx()
    scr.box()
    scr.addstr(2, 4, 'E4AB CURSES OK %dx%d' % (h, w))
    scr.refresh()
    scr.getch()
curses.wrapper(m)
print('curses_ok=1')
