DONE

# 证道·虚席（zd_vseat）T35 A parity P0 最小包报告（2026-12-29）

状态：P0 最小包全部范围内条目已实现、回归、变异与官方 App 域探针复验完成；本文与实现提交只落在独立工作树／分支，本地提交，不 push、不合并 `main`／`proto/zd-sv`、不打 tag、不冻结。仍为**候选**，须交蓝总管复验后再交作者之外独立 reviewer 复审；不宣称与内核 PTY 等价，不宣称已接生产。

## 1. 基线、工作树、提交链与边界

- 主仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`
- 基线：批次 4 最终 HEAD `6d335f705fadac31870dda01cf4b311e997e3ece`（分支 `feat/zd-vseat-t35a-batch4-20261229`；F5/F7 已由作者之外独立 reviewer 复审通过为候选；工作树干净）。
- 本单独立工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-t35a-parity-p0`
- 本单分支：`feat/zd-vseat-t35a-parity-p0-20261229`
- 本地提交链（追加，不重置／不改写历史）：
  - 基线 `6d335f705fadac31870dda01cf4b311e997e3ece`
  - `77888a8901882b1d535a70833a2f37017c9215a7` `feat(vseat): add T35A parity P0 minimum package`（P0 代码／host 单测／App 域 helper+suite+markers+scripts／候选契约更新／batch4 报告基线卫生行号订正）
  - 本报告 `docs/ZD-VSEAT-PARITY-P0-20261229.md` 的本地文档提交；该提交后 `git rev-parse HEAD` 为最终交付 HEAD（交付回复给出完整 SHA）。最终工作树干净。
- 只改本单必需文件（13 个实现/测试/探针/契约/卫生文件 + 本报告）：
  - `tools/zd-sv/zd_sv.c`
  - `tools/zd-sv/zd_vseat_seat.h`
  - `tools/zd-sv/smoke-vseat.c`
  - `tools/zd-sv/vseat-host/src/seat.rs`
  - `tools/zd-sv/vseat-host/src/ldisc.rs`
  - `tools/zd-sv/vseat-host/src/unix.rs`
  - `tools/zd-sv/vseat-host/src/output.rs`（新增）
  - `tools/zd-sv/vseat-host/src/suite.rs`
  - `tools/zd-sv/vseat-host/src/lib.rs`
  - `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`
  - `tools/zd-sv/probe/run-probe.sh`
  - `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`
  - `docs/ZD-VSEAT-T35A-BATCH4-20261229.md`（仅基线卫生行号订正）
  - `docs/ZD-VSEAT-PARITY-P0-20261229.md`（本报告）
- 未触碰边界核验：未改 `wt-zd-vseat-t35a-batch4`、`wt-zd-vseat-pty-audit`、主 checkout、`proto/zd-sv`、冻结 `docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md`、tag `accept/20261228/zd-sv-contract`（仍指向 `d5e7ffc6…`）、其它 worktree、`jniLibs`/`zd_proot`/生产 APK；未 push／merge／建 tag／冻结；未删除任何文件。`git diff --check 6d335f70..HEAD` 通过。
- 审计报告为工作包 B `wt-zd-vseat-pty-audit/docs/ZD-VSEAT-PTY-PARITY-AUDIT-20261229.md`（审计快照 `ca0351c`，仍把 F5/F7 列未关闭）；本单基于已复核关闭 F5/F7 的 `6d335f70`，不重做 F5/F7，但全部 F1–F9（含 F5/F7）既有回归保持通过。

## 2. 基线卫生（先于 P0 功能完成）

