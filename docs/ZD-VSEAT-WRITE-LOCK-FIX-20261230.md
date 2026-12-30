DONE

# 虚席写路径锁内阻塞修复（阻断 1）

- 日期：2026-12-30
- 仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`
- 修复工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-write-lock-fix`
- 分支：`feat/zd-vseat-write-lock-fix-20261230`
- 父提交/基线：`253c9f3c6c92be236d4c12d79457d2f698b9806f`（`wt-zd-vseat-prod-wiring` 保持 clean 只读）
- 未触碰基线：`proto/zd-sv=4924734ea839f4bf3537fcb586a603f49b1c83f9`、`main=a7e99299a6f271711e0e21faa8defad78c5cf2ec`、冻结 tag `d5e7ffc`、主 checkout 既有脏项、`app/**`、`rust/session/**`、`rust/proot/**`、`libzd_proot.so`/`ProotBinaries.PINNED`、版本号、生产默认（仍 `ENGINE_LEGACY`）。
- 本报告只证明「阻断 1 修复 + 背压证据」完成；不表示完整虚席生产接线、App 开关/APK、E4 A/B 或可切生产默认；仍需作者外独立复审，不自行宣布可合并。

> **勘误（2026-12-30 追加，作者外独立复审退回整改）**：`2ac0199` 时点，唯一 Kotlin 调用方 `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/TerminalSession.kt` 的 `ZdTermHostWriter` 仍执行 `if (written <= 0) return`，未适配「`0` = 队列满背压可重试 / 正数 = 部分接受」的新契约；背压时写线程退出，当前 `buffer` 未接受余量被丢弃，后续输入不再消费。**因此下文 §2 所称「调用方保留未接受余下字节重试」在 `2ac0199` 时点不成立**（作者外复审阻断 1）。该调用方契约已由本分支后续提交 `70156787286628c792f7f449039d0cd301565928` 补齐（`HostWritePump` 抽离 + `ZdTermHostWriter` 接入 + 9 项 JVM 行为单测），详见 `docs/ZD-VSEAT-WRITE-CONSUMER-FIX-20261230.md`。以下 §1–§7 保留为 `2ac0199` 时点的历史记录，不删除原结论/评审记录；§2/§5/§6 相关处另附就地说明。

## 1. 原阻断与修复方案

原问题：`sessionHostWrite` 的虚席分支在 `SharedHost` 互斥锁内调用 `VseatHost::write_input → PaneManager::write_input → Session::feed → master.write_all`。master 是阻塞 `UnixStream::pair()`，guest 不读输入或 socket 缓冲满时 `write_all` 在持锁状态下无限阻塞，连带阻塞 `sessionHostDestroy`、读/等待线程及后续 JNI。

修复采用**每 `Session` 有界输入队列 + 固定 1 个非阻塞 writer 线程**：

1. `tools/zd-sv/vseat-host/src/unix.rs`
   - `INPUT_QUEUE_CAP_BYTES = 64 * 1024`（`:433`）、`INPUT_WRITE_CHUNK_BYTES = 16 * 1024`、`INPUT_POLL_TIMEOUT_MS = 10`（`:434-435`）。
   - 新增 `InputQueueState { pending, closed, failed }` / `InputQueue { state, ready, drained }`（`:437-462`），每 pane 一个 `Session` 各自持有队列，最多 2 个 pane、每会话最多 1 个 writer。
   - `input_writer_loop`（`:485-571`）使用 `ffi::send(fd, ..., MSG_DONTWAIT)` 非阻塞写；`EAGAIN/WouldBlock` 时以 `poll(POLLOUT|POLLERR|POLLHUP, 10ms)` 等待；仅在成功写出后才从队首 pop，失败时 `input_queue_fail` 记录错误、清空 pending 并唤醒等待者；队列锁只包围短临界区，不在锁内阻塞。
   - `Session` 增加 `input: Arc<InputQueue>` 与 `writer: Option<JoinHandle<()>>`（`:591-592`）；`ensure_input_writer`（`:1159-1178`）懒启动唯一 writer，线程名 `vseat-w-<guest_pid>`。
   - `Session::try_feed_input`（`:1183-1257`）为非阻塞路径：检查 shutdown/closed/failed；按 `pending.len() + ldisc.pending_len()` 与 64 KiB 上限计算实际接受前缀 `take`；执行 seat state/flush_seq、行规程 `process(prefix)`、echo 翻译、pending_len 发布、把 `out.guest_bytes` 追加进有界队列并 `notify_one`，处理 EOF/信号；返回实际接受字节数。队列满返回 `Ok(0)` 背压；部分接受返回正数值。
   - 原 `Session::feed`（`:1262-1323`）仅保留为旧 host 探针/测试兼容的阻塞入口：循环调用 `try_feed_input`，队列满时等 `drained` condvar，最后等待 writer 排空；JNI 候选路径不再调用它。
   - `Session::shutdown`（`:1518-1546`）改为先置 `shutdown_done`、关闭输入队列并 join writer，再杀 guest 会话、`master.shutdown(Both)`、join reader/diag/reaper；幂等。
