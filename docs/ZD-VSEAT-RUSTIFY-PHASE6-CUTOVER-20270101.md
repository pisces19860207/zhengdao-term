DONE

# 证道终端虚径/虚席 Rust 化 M6c（生产默认切 Rust vseat + release 生产候选，2027-01-01）

## 0. 回执

| 项 | 值 |
|---|---|
| 分支 / 工作树 | `feat/zd-vseat-rustify-cutover-20270101` / `wt-zd-vseat-rustify-cutover`，从 E4 v3 验收 HEAD `4850981653e82019f8fa3e10a240e27f5efef0c3` 新建；旧树/phase6/E4 v1–v3/独立复审只读未动；主 checkout WIP 未碰 |
| 基线（开工实测，未动） | `origin/main=0435f0968c46a895be4bbe637135ca269412e392`；`proto/zd-sv=4924734ea839f4bf3537fcb586a603f49b1c83f9`；`accept/20261228/zd-sv-contract^{}=d5e7ffc61f38f2e9203e6618d4d31fc556782383`；E4 v3 HEAD `48509816` |
| 改动文件 | 7 改 + 4 新代码/库 + 16 新证据：见 §6；未改 Rust 源码、未改 `versionCode/versionName`、未改 `libzd_proot.so`/PINNED、未改 M6a/E4 v3 冻结 QA APK |
| 生产默认代码点 | `terminal-core/build.gradle.kts:64`（release `VSEAT_PROD=true`）、`VseatCutover.kt:16-24`（`ENABLED=QA_SWITCH||PRODUCTION_DEFAULT` 与 `requireRootfsReady`）、`SessionManager.kt:192/202/207/260-265/309-310`、`TerminalSession.kt:146/191/347/353/405/432`、`ComposeTerminalActivity.kt:793` |
| release 生产候选 APK | `app/build/outputs/apk/release/app-release.apk`，**12,001,051 B / SHA-256 `25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe`**；`com.example.zhengdao.term` / `28` / `0.2.7`；正式证书 `CN=Zhengdao, O=Zhengdao, C=CN`，SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`（RSA 4096，v2 scheme，zipalign -P16 通过） |
| 设备预飞 | **PASS**（AD3J023824001723，Android 17）：release 候选安装 → 真实 App UI 授权与缓存归档安装 rootfs → 生产默认会话启动，进程 `u0_a324 10504 9105 libzd_sv_launch.so`，无 proot/`/system/bin/sh` 主体，guest `13.8` 且 `/proc/self/maps` 4 段 `libzd_sv_launch.so`；测后卸载清理，rootfs 原件完整 |
| 结论边界 | **DONE 仅代表生产默认代码 + release 生产候选构建/签名/包检查/设备预飞通过**；E4 v4（同 applicationId 需另设计可核验 A/B 方案）、合入 main/正式切默认/发版均 **NOT_RUN**；当前生产仍 proot + 内核 PTY、NO-GO，整体 Rust 化未完成 |

## 1. 生产默认切换设计与代码点

### 1.1 显式 cutover 开关（不依赖 QA 开关）

- `terminal-core/build.gradle.kts:58/64/68/73`：新增编译期 `VSEAT_PROD`——`release=true`，`debug/vseatqa/vseatqaRel=false`；原 `VSEAT_QA` 仅 QA 变体为 true，语义不变。
- `terminal-core/src/main/kotlin/com/example/zhengdao/zd/terminal/VseatCutover.kt:16-24`：统一判据 `ENABLED = QA_SWITCH || PRODUCTION_DEFAULT`；`requireRootfsReady(false, label)` 抛 `IllegalStateException("…Debian rootfs 未安装，拒绝回退系统 shell/PTY")`。
- `app/build.gradle.kts` 构建类型与 QA 区别表：

| 变体 | applicationId | versionName | 签名 | `VSEAT_QA` | `VSEAT_PROD` | 会话默认 |
|---|---|---|---|---|---|---|
| `release`（本单生产候选） | `com.example.zhengdao.term` | `0.2.7` | release（`CN=Zhengdao`） | false | **true** | Rust vseat（`ENGINE_VSEAT`） |
| `debug` | `com.example.zhengdao.term` | `0.2.7` | debug | false | false | legacy（本地调试保留） |
| `vseatqa` / `vseatqaRel`（E4 v3 冻结 QA 候选） | `com.example.zhengdao.term.vseatqa` | `0.2.7-qa` | debug | **true** | false | Rust vseat（E4 脚本不变） |

### 1.2 会话入口与 fail-closed

- `SessionManager.kt:192` `prepareLaunchPlan`：生产 release 与 QA 均走 `buildVseatLaunchPlan`（`202`），只检查 app filesDir 下 `rootfs/.zhengdao-rootfs-ok`；未就绪返回 `isFallback=true` 供页面提示安装（`ComposeTerminalActivity.kt:793`），不回退系统 shell。
- `SessionManager.kt:260-265` `start`：统一判据为真时先 `VseatCutover.requireRootfsReady(!vseatPlan.isFallback, label)`，再 `startVseat(context)`（`207`）；`startVseat` 顺序执行 `configureVseatPlan` → `setEngine(ENGINE_VSEAT)` 且回读 `engine()==ENGINE_VSEAT` → `create(...)`，任一失败立即抛 `IllegalStateException` 并记录 RunLog，**无 legacy/proot/PTY/shell 回退**。runlog 生产分支标明 `生产默认虚席 ENGINE_VSEAT`（`309-310`）。
- `TerminalSession.kt:146/191/347/353/405/432`：所有旧内核 PTY 子进程/resize/kill/close 分支以 `VseatCutover.ENABLED` 拦截，生产 release 不可能落到旧 PTY 路径。
- `SessionHostNative.kt:26-29/74` 与 `SessionHostNativeVseatGateTest.kt`：保留 `ENGINE_LEGACY=0` 常量语义及 JNI 显式回退能力，但生产 release 不再默认选择它；JVM 无 JNI 环境仍按 legacy 降级断言（单测语义不变）。
- Rust 侧未改：`rust/zdjni/src/vseat_backend.rs:14` `ENGINE_LEGACY=0` 常量语义保持，生产 `libzd_jni.so`（默认 `legacy-pty` feature）已由 M6a 重编支持 `configureVseatPlan` + `setEngine(ENGINE_VSEAT)` + `session_config_from_plan` 空 preload；生产 release 由 Kotlin 显式选择 vseat，不依赖 `vseat-qa` feature。

## 2. 生产 APK 打包与 PROVENANCE

- 新增 `terminal-core/src/main/jniLibs/arm64-v8a/libzd_sv_launch.so`（196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`），逐字节复制自 M6a QA 同指纹 no_std 静态内嵌引擎启动器；`tools/zd-sv/build-embedded-launcher.sh` 现场复现逐字节一致（`ZD_ENGINE_IMPL=rust-m5` 1、4 LOAD `p_align=0x4000`）。
- `PROVENANCE.md` §4 新增生产启动器行（字节/SHA/来源），并注明生产 `libzd_jni.so` 未重编；`tools/check-security-gates.py` `ALLOWED_NATIVE` 与 PROVENANCE 解析正则同步纳入 `libzd_sv_launch.so`，门禁 exit 0。
- 未触发 AGENTS §1 重编义务：未改 `rust/zdjni`、`rust/core`、`rust/zd_vseat`、`rust/zd_sv_launch` 等任何 Rust 源码/`Cargo.*`；生产/QA `libzd_jni.so` 与 `libzd_proot.so` 均保持原字节与 SHA，双 `zd-jni-source` 指纹门禁通过。
- 生产 release APK 包内实证（`m6c_apk_content_check.txt`，83 entries）：
  - `lib/arm64-v8a/libzd_jni.so` 14,225,448 B / `5d03c795723627940ba69dda7eae4cfe55d3960a55f2a6ef0c8a26bbf06a84da`（PROVENANCE 一致）
  - `lib/arm64-v8a/libzd_proot.so` 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`（PINNED 一致，保留但不经它启动）
  - `lib/arm64-v8a/libzd_sv_launch.so` **196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`**（`ZD_ENGINE_IMPL=rust-m5` 1、`_oracle_c` 0、`libzd_sv.so` 0、`LD_PRELOAD` 0）
  - `lib/arm64-v8a/libandroidx.graphics.path.so` 10,096 B；**`libzd_sv.so` 0、C `zd_sv.c`/`zd_sv_launch.c` 0、无 C oracle**；`zipalign -c -P 16` Verification successful