1. **batch4 报告行号/范围订正**：`docs/ZD-VSEAT-T35A-BATCH4-20261229.md` 顶部增加按基线 `6d335f70` 核对的口径说明，并订正 F2/F3/F4/F5/F6/F8/F9 中偏移的 `file:line` 与 helper 函数范围（如 `TIOCSPGRP`/`TIOCSWINSZ` helper 改为 `smoke-vseat.c:1844/1894` 与 dispatch `:2021-2029`、host canary/resize 行号等）；不改行为与既有断言。
2. **canary 存活断言加强**：`unix.rs:89-150` 给 `TestCanary` 增加 `reaped` 状态与 `is_alive(&mut self)`（`waitpid(pid, WNOHANG)` 回收僵尸并判死，不再把僵尸当存活）；新增单测 `unix.rs:1388 canary_is_alive_reaps_zombie_as_dead`；`suite.rs` 既有 `b4_signals_ownership` 及 P0 组清理 canary 断言全部改用 `canary.is_alive()`（如 `suite.rs:3011-3030,3120,3986`），避免僵尸仍 `test_kill==0` 的假通过。
3. **基线探针（未改 `6d335f70`，全新输出目录）**：确认设备空闲后官方 `run-probe.sh` 独立输出到 `%TEMP%\zd_vseat_t35a_parity_p0_baseline_out`，rc=0；日志 `%TEMP%\zd_vseat_t35a_parity_p0_baseline.log`（size 70406，SHA-256 `aa96e18dd25b766364289dc950cc908de02f470dbd93dbbf5f283b8a9f2a6f00`）含 `ZD_SV_APP_DOMAIN_PROBE_OK`；`app_result.txt`（size 40737，mtime 2026-12-30 00:03:51 +08:00，SHA-256 `0935aa6a3a6a61f56d288068dc8ae6144c5e7e5452f944841ee046d9c29a514f`）：37 个 `ZD_VSEAT_CASE` 全 PASS / 0 FAIL，`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`、B1–B4 硬门 OK、`ALL_EXIT_OK=1`、`PROBE_DONE=1`；部署 `files/libzd_sv.so` SHA-256 `5cf08f2aa71a0f440449e85ba159d059980d66087df38276b7f10c9ecdb71ac2`；构建产物 `arm64/libzd_sv.so` 同 SHA、`arm64/zd_sv_vseat_test` `8c94aa19…`、`zd_vseat_host` `2de18eb9…`、`zdsv-probe.apk` `37e77366…`。此前 reviewer 恢复后的中途退出探针未用作绿证据。
4. **临时过滤移除**：迭代期间临时的 `ZD_VSEAT_ONLY_P0` 测试过滤已在最终源码移除；`Suite::run()` 始终全量执行 37+9=46 项（`suite.rs:4005-4074`）。

## 3. P0 逐项实现、测试与生产对照

### 3.1 host 组级清理与 reaper

- 生产对照：`rust/session/src/host.rs:8-9,147-193`（shutdown 幂等杀组+join）、`:198-238`（SpawnGuard Drop 杀组兜底）、`:269-276`（`kill(-pid,SIGKILL)` 组杀）、`:369-405`（`waitid(..., WNOWAIT)`→组杀→`waitpid` 回收）、`:427`（回收后失配不再 kill）。
- 实现（`tools/zd-sv/vseat-host/src/unix.rs`）：
  - `parse_proc_stat_state_pgrp_sid`/`session_members`（`:502-543`）读取宿主 `/proc/<pid>/stat`，仅收集 `sid == guest_pid` 且排除 host pid 的真实会话成员；`pgid` 需 `>1`。
  - `signal_guest_session_kill`（`:548-583`）只杀经 `/proc` 证明属于该 guest session 的进程组（`kill(-pg,SIGKILL)`）及存活成员；leader 仍存在时才 fallback 杀 leader；绝不按 host/App/canary/无关组杀。
  - `sweep_guest_session`（`:588-621`）有界循环确认会话内无活成员（忽略 `ignore_pid` 未回收 leader，容忍孤儿僵尸由 init 回收），超时上限明确。
  - `reaper_loop`（`:623-667`）：先 `waitid(P_PID, guest_pid, WEXITED|WNOWAIT)` 等 leader 变僵尸（仍持 pid/pgid，避免 PID/PGID 回收窗口），`sweep_guest_session(..., Some(guest_pid), 2000ms)` 清其余会话进程→`child.wait()` 回收 leader→再 sweep 500ms→发布 exit 状态。
  - `spawn_inner` 失败路径（`:838-897`）：F8 修复失败、读线程 clone 失败、reaper 线程创建失败均组杀+sweep+回收；正常路径 `shutdown()`（`:1167-1191`）幂等：未 exit 则组杀、关闭 master、join reader/diag/reaper；`Drop for Session`（`:1341-1345`）调用 `shutdown()`。与既有 `b1_crash_reap`、canary 归属用例兼容。（**订正说明 2026-12-30，P0-5 前置欠账**：原文此处“reaper 线程创建失败……回收”不准确：该路径当时把 `child` move 进线程闭包，线程创建失败后无法 `wait()` 回收 leader，leader 会以僵尸留存至 host 退出。该欠账已在本单独立前置提交修复，用 `Arc<Mutex<Option<Child>>>` 保留失败时回收权并补失败注入回归；原始读数保留不改。）
