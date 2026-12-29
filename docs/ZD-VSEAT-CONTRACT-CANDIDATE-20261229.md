# 证道·虚席 T35 A 扩展契约候选（2026-12-29）

状态：候选，未冻结

本文是 `zd_sv` 用户态终端扩展（`zd_vseat`）的契约候选，不是冻结记录，不创建 tag，不合并 `proto/zd-sv`，也不修改或替换既有非 PTY 冻结契约。

## 1. 适用基线与冻结契约关系

- 基线：`b0a5b921ac9cde09f8a846b02950fe3fea8d22f9`（T35 A 第二批验收后）。
- 原非 PTY 冻结对象保持不变：`proto/zd-sv` 为 `d5e7ffc6…`，冻结 tag `accept/20261228/zd-sv-contract` 及其对象、`docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md` 均未改动。
- 关系：`zd_sv` 继续是冻结的 C 版系统调用虚拟化原型；`zd_vseat` 是其上的用户态终端 seat／行规程扩展，由 host `zd_vseat_host` + guest 侧 `libzd_sv.so`（`tools/zd-sv/zd_sv.c`）共同实现。本候选只描述新增终端边界的可观察语义、共享页 ABI 与证据门；是否冻结、何时冻结由后续验收单决定。
- 命名：新代码、二进制、标记、文档统一使用 `zd_vseat`／`ZD_VSEAT_*`／`vseat-host`／`zd_vseat_host`；冻结 C 版 `zd_sv`／`libzd_sv.so`／`ZD_SV_*` 仅按原技术名保留。

## 2. 进程与通道架构

- **host**：`tools/zd-sv/vseat-host/src/`，入口 `zd_vseat_host`。创建 memfd 共享页（失败回退文件）并映射 `MAP_SHARED`，创建 `UnixStream::pair()`（master／slave），在 guest 监听线程读取 guest 输出，将行规程回显与输出交给观察端。
- **guest**：通过 `--launcher`/`--preload` 启动 `libzd_sv.so`，fd 0/1/2 指向 socketpair slave；启动桥固定号 198（`ZD_VSEAT_FD=198`）只在启动瞬间存在，`vseat_init()` 在任何 guest 代码前把 seat fd 迁入 ≥900 的内部保护域，关闭 198 并删除环境变量；`close_range`、`fcntl`、`dup`、`fstat`、目录枚举和 exec CLOEXEC 扫描均跳过内部 fd。
- **seat 页**：memfd 4096 字节，含 magic/version/page_size、seqlock、termios、winsize、fg_pgid、flush_seq、host_pid、guest_pid、eof_seq/eof_ack；host 为唯一权威副本，guest 经同一 memfd 映射读写。
- **进程组与会话所有权**（T35 A 第三批对齐单窗口边界）：
  - host `pre_exec` 在 guest 启动前调用 `setsid()`，使初始 guest 成为新会话首进程和进程组首进程：`sid == pgid == pid == guest_pid`，并把该 pid 发布到共享页 `guest_pid`（`unix.rs` 的 `ffi::setsid` 与 `spawn_inner` pre_exec；`preexec_set_guest_pid`）。
  - 初始 `fg_pgid = guest_pid`。之后前台进程组由 guest `TIOCSPGRP`／`tcsetpgrp` 更新共享页；host 仅按共享页 `fg_pgid` 向 `-fg_pgid` 发 job-control 信号，不以“杀前台组”替代逐信号语义。
  - guest 调用 `setsid()`：在 seat 已配置时固定返回 `-EPERM`，禁止 guest 再建新会话脱离 seat 的会话归属；非 seat 进程保持原有透传行为。子进程继承父进程的 session／process group（除非 guest 内做普通 `setpgid` 分前台／后台组），不能另建会话。
  - `getsid(pid)`：不设 trap，由真实宿主内核对 guest 返回；初始 guest 因 host `setsid()` 得到 `sid == guest_pid`，子进程继承同一 sid。
  - `tcgetsid(fd)`：seat fd 上经 `TIOCGSID` 返回共享页 `guest_pid`；库函数端真机实测与 `getsid` 一致。
  - `TIOCSCTTY`：仅当调用者满足 `pid == pgrp == sid == guest_pid` 时幂等返回 0；其他 guest 进程（包括未建新会话的子进程）返回 `-EPERM`。不实现内核 tty 栈，不改变控制终端状态。seat 失效时 `TIOCGSID`／`TIOCSCTTY` 失败关闭返回 `-EIO`。
  - `/dev/tty` 与 `/dev/pts/0`：经 `zd_sv` 路径层拦截走 `vseat_open_seat_stream()`，优先 `F_DUPFD` 当前 guest 的 seat 流 fd；没有 seat 流 fd 返回 `-ENXIO`，seat 映射失败返回 `-EIO`。这是虚拟 seat 流，不是内核控制终端节点。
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

