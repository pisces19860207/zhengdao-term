DONE

# 虚席 T35 A batch4 独立 review 冻结阻断修复（F1–F9）报告

> 状态说明：首行 `DONE` 表示 F1–F9 的代码修复、回归用例、候选契约修订、arm64 Android App 域官方真机探针、Android arm64 host 单元测试、1 个有效单文件红→恢复→绿变异和仓库门禁均已完成并本地提交。任务仍处**候选阶段，未冻结**，须交蓝总管与作者之外的独立 reviewer 复审；本批未 Rust 化、未接生产、未 push、未合 `main`/`proto/zd-sv`、未建 tag。

## 1. 工作树、提交链与范围边界

- 仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`
- 基线（batch3 被审提交，独立 review 判定不能冻结）：`916a26b4bff39afe7eee7622d0944cf1b67c9b8f`
- 独立工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-t35a-batch4`
- 独立分支：`feat/zd-vseat-t35a-batch4-20261229`
- 本地提交链：
  - `1dcb151b8a016bd762886a4dd0603684c658d07d` `fix(vseat): address review F1-F9 blockers in T35A batch4`（F1–F9 主体代码/测试/契约初版）
  - `dbbcccbf4ac461e70846ca4f70af0da963e2834c` `docs(vseat): record batch4 F1-F9 fixes and blocked device verification`（设备阻断版报告）
  - `dfb9ca771bb078514369c31198261da3dd7ca5fa` `fix(vseat): move internal fd domain above 900/1000 and correct b4 echonl/fd900 regressions`（真机复验发现的内部 fd 基数冲突与测试夹具校正）
  - `04dfe54b14aa7765b8c5d7f0d749c0a62e390240` `test(vseat): initialize seqlock stress test page to consistent termios invariant`（Unix 并发单测初始页不变量修正）
  - 本报告、候选契约修订与最终真机/变异记录的本地文档提交；该提交之后 `git rev-parse HEAD` 为最终交付 HEAD（交付回复给出完整 SHA）。代码、测试与契约逻辑的最终提交为 `04dfe54b14aa7765b8c5d7f0d749c0a62e390240`。
- 修改文件（仅本批范围；未触碰 `proto/zd-sv`、旧 worktree/旧报告/旧证据、冻结 tag、`docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md`、jniLibs、`zd_proot`、生产 APK）：
  - `tools/zd-sv/zd_sv.c`
  - `tools/zd-sv/smoke-vseat.c`
  - `tools/zd-sv/vseat-host/src/unix.rs`
  - `tools/zd-sv/vseat-host/src/suite.rs`
  - `tools/zd-sv/probe/run-probe.sh`
  - `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`
  - `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`（仍标候选、未冻结，注明经独立 review 修订）
  - `docs/ZD-VSEAT-T35A-BATCH4-20261229.md`（本报告）
- 命名：本批新增内容统一为 `zd_vseat`／`ZD_VSEAT_*`／`vseat-host`／`zd_vseat_host`，未使用旧名。
- 明确边界：本批未扩成 Rust 化、生产接入、多 seat/多窗口、完整 POSIX tty 或新功能；不宣称已支持现代工具链、可替换 proot 或安全沙箱。

## 2. F1–F9 逐项修复、状态、file:line、测试与红绿证据

### F1【blocker】host 共享页 seqlock ARM64 内存序 — 已修复并完成 ARM64 真机/反汇编/单测验证

- 修复文件：`tools/zd-sv/vseat-host/src/unix.rs:160-210`（`read_field`/`write_field`）、`:212-231`（`read_state`）、`:235-241`（`bump_eof_seq`）。
- 行为：
  - `read_field`：首读 `seq.load(Ordering::Acquire)` → volatile 数据读 → `std::sync::atomic::fence(Ordering::Acquire)`（真实硬件屏障）→ 第二读 `seq.load(Ordering::Acquire)` → 比较；失败重试 1024 次返回 `-EIO`。不再使用仅 `compiler_fence` 的写法。
  - `write_field`：CAS `AcqRel` 持锁 → 奇数 `seq` 存（Relaxed）→ `fence(Release)` → volatile 数据写 → `fence(Release)` → 偶数 `seq.store(Release)` → `lock.store(0, Release)`。
  - guest C `tools/zd-sv/zd_sv.c:2601-2621` 的 `__atomic_load_n(..., __ATOMIC_ACQUIRE)` → 拷贝 → `__atomic_thread_fence(__ATOMIC_ACQUIRE)` → 第二 Acquire load 配合同样使用真实硬件屏障；写路径对应 `__ATOMIC_RELEASE`。
