M6a 真机 seat_lost / b4_seat_lost_rw 排查记录
- v2（原始排查记录，2027-01-01；含错误结论，下文逐条标注更正，历史证据保留）
- v3（收口更正与定案，2027-01-01；详见 `m6a2_rootcause_evidence.md` 与 `m6a2_ptrace_excerpt.txt`）

=====================================================================
【v3 更正声明（现行结论，取代 v2 中关于 240 / 外层 seccomp KILL / 外层策略的解释）】
=====================================================================
- syscall 240 = `__NR_rt_tgsigqueueinfo`（NDK r27.2
  `sysroot/usr/include/asm-generic/unistd.h:303`：238=migrate_pages、239=move_pages、
  240=rt_tgsigqueueinfo）。**不是**"arm64 未分配号/合成号"，**不是** futex，
  也不存在"引擎 BPF 放行后被外层 Android 策略 KILL"。
- 240 由进程自身 bionic libc `abort()` 的 `inline_raise(SIGABRT)` 发出
  （设备 `/system/lib64/libc.so` 反汇编 0x7df30–0x7df3c：`x1=tid, x2=6(SIGABRT),
  x3=&siginfo, x8=0xf0; svc #0`），已被真机 ptrace 抓到（a0=pid,a1=tid,a2=6,a3=&info）。
- 引擎 filter 对 240 的裁决是 **ALLOW**（BPF dump 解码仿真 + 独立 helper 实测：同一 BPF 下发
  `rt_tgsigqueueinfo(SIGABRT)` 死于 SIGABRT 134，而非 SIGSYS）；run-as 上下文只有 1 个 filter
  （引擎 filter），app 上下文 `host_filters=1 / guest_filters=2` 时同一链相同。
- 真正死亡路径（已用自写 ptrace tracer 抓全）：坏 seat 页使启动器（M6a Rust std 版）
  在 main 之前 `sanitize_standard_fds()` 的 `poll(0,1,2)`（落 `ppoll(73)`）被 vseat
  fail-closed 返回 `-EIO` → Rust std 对非 `EINTR/EINVAL/EAGAIN/ENOMEM` 的 poll 错误
  `libc::abort()` → bionic abort 发 SIGABRT（240）→ SIGABRT 进入 Android linker 安装的
  `debuggerd_signal_handler`（其 sa_mask 屏蔽除 SIGKILL/SIGSTOP 外全部信号，含 SIGSYS）→
  该 handler 第一跳 `rt_sigaction(134)` 被引擎 filter trap（134 在 TRAPPED 表）→ 内核
  `force_sig_info(SIGSYS)` 在 SIGSYS 被屏蔽时把引擎 SIGSYS 处置重置为 `SIG_DFL` 并解除阻塞
  → 进程以 SIGSYS(31) 默认动作被杀，引擎 SIGSYS handler 无机会运行，guest 从未 exec。
- 修复：M6a 启动器 `rust/zd_sv_launch/src/main.rs` 改为 `#![no_std]` + 直接导出 bionic
  `main`（不再有 Rust std 启动期 poll/abort 链）；不改引擎 filter/vseat fail-closed 语义/
  C oracle/测试断言。static 全量真机复验 **vseat 51/51 PASS**（含两例），141 硬门缺失=基线 28。
- 完整取证、最小复现与读数见 `m6a2_rootcause_evidence.md`。

=====================================================================
v2 原文（历史记录；错误处已用【更正】就地标注）
=====================================================================
## 现象（与 v1 相同）
- static 全量探针（probe-run-static2，APP_ENGINE_MODE=embedded-static）：vseat 49/51，
  仅 seat_lost / b4_seat_lost_rw FAIL（guest 零转录、wait 状态 signal=31）；
  16 项新增缺失标记全部为这两例的批次聚合标记。
- phase5 原版全量探针（原脚本+原源码，当前设备态，app 上下文）51/51 PASS——设备/rootfs 无恙。

## v2 定位进展（新证据）
1. 日志通道修正：bad-seat 模式下 fd 0/1/2 为 EIO 的虚席流，fd2 日志被吞；
   改写 ZD_VSEAT_TEST_DIAG_FD（套件/seat_dbg 均有设置）后拿到完整轨迹；
   diag fd 在构造器早期（filter 安装前）缓存，handler 内直接使用。
