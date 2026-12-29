DONE

# 虚席 T35 A batch4 独立 review 冻结阻断修复（F1–F9）及复核阻断二次修订报告

> 行号口径（本单基线卫生订正）：本报告 `file:line` 均按本批最终基线 `6d335f705fadac31870dda01cf4b311e997e3ece` 核对订正；后续 parity P0 在独立工作树修改源码后行号会顺延，不改变本报告所述 batch4 行为。
>
> 状态说明：首行 `DONE` 表示 F1–F9 修复与独立 reviewer 退回的两项阻断（F5 `Session::resize()` 归属校验、F7 `VMIN>0/VTIME>0` 首字节语义）的代码修复、回归用例、候选契约二次修订、arm64 Android App 域官方真机探针（37/37）、Android arm64 host 单元测试（23/23）、两项本轮新增单文件红→仅恢复单文件→绿变异和仓库门禁均已完成并本地追加提交。任务仍处**候选阶段，未冻结**，须交蓝总管与作者之外的独立 reviewer 复审；本批未 Rust 化、未接生产、未 push、未合 `main`/`proto/zd-sv`、未建 tag；不宣称已支持现代工具链、可替换 proot 或安全沙箱。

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
  - `ca0351c9b1cbaaaf5ad4de2c56e1f602f038cd27`（batch4 首轮最终 HEAD；被独立 reviewer 退回两项阻断，作为本轮追加基线）
  - `e5605f200ad7d869acfe24ab3198efa0b3241c1a` `fix(vseat): correct F5 resize ownership and F7 VMIN/VTIME first-byte semantics`（本轮追加：F5/F7 代码、回归、helper、marker、注释清理；仅本地提交）
  - 本报告与候选契约的本地文档提交；该提交之后 `git rev-parse HEAD` 为最终交付 HEAD（交付回复给出完整 SHA）。本轮未重置/改写任何历史提交。
- 修改文件（仅本批范围；未触碰 `proto/zd-sv`、旧 worktree/旧报告/旧证据、冻结 tag、`docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md`、jniLibs、`zd_proot`、生产 APK）：
  - `tools/zd-sv/zd_sv.c`
  - `tools/zd-sv/smoke-vseat.c`
  - `tools/zd-sv/vseat-host/src/unix.rs`
  - `tools/zd-sv/vseat-host/src/suite.rs`
  - `tools/zd-sv/vseat-host/src/seat.rs`（仅陈旧注释 `(>= 900)`→`(>= 2048)`，不改行为）
  - `tools/zd-sv/probe/run-probe.sh`
  - `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`
  - `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`（仍标候选、未冻结，注明经独立 review 修订及复核阻断二次修订）
  - `docs/ZD-VSEAT-T35A-BATCH4-20261229.md`（本报告）
- 命名：本批新增内容统一为 `zd_vseat`／`ZD_VSEAT_*`／`vseat-host`／`zd_vseat_host`，未使用旧名。
- 明确边界：本批未扩成 Rust 化、生产接入、多 seat/多窗口、完整 POSIX tty 或新功能；不宣称已支持现代工具链、可替换 proot 或安全沙箱。

## 2. F1–F9 逐项修复、状态、file:line、测试与红绿证据

### F1【blocker】host 共享页 seqlock ARM64 内存序 — 已修复并完成 ARM64 反汇编/真机单测验证（本轮未改 seqlock）

- 修复文件（当前行号）：`tools/zd-sv/vseat-host/src/unix.rs:168-189`（`read_field`）、`:191-218`（`write_field`）、`:220-239`（`read_state`）、`:243-249`（`bump_eof_seq`）。
- 行为：
  - `read_field`：首读 `seq.load(Ordering::Acquire)` → volatile 数据读 → `std::sync::atomic::fence(Ordering::Acquire)`（真实硬件屏障）→ 第二读 `seq.load(Ordering::Acquire)` → 比较；失败重试 1024 次返回 `-EIO`。不再使用仅 `compiler_fence` 的写法。
  - `write_field`：CAS `AcqRel` 持锁 → 奇数 `seq` 存（Relaxed）→ `fence(Release)` → volatile 数据写 → `fence(Release)` → 偶数 `seq.store(Release)` → `lock.store(0, Release)`。
  - guest C `tools/zd-sv/zd_sv.c:2397-2415`（`vseat_seat_read_state`）、`:2417-2444`（`vseat_seat_write_field`）、`:2601-2621`（`vseat_seat_read_field`）的 `__atomic_load_n(..., __ATOMIC_ACQUIRE)` → 拷贝 → `__atomic_thread_fence(__ATOMIC_ACQUIRE)` → 第二 Acquire load 配合同样使用真实硬件屏障；写路径对应 `__ATOMIC_RELEASE`。
- ARM64 反汇编证据（首轮带符号 release host 构建，证据保留在未覆盖的旧目录 `%TEMP%\zd_vseat_t35a_b4_final_out\`；本轮只改 F5/F7，未改 seqlock 逻辑，本轮 delta 未重新生成反汇编）：
  - 构建 env：`CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=1`，NDK `aarch64-linux-android35-clang.cmd`，`RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384'`，`cargo build --locked --release --offline --target aarch64-linux-android --target-dir %TEMP%\zd_vseat_t35a_b4_seqlock_target`。
  - `zd_vseat_host.debug.arm64`（SHA-256 `bb83632186fff193fa6c088025fe924451822d1fceb561aa1314ca9e19560c72`）、`seqlock-host-read_state.disasm.txt`（`1f3d904ba94ca1f110ba78bd51545d64c55041d1eb891b18b822b7c5213c275f`）、`seqlock-host-feed.disasm.txt`（`3a68c63915f15218c84b059caa78fb24896034f9f2cfed1dbaf947876e96209c`）。
  - `SharedSeat::read_state`：`5de9c ldar w9,[x0]`（首 seq Acquire）→ 数据读取 `5dea4..5e03c` → `5e040 dmb ishld`（Acquire fence）→ `5e044 ldar w0,[x0]`（第二 seq Acquire）；`5e048 cmp w9,w0` / `5e04c b.ne 0x5de90`（不同则重试）。
  - `Session::feed` 内联写路径：`61f98 str w11,[x8,#0x10]`（奇 seq 存）→ `61fa0 dmb ish` → 数据写 `61fa4..61fb8` → `61fbc dmb ish` → `61fc0 stlr w10,[x12]`（偶 seq Release）→ `61fc4 stlr wzr,[x13]`（锁释放）。
  - 首轮 guest 产物 `arm64\libzd_sv.so`（当时 SHA-256 `157293d1…f52405`）反汇编统计：`dmb ishld=6`、`dmb ish=10`、`ldar=14`、`ldaxr=1`、`stlr=14`、`stlxr=1`；本轮最终产物 SHA-256 `5cf08f2a…b71ac2` 见 §3.3。
