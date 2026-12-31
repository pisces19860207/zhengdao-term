DONE

# 证道终端虚径/虚席 Rust 化第四阶段（M4：exec/ELF + vfork + userptr 依赖迁移与行为门禁）交付报告（2026-12-31/2027-01-01）

> **本单状态：DONE（仅指 M4 gate 已满足）。** `zd_sv::exec`（C `zd_sv.c` exec/ELF 区：`open_guest_file_follow` … `emulate_vfork_clone`，含 vfork/clone 兼容）与 exec 必需的 `zd_sv::userptr`（`zdsv_user_read/write/strcpy/copy_user_vec` + `pread_exact`）已逐函数迁移到 Rust，并经最小 FFI 桥接入探针使用的 `libzd_sv.so`（`ZD_RESOLVE_RUST` + `ZD_EXEC_RUST` 双开混合构建）。真机（AD3J023824001723，rootfs 13.8）**Rust 路径**全量 `run-probe.sh` 取得：`EXEC_OK` **44** 项、畸形 ELF **19** 项、exec/信号回归标记全部复现（`ZD_SV_EXEC_SMOKE_OK` / `SMOKE_EXEC_EXIT=0` / `ZD_SV_SIG_REGRESS_OK` / `ZD_SV_USERPTR_REGRESS_OK` / `ZD_SV_REVIEW4/5/6_REGRESS_OK` / `EXEC_AT_RANDOM_FRESH_OK` / `EXEC_MODE_CHECK_OK` / `ZD_SV_CLOEXEC_RAW_OK`），且 M3 回归三套件 **PATH_OK 114 / PATHFUZZ 950（503,142,211）/ POLICY 98** 逐行同读数。**C oracle 臂（`ZD_RESOLVE_IMPL=c ZD_EXEC_IMPL=c`）同机同读数**（§4）。
>
> **边界**：M4 完成只是阶段 gate——缺失的仍包括虚席 guest 桥（`zd_sv.c` 原 2713-4309，留 M4.5/M5a）、整套 syscall 分发表/signal/filter/init/state/stats/fastpath/identity/unixsock（M5）、M5 的 QA `libzd_sv.so` 替换、M6 生产注入链与 `ENGINE_LEGACY` 切换；整体虚径/虚席 Rust 化**未完成**，C `libzd_sv.so` 仍是唯一正式引擎，生产仍 proot+内核 PTY、NO-GO。未改 versionCode/versionName、`libzd_proot.so`/PINNED、`terminal-core/src/vseatqa/jniLibs/libzd_sv.so`、旧候选 E4 结论、`0124a9f`；未跑/改 E4；未重打最终 APK；未 push/merge/tag。

## 0. 提交链

- 分支 `feat/zd-vseat-rustify-phase4-20261231`（工作树 `wt-zd-vseat-rustify-phase4`），基线 `2175ec94aae749b3628c0cc17a5f2c9174ce76da`（M3 收口 HEAD；phase1 `cfcaa69`、phase2 `ac961d6`、蓝总管清单 `570c579` 等旧提交只读保留）。
- 实现与证据提交：见 `git log` 本分支 HEAD（提交信息含 M4 摘要）；工作树 clean。

## 1. 环境与探针

