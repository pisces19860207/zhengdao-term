PARTIAL

# 证道终端 · 虚席 host 生产等价候选接线报告（2026-12-30）

本单按用户追加约束「先等虚径；和虚径有冲突的先不做，其他的做完后停下」执行：完成了**不触碰虚径并发工作面**的虚席 host 候选适配层、JNI 分发/新可选入口、Kotlin 薄包装、默认关闭开关、`.so`/PROVENANCE 同步、Rust/Kotlin/真机测试与安全门禁；**与虚径 P0-3 启动规划库冲突的真实生产启动链路、App 真实开关入口、APK E4 A/B 未做**，因此首行如实写 `PARTIAL`，不代表生产切换或生产准入放行。

## 1. 基线、分支、HEAD 与边界

- **仓库**：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`；本单独立工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-prod-wiring`。
- **基线**：分支 `proto/zd-sv` 的集成候选提交 `1ac9a88cc5a1c611e6247e59a43a90398c577f8e`。
  - 本单从该基线新建分支 `feat/zd-vseat-prod-wiring-20261230` 与工作树；报告撰写时父提交仍为 `1ac9a88cc5a1c611e6247e59a43a90398c577f8e`。
  - **本地提交**：候选代码、`.so`、PROVENANCE、门禁记录与本报告作为同一个本地提交落在该分支（不 push、不 merge main、不打 tag、不冻结、不删分支/工作树）；本报告无法在自身写入自身提交哈希，HEAD 以 `git log -1 --format=%H` 为准。
- **不得触碰项**：`main=a7e9929`、冻结 tag `d5e7ffc`、主 checkout 的既有脏项均未触碰；未改 `versionCode`/`versionName`、未改生产默认 proot＋内核 PTY。
- **独立复审前提核对**：在仓库既有文档/提交记录中**未找到** `1ac9a88` 已由作者之外独立复审通过的单独文档证据；本单未改动该基线并在此明确登记这一缺口，不把“作者自测通过”当成独立复审结论。完成本单后需交作者之外独立复审。
- **与虚径的并发冲突边界**：
  - 虚径并发工作树 `C:\Users\guoli\AndroidStudioProjects\wt-zd-vpath-prod-launch`（分支 `feat/zd-vpath-prod-launch-20261230`，同基线 `1ac9a88`）正在 `tools/zd-sv/vpath-launch/` 开发 P0-3 启动规划库 `zd_vpath_launch`。
  - 本单**未修改** `tools/zd-sv/**`、`rust/session/**`、`rust/session/Cargo.*`、`zd_sv.c`/`zd_sv_launch` 的任何源码或语义；没有和虚径并发抢改同一 `rust/session` 文件。
  - 因此真实生产启动规划（P0-3 `LaunchSpec` / 路径规划）**未接入**；本单不伪造生产启动链路，只在适配接口保留传输参数并标注为未接项。

## 2. 生产实际调用面盘点（file:line）

### 2.1 真实调用链（默认生产 legacy 路径）

