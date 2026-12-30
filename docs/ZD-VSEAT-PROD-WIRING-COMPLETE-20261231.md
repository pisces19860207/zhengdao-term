状态：DONE

# 证道终端虚席生产等价接线与零 PTY QA APK 验证（2026-12-31）

本报告只交付“虚径 P0-3 启动规划 → 虚席真实会话 → 独立 QA APK → 真机验证”的候选结果；**不**代表完整虚席生产接线完成、E4 A/B 通过、生产默认切换或生产准入。生产默认仍为 `ENGINE_LEGACY`（proot + 内核 PTY），`versionCode/versionName` 未改，0.2.7 原样保留。

## 1. 集成基线与提交

- 仓库：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-complete`
- 分支：`feat/zd-vseat-prod-wiring-complete-20261231`
- 起点：`proto/zd-sv = 4924734ea839f4bf3537fcb586a603f49b1c83f9`（含 P0-3）；`main = a7e9929`；冻结 tag `accept/20261228/zd-sv-contract^{} = d5e7ffc` 未动。
- 已在 proto 上重放修复链：`253c9f3 → abd0e30`（候选虚席会话面）、`2ac0199 → 369bd0d`（写锁阻断修复）、`7015678 → ac46f3c`（0=背压重试）、`c8ca05d → 5a12b7e`（报告/勘误）。原提交不改写；`wt-zd-vseat-prod-wiring @253c9f3` 与 `wt-zd-vseat-write-lock-fix @c8ca05d` 保持只读。
- 本单接线、二进制、报告作为后续提交入库（最终 HEAD 见交付回执）。未 push、未 merge、未打 tag/冻结、未切生产默认、未改版本号、未删其他树/分支。

## 2. 修复方案与真实启动链路

### 2.1 真实启动规划（不再由 App 手填 launcher/root/binds）

调用链：

1. `terminal-core/.../SessionManager.kt:207` `startQaVseat()`：收集 `rootfs`、`files/home`、`Workspace.hostDir`、`ZhengdaoDirs.root`、`nativeLibraryDir`、`guestCwd="/root"`、内存上限、flags（`4|1|2`：fake_root + ws_shared + storage_granted）与 `files/zd-vseat` 作为 seatDir。
2. `SessionHostNative.configureVseatPlan()`（`terminal-core/.../zd/terminal/SessionHostNative.kt:49`）调用新 JNI `sessionHostConfigureVseatPlan`（`rust/zdjni/src/session_api.rs:161`），JNI 内部 `build_plan_config()`（`session_api.rs:208`）构造真实 `LaunchConfig::new(rootfs, home, workspace, store_root, nativeDir/libzd_sv_launch.so, nativeDir/libzd_sv.so)` 与 `LaunchRequest { program: "/bin/bash", args: [], cwd: guestCwd, env_overrides: [], mem_limit_mb, shell_login: true }`，调用 `zd_vpath_launch::plan_launch()`（`tools/zd-sv/vpath-launch/src/lib.rs:605`）。
3. `session_config_from_plan()`（`rust/zdjni/src/vseat_backend.rs:274`）校验 `plan.args[0] == plan.cmd`、`plan.args[1] == guest_program`，从 plan 的 `LD_PRELOAD`、`ZD_SV_ROOT`、`ZD_SV_BINDS`、`ZD_SV_HOST_ROOT` 和保留 env 生成 `SessionConfig` 模板；cwd 与 cell 宽高一起带入。`plan_session_config()`（`vseat_backend.rs:196`）每次 `sessionHostCreate` 分配独立 seat 路径。
4. QA 变体中 `configure_transport` 被禁用，`set_engine_mode(0)` 返回错误，`engine_mode()` 默认是 `ENGINE_VSEAT`；`sessionHostCreate` 只走 plan 配置，忽略 App 旧的手填 `cmd/cwd/args/env`，不调用测试 launcher（如 `/system/bin/env`），不回退系统 shell。生产默认路径不变。
5. 失败时 `SessionHostNative.lastPlanError` 保留 JNI 异常文本（`SessionHostNative.kt:19,70`），`SessionManager.kt:227` 写入运行日志；`ComposeTerminalActivity.kt:787` 在 QA 下检测到 fallback 时停止并提示安装，不启动系统 shell；`TerminalSession.kt` 在 QA 下对 hostBinding 为空的情况 fail-closed，不调用旧 `ZdPtyJni`。

关键启动规划文件行：`session_api.rs:161,208`；`vseat_backend.rs:113,168,196,274,379,413`；`vpath-launch/src/lib.rs:605,661,724`。

### 2.2 真机发现的 P0-3 规划适配问题与修复

在真实 Android 设备上首次启动时，`plan_launch` 连续暴露两个真实环境问题（不是文档问题）：

1. **`/sdcard` 是系统软链**：`fs::symlink_metadata` 风格的目录检查拒绝 `/sdcard -> /storage/self/primary -> /storage/emulated/0`，且 canonical 后 `/sdcard` 与 `/storage/emulated/0` 是同一真实 host。`zd_sv` 启动时又拒绝重复真实 host bind。修复：`canonical_host_storage_dir()`（`vpath-launch/src/lib.rs:262`）允许调用方传入的宿主共享存储根跟随系统软链并 canonicalize；若 `sdcard == storage`，不再重复写 `/sdcard` bind，改用 guest 内软链 `/sdcard -> /storage/emulated/0`（`ensure_guest_symlink()`，`lib.rs:278`；调用点 `lib.rs:724`）。
2. **默认工作区 == store 根**：App 默认 `Workspace.hostDir` 与 `ZhengdaoDirs.root` 都是 `/storage/emulated/0/Download/证道`，`plan_launch` 的“bind host 重复”检查使默认配置无法启动。修复：`same_ws_store = workspace == store_root`（`lib.rs:661`）时只保留 `/workspace` bind，把 guest `/opt/zhengdao` 建为软链 `-> /workspace`（`lib.rs:662-667`），保持 `ZD_SV_BINDS` 中真实 host 唯一；非默认独立目录仍保留两条 bind。`ensure_guest_symlink` 逐级校验父目录为真实目录，拒绝替换非空目录用户数据，幂等可重入。
3. 新增 `#[cfg(unix)]` 单测 `shared_storage_sdcard_symlink_to_same_storage_uses_guest_alias` 与 `workspace_equal_to_store_root_uses_guest_alias_without_duplicate_host`（`lib.rs` 测试区），锁定两条回归。