- 写者：持有 `lock` 后把 `seq` 置为奇数，逐字节写目标字段，再置为偶数并释放；抢锁最多 10000 次，失败 `-EBUSY`。读者：检查 `seq` 为偶，读取后复核同一 `seq` 才接受；最多 1024 次重试，失败 `-EIO`。
- 跨字段一致快照：host `read_state()` 一次 seqlock 读 72 字节（偏移 64..135，覆盖 termios/winsize/fg_pgid/flush_seq/host_pid/guest_pid/eof_seq/eof_ack）。guest 的 `vseat_seat_read_state()` 一次读 64 字节（偏移 64..127，覆盖 termios 到 guest_pid），**不含** EOF 对；guest 的 `vseat_seat_eof_pending()` 另以一次 `read_field(128, 8)` 读取 `eof_seq`/`eof_ack` 对。两组快照不保证跨组原子；消费者不能假设 termios 与 EOF 计数来自同一瞬间。
- `vseat_seat_eof_pending()` 读 `seq`/`ack`：若 `seq == ack` 无待处理 EOF；否则写 `ack + 1`（一次空缓冲 EOF 对应一次 0 字节读），写失败返回错误。host 每处理一个空缓冲 VEOF 事件对 `eof_seq` 递增一次；连续 N 个空缓冲 VEOF 在 guest 尚未读取时保留 N 个事件，不被一次 ack 吞并。
- 并发边界：host 单控制线程为正常约定；多线程同时读 seat 的 ack 竞争未验证，不在此候选作保证。

## 4. guest 可观察行为矩阵

标记含义：**已实现且有证据**＝本批或前两批在 App 域真机有行为用例；**部分**＝存在明确边界或仅结构往返；**不支持**＝未实现且不得声称；**未验证**＝无运行时证据；**未决**＝待后续单确认。

### 4.1 身份、tty 节点、读写与 ioctl

| 项目 | 结论 | 依据 |
|---|---|---|
| 初始会话／进程组 | 已实现且有证据：host `setsid()` 后 `pid == pgid == sid == guest_pid`；父 fg 仍为 guest_pid | `unix.rs` pre_exec；`b3_session_ctty` 真机读数 |
| `setsid()` | 已实现且有证据：seat 配置下 guest（含子进程）返回 -1/EPERM；非 seat 透传 | `zd_sv.c` `#ifdef __NR_setsid` 分支；`b3_session_ctty` |
| `getsid()`／`tcgetsid()` | 已实现且有证据：初始子进程及子进程继承 sid==guest_pid；`tcgetsid(0)` 走 `TIOCGSID` 返回 guest_pid | `zd_sv.c` `TIOCGSID` 分支；`b3_session_ctty` |
| `TIOCSCTTY` | 部分：仅会话首进程自身幂等返回 0；其他进程 -EPERM；无完整内核 tty 语义 | `zd_sv.c` `TIOCSCTTY` 分支；`b3_session_ctty` |
| `/dev/tty`、`/dev/pts/0` | 部分（虚拟 seat 流，不是内核节点）：open 重开走 `vseat_open_seat_stream()`，`TCGETS`/`TIOCGSID` 可用；无 seat 流 fd 时 `-ENXIO`，seat 失效 `-EIO` | `zd_sv.c:2842` 起；`b3_session_ctty` 与 B1 seat 隐藏/故障注入 |
| `fstat`/`stat` tty 身份、`isatty` | 已实现且有证据：seat 流伪装字符设备（major 136 / minor 0，st_dev 0x5a / st_ino 1）；仅 seat 流 fd 生效 | `vseat_fill_fake_stat`；B1 真机读数 |
| `read` | 已实现且有证据：canonical/非规范/VMIN/VTIME/VEOF/后台读 SIGTTIN/EOF ack | `vseat_read_core`；B2 及 B3 `b3_veof_multi` |
| `readv` 单 iovec | 已实现且有证据：等价 `read`，走 `vseat_read_core` | `vseat_handle_read` `a3==1` 分支 |
| `readv` 多 iovec | 部分：`iovcnt` 1..1024；合并语义经 `vseat_read_core`（canonical/VMIN/VTIME/EOF 生效）；单次总读取封顶 4096 字节（短读合法）；iovcnt 非法 `-EINVAL`；scatter 阶段坏指针 `-EFAULT` 可能已消费输入 | `zd_sv.c` `vseat_handle_read`；`b3_readv_semantics` |
| `write`／`writev` | 已实现且有证据：seat 写透传底层 socket（TOSTOP 时后台写先检查 SIGTTOU）；`writev` 多 iovec 透传内核 socket `writev` | `vseat_handle_write`；B2 TOSTOP/writev 覆盖 |
| tty ioctl 支持面 | 已实现且有证据：`TCGETS`、`TCSETS`、`TCSETSW`、`TCSETSF`、`TIOCGWINSZ`、`TIOCSWINSZ`、`TIOCGPGRP`、`TIOCSPGRP`、`TIOCGPTN`、`TIOCSPTLCK`、`TIOCGSID`、`TIOCSCTTY`；`FIONBIO`/`FIOASYNC`/`FIOCLEX`/`FIONCLEX`/`FIONREAD`/`TIOCINQ` 透传底层 socket | B1 ioctl 表、B3 `TIOCGSID`/`TIOCSCTTY`；未知 request 且目标是 seat fd 返回 `-ENOTTY` |
| 非 seat fd | 已实现且有证据：`ioctl`/`fstat`/`readv` 等原样宿主透传，不拦截无关程序调用 | `vseat_handle_ioctl`/`vseat_handle_read` 前置判断 |

