DONE

# 证道·虚席 T35 A P0-5 复审收尾 ＋ `restart_pane` 补齐单报告（2026-12-30）

## 1. 结论与交付边界

- **结论：DONE**。本单在独立工作树完成 P0-5 独立复审 6 类非阻断边界收口（关闭态守卫、`try_take_output` 显式语义、`next_id` 溢出顺序、resize 一致性、测试/报告 nit）与生产 `SessionHost::restart_pane` 的候选 host 语义补齐（`PaneCommand`/`PaneSpawnInfo`/`PaneManager::restart_pane`、真实 Session 重建与失败重试），并补齐 host 单测、arm64 设备单测、官方 App 域探针、单文件变异红绿闭环与候选契约 §9.4 更新。
- **基线**：本地 `proto/zd-sv` ＝ `e893b0b20245f3861b1db64ef849f4ad5422754a`（含 batch1–4、parity P0、P0-5 split 双 pane/reaper 欠账；P0-5 已由作者之外独立 reviewer 复审通过、阻断 0 项）。开工核对 `proto/zd-sv` HEAD 与工作树状态，未使用冻结基线 `d5e7ffc` 旧树。
- **工作树／分支**：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-t35a-p0s-closeout`／`feat/zd-vseat-t35a-p0s-closeout-20261230`。
- **提交链（仅本地）**：
  - `e893b0b20245f3861b1db64ef849f4ad5422754a` 基线
  - `b362609d5c7cdcc0e5f7c553f838a36c3c4c57fa` `feat(vseat): close P0-S review items and add candidate restart_pane`（7 个文件，+1240/-60）
  - 本报告所在提交为最终 HEAD（见交付回报）；最终工作树 clean。
- **保护边界**：`accept/20261228/zd-sv-contract^{}` 仍为 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`；`proto/zd-sv` 仍 `e893b0b`；未改 `docs/ZD-SV-CONTRACT.md`、冻结 tag、历史报告读数/旧证据目录；未 push、merge、打 tag、冻结、删任何树/分支；未触碰主 checkout 既有脏项（`M docs/FEATURE-LEDGER.md` ＋ 9 个 untracked）及 `wt-zd-vpath-p0-argv`（P0-4 工作中）、`wt-zd-vpath-p0-proc`、`wt-zd-vpath-p0-identity`、`wt-zd-vpath-proot-audit`、`wt-zd-vseat-pty-audit`、`wt-zd-vseat-p0s-review` 空残留目录。
- **证据等级与声明**：本单仍是**候选、未冻结**，仅 host 候选能力与 App 域 **E3** 证据；**不是生产接入、不是 E4、不是内核 PTY 等价**；生产准入 **NO-GO 不变**；交蓝总管复验后仍需作者之外独立 reviewer 复审，本报告不自称独立复审通过。

## 2. 任务 A：P0-5 复审非阻断项收口

### A1. `PaneManager` 关闭态

- 在 `PaneError` 增加 `ManagerClosed`（`pane manager closed`）；`split_pane` 与 `restart_pane` 首部检查 `self.shutdown_done`，shutdown 后返回 `Err(PaneError::ManagerClosed)`，不 spawn、不改 pane 列表/焦点/`next_id`；`shutdown()` 保持幂等。
- 测试：
  - host `panes::tests::shutdown_rejects_new_split_and_restart_without_spawning`：shutdown 成功后检查 pane_count=0/focused=None、重复 shutdown 幂等、shutdown 后 split 与 main/split restart 均 `ManagerClosed`、日志长度不变（无新 spawn）、初始 spawn 计数仍为 2。
  - App `p0s_closeout_guards`：shutdown 两次后 `split_pane`/`restart_pane` 分别返回 `ManagerClosed`，`try_take_output` 返回 `PaneNotFound`，重复 shutdown 幂等、pane_count=0/focused=None、两 guest pid 均被回收。

### A2. `try_take_output` 显式语义

- `PaneManager::try_take_output(id, max) -> Result<TakeResult, PaneError>` 直接透传 backend `take_output(max, 0)`，显式返回 `TakeResult::{Data(Vec<u8>), Timeout, Eof}`，不再把 Timeout/Eof 合并为空 Vec；`unix.rs` 的 `Session::try_take_output` 同步改为 `TakeResult`（原来也是空 Vec 歧义），无其它调用点。
- 测试：host `panes::tests::try_take_output_distinguishes_timeout_data_and_eof`（空队列→Timeout，写入后→Data 含回显，消费后→Timeout，`mark_eof` 后→Eof）；App `p0s_closeout_guards`（drain 后 `try_take_output` 为 Timeout，写入 PING 后返回 Data 含 token）。

