#!/usr/bin/env python3
# 证道终端第一方原型 · zd_sv 基准结果汇总（读取 bench_result.txt）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
import statistics
import sys


def parse(path):
    sections = {}
    current = None
    meta = {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            line = raw.strip()
            if not line:
                continue
            if line.startswith("BENCH_SECTION "):
                fields = dict(p.split("=", 1) for p in line.split()[1:] if "=" in p)
                current = ("time", fields.get("mode", "?"), fields.get("scenario", "?"),
                           int(fields.get("round", "0")), fields.get("warmup", "0") == "1")
                sections.setdefault(current, [])
                continue
            if line.startswith("BENCH_STATS_SECTION "):
                fields = dict(p.split("=", 1) for p in line.split()[1:] if "=" in p)
                current = ("stats", "zd_sv", fields.get("scenario", "?"), 0, False)
                sections.setdefault(current, [])
                continue
            if line.startswith("ZD_SV_STATS ") and current and current[0] == "stats":
                sections[current].append(line)
                continue
            if line.startswith("BENCH ") and current and current[0] == "time":
                parts = line.split()
                if len(parts) == 4:
                    sections[current].append(line)
                continue
            if line.startswith("BENCH ") or line == "BENCH_DONE":
                continue
            if line.startswith("BENCH_"):
                if "=" in line:
                    k, v = line.split("=", 1)
                    meta[k] = v
                continue
    return meta, sections


def median_bench(sections, mode, scenario):
    values = {}
    for (kind, m, sc, _rnd, warm), lines in sections.items():
        if kind != "time" or m != mode or sc != scenario or warm:
            continue
        for line in lines:
            parts = line.split()
            if len(parts) == 4 and parts[0] == "BENCH" and parts[1] == scenario:
                values.setdefault(int(parts[2]), []).append(int(parts[3]))
    out = {}
    for ops, raw in values.items():
        samples = [v / ops for v in raw]
        out[ops] = (statistics.median(samples), min(samples), max(samples), len(samples))
    return out


def stats_line(sections, scenario):
    for (kind, _m, sc, _rnd, _warm), lines in sections.items():
        if kind == "stats" and sc == scenario and lines:
            fields = {}
            for part in lines[-1].split()[1:]:
                if "=" in part:
                    k, v = part.split("=", 1)
                    try:
                        fields[k] = int(v)
                    except ValueError:
                        fields[k] = v
            return fields
    return {}


def fmt_time(scenario, ns_per_op):
    if scenario == "exec_100":
        return "%.2f ms" % (ns_per_op / 1e6)
    return "%.2f µs" % (ns_per_op / 1e3)


def main():
    if len(sys.argv) < 2:
        print("usage: bench_summary.py <bench_result.txt>", file=sys.stderr)
        return 2
    meta, sections = parse(sys.argv[1])
    scenarios = ["open_close", "stat", "readlink", "open_read_close",
                 "walk_2000", "exec_100", "mt_open_4x"]
    print("ABI=%s PAGE_SIZE=%s ROUNDS=%s FAILS=%s" % (
        meta.get("BENCH_ABI", "?"), meta.get("BENCH_PAGE_SIZE", "?"),
        meta.get("BENCH_ROUNDS", "?"), meta.get("BENCH_FAILS", "?")))
    print("")
    print("| 场景 | 原生中位数 | 原生范围 | zd_sv 中位数 | zd_sv 范围 | 倍数 |")
    print("|---|---:|---:|---:|---:|---:|")
    for sc in scenarios:
        n = median_bench(sections, "native", sc)
        z = median_bench(sections, "zd_sv", sc)
        if not n or not z:
            print("| %s | MISSING | - | MISSING | - | - |" % sc)
            continue
        ops = sorted(set(n) & set(z))
        if not ops:
            print("| %s | MISSING | - | MISSING | - | - |" % sc)
            continue
        ops = ops[0]
        n_med, n_min, n_max, n_cnt = n[ops]
        z_med, z_min, z_max, z_cnt = z[ops]
        print("| %s | %s | %s–%s | %s | %s–%s | %.2fx |" % (
            sc, fmt_time(sc, n_med), fmt_time(sc, n_min), fmt_time(sc, n_max),
            fmt_time(sc, z_med), fmt_time(sc, z_min), fmt_time(sc, z_max),
            z_med / n_med if n_med else 0))
    print("")
    print("| zd_sv 统计 | traps | openat | newfstatat | readlinkat | resolve | steps | symlinks | fdlookup | exec | vfork | clone3 |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|")
    for sc in scenarios:
        s = stats_line(sections, sc)
        if not s:
            print("| %s | MISSING | | | | | | | | | | |" % sc)
            continue
        print("| %s | %s | %s | %s | %s | %s | %s | %s | %s | %s | %s | %s |" % (
            sc,
            s.get("traps", 0), s.get("openat", 0), s.get("newfstatat", 0),
            s.get("readlinkat", 0), s.get("resolve", 0), s.get("steps", 0),
            s.get("symlinks", 0), s.get("fdlookup", 0), s.get("exec", 0),
            s.get("vfork", 0), s.get("clone3", 0)))
    ok = True
    if meta.get("BENCH_SUITE_DONE") != "1" or meta.get("BENCH_FAILS") != "0":
        ok = False
    for sc in scenarios:
        if not median_bench(sections, "native", sc) or not median_bench(sections, "zd_sv", sc):
            ok = False
        if not stats_line(sections, sc):
            ok = False
    print("")
    print("BENCH_SUMMARY_OK=1" if ok else "BENCH_SUMMARY_OK=0")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())