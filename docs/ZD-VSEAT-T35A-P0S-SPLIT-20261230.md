DONE

# 证道·虚席 T35 A P0-5 split 双 pane／双 seat 最小包报告（2026-12-30）

## 1. 结论与交付边界

- **结论：DONE**。本单完成 parity P0 非阻断欠账收口（reaper 线程创建失败回收 leader 与历史表述订正）和 P0-5 主目标：host 侧双 pane／双 seat 最小包（主 pane ＋ 最多一个 split）、独立生命周期/路由、双 pane 行为回归、App 域双 seat 证据与单文件变异红绿闭环。
- **基线**：本地 `proto/zd-sv` 最新提交 `016e825d85fd9de00875b0371f1560a63cdeac5c`（batch1–4 ＋ parity P0，parity P0 已由作者之外独立 reviewer 复审通过、阻断 0 项）。
- **工作树／分支**：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-t35a-p0s-split`／`feat/zd-vseat-t35a-p0s-split-20261230`。
- **提交链（仅本地）**：
  - `016e825d85fd9de00875b0371f1560a63cdeac5c` 基线
  - `4475117b0815f55ea67e06a8460428c2c03e5a0e` `fix(vseat): reap leader when reaper thread spawn fails`（前置欠账，独立提交）
  - `cf1b0df0e9943f5366fa1799c1ef63a5f91707b1` `feat(vseat): add T35A P0-S split dual pane minimum package`（P0-S 实现、探针、契约；8 files, +1451/-13）
  - 本报告所在提交为最终 HEAD（见交付回报）。
- **保存边界**：`accept/20261228/zd-sv-contract^{}` 仍为 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`；未改 `docs/ZD-SV-CONTRACT.md`、冻结 tag、历史报告读数/旧证据目录；未 push、merge、打 tag、冻结；未触碰主 checkout 既有 10 个脏项、`wt-zd-vpath-p0-identity`、`wt-zd-vpath-p0-proc`、`wt-zd-vpath-proot-audit`、`wt-zd-vseat-pty-audit` 等其它工作树，也未处理 `wt-zd-vseat-p0-review` 空目录。
- **证据等级与声明**：本单成果仍是**候选、未冻结**，仅 host 候选能力与 App 域 **E3** 证据；**不是生产接入、不是 E4、不是内核 PTY 等价**；生产准入 **NO-GO 不变**。`restart_pane` 未实现，P0-5 不写成生产 pane 语义全闭合。

## 2. 前置欠账修复与订正证据（提交 `4475117`）

### 2.1 reaper 线程创建失败回收 leader

- 原缺陷：`tools/zd-sv/vseat-host/src/unix.rs:883-897` 把 `child` move 进 `thread::Builder::spawn` 闭包；reaper 线程创建失败时父进程无法 `wait()` 回收 leader，leader 会以僵尸存在到 host 退出。
- 修复：
  - `Child` 改由 `Arc<Mutex<Option<Child>>>` 保存；`thread::Builder::spawn` 失败时父进程仍可 `take()` 出 `Child`，调用 `signal_guest_session_kill`、关闭 master、对 orphan/leader `kill()`＋`wait()` 回收、join diag/reader 线程，并兜底 `sweep_guest_session(..., 500ms)`。
  - 新增 `SpawnMode::ReaperThreadFail` 与 `Session::spawn_with_reaper_thread_failure(cfg, mirror_stdout)` 失败注入。
  - **测试边界（明确）**：失败注入发生在 `thread::Builder::spawn` 调用边界，不通过耗尽 OS 线程资源制造真实 `EAGAIN`；但走真实 fork/exec guest（`/system/bin/sh -c "sleep 30"`，非 Android 为 `/bin/sh`）、真实 zombie 检查与真实组清理路径。
  - 新增回归 `unix::tests::reaper_spawn_failure_kills_and_reaps_leader_no_zombie`：断言返回注入错误，并检查 `/proc/<pid>/stat` 下自身僵尸子进程数未增加。
- 现有 parity P0 回归保持：正常退出、leader 异常退出、Drop/shutdown、canary 存活、组内清理、非零退出；最终 arm64 真机 45 项 host 测试全绿（含 `p0s_split_close_group_lifecycle` 中的失败注入无僵尸断言与分组清理断言）。

