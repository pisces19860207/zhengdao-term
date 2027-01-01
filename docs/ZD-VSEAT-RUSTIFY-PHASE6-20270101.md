PARTIAL（A 真机 static 51/51 已收口：240 更正为 __NR_rt_tgsigqueueinfo、根因=启动器 Rust std 启动期 poll 坏 seat 页 -EIO→abort→SIGABRT→linker debuggerd handler trapped rt_sigaction→内核重置 SIGSYS 处置→SIGSYS(31) 死亡，修复=启动器 no_std；C QA libzd_sv.so 保持 M5 gate 版；B QA 候选 APK 仍未构建 NOT_RUN —— 2027-01-01T10:06:38Z 起按 build-lock `-Acquire -Heavy` 实测排队 183s 超时 exit=2：heavy 锁仍由 pid 23740（run=1487-local-review，lease 至 19:25:42Z，heartbeat alive）持有，且内存闸期间主机空闲内存 0.9–1.4GB < 3.84GB；未取槽、未启动 Gradle、无 APK/包内容/签名/冒烟读数）

# ZD-VSEAT-RUSTIFY-PHASE6-20270101 · M6a（生产注入链 C + APK 构建 去 C + 新生产候选）

分支 `feat/zd-vseat-rustify-phase6-20270101`（工作树 `wt-zd-vseat-rustify-phase6`，基于 phase5 HEAD `703266fa03242b35b191309c8e2fe2ffdaebd48f`）。
本报告只覆盖 M6a 及收口；E4 重跑、`ENGINE_LEGACY` 切换、契约冻结/tag/发版均 **未做**（NOT_RUN），生产仍 proot + 内核 PTY、NO-GO。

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
- 静态门禁全绿（B 项收口轮 2027-01-01T10:11:11Z 复跑，读数见 `tools/zd-sv/diff/evidence/m6a3_gates.txt`）：`check-security-gates.py`（exit 0）/ `check-unsafe.py`（601 处，exit 0）/ `check-purity-and-deps.py`（exit 0）/ `tools/zd-sv/check-declarations.sh`（`ZD_SV_DECLARATIONS_OK files=47`，exit 0） / `jni_bridge_manifest.py --check`（88 项，exit 0） / `git diff --check`（exit 0）。本轮未改任何源码/断言/默认。
- `check_jni_signatures.py`：NOT_RUN（需 Gradle 编译产物 `ZdJni.class`；本次无 Gradle 构建完成，CI 会执行）。
- **QA 候选 APK 构建（B 项）**：见 §8（锁/内存阻塞实况）。
- XML：`docs/ZD-VSEAT-RUSTIFY-PHASE6-TESTS-20270101.xml`。

## 7. 体积

内嵌启动器 **196,648 B**（M6a 初版 Rust std 版 462,640 B；no_std 去除 std 运行时后减半以上；M1 Rust 等价 LD_PRELOAD 版 272,208 B、旧 C 版 6,496 B 留档）；QA 纯 Rust `libzd_sv.so` 943,392 B（M5 gate 版，未动）；生产 `libzd_jni.so` 14,225,448 B（未动）。

## 8. B 项：QA 候选 APK 构建（本轮实测仍阻塞 → NOT_RUN，B 未完成）

**结论：B 未完成。`':app:assembleVseatqaRel'` 未执行，无 QA 候选 APK、无 APK 路径/字节数/SHA-256，包内容/签名/安装冒烟全部 NOT_RUN。首行维持 PARTIAL。** 本轮（2027-01-01T10:06Z–10:11Z）不是只读 `-Status`，而是按 build-lock 的 FIFO/资源闸实测排队，结果仍是超时。

### 8.1 真实排队实测（2027-01-01T10:06:38Z–10:09:41Z，183s，exit=2）

- 命令：`pwsh -NoProfile -File _zd-toolroom\02-build\build-lock.ps1 -Repo C:\Users\guoli\AndroidStudioProjects\wt-zd-vseat-rustify-phase6 -Slots 2 -TimeoutMin 3 -Acquire -Heavy -RunTag ':app:assembleVseatqaRel' -LeaseMin 60`
- 结果：`exit=2`，`timeout: not enough free RAM (1.4GB < 3.8GB) for -Heavy`；全程未取得槽位、未启动 Gradle、未改动任何锁文件；排队票据已在 finally 中清除（`queue: empty`）。
- 回声（每 30s）：slot 1 一直为 `pid=23740 host=小信多多 run=1487-local-review ... (alive)`（heartbeat 31–119s，age 40.9→43.6min）；内存闸要求 `max(3GB, 25% × 15.4GB) = 3.84GB`，期间 free RAM 依次 0.9 / 1.0 / 1.1 / 1.1 / 1.2 / 1.3 / 1.4GB，均远低于闸值。
- 原始输出：`tools/zd-sv/diff/evidence/m6a3_apk_buildlock_attempt.txt`。

