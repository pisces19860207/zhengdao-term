#!/usr/bin/env python3
"""校验 docs/PROOT-SYSCALL-MATRIX.md 与 proot 夹具/单测一致（P5 第 29 项门禁）。

- 第一张表至少 40 条唯一 syscall，每条都有回归夹具标注；
- PASS(name) 必须真实存在于 tools/proot-fixtures/*.c；
- unit(file.rs::test) 必须在 rust/proot/src/file.rs 中存在同名测试；
- integration(token) 必须出现在 tools/proot-integration-test.sh；
- 高风险路径、未覆盖策略与 CI 接线必须留痕。
"""
from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DOC = ROOT / "docs" / "PROOT-SYSCALL-MATRIX.md"
FIXTURES = sorted((ROOT / "tools" / "proot-fixtures").glob("*.c"))
SCRIPT = ROOT / "tools" / "proot-integration-test.sh"
SRC = ROOT / "rust" / "proot" / "src"


def fail(msg: str) -> None:
    print(f"ERROR: {msg}", file=sys.stderr)
    sys.exit(1)


def main() -> None:
    text = DOC.read_text(encoding="utf-8")
    if "\u200b" in text or "\ufeff" in text:
        fail("PROOT-SYSCALL-MATRIX.md 含零宽空格/BOM")
    fixture_text = "\n".join(p.read_text(encoding="utf-8") for p in FIXTURES)
    if not FIXTURES:
        fail("tools/proot-fixtures 下没有夹具源码")
    script_text = SCRIPT.read_text(encoding="utf-8")

    rows: list[tuple[int, str, str, str]] = []
    for line in text.splitlines():
        if not line.startswith("| `"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 4:
            continue
        name = cells[0].strip("`")
        nr_raw = cells[1].strip("`")
        if not nr_raw.isdigit():
            continue
        rows.append((int(nr_raw), name, cells[2], cells[3]))

    if len(rows) < 40:
        fail(f"syscall 对照表只有 {len(rows)} 条，要求 >= 40")
    names = [r[1] for r in rows]
    if len(set(names)) != len(names):
        seen = set()
        dup = sorted({n for n in names if n in seen or seen.add(n)})
        fail(f"syscall 对照表存在重复项：{dup}")

    fixture_markers = set(re.findall(r'PASS\("([A-Za-z0-9_]+)"\)', fixture_text))
    used_markers: set[str] = set()
    used_units: set[str] = set()
    for nr, name, _sem, fixture_cell in rows:
        pass_markers = re.findall(r"PASS\(([A-Za-z0-9_]+)\)", fixture_cell)
        unit_specs = re.findall(r"unit\(([^)]+)\)", fixture_cell)
        integrations = re.findall(r"integration\(([^)]+)\)", fixture_cell)
        if not (pass_markers or unit_specs or integrations):
            fail(f"syscall {name}({nr}) 未标注任何回归夹具")
        for marker in pass_markers:
            if marker not in fixture_markers:
                fail(f"syscall {name} 的 PASS({marker}) 不在 tools/proot-fixtures/*.c 中")
            used_markers.add(marker)
        for spec in unit_specs:
            if "::" not in spec:
                fail(f"unit({spec}) 必须写成 file.rs::test_name")
            fname, test_name = spec.split("::", 1)
            src = SRC / fname
            if not src.is_file():
                fail(f"unit({spec}) 指向的源码不存在：{src}")
            if not re.search(rf"fn\s+{re.escape(test_name.replace('tests::', ''))}\s*\(", src.read_text(encoding="utf-8")):
                fail(f"unit({spec}) 指向的测试函数不存在于 {fname}")
            used_units.add(spec)
        for token in integrations:
            if token not in script_text:
                fail(f"syscall {name} 的 integration({token}) 未出现在 tools/proot-integration-test.sh")

    for required in ["syscall_matrix.c", "seccomp_reset.c", "thread_clone.c", "zd-findgrep-stress.sh"]:
        if required not in script_text:
            fail(f"tools/proot-integration-test.sh 未接入夹具：{required}")

    lowered = text.lower()
    for term in [
        "fork/clone",
        "execve",
        "execveat",
        "link2symlink",
        "process_vm_readv",
        "mmap",
        "dirfd",
        "at_fdcwd",
        "enametoolong",
        "clone3",
        "enosys",
        "sigsys",
        "so_peercred",
        "exdev",
    ]:
        if term not in lowered:
            fail(f"PROOT-SYSCALL-MATRIX.md 缺少高风险项留痕：{term}")

    policy = (SRC / "policy.rs").read_text(encoding="utf-8")
    if "NR_CLONE3" not in policy or "ENOSYS" not in policy:
        fail("rust/proot/src/policy.rs 未保留 clone3 fail-closed 策略")
    if "unsupported_syscall_errno" not in policy:
        fail("rust/proot/src/policy.rs 缺少 unsupported_syscall_errno")
    if "unsupported_syscall_errno" not in (SRC / "tracer.rs").read_text(encoding="utf-8"):
        fail("tracer.rs 未调用 unsupported_syscall_errno")

    print(
        f"proot matrix OK: {len(rows)} syscalls, {len(used_markers)} PASS markers, "
        f"{len(used_units)} unit refs"
    )


if __name__ == "__main__":
    main()