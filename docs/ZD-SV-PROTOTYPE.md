# zd_sv 原型：进程内系统调用虚拟化（第一方 · 仅验证）

> 状态：2026-12-27 落仓的可执行原型，位于 `tools/zd-sv/`。**不进入 APK、不产出 `jniLibs`、不修改 `libzd_proot.so`、不改生产启动链**；用于验证 `SECCOMP_RET_TRAP + SIGSYS + 进程内 ELF exec` 这条路线。当前只存在于本地 `proto/zd-sv` 分支原型，未 push。

## 1. 命名与归属

- 项目内名称：**`zd_sv`**（Zhengdao Syscall Virtualizer，证道系统调用虚拟化原型）。
- 产物：`libzd_sv.so`（拦截与路径/ELF 虚拟化库）、`zd_sv_launch`（Android/bionic 启动器）；`smoke16.c` 为 16KB 页验证用的第一方 guest 源文件（非 `zd_sv` 本体，不打包 APK）；`smoke-mt.sh` 为非交互/非 PTY 并发 smoke；`probe/` 为真机 App 域验证探针源码与脚本（仅测试用，APK 二进制不入仓）。
- 环境变量统一用 `ZD_SV_*` 前缀：`ZD_SV_ROOT`（guest rootfs）、`ZD_SV_BINDS`（逗号分隔的 `host=guest` 绑定）、`LD_PRELOAD` 仅作为原型注入通道。
- 所有源码文件带独立开发声明；许可沿用仓库根 `LICENSE`（第一方专有，保留所有权利），`tools/**` 已在 `LICENSE` 覆盖范围内。

## 2. 路线与边界

与 PTrace/USER_NOTIF 的外部 tracer 路线不同：`zd_sv` 把程序本身放在同一进程内，由 seccomp-BPF 只拦截必须翻译的 syscall，让它在 **SIGSYS 处理器内**完成路径重写或进程内 ELF `execve`，然后直接 `rt_sigreturn` 回到用户态；不再依赖外部 tracer 进程、PTrace 停靠或 user-notif 线程。

当前原型状态（`tools/zd-sv/zd_sv.c`）：

- 拦截 22 个路径/信号/exec syscall：`openat`、`newfstatat`、`readlinkat`、`statx`、`faccessat`、`faccessat2`、`unlinkat`、`mkdirat`、`mknodat`、`fchmodat`、`fchmodat2`、`fchownat`、`utimensat`、`symlinkat`、`renameat`、`renameat2`、`linkat`、`chdir`、`getcwd`、`execve`、`rt_sigaction`、`rt_sigprocmask`；`rt_sigreturn` 始终放行，`mprotect` 不拦截。2026-12-27 B 方案新增 `clone3`（返回 `-ENOSYS`）、`vfork`（架构存在时）与条件 legacy `clone`（仅 flags 含 `CLONE_VFORK` 时 trap；线程 clone 与普通 fork 放行）。
- 路径解析支持绝对路径、bind 前缀、逐组件 symlink、`.`/`..`、相对 `chdir` 按 guest cwd 解析并在 rootfs 根处钳制；`getcwd` 按 ABI 返回含 NUL 的长度。rootfs 根路径在安装 seccomp 前用 `realpath` 规范化（例如 `/data/user/0/...` 与 `/data/data/...` 是同一目录），`getcwd` 结果按规范根剥离回 guest 路径；逻辑 guest cwd 取代 fallback，在外层 seccomp 拦截 `getcwd` 时仍能工作。
- 进程内 `execve` 支持 ET_DYN/ET_EXEC（含 Debian glibc 的 `/lib/ld-linux-aarch64.so.1`、`/system/bin/linker64` 与静态 ELF、静态非 PIE ELF）；非 PIE `ET_EXEC` 用 `MAP_FIXED_NOREPLACE` 固定加载地址；`#!` shebang 在进程内递归解析；短文件/无法识别返回 `ENOEXEC`，由 bash 回退处理 shebang；新映像启动时拦截 `rt_sigaction(SIGSYS, ...)` 保留处理器；剥离 `LD_PRELOAD=` 避免新 linker 重新加载注入库。
- ELF 映射：`map_elf_fd` 先将装载段整段映射/拷贝，再按宿主页大小合并各段保护权限，修复 4KB `p_align` ELF 在 16KB 宿主页下相邻段共享页互相覆盖的问题。
- **Android App 域叠加 seccomp**（`untrusted_app` / `untrusted_app_34`，`Seccomp: 2; Seccomp_filters: 1`）：
  - 外来 trap（Android 自带策略触发的 SIGSYS）最终兜底返回 `-ENOSYS`，不再重发未知 syscall；`set_robust_list` 直接返回 0；`rt_sigprocmask` 转发后由 `rt_sigreturn` 恢复 trap 前掩码（guest 不能长期屏蔽驱动翻译的 SIGSYS）。
  - 处理器安装 `SA_NODEFER`：`gate6` 在 SIGSYS 处理器内转发 syscall 时，若外层（Android App）seccomp 再次 trap 该 syscall，会重入处理器而不是因 SIGSYS 被阻塞而杀进程；重入时检测指令指针位于 `zdsv_gate_start..zdsv_gate_end_sym` 内，直接给该次转发返回 `-ENOSYS`。因此在 App 域被外层策略挡住的具体 syscall（实测 x86_64 模拟器上为 `faccessat2`、`fchmodat2`）会优雅失败，guest 可走 glibc fallback。
  - x86_64 分支为验证用测试路径（`ZD_AUDIT_ARCH`/`ZD_ELF_MACHINE`/`ZD_PLATFORM` 与对应汇编 gate/ucontext），与 aarch64 共用同一套翻译语义。
