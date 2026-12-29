# 证道·虚席 T35 A 扩展契约候选（2026-12-29，独立 review F1–F9 修订）

状态：候选，未冻结（经作者之外独立 review 的 F1–F9 阻断项修订，待独立复审与真机复验）

本文是 `zd_sv` 用户态终端扩展（`zd_vseat`）的契约候选，不是冻结记录，不创建 tag，不合并 `proto/zd-sv`，也不修改或替换既有非 PTY 冻结契约。本修订只回应独立 review F1–F9；F1–F8 的代码与回归用例已写入批次 4 工作分支，但本机 `adb devices -l` 无在线设备，批次 4 最终代码的 App 域真机探针与端到端变异**未执行**，因此本文不把未执行的项写成“已实现且有证据”。

## 1. 适用基线与冻结契约关系

- 历史基线：`b0a5b921ac9cde09f8a846b02950fe3fea8d22f9`（T35 A 第二批验收后）；批次 3 冻结前边界收口的被审提交为 `916a26b4bff39afe7eee7622d0944cf1b67c9b8f`（独立 review 判定退回，不能冻结）。
- 批次 4 候选从 `916a26b4bff39afe7eee7622d0944cf1b67c9b8f` 新建独立工作树／分支修改，只本地提交，不新建 tag、不合并 `main`／`proto/zd-sv`，不移交冻结。
- 原非 PTY 冻结对象保持不变：`proto/zd-sv` 为 `d5e7ffc6…`，冻结 tag `accept/20261228/zd-sv-contract` 及其对象、`docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md` 均未改动。
- 关系：`zd_sv` 继续是冻结的 C 版系统调用虚拟化原型；`zd_vseat` 是其上的用户态终端 seat／行规程扩展，由 host `zd_vseat_host` + guest 侧 `libzd_sv.so`（`tools/zd-sv/zd_sv.c`）共同实现。这是 `zd_sv` 的用户态终端扩展，不替换、不修改原冻结对象；是否冻结、何时冻结由后续验收单决定。
- 命名：新代码、二进制、标记、文档统一使用 `zd_vseat`／`ZD_VSEAT_*`／`vseat-host`／`zd_vseat_host`；冻结 C 版 `zd_sv`／`libzd_sv.so`／`ZD_SV_*` 仅按原技术名保留作 oracle。

## 2. 进程与通道架构

- **host**：`tools/zd-sv/vseat-host/src/`，入口 `zd_vseat_host`。创建 memfd 共享页（失败回退文件）并映射 `MAP_SHARED`，创建 `UnixStream::pair()`（master／slave），在 guest 监听线程读取 guest 输出，将行规程回显与输出交给观察端。
- **guest**：通过 `--launcher`/`--preload` 启动 `libzd_sv.so`，fd 0/1/2 指向 socketpair slave；启动桥固定号 198（`ZD_VSEAT_FD=198`）只在启动瞬间存在，`vseat_init()` 在任何 guest 代码前把 seat fd 迁入内部保护域（首选 ≥900 的空闲号），关闭 198 并删除环境变量；`close_range`、`fcntl`、`dup`、`fstat`、目录枚举和 exec CLOEXEC 扫描均跳过内部 fd。
- **内部 fd 与普通 fd≥900（F3）**：内部 fd 以精确身份集合 `is_internal_fd(fd)`（rootfd、seat_fd、bind fds 的实际编号）识别，不再按 `fd >= 900` 数值阈值拒绝；普通 guest fd 900／1000 可正常打开、读写、`fstat`、`ioctl`、`readv` 与透传。`vseat_fd_is_seat(fd)` 按启动时从 fd 0 记录的 socket `(st_dev, st_ino)` 身份识别 seat 流，不按 fd 上限扫描；内部 seat fd 的 `close`/`dup`/`dup2`/`dup3`/`fcntl`/`close_range` 保护保留。普通 fd≥900 与未启用 seat 的透传回归见 `b4_fd900_passthrough`（用例已写，批次 4 真机未执行）。
- **seat 页**：memfd 4096 字节，含 magic/version/page_size、seqlock、termios、winsize、fg_pgid、flush_seq、host_pid、guest_pid、eof_seq/eof_ack；host 为唯一权威副本，guest 经同一 memfd 映射读写。
- **共享页写者与读者内存序（F1）**：
  - host Rust `SharedSeat::read_field/read_state`：首个 `seq.load(Ordering::Acquire)`（ARM64 `ldar`）→ 逐字节读数据 → `fence(Ordering::Acquire)`（ARM64 `dmb ishld`）→ 第二个 `seq.load(Ordering::Acquire)`（ARM64 `ldar`）→ 比较两次序号；失败最多重试 1024 次后返回 `-EIO`。写者持 `lock`（CAS `AcqRel`）后以 `Relaxed` 存奇数 `seq`，`fence(Ordering::Release)`（ARM64 `dmb ish`）→ 逐字节写 → `fence(Ordering::Release)` → `seq.store(even, Ordering::Release)` / `lock.store(0, Ordering::Release)`（ARM64 `stlr`）。
  - guest C `vseat_seat_read_field/write_field`：使用 `__atomic_load_n(..., __ATOMIC_ACQUIRE)`、`__atomic_thread_fence(__ATOMIC_ACQUIRE/RELEASE)`、`__atomic_compare_exchange_n` 与 `__atomic_store_n(..., __ATOMIC_RELEASE)`，在 aarch64 上生成真实硬件屏障（`ldar`/`dmb ishld`/`dmb ish`/`stlr`）。
  - 依据：批次 4 报告 §F1 记录带符号 arm64 host 反汇编（`read_state` 0x5dea4 `ldar w9,[x0]`、0x5e048 `dmb ishld`、0x5e04c `ldar w0,[x0]`；`feed` 内联写路径 0x61fa0 奇 seq 存、0x61fa8 `dmb ish`、0x61fb0 起数据写、0x61fc4 `dmb ish`、0x61fc8 `stlr w10,[x12]`、0x61fcc `stlr wzr,[x13]`）及 guest `libzd_sv.so` 反汇编屏障计数。Windows x86 并发测试通过不能替代 ARM64 内存序证据；Unix `seqlock_concurrent_writer_reader_never_torn` 压力测试已编写但仅在 arm64 目标编译检查，未在 Unix／Android 实机运行。
