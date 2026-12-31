PARTIAL

# 证道终端虚径/虚席 Rust 化 M5（剩余 C 模块迁移 + 纯 Rust libzd_sv.so 候选）交付报告（2027-01-01）

> **本单状态：PARTIAL。** A 部分（剩余 C 模块 `state/tramp/stats/identity/unixsock/fastpath/dispatch/signal/filter/init` 全量 Rust 迁移 + 纯 Rust `libzd_sv.so` 构建入口 + 静态门禁）**已完成并提交**（检查点 A `a0be254`）；B 部分（真机 M5 gate：纯 Rust 臂与 C oracle 臂全量 `run-probe.sh` 对读数 → QA `libzd_sv.so` 替换 → PROVENANCE 同步）**未执行**——真机 AD3J023824001723 自本会话中期起持续离线（`adb devices` 空列表 ≥40 分钟，重启 adb server 无效），属外部阻塞。**QA `libzd_sv.so` 保持原 C 产物未动（133,312 B / `f66a21dc…`）**；未验证通过前不得替换（任务单 §二.2 口径）。恢复执行只需设备重新连接后运行 `.tmp-build/device_gate.sh`（预备脚本与两臂探针 APK 已就绪，见 §6）。
>
> **边界重申**：即使 B 部分通过，M5 DONE 也只代表剩余模块迁移 + 纯 Rust QA 候选可用；M6 生产注入链定型、C 从生产 APK 移除、生产 `ENGINE_LEGACY` 切换、E4 重跑均未做；**整体虚径/虚席 Rust 化未完成，生产仍 proot+内核 PTY、NO-GO**。未改 versionCode/versionName、`libzd_proot.so`/PINNED、生产/QA `libzd_jni.so`、E4、`0124a9f`；未 push/merge/tag。

## 0. 提交链与现场

- 分支 `feat/zd-vseat-rustify-phase5-20270101`（工作树 `wt-zd-vseat-rustify-phase5`），基线 `0db8d9799d76bc05d69303e7807eb047e6cb619b`（M4.5 HEAD）。
- 检查点 A 提交 `a0be25477a6c453290493b2452da5cb5917c83a9`（代码 + 门禁登记 + 构建入口；本报告与 XML 为检查点 B 提交）。旧树/旧提交全部只读。
- 未覆盖其他任务的未提交改动；工作树在报告提交后 clean。

## 1. 环境

