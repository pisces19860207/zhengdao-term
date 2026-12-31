DONE

# 证道终端虚径/虚席 Rust 化 M4.5/M5a（虚席 guest 桥 `zd_sv::vseat`）交付报告（2027-01-01）

> **本单状态：DONE（仅指 M4.5/M5a 虚席 guest 桥 gate 已满足）。** C `zd_sv.c` T35 A 虚席 guest 侧桥（基线 2713-4309 行：`vseat_cpu_relax` … `vseat_handle_ioctl` 共 44 个函数 + `vseat_fd_is_seat`）已逐函数迁移到 Rust `rust/zd_sv/src/vseat.rs`，经最小 FFI 桥接入探针使用的 `libzd_sv.so`（`ZD_RESOLVE_RUST` + `ZD_EXEC_RUST` + `ZD_VSEAT_RUST` 三开混合构建）。真机（AD3J023824001723，rootfs debian-13.8-base-arm64）**Rust 路径**全量 `run-probe.sh` 取得：`ZD_VSEAT_CASE` **51/51 PASS**、`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`、`ZD_VSEAT_HOST_EXIT=0`、7 项 `ZD_VSEAT_T35A_*_HARD_GATE_OK` 与全部 vseat 固定硬门标记在位、`ZD_VSEAT_*_FAILS=0`（4 类）、无 `ZD_VSEAT_FAIL:`/`ZD_VSEAT_ASSERT_FAIL`；M3/M4 回归 **PATH_OK 114 / PATHFUZZ 950（503,142,211）/ POLICY 98 / EXEC_OK 44（malformed 19）** 不回退。**C oracle 臂（三选择器均为 `c`）同机同读数**，两臂规范化 vseat 读数 359 行完全一致（§4）。
>
> **边界**：M4.5 DONE 只代表虚席 guest 桥这一阶段通过。**未迁移**：`zd_sv::identity`（原 4310-4499）、`unixsock`（原 6185-6464）、`state`/`tramp`/`stats`/`fastpath`/`dispatch`/`signal`/`filter`/`init`（M5）；`g_vseat` 共享态本体仍在 C 静态（`zd_sv::state` 属 M5，本单仅经 glue field 访问器读写，**不宣称 state 已迁**）；M5 的 QA `libzd_sv.so` 替换、M6 生产注入链与 `ENGINE_LEGACY` 切换未做。**整体虚径/虚席 Rust 化未完成，C `libzd_sv.so` 仍是唯一正式引擎，生产仍 proot+内核 PTY、NO-GO。** 未改 versionCode/versionName、`libzd_proot.so`/PINNED、QA `libzd_sv.so`、`libzd_jni.so`、`PROVENANCE.md`、`0124a9f`、E4；未重打 APK、未跑/改 E4、未 push/merge/tag。

## 0. 提交链

- 分支 `feat/zd-vseat-rustify-phase4-vseat-guest-20270101`（工作树 `wt-zd-vseat-rustify-phase4-vseat-guest`），基线 `c8a546110145d7c54d527b76940e49aae99ffbbc`（M4 HEAD）。
- 旧树/旧提交（phase1 `cfcaa69`、phase2 `ac961d6`、phase3 `2175ec9`、phase4 `c8a54611`、E4 v1/v2、`0124a9f`、`570c579`）只读未动。
- 实现、证据与报告提交：本分支 HEAD（`git log -1`）；工作树 clean。

## 1. 环境与探针

