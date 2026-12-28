# zd_sv 原型后续路线（2026-12-27 定稿）

> 范围：仅本地 `proto/zd-sv` 分支上的 `zd_sv` 原型（`tools/zd-sv/`）。不改 `main`、不改 `v0.2.7` 及后续提交、不 push、不改生产 `.so`/APK/版本号、不替换现网 `zd_proot`。第一方 clean-room 边界与 `docs/ZD-SV-PROTOTYPE.md` §4 一致。
>
> 执行状态：第 1 步已完成（2026-12-27）；第 1 步发现的 P1 `posix_spawn`/`vfork` 兼容问题已按 B 方案修复并通过真机 App 域探针（2026-12-27，见 §3 第 1 步补充）；第 2 步“1+3”范围（execve 收尾 + execveat + 多线程 exec + 畸形 ELF 确定性回归）已于 2026-12-27 完成并通过真机 App 域探针；第 2 步 2A/2B（openat2/statfs/inotify/AF_UNIX、启动 cwd 锚定、SELinux 硬链复制兜底与离线安装回归）已于 2026-12-27 完成并通过真机 App 域探针；第 2 步 2C-1（相对路径/ dirfd 越根钳制、`fchdir` trap、对应路径边界 smoke 与确定性 fuzz）已于 2026-12-27 完成并通过真机 App 域探针；第 2 步 2C-2（guest 匿名映射跨 exec 回收、映射/VmSize 稳定性回归）已于 2026-12-27 完成并通过真机 App 域探针；第 2 步 2C 收尾（覆盖率驱动路径逃逸 fuzz、漏 trap 加固）已于 2026-12-27 完成并通过真机 App 域探针；第 2 步 `/proc`/`/sys` 暴露面实测评估与只读收敛（2C-3，白名单隐藏、写拒绝、`smoke-policy.sh` 50 项断言）已于 2026-12-27 完成并通过真机 App 域探针；第 3 步性能基线（`ZD_SV_STATS=1` 可开关统计、App 域原生对照 7 场景 5 轮中位数、`bench-zd-sv.sh`/`bench_summary.py` 固化脚本）已于 2026-12-28 完成并重新通过全量探针（非阻断趋势，不设阈值，旧代码基线）；冻结候选 `c0cf8e6` 经用户只读 review 打回后的实际修复与新增回归已于 2026-12-28 完成并提交为 `85c6e4b`（见“第 2 步 review 修复”）；随后对 `85c6e4b` 的第三轮 review 修复（每线程 sigmask 内核真源、`sa_mask` 去 SIGSYS、AF_UNIX bound socket 保留 fd 生命周期、坏指针 `EFAULT` 安全拷贝与 P2 收口）也已于 2026-12-28 完成、真机 App 域全量探针通过并本地提交为 `ec12e73`（`PATH_OK=68`、`EXEC_OK=35`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`，见“第 2 步第三轮 review 修复”）；第四轮 review 修复（临时信号掩码不再挡 SIGSYS、AF_UNIX 稳定宿主路径地址身份与无上限表、并发 exec 串行化与共享缓冲锁内生命周期、sendmmsg 截断/翻译、P2 语义收口）已于 2026-12-28 完成、真机 App 域全量探针通过（`ZD_SV_REVIEW4_REGRESS_OK` 仅代表该测试集 20 项通过，不代表全部覆盖）并本地提交为 `10368e8`；随后第五轮收口复审在 `10368e8` 基线修复 P1-A/B/C 与 P2-4..11（exec 锁/kill_owner、`rt_sigreturn` fail-closed、`io_pgetevents` 临时 sigset、长 `sun_path`、addrlen 截断、字面 `(deleted)`、exec 后保留 `SIG_IGN`、`sendmmsg` 部分发送/错误顺序、argv/envp `E2BIG`、T19 `/dev/shm` 与 Python `PY_MP`、文档纠偏），但**第六轮限定复审结论仍为不通**（P1-B、P2-6/P2-7 等闭环；P1-C 的 App 域阻塞测试为空测／未验证——外层 seccomp 使 `io_pgetevents` 恒 `ENOSYS`，只证明 trap 入口与坏 usig `EFAULT`，阻塞清位路径按静态核对；P2-4 的通用 `sun_path` 公式只写 rootfs 直系、P2-10 `/dev/shm` 生产前置与 tie-break 未收；另发现 P1-1 同线程信号 handler 重入 exec 锁/共享参数缓冲与 P2-C..J）。第七轮已在 `b41a628` 基础上由 `63e463b` 修复并收口 P1-1、纠正 P1-C 验收口径并补 P2-4/10/5/C/F/G/H/I/B/J（`63e463b` 全量 App 域探针通过、`ZD_SV_REVIEW6_REGRESS_OK`、`ALL_EXIT_OK=1`，旧库 `b41a628` 同套 review6 3 case 红：P1-1、P1-C 优先级、P2-F）；**第七轮最终短复核=可过；`zd_sv` 原型契约冻结在代码 `0b849c0` + 文档 `baf7041`**（本地冻结标记 `accept/20261228/zd-sv-prototype`，不 push；6 项 P2 已由 `0b849c0`/`baf7041` 收尾）；**不进入 APK/`jniLibs`、不替换 proot、不是安全沙箱、现代工具链未通过**，当前本地 `proto/zd-sv` 提交、不 push。后续顺序（2026-12-28 当前状态）：冻结版完整 App 域探针已通过（新 canonical `%TEMP%\zd_r8_probe_frozen\app_result.txt` 13,491 B / `751f70ff…ee11e`），正式性能基线已完成（见 `docs/ZD-SV-PERF-BASELINE-2026-12-28.md`；旧 §6.58 仅作旧代码参考）；**旧后端同域对照已完成并核验**（benchmark-only 分支 `bench/zd-sv-appdomain-oldbackend` 的 `dbd753b`，基于 `f6dae44`；三后端同 App 域、同包、同 UID 10161、同 rootfs、同夹具、同协议，`zd_proot` 5/5 次实测 `untrusted_app_34`＋`Seccomp:2; Seccomp_filters:2`，非 `runas_app`/`Seccomp:0`；同域公平比值 `zd_sv/native` 2.14x–4.79x（`exec_100` 3.19x）、`zd_proot/native` 11.43x–64.12x（`exec_100` 28.75x）、`zd_sv/zd_proot` 0.05x–0.21x（旧后端/zd_sv 4.70x–19.70x）；`f6dae44` 的 run-as/`Seccomp:0` 旧后端列仅历史参考，不能把当时“10–37 倍”当同域公平结论，也不得把上一份 native/zd_sv 数字与本轮旧后端数字拼接算倍数；旧后端用基准 tracer 参数、非完整生产 launcher；只测不改，未做热路径优化/参数调整/回归阈值；报告见 `docs/ZD-SV-APP-DOMAIN-OLD-BACKEND-2026-12-28.md`）→ **下一步：旧后端同域对照已完成，等待决定是否进入热路径优化**（含 `RESOLVE_CACHED` 加速、降低安全拷贝开销）→ 契约固化前收口语义/安全边界待做 → 契约固化 → vPTY/交互替换 → Rust 化/生产接入；第 2 步其余按需项、第 4 步 16KB 与第 5 步未启动。

## 0. 原则与用户口径

- 路线按“先把地基验扎实，再扩能力，再谈性能/接入”推进；每一步单独提交、可回退、有验收口径。
- **PTY 先不急**（2026-12-27 用户明确）。
- **交互也先不急**（2026-12-27 用户明确）。
- 不引入第三方代码/依赖；新测试夹具仍放 `tools/zd-sv/`，第一方许可与 `PROVENANCE.md` 同步。
- 任何“通过”必须能由仓库内脚本复现；不再依赖临时目录里的探针 APK 或手工命令。

## 1. 已验证事实（`0469a7c`，可作为基线）

- 真机 arm64 4KB（PGT-AN10 / Android 17 API37）App 域 `untrusted_app_34` + 完整 Debian 13.8 rootfs：apt/dpkg/Python/Node/uv 全通过（`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`），最终 arm64 `libzd_sv.so` 24,872 B，SHA-256 `86119993…0ac34`。
- 16KB 页口径：x86_64 Android 16 API36 模拟器 App 域 + bionic 静态非 PIE guest `smoke16`/`exec16` 通过（`EXEC16_OK`）；**不是** arm64 16KB 真机，也不代表 4KB Debian 能在 16KB 运行。
- 已修 App 域/16KB 问题：`SA_NODEFER` + gate 内嵌套 trap 返回 `-ENOSYS`；根路径 `realpath` 规范化；逻辑 guest cwd 兜底。

## 2. 剩余问题清单（按优先级）

### P0 · 验证可复现性
- 旧探针 APK 只存在于临时目录（已清理），仓库里没有探针源码/构建脚本/运行脚本，真机 App 域复验无法一键复现。
- 缺少非 PTY 的多线程/并发 `exec` 压力 smoke（线程内同时触发路径翻译 + 多线程并发 fork/exec 子进程）。

### P1 · 能力与安全边界
- **（2026-12-27 已按 B 方案修复，真机通过）`posix_spawn`/`vfork`/`CLONE_VM` 子进程路径兼容**：根因是 Debian 13.8 glibc 2.41 `posix_spawn` 优先 `clone3`（带 `CLONE_CLEAR_SIGHAND | CLONE_VM | CLONE_VFORK`），内核清掉子进程 SIGSYS 处理器且共享 mm 下子进程致命信号会带走父进程。修复：`clone3` 返回 `-ENOSYS` 让 glibc 回退 legacy clone；带 `CLONE_VFORK` 的 legacy `clone` 与 `vfork` 在 trap 内模拟为私有 mm 的 fork（不共享 mm、不挂起父进程地址空间）；子进程通过 `MAP_SHARED` 匿名页 + futex 在 exec 成功/失败时通知父进程，把 exec 失败 errno 回传（缺失命令抛 `FileNotFoundError`）；vfork 子进程在 exec/退出前重建被 `POSIX_SPAWN_CLOSEFROM` 关闭的 rootfd 与 bind fd；线程 clone 与普通 fork 直接放行。真机验证：App 域 `untrusted_app_34` 下 `run-probe.sh` 全套 smoke 通过（含默认 `subprocess.run`、`Popen(["/bin/sleep","1"])` 不阻塞父进程、缺失命令 `FileNotFoundError`、8 线程 16 次 `subprocess.run`、原有 96 次 `fork+execv`），输出 `MT_SPAWN_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_APP_DOMAIN_PROBE_OK`。**残余限制**：`clone3` 新特性（pidfd 等）不支持，一律 `ENOSYS` 回退；vfork 子进程在 exec 前再 fork 的极端情形共享通知页可能被继承；子进程未通知即退出时已由 §3.13 修复为父进程 `wait4` 回收并返回错误；不可执行文件 `execve` 返回 `ENOEXEC` 而非 `EACCES`（B 之前既有，未在本轮改）；x86_64 自 §3.13 起只编译、设置 root 即 fail-closed 退出。
- trap 列表当前 70 项（aarch64 含 `vfork`，§3.14 新增 `getdents64`，§3.15 补 `rt_sigreturn`/`recvmmsg` 与 6 个临时 sigmask 入口，§3.16 补 `io_pgetevents`；`openat2`、`statfs`、`inotify_add_watch`、`bind`、`connect`、`getsockname`、`getpeername`、`fchdir` 已加入；2C 收尾补 `truncate`、8 个 xattr、`sendto`/`sendmsg`/`sendmmsg` 路径翻译，以及 `open_tree`/`io_uring_setup` 返回 `-ENOSYS`；2C 残余再补 `recvfrom`/`recvmsg`/`accept`/`accept4` peer 地址回写；§3.13 review 修复再补 `close`/`close_range`/`dup`/`dup3`/`fcntl`/`exit`/`exit_group`/`timer_create`/`timer_delete`，§3.14 再补 `getdents64`）；相对路径/dirfd 相对/AF_UNIX 相对路径已统一按 guest cwd/dirfd 解析并钳制在 rootfs/bind 内，dirfd 越界返回 `-EXDEV`，`fchdir` 校验并同步 guest cwd；`openat2` 已支持 `NO_XDEV`/`NO_MAGICLINKS`/`BENEATH`/`IN_ROOT`/`CACHED`（`NO_XDEV` 已检出解析途中跨挂载；`BENEATH`/`IN_ROOT` 仅 rootfs 树，`CACHED` 恒 `-EAGAIN`）；残余：挂载类未覆盖、dirfd 通过 `/proc/self/fd` 反查在目录 rename/unlink 后可能失真或失败收敛；`io_uring_enter` 的 `sig`/`sigsz` 因 `io_uring_setup` 固定 `-ENOSYS` 未纳入 trap（复查/不可达）。
- （2026-12-27 已完成 2C-3 收敛）`/proc` 已做自身/少量静态文件白名单、隐藏 `/proc` 根与其他 pid 并拦截写操作与目录变更；`/sys` 仅放 `/sys/devices/system/cpu/{online,present,possible}`；`/proc/self/exe`、`/proc/self/mounts` 等已隐藏。残余：`/proc/self/maps` 与 guest `/proc/self/fd/*` 仍共享宿主 procfs 视图（§3.13 已拒绝 `cmdline`/`environ`/`cwd`/`auxv`/`fdinfo`，§3.14 过滤 `/proc/self/fd` 中 >=900 的内部 fd 目录项），`/proc/self/attr/current` 显示 App 域，无合成 procfs/pid namespace；详见 §6.57、§6.60、§6.61。
- **进程内威胁模型边界（§3.13 明确）**：`SECCOMP_RET_TRAP + SIGSYS` 与 guest 共享地址空间，seccomp 只按 IP 区间放行且不拦截 `mprotect`/`mmap`/`munmap`，因此本原型只防误操作/非恶意 guest 越界，不作为恶意 guest 安全隔离边界；恶意 guest 需独立进程/地址空间。
- （2026-12-27 已处理）SELinux 拒绝 `untrusted_app` 对 App 私有目录建硬链（`linkat` 返回 `EACCES`）时，`zd_sv` 回退复制普通文件/重建符号链接；dpkg 本地安装、硬链条目 .deb 解包、npm 离线安装、uv 离线 venv 与 apt 模拟通过。残余：复制语义不保留 inode/link count/xattrs/时间戳，特殊文件返回 `EPERM`，`AT_EMPTY_PATH`/`EXDEV` 不兜底。
- （2026-12-27 已完成主体，残余见 §6.52）`execve` 旧映像 unmap、guest 旧文件映射清理、旧栈 trampoline 释放、多线程 exec 线程清理与 `execveat` 已实现；`ET_DYN` 映像与栈带双侧 guard page 防 VMA 合并导致 `mprotect(PROT_EXEC)` 间歇 `EACCES`。2C-2 已补 guest 匿名映射跨 exec 回收（无名/`[anon:*]` 与 `brk` 收缩，见 §6.55），2C 残余再扩到 memfd/`/dev/zero`/rootfs 与 bind 文件型映射（见 §6.59）；当前线程栈/TLS 保护使上一代 TLS / 非主线程栈延迟一轮回收；`ET_EXEC` 旧映像 unmap 后建图失败走 `exit_group(127)` 并已向父进程回传负 errno；exec 已关闭 `FD_CLOEXEC` fd、重置已捕获信号为 `SIG_DFL`（保留忽略）、禁用 altstack、删除 POSIX 定时器并持久化 guest 信号掩码（§3.13）；不恢复 guest 自带 `LD_PRELOAD`；`AT_EMPTY_PATH` 对 unlinked fd 不保证；`/proc/self/task` 异常时线程清理返回错误而不继续；`AT_RANDOM` 每次 exec 复用、不可执行文件不检查 execute 位、`set_robust_list` 返回 0。
- `mprotect` 不拦截；4KB `p_align` ELF 在 16KB 宿主页上可能产生 RWX 权限并集页。
- 畸形 ELF 已有 19 项确定性拒绝回归（`smoke-exec.sh`）；2C-1 新增 `smoke-paths.sh` 34 项相对路径越根/长路径/符号链接环/无效 dirfd 回归；2C-2 在 `smoke-exec.sh` 增加 Python 自 exec 链真匿名 mmap 压力与 `total_maps`/`anon_maps`/`vmsize_kb` 稳定性断言及 PIE bash 链 maps 稳定性断言；2C 收尾新增 `smoke-pathfuzz.sh`（固定种子/420 轮、214 项逃逸断言、580 个覆盖单元、165 个 novelty 单元），补齐 `truncate`/xattr/`sendto`/`sendmsg`/`sendmmsg` 翻译与 `open_tree`/`io_uring_setup` `ENOSYS` 拦截；2C-3 策略收紧后 `/proc`、`/sys` 根 dirfd 被拒，pathfuzz 自动跳这两类基址；2C 残余补齐后 `smoke-paths.sh` 增至 54 项 `PATH_OK`；§3.13 review 修复再 +9 项至 63 项 `PATH_OK`，`smoke-exec.sh` +5 项 `EXEC_OK`（共 34 项）；第三轮 review 修复再 +5 项至 68 项 `PATH_OK`、`EXEC_OK=35`，C 级 `smoke-signals.c`/`smoke-userptr.c` 回归输出 `ZD_SV_SIG_REGRESS_OK`/`ZD_SV_USERPTR_REGRESS_OK`；第四轮 review 新增 `smoke-review4.c` 20 项 C 级回归（`ZD_SV_REVIEW4_REGRESS_OK`，旧库 18/20 FAIL；当轮 20 项全过仅代表该测试集，不代表第四轮全部覆盖），不改变 `PATH_OK=68`/`EXEC_OK=35`；第五轮新增 `smoke-review5.c` 12 项 C 级回归（`ZD_SV_REVIEW5_REGRESS_OK`；P1-C 阻塞项在第七轮纠正为空测/未验证，其余见 §3.16），并增 `PY_MP`；第七轮新增 `smoke-review6.c` 7 项（`ZD_SV_REVIEW6_REGRESS_OK`，旧库 `b41a628` 3 case 红）；现读数 948 cases / 240 corpus / 501 cells / 142 novel / 209 escape checks、`POLICY_CHECKS=50`，其余逃逸断言全通过；长 `sun_path` 上限改为 bind 动态公式 `107 − H_bind + G_bind`（rootfs 直系本机 62，`/dev/shm` bind 本机 59），不宣称支持更长路径。

### P2 · 性能与回归门禁
- 早期基准（非当前代码）文件类 syscall 约 1.5x–4.25x 原生、`exec_100` 约 0.88x；方差大，不是回归门禁。
- 缺 syscall 级计数/热点剖析，缺固化基准与回归阈值。

### P3 · 16KB 真机与 16KB rootfs
- 无 arm64 16KB 真机验证；无 16KB 兼容 Debian rootfs 评估（标准 4KB glibc 用户在 16KB 内核本身不可运行）。

### P4 · 工程化与生产接入
- 仍是 C 原型，未 Rust 化、未进 `jniLibs`/APK/版本号。
- 生产注入/启动方式未定：当前靠 `LD_PRELOAD` 原型通道 + APK nativeLibraryDir 可执行 launcher；App 域不能直接 `exec` 私有目录文件（W^X）。
- 未接 PTY、交互、会话宿主、rootfs 绑定、DNS、环境初始化（按用户口径后置）。
- 未纳入 CI/门禁。

## 3. 分步路线

### 第 1 步（已完成，2026-12-27）：可复现真机验证 + 非交互/非 PTY 并发 smoke
- 把探针 APK 源码（`tools/zd-sv/probe/src/.../MainActivity.java`、`AndroidManifest.xml`）、构建脚本 `build-probe.sh`、真机运行脚本 `run-probe.sh` 收进仓库；APK 二进制不入仓。
- 新增 `tools/zd-sv/smoke-mt.sh`：多线程并发文件操作（open/stat/read/rename/unlink/symlink/readlink）+ 多线程并发 `fork/execv` 子进程（每个线程 12 次，共 96 次），校验退出码，输出 `ZD_SV_MT_SMOKE_OK`。
- 探针在 App 域内执行：环境信息（ABI/UID/域/Seccomp/PAGE_SIZE）、基础命令、完整 Debian smoke、`smoke-full.sh`、`smoke-mt.sh`、apt/dpkg/Python/Node/npm/uv 逐项 exit 0；x86_64 rootfs 存在 `smoke16` 时跑 `SMOKE16`/`TARGET16`。
- **验收记录**：`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 一键构建并执行通过；设备 PGT-AN10 / Android 17 API37 / arm64 4KB，App 域 `untrusted_app_34`，`libzd_sv.so` SHA-256 `86119993…0ac34`（与 `0469a7c` 基线一致）；`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全部 exit 0，`ALL_EXIT_OK=1`，输出 `ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK` 与 `ZD_SV_APP_DOMAIN_PROBE_OK`。
- **本轮发现（已在第 1 步补充修复）**：`posix_spawn`/`subprocess.run` 在 App 域下 SIGSYS 159 失败；`smoke-mt.sh` 当时暂用 `fork+execv`，后续已按 B 方案修复并补回归用例。
- 明确不做：PTY、交互、syscall 扩展、性能优化、Rust 化、生产接入。

### 第 1 步补充（2026-12-27）：P1 `posix_spawn`/`vfork` 兼容按 B 方案修复
- 路线选择依据：联网查证（Docker 23.0 / containerd 默认 seccomp 的 `clone3 -> ENOSYS` 回退、VineOS Userland 同类规则、glibc spawni 对 `CLONE_VFORK` 的说明、LWN clone3+seccomp 两条路分析）确认应 fork 化 `posix_spawn` 子进程并回传 exec 错误，不是简单跳过 `clone3`。
- 实现：`tools/zd-sv/zd_sv.c` 新增 `clone3 -> ENOSYS`、legacy `clone(CLONE_VFORK)`/`vfork` 私有 mm fork 模拟、`MAP_SHARED|MAP_ANONYMOUS` 通知页 + futex 同步、rootfd/bind fd 重建、aarch64/x86_64 栈指针兼容；`tools/zd-sv/smoke-mt.sh` 新增默认 `subprocess`（含 `capture_output`）、`Popen` 非阻塞、缺失命令 `FileNotFoundError` 回归，保留 96 次 `fork+execv`。
- 验收：最终 arm64 `libzd_sv.so` 25,928 B（SHA-256 `5a010349…834bd`）在 PGT-AN10 / Android 17 API37 / arm64 4KB / App 域 `untrusted_app_34` 通过 `run-probe.sh` 一键复验：`MT_SPAWN_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_APP_DOMAIN_PROBE_OK`，`ALL_EXIT_OK=1`；x86_64 `libzd_sv.so` 29,040 B（SHA-256 `514e88b7…b0fe1`）仅编译通过，未在 x86_64 模拟器复跑。
- 残余：`clone3` 新特性/pidfd 不支持（返回 `ENOSYS`）；vfork 子进程 exec 前再 fork 的共享通知页继承边界；不可执行文件返回 `ENOEXEC` 而非 `EACCES`（既有）；App 域探针已跑，但 PTY/交互/性能/生产接入仍未做。

### 第 2 步（2A/2B/2C-1/2C-2/路径逃逸 fuzz/2C-3/2C 残余补齐 已完成，2026-12-28）：能力与安全边界
- **已完成（“1+3”范围）**：
  - `execve` 收尾：旧 argv/envp/guest_path 在 unmap 前快照；旧 guest 主映像/解释器与旧文件映射清理；`ET_DYN` 与栈双侧 guard page；`ET_DYN` 先映射、旧映像后 unmap；`ET_EXEC` 固定地址映射；多线程 exec 终止其他线程；旧栈经 trampoline 延迟 munmap。另修复 `vfork` 模拟子进程早期错误路径未通知父进程、父进程 `waitid` 判断错误导致 `subprocess` 在缺失命令时挂起的问题。
  - `execveat`：绝对路径、`AT_FDCWD` 相对、dirfd 相对、`AT_EMPTY_PATH`（普通 fd / `O_PATH` fd）、symlink follow 与 `AT_SYMLINK_NOFOLLOW`、缺失路径/坏 fd 错误码。
  - 畸形 ELF 确定性回归：新增 `tools/zd-sv/smoke-exec.sh`（19 个畸形 ELF 用例 + execveat/execve 矩阵 + ET_EXEC/PIE 自 exec 压力 + 多线程 exec 清理），并接入 App 域探针 `SMOKE_EXEC`；真机 App 域通过。
- **已完成（2A/2B）**：
  - 真实安装采样定位：`statfs`/`df` 误报宿主 `/`，`openat2` 可命中宿主绝对路径，`inotify_add_watch` 与 AF_UNIX 绝对路径落到宿主 `/tmp`，`linkat` 被 SELinux 拒导致 dpkg 备份失败。
  - 新增 trap：`openat2`、`statfs`、`inotify_add_watch`、`bind`、`connect`、`getsockname`、`getpeername`；绝对路径按 rootfs/bind 解析，`getsockname`/`getpeername` 回写 guest 路径；启动 cwd 用 `fchdir(g_rootfd)` 锚定 rootfs。
  - `openat2` 支持绝对路径、`..` 归一化、`O_NOFOLLOW`、`RESOLVE_NO_SYMLINKS`（`ELOOP`）、绝对路径 `RESOLVE_BENEATH`（`EXDEV`）；`inotify_add_watch` 遵循 `IN_DONT_FOLLOW`；AF_UNIX 支持绝对/相对 pathname。
  - `linkat` 在 `EACCES`/`EPERM` 时复制普通文件/重建符号链接（mode 保持、`EEXIST` 保持）；dpkg 本地安装/硬链解包、npm 离线安装、uv 离线 venv、Python/Node statfs、apt 模拟通过。
  - 新增 `tools/zd-sv/smoke-gaps.sh`（16 项断言）与 `tools/zd-sv/smoke-install.sh`（离线安装场景），接入 `SMOKE_GAPS`/`SMOKE_INSTALL`；真机 App 域通过。
  - `/proc`、`/sys` 暴露面已登记为文档化边界（未做隔离收敛）。
- **已完成（2C-1）**：
  - 所有带路径 trap syscall 的相对路径统一按 guest cwd/dirfd 解析，走 `resolve_abs_ex` 逐组件 symlink 解析并把 `..` 钳制在 rootfs/bind 根；`fchdir` 加入 trap 并校验/同步 guest cwd；`getcwd`/dirfd 路径反查共用根/bind 映射，宿主 cwd 越界时回退逻辑 guest cwd。
  - 新增 `tools/zd-sv/smoke-paths.sh`（34 项 `PATH_OK`）：AT_FDCWD/dirfd 多级 `..`、写/建目录/rename/symlink/link/chmod/unlink、`chdir`/`fchdir`、symlink+`..`、相对 `statfs`/`inotify`/AF_UNIX/`openat2`、长路径、符号链接环、无效 dirfd；接入 `SMOKE_PATHS`；真机 App 域通过。
  - 残余：相对 `openat2` `RESOLVE_BENEATH` 仅按 rootfs/bind 边界；dirfd 反查在 rename/unlink 后可能失真/失败收敛；相对 AF_UNIX `getsockname` 返回绝对 guest 路径。
- **已完成（2C-2）**：
  - 宿主 `/proc/self/maps` 基线快照（上限 512 项，`zdsv_init` 与首次真正 exec 前刷新）+ `g_base_brk`；旧映像清理后以 keep-set 保护新 main/interp、新栈、旧主栈、通知页、当前调用线程栈/TLS，回收不属于基线与 keep-set 的无名/`[anon:*]` 映射并收缩 guest `brk`；基线缺失/溢出时 fail-closed 不回收。
  - 修复首次真机全量探针中 `SMOKE_MT`（worker 线程栈被误 unmap 导致子进程 SIGSEGV）与 `SMOKE_INSTALL`（主线程 TLS 被误 unmap 导致 `uv` 无法探测 glibc/musl）；`smoke-exec.sh` 增加 4×1MiB 匿名 mmap 压力与 maps/VmSize spread 断言、bash 自 exec maps 稳定性断言；真机 App 域全量通过（`total_maps 174~175`、`anon_maps 90~91`、`rootfs_maps=0`、`vmsize_kb` spread=92KB、`BASH_CHAIN maps=153` spread=1、`ALL_EXIT_OK=1`）。
  - 残余：仅回收无名/`[anon:*]`，`/dev/zero (deleted)`/memfd/bind 文件型映射不回收；当前线程栈/TLS 保护使上一代 TLS/非主线程栈延迟一轮回收；未写 syscall 计数；详见 §6.55。
- **已完成（2C 路径逃逸 fuzz，2026-12-27）**：
  - 基线探测在真机 App 域确认漏 trap/绕过面：`truncate` 可截断 rootfs 外哨兵；xattr 路径族可读写宿主哨兵 xattr；AF_UNIX `sendto`/`sendmsg`/`sendmmsg` 目标地址落到宿主路径；`open_tree` 返回任意外部路径 O_PATH fd；`io_uring_setup` 返回 fd 构成路径翻译绕过。
  - `zd_sv.c` 新增 trap 33→47：`truncate`、8 个 xattr、`sendto`/`sendmsg`/`sendmmsg` 路径翻译；`open_tree`/`io_uring_setup` 统一返回 `-ENOSYS`。
  - 新增 `tools/zd-sv/smoke-pathfuzz.sh`：固定种子 `1515803734`、420 轮覆盖引导变异、214 项逃逸/绕过断言、宿主 `files/zd_sv_escape_guard` 哨兵未篡改检查；真机 App 域输出 `PATHFUZZ_COV_CELLS=580`、`PATHFUZZ_COV_NOVEL=165`、`ZD_SV_PATHFUZZ_SMOKE_OK`，全量探针 `ALL_EXIT_OK=1`。详见 §6.56。
  - 残余：`recvfrom`/`recvmsg`/`accept` peer sockaddr 未回写；`sendmmsg` 需翻译时逐条转 `sendmsg` 的批处理差异；`open_tree`/`io_uring_setup` 统一 `ENOSYS` 未测依赖它们的工具；覆盖 fuzz 为特征空间覆盖非编译器代码覆盖率。
- **已完成（2C-3 `/proc`/`/sys` 暴露面收敛，2026-12-27）**：
  - 基线实测确认：`/proc` 可枚举 959 项宿主进程，`/proc/self/mounts` 泄漏宿主挂载表，`/proc/self/maps`/`exe`/`cwd` 泄漏宿主 launcher/rootfs 路径，runas 域 `/proc/self/comm`、`oom_score_adj` 可写；`/sys` 仅少量 CPU 文件可读。
  - `zd_sv.c`：`resolve_abs_ex` 跟踪 bind 类型与最终宿主路径；`/proc` 白名单（self/thread-self/自身 pid/`cpuinfo|meminfo|stat|loadavg`，隐藏 mounts/exe/smaps/mem/pagemap/map_files 等）、`/sys` 仅放 cpu online/present/possible；受保护 bind 写 flags 与变更类 syscall 返回 `EACCES`，`chdir`/`fchdir` 拒绝；只读标记通过解析出参传递，不使用 TLS/全局状态。
  - 新增 `tools/zd-sv/smoke-policy.sh`（50 项断言）并接入探针 `SMOKE_POLICY`；真机 App 域全量探针通过（`ZD_SV_POLICY_SMOKE_OK`、`ALL_EXIT_OK=1`）；因 `/proc`、`/sys` 根 dirfd 被拒，pathfuzz 自动跳过这两个基址，覆盖读数调整为 948 cases / 496 cells / 140 novel / 209 escape checks，其余逃逸矩阵通过。详见 §6.57。
  - 残余：`/proc/self/maps`/`cmdline`/`environ`/`fd/*` 仍共享宿主 procfs；彻底隐藏需合成 procfs/pid namespace。
- **已完成（2C 残余补齐，2026-12-28）**：
  - 新增 trap `recvfrom`/`recvmsg`/`accept`/`accept4`（trap 47→51），AF_UNIX peer sockaddr 回写 guest 路径；真机 aarch64 `accept` 直接调用返回 `ENOSYS`，改为内部转发 `accept4(..., 0)`。
  - `openat2` 补 `RESOLVE_NO_XDEV`/`NO_MAGICLINKS`/`BENEATH`/`IN_ROOT`/`CACHED` 与未知 flag/`IN_ROOT|BENEATH` 校验；`BENEATH`/`IN_ROOT` 从 dirfd/cwd 本身解析，当前仅支持 rootfs 树，bind 基址与从 `/` 进入 bind 根 fail-closed；`CACHED` 恒 `-EAGAIN`。
  - exec 映射回收扩展到无名/`[anon:*]`、`/memfd:*`、`/dev/zero`、rootfs 与 bind 宿主路径文件映射；`smoke-exec.sh` 每轮加 1 MiB memfd 映射并断言 `file_maps_MAX <= 1`。
  - `smoke-paths.sh` 增至 54 项 `PATH_OK`（openat2 16 项 + AF_UNIX peer 4 项）；真机 App 域全量探针 `ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`，pathfuzz 948 cases / 498 cells / 139 novel / 209 escape checks，bench 复跑 7 场景 `FAILS=0`；详见 §6.59。
- **待做（按阶段排期，2026-12-28 更新）**：
  - **review 收口冻结后**：在冻结版（第七轮 `63e463b` + 本轮 6 项 P2 收尾后的本地提交，等待对 6 项 P2 的短复核；不再以 `10368e8`/`b41a628` 为当前基线）上重跑正式性能新基线；旧 §6.58 是 review 修复前代码，仅作旧代码参考。
  - **新基线后**：热路径优化（`RESOLVE_CACHED` 真加速、降低安全拷贝次数/开销、减少重复路径解析等），以新基线量化收益与回退。
  - **热路径优化后、契约固化前**：fd 型元数据 syscall（`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr`）、`BENEATH`/`IN_ROOT` bind 基址、`/proc/self/maps` 与 guest `/proc/self/fd/<n>` 视图（合成 procfs/pid namespace 评估）、`pidfd_getfd` 边界、exec 语义尾巴（`AT_RANDOM`、execute 位、`set_robust_list`）、bind 挂载点下 socket peer 单独验证、T19 `postinst`/联网安装 App 域验证（需带 INTERNET 权限真机）、rootfs 包重建/签发、`io_uring_enter` 临时 sigset（当前 `io_uring_setup` 固定 `ENOSYS`，复查是否保持不可达）、`accept` 地址写回失败保留 fd 语义的契约确认、CLOEXEC 裸 `EBADF` helper。
  - **按需/不挡基线**：按 guest 工具需要扩展 `/sys` 白名单。
  - **契约固化后**：vPTY/交互替换 → Rust 化/生产接入。

### 第 2 步 review 修复（2026-12-28 已完成并本地提交 `85c6e4b`；其中 AF_UNIX 坏指针等遗留已由第三轮 `ec12e73` 修复）：冻结候选 `c0cf8e6` 被 review 打回后的 P0/P1/P2 修复

- **review 结论**：`c0cf8e6` 方向正确，但存在路径最终组件 TOCTOU、内部 fd 暴露/可被 guest 关闭复用、进程内威胁模型未明示（P0）；exec 缺 `FD_CLOEXEC`/信号处置重置、`rt_sigprocmask` 不持久、vfork 未通知即退出误判成功、`resolve_abs_ex` 错误路径 fd 泄漏、`openat2 NO_XDEV` 漏中途跨挂载、init/filter fail-open、x86_64 未受保护却可运行、`execveat(AT_EMPTY_PATH)` 可执行宿主 fd（P1）；及 AF_UNIX 坏指针、bind peer、fd 型元数据 syscall 等（P2）。
- **已修**（详 §6.60、`docs/ZD-SV-PROTOTYPE.md` §3.13）：
  - P0：内部 fd 提到 `>=900` 并在 `close`/`close_range`/`dup`/`dup3`/`fcntl` 与 `/proc/self/fd` 中隔离；最终组件 pin（`O_PATH|O_NOFOLLOW` + `fstat`/重试）与路径型 syscall 改 `dfd+name`/proc 路径，消除先读链接后按宿主路径重开；明确进程内原型只防误操作/非恶意 guest，不作恶意 guest 安全边界。
  - P1：exec 关闭 `FD_CLOEXEC`、重置已捕获信号/altstack/POSIX 定时器；`rt_sigprocmask` 维护 guest 掩码并从真实掩码剔除 `SIGSYS`；统一父进程通知（含 unmap 后失败/exit/exit_group）与 vfork 父进程 `wait4` 回收；`resolve_abs_ex` 统一 fail-cleanup；`openat2 NO_XDEV` 中途挂载变化 `EXDEV`、`no_magiclinks`、`how` 长度校验；init/sigaction/filter 失败与非 aarch64 一律 `_exit(127)` fail-closed；`execveat(AT_EMPTY_PATH)` 仅 guest 路径或 `/memfd:`。
  - P2 部分：AF_UNIX bind 与 send/connect 用 pinned fd 路径、peer 回写支持 bind；`sendmmsg` 逐条保留部分成功语义；`AT_EMPTY_PATH`/`utimensat(fd,NULL)` 补 guest fd/策略校验。
- **验收**：真机 PGT-AN10 / Android 17 API37 arm64 4KB App 域 `run-probe.sh /tmp/zdsv-out-review` 全量通过，`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；`PATH_OK` 63、`EXEC_OK` 34、`POLICY_CHECKS=50`，pathfuzz `948 cases / 240 corpus / 498 cells / 139 novel / 209 escape checks`；arm64 `libzd_sv.so` 79,832 B SHA-256 `5075fda541d338e3e78135b7816594338998aa57ea1f17997acc1332f3291a39`。NDK r27.2 arm64/x86_64 均编译通过；x86_64 因非 aarch64 初始化 fail-closed，只保留编译检查，不再运行 smoke16。
- **未修/残余（本轮当时快照；AF_UNIX 坏指针已在第三轮 §3.14 修复为 `EFAULT`，当前残余以第三轮末条为准）**：当时 AF_UNIX 坏指针未统一 `EFAULT`；`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr` 未 trap；`AT_RANDOM` 复用、不可执行文件不检查 execute 位、`set_robust_list` 返回 0；bind socket peer 未单独真机测试；TOCTOU 为并发压力回归而非形式化证明。详见 §6.60、§3.14。

### 第 2 步第三轮 review 修复（2026-12-28 已完成并通过真机 App 域全量探针）：信号掩码/`sa_mask`、AF_UNIX 保留 fd 生命周期、坏指针 `EFAULT` 与 P2 收口

- **范围**：针对二次 review 对 `85c6e4b` 的发现，修复 P1-1 `rt_sigprocmask` 全局影子掩码（改为每线程内核真源）、P1-2 `rt_sigaction` 清除 `sa_mask` 中 SIGSYS、P1-3 AF_UNIX bind retained fd 改为与 bound socket 生命周期绑定（跟踪 dup/fcntl/close_range/exec，最后引用关闭才释放）；并修 P2：filter arch 不匹配改 `KILL_PROCESS`、`l*xattr` 的 `.`/尾斜杠路径、`getdents64` 过滤内部 fd 目录项、`openat2 IN_ROOT|NO_XDEV` 基址按 dirfd 计算、P2-6 用户指针经 `process_vm_readv/writev` 安全拷贝统一坏指针 `EFAULT`（含路径族、信号、openat2 how、AF_UNIX、exec argv/envp、getcwd 写回）、探针 x86 跳过 `SMOKE16`，清理 5 个无调用者函数/重复分支并同步文档。
- **新增回归**：`smoke-paths.sh` +5 项（48 轮 bind/unlink retained fd 释放、内部 fd 目录项不可见、`l*xattr("/tmp/.")`、openat2 IN_ROOT|NO_XDEV bind 拒绝、AF_UNIX bind 最终组件 symlink 不跟随），总数 63→68；`smoke-exec.sh` +1 项（两线程独立 `pthread_sigmask`，34→35）并调用新增 C 级 `smoke-signals.c`（handler 内 trapped syscall 与 `sa_mask` 掩码查询/设置）与 `smoke-userptr.c`（坏指针 EFAULT 与页尾有效字符串）。
- **真机验证（已完成）**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768` 下 `run-probe.sh /tmp/zdsv-out-review10` 全量通过，所有 `SMOKE`/工具段 exit 0，`PATH_OK=68`、`EXEC_OK=35`、`EXEC_TESTS_FAIL=0`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`POLICY_CHECKS=50`、pathfuzz `948 cases / 240 corpus / 498 cells / 139 novel / 209 escape checks`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；最终 arm64 `libzd_sv.so` 84,424 B，SHA-256 `ea19373828fb8736e067d80c91c93bbab7046b630e2168be6469d909bd3473a7`；x86_64 仅编译通过（5,840 B，不用于运行）。门禁 `bash -n`/`git diff --check`/`check-security-gates.py`/`check-purity-and-deps.py` 通过；本地 `proto/zd-sv` 提交，不 push。
- **后续未纳入本轮的原有边界**：`/proc/self/maps` 与 guest fd 视图（合成 procfs/pid namespace，契约固化/Rust 化前评估）；`/sys` 白名单按需扩展、`postinst`/联网安装在 App 域验证（需手机/带 INTERNET 探针）；`RESOLVE_CACHED` 真加速（正式基线后的热路径优化）；`BENEATH`/`IN_ROOT` bind 基址（契约前收口或明确 fail-closed）；fd 型元数据 syscall（`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr`）与 `pidfd_getfd` 边界（第三轮 review 新登记，待决定是否纳入契约前）；bind 挂载点下 socket peer 回写单独验证。

### 第 2 步第四轮 review 修复（2026-12-28 当轮记录；本地提交 `10368e8`；其中“20/20 PASS”仅指 `smoke-review4.c` 20 项通过，不代表全部闭环，第五轮发现见下一节）

- **P1**：临时信号掩码（`rt_sigsuspend`/`rt_sigtimedwait`/`ppoll`/`pselect6`/`epoll_pwait`/`epoll_pwait2`）纳入 trap 并清洗 SIGSYS，`rt_sigreturn` 帧与 exec 前后强制清洗当前线程掩码；AF_UNIX 改用稳定宿主路径作为 address identity（删除有上限的 retained/bound fd 表，accepted fd/listener 关闭/跨进程 peer/dup/close_range/exec 生命周期不再依赖 fd 表，`recvmmsg` 纳入 trap，写回与映射 fail-closed）；并发 exec 以进程级原子 owner 锁串行化全部共享缓冲与首次 `g_base_maps` 快照，失败释放/成功解锁，兄弟线程由原子 `g_exec_kill_owner` 终止（feat. zombie leader 跳过与 `process_vm_*` 按当前线程 TID 寻址）；`sendmmsg` 删除 vlen>1024 透传，按 `min(vlen,1024)` 逐条翻译并回写。
- **P2**：`openat`/`openat2` `O_CREAT|O_EXCL` 最终 symlink 返回 `EEXIST`；exec 相对路径与 `execveat` 不先词法折叠；`argv/envp` 上限扩至 16384 项/512 KiB 并覆盖 shebang；CLOEXEC 扫描全 fd 表（含 0/1/2 与 >2048）且无固定上限；guest SIGSYS 使用虚拟 disposition，非 seccomp 信号走 guest 分发、`rt_sigaction` 查询不泄漏内部 handler；`rt_sigprocmask` 先校验后写 `oldset`；AF_UNIX 写回错误传播；`close_range(UNSHARE)` 始终触发内核 unshare；`newfstatat(fd,"",AT_EMPTY_PATH)` 对 pipe/socket 直接转发；bind 根 `..` 按 guest 根钳制。
- **验证**：新增 `smoke-review4.c` 20 项 C 级回归并接入 `run-probe.sh`/`smoke-exec.sh`；旧库 `981ef55` 对照 18/20 FAIL，新库 `ZD_SV_REVIEW4_REGRESS_OK`（仅该测试集 20 项通过，不代表第四轮全部覆盖）；真机 App 域全量 `ZD_SV_REVIEW4_REGRESS_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`（948 cases / 501 cells / 142 novel / 209 escape checks）、`PATH_OK=68`、`EXEC_OK=35`、`POLICY_CHECKS=50`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`。arm64 `libzd_sv.so` 90,256 B / SHA-256 `a0c238486552456c889d9c39875fc91bb13c28e826794d7a31efc88a1690e8ec`；x86_64 仅编译检查 5,840 B / `25c4e64c…a9e2`。详见 `docs/ZD-SV-PROTOTYPE.md` §3.15、`docs/FEATURE-LEDGER.md` §6.62。
- **未跑/边界**：x86_64 未运行；16KB 真机/完整 rootfs 未重跑；0/1/2 因 bionic 启动自动重开 `/dev/null`，C helper 以独特目标文件消失+指向 `/dev/null` 等价判定，未另写裸 ELF 验证该三点 `fcntl(F_GETFD)==EBADF`；其余既有原型边界沿用第三轮登记。

### 第 2 步第五轮收口复审修复（2026-12-28 当时记录；第六轮复审仍不通，第七轮在 `b41a628` 基础上由 `63e463b` 收口 P1-1/P1-C 口径与 P2-4/10/5/C/F/G/H/I；第七轮复审=有条件，待本轮 P2 收尾／复核）

- **范围**：以 `10368e8` 代码 + `69d0691` 文档为基线，只修第五轮收口复审 P1-A/B/C 与 P2-4..11；不改 `main`/`v0.2.7`、不加 vPTY/新功能、不改生产 `.so`/APK、不 push、不碰 `.workbuddy/`/`.worldbook/`；`docs/ZD-SV-PRIOR-ART.md` 仅作只读背景调研，不提交、不据此宣称首创。
- **P1-A**：`g_exec_kill_owner` 打包 `(tgid << 32) | owner_tid`，SIGSYS handler 仅在同 tgid 且非自身时终止目标线程；`exec_lock_acquire` 用 `/proc/self/task` 存活/僵尸检查 + CAS 接管 fork 子进程继承的失效 owner；vfork/`posix_spawn` 子分支清零 owner。新增真重叠 fork+exec / `posix_spawn`+exec / fork+exec+信号回归，旧库三项 FAIL（自旋超时），新库 PASS。
- **P1-B**：`rt_sigreturn` 帧读取失败或 8 字节写回失败走 `zdsv_sigreturn_fail_closed()`（gate `exit_group(128+SIGSEGV)`，退出 139），不再 `(void)` 丢错误或继续恢复含 SIGSYS 掩码；只读页/跨页合成帧回归旧库 FAIL（旧 st=0x1f 未走 fail-closed 139）、新库 PASS。
- **P1-C（第六轮纠偏）**：App 域外层 seccomp 使 `io_pgetevents` 恒 `ENOSYS`，原“阻塞 `io_pgetevents`+另一线程 exec 新库通过”是空测；现只证明 trap 入口与坏 usig `EFAULT`、新错误优先级（坏 timeout+坏 sigsetsize → `EFAULT` 对齐 Linux），阻塞清位路径不可达/未验证（静态核对），输出 `P1C_IO_PGETEVENTS_BLOCK_PATH_UNVERIFIED`，不写通过；`io_uring_enter` 的 `sig`/`sigsz` 因 `io_uring_setup` 固定 `ENOSYS` 不可达。
- **P2-4..10（第七轮跟进）**：长 `sun_path` 第 7 轮改为 bind 动态公式 `guest_max = 107 − H_bind + G_bind`（rootfs 直系本机 62/63；`/dev/shm` bind 本机 H_bind=56/G_bind=8 → 59/60）；addrlen 全 `sockaddr_un` 缓冲+完整长度写回，accept 写回失败保留 accepted fd 的契约写全（accept 前坏 addrlen 指针仍 `EFAULT`，accept 成功后未映射/只读 addr、只读 addrlen 保留 fd 返回成功，明确异于原生 Linux `EFAULT`）；仅拒 `/proc/self/fd/` 来源 deleted，字面 `" (deleted)"` 文件名回归旧红新绿；exec 保留 `SIG_IGN`（捕获型复位 DFL），`raise(SIGSYS)` 回归旧红新绿；`sendmmsg` fd→`ENOTSOCK`→`vlen==0`→`NULL mvec EFAULT` 顺序，首条 partial 即停止；argv/envp 上限改准为各 16382 项（shebang 最多 16381，带 opt 再减 1，16383/16382→`E2BIG`）；`/dev/shm` 01777 + bind 是生产 launcher 必须复刻的前置、非 zd_sv 内部保证，`MainActivity` bench 不再静默回退、bind 重复/rootfs 别名启动拒绝；`PY_MP` 验证 mode 01777、fork Queue+Process、SharedMemory 创建/写 `ZDOK`/按名打开/unlink（`b41a628` 旧库实测 `PY_MP_EXIT=0`，`PY_MP_EXIT=1` 是 `10368e8` 第五轮旧库历史值；新库 `PY_MP_OK`）。
- **验证（第七轮更新，63e463b 真机日志 = 前一版证据）**：`smoke-review5.c` 12 项与 `smoke-review6.c` 7 项接入 `build-probe.sh`/`run-probe.sh`/`smoke-exec.sh`；旧库 `b41a628` 临时编译（90,168 B `6574e603439d80cdf15dbcfd63d1b81451876641474677c6ddbcf08b981a4edd`）对照日志 `%TEMP%\zd_r7_probe_old\app_result_review.txt` 是 OLD-RUN review5/review6 专项对比夹具（SMOKE_EXEC 段头 `== OLD-RUN review5/review6`，非当前正式 `smoke-exec.sh` 完整流程）：review5 通过；review6 fails=3（P1-1、P1-C 优先级、P2-F）；`PY_MP_EXIT=0`、`BINDS_DUP_GUEST/HOST/ROOTFS_ALIAS_EXIT=0`、`SMOKE_EXEC_EXIT=0`、`ALL_EXIT_OK=0`；其中 `ALL_EXIT_OK=0` 来自三个 BINDS_* 启动拒绝检查返回 0（未返回 127）各计一次失败，review6 fails=3 是另一组独立结果（OLD-RUN 夹具不走当前 review6 失败拦截；当前 `0b849c0` 正式 `smoke-exec.sh` review6 失败 exit 1、`run-probe.sh` 要求 `ZD_SV_REVIEW6_REGRESS_OK`，旧日志 `SMOKE_EXEC_EXIT=0` 不是新库门禁漏洞）；`PY_MP_EXIT=1` 是 `10368e8` 第五轮旧库历史值，不能算到 `b41a628`；`63e463b` 新库全量真机日志 canonical `/tmp/zd_r7_probe_final/app_result.txt`（`%TEMP%\zd_r7_probe_final\app_result.txt`）通过：`ZD_SV_REVIEW4_REGRESS_OK`、`ZD_SV_REVIEW5_REGRESS_OK`、`ZD_SV_REVIEW6_REGRESS_OK`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`（`PATH_OK=68`）、`ZD_SV_PATHFUZZ_SMOKE_OK`（948 cases / 240 corpus / 501 cells / 142 novel / 209 escape checks）、`ZD_SV_POLICY_SMOKE_OK`（50）、`PY_MP_OK`、APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全 exit 0、`EXEC_OK=35`、`EXEC_TESTS_FAIL=0`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；canonical 13,491 B / SHA-256 `c0d7b61cb83b963a3ae9a6b6118300a95009703d7519084e28c1d60c4ca542cb` / `children=14`。注意 `P2C children=12/14` 是运行时波动：`/tmp/zd_r7_probe_new/app_result.txt` 13,491 B / `ccba2fd6…a6c8c`（children=12）与设备后跑 13,492 B / `d99903d6…`（children=14）是不同次变体，带运行时字段的日志 hash 不作固定代码证据。当前 6 项 P2 收尾新库 arm64 90,952 B SHA-256 `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`；x86_64 仅编译检查 5,840 B SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`；本轮新库仅编译/静态核对，不冒充真机全量。旧库 90,264/90,256 B 差 8 B 已在 §3.16/§6.63 说明：90,256 可由 `10368e8`+仓库 flags 复现，90,264 仅是上轮临时重编历史记录不可复现。详见 `docs/ZD-SV-PROTOTYPE.md` §3.16、`docs/FEATURE-LEDGER.md` §6.63。
- **残余/未跑**：本轮 6 项 P2 收尾未重跑全量真机探针（63e463b 全量日志是前一版证据）；P1-C 阻塞清位路径 App 域不可达/未验证（静态核对；未在允许 `io_pgetevents` 的本地 Linux 补测）；现代工具链完整矩阵未跑（现代工具链未通过）；16KB 运行时本轮未重跑（仅 ELF 对齐/构建检查）；CLOEXEC 裸 `EBADF` helper 未写；共享 `/proc/self/maps`、guest `/proc/self/fd/<n>` 与 fd 型元数据 syscall 未 trap 等既有残余未扩围；x86_64 仅编译检查；`accept` 写回失败保留 fd 契约已写全；`io_uring_enter` 临时 sigset 不可达；`postinst`/联网安装与 rootfs 包重建/签发未验；旧 proot 台账 T6/T11/T12/T18/T19 对应关系见 §6.63；**第七轮复审=有条件，等待对 6 项 P2 的短复核**，不提前冻结、不跑正式基线、不碰 vPTY。

### 第 2 步第七轮修复（在 `b41a628` 基础上由 `63e463b` 收口，2026-12-28 本地提交、不 push；第七轮复审=有条件，待本轮 6 项 P2 收尾／复核）

- **范围**：在 `b41a628` 基础上由 `63e463b` 收口，只修第六轮限定复审 P1-1、P1-C 验收口径与 P2-4/10/5/C/F/G/H/I/B/J；本轮第七轮 6 项 P2 收尾仅修 `terminate_other_threads()` 的 `g_exec_kill_owner` 清零路径与文档/证据口径；不加 vPTY/新功能、不改 `main`/`v0.2.7`、不 push、不碰 `.workbuddy/`/`.worldbook/`/`docs/ZD-SV-PRIOR-ART.md`。改 `tools/zd-sv/zd_sv.c`、`smoke-review5.c`、新增 `smoke-review6.c`、`probe/.../MainActivity.java`、`build-probe.sh`/`run-probe.sh`/`smoke-exec.sh` 与文档。
- **P1-1**：`exec_lock_acquire` 见同线程 owner 返回 `-EAGAIN`（fail-closed），exec handler 直接返回 `-EAGAIN` 不拷共享 argv/envp、不改 vfork 通知、不放外层锁；最外层收尾才释放/重置。回归 `p1_1_nested_signal_exec_lock` 新库 PASS（`nested_errno=11 a_errno=29 b_errno=29`），旧库红（嵌套 `errno=2` + B 提前进入）。
- **P2-C/D/E/F/G/H/I**：`kill_owner` 全路径清零（含 `rem==0` 与 reset），fork 子继承 stale owner 接管清 kill owner；accept 写回边角 3 项；`/dev/shm` bind 回环；sendmmsg 边角 3 项（旧库红）、argv/envp 16382/16383 与 shebang 16381/16382；`p1b_rt_sigreturn_crosspage` 帧起点改 `-172` 真跨 RW/RO；证据账 90,256/90,264 与 12,453→12,454 纠正见 §6.63。P2-C/D/E/G/H 旧库也通过，如实记为契约/测试加强或静态核对，不冒称旧红。
- **验证读数**：`63e463b` 真机全量日志 canonical `/tmp/zd_r7_probe_final/app_result.txt`（13,491 B / `c0d7b61c…542cb`，`children=14`；`ALL_EXIT_OK=1`、`ZD_SV_REVIEW6_REGRESS_OK`）为前一版证据；本轮 6 项 P2 收尾新库 arm64 90,952 B / `10c4db1e…2b5540`、x86_64 5,840 B / `25c4e64c…0a9e2`，仅编译/静态核对，不冒充新库真机全量。P1-C App 域只输出 `THREAD_ENOSYS`/`TRAP_BAD_USIG_OK`/`BLOCK_PATH_UNVERIFIED`，不写阻塞通过。现代工具链完整矩阵（现代工具链未通过）、16KB 运行时、CLOEXEC 裸 `EBADF`、共享 `/proc`、fd 型元数据未 trap、postinst／联网安装继续单列未验。**第七轮复审=有条件，等待对 6 项 P2 的短复核**，不自行冻结、不跑正式基线、不碰 vPTY。

#### 冻结记录（2026-12-28，只追加当前状态；第七轮最终短复核=可过）

- **冻结对象与结论**：第七轮最终短复核只读核过文档 `baf7041`，结论=**可过**；`zd_sv` 原型契约冻结在**代码 `0b849c0` + 文档 `baf7041`**，本地冻结标记 `accept/20261228/zd-sv-prototype`（不 push）；不改写上方历史轮次记录。冻结后不再改 `zd_sv.c`/探针逻辑。
- **冻结产物**：arm64 `libzd_sv.so` 90,952 B / SHA-256 `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`；x86_64 5,840 B / `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（仅编译检查，设置 `ZD_SV_ROOT` 即 fail-closed）。
- **边界与残余**：未进入 APK/`jniLibs`、不改生产 `zd_proot`、不改 `main`/`v0.2.7`、不 push、不是安全沙箱、不宣称替换 proot 或现代工具链已通过；现代工具链完整矩阵、16KB 运行时、P1-C App 域阻塞清位路径、CLOEXEC 裸 `EBADF`、共享 `/proc/self/maps`、guest `/proc/self/fd/<n>`、fd 型元数据未 trap、`io_uring_enter` 临时 sigset 不可达、`postinst`/联网安装/rootfs 包重建签发仍按既有台账未验。冻结版完整 App 域探针与正式性能基线将另行记录。
- **冻结版探针与基线结果（2026-12-28 追加）**：完整 App 域探针通过，新 canonical `%TEMP%\zd_r8_probe_frozen\app_result.txt` 13,491 B / `751f70ff…ee11e`（`ALL_EXIT_OK=1`、`PROBE_DONE=1`）；同机同 rootfs 七场景 5 次独立重复正式基线完成，App 域双后端与 `run-as` 同 rootfs 的 v0.2.7 `zd_proot` 旧后端读数、原始值账、口径限制（旧后端非 untrusted_app/seccomp 2、冻结探针固定 native→zd_sv 顺序）见 `docs/ZD-SV-PERF-BASELINE-2026-12-28.md`。基线通过只代表有可复现对照读数，不代表可替换 proot、安全沙箱或现代工具链/16KB/P1-C 通过；等待用户看后决定下一步热路径优化。
- **旧后端同域对照（2026-12-28 追加，benchmark-only 分支 `dbd753b`，基于 `f6dae44`）**：报告已回填 `docs/ZD-SV-APP-DOMAIN-OLD-BACKEND-2026-12-28.md`（原始证据在 `%TEMP%\zd_r8_appdomain_bench\`；原始提交 `dbd753b6be04d7578d0faf9ea1f2017feff89439`）。三后端同 App 域、同包、同 UID 10161、同 rootfs、同夹具、同协议；实测 `zd_proot` 5/5 次为 UID=10161、`u:r:untrusted_app_34:s0:c161,c256,c512,c768`、`Seccomp:2; Seccomp_filters:2`（不是 `runas_app`、不是 `Seccomp:0`）；`native` 同域 `Seccomp:2; filters:1`；`zd_sv` 为 App 进程内 LD_PRELOAD（guest 读 `attr/current` 因既有 `/proc/self` 白名单策略返回 `ERR_OPEN`，身份按同进程 App 域＋UID＋seccomp 校验）；`run-as` 只用于每轮读取结果文本、删除旧结果文件，未用于启动测量进程。同域公平比值（25 个计时样本／后端／场景，5 次独立重复，中位数）：`zd_sv/native` 2.14x–4.79x（`exec_100` 3.19x）；`zd_proot/native` 11.43x–64.12x（`exec_100` 28.75x）；`zd_sv/zd_proot` 0.05x–0.21x，即旧后端/zd_sv 4.70x–19.70x（七个场景逐项以报告 §4.1 为准）。**更正旧口径**：`f6dae44` 中 run-as／`Seccomp:0` 的旧后端列只是历史参考，不能把当时“10–37 倍”当同域公平结论，也不得把上一份 native/zd_sv 数字与本轮旧后端数字拼接算倍数；公平口径以本轮 4.70–19.70 倍为准。保留限制：旧后端本次用基准 tracer 参数，不是完整生产 launcher 参数（未含 `--kill-on-exit`、`--link2symlink`、`-0`、`-w /root`、`-b home:/root`）；设备负载约 13.79–15.97，`exec_100` CV 37.0%／37.9%／12.9%，异常轮全部保留未剔除；不能宣称可替换 proot／生产 `zd_proot`、安全沙箱、现代工具链完整 Android 矩阵、16KB 运行时或 P1-C 已通过；本轮只测不改，未做热路径优化、参数调整或回归阈值。**下一步：旧后端同域对照已完成，等待决定是否进入热路径优化。**

### 第 3 步（2026-12-28 已完成旧代码基线版，非阻断趋势；当前为 `63e463b` + 本轮 6 项 P2 收尾的本地提交，正式新基线待本轮 P2 短复核收口后重跑）：性能复测与回归门禁
- **已完成**：
  - `zd_sv.c` 增加 `ZD_SV_STATS=1` 可开关统计（默认关闭；开启时 trap `exit_group` 退出前向 stderr 输出 trap/syscall/路径解析/exec 等计数；统计非原子、并发近似；fork 子进程不输出）。
  - `tools/proot-fixtures/bench_proot.c` 增加向后兼容 `--only <scenario>`；探针 APK 临时打包静态第一方 bench（仅测试，不入 `jniLibs`）；`MainActivity` 支持 `zd_mode=bench`；新增 `bench-zd-sv.sh`/`bench_summary.py` 一键真机原生对照 7 场景（1 轮预热 + 5 轮取中位数并记录范围）。
  - 真机 App 域结果：`open_close` 8.31 µs（原生 2.63，3.16x）、`stat` 8.43 µs（1.53，5.49x）、`readlink` 7.26 µs（2.67，2.72x）、`open_read_close` 10.24 µs（7.35，1.39x）、`walk_2000` 12.72 µs（5.18，2.46x）、`exec_100` 3.75 ms（1.42，2.64x）、`mt_open_4x` 3.38 µs（2.18，1.55x）；设备频点/热状态有波动，范围已记入 §6.58。
  - 统计结论：路径解析仍是主耗时来源（`/bench/data/x.txt` 每次 3 个组件，`steps≈3×resolve`，文件 syscall 约 7–13 µs/op）；较旧 `zd_proot` 真机基线（open_close 160 µs、stat 101 µs、readlink 75 µs、walk 63 µs）快约 5–19 倍；多线程 `mt_open_4x` 3.38 µs 接近单线程单次 open 的并发分摊。详见 §6.58。
  - 全量 App 域探针回归通过（`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`）；最终 arm64 `libzd_sv.so` 59,552 B / `d5be8df1…a3d4b6`。
- **后续**：
  - 本轮只做非阻断趋势，不设回归阈值；逐 trap 计时/编译器插桩覆盖率未做。
  - 下一步：`63e463b` 第七轮修复已完成并经真机全量验证，本轮 6 项 P2 收尾已本地提交（仅编译/静态核对），当前保持代码不动、**第七轮复审=有条件，等待对 6 项 P2 的短复核**；短复核收口冻结后，先在冻结版上重跑正式性能新基线（旧 §6.58 仅旧代码参考），再进入热路径优化（含 `RESOLVE_CACHED`）→ 契约固化前收口语义/安全边界待做 → 契约固化 → vPTY/交互替换 → Rust 化/生产接入；第 4 步 16KB 真机/rootfs 与第 5 步 Rust 化/生产接入仍后置。

### 第 4 步：16KB 真机与 16KB rootfs（独立评估）
- 申请/借用 arm64 16KB 真机或 16KB AVD 环境；验证 16KB-clean bionic guest。
- 单独评估 16KB 兼容 Debian rootfs 的可行性，不与 arm64 4KB 主线混为一谈。

### 第 5 步：Rust 化与生产接入（含 PTY/交互，后置）
- 确定生产注入/启动链（不依赖 `LD_PRELOAD` 原型通道），Rust 重写内核，接入 rootfs 绑定/环境初始化。
- 待用户明确放开后再做 PTY、交互、会话宿主对接；最后才评估是否替换 `zd_proot`。

## 4. 暂不做 / 否决

- 第 1 步不做 PTY、不做交互式终端（用户明确“先不急”）。
- 不在 `main` 上改、不 push、不改版本号/生产产物、不动 `zd_proot`。
- 不引入 PRoot/termux-proot/proot-rs 等第三方源码或二进制；不使用其名称/商标。

## 5. 热路径 v2 验收并入与当前状态（2026-12-28 追加，不改写上方历史路线）

- **并入**：本地 `proto/zd-sv` 已 `git merge --ff-only perf/zd-sv-hotpath-20261228`，由 `f6cf121` 快进至 `77ec870`（提交链 `f6cf121 → ed8c0df → 71a0930 → 0cb7560 → 2b52b16 → 5ff69ab → 808bbaf → 77ec870`，无 merge commit）；随后追加本轮 docs-only 状态更新提交，最终 `proto/zd-sv` HEAD 以 `git log` 最新一条为准。**v2 是已验收并入 `proto/zd-sv` 的热路径优化版，不是新的冻结 tag**；v1 冻结对象（代码 `0b849c0`＋文档 `baf7041`、冻结记录 `eb28de8`、tag `accept/20261228/zd-sv-prototype`）仍指向 `eb28de8`，未动；benchmark-only 分支 `bench/zd-sv-hotpath-20261228`（`809baae`）保持独立、未合并。
- **v2 产物与性能读数**：arm64 `libzd_sv.so` 93,184 B / SHA-256 `2f29373170cde6a7602e20313b86c4c434e50797c66941b4f2c1e6fad812a92a`。性能证据仍属 `5ff69ab`（`zd_sv.c` 自此后未变，本轮未重跑四臂）：六场景 v2/v1 几何平均 0.6898（降耗 31.02%，门槛 ≤0.80）、6/6 场景 ≤0.85、最差 0.763、六个场景均 5/5 次独立重复同向；`exec_100` 单列 0.961x（快约 3.9%，3/5 同向，不触发停查）；同轮四臂 v2/native 1.665–2.717x、`zd_proot/v2` 5.133–11.909x（不跨轮拼接）。
- **固定探针**：`808bbaf` 已接入 hotpath 对抗回归强制门禁（`HOTPATH_ADV_CHECKS=1019`＋8 线程 960 项、`HOTPATH_ADV_FAILS=0`、`ZD_SV_HOTPATH_REGRESS_OK`，负例证明 fail-closed）；canonical 结果 `%TEMP%\zd_r8_hotpath_probe_wired\probe_v2_wired\app_result.txt` 15,722 B / `b3b47294…6357` 含 `ALL_EXIT_OK=1`、`PROBE_DONE=1` 及原有全部回归标记。本轮只并入文档，未重跑真机探针/四臂（代码与测试树与 `77ec870` 相同）。
- **下一步（按既有主线顺序，不改路线）**：热路径优化已完成 → **契约固化前收口**（fd 型元数据 syscall、`/proc/self/maps` 与 guest `/proc/self/fd/<n>` 视图、`BENEATH`/`IN_ROOT` bind 基址、`pidfd_getfd` 边界、`AT_RANDOM`/execute 位/`set_robust_list` 等 exec 语义尾巴、bind 挂载点 socket peer、`postinst`/联网安装、rootfs 包重建/签发等既有清单）→ 契约固化 → **vPTY**（原型路线的下一段，不是内核 PTY 路线）→ Rust 化/生产接入。vPTY 必须等契约固化后再进入，不提前插队。
- **仍保留的限制**：x86_64 仅编译检查、现代工具链完整矩阵未跑、16KB 运行时未验、P1-C App 域阻塞清位路径不可达/未验证、旧后端使用基准 tracer 参数而非完整生产 launcher；仍不是安全沙箱，不能宣称可替换 proot。历史路线记录保留不改，当前状态以本节补充为准。