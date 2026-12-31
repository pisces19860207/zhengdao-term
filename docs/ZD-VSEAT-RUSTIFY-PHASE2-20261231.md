PARTIAL（2026-12-31 批准后更新：**M2a 经用户批准通过；M2b 43 项并入 M3；整体 Rust 化未完成**）

# 证道终端虚径/虚席 Rust 化第二阶段（M2：policy/util）交付报告（2026-12-31）

> **当前状态（2026-12-31 批准后）：M2a（policy/util 决策层）经用户批准通过；M2b（43 项 GLUE 行为/接线）并入 M3 gate（M3 须在 Rust 路径取得 smoke-policy.sh 98 项全量行为同读数）。** 用户批准记录见 `docs/ZD-VSEAT-RUSTIFY-PHASE2-M2GATE-AMENDMENT-20261231.md` 首部（批准来源：2026-12-31 M3 任务单首段）；设计文档 §6 已按批准更新（原 M2 gate 原文保留为历史）。整体 Rust 化仍未完成：不替换 C 版 `zd_sv`、不产最终 APK、不重跑 E4、不宣称可生产；M5/M6 前不得宣称虚径/虚席 Rust 化完成或可替换 C 版。
>
> **批准前状态（历史，原样保留）：PARTIAL（2026-12-31 收口更正，预验收口单判定）。** M2a（policy/util 决策层迁移）已完成并经 175 例真机差分验证；但**设计文档 §6 的 M2 gate 原文「smoke-policy.sh 98 项在 Rust 路径同读数」未满足**：
> - 行为级 `smoke-policy.sh` 98 项在 Rust 路径 NOT_RUN（探针环境未重建；且 43 项检查依赖 M3+ 才存在的 Rust 接线层——fd 虚拟视图/变体路径解析/magic-link reopen，M2 阶段客观不可运行）；
> - 实际交付为 98 项**静态分类**（55 M2 决策 + 43 GLUE），43 项行为覆盖未完成；
> - Rust policy/util 只在独立 Rust driver/差分 harness 中运行，**未接入 C zd_sv 真实执行路径**；
> - 测试 XML 的 358 tests 口径含 98 条 mapping（静态分类，不是行为测试）、175 条差分、54+11+11 单测，skipped=2（smoke_policy_behavioral_rerun、Kotlin 各 1）。
>
> 处置：选择收口单交付项 **B**——提交 M2 gate 修订草案 `docs/ZD-VSEAT-RUSTIFY-PHASE2-M2GATE-AMENDMENT-20261231.md`（**待用户批准，未生效**）；设计文档 §6 原 M2 gate 原文未改动。用户批准前本报告保持 PARTIAL。整体 Rust 化仍未完成：不替换 C 版 `zd_sv`、不产最终 APK、不重跑 E4、不宣称可生产；M5/M6 前不得宣称虚径/虚席 Rust 化完成或可替换 C 版。
> 本节以下保留的 175/54/11/11 等读数均为真实证据（位置见 §6），未删改。

- **分支**：`feat/zd-vseat-rustify-phase2-20261231`（工作树 `wt-zd-vseat-rustify-phase2`）
- **基线**：`feat/zd-vseat-rustify-phase1-20261231 @ cfcaa6953b33f4e1ad189d8c614b284adf6a5413`
- **边界**：未 push/merge/tag/发版；不动 phase1 树、E4 v1/v2、`0124a9f`、旧树；生产默认 `ENGINE_LEGACY`、版本号、`libzd_proot.so`/PINNED、`libzd_sv.so`、`libzd_sv_launch.so` 未动。

## 1. Phase 1 两个缺口闭合

