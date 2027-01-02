#!/usr/bin/env bash
# 构建证道终端 Hermes 无头 CLI 离线包：
#   hermes-<version>-linux-arm64.tar.zst + .sha256
#
# 来源为 NousResearch/hermes-agent 稳定发布附带的 CLI agent-payload；只取
# AppImage squashfs 内的 resources/agent-payload，不打包 Electron 桌面/GUI。
# 按 docs/FEATURE-LEDGER.md §6.15：剔除 cua-driver 与 uv 缓存，不提供浏览器/桌面组件。
set -euo pipefail

VERSION="${1:?用法: tools/build-hermes-offline.sh <version> <outdir> [appimage]}"
OUT_DIR="${2:?用法: tools/build-hermes-offline.sh <version> <outdir> [appimage]}"
APPIMAGE="${3:-}"
CACHE_DIR="${HERMES_CACHE_DIR:-$PWD/.cache/hermes-offline}"

case "$VERSION" in
  1.0.8)
    DEFAULT_URL="https://hermes-assets.nousresearch.com/releases/tag/rc.1-v${VERSION}/HermesBundled-${VERSION}-linux-arm64.AppImage"
    EXPECTED_SHA="${HERMES_APPIMAGE_SHA256:-4e8ac297420be73df7463d3df73a1fba2ae810f1b98c08a14b122da3bc64ac89}"
    DEFAULT_OFFSET="${HERMES_SQUASHFS_OFFSET:-936456}"
    ;;
  1.1.3)
    DEFAULT_URL="https://hermes-assets.nousresearch.com/releases/tag/rc.1-v${VERSION}/HermesBundled-${VERSION}-linux-arm64.AppImage"
    EXPECTED_SHA="${HERMES_APPIMAGE_SHA256:-d7fb35b9fbf02a7db248c822bd820400aaf55d25f7b35d1d07188e430e9292a8}"
    DEFAULT_OFFSET="${HERMES_SQUASHFS_OFFSET:-936456}"
    ;;
  *)
    DEFAULT_URL="${HERMES_APPIMAGE_URL:-https://hermes-assets.nousresearch.com/releases/tag/rc.1-v${VERSION}/HermesBundled-${VERSION}-linux-arm64.AppImage}"
    EXPECTED_SHA="${HERMES_APPIMAGE_SHA256:-}"
    DEFAULT_OFFSET="${HERMES_SQUASHFS_OFFSET:-}"
    ;;
esac
[ -n "$EXPECTED_SHA" ] || { echo "未知版本 $VERSION：请显式设置 HERMES_APPIMAGE_SHA256" >&2; exit 2; }

mkdir -p "$CACHE_DIR" "$OUT_DIR"
if [ -z "$APPIMAGE" ]; then
  APPIMAGE="$CACHE_DIR/HermesBundled-${VERSION}-linux-arm64.AppImage"
  if [ ! -f "$APPIMAGE" ]; then
    echo "下载官方 AppImage：$DEFAULT_URL"
    curl -fL --retry 3 --retry-delay 2 -o "$APPIMAGE.part" "$DEFAULT_URL"
    mv "$APPIMAGE.part" "$APPIMAGE"
  fi
fi
test -s "$APPIMAGE"
ACTUAL_SHA="$(sha256sum "$APPIMAGE" | awk '{print $1}')"
if [ "$ACTUAL_SHA" != "$EXPECTED_SHA" ]; then
  echo "官方 AppImage SHA-256 不匹配：$ACTUAL_SHA != $EXPECTED_SHA" >&2
  exit 3
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/hermes-offline.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
OFFSET="$DEFAULT_OFFSET"
if [ -z "$OFFSET" ]; then
  echo "自动探测 squashfs 偏移…"
  CANDIDATES="$(python3 - "$APPIMAGE" <<'PY'
import sys
with open(sys.argv[1], 'rb') as f:
    b = f.read(16 * 1024 * 1024)
out, i = [], 0
while len(out) < 16:
    j = b.find(b'hsqs', i)
    if j < 0:
        break
    out.append(str(j))
    i = j + 1
print(' '.join(out))
PY
)"
  for off in $CANDIDATES; do
    if unsquashfs -o "$off" -l "$APPIMAGE" >/dev/null 2>&1; then
      OFFSET="$off"
      break
    fi
  done
fi
[ -n "$OFFSET" ] || { echo "无法定位 AppImage 内 squashfs 偏移" >&2; exit 4; }
echo "提取 resources/agent-payload（squashfs 偏移 $OFFSET）"
# unsquashfs 要求目标目录不存在（由它自行创建）
unsquashfs -no-xattrs -o "$OFFSET" -d "$WORK/appimage" "$APPIMAGE" resources/agent-payload >/dev/null

PAYLOAD="$WORK/appimage/resources/agent-payload"
test -x "$PAYLOAD/bin/hermes"
cp -a "$PAYLOAD" "$WORK/pkg"
PKG="$WORK/pkg"

# 账本 §6.15：桌面/浏览器/cua-driver 不随离线包分发，首次启动也不安装/下载。
rm -rf "$PKG/tools"/cua-driver-* "$PKG/uv-cache"
python3 - "$PKG" <<'PY'
import json, pathlib, sys
pkg = pathlib.Path(sys.argv[1])
facts_path = pkg / 'tools/facts.json'
facts = json.loads(facts_path.read_text(encoding='utf-8'))
removed = []
for key in list(facts.get('packages', {})):
    if key == 'cua-driver':
        facts['packages'].pop(key)
        removed.append(key)
facts_path.write_text(json.dumps(facts, ensure_ascii=False, indent=2, sort_keys=True) + '\n', encoding='utf-8')
features_path = pkg / 'enabled-features.json'
if features_path.is_file():
    feats = json.loads(features_path.read_text(encoding='utf-8'))
    extras = [x for x in feats.get('extras', []) if x != 'computer-use']
    if extras != feats.get('extras', []):
        feats['extras'] = extras
        features_path.write_text(json.dumps(feats, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
# 记录裁剪结果，构建日志可追溯；不写入包内。
print('removed facts packages:', ','.join(removed) or '(none)')
PY

if find "$PKG" -maxdepth 4 \( -iname '*cua-driver*' -o -iname '*chromium*' -o -iname '*playwright*' \) -print -quit | grep -q .; then
  echo "离线包仍包含禁止分发的浏览器/cua-driver 组件" >&2
  find "$PKG" -maxdepth 4 \( -iname '*cua-driver*' -o -iname '*chromium*' -o -iname '*playwright*' \) | head -20 >&2
  exit 5
fi

OUT_NAME="hermes-${VERSION}-linux-arm64.tar.zst"
echo "打包 $OUT_NAME（zstd 级别 ${ZSTD_LEVEL:-19}）"
rm -f "$OUT_DIR/$OUT_NAME" "$OUT_DIR/$OUT_NAME.sha256"
( cd "$PKG" && tar \
    --sort=name \
    --mtime='UTC 2020-01-01' \
    --owner=0 --group=0 --numeric-owner \
    --format=gnu \
    -cf - . ) | zstd -T0 "-${ZSTD_LEVEL:-19}" -q -o "$OUT_DIR/$OUT_NAME"
( cd "$OUT_DIR" && sha256sum "$OUT_NAME" > "$OUT_NAME.sha256" )
ls -lh "$OUT_DIR/$OUT_NAME" "$OUT_DIR/$OUT_NAME.sha256"
cat "$OUT_DIR/$OUT_NAME.sha256"