### 8.2 工具事实：`-Heavy -Run` 在 v13 不会转发 `-Heavy`（本轮改用等价 `-Acquire -Heavy`，未绕过）

- 读 v13 源码 `build-lock.ps1` 第 1330–1333 行：`-Run` 分支递归调用 `-Acquire -RunTag $Run -OwnerPid $PID` 时**未转发 `-Heavy`/`-MinFreeMb`**；因此 `-Heavy -Run ':app:assembleVseatqaRel'` 实际不带内存闸与 heavy 互斥（会绕过对端 heavy 构建的独占）。
- 本单不绕过、不抢跑、不杀 pid 23740（也未动其 `D:\zd-build\wt-1487-tree` / `D:\zd-build\logs\1487-review.log`），改用 `-Acquire -Heavy` 走完全相同的 FIFO 票据 + 内存闸 + heavy 闸；等超时后如实记 NOT_RUN。
- 后续要么修工具让 `-Run` 转发 `-Heavy`，要么按 8.5 的 `-Acquire -Heavy` 持槽后手动跑 `gradlew.bat`。

### 8.3 资源与对端快照（2027-01-01T10:10:41Z，`m6a3_apk_buildlock_status.txt`）

- `build-lock.ps1 -Status`：`slot 1: pid=23740 ... run=1487-local-review ... (alive)`（lock-age 45.0min，hb 59s，lease 600min 至 2027-01-01T19:25:42Z）；`slot 2: free`；`mem: free 1.3GB / total 15.4GB`；`heavy: HELD pid=23740`；`queue: empty`。
- `.build-heavy`：`host=小信多多 pid=23740 at=2027-01-01T09:25:42.584Z`。
- 对端进程（只读查看，未干预）：pid 23740 为 `build-lock.ps1 ... -RunTag '1487-local-review' -LeaseMin 600 -Heavy -MinFreeMb 2000 -Hold`；其 GradleDaemon（pid 18004，`-Xmx4g`，工作集 4.5GB）正在跑 `:app:testDebugUnitTest :app:detektWall :app:detektReport :app:lintDebug :app:compileReleaseKotlin`；对端日志 `D:\zd-build\logs\1487-review.log` 459,536 B，mtime 2027-01-01T18:00:13 本地，停在 `lintAnalyzeDebug`。
- `app/build/outputs/apk` 不存在（`app\build\outputs\apk exists=False`）：无任何 APK 产物可做内容/签名校验。

### 8.4 候选源件预检（仅源侧前置条件，**不能替代 APK 证据**，见 `m6a3_apk_source_precheck.txt`）

- QA jniLibs 输入（HEAD `523c566b29c3315af1a803b43572c18a3f4a1c5e`，本轮未改）：`terminal-core/.../vseatqa/libzd_sv_launch.so` 196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`；`terminal-core/.../vseatqa/libzd_sv.so` 943,392 B / `53681f137edf3d25c7ede413472e781f1687e9f8f4d0ad3b8510f12ccd3c9313`（M5 gate 版，仅档案/夹具）；`native-core/.../vseatqa/libzd_jni.so` 14,062,776 B / `6864a8f958d63eec264980c522e8d059cb6a7cea4b764376d7b7dfd044eb4edc`；`native-core/src/main/.../libzd_jni.so` 14,225,448 B / `5d03c795723627940ba69dda7eae4cfe55d3960a55f2a6ef0c8a26bbf06a84da`；`libzd_proot.so` 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`（未动，PROVENANCE/PINNED 门禁通过）。
- 候选启动器源件静态读数（llvm-readelf/llvm-nm 对源件，不是 APK 内文件）：`ZD_ENGINE_IMPL=rust-m5` 计数 1、`_oracle_c` 0、`libzd_sv.so` / `LD_PRELOAD` 字节 0、4×LOAD `p_align=0x4000`、DT_NEEDED 仅 `libc.so`。
- `app/build.gradle.kts` 未改：第 97 行 `excludes += "**/libzd_sv.so"` 仍在；`rust/zdjni/src/vseat_backend.rs:14/45` 与 `SessionHostNative.kt:16` 仍为 `ENGINE_LEGACY = 0` 默认。
- 预检**不等于** APK 内容检查：包内是否 0 个 `libzd_sv.so`、启动器 SHA、`libzd_jni.so` 与 PROVENANCE 一致、apksigner/aapt2、安装冒烟仍未验证。