- 设备 AD3J023824001723（arm64-v8a / PAGE_SIZE=4096 / App 域）；rootfs 资产沿用 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`（201,999,860 B，SHA-256 `da37be1d…41db`，本机复核同 SHA），未重下/未重建；探针环境按 M3 流程重建（pull → python `zstandard` 解压 808,120,320 B tar → push `/data/local/tmp/rootfs.tar` → `run-as com.example.zdsvprobe tar -xf … -C files/rootfs`），`build-probe.sh` 重建安装。
- `build-probe.sh` 选择器扩展：`ZD_RESOLVE_IMPL`（M3 已有）与 **`ZD_EXEC_IMPL`**（M4 新增）各接受 `rust|c`，默认均 `rust`；只要任一为 `rust` 即构建 no_std `libzd_sv.a` 并以对应 `-DZD_RESOLVE_RUST` / `-DZD_EXEC_RUST` 链接 arm64 `libzd_sv.so`；两臂可独立编译运行，混合臂亦可交叉（`rust/c`、`c/rust`）；x86_64 始终 C oracle。日志打印选择器、标识串（`ZD_RESOLVE_IMPL=…` / `ZD_EXEC_IMPL=…`）、`ZD_RS_EXPORTED_SYMBOLS` / `ZD_ORACLE_C_SYMBOLS` 与 lib/APK 的 SHA-256。

## 2. 实现：函数映射、依赖归属与 FFI 桥

### 2.1 新增/改动文件

| 文件 | 说明 |
|---|---|
| `rust/zd_sv/src/exec.rs`（2662 行，**零 unsafe**） | C exec/ELF/vfork 区（打补丁前树行 4899-6550，基线原 4562-6183）逐函数迁移：ELF 解析/映射、self-maps 基线快照/回收、exec 锁与线程清理、CLOEXEC/信号复位/shebang/AT_RANDOM/权限检查/`do_execve_fd`/exec 栈与 auxv/trampoline 切换/vfork 模拟 + 纯函数 host 单测 |
| `rust/zd_sv/src/userptr.rs`（213 行，**零 unsafe**） | M4 依赖 `zd_sv::userptr`（基线 2654-2712、4500-4547）：`user_read`/`user_write`（`process_vm_readv/writev`）、`user_strcpy`（页粒度）、`copy_user_vec`（ENAMETOOLONG→E2BIG 归一）、`pread_exact` |
| `rust/zd_sv/src/exec_abi.rs`（337 行） | 162 项 C↔Rust 共享常量/布局镜像（zzz 由 NDK clang 对同一 C 表达式编译提取；含 errno/`O_*`/`AT_*`/`__NR_*`/ELF 常量/auxv/信号/struct 尺寸与偏移） |
| `rust/zd_sv/src/abi.rs` | 新增 exec 共享布局镜像：`ExecRegion`(16B)、`GuestSigaction`(32B)、`Ksigaction`(32B)、`StackT`(24B, ss_flags@8)、`Siginfo`(128B, si_pid@16)、`Timespec`(16B)，均带编译期 `const assert` |
| `rust/zd_sv/src/sys.rs` | 唯一 unsafe 边界扩展（71→173 处，逐处 `// SAFETY:`）：exec 区引擎态指针句柄（`ExecCellI32/U64/Usize`、`ExecRegionArr`、`ExecPtrArr`、`SigactArr`、`ExecArena`、`CStrPtr`、`PtrList`/`PtrMutList`）、任意地址写/零填充/volatile 共享页/寄存器/`current_thread_pointer`（mrs tpidr_el0）、`uc_set_sp/pc`、`zd_c_exec_*` glue 声明、162 项 `exec_abi_ok()` 自检、16 个 `zd_rs_*` exec 导出跳板、宿主链接桩 |
| `tools/zd-sv/zd_exec_bridge.h`（213 行） | exec 桥共享契约头：`ZD_RS_EABI_*` 枚举（162 项）+ `zd_rs_*` 原型 |
| `tools/zd-sv/zd_sv.c` | ① include 桥头；② 两组 `#ifdef ZD_EXEC_RUST` 宏改名：userptr 组（`zdsv_user_read/write` 在 vseat 桥之前）与 exec 组（`zdsv_user_strcpy` … `emulate_vfork_clone`，48 个名字），**原区文本零改动**，两组各自在组尾 `#undef` 并定义同名分发函数（13 个外部调用入口：`zdsv_user_strcpy/copy_user_vec/open_guest_file_follow/zgettid/snapshot_base_maps/exec_lock_acquire/release/reset/zd_notify_exec_parent/do_execve_fd/zd_exec_success/zd_exec_success_trampoline/emulate_vfork_clone`）；③ glue 段改为 `#if defined(ZD_RESOLVE_RUST) || defined(ZD_EXEC_RUST)` 共享段 + resolve 专属（原样）+ `#ifdef ZD_EXEC_RUST` exec 专属（`zd_c_exec_abi_const` 162 项 switch、exec 全局态指针 40+ 个、地址取址 4 个、aux 值 getter 9 个、`zd_c_uc_set_sp/pc`、vseat 前后钩子、`zd_exec_oracle_anchor[]` used 表钉住 48 个 `_oracle_c`、`_Static_assert` 锁 6 个共享 struct 布局）；④ `zd_c_zgetpid/zd_c_zgettid` 改为直接 `gate6`（避免 `zgettid` 分发后递归）；⑤ 构建标识串：C oracle 为 `ZD_EXEC_IMPL=oracle-c`，Rust 为 Rust 静态 `zd_rs_exec_impl_id` `ZD_EXEC_IMPL=rust-exec-m4`（与 `ZD_RESOLVE_IMPL` 同规则互斥） |
| `tools/zd-sv/zd_resolve_bridge.h` | 仅把共享布局/枚举移出 `#ifdef ZD_RESOLVE_RUST`（使只有 `ZD_EXEC_RUST` 时 resolve glue 仍可编译），原型区仍受宏保护；44 项 ABI parity 不变 |
| `rust/zd_sv/src/lib.rs` / `Cargo.toml` | 增加 `exec`、`exec_abi`、`userptr` 模块；crate 仍 `rlib+staticlib`、features `std`/`ffi`、no_std、无第三方依赖 |
| `tools/zd-sv/probe/build-probe.sh` | 新增 `ZD_EXEC_IMPL` 选择器与组合链接/标识输出（见 §1） |
| `tools/check-unsafe.py` / `docs/UNSAFE-AUDIT.md` | `sys.rs` 行更新（173 处）并登记 M4 边界说明；`exec.rs`/`userptr.rs`/`exec_abi.rs` 零 unsafe（未登记、门禁确认 0 处） |