- 设备 AD3J023824001723（arm64-v8a / PAGE_SIZE=4096 / App 域）；rootfs 资产沿用 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`（201,999,860 B，SHA-256 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`，本机复核同 SHA；解压 tar SHA-256 `311d13b3…2a93`），按 M3/M4 流程部署到探针 App `files/rootfs`（800M）。
- `tools/zd-sv/probe/build-probe.sh`：新增独立选择器 **`ZD_VSEAT_IMPL=rust|c`**（默认 `rust`），与 `ZD_RESOLVE_IMPL`/`ZD_EXEC_IMPL` 独立；任一为 `rust` 即构建 no_std `libzd_sv.a` 并以对应 `-DZD_RESOLVE_RUST`/`-DZD_EXEC_RUST`/`-DZD_VSEAT_RUST` 链接 arm64 `libzd_sv.so`；x86_64 始终 C oracle。日志打印三选择器、标识串（`ZD_RESOLVE_IMPL=…`/`ZD_EXEC_IMPL=…`/`ZD_VSEAT_IMPL=…`）、`ZD_RS_EXPORTED_SYMBOLS`/`ZD_ORACLE_C_SYMBOLS` 与 lib/APK SHA-256。
- 顺带修补：`zd_sv.c` 的 `zd_resolve_oracle_anchor[]` 加 `#ifdef ZD_RESOLVE_RUST` 保护（此前 `resolve=c`+其它 `rust` 交叉组合会因锚点引用不存在的 `*_oracle_c` 编译失败）；两门禁臂（全 rust / 全 c）二进制 SHA 与修改前逐字节一致（§3 已复核）。`ZD_RESOLVE_IMPL=rust ZD_EXEC_IMPL=rust ZD_VSEAT_IMPL=c` 与 `ZD_VSEAT_IMPL=rust` 单独组合均可链接（§3 说明混合臂标识串歧义）。

## 2. 实现：函数映射、依赖归属与 FFI 桥

### 2.1 新增/改动文件

| 文件 | 说明 |
|---|---|
| `rust/zd_sv/src/vseat.rs`（2,712 行，**零 unsafe**） | 虚席 guest 桥 44+1 个函数逐分支迁移：共享页 seqlock/CAS 读写（`seat_read_state`/`seat_write_field`/`seat_read_field`/`seat_u32_*`/`seat_eof_*`/`seat_shared_readable`/`wait_ack`）、会话/进程组/信号（`parse_pid_name`/`parse_proc_stat`/`make_pid_stat_rel`/`pgid_session_status`/`send_fg_signal`/`current_pgid`/`sig_ignored_or_blocked`/`check_bg_access`）、canonical/VMIN/VTIME/VEOF（`read_core`/`handle_read`/`handle_write`/`wait_recv_until`/`recv_nonblock`/`poll_readable`/`fd_nonblock`）、ppoll/epoll 合成可读（`handle_ppoll_syscall`/`handle_epoll_syscall`/`epoll_read_fdinfo`/`epoll_to_poll`/`poll_to_epoll`）、ioctl 族（`handle_ioctl` 全 switch + `tiocin_q`/`discard_guest_input`）、fake stat/statx（`fill_fake_stat`/`fill_fake_statx`）、seat 映射/身份/重开（`try_map_fd`/`proc_fd_path`/`init`/`seat_pre_exec`/`seat_remap_after_exec`/`guest_norm`/`find_seat_stream_fd`/`open_seat_stream`/`fd_is_seat`）；host 单测 7 项 |
| `rust/zd_sv/src/vseat_abi.rs`（439 行，零 unsafe） | 212 项 C↔Rust 共享常量/布局镜像（`zd_vseat_seat.h` 全部宏 + `zd_sv.c` vseat 宏/结构/errno/ioctl/信号/`__NR_*`/`POLL*`/`EPOLL*`）；由 NDK clang 对同一 C 表达式编译提取，运行时 `sys::vseat_abi_ok()` 逐项回比 C `zd_c_vabi_const` |
| `rust/zd_sv/src/abi.rs` | 新增 vseat 共享布局镜像：`VseatTermios`(36B)、`VseatWinsize`(8B)、`VseatStatxTs`(16B)、`VseatStatx`(256B)、`VseatPollfd`(8B)、`VseatTimespecL`(16B)、`VseatEpollEvent`(16B，arm64 分支)，均以 `vseat_abi` 值做编译期 `const assert`（含 `Stat` 偏移） |
| `rust/zd_sv/src/sys.rs` | 唯一 unsafe 边界扩展（173→**205** 处，逐处 `// SAFETY:`）：vseat 段 `zd_c_vabi_const` 212 项自检、`g_vseat` 字段访问器（index 0-7 get/set）、共享页 volatile 字节读写/原子 u32 load/store/CAS/栅栏/`yield`（`seat_map_*`、`fence`、`cpu_relax`）、`uc_sigmask_get`、`getenv/unsetenv` glue、`Aligned4096`、`AnonMap`（gate6 匿名 mmap + Drop 时 munmap）、13 个 `zd_rs_vseat_*` 导出跳板（普通入口）与 14 个（含 selfcheck），ABI 失配 fail-closed；宿主桩 6 个 |
| `tools/zd-sv/zd_vseat_bridge.h`（267 行） | 共享契约头：`enum zd_rs_vabi_const_id`（212 项）+ `zd_rs_vseat_*` 原型（`struct zd_vseat_statx` 前置声明）；独立开发声明头 |
| `tools/zd-sv/zd_sv.c` | ① include 桥头；② `ZD_VSEAT_RUST` 下 `vseat_fd_is_seat` 宏改名 `vseat_fd_is_seat_oracle_c` + 同名分发转调 `zd_rs_vseat_fd_is_seat`；③ vseat 区（打补丁后 oracle 区现 3197-4792 行，宏改名块 3146-3195、分发区 4794-4899）44 个函数宏改名 `*_oracle_c`（**原区文本逐字符 verbatim 保留**，实测 `region verbatim in new: True`），区尾 `#undef` + 12 个同名分发函数转调 `zd_rs_vseat_*`（连同 `vseat_fd_is_seat` 共 13 个分发入口）；④ glue：外层 guard 加 `ZD_VSEAT_RUST`，新增 `#ifdef ZD_VSEAT_RUST` 段（9 个 `_Static_assert` 布局锁、`zd_c_vabi_const` 212 项 switch、`zd_c_vseat_field/set_field`、`zd_c_vseat_getenv/unsetenv`、`zd_c_uc_sigmask_get`、`zd_vseat_oracle_anchor[]` 锚点 45 函数）；⑤ 标识串：C 臂 `ZD_VSEAT_IMPL=oracle-c`，Rust 臂 Rust 静态 `zd_rs_vseat_impl_id`=`ZD_VSEAT_IMPL=rust-vseat-m45`。另将 `zd_resolve_oracle_anchor[]` 补 `#ifdef ZD_RESOLVE_RUST` 保护（使 resolve=c 交叉组合可编译；两门禁臂二进制 SHA 与保护前逐字节一致） |
| `rust/zd_sv/src/lib.rs` | 增 `pub mod vseat; pub mod vseat_abi;` |
| `tools/zd-sv/diff/m45-compare-readings.py` | 两臂读数对照脚本（硬门标记/51 项 case/`*_FAILS=0`/M3+M4 回归/规范化 vseat 读数行集合） |
| `tools/zd-sv/probe/build-probe.sh` | 增 `ZD_VSEAT_IMPL` 选择器、`-DZD_VSEAT_RUST`、链接日志与标识串/符号计数输出 |
| `docs/UNSAFE-AUDIT.md` | `sys.rs` 行更新（173→205，登记 M4.5 vseat 段）；`vseat.rs`/`vseat_abi.rs` 零 unsafe |