- 回归：
  - host 单测：`unix.rs:1388 canary_is_alive_reaps_zombie_as_dead`（Android arm64 实跑）。
  - App 域 `p0_process_group_cleanup`（`suite.rs:3877-4003`，helper `smoke-vseat.c:2478 mode_p0_bg_cleanup`、dispatch `:2650`）：真实多进程后台作业 `p0-bg-cleanup` 覆盖正常 leader 退出（normal）、leader 异常退出（kill/crash）、失败／Drop 路径；断言后台 `sleep` 进程 pid 消失并被 wait/reap，host/App canary 仍存活；末尾可清理测试 canary（`kill(9)`+`wait()`）避免测试遗留。（**订正说明 2026-12-30，P0-5 前置欠账**：原文“失败／Drop 路径”仅指 `p0-bg-cleanup stay` 的 Drop 路径与既有 spawn 失败夹具；当时未覆盖“reaper 线程创建失败后的 leader 回收”。现已在独立前置提交补 `unix.rs` 失败注入与真实子进程无僵尸回归，并在 P0-5 新套件中保留该失败注入断言；原始 App 域读数保留不改。）
  - 真机读数：最终 App 域 `p0_process_group_cleanup=PASS`，日志 marker `ZD_VSEAT_P0_PROCESS_GROUP_OK`；变异与回归均在 46 项全量中通过（见 §6）。

### 3.2 默认 termios 对齐生产 + IUTF8 码点擦除

- 生产对照（源码实测）：`rust/pty/src/pty.rs:251-257` 初始化 `iflag |= IUTF8` 且 `iflag &= !(IXON | IXOFF)`（文件 :6 注释同样说明“IUTF8 打开、关 IXON/IXOFF（防止 Ctrl+S 卡住显示）”）。
- 实现：
  - `tools/zd-sv/zd_vseat_seat.h:66-67` 新增 `ZD_VSEAT_IXOFF 0x1000`、`ZD_VSEAT_IUTF8 0x4000`；`tools/zd-sv/vseat-host/src/seat.rs:62-64` 对应常量，`:138-140` 默认 `iflag: ICRNL | IUTF8`（无 `IXON`/`IXOFF`），共享页初始化与 `TCGETS`/guest ioctl 读取该默认值（host 唯一权威）。
  - `tools/zd-sv/vseat-host/src/ldisc.rs:41-84` `pop_utf8_codepoint`/`echo_codepoint_count`：按 UTF-8 码点边界整体删除（ASCII 1 字节、中文 3 字节、emoji 4 字节；组合/ZWJ emoji 逐码点，不退化为字素簇或单字节）；`:222-260` VERASE/VKILL/VWERASE 在 `IUTF8` 置位时走码点擦除与码点计数回显；`IUTF8` 关闭保留旧单字节擦除；ASCII 行编辑与既有显示/输出顺序（`OutputPost` ONLCR 等）不变，`zd_vt` 兼容面未改。
- 回归：
  - host 单测：`seat::tests::default_termios_matches_production_iutf8_and_flow_flags`；`ldisc::tests::iutf8_verase_erases_whole_codepoint_not_bytes_or_graphemes`（中文/emoji/ASCII 及多码点）、`iutf8_off_keeps_legacy_byte_erase_and_vwerase_word_utf8`、`iutf8_vkill_echo_counts_codepoints_and_default_flow_flags_off`；既有 `b2_termios_*`/ONLCR/回显单测全保留。
  - App 域 `p0_termios_default_utf8_edit`（`suite.rs:3248-3334`，helper `smoke-vseat.c:2017 mode_p0_termios_default`）：校验共享页/guest `TCGETS` 默认 `IUTF8` 置位且 `IXON|IXOFF` 清零；中文 3 字节、emoji 4 字节、ASCII 退格删除与回显计数；最终 `ZD_VSEAT_P0_TERMIOS_DEFAULT_OK` PASS。

### 3.3 常用 tty 控制 ioctl（TCFLSH/TCSBRK/TCXONC/TIOCINQ）

