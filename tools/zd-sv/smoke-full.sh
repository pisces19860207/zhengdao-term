#!/bin/bash
# 证道终端第一方原型 · zd_sv 完整 Debian rootfs 工具链烟雾测试（在 guest rootfs 内运行）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
set -e

echo "== apt/dpkg"
apt-get --version | head -1
dpkg-query --show bash

echo "== python"
python3 -c "import os,sys,tempfile; p=tempfile.mktemp(dir='/tmp'); open(p,'w').write('PY_IO_OK'); print('PY_OK', sys.version.split()[0], os.path.exists('/etc/debian_version'), open(p).read()); os.unlink(p)"

echo "== node/npm"
node -e "console.log('NODE_OK', process.version, require('fs').existsSync('/etc/debian_version'))"
npm --version

echo "== uv"
uv --version

echo ZD_SV_FULL_ROOTFS_SMOKE_OK
