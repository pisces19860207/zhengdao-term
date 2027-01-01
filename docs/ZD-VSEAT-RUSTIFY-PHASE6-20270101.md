DONE（M6a：生产注入链 C + APK 构建去 C + QA 候选 APK 实际构建并通过包内容/签名/default/最小冒烟核对；A 项 static 51/51、C 项 QA `libzd_sv.so` 保持 M5 gate 版均保持不回退。B 项实测：2027-01-01T10:43:03Z–10:48:02Z 持 build-lock heavy 槽构建 `:app:assembleVseatqaRel` 成功（`BUILD SUCCESSFUL in 4m 57s`，exit 0），APK `app/build/outputs/apk/vseatqaRel/app-vseatqaRel.apk` **11,626,465 B / SHA-256 `9555be729f0902477fbc60649f10b8c9a0f003d71d12ec3151eca7ee754e1de3`**；包内 `lib/arm64-v8a/` 仅 `libandroidx.graphics.path.so` / `libzd_jni.so`（14,062,776 B / `6864a8f9…4edc`）/ `libzd_sv_launch.so`（196,648 B / `d8193372…0d0f`），`libzd_sv.so` 计数 0；`ENGINE_LEGACY=0` 默认未改；仅代表“生产链/去 C/候选 APK”阶段完成，E4/默认切换/生产 cutover/契约冻结/tag/发版未做，生产仍 proot + 内核 PTY、NO-GO）

# ZD-VSEAT-RUSTIFY-PHASE6-20270101 · M6a（生产注入链 C + APK 构建 去 C + 新生产候选）

分支 `feat/zd-vseat-rustify-phase6-20270101`（工作树 `wt-zd-vseat-rustify-phase6`，基于 phase5 HEAD `703266fa03242b35b191309c8e2fe2ffdaebd48f`）。
本报告只覆盖 M6a 及收口；**B 项 QA 候选 APK 已完成（§8）**；E4 重跑、`ENGINE_LEGACY` 切换、契约冻结/tag/发版均 **未做**（NOT_RUN），生产仍 proot + 内核 PTY、NO-GO。

## 1. 生产注入链选型：C（静态内嵌启动器），证据

**选 C**：`rust/zd_sv_launch`（bin）经 `build.rs` 把 `libzd_sv.a`（`--no-default-features --features ffi,pure,embed`）静态编入启动器；引擎 `.init_array` 构造器 `zdsv_init` 在 `main` 之前安装 seccomp filter（进程内 `SECCOMP_RET_TRAP + SIGSYS`），无 `LD_PRELOAD`、无独立 `libzd_sv.so` 注入通道。运行路径真正使用 M5 纯 Rust guest 引擎（标识 `ZD_ENGINE_IMPL=rust-m5`，`_oracle_c` 符号 0）。

- B（`SECCOMP_RET_USER_NOTIF` 监督进程）判定：M5 留下的 `rust/probe` P0 仅证明 `NEW_LISTENER + NOTIF_RECV/ADDFD/SEND` 对 `getppid` 可用；M5 纯 Rust 引擎的 trap/`uc_sigmask`/进程内 ELF exec/trampoline 语义全部依赖进程内 SIGSYS，B 需把全部 trap 路径重写到监督进程侧，M6a 内无法达到功能等价（M5/M4.5 已在 SIGSYS 语义上完成 51/51 差分）。B 留作未来项，未保留任何"两套默认路径"的含糊状态。
- A（LD_PRELOAD）不作为生产终态：仅保留于探针测试夹具模式（`ZD_ENGINE_IMPL=hybrid|pure|oracle` + `zd_static=false`），生产/QA 构建与默认路径均不选中；探针 static 模式不部署、不引用 `libzd_sv.so`（`ZD_LIBZD_SV_SO_PRESENT=0`）。

## 2. 生产链 call chain（M6a 后）