2. `tools/zd-sv/vseat-host/src/panes.rs`
   - `PaneBackend::try_feed` 默认实现（`:113`）保留对 `FakePane` 的兼容；`Session` 实现覆盖为 `try_feed_input`。
   - `PaneManager::try_write_input`（`:311`）把 `try_feed` 路由到指定 pane；旧 `write_input`（`:304`）保留。
3. `rust/zdjni/src/vseat_backend.rs`
   - `VseatHost::write_input`（`:274-280`）改调 `manager.try_write_input(PaneId(pane_id), bytes)` 并返回 `Result<usize, PaneError>`，即实际接受字节数而非“全部写完”。
4. `rust/zdjni/src/session_api.rs`
   - 抽出 `close_session_pane`（`:257`）、`write_session_bytes`（`:386-425`）、`destroy_session_handle`（`:717`）；`sessionHostWrite`（`:428-469`）校验 offset/length、越界与单次上限后复制字节并调用 `write_session_bytes`。
   - Legacy 分支保持**锁内 `dup_write_fd`、锁外 `write_to_fd` 阻塞写**（`:398-423`），行为不变；Vseat 分支锁内只做有界行规程/入队，不再触碰 master socket。
   - 删除并重写原 404-405 关于「vseat feed 非阻塞入队」的错误注释，改为准确契约说明（见 §3）。

### 为什么消除锁内阻塞 / 不会换锁继续死锁

- `SharedHost` 互斥锁内 Vseat 路径只执行有界内存操作（行规程、echo 入输出队列、输入队列入队）和向 writer 发条件变量通知，不执行任何 socket 写系统调用；`master` 的阻塞风险完全移出锁外。
- writer 使用 `MSG_DONTWAIT`，guest 不读时只会周期性 `poll(10ms)` 等待；`destroy` 只需拿 `SharedHost` 锁摘除后端，再关闭队列并 join writer。writer 每轮最多 10ms 就会检查 `closed`，因此销毁等待有界。
- writer 与调用方只通过 `InputQueue` 短临界区通信；`shutdown` 顺序为「置 shutdown_done → 关队列唤醒 writer → join writer → kill guest/关 master → join 其它线程」，不持有 `SharedHost` 锁，也不存在交叉等待锁环。
- 内存与线程均有界：每会话输入队列硬上限 64 KiB，每会话最多 1 个 writer 线程（最多 2 pane）。

## 2. 输入与错误契约

- **接受语义**：`sessionHostWrite` 的虚席返回值 `jint` 为本次调用行规程/有界队列**实际接受的字节数**（`>0` 可为部分前缀，`0` 表示队列满背压，调用方保留未接受余下字节重试；不静默丢弃）。行规程/echo/终端状态处理保持原有逻辑；字节顺序在队列 FIFO 与单 writer 下保持；恢复读取后按序送达，无丢失/重复（见 §4 SHA-256 测试）。
  - **就地勘误**：以上为**本轮确定的 JNI 侧契约**；但 `2ac0199` 时点 Kotlin 调用方 `ZdTermHostWriter` 仍是 `if (written <= 0) return`，并未「保留未接受余下字节重试」。调用方适配见 `docs/ZD-VSEAT-WRITE-CONSUMER-FIX-20261230.md`（提交 `70156787286628c792f7f449039d0cd301565928`）。
- **销毁/关闭/过期句柄**：后端已摘除或队列已关闭返回 `-5`/无效句柄等既有错误，经 `session_api.rs` 映射为原 JNI 异常/错误，不返回假成功；`destroy/close/shutdown` 幂等。
- **异步写失败**：writer 在已接受字节之后若后续 `send` 失败，会把错误记录到 `InputQueueState.failed`、清空未写出的 pending 并拒绝后续 `try_feed_input`/`feed`；此前调用已返回的“已接受计数”无法回滚，调用方后续写会得到错误并在输出/退出路径感知。此为本轮明确的残余语义，不宣称端到端事务回滚。
- **Legacy**：仍为锁内 dup fd、锁外阻塞写，默认引擎与既有行为不变。

