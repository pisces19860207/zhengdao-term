DONE

# 证道·虚席 T35 A 第三批 · 冻结前边界收口与扩展契约候选（2026-12-29）

状态：已完成（仅本地提交；未冻结、未 Rust 化、未接生产、未 push、未合 main、未建 tag）。

- 工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-t35a-batch3`
- 分支：`feat/zd-vseat-t35a-batch3-20261229`
- 基线：`b0a5b921ac9cde09f8a846b02950fe3fea8d22f9`（已核对开工时工作树干净）
- 提交链：`b0a5b921ac9cde09f8a846b02950fe3fea8d22f9` → `d9b783c4427a125ccc1c58f3ea919ed7ad46cadd`（任务 A 代码/测试 + 候选契约）→ 本报告所在 docs 提交（候选契约措辞校正与本报告同提交；本提交 hash 以 `git log` 为准）
- 冻结边界：`proto/zd-sv` 与 `accept/20261228/zd-sv-contract` 均仍指向 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`；未修改 `docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md`、第一/第二批报告与旧证据、`jniLibs`、`zd_proot`、生产 APK/版本、旧工作树与主仓用户 WIP。

## 1. 任务 A：会话／控制终端边界审计与最小对齐

### 1.1 基线审计（基于 `b0a5b92` 真实源码路径，不是注释推断）

| 项目 | 基线真实行为 | 证据（基线对象） | 结论／影响 |
|---|---|---|---|
| host 启动 guest | 只在 `pre_exec` 做 `setpgid(0, 0)`，没有 `setsid()`；guest 的 pgid=pid，但仍继承 host 进程的 session | `b0a5b92:tools/zd-sv/vseat-host/src/unix.rs:358-362`（`cmd.pre_exec` → `preexec_set_guest_pid` → `ffi::setpgid(0,0)`） | guest 不是会话首进程，`sid != pid`；会话归属随 host，不能支撑会话／控制终端语义 |
| guest `setsid()`／`getsid()` | 不在 seccomp trapped 清单，直接落入宿主机内核；`setsid` 可成功另建 session，`getsid` 返回宿主会话号 | `b0a5b92:tools/zd-sv/zd_sv.c:2550` 的读处理、`2859` 的 ioctl 分派及 trapped 列表；基线文件全文无 `__NR_setsid`／`__NR_getsid` 处理，`__NR_ioctl` 先经 `vseat_handle_ioctl` | 基线 `setsid` 行为由宿主 syscall 偶然决定，没有 seat 级确定契约 |
| seat fd 上 `TIOCSCTTY`／`TIOCGSID` | `ioctl` 已 trap 并先走 `vseat_handle_ioctl`；基线 switch 无这两个 case，落到 `default: return -ENOTTY` | `b0a5b92:tools/zd-sv/zd_sv.c:2859-2990`（`default` 在 2985）；非 seat fd 透传内核 | seat fd 上确定为 `-ENOTTY`，不是可用的控制终端／sid 接口 |
| `/dev/tty`、`/dev/pts/0` open | `zd_sv` 路径层拦截并走 `vseat_open_seat_stream()`：扫描 guest fd 中 seat 流身份并 `F_DUPFD`；不是内核控制终端节点；无 seat 流 fd 时 `-ENXIO`，seat 故障时 `-EIO` | `b0a5b92:tools/zd-sv/zd_sv.c:2842` `vseat_open_seat_stream`；B1 报告 §3 与 `seat_lost` 真机夹具 | 基线已可重开 seat 流并 `TCGETS`，但 `TIOCGSID`/`TIOCSCTTY` 无行为；虚拟流身份不等于内核 tty/ctty 栈 |
| 生产 `zd_pty` | 子进程解除信号屏蔽、关闭 ptm、`setsid()`、`open(pts)`、`dup2` 到 0/1/2；因此成为会话首进程并获得内核控制终端 | `rust/pty/src/pty.rs:8,292-305` | 生产依赖“子进程 setsid + 打开 slave pts”；`zd_vseat` 不接生产 `zd_pty`，只做最小对齐 |
| 生产 `zd_session` | 清理用 `kill(-pid, SIGKILL)` 杀整个子进程组（setsid 后 pgid=pid）；pane 更新尺寸同步 PTY/SIGWINCH | `rust/session/src/host.rs:8,274-276,393,694` | 依赖前台/作业进程组语义，不依赖 guest 任意再建 session |
| 多 seat／多窗口 | 生产 `SessionManager` 为单窗口单宿主会话，主 pane + 至多一个 split 副 pane，不开第二个独立会话；`MAX_PANES=2` | 第二批报告 §5 第 20 行引用的 `SessionManager.kt`、`rust/zdjni/src/session_api.rs`、`rust/session/src/model.rs`；B2 已给结论 | **当前单窗口 App 不依赖多 seat／多窗口；本批不实现，可后补，无需另立冻结前单**（沿用 B2 审计结论并复核） |