- Unix 并发回归：`unix.rs:925` `seqlock_concurrent_writer_reader_never_torn`（20 万次交替写/读校验共享页不撕裂）与 `unix.rs:918` `bump_eof_seq_propagates_write_failure` 已在 Android arm64 真机实跑通过（23 passed / 0 failed，日志 `%TEMP%\zd_vseat_t35a_b4_r2_unix_device.log`，测试二进制 SHA-256 `fa4c39dca562a6cde13597c6caf62c1fb6d807b5aeafd847f2f5d1eb4b339e55`）。
  - 说明：首轮设备实跑暴露测试页初始 termios 的 `iflag != lflag` 导致首轮合法读取误报不一致（非 seqlock 撕裂）；已由 `04dfe54b…` 在启动写线程前把初始 termios 写为一致不变量，未弱化断言。Windows x86 20 tests 通过不作为 ARM64 内存序证据。

### F2【blocker】EOF/Seat 错误被吞 — 已修复，真机+RUST 单测+单文件变异（首轮记录保留）

- 修复文件：`tools/zd-sv/zd_sv.c:2662-2678`（`vseat_seat_eof_pending` 三态：1 已消费 EOF／0 无／负 errno；read_field 或 write_field 失败均返回 `rr < 0 ? rr : -EIO`）、`:2752-2839`（`vseat_read_core` 入口/canonical 循环/poll 前后全部遇负 errno 返回，不再当无 EOF）、`:2586-2599`（`vseat_send_fg_signal` 读状态/读 fg 失败 fail-closed）、`:2912-2934`（`vseat_handle_write` 顶部状态读取失败直接返回，不跳过 TOSTOP 检查）。
- host：`unix.rs:243-249` `bump_eof_seq` 保留 `?` 传播，`unix.rs:664-689` `feed()` 中 `bump_eof_seq()?` 向调用方传播；`resize()` 同样传播写 winsize/信号错误。
- 回归：
  - `b4_eof_ack_fault`（`suite.rs:2424`，helper `smoke-vseat.c:1425 mode_eof_ack_fault`）：host 先发布 `eof_seq=1`/`eof_ack=0`（seq 偶）再置页面 `lock=1`，guest 状态读/EOF 字段读可完成，只有 `eof_ack` 写 CAS 失败；要求 guest `read` 在 0..=1000ms 内返回 `-1/errno=16`（EBUSY）、退出码 0，禁止把失败当无 EOF 后挂起。当前 App 域真机 PASS。
  - `b4_host_eof_publish_fail`（`suite.rs:3210`）：host 锁页后 `feed(VEOF)` 返回 `Err(-16)`，不吞掉。当前 App 域真机 PASS。
  - Unix 单测 `bump_eof_seq_propagates_write_failure`（`unix.rs:918`）覆盖 `bump_eof_seq` 返回 `Err(-16)`；Android arm64 实跑 PASS。
- 首轮单文件红绿变异（记录保留，非本轮新读数）：只改 `zd_sv.c` 把 `vseat_seat_eof_pending()` 两个错误返回分支改为 `return 0`，旧 36 用例探针 `b4_eof_ack_fault=FAIL`（`returns_EBUSY`/`bounded_ms`/`exit0` 断言失败，`failed_cases=1 all_pass=0`，rc=1）；仅恢复 `zd_sv.c` 后旧 36/36 复绿；详见 §3.4。

### F3【blocker】误伤 fd≥900 普通 guest fd — 已修复，真机验证

- 修复文件：`tools/zd-sv/zd_sv.c:378`（`ZD_INTERNAL_FD_MIN=2048`）、`:959-968`（`is_internal_fd` 精确集合，不按数值阈值拒绝）、`:973-981`（`vseat_fd_is_seat` 以启动时记录 socket `(st_dev, st_ino)` 识别 seat 流，不按 `fd<900` 扫描）、`:3148-3157`（`vseat_open_seat_stream` 按记录的 seat 流 fd 重开）、fstat/ioctl trap 只在 `is_internal_fd(fd)` 时返回 `-EBADF`，其余透传。
- 注释清理（非行为变更）：`zd_sv.c:3033` 与 `vseat-host/src/seat.rs:10` 的陈旧 `(>=900)` 注释已改为 `(>=2048)`；保留 `seat.rs:327` 单测 `assert!(BOOTSTRAP_FD < 900)`（这是旧桥 fd 198 的约束，不涉及内部 fd 域阈值）。
- 真机发现与修正：旧基数 900 会与普通 guest fd 900 冲突（内部 rootfd/seat fd 占用 900），故把内部 fd 分配下限移至 2048；`b4_fd900_passthrough` helper 的 `orig==target` 时先 close 再 dup3 自伤已修正为保留原 fd；内部 fd 精确保护、close/dup/fcntl/close_range/getdents 过滤保持不变。
- 回归：`b4_fd900_passthrough`（`suite.rs:2513`，helper `smoke-vseat.c:1447`）在 configured 与 plain 两场景打开 fd 3/900/1000 的 pipe/socket/file，验证 `fstat` 类型、ioctl/FIONREAD 非 `-EBADF`、多 iovec `readv` 读到 `abcdef`；plain 场景 fork 子进程 `setsid` 透传成功；helper 输出 `ZD_VSEAT_B4_FD900_FAILS=0` 与全部 `ZD_VSEAT_OK:fd*` 标记。当前 App 域真机 PASS；`ZD_VSEAT_PROC_FD_SCAN numeric=4 has0=1 has1=1 has2=1 sees198=0 sees_ge900=0 list=0,1,2,4` 证明内部 fd 隐藏。
- 内部 fd 保护回归由固定门与旧 vseat 用例覆盖，均在当前 App 域探针通过，未弱化。

