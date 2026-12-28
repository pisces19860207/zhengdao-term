#!/bin/bash
# 证道终端第一方原型 · zd_sv 2A 离线安装场景回归（在 guest rootfs 内运行）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
# 覆盖：dpkg 本地包安装、硬链条目解包、npm 本地离线安装、uv 离线虚拟环境、
# Python 磁盘/临时文件、Node statfs、apt 模拟安装。全部离线，不访问网络。
set -euo pipefail

PREFIX="/tmp/zd_sv_install_$$"
cleanup() {
  rm -rf "$PREFIX"
}
trap cleanup EXIT

umask 022
mkdir -p "$PREFIX"

run_quiet() {
  local log="$1"; shift
  if ! "$@" >"$log" 2>&1; then
    echo "COMMAND_FAILED: $*" >&2
    sed -n '1,80p' "$log" >&2
    exit 1
  fi
}

echo "== dpkg build + install"
PKG="$PREFIX/pkg"
mkdir -p "$PKG/DEBIAN" "$PKG/usr/share/zdprobe"
cat > "$PKG/DEBIAN/control" <<'EOF'
Package: zd-probe
Version: 1.0
Architecture: arm64
Maintainer: zd <zd@example.invalid>
Description: zd_sv probe package
EOF
echo "hello-zd" > "$PKG/usr/share/zdprobe/data.txt"
chmod 755 "$PKG" "$PKG/DEBIAN" "$PKG/usr" "$PKG/usr/share" "$PKG/usr/share/zdprobe"
chmod 644 "$PKG/DEBIAN/control" "$PKG/usr/share/zdprobe/data.txt"
run_quiet "$PREFIX/dpkg-build.log" dpkg-deb --build "$PKG" "$PREFIX/zd-probe.deb"

ROOT="$PREFIX/dpkg_root"
mkdir -p "$ROOT/var/lib/dpkg/info" "$ROOT/var/lib/dpkg/updates" \
         "$ROOT/var/lib/dpkg/triggers" "$ROOT/var/log"
: > "$ROOT/var/lib/dpkg/status"
chmod 644 "$ROOT/var/lib/dpkg/status"
run_quiet "$PREFIX/dpkg-install.log" dpkg \
  --instdir="$ROOT" --admindir="$ROOT/var/lib/dpkg" --force-not-root \
  -i "$PREFIX/zd-probe.deb"
[ "$(cat "$ROOT/usr/share/zdprobe/data.txt")" = "hello-zd" ]
run_quiet "$PREFIX/dpkg-status.log" dpkg-query \
  --admindir="$ROOT/var/lib/dpkg" --show zd-probe
grep -q '^zd-probe[[:space:]]' "$PREFIX/dpkg-status.log"
grep -q '1\.0' "$PREFIX/dpkg-status.log"
echo "DPKG_INSTALL_OK"

echo "== dpkg postinst offline minimal"
PKG2="$PREFIX/pkg_postinst"
mkdir -p "$PKG2/DEBIAN" "$PKG2/usr/share/zdpostinst"
cat > "$PKG2/DEBIAN/control" <<'EOF'
Package: zd-postinst-probe
Version: 1.0
Architecture: arm64
Maintainer: zd <zd@example.invalid>
Description: zd_sv postinst probe package
EOF
cat > "$PKG2/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
echo "ZD_POSTINST_RAN" > /tmp/zd_postinst_marker
EOF
echo "postinst-data" > "$PKG2/usr/share/zdpostinst/data.txt"
chmod 755 "$PKG2" "$PKG2/DEBIAN" "$PKG2/usr" "$PKG2/usr/share" \
      "$PKG2/usr/share/zdpostinst" "$PKG2/DEBIAN/postinst"
chmod 644 "$PKG2/DEBIAN/control" "$PKG2/usr/share/zdpostinst/data.txt"
run_quiet "$PREFIX/dpkg-postinst-build.log" dpkg-deb --build \
  "$PKG2" "$PREFIX/zd-postinst-probe.deb"

ROOT2="$PREFIX/dpkg_root_postinst"
mkdir -p "$ROOT2/tmp" "$ROOT2/var/lib/dpkg/info" \
         "$ROOT2/var/lib/dpkg/updates" "$ROOT2/var/lib/dpkg/triggers" \
         "$ROOT2/var/log"
chmod 1777 "$ROOT2/tmp"
: > "$ROOT2/var/lib/dpkg/status"
chmod 644 "$ROOT2/var/lib/dpkg/status"
rm -f /tmp/zd_postinst_marker "$ROOT2/tmp/zd_postinst_marker"
set +e
dpkg --instdir="$ROOT2" --admindir="$ROOT2/var/lib/dpkg" --force-not-root \
  -i "$PREFIX/zd-postinst-probe.deb" >"$PREFIX/dpkg-postinst-install.log" 2>&1
postinst_rc=$?
set -e
if [ "$postinst_rc" -ne 0 ]; then
  sed -n '1,80p' "$PREFIX/dpkg-postinst-install.log"
  echo "DPKG_POSTINST_INSTALL_RC=$postinst_rc"
fi
postinst_marker=""
if [ -f "$ROOT2/tmp/zd_postinst_marker" ] && \
   grep -q '^ZD_POSTINST_RAN$' "$ROOT2/tmp/zd_postinst_marker"; then
  postinst_marker="$ROOT2/tmp/zd_postinst_marker"
elif [ -f /tmp/zd_postinst_marker ] && \
     grep -q '^ZD_POSTINST_RAN$' /tmp/zd_postinst_marker; then
  postinst_marker="/tmp/zd_postinst_marker"
