#!/usr/bin/env python3
"""独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。

M4.5/M5a 虚席 guest 桥读数对照：比较 C oracle 臂与 Rust 臂的 app_result.txt，
校验 vseat 硬门标记 / 51 项 case 全 PASS / *_FAILS=0 / M3+M4 回归读数一致。
用法：python3 tools/zd-sv/diff/m45-compare-readings.py <c_app_result> <rust_app_result>
退出码 0 = 读数与硬门标记一致；1 = 存在差异或缺失。
"""
import re
import sys


def load(path):
    with open(path, encoding='utf-8', errors='replace') as f:
        data = f.read().replace('\x00', '')
    return data.splitlines()


def readings(lines):
    text = '\n'.join(lines)
    r = {}
    r['path_ok'] = len([l for l in lines if l.startswith('PATH_OK ')])
    m = re.search(r'^PATHFUZZ_CASES=(\d+)$', text, re.M)
    r['pathfuzz'] = int(m.group(1)) if m else None
    m = re.search(r'^PATHFUZZ_COV_CELLS=(\d+)$', text, re.M)
    r['cov_cells'] = int(m.group(1)) if m else None
    m = re.search(r'^PATHFUZZ_ESCAPE_CHECKS=(\d+)$', text, re.M)
    r['escape'] = int(m.group(1)) if m else None
    m = re.search(r'^POLICY_CHECKS=(\d+)$', text, re.M)
    r['policy'] = int(m.group(1)) if m else None
    # EXEC_OK 口径与 M4 报告一致：全部 `EXEC_OK ` 行 44（其中 malformed_ 19）。
    r['exec_ok'] = len([l for l in lines if l.startswith('EXEC_OK ')])
    r['exec_malformed'] = len([l for l in lines if l.startswith('EXEC_OK malformed_')])
    cases = [l for l in lines if l.startswith('ZD_VSEAT_CASE ')]
    r['vseat_cases'] = len(cases)
    r['vseat_pass'] = len([l for l in cases if l.endswith('=PASS')])
    r['vseat_fail'] = len([l for l in cases if l.endswith('=FAIL')])
    r['vseat_fails_zero'] = len([l for l in lines if re.match(r'^ZD_VSEAT_[A-Z0-9_]*FAILS=0$', l)])
    r['vseat_assert_fail'] = len([l for l in lines if l.startswith('ZD_VSEAT_ASSERT_FAIL')])
    r['vseat_fail_lines'] = len([l for l in lines if l.startswith('ZD_VSEAT_FAIL:') or l == 'ZD_VSEAT_FAIL=1'])
    r['probe_done'] = any(l == 'PROBE_DONE=1' for l in lines)
    r['hard_gate_ok'] = len([l for l in lines if re.match(r'^ZD_VSEAT_T35A_[A-Z0-9_]+_HARD_GATE_OK$', l)])
    return r


MARKERS = [
    'ZD_VSEAT_T35A_BATCH1_OK', 'ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK',
    'ZD_VSEAT_HOST_SURVIVED_OK', 'ZD_VSEAT_STATIC_RAW_OK',
    'ZD_VSEAT_TTY_IDENTITY_OK', 'ZD_VSEAT_EXEC_SEAT_OK',
    'ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK',
    'ZD_VSEAT_T35A_B2_OK', 'ZD_VSEAT_T35A_B2_HARD_GATE_OK',
    'ZD_VSEAT_T35A_B3_OK', 'ZD_VSEAT_T35A_B3_HARD_GATE_OK',
    'ZD_VSEAT_T35A_B4_OK', 'ZD_VSEAT_T35A_B4_HARD_GATE_OK',
    'ZD_VSEAT_T35A_PARITY_P0_OK', 'ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_OK',
    'ZD_VSEAT_T35A_P0S_SPLIT_OK', 'ZD_VSEAT_T35A_P0S_SPLIT_HARD_GATE_OK',
    'ZD_VSEAT_T35A_P0S_CLOSEOUT_OK', 'ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_OK',
    'ZD_SV_PATHS_SMOKE_OK', 'ZD_SV_PATHFUZZ_SMOKE_OK', 'ZD_SV_POLICY_SMOKE_OK',
    'ZD_SV_EXEC_SMOKE_OK', 'SMOKE_EXEC_EXIT=0', 'EXEC_TESTS_FAIL=0',
]

# 环境噪声字段：PID/进程组号/耗时/交互式转录输出长度（受提示符与分块时序影响）。
NOISE_FIELDS = re.compile(
    r'(elapsed_ms|_[A-Z0-9_]*_MS|mod_len|rest_len|pid|pgrp|pgid|sid|fg_pgid|bash_pid|'
    r'guest_pid|host_pid|fg|started|bg1|bgread_bash|bgread_started|tcset_started|'
    r'tostop_started|exec_final_pgrp|guest_pgrp)'
)


