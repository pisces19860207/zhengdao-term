#!/bin/bash
# 证道终端第一方原型 · 虚径 P0-3 生产等价启动/会话真实 Debian 工具链验证套件
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 由虚径生产等价会话宿主候选（zd_vpath_host）在真实 PTY 会话里执行；全部离线。
set -euo pipefail

umask 022
PREFIX="$(mktemp -d /tmp/zd_vpath_p03.XXXXXX)"
cleanup() {
  rm -rf "$PREFIX"
  rm -f /root/.zd_vpath_suite_home_$$
}
trap cleanup EXIT

echo "== session baseline (cwd/home/pty/binds)"
PWD_NOW="$(pwd)"
echo "ZD_VPATH_P0_3_PWD=$PWD_NOW"
[ "$PWD_NOW" = "/root" ] || { echo "unexpected cwd: $PWD_NOW" >&2; exit 1; }
if CWD_LINK="$(readlink /proc/self/cwd 2>/dev/null)"; then
  echo "ZD_VPATH_P0_3_PROC_CWD=$CWD_LINK"
else
  echo "ZD_VPATH_P0_3_PROC_CWD=UNREADABLE"
fi
echo "ZD_VPATH_P0_3_HOME=$HOME"
[ "$HOME" = "/root" ] || { echo "unexpected HOME: $HOME" >&2; exit 1; }
echo "ZD_VPATH_P0_3_UID=$(id -u)"
[ "$(id -u)" = "0" ] || { echo "fake-root uid expected 0" >&2; exit 1; }
echo "ZD_VPATH_P0_3_HOSTNAME_ENV=${ZD_GUEST_HOSTNAME:-}"
[ "${ZD_GUEST_HOSTNAME:-}" = "zhengdao" ] || { echo "missing ZD_GUEST_HOSTNAME=zhengdao" >&2; exit 1; }
ETC_HOSTNAME="$(cat /etc/hostname)"
echo "ZD_VPATH_P0_3_ETC_HOSTNAME=$ETC_HOSTNAME"
[ "$ETC_HOSTNAME" = "zhengdao" ] || { echo "unexpected /etc/hostname: $ETC_HOSTNAME" >&2; exit 1; }
echo "ZD_VPATH_P0_3_UNAME_N=$(uname -n)"
echo "ZD_VPATH_P0_3_MEMINFO_TOTAL_KB=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)"
SIZE="$(stty size)"
echo "ZD_VPATH_P0_3_PTY_SIZE=$SIZE"
[ "$SIZE" = "24 80" ] || { echo "unexpected PTY size: $SIZE" >&2; exit 1; }
SHM_MODE="$(stat -c '%a' /dev/shm)"
echo "ZD_VPATH_P0_3_DEV_SHM_MODE=$SHM_MODE"
[ "$SHM_MODE" = "1777" ] || { echo "unexpected /dev/shm mode: $SHM_MODE" >&2; exit 1; }
TMP_MODE="$(stat -c '%a' /tmp)"
echo "ZD_VPATH_P0_3_TMP_MODE=$TMP_MODE"
[ "$TMP_MODE" = "1777" ] || { echo "unexpected /tmp mode: $TMP_MODE" >&2; exit 1; }
[ -d /workspace ] || { echo "missing /workspace bind" >&2; exit 1; }
[ -d /opt/zhengdao ] || { echo "missing /opt/zhengdao bind" >&2; exit 1; }
echo "ZD_VPATH_P0_3_WORKSPACE_STORE_DIRS_OK"
HOME_PROBE="/root/.zd_vpath_suite_home_$$"
printf 'HOME_BIND_WRITE_OK\n' > "$HOME_PROBE"
HOME_READ="$(cat "$HOME_PROBE")"
rm -f "$HOME_PROBE"
[ "$HOME_READ" = "HOME_BIND_WRITE_OK" ] || { echo "home bind write/read failed" >&2; exit 1; }
echo "ZD_VPATH_P0_3_HOME_BIND_OK"

