# Linux Runtime Fidelity 盘点（zhengdao-term）

- 日期：2026-12-20
- 基线：`main` @ `1664935`（工作区有其他任务的未提交改动，本次只新增本文件，不碰 WIP）
- 方法：仓库代码与门禁测试审计 + 文档核对 + 真机 ADB 探测（HONOR PGT-AN10，Android 17 / API 37，内核 `5.15.194-android13-8`）+ 外部方案调研
- 定位：本文是“开工前的保真度基线账”，不是功能开发单

---

## 0. 结论

`zhengdao-term` 的 Linux 兼容底座已经不是“从零开始”：自研 `zd_proot`、PTY/会话宿主、syscall 对照矩阵、路径/身份/软硬链/EXDEV 处理、Android 前台保活都已经落地。

真正值得继续投入的不是“再模拟一遍 Linux 内核”，而是 **guest 可见的系统信息一致性、真实 Agent 长跑/PTY 验收、少量文件系统边角、以及 Android 生命周期的明确边界**。

建议优先做：

1. **P0：真实 Agent 保真度验收基线**（首批 Hermes + DSH；AGY 仅作有合规账号时的可选探针），先把现有 workaround 全部纳入回归；
2. **P0：guest 可见身份与系统信息最小修正**（`uname` nodename / `hostname` 与 guest 主机名一致；`/proc/meminfo` 采用**保守运行预算**，直接按已实现的双 pane 分屏模式折算）；
3. **P1：`/dev/shm` 缺失、PTY job control、inotify 事件路径、FUSE 上的 `flock`/硬链接边界**；
4. **P1：无 systemd 与 Android 生命周期**：不伪装 systemd；先明确边界、错误提示和是否需要轻量 supervisor；
5. **P2：`/tmp`、`/run`、网络/DNS/证书矩阵、差分测试体系**。

明确不做：重写网络栈、重写 `futex/epoll/mmap`、在用户态复刻 systemd、假装 user namespace/ptrace 嵌套/真 root、伪造内核版本号。

---

## 1. 外部依据

- PRoot 是用户态实现，依赖 `ptrace` 翻译系统调用，**guest kernel 从不参与**，guest 程序直接使用宿主内核资源（设备、网络等）。这决定了 namespace、systemd、特权挂载、嵌套 ptrace 等是结构性边界，不是“再写点模拟”就能补上的。  
  https://proot-me.github.io/
- LXCFS 的成熟做法是用 FUSE 把 `/proc/{cpuinfo,meminfo,stat,uptime}` 等文件虚拟成容器视角，再逐个 bind mount 到目标路径。Android 非 root 应用没有可用的挂载/FUSE 条件，因此**不适合移植 LXCFS**；可借鉴的是“只虚拟少量明确文件”，在 `zd_proot` 里做精确路径重定向，而不是虚拟整个 `/proc`。  
  https://github.com/lxc/lxcfs
- Termux / proot-distro 生态同样长期面对无 systemd、伪 root、硬链接/软链转换、共享存储限制等问题；`--link2symlink` 本质是降级，不是完整硬链接语义。  
  https://github.com/termux/proot-distro
- Android 12+ 有 phantom process killer（对过多子进程/异常高 CPU 子进程的限制），PRoot 下多 Agent、多工具链并发时要把该风险纳入长跑验收。  
  https://source.android.com/docs/core/perf/phantom-process-killer
- `uname(2)` 返回 `sysname / nodename / release / version / machine`；`hostname` 与 `/proc/sys/kernel/hostname` 属于同一套 UTS 身份。只改其中一处会产生“文件是一个名字、命令是另一个名字”的割裂。  
  https://man7.org/linux/man-pages/man2/uname.2.html

---

## 2. 七层保真度现状

> “已具备”指仓库有实现与对应门禁/文档；“部分”指主路径可用但缺少系统验收；“边界”指 Android/PRoot 结构性限制。

