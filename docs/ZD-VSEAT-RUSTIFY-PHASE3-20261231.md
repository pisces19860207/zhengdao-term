DONE

# 证道终端虚径/虚席 Rust 化第三阶段（M3：resolve 迁移与 Rust 路径行为门禁）交付报告（2026-12-31，完成版）

> **本单状态：DONE（仅指 M3 gate 已满足）。** `zd_sv::resolve`（`tools/zd-sv/zd_sv.c:1395-2631`，36 个函数）已逐函数迁移到 `rust/zd_sv/src/resolve.rs`，经最小 FFI 桥（`rust/zd_sv/src/sys.rs` + `tools/zd-sv/zd_resolve_bridge.h` + `zd_sv.c` 的 `#ifdef ZD_RESOLVE_RUST` 桥接段）接入探针使用的 `libzd_sv.so` 构建路径；真机（AD3J023824001723）上 **Rust 路径三套件读数与 C 基线全量一致**：`smoke-paths.sh` PATH_OK **114**、`smoke-pathfuzz.sh` **950**（COV_CELLS=503 / COV_NOVEL=142 / ESCAPE_CHECKS=211）、`smoke-policy.sh` **98**（含 M2b 43 项 GLUE），且三套件输出区块与 C 基线**逐行一致**（§3）。
>
> **这不等于虚径/虚席 Rust 化完成或可替换 C 版**：C 引擎仍是唯一完整实现，M3 仅完成 resolve 一族（exec/ELF、整套 syscall 分发表、信号/filter/init、M5 的 QA `libzd_sv.so` 替换、M6 生产注入链均未做）；生产默认仍 `ENGINE_LEGACY`=proot+内核 PTY、NO-GO。`libzd_sv.so` 本轮只在探针/被测构建中出现（M3 中间态），未替换 `terminal-core/src/vseatqa/jniLibs/libzd_sv.so`，未重打 APK，未跑/改 E4，未动 `0124a9f`、版本号、`libzd_proot.so`/PINNED、`ENGINE_LEGACY`。
>
> 分支 `feat/zd-vseat-rustify-phase3-20261231`（工作树 `wt-zd-vseat-rustify-phase3`），基线 `b983ff32a3b7297b34731e8b36093245682e21a0`；前序提交 `b0fcbee`、`b983ff3` 保留不改写；未 push/merge/tag。

## 0. 提交链

- 基线：`b983ff32a3b7297b34731e8b36093245682e21a0`（M3 复工提交；`b0fcbee` 等前序提交保留不改写）。
- 本单实现提交：`f34b2e8ade767dc1dfe32d96736ea68b6a28d480`（26 文件：resolve/sys/abi Rust 实现、`zd_resolve_bridge.h`、`zd_sv.c` 桥接、`build-probe.sh`、policy/util 零分配核、check-unsafe/UNSAFE-AUDIT、design §6、报告/XML/证据、`m3-compare-readings.py`）。
- 说明：会话期间分支上另有 `570c5799367789890b6222839736c6a2ec54144f`（"蓝总管—Rust化剩余C模块清单与体积台账"，仅新增 `docs/ZD-SV-VSEAT-RUSTIFICATION-REMAINING-20261231.md` 1 文件；该文档写于本单完成前、称"M3 resolve 未完成"），**非本单产出**；按其当时状态如实属未完成，本单完成后以本报告 §3 为准。本单未改写历史，`f34b2e8` 置于其上，26 个文件与 `570c579` 无重叠。

## 1. 环境、基线与 C 基线复验