- **进程组与会话所有权**（T35 A 第三批对齐单窗口边界，批次 4 修订发布与信号归属）：
  - host `pre_exec` 在 guest 启动前调用 `setsid()`，使初始 guest 成为新会话首进程和进程组首进程：`sid == pgid == pid == guest_pid`，并把该 pid 发布到共享页 `guest_pid`。
  - **发布修复与校验（F8）**：`pre_exec` 发布 `guest_pid`（完整发布时同时发布 `fg_pgid`）失败会让 spawn 失败；父进程在 `Command::spawn` 成功后**无条件**覆写 `guest_pid` 与 `fg_pgid` 并读回校验，两者任一不等于子进程 pid 时 kill/reap 子进程并让 spawn 返回错误，不允许 guest 以 `fg_pgid=0` 启动。回归 `b4_preexec_publish` 覆盖“pre_exec 只发布 guest_pid，父进程修复 fg_pgid”及“页面锁导致 pre_exec 失败、spawn 返回 EBUSY”两条路径（用例已写，批次 4 真机未执行）。
  - 初始 `fg_pgid = guest_pid`。之后前台进程组由 guest `TIOCSPGRP`／`tcsetpgrp` 更新共享页；host 仅按共享页 `fg_pgid` 向 `-fg_pgid` 发 job-control 信号，不以“杀前台组”替代逐信号语义。
  - guest 调用 `setsid()`：在 seat 已配置时固定返回 `-EPERM`，禁止 guest 再建新会话脱离 seat 的会话归属；非 seat 进程保持原有透传行为（批次 4 在 `b4_fd900_passthrough` plain 场景加用例，未执行）。子进程继承父进程的 session／process group（除非 guest 内做普通 `setpgid` 分前台／后台组），不能另建会话。
  - `getsid(pid)`：不设 trap，由真实宿主内核对 guest 返回；初始 guest 因 host `setsid()` 得到 `sid == guest_pid`，子进程继承同一 sid。
  - `tcgetsid(fd)`：seat fd 上经 `TIOCGSID` 返回共享页 `guest_pid`。
  - `TIOCSCTTY`：仅当调用者满足 `pid == pgrp == sid == guest_pid` 时幂等返回 0；其他 guest 进程返回 `-EPERM`。`arg` 被忽略（不实现 `force`/跨会话抢占，F9）。seat 失效时 `TIOCGSID`／`TIOCSCTTY` 返回 `-EIO`（批次 4 在坏页 helper 加检查与用例，未执行）。不实现内核 tty 栈，不改变控制终端状态。
  - `/dev/tty` 与 `/dev/pts/0`：经 `zd_sv` 路径层拦截走 `vseat_open_seat_stream()`，按 `(st_dev, st_ino)` 查找当前 guest 的 seat 流 fd 并 `F_DUPFD`；没有 seat 流 fd 返回 `-ENXIO`，seat 映射失败返回 `-EIO`。只处理 `O_CLOEXEC` 与 `O_DIRECTORY`（后者 `-ENOTDIR`），`O_NONBLOCK` 等其他打开标志被忽略（F9），不是内核控制终端节点。
  - **前台组归属校验与信号边界（F5）**：
    - guest `TIOCSPGRP`：`pgid <= 1` 返回 `-EINVAL`；随后扫描宿主真实 `/proc`（raw gate 系统调用，不受 guest 路径视图影响）确认该进程组至少有一个成员属于当前 guest 会话（`getsid(0)`）。组仅存在于其他会话（含 host／App 进程组）返回 `-EPERM`；不存在返回 `-ESRCH`；只有归属通过才写共享页 `fg_pgid`。
    - host `Session::feed()` 对 ldisc 产生的每个信号、`Session::resize()` 对 `SIGWINCH`，发送前重新读取共享页 `fg_pgid`，校验 `pgid > 1` 且该进程组至少有一个成员属于 guest 会话（`guest_pid`），校验失败返回 `-ESRCH`（`pgid<=1`）或 `-EPERM`（非 guest 会话／无法确认归属）且不调用 `kill`。guest 可直接改共享页，因此 host 不信任 guest 侧检查。
    - 回归 `b4_signals_ownership`：伪造 host canary 进程组、任意值、0、负值均不得收到信号且 feed／resize 返回错误；合法 guest 进程组可用；guest `TIOCSPGRP` 拒绝 host pid／host pgid／不存在组；guest `TIOCSWINSZ` 遇到外来 `fg_pgid` 返回 `-EPERM` 且 canary 存活（用例已写，批次 4 真机未执行）。
