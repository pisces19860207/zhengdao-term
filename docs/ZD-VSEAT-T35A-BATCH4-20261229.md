BLOCKED

# 虚席 T35 A batch4 独立 review 冻结阻断修复（F1–F9）报告

> 首行状态说明：`BLOCKED` 仅因**本机 `adb devices -l` 无在线设备**，任务要求的批次 4 全量 App 域真机探针、端到端单文件红绿变异、F6/F9 新增运行时用例读数无法执行；本机 Windows 也不运行 `#![cfg(unix)]` 的 `cargo test`（仅编译检查）。F1–F9 的代码修复、回归用例、静态门禁、arm64 构建与 F1 反汇编证据已完成，停在**待设备复验**；未使用第一/二/三批旧证据冒充批次 4 新读数。

## 1. 工作树、提交链与范围边界

- 仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`
- 基线（batch3 被审提交，独立 review 退回）：`916a26b4bff39afe7eee7622d0944cf1b67c9b8f`
- 独立工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-t35a-batch4`
- 独立分支：`feat/zd-vseat-t35a-batch4-20261229`
- 代码与契约提交：`1dcb151b8a016bd762886a4dd0603684c658d07d`（`fix(vseat): address review F1-F9 blockers in T35A batch4`）
- 本报告提交：本文件随后的本地提交；最终 HEAD 以 `git rev-parse HEAD` 为准（交付回复给出完整 SHA）。
- 提交链：`916a26b4bff39afe7eee7622d0944cf1b67c9b8f` → `1dcb151b8a016bd762886a4dd0603684c658d07d`（代码/测试/契约）→ 本报告提交。
- 修改文件（仅本批范围，未触碰旧工作树、旧报告、旧证据、冻结契约、`FEATURE-LEDGER`、jniLibs、`zd_proot`、生产 APK）：
  - `tools/zd-sv/zd_sv.c`
  - `tools/zd-sv/smoke-vseat.c`
  - `tools/zd-sv/vseat-host/src/unix.rs`
  - `tools/zd-sv/vseat-host/src/suite.rs`
  - `tools/zd-sv/probe/run-probe.sh`
  - `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`
  - `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`（仍标候选、未冻结，注明经独立 review 修订）
  - 新增：`docs/ZD-VSEAT-T35A-BATCH4-20261229.md`（本报告）
- 未执行：`git push`、合并 `main`/`proto/zd-sv`、建 tag、冻结、Rust 化、生产接入；`docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md`、`proto/zd-sv`、`accept/20261228/zd-sv-contract` 未改。
- 命名口径：本批新增内容统一使用 `zd_vseat`／`ZD_VSEAT_*`／`vseat-host`／`zd_vseat_host`，未使用任何旧名。

## 2. F1–F9 逐项修复、状态、file:line 与测试

### F1【blocker】host 共享页 seqlock ARM64 内存序 — 已修复（静态/反汇编证据完成；Unix 并发单测未实跑）

- 修复文件：`tools/zd-sv/vseat-host/src/unix.rs:160-210`。
- 行为：
  - `read_field` 由 `compiler_fence(Acquire)` 改为 `std::sync::atomic::fence(Ordering::Acquire)`；第二次 `seq.load(Ordering::Acquire)` 保留 acquire 语义（首个 `seq` 为 Acquire load → 读数据 → Acquire fence → 第二个 Acquire load 复核），失败 1024 次返回 `-EIO`。
  - `write_field` 保持 CAS `AcqRel` 抢锁：奇数 `seq` 存 → `fence(Ordering::Release)` → 写数据 → `fence(Ordering::Release)` → `seq.store(even, Ordering::Release)` → `lock.store(0, Ordering::Release)`。
  - guest C 侧 `tools/zd-sv/zd_sv.c:2601-2621`（`vseat_seat_read_field`）与写路径对应 `__atomic_thread_fence(__ATOMIC_ACQUIRE/RELEASE)` 均已为真实硬件屏障（见反汇编计数）。