- 本机：NDK r27.2.12479018、cargo（Rust stable，aarch64-linux-android target 已装）、python3.13（zstandard 可用）；构建配方与 M3-M4.5 一致（`--release --locked --offline -j 2`、16KB 页 RUSTFLAGS、Windows TMP 重定向 `.tmp-build`）。
- 设备：AD3J023824001723 **离线**（本会话中期起；`adb kill-server/start-server` 后仍空）。rootfs 资产 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`（201,999,860 B / `da37be1d…41db`）沿用，本机 SHA 校验脚本已内置于 `prep_rootfs.sh`。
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
| `dispatch`：`handle_syscall`（7519-9795） | `dispatch.rs`（3,667 行，主体零 unsafe） | **全部分支迁移，未留 C 主 switch**：fake-root identity 族、getdents64/close/dup/dup2*/dup3/fstat(seat 虚拟 stat)/ioctl/setsid/read/readv/write/writev/fcntl/close_range/exit(_group)（notify+stats）/timer_create/delete（`g_timer_ids` 登记）/clone3 ENOSYS/clone(CLONE_VFORK) vfork 模拟/sendto/sendmsg/sendmmsg（fd→socket→vlen 钳制核序）/bind/connect/getsockname/getpeername/recvfrom/recvmsg/recvmmsg（引擎 mmap 暂存区 + orig name/cap 表）/accept(4)（accept 后地址写回失败不关 fd）/statfs/inotify_add_watch/openat2（IN_ROOT/BENEATH/NO_XDEV/CACHED=EAGAIN/excl EEXIST）/truncate+xattr 路径族/fd 元数据族（fstatfs/fchmod/fchown/ftruncate/fsetxattr/fremovexattr，受保护路径 EACCES）/open_tree/io_uring*/pidfd_getfd ENOSYS/vseat ppoll/epoll P0 钩子/临时 sigset 清洗族（rt_sigsuspend/rt_sigtimedwait/ppoll/pselect6/epoll_pwait(2)/io_pgetevents，SIGSYS 位剥离 + 各自转发形状）/rt_sigprocmask（先验后写 oldset + uc_sigmask 同步）/execve/execveat（exec 锁、用户 argv/envp 预拷贝、AT_EMPTY_PATH/memfd、spawn_child fd 保障、do_execve_fd、成功 trampoline/sigmask 清洗、pending stack）/rt_sigaction（SIGSYS 虚拟处置 + 其余登记）/unlinkat/mkdirat/mknodat/fchmodat/fchmodat2/fchownat/utimensat（fd-only/AT_EMPTY_PATH/解析循环/宿主转发）/symlinkat/renameat(2)/linkat（AT_EMPTY_PATH + follow_old pin + copy_link_fallback）/fchdir/chdir（logical cwd + getcwd 优先）/getcwd（ENOSYS 回退逻辑 cwd）/openat/newfstatat/readlinkat/statx/faccessat(2)（empty_fd_op、vseat tty 契约、proc-fd 视图、热路径、解析循环 + magic link/虚拟 readlink + identity fixup）/set_robust_list（24B 校验 no-op） |
| `signal`（9797-9980） | `signal.rs`（新，3 处登记 unsafe） | `sigsys_handler`（uc_sigmask 清位、exec kill_owner SI_TKILL 线程退出、SECCOMP 判定、gate 内 IP fail-closed、stats、rt_sigreturn 帧清洗 @sp+128+40）、`dispatch_guest_sigsys`（SIG_IGN/默认终止重升/SA_RESETHAND/sa_mask 应用/SA_SIGINFO 双形态调用）、`sigreturn_fail_closed` |
| `filter`（9982-10131） | `filter.rs`（新，零 unsafe） | seccomp BPF：4GB gate 段放行块、trapped 表 **85 项**（与 C aarch64 口径一致：含 io_pgetevents/setsid，无 vfork/dup2）、identity 19 项（仅 FAKE_ROOT）、clone+CLONE_VFORK JSET 条件、arch 失配/上限 KILL_PROCESS、PR_SET_NO_NEW_PRIVS+PR_SET_SECCOMP 经 gate6 |
| `init`（10134-10310） | `init.rs`（新，7 处登记 unsafe） | `zdsv_init`：env 解析（STATS/FAKE_ROOT）、auxv 快照（getauxval FFI）、random（AT_RANDOM）、rootfs realpath+claim、cwd 锚定/fchdir、ZD_SV_BINDS 解析（歧义拒绝/重复拒绝/kind 标注）、/proc/self/exe seeding、SIGSYS 解阻塞、`snapshot_base_maps`、`vseat_init`、raw `rt_sigaction`（SA_SIGINFO\|SA_RESTART\|SA_NODEFER，arm64 无需 restorer）、`install_filter`；失败 `_exit(127)` 等价 exit_group(127)；纯 Rust 构建经 `.init_array` 静态登记构造器 |

**调用链核对**（任务单 §二 要求）：SIGSYS trap → `sigsys_handler`（Rust）→ `handle_syscall`（Rust dispatch）→ 全部族 Rust 实现（identity/unixsock/fastpath/vseat/resolve/exec/policy）；初始化 → `zdsv_init`（Rust，.init_array）→ `install_filter`（Rust BPF）；引擎内 syscall 一律经 gate6（tramp 汇编）。混合构建下以上新模块不链接（C dispatch 仍为被测路径，对象未引用不拉入）；纯 Rust 构建下为唯一实现。

### 2.1 oracle 处理

- `zd_sv.c` **零改动**（本单未再改名任何 oracle 函数）：剩余模块原本就是 C 静态实现，纯 Rust 构建不编译该文件；C oracle 臂（`ZD_ENGINE_IMPL=oracle`）仍可直接编译 `zd_sv.c`（本轮已实测构建通过，133,720 B / 标识 `oracle-c`）。`zd_vseat_seat.h` 契约头未动。
- C glue 的 `zd_c_*`（76 项）在纯 Rust 构建由 `pure.rs` 同签名 Rust 实现（feature=`pure` 且 Android 编译）；ABI 常量表 `zd_c_abi_const`/`zd_c_exec_abi_const`/`zd_c_vabi_const` 分别回比 `abi::ABI_EXPECT`(44)/`exec_abi::EXEC_ABI_EXPECT`(162)/`vseat_abi::VSEAT_ABI_EXPECT`(212)。**口径说明**：混合构建下该自检对照真实 C 头文件值（M3/M4/M4.5 真机已过）；纯 Rust 构建下两侧同源（探针提取），自检为接线一致性检查——C 头文件真值的交叉验证由 M5 真机 C oracle 臂与 Rust 臂行为读数对照承担（待 §5 执行）。

## 3. 纯 Rust `libzd_sv.so` 构建入口与证明（静态部分）

- **唯一官方入口**：`tools/zd-sv/build-proto.sh` 改为 cargo cdylib（`--features ffi,pure`，NDK clang 作 linker，`-Wl,-z,max-page-size=16384`），不再编译/链接 `zd_sv.c`；`zd_sv_launch` 仍为 C 编译（该文件本就是 C 产物入口，未在本单范围）。
- 探针构建：`build-probe.sh` 新增 `ZD_ENGINE_IMPL=hybrid|pure|oracle`（默认 hybrid 保持 M3-M4.5 可复现；`pure` 为 M5 官方候选路径；`oracle` 等价三选择器 c）。pure 模式 arm64 `libzd_sv.so` 直接安装 cdylib 产物，**不编译任何 C 对象**；x86_64 恒为 C oracle（历史探针口径）。
- 实测产物（本轮构建，检查点 A）：纯 Rust cdylib **935,648 B**，4 LOAD `p_align=0x4000`；`llvm-nm -D`：`zd_c_*` 76 项 + `zd_rs_*` 72 项（含 `zd_rs_engine_impl_id`/`zd_rs_engine_selfcheck`）+ `sigsys_handler` + `rust_eh_personality`；`_oracle_c` 符号 **0**；标识串 `ZD_ENGINE_IMPL=rust-m5`（另有 M3/M4/M4.5 三标识）；未定义符号仅 bionic（`getenv/realpath/getauxval/unsetenv/mem*/strlen/__cxa_*`）；`.init_array` 8 字节（zdsv_init）。**导出面差异（如实记录）**：C 版 `nm -D` 仅导出 `T zdsv_gate_end_sym`；纯 Rust 构建该符号为 local（rustc cdylib version script 按 `#[no_mangle]` 项导出，asm 符号不在列）——功能等价（gate 地址全部经 `zd_c_addr_gate_start/end` 内部获取，LD_PRELOAD/seccomp 链不依赖该动态符号），已在报告登记。
- 混合臂回归构建：`libzd_sv.a` 8,892,632 B（`b855eea5…9c41`）、链接 `lib.mixed.so` 1,400,184 B（M4.5 为 1,398,472 B；+1,712 B 来自 util/sys 小扩展），三标识串不变。
- host `cargo test --offline --locked`：**50 passed / 0 failed**（M3 20 + M4 新增 5 + M4.5 7 + M5 新增 18：state/stats/identity/unixsock/fastpath/dispatch/signal/filter/init 单测）；`cargo check --all-targets --target aarch64-linux-android`（ffi 与 ffi,pure 两配置）PASS。
- C oracle 臂探针构建实测：`libzd_sv.so` 133,720 B / 标识三处 `oracle-c` / `ZD_RS_EXPORTED_SYMBOLS=0`。