### A3. `next_id` 溢出顺序

- `split_pane` 将 `raw_id.checked_add(1)` 前移到 `B::spawn` 之前；溢出返回 `CapacityExceeded`，不 spawn、不改变任何状态；spawn 失败时也不更新 `next_id`。
- 测试：host `panes::tests::next_id_overflow_is_rejected_before_spawn_without_mutation` 在 `panes::tests` 子模块内设 `m.next_id = u32::MAX`，断言返回 `CapacityExceeded`、`next_id` 仍为 `u32::MAX`、pane_count=1、focused=main、日志长度不变、主 pane 存活（边界仅通过测试钩子构造；公开 API 最多 2 pane 下无法自然耗尽 u32 ID，此覆盖边界如实说明）；`split_spawn_failure_keeps_main_and_focus_intact` 断言失败后 `m.next_id == 2` 并在同一 manager 重试得到 `PaneId(2)`。

### A4. resize 一致性

- `unix.rs` `Session::resize(rows, cols)` 改为：
  1. 读取 seat 状态，构造新 winsize；
  2. 若不同，先对当前 `st.fg_pgid` 调用 `check_guest_signal_target`（`pgid<=1` 仍返回 `-3`，非 guest 归属仍返回 `-1`，保持 F5 fail-closed，不放宽非法信号拒绝）；
  3. 校验通过后才 `write_winsize`；
  4. 写后重读 fresh `fg_pgid` 再校验；若读状态失败、fresh 校验失败或 `kill(-fresh, SIGWINCH)` 失败，均回滚写入旧 `st.winsize` 后返回错误，保证失败时 PaneManager snapshot 与 seat winsize 一致。
- 测试：
  - host Unix 设备单测 `unix::tests::resize_rejects_tampered_fg_pgid_and_preserves_geometry`：真实 Session 初始 resize 20x70，`set_fg_pgid_for_test(0)` 篡改后 `resize(33,101)` 返回 `-3`，`snapshot_state().winsize` 仍 20x70 且 fg_pgid=0；恢复 `guest_pid` 后 resize 成功为 33x101。
  - App `p0s_closeout_guards`：主 pane 篡改 `fg_pgid=0` 后 `resize_pane(33,101)` 返回 `PaneError::Backend(-3)`，PaneManager snapshot（alive/24x80）与 seat winsize（24x80/fg_pgid=0）保持一致；恢复 fg_pgid 后合法 resize 成功且 snapshot 与 seat 同步 33x101。
  - 既有 App `b4_signals_ownership` 保留并随 51 项回归通过。
- 残余说明：若 seat 本身在回滚 `write_winsize` 时也发生 I/O 故障，回滚是 best-effort，但 resize 仍返回错误、不伪造成功；共享页故障属于已有 fail-closed 边界。

### A5. 测试/报告 nit 逐项

1. `split_spawn_failure_keeps_main_and_focus_intact`：`FakeConfig.fail_spawn_pane` 改为 `Arc<Mutex<Option<u32>>>`，失败后清除注入，在原 manager 上重试得到 `PaneId(2)`，不再新建 `m2` 掩盖问题；同时断言失败不推进 `next_id`、主 pane/焦点不变。
2. `main_bg_alive` 类检查：`suite.rs` 新增 `p0s_proc_running_in_session(pid, sid)`，解析 `/proc/<pid>/stat` 的 state（仅 R/S/D/T/t 算运行，Z/X 不算）并要求 sid 匹配 guest session；替换 `p0s_split_close_group_lifecycle` 的三处 `Path::exists("/proc/<pid>")` 与 `p0_process_group_cleanup` 的 `bg_alive_before` 同类检查。
3. reaper 失败注入后代清理：新增 `unix::tests::reaper_spawn_failure_cleans_guest_session_descendants`：真实 guest 启动后台 `sleep 30` 并写 pidfile，测试读取后台后代 pid/sid 并确认 `/proc/<pid>/environ` 带唯一 marker；随后释放 `SpawnMode::ReaperThreadFail` 注入钩子（仅测试注入模式使用的 `ZD_VSEAT_REAPER_FAIL_READY` 文件同步）使 reaper 线程创建失败；断言 spawn 返回注入错误、后代进程已消失且 `/proc/*/environ` 不再出现该 marker；既有 `reaper_spawn_failure_kills_and_reaps_leader_no_zombie` 与 App `p0s_split_close_group_lifecycle` 的无僵尸断言保留。
4. 报告/契约：候选契约 §9 与 §9.4 按新行为更新；旧 P0-S 报告不改历史读数/行号，本报告独立记录本单变异红断言 `panes.rs:713:9`（旧报告行号差属变异插入行数，不硬改历史）。
5. 本项无经分析不成立而遗留的条目；无假测试。

