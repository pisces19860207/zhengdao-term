#!/usr/bin/env python3
# 独立开发声明：本脚本为本项目原创。
#
# 用途：校验并签名 `agents.json`（Ed25519，输出同名 `.sig`，对原始字节签名）。
# P2 扩展字段：channel / version / url / sha256 / entry / acpCmd / uninstall。
#
# 用法：
#   python tools/sign-agents-manifest.py [agents.json 路径]
#   AGENTS_MANIFEST_SIGNING_KEY_PEM="$(cat key.pem)" python tools/sign-agents-manifest.py rootfs/agents.json
#   python tools/sign-agents-manifest.py --verify [agents.json 路径]
import argparse
import base64
import importlib.util
import json
import os
import re
import sys

try:
    sys.stdout.reconfigure(errors="replace")
except Exception:  # noqa: BLE001
    pass

DEFAULT_KEY = os.path.expanduser("~/.zhengdao-keys/agents-manifest.ed25519.key")
LEGACY_KEY = os.path.expanduser("~/.zd/agents.key")
MANIFEST_KT = os.path.join(
    "app", "src", "main", "kotlin", "com", "example", "zhengdao", "ui", "AgentManifest.kt")
CHANNELS = {"apt", "direct", "script"}
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
PKG_RE = re.compile(r"^[a-z0-9][a-z0-9+.-]+$")