echo "== bash/dash/coreutils"
echo "ZD_VPATH_P0_3_BASH_VERSION=$BASH_VERSION"
/bin/bash --noprofile --norc -c 'test 1 -eq 1; echo ZD_VPATH_P0_3_BASH_OK'
/bin/dash -c 'test 1 -eq 1; echo ZD_VPATH_P0_3_DASH_OK'
CORE_LS="$(/bin/ls -d /tmp)"
echo "ZD_VPATH_P0_3_COREUTILS_LS=$CORE_LS"
CORE_CP="$PREFIX/coreutils_copy.txt"
printf 'coreutils-data\n' > "$PREFIX/coreutils_src.txt"
/bin/cp "$PREFIX/coreutils_src.txt" "$CORE_CP"
[ "$(cat "$CORE_CP")" = "coreutils-data" ]
/bin/rm -f "$CORE_CP" "$PREFIX/coreutils_src.txt"
echo "ZD_VPATH_P0_3_COREUTILS_OK"

echo "== Node 24 LTS"
NODE24_BIN="/opt/zd-node24/bin/node"
if [ ! -x "$NODE24_BIN" ]; then
  echo "missing real Node 24 binary: $NODE24_BIN" >&2
  exit 1
fi
NODE24_VERSION="$("$NODE24_BIN" --version)"
echo "ZD_VPATH_P0_3_NODE24_VERSION=$NODE24_VERSION"
case "$NODE24_VERSION" in
  v24.*) ;;
  *) echo "Node 24 version mismatch: $NODE24_VERSION" >&2; exit 1 ;;
esac
NODE24_TITLE="$("$NODE24_BIN" -e "process.title='npm'; console.log(process.title + '|' + process.version)")"
echo "ZD_VPATH_P0_3_NODE24_TITLE_RAW=$NODE24_TITLE"
[ "$NODE24_TITLE" = "npm|$NODE24_VERSION" ] || { echo "Node24 process.title mismatch" >&2; exit 1; }
echo "ZD_VPATH_P0_3_NODE24_TITLE_OK"
NODE24_PATH="/opt/zd-node24/bin:/root/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
NODE24_WHICH_NODE="$(PATH="$NODE24_PATH" command -v node)"
echo "ZD_VPATH_P0_3_NODE24_PATH_NODE=$NODE24_WHICH_NODE"
[ "$NODE24_WHICH_NODE" = "$NODE24_BIN" ] || { echo "Node24 PATH resolution mismatch" >&2; exit 1; }
NODE24_NPM_VERSION="$(PATH="$NODE24_PATH" /opt/zd-node24/bin/npm --version)"
echo "ZD_VPATH_P0_3_NODE24_NPM_VERSION=$NODE24_NPM_VERSION"
printf '%s' "$NODE24_NPM_VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+' || { echo "bad Node24 npm version" >&2; exit 1; }
echo "ZD_VPATH_P0_3_NODE24_NPM_OK"
NODE24_NPX_VERSION="$(PATH="$NODE24_PATH" /opt/zd-node24/bin/npx --version)"
echo "ZD_VPATH_P0_3_NODE24_NPX_VERSION=$NODE24_NPX_VERSION"
printf '%s' "$NODE24_NPX_VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+' || { echo "bad Node24 npx version" >&2; exit 1; }
echo "ZD_VPATH_P0_3_NODE24_NPX_OK"

echo "== Node 26"
NODE26_BIN="/usr/bin/node"
if [ ! -x "$NODE26_BIN" ]; then
  echo "missing Node 26 binary: $NODE26_BIN" >&2
  exit 1
fi
NODE26_VERSION="$("$NODE26_BIN" --version)"
echo "ZD_VPATH_P0_3_NODE26_VERSION=$NODE26_VERSION"
case "$NODE26_VERSION" in
  v26.*) ;;
  *) echo "Node 26 version mismatch: $NODE26_VERSION" >&2; exit 1 ;;
