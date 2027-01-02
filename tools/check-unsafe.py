#!/usr/bin/env python3
"""unsafe 边界门禁（P5 第 30 项）。

规则：
1. `rust/*/src/**/*.rs` 中新增 `unsafe` 只能出现在明确列出的 FFI / syscall 薄封装
   文件（ALLOWED_PREFIXES）里，业务模块一律禁止；
2. 新增的每一处 `unsafe` 必须紧邻上方带 `// SAFETY: <不变式与调用前提>`（最多向上看
   3 行，允许中间夹 `#[cfg(...)]` 等属性/空行）；
3. 存量 `unsafe` 以 `tools/unsafe-baseline.tsv` 做逐文件逐行文本计数豁免——行号移动
   不影响，新增同文本行会超出基线计数而触发失败。存量清理时同步 `--write-baseline`；
4. 禁止用 `//` 注释之外的 `unsafe` 词汇绕过：只统计去掉行注释后的代码；块注释按行
   跳过（`*` 开头或 `/*` 开头）。

不依赖第三方工具；`python3 tools/check-unsafe.py` 可直接在 CI 与本机运行。
"""
from __future__ import annotations

import collections
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
RUST_DIR = ROOT / "rust"
BASELINE = ROOT / "tools" / "unsafe-baseline.tsv"

# 允许出现 unsafe 的薄封装边界（相对仓库根）。新增边界必须在此登记并在审计文档
# docs/UNSAFE-AUDIT.md 写清不变式与风险级别。
ALLOWED_PREFIXES = (
    "rust/proot/src/",          # ptrace/syscall 翻译器、ELF loader（独立进程边界）
    "rust/probe/src/linux.rs",  # 内核能力探测（ptrace/pipe）
    "rust/pty/src/",            # openpty/ioctl/termios 系统调用 ABI
    "rust/session/src/host.rs", # 会话宿主进程组/信号/PTY syscall
    "rust/zd_vseat/src/unix.rs", # 虚席 host 共享页 mmap/volatile、fork/kill/waitpid/poll/recv 薄封装
    "rust/zd_sv/src/sys.rs",    # zd_sv M3 resolve 桥唯一 unsafe 边界：C 引擎态 FFI/raw syscall 门薄封装
    "rust/zd_sv/src/state.rs",  # zd_sv M5 引擎全局态：Raw<T> 静态裸访问器（语义与 C static 读写等价，调用方持独占语义）
    "rust/zd_sv/src/dispatch.rs", # zd_sv M5 dispatch：u64/字节栈视图（bytes_u64/bytes_mut_of 语义）与 dirent 带界字段读取的裸视图
    "rust/zd_sv/src/init.rs",   # zd_sv M5 构造器：libc getenv/realpath/getauxval FFI、.init_array 登记、引擎态初始化
    "rust/zd_sv/src/pure.rs",   # zd_sv M5 纯 Rust glue：zd_c_* 引擎态基址/uc 字段/ucontext 访问（布局经 _Static_assert/const assert 锁定）
    "rust/zd_sv/src/tramp.rs",  # zd_sv M5 gate/跳板汇编（global_asm!）与 extern 符号声明
    "rust/zd_sv/src/signal.rs", # zd_sv M5 SIGSYS handler：guest handler 函数指针调用经 sys.rs transmute 封装、rt_sigreturn 信号帧清洗
    "rust/zd_sv_launch/src/main.rs", # 启动器 Rust 等价：execv/perror 薄 FFI（M1 新增，M3 补登记）
    "rust/zdjni/src/",          # JNI FFI：唯一 Kotlin↔Rust 边界
    "rust/core/src/android_jni.rs",  # jni 0.21 指针桥接（仅平台证书验证器初始化）
    "rust/scene3d/src/renderer.rs",  # wgpu 外部句柄/GPU 资源 FFI
    "rust/core/src/tmpmanager.rs",   # /tmp openat/fstatat/unlinkat 目录句柄
    "rust/core/src/docpeer.rs",      # 文档桥 UDS SO_PEERCRED 对端 UID 查询
    "rust/core/src/acpfs.rs",        # ACP 文件能力 openat/fstatat/readlinkat/mkdirat/renameat 目录句柄
    "rust/core/src/agentstore.rs",   # Agent 卸载 openat/fstatat/unlinkat 目录句柄
    "rust/core/src/guestexec.rs",    # guest 子进程 spawn/kill/wait syscall
    "rust/core/src/acpsession.rs",   # ACP 终端独立进程组/管道 syscall
    "rust/core/src/acpterm.rs",      # ACP terminal 子进程生命周期 syscall
    "rust/core/src/workbench.rs",    # 进程组探活/发送信号 syscall
)

UNSAFE_RE = re.compile(r"\bunsafe\b")
SAFETY_RE = re.compile(r"\bSAFETY\s*:")


def code_part(line: str) -> str:
    """去掉行注释（字符串里的 // 极少数；本仓 unsafe 不在 URL 字符串行上）。"""
    # 近似处理：URL 字符串 "https://..." 会被截断，但那种行不含 unsafe。
    return line.split("//", 1)[0]