| 层 | 调用点（file:line） | 实际行为 |
|---|---|---|
| App UI/界面 | `app/src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt:788`（`SessionManager.start` 调用）、`:601-632`（`splitPane()`/`closeSplitPane()`）、`:381`（`focusPane`） | 终端页持有 `TerminalViewState`/`TerminalView`，只通过 `SessionManager` 操作会话；分屏/收屏/焦点切换均已有入口。本单不改该文件。 |
| 视图尺寸 | `terminal-core/src/main/kotlin/com/example/zhengdao/zd/compose/TerminalViewState.kt:273` → `terminal-core/.../TerminalSession.kt:132-150` | 视图更新尺寸，首次触发 `initializeEmulator`，后续更新 emulator 并经 `HostBinding.onViewport` 汇总到 `SessionManager.onPaneViewport`（`SessionManager.kt:349-372`）。 |
| 会话启动 | `terminal-core/src/main/kotlin/com/example/zhengdao/terminal/SessionManager.kt:196-247` | `start()` 先 `killInternal`，再调用既有 `prepareLaunchPlan`/`ProotLauncher.buildLaunchPlan`（`:187-188`），经 `SessionHostNative.create(...)`（`:204-210`）创建主 pane；失败抛 `IllegalStateException`。随后创建 `TerminalSession(HostBinding(...))`（`:221-230`）。 |
| 分屏/收屏/焦点 | `SessionManager.kt:281-305`（`splitPane`）、`:308-333`（`closeSplitPane`）、`:336-343`（`focusPane`）、`:430-479`（副 pane/主 pane 退出回收） | 单会话全局模型，最多主 pane=1 + 一个 split pane；`split_pane` 后合并几何再 `resize` 主 pane 发 SIGWINCH；副 pane 退出/关闭后主 pane 恢复整屏。 |
| Kotlin 宿主桥 | `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/SessionHostNative.kt:14-144` | 薄包装 `ZdJni.sessionHost*`：`create`（`:52-70`）、`split`（`:72-79`）、`closePane`/`focus`/`resize`/`write`/`read`/`waitExit`/`restart`/`activePane`/`pid`/`destroy`（`:81-143`）；JNI 不可用或异常时按接口约定返回 `null/false/-1/-2/Int.MIN_VALUE`。本单新增 `configureVseat/setEngine/engine`（`:16-49`）。 |
| Kotlin 私会话 | `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/TerminalSession.kt:30-53`（`HostBinding`）、`:160-213`（`initializeEmulator`，host 分支 `:175-187`） | 绑定宿主 pane 后不再直接 `ZdPtyJni.createSubprocess`；只启动主机读/写/等待三线程（`:263-320`）。 |
| JNI 声明与实现 | `native-core/src/main/kotlin/com/example/zhengdao/zdjni/ZdJni.kt:135-149` → `rust/zdjni/src/session_api.rs:77-716` | 原有 12 个 `sessionHost*` 签名/返回契约保持不变；新增 `sessionHostSetEngine`（`:77-94`）、`sessionHostEngine`（`:98-103`）、`sessionHostConfigureVseat`（`:108-150`）。 |
| Rust 默认后端 | `rust/zdjni/src/session_api.rs:153-215` 的 `HostBackend::Legacy` 分支 → `zd_session::SessionHost`（`rust/session/src/host.rs:534-776`） | `SessionHost::new`（`host.rs:543`）、`split_pane`（`:648`）、`close_pane`（`:681`）、`resize_with_cells`（`:700`）、`restart_pane`（`:733`）、`wait_exit`/`exit_cell`（`:771`/`:600`）、`output_queue`/`take_output`（`:595`/`:606`）、`spawn_runtime`（`:437`）。底层为 proot 子进程 + 内核 PTY master/write fd 副本。 |
| zd_vt 终端核心 | `TerminalSession.kt:425-444`（`appendToEmulator`/`drainOutputToEmulator`）→ `TerminalEmulator.kt:11-55`（`nativeNew`）→ `rust/zdjni/src/term_api.rs` → `zd_vt` | Rust 侧 VT 状态机与屏幕缓冲；`TerminalEmulator` 强制主线程回调、由 `Cleaner` 释放 native 句柄。 |
| 现有虚席 host（未改） | `tools/zd-sv/vseat-host/src/panes.rs:131-401`（`PaneManager`、`split_pane:186`、`restart_pane:224`、`close_pane:254`、`write_input:298`、`resize_pane:303`、`take_output:311`、`wait_exit:359`、`shutdown:369`、`Drop:399`）；`unix.rs:417-1241`（`SessionConfig`、`Session::spawn:697`、`take_output:1114`、`wait_exit:1200`、`shutdown:1241`） | 每 pane 独立 seat/行规程/输出队列/生命周期；`PaneManager` 禁止绕过 host 改 pane 状态；`Drop` 自动 shutdown。本单只读引用，不改实现。 |
| 本单候选适配层 | `rust/zdjni/src/vseat_backend.rs:26-330` | `VseatTransport`（`:26-78`）、`engine_mode/set_engine_mode`（`:80-104`）、`configure_transport`（`:106-118`）、`parse_extra_env`（`:121-147`）、`session_config_from_launch`（`:149-172`）、`VseatHost<B: PaneBackend>`（`:175-330`，含 `new:182`、`split_pane:207`、`close_pane:217`、`focus_pane:221`、`resize_with_cells:225`、`write_input:274`、`poll_output:282`、`poll_exit:291`、`restart_pane:297`、`pane_pid:310`、`shutdown:319`、`Drop`）。 |
| Rust JNI 分发层 | `rust/zdjni/src/session_api.rs:27-48`（`HostBackend {Legacy,Vseat}`、`SharedHost = Arc<Mutex<Option<HostBackend>>>`、`HOSTS: HandleTable<SharedHost>`）；各 JNI 操作在 `:153-716` 按当前 `VseatHost`/`Legacy` 分发 | 默认引擎静态为 `ENGINE_LEGACY=0`；只有 `sessionHostConfigureVseat` 成功且 `sessionHostSetEngine(1)` 成功后的**新建句柄**进入虚席；既有句柄不因查询/开关被改写后端。 |

### 2.2 现有 proot＋内核 PTY 默认链路行为（线程/锁/背压/EOF/退出/重启）

- **线程模型**：
  - `TerminalSession` 每个 pane 启 3 条线程：`ZdTermHostReader[pane]`（`TerminalSession.kt:263-287`，循环 `SessionHostNative.read(..., 200ms)`，>0 写入 `ptyToSession`，0 超时继续，<0 结束并投递 `MSG_INPUT_EOF`）、`ZdTermHostWriter[pane]`（`:289-311`，阻塞读 `sessionToPty`，按实际写入字节推进 `offset`，`written <= 0` 退出）、`ZdTermHostWaiter[pane]`（`:313-320`，`waitExit` 后投递 `MSG_PROCESS_EXITED`）。legacy 旧直接 PTY 分支仍保留读/写/等待三线程（`:215-261`），但生产 `SessionManager` 已统一走 `HostBinding`。
  - 主线程用 `SessionHandler`（`:580-594`）串行排空 `ptyToSession` 到 `zd_vt` 并派发回调；`drainOutputToEmulator`（`:434-444`）以 64KiB 缓冲批量喂入。
