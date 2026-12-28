# zd_sv 热路径优化实验协议（2026-12-28）

> 本文件是 `perf/zd-sv-hotpath-20261228` 分支的第 0 步 docs-only 协议提交，先于任何代码修改、构建、探针运行与性能测量。协议冻结后不因结果不理想而修改判据、场景、样本数或探针口径；所有结果按本协议如实报告。

## 1. 基线与边界

- 起点：`proto/zd-sv` 的 `f6cf1212baed2310b9a458a07fd2b55f23069bf2`（旧后端同域对照报告已回填），从该提交新建本地分支 `perf/zd-sv-hotpath-20261228` 与独立 worktree `wt-zd-sv-hotpath`。
- 冻结对象不变：代码 `0b849c0` + 文档 `baf7041`；冻结记录提交 `eb28de8`；本地 annotated tag `accept/20261228/zd-sv-prototype` 仍指向 `eb28de8`；冻结版 arm64 `libzd_sv.so` 90,952 B / SHA-256 `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`；x86_64 仅编译检查（5,840 B / `25c4e64c…0a9e2`）。
- 旧后端：v0.2.7 自研生产 `zd_proot`（不是第三方 proot），`terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so`，785,960 B / SHA-256 `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`。
- 同域对照来源：本地 benchmark-only 分支 `bench/zd-sv-appdomain-oldbackend` 的 `dbd753b6be04d7578d0faf9ea1f2017feff89439`；报告已回填至 `docs/ZD-SV-APP-DOMAIN-OLD-BACKEND-2026-12-28.md`。
- 本轮边界：只做热路径优化。不扩大 trap 覆盖，不改路径、信号或 exec 语义，不放松白名单或隔离规则；不做契约固化、vPTY、Rust 化或生产接入；不改冻结 tag 或冻结库；不 push、不合 `main`、不动 `v0.2.7`；不碰其他 worktree、主工作树已有 WIP 和未跟踪资料。若发现必须越过边界才能优化，停下报告。

## 2. 主判据（v2 对同轮冻结 v1）

主判据只使用六个场景：`open_close`、`stat`、`readlink`、`open_read_close`、`walk_2000`、`mt_open_4x`。每个场景取 25 个计时样本的中位耗时（同一轮四臂测量；每次独立重复 5 个计时轮，共 5 次独立重复）。

通过条件（全部满足）：

1. `geomean(v2_median / v1_median)`（六个场景几何平均）**≤ 0.80**，即整体降耗 **≥ 20%**。
2. 至少 **4/6** 个场景单独满足 `v2_median / v1_median ≤ 0.85`（快 ≥ 15%）。
3. 任一场景中位耗时不得比 v1 慢超过 **5%**（`v2_median / v1_median ≤ 1.05`）。
4. 每个声称改善的场景，在 5 次独立重复中至少 **4 次同向**（以该次重复 5 个计时轮的中位数比较，`v2 < v1` 计为同向）。

冲刺目标：整体降耗 **≥ 30%**（六场景几何平均 ≤ 0.70）。未达冲刺目标但达到通过门槛仍记为通过；未达到通过门槛则记为“未达门槛／阴性”。

`exec_100` 不参与主判据，单独报告。若 `exec_100` 中位数比 v1 慢 10% 以上且重复方向一致，必须停下解释，不能当噪声处理。

`native`、旧 `zd_proot` 的比值只使用本轮同一轮四臂数据报告；不得与上一轮或历史基线数字拼接计算倍数，也不得以历史数字替代本轮对照。

## 3. 四臂同轮测量协议

- 四臂：`native`、冻结版 `zd_sv`（v1，`10c4db1e…2b5540`）、优化版 `zd_sv`（v2，记录新 size/SHA-256）、旧 `zd_proot`（`c6571196…da6a4`）。
- 环境固定：同一台真机 `AD3J023824001723`（HONOR PGT-AN10，Android 17 / API 37，arm64-v8a，PAGE_SIZE=4096）、同一 App 私有 rootfs、同一夹具 `libzd_bench.so`（432,776 B / SHA-256 `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`）、同一 App 域与同一测量协议。
- 场景：`open_close`、`stat`、`readlink`、`open_read_close`、`walk_2000`、`exec_100`、`mt_open_4x`。
- 样本：每场景、每后端、每次独立重复执行 1 轮预热（round 0，保留原始值但不计入中位数）+ 5 个计时轮（round 1–5）；共 5 次独立重复，形成 **25 个计时样本／后端／场景**（另 5 个预热样本保留在原始日志）。
- 轮换：四臂执行顺序在每次重复间轮换／交替；场景顺序按循环偏移轮换。协议预置顺序：
  - R1：`native → v1 → v2 → zd_proot`
  - R2：`zd_proot → v2 → v1 → native`
  - R3：`v1 → v2 → zd_proot → native`
  - R4：`v2 → v1 → native → zd_proot`
  - R5：`zd_proot → native → v2 → v1`
  - 场景列表固定为 `open_close, stat, readlink, open_read_close, walk_2000, exec_100, mt_open_4x`，各次重复内场景循环偏移依次为 `0, 2, 4, 6, 1`（如前面臂顺序与场景偏移同时执行，原始日志记录实际展开顺序）。
- 统计口径：
  - 口径与既有基线一致，使用夹具内 `CLOCK_MONOTONIC`；`exec_100` 按每次 exec 显示 ms，其余显示 µs。
  - 中位数取 25 个计时样本的中位数；同时报告最小–最大值、样本标准差/中位数 CV。
  - 预热轮不计入中位数；**不剔除任何异常轮或慢轮**，R1–R5 全部保留并单列每轮中位数。
  - `ZD_SV_STATS` 在正常计时中绝不设置（默认关闭）；统计模式只在独立、非计时的剖面运行中开启，并明确标注，不混入任何计时读数。