- 验证与证据：
  - 带符号 ARM64 构建命令（工作目录 `tools/zd-sv/vseat-host`，`CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=1`，链接器 NDK `aarch64-linux-android35-clang.cmd`，`RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384'`，`--target-dir target-seqlock-evidence`；证据目录已删除，中间二进制已复制到新证据目录）。
  - 证据产物：`%TEMP%\zd_vseat_t35a_b4_final_out\zd_vseat_host_seqlock_evidence.arm64`，SHA-256 `dd57e37545457b1090ea20d44a655b282b8a80b09c1477b226c57ed5f7b21473`；反汇编 `host_seqlock_evidence.disasm.txt`、`host_seqlock_symbols.txt`、`seqlock_read_state_disasm.txt`、`seqlock_feed_write_disasm.txt`、`guest_libzd_sv_disasm.txt`。
  - `SharedSeat::read_state`（0x5de6c）反汇编：`5dea4 ldar w9,[x0]`（首 seq Acquire）→ byte loads → `5e048 dmb ishld`（Acquire fence）→ `5e04c ldar w0,[x0]`（第二 seq Acquire）。`Session::feed` 内联 `write_field`（写 `eof_seq` 路径）：`61fa0 str w11,[x8,#0x10]`（奇 seq）→ `61fa8 dmb ish` → `61fac..61fc0` 字节写 → `61fc4 dmb ish` → `61fc8 stlr w10,[x12]`（偶 seq Release）→ `61fcc stlr wzr,[x13]`（锁释放）。满足“真实硬件屏障”要求。
  - guest arm64 `libzd_sv.so`（`probe-build\arm64\libzd_sv.so`，SHA-256 `6f12d58db8e9bc327dd2b5b691ff707497e74a3bd5c050d30c033f1359cd9ec9`）反汇编统计：`dmb ishld=6`、`dmb ish=4`、`ldar=14`、`stlr=14`。
  - 新增 Unix 单测 `seqlock_concurrent_writer_reader_never_torn`（`unix.rs:918`）与 `bump_eof_seq_propagates_write_failure`（`unix.rs:911`）已通过 arm64 `cargo check --all-targets`/`cargo clippy --all-targets` 编译检查，**未在 Unix/Android 运行**；Windows x86 并发通过不能证明 ARM64 内存序，本报告不以 Windows 结果替代 ARM64 实机并发验证。批次 4 真机并发压力复验待设备。

### F2【blocker】EOF/Seat 错误被吞 — 已修复（代码+回归用例已写，真机未执行）

- 修复文件：`tools/zd-sv/zd_sv.c:2662-2678`、`2752-2838`、`2586-2598`、`2911-2932`；`tools/zd-sv/vseat-host/src/unix.rs:235-241`、`655-680`。
- 行为：
  - `vseat_seat_eof_pending()` 改为三态：`1` 待处理 EOF 已 ack、`0` 无 EOF、负 errno（`read_field`/`write_field` 失败时 `return rr < 0 ? rr : -EIO`）；`vseat_read_core` 在入口、canonical 循环、poll 前后所有调用点遇到负 errno 均直接返回错误，不再当作无 EOF 等待或丢失空缓冲 VEOF。
  - `vseat_send_fg_signal` 读共享页失败返回错误；`vseat_handle_write` 顶部 `vseat_seat_read_state` 失败直接返回错误，TOSTOP 后台检查不会在状态读取失败时被跳过。
  - host `feed()` 中 `self.master.write_all`、`self.seat.bump_eof_seq()?`、信号 `kill` 错误全部传播（不使用 `let _ =` 吞掉）；`resize()` 写 winsize 与信号校验/发送错误也传播。
- 回归：
  - `b4_eof_ack_fault`（`suite.rs:2409`，helper `smoke-vseat.c:1425 mode_eof_ack_fault`）：host 锁共享页后 guest EOF ack 写返回 `-EBUSY`（errno=16），有界时间返回而非无限等待。
  - `b4_host_eof_publish_fail`（`suite.rs:3127`）：host 锁页后 `feed(VEOF)` 返回 `Err(-16)`，不再吞掉。
  - `b4_seat_lost_rw`（`suite.rs:2455`）与坏页 `read`/`readv`/`write`/`writev` 检查（`smoke-vseat.c:575` 起 `mode_seat_fault_check` 追加）验证失败不回落 socket。
  - Unix 单测 `bump_eof_seq_propagates_write_failure`（`unix.rs:911`）覆盖 `bump_eof_seq` 返回 `Err(-16)`。