## 3. 任务 B：`restart_pane` 候选实现

### 3.1 API 与数据结构

- `panes.rs` 新增：
  - `PaneCommand { cmd: String, args: Vec<String> }`（`restart_pane` 显式命令覆盖）；
  - `PaneSpawnInfo { pane_id: PaneId, pid: i32 }`；
  - `PaneError::ManagerClosed`；
  - `PaneBackend::spawn(config, spec, command: Option<&PaneCommand>)`；
  - `PaneManager::restart_pane(id, cmd, args) -> Result<PaneSpawnInfo, PaneError>`。
- `unix.rs` `impl PaneBackend for Session::spawn`：克隆 `SessionConfig`，设置 `seat_file = pane_seat_file(base, id)`；`Some(PaneCommand)` 时把 `cmd`/`args` 映射到 `guest_path`/`guest_args`（保留 launcher/preload/root/binds/host_root 传输配置）；调用 `spawn_inner(Normal)` 后按 slot 几何 `session.resize(rows, cols)`，失败 `shutdown()` 清理；返回新 `Session`（独立 seat/guest/进程组）。

### 3.2 生命周期语义（候选）

- `shutdown_done` → `ManagerClosed`；
- 不存在/已关闭 split pane → `PaneNotFound`；
- 找到 slot：记录 `rows`/`cols`，先对旧 backend 调用 `shutdown()`（`Session::shutdown` 杀 guest session/进程组、关闭 master、join reader/diag/reaper、回收 leader；`FakePane` 记录 shutdown 并置死）；
- 以同 `pane_id`、同几何构造 `PaneSpawnSpec`，带 `Some(PaneCommand)` 调用 `B::spawn`：
  - 成功：`backend.guest_pid()` 返回新 pid，替换 `slot.backend`，返回 `PaneSpawnInfo { pane_id, pid }`；焦点、slot 顺序、`next_id`、另一 pane 及其 seat/输出/后台进程均不变；新 backend 使用新独立 seat 共享页（旧 seat Arc 被替换，不复用）；
  - 失败：返回 `PaneError::Backend(errno)`；旧 backend 已 shutdown，slot 保留为 dead 占位（`snapshot.alive=false`、保留旧 guest_pid/exit 状态、几何/焦点不变、无僵尸、不泄漏新子进程），之后同一 manager 可用同 ID 再次 `restart_pane`；
- 与 `split_pane`/`close_pane`/`shutdown`：restart 不创建新 ID、不消耗容量；关闭 split 后 restart split → `PaneNotFound`，焦点已回 main；主 pane 不可 `close_pane`；仅剩主 pane 时可 restart；`shutdown()` 后代 Drop 清理全部，之后 restart/split 返回 `ManagerClosed`。

### 3.3 与生产 `SessionHost::restart_pane` 语义对齐表

只读参照 `origin/main`（本地 ref `0435f0968c46a895be4bbe637135ca269412e392`）的 `rust/session/src/host.rs`（`restart_pane` 与 `restart_replaces_child_process`）及 `rust/zdjni/src/session_api.rs`（`sessionHostRestart`），未改生产仓：