`SessionHostNative.kt`（`ENGINE_LEGACY=0` 默认不变，`ENGINE_VSEAT=1` 测试开关）→ JNI `build_plan_config`（`rust/zdjni/src/session_api.rs`：`launcher = lib/native/libzd_sv_launch.so`，`preload = ""`）→ `vpath-launch::plan_launch`（preload 为空 ⇒ 不校验、不写 `LD_PRELOAD`，env 17 条）→ `vpath-host --preload` 可省略 → `zd_vseat::unix::SessionConfig.preload` 为空 ⇒ 子进程不设 `LD_PRELOAD` → **静态内嵌引擎启动器**：`.init_array` 构造器自装 filter → `main` ⇒ `execv` trap → 进程内 ELF loader → guest。测试夹具仍可显式传 `--preload`（`session_config_from_plan` 仅非空时设 `LD_PRELOAD`；`VseatTransport::validate` 夹具口径不变）。

## 3. 启动器 no_std 收口修复（本次根因修复）

- 问题：M6a 初版启动器是 Rust std 二进制；Rust std 在 `main` 之前执行 `sanitize_standard_fds()` 对 fd 0/1/2 调 `poll()`（bionic 落 `ppoll(73)`）。静态链下此刻 0/1/2 是虚席流；`seat_lost` / `b4_seat_lost_rw` 的坏 seat 页使 vseat `failed=true`，引擎 `handle_ppoll_syscall` 按既有 fail-closed 语义返回 `-EIO`；Rust std 把非 `EINTR/EINVAL/EAGAIN/ENOMEM` 的 poll 错误一律 `libc::abort()`。
- 死亡链（真机 ptrace/反汇编/BPF 仿真/最小复现已证实，见 §5 与 `tools/zd-sv/diff/evidence/m6a2_rootcause_evidence.md`）：Rust std `abort()` → bionic `abort()` `inline_raise(SIGABRT)` 发 `rt_tgsigqueueinfo(240, tid, SIGABRT, &info)`（240=**`__NR_rt_tgsigqueueinfo`**，NDK r27.2 `asm-generic/unistd.h:303`；**非**"未分配号/合成号/futex"）→ 引擎 filter 对 240 **ALLOW** → SIGABRT 进入 Android linker 安装的 `debuggerd_signal_handler`（其 sa_mask=`0xfffffffffffbfeff` 屏蔽除 SIGKILL/SIGSTOP 外全部信号，含 SIGSYS）→ 该 handler 第一条 `rt_sigaction(134)` 被引擎 filter trap（134 在 TRAPPED 表）→ 内核 `force_sig_info(SIGSYS)` 见 SIGSYS 被屏蔽，按 `force_sig_info_to_task` 把引擎 SIGSYS 处置重置为 `SIG_DFL` 并解除阻塞 → 进程以 SIGSYS(31) 默认动作被杀，引擎 SIGSYS handler 无机会运行、guest 零转录。**不存在外层 Android seccomp KILL，也不存在 240 被拦截。**
- 修复：`rust/zd_sv_launch/src/main.rs` 改为 Android 目标 `#![no_std]` + `#![no_main]`，直接导出 bionic crt 入口 `main(argc, argv)`（crtbegin_dynamic.o `_start`→`__libc_init`→`main`），逐字节实现冻结契约（usage/2、`execv(argv[1],&argv[1])`、失败 `perror`+127），提供 `rust_eh_personality` 空桩与 `panic_handler`（`_exit(127)`）。启动器运行时画像回到与 C 启动器（`tools/zd-sv/zd_sv_launch.c`，crt+libc、无 Rust std）一致：除静态内嵌引擎构造器外无启动期 poll/abort 链。
- **未改**：引擎 `filter.rs`/`dispatch.rs`/`signal.rs`/`vseat.rs` 行为（vseat 坏 seat ppoll `-EIO` fail-closed 与 C oracle 语义保持不变）、C oracle、任何测试断言/白名单、`ENGINE_LEGACY=0` 默认、版本号、`libzd_proot.so`/PINNED。修复只有 1 个源码文件 `rust/zd_sv_launch/src/main.rs`。
- 产物：QA/探针启动器 462,640 B / `8cac1672…4a48` → **196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`**（`ZD_ENGINE_IMPL=rust-m5` 计数 1、`_oracle_c` 0、4×LOAD `p_align=0x4000`）。

## 4. APK 构建路径 去 C 证明 / 生产 `libzd_jni.so`

- `tools/zd-sv/build-proto.sh` 重写：只调 `build-embedded-launcher.sh`，**不再编译 `zd_sv.c` / `zd_sv_launch.c`**（C 源保留为 oracle/档案，仅测试夹具构建可编译，不入 APK/jniLibs）。
- `tools/zd-sv/probe/build-probe.sh`：`ZD_ENGINE_IMPL=static`（默认）只构建内嵌启动器；static 探针 APK **不部署/不打包 `libzd_sv.so`**（构建标识：`ZD_LIBZD_SV_SO_PRESENT=0`、`ZD_ORACLE_C_SYMBOLS=0`）。
- 探针 APK（static3 重建）内容核对：`lib/arm64-v8a/` 仅 `libzd_bench.so / libzd_sv_launch.so / libzd_vpath_host.so / libzd_vseat_host.so`，**无 `libzd_sv.so`、无 C oracle 产物**；内嵌启动器含 `ZD_ENGINE_IMPL=rust-m5` 标识、`EMBEDDED_ENGINE_ID_COUNT=1`、4×LOAD `0x4000` 16KB 对齐、无 `_oracle_c` 符号。
- QA jniLibs（`terminal-core/src/vseatqa/jniLibs/arm64-v8a/`）：`libzd_sv_launch.so` = no_std 内嵌引擎版 **196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`**；**`libzd_sv.so` 按收口单 C 项保持 M5 已过 gate 的库 943,392 B / `53681f137edf3d25c7ede413472e781f1687e9f8f4d0ad3b8510f12ccd3c9313`**（未动；app packaging 排除，仅档案/夹具）。
- 生产 `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so` **未改动**（本次只改 zd_sv_launch 启动器；`zdjni`/`zd_vseat`/`zd_sv` 源未改）：**14,225,448 B / `5d03c795723627940ba69dda7eae4cfe55d3960a55f2a6ef0c8a26bbf06a84da`**；QA `native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so` **14,062,776 B / `6864a8f958d63eec264980c522e8d059cb6a7cea4b764376d7b7dfd044eb4edc`**；`libzd_proot.so` / PINNED 未动。PROVENANCE.md §4 已同步 QA 启动器新值（旧 462,640 / `8cac1672…` 留档）。

