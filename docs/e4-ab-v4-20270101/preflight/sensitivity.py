import sys, json, os
base = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.chdir(base)
sys.path.insert(0, "scripts")
import e4v2_detect as D

res = json.load(open("perf/detection_results.json"))
out = {}
for tag in sorted(k for k in res if k.endswith("_B")):
    r = D.analyze("perf/%s.mp4" % tag)
    info, seq = r[0], r[1]
    ar = info["app_ready_frame"]
    settled_prompt = None
    for m in seq:
        if m["i"] < ar:
            continue
        if m["dark"] >= 0.50 and m["settled"] >= 0.90 and m["salmon"] >= 300 and m["wbelow"] <= 100:
            settled_prompt = m["i"]
            break
    e = (settled_prompt - ar) / 30.0 if settled_prompt is not None else None
    out[tag] = {"app_ready": ar, "frozen_prompt": info["prompt_first_frame"], "frozen_E2E": info["E2E_s"],
                "settled_prompt": settled_prompt, "settled_E2E": round(e, 4) if e is not None else None}
    print(tag, out[tag])
json.dump(out, open("perf/sensitivity_settled.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)
