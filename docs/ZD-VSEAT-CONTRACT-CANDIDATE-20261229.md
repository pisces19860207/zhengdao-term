# 证道·虚席 T35 A 扩展契约候选（2026-12-29，独立 review F1–F9 修订、复核阻断二次修订、parity P0 最小包、P0-5 split 双 pane/双 seat 最小包及 P0-S closeout 复审收口与 `restart_pane` 候选）

状态：候选，未冻结（在批次 4 独立复审通过候选基线 `6d335f705fadac31870dda01cf4b311e997e3ece` 上追加 parity P0 最小包：host 组级清理/reaper、默认 termios 对齐生产 IUTF8/IXON/IXOFF、UTF-8 码点擦除、`TCFLSH`/`TCSBRK`/`TCXONC`/`TIOCINQ`、guest `O_NONBLOCK` 与 `poll`/`epoll` 共享页 EOF 可见性、生产等价 256 KiB 有界输出队列；并在 parity P0 最终 HEAD `016e825d85fd9de00875b0371f1560a63cdeac5c` 上追加 P0-5 split 双 pane/双 seat 最小包：host 侧 `PaneManager` 最多 2 pane、独立 backend/seat 页/行规程/输出队列/生命周期、按 pane 路由与失败语义、reaper 线程创建失败欠账修复，详见 §9 与 `docs/ZD-VSEAT-T35A-P0S-SPLIT-20261230.md`。并在 P0-5 最终 HEAD `e893b0b20245f3861b1db64ef849f4ad5422754a` 上追加 P0-S closeout：关闭态 `ManagerClosed`、`try_take_output` 显式 `TakeResult`、`next_id` 溢出前移、resize 先校验后写/失败回滚、测试 nit 与 `restart_pane` 候选 host 语义（详见 §9.4 与 `docs/ZD-VSEAT-T35A-P0S-CLOSEOUT-20261230.md`）。当前 arm64 Android App 域官方探针 51 项用例全 PASS（既有 49 项保留 ＋ 新增 `p0s_closeout_guards`、`p0s_restart_pane`）、Android arm64 host 单测 53 passed（Windows 45 ＋ Unix-only 8）、Windows host 单测 45 passed；前置 reaper 失败注入、P0-S 与 P0-S closeout 单文件变异均完成红绿闭环；仍为候选，待蓝总管复验与作者之外独立 reviewer 复审；`restart_pane` 仅 host 候选核心语义已补，生产 `SessionHost`/JNI 接线、生产 `LaunchSpec` 字段映射、生产接入/E4/内核 PTY 等价均未做）

本文是 `zd_sv` 用户态终端扩展（`zd_vseat`）的契约候选，不是冻结记录，不创建 tag，不合并 `proto/zd-sv`，也不修改或替换既有非 PTY 冻结契约。批次 4 的 F1–F9 及复核阻断二次修订证据保留在 `docs/ZD-VSEAT-T35A-BATCH4-20261229.md`（其基线 `6d335f70…` 已由作者之外独立 reviewer 复审通过）；本版 parity P0 追加的代码、回归、探针与变异证据见 `docs/ZD-VSEAT-PARITY-P0-20261229.md`、`%TEMP%\zd_vseat_t35a_parity_p0_final_out\app_result.txt` 与 `%TEMP%\zd_vseat_t35a_parity_p0_final.log`；本版 P0-5 追加的代码、双 pane 契约与证据见 §9、`docs/ZD-VSEAT-T35A-P0S-SPLIT-20261230.md`；P0-S closeout 的代码、复审收口、`restart_pane` 候选语义与证据见 §9.4、`docs/ZD-VSEAT-T35A-P0S-CLOSEOUT-20261230.md`。本文仍不把未验证项写成“已实现且有证据”；生产接入/E4、packet/modem/termios2 与完整 POSIX 矩阵仍为未做，P0-S closeout 已补 `restart_pane` 候选 host 核心语义（生产 `SessionHost`/JNI 接线与 `LaunchSpec` 字段映射仍为未做），多窗口/超过 2 个 pane 仍为未做。

## 1. 适用基线与冻结契约关系

- 历史基线：`b0a5b921ac9cde09f8a846b02950fe3fea8d22f9`（T35 A 第二批验收后）；批次 3 冻结前边界收口的被审提交为 `916a26b4bff39afe7eee7622d0944cf1b67c9b8f`（独立 review 判定退回，不能冻结）。
- 批次 4 候选从 `916a26b4bff39afe7eee7622d0944cf1b67c9b8f` 新建独立工作树／分支修改，只本地追加提交（本轮代码/测试/探针提交 `e5605f200ad7d869acfe24ab3198efa0b3241c1a`，仅本地），不新建 tag、不合并 `main`／`proto/zd-sv`，不移交冻结。
- parity P0 追加从批次 4 最终 HEAD `6d335f705fadac31870dda01cf4b311e997e3ece` 新建独立工作树 `wt-zd-vseat-t35a-parity-p0`／分支 `feat/zd-vseat-t35a-parity-p0-20261229`，只本地提交；不改 batch4/审计/主 checkout 工作树、`proto/zd-sv`、冻结 `docs/ZD-SV-CONTRACT.md` 或 tag `accept/20261228/zd-sv-contract`（仍指向 `d5e7ffc6…`）。
- 原非 PTY 冻结对象保持不变：`proto/zd-sv` 为 `d5e7ffc6…`，冻结 tag `accept/20261228/zd-sv-contract` 及其对象、`docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md` 均未改动。
- 关系：`zd_sv` 继续是冻结的 C 版系统调用虚拟化原型；`zd_vseat` 是其上的用户态终端 seat／行规程扩展，由 host `zd_vseat_host` + guest 侧 `libzd_sv.so`（`tools/zd-sv/zd_sv.c`）共同实现。这是 `zd_sv` 的用户态终端扩展，不替换、不修改原冻结对象；是否冻结、何时冻结由后续验收单决定。
- 命名：新代码、二进制、标记、文档统一使用 `zd_vseat`／`ZD_VSEAT_*`／`vseat-host`／`zd_vseat_host`；冻结 C 版 `zd_sv`／`libzd_sv.so`／`ZD_SV_*` 仅按原技术名保留作 oracle。

## 2. 进程与通道架构

- **host**：`tools/zd-sv/vseat-host/src/`，入口 `zd_vseat_host`。创建 memfd 共享页（失败回退文件）并映射 `MAP_SHARED`，创建 `UnixStream::pair()`（master／slave），在 guest 监听线程读取 guest 输出，将行规程回显与输出交给观察端。
- **guest**：通过 `--launcher`/`--preload` 启动 `libzd_sv.so`，fd 0/1/2 指向 socketpair slave；启动桥固定号 198（`ZD_VSEAT_FD=198`）只在启动瞬间存在，`vseat_init()` 在任何 guest 代码前把 seat fd 迁入内部保护域（首选 ≥2048 的空闲号），关闭 198 并删除环境变量；`close_range`、`fcntl`、`dup`、`fstat`、目录枚举和 exec CLOEXEC 扫描均跳过内部 fd。
- **内部 fd 与普通 fd≥900（F3）**：内部 fd 由 `ZD_INTERNAL_FD_MIN=2048` 分配并以精确身份集合 `is_internal_fd(fd)`（rootfd、seat_fd、bind fds 的实际编号）识别，不再按 `fd >= 900` 数值阈值拒绝；普通 guest fd 900／1000 可正常打开、读写、`fstat`、`ioctl`、`readv` 与透传。`vseat_fd_is_seat(fd)` 按启动时从 fd 0 记录的 socket `(st_dev, st_ino)` 身份识别 seat 流，不按 fd 上限扫描；内部 seat fd 的 `close`/`dup`/`dup2`/`dup3`/`fcntl`/`close_range` 保护保留。普通 fd≥900 与未启用 seat 的透传回归见 `b4_fd900_passthrough`（当前 App 域真机真 PASS）。真机复验发现旧基数 900 会与 guest 普通 fd 900 冲突，已改为 2048；`b4_fd900_passthrough` 的 helper fd 迁移与 `b4_echonl` 的 5 字节期望已在真机校正。
- **seat 页**：memfd 4096 字节，含 magic/version/page_size、seqlock、termios、winsize、fg_pgid、flush_seq、host_pid、guest_pid、eof_seq/eof_ack 及 P0 新增 `output_flush_seq/output_flush_ack/drain_seq/drain_ack/output_flow/pending_len`（控制区扩展到 `CONTROL_END=160`）；host 为唯一权威副本，guest 经同一 memfd 映射读写。
- **有界输出队列（P0 对齐生产）**：host `OutputQueue`（`tools/zd-sv/vseat-host/src/output.rs`）对齐生产 `rust/session/src/buffer.rs:14` `DEFAULT_OUTPUT_CAP = 256 * 1024`（源码实测与审计摘要一致，无差异）：`push` 超限 drop-oldest 保留最新尾部（单次 push ≥ cap 直接保留末尾 cap 字节），`clear` 丢弃缓冲但保留 EOF 状态，`mark_eof` 后先返回剩余数据再返回 `Eof`，`take(max, timeout_ms)` 语义同生产（`max==0`→`Timeout`；`timeout_ms<0` 无限等待；`=0` 非阻塞；`>0` 有界等待并在 push/EOF 唤醒）；内存容量有界、不会无声增长或 OOM。`Session::take_output` 暴露同一语义；host 测试和 App 域 `p0_output_queue` 验证。
- **双 pane／双 seat 最小包（P0-5，host 候选，未冻结）**：`tools/zd-sv/vseat-host/src/panes.rs` 提供 `PaneManager<B: PaneBackend>`，对齐生产单窗口“主 pane（固定 `PaneId(1)`）＋最多一个 split pane（`MAX_PANES = 2`，单调分配新 ID、关闭后不复用）”。每个 pane 由独立 `unix::Session` 实现 `PaneBackend`：各自 spawn 独立 guest（各自 `setsid`/session）、独立 `UnixStream` socketpair、独立 memfd seat 共享页（`seat_file` 追加 `.pane<id>` 后缀；空 base 使用 `zd_vseat_pane<id>.bin`）、独立 line discipline/termios/winsize/fg_pgid、独立 `OutputQueue`、独立 reader/diag/reaper 与 shutdown 生命周期。`PaneManager` 只保存可安全共享的进程内元数据（配置克隆、pane 列表、焦点、`next_id`、per-pane 几何）；不共享 termios、行缓冲、输出队列、EOF/flush 状态或进程组清理状态。API 包括 `new`（创建主 pane）、`split_pane`、`restart_pane`、`focus_pane`、`close_pane`（仅可关 split，关主 pane 返回 `CannotCloseMain`，关闭后焦点回主 pane）、`pane`/`pane_mut`、`snapshot`、`write_input`、`resize_pane`、`take_output`/`try_take_output`/`output_bytes`/`wait_output_contains`、`wait_exit`、`shutdown`（幂等关闭全部 pane，Drop 调用）。2026-12-30 P0-S closeout 追加（§9.4）：`shutdown_done` 关闭态守卫（shutdown 后 `split_pane`/`restart_pane` 返回 `ManagerClosed`，不产生新进程/pane）；`try_take_output` 显式返回 `TakeResult::{Data, Timeout, Eof}`；`next_id` 溢出检查前移到 spawn 前；`Session::resize` 先校验 `fg_pgid` 再写 winsize 并在失败时回滚，保证 PaneManager snapshot 与 seat winsize 一致；`restart_pane(id, cmd, args)` 保留 pane ID/几何/焦点，先 shutdown 旧 backend（组杀、回收、join）再以同 id/几何重建新 guest/session/seat，失败时保留已 shutdown 的旧槽位为 dead 占位（alive=false、保留退出状态）并用同 ID 可重试，合法成功返回 `PaneSpawnInfo { pane_id, pid }`。非法/不存在/已关闭 pane、容量超限、重复 ID、关闭态操作均 fail-closed 返回确定错误，不伪造成功。既有 seat 共享页 ABI、guest C 侧 `zd_sv.c`、单 pane `Session` 行为与生产 `rust/` 代码未改；生产 `SessionHost`/JNI/App 接线、`LaunchSpec` 的 `cwd`/`env`/`cell_width`/`cell_height` 字段映射、多窗口、超过 2 个 pane 与真实 App 屏幕 resize 生产接线仍不做（§9.4 NOT_DONE）。**共享页与模块边界**：每 pane 一页独立 `ZDVSEAT1` 共享页，seat 页 ABI 不改；双 pane 编排只在 host 侧 `panes.rs`/`unix.rs` 的 `PaneBackend for Session` 适配层，不进入冻结 `zd_sv.c`/`libzd_sv.so` 的 trap 协议。
- **共享页写者与读者内存序（F1）**：
  - host Rust `SharedSeat::read_field/read_state`：首个 `seq.load(Ordering::Acquire)`（ARM64 `ldar`）→ 逐字节读数据 → `fence(Ordering::Acquire)`（ARM64 `dmb ishld`）→ 第二个 `seq.load(Ordering::Acquire)`（ARM64 `ldar`）→ 比较两次序号；失败最多重试 1024 次后返回 `-EIO`。写者持 `lock`（CAS `AcqRel`）后以 `Relaxed` 存奇数 `seq`，`fence(Ordering::Release)`（ARM64 `dmb ish`）→ 逐字节写 → `fence(Ordering::Release)` → `seq.store(even, Ordering::Release)` / `lock.store(0, Ordering::Release)`（ARM64 `stlr`）。两次读取都建立 acquire 读取顺序，不是仅编译器屏障。
  - guest C `vseat_seat_read_field/write_field`：使用 `__atomic_load_n(..., __ATOMIC_ACQUIRE)`、`__atomic_thread_fence(__ATOMIC_ACQUIRE/RELEASE)`、`__atomic_compare_exchange_n` 与 `__atomic_store_n(..., __ATOMIC_RELEASE)`，在 aarch64 上生成真实硬件屏障（`ldar`/`dmb ishld`/`dmb ish`/`stlr`）。
  - 依据：批次 4 报告 §F1 记录带符号 arm64 host 反汇编（`read_state` 0x5de9c `ldar w9,[x0]` → 数据读取 0x5dea4..0x5e03c → 0x5e040 `dmb ishld` → 0x5e044 `ldar w0,[x0]`；`feed` 内联写路径 0x61f98 `str w11,[x8,#0x10]` 奇 seq 存、0x61fa0 `dmb ish`、0x61fa4..0x61fb8 数据写、0x61fbc `dmb ish`、0x61fc0 `stlr w10,[x12]`、0x61fc4 `stlr wzr,[x13]`）及 guest `libzd_sv.so` 反汇编屏障计数（`dmb ishld=6`、`dmb ish=10`、`ldar=14`、`ldaxr=1`、`stlr=14`、`stlxr=1`）。Unix `seqlock_concurrent_writer_reader_never_torn` 压力测试已在 Android arm64 真机实跑通过（23/23，日志与测试二进制 SHA 见批次 4 报告）；Windows x86 并发测试通过不能替代 ARM64 内存序证据。