- 状态：上述用例均已写入并编译通过，**批次 4 真机未执行**（无设备）。旧 B1 坏页控制面证据不作本批新回归读数。

### F3【blocker】误伤 fd≥900 普通 guest fd — 已修复（代码+回归用例已写，真机未执行）

- 修复文件：`tools/zd-sv/zd_sv.c:959-981`（`is_internal_fd` 精确集合；`vseat_fd_is_seat` 以启动时记录 socket dev/ino 识别）、`3147-3165`（`vseat_find_seat_stream_fd`/`vseat_open_seat_stream`/`vseat_handle_ioctl`）、`5611`（fstat trap）、`5370-5399`（getdents 过滤仅用 `is_internal_fd(val)`）。
- 行为：
  - 仅对精确内部 fd（`g_rootfd`、`g_vseat.seat_fd`、`g_binds[i].fd`）返回 `-EBADF`；普通 guest fd 900/1000 不命中内部集合，fstat/ioctl 透传宿主内核。
  - seat 流身份不再按 `fd < 900` 扫描，而是按 `vseat_init` 从 fd 0 记录的 `S_ISSOCK` `(st_dev, st_ino)` 匹配；`/dev/tty`、`/dev/pts/0` 重开仍通过 `F_DUPFD` 当前 seat 流 fd 实现。
  - `close`/`dup`/`dup2`/`dup3`/`fcntl`/`close_range`/`getdents64` 等内部 fd 保护保留（`zd_sv.c:5556-5679` 等）。
- 回归：`b4_fd900_passthrough`（`suite.rs:2498`，helper `smoke-vseat.c:1447`）分 configured 与 plain 两场景，覆盖 fd 3/900/1000 的 pipe/socket/file：`fstat` 类型、`FIONREAD`/ioctl 非 `-EBADF`、多 iovec `readv` 读 `abcdef`，plain 场景还在 fork 子进程验证 `setsid` 透传；suite 检查 helper 标记 `ZD_VSEAT_B4_FD900_FAILS=0` 与全部 `ZD_VSEAT_OK:fd*_k*_*`。
- 状态：已编译（arm64/x86_64 guest + Rust host），**真机未执行**；内部 fd 保护回归原有用例未弱化。

### F4【blocker】failed 态 read/write 与契约矛盾 — 选择 A：真 fail-closed

- 决策：采用 A（真 fail-closed）：配置 seat 且 seat failed/inactive 时，seat 流上 `read`/`readv`/`write`/`writev` 返回 `-EIO`；测试失败诊断标记改走独立非 seat socket fd 199；不回落普通 socket。
- 修复文件：
  - `tools/zd-sv/zd_sv.c:2845-2853`（`vseat_handle_read`：seat 流且 `!active || failed` 返回 `-EIO`）、`2911-2920`（`vseat_handle_write` 同理）、`3147-3150`（`/dev/tty` open 失败关闭返回 `-EIO`）、`3158-3168`（ioctl 失败关闭；`TCGETS/TCSETS/TIOCS*` 等返回 `-EIO`）、`5615-5618`（fstat 失败关闭）。
  - `tools/zd-sv/vseat-host/src/unix.rs:461-491`、`519-526`（`BadSeatPage` 额外建立独立 `UnixStream` 诊断 fd，pre_exec `dup2(dfd,199)` 并设环境 `ZD_VSEAT_TEST_DIAG_FD=199`；该 fd 身份与 seat dev/ino 不同，不命中 `vseat_fd_is_seat`）。
  - `tools/zd-sv/smoke-vseat.c:575` 起 `mode_seat_fault_check`：通过 `b4_emit` 输出到诊断 fd，追加坏页下 `read`/`readv`/`write`/`writev`/`TIOCGSID`/`TIOCSCTTY` 均返回 `-EIO` 检查，成功标记 `ZD_VSEAT_B4_SEAT_FAULT_OK=1`。
  - 契约候选 §2/§5/§6 已把 fail-closed 口径明确为覆盖 read/write/readv/writev 与控制操作，不再保留“普通非 seat socket 仍可写错误标记”的含混表述（仅明确独立测试诊断 fd 例外）。
