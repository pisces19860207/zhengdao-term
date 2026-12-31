#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 A/B v2 性能采样驱动（端到端冷启动 -> 首个可用提示符）。

用法:
  python e4v2_perf.py sample <arm> <tag> <outdir>
  python e4v2_perf.py round  <round_no> <order> <outdir>     # order: AB / BA
  python e4v2_perf.py env <outdir> <tag>

每轮样本流程（两臂完全一致，预注册 §3 冻结）:
  1. adb shell am force-stop <pkg>; sleep 3 (冷置)
  2. 启动设备侧 screenrecord --time-limit 15 --bit-rate 4000000 /sdcard/e4v2_<tag>.mp4
  3. sleep 2.0 (录屏预热，视频开头为桌面/上一界面)
  4. adb shell "am start -W -n <component>; sleep 1.0; input tap 656 1563"
     —— am start -W 原始输出完整落盘；tap 在 am start 返回后固定 1.0s 发出
  5. sleep 4.5 后采集 dumpsys meminfo <pkg> / battery / thermalservice / brightness
  6. 等录屏自然结束（--time-limit），adb pull mp4 并删除设备侧文件
所有原始输出落盘到 outdir；时间戳仅作记录，主指标由视频帧检测得出。
"""
import subprocess, time, sys, os, json, hashlib, datetime

ADB = os.environ.get("ADB", "adb")
COMP = {
    "A": "com.example.zhengdao.term/com.example.zhengdao.term.MainActivity",
    "B": "com.example.zhengdao.term.vseatqa/com.example.zhengdao.term.MainActivity",
}
PKG = {
    "A": "com.example.zhengdao.term",
    "B": "com.example.zhengdao.term.vseatqa",
}
TAP = "656 1563"          # 主界面「打开终端」按钮中心（uiautomator bounds [56,1479][1256,1647]）
TAP_DELAY = 1.0           # am start -W 返回后到 tap 的固定间隔（秒）
REC_LIMIT = 15            # screenrecord --time-limit
REC_BITRATE = "4000000"
WARMUP = 2.0
POST_MEMINFO = 4.5


def run(args, timeout=60):
    p = subprocess.run(args, capture_output=True, text=True, timeout=timeout, encoding="utf-8", errors="replace")
    return p.returncode, p.stdout, p.stderr


def now():
    return datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S.%f")[:-3]


def adb(*a, timeout=60):
    return run([ADB, *a], timeout=timeout)


def env_record(outdir, tag):
    lines = ["# E4 v2 环境记录 tag=%s time=%s" % (tag, now())]
    for name, cmd in [
        ("battery", ["shell", "dumpsys", "battery"]),
        ("thermalservice", ["shell", "dumpsys", "thermalservice"]),
        ("brightness", ["shell", "settings get system screen_brightness"]),
        ("brightness_mode", ["shell", "settings get system screen_brightness_mode"]),
        ("focus", ["shell", "dumpsys window | grep mCurrentFocus"]),
        ("wifi", ["shell", "dumpsys wifi | grep -m1 'Wi-Fi is'"]),
    ]:
        rc, out, err = adb(*cmd)
        lines.append("== %s ==" % name)
        if name == "thermalservice":
            keep = [l for l in out.splitlines() if ("mValue" in l and "battery" in l) or "mStatus" in l][:4]
            lines.extend(keep)
        elif name == "battery":
            keep = [l for l in out.splitlines() if any(k in l for k in ("level:", "status:", "temperature:", "plugged:", "AC powered"))]
            lines.extend(keep)
        else:
            lines.append(out.strip())
    path = os.path.join(outdir, "%s_env.txt" % tag)
    open(path, "w", encoding="utf-8").write("\n".join(lines) + "\n")
    return path


def sample(arm, tag, outdir):
    os.makedirs(outdir, exist_ok=True)
    pkg, comp = PKG[arm], COMP[arm]
    remote = "/sdcard/e4v2_%s.mp4" % tag
    local = os.path.join(outdir, "%s.mp4" % tag)
    info = {"tag": tag, "arm": arm, "pkg": pkg, "component": comp, "tap": TAP, "tap_delay_s": TAP_DELAY,
            "rec_limit_s": REC_LIMIT, "warmup_s": WARMUP}

    # 0. 清理设备侧旧文件
    adb("shell", "rm", "-f", remote)

    # 1. 回桌面 -> 冷置（两臂统一：录像起点为桌面，避免上一臂界面残留干扰起始锚点）
    info["t_home"] = now()
    adb("shell", "input", "keyevent", "3")
    time.sleep(1.0)
    info["t_force_stop"] = now()
    adb("shell", "am", "force-stop", pkg)
    time.sleep(3.0)

    # 2. 录屏（后台）
    rec = subprocess.Popen([ADB, "shell", "screenrecord", "--time-limit", str(REC_LIMIT),
                            "--bit-rate", REC_BITRATE, remote],
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    info["t_rec_start"] = now()
    time.sleep(WARMUP)

    # 4. am start -W 原始输出 + 固定延迟 tap（同一条设备侧 shell，tap 不依赖宿主往返）
    info["t_am_start_issue"] = now()
    rc, out, err = adb("shell", "am start -W -n %s; sleep %s; input tap %s" % (comp, TAP_DELAY, TAP), timeout=30)
    info["t_am_start_return"] = now()
    info["am_start_rc"] = rc
    open(os.path.join(outdir, "%s_amstart.txt" % tag), "w", encoding="utf-8").write(
        "# host issue=%s return=%s rc=%s\n%s\n%s\n" % (info["t_am_start_issue"], info["t_am_start_return"], rc, out, err))

    # 5. 提示符后约 5 秒：meminfo + 环境
    time.sleep(POST_MEMINFO)
    rc, mout, merr = adb("shell", "dumpsys", "meminfo", pkg)
    open(os.path.join(outdir, "%s_meminfo.txt" % tag), "w", encoding="utf-8").write(
        "# host time=%s rc=%s\n%s\n" % (now(), rc, mout))
    info["t_meminfo"] = now()
    env_record(outdir, tag)

    # 6. 等录屏自然结束并拉回
    try:
        rec.wait(timeout=REC_LIMIT + 8)
    except subprocess.TimeoutExpired:
        rec.kill()
        info["rec_timeout"] = True
    info["t_rec_done"] = now()
    rc, out, err = adb("pull", remote, local, timeout=60)
    info["pull_rc"] = rc
    info["pull_out"] = out.strip() + err.strip()
    adb("shell", "rm", "-f", remote)
    if os.path.exists(local):
        h = hashlib.sha256(open(local, "rb").read()).hexdigest()
        info["mp4_bytes"] = os.path.getsize(local)
        info["mp4_sha256"] = h
    open(os.path.join(outdir, "%s_sample.json" % tag), "w", encoding="utf-8").write(
        json.dumps(info, ensure_ascii=False, indent=1))
    print(json.dumps(info, ensure_ascii=False))
    return info


def round_pair(round_no, order, outdir):
    cooldown = 45
    for i, arm in enumerate(order):
        tag = "R%s_%s" % (round_no, arm)
        if i > 0:
            time.sleep(15)      # 轮内间隔 >=15s
        sample(arm, tag, outdir)
    open(os.path.join(outdir, "R%s_env.txt" % round_no), "w", encoding="utf-8").write(
        "# R%s order=%s done=%s\n" % (round_no, order, now()))
    return


if __name__ == "__main__":
    cmd = sys.argv[1]
    if cmd == "sample":
        sample(sys.argv[2], sys.argv[3], sys.argv[4])
    elif cmd == "round":
        round_pair(sys.argv[2], sys.argv[3], sys.argv[4])
    elif cmd == "env":
        print(env_record(sys.argv[2], sys.argv[3]))
    else:
        print(__doc__)
        sys.exit(2)