- 设备 AD3J023824001723（arm64-v8a / ABI arm64 / PAGE_SIZE=4096）；rootfs 资产沿用 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`（201,999,860 B，SHA-256 `da37be1d…41db`，本机复核同 SHA），**未重下、未重建**。
- 探针环境重建（上一轮清理已卸载 probe）：`adb pull` → 本机 python `zstandard` 解压为 808,120,320 B tar → push `/data/local/tmp/rootfs.tar` → `run-as com.example.zdsvprobe tar -xf … -C files/rootfs`（800M，`bin/bash` 1,412,096 B、`usr/bin/python3.13` 6,673,712 B 在位）→ `build-probe.sh` 重建安装。
- **C 基线（b983ff3 证据复用）**：`tools/zd-sv/diff/evidence/m3_c_baseline_app_result.txt`（SHA-256 `38bf0e5d…b1f0`，未改写）：smoke-paths PATH_OK **114**、smoke-pathfuzz **950**（240/503/142/211）、smoke-policy **98**；`ALL_EXIT_OK=0`（原因：`ARGV_NODE_FAIL 24_paths_executable /opt/zd-node24/bin/node`（rootfs 无 node24）、`VPATH_P03_SUITE_HOST_EXIT=1`）。
- **C oracle 当前树复验**：用本轮改后的 `zd_sv.c` 以 `ZD_RESOLVE_IMPL=c`（不定义 `ZD_RESOLVE_RUST`）编出 C oracle 臂 `libzd_sv_c2.so`（133,440 B，SHA-256 `e0801a1b…3368`，标识串 `ZD_RESOLVE_IMPL=oracle-c`），同机直跑三套件：**114 / 950(503,142,211) / 98**，与基线一致，证明本轮对 `zd_sv.c` 的改动在 C oracle 构建下语义零变化（证据 `m3_c_oracle_recheck_direct_{paths,pathfuzz,policy}.out`）。

## 2. 实现：`zd_sv::resolve` C→Rust 迁移与最小 FFI 桥

### 2.1 新增/改动文件

| 文件 | 说明 |
|---|---|
| `rust/zd_sv/src/resolve.rs`（2032 行） | C `zd_sv.c:1395-2631` resolve 区 36 函数逐分支迁移；**零 `unsafe` 纯安全 Rust** |
| `rust/zd_sv/src/sys.rs`（1186 行） | M3 桥**唯一 unsafe 边界**：C 引擎态薄封装（`gate6`、全局态只读/受限写、内部 fd/seat、`user_write`）+ 36 个 `zd_rs_*` 同签名导出跳板 + ABI 自检 + 宿主链接桩 |
| `rust/zd_sv/src/abi.rs`（221 行） | C↔Rust 共享布局/常量镜像：`BindEnt`（648B）、`Stat`（128B，`st_mode@16`）、arm64 常量（`O_*`/`AT_*`/`__NR_*`/errno/`ZD_VSEAT_TTY_PATH`）与 `ABI_EXPECT`（44 项） |
| `tools/zd-sv/zd_resolve_bridge.h`（169 行） | 共享契约头：镜像结构 + `_Static_assert` + 44 项 ABI 常量索引 + `zd_rs_*` 原型 |
| `tools/zd-sv/zd_sv.c` | ① include 桥头；② resolve 区前插入 `#ifdef ZD_RESOLVE_RUST` 宏改名（36 函数 → `*_oracle_c`）+ oracle 前向声明，**原区代码文本零改动**；③ resolve 区后 36 个同名分发函数转调 `zd_rs_*`；④ 文件尾 `ZD_RESOLVE_RUST` glue 段（`zd_c_*` 22 个、`rust_eh_personality` 空桩、`zd_resolve_oracle_anchor[]` used 表钉住 36 个 `_oracle_c` 防 `-O2` 丢弃）；⑤ C oracle 构建标识串 `ZD_RESOLVE_IMPL=oracle-c` |
| `rust/zd_sv/Cargo.toml` / `lib.rs` | `crate-type = ["rlib","staticlib"]`；features `default=["std"]`、`ffi`（`#![cfg_attr(not(feature="std"), no_std)]`）；bins `required-features=["std"]`；release `strip=false`（保留 `zd_rs_*` 符号供链接/核验）；no_std `#[panic_handler]` → `sys::abort()`（fail-closed exit 127） |
| `rust/zd_sv/src/policy.rs` / `util.rs` | 抽出零分配决策核 `policy_check_resolved_raw` / `proc_suffix_allowed_with`（M2 的 `BindTable` 版改为薄包装，行为与 M2 差分口径不变；新增 2 个 host 测试）；util 增加 `zslen_slice`，alloc 依赖项按 `std` feature 门控 |
| `tools/zd-sv/probe/build-probe.sh` | 新增 `ZD_RESOLVE_IMPL=rust|c`（默认 rust）：arm64 Rust 混合（cargo `--no-default-features --features ffi --release --offline --locked --target aarch64-linux-android` 产出 `libzd_sv.a` → clang `-DZD_RESOLVE_RUST` 链接）；x86_64 始终 C oracle；日志打印选择器、的标识串（`grep -ao ZD_RESOLVE_IMPL=…`）、`ZD_RS_EXPORTED_SYMBOLS` / `ZD_ORACLE_C_SYMBOLS` |
| `tools/check-unsafe.py` / `docs/UNSAFE-AUDIT.md` | 登记 `rust/zd_sv/src/sys.rs`（71 处 unsafe，逐处 SAFETY + 不变式审计行）；**补登记 Phase 1 漏登的 `rust/zd_sv_launch/src/main.rs`（2 处）**——见 §4 说明 |