| 层 | 现状 | 已有证据 | 主要缺口 / 边界 |
|---|---|---|---|
| 1. 进程与信号 | 较完整 | `zd_proot` 自研 ptrace；syscall 矩阵覆盖 `fork/clone`、`clone3`、`execve/execveat`、`waitpid`；线程 `clone` 夹具；`rust/session/src/host.rs` 以 `kill(-pid, SIGKILL)` 杀整个进程组并 `waitpid` 收尸，单测覆盖防僵尸 | 真实 Agent 长跑、取消、杀父进程、多 Agent 切换缺少统一验收；Android phantom process killer；PID 不隔离（guest 可见同 UID 宿主进程） |
| 2. 文件系统语义 | 较强 | `tools/proot-fixtures/syscall_matrix.c` 覆盖约 58 项：openat/openat2、statx、faccessat、fchmodat、utimensat、truncate、statfs、chown、symlink/readlink、linkat、rename/renameat2、unlinkat、xattr、inotify、chdir/fchdir/getcwd、AF_UNIX bind/connect、SO_PEERCRED；`tmpmanager` 保证 `/tmp` 1777/拒软链/有界清理 | **`/dev/shm`、`/dev/mqueue` 在 Android 宿主不存在，guest `/dev` 直通后也缺失**；`/proc`、`/sys` 直通宿主；`/tmp` 是 rootfs 普通目录非 tmpfs；共享存储 FUSE 上 `flock` 不可用、无硬链接，SELinux 下 `linkat` 回退成复制；`/workspace` 在共享存储时可能继承大小写不敏感等 FUSE 语义 |
| 3. TTY / PTY | 主路径已具备 | `rust/pty`：`IUTF8`、关闭 `IXON/IXOFF`、`TIOCSWINSZ`、像素尺寸；`rust/session` 多 pane 会话宿主、resize 触发 `SIGWINCH`；`SessionService` 前台保活 | 没有自动化的 job control 验收：Ctrl+C/Ctrl+Z、`fg/bg/jobs`、控制终端/前台进程组、`TIOCSPGRP`、vim/htop/less 全屏 TUI；PRoot 嵌套 ptrace 使 `gdb/strace` 不可用 |
| 4. 网络与 DNS | 基本走宿主内核 | 不虚拟网络栈；`EnvSelfHeal.ensureDnsFiles` 维护 `resolv.conf/hosts`；`SO_PEERCRED` 在 syscall 矩阵；`AF_UNIX` bind/connect 路径翻译；`zdhttp` 已替换 OkHttp | 无 `systemd-resolved`/`nss-resolve`，只能读 `resolv.conf`；真机各网络环境（Wi-Fi/蜂窝/代理/无网）与 CA 信任矩阵未系统化；隐私 DNS/DoH 不保证；**不需要也不应该自研 TCP/IP 栈** |
| 5. ABI 与运行时 | 核心透传，工作正常 | `futex/epoll/mmap/eventfd/timerfd` 由宿主内核直接处理；32→64、syscall ABI 已适配；Node/Python/Rust/uv pip 有真实安装路径 | 非 root 无 user namespace，bubblewrap 起不来：Codex 已用 `codex --no-daemon` 规避（`AppState.kt:317-320`）；无嵌套 ptrace，`gdb/strace/perf` 不可用；无真实 `setuid/capabilities`，guest root = App 沙箱 UID |
| 6. 资源与系统信息 | **最弱** | 无；`ProotLauncher`/`prootrules` 把 `/proc`、`/sys`、`/dev` 直接绑定并直通 | `uname` / `/proc/version` 暴露 Android 内核；rootfs 构建脚本未统一设定 `/etc/hostname`（`acpfs` 测试夹具用的是 `debian`），且 `hostname`/`uname.nodename` 仍取宿主；`/proc/meminfo`、`/proc/stat`、`/proc/uptime` 是宿主值；`/proc/sys/kernel/*` 在非 root 下不可读；无 cgroup/namespace 视角；`df` 反映分区而非 App 配额 |
| 7. 生命周期与后台服务 | 部分 / 有硬边界 | `SessionService`：`specialUse` 前台服务 + `START_STICKY` + `PARTIAL_WAKE_LOCK` 带空闲释放；单会话模型；`--kill-on-exit` 清 guest 进程；`Hermes` 安装已带 `--no-gateway-service`（`ops.rs:572`） | 无 systemd/init，`systemctl`、Debian maintainer script 里的服务启动会失败；Hermes gateway 需手工 `hermes gateway run`；App 被杀/强行停止会带走会话；无跨重启 durable daemon；Android Doze/phantom killer 影响长跑 |

### 真机探测补充

`adb shell`（UID 2000，非 App 域）实测：

- `uname -a`：`Linux localhost 5.15.194-android13-8-... aarch64 Toybox`
- `/proc/meminfo`：`MemTotal: 11406764 kB`（整机约 10.9 GiB，而非单 App 预算）
- `/proc/cpuinfo`：8 个 processor；`/proc/stat`、`/proc/loadavg`、`/proc/uptime` 可读
- `/proc/sys/kernel/hostname`、`/proc/sys/kernel/ostype`、`/proc/sys/kernel/osrelease`：shell 读取 `Permission denied`
- `/dev/shm`、`/dev/mqueue`：`No such file or directory`
- `/dev/pts`、`/dev/fd -> /proc/self/fd` 存在

