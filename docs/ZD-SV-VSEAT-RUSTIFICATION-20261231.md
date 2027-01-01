# zd_sv / vseat Rust 化设计与差分计划（第一阶段，2026-12-31）

> **状态：Phase 1（M1）本阶段交付完成（2026-12-31，见 `docs/ZD-VSEAT-RUSTIFY-PHASE1-20261231.md` 首行 DONE）；M5 本阶段交付完成（2027-01-01，见 `docs/ZD-VSEAT-RUSTIFY-PHASE5-20270101.md` 首行 DONE）；M6a 中间候选完成（2027-01-01，见 `docs/ZD-VSEAT-RUSTIFY-PHASE6-20270101.md` 首行 PARTIAL：§7 选型 C=静态内嵌启动器落地、APK 构建路径去 C、QA `libzd_sv_launch.so` 替换为内嵌引擎版；真机 vseat 49/51，seat_lost/b4_seat_lost_rw 两例 FAIL 根因未定案已记录排查；QA 候选 APK 构建被锁 NOT_RUN）；整体 Rust 化未完成——生产 `ENGINE_LEGACY` 切换/E4 重跑/契约冻结未做，生产仍 proot+内核 PTY、NO-GO，不可宣称虚径/虚席已 Rust 化或可替换生产 C 版。** M1→M2 衔接：M2（policy/util 迁移 + policy 差分）见 §6 里程碑表，入口为 `rust/zd_sv` 的 `policy`/`util` 模块与 `tools/zd-sv/diff` 差分框架。本文不改变"替换/淘汰 C 版"口径；不改变 `docs/ZD-SV-CONTRACT.md` 冻结契约、E4 v1/v2 报告与预注册、生产默认 `ENGINE_LEGACY`、`versionCode`/`versionName`、`libzd_proot.so`/PINNED。
>
> 基线：`feat/zd-vseat-e4-ab-v2-20261231 @ 15c53d0c41359ad16e9c1c79c039b3d352babcc9`（E4 v2 收口）；Phase 1 工作分支 `feat/zd-vseat-rustify-phase1-20261231`（@ cfcaa69）；Phase 2 工作分支 `feat/zd-vseat-rustify-phase2-20261231`。M1 交付行号基于该基线的 `tools/zd-sv/zd_sv.c`（9,530 行），Phase 2 迁移行号同此基线（M2 未改 `zd_sv.c`）。

## 1. 目标与非目标

**目标（本阶段）**
1. 给出 `zd_sv.c` 的模块/入口映射与 Rust crate 目标布局（§2、§4）。
2. vseat-host 生产收编：`tools/zd-sv/vseat-host` → `rust/zd_vseat`，`rust/zdjni` 改依赖正式 crate 路径，不再从 tools 候选路径编入；无 C shim。
3. `zd_sv_launch.c`（16 行）Rust 等价迁移 + 真机差分测试；产出 Rust 构建物与 SHA。
4. 差分/等价门禁底座：launcher oracle 差分框架 + 一个强等价纯函数示范（`proc_lex_trim_dots`）。

**非目标（本阶段明确不做）**
- 不重写 `zd_sv.c` 主库（9,530 行 guest 引擎仍是 C 原型，`libzd_sv.so` 不重建、哈希不变）。
- 不改 E4 报告/预注册/证据、`0124a9f`（prootexec 裁剪分支）、生产默认引擎、版本号、PINNED。
- 不删 tools 原型文件（`zd_sv.c`、smoke、probe、vpath-host/vpath-launch 保持原位）。
- 不跑/不声称新 E4；不重打最终 APK；不 push/merge/tag/发版。

## 2. `zd_sv.c` 模块/入口映射（行号为基线快照）

