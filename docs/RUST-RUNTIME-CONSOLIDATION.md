# Rust 运行时统一化调研：rootfs + 环境初始化 + ProotLauncher

> 日期：2026-12-20
> 状态：**已按此方案实施（T13，2026-12-21 完成并并入 main；下列调研阶段描述为立项时快照）**
> 范围：App 内 rootfs 管理、环境自愈、proot 启动计划；不含 Compose UI、Android 生命周期、rootfs 镜像构建脚本
> 硬约束：**零新增第三方依赖、零新增许可证**（只用 Rust 标准库与仓内已有 crate；不引入 serde、外部 runtime/框架或第三方源码）

## 0. 结论

**可行，且方向正确。** 但当前并不是“重活还在 Kotlin”，而是：

- rootfs 的解包、校验、下载、补丁、原子替换等重活已经在 Rust；
- `EnvSelfHeal` 已基本是 Rust op 的薄包装；
- 剩余主要是 **策略判定 + 流程编排 + 跨语言锁/状态**，约 4000 行 Kotlin（rootfs 12 文件 3028 行 + `ProotLauncher` 622 行 + `ProotLaunchRules` 280 行 + `EnvSelfHeal` 116 行）。

建议目标不是“把 Android 壳也搬进 Rust”，而是：

> **Rust 负责整套运行时状态机：rootfs 检查/规划 → 缓存或下载 → 验签/验 SHA → 解包/补丁 → 原子替换 → 环境自愈 → 生成 proot 启动计划；Kotlin 只负责 Compose UI、Android 权限/目录/通知/进度转发和薄 JNI 调用。**

收益主要来自**单一状态、单一锁、单一类型、单一错误路径**，而不是语言血统本身。Rust 也不是“自动正确”：rootfs 涉及删除、替换、回滚和信任链，必须靠行为夹具和分阶段迁移兜底。

**与 P0–P5 的关系（核实后更正）**：`FEATURE-LEDGER.md` §6.1–§6.9（截至 2026-12-20）显示 P0–P5 的主体工作已经落地：去 tmux 会话宿主、Compose 管理面板/软件页/Agent 页/模型页、ACP 原生会话（Mock 验收）、P5 的门禁/依赖瘦身/`zdhttp`/清 Kotlin 双实现/JNI 收口/proot 矩阵/unsafe 审计均已完成。当前不是“P1–P5 还在排队”，剩下的是 §6.5 汇总的真机/外网/真实 ACP Agent 验收欠账与少量可选项。因此本调研不假设前面压着五期开发，而是 **在收尾验收之外决定要不要另开一个独立的 Rust runtime 收口条目**。

**依赖/许可证**：本次迁移不需要引入任何新 crate 或 Gradle 依赖，也不需要新许可证；现有 `sha2` / `ruzstd` / `tar` / `flate2` / `rustls` / `rustls-platform-verifier` / `libc`（以及 Android 目标下已有 `jni`）已覆盖全部需求；JSON 拼装沿用仓内 `json.rs`，不引 `serde`。任何需要新增依赖的做法一律视为越界，须停下另行确认。

---

## 1. 现状盘点（代码事实）

### 1.1 ProotLauncher / 环境初始化

| 文件 | 行数 | 现状 |
|---|---:|---|
| `terminal-core/.../terminal/ProotLauncher.kt` | 622 | 启动编排：pinned 二进制 SHA/戳校验、rootfs 就绪判定、profile.d 脚本、缓存 bind、banner、proot args/env 拼装 |
| `terminal-core/.../terminal/ProotLaunchRules.kt` | 280 | 纯规则；大部分已转发 `CoreNative.op("proot.*")`，但 **仍保留 Kotlin 字面量回退** |
| `terminal-core/.../terminal/EnvSelfHeal.kt` | 116 | DNS/时区/uv/Hermes wrapper 的薄包装，真实实现在 Rust `env.ensure_*` |

已在 Rust 的部分：

