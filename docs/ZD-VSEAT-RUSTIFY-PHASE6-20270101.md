PARTIAL（M6a 主体 DONE：生产链 C 选型落地 + APK 构建去 C + QA 候选产物齐备；真机 vseat 49/51——seat_lost/b4_seat_lost_rw 两例 FAIL 根因未定案，已完整记录排查；QA APK 构建被构建锁占用 NOT_RUN；E4/ENGINE_LEGACY/默认切换未做）

# ZD-VSEAT-RUSTIFY-PHASE6-20270101 · M6a（生产注入链 C + APK 构建 去 C + 新生产候选）

分支 `feat/zd-vseat-rustify-phase6-20270101`（工作树 `wt-zd-vseat-rustify-phase6`，基于 phase5 HEAD `703266fa03242b35b191309c8e2fe2ffdaebd48f`）。
本报告只覆盖 M6a；E4 重跑、`ENGINE_LEGACY` 切换、契约冻结/tag/发版均 **未做**（NOT_RUN），生产仍 proot + 内核 PTY、NO-GO。

## 1. 生产注入链选型：C（静态内嵌启动器），证据

**选 C**：`rust/zd_sv_launch`（bin）经 `build.rs` 把 `libzd_sv.a`（`--no-default-features --features ffi,pure,embed`）静态编入启动器；引擎 `.init_array` 构造器 `zdsv_init` 在 `main` 之前安装 seccomp filter（进程内 `SECCOMP_RET_TRAP + SIGSYS`），无 `LD_PRELOAD`、无独立 `libzd_sv.so` 注入通道。运行路径真正使用 M5 纯 Rust guest 引擎（标识 `ZD_ENGINE_IMPL=rust-m5`，`_oracle_c` 符号 0）。

- B（`SECCOMP_RET_USER_NOTIF` 监督进程）判定：M5 留下的 `rust/probe` P0 仅证明 `NEW_LISTENER + NOTIF_RECV/ADDFD/SEND` 对 `getppid` 可用；M5 纯 Rust 引擎的 trap/`uc_sigmask`/进程内 ELF exec/trampoline 语义全部依赖进程内 SIGSYS，B 需把全部 trap 路径重写到监督进程侧，M6a 内无法达到功能等价（M5/M4.5 已在 SIGSYS 语义上完成 51/51 差分）。B 留作未来项，未保留任何"两套默认路径"的含糊状态。
- A（LD_PRELOAD）不作为生产终态：仅保留于探针测试夹具模式（`ZD_ENGINE_IMPL=hybrid|pure|oracle` + `zd_static=false`），生产/QA 构建与默认路径均不选中；探针 static 模式不部署、不引用 `libzd_sv.so`（`ZD_LIBZD_SV_SO_PRESENT=0`）。

## 2. 生产链 call chain（M6a 后）

`SessionHostNative.kt`（`ENGINE_LEGACY=0` 默认不变，`ENGINE_VSEAT=1` 测试开关）→ JNI `build_plan_config`（`rust/zdjni/src/session_api.rs`：`launcher = lib/native/libzd_sv_launch.so`，`preload = ""`）→ `vpath-launch::plan_launch`（preload 为空 ⇒ 不校验、不写 `LD_PRELOAD`，env 17 条）→ `vpath-host --preload` 可省略 → `zd_vseat::unix::SessionConfig.preload` 为空 ⇒ 子进程不设 `LD_PRELOAD` → **静态内嵌引擎启动器**：`.init_array` 构造器自装 filter → `execve` trap → 进程内 ELF loader → guest。测试夹具仍可显式传 `--preload`（`session_config_from_plan` 仅非空时设 `LD_PRELOAD`；`VseatTransport::validate` 夹具口径不变）。

## 3. APK 构建路径 去 C 证明

