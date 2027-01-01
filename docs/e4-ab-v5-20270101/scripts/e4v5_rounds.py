#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 v5 顺序强制性能编排（预注册冻结脚本，2027-01-01）。

背景：E4 v4 的轮次编排只把 order=BA 写成标签，实际对每轮固定 A 后 B 执行，
导致 R2/R4 违反预注册顺序（独立复审阻断 B1）。v5 以本脚本强制并验证顺序。

职责：
  1) 正式轮次顺序只由本文件硬编码的 PREREG_ORDER 决定，正式模式命令行不接受顺序参数：
     R1=AB, R2=BA, R3=AB, R4=BA, R5=AB。
  2) 每个样本开始前显式“安装/校验目标臂”：读设备当前 base.apk SHA-256；
     若不是目标臂则 `adb install -r <该臂 APK>` 并再次校验；若已是目标臂则只校验不重装。
     任一校验失败（宿主 APK SHA/字节、设备 base.apk SHA、versionCode/versionName、install 失败）
     立即中止并写 ORDER_ABORT.json，退出码 3。
  3) 安装/校验完成后固定等待 8.0 秒，再调用冻结 e4v5_perf.py sample（与 v4 相同流程）。
  4) 每样本记录 R{r}_{arm}_install.txt/.json；每轮结束后校验 actual_order == PREREG_ORDER[r]、
     两臂样本时间单调（第一臂 t_home < 第二臂 t_home、第一臂 t_rec_done < 第二臂 switch_start），
     写 R{r}_env.txt（含 prereg_order 与 actual_order）与 ORDER_CHECK.json。

用法：
  python e4v5_rounds.py plan
  python e4v5_rounds.py pilot <order> <outdir>     # 仅预飞：order 只允许 AB/BA，不计正式统计
  python e4v5_rounds.py run <outdir>               # 正式 R1..R5（硬编码顺序，拒绝已有正式样本的目录）
