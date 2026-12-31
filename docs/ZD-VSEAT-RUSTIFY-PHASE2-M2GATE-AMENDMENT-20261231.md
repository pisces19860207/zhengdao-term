# M2 gate 修订草案（已获用户批准并生效，2026-12-31）

> **状态：已获用户批准并生效（2026-12-31）。** 批准记录（可追溯）：用户于 2026-12-31 的 M3 任务单首段明示——"M2 gate 修订草案已获用户批准并生效：M2a（policy/util 决策层）通过；M2b（43 项 GLUE 行为/接线）并入 M3 gate，M3 必须在 Rust 路径上取得 smoke-policy.sh 98 项全量行为同读数"。批准后设计文档 §6 已按 §3 口径更新（保留原 M2 gate 原文作历史）；Phase 2 报告状态已从 PARTIAL 更新为"M2a 经批准通过 / M2b 并入 M3"。Phase 2 原证据与读数未改写。
>
> 以下原文保留（含批准前的"待批"措辞与推理过程），作为审批依据与历史记录。

## 1. 原 M2 gate 与实际交付的差距

- **原 gate（设计 §6 M2，未改动）**：`zd_sv::policy` + `zd_sv::util` 整体搬迁，`smoke-policy.sh` 98 项在 Rust 路径同读数。
- **实际交付（661a6cc + 收口提交）**：policy/util 决策层迁移完成，175 例真机差分逐字节一致；`smoke-policy.sh` 98 项**行为级**在 Rust 路径 NOT_RUN——Rust 侧没有可运行的行为引擎（见 §2），只有静态分类 98 项（55 M2 + 43 GLUE）。

## 2. 为什么 98 项行为级在 M2 阶段客观不可满足

`tools/zd-sv/smoke-policy.sh` 是在 C `zd_sv` 引擎内运行的行为测试（guest 内 Python 经真实 syscall 触发引擎 trap/翻译）。"在 Rust 路径同读数"要求存在一个行为等价的 Rust 引擎。98 项中 43 项依赖的引擎能力属于 §6 的 M3 范围（`zd_sv::resolve`：zd_sv.c:1395-2653，含 proc fd 虚拟视图 2003-2305、openat2 跟随、magic-link reopen、变体路径形态解析），该层 Rust 实现在 M2 阶段**不存在**。因此：

- 用 C 引擎跑 smoke-policy.sh 得到的 98 项读数是 C 路径结果，冒充"Rust 路径"即造假；
- 在 M2 只迁 policy/util 的前提下，Rust 路径可验证的只有这些函数的**决策行为**——即 175 例真机差分所证明的范围。

## 3. 建议的 gate 改判：M2a（已达成）+ M2b（挂靠 M3）

**M2a（policy/util 决策层，建议记为已完成，证据见 §4）**：
1. `zd_sv::policy`（zd_sv.c:1213-1391）与 `zd_sv::util`（935-1116 词法/内部 fd、2009-2020、6465-6582）逐函数迁移，file:line 映射齐全（Phase 2 报告 §2）；
2. 175 例真机差分逐字节一致（`POLICY_DIFF_OK cases=175`，oracle 为 zd_sv.c 原样提取文本）；
3. smoke-policy.sh 98 项静态分类：55 项 M2 决策全部被差分语料覆盖、43 项明确挂靠 M3（见 §5 分类证据）；
4. 单测（host 11/11 + 真机 11/11）、声明头/安全/unsafe/purity/JNI 桥门禁全绿。

**M2b（43 项行为/接线层，建议挂靠 M3 gate，不单设里程碑）**：
- 43 项 GLUE 的行为读数随 M3 `zd_sv::resolve`（含 proc fd 虚拟视图）迁移后在 Rust 路径自然获得；其验收并入 M3 gate（pathfuzz 950 语料 + `PATH_OK` 113 项同读数）之外，追加"smoke-policy.sh 98 项在 Rust 路径全量行为读数"作为 M3 的附加验收项（M3 完成时一次性闭环，不再保留 M2b 独立 gate）；
- 若 M3 拆分（如 fd 视图先行），允许把 43 项拆到 M3 子阶段，但须在同一 M3 报告内闭环，不留无主项。

## 4. 逐项清单与证据索引

- 98 项逐项分类：`tools/zd-sv/diff/smoke-policy-mapping.txt`（100 行：name / M2|GLUE / 决策说明 / 语料覆盖标记；生成器 `gen-policy-mapping.py` 静态解析 smoke-policy.sh，`SMOKE_POLICY_CHECKS_TOTAL=98` 与基线 `POLICY_CHECKS=98` 一致）。
- 55 项 M2 决策的证据：`tools/zd-sv/diff/evidence/{c_result.txt,rust_result.txt}`（逐字节一致，SHA-256 `cba5d918…f0c4`）+ `policy-corpus.txt`（202 行）——每项决策输入在语料中以 `# check: <name>` 或等价 case 覆盖。
- 43 项 GLUE 的依据：逐项依赖 `zd_sv.c:1395-2653` 的解析/视图能力（例如 `proc_fd_view_*` 依赖 proc_fd_readlink_view（2134）、`proc_fd_var_*` 依赖变体形态解析（2103/2273）、`proc_self_root_stays_guest` 深层读取依赖 /proc/self/root 虚拟钳制（2193 proc_virtual_link_target_at）），行号见 Phase 2 报告 §2 与设计文档 §2。
- 175 例差分复现：`tools/zd-sv/diff/evidence/README.txt`（真机 AD3J023824001723；oracle 提取文本 SHA-256 `8fb53b6f…18ec`）。
- 54/11 项真机单测：`tools/zd-sv/diff/evidence/zd_vseat_device_54_tests.txt`、`zd_sv_device_11_tests.txt`。

## 5. 43 项 GLUE 明细（name → 依赖的 M3 能力）

见 `smoke-policy-mapping.txt` 中 CLASS=GLUE 的 43 行（生成器口径：fd 虚拟视图 readlink/reopen 8 项、变体形态 32 项、exe 虚拟链路 1 项、root 深层 1 项、nofollow/excl 1 项——均为 zd_sv.c:1395-2653（M3 `zd_sv::resolve` + proc fd 虚拟视图）的能力面）。

## 6. 生效条件

- 用户明确批准本草案（批准方式不限，但须可追溯，例如在本文件追加批准记录或在后续任务单中明示）；
- 批准后：设计文档 §6 M2 行可改判为"M2a 已完成（按修订 gate），M2b 并入 M3"；Phase 2 报告状态可由 PARTIAL 更新；
- 未批准：一切按原 gate 口径，Phase 2 保持 PARTIAL，M2 不通过。