### 8.5 就绪后的执行口径（未执行，留给能拿到锁的下一轮）

- 条件：heavy 槽释放（对端 `-Hold` 退出或 lease 到期）**且** `build-lock.ps1 -Status` 判定 free RAM ≥ 3.84GB，且槽位空闲。
- 命令（两选一）：
  1. `-Acquire -Heavy -RunTag ':app:assembleVseatqaRel' -TimeoutMin N -LeaseMin 90` 持槽成功 → 同进程调用 `gradlew.bat :app:assembleVseatqaRel --console=plain` → `-Release -Slot k`；或
  2. 修好工具 `-Run` 转发 `-Heavy` 后再用 `-Heavy -Run ':app:assembleVseatqaRel'`。
- 成功后仍需完成交付单 §三 的 1)–5)：包内 lib 清单与 `libzd_sv.so` 为 0、启动器/`libzd_jni.so` SHA 与 PROVENANCE 对账、默认 `ENGINE_LEGACY=0` 与新链显式开关核对、apksigner/aapt2、真机安装冒烟（显式测试开关）与卸载清理，并产出 `m6a3_apk_*` 实测证据后 B 才可判过。

## 9. 未做 / 边界（NOT_RUN）

- **E4**：未写预注册、未跑、未改 E4 v1/v2。`ENGINE_LEGACY` 默认仍 0，生产默认路径未切换（切换需用户批准）。
- **QA/生产候选 APK（B 项）**：NOT_RUN —— §8.1 实测 `-Acquire -Heavy` 排队 183s 超时 exit=2（heavy 被 pid 23740 `1487-local-review` 持有 + free RAM 0.9–1.4GB < 3.84GB）；未取槽、未启动 Gradle、无 APK；APK 内容/签名/安装冒烟均未执行（`check_jni_signatures.py` 仍 NOT_RUN，无 Gradle 产物）。候选 jniLibs 源件与 PROVENANCE 登记见 §8.4（仅源侧预检）。
- **契约冻结 / tag / 发版 / push / merge**：未做（本单边界）。`versionCode/versionName` 未动。
- `check_jni_signatures.py`：NOT_RUN（无 Gradle 产物）。
- 设备侧清理：探针包已 uninstall（pm path 复核无包）；`/data/local/tmp` 调试物已删除；`/sdcard` rootfs 原件未动。本机 `.tmp-build` 不入库。

## 10. 证据清单（tools/zd-sv/diff/evidence/，不覆盖旧证据）

- M6a 初版：`m6a_static_app_result.txt`（static2 49/51）、`m6a_static_run_probe.txt`、`m6a_build_identification.txt`、`m6a_jnilibs_sha256.txt`；
- 收口更正：`m6a_seat_lost_investigation.md`（v2 原文保留 + v3 更正标注）、`m6a2_rootcause_evidence.md`（根因取证/最小复现/修复）、`m6a2_ptrace_excerpt.txt`（真机 ptrace 原始摘录）；
- 收口复验：`m6a2_static_app_result.txt`（static3 51/51）、`m6a2_static_run_probe.txt`、`m6a2_build_identification.txt`、`m6a2_jnilibs_sha256.txt`；
- B 项锁证据：`m6a2_buildlock_status.txt`（09:40:20Z 旧读数）；
- B 项本轮复验（2027-01-01T10:06Z–10:11Z）：`m6a3_apk_buildlock_attempt.txt`（`-Acquire -Heavy` 排队 183s exit=2 原始输出）、`m6a3_apk_buildlock_status.txt`（10:10:41Z 锁/对端/内存快照）、`m6a3_apk_source_precheck.txt`（源侧候选 jniLibs 哈希/启动器静态读数/包装排除/默认引擎，标注 NOT APK）、`m6a3_gates.txt`（静态门禁复跑读数）。