| 生产语义 | 候选状态 | 证据/说明 |
|---|---|---|
| `model.pane(id)` 查不到 → `PaneNotFound(id)` | 已对齐 | `index_of`；不存在/已关闭 split → `PaneNotFound`；shutdown 后 → `ManagerClosed`；`invalid_ids_capacity_and_main_close_fail_closed`、`p0s_restart_pane` |
| 已有旧 runtime → 移除并 `old.shutdown()` 杀旧子进程组/回收 | 已对齐 | 先 `backend.shutdown()`（组杀/join reaper/回收）；`old_main_gone`/`old_main_bg_gone`/`old_split_gone`；`real_session_restart_failure_keeps_dead_slot_and_retries` |
| `new_spec = LaunchSpec { cmd, args, ..self.spec.clone() }`（保留 cwd/env/cell_width/cell_height） | 部分对齐 | 候选 `SessionConfig` 无 `cwd`/`env`/`cell_width`/`cell_height`；`cmd`/`args` 映射到 `guest_path`/`guest_args`，launcher/preload/root/binds/seat_file 传输字段沿用 config clone；其余字段依赖未来生产 SessionHost 接线，未伪造 |
| 按 `slot.cols`/`slot.rows` spawn 新 runtime | 已对齐 | `PaneSpawnSpec { pane_id: id, rows: slot.rows, cols: slot.cols }` + `Session::resize`；主 pane 30x90、split 12x100 在重启后保持不变（App `p0s_restart_pane`、host 单测） |
| 成功 `mark_alive`、push runtime、返回 `PaneSpawnInfo { pane_id, pid }` | 已对齐 | 替换 slot.backend、返回新 pid；主/备 seat 新页且旧 seat 指针不同、新 seat `guest_pid == 新 pid`；`p0s_restart_pane`、`restart_pane_preserves_identity_geometry_focus_and_replaces_backend` |
| 失败 `mark_exited`、旧 runtime 已移除/shutdown、slot 可重复 restart | 已对齐 | 失败返回 `Err`、slot dead 占位（alive=false、exit signal 9、保留旧 guest_pid/几何/焦点），同 manager 重试成功；Fake dev 注入（spawn 前失败）与真实 Session NUL argv spawn 失败两种路径均覆盖 |
| focus/active 不变；清除/重建不误杀另一 pane/canary | 已对齐 | restart 不改 focus；split 在 main 重启期间仍存活/seat 指针不变、main 在 split 重启期间存活且可响应 PING；App `p0s_restart_pane`、host `restart_pane_preserves...` |
| 重复 restart、关闭 split 后/仅主 pane 场景 | 已对齐 | main 连续两次 restart（alt→p0s-pane）、split 关闭后 restart split → `PaneNotFound`、仅主 pane 再 restart 成功保持焦点与几何；`p0s_restart_pane` |
| JNI `sessionHostRestart` 参数校验/错误抛异常 | 未做（生产接线） | 候选无 JNI/Java/APK 接线；`zdjni` 只读参照，未改生产代码 |
| 生产 `SessionHost`/`SessionManager`/`TerminalSession`/`zd_vt`/`zd_proot`/APK 接入与 E4 | 未做 | 明确 NOT_DONE；本单仍仅 host 候选与 App 域 E3 |

## 4. 改动文件、契约更新与测试清单

### 4.1 改动文件

- 修改：
  - `tools/zd-sv/vseat-host/src/panes.rs`：`ManagerClosed`、`PaneCommand`、`PaneSpawnInfo`、`PaneBackend::spawn` 可选命令、关闭态守卫、`next_id` 前移校验、`try_take_output -> TakeResult`、`restart_pane`、5 个新增行为单测（含修正现有 `split_spawn_failure_keeps_main_and_focus_intact`）。
  - `tools/zd-sv/vseat-host/src/unix.rs`：`PaneBackend for Session::spawn` 支持命令覆盖；`Session::resize` 先校验后写/失败回滚；`Session::try_take_output -> TakeResult`；`SpawnMode::ReaperThreadFail` 测试 ready 同步钩子；新增 3 个 Unix 设备单测（resize 篡改、reaper 后代清理、真实 Session restart 失败重试）。
  - `tools/zd-sv/vseat-host/src/suite.rs`：`p0s_proc_running_in_session` 僵尸区分；`p0_process_group_cleanup` 与 p0s lifecyle 的 alive 检查改用 stat 解析；新增 `p0s_closeout_guards` 与 `p0s_restart_pane` 两个 App 域用例并接入 `Suite::run()`，输出 `ZD_VSEAT_T35A_P0S_CLOSEOUT_OK/FAIL=1`。
  - `tools/zd-sv/smoke-vseat.c`：新增 `p0s-pane-alt` 交互 helper（`P0S_ALT_READY/PONG/SIZE/BG/KILL_SELF/EXIT0/QUIT`）用于证明 restart 更换 guest 命令/参数。
  - `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`：新增 `--ZD_VSEAT_T35A_P0S_CLOSEOUT--` 段与 `ZD_VSEAT_T35A_P0S_CLOSEOUT_OK`/`ZD_VSEAT_P0S_CLOSEOUT_GUARDS_OK`/`ZD_VSEAT_P0S_RESTART_OK` marker 检查，成功写 `ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_OK`，失败/缺 host 写 FAIL=1。
  - `tools/zd-sv/probe/run-probe.sh`：arm64 marker 列表追加 closeout 套件、硬门及两个新用例标记，保留全部既有 marker。
  - `docs/ZD-VSEAT-CONTRACT-CANDIDATE-20261229.md`：状态/§2/§4.3/§4.4/§7/§8/§9 更新，新增 §9.4（A/B 语义、生产对齐表、NOT_DONE 收缩），仍候选未冻结。
