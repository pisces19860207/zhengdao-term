状态：PARTIAL

# 证道终端虚席 E4 前收口准备（2026-12-31）

本单从 `052a116`（QA 候选，作者外独立复审候选级通过、阻断 0）出发做 E4 前收口：**修复零内核 PTY 的终端身份根因（真机 `tty` 由 not a tty 修为 `/dev/pts/0`，全屏 TUI 实测可用）、P0-3 两项加固落地、lint 门禁清零、prootexec 残留给出隔离证明与审计路径、release/R8 对照包构建方案与真机冒烟**。本单不宣称完整替代 proot/内核 PTY、不切生产默认、不合并/发版；正式 E4 A/B 需另行预注册并独立复审。

## 1. 基线与分支

- 仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`；工作树 `wt-zd-vseat-e4-prep`（新建）。
- 分支：`feat/zd-vseat-e4-prep-20261231`，从 `feat/zd-vseat-prod-wiring-complete-20261231 @ 052a116c7bd2b79e8a0903a7d198e321fc1e07e4` 新建。
- 现场核对：`proto/zd-sv = 4924734`、`main = a7e9929`、冻结 tag `d5e7ffc` 未动；`wt-zd-vseat-complete @052a116`、`wt-zd-vseat-write-lock-fix @c8ca05d`、`wt-zd-vseat-prod-wiring @253c9f3` 均只读保留；主 checkout WIP 未碰。
- 未 push / 未 merge / 未打 tag / 未改 versionCode-versionName / 未切生产默认；生产 `ENGINE_LEGACY`、`libzd_proot.so` 与 `ProotBinaries.kt PINNED` 未动。
- 052a116 的作者外独立复审记录未在仓库内找到（复审结论「候选级通过、阻断 0、lint 5 error、设备复跑 NOT_RUN、E4/生产前缺口」来自本单任务简报）；本报告如实引用该结论。

## 2. 项1：零内核 PTY 的终端身份 —— 根因定位与修复（本单核心）

### 2.1 根因（真机可复现实测，AD3J023824001723）

在虚席 seat 内实测（python 探针，stdin=seat）：

| 观测 | 修复前值 | 说明 |
|---|---|---|
| `tty` / `ttyname(0)` | `not a tty` / `ENOTTY/EACCES` | glibc `ttyname_r()` 流程被卡断 |
| `readlink(/proc/self/fd/0)` | `/dev/pts/0` ✓ | 虚拟路径已通 |
| `stat("/dev/pts/0")` | dev=5a ino=1 rdev=8800 ✓ | 虚拟身份已通 |
| `fstat(0)` | **dev=7 ino=6561913 mode=socket（宿主真身）** | **根因** |
| `open("/dev/tty")` | ok（有 seat fd 时）✓ | 之前 ENOTTY 是探针 stdin 被 heredoc 换成管道所致，非缺陷 |

根因链：QA 开 `fake_root` → guest 的 `fstat` 走 `zd_sv.c` 的 `identity_fstat_guest()`（只做 raw fstat + uid 改写）；seat fd 的合成 tty 身份（`vseat_fill_fake_stat`）只在另一条 fstat 分支生效，被 identity 分支遮蔽成死代码。glibc `ttyname_r()` 的校验 `fstat(fd).st_rdev == stat("/dev/pts/0").st_rdev` 失败 → 回退扫 `/dev/pts` → 宿主 bind 下 EACCES → 返回 NULL → coreutils `tty` 打印 not a tty。fd0/1/2 实为同一 seat socket 的 dup（`vseat-host/src/unix.rs` pre_exec `dup2(slave_fd, 0..3)`），交互 bash/`[ -t 0 ]`/stty/TIOCGWINSZ 因此本来就正常。

### 2.2 修复（`tools/zd-sv/zd_sv.c` `identity_fstat_guest()`）

在 raw fstat 之前先判 `vseat_fd_is_seat(fd)`：命中即返回合成 tty 身份（`S_IFCHR|0620`、`st_dev=0x5a`、`st_ino=1`、`st_rdev=(136<<8)|0`），与 `stat("/dev/pts/0")` 的合成身份完全一致；`!active || failed` 时返回 `-EIO`。非 seat fd 走原 raw fstat + uid 改写，fake_root 语义不变。

### 2.3 修复后真机复测（新 QA APK，同一设备）

| 项 | 结果 | 证据 |
|---|---|---|
| `tty` / `ttyname(0)` | PASS | `tty_cmd=[/dev/pts/0]`、`ttyname0=/dev/pts/0` |
| `fstat(0)` vs `stat("/dev/pts/0")` | PASS | 两侧 dev=5a ino=1 mode=020620 rdev=8800，`identity_match=True` |
| `/dev/tty` 打开 | PASS | `devtty_open=ok`（O_RDWR） |
| stty / ioctl | PASS | `stty_size=15 48`，TERM=xterm-256color |
| 前台中断 / 作业控制 | PASS | `sleep 100 &` 独立 PGID，`kill %1` → wait=143 |
| 全屏 TUI（python curses） | PASS | box 绘制 + refresh，`curses_ok=1 size=15x48`（此前 nocbreak ERR 是探针把 stdout 重定向到文件所致，非缺陷） |
| 全屏 TUI（less 真程序） | PASS | `less /etc/os-release` 全屏反白、状态栏 `(END)`、`q` 干净退出 |
| 全屏 TUI（top） | 支持受限 | `Error, do this: mount -t proc proc /proc`：guest `/proc` 是宿主 passthrough，procps 读不到 Linux 语义的 /proc/stat 与 per-pid 视图；列支持面限制 |
| `/dev/pts` 目录列表 | 支持受限 | EACCES（宿主 /dev bind 权限）；`ttyname` 不再依赖它，但遍历 `/dev/pts` 的程序受限 |
| 真实 agent CLI | NOT_RUN | rootfs 与 App 均无 agent CLI（`command -v` 空），不冒充 |
| `id` 补充组 | 未改（登记） | 仍为 Android 宿主补充组（1077/3003/9997/20xxx/50xxx/13xxx 等），需 zd_sv 身份层收口，生产前清单 |
| `uname` | 未改（登记） | 宿主内核 5.15.194-android13-8，用户态虚拟化现状，支持面文档需说明 |
| `realpath /sdcard` | 支持受限（登记） | 别名软链下 realpath 报 No such file（`/opt/zhengdao` realpath 正常 = `/workspace`）；内容读写等价已验 |
| 退出/重开/强停 | PASS（沿用 052a116 矩阵） | 本单重装后新会话均 `isFallback` 无回退、无系统 shell |

结论口径：**零内核 PTY 下 `tty`/`ttyname`/`/dev/tty`/termios/winsize/作业控制/全屏 TUI（less、curses 系）可用**；`top` 类 procps、`/dev/pts` 目录遍历、`realpath(/sdcard)`、`id` 补充组、`uname` 为已知支持面限制，不写「已完全兼容」。

## 3. 项2：零 PTY/零 proot 静态残留 —— 隔离证明与审计路径

**未做物理裁剪**（`zhengdao_core` 的 `prootexec`/`runtime_launch` 与 `acpsession`/`acpterm`/`agentstore` 通过 `prootexec::ExecControl`/`spawn_exec` 深度交织，feature 裁剪需动 `rust/core` 多模块并重编生产 .so，超出本单收口边界）；按任务许可给出以下隔离证明与审计路径，**不把「未导出」写成「物理清理」**：

1. QA APK（**收口轮已从 7c3e69d 重打**：debug 级 42,032,338 B / `69459c3e…`；R8 级 11,604,248 B / `c47e6d7b…`）内 `lib/arm64-v8a/` 仅四库（两个 APK 解包实测）：`libandroidx.graphics.path.so`（10096 / `41e9a793…`）+ `libzd_jni.so`（14063864 / `4744dd2e…`，7c3e69d 重编 QA 版）+ `libzd_sv.so`（133312 / `f66a21dc…`）+ `libzd_sv_launch.so`（6496 / `3cfd74ad…`）；**无 `libzd_proot.so`、无 PTY 库**。81a2fa3 旧包（`ab71a191…` / `89848332…`，内含旧 `libzd_jni` `a89182ed…`）**已作废，不得再作为 E4 对照包**（哈希见 §6）。
2. QA `libzd_jni.so` 导出面：`check-security-gates.py` 通过 —— 无 `Java_..._pty` / `Java_..._prootExec` 导出，含 `sessionHostConfigureVseatPlan`/`sessionHostCreate`；`cargo tree --no-default-features --features vseat-qa` 无 `zd_pty`/`zd_session`/`zd_proot`（052a116 既有证据保留）。
3. 运行时进程面（真机本轮实测）：`ps` 仅见 App 进程与 `libzd_sv_launch.so /bin/bash -lc exec /bin/bash -l` 子进程，无 proot 进程；App/guest maps 本轮因设备权限（Android 13 hidepid）读不了，进程级证据以 `ps` + APK 清单 + 导出面为准（052a116 报告的 maps 证据保留）。Kotlin 宿主边界（无 Runtime.exec/ProcessBuilder/WebView）由安全门禁复核。
4. 管理侧可达性审计路径：`zhengdao_core::ops::dispatch`（`rust/core/src/ops.rs`）→ `runtime_launch::dispatch` 的 `runtime.prepare_launch` / `proot.fallback_plan`（后者 cmd 即 `/system/bin/sh` 残留）只被 Kotlin `ProotLauncher.buildLaunchPlan`（`terminal-core/.../ProotLauncher.kt:69`）与 `ProotLaunchRules.kt:65` 调用；QA 变体 `SessionManager.prepareLaunchPlan`（`SessionManager.kt:191-204`）在 `BuildConfig.VSEAT_QA=true` 时返回 `buildQaLaunchPlan`，不调用 ProotLauncher；QA 启动链只走 `configureVseatPlan → plan_launch → sessionHostCreate`（真实 plan 链，无手填 launcher/root/binds/transport）。复审者可用 `grep -rn "ProotLauncher.buildLaunchPlan\|proot.fallback_plan" terminal-core/src/main` + QA 变体 `BuildConfig.VSEAT_QA` 门控复核；App 管理页仍编译生产 proot/PTY 引用，物理清理列入后续单。

## 4. 项3：Lint 与构建门禁

- 5 个既有 `RestrictedApi` error（`ComposeTerminalActivity.kt` dispatchKeyEvent 覆写 + 两处 super 调用）处理：androidx.core 的 `ComponentActivity.dispatchKeyEvent` 标了 `@RestrictTo(LIBRARY_GROUP_PREFIX)`，但它是带 `@CallSuper` 的框架回调，应用层覆写合法（覆盖 + super 均被误报）。修复 = **只在该函数上加 `@SuppressLint("RestrictedApi")` 并注释理由**，不全局放宽 RestrictedApi 检查（其余受限 API 用法仍会被拦截）；替代方案（去掉 dispatchKeyEvent 挂钩会丢硬件键盘预拦截；升级 androidx 属依赖变更按用户惯例不擅自做）。
- 复跑 `:app:lintDebug`：**0 errors, 76 warnings, 13 hints**（warnings/hints 与 052a116 基线相同）。
- 单测复跑（Kotlin 改动后）：`:app:testDebugUnitTest` 167/0/0/1 skipped；`:terminal-core:testDebugUnitTest` 436/0/0/94 skipped —— 与基线读数一致。
- 独立复审阻断修复（§9）无 Kotlin / 构建脚本改动，lint 与 Kotlin 单测读数沿用上表，未重跑。
- 静态门禁全绿（本单最终源码复跑）：`check-security-gates.py` 通过（新 .so 指纹/PROVENANCE/PINNED 一致、QA 导出面干净）；`jni_bridge_manifest.py --check` 88 项；`check_jni_signatures.py` 88 个描述符一致；`check-unsafe.py` 258 处；`check-purity-and-deps.py` 通过；`check-declarations.sh` files=44；`git diff --check` 0。
- detekt：仓库未配置，如实记录（不伪称通过）。

## 5. 项4：P0-3 加固（本单落地）

1. **`vpath-host --input-file` 计时前阻塞**（`tools/zd-sv/vpath-host/src/main.rs` + `lib.rs`；独立复审阻断 1 已按 §9.1 修复）：
   - 超时计时起点（`Instant::now`）前移到 `--input-file` 处理之前，输入耗时计入同一 timeout 预算；
   - `VpathSession::write_input_until(data, budget)`（`lib.rs:579-693`，其中 `write_input_until_nb` 结束于 `lib.rs:693`）：写入窗口内临时把 fd 置 `O_NONBLOCK`（fcntl 置/恢复，结束恢复原 flags），`poll(POLLOUT)` 限界且**检查 revents**（POLLERR/POLLHUP/POLLNVAL 报错、EINTR 重试、pr==0 超时报错）；write `n==0` 报错；EAGAIN 回 poll 剩余时间不忙等；**只有全量写完才返回 Ok**，超时/错误一律 Err（带已写字节数）——不再出现「部分写后 break 返回 Ok」的假成功；
   - `main.rs` `--input-file` 处理（`main.rs:386-393`）写后经 `ensure_input_complete`（`main.rs:237`）校验完整写入，不完整即报错并 125 退出，不再把 n 静默记入 input_bytes；
   - 读取前先 `fs::metadata` 拒绝非普通文件（FIFO 等会让 `fs::read` 阻塞；沿 81a2fa3，未改）；
   - 测试（`#[cfg(unix)]`）：512 KiB **成行**输入 + 400 ms 预算必须超时 Err 且消息不得声称写完（`lib.rs:860`；原纯无换行 `'a'` 流会被 canonical tty 的内核溢出路径直接丢弃、永不反压，复审 Linux 实跑 `Ok(524288)` 即此假象）；小额写入成功（`lib.rs:889`）；guest 退出后写入必须报错（`lib.rs:900`，覆盖 POLLHUP/EIO 错误路径）；main 完整性校验单测（`main.rs` `input_complete_tests`）。EAGAIN/EINTR 分支无确定性故障注入测试，靠超时用例间接覆盖（如实登记）；
   - 验证：三 crate `cargo check --target aarch64-unknown-linux-gnu --all-targets` 通过（仅类型检查，未链接未实跑）；**Linux 实跑 NOT_RUN**（本机无 Docker/云主机；WSL 已装但缺「虚拟机平台」功能，用户明确不授权启用，见 §8.1），`write_input_until_times_out_when_guest_not_consuming` 的 Linux 独立实跑确认仍留待 §9.5 清单。
