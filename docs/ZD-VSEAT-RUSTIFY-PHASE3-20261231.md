PARTIAL

# 证道终端虚径/虚席 Rust 化第三阶段（M3：resolve 与行为门禁）交付报告（2026-12-31，复工版）

> **本单状态：PARTIAL。** 复工后**环境已解阻并实测**（§1）：探针从本分支（b0fcbee）重建安装、guest Debian rootfs 部署到设备、C 基线三套件真实跑通。**但 M3 gate 未满足**：`zd_sv::resolve`（zd_sv.c:1395-2653，35 函数 / ~1,260 行）的 Rust 迁移本次**未实施**，三项门禁在 **Rust 路径**上的读数仍为 NOT_RUN（§2）——原因是移植工程本身未完成，**不是**环境。按已批口径（M2b 43 项并入 M3；任一 NOT_RUN/差异 = M3 不通过），M3 不通过。整体 Rust 化未完成；C 版 `zd_sv` 仍是唯一可运行引擎；生产仍 `ENGINE_LEGACY`=proot+内核 PTY、NO-GO。
>
> 分支 `feat/zd-vseat-rustify-phase3-20261231`（工作树 `wt-zd-vseat-rustify-phase3`，基线 `ac961d6`，前序提交 `b0fcbee` 保留不改写）；未 push/merge/tag；旧树/E4/`0124a9f`/生产默认/版本/PINNED/`libzd_sv` 未动；本次无 Rust/`.so` 代码改动（仅 docs/evidence）。

## 0. 已批 M2 gate 拆分落实（前序提交 b0fcbee，已完成，保留）

- 设计 `docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md` §6：M2 行标注已按用户批准修订（M2a 完成/通过；M2b 43 项 GLUE 并入 M3 附加验收），原 gate 原文保留为历史；M3 行 gate 追加 `smoke-policy.sh` 98 项在 Rust 路径全量行为同读数；新增 §6 修订记录。
- `docs/ZD-VSEAT-RUSTIFY-PHASE2-M2GATE-AMENDMENT-20261231.md`：状态改「已获用户批准并生效（2026-12-31）」，含可追溯批准记录。
- `docs/ZD-VSEAT-RUSTIFY-PHASE2-20261231.md`：状态更新为「M2a 经批准通过；M2b 43 项并入 M3；整体未完成」，原证据未改写（`tools/zd-sv/diff/evidence/`：175 差分 `cba5d918…f0c4`、54/11 输出等）。

## 1. 环境解阻实证（复工，2026-12-31 晚；推翻 b0fcbee 报告 §2 的"环境不成立"结论）