## 3. 改动文件与关键位置

| 文件 | 改动 |
|---|---|
| `tools/zd-sv/vseat-host/src/unix.rs` | 有界输入队列 + 非阻塞 writer 线程 + `try_feed_input` + shutdown 顺序（`:433-571`、`:1159-1323`、`:1518-1546`） |
| `tools/zd-sv/vseat-host/src/panes.rs` | `PaneBackend::try_feed` / `PaneManager::try_write_input`（`:113`、`:311`） |
| `rust/zdjni/src/vseat_backend.rs` | `VseatHost::write_input` 返回实际接受字节（`:274-280`） |
| `rust/zdjni/src/session_api.rs` | 内部 helper、JNI 写/销毁适配、契约注释修正、新增 5 项 Android 真机测试（`:257`、`:386-469`、`:717-741`、`:742+`） |
| `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so` | NDK r27 重编入库产物（见 §5） |
| `PROVENANCE.md` | §4 同步大小/SHA；追加 §58 记录；`libzd_proot.so`/PINNED 未动 |
| `docs/ZD-VSEAT-WRITE-LOCK-FIX-20261230.md` | 本报告 |

说明：本轮确需修改 `tools/zd-sv/vseat-host/**`（默认关闭的候选适配 crate），未碰 P0-3 的 `tools/zd-sv/vpath-launch/**`、`vpath-host/**`，未改 `app/**`/`rust/session/**`/`rust/proot/**`/版本号/生产默认；对旧 `feed`/`write_input` 接口保留兼容，旧 vseat 测试 45/45 通过，声明门禁 40 文件通过。

## 4. 背压 / 并发 destroy / 恢复顺序 / pane 隔离证据

新增测试已入仓 `rust/zdjni/src/session_api.rs` 的 `#[cfg(all(test, target_os = "android"))] mod tests`，使用真实 `zd_vseat_host::unix::Session`（`/system/bin/env` launcher、`/system/lib64/liblog.so` preload、root `/data/local/tmp/zd-vseat-root`、bind `/data/local/tmp`），每测试独立 seat 文件并在 `Drop` 清理。预注册上界（`:753-756`）：单次写调用 `<=500ms`、destroy/close `<=2s`、恢复超时 `8s`。

构造：guest 先不读（sleep），测试通过真实 `write_session_bytes`/`sessionHostWrite` 共同实现路径写入 printable 规范行载荷（1024B/行，总 1 MiB，SHA-256 `4bda33b5c6e7e6dfed61cbe7f0c5135b7a84b0d15d5b5eed42b07b7764025115`），填满 master socket + 64 KiB 队列后观察背压；guest 恢复读取后重发未接受字节直至 1 MiB 并校验输出 SHA-256。设备序列 `AD3J023824001723`（PGT_AN10 / Android 17）。

**真机完整命令**：
```
adb -s AD3J023824001723 push rust/zdjni/target/aarch64-linux-android/debug/deps/zd_jni-6ee9b72156418a9c /data/local/tmp/zdjni-vseat-write-lock-test
adb -s AD3J023824001723 shell chmod 755 /data/local/tmp/zdjni-vseat-write-lock-test
adb -s AD3J023824001723 shell '/data/local/tmp/zdjni-vseat-write-lock-test --test-threads=1 --nocapture'
```
**最终读数**：`running 32 tests` → **`32 passed; 0 failed; 0 ignored; finished in 4.57s`**，整轮墙钟 `WALL_MS=4763`。关键日志：

- **1 MiB 背压 + 恢复顺序 + 有界写**（`backpressure_then_recovery_preserves_order_and_bounded_write`，`:1118`）：
  `BACKPRESSURE_RECOVERY_OK flood_calls=16 flood_attempted=1048576 flood_zero=15 flood_partial=0 flood_max_call_ms=10 total_calls=402 total_attempted=26296320 zero=373 partial=25 max_call_ms=29 recovery_ms=2287 recovery_zero=358 destroy_ms=20 pid=27032 writer_threads_after=0`
  — 背压期间单次写最多 10ms（≤500ms），队列满返回 0 背压；恢复后 1 MiB 按序送达且 SHA-256 一致；destroy 20ms；writer 线程 0 残留。
