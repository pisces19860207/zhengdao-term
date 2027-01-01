DONE

# 证道终端虚径/虚席 Rust 化 M5（剩余 C 模块迁移 + 纯 Rust libzd_sv.so 候选）交付报告（2027-01-01）

> **本单状态：DONE（仅指 M5 检查点 A + B 计划内交付完成并真机验证）。** A 部分（剩余 C 模块 `state/tramp/stats/identity/unixsock/fastpath/dispatch/signal/filter/init` 全量 Rust 迁移 + 纯 Rust `libzd_sv.so` 构建入口 + 静态门禁，检查点 A `a0be254`）已完成；B 部分（真机 M5 gate：纯 Rust 臂与 C oracle 臂全量 `run-probe.sh` 对读数 → QA `libzd_sv.so` 替换 → PROVENANCE 同步）已在设备恢复后完成并通过。纯 Rust 探针库 **943,392 B / `53681f137edf3d25c7ede413472e781f1687e9f8f4d0ad3b8510f12ccd3c9313`**（`ZD_ENGINE_IMPL=rust-m5`，`_oracle_c` 0）与 C oracle 臂同机全量读数完全一致（`M45_COMPARE_RESULT=OK`、规范化 vseat 359 行 `only_c=0 only_r=0`、141 项固定硬门缺失集合均 28 项 M4.5 已知环境项、0 新增）。QA `libzd_sv.so` 已逐字节替换为该 gate 通过库，`PROVENANCE.md` §4 已同步（旧 C 版 133,312 B / `f66a21dc…` 历史保留）。
>
> **边界重申**：M5 DONE 只代表剩余模块迁移 + 纯 Rust QA 候选通过；M6 生产注入链定型、C 从生产 APK 移除、生产 `ENGINE_LEGACY` 切换、E4 重跑/契约冻结/用户验收均未做；**整体虚径/虚席 Rust 化未完成，生产仍 proot+内核 PTY、NO-GO**。未改 versionCode/versionName、`libzd_proot.so`/PINNED、生产/QA `libzd_jni.so`、`libzd_sv_launch.so`、E4、`0124a9f`；未 push/merge/tag。

## 0. 提交链与现场

- 分支 `feat/zd-vseat-rustify-phase5-20270101`（工作树 `wt-zd-vseat-rustify-phase5`），基线 `0db8d9799d76bc05d69303e7807eb047e6cb619b`（M4.5 HEAD）。
- 检查点 A 提交 `a0be25477a6c453290493b2452da5cb5917c83a9`（代码 + 门禁登记 + 构建入口）；检查点 B（本报告、XML、证据、QA 产物与 PROVENANCE）追加提交于本分支，不重写历史。旧树/旧提交全部只读。
- 未覆盖其他任务的未提交改动；工作树在报告提交后 clean。

## 1. 环境