- `tools/zd-sv/build-proto.sh` 重写：只调 `build-embedded-launcher.sh`，**不再编译 `zd_sv.c` / `zd_sv_launch.c`**（C 源保留为 oracle/档案，仅测试夹具构建可编译，不入 APK/jniLibs）。
- `tools/zd-sv/probe/build-probe.sh`：`ZD_ENGINE_IMPL=static`（默认）只构建内嵌启动器；static 探针 APK **不部署/不打包 `libzd_sv.so`**（构建标识：`ZD_LIBZD_SV_SO_PRESENT=0`、`ZD_ORACLE_C_SYMBOLS=0`）。
- 探针 APK（static2 重建）内容核对：`lib/arm64-v8a/` 仅 `libzd_bench.so / libzd_sv_launch.so / libzd_vpath_host.so / libzd_vseat_host.so`，**无 `libzd_sv.so`、无 C oracle 产物**；内嵌启动器含 `ZD_ENGINE_IMPL=rust-m5` 标识、`EMBEDDED_ENGINE_ID_COUNT=1`、4×LOAD `0x4000` 16KB 对齐、无 `_oracle_c` 符号。
- QA jniLibs（`terminal-core/src/vseatqa/jniLibs/arm64-v8a/`）：`libzd_sv_launch.so` 替换为内嵌引擎版 **462,640 B / `8cac16727a333aa76d7f57ca99111cca5dfc6cfa3669bf67b743dc7011849a48`**；**`libzd_sv.so` 按收口单 C 项恢复 M5 已过 gate 的库 943,392 B / `53681f137edf3d25c7ede413472e781f1687e9f8f4d0ad3b8510f12ccd3c9313`**（git 703266f 逐字节恢复，不为 embed 重编；该库仅为档案/测试夹具，app packaging 排除；M6a 重建值 `cc807f67…5125` 无新行为 gate，弃用并留档说明）。PROVENANCE.md §4 已同步（含 M1 Rust 版 272,208 B / `caeb44bb…`、旧 C 6,496 B / `3cfd74ad…` 留档）。

**关键缺陷修复（本次排查发现）**：`rust/zd_sv_launch/build.rs` 原未声明 `cargo:rerun-if-changed=<libzd_sv.a>`——引擎静态库更新后 cargo 不重链启动器，**静默内嵌旧引擎**。已补 `rerun-if-changed`，全部产物以修复后构建为准。

## 4. 生产 `libzd_jni.so` 重编（AGENTS 义务）

`rust/zdjni` + `rust/zd_vseat` 改动触发重编（NDK r27.2.12479018，`aarch64-linux-android35`，16KB 对齐，`--release --locked`）：
- 生产 `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`：**14,225,448 B / `5d03c795723627940ba69dda7eae4cfe55d3960a55f2a6ef0c8a26bbf06a84da`**
- QA `native-core/src/vseatqa/jniLibs/arm64-v8a/libzd_jni.so`：**14,062,776 B / `6864a8f958d63eec264980c522e8d059cb6a7cea4b764376d7b7dfd044eb4edc`**
- `libzd_proot.so` / PINNED 未动：`c6571196…`。PROVENANCE.md §4 已同步；`check-security-gates.py` PASS。

## 5. 真机门禁读数（AD3J023824001723，static2 全量，PROBE_DONE=1）

