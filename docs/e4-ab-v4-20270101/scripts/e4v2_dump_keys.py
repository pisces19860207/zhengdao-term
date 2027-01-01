#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""导出每个 perf 样本的 app_ready 与 prompt_first 关键帧（缩略 JPEG，供复核），落 perf/keyframes/。"""
import sys, os, json, subprocess
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e4v2_detect as D
from PIL import Image

perf = sys.argv[1]
res = json.load(open(os.path.join(perf, "detection_results.json"), encoding="utf-8"))
kdir = os.path.join(perf, "keyframes")
os.makedirs(kdir, exist_ok=True)
ff = D.ffmpeg_exe()
for tag, r in sorted(res.items()):
    video = os.path.join(perf, tag + ".mp4")
    for key, fr in (("app_ready", r["app_ready_frame"]), ("prompt_first", r["prompt_first_frame"])):
        if fr is None:
            continue
        tmp = os.path.join(kdir, "_tmp.png")
        subprocess.run([ff, "-y", "-loglevel", "error", "-i", video, "-vf", "fps=30,select=eq(n\\,%d)" % fr,
                        "-vframes", "1", tmp], check=False)
        im = Image.open(tmp).convert("RGB")
        im.resize((492, 1068)).save(os.path.join(kdir, "%s_%s_f%03d.jpg" % (tag, key, fr)), quality=80)
        os.remove(tmp)
    print(tag, "ok")