### 2.2 函数映射（C oracle → Rust）

| C 函数（phase4 打补丁前树行 / 基线原归属） | Rust（`exec.rs` / `userptr.rs` 行） |
|---|---|
| `zdsv_user_read`(3088 / 2654-2712) | `userptr::user_read` 28 |
| `zdsv_user_write`(3100 / 2654-2712) | `userptr::user_write` 64 |
| `zdsv_user_strcpy`(4899 / 4500-4547) | `userptr::user_strcpy` 97 |
| `zdsv_copy_user_vec`(4921 / 4500-4547) | `userptr::copy_user_vec` 131 |
| `pread_exact`(4947) | `userptr::pread_exact` 177 |
| `open_guest_file_follow`(4961) | `exec::open_guest_file_follow` 169 |
| `parse_elf_fd`(4981) | `exec::parse_elf_fd` 275 |
| `map_parsed_elf`(5088) | `exec::map_parsed_elf` 486 |
| `unmap_exec_regions`(5178) | `exec::unmap_exec_regions` 638 |
| `hex_val`(5189) | `exec::hex_val` 657 |
| `maps_line_guest_target`(5207) | `exec::maps_line_guest_target` 684 |
| `find_first_guest_mapping`(5241) | `exec::find_first_guest_mapping` 740 |
| `unmap_guest_file_mappings`(5273) | `exec::unmap_guest_file_mappings` 805 |
| `scan_self_maps`(5284，回调改闭包) | `exec::scan_self_maps` 817 |
| `maps_line_range`(5316) | `exec::maps_line_range` 872 |
| `base_snap_cb` / `guest_map_find_cb` / `find_addr_cb` | 合并为 `snapshot_base_maps` 907 / `reclaim_guest_anon_mappings` 1033 / `find_mapping_containing` 972 内的闭包 |
| `snapshot_base_maps`(5358) | `exec::snapshot_base_maps` 907 |
| `range_overlaps_list`(5382) | `exec::range_overlaps_list` 955 |
| `find_mapping_containing`(5421) | `exec::find_mapping_containing` 972 |
| `current_thread_pointer`(5435) | `sys::current_thread_pointer`（asm mrs tpidr_el0）+ `exec.rs` 调用 |
| `map_path_has_prefix`(5450) / `guest_map_reclaimable_path`(5457) | `exec::map_path_has_prefix` 996 / `guest_map_reclaimable_path` 1006 |
| `reclaim_guest_anon_mappings`(5498) | `exec::reclaim_guest_anon_mappings` 1033 |
| `zgettid`(5525) | `exec::zgettid` 156 |
| `exec_lock_acquire`(5530) / `_release`(5570) / `_reset_after_exec`(5577) | `exec::exec_lock_acquire` 1301 / `exec_lock_release` 1341 / `exec_lock_reset_after_exec` 1349（`sys::ExecCellI32` 原子访问 C `g_exec_lock_owner`/`g_exec_kill_owner`） |
| `parse_tid_name`(5583) / `task_is_zombie`(5597) / `scan_task_tids`(5631) / `terminate_other_threads`(5673) | `exec.rs` 1090 / 1114 / 1194 / 1250 |
| `has_prefix`(5715) / `push_bytes`(5725) / `read_shebang`(5732) | `exec.rs` 120 / 124 / 1359 |
| `zd_notify_exec_parent`(5759) | `exec::notify_exec_parent` 1414 |
| `zd_close_cloexec_fds`(5772) | `exec::close_cloexec_fds` 1429 |
| `zd_force_sigsys_unblocked`(5842) / `zd_reset_guest_signals`(5856) | `exec.rs` 1516 / 1543 |
| `zd_mix64`(5896) / `refresh_exec_random`(5908) | `exec.rs` 1609 / 1617 |
| `exec_mode_bits_ok`(5972) / `check_exec_permission_fd`(5981) | `exec.rs` 1736 / 1752 |
| `do_execve_fd`(6002-6410) | `exec::do_execve_fd` 1804-2433 |
| `do_execve_path_depth`(6412) | `exec::do_execve_path_depth` 2435 |
| `zd_exec_success`(6423) / `zd_exec_success_trampoline`(6442) / `set_saved_sp`(6468) | `exec.rs` 2459 / 2466 / 2483 |
| `emulate_vfork_clone`(6481-6548) | `exec::emulate_vfork_clone` 2488 |