### F4【blocker】failed 态 read/write 与契约矛盾 — 选择 A：真 fail-closed

- 口径：配置 seat 且 `!active || failed` 时，seat 流上的 `read`/`readv`/`write`/`writev`、`fstat`/`stat`/`statx`/`readlink`、seat 模拟的 tty ioctl（含 `TCGETS`、`TIOCGSID`、`TIOCSCTTY`、`TIOCGPGRP`）及 `/dev/tty`、`/dev/pts/0` open 一律 `-EIO`；不回落原始 socket。通用 socket ioctl（`FIONBIO`/`FIOASYNC`/`FIOCLEX`/`FIONCLEX`/`FIONREAD`/`TIOCINQ` 等）按候选契约 §4.1 透传，保持现有行为不变；未改成全 `-EIO`。诊断 marker 走独立非 seat socketpair fd 199（`ZD_VSEAT_TEST_DIAG_FD`），其 dev/ino 与 seat 不同，`vseat_fd_is_seat` 不识别为 seat 流。
- 修复文件：`zd_sv.c:2846-2854`（`vseat_handle_read` failed 返回 `-EIO`）、`:2912-2921`（`vseat_handle_write` 同理）、`:3148-3157`（重开 fail-closed）、`:3159-3168`（ioctl 入口 fail-closed）、fstat/stat/statx/readlink trap 对应失败分支；`unix.rs:473-497`（`BadSeatPage` 写坏 magic 并建立独立诊断 socketpair）、`:517-556`（发布 `ZD_VSEAT_TEST_DIAG_FD=199` 并在 pre_exec dup2 到 199）。
- 回归：`b4_seat_lost_rw`（`suite.rs:2470`，helper `smoke-vseat.c:575 mode_seat_fault_check`）追加坏页 `read`/`readv`/`write`/`writev`/`TIOCGSID`/`TIOCSCTTY`/open 等 `-EIO` 检查并输出 `ZD_VSEAT_B4_SEAT_FAULT_OK=1`；当前 App 域真机 PASS（`lost_read_EIO`/`lost_readv_EIO`/`lost_write_EIO`/`lost_writev_EIO` 等全过）。
- 契约：候选契约 §2/§5/§6 明确 fail-closed 覆盖 read/write/readv/writev 与 seat 模拟的 tty ioctl，仅把独立非 seat 测试诊断 fd 列为夹具例外，不再保留“普通 socket 回落”含混表述；§5 明确通用 socket ioctl 仍按 §4.1 透传。

### F5【major】TIOCSPGRP / host 信号归属 — 已修复；本轮复核退回项已修正并补回归

- 修复文件：
  - guest C：`zd_sv.c:2497-2517`（`vseat_make_pid_stat_rel` 构造 `<pid>/stat` 相对路径，修复直接把目录路径 open 的错误）、`:2523-2584`（`vseat_pgid_session_status` 扫描宿主真实 `/proc` raw gate 判定 `0` 无组／`1` 属于当前 guest 会话／`2` 仅他会话或无法确认）、`:2586-2599`（`vseat_send_fg_signal` 发信号前校验归属）、`:3245-3267`（`TIOCSPGRP`：`pgid<=1`→`-EINVAL`；他会话→`-EPERM`；不存在→`-ESRCH`；通过后才写共享页 `fg_pgid`）、`:3212-3235`（`TIOCSWINSZ` 变更后信号校验错误透传）。
  - host Rust：`unix.rs:385-408`（`proc_has_session_pgrp` 解析 `/proc/<pid>/stat`）、`:413-428`（`spawn_test_canary` 为 fork 子进程 `setpgid(0,0)+pause`，不执行 `/system/bin/sleep` 避免 app 域 SELinux 风险；并注册 SIGWINCH handler `canary_on_winch_exit`，见 `:55-59`，收到泄漏 SIGWINCH 会 `_exit(42)`）、`:430-432`（`test_kill`）、`:654-662`（`check_guest_signal_target`：`pgid<=1`→`Err(-3/-ESRCH)`，非 guest 会话/无法确认→`Err(-1/-EPERM)`）、`:664-689`（`feed()` 每次发信号前 fresh 重读 `fg_pgid` 校验，失败不 `kill`）、`:701-719`（`resize()`：见下）。
- **复核阻断 2 修复（`unix.rs:701-719`）**：`Session::resize()` 在 winsize 确实变化时写新 winsize、fresh 读取 `fg_pgid` 后，在 `:712` **无条件**调用 `self.check_guest_signal_target(fresh)?`（不再只在 `fresh > 1` 时调用）；`fresh<=1` 返回 `Err(-3/-ESRCH)`，外来/无法确认返回 `Err(-1/-EPERM)`，校验失败不 `kill`；只有校验通过才 `kill(-fresh, SIGWINCH)`。winsize 未变化时不进入分支，不校验、不 kill（与原契约一致）。首轮报告中“resize 同样校验、0/-7 返回 Err(-3)”而无对应 resize 用例的不实描述已删除并改正。
- 回归 `b4_signals_ownership`（`suite.rs:2982`，helper `smoke-vseat.c:1844 mode_tiocspgrp_invalid`（dispatch `:2021-2022`）、`:1894 mode_tiocswinsz_invalid_fg`（dispatch `:2024-2025`））：
  - host canary 进程组→`feed` 返回 `Err(-1)` 且 canary 存活；
  - `resize()` 负例（本轮新增，均用不同 rows/cols 进入 winsize 变化分支）：任意大值 `2147480000` 调 `resize(45,121)` 期望 `Err(-1)`（`suite.rs:3016 resize_arbitrary_err`）；`0` 调 `resize(46,122)` 期望 `Err(-3)`（`:3023 resize_zero_err`）；`-7` 调 `resize(47,123)` 期望 `Err(-3)`（`:3027 resize_negative_err`）；每步均断言 canary 仍存活（SIGWINCH handler 使泄漏可直接观察）；
  - 恢复 guest fg 后 `feed(^C)` 正常且 guest 以 signal=2 退出；guest 合法自身 pgid→0，host pid/host pgid→`-EPERM` 或 `-ESRCH`，不存在组→`-ESRCH`；`TIOCSWINSZ` 遇到伪造 canary fg→`-EPERM` 且 canary 存活。当前 App 域真机 PASS；合法 job control 旧用例 `b2_job_control` 等保持 PASS。