2. **`vpath-launch` rootfs 中间路径软链校验**（`tools/zd-sv/vpath-launch/src/lib.rs`；独立复审阻断 2 已按 §9.2 修复）：
   - `ensure_real_dir_under(rootfs, path, create, what)`：从 rootfs 向下逐段 `symlink_metadata` 拒绝软链、缺段逐级补建（沿 81a2fa3，未改）；
   - 应用到全部 rootfs 内锚点：`rootfs/root`、`rootfs/tmp`、`rootfs/run/zd-shm`（/dev/shm 私有绑定源）、`rootfs/run/zd-proc`（身份落盘）、`rootfs/etc`、guest store 锚点、guest cwd 锚点（沿 81a2fa3，未改）；
   - 阻断 2 修复：`TempTree::new` 预建 `rootfs/run`、`rootfs/root`（`lib.rs:948-949`），两个 `#[cfg(unix)]` 回归用例（`lib.rs:1258` 中间软链 run/opt 拒绝、`lib.rs:1286` cwd 锚点逐级校验）的 `remove_dir_all` 不再 NotFound；未删测试、未改断言；
   - 验证：Windows 宿主实跑 7/7 通过（非 unix 用例）；unix 门控 4 用例 Linux 实跑 NOT_RUN（原因同上）；Linux 目标类型检查通过。
