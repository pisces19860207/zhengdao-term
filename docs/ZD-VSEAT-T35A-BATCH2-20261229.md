DONE

# 虚席 T35 A 第二批 · 终端交互语义补齐交付报告（2026-12-29）

分支：`feat/zd-vseat-t35a-batch2-20261229`
工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-t35a-batch2`
基线：`7a80a6c4d7ac2051d6a8e24172d2ee74d25932cf`（第一批已验收候选，所在旧工作树/旧分支未改动，旧工作树 HEAD 仍为该提交且干净）
提交链：`7a80a6c4d7ac2051d6a8e24172d2ee74d25932cf`（基线）→ 本轮本地单提交（9 个实现/测试/探针文件 + 本报告同提交，HEAD 哈希见最终回执与 `git log -1`）
边界声明：**未 push、未合 main、未建 tag**；未改动 `proto/zd-sv`（仍 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`）、`accept/20261228/zd-sv-contract`（仍 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`）、`docs/ZD-SV-CONTRACT.md`、`docs/FEATURE-LEDGER.md`、`jniLibs`、`zd_proot`、生产 APK/版本；未覆盖第一批及旧证据目录。

## 1. 只读差距审计（先审计，后实现）

审计范围：生产链路 `rust/pty`、`rust/session`、`rust/zdjni`、`terminal-core` 的 `SessionManager`／`TerminalSession`／输入规则与键映射，以及第一批设计与验收报告。

| 分类 | 项目 | 依据（file:line）与结论 |
|---|---|---|
| 冻结前必须（本批补齐） | 作业控制与信号 | 生产输入把 Ctrl 组合映射为控制字节（`TerminalInputRules.kt:59-80`、`TerminalKeyMap.kt:74-102`、`TerminalViewState.kt:368-447`）；会话关闭仍依赖 `kill(-pid, SIGKILL)` 整组清理（`rust/session/src/host.rs:2,8,274-276,369-397`）。本批补齐 Ctrl-Z→SIGTSTP／SIGCONT、完整 fg/bg/jobs、SIGTTIN/SIGTTOU/TOSTOP、共享页 fg_pgid 与 host 按最新 fg 组发信号，并保留既有 Ctrl-C／后台作业／SIGWINCH。 |
| 冻结前必须（本批补齐） | 完整 termios 核心字段与往返 | 生产 PTY 使用 `TIOCSWINSZ`、设置 IUTF8 并关闭 IXON/IXOFF（`rust/pty/src/pty.rs:5-8,227-230,266,292,343`）；交互 shell/TUI 需要 canonical、回显、行编辑、VMIN/VTIME、VEOF、OPOST/ONLCR 等。本批按 §3 实现并 stty/helper 往返验证；未实现字段见 §7，不伪造。 |
| 冻结前必须（本批补齐） | 真实全屏程序长跑 | 在 App 域用 guest 可用的真实全屏程序 `watch`、`less` 各运行约 126 秒，覆盖进入/退出全屏、输入/滚动、Ctrl-Z/恢复、运行中 7 次 host/探测端 resize；结果见 §5。 |
| 可后补（不阻塞本批冻结） | 多 seat／多窗口 | 生产 `SessionManager` 是单窗口单宿主会话，最多主 pane + 一个 split 副 pane，明确“不开第二个独立会话”（`SessionManager.kt:26,81-86,92,202-203,280-300,308-331`）；JNI 仅 create/split 单宿主（`rust/zdjni/src/session_api.rs:45-94`）；`zd_session` 每个 pane 独立 PTY（`rust/session/src/host.rs:2,35-36,126,648-649,694`）。**结论：当前终端 App 不依赖多 seat／多窗口，本批不实现、可后补，无需另立冻结前单**；未来若做多窗口再单独立项。 |
| 可后补／条件项不做 | 真实 Android 屏幕 resize 生产接线 | 本批只做 host/探测端 `resize()`（`unix.rs:461-473`）并验证 guest 收到 SIGWINCH／行列更新；生产 UI 屏幕尺寸到 seat 的接线未做，明确列为后续单。 |
| 条件项不做 | 生产接入与 Rust 化 | 不接 `zd_pty`／`zd_session`／`zd_proot`／生产 APK，不接 `zd_vt`，guest 侧仍为 C 桥 `libzd_sv.so`；不做 T35 D、四臂性能、16KB/x86_64 运行时。 |
| 条件项不做 | 非本批终端程序环境补齐 | guest 内 `vim/vi/nano/htop/tmux/screen` 未安装；`top` 二进制存在但启动即报 `Error, do this: mount -t proc proc /proc`（guest `/proc` 未挂载）。不联网装包、不伪造，改用真实全屏程序 `watch`／`less`，`top` 等如实登记未验。 |

## 2. 已实现内容与位置（file:line）

1. **共享页与常量** — `tools/zd-sv/zd_vseat_seat.h:35-37` 新增 `ZD_VSEAT_OFF_EOF_SEQ=128`、`ZD_VSEAT_OFF_EOF_ACK=132`、`ZD_VSEAT_EOF_FIELDS_SIZE=8`；`41-71` 增加 Linux/arm64 c_cc 索引与 termios 标志宏（ICRNL/IXON/OPOST/ONLCR/ISIG/ICANON/ECHO*/NOFLSH/TOSTOP/IEXTEN）；`75-82` 布局静态断言。
   `tools/zd-sv/vseat-host/src/seat.rs:29-30,63-65,177-203,220-250,271-305` 同步 EOF 偏移、TOSTOP/ECHONL/NOFLSH 常量、`SeatState` 编解码与布局/往返单测。
2. **行规程** — `tools/zd-sv/vseat-host/src/ldisc.rs:16-25,73-289,340-500`：实现 SIGQUIT/SIGTSTP、VINTR/VQUIT/VSUSP、VEOF（部分行与空缓冲 EOF 事件）、VERASE/VKILL/VWERASE/VREPRINT/VLNEXT（IEXTEN 门控）、ICRNL、ECHO/ECHOE/ECHOK/ECHOCTL/ECHOKE/ECHONL、NOFLSH、TOSTOP、OPOST/ONLCR；单测扩展到 20 个宿主测试。
3. **host 发布与信号** — `tools/zd-sv/vseat-host/src/unix.rs:178-205` 读取/递增 EOF seq；`422-449` `feed()` 发布 `bump_eof_seq()`，信号前重读 `fg_pgid` 后 `kill(-fresh, sig)`；`461-473` resize 后向最新 fg 组发 SIGWINCH。
4. **guest 侧 zd_sv 桥** — `tools/zd-sv/zd_sv.c:2494-2508` SIGTTIN/SIGTTOU 后台访问检查（忽略/阻塞时读 -EIO、写放行，否则向调用组发信号并返回 -EINTR）；`2510-2521` 共享页 EOF seq/ack；`2534-2548` ppoll 可读等待；`2550-2639` guest seat `read/readv`（canonical 读循环每 50 ms 重查 EOF pending，修复空缓冲 VEOF 竞态；VMIN/VTIME 四组合）；`2641-2662` `write/writev` 与 TOSTOP 检查；`2942-2956` 后台 `TIOCSPGRP` 发 SIGTTOU；`5308,5318` readv/writev 分发；`7615-7647` 将 `read/readv/write/writev` 纳入 seccomp trapped 列表（BPF 数组仍 192 项）。
5. **guest 测试夹具** — `tools/zd-sv/smoke-vseat.c:983,1118-1140` 新增 `termios-set`、`termios-edit`、`vmin-vtime`、`veof`、`quit-wait`、`bg-read`、`bg-write`、`bg-tcsetpgrp` 模式。
6. **App 域套件** — `tools/zd-sv/vseat-host/src/suite.rs` 新增 11 项 B2 用例：`run_termios_roundtrip`（998）、`run_termios_edit`（1120）、`run_vmin_vtime`（1214）、`run_veof`（1298）、`run_signals_b2`（1367）、`run_job_control`（1401）、`run_bg_read_sigttin`（1553）、`run_tostop_sigttou`（1643）、`run_bg_tcsetpgrp`（1717）、`run_tui_watch`（2013）、`run_tui_less`（2021）；`run()`（2029-2064）汇总旧 11 项 + 新 11 项并输出 `ZD_VSEAT_T35A_B2_OK`／失败标记。
7. **探针与固定门禁** — `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java:564` 超时 900s；`590-615` 固定检查 11 个 B2 标记与 `ZD_VSEAT_T35A_B2_OK`，全部命中才写 `ZD_VSEAT_T35A_B2_HARD_GATE_OK`，缺失/套件失败/宿主缺失均写 `ZD_VSEAT_T35A_B2_HARD_GATE_FAIL=1`；`run-probe.sh:158-160,182` 等待 900s/450 次并纳入全部 B2 固定 marker。

## 3. termios／ioctl 字段矩阵与行为

| 字段/标志 | 语义 | 实现/验证位置 |
|---|---|---|
| `VMIN`/`VTIME` | 非规范读四组合（VMIN>0,VTIME=0 凑满 VMIN；VMIN=0,VTIME>0 超时返回 0/有数据即返回；VMIN>0,VTIME>0 首字节后按 VTIME 分段等待；0/0 立即返回0） | `zd_sv.c:2595-2638`；真机读数 `VT_M2T0_LEN=2 HEX=6162`、`M0T1_EMPTY_MS=100 LEN=0`、`M0T1_DATA_LEN=1 HEX=5a`、`M2T2_PARTIAL_MS=200 LEN=1 HEX=78` |
| `VEOF` | canonical 部分行立即返回；空缓冲 EOF 返回 0；后续输入不丢失 | `ldisc.rs:165-175`；`unix.rs:433-435`；`zd_sv.c:2510-2521,2581-2593`；读数 `VEOF_PARTIAL_LEN=3 HEX=616263`、`VEOF_EMPTY_LEN=0`、`VEOF_AFTER_LEN=6 HEX=61667465720a`、空缓冲耗时 50ms |
| `VERASE`/`VKILL`/`VWERASE`/`VREPRINT`/`VLNEXT` | 行编辑与 IEXTEN 门控；`stty` 可观察 | `ldisc.rs:161-239`；`suite.rs:1120-1211`；编辑输出行 0..4 均匹配，含 `one three` 的 WERASE、`partial` 的 KILL、`\x01` 的 VREPRINT |
| `VINTR`/`VQUIT`/`VSUSP` | ISIG 发 SIGINT/SIGQUIT/SIGTSTP，清理输入并回显 | `ldisc.rs:131-160,357-370`；`suite.rs:1367-1398,1401-1550` |
| `ICANON`/`ISIG`/`IEXTEN`/`ICRNL` | 规范模式、信号开关、扩展编辑、CR→NL | `ldisc.rs:69-164`；单测 `canonical_*`、`isig_off_passes_ctrl_c_as_byte` |
| `ECHO`/`ECHOE`/`ECHOK`/`ECHOCTL`/`ECHOKE`/`ECHONL`/`NOFLSH`/`TOSTOP` | 回显与擦除/杀行回显、控制字符转义、信号前 flush 控制、后台写停 | `ldisc.rs:73-110,137-156,184-197`；`zd_sv.c:2655-2658`；真机 `TOSTOP` 用例停→fg 恢复 |
| `OPOST`/`ONLCR` | 输出 NL→CRNL，不重复 CR | `ldisc.rs:268-275`；单测 `onlcr_output_translation_no_duplicate_cr` |
| 共享页往返 | stty 修改前后均经 `termios/ioctl` 读写共享页一致 | `suite.rs:998-1117`；读数 `STTY_READING mod_seen=true rest_seen=true mod_ok=true rest_ok=true`、`SNAPSHOT vmin=3 vtime=2 vEOF=5 verase=8 vkill=21 vwerase=23 vrprnt=18 lflag=0xb oflag=0x1` |
| `TIOCSPGRP` | 后台组设置前台组触发 SIGTTOU；前台可成功切换 | `zd_sv.c:2942-2956`；`suite.rs:1717-1777`；读数 `BG_TCSET_JOBS stopped=true`、`BG_TCSET_RESUMED_OK=1` |
| `TIOCGWINSZ`/resize | 运行中 resize 更新行列并向 fg 组发 SIGWINCH | `unix.rs:461-473`；TUI 用例 7 次 resize 全部 `snap=true grew=true` |

## 4. 新增硬门与测试矩阵（全在 App 域真机 AD3J023824001723）

| # | 用例／标记 | 正向行为 | 负例／边界（失败条件） | 最终读数 |
|---|---|---|---|---|
| 1 | `b2_termios_roundtrip` / `ZD_VSEAT_B2_TERMIOS_ROUNDTRIP_OK` | bash 内 `stty` 修改字段，helper 快照确认，`stty` 恢复后再读一致 | stty 缺失/字段缺失/恢复不一致/helper 失败均 FAIL；缺标记整包硬门 FAIL | PASS，mod/rest 均 true/ok |
| 2 | `b2_termios_edit` / `ZD_VSEAT_B2_TERMIOS_EDIT_OK` | 行编辑指令覆盖 ERASE/KILL/WERASE/RPRNT/LNEXT、IEXTEN、回显组合 | 任一输出字节不匹配、超时、helper 失败 FAIL | PASS，5 行期望十六进制全命中 |
| 3 | `b2_vmin_vtime` / `ZD_VSEAT_B2_VMIN_VTIME_OK` | 四组合非规范读计时/读取字节数正确 | VMIN 未等满、VTIME 不超时或超出上限、partial 读取失败均 FAIL（变异 2 验证） | PASS，见 §3 读数 |
| 4 | `b2_veof` / `ZD_VSEAT_B2_VEOF_OK` | 部分行 EOF、空缓冲 EOF、EOF 后继续读 | 空缓冲不返回 0、丢数据、超时均 FAIL；读循环处理 guest 早于 seq 发布而阻塞的竞态 | PASS，partial 3B/empty 0B/after 6B |
| 5 | `b2_signals` / `ZD_VSEAT_B2_SIGNALS_OK` | Ctrl-\（`quit-wait` 捕获 SIGQUIT）及信号处理返回 | 信号未送达/处理器未触发/超时 FAIL | PASS，`QUIT_SIGNAL_OK=1` |
| 6 | `b2_job_control` / `ZD_VSEAT_B2_JOB_CONTROL_OK` | bash -i：`sleep &`、前台作业 Ctrl-Z→Stopped、`jobs` 停、`bg` 运行、`fg` Ctrl-C 仅打断前台、shell 存活、`kill/wait` 清理 | 任一状态词缺失、shell 被 Ctrl-C 杀死、jobs 状态错误 FAIL | PASS，`JOBS_AFTER_SUSP stopped=true`、`JOBS_AFTER_BG running=true`、`JOB_CONTROL_OK` |
| 7 | `b2_sigttin` / `ZD_VSEAT_B2_SIGTTIN_OK` | 后台 helper 读 seat tty→SIGTTIN 停；`fg` 恢复后读 `hello\n` | 后台未被停、恢复后读失败、数据错 FAIL | PASS，`SIGTTIN_JOBS stopped=true`、`BG_READ_LEN=6 HEX=68656c6c6f0a` |
| 8 | `b2_sigttou_tostop` / `ZD_VSEAT_B2_SIGTTOU_TOSTOP_OK` | `stty tostop` 后后台 helper 写→SIGTTOU 停；`fg` 恢复写成功 | 后台写未停、恢复写失败 FAIL | PASS，`TOSTOP_SNAPSHOT tostop=true`、`BG_WRITE_RESUMED_OK=1` |
| 9 | `b2_bg_tcsetpgrp` / `ZD_VSEAT_B2_BG_TCSETPGRP_OK` | 后台 helper 调 `tcsetpgrp`→SIGTTOU 停；`fg` 恢复成功 | 未发 SIGTTOU、恢复失败 FAIL | PASS，`BG_TCSET_JOBS stopped=true`、`BG_TCSET_RESUMED_OK=1` |
| 10 | `b2_tui_watch` / `ZD_VSEAT_B2_TUI_WATCH_OK` | 真实全屏 `watch` 长跑≈126s：进入 alt-screen、运行 7 次 resize、Ctrl-Z 停/`fg` 恢复/`jobs` 回收、Ctrl-C 退出回 shell | 未进全屏、无输出增长、resize 快照失败、Ctrl-Z 未停、退出未回全屏之外均 FAIL | PASS，`elapsed_ms=126365 keys=0 key_growth=77 resizes=7 snap_ok=7 resize_grew=7 exit_fullscreen=true` |
| 11 | `b2_tui_less` / `ZD_VSEAT_B2_TUI_LESS_OK` | 真实全屏 `less` 读 400 行文件长跑≈126s：空格/`b` 滚动 77 键、Ctrl-Z/恢复、7 次 resize、`q` 退出 | 未进全屏、滚动无变化、resize/恢复失败、退出失败 FAIL | PASS，`elapsed_ms=126409 keys=77 key_growth=77 resizes=7 snap_ok=7 resize_grew=7 exit_fullscreen=true max_less_line=80` |
| 汇总 | `ZD_VSEAT_T35A_B2_OK` | 套件全部 22 项（旧 11 + 新 11）通过才打印 | 任一用例 FAIL 打印 `_B2_FAIL=1` 且不打印 OK | 命中 |
| 汇总 | `ZD_VSEAT_T35A_B2_HARD_GATE_OK` | 固定 marker 全命中且套件成功才写 | 缺任一 marker/套件失败/host 缺失写 `..._FAIL=1` | 命中 |

## 5. 真机验证读数（App 域，AD3J023824001723）

最终干净证据目录：`%TEMP%\zd_vseat_t35a_b2_final_out`（绝对路径：`C:\Users\guoli\AppData\Local\Temp\zd_vseat_t35a_b2_final_out`）；`app_result.txt` 与 `run_probe.log`、`gates_final.log` 同目录。

- 套件：`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`；`ZD_VSEAT_CASE ...=PASS` 共 **22 项**（第一批旧 11 项：static_raw_basic、crash_reap、exec_seat、seat_lost、winch、bash_interactive、dash_interactive、read_line_static、seat_close_range_exec、seat_py_subprocess、seat_fd_hidden；本批新 11 项：b2_termios_roundtrip、b2_termios_edit、b2_vmin_vtime、b2_veof、b2_signals、b2_job_control、b2_sigttin、b2_sigttou_tostop、b2_bg_tcsetpgrp、b2_tui_watch、b2_tui_less）。
- 固定总标记：`ZD_VSEAT_T35A_B2_OK`、`ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`、`ZD_VSEAT_T35A_B2_HARD_GATE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK` 全部命中；`ZD_VSEAT_MISSING_MARKER` 无输出。
- 原虚径 28 项固定硬门 marker 全部命中（DEBIAN/FULL_ROOTFS/MT/EXEC/ROBUST_LIST/AT_RANDOM/EXEC_MODE/GAPS/INSTALL/PATHS/BINDS/FD_META/PATHFUZZ/IO_URING setup+enter/PIDFD/PROC_FD variant+view/POLICY/REVIEW4/CLOEXEC_RAW/REVIEW5/REVIEW6/P2E_BIND_PEER/HOTPATH_ADV+HOTPATH_REGRESS/ALL_EXIT_OK）；`HOTPATH_ADV_CHECKS=1019`、`HOTPATH_MT checks=960 fails=0`。
- 第一批 `ZD_VSEAT_*` 硬门（含 close_range、Python subprocess、seat fd hidden、seat lost fail-closed、bash/dash -i、SIGWINCH 等）全部回归通过。
- 新 `ZD_VSEAT_B2_*` 11 个分类标记 + 总标记全部命中，具体读数见 §3/§4；`b2_vmin_vtime` 的 `M2T2_PARTIAL_MS=200` 等数值在真机稳定。
- 全屏程序说明：guest 无 `vim/vi/nano/htop/tmux/screen`；`top` 因 `/proc` 未挂载启动失败（未伪造、未改 guest 环境）；使用真实全屏 `watch`（procps，~126.4s）与 `less`（~126.4s）完成等价验证。每个程序的进入/退出 alt-screen、输入/滚动、Ctrl-Z→SIGTSTP→`jobs` 停止→`fg` 恢复、运行中 7 次 resize（30x100/34x108/28x92/38x118 交替，均收到快照且行列增长）全部通过。

## 6. 变异红绿（有效单文件变异 2 个，不 amend）

1. **变异 1（有效）**：仅改 `tools/zd-sv/vseat-host/src/ldisc.rs`，把 SIGTSTP 推送改为 `out.signals.push(0)`。变异源 SHA-256：`d985dee3b24938341714a191be16d0e26be08c624fffd28ac47a77108fcb3d4d`。App 域结果（`%TEMP%\zd_vseat_t35a_b2_mut1_red_out`）：`failed_cases=3`，`b2_job_control`、`b2_tui_watch`、`b2_tui_less` 均为 FAIL，缺少 `ZD_VSEAT_B2_JOB_CONTROL_OK`／`ZD_VSEAT_B2_TUI_WATCH_OK`／`ZD_VSEAT_B2_TUI_LESS_OK`，`ZD_VSEAT_T35A_B2_HARD_GATE_FAIL=1`；宿主二进制含变异 SHA `a44644f277cbb32e2e40313b355a9166cf94cb74f1fdce68105a9b6800be38f6`，C 库为干净 `6c800e8e…`。恢复方式：仅从备份 `Copy-Item` 恢复 `ldisc.rs`（未用 `git checkout -- .`），恢复后 SHA `90875a8cb95645eebca085ceb2568991eb24ef28e3baf7ec368d0d8fae8eba9d`。
2. **变异 2（有效）**：仅改 `tools/zd-sv/zd_sv.c`，将 `VMIN/VTIME` 读取替换为 `vmin=1; vtime=0`。变异源 SHA-256：`cb3b25503e91f893440da6b240bf4b45bbec1bc95e6f998ae91bea1eaa2c233d`。为保证单文件有效，先更新 `ldisc.rs` 时间戳迫使 cargo 重编并核验新构建宿主 SHA 回到干净 `d72ef3e3…`；第一次因恢复的 Rust 源 mtime 较旧导致 cargo 复用变异 1 宿主的运行作废（目录 `%TEMP%\zd_vseat_t35a_b2_mut2_invalid_stale_host_out`，不引用）。修正后 App 域结果（`%TEMP%\zd_vseat_t35a_b2_mut2_red_out`）：宿主 `arm64/zd_vseat_host` SHA `d72ef3e3ff32af8c5c85995a9d7f762a330009bdeb4a6f9d1a006f21b2c53f10`（干净）、`arm64/libzd_sv.so` SHA `016f8ebf274eb16964747e62dcb07e9af0c5d4fe906cb4e9182d9950d329da32`（变异）；`failed_cases=1`，仅 `b2_vmin_vtime=FAIL`（5 个断言失败：`m2t0_waits_for_min`、`m2t0_two_bytes`、`m0t1_timeout_zero`、`m0t1_timeout_not_huge`、`m2t2_partial`），其余 10 项 B2 全 PASS（含 TUI watch/less），`ZD_VSEAT_T35A_B2_FAIL=1`、缺少 `ZD_VSEAT_T35A_B2_OK`、两硬门均 `_FAIL=1`。恢复方式：仅从备份 `Copy-Item` 恢复 `zd_sv.c` 并更新时间戳（未用 `git checkout -- .`），SHA 回到 `5f5f37c72c1af12013c76d6cd3649dd5cfba449ca3c79342e486d9a9dcadd311`。
3. **恢复后最终绿**：最终干净重跑产物 `arm64/zd_vseat_host` SHA `d72ef3e3…`、`arm64/libzd_sv.so` SHA `6c800e8e…`，与基线绿证据一致；全部 22 项与新硬门通过。最终源码 9 文件 SHA 见 §9，与恢复前工作树一致。

## 7. 未做／未验边界与明确口径

- 不要求完整 POSIX termios；未做的字段/语义：VSTART/VSTOP/IXON/IXOFF 流控语义（生产 PTY 已关闭 IXON/IXOFF）、VEOL/VEOL2、PARMRK/ISTRIP/INLCR/IGNCR、波特率/CSIZE/PARENB 等硬件位只经结构往返不解释、`tcflow`/完整 `tcflush` 细节（仅保留既有 flush seq），未实现的不伪造。
- 未接入生产 `zd_pty`/`zd_session`/`zd_proot`/生产 APK、未接 `zd_vt`、未做 guest 侧 Rust 化、未做多 seat/多窗口、未做真实 Android 屏幕 resize 生产接线、未做 T35 D、四臂性能、16KB/x86_64 运行时。
- guest 缺 vim/htop/tmux 等，`top` 因 `/proc` 未挂载未验；`watch`/`less` 为等价全屏程序验证。未联网装包。
- x86_64 仅做构建产物编译检查（`x86_64/libzd_sv.so`、`x86_64/libzd_sv_vseat_test` 生成），未在 x86_64 运行时验证；aarch64 NDK r27 构建并真机运行通过。
- 多 seat/多窗口审计结论为“当前不依赖、可后补、无需另立冻结前单”，本批未实现多 seat。

## 8. 构建产物与证据哈希（size bytes / SHA-256）

最终干净 App 域证据目录 `C:\Users\guoli\AppData\Local\Temp\zd_vseat_t35a_b2_final_out`：

| 文件 | size | SHA-256 |
|---|---:|---|
| `app_result.txt` | 37657 | `720d268d041499ece8dec434ece8eddc42ce52052e275932b19dfec6ad3f8691` |
| `run_probe.log` | 41596 | `7bdecbb9e15cfae9d6978cc8c37635a7b0d10fd20722db3f8ecb7ea81e2e1851` |
| `gates_final.log` | 4252 | `8029b8ac0d468448b9108f982055c23b7006923faf52a18b3fa90edf5a2930f8` |
| `zdsv-probe.apk` | 660240 | `70554eecfdaa8a386cfb79178b0cc2ab26359452fe49b3f79d50de8b9d2d5798` |
| `arm64/libzd_sv.so` | 112272 | `6c800e8e5e6ed12e678c0a853a7fef4b328524a49a6c342d0d62344ff331be42` |
| `arm64/zd_vseat_host` | 479872 | `d72ef3e3ff32af8c5c85995a9d7f762a330009bdeb4a6f9d1a006f21b2c53f10` |
| `arm64/zd_sv_vseat_test` | 450088 | `47a3672162ab526bb8841f8ceb49b38df518d4c7becb5dbf6f5f5e7c92ffd8c1` |
| `arm64/libzd_sv_launch.so` | 6496 | `3cfd74ade24d24f674eafe8980ead8c494251726526c61f547f812622e4edf4a` |
| `x86_64/libzd_sv.so` | 5840 | `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2` |
| `x86_64/zd_sv_vseat_test` | 452496 | `8df303cac9b0c5d0443710a605249e8c515e809a747ac20ce38e6d3c627ebfe1` |

变异证据：
- 变异 1 目录 `C:\Users\guoli\AppData\Local\Temp\zd_vseat_t35a_b2_mut1_red_out`：`app_result.txt` 38260B SHA `f9ad7b9555eff3710ff2689d5f33ee8141c250f43ab3c4c1ca0b41d7d67496db`；`run_probe.log` SHA `5cb1e58b186f2626d7913c2cf754df8368897738bba98537e62a214be22f12dd`；`arm64/zd_vseat_host` 479872B SHA `a44644f277cbb32e2e40313b355a9166cf94cb74f1fdce68105a9b6800be38f6`；`arm64/libzd_sv.so` SHA `6c800e8e5e6ed12e678c0a853a7fef4b328524a49a6c342d0d62344ff331be42`。
- 变异 2 有效目录 `C:\Users\guoli\AppData\Local\Temp\zd_vseat_t35a_b2_mut2_red_out`：`app_result.txt` 38064B SHA `bb958c43e05b93cef37709de85dfa7fbe8b393bbe123217e93717a45b195a8a9`；`run_probe.log` 42046B SHA `47cba37bd238fe88f3f9290ad65bcf91b54412fac0df5e66160db818e3e3ef50`；`arm64/zd_vseat_host` 479872B SHA `d72ef3e3ff32af8c5c85995a9d7f762a330009bdeb4a6f9d1a006f21b2c53f10`；`arm64/libzd_sv.so` 111952B SHA `016f8ebf274eb16964747e62dcb07e9af0c5d4fe906cb4e9182d9950d329da32`。
- 作废不引用：`%TEMP%\zd_vseat_t35a_b2_mut2_invalid_stale_host_out`（旧宿主缓存导致的双变异混淆尝试）；旧第一批证据目录未覆盖。

## 9. 静态门禁、Rust 测试与最终源码 SHA

- `cargo fmt --check`：RC=0；`cargo test --locked --offline`：**20 passed / 0 failed**（满足 ≥17）；`cargo clippy --all-targets -- -D warnings`：RC=0；`cargo check --target aarch64-linux-android --locked --offline`：RC=0。日志见 `final_out/gates_final.log`（Windows 上并发/增量缓存出现 1 条 `error copying object file ... os error 32` 的 cargo 增量警告，不改变退出码与 20/20 测试结果，已留档原样）。
- `bash tools/zd-sv/check-declarations.sh`：`ZD_SV_DECLARATIONS_OK files=35`（RC=0）；`bash -n tools/zd-sv/probe/run-probe.sh`：`BASH_N_OK=1`；`python3 tools/check-security-gates.py`：通过（RC=0）；`git diff --check`：RC=0。
- 最终源码（9 个修改文件）SHA-256：
  - `tools/zd-sv/zd_vseat_seat.h`: `e069a48bb566eb018b03a3e7ff21d9c2a117aa374194fdf77dbdde7cfae8d586`
  - `tools/zd-sv/vseat-host/src/seat.rs`: `031391cdb9e60f49a899a426ca32f350ebeb6e685a54ce12114455561d51fa57`
  - `tools/zd-sv/vseat-host/src/ldisc.rs`: `90875a8cb95645eebca085ceb2568991eb24ef28e3baf7ec368d0d8fae8eba9d`
  - `tools/zd-sv/vseat-host/src/unix.rs`: `418593be4555d80dabaf757df9456295855e36aa5be133de4862c1b9ad1330ec`
  - `tools/zd-sv/zd_sv.c`: `5f5f37c72c1af12013c76d6cd3649dd5cfba449ca3c79342e486d9a9dcadd311`
  - `tools/zd-sv/smoke-vseat.c`: `1a67c671d47bc69a4a34eada99f13f64558f2b9bbeafb98e3b005fc484d38bf9`
  - `tools/zd-sv/vseat-host/src/suite.rs`: `882971b4a91e2512aeb3acd3a79972be0f3ed52bb4d531ba562e29ca56f90009`
  - `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`: `f8ca61d73749a95eaf1b0dc2257a3c8e2b98df45fe2589ee8354bc85c2820299`
  - `tools/zd-sv/probe/run-probe.sh`: `c00f5e395ef01c098ebc5662bcf5accd1af8a38a368e6d6fb9120fcbb250d164`

## 10. 旧名核对与工作树边界

- 本单指定的 4 组历史旧标识（含大小写/路径变体）对 9 个修改文件以及本报告执行 `git grep -n -E` 核对：**计数 0**；全工作树 tracked 文件仅第一批历史报告保留 3 行旧分支/worktree 路径（按命名口径作为历史引用保留），其余为 0。新代码、测试名、硬门名、二进制名、证据目录统一使用 `zd_vseat`／`ZD_VSEAT_*`／`vseat-host`／`zd_vseat_host`；`zd_sv`／`libzd_sv.so`／`ZD_SV_*` 作为虚径历史技术名保留未改。
- `git status --short` 仅含 9 个修改文件 + 本报告；未夹带目标目录、日志或他人 WIP；未触碰第一批旧工作树/旧分支、冻结对象、契约文档、账本、jniLibs、zd_proot、生产 APK/版本；仅本地提交，不 push、不合 main、不建 tag。

---

## 11. 蓝总管验收附记（2026-12-29）

- **验收结论：通过**（本批候选开发）。独立复跑：`cargo fmt --check`、`cargo test --locked --offline`（20 passed / 0 failed）、`cargo clippy --all-targets --locked --offline -- -D warnings`、`cargo check --target aarch64-linux-android --locked --offline`、`tools/zd-sv/check-declarations.sh`（`files=35`）、`bash -n tools/zd-sv/probe/run-probe.sh`、`python3 tools/check-security-gates.py`、`git diff --check 7a80a6c..HEAD` 均通过。真机证据、两轮变异记录、构建产物与源码 SHA-256 与交付报告逐项一致；最终 22/22 用例、28 项原虚径固定门、11 项 B2 分类门及总门全部命中。
- **报告校正**：原 §10 写“全工作树 tracked 文件同样 0”不准确；全工作树中仅第一批历史报告保留 3 行旧分支/worktree 路径（按命名口径属于允许保留的历史引用）。本批 9 个修改文件、本报告、新代码/测试/标记/证据目录为 0。已在本节上方与 §10 更正；本附记及校改仅动本报告，不改实现、源码、证据或结论，原交付提交 `50e7b1f` 的源码与证据仍然有效。