### 4.2 termios 字段与语义

| 字段／能力 | 结论 | 说明与依据 |
|---|---|---|
| `VMIN`/`VTIME` | 已实现且有证据 | 四组合：M>0/T=0 凑 VMIN；M=0/T>0 超时或首字节；M>0/T>0 首字节后分片；0/0 立即返回 0；覆盖 `read` 与多 iovec `readv`；B2/B3 读数 |
| `VEOF` | 已实现且有证据 | canonical 部分行立即交付；空缓冲返回 0；连续空缓冲 N 个 VEOF → N 次 0 字节读；EOF 后输入不丢；B2/B3 读数 |
| `VERASE`/`VKILL`/`VWERASE`/`VREPRINT`/`VLNEXT` | 已实现且有证据 | canonical 行编辑，`IEXTEN` 门控（ERASE/KILL 受 ICANON；WERASE/RPRINT/LNEXT 受 IEXTEN）；stty 可观察；B2 读数 |
| `VINTR`/`VQUIT`/`VSUSP` | 已实现且有证据 | `ISIG` 下分别向共享页 `fg_pgid` 对应进程组发 SIGINT/SIGQUIT/SIGTSTP；`NOFLSH` 控制信号字符前是否清输入；B2 读数 |
| `ICANON`/`ISIG`/`IEXTEN` | 已实现且有证据 | 开关语义覆盖；`ICANON` 关闭走 VMIN/VTIME 非规范路径 |
| `ECHO`/`ECHOE`/`ECHOK`/`ECHOCTL`/`ECHOKE`/`ECHONL` | 已实现且有证据（ECHONL 按 canonical 行规程实现） | 回显、擦除／杀行／控制字符／KILL 回显控制；B2 读数 |
| `NOFLSH`/`TOSTOP` | 已实现且有证据 | NOFLSH 信号前不清输入；TOSTOP 时后台组写 seat 触发 SIGTTOU，`fg` 后可写；B2 读数 |
| `OPOST`/`ONLCR` | 已实现且有证据 | guest 输出与回显经 `OutputPost` 将 NL 转 CRNL，不重复已有 CR；B2 单测与 `stty` 检验 |
| `ICRNL` | 已实现且有证据 | 输入 CR→NL；B2 默认 termios 与行规程单测 |
| 共享页往返与 `stty` | 已实现且有证据 | `TCGETS`/`TCSETS(W/SF)` 经共享页一致；`stty` 修改/恢复正常；B2 读数 |
| `IXON`/`IXOFF`/`VSTART`/`VSTOP` 软件流控 | 不支持 | 无 START/STOP 流控实现；字段仅随 termios 结构往返，不产生流控行为 |
| `VEOL`/`VEOL2` | 不支持 | 不作为附加行结束符 |
| `PARMRK`/`ISTRIP`/`INLCR`/`IGNCR` | 不支持 | 未做输入奇偶标记/去高位/CR 映射保留等语义 |
| 波特率/`CSIZE`/`PARENB`/硬件流控位 | 部分（仅结构往返） | 可经 termios/ioctl/stty 观察，不驱动真实硬件或串口 |
| `tcflow`、完整 `tcflush` | 不支持 | 仅保留 `TCSETSF` 递增 `flush_seq` 清宿主未交付 canonical 缓冲；不实现完整 POSIX `tcflow`/`tcflush` |
| 完整 POSIX 字符类/信号扩展 | 不支持 | 未实现 `VDISCARD` 等其余 c_cc 特殊字符语义 |