- **生产差异（审计结论）**：生产 `zd_pty` 在子进程 `setsid()` 后打开 slave pts（`rust/pty/src/pty.rs:8,292-305`）以获得内核控制终端；`zd_session` 用 `kill(-pid, SIGKILL)` 清理子进程组（`rust/session/src/host.rs:8,274-276,393`）。`zd_vseat` 不接生产 `zd_pty`/`zd_session`，只对齐单窗口 App 实际依赖的会话首进程与前台组所有权。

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

**seqlock 与跨字段读取约束**

- 写者：持有 `lock` 后把 `seq` 置为奇数，逐字节写目标字段，再置为偶数并释放；host 抢锁最多 10000 次，失败 `-EBUSY`；读者：检查 `seq` 为偶，读取后复核同一 `seq` 才接受，host 最多 1024 次重试，失败 `-EIO`。硬件级 Acquire／Release 屏障与第二次 Acquire 验证见 §2 F1 条目。
- 跨字段一致快照：host `read_state()` 一次 seqlock 读 72 字节（偏移 64..135，覆盖 termios/winsize/fg_pgid/flush_seq/host_pid/guest_pid/eof_seq/eof_ack）。guest 的 `vseat_seat_read_state()` 一次读 64 字节（偏移 64..127，覆盖 termios 到 guest_pid），**不含** EOF 对；guest 的 `vseat_seat_eof_pending()` 另以一次 `read_field(128, 8)` 读取 `eof_seq`/`eof_ack` 对。两组快照不保证跨组原子；消费者不能假设 termios 与 EOF 计数来自同一瞬间。
- **EOF 错误三态（F2）**：`vseat_seat_eof_pending()` 返回 `1`（待处理 EOF 已确认）、`0`（无 EOF）、负 errno（`read_field`/`write_field` 失败，如 `-EBUSY`/`-EIO`）。`vseat_read_core`、canonical 循环及其它调用方遇负 errno 必须返回错误，不能当作“无 EOF”继续等待或丢失空缓冲 VEOF。host `Session::feed()` 对每个空缓冲 VEOF 调用 `bump_eof_seq()`，失败向调用方传播，不得丢弃；`vseat_handle_write` 读取共享页状态失败也返回错误，不得跳过 `TOSTOP` 检查。回归 `b4_eof_ack_fault`（锁页后 guest ack 写失败返回 EBUSY 且有界返回）与 `b4_host_eof_publish_fail`（锁页后 host feed VEOF 返回 EBUSY）已写，批次 4 真机未执行。
- 连续 N 个空缓冲 VEOF 在 guest 尚未读取时，host 每处理一个就 `eof_seq++` 一次，事件按序号保留；guest 每次 `read` 仅将 `eof_ack` 推进 `+1`，因此 N 个事件对应 N 次 0 字节读，不被一次 ack 合并（第三批真机历史证据；批次 4 F2 改动后待复验）。**多线程并发调用 `vseat_seat_eof_pending()` 的 ack 竞争未验证**（两个读者可能读到同一 `seq/ack` 后重复写同一 `ack+1`），不在此候选作并发保证。
- 并发边界：host 单控制线程为正常约定。

## 4. guest 可观察行为矩阵

标记含义：

- **历史真机已验（第三批基线）**：在批次 3 提交上有 App 域真机行为证据；批次 4 代码经过改动，最终候选需复验，不把旧读数冒充批次 4 读数。
- **已实现，新增用例未执行**：批次 4 已写入运行时用例／硬门标记，但无在线设备未执行，不能声称已有运行时证据。
- **仅代码路径/未单独验证**：只有实现代码，缺少独立运行时验证。
- **部分**：存在明确边界或只实现部分语义。
- **不支持**：未实现且不得声称。
- **未验证**：无运行时证据或未执行。
- **未决**：待后续单确认。

### 4.1 身份、tty 节点、读写与 ioctl