### 2.2 历史表述订正（保留原读数）

- `docs/ZD-VSEAT-PARITY-P0-20261229.md:52/:55` 追加“订正说明 2026-12-30，P0-5 前置欠账”：保留原始读数，明确原“reaper 线程创建失败……回收”与“失败路径覆盖”表述不准确，已由 `4475117` 修复并补失败注入测试。
- `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md` 相应位置同步追加订正说明；不修改其他历史内容与冻结状态。

## 3. P0-5 split 双 pane／双 seat 设计、独立性与生命周期

### 3.1 Host API 与数据结构（`tools/zd-sv/vseat-host/src/panes.rs`）

- 常量：`MAX_PANES = 2`、`MAIN_PANE_ID = 1`。
- 类型：`PaneId(u32)`（`PaneId::MAIN`）、`PaneExit { code, signal }`、`PaneError::{PaneNotFound, DuplicatePaneId, CapacityExceeded, CannotCloseMain, Backend(i32)}`、`PaneSpawnSpec { pane_id, rows, cols }`、`PaneSnapshot { id, focused, alive, exit, rows, cols, guest_pid }`。
- `PaneBackend` trait：`spawn`、`feed`、`resize`、`output_bytes`、`take_output`、`exit_status`、`wait_exit`、`is_alive`、`shutdown`、`guest_pid`；真实实现为 `unix.rs` 的 `impl PaneBackend for Session`，单测使用 `FakePane` 行为夹具。
- `PaneManager<B: PaneBackend>`：
  - `new(config, rows, cols)` 创建主 pane（`PaneId(1)`，焦点 main）；
  - `split_pane(rows, cols)` 创建第二 pane（容量上限前检查；ID 单调递增且关闭后不复用；成功后焦点移至 split；失败不增 ID、不改变主 pane/焦点）；
  - `focus_pane(id)`；`close_pane(id)`（仅可关 split，关主 pane 返回 `CannotCloseMain`；关闭后焦点回 main；关闭/非法/不存在 ID 返回 `PaneNotFound`）；
  - `pane(id)`/`pane_mut(id)`；`snapshot(id)`；`write_input(id, bytes)`；`resize_pane(id, rows, cols)`；`take_output`/`try_take_output`/`output_bytes`/`wait_output_contains`；`wait_exit(id, timeout)`；
  - `shutdown()` 幂等关闭全部 pane 并清空焦点，`Drop` 调用。
- 失败语义：非法/越界/重复/已关闭 pane、容量超限、主 pane 关闭、spawn 后端错误均返回确定 `PaneError`，不伪造成功。

### 3.2 独立性与共享边界

- 每个 pane 拥有独立 `unix::Session`：各自 spawn 独立 guest（各自 `setsid`/session/进程组）、独立 `UnixStream::pair()` 主从端、独立 memfd seat 共享页（base `seat_file` 追加 `.pane<id>`；空 base 用 `zd_vseat_pane<id>.bin`）、独立 line discipline/termios/winsize/fg_pgid、独立 `OutputQueue`（256 KiB 有界）、独立 reader/diag/reaper 与 `shutdown` 生命周期。
- `PaneManager` 仅保存可安全共享的进程内元数据：config 克隆、pane 列表、焦点、`next_id`、per-pane 几何；不共享 termios、行缓冲、输出队列、EOF/flush 状态、seat 页或进程组清理状态。
- 每 pane 仍是独立 `ZDVSEAT1` 共享页；seat ABI、`zd_sv.c`/`libzd_sv.so` guest trap 协议未改；双 pane 仅存在于 host 侧候选适配层。`PROVENANCE.md`/第三方清单无变更（无第三方依赖或预编二进制改动）。

### 3.3 生命周期与隔离矩阵（P0-S 已验范围）

