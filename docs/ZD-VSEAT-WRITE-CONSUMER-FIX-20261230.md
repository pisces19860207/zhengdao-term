DONE

# 虚席写路径调用方契约补齐（复审阻断 1 整改）

- 日期：2026-12-30
- 仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`
- 修复工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-write-lock-fix`
- 分支：`feat/zd-vseat-write-lock-fix-20261230`
- 基线：`2ac0199348d981ec512405b23e22d4f661ecb8bb`（保留为祖先，不改写历史）
- 代码提交：`70156787286628c792f7f449039d0cd301565928`（本报告随其后一个 docs 提交入库）
- 性质：Kotlin-only 调用方适配 + 纯逻辑单测 + 文档勘误；**未改 Rust / 未重编 `.so`**，未回退 2ac0199 的非阻塞队列/writer 修复，未把虚席写改回 `SharedHost` 锁内阻塞。
- 未触碰：`app/**`、`rust/**`、`tools/zd-sv/vpath-launch/**`、`vpath-host/**`、版本号、生产默认（仍 `ENGINE_LEGACY`）；未 push/merge/tag/冻结/删树；`wt-zd-vseat-prod-wiring @253c9f3`、`proto/zd-sv=4924734`、`main=a7e9929`、冻结 tag `d5e7ffc`、主 checkout 既有脏项均未动。

## 1. 原阻断

作者外独立复审对 `2ac0199` 判退回（阻断 1）：`sessionHostWrite` 背压返回 `0`、部分接受返回正数后，唯一 Kotlin 调用方 `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/TerminalSession.kt` 的 `ZdTermHostWriter` 仍执行 `if (written <= 0) return`。背压时写线程直接退出，已读入 `buffer` 的未接受余量被丢弃，后续输入不再消费；旧报告 §2「调用方保留未接受余下字节重试」当时与真实代码不符。

## 2. 修复内容

| 文件 | 改动 |
|---|---|
| `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/HostWritePump.kt`（新） | 抽取 `internal object HostWritePump.pump(...)` 背压重试循环，写函数与睡眠函数均可注入（JVM 单测无需真实等待） |
| `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/TerminalSession.kt` | `startHostWriterThread` 改为调用 `HostWritePump.pump`；`isCancelled = { resourcesCleaned }`，`write` 委托 `SessionHostNative.write`；`COMPLETED` 才继续读下一块，非 `COMPLETED` 退出线程 |
| `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/SessionHostNative.kt` | 补 `write` KDoc：`>0` 部分/全部接受、`0` 队列满背压可重试、`<0` 错误；行为不变 |
| `terminal-core/src/test/kotlin/com/example/zhengdao/zd/terminal/HostWritePumpTest.kt`（新） | 9 项行为单测（见 §3） |
| `docs/ZD-VSEAT-WRITE-LOCK-FIX-20261230.md` | 追加勘误，修订 §2/§5/§6 相关表述；原结论/评审记录保留 |
| `docs/ZD-VSEAT-WRITE-CONSUMER-FIX-20261230.md` | 本报告 |

### 契约与行为（`HostWritePump` / writer 线程）

- `write > 0`：实际接受字节数（可小于请求），仅此时 `offset += written`；余量 `buffer[offset until count]` 按原顺序继续写。
- `write == 0`：队列满背压，**可重试状态**，不是 EOF/错误；不推进 `offset`、不丢弃当前 buffer 余量、不重新从 `sessionToPty` 读、不退出 writer 线程。
- 背压等待：有界毫秒级退避 `2, 4, 8, 16, 20, 20…` ms（`INITIAL_BACKOFF_MS=2`、`MAX_BACKOFF_MS=20`）；每次重试前检查 `isCancelled()`；收到进展后连续 0 计数归零，退避重新从 2ms 起。
- `write < 0`：无效 handle/关闭/错误，`ERROR` 退出；写函数抛异常同样 `ERROR` 退出（原语义）。
- `written > count - offset`：非法返回值按 `ERROR` 处理，不越界推进。
- 清理/关闭：`resourcesCleaned` 置位后在最多一个退避周期（≤20ms）内 `CANCELLED` 退出；`Thread.sleep` 被中断则恢复中断标志并 `CANCELLED` 退出；`sessionToPty` 关闭使阻塞读返回后循环退出。线程生命周期与 `resourcesCleaned` 逻辑未弱化。
- 防御性上界 `maxBackpressureRetries`（默认 `Int.MAX_VALUE`，生产由清理信号收敛；单测可设小值验证不无限循环）。
- 虚席 JNI 仍为非阻塞有界队列入队，`SharedHost` 锁内不阻塞，未引入任何锁内等待。