3. **旁路复核**：QA 无手填 launcher/root/binds/transport（`SessionManager.startQaVseat` 只传 rootfs/home/workspace/storeRoot/nativeDir/guestCwd/memLimit/flags/seatDir，cmd/args/env 由 JNI 内 `plan_launch` 生成）；真机启动日志与 `libzd_sv_launch.so /bin/bash -lc exec /bin/bash -l` 进程行证明真实 plan 链生效（沿 81a2fa3 实测，未重跑）。
4. 本单未把旧 kernel PTY 带回（QA 变体特性集与 JNI 导出面未变）。
5. **产物边界依据**：本轮阻断修复仅触及 `tools/zd-sv` 宿主测试/候选代码——`zd_vpath_host` 不是任何 .so 的依赖（`rust/zdjni` 只依赖 `zd_vseat_host` 与 `zd_vpath_launch`）；`zd_vpath_launch` 的改动全部位于 `#[cfg(test)]` 测试模块，**生产行为零改动**。但 `tools/zd-sv/vpath-launch/src` 在 `check-security-gates.py` 的 `zd-jni-source` 源码指纹口径内（实测：修复后指纹 `ddfc194b…` 失配、回退基线后门禁通过），按 AGENTS §1 与原构建链**重编两个变体 `libzd_jni.so`**（NDK r27.2.12479018、16KB 页对齐、`--release --locked`，本机同提交）：字节数不变（14,226,592 / 14,063,864），仅内嵌指纹与 SHA-256 前进——生产 `f0b9fdb0…`、QA `4744dd2e…`；`PROVENANCE.md` §4 两行已同步；`libzd_proot.so` / `ProotBinaries.kt PINNED` / `libzd_sv.so` / `libzd_sv_launch.so` 未动。复跑 `check-security-gates.py` 通过、`check_jni_signatures.py` 88 项一致。§6 两个 QA APK 收口轮已从 7c3e69d 重打并更新哈希（81a2fa3 旧包作废，见 §6）。