### 2.2 函数映射（C oracle → Rust `vseat.rs`）

| C 函数（phase4 基线行） | Rust（vseat.rs 行） | | C 函数（phase4 基线行） | Rust（vseat.rs 行） |
|---|---|---|---|---|
| `vseat_cpu_relax`(3136) | `sys::cpu_relax` | | `vseat_discard_guest_input`(3635) | `discard_guest_input` 788 |
| `vseat_seat_read_state`(3145) | `seat_read_state` 174 | | `vseat_epoll_to_poll`(3648) | `epoll_to_poll` 814 |
| `vseat_seat_write_field`(3165) | `seat_write_field` 196 | | `vseat_poll_to_epoll`(3658) | `poll_to_epoll` 832 |
| `vseat_parse_pid_name`(3204) | `parse_pid_name` 357 | | `vseat_handle_ppoll_syscall`(3674) | `handle_ppoll_syscall` 860 |
| `vseat_parse_proc_stat`(3218) | `parse_proc_stat` 384 | | `vseat_epoll_read_fdinfo`(3814) | `epoll_read_fdinfo` 1074 |
| `vseat_make_pid_stat_rel`(3245) | `make_pid_stat_rel` 422 | | `vseat_handle_epoll_syscall`(3933) | `handle_epoll_syscall` 1269 |
| `vseat_pgid_session_status`(3271) | `pgid_session_status` 448 | | `vseat_read_core`(4078) | `read_core` 1524 |
| `vseat_send_fg_signal`(3334) | `send_fg_signal` 565 | | `vseat_handle_read`(4185) | `handle_read` 1705 |
| `vseat_seat_read_field`(3349) | `seat_read_field` 226 | | `vseat_handle_write`(4251) | `handle_write` 1804 |
| `vseat_seat_u32_get`(3373) | `seat_u32_get` 251 | | `vseat_fill_fake_stat`(4275) | `fill_fake_stat` 1876 |
| `vseat_seat_u32_set`(3382) | `seat_u32_set` 261 | | `vseat_fill_fake_statx`(4289) | `fill_fake_statx` 1891 |
| `vseat_seat_eof_raw`(3387) | `seat_eof_raw` 266 | | `vseat_try_map_fd`(4305) | `try_map_fd` 1912 |
| `vseat_seat_shared_readable`(3399) | `seat_shared_readable` 276 | | `vseat_proc_fd_path`(4336) | `proc_fd_path` 1944 |
| `vseat_wait_ack`(3411) | `wait_ack` 314 | | `vseat_init`(4355) | `init` 2000 |
| `vseat_current_pgid`(3432) | `current_pgid` 587 | | `vseat_seat_pre_exec`(4393) | `seat_pre_exec` 2051 |
| `vseat_sig_ignored_or_blocked`(3439) | `sig_ignored_or_blocked` 597 | | `vseat_seat_remap_after_exec`(4405) | `seat_remap_after_exec` 2065 |
| `vseat_check_bg_access`(3453) | `check_bg_access` 616 | | `vseat_guest_norm`(4443) | `guest_norm` 2113 |
| `vseat_seat_eof_pending`(3471) | `seat_eof_pending` 634 | | `vseat_find_seat_stream_fd`(4452) | `find_seat_stream_fd` 2130 |
| `vseat_poll_readable`(3500) | `poll_readable` 658 | | `vseat_open_seat_stream`(4487) | `open_seat_stream` 2193 |
| `vseat_monotonic_ms`(3516) | `monotonic_ms` 296 | | `vseat_handle_ioctl`(4498) | `handle_ioctl` 2257 |
| `vseat_recv_nonblock`(3527) | `recv_nonblock` 689 | | `vseat_fd_is_seat`(1053) | `fd_is_seat` 2216 |
| `vseat_wait_recv_until`(3539) | `wait_recv_until` 706 | | `zclaim_internal_fd_raw`(1065，util) | `vseat::claim_internal_fd_raw` 1975（仅 vseat_init 使用，独立 gate6 等价实现；C util 原实现未改） |
| `vseat_fd_nonblock`(3604) | `fd_nonblock` 741 | | `vseat_tiocin_q`(3613) | `tiocin_q` 747 |

