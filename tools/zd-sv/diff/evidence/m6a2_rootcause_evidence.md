# M6a 收口 · seat_lost / b4_seat_lost_rw 根因取证与修复（v3，2027-01-01）

本文件记录对 v2 错误结论的更正、完整因果链取证（真机 ptrace/反汇编/BPF 仿真/最小复现）与修复。
历史证据保留在 `m6a_seat_lost_investigation.md`（原文保留并逐条标注更正）。

## 0. 更正：syscall 240 不是"未分配号/合成号/futex"

- NDK r27.2（`sysroot/usr/include/asm-generic/unistd.h`）与 arm64 内核一致：
  `#define __NR_rt_tgsigqueueinfo 240`（238=migrate_pages，239=move_pages，240=rt_tgsigqueueinfo）。
- 真机 ptrace 抓到该调用：`SYSCALL pid=1733 nr=240 a0=0x6c5 a1=0x6c5 a2=0x6 a3=0x7fd8c05cb0`
  = `rt_tgsigqueueinfo(tgid=pid, tid=pid, sig=6 [SIGABRT], &siginfo)`，发出点 PC 位于 bionic
  libc `abort()` 内联的 `inline_raise(SIGABRT)`（设备 `/system/lib64/libc.so` 反汇编偏移
  0x7df30–0x7df3c：`mov w2,#6; mov x0,x8; mov w8,#0xf0; svc #0`）。
- v2 中"futex(240, op=0x24c0, val=6)"“arm64 未分配号/非法合成号”“引擎常量表不含”等表述均为误判，已更正。

## 1. 完整因果链（已取证，按发生顺序）

1. **触发**：`seat_lost` / `b4_seat_lost_rw` 用坏 seat 页（magic 'X'）启动：宿主播入坏页后
   `spawn_inner` 以 `DBG_MODE=bad` 启动静态内嵌启动器 `libzd_sv_launch.so`（M6a Rust std 版）。
2. **启动器构造器正常**：`zdsv_init`（`.init_array`）完成 C0→C4；`vseat::init()` 因坏页
   `try_map_fd` 失败（VM0）→ `configured=true, failed=true, active=false`；
   `filter::install_filter()` 成功（C4）。
3. **Rust std 启动期 poll**：Rust std 运行时在 `main` 之前执行 `sanitize_standard_fds()`：
   对 fd 0/1/2 各填 `pollfd{events=0}` 调 `libc::poll`（bionic 在 arm64 落 `ppoll(73)`）。
   此时 fd 0/1/2 是 vseat 虚席流；引擎 filter 把 `ppoll(73)`（TRAPPED 表）trap 进
   `handle_syscall` → `vseat::handle_ppoll_syscall`：`have_seat=true` 且
   `!vseat_active() || vseat_failed()` → 按既有 fail-closed 语义返回 `-EIO`。
   正常 seat 页时同一调用返回 0（v2 日志 C4→T0049 R049=0000→T0086→MAIN 基线）。
4. **Rust std 对 poll 错误 abort**：std 源码 `library/std/src/sys/pal/unix/mod.rs`
   `sanitize_standard_fds()`：
   ```rust
   while libc::poll(...) == -1 {
       match errno() {
           libc::EINTR => continue,
           libc::EINVAL | libc::EAGAIN | libc::ENOMEM => break 'poll,
           _ => libc::abort(),   // EIO 落入此分支
       }
   }
   ```
   于是 `libc::abort()`（bionic `abort()`，反汇编见上）：
   `sigprocmask64(SIG_UNBLOCK, SIGABRT)` → `rt_sigprocmask(135)`（trap 成功）→
   `getpid(172)/gettid(178)/getuid(174)` → `rt_tgsigqueueinfo(240, tid, SIGABRT, &info)`。
5. **240 被引擎 filter 放行**：BPF dump（`.tmp-build/diag_run*.txt` 的 F 行，100/105 条指令）
   解码仿真：`nr=240 → ALLOW`（仅 gate 地址区间、TRAPPED 表、`clone|VFORK` 特殊处理，其余 ALLOW；
   arch 不匹配才 KILL）。对照实验：把同一份 BPF 装进独立 helper 后直接发 240+SIGABRT，
   进程死于 SIGABRT(134/128+6) 而不是 SIGSYS —— 证明 240 未被任何 seccomp 拦截/KILL。