- 回归：`b4_seat_lost_rw`（`suite.rs:2455`）断言 `lost_read_EIO`/`lost_readv_EIO`/`lost_write_EIO`/`lost_writev_EIO`/`lost_TIOCGSID_EIO`/`lost_TIOCSCTTY_EIO`、`ZD_VSEAT_B4_SEAT_FAULT_OK=1`、退出码 0 且无 `ZD_VSEAT_FAIL:`。
- 状态：已编译通过；**真机未执行**，坏页新用例读数待复验。

### F5【major】TIOCSPGRP / host 信号归属 — 已修复（代码+负例/正例已写，真机未执行）

- 修复文件：
  - guest C：`tools/zd-sv/zd_sv.c:2497-2584`（`vseat_make_pid_stat_rel` 构造 `<pid>/stat` 相对路径；`vseat_pgid_session_status` 扫描宿主 `/proc`：`0` 无此进程组、`1` 有成员在当前会话、`2` 仅存在于其他会话或无法确认归属）；`2586-2598`（`vseat_send_fg_signal` 发信号前校验 `status==1`）；`3244-3265`（`TIOCSPGRP`：`pgid<=1`→`-EINVAL`，其他会话→`-EPERM`，不存在→`-ESRCH`，通过后才写 `fg_pgid`）；`3211-3230`（`TIOCSWINSZ` 变更后经 `vseat_send_fg_signal` 返回校验错误）。
  - host Rust：`tools/zd-sv/vseat-host/src/unix.rs:367-401`（`parse_proc_stat_pgrp_sid`/`proc_has_session_pgrp` 读 `/proc/<pid>/stat`）；`645-653`（`check_guest_signal_target`：`pgid<=1`→`Err(-3)`，非 guest 会话/无法确认→`Err(-1)`）；`655-680`（`feed` 每次信号前 fresh 重读 `fg_pgid` 后校验，失败不 `kill`）；`692-712`（`resize` 同样 fresh 校验后 `kill`）；`405-433`（`spawn_test_canary` 改为 `fork` 子进程 `setpgid(0,0)+pause`，不依赖执行 `/system/bin/sleep`，避免 Android app 域执行系统二进制 SELinux 限制）。
- 回归：
  - `b4_signals_ownership`（`suite.rs:2911`）：host canary 进程组（host 会话，不是 guest 会话）→ `feed`/`resize` 返回 `Err(-1)` 且 canary 存活；`2147480000`→`Err(-1)`；`0`/`-7`→`Err(-3)`；恢复 `fg_pgid=guest` 后 `feed(^C)` 正常 `Ok(())` 且 guest 以 signal=2 退出。guest `tiocspgrp-invalid` 模式（`smoke-vseat.c:1816`）验证合法自身 pgid 返回 0、host pid/host pgid 返回 `-EPERM` 或 `-ESRCH`、`2147480000` 返回 `-ESRCH`；`tiocswinsz-invalid-fg`（`smoke-vseat.c:1866`）验证宿主把 fg_pgid 伪造为 canary 后 guest `TIOCSWINSZ` 返回 `-EPERM` 且 canary 存活。
- 风险/未验：Android app 域 `/proc/<pid>/stat` 对同 UID host/guest/canary 的可见性需真机复验；若读取被拒，host 端按 fail-closed 拒绝信号（返回 `-EPERM`），不会误杀。**本批真机未执行**。

### F6【major】契约证据状态与测试计数口径 — 已修订（新增用例未执行，状态已降级）