- 已知未做/限制：不恢复 guest 自带 `LD_PRELOAD`；旧映像不主动 unmap、未清理其他线程；未支持 `execveat`；App 域 SELinux 会拒绝 `untrusted_app` 对 `app_data_file` 建硬链（`linkat` 返回 `EACCES`，实测 `ln` 原生同样被拒），不是 `zd_sv` 翻译错误；静态 PIE bionic guest 在该 16KB 模拟器上原生也会 SIGSEGV，不能作为 16KB 验证 guest；`clone3` 新特性/pidfd 不支持，统一返回 `ENOSYS` 让 glibc 回退 legacy clone；`vfork`/`CLONE_VFORK` 已按 B 方案模拟为私有 mm fork + 共享通知页 futex 同步，vfork 子进程在 exec 前再 fork 的极端情形共享通知页可能被孙进程继承，子进程未通知即退出时父进程返回 pid 由调用方 wait，不可执行文件 `execve` 返回 `ENOEXEC` 而非 `EACCES`（B 之前既有）；仍为 C 原型，未 Rust 化、未产出 `jniLibs`、未改生产 `.so`/APK/版本号。

## 3. 验证记录

### 3.1 真机 arm64 4KB：App 进程域 + 完整 Debian rootfs（2026-12-27）

- 设备：PGT-AN10 / Android 17（API 37）/ arm64-v8a（`AD3J023824001723`），`/data/user/0/com.example.zdsvprobe/files/rootfs` 为完整 Debian 13.8 rootfs（约 800 MB 解压；`rootfs_min` 约 73 MB 保留），探针以 App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`、`Seccomp: 2; Seccomp_filters: 1` 启动。
- 最终 `libzd_sv.so`（arm64，24,872 B，SHA-256 `86119993a396b8641013317aed7de4fde2ad76aefad278d766204ef02270ac34`）在 App 域通过全部用例：TRUE、ECHO、BASH_C、BUSYBOX、SMOKE、SMOKE_FULL（apt/dpkg、Python 3.13.5、Node v26.15.1、npm 11.21.3、uv 0.14.0）以及 APT、DPKG、PYTHON、NODE、NPM、PY_SCRIPT、UV，全部 exit 0，输出 `ZD_SV_DEBIAN_SMOKE_OK` 与 `ZD_SV_FULL_ROOTFS_SMOKE_OK`。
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

### 3.2 16KB 页环境：x86_64 Android 16 模拟器 App 域（限定口径）

- 口径：x86_64 Android 16 API 36 AVD `zd16k`（`emulator-5554`），`PAGE_SIZE=16384`，App 域 `u:r:untrusted_app:s0:c213,c256,c512,c768`、`Seccomp: 2; Seccomp_filters: 1`，最小 rootfs 放 16KB-clean 的 bionic 静态 guest。**不等同 arm64 16KB 真机，也不代表标准 Debian 4KB 用户态可在 16KB 运行**。
- 关键定位：x86_64 静态 glibc busybox（4KB 页假设）在 16KB 内核上原生就不可运行——同一 `busybox echo` 原生执行返回 `Segmentation fault`（RC 139），因此它只能作为负对照；标准 Debian amd64 动态 glibc 在 16K 上也会因 ELF load 对齐失败。arm64 16KB AVD 无法在 x86_64 主机启动。
- 验证 guest：`tools/zd-sv/smoke16.c`，以 NDK bionic 静态链接、`-fno-PIE -Wl,-z,max-page-size=16384` 编为非 PIE ET_EXEC（无 PT_INTERP、装载段 `p_align=0x4000`）；`-DSMOKE16_EXEC_TARGET -Wl,--image-base=0x600000` 编为 in-process `execve` 目标 `/bin/exec16`（与 `/bin/smoke16` 的 0x200000 不同基址，避免 `MAP_FIXED_NOREPLACE` 冲突）。注：`-static-pie` 的 bionic guest 在该模拟器上**原生直接运行即 SIGSEGV（RC 139）**，已弃用，不是 `zd_sv` 缺陷。
- 最终 `libzd_sv.so`（x86_64，27,240 B，SHA-256 `d7eca2b1e19dc3e33ffe2494cbca495249ed0c1ebc97d0cf737e061de1e96e0d`）在 App 域通过 `SMOKE16`：openat/write/read、stat/newfstatat、symlinkat/readlinkat、renameat、faccessat、fchmodat、utimensat、statx、chdir/getcwd（含根）、`rt_sigaction`、`rt_sigprocmask`、根钳制，并以进程内 `execve` 进入 `/bin/exec16` 输出 `EXEC16_OK`，整体 exit 0。
- 16KB 验证中发现的正式修复（已写回 `zd_sv.c`）：
  1. `SA_NODEFER` + gate 内嵌套 trap 检测：修复外层 App seccomp 拦截转发 syscall（实测 `faccessat2`、`fchmodat2`）导致嵌套 SIGSYS 不可捕获、进程被 SIGSYS 杀掉（exit 159）的问题；修复后返回 `-ENOSYS` 供 guest 回退。
  2. rootfs 根路径 `realpath` 规范化：修复 `/data/user/0/...` 与宿主 `getcwd()` 返回的 `/data/data/...` 别名不匹配、`getcwd` 泄漏宿主路径的问题。
  3. 逻辑 guest cwd 兜底：外层策略挡住宿主 `getcwd` 时仍按 guest 语义返回，并保持相对 `chdir` 可用。
- 16KB 口径内的正常差异：`linkat` 在 App 域返回 `EACCES` 是 SELinux 拒绝 `untrusted_app` 对 `app_data_file` 建硬链（`run-as` 下原生 `ln` 同样被拒），`faccessat2`/`fchmodat2` 返回 `ENOSYS` 是外层 seccomp 策略拦截后的优雅降级。
- 负对照：同一 rootfs 下 4KB 静态 glibc `/bin/true` 仍 exit 0，`/bin/echo` 仍 exit 159（与原生 139 对应，是其 4K 页假设在 16K 内核崩溃的体现）。

## 4. 法律与合规说明（重点）

1. **第一方原创、专有许可**：`tools/zd-sv/**` 为本项目独立编写的原型代码，属于 `LICENSE` 覆盖的第一方内容（保留所有权利）。仓库不采用 GPL/MIT/Apache 开源许可；外部贡献须按 `CLA.md`。
2. **Clean-room、无 PRoot 代码或二进制**：原型实现只依据 Linux 内核 UAPI/ABI、ELF 与 seccomp 公开机制独立编写；未复制、未改写、未链接、未分发 PRoot、termux-proot、proot-rs、proot-distro 等任何上游源码或预编译二进制，也不含 `talloc` 等其依赖。`smoke16.c` 同为第一方测试 guest，仅链接 Android NDK bionic（系统运行库，不随仓库分发）。仓库 `PROVENANCE.md` 与 `THIRD-PARTY-LICENSES.md` 已记录旧第三方 proot 套件在 P3/P4 移除；本原型不重新引入任何 GPL/LGPL 组件。
3. **技术谱系与商标边界**：`zd_sv` 与 PRoot 同属“系统调用翻译 + 用户态根文件系统视图”思路，但代码实现、拦截机制（进程内 SIGSYS 而非外部 ptrace）和命名均独立。PRoot 是独立项目的名称与商标；本仓产品标识、二进制名、库名、环境变量均不使用 PRoot/Termux 名称、Logo 或暗示隶属/背书。文档中提及 PRoot 仅用于说明技术差异与历史对照（指明性使用）。
4. **思想与表达区分**：接口、系统调用号、文件格式和公开机制本身不构成代码版权；本原型没有使用受版权保护的第三方表达。即使未来立项产品化，也应继续保持独立实现，不把 PRoot 源码拷入或链接；如确需评估任何第三方代码，须先走许可证审查并更新 `PROVENANCE.md`/`THIRD-PARTY-LICENSES.md`。
5. **当前分发边界**：原型只在仓库 `tools/zd-sv/` 与本地测试目录存在；构建脚本输出到 `tools/zd-sv/out/`，不进入 APK、不入 `jniLibs`、不在 `ProotBinaries.PINNED` 或生产 `zd_proot` 中引用。

## 5. 构建与复验

```bash
# 任意平台（需设置 NDK 或 CC，例如 NDK r27.2.12479018）；默认 aarch64，已带 16KB 链接对齐
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash tools/zd-sv/build-proto.sh
# 16KB x86_64 模拟器验证库
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 ANDROID_TARGET=x86_64-linux-android35 bash tools/zd-sv/build-proto.sh out-x86

# 16KB-clean guest（bionic 静态非 PIE；目标程序换不同 image-base）
CC=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/clang
CFLAGS="--target=x86_64-linux-android35 -O2 -fno-stack-protector -fno-builtin -Wl,-z,max-page-size=16384 -static -fno-PIE"
$CC $CFLAGS tools/zd-sv/smoke16.c -o smoke16
$CC $CFLAGS -DSMOKE16_EXEC_TARGET -Wl,--image-base=0x600000 tools/zd-sv/smoke16.c -o exec16

# 推到设备临时目录后，在 rootfs 内运行（App 域由真实 App 进程/探针注入；shell 域仅作人工调试）：
#   PATH=... HOME=/root ZD_SV_ROOT=<rootfs> ZD_SV_BINDS=/dev=/dev,/proc=/proc,/sys=/sys \
#   LD_PRELOAD=<out>/libzd_sv.so <out>/zd_sv_launch /bin/bash --noprofile --norc /tmp/smoke-debian.sh

# App 域一键复验（探针源码/构建/运行脚本均在 tools/zd-sv/probe/；APK 现编不入仓）：
bash tools/zd-sv/probe/build-probe.sh [out-dir]
ANDROID_SERIAL=<serial> bash tools/zd-sv/probe/run-probe.sh [out-dir]
# 并发 smoke（非 PTY/非交互，作为探针 SMOKE_MT 段在 App 域运行）：
#   /bin/bash --noprofile --norc /tmp/zd_sv_smoke_mt.sh
```

### 3.3 第 1 步：可复现真机探针与非 PTY 并发 smoke（2026-12-27）

- 仓库内脚本收口：`tools/zd-sv/probe/`（`AndroidManifest.xml`、`MainActivity.java`、`build-probe.sh`、`run-probe.sh`）与 `tools/zd-sv/smoke-mt.sh`；探针 APK 由脚本现编现签名，不将二进制入仓。
- 复验入口：`ANDROID_SERIAL=<serial> bash tools/zd-sv/probe/run-probe.sh`；脚本从当前 HEAD 构建 `libzd_sv.so` 与探针 APK，安装/更新探针，把库与 smoke 脚本部署到 App 私有目录，触发 `MainActivity` 在 `untrusted_app` 域执行并校验 `files/app_result.txt`。
- 真机结果（PGT-AN10 / Android 17 API37 / arm64 / 4KB，域 `u:r:untrusted_app_34`，最终 arm64 `libzd_sv.so` 24,872 B，SHA-256 `86119993…0ac34`）：`DIAG`、`TRUE`、`ECHO`、`BASH_C`、`BUSYBOX`、`SMOKE`、`SMOKE_FULL`、`SMOKE_MT`、`APT`、`DPKG`、`PYTHON`、`NODE`、`NPM`、`PY_SCRIPT`、`UV` 全部 exit 0；`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
- `smoke-mt.sh`：8 个 shell 并行作业 + 8 线程 Python 并发路径操作（每线程 60 轮 open/stat/read/symlink/readlink/rename/unlink）+ 每线程 12 次 `fork+execv`（共 96 次并发 exec）全部通过，输出 `MT_PY_OK threads=8`。
- 并发 smoke 发现（已在 §3.4 按 B 方案修复）：`os.posix_spawn`/`subprocess.run` 走的 vfork/`CLONE_VM` 路径在 App 域下直接 SIGSYS exit 159；对照实验 `os.fork+os.execv` 正常。
- 范围：PTY 与交互未做（用户明确先不急）；x86_64 16KB 探针分支本次只验证构建通过，未重启模拟器重跑（16KB 结论仍沿用 §3.2，库哈希一致）。

### 3.4 P1 修复：`posix_spawn`/`vfork` 兼容（B 方案，2026-12-27）

- **根因**：Debian 13.8 glibc 2.41 的 `posix_spawn` 优先调用 `clone3`，flags 含 `CLONE_CLEAR_SIGHAND | CLONE_VM | CLONE_VFORK`；内核清掉子进程 SIGSYS 处理器导致首个 trapped syscall 致命，且共享 mm 下子进程致命信号会带走父进程（exit 159）。只让 `clone3` 返回 `ENOSYS` 后，glibc 回退 legacy `clone(CLONE_VM|CLONE_VFORK)` 仍共享 mm 并阻塞父进程；同时 `POSIX_SPAWN_CLOSEFROM 3` 会关闭子进程 fd 表里的 rootfd/bind fd 导致 EBADF。外部查证与 Docker 23.0/containerd 的 `clone3 -> ENOSYS` 兼容做法、VineOS Userland 同类规则、glibc spawni 注释、LWN clone3+seccomp 分析一致。
- **实现**（`tools/zd-sv/zd_sv.c`）：`clone3` 返回 `-ENOSYS`；带 `CLONE_VFORK` 的 legacy `clone` 与 `vfork` 在 trap 内用 gate 调用 `clone(SIGCHLD, 0)` 做私有 mm fork，子进程通过信号帧 SP 改为 guest 传入的 `child_stack`（`child_stack==0` 有保护）并置 x0=0；父子用 `MAP_SHARED|MAP_ANONYMOUS` 通知页 + futex 同步，子进程在进程内 exec 成功后写 1 唤醒，失败写负 errno 唤醒，父进程回收子进程并把错误返回 guest（`FileNotFoundError` 恢复）；vfork 子进程在 exec 前统一重建 rootfd 与全部 bind fd（仅此生命周期启用，正常路径不加 fcntl 开销）；线程 clone 与普通 fork 放行；`set_saved_sp` 同时兼容 aarch64 与 x86_64。
- **真机验证**（PGT-AN10 / Android 17 API37 / arm64 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`，`Seccomp: 2; Seccomp_filters: 1`，最终 arm64 `libzd_sv.so` 25,928 B，SHA-256 `5a01034935dd829274646612657d07fc948e989356b898da05f019718f4834bd`）：
  - `ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 一键 App 域复验通过：`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全 exit 0，输出 `ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
  - `smoke-mt.sh` 新增回归通过：默认 `subprocess.run`（含 `capture_output`）、`Popen(["/bin/sleep","1"])` 创建耗时 `create=0.004s` 且 `wait=1.004s`（父进程不阻塞）、缺失命令抛 `FileNotFoundError`、8 线程 16 次 `subprocess.run`；原有 8 shell 并行、8 线程 60 轮文件操作、96 次 `fork+execv` 仍通过，输出 `MT_SPAWN_OK threads=8`。
  - 另在 `run-as` 域用同源 v3 构建与 `t_b.py`/`t_b2.py` 覆盖 `os.posix_spawn` 空 `file_actions` / `CLOSEFROM 3` / `CLOSE 3`、`subprocess` 默认/`capture_output`/`close_fds=False`、并发 `Popen sleep` + `subprocess.run echo`、stdin/stdout/stderr 管道、非零 exit 7、cwd/env 覆盖、timeout kill，全部通过；最终仓库构建产物随后又在 App 域通过 `run-probe.sh` 全套复验（见上）。
- **x86_64**：最终 `libzd_sv.so` 29,040 B，SHA-256 `514e88b7e7e760f89ef5f563a93ef5640fc729fc469db5ff75653d67094b0fe1`，NDK r27.2 编译通过；未在 x86_64 模拟器/真机复跑本轮 B 用例。
- **残余**：`clone3` 新特性（pidfd 等）不支持；vfork 子进程 exec 前再 fork 的共享通知页继承边界；子进程未通知直接退出时父进程返回 pid；不可执行文件返回 `ENOEXEC` 而非 `EACCES`（既有差异）；PTY/交互/性能/生产接入仍未做。

### 残余风险

- 16KB 上 4KB `p_align` 的 ELF 经整段映射后，相邻段合并出的宿主页可能同时出现 R/W/X 并集（原型已修复覆盖问题，但未消除权限并集）。
- x86_64 分支仅用于 16KB 模拟器验证；未在 arm64 16KB 真机与完整 Debian rootfs 上跑 16KB 场景。
- 旧映像不主动 munmap、未清理其他线程、不支持 `execveat`、不持久化 guest 的信号掩码状态（原型边界）。
- App 域对外层 seccomp 拦截的 syscall 只能优雅返回 `-ENOSYS`（不保证与原生 Android 行为逐位一致）；SELinux 拒绝的硬链等操作按内核返回错误透传。
- `clone3` 新特性/pidfd 不支持，统一返回 `ENOSYS` 触发 glibc 回退；`vfork` 子进程在 exec 前再 fork 的共享通知页继承、未通知即退出等极端路径未做额外加固；不可执行文件 `execve` 返回 `ENOEXEC` 而非 `EACCES`。