## 6. 项5：Release/R8 与同条件对照准备

- 生产 0.2.7 / 生产 debug 保持不动；`ENGINE_LEGACY` 默认不变。
- 新增 **`vseatqaRel` buildType**（`app/terminal-core/native-core/core` 四模块同步）：`initWith(release)` → R8 + 资源收缩 + 不可调试，`applicationIdSuffix=".vseatqa"`、`versionNameSuffix="-qa"`、debug 签名、`VSEAT_QA=true`、jniLibs 指向 `src/vseatqa/jniLibs`。用途：E4 首启/性能对照以 R8 包为准，**不得用 debug 包充数**。
- 产物（`app/build/outputs/apk/`）：

| 包 | 大小 (B) | SHA-256 | 备注 |
|---|---:|---|---|
| `vseatqa/app-vseatqa.apk` | 42,032,338 | `69459c3e8ebcb7c2cc21cd2af3712090bb7a8f32e6bed1b5ab5d46a986790b47` | debug 级、可调试（run-as 取证）；7c3e69d 重打（mtime 2026-12-31 13:15），**81a2fa3 旧包 42,032,331 / `ab71a191…` 作废** |
| `vseatqaRel/app-vseatqaRel.apk` | 11,604,248 | `c47e6d7bbafbd2a7d57f006937f000bb9083d3e2da97ed62eef42090381f1199` | R8/release、包名 `com.example.zhengdao.term.vseatqa`、versionCode 28 / versionName `0.2.7-qa`、标签「证道终端 QA」、debug 签名；badging 无 `application-debuggable`（对照 debug 包有）、1 个 dex、R8 9.4.14 mapping 39,842,121 B；7c3e69d 重打，**81a2fa3 旧包 11,604,244 / `89848332…`（内含旧 `libzd_jni` `a89182ed…`）作废** |