- 新增运行时用例（helper 模式位于 `smoke-vseat.c`，suite 位于 `suite.rs`，硬门标记位于 `MainActivity.java:610-621`、`run-probe.sh:182`）：
  - 非 seat 透传：`b4_fd900_passthrough`（plain 场景含 fork `setsid` 透传；configured+plain 的 fstat/ioctl/readv）；
  - `ECHONL`：`b4_echonl`（suite 2575，helper 1580）；
  - `NOFLSH`：`b4_noflsh`（suite 2617，helper 1614）；
  - `SIGTTIN` 忽略/阻塞：`b4_sigttin_ignore_block`（suite 2657，helper 1659）；
  - `readv` 非法 iovcnt/坏 iovec/部分 scatter/4096 封顶/坏指针：`b4_readv_edges`（suite 2719，helper 1684/1711/1733/1750）；
  - 坏页 `read`/`readv`/`write`/`writev`/`TIOCGSID`/`TIOCSCTTY`：`b4_seat_lost_rw`（suite 2455，helper 575）；
  - `VMIN/VTIME` 竞态：`b4_vtime_race`（suite 2855，helper 1772）；
  - 信号归属：`b4_signals_ownership`（suite 2911，helper 1816/1866）；
  - pre_exec 发布失败/父进程修复：`b4_preexec_publish`（suite 3073，helper 1850）；
  - host EOF 发布失败：`b4_host_eof_publish_fail`（suite 3127）。
- 契约状态修订：`docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md` 将批次 4 新增但未执行的运行时用例一律标为“**已实现，新增用例未执行**”；此前只有代码路径、无独立运行时证据的 `ECHONL`、`NOFLSH`、忽略/阻塞 `SIGTTIN`、非 seat `setsid`/`fstat`/`readv`、`readv` 非法 iovcnt/坏 iovec/部分 scatter/4096 封顶、坏页 read/write 等均已降级，不再写“已实现且有证据”；第三批已有历史真机证据的项明确标“历史真机已验（第三批基线）”，并注明 batch4 改动后待复验。
- 测试计数按平台分开：
  - 源码测试函数：`ldisc.rs` 15 + `seat.rs` 5 + `unix.rs` 3 = 23（`unix.rs` 含本批新增 2 个：`bump_eof_seq_propagates_write_failure`、`seqlock_concurrent_writer_reader_never_torn`）。
  - Windows 实际运行：`cargo test --locked --offline` → 20 passed（15 ldisc + 5 seat；`unix.rs` 因 `#![cfg(unix)]` 不编译；`main` 0、doc-tests 0）。
  - Unix/Android 平台：`unix` 模块的 3 个测试**未执行**（无可用 Unix cargo 运行环境；本批仅做 arm64 `cargo check --all-targets`/`cargo clippy --all-targets` 编译检查）。契约与报告不再写“20 tests”冒充全平台。

### F7【major】VMIN/VTIME 竞态 — 已修复（代码+并发超时用例已写，真机未执行）

- 修复文件：`tools/zd-sv/zd_sv.c:2718-2750`（`vseat_recv_nonblock` 使用 `recvfrom(..., MSG_DONTWAIT)`；`vseat_wait_recv_until` 用 `ppoll` + `clock_gettime(CLOCK_MONOTONIC)` 绝对截止时间循环，`EAGAIN` 时按剩余时限重试而不是阻塞 `read`）、`2752-2838`（`vseat_read_core`）：
  - canonical 路径：`vseat_poll_readable(fd, 50)` 后 `vseat_recv_nonblock`，`EAGAIN` 继续检查 EOF/等待；
  - `VMIN=0, VTIME=0`：`vseat_recv_nonblock`，无数据返回 0；
  - `VMIN=0, VTIME>0`：`vseat_wait_recv_until(now + VTIME*100ms)`，poll→recv 被其他读者消费时 `EAGAIN` 继续剩余时限，超时返回 0；
  - `VMIN>0, VTIME>0`：首字节按 `VTIME` 绝对截止等待；之后凑 VMIN 的每一片也按剩余 `VTIME` 等待，超时返回已得字节；不再在 poll 可读后调用阻塞 `read`；
  - `VMIN>0, VTIME==0`：按 POSIX 无 VTIME 上界，仍走阻塞 `read` 循环凑 VMIN（该分支不存在“poll 后被消费导致超过 VTIME 上界”的问题；已在契约中说明）。