等价性要点：seqlock 读（seq acquire 快照 + 64 字节 volatile 复制 + acquire 栅栏 + seq 复检，1024 次上限）与写（`OFF_LOCK` CAS 自旋 10000 次 AcqRel/Relaxed + seq 奇/偶 release + 字段 volatile 写）逐序一致；`TIOCSPGRP`/`TIOCSCTTY`/`TIOCGSID`/`TIOCGPTN`/`TIOCSPTLCK`/`TCFLSH`/`TCSBRK`/`TCXONC`/`FIONREAD` 各拒绝分支与错误码（`-EBADF/-EIO/-EFAULT/-EINVAL/-EPERM/-ESRCH/-EINTR/-ENOTTY/-EOPNOTSUPP`）逐项对齐；`read_core` 的 canonical 阻塞/EOF 消费、`VMIN==0&&VTIME==0`、`VMIN==0` 定时、`VMIN>0&&VTIME==0`、`VMIN>0&&VTIME>0`（首字节后启动 VTIME 定时）逐路径一致；readv 4 KiB staging（mmap 而非栈数组，平铺长≤4 KiB）与逐 iovec 回写；ppoll/epoll 以 `AnonMap`（Drop 时 munmap，等价 C 各分支 `gate6(__NR_munmap,...)`）管理临时页，`EPOLL_EVENT` 16B arm64 布局（x86_64 C 侧 12B packed 仅 oracle 构建，Rust 混合只面向 arm64）；fake stat/statx 的合成 `dev/ino/rdev/mode/uid/gid/blksize/mask` 与 C 同值；`try_map_fd` 对 MAGIC/version/page_size 的校验失败即 munmap 返回 -1。

### 2.3 C oracle / 胶水登记（仍由 C 提供、非被测 vseat 逻辑）