## 4. 测试/门禁（已执行）

- `cargo test`（host）50 passed；两套 aarch64 check PASS；三配置构建 PASS（§3）。
- `check-unsafe.py` **PASS**（599 处 / 460 带 SAFETY；ALLOWED_PREFIXES 24 个：新增 `state.rs`(12)/`dispatch.rs`(5)/`init.rs`(7)/`pure.rs`(63)/`tramp.rs`(1)/`signal.rs`(3)，`sys.rs` 205→216）；`check-security-gates.py` PASS；`check-purity-and-deps.py` PASS；`jni_bridge_manifest.py --check` 88 项 PASS；`check-declarations.sh` `files=46` PASS；`git diff --check` PASS。
- **NOT_RUN（如实）**：真机 M5 gate 全部项（§5）；Kotlin/Gradle 单测与 `check_jni_signatures.py`（无 Kotlin/JNI 声明改动）；E4（任务单明令不做）。

## 5. 真机 M5 gate（BLOCKED：设备离线）

- 阻塞：`adb devices` 空列表持续 ≥40 分钟（期间多次 `kill-server/start-server` 重试无效）；M4.5 会话（今日早些时候）同机可连，判定为物理连接/设备侧状态问题，非本仓可修复项。
- 预备就绪（`.tmp-build/`，未入库）：`probe-out-pure/zdsv-probe.apk`（纯 Rust 臂）与 `probe-out-oracle/zdsv-probe.apk`（C oracle 臂）两枚 APK；`prep_rootfs.sh`（pull→SHA 校验→zstandard 解压→push→run-as 解压）；`device_gate.sh`（两臂部署 + 全量 run-probe + `m45-compare-readings.py` 对照 + 硬门缺失集合 vs M4.5 基线比对）。
- 恢复执行步骤（设备上线后）：`bash .tmp-build/device_gate.sh`；通过判据（任务单 §三）：vseat 51/51 PASS、7/7 T35A HARD_GATE_OK、4 类 `ZD_VSEAT_*_FAILS=0`、`ZD_VSEAT_HOST_EXIT=0`、M4.5 359 行规范读数同读数；PATH_OK 114 / PATHFUZZ 950(503,142,211) / POLICY 98 / EXEC_OK 44(19)；硬门缺失集合 ≤ M4.5 两臂已知 28 项（node24/node26/VPATH 派生 + `ALL_EXIT_OK=1`）；`PROBE_DONE=1`。通过后：以 `ZD_ENGINE_IMPL=pure` 产物同 SHA 替换 QA `libzd_sv.so`、更新 `PROVENANCE.md` §4（旧 C 版 133,312 B / `f66a21dc…` 历史保留）、补记本报告 §5-§7 实测数据并改首行为 DONE。