- `rust/core/src/prootrules.rs`：`proot.env`、`proot.base_args`、`proot.shared_storage_bind_args`、`proot.workspace_bind_arg`、`proot.store_root_bind_arg`、`proot.parse_mem_limit_mb`、`proot.mem_limit_prefix`、`proot.guest_command_args`、`proot.rootfs_ready`、`proot.tz_name`、`proot.fallback_env`；
- `rust/core/src/ops.rs`：`proot.startup_script`、`env.ensure_dns`、`env.ensure_timezone`、`env.ensure_uv`、`env.ensure_hermes_wrappers`、`marker.parse/render`；
- `rust/core/src/tmpmanager.rs`（`tmp.ensure`）、`gitaccel.rs`（`gitaccel.*`）、`kb.rs`（资料库刷新）等也已被 `ProotLauncher` 调用。

需要注意的现状问题：

1. `ProotLaunchRules` 在 `CoreNative.op(...)` 返回 null 时会回退到 Kotlin 字面量（env、args、fallback env、tz 等）。这与 `FEATURE-LEDGER.md` §6.0 已定的红线“**不许在 Kotlin/JVM 侧另写一份备用/兼容实现，Rust 不可用就 fail-closed**”不一致；Rust 化时应顺手删除这些回退。
2. 真正的启动副作用仍散落在 Kotlin：写 profile.d 脚本、`/usr/local/bin/hermes` 软链、`zzclean`、`.profile` 骨架、`~/.ignore`、工作区软链、缓存目录搬运、banner 文件。这些逻辑多数没有独立 Rust 状态机，只是逐段 `runCatching`。

### 1.2 rootfs 运行时

Kotlin 侧 12 个文件，共 3028 行：

| 文件 | 行数 | 角色 |
|---|---:|---|
| `rootfs/RootfsIndex.kt` | 476 | 索引抓取/验签/解析；多源策略、`FetchResult` |
| `rootfs/RootfsCache.kt` | 437 | 缓存目录、公共 `Download/证道`、sidecar SHA 优先级、候选选择、清理 |
| `rootfs/RootfsInstaller.kt` | 424 | 安装锁、空间检查、安装/解包/标记/替换编排、残局清理、错误回退拒绝 |
| `rootfs/RootfsDelta.kt` | 389 | 补丁选择、下载/校验/解包/删除清单/标记/替换编排 |
| `rootfs/RootfsDownloader.kt` | 248 | 下载线程、进度回调、重试/多源包装（底层 `httpDownload` 在 Rust） |
| `rootfs/RootfsMarker.kt` | 223 | marker 解析/渲染/读写；大部分已转发 Rust `marker.*`，仍有 Kotlin 回退和文件读写 |
| `rootfs/IndexTrust.kt` | 170 | 签名索引/本地文件/历史记录的信任判定 |
| `rootfs/InstallTrace.kt` | 169 | 阶段、耗时、SHA 次数、日志 |
| `rootfs/OldTreeCleaner.kt` | 167 | 后台线程删旧树、垃圾名扫描 |
| `rootfs/EnvUpdatePolicy.kt` | 144 | 已装 env 与索引/补丁的更新决策 |
| `rootfs/InstallPulse.kt` | 122 | Compose 进度显示（Rust 回调转 UI） |
| `rootfs/GithubMirror.kt` | 59 | 镜像候选（转发 Rust op） |

已在 Rust 的重活：

- `extract.rs`：tar/zstd/gzip 解包、流式 SHA-256、防路径穿越、软/硬链、语义报告；
- `install.rs`：marker 渲染与写盘、原子 `swap`、断点残局清理、旧树清理、行为语义报告；T9/T11 的硬链/mtime/回滚加固都在这里；
- `sha256.rs`、`ed25519.rs`、`zdhttp/`：哈希、验签、第一方 HTTP（下载/多源/续传/代理/取消等）；
- `ops.rs`：`patchinfo.parse`、`patchinfo.parse_deletes`、`rootfs_index.parse`、`fs.clone_tree`、`fs.delete_relative`、`marker.parse/render`、`rootfs.github_candidates`、`rootfs.object_storage_url`；
- `rootfscache.rs`：版本提取、补丁命名、本地候选选择、期望 SHA 候选链；
- `RootfsDelta` 的 `clone_tree`、`delete_relative` 也已走 Rust op。

已在 `FEATURE-LEDGER.md` 记录的关键行为/加固（迁移必须保留）：

