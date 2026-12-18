#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""证道环境包工具链：清单 / 内容指纹 / 差分补丁 / 环境索引。

只依赖 Python 3 标准库；压缩补丁时调用系统 `zstd`。
协议与端侧消费口径：
  - 清单（rootfs-manifest.txt）：`# zhengdao-rootfs-manifest v1` 头，条目为
    `type\tmode\tsize\tsha256|target|-\t./path`，按 path 排序；
    env = 仅对条目行（含换行）求 SHA-256 后取前 16 位十六进制。
  - `RootfsIndexParser` / `RootfsIndexFetcher`：读取 index JSON，按 Ed25519 签名验签。
  - `RootfsDelta`：补丁包首个成员 `.zhengdao-patch-info`，随后是新增/修改文件，再按 deletes 删除。
  - `RootfsMarker`：安装成功后写入 `env=<16 位十六进制>`，作为增量更新基线。

子命令：
  manifest --root DIR --out FILE --distro debian-13.8
  env --manifest FILE
  patch --root DIR --base BASE_MANIFEST --new NEW_MANIFEST --out FILE
  index --new-manifest MANIFEST --pkg ARCHIVE --repo OWNER/REPO \
        --distro debian-13.8 --version 13.8 --asset NAME --tag TAG --out FILE
        [--patch FILE --patch-from ENV] [--built-at ISO8601]