> 注意：`adb shell` 是 shell UID/SELinux 域，不等于 App 的 `untrusted_app` 域。真正落地前必须在 App 进程内再探一次（部分 `/proc` 文件对 App 可能同样拒绝或更严格）。

补充（2026-12-20 真机包列表）：已安装 Gemini（`com.google.android.apps.bard`）、NotebookLM（`com.google.android.apps.labs.language.tailwind`）、Drive（`com.google.android.apps.docs`）、GMS、Google App；VPN 类应用 `com.wrongchao.v2vpn` 存在，当前可见 `tun0` 接口。说明 Google 账号与 App 基础具备，Gemini/NotebookLM/Drive 的间歇性更像 VPN/路由/DNS/QUIC 路径问题，不是缺装 App。终端侧应重点验证：`zhengdao-term` 是否被 VPN 分应用路由纳入、guest 静态 `resolv.conf`（当前写死国内两路 + 国外两路 DNS）是否应跟随当前 VPN 的 DNS 列表、以及长连接重试。

---

## 3. 重点缺口与利弊权衡

### G1（P0）真实 Agent 保真度验收基线

**现状**：已有 Hermes `--no-gateway-service`、`UV_LINK_MODE=copy`、共享缓存不挂 uv 等 workaround，但没有把它们固化成“保真度回归矩阵”；台账 §6.5 也仍挂着真实 ACP Agent 联调和旧 Hermes journal/lock。

**范围（已确认）**：首批只覆盖 **Hermes + DSH**。国外 Agent（Codex / Claude Code / 其他 ACP）不纳入必测；Google AGY 只做“有合规可用账号时”的可选安装/启动探针（用户已有 Google 账号，手机已装 Gemini/NotebookLM/Drive，但 AGY 的地区资格仍由 Google 账号关联国家决定），不做地区绕过，也不作为验收硬门。

**做法**：

- 在真机（及可用的 Android 模拟器/ARM Linux CI）跑脚本化场景：
  - 安装/升级/卸载：Hermes、DSH；
  - 启动与交互：登录界面/TUI、窗口 resize、Ctrl+C、Ctrl+Z + `fg`、关闭 pane；
  - 子进程：启动 shell/工具链、杀父进程、超时取消、`--kill-on-exit` 后无孤儿；
  - 文件：在 `/root`、`/workspace`（共享存储）、`/tmp` 下读写、rename、软链、硬链接、文件锁；
  - 长跑：30–60 分钟、重复安装/更新、断网/恢复、切后台/锁屏、重建会话；
  - 记录：退出码、PTY 输出、RSS/fd/僵尸数、session 恢复情况；不依赖真实模型 API，可用 mock/local endpoint 或 `--help`/登录中止路径。

**利**：直接对应“Agent 能不能活”；能区分“该修语义”还是“该写进硬边界”；投入低（2–4 天），风险最低。  
**弊**：只暴露问题、不直接修；真机自动化需要脚本与 ADB 稳定性。  
**结论：先做。**

### G2（P0）guest 系统信息最小一致性

**现状**：`/proc`、`/sys`、`/dev` 直通（`rust/proot/src/path.rs`、`rust/core/src/prootrules.rs`），`/etc/hostname` 与 UTS 身份不一致；`MemTotal` 是整机。Codex 的 `--no-daemon` 与 `/proc/sys/kernel/overflowuid` 读不到有关，但根因是 user namespace 不可用，不是单靠伪造文件能解决的。

**建议的最小范围**：

1. `uname` 只统一 `nodename`（与 guest `/etc/hostname` 同源），保留真实 `release/version/machine`；同时虚拟 `/proc/sys/kernel/hostname` 为同值。**不要伪造 Debian 内核版本**，否则会干扰 glibc/Node/工具的内核特性探测。
2. `/proc/meminfo`：只重定向这个精确路径到生成文件；`/proc/self/*`、`/proc/<pid>/*`、`/proc/net/*` 全部保持直通。数值口径**已确认取保守运行预算**，对应现有的双 pane 分屏模式（`rust/session/src/model.rs`：`MAX_PANES = 2`，主 pane + 至多一个副 pane；每个 pane 独立 PTY 与 proot 进程，共享同一 rootfs/home）：
   - V1 建议：**按每 pane** `MemTotal = clamp(host_total / 12, 512 MiB, 1024 MiB)`（12GB 机约 1GiB/pane，8GB 机约 682MiB/pane，6GB 机约 512MiB/pane），两 pane 合计不超过 2GiB；`SwapTotal = 0`，`MemFree/MemAvailable` 按同比例给出且互不打脸；
   - 因为每个 pane 有自己的 proot 进程，`MemTotal` 应按 pane 生成独立合成文件（通过启动参数/环境变量传预算），不要让两个 pane 都看到同一个大数；
   - 不展示整机 11.4GB；用 Hermes + DSH 双开实测 RSS/是否被 LMK 杀后再调上下限；
   - `memoryClass` 是 Java heap 上限、不等于 native RSS 硬上限，只作参考，不直接当 `MemTotal`。