- **进程组与会话所有权**（T35 A 第三批对齐单窗口边界，批次 4 修订发布与信号归属）：
  - host `pre_exec` 在 guest 启动前调用 `setsid()`，使初始 guest 成为新会话首进程和进程组首进程：`sid == pgid == pid == guest_pid`，并把该 pid 发布到共享页 `guest_pid`。
  - **发布修复与校验（F8）**：`pre_exec` 发布 `guest_pid`（完整发布时同时发布 `fg_pgid`）失败会让 spawn 失败；父进程在 `Command::spawn` 成功后**无条件**覆写 `guest_pid` 与 `fg_pgid` 并读回校验，两者任一不等于子进程 pid 时 kill/reap 子进程并让 spawn 返回错误，不允许 guest 以 `fg_pgid=0` 启动。回归 `b4_preexec_publish` 覆盖“pre_exec 只发布 guest_pid，父进程修复 fg_pgid”及“页面锁导致 pre_exec 失败、spawn 返回 EBUSY”两条路径（当前 App 域真机 PASS）。
  - 初始 `fg_pgid = guest_pid`。之后前台进程组由 guest `TIOCSPGRP`／`tcsetpgrp` 更新共享页；host 仅按共享页 `fg_pgid` 向 `-fg_pgid` 发 job-control 信号，不以“杀前台组”替代逐信号语义。
  - guest 调用 `setsid()`：在 seat 已配置时固定返回 `-EPERM`，禁止 guest 再建新会话脱离 seat 的会话归属；非 seat 进程保持原有透传行为（批次 4 在 `b4_fd900_passthrough` plain 场景加用例，当前 App 域真机 PASS）。子进程继承父进程的 session／process group（除非 guest 内做普通 `setpgid` 分前台／后台组），不能另建会话。
  - `getsid(pid)`：不设 trap，由真实宿主内核对 guest 返回；初始 guest 因 host `setsid()` 得到 `sid == guest_pid`，子进程继承同一 sid。
  - `tcgetsid(fd)`：seat fd 上经 `TIOCGSID` 返回共享页 `guest_pid`。
  - `TIOCSCTTY`：仅当调用者满足 `pid == pgrp == sid == guest_pid` 时幂等返回 0；其他 guest 进程返回 `-EPERM`。`arg` 被忽略（不实现 `force`/跨会话抢占，F9）。seat 失效时 `TIOCGSID`／`TIOCSCTTY` 返回 `-EIO`（当前 `b4_seat_lost_rw` 真机 PASS）。不实现内核 tty 栈，不改变控制终端状态。
  - `/dev/tty` 与 `/dev/pts/0`：经 `zd_sv` 路径层拦截走 `vseat_open_seat_stream()`，按 `(st_dev, st_ino)` 查找当前 guest 的 seat 流 fd 并 `F_DUPFD`；没有 seat 流 fd 返回 `-ENXIO`，seat 映射失败返回 `-EIO`。只处理 `O_CLOEXEC` 与 `O_DIRECTORY`（后者 `-ENOTDIR`），`O_NONBLOCK` 等其他打开标志被忽略（F9），不是内核控制终端节点。
  - **前台组归属校验与信号边界（F5）**：
    - guest `TIOCSPGRP`：`pgid <= 1` 返回 `-EINVAL`；随后扫描宿主真实 `/proc`（raw gate 系统调用，不受 guest 路径视图影响）确认该进程组至少有一个成员属于当前 guest 会话（`getsid(0)`）。组仅存在于其他会话（含 host／App 进程组）返回 `-EPERM`；不存在返回 `-ESRCH`；只有归属通过才写共享页 `fg_pgid`。扫描路径按 `<pid>/stat` 构造（`vseat_make_pid_stat_rel`），不做错误目录 open。
    - host `Session::feed()` 对 ldisc 产生的每个信号、`Session::resize()` 对 `SIGWINCH`，发送前重新读取共享页 `fg_pgid`，校验 `pgid > 1` 且该进程组至少有一个成员属于 guest 会话（`guest_pid`），校验失败返回 `-ESRCH`（`pgid<=1`）或 `-EPERM`（非 guest 会话／无法确认归属）且不调用 `kill`。`resize()` 仅在 winsize 确实变化时写入新 winsize 并 fresh 读取 `fg_pgid`，随后**无条件**调用 `check_guest_signal_target(fresh)?`（即使 `fresh<=1` 也校验并返回 `-ESRCH`，不再在 `fresh>1` 时才校验），校验通过后才 `kill(-fresh, SIGWINCH)`；winsize 未变化时维持原契约不校验、不发送信号。guest 可直接改共享页，因此 host 不信任 guest 侧检查；测试 canary 使用 `fork()+setpgid(0,0)+pause` 的独立进程组，不依赖 App 域执行系统二进制，并注册 SIGWINCH handler（`_exit(42)`）使泄漏信号可直接观察。
    - 回归 `b4_signals_ownership`：伪造 host canary 进程组、任意大值（`2147480000`）、0、负值（`-7`）均不得收到信号且 `feed`／`resize` 返回错误（`feed` 与 winsize 变化的 `resize` 均分别覆盖；`resize` 用不同 rows/cols 进入变化分支：任意大值 `Err(-1)`，`0`/`-7` `Err(-3)`，canary 仍存活）；合法 guest 进程组可用；guest `TIOCSPGRP` 拒绝 host pid／host pgid／不存在组；guest `TIOCSWINSZ` 遇到外来 `fg_pgid` 返回 `-EPERM` 且 canary 存活；当前 App 域真机批次 4 基线 37 项及 P0 最终 46 项均 PASS）。
- **生产差异（审计结论）**：生产 `zd_pty` 在子进程 `setsid()` 后打开 slave pts（`rust/pty/src/pty.rs:8,292-305`）以获得内核控制终端；`zd_session` 用 `kill(-pid, SIGKILL)` 清理子进程组（`rust/session/src/host.rs:8,269-276,369-405,147-193,228-238`）。`zd_vseat` 不接生产 `zd_pty`/`zd_session`，只对齐单窗口 App 实际依赖的会话首进程与前台组所有权。
- **组级清理与 reaper（P0）**：host 在 `spawn_inner` 失败分支（修复/读线程/reaper 线程创建失败，`unix.rs:838-897`）、`reaper_loop`（`unix.rs:623-667`，`waitid(P_PID, guest_pid, WEXITED|WNOWAIT)` 确认 leader 变僵尸后、`waitpid` 真正回收前清理其余会话成员）、`Session::shutdown()`/`Drop`（`unix.rs:1167-1191,1341-1345`）统一按 `/proc/<pid>/stat` 的 sid 归属调用 `sweep_guest_session`/`signal_guest_session_kill`（`unix.rs:502-621`）：只杀经 `/proc` 证明属于该 guest session（`sid == guest_pid`）的成员及其进程组，不按 host pid/host pgid 或无关组误杀；`shutdown` 幂等并 join reader/diag/reaper 线程。语义对齐生产 `rust/session/src/host.rs` 的组 kill + wait/reap 兜底，但仍不接入生产代码；现有 `b1_crash_reap`/canary 归属测试保持通过。（**订正说明 2026-12-30，P0-5 前置欠账**：其中“reaper 线程创建失败……回收”原表述不准确；该分支原先在 `Builder::spawn` 失败后丢失 `Child`，leader 僵尸未回收。已用 `Arc<Mutex<Option<Child>>>` 保留失败回收权并在 `unix.rs` 增加失败注入回归；详见 `docs/ZD-VSEAT-PARITY-P0-20261229.md` §3.1 订正说明。）

## 3. 共享页 ABI（`tools/zd-sv/zd_vseat_seat.h`）

小端；`magic = "ZDVSEAT1"`、`version = 1`、`page_size = 4096`。C 侧 `_Static_assert` 与 Rust `seat.rs` 单测锁定偏移一致。

| 偏移 | 大小 | 字段 | 说明 |
|---:|---:|---|---|
| 0 | 8 | magic | `ZDVSEAT1` |
| 8 | 4 | version | 1 |
| 12 | 4 | page_size | 4096 |
| 16 | 4 | seq | seqlock 序号，写入中为奇数 |
| 20 | 4 | lock | 写者 CAS 锁（0 空闲，1 占用） |
| 24 | 40 | reserved | 保留清零 |
| 64 | 36 | termios | 4×u32（iflag/oflag/cflag/lflag）+ line u8 + c_cc[19] |
| 104 | 8 | winsize | rows/cols/xpixel/ypixel，各 u16 LE |
| 112 | 4 | fg_pgid | 前台进程组，i32 |
| 116 | 4 | flush_seq | `TCSETSF` 输入冲刷请求计数，u32 |
| 120 | 4 | host_pid | host pid，i32 |
| 124 | 4 | guest_pid | guest 初始会话首／进程组 pid，i32 |
| 128 | 4 | eof_seq | 空缓冲 VEOF 事件发布序号，u32 |
| 132 | 4 | eof_ack | guest 已消费的空缓冲 EOF 计数，u32 |
| 136 | 4 | output_flush_seq | P0 `TCFLSH(TCOFLUSH/TCIOFLUSH)` 输出冲刷请求序号，u32 |
| 140 | 4 | output_flush_ack | host 已清空输出队列/丢弃 socket 缓冲的确认序号，u32 |
| 144 | 4 | drain_seq | P0 `TCSBRK(n>0)` drain 请求序号，u32 |
| 148 | 4 | drain_ack | host 排空 socket 输出后的确认序号，u32 |
| 152 | 4 | output_flow | P0 `TCXONC` 输出流控状态：0 正常，1=`TCOOFF` 暂停读取，u32 |
| 156 | 4 | pending_len | canonical 尚未交付给 guest 的待读字节数（host `feed` 更新；`TCFLSH` 输入冲刷清零），u32 |
| 160 | — | `CONTROL_END` | 控制区结束；160..4096 保留 |

**seqlock 与跨字段读取约束**