### 4.3 信号、作业控制、resize 与会话

| 项目 | 结论 | 依据 |
|---|---|---|
| Ctrl-Z → SIGTSTP、`bg`/`fg`/`jobs` | 已实现且有证据 | B2 `b2_job_control`：前台 `sleep` Ctrl-Z→jobs stopped→`bg` running→`fg` 后 Ctrl-C 仅中断前台，shell 存活；SIGCONT 由 shell `fg`/`bg` 发起 |
| 后台读 SIGTTIN | 已实现且有证据 | B2 `b2_sigttin`：后台 helper 读 seat 停，fg 恢复后读到 `hello\n`；忽略/阻塞时 fail-closed -EIO |
| 后台写 SIGTTOU／`TOSTOP` | 已实现且有证据 | B2 `b2_sigttou_tostop`：`stty tostop` 后后台写停，fg 恢复写成功 |
| 后台 `tcsetpgrp`（TIOCSPGRP） | 已实现且有证据 | B2 `b2_bg_tcsetpgrp`：后台调 TIOCSPGRP 停，fg 恢复成功 |
| 共享页 `fg_pgid` 与 host 信号一致 | 已实现且有证据 | 每次 host 发信号前重新读共享页 fg_pgid（`unix.rs` `Session::feed`），按 `-fg_pgid` 投递；B2 作业控制与前台切换 |
| `SIGWINCH`／resize | 已实现（host/探测端 resize）；生产接线未做 | `Session::resize` 更新 winsize 并向 fg_pgid 发 SIGWINCH；B2 `watch`/`less` 各 7 次 resize 读取快照与行列增长；真实 Android 屏幕尺寸到 seat 的生产接线未接 |
| 多 seat／多窗口 | 不支持（当前不需要，可后补） | 单窗口 `SessionManager` 主 pane + 至多一 split；不在本扩展契约范围，未来单独立项 |
| 控制终端完整内核语义 | 部分：仅上述最小对齐 | `setsid`/`TIOCSCTTY`/`getsid`/`tcgetsid` 有明确确定行为；不实现内核 tty/ctty 栈、不虚拟完整 `/dev/tty` 语义，不替换 `zd_pty` |

### 4.4 VEOF 与 readv 的边界收口（本批）

- **连续空缓冲 VEOF**：host 每次 `feed()` 对每个空缓冲 VEOF 事件递增一次 `eof_seq`；guest `vseat_seat_eof_pending()` 只在一次读取中消耗一个 `eof_ack + 1`。真机 `b3_veof_multi`：连发两个空缓冲 VEOF 后，guest 连续两次 `read` 均返回 0，随后读到 `tail\n`（5 字节），证明不合并、不丢后续输入。
- **多 iovec `readv`**：不再旁路到宿主 `readv`；统一走 `vseat_read_core` 后按 iovec 分散。边界面：单次 4096 字节封顶（短读合法）、栈外 mmap 暂存避免 SIGSYS 处理栈溢出（该问题曾使 glibc `posix_spawn` 小型子栈报 EIO，已用 B1 `seat_py_subprocess` 回归锁死）、scatter 阶段 EFAULT 可能已消费输入；`iovcnt<=0`/大于 1024 返回 `-EINVAL`；单一 iovec 不受 4096 封顶且等同 `read`。

## 5. 生命周期、失败语义与保护边界

- **初始化**：共享页创建/mmap 失败 host 不启动 guest；guest 端 magic/version/page_size 或 fd 桥校验失败进入 `failed` fail-closed，不回落普通 socket；旧 198 在 guest 代码前关闭，guest 看到 EBADF/ENOENT，`/proc/self/fd` 不列内部 fd。
- **seat 丢失／坏页**：受控故障注入（host 写坏 magic）下，既有 tty 白名单操作（`TCGETS`、seat 流 `fstat`、`/dev/tty`、`/dev/pts/0` open、`readlinkat` 等）返回 `-EIO`；普通非 seat socket I/O 仍可写错误标记。B1 `seat_lost` 回归覆盖。新增 `TIOCGSID`/`TIOCSCTTY` 在 `seat_failed` 时同样按代码路径返回 `-EIO`，但坏页夹具未单独调用这两个新 ioctl，故其坏页行为列为**未单独验证**；正常 seat 下的正例／子进程负例由 B3 `b3_session_ctty` 覆盖。
- **跨 exec**：每次 guest 内 exec 后重新映射同一 seat fd 对象；内部 fd 不被 CLOEXEC 扫描关闭；fd 198 不重现；B1 `exec_seat`/`seat_close_range_exec`/`seat_fd_hidden` 覆盖。
- **进程回收**：host `waitpid` 回收 guest，崩溃/信号只影响该 guest，不影响 App，继续后续用例（B1 crash_reap）。
- **保护边界**：内部 fd 保护依赖 `zd_sv` 的 SIGSYS trap 层，是同地址空间原型，**不是安全沙箱，不隔离恶意 guest**；guest 可主动破坏自身内存/正常调用被拦截之外的资源；只针对正常程序（shell、Python、全屏 TUI、close_range/exec/子进程）保护 seat 通道。