def walk_rust_sources() -> list[pathlib.Path]:
    out: list[pathlib.Path] = []
    for crate in sorted(RUST_DIR.iterdir()):
        src = crate / "src"
        if not src.is_dir():
            continue
        out.extend(sorted(p for p in src.rglob("*.rs") if p.is_file()))
    return out


def scan() -> list[tuple[str, int, str]]:
    """返回 (relpath, lineno, stripped_code_line)。"""
    hits: list[tuple[str, int, str]] = []
    for p in walk_rust_sources():
        rel = p.relative_to(ROOT).as_posix()
        lines = p.read_text(encoding="utf-8", errors="replace").splitlines()
        in_block = False
        for i, raw in enumerate(lines):
            stripped = raw.strip()
            if in_block:
                if "*/" in stripped:
                    in_block = False
                continue
            if stripped.startswith("/*"):
                if "*/" not in stripped:
                    in_block = True
                continue
            if stripped.startswith("//"):
                continue
            code = code_part(raw)
            if UNSAFE_RE.search(code):
                hits.append((rel, i + 1, code.strip()))
    return hits


def has_safety(lines: list[str], lineno: int) -> bool:
    # lineno 为 1-based；向上最多看 3 个物理行（允许属性/空行夹在中间）。
    for j in range(max(0, lineno - 4), lineno - 1):
        if SAFETY_RE.search(lines[j]):
            return True
    return False


def load_baseline() -> collections.Counter[tuple[str, str]]:
    counter: collections.Counter[tuple[str, str]] = collections.Counter()
    if not BASELINE.is_file():
        return counter
    for raw in BASELINE.read_text(encoding="utf-8").splitlines():
        if not raw or raw.startswith("#"):
            continue
        parts = raw.split("\t")
        if len(parts) != 3:
            continue
        rel, count, snippet = parts
        counter[(rel, snippet)] += int(count)
    return counter


def write_baseline(hits: list[tuple[str, int, str]]) -> None:
    grouped: collections.Counter[tuple[str, str]] = collections.Counter()
    for rel, _lineno, snippet in hits:
        grouped[(rel, snippet)] += 1
    rels = sorted({k[0] for k in grouped})
    lines = [
        "# 存量 unsafe 基线（由 tools/check-unsafe.py --write-baseline 生成）。",
        "# 格式：相对路径<TAB>计数<TAB>去行注释后的代码行（行号不固定，避免挪行产生噪音）。",
        "# 只允许在清理存量 unsafe 时同步减小；新增 unsafe 必须走允许模块 + SAFETY 注释。",
    ]
    for rel in rels:
        snippets = sorted((sn, n) for (r, sn), n in grouped.items() if r == rel)
        for snippet, n in snippets:
            lines.append(f"{rel}\t{n}\t{snippet}")
    BASELINE.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"已写入基线：{BASELINE.relative_to(ROOT)}（{sum(grouped.values())} 处）")


def main() -> int:
    hits = scan()
    lines_cache = {
        p.relative_to(ROOT).as_posix(): p.read_text(encoding="utf-8", errors="replace").splitlines()
        for p in walk_rust_sources()
    }

    if "--write-baseline" in sys.argv:
        write_baseline(hits)
        return 0

    baseline = load_baseline()
    # 每个 (rel, snippet) 消耗一份基线额度；带 SAFETY 且在允许模块内视为合法新增。
    used: collections.Counter[tuple[str, str]] = collections.Counter()
    errors: list[str] = []
    new_safe = 0

    for rel, lineno, snippet in hits:
        allowed = any(rel == p or rel.startswith(p) for p in ALLOWED_PREFIXES)
        if not allowed:
            errors.append(
                f"{rel}:{lineno}: unsafe 出现在未登记的模块（仅允许专用 FFI/syscall 薄封装）"
            )
            continue
        if has_safety(lines_cache[rel], lineno):
            new_safe += 1
            continue
        key = (rel, snippet)
        used[key] += 1
        if used[key] > baseline.get(key, 0):
            errors.append(
                f"{rel}:{lineno}: 新增 unsafe 缺少紧邻上方的 `// SAFETY: <不变式/调用前提>`"
                f"（且超出存量基线）：{snippet}"
            )

    total = len(hits)
    if errors:
        print(f"[失败] unsafe 门禁发现 {len(errors)} 处问题（共扫描 {total} 处）：")
        for e in errors[:50]:
            print("  - " + e)
        if len(errors) > 50:
            print(f"  … 另有 {len(errors) - 50} 处")
        print("存量清理后请运行：python3 tools/check-unsafe.py --write-baseline")
        return 1
    print(
        f"[通过] unsafe 门禁：共 {total} 处（{new_safe} 处带 SAFETY 的新增/显式说明，"
        f"其余在已审查基线内；允许模块 {len(ALLOWED_PREFIXES)} 个）"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())