- 写者：持有 `lock` 后把 `seq` 置为奇数，逐字节写目标字段，再置为偶数并释放；host 抢锁最多 10000 次，失败 `-EBUSY`；读者：检查 `seq` 为偶，读取后复核同一 `seq` 才接受，host 最多 1024 次重试，失败 `-EIO`。硬件级 Acquire／Release 屏障与第二次 Acquire 验证见 §2 F1 条目。
- 跨字段一致快照：host `read_state()` 一次 seqlock 读 96 字节（偏移 64..159，覆盖 termios/winsize/fg_pgid/flush_seq/host_pid/guest_pid/eof_seq/eof_ack/output_flush_seq/output_flush_ack/drain_seq/drain_ack/output_flow/pending_len，`unix.rs:260-313`）；guest 的 `vseat_seat_read_state()` 一次读 64 字节（偏移 64..127，覆盖 termios 到 guest_pid），**不含** EOF 对及 P0 控制字段；guest 的 `vseat_seat_eof_pending()` 另以一次 `read_field(128, 8)` 读取 `eof_seq`/`eof_ack` 对，P0 控制字段各按需以 `vseat_seat_u32_get/set` 独立 seqlock 读写。各组快照不保证跨组原子；消费者不能假设 termios 与 EOF/控制计数来自同一瞬间。
- **EOF 错误三态（F2）**：`vseat_seat_eof_pending()` 返回 `1`（待处理 EOF 已确认）、`0`（无 EOF）、负 errno（`read_field`/`write_field` 失败，如 `-EBUSY`/`-EIO`）。`vseat_read_core`、canonical 循环及其它调用方遇负 errno 必须返回错误，不能当作“无 EOF”继续等待或丢失空缓冲 VEOF。`vseat_send_fg_signal` 与 `vseat_handle_write` 读取共享页状态失败也 fail-closed 返回错误，后者不跳过 `TOSTOP` 检查。host `Session::feed()` 对每个空缓冲 VEOF 调用 `bump_eof_seq()`，失败向调用方传播，不得丢弃。回归 `b4_eof_ack_fault` 与 `b4_host_eof_publish_fail` 当前 App 域真机 PASS；`b4_eof_ack_fault` 的故障注入是 host 先发布 `eof_seq=1`/`eof_ack=0`（seq 保持偶数）再置位页面 `lock=1`，因此 guest 状态读取与 EOF 字段读取仍可完成、只让 guest 的 `eof_ack` 写失败并要求有界返回 `-EBUSY`。单文件变异（把 `vseat_seat_eof_pending()` 中读/写字段失败的两个错误返回分支都改回 `return 0`，关闭 EOF 错误传播；有效触发点是 ack 写失败分支）使 `b4_eof_ack_fault` 变红（`returns_EBUSY`/`bounded_ms`/`exit0` 断言失败），仅恢复该文件后复绿，证据见批次 4 报告。
- 连续 N 个空缓冲 VEOF 在 guest 尚未读取时，host 每处理一个就 `eof_seq++` 一次，事件按序号保留；guest 每次 `read` 仅将 `eof_ack` 推进 `+1`，因此 N 个事件对应 N 次 0 字节读，不被一次 ack 合并（当前批次 4 `b3_veof_multi` 真机 PASS）。**多线程并发调用 `vseat_seat_eof_pending()` 的 ack 竞争未验证**（两个读者可能读到同一 `seq/ack` 后重复写同一 `ack+1`），不在此候选作并发保证。
- 并发边界：host 单控制线程为正常约定。

## 4. guest 可观察行为矩阵

标记含义：

- **已验（批次 4 App 域真机）**：`6d335f70…` 基线代码在 arm64 Android App 域官方探针通过（`app_result.txt` 37 项用例全 PASS、固定门与 B1–B4 硬门全通过；`%TEMP%\zd_vseat_t35a_parity_p0_baseline_out`）。
- **已验（P0 parity 最终 App 域真机）**：追加 P0 后的最终代码在 arm64 Android App 域官方探针通过 46 项用例（原 37 + P0 9）全 PASS、0 FAIL，B1–B4 与 PARITY_P0 硬门全通过（`%TEMP%\zd_vseat_t35a_parity_p0_final_out\app_result.txt`）。
- **部分**：存在明确边界或只实现部分语义。
- **不支持**：未实现且不得声称。
- **未验证**：无运行时证据或未执行。
- **未决**：待后续单确认。

### 4.1 身份、tty 节点、读写与 ioctl

| 项目 | 结论 | 依据 |
|---|---|---|
| 初始会话／进程组 | 已验（批次 4 App 域真机）：host `setsid()` 后 `pid == pgid == sid == guest_pid`；F8 父进程无条件修复／校验及失败回收 `b4_preexec_publish` PASS | `unix.rs` pre_exec/`spawn_inner`；`b3_session_ctty`、`b4_preexec_publish` 批次 4 读数 |
| `setsid()`（seat 配置） | 已验（批次 4 App 域真机）：guest（含子进程）返回 -1/EPERM | `zd_sv.c` `__NR_setsid` 分支；`b3_session_ctty` |
| `setsid()`（非 seat 透传） | 已验（批次 4 App 域真机）：plain 模式 fork 子进程调用 `setsid` 成功 | `b4_fd900_passthrough` plain 场景；`zd_sv.c` `!g_vseat.configured` 分支 |
| `getsid()`／`tcgetsid()` | 已验（批次 4 App 域真机）：初始子进程及子进程继承 sid==guest_pid；`tcgetsid(0)` 经 `TIOCGSID` 返回 guest_pid；坏页 `TIOCGSID` 返回 `-EIO` | `zd_sv.c` `TIOCGSID` 分支；`b3_session_ctty`；`b4_seat_lost_rw` |
| `TIOCSCTTY` | 部分：已验（批次 4 App 域真机）仅会话首进程自身幂等返回 0、其他进程 -EPERM；`arg` 被忽略；坏页 `-EIO` 已验；无完整内核 tty 语义 | `zd_sv.c` `TIOCSCTTY` 分支；`b3_session_ctty`；`b4_seat_lost_rw` |
| `/dev/tty`、`/dev/pts/0` | 部分（虚拟 seat 流，不是内核节点）：已验（批次 4 App 域真机）open 重开走 `vseat_open_seat_stream()`，`TCGETS`/`TIOCGSID` 可用，无 seat 流 fd 时 `-ENXIO`；坏页 open 返回 `-EIO` 已在 `b4_seat_lost_rw` 验证；打开标志仅处理 `O_CLOEXEC`/`O_DIRECTORY`，忽略 `O_NONBLOCK` | `zd_sv.c` `vseat_open_seat_stream`/路径层；`b3_session_ctty`；`seat_lost`、`b4_seat_lost_rw` |
| `fstat`/`stat` tty 身份、`isatty`（seat 流） | 已验（批次 4 App 域真机）：seat 流伪装字符设备（major 136 / minor 0，st_dev 0x5a / st_ino 1）；仅 seat 流 fd 生效；坏页 `fstat`/`stat`/`statx` 返回 `-EIO` | `vseat_fill_fake_stat`；`seat_lost` 读数；`b4_seat_lost_rw` |
| `fstat`/`stat`/`ioctl`/`readv`（非 seat fd，含 fd 900/1000） | 已验（批次 4 App 域真机）：普通 fd 900／1000 的 pipe/socket/file 走宿主透传，不被 `-EBADF` 拒绝；内部 fd 域为 ≥2048 | `zd_sv.c` `ZD_INTERNAL_FD_MIN=2048`／`is_internal_fd`/`vseat_fd_is_seat`；`b4_fd900_passthrough` |
| `read` | 已验（P0 最终 App 域真机）：canonical/非规范/VMIN/VTIME/VEOF/后台读 SIGTTIN/EOF ack；F7 非阻塞等待、`VMIN>0/VTIME>0` 首字节语义与 F2 错误传播保持通过；P0 `O_NONBLOCK`（`zd_sv.c:3348-3448`）下 canonical/非规范及 VMIN/VTIME 所有等待路径均立即返回 `-1/EAGAIN`，不进入阻塞等待，阻塞模式不变（`p0_nonblock_read` PASS，且单文件变异红绿闭环） | `vseat_read_core`；`b2_vmin_vtime`、`b4_vtime_race`、`b4_vtime_first_byte`、`b4_eof_ack_fault`、`p0_nonblock_read` |
| `readv` 单 iovec | 已验（批次 4 App 域真机）：等价 `read`，走 `vseat_read_core` | `vseat_handle_read` `a3==1` 分支；`b3_readv_semantics` |
| `readv` 多 iovec（基本合并／分散） | 已验（批次 4 App 域真机）：iovcnt 1..1024、合并经 `vseat_read_core`、总读取封顶 4096 字节、短读合法、栈外 mmap 暂存避免 SIGSYS 栈溢出 | `vseat_handle_read`；`b3_readv_semantics`、`seat_py_subprocess` |
| `readv` 边界：`iovcnt=0`/负数/`>1024`、坏 iovec、部分 scatter、4096 封顶 | 已验（批次 4 App 域真机，`b4_readv_edges` PASS）。`iovcnt<=0` 返回自定义 `-EINVAL`（Linux `readv(0)` 返回 0，F9 明确差异）；坏 iovec 返回 `-EFAULT`；多 iovec 读到后按 iovec 分散，scatter 阶段坏指针 `-EFAULT` 可能已消费输入 | `zd_sv.c` `vseat_handle_read`；`b4_readv_edges`（`readv-badargs`/`readv-partial`/`readv-badptr`/`readv-cap`） |
| `write`／`writev` | 已验（批次 4 App 域真机）：seat 写透传底层 socket（TOSTOP 时后台写先检查 SIGTTOU）；状态读取失败 fail-closed、坏页 write/writev 返回 `-EIO` 已在 `b4_seat_lost_rw` 验证 | `vseat_handle_write`；`b2_sigttou_tostop`、`b4_seat_lost_rw` |
| tty ioctl 支持面 | 已验（P0 最终 App 域真机）：`TCGETS`、`TCSETS`、`TCSETSW`、`TCSETSF`、`TIOCGWINSZ`、`TIOCSWINSZ`、`TIOCGPGRP`、`TIOCSPGRP`、`TIOCGPTN`、`TIOCSPTLCK`、`TIOCGSID`、`TIOCSCTTY`；P0 新增 `TCFLSH`/`TCSBRK`/`TCXONC`/`TIOCINQ`(=`FIONREAD`) 显式实现（见下）；`FIONBIO`/`FIOASYNC`/`FIOCLEX`/`FIONCLEX` 透传底层 socket；未知 request 且目标是 seat fd 返回 `-ENOTTY`；`TIOCSPGRP` 归属校验与坏页 `TIOCGSID`/`TIOCSCTTY` 保持通过 | `vseat_handle_ioctl`（`zd_sv.c:3768-3999`）；`b4_signals_ownership`、`b4_seat_lost_rw`、`p0_tcflush_input_inq`、`p0_tcflush_output`、`p0_tcsbrk_tcdrain`、`p0_tcxonc_flow` |
| `TIOCINQ`/`FIONREAD`（seat） | 已验（P0 最终 App 域真机）：返回当前 seat 可读字节语义 = socket 内核接收队列可读字节（`FIONREAD` gate）+ 共享页 `pending_len`（canonical 未交付行字节）+ 未消费空缓冲 VEOF 事件 1 单位，饱和至 `INT_MAX`；坏页返回 `-EIO`；不再简单透传 socket 字节而忽略 canonical/EOF 状态（`zd_sv.c:2883-2903,3923-3927`） | `vseat_tiocin_q`；`p0_tcflush_input_inq` |
| `TCFLSH`（seat） | 已验（P0 最终 App 域真机）：选择子 0=`TCIFLUSH`/2=`TCIOFLUSH` 时丢弃 guest socket 输入、递增共享页 `flush_seq`（驱动 host 丢弃未交付 canonical 行）、清 `pending_len` 并把未消费 `eof_ack` 推进到 `eof_seq`（清空 EOF 事件）；选择子 1=`TCOFLUSH`/2 时递增 `output_flush_seq` 并等待 host `output_flush_ack`（host 清输出队列并丢弃 socket 可读输出，500ms 有界超时 `-EIO`）；非法选择子 `-EINVAL`；坏页 `-EIO`（`zd_sv.c:3928-3963`；host `unix.rs:1238-1246`） | `p0_tcflush_input_inq`、`p0_tcflush_output` |
| `TCSBRK`（seat） | 部分实现（P0 最终 App 域真机）：`arg>0` 实现 tcdrain 语义（递增 `drain_seq`，host 将 socket 当前可读输出转入输出队列后确认 `drain_ack`，500ms 有界）；`arg==0` break 控制不存在于用户态 seat，明确返回 `-EOPNOTSUPP`；`arg<0` 返回 `-EINVAL`；不伪造硬件 break 成功（`zd_sv.c:3964-3977`；host `unix.rs:1247-1253`） | `p0_tcsbrk_tcdrain` |
| `TCXONC`（seat） | 部分实现（P0 最终 App 域真机）：`TCOOFF` 写共享页 `output_flow=1` 令 host reader 暂停消费 socket 输出（保留 HUP/EOF 检测避免挂死），`TCOON` 置 0 恢复；`TCIOFF`/`TCION` 输入流控未实现，明确返回 `-EOPNOTSUPP`；其他 `-EINVAL`；`IXON`/`IXOFF` 默认关闭、不执行 START/STOP 字符流控（`zd_sv.c:3978-3989`；host `unix.rs:1254-1286`） | `p0_tcxonc_flow` |
| `poll`/`ppoll`/`epoll`（seat EOF/可读可见性） | 已验（P0 最终 App 域真机）：guest `ppoll`/`epoll_pwait` 在包含 seat fd 时由 `zd_sv` 合成：若共享页 `pending_len!=0` 或存在未消费 VEOF 事件（`seq!=ack`），即使 socket 无字节也置 seat `POLLIN`/`EPOLLIN`；共享页读取失败 fail-closed `-EIO`；还转发 socket 的 POLLHUP/POLLERR 等；空缓冲 VEOF/EOF 与最终数据事件均可使 poll/epoll 返回（`zd_sv.c:2667-2679,2944-3081,3084-3345,7155-7174`）；支持 `epoll_event` ABI：x86_64 packed 12 字节，arm64 16 字节（`events u32 + pad u32 + data u64`，`zd_sv.c:2849-2866`；`smoke-vseat.c:2293-2307` `_Static_assert(16)`） | `p0_poll_epoll` |