## 3. 构建与设备预飞

- 构建：`build-lock.ps1 -Heavy -Run ":app:assembleRelease --offline --max-workers=2 --no-build-cache"`；20:49:23–20:51:30 排队（slot 1 heavy 由 pid 24452 `1486-local-review` 持有、free RAM 3.0–3.8GB < 3.8GB），20:52:01 取得 slot 1 + heavy（pid 20168，guard 4580），`BUILD SUCCESSFUL in 4m 27s`（161/161 tasks），构建后立即释放，未抢锁/未杀对端（`m6c_release_build.txt`）。签名密码只从既有环境变量读取，未打印/落仓。
- 设备预飞（`m6c_release_preflight_01..09`，20:59–21:01，AD3J023824001723）：开工设备无生产 A（E4 v3 清理卸载 N5），rootfs 原件 `da37be1d…41db` 完整；`adb install -r` 成功 → UI「去授权」→ 系统开关 checked=true →「打开终端并安装环境」→ 教程「知道了」→ 缓存归档安装完成并出现 `root@localhost:~#`；guest `cat /etc/debian_version` = `13.8`，`grep -c /libzd_sv_launch.so /proc/self/maps` = `4`；`ps -A` 见 `u0_a324 9105 com.example.zhengdao.term` 子进程 **`u0_a324 10504 9105 libzd_sv_launch.so`**，无 proot、无 `/system/bin/sh` 会话主体；logcat 审计 tag `W libzd_sv_launch` 且执行路径 `/data/data/com.example.zhengdao.term/files/rootfs/.../libc.so.6`。测后 `adb uninstall` Success、`/sdcard/wt_dump.xml` 删除、rootfs 原件完整、进程无残留、device-lock FREE（release 脚本按其默认行为 `pm clear com.example.zhengdao`，APK 保留）。
- 签名为真实 release 证书（非 debug/QA 签名）；未覆盖或造假用户数据。