- 构建命令：`./gradlew :app:assembleVseatqa :app:assembleVseatqaRel --offline --max-workers=2 --no-build-cache`（收口重打 2026-12-31 13:15，BUILD SUCCESSFUL 1m19s，exit 0，14 executed / 246 up-to-date；R8 任务输入未变 UP-TO-DATE，mapping 与包内 dex 对应）；Rust 产物重建见 §7。
- 包内核验（aapt2 36.0.0 badging + 解包 sha256sum）：两包包名/版本一致、包内 `libzd_jni.so` = `4744dd2e…`（7c3e69d 重编 QA 版）、`libzd_sv.so` = `f66a21dc…`、`libzd_sv_launch.so` = `3cfd74ad…`、`libandroidx.graphics.path.so` = `41e9a793…`，与 PROVENANCE §4 / §7 期望逐一相符。
- 真机冒烟（AD3J023824001723）：R8 包安装后主界面/授权检查/「安装 Debian 环境 已完成」/打开终端 → 会话 `root@localhost:~#` 正常、`libzd_sv_launch.so /bin/bash` 子进程存在 —— **R8/ProGuard 未破坏 JNI 与虚席链**。
- legacy 对照方案：同机同 rootfs 用已安装生产 `com.example.zhengdao.term` 0.2.7（versionCode 28，卸载前实测在位）作为 legacy/proot+内核 PTY 侧；正式 E4 A/B 需单独预注册、同机同 rootfs 同日交替顺序、独立复审 —— 本单不自行宣称 E4 A/B 通过。
- 设备收尾：QA 包（debug/R8 两轮）测试后已卸载、无 `libzd_sv_launch.so`/proot 残留进程；生产 0.2.7 保留在位（`versionCode=28 versionName=0.2.7` 实测）。**修正（独立复审发现，前文「探针脚本与输出文件已删」表述不实）**：作者自建的探针脚本 `/sdcard/Download/证道/e4probe.sh`（1,742 B，2026-12-31 10:26）上一轮设备未连接未删。**收口轮（2026-12-31 13:13，设备 AD3J023824001723 在线）已删除并记录回执**（详见 §9.4），生产包在位、QA 包未安装、无残留进程。

## 7. 原生产物重建（NDK r27.2.12479018，本机同提交）

| 产物 | 大小 (B) | SHA-256 |
|---|---:|---|
| 生产 `libzd_jni.so`（`native-core/src/main/jniLibs`） | 14,226,592 | `f0b9fdb0619b9a7060338106aa893654114749df47e16f3d8ba595f4227858fd` |
| QA `libzd_jni.so`（`native-core/src/vseatqa/jniLibs`，`--no-default-features --features vseat-qa`） | 14,063,864 | `4744dd2ea4e00f1929b89559ba586bdd8df5701e246ef16451fa27e6821dfca9` |
| QA `libzd_sv.so`（`terminal-core/src/vseatqa/jniLibs`，`tools/zd-sv/build-proto.sh`） | 133,312 | `f66a21dcd70ded9189de47a4d71c4897b7846f60967bd338f96603bcd59e8f9c` |