esac
NODE26_TITLE="$("$NODE26_BIN" -e "process.title='npm'; console.log(process.title + '|' + process.version)")"
echo "ZD_VPATH_P0_3_NODE26_TITLE_RAW=$NODE26_TITLE"
[ "$NODE26_TITLE" = "npm|$NODE26_VERSION" ] || { echo "Node26 process.title mismatch" >&2; exit 1; }
echo "ZD_VPATH_P0_3_NODE26_TITLE_OK"
NODE26_NPM_VERSION="$(/usr/bin/npm --version)"
echo "ZD_VPATH_P0_3_NODE26_NPM_VERSION=$NODE26_NPM_VERSION"
printf '%s' "$NODE26_NPM_VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+' || { echo "bad Node26 npm version" >&2; exit 1; }
echo "ZD_VPATH_P0_3_NODE26_NPM_OK"
NODE26_NPX_VERSION="$(/usr/bin/npx --version)"
echo "ZD_VPATH_P0_3_NODE26_NPX_VERSION=$NODE26_NPX_VERSION"
printf '%s' "$NODE26_NPX_VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+' || { echo "bad Node26 npx version" >&2; exit 1; }
echo "ZD_VPATH_P0_3_NODE26_NPX_OK"

echo "== npm local offline install (Node 26 /usr/bin/npm)"
NPMPKG="$PREFIX/npm_pkg"
NPMOUT="$PREFIX/npm_out"
mkdir -p "$NPMPKG"
printf '{"name":"zd-vpath-p03-local","version":"1.0.0","main":"index.js"}\n' > "$NPMPKG/package.json"
printf 'module.exports=42;\n' > "$NPMPKG/index.js"
NPM_CONFIG_CACHE="$PREFIX/npm_cache" /usr/bin/npm install --prefix "$NPMOUT" \
  --offline --no-audit --no-fund "$NPMPKG" > "$PREFIX/npm.log" 2>&1
/usr/bin/node -e "const v=require('$NPMOUT/node_modules/zd-vpath-p03-local'); if(v!==42) process.exit(1); console.log('ZD_VPATH_P0_3_NPM_INSTALL_OK')"

echo "== Python 3.13+"
PYTHON_VERSION="$(/usr/bin/python3 --version 2>&1)"
echo "ZD_VPATH_P0_3_PYTHON_VERSION=$PYTHON_VERSION"
/usr/bin/python3 - <<'PY'
import os
import sys
import tempfile
assert sys.version_info[:2] >= (3, 13), sys.version
with tempfile.NamedTemporaryFile(dir="/tmp", prefix="zd_vpath_p03_py_", delete=True) as f:
    f.write(b"PY_OK")
    f.flush()
    assert open(f.name, "rb").read() == b"PY_OK"
    p = f.name
assert not os.path.exists(p)
print("ZD_VPATH_P0_3_PYTHON_OK")
PY

echo "== uv"
if ! command -v uv >/dev/null 2>&1; then
  echo "missing uv" >&2
  exit 1
fi
UV_VERSION="$(uv --version)"
echo "ZD_VPATH_P0_3_UV_VERSION=$UV_VERSION"
UV_VENV="$PREFIX/uv_venv"
uv venv --offline --no-project "$UV_VENV" > "$PREFIX/uv.log" 2>&1
[ -x "$UV_VENV/bin/python" ] || { echo "uv venv python missing" >&2; exit 1; }
UV_PY="$("$UV_VENV/bin/python" -c 'print(42)')"
[ "$UV_PY" = "42" ] || { echo "uv venv python failed" >&2; exit 1; }
echo "ZD_VPATH_P0_3_UV_OK"

