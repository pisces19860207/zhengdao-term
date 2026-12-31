#!/usr/bin/env python3
"""独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。

M3 读数对照：比较 C 基线 app_result 与 Rust 路径 app_result 的三套件区块
（smoke-paths / smoke-pathfuzz / smoke-policy），逐行比对并汇总关键读数。
用法：python3 tools/zd-sv/diff/m3-compare-readings.py <c_app_result> <rust_app_result>
退出码 0 = 三套件区块逐行一致且关键计数一致；1 = 存在差异。
"""
import re
import sys


def read(path):
    with open(path, 'r', encoding='utf-8', errors='replace') as f:
        return [ln.rstrip('\n').rstrip('\r') for ln in f]


def block(lines, start_pat, end_pat):
    out = []
    on = False
    for ln in lines:
        if not on:
            if re.match(start_pat, ln):
                on = True
                out.append(ln)
            continue
        out.append(ln)
        if re.match(end_pat, ln):
            break
    return out


def norm(block_lines):
    res = []
    for ln in block_lines:
        if ln.startswith('PATHFUZZ_SEED='):
            res.append('PATHFUZZ_SEED=<ignored>')
        else:
            res.append(ln)
    return res


def main():
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    base = read(sys.argv[1])
    rust = read(sys.argv[2])

    specs = [
        ('SMOKE_PATHS', r'^--SMOKE_PATHS--$', r'^SMOKE_PATHS_EXIT='),
        ('SMOKE_PATHFUZZ', r'^--SMOKE_PATHFUZZ--$', r'^SMOKE_PATHFUZZ_EXIT='),
        ('SMOKE_POLICY', r'^--SMOKE_POLICY--$', r'^SMOKE_POLICY_EXIT='),
    ]
    rc = 0
    for name, sp, ep in specs:
        b = norm(block(base, sp, ep))
        r = norm(block(rust, sp, ep))
        diffs = []
        if len(b) != len(r):
            diffs.append('length base=%d rust=%d' % (len(b), len(r)))
        for i in range(min(len(b), len(r))):
            if b[i] != r[i]:
                diffs.append('line %d: base=%r rust=%r' % (i, b[i], r[i]))
                if len(diffs) > 20:
                    break
        status = 'IDENTICAL' if not diffs else 'DIFF'
        print('%s block_lines=%d/%d %s' % (name, len(b), len(r), status))
        for d in diffs[:20]:
            print('   ', d)
        if diffs:
            rc = 1

    for label, pat in [
        ('PATH_OK', r'^PATH_OK '),
        ('PATHFUZZ_CASES', r'^PATHFUZZ_CASES='),
        ('PATHFUZZ_CORPUS', r'^PATHFUZZ_CORPUS='),
        ('PATHFUZZ_COV_CELLS', r'^PATHFUZZ_COV_CELLS='),
        ('PATHFUZZ_COV_NOVEL', r'^PATHFUZZ_COV_NOVEL='),
        ('PATHFUZZ_ESCAPE_CHECKS', r'^PATHFUZZ_ESCAPE_CHECKS='),
        ('POLICY_OK', r'^POLICY_OK '),
        ('POLICY_CHECKS', r'^POLICY_CHECKS='),
    ]:
        bc = sum(1 for ln in base if re.match(pat, ln))
        rc_ = sum(1 for ln in rust if re.match(pat, ln))
        print('count %-24s base=%d rust=%d %s' % (label, bc, rc_, 'OK' if bc == rc_ else 'MISMATCH'))
        if bc != rc_:
            rc = 1
    return rc


if __name__ == '__main__':
    raise SystemExit(main())