| 项目 | 结论 | 依据 |
|---|---|---|
| 初始会话／进程组 | 历史真机已验（第三批基线）：host `setsid()` 后 `pid == pgid == sid == guest_pid`；批次 4 F8 增加父进程无条件修复／校验及失败回收用例（未执行） | `unix.rs` pre_exec/`spawn_inner`；`b3_session_ctty` 历史读数；`b4_preexec_publish` 新用例 |
| `setsid()`（seat 配置） | 历史真机已验（第三批基线）：guest（含子进程）返回 -1/EPERM | `zd_sv.c` `__NR_setsid` 分支；`b3_session_ctty` |
| `setsid()`（非 seat 透传） | 已实现，新增用例未执行：plain 模式 fork 子进程调用 `setsid` 应成功；此前仅代码路径/未单独验证 | `b4_fd900_passthrough` plain 场景；`zd_sv.c` `!g_vseat.configured` 分支 |
| `getsid()`／`tcgetsid()` | 历史真机已验（第三批基线）：初始子进程及子进程继承 sid==guest_pid；`tcgetsid(0)` 经 `TIOCGSID` 返回 guest_pid；批次 4 坏页 `TIOCGSID` 校验未执行 | `zd_sv.c` `TIOCGSID` 分支；`b3_session_ctty`；`b4_seat_lost_rw` |
| `TIOCSCTTY` | 部分：历史真机已验（第三批基线）仅会话首进程自身幂等返回 0、其他进程 -EPERM；`arg` 被忽略；坏页 `-EIO` 新增用例未执行；无完整内核 tty 语义 | `zd_sv.c` `TIOCSCTTY` 分支；`b3_session_ctty`；`b4_seat_lost_rw` |
| `/dev/tty`、`/dev/pts/0` | 部分（虚拟 seat 流，不是内核节点）：历史真机已验（第三批基线）open 重开走 `vseat_open_seat_stream()`，`TCGETS`/`TIOCGSID` 可用，无 seat 流 fd 时 `-ENXIO`；坏页 `-EIO` 有旧 B1 控制面证据、批次 4 未复验；打开标志仅处理 `O_CLOEXEC`/`O_DIRECTORY`，忽略 `O_NONBLOCK` | `zd_sv.c` `vseat_open_seat_stream`/路径层；`b3_session_ctty`；B1 seat 隐藏/故障注入 |
| `fstat`/`stat` tty 身份、`isatty`（seat 流） | 历史真机已验（第一、三批基线）：seat 流伪装字符设备（major 136 / minor 0，st_dev 0x5a / st_ino 1）；仅 seat 流 fd 生效 | `vseat_fill_fake_stat`；B1 真机读数 |
| `fstat`/`stat`/`ioctl`/`readv`（非 seat fd，含 fd 900/1000） | 已实现，新增用例未执行：普通 fd 900／1000 的 pipe/socket/file 走宿主透传，不被 `-EBADF` 拒绝；此前仅代码路径/未单独验证 | `zd_sv.c` `is_internal_fd`/`vseat_fd_is_seat`；`b4_fd900_passthrough` |
| `read` | 历史真机已验（第二、三批基线）canonical/非规范/VMIN/VTIME/VEOF/后台读 SIGTTIN/EOF ack；批次 4 改非阻塞等待与错误传播后待复验 | `vseat_read_core`；B2/B3 历史读数；`b4_vtime_race`、`b4_eof_ack_fault` |
| `readv` 单 iovec | 历史真机已验（第三批基线）：等价 `read`，走 `vseat_read_core` | `vseat_handle_read` `a3==1` 分支；`b3_readv_semantics` |
| `readv` 多 iovec（基本合并／分散） | 历史真机已验（第三批基线）：iovcnt 1..1024、合并经 `vseat_read_core`、总读取封顶 4096 字节、短读合法、栈外 mmap 暂存避免 SIGSYS 栈溢出 | `vseat_handle_read`；`b3_readv_semantics`、B1 `seat_py_subprocess` |
| `readv` 边界：`iovcnt=0`/负数/`>1024`、坏 iovec、部分 scatter、4096 封顶 | 已实现，新增用例未执行；此前仅代码路径/未单独验证。`iovcnt<=0` 返回自定义 `-EINVAL`（Linux `readv(0)` 返回 0，F9 明确差异）；坏 iovec 返回 `-EFAULT`；多 iovec 读到后按 iovec 分散，scatter 阶段坏指针 `-EFAULT` 可能已消费输入 | `zd_sv.c` `vseat_handle_read`；`b4_readv_edges`（`readv-badargs`/`readv-partial`/`readv-badptr`/`readv-cap`） |
| `write`／`writev` | 历史真机已验（第二批基线）seat 写透传底层 socket（TOSTOP 时后台写先检查 SIGTTOU）；批次 4 新增“状态读取失败 fail-closed、坏页 write/writev 返回 `-EIO`”用例未执行 | `vseat_handle_write`；B2 TOSTOP/writev 历史读数；`b4_seat_lost_rw` |
| tty ioctl 支持面 | 历史真机已验（第一、三批基线）：`TCGETS`、`TCSETS`、`TCSETSW`、`TCSETSF`、`TIOCGWINSZ`、`TIOCSWINSZ`、`TIOCGPGRP`、`TIOCSPGRP`、`TIOCGPTN`、`TIOCSPTLCK`、`TIOCGSID`、`TIOCSCTTY`；`FIONBIO`/`FIOASYNC`/`FIOCLEX`/`FIONCLEX`/`FIONREAD`/`TIOCINQ` 透传底层 socket；未知 request 且目标是 seat fd 返回 `-ENOTTY`；批次 4 新增 `TIOCSPGRP` 归属校验与坏页 `TIOCGSID`/`TIOCSCTTY` 检查未执行 | `vseat_handle_ioctl`；B1/B3 历史读数；`b4_signals_ownership`、`b4_seat_lost_rw` |

### 4.2 termios 字段与语义

