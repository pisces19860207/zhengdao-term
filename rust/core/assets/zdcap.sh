#!/bin/sh
# zhengdao zdcap —— guest 能力与身份自检（由 App 每次启动会话前写入，手改会被覆盖）
#
# 用法：zdcap
# 只读探测，不修改用户数据；临时探针文件用完即删。
set -u

say() {
  printf '%s=%s\n' "$1" "$2"
}

read_mem_total_kb() {
  awk '/^MemTotal:/ { print $2; exit }' /proc/meminfo 2>/dev/null || true
}

probe_flock() {
  label="$1"
  dir="$2"
  if [ ! -d "$dir" ]; then
    say "flock_$label" "missing"
    return
  fi
  if ! command -v flock >/dev/null 2>&1; then
    say "flock_$label" "no-flock-command"
    return
  fi
  f="$dir/.zdcap-flock.$$"
  if ( : > "$f" ) 2>/dev/null; then
    if flock -n "$f" -c true 2>/dev/null; then
      say "flock_$label" "ok"
    else
      say "flock_$label" "unsupported"
    fi
    rm -f "$f" 2>/dev/null
  else
    say "flock_$label" "unwritable"
  fi
}

probe_hardlink() {
  label="$1"
  dir="$2"
  if [ ! -d "$dir" ]; then
    say "hardlink_$label" "missing"
    return
  fi
  a="$dir/.zdcap-link-a.$$"
  b="$dir/.zdcap-link-b.$$"
  rm -f "$a" "$b" 2>/dev/null
  if printf 'zdcap\n' > "$a" 2>/dev/null && ln "$a" "$b" 2>/dev/null; then
    ia="$(ls -di "$a" 2>/dev/null | awk '{print $1}')"
    ib="$(ls -di "$b" 2>/dev/null | awk '{print $1}')"
    if [ -n "$ia" ] && [ "$ia" = "$ib" ]; then
      say "hardlink_$label" "ok"
    else
      say "hardlink_$label" "copied-not-linked"
    fi
  else
    say "hardlink_$label" "unsupported"
  fi
  rm -f "$a" "$b" 2>/dev/null
}

say "hostname" "$(uname -n 2>/dev/null || echo unknown)"
say "proc_hostname" "$(cat /proc/sys/kernel/hostname 2>/dev/null || echo unknown)"
mem_kb="$(read_mem_total_kb)"
say "proc_mem_total_kb" "${mem_kb:-unknown}"
say "uname_release" "$(uname -r 2>/dev/null || echo unknown)"
say "uname_machine" "$(uname -m 2>/dev/null || echo unknown)"

if [ -d /dev/shm ] && ( : > "/dev/shm/.zdcap-shm.$$" ) 2>/dev/null; then
  rm -f "/dev/shm/.zdcap-shm.$$" 2>/dev/null
  say "dev_shm" "writable"
else
  say "dev_shm" "unavailable"
fi

probe_flock root /root
probe_flock workspace /workspace
probe_hardlink root /root
probe_hardlink workspace /workspace