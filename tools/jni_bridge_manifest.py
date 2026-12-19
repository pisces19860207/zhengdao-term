#!/usr/bin/env python3
"""JNI 桥单一来源清单（P5 第 28 项）。

真相源：`tools/jni-bridge.tsv`（name / descriptor / Kotlin 声明 / Rust 文件 / 说明）。
脚本职责：
  - `--bootstrap`：从现有 ZdJni.kt + Rust 导出初始化清单（仅迁移时用一次）；
  - `--generate`：从清单生成 ZdJni.kt 的 external 声明区、Rust 描述符表
    `rust/zdjni/src/bridge_generated.rs` 与 `docs/JNI-BRIDGE.md`；
  - `--check`：校验清单 ↔ ZdJni.kt ↔ Rust 导出/描述符逐项一致，并确认生成物未漂移。

用法：python3 tools/jni_bridge_manifest.py --check
"""
from __future__ import annotations

import argparse
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_jni_signatures as sigtool  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
TSV = ROOT / "tools" / "jni-bridge.tsv"
ZDJNI_KT = ROOT / "native-core" / "src" / "main" / "kotlin" / "com" / "example" / "zhengdao" / "zdjni" / "ZdJni.kt"
GEN_RS = ROOT / "rust" / "zdjni" / "src" / "bridge_generated.rs"
DOCS = ROOT / "docs" / "JNI-BRIDGE.md"
BEGIN = "    // <jni-externs:begin> 由 tools/jni_bridge_manifest.py --generate 生成，请勿手改"
END = "    // <jni-externs:end>"

KT_TYPE_DESC = {
    "Int": "I",
    "Long": "J",
    "Float": "F",
    "Boolean": "Z",
    "String": "Ljava/lang/String;",
    "ByteArray": "[B",
    "IntArray": "[I",
    "LongArray": "[J",
    "Array<String>": "[Ljava/lang/String;",
    "Any": "Ljava/lang/Object;",
    "Unit": "V",
}

EXT_RE = re.compile(
    r"[ \t]*external\s+fun\s+(\w+)\s*\(([^)]*)\)\s*(?::\s*([A-Za-z0-9_<>?]+))?\s*",
    re.S,
)
BLOCK_RE = re.compile(r"[ \t]*// <jni-externs:begin>.*?// <jni-externs:end>\s*\n?", re.S)


def norm_decl(name: str, params: str, ret: str | None) -> str:
    ps = " ".join(params.split()).rstrip(",").strip()
    r = (ret or "Unit").strip()
    if ps:
        return f"external fun {name}({ps}): {r}" if ret else f"external fun {name}({ps})"
    return f"external fun {name}(): {r}" if ret else f"external fun {name}()"


def kotlin_descriptor(decl: str) -> str:
    m = re.match(r"external fun\s+(\w+)\s*\(([^)]*)\)\s*(?::\s*([A-Za-z0-9_<>?]+))?\s*$", decl)
    if not m:
        raise ValueError(f"无法解析 Kotlin external 声明：{decl!r}")
    args = []
    raw_params = m.group(2).strip()
    if raw_params:
        for part in raw_params.split(","):
            if not part.strip():
                continue
            if ":" not in part:
                raise ValueError(f"参数缺少类型：{part!r} in {decl!r}")
            ty = part.split(":", 1)[1].strip().rstrip("?")
            if ty not in KT_TYPE_DESC:
                raise ValueError(f"未登记的 Kotlin 参数类型 {ty!r} in {decl!r}")
            args.append(KT_TYPE_DESC[ty])
    ret_ty = (m.group(3) or "Unit").strip().rstrip("?")
    if ret_ty not in KT_TYPE_DESC:
        raise ValueError(f"未登记的 Kotlin 返回类型 {ret_ty!r} in {decl!r}")
    return "(" + "".join(args) + ")" + KT_TYPE_DESC[ret_ty]


def parse_kotlin_decls(src: str) -> dict[str, str]:
    # 优先只解析生成块，避免旧格式残留；无生成块时解析全文。
    m = BLOCK_RE.search(src)
    body = m.group(0) if m else src
    if m:
        body = "\n".join(line for line in body.splitlines() if "external fun" in line)
    decls: dict[str, str] = {}
    for mm in EXT_RE.finditer(body):
        name = mm.group(1)
        decl = norm_decl(name, mm.group(2), mm.group(3))
        if name in decls:
            raise ValueError(f"ZdJni.kt 重复 external：{name}")
        decls[name] = decl
    return decls