- 签名索引 Ed25519 验签 fail-closed；坏签名/无签名/格式坏三态分开；
- 本地包信任链：签名索引 > 本地 `.sha256` sidecar > 本机上次装成的 SHA；不再信任线上 `.sha256`；
- 补丁必须满足 `installed env == patch.from`、`patch info base/new` 与索引一致；
- 解包内 SHA 对账、路径穿越/硬链穿越防护、原子 `swap`、残局恢复、后台删旧树；
- `withInstallLock` / `withPrepareLock` 防止「装到一半开会话」的 TOCTOU；
- 429/T1 起不再在下载后重复全量哈希；Rust 不可用明确失败，不静默回退；
- 共享存储 FUSE 上 uv 缓存不能落入共享存储（`flock` ENOSYS / 软链 EACCES）。

### 1.3 现有测试资产

与本次相关、需要迁移或保留为行为闭包的 Kotlin 测试：

- `terminal-core/src/test/.../rootfs/`：`EnvUpdatePolicyTest`、`InstallFallbackRefusedTest`、`InstallLoopRegressionTest`、`RootfsDeltaTest`、`RootfsDownloaderProgressRaceTest`；
- `terminal-core/src/test/.../terminal/`：`ProotLaunchRulesTest`、`SharedCacheBindTest`、`ZdProotGateTest`；
- `app/src/test/.../terminal/`：`InstallShaGateTest`、`HermesEnvTest` 等。

另有 Rust `core` 主机单测（`cargo test`）和真机 E2E 真值记录（rootfs 13.8 增量更新、冷启动打开终端等）。

---

## 2. 目标架构与边界

### 2.1 分层

```
Compose UI / Activity / Service（Kotlin）
        │  Android 输入 + UI 事件
        ▼
Android 薄壳（Kotlin）
  - filesDir / cacheDir / nativeLibraryDir / 公共目录解析
  - 存储权限 / SharedPreferences / 通知 / 前台服务
  - 将 Rust 事件映射为 InstallTrace / InstallPulse / RunLog / IssueCenter
        │  JNI：CoreNative.op 或少量专用 JNI 函数
        ▼
Rust Runtime（rust/core）
  - runtime 状态机 + 单一操作锁
  - rootfs 策略：更新判断 / 验签 / 缓存 / 下载 / 补丁 / 安装 / 修复
  - 环境自愈：DNS / 时区 / uv / wrapper / profile 脚本 / tmp / banner
  - proot 启动计划：pinned 校验 / 就绪判断 / args / env / fallback
        │
        ├─ extract.rs / install.rs（已存在）
        ├─ zdhttp / sha256 / ed25519（已存在）
        └─ prootrules.rs（扩展为完整计划）
```

### 2.2 建议的 Rust 模块落点（不新增 crate 也可以）

放 `rust/core/src/`，由 `ops.rs` 分发，避免为若干模块再拆 .so：

- `runtime_policy.rs`：`EnvUpdatePolicy`、`IndexTrust` 判定、`RootfsIndex` schema、更新/补丁/重装决策；
- `runtime_cache.rs`：缓存命名、候选、sidecar/remembered SHA、公共目录策略（路径由 Kotlin 传入）；
- `runtime_rootfs.rs`：安装/更新/修复高层状态机（组合 `zdhttp`、`extract`、`install`、`marker`）；
- `runtime_env.rs`：把 `ProotLauncher` 里的环境准备与 `env.ensure_*` 收成一次 `prepare`；
- `prootrules.rs`：保留并扩展为完整启动计划生成（args/env/fallback/就绪判断）；
- `runtime_state.rs`（可选）：进程级操作锁、状态快照、取消标记。

### 2.3 JNI / 契约形式

现状：`CoreNative.op(op, a, b, c, d)` 4 个字符串入参、字符串返回，`zdjni` 已有统一 manifest。建议优先沿用，避免为每个字段加 JNI 接口：

- **入口少**：`runtime.prepare_launch`（传 JSON/分行参数，返回 JSON 计划）、`runtime.rootfs_plan`、`runtime.rootfs_install`、`runtime.rootfs_repair`、`runtime.rootfs_cleanup`、`runtime.status`；
- **返回结构化 JSON**：用现有 `json.rs` 的转义辅助手拼，不引入 `serde_json`（保持仓库“尽量少引依赖”口径）；
- **进度/阶段事件**：若需要实时进度，使用现有进度回调机制（`extract` 已经在回调 JNI），或由 Rust 写状态快照、Kotlin 轮询；**不要在持有操作锁时回调 JVM**，避免回调里查询状态导致死锁；
- 如果未来需要复杂返回值，再考虑专用 JNI 结构体；不建议一开始就增加大量 JNI 项。