| 字段／能力 | 结论 | 说明与依据 |
|---|---|---|
| `VMIN`/`VTIME` | 历史真机已验（第二、三批基线）四组合；批次 4 F7 改非阻塞等待后待复验 | `M>0/T=0` 凑 VMIN（该组合无 VTIME 上界，按 POSIX 可阻塞等待 VMIN，走阻塞 read 循环）；`M=0/T>0` 超时或首字节；`M>0/T>0` 首字节后分片；`0/0` 立即返回；canonical 及 `VMIN=0`/`VMIN>0&&VTIME>0` 路径使用 `recvfrom(..., MSG_DONTWAIT)` + `ppoll` + 绝对单调时钟截止，poll 可读被其他读者消费时按剩余时限继续等待，不无限阻塞；`b4_vtime_race` 并发超时用例已写未执行 |
| `VEOF` | 历史真机已验（第二、三批基线）：canonical 部分行立即交付；空缓冲返回 0；连续空缓冲 VEOF→多次 0 字节读；EOF 后输入不丢；批次 4 F2 三态错误传播改动后待复验；多线程并发 ack 未验证 | `vseat_read_core`/`vseat_seat_eof_pending`；B2/B3 历史读数；`b4_eof_ack_fault` |
| `VERASE`/`VKILL`/`VWERASE`/`VREPRINT`/`VLNEXT` | 历史真机已验（第二批基线） | canonical 行编辑，`IEXTEN` 门控（ERASE/KILL 受 ICANON；WERASE/RPRINT/LNEXT 受 IEXTEN）；stty 可观察；B2 读数 |
| `VINTR`/`VQUIT`/`VSUSP` | 历史真机已验（第二批基线） | `ISIG` 下分别向共享页 `fg_pgid` 对应进程组发 SIGINT/SIGQUIT/SIGTSTP；`NOFLSH` 控制信号字符前是否清输入；批次 4 增加 host 归属校验后待复验 |
| `ICANON`/`ISIG`/`IEXTEN` | 历史真机已验（第二批基线） | 开关语义覆盖；`ICANON` 关闭走 VMIN/VTIME 非规范路径 |
| `ECHO`/`ECHOE`/`ECHOK`/`ECHOCTL`/`ECHOKE` | 历史真机已验（第二批基线） | 回显、擦除／杀行／控制字符／KILL 回显控制 |
| `ECHONL` | 已实现，新增用例未执行；此前仅代码路径/未单独验证 | canonical 行规程在 ECHO 关闭且 ECHONL 置位时回显换行；`b4_echonl` 用例已写未执行 |
| `NOFLSH` | 已实现，新增用例未执行；此前仅代码路径/未单独验证 | `NOFLSH` 置位时信号字符不清输入；`b4_noflsh` 用例已写未执行 |
| `TOSTOP` | 历史真机已验（第二批基线） | 后台组写 seat 触发 SIGTTOU，`fg` 后可写；批次 4 状态读取失败时不再跳过 TOSTOP 检查（坏页用例未执行） |
| `OPOST`/`ONLCR` | 历史真机已验（第二批基线） | guest 输出与回显经 `OutputPost` 将 NL 转 CRNL，不重复已有 CR；B2 单测与 `stty` 检验 |
| `ICRNL` | 历史真机已验（第二批基线） | 输入 CR→NL；B2 默认 termios 与行规程单测 |
| 共享页往返与 `stty` | 历史真机已验（第二批基线） | `TCGETS`/`TCSETS(W/SF)` 经共享页一致；`stty` 修改/恢复正常；B2 读数 |
| `IXON`/`IXOFF`/`VSTART`/`VSTOP` 软件流控 | 不支持 | 无 START/STOP 流控实现；字段仅随 termios 结构往返，不产生流控行为 |
| `VEOL`/`VEOL2` | 不支持 | 不作为附加行结束符 |
| `PARMRK`/`ISTRIP`/`INLCR`/`IGNCR` | 不支持 | 未做输入奇偶标记/去高位/CR 映射保留等语义 |
| 波特率/`CSIZE`/`PARENB`/硬件流控位 | 部分（仅结构往返） | 可经 termios/ioctl/stty 观察，不驱动真实硬件或串口 |
| `tcflow`、完整 `tcflush` | 不支持 | 仅保留 `TCSETSF` 递增 `flush_seq` 清宿主未交付 canonical 缓冲；不实现完整 POSIX `tcflow`/`tcflush`。`TCSETSF` 写 termios 与递增 `flush_seq` 是两次独立共享页写，非原子：中间窗口内 host 可能先观察到新 termios 而尚未看到冲刷请求（F9） |
| 完整 POSIX 字符类/信号扩展 | 不支持 | 未实现 `VDISCARD` 等其余 c_cc 特殊字符语义 |

### 4.3 信号、作业控制、resize 与会话