| 场景 | 语义 | 证据 |
|---|---|---|
| 创建主 pane | ID 1，独立 guest/seat 页，焦点 main | `p0s_split_dual_seat_isolation`；`two_panes_have_independent_input_output_and_geometry` |
| 创建 split | 最多 1 个，独立 guest/进程组/socketpair/seat 页/ldisc/termios/输出队列；焦点移到 split | 同上；`p0s_split_close_group_lifecycle` |
| 独立 I/O | 按 pane 路由，无 token 串输入/串输出；非焦点 split 仍可按 ID 输入 | `p0s_split_dual_seat_isolation`；`fake_config_is_not_shared_between_manager_and_panes` |
| per-pane resize/termios | main resize 30x90 不影响 split 12x100；split `ECHO_OFF` 不影响 main | `p0s_split_dual_seat_isolation` |
| focus | `focus_pane` 更新 focused 标志与 snapshot；非法 ID 失败 | `p0s_split_dual_seat_isolation`、`p0s_split_invalid_ops_fail_closed` |
| 关闭 split | 只关闭该 session/进程组；主 pane 与其后台子进程存活；焦点回 main；再次 split 得新 ID 且不复用 | `p0s_split_close_group_lifecycle`；`close_split_keeps_main_alive_and_cleans_only_split` |
| split 异常退出 | split leader SIGKILL 后状态信号 9；split leader/后台子进程回收；主 pane 与主后台子进程存活 | `p0s_split_close_group_lifecycle` |
| 关闭主 pane | `CannotCloseMain`，现场不变 | `p0s_split_invalid_ops_fail_closed`；`invalid_ids_capacity_and_main_close_fail_closed` |
| shutdown/Drop | 清理全部 pane 与各自会话组并 join；幂等；无残留 pane/焦点 | `p0s_split_close_group_lifecycle`；`manager_shutdown_and_drop_clean_all_panes_idempotently` |
| 非法/越界/已关闭 | focus/input/resize/take/snapshot/close 均 `PaneNotFound`；第三 pane `CapacityExceeded`；spawn 失败保留主 pane/焦点 | `p0s_split_invalid_ops_fail_closed`；`split_spawn_failure_keeps_main_and_focus_intact` |
| 前置 reaper 失败注入 | 注入 `Builder::spawn` 失败仍组清理并 kill/reap leader，无新增僵尸子进程 | `unix::tests::reaper_spawn_failure_kills_and_reaps_leader_no_zombie`；`p0s_split_close_group_lifecycle` |
| `restart_pane` | **NOT_DONE**（未实现；后续单另立） | 契约 §9.3 |

## 4. 改动文件、契约更新与测试清单

### 4.1 改动文件

- 新增：`tools/zd-sv/vseat-host/src/panes.rs`（685 行，`PaneManager`/`PaneBackend` 与 7 项行为单测）。
- 修改：
  - `tools/zd-sv/vseat-host/src/lib.rs`（导出 `pub mod panes;`）
  - `tools/zd-sv/vseat-host/src/unix.rs`（前置提交：reaper 失败回收与注入；P0-S：`PaneBackend for Session`，独立 `.pane<id>` seat 文件、per-pane resize）
  - `tools/zd-sv/vseat-host/src/suite.rs`（新增 3 项 `p0s_*` App 域用例与断言，接入 `Suite::run()`）
  - `tools/zd-sv/smoke-vseat.c`（`p0s-pane` 交互 helper：PING/SIZE/ECHO/SPAWN_BG/KILL_SELF/EXIT0/QUIT）
  - `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`（新增 `--ZD_VSEAT_T35A_P0S_SPLIT--` 段、marker 与硬门）
  - `tools/zd-sv/probe/run-probe.sh`（marker 列表追加 5 个 P0-S 标记）
  - `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`（候选契约追加 P0-5，仍候选未冻结）
- 前置提交另修改：`docs/ZD-VSEAT-PARITY-P0-20261229.md`（保留原读数的订正说明）。

### 4.2 候选契约更新（仍候选、未冻结）

- 标题/状态/正文 §2 增加“双 pane／双 seat 最小包（P0-5）”模块边界说明；§4.3 评测表新增 P0-S 行并更新多 pane/多窗口边界；§4.4 边界清单同步；§7 非目标区分 P0-S 已做最小包与未做的多窗口/超过 2 pane/`restart_pane`；§8 补 P0-S 证据摘要；新增 §9 详述 API、独立 backend、共享页/模块边界、生命周期矩阵、NOT_DONE。
- 契约明确保持：候选未冻结；共享页 ABI 不变（每 pane 独立一页）；模块边界仅在 host 侧候选层；未改生产 `rust/`、`zd_vt`、`zd_proot`、`zd_sv.c` 或冻结对象。