`libzd_sv_launch.so` 未改（SHA `3cfd74ad…` 不变）；`ProotBinaries.kt PINNED` 与生产 `libzd_proot.so`（`c6571196…`）未动；`PROVENANCE.md` §4 三行已同步。Rust 重建命令：QA `cargo build --release --locked --target aarch64-linux-android --no-default-features --features vseat-qa`；生产同命令（默认 features）；`RUSTFLAGS` 16KB 页对齐（`max/common-page-size=16384`）。注意：本机 cargo 构建 ring 需 `TMP/TEMP` 指向工作区内目录（NDK clang 对 `%TEMP%` 建临时文件被拒），已在新构建中实测规避。

## 8. 未做项与残余（生产前清单，接 052a116 §6）

1. **Linux 单测执行 NOT_RUN（口径修正）**：`vseat-host` 源码实数 **53** 个 `#[test]`（本报告原写 45 是 Windows 下可见数，漏计 `#[cfg(unix)]` 门控用例，已按源码计数修正）；`vpath-launch` 共 11 = 9 既有 + 本单新增 2 个 `#[cfg(unix)]` 回归用例（中间软链 run/opt 拒绝、cwd 锚点逐级校验）；`vpath-host` 共 5 = `write_input_until` 3 + 输入完整性校验 2。Linux 实跑全部 **NOT_RUN**，原因：本机无 Docker、无云主机 SSH；WSL 2.6.1 已装但缺「虚拟机平台」Windows 功能，用户本轮明确选择不授权启用。已做的替代验证（不等价于 Linux 实跑，不冒充实跑）：三 crate `cargo check --target aarch64-unknown-linux-gnu --all-targets` 全部通过（类型检查，未链接未实跑）；`vpath-launch` 非 unix 用例 Windows 宿主实跑 7/7 通过。
2. **prootexec/runtime_launch 物理裁剪未做**：隔离证明与审计路径见 §3；物理清理需动 `rust/core` 多模块并重编双变体 .so，列后续单。
3. **`id` 补充组 / `uname` / `realpath(/sdcard)` / `/dev/pts` 遍历 / `top`（/proc 语义）**：支持面限制，见 §2.3，不写「已完全兼容」。
4. **真实 agent CLI**：设备与 rootfs 均无，AGENT_CLI=NOT_RUN。
5. **正式 E4 A/B**：需预注册、同机同 rootfs 同日交替、独立复审；本单只交付可复现对照包（§6）。
6. **052a116 未验项沿用**：字体缩放捏合、锁屏/后台长保活/Activity 重建、读超时/EOF 2s 兜底、App 用户可见开关、生产默认切换 —— 均未在本单范围。
7. **独立复审**：本单为作者续作，需作者外独立复审门禁与设备矩阵后再谈合并/切默认/发版；生产 NO-GO 不变。

## 9. 独立复审阻断修复回执（2026-12-31 追加提交）

独立复审（作者外）判 `81a2fa3` 退回、阻断 2 项；本节为修复回执。修复范围仅限两项阻断 + 报告/残留修正，不新增范围、不合并、不切默认、不发版、不 push。报告首行维持 `PARTIAL`：Linux 实跑缺失且独立复审未通过，不写 DONE、不宣称「加载完成/E4 通过」。

### 9.1 阻断 1：`write_input_until` 阻塞写与假成功 —— 代码层已修，Linux 实跑 NOT_RUN
- 根因：① `poll(POLLOUT)` 后未检查 revents；② master fd 阻塞模式，poll 返回后 write 仍可越过 deadline 阻塞；③ n==0 / 部分写后 EAGAIN 直接 break 返回 `Ok(written)`，是假成功；④ main 未校验完整写入，n 被静默记入 input_bytes；⑤ 原超时测试用纯无换行 512 KiB `'a'` 流，canonical tty 内核溢出路径直接丢弃该输入（永不反压），复审 Linux 实跑 `Ok(524288)` 即此假象。
- 修法（file:line）：`vpath-host/src/lib.rs:579-612` fcntl 临时置 `O_NONBLOCK`、结束恢复原 flags；`lib.rs:614-693` 重写有界写循环：revents 异常（POLLERR/POLLHUP/POLLNVAL）报错、poll EINTR 重试、pr==0 超时 Err、write n==0 Err、EAGAIN 回 poll 剩余时间（不忙等）、**仅全量写完才 Ok**；`main.rs:386-393` + `ensure_input_complete`（`main.rs:237-245`）校验完整写入，不完整 Err → 125 退出；测试数据改 64 字节成行（`lib.rs:847-857`）使反压真实成立。不改 QTA/终端协议，不回退旧路径，`write_input` 阻塞语义不变。
- 测试：超时回归（`lib.rs:860`，含「超时消息不得声称写完」反假成功断言）、小额成功（`lib.rs:889`）、guest 退出后必须报错（`lib.rs:900`，覆盖 POLLHUP/EIO 路径）、main 完整性校验单测（`main.rs` `input_complete_tests`）。
- 验证：`cargo check --target aarch64-unknown-linux-gnu --all-targets` 通过；**Linux 实跑 NOT_RUN**（原因 §8.1），该用例 Linux 实跑读数留待 §9.5。