### 2.2 函数映射（C oracle → Rust，36/36）

| C 函数（`zd_sv.c` 基线行） | Rust（`resolve.rs` 行） | C 函数 | Rust |
|---|---|---|---|
| `resolve_abs_ex`(1395) | 153 | `resolve_abs`(1723) | 623 |
| `fd_to_host_path`(1732) | 648 | `fd_proc_path`(1758) | 677 |
| `resolution_proc_path`(1777) | 699 | `open_pinned_final`(1799) | 738 |
| `open_final_atomic`(1822) | 774 | `final_is_symlink_at`(1841) | 814 |
| `fd_is_memfd`(1849) | 833 | `host_path_to_guest`(1857) | 846 |
| `capture_exec_guest_path`(1899) | 897 | `fd_to_guest_path`(1976) | 972 |
| `proc_comp_is`(2003) | 1001 | `proc_parse_fd_digits`(2009) | 1010 |
| `proc_fd_target_to_guest`(2027) | 1024 | `proc_fd_guest_path_parse`(2074) | 1093 |
| `proc_lex_trim_dots`(2103) | `util::proc_lex_trim_dots`（M2，经 `zd_rs_proc_lex_trim_dots` 分发） | `proc_fd_readlink_view`(2134) | 1140 |
| `proc_fd_dir_path_comp_is_magic`(2164) | 1194 | `proc_fd_dir_comp_is_magic`(2179) | 1225 |
| `proc_virtual_link_target_at`(2193) | 1244 | `proc_virtual_readlink_try`(2273) | 1342 |
| `cwd_to_guest_base`(2307) | 1378 | `guest_abs_for_at`(2319) | 1401 |
| `resolve_at_ex_flags_xdev`(2346) | 1453 | `resolve_at_ex_flags`(2361) | 1493 |
| `resolve_at_ex`(2371) | 1520 | `resolve_at`(2380) | 1544 |
| `guest_base_for_dirfd`(2388) | 1566 | `guest_matches_bind`(2396) | 1582 |
| `guest_is_under_any_bind`(2405) | 1602 | `guest_mount_index`(2413) | 1612 |
| `guest_is_bind_root`(2421) | 1622 | `guest_path_from_resolution`(2429) | 1632 |
| `resolve_rooted_ex`(2450) | 1660 | `make_guest_abs`(2615) | 1917 |

等价性要点：resolve 区内 `policy_check_resolved` 调用走 Rust `policy_check_resolved_raw`（注入真实 `zgetpid/zgettid` 与 `is_internal_fd`，`fd_to_host_path` 为 Rust 实现）；`gate6` 经 `zd_c_gate6` 走引擎私有 raw syscall 门（不自行 `svc`，不进 libc）；`match_bind`/`ensure_rootfd`/`ensure_bindfd`/`zfd_alive`/`vseat_*`/`zdsv_user_write` 等引擎态 glue 留在 C 侧经 `zd_c_*` 调用；错误码、`zscpy` 返回 `-1` 透传、`-ENOENT/-ELOOP/-EXDEV/-ENXIO/-EACCES/-EBADF/-ENAMETOOLONG/-EAGAIN` 分支逐项对齐；`/proc/self/fd/<n>` 虚拟视图、magic-link 回译（`(deleted)`/`/memfd:`/fail-closed `-EACCES`）、bind 根 `..` 跨挂载、`RESOLVE_BENEATH/IN_ROOT` 钳制均按 C 原逻辑保留。

### 2.3 FFI 桥与构建方案（实际接入探针 `libzd_sv.so` 构建路径）

