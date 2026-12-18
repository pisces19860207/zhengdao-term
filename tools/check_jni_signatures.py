#!/usr/bin/env python3
"""校验 ZdJni 的 Java/Kotlin 方法描述符与 Rust JNI 导出函数参数/返回类型一致。

方法名一致但参数类型变化（例如 Kotlin Long -> Int）是 JNI 最常见的静默 ABI 破坏；
本脚本用 javap -s 读取编译后的 ZdJni.class 描述符，再解析 rust/zdjni/src/*_api.rs 的
`extern "system" fn Java_...` 签名（含 bool_query! 宏）逐项比对。

用法：python3 tools/check_jni_signatures.py [--class-file path/to/ZdJni.class]
依赖：JDK 的 javap（在 PATH 或 JAVA_HOME/bin 下）。
"""
from __future__ import annotations

import argparse
import os
import pathlib
import re
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
PREFIX = "Java_com_example_zhengdao_zdjni_ZdJni_"
PKG_DIR = pathlib.Path("com/example/zhengdao/zdjni")

RUST_TYPE_TO_DESC = {
    "JNIEnv": None,
    "JClass": None,
    "JObject": "Ljava/lang/Object;",
    "JString": "Ljava/lang/String;",
    "JByteArray": "[B",
    "JIntArray": "[I",
    "jint": "I",
    "jlong": "J",
    "jfloat": "F",   # 3D 工作台 nativeSceneCreate/Update/Render 的 jfloat 参数（CI #109 第 12 步）
    "jbyteArray": "[B",   # nativeSceneRender 返回 PNG 字节数组
    "jboolean": "Z",
    "jstring": "Ljava/lang/String;",
    "jlongArray": "[J",
    "jobjectArray": "[Ljava/lang/String;",
}


def find_javap() -> str:
    candidates = []
    java_home = os.environ.get("JAVA_HOME")
    if java_home:
        exe = "javap.exe" if os.name == "nt" else "javap"
        candidates.append(str(pathlib.Path(java_home) / "bin" / exe))
    found = shutil.which("javap")
    if found:
        candidates.append(found)
    for c in candidates:
        if pathlib.Path(c).is_file():
            return c
    sys.exit("找不到 javap（请设置 JAVA_HOME 或把 JDK bin 加入 PATH）")


def find_class_file(explicit: str | None) -> pathlib.Path:
    if explicit:
        p = pathlib.Path(explicit)
        if not p.is_file():
            sys.exit(f"指定的 ZdJni.class 不存在：{p}")
        return p
    matches = sorted((ROOT / "native-core" / "build").rglob("ZdJni.class"))
    preferred = [m for m in matches if "built_in_kotlinc" in m.as_posix()]
    pool = preferred or matches
    if not pool:
        sys.exit("找不到 ZdJni.class，请先执行 :native-core:compileDebugKotlin 或 :app:assembleDebug")
    return pool[0]


def java_descriptors(class_file: pathlib.Path) -> dict[str, str]:
    javap = find_javap()
    out = subprocess.check_output([javap, "-s", "-p", str(class_file)], text=True)
    descs: dict[str, str] = {}
    current: str | None = None
    for line in out.splitlines():
        m = re.search(r"\bnative\s+.*?\s+(\w+)\s*\(", line)
        if m:
            current = m.group(1)
            continue
        if current:
            m2 = re.search(r"descriptor:\s*(\S+)", line)
            if m2:
                descs[current] = m2.group(1)
                current = None
    return descs


def norm_type(raw: str) -> str:
    t = raw.strip()
    # 去掉 jni::sys:: / jni::objects:: 等路径前缀，保留最后一段
    t = t.split("::")[-1].strip()
    return t


def rust_descriptors() -> dict[str, str]:
    result: dict[str, str] = {}
    for path in sorted((ROOT / "rust" / "zdjni" / "src").glob("*_api.rs")):
        src = path.read_text(encoding="utf-8")
        for m in re.finditer(
            r"fn\s+(Java_com_example_zhengdao_zdjni_ZdJni_\w+)\s*\(([^)]*)\)\s*(?:->\s*([^{]+?))?\s*\{",
            src,
            re.S,
        ):
            name = m.group(1)[len(PREFIX):]
            params = [p.strip() for p in m.group(2).split(",") if p.strip()]
            if len(params) < 2:
                sys.exit(f"{path}: {name} 缺少 JNIEnv + receiver 两个前置参数")
            first = norm_type(params[0].split(":", 1)[1])
            second = norm_type(params[1].split(":", 1)[1])
            if first != "JNIEnv" or second not in ("JClass", "JObject"):
                sys.exit(f"{path}: {name} 前置参数异常：{first}, {second}")
            try:
                args = []
                for p in params[2:]:
                    if ":" not in p:
                        raise KeyError(p)
                    ty = norm_type(p.split(":", 1)[1])
                    if ty not in RUST_TYPE_TO_DESC or RUST_TYPE_TO_DESC[ty] is None:
                        raise KeyError(ty)
                    args.append(RUST_TYPE_TO_DESC[ty])
                ret_raw = (m.group(3) or "()").strip()
                if ret_raw in ("()", ""):
                    ret = "V"
                else:
                    ret = RUST_TYPE_TO_DESC[norm_type(ret_raw)]
                    if ret is None:
                        raise KeyError(ret_raw)
            except KeyError as e:
                sys.exit(f"{path}: {name} 含未登记类型 {e}，请先补充类型映射")
            if name in result:
                sys.exit(f"重复导出：{name}")
            result[name] = "(" + "".join(args) + ")" + ret
        # bool_query! 宏展开的 7 个布尔查询：固定签名 (jlong) -> jboolean
        for m in re.finditer(r"bool_query!\(\s*Java_com_example_zhengdao_zdjni_ZdJni_(\w+)\s*,", src):
            name = m.group(1)
            if name in result:
                sys.exit(f"重复导出：{name}")
            result[name] = "(J)Z"
    return result


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--class-file")
    args = ap.parse_args()
    jd = java_descriptors(find_class_file(args.class_file))
    rd = rust_descriptors()
    errors = []
    for name in sorted(set(jd) | set(rd)):
        if name not in jd:
            errors.append(f"Rust 导出 {name} 在 ZdJni.class 中不存在")
        elif name not in rd:
            errors.append(f"Kotlin external {name} 在 Rust 源码中不存在")
        elif jd[name] != rd[name]:
            errors.append(f"{name}: Kotlin={jd[name]} != Rust={rd[name]}")
    if errors:
        print("JNI 签名不一致：")
        for e in errors:
            print("  -", e)
        return 1
    print(f"[通过] {len(rd)} 个 JNI 方法名与完整描述符均一致")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())