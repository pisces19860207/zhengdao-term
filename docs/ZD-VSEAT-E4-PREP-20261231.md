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

1. QA APK（debug 级 42,032,331 B / `ab71a191…`；R8 级 11,604,244 B / `89848332…`）内 `lib/arm64-v8a/` 仅 `libandroidx.graphics.path.so` + `libzd_jni.so`（14063864，本单新编）+ `libzd_sv.so`（133312）+ `libzd_sv_launch.so`（6496）；**无 `libzd_proot.so`、无 PTY 库**（`unzip -l` 实测两个 APK）。
2. QA `libzd_jni.so` 导出面：`check-security-gates.py` 通过 —— 无 `Java_..._pty` / `Java_..._prootExec` 导出，含 `sessionHostConfigureVseatPlan`/`sessionHostCreate`；`cargo tree --no-default-features --features vseat-qa` 无 `zd_pty`/`zd_session`/`zd_proot`（052a116 既有证据保留）。
3. 运行时进程面（真机本轮实测）：`ps` 仅见 App 进程与 `libzd_sv_launch.so /bin/bash -lc exec /bin/bash -l` 子进程，无 proot 进程；App/guest maps 本轮因设备权限（Android 13 hidepid）读不了，进程级证据以 `ps` + APK 清单 + 导出面为准（052a116 报告的 maps 证据保留）。Kotlin 宿主边界（无 Runtime.exec/ProcessBuilder/WebView）由安全门禁复核。
4. 管理侧可达性审计路径：`zhengdao_core::ops::dispatch`（`rust/core/src/ops.rs`）→ `runtime_launch::dispatch` 的 `runtime.prepare_launch` / `proot.fallback_plan`（后者 cmd 即 `/system/bin/sh` 残留）只被 Kotlin `ProotLauncher.buildLaunchPlan`（`terminal-core/.../ProotLauncher.kt:69`）与 `ProotLaunchRules.kt:65` 调用；QA 变体 `SessionManager.prepareLaunchPlan`（`SessionManager.kt:191-204`）在 `BuildConfig.VSEAT_QA=true` 时返回 `buildQaLaunchPlan`，不调用 ProotLauncher；QA 启动链只走 `configureVseatPlan → plan_launch → sessionHostCreate`（真实 plan 链，无手填 launcher/root/binds/transport）。复审者可用 `grep -rn "ProotLauncher.buildLaunchPlan\|proot.fallback_plan" terminal-core/src/main` + QA 变体 `BuildConfig.VSEAT_QA` 门控复核；App 管理页仍编译生产 proot/PTY 引用，物理清理列入后续单。

## 4. 项3：Lint 与构建门禁

- 5 个既有 `RestrictedApi` error（`ComposeTerminalActivity.kt` dispatchKeyEvent 覆写 + 两处 super 调用）处理：androidx.core 的 `ComponentActivity.dispatchKeyEvent` 标了 `@RestrictTo(LIBRARY_GROUP_PREFIX)`，但它是带 `@CallSuper` 的框架回调，应用层覆写合法（覆盖 + super 均被误报）。修复 = **只在该函数上加 `@SuppressLint("RestrictedApi")` 并注释理由**，不全局放宽 RestrictedApi 检查（其余受限 API 用法仍会被拦截）；替代方案（去掉 dispatchKeyEvent 挂钩会丢硬件键盘预拦截；升级 androidx 属依赖变更按用户惯例不擅自做）。
- 复跑 `:app:lintDebug`：**0 errors, 76 warnings, 13 hints**（warnings/hints 与 052a116 基线相同）。
- 单测复跑（Kotlin 改动后）：`:app:testDebugUnitTest` 167/0/0/1 skipped；`:terminal-core:testDebugUnitTest` 436/0/0/94 skipped —— 与基线读数一致。
- 静态门禁全绿（本单最终源码复跑）：`check-security-gates.py` 通过（新 .so 指纹/PROVENANCE/PINNED 一致、QA 导出面干净）；`jni_bridge_manifest.py --check` 88 项；`check_jni_signatures.py` 88 个描述符一致；`check-unsafe.py` 258 处；`check-purity-and-deps.py` 通过；`check-declarations.sh` files=44；`git diff --check` 0。
- detekt：仓库未配置，如实记录（不伪称通过）。

## 5. 项4：P0-3 加固（本单落地）