### 1.2 选择与落地：方案 A（最小对齐，不做完整内核 tty 栈）

按现有单窗口 App 的真实依赖选择 A，做以下最小行为边界（不改冻结对象、不接生产）：

1. **host 建立独立 session**：`unix.rs:43` 增加 `setsid` FFI；`unix.rs:358-377` `pre_exec` 在 guest 启动前调用 `ffi::setsid()`（失败返回 `last_os_error()`），随后 `getpid()` → `preexec_set_guest_pid(pid)`（`unix.rs:233,367`）发布共享页 `guest_pid`，再 `dup2` 0/1/2 与启动桥 fd。初始 guest 成为会话首进程和进程组首进程：`sid == pgid == pid == guest_pid`，初始 `fg_pgid=guest_pid`。
2. **guest `setsid()` 确定拒绝**：`zd_sv.c:5396-5408`；仅 `g_vseat.configured` 时返回 `-EPERM`（子进程同样不可另建 session 脱离 seat 归属）；非 seat 进程原样透传 `gate6(__NR_setsid)`。新增 `__NR_setsid` 到 trapped 列表（`zd_sv.c:7747`）。
3. **`getsid()`／`tcgetsid()`**：`getsid` 不设 trap，由宿主真实内核对 guest 返回（因 host 已 `setsid`，初始 guest 及子进程均为 `sid == guest_pid`）；`tcgetsid` 走 seat fd 上的 `TIOCGSID`（`zd_sv.c:3025-3035`）：从共享页 `guest_pid` 读取并安全写回 i32，`sid<=1` 或 `seat_failed` 返回 `-EIO`，坏指针 `-EINVAL`/`-EFAULT` 按安全拷贝返回。
4. **`TIOCSCTTY` 最小契约**：`zd_sv.c:3036-3054`：只有 `pid == pgid == sid == guest_pid` 的会话首进程自身幂等返回 0；其他 guest 进程（含同 session 子进程）返回 `-EPERM`；`seat_failed` 返回 `-EIO`。不改变内核 tty 状态、不实现跨 session 夺取控制终端。
5. **`/dev/tty` 重开**：沿用 `zd_sv.c:2905` `vseat_open_seat_stream()` 的虚拟 seat 流 `F_DUPFD` 路径（非内核 ctty）；`/dev/tty` 和 `/dev/pts/0` 重开后 `TCGETS`、`TIOCGSID` 一致；seat 失效仍 fail-closed `-EIO`，无 seat 流 fd `-ENXIO`。
6. **边界验证**：`smoke-vseat.c:1116` `mode_session_ctty` 真机断言 PID/PGID/SID、`getsid`、自身 `setsid` 失败、`TIOCSCTTY` 0、`TIOCGSID`、libc `tcgetsid`、`/dev/tty` 重开、fg pgid、子进程继承 sid/pgid、子进程 `setsid`/`TIOCSCTTY` 均 `-1/EPERM`，由 `suite.rs:2029` `run_b3_session_ctty` 逐项核对。

### 1.3 验收边界两处核实与修复（任务 A.3）