- **锁与并发**：
  - `SessionManager` 单线程主 Looper 模型（注释 `SessionManager.kt:19-29,180-191`），跨线程可读字段 `session/secondarySession/activePaneId/hostHandle` 等用 `@Volatile` 或主线程写入约定（`:48-101`）；`TerminalSession.isRunning/getExitStatus` 用 `synchronized(this)`（`:109-122`），输出状态字段只在主 Handler 读写（`:95-104`）。
  - Kotlin `ByteQueue`（`terminal-core/.../ByteQueue.kt:10-93`）用单 `Object` 锁、单生产者/单消费者环形队列；`ptyToSession` 容量 64KiB（`TerminalSession.kt:76`），`sessionToPty` 容量 4KiB（`:77`）；写满时生产者 `lock.wait()` 阻塞，关闭唤醒双方；关闭后已缓冲数据仍可读完，只有空且关闭才返回 -1（EOF）。
  - Rust JNI `HOSTS` 用 `HandleTable`（内部表锁＋每槽对象锁，panic 置失效并摘除，`handles.rs:95-155`）；本单新增 `SharedHost` 内部 `Mutex` 串行化同一会话的宿主元数据；Legacy 读路径先在锁内克隆 `Arc<OutputQueue>`，**释放宿主锁后再阻塞 `queue.take(want, timeout_ms)`**（`session_api.rs:522-545`），Legacy 等待先在锁内克隆 `Arc<ExitCell>`、释放锁后再 `cell.wait()`（`:572-586`），写路径锁内 `dup_write_fd` 后在锁外阻塞 `write_to_fd`（`:404-438`），与基线语义一致。虚席读/等待不持锁阻塞：每 5ms/10ms 取锁轮询后释放锁等待（`poll_vseat_output:449-492`、`sessionHostWait:588-602`）。
- **背压**：输出队列满时读线程阻塞在 `ByteQueue.write`，JNI/PTY 侧自然背压；输入队列写满时调用方阻塞在 `ByteQueue.write`，由宿主写线程消费。没有静默丢弃；队列关闭后 `write` 返回 false 使线程退出。
- **EOF/退出语义**：主线程需同时等到进程退出（`MSG_PROCESS_EXITED`）与读线程 EOF（`MSG_INPUT_EOF`）才 `maybeFinishSession`（`TerminalSession.kt:447-468`）；进程退出后若 PTY 读端被后台子进程占用未 EOF，`EXIT_EOF_TIMEOUT_MS=2000` 强制收尾并计数/日志（`:554-578,596-602`）。收尾会先排空队列、清理资源、再排空一次，再向仿真器写入退出提示 `[Process completed ...]`，异常退出码 `Int.MIN_VALUE` 显示 `(wait failed)`（`:459-463`）。退出码透传为 `exitCode`。
- **重启语义**：JNI 提供 `sessionHostRestart`（`session_api.rs:606-650`），成功返回新 pid/pane id（返回 0），失败抛异常并返回 -1；Kotlin `SessionHostNative.restart` 失败返回 `null`（`SessionHostNative.kt:118-128`）。App 层换会话/重启实际走 `SessionManager.start` 的整会话 `killInternal` + 新建（`SessionManager.kt:196-247,391-413`），不依赖 pane 内 restart 作为默认路径。
- **默认生产不变**：`sessionHostCreate` 在未显式调用新接口时 `engine_mode()==ENGINE_LEGACY`，走原 `SessionHost::new`；`SessionHostNative` 新方法在 App 生产代码中无调用点（`ComposeTerminalActivity`/`SessionManager`/`TerminalSession` 未加调用），默认行为和现有 JNI/公开 API 签名均不变。

## 3. 本单改动文件