"""
from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import io
import json
import os
import stat
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

MANIFEST_HEADER = "# zhengdao-rootfs-manifest v1"
PATCH_HEADER = "zhengdao-patch v1"
PATCH_INFO_NAME = ".zhengdao-patch-info"
CHUNK = 1024 * 1024


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            b = f.read(CHUNK)
            if not b:
                break
            h.update(b)
    return h.hexdigest()


def entry_for(root: Path, rel: str) -> tuple[str, int, str]:
    """返回 (type_char, size, field4)。field4：普通文件为 sha256、软链为目标、目录为 -。"""
    full = root / rel
    st = os.lstat(full)
    if stat.S_ISLNK(st.st_mode):
        return "l", 0, os.readlink(full)
    if stat.S_ISREG(st.st_mode):
        return "f", int(st.st_size), sha256_file(full)
    if stat.S_ISDIR(st.st_mode):
        return "d", 0, "-"
    return "o", 0, "-"


def walk_entries(root: Path) -> list[tuple[str, str, str, str, int]]:
    """返回 (rel_path, type, mode_str, field4, size)，按 rel_path 排序。"""
    rows: list[tuple[str, str, str, str, int]] = []

    def visit(dir_path: Path, prefix: str) -> None:
        with os.scandir(dir_path) as it:
            children = sorted(list(it), key=lambda e: e.name)
        for child in children:
            rel = child.name if not prefix else prefix + "/" + child.name
            t, size, field4 = entry_for(root, rel)
            st = os.lstat(child.path)
            rows.append((rel, t, format(stat.S_IMODE(st.st_mode), "04o"), field4, size))
            if child.is_dir(follow_symlinks=False):
                visit(Path(child.path), rel)

    visit(root, "")
    rows.sort(key=lambda r: r[0])
    return rows


def entry_line(row: tuple[str, str, str, str, int]) -> bytes:
    rel, t, mode, field4, size = row
    return f"{t}\t{mode}\t{size}\t{field4}\t./{rel}\n".encode("utf-8")


def manifest_payload(entries_bytes: bytes) -> str:
    return hashlib.sha256(entries_bytes).hexdigest()[:16]


def write_manifest(root: Path, distro: str, out: Path) -> tuple[int, int, str]:
    rows = walk_entries(root)
    entries_bytes = b"".join(entry_line(r) for r in rows)
    env = manifest_payload(entries_bytes)
    body = (
        f"{MANIFEST_HEADER}\n"
        f"# env={env}\n"
        f"# distro={distro}\n"
    ).encode("utf-8") + entries_bytes
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(body)
    return len(rows), len(body), env


def parse_manifest(path: Path) -> tuple[str, dict[str, tuple[str, str, str, str, int]]]:
    """返回 (distro, {rel_path: (type, mode, field4, rel_path, size)})。"""
    raw = path.read_bytes()
    lines = raw.splitlines()
    if not lines or lines[0].decode("utf-8", "replace").strip() != MANIFEST_HEADER:
        raise SystemExit(f"清单格式错误：缺少首行 {MANIFEST_HEADER!r}: {path}")
    distro = ""
    entries: dict[str, tuple[str, str, str, str, int]] = {}
    for ln in lines[1:]:
        if not ln.strip():
            continue
        if ln.startswith(b"#"):
            s = ln.decode("utf-8", "replace")
            if s.startswith("# distro="):
                distro = s.split("=", 1)[1].strip()
            continue
        text = ln.decode("utf-8", "surrogateescape")
        parts = text.split("\t")
        if len(parts) < 5:
            raise SystemExit(f"清单条目字段不足（{path}）：{text!r}")
        t, mode, size_s, field4, p = parts[0], parts[1], parts[2], parts[3], parts[4]
        try:
            size = int(size_s)
        except ValueError as e:
            raise SystemExit(f"清单条目 size 非法（{path}）：{text!r}") from e
        rel = p[2:] if p.startswith("./") else p
        rel = rel.rstrip("/")
        entries[rel] = (t, mode, field4, rel, size)
    return distro, entries


def env_of_manifest(path: Path) -> str:
    """环境指纹：只对条目行（f/d/l/o 开头，含原换行）求 SHA-256 前 16 位。"""
    h = hashlib.sha256()
    for ln in path.read_bytes().splitlines(keepends=True):
        if ln[:1] in (b"f", b"d", b"l", b"o"):
            h.update(ln)
    return h.hexdigest()[:16]


def topmost_deletes(deleted: set[str]) -> list[str]:
    out: list[str] = []
    for path in sorted(deleted):
        parts = path.split("/")
        covered = False
        for i in range(1, len(parts)):
            if "/".join(parts[:i]) in deleted:
                covered = True
                break
        if not covered:
            out.append(path)
    return out


def add_to_tar(tar: tarfile.TarFile, root: Path, rel: str) -> None:
    full = root / rel
    info = tar.gettarinfo(str(full), arcname="./" + rel)
    info.uid = 0
    info.gid = 0
    info.uname = ""
    info.gname = ""
    if info.isreg():
        with full.open("rb") as f:
            tar.addfile(info, f)
    else:
        tar.addfile(info)


def cmd_manifest(args: argparse.Namespace) -> int:
    root = Path(args.root).resolve()
    if not root.is_dir():
        raise SystemExit(f"rootfs 目录不存在: {root}")
    out = Path(args.out)
    n, nbytes, env = write_manifest(root, args.distro, out)
    print(f"manifest entries={n} bytes={nbytes} env={env} distro={args.distro}")
    return 0


def cmd_env(args: argparse.Namespace) -> int:
    p = Path(args.manifest)
    if not p.is_file():
        raise SystemExit(f"清单不存在: {p}")
    print(f"env={env_of_manifest(p)}")
    return 0


def cmd_patch(args: argparse.Namespace) -> int:
    root = Path(args.root).resolve()
    base_path = Path(args.base)
    new_path = Path(args.new)
    if not root.is_dir():
        raise SystemExit(f"rootfs 目录不存在: {root}")
    _, base_map = parse_manifest(base_path)
    _, new_map = parse_manifest(new_path)

    deleted_paths = set(base_map) - set(new_map)
    deletes = topmost_deletes(deleted_paths)
    changed = [
        path
        for path, entry in new_map.items()
        if path not in base_map or base_map[path] != entry
    ]
    if not changed and not deletes:
        raise SystemExit("新旧清单没有差异，不应生成补丁")

    base_env = env_of_manifest(base_path)
    new_env = env_of_manifest(new_path)
    info_text = (
        f"{PATCH_HEADER}\n"
        f"base={base_env}\n"
        f"new={new_env}\n"
        f"deletes={len(deletes)}\n"
        + "".join(p + "\n" for p in deletes)
    ).encode("utf-8")

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(prefix="zd-patch-", suffix=".tar", delete=False) as tmp:
        tmp_path = Path(tmp.name)
    try:
        with tarfile.open(tmp_path, "w", format=tarfile.GNU_FORMAT) as tar:
            ti = tarfile.TarInfo(PATCH_INFO_NAME)
            ti.size = len(info_text)
            ti.mode = 0o644
            ti.mtime = 0
            ti.uid = ti.gid = 0
            ti.uname = ti.gname = ""
            tar.addfile(ti, io.BytesIO(info_text))
            for rel in sorted(changed):
                full = root / rel
                if not (full.exists() or full.is_symlink()):
                    raise SystemExit(f"新清单中的路径在 rootfs 里不存在: {rel}")
                add_to_tar(tar, root, rel)
        try:
            subprocess.run(
                ["zstd", "-q", "-19", "-T0", "-f", str(tmp_path), "-o", str(out)],
                check=True,
            )
        except FileNotFoundError as e:
            raise SystemExit("找不到 zstd 命令；补丁压缩需要 zstd") from e
    finally:
        try:
            tmp_path.unlink()
        except FileNotFoundError:
            pass
    print(
        f"patch base={base_env} new={new_env} changed={len(changed)} "
        f"deletes={len(deletes)} bytes={out.stat().st_size}"
    )
    return 0


def cmd_index(args: argparse.Namespace) -> int:
    manifest = Path(args.new_manifest)
    if not manifest.is_file():
        raise SystemExit(f"新清单不存在: {manifest}")
    pkg = Path(args.pkg)
    if not pkg.is_file():
        raise SystemExit(f"安装包不存在: {pkg}")
    distro, _ = parse_manifest(manifest)
    distro = args.distro or distro
    env = env_of_manifest(manifest)
    tag = args.tag or os.environ.get("ROOTFS_RELEASE_TAG") or (
        f"rootfs-{args.version}-{_dt.datetime.now(_dt.timezone.utc).strftime('%Y.%m.%d')}"
    )
    base_url = f"https://github.com/{args.repo}/releases/download/{tag}"

    patch_obj = None
    if args.patch:
        patch_path = Path(args.patch)
        if not patch_path.is_file():
            raise SystemExit(f"补丁不存在: {patch_path}")
        if not args.patch_from:
            raise SystemExit("使用 --patch 时必须同时提供 --patch-from <基线 env>")
        patch_obj = {
            "from": args.patch_from.lower(),
            "url": f"{base_url}/{patch_path.name}",
            "sha256": sha256_file(patch_path),
            "size": patch_path.stat().st_size,
        }

    built_at = args.built_at or _dt.datetime.now(_dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    index = {
        "schema": 2,
        "distro": distro,
        "version": args.version,
        "env": env,
        "builtAt": built_at,
        "url": f"{base_url}/{args.asset}",
        "sha256": sha256_file(pkg),
        "size": pkg.stat().st_size,
        "manifestUrl": f"{base_url}/{manifest.name}",
        "patch": patch_obj,
    }
    text = json.dumps(index, ensure_ascii=False, indent=2) + "\n"
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(text.encode("utf-8"))
    print(f"index distro={distro} version={args.version} env={env} tag={tag} -> {out}")
    return 0


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(description="证道 rootfs 清单 / 增量补丁 / 环境索引工具")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("manifest", help="生成 rootfs 清单")
    p.add_argument("--root", required=True)
    p.add_argument("--out", required=True)
    p.add_argument("--distro", required=True)
    p.set_defaults(func=cmd_manifest)

    p = sub.add_parser("env", help="从清单计算 16 位 env 指纹")
    p.add_argument("--manifest", required=True)
    p.set_defaults(func=cmd_env)

    p = sub.add_parser("patch", help="生成增量补丁 tar.zst")
    p.add_argument("--root", required=True)
    p.add_argument("--base", required=True)
    p.add_argument("--new", required=True)
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_patch)

    p = sub.add_parser("index", help="生成 rootfs-index.json")
    p.add_argument("--new-manifest", required=True)
    p.add_argument("--pkg", required=True)
    p.add_argument("--repo", required=True)
    p.add_argument("--distro", required=True)
    p.add_argument("--version", required=True)
    p.add_argument("--asset", required=True)
    p.add_argument("--tag", default="")
    p.add_argument("--patch", default="")
    p.add_argument("--patch-from", default="")
    p.add_argument("--built-at", default="")
    p.add_argument("--out", required=True)
    p.set_defaults(func=cmd_index)
    return ap


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    sys.exit(main())