- 本轮 F5 单文件变异红绿证据见 §3.4：把 `resize()` 校验临时改回仅 `fresh > 1` 时 `b4_signals_ownership=FAIL`（`resize_zero_err`、`resize_negative_err` 断言失败），仅恢复 `unix.rs` 后复绿。

### F6【major】契约证据状态与测试计数口径 — 已修订，全部补测真机 PASS（本轮 37 用例）

- 新增运行时用例（helper 在 `smoke-vseat.c`，suite 在 `suite.rs`，标记接入 `MainActivity.java` 与 `run-probe.sh` 硬门）当前 App 域 37 用例结果：
  - 非 seat 透传：`b4_fd900_passthrough`（`suite.rs:2513`，`smoke-vseat.c:1447`）PASS（含 fork `setsid`、fd 900/1000 fstat/ioctl/readv）。
  - `ECHONL`：`b4_echonl`（`suite.rs:2590`，`smoke-vseat.c:1585`）PASS；输入 `line\n` 按规范返回 5 字节 `line\n`，真机发现原 helper/suite 误期望 8 字节，已校正期望（非放宽实现）。
  - `NOFLSH`：`b4_noflsh`（`suite.rs:2632`，`smoke-vseat.c:1619`）PASS。
  - `SIGTTIN` 忽略/阻塞：`b4_sigttin_ignore_block`（`suite.rs:2672`，`smoke-vseat.c:1664 mode_sigttin_fail`，dispatch `:1997-2002`）PASS，返回 `-EIO` 不挂起。
  - `readv` 非法 iovcnt（0/-1/1025）、坏 iovec、部分 scatter、坏指针、4096 封顶：`b4_readv_edges`（`suite.rs:2734`，helper `smoke-vseat.c:1689/1716/1738/1755`）四子场景全 PASS。
  - 坏页 `read`/`readv`/`write`/`writev`/`TIOCGSID`/`TIOCSCTTY`/open 等：`b4_seat_lost_rw`（`suite.rs:2470`，`smoke-vseat.c:575`）PASS。
  - `VMIN/VTIME` 并发竞态：`b4_vtime_race`（`suite.rs:2870`，`smoke-vseat.c:1777`）PASS；其 errno/返回解析已改为逐行绑定 `PARENT_RET=`/`CHILD_RET=`，不再只查全局 `" ERRNO=0"`。
  - `VMIN>0/VTIME>0` 首字节语义：`b4_vtime_first_byte`（`suite.rs:2923`，helper `smoke-vseat.c:1821`）本轮新增并 PASS。
  - 信号归属（含 `resize` 0/-7/任意大值负例）：`b4_signals_ownership`（`suite.rs:2982`）PASS。
  - pre_exec 发布失败/父进程修复：`b4_preexec_publish`（`suite.rs:3156`，`smoke-vseat.c:1878 mode_publish_check`，dispatch `:2027-2029`）PASS。
  - host EOF 发布失败：`b4_host_eof_publish_fail`（`suite.rs:3210`）PASS。
- 契约 `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md` 已按真机证据把 §4.1–§5 的上述项更新为“已验（批次 4 App 域真机）”，并删除 VMIN/VTIME“四组合已验”的不实表述：明确 `VMIN>0/VTIME>0` 首字节前不受 VTIME 限制、首字节后才启动 VTIME；`VMIN=0/VTIME>0` 从调用开始计时；`VMIN>0/VTIME=0` 阻塞凑 VMIN；`VMIN=0/VTIME=0` 仅代码路径、未单列运行时用例。仍无证据的并发 EOF ack、多 seat、生产 resize 接线、完整 POSIX termios 保持“未验证/不支持”。
- 测试计数按平台分开：
  - 源码测试函数：`ldisc.rs` 15 + `seat.rs` 5 + `unix.rs` 3 = 23（`unix` 含既有 1 个 + 批次 4 新增 1 个 `bump_eof_seq_propagates_write_failure` 与 `seqlock_concurrent_writer_reader_never_torn`；本轮新增 canary 行为不加 Rust 测试函数）。
  - Windows 实跑：`cargo test --locked --offline` → 20 passed（15 ldisc + 5 seat；`unix.rs` 因 `#![cfg(unix)]` 不编译；`main` 0、doc 0）。
  - Android arm64 真机实跑：交叉编译 `cargo test --no-run --target aarch64-linux-android` 推送设备运行 → 23 passed / 0 failed（日志与测试二进制 SHA 见 §3.1）；不再以“20 tests”代表全平台。
  - App 域探针：总用例由 36 增至 **37**（第一批 11 + 第二批 11 + 第三批 3 + 批次 4 12），失败 0。

### F7【major】VMIN/VTIME 竞态 — 已修复；本轮复核退回的首字节语义已修正并补回归