- 共享页扩展：`zd_vseat_seat.h:37-43` / `seat.rs:31-37` 新增 `OFF_OUTPUT_FLUSH_SEQ=136`、`OFF_OUTPUT_FLUSH_ACK=140`、`OFF_DRAIN_SEQ=144`、`OFF_DRAIN_ACK=148`、`OFF_OUTPUT_FLOW=152`、`OFF_PENDING_LEN=156`，`CONTROL_END=160`；host `read_state` 扩展为 96 字节快照（`unix.rs:260-313`）；guest 用 `vseat_seat_u32_get/set`（`zd_sv.c:2643-2655`）。
- 实现（`tools/zd-sv/zd_sv.c:3768-3999` guest ioctl 分发；host `unix.rs:1228-1339` reader_loop）：
  - **TCFLSH**（`:3928-3963`）：`TCIFLUSH(0)`/`TCIOFLUSH(2)` 丢弃 guest socket 输入，递增 `flush_seq`（host `feed` 见 `unix.rs:956-974` 丢弃未交付 canonical 行并重置 pending 发布），清 `pending_len`，把未消费 EOF 事件 `eof_ack` 推进至 `eof_seq`；`TCOFLUSH(1)`/`TCIOFLUSH(2)` 递增 `output_flush_seq`，host reader（`unix.rs:1238-1246`）清空输出队列并 `discard_socket_fd` 丢弃 socket 可读输出后写 `output_flush_ack`，guest 500ms 有界等待 ack；非法选择子 `-EINVAL`；坏页 `-EIO`。非只返回 0。
  - **TCSBRK**（`:3964-3977`）：`arg>0` 执行 tcdrain 语义：递增 `drain_seq`，host 将 socket 当前可读输出 `drain_socket_to_output` 后写 `drain_ack`（`unix.rs:1247-1253,1204-1226`），500ms 有界；`arg==0` 的 break 无用户态硬件通道，明确返回 `-EOPNOTSUPP`；`arg<0` `-EINVAL`；不伪造 break 成功。
  - **TCXONC**（`:3978-3989`）：`TCOOFF` 置共享页 `output_flow=1`，host reader 暂停消费并保留 HUP/ERR/close 检测（`unix.rs:1254-1286`），`TCOON` 置 0 恢复；`TCIOFF`/`TCION` 输入流控未实现，返回 `-EOPNOTSUPP`；其他 `-EINVAL`；写入契约，不宣称完整 `tcflow`。
  - **TIOCINQ/FIONREAD**（`:2883-2903,3923-3927`）：seat fd 上返回 socket 内核接收队列字节（底层 `FIONREAD` gate）+ 共享页 `pending_len`（canonical 未交付行）+ 未消费空缓冲 VEOF 事件 1 单位，饱和 `INT_MAX`；坏页 `-EIO`；不再简单透传 socket 字节忽略 canonical/EOF。
  - **未做/不支持**：`TIOCPKT`、modem 控制 `TIOCM*`、`TCGETS2/TCSETS2` 等 packet/modem/termios2 不在 P0，按未知请求返回 `-ENOTTY`（契约 §4.2 明确登记不支持/待产品决策），不伪造成功；未顺手扩展无关 tty API。
- 回归：App 域 `p0_tcflush_input_inq`（`suite.rs:3335-3404`，helper `smoke-vseat.c:2052`）验证 TCFLSH 输入+TIOCINQ/FIONREAD（pending/EOF 语义）、`p0_tcflush_output`（`:3405`，helper `:2107`）验证输出队列清空与 host ack、`p0_tcsbrk_tcdrain`（`:3468`，helper `:2139`）验证 drain、`TCSBRK(0)=-EOPNOTSUPP`、负值 `-EINVAL`、`p0_tcxonc_flow`（`:3532`，helper `:2176`）验证 TCOOFF 期间输出暂停/TCOON 后恢复及输入 `-EOPNOTSUPP`；最终均 PASS（marker `ZD_VSEAT_P0_TCFLSH_INQ_OK`/`TCFLSH_OUT_OK`/`TCSBRK_OK`/`TCXONC_OK`）。

### 3.4 非阻塞与事件可见性（O_NONBLOCK、poll/epoll EOF）