def canon(lines):
    out = []
    for l in lines:
        # 只接受真正的读数/标记行：行首即 ZD_VSEAT_，或仅带交互式 shell 提示符前缀
        # （`$ ZD_VSEAT_...` / `I have no name!@host:/$ ZD_VSEAT_...`）；命令回显行
        # （含 `echo ZD_VSEAT_` 等）与转录噪声不参与对照。
        if l.startswith('ZD_VSEAT_'):
            s = l
        else:
            m = re.match(r'^(?:\$ |I have no name!@[^:]*:\S*\$\s*)(ZD_VSEAT_.*)$', l)
            if not m:
                continue
            s = m.group(1)
        if s.startswith('ZD_VSEAT_DIAG') or s.startswith('ZD_VSEAT_GUEST_'):
            continue
        if "'" in s or '"' in s:
            continue
        # 掩蔽进程号/耗时类数字（PID/pgrp/pgid/sid/started/ms，大小写不敏感）。
        s = re.sub(r'(?i)([a-z0-9_]*(?:pid|pgrp|pgid|sid|started|ms))=\d+', r'\1=N', s)
        s = re.sub(r'(?i)\b([a-z0-9_]*(?:bg1|bgread_bash|tcgetsid_libc))=\d+', r'\1=N', s)
        s = re.sub(r'(?i)\bfg=\d+', 'fg=N', s)
        s = re.sub(r'^(ZD_VSEAT_PYTTY \S+ \S+) \d+$', r'\1 N', s)
        s = re.sub(r'^(ZD_VSEAT_WINCH_READY=\d+) pid=\d+', r'\1 pid=N', s)
        s = re.sub(r'\bguest_pid=\d+', 'guest_pid=N', s)
        s = re.sub(r'\bhost_pid=\d+', 'host_pid=N', s)
        # 交互式转录里的提示符/作业控制行（shell 调度顺序噪声）。
        if re.match(r'^ZD_VSEAT_(JOB:|B2_TUI_(WATCH|LESS)_(START|SUMMARY)|B2_STTY_READING)', s):
            # 仅保留稳定的 ok 标志与行数/尺寸类字段数值语义：这里按整行键+标志比较。
            s = re.sub(r'\b\d+\b', 'N', s)
            s = re.sub(r'key_growth=N', 'key_growth=N', s)
        out.append(s)
    return out


def main():
    if len(sys.argv) != 3:
        print('usage: m45-compare-readings.py <c_oracle_app_result> <rust_app_result>')
        return 2
    c = load(sys.argv[1])
    r = load(sys.argv[2])
    rc = readings(c)
    rr = readings(r)
    keys = ['path_ok', 'pathfuzz', 'cov_cells', 'escape', 'policy', 'exec_ok',
            'exec_malformed', 'vseat_cases', 'vseat_pass', 'vseat_fail',
            'vseat_fails_zero', 'vseat_assert_fail', 'vseat_fail_lines',
            'hard_gate_ok']
    ok = True
    print('== readings (C oracle | Rust) ==')
    for k in keys:
        mark = '' if rc[k] == rr[k] else '  <-- DIFF'
        if rc[k] != rr[k]:
            ok = False
        print(f'{k}: c={rc[k]} rust={rr[k]}{mark}')
    print(f'probe_done: c={rc["probe_done"]} rust={rr["probe_done"]}')
    if not rr['probe_done']:
        ok = False
    for name, lines in (('C', c), ('Rust', r)):
        missing = [m for m in MARKERS if m not in lines]
        if missing:
            ok = False
            print(f'{name} missing markers: {missing}')
    if rr['vseat_cases'] != 51 or rr['vseat_pass'] != 51 or rr['vseat_fail'] != 0:
        ok = False
        print('Rust vseat case gate not 51/51 PASS')
    if rr['vseat_fail_lines'] != 0 or rr['vseat_assert_fail'] != 0:
        ok = False
    exp = dict(path_ok=114, pathfuzz=950, policy=98, exec_ok=44, exec_malformed=19,
               vseat_cases=51, vseat_pass=51, vseat_fail=0, vseat_fails_zero=4,
               vseat_assert_fail=0, vseat_fail_lines=0, hard_gate_ok=7)
    for k, v in exp.items():
        if rc[k] != v or rr[k] != v:
            ok = False
            print(f'expected {k}={v} but c={rc[k]} rust={rr[k]}')
    cs = sorted(canon(c))
    rs = sorted(canon(r))
    only_c = [l for l in cs if l not in rs]
    only_r = [l for l in rs if l not in cs]
    print(f'== canonical vseat lines: c={len(cs)} rust={len(rs)} only_c={len(only_c)} only_r={len(only_r)}')
    for l in only_c[:20]:
        print('  C-only :', l)
    for l in only_r[:20]:
        print('  Rust-only:', l)
    if only_c or only_r:
        ok = False
    print('M45_COMPARE_RESULT=' + ('OK' if ok else 'DIFF'))
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