1. **`vpath-host --input-file` 计时前阻塞**（`tools/zd-sv/vpath-host/src/main.rs` + `lib.rs`）：
   - 超时计时起点（`Instant::now`）前移到 `--input-file` 处理之前，输入耗时计入同一 timeout 预算；
   - 新增 `VpathSession::write_input_until(data, budget)`：`poll(POLLOUT)` 限界的写循环，PTY 缓冲满且 guest 不消费时在预算内返回错误（带已写字节数），不再无限阻塞；
   - 读取前先 `fs::metadata` 拒绝非普通文件（FIFO 等会让 `fs::read` 阻塞）；
   - 新增 2 个 `#[cfg(unix)]` 单测（512KiB 写入 + 400ms 预算必须超时返回；小额写入正常成功）——本机 Windows 无 Linux 运行环境，**测试已编译通过、执行 NOT_RUN，需 Linux CI/评审环境复跑**。
2. **`vpath-launch` rootfs 中间路径软链校验**（`tools/zd-sv/vpath-launch/src/lib.rs`）：
   - 新增 `ensure_real_dir_under(rootfs, path, create, what)`：从 rootfs 向下逐段 `symlink_metadata` 拒绝软链、缺段逐级补建；
   - 应用到全部 rootfs 内锚点：`rootfs/root`、`rootfs/tmp`、`rootfs/run/zd-shm`（/dev/shm 私有绑定源）、`rootfs/run/zd-proc`（身份落盘）、`rootfs/etc`、guest store 锚点、guest cwd 锚点 —— 堵住 `rootfs/run → 宿主任意目录` 这类中间软链把绑定/落盘导向 rootfs 外的通道；rootfs 本体仍走 `canonical_real_dir`（canonicalize 已消解宿主侧中间软链，无旁路）；
   - 新增 3 个 `#[cfg(unix)]` 回归测试（中间软链 run/opt/root 各场景拒绝 + 正常逐级可建）——测试在 Windows 宿主编译通过、执行 NOT_RUN，需 Linux CI/评审环境复跑（沿用 052a116 口径：vpath-launch 宿主单测 9/9 为 Linux 读数）。
3. **旁路复核**：QA 无手填 launcher/root/binds/transport（`SessionManager.startQaVseat` 只传 rootfs/home/workspace/storeRoot/nativeDir/guestCwd/memLimit/flags/seatDir，cmd/args/env 由 JNI 内 `plan_launch` 生成）；真机启动日志与 `libzd_sv_launch.so /bin/bash -lc exec /bin/bash -l` 进程行证明真实 plan 链生效。
4. 本单未把旧 kernel PTY 带回（QA 变体特性集与 JNI 导出面未变）。

## 6. 项5：Release/R8 与同条件对照准备

- 生产 0.2.7 / 生产 debug 保持不动；`ENGINE_LEGACY` 默认不变。
- 新增 **`vseatqaRel` buildType**（`app/terminal-core/native-core/core` 四模块同步）：`initWith(release)` → R8 + 资源收缩 + 不可调试，`applicationIdSuffix=".vseatqa"`、`versionNameSuffix="-qa"`、debug 签名、`VSEAT_QA=true`、jniLibs 指向 `src/vseatqa/jniLibs`。用途：E4 首启/性能对照以 R8 包为准，**不得用 debug 包充数**。
- 产物（`app/build/outputs/apk/`）：

| 包 | 大小 (B) | SHA-256 | 备注 |
|---|---:|---|---|
| `vseatqa/app-vseatqa.apk` | 42,032,331 | `ab71a1916d80700f969017f61f52d2cd616ddd9121ec4845bfb78805e4b04ac0` | debug 级、可调试（run-as 取证） |
| `vseatqaRel/app-vseatqaRel.apk` | 11,604,244 | `898483323b5a6b4f6db3dfaff39acb20ea4ccda7b509afb1070df5adb9e9dc03` | R8、包名 `com.example.zhengdao.term.vseatqa`、versionName `0.2.7-qa`、debug 签名 |

- 构建命令：`./gradlew :app:assembleVseatqa :app:assembleVseatqaRel --offline --max-workers=2`；Rust 产物重建见 §7。
- 真机冒烟（AD3J023824001723）：R8 包安装后主界面/授权检查/「安装 Debian 环境 已完成」/打开终端 → 会话 `root@localhost:~#` 正常、`libzd_sv_launch.so /bin/bash` 子进程存在 —— **R8/ProGuard 未破坏 JNI 与虚席链**。
- legacy 对照方案：同机同 rootfs 用已安装生产 `com.example.zhengdao.term` 0.2.7（versionCode 28，卸载前实测在位）作为 legacy/proot+内核 PTY 侧；正式 E4 A/B 需单独预注册、同机同 rootfs 同日交替顺序、独立复审 —— 本单不自行宣称 E4 A/B 通过。
- 设备收尾：QA 包（debug/R8 两轮）测试后已卸载、探针脚本与输出文件已删、无 `libzd_sv_launch.so`/proot 残留进程；生产 0.2.7 保留在位（`versionCode=28 versionName=0.2.7` 实测）。