- 回归：`b4_vtime_race`（`suite.rs:2855`，`smoke-vseat.c:1772 mode_vtime_race`）：设置 `VMIN=0/VTIME=2`，fork 父子在约 400ms 同时读，宿主在 READY 后 480ms 喂 1 字节 `'x'`；断言两读者返回之和为 1、errno=0、父读耗时 0..=900ms、子/父均设 `alarm(4)` 防挂死、退出码 0。
- 状态：已编译通过，**真机未执行**；竞态可观察行为待复验。

### F8【minor】pre_exec 发布失败 — 已修复（代码+测试已写，真机未执行）

- 修复文件：`tools/zd-sv/vseat-host/src/unix.rs:269-275`（`preexec_set_guest_pid(pid, partial)` 每次 write_field 失败即返回 `Err`）、`527-536`（pre_exec 中 setsid 后调用发布，失败通过 `io::Error::from_raw_os_error` 使 `Command::spawn` 失败）、`559-573`（父进程在 spawn 成功后**无条件**调用 `write_guest_pid` + `write_fg_pgid`，读回校验两者等于子进程 pid，否则 kill/reap 子进程并返回 raw errno）。
- 回归：`b4_preexec_publish`（`suite.rs:3073`）：
  - `PartialPreExecPublish` 模式：pre_exec 只发布 `guest_pid`，父进程修复 `fg_pgid`；helper `publish-check`（`smoke-vseat.c:1850`）等待 250ms 后断言 `pid == pgid == sid == TIOCGPGRP` 并输出 `ZD_VSEAT_B4_PUBLISH_OK=1`；suite 还断言 `snapshot_state` 两者等于 guest pid；
  - `LockedBeforeSpawn` 模式：锁共享页使 pre_exec 发布失败，`spawn()` 必须返回 raw errno 16（`EBUSY`）且不启动 guest。
- 状态：已编译通过；**真机未执行**。

### F9【minor】契约边界逐项补齐 — 已写入候选契约

修订文件：`docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`（仍标“状态：候选，未冻结”，注明经独立 review F1–F9 修订；未改冻结 `docs/ZD-SV-CONTRACT.md`、`FEATURE-LEDGER`、旧 tag、旧 batch3 报告）：

- `TCSETSF` 写 termios 与递增 `flush_seq` 为两次独立共享页写、非原子，存在 host 先见新 termios 后见冲刷请求的窗口（契约 §4.2/§4.4；实现 `zd_sv.c:3180-3205`）。
- `TIOCSCTTY` 忽略 `arg`，不实现跨会话抢占/force 语义（`zd_sv.c:3278-3296`；契约 §2/§4.1/§4.4）。
- `readv(iovcnt=0)` 在 seat fd 返回自定义 `-EINVAL`（与 Linux `readv(0)=0` 不同），负数/`>1024` 同 `-EINVAL`（`zd_sv.c:2856`）。
- `/dev/tty`、`/dev/pts/0` 重开忽略 `O_NONBLOCK` 等标志，仅处理 `O_CLOEXEC`/`O_DIRECTORY`（`zd_sv.c:3147-3155`；契约 §2/§4.1/§4.4）。
- `munmap` 失败被忽略：`zd_sv.c:2883`、`2906`（readv 暂存释放）、`3053-3074`（pre_exec/remap 释放）均为 best-effort，契约 §4.4 明确不构成资源/安全保证。
- 坏页下新增 `TIOCGSID`/`TIOCSCTTY` 以及 `read`/`readv`/`write`/`writev` fail-closed 检查已加运行时代码（`smoke-vseat.c:575` 起，suite `b4_seat_lost_rw`），**未执行**；旧 B1 坏页证据只覆盖旧控制面操作，不冒充新读数。
- 并发 EOF ack 未验证、多 seat/多窗口不支持、真实 Android 屏幕 resize 生产接线未做、完整 POSIX termios 不支持、`zd_vt` 接线/C→Rust/生产接入/T35 D/四臂性能/16KB/x86_64 运行时未做；不是安全沙箱、不隔离恶意 guest（契约 §3/§4.4/§5/§7）。

## 3. 测试、门禁与证据（批次 4 实跑记录）