echo "== git"
GIT_VERSION="$(git --version)"
echo "ZD_VPATH_P0_3_GIT_VERSION=$GIT_VERSION"
GITREPO="$PREFIX/git_repo"
git init -q "$GITREPO"
git -C "$GITREPO" config user.email "zd@example.invalid"
git -C "$GITREPO" config user.name "zd-vpath-probe"
printf 'git-data\n' > "$GITREPO/data.txt"
git -C "$GITREPO" add data.txt
git -C "$GITREPO" commit -q -m "zd vpath p0-3"
GIT_LOG="$(git -C "$GITREPO" log -1 --pretty=%s)"
echo "ZD_VPATH_P0_3_GIT_LOG=$GIT_LOG"
[ "$GIT_LOG" = "zd vpath p0-3" ] || { echo "git commit/log failed" >&2; exit 1; }
echo "ZD_VPATH_P0_3_GIT_OK"

echo "== dpkg data install + apt simulate (offline, no chroot/postinst)"
PKG="$PREFIX/pkg"
mkdir -p "$PKG/DEBIAN" "$PKG/usr/share/zdvpath-p03"
cat > "$PKG/DEBIAN/control" <<'EOF'
Package: zd-vpath-p03-data
Version: 1.0
Architecture: arm64
Maintainer: zd <zd@example.invalid>
Description: zd_vpath P0-3 offline data install probe
EOF
echo "vpath-p03-data" > "$PKG/usr/share/zdvpath-p03/data.txt"
chmod 755 "$PKG" "$PKG/DEBIAN" "$PKG/usr" "$PKG/usr/share" "$PKG/usr/share/zdvpath-p03"
chmod 644 "$PKG/DEBIAN/control" "$PKG/usr/share/zdvpath-p03/data.txt"
dpkg-deb --build "$PKG" "$PREFIX/zd-vpath-p03.deb" > "$PREFIX/dpkg-build.log" 2>&1
DPKG_ROOT="$PREFIX/dpkg_root"
mkdir -p "$DPKG_ROOT/var/lib/dpkg/info" "$DPKG_ROOT/var/lib/dpkg/updates" \
         "$DPKG_ROOT/var/lib/dpkg/triggers" "$DPKG_ROOT/var/log"
: > "$DPKG_ROOT/var/lib/dpkg/status"
chmod 644 "$DPKG_ROOT/var/lib/dpkg/status"
dpkg --instdir="$DPKG_ROOT" --admindir="$DPKG_ROOT/var/lib/dpkg" \
  --force-not-root -i "$PREFIX/zd-vpath-p03.deb" > "$PREFIX/dpkg-install.log" 2>&1
[ "$(cat "$DPKG_ROOT/usr/share/zdvpath-p03/data.txt")" = "vpath-p03-data" ]
DPKG_QUERY="$(dpkg-query --admindir="$DPKG_ROOT/var/lib/dpkg" --show zd-vpath-p03-data)"
echo "ZD_VPATH_P0_3_DPKG_QUERY=$DPKG_QUERY"
printf '%s' "$DPKG_QUERY" | grep -q '^zd-vpath-p03-data[[:space:]]' || { echo "dpkg-query failed" >&2; exit 1; }
echo "ZD_VPATH_P0_3_DPKG_DATA_INSTALL_OK"
apt-get check > "$PREFIX/apt-check.log" 2>&1
apt-get -s install bash > "$PREFIX/apt-sim.log" 2>&1
echo "ZD_VPATH_P0_3_APT_SIM_OK"

echo "== agent CLI"
AGENT_CLI=""
for c in hermes claude codex opencode gemini; do
  if command -v "$c" >/dev/null 2>&1; then
    AGENT_CLI="$c"
    break
  fi
done
if [ -n "$AGENT_CLI" ]; then
  echo "ZD_VPATH_P0_3_AGENT_CLI=$AGENT_CLI"
  timeout 20 "$AGENT_CLI" --version
  echo "ZD_VPATH_P0_3_AGENT_CLI_OK"
else
  echo "ZD_VPATH_P0_3_AGENT_CLI=NOT_RUN"
fi

echo "ZD_SV_VPATH_PROD_SUITE_OK"
