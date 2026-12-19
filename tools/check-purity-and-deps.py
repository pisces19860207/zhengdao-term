#!/usr/bin/env python3
"""P5 第 22 项门禁：语言纯度 / 去 tmux(termux) / 第三方依赖理由与许可证登记。"""
from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
THIRD_PARTY = ROOT / "THIRD-PARTY-LICENSES.md"
errors: list[str] = []

FORBIDDEN_SOURCE_EXT = {".java", ".py", ".go", ".c", ".cc", ".cpp", ".cxx", ".h", ".hpp"}
ANDROID_MAIN = ("app/src/main", "core/src/main", "native-core/src/main", "terminal-core/src/main")


def rel(p: pathlib.Path) -> str:
    return p.relative_to(ROOT).as_posix()


# 1) 语言纯度：Android 生产源集只许 .kt + 资源；Rust 生产源集只许 .rs。
for base in ANDROID_MAIN:
    d = ROOT / base
    if not d.is_dir():
        errors.append(f"缺少生产源集目录：{base}")
        continue
    for p in d.rglob("*"):
        if p.is_file() and p.suffix.lower() in FORBIDDEN_SOURCE_EXT:
            errors.append(f"语言纯度门禁：{rel(p)} 是禁止进入 Android 生产源集的 {p.suffix}")

for crate in sorted((ROOT / "rust").glob("*/Cargo.toml")):
    src = crate.parent / "src"
    if not src.is_dir():
        continue
    for p in src.rglob("*"):
        if p.is_file() and p.suffix.lower() != ".rs":
            errors.append(f"语言纯度门禁：{rel(p)} 不是 Rust 源码（rust/*/src 只许 .rs）")
for p in (ROOT / "rust").rglob("*"):
    if not p.is_file():
        continue
    parts = set(p.relative_to(ROOT / "rust").parts)
    if "target" in parts or "tools" in parts:
        continue
    if p.suffix.lower() in FORBIDDEN_SOURCE_EXT:
        errors.append(f"语言纯度门禁：{rel(p)} 是禁止出现在 rust/ 生产代码里的 {p.suffix}")

# 2) 去 tmux / termux：与 tests/LegacyManagerGrepGateTest 同口径，扫描生产源码/脚本/资源/CI。
FORBIDDEN_WORD = re.compile(r"(?i)tmux|termux")
SCAN_ROOTS = (
    "app/src/main",
    "terminal-core/src/main",
    "core/src/main",
    "native-core/src/main",
    "rust",
    "rootfs",
    ".github/workflows",
)
SCAN_EXT = {"kt", "java", "rs", "c", "h", "sh", "xml", "yml", "yaml", "properties"}
SKIP_DIRS = {"build", "target", ".gradle", "node_modules"}


def strip_comments(text: str, name: str) -> str:
    if name.endswith((".sh", ".yml", ".yaml")):
        return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
    if name.endswith(".xml"):
        return re.sub(r"(?s)<!--.*?-->", "", text)
    s = re.sub(r"(?s)/\*.*?\*/", "", text)
    return re.sub(r"(?m)//.*$", "", s)


hits: list[str] = []
for scan_root in SCAN_ROOTS:
    d = ROOT / scan_root
    if not d.is_dir():
        continue
    for p in d.rglob("*"):
        if not p.is_file() or p.suffix.lower().lstrip(".") not in SCAN_EXT:
            continue
        if any(part in SKIP_DIRS for part in p.relative_to(d).parts):
            continue
        body = strip_comments(p.read_text(encoding="utf-8", errors="ignore"), p.name)
        for i, line in enumerate(body.splitlines(), 1):
            if FORBIDDEN_WORD.search(line):
                hits.append(f"{rel(p)}:{i}: {line.strip()}")
if hits:
    errors.append("去 tmux/termux 门禁失败：\n  " + "\n  ".join(hits[:20]))

# 3) 第三方依赖必须登记许可证与理由：Cargo 直接依赖 + Gradle 运行时依赖均须在
#    THIRD-PARTY-LICENSES.md 有对应登记；新增未登记依赖直接红。
if not THIRD_PARTY.is_file():
    errors.append("缺少 THIRD-PARTY-LICENSES.md")
    doc = ""