1. **连续空缓冲 VEOF 合并**：属实。基线 `vseat_seat_eof_pending()` 把 `ack` 直接写为刚读到的 `seq`，若 guest 未读而 host 连发 N 个空缓冲 VEOF，只增加 `seq` 到 N，第一次 read 把 `ack` 置 N，后续 read 全部不再返回 0。已改为 `uint32_t next = ack + 1u`（`zd_sv.c:2516-2532`，成功写回才返回 1）：一次空缓冲 EOF 对应一次 0 字节读，N 个排队事件保留 N 次 0 读。`b3_veof_multi` 真机读数：`FIRST_RET=0`、`SECOND_RET=0`、`TAIL_RET=5 TAIL=7461696c0a`（`tail\n`）。
2. **`readv` 多 iovec 绕过语义**：属实。基线对 `a3 != 1` 的 `readv` 直接 `gate6(__NR_readv)` 透传宿主机 socket，绕过 canonical／VMIN／VTIME／VEOF。现拆出 `vseat_read_core()`（`zd_sv.c:2561-2631`）承载原有 seat 检查、后台访问、count=0、EOF、canonical 50ms poll、VMIN/VTIME；`vseat_handle_read()`（`zd_sv.c:2638-2702`）对 seat + `readv`：`iovcnt` 非 1..1024 返回 `-EINVAL`；单 iovec 直接走 core（等长等价 `read`）；多 iovec 先安全汇总总长并封顶 4096 字节，经一次 core 后按 iov 安全分散写回。`b3_readv_semantics` 真机读数：min `ready=true waited=true ret2=true`；timeout `ready=true ret0=true elapsed_ms=100`；eof `ready_empty=true eof0=true ready_partial=true partial2=true`。
3. **实现踩坑与根因（已修复，供后续避坑）**：多 iovec `readv` 最初使用 4096 字节栈数组 `scratch`，使 SIGSYS 处理函数栈帧增大，在 glibc `posix_spawn` 的小子栈上触发失败（`os.posix_spawn` 返回 `EIO`）；并非 host `setsid` 或新增 `setsid` trap 本身。改为处理函数内 `gate6(__NR_mmap)` 匿名页暂存并在返回前 `munmap`（`zd_sv.c:2668-2701`），已由 `seat_py_subprocess`、`b2_tui_watch`/`b2_tui_less` 及 B3 全部用例在真机回归确认。
4. **明确边界（不扩成完整 POSIX）**：多 iovec 单次最多 4096 字节（终端短读合法，超出由调用方续读）；scatter 阶段用户坏指针返回 `-EFAULT` 时可能已消费输入（不保证回滚）；并发多线程同读 seat 的 `eof_ack` 竞争未验证；完整 POSIX 词法/信号扩展不在本批。以上已写入候选契约。

## 2. 实现位置（当前工作树 file:line）

| 文件 | 位置 | 改动 |
|---|---|---|
| `tools/zd-sv/vseat-host/src/unix.rs` | `43`（`setsid` FFI）、`358-377`（pre_exec）、`233,367`（guest_pid 发布） | host pre_exec `setsid()`，guest 成为会话首进程；失败拒绝启动；原 `setpgid(0,0)` 移除 |
| `tools/zd-sv/zd_sv.c` | `2516-2532` | EOF ack 每次 `+1`，修复连续空缓冲 VEOF 合并 |
| 同上 | `2561-2631`, `2638-2702`, `2637` | `vseat_read_core`；多 iovec `readv` 统一语义；4096 上限；mmap/munmap 暂存（含栈溢出修复） |
| 同上 | `3025-3035` | `TIOCGSID` 返回共享页 `guest_pid`，失败 `-EIO` |
| 同上 | `3036-3054` | `TIOCSCTTY` 会话首进程幂等 0／其他进程 `-EPERM` |
| 同上 | `5396-5408`, `7747` | `__NR_setsid` 分支（configured 时 `-EPERM`，否则透传）与 seccomp trapped 列表项 |
| 同上 | `2905`（既有） | `vseat_open_seat_stream()` `/dev/tty`、`/dev/pts/0` 虚拟 seat 流重开（未改成内核 ctty） |
| `tools/zd-sv/smoke-vseat.c` | `1116,1233,1270,1287,1308` | 新增 helper：`session-ctty`、`veof-multi`、`readv-min`、`readv-timeout`、`readv-eof` |
| `tools/zd-sv/vseat-host/src/suite.rs` | `2029,2134,2200`；`2397,2408` | 新增 `run_b3_session_ctty`、`run_b3_veof_multi`、`run_b3_readv_semantics`；顺序执行 B1 11 + B2 11 + B3 3；全绿打印 `ZD_VSEAT_T35A_B3_OK` |
| `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java` | `602,617,621` | 固定 marker 追加 B3 四个标记；成功写 `ZD_VSEAT_T35A_B3_HARD_GATE_OK`，失败写 `..._FAIL=1` |
| `tools/zd-sv/probe/run-probe.sh` | `182` | 固定 marker 列表追加 `ZD_VSEAT_T35A_B3_OK`、`ZD_VSEAT_B3_SESSION_CTTY_OK`、`ZD_VSEAT_B3_VEOF_MULTI_OK`、`ZD_VSEAT_B3_READV_SEMANTICS_OK` |