- **O_NONBLOCK**（`zd_sv.c:3348-3448`）：`vseat_fd_nonblock`（`:2874-2878`）读取 guest fd 实际 `F_GETFL`；canonical 分支（`:3363-3385`）非阻塞时只 `vseat_recv_nonblock`（`MSG_DONTWAIT`）有数据即返回/无数据 `-EAGAIN`，不进入阻塞 ppoll；非规范分支（`:3389-3395`）在进入任何 `VMIN/VTIME` 路径前直接返回已排队字节或 `-EAGAIN`，覆盖 `VMIN>0/VTIME>0`、`VMIN=0/VTIME>0`、`VMIN=0/VTIME=0`；阻塞分支保持 F7 首字节语义（`:3396-3448`）与 F5/F7 修复不变。
- **poll/epoll EOF/可读**：共享页 `vseat_seat_shared_readable`（`:2667-2679`）只要 `pending_len!=0` 或 `eof_seq!=eof_ack` 即报告可读；guest `vseat_handle_ppoll_syscall`（`:2944-3081`）在包含 seat fd 时轮询底层 socket（10ms 切片）并叠加共享页可读为 `POLLIN`，同时转发 socket HUP/ERR，坏页 fail-closed `-EIO`；`vseat_handle_epoll_syscall`（`:3084-3345`，钩子 `:7155-7174`）解析 `/proc/self/fdinfo/<epfd>` 得到目标 fd/events/data，等待后按共享页可读和 socket 事件合成 `EPOLLIN`/HUP/ERR 等，支持空缓冲 VEOF/EOF 后无 socket 字节仍返回事件，并转发最终数据/HUP；`epoll_event` ABI 按内核 UAPI：x86_64 packed 12 字节、arm64 16 字节（`events u32 + pad u32 + data u64`，`zd_sv.c:2849-2866`，helper `smoke-vseat.c:2293-2307` `_Static_assert(16)`）。不支持完整 `EPOLLET` 等内核边沿语义（按 level 合成），契约 §4.4 文档化。
- 回归：App 域 `p0_nonblock_read`（`suite.rs:3585-3668`，helper `smoke-vseat.c:2215`）：空 canonical 读快速 `EAGAIN`、partial 读、TCFLSH 清残留、line 读、VMIN1/VTIME1、V0T2、V0T0 非阻塞均 `-1/EAGAIN` 且快速返回，恢复阻塞后读到 `Z`；`p0_poll_epoll`（`:3669-3792`，helper `:2336`）覆盖空缓冲 VEOF/EOF 的 ppoll（无 socket 数据仍唤醒）、epoll pending 可读、epoll VEOF/EOF、epoll pipe 普通 fd 与最终数据事件；最终均 PASS（`ZD_VSEAT_P0_NONBLOCK_OK`、`ZD_VSEAT_P0_POLL_EPOLL_OK`）。既有 `b2_vmin_vtime`、`b4_vtime_race`、`b4_vtime_first_byte`、`b2_veof`、`b3_veof_multi` 等全 PASS。

### 3.5 输出队列生产语义

- 生产源码实测（以源码为准，与审计摘要对照）：`rust/session/src/buffer.rs:14` `DEFAULT_OUTPUT_CAP = 256 * 1024`（262144 字节，与审计“256 KiB cap”一致，无差异）；`push`（`:71-85`）超 cap 丢最旧、保留最新尾部（单次 push ≥ cap 直接保留末尾 cap 字节），不无声增长；`take`（`:95-143`）`max==0` 返回 `Timeout`、`timeout_ms==0` 非阻塞、`>0` 有限等待并支持 push/EOF 唤醒、`<0` 无限等待；`mark_eof` 后先取完剩余数据再返回 `Eof`（`:7,86-143`）；生产 `rust/zdjni/src/session_api.rs:243-291` 将 `Data/Timeout/Eof` 映射为字节数/0/-1。
- 实现：新增 `tools/zd-sv/vseat-host/src/output.rs`（`lib.rs` 导出 `pub mod output`）：`DEFAULT_OUTPUT_CAP=256*1024`（`:14`）、`TakeResult::{Data,Timeout,Eof}`（`:17-21`）、`OutputQueue::new/push/clear/mark_eof/snapshot/wait_nonempty/take/try_take`（`:41-197`），语义逐项对齐生产（含 `push` drop-oldest、`take` 四类 timeout、`clear` 清缓冲但保留 eof 状态、`try_take` 不等待）；host `Session` 改用该队列并暴露 `output_bytes/output_len/output_cap/output_eof/take_output/try_take_output`（`unix.rs:1024-1055`），reader 线程 push/EOF（`:1228-1339`）。
- 回归：host 单测 `output::tests::*` 9 项（`default_cap_is_256_kib_and_bounded`、`keeps_latest_bytes_when_over_cap`、`single_push_larger_than_cap_keeps_tail`、`repeating_small_pushes_stay_within_cap`、`take_respects_max_and_preserves_order`、`timeout_returns_timeout_when_empty`、`blocked_take_wakes_on_push_and_eof`、`eof_drains_remaining_then_reports_eof`、`clear_drops_buffered_bytes_but_keeps_eof_semantics`）；App 域 `p0_output_queue`（`suite.rs:3793-3876`，helper `smoke-vseat.c:2451`）：host 断言 cap=256KiB、持续/超大队列推送保持有界且保留尾部、take 超时/EOF、输出队列在真实 guest 输出下有效；最终 PASS（`ZD_VSEAT_P0_OUTPUT_QUEUE_OK`）。

### 3.6 明确未做（保留为缺口，不宣称等价内核 PTY）