## 5. 真机门禁读数（AD3J023824001723，static3 全量，app 上下文，PROBE_DONE=1）

- rootfs `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 原件复用（201,999,860 B / `da37be1d…41db`）。
- 标识：`APP_ENGINE_MODE=embedded-static`、`ZD_ENGINE_IMPL=rust-m5`、`ZD_LIBZD_SV_SO_PRESENT=0`、`ZD_ORACLE_C_SYMBOLS=0`、`STATIC_NO_PRELOAD_SO_OK`、无 `LD_PRELOAD`、`host_filters=1 / guest_filters=2`（app 上下文：zygote app filter + 引擎 filter）；vpath plan env 17 条。
- **vseat 套件 51/51 PASS**（`ZD_VSEAT_CASE` 51 PASS / 0 FAIL；**`seat_lost=PASS`、`b4_seat_lost_rw=PASS`**）；`ZD_VSEAT_HOST_EXIT=0`；7/7 `ZD_VSEAT_T35A_*_HARD_GATE_OK`；`ZD_VSEAT_BASIC/SEAT_LOST/CLOSE_RANGE/SEAT_FD_HIDDEN _FAILS=0`；无 `ZD_VSEAT_ASSERT_FAIL` / `ZD_VSEAT_FAIL:`。
- 套件其他读数与基线一致：`PATH_OK 114`、`PATHFUZZ 950(503,142,211)`、`POLICY 98`、`EXEC_OK 44(malformed 19)`，vpath P0-3 各套件按基线完成。
- 固定 141 硬门标记：缺失 **28 项 = M4.5 基线已知环境缺失**（`ALL_EXIT_OK=1` + node24/node26/VPATH 相关 27 项），**新增缺失 0**；与 M45 基线缺失集合完全一致（无新增、无修复差异）。
- 错误事实更正：原报告/XML/`m6a_seat_lost_investigation.md` v2 的"raw syscall 240 是 arm64 未分配号/合成号/futex、被外层 seccomp KILL"结论错误，已全部更正为 `__NR_rt_tgsigqueueinfo` 与 §3 的真实根因链（历史 v2 文本在调查记录中保留并逐条标注更正）。

## 6. 测试 / 门禁 / XML

- cargo host：`zd_sv` 50/50、`zd_sv_launch` 4/4（host bin 0 test 可编译）、`zd_vseat` 46/46；`vpath-launch` 7/8（`shared_storage_symlink…` Windows 宿主既有失败，703266f 基线同败；`embedded_launcher_plan_omits_ld_preload` PASS）。B 项收口轮未改任何 `.rs`/`Cargo.*`/Kotlin/断言，cargo 单测沿用 523c566 收口读数、未重跑。
- aarch64 构建：`zd_sv`（ffi,pure,embed staticlib）+ `zd_sv_launch` no_std 内嵌启动器 196,648 B，`--release --locked --offline`，NDK r27.2.12479018，16KB 对齐；探针 APK 重建成功。
- 静态门禁全绿（B 项收口轮 2027-01-01T10:11:11Z 复跑 + 构建后终检，读数见 `tools/zd-sv/diff/evidence/m6a3_gates.txt`）：`check-security-gates.py`（exit 0）/ `check-unsafe.py`（601 处，exit 0）/ `check-purity-and-deps.py`（exit 0）/ `tools/zd-sv/check-declarations.sh`（`ZD_SV_DECLARATIONS_OK files=47`，exit 0） / `jni_bridge_manifest.py --check`（88 项，exit 0） / `git diff --check`（exit 0）。本轮未改任何源码/断言/默认。
- `check_jni_signatures.py`：**通过**（`:app:assembleVseatqaRel` 构建产出 `ZdJni.class` 后复跑：`[通过] 88 个 JNI 方法名与完整描述符均一致`，exit 0）。
- **QA 候选 APK 构建（B 项）**：已完成（构建 exit 0、包内容/签名/默认/最小冒烟通过），见 §8。
- XML：`docs/ZD-VSEAT-RUSTIFY-PHASE6-TESTS-20270101.xml`。

## 7. 体积

内嵌启动器 **196,648 B**（M6a 初版 Rust std 版 462,640 B；no_std 去除 std 运行时后减半以上；M1 Rust 等价 LD_PRELOAD 版 272,208 B、旧 C 版 6,496 B 留档）；QA 纯 Rust `libzd_sv.so` 943,392 B（M5 gate 版，未动、不入 APK）；生产 `libzd_jni.so` 14,225,448 B（未动）；QA 候选 APK `app-vseatqaRel.apk` **11,626,465 B**（E4 上一轮 81a2fa3 旧包 11,604,248 B / `c47e6d7b…f1199` 作废对照）。

## 8. B 项：QA 候选 APK 构建（已完成；B 通过）

**结论：B 通过。** 2027-01-01T10:43:03Z–10:48:02Z 在持有 build-lock heavy 槽期间实际构建 `:app:assembleVseatqaRel` 成功（exit 0，`BUILD SUCCESSFUL in 4m 57s`，161/161 tasks executed），产出 QA 候选 APK；包内容、启动器/`libzd_jni.so` 哈希、默认引擎、签名/对齐与真机最小启动/退出冒烟均实测通过（新链运行态见 §8.5 的 NOT_RUN 边界）。

### 8.1 构建结果

- 命令（phase6 工作树，HEAD `58cee4817b19ac40f5ac10d0fbea7fff4ed071e1`，本轮未改源码/断言/默认；构建前后源码树 clean，产物在忽略目录 `app/build`）：`gradlew.bat :app:assembleVseatqaRel --offline --max-workers=2 --no-build-cache --console=plain`
- 时间：2027-01-01T10:43:03Z（18:43:03+08:00）→ 2027-01-01T10:48:02Z（18:48:02+08:00），299s；exit 0；`BUILD SUCCESSFUL in 4m 57s`、`161 actionable tasks: 161 executed`（含 `:app:compileVseatqaRelKotlin` / `:app:minifyVseatqaRelWithR8` / `:app:lintVitalVseatqaRel` / `:app:packageVseatqaRel` / `:app:assembleVseatqaRel`）。
- APK：`app/build/outputs/apk/vseatqaRel/app-vseatqaRel.apk` **11,626,465 B / SHA-256 `9555be729f0902477fbc60649f10b8c9a0f003d71d12ec3151eca7ee754e1de3`**；`output-metadata.json`：applicationId `com.example.zhengdao.term.vseatqa`、variant `vseatqaRel`、versionCode 28 / versionName `0.2.7-qa`。
- 证据：`tools/zd-sv/diff/evidence/m6a3_apk_build.txt`（完整 Gradle 日志只留临时文件，不提交）。

### 8.2 构建锁排队与获取（全程守规：未杀/未绕过他人构建）

- 10:05Z 首次 `-Status`：heavy 被 pid 23740（`run=1487-local-review`，`lease=600min` 至 2027-01-01T19:25:42Z，heartbeat alive）持有；slot 1 同主；slot 2 free；free RAM 1.8–2.0GB < 3.84GB。
- 工具事实（读 v13 源码第 1330–1333 行）：`-Run` 分支递归 `-Acquire` 时未转发 `-Heavy`/`-MinFreeMb`，`-Heavy -Run` 实际会绕过 heavy 互斥与内存闸；本单改用等价 `-Acquire -Heavy`（同一 FIFO 票据 + 内存闸 `max(3GB, 25%×15.4GB)=3.84GB` + heavy 闸），未改共享工具、未 kill 对端进程。
- 排队过程（前 4 次均 exit=2，票据在 finally 清除，`queue: empty` 复核）：
  - attempt#1 10:06:38Z–10:09:41Z（183s）：`timeout: not enough free RAM (1.4GB < 3.8GB) for -Heavy`（`m6a3_apk_buildlock_attempt.txt`）
  - attempt#2 10:16:20Z–10:24:26Z（486s）：free RAM 0.9–1.8GB（`m6a3_apk_buildlock_attempt2.txt`；快照 `m6a3_apk_buildlock_status2.txt`）
  - attempt#3 10:24:46Z–10:33:51Z（545s）：free RAM 1.3–2.4GB（`m6a3_apk_buildlock_attempt3.txt`；对端日志自 18:00 起停在 `lintAnalyzeDebug`，18:21 推进至 `lintAnalyzeDebugAndroidTest/UnitTest`）
  - attempt#4 10:34:00Z–10:42:04Z（484s）：free RAM 一度 3.3–3.6GB 仍 <3.84GB；对端 GradleDaemon（pid 18004，`-Xmx4g`，WS 4.5GB）于 18:35 输出 `BUILD SUCCESSFUL in 1h 7m 14s`；`m6a3_apk_buildlock_attempt4.txt`
  - attempt#5 10:42:21Z–10:42:55Z（34s）：**exit=0**，`queue: YOUR TURN — slot 1 granted`、`heavy: acquired heavy slot`、guard pid 3816、`acquired: slot 1 pid=24236 host=小信多多 run=:app:assembleVseatqaRel`（`m6a3_apk_buildlock_attempt5.txt`）
- 构建完立即 `-Release -Slot 1`：`released: slot 1 (was pid=3816 ... liveness=alive)`；随后 `-Status`：`slot 1: free / slot 2: free / heavy: free / queue: empty`（过期 `.build-heavy` 由工具自动 parked，未手工删）。

### 8.3 APK 内容与一致性检查（实测，`m6a3_apk_content_check.txt`）

- 包结构：82 entries；`lib/` 共 3 项：
  - `lib/arm64-v8a/libandroidx.graphics.path.so` 10,096 B / `41e9a793c43a0f4fddb19e33f346bace464f30f888ba7b9eaf96294ea115bfb6`（androidx 运行时依赖）
  - `lib/arm64-v8a/libzd_jni.so` **14,062,776 B / `6864a8f958d63eec264980c522e8d059cb6a7cea4b764376d7b7dfd044eb4edc`**（与 QA jniLibs / PROVENANCE §4 记录逐字节一致）
  - `lib/arm64-v8a/libzd_sv_launch.so` **196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`**（M6a no_std 内嵌引擎版，与 PROVENANCE §4 一致）