1. **oracle 副本**：44 个 `*_oracle_c` + `vseat_fd_is_seat_oracle_c` 原区逐字符保留编译，由 `zd_vseat_oracle_anchor[]`（used）钉住防 `-O2` 丢弃；Rust 臂中不被调用（分发函数转调 `zd_rs_vseat_*`），C 臂（无宏）即原实现。
2. **`g_vseat` 共享态本体**（`configured/active/failed/have_stream_id/seat_fd/stream_dev/stream_ino/map`）仍在 C 静态（`zd_sv::state` 属 M5）：Rust 仅经 `zd_c_vseat_field`/`zd_c_vseat_set_field`（index 0-7）读写；C dispatch 仍直接读 `g_vseat` 字段（`zd_sv.c` 既有代码零改动）。**本单不宣称 state 已迁。**
3. **glue 函数**（`zd_sv.c` `#ifdef ZD_VSEAT_RUST` 段，逐项在报告登记）：`zd_c_vabi_const`（212 项常量/布局回比）、`zd_c_vseat_field/set_field`、`zd_c_vseat_getenv/unsetenv`（libc 薄封装）、`zd_c_uc_sigmask_get`（按 `offsetof(ucontext_t, uc_sigmask)` 读首个 unsigned long，偏移由 ABI 自检覆盖）。
4. **C 侧仍承担的公共件**（M2a/M3/M4 既有边界，非 vseat 逻辑）：`gate6`（`zd_c_gate6`）、`is_internal_fd`/`zfd_alive`（Rust 经 `zd_c_is_internal_fd`/`zd_c_zfd_alive` 调 C）、`zdsv_user_write`（C dispatch 写 fake stat 用，Rust 臂走 exec/userptr 桥）、`g_uid/g_gid`（`zd_c_aux_uid/gid`）、`g_guest_sigacts`（`zd_c_guest_sigacts_ptr`）、C `handle_syscall` 分发（M5 未迁）与 M3/M4 Rust 桥（resolve/exec 同一构建内）。exec/close_range/cloexec 交互路径：`vseat_seat_pre_exec`/`vseat_seat_remap_after_exec` 由 Rust exec 经 C glue `zd_c_vseat_seat_pre_exec/remap` → C 同名分发 → Rust `seat_pre_exec`/`seat_remap_after_exec`（C 臂则直达 C 原实现）。
5. **共享契约单一真源**：`tools/zd-sv/zd_vseat_seat.h`（宿主/guest 共用）；Rust `zd_vseat::seat`（host，std）与 no_std 的 `zd_sv` 不能直接依赖，本单在 `vseat_abi.rs` 逐项镜像并由 C 运行时回比；`_Static_assert` 锁 C 侧布局、Rust `const assert` 锁 Rust 侧布局，两端以同一 212 项数值闭合；任一失配 `sys::vseat_abi_ok()=false` → 全部 `zd_rs_vseat_*` fail-closed（int/long 返回 `-EIO`，`fd_is_seat`→0，void fill 零化输出，`handled` 归零）。

## 3. 构建标识、符号与体积（两臂，同源同机）

| 项 | Rust 混合臂（被测，默认） | C oracle 臂（三选择器均为 `c`） |
|---|---|---|
| 链接 | `-DZD_RESOLVE_RUST -DZD_EXEC_RUST -DZD_VSEAT_RUST` + `libzd_sv.a`（no_std staticlib，8,888,826 B / `c0601edabe13faafbe2fed4a76fb8438d1fb6bff24bba70ff85fbcd5d6350899`） | 无宏、无 Rust |
| arm64 `libzd_sv.so` | **1,398,472 B**，SHA-256 `9097f4db9a1914c28018b2a348cb4268dbb245ba4314e3f325f2bb3935ec2328` | 133,720 B，`53987072644c5309026a6a8875707fa1d628ac5023c432c2c0f5dbc7c368765f` |
| 标识串 | `ZD_RESOLVE_IMPL=rust-resolve-m3` + `ZD_EXEC_IMPL=rust-exec-m4` + **`ZD_VSEAT_IMPL=rust-vseat-m45`** | `ZD_RESOLVE_IMPL=oracle-c` + `ZD_EXEC_IMPL=oracle-c` + `ZD_VSEAT_IMPL=oracle-c` |
| 符号 | `T zd_rs_*` 67（M3 37 + M4 16 + M4.5 14：13 入口 + `zd_rs_vseat_abi_selfcheck`）+ `R zd_rs_*` 3（三个 impl_id 静态串）；`*_oracle_c` 129（M3 36 + M4 48 + M4.5 45） | 0 / 0 |
| `PT_LOAD` 对齐 | 4×`0x4000`（16 KB） | 4×`0x4000` |
| 依赖 | `NEEDED libdl.so, libc.so` | 同左 |
| 探针 APK | 979,807 B，`120c19f07fa13744d5e5b00d5a9ca64124b857e973cf86e44f0aa342c407864d` | 979,807 B，`76d394a4bd01ff363dcd3b38b4d75206b2b87e871a6fdaa867450741e36096a5` |

