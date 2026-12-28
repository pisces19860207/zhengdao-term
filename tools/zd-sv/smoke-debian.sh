#!/bin/bash
# 证道终端第一方原型 · zd_sv Debian glibc 烟雾测试（在 guest rootfs 内运行）
# 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
set -e

echo "== identity"
cat /etc/debian_version
uname -m
id
date -u +%Y

echo "== coreutils"
stat -c "%n %s %F" /bin/bash
readlink -f /bin/bash
/bin/sh -c 'echo DASH_OK; /usr/bin/ls / | /usr/bin/wc -l'
find /etc -maxdepth 1 -name debian_version
grep -q '^13' /etc/debian_version && echo GREP_OK
sed -n '1p' /etc/debian_version
printf 'b\na\nc\n' | sort | tr '\n' ','; echo
sha256sum /etc/debian_version | cut -c1-16

echo "== fs ops"
rm -rf /tmp/zd_sv_ops /tmp/zd_sv_rel.txt /tmp/zd_sv_t.sh
mkdir -p /tmp/zd_sv_ops/d1/d2
echo alpha > /tmp/zd_sv_ops/d1/a
cp /tmp/zd_sv_ops/d1/a /tmp/zd_sv_ops/d1/b
mv /tmp/zd_sv_ops/d1/b /tmp/zd_sv_ops/d1/c
ln -s c /tmp/zd_sv_ops/d1/l
readlink /tmp/zd_sv_ops/d1/l
cat /tmp/zd_sv_ops/d1/l
chmod 600 /tmp/zd_sv_ops/d1/c
stat -c "%a %s" /tmp/zd_sv_ops/d1/c
touch -d @1700000000 /tmp/zd_sv_ops/d1/c
stat -c "%Y" /tmp/zd_sv_ops/d1/c
truncate -s 3 /tmp/zd_sv_ops/d1/c
wc -c < /tmp/zd_sv_ops/d1/c
rm /tmp/zd_sv_ops/d1/l /tmp/zd_sv_ops/d1/a /tmp/zd_sv_ops/d1/c
rmdir /tmp/zd_sv_ops/d1/d2 /tmp/zd_sv_ops/d1

echo "== relative + root clamp"
cd /tmp
echo REL_OK > zd_sv_rel.txt
cat zd_sv_rel.txt
cd /
cd ..
pwd
cd /etc
cd ..
pwd
rm -f /tmp/zd_sv_rel.txt

echo "== script + env"
printf '#!/bin/bash\necho SCRIPT_OK\n' > /tmp/zd_sv_t.sh
chmod +x /tmp/zd_sv_t.sh
bash /tmp/zd_sv_t.sh
/tmp/zd_sv_t.sh
/usr/bin/env -i PATH=/usr/bin:/bin FOO=bar /usr/bin/env
rm -f /tmp/zd_sv_t.sh

echo "== mktemp + find exec"
f=$(mktemp /tmp/zd_svXXXXXX)
echo hi > "$f"
cat "$f"
rm "$f"
find /etc -maxdepth 1 -name debian_version -exec cat {} \;

echo ZD_SV_DEBIAN_SMOKE_OK