- 本机：NDK r27.2.12479018、cargo（Rust stable，aarch64-linux-android target 已装）、python3.13（zstandard 可用）；构建配方与 M3-M4.5 一致（`--release --locked --offline -j 2`、16KB 页 RUSTFLAGS、Windows TMP 重定向 `.tmp-build`）。
- 设备：AD3J023824001723（`adb devices -l` 为 `device product:PGT-AN10 model:PGT_AN10 device:HNPGT transport_id:1`）；本会话开始时已恢复在线（此前 PARTIAL 报告记录的 ≥40 分钟离线属实，未伪称跑过）。rootfs 资产 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`（201,999,860 B / `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`）经 `prep_rootfs.sh` 拉取、SHA 校验、zstandard 解压、push 与 `run-as` 解包复用；原件未删。
- `curl -k` 可用性：本单无网络依赖项，未使用。

## 2. 实现：剩余 C 模块逐函数映射（全部迁入 Rust）

| 模块（C oracle 区，0db8d97 基线行） | Rust 落点 | 说明 |
|---|---|---|
| `state`（g_vseat/g_binds/g_exec_*/g_random/aux/缓冲，zd_sv.c:663-776、572-592） | `state.rs`（新，12 处登记 unsafe） | 全部引擎静态迁为 Rust static（`Raw<T>` 裸访问器，语义与 C static 读写等价）；`g_vseat` 8 字段、`g_binds[16]`、exec 全套缓冲/区域表/锁/通知页、`g_guest_sigacts[65]`、`g_timer_ids[64]`、`g_random`、auxv 快照、用户 argv 预拷贝缓冲（`EXEC_USER_ARGV/ENV/BUF`） |
| `tramp`（gate 汇编 599-650、`zdsv_jump_raw`/`zdsv_exec_trampoline` 777-928、gate6/gate5 929-937） | `tramp.rs`（新，`core::arch::global_asm!`） | 汇编与 C `__asm__` 逐指令一致（`zdsv_gate_start`/`zdsv_gate_sigreturn`/`zdsv_gate_end_sym`/`zdsv_jump_raw`/`zdsv_exec_trampoline`）；混合构建由 C 提供同名符号（本模块仅 pure 构建编译） |
| `stats`（1144-1225） | `stats.rs`（新，零 unsafe） | `stats_emit` 逐字段/命名 syscall 序列与 C `named[]`（31 项）同序同值；仅原进程输出（`g_stats_pid` 比较） |
| `identity`（4907-5086） | `identity.rs`（新，零 unsafe） | `zero_guest_u32`/`getresx`/`fixup_stat_result`（newfstatat/statx uid/gid 清零，偏移探针核验 24/28/20/24）/`validate_setgroups`（>65536 EINVAL）/`validate_capset`（NULL no-op）/`fd_is_unix`/`getsockopt`（SO_PEERCRED ucred uid@4 起清零）/`fstat_guest`（seat fd 虚拟 tty 身份先行） |
| `unixsock`（6965-7243） | `unixsock.rs`（新，零 unsafe） | `msghdr_iov_total`（16 项 iovec 批读、UIO_MAXIOV=1024）/`translate_unix_sockaddr`（bind=稳定宿主路径、connect/send=O_PATH pin + 8 次重试）/`stored_to_guest`/`rewrite_local`/`copy_addr_to_guest`/`copy_link_fallback`（symlinkat 兜底 + pread/pwrite 逐块复制 + fchmodat + 失败 unlink） |
| `fastpath`（7364-7517） | `fastpath.rs`（新，零 unsafe） | `fast_simple_rel`（规范路径判定 + 最长 bind 前缀）/`fast_open_simple`/`fast_stat_simple`/`fast_readlink_simple`（openat2 BENEATH\|NO_SYMLINKS\|NO_MAGICLINKS\|NO_XDEV 预检，任何失败回退全解析器） |
| `close_range_skip_internal`（7245-7309）+ `getdents64_filter`（7311-7362） | `dispatch.rs`（真实执行版；M2 的 util.rs 决策模型保留供差分） | UNSHARE 预触发 + 内部 fd 分段 + dirent64 过滤（`d_reclen`/`d_name` 带界裸视图，布局探针核验） |
| `dispatch`：`handle_syscall`（7519-9795） | `dispatch.rs`（3,666 行，主体零 unsafe） | **全部分支迁移，未留 C 主 switch**：fake-root identity 族、getdents64/close/dup/dup2*/dup3/fstat(seat 虚拟 stat)/ioctl/setsid/read/readv/write/writev/fcntl/close_range/exit(_group)（notify+stats）/timer_create/delete（`g_timer_ids` 登记）/clone3 ENOSYS/clone(CLONE_VFORK) vfork 模拟/sendto/sendmsg/sendmmsg（fd→socket→vlen 钳制核序）/bind/connect/getsockname/getpeername/recvfrom/recvmsg/recvmmsg（引擎 mmap 暂存区 + orig name/cap 表）/accept(4)（accept 后地址写回失败不关 fd）/statfs/inotify_add_watch/openat2（IN_ROOT/BENEATH/NO_XDEV/CACHED=EAGAIN/excl EEXIST）/truncate+xattr 路径族/fd 元数据族（fstatfs/fchmod/fchown/ftruncate/fsetxattr/fremovexattr，受保护路径 EACCES）/open_tree/io_uring*/pidfd_getfd ENOSYS/vseat ppoll/epoll P0 钩子/临时 sigset 清洗族（rt_sigsuspend/rt_sigtimedwait/ppoll/pselect6/epoll_pwait(2)/io_pgetevents，SIGSYS 位剥离 + 各自转发形状）/rt_sigprocmask（先验后写 oldset + uc_sigmask 同步）/execve/execveat（exec 锁、用户 argv/envp 预拷贝、AT_EMPTY_PATH/memfd、spawn_child fd 保障、do_execve_fd、成功 trampoline/sigmask 清洗、pending stack）/rt_sigaction（SIGSYS 虚拟处置 + 其余登记）/unlinkat/mkdirat/mknodat/fchmodat/fchmodat2/fchownat/utimensat（fd-only/AT_EMPTY_PATH/解析循环/宿主转发）/symlinkat/renameat(2)/linkat（AT_EMPTY_PATH + follow_old pin + copy_link_fallback）/fchdir/chdir（logical cwd + getcwd 优先）/getcwd（ENOSYS 回退逻辑 cwd）/openat/newfstatat/readlinkat/statx/faccessat(2)（empty_fd_op、vseat tty 契约、proc-fd 视图、热路径、解析循环 + magic link/虚拟 readlink + identity fixup）/set_robust_list（24B 校验 no-op） |
| `signal`（9797-9980） | `signal.rs`（新，3 处登记 unsafe） | `sigsys_handler`（uc_sigmask 清位、exec kill_owner SI_TKILL 线程退出、SECCOMP 判定、gate 内 IP fail-closed、stats、rt_sigreturn 帧清洗 @sp+128+40）、`dispatch_guest_sigsys`（SIG_IGN/默认终止重升/SA_RESETHAND/sa_mask 应用/SA_SIGINFO 双形态调用）、`sigreturn_fail_closed` |
| `filter`（9982-10131） | `filter.rs`（新，零 unsafe） | seccomp BPF：4GB gate 段放行块、trapped 表 **85 项**（与 C aarch64 口径一致：含 io_pgetevents/setsid，无 vfork/dup2）、identity 19 项（仅 FAKE_ROOT）、clone+CLONE_VFORK JSET 条件、arch 失配/上限 KILL_PROCESS、PR_SET_NO_NEW_PRIVS+PR_SET_SECCOMP 经 gate6 |
| `init`（10134-10310） | `init.rs`（新，7 处登记 unsafe） | `zdsv_init`：env 解析（STATS/FAKE_ROOT）、auxv 快照（getauxval FFI）、random（AT_RANDOM）、rootfs realpath+claim、cwd 锚定/fchdir、ZD_SV_BINDS 解析（歧义拒绝/重复拒绝/kind 标注）、/proc/self/exe seeding、SIGSYS 解阻塞、`snapshot_base_maps`、`vseat_init`、raw `rt_sigaction`（SA_SIGINFO\|SA_RESTART\|SA_NODEFER，arm64 无需 restorer）、`install_filter`；失败 `_exit(127)` 等价 exit_group(127)；纯 Rust 构建经 `.init_array` 静态登记构造器 |

**调用链核对**：SIGSYS trap → `sigsys_handler`（Rust）→ `handle_syscall`（Rust dispatch）→ 全部族 Rust 实现（identity/unixsock/fastpath/vseat/resolve/exec/policy）；初始化 → `zdsv_init`（Rust，.init_array）→ `install_filter`（Rust BPF）；引擎内 syscall 一律经 gate6（tramp 汇编）。混合构建下以上新模块不链接（C dispatch 仍为被测路径，对象未引用不拉入）；纯 Rust 构建下为唯一实现。

### 2.1 oracle 处理

- `zd_sv.c` **零改动**（本单未再改名任何 oracle 函数）：剩余模块原本就是 C 静态实现，纯 Rust 构建不编译该文件；C oracle 臂（`ZD_ENGINE_IMPL=oracle`）仍可直接编译 `zd_sv.c`（真机 gate 133,720 B / 标识 `oracle-c`）。`zd_vseat_seat.h` 契约头未动。
- C glue 的 `zd_c_*`（76 项）在纯 Rust 构建由 `pure.rs` 同签名 Rust 实现（feature=`pure` 且 Android 编译）；ABI 常量表 `zd_c_abi_const`/`zd_c_exec_abi_const`/`zd_c_vabi_const` 分别回比 `abi::ABI_EXPECT`(44)/`exec_abi::EXEC_ABI_EXPECT`(162)/`vseat_abi::VSEAT_ABI_EXPECT`(212)。**口径**：混合构建下自检对照真实 C 头文件值（M3/M4/M4.5 真机已过）；纯 Rust 构建下两侧同源（探针提取），自检为接线一致性检查——C 头文件真值的交叉验证由本轮 M5 真机 C oracle 臂与 Rust 臂行为读数对照承担（§5，已通过）。

## 3. 纯 Rust `libzd_sv.so` 构建入口与证明

- **唯一官方入口**：`tools/zd-sv/build-proto.sh` 改为 cargo cdylib（`--features ffi,pure`，NDK clang 作 linker，`-Wl,-z,max-page-size=16384`，`-Wl,--no-as-needed -lc -Wl,--as-needed` 显式保留 `DT_NEEDED libc.so`），不再编译/链接 `zd_sv.c`；`zd_sv_launch` 仍为 C 编译（该文件本就是 C 产物入口，未在本单范围）。
- 探针构建：`build-probe.sh` 新增 `ZD_ENGINE_IMPL=hybrid|pure|oracle`（默认 hybrid 保持 M3-M4.5 可复现；`pure` 为 M5 官方候选路径；`oracle` 等价三选择器 c）。pure 模式 arm64 `libzd_sv.so` 直接安装 cdylib 产物，**不编译任何 C 对象**；x86_64 恒为 C oracle（历史探针口径）。
- **本轮真机 gate 实测纯 Rust cdylib**（`ZD_ENGINE_IMPL=pure`）：**943,392 B**，SHA-256 `53681f137edf3d25c7ede413472e781f1687e9f8f4d0ad3b8510f12ccd3c9313`，4 LOAD `p_align=0x4000`，`DT_NEEDED libc.so`；`llvm-nm -D`：`zd_c_*` 76 项 + `zd_rs_*` 72 项（含 `zd_rs_engine_impl_id`/`zd_rs_engine_selfcheck`）+ `sigsys_handler` + `rust_eh_personality`；`_oracle_c` 符号 **0**；标识串 `ZD_ENGINE_IMPL=rust-m5`（另有 M3/M4/M4.5 三标识）；`.init_array` 8 字节（zdsv_init）。`tools/zd-sv/build-proto.sh` 独立重建同 SHA（无悄悄替换）。导出面差异（如实记录）：C 版 `nm -D` 导出 `T zdsv_gate_end_sym`；纯 Rust 构建该符号为 local（rustc cdylib version script 按 `#[no_mangle]` 项导出，asm 符号不在列）——功能等价（gate 地址全部经 `zd_c_addr_gate_start/end` 内部获取，LD_PRELOAD/seccomp 链不依赖该动态符号）。
- C oracle 臂探针构建实测：`libzd_sv.so` 133,720 B / SHA-256 `53987072644c5309026a6a8875707fa1d628ac5023c432c2c0f5dbc7c368765f` / 三处 `oracle-c` / `ZD_RS_EXPORTED_SYMBOLS=0`。
- **检查点 B 真机 gate 暴露并修复的纯 Rust 缺陷**（未改 gate 标记/删测试/改 oracle）：
  1. `build-probe.sh` / `build-proto.sh`：pure cdylib 缺 `DT_NEEDED libc.so`，bionic `.init_array` 早于 `environ` 初始化，`getenv("ZD_SV_ROOT")` 恒 NULL → 显式 `-Wl,--no-as-needed -lc -Wl,--as-needed`；
  2. `pure.rs::zd_c_addr_gate_start/end/exec_trampoline`：用 `&fn_item as *const _` 取到 ZST 函数项地址 1（非符号地址），`install_filter` 判 gate 范围失败 → 改为函数项直转裸指针与 `core::ptr::addr_of!`；
  3. `pure.rs::zd_c_zfd_alive`：`sys::zfd_alive` ↔ `zd_c_zfd_alive` 无限递归 → 直接 `gate6(fcntl F_GETFD)`；
  4. `filter.rs::install_filter`：BPF 跳转回填索引 off-by-one（`arch_jeq`/`gate_hi_jeq`/`gate_lo_jge` 指向 LD 而非 JEQ，`normal_ld_nr` 指向 RET 而非 LD NR），导致绝大多数 syscall 被 ALLOW 而不翻译、vseat 全错 → 与 C `install_filter` 索引口径对齐；
  5. `unixsock.rs`：3 处 `&content[..len + 1]` 越界切片（含 NUL 结尾）触发 Rust panic → 改为从原缓冲含 NUL 复制并修正长度计算；
  6. `dispatch.rs::at_meta_dispatch`：`NR_FCHMODAT` 漏设 `follow=true`（C 默认 1），glibc `fchmodat2` ENOSYS 回退的 `/proc/self/fd/N` 路径被误判 `ro=1` → EACCES，导致 `smoke-install.sh` 的 `dpkg-deb --extract` 失败 → 补 `NR_FCHMODAT => true`；
  7. 运维性调整：`run-probe.sh` 轮询上限 900s→1800s（不改任何 gate 标记/测试/oracle）；`.tmp-build/device_gate.sh` 两臂显式 `ZD_ENGINE_IMPL=pure|oracle`、run-probe 段取消全局 `MSYS_NO_PATHCONV`、先装探针再解包 rootfs、python3/python 回退、新鲜输出目录。