## 4. 测试 / 门禁 / XML

- Rust：`zd_vseat` 46/46、`zd_sv_launch` 4/4 通过；`zdjni`/`zd_vseat`/`zd_sv_launch` aarch64 `cargo check` 通过（NDK r27.2.12479018，16KB 对齐参数）；`zdjni` host `cargo test` 因本机缺 `dlltool.exe` 无法编译 `libloading`/`windows-sys`（环境限制，未改 Rust 源码，源码指纹门禁通过），如实记 NOT_RUN。
- Kotlin XML（`:app:testDebugUnitTest :terminal-core:testDebugUnitTest`，BUILD SUCCESSFUL）：`:app` 24 文件 167 tests / 0 failures / 0 errors / 1 skipped；`:terminal-core` 57 文件 438 tests / 0 failures / 0 errors / 94 skipped；新增 `VseatCutoverGateTest` 2 tests 全过。AGP 无 `testReleaseUnitTest` 任务，生产默认由生成的 `terminal-core/.../buildConfig/release/.../BuildConfig.java`（`VSEAT_PROD=true; VSEAT_QA=false`）与 APK 实际运行预飞确认。
- 门禁全绿：`check-security-gates.py`（exit 0）、`check-unsafe.py`（601 处 exit 0）、`check-purity-and-deps.py`（exit 0）、`jni_bridge_manifest.py --check`（88 项 exit 0）、`tools/zd-sv/check-declarations.sh`（47 文件 exit 0）、`check_jni_signatures.py`（构建后 88 项一致 exit 0）、`git diff --check`（exit 0）。汇总见 `tools/zd-sv/diff/evidence/m6c_test_gates_summary.txt`、`m6c_static_gates.txt`。

## 5. 未做边界与结论范围

1. **E4 v4 未做**：生产候选与 0.2.7 同为 `com.example.zhengdao.term`，不能并装冒充 F1；必须对生产候选另写预注册、另设计可核验 A/B 方案、重新采样与独立复审。E4 v3 结论仅针对冻结 QA 候选 `9555be72…e1de3`，不自动贴到本生产候选。
2. **合入 main / 正式默认切换 / 发布 / tag / merge / push 均未做**，需用户明确批准；本分支仅候选代码与候选 APK。
3. 当前生产仍 proot + 内核 PTY、NO-GO；整体 Rust 化未完成。版本 `28 / 0.2.7` 未动，M6a/E4 v3 冻结 QA 候选与证据未动。
4. 包内容断言由 `m6c_apk_content_check.txt` 逐项哈希核对（见 §2），未额外引入 APK 打包单测框架。

## 6. 证据清单

`tools/zd-sv/diff/evidence/`（不覆盖旧证据）：`m6c_release_build.txt`、`m6c_apk_content_check.txt`、`m6c_static_gates.txt`、`m6c_test_gates_summary.txt`、`m6c_release_preflight_01.txt`–`09_cleanup.txt`（含 5 张真机截图）。APK 大文件与 `.tmp-build` 不提交；工作树 clean。