| 模块 | 行号范围 | 关键入口 | Rust 化目标 crate（后续阶段） |
|---|---|---|---|
| ABI 结构与常量、共享页布局、静态断言 | 1–579 | `zd_vseat_seat.h` 同源常量（termios/c_cc/EOF 偏移）、`zd_vseat_statx`/`stat` ABI 断言 | `zd_sv`（与 `zd_vseat::seat` 共享常量单一真理源） |
| 全局状态与 exec 缓冲 | 581–926 | `g_vseat`、`g_binds`、`g_exec_*`、`g_exec_lock_owner`/`g_exec_kill_owner`、`g_random` | `zd_sv::state` |
| trampoline 与 syscall 门 | 844–933 | `zdsv_tramp_entry`、`gate6`/`gate5` | `zd_sv::tramp`（aarch64 asm/unsafe 边界） |
| 字符串/词法/内部 fd 工具 | 935–1123 | `zslen`/`zscpy`/`zlex_norm`、`is_internal_fd`、`zclaim_internal_fd_raw`、`match_bind` | `zd_sv::util`（**`proc_lex_trim_dots` 本阶段已示范迁移**，见 §7） |
| 诊断统计 | 1130–1212 | `stats_emit`（`ZD_SV_STATS=1`） | `zd_sv::stats` |
| `/proc`、`/sys` 只读策略 | 1213–1394 | `proc_self_subpath_allowed`、`proc_suffix_allowed`、`sys_suffix_allowed`、`policy_check_resolved`、`open_flags_need_write`、`policy_guest_path_protected` | `zd_sv::policy` |
| 路径解析与挂载边界 | 1395–2653 | `resolve_abs_ex`（逐组件+symlink+bind 最长前缀）、`open_pinned_final`/`open_final_atomic`（最终组件 pin）、`resolve_at_*` 族、`resolve_rooted_ex`（openat2 BENEATH/IN_ROOT）、guest `/proc/self/fd/<n>` 虚拟视图（2003–2305） | `zd_sv::resolve`（最大单块，约 1,260 行） |
| 用户指针安全拷贝 | 2654–2712、4500–4547 | `zdsv_user_read`/`zdsv_user_write`/`zdsv_user_strcpy`/`zdsv_copy_user_vec`（process_vm_readv/writev） | `zd_sv::userptr` |
| T35 A 虚席 guest 桥 | 2713–4309 | `vseat_read_core`（canonical/VMIN/VTIME/VEOF）、`vseat_handle_read`/`write`、`vseat_handle_ppoll_syscall`/`epoll`、`vseat_handle_ioctl`（含 TIOCGSID/TIOCSCTTY，4077）、`vseat_open_seat_stream`（`/dev/tty`、`/dev/pts/0` 虚拟流重开，4066）、`vseat_fill_fake_stat`、`vseat_init`（3934） | `zd_sv::vseat`（guest 侧；host 侧在 `zd_vseat`） |
| fake-root 虚拟身份 | 4310–4499 | `identity_getresx`、`identity_fixup_stat_result`、`identity_validate_setgroups`/`capset`、`identity_getsockopt`、`identity_fstat_guest` | `zd_sv::identity` |
| ELF exec 与映射管理 | 4562–5330 | `parse_elf_fd`/`map_parsed_elf`、`scan_self_maps`、`snapshot_base_maps`、`reclaim_guest_anon_mappings`、`exec_lock_*`、`terminate_other_threads` | `zd_sv::exec` |
| exec 栈构造与信号语义 | 5326–6068 | `read_shebang`、`refresh_exec_random`（AT_RANDOM）、`check_exec_permission_fd`、`do_execve_fd`、`zd_close_cloexec_fds`、`zd_reset_guest_signals`、`zd_exec_success_trampoline` | `zd_sv::exec` |
| vfork/clone 兼容 | 6069–6183 | `emulate_vfork_clone` | `zd_sv::exec` |
| AF_UNIX 翻译与硬链兜底 | 6185–6464 | `translate_unix_sockaddr`、`unix_*_to_guest`、`copy_link_fallback`（linkat SELinux 复制兜底） | `zd_sv::unixsock` |
| fd 隔离收尾 | 6465–6583 | `close_range_skip_internal`、`getdents64_filter` | `zd_sv::util` |
| 热路径 v2 快速通道 | 6584–6738 | `zd_fast_open_simple`/`stat_simple`/`readlink_simple` | `zd_sv::fastpath` |
| **syscall trap 分发表** | 6739–9020 | `handle_syscall`（巨型 switch，约 2,280 行；trap 列表 79 项/aarch64 编进 78 项） | 拆 `zd_sv::dispatch`（按 §2 子模块逐族搬迁） |
| SIGSYS 分发与 rt_sigreturn 清洗 | 9021–9201 | `dispatch_guest_sigsys`、`zdsv_sanitize_rt_sigreturn`、`zdsv_sigreturn_fail_closed` | `zd_sv::signal` |
| seccomp filter 安装 | 9202–9353 | `install_filter`（BPF，fail-closed KILL_PROCESS） | `zd_sv::filter` |
| 构造器 | 9354–9530 | `zdsv_init`（读 `ZD_SV_ROOT`/`ZD_SV_BINDS`/`ZD_SV_STATS`，fail-closed） | `zd_sv::init` |

