#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 v5 描述性敏感性（不参与判定，沿用 v4 AMENDMENT-2 口径）：
对 B 臂按“动画结束帧”取 prompt：
  dark>=0.50 且 settled>=0.90 且 salmon>=300 且 wbelow<=100
与冻结 A 的 E2E 配对求差。输出 perf/sensitivity_settled.json。
"""
import sys
import json
import os
import statistics as st

base = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.chdir(base)
sys.path.insert(0, "scripts")
import e4v2_detect as D

res = json.load(open("perf/detection_results.json", encoding="utf-8"))
out = {"note": "descriptive only; not part of primary pass/fail", "rounds": []}
settled_e = []
for r in range(1, 6):
    tag = "R%d_B" % r
    r2 = D.analyze("perf/%s.mp4" % tag)
    info, seq = r2[0], r2[1]
    ar = info["app_ready_frame"]
    settled_prompt = None
    for m in seq:
        if m["i"] < ar:
            continue
        if m["dark"] >= 0.50 and m["settled"] >= 0.90 and m["salmon"] >= 300 and m["wbelow"] <= 100:
            settled_prompt = m["i"]
            break
    e = (settled_prompt - ar) / 30.0 if settled_prompt is not None else None
    a_e = res["R%d_A" % r]["E2E_s"]
    d = round(e - a_e, 4) if (e is not None and a_e is not None) else None
    settled_e.append(e)
    out["rounds"].append({
        "round": r, "app_ready": ar, "frozen_prompt": info["prompt_first_frame"],
        "frozen_E2E": info["E2E_s"], "settled_prompt": settled_prompt,
        "settled_E2E": round(e, 4) if e is not None else None,
        "A_frozen_E2E": a_e, "d_settled": d,
    })
    print("R%d settled_prompt=%s settled_E2E=%s A=%s d=%s" % (r, settled_prompt, round(e, 4) if e else None, a_e, d))

ds = [x["d_settled"] for x in out["rounds"] if x["d_settled"] is not None]
out["median_settled_E2E"] = round(st.median(settled_e), 4) if all(x is not None for x in settled_e) else None
out["median_d_settled"] = round(st.median(ds), 4) if ds else None
with open("perf/sensitivity_settled.json", "w", encoding="utf-8") as f:
    json.dump(out, f, ensure_ascii=False, indent=1)
print("median_settled_E2E=%s median_d_settled=%s" % (out["median_settled_E2E"], out["median_d_settled"]))