体积跟踪（M4→M4.5，供最终 APK/首启/内存评估）：Rust 混合 `libzd_sv.so` 1,336,656 B → **1,398,472 B（+61,816 B，约 +4.6%）**；C oracle 133,560 B → **133,720 B（+160 B）**；探针 APK 975,711 B → 979,807 B（+4,096 B，未压缩增量，非最终 APK 结论）。**正式 `jniLibs`/QA `libzd_sv.so`（133,312 B / `f66a21dc…`）未变**；未重打 APK。

选择器组合说明（`build-probe.sh` 支持 8 种组合的 arm64 构建；两门禁臂仅用全 rust / 全 c）：纯 C 臂无 Rust 静态串，标识无歧义；Rust 混合臂为所选模块的 `rust-*` 标识。混合组合（部分 `c`）时，链接后的归档仍含未参与分发的 Rust 模块 impl_id 静态串（如 `vseat=c` 时同时可见 `ZD_VSEAT_IMPL=oracle-c` 与 `rust-vseat-m45`），判定实现归属应以构建日志 `impl selectors` 行与符号为准；本单门禁两臂不受此影响。

## 4. M4.5/M5a gate 读数（真机 AD3J023824001723，全量 `run-probe.sh`）

| gate 项 | Rust 路径（`m45_rust_path_app_result.txt`） | C oracle 臂（`m45_c_oracle_app_result.txt`） | 判定 |
|---|---|---|---|
| `ZD_VSEAT_SUITE` / `failed_cases` / `all_pass` | `failed_cases=0 all_pass=1` | 同左 | PASS |
| `ZD_VSEAT_CASE` | **51 / 51 PASS / 0 FAIL** | 51/51/0 | 同读数 PASS |
| `ZD_VSEAT_*_FAILS=0`（4 类：BASIC/SEAT_LOST/CLOSE_RANGE/SEAT_FD_HIDDEN） | 4 | 4 | PASS |
| `ZD_VSEAT_FAIL:` / `ZD_VSEAT_ASSERT_FAIL` | 0 / 0 | 0 / 0 | PASS |
| `ZD_VSEAT_T35A_*_HARD_GATE_OK`（BATCH1/B2/B3/B4/PARITY_P0/P0S_SPLIT/P0S_CLOSEOUT） | **7 / 7** | 7 / 7 | PASS |
| BATCH1/B2/B3/B4/PARITY_P0/P0S_SPLIT/P0S_CLOSEOUT `*_OK` 及各子项 OK | 全部在位（`ZD_VSEAT_HOST_SURVIVED_OK`、`STATIC_RAW_OK`、`TTY_IDENTITY_OK`、`EXEC_SEAT_OK`、`SEAT_LOST_FAIL_CLOSED_OK`、`BASH_I/DASH_I/INTR/JOBS/WINCH/READ_LINE/CLOSE_RANGE_EXEC/PY_SUBPROCESS/SEAT_FD_HIDDEN_OK`、`B2_*` 13 项、`B3_*`、`B4_*`、`P0_*`、`P0S_*` 等） | 同左 | PASS |
| `ZD_VSEAT_HOST_EXIT` / 宿主 seccomp | 0 / 在位（`HOST_SECCOMP_FILTERS=1`、`GUEST_SECCOMP_FILTERS=2`） | 0 / 同左 | PASS |
| 回归 `smoke-paths` | `PATH_OK` **114**、`ZD_SV_PATHS_SMOKE_OK` | 114 | 不回归 |
| 回归 `smoke-pathfuzz` | `PATHFUZZ_CASES=950`、`COV_CELLS=503`、`ESCAPE=211`、`ZD_SV_PATHFUZZ_SMOKE_OK` | 950(503,211) | 不回归 |
| 回归 `smoke-policy` | `POLICY_CHECKS=98`、`ZD_SV_POLICY_SMOKE_OK` | 98 | 不回归 |
| 回归 `smoke-exec` | `EXEC_OK` **44**（malformed `EXEC_OK malformed_*` 19）、`SMOKE_EXEC_EXIT=0`、`EXEC_TESTS_FAIL=0`、`ZD_SV_EXEC_SMOKE_OK`、exec/信号回归标记全在位 | 同左 | 不回归 |
| `PROBE_DONE` | 1 | 1 | — |
| 规范化 vseat 读数行（`m45-compare-readings.py`） | **359 行** | 359 行，`only_c=0 only_r=0` | **逐行一致** |
| `M45_COMPARE_RESULT` | **OK** | — | PASS |
| `ALL_EXIT_OK` | 0（缺 `ALL_EXIT_OK=1` → run-probe 末尾 `缺少标记: ALL_EXIT_OK=1` exit 1） | 0（同） | 两臂相同既有环境项 |