- **C oracle 构建**（`ZD_RESOLVE_IMPL=c`，不定义宏）：`zd_sv.c` 原样编译，无 Rust 参与，输出含标识串 `ZD_RESOLVE_IMPL=oracle-c` —— 用于基线与对照。
- **Rust 混合构建（被测，`ZD_RESOLVE_IMPL=rust` 默认）**：`cargo build --lib --no-default-features --features ffi --release --offline --locked --target aarch64-linux-android` 产出 no_std staticlib `libzd_sv.a`（8,538,892 B，SHA-256 `64a5bb4e…69e7`；无 crate 依赖、无 libc 符号依赖）→ NDK clang `-DZD_RESOLVE_RUST … zd_sv.c libzd_sv.a` 链接为 `arm64/libzd_sv.so`（1,265,792 B，SHA-256 `8f1b9dcc…b97`；`PT_LOAD p_align=0x4000`）。`x86_64/libzd_sv.so` 仍为 C oracle（设备为 arm64）。本次实测 4 个 `PT_LOAD` 全部 `0x4000` 对齐。
- **构建/运行可区分性**：构建命令带 `-DZD_RESOLVE_RUST` 与 `libzd_sv.a`；产物标识串 `ZD_RESOLVE_IMPL=rust-resolve-m3`（Rust 静态 `zd_rs_resolve_impl_id`）与 `ZD_RESOLVE_IMPL=oracle-c` 互斥；符号面 `zd_rs_*` 37 个（36 分发目标 + `zd_rs_resolve_abi_selfcheck`）与 `*_oracle_c` 36 个（oracle 保留编译）；`build-probe.sh` 在日志打印选择器、标识串、符号计数（probe-run2 日志：`ZD_RESOLVE_IMPL_SELECTOR=rust`、`ZD_RESOLVE_IMPL=rust-resolve-m3`、`ZD_RS_EXPORTED_SYMBOLS=38`（37 T + 1 R static）、`ZD_ORACLE_C_SYMBOLS=36`）、lib/APK 的 SHA-256；`run-probe.sh` 日志记录部署件 sha256。行为上：本报告全部三套件读数取自 **Rust 混合构建**（§3 证据哈希与 probe-run2 `arm64/libzd_sv.so` 一致 `8f1b9dcc…b97`）。
- **ABI 自检（C↔Rust 布局/常量 parity）**：`zd_rs_*` 每个入口先 `abi_ok()`：经 C `zd_c_abi_const(idx)` 逐项比对 44 项（`ZD_MAX_PATH/ZD_MAX_BINDS/ZD_MAX_LINKS/ZD_INTERNAL_FD_MIN/ZD_BIND_*/O_*/AT_*/__NR_*/errno/BindEnt 648B+fd@640/Stat 128B+st_mode@16/ZD_VSEAT_TTY_PATH 长度/S_IFMT/S_IFLNK`），任一项失配即 `-EIO` fail-closed；C 侧另有 `_Static_assert` 把 `zd_rs_bind_ent` 对齐 `struct bind_ent`、`zd_rs_stat` 对齐 arm64 `struct stat`。host 单测验证失配路径：`zd_rs_fd_to_host_path` 在宿主机桩下返回 `-EIO`。

### 2.4 安全边界

- `resolve.rs` 零 `unsafe`（`check-unsafe.py` 口径 0 处）；全部指针解引用/切片构造集中在 `sys.rs` 的 `cstr/cstr_opt/slice_mut/opt_mut` 四个带界辅助函数与 `zd_rs_*` 跳板，每处带 `// SAFETY:`；已登记 `ALLOWED_PREFIXES` 与 `docs/UNSAFE-AUDIT.md`。
- no_std：不依赖 libc/全局分配器；固定栈缓冲与 C 同尺寸；panic handler 直接 `zd_c_abort()`（`gate6(exit_group,127)`）。

## 3. M3 gate：Rust 路径读数（真机 AD3J023824001723）

### 3.1 三套件读数（C 基线 vs Rust 路径）

| 套件 | C 基线（b983ff3，`m3_c_baseline_app_result.txt`） | Rust 路径（`m3_rust_path_app_result.txt`，混合构建 `8f1b9dcc…`） | 判定 |
|---|---|---|---|
| `smoke-paths.sh` | `PATH_OK` **114**、`ZD_SV_PATHS_SMOKE_OK`、`SMOKE_PATHS_EXIT=0`（区块 119 行） | `PATH_OK` **114**、`ZD_SV_PATHS_SMOKE_OK`、`SMOKE_PATHS_EXIT=0`（区块 119 行，**逐行一致**） | 同读数 PASS |
| `smoke-pathfuzz.sh` | `PATHFUZZ_CASES=950`、`CORPUS=240`、`COV_CELLS=503`、`COV_NOVEL=142`、`ESCAPE_CHECKS=211`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`SMOKE_PATHFUZZ_EXIT=0`（18 行） | 同左（18 行，**逐行一致**） | 同读数 PASS |
| `smoke-policy.sh` | `POLICY_CHECKS=98`、`ZD_SV_POLICY_SMOKE_OK`、`SMOKE_POLICY_EXIT=0`（区块 104 行，含 M2b 43 项 GLUE） | 同左（104 行，**逐行一致**） | 同读数 PASS |

