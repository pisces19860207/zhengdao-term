# zd_sv / vseat Rust 化剩余模块清单（蓝总管工作台账，2026-12-31）

> 性质：蓝总管按 `docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md` 的模块表与已批 M2 gate 整理的工作清单，**不是新的 gate 批准，也不修改已批准设计/草案**。
> 目的：把 M3–M6 里设计表没有显式列全的 C 模块登记出来，避免“只剩两刀”的错觉；模块归属需作者在下一版设计修订中确认。
> 基线：`feat/zd-vseat-rustify-phase3-20261231 @ b983ff32a3b7297b34731e8b36093245682e21a0`；C 源 `tools/zd-sv/zd_sv.c` **9,530 行**；`libzd_sv.so` 仍是 C 产物。

## 1. 当前进度（截至 2026-12-31 22:11）

| 阶段 | 状态 | 说明 |
|---|---|---|
| M1 / Phase1 | 完成 | `vseat-host` → `rust/zd_vseat`（host 侧）；`zd_sv_launch` Rust 等价；差分底座；QA `libzd_sv_launch.so` 为 Rust 中间产物（E4 不继承） |
| M2a | 完成、用户批准 | `zd_sv::policy` + `zd_sv::util` 决策层迁移；175 例真机 C/Rust 差分、55 项 M2 决策映射；M2b 43 项并入 M3 gate |
| M2b | 并入 M3 | 43 项行为/接线（fd 虚拟视图/变体路径/magic reopen 等）留到 `zd_sv::resolve` 与后续 |
| M3 | **PARTIAL** | 环境已解阻；C 基线实测 `PATH_OK 114`、`PATHFUZZ 950`、`POLICY 98`；**`zd_sv::resolve` 尚未迁移**，Rust 路径门禁 NOT_RUN |
| M4 | 未开始 | exec/ELF（原设计）+ 设计表未列出的依赖模块（见 §3） |
| 虚席 guest 桥 | **未开始、原设计 M 表未单列** | 仍是 `zd_sv.c:2713-4309` C；M1 只收编了 host 侧 `zd_vseat` |
| M5 | 完成（2027-01-01，仅 QA 候选；见 `docs/ZD-VSEAT-RUSTIFY-PHASE5-20270101.md`） | 分发表/信号/filter/init + 未列出的收尾模块全量 Rust 迁移；纯 Rust `libzd_sv.so`（943,392 B / `53681f13…9313`）真机两臂 gate 通过并替换 QA；§3 gate 口径未改 |
| M6 | 未开始 | C 从 APK 构建移除、生产注入链（优先 SECCOMP_RET_USER_NOTIF 监督进程，备选 Rust 静态引擎）、新候选重建/真机/重新预注册/重跑 E4/用户验收 |

M3 gate（已批口径）：`smoke-pathfuzz.sh` 950 + `PATH_OK` **114**（C 实测基线；设计旧载 113，按实测锁 114）+ `smoke-policy.sh` 98（含 M2b 43 GLUE）在 **Rust 路径全量行为同读数**。

## 2. 已迁移/已处理（避免重复劳动）

- `zd_sv.c:1213-1394` policy → `rust/zd_sv/src/policy.rs`（M2a）。
- `zd_sv.c:935-1123` 词法/内部 fd → `rust/zd_sv/src/util.rs`（M2a）；`proc_lex_trim_dots` M1 已示范。
- `zd_sv.c:6465-6583` fd 隔离尾段中 `close_range_skip_internal`/`getdents64_filter` 已在 M2a 迁移/差分（详见 Phase2 报告）；剩余收尾仍按 M5 复核。
- `zd_sv_launch.c`（16 行）→ `rust/zd_sv_launch`（M1）；C 文件仅留作 oracle/历史。
- `vseat-host`（host，ldisc/seat/output/panes/unix/suite）→ `rust/zd_vseat`（M1）；**注意这只是虚席 host 侧**。

## 3. 剩余 C 模块清单（按 `zd_sv.c` 行号；含设计 M 表未列项）