- `ALL_EXIT_OK=0` 原因（两臂相同，与 M3/M4 基线口径一致）：rootfs 未安装 `/opt/zd-node24`、`/opt/zd-node26`，导致 `ARGV_NODE_FAIL 24_paths_executable /opt/zd-node24/bin/node` 与 `VPATH_P03_SUITE_HOST_EXIT=1`、`ZD_VPATH_P0_3_PLAN_FAIL=1`；覆盖检查 `tools/zd-sv/probe/run-probe.sh` 全部 141 个固定硬门标记：Rust 臂与 C 臂缺失集合**完全相同（28 项）**，且与 M4 基线缺失集合一致——全部为 node24/node26/VPATH 派生标记 + `ALL_EXIT_OK=1`；vseat 全部硬门标记两臂均在位（`m45_c_rust_suite_diff.txt`）。
- 两臂 `app_result` 全量 diff：仅 PID/进程组号/ASLR/计时/并发 shell 提示符与作业转录顺序（如 `$ ZD_VSEAT_DASH_ISATTY_OK=1` 与 `ZD_VSEAT_DASH_ISATTY_OK=1`）、`mod_len/rest_len`（提示符前缀跨行分块差异，mod_ok/rest_ok 两臂均 true）、路径哈希与 `getpgrp` 等噪声；所有 vseat 语义读数、失败数、标记、`ZD_VSEAT_CASE` 51 项一致。与 M4 基线（`m4_rust_path_app_result.txt`）逐项比对亦无非噪声差异（vseat 交互转录行 `$ ` 前缀/顺序噪声除外）。
- 证据（`tools/zd-sv/diff/evidence/`，SHA-256 均记入 README）：
  - `m45_rust_path_app_result.txt`（`9f0e3834…127f`）、`m45_rust_path_run_probe.txt`（`7ac81ae3…408f`，LF 规范化后）
  - `m45_c_oracle_app_result.txt`（`c510e19d…0c7f`）、`m45_c_oracle_run_probe.txt`（`e1ee2b81…191b`，LF 规范化后）
  - `m45_c_rust_suite_diff.txt`（compare 输出 `M45_COMPARE_RESULT=OK` + 141 项标记覆盖 + 原始 diff 统计 + 两臂构建哈希/符号）
- **开发期缺陷（已修复，记入证据与 README）**：首版 `handle_ppoll_syscall` 回写 guest pollfd 数组时误写整个 mmap 页（4096 B）而非 `nfds*8` 字节，越界覆盖 guest 栈致 `user_write` 返回 `-EFAULT`；表现 `ZD_VSEAT_P0_POLL_EMPTY_RET=-1` 并连带 `p0_poll_epoll` 与 `b2_tui_watch` 失败（首轮 run-probe 43/51）。修复为只回写 `&map.as_slice()[..bytes]` 后，真机直跑 `zd_vseat_host --suite` 得 `failed_cases=0 all_pass=1`（51/51），随后两臂全量 `run-probe.sh` 取得上表同读数（首轮失败的 `.tmp-build/probe-run-rust` 已被覆盖，未入库）。

## 5. 测试/门禁读数（XML：`docs/ZD-VSEAT-RUSTIFY-PHASE4-VSEAT-GUEST-TESTS-20270101.xml`）