3. `/proc/cpuinfo`、`/proc/stat`：CPU 型号/核数与宿主一致，`sched_getaffinity` 也由内核按 cpuset 返回；**暂不伪造**，只补探测与文档。
4. 只做精确白名单重定向（`/proc/meminfo`、`/proc/sys/kernel/hostname` 等），不在用户态实现 procfs；不移植 LXCFS。

**利**：用很小改动消除最明显的“Android 马脚”，降低 Agent 误判。  
**弊**：伪造系统文件有被工具反向探测/缓存的风险；`meminfo` 口径需要产品决策；必须加 golden + 变异测试，防止改坏 `/proc/self`。  
**结论：先做 `nodename` 一致 + 一个 `/proc/meminfo` 原型；`release/version` 保持真实并写入边界。**

### G3（P1）`/dev/shm` 与 POSIX IPC

**现状**：宿主 Android 无 `/dev/shm`、`/dev/mqueue`；guest 绑 `/dev` 后也没有。可能影响 Python `multiprocessing`/`shm_open`、部分 Node/Electron/测试框架与共享内存库。

**做法**：在 rootfs 内建受管目录（例如 `rootfs/run/zd-shm`，`1777`、拒软链），在 `-b /dev` 之后追加更具体 bind 到 `/dev/shm`；沿用 `tmpmanager` 思路做清理；`/dev/mqueue` 可先文档化或同样给空目录（无 POSIX mqueue 内核支持时不要假装可用）。用 `shm_open` C 夹具 + Python `multiprocessing` 验收。

**利**：补齐常见 Linux 程序预期；风险低、成本小（1–2 天）。  
**弊**：不是 tmpfs（落盘、受 rootfs 配额限制）；需要确认 PRoot bind 顺序覆盖 `/dev/shm` 生效。

### G4（P1）PTY job control、inotify、flock 边界

- **PTY**：补自动化夹具：`SIGINT`、`SIGTSTP`/`fg/bg`、前台进程组、`SIGWINCH`、raw mode、全屏 TUI。风险低，属于“已有能力补验收”。
- **inotify**：现有夹具只验证“能收到 MODIFY”，未验证 bind/软链别名下事件里的 `name`/路径是否是 guest 视角。Vite/nodemon/Agent 文件监听可能踩到，值得补。
- **`flock`**：私有存储（ext4/f2fs）可用；共享存储（`/storage/emulated/0` FUSE）返回 `ENOSYS`。现有代码已让 uv 缓存回私有存储（`ProotLauncher.kt:481,582-584`），应把“哪些路径可用文件锁、哪些不可用”写进能力表和预检，不要试图在 PRoot 里伪造 flock。
- **硬链接**：SELinux 拒绝 `linkat` 时只能 copy fallback，inode 语义丢失；`UV_LINK_MODE=copy` 是正确适配，不是 bug。

### G5（P1）systemd / 后台服务

**现状**：PRoot 没有 init/systemd；Hermes gateway 安装已跳过 service，提示手工 `hermes gateway run`。Debian 包的 `postinst` 可能调用 `systemctl`/`invoke-rc.d`。

**已确认**：常驻 Agent 不是刚需（通常用完就关 App）。近期**不做 supervisor**，只做能力声明、安装时提示和手工启动说明；等以后真有常驻需求再单独立项。

- 不伪造 `systemctl` 成功——会让包管理器以为服务已启动，后续更难排查；
- 先做“能力声明 + 安装前提示 + 失败可读信息”：明确 `systemd=unsupported`，建议手工启动；
- 若未来真实 Agent 需要常驻 gateway，再考虑在 `rust/session` 做**轻量服务监督器**（manifest、重启、日志、随会话退出/按需保活），不要叫 systemd、不要兼容 unit 语法。成本 5–8 天，且受 Android 生命周期影响。

### G6（P1）Android 生命周期与进程限制