- 未做 split 双 pane/双 seat（另需产品决策/另立单）；未做生产 `SessionHost`/JNI/`SessionManager`/`TerminalSession`/`zd_vt`/`zd_proot`/APK 接线；未做 E4、完整 165 行 POSIX 矩阵逐项实现、16KB/x86_64 运行时、性能基线、packet/modem/termios2；未改冻结对象/tag/旧分支。契约候选 §4.2/§7/§8 同步登记为不支持/未做；`TCSBRK(0)` break 与 `TCXONC` 输入流控 `-EOPNOTSUPP`、epoll 按 level 合成等差异已文档化。

## 4. 门禁、host Rust 与 Android 交叉/设备单测读数

| 项目 | 读数 |
|---|---|
| `bash tools/zd-sv/check-declarations.sh` | `ZD_SV_DECLARATIONS_OK files=36` |
| `bash -n tools/zd-sv/probe/run-probe.sh`、`build-probe.sh` | `PROBE_BASH_N_OK`（rc=0） |
| `python tools/check-security-gates.py` | 通过（Manifest 导出面、原生产物来源、Kotlin 宿主边界、密钥与 CI 权限全部通过） |
| `git diff --check`（工作树与提交后 `6d335f70..HEAD`） | 通过（rc=0） |
| Windows `cargo fmt --check` | 通过 |
| Windows `cargo test --locked --offline` | **33 passed / 0 failed**（`ldisc` 18 + `output` 9 + `seat` 6；`main` 0、doc 0；`unix.rs` 因 `#![cfg(unix)]` 在 Windows 不编译） |
| Windows `cargo clippy --all-targets --locked --offline -- -D warnings` | 通过，0 告警 |
| Android arm64 `cargo check --target aarch64-linux-android --locked --offline` | 通过 |
| Android arm64 `cargo test --lib --target aarch64-linux-android --no-run --locked --offline` | 生成 lib 单测二进制（`target/aarch64-linux-android/debug/deps/zd_vseat_host-d18eecc9a5ccd4f2`，非 main 0-test 二进制），SHA-256 `f81ccd3e76a4114b796f51efb88c7cfe0aaa51977164edb3bbc189bd88a420ad`（size 8678760） |
| 设备 `/data/local/tmp` 实跑 lib 单测（--test-threads=1） | **37 passed / 0 failed**（Windows 33 + Unix-only 4：`bump_eof_seq_propagates_write_failure`、`canary_is_alive_reaps_zombie_as_dead`、`describe_exit_handles_signal_encoding`、`seqlock_concurrent_writer_reader_never_torn`）；远端文件已 `rm -f` 清理，`LIBTEST_RC=0` |

## 5. 官方 App 域探针（基线 vs 最终，全新输出目录、设备空闲独占）