等价性要点：`ELF64` 头/`Phdr`/`PT_INTERP` 串解析改为显式小端字段解码（偏移由 162 项 ABI 自检覆盖）；`map_parsed_elf` 的 `mmap/mprotect` 保护页隔离与逐页 W^X、失败 munmap 顺序与 C 一致；maps 解析/回调语义一致（`guest_map_find_cb`/`base_snap_cb`/`find_addr_cb` 以闭包等价实现）；`do_execve_fd` 中 `argv/envp` 仍落在 C 静态 `g_exec_*` 缓冲（`ExecArena`/`ExecPtrArr` 句柄），auxv 表项顺序/栈构造/对齐/`total_words` 奇偶补偿逐行对齐；`vfork` 通知页 volatile 读写与 futex 等待/waitid/wait4 语义、`kill_owner` 原子字（tgid<<32|tid）与 C SIGSYS handler 共享同一内存；`exec_success*` 仍经 C `ucontext_t`（`uc_set_sp/pc` glue 写 arm64 `uc_mcontext.sp/pc`）、寄存器清零/`r[19..21]` 与 trampoline 地址一致。

### 2.3 M4 依赖归属登记

- **迁入 Rust（exec 必需依赖）**：`zd_sv::userptr`（`user_read`/`user_write`/`user_strcpy`/`copy_user_vec`，原 2654-2712、4500-4547）——exec 处理路径与 guest argv/envp 拷贝依赖；`pread_exact` 属 exec 区随 exec 迁移。`zgetpid/zgettid` 在 Rust 内直接走 `gate6`；resolve 独立（M3）。
- **未迁（非 exec 依赖，留 M5/M4.5）**：`zd_sv::identity`（4310-4499）仅由 dispatch 的 fake-root syscall 分支调用，exec 路径不依赖；`zd_sv::unixsock`（6185-6464）仅服务于 AF_UNIX 翻译/linkat 兜底，exec 不依赖；虚席 guest 桥（2713-4309）按任务单**不迁**（留 M4.5/M5a），`do_execve_fd` 内的 `vseat_seat_pre_exec`/`vseat_seat_remap_after_exec` 仍为 C 实现，经 `zd_c_vseat_seat_pre_exec`/`zd_c_vseat_seat_remap_after_exec` glue 由 Rust 调用。
- **exec 主路径确为 Rust**：`run-probe` Rust 臂中 `execve/execveat` 的路径解析→ELF 解析/映射→线程清理→栈/auxv→cloexec/信号复位→trampoline 全部经 `zd_rs_*`（`do_execve_fd` 等）执行；C 侧仅保留 handler（M5 dispatch）与 oracle 副本。

## 3. 构建标识、符号与体积（两臂，同源同机）

| 项 | Rust 混合臂（被测，默认） | C oracle 臂（`ZD_RESOLVE_IMPL=c ZD_EXEC_IMPL=c`） |
|---|---|---|
| 链接 | `-DZD_RESOLVE_RUST -DZD_EXEC_RUST` + `libzd_sv.a`（no_std staticlib） | 无宏、无 Rust |
| arm64 `libzd_sv.so` | **1,336,656 B**，SHA-256 `f813fdee3308b20615d3a5b9f1a74bd9e41b792b728cb206e74ab4369d9e51de` | 133,560 B，`928d0a192ea99087b611b456d5225ca0e4812f86a69dd93940b4a1ff74d70586` |
| 标识串 | `ZD_RESOLVE_IMPL=rust-resolve-m3` + `ZD_EXEC_IMPL=rust-exec-m4` | `ZD_RESOLVE_IMPL=oracle-c` + `ZD_EXEC_IMPL=oracle-c` |
| 符号 | `T zd_rs_*` 53（M3 37 + M4 16）+ `R zd_rs_*` 2（impl_id 静态串）；`*_oracle_c` 84（M3 36 + M4 48） | 0 / 0 |
| `PT_LOAD` 对齐 | 4×`0x4000`（16 KB） | 4×`0x4000` |
| 依赖 | `NEEDED libdl.so, libc.so`；未定义符号均为 bionic libc 既有符号（+Rust `memcmp/memmove/strlen`） | 同左（C 原有） |
| 探针 APK | 975,711 B，`07146c36d37bb22d7794c4f99238a70f53f4714ed660130d1111f0541adeff5d` | 独立构建（SHA 见 run-probe 日志） |