### 4.2 termios 字段与语义

| 字段／能力 | 结论 | 说明与依据 |
|---|---|---|
| 默认 termios（P0） | 已验（P0 最终 App 域真机）：`seat.rs:138-140` 默认 `iflag = ICRNL | IUTF8`（`IXON`/`IXOFF` 清除），对齐生产 `rust/pty/src/pty.rs:251-257` 当前初始化；共享页与 guest `TCGETS`/ioctl 可见；`stty` 读回确认；host 单测 `default_termios_matches_production_iutf8_and_flow_flags`；App 域 `p0_termios_default_utf8_edit` | `seat.rs` `Termios::default_linux_tty()`；`p0_termios_default_utf8_edit` |
| `VMIN`/`VTIME` | 已验（批次 4 + P0 最终 App 域真机）三条非规范计时组合分别有运行时证据：`VMIN>0/VTIME>0` 由 `b4_vtime_first_byte` 验证（首字节到达前不受 VTIME 限制、保持阻塞超过 VTIME；收到首字节后才启动 VTIME 计时，在约 VTIME 后返回已得 1 字节且耗时有上界），`VMIN=0/VTIME>0` 由 `b4_vtime_race` 验证（从调用开始按 VTIME 计时，并发竞争下超时返回 0/已得字节），`VMIN>0/VTIME=0` 由 `b2_vmin_vtime` 验证（无 VTIME 上界，阻塞凑 VMIN）；`VMIN=0/VTIME=0` 由 P0 `p0_nonblock_read` 的 V0T0 非阻塞/阻塞背景检查覆盖；P0 `O_NONBLOCK` 在进入任何 VMIN/VTIME 等待前直接返回已排队字节或 `-EAGAIN`（`zd_sv.c:3389-3395`） | `vseat_read_core`；`b2_vmin_vtime`、`b4_vtime_race`、`b4_vtime_first_byte`、`p0_nonblock_read` |
| `VEOF` | 已验（批次 4 App 域真机）：canonical 部分行立即交付；空缓冲返回 0；连续空缓冲 VEOF→多次 0 字节读；EOF 后输入不丢；F2 三态错误传播通过；多线程并发 ack 未验证 | `vseat_read_core`/`vseat_seat_eof_pending`；`b2_veof`、`b3_veof_multi`、`b4_eof_ack_fault` |
| `VERASE`/`VKILL`/`VWERASE`/`VREPRINT`/`VLNEXT` | 已验（批次 4 + P0 最终 App 域真机）：canonical 行编辑，`IEXTEN` 门控（ERASE/KILL 受 ICANON；WERASE/RPRINT/LNEXT 受 IEXTEN）；stty 可观察；P0 按 `IUTF8` 做 UTF-8 **码点**擦除（`ldisc.rs:41-84,222-260`）：中文 3 字节/emoji 4 字节一次 VERASE 整体删除，不按字节也不按字素簇（组合 emoji/ZWJ 逐码点），`IUTF8` 关闭时保留旧单字节擦除；回显退格按码点计数；host 单测 `iutf8_verase_erases_whole_codepoint_not_bytes_or_graphemes`、`iutf8_vkill_echo_counts_codepoints_and_default_flow_flags_off`、`iutf8_off_keeps_legacy_byte_erase_and_vwerase_word_utf8`；App 域 `p0_termios_default_utf8_edit` | `ldisc.rs`；`b2_termios_edit`、`p0_termios_default_utf8_edit` |
| `VINTR`/`VQUIT`/`VSUSP` | 已验（批次 4 App 域真机） | `ISIG` 下分别向共享页 `fg_pgid` 对应进程组发 SIGINT/SIGQUIT/SIGTSTP；`NOFLSH` 控制信号字符前是否清输入；host 归属校验后合法路径 `b2_signals`/`b4_noflsh` PASS |
| `ICANON`/`ISIG`/`IEXTEN` | 已验（批次 4 App 域真机） | 开关语义覆盖；`ICANON` 关闭走 VMIN/VTIME 非规范路径 |
| `ECHO`/`ECHOE`/`ECHOK`/`ECHOCTL`/`ECHOKE` | 已验（批次 4 App 域真机） | 回显、擦除／杀行／控制字符／KILL 回显控制；`b2_termios_edit` |
| `ECHONL` | 已验（批次 4 App 域真机，`b4_echonl` PASS） | canonical 行规程在 ECHO 关闭且 ECHONL 置位时回显换行；真机输入 `line\n` 返回 5 字节 `line\n`，原 helper 误期望 8 字节，已校正为 5 字节 |
| `NOFLSH` | 已验（批次 4 App 域真机，`b4_noflsh` PASS） | `NOFLSH` 置位时信号字符不清输入 |
| `TOSTOP` | 已验（批次 4 App 域真机） | 后台组写 seat 触发 SIGTTOU，`fg` 后可写（`b2_sigttou_tostop`）；状态读取失败时 fail-closed 不跳过 TOSTOP（`b4_seat_lost_rw` 坏页 write/writev `-EIO`） |
| `OPOST`/`ONLCR` | 已验（批次 4 App 域真机） | guest 输出与回显经 `OutputPost` 将 NL 转 CRNL，不重复已有 CR；`b2_termios_edit` 与 `stty` 检验 |
| `ICRNL` | 已验（批次 4 App 域真机） | 输入 CR→NL；`b2_termios_roundtrip` 与行规程单测 |
| 共享页往返与 `stty` | 已验（批次 4 App 域真机） | `TCGETS`/`TCSETS(W/SF)` 经共享页一致；`stty` 修改/恢复正常；`b2_termios_roundtrip` |
| `IXON`/`IXOFF`/`VSTART`/`VSTOP` 软件流控 | 部分（P0）：默认 termios 清除 `IXON|IXOFF`（对齐生产，避免 Ctrl+S 卡显示），`p0_termios_default_utf8_edit` 验证默认关闭；`IXON`/`IXOFF` 字段仍仅随 termios 结构往返，不实现 START/STOP 输入流控行为；`TCXONC` 只支持输出暂停/恢复 `TCOOFF/TCOON`，输入 `TCIOFF/TCION` 返回 `-EOPNOTSUPP` | `seat.rs`、`ldisc.rs`、`zd_sv.c:3978-3989` |
| `VEOL`/`VEOL2` | 不支持 | 不作为附加行结束符 |
| `PARMRK`/`ISTRIP`/`INLCR`/`IGNCR` | 不支持 | 未做输入奇偶标记/去高位/CR 映射保留等语义 |
| 波特率/`CSIZE`/`PARENB`/硬件流控位 | 部分（仅结构往返） | 可经 termios/ioctl/stty 观察，不驱动真实硬件或串口 |
| packet/modem/termios2 等边缘 tty ioctl | 不支持（待产品决策） | `TIOCPKT`、modem 控制（`TIOCM*`）、`TCGETS2`/`TCSETS2` 等未实现，按未知 request 返回 `-ENOTTY`，不伪造成功；不在本 P0 最小包范围 |
| `tcflow`、`tcflush`、`tcdrain`（P0） | 已验（P0 最终 App 域真机）：`TCFLSH` 支持输入/输出/全部冲刷（`TCIFLUSH`/`TCOFLUSH`/`TCIOFLUSH`）并等待 host 确认（500ms 有界）；`TCSBRK(arg>0)` 提供 tcdrain 语义；`TCSBRK(0)` break 返回 `-EOPNOTSUPP`；`TCXONC` 支持 `TCOOFF/TCOON` 输出流控；`TCSETSF` 保留“写 termios 与递增 `flush_seq` 为两次独立共享页写、非原子”的 F9 边界窗口 | `zd_sv.c:3928-3989`、`unix.rs:1238-1286`；`p0_tcflush_input_inq`、`p0_tcflush_output`、`p0_tcsbrk_tcdrain`、`p0_tcxonc_flow` |
| 完整 POSIX 字符类/信号扩展 | 不支持 | 未实现 `VDISCARD` 等其余 c_cc 特殊字符语义 |

### 4.3 信号、作业控制、resize 与会话

