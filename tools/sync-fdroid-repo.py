#!/usr/bin/env python3
"""把 GitHub Release 的 APK 同步进自建 F-Droid 源（fdroid-repo 分支）。

输入是已经 checkout 好的 fdroid-repo 工作副本（fdroid/repo 目录，里面是上一次
发布留下的 index.xml / index-v1.json / index-v2.json / entry.json 模板），
本脚本只做「把新版本追加进索引」这一步；三个索引 jar 的重新打包与签名由
workflow 里的 jar + jarsigner 完成。

幂等语义：
  - 同一 versionCode 已发布且 APK 哈希一致 → 退出 0，changed=false（不动索引）；
  - 同一 versionCode 已发布但 APK 哈希不同 → 退出 1（版本号必须递增，不能覆盖）；
  - 新 versionCode → 复制 APK、重写四份索引，changed=true。

输出（写入 $GITHUB_OUTPUT，本地运行时忽略）：
  changed=true|false、apk_name、sha256、version_name、version_code
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

INDEX_FILES = ("index.xml", "index-v1.json", "index-v2.json", "entry.json")


def fail(message: str) -> None:
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(1)


def emit_outputs(values: dict[str, str]) -> None:
    target = os.environ.get("GITHUB_OUTPUT")
    if not target:
        return
    with open(target, "a", encoding="utf-8") as fh:
        for key, value in values.items():
            fh.write(f"{key}={value}\n")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo-dir", required=True, type=Path, help="fdroid/repo 目录（含旧索引）")
    parser.add_argument("--apk", required=True, type=Path, help="新版本 APK 文件")
    parser.add_argument("--version-name", required=True, help='版本名，如 "0.2.6"')
    parser.add_argument("--version-code", required=True, type=int, help="版本号（整数，必须递增）")
    parser.add_argument("--package", default="com.example.zhengdao.term", help="Android 包名")
    return parser.parse_args()


def load_json(path: Path) -> dict:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        fail(f"无法读取 {path}: {exc}")


def write_json(path: Path, payload: dict) -> None:
    path.write_text(json.dumps(payload, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")


def main() -> None:
    args = parse_args()
    repo_dir: Path = args.repo_dir
    apk_path: Path = args.apk
    pkg: str = args.package
    version_code: int = args.version_code
    version_name: str = args.version_name.strip()

    if version_code <= 0:
        fail(f"versionCode 必须为正整数，收到 {version_code}")
    if not re.fullmatch(r"[0-9A-Za-z.+_-]+", version_name):
        fail(f"versionName 含非法字符: {version_name!r}")
    if not apk_path.is_file():
        fail(f"APK 不存在: {apk_path}")
    for name in INDEX_FILES:
        if not (repo_dir / name).is_file():
            fail(f"索引模板缺失: {repo_dir / name}")

    apk_bytes = apk_path.read_bytes()
    apk_sha256 = hashlib.sha256(apk_bytes).hexdigest()
    apk_size = len(apk_bytes)
    apk_name = f"{pkg}_{version_code}.apk"

    v1 = load_json(repo_dir / "index-v1.json")
    packages = v1.get("packages", {}).get(pkg)
    if not packages:
        fail(f"index-v1.json 里找不到包 {pkg} 的历史条目")
    app = next((a for a in v1.get("apps", []) if a.get("packageName") == pkg), None)
    if app is None:
        fail(f"index-v1.json 的 apps 里找不到 {pkg}")

    existing = next((p for p in packages if int(p["versionCode"]) == version_code), None)
    if existing is not None:
        if existing.get("hash") != apk_sha256 or int(existing.get("size", -1)) != apk_size:
            fail(
                f"versionCode {version_code} 已发布过，但 APK 哈希不同"
                f"（已发布 {str(existing.get('hash'))[:12]}…，本次 {apk_sha256[:12]}…）；"
                "请递增 versionCode 后重新发版"
            )
        if existing.get("apkName") != apk_name:
            fail(f"index-v1.json 里 versionCode {version_code} 的 apkName 异常: {existing.get('apkName')}")
        changed = False
        if not (repo_dir / apk_name).is_file():
            shutil.copyfile(apk_path, repo_dir / apk_name)
            changed = True
            print(f"APK 文件缺失，已补回: {apk_name}")
        print(f"already published: {version_name} ({version_code}) sha256={apk_sha256[:12]}…")
        emit_outputs({
            "changed": "true" if changed else "false",
            "apk_name": apk_name,
            "sha256": apk_sha256,
            "version_name": version_name,
            "version_code": str(version_code),
        })
        return

    ts = int(time.time())
    ts_ms = ts * 1000
    day = datetime.now(timezone.utc).strftime("%Y-%m-%d")

    # 以当前最新条目为模板，继承 signer / sig / 权限 / SDK 级别
    old_pkg = max(packages, key=lambda p: int(p["versionCode"]))
    new_pkg = dict(old_pkg)
    new_pkg.update({
        "added": ts_ms,
        "apkName": apk_name,
        "hash": apk_sha256,
        "size": apk_size,
        "versionCode": version_code,
        "versionName": version_name,
    })
    packages.insert(0, new_pkg)
    v1["repo"]["timestamp"] = ts_ms
    app["suggestedVersionName"] = version_name
    app["suggestedVersionCode"] = str(version_code)
    app["lastUpdated"] = ts_ms
    write_json(repo_dir / "index-v1.json", v1)

    # ---- index-v2.json ----
    v2 = load_json(repo_dir / "index-v2.json")
    v2_pkg = v2.get("packages", {}).get(pkg)
    if not v2_pkg or "versions" not in v2_pkg:
        fail(f"index-v2.json 里找不到包 {pkg} 的 versions")
    v2["repo"]["timestamp"] = ts_ms
    v2_pkg["metadata"]["lastUpdated"] = ts_ms
    versions = v2_pkg["versions"]
    old_ver = max(versions.values(), key=lambda v: int(v["manifest"]["versionCode"]))
    manifest = dict(old_ver["manifest"])
    manifest["versionName"] = version_name
    manifest["versionCode"] = version_code
    versions[apk_sha256] = {
        "added": ts_ms,
        "file": {"name": "/" + apk_name, "sha256": apk_sha256, "size": apk_size},
        "manifest": manifest,
    }
    write_json(repo_dir / "index-v2.json", v2)

    # ---- entry.json ----
    v2_bytes = (repo_dir / "index-v2.json").read_bytes()
    old_entry = load_json(repo_dir / "entry.json")
    entry = {
        "timestamp": ts_ms,
        "version": old_entry.get("version", 20002),
        "index": {
            "name": "/index-v2.json",
            "sha256": hashlib.sha256(v2_bytes).hexdigest(),
            "size": len(v2_bytes),
            "numPackages": len(v2.get("packages", {})),
        },
        "diffs": {},
    }
    write_json(repo_dir / "entry.json", entry)

    # ---- index.xml ----
    xml = (repo_dir / "index.xml").read_text(encoding="utf-8")
    xml, n = re.subn(
        r'(<repo\b[^>]*?\btimestamp=")\d+(")',
        lambda m: f"{m.group(1)}{ts}{m.group(2)}",
        xml,
        count=1,
    )
    if n != 1:
        fail("index.xml 里找不到 <repo timestamp>")
    for pattern, replacement in (
        (r"<lastupdated>[^<]*</lastupdated>", f"<lastupdated>{day}</lastupdated>"),
        (r"<marketversion>[^<]*</marketversion>", f"<marketversion>{version_name}</marketversion>"),
        (r"<marketvercode>[^<]*</marketvercode>", f"<marketvercode>{version_code}</marketvercode>"),
    ):
        xml, n = re.subn(pattern, lambda _m, r=replacement: r, xml, count=1)
        if n != 1:
            fail(f"index.xml 里找不到待替换字段: {pattern}")
    if "</application>" not in xml:
        fail("index.xml 里找不到 </application>")
    perms = ",".join(p[0] for p in new_pkg["uses-permission"])
    native = ",".join(new_pkg["nativecode"])
    block = (
        f"<package><version>{version_name}</version><versioncode>{version_code}</versioncode>"
        f"<apkname>{apk_name}</apkname>"
        f'<hash type="sha256">{apk_sha256}</hash><size>{apk_size}</size>'
        f"<sdkver>{new_pkg['minSdkVersion']}</sdkver>"
        f"<targetSdkVersion>{new_pkg['targetSdkVersion']}</targetSdkVersion>"
        f"<added>{day}</added><sig>{new_pkg['sig']}</sig>"
        f"<permissions>{perms}</permissions>"
        f"<nativecode>{native}</nativecode></package>"
    )
    xml = xml.replace("</application>", block + "</application>", 1)
    (repo_dir / "index.xml").write_text(xml, encoding="utf-8")

    shutil.copyfile(apk_path, repo_dir / apk_name)

    print(f"published: {version_name} ({version_code}) apk={apk_name} size={apk_size} sha256={apk_sha256}")
    print(f"index-v2.json sha256={entry['index']['sha256']} size={entry['index']['size']}")
    emit_outputs({
        "changed": "true",
        "apk_name": apk_name,
        "sha256": apk_sha256,
        "version_name": version_name,
        "version_code": str(version_code),
    })


if __name__ == "__main__":
    main()