这两项是本次接入 P0-3 真实规划接口时对规划器的必要适配，已随本单入库；P0-3 自身原有已知加固（`vpath-host --input-file 超时前阻塞`、`rootfs 中间软链`）本次未改，列入第 6 节生产前清单。

### 2.3 cwd / cell 像素贯通

- `SessionConfig` 新增 `cwd`、`cell_width`、`cell_height`（`tools/zd-sv/vseat-host/src/unix.rs:430-434`），`spawn_inner` 校验后执行 `cmd.current_dir(&cfg.cwd)`（`unix.rs:945`）。
- `Session::resize_with_cells`（`unix.rs:1375`）按 `xpixel = cols * cell_width`、`ypixel = rows * cell_height` 写入 winsize，`cell_pixels()` 饱和到 u16（`unix.rs:847-848`）；`PaneManager::new_with_cells` 与 `resize_pane_with_cells`（`panes.rs:168,355`）贯通主 pane/split/restart；`vseat-host/src/main.rs:116-117` 默认 cell 像素为 0 保持旧测试兼容。
- Rust 适配层 `VseatHost::new`/`resize_with_cells`（`vseat_backend.rs:379,413`）把 cell 参数传入。

真机 ioctl 实测见 §5：初始 `xpix=1200 ypix=1152`（48×25、18×64），分屏运行中变为 `rows=9 xpix=1200 ypix=576`，说明列/行与像素真实传到终端层。

