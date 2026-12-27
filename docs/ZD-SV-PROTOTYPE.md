# zd_sv 原型：进程内系统调用虚拟化（第一方 · 仅验证）

> 状态：2026-12-27 落仓的可执行原型，位于 `tools/zd-sv/`。**不进入 APK、不产出 `jniLibs`、不修改 `libzd_proot.so`、不改生产启动链**；用于验证 `SECCOMP_RET_TRAP + SIGSYS + 进程内 ELF exec` 这条路线。

## 1. 命名与归属

- 项目内名称：**`zd_sv`**（Zhengdao Syscall Virtualizer，证道系统调用虚拟化原型）。
- 产物：`libzd_sv.so`（拦截与路径/ELF 虚拟化库）、`zd_sv_launch`（aarch64 Android/bionic 启动器）。
- 环境变量统一用 `ZD_SV_*` 前缀：`ZD_SV_ROOT`（guest rootfs）、`ZD_SV_BINDS`（逗号分隔的 `host=guest` 绑定）、`LD_PRELOAD` 仅作为原型注入通道。
- 所有源码文件带独立开发声明；许可沿用仓库根 `LICENSE`（第一方专有，保留所有权利），`tools/**` 已在 `LICENSE` 覆盖范围内。

## 2. 路线与边界

与 PTrace/USER_NOTIF 的外部 tracer 路线不同：`zd_sv` 把程序本身放在同一进程内，由 seccomp-BPF 只拦截必须翻译的 syscall，让它在 **SIGSYS 处理器内**完成路径重写或进程内 ELF `execve`，然后直接 `rt_sigreturn` 回到用户态；不再依赖外部 tracer 进程、PTrace 停靠或 user-notif 线程。

当前原型状态：

- 拦截 21 个 syscall：`openat`、`newfstatat`、`readlinkat`、`statx`、`faccessat`、`faccessat2`、`unlinkat`、`mkdirat`、`mknodat`、`fchmodat`、`fchmodat2`、`fchownat`、`utimensat`、`symlinkat`、`renameat`、`renameat2`、`linkat`、`chdir`、`getcwd`、`execve`、`rt_sigaction`；`rt_sigreturn` 始终放行。
- 路径解析支持绝对路径、bind 前缀、逐组件 symlink、`.`/`..`、相对 `chdir` 按 guest cwd 解析并在 rootfs 根处钳制；`getcwd` 按 ABI 返回含 NUL 的长度。
- 进程内 `execve` 支持 ET_DYN + PT_INTERP（含 Debian glibc 的 `/lib/ld-linux-aarch64.so.1` 与 Android `/system/bin/linker64`）；短文件/脚本返回 `ENOEXEC`，由 bash 回退处理 shebang；新映像启动时拦截 `rt_sigaction(SIGSYS, ...)` 保留处理器；剥离 `LD_PRELOAD=` 避免新 linker 重新加载注入库。
- 已知未做/限制：仅 shell 域 + `LD_PRELOAD` 验证，未在证道 App 进程域与 16KB 页环境验证；未支持 shebang/静态/非 PIE 的直接 exec 与 `execveat`；不恢复 guest 自带 `LD_PRELOAD`；旧映像不主动 unmap、未清理其他线程；未做完整 rootfs（apt/Python/Node/uv）与 Rust 化。

## 3. 真机验证记录

设备：PGT-AN10 / Android 17 / arm64-v8a（`AD3J023824001723`），经 `adb shell`（shell UID/域）运行；rootfs 为最小 Debian 13.8 arm64（27 包，约 73 MB，非项目完整 200 MB 环境包）。

- `tools/zd-sv/smoke-debian.sh` 在 guest 内通过，输出 `ZD_SV_DEBIAN_SMOKE_OK` 且无 `getcwd` 警告；覆盖 bash/dash、coreutils、管道、`find`/`grep`/`sed`、文件创建/复制/移动/软链/chmod/touch/truncate/删除、相对 `cd` 与根钳制、mktemp、`find -exec`、`env -i`、脚本直接执行与 `bash /tmp/...`。
- 同源早期原型（落仓更名之前，逻辑一致）在真机 5 轮中位数对比如下，仅作方向参考（非本次重新采样）：

