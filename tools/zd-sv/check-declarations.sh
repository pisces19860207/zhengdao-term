#!/usr/bin/env bash
# 证道终端第一方原型 · zd_sv 第一方声明头检查门禁
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 用途：构建前检查 tools/zd-sv 下受版本控制及未忽略的新增源文件是否带统一声明头；缺任一即非 0。
# 证据快照目录 tools/zd-sv/diff/evidence/ 非源码，不计入。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$HERE/../.." && pwd)"

cd "$REPO_ROOT"
total=0
bad=0
while IFS= read -r -d '' f; do
  # 证据快照目录（设备采集 XML/日志/脚本样本/APK 对比脚本）不是第一方源码，免声明头。
  case "$f" in
    tools/zd-sv/diff/evidence/*) continue ;;
  esac
  case "$f" in
    *.c|*.h|*.sh|*.py|*.java|*.kt|*.kts|*.rs|*.xml) ;;
    *) continue ;;
  esac
  total=$((total + 1))
  if ! grep -qF '独立开发声明' "$f"; then
    echo "缺少独立开发声明: $f" >&2
    bad=$((bad + 1))
  fi
done < <(git ls-files -z --cached --others --exclude-standard -- 'tools/zd-sv/**')

if (( bad > 0 )); then
  echo "ZD_SV_DECLARATIONS_FAIL missing=$bad total=$total" >&2
  exit 1
fi
echo "ZD_SV_DECLARATIONS_OK files=$total"