| 项目 | 结论 | 依据 |
|---|---|---|
| Ctrl-Z → SIGTSTP、`bg`/`fg`/`jobs` | 历史真机已验（第二批基线） | B2 `b2_job_control`：前台 `sleep` Ctrl-Z→jobs stopped→`bg` running→`fg` 后 Ctrl-C 仅中断前台，shell 存活；SIGCONT 由 shell `fg`/`bg` 发起；批次 4 host 归属校验后待复验 |
| 后台读 SIGTTIN（默认） | 历史真机已验（第二批基线） | B2 `b2_sigttin`：后台 helper 读 seat 停，fg 恢复后读到 `hello\n` |
| 后台读 SIGTTIN（忽略／阻塞） | 已实现，新增用例未执行；此前仅代码路径/未单独验证 | 忽略或阻塞 SIGTTIN 时后台读返回 `-EIO`（fail-closed，不挂起）；`b4_sigttin_ignore_block` 用例已写未执行 |
| 后台写 SIGTTOU／`TOSTOP` | 历史真机已验（第二批基线） | B2 `b2_sigttou_tostop`：`stty tostop` 后后台写停，fg 恢复写成功 |
| 后台 `tcsetpgrp`（TIOCSPGRP） | 历史真机已验（第二批基线） | B2 `b2_bg_tcsetpgrp`：后台调 TIOCSPGRP 停，fg 恢复成功；批次 4 加归属校验后合法路径待复验 |
| `TIOCSPGRP` 非法目标 | 已实现，新增用例未执行：host pid／host pgid 返回 `-EPERM`（或 `-ESRCH`），不存在组返回 `-ESRCH`，合法自身 pgid 返回 0；此前仅 `pgid>1` 检查 | `zd_sv.c` `vseat_pgid_session_status`/`TIOCSPGRP`；`b4_signals_ownership` |
| 共享页 `fg_pgid` 与 host 信号一致／归属校验 | 历史合法路径见第二批基线；批次 4 新增归属校验：每次发信号前重新读共享页 `fg_pgid`，`pgid<=1`→`-ESRCH`、非 guest 会话→`-EPERM` 且不 kill；伪造 canary 负例与合法正例用例已写未执行 | `unix.rs` `Session::feed`/`resize`/`check_guest_signal_target`/`proc_has_session_pgrp`；`b4_signals_ownership` |
| `SIGWINCH`／resize | 历史真机已验（第二批基线，host/探测端 resize）：`Session::resize` 更新 winsize 并向 fg_pgid 发 SIGWINCH；B2 `watch`/`less` 各 7 次 resize；批次 4 加归属校验后合法路径待复验；真实 Android 屏幕尺寸到 seat 的生产接线未做 | `unix.rs` `resize`；B2 读数；`b4_signals_ownership`（非法 fg 负例未执行） |
| 多 seat／多窗口 | 不支持（当前生产单窗口不依赖，可后补） | 单窗口 `SessionManager` 主 pane + 至多一 split；不在本扩展契约范围，未来单独立项 |
| 控制终端完整内核语义 | 部分：仅上述最小对齐 | `setsid`/`TIOCSCTTY`/`getsid`/`tcgetsid` 有明确确定行为；不实现内核 tty/ctty 栈、不虚拟完整 `/dev/tty` 语义，不替换 `zd_pty` |

### 4.4 VEOF、readv 与边界收口

- **连续空缓冲 VEOF**：host 每次 `feed()` 对每个空缓冲 VEOF 事件递增一次 `eof_seq`；guest `vseat_seat_eof_pending()` 只在一次读取中消耗一个 `eof_ack + 1`。第三批历史真机 `b3_veof_multi`：连发两个空缓冲 VEOF 后 guest 连续两次 `read` 均返回 0，随后读到 `tail\n`（5 字节），证明不合并、不丢后续输入；批次 4 F2 改动后待复验（`b4_eof_ack_fault` 未执行）。
- **EOF ack 失败**：`read_field`/`write_field` 失败返回负 errno，调用方返回错误，不把失败当“无 EOF”；host `bump_eof_seq` 失败传播。多线程并发 EOF ack **未验证**。
- **多 iovec `readv`**：不再旁路到宿主 `readv`；统一走 `vseat_read_core` 后按 iovec 分散。边界面：单次 4096 字节封顶（短读合法）、栈外 mmap 暂存避免 SIGSYS 处理栈溢出、scatter 阶段 EFAULT 可能已消费输入；`iovcnt<=0`/大于 1024 返回自定义 `-EINVAL`；坏 iovec 返回 `-EFAULT`；单一 iovec 不受 4096 封顶且等同 `read`。其中 `b4_readv_edges` 覆盖 iovcnt 0／-1／1025、坏 iovec、部分 scatter、坏指针与 4096 封顶（用例已写，批次 4 真机未执行；此前仅代码路径/未单独验证的条目不得按已验处理）。
- **边界清单（F9）**：
  - `TCSETSF` 写 termios 与递增 `flush_seq` 非原子，存在先后窗口，不承诺与行规程冲刷的原子快照。
  - `TIOCSCTTY` 忽略 `arg`；不实现跨会话抢占或 `force` 语义。
  - `readv(iovcnt=0)` 在 seat fd 上返回 `-EINVAL`（自定义边界，与宿主内核 `readv(0)=0` 不同）；负数与 `>1024` 同样 `-EINVAL`。
  - `/dev/tty`、`/dev/pts/0` 重开忽略 `O_NONBLOCK` 等标志，仅处理 `O_CLOEXEC`/`O_DIRECTORY`；无 seat 流 fd 返回 `-ENXIO`。
  - `vseat_seat_pre_exec`、`vseat_seat_remap_after_exec`、`readv` 暂存区释放中的 `munmap` 返回值被忽略（best-effort 释放），不构成资源或安全保证。
  - 坏页下新增 `TIOCGSID`/`TIOCSCTTY` 检查、坏页 `read`/`readv`/`write`/`writev` fail-closed 用例已写未执行；此前历史 B1 坏页证据只覆盖当时已存在的控制面操作。
  - 多 seat／多窗口、真实 Android 屏幕 resize 生产接线、完整 POSIX termios、并发 EOF ack 继续列为不支持或未验证，不因本候选而改变。

## 5. 生命周期、失败语义与保护边界