## 3. QA APK 与零 PTY / 零 proot / 零回退

### 3.1 构建变体

- `app/build.gradle.kts:64-71`：独立 `vseatqa` buildType，`applicationIdSuffix=".vseatqa"`、`versionNameSuffix="-qa"`、`resValue app_name="证道终端 QA"`、debug 签名；生产 `debug/release` 不变。
- `terminal-core/build.gradle.kts:50-72`：`BuildConfig.VSEAT_QA=true`（vseatqa）与 `false`（debug/release）；`native-core/build.gradle.kts:35-47`：`vseatqa` 使用 `src/vseatqa/jniLibs`，main jniLibs 置空后按变体显式绑定；`core/build.gradle.kts` 增加空 `vseatqa` buildType。
- `rust/zdjni/Cargo.toml`：`default=["legacy-pty"]`，`legacy-pty=["dep:zd_pty","dep:zd_session"]`，`vseat-qa=[]`；`src/lib.rs` 中 `pty_api`、`prootexec_api` 仅在 `feature="legacy-pty"` 且 Android 编译；`probe_api`、`session_api` 保留。QA `cargo tree --no-default-features --features vseat-qa` 仅见 `zd_vpath_launch`、`zd_vseat_host`、`zhengdao_core`，无 `zd_pty`/`zd_session`/`zd_proot`。
- QA `check-security-gates.py` 校验 `vseatqa/jniLibs` 仅允许 `libzd_jni.so`、`libzd_sv.so`、`libzd_sv_launch.so`，禁止 `libzd_proot.so`，校验 QA `libzd_jni.so` 内嵌当前源码指纹且无 `Java_..._pty` / `Java_..._prootExec` 导出、含 `sessionHostConfigureVseatPlan` 与 `sessionHostCreate`。

### 3.2 产物与零 PTY/proot 证据

| 产物 | 大小 (B) | SHA-256 | PT_LOAD Align |
|---|---:|---|---|
| QA `app-vseatqa.apk`（`com.example.zhengdao.term.vseatqa`，`0.2.7-qa`，versionCode 28） | 42028821 | `4117d6a16cb441dc2f73ac6f8e920e0167a99b94ef70170dc4548ae2a608f59f` | — |
| QA `libzd_jni.so`（`native-core/src/vseatqa/jniLibs/arm64-v8a`） | 14063304 | `022de74c32d94561cc85fadecc5de8b4e55766bab6de1e4f42129ceff8743141` | 4×0x4000 |
| QA `libzd_sv.so`（`terminal-core/src/vseatqa/jniLibs/arm64-v8a`） | 133152 | `a1495442e205c4392bd717e67ffadb7a366e78d243da6d66aa04fb00ef7612f9` | 4×0x4000 |
| QA `libzd_sv_launch.so`（同上） | 6496 | `3cfd74ade24d24f674eafe8980ead8c494251726526c61f547f812622e4edf4a` | 4×0x4000 |
| 生产 `libzd_jni.so`（`native-core/src/main/jniLibs/arm64-v8a`） | 14225920 | `3b43c673a4429b1ce19fa9b063dc9377c9aaed309b2fd87cb582eb39a07fa9a7` | 4×0x4000 |