体积跟踪（M3→M4，供后续 APK/首启/内存评估）：Rust 混合 `libzd_sv.so` 1,265,792 B → **1,336,656 B（+70,864 B，约 +5.6%）**；当前树完整 C oracle 133,560 B（基线旧载 133,312 B）；Rust staticlib `libzd_sv.a` 8,716,526 B（归档字节含元数据，链接产物可复现已核：重编后 `libzd_sv.so` 仍 `f813fdee…`）。**正式 `jniLibs` 仍为 C 未变**；未重打 APK，压缩后增量未测。

## 4. M4 gate 读数（真机 AD3J023824001723，全量 `run-probe.sh`）

| gate 项 | Rust 路径（`m4_rust_path_app_result.txt`，lib `f813fdee…`） | C oracle 臂（`m4_c_oracle_app_result.txt`，lib `928d0a19…`） | 判定 |
|---|---|---|---|
| `EXEC_OK` | **44** | 44 | 同读数 PASS |
| 畸形 ELF（`EXEC_OK malformed_*`） | **19** | 19 | 同读数 PASS |
| review4/5/6 `PASS` 行 | 41 | 41 | 同读数 |
| `ZD_SV_EXEC_SMOKE_OK` / `SMOKE_EXEC_EXIT=0` | 在位 / 0 | 在位 / 0 | PASS |
| `EXEC_TESTS_FAIL` / `EXEC_REGRESS_START` | 0 / 在位 | 0 / 在位 | PASS |
| exec/信号回归标记 | `EXEC_AT_RANDOM_FRESH_OK`、`EXEC_MODE_CHECK_OK`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`ZD_SV_CLOEXEC_RAW_OK`、`SET_ROBUST_LIST_ABI_OK`、`EVAT_*/EVEC_*`、`MODE_*`、`BASH_CHAIN_MAPS_STABLE=1`、`EXEC_MT_AFTER=1` 全部在位 | 同左 | 复现 PASS |
| 回归 `smoke-paths.sh` | `PATH_OK` **114**、区块与 M3 C 基线逐行一致 | 114 | 不回归 |
| 回归 `smoke-pathfuzz.sh` | `PATHFUZZ_CASES=950`、`COV_CELLS=503`、`NOVEL=142`、`ESCAPE=211`、区块逐行一致 | 950(503,142,211) | 不回归 |
| 回归 `smoke-policy.sh` | `POLICY_CHECKS=98`、区块 104 行逐行一致（含 43 GLUE） | 98 | 不回归 |
| `PROBE_DONE` / 固定硬门标记 | 1 / 全部在位 | 1 / 全部在位 | — |
| `ALL_EXIT_OK` | **0**（run-probe 末尾缺 `ALL_EXIT_OK=1`） | **0**（同） | 两臂相同的既有环境项：`ARGV_NODE_FAIL 24_paths_executable /opt/zd-node24/bin/node`（rootfs 未装 node24）与 `VPATH_P03_SUITE_HOST_EXIT=1`；**不是 M4/三套件失败**（与 M3 基线一致，如实记录） |