- ARM64 反汇编证据（最终代码、带符号 release host，构建 env：`CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=1`，NDK `aarch64-linux-android35-clang.cmd`，`RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384'`，`cargo build --locked --release --offline --target aarch64-linux-android --target-dir %TEMP%\zd_vseat_t35a_b4_seqlock_target`）：
  - 证据文件位于 `%TEMP%\zd_vseat_t35a_b4_final_out\`：`zd_vseat_host.debug.arm64`（SHA-256 `bb83632186fff193fa6c088025fe924451822d1fceb561aa1314ca9e19560c72`）、`seqlock-host-read_state.disasm.txt`（`1f3d904ba94ca1f110ba78bd51545d64c55041d1eb891b18b822b7c5213c275f`）、`seqlock-host-feed.disasm.txt`（`3a68c63915f15218c84b059caa78fb24896034f9f2cfed1dbaf947876e96209c`）。
  - `SharedSeat::read_state`：`5de9c ldar w9,[x0]`（首 seq Acquire）→ 数据读取 `5dea4..5e03c` → `5e040 dmb ishld`（Acquire fence）→ `5e044 ldar w0,[x0]`（第二 seq Acquire）；`5e048 cmp w9,w0` / `5e04c b.ne 0x5de90`（不同则重试）。
  - `Session::feed` 内联写路径：`61f98 str w11,[x8,#0x10]`（奇 seq 存）→ `61fa0 dmb ish` → 数据写 `61fa4..61fb8` → `61fbc dmb ish` → `61fc0 stlr w10,[x12]`（偶 seq Release）→ `61fc4 stlr wzr,[x13]`（锁释放）。
  - guest 最终 `arm64\libzd_sv.so`（SHA-256 `157293d1…f52405`）反汇编统计：`dmb ishld=6`、`dmb ish=10`、`ldar=14`、`ldaxr=1`、`stlr=14`、`stlxr=1`。
- Unix 并发回归：`unix.rs:918` `seqlock_concurrent_writer_reader_never_torn`（20 万次交替写/读校验共享页不撕裂）与 `unix.rs:911` `bump_eof_seq_propagates_write_failure` 已在 Android arm64 真机实跑通过（23 passed / 0 failed，日志 `%TEMP%\zd_vseat_t35a_b4_final_out\unix-host-tests-android-arm64.log`，测试二进制 `zd_vseat_host.unix_tests.arm64` SHA-256 `6c1e5c36…089e7eeb`）。
  - 说明：首次设备实跑暴露测试页初始 termios 的 `iflag != lflag` 导致首轮合法读取误报不一致（非 seqlock 撕裂）；已由 `04dfe54b…` 在启动写线程前把初始 termios 写为一致不变量，未弱化断言，复跑 23/23 通过。Windows x86 20 tests 通过不作为 ARM64 内存序证据。

### F2【blocker】EOF/Seat 错误被吞 — 已修复，真机+RUST 单测+单文件变异

- 修复文件：`tools/zd-sv/zd_sv.c:2662-2678`（`vseat_seat_eof_pending` 三态：1 已消费 EOF／0 无／负 errno；read_field 或 write_field 失败均返回 `rr < 0 ? rr : -EIO`）、`:2752-2783`（`vseat_read_core` 入口/canonical 循环/poll 前后全部遇负 errno 返回，不再当无 EOF）、`:2586-2598`（`vseat_send_fg_signal` 读状态/读 fg 失败 fail-closed）、`:2911-2935`（`vseat_handle_write` 顶部状态读取失败直接返回，不跳过 TOSTOP 检查）。
- host：`unix.rs:235-241` `bump_eof_seq` 保留 `?` 传播，`unix.rs:655-680` `feed()` 中 `bump_eof_seq()?` 向调用方传播；`resize()` 同样传播写 winsize/信号错误。
- 回归：
  - `b4_eof_ack_fault`（`suite.rs:2409`，helper `smoke-vseat.c:1425 mode_eof_ack_fault`）：host 先发布 `eof_seq=1`/`eof_ack=0`（seq 偶）再置页面 `lock=1`，guest 状态读/EOF 字段读可完成，只有 `eof_ack` 写 CAS 失败；要求 guest `read` 在 0..=1000ms 内返回 `-1/errno=16`（EBUSY）、退出码 0，禁止把失败当无 EOF 后挂起。当前 App 域真机 PASS。
  - `b4_host_eof_publish_fail`（`suite.rs:3127`）：host 锁页后 `feed(VEOF)` 返回 `Err(-16)`，不吞掉。当前 App 域真机 PASS。
  - Unix 单测 `bump_eof_seq_propagates_write_failure`（`unix.rs:911`）覆盖 `bump_eof_seq` 返回 `Err(-16)`；Android arm64 实跑 PASS。
- 单文件红绿变异（覆盖本项新回归，见 §3.4）：只改 `zd_sv.c` 把 `vseat_seat_eof_pending()` 两个错误返回分支改为 `return 0`（关闭 EOF 错误传播），`b4_eof_ack_fault=FAIL`（`returns_EBUSY`/`bounded_ms`/`exit0` 断言失败，`failed_cases=1 all_pass=0`，探针 rc=1）；仅恢复 `zd_sv.c` 后复绿。

### F3【blocker】误伤 fd≥900 普通 guest fd — 已修复，真机验证

- 修复文件：`tools/zd-sv/zd_sv.c:378`（`ZD_INTERNAL_FD_MIN=2048`）、`:959-971`（`is_internal_fd` 精确集合，不按数值阈值拒绝）、`:973-981`（`vseat_fd_is_seat` 以启动时记录 socket `(st_dev, st_ino)` 识别 seat 流，不按 `fd<900` 扫描）、`:3147-3155`（`vseat_open_seat_stream` 按记录的 seat 流 fd 重开）、fstat/ioctl trap 只在 `is_internal_fd(fd)` 时返回 `-EBADF`，其余透传。
- 真机发现与修正：旧基数 900 会与普通 guest fd 900 冲突（内部 rootfd/seat fd 占用 900），故把内部 fd 分配下限移至 2048；`b4_fd900_passthrough` helper 的 `orig==target` 时先 close 再 dup3 自伤已修正为保留原 fd；内部 fd 精确保护、close/dup/fcntl/close_range/getdents 过滤保持不变。
- 回归：`b4_fd900_passthrough`（`suite.rs:2498`，helper `smoke-vseat.c:1447`）在 configured 与 plain 两场景打开 fd 3/900/1000 的 pipe/socket/file，验证 `fstat` 类型、ioctl/FIONREAD 非 `-EBADF`、多 iovec `readv` 读到 `abcdef`；plain 场景 fork 子进程 `setsid` 透传成功；helper 输出 `ZD_VSEAT_B4_FD900_FAILS=0` 与全部 `ZD_VSEAT_OK:fd*` 标记。当前 App 域真机 PASS；`ZD_VSEAT_PROC_FD_SCAN numeric=4 has0=1 has1=1 has2=1 sees198=0 sees_ge900=0 list=0,1,2,4` 证明内部 fd 隐藏。
- 内部 fd 保护回归由固定门与旧 vseat 用例覆盖，均在当前 App 域探针通过，未弱化。

### F4【blocker】failed 态 read/write 与契约矛盾 — 选择 A：真 fail-closed

- 口径：配置 seat 且 `!active || failed` 时，seat 流上的 `read`/`readv`/`write`/`writev`、`fstat`/`stat`/`statx`/`readlink`、tty ioctl（含 `TCGETS`、`TIOCGSID`、`TIOCSCTTY`、`TIOCGPGRP`）及 `/dev/tty`、`/dev/pts/0` open 一律 `-EIO`；不回落原始 socket。诊断 marker 走独立非 seat socketpair fd 199（`ZD_VSEAT_TEST_DIAG_FD`），其 dev/ino 与 seat 不同，`vseat_fd_is_seat` 不识别为 seat 流。
- 修复文件：`zd_sv.c:2845-2853`（`vseat_handle_read` failed 返回 `-EIO`）、`:2911-2920`（`vseat_handle_write` 同理）、`:3147-3168`（open/ioctl fail-closed）、fstat/stat/statx/readlink trap 对应失败分支；`unix.rs:461-526`（`BadSeatPage` 独立诊断 fd `dup2(dfd,199)`）。
- 回归：`b4_seat_lost_rw`（`suite.rs:2455`，helper `smoke-vseat.c:575 mode_seat_fault_check`）追加坏页 `read`/`readv`/`write`/`writev`/`TIOCGSID`/`TIOCSCTTY`/open 等 `-EIO` 检查并输出 `ZD_VSEAT_B4_SEAT_FAULT_OK=1`；当前 App 域真机 PASS（`lost_read_EIO`/`lost_readv_EIO`/`lost_write_EIO`/`lost_writev_EIO` 等全过）。
- 契约：候选契约 §2/§5/§6 明确 fail-closed 覆盖 read/write/readv/writev 与控制操作，仅把独立非 seat 测试诊断 fd 列为夹具例外，不再保留“普通 socket 回落”含混表述。

### F5【major】TIOCSPGRP / host 信号归属 — 已修复，真机威胁负例通过

- 修复文件：
  - guest C：`zd_sv.c:2497-2521`（`vseat_make_pid_stat_rel` 构造 `<pid>/stat` 相对路径，修复直接把目录路径 open 的错误）、`:2523-2584`（`vseat_pgid_session_status` 扫描宿主真实 `/proc` raw gate 判定 `0` 无组／`1` 属于当前 guest 会话／`2` 仅他会话或无法确认）、`:2586-2598`（`vseat_send_fg_signal` 发信号前校验归属）、`:3244-3265`（`TIOCSPGRP`：`pgid<=1`→`-EINVAL`；他会话→`-EPERM`；不存在→`-ESRCH`；通过后才写共享页 `fg_pgid`）、`:3211-3230`（`TIOCSWINSZ` 变更后信号校验错误透传）。
  - host Rust：`unix.rs:367-401`（`proc_has_session_pgrp` 解析 `/proc/<pid>/stat`）、`:405-433`（`spawn_test_canary` 改为 fork 子进程 `setpgid(0,0)+pause`，不执行 `/system/bin/sleep` 避免 app 域 SELinux 风险）、`:645-653`（`check_guest_signal_target`：`pgid<=1`→`Err(-3/-ESRCH)`，非 guest 会话/无法确认→`Err(-1/-EPERM)`）、`:655-680`（`feed()` 每次发信号前 fresh 重读 `fg_pgid` 校验，失败不 `kill`）、`:692-712`（`resize()` 对 SIGWINCH 同样 fresh 校验后 `kill`）。
- 回归 `b4_signals_ownership`（`suite.rs:2911`，helper `smoke-vseat.c:1816 tiocspgrp-invalid`、`:1866 tiocswinsz-invalid-fg`）：host canary 进程组→`feed`/`resize` 返回 `Err(-1)` 且 canary 存活；任意值 `2147480000`→`Err(-1)`；`0`/`-7`→`Err(-3)`；恢复 guest fg 后 `feed(^C)` 正常且 guest 以 signal=2 退出；guest 合法自身 pgid→0，host pid/host pgid→`-EPERM` 或 `-ESRCH`，不存在组→`-ESRCH`；`TIOCSWINSZ` 遇到伪造 canary fg→`-EPERM` 且 canary 存活。当前 App 域真机 PASS；合法 job control 旧用例 `b2_job_control` 等保持 PASS。

### F6【major】契约证据状态与测试计数口径 — 已修订，全部补测真机 PASS

- 新增运行时用例（helper 在 `smoke-vseat.c`，suite 在 `suite.rs`，标记接入 `MainActivity.java:610-634` 与 `run-probe.sh` 硬门）当前 App 域结果：
  - 非 seat 透传：`b4_fd900_passthrough`（`suite.rs:2498`，`smoke-vseat.c:1447`）PASS（含 fork `setsid`、fd 900/1000 fstat/ioctl/readv）。
  - `ECHONL`：`b4_echonl`（`suite.rs:2575`，`smoke-vseat.c:1585`）PASS；输入 `line\n` 按规范返回 5 字节 `line\n`，真机发现原 helper/suite 误期望 8 字节，已校正期望（非放宽实现）。
  - `NOFLSH`：`b4_noflsh`（`suite.rs:2617`，`smoke-vseat.c:1619`）PASS。
  - `SIGTTIN` 忽略/阻塞：`b4_sigttin_ignore_block`（`suite.rs:2657`，`smoke-vseat.c:1659`）PASS，返回 `-EIO` 不挂起。
  - `readv` 非法 iovcnt（0/-1/1025）、坏 iovec、部分 scatter、坏指针、4096 封顶：`b4_readv_edges`（`suite.rs:2719`，helper `smoke-vseat.c:1689/1716/1738/1755`）四子场景全 PASS。
  - 坏页 `read`/`readv`/`write`/`writev`/`TIOCGSID`/`TIOCSCTTY`/open 等：`b4_seat_lost_rw`（`suite.rs:2455`，`smoke-vseat.c:575`）PASS。
  - `VMIN/VTIME` 竞态：`b4_vtime_race`（`suite.rs:2855`，`smoke-vseat.c:1777`）PASS。
  - 信号归属：`b4_signals_ownership`（`suite.rs:2911`）PASS。
  - pre_exec 发布失败/父进程修复：`b4_preexec_publish`（`suite.rs:3073`，`smoke-vseat.c:2001 publish-check`）PASS。
  - host EOF 发布失败：`b4_host_eof_publish_fail`（`suite.rs:3127`）PASS。
- 契约 `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md` 已按真机证据把 §4.1–§5 的上述项从“未执行/仅代码路径”更新为“已验（批次 4 App 域真机）”；仍无证据的并发 EOF ack、多 seat、生产 resize 接线、完整 POSIX termios 保持“未验证/不支持”，不冒充已验。
- 测试计数按平台分开：
  - 源码测试函数：`ldisc.rs` 15 + `seat.rs` 5 + `unix.rs` 3 = 23（`unix` 含本批新增 `bump_eof_seq_propagates_write_failure`、`seqlock_concurrent_writer_reader_never_torn`）。
  - Windows 实跑：`cargo test --locked --offline` → 20 passed（15 ldisc + 5 seat；`unix.rs` 因 `#![cfg(unix)]` 不编译；`main` 0、doc 0）。
  - Android arm64 真机实跑：交叉编译 `cargo test --no-run --target aarch64-linux-android` 推送设备运行 → 23 passed / 0 failed（日志与测试二进制 SHA 见 §3.1/§6）；不再以“20 tests”代表全平台。

### F7【major】VMIN/VTIME 竞态 — 已修复，真机并发超时通过

- 修复文件：`zd_sv.c:2718-2750`（`vseat_recv_nonblock` 使用 `recvfrom(..., MSG_DONTWAIT)`；`vseat_wait_recv_until` 用 `ppoll` + `CLOCK_MONOTONIC` 绝对截止时间循环，EAGAIN 时按剩余时限重试）、`:2752-2838`（`vseat_read_core`）：
  - canonical 路径 poll 后用 nonblock recv；EAGAIN 继续检查 EOF/等待；
  - `VMIN=0/VTIME=0` nonblock 立即返回；
  - `VMIN=0/VTIME>0` 绝对截止等待，poll 可读被其他读者消费后继续按剩余时限等待，超时返回 0；
  - `VMIN>0/VTIME>0` 首字节及后续凑 VMIN 分片均按剩余 VTIME 截止等待，超时返回已得字节，不再 poll 后调用阻塞 read；
  - `VMIN>0/VTIME=0` 按 POSIX 无 VTIME 上界走阻塞凑 VMIN（契约已说明该分支例外）。
- 回归 `b4_vtime_race`（`suite.rs:2855`，`smoke-vseat.c:1777`）：`VMIN=0/VTIME=2`，父子约 400ms 同时读，host 在 READY 后 480ms 喂 1 字节 `'x'`；断言两读者返回之和 1、errno 0、父读耗时 0..=900ms、各自 `alarm(4)` 防挂死、退出码 0。当前 App 域真机 PASS。

### F8【minor】pre_exec 发布失败 — 已修复，真机通过

- 修复文件：`unix.rs:261-275`（`write_guest_pid`/`preexec_set_guest_pid(pid, partial)` 每次 `write_field` 失败即返回 `Err`）、`:527-536`（pre_exec 中 setsid 后调用发布，失败经 `io::Error::from_raw_os_error` 使 `Command::spawn` 失败）、`:559-576`（父进程 spawn 成功后**无条件**写回 `guest_pid` 与 `fg_pgid` 并读回校验两者等于子 pid，不一致 kill/reap 子进程并返回 raw errno）。
- 回归 `b4_preexec_publish`（`suite.rs:3073`）：`PartialPreExecPublish` 模式 pre_exec 只发布 `guest_pid`、父进程修复 `fg_pgid`，helper `publish-check` 等待 250ms 后断言 `pid==pgid==sid==TIOCGPGRP` 并输出 `ZD_VSEAT_B4_PUBLISH_OK=1`，suite 断言 snapshot 两者等于 guest pid；`LockedBeforeSpawn` 模式锁页使 pre_exec 发布失败，`spawn()` 返回 raw errno 16（EBUSY）且不启动 guest。当前 App 域真机 PASS。

### F9【minor】契约边界逐项补齐 — 已写入候选契约并标明未验证/不支持

- 修订文件 `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`（仍标候选、未冻结，注明经独立 review 修订；未改冻结 `docs/ZD-SV-CONTRACT.md`、`FEATURE-LEDGER`、旧 tag、旧 batch3 报告）：
  - `TCSETSF` 写 termios 与递增 `flush_seq` 为两次独立共享页写、非原子，存在 host 先见新 termios 后见冲刷请求的窗口（`zd_sv.c:3180-3201`；契约 §4.2/§4.4）。
  - `TIOCSCTTY` 忽略 `arg`，不实现跨会话抢占/force 语义（`zd_sv.c:3278-3296`；契约 §2/§4.1/§4.4）。
  - `readv(iovcnt=0)` 在 seat fd 返回自定义 `-EINVAL`（与 Linux `readv(0)=0` 不同），负数/`>1024` 同 `-EINVAL`（`zd_sv.c:2856`；契约 §4.1/§4.4）。
  - `/dev/tty`、`/dev/pts/0` 重开忽略 `O_NONBLOCK` 等标志，仅处理 `O_CLOEXEC`/`O_DIRECTORY`（`zd_sv.c:3147-3155`；契约 §2/§4.1/§4.4）。
  - `munmap` 失败被忽略：`zd_sv.c:2883`/`2907`（readv 暂存释放）、`:3053-3074`（pre_exec/remap 释放）为 best-effort，契约 §4.4 明确不构成资源/安全保证。
  - 坏页新增 `TIOCGSID`/`TIOCSCTTY`、`read`/`readv`/`write`/`writev`/open 检查已由 `b4_seat_lost_rw` 真机 PASS；并发 EOF ack 仍明确“未验证”；多 seat/多窗口、真实 Android resize 生产接线、完整 POSIX termios、zd_vt 接线/C→Rust/生产接入/T35 D/性能矩阵/16KB 与 x86_64 运行时仍为不支持或未做；不是安全沙箱、不隔离恶意 guest。

## 3. 测试、门禁、真机与变异证据（批次 4 最终记录）

### 3.1 host Rust（工作目录 `tools\zd-sv\vseat-host`）

| 命令 | 结果 |
|---|---|
| `cargo fmt --check` | rc=0 |
| `cargo test --locked --offline` | Windows 实跑 20 passed（ldisc 15 + seat 5；main 0；doc 0）；rc=0 |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | rc=0（Windows） |
| `cargo check --target aarch64-linux-android --locked --offline` | rc=0 |
| `cargo test --locked --offline --no-run --target aarch64-linux-android` + 设备运行 | Android arm64 真机 23 passed / 0 failed（15 ldisc + 5 seat + 3 unix）；rc=0 |

- Android arm64 host 单测日志：`%TEMP%\zd_vseat_t35a_b4_final_out\unix-host-tests-android-arm64.log`（SHA-256 `358a854711ab0ff4d04753128296c5f68597091387249e4e3dac56149e75eb00`）；测试二进制 `zd_vseat_host.unix_tests.arm64` SHA-256 `6c1e5c360cd42b25d747c255401ce16dc9f2099f22142feb50d8e62e089e7eeb`。

### 3.2 仓库门禁

- `bash tools/zd-sv/check-declarations.sh` → `ZD_SV_DECLARATIONS_OK files=35`，rc=0。
- Git Bash `bash -n tools/zd-sv/probe/run-probe.sh` → `BASH_SYNTAX_OK`，rc=0。
- `python tools/check-security-gates.py`（本机 Python 3.11.9；Git Bash 无 python3 命令时用 WindowsApps 解释器）→ Manifest 导出面、原生源码产物、Kotlin 宿主边界、密钥与 CI 只读权限全部通过，rc=0。
- `git diff --check 916a26b..HEAD` → rc=0（最终文档提交前复核代码提交 `04dfe54` 范围通过；最终文档提交后再复核一次，记录见交付回复）。

### 3.3 官方 App 域真机探针（最终绿）

- 设备：`AD3J023824001723`（PGT-AN10，arm64 Android）。
- 命令（Git Bash）：`export PATH="$HOME/.cargo/bin:$PATH"; export ANDROID_SERIAL=AD3J023824001723; bash tools/zd-sv/probe/run-probe.sh /c/Users/guoli/AppData/Local/Temp/zd_vseat_t35a_b4_final_out`
- 最终日志：`%TEMP%\zd_vseat_t35a_b4_official_probe_final.log`（mtime 2026-12-29 19:36:15，size 68944，SHA-256 `a4c9b7ae604eb88f5a0c8837966251808c660b373f0fe1487863eb21dabc020d`）；日志记录部署 `files/libzd_sv.so` SHA-256 `157293d1221f4588e1a1baecd140e1650a76008961be7753af6f8bb782f52405`（与本地产物一致，确认无并发/旧包污染），最终 `ZD_SV_APP_DOMAIN_PROBE_OK`、`PROBE_EXIT_RC=0`。
- 结果文件：`%TEMP%\zd_vseat_t35a_b4_final_out\app_result.txt`（mtime 2026-12-29 19:35:37，size 40602，SHA-256 `8d397286ff2849793c855f19dd105c0c4cef20b73d973e323c562dbb4a5239f2`）；`ZD_VSEAT_CASE` 共 **36 PASS / 0 FAIL**，`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`，`ZD_VSEAT_T35A_B4_OK`、`ZD_VSEAT_T35A_B1/B2/B3/B4_HARD_GATE_OK` 全在，原 28 固定门全通过，`ALL_EXIT_OK=1`、`PROBE_DONE=1`；所有 11 项 `ZD_VSEAT_B4_*_OK` 标记齐全，失败/断言失败标记 0 条。
- 最终产物 SHA-256（均位于 `%TEMP%\zd_vseat_t35a_b4_final_out\`；构建入口为官方 `run-probe.sh`，旧 evidence 目录未被覆盖，F1/单测证据另备份回填）：

| 产物 | SHA-256 |
|---|---|
| `arm64\libzd_sv.so` | `157293d1221f4588e1a1baecd140e1650a76008961be7753af6f8bb782f52405` |
| `x86_64\libzd_sv.so` | `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2` |
| `arm64\zd_vseat_host` | `61551e65da15775f5c66375f41b6054d164e4ae45261d75c39f44f7080ffb49b` |
| `arm64\zd_sv_vseat_test` | `9504fe3ff32502224426a281170548edba96026920b8eb7846a90769a96b2c29` |
| `arm64\libzd_bench.so` | `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213` |
| `x86_64\libzd_bench.so` | `f6d8078ec104ca31594f4424574dca2abfa15d697761f1cfa1287df42b8b4926` |
| `arm64\zd_sv_hotpath_test` | `270404bf4f8f034b7d1fab5006caebdbf49c8a5909adc5fdf39753a81c81e18f` |
| `x86_64\zd_sv_hotpath_test` | `5ff0e2ab3c171c6d2adf6ca4efdd12f62aa2da1542f81907997f46e83f839a9d` |
| `zdsv-probe.apk` | `33ad2c4e361cb5362b537b678dfa24c7df79ff2a0080b8b83643213be1193092` |
| `app_result.txt` | `8d397286ff2849793c855f19dd105c0c4cef20b73d973e323c562dbb4a5239f2` |

### 3.4 单文件变异红→仅恢复被改文件→绿

- 变异目标：F2 新回归 `b4_eof_ack_fault`，关闭 `vseat_seat_eof_pending()` 的 EOF 错误传播。**只修改单文件** `tools/zd-sv/zd_sv.c`（原始 SHA-256 `b7d7eba3f2827bfec162c777d9fdc6d86c03a806cd9286a2376ac38c06894aee`；修改前备份到 `%TEMP%\zd_vseat_t35a_b4_mutation_backup\zd_sv.c.orig`，未使用 `git checkout -- .`）：
  - `:2666` `if (rr != 0) return rr < 0 ? rr : -EIO;` → `if (rr != 0) return 0;`
  - `:2676` `if (rr != 0) return rr < 0 ? rr : -EIO;` → `if (rr != 0) return 0;`
  - 说明：`b4_eof_ack_fault` 的锁页注入点只让 `eof_ack` 写 CAS 失败（页 `seq` 保持偶数，read_field/状态读成功），因此红绿的有效触发点是 `:2676` ack 写失败分支；`:2666` 读失败分支同步改为旧行为以完整复现“EOF 错误被吞”的 review 缺陷。
- 红跑命令：`bash tools/zd-sv/probe/run-probe.sh /c/Users/guoli/AppData/Local/Temp/zd_vseat_t35a_b4_mutation_out`（独立输出目录，不覆盖 final_out）。
- 红跑读数：日志 `%TEMP%\zd_vseat_t35a_b4_mutation_probe3.log`（SHA-256 `ad97ec7d1c6f4e60cff1d1a5e94b1f494fa76eda74c446e000e3256b36a247f95a`；日志部署变异 `arm64\libzd_sv.so` SHA-256 `f492b27d81dc2ddb6e389aabd0bb5933368a978c5e91ab0b9562619914b50024`，`ALL_EXIT_OK=0`，`PROBE_EXIT_RC=1`，`缺少标记: ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`）；`%TEMP%\zd_vseat_t35a_b4_mutation_out\app_result.txt`（mtime 2026-12-29 19:27:47，size 41057，SHA-256 `033387148a1f1bce94dcd53d53279cad470e04002d79d726e2eedac62f3def49`）：
  - `ZD_VSEAT_CASE b4_eof_ack_fault=FAIL`，其余 35 项 PASS；
  - `ZD_VSEAT_ASSERT_FAIL b4_eof_ack_fault:returns_EBUSY`、`:bounded_ms`、`:exit0`；
  - `ZD_VSEAT_SUITE failed_cases=1 all_pass=0`；`ZD_VSEAT_T35A_BATCH1_FAIL=1`/`B2_FAIL=1`/`B3_FAIL=1`/`B4_FAIL=1`，各 `HARD_GATE_FAIL=1`；缺失 `ZD_VSEAT_T35A_B4_OK` 与 `ZD_VSEAT_B4_EOF_ACK_FAULT_OK`。
  - 变异构建产物：`arm64\libzd_sv.so` `f492b27d81dc2ddb6e389aabd0bb5933368a978c5e91ab0b9562619914b50024`；`arm64\zd_vseat_host` `61551e65…0ffb49b`（未变）；`arm64\zd_sv_vseat_test` `9504fe3f…96b2c29`（未变）；`zdsv-probe.apk` `69680134e293b6363d57bcdcf7a7dd71b46cc959a29d9de9f1567fd7417ede74`。
- 恢复：仅 `Copy-Item` 备份文件覆盖 `tools/zd-sv/zd_sv.c`，核对恢复后 SHA-256 `b7d7eba3f2827bfec162c777d9fdc6d86c03a806cd9286a2376ac38c06894aee`（与备份一致、`git diff --quiet -- tools/zd-sv/zd_sv.c` 通过、与 HEAD blob 一致），更新 mtime（touch）触发重建；`git status` 仅剩候选契约/报告文档修改，无其它源码改动。
- 绿跑：以恢复后的当前 HEAD 重跑官方 `run-probe.sh` 到全新重建的 `%TEMP%\zd_vseat_t35a_b4_final_out`，读数见 §3.3（36/36 PASS、部署 lib hash 回到 `157293d1…f52405`、rc=0、`ZD_SV_APP_DOMAIN_PROBE_OK`），红→恢复→绿闭环成立。

## 4. 契约变更与未验/非目标

- 候选契约 `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md` 修订要点：
  - 明确 F1 的真实 Acquire/Release 硬件屏障与第二次 Acquire 读取，并记录 ARM64 反汇编与 23/23 Unix 真机单测。
  - 明确 F2 三态 EOF 错误语义与 host `bump_eof_seq` 传播、F3 内部 fd 下限 2048／精确集合／`(dev,ino)` seat 身份、F4 fail-closed 覆盖读写与控制操作（仅独立非 seat 夹具 fd 例外）、F5 host 每次发信号前独立校验页内 `fg_pgid` 归属、F7 非阻塞 recv+ppoll 截止语义、F8 pre_exec 发布失败与父进程无条件修复/回收、F9 各项边界。
  - 测试计数按平台分开（Windows 20、Android arm64 23、源码 23）；更新最终 App 域 36/36 真机证据与单文件变异记录。
  - 仍保持“候选，未冻结”，未改冻结契约/FEATURE-LEDGER/旧 tag/旧 batch3 报告。
- 继续明确未验/不支持：多线程并发 EOF ack 竞争；多 seat/多窗口；真实 Android 屏幕尺寸到 seat resize 的生产接线；完整 POSIX termios 与内核 tty/ctty 栈；现代工具链矩阵、生产接入、Rust 化、x86_64 运行时、16KB 内核运行时、安全沙箱/恶意 guest 隔离；不宣称可替换 proot。
- 状态声明：本批**未冻结、未 Rust 化、未接生产、未 push、未合 main/proto、未建 tag**；须交蓝总管与作者之外的独立 reviewer 复审。