- **背压中并发 destroy**（`concurrent_destroy_during_backpressure_bounded_and_clean`，`:1237`）：
  `BACKPRESSURE_DESTROY_OK flood_calls=16 flood_attempted=1048576 flood_zero=15 flood_partial=0 flood_max_call_ms=33 destroy_ms=126 writer_calls=3 writer_errors=1 pid=27043 writer_threads_after=0`
  — 并发写线程持续调用期间 destroy 126ms（≤2s）完成；写线程有界退出、后续写返回失败/非法 handle、destroy 幂等；guest pid 消失、writer 线程 0。
- **split pane 背压不阻塞 main**（`pane_isolation_split_backpressure_keeps_main_io_and_close_bounded`，`:1303`）：
  `PANE_ISOLATION_SPLIT_OK flood_calls=16 flood_attempted=1048576 flood_max_call_ms=10 main_write_ms=0 close_ms=117 destroy_ms=76 split_pid=27093 main_pid=27085`
  — split 背压时 main 写 ≤1ms、main I/O 正常；split close 117ms、destroy 76ms 有界、pid 消失。
- **main pane 背压不阻塞 split 与关闭**（`pane_isolation_main_backpressure_keeps_split_io_and_close_bounded`，`:1362`）：
  `PANE_ISOLATION_MAIN_OK flood_calls=16 flood_attempted=1048576 flood_max_call_ms=8 split_write_ms=0 main_again=65536 main_again_ms=11 close_ms=78 destroy_ms=85 split_pid=27077 main_pid=27067`
  — main 背压时 split 写 ≤1ms、I/O 正常；split close 78ms、destroy 85ms。
- **Legacy 写/destroy 回归**（`legacy_backend_write_destroy_regression`，`:1024`）：
  `LEGACY_OK write_ms=0 destroy_ms=1 pid=27061`
  — 真实 Legacy SessionHost 读 `LREADY`、写 `ping\n`、读 `L:ping`，destroy 后 pid 消失、后续写返回非法 handle。

说明：上述 host 级真实 Session 夹具的 guest fd0/1/2 是直接 socketpair slave（无 `/dev/tty`），因此脚本不能 `stty raw`，载荷使用默认 canonical 模式下可产生真实 `guest_bytes` 的 printable 规范行；测试经由与 JNI 共用的内部实现 `write_session_bytes`/`close_session_pane`/`destroy_session_handle` 验证，不通过真实 Java/JNIEnv 调用 `sessionHostWrite`。

## 5. 旧测试、构建与门禁读数

| 项 | 命令/环境 | 结果 |
|---|---|---|
| `vseat-host` 主机单测 | `cargo test --offline --locked -j 2`（Windows，`tools/zd-sv/vseat-host`） | **45 passed; 0 failed; 0 ignored; 0.07s** |
| `vseat-host` clippy | `cargo clippy --all-targets --offline --locked -j 2` | 通过，0 告警 |
| `zdjni` Android clippy | NDK r27 + 16KB `RUSTFLAGS`，`cargo clippy --lib --target aarch64-linux-android --offline --locked -j 2` | 退出码 0；总计 42 条既有告警，改动文件 0 告警 |
| Rust 格式（改动文件） | `rustfmt --edition 2021 --check` 四个改动 `.rs` | 通过 |
| 真机 aarch64 zd_jni 测试 | 见 §4 | **32 passed; 0 failed**（既有 27 + 新增 5），4.57s |
| JNI 签名门禁 | `python tools/check_jni_signatures.py`（先经 build-lock 跑 `:native-core:compileDebugKotlin --offline --max-workers=2`，BUILD SUCCESSFUL 1m24s） | **通过：87 个 JNI 方法名与完整描述符一致** |
| JNI 桥清单 | `python tools/jni_bridge_manifest.py --check` | **通过：87 项一致** |
| unsafe 门禁 | `python tools/check-unsafe.py` | **通过：258 处（119 处带 SAFETY 新增/显式说明），允许模块 15 个** |
| 纯度/依赖门禁 | `python tools/check-purity-and-deps.py` | **通过** |
| 安全门禁 | `python tools/check-security-gates.py` | **通过**（Manifest 导出面、原生产物来源、PROVENANCE/PINNED/JNI 源码指纹、Kotlin 宿主边界、密钥与 CI 权限） |
| zd-sv 声明头门禁 | Git bash `bash tools/zd-sv/check-declarations.sh` | **通过：ZD_SV_DECLARATIONS_OK files=40** |
| `git diff --check` | 工作树根目录 | 通过 |
| Gradle 全量单测/lint/APK/E4 | — | 本单只改 Rust/默认关闭候选接线，未改 Kotlin/App；未重跑全量 Gradle 单测、lint、APK、E4，**NOT_RUN**（前序 253c9f3 记录见旧报告）。**追加（消费者修复单）**：已跑 `:terminal-core:testDebugUnitTest`（436 tests / 0 failures / 0 errors / 94 skipped）与 `:app:testDebugUnitTest`（167 tests / 0 failures / 0 errors / 1 skipped），新增 `HostWritePumpTest` 9/9；详见 `docs/ZD-VSEAT-WRITE-CONSUMER-FIX-20261230.md` §4 |