## 4. 测试/门禁（已执行）

- `cargo test --offline --locked`（host）：**50 passed / 0 failed**（M3 20 + M4 5 + M4.5 7 + M5 18）。
- `cargo check --all-targets --features ffi|ffi,pure --target aarch64-linux-android --offline --locked`：两配置 PASS；pure/oracle 构建复现见 §3 与 §5。
- `check-unsafe.py` **PASS**（597 处 / 458 带 SAFETY；ALLOWED_PREFIXES 24 个：新增 `state.rs`(12)/`dispatch.rs`(5)/`init.rs`(7)/`pure.rs`(61)/`tramp.rs`(1)/`signal.rs`(3)，`sys.rs` 205→216）；`check-security-gates.py` PASS；`check-purity-and-deps.py` PASS；`jni_bridge_manifest.py --check` 88 项 PASS；`check-declarations.sh` `files=46` PASS；`git diff --check` PASS。
- **门禁覆盖说明**：`check-security-gates.py` 校验 QA `vseatqa` jniLibs 集合与无 PTY/prootExec 导出，但**不校验 QA `libzd_sv.so` 与 `PROVENANCE.md` 的 SHA 一致性**；本单以 `PROVENANCE.md` §4 的字节数/SHA-256 与真机 gate 库/官方构建入口三方逐字节同 SHA 作为证据。
- **NOT_RUN（如实）**：Kotlin/Gradle 单测与 `check_jni_signatures.py`（无 Kotlin/JNI 声明改动）；E4（任务单明令不做）。