- 两臂 `app_result` 全量 diff：仅 `APP_UID`（重装变 10313）/进程号/ASLR 地址/计时/并发 shell 顺序、`EXEC_CHAIN` maps 计数与 `vmsize`（混合 .so 映射略大）等环境噪声；`SMOKE_EXEC` 块除 `EXEC_CHAIN` 数值行外逐行一致；与 M3 C 基线 `m3_c_baseline_app_result.txt` 的对比中，除上述噪声外无非噪声差异（仅 vseat 交互转录 2 行 `stty -a`/`sleep 30` 顺序噪声）。
- 证据（`tools/zd-sv/diff/evidence/`）：`m4_rust_path_app_result.txt`（SHA-256 `d802ae7355a97a278465cb7509850fba01b3bf480074e4cbb2810fc2845f14b4`）、`m4_c_oracle_app_result.txt`（`1415d579…56b8`）、`m4_rust_path_run_probe.txt`（`d7aa89fa…c372`，含构建标识/符号/哈希/硬门）、`m4_c_oracle_run_probe.txt`（`07255fdd…d009`）、`m4_c_rust_suite_diff.txt`（对照汇总）、`README.txt` 增 M4 段。
- 备注：本轮首跑即全读数一致，未出现需修复的实现缺陷；开发期一次「run-as 直跑无输出」系探索脚本自身 shell 引号问题，非库缺陷（MainActivity 路径正常）。

## 5. 测试/门禁读数（XML：`docs/ZD-VSEAT-RUSTIFY-PHASE4-TESTS-20261231.xml`）

- `cargo test --offline --locked`（`rust/zd_sv`，host）：**25 passed / 0 failed**（M3 遗留 19 + M4 新增 6：`exec` 纯函数 4 项（`hex_val`/对齐、`parse_tid_name`/`has_prefix`、`maps_line_range`、`append_dec`/`mix64`）、`userptr` 零长/NULL fail-closed 1 项、`sys` exec ABI fail-closed 1 项；原有 M2/M3 测试保留）。
- `cargo check --offline --locked --all-targets --target aarch64-linux-android`：PASS；`cargo build --lib --no-default-features --features ffi --release --offline --locked --target aarch64-linux-android`：PASS（`libzd_sv.a` 8,716,526 B）。
- 真机：两臂全量 `run-probe.sh`（§4；Rust 臂 + C oracle 臂）+ 构建/符号/标识核验。
- 静态门禁：`check-security-gates.py` PASS；`check-unsafe.py` PASS（共 466 处；327 处带 SAFETY；`sys.rs` 173 处，其余在已审查基线内）；`check-purity-and-deps.py` PASS；`jni_bridge_manifest.py --check` 88 项 PASS；`check-declarations.sh` `ZD_SV_DECLARATIONS_OK files=44`；`git diff --check` PASS。
- 未运行：`check_jni_signatures.py`（需 Gradle classes，本单未改 JNI 声明）；Kotlin/Gradle 单测（无 Kotlin 改动）。
- 产物未变：`native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`、`terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so`、`terminal-core/src/vseatqa/jniLibs/*`、`PROVENANCE.md`、`ProotBinaries.kt`、`THIRD-PARTY-LICENSES.md` 均未改（`zd_sv.c` 改动不影响 `libzd_jni.so` 源码指纹；QA `libzd_sv.so` 按边界不替换）；混合/ oracle 两臂 `libzd_sv.so` 仅存在于本地探针构建（测后清理，不入库）。

## 6. 清理回执（测后）

- `adb uninstall com.example.zdsvprobe`（移除探针包与 App 数据，含 `files/rootfs`、`files/libzd_sv.so`、`files/zd_*.sh` 等）。
- 删除设备作者测试文件：`/data/local/tmp/rootfs.tar`、`/data/local/tmp/zdst`、`/data/local/tmp/zd_sv_test.so` 等。
- `/sdcard/Download/证道/rootfs/` 原资产未改；生产包 `com.example.zhengdao.term`（0.2.7）与用户数据未触碰；本机 `.tmp-build/`（rootfs.tar.zst/tar、probe-out、probe-run-*、生成脚本/探针）已清理。

## 7. 未做边界与后续

- 未做：M4.5/M5a 虚席 guest 桥（`zd_sv::vseat`，原 2713-4309）；M5（dispatch 79/78 项分发表、signal、filter、init、state/tramp/stats/fastpath/identity/unixsock 收口；Rust `libzd_sv.so` 替换 QA 产物）；M6（生产注入链定型、C 从 APK 构建移除、`ENGINE_LEGACY` 切换需用户明确批准）；未重打最终 APK、未跑/改 E4。
- 边界重申：M4 DONE 只代表本阶段 gate；整体虚径/虚席 Rust 化未完成，C `libzd_sv.so` 仍是唯一正式引擎，生产仍 proot+内核 PTY、NO-GO。
- 后续入口：按设计 §6 M5（及 M4.5/M5a）推进；沿用本单桥模式（`ZD_*_RUST` 选择器 + 宏改名保留 `_oracle_c` + glue 状态访问 + 运行时常量/布局 ABI 自检）。