- 新增：`docs/ZD-VSEAT-T35A-P0S-CLOSEOUT-20261230.md`（本报告）。
- 未改：`zd_sv.c`、冻结契约、`libzd_sv`/`libzd_vseat_host` 预编产物边界、`rust/` 生产代码、`zd_vt`/`zd_proot`/APK/JNI。

### 4.2 Host Rust 测试清单（Windows 45 passed / Android arm64 53 passed，0 failed）

- Windows（`cargo test --locked --offline`，45 passed / 0 failed；既有 40 ＋ 新增 5 项 panes 测试）：
  - 既有 40：`ldisc::tests` 18、`output::tests` 9、`seat::tests` 6、`panes::tests` 旧 7（`two_panes_have_independent_input_output_and_geometry`、`close_split_keeps_main_alive_and_cleans_only_split`、`invalid_ids_capacity_and_main_close_fail_closed`、`split_spawn_failure_keeps_main_and_focus_intact`、`manager_shutdown_and_drop_clean_all_panes_idempotently`、`wait_exit_and_exit_query_are_per_pane`、`fake_config_is_not_shared_between_manager_and_panes`）全部 PASS（`split_spawn_failure` 随本单改为同 manager 重试）。
  - 新增 5（全 PASS）：`shutdown_rejects_new_split_and_restart_without_spawning`、`try_take_output_distinguishes_timeout_data_and_eof`、`next_id_overflow_is_rejected_before_spawn_without_mutation`、`restart_pane_preserves_identity_geometry_focus_and_replaces_backend`、`restart_pane_failure_keeps_dead_slot_and_allows_same_id_retry`。
- Android arm64（`cargo test --lib --target aarch64-linux-android --no-run --locked --offline`，真机 `--test-threads=1` 实跑）：53 passed / 0 failed（Windows 45 ＋ Unix-only 8）。Unix-only 8 项：
  - 既有 5：`describe_exit_handles_signal_encoding`、`bump_eof_seq_propagates_write_failure`、`reaper_spawn_failure_kills_and_reaps_leader_no_zombie`、`canary_is_alive_reaps_zombie_as_dead`、`seqlock_concurrent_writer_reader_never_torn`；
  - 新增 3（全 PASS）：`resize_rejects_tampered_fg_pgid_and_preserves_geometry`、`reaper_spawn_failure_cleans_guest_session_descendants`、`real_session_restart_failure_keeps_dead_slot_and_retries`。
- 逐项 result：上列及 `host_test.log`/`arm64_test.log` 中均为 PASS、0 FAIL、0 ignored；新增复用旧测试的原有回归全部保留。

### 4.3 App 域探针用例（51 项）

- 保留既有 49 项（46 原有 ＋ 3 个 p0s_*）全部 PASS；新增 2 项：
  - `p0s_closeout_guards` → `ZD_VSEAT_P0S_CLOSEOUT_GUARDS_OK`：主 pane 篡改 fg_pgid 后 resize 拒绝且 snapshot/seat 一致、恢复后同步更新；`try_take_output` Timeout/Data 显式；shutdown 幂等、拒绝 split/restart（`ManagerClosed`）、take 返回 `PaneNotFound`、两 guest 回收。
  - `p0s_restart_pane` → `ZD_VSEAT_P0S_RESTART_OK`：main→alt 重启后 ID/30x90 几何/focus/主 seat 新页、新 guest PING/SIZE、旧 main leader 与后台子进程回收、split 及其 seat 不变；main 再次 restart 回 p0s-pane；focus split 后 split→alt 重启保留 12x100/id/focus、旧 split/seat 替换、main 不受影响；不存在/关闭 split 后 restart 返回 `PaneNotFound`；仅主 pane 重启；shutdown 后 split/restart 返回 `ManagerClosed` 且无残留进程。