6. **SIGABRT 进入 Android linker 致命信号处理**：bionic 动态链接器在进程启动时对所有致命信号
   （含 SIGABRT/SIGSEGV/SIGBUS/SIGSYS）安装了 `debuggerd_signal_handler`
   （`/apex/com.android.runtime/bin/linker64` 偏移 0x112a64；flags=0x18000804，
   sa_mask=`0xfffffffffffbfeff` = 除 SIGKILL/SIGSTOP 外全部屏蔽，含 SIGSYS）。查询
   `/proc/<pid>/status`：SIGABRT 处置为该 handler（非 SIG_DFL），所以在 launcher 里
   abort 的 SIGABRT 不会直接以默认动作杀掉，而是进入该 handler。
7. **handler 第一条 syscall 被引擎 filter trap**：`debuggerd_signal_handler` 入口先做
   `__dl_sigaction64(sig=6, NULL, &old)`（linker 内联 `mov x8,#134; svc #0`，
   偏移 0x5c3c4）。`rt_sigaction(134)` 在引擎 TRAPPED 表内 → 内核按 `SECCOMP_RET_TRAP`
   生成 SIGSYS（si_code=1, si_syscall=134）。
8. **内核重置 SIGSYS 处置 → SIGSYS(31) 默认动作死亡**：此时 `debuggerd_signal_handler`
   的 sa_mask 正把 SIGSYS 屏蔽。内核 `force_sig_info(SIGSYS)` →
   `force_sig_info_to_task()`（kernel/signal.c）：
   ```c
   if (blocked || ignored || (handler != HANDLER_CURRENT)) {
       action->sa.sa_handler = SIG_DFL;      /* SIGSYS 被屏蔽 → 重置引擎 SIGSYS 处置 */
       if (blocked)
           sigdelset(&t->blocked, sig);      /* 同时解除屏蔽 */
   }
   send_signal_locked(sig, info, t, PIDTYPE_PID);
   ```
   内核把引擎的 `sigsys_handler` 处置改回 SIG_DFL 并解除阻塞后投递 → 以默认动作
   `SIGSYS(31)` 杀死进程；引擎 SIGSYS handler 根本没有机会运行。guest 尚未 exec，零转录。
   真机 ptrace 实证（`m6a2_ptrace_excerpt.txt`）：
   - `SIGNAL sig=31 code=1 syscall=73/139/135/139`：前四次 trap 正常投递给引擎 handler；
   - `SYSCALL nr=240 a0=pid a1=tid a2=6 a3=&info`（bionic abort 发 SIGABRT）；
   - `SIGABRT 投递时` `SigBlk=0000000080000000 SigCgt=0000124c400084f8`（SIGSYS bit30=1，处置=引擎 handler）；
   - `SIGNAL sig=6 code=-1 si_pid=pid`（SI_QUEUE=SIGABRT 进入 linker debuggerd handler）；
   - `SYSCALL nr=134 a0=6 a1=0`（handler 查询 sigaction，PC 在 linker64）；
   - 该时刻：`SigBlk=ffffffffbffbfeff`（debuggerd mask 屏蔽全部除 KILL/STOP）、
     `SigCgt=0000124c000084f8`（bit30 被清 → SIGSYS 处置已变为 SIG_DFL）；
   - `SIGNAL sig=31 code=1 syscall=134` → `EV KILLED sig=31`。
9. **最小复现**：独立动态 bionic helper 仅装 4 条 BPF（只 trap 134）并自装 SIGSYS handler，
   然后发 `rt_tgsigqueueinfo(SIGABRT)`：源码同样死于 SIGSYS(159) 且 SIGSYS handler 从未进入
   （`minprobe`）；若只装同一 BPF 不装 SIGABRT 链则 240 本身完全正常。说明死亡与 240 无关，
   与"引擎 filter trap 134 + linker debuggerd handler 屏蔽 SIGSYS"有关。