- rootfs `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 原件复用（201,999,860 B / `da37be1d…41db`）。
- `APP_ENGINE_MODE=embedded-static`；**无 `LD_PRELOAD`、无 `libzd_sv.so` 部署**（`ZD_LIBZD_SV_SO_PRESENT=0`）；vpath plan env 17 条（static 适配值，断言同步为 17，其余字段不变）。
- **vseat 套件 49/51 PASS**；`static_raw_basic / crash_reap / exec_seat / winch / winch_ioctl / bash_interactive / dash_interactive / intr / jobs / read_line / termios_set / close_range_exec / py_subprocess` 等 49 例全过（含 `guest_filters=2 / host_filters=1`、crash `signal=31` 语义）。
- **FAIL 2 例：`seat_lost`、`b4_seat_lost_rw`**——guest 零转录、SIGSYS(31)。收口单追加排查（v2，详见 `tools/zd-sv/diff/evidence/m6a_seat_lost_investigation.md`）：
- 构造器逐点日志证明坏 seat 页路径完整走完、filter 安装成功（C4），死亡在 std init；
- 完整死亡前轨迹（suite 与 seat_dbg 上下文一致）：4×mprotect → ppoll 派发 -EIO（损坏页）→ rt_sigprocmask OK → getpid/gettid/getuid OK → **raw syscall 240（arm64 未分配号，op=0x24c0/val=6）→ 被外层 seccomp KILL**；
- 引擎 BPF 对非 trap-list 号默认**放行**（仅 arch 失配/vfork-clone 例外），放行后由 Android 策略 KILL，引擎日志天然不可见；240 号不在引擎任何常量表/ZD_RS_EABI 桥表，属非法/合成号；
- phase5 LD_PRELOAD 链在同驱动上下文轨迹一致；phase5 原版全量探针（app 上下文）在当前设备 51/51；
- **剩余未知**：240-svc 的发出者与「仅 vseat 配置+坏页才发出」的完整因果链未定案（stripped+PIE 无法静态定位 0x4f40 宿主符号；user build 无 strace/ptrace/tombstone）→ 按收口单口径如实 PARTIAL，修复方向（BPF 未知号 fail-closed 或定位发出者）留后续单/E4。
- 固定 141 硬门标记：缺失 44 = M4.5 基线既有 28 + **新增 16（全部为上述两例的批次聚合标记 `*_OK` / `*_HARD_GATE_OK`，无其他新增缺失）**；与 m45_rust_path 基线共同命中 265 标记。
- smoke 各套件（sigtest/identity/proc/argv/hotpath/userptr/cloexec/review4-6/escape_guard）与 vpath P0-3 全部按基线读数完成；`PATH_OK / PATHFUZZ 950(503,142,211) / POLICY 98 / EXEC_OK 44(malformed 19)` 与 M5 基线一致；`ZD_VPATH_P0_3_HARD_GATE_FAIL=1` 为 M3/M4/M4.5/M5 全部历史证据中的既有 node24 rootfs 缺失项，非本单引入。

## 6. 测试 / 门禁 / XML

- cargo host：`zd_sv` 50/50、`zd_sv_launch` 4/4、`zd_vseat` 46/46（与 phase5 基线一致）、`vpath-launch` 7/8（`shared_storage_symlink…` Windows 宿主既有失败，703266f 基线同败；M6a 新增用例 `embedded_launcher_plan_omits_ld_preload` PASS）。
- aarch64 构建：`zd_sv`（ffi,pure cdylib 943,392 B；ffi,pure,embed staticlib）与 `zd_sv_launch` 内嵌启动器 462,640 B，`--release --locked --offline`；`zdjni` 生产+QA 重编见 §4。
- 静态门禁全绿：`check-security-gates.py` / `check-unsafe.py` / `check-purity-and-deps.py` / `check-declarations.sh` / `jni_bridge_manifest.py --check` / `git diff --check`。
- NOT_RUN：`check_jni_signatures.py`（需 Gradle 编译产物）、QA/生产 APK 构建（`build-lock` heavy 槽被其他会话占用至 ~17:32Z 且空闲内存 1.0GB<3GB）——候选源件已就绪，解锁后执行 `build-lock.ps1 -Heavy -Run ':app:assembleVseatqaRel'` 即可；CI 会补跑签名门禁。
- XML：`docs/ZD-VSEAT-RUSTIFY-PHASE6-TESTS-20270101.xml`（tests=75 / failures=2 / skipped=8，含失败与 NOT_RUN 原因）。

## 7. 体积

内嵌启动器 462,640 B（M1 Rust LD_PRELOAD 版 272,208 B、旧 C 版 6,496 B——静态内嵌体积增长来自内嵌的 943,392 B 级引擎代码按需链接后的净增）；QA 纯 Rust `libzd_sv.so` 943,392 B（与 M5 同尺寸）；生产 `libzd_jni.so` 14,225,448 B（M5 值 14,225,520 B，-72 B）。相对 0.2.7 旧生产（C 引擎 133,312 B + C 启动器 6,496 B）：纯 Rust 化后引擎+启动器合计显著增大，属预期（引擎全量 Rust 化），优化空间留 M6b（如 `-Os`/strip 审计）。

## 8. 未做 / 边界（NOT_RUN）

- **E4**：未写预注册、未跑、未改 E4 v1/v2。`ENGINE_LEGACY` 默认仍 0，生产默认路径未切换（切换需用户批准）。
- **QA/生产候选 APK**：收口时构建锁仍被其他会话占用（slot1 pid=9808，lease 至 2027-01-01T17:32Z，heartbeat 存活）且空闲内存 2.0GB<3GB，按收口单要求 NOT_RUN 并留存锁证据；候选 jniLibs 源件与 PROVENANCE 登记已就绪。
- **契约冻结 / tag / 发版 / push / merge**：未做（本单边界）。`versionCode/versionName` 未动。
- `seat_lost` / `b4_seat_lost_rw` 根因：未定案（§5），建议 E4 预注册一并差分定位。
- 设备侧清理：探针包已 uninstall（pm path 复核无包）；`/data/local/tmp` 调试物已删除；`/sdcard` rootfs 原件未动。本机 `.tmp-build` 不入库。

## 9. 证据清单（tools/zd-sv/diff/evidence/，不覆盖旧证据）

`m6a_static_app_result.txt`（static2 全量读数）、`m6a_static_run_probe.txt`（全量运行日志）、`m6a_build_identification.txt`（impl 选择器 + 内嵌标识 + 去 C 读数）、`m6a_jnilibs_sha256.txt`（全部候选库 SHA）、`m6a_seat_lost_investigation.md`（两例 FAIL 完整排查记录与插桩轨迹）。