| 场景 | 原型 | 同轮原生 | 倍数 | 旧 `zd_proot`（更早读数） |
|---|---:|---:|---:|---:|
| `open_close` | 8.80 µs/op | 4.15 µs/op | 2.12x | 160.08 µs/op |
| `stat` | 6.07 µs/op | 1.43 µs/op | 4.25x | 101.04 µs/op |
| `readlink` | 4.84 µs/op | 1.20 µs/op | 4.04x | 75.06 µs/op |
| `open_read_close` | 7.83 µs/op | 3.25 µs/op | 2.41x | 173.56 µs/op |
| `walk_2000` | 7.60 µs/op | 3.02 µs/op | 2.52x | 62.84 µs/op |
| `exec_100` | 18.66 ms/进程 | 21.28 ms/进程 | 0.88x | 52.5 ms/进程 |
| `mt_open_4x` | 5.33 µs/op | 3.44 µs/op | 1.55x | 56.03 µs/op |

## 4. 法律与合规说明（重点）

1. **第一方原创、专有许可**：`tools/zd-sv/**` 为本项目独立编写的原型代码，属于 `LICENSE` 覆盖的第一方内容（保留所有权利）。仓库不采用 GPL/MIT/Apache 开源许可；外部贡献须按 `CLA.md`。
2. **Clean-room、无 PRoot 代码或二进制**：原型实现只依据 Linux 内核 UAPI/ABI、ELF 与 seccomp 公开机制独立编写；未复制、未改写、未链接、未分发 PRoot、termux-proot、proot-rs、proot-distro 等任何上游源码或预编译二进制，也不含 `talloc` 等其依赖。仓库 `PROVENANCE.md` 与 `THIRD-PARTY-LICENSES.md` 已记录旧第三方 proot 套件在 P3/P4 移除；本原型不重新引入任何 GPL/LGPL 组件。
3. **技术谱系与商标边界**：`zd_sv` 与 PRoot 同属"系统调用翻译 + 用户态根文件系统视图"思路，但代码实现、拦截机制（进程内 SIGSYS 而非外部 ptrace）和命名均独立。PRoot 是独立项目的名称与商标；本仓产品标识、二进制名、库名、环境变量均不使用 PRoot/Termux 名称、Logo 或暗示隶属/背书。文档中提及 PRoot 仅用于说明技术差异与历史对照（指明性使用）。
4. **思想与表达区分**：接口、系统调用号、文件格式和公开机制本身不构成代码版权；本原型没有使用受版权保护的第三方表达。即使未来立项产品化，也应继续保持独立实现，不把 PRoot 源码拷入或链接；如确需评估任何第三方代码，须先走许可证审查并更新 `PROVENANCE.md`/`THIRD-PARTY-LICENSES.md`。
5. **当前分发边界**：原型只在仓库 `tools/zd-sv/` 与本地测试目录存在；构建脚本输出到 `tools/zd-sv/out/`，不进入 APK、不入 `jniLibs`、不在 `ProotBinaries.PINNED` 或生产 `zd_proot` 中引用。

## 5. 构建与复验

```bash
# 任意平台（需设置 NDK 或 CC，例如 NDK r27.2.12479018）
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash tools/zd-sv/build-proto.sh
# 或将编译产物推到设备临时目录后，在 rootfs 内运行：
#   PATH=... HOME=/root ZD_SV_ROOT=<rootfs> ZD_SV_BINDS=/dev=/dev,/proc=/proc,/sys=/sys \
#   LD_PRELOAD=<out>/libzd_sv.so <out>/zd_sv_launch /bin/bash --noprofile --norc /tmp/smoke-debian.sh
```