- 修复文件：`zd_sv.c:2718-2750`（`vseat_recv_nonblock` 使用 `recvfrom(..., MSG_DONTWAIT)`；`vseat_wait_recv_until` 用 `ppoll` + `CLOCK_MONOTONIC` 绝对截止时间循环，EAGAIN 时按剩余时限重试）、`:2752-2838`（`vseat_read_core`）：
  - canonical 路径 poll 后用 nonblock recv；EAGAIN 继续检查 EOF/等待；
  - `VMIN=0/VTIME=0` nonblock 立即返回；
  - `VMIN=0/VTIME>0` 从调用开始按绝对截止等待，poll 可读被其他读者消费后继续按剩余时限等待，超时返回 0（或已得字节）；保留原语义；
  - **复核阻断 1 修复（`zd_sv.c:2816-2822`）**：`VMIN>0/VTIME>0` 首字节阶段改为无 VTIME 截止的阻塞等待 `gate6(__NR_read, fd, ...)`（仅响应信号/错误，保持入口 F2 EOF/seat 错误传播）；**收到首字节之后**才用 VTIME 截止按剩余时限凑后续 VMIN 分片（`:2823-2838`），超时返回已得字节。修复了首轮实现首字节也使用 VTIME 截止、超时直接 return 0 的 POSIX/Linux 语义错误；
  - `VMIN>0/VTIME=0` 仍按 POSIX 无 VTIME 上界走阻塞凑 VMIN；本轮未改该语义。
- 回归：
  - 新增 `b4_vtime_first_byte`（`suite.rs:2923`，helper `smoke-vseat.c:1821 mode_vtime_first_byte`，dispatch `:2019`）：设置非规范 `VMIN=2/VTIME=2`、关闭 ECHO，`alarm(4)` 防挂死；打印 `ZD_VSEAT_B4_VTIME_FIRST_READY=1` 后读 4 字节；suite 在 READY 后先等待 600ms（明显超过 VTIME=200ms），断言尚无 `RET` marker 且子进程仍未退出（不得出现 0 字节返回）；随后喂 1 字节 `x`，断言返回 1 字节、errno 0、byte==120、`after_feed_ms` 120..=900、helper 输出耗时 650..=2500ms、退出码 0；成功打印 `ZD_VSEAT_B4_VTIME_FIRST_BYTE_OK`。当前 App 域真机 PASS。
  - 保留 `b4_vtime_race`（`suite.rs:2870`）的 `VMIN=0/VTIME=2` 父子并发超时用例；解析已改为逐行绑定 parent/child 的 `RET/ERRNO/MS`，不再只查存在任意 `" ERRNO=0"`。当前 App 域真机 PASS。
  - `b2_vmin_vtime`（`M>0/T=0` 与基础非规范行为）保持 PASS；本轮 F7 变异红探针中它也保持 PASS，证明未破坏既有分支。
- 本轮 F7 单文件变异红绿证据见 §3.4：临时把首字节改回带 VTIME 截止并超时 `return 0`，`b4_vtime_first_byte=FAIL`（观测 `ret=0 err=0 byte=0 ms=200 after_feed_ms=0` 等），仅恢复 `zd_sv.c` 后 37/37 复绿。
- 契约与报告已补：`VMIN>0/VTIME>0` 首字节前不受 VTIME 限制、首字节后才开始 VTIME；仅写实际已验组合与用例，删除“四组合已验”不实表述（`VMIN=0/VTIME=0` 仅代码路径）。

### F8【minor】pre_exec 发布失败 — 已修复，真机通过

- 修复文件：`unix.rs:269-283`（`write_guest_pid`/`preexec_set_guest_pid(pid, partial)` 每次 `write_field` 失败即返回 `Err`）、`:531-558`（pre_exec 中 setsid 后调用发布，失败经 `io::Error::from_raw_os_error` 使 `Command::spawn` 失败）、`:560-583`（父进程 spawn 成功后**无条件**写回 `guest_pid` 与 `fg_pgid` 并读回校验两者等于子 pid，不一致 kill/reap 子进程并返回 raw errno）。
- 回归 `b4_preexec_publish`（`suite.rs:3156`）：`PartialPreExecPublish` 模式 pre_exec 只发布 `guest_pid`、父进程修复 `fg_pgid`，helper `publish-check` 等待 250ms 后断言 `pid==pgid==sid==TIOCGPGRP` 并输出 `ZD_VSEAT_B4_PUBLISH_OK=1`，suite 断言 snapshot 两者等于 guest pid；`LockedBeforeSpawn` 模式锁页使 pre_exec 发布失败，`spawn()` 返回 raw errno 16（EBUSY）且不启动 guest。当前 App 域真机 PASS。

### F9【minor】契约边界逐项补齐 — 已写入候选契约并标明未验证/不支持

- 修订文件 `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`（仍标候选、未冻结，注明经独立 review 修订及复核阻断二次修订；未改冻结 `docs/ZD-SV-CONTRACT.md`、`FEATURE-LEDGER`、旧 tag、旧 batch3 报告）：
  - `TCSETSF` 写 termios 与递增 `flush_seq` 为两次独立共享页写、非原子，存在 host 先见新 termios 后见冲刷请求的窗口（`zd_sv.c:3179-3200`，其中 TCSETSF 分支 `:3188-3198`；契约 §4.2/§4.4）。
  - `TIOCSCTTY` 忽略 `arg`，不实现跨会话抢占/force 语义（`zd_sv.c:3279-3297`；契约 §2/§4.1/§4.4）。
  - `readv(iovcnt=0)` 在 seat fd 返回自定义 `-EINVAL`（与 Linux `readv(0)=0` 不同），负数/`>1024` 同 `-EINVAL`（`zd_sv.c:2857`；契约 §4.1/§4.4）。
  - `/dev/tty`、`/dev/pts/0` 重开忽略 `O_NONBLOCK` 等标志，仅处理 `O_CLOEXEC`/`O_DIRECTORY`（`zd_sv.c:3148-3157`；契约 §2/§4.1/§4.4）。
  - `munmap` 失败被忽略：`zd_sv.c:2884`/`2907`（readv 暂存释放）、`:3058`/`:3070`（pre_exec/remap 释放）为 best-effort，契约 §4.4 明确不构成资源/安全保证。
  - 坏页新增 `TIOCGSID`/`TIOCSCTTY`、`read`/`readv`/`write`/`writev`/open 检查已由 `b4_seat_lost_rw` 真机 PASS；并发 EOF ack 仍明确“未验证”；多 seat/多窗口、真实 Android resize 生产接线、完整 POSIX termios、zd_vt 接线/C→Rust/生产接入/T35 D/性能矩阵/16KB 与 x86_64 运行时仍为不支持或未做；不是安全沙箱、不隔离恶意 guest。
  - 非阻断清理：候选契约 §5 已限定为“seat 模拟的 tty ioctl 一律 `-EIO`；通用 socket ioctl 按 §4.1 透传”，保持现有透传行为不变；`zd_sv.c:3033` 与 `seat.rs:10` 的 `(>=900)` 陈旧注释改为 `(>=2048)`。

