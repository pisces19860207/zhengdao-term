#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""E4 v5 MP4 完整性核验：文件 SHA-256 与 *_sample.json 的 mp4_sha256 一致 + ffmpeg 全量解码 rc=0。"""
import os, sys, json, hashlib, subprocess
base = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.chdir(base)
sys.path.insert(0, "scripts")
import e4v2_detect as D

ff = D.ffmpeg_exe()
lines = ["# MP4 decode/sha check time=%s" % __import__("datetime").datetime.now().strftime("%Y-%m-%d %H:%M:%S")]
ok_all = True
for r in range(1, 6):
    for arm in ("A", "B"):
        tag = "R%d_%s" % (r, arm)
        p = "perf/%s.mp4" % tag
        info = json.load(open("perf/%s_sample.json" % tag, encoding="utf-8"))
        h = hashlib.sha256(open(p, "rb").read()).hexdigest()
        size = os.path.getsize(p)
        sha_ok = (h == info.get("mp4_sha256")) and (size == info.get("mp4_bytes"))
        pr = subprocess.run([ff, "-v", "error", "-i", p, "-f", "null", "-"], capture_output=True, text=True, timeout=180)
        dec_ok = pr.returncode == 0
        ok_all = ok_all and sha_ok and dec_ok
        lines.append("%s bytes=%d sha256=%s sha_match_json=%s decode_rc=%s decode_ok=%s" % (
            tag, size, h, sha_ok, pr.returncode, dec_ok))
        print(tag, size, sha_ok, dec_ok)
lines.append("ALL_OK=%s" % ok_all)
open("perf/MP4_DECODE_CHECK.txt", "w", encoding="utf-8").write("\n".join(lines) + "\n")
print("ALL_OK", ok_all)
