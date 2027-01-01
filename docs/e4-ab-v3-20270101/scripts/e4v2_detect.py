#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 v2 帧级检测：端到端冷启动 -> 首个可用提示符（预注册冻结参数，两臂统一）。

用法:
  python e4v2_detect.py <video.mp4> [--dump-frames "f1,f2"] [--dump-dir DIR] [--metrics-out FILE]
输出: JSON（stdout）。

冻结参数（视频按 fps=30 抽帧，帧号/30 = 秒；坐标均为 1312x2848 原图）:
  dark        : y348-2600,  x30-1280,  mean(R<60)                       >= 0.50  （终端页在屏）
  lightbg     : y300-1450,  x100-1200, mean(R,G,B 全 >200)              >= 0.85  （主界面浅色底）
  darkbar     : y1500-1660, x100-1200, mean(R<90)                       >= 0.50  （主界面「打开终端」深色按钮）
  settled     : y348-1600,  x1150-1300, mean(R<60)                      >= 0.90  （终端页右缘全黑：入场滑动结束）
  salmon      : y348-900,   x30-1280,  R>=200 & 90<=G<=190 & 80<=B<=190 & R-G>=50 & -30<=G-B<=40 计数
  white_top   : y348-425,   x30-1280,  min(R,G,B) > 220 计数
  white_below : y430-900,   x30-1280,  min(R,G,B) > 220 计数

锚定链:
  app_ready      = 首个 lightbg>=0.85 且 darkbar>=0.50 的帧（App 主界面就绪帧：冷启动入场结束、按钮可点）
  terminal_first = app_ready 之后首个 dark>=0.50 的帧（终端页首帧）
  prompt_first   = app_ready 之后首个 dark>=0.50 且 settled>=0.90 且
                   ( salmon>=300 或 (white_top>=300 且 white_below<=100) ) 的帧
                   —— A 臂提示符为 salmon 色（root@zhengdao:~#），B 臂提示符为白色（root@localhost:~#）；
                      「白色分支」附加 settled 与 white_below<=100，排除 A 臂提示符前的白色提示行。
  E2E_s          = (prompt_first - app_ready) / 30
  T_nav_s        = (prompt_first - terminal_first) / 30   （次要描述）