| 项目 | 结论 | 依据 |
|---|---|---|
| Ctrl-Z → SIGTSTP、`bg`/`fg`/`jobs` | 已验（批次 4 App 域真机） | `b2_job_control`：前台 `sleep` Ctrl-Z→jobs stopped→`bg` running→`fg` 后 Ctrl-C 仅中断前台，shell 存活；SIGCONT 由 shell `fg`/`bg` 发起；host 归属校验后合法路径通过 |
| 后台读 SIGTTIN（默认） | 已验（批次 4 App 域真机） | `b2_sigttin`：后台 helper 读 seat 停，fg 恢复后读到 `hello\n` |
| 后台读 SIGTTIN（忽略／阻塞） | 已验（批次 4 App 域真机，`b4_sigttin_ignore_block` PASS） | 忽略或阻塞 SIGTTIN 时后台读返回 `-EIO`（fail-closed，不挂起） |
| 后台写 SIGTTOU／`TOSTOP` | 已验（批次 4 App 域真机） | `b2_sigttou_tostop`：`stty tostop` 后后台写停，fg 恢复写成功 |
| 后台 `tcsetpgrp`（TIOCSPGRP） | 已验（批次 4 App 域真机） | `b2_bg_tcsetpgrp`：后台调 TIOCSPGRP 停，fg 恢复成功；批次 4 加归属校验后合法路径通过 |
| `TIOCSPGRP` 非法目标 | 已验（批次 4 App 域真机，`b4_signals_ownership` PASS）：host pid／host pgid 返回 `-EPERM`（或 `-ESRCH`），不存在组返回 `-ESRCH`，合法自身 pgid 返回 0 | `zd_sv.c` `vseat_pgid_session_status`/`TIOCSPGRP` |
| 共享页 `fg_pgid` 与 host 信号一致／归属校验 | 已验（批次 4 App 域真机，`b4_signals_ownership` PASS；P0-S closeout 追加）：`feed()` 与 winsize 变化时的 `resize()` 每次发信号前重新读共享页 `fg_pgid` 并无条件校验，`pgid<=1`→`-ESRCH`、非 guest 会话/无法确认→`-EPERM` 且不 kill；伪造 canary 负例（含 `resize` 的 0／-7／任意大值，各用不同 winsize）与合法正例通过。P0-S closeout 起 `Session::resize` 先对当前 `fg_pgid` 做归属校验再写 seat winsize（写后读 fresh 再校验、失败/发信号失败回滚旧 winsize），篡改 `fg_pgid=0` 的 resize 负例返回 `-3` 且 PaneManager snapshot 与 seat winsize 保持一致 | `unix.rs` `Session::feed`/`resize`/`check_guest_signal_target`/`proc_has_session_pgrp`；`b4_signals_ownership`；`resize_rejects_tampered_fg_pgid_and_preserves_geometry`；`p0s_closeout_guards` |
| `SIGWINCH`／resize | 已验（批次 4 App 域真机）：`Session::resize` 在 winsize 变化后校验 `fg_pgid`，通过才向 `-fg_pgid` 发 SIGWINCH，非法目标返回错误且不发信号；`b2_tui_watch`/`b2_tui_less` 各 7 次 resize 与 `b4_signals_ownership` 非法 fg 负例通过；P0-S closeout 改为先校验后写和失败回滚，追加 `p0s_closeout_guards` 一致性负例；真实 Android 屏幕尺寸到 seat 的生产接线未做 | `unix.rs` `resize`；`b2_tui_watch`/`b2_tui_less`、`b4_signals_ownership`、`p0s_closeout_guards` |
| 会话组级清理/reaper（P0） | 已验（P0 最终 App 域真机）：正常 leader 退出、leader 异常退出、失败/Drop 路径均清理并回收整个 guest session 后台子进程（真实 `sleep` 后台作业断言消失且 wait/reap）；只按 `/proc` sid 归属杀，不误杀 host/App/canary；现有 `b1_crash_reap` 与 canary 归属用例保持通过（订正说明 2026-12-30：原“失败路径”仅覆盖既有 spawn 失败/Drop 夹具；reaper 线程创建失败曾被 move 闭包吞掉 `Child`，已前置修复并补失败注入 `reaper_spawn_failure_kills_and_reaps_leader_no_zombie` 与 P0-5 套件断言）。P0-S closeout 追加 `reaper_spawn_failure_cleans_guest_session_descendants`：真实 guest 启动后台 `sleep` 后代，注入 reaper 失败后断言 leader 无僵尸且该后代进程已消失、环境 marker 不再出现在 `/proc/*/environ` | `unix.rs` reaper/组清理；`reaper_spawn_failure_kills_and_reaps_leader_no_zombie`、`reaper_spawn_failure_cleans_guest_session_descendants`；`p0_process_group_cleanup`、`p0s_split_close_group_lifecycle` |
| 双 pane／双 seat 最小包（P0-S） | 已验（P0-S 候选 App 域真机，2026-12-30）：`PaneManager<Session>` 主 pane + 最多一 split；两 pane 独立 guest pid、独立 seat 页、独立输入/输出、per-pane winsize/resize、独立 termios（split `ECHO_OFF` 不影响 main）；焦点切换与后台 split 输入；只关闭 split 时主 pane/其后台子进程存活且仅清理 split 会话组；再次 split 获新 ID 且活态关闭只清理新 split；关闭 manager 清理全部并 join；非法/越界/重复/已关闭 pane 操作确定错误；主 pane 不可单关、spawn 失败保留主 pane 与焦点。P0-S closeout 追加：关闭态 `ManagerClosed` 拒绝新 split/restart；`try_take_output` 显式区分 `Timeout`/`Data`/`Eof`；`next_id` 溢出在 spawn 前拒绝；resize 篡改 fg_pgid 负例保持 snapshot/seat 一致；`restart_pane` 保留 ID/几何/焦点并替换 guest/seat，失败留 dead 占位可重试（详见 §9.4） | `panes.rs` `PaneManager`/`PaneBackend`；`unix.rs` `impl PaneBackend for Session`；`suite.rs` `p0s_split_dual_seat_isolation`、`p0s_split_close_group_lifecycle`、`p0s_split_invalid_ops_fail_closed`、`p0s_closeout_guards`、`p0s_restart_pane`；报告 `docs/ZD-VSEAT-T35A-P0S-SPLIT-20261230.md`、`docs/ZD-VSEAT-T35A-P0S-CLOSEOUT-20261230.md` |
| 多 seat／多窗口／超过 2 个 pane | 不支持（P0-S/P0-S closeout 仅覆盖生产单窗口主 pane + 最多一 split 的 host 侧最小包；`restart_pane` 候选 host 语义已补，但生产 `SessionHost`/JNI 接线未做；多窗口/超过 2 pane 仍不支持；见 §9.4） | 当前生产单窗口不依赖更多 pane；未来单独立项 |
| 控制终端完整内核语义 | 部分：仅上述最小对齐 | `setsid`/`TIOCSCTTY`/`getsid`/`tcgetsid` 有明确确定行为；不实现内核 tty/ctty 栈、不虚拟完整 `/dev/tty` 语义，不替换 `zd_pty` |

### 4.4 VEOF、readv 与边界收口

- **连续空缓冲 VEOF**：host 每次 `feed()` 对每个空缓冲 VEOF 事件递增一次 `eof_seq`；guest `vseat_seat_eof_pending()` 只在一次读取中消耗一个 `eof_ack + 1`。批次 4 `b3_veof_multi` 真机 PASS：连发两个空缓冲 VEOF 后 guest 连续两次 `read` 均返回 0，随后读到 `tail\n`（5 字节），证明不合并、不丢后续输入。
- **EOF ack 失败**：`read_field`/`write_field` 失败返回负 errno，调用方返回错误，不把失败当“无 EOF”；host `bump_eof_seq` 失败传播；`b4_eof_ack_fault` 与 `b4_host_eof_publish_fail` 当前 App 域真机 PASS。多线程并发 EOF ack **未验证**。
- **P0 非阻塞与事件可见性**：guest 对 seat fd 的 `O_NONBLOCK` `read` 在 canonical 空缓冲及非规范 `VMIN/VTIME` 各组合均在等待前直接返回 `-1/EAGAIN`，不卡死；阻塞模式与 F7/F2 语义保留（`p0_nonblock_read`）。`poll`/`ppoll`/`epoll` 在 seat fd 上除底层 socket 可读/HUP/ERR 外，经共享页 `pending_len` 与非空 `eof_seq!=eof_ack` 合成 `POLLIN`/`EPOLLIN`，空缓冲 VEOF/EOF 与最终数据事件均可被观察到；不支持 `EPOLLET` 等完整内核语义（按 level 合成）与跨进程 epoll fd 归属解析超出 `/proc/self/fdinfo` 的常规情况，未验证项明确不做宣称（`p0_poll_epoll`）。
- **多 iovec `readv`**：不再旁路到宿主 `readv`；统一走 `vseat_read_core` 后按 iovec 分散。边界面：单次 4096 字节封顶（短读合法）、栈外 mmap 暂存避免 SIGSYS 处理栈溢出、scatter 阶段 EFAULT 可能已消费输入；`iovcnt<=0`/大于 1024 返回自定义 `-EINVAL`；坏 iovec 返回 `-EFAULT`；单一 iovec 不受 4096 封顶且等同 `read`。`b4_readv_edges` 覆盖 iovcnt 0／-1／1025、坏 iovec、部分 scatter、坏指针与 4096 封顶并在当前 App 域真机 PASS。
- **边界清单（F9）**：
  - `TCSETSF` 写 termios 与递增 `flush_seq` 非原子，存在先后窗口，不承诺与行规程冲刷的原子快照。
  - `TIOCSCTTY` 忽略 `arg`；不实现跨会话抢占或 `force` 语义。
  - `readv(iovcnt=0)` 在 seat fd 上返回 `-EINVAL`（自定义边界，与宿主内核 `readv(0)=0` 不同）；负数与 `>1024` 同样 `-EINVAL`。
  - `/dev/tty`、`/dev/pts/0` 重开忽略 `O_NONBLOCK` 等标志，仅处理 `O_CLOEXEC`/`O_DIRECTORY`；无 seat 流 fd 返回 `-ENXIO`。
  - `vseat_seat_pre_exec`、`vseat_seat_remap_after_exec`、`readv` 暂存区释放中的 `munmap` 返回值被忽略（best-effort 释放），不构成资源或安全保证。
  - 坏页下新增 `TIOCGSID`/`TIOCSCTTY` 检查、坏页 `read`/`readv`/`write`/`writev` fail-closed 用例已在当前 App 域真机 PASS（`b4_seat_lost_rw`）。
  - 多窗口／超过 2 个 pane（P0-S closeout 已补 host 候选 `restart_pane` 核心语义，但仍不做生产接线与超过 2 pane，见 §9.4）、packet/modem/termios2、完整 POSIX 矩阵、真实 Android 屏幕 resize 生产接线、完整 POSIX termios、并发 EOF ack 继续列为不支持或未验证，不因本候选而改变。

## 5. 生命周期、失败语义与保护边界

- **初始化**：共享页创建/mmap 失败 host 不启动 guest；guest 端 magic/version/page_size 或 fd 桥校验失败进入 `failed` fail-closed，不回落普通 socket；旧 198 在 guest 代码前关闭，guest 看到 EBADF/ENOENT，`/proc/self/fd` 不列内部 fd。
- **seat 丢失／坏页（F4）**：配置了 seat 的 guest 在 seat failed／inactive 时，seat 流上的 `read`/`readv`/`write`/`writev`、`fstat`、`stat`/`statx`、`readlink`、seat 模拟的 tty ioctl（含 `TCGETS`、`TIOCGSID`、`TIOCSCTTY`、`TIOCGPGRP` 等）及 `/dev/tty`、`/dev/pts/0` open 一律 `-EIO`，不回落原始 socket；通用 socket ioctl（`FIONBIO`/`FIOASYNC`/`FIOCLEX`/`FIONCLEX`/`FIONREAD`/`TIOCINQ` 等）按 §4.1 透传，保持现有行为不变。非 seat 的诊断 fd（BadSeatPage 测试夹具使用独立 socketpair fd 199）不属于 seat 流，只用于错误标记输出。`seat_lost` 与 `b4_seat_lost_rw` 当前 App 域真机 PASS。
- **seat 错误传播（F2）**：`vseat_read_core` 所有 EOF 查询失败返回负 errno；`vseat_send_fg_signal`、`vseat_handle_write` 读共享页失败返回错误而不是继续或跳过 TOSTOP；host `feed()` 写 guest 字节、EOF 发布、信号发送错误均返回错误，`resize()` 写 winsize 或信号错误均返回错误。`b4_eof_ack_fault`、`b4_host_eof_publish_fail` 当前 App 域真机 PASS。
- **发布与校验（F8）**：pre_exec 失败使 spawn 失败；父进程 spawn 后无条件写回并校验 `guest_pid`/`fg_pgid`，不一致则 kill/reap 子进程并失败关闭；`b4_preexec_publish` 当前 App 域真机 PASS。
- **跨 exec**：每次 guest 内 exec 后重新映射同一 seat fd 对象；内部 fd 不被 CLOEXEC 扫描关闭；fd 198 不重现；`exec_seat`/`seat_close_range_exec`/`seat_fd_hidden` 在当前批次 4 探针 PASS。
- **进程回收（P0 扩展为组级）**：host `waitid(...WNOWAIT)` 在 leader 僵尸但 PID/PGID 未回收前，按 `/proc/<pid>/stat` 的 sid 归属清理该 guest session 的全部进程组/子进程，随后 `waitpid` 回收 leader，并在之后兜底 sweep；`shutdown()`/`Drop` 幂等清理并 join 线程；spawn 失败/reaper 线程创建失败同样组清理，不误杀 host/App/canary。崩溃/信号只影响该 guest，不影响 App（`crash_reap`、`p0_process_group_cleanup` 在当前 App 域探针 PASS）。
- **有界输出队列（P0）**：`OutputQueue` 采用生产 `DEFAULT_OUTPUT_CAP=256 KiB`、drop-oldest、`take(max,timeout_ms)`/EOF 语义（`output.rs`）；host 输出停止消费时内存有界，不无声增长或 OOM；`p0_output_queue` 真机验证 256 KiB cap、单次/重复 push 丢弃旧字节、`take` 超时/EOF、输出队列 drain/flush。
- **保护边界**：内部 fd 保护依赖 `zd_sv` 的 SIGSYS trap 层，是同地址空间原型，**不是安全沙箱，不隔离恶意 guest**；guest 可主动破坏自身内存/正常调用被拦截之外的资源，也可直接改共享页（因此 host 信号归属校验独立于 guest 侧 `TIOCSPGRP` 检查）；只针对正常程序（shell、Python、全屏 TUI、close_range/exec/子进程）保护 seat 通道。

## 6. 测试与证据门（候选）