- **`libzd_sv.so`：APK 内 0 项**（所有 ABI；含子串条目计数 0）——旧 C 版与 M5 纯 Rust 档案库均未打包；`libzd_proot.so` 亦不在 QA 包内（badging `native-code: 'arm64-v8a'`）。
- 包内 `libzd_sv_launch.so` 静态读数（对从 APK 解出的文件）：`ZD_ENGINE_IMPL=rust-m5` 计数 1、`_oracle_c` 字节 0 / dynsym 0、`libzd_sv.so` 字节 0、`LD_PRELOAD` 字节 0、4×LOAD `p_align=0x4000`、DT_NEEDED 仅 `libc.so`。
- 签名/对齐/badging（build-tools 36.0.0，`m6a3_apk_signature_badging.txt`）：
  - `apksigner verify --verbose --print-certs`：`Verifies`；v2 scheme true（v1/v3/v4/v3.1 false）；1 signer：`C=US, O=Android, CN=Android Debug`，证书 SHA-256 `44e2fe86b1f62a9fdb2e86805fe0a4dae7cad0c3024dbf6af84d0c45b5a3be18`；exit 0。
  - `aapt2 dump badging`：`package: name='com.example.zhengdao.term.vseatqa' versionCode='28' versionName='0.2.7-qa'`，minSdk 36 / targetSdk 36，`application-label:'证道终端 QA'`，`launchable-activity: com.example.zhengdao.term.MainActivity`，`native-code: 'arm64-v8a'`；badging 与 xmltree 均无 `debuggable` 属性。
  - `aapt2 dump xmltree`：`extractNativeLibs=true`（useLegacyPackaging，符合设计）；`zipalign -c -P 16 -v 4`：`Verification successful`（exit 0，含 16KB 页对齐检查）。