- **初始化**：共享页创建/mmap 失败 host 不启动 guest；guest 端 magic/version/page_size 或 fd 桥校验失败进入 `failed` fail-closed，不回落普通 socket；旧 198 在 guest 代码前关闭，guest 看到 EBADF/ENOENT，`/proc/self/fd` 不列内部 fd。
- **seat 丢失／坏页（F4）**：配置了 seat 的 guest 在 seat failed／inactive 时，seat 流上的 `read`/`readv`/`write`/`writev`、`fstat`、tty ioctl（含 `TCGETS`、`TIOCGSID`、`TIOCSCTTY`、`TIOCGPGRP` 等）及 `/dev/tty`、`/dev/pts/0` open 一律 `-EIO`，不回落原始 socket；非 seat 的诊断 fd（BadSeatPage 测试夹具使用独立 socketpair fd 199）不属于 seat 流，只用于错误标记输出。既有 B1 `seat_lost` 控制面证据来自旧基线；批次 4 `b4_seat_lost_rw` 覆盖坏页 `read`/`readv`/`write`/`writev`/`TIOCGSID`/`TIOCSCTTY` 的 `-EIO`（用例已写未执行）。
- **seat 错误传播（F2）**：`vseat_read_core` 所有 EOF 查询失败返回负 errno；`vseat_send_fg_signal`、`vseat_handle_write` 读共享页失败返回错误而不是继续或跳过 TOSTOP；host `feed()` 写 guest 字节、EOF 发布、信号发送错误均返回错误，`resize()` 写 winsize 或信号错误均返回错误。相关故障注入用例已写未执行。
- **发布与校验（F8）**：pre_exec 失败使 spawn 失败；父进程 spawn 后无条件写回并校验 `guest_pid`/`fg_pgid`，不一致则 kill/reap 子进程并失败关闭；`b4_preexec_publish` 未执行。
- **跨 exec**：每次 guest 内 exec 后重新映射同一 seat fd 对象；内部 fd 不被 CLOEXEC 扫描关闭；fd 198 不重现；B1 `exec_seat`/`seat_close_range_exec`/`seat_fd_hidden` 覆盖（历史基线，批次 4 未复验）。
- **进程回收**：host `waitpid` 回收 guest，崩溃/信号只影响该 guest，不影响 App（B1 crash_reap 历史证据；批次 4 未复验）。
- **保护边界**：内部 fd 保护依赖 `zd_sv` 的 SIGSYS trap 层，是同地址空间原型，**不是安全沙箱，不隔离恶意 guest**；guest 可主动破坏自身内存/正常调用被拦截之外的资源，也可直接改共享页（因此 host 信号归属校验独立于 guest 侧 `TIOCSPGRP` 检查）；只针对正常程序（shell、Python、全屏 TUI、close_range/exec/子进程）保护 seat 通道。

## 6. 测试与证据门（候选）

- 原 `zd_sv` 固定硬门：28 项（DEBIAN/FULL_ROOTFS/MT/EXEC/ROBUST_LIST/AT_RANDOM/EXEC_MODE/GAPS/INSTALL/PATHS/BINDS/FD_META/PATHFUZZ/IO_URING setup+enter/PIDFD/PROC_FD variant+view/POLICY/REVIEW4/CLOEXEC_RAW/REVIEW5/REVIEW6/P2E_BIND_PEER/HOTPATH_ADV/REGRESS/ALL_EXIT_OK 等），不得弱化；批次 4 未改冻结门禁，App 域探针未执行故无新读数。
- 第一批 `ZD_VSEAT_*` 硬门与 11 项用例（static_raw_basic、crash_reap、exec_seat、seat_lost、winch、bash_interactive、dash_interactive、read_line_static、seat_close_range_exec、seat_py_subprocess、seat_fd_hidden）全回归；第二批 11 项用例与 `ZD_VSEAT_T35A_B2_HARD_GATE_OK`；第三批 3 项用例（`b3_session_ctty`、`b3_veof_multi`、`b3_readv_semantics`）与 B3 硬门。以上均为历史基线证据，批次 4 最终代码需重新执行（当前无在线设备，未执行）。
- 批次 4 新增 11 项用例与标记（源码已接入 host 套件与 MainActivity／`run-probe.sh` 硬门）：
  - `b4_eof_ack_fault` → `ZD_VSEAT_B4_EOF_ACK_FAULT_OK`
  - `b4_seat_lost_rw` → `ZD_VSEAT_B4_SEAT_LOST_RW_OK`
  - `b4_fd900_passthrough` → `ZD_VSEAT_B4_FD900_PASSTHROUGH_OK`
  - `b4_echonl` → `ZD_VSEAT_B4_ECHONL_OK`
  - `b4_noflsh` → `ZD_VSEAT_B4_NOFLSH_OK`
  - `b4_sigttin_ignore_block` → `ZD_VSEAT_B4_SIGTTIN_IGNORE_BLOCK_OK`
  - `b4_readv_edges` → `ZD_VSEAT_B4_READV_EDGES_OK`
  - `b4_vtime_race` → `ZD_VSEAT_B4_VTIME_RACE_OK`
  - `b4_signals_ownership` → `ZD_VSEAT_B4_SIGNALS_OWNERSHIP_OK`
  - `b4_preexec_publish` → `ZD_VSEAT_B4_PREEXEC_PUBLISH_OK`
  - `b4_host_eof_publish_fail` → `ZD_VSEAT_B4_HOST_EOF_PUBLISH_FAIL_OK`
  - 套件成功标记 `ZD_VSEAT_T35A_B4_OK`、总硬门 `ZD_VSEAT_T35A_B4_HARD_GATE_OK`；失败 `ZD_VSEAT_T35A_B4_FAIL=1`/`ZD_VSEAT_T35A_B4_HARD_GATE_FAIL=1`。用例已写入并完成构建，但批次 4 真机未执行，不产生新 `app_result.txt` 读数。
