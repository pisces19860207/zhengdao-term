# zd_sv 原型后续路线（2026-12-27 定稿）

> 范围：仅本地 `proto/zd-sv` 分支上的 `zd_sv` 原型（`tools/zd-sv/`）。不改 `main`、不改 `v0.2.7` 及后续提交、不 push、不改生产 `.so`/APK/版本号、不替换现网 `zd_proot`。第一方 clean-room 边界与 `docs/ZD-SV-PROTOTYPE.md` §4 一致。
>
> 执行状态：第 1 步已完成（2026-12-27）；第 2 步及以后未启动，等用户指令。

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
- **（第 1 步新发现）`posix_spawn`/`vfork`/`CLONE_VM` 子进程路径不兼容**：在 App 域下 `python3 -c 'import os; os.posix_spawn("/bin/echo", ["/bin/echo","x"], os.environ)'` 或 `subprocess.run(...)` 直接以 SIGSYS（exit 159，Bad system call）死亡；普通 `fork+execv` 正常。怀疑与 vfork/CLONE_VM 共享地址空间下进程内 ELF `execve` 改写父进程地址空间/栈有关，需在第 2 步评估 trap `clone`/`vfork` 或规避策略；第 1 步只在 `smoke-mt.sh` 用 `fork+execv` 并注释说明。
- 只 trap 22 个 syscall；`openat2`、`execveat`、Unix socket 路径（`connect`/`bind`）、`inotify`、`statfs`、挂载类未覆盖。
- `/proc/self/exe`、`/proc/self/maps`、`/proc/self/fd/*` 仍暴露宿主进程；`/proc`、`/sys` bind 暴露宿主信息，需要边界说明或只读限制。
- SELinux 拒绝 `untrusted_app` 对 App 私有目录建硬链（`linkat` 返回 `EACCES`），依赖硬链的包管理/工具可能失败；需评估复制兜底或换存放位置。
- 旧映像 `execve` 不 `munmap`、不清理其他线程；不支持 `execveat`；guest 信号掩码/信号处置不持久化；不恢复 guest 自带 `LD_PRELOAD`。
- `mprotect` 不拦截；4KB `p_align` ELF 在 16KB 宿主页上可能产生 RWX 权限并集页。
- 缺少路径逃逸/长路径/符号链接/畸形 ELF 的 fuzz 用例。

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
- **本轮发现**：`posix_spawn`/`subprocess.run` 在 App 域下 SIGSYS 159 失败（已登记 P1，未在本步修）；`smoke-mt.sh` 暂用 `fork+execv`。
- 明确不做：PTY、交互、syscall 扩展、性能优化、Rust 化、生产接入。

### 第 2 步（后续，待第 1 步验收后再启动）：能力与安全边界
- 评估并补 `openat2`、`execveat`、Unix socket 路径、`inotify`、`statfs` 等缺口；对 `/proc`/`/sys` 暴露面做边界收敛或文档化限制。
- 硬链 SELinux 拒绝的兜底策略（复制/降级链）与 `dpkg`/`npm`/`uv` 安装场景验证。
- 路径逃逸、长路径、符号链接环、畸形 ELF fuzz；`execve` 旧映像/线程清理设计。

### 第 3 步：性能复测与回归门禁
- 用当前 `zd_sv.c` 重跑 7 场景基准，加可开关计数/计时，定位路径解析、SIGSYS 往返、ELF 映射热点。
- 固化可重复基准脚本；先做非阻断趋势报告，再评估是否设回归阈值。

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