| 文件 | 改动 |
|---|---|
| `rust/zdjni/src/vseat_backend.rs`（新增） | 虚席候选适配层：`VseatTransport` 参数校验（空/NUL 拒绝）；`parse_extra_env` 解析 `KEY=VALUE` 并拒绝保留键 `LD_PRELOAD`/`ZD_SV_ROOT`/`ZD_SV_BINDS`/`ZD_SV_HOST_ROOT`/`ZD_VSEAT_FD`；`session_config_from_launch` 将 `LaunchSpec` 映射到 `zd_vseat_host::unix::SessionConfig`；`VseatHost<B: PaneBackend>` 实现主 pane + 单 split pane 的 spawn/split/close/focus/resize/write/read/poll_exit/restart/shutdown；split 行高均分 `split_geometry`（`usable=max(rows,2)`，`top=usable/2`，`bottom=usable-top`），split resize 失败回滚 main；`poll_output` 映射 `TakeResult`；退出映射 code 或 `-signal`；`pane_pid` 只在 alive 且 pid>0 返回；`Drop` 调用 `shutdown`。含 9 项测试，其中 `#[cfg(target_os="android")]` 真实 `zd_vseat_host::unix::Session` 适配测试 1 项。 |
| `rust/zdjni/src/session_api.rs` | 引入 `HostBackend::{Legacy,Vseat}` 与共享槽位；保留全部既有 `sessionHost*` 签名与错误契约；新增 `sessionHostSetEngine` / `sessionHostEngine` / `sessionHostConfigureVseat`；`sessionHostDestroy` 先摘表、取走后端、在锁外 drop，保证读/等待线程持 `Arc` 也能立即 shutdown；Legacy 读/等待保持锁外阻塞语义（本轮自查修正了初版把 Legacy `queue.take` 放进共享锁的问题，已复测）。 |
| `rust/zdjni/src/lib.rs` | `mod vseat_backend;`。 |
| `rust/zdjni/Cargo.toml` / `Cargo.lock` | 新增第一方 path 依赖 `zd_vseat_host = { path = "../../tools/zd-sv/vseat-host" }`（只读静态编入，零新增第三方 crate）；锁文件同步。 |
| `rust/zdjni/build.rs` / `tools/check-security-gates.py` | `zd-jni-source` 摘要口径将 `tools/zd-sv/vseat-host/src/**`、`vseat-host/Cargo.toml`、`vseat-host/Cargo.lock` 纳入（仅只读引用既有第一方 crate）；门禁 Python 同步同口径。 |
| `tools/jni-bridge.tsv` + 生成物 `native-core/src/main/kotlin/com/example/zhengdao/zdjni/ZdJni.kt`、`rust/zdjni/src/bridge_generated.rs`、`docs/JNI-BRIDGE.md` | 登记 3 个新可选 JNI：`sessionHostSetEngine(engine: Int): Int`、`sessionHostEngine(): Int`、`sessionHostConfigureVseat(launcher,preload,root,binds,hostRoot,seatFile): Int`；生成后桥清单共 87 项，`--check` 一致。 |
| `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/SessionHostNative.kt` | 仅新增 `ENGINE_LEGACY=0`、`ENGINE_VSEAT=1`、`configureVseat`、`setEngine`、`engine` 薄包装；现有 `create/split/...` 方法体未改，JNI 不可用时默认返回 legacy/失败关闭。 |
| `terminal-core/src/test/kotlin/com/example/zhengdao/zd/terminal/SessionHostNativeVseatGateTest.kt`（新增） | JVM 单测验证无原生时默认 `ENGINE_LEGACY`、`setEngine(1)` 与 `configureVseat` fail-closed。 |
| `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so` | 用 NDK r27.2.12479018 重编并替换（见 §6）。 |
| `PROVENANCE.md` | §3 `tools/zd-sv/**` 说明更新（`vseat-host` 只读编入 `libzd_jni.so` 默认关闭候选适配层）；§4 `libzd_jni.so` 字节数/SHA-256 同步；追加 §57 候选接线记录。 |
| `docs/ZD-VSEAT-PROD-WIRING-20261230.md`（本报告，新增） | 交付报告。 |

**明确未改**：`tools/zd-sv/**`、`rust/session/**`、`rust/proot/**`、`app/**`、`SessionManager.kt`、`TerminalSession.kt`、`zd_vt` 代码、`libzd_proot.so`、`ProotBinaries.kt`、`versionCode`/`versionName`、生产默认开关。`THIRD-PARTY-LICENSES.md` 未改（无新增第三方依赖或预编二进制）。

## 4. 默认开关证据与未接项

- **静态默认值**：`rust/zdjni/src/vseat_backend.rs:16-19` `ENGINE_LEGACY=0`、`ENGINE_VSEAT=1`、`static ENGINE_MODE: AtomicU8 = AtomicU8::new(ENGINE_LEGACY)`；`:86-104` 仅 `mode=0/1`，`1` 需 `cfg!(unix)` 且已配置 transport，否则 fail-closed 返回错误。
- **Kotlin 默认值**：`SessionHostNative.kt:16-17` 常量 0/1；`:46-49` JNI 不可用返回 `ENGINE_LEGACY`；新增 `SessionHostNativeVseatGateTest` 真机 JVM 单测通过，验证默认 legacy 与切 Vseat fail-closed。
- **App 侧默认未调用**：全仓生产调用点（`ComposeTerminalActivity.kt`、`SessionManager.kt`、`TerminalSession.kt`）未调用 `configureVseat` / `setEngine`，故 App 运行期引擎恒为 `ENGINE_LEGACY`，当前默认行为与生产一致；现有 JNI 签名未变，仅新增可选 JNI。
- **明确未接（与虚径冲突/需后续合流）**：
  1. 虚径 P0-3 `zd_vpath_launch` 启动规划库未接入本单，`SessionHostConfigureVseat` 的真实参数来源（launcher/preload/root/binds/seat_file）尚无生产调用方。
  2. `LaunchSpec.cwd` 未映射到虚席 `SessionConfig`（vseat `SessionConfig` 当前无 cwd 字段，`session_config_from_launch` 未转发）；`VseatHost::resize_with_cells` 当前仅向 seat 转发 rows/cols，cell 像素尺寸参数未下发（vseat host 现有 resize 接口仅 rows/cols）；列为残余/待修项，不伪造已接。
  3. 真实 App UI/APK 的 vseat 开关入口与 E4 A/B 未做；本单不宣称可切换默认 proot 或通过生产准入。

## 5. JNI / App 错误映射