- 原 `zd_sv` 固定硬门：28 项（DEBIAN/FULL_ROOTFS/MT/EXEC/ROBUST_LIST/AT_RANDOM/EXEC_MODE/GAPS/INSTALL/PATHS/BINDS/FD_META/PATHFUZZ/IO_URING setup+enter/PIDFD/PROC_FD variant+view/POLICY/REVIEW4/CLOEXEC_RAW/REVIEW5/REVIEW6/P2E_BIND_PEER/HOTPATH_ADV/REGRESS/ALL_EXIT_OK 等），不得弱化；批次 4 未改冻结门禁，当前 App 域探针全部通过（`ALL_EXIT_OK=1`）。
- 第一批 `ZD_VSEAT_*` 硬门与 11 项用例、第二批 11 项用例与 `ZD_VSEAT_T35A_B2_HARD_GATE_OK`、第三批 3 项用例与 B3 硬门、批次 4 12 项用例与 B4 硬门均在最终 P0 代码的 App 域探针回归通过（`app_result.txt` 46 个 `ZD_VSEAT_CASE` 全 PASS，`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`）。
- 批次 4 新增 12 项用例与标记（源码已接入 host 套件与 MainActivity／`run-probe.sh` 硬门，当前 App 域探针全 PASS）：
  - `b4_eof_ack_fault` → `ZD_VSEAT_B4_EOF_ACK_FAULT_OK`
  - `b4_seat_lost_rw` → `ZD_VSEAT_B4_SEAT_LOST_RW_OK`
  - `b4_fd900_passthrough` → `ZD_VSEAT_B4_FD900_PASSTHROUGH_OK`
  - `b4_echonl` → `ZD_VSEAT_B4_ECHONL_OK`
  - `b4_noflsh` → `ZD_VSEAT_B4_NOFLSH_OK`
  - `b4_sigttin_ignore_block` → `ZD_VSEAT_B4_SIGTTIN_IGNORE_BLOCK_OK`
  - `b4_readv_edges` → `ZD_VSEAT_B4_READV_EDGES_OK`
  - `b4_vtime_race` → `ZD_VSEAT_B4_VTIME_RACE_OK`
  - `b4_vtime_first_byte` → `ZD_VSEAT_B4_VTIME_FIRST_BYTE_OK`（本轮复核新增）
  - `b4_signals_ownership` → `ZD_VSEAT_B4_SIGNALS_OWNERSHIP_OK`
  - `b4_preexec_publish` → `ZD_VSEAT_B4_PREEXEC_PUBLISH_OK`
  - `b4_host_eof_publish_fail` → `ZD_VSEAT_B4_HOST_EOF_PUBLISH_FAIL_OK`
  - 套件成功标记 `ZD_VSEAT_T35A_B4_OK`、总硬门 `ZD_VSEAT_T35A_B4_HARD_GATE_OK`；失败 `ZD_VSEAT_T35A_B4_FAIL=1`/`ZD_VSEAT_T35A_B4_HARD_GATE_FAIL=1` 当前均未出现。App 域最终读数见 `%TEMP%\zd_vseat_t35a_b4_r2_final_out\app_result.txt`（mtime 2026-12-29 21:56:54，size 40700，SHA-256 `48f7223f5c2e9c0a2fc72e5c0724ccea8c429a32cf203e9371efea08b2c7e7d4`；37 用例 PASS、0 FAIL，`PROBE_DONE=1`、`ALL_EXIT_OK=1`）；对应日志 `%TEMP%\zd_vseat_t35a_b4_r2_final.log`（SHA-256 `59b52154f511cf8cf488ea0d6e1ed3a374743df079025d49b4854d51417d804a`）记录 `ZD_SV_APP_DOMAIN_PROBE_OK`、`PROBE_EXIT_RC=0` 且部署 `files/libzd_sv.so` SHA-256 与本地最终产物 `5cf08f2a…` 一致。
- P0 parity 新增 9 项 App 域用例与硬门（`suite.rs:3248-4003`、`smoke-vseat.c:2017-2650`、`MainActivity.java:527-654`、`run-probe.sh:182`）：
  - `p0_termios_default_utf8_edit` → `ZD_VSEAT_P0_TERMIOS_DEFAULT_OK`（默认 IUTF8/清 IXON/IXOFF、shared page/ioctl 可见、ASCII/中文/emoji UTF-8 码点擦除）
  - `p0_tcflush_input_inq` → `ZD_VSEAT_P0_TCFLSH_INQ_OK`（TCIFLUSH/TCIOFLUSH 清输入、pending/EOF 清空、TIOCINQ/FIONREAD 语义）
  - `p0_tcflush_output` → `ZD_VSEAT_P0_TCFLSH_OUT_OK`（TCOFLUSH/TCIOFLUSH 输出队列清空与 host ack）
  - `p0_tcsbrk_tcdrain` → `ZD_VSEAT_P0_TCSBRK_OK`（`TCSBRK(arg>0)` drain、`arg=0` `-EOPNOTSUPP`、负值 `-EINVAL`）
  - `p0_tcxonc_flow` → `ZD_VSEAT_P0_TCXONC_OK`（`TCOOFF` 暂停输出、`TCOON` 恢复、输入流控 `-EOPNOTSUPP`）
  - `p0_nonblock_read` → `ZD_VSEAT_P0_NONBLOCK_OK`（canonical 空读、partial、TCFLSH、VMIN1/VTIME1、V0T2、V0T0 非阻塞 EAGAIN 与阻塞模式返回）
  - `p0_poll_epoll` → `ZD_VSEAT_P0_POLL_EPOLL_OK`（空缓冲 VEOF/EOF、poll/ppoll 与 epoll pending/data/pipe/HUP、arm64 16B epoll_event）
  - `p0_output_queue` → `ZD_VSEAT_P0_OUTPUT_QUEUE_OK`（256 KiB cap/drop-oldest、take timeout/EOF、host 输出队列有界）
  - `p0_process_group_cleanup` → `ZD_VSEAT_P0_PROCESS_GROUP_OK`（正常退出、leader 异常退出、Drop/既有 spawn 失败路径后台子进程清理/回收，canary 存活；订正说明 2026-12-30：本用例不含 reaper 线程创建失败，后者由 `unix.rs` 失败注入单测与 P0-5 套件覆盖）
  - 套件成功标记 `ZD_VSEAT_T35A_PARITY_P0_OK`、总硬门 `ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_OK`；P0 最终 App 域读数见 `%TEMP%\zd_vseat_t35a_parity_p0_final_out\app_result.txt`（size 41209，mtime 2026-12-30 02:19:32 +08:00，SHA-256 `3a000d4f2c2672caee8a2180c0e3ffee11e9e636956b24360818005c4f61b3e6`；46 用例 PASS、0 FAIL，`PROBE_DONE=1`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`）；对应日志 `%TEMP%\zd_vseat_t35a_parity_p0_final.log`（SHA-256 `6dca3fb63bc3dac58da3f0591a53cd273e6606c17955b5ff55d4577340d40b72`，`PROBE_EXIT_RC=0`）记录部署 `files/libzd_sv.so` SHA-256 与本地最终产物 `e45fe63e…866ff23` 一致；基线（未改 `6d335f70`）官方探针 37/37 读数见报告 §基线探针。
- host Rust 手工验证（P0 最终）：
  - Windows：`cargo fmt --check` 通过；`cargo test --locked --offline` 实跑 33 passed（`ldisc` 18 + `output` 9 + `seat` 6；`unix.rs` 因 `#![cfg(unix)]` 在 Windows 不编译；`main` 0、doc 0）；`cargo clippy --all-targets --locked --offline -- -D warnings` 通过；`cargo check --target aarch64-linux-android --locked --offline` 通过。
  - 源码测试计数：Windows 33 + Unix-only 4（`bump_eof_seq_propagates_write_failure`、`canary_is_alive_reaps_zombie_as_dead`、`describe_exit_handles_signal_encoding`、`seqlock_concurrent_writer_reader_never_torn`）= 37。Android arm64 真机交叉编译并实跑 lib 单测二进制 37 passed / 0 failed（`--test-threads=1`，测试二进制 SHA-256 `f81ccd3e76a4114b796f51efb88c7cfe0aaa51977164edb3bbc189bd88a420ad`，远端文件已清理）；首次批次 4 Windows 20/Android 23 读数保留在批次 4 报告作为历史，不混用。
- 仓库门禁：`bash tools/zd-sv/check-declarations.sh`（files=36）、Git Bash `bash -n tools/zd-sv/probe/run-probe.sh` 与 `build-probe.sh`、`python tools/check-security-gates.py`、`git diff --check 6d335f70..HEAD`（提交后最终复核记录在 P0 报告）。
- F1 ARM64 证据：带符号构建命令、产物 SHA、`read_state`/`feed` 反汇编片段见批次 4 报告；guest `libzd_sv.so` 反汇编含 `dmb ishld=6`、`dmb ish=10`、`ldar=14`、`ldaxr=1`、`stlr=14`、`stlxr=1`。Windows x86 并发通过不替代 ARM64 内存序证据。
- 有效单文件变异：P0 新增 1 条 O_NONBLOCK 单文件变异；批次 4 复核新增 F5 与 F7 各 1 条（首轮另有 F2 1 条，见批次 4 报告 §3.4）：
  - P0 O_NONBLOCK：仅改 `tools/zd-sv/zd_sv.c:3393`（非规范 `O_NONBLOCK` 空读分支）`if (r == -EAGAIN) return -EAGAIN;` → `return 0;`；变异源码 SHA-256 `937d0fd42b38845d61d252097c3f4d490946cc70966e5549f2f570c0c9f8e6c7`，变异产物 `libzd_sv.so` SHA-256 `7689a3458227808cb080f37b7ab71a68b3c1965b517b3e472ebd28076c1a4310`。官方 App 域探针全新输出目录 `%TEMP%\zd_vseat_t35a_parity_p0_mut_nonblock_out`（rc=1）：46 用例 45 PASS / 1 FAIL，仅 `p0_nonblock_read=FAIL`（断言 `vmin1_vtime1_eagain`、`vmin0_vtime2_eagain`、`vmin0_vtime0_eagain` 失败；`failed_cases=1 all_pass=0`、`ZD_VSEAT_T35A_PARITY_P0_FAIL=1`、`ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_FAIL=1`、`ALL_EXIT_OK=0`；`app_result.txt` size 42163，SHA-256 `cfee37b4ac9a67c9e8cd45705c71b71f832cf1c533538e70360ed2ceaa5683b9`；日志 SHA-256 `25629a46e6401b86744947e23c081d11e97507b940b9c703b38be445047ebb38`）。仅从 `%TEMP%\zd_vseat_p0_mutation_backup\zd_sv.c` 恢复该单文件，恢复后 SHA-256 `0948a446b58b3d43a081b98a971ca18480e3674c933a9bb45234d6f298f453f7`（与备份一致）、touch 更新时间戳，随后最终官方探针 46/46 全 PASS、0 FAIL（`app_result.txt` SHA-256 `3a000d4f…1b3e6`，`PROBE_EXIT_RC=0`）复绿。
  - F5（批次 4）：仅改 `tools/zd-sv/vseat-host/src/unix.rs` 的 `resize()` 为 `if fresh > 1 { check...; kill...; }`，arm64 App 域探针 37 用例中 36 PASS / 1 FAIL，仅 `b4_signals_ownership=FAIL`（断言 `resize_zero_err`、`resize_negative_err` 失败，`failed_cases=1 all_pass=0`，`ALL_EXIT_OK=0`，`PROBE_EXIT_RC=1`，`app_result.txt` SHA-256 `c6c32fc8d96786be3e4525144ec727f27c415a307f416b6082bc8a386d99237c`）；仅从 `%TEMP%\zd_vseat_t35a_b4_r2_fixed_backup` 恢复该单文件（恢复 SHA-256 `98789b60f7e01d2ccd629921f6f1e91f15aef4c668ae9356214d90cc6e01b24c`）并 touch 后重跑，中间复绿 37/37 PASS（`app_result.txt` SHA-256 `1d459007e58952b0df4e84aea006ddd44eeaf865ea3ea65d7aba458642c10e3d`）。
  - F7：仅改 `tools/zd-sv/zd_sv.c` 的 `VMIN>0/VTIME>0` 首字节等待临时改回带 VTIME 截止并超时 `return 0`，37 用例中 36 PASS / 1 FAIL，仅 `b4_vtime_first_byte=FAIL`（观测 `ret=0 err=0 byte=0 ms=200 after_feed_ms=0`，`failed_cases=1 all_pass=0`，`ALL_EXIT_OK=0`，`PROBE_EXIT_RC=1`，`app_result.txt` SHA-256 `80fc495485baad78242ded7f8f3c4cc89ddc677a680831d43368d9f0af44b56e`）；仅从 fixed backup 恢复该单文件（恢复 SHA-256 `a934f6a3f802aaea568f267d3591efc005dfa08ff8ef978b834704fa190cc5be`）并 touch 后重跑，最终官方探针 37/37 PASS、0 FAIL、`PROBE_EXIT_RC=0` 复绿（`app_result.txt` SHA-256 `48f7223f5c2e9c0a2fc72e5c0724ccea8c429a32cf203e9371efea08b2c7e7d4`）。红绿命令与读数见批次 4 报告 §3.4。
  - 此前 F2：`vseat_seat_eof_pending()` 读/写错误传播临时改回 `return 0`，旧 36 用例探针仅 `b4_eof_ack_fault=FAIL`；恢复 `zd_sv.c` 后旧 36/36 复绿，记录保留在报告 §3.4。