### 4.3 Host Rust 测试逐项结果

Windows `cargo fmt --check`（rc=0）、`cargo test --locked --offline`（rc=0，**40 passed / 0 failed**：既有 33 ＋ 新增 7）、`cargo clippy --all-targets --locked --offline -- -D warnings`（rc=0，无告警）。

**既有 33 项（逐项 PASS）**：

- `ldisc::tests`（18）：`canonical_icrnl_maps_cr_to_newline`、`canonical_line_edit_and_erase_echo`、`canonical_waits_until_newline`、`echo_flags_change_observable_editing`、`echo_off_suppresses_echo`、`flush_seq_drops_pending_canonical_line`、`helpers_are_const_consistent`、`isig_off_passes_ctrl_c_as_byte`、`iutf8_off_keeps_legacy_byte_erase_and_vwerase_word_utf8`、`iutf8_verase_erases_whole_codepoint_not_bytes_or_graphemes`、`iutf8_vkill_echo_counts_codepoints_and_default_flow_flags_off`、`onlcr_output_translation_no_duplicate_cr`、`raw_mode_passes_bytes_immediately`、`veof_empty_buffer_publishes_eof_event`、`veof_submits_partial_line_without_newline`、`vintr_sends_sigint_and_clears_line`、`vkill_werase_reprint_and_iexten_gate`、`vquit_and_vsusp_emit_signals_and_echo`
- `output::tests`（9）：`blocked_take_wakes_on_push_and_eof`、`clear_drops_buffered_bytes_but_keeps_eof_semantics`、`default_cap_is_256_kib_and_bounded`、`eof_drains_remaining_then_reports_eof`、`keeps_latest_bytes_when_over_cap`、`repeating_small_pushes_stay_within_cap`、`single_push_larger_than_cap_keeps_tail`、`take_respects_max_and_preserves_order`、`timeout_returns_timeout_when_empty`
- `seat::tests`（6）：`bootstrap_fd_and_env_contract`、`default_termios_matches_production_iutf8_and_flow_flags`、`layout_offsets_match_c_header`、`page_rejects_bad_magic_or_version`、`page_roundtrip_preserves_state`、`termios_roundtrip_has_kernel_abi_shape`

**新增 7 项（逐项 PASS）**：

- `panes::tests::close_split_keeps_main_alive_and_cleans_only_split`
- `panes::tests::fake_config_is_not_shared_between_manager_and_panes`
- `panes::tests::invalid_ids_capacity_and_main_close_fail_closed`
- `panes::tests::manager_shutdown_and_drop_clean_all_panes_idempotently`
- `panes::tests::split_spawn_failure_keeps_main_and_focus_intact`
- `panes::tests::two_panes_have_independent_input_output_and_geometry`
- `panes::tests::wait_exit_and_exit_query_are_per_pane`

**Android arm64 追加 Unix-only 5 项（在真机实跑 PASS）**：

- `unix::tests::bump_eof_seq_propagates_write_failure`
- `unix::tests::canary_is_alive_reaps_zombie_as_dead`
- `unix::tests::describe_exit_handles_signal_encoding`
- `unix::tests::reaper_spawn_failure_kills_and_reaps_leader_no_zombie`（本单新增）
- `unix::tests::seqlock_concurrent_writer_reader_never_torn`

## 5. 静态／主机／Android arm64／App 域／变异读数与日志 SHA

### 5.1 静态门禁

- `bash tools/zd-sv/check-declarations.sh`：`ZD_SV_DECLARATIONS_OK files=37`，rc=0。
- `bash -n tools/zd-sv/probe/run-probe.sh`、`bash -n tools/zd-sv/probe/build-probe.sh`：通过，rc=0。
- `python tools/check-security-gates.py`：`[通过] 安全门禁：Manifest 导出面、原生产物来源、Kotlin 宿主边界、密钥与 CI 权限全部通过`，rc=0。
- `git diff --check`：rc=0（提交前 `git diff --cached --check` 亦 rc=0，包含新增 `panes.rs`）。

### 5.2 Android arm64 构建与真机 host 单测

