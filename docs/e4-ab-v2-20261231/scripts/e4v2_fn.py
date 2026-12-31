#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 v2 功能测试驱动助手（adb input / 截屏 / 设备 shell，全部动作带时间戳记入 actions.log）。

用法:
  python e4v2_fn.py <arm> tap X Y
  python e4v2_fn.py <arm> longpress X Y [ms]
  python e4v2_fn.py <arm> text "STRING"          # 空格写作 %s（adb input text 语义）
  python e4v2_fn.py <arm> key N                  # keyevent
  python e4v2_fn.py <arm> comb CTRL_LEFT C       # keycombination
  python e4v2_fn.py <arm> shot NAME              # -> fn/<arm>_NAME.png
  python e4v2_fn.py <arm> shell "CMD" [OUTNAME]  # adb shell，输出落 fn/<arm>_OUTNAME.txt
  python e4v2_fn.py <arm> pullguest REL [OUTNAME]  # adb shell cat /sdcard/Download/证道/e4abv2/REL -> fn/<arm>_OUTNAME.txt
  python e4v2_fn.py <arm> pushscripts            # 推送 scripts/guest 到设备 e4abv2/scripts
  python e4v2_fn.py <arm> type "CMD"             # 在终端输入命令并回车（先 tap 聚焦）
"""
import subprocess, sys, os, time, datetime

ADB = os.environ.get("ADB", "adb")
HERE = os.path.dirname(os.path.abspath(__file__))
FN = os.path.join(os.path.dirname(HERE), "fn")
GUEST = os.path.join(HERE, "guest")
HOSTDIR = "/sdcard/Download/证道/e4abv2"   # 设备侧（guest /workspace/e4abv2）
LOG = os.path.join(FN, "actions.log")
PKG = {"A": "com.example.zhengdao.term", "B": "com.example.zhengdao.term.vseatqa"}


def now():
    return datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S.%f")[:-3]


def log(arm, msg):
    os.makedirs(FN, exist_ok=True)
    with open(LOG, "a", encoding="utf-8") as f:
        f.write("[%s] %s %s\n" % (now(), arm, msg))


def adb(*a, timeout=60, binary=False):
    if binary:
        p = subprocess.run([ADB, *a], capture_output=True, timeout=timeout)
        return p.returncode, p.stdout, p.stderr
    p = subprocess.run([ADB, *a], capture_output=True, text=True, timeout=timeout, encoding="utf-8", errors="replace")
    return p.returncode, p.stdout, p.stderr


def main():
    arm = sys.argv[1]
    cmd = sys.argv[2]
    a = sys.argv[3:]
    if cmd == "tap":
        rc, o, e = adb("shell", "input", "tap", a[0], a[1])
        log(arm, "tap %s %s" % (a[0], a[1]))
    elif cmd == "longpress":
        ms = a[2] if len(a) > 2 else "900"
        rc, o, e = adb("shell", "input", "swipe", a[0], a[1], a[0], a[1], ms)
        log(arm, "longpress %s %s %sms" % (a[0], a[1], ms))
    elif cmd == "text":
        rc, o, e = adb("shell", "input", "text", a[0])
        log(arm, "text %r" % a[0])
    elif cmd == "key":
        rc, o, e = adb("shell", "input", "keyevent", a[0])
        log(arm, "key %s" % a[0])
    elif cmd == "comb":
        rc, o, e = adb("shell", "input", "keycombination", *a)
        log(arm, "comb %s" % " ".join(a))
    elif cmd == "shot":
        out = os.path.join(FN, "%s_%s.png" % (arm, a[0]))
        rc, o, e = adb("exec-out", "screencap", "-p", binary=True)
        open(out, "wb").write(o)
        log(arm, "shot %s -> %s (%d bytes)" % (a[0], os.path.basename(out), len(o)))
    elif cmd == "shell":
        rc, o, e = adb("shell", a[0])
        if len(a) > 1:
            open(os.path.join(FN, "%s_%s.txt" % (arm, a[1])), "w", encoding="utf-8").write(
                "# host=%s cmd=%s rc=%s\n%s\n%s\n" % (now(), a[0], rc, o, e))
        log(arm, "shell %r rc=%s" % (a[0], rc))
        sys.stdout.write(o)
    elif cmd == "pullguest":
        rel = a[0]
        name = a[1] if len(a) > 1 else os.path.basename(rel)
        rc, o, e = adb("shell", "cat", "%s/%s" % (HOSTDIR, rel))
        open(os.path.join(FN, "%s_%s.txt" % (arm, name)), "w", encoding="utf-8").write(o)
        log(arm, "pullguest %s -> %s_%s.txt (%d bytes)" % (rel, arm, name, len(o)))
        sys.stdout.write(o)
    elif cmd == "pushscripts":
        adb("shell", "mkdir", "-p", HOSTDIR + "/scripts", HOSTDIR + "/out")
        for f in sorted(os.listdir(GUEST)):
            rc, o, e = adb("push", os.path.join(GUEST, f), HOSTDIR + "/scripts/" + f)
            log(arm, "push %s rc=%s" % (f, rc))
        rc, o, e = adb("shell", "ls", "-la", HOSTDIR + "/scripts")
        print(o)
    elif cmd == "typef":
        # 不 tap（保持键盘收起/全屏尺寸），直接输入命令并回车
        rc, o, e = adb("shell", "input", "text", a[0])
        time.sleep(0.4)
        adb("shell", "input", "keyevent", "66")
        log(arm, "typef %r" % a[0])
    elif cmd == "type":
        # 先 tap 终端区聚焦（400,1400 位于终端区、远离浮窗与提示符行），再输入命令并回车
        adb("shell", "input", "tap", "400", "1400")
        time.sleep(0.8)
        rc, o, e = adb("shell", "input", "text", a[0])
        time.sleep(0.4)
        adb("shell", "input", "keyevent", "66")
        log(arm, "type %r" % a[0])
    else:
        print(__doc__)
        sys.exit(2)


if __name__ == "__main__":
    main()