## 3. 新增测试（`HostWritePumpTest`，9 项，均通过）

1. `0 背压后部分接受再 0 再剩余，字节按序不丢不重且 0 不推进 offset`：脚本 `0,0,3,0,2,5`；断言最终 `abcdefghij` 无丢失无重复、`bytesAccepted=10`、`backpressureRetries=3`、每次调用参数 `(offset,length)` 序列、0 时 offset 不前进、退避 `[2,4,2]` ms（有进展后/前分别计数）。
2. `部分接受时余量继续写，每次只推进已接受字节`：`1,4,5`，断言请求长度不超过余量、无背压不睡眠、拼接结果等于原字节。
3. `负值返回值按错误退出且不推进 offset`。
4. `写函数抛异常按错误退出`。
5. `非法返回值 written 大于余量按错误处理且不越界推进`。
6. `resourcesCleaned 置位后取消退出，不再调用写`。
7. `持续 0 背压有界退避不忙等，清理信号到达即可退出`：8 次 0 后清理，断言睡眠序列 `[2,4,8,16,20,20,20,20]` 均在 `[2,20]`，`CANCELLED`。
8. `持续 0 背压达到重试上限后退出，不无限循环`：`maxBackpressureRetries=3`，4 次写调用后 `ERROR`。
9. `写入前已清理则立即退出不调用写`。

## 4. 验证读数

| 项 | 命令/环境 | 结果 |
|---|---|---|
| 新增单测 | `.\gradlew.bat :terminal-core:testDebugUnitTest --offline --tests com.example.zhengdao.zd.terminal.HostWritePumpTest`（Windows，JDK 构建环境） | **BUILD SUCCESSFUL**；`HostWritePumpTest` 9 tests / 0 failures / 0 errors / 0 skipped（0.049s） |
| `terminal-core` 全量单测 | `.\gradlew.bat :terminal-core:testDebugUnitTest --offline` | **BUILD SUCCESSFUL**；XML 汇总 **436 tests / 0 failures / 0 errors / 94 skipped**（跳过为既有条件用例） |
| `app` 全量单测 | `.\gradlew.bat :app:testDebugUnitTest --offline` | **BUILD SUCCESSFUL**；XML 汇总 **167 tests / 0 failures / 0 errors / 1 skipped** |
| 安全门禁 | `python tools/check-security-gates.py` | **通过**（Manifest 导出面、原生产物来源、PROVENANCE/PINNED/JNI 源码指纹、Kotlin 宿主边界、密钥与 CI 权限） |
| JNI 签名门禁 | `python tools/check_jni_signatures.py` | **通过：87 个 JNI 方法名与完整描述符一致** |
| JNI 桥清单 | `python tools/jni_bridge_manifest.py --check` | **通过：87 项一致** |
| 纯度/依赖门禁 | `python tools/check-purity-and-deps.py` | **通过** |
| `git diff --check` | 工作树根目录 | 通过 |

说明：本次未改 Rust 源、未改 JNI 声明、未改 `.so`，因此未重编 `libzd_jni.so`、未动 `PROVENANCE.md` §4 大小/SHA（安全门禁源码指纹校验通过）。`detekt`/`lint` 在本模块 `build.gradle.kts` 与根配置中未发现对应任务，**NOT_RUN**；未跑 `assembleDebug`/APK 安装/真机 E4，**NOT_RUN**（沿用作者/复审设备证据，本次不改动相关路径）。

## 5. 未做 / NOT_RUN / 残余

1. 安装 APK、真机 App UI/E4 A/B 复测：**NOT_RUN**（本单不要求；真机 Rust host 级背压证据保留在旧报告 §4）。
2. `lint` / detekt / `assembleDebug`：**NOT_RUN**（本单仅 Kotlin 调用方 + 纯逻辑单测；模块未见 detekt 配置）。
3. 未改 Rust：`rust/session`、`tools/zd-sv/vseat-host`、`zdjni`、`libzd_jni.so`、`PROVENANCE.md` 均未触碰；`libzd_proot.so`/PINNED 未触碰。
4. 仍待作者外独立复审；本报告不自行宣布可合并，不表示完整虚席生产接线/App 开关/E4 可切生产默认。

## 6. 清洁回执

- 分支 `feat/zd-vseat-write-lock-fix-20261230`：`2ac0199` 仍为祖先；新提交 `70156787286628c792f7f449039d0cd301565928`（代码+测试）与随后 docs 提交；工作树 clean。
- 未 push、未 merge、未 tag、未冻结、未删任何分支/工作树；其他 worktree 与 `main`/`proto/zd-sv` 未触碰。
