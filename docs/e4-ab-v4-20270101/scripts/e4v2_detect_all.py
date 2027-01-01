#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 v2 批量帧检测：对 perf 目录下全部 R*_*.mp4 并行跑 e4v2_detect.analyze，输出 detection_results.json。

用法: python e4v2_detect_all.py <perf_dir> [workers]
"""
import sys, os, json, glob
from concurrent.futures import ProcessPoolExecutor
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e4v2_detect as D


def work(args):
    video, tag = args
    out, seq = D.analyze(video)
    out["tag"] = tag
    return tag, out


if __name__ == "__main__":
    perf = sys.argv[1]
    workers = int(sys.argv[2]) if len(sys.argv) > 2 else 5
    jobs = []
    for v in sorted(glob.glob(os.path.join(perf, "R*.mp4"))):
        tag = os.path.splitext(os.path.basename(v))[0]
        jobs.append((v, tag))
    res = {}
    with ProcessPoolExecutor(max_workers=workers) as ex:
        for tag, out in ex.map(work, jobs):
            res[tag] = out
            print(tag, out["E2E_s"], out["app_ready_frame"], out["prompt_first_frame"], flush=True)
    json.dump(res, open(os.path.join(perf, "detection_results.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print("written", os.path.join(perf, "detection_results.json"))