## 3. host 侧三 crate 职责边界（现状，与 C 原型的关系）

| crate | 现位置 | 职责 | 与 C 的关系 |
|---|---|---|---|
| `zd_vseat`（原 vseat-host） | 本阶段起 `rust/zd_vseat` | 虚席 **host** 侧行规程（`ldisc.rs`）、共享页 seat 编解码（`seat.rs`）、输出队列（`output.rs`）、pane 管理（`panes.rs`）、会话 spawn/信号/resize（`unix.rs`）、探针套件（`suite.rs`） | guest 侧对等物是 `zd_sv.c` 2713–4309 的 seat 桥；两侧通过 `zd_vseat_seat.h` 定义的共享页（fd 198）交互，本 crate 无 C shim |
| `zd_vpath_launch` | `tools/zd-sv/vpath-launch`（本阶段不动） | 虚径**启动规划**纯库：把生产 `runtime_launch`/`prootrules`/`guest_identity`/`tmpmanager` 语义翻译为 `LaunchPlan`；值进值出，不启动进程 | 消费方是 `zd_sv.c` 构造器解析的 `ZD_SV_ROOT`/`ZD_SV_BINDS`（bind 字节上限 1023 对齐） |
| `zd_vpath_host` | `tools/zd-sv/vpath-host`（本阶段不动） | 虚径生产等价**会话宿主候选**（P0-3）：复用 `zd_pty` 的单 pane 会话生命周期（读线程/回收线程/退出码语义与生产 `rust/session` 一致） | 不直接依赖 C；launcher 经 `plan_launch` 产出 |

## 4. Rust crate 目标布局与构建约束

```
rust/
├── zdjni/            # 统一 JNI 桥（libzd_jni.so）；本阶段起依赖 zd_vseat = path("../zd_vseat")
├── zd_vseat/         # [本阶段迁入] 虚席 host（lib zd_vseat + bin zd_vseat_host 套件入口）
├── zd_sv_launch/     # [本阶段新增] zd_sv_launch.c 的 Rust 等价启动器（独立 bin，不编入 libzd_jni.so）
├── zd_sv/            # [本阶段新增·最小] guest 引擎 Rust 底座 crate；本阶段仅迁入 proc_lex_trim_dots
│                     #   纯函数 + 差分基线；后续阶段按 §2 映射逐族搬迁
├── core|scene3d|vt|pty|probe|session|proot   # 既有生产 crate，不动
tools/zd-sv/         # C 原型与探针全部原位保留（oracle，只读使用）
```