| 接口 | JNI/Rust 行为 | Kotlin `SessionHostNative` / App 契约 |
|---|---|---|
| `sessionHostConfigureVseat` | 参数缺失/空串/NUL/非法 transport 抛 `Runtime` 并返回 -1；成功后仅保存 transport，**不切引擎** | `configureVseat(): Boolean` `runCatching==0`，异常 false；当前无生产调用点 |
| `sessionHostSetEngine` | 仅 0/1；1 需 Unix+transport 已配置，否则抛 `Runtime` 返回 -1 | `setEngine(): Boolean` false；非法/无原生 fail-closed |
| `sessionHostEngine` | 返回 0/1（稳定读原子值） | `engine(): Int`，JNI 不可用/异常回退 0 |
| `sessionHostCreate` | rows/cols<=0 或 >65535、cell 像素<0、非法字符串抛 `Runtime` 返回 0；Vseat transport 未配置/启动失败抛 `Runtime` 返回 0；成功 `info=[pid,pane]` 返回句柄 | `create(): Pair<Long,Spawned>?` 失败 null；`SessionManager.start` 失败抛 `IllegalStateException`（`SessionManager.kt:204-210`） |
| `sessionHostSplit` | 无效句柄/pane/超过 2 pane/后端失败抛 `Runtime` 返回 -1 | `split(): Spawned?` `id<=0` 返回 null；`SessionManager.splitPane` 失败返回 null（`:281-305`） |
| `sessionHostClosePane` | 无效句柄、主 pane、不存在 pane、后端关闭失败抛 `Runtime` 返回 -1；成功 0 | `closePane(): Boolean` 仅 0 为 true；`SessionManager.closeSplitPane` 失败 `ok=false` 并记录日志（`:308-333`，不返回假成功） |
| `sessionHostFocus` | 无效句柄/不存在 pane 返回 false；成功 true | `focus(): Boolean`；`SessionManager.focusPane` 先校验 pane 允许且收到 true 才更新 activePaneId（`:336-343`） |
| `sessionHostResize` | 非法尺寸/负 cell 抛 `Runtime` 返回 -1；无效句柄抛错 -1；Vseat split resize 失败先回滚主 pane 再抛错 | `resize(): Int` 失败/异常 -1；App 现有调用用 `runCatching` 不把错误当成功；Vseat 单 pane/split 几何在测试覆盖 |
| `sessionHostWrite` | offset/length 负/越界/单次 >64KiB 抛 `InvalidArg` 返回 -1；无效句柄/pane/后端写失败抛 `Runtime` 返回 -1；成功返回实际写入字节数 | `write(): Int` 无效/异常 -1，调用方检查 `<=0` 停止（`TerminalSession.kt:297-304`）；Vseat `write_input` 返回消费字节数（空输入 0） |
| `sessionHostRead` | >0 字节数、0 超时、-1 EOF、-2 无效句柄/pane/后端错误；读异常清 pending 返回 -2 不把正常关闭打崩 | `read(): Int` 无效/异常 -2；读线程 `count<0` 退出并送 EOF（`TerminalSession.kt:263-287`） |
| `sessionHostWait` | 有效退出返回 code（Vseat code 或 `-signal`，无信息回退 -1）；无效句柄/pane/错误返回 `i32::MIN` | `waitExit(): Int` 失败 `Int.MIN_VALUE`；`TerminalSession` 显示 `(wait failed)` 并按异常退出收尾（`:459-463,549-578`） |
| `sessionHostRestart` | 参数非法/无效句柄/pane/后端失败抛 `Runtime` 返回 -1；成功 `info=[pid,pane]` 返回 0 | `restart(): Spawned?` 非 0/异常返回 null；Vseat 重启失败有测试不伪造成功 |
| `sessionHostActivePane` / `Pid` | 无效句柄/pane 返回 -1；Vseat 仅 alive 的 pane 返回 pid | `activePane()/pid()` 失败 -1 |
| `sessionHostDestroy` | 幂等摘表，取走后端在锁外析构；Vseat `Drop` → `PaneManager::shutdown`，真实测试确认关闭/重启后 `/proc/<pid>` 消失 | `destroy()` `runCatching`；`SessionManager.destroyHostLocked` 先清状态再调用（`:374-381`） |

## 6. 逐项 0.2.7 终端用法矩阵（真机/App 功能面）

> 口径：不拿旧探针 51 项直接当作 0.2.7 全矩阵。下表的「适配层状态」指本单候选适配/真机适配测试；「App 0.2.7 状态」指真实 `ComposeTerminalActivity`/APK 在虚席链路下的用法。因虚径 P0-3 冲突未接、App 未加开关入口，本轮**没有**构建/安装新 APK，所有 App vseat 全链用法如实标 `NOT_RUN`；默认 legacy 行为保持并由既有单测/门禁回归。