## 3. 新增硬门与测试矩阵

全在真机 `AD3J023824001723` 的 App 域执行；最终证据 `%TEMP%\zd_vseat_t35a_b3_final_out\app_result.txt`。套件共 **25 项**（B1 11 + B2 11 + B3 3），`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`，`CASE_PASS=25`、`CASE_FAIL=0`、日志无跳过；原 `zd_sv` 28 项固定硬门（含 `HOTPATH_ADV_CHECKS=1019`、`HOTPATH_MT checks=960 fails=0`）与 B1/B2 原有硬门全部回归通过。

| # | 用例／硬门标记 | 正向行为（最终真机读数） | 负例／边界（失败条件） |
|---|---|---|---|
| 1 | `b3_session_ctty` / `ZD_VSEAT_B3_SESSION_CTTY_OK` | `SID=PGID=PID=GETSID_PID=TCGETSID_LIBC=24102`；自身 `setsid=-1 ERRNO=1`；自身 `TIOCSCTTY=0 ERRNO=0`；`TIOCGSID raw=0 SID=24102`；`/dev/tty fd=3 OK=1 SID=24102`；`FG_PGID=24102`；子进程 `PID=24104 SID=24102 PGID=24102`、`setsid=-1 ERRNO=1`、`TIOCSCTTY=-1 ERRNO=1`、`HELPER_OK=1`；标记 `ZD_VSEAT_B3_SESSION_CTTY_OK` 命中 | 任一身份等值不成立、自身 setsid 未 EPERM、自身 TIOCSCTTY 非 0、TIOCGSID/tcgetsid 与 pid 不一致、`/dev/tty` 重开失败、子进程继承关系或负例错误、helper 非 1、超时均 FAIL；变异 2 已证明子进程 TIOCSCTTY 被放行时套件 FAIL。坏页下新增 ioctl 的 `-EIO` 仅代码路径，未单独夹具验证（未单独验证边界） |
| 2 | `b3_veof_multi` / `ZD_VSEAT_B3_VEOF_MULTI_OK` | 连发两个空缓冲 VEOF 后 `FIRST_RET=0 ERRNO=0`、`SECOND_RET=0 ERRNO=0`、`TAIL_RET=5 ERRNO=0 TAIL=7461696c0a`、`HELPER_OK=1`；不吞并、不丢后续 `tail\n`；标记命中 | 若第二次读返回非 0（如变异 1 返回 `SECOND_RET=5` 提前读到 tail）、后续 tail 长度/字节不符、helper 非 1、超时均 FAIL；缺标记总硬门 FAIL |
| 3 | `b3_readv_semantics` / `ZD_VSEAT_B3_READV_SEMANTICS_OK` | 三子会话分别验证多 iovec `readv`：min `ready=true waited=true ret2=true`；timeout `ready=true ret0=true elapsed_ms=100`；eof `ready_empty=true eof0=true ready_partial=true partial2=true`；标记命中 | VMIN 未凑满、VTIME 不超时/过早、EOF 空缓冲或部分行未按 0/2 返回、超时、helper 失败均 FAIL；多 iovec 4096 上限/坏指针 scatter 边界已在候选契约登记 |
| 汇总 | `ZD_VSEAT_T35A_B3_OK`、`ZD_VSEAT_T35A_B3_HARD_GATE_OK` | 三新用例 + B1/B2 全过，固定 marker 全命中、无 `ZD_VSEAT_MISSING_MARKER`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK` 命中 | 任一旧/新 marker 缺失、任一用例 FAIL、host 缺失均 FAIL；变异 1/2 均使总硬门 `..._B3_HARD_GATE_FAIL=1` 且缺少汇总标记 |

补充：`b3_readv_semantics` 的 timeout 读数首绿为 `101ms`，最终绿为 `100ms`（约 100ms 正常抖动，`ret0=true` 稳定）；`b2_tui_watch`/`b2_tui_less` 真机全屏长跑（各约 126s、7 次 resize、输入/Ctrl-Z/恢复/退出）在最终绿中全部 PASS；两批旧行为硬门（B1/B2）无弱化。

## 4. 变异红绿（2 个有效单文件变异，只恢复被改文件）

| 变异 | 单文件改动 | 红证据（App 域） | 恢复与绿 |
|---|---|---|---|
| 1：VEOF ack 合并 | 仅 `tools/zd-sv/zd_sv.c`：`uint32_t next = ack + 1u;` → `uint32_t next = seq;` | 目录 `%TEMP%\zd_vseat_t35a_b3_mut1_red_out`；`app_result.txt` 39978B `af79b639…`；仅 `b3_veof_multi=FAIL`（`FIRST_RET=0`、`SECOND_RET=5 TAIL_RET=5 TAIL=657869740a`），其余 24 用例 PASS；`failed_cases=1`、`ZD_VSEAT_T35A_B3_FAIL=1`、B1/B2/B3 硬门均 `_FAIL=1`，`ALL_EXIT_OK=0`；`arm64/libzd_sv.so` 113616B `f2acf1ce…`（变异），host `a21ac025…` 干净 | 仅用 Edit 把该行改回 `ack + 1u`（未用 `git checkout -- .`），随后最终绿 `arm64/libzd_sv.so` SHA 回到 `188eb28c…`，全 25 用例与所有硬门通过 |
| 2：TIOCSCTTY 放行非首进程 | 仅 `tools/zd-sv/zd_sv.c`：`TIOCSCTTY` 中非首进程 `return -EPERM;` → `return 0;`（变异源 SHA `36fdff2a…`） | 目录 `%TEMP%\zd_vseat_t35a_b3_mut2_red_out`；`app_result.txt` 39777B `c1bcc7f8…`；仅 `b3_session_ctty=FAIL`（子进程 `CHILD_TIOCSCTTY_RET=0 ERRNO=0`，其余 24 用例 PASS）；`failed_cases=1`、`ZD_VSEAT_T35A_B3_FAIL=1`、硬门 `_FAIL=1`、`ALL_EXIT_OK=0`；`arm64/libzd_sv.so` 113568B `51348af0…`（变异），host `a21ac025…` 干净 | 仅用 Edit 改回 `return -EPERM;`（未用 `git checkout -- .`）；恢复后源码 SHA-256 `d76b0fcf7df06fffea9fb574d64256d8fd8eebd73cfb5eb930690c3eb082b11b`，最终绿 `arm64/libzd_sv.so` 113616B `188eb28c269235af81ae8ea2f2286f1e7d1d478b4f9849b59c31901bc05e9e12`，与变异前首绿一致 |

- 变异 1 日志：`zd_vseat_t35a_b3_mut1_red_out\run_probe.log`（65038B `e0f2d42d…`）；变异 2 日志：`zd_vseat_t35a_b3_mut2_red_out\run_probe.log`（65336B `b89d9617…`）。
- 恢复后最终绿重跑：`%TEMP%\zd_vseat_t35a_b3_final_out`，`app_result.txt` 39589B `d4f2f73b2e328ea62df620f920d7c287e3ce07417ecbff95e6da5c43a9e2634b`（mtime 2026-12-29 14:28:51），`run_probe.log` 65031B `edbfd9d110d74d6210cf019fd0f6b666ef4ea55a868f35698eb11d5fa3f98230`（mtime 14:29:31），`gates_final.log` 2987B `fed0814edaf89e3f88c88046a47d7b0aa44a7160dbc2cb94c622afb281043493`；`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`、`RUN_WRAPPER_EXIT=0`。
- 透明记录：最终绿前有一次重跑因旧固定门 `ZD_SV_REVIEW4_REGRESS_MISSING`（`EXEC_TESTS_FAIL=0` 但旧 `SMOKE_EXEC_EXIT=1`）偶发失败，归档在 `%TEMP%\zd_vseat_t35a_b3_final_flake1_app_result.txt` 与 `..._final_flake1_run.log`（未作为最终证据）；同源同二进制随后完整重跑所有旧门与新门全绿，变异 1/2 运行中该旧门也正常。

## 5. 任务 B：扩展契约候选

- 路径：`docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`（顶部“状态：候选，未冻结”），SHA-256 `06cf6ba3d79347835af1725d9893c6b898bb6fb390620c653fec6b00e2463708`，19084B。
- 摘要：明确非 PTY 冻结契约关系（不替换/不修改 `proto/zd-sv` 冻结对象）；写清 host/guest/socketpair/memfd seat 页/fd 198 迁内部 fd 保护/会话与前台进程组所有权；给出共享页 ABI 全表（含 guest_pid、eof_seq/eof_ack 偏移）与 seqlock/跨组快照约束；逐项标注 guest 可观察行为矩阵（tty 身份、`/dev/tty`/`/dev/pts/0`、read/write/readv/writev、ioctl、termios 支持与不支持字段、VINTR/VQUIT/VSUSP、SIGTTIN/SIGTTOU/TOSTOP、NOFLSH、fg/bg/jobs、VEOF、resize/SIGWINCH、session/ctty 结论），并把并发读 ack 竞争、坏页下新 ioctl 等标为未单独验证；列出生命周期 fail-closed 与保护边界（不是安全沙箱）；列出测试证据门；明确非目标（多 seat/多窗口可后补、真实 Android 屏幕 resize 生产接线、完整 POSIX termios、`zd_vt`、C→Rust、生产接入、T35 D/四臂性能/16KB/x86_64 运行时）；未创建冻结记录、未打 tag、未合并 proto。

## 6. 静态门禁、Rust 测试与最终源码 SHA

- Rust host（`tools/zd-sv/vseat-host`）：`cargo fmt --check` RC=0；`cargo test --locked --offline` **20 passed / 0 failed**（0 ignored，满足 ≥17）；`cargo clippy --all-targets --locked --offline -- -D warnings` RC=0；`cargo check --target aarch64-linux-android --locked --offline` RC=0。输出见 `final_out/gates_final.log`。
- 仓库门禁（Git Bash `D:\Program Files\Git\bin\bash.exe`，非 WSL）：`bash tools/zd-sv/check-declarations.sh` → `ZD_SV_DECLARATIONS_OK files=35` RC=0；`bash -n tools/zd-sv/probe/run-probe.sh` → `BASH_N_OK=1` RC=0；`python3 tools/check-security-gates.py` → `[通过]` RC=0；`git diff --check b0a5b92..HEAD`（代码提交 d9b783c）RC=0，工作树 `git diff --check` RC=0。
- 最终源码 SHA-256（恢复后、提交前）：

| 文件 | 字节 | SHA-256 |
|---|---:|---|
| `tools/zd-sv/zd_sv.c` | 297091 | `d76b0fcf7df06fffea9fb574d64256d8fd8eebd73cfb5eb930690c3eb082b11b` |
| `tools/zd-sv/smoke-vseat.c` | 47990 | `220cdc4cde24fa792fdda1b5bac7b5b925087d6e01debf95ca98f7a126e4690f` |
| `tools/zd-sv/vseat-host/src/suite.rs` | 104487 | `4eb944757c7f9b008ba96631b4e5e8fb183e1cdaa18db8a002d2f6e20f909c26` |
| `tools/zd-sv/vseat-host/src/unix.rs` | 22139 | `a3acd1341c130cf2bdbe706db781950f64db00c8d85a8b54c8f2c77712ddb097` |
| `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java` | 27913 | `4e31fdc8cc8ed581d1e566e18972aa5c5e94a44f5f4be9de058f3590385ec9b4` |
| `tools/zd-sv/probe/run-probe.sh` | 10853 | `c9e6683e901c201e9af2742d0543942b3791d3f9c63f4dcc9c7bac0c64e59921` |
| `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md` | 19084 | `06cf6ba3d79347835af1725d9893c6b898bb6fb390620c653fec6b00e2463708` |

## 7. 构建产物与证据哈希（最终绿 `%TEMP%\zd_vseat_t35a_b3_final_out`）

| 文件 | 字节 | SHA-256 |
|---|---:|---|
| `app_result.txt` | 39589 | `d4f2f73b2e328ea62df620f920d7c287e3ce07417ecbff95e6da5c43a9e2634b` |
| `run_probe.log` | 65031 | `edbfd9d110d74d6210cf019fd0f6b666ef4ea55a868f35698eb11d5fa3f98230` |
| `gates_final.log` | 2987 | `fed0814edaf89e3f88c88046a47d7b0aa44a7160dbc2cb94c622afb281043493` |
| `zdsv-probe.apk` | 668432 | `4f8adcafc5267de2c208dc3994b155422e8a1d3981b9d2c7765f28dcc69c7086` |
| `arm64/libzd_sv.so` | 113616 | `188eb28c269235af81ae8ea2f2286f1e7d1d478b4f9849b59c31901bc05e9e12` |
| `arm64/zd_vseat_host` | 492176 | `a21ac025062c08bd65de0af5f5d5e319db39852ef65d0c7a47cfb7c9d720b8fd` |
| `arm64/zd_sv_vseat_test` | 457128 | `2dd1cad781737b90643726c5143b0d7a17f5d623567f5c91161d63ab0f7c5d21` |
| `arm64/libzd_sv_launch.so` | 6496 | `3cfd74ade24d24f674eafe8980ead8c494251726526c61f547f812622e4edf4a` |
| `x86_64/libzd_sv.so` | 5840 | `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2` |
| `x86_64/zd_sv_vseat_test` | 459728 | `258c0784d4eacdadca0d86a1bd5af20cbeedbb42805f2679102ddbcc7f5239be` |

- 最终套件读数：`ZD_VSEAT_CASE ...=PASS` 25 项；`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`；`ZD_VSEAT_T35A_BATCH1_OK`、`ZD_VSEAT_T35A_B2_OK`、`ZD_VSEAT_T35A_B3_OK`、`ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`、`ZD_VSEAT_T35A_B2_HARD_GATE_OK`、`ZD_VSEAT_T35A_B3_HARD_GATE_OK` 全部命中；无 `ZD_VSEAT_MISSING_MARKER`；`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；原 28 项 `zd_sv` 固定硬门全部通过。
- 新 B3 真机关键读数：`SESSION_PID=PGID=SID=GETSID_PID=TCGETSID_LIBC=24102`、`SELF_SETSID_RET=-1 ERRNO=1`、`TIOCSCTTY_SELF_RET=0 ERRNO=0`、`TIOCGSID_RAW_RET=0 SID=24102`、`DEVT_TTY_FD=3 OK=1 SID=24102`、`FG_PGID=24102`、`CHILD_PID=24104 CHILD_SID=24102 CHILD_PGID=24102 CHILD_SETSID_RET=-1 ERRNO=1 CHILD_TIOCSCTTY_RET=-1 ERRNO=1`；`VEOF_MULTI READY=1 FIRST_RET=0 SECOND_RET=0 TAIL_RET=5 TAIL=7461696c0a`；`READV_MIN ready=true waited=true ret2=true`、`READV_TIMEOUT ready=true ret0=true elapsed_ms=100`、`READV_EOF ready_empty=true eof0=true ready_partial=true partial2=true`。
- 旧证据与工作树：第一批 `%TEMP%\zd_vseat_t35a_b*_*` 旧目录未覆盖（B3 使用独立 `%TEMP%\zd_vseat_t35a_b3_final_out`、`..._mut1_red_out`、`..._mut2_red_out`）；旧验收工作树与冻结对象未触碰。