**构建/ABI 约束（全 crate 适用）**
- 工具链：NDK `27.2.12479018`，`aarch64-linux-android` target，`cargo build --release --locked --offline`。
- 16KB 页对齐：`RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"`；产物 `PT_LOAD.p_align >= 0x4000` 必须实测核对。
- 零第三方 crate（与 vseat-host 现状一致）：FFI 直连 bionic/libc 符号；`unsafe` 只允许在 `check-unsafe.py` ALLOWED_PREFIXES 登记的薄封装文件内且逐处带 `// SAFETY:`。
- 源码指纹：`rust/zdjni/build.rs` 与 `tools/check-security-gates.py`、`.github/workflows/ci.yml` 三处口径必须一致；依赖路径变更后生产+QA `libzd_jni.so` 必须重编并同步 `PROVENANCE.md` §4。
- feature 加性：`zdjni` 保留 `legacy-pty`（默认）与 `vseat-qa`；`zd_vseat` 为无条件依赖（现状即如此），QA 构建仍用 `--no-default-features --features vseat-qa`。

## 5. 差分/等价门禁方案（C oracle vs Rust）

**原则**：C 原型在冻结契约下是 oracle；任何 Rust 迁移先锁契约（输入→输出/errno/副作用），再跑同输入差分；差分不可达的矩阵明确标 NOT_RUN，不伪称等价。

1. **launcher 差分（本阶段落地）**：C `zd_sv_launch` 与 Rust `zd_sv_launch` 同机（真机 aarch64 shell 域）同输入逐例对比：exit code、stdout/stderr 逐字节。用例：无参（usage/exit 2）、缺目标（perror/exit 127）、exec 成功（透传退出码）、argv 透传（`$0`/参数序）、`execv` 失败错误串一致性。脚本 `tools/zd-sv/diff/run-launch-diff.sh`，无设备时明确 NOT_RUN。
2. **纯函数差分示范（本阶段落地）**：`proc_lex_trim_dots`（`zd_sv.c:2103`，词法折叠 `.`/重复斜杠/尾随斜杠，不折叠 `..`、不解析 symlink）。C 侧用 NDK 编译最小驱动（从 `zd_sv.c` 提取同一函数文本，不做语义改写）；Rust 侧 `rust/zd_sv` 同名移植 + 同语料差分（驱动脚本 `tools/zd-sv/diff/run-lextrim-diff.sh`）。语料覆盖：`.`、`..`、`//`、尾斜杠、混合、超长、空串。
3. **共享页契约差分（已有底座，延续）**：`zd_vseat_seat.h` 布局常量在 C（`_Static_assert`）与 `zd_vseat::seat`（编译期/单测断言）双侧锁死；EOF seq/ack、termios 往返已有 suite 用例（B1/B2/B3），后续 guest 引擎搬迁沿用同一套件回归。
4. **大模块搬迁门槛（后续阶段）**：每族（§2 表）搬迁需 a) 对应 smoke/probe 标记在真机全绿（C 与 Rust 同标记），b) 差分语料文件入库可重复，c) `handle_syscall` 分发表逐项核对（trap 79 项清单逐一登记 Rust 侧归宿）。

## 6. 里程碑与替换 cutover（按"替换/淘汰 C 版"口径）

**总口径**：本阶段的最终目标是**替换/淘汰 C 版 `zd_sv` 与 C guest 层**，以新的 Rust 生产实现为终态；C `zd_sv.c`/`zd_vseat_seat.h` 在迁移期保留仅作 oracle 与冻结契约参照（差分基线），其代码头与共享布局**不等于最终生产接口**。不以"保留 C 版作生产保底"为设计前提；在 §6 替换链完成之前，不得宣称"虚径/虚席已 Rust 化"或"已可替换 C 版 zd_sv"。