- `cargo test --offline --locked`（`rust/zd_sv`，host）：**32 passed / 0 failed**（M3/M4 遗留 25 + M4.5 新增 7：`parse_pid_name`、`parse_proc_stat`、`make_pid_stat_rel`、`proc_fd_path`、`epoll_to_poll/poll_to_epoll`、`fd_is_seat`/`handle_ioctl`/`open_seat_stream` 未配置 fail-closed、`sys` vseat ABI fail-closed）。
- `cargo check --offline --locked --all-targets --target aarch64-linux-android`：PASS；`cargo build --lib --no-default-features --features ffi --release --offline --locked --target aarch64-linux-android`：PASS（`libzd_sv.a` 8,888,826 B / `c0601eda…`；与探针 Rust 臂链接产物一致）。
- `rust/zd_vseat`（未改动，共享契约头 `zd_vseat_seat.h` 未改）：`cargo test --offline --locked` **46 passed / 0 failed**。
- 真机：两臂全量 `run-probe.sh`（§4）+ 构建标识/符号/对齐/哈希核验。
- 静态门禁：`check-security-gates.py` PASS；`check-unsafe.py` PASS（共 497 处 / 358 带 SAFETY；`sys.rs` 205 处，`vseat.rs`/`vseat_abi.rs`/`exec.rs`/`userptr.rs`/`exec_abi.rs`/`resolve.rs` 0 处）；`check-purity-and-deps.py` PASS；`jni_bridge_manifest.py --check` 88 项 PASS；`check-declarations.sh` `ZD_SV_DECLARATIONS_OK files=46`；`git diff --check` PASS。
- XML 读数（`docs/ZD-VSEAT-RUSTIFY-PHASE4-VSEAT-GUEST-TESTS-20270101.xml`）：`tests=2661 failures=0 errors=0 skipped=2`（22 个 testsuite；skipped 2 = `kotlin_gradle_tests`（无 Kotlin 改动）、`check_jni_signatures`（需 Gradle classes，未改 JNI 声明）；E4 未运行同记于报告未做边界）。
- **产物未变**：`native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`（14,225,520 B）、`terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so`（785,960 B）、`terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv.so`（133,312 B / `f66a21dc…`）、`PROVENANCE.md`、`ProotBinaries.kt`、`THIRD-PARTY-LICENSES.md` 均未改；混合/ oracle 两臂 `libzd_sv.so` 仅存在于本地探针中间构建（测后清理，不入库）。

## 6. 清理回执（测后）

- 探针包 `com.example.zdsvprobe` 已不在设备：执行 `adb uninstall` 时返回 `Failure [DELETE_FAILED_INTERNAL_ERROR]`，但随后复核 `pm list packages` 计数 0、`pm path` 无输出、`/data/app/*/com.example.zdsvprobe*` 不存在（包与 App 私有数据 `files/rootfs`、`files/libzd_sv.so`、`files/zd_vseat_run.sh` 已随卸载移除）。
- 删除设备作者临时文件：`/data/local/tmp/rootfs.tar`、`/data/local/tmp/zd_m45.so`（复核 `No such file or directory`）、`/data/local/tmp/zdsv-probe-stage`；`/data/local/tmp` 其余条目为设备既有文件未动；`/sdcard/Download/证道/rootfs/` 原资产（201,999,860 B）未改。
- 生产包 `com.example.zhengdao.term`（0.2.7）与用户数据未触碰；本机 `.tmp-build/`（rootfs.tar/.zst、probe-out、probe-run-*、生成脚本等）已清理。

## 7. 未做边界与后续

- 未做（留 M5）：`zd_sv::identity`（4310-4499）、`zd_sv::unixsock`（6185-6464）、`state`/`tramp`/`stats`/`fastpath`/`dispatch`/`signal`/`filter`/`init` 迁移；Rust `libzd_sv.so` 替换 QA 产物；`g_vseat` 本体迁入 `zd_sv::state`。
- 未做（留 M6）：生产注入链定型（LD_PRELOAD 不默认；优先 SECCOMP_RET_USER_NOTIF 监督进程，备选 Rust 静态引擎）、C 从 APK 构建移除、`ENGINE_LEGACY` 切换（需用户明确批准）；未重打最终 APK、未跑/改 E4。
- 边界重申：M4.5 DONE 只代表本次虚席 guest 桥 gate；虚径/虚席整体 Rust 化**未完成**，C `libzd_sv.so` 仍是唯一正式引擎，生产仍 proot+内核 PTY、NO-GO。后续交接待 M5 任务单。