- 证据基线：第三批 App 域最终绿与变异证据见 `docs/ZD-VSEAT-T35A-BATCH3-20261229.md` 与 `%TEMP%\zd_vseat_t35a_b3_final_out`，第一批、第二批及 batch3 旧证据目录未覆盖；批次 4 首轮证据保留在 `%TEMP%\zd_vseat_t35a_b4_final_out`（未覆盖，F1 带符号 host 反汇编等首轮证据仍在该目录）；本轮复核最终证据目录 `%TEMP%\zd_vseat_t35a_b4_r2_final_out`（当前 HEAD 构建产物、App 域 37/37 `app_result.txt`），F5 恢复中间绿 `%TEMP%\zd_vseat_t35a_b4_r2_mid_green_out`，F5/F7 变异红 `%TEMP%\zd_vseat_t35a_b4_r2_mut_f5c_out` / `%TEMP%\zd_vseat_t35a_b4_r2_mut_f7_out`，对应日志 `%TEMP%\zd_vseat_t35a_b4_r2_*.log`。P0 parity 证据独立保存、未覆盖旧目录：基线（未改 `6d335f70`）`%TEMP%\zd_vseat_t35a_parity_p0_baseline_out`（37/37，`app_result.txt` SHA-256 `0935aa6a3a6a61f56d288068dc8ae6144c5e7e5452f944841ee046d9c29a514f`）、P0 变异红 `%TEMP%\zd_vseat_t35a_parity_p0_mut_nonblock_out`、P0 最终绿 `%TEMP%\zd_vseat_t35a_parity_p0_final_out`（46/46，`app_result.txt` SHA-256 `3a000d4f2c2672caee8a2180c0e3ffee11e9e636956b24360818005c4f61b3e6`），对应日志 `%TEMP%\zd_vseat_t35a_parity_p0_{baseline,mut_nonblock,final}.log`。

## 7. 明确非目标

- 多窗口／超过 2 个 pane（P0-S/P0-S closeout 已补主 pane + 最多一个 split 的 host 侧最小包与候选 `restart_pane` 核心语义，见 §9.4；生产 `SessionHost`/JNI 接线、更多 pane 和多窗口仍不做）；真实 Android 屏幕尺寸到 seat resize 的生产接线（仅 host/探测端 resize 验证）。
- 完整 POSIX termios、完整内核 tty/ctty 栈、内核 PTY 替换；packet/modem/termios2 等硬件/边缘 tty ioctl（标记不支持/待产品决策）。
- `zd_vt` 终端仿真/显示核心接线；生产 `zd_pty`／`zd_session`／`zd_proot`／生产 APK 接入（P0 明确不做生产 `SessionHost`/JNI/`SessionManager`/`TerminalSession`/`zd_vt`/`zd_proot` 接线与 E4）。
- guest 侧 C→Rust 迁移；T35 D；四臂性能；16KB/x86_64 运行时（本批仅 arm64 构建与静态/真机 arm64 证据，不宣称 x86_64 运行时验证）。
- 安全沙箱或恶意 guest 隔离；本扩展只提供正常 guest 程序的终端交互语义与 seat 通道保护。
- 批次 4 不扩成 Rust 化、生产接入、多 seat/多窗口、完整 POSIX tty 或新功能；只处理 F1–F9 及为它们必需的测试/契约修订。

## 8. 结论与未决项

本候选将“当前单窗口终端 App 依赖的终端交互语义 + 会话/控制终端最小对齐 + 共享页/seat 失败边界 + 独立 review F1–F9 收口 + 工作包 B P0 parity 最小包（组级清理/reaper、默认 termios 与 UTF-8 码点擦除、TCFLSH/TCSBRK/TCXONC/TIOCINQ、O_NONBLOCK、poll/epoll 共享页 EOF、256 KiB 有界输出队列）”整理为验收清单；P0-5 追加 host 侧双 pane/双 seat 最小包（主 pane + 最多一个 split，见 §9）与 reaper 线程创建失败欠账修复。P0-S closeout 进一步追加复审非阻断项收口与 `restart_pane` 候选 host 语义（见 §9.4）。F1–F9 与 P0 的代码修复、行为回归用例、Android arm64 host 单测与 App 域探针均已在当前分支执行并记录；因此：

- 本文仍为**候选，未冻结**；不创建冻结记录、不打 tag、不合并 `proto/zd-sv`、不修改冻结契约。
- 当前已有证据：parity P0 全量 App 域探针 46 用例全 PASS（原 37 + P0 9，0 FAIL；固定门与 B1–B4/PARITY_P0 硬门全过）、基线 `6d335f70` 37/37、Android arm64 `cargo test` 37 passed（含 4 个 Unix-only 测试）、Windows 33 passed、O_NONBLOCK 单文件变异红绿闭环（另保留批次 4 F2/F5/F7 变异记录）、设备端 `/proc` 归属扫描与组清理后台子进程实际回收。P0-S 追加证据见 §9 与 `docs/ZD-VSEAT-T35A-P0S-SPLIT-20261230.md`：保留 46 项并新增 3 项 `p0s_*` 用例（共 49 项 App 域 PASS），Android arm64 host 单测 45 passed、Windows host 单测 40 passed，`p0s_*` 单文件变异红绿闭环。P0-S closeout 追加证据见 §9.4 与 `docs/ZD-VSEAT-T35A-P0S-CLOSEOUT-20261230.md`：保留 49 项并新增 2 项（`p0s_closeout_guards`、`p0s_restart_pane`，共 51 项 App 域 PASS），Android arm64 host 单测 53 passed、Windows host 单测 45 passed，关闭态守卫单文件变异红绿闭环。
- 仍明确未验证／不支持：多线程并发 EOF ack 竞争、多窗口／超过 2 个 pane（P0-S closeout 已补 `restart_pane` 候选 host 核心语义，生产 `SessionHost`/JNI 接线与 `LaunchSpec` 字段映射仍为未做）、真实 Android 屏幕 resize 生产接线、生产 `SessionHost`/JNI/`SessionManager`/`TerminalSession`/`zd_vt`/`zd_proot`/APK 接入与 E4、packet/modem/termios2、完整 POSIX termios/165 行矩阵、现代工具链矩阵、Rust 化、x86_64/16KB 运行时、性能、安全沙箱等；本轮 delta 未重新生成 F1 带符号反汇编（seqlock 代码未改，沿用批次 4 证据目录）。在独立复审通过前不得宣称已支持这些能力或可替换 proot。
- 待办：交蓝总管复验后交作者之外的独立 reviewer 复审本报告与候选契约；如复审通过再由验收单决定是否冻结。

## 9. P0-S split 双 pane／双 seat 最小包（2026-12-30，追加候选）

### 9.1 范围与模块边界

- **对齐目标**：只对齐当前生产 App 单窗口的“主 pane + 最多一个 split”；`restart_pane` 核心语义已在 P0-S closeout 补齐（见 §9.4），不含多窗口、超过 2 个 pane、图形界面或真实 App 屏幕 resize 生产接线。
- **Host API**：`tools/zd-sv/vseat-host/src/panes.rs`：
  - 常量：`MAX_PANES = 2`、`MAIN_PANE_ID = 1`；类型：`PaneId`（`PaneId::MAIN`）、`PaneExit`、`PaneError`、`PaneSpawnSpec`、`PaneCommand { cmd, args }`、`PaneSpawnInfo { pane_id, pid }`、`PaneSnapshot`、`PaneBackend` trait、`PaneManager<B: PaneBackend>`。
  - `PaneManager::new(config, rows, cols)` 创建主 pane（ID 1）；`split_pane(rows, cols)` 创建第二 pane（焦点移到新 split，ID 单调不复用，容量满/重复/后端失败返回错误且不增 ID；P0-S closeout 起先做 `shutdown_done` 关闭态检查，再在 spawn 前用 `checked_add` 校验 `next_id` 溢出）；`restart_pane(id, cmd, args) -> Result<PaneSpawnInfo, PaneError>`（§9.4）；`focus_pane(id)`；`close_pane(id)`；`pane(id)`/`pane_mut(id)`；`snapshot(id)`（id/focused/alive/exit/rows/cols/guest_pid）；`write_input(id, bytes)`；`resize_pane(id, rows, cols)`（与 `Session::resize` 先校验后写/失败回滚一致）；`take_output`/`try_take_output`/`output_bytes`/`wait_output_contains`（`try_take_output` 返回显式 `TakeResult::{Data, Timeout, Eof}`，不再把 Timeout 与 Eof 合并为空 Vec；`Session::try_take_output` 同步为 `TakeResult`）；`wait_exit(id, timeout)`；`shutdown()`（幂等关闭所有 pane，Drop 也调用；之后任何新建 pane/restart 操作返回 `ManagerClosed`）。
  - 错误语义：`PaneError::{PaneNotFound, DuplicatePaneId, CapacityExceeded, CannotCloseMain, ManagerClosed, Backend(i32)}`；不存在/已关闭 pane 的操作 `PaneNotFound`，关主 pane `CannotCloseMain`，第三 pane `CapacityExceeded`，shutdown 后新 split/restart `ManagerClosed`，后端 spawn/IO 失败 `Backend(errno)`，不伪造成功。
- **独立 backend**：`unix.rs` 为 `Session` 实现 `PaneBackend`，每个 pane 独立 `Session`：独立 guest `setsid()`/session、独立 `UnixStream::pair()` master/slave、独立 memfd seat 共享页（base `seat_file` 追加 `.pane<id>`，空 base 用 `zd_vseat_pane<id>.bin`）、独立 line discipline/termios/winsize/fg_pgid、独立 `OutputQueue`、独立 reader/diag/reaper 与 `shutdown`。`Session::spawn_inner(... SpawnMode::Normal)` 保持单 pane 原有路径不变。`PaneBackend::spawn(config, spec, command: Option<&PaneCommand>)`：初始/`split_pane` 传 `None` 沿用 config 的 `guest_path`/`guest_args`；`restart_pane` 传 `Some(PaneCommand)` 覆盖 guest 命令与参数。
- **共享边界**：`PaneManager` 只共享 config 克隆、pane 列表/焦点/`next_id`/几何元数据；不共享 termios、行缓冲、输出队列、EOF/flush 状态、seat 页或进程组清理状态。每 pane 共享页仍是独立 `ZDVSEAT1` 页，seat ABI 与 guest `zd_sv.c` 未改；双 pane 只存在于 host 侧候选适配层，不是 guest trap 协议扩展。
- **前置欠账（独立提交 `4475117b0815f55ea67e06a8460428c2c03e5a0e`）**：修复 `unix.rs` reaper 线程创建失败时 `Child` 被 move 进闭包导致 leader 僵尸无法回收的问题；新增测试边界明确的 `SpawnMode::ReaperThreadFail`/`Session::spawn_with_reaper_thread_failure` 失败注入（在 `Builder::spawn` 调用边界注入，不耗尽 OS 线程资源），并订正 `docs/ZD-VSEAT-PARITY-P0-20261229.md:52/:55` 与本契约历史表述（保留原读数，追加订正说明）。

### 9.2 生命周期／隔离矩阵（P0-S 已验范围）