### 2.4 Kotlin 壳保留哪些

不搬进 Rust：

- Compose UI、主题、交互、分屏；
- Activity / Service / 通知 / 前台保活 / WakeLock；
- 存储权限判定、`Context` 目录解析、`SharedPreferences` 读取；
- `RunLog` / `IssueCenter` / `InstallTrace` 展示层（Rust 返回结构化事件，Kotlin 决定 UI 文案与跳转）；
- 线程调度器与取消按钮（Rust 做操作锁/取消标记，Kotlin 管 Android 线程和生命周期）；
- `KnowledgeBase.refresh` 的 UI 编排、`OldTreeCleaner` 的后台任务调度（底层删除仍调 Rust）。

**边界原则**：Kotlin 只做 Android 事实采集和 UI 表现；任何“决定装什么、信不信、先做什么后做什么、失败怎么退”的逻辑都进 Rust。

---

## 3. 收益与风险判断

### 3.1 收益

1. **单一类型/契约**：`Env`、`RootfsIndex`、`PatchRef`、`InstallPlan`、`LaunchPlan`、`InstallError` 只存在一份，不再 Kotlin/Rust 各自解析或各自拼默认值；
2. **单一状态机与锁**：安装/准备会话/替换共用 Rust 进程级状态，消除跨语言 `withInstallLock`/`withPrepareLock` 与 Rust 文件操作之间的时间窗；
3. **统一 fail-closed**：删掉 `ProotLaunchRules`/`RootfsMarker` 里遗留的 Kotlin 回退字面量，符合台账 §6.0 红线；
4. **测试更直接**：Cargo 主机单测 + 临时目录夹具可覆盖验签、补丁、原子替换、残局恢复；Kotlin 测试只测 Android 适配与 UI 状态；
5. **可复用**：未来做独立 CLI、桌面宿主或第三方终端壳，直接复用同一 runtime；也是回应“别人拿我们的胶水终端 APP”的底层资产；
6. **代码量结构更合理**：Kotlin 2–3 千行纯流程逻辑下沉后，Kotlin 占比下降、Compose UI 比重上升，语言比例不再“虚高”。

### 3.2 风险与代价

| 风险 | 说明 | 缓解 |
|---|---|---|
| 破坏性路径回归 | rootfs 安装/替换会删除/改名目录；Rust 逻辑错误可能毁环境 | 全程临时目录测试 + 真机备份 + 分阶段切换；先策略后编排 |
| 行为漂移 | args/env 顺序、profile 脚本内容、锁时序、错误文案可能变化 | 先把现状输出冻成 golden fixtures（逐字节）；新旧对比通过后再删旧代码 |
| 信任链走样 | 验签/本地文件信任优先级/补丁校验是安全边界 | 把 `IndexTrust` 负例（无签名/坏签名/格式错/本地 sidecar/remembered）全部做成 Rust 单测 |
| 并发与回调死锁 | 长安装持锁 + JNI 进度回调重入查询 | 操作锁与进度快照分离；绝不在持操作锁时调 JVM；取消用原子标记 |
| Android 依赖渗入 Rust | 路径、权限、通知、SharedPreferences 无法在 Rust 直接拿 | Kotlin 传入纯数据；Rust 不依赖 `Context` / `jni` 业务逻辑 |
| 依赖与许可证 | **硬约束：零新增第三方依赖/零新增许可证**；现有 `sha2`/`ruzstd`/`tar`/`flate2`/`rustls`/`rustls-platform-verifier`/`libc`/`jni` 与 `json.rs` 已够用 | 只使用 std + 仓内已有 crate；不引 serde/外部框架/外部源码；CI `check-purity-and-deps.py` 守住依赖登记；任何新依赖必须先停下确认 |
| 构建/产物门禁 | 任何 Rust 改动都要 NDK r27 重编 `libzd_jni.so` 并同步 `PROVENANCE.md`；CI 校验指纹 | 按 AGENTS.md §1/§2 执行；禁止只改 Rust 不更新 `.so` |
| 迁移范围膨胀 | 顺手改 UI/rootfs 版本/网络协议 | 严格限定“行为不变迁移”；新需求另开条目 |