- 三套件区块比对由 `python3 tools/zd-sv/diff/m3-compare-readings.py <c_app_result> <rust_app_result>` 给出：三个区块 `IDENTICAL`，`PATH_OK/ PATHFUZZ_*/POLICY_OK/POLICY_CHECKS` 计数全部 `OK`（rc=0）。
- 同机直跑对照（不经 MainActivity，`run-as` + launcher 直跑三脚本）：C oracle 臂与 Rust 臂原始输出文件**逐字节一致**（`cmp` 无差异）：`m3_c_oracle_recheck_direct_*.out` ≡ `m3_rust_path_direct_*.out`（SHA-256：paths `17dedf18…f227`、pathfuzz `bf880dc7…b7bc`、policy `4a14c64d…db12`）。
- 全量 `run-probe.sh`（含 `am start`、探针全部固定硬门）：`PROBE_DONE=1`，`run-probe` 固定硬门标记全部在位（`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK`、`ZD_SV_PROC_FD_VIEW_OK`、`ZD_SV_PROC_FD_VARIANT_OK`、`ZD_SV_EXEC_SMOKE_OK`、`HOTPATH_ADV_OK/HOTPATH_ADV_FAILS=0`、`ZD_SV_REVIEW4/5/6_REGRESS_OK`、`ZD_VSEAT_*` 等）；与 C 基线全量 `app_result` 行 diff 仅剩 `APP_UID`（重装变 10312）/进程号/ASLR 地址/计时/并发 shell 顺序等噪声。唯一未满足的是脚本末尾 `ALL_EXIT_OK=1`：两臂同为 `ALL_EXIT_OK=0`，失败项相同（`ARGV_NODE_FAIL 24_paths_executable /opt/zd-node24/bin/node`、`VPATH_P03_SUITE_HOST_EXIT=1` 等），属已知 rootfs 环境差，**不是三套件失败**（按任务单口径记录，不掩盖）。

### 3.2 证据文件（`tools/zd-sv/diff/evidence/`）

| 文件 | SHA-256 | 说明 |
|---|---|---|
| `m3_c_baseline_app_result.txt`（既有，未改） | `38bf0e5dc6af0b8ce4cad8a0c71370ec83d53223587d3ad1584e78517bdeb1f0` | C 基线全量 app_result |
| `m3_rust_path_app_result.txt` | `0d97bd6c79aa99b087f59ed0ccfab362fa114f00b246588186c88e9c11e424eb` | Rust 路径全量 app_result（93,129 B） |
| `m3_rust_path_run_probe.txt` | `fceafb227b530426a21d31a412df18c4b5367311f30e8c395ba4a05f4ca707a6` | probe-run2 完整日志（含构建标识/符号/哈希/硬门标记/`缺少标记: ALL_EXIT_OK=1`） |
| `m3_rust_path_direct_{paths,pathfuzz,policy}.out` | 见上（`17dedf18…`/`bf880dc7…`/`4a14c64d…`） | Rust 臂直跑原始输出 |
| `m3_c_oracle_recheck_direct_{paths,pathfuzz,policy}.out` | 同上（逐字节相同） | 当前树 C oracle 臂直跑原始输出 |
| `m3_c_rust_direct_suite_diff.txt` | `73b43b9f70dfc5c8d5dd28cdea64339ba63833a4c9a411b261c9a0933e8d48e4` | 对照汇总（臂哈希、读数、缺陷复记） |

## 4. 测试/门禁读数（XML：`docs/ZD-VSEAT-RUSTIFY-PHASE3-TESTS-20261231.xml`）

