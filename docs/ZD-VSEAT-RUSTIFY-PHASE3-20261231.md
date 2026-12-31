PARTIAL

# 证道终端虚径/虚席 Rust 化第三阶段（M3：resolve 与行为门禁）交付报告（2026-12-31）

> **本单状态：PARTIAL。** 已完成：已批 M2 gate 拆分的文档落实（设计 §6 / amendment 批准记录 / Phase2 状态）。**未完成**：`zd_sv::resolve`（zd_sv.c:1395-2653）Rust 迁移未实施；M3 行为门禁（`smoke-pathfuzz.sh` 950、`PATH_OK` 113、`smoke-policy.sh` 98 于 Rust 路径全量行为同读数——含 M2b 43 项）**全部 NOT_RUN**，原因见 §2（环境阻塞，经命令实测）。整体 Rust 化仍未完成；C 版 `zd_sv` 仍是唯一可运行引擎；不宣称虚径/虚席 Rust 化完成或可替换 C 版，生产仍 proot+内核 PTY、NO-GO。
>
> 分支 `feat/zd-vseat-rustify-phase3-20261231`（工作树 `wt-zd-vseat-rustify-phase3`，自 `ac961d6a92cccd8b48dc117d7e338665f2124268` 新建）；未 push/merge/tag；旧树/E4/`0124a9f`/生产默认/版本/PINNED/`libzd_sv` 未动；无 Rust 代码或 `.so` 改动（仅 docs）。

## 1. 已批 M2 拆分文档落实（已完成）

| 文件 | 变更 |
|---|---|
| `docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md` | §6 里程碑表：M2 行标注「**已按用户批准修订**：M2a（policy/util 决策层）已完成/通过；M2b（43 项 GLUE 行为/接线）并入 M3 附加验收」，**原 gate 原文保留**在 cutover 栏作为历史；M3 行 gate 追加「**追加**（M2b 并入）：`smoke-policy.sh` 98 项在 Rust 路径全量行为同读数」；表后新增「§6 修订记录（2026-12-31，用户批准生效）」引用草案与批准来源。不改变其他里程碑与替换/淘汰 C 版口径 |
| `docs/ZD-VSEAT-RUSTIFY-PHASE2-M2GATE-AMENDMENT-20261231.md` | 首部状态改「已获用户批准并生效（2026-12-31）」，写入可追溯批准记录（来源：2026-12-31 M3 任务单首段原文引用）；批准前"待批"措辞与推理过程原样保留为历史 |
| `docs/ZD-VSEAT-RUSTIFY-PHASE2-20261231.md` | 首行状态更新为「PARTIAL（2026-12-31 批准后更新：**M2a 经用户批准通过；M2b 43 项并入 M3；整体 Rust 化未完成**）」；批准前 PARTIAL 状态与 §1–§6 全部读数（175 差分 / 54 / 11 / XML 口径）**原样保留未改写** |

M2a 已通过证据仍为基线引用：`tools/zd-sv/diff/evidence/`（175 例差分 c/rust 输出 SHA-256 `cba5d918…f0c4`、oracle 提取文本 `8fb53b6f…18ec`、54/11 项真机输出）。

## 2. M3 行为门禁：NOT_RUN（环境实测阻塞）

M3 gate（批准后）：`smoke-pathfuzz.sh` 950 语料 + `PATH_OK` 113 项 + `smoke-policy.sh` 98 项（M2b 43 项含其中）**在 Rust 路径全量行为同读数**。这些行为套件由探针 App（`com.example.zdsvprobe`）在 App 域把 `libzd_sv.so` 经 `LD_PRELOAD` 注入 guest 进程、在 **guest Debian rootfs 内**执行（`tools/zd-sv/probe/run-probe.sh` 前置：app `files/rootfs` 已存在 arm64 完整 Debian rootfs；脚本 `cat` 部署到 `files/rootfs/tmp/` 后在 guest 内跑）。本机实测：