## 8. 未做／未验／待拍板与声明

- **未做**：未冻结本候选；未 Rust 化（guest 侧仍 C 桥 `zd_sv.c`）；未接生产 `zd_pty`/`zd_session`/`zd_proot`/生产 APK；未接 `zd_vt`；未做多 seat/多窗口实现（审计结论：当前单窗口 App 不依赖，可后补，无需另立冻结前单）；未做真实 Android 屏幕 resize 生产接线；未做 T35 D、四臂性能、16KB/x86_64 运行时（x86_64 仅编译产物检查）。
- **未验／边界**：坏页/seat 丢失夹具未单独调用新增 `TIOCGSID`/`TIOCSCTTY`（仅代码路径 `-EIO`，既有 tty 操作已由 B1 `seat_lost` 覆盖）；多 iovec `readv` 单次 4096 上限与 scatter 坏指针已消费输入边界；多线程同读 seat 的 EOF ack 并发竞争未验证；完整 POSIX termios/完整内核 tty 栈不支持（候选已逐项列明）；guest 缺少 `vim`/`htop`/`tmux`/`screen`，`top` 因 `/proc` 未挂载未验，沿用真实等价全屏程序 `watch`/`less` 长跑回归（不联网装包、不伪造）。
- **待用户/验收拍板**：是否将本扩展候选纳入冻结、与既有非 PTY 冻结契约的正式边界、以及多 seat/多窗口与真实 Android 屏幕 resize 的后续立项。
- **旧名核对**：新代码/新文档/测试标记/硬门中新旧名四组正则核对计数 **0**（新内容统一 `zd_vseat`／`ZD_VSEAT_*`／`vseat-host`／`zd_vseat_host`；冻结 C 版 `zd_sv`/`libzd_sv.so`/`ZD_SV_*` 仅作为原技术名保留）。
- **声明确认**：仅本地 commit，**未 push、未合 main/proto、未建 tag、未冻结、未改冻结对象、未改旧工作树/旧证据、未接生产**。