- 设备：`AD3J023824001723`（arm64，`page_size=4096`，`com.example.zdsvprobe`），运行前后均 `am force-stop` 并检查无 `zdsvprobe/libzd_vseat_host/zd_sv_vseat_test/zd_vpath` 残留；探针未与其它任务并发，不复用旧目录。
- 基线探针（未改 `6d335f70`，§2.3）：目录 `%TEMP%\zd_vseat_t35a_parity_p0_baseline_out`，rc=0；`app_result.txt` size 40737，SHA-256 `0935aa6a3a6a61f56d288068dc8ae6144c5e7e5452f944841ee046d9c29a514f`；日志 `%TEMP%\zd_vseat_t35a_parity_p0_baseline.log` SHA-256 `aa96e18d…2a6f00`；37 `ZD_VSEAT_CASE` 全 PASS/0 FAIL，`failed_cases=0 all_pass=1`，`ALL_EXIT_OK=1`，`PROBE_DONE=1`，`ZD_SV_APP_DOMAIN_PROBE_OK`，B1–B4 硬门 OK；部署 lib SHA `5cf08f2a…71ac2`。
- 最终探针（最终源码，移除临时过滤，官方 `run-probe.sh` 完整重跑）：目录 `%TEMP%\zd_vseat_t35a_parity_p0_final_out`，**rc=0**；`app_result.txt` size **41209**，mtime `2026-12-30T02:19:32.0387859+08:00`，SHA-256 **`3a000d4f2c2672caee8a2180c0e3ffee11e9e636956b24360818005c4f61b3e6`**；日志 `%TEMP%\zd_vseat_t35a_parity_p0_final.log` size 71451，SHA-256 **`6dca3fb63bc3dac58da3f0591a53cd273e6606c17955b5ff55d4577340d40b72`**，含 `ZD_SV_APP_DOMAIN_PROBE_OK`、`PROBE_DONE=1`、`ALL_EXIT_OK=1`；日志部署 `files/libzd_sv.so` SHA-256 `e45fe63e2b72804e732cabeb49b845251b143db783b2fa09601ecd016866ff23` 与本地最终产物一致。
- 最终逐项计数：**46 个 `ZD_VSEAT_CASE` → 46 PASS / 0 FAIL**（原 37：B1 11 + B2 11 + B3 3 + B4 12 保持全 PASS；P0 9：`p0_termios_default_utf8_edit`、`p0_tcflush_input_inq`、`p0_tcflush_output`、`p0_tcsbrk_tcdrain`、`p0_tcxonc_flow`、`p0_nonblock_read`、`p0_poll_epoll`、`p0_output_queue`、`p0_process_group_cleanup` 全 PASS）；`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`；markers 全部存在：`ZD_VSEAT_P0_TERMIOS_DEFAULT_OK`、`ZD_VSEAT_P0_TCFLSH_INQ_OK`、`ZD_VSEAT_P0_TCFLSH_OUT_OK`、`ZD_VSEAT_P0_TCSBRK_OK`、`ZD_VSEAT_P0_TCXONC_OK`、`ZD_VSEAT_P0_NONBLOCK_OK`、`ZD_VSEAT_P0_POLL_EPOLL_OK`、`ZD_VSEAT_P0_OUTPUT_QUEUE_OK`、`ZD_VSEAT_P0_PROCESS_GROUP_OK`、`ZD_VSEAT_T35A_BATCH1_OK/B2_OK/B3_OK/B4_OK/PARITY_P0_OK`；硬门 `ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`、`B2_HARD_GATE_OK`、`B3_HARD_GATE_OK`、`B4_HARD_GATE_OK`、`PARITY_P0_HARD_GATE_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1` 全部出现，无 FAIL/MISSING_MARKER。
- 最终构建产物（`%TEMP%\zd_vseat_t35a_parity_p0_final_out`）：
  - `arm64/libzd_sv.so` size 124728 SHA-256 `e45fe63e2b72804e732cabeb49b845251b143db783b2fa09601ecd016866ff23`
  - `arm64/zd_sv_vseat_test` size 486152 SHA-256 `5874f073cd1486782ee430412d7192261139e74146ce48d082e666f9a3c23d59`
  - `arm64/libzd_sv_launch.so` size 6496 SHA-256 `3cfd74ade24d24f674eafe8980ead8c494251726526c61f547f812622e4edf4a`
  - `build/apkroot/lib/arm64-v8a/libzd_vseat_host.so` size 608176 SHA-256 `2ce157e9a3b93cc7857498b900b8f5ac03d426dc64c6e54d0c412e59c6589ed4`
  - `zdsv-probe.apk` size 717584 SHA-256 `62c45efede50d72993be6d07487cc91b11e78101f9b7897201948ded42bc5eb0`
  - build 日志确认 `ZD_SV_DECLARATIONS_OK files=36`；`app_result.txt` 首行 `APP_ABI=arm64-v8a`。

## 6. 单文件变异红→仅恢复单文件→绿