| 里程碑 | 内容 | cutover（进入下一阶段）条件 |
|---|---|---|
| M1（本阶段） | zd_vseat 生产收编；launcher Rust 等价候选（QA `libzd_sv_launch.so` 替换为 Rust 构建，标注"中间候选，E4 不继承"）；差分底座 + lex-trim 示范 | 生产+QA `libzd_jni.so` 重编、门禁全绿、launcher 差分真机通过 |
| M2 | `zd_sv::policy` + `zd_sv::util`（词法/内部 fd）整体搬迁，policy smoke 差分 —— **已按用户批准修订**：M2a（policy/util 决策层）已完成/通过；M2b（43 项 GLUE 行为/接线）并入 M3 附加验收（见下方 §6 修订记录） | `smoke-policy.sh` 98 项在 Rust 路径同读数（原文保留为历史；批准后 M2b 部分并入 M3 gate：M3 必须取得该 98 项在 Rust 路径全量行为同读数） |
| M3 | `zd_sv::resolve`（路径解析/openat2）搬迁：C 引擎 + Rust resolve 混合构建（`ZD_RESOLVE_RUST`，C oracle 区改名 `*_oracle_c` 保留编译） | pathfuzz 950 语料 + PATH_OK **114** 项同读数（实测基线；113 为旧载，保留历史见下方修订记录）+ **追加**（M2b 并入）：`smoke-policy.sh` 98 项在 Rust 路径全量行为同读数 |
| M4 | `zd_sv::exec` + ELF loader 搬迁 | EXEC_OK 44 项 + 畸形 ELF 19 项同读数；exec/信号回归标记复现 |
| M5（C 降为 oracle） | 分发表/信号/filter/init 收口；**Rust 版 `libzd_sv.so` 重建并替换 QA 产物**；全部 run-probe.sh 固定硬门在 Rust 产物复现；另立候选、按 §7 重新冻结契约 | 自此 `zd_sv.c` 降为只读 oracle，不再产出构建产物；Rust 版成为唯一编译入库的虚径 guest 引擎 |
| M6（生产 cutover，C 从构建移除） | 按 §7 选定的 Rust 生产注入/启动链替换 QA→生产链；C `zd_sv.c`/`zd_sv_launch.c`/构建脚本从 APK 构建路径移除（`tools/zd-sv` 源码保留为 oracle/档案）；`ENGINE_LEGACY` 切换需用户明确放开 | 新候选完整重建 + 真机验证 + 重新预注册重跑 E4 通过 + 用户验收 |

**§6 修订记录（2026-12-31，用户批准生效；原 gate 原文保留在表中作历史）**：
- 用户于 M3 任务单首段批准 `docs/ZD-VSEAT-RUSTIFY-PHASE2-M2GATE-AMENDMENT-20261231.md`（草案状态改为"已获用户批准并生效"）：**M2a（policy/util 决策层）通过；M2b（43 项 GLUE 行为/接线）并入 M3 gate，M3 必须在 Rust 路径上取得 `smoke-policy.sh` 98 项全量行为同读数**。
- 原 M2 gate 句子（`smoke-policy.sh` 98 项在 Rust 路径同读数）未删：作为历史保留在 M2 行 cutover 栏，并注明批准后的归属（M2b 部分并入 M3）。
- M2b 43 项明细与依据见该草案 §5 与 `tools/zd-sv/diff/smoke-policy-mapping.txt`（CLASS=GLUE 的 43 行）。

**§6 修订记录（2026-12-31，M3 复工实测校正）**：
- M3 行 gate 的 `PATH_OK 113` 系文档旧载；2026-12-31 在真机（AD3J023824001723，rootfs 13.8）用 **C 基线** 实测 `smoke-paths.sh` 为 `PATH_OK=114`（证据 `tools/zd-sv/diff/evidence/m3_c_baseline_app_result.txt`，SHA-256 `38bf0e5d…b1f0`）。按用户 M3 复工单要求：M3 行改为 `PATH_OK 114` 作为实测基线，113 旧载保留在本修订记录中；后续 Rust 路径同读数以 114 为准（不得以"114 对 113"含糊带过）。