| 0.2.7 用法项 | 适配层状态 | App 0.2.7 状态 | 证据与说明 |
|---|---|---|---|
| 主 pane | 已实现 | NOT_RUN | Vseat 真实 Session 适配测试通过 spawn/pid/read/write/poll_exit；真实测试用 `/system/bin/env` launcher + `/system/lib64/liblog.so` preload + `/system/bin/sh` guest，不是生产 `zd_sv_launch` rootfs 链路；App UI 未接开关。 |
| split 双 pane | 已实现 | NOT_RUN | 真实测试 split 出 pane 2、独立输入输出、focus 切回主 pane、close 副 pane 后 `/proc/<split.pid>` 消失；fake 测试覆盖 split resize 均分、关闭后主 pane 恢复全高、restart 失败不假成功。 |
| 交互 shell | 已实现（基础 sh I/O）；生产链路未接 | NOT_RUN | 真实测试 shell 循环读行回显 `M:...`、`quit` 退出码 3/重启 `exit 5` 返回 5；真实交互 bash/rootfs、提示符/作业控制未在 App 运行。 |
| 作业控制（Ctrl-Z/fg/bg/jobs） | 未验 | NOT_RUN | vseat-host 既有行规程/进程组语义未改；本轮未跑完整作业控制真机场景，不把非本单旧探针结果算入 0.2.7。 |
| TCFLUSH / TCSBRK / TCXONC | 未验 | NOT_RUN | vseat-host seat/termios 测试在主机 45 项内包含 termios ABI/flags 基础覆盖；未做真机定向 TCFLUSH/TCSBRK/TCXONC 与 App 交互验证；待后续补真机证据。 |
| 线程 / 子进程 / EOF | 未验（EOF/子进程退出已验证；guest 多线程未跑） | NOT_RUN | fake 测试 `eof_and_exit_status_mapping` 验证排空尾字节后 EOF、signal 退出 -9、pid 清空；真实测试子进程 close/restart/shutdown 无 `/proc` 残留。guest 内部多线程/后台进程组场景未跑。 |
| 真实屏幕尺寸到 seat 的 resize | 已实现（rows/cols）；待修（cell 像素未下发） | NOT_RUN | 真实测试 resize 100x40 在 split 下主/副均 100x20，seat snapshot 同步；close 副 pane 后 resize 恢复主全高（fake 测试 90x30）。`resize_with_cells` 当前忽略 cell 像素参数（vseat host 既有接口仅 rows/cols），列为待修。 |
| IME / 软键盘 / 快捷栏 / 剪贴板 / 字体缩放 | 未涉及/未验 | NOT_RUN | 这些全在 App/Compose UI 层，本单未改 `app/**`、`ComposeTerminalActivity`、`TerminalView` 等；默认 legacy 保护现有行为，本轮无 vseat App 实际输入验证。 |
| zd_vt 真彩色 | 不涉及后端；zd_vt 已实现 SGR 24-bit | NOT_RUN | `rust/vt/src/emulator.rs:2308,2323,2330` 解析/构造 24-bit 颜色；但 DA1 固定回复 `ESC[?62;22c`（`:1628-1631`，22=ANSI color，未带 ITU/真彩色能力扩展），OSC 10/11/12 支持设置颜色（`:2016-2028`），未做显式真彩色查询应答/App TUI 实跑。 |
| zd_vt alternate screen | 不涉及后端；zd_vt 已实现 | NOT_RUN | `47/1047/1048/1049` 在 `rust/vt/src/emulator.rs:1782-1817`；DECRQM 报告 47/1047/1049（`:1881`，未报告 1048 状态）；未在 App vseat 下跑 TUI。 |
| zd_vt 同步输出（2026） | 不涉及后端；zd_vt 已实现 | NOT_RUN | `set_private_mode 2026`（`:1827`）、`mode_state 2026`（`:1891`）；未 App 实跑。 |
| zd_vt bracketed paste（2004） | 不涉及后端；zd_vt 已实现 | NOT_RUN | 模式设置/查询 `:1826/:1890`；未 App 实跑粘贴。 |
| zd_vt 鼠标（1000/1002/1003/1004/1005/1006/1015） | 不涉及后端；zd_vt 已实现 | NOT_RUN | 模式/编码设置 `:1819-1825`、DECRQM `:1883-1889`；未 App 实跑点击/滚轮/焦点事件。 |
| zd_vt Kitty 键盘 | 不涉及后端；**待修**（未实现） | NOT_RUN | `handle_csi_private` 私模/查询分发（`:1740-1769`）和 `set_private_mode`（`:1772-1830`）无 Kitty keyboard `CSI ? u` / `> u` 协议处理；属后续 zd_vt 增强项，不在本单硬改 shared 终端核心。 |
| zd_vt OSC 52 剪贴板 | 不涉及后端；zd_vt 已实现 | NOT_RUN | OSC 52 命令分派 `:2055`，回调 `CopyToClipboard/PasteFromClipboard` 定义 `:25-28`，文本/载荷上限 `:144-146`；App vseat 下剪贴板实跑 NOT_RUN。 |
| zd_vt 其他查询（DA1/DA2/DSR/DECRQM/窗口尺寸） | 不涉及后端；已实现部分能力 | NOT_RUN | DA1 `:1628-1631`、DA2 `:1473-1476`、DSR `:1645-1659`、DECRQM `:1458/:1858-1901`、XTWINOPS 14/18 `:1903-1918`；未做 App vseat TUI 查询应答实测。 |
| 后台切换 / 锁屏 / 重连 / 保活 / 异常重建 | 未验 | NOT_RUN | 本单未启动 APK/App 会话，无真实前台服务/锁屏/重连/进程重建测试；适配层仅 `destroy`/shutdown 路径有真机适配测试。 |
| 退出无残留 | 已实现（适配层/测试二进制） | NOT_RUN（未跑 App 退出） | 真实测试主/副 pane close/restart/shutdown 后 `/proc/<pid>` 不存在；设备测试结束后已删除 `/data/local/tmp/zdjni-vseat-test`，检查无 `zd-vseat-it-*` 目录、无 `zdjni-vseat|zd-vseat|zd_vseat` 进程、无证道 App 进程。 |