- APK 内 `lib/arm64-v8a/` 仅 `libandroidx.graphics.path.so`（10096）、`libzd_jni.so`（14063304，`022d…`）、`libzd_sv.so`（133152，`a149…`）、`libzd_sv_launch.so`（6496，`3cfd…`）；**无 `libzd_proot.so`、无 PTY 库**。
- 真机运行映射：App 进程 maps 仅 `libzd_jni.so`；虚席 guest 子进程 maps 仅 `libzd_sv_launch.so` + `libzd_sv.so`；无 `libzd_proot.so`/proot/PTY 库；`ps` 仅见 App 进程与 `libzd_sv_launch.so` 子进程，没有 proot 进程。
- 生产 `libzd_proot.so` 未重编：785960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`；`ProotBinaries.kt PINNED` 未动。`PROVENANCE.md` §4 已同步生产 `libzd_jni.so` 行与 QA 变体 3 行。
- QA 运行日志首条会话启动为 `会话启动（虚席 QA：zd_vpath_launch + vseat-host + zd_vt）agent=- isFallback=false pane=1 pid=...`；所有会话失败路径见 §5，未出现回退旧 PTY/proot 或系统 shell。

残余说明：`zhengdao_core` 仍静态编入管理侧 `prootexec`/`runtime_launch` 代码（终端链不走、QA JNI 不导出），App 管理页仍有生产 proot/PTY 源码引用但 QA 终端链不调用；`libzd_proot.so` 不在 QA 包内。

## 4. 测试、门禁与构建读数

- 新鲜 Gradle 单测（`build-lock.ps1`，`:terminal-core:testDebugUnitTest :app:testDebugUnitTest --offline --max-workers=2 --rerun-tasks --no-build-cache`）：`BUILD SUCCESSFUL in 6m 41s`，81 tasks executed。
  - `terminal-core`：56 个 XML，436 tests / 0 failures / 0 errors / 94 skipped，XML 最新 mtime `2026-12-31T02:13:43+08:00`。
  - `app`：24 个 XML，167 tests / 0 failures / 0 errors / 1 skipped，XML 最新 mtime `2026-12-31T02:14:39+08:00`。
  - 日志：`C:\Users\guoli\AppData\Local\Temp\zd-vseat-complete-gradle-test.log`。
- Android lint（经 build-lock，`:app:assembleDebug :app:assembleVseatqa :app:lintDebug --offline --max-workers=2 --continue`）：**BUILD FAILED（退出码 1）** —— lint 报 **5 errors / 76 warnings / 13 hints**，全部 5 个 error 位于既有未改动的 `app/src/main/kotlin/com/example/zhengdao/ComposeTerminalActivity.kt:512/514/522`（`RestrictedApi`：项目自继承/调用 `ComponentActivity.dispatchKeyEvent`）；本单不写“lint 通过”。仓库未配置 detekt。
- 生产 Debug APK：已重建 `app/build/outputs/apk/debug/app-debug.apk`，44,389,002 B，SHA-256 `84250a456c98e2ba0a3d063a43af59600453d560d8dcdc293e54fec5f400a293`（mtime 2026-12-31 02:46:50+08:00）；包内 `lib/arm64-v8a/` 为 `libandroidx.graphics.path.so`（10096）、`libzd_jni.so`（14225920，生产新版）、`libzd_proot.so`（785960），默认 `ENGINE_LEGACY`/proot+内核 PTY 的生产构建仍保留。QA APK 本轮 `assembleVseatqa` 为 UP-TO-DATE，仍为 42,028,821 B / `4117d6a1…`（01:58:22）。
- 静态门禁（本单最终源码复跑）：
  - `python tools/check-security-gates.py`：通过（Manifest 导出面/allowBackup/非 debuggable；原生产物 PROVENANCE/PINNED/源码指纹；QA 变体仅三库且无 PTY/prootExec 导出；Kotlin 宿主边界；密钥与 CI 权限）。
  - `python tools/jni_bridge_manifest.py --check`：88 项通过；`python tools/check_jni_signatures.py --class-file .../ZdJni.class`：88 个 JNI 方法名与完整描述符一致。
  - `python tools/check-unsafe.py`：258 处（119 处带 SAFETY 新说明）通过；`python tools/check-purity-and-deps.py`：通过（4 个 Android 生产源集 + Rust 源码、9 Cargo 直接依赖、11 Gradle 运行时依赖、去 tmux/termux）；`tools/zd-sv/check-declarations.sh`：`ZD_SV_DECLARATIONS_OK files=44`；`git diff --check`：退出 0。
- Rust：QA 与生产 `libzd_jni.so` 均由 NDK r27 `27.2.12479018`（`aarch64-linux-android35-clang`、`RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384`）重建，4 个 PT_LOAD 全部 `0x4000`。
- vseat-host 单元测试：此前重放后读数为 45/45 通过；本次仅修改 `vpath-launch` 与 Kotlin/构建/报告，未再改 vseat-host 逻辑。vpath-launch 新增的两个 `#[cfg(unix)]` 单测已入仓；本机 Windows 宿主运行 `cargo test` 时测试进程异常挂起（受 Windows 临时目录清理/宿主环境限制），本轮未取得 vpath-launch 宿主单测读数，未用旧结果冒充；其行为由真机真实 `plan_launch` 启动与别名软链实测覆盖（§5）。
- 日志：QA 构建 `C:\Users\guoli\AppData\Local\Temp\zd-vseat-complete-gradle-qa5.log`；生产/QA Rust 构建 `C:\Users\guoli\AppData\Local\Temp\zd-vseat-complete-rust-{prod,qa}.log`（工作树内临时构建目录已清理）；lint 日志 `C:\Users\guoli\AppData\Local\Temp\zd-vseat-complete-gradle-lint.log`。