### 3.1 host Rust（工作目录 `tools\zd-sv\vseat-host`）

| 命令 | 结果 |
|---|---|
| `cargo fmt --check` | rc=0 |
| `cargo test --locked --offline` | Windows 实跑 20 passed（ldisc 15 + seat 5；main 0；doc 0）；rc=0 |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | rc=0（Windows；unix 模块不编译） |
| `cargo check --target aarch64-linux-android --locked --offline` | rc=0 |
| `cargo clippy --all-targets --locked --offline --target aarch64-linux-android -- -D warnings` | rc=0（编译 unix 模块与测试代码） |
| `cargo check --all-targets --target aarch64-linux-android --locked --offline` | rc=0 |

说明：Windows 20 与源码 Unix 23（15+5+3）分开计数；Unix/Android 实跑未执行（无 Unix cargo 环境/无 Android 运行设备），新增 unix 测试只做了 arm64 编译检查。

### 3.2 仓库门禁（Git Bash `D:\Program Files\Git\bin\bash.exe`，非 WSL）

- `bash tools/zd-sv/check-declarations.sh` → `ZD_SV_DECLARATIONS_OK files=35`，rc=0。
- `bash -n tools/zd-sv/probe/run-probe.sh` → rc=0（`BASH_SYNTAX_OK`）。
- `python3 tools/check-security-gates.py` → Manifest 导出面、原生产物、Kotlin 宿主边界、密钥与 CI 权限全部通过，rc=0。
- `git diff --check 916a26b..HEAD`（代码/契约提交 `1dcb151`）→ rc=0；提交前 `git diff --check` rc=0。

### 3.3 探针构建与新证据目录

- 构建命令：Git Bash 下 `bash tools/zd-sv/probe/build-probe.sh /c/Users/guoli/AppData/Local/Temp/zd_vseat_t35a_b4_final_out/probe-build`；日志 `%TEMP%\zd_vseat_t35a_b4_final_out\build_probe.log`（rc=0；clang 仅既有宏重定义 warning，无错误）。
- 最终产物 SHA-256（均在 `%TEMP%\zd_vseat_t35a_b4_final_out\probe-build\`）：

| 产物 | SHA-256 |
|---|---|
| `arm64\libzd_sv.so` | `6f12d58db8e9bc327dd2b5b691ff707497e74a3bd5c050d30c033f1359cd9ec9` |
| `x86_64\libzd_sv.so` | `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2` |
| `arm64\zd_vseat_host` | `e17cbdea41b490c5d282b04f793eba20845ebb8591ae2d09797467aae3a6bea9` |
| `arm64\zd_sv_vseat_test` | `473e3673e0ea4920f678221d6714f46e85caf1ede75f6b2300e6f635f80feba6` |
| `arm64\libzd_bench.so` | `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213` |
| `x86_64\libzd_bench.so` | `f6d8078ec104ca31594f4424574dca2abfa15d697761f1cfa1287df42b8b4926` |
| `arm64\zd_sv_hotpath_test` | `270404bf4f8f034b7d1fab5006caebdbf49c8a5909adc5fdf39753a81c81e18f` |
| `x86_64\zd_sv_hotpath_test` | `5ff0e2ab3c171c6d2adf6ca4efdd12f62aa2da1542f81907997f46e83f839a9d` |
| `zdsv-probe.apk` | `82c7f0f3f22e645dec1fe8e1b93af31a9563e798035fb39bffbe1219ec163404` |

- F1 反汇编/符号证据（同一新证据目录；不带 `probe-build` 前缀）：`zd_vseat_host_seqlock_evidence.arm64` `dd57e37545457b1090ea20d44a655b282b8a80b09c1477b226c57ed5f7b21473`；`host_seqlock_evidence.disasm.txt` `e1e1f371569004d20afa7f1c0cda1eae0638b255f3bf14708961d933d4807a04`；`host_seqlock_symbols.txt` `bbe1be11ce13d279eed85bd0b4b9eb75b7a7d88259958b7f6bfede08fc22da4a`；`seqlock_read_state_disasm.txt` `06802b0fefc9700e3c5d20e4c0f2af63f0c55ff04c943d57d40f7aef00ea5014`；`seqlock_feed_write_disasm.txt` `1068abb28186288714437f4d609057582887ea1fdd8b5cff7594888315b95494`；`guest_libzd_sv_disasm.txt` `83403206d74f95f4c473edf44ee5761cccfa43d2d7d822f44464d09e9a478255`；`build_probe.log` `c175204af5f45d48c4f6b2b5b3837ec3af19b31b5fdd7ec8e2fbb4e9cc44ca3d`。
- **设备状态**：`adb devices -l` 输出为空（无在线设备；两次检查均空）。因此：
  - 批次 4 全量 App 域真机探针（原 28 项固定门 + 第一/二/三批 25 项 + 新增 11 项 b4 用例）**未执行**；
  - 新证据目录**无 `app_result.txt`、无新设备日志**；旧批证据 `zd_vseat_t35a_b3_final_out` 等未覆盖、未充当批次 4 读数；
  - smoke-vseat / suite 的 B4 新用例已编译进 arm64 `zd_sv_vseat_test` 与 `libzd_vseat_host.so`/APK，硬门标记已接入 `MainActivity.java:610-638` 与 `run-probe.sh:182`，待设备恢复后复跑。

### 3.4 单文件变异

- **未执行**（0 个有效红绿变异记录）。原因：本批新回归位于 arm64 guest C 与 `#![cfg(unix)]` host 运行时，需要在线 Android 设备或 Unix 运行环境；本机 Windows 无法运行 arm64 guest 探针，云主机无 cargo/rustc，`adb` 无设备。故未伪造红绿读数、恢复 SHA 或干净基线哈希；待在设备恢复后按任务要求做至少 2 个单文件变异（如关闭 EOF 错误传播、改变 fd 判定、关闭 F8 发布校验）并仅恢复被改文件重跑。