| 步骤 | 实测 | 证据 |
|---|---|---|
| rootfs 资产 | 设备 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 201,999,860 B，`adb shell sha256sum` = `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（与单方给定一致）；拉回本机复核同 SHA | `adb pull` 5.8s / 33.5MB/s |
| rootfs 部署 | 本机 python `zstandard` 解压为 808,120,320 B tar → push `/data/local/tmp/rootfs.tar` → `run-as com.example.zdsvprobe sh -c 'tar -xf … -C files/rootfs'`；解压 800M（`bin/bash` 1,412,096 B、`usr/bin/python3.13` 6,673,712 B 在位）。tar 报少量错误：`/dev/*` 设备节点无法在 App 目录创建（引擎本就 bind 宿主 `/dev`，探针制造 /dev/shm）、perl 硬链 Permission denied（不影响三套件） | 设备 `du -sh files/rootfs`=800M |
| 探针重建 | `ANDROID_NDK_HOME=… JAVA_HOME=… bash tools/zd-sv/probe/build-probe.sh`（b0fcbee 树）exit=0：`zdsv-probe.apk` SHA-256 `6d831ac4…dc4d6`，`libzd_sv.so` arm64/x86_64、全部 smoke 测试二进制、`zd_vseat_host`/`zd_vpath_host` 构建成功；`adb install -r` Success | `.tmp-build/build-probe.log` |
| C 基线运行 | `bash tools/zd-sv/probe/run-probe.sh`（内部 build-probe + install + 部署 smoke 脚本 + `am start MainActivity` + 轮询 `app_result.txt`）：`PROBE_DONE=1`、`ALL_EXIT_OK=0`（exit=1）。三套件读数见 §1.1 全绿；整体 exit=1 来自本 rootfs/环境与历史 canonical 环境的差异（无关项，如实记录）：`ARGV_NODE_FAIL 24_paths_executable /opt/zd-node24/bin/node`（本 rootfs 未装 node24）、`VPATH_P03_SUITE_HOST_EXIT=1` | `tools/zd-sv/diff/evidence/m3_c_baseline_app_result.txt`（93,196 B，SHA-256 `38bf0e5dc6af0b8ce4cad8a0c71370ec83d53223587d3ad1584e78517bdeb1f0`） |

### 1.1 C 基线三套件读数（M3 gate 对照基准，真机 AD3J023824001723，2026-12-31 实测）

| 套件 | 读数 | 判定 |
|---|---|---|
| `smoke-paths.sh` | `PATH_OK` **114** 条（唯一 114；文档旧载 113，按实测写清）、`ZD_SV_PATHS_SMOKE_OK`、`SMOKE_PATHS_EXIT=0` | PASS（C 基线） |
| `smoke-pathfuzz.sh` | `PATHFUZZ_CASES=950`、`PATHFUZZ_CORPUS=240`、`PATHFUZZ_COV_CELLS=503`、`PATHFUZZ_COV_NOVEL=142`、`PATHFUZZ_ESCAPE_CHECKS=211`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`SMOKE_PATHFUZZ_EXIT=0` | PASS（C 基线） |
| `smoke-policy.sh` | `POLICY_CHECKS=98`、`ZD_SV_POLICY_SMOKE_OK`、`SMOKE_POLICY_EXIT=0` | PASS（C 基线） |

（另：`ZD_SV_PROC_FD_VIEW_OK`、`ZD_SV_PROC_FD_VARIANT_OK`、`ZD_SV_REVIEW4/5/6_REGRESS_OK` 等标记同在 app_result 中。）

## 2. M3 gate：Rust 路径读数全部 NOT_RUN（原因 = 迁移未完成，非环境）

| gate 项 | Rust 路径读数 | 说明 |
|---|---|---|
| `smoke-pathfuzz.sh` 950 | **NOT_RUN** | 需 `zd_sv::resolve` Rust 实现接入引擎（§3） |
| `PATH_OK` 114（旧称 113） | **NOT_RUN** | 同上 |
| `smoke-policy.sh` 98（含 M2b 43 项） | **NOT_RUN** | 同上（43 项 GLUE 依赖 resolve 的 proc fd 虚拟视图/变体解析） |

**未做事实（直接）**：本单未写任何 `rust/zd_sv::resolve` 代码、未改 `zd_sv.c` 桥接、未构建 Rust 参与的 `libzd_sv.so`。原因：resolve 区 35 函数 / ~1,260 行 C 含逐组件 fd-walk、bind 跨 mount、symlink/magic-link/proc 虚拟视图、openat2 BENEATH/IN_ROOT，与 C 全局态（`g_binds`/`g_rootfd`/`g_root_host`/`g_guest_cwd`/`g_stats`…）及 `gate6` syscall 门深度耦合；本次窗口内未能完成移植、FFI 桥接与行为调平。**不用 C 引擎结果或静态映射/单测冒充 Rust 行为读数**。环境阻塞已消除（§1），剩余为纯工程工作量。

## 3. `zd_sv::resolve` 迁移范围与桥接方案（未实施，复工即用）

**函数清单（基线 `zd_sv.c` 1395–2653，未改）**：
- 核心解析：`resolve_abs_ex`(1395-1721, ~330 行)、`resolve_abs`(1723)、`resolve_at_ex_flags_xdev`(2346)、`resolve_at_ex_flags`(2361)、`resolve_at_ex`(2371)、`resolve_at`(2380)、`resolve_rooted_ex`(2450-2614, BENEATH/IN_ROOT)、`guest_path_from_resolution`(2429)
- 最终组件 pin/原子打开：`open_pinned_final`(1799)、`open_final_atomic`(1822)、`final_is_symlink_at`(1841)、`fd_is_memfd`(1849)
- proc fd 虚拟视图/回译：`fd_to_host_path`(1732)、`fd_proc_path`(1758)、`resolution_proc_path`(1777)、`host_path_to_guest`(1857)、`fd_to_guest_path`(1976)、`proc_comp_is`(2003)、`proc_fd_target_to_guest`(2027)、`proc_fd_guest_path_parse`(2074)、`proc_fd_readlink_view`(2134)、`proc_fd_dir_path_comp_is_magic`(2164)、`proc_fd_dir_comp_is_magic`(2179)、`proc_virtual_link_target_at`(2193)、`proc_virtual_readlink_try`(2273)
- 辅助：`capture_exec_guest_path`(1899)、`cwd_to_guest_base`(2307)、`guest_abs_for_at`(2319)、`guest_base_for_dirfd`(2388)、`guest_matches_bind`(2396)、`guest_is_under_any_bind`(2405)、`guest_mount_index`(2413)、`guest_is_bind_root`(2421)、`make_guest_abs`(2615)（M2 已迁：`proc_lex_trim_dots` 2103、`proc_parse_fd_digits` 2009、policy 1213-1391、util 935-1116/6465-6582）

**桥接方案（推荐，最小 FFI）**：
1. `rust/zd_sv/src/resolve.rs`（+`procview.rs`）逐函数移植，`#[no_mangle] extern "C"` 导出与 C 同签名符号（`zd_rs_resolve_abs_ex` 等），复用 M2 已迁 `policy.rs`/`util.rs`。
2. `zd_sv.c` 以 `#ifdef ZD_RESOLVE_RUST` 做最小桥接：原 resolve 区函数改名 `_oracle_c` 后缀保留编译（oracle 差分用），dispatch 调用点经桥接符号进 Rust；逐行说明并登记。
3. 共享状态：`g_binds`/`g_nbinds`/`g_rootfd`/`g_root_host`/`g_guest_cwd`/`g_stats` 去 `static` 暴露（`#[repr(C)] bind_ent` 镜像）；Rust 反向调用 C 的 `gate6`（引擎私有 syscall 门，**不能**用普通 `svc` 否则递归 trap）、`zdsv_user_write`、`zgetpid/zgettid`、`zclaim_internal_fd_raw`、`ensure_rootfd` 等（去 `static` 导出）。
4. 构建：`rust/zd_sv` 加 `crate-type=["staticlib"]` → `libzd_sv_rust.a`；probe 构建（仅探针/差分用途，不改 jniLibs）把 `.a` 追加到 `libzd_sv.so` 的 clang 链接（`-lpthread -ldl -lm`）；`check-unsafe.py` 登记 `rust/zd_sv/src/sys.rs`（raw syscall 薄封装）并逐处 `// SAFETY:`。
5. 验证：C 基线三套件（已完成，§1.1）→ 桥接构建同套件对照 → 修至 98/950/114 同读数与标记（`ZD_SV_POLICY_SMOKE_OK`/`ZD_SV_PATHS_SMOKE_OK`/`ZD_SV_PATHFUZZ_SMOKE_OK` 等）一致。

## 4. 测试/门禁读数（XML：docs/ZD-VSEAT-RUSTIFY-PHASE3-TESTS-20261231.xml）

- C 基线三套件：§1.1（真机实测）。
- Rust 路径三套件：NOT_RUN（§2）。
- 静态门禁：`check-security-gates.py` PASS、`check-unsafe.py` PASS、`check-purity-and-deps.py` PASS、`jni_bridge_manifest.py --check` 88 项 PASS、`check-declarations.sh` `ZD_SV_DECLARATIONS_OK files=41`、`git diff --check` PASS（本次 docs/evidence 变更，无代码/产物变化，无需重编 `.so`）。
- 未运行时：`cargo test`（无 Rust 改动，沿用 M2a 读数：zd_vseat 54/54、zd_sv 11/11 host+device、175 差分）；`check_jni_signatures.py`（需 Gradle classes）。

## 5. 未做边界与复工入口

- 未做：resolve/exec/ELF/vseat guest 的 Rust 迁移（M3/M4）；不改 `zd_sv.c`；不替换 `libzd_sv.so`/`libzd_sv_launch.so`/APK；不跑/改 E4；不改 0124a9f；不改生产默认/版本/PINNED；M5/M6 未推进；生产仍 proot+内核 PTY、NO-GO。
- **复工入口**：环境步骤已跑通（§1：rootfs 在设备 `/sdcard/Download/证道/rootfs/`；探针可 `build-probe.sh` 重建安装；rootfs 解压部署与 `run-probe.sh` 流程可用；测试后已清理，见 §6）。按 §3 完成 resolve 移植与桥接后重跑三套件取同读数即达 M3 gate。

## 6. 清理回执（2026-12-31 测后）

- `adb uninstall com.example.zdsvprobe`（移除测试包与其 App 数据，含 `files/rootfs`）。
- 删除设备作者测试文件：`/data/local/tmp/rootfs.tar`、`zd_vseat_tests`、`zd_sv_tests`、`policy_c`、`policy_rust`、`policy_corpus.txt`、`lextrim_c`、`lextrim_rust`、`lextrim_corpus.txt`、`zd_sv_launch_c`、`zd_sv_launch_rust`、`pp*.txt`、`h1a.txt`、`h1b.txt`、`pfx.txt`、`t1.txt`、`t2.txt`、`t3.txt`。
- 生产包 `com.example.zhengdao.term`（0.2.7）与用户数据未触碰；`/sdcard/Download/证道/rootfs/` 原资产未改动；本机 `.tmp-build/`（含解压 tar 与探针 out）已清理。