## 5. 真机 App 验证（AD3J023824001723）

设备在任务开始时在线且无本任务残留；QA debug APK 与生产 `com.example.zhengdao.term` 0.2.7 并装（`com.example.zhengdao.term.vseatqa` 独立包名）。rootfs 使用设备共享存储中既有真实 Debian 13.8 本地归档 `/storage/emulated/0/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`（201,999,860 B），App GUI 安装成功并生成 `.zhengdao-rootfs-ok`；未使用 `/system/bin/env` 或系统 shell 冒充。

### 5.1 启动与基础环境

- 日志：`会话启动（虚席 QA：zd_vpath_launch + vseat-host + zd_vt）agent=- isFallback=false pane=1 pid=6647`；界面标题 `证道 - Debian 13.8`，真实提示符 `root@localhost:~#`；后续退出重开新 pid `9677`、强停重开 pid `10598`，均为 `isFallback=false`。
- `cat /etc/debian_version` = `13.8`；`pwd` = `/root`；`printenv HOME` = `/root`；`id`：`uid=0(root) gid=0(root)`（后续附带 Android 补充组，见残余观察）；`touch /root/qa_ok` 落盘到宿主 `files/home/qa_ok`；`stty size` 初始 `18 48`。
- Python 探针（`qa_probe.py`）实测：`fd0/fd1/fd2: rows=18 cols=48 xpix=1200 ypix=1152`，`pgrp=8737 sid=6647`（单元格 25×64 像素）；分屏后新 pane：`rows=9 cols=48 xpix=1200 ypix=576`，`pgrp=8854 sid=8822`。说明 cwd、行列、cell 像素在初始与运行中 resize 均真正转发。
- `ls -ld /sdcard /opt/zhengdao /workspace`：`/sdcard -> /storage/emulated/0`、`/opt/zhengdao -> /workspace`、`/workspace` 指向宿主工作区（默认与 store 同目录的别名策略生效）。

### 5.2 功能矩阵