1. **zd_vseat 54 项真机实跑（缺口1）**：`cargo test --target aarch64-linux-android --no-run` 构建测试二进制 → adb push `/data/local/tmp/zd_vseat_tests` → 真机 `--test-threads=4` 实跑：**54 passed / 0 failed / 0 ignored，exit=0（0.25s）**。含 `unix.rs` 8 个 unix-only 用例（`reaper_spawn_failure_kills_and_reaps_leader_no_zombie`、`resize_rejects_tampered_fg_pgid_and_preserves_geometry`、`seqlock_concurrent_writer_reader_never_torn`、EOF seq 等）。非 cargo check 冒充，为真机执行。
2. **设计文档状态行（缺口2）**：`docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md` 首部状态改为"Phase 1（M1）本阶段交付完成（首行 DONE）；整体 Rust 化未完成——C guest 引擎未搬迁"，并写明 M1→M2 衔接（`rust/zd_sv` 的 `policy`/`util` 模块 + `tools/zd-sv/diff` 框架）。替换/淘汰 C 版口径未改。

## 2. M2 迁移映射（C file:line → Rust 文件）

| C（zd_sv.c，行号为 cfcaa69 基线） | Rust（rust/zd_sv） | 说明 |
|---|---|---|
| `zslen/zscmp/zsncmp/zscpy/zscat`（935-979） | `util.rs::zslen/zscmp/zsncmp/zscpy/zscat` | 字节级等价；zscpy/zscat 保留 C 缓冲/NUL/截断语义 |
| `zlex_norm`（981-1013） | `util.rs::zlex_norm` | `..` 真实折叠上级（区别于 proc_lex_trim_dots 拒绝） |
| `proc_parse_fd_digits`（2009-2020） | `util.rs::proc_parse_fd_digits` | 0 长度/超 10 位/溢出 i32 拒绝 |
| `is_internal_fd`（1041-1048） | `util.rs::BindTable::is_internal_fd` | g_rootfd/g_vseat.seat_fd/g_binds 以 `BindTable` 注入 |
| `zclaim_internal_fd_raw`（1065-1077） | `util.rs::claim_internal_fd_raw` | 纯决策模型 + gate6 调用序列；dup 结果注入 |
| `match_bind`（1095-1116） | `util.rs::BindTable::match_bind` | 最长 guest 前缀胜；fd<0（ensure 重开失败）→ None |
| `close_range_skip_internal`（6465-6530） | `util.rs::close_range_skip_internal` | 计划模型：产出与 C 完全相同的 close_range 调用序列（含 UNSHARE 预调用与清位）；ensure 重开 glue 为 M3+（root_fd<0+UNSHARE → -EBADF） |
| `getdents64_filter`（6531-6582） | `util.rs::getdents64_filter` | 过滤核：dirent 解析/内部 fd 隐藏/compaction 与 C 逐分支等价；getd/宿主路径注入 |
| `policy_comp_eq`（1213） | `policy.rs::policy_comp_eq` | |
| `proc_self_subpath_allowed`（1219-1265） | `policy.rs::proc_self_subpath_allowed` | status/maps/comm/root/exe/cwd 精确、task/<tid>/{exe,cwd,root}、fd 数字与 fd/exe；tid 注入 |
| `proc_suffix_allowed`（1267-1319） | `policy.rs::proc_suffix_allowed` | self/thread-self/own-pid（≤9 位、等于 getpid）/静态文件 4 项；内部 fd 目录项隐藏 |
| `sys_suffix_allowed`（1321-1334） | `policy.rs::sys_suffix_allowed` | 仅 3 个 CPU 文件精确匹配 |
| `policy_check_resolved`（1338-1391） | `policy.rs::policy_check_resolved` | fd_to_host_path 注入；fail-closed、host 前缀钳制、trailing-slash 修剪、越界按 C NUL 语义 |
| `open_flags_need_write`（1374-1383） | `policy.rs::open_flags_need_write` | O_ACCMODE/O_CREAT/O_TRUNC/O_APPEND/O_TMPFILE |
| `policy_guest_path_protected`（1384-1391） | `policy.rs::policy_guest_path_protected` | /proc、/sys 前缀边界 |

新文件均带统一"独立开发声明"头；`zd_vseat_seat.h` 共享契约未涉及本单改动，parity 保持 Phase 1 状态；C oracle 未做语义改写（harness 仅提供全局态 stub 与 gate6 记录器）。

