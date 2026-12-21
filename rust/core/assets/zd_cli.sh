#!/bin/sh
# 证道文档桥 guest CLI（由 App 在启动 proot 前写入 /usr/local/bin/zd；手改会被覆盖）
# 只通过 App 私有目录里的 Unix Domain Socket 访问宿主 Rust 文档服务；不发网络包、不装新依赖。
set -u

SOCK="/root/.zhengdao/zd.sock"

json_escape() {
  printf '%s' "$1" | awk '
    BEGIN { ORS = "" }
    {
      if (NR > 1) printf "%s", "\\n"
      s = $0
      n = length(s)
      for (i = 1; i <= n; i++) {
        c = substr(s, i, 1)
        if (c == "\\") printf "%s", "\\\\"
        else if (c == "\"") printf "%s", "\\\""
        else if (c == "\t") printf "%s", "\\t"
        else if (c == "\r") printf "%s", "\\r"
        else printf "%s", c
      }
    }'
}

die_json() {
  printf '{"ok":false,"error":"%s"}\n' "$(json_escape "$1")"
  exit 1
}

usage() {
  cat <<'EOF'
{"ok":false,"error":"用法: zd doc <list|read|search|replace|open|save|status> ...","usage":["zd doc list [dir]","zd doc read <path> [--page N] [--line N] [--lines N] [--start N --end N]","zd doc search <path> <query> [--ignore-case] [--max N]","zd doc replace <path> <find> <replace> [--all]","zd doc open <path> [--page N]","zd doc save <path>","zd doc status <path>"]}
EOF
}

[ "${1:-}" = "doc" ] || { usage; exit 1; }
shift
cmd="${1:-}"
[ -n "$cmd" ] || { usage; exit 1; }
shift

command -v curl >/dev/null 2>&1 || die_json "未找到 curl，无法连接 zd.sock"
[ -S "$SOCK" ] || die_json "文档桥未就绪：$SOCK 不存在（请确认证道 App 正在运行）"

rpc() {
  out=$(curl -sS --max-time 30 --unix-socket "$SOCK" \
    -H 'Content-Type: application/json' \
    --data-binary "$1" \
    http://localhost/rpc 2>&1) || die_json "文档桥请求失败：$out"
  [ -n "$out" ] || die_json "文档桥返回为空"
  printf '%s\n' "$out"
  case "$out" in
    '{"ok":false'*) exit 1 ;;
  esac
}

case "$cmd" in
  list)
    dir="${1:-}"
    if [ -n "$dir" ]; then
      rpc "{\"op\":\"list\",\"dir\":\"$(json_escape "$dir")\"}"
    else
      rpc '{"op":"list"}'
    fi
    ;;
  read)
    [ $# -ge 1 ] || usage
    path="$1"; shift
    body="{\"op\":\"read\",\"path\":\"$(json_escape "$path")\""
    while [ $# -gt 0 ]; do
      case "$1" in
        --page) [ $# -ge 2 ] || die_json "--page 需要参数"; body="$body,\"page\":$2"; shift 2 ;;
        --line) [ $# -ge 2 ] || die_json "--line 需要参数"; body="$body,\"line\":$2"; shift 2 ;;
        --lines) [ $# -ge 2 ] || die_json "--lines 需要参数"; body="$body,\"count\":$2"; shift 2 ;;
        --start) [ $# -ge 2 ] || die_json "--start 需要参数"; body="$body,\"startByte\":$2"; shift 2 ;;
        --end) [ $# -ge 2 ] || die_json "--end 需要参数"; body="$body,\"endByte\":$2"; shift 2 ;;
        *) die_json "未知参数：$1" ;;
      esac
    done
    rpc "$body}"
    ;;
  search)
    [ $# -ge 2 ] || usage
    path="$1"; query="$2"; shift 2
    body="{\"op\":\"search\",\"path\":\"$(json_escape "$path")\",\"query\":\"$(json_escape "$query")\""
    while [ $# -gt 0 ]; do
      case "$1" in
        --ignore-case) body="$body,\"caseSensitive\":false"; shift ;;
        --max) [ $# -ge 2 ] || die_json "--max 需要参数"; body="$body,\"max\":$2"; shift 2 ;;
        *) die_json "未知参数：$1" ;;
      esac
    done
    rpc "$body}"
    ;;
  replace)
    [ $# -ge 3 ] || usage
    path="$1"; find="$2"; repl="$3"; shift 3
    body="{\"op\":\"replace\",\"path\":\"$(json_escape "$path")\",\"query\":\"$(json_escape "$find")\",\"replacement\":\"$(json_escape "$repl")\""
    all_arg=""
    while [ $# -gt 0 ]; do
      case "$1" in
        --all) all_arg=',"all":true'; shift ;;
        --first) all_arg=',"all":false'; shift ;;
        --ignore-case) body="$body,\"caseSensitive\":false"; shift ;;
        *) die_json "未知参数：$1" ;;
      esac
    done
    if [ -n "$all_arg" ]; then
      body="$body$all_arg}"
    else
      body="$body,\"all\":false}"
    fi
    rpc "$body"
    ;;
  open)
    [ $# -ge 1 ] || usage
    path="$1"; shift
    body="{\"op\":\"open\",\"path\":\"$(json_escape "$path")\""
    while [ $# -gt 0 ]; do
      case "$1" in
        --page) [ $# -ge 2 ] || die_json "--page 需要参数"; body="$body,\"page\":$2"; shift 2 ;;
        *) die_json "未知参数：$1" ;;
      esac
    done
    rpc "$body}"
    ;;
  save)
    [ $# -ge 1 ] || usage
    path="$1";
    rpc "{\"op\":\"save\",\"path\":\"$(json_escape "$path")\"}"
    ;;
  status)
    [ $# -ge 1 ] || usage
    path="$1";
    rpc "{\"op\":\"status\",\"path\":\"$(json_escape "$path")\"}"
    ;;
  *)
    usage
    exit 1
    ;;
esac