### 3.3 对“全 Rust 化”的口径

“rootfs 全部 Rust 化”建议定义为：**rootfs 相关的策略、网络、校验、解包、替换、修复、环境准备、启动计划全部在 Rust**。
Android 的目录定位、权限、通知、进度展示和线程生命周期仍由 Kotlin 薄壳承担——这些不是 rootfs 业务逻辑，硬搬过去只会增加 JNI 复杂度。

### 3.4 依赖与许可证约束（硬约束）

- **零新增 crate、零新增 Gradle 依赖、零新增许可证文件/正文**；
- 只用 Rust 标准库 + 仓内已有依赖：`sha2`、`ruzstd`、`tar`、`flate2`、`rustls`、`rustls-platform-verifier`、`libc`（Android 目标另有既有 `jni`，仅保留给 TLS 桥，不扩用）；
- JSON 拼装复用 `rust/core/src/json.rs`（手拼 + `json_escape`），**不引入 serde/serde_json**；
- 不复制外部项目源码，不引入外部 runtime/框架；`tools/check-purity-and-deps.py` 与 `THIRD-PARTY-LICENSES.md` 保持通过；
- 迁移只是把仓内 Kotlin 逻辑改写为仓内 Rust 逻辑，理论上 `Cargo.toml` / `Cargo.lock` / Gradle 依赖声明应保持不变。

### 3.5 外部调研印证（只作参考，不引入任何代码/依赖）

检索到的公开方案与规范都支持“Rust 拥有状态、Kotlin 只做薄 JNI 壳”的分层，但它们的代码/库均**不引入**：

- Android NDK/JNI 指南：JNI 接口应只暴露 native API、明确生命周期、不要随意吞掉 pending exception；对应我们保持 `nativeOp` 单入口 + 返回值错误 JSON，不让 Rust 依赖 Android `Context`；
- crates.io 上的 `mobile-sentinel` 宣称“Rust 决定一切、Kotlin 只执行 thin JNI shim”，与我们的目标边界同型；它是第三方库，**不使用**，仅作为架构合理性的旁证；
- Rust on Android 实践文章提醒 JNI 边界上 panic 会中止进程，需要边界隔离；对应我们阶段 0 的失败路径夹具、`catch_unwind`/错误 JSON 边界与真机回归。

参考链接：

- https://android.googlesource.com/platform/developers/docs/+/refs/heads/master/api-guidelines/ndk.md
- https://crates.io/crates/mobile-sentinel/0.1.1
- https://www.davthecoder.com/blog/rust-on-android-how-to-use-it-debug-it-and-why/

---

## 4. 分阶段迁移方案

### 阶段 0：冻结现状行为（不改行为）

- 固定 `buildLaunchPlan` 在以下场景的 `cmd/args/env/isFallback` 与应写文件清单：未装 rootfs、已装正常、proot 缺失、marker 在但不可执行、存储权限拒绝、共享/仅私有工作区、共享缓存、内存上限开/关；
- 固定 rootfs 流程的结果矩阵：全新安装、缓存安装、本地包安装、增量补丁、已是新版、签名缺失、坏签名、SHA 不符、包损坏、补丁基线不符、替换中断恢复、安装中重入、安装中开会话；
- 保留现有测试，新增 Rust host 测试夹具骨架；
- 产出：golden JSON/文件树清单，作为后续逐字节对比基准。

### 阶段 1：纯策略迁 Rust（低风险）

迁移顺序建议：

1. `EnvUpdatePolicy`：是否最新、走补丁还是全量、重装 env 判定；
2. `IndexTrust`：签名索引/本地 sidecar/remembered 的决策对象；
3. `RootfsIndex` schema 与 `normalizeSignature`、多源 `FetchResult` 判定（网络 I/O 可继续由现有 Rust HTTP 封装）；
4. `RootfsMarker` 的剩余文件读写与解析（复用 `marker.*`）；
5. `RootfsCache` 的选择/清理策略（文件枚举由 Kotlin 传路径列表，或 Rust 直接读传入目录）；
6. `GithubMirror` / `patchinfo` 收口到 Rust 模块，消除 Kotlin 里的回退。

完成标准：相关 Kotlin 文件只剩薄 wrapper；Rust 单测覆盖原有 Kotlin 断言；行为不变。