### 9.2 阻断 2：TempTree 缺目录 —— 已修
- 根因：`TempTree::new` 只建 `rootfs/{bin,etc,tmp,usr/share/zoneinfo/Asia}`，缺 `rootfs/run` 与 `rootfs/root`，两个新增 unix 用例 `remove_dir_all` NotFound。
- 修法：`vpath-launch/src/lib.rs:948-949` 预建 `run`、`root` 两目录；其余用例不受影响，未删测试、未改断言、无假绿。
- 验证：Windows 宿主实跑 7/7 通过；unix 门控 4 用例 Linux NOT_RUN（§8.1）。

### 9.3 报告与产物修正
- §5/§8 按实际改写：删除「编译通过」式的 Linux 表述，改为「Linux 目标类型检查通过（未链接未实跑）」；`vseat-host` 45 → 53（按源码 `#[test]` 计数）；`vpath-launch` 用例构成写清「9 既有 + 本单新增 2」；§5「P0-3 加固已完成」改为以本轮实际证据口径陈述（加固代码落地，Linux 实跑未做）；§6「探针脚本与输出文件已删」为不实表述，已改为残留登记。
- 产物连锁（AGENTS §1）：修复触及 `tools/zd-sv/vpath-launch/src`（`#[cfg(test)]` 模块），该目录在 `zd-jni-source` 指纹口径内，按原构建链重编两个变体 `libzd_jni.so` 并同步 `PROVENANCE.md` §4（生产 `f0b9fdb0…`、QA `4744dd2e…`，字节数不变）；复跑安全门禁与 JNI 签名检查通过（§5.5）。

### 9.4 设备清理回执
- `/sdcard/Download/证道/e4probe.sh`（1,742 B，2026-12-31 10:26，作者本单生成）：**已删（收口轮回执）**。设备 AD3J023824001723 在线；删除前 `ls -l` 实测 `-rw-rw---- u0_a158 media_rw 1742 2026-12-31 10:26 e4probe.sh`、`stat` 1742 B / 2026-12-31 10:26:07 +0800；执行 `adb shell rm '/sdcard/Download/证道/e4probe.sh'`（`RM_EXIT=0`）；删除后 `ls` 报 `No such file or directory`。同轮核对：生产 `com.example.zhengdao.term` 在位（versionCode=28 / versionName=0.2.7）、QA `com.example.zhengdao.term.vseatqa` 未安装、`ps -A | grep -iE 'zd_sv|proot|zhengdao'` 无残留进程（仅 App 进程）。设备上其余用户文件（agents/cache/docs/logs/rootfs/产物/判决经验/截屏/技能/抱朴记忆/知识库/记忆/`proot环境实测与问题清单_2026-12-22.txt`）均未动。

### 9.5 仍留清单（E4/生产前，不因本单关闭）
1. Linux 实跑三 crate 全量单测（目标读数：vseat-host 53/53、vpath-launch 11/11、vpath-host 5/5）与 `write_input_until_times_out_when_guest_not_consuming` 独立实跑确认——待 Linux 环境或 CI。
2. （收口轮已完成）`/sdcard/Download/证道/e4probe.sh` 删除回执——见 §9.4。
3. 正式 E4 A/B（预注册 + 同机同 rootfs 同日交替 + 独立复审）、真实 agent CLI、prootexec/runtime_launch 物理裁剪、`id` 补充组/`uname`/`realpath(/sdcard)`/`/dev/pts` 遍历/`top` 支持面限制、052a116 未验项（字体缩放捏合、锁屏/后台保活、读超时 EOF 兜底、App 开关、生产默认切换）——均沿 §8。
4. `EAGAIN`/`EINTR` 分支无确定性故障注入测试（非阻断，靠超时用例间接覆盖，见 §5）——E4 后补。
4. 状态维持 `PARTIAL` + 独立复审未通过；生产仍 proot + 内核 PTY，NO-GO 不变。