## 5. 真机 M5 gate（PASS：AD3J023824001723，2027-01-01 11:44–11:56 +0800）

- 设备恢复证据：`adb devices -l` 显示 `AD3J023824001723 device product:PGT-AN10 model:PGT_AN10 device:HNPGT transport_id:1`；rootfs `prep_rootfs.sh` SHA 校验 `da37be1d…41db` 通过并解包 800M 到探针 `files/rootfs`；HEAD `bae34970a6cce724260b7a68b3ea07dba499ba55`。
- 两臂显式引擎与构建标识（来自 `m5_build_pure.txt` / `m5_build_oracle.txt`）：
  - pure：`ZD_ENGINE_IMPL=pure ZD_RESOLVE_IMPL=rust ZD_EXEC_IMPL=rust ZD_VSEAT_IMPL=rust`；库标识 `ZD_ENGINE_IMPL=rust-m5`；`ZD_RS_EXPORTED_SYMBOLS=72`、`ZD_ORACLE_C_SYMBOLS=0`、`ZD_C_GLUE_SYMBOLS=76`、`ZD_ENGINE_SELFCHECK_SYMBOL=1`；943,392 B / `53681f137edf3d25c7ede413472e781f1687e9f8f4d0ad3b8510f12ccd3c9313`。
  - oracle：`ZD_ENGINE_IMPL=oracle ZD_RESOLVE_IMPL=c ZD_EXEC_IMPL=c ZD_VSEAT_IMPL=c`；库标识三处 `oracle-c`；`ZD_RS_EXPORTED_SYMBOLS=0`；133,720 B / `53987072644c5309026a6a8875707fa1d628ac5023c432c2c0f5dbc7c368765f`。