- 探针套件输出 `ZD_VSEAT_SUITE failed_cases=0 all_pass=1`、`ZD_VSEAT_T35A_P0S_CLOSEOUT_OK`；MainActivity 检查全部 marker 后写 `ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_OK` 与既有各批/P0S 硬门；`ALL_EXIT_OK=1`、`PROBE_DONE=1`、日志末 `ZD_SV_APP_DOMAIN_PROBE_OK`。

## 5. 验证读数与日志 SHA

### 5.1 静态门禁

| 项 | 命令 | rc | 读数/日志 |
|---|---|---|---|
| 声明门禁 | `bash tools/zd-sv/check-declarations.sh` | 0 | `ZD_SV_DECLARATIONS_OK files=37`；`3c2f6a7695353b95f75c2dfbdc63da3248e1d0872b616c37f10d28c13c44876b` (`%TEMP%\zd_vseat_p0s_closeout_logs\static_declarations_final.log`) |
| shell 语法 | `bash -n tools/zd-sv/probe/run-probe.sh && bash -n tools/zd-sv/probe/build-probe.sh` | 0 | `BASH_N_OK`；`ab2e666bc3e677424078e9f8024e9f3fee956de31dec72e96c080a91b33e6939` (`static_bash_n_final.log`) |
| 安全门禁 | `python tools/check-security-gates.py` | 0 | 四类全部通过；`32890e942dafca3764dcc995a756ad2483c900ca3b0500a8bdb1c87a2b808ad3` (`static_security_gates_final.log`) |
| diff 检查 | `git diff --check e893b0b..b362609` | 0 | `DIFF_CHECK_OK`；`ecdd20467058856cc80254186d5f591f106d5926e0061e65c3c9211b22e2e2cc` (`static_git_diff_final.log`)；报告提交后对最终 HEAD 复跑 `git diff --check e893b0b..HEAD` 亦 rc=0 |

### 5.2 Host Windows（`vseat-host`，独立 `CARGO_TARGET_DIR=%TEMP%\zd_vseat_p0s_closeout_win_target`，`CARGO_INCREMENTAL=0`）

| 项 | rc | 读数 | 日志 SHA-256 |
|---|---|---|---|
| `cargo fmt --check` | 0 | 通过（`host_fmt_final.log`） | `4b81ece321f921d939f5ce64f5a4e891ad7e2f6f31f87a7ebcd84d1ac0ec7eda` |
| `cargo test --locked --offline` | 0 | **45 passed / 0 failed**（既有 40 ＋ 新增 5，`host_test_final.log`） | `6f585865dd3e98c0eeccbec808afeff2ffa10a44c78923ce4b0e665deb6d0be6` |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | 0 | 无告警通过（`host_clippy_final.log`） | `f5cd855999e444c433656670ba8d715d4c57e5ca05d1cff034d5ff684206c963` |

### 5.3 Android arm64 交叉编译与设备单测

- NDK r27 `27.2.12479018`；独立 `CARGO_TARGET_DIR=%TEMP%\zd_vseat_p0s_closeout_target`、`CARGO_INCREMENTAL=0`、linker `aarch64-linux-android35-clang.cmd`、AR `llvm-ar.exe`。
- `cargo check --target aarch64-linux-android --locked --offline`：rc=0；日志 `arm64_check_final.log` SHA-256 `fbc1cb8706c4df0cfc596ebe9c45c567cb7e66d5066d99fb6435a1b681599c9a`。
- `cargo test --lib --target aarch64-linux-android --no-run --locked --offline`：rc=0；日志 `arm64_test_norun_final.log` SHA-256 `fe90f07b44103f945cd5d7cd4b13071e0174217c29dabf253758e188396d393e`。
- 设备 `AD3J023824001723`（PGT-AN10 arm64）推送 `/data/local/tmp/zd_vseat_p0s_closeout_test`，`chmod 755`，`--test-threads=1` 实跑：**53 passed / 0 failed**（Windows 45 项 ＋ Unix-only 8 项；其中本单新增 Windows 5 项 ＋ Unix-only 3 项）；测试二进制 SHA-256 `41e01b70dea545b2098cff9e23312a2521c8bcf4c51df449288210c29887edb6`；运行日志 `arm64_test_final.log` SHA-256 `174612710c096b958734098aeb2287e10eb5c3bc8c1ce1c51ccbe6531407c7d7`（含 `ARM64_TEST_RC=0`、`BIN_SHA=...`）；结束后 `rm -f` 远端测试文件并确认 `REMOTE_CLEAN`。

### 5.4 官方 App 域探针