fi
if [ -n "$postinst_marker" ]; then
  echo "DPKG_POSTINST_RAN_OK marker=$postinst_marker"
  echo "SMOKE_INSTALL_POSTINST_OK"
else
  # 当前 App 域内 dpkg 会尝试 chroot 执行维护者脚本（chroot 返回 ENOSYS），
  # 无 root 环境下维护者脚本实际未执行：不得算通过，明确记录为未验证。
  echo "DPKG_POSTINST_UNVERIFIED_DETAIL rc=$postinst_rc marker_absent=1"
  echo "SMOKE_INSTALL_POSTINST_UNVERIFIED"
fi
rm -f /tmp/zd_postinst_marker

echo "== dpkg hardlink entry extract"
python3 - "$PREFIX/hl.deb" <<'PY'
import io
import sys
import tarfile

out = sys.argv[1]
control = (b"Package: zd-hl\nVersion: 1.0\nArchitecture: arm64\n"
           b"Maintainer: zd <zd@example.invalid>\n"
           b"Description: zd_sv hardlink probe package\n")

buf = io.BytesIO()
with tarfile.open(fileobj=buf, mode="w:gz", format=tarfile.GNU_FORMAT) as tf:
    for name in ("usr", "usr/share", "usr/share/zdhl"):
        ti = tarfile.TarInfo(name)
        ti.type = tarfile.DIRTYPE
        ti.mode = 0o755
        tf.addfile(ti)
    ti = tarfile.TarInfo("usr/share/zdhl/a")
    ti.size = len(b"hardlink-content\n")
    ti.mode = 0o644
    tf.addfile(ti, io.BytesIO(b"hardlink-content\n"))
    ti = tarfile.TarInfo("usr/share/zdhl/b")
    ti.type = tarfile.LNKTYPE
    ti.linkname = "usr/share/zdhl/a"
    ti.mode = 0o644
    tf.addfile(ti)
data = buf.getvalue()

cbuf = io.BytesIO()
with tarfile.open(fileobj=cbuf, mode="w:gz", format=tarfile.GNU_FORMAT) as tf:
    ti = tarfile.TarInfo("control")
    ti.size = len(control)
    ti.mode = 0o644
    tf.addfile(ti, io.BytesIO(control))
ctl = cbuf.getvalue()

with open(out, "wb") as f:
    f.write(b"!<arch>\n")
    for name, blob in (("debian-binary", b"2.0\n"),
                       ("control.tar.gz", ctl), ("data.tar.gz", data)):
        hdr = "%-16s%-12s%-6s%-6s%-8s%-10s`\n" % (
            name, "0", "0", "0", "100644", str(len(blob)))
        f.write(hdr.encode())
        f.write(blob)
        if len(blob) & 1:
            f.write(b"\n")
PY
run_quiet "$PREFIX/dpkg-hl.log" dpkg-deb --extract "$PREFIX/hl.deb" "$PREFIX/hl_out"
[ "$(cat "$PREFIX/hl_out/usr/share/zdhl/a")" = "hardlink-content" ]
[ "$(cat "$PREFIX/hl_out/usr/share/zdhl/b")" = "hardlink-content" ]
echo "DPKG_HARDLINK_EXTRACT_OK"

echo "== npm offline local install"
NPMPKG="$PREFIX/npm_pkg"
NPMOUT="$PREFIX/npm_out"
mkdir -p "$NPMPKG"
printf '{"name":"zd-local-pkg","version":"1.0.0","main":"index.js"}\n' > "$NPMPKG/package.json"
printf 'module.exports=42;\n' > "$NPMPKG/index.js"
if ! NPM_CONFIG_CACHE="$PREFIX/npm_cache" npm install --prefix "$NPMOUT" \
    --offline --no-audit --no-fund "$NPMPKG" > "$PREFIX/npm.log" 2>&1; then
  echo "COMMAND_FAILED: npm install" >&2
  sed -n '1,80p' "$PREFIX/npm.log" >&2
  exit 1
fi
node -e "const v=require('$NPMOUT/node_modules/zd-local-pkg'); if(v!==42) process.exit(1); console.log('NPM_INSTALL_OK', v)"

echo "== uv offline venv"
if ! uv venv --offline --no-project "$PREFIX/uv_venv" > "$PREFIX/uv.log" 2>&1; then
  echo "COMMAND_FAILED: uv venv" >&2
  sed -n '1,80p' "$PREFIX/uv.log" >&2
  exit 1
fi
[ -x "$PREFIX/uv_venv/bin/python" ]
[ "$("$PREFIX/uv_venv/bin/python" -c 'print(42)')" = "42" ]
echo "UV_VENV_OK"

echo "== python tempfile + disk usage"
python3 - <<'PY'
import os
import shutil
import tempfile

with tempfile.NamedTemporaryFile(dir="/tmp", prefix="zd_sv_py_", delete=True) as f:
    f.write(b"PY_TMP_OK")
    f.flush()
    assert open(f.name, "rb").read() == b"PY_TMP_OK"
    p = f.name
assert not os.path.exists(p)
u = shutil.disk_usage("/tmp")
assert u.total > 0 and u.free > 0, u
print("PYTHON_TMP_DISK_OK", u.total, u.free)
PY

echo "== node statfs"
node -e "const fs=require('fs'); const a=fs.statfsSync('/'); const b=fs.statfsSync('/tmp'); if(a.blocks!==b.blocks || a.bavail<=0) process.exit(1); console.log('NODE_STATFS_OK', a.blocks, a.bavail);"

echo "== apt check + simulate"
run_quiet "$PREFIX/apt-check.log" apt-get check
run_quiet "$PREFIX/apt-sim.log" apt-get -s install bash
echo "APT_SIM_OK"

echo "ZD_SV_INSTALL_SMOKE_OK"