- 两臂全量 `run-probe.sh` 读数（`m5_pure_app_result.txt` / `m5_oracle_app_result.txt`，SHA-256 `26ba44c647f1d3bd…836d` / `498295b863552435…59f7`）：
  - **vseat**：`ZD_VSEAT_CASE` **51/51 PASS**、`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`、`ZD_VSEAT_HOST_EXIT=0`、7/7 `ZD_VSEAT_T35A_*_HARD_GATE_OK`、4 类 `ZD_VSEAT_*_FAILS=0`、无 `ZD_VSEAT_FAIL:`/`ZD_VSEAT_ASSERT_FAIL`；与 M4.5 359 行规范化读数完全一致。
  - **M3/M4**：`PATH_OK 114`、`PATHFUZZ 950(503,142,211)`、`POLICY 98`、`EXEC_OK 44`（malformed 19）；exec/信号/三套件成功标记在位。
  - **固定硬门**：141 项标记，pure/oracle 缺失集合均为 **28 项**（M4.5 两臂共有的已知 node24/node26/VPATH 派生标记 + `ALL_EXIT_OK=1`），**0 新增缺失**；`ALL_EXIT_OK=0` 按既有环境项口径如实记录。
  - **compare**：`python3 tools/zd-sv/diff/m45-compare-readings.py <oracle> <pure>` → `M45_COMPARE_RESULT=OK`，规范化 vseat 读数 `c=359 rust=359 only_c=0 only_r=0`；两臂原始标记集合差异仅 PID/PGID/SID/耗时数值噪声（及 2 个裸行转录数字）。完整输出见 `tools/zd-sv/diff/evidence/m5_compare.txt`。
