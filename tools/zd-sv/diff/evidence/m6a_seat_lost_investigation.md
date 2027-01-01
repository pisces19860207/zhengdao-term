M6a 真机 seat_lost / b4_seat_lost_rw 排查记录 v2（2027-01-01，收口单追加；全程只读分析+临时插桩，插桩已全部还原）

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
   **futex(240, op=0x24c0, val=6) trap → 派发（未知号）→ 进程在转发期间死亡（SIGSYS(31)）**。
4. **被 KILL 的 syscall 定案：raw syscall nr=240**——arm64 asm-generic 表中**未分配**的号；
   引擎 BPF 对非 trap-list 号的默认动作是放行（clone_jeq.jf→allow2，仅 arch 失配与
   vfork-clone 走 KILL/TRAP），放行后由外层（Android）seccomp 策略 KILL；
   x8=240 的 svc 从启动器镜像内（PC 低 16 位 0x4f40，不在引擎 gate 区间）发出，
   仅在「vseat 已配置 + seat 页 magic 被破坏」时出现；正常 seat 或未配置 vseat 时
   同一二进制流程完整走通（ppoll OK → rt_sigaction → main → execve → guest）。
5. 附带确认：引擎 dispatch 对未知号按设计不转发（返回 -ENOSYS）；
   phase5 LD_PRELOAD 链在同驱动上下文（run-as/seat_dbg）轨迹与 static 链一致。

## 剩余未知（为什么不能在本单定案到修复）
- x8=240 的 svc 的**发出者**未定位：该号不在引擎任何常量表（m5abi/exec_abi/vseat_abi）
  与 ZD_RS_EABI 桥表中，属非法/合成号；PC 低 16 位 0x4f40 的宿主符号因启动器为
  stripped 产物 + PIE 基址随机化无法静态对应；user build 无 strace/ptrace、无 tombstone、
  dmesg/audit 无 seccomp 记录，无法取用户态调用栈。
- 「为什么仅 vseat 配置+坏页才发出」的可复现机制（谁在何时写入该 svc 序列，
  是否与损坏页相关的某条初始化路径被外层策略拦截后的连锁）未闭环；
  不排除与外层策略对未知号的 KILL 动作共同作用的设备域差异。
- 修复方向（后续单/E4）：对引擎 BPF 增加「未知号 fail-closed」策略（把默认 ALLOW 改为
  TRAP 并由 dispatch 记录/拒绝，需评估对 guest 合法 syscall 直通面的影响），或定位
  240-svc 发出者后从源头修复。涉及 filter 语义变更，须按单边界另行验证，未在本单实施。

## 结论
- seat_lost / b4_seat_lost_rw 两例 FAIL 如实计入 PARTIAL；根因定位到
  「raw syscall 240（未分配号）被外层 seccomp KILL」，发出者未定案。
- 16 项缺失标记全部为两例级联聚合；M4.5 基线 28 项环境缺失不新增。