## 6. 测试与证据门（候选）

- 原 `zd_sv` 固定硬门：28 项（DEBIAN/FULL_ROOTFS/MT/EXEC/ROBUST_LIST/AT_RANDOM/EXEC_MODE/GAPS/INSTALL/PATHS/BINDS/FD_META/PATHFUZZ/IO_URING setup+enter/PIDFD/PROC_FD variant+view/POLICY/REVIEW4/CLOEXEC_RAW/REVIEW5/REVIEW6/P2E_BIND_PEER/HOTPATH_ADV/REGRESS/ALL_EXIT_OK 等），不得弱化。
- 第一批 `ZD_VSEAT_*` 硬门与 11 项用例（static_raw_basic、crash_reap、exec_seat、seat_lost、winch、bash_interactive、dash_interactive、read_line_static、seat_close_range_exec、seat_py_subprocess、seat_fd_hidden）全回归。
- 第二批 11 项用例（b2_termios_roundtrip、b2_termios_edit、b2_vmin_vtime、b2_veof、b2_signals、b2_job_control、b2_sigttin、b2_sigttou_tostop、b2_bg_tcsetpgrp、b2_tui_watch、b2_tui_less）与 `ZD_VSEAT_T35A_B2_HARD_GATE_OK` 全回归。
- 第三批新增 3 项用例（`b3_session_ctty`、`b3_veof_multi`、`b3_readv_semantics`）及标记 `ZD_VSEAT_B3_SESSION_CTTY_OK`、`ZD_VSEAT_B3_VEOF_MULTI_OK`、`ZD_VSEAT_B3_READV_SEMANTICS_OK`、`ZD_VSEAT_T35A_B3_OK`、总硬门 `ZD_VSEAT_T35A_B3_HARD_GATE_OK`；缺任一固定 marker 判失败。
- host Rust：`cargo fmt --check`、`cargo test --locked --offline`（本批 20 tests）、`cargo clippy --all-targets --locked --offline -- -D warnings`、`cargo check --target aarch64-linux-android --locked --offline`。
- 仓库门禁：`bash tools/zd-sv/check-declarations.sh`（files=35）、Git Bash `bash -n tools/zd-sv/probe/run-probe.sh`、`python3 tools/check-security-gates.py`、`git diff --check`。
- 有效单文件变异至少 2 个，须使对应新增行为测试/硬门变红；恢复被改文件后重跑最终绿并核对源码 SHA 回到原值。
- 当前证据基线：第三批 App 域最终绿证据与变异红证据见 `docs/ZD-VSEAT-T35A-BATCH3-20261229.md` 与 `%TEMP%\zd_vseat_t35a_b3_final_out`；第一批、第二批旧证据目录未覆盖。

## 7. 明确非目标

- 多 seat／多窗口（当前生产单窗口主 pane + 最多一 split 不依赖，可后补）。
- 真实 Android 屏幕 resize 到 seat 的生产接线（仅 host/探测端 resize 已验证）。
- 完整 POSIX termios、完整内核 tty/ctty 栈、内核 PTY 替换。
- `zd_vt` 终端仿真/显示核心接线；生产 `zd_pty`／`zd_session`／`zd_proot`／生产 APK 接入。
- guest 侧 C→Rust 迁移；T35 D；四臂性能；16KB/x86_64 运行时（本批仅 arm64 真机验证，x86_64 产物编译检查不作为运行时已验证）。
- 安全沙箱或恶意 guest 隔离；本扩展只提供正常 guest 程序的终端交互语义与 seat 通道保护。

## 8. 结论

本候选将“当前单窗口终端 App 依赖的终端交互语义 + 会话/控制终端最小对齐 + 共享页/seat 失败边界”收口为可验收清单：核心项已有 App 域真机行为证据，明确列出部分、不支持与未验证范围；**尚未冻结，仍为候选**，冻结与否及与既有 `zd_sv` 冻结契约的正式关系由用户/验收后续决定。