**现状**：`SessionService` 已用 `specialUse` 前台服务、`START_STICKY`、`WakeLock`（10 分钟无增长释放，防 6 小时上限）和单会话模型；但 App 强行停止/被系统回收仍会带走 guest，Android 12+ 还有 phantom process killer。

**做法**：长跑测试里监控子进程数量、异常 CPU、被杀原因；把“锁屏/切后台/Doze/重建/强停”结果写进验收表；必要时对多子进程 Agent 做并发上限与提示。不要把前台服务宣传成“永不被杀”。

### G7（P2）`/tmp`、`/run`、`/workspace` FUSE 语义

- `/tmp` 已有完整管理（真实目录、`1777`、拒软链、7 天/256MiB/4096 项上限、启动清理），不是 tmpfs；可接受，文档写明“重启后可能保留、受配额管理、容量不可与内存等价”。
- `/run` 目前只是 rootfs 普通目录，非 tmpfs；确保存在且可写即可，不建议为了“像”去挂不可用的 tmpfs。
- `/workspace` 指向公共存储时，大小写、硬链接、`flock`、原子 rename 语义与私有 ext4/f2fs 不同；对 Agent 建议把仓库和缓存放私有存储，公共存储只做交换区。若未来要改，需权衡用户可见性与文件管理器访问便利。

---

## 4. 推荐开工顺序

### 阶段 0：基线与探针（1–2 天，不改行为）

1. 在 App 进程内（不是 `adb shell`）跑一次保真度探针，记录：`uname`、`hostname`、`/etc/hostname`、`/proc/meminfo`、`/proc/cpuinfo`、`/proc/stat`、`/dev/shm`、`/tmp`、`/run`、`flock`（私有 vs 公共存储）、`linkat`、`inotify` 路径、`systemctl` 存在性。
2. 把 G1 的 Agent 场景脚本化，先跑出“当前基线通过/失败清单”，不急着修。
3. 在 `docs/FEATURE-LEDGER.md` 挂一笔“Linux Runtime Fidelity 基线”，把本文件作为子文档（先不动 ledger，避免和当前 WIP 冲突）。

### 阶段 1：最小可见身份修正（3–5 天）

- `uname.nodename` / `/proc/sys/kernel/hostname` 与 `/etc/hostname` 同源；
- `/proc/meminfo` 精确白名单重定向原型 + 产品口径确认；
- 单元测试 + syscall 矩阵不回归 + 变异测试（去掉重定向必须红）；
- 文档明确：`release/version`、PID 视图、`/proc/sys/kernel/*` 可读性是 Android 边界。

### 阶段 2：文件系统与 PTY 边角（3–5 天）

- `/dev/shm` 受管 bind + C/Python 夹具；
- PTY job control（Ctrl+C/Ctrl+Z/fg/bg/SIGWINCH）自动化；
- inotify 事件路径、flock 私有/公共存储能力表；
- PTY/Agent TUI 场景并入 G1 长跑。

### 阶段 3：生命周期与按需 supervisor（可选）

- 无 systemd 的能力声明、清晰报错；
- 若 G1 证明 Hermes gateway 等常驻服务是刚需，再设计轻量 supervisor；
- Android phantom killer/Doze/强停长跑验收。

### 阶段 4：差分测试与矩阵固化

- 用户态行为：原生 Debian VM 对照；
- 内核相关行为：golden/contract 断言（不强行与真 Debian 比 `uname -r`）；
- 把 G1 场景、syscall 矩阵、PTY、proc 探针纳入 CI（ARM64 Linux）与真机周期回归。

---

## 5. 验收与“变异自证”

每项改动至少满足：

1. `tools/proot-integration-test.sh` 全绿；`cargo test --quiet --locked`（涉及 proot/core）；
2. 真机 App 进程内探针输出符合 contract；无 feeds/无能力时输出明确 `unsupported/absent`，不伪装；
3. 变异测试：
   - 去掉 `uname.nodename` 修正 → hostname 一致性测试红；
   - 去掉 `/proc/meminfo` 重定向 → 测试读到宿主整机内存并红；
   - 去掉 `/dev/shm` bind → `shm_open`/multiprocessing 夹具红；
   - 破坏 inotify 路径翻译 → 事件路径断言红；
   - 去掉 `--no-daemon` 能力判断 → G1 中 bubblewrap 失败被记录而不是静默跳过；
4. 性能/资源：会话启动、Agent 安装、长跑 RSS/fd/僵尸数不退化；不新增主线程阻塞。

---

## 6. 明确不做 / 先不做