- 设备共享与前序检查：运行前多次 `ps -A` 检查到 `yczn_android_arm64_baseline soak_clean2 20261224 3 50 1800 10`（屹川 30 分钟 soak，PID 26807）占用设备；按约束等待其自然结束（约 15:32:35 消失）并复查无 `zdsvprobe|libzd_vseat_host|libzd_sv_launch|zd_sv_vseat_test|yczn_android_arm64_baseline` 后开始本单设备验证，未 kill 其它任务。
- 最终输出目录：`%TEMP%\zd_vseat_t35a_p0s_closeout_probe_out2`；日志：`%TEMP%\zd_vseat_p0s_closeout_logs\app_probe2.log`。
- **中间失败登记（不作为证据）**：首次在 `%TEMP%\zd_vseat_t35a_p0s_closeout_probe_out1` 运行期间（15:38:33），另一共享设备任务（`wt-zd-vpath-p0-argv` 工作树构建的 P0-4 探针，APK 418497 字节、含 `--IDENTITY_FAKE--` 等段）安装了同一 `com.example.zdsvprobe` 包并启动其 app，覆盖了本单刚安装的进程；out1 取回的 `app_result.txt` 实为该 APK 的输出（缺 vseat 段、`ALL_EXIT_OK=0`、缺 `ZD_SV_EXEC_SMOKE_OK`，脚本 rc=1，日志 `app_probe1.log`），其中 `ZD_SV_IDENTITY_FAIL=1`/`ZD_SV_PROC_P0_2_FAILS=36` 等非本单结果；该次结果未用于本单任何通过结论。其后确认设备上仅剩该次探针留下的空闲 `com.example.zdsvprobe` 进程（PID 28388，无子进程，静止 7 分钟以上）、无本地 run-probe/build/adb install 或设备端 `libzd_vseat_host`/`zd_sv_*` 活跃进程，再启动全新 out2 完整重建、替换安装并运行；out2 运行全程安装时间保持 15:46:43、未再被覆盖。
- 结果：`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`、`ZD_VSEAT_CASE` 51 项全部 PASS / 0 FAIL（含既有 49 项 ＋ 新增 `p0s_closeout_guards`、`p0s_restart_pane`）、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、日志末 `ZD_SV_APP_DOMAIN_PROBE_OK`、脚本 rc=0（`APP_PROBE_RC=0`）；`app_result.txt` SHA-256 `f57273f59f67fc50bd41eb14fec296a49339c94c64aea0ec0fe23e1356587798`；探针日志 SHA-256 `846ffb997e97ff557c54adfb80200b67f8ebad7f491c94ca4367d0d935797a4c`。
- 产物哈希：`zdsv-probe.apk`（out2 构建）`1750dadb8206747f1dca17c12bc926546d345c722669ddade42c9824efd8da06`；设备 `pm path` 拉回已安装 `base.apk` SHA-256 同为 `1750dadb8206747f1dca17c12bc926546d345c722669ddade42c9824efd8da06`（与构建一致，证明未被覆盖）；`arm64/zd_vseat_host`（APK 内打包为 `libzd_vseat_host.so`）`b0bf7221385b141b47ca88324a249761d53594d527283e192fa4172d37ece246`；`arm64/zd_sv_vseat_test` `53b71d0a68e5b627f4da064cdc3dcef5242058a0a0a6e6ad5aa070a03eea6419`；`arm64/libzd_sv.so` `e45fe63e2b72804e732cabeb49b845251b143db783b2fa09601ecd016866ff23`。
- 关键 marker：既有 `ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`、`ZD_VSEAT_T35A_B2_HARD_GATE_OK`、`ZD_VSEAT_T35A_B3_HARD_GATE_OK`、`ZD_VSEAT_T35A_B4_HARD_GATE_OK`、`ZD_VSEAT_T35A_PARITY_P0_HARD_GATE_OK`、`ZD_VSEAT_T35A_P0S_SPLIT_HARD_GATE_OK`，新增 `ZD_VSEAT_T35A_P0S_CLOSEOUT_HARD_GATE_OK`、`ZD_VSEAT_P0S_CLOSEOUT_GUARDS_OK`、`ZD_VSEAT_P0S_RESTART_OK`，套件 `ZD_VSEAT_T35A_P0S_CLOSEOUT_OK`、`ZD_VSEAT_T35A_P0S_SPLIT_OK`，以及 `ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
- 结束后 `am force-stop com.example.zdsvprobe` 并复查设备无残留探针进程（见 §5.6）。

### 5.5 单文件变异（关闭态守卫失效）

- 仅改单文件 `tools/zd-sv/vseat-host/src/panes.rs:187`：`if self.shutdown_done {` → `if false && self.shutdown_done {`（变异源码 SHA-256 `04d33b1258f3fd9f230565a093cd048123bfad323ddd37ff7c6863e0fcaae467`）。
- 红：Windows `cargo test --locked --offline` rc=101，**44 passed / 1 failed**，仅 `panes::tests::shutdown_rejects_new_split_and_restart_without_spawning` FAIL；断言 `thread ... panicked at src\panes.rs:713:9: assertion left == right failed left: Ok(PaneId(3)) right: Err(ManagerClosed)`；红日志 SHA-256 `39ec85ff49b76fde2269d248458a7ffcda3708529002d3faccac88e53837ed3e`。
- 恢复：仅从自己的备份 `%TEMP%\zd_vseat_p0s_closeout_mut\panes.rs.orig` 恢复该单文件，恢复后 SHA-256 `967d132ee06c4826d4f2ae1089b7886fd004a104f1bfcd5337356db5e5c6374b`（与备份 SHA 一致）、`touch` 更新时间戳；未使用 `git checkout -- .`/`git reset --hard`。
- 绿：同一 Windows 全量 `cargo test --locked --offline` rc=0，**45 passed / 0 failed**；绿日志 SHA-256 `038d928a4eab3810f133e19e6a3ae4e5b41f77f12108329b270ed1ed4a756bcc`。

### 5.6 设备清理与并发隔离

- 最终 out2 探针结束后已执行 `am force-stop com.example.zdsvprobe`；随后 `ps -A` 检查 `zdsvprobe|libzd_vseat_host|zd_sv_vseat_test|libzd_sv_launch|yczn_android_arm64_baseline` 无匹配（除查询 shell/grep 自身外无残留）；`/data/local/tmp/zd_vseat_p0s_closeout_test` 已删除并确认 `REMOTE_TEST_CLEAN`；`/data/local/tmp/zdsv-probe-stage` 已由脚本清理并确认 `STAGE_CLEAN`。并发说明：out1 失败为设备被另一共享探针覆盖（见 §5.4 中间失败登记）；out2 在设备无其它活跃探针/长测后运行，运行中安装时间未变且运行后拉取已安装 APK 哈希与构建哈希一致、`app_result.txt` 仅含本单构建的 51 项 vseat 用例与完整 marker。

## 6. 明确 NOT_DONE、残余风险与边界声明

- **NOT_DONE（保留既有契约边界）**：多窗口、多用户、超过 2 个 pane、真实 App 屏幕 resize 生产接线、生产 `SessionHost`/JNI/`SessionManager`/`TerminalSession`/`zd_vt`/`zd_proot`/APK 接线与 E4；不接生产；不做虚径×虚席集成；不做性能/背压基线、并发 EOF ack 竞争、packet/modem/termios2、完整 165 行 POSIX 矩阵、16KB/x86_64 运行时；不调 HF/屹川任何默认参数/门槛/门控；不改冻结契约/tag；不删旧分支/工作树；不 push/merge/tag/冻结。
- **`restart_pane` 残余边界**：候选 host 核心语义已对齐（同 ID/保留几何/焦点、旧会话组清理与回收、新 guest/session/seat、失败 dead 占位可重试），但生产 `LaunchSpec` 的 `cwd`/`env`/`cell_width`/`cell_height` 字段在候选 `SessionConfig` 中不存在，未伪造；JNI/App/生产 SessionHost 接线未做，需后续生产接线单补齐。
- **测试边界**：next_id 溢出通过测试子模块设私有字段构造（公开 API 2 pane 上限下不可自然到达）；reaper 失败注入发生在 `thread::Builder::spawn` 调用边界（非耗尽 OS 线程制造真实 EAGAIN），但走真实 guest fork/exec、真实后代进程与环境 marker 清理验证；resize 篡改 fg_pgid 通过 `set_fg_pgid_for_test` 写 seat（等价 guest 篡改 seat 共享页）；resize 回滚在 seat 再次 I/O 失败时仅 best-effort，但 resize 仍错误返回不伪造成功。
- **声明**：本单仍只是 host 候选与 App 域 E3 证据，不是生产接入、不是 E4、不是内核 PTY 等价；生产默认仍 proot+内核 PTY，生产 NO-GO 不变；本报告不自称独立复审通过，需交蓝总管复验后由作者之外独立 reviewer 复审。