## 3. 真实 Rust 执行路径与差分（非死代码镜像）

- **差分框架**：`tools/zd-sv/diff/run-policy-diff.sh` + `policy-harness.c` + `policy-corpus.txt`（202 行）+ `gen-policy-mapping.py` + `smoke-policy-mapping.txt`。C 侧 oracle 函数文本由脚本按行号从 `zd_sv.c` **原样提取**（935-1116、1213-1391、2009-2020、2103-2128、6465-6582），harness 只提供 gate6 记录器（gettid/getpid/getdents 回放/fcntl 脚本化/close_range 记录）与 fd_to_host_path 注入 stub。
- **Rust 路径**：`rust/zd_sv/src/bin/policy_driver.rs` 在真机执行，消费同一语料，全部 M2 决策走 Rust 实现产出到 stdout。
- **读数**：真机 `AD3J023824001723` 上 `POLICY_DIFF_OK cases=175`——175 例 exit/返回值/errno/输出/调用序列逐字节一致（含 crange 的 UNSHARE 预调用 `436:2048:2048:6`、分段序列、claim 的 fcntl+close 序列、pres 的 fail-closed `-ENOENT`、gd64 内部 fd 目录项过滤）。过程中修复两处实现缺陷：Rust `policy_check_resolved` 的 host[bh] 越界语义（对齐 C NUL 读取）、harness dupret 失败特判与 getdents buf 参数位（a1）。
- **smoke-policy.sh 98 项读数**：静态解析实测 `SMOKE_POLICY_CHECKS_TOTAL=98`（与基线 `POLICY_CHECKS=98` 一致）：**M2 决策覆盖 55 项**（每一项的决策输入均在差分语料中 C-vs-Rust 逐字节一致，见 `smoke-policy-mapping.txt`），**M3+ 引擎接线层登记 43 项**（fd 虚拟视图/变体路径解析/magic-link reopen 等，属 M3+ `zd_sv::resolve`/视图层，本阶段不改语义），UNCLASSIFIED=0。
- **行为级 smoke-policy.sh 真机重跑：NOT_RUN**——探针 `com.example.zdsvprobe` 未安装（`run-as: unknown package`），rootfs/探针链重建超出 M2 范围且 C 引擎未改动（行为级基线读数沿用 E4 v2 证据）；Rust 决策层读数即上两项。未放宽任何断言、未改 oracle。

## 4. 测试与门禁读数（XML：docs/ZD-VSEAT-RUSTIFY-PHASE2-TESTS-20261231.xml，tests=358 failures=0）

- `cargo test --offline --locked`：`rust/zd_sv` Windows host 11/11；真机 aarch64 11/11；`rust/zd_vseat` 真机 54/54（缺口1）。
- aarch64 `cargo check`：zd_sv 通过；zdjni 未触碰（无指纹变化），`check-security-gates.py` PASS 证明无需重编任何 `.so`，`PROVENANCE.md` 无需变更。
- 静态门禁：安全门禁 PASS / unsafe PASS（无新增 unsafe）/ purity PASS / JNI 桥 88 项 PASS / `ZD_SV_DECLARATIONS_OK files=41`（新增 3 个 tools 文件均带声明头）/ `git diff --check` PASS。
- NOT_RUN：`check_jni_signatures.py`（需 `:native-core:compileDebugKotlin`）；Kotlin/Gradle 单测（无 Kotlin 改动）；smoke-policy 行为级重跑（见 §3）。

## 5. 未做项与 M3 入口

- **未做**：`zd_sv::resolve`/exec/ELF/vseat guest 大模块（M3+/M4）；`libzd_sv.so`/`libzd_sv_launch.so` 替换；E4；C 降 oracle 时点（M5）不变；生产默认/版本/PINNED 不变；无裁剪分支合并。
- **M3 入口**：`zd_sv::resolve`（zd_sv.c:1395-2653，逐组件解析/openat2/final-component pin）按设计文档 §6 搬迁，验收 = pathfuzz 950 语料 + `PATH_OK` 113 项同读数；差分框架（`tools/zd-sv/diff/`）与 policy/util 已就绪可直接扩展 fd_to_host_path 真实实现。