"""
import sys, os, json, subprocess, re
import numpy as np

FPS = 30.0
DARK = (348, 2600, 30, 1280)
LIGHT = (300, 1450, 100, 1200)
BAR = (1500, 1660, 100, 1200)
SETTLED = (348, 1600, 1150, 1280)
SALMON = (348, 900, 30, 1280)
WTOP = (348, 425, 30, 1280)
WBELOW = (430, 900, 30, 1280)
DARK_MIN = 0.50
LIGHT_MIN = 0.85
BAR_MIN = 0.50
SETTLED_MIN = 0.90
SALMON_MIN = 300
WTOP_MIN = 300
WBELOW_MAX = 100


def ffmpeg_exe():
    import imageio_ffmpeg
    return imageio_ffmpeg.get_ffmpeg_exe()


def frame_metrics(im):
    y0, y1, x0, x1 = DARK
    dark = float((im[y0:y1, x0:x1, 0] < 60).mean())
    y0, y1, x0, x1 = LIGHT
    lightbg = float((im[y0:y1, x0:x1] > 200).all(axis=2).mean())
    y0, y1, x0, x1 = BAR
    darkbar = float((im[y0:y1, x0:x1, 0] < 90).mean())
    y0, y1, x0, x1 = SETTLED
    settled = float((im[y0:y1, x0:x1, 0] < 60).mean())
    y0, y1, x0, x1 = SALMON
    reg = im[y0:y1, x0:x1]
    R, G, B = reg[:, :, 0], reg[:, :, 1], reg[:, :, 2]
    salmon = int(((R >= 200) & (G >= 90) & (G <= 190) & (B >= 80) & (B <= 190) &
                  (R - G >= 50) & (G - B >= -30) & (G - B <= 40)).sum())
    y0, y1, x0, x1 = WTOP
    wtop = int((im[y0:y1, x0:x1].min(axis=2) > 220).sum())
    y0, y1, x0, x1 = WBELOW
    wbelow = int((im[y0:y1, x0:x1].min(axis=2) > 220).sum())
    return {"dark": round(dark, 4), "lightbg": round(lightbg, 4), "darkbar": round(darkbar, 4),
            "settled": round(settled, 4), "salmon": salmon, "wtop": wtop, "wbelow": wbelow}


def analyze(video, dump_frames=None, dump_dir=None):
    probe = subprocess.run([ffmpeg_exe(), "-i", video], capture_output=True, text=True, errors="replace")
    w = h = None
    for line in probe.stderr.splitlines():
        if "Video:" in line:
            m = re.search(r",\s*(\d{2,5})x(\d{2,5})", line)
            if m:
                w, h = int(m.group(1)), int(m.group(2))
                break
    if not w:
        raise RuntimeError("cannot probe video size")
    frame_bytes = w * h * 3
    p = subprocess.Popen([ffmpeg_exe(), "-loglevel", "error", "-i", video, "-vf", "fps=30",
                          "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], stdout=subprocess.PIPE)
    seq = []
    idx = 0
    while True:
        buf = p.stdout.read(frame_bytes)
        if len(buf) < frame_bytes:
            break
        im = np.frombuffer(buf, dtype=np.uint8).reshape(h, w, 3).astype(np.int16)
        m = frame_metrics(im)
        m["i"] = idx
        seq.append(m)
        idx += 1
    p.wait()

    app_ready = terminal_first = prompt_first = None
    for r in seq:
        if app_ready is None:
            if r["lightbg"] >= LIGHT_MIN and r["darkbar"] >= BAR_MIN:
                app_ready = r["i"]
            continue
        on = r["dark"] >= DARK_MIN
        if on and terminal_first is None:
            terminal_first = r["i"]
        prompt_present = on and r["settled"] >= SETTLED_MIN and (
            r["salmon"] >= SALMON_MIN or (r["wtop"] >= WTOP_MIN and r["wbelow"] <= WBELOW_MAX))
        if prompt_present:
            prompt_first = r["i"]
            break

    out = {
        "video": os.path.basename(video), "size": [w, h], "frames": len(seq), "fps": FPS,
        "app_ready_frame": app_ready,
        "app_ready_t": round(app_ready / FPS, 4) if app_ready is not None else None,
        "terminal_first_frame": terminal_first,
        "terminal_first_t": round(terminal_first / FPS, 4) if terminal_first is not None else None,
        "prompt_first_frame": prompt_first,
        "prompt_first_t": round(prompt_first / FPS, 4) if prompt_first is not None else None,
        "E2E_s": round((prompt_first - app_ready) / FPS, 4) if (app_ready is not None and prompt_first is not None) else None,
        "T_nav_s": round((prompt_first - terminal_first) / FPS, 4) if (terminal_first is not None and prompt_first is not None) else None,
    }
    if dump_frames:
        os.makedirs(dump_dir, exist_ok=True)
        for f in [int(x) for x in dump_frames.split(",") if x.strip()]:
            subprocess.run([ffmpeg_exe(), "-y", "-loglevel", "error", "-i", video,
                            "-vf", "fps=30,select=eq(n\\,%d)" % f, "-vframes", "1",
                            os.path.join(dump_dir, "f%04d.png" % f)], check=False)
    return out, seq


if __name__ == "__main__":
    video = sys.argv[1]
    dump = sys.argv[sys.argv.index("--dump-frames") + 1] if "--dump-frames" in sys.argv else None
    ddir = sys.argv[sys.argv.index("--dump-dir") + 1] if "--dump-dir" in sys.argv else None
    mout = sys.argv[sys.argv.index("--metrics-out") + 1] if "--metrics-out" in sys.argv else None
    out, seq = analyze(video, dump, ddir)
    if mout:
        json.dump(seq, open(mout, "w", encoding="utf-8"))
    print(json.dumps(out, ensure_ascii=False, indent=1))
