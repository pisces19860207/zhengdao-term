#!/usr/bin/env bash
# 证道终端第一方原型 · zd_sv 第一方声明头检查门禁
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 用途：构建前检查 tools/zd-sv 下受版本控制及未忽略的新增源文件是否带统一声明头；缺任一即非 0。
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$HERE/../.." && pwd)"

cd "$REPO_ROOT"
total=0
bad=0
while IFS= read -r -d '' f; do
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
