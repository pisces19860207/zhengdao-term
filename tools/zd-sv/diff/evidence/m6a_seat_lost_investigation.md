M6a 真机 seat_lost / b4_seat_lost_rw 排查记录（2027-01-01，全程只读分析+临时插桩，插桩已全部还原）

## 现象
- static 全量探针（probe-run-static2，app 上下文，APP_ENGINE_MODE=embedded-static）：
  vseat 套件 49/51 PASS，仅 seat_lost、b4_seat_lost_rw FAIL；
  两个用例转录块为空（guest 零输出），exit0 断言失败；
  其余 16 项新增缺失标记全部为这两例的批次聚合标记。
- M5 两臂（m5_pure/m5_oracle）与 phase5 原版复检（2027-01-01 15:32，原脚本+原源码，
  当前设备态）均为 51/51 PASS——设备与 rootfs 本身无恙。

## 定位过程与关键证据
1. 排除法：run-as 直调套件（无 app 上下文）复现两例失败；pm clear 后全新部署复现失败；
   phase5 二进制（git 703266f 逐字节提取的 launcher/lib/host）在 run-as 直调下同样失败；
   phase5 原版全量探针（app 上下文，原版部署）通过 → 失败与「静态内嵌链」无必然关系，
   与「驱动上下文 + 部署形态」组合相关。
2. 引擎插桩（临时改 BPF 默认 KILL_PROCESS→TRAP + handler/dispatch fd2 日志，
   已还原）抓到死亡轨迹（static 链与 phase5 LD_PRELOAD 链完全一致）：
   TRAP=73(ppoll, 套件 sanitize_standard_fds) → 引擎 ppoll 派发返回 -EIO
   （seat_shared_readable 读到 magic='X' 的损坏页）→ rt_sigprocmask(135) 转发成功
   → 下一个 syscall 未进入引擎 handler 即死亡：wait 状态 signal=31（SIGSYS）。
   即：死亡 syscall 被 seccomp 直接 KILL_PROCESS（引擎 filter 默认动作），handler 无机会运行。
3. 触发条件收敛：仅当 vseat 已配置（ZD_VSEAT_FD=198）且 seat 页 magic 被破坏
   （BadSeatPage 故障注入）时出现；手工等价场景（无 ZD_VSEAT_FD 或 seat 页有效）均能跑通。
4. 附带发现并已修复的真实缺陷：zd_sv_launch/build.rs 未声明
   cargo:rerun-if-changed=<libzd_sv.a>，引擎静态库更新后 cargo 不重链启动器，
   静默内嵌旧引擎（排查期间产物 SHA 恒定暴露）。已补 rerun-if-changed 并全量重编。

## 结论与边界
- 死亡点位于 launcher main 之前的 bionic/std init（M0 标记未出现），
  具体被 KILL 的 syscall 号未能取到（user build 无 strace/ptrace、无 tombstone、
  dmesg/audit 无 seccomp 记录），根因未在 M6a 范围内定案。
- 判定：seat_lost/b4_seat_lost_rw 两例 FAIL 如实计入 PARTIAL；
  16 项缺失标记全部为其级联批次聚合标记，无其他新增缺失；
  M5 基线 28 项既有环境缺失项不新增。
- 后续建议：E4 另开预注册时一并定案（对照 LD_PRELOAD 臂在 app 上下文的
  幸存路径差分定位被 KILL 的 syscall）。