**替换后的新候选验证流程（M5/M6 均适用，旧 E4 v2 只对旧 C 候选有效、不继承）**：
1. 从当阶段分支新建候选分支与工作树，全量重建 Rust 产物（NDK r27.2、`--release --locked --offline`、16KB RUSTFLAGS），登记字节/SHA-256/PT_LOAD 对齐/导出符号；
2. 真机重跑 `tools/zd-sv/probe/run-probe.sh` 全量固定硬门（28 项标记 + `ALL_EXIT_OK`、`PROBE_DONE`），负例证明测试有牙；
3. 重新预注册（A/B 臂、判据、停查条件写入新 PREREG 文档），对新候选重跑 E4 级 A/B 对比并出独立报告；
4. 全部通过后按用户约定验收、提交；发版/默认切换仍需用户明确指令。

## 7. Rust 生产注入/启动链设计论证（替换 LD_PRELOAD 原型通道）

C 原型的"启动器 + `LD_PRELOAD=<libzd_sv.so>` + 进程内 SIGSYS trap"是**原型通道，不是必然生产形态**。生产 Rust 链按以下取舍决定（M6 决策点，M2–M5 搬迁的引擎内核在三个选项间共用）：

| 选项 | 形态 | 论证 | 结论 |
|---|---|---|---|
| A（原型通道） | `LD_PRELOAD` + 进程内 `SECCOMP_RET_TRAP+SIGSYS` | 依赖 preload 注入与 guest env 过滤；同进程同地址空间信任模型（契约 §1 明示"不是安全沙箱"）；launcher 必须先于 guest exec | **不作为终态生产接口**；仅迁移期差分通道 |
| B（推荐目标） | **`SECCOMP_RET_USER_NOTIF` 监督进程**：Rust 会话宿主 spawn guest 时挂 user-notify filter，路径/exec 翻译在监督进程完成（`SECCOMP_IOCTL_NOTIF_RECV/SEND` + `ADDFD`） | 无 LD_PRELOAD、无注入顺序依赖；监督进程与 guest 进程隔离，可演进为真实边界；`rust/probe` 已探测 `no_new_privs`+user-notify+ADDFD 能力（P0）；PID/fd 借助 pidfd_getfd 已有契约 | M6 首选；前置 PoC：exec 拦截覆盖面（execve/execveat/AT_EMPTY_PATH）、翻译延迟、`ADDFD` 在 App 域真机可用性 |
| C（过渡备选） | Rust 引擎静态编入启动器二进制（构造器自装 filter，进程内 SIGSYS，无 preload） | 保留原 SIGSYS 语义与已验证 trap 路径，同时消灭 LD_PRELOAD 注入通道；单进程信任模型与契约口径一致 | B 的 PoC 未通过时的 M6 备选；不改变"替换 C 版"的终态 |

**分块替换时点**：M2–M5 逐族搬迁 guest 引擎（§2 映射）；M5 完成 Rust `libzd_sv.so` 候选并**替换 QA 产物中的 C 版**；M6 完成生产链替换并**从 APK 构建路径移除 C 产物**（`tools/zd-sv` 源码保留为 oracle/档案，不参与构建）。`zd_sv_launch` 的 Rust 等价件自 M1 起即为 QA 侧唯一候选构建。

## 8. 共享契约头 parity 与第一方声明门禁