"""
import subprocess
import sys
import os
import json
import hashlib
import datetime
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ADB = os.environ.get("ADB", "adb")
PY = sys.executable

PKG = "com.example.zhengdao.term"
APK = {
    "A": r"C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-e4-ab-v4-armA\app\build\outputs\apk\release\app-release.apk",
    "B": r"C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-rustify-cutover\app\build\outputs\apk\release\app-release.apk",
}
APK_SHA = {
    "A": "41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8",
    "B": "25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe",
}
APK_BYTES = {"A": 11802181, "B": 12001051}
VERSION_CODE = "28"
VERSION_NAME = "0.2.7"

# 预注册 §3 写死的正式顺序（本表是唯一来源，命令行不能改）
PREREG_ORDER = {1: "AB", 2: "BA", 3: "AB", 4: "BA", 5: "AB"}
assert [PREREG_ORDER[i] for i in range(1, 6)] == ["AB", "BA", "AB", "BA", "AB"]

SEED_WAIT = 8.0          # 安装/校验完成后的固定等待（与 v4 一致）
INTRA_ROUND_SLEEP = 15.0  # 轮内第二臂前间隔（v4 同为 15s）
INTER_ROUND_COOLDOWN = 45.0


def now():
    return datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S.%f")[:-3]


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def adb(*args, timeout=60):
    p = subprocess.run([ADB, *args], capture_output=True, text=True, timeout=timeout,
                       encoding="utf-8", errors="replace")
    return p.returncode, p.stdout, p.stderr


def device_state():
    rc, out, err = adb("shell", "pm", "path", PKG)
    pm_path = ""
    for line in out.splitlines():
        line = line.strip()
        if line.startswith("package:"):
            pm_path = line[len("package:"):]
            break
    sha = None
    sha_raw = ""
    if pm_path:
        rc2, out2, err2 = adb("shell", "sha256sum", "'%s'" % pm_path)
        sha_raw = (out2 or "") + (err2 or "")
        tok = out2.strip().split()
        if tok and len(tok[0]) == 64:
            sha = tok[0]
    rc3, out3, err3 = adb("shell", "dumpsys package %s" % PKG)
    dump = out3 or ""
    vc = vn = first = last = None
    for line in dump.splitlines():
        s = line.strip()
        if s.startswith("versionCode="):
            vc = s.split("versionCode=")[1].split()[0]
        elif s.startswith("versionName="):
            vn = s.split("versionName=")[1].strip()
        elif s.startswith("firstInstallTime="):
            first = s.split("firstInstallTime=")[1].strip()
        elif s.startswith("lastUpdateTime="):
            last = s.split("lastUpdateTime=")[1].strip()
    return {
        "pm_path": pm_path, "device_sha256": sha, "sha_raw": sha_raw.strip(),
        "versionCode": vc, "versionName": vn, "firstInstallTime": first, "lastUpdateTime": last,
        "pm_path_rc": rc,
    }


def rootfs_marker_probe():
    """尽力探测 rootfs 就绪标记（release 版非 debuggable，shell 可能无权读；结果如实记录）。"""
    rc, out, err = adb("shell", "ls", "-la",
                       "/data/data/%s/files/rootfs/.zhengdao-rootfs-ok" % PKG)
    return {"rc": rc, "out": (out or "").strip(), "err": (err or "").strip()}


def abort(outdir, reason, extra=None):
    msg = {"time": now(), "aborted": True, "reason": reason}
    if extra:
        msg.update(extra)
    os.makedirs(outdir, exist_ok=True)
    with open(os.path.join(outdir, "ORDER_ABORT.json"), "w", encoding="utf-8") as f:
        json.dump(msg, f, ensure_ascii=False, indent=1)
    print("ABORT: %s" % reason, flush=True)
    sys.exit(3)


def install_or_verify(outdir, prefix, round_no, pos, prereg_order, arm, outdir_check=True):
    """显式安装/校验目标臂。prefix 形如 R1 / P1。失败即 abort。"""
    tag = "%s_%s" % (prefix, arm)
    t0 = now()
    apk = APK[arm]
    rec = {
        "tag": tag, "round": round_no, "position": pos, "prereg_order": prereg_order, "arm": arm,
        "switch_start": t0, "host_apk": apk,
    }
    lines = []
    lines.append("===== E4 v5 switch to arm %s for %s (round=%s pos=%s prereg_order=%s) at %s =====" % (
        arm, tag, round_no, pos, prereg_order, t0))
    lines.append("-- expected arm base.apk sha256: %s" % APK_SHA[arm])
    if not os.path.isfile(apk):
        abort(outdir, "host apk missing: %s" % apk, {"sample": tag})
    h = sha256_file(apk)
    size = os.path.getsize(apk)
    rec["host_sha256"] = h
    rec["host_bytes"] = size
    lines.append("-- host apk sha256: %s" % h)
    lines.append("-- host apk bytes: %d" % size)
    if h != APK_SHA[arm] or size != APK_BYTES[arm]:
        abort(outdir, "host apk sha/size mismatch for arm %s" % arm, {"sample": tag, "got": [h, size]})

    st0 = device_state()
    rec["device_before"] = st0
    lines.append("-- device before: pm_path=%s sha=%s versionCode=%s versionName=%s firstInstallTime=%s lastUpdateTime=%s" % (
        st0["pm_path"], st0["device_sha256"], st0["versionCode"], st0["versionName"],
        st0["firstInstallTime"], st0["lastUpdateTime"]))
    mode = "verify-only" if st0["device_sha256"] == APK_SHA[arm] else "install"
    rec["mode"] = mode
    lines.append("-- mode: %s" % mode)
    if mode == "install":
        rc, out, err = adb("install", "-r", apk, timeout=120)
        rec["install_rc"] = rc
        rec["install_out"] = (out or "").strip()
        rec["install_err"] = (err or "").strip()
        lines.append("-- adb install -r rc=%s" % rc)
        lines.append((out or "").strip())
        if err and err.strip():
            lines.append((err or "").strip())
        if rc != 0 or "Success" not in (out or ""):
            abort(outdir, "adb install -r failed for %s" % tag, {"sample": tag, "rc": rc})
        time.sleep(1.0)
        st1 = device_state()
    else:
        rec["install_rc"] = None
        st1 = st0
    rec["device_after"] = st1
    lines.append("-- device after: pm_path=%s sha=%s versionCode=%s versionName=%s firstInstallTime=%s lastUpdateTime=%s" % (
        st1["pm_path"], st1["device_sha256"], st1["versionCode"], st1["versionName"],
        st1["firstInstallTime"], st1["lastUpdateTime"]))
    # 严格校验
    if st1["device_sha256"] != APK_SHA[arm]:
        abort(outdir, "device base.apk sha mismatch after %s: got %s expected %s" % (
            mode, st1["device_sha256"], APK_SHA[arm]), {"sample": tag})
    if st1["versionCode"] != VERSION_CODE or st1["versionName"] != VERSION_NAME:
        abort(outdir, "device version mismatch after %s: %s/%s" % (
            mode, st1["versionCode"], st1["versionName"]), {"sample": tag})
    rec["switch_end"] = now()
    rec["marker_probe"] = rootfs_marker_probe()
    lines.append("-- rootfs marker probe (release build may deny shell): rc=%s out=%s err=%s" % (
        rec["marker_probe"]["rc"], rec["marker_probe"]["out"], rec["marker_probe"]["err"]))
    lines.append("-- switch_end: %s" % rec["switch_end"])

    base = os.path.join(outdir, "%s_install" % tag)
    with open(base + ".txt", "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    with open(base + ".json", "w", encoding="utf-8") as f:
        json.dump(rec, f, ensure_ascii=False, indent=1)
    print("INSTALL %s mode=%s sha=%s" % (tag, mode, st1["device_sha256"][:12]), flush=True)
    return rec


def run_sample(outdir, arm, tag):
    """调用冻结 e4v5_perf.py sample；返回 sample.json 内容。失败即 abort。"""
    cmd = [PY, os.path.join(HERE, "e4v5_perf.py"), "sample", arm, tag, outdir]
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=240,
                       encoding="utf-8", errors="replace")
    sj = os.path.join(outdir, "%s_sample.json" % tag)
    if p.returncode != 0 or not os.path.isfile(sj):
        abort(outdir, "frozen perf driver failed for %s (rc=%s)" % (tag, p.returncode),
              {"stdout": p.stdout[-800:], "stderr": p.stderr[-800:]})
    info = json.load(open(sj, encoding="utf-8"))
    mp4 = os.path.join(outdir, "%s.mp4" % tag)
    if not os.path.isfile(mp4) or os.path.getsize(mp4) <= 0:
        abort(outdir, "mp4 missing/empty for %s" % tag)
    # am start 状态检查（COLD/ok）
    am = os.path.join(outdir, "%s_amstart.txt" % tag)
    amtxt = open(am, encoding="utf-8", errors="replace").read() if os.path.isfile(am) else ""
    info["_am_status_ok"] = "Status: ok" in amtxt
    info["_am_cold"] = "LaunchState: COLD" in amtxt
    print("SAMPLE %s t_home=%s t_done=%s am_ok=%s cold=%s" % (
        tag, info.get("t_home"), info.get("t_rec_done"), info["_am_status_ok"], info["_am_cold"]), flush=True)
    return info


def ts(s):
    return datetime.datetime.strptime(s, "%Y-%m-%d %H:%M:%S.%f")


def run_one_round(outdir, r, prefix=None, order=None, tag_fmt=None):
    prefix = prefix or ("R%s" % r)
    if order is None:
        order = PREREG_ORDER[r]
    if order not in ("AB", "BA") or len(order) != 2 or order[0] == order[1]:
        abort(outdir, "invalid order %r" % order)
    print("=== ROUND %s order=%s start=%s ===" % (prefix, order, now()), flush=True)
    samps = []
    for pos, arm in enumerate(order, 1):
        if pos > 1:
            time.sleep(INTRA_ROUND_SLEEP)
        irec = install_or_verify(outdir, prefix, r, pos, order, arm)
        time.sleep(SEED_WAIT)
        tag = tag_fmt(arm) if tag_fmt else "%s_%s" % (prefix, arm)
        srec = run_sample(outdir, arm, tag)
        samps.append({"arm": arm, "position": pos, "install": irec, "sample": srec})
    actual = "".join(x["arm"] for x in samps)
    # 脚本内强制验证：实际顺序 == 预注册顺序
    if actual != order:
        abort(outdir, "actual order %s != prereg order %s" % (actual, order))
    # 时间单调验证：第一臂 t_home < 第二臂 t_home；第一臂采样完成 < 第二臂安装开始；安装先后
    a, b = samps[0], samps[1]
    checks = {
        "actual_order": actual,
        "prereg_order": order,
        "install_first_before_second": ts(a["install"]["switch_start"]) < ts(b["install"]["switch_start"]),
        "first_t_home_before_second_t_home": ts(a["sample"]["t_home"]) < ts(b["sample"]["t_home"]),
        "first_sample_done_before_second_install":
            ts(a["sample"]["t_rec_done"]) < ts(b["install"]["switch_start"]),
        "second_install_before_second_t_home": ts(b["install"]["switch_end"]) < ts(b["sample"]["t_home"]),
    }
    if not all(v is True for k, v in checks.items() if k not in ("actual_order", "prereg_order")):
        abort(outdir, "timestamp monotonicity check failed for round %s: %s" % (prefix, checks))
    if not (a["sample"]["_am_status_ok"] and b["sample"]["_am_status_ok"] and
            a["sample"]["_am_cold"] and b["sample"]["_am_cold"]):
        abort(outdir, "am start not ok/COLD in round %s" % prefix)
    done = now()
    with open(os.path.join(outdir, "%s_env.txt" % prefix), "w", encoding="utf-8") as f:
        f.write("# %s prereg_order=%s actual_order=%s first_arm=%s second_arm=%s done=%s\n" % (
            prefix, order, actual, a["arm"], b["arm"], done))
    entry = {
        "round": prefix, "prereg_order": order, "actual_order": actual, "done": done,
        "samples": [{
            "tag": tag_fmt(arm) if tag_fmt else "%s_%s" % (prefix, arm),
            "arm": arm, "position": pos,
            "install_mode": samps[pos - 1]["install"]["mode"],
            "switch_start": samps[pos - 1]["install"]["switch_start"],
            "switch_end": samps[pos - 1]["install"]["switch_end"],
            "device_sha256": samps[pos - 1]["install"]["device_after"]["device_sha256"],
            "t_home": samps[pos - 1]["sample"]["t_home"],
            "t_rec_done": samps[pos - 1]["sample"]["t_rec_done"],
            "t_am_start_issue": samps[pos - 1]["sample"]["t_am_start_issue"],
            "am_status_ok": samps[pos - 1]["sample"]["_am_status_ok"],
            "am_cold": samps[pos - 1]["sample"]["_am_cold"],
        } for pos, arm in enumerate(order, 1)],
        "checks": checks,
    }
    append_order_check(outdir, entry)
    print("=== ROUND %s prereg=%s actual=%s done=%s ===" % (prefix, order, actual, done), flush=True)
    return entry


def append_order_check(outdir, entry):
    path = os.path.join(outdir, "ORDER_CHECK.json")
    data = {"prereg_order_table": {str(k): v for k, v in PREREG_ORDER.items()}, "rounds": []}
    if os.path.isfile(path):
        try:
            data = json.load(open(path, encoding="utf-8"))
        except Exception:
            pass
    data["prereg_order_table"] = {str(k): v for k, v in PREREG_ORDER.items()}
    data["rounds"] = [x for x in data.get("rounds", []) if x.get("round") != entry["round"]]
    data["rounds"].append(entry)
    data["rounds"].sort(key=lambda x: x.get("round", ""))
    data["updated"] = now()
    with open(path, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, indent=1)


def has_formal_samples(outdir):
    if not os.path.isdir(outdir):
        return False
    for name in os.listdir(outdir):
        if name.startswith("R") and name.endswith("_sample.json"):
            return True
    return False


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    cmd = sys.argv[1]
    if cmd == "plan":
        print(json.dumps({"prereg_order": PREREG_ORDER,
                          "arms": {a: {"apk": APK[a], "sha256": APK_SHA[a], "bytes": APK_BYTES[a]} for a in ("A", "B")},
                          "seed_wait_s": SEED_WAIT, "intra_round_sleep_s": INTRA_ROUND_SLEEP,
                          "inter_round_cooldown_s": INTER_ROUND_COOLDOWN}, ensure_ascii=False, indent=1))
        return
    if cmd == "pilot":
        # 仅预飞：显式 order（AB/BA），outdir 不得为正式 perf 目录
        if len(sys.argv) != 4 or sys.argv[2] not in ("AB", "BA"):
            print("usage: e4v5_rounds.py pilot <AB|BA> <outdir>")
            sys.exit(2)
        order, outdir = sys.argv[2], sys.argv[3]
        os.makedirs(outdir, exist_ok=True)
        entry = run_one_round(outdir, "P1", prefix="P1", order=order,
                              tag_fmt=lambda arm: "P1_%s" % arm)
        with open(os.path.join(outdir, "PILOT_ORDER.json"), "w", encoding="utf-8") as f:
            json.dump(entry, f, ensure_ascii=False, indent=1)
        return
    if cmd == "run":
        if len(sys.argv) != 3:
            print("usage: e4v5_rounds.py run <outdir>")
            sys.exit(2)
        outdir = sys.argv[2]
        os.makedirs(outdir, exist_ok=True)
        if has_formal_samples(outdir):
            abort(outdir, "outdir already contains formal R*_sample.json; refusing to mix/reuse")
        for r in range(1, 6):
            run_one_round(outdir, r)
            if r < 5:
                time.sleep(INTER_ROUND_COOLDOWN)
        # 终检：五轮顺序与表一致
        data = json.load(open(os.path.join(outdir, "ORDER_CHECK.json"), encoding="utf-8"))
        got = {int(x["round"]): x["actual_order"] for x in data["rounds"]}
        if got != PREREG_ORDER:
            abort(outdir, "final order check failed: %s" % got)
        data["final_check"] = "PASS: R1..R5 actual order == PREREG_ORDER table"
        data["finished"] = now()
        with open(os.path.join(outdir, "ORDER_CHECK.json"), "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=1)
        print("ALL ROUNDS DONE order_check=PASS", flush=True)
        return
    print(__doc__)
    sys.exit(2)


if __name__ == "__main__":
    main()