| 项目 | 结果 | 证据 |
|---|---|---|
| 真实 Debian 主 pane | PASS | 标题 Debian 13.8、提示符 `root@localhost:~#`、`debian_version=13.8` |
| 登录交互 shell / cwd | PASS | `bash -l`，`pwd=/root`、`HOME=/root`、`id` uid=0；`uname -a` 返回宿主 Android 内核（见观察项） |
| 初始 resize（含 cell 像素） | PASS | `stty size=18 48`；ioctl `xpix=1200 ypix=1152` |
| 运行中 resize（含 cell 像素） | PASS | 绿点分屏新 pane `rows=9 cols=48 xpix=1200 ypix=576`；上 pane 保持 18 行 |
| 主/split pane 隔离与输入 | PASS | 分屏日志 `pane=4 pid=8822`；新 pane 内 `touch /root/split_ok` 成功；宿主两子进程独立 PGID |
| 关闭副 pane / 主 pane 存活 | PASS | 黄点收屏日志 `ok=true`；pid 8822 及子进程消失，主 pid 6647 存活 |
| 后台进程组清理 | PASS | 分屏内 `sleep 30 &` 得 `bg_pid=9152`，`jobs -l` 显示独立 PGID；收屏后进程消失，主进程不受影响 |
| 前台中断 / 信号 | PASS | 主 pane `sleep 100` 子进程 `9892` PGID 独立；点 `^C` 后子进程消失，主 shell 9677 存活；脚本内 `kill -TERM` 状态 `143` |
| 退出码 / EOF | PASS | `bash -c 'exit 7'` → `exit7_status=7`；`bash -c 'read x' </dev/null` → `eof_read_status=1` |
| `exit` / 会话退出 | PASS | 终端 `exit` 后日志 `会话退出 code=0`、`前台服务已停止`；界面 `[Process completed - press Enter]`，无残留 guest 进程 |
| 退出后重开新会话 | PASS | 回到 App 后自动启动新会话 pid=9677（`isFallback=false`）；`files/home/qa_ok`、`split_ok` 持久化保留 |
| 红点关闭界面再打开（保留会话） | PASS | 红点后回主界面，日志 `路由：本次只打开终端（无命令）→ 会话原样保留`，pid=9677 未变 |
| 强停 App 后清理与重开 | PASS | `am force-stop` 后无 App/guest 进程；重开新 App pid=10445、guest pid=10598，启动日志正常 |
| 超时（读超时 / 2s EOF 兜底） | NOT_RUN | 未构造读超时或 EOF 强制收尾超时场景；`exit` 为即时 EOF；不冒充通过 |
| IME / 键盘输入 | PASS | 软键盘显示；通过 Android 输入法/按键事件在真实终端输入并执行 `id/pwd/cat/stty/python3/touch/sleep/exit` 等命令 |
| 剪贴板复制 | PASS（App 侧） | 点顶部「复制」出现 toast「已复制屏幕内容（49 字）」；`ClipboardManager` 写入由 App 日志/Toast 佐证；shell 无 `cmd clipboard` 读取实现，未独立读回校验 |
| 字体缩放 / 捏合 | NOT_RUN | 未用多指手势注入验证；不冒充通过 |
| 后台 / 锁屏 / Activity 重建 | 部分 PASS / 未验 | Home 后返回 App 会话保留（§5.1 红点/重开路径）；锁屏、后台长时间保活、Activity 重建未单独验证，标未验 |
| 真实 agent CLI | AGENT_CLI=NOT_RUN | 设备与 rootfs 无 agent CLI，未用探针冒充 |
| 生产 0.2.7 同存 | PASS | 测试后 `com.example.zhengdao.term` 仍为 versionName 0.2.7 / versionCode 28；QA 包已卸载 |

### 5.3 会话矩阵原始输出（`/workspace/qa_matrix.out`，设备清理前读取）

```
=== QA VSEAT MATRIX ===
debian=13.8
uname=Linux localhost 5.15.194-android13-8-gd1cdcc28f0f7 #1 SMP PREEMPT Tue Nov 3 08:40:08 UTC 2026 aarch64 GNU/Linux
tty_name=not a tty tty0=yes tty1=no
devpts_entries=
pwd=/root home=/root uid=0 gid=0
sdcard=/storage/emulated/0 store=/workspace
stty_size=18 48
fd0: rows=18 cols=48 xpix=1200 ypix=1152 pgrp=9127 sid=6647
exit7_status=7
Terminated
sigterm_status=143
eof_read_status=1
bg_pid=9152
[1]+  9152 Running                 sleep 30 &
bg_wait_status=143
=== END ===
```