- 启动与身份：
  - 旧后端必须在真实 App 域运行：进程实际 SELinux 为 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（不是 `runas_app`），UID=10161，`Seccomp:2` 且 `Seccomp_filters >= 1`（不得用 root、不得关闭 seccomp/SELinux、不得换宽松域）；若实测不是该域，harness 必须中止并写 `BENCH_BLOCKED=old_backend_domain_or_seccomp_mismatch`，不得产出计时数据冒充同域结果。
  - 四臂均由 App 进程 `ProcessBuilder` 启动测量进程；测量进程不使用 `run-as` 或 root。`run-as` 仅可用于每轮读取结果文本、删除旧结果文件，不得用于启动或包裹任何测量进程。
  - 每次重复记录并校验 UID、SELinux、Seccomp、库/夹具/rootfs 哈希；`zd_sv` 的 guest 读 `attr/current` 若按既有白名单策略返回 `ERR_OPEN`，按同进程 App 域＋UID＋seccomp 校验并如实说明。
- benchmark-only 测试入口：可沿用或扩展 `dbd753b` 的 bench3 harness（独立 benchmark-only 测试入口/测试 APK，不合并其分支夹具进 `proto/zd-sv` 的冻结对象，不改冻结探针逻辑）；冻结版探针脚本 `tools/zd-sv/probe/run-probe.sh` 的功能逻辑不变。

## 4. 先剖面，后动手

- 在写优化代码前，先使用 `ZD_SV_STATS=1` 做独立、非计时的运行，记录各场景的 `traps`／`resolve`／`steps` 与主要耗时分布；统计运行不得同时作为计时样本。
- 候选手段限定在：`RESOLVE_CACHED` 真加速、降低安全拷贝次数/开销、减少重复路径解析、缩短解析路径。
- 实现不得跳过白名单、`..` 归一化、symlink、bind 等检查；不得用扩大 trap 覆盖或改变语义换速度；不得新增第三方依赖；缓存如有必须有界、不得内存泄漏，默认开启须等验收通过。

## 5. 正确性硬门

- v2 构建 arm64 库并记录 size/SHA-256；x86_64 仅编译检查；构建 flags 与冻结版一致（NDK r27 `27.2.12479018`，`--target=aarch64-linux-android35 -O2 -fno-stack-protector -fno-builtin -Wl,-z,max-page-size=16384 -shared -fPIC`）。
- 真机 App 域完整 `run-probe.sh` 必须：
  - `ALL_EXIT_OK=1`、`PROBE_DONE=1`；
  - `ZD_SV_REVIEW4_REGRESS_OK`、`ZD_SV_REVIEW5_REGRESS_OK`、`ZD_SV_REVIEW6_REGRESS_OK` 出现；
  - `ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_GAPS_SMOKE_OK`、`ZD_SV_INSTALL_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK` 全部通过；
  - `BINDS_DUP_GUEST_EXIT=127`、`BINDS_DUP_HOST_EXIT=127`、`BINDS_ROOTFS_ALIAS_EXIT=127`；
  - `APT_EXIT=0`、`DPKG_EXIT=0`、`PYTHON_EXIT=0`、`PY_MP_EXIT=0`、`NODE_EXIT=0`、`NPM_EXIT=0`、`UV_EXIT=0`（以及原有 smoke 各 `*_EXIT=0`）。
- 若引入缓存或快速路径，必须补改名、删除、软链接变更、bind、相对 dirfd、多线程、越界路径等失效／对抗测试并全部通过；若有开关，开关开／关两臂都要跑全量回归，关闭臂须等同冻结版逻辑；默认开启必须在验收通过后才允许。

## 6. 止损与提交链

- 协议提交之后才允许写优化代码；先做一个最小候选并完整测量；若未达门槛，最多再做一次有限修正；仍不达门槛则如实写阴性并停止。不无限加码、不改判据/场景/探针、不做架构大改。
- 每步本地 commit，保留提交链：协议 → 实现 → 回归 → 测量 → 报告。只本地操作，不 push。
- 协议不改冻结对象；优化只在 `perf/zd-sv-hotpath-20261228` 分支进行。

## 7. 原始证据与汇总

- 原始运行值、每轮日志、身份段、CSV、JSON、hash、预热原始值保存在 `%TEMP%\zd_r8_hotpath_bench\`（或同等级本地目录），不清理原始证据；临时日志可清。
- 至少保留：R1–R5 原始结果文本、逐轮/逐样本 CSV（含 warmup 标记）、汇总 JSON/Markdown、身份记录、库/夹具/rootfs 哈希、环境与温度/负载/时间日志、独立剖面日志、完整探针 `app_result.txt`。
- 报告给出：提交链、file:行、改动摘要、剖面读数、六场景＋`exec_100` 的 v1/v2 中位数、最小–最大值、CV、v1/v2 比值与几何平均、四臂同轮比值、原始证据路径与 hash、完整探针读数、新测试、实际墙钟、未做项与残余；明确冻结代码与 tag 未动、未 push。

## 8. 结果判读与声明边界

- 只有主判据全部满足才写“达标”；未满足时正文第一段明确写“未达门槛／阴性”。
- 基线/优化通过只代表冻结版与优化版在该设备、该 rootfs、该夹具与本次协议下有了可复现的对照读数；**不代表**可以替换 proot 或生产 `zd_proot`，**不是安全沙箱**，也不代表现代工具链完整 Android 矩阵、16KB 运行时、P1-C 阻塞清位路径等已通过。
- 旧后端仍是 v0.2.7 自研生产 `zd_proot`（`c6571196…da6a4`），不是第三方 proot；本轮旧后端使用既有基准 tracer 参数，不代表完整生产 launcher 参数矩阵。