## 7. 测试、构建与门禁读数

| 项 | 命令/环境 | 结果 |
|---|---|---|
| vseat-host 主机单测 | `cargo test --locked --offline` @ `tools/zd-sv/vseat-host`（Windows 主机） | **45 passed; 0 failed; 0 ignored**（本单未改该 crate） |
| Rust 格式（改动文件） | `rustfmt --edition 2021 --check rust/zdjni/src/vseat_backend.rs rust/zdjni/src/session_api.rs` | **通过**。仓库全量 `cargo fmt -- --check` 基线本身非 rustfmt-clean（`build.rs`、`core_api.rs`、`jni_compat.rs`、`term_api.rs` 等既有大量未格式化文件），本单不做全量格式化；`build.rs` 仅追加最小摘要逻辑并保持现风格。 |
| Rust clippy（Android lib） | `cargo clippy --lib --target aarch64-linux-android --offline --locked`（NDK r27，16KB RUSTFLAGS） | **退出码 0**；总计 42 条既有告警，改动文件 `vseat_backend.rs`/`session_api.rs` 0 告警。 |
| Rust 交叉编译检查 | `cargo check --tests --target aarch64-linux-android --offline --locked` + `cargo test --lib --target aarch64-linux-android --no-run --offline --locked` | 通过（`Executable .../zd_jni-bd0341dc2c81ffe5`）。 |
| 真机 aarch64 测试二进制 | 推送到 `AD3J023824001723`（PGT_AN10，Android 17），运行 `/data/local/tmp/zdjni-vseat-test --test-threads=1` | **27 passed; 0 failed; 0 ignored; 0.57s**（原有 18 项 + 新增 9 项 `vseat_backend` 测试，含真实 Session 适配 1 项；Kotlin JVM 门控 1 项另计见下）。真实适配测试 `real_vseat_session_adapter_split_io_resize_close_restart_exit` 用 `/system/bin/env` launcher、`/system/lib64/liblog.so` preload、`/system/bin/sh` guest，验证主/副 pane spawn、独立 I/O、resize 均分、focus、close `/proc` 清理、restart 返回码 5、shutdown 无残留；不是生产 `zd_sv_launch` 链路。测试二进制非 APK；运行后已删除。 |
| Gradle 单测（经 build-lock） | `build-lock.ps1 -Repo ... -Run ":terminal-core:testDebugUnitTest :app:testDebugUnitTest --offline --max-workers=2"` | **BUILD SUCCESSFUL in 6m 30s**（槽位正常释放）。解析 XML：`:terminal-core` 55 个测试类 **427 tests, 0 failures, 0 errors, 94 skipped**；`:app` 24 个测试类 **167 tests, 0 failures, 0 errors, 1 skipped**。新增 `SessionHostNativeVseatGateTest` 1/1 通过（`defaultEngineIsLegacyAndVseatGateFailsClosedWithoutNative`）。 |
| Android lint（经 build-lock） | `build-lock.ps1 -Repo ... -Run ":app:lintDebug --offline --max-workers=2"` | **任务失败（既有基线问题）**：5 errors / 76 warnings / 13 hints；全部 5 个 error 位于未改动的 `app/.../ComposeTerminalActivity.kt:512/514/522`（`RestrictedApi`：项目自继承/调用 `ComponentActivity.dispatchKeyEvent`）；本单改动文件在 lint 文本报告中无告警/错误。未改 App 代码。 |
| detekt | 仓库 Gradle 未配置 detekt 任务/插件 | N/A（未配置，未执行） |
| JNI 签名门禁 | `python tools/check_jni_signatures.py`（Gradle `:native-core:compileDebugKotlin` 生成 class 后） | **通过：87 个 JNI 方法名与完整描述符一致** |
| JNI 桥清单 | `python tools/jni_bridge_manifest.py --check` | **通过：87 项 Kotlin↔Rust 描述符/生成物一致** |
| unsafe 门禁 | `python tools/check-unsafe.py` | **通过：258 处，119 处带 SAFETY 新增/显式说明，其余在已审查基线；允许模块 15 个** |
| 语言纯度/依赖门禁 | `python tools/check-purity-and-deps.py` | **通过**（4 个 Android 生产源集 + Rust 源码、9 个 Cargo 直接依赖、11 个 Gradle 运行时依赖、去 tmux/termux 扫描） |
| 安全门禁 | `python tools/check-security-gates.py` | **通过**（Manifest 导出面、原生产物来源、PROVENANCE/PINNED/JNI 源码指纹、Kotlin 宿主边界、密钥与 CI 权限） |
| zd-sv 声明头门禁 | `D:\Program Files\Git\usr\bin\bash.exe -lc '... bash tools/zd-sv/check-declarations.sh'` | **通过：ZD_SV_DECLARATIONS_OK files=40** |
| 旧 provider/默认路径回归 | 上述 Gradle terminal-core/app 单测（含既有 55 类/24 类既有测试）+ 真机原有 18 项 Rust 测试 | 通过；默认 legacy 未切换 |
| App APK / 真机 App E4 | 未执行 | **NOT_RUN**：因虚径 P0-3 冲突未接生产启动入口，且用户要求冲突项先不做；未构建/安装新 APK，不宣称 App vseat 全链可用或可切默认 |