- 变异文件：仅 `tools/zd-sv/zd_sv.c`（O_NONBLOCK 非规范空读关键分支）。
- 备份与改前 SHA：`%TEMP%\zd_vseat_p0_mutation_backup\zd_sv.c`，SHA-256 `0948a446b58b3d43a081b98a971ca18480e3674c933a9bb45234d6f298f453f7`（mtime `2026-12-30T01:53:23.7523294+08:00`）。
- 变异（单行）：`zd_sv.c:3393` `if (r == -EAGAIN) return -EAGAIN;` → `if (r == -EAGAIN) return 0;`（忽略 `O_NONBLOCK` 空读的 EAGAIN 语义；未改其它文件/测试）。变异源码 SHA-256 `937d0fd42b38845d61d252097c3f4d490946cc70966e5549f2f570c0c9f8e6c7`。
- 红跑：官方 `run-probe.sh` 全新输出目录 `%TEMP%\zd_vseat_t35a_parity_p0_mut_nonblock_out`，**rc=1**；日志 `%TEMP%\zd_vseat_t35a_parity_p0_mut_nonblock.log`（size 72893）SHA-256 `25629a46e6401b86744947e23c081d11e97507b940b9c703b38be445047ebb38`；`app_result.txt` size 42163，mtime `2026-12-30T02:12:42.0551195+08:00`，SHA-256 `cfee37b4ac9a67c9e8cd45705c71b71f832cf1c533538e70360ed2ceaa5683b9`：**46 用例 → 45 PASS / 1 FAIL**，仅 `p0_nonblock_read=FAIL`，失败断言 `vmin1_vtime1_eagain`、`vmin0_vtime2_eagain`、`vmin0_vtime0_eagain`；`ZD_VSEAT_SUITE failed_cases=1 all_pass=0`、`ZD_VSEAT_T35A_PARITY_P0_FAIL=1`、`ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_FAIL=1`、`ZD_VSEAT_T35A_B4_HARD_GATE_FAIL=1`、`ALL_EXIT_OK=0`，缺少 `ZD_VSEAT_T35A_PARITY_P0_OK`/`ZD_VSEAT_P0_NONBLOCK_OK` 等；其余 45 项（含 B1–B4 与 `p0_process_group_cleanup`/`p0_poll_epoll` 等）保持 PASS。变异构建产物：`arm64/libzd_sv.so` SHA-256 `7689a3458227808cb080f37b7ab71a68b3c1965b517b3e472ebd28076c1a4310`（部署一致），`zd_sv_vseat_test` 同最终 `5874f073…`，`libzd_vseat_host.so` `2ce157e9…`，`zdsv-probe.apk` `955e44eb…`。
- 恢复：仅从 `%TEMP%\zd_vseat_p0_mutation_backup\zd_sv.c` `Copy-Item` 覆盖该单文件（未用 `git checkout -- .` / `git reset --hard`），恢复后 SHA-256 `0948a446b58b3d43a081b98a971ca18480e3674c933a9bb45234d6f298f453f7`（与备份一致），并更新时间戳强制重编（mtime 改后 `2026-12-30T02:13:15.0415229+08:00`，晚于变异源 mtime `02:06:03`）；未动其它文件。
- 绿跑（定向+全量）：恢复后官方最终探针全新目录 `%TEMP%\zd_vseat_t35a_parity_p0_final_out`（§5）：`p0_nonblock_read=PASS`、46/46 全 PASS、0 FAIL、`PROBE_EXIT_RC=0`、`ZD_SV_APP_DOMAIN_PROBE_OK`；本地 `libzd_sv.so` 哈希回到 `e45fe63e…866ff23`、部署哈希一致。红→仅恢复单文件→绿闭环成立。

## 7. 非阻断清理

- 移除迭代临时 `ZD_VSEAT_ONLY_P0` 过滤，最终套件始终执行全量 46 项；`suite.rs:68` `contains_bytes` 增加 `hay.len() >= needle.len()` 守卫避免 `windows(0)` panic（测试基础设施）。
- P0 组清理测试末尾显式 `test_kill(cpid, 9)`+`canary.wait()` 避免泄漏测试 canary；设备验证后已确认无 `zdsvprobe/libzd_vseat_host/zd_sv_vseat_test/zd_vpath` 残留并 `am force-stop`。
- 最终 App 域探针日志有 bash 对二进制输出 null byte 的既有 warning，不影响结果与硬门；未改既有断言/未弱化 F1–F9 与 37 项用例。

## 8. 残余风险、NOT_DONE 与结论

- **本单 P0 范围内 NOT_DONE：无**（工作包 B 所列 P0 最小包 1–5 项全部实现并有回归/真机证据；基线卫生完成；变异闭环；静态/主机/Android/App 域门禁全通过）。
- **明确未做/不支持（不属本单或主动排除）**：split 双 pane/双 seat；生产 `SessionHost`/JNI/`SessionManager`/`TerminalSession`/`zd_vt`/`zd_proot`/APK 接线与 E4；完整 165 行 POSIX 矩阵逐项实现；packet/modem/termios2；16KB/x86_64 运行时、性能基线；`zd_sv`/冻结契约/tag 修改。
- **残余边界/风险**：`TCSBRK(0)` break 与 `TCXONC` 输入流控返回 `-EOPNOTSUPP`；`poll/epoll` 对 seat 的合成按 level 语义，不支持完整 `EPOLLET` 等内核边沿语义；`TCSETSF` 写 termios 与 flush_seq 仍为两次独立共享页写（F9 既有窗口）；`/dev/tty` 重开仍忽略 `O_NONBLOCK` 等 open 标志（F9 既有边界，seat fd 上 fcntl O_NONBLOCK 已按 P0 处理）；并发空缓冲 EOF ack 竞争未验证；单窗口/单 seat 限制不变；无内核控制终端/内核 PTY 等价声明，仍非安全沙箱。
- 结论：本报告与提交只代表 zd_vseat 候选前进一步（P0 parity 最小包）；等待蓝总管复验，再交作者之外独立 reviewer 复审，未复审通过前不得宣称可生产放行、替换 proot 或冻结。