## 7. 原生产物重建（NDK r27.2.12479018，本机同提交）

| 产物 | 大小 (B) | SHA-256 |
|---|---:|---|
| 生产 `libzd_jni.so`（`native-core/src/main/jniLibs`） | 14,226,592 | `6376c588fb2b769698dbd69a59bd52a80cf218674300264c352ba8ec1922fcfc` |
| QA `libzd_jni.so`（`native-core/src/vseatqa/jniLibs`，`--no-default-features --features vseat-qa`） | 14,063,864 | `a89182ed1befb4d72decb494df0f4f5fcf70aeecb8495e8c818dc46061008e8d` |
| QA `libzd_sv.so`（`terminal-core/src/vseatqa/jniLibs`，`tools/zd-sv/build-proto.sh`） | 133,312 | `f66a21dcd70ded9189de47a4d71c4897b7846f60967bd338f96603bcd59e8f9c` |

`libzd_sv_launch.so` 未改（SHA `3cfd74ad…` 不变）；`ProotBinaries.kt PINNED` 与生产 `libzd_proot.so`（`c6571196…`）未动；`PROVENANCE.md` §4 三行已同步。Rust 重建命令：QA `cargo build --release --locked --target aarch64-linux-android --no-default-features --features vseat-qa`；生产同命令（默认 features）；`RUSTFLAGS` 16KB 页对齐（`max/common-page-size=16384`）。注意：本机 cargo 构建 ring 需 `TMP/TEMP` 指向工作区内目录（NDK clang 对 `%TEMP%` 建临时文件被拒），已在新构建中实测规避。

## 8. 未做项与残余（生产前清单，接 052a116 §6）

1. **Linux 单测执行 NOT_RUN**：本机无 Linux/WSL；`vpath-launch` 9 个既有用例 + 本单 5 个新用例、`vseat-host` 45 用例需 Linux CI/评审环境复跑（新用例编译通过已验）。
2. **prootexec/runtime_launch 物理裁剪未做**：隔离证明与审计路径见 §3；物理清理需动 `rust/core` 多模块并重编双变体 .so，列后续单。
3. **`id` 补充组 / `uname` / `realpath(/sdcard)` / `/dev/pts` 遍历 / `top`（/proc 语义）**：支持面限制，见 §2.3，不写「已完全兼容」。
4. **真实 agent CLI**：设备与 rootfs 均无，AGENT_CLI=NOT_RUN。
5. **正式 E4 A/B**：需预注册、同机同 rootfs 同日交替、独立复审；本单只交付可复现对照包（§6）。
6. **052a116 未验项沿用**：字体缩放捏合、锁屏/后台长保活/Activity 重建、读超时/EOF 2s 兜底、App 用户可见开关、生产默认切换 —— 均未在本单范围。
7. **独立复审**：本单为作者续作，需作者外独立复审门禁与设备矩阵后再谈合并/切默认/发版；生产 NO-GO 不变。

## 9. 交付回执

- 分支：`feat/zd-vseat-e4-prep-20261231`（基线 `052a116c7bd2b79e8a0903a7d198e321fc1e07e4`）；工作树 `wt-zd-vseat-e4-prep` 提交后 clean。
- 改动清单：`tools/zd-sv/zd_sv.c`（fstat 虚拟 tty 身份）；`tools/zd-sv/vpath-launch/src/lib.rs`（逐级软链校验 + 3 测试）；`tools/zd-sv/vpath-host/src/{main.rs,lib.rs}`（计时前移 + `write_input_until` + 2 测试）；`ComposeTerminalActivity.kt`（定向 `@SuppressLint("RestrictedApi")`）；四模块 build.gradle.kts（`vseatqaRel`）；`PROVENANCE.md` §4 三行；三个 .so 同提交。
- 验证：lint 0 error、Kotlin 单测 436+167 全绿、静态门禁 7 项全绿、真机 tty/TUI/作业控制/进程面实测（§2.3/§3/§5）、R8 包冒烟；未执行范围（Linux 单测、正式 E4 A/B、agent CLI）如实标注。