| 模块/区间 | 行号（基线 9,530 行） | 目标 Rust 归属（设计） | 当前状态 / 归属建议 |
|---|---|---|---|
| ABI/结构/常量/共享页布局 | 1–579 | `zd_sv`（与 `zd_vseat::seat` 共享常量） | 共享头 `zd_vseat_seat.h` 为 C/Rust oracle；Rust 侧已部分镜像；最终按 M6 收口 |
| 全局状态/exec 缓冲 | 581–926 | `zd_sv::state` | **未迁移、原 M 表未单列**；建议并入 M5 或单列 |
| trampoline/syscall 门 | 844–933 | `zd_sv::tramp` | **未迁移、原 M 表未单列**；建议 M5 前段 |
| 字符串/词法/内部 fd 工具 | 935–1123 | `zd_sv::util` | **M2a 已迁**（M2a 证据保留） |
| 诊断统计 | 1130–1212 | `zd_sv::stats` | **未迁移、原 M 表未单列**；建议并入 M5 |
| `/proc`、`/sys` 只读策略 | 1213–1394 | `zd_sv::policy` | **M2a 已迁** |
| 路径解析/挂载边界/proc fd 虚拟视图 | 1395–2653（含 2003–2305） | `zd_sv::resolve` | **M3 当前目标，未迁移**；Rust 三套件门禁未达 |
| 用户指针安全拷贝 | 2654–2712、4500–4547 | `zd_sv::userptr` | **未迁移、原 M 表未单列**；建议并入 M4（exec 依赖） |
| **虚席 guest 桥**（canonical/VMIN/VTIME/VEOF、read/write/ppoll/epoll/ioctl、/dev/tty、/dev/pts/0、fake stat、vseat_init） | **2713–4309** | `zd_sv::vseat`（guest 侧；host 在 `zd_vseat`） | **未迁移、原 M 表未单列；这是“虚席还有一次”的 C 本体**；建议单列 **M4.5（M5a）**，或并入 M5 且必须单独行为 gate |
| fake-root 虚拟身份 | 4310–4499 | `zd_sv::identity` | **未迁移、原 M 表未单列**；建议并入 M4/M5 之一并登记 |
| ELF exec / 映射管理 / exec 栈与信号 | 4562–6068 | `zd_sv::exec` | 未迁移；原设计 M4 |
| vfork/clone 兼容 | 6069–6183 | `zd_sv::exec` | 未迁移；原设计 M4 |
| AF_UNIX 翻译/硬链兜底 | 6185–6464 | `zd_sv::unixsock` | **未迁移、原 M 表未单列**；建议并入 M4/M5 并登记 |
| fd 隔离收尾 | 6465–6583 | `zd_sv::util` | M2a 已迁/已差分；M5 复核有无剩余 |
| 热路径 v2 快速通道 | 6584–6738 | `zd_sv::fastpath` | **未迁移、原 M 表未单列**；建议并入 M5 |
| syscall trap 分发表（79/78 项） | 6739–9020 | `zd_sv::dispatch` | 未迁移；原设计 M5；这是 C→Rust 的最硬一块 |
| SIGSYS 分发/rt_sigreturn 清洗 | 9021–9201 | `zd_sv::signal` | 未迁移；原设计 M5 |
| seccomp filter 安装 | 9202–9353 | `zd_sv::filter` | 未迁移；原设计 M5 |
| 构造器 `zdsv_init` | 9354–9530 | `zd_sv::init` | 未迁移；原设计 M5（读 `ZD_SV_ROOT`/`ZD_SV_BINDS`/`ZD_SV_STATS`，fail-closed） |

**结论**：设计表的 M3/M4/M5 只覆盖了主要大块；**虚席 guest 桥（2713–4309）和 state/tramp/stats/userptr/identity/unixsock/fastpath 等并未显式列入里程碑**。M3 之后至少还有 **M4、M5 两刀 + 虚席 guest 一刀（M4.5/M5a）**，加上未归属模块，不能报“只剩两次”。

## 4. 建议的后续里程碑（待作者形成设计修订，不自行生效）

| 里程碑 | 建议内容 | Gate 建议 |
|---|---|---|
| M3（当前） | `zd_sv::resolve`（含 proc fd 虚拟视图）+ 桥接真实 Rust 路径 | `PATHFUZZ 950` + `PATH_OK 114` + `POLICY 98`（含 43 GLUE）Rust 路径同读数 |
| M4 | exec/ELF + vfork + userptr + identity + unixsock（或拆 M4a/M4b） | EXEC_OK 44 + 畸形 ELF 19 + exec/信号回归；补 smoke 行为 |
| M4.5 / M5a | **虚席 guest 桥** `zd_sv::vseat`（2713–4309） | 虚席既有 suite/探针 + smoke-policy/paths 中相关行为 Rust 同读数 |
| M5 | dispatch/signal/filter/init + state/tramp/stats/fastpath 收尾；Rust `libzd_sv.so` 替换 QA | `run-probe.sh` 全量固定硬门；C 降 oracle；新候选重建/真机 |
| M6 | C 从 APK 构建移除；生产注入链定型（LD_PRELOAD 不默认；优先 SECCOMP_RET_USER_NOTIF 监督进程，备选 Rust 静态引擎）；新候选重建、真机、重新预注册、重跑 E4、用户验收 | E4 新预注册 + 独立复审 + 生产前清单；`ENGINE_LEGACY` 切换需用户明确批准 |

## 5. 当前体积变化（Rust 化中间产物，截至 2026-12-31 22:11）

> APK 未重打；以下为 `jniLibs`/库文件字节对比（old = E4 v2 的旧 C 候选，new = Phase1/Phase2 中间产物；未改 `libzd_sv.so`/proot）。

| 产物 | old | new | 变化 |
|---|---:|---:|---:|
| QA `libzd_sv_launch.so` | C 6,496 B | Rust **272,208 B**（`caeb44bb…`） | **+265,712 B（约 41.9×）** |
| 生产 `libzd_jni.so` | 14,226,592 B | 14,225,520 B（`6dac61a0…`） | −1,072 B |
| QA `libzd_jni.so` | 14,063,864 B | 14,062,912 B（`862848ae…`） | −952 B |
| QA `libzd_sv.so` | 133,312 B | 133,312 B（`f66a21dc…`） | 0（仍 C） |
| `libzd_proot.so` | 785,960 B | 785,960 B（`c6571196…`） | 0 |
| QA 四库未压缩合计（含 path 10,096） | 14,213,768 B | 14,478,528 B | **+264,760 B** |

- APK：旧 E4 R8 包 11,604,248 B / debug 42,032,338 B（历史报告值；当前工作树未重打/旧包已清理，无法给新 APK 体积）；**新 APK 尚未构建，实际压缩后增量未测**，不能把 +264,760 B 当 APK 增量结论。
- Rust launcher 变大是因为 Rust std/运行时进入了一个原本 16 行 C 的启动器；后续可通过 no_std/LTO/strip 等优化评估（非本清单执行项）。在最终候选前必须重新测 APK 大小/首启/内存。
- 本清单不改变生产默认 ENGINE_LEGACY、版本、PINNED、`libzd_sv`、旧候选 E4 v2 结论；生产仍 proot+内核 PTY、NO-GO。