结论：**"谁发出 240 / 哪层 filter 杀"** —— 240 由 bionic libc `abort()` 的 `inline_raise(SIGABRT)`
发出，引擎 filter 对 240 放行（不存在外层 Android seccomp 参与；run-as 上下文仅 1 个引擎 filter，
app 上下文 2 个 filter 时同一链仍成立）；真正触发死亡的是引擎 filter 自己的 TRAPPED 表 trap 了
linker `debuggerd_signal_handler` 的 `rt_sigaction(134)`，再叠加内核 `force_sig_info(SIGSYS)`
在 SIGSYS 被屏蔽时重置处置的语义。根因是 M6a 引入的 Rust std 启动器在 `main` 之前对 vseat 虚席流
做 `poll()` 并在坏 seat 页（-EIO）时 `abort()`，与 filter/240 编号无关。

## 2. 修复（最小、不改 filter/vseat/测试）

- 文件：`rust/zd_sv_launch/src/main.rs`（仅此源码文件 + 重新构建的产物与 PROVENANCE）。
- 做法：Android 目标启动器改为 `#![no_std]` + `#![no_main]`，直接导出 bionic crt 入口
  `main(argc,argv)`（crtbegin_dynamic.o `_start`→`__libc_init`→`main`），实现与 C 启动器逐字节
  契约（usage/2、`execv(argv[1],&argv[1])`、失败 `perror`+127），提供 `rust_eh_personality`
  空桩与 `panic_handler`（`_exit(127)`）。不再链接/运行 Rust std，不再有
  `sanitize_standard_fds()` 的 poll 与 abort 链；启动器只保留静态内嵌引擎构造器。
- 不变量：引擎 `filter.rs`/`dispatch.rs`/`signal.rs`/`vseat.rs` 未改；vseat 坏 seat 下
  `handle_ppoll_syscall` 的 `-EIO` fail-closed 语义未改；C oracle 未改；测试断言未改；
  `ENGINE_LEGACY=0` 默认、`libzd_sv.so`（QA 保持 M5 `53681f13…9313`）未改。
- 产物：`libzd_sv_launch.so` 462,640 B / `8cac1672…4a48` → **196,648 B /
  `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`**
  （`ZD_ENGINE_IMPL=rust-m5` 计数 1、无 `_oracle_c`、4×LOAD `p_align=0x4000`）。
- 真机直测（`seat_dbg`，run-as）：`bad` 模式 `seat-fault-check` 从"零转录死亡"变为完整
  `ZD_VSEAT_SEAT_LOST_FAILS=0 / ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK /
  ZD_VSEAT_B4_SEAT_FAULT_OK=1`，exit 0；`usage` rc=2、exec 失败 rc=127 与 C 版一致。

## 3. 复验读数（static 全量，app 上下文，AD3J023824001723）

- `ZD_VSEAT_CASE` **51/51 PASS**（含 `seat_lost=PASS`、`b4_seat_lost_rw=PASS`），0 FAIL；
  7/7 `ZD_VSEAT_T35A_*_HARD_GATE_OK`；`ZD_VSEAT_HOST_EXIT=0`；
  `ZD_VSEAT_BASIC/SEAT_LOST/CLOSE_RANGE/SEAT_FD_HIDDEN _FAILS=0`；`PROBE_DONE=1`。
- `PATH_OK 114`、`PATHFUZZ 950(503,142,211)`、`POLICY 98`、`EXEC_OK 44(malformed 19)` 不回归。
- 141 固定硬门缺失集合 = M4.5 基线 28 项（node24/node26/VPATH + `ALL_EXIT_OK=1`），新增缺失 0。
- 标识：`APP_ENGINE_MODE=embedded-static`、`ZD_ENGINE_IMPL=rust-m5`、
  `ZD_LIBZD_SV_SO_PRESENT=0`、`ZD_ORACLE_C_SYMBOLS=0`、`STATIC_NO_PRELOAD_SO_OK`、
  无 LD_PRELOAD；app 上下文 `host_filters=1 / guest_filters=2`。
- 证据：`m6a2_static_app_result.txt`、`m6a2_static_run_probe.txt`、
  `m6a2_build_identification.txt`、`m6a2_jnilibs_sha256.txt`、`m6a2_ptrace_excerpt.txt`。