- `cargo test --offline --locked`（`rust/zd_sv`，host）：**19 passed / 0 failed**（原 12 + 新增：`policy` raw 决策核/尾斜杠/pid 注入/内部 fd 1 项、`resolve` 纯函数/边界 6 项、`sys` ABI fail-closed 1 项；`tests=19 failures=0 errors=0 skipped=0`）。
- `cargo check --offline --locked --all-targets --target aarch64-linux-android`：PASS（lib + 2 bins 交叉检查）。
- `cargo build --lib --no-default-features --features ffi --release --offline --locked --target aarch64-linux-android`：PASS，`libzd_sv.a` 8,538,892 B / `64a5bb4e…69e7`。
- 真机行为门禁（三套件）：§3（Rust 路径 114/950/98 与 C 基线同读数；区块逐行一致；直跑逐字节一致）。
- 静态门禁：`check-security-gates.py` PASS；`check-unsafe.py` PASS（共 363 处，224 处带 SAFETY；允许模块 18 个）；`check-purity-and-deps.py` PASS；`jni_bridge_manifest.py --check` 88 项 PASS；`check-declarations.sh` `ZD_SV_DECLARATIONS_OK files=43`；`git diff --check` PASS。
- **门禁基线说明（如实记录）**：本单开始时 `check-unsafe.py` 在 HEAD `b983ff3` 上实际为**失败**——Phase 1 新增的 `rust/zd_sv_launch/src/main.rs`（2 处 `unsafe`：`execv`/`perror` 薄 FFI）未登记到 `ALLOWED_PREFIXES`（Phase 3 复工报告 §4 写 PASS 有误）。本单补登记该文件并在 `UNSAFE-AUDIT.md` 增行（行为未改），之后门禁通过。
- 本单开发期缺陷（未掩盖）：首次 Rust 路径全量运行（probe-run1，旧 lib）暴露 `resolve.rs` 把 `".."/"."` 传给 `openat` 时用了非 NUL 结尾字面量指针（`b"..".as_ptr()`/`b".".as_ptr()`），导致 `..` 分量 openat 读到越界名字（ENOENT；表现为 `cd /tmp; open("../...")` 失败、`/usr/bin/npm -> ../lib/...` 跟随失败、pathfuzz COV 503→487）。修正为 `b"..\0"`/`b".\0"` 后直跑三套件全同读数，再做 §3 的正式运行；probe-run1 结果不入库、不冒充。
- 未运行：`check_jni_signatures.py`（需 Gradle classes，本单未改 Kotlin/JNI 声明）；Gradle/Kotlin 单测（无 Kotlin 改动）。

## 5. 产物与未做边界

- **产物未变**：`native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`、`terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so`、`terminal-core/src/vseatqa/jniLibs/arm64-v8a/{libzd_jni.so,libzd_sv.so,libzd_sv_launch.so}` 全部未动；`PROVENANCE.md`、`ProotBinaries.kt`、`THIRD-PARTY-LICENSES.md` 未改（`zd_sv.c` 改动不影响 `libzd_jni.so` 源码指纹；QA `libzd_sv.so` 按任务单边界不替换）。本轮 `libzd_sv.so`（C+Rust 混合）仅作为探针/被测中间构建存在于本地 `.tmp-build`（已清理），不入库。
- **未做**：M4（exec/ELF loader）、M5（分发表/信号/filter/init 收口、QA `libzd_sv.so` 替换）、M6（生产注入链/`ENGINE_LEGACY` 切换）、整套 syscall 分发表与 vseat guest 迁移；未重打 APK；未跑/改 E4；未动 `0124a9f`；未改版本号/生产默认。虚径/虚席整体 Rust 化未完成、不可替换 C 版（C 引擎仍是唯一完整运行引擎；混合构建仅用于 M3 行为门禁）。

## 6. 清理回执（2026-12-31 测后）

- `adb uninstall com.example.zdsvprobe`（移除探针包与 App 数据，含 `files/rootfs`、`files/libzd_sv.so`、`files/zd_*.sh`）。
- 删除设备作者测试文件：`/data/local/tmp/rootfs.tar`、`/data/local/tmp/zd_sv_test.so`（run-probe 自身已清 stage 目录）。
- `/sdcard/Download/证道/rootfs/` 原资产未改；生产包 `com.example.zhengdao.term`（0.2.7）与用户数据未触碰；本机 `.tmp-build/`（rootfs.tar.zst/tar、probe-out、probe-run1/2、so、脚本）已清理。

## 7. 后续（M4 入口）

- 按 `docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md` §2/§6：下一族 `zd_sv::exec` + ELF loader；沿用本轮桥模式（`zd_rs_*` 分发 + `sys.rs` 唯一 unsafe 边界 + `ZD_RESOLVE_RUST` 式宏改名保留 oracle + `ZD_RESOLVE_IMPL` 构建选择器）；M4 gate 需在 Rust 路径复现 `EXEC_OK 44` 项 + 畸形 ELF 19 项同读数及 exec/信号回归标记。