- 不在用户态实现 TCP/IP、DNS 解析器、`futex/epoll/mmap`；
- 不移植 LXCFS/FUSE 全量 procfs；只做精确文件重定向；
- 不伪造内核 `release/version`、不假装 user namespace/bwrap 可用、不假装 `gdb/strace` 可用；
- 不伪造 systemd/`systemctl` 成功；不承诺 App 永不被杀；
- 不为单个 Agent 写私有补丁：所有 workaround 必须对应一条通用语义或明确硬边界，并进验收矩阵。

---

## 7. 已确认决策与待办

已确认：

1. `/proc/meminfo` 取**保守运行预算**，按现有双 pane 分屏模式折算（`MAX_PANES=2`，每 pane 独立 PTY/proot，共享 rootfs/home）；V1 按每 pane `clamp(host_total / 12, 512 MiB, 1024 MiB)` 起步，双开 Hermes + DSH 实测再调。
2. **不做常驻 Agent supervisor**；保持手工启动 + 能力声明，systemd 明确标为不支持。
3. 首批验收对象：**Hermes + DSH**；Google AGY 仅做“有合规账号时”的可选能力探针，不绕过地区限制、不作为必测门。

实施后剩余待确认（2026-12-23 核账，原「仍待开工时确认」）：

1. ~~`/proc/meminfo` 初值口径~~ 已按 `clamp(host_total/12, 512 MiB, 1024 MiB)` 落地并真机读到 `proc_mem_total_kb=950563`（见 §9.1）；~~上限/比例已定~~，双开实测微调仍待做（并入 `docs/FEATURE-LEDGER.md` §6.5 A10）。
2. AGY 的“合规可用账号”是否具备仍待确认；没有就不纳入自动验收，只保留安装/启动探针。

---

## 8. 现状适配版开工清单

按 `zhengdao-term` 当前真实形态裁剪，不照搬通用 Linux 主机假设：

- **并发规模**：两个窗口就是现有的双 pane 分屏模式（`rust/session/src/model.rs` 的 `MAX_PANES = 2`，主 pane + 副 pane；每 pane 独立 PTY 与 proot，共享 rootfs/home），**不需要新增窗口功能**。内存保真按每 pane 折算：初值 `512 MiB–1024 MiB/pane`，双开 Hermes + DSH 实测决定最终值，两 pane 合计不超过 2GiB。
- **必测 Agent**：Hermes、DSH。AGY 仅在“账号地区合规 + VPN 通路正常”时做可选探针；Codex / Claude Code 不列入必测。
- **服务模型**：不做 systemd / supervisor；Hermes gateway 继续手工 `hermes gateway run`；用完即关 App 是正常路径，只验收“正常关闭/取消/杀进程无残留”，不承诺跨重启常驻。
- **网络与 VPN**：guest 静态 `resolv.conf` 改为可跟随当前活动网络 DNS（优先 VPN DNS，再保留兜底）；启动探针检查 `zhengdao-term` 是否被 VPN 分应用路由覆盖。VPN 自身不稳定和 Google 地区资格不算终端保真度缺陷。
- **文件落点**：仓库、缓存、uv/npm/pip 工作目录优先放私有 `/root`（App 私有存储）；`/workspace`（公共存储 FUSE）只做交换区，并在文档/提示中标注 `flock`、硬链接、大小写语义限制。
- **不碰的边界**：Android 内核身份、无 user namespace、无嵌套 ptrace、无真 root、无 systemd、无内核级 `/proc`/`/sys` 隔离——明确写能力边界，不伪造成功。

开工顺序保持：**阶段 0 探针与 Hermes+DSH 基线 → 阶段 1 hostname/`meminfo`/动态 DNS → 阶段 2 `/dev/shm` + PTY job control + inotify/flock 能力表 → 其余按实测决定。**

---

## 9. 2026-12-22 加固落地状态（P0/P1 已完成项、边界与待真机项）

本节记录本轮已落代码与自动化回归的部分，避免把“已写能力表/测试”误认为“Android 真机全量已验证”。

### 9.1 G2 guest 系统信息最小一致性 ✅ 已落地