### 阶段 2：`runtime.prepare_launch`（ProotLauncher + EnvSelfHeal）

新增 `runtime.prepare_launch`，输入纯数据：

- `filesDir`、`cacheDir`、`nativeLibDir`、rootfs 路径、home 路径；
- `workspaceHost`、`workspaceShared`、`storeRoot`、`storageGranted`、`memLimitMb`；
- `pinned` 清单（或 nativeDir + 文件名）
- 可选：`now` / 时区固定 `Asia/Shanghai`。

Rust 内完成：

1. pinned `libzd_proot.so` SHA/戳校验与日志事件；
2. rootfs 就绪/回退判定与 issue 事件；
3. `EnvSelfHeal`：DNS、时区、uv、Hermes wrapper、profile.d、zzclean、git 加固、tmp 校验、banner、`~/.ignore`、`.profile` 骨架；
4. 共享存储/工作区/公共区/缓存 bind，缓存目录 adopt；
5. 生成最终 `cmd/args/env/isFallback` 返回；
6. 锁：准备会话与安装互斥统一在 Rust `RuntimeState`；Kotlin 只把事件显示出来。

Kotlin 侧：

- `ProotLauncher` 变成 `buildLaunchPlan(context)`：收集输入 → 调 op → 映射 `LaunchPlan` + 事件日志；
- 删除 `ProotLaunchRules` 的 Kotlin 回退字面量与 `EnvSelfHeal` 薄包装（或保留 1 行转发）；
- 所有副作用由 Rust 完成，Kotlin 不再自己 `writeText` / `symlink` / `mkdirs`。

完成标准：`ProotLaunchRulesTest` 等旧断言逐条在 Rust golden 中通过；真机冷启动、分屏、Hermes/DSH 启动正常；`libzd_jni.so` 重建与 `PROVENANCE.md` 同步。

### 阶段 3：rootfs 高层状态机（RootfsInstaller / Delta / Cache / Downloader / Index）

这是大头，建议拆 3a–3d：

- **3a 安装/本地包**：`runtime.rootfs_install_local` 接管 `RootfsInstaller.installInto` 的锁、空间检查、tmp、extract、marker、swap、残局清理；
- **3b 索引与更新**：`runtime.rootfs_check_update` 接管索引抓取/验签/`EnvUpdatePolicy`，返回计划（最新/全量/补丁/重装）；
- **3c 增量补丁**：`runtime.rootfs_apply_delta` 接管 `RootfsDelta` 全流程（基线校验、clone、extract skip、删除清单、marker、swap）；
- **3d 下载与缓存**：`runtime.rootfs_ensure_archive` 接管多源/镜像/续传/进度/校验，取消由原子标记控制；缓存清理与旧树清理保留 Rust 实现，Kotlin 仅调度。

完成后 Kotlin 侧：

- `RootfsInstaller`/`RootfsDelta`/`RootfsCache`/`RootfsDownloader`/`RootfsIndex`/`EnvUpdatePolicy`/`IndexTrust` 只剩薄适配或删除；
- 仅保留 `InstallTrace`/`InstallPulse` 的 UI 映射、目录/权限采集、通知/前台服务；
- 用一份 `RuntimeEvent` 流驱动进度条、IssueCenter、日志。

### 阶段 4：清理与门禁

- 删除所有 Kotlin 回退实现与重复解析；
- 更新 `docs/JNI-BRIDGE.md`（若新增 JNI 方法）、`PROVENANCE.md`（.so 指纹）、`README`/`FEATURE-LEDGER`（须用户确认后再入账）；
- 增加行为回归：Rust 主机单测 + 真机 E2E 清单；
- 检查“运行路径不出现新语言/备用实现”的门禁（台账 P5 已规划语言门禁）。

### 粗估

- 阶段 0–2（Proot/env 收口）：约 3–6 个工作日；
- 阶段 3（rootfs 全流程）：约 5–8 个工作日；
- 阶段 4（清理、真机验收、门禁）：约 2–3 个工作日；
- 合计约 **2–3 周**（单人、含测试与真机验收；不含新功能）。

---

## 5. 验收清单（迁移后必须全过）

### 5.1 主机 Rust 测试

