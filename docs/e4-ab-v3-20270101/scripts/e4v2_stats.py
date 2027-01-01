#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 v2 统计：由 perf/detection_results.json 与原始 amstart/meminfo/env 计算主指标配对差与次要指标。

用法: python e4v2_stats.py <perf_dir>
输出: stats.json + 打印 markdown 摘要
"""
import sys, os, json, re, statistics as st

perf = sys.argv[1]
det = json.load(open(os.path.join(perf, "detection_results.json"), encoding="utf-8"))


def parse_amstart(tag):
    s = open(os.path.join(perf, "%s_amstart.txt" % tag), encoding="utf-8", errors="replace").read()
    tt = re.search(r"TotalTime:\s*(\d+)", s)
    ls = re.search(r"LaunchState:\s*(\w+)", s)
    ok = "Status: ok" in s
    return {"TotalTime_ms": int(tt.group(1)) if tt else None, "LaunchState": ls.group(1) if ls else None, "ok": ok}


def parse_pss(tag):
    s = open(os.path.join(perf, "%s_meminfo.txt" % tag), encoding="utf-8", errors="replace").read()
    m = re.search(r"TOTAL PSS:\s*(\d+)", s)
    return int(m.group(1)) if m else None


def parse_env(tag):
    s = open(os.path.join(perf, "%s_env.txt" % tag), encoding="utf-8", errors="replace").read()
    out = {}
    m = re.search(r"level:\s*(\d+)", s)
    out["level"] = int(m.group(1)) if m else None
    m = re.search(r"temperature:\s*(\d+)", s)
    out["battery_temp_dC"] = int(m.group(1)) if m else None
    m = re.search(r"mName=battery, mStatus=\d+", s)
    out["ac"] = "AC powered: true" in s
    m = re.search(r"== brightness ==\n(\d+)", s)
    out["brightness"] = int(m.group(1)) if m else None
    m = re.search(r"== brightness_mode ==\n(\d+)", s)
    out["brightness_mode"] = int(m.group(1)) if m else None
    out["focus_ok"] = "ComposeTerminalActivity" in s
    return out


rounds = []
for r in range(1, 6):
    ra, rb = det["R%d_A" % r], det["R%d_B" % r]
    ea, eb = ra["E2E_s"], rb["E2E_s"]
    rounds.append({"round": r, "A": ea, "B": eb, "d": round(eb - ea, 4) if (ea is not None and eb is not None) else None})

A = [x["A"] for x in rounds]
B = [x["B"] for x in rounds]
D = [x["d"] for x in rounds]
medA = st.median(A)
medB = st.median(B)
medD = st.median(D)
thr = max(0.10 * medA, 0.300)
perf_pass = medD <= thr

sec = {}
for r in range(1, 6):
    for arm in ("A", "B"):
        tag = "R%d_%s" % (r, arm)
        sec[tag] = {"amstart": parse_amstart(tag), "pss_kb": parse_pss(tag), "env": parse_env(tag)}

def med(vals):
    vals = [v for v in vals if v is not None]
    return st.median(vals) if vals else None

summary = {
    "rounds": rounds,
    "median_A": medA, "median_B": medB, "median_diff": medD,
    "threshold_s": round(thr, 4), "threshold_rule": "max(10%*median(A), 0.300s)",
    "perf_pass": perf_pass,
    "secondary": {
        "TotalTime_median_ms_A": med([sec["R%d_A" % r]["amstart"]["TotalTime_ms"] for r in range(1, 6)]),
        "TotalTime_median_ms_B": med([sec["R%d_B" % r]["amstart"]["TotalTime_ms"] for r in range(1, 6)]),
        "PSS_median_kb_A": med([sec["R%d_A" % r]["pss_kb"] for r in range(1, 6)]),
        "PSS_median_kb_B": med([sec["R%d_B" % r]["pss_kb"] for r in range(1, 6)]),
    },
    "per_sample": sec,
}
json.dump(summary, open(os.path.join(perf, "stats.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=1)

print("| 轮 | A E2E(s) | B E2E(s) | d=B-A(s) | A TotalTime(ms) | B TotalTime(ms) | A PSS(KB) | B PSS(KB) |")
print("|---|---|---|---|---|---|---|---|")
for x in rounds:
    r = x["round"]
    sa, sb = sec["R%d_A" % r], sec["R%d_B" % r]
    print("| R%d | %.4f | %.4f | %+.4f | %s | %s | %s | %s |" % (
        r, x["A"], x["B"], x["d"], sa["amstart"]["TotalTime_ms"], sb["amstart"]["TotalTime_ms"], sa["pss_kb"], sb["pss_kb"]))
print()
print("median A=%.4f  median B=%.4f  median d=%+.4f  threshold=%.4f  pass=%s" % (medA, medB, medD, thr, perf_pass))
print("secondary medians:", json.dumps(summary["secondary"], ensure_ascii=False))
