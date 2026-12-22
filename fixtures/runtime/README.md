# Runtime golden fixtures（T13 阶段 0）

本目录是 `FEATURE-LEDGER.md` §6.10（T13 Rust 运行时收口）阶段 0 的行为冻结基准。
**只描述现有行为，不代表新实现已经完成；阶段 1–3 的实现必须逐字节对齐这里的期望值。**

## 文件

- `launch_plan.golden.json`：`ProotLauncher.buildLaunchPlanLocked` 的纯启动计划与副作用清单。
  - 场景：已安装共享/私有/存储权限拒绝/缺 zoneinfo/内存上限开与关；未安装、proot 缺失、proot 不可执行三类回退。
  - `expected.cmd/args/env/isFallback`：逐字节对比基准；`args` 包含固定段、共享存储、工作区、公共区与 guest 命令（npm/pip 缓存不再 bind 共享区，`sharedCacheBinds` 固定为 false）。
  - `writes.installedCommon`：安装态启动准备应落盘/应存在的路径（以 `{rootfs}`、`{home}`、`{wsHost}` 为占位）。
  - `writes.conditional`：条件写/软链/包装器。
- `rootfs_matrix.golden.json`：rootfs 更新/安装流程的结果矩阵。
  - `updatePolicyCases`：最新/全量/补丁/旧标记补写/四类索引失败/非法 env。
  - `downloadGateCases` / `localGateCases` / `shaChoiceCases`：签名索引、本地 sidecar、remembered SHA 的信任优先级与负例。
  - `markerCases` / `indexParseCases` / `deltaCases` / `installerEnvCases`：marker 文本、索引解析、补丁元数据、env 信任锚。
  - `filesystemCases`：marker 根外副本、补丁基线失败不动旧树。

## 使用约定

- 夹具是横跨 Kotlin 与 Rust 的**共享契约**；改动夹具视为行为变更，必须在台账说明并同步双方测试。
- 不引入新语言/新依赖：Kotlin 测试在既有 JVM 单测内读 JSON；Rust host 测试在 `rust/core/tests/runtime_golden.rs` 里以零新增依赖解析同一份夹具。
- 路径占位：`{filesDir}`、`{cacheDir}`、`{rootfs}`、`{home}`、`{wsHost}`、`{storeRoot}` 由测试按 `launch_plan.golden.json.paths` 展开。