def rust_sources() -> dict[str, str]:
    out: dict[str, str] = {}
    for path in sorted((ROOT / "rust" / "zdjni" / "src").glob("*_api.rs")):
        src = path.read_text(encoding="utf-8")
        rel = path.relative_to(ROOT).as_posix()
        for mm in re.finditer(r"fn\s+Java_com_example_zhengdao_zdjni_ZdJni_(\w+)\s*\(", src):
            out[mm.group(1)] = rel
        for mm in re.finditer(r"bool_query!\(\s*Java_com_example_zhengdao_zdjni_ZdJni_(\w+)\s*,", src):
            out[mm.group(1)] = rel
    return out


def read_tsv() -> list[dict[str, str]]:
    rows = []
    for raw in TSV.read_text(encoding="utf-8").splitlines():
        if not raw or raw.startswith("#"):
            continue
        parts = raw.split("\t")
        if len(parts) != 5:
            raise ValueError(f"TSV 行格式错误（需 5 列）：{raw!r}")
        rows.append(
            {
                "name": parts[0],
                "descriptor": parts[1],
                "decl": parts[2],
                "rust_file": parts[3],
                "desc": parts[4],
            }
        )
    return rows


def write_tsv(rows: list[dict[str, str]]) -> None:
    lines = [
        "# JNI 桥单一来源清单（P5 第 28 项）：name<TAB>descriptor<TAB>Kotlin 声明<TAB>Rust 文件<TAB>说明",
        "# 修改后运行：python3 tools/jni_bridge_manifest.py --generate（生成 ZdJni.kt / bridge_generated.rs / 文档）",
    ]
    for r in rows:
        lines.append("\t".join([r["name"], r["descriptor"], r["decl"], r["rust_file"], r["desc"]]))
    TSV.write_text("\n".join(lines) + "\n", encoding="utf-8")


def bootstrap() -> int:
    src = ZDJNI_KT.read_text(encoding="utf-8")
    decls = parse_kotlin_decls(src)
    rd = sigtool.rust_descriptors()
    files = rust_sources()
    section = "JNI 桥方法"
    order: list[str] = []
    sections: dict[str, str] = {}
    # 按源码顺序提取说明（取声明前最近的 section 注释）。
    for line in src.splitlines():
        s = line.strip()
        if s.startswith("// ──") and s.endswith("──"):
            section = s.strip("/─ ").strip()
        m = re.match(r"\s*external\s+fun\s+(\w+)\s*\(", line)
        if m:
            sections[m.group(1)] = section
    for name in decls:
        order.append(name)
    rows = []
    for name in order:
        desc = rd.get(name)
        if desc is None:
            print(f"[失败] Rust 导出缺少 {name}", file=sys.stderr)
            return 1
        kd = kotlin_descriptor(decls[name])
        if kd != desc:
            print(f"[失败] {name} 描述符不一致：Kotlin={kd} Rust={desc}", file=sys.stderr)
            return 1
        rows.append(
            {
                "name": name,
                "descriptor": desc,
                "decl": decls[name],
                "rust_file": files.get(name, "rust/zdjni/src/"),
                "desc": sections.get(name, "JNI 桥方法"),
            }
        )
    write_tsv(rows)
    print(f"已写入 {TSV.relative_to(ROOT)}：{len(rows)} 项")
    return 0


def render_kotlin_block(rows: list[dict[str, str]]) -> str:
    lines = [BEGIN]
    for r in rows:
        lines.append(f"    {r['decl']}")
    lines.append(END)
    return "\n".join(lines)


def render_rust_generated(rows: list[dict[str, str]]) -> str:
    lines = [
        "// 独立开发声明：本文件由 tools/jni_bridge_manifest.py --generate 生成，请勿手改。",
        "// P5 第 28 项：JNI 桥单一来源清单的 Rust 侧描述符表（name, descriptor, rust_file, 说明）。",
        "#[allow(dead_code)]",
        "pub const BRIDGE_EXPORTS: &[(&str, &str, &str, &str)] = &[",
    ]
    for r in rows:
        vals = ", ".join(f'"{x}"' for x in (r["name"], r["descriptor"], r["rust_file"], r["desc"]))
        lines.append(f"    ({vals}),")
    lines.append("];")
    return "\n".join(lines) + "\n"