- [ ] `proot.env` / `base_args` / 共享存储 / 内存上限 / tz / fallback plan 与旧 golden 逐字节一致
- [ ] `EnvUpdatePolicy` 全分支：最新、全量、补丁、重装、旧 marker 缺 env
- [ ] `IndexTrust`：签名有效、无签名、坏签名、格式错、本地 sidecar、remembered SHA
- [ ] `RootfsIndex` 解析：完整/缺字段/坏 patch/坏签名 base64
- [ ] 补丁流程：基线不符、补丁 metadata 不符、删除清单、swap 回滚
- [ ] `extract` / `install` 现有 104+ 测试保持全绿
- [ ] 锁：安装中重入、安装中 prepare、取消后重试

### 5.2 JVM / 真机验收

- [ ] 冷启动开终端正常（首次安装、已安装、覆盖安装）
- [ ] 双击分屏两个 pane 正常，共享 home/rootfs 正常
- [ ] 全新安装、缓存复用安装、本地包安装
- [ ] 13.7 → 13.8 增量更新，标题栏/`/etc/zhengdao-rootfs.info` 正确翻转
- [ ] 索引缺 `.sig`、坏 `.sig`、缓存被改一字节均被拒
- [ ] 替换中断后重启能恢复旧树；安装中开会话被拒
- [ ] 存储权限拒绝/仅私有模式/共享存储 FUSE 下 uv 缓存仍在私有 home
- [ ] Hermes + DSH 启动、`zzclean`、profile 脚本、banner、DNS/时区正常
- [ ] `libzd_jni.so` 指纹与 `PROVENANCE.md` 一致，CI 全绿

---

## 6. 建议的取舍 / 是否入账

三个选项：

| 选项 | 内容 | 适合 |
|---|---|---|
| **A（推荐）** | 全量统一：阶段 0–4，rootfs + env + ProotLauncher 收进 Rust runtime，Kotlin 薄壳 | 想让底层可复用、结构长期干净、接受 2–3 周迁移成本 |
| **B** | 只做阶段 0–2：ProotLauncher/EnvSelfHeal/纯策略进 Rust，rootfs 高层编排暂留 Kotlin | 想低风险先吃一部分收益 |
| **C** | 暂不迁移，只清理 `ProotLaunchRules`/`RootfsMarker` 等 Kotlin 回退字面量，守住 fail-closed 红线 | 近期不想动启动/rootfs 敏感路径 |

**我的建议**：如果准备把“底层全 Rust”作为长期资产方向，选 **A**，但按阶段 0→1→2→3 逐段合入，每段都能独立回滚。核对台账后更正：P0–P5 主体已完成，当前台面上主要是 §6.5 的真机/外网/真实 ACP Agent 验收欠账，不存在“P1–P5 还在排队挡住本项”的情况；若想先把收尾欠账清完再动，先做 **C** 清掉 Kotlin 重复回退，再排 A。

若用户确认入账，建议在 `FEATURE-LEDGER.md` 里作为独立技术债条目（如 `P6 / T13 Rust 运行时收口`）登记，**与 P0–P5 已落地主体不混批、不改变既有验收欠账**；本调研稿目前不改台账。

---

## 7. 附：关键事实索引

- `ProotLauncher.kt`：`buildLaunchPlan` / `buildLaunchPlanLocked`（622 行）
- `ProotLaunchRules.kt`：Kotlin 回退与 Rust op 转发（280 行）
- `EnvSelfHeal.kt`：4 个薄包装（116 行）
- `RootfsInstaller.kt`：`withInstallLock` / `withPrepareLock` / `installInto` / `extractArchive` / `swapLocked`
- `RootfsDelta.kt`：`tryUpdateFromIndex` / `applyTo`
- `RootfsIndex.kt`：`verifySignature` / `fetchSigned` / `FetchResult`
- `IndexTrust.kt`：`installGate` / 本地包信任优先级
- `rust/core/src/prootrules.rs`：现有纯规则与测试
- `rust/core/src/rootfscache.rs`：现有缓存/SHA 规则与测试
- `rust/core/src/extract.rs` / `install.rs`：重活与语义报告
- `rust/core/src/ops.rs`：`env.*` / `proot.*` / `marker.*` / `rootfs_index.parse` / `patchinfo.*`
- `rust/core/src/zdhttp/`：第一方 HTTP 下载/多源/续传/取消
- `rust/core/src/tmpmanager.rs` / `gitaccel.rs` / `kb.rs`：已被启动/环境路径调用