- 证据固化：`tools/zd-sv/diff/evidence/m5_{pure,oracle}_{app_result,run_probe}.txt`、`m5_build_{pure,oracle}.txt`、`m5_compare.txt`、`m5_library_evidence.txt`；`README.txt` 已更新；日志统一 LF。

## 6. QA 产物与 PROVENANCE

- **已替换**：`terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv.so` = gate 通过的 pure 库，**943,392 B / `53681f137edf3d25c7ede413472e781f1687e9f8f4d0ad3b8510f12ccd3c9313`**，与真机 gate 验证文件、官方 `tools/zd-sv/build-proto.sh` 重建产物三方逐字节同 SHA；4 LOAD `p_align=0x4000`、`ZD_ENGINE_IMPL=rust-m5`、`_oracle_c` 0。
- `PROVENANCE.md` §4 对应行已改为 `rust/zd_sv` 纯 Rust cdylib（`--features ffi,pure`，不编译 `zd_sv.c`），保留旧 C 版 133,312 B / `f66a21dcd70ded9189de47a4d71c4897b7846f60967bd338f96603bcd59e8f9c` 历史记录；其他 QA `.so` 与 PROVENANCE 其他行未动。

## 7. 清理与未做

- 设备侧清理（**已完成，2027-01-01 12:37 +0800**）：两臂 gate 完成后设备曾短暂离线（`adb devices -l` 空列表），于 12:37 恢复在线（`AD3J023824001723 device product:PGT-AN10 model:PGT_AN10 device:HNPGT transport_id:1`）。已执行并复核：
  - `adb -s AD3J023824001723 uninstall com.example.zdsvprobe` → `Success`（rc=0）；`pm path com.example.zdsvprobe` 无输出、`cmd package list packages | grep -i zdsvprobe` 无匹配。
  - `adb -s AD3J023824001723 shell 'rm -f /data/local/tmp/rootfs.tar /data/local/tmp/zd_oracle_probe.so /data/local/tmp/zd_pure_probe.so /data/local/tmp/zd_pure_dbg.so /data/local/tmp/zd_dbg_unix.sh /data/local/tmp/zd_dbg_chmod.sh /data/local/tmp/zd_dbg_fchmod.sh /data/local/tmp/zd_dbg_procfd.sh; rm -rf /data/local/tmp/zdsv-probe-stage'` → rc=0；复核以上路径均 `No such file or directory`，`/data/local/tmp` 仅余本单之前已存在的无关文件。
  - `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 原件保留（201,999,860 B，未删）。
- 本机 `.tmp-build` 保留（两臂最新 gate 产物、脚本、日志，不入库/提交）。
- 未做：M6 生产注入链定型、C 从生产 APK 构建移除、生产 `ENGINE_LEGACY` 切换、E4 重跑、契约冻结/tag/发版/用户验收（任务单边界外，冻结与发版需另行授权）；`libzd_sv_launch`（已是 Rust，本单不动）。