def load_ed25519():
    here = os.path.dirname(os.path.abspath(__file__))
    path = os.path.join(here, "sign-rootfs-index.py")
    spec = importlib.util.spec_from_file_location("zd_sign_index", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def read_public_key(repo: str):
    try:
        with open(os.path.join(repo, MANIFEST_KT), encoding="utf-8") as f:
            text = f.read()
    except OSError:
        return None
    m = re.search(r'PUBLIC_KEY_B64\s*=\s*"([^"]+)"', text)
    return m.group(1).strip() if m else None


def validate_manifest(raw: bytes) -> list:
    errors = []
    try:
        doc = json.loads(raw.decode("utf-8"))
    except Exception as e:  # noqa: BLE001
        return ["JSON 解析失败：%s" % e]
    entries = doc.get("agents") if isinstance(doc, dict) else doc
    if not isinstance(entries, list) or not entries:
        return ["清单缺少非空 agents 数组"]
    seen = set()
    for i, item in enumerate(entries):
        if not isinstance(item, dict):
            errors.append("第 %d 项不是对象" % (i + 1))
            continue
        aid = str(item.get("id", "")).strip()
        if not aid:
            errors.append("第 %d 项缺少 id" % (i + 1))
        elif aid in seen:
            errors.append("重复 id：%s" % aid)
        seen.add(aid)
        channel = str(item.get("channel", "script")).strip().lower()
        if channel not in CHANNELS:
            errors.append("%s: channel 必须是 apt/direct/script" % aid)
        if channel == "apt":
            pkg = str(item.get("aptPackage", "") or item.get("package", "")).strip()
            if not PKG_RE.match(pkg):
                errors.append("%s: apt 渠道缺少合法 aptPackage" % aid)
        elif channel == "direct":
            url = str(item.get("url", "")).strip()
            sha = str(item.get("sha256", "")).strip().lower()
            if not url.startswith("https://"):
                errors.append("%s: direct 渠道 url 必须是 https" % aid)
            if not SHA256_RE.match(sha):
                errors.append("%s: direct 渠道 sha256 必须是 64 位小写十六进制" % aid)
        elif not str(item.get("installCmd", "")).strip():
            errors.append("%s: script 渠道缺少 installCmd" % aid)
        for key in ("files", "configs"):
            val = item.get(key, [])
            if not isinstance(val, list) or any(
                    not isinstance(p, str) or not p.startswith("/") or ".." in p.split("/")
                    for p in val):
                errors.append("%s: %s 必须是绝对路径数组且不含 .." % (aid, key))
        entry = str(item.get("entry", "")).strip()
        if entry and (not entry.startswith("/") or ".." in entry.split("/")):
            errors.append("%s: entry 必须是绝对路径且不含 .." % aid)
        install_dir = str(item.get("installDir", "")).strip()
        if install_dir and (not install_dir.startswith("/root/") or ".." in install_dir.split("/")):
            errors.append("%s: installDir 必须是 /root/ 下的路径且不含 .." % aid)
        sha = str(item.get("sha256", "")).strip().lower()
        if sha and not SHA256_RE.match(sha):
            errors.append("%s: sha256 格式非法" % aid)
        if not str(item.get("version", "")).strip():
            errors.append("%s: 缺少 version（P2 更新比对依赖）" % aid)
        has_uninstall = bool(str(item.get("uninstall", "")).strip() or
                             str(item.get("uninstallCmd", "")).strip() or
                             item.get("files") or (channel == "apt" and str(item.get("aptPackage", "")).strip()))
        if not has_uninstall:
            errors.append("%s: 缺少卸载清单（files/uninstall/uninstallCmd）" % aid)
    return errors


def main() -> int:
    ap = argparse.ArgumentParser(description="校验并签名 agents.json（Ed25519）")
    ap.add_argument("manifest", nargs="?", help="agents.json 路径（默认 rootfs/agents.json）")
    ap.add_argument("--key", help="私钥 PEM 路径")
    ap.add_argument("--verify", action="store_true", help="只验签不签")
    args = ap.parse_args()
    repo = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    path = args.manifest or os.path.join(repo, "rootfs", "agents.json")
    if not os.path.isfile(path):
        print("[错误] 找不到清单：%s" % path, file=sys.stderr)
        return 1
    with open(path, "rb") as f:
        raw = f.read()
    ed = load_ed25519()
    const_b64 = read_public_key(repo)
    sig_path = path + ".sig"
    if args.verify:
        if not os.path.isfile(sig_path):
            print("[错误] 找不到签名：%s" % sig_path, file=sys.stderr)
            return 1
        if not const_b64:
            print("[错误] 读不到 AgentManifest.kt 的 PUBLIC_KEY_B64", file=sys.stderr)
            return 1
        with open(sig_path, "rb") as f:
            sig = base64.b64decode(f.read())
        ok = ed.verify(base64.b64decode(const_b64), sig, raw)
        print(("[通过] " if ok else "[失败] ") + os.path.basename(path) +
              " 的签名与 App 内置公钥" + ("匹配" if ok else "不匹配"))
        return 0 if ok else 1

    errors = validate_manifest(raw)
    if errors:
        print("[错误] 清单字段校验失败：", file=sys.stderr)
        for e in errors:
            print("  - " + e, file=sys.stderr)
        return 2

    pem = ""
    if args.key:
        with open(args.key, encoding="ascii") as f:
            pem = f.read()
    else:
        pem = os.environ.get("AGENTS_MANIFEST_SIGNING_KEY_PEM", "")
        if not pem.strip():
            pem = os.environ.get("ZHENGDAO_AGENTS_SIGNING_KEY_PEM", "")
        if not pem.strip():
            for candidate in (DEFAULT_KEY, LEGACY_KEY):
                if os.path.isfile(candidate):
                    with open(candidate, encoding="ascii") as f:
                        pem = f.read()
                    break
    if not pem.strip():
        print("[错误] 没有私钥：给 --key，设置 AGENTS_MANIFEST_SIGNING_KEY_PEM，"
              "或放到 %s" % DEFAULT_KEY, file=sys.stderr)
        return 1
    seed = ed._pem_to_seed(pem)  # noqa: SLF001
    pub_b64 = base64.b64encode(ed._seed_to_public(seed)).decode()  # noqa: SLF001
    if const_b64 and const_b64 != pub_b64:
        print("[错误] 私钥与 AgentManifest.kt 的 PUBLIC_KEY_B64 不匹配", file=sys.stderr)
        return 3
    sig = ed.sign(seed, raw)
    with open(sig_path, "wb") as f:
        f.write(base64.b64encode(sig))
    print("已签名 %s -> %s（Ed25519，原始字节口径）" % (os.path.basename(path), os.path.basename(sig_path)))
    return 0


if __name__ == "__main__":
    sys.exit(main())