## 3. 测试、门禁、真机与变异证据（批次 4 复核二次修订最终记录）

### 3.1 host Rust（工作目录 `tools\zd-sv\vseat-host`）

| 命令 | 结果（本轮收尾复跑） |
|---|---|
| `cargo fmt --check` | rc=0 |
| `cargo test --locked --offline` | Windows 实跑 20 passed（ldisc 15 + seat 5；main 0；doc 0）；rc=0 |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | rc=0（Windows） |
| `cargo check --target aarch64-linux-android --locked --offline` | rc=0（无 warning） |
| `cargo test --locked --offline --no-run --target aarch64-linux-android` + 设备运行 | Android arm64 真机 23 passed / 0 failed（15 ldisc + 5 seat + 3 unix）；rc=0 |

- Android arm64 host 单测日志：`%TEMP%\zd_vseat_t35a_b4_r2_unix_device.log`（SHA-256 `358a854711ab0ff4d04753128296c5f68597091387249e4e3dac56149e75eb00`）；测试二进制 `zd_vseat_host.unix_tests.arm64` SHA-256 `fa4c39dca562a6cde13597c6caf62c1fb6d807b5aeafd847f2f5d1eb4b339e55`。本轮在新增 canary SIGWINCH handler 后重新交叉编译并推设备实跑，23/23 通过。

### 3.2 仓库门禁

- `bash tools/zd-sv/check-declarations.sh` → `ZD_SV_DECLARATIONS_OK files=35`，rc=0。
- Git Bash `bash -n tools/zd-sv/probe/run-probe.sh` → 通过（rc=0）；`bash -n tools/zd-sv/probe/build-probe.sh` → 通过（rc=0）。
- `python tools/check-security-gates.py` → Manifest 导出面、原生产物来源、Kotlin 宿主边界、密钥与 CI 权限全部通过，rc=0（首次调用遇到 Windows 瞬时 `WinError 1450`，重跑同命令 rc=0；未改门禁脚本）。
- `git diff --check`（工作树）与 `git diff --check 916a26b4..HEAD`（代码提交 `e5605f20…` 后）均 rc=0；文档提交后最终复核见交付回复。
- 说明：本轮未改 `tools/check-security-gates.py`、`tools/zd-sv/check-declarations.sh` 或 `run-probe.sh` 既有硬门逻辑，仅新增 `ZD_VSEAT_B4_VTIME_FIRST_BYTE_OK` marker / 用例计数同步。

### 3.3 官方 App 域真机探针（最终绿，全新输出目录）