## 4. 未做与待拍板/待复验项

- **待复验（阻塞）**：
  1. 用当前 HEAD 构建产物在设备上跑全量 App 域探针，记录 `app_result.txt` 与日志的套件/用例/失败/跳过数、mtime、最终硬门、产物 SHA；验证原 28 固定门、第一/二/三批 25 项与新增 11 项 `b4_*` 用例及 `ZD_VSEAT_T35A_B4_HARD_GATE_OK`。
  2. 设备端运行 `unix.rs` 新增 2 个单测（含 `seqlock_concurrent_writer_reader_never_torn`、`bump_eof_seq_propagates_write_failure`）或在可用 Linux/Android 环境跑 23 个源码测试，分别记录平台计数。
  3. 至少 2 个覆盖本轮新回归的单文件红→恢复→绿变异，记录读数、恢复后源码 SHA、干净基线产物哈希。
  4. 设备端实测 F5 `/proc` 归属扫描在 Android app 域可见性、canary fork 负例、F7 并发超时、F2 锁页故障注入、F8 pre_exec 部分发布修复、F4 坏页 read/write fail-closed、F3 fd900/1000 透传、F6/F9 新用例。
- **待拍板/已知未决（不阻塞本批代码，但阻塞冻结）**：
  - F4 已按优先项 A（fail-closed `-EIO`）实现并写入契约，不保留“原始 socket 诊断”第二种口径；若验收方希望保留诊断透传需另立新单改契约与测试。
  - 并发 EOF ack（多线程同时 `vseat_seat_eof_pending()`）未验证，候选契约列出不保证；是否需支持由后续单决定。
  - 多 seat/多窗口、真实 Android 屏幕 resize 生产接线、完整 POSIX termios、`zd_vt` 接线、C→Rust、生产接入、T35 D/四臂性能/16KB/x86_64 运行时均为明确非目标，需另单。
- **状态声明**：本批**未冻结、未 Rust 化、未接生产、未 push、未合 main/proto、未建 tag**；不是安全沙箱，不隔离恶意 guest，不宣称已支持现代工具链、可替换 proot 或完整内核 PTY。修完待蓝总管与作者之外的独立 reviewer 复审；因设备阻塞，报告首行为 `BLOCKED` 而非 `DONE`。