### 8.4 默认引擎与打包排除核对

- 默认未改（源码 + 构建前后 `git status` clean）：`rust/zdjni/src/vseat_backend.rs:14` `pub const ENGINE_LEGACY: u8 = 0`、`:45` `DEFAULT_ENGINE_MODE = ENGINE_LEGACY`；`SessionHostNative.kt:16` `ENGINE_LEGACY = 0`。
- 新链仅显式测试开关：QA 变体 `BuildConfig.VSEAT_QA=true` → `SessionManager.start` 走 `startQaVseat`（`configureVseatPlan` 后 `setEngine(ENGINE_VSEAT)`，失败 fail-closed）；生产变体不走该分支。`m6a3_apk_source_precheck.txt`。
- `app/build.gradle.kts:97` `excludes += "**/libzd_sv.so"` 未改且生效 —— 由 §8.3 APK 内 0 个 `libzd_sv.so` 实测证实。

### 8.5 真机最小启动/退出冒烟（AD3J023824001723，API 37，arm64-v8a；`m6a3_apk_device_smoke.txt`）

- 设备租约：`device-lock.ps1 -Acquire -Serial AD3J023824001723`（18:49:40+08:00）→ 完成后 `-Release`（status FREE）。`/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 原件未动。
- 安装：`adb install -r app-vseatqaRel.apk` → `Success`；`pm path` = `/data/app/.../com.example.zhengdao.term.vseatqa-.../base.apk`；`dumpsys package`：versionCode 28 / versionName 0.2.7-qa / primaryCpuAbi arm64-v8a。
- 设备解出的 `lib/arm64/`：`libandroidx.graphics.path.so` 10,096、`libzd_jni.so` 14,062,776、`libzd_sv_launch.so` 196,648 —— 无 `libzd_sv.so`、无 `libzd_proot.so`。
- 启动：`am start -W -n com.example.zhengdao.term.vseatqa/com.example.zhengdao.term.MainActivity` → `Status: ok`、`LaunchState: COLD`、`TotalTime: 257`；pid 26143；`mCurrentFocus` / `topResumedActivity` 均为该 Activity；nativeloader `Load .../lib/arm64/libzd_jni.so ... ok`；logcat 无 FATAL/SIGSEGV/SIGABRT；截图（临时，不提交）显示 QA 首启引导页（1 授予「所有文件访问」/ 2 安装 Debian 环境 / 3 打开终端，均待完成；按钮 去授权 / 工作台）。
- 退出：`am force-stop` 后 `ps -A | grep vseatqa` 为空、无崩溃日志。
- 清理：`adb uninstall` → `Success`；`pm list packages | grep zhengdao` 无 `com.example.zhengdao.term.vseatqa`；设备租约已释放。
- **新链运行态 NOT_RUN**：本次冒烟未启动终端会话（全新安装无 app filesDir 下 Debian rootfs，QA 构建按设计 fail-closed 拒绝回退），APK 内嵌启动器 `libzd_sv_launch.so` / M5 纯 Rust 引擎未在真机运行；M6a2 static 探针 51/51 读数不作为 APK 运行结果引用。

### 8.6 证据与未执行范围

- 证据：`m6a3_apk_build.txt`、`m6a3_apk_buildlock_attempt.txt` / `attempt2.txt` / `attempt3.txt` / `attempt4.txt` / `attempt5.txt`、`m6a3_apk_buildlock_status2.txt`、`m6a3_apk_content_check.txt`、`m6a3_apk_signature_badging.txt`、`m6a3_apk_device_smoke.txt`、`m6a3_apk_source_precheck.txt`、`m6a3_gates.txt`。
- 未执行（NOT_RUN）：APK 内新链端到端运行（设备安装 rootfs + 显式开关启动会话 + guest 51 项）、APK 的 E4 对照/性能读数 —— 属 E4/后续阶段，不在 M6a B 项范围。

## 9. 未做 / 边界（NOT_RUN）

- **E4**：未写预注册、未跑、未改 E4 v1/v2。`ENGINE_LEGACY` 默认仍 0，生产默认路径未切换（切换需用户批准）。
- **QA 候选 APK（B 项）**：已完成（§8：APK 11,626,465 B / `9555be72…e1de3`，包内 `libzd_sv.so`=0，签名/对齐/默认/最小冒烟通过）。**未做**：APK 内新链端到端运行（设备 rootfs 安装 + 显式开关启动会话 + guest 51 项）= NOT_RUN；APK 的 E4 对照/性能读数 = NOT_RUN。
- **契约冻结 / tag / 发版 / push / merge**：未做（本单边界）。`versionCode/versionName` 未动。
- `check_jni_signatures.py`：已通过（88 项一致，见 §6）。
- 设备侧清理：探针包已 uninstall（pm path 复核无包）；`/data/local/tmp` 调试物已删除；`/sdcard` rootfs 原件未动。本机 `.tmp-build` 不入库。

## 10. 证据清单（tools/zd-sv/diff/evidence/，不覆盖旧证据）

- M6a 初版：`m6a_static_app_result.txt`（static2 49/51）、`m6a_static_run_probe.txt`、`m6a_build_identification.txt`、`m6a_jnilibs_sha256.txt`；
- 收口更正：`m6a_seat_lost_investigation.md`（v2 原文保留 + v3 更正标注）、`m6a2_rootcause_evidence.md`（根因取证/最小复现/修复）、`m6a2_ptrace_excerpt.txt`（真机 ptrace 原始摘录）；
- 收口复验：`m6a2_static_app_result.txt`（static3 51/51）、`m6a2_static_run_probe.txt`、`m6a2_build_identification.txt`、`m6a2_jnilibs_sha256.txt`；
- B 项锁证据：`m6a2_buildlock_status.txt`（09:40:20Z 旧读数）；
- B 项本轮复验（2027-01-01T10:06Z–10:11Z）：`m6a3_apk_buildlock_attempt.txt`（`-Acquire -Heavy` 排队 183s exit=2 原始输出）、`m6a3_apk_buildlock_status.txt`（10:10:41Z 锁/对端/内存快照）、`m6a3_apk_source_precheck.txt`（源侧候选 jniLibs 哈希/启动器静态读数/包装排除/默认引擎，标注 NOT APK）、`m6a3_gates.txt`（静态门禁复跑读数）。
- B 项完成（2027-01-01T10:43Z–10:52Z）：`m6a3_apk_build.txt`（构建命令/HEAD/exit/APK 字节与 SHA）、`m6a3_apk_buildlock_attempt2.txt`/`attempt3.txt`/`attempt4.txt`/`attempt5.txt` 与 `m6a3_apk_buildlock_status2.txt`（排队至获取/heavy 释放全过程）、`m6a3_apk_content_check.txt`（APK lib 清单/包内启动器静态读数/libzd_sv.so=0）、`m6a3_apk_signature_badging.txt`（apksigner/aapt2/zipalign）、`m6a3_apk_device_smoke.txt`（真机安装/启动/退出/卸载/清理；新链运行态 NOT_RUN）。