| 检查 | 命令/读数（2026-12-31） | 结论 |
|---|---|---|
| 真机用户/探针 | `am get-current-user`=0；`pm list packages \| grep -c zdsvprobe`=0；`run-as com.example.zdsvprobe` → `unknown package` | 探针未安装（E4 后已清理） |
| rootfs 在线下载 | `curl -sIL <github release rootfs-13.8-2026.12.19/debian-13.8-base-arm64.tar.zst>` → `http=000`；`https://github.com` → `000`；crates.io → `403` | GitHub Releases 不可达，rootfs 无法下载 |
| rootfs 本地构建 | `rootfs/build-rootfs.sh` 要求 Linux root + debootstrap（或 x86_64 上 qemu-user 两阶段）；本机 Windows 无 WSL（`wsl --status` 未安装） | 无法本地构建 rootfs |
| 其它运行环境 | `~/.android/avd/zd-622` 为 x86_64 android-36；契约 §1：x86_64 引擎设置 `ZD_SV_ROOT` 即 `_exit(127)` fail-closed，仅编译检查 | 模拟器不能作为行为环境 |
| 探针构建链 | JDK(JBR)/build-tools 36(aapt2/d8/apksigner)/platforms android-36 在机；但无 guest rootfs 时 smoke 套件无法运行 | 仅构建探针无意义 |

**结论**：本机不具备 M3 行为门禁的运行环境（无 guest rootfs、无探针环境、rootfs 获取渠道不可达），行为级读数**不能**产生，**不得**用 C 引擎结果或静态映射冒充 Rust 路径行为读数（按本单与批准草案口径，98 项任一 NOT_RUN = M3 不通过）。同时本单未实施 resolve 的 Rust 迁移（§3），故 M3 gate 的所有行为项均 NOT_RUN。

## 3. `zd_sv::resolve` 迁移范围评估（未实施，供复工入口）

基线 `zd_sv.c`（9,530 行，未改）之 resolve 区 **1395–2653**（约 1,260 行，35 个函数），按函数清单：

- 核心解析：`resolve_abs_ex`（1395，~330 行：逐组件 fd-walk、symlink 循环、bind 最长前缀与 bind 根 `..` 跨 mount 语义、NO_XDEV/NO_MAGICLINKS/reject_symlinks、policy_check_resolved 调用）、`resolve_at_ex_flags_xdev`/`resolve_at_ex_flags`/`resolve_at_ex`/`resolve_at`（2346–2387）、`resolve_rooted_ex`（2450，BENEATH/IN_ROOT，~165 行）、`guest_path_from_resolution`（2429）。
- 最终组件 pin 与原子打开：`open_pinned_final`（1799）、`open_final_atomic`（1822）、`final_is_symlink_at`（1841）、`open_guest_file_follow`（4562，exec 侧）
- proc fd 虚拟视图与回译：`fd_to_host_path`（1732）、`fd_proc_path`（1758）、`resolution_proc_path`（1777）、`host_path_to_guest`（1857）、`fd_to_guest_path`（1976）、`proc_fd_target_to_guest`（2027）、`proc_fd_guest_path_parse`（2074）、`proc_fd_readlink_view`（2134）、`proc_fd_dir_path_comp_is_magic`/`proc_fd_dir_comp_is_magic`（2164/2179）、`proc_virtual_link_target_at`（2193）、`proc_virtual_readlink_try`（2273）、`proc_lex_trim_dots`（2103，M2 已迁）、`proc_parse_fd_digits`（2009，M2 已迁）、`proc_fd_dir_path_comp_is_magic`。
- 辅助：`cwd_to_guest_base`（2307）、`guest_abs_for_at`（2319）、`guest_base_for_dirfd`（2388）、`guest_matches_bind`（2396）、`guest_is_under_any_bind`（2405）、`guest_mount_index`（2413）、`guest_is_bind_root`（2421）、`make_guest_abs`（2615）。