- 设备：`AD3J023824001723`（PGT-AN10，arm64 Android）。
- 命令（Git Bash，全新目录 `%TEMP%\zd_vseat_t35a_b4_r2_final_out`，未覆盖旧证据）：`export PATH="$HOME/.cargo/bin:$PATH"; export ANDROID_SERIAL=AD3J023824001723; bash tools/zd-sv/probe/run-probe.sh /c/Users/guoli/AppData/Local/Temp/zd_vseat_t35a_b4_r2_final_out`
- 运行前/后检查无其它 `run-probe.sh` 并发（同机另一任务曾并发触发同一设备/包，已等待其结束；最终日志部署 `files/libzd_sv.so` SHA-256 与本地最终产物一致）。
- 最终日志：`%TEMP%\zd_vseat_t35a_b4_r2_final.log`（SHA-256 `59b52154f511cf8cf488ea0d6e1ed3a374743df079025d49b4854d51417d804a`）；记录部署 `files/libzd_sv.so` `5cf08f2aa71a0f440449e85ba159d059980d66087df38276b7f10c9ecdb71ac2`（与本地一致）、`ZD_SV_APP_DOMAIN_PROBE_OK`、`PROBE_EXIT_RC=0`。
- 结果文件：`%TEMP%\zd_vseat_t35a_b4_r2_final_out\app_result.txt`（mtime 2026-12-29 21:56:54，size 40700，SHA-256 `48f7223f5c2e9c0a2fc72e5c0724ccea8c429a32cf203e9371efea08b2c7e7d4`）：`ZD_VSEAT_CASE` 共 **37 PASS / 0 FAIL**，`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`，`ZD_VSEAT_T35A_B4_OK`、`ZD_VSEAT_T35A_BATCH1_OK`/`ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`、`ZD_VSEAT_T35A_B2_HARD_GATE_OK`、`ZD_VSEAT_T35A_B3_HARD_GATE_OK`、`ZD_VSEAT_T35A_B4_HARD_GATE_OK` 全在，原 28 固定门全通过，`ALL_EXIT_OK=1`、`PROBE_DONE=1`；12 项 `ZD_VSEAT_B4_*_OK` 标记齐全（含本轮新增 `ZD_VSEAT_B4_VTIME_FIRST_BYTE_OK`），失败/断言失败标记 0 条。
- 最终产物 SHA-256（均位于 `%TEMP%\zd_vseat_t35a_b4_r2_final_out\`；旧 `final_out` 证据目录未被覆盖）：

| 产物 | SHA-256 |
|---|---|
| `arm64\libzd_sv.so` | `5cf08f2aa71a0f440449e85ba159d059980d66087df38276b7f10c9ecdb71ac2` |
| `x86_64\libzd_sv.so` | `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2` |
| `arm64\zd_vseat_host` | `2de18eb905379a332f9c563985115ecd7fe92e4846fb71e1032f2f426e2f5b8c` |
| `arm64\zd_sv_vseat_test` | `8c94aa199053c9fd8eecb447dff8cb35fd1b529fc7cdd9580680d158b56bd1fe` |
| `arm64\libzd_bench.so` | `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213` |
| `x86_64\libzd_bench.so` | `f6d8078ec104ca31594f4424574dca2abfa15d697761f1cfa1287df42b8b4926` |
| `arm64\zd_sv_hotpath_test` | `270404bf4f8f034b7d1fab5006caebdbf49c8a5909adc5fdf39753a81c81e18f` |
| `x86_64\zd_sv_hotpath_test` | `5ff0e2ab3c171c6d2adf6ca4efdd12f62aa2da1542f81907997f46e83f839a9d` |
| `zdsv-probe.apk` | `10783858891f323e8ac7dd77a813bec4e286525fad429566a0fb11541fc0139c` |
| `app_result.txt` | `48f7223f5c2e9c0a2fc72e5c0724ccea8c429a32cf203e9371efea08b2c7e7d4` |

### 3.4 单文件变异红→仅恢复被改文件→绿

#### 3.4.1 本轮 F5 变异（`unix.rs`，覆盖 resize 归属校验）

- 改动前：仅备份 `tools/zd-sv/vseat-host/src/unix.rs` 到 `%TEMP%\zd_vseat_t35a_b4_r2_fixed_backup`（固定恢复快照；未使用 `git checkout -- .` / `git reset --hard`）。
- 变异：仅改 `unix.rs` 的 `resize()` 变化分支为仅 `if fresh > 1 { self.check_guest_signal_target(fresh)?; kill(...); }`，即恢复复核退回的旧缺陷；变异 host SHA-256 `75f4baa1d75074b2f243ec1d30459281a841ad8b6f6bf4735bd3237192b8d1f1`。
- 红跑：官方 `run-probe.sh` 输出到全新 `%TEMP%\zd_vseat_t35a_b4_r2_mut_f5c_out`；日志 `%TEMP%\zd_vseat_t35a_b4_r2_mut_f5c.log`（SHA-256 `f97350ad064132cd7893aa030de5b80fd7f6c62384ab833597c20e6b831dadff`）；`app_result.txt`（size 41094，mtime 2026-12-29 21:23:48，SHA-256 `c6c32fc8d96786be3e4525144ec727f27c415a307f416b6082bc8a386d99237c`）：37 cases → 36 PASS / 1 FAIL，仅 `b4_signals_ownership=FAIL`，断言失败 `resize_zero_err`、`resize_negative_err`（任意大值仍走 `fresh>1` 校验故不失败），`b4_vtime_first_byte` PASS；`failed_cases=1 all_pass=0`、`ZD_VSEAT_T35A_B4_FAIL=1`、`ZD_VSEAT_T35A_B4_HARD_GATE_FAIL=1`、`ALL_EXIT_OK=0`、`PROBE_EXIT_RC=1`、缺少 `ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`；日志部署变异 host hash `75f4baa1…`。
- 恢复：仅 `Copy-Item` 从 fixed backup 覆盖 `tools/zd-sv/vseat-host/src/unix.rs`，核对恢复后 SHA-256 `98789b60f7e01d2ccd629921f6f1e91f15aef4c668ae9356214d90cc6e01b24c`（与备份一致），`touch` 强制重新编译。
- 中间绿跑：官方 `run-probe.sh` 输出到全新 `%TEMP%\zd_vseat_t35a_b4_r2_mid_green_out`；日志 `%TEMP%\zd_vseat_t35a_b4_r2_mid_green.log`（SHA-256 `d1270889b076af3f2034e08f76db9814309a349a298cbd9c83e030decefdcaa1`），`app_result.txt`（SHA-256 `1d459007e58952b0df4e84aea006ddd44eeaf865ea3ea65d7aba458642c10e3d`）：37/37 PASS、0 FAIL、ASSERT_FAIL=0，`failed_cases=0 all_pass=1`，B1/B2/B3/B4 hard gate OK，`ZD_VSEAT_B4_VTIME_FIRST_BYTE_OK` 在，`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`、`PROBE_EXIT_RC=0`。

#### 3.4.2 本轮 F7 变异（`zd_sv.c`，覆盖 VMIN>0/VTIME>0 首字节语义）

- 固定恢复快照：`%TEMP%\zd_vseat_t35a_b4_r2_fixed_backup` 中的 `tools__zd-sv__zd_sv.c`（SHA-256 `a934f6a3f802aaea568f267d3591efc005dfa08ff8ef978b834704fa190cc5be`）。
- 变异：仅改 `zd_sv.c` 的 `VMIN>0 && VTIME>0` 首字节块，临时改回 `vseat_wait_recv_until(now + vtime * 100)` 并在超时 `return 0`（复现复核退回的旧缺陷）；变异 `libzd_sv.so` SHA-256 `157293d1221f4588e1a1baecd140e1650a76008961be7753af6f8bb782f52405`（与此前旧实现产物一致）。
- 红跑：官方 `run-probe.sh` 输出到全新 `%TEMP%\zd_vseat_t35a_b4_r2_mut_f7_out`；日志 `%TEMP%\zd_vseat_t35a_b4_r2_mut_f7.log`（SHA-256 `c21fc9f5dd31ab19927746e8c75af145c8977a16d7d66364482bdc9f16174196`）；`app_result.txt`（size 41571，mtime 2026-12-29 21:43:00，SHA-256 `80fc495485baad78242ded7f8f3c4cc89ddc677a680831d43368d9f0af44b56e`）：37 cases → 36 PASS / 1 FAIL，仅 `b4_vtime_first_byte=FAIL`，观测 `ret=0 err=0 byte=0 ms=200 after_feed_ms=0`，断言失败项 `blocked_past_vtime_without_first_byte`、`ret1`、`byte_x`、`post_first_byte_vtime_bound`、`total_ms_bound`、`exit0`；`b2_vmin_vtime` PASS、`b4_signals_ownership` PASS；`failed_cases=1 all_pass=0`、`ZD_VSEAT_T35A_B4_FAIL=1`、`ZD_VSEAT_T35A_B4_HARD_GATE_FAIL=1`、`ALL_EXIT_OK=0`、`PROBE_EXIT_RC=1`。
- 恢复：仅 `Copy-Item` 从 fixed backup 覆盖 `tools/zd-sv/zd_sv.c`，核对恢复后 SHA-256 `a934f6a3f802aaea568f267d3591efc005dfa08ff8ef978b834704fa190cc5be`（与备份一致）；此时 `unix.rs` SHA-256 保持 `98789b60…01b24c`；`touch` 强制重新编译。
- 最终绿跑：官方 `run-probe.sh` 输出到全新 `%TEMP%\zd_vseat_t35a_b4_r2_final_out`（最终证据，§3.3）：`app_result.txt` SHA-256 `48f7223f5c2e9c0a2fc72e5c0724ccea8c429a32cf203e9371efea08b2c7e7d4`，37/37 PASS、0 FAIL、`PROBE_EXIT_RC=0`，日志确认 `ZD_SV_APP_DOMAIN_PROBE_OK`。红→仅恢复单文件→绿闭环成立。

#### 3.4.3 首轮 F2 变异记录（上一轮已记录，非本轮新读数）

- 仅改 `zd_sv.c:2666/:2676`（`if (rr != 0) return rr < 0 ? rr : -EIO;` → `return 0`），旧 36 用例探针仅 `b4_eof_ack_fault=FAIL`（`returns_EBUSY`/`bounded_ms`/`exit0`，`failed_cases=1 all_pass=0`，rc=1；旧 `app_result.txt` SHA-256 `033387148a1f1bce94dcd53d53279cad470e04002d79d726e2eedac62f3def49`，变异 `libzd_sv.so` SHA-256 `f492b27d81dc2ddb6e389aabd0bb5933368a978c5e91ab0b9562619914b50024`）；仅恢复 `zd_sv.c`（当时恢复 SHA-256 `b7d7eba3…6894aee`，为上一轮 HEAD 文件）并 touch 后旧 36/36 复绿。该历史证据保留在 `%TEMP%\zd_vseat_t35a_b4_mutation_out` 与旧 `%TEMP%\zd_vseat_t35a_b4_final_out`，未覆盖。

## 4. 契约变更与未验/非目标

- 候选契约 `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md` 修订要点（仍候选、未冻结）：
  - 明确 F1 的真实 Acquire/Release 硬件屏障与第二次 Acquire 读取，并保留 ARM64 反汇编与 23/23 Unix 真机单测；本轮未改 seqlock。
  - 明确 F2 三态 EOF 错误语义与 host `bump_eof_seq` 传播、F3 内部 fd 下限 2048／精确集合／`(dev,ino)` seat 身份、F4 fail-closed 覆盖读写与 seat 模拟的 tty ioctl（独立非 seat 夹具 fd 例外；通用 socket ioctl 按 §4.1 透传）、F5 host `feed()` 与 winsize 变化时 `resize()` 无条件校验页内 `fg_pgid` 归属（`pgid<=1`→`-ESRCH`，外来/无法确认→`-EPERM`，不 kill）、F7 非阻塞 recv+ppoll 截止语义与 `VMIN>0/VTIME>0` 首字节阻塞/首字节后才起 VTIME、F8 pre_exec 发布失败与父进程无条件修复/回收、F9 各项边界。
  - 删除 VMIN/VTIME“四组合已验”不实表述，明确 `VMIN>0/VTIME>0` 首字节前不受 VTIME 限制、首字节后启动 VTIME；`VMIN=0/VTIME>0` 从调用开始计时；`VMIN>0/VTIME=0` 阻塞凑 VMIN；`VMIN=0/VTIME=0` 仅代码路径未单列用例。
  - 测试计数按平台分开（Windows 20、Android arm64 23、源码 23、App 域 37）；更新最终 App 域 37/37 真机证据与 F5/F7 两条本轮新增单文件变异记录（另保留首轮 F2 记录）。
  - F5 `resize()` 契约行与报告行一致：winsize 变化时无条件校验 `fg_pgid`，`fresh<=1` 返回 `-ESRCH`、外来/无法确认返回 `-EPERM`，通过才 `kill(-fresh, SIGWINCH)`；`b4_signals_ownership` 新增 resize 0/-7/任意大值负例与 canary SIGWINCH handler。
  - 非阻断清理：§5 明确“seat 模拟的 tty ioctl 一律 `-EIO`；通用 socket ioctl 按 §4.1 透传”；`zd_sv.c:3033`/`seat.rs:10` 注释 `(>=900)`→`(>=2048)`；报告 F1 guest C seqlock 行号修正为当前 `zd_sv.c:2397-2415`/`:2417-2444`/`:2601-2621`。
  - 仍保持“候选，未冻结”，未改冻结契约/FEATURE-LEDGER/旧 tag/旧 batch3 报告。
- 继续明确未验/不支持：`VMIN=0/VTIME=0` 未单列运行时用例（仅代码路径）；多线程并发 EOF ack 竞争；多 seat/多窗口；真实 Android 屏幕尺寸到 seat resize 的生产接线；完整 POSIX termios 与内核 tty/ctty 栈；现代工具链矩阵、生产接入、Rust 化、x86_64 运行时、16KB 内核运行时、安全沙箱/恶意 guest 隔离；不宣称可替换 proot。本轮 delta 未重新生成 F1 带符号反汇编（seqlock 代码未改，沿用未覆盖旧证据），不把 Windows x86 并发/单测当作 ARM64 内存序证据。
- 状态声明：本批**未冻结、未 Rust 化、未接生产、未 push、未合 main/proto、未建 tag**；仅本地追加提交 `e5605f20…` 与文档提交；须交蓝总管复验后再交作者之外的独立 reviewer 复审 delta。