- `rust/core/src/guest_identity.rs`：固定 guest 主机名 `zhengdao`；启动时生成 `rootfs/run/zd-proc/hostname`（0444）与 `run/zd-proc/meminfo`（0444，`MemTotal = clamp(host MemTotal/12, 512 MiB, 1 GiB)`、`SwapTotal/SwapFree=0`、`MemFree/MemAvailable/Cached/Buffers` 自洽），并同步 `rootfs/etc/hostname`；返回精确 bind 参数 `-b <hostfile>:/proc/meminfo`、`-b <hostfile>:/proc/sys/kernel/hostname`（比默认 `/proc` 直通前缀更长而生效，`/proc/self/*`、`/proc/<pid>/*`、`/proc/net/*` 不受影响）。
- `runtime_launch.rs` 与 `acpsession.rs` 均接入；`ops.rs` 的 guest 环境追加 `ZD_GUEST_HOSTNAME=zhengdao`（共 14 项）；`rust/proot/src/tracer.rs` 伪 root 下拦截 `uname(160)` 退出写回 `nodename`，并模拟 `sethostname(161)` / `setdomainname(162)` 成功且不改宿主 UTS；`release/version/machine` 保持真实内核值。
- `rust/core/assets/zdcap.sh` 作为 guest 能力探针写入 `/usr/local/bin/zdcap`，输出 `hostname` / `proc_hostname` / `proc_mem_total_kb` / `uname_release` / `uname_machine` / `dev_shm` 与 `/root`、`/workspace` 的 `flock` / `hardlink` 探测结果（只读探测、临时文件自清理）。
- 回归：`guest_identity.rs` 两个单测、`runtime_launch.rs::prepare_launch_writes_profile_cache_and_plan`、`ops.rs::proot_env_has_truecolor`、`fixtures/runtime/launch_plan.golden.json`、`PASS(uname_nodename)` / `PASS(sethostname)` / `PASS(setdomainname)` / `PASS(proc_meminfo)`、脚本 `[5b/7]`。

### 9.2 G3 `/dev/shm` ✅ App 层已落地（见 PROVENANCE #38）

- rootfs 私有盘 `run/zd-shm`（1777、拒软链）更长前缀 bind 覆盖 `/dev/shm`；真机 Python `multiprocessing` 已验证；仍是 rootfs 普通目录而非 tmpfs，受 rootfs 配额限制。`/dev/mqueue` 不伪造（宿主内核无 POSIX mqueue 支持）。

### 9.3 G4 PTY job control / inotify / flock 边界（自动化已补，真机 TUI 仍需验收）

- **PTY**：`rust/session/src/host.rs` 新增 `interactive_ctrl_c_and_background_job_control_survive_pty`（`sh -i` 经真实 PTY 发送 Ctrl+C，校验前台 `sleep` 被 SIGINT 打断且 shell 恢复、后台 `sleep &` 可由 `jobs` 列出并在退出时回收）；`natural_exit_reaps_same_pgrp_background_child` 覆盖 shell 正常退出后同进程组后台残留清理。`Ctrl+Z`/`fg/bg`/`TIOCSPGRP` 与 vim/htop/less 全屏 TUI 仍归真机手验。
- **inotify**：`syscall_matrix.c::test_inotify` 新增目录 watch 经 bind 别名与软链别名同时写入的 `name=from-b.txt` 断言（`PASS(inotify_alias_name)`）。
- **文件锁/硬链接能力表**（不伪造，供 Agent 与故障排查参考）：

| 路径 | 文件系统语义 | `flock` | 硬链接 | 建议 |
|---|---|---|---|---|
| `/root`（App 私有 `filesDir/home`） | ext4/f2fs | 可用 | 实测回退为独立复制（inode 不共享） | 仓库、缓存、uv/npm/pip 工作目录、锁文件 |
| `/workspace`、`/sdcard`（共享存储） | Android MediaProvider FUSE | 不可用（返回 `ENOSYS`） | 回退为独立复制（inode 不共享） | 只做交换区；不建仓库/锁/数据库 |
| rootfs `/tmp`、`/run` | rootfs 私有盘普通目录 | 可用 | 实测回退为独立复制（inode 不共享） | 受 `tmpmanager` 配额/7 天清理；非 tmpfs，勿假设掉电即清 |
| `/dev/shm` | rootfs 私有盘普通目录 bind | 可用 | 实测回退为独立复制（inode 不共享） | 支撑 `shm_open`/Python `SharedMemory`；非 tmpfs |
| `/opt/zhengdao`（Download/证道） | 共享存储 FUSE | 不可用 | 回退为独立复制（inode 不共享） | 只读分发/导出；安装写入需回退复制 |