## 8. `.so` / PROVENANCE / PINNED 更新

- **重编环境**：Windows，NDK `27.2.12479018`，`aarch64-linux-android35-clang.cmd` / `llvm-ar.exe`，Rust `1.99.0-x86_64-pc-windows-gnu`；`RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384'`；`cargo build --release --locked --offline --target aarch64-linux-android -j 2`。构建环境临时目录设置在工作树 `.tmp-build`（已删除）；设置了 `RUSTC_STAGE=1` 规避本机 `proc-macro2` build-script 探针在 Windows 子进程空转（不影响编译产物语义）。
- **最终 `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`**：
  - 字节数：**14,119,968**
  - SHA-256：**`4fe4f3fb10e48a63dfec5df999c69af5730e5e0c34ab923ab311e3488bcfba76`**
  - `llvm-readelf -l`：4 个 `PT_LOAD` 的 `p_align` 均为 **`0x4000`**（16KB 页对齐）。
- **`PROVENANCE.md`**：§4 表格 `libzd_jni.so` 行已替换为上述字节数/SHA-256，并补充说明候选适配层只读编入第一方 `vseat-host`、运行时默认关闭；§3 `tools/zd-sv/**` 行修正「不进入生产 APK」表述；追加 §57 记录本候选。
- **`libzd_proot.so` / `ProotBinaries.PINNED`**：本单只改 `rust/zdjni`，未改 `rust/proot`，两者未重编/未修改；`PROVENANCE.md` 中 `libzd_proot.so` 仍为 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`；安全门禁校验 PROVENANCE/PINNED/JNI 源码指纹一致通过。

## 9. 未做 / NOT_RUN / 残余

1. **虚径 P0-3 真实启动规划库接入未做**（与 `wt-zd-vpath-prod-launch` 冲突边界）：没有改 `tools/zd-sv/vpath-launch`、`tools/zd-sv/**`、`rust/session/**`；`sessionHostConfigureVseat` 目前只有适配层入口，无生产调用方。
2. **App/APK 真实 vseat 开关路径未做**：`ComposeTerminalActivity`/`SessionManager` 没有调用 `configureVseat`/`setEngine`；未构建新 APK、未安装、无真机 App E4 A/B；默认生产仍 proot＋内核 PTY。
3. **适配残余**：`SessionConfig` 未映射 `cwd`；`resize_with_cells` 未向 vseat seat 下发 cell 像素尺寸（只用行列）；`VseatHost` 仅支持主 pane + 单 split pane（与当前 0.2.7 UI 两 pane 一致），不扩多 pane。
4. **0.2.7 终端矩阵中未验/NOT_RUN 项**：作业控制、TCFLSH/TCSBRK/TCXONC 定向真机、guest 多线程/后台子进程、IME/软键盘/快捷栏/剪贴板/字体缩放、zd_vt Kitty 键盘（zd_vt 当前未实现）、App 后台/锁屏/重连/保活/异常重建、App 退出无残留实跑；均在 §6 逐项标明。
5. **门禁缺口**：全仓 `cargo fmt --check` 因既有未格式化文件失败（非本次引入）；Android lint 因既有 `ComposeTerminalActivity.kt` RestrictedApi 5 errors 失败（未改该文件、改动文件无 lint 命中）；detekt 仓库未配置；`check-declarations.sh` 用 Git bash 执行通过。
6. **作者之外独立复审**：本单完成后待提交给作者之外独立复审；本报告不代替复审结论。基线 `1ac9a88` 独立复审文档证据未在仓库找到，已在 §1 登记。

## 10. 清洁回执

- **Git 工作树**：`git status --short` 仅包含本单上述修改/新增文件；无 `.tmp-build`、无构建日志/临时脚本入仓；未触碰主 checkout 既有脏项、未触碰虚径工作树内容；分支 `feat/zd-vseat-prod-wiring-20261230` 未 push、未 merge、未打 tag、未冻结、未删分支/工作树。
- **构建锁**：Gradle 单测与 lint 均经 `_zd-toolroom\02-build\build-lock.ps1` 执行；单测正常释放槽位，lint 任务结束后锁文件已不占用；未杀其他任务 Java/cargo 进程。
- **设备清洁**：使用序列 `AD3J023824001723`；运行前确认设备在线、无并发虚席测试进程；测试后已删除 `/data/local/tmp/zdjni-vseat-test`；复查 `/data/local/tmp` 无 `zd-vseat-it-*`/`zd-vseat-root` 残留（其它早期任务文件未触碰），`ps -A` 无 `zdjni-vseat|zd-vseat|zd_vseat` 进程、无 `zhengdao`/`com.example.zhengdao` App 进程；未启动/安装 APK，无需对 App 执行 force-stop。