## 6. M2 收口回执（预验收口单，2026-12-31 追加）

- **分支/HEAD**：`feat/zd-vseat-rustify-phase2-20261231` @ `661a6cc`（收口追加提交见 git log 最新）；基线 `phase1 @ cfcaa69`；旧树/E4/`0124a9f` 只读；未 push/merge/tag；生产默认/版本/PINNED/`libzd_sv`/E4 结论未动。
- **二选一选择**：**B**（设计修订草案，待批未生效）。依据：43 项 GLUE 依赖 M3+ 的 Rust 接线层（`zd_sv::resolve` 1395-2653 内的 proc fd 虚拟视图 2003-2305、openat2 跟随、magic-link reopen），该层 Rust 实现不存在，"真实 Rust 路径运行 smoke-policy.sh 98 项"在 M2 阶段客观不可满足；按收口单 A 项要求如实声明"无法在本阶段满足原 gate 及原因"，不用 C 引擎结果冒充 Rust 路径。
- **原 gate 未满足事实**：行为级 98 项 NOT_RUN；仅静态分类 98（55 M2 + 43 GLUE）；Rust 路径限于独立 driver/差分 harness。
- **证据位置（原始读数未删改）**：
  - 175 例差分：`tools/zd-sv/diff/evidence/{c_result.txt,rust_result.txt,policy_extract.inc,README.txt}`（C/Rust 输出 SHA-256 同为 `cba5d918…f0c4`，提取文本 `8fb53b6f…18ec`；复现命令见 README；`POLICY_DIFF_OK cases=175`）；
  - 54 项真机测试：`tools/zd-sv/diff/evidence/zd_vseat_device_54_tests.txt`（`54 passed; 0 failed`，exit=0，真机 AD3J023824001723）；
  - 11 项 zd_sv 真机：`tools/zd-sv/diff/evidence/zd_sv_device_11_tests.txt`（exit=0）；Windows host 11/11 见 `cargo test --offline --locked`（rust/zd_sv）；
  - 98 项映射：`tools/zd-sv/diff/smoke-policy-mapping.txt`（生成器 `gen-policy-mapping.py`，`SMOKE_POLICY_CHECKS_TOTAL=98 / M2=55 / GLUE=43 / UNCLASSIFIED=0`）；
  - 门禁：安全门禁/unsafe/purity/JNI 桥 88 项/`ZD_SV_DECLARATIONS_OK files=41`/`git diff --check` 在 661a6cc 与收口提交各跑一次全 PASS。
- **XML 口径更正**：`docs/ZD-VSEAT-RUSTIFY-PHASE2-TESTS-20261231.xml` 的 358 = 98 mapping（静态分类，非行为测试）+ 175 差分 + 54+11+11 单测 + 7 门禁组；skipped=2（行为级 smoke 重跑、Kotlin）。XML 本身不改（历史产物），以本节口径为准。
- **NOT_RUN 原因**：行为级 smoke-policy.sh 重跑（探针 `com.example.zdsvprobe` 未安装、rootfs 链重建超出 M2 范围，且 43 项依赖 M3+ Rust 实现）；`check_jni_signatures.py`（需 `:native-core:compileDebugKotlin`）；Kotlin 单测（无 Kotlin 改动）。
- **设计修订草案状态**：`docs/ZD-VSEAT-RUSTIFY-PHASE2-M2GATE-AMENDMENT-20261231.md` —— **待用户批准，未生效**；设计文档 §6 原 M2 gate 原文未改。
- **未做边界**：不搬 M3+ 模块、不重打 APK、不跑/改 E4、不改生产默认/版本/PINNED、不宣称 Rust 化完成或可替换 C 版；生产仍 proot+内核 PTY。