## 10. 交付回执

- 分支：`feat/zd-vseat-e4-prep-20261231`（基线 `052a116c7bd2b79e8a0903a7d198e321fc1e07e4`）；工作树 `wt-zd-vseat-e4-prep` 提交后 clean。
- 改动清单（81a2fa3 主体）：`tools/zd-sv/zd_sv.c`（fstat 虚拟 tty 身份）；`tools/zd-sv/vpath-launch/src/lib.rs`（逐级软链校验 + 2 测试）；`tools/zd-sv/vpath-host/src/{main.rs,lib.rs}`（计时前移 + `write_input_until`）；`ComposeTerminalActivity.kt`（定向 `@SuppressLint("RestrictedApi")`）；四模块 build.gradle.kts（`vseatqaRel`）；`PROVENANCE.md` §4 三行；三个 .so 同提交。
- 改动清单（§9 阻断修复追加提交）：`tools/zd-sv/vpath-host/src/lib.rs`（O_NONBLOCK 窗口 + revents/超时/部分写修复 + 测试 3 个）；`tools/zd-sv/vpath-host/src/main.rs`（`ensure_input_complete` 完整写入校验 + 测试 2 个）；`tools/zd-sv/vpath-launch/src/lib.rs`（TempTree 预建 run/root）；`native-core/src/{main,vseatqa}/jniLibs/arm64-v8a/libzd_jni.so`（指纹前进重编，字节数不变）；`PROVENANCE.md` §4 两行（生产/QA `libzd_jni.so` SHA-256）；`docs/ZD-VSEAT-E4-PREP-20261231.md`（§4/§5/§6/§7/§8 修正 + §9 回执）。Kotlin / 构建脚本 / `libzd_proot.so` / `PINNED` / `libzd_sv*.so` 无改动（依据见 §5.5）。
- 验证（81a2fa3 主体）：lint 0 error、Kotlin 单测 436+167 全绿、静态门禁 7 项全绿、真机 tty/TUI/作业控制/进程面实测（§2.3/§3/§5）、R8 包冒烟；未执行范围（Linux 单测、正式 E4 A/B、agent CLI）如实标注。
- 验证（§9 追加提交）：vpath-launch Windows 实跑 7/7；三 crate Linux 目标（aarch64-unknown-linux-gnu）`cargo check --all-targets` 通过；双变体 `libzd_jni.so` NDK r27 重编（`--release --locked`，16KB 页对齐）并复跑 `check-security-gates.py`（通过）与 `check_jni_signatures.py`（88 项一致）；**Linux 实跑 NOT_RUN（§8.1 原因）**；设备残留未删（§9.4）；lint/Kotlin 单测未受影响未重跑（§4）。
- 收口提交（独立复审「候选级通过（阻断 0）」后必做项）：
  - **两个 QA APK 从 7c3e69d 重打**（`--offline --max-workers=2 --no-build-cache`，BUILD SUCCESSFUL exit 0）：debug `42,032,338 B / 69459c3e…`、R8 `11,604,248 B / c47e6d7b…`（§6 实测表）；badging（包名/versionCode 28/0.2.7-qa/标签/不可调试）与包内四库哈希逐一核对相符（`libzd_jni` `4744dd2e…` 为重编 QA 版）；81a2fa3 旧 APK 作废。APK 为构建输出不入 git（`git status` 实测 clean）。
  - **设备残留已删**：`/sdcard/Download/证道/e4probe.sh`（1,742 B / 10:26）经 `adb shell rm` 删除（RM_EXIT=0），删除后确认不存在；生产 28/0.2.7 在位、QA 包未安装、无残留进程（§9.4 回执）。
  - **报告修正**：§5.5 旧包口径、§6 APK 表与构建命令（`--no-build-cache` + 包内核验行）、§9.1/§9.4 行号漂移（`write_input_until_nb` 实际结束于 `lib.rs:693`）、§9.5 残余清单（补 EAGAIN/EINTR 故障注入项）。首行维持 `PARTIAL`。
  - **零源码改动**：本收口不改 Kotlin/构建脚本/Rust 源码/.so/PROVENANCE；`check-security-gates.py` 重跑通过。新 HEAD 与报告最终 SHA/行数见对外回执（提交自引用不入文）。