## 6. QA 产物与 PROVENANCE

- **未动**：`terminal-core/src/vseatqa/jniLibs/arm64-v8a/libzd_sv.so` 保持 133,312 B / `f66a21dcd70ded9189de47a4d71c4897b7846f60967bd338f96603bcd59e8f9c`（git diff 为空）；`PROVENANCE.md` 未改。替换仅在 §5 gate 通过且入库 `.so` 与真机验证文件逐字节同 SHA 后进行。
- 纯 Rust QA 候选预期值（以 `ZD_ENGINE_IMPL=pure` 官方入口构建为准）：935,648 B / `PT_LOAD.p_align≥0x4000` / 相对 C 版 +802,336 B（含引擎全局态 BSS ~2.7MB 的 .bss 段不占文件体积，文件增量来自 Rust 代码与元数据）。

## 7. 清理与未做

- 本机 `.tmp-build` 保留（两臂探针 APK + 复跑脚本，供设备恢复后直接续跑；不入库）；设备侧无本单改动（未安装/未卸载任何东西——设备离线，M4.5 末已清理干净）。
- 未做：M5 真机 gate、QA 替换、PROVENANCE 同步（BLOCKED）；M6 生产注入链/C 移除/ENGINE_LEGACY 切换/E4 重跑/契约冻结（任务单边界外，冻结需另行授权）；`libzd_sv_launch`（已是 Rust，本单不动）。