- **共享头 oracle**：`tools/zd-sv/zd_vseat_seat.h` 是 C/Rust 共用契约的唯一真源。Rust 侧镜像在 `rust/zd_vseat/src/seat.rs`：常量（MAGIC `ZDVSEAT1`/VERSION 1/PAGE_SIZE 4096/FD 198/TTY_*/ST_DEV 0x5a/ST_INO 1）、offset 表（MAGIC 0 … PENDING_LEN 156、CONTROL_END 160）、尺寸（TERMIOS 36/WINSIZE 8/EOF_FIELDS 8）、c_cc 索引（VINTR 0 … VEOL2 16）、termios flag（ICRNL 0x100 … IEXTEN 0x8000）逐项对齐；编译期断言（`const _: () = assert!(…)`）逐条镜像 C `_Static_assert`（termios/winsize/host-pid/page 布局）；parity 测试 `zd_vseat_seat_h_parity` 固化全表。**未经 C/Rust 双侧同步与测试通过，不得改魔数/版本/布局/偏移/大小；C 头变更必须同提交同步 Rust 并更新 parity 测试。**
- **声明头**：本阶段新增/改写的文件（`rust/zd_vseat`、`rust/zd_sv_launch`、`rust/zd_sv`、`tools/zd-sv/diff/**`）均带"独立开发声明"头；`zd_sv.c:1-19` 的原型边界说明逐条落入 `rust/zd_sv/src/lib.rs` 模块文档（fail-closed、trap 清单、clone3/vfork、exec/线程清理、-ENOSYS 兜底、set_robust_list no-op 等），不得只搬函数丢边界。
- **声明门禁**：`bash tools/zd-sv/check-declarations.sh` 须通过并记录 `ZD_SV_DECLARATIONS_OK files=N`；vseat-host 搬出 tools 后 N 变小属预期，不算失败、不绕过；`build-proto.sh`/`probe/build-probe.sh` 开头 fail-fast 调用保持不变。
- **入口/ABI 映射**：C 入口（`zdsv_init` 构造器、`sigsys_handler`、`install_filter` BPF、seat fd 198 共享页结构、`zdsv_tramp_entry` trampoline）与调用方、初始化失败语义（`_exit(127)`/`SECCOMP_RET_KILL_PROCESS` fail-closed）已在 §2 表逐项登记迁移目标 crate/模块；各阶段的差分门必须同时覆盖行为与初始化失败语义，不得只做行为测试。

## 9. 本阶段实际落地清单（随实现回填）

- [x] 设计与差分计划（本文，按"替换/淘汰 C 版"口径）。
- [x] `rust/zd_vseat`：vseat-host 迁入，包名 `zd_vseat`（lib），套件 bin 名保持 `zd_vseat_host`；模块与行为不变；`rust/zdjni` 改依赖正式路径。
- [x] `rust/zd_sv_launch`：launcher Rust 等价；契约 = `argc<2` → stderr `usage: %s <guest-path> [args...]` + exit 2；`execv(argv[1], &argv[1])`；失败 `perror("zd_sv_launch: execv")` + exit 127；C 版保留为差分 oracle（非生产保底）。
- [x] `rust/zd_sv`：`proc_lex_trim_dots` 纯函数移植 + 单测；差分驱动与 C 驱动脚本。
- [x] `tools/zd-sv/diff/`：launcher/lex-trim 真机差分脚本（无设备时 NOT_RUN）。
- [x] 门禁同步：`build.rs`、`check-security-gates.py`、`ci.yml`、`check-unsafe.py`、`docs/UNSAFE-AUDIT.md`、`build-probe.sh` 的 HOST_CRATE 路径、`PROVENANCE.md` §2/§3/§4。
- [x] 共享头 parity：`seat.rs` 逐项镜像 `zd_vseat_seat.h` + 编译期断言 + `zd_vseat_seat_h_parity` 测试。
- [x] 生产+QA `libzd_jni.so` 重编（NDK r27.2，--release --locked，16KB RUSTFLAGS）并同步 §4 哈希；QA `libzd_sv_launch.so` 替换为 Rust 构建（标注"中间候选，E4 不继承"），`libzd_sv.so` 不重建。

## 10. 边界重申

本阶段结束时：`zd_sv.c` guest 引擎仍为 C（9,530 行原样，按 §6 时序在 M5/M6 替换与移除）；Rust 侧只有 host 收编 + launcher 等价候选 + 1 个纯函数；虚径/虚席 **未** Rust 化完成，未产出"最终候选"，E4 v2 结论未被触碰；所有 Rust QA 产物均为**中间态**，不继承 E4 v2 结论，不得用于生产默认链路声明；在 §6 替换链（重建→真机→重新预注册→重跑 E4）完成之前，不宣称"虚径/虚席已 Rust 化"或"已可替换 C 版 zd_sv"。
