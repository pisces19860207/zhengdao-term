#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 v5 独立顺序核验（不修改冻结脚本；读取 perf/ 原始 install/sample/amstart 文件复算）。

背景：冻结编排 `e4v5_rounds.py` 在五轮全部完成并逐轮写入 ORDER_CHECK.json 后，
尾部终检因 `int("R1")` 字符串转换 bug 抛异常退出（退出码非 0，实际采样与逐轮顺序校验已完成）。
本脚本不改任何冻结脚本/样本，仅从原始文件独立复算：
  1) 每轮按 `*_install.json` 的 switch_start 排序得到实际顺序，必须 == 预注册表；
  2) 每轮第一臂 t_home < 第二臂 t_home；第一臂 t_rec_done < 第二臂 switch_start；
  3) 每样本 device_sha256 等于当臂 APK 期望 SHA、amstart 为 Status: ok / COLD；
  4) 输出 perf/ORDER_VERIFY.json（含每轮实际顺序、安装/采样时间戳）。
"""
import os
import json
import glob
import hashlib
import datetime

HERE = os.path.dirname(os.path.abspath(__file__))
BASE = os.path.dirname(HERE)
PERF = os.path.join(BASE, "perf")
EXPECT = {
    "A": "41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8",
    "B": "25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe",
}
PREREG = {1: "AB", 2: "BA", 3: "AB", 4: "BA", 5: "AB"}


def now():
    return datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S.%f")[:-3]


def main():
    out = {"verified_at": now(), "prereg_order": {str(k): v for k, v in PREREG.items()},
           "rounds": [], "errors": []}
    ok_all = True
    for r in range(1, 6):
        inst = {}
        for arm in ("A", "B"):
            p = os.path.join(PERF, "R%d_%s_install.json" % (r, arm))
            inst[arm] = json.load(open(p, encoding="utf-8"))
        ordered = sorted(inst.values(), key=lambda x: x["switch_start"])
        actual = "".join(x["arm"] for x in ordered)
        sample = {arm: json.load(open(os.path.join(PERF, "R%d_%s_sample.json" % (r, arm)), encoding="utf-8"))
                  for arm in ("A", "B")}
        am = {}
        for arm in ("A", "B"):
            t = open(os.path.join(PERF, "R%d_%s_amstart.txt" % (r, arm)), encoding="utf-8", errors="replace").read()
            am[arm] = {"status_ok": "Status: ok" in t, "cold": "LaunchState: COLD" in t}
        first, second = ordered[0], ordered[1]
        checks = {
            "actual_order": actual,
            "prereg_order": PREREG[r],
            "order_match": actual == PREREG[r],
            "first_arm_is": first["arm"],
            "second_arm_is": second["arm"],
            "first_install_before_second_install": first["switch_start"] < second["switch_start"],
            "first_t_home_before_second_t_home": sample[first["arm"]]["t_home"] < sample[second["arm"]]["t_home"],
            "first_t_rec_done_before_second_switch": sample[first["arm"]]["t_rec_done"] < second["switch_start"],
            "all_device_sha_match": all(inst[a]["device_after"]["device_sha256"] == EXPECT[a] for a in ("A", "B")),
            "first_install_time": {a: inst[a]["device_after"]["firstInstallTime"] for a in ("A", "B")},
            "all_first_install_same": len(set(inst[a]["device_after"]["firstInstallTime"] for a in ("A", "B"))) == 1,
            "all_am_status_ok": all(am[a]["status_ok"] for a in ("A", "B")),
            "all_am_cold": all(am[a]["cold"] for a in ("A", "B")),
            "install_modes": {a: inst[a]["mode"] for a in ("A", "B")},
            "switch_start": {a: inst[a]["switch_start"] for a in ("A", "B")},
            "t_home": {a: sample[a]["t_home"] for a in ("A", "B")},
            "t_rec_done": {a: sample[a]["t_rec_done"] for a in ("A", "B")},
        }
        out["rounds"].append({"round": r, **checks})
        bool_keys = [k for k, v in checks.items() if isinstance(v, bool)]
        if not all(checks[k] for k in bool_keys):
            ok_all = False
            out["errors"].append("round R%d failed: %s" % (r, {k: checks[k] for k in bool_keys if not checks[k]}))
        print("R%d prereg=%s actual=%s order_match=%s first=%s second=%s t_home=%s/%s" % (
            r, PREREG[r], actual, checks["order_match"], first["arm"], second["arm"],
            sample[first["arm"]]["t_home"], sample[second["arm"]]["t_home"]))
    out["result"] = "PASS" if ok_all else "FAIL"
    out["note"] = "independent recomputation from raw install/sample/amstart files; frozen script tail-check bug (int('R1')) noted separately"
    with open(os.path.join(PERF, "ORDER_VERIFY.json"), "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, indent=1)
    print("RESULT", out["result"])


if __name__ == "__main__":
    main()