| 操作 | 预期语义 | 证据（App 域真机 + host 单测） |
|---|---|---|
| 创建主 pane | ID 1、独立 seat 页/guest、焦点在 main | `p0s_split_dual_seat_isolation`；`two_panes_have_independent_input_output_and_geometry` |
| 创建 split | 最多 1 个、独立 guest/进程组/socketpair/seat 页/ldisc/termios/输出队列，焦点移到 split | 同上；`p0s_split_close_group_lifecycle` |
| 独立输入/输出 | 按 pane 路由；无 token/输出串扰；非焦点 split 仍可按 ID 写入 | `p0s_split_dual_seat_isolation`；`fake_config_is_not_shared_between_manager_and_panes` |
| per-pane resize/termios | main resize 不影响 split；split `ECHO_OFF` 不影响 main；各自 winsize 回读正确 | `p0s_split_dual_seat_isolation` |
| 焦点切换 | `focus_pane` 更新 focused 标志与 snapshot；非法 ID 失败 | `p0s_split_dual_seat_isolation`、`p0s_split_invalid_ops_fail_closed` |
| 关闭 split | 仅关闭该 pane 的 session/进程组；主 pane 与其后台子进程存活；焦点回 main；再次 split ID 新且不复用 | `p0s_split_close_group_lifecycle`；`close_split_keeps_main_alive_and_cleans_only_split` |
| split 异常退出 | split leader SIGKILL 后信号 9、split leader/后台子进程清理；主 pane 不受影响 | `p0s_split_close_group_lifecycle` |
| 关闭主 pane | `CannotCloseMain`，不改变现场 | `p0s_split_invalid_ops_fail_closed`；`invalid_ids_capacity_and_main_close_fail_closed` |
| shutdown/Drop | 清理全部 pane（含各自会话组）并 join；幂等；shutdown 后无残留 pane/焦点 | `p0s_split_close_group_lifecycle`；`manager_shutdown_and_drop_clean_all_panes_idempotently` |
| 非法/越界/已关闭 | focus/input/resize/take/snapshot/close 均返回 `PaneNotFound`；第三 pane `CapacityExceeded`；spawn 失败保留主 pane 与焦点 | `p0s_split_invalid_ops_fail_closed`；`split_spawn_failure_keeps_main_and_focus_intact` |
| reaper 失败注入 | 注入 `Builder::spawn` 失败仍组清理、kill/reap leader、无新增僵尸子进程 | `unix::tests::reaper_spawn_failure_kills_and_reaps_leader_no_zombie`；`p0s_split_close_group_lifecycle` |

### 9.3 明确 NOT_DONE 与残余边界（P0-5 / closeout 后）

- `restart_pane` 的 host 候选核心语义已在 P0-S closeout 补齐（§9.4），不再列为 NOT_DONE；仍明确未做的是生产 `SessionHost`/JNI/`SessionManager`/`TerminalSession` 接线、生产 `LaunchSpec` 的 `cwd`/`env`/`cell_width`/`cell_height` 字段映射（候选 `SessionConfig` 无这些字段，`restart_pane` 仅映射 `cmd`/`args` 到 guest 命令参数）与真实 App 调用面接入。
- 多窗口、多用户、超过 2 个 pane、真实 App 屏幕 resize 生产接线、`zd_vt`/生产 `SessionHost`/JNI/`SessionManager`/`TerminalSession`/APK 接入、E4 全部未做；P0-5/closeout 仍为 host 候选与 App 域 E3 证据，不是生产接入、不是 E4、不是内核 PTY 等价，生产 NO-GO 不变。
- 未做完整 165 行 POSIX 矩阵、packet/modem/termios2、16KB/x86_64 运行时、性能基线/背压、并发 EOF ack 竞争、HF/屹川任何改动。

### 9.4 P0-S closeout：复审非阻断项与 `restart_pane` 候选（2026-12-30 追加候选）

- **基线**：`proto/zd-sv`/`e893b0b20245f3861b1db64ef849f4ad5422754a`（P0-5 split 双 pane 已复审通过、阻断 0）。本段仍候选、未冻结；报告 `docs/ZD-VSEAT-T35A-P0S-CLOSEOUT-20261230.md`。
- **A. 复审非阻断项收口**：
  - `PaneManager` 关闭态：`shutdown()` 后 `shutdown_done=true` 守卫同时覆盖 `split_pane` 与 `restart_pane`，返回 `PaneError::ManagerClosed`，不 spawn 新 backend、不改 pane 列表/焦点/next_id；重复 `shutdown()` 保持幂等；App 域 `p0s_closeout_guards` 与 host 单测 `shutdown_rejects_new_split_and_restart_without_spawning` 覆盖。
  - `try_take_output` 语义：`PaneManager::try_take_output` 与 `Session::try_take_output` 统一返回 `TakeResult::{Data, Timeout, Eof}`；host 单测 `try_take_output_distinguishes_timeout_data_and_eof` 与 `p0s_closeout_guards` 验证三态可区分。
  - `next_id` 顺序：`split_pane` 在 spawn 之前执行 `checked_add` 溢出检查，失败返回 `CapacityExceeded` 且不改变 `next_id`/pane/焦点/日志；`next_id_overflow_is_rejected_before_spawn_without_mutation` 用测试子模块把 `next_id` 置 `u32::MAX` 验证；`split_spawn_failure_keeps_main_and_focus_intact` 断言失败不推进 `next_id` 并在同一 manager 重试。
  - resize 一致性：`Session::resize` 先以当前 `fg_pgid` 调用 `check_guest_signal_target`，通过后才 `write_winsize`；写后重读 fresh 再校验，若失败或 `kill(-fresh, SIGWINCH)` 失败则回滚旧 winsize 再返回错误。保持 F5 fail-closed（`pgid<=1` 仍返回 `-3`，不 kill）。host 单测 `resize_rejects_tampered_fg_pgid_and_preserves_geometry` 与 App 域 `p0s_closeout_guards` 在篡改 `fg_pgid=0` 后验证 `resize` 失败、PaneManager snapshot 与 seat winsize 均为旧几何，恢复归属后 resize 成功且两者一致。
  - 测试/报告 nit：`split_spawn_failure_keeps_main_and_focus_intact` 不再新建 `m2`，使用同 manager 动态清除失败注入后重试；`suite.rs` 新增 `p0s_proc_running_in_session` 解析 `/proc/<pid>/stat` 状态与 sid（区分僵尸），替换 `main_bg_alive`/`bg_alive_before` 的 `/proc/<pid>` 存在性检查；`unix::tests::reaper_spawn_failure_cleans_guest_session_descendants` 在真实 guest 后台 `sleep` 后代上验证注入失败后后代/环境 marker 均消失；历史 P0-S 报告保留原读数不硬改（旧红行号差属变异/后续插入行数，本报告记录本单红断言行号）。
- **B. `restart_pane` 候选 API 与语义**：
  - `PaneCommand { cmd: String, args: Vec<String> }`；`PaneSpawnInfo { pane_id: PaneId, pid: i32 }`。
  - `PaneManager::restart_pane(id, cmd, args) -> Result<PaneSpawnInfo, PaneError>`：`shutdown_done`→`ManagerClosed`；`index_of(id)` 不存在/已关闭 split→`PaneNotFound`；否则取出该 slot 的 `rows`/`cols`，先对旧 backend 调用 `shutdown()`（kill guest session/进程组、关闭 master、join reader/diag/reaper、回收 leader），再以同 `pane_id`/同几何构造 `PaneSpawnSpec` 与 `PaneCommand` 调用 `B::spawn(config, spec, Some(command))`；成功则替换 slot.backend，返回新 `guest_pid` 与 `PaneSpawnInfo`，不改 focus、slot 顺序、`next_id` 或另一 pane；失败则返回 `PaneError::Backend(errno)`，slot 保留已 shutdown 的旧 backend 作为 dead 占位（`snapshot.alive=false`、保留旧 guest_pid/exit 状态、几何与焦点不变、无僵尸），之后可用同 ID 再次 `restart_pane` 重试；与 `split_pane` 互不影响（split 仍受 `MAX_PANES` 限制，关闭 split 后 `restart_pane` 返回 `PaneNotFound`）；`shutdown()` 关闭全部 pane 后拒绝 restart；Drop 兜底清理。
  - **后端映射**：`impl PaneBackend for Session::spawn(config, spec, command)` 克隆配置、按 pane id 设置独立 seat 文件；`Some(command)` 时把 `cmd`/`args` 映射到 `SessionConfig.guest_path`/`guest_args`（vseat launcher/preload/root/binds/host_root 传输字段保留 config clone），`spawn_inner(Normal)` 后按保留几何 `resize`，失败 shutdown 清理；真实后端失败路径用含 NUL 的 argv 触发 `Command::spawn` 失败（无子进程泄漏）并在同一 manager 重试验证（`real_session_restart_failure_keeps_dead_slot_and_retries`，arm64 设备单测）。
- **生产 `SessionHost::restart_pane` 语义对齐表（只读参照 `origin/main` 的 `rust/session/src/host.rs`、`rust/zdjni/src/session_api.rs`）**：

| 生产语义 | 候选对齐 | 说明/证据 |
|---|---|---|
| 查不到 pane → `PaneNotFound` | 已对齐 | `index_of` 校验，不存在/已关闭/after shutdown 分别 `PaneNotFound`/`ManagerClosed`；`p0s_restart_pane`、`invalid_ids...` |
| 已有旧 runtime → remove 后 `old.shutdown()` 杀旧进程组并回收 | 已对齐 | 先 `backend.shutdown()`（Session 组杀+join reaper+回收）；`restart_split_cleans_old_guest_and_replaces_seat`、`restart_main_cleans_old_guest_and_bg`、`real_session_restart_failure...` |
| 新 `LaunchSpec { cmd, args, ..self.spec.clone() }`，保留 cwd/env/cell 等 | 部分对齐 | `cmd`/`args` 映射到 candidate `guest_path`/`guest_args`；`LaunchSpec.cwd/env/cell_width/cell_height` 在候选 `SessionConfig` 不存在，依赖生产 SessionHost 接线，未伪造 |
| 按 slot.cols/slot.rows reshape 新 runtime | 已对齐 | `PaneSpawnSpec { pane_id: id, rows: slot.rows, cols: slot.cols }` + `Session::resize`；`restart_main_identity_geometry_focus`、`restart_split_identity_geometry_focus` |
| 成功 `mark_alive`、push runtime、返回 `PaneSpawnInfo { pane_id, pid }` | 已对齐 | 替换 slot.backend 返回 `PaneSpawnInfo`；主/备 seat 替换且旧 seat 不再复用；`p0s_restart_pane`、`restart_pane_preserves...` |
| 失败 `mark_exited`、旧 runtime 已移除、保留 slot 可重复 restart | 已对齐 | 失败后 slot dead 占位（alive=false/exit 保留/几何焦点不变/无僵尸），同一 manager 重试成功；`restart_pane_failure_keeps_dead_slot_and_allows_same_id_retry`、`real_session_restart_failure...`、App `p0s_restart_pane`（split 关闭后/仅主 pane 重启） |
| focus/active 不变；pane ID 不变；不清另一 pane | 已对齐 | 不改 focus、不重排 slot、split 仍独立存活/seat 不变；`restart_pane_preserves...`、App `p0s_restart_pane` |
| JNI `sessionHostRestart` 参数校验、错误返回/抛异常 | 未做（生产接线） | 候选无 JNI/App 接线，不在本单范围；`zdjni` 只读参照未改 |
| 生产 `SessionHost`/`SessionManager`/`TerminalSession`/`zd_vt`/`zd_proot`/APK 接入与 E4 | 未做 | 明确 NOT_DONE；本单仍仅 host 候选与 App 域 E3 |

- **B 测试与证据清单**：新增 host 单测（panes）`shutdown_rejects_new_split_and_restart_without_spawning`、`try_take_output_distinguishes_timeout_data_and_eof`、`next_id_overflow_is_rejected_before_spawn_without_mutation`、`restart_pane_preserves_identity_geometry_focus_and_replaces_backend`、`restart_pane_failure_keeps_dead_slot_and_allows_same_id_retry`；新增 unix 设备单测 `resize_rejects_tampered_fg_pgid_and_preserves_geometry`、`reaper_spawn_failure_cleans_guest_session_descendants`、`real_session_restart_failure_keeps_dead_slot_and_retries`；App 域在保留 49 项基础上新增 2 项 `p0s_closeout_guards`、`p0s_restart_pane`（共 51 项用例），套件成功标记 `ZD_VSEAT_T35A_P0S_CLOSEOUT_OK`、总硬门 `ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_OK`，保留既有 P0S 硬门；单文件变异（关闭态守卫失效）新回归红/恢复绿闭环，完整读数与日志 SHA 见 `docs/ZD-VSEAT-T35A-P0S-CLOSEOUT-20261230.md`。