### `.so` / PROVENANCE / PINNED

- 重编环境：Windows，NDK `27.2.12479018`（`aarch64-linux-android35-clang.cmd` / `llvm-ar.exe`），`RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384'`，`cargo build --release --locked --offline --target aarch64-linux-android -j 2`，临时目录 `.tmp-build`（已删除）。
- 入库 `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`：
  - 字节数：**14,140,184**
  - SHA-256：**`d83e700943fdd81eb4be936eb3dc4ad04c73220a331e40760daaa7510ac33322`**
  - `llvm-readelf -l`：4 个 `PT_LOAD` 的 `p_align` 均为 **`0x4000`**（16KB 页对齐）。
- `PROVENANCE.md`：§4 `libzd_jni.so` 行更新为上述大小/SHA；追加 §58 记录本轮修复与验证；安全门禁校验 `zd-jni-source:<sha256>` 与当前源码（含 `tools/zd-sv/vseat-host/src/**`）一致。
- `libzd_proot.so` / `ProotBinaries.PINNED`：未改、未重编；仍为 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`。

## 6. 未做 / NOT_RUN / 残余风险

1. **P0-3 LaunchPlan 未接**，App 开关/APK/E4 A/B 未做，生产默认仍 proot + 内核 PTY + `ENGINE_LEGACY`；本轮不宣称生产可切换或可合并。
2. 真机测试为 aarch64 Rust 测试二进制，非 App APK/Java JNIEnv 全链；未执行 App UI 终端矩阵、Gradle 全量单测/lint/APK 构建与安装。
3. host 级夹具的 guest fd 为直接 socketpair（无 vseat preload `/dev/tty`），因此未在夹具内测 `stty raw`/TERMIOS 驱动的原始二进制热路径；canonical 行规程与 1 MiB 背压恢复顺序已验证。
4. 异步 writer 在已返回接受计数后若 `send` 失败，错误通过 `failed` 状态向后续写/阻塞 feed 传播，但此前接受计数无法回滚（见 §2 契约）；未测试设备磁盘满等极端错误注入。
5. 未在设备侧单独交叉运行 `vseat-host` crate 单测（主机 45/45 已过；zd_jni Android 32 项含适配路径）。
6. 作者外独立复审：本报告不替代复审结论，待复审。
7. **（追加勘误）** `2ac0199` 时点 Kotlin 调用方尚未适配 `0` 背压/部分接受契约（见顶部勘误）；该缺口已由 `docs/ZD-VSEAT-WRITE-CONSUMER-FIX-20261230.md` 补齐，仍需作者外复审复核后再谈接入续作/合并。

## 7. 清洁回执

- **分支/基线**：工作树 `C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-write-lock-fix`，分支 `feat/zd-vseat-write-lock-fix-20261230`，父提交 `253c9f3c6c92be236d4c12d79457d2f698b9806f`；本报告与上述改动将同提交，提交后工作树 clean；未 push、未 merge、未打 tag、未冻结、未删除任何分支/工作树。
- **保留原树**：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-prod-wiring` @ `253c9f3` 未触碰；`proto/zd-sv=4924734`、`main=a7e9929`、`d5e7ffc` 与主 checkout 既有脏项未触碰；未碰 P0-3 `vpath-launch`/`vpath-host`。
- **构建锁**：`:native-core:compileDebugKotlin` 经 `_zd-toolroom\02-build\build-lock.ps1` 持有/释放槽位；无并发构建污染。
- **设备清洁**：运行前确认 `AD3J023824001723` 在线且无并发虚席进程；测试后已删除 `/data/local/tmp/zdjni-vseat-write-lock-test`，复查 `/data/local/tmp` 无 `zdjni|zd-vseat` 残留、`ps -A` 无 `zdjni|zd-vseat|zd_vseat|zhengdao` 进程；未安装 APK，无需 force-stop。
- **临时文件**：工作树内 `.tmp-build` 已删除；`git status --short` 仅包含本单 6 个改动文件与本报告。