else:
    doc = THIRD_PARTY.read_text(encoding="utf-8")

# Cargo：解析 [dependencies] / [build-dependencies] / [target.'...'.dependencies] 中的非 path 项。
cargo_deps: dict[str, list[str]] = {}
current_section = ""
for manifest in sorted((ROOT / "rust").glob("*/Cargo.toml")):
    for raw in manifest.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if line.startswith("[") and line.endswith("]"):
            current_section = line
            continue
        if not (current_section.endswith("dependencies]") and "dev-dependencies" not in current_section):
            continue
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, value = [part.strip() for part in line.split("=", 1)]
        if not re.fullmatch(r"[A-Za-z0-9_-]+", key):
            continue
        if "path =" in value:
            continue
        cargo_deps.setdefault(key, []).append(rel(manifest))

for dep, manifests in sorted(cargo_deps.items()):
    pattern = re.compile(rf"(?<![A-Za-z0-9_-]){re.escape(dep)}(?![A-Za-z0-9_-])")
    if not pattern.search(doc):
        errors.append(
            f"依赖登记门禁：Cargo 直接依赖 `{dep}`（{', '.join(manifests)}）未登记到 "
            "THIRD-PARTY-LICENSES.md（须写明理由与许可证）"
        )

# Gradle：解析版本目录 + 各模块运行时依赖（implementation/api/debugImplementation/runtimeOnly/compileOnly）。
catalog_text = (ROOT / "gradle/libs.versions.toml").read_text(encoding="utf-8")
catalog: dict[str, tuple[str, str]] = {}
in_libraries = False
for raw in catalog_text.splitlines():
    line = raw.strip()
    if line.startswith("["):
        in_libraries = line == "[libraries]"
        continue
    if not in_libraries or not line or line.startswith("#") or "=" not in line:
        continue
    alias, value = [part.strip() for part in line.split("=", 1)]
    g = re.search(r'group\s*=\s*"([^"]+)"', value)
    n = re.search(r'name\s*=\s*"([^"]+)"', value)
    if g and n:
        catalog[alias] = (g.group(1), n.group(1))

gradle_deps: dict[str, list[str]] = {}
runtime_re = re.compile(r"^\s*(implementation|api|debugImplementation|runtimeOnly|compileOnly)\s*\(")
for build_file in sorted(ROOT.rglob("build.gradle.kts")):
    if "build" in build_file.relative_to(ROOT).parts:
        continue
    for raw in build_file.read_text(encoding="utf-8").splitlines():
        if not runtime_re.search(raw):
            continue
        for accessor in re.findall(r"libs\.([A-Za-z0-9_.]+)", raw):
            alias = accessor.replace(".", "-")
            gradle_deps.setdefault(alias, []).append(rel(build_file))

for alias, builds in sorted(gradle_deps.items()):
    group, name = catalog.get(alias, ("", ""))
    if group.startswith("androidx."):
        ok = ("AndroidX" in doc) or ("Compose" in doc)
    elif group.startswith("com.squareup.okhttp3"):
        ok = "OkHttp" in doc
    elif group.startswith("org.jetbrains.kotlin"):
        ok = "Kotlin" in doc
    else:
        errors.append(
            f"依赖登记门禁：Gradle 运行时依赖 `{alias}`（{group}:{name}，用于 {', '.join(builds)}）"
            "未在门禁/THIRD-PARTY-LICENSES.md 登记（须写明理由与许可证）"
        )
        continue
    if not ok:
        errors.append(
            f"依赖登记门禁：Gradle 依赖 `{alias}`（{group}:{name}）的许可证/理由未登记到 THIRD-PARTY-LICENSES.md"
        )

if errors:
    for e in errors:
        print(f"::error title=P5-22 门禁失败::{e}")
    sys.exit(1)

print(
    f"[通过] 语言纯度（4 个 Android 生产源集 + Rust 源码）、"
    f"{len(cargo_deps)} 个 Cargo 直接依赖登记、{len(gradle_deps)} 个 Gradle 运行时依赖登记、"
    "去 tmux/termux 扫描均通过"
)