def render_docs(rows: list[dict[str, str]]) -> str:
    lines = [
        "# JNI 桥清单（P5 第 28 项）",
        "",
        "单一来源：`tools/jni-bridge.tsv`；由 `tools/jni_bridge_manifest.py --generate` 生成",
        "`native-core/.../zdjni/ZdJni.kt` 的 `external` 声明区、`rust/zdjni/src/bridge_generated.rs`",
        "描述符表与本文件；CI 通过 `tools/jni_bridge_manifest.py --check` 防止两侧漂移。",
        "JNI 本身保留（Android 上 Rust↔Kotlin 唯一稳定进程内通道），不引入 UniFFI。",
        "",
        f"共 {len(rows)} 项：",
        "",
        "| 方法 | JVM 描述符 | Rust 文件 | 说明 |",
        "| --- | --- | --- | --- |",
    ]
    for r in rows:
        lines.append(
            f"| `{r['name']}` | `{r['descriptor']}` | `{r['rust_file']}` | {r['desc']} |"
        )
    return "\n".join(lines) + "\n"


def generate() -> int:
    rows = read_tsv()
    src = ZDJNI_KT.read_text(encoding="utf-8")
    if BLOCK_RE.search(src):
        new = BLOCK_RE.sub(render_kotlin_block(rows) + "\n", src, count=1)
    else:
        # 删除现有 external 声明（bootstrap 后首次生成），保留其它成员方法。
        stripped = EXT_RE.sub("", src)
        stripped = re.sub(r"\n{3,}", "\n\n", stripped)
        idx = stripped.rfind("}")
        if idx < 0:
            print("[失败] ZdJni.kt 缺少结尾 }", file=sys.stderr)
            return 1
        new = stripped[:idx].rstrip() + "\n\n" + render_kotlin_block(rows) + "\n}\n"
    ZDJNI_KT.write_text(new, encoding="utf-8")
    GEN_RS.write_text(render_rust_generated(rows), encoding="utf-8")
    DOCS.write_text(render_docs(rows), encoding="utf-8")
    print(f"已生成：ZdJni.kt external 区 / bridge_generated.rs / docs/JNI-BRIDGE.md（{len(rows)} 项）")
    return 0


def check() -> int:
    rows = read_tsv()
    errors: list[str] = []
    names = [r["name"] for r in rows]
    if len(set(names)) != len(names):
        errors.append("TSV 中有重复方法名")
    by_name = {r["name"]: r for r in rows}
    rd = sigtool.rust_descriptors()
    files = rust_sources()
    kt = parse_kotlin_decls(ZDJNI_KT.read_text(encoding="utf-8"))
    for name in sorted(set(by_name) | set(rd) | set(kt)):
        if name not in by_name:
            errors.append(f"{name}: 存在但未登记到 tools/jni-bridge.tsv")
            continue
        r = by_name[name]
        if name not in rd:
            errors.append(f"{name}: ZdJni.kt 声明在 Rust 源码中不存在")
        elif rd[name] != r["descriptor"]:
            errors.append(f"{name}: Rust 描述符 {rd[name]} != 清单 {r['descriptor']}")
        if name not in kt:
            errors.append(f"{name}: 清单有但 ZdJni.kt 缺少 external 声明")
        elif kt[name] != r["decl"]:
            errors.append(f"{name}: ZdJni.kt 声明与清单不一致")
        if name in kt and kotlin_descriptor(kt[name]) != r["descriptor"]:
            errors.append(f"{name}: Kotlin 声明类型与描述符 {r['descriptor']} 不一致")
        if files.get(name, "") != r["rust_file"]:
            errors.append(f"{name}: rust_file 登记 {r['rust_file']} 与实际 {files.get(name)} 不一致")
    if GEN_RS.read_text(encoding="utf-8") != render_rust_generated(rows):
        errors.append("rust/zdjni/src/bridge_generated.rs 与清单不同步（运行 --generate）")
    if DOCS.read_text(encoding="utf-8") != render_docs(rows):
        errors.append("docs/JNI-BRIDGE.md 与清单不同步（运行 --generate）")
    if errors:
        print("[失败] JNI 桥清单检查发现问题：")
        for e in errors[:50]:
            print("  -", e)
        return 1
    print(f"[通过] JNI 桥清单：{len(rows)} 项 Kotlin ↔ Rust 描述符/生成物一致")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bootstrap", action="store_true")
    ap.add_argument("--generate", action="store_true")
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    if args.bootstrap:
        return bootstrap()
    if args.generate:
        return generate()
    return check()


if __name__ == "__main__":
    raise SystemExit(main())