- host Rust 手工验证（批次 4）：
  - Windows：`cargo fmt --check` 通过；`cargo test --locked --offline` 实跑 20 passed（`ldisc` 15 + `seat` 5；`unix.rs` 因 `#![cfg(unix)]` 在 Windows 不编译；`main` 0、doc 0）；`cargo clippy --all-targets --locked --offline -- -D warnings` 通过；`cargo check --target aarch64-linux-android --locked --offline` 通过。
  - 源码测试计数：15 `ldisc` + 5 `seat` + 3 `unix` = 23 个测试函数（`unix` 含既有 1 个 + 批次 4 新增 2 个：`bump_eof_seq_propagates_write_failure`、`seqlock_concurrent_writer_reader_never_torn`）。Unix／Android 平台 `cargo test` **未执行**（无可用 Unix cargo 运行环境；arm64 仅做 `cargo clippy --all-targets --target aarch64-linux-android` 与 `cargo check --all-targets --target aarch64-linux-android` 编译检查，新增 unix 测试未实跑）。契约与报告按平台分别记录，不把 Windows 20 tests 当 Unix 计数。
- 仓库门禁：`bash tools/zd-sv/check-declarations.sh`（files=35）、Git Bash `bash -n tools/zd-sv/probe/run-probe.sh`、`python3 tools/check-security-gates.py`、`git diff --check 916a26b..HEAD`（提交后最终复核记录在批次 4 报告）。
- F1 ARM64 证据：带符号构建命令、产物 SHA、`read_state`/`feed` 反汇编片段见批次 4 报告；guest `libzd_sv.so` 反汇编含 `dmb ishld=6`、`dmb ish=4`、`ldar=14`、`stlr=14`（计数随构建记录）。Windows x86 并发通过不替代 ARM64 内存序证据。
- 有效单文件变异：要求至少 2 个覆盖本轮新回归（如关闭 EOF 错误传播、改变 fd 判定、关闭发布校验），红→仅恢复被改文件→绿；**批次 4 因无在线设备未执行端到端红绿变异**，报告如实标为未执行／待设备恢复后复验，不伪造红绿读数。
- 证据基线：第三批 App 域最终绿与变异证据见 `docs/ZD-VSEAT-T35A-BATCH3-20261229.md` 与 `%TEMP%\zd_vseat_t35a_b3_final_out`，第一批、第二批旧证据目录未覆盖；批次 4 新目录 `%TEMP%\zd_vseat_t35a_b4_final_out` 仅含当前 HEAD 构建产物、构建日志、F1 反汇编与符号证据，无新 `app_result.txt`／设备日志。

## 7. 明确非目标

- 多 seat／多窗口（当前生产单窗口主 pane + 最多一 split 不依赖，可后补）。
- 真实 Android 屏幕尺寸到 seat resize 的生产接线（仅 host/探测端 resize 历史验证）。
- 完整 POSIX termios、完整内核 tty/ctty 栈、内核 PTY 替换。
- `zd_vt` 终端仿真/显示核心接线；生产 `zd_pty`／`zd_session`／`zd_proot`／生产 APK 接入。
- guest 侧 C→Rust 迁移；T35 D；四臂性能；16KB/x86_64 运行时（本批仅 arm64 构建与静态证据，不是运行时验证）。
- 安全沙箱或恶意 guest 隔离；本扩展只提供正常 guest 程序的终端交互语义与 seat 通道保护。
- 批次 4 不扩成 Rust 化、生产接入、多 seat/多窗口、完整 POSIX tty 或新功能；只处理 F1–F9 及为它们必需的测试/契约修订。

## 8. 结论与未决项

本候选将“当前单窗口终端 App 依赖的终端交互语义 + 会话/控制终端最小对齐 + 共享页/seat 失败边界 + 独立 review F1–F9 收口”整理为验收清单。F1–F3、F5、F7、F8 的代码修复和 F2/F4/F5/F6/F8/F9 的运行时用例已写入批次 4 分支并通过静态编译／Windows 可运行单测；但批次 4 真机 App 域探针、Unix 平台 `cargo test`、端到端变异与 F6/F9 新增用例的运行时读数均**未执行**（无在线设备／无 Unix cargo 运行环境）。因此：

- 本文仍为**候选，未冻结**；不创建冻结记录、不打 tag、不合并 `proto/zd-sv`、不修改冻结契约。
- 待复验项：批次 4 全量 App 域探针（原 28 固定门 + 第一/二/三批 25 项 + 新增 11 项）、`b4_*` 全部新用例、Unix `cargo test`（含 3 个 unix 测试）、至少 2 个覆盖新回归的单文件红绿变异、设备端检查 F5 `/proc` 归属扫描与 F7 并发超时行为。
- 在复验与独立复审通过前，不得宣称已支持现代工具链、可替换 proot、完整内核 tty 或安全沙箱；候选不改变这些既定边界。