- 构建环境：独立 `CARGO_TARGET_DIR=C:\Users\guoli\AppData\Local\Temp\zd_vseat_p0s_target`，NDK r27 `27.2.12479018`，linker `aarch64-linux-android35-clang.cmd`。
- `cargo check --target aarch64-linux-android --locked --offline`：rc=0，无告警。
- `cargo test --lib --target aarch64-linux-android --no-run --locked --offline`：rc=0，输出 `zd_vseat_host-2a46d1262f3ddb58`。
- 测试二进制：size=10045792，SHA-256 `7C620C02932639A5BD48D596A4873BC8BA14121C855699491806BD646A1C4BC0`。
- 真机：`PGT-AN10`，Android page_size=4096，推送 `/data/local/tmp/zd_vseat_p0s_host_test` 后 `--test-threads=1` 实跑：**45 passed / 0 failed**，rc=0（0.32s）；结束后已 `rm -f` 远端测试文件。

### 5.3 App 域官方探针（全新输出目录、先基线后最终）

- **基线（016e825，未含本单改动）**：源码归档构建输出 `%TEMP%\zd_vseat_t35a_p0s_baseline_probe_out2`，有效读数：`app_result.txt` size=40905，SHA-256 `87630EF4287ECF03D25EB705F7984BFAE883180D67278970F0B3026CFC73C9D1`；46 个 `ZD_VSEAT_CASE` 全 PASS、0 FAIL，`ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`。构建产物：`libzd_sv.so` SHA-256 `E45FE63E2B72804E732CABEB49B845251B143DB783B2FA09601ECD016866FF23`；`zd_vseat_host` `2CE157E9A3B93CC7857498B900B8F5AC03D426DC64C6E54D0C412E59C6589ED4`；`zd_sv_vseat_test` `5874F073CD1486782EE430412D7192261139E74146CE48D082E666F9A3C23D59`；`zdsv-probe.apk` SHA-256 `3D3C1B431E496BF5A286D554E62E836BE5FFCD77AE4BB378AB4914ABFF879A28`，size=717584。
  - 透明记录：首次基线尝试因设备残留旧 APK（418497 字节、含 `IDENTITY_FAKE`，不是 016e825 源码构建的 717584 字节 APK）失败，该次输出不作为基线读数；手动 `adb install -r` 重装 016e825 构建的 717584 字节 APK 后重跑取得上述有效 46/46 读数。基线主机轮询 wrapper 在等待期间因工具超时退出，设备端完成并由 `exec-out run-as` 取回完整结果；基线日志 `%TEMP%\zd_vseat_t35a_p0s_baseline_probe2.log` SHA-256 `E24D03C11ABF4F7D99E2B717F2E2BDEA8FE1EA738B955D448A564877F17611C7`（只记录到轮询阶段，完整读数以上述 `app_result.txt` 为准），不以未跑完的日志冒充完整日志。