- **真机实测校正（2026-12-22，PGT-AN10 / Android 17）**：`flock` 仅私有路径（`/root`、`/tmp`、`/dev/shm`）可用，`/workspace` 返回 `Function not implemented`（`ENOSYS`）。硬链接在 `/root`、`/tmp`、`/dev/shm`、`/workspace` 四处实测均为不同 inode、`nlink=1`（例：`/root/za` inode `3531276` vs `/root/zb` inode `3530706`）；原因是 App 启动始终带 `--link2symlink`，`rust/proot/src/tracer.rs` 的 `NR_LINKAT` 对普通文件统一走 `LinkFallback` 独立复制，叠加 Android SELinux 拒绝宿主 `linkat`，并非只有共享存储才回退。因此**不要承诺任何路径的硬链接 inode 语义**（`uv`/npm/pip 等需按 copy 模式处理）；`LinkFallback` 保留临时文件 + 不覆盖发布语义，但编辑副本不会反映到另一副本。仓库、缓存、锁文件仍放 `/root`（依赖 `flock`、`fsync`、rename，不依赖硬链）。

- **SELinux / Android 新版本沙箱硬边界**：无 user namespace / PID namespace，guest 与 App 同 UID 同内核；`/proc`、`/sys` 除白名单精确 bind 外直通；`/dev` 为直通视图、非 root 不能创建设备节点；`ptrace` attach/嵌套（`gdb`/`strace`）不可用；无真 root/capabilities；Android 12+ phantom process killer、Doze、强行停止与生命周期杀进程只能真机长跑验收，不承诺 App 永不被杀。

### 9.4 稳定性与自动化回归 ✅ 本地/CI 已固化

- `rust/session/tests/soak.rs`：24 轮 spawn/read/exit 的 fd/线程增长 ≤1；2000 行×约 100B 大输出 + 4KiB 输出队列尾部 `SOAK-END` 保留；副 pane 8 次 split/close 后宿主 fd/线程回落；`#[ignore] soak_sustained_spawn_exit_fd_thread_rss_stable` 200 轮（fd/线程增长 ≤1、VmRSS 增长 ≤64 MiB）由 CI 显式 `--ignored` 步骤执行。
- VT：多码点 grapheme（ZWJ 家庭/国旗/肤色/键帽）单格与折行、孤立 ZWJ/行首肤色修饰丢弃、120×40 随机 grapheme fuzz（不 panic + 每行 cell 宽度和与 styles 长度恒等列宽）、2048 列宽屏回滚按 `MAX_TRANSCRIPT_CELLS = 256Ki` 单元格预算收紧（`DEFAULT_TRANSCRIPT_ROWS` 等行数上限仍作入口钳制）。
- `tools/proot-integration-test.sh`：`[5b/7]` 增加 `zdcap` 身份/proc 预算断言；`syscall_matrix.c` 增加 `uname`/`sethostname`/`setdomainname`/`/proc/meminfo` 与 inotify 别名事件断言；CI `proot-integration-arm64` 继续跑完整脚本。

### 9.5 真机验收记录与剩余边界（2026-12-22）

- **已执行验收**：本轮改动已用 NDK r27 重建 `libzd_jni.so` / `libzd_proot.so` 并同步 `PROVENANCE.md §4` 与 `ProotBinaries.PINNED`；CI run `51074877254` 的 `build`、`proot-integration-arm64` 均 success。PGT-AN10（Android 17 / API 37）覆盖安装 release APK 实测：提示符 `root@zhengdao`；`/etc/hostname`、`/proc/sys/kernel/hostname`、`uname -n` 均为 `zhengdao`；`zdcap` 输出身份/proc/能力；真实 PTY `Ctrl+C` 立即打断 `sleep 30` 并返回 `RC:130`；`sleep 30 &`/`jobs`/`kill %1` 作业控制正常。详见 `docs/FEATURE-LEDGER.md` §6.20。
- **后台生命周期与进程回收边界（同机实测）**：该机 `settings_enable_monitor_phantom_procs=false`、未设置 `max_phantom_processes`，且 `com.example.zhengdao.term` 已在 `deviceidle` 电池优化白名单；实测切后台后 FGS 进程与 proot/bash 子进程存活 20+ 分钟（app `oom_score_adj=200`）。但 phantom process killer 在这台设备上是关闭的，**不能代表默认开启该限制的 Android 12+ 机型**，需另机或在开启状态下另做长跑验收。会话/PTY 位于 App 进程内：强行停止、系统回收或覆盖安装会同时杀掉 guest 进程，内存会话**不可恢复**；`START_STICKY` 重建时若无会话会主动 `stopSelf`（防止僵尸通知），不会假装恢复，重新打开只能新建会话。WakeLock 连续 10 分钟无 CPU 活动会释放，Doze 下网络仍依赖电池优化白名单；不承诺 App 永不被杀。
- **仍待设备验收**：`Ctrl+Z`/`fg`/`bg` 与 vim/htop/less 全屏 TUI；双开/多会话 RSS 与 LMK；开启 phantom process killer 后的长跑。