2. 构造器逐点日志（C0→C1→VI0→VM0→VI9→C2→C4）：坏 seat 页路径（VM0=try_map_fd 失败）
   完整走完，filter 安装成功（C4），构造器本身无异常。
3. **完整死亡前 syscall 轨迹**（suite 上下文与 seat_dbg 上下文完全一致）：
   mprotect(226)×4（引擎放行，真实内核执行成功）→ ppoll(73) trap → 派发返回 -EIO
   （seat_shared_readable 读到 magic='X' 的损坏页）→ SIGR → rt_sigprocmask(135) 转发成功
   → SIGR → getpid(172)/gettid(178)/getuid(174) 依次成功 →
   【更正】原文："**futex(240, op=0x24c0, val=6) trap → 派发（未知号）→ 进程在转发期间死亡（SIGSYS(31)）**"。
   实为：240 为 `rt_tgsigqueueinfo(tid=0x.., sig=6[SIGABRT], &siginfo)`，由 bionic abort 发出；
   引擎 filter 对其 ALLOW（无 trap、无派发）；随后 SIGABRT 进入 linker debuggerd handler，
   正是该 handler 的 rt_sigaction(134) 被 trap 引发 SIGSYS 处置被内核重置。
4. 【更正】原文："被 KILL 的 syscall 定案：raw syscall nr=240——arm64 asm-generic 表中**未分配**的号；
   引擎 BPF 对非 trap-list 号的默认动作是放行（clone_jeq.jf→allow2，仅 arch 失配与
   vfork-clone 走 KILL/TRAP），放行后由外层（Android）seccomp 策略 KILL；"
   更正：240 是已分配号 `__NR_rt_tgsigqueueinfo`；引擎 BPF 确实放行 240（已用 BPF dump 解码仿真
   与独立 helper 验证），内核也无任何外层 seccomp 在此时 KILL；死亡是内核
   force_sig_info(SIGSYS) 重置默认处置后的 SIGSYS 默认动作，非 seccomp KILL。
   【更正】原文："x8=240 的 svc 从启动器镜像内（PC 低 16 位 0x4f40，不在引擎 gate 区间）发出，
   仅在「vseat 已配置 + seat 页 magic 被破坏」时出现；正常 seat 或未配置 vseat 时
   同一二进制流程完整走通（ppoll OK → rt_sigaction → main → execve → guest）。"
   更正：发出点在 bionic libc `abort()` 内联 `inline_raise`（不是"启动器镜像内 0x4f40"）；
   它只在坏 seat 页触发是因为 Rust std 的启动期 ppoll 仅在坏页时返回 -EIO 进而 abort（链见 v3）。
5. 附带确认：引擎 dispatch 对未知号按设计不转发（返回 -ENOSYS）；
   phase5 LD_PRELOAD 链在同驱动上下文（run-as/seat_dbg）轨迹一致。
   （更正：phase5 链的启动器是 C 版 `zd_sv_launch.c`（无 Rust std，启动期不做 poll），
   因此同样坏页下 51/51；"轨迹一致"仅指 vseat 驱动/rootfs 条件一致。）

## 剩余未知（v2 当时未能定案说明）
- 【已定案，见 v3】x8=240 的发出者 = bionic abort() `inline_raise(SIGABRT)`；死亡者 =
  linker `debuggerd_signal_handler` 的 trapped rt_sigaction(134) + 内核 force_sig_info(SIGSYS)
  重置 SIGSYS 处置；根因 = M6a Rust std 启动器在 main 前对虚席流 poll（坏页 -EIO）→ abort。
- 【不再适用】原文"对引擎 BPF 增加未知号 fail-closed（默认 ALLOW 改 TRAP）"方向已废弃：
  240 不需要被 trap，问题不在 filter 白名单；实际修复为启动器 no_std 化（消除启动期 poll/abort）。

## 结论（v2 当时）
- 【已作废，见 v3】seat_lost / b4_seat_lost_rw 两例 FAIL 根因已定案并修复：启动器改为 no_std
  后 static 全量真机 51/51 PASS、141 硬门缺失=已知基线 28、无新增缺失。