**依赖与桥接需求**（属于 M3 主体工作量，本单未开始）：
1. 状态依赖：`g_rootfd`/`g_binds`/`g_nbinds`（M2 `BindTable` 已建模型，但真实引擎里需与 C 侧的 fd/表保持同步）、`g_guest_cwd`、`g_exec_exe_host/guest`、`g_fake_root`、stats；
2. syscall 依赖：`gate6(openat/openat2/readlinkat/newfstatat/statx/fstat/fcntl/close/readlink/getcwd...)` —— Rust 侧需在 aarch64 Android 上用 raw syscall 直达（`libc::syscall` 不可用，无第三方 crate，需 `asm!`/extern 声明最小封装并用 SAFETY 登记 `check-unsafe.py` 允许模块）；
3. 引擎接入（真实 Rust 行为路径）：二选一——(a) 在 `zd_sv.c` 以最小 FFI 桥把 resolve 族转发到 Rust 静态库（`crate-type=["staticlib"]`，`build-proto.sh` 链接时追加 `.a`），保留 C 原函数作 oracle 并逐行说明桥接点；或 (b) 在 Rust 侧实现完整 dispatch（跨入 M4/M5 范围，不推荐在 M3 做）。推荐 (a)，仅替换 resolve 区的函数实现，行为门禁通过后再谈 (b)。
4. 行为门禁前置：在可联网/可跑 Linux 构建机的环境准备 guest rootfs（下载 `rootfs-13.8-2026.12.19/debian-13.8-base-arm64.tar.zst` 或 `build-rootfs.sh`），解除设备上探针 `com.example.zdsvprobe`（`build-probe.sh` 可构建），部署 `files/rootfs` 后 `run-probe.sh` 跑 C 基线确认 `POLICY_CHECKS=98`/`PATHFUZZ_CASES=950`/`PATH_OK=113`，再以 Rust 桥接产物复跑取得同读数。

## 4. 本次读数汇总（XML：`docs/ZD-VSEAT-RUSTIFY-PHASE3-TESTS-20261231.xml`）

| 项 | 读数 |
|---|---|
| Phase3 文档/门禁 | docs 更新完成；`check-security-gates.py` PASS、`check-declarations.sh` `ZD_SV_DECLARATIONS_OK files=41`、`git diff --check` PASS（仅 docs 改动，无 Rust/产物变化，无需重编 `.so`） |
| M3 resolve 迁移 | **NOT_RUN**（未实施，见 §3） |
| `smoke-pathfuzz.sh` 950 | **NOT_RUN**（§2 环境阻塞） |
| `PATH_OK` 113 | **NOT_RUN**（§2 环境阻塞） |
| `smoke-policy.sh` 98（Rust 路径行为） | **NOT_RUN**（M2b 43 项未闭环；§2 环境阻塞） |
| M2a 基线复验 | 原证据保留未改写（175 差分 / 54 / 11） |

XML tests=8（7 个 NOT_RUN/skipped 项 + docs 组），failures=0、errors=0；NOT_RUN 不代表通过。

## 5. 未做边界与复工入口

- 未做：resolve/exec/ELF/vseat guest 任何 Rust 代码迁移；不改 C `zd_sv.c`；不替换 `libzd_sv.so`/`libzd_sv_launch.so`/APK；不跑/改 E4；不改 0124a9f；不改生产默认/版本/PINNED；M4/M5/M6 未推进；生产仍 proot+内核 PTY、NO-GO。
- **复工前置（按顺序）**：① 在能访问 GitHub Releases 或有 Linux(root)/debootstrap 的环境取得 guest Debian rootfs 并部署到设备探针环境（或新机）；② 确认探针 `com.example.zdsvprobe` 可构建安装、`run-probe.sh` 跑通 C 基线三套件读数；③ 按 §3 将 `zd_sv::resolve`（1395-2653，35 函数）迁入 `rust/zd_sv::resolve` 并以最小 FFI 桥接入 `zd_sv.c`（保留 C oracle），同步 `check-unsafe.py` 登记 syscall 封装；④ 以 Rust 桥接产物真机复跑 `smoke-policy.sh` 98（含 43 GLUE）、`smoke-pathfuzz.sh` 950、`smoke-paths.sh` 113（PATH_OK），三项同读数才算 M3 通过；任一 NOT_RUN/差异 → 仍 PARTIAL。