（该脚本 stdout 被重定向到文件后，`tty_name=not a tty` 仍呈现，但 `[ -t 0 ]=yes`、`stty size` 和 ioctl 正常；这是零内核 PTY 用户态 seat 的语义差异，见 §6。）

## 6. 未做项与残余风险（生产前清单）

1. **P0-3 已知加固未处理**：`vpath-host --input-file 超时前阻塞`、`rootfs 中间软链` 两项原已知加固本次未改（仅改 `vpath-launch` 的 Android `/sdcard` 与默认 workspace==store 别名规划）；列入生产前必须收口清单，不能宣称 P0-3 生产就绪。
2. **零内核 PTY 的 tty 语义差异**：guest 的 `tty` 命令报 `not a tty`、`/dev/pts` 为空，但 fd0 `[ -t 0 ]=yes`、TIOCGWINSZ 与交互 bash 正常；依赖 `ttyname()`/`/dev/tty` 的程序（全屏 TUI、部分 agent CLI）可能受影响，需在完整功能矩阵评估/修复或列支持面限制。
3. **`id` 补充组**：`id` 显示 Android 宿主补充组（1077、3003、9997、20240、50240 等），非纯 root 组列表；需与 `zd_sv` 身份层口径核对，列待查。
4. **`uname` 内核**：返回宿主 Android 内核 5.15.194-android13-8（aarch64），符合用户态虚拟化现状；与真实 Debian 内核版本不同，需在支持面文档说明。
5. **别名视图 realpath 差异**：`/sdcard`、`/opt/zhengdao` 在默认配置下为 guest 软链（为避开 `zd_sv` 重复 host bind 拒绝），`readlink/realpath` 结果与 proot bind 挂载不同；内容读写等价，已实测 `ls/touch` 但 `realpath` 语义需登记。
6. **编译/运行残余依赖**：`zhengdao_core` 静态包含管理侧 prootexec/runtime_launch；QA JNI 无 prootExec 导出、APK 无 `libzd_proot.so`、终端链不调用；App 管理页仍编译生产 proot/PTY 引用，需在后续裁剪中清理或说明。
7. **未做验证/功能**：本轮 Android lint 实测未通过（5 个既有 `ComposeTerminalActivity RestrictedApi` error，见 §4，不写“lint 通过”）；字体缩放捏合、锁屏/后台长时保活/Activity 重建、读超时/EOF 2s 兜底、真实 agent CLI、E4 A/B、release/R8 性能均 NOT_RUN/未验。App 用户可见开关未加（本单按 QA 编译期强制虚席）；生产默认切换未做。
8. **独立复审**：本单是作者续作候选，不自行宣布可合并；需作者外独立复审并复跑门禁/设备矩阵后再谈合入 proto 与后续验收。
9. **vpath-launch 宿主单测**：本机 Windows 上 `cargo test` 进程异常挂起未取得读数；新增 Unix 用例需在 Linux CI/评审环境复跑确认。

## 7. 交付回执

- 分支/HEAD：`feat/zd-vseat-prod-wiring-complete-20261231`；修复链重放提交 `abd0e30`、`369bd0d`、`ac46f3c`、`5a12b7e`；本单后续提交见最终交付回执。
- 工作树：提交后 clean；`wt-zd-vseat-prod-wiring @253c9f3`、`wt-zd-vseat-write-lock-fix @c8ca05d` 只读保留；主 checkout 脏项未碰。
- 设备清理：测试文件（`/storage/emulated/0/Download/证道/qa_probe.py`、`qa_matrix.sh`、`qa_matrix.out`、`files/home/{qa_ok,split_ok}`）已删除；QA 包已卸载、无 `libzd_sv_launch.so`/App 残留进程；生产 0.2.7 保留；设备恢复空闲。
- 未 push/merge/tag/冻结/切默认/改版本号/动 `libzd_proot.so` 与 PINNED。