- **最终（P0-S 代码，提交前工作树与提交后源码一致）**：全新输出目录 `%TEMP%\zd_vseat_t35a_p0s_final_probe_out3`；运行前确认设备无 `zdsvprobe`/`libzd_vseat_host` 进程；结果：**49 个 `ZD_VSEAT_CASE` 全 PASS、0 FAIL**（保留原有 46 项 ＋ 新增 3 项 `p0s_*`），`ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_OK`、`ZD_VSEAT_T35A_P0S_SPLIT_OK`、`ZD_VSEAT_T35A_P0S_SPLIT_HARD_GATE_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
  - `app_result.txt`：size=41095，SHA-256 `FB851A32EE692255BF77786DC2AE016B1698F19846AA9EEA3E07DA1100134760`。
  - 探针日志：`%TEMP%\zd_vseat_t35a_p0s_final_probe3.log`，size=75915，SHA-256 `37C0B0A2A72D27C2E3E9A7AC852130F514185DE0CE28B18D4BEB0712C5633BD2`。
  - 构建产物：`zdsv-probe.apk` size=729872，SHA-256 `52D2795F76495B07D1A7528BAB779CEE5548AFDCC544B5F39F417C9581D15695`；`libzd_sv.so` SHA-256 `E45FE63E2B72804E732CABEB49B845251B143DB783B2FA09601ECD016866FF23`；`zd_vseat_host` size=633952，SHA-256 `8DDAE8B55B115E50C3571EBC748F2EE4812E1CEF3247AA04CDB2CE22D36244C3`；`zd_sv_vseat_test` size=487560，SHA-256 `D9CEB7A8F8EE8226C9E198C6831F269B157E3CE4B656E278380138A1B714045E`。
  - 新增 3 项用例：`p0s_split_dual_seat_isolation=PASS`（marker `ZD_VSEAT_P0S_SPLIT_ISOLATION_OK`）、`p0s_split_close_group_lifecycle=PASS`（marker `ZD_VSEAT_P0S_SPLIT_LIFECYCLE_OK`）、`p0s_split_invalid_ops_fail_closed=PASS`（marker `ZD_VSEAT_P0S_SPLIT_ERRORS_OK`）。
  - 透明记录：中间一次最终探针（`...final_probe_out`）仅因测试夹具 `p0s_split_invalid_ops_fail_closed:main_spawn_failure_is_error` 用“缺失 guest_path”未触发 host `Command::spawn` 失败而红（其余 48 项与两项 P0-S 隔离/生命周期已绿）；已把夹具改为把 host 侧 `launcher` 指向不存在路径并提交，重跑上述 `out3` 得到 49/49 全绿。该中间失败不是产品路径回归，最终读数以 `out3` 为准。
  - 结束后执行 `am force-stop com.example.zdsvprobe` 并确认 `pidof com.example.zdsvprobe` 及进程列表无残留。

### 5.4 单文件变异红绿闭环

- 目标文件：`tools/zd-sv/vseat-host/src/panes.rs`（新增双 pane 关键逻辑）。
- 原始 SHA-256：`66AB11D120FB0EE47C27E0E25C7C5D41A58E2C7C00EA1E9C0F75B9BE1235D212`（备份于 `%TEMP%\panes.rs.p0s.orig`）。
- 变异：仅在 `close_pane()` 中、移除 split 前加入对全部 pane 调 `shutdown()`（模拟“关闭 split 误杀主 pane”），单文件修改后 SHA-256 `57E3B019B608C754563BCEA859C9CB04C5E798719D79D094E981E6F569B28EBD`。
- 变异结果：`cargo test --locked --offline panes::tests::close_split_keeps_main_alive_and_cleans_only_split` **FAILED**，rc=101，断言 `panes.rs:549:9: assertion failed: m.snapshot(PaneId::MAIN).unwrap().alive`（新回归红）。
- 恢复：仅从 `%TEMP%\panes.rs.p0s.orig` 复制恢复 `panes.rs` 单文件，未使用 `git checkout -- .`/`git reset --hard`；恢复后 SHA-256 复核仍为 `66AB11D120FB0EE47C27E0E25C7C5D41A58E2C7C00EA1E9C0F75B9BE1235D212`；touch 更新时间戳后重编，`cargo test --locked --offline` **40 passed / 0 failed**，rc=0（重编转绿）。

## 6. 残余风险、明确 NOT_DONE 与准入声明

- **P0-5 NOT_DONE**：`restart_pane` 未实现（未做关闭后同 ID 重启/重建语义，当前 `split_pane` 分配新单调 ID）；真实 App 屏幕 resize 生产接线、`zd_vt`/生产 `SessionHost`/JNI/`SessionManager`/`TerminalSession`/APK 接入与 E4 未做；多窗口、多用户、超过 2 个 pane 未做。
- **明确不做/未验证**：完整 165 行 POSIX 矩阵、packet/modem/termios2、16KB/x86_64 运行时、性能基线/背压、并发 EOF ack 竞争、安全沙箱；HF/屹川默认参数/门槛/门控/胶质/血管未触碰。
- **残余风险**：双 pane 仅 App 域官方探针（E3）与 host 单测证明当前平台路径；组清理/信号归属仍依赖 `/proc` 与当前 Android App 域环境，SELinux/其他 ROM 未验证；`restart_pane` 缺失意味着生产 pane 重启语义仍需后续单收口；不把 P0-5 写成全闭合。
- **准入声明**：本单仅本地提交的候选实现与证据；不接生产、不做 E4、不改冻结契约/tag；生产准入 **NO-GO 不变**，不得宣称可替换 proot 或内核 PTY 等价。