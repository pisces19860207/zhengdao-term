DONE

# 虚径 P0-2 / ADD-P0-B `/proc` 路径语义实现报告（2026-12-29）

## 1. 基线、工作树与提交链

- 仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`
- 工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vpath-p0-proc`
- 分支：`feat/zd-vpath-p0-proc-20261229`
- 基线（P0-1 候选）：`a1e4ee3af342ef0d6426a2bf8958b6f25306c8fd`（`feat/zd-vpath-p0-identity-20261229`，未改动其原工作树）
- 生产对照基线：`origin/main` `0435f0968c46a895be4bbe637135ca269412e392`（`rust/proot/src/tracer.rs` 与基线无差异）
- 实现提交 H1：`5126ff460a7f2887e45ebd9c68b751180b1d240e`（`feat(zd-sv): add P0-2 proc self exe/cwd/root path semantics`）
- 最终 HEAD：本报告与候选契约所在的 docs 提交 H2（父提交为 `5126ff460a7f2887e45ebd9c68b751180b1d240e`；自引用 SHA 无法写入自身，最终值以 `git log -1` 为准）
- 提交链：`a1e4ee3` → `5126ff4`（实现+测试）→ H2（docs）
- 保护边界：未触碰主 checkout、`wt-zd-vpath-p0-identity`、`wt-zd-vpath-proot-audit`、其他 worktree、`proto/zd-sv`、`docs/ZD-SV-CONTRACT.md`；tag `accept/20261228/zd-sv-contract` 仍指向 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`；未 push、未合 main/proto、未建/移 tag、未冻结、未删除文件。
- 本单只做 P0-2；未做 P0-1 动态 UID/GID、P0-3 生产 launch/session/vPTY/E4、P0-4 argv-layout/libuv、P1-5 完整 `/proc` 白名单、`/proc/meminfo`、hostname、`/sys` 等。

### 改动文件与 SHA-256（H1 状态）

| 文件 | 改动 | SHA-256 |
|---|---|---|
| `tools/zd-sv/zd_sv.c` | 新增虚拟 proc 链接、resolve 钩子、readlink 处理器、exe 捕获/提交、策略最小扩展 | `0BDC042916F685F39373DEA4A45F8CED62861185458914A35421F3E6EF8BDDD6` |
| `tools/zd-sv/smoke-proc.c` | 新增自写 C helper（53 checks） | `6304DB2DB58A7C1B7A775F5D5D24B634D9262FC6A7D28A8B261CA383C5969B49` |
| `tools/zd-sv/smoke-paths.sh` | 9e 由“拒绝 cwd”改为正向校验 `/proc/self/cwd == getcwd()` | `86DD50B7C491EE84B5C0449FBB407A1F9C28271A7F8CC6BA765FE6BD64DAFCA5` |
| `tools/zd-sv/smoke-policy.sh` | 移除 `/proc/self/exe` 拒绝项，改为正向语义检查 | `E01F4B41944F5215508E56B4E492A8BA0DC62D670BF5C32CB24105AA9034541E` |
| `tools/zd-sv/probe/build-probe.sh` | 构建/哈希 `zd_sv_proc_test` | `FB34EF2996A42503DD626B42734F5783A202ACABD49D8B63100D3659542FE098` |
| `tools/zd-sv/probe/run-probe.sh` | 部署/校验 helper、固定 marker 增加 P0-2、阈值 `CHECKS>=53` | `C6401217A09181FD30F3009AC46EBE58205CDEF8EC47D9A67C09BE6623B54C18` |
| `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java` | 非 x86 分支追加 `PROC` helper 调用 | `A6FF76DE4A4E07AE0DAAA2D3EDC9547A069E23D6A2586C5095B2BFDD445EFCB9` |

H1 diff 统计：`7 files changed, 901 insertions(+), 19 deletions(-)`，含新建 `tools/zd-sv/smoke-proc.c`。

## 2. 实现摘要（file:line）

1. **状态与初始化**：`g_guest_exe` BSS 状态（`zd_sv.c:587`）；`g_exec_exe_host/g_exec_exe_guest` 执行期 scratch（`590-592`）。构造函数在 bind 解析后读取宿主 `/proc/self/exe`，仅当该路径可经 `host_path_to_guest()` 映射进 guest rootfs/binds 时才 seed（`7484-7499`）；否则留空 fail-closed。
2. **exec 期间捕获与提交**：`capture_exec_guest_path()`（`1734-1807`）在 `do_execve_fd` 仍持有 fd 时从 `/proc/self/fd/<fd>` 解析宿主路径并映射回 guest 路径，使用 BSS scratch（避免在 vfork/posix_spawn 子进程小栈上新增 KB 级栈数组）；`guest_path` 回退排除 `/proc/` 与 `/dev/fd` 前缀（`1800-1804`）。成功 exec 映射后提交 `g_guest_exe`（`4218`），调用点 `4074`。
3. **虚拟链接目标**：声明 `579`，定义 `proc_virtual_link_target_at()`（`2018-2092`）。只识别本进程：
   - `/proc/<own-pid>/{exe,cwd,root}`
   - `/proc/<own-pid>/task/<own-tid>/{exe,cwd,root}`（`/proc/thread-self` 经宿主解析后落到此形态）
   - `/proc/<own-pid>/fd/exe`（`/dev/fd/exe` 经 `/dev/fd -> /proc/self/fd` 的别名，仅 `exe`）
   - `root` 返回 `/`；`cwd` 返回 `cwd_to_guest_base()`（`2132-2138`，物理宿主 cwd 映回 guest，失败时回退追踪的 guest cwd，再回退 `/`）；`exe` 返回 `g_guest_exe`，缺失时 `-ENOENT`。
   - 其他 PID、同进程其他 tid、非 `exe/cwd/root` 虚拟子项识别后也 fail-closed `-ENOENT`（`2035-2058`），不回落宿主 readlink；未识别路径返回 0 走既有策略/宿主路径。
4. **符号链接解析重锚**：`resolve_abs_ex()` 的 final-follow（`1381`）与 intermediate-follow（`1467`）在调用宿主 `readlinkat` 前接虚拟链接，直接复用既有 `linkbuf`，后续按 guest 根/bind 边界继续规范化 `..`；因此 `/proc/self/cwd/../marker`、`/proc/self/root/...`、`execve("/proc/self/exe")` 都落到 guest 路径而非宿主 magic link。新增 `proc_virtual_readlink_try()`（`2098-2126`）在直接 readlink 处理器（`6895`）输出虚拟目标；调用点含 name 预筛与 `noinline`。
5. **buffer / 错误语义**：`proc_virtual_readlink_try()` 按 Linux 语义返回写入字节数（不补 NUL、不写尾部）；`ubufsz==0` 返回 `-EINVAL`（先于 NULL 判断）；`ubuf==NULL` 且 size>0 返回 `-EFAULT`；`zdsv_user_write()` 失败返回 `-EFAULT`；目标内部拷贝失败/容量不足返回 `-ENAMETOOLONG`；短缓冲不泄露截断前内容。直接 readlink/readlinkat 后续仍经过 `resolve_at`，坏指针/未知路径保持既有错误路径。
6. **策略最小扩展**：`proc_self_subpath_allowed()`（`1054-1100`）保留既有 `status/maps/comm/task/fd/<digits>` 与 `root`，新增 `exe/cwd` exact、own-tid 的 `task/<tid>/{exe,cwd,root}`、`fd/exe`。`/proc/self/mounts`、未知叶子、非 own-pid 等仍拒绝；未扩为完整 `/proc` 白名单。
7. **开关语义**：P0-2 语义不依赖 `ZD_SV_FAKE_ROOT`，默认 off（`-0` 类）与 fake 模式均生效；未改 P0-1 身份 fake/off 逻辑与既有失败语义。

## 3. 生产对照（`rust/proot/src/tracer.rs`，origin/main `0435f09`）

| 生产行为 | 生产位置 | 虚径 P0-2 对照 | 说明 |
|---|---|---|---|
| `/proc/self/exe`、`/proc/thread-self/exe`、own-pid `<pid>/exe`、`/dev/fd/exe` readlink 返回 guest exe | `2426-2490`（`handle_proc_readlink`） | `proc_virtual_link_target_at` + `proc_virtual_readlink_try` | 虚径额外经宿主解析 thread-self 为 own-pid/task/own-tid；返回 guest 路径，不返回 tracer/loader，不泄露宿主根 |
| `/proc/self/cwd`、`/proc/thread-self/cwd` 返回 guest cwd | `2444` 附近 | `cwd` 分支 + `cwd_to_guest_base()` | 物理 getcwd 映回 guest；失败回退追踪值 |
| `/proc/self/root`、`/proc/thread-self/root` 返回 guest root | `2446` 附近 | `root` 分支恒返回 `/` | 与生产 guest 根口径一致 |
| readlink 短缓冲截断；`bufsiz==0` EINVAL；NULL/坏指针 EFAULT | `2465-2485` 附近 | `2101-2125` | 不越界写、不写尾字节；NULL+0 优先 EINVAL |
| `execve("/proc/self/exe")` 等执行 guest 自身而非 tracer | `2498` 调用 `prepare_exec_from_tracee`，`2658-2663` 重解析 self/thread-self/own-pid exe | 既有 `resolve_abs_ex` 虚拟链接钩子 + `capture_exec_guest_path` | 实跑 self/thread-self/own-pid 自 exec 均回到 guest helper |
| 执行后记录 guest executable 路径 | `prepare_exec_from_tracee`（`2639` 起，约 `2756` 起 guest_exe） | `capture_exec_guest_path`（`1734`）→ 提交 `4218` | 虚径用 exec fd 的 host `/proc/self/fd` 路径映回 rootfs/binds |
| 其他 PID 的 exe/cwd/root | 生产按 pid 映射 | 明确 **未覆盖**：识别后 fail-closed `-ENOENT` | 不泄露宿主路径；列为未做项 |

未照搬生产代码；仅按行为/用例自写实现与测试。

## 4. 逐项行为—测试映射与证据（App 域 E3）

### 4.1 自写 helper `tools/zd-sv/smoke-proc.c`（53 checks）

| 行为面 | 测试名（均为 `PROC_OK`） | 代码范围 |
|---|---|---|
| self/thread-self/own-pid exe readlink 为 guest 路径、非空、非宿主 | `readlink_self_exe_nonempty`、`readlink_self_exe_is_deployed_guest_path`、`readlink_thread_self_exe`、`readlink_own_pid_exe` | `smoke-proc.c:214-224` |
| `/dev/fd/exe` 别名 | `readlink_dev_fd_exe` | `225-231` |
| open/stat `/proc/self/exe` 指向 guest ELF 同 inode | `open_self_exe_reads_guest_elf`、`stat_self_exe_same_guest_inode` | `233-245` |
| readlink 短/刚好/更大/0/坏指针/尾字节不泄露 | `readlink_short_buffer`、`readlink_exact_buffer`、`readlink_larger_buffer_no_nul_tail`、`readlink_bufsiz_zero_einval`、`readlink_null_buf_efault`、`readlink_bad_ptr_efault`、`readlink_null_zero_einval`、`readlink_short_buffer_tail_intact` | `247-300` |
| readlinkat（AT_FDCWD、dirfd、短缓冲、0、坏指针） | `readlinkat_at_fdcwd_self_exe`、`readlinkat_short_buffer_tail_intact`、`readlinkat_bufsiz_zero_einval`、`readlinkat_bad_ptr_efault`、`open_proc_self_dir_for_readlinkat`、`readlinkat_dirfd_self_exe`、`readlinkat_dirfd_self_root` | `303-340` |
| cwd/root readlink（self/thread-self/own-pid、dirfd） | `chdir_tmp`、`readlink_self_cwd_tmp`、`readlink_thread_self_cwd_tmp`、`readlink_own_pid_cwd_tmp`、`readlink_self_root`、`readlink_thread_self_root`、`readlink_own_pid_root`、`readlinkat_dirfd_self_cwd`、`realpath_self_cwd_dotdot_usr_lib` | `343-378` |
| `/proc/self/cwd/../marker` 重锚（self/thread-self/own-pid） | `setup_guest_marker`、`chdir_guest_sub`、`readlink_self_cwd_guest_sub`、`open_self_cwd_dotdot_marker`、`open_thread_self_cwd_dotdot_marker`、`open_own_pid_cwd_dotdot_marker` | `381-403` |
| `/proc/self/root/...` 重锚与逃逸钳制 | `open_self_root_guest_marker`、`open_thread_self_root_guest_marker`、`open_own_pid_root_guest_marker`、`open_self_root_etc_debian_version`、`open_self_root_dotdot_dotdot_clamped`、`realpath_self_root_debian_version`、`proc_self_root_host_abs_escaped_denied` | `405-459` |
| `cd /proc/self/root/usr && pwd -P` 等价 | `chdir_proc_self_root_usr_pwd_physical`（getcwd=`/usr` 且 `/proc/self/cwd`=`/usr`） | `461-472` |
| `/proc/self|thread-self|own-pid/exe` 自 exec 重启 guest helper（非宿主二进制） | `execve_proc_self_exe`、`execve_proc_thread-self_exe`、`execve_proc_own-pid_exe`（`run_reexec` 子进程打印标记并核对 argv/target） | `160-192`、`480-483` |
| 其他 PID、未知叶子、`mounts` 拒绝且不泄露 | `other_pid_exe_denied`、`unknown_proc_leaf_denied`、`proc_self_mounts_still_denied` | `486-500` |
| BusyBox / Node 生产依赖（rootfs 可用时实跑） | `busybox_readlink_proc_self_exe`（`/bin/busybox readlink /proc/self/exe` 期望实际 realpath `/usr/bin/busybox`）、`node_process_execpath`（`/usr/bin/node -p process.execPath`） | `502-537` |

汇总输出：`ZD_SV_PROC_P0_2_CHECKS=53`、`ZD_SV_PROC_P0_2_FAILS=0`；E3 运行中 `PROC_OK` 53 条全出，BusyBox 与 Node 均执行，无 `PROC_NOT_RUN`。

### 4.2 既有回归接线

- `build-probe.sh:180` 编译 `zd_sv_proc_test`，`226/232` 纳入产物列表/哈希。
- `run-probe.sh:95/126-127/157` 部署与校验 helper；`:191` 固定 marker 由 31 项增至 33 项（新增 `ZD_SV_PROC_P0_2_OK`、`ZD_SV_PROC_P0_2_FAILS=0`）并继续要求 `ALL_EXIT_OK=1`；`:211-215` 增加 `CHECKS>=53`；`:197` postinst 正则保留 `SMOKE_INSTALL_POSTINST_(OK|UNVERIFIED)`。
- `MainActivity.java:322` 在 arm64 分支调用 `runGuest("PROC", "/tmp/zd_sv_proc_test")`。
- 旧断言更新：`smoke-policy.sh:99-116` 正向校验 `/proc/self/exe`（guest 路径、无 rootfs/data 泄露、ELF 可读、root 为 `/`）；`smoke-paths.sh:1062-1080` 9e 正向校验 `/proc/self/cwd == getcwd()`。

## 5. 验证记录

### 5.1 静态门禁（H1，Git Bash）

- `bash tools/zd-sv/check-declarations.sh`：`ZD_SV_DECLARATIONS_OK files=29`，rc=0
- `bash -n tools/zd-sv/probe/build-probe.sh`：rc=0
- `bash -n tools/zd-sv/probe/run-probe.sh`：rc=0
- `python tools/check-security-gates.py`：通过（Manifest/原生产物/宿主机边界/密钥 CI），rc=0
- `git diff --check a1e4ee3af342ef0d6426a2bf8958b6f25306c8fd..HEAD`：rc=0
- 受保护 tag 复核：`accept/20261228/zd-sv-contract^{}` = `d5e7ffc61f38f2e9203e6618d4d31fc556782383`

### 5.2 官方 App 域探针 E3（H1 最终全量运行）

- 设备：`AD3J023824001723`，PGT-AN10，Android 17（SDK 37），`arm64-v8a`，`PAGE_SIZE=4096`
- 时间：输出目录 `zd_vpath_p0_proc_final_20261230_004947`；运行约 2026-12-30 00:49:56–00:53:52（本地 CST）；设备端查询时间 00:54:39 CST
- 新目录：`C:/Users/guoli/AppData/Local/Temp/zd_vpath_p0_proc_final_20261230_004947`（未复用旧目录，运行前 `am force-stop com.example.zdsvprobe`）
- 日志：`C:/Users/guoli/AppData/Local/Temp/zd_vpath_p0_proc_final_20261230_004947.log`
- 结果文件：`app_result.txt` 26,904 bytes，SHA-256 `49CAA513FB3DCF3366DAB7903DC6C79DE4C74703F5188D2008C8EA942631ADF7`
- 交付 APK：`zdsv-probe.apk` 418,497 bytes，SHA-256 `FFA552A5C81E65976B2F1F49866BDA79FC56203DE0751B82980B4CCDFF5E4A7B`
- 构建产物 SHA-256：
  - arm64 `libzd_sv.so` 110,640 bytes：`875360ea2ccad570cc397df48fb320114cb089c581aa839034730c2bf0cf1179`
  - x86_64 `libzd_sv.so` 5,840 bytes：`25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`
  - arm64 `zd_sv_proc_test` 440,264 bytes：`dfa0b680b225ad7f8cf141af9e48909da30d6220fd000032877b2f526ae1cb10`
  - x86_64 `zd_sv_proc_test` 439,792 bytes：`2fcc34687727310bb30948110eca52bf0e83d8473366e63c0483ccfa75d27851`（仅编译，未运行）
- 固定 marker：脚本要求 33 项 marker + `ALL_EXIT_OK=1` 共 34 项全部匹配；`SMOKE_INSTALL_POSTINST_UNVERIFIED` 出现（dpkg chroot 不受支持，属既有离线条件项，不是新回归）。
- 关键读数：
  - `PROBE_DONE=1`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`
  - P0-1 身份：`IDENTITY_CHECKS=66`、`ZD_SV_IDENTITY_FAKE_OK`、`IDENTITY_OFF_CHECKS=24`、`ZD_SV_IDENTITY_OFF_OK`、`ZD_SV_IDENTITY_OK`
  - P0-2：`ZD_SV_PROC_P0_2_CHECKS=53`、`ZD_SV_PROC_P0_2_FAILS=0`、`ZD_SV_PROC_P0_2_OK`（53 条 `PROC_OK`，BusyBox/Node 均通过，无 `PROC_NOT_RUN`）
  - 既有热路径：`HOTPATH_MT checks=960 fails=0`、`HOTPATH_ADV_CHECKS=1019`、`HOTPATH_ADV_FAILS=0`、`HOTPATH_ADV_OK`、`ZD_SV_HOTPATH_REGRESS_OK`
  - 既有路径/策略/执行：`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`EXEC_AT_RANDOM_FRESH_OK`、`NODE_OK v26.15.1 true`

### 5.3 单文件变异红绿

- 备份：`%TEMP%\zd_p0_proc_mutation_backup\zd_sv.c`，SHA-256 `0BDC042916F685F39373DEA4A45F8CED62861185458914A35421F3E6EF8BDDD6`
- 变异：仅改 `zd_sv.c` 中 `proc_virtual_link_target_at()` 的 exe 分支，将 `zscpy(out, cap, g_guest_exe)` 的目标改为 `"/bin/sh"`（单文件、单分支）。
- 变异后运行：全新输出目录 `C:/Users/guoli/AppData/Local/Temp/zd-p0-proc-mutation-red`，日志 `%TEMP%\zd-p0-proc-mutation-red.log`。
- 红灯：`ZD_SV_PROC_P0_2_CHECKS=53`、`ZD_SV_PROC_P0_2_FAILS=6`、`ALL_EXIT_OK=0`，缺少 `ZD_SV_PROC_P0_2_OK`；6 条失败为：
  - `readlink_self_exe_is_deployed_guest_path`（got `/bin/sh`）
  - `execve_proc_self_exe`（子进程报 `Illegal option --`，未回到 guest helper）
  - `execve_proc_thread-self_exe`
  - `execve_proc_own-pid_exe`
  - `busybox_readlink_proc_self_exe`（got `/bin/sh`，期望 `/usr/bin/busybox`）
  - `node_process_execpath`（got `/bin/sh`）
- 恢复：仅从 `%TEMP%` 备份还原该单文件，核对 SHA 回到 `0BDC...DD6`，更新文件 mtime 触发重编；未使用 `git checkout -- .` / `git reset --hard`。恢复后以 H1 提交并在全新目录重跑上述 5.2，全绿。

## 6. 未做 / 未验证（NOT_RUN）与残余风险

- **未做**：完整 `/proc` 白名单（P1-5）、其他 guest PID 的 exe/cwd/root、同进程其他 tid 的 task/<tid> 虚拟链接、`/proc/self/auxv`/`fdinfo`/`mounts`/`/proc/meminfo`/hostname/`/sys`、E4 生产接入与生产 launch/session/vPTY、动态 UID/GID、argv-layout/libuv；不宣称可替换 proot。
- **未验证**：`openat2(RESOLVE_IN_ROOT/RESOLVE_BENEATH)` 下 proc 虚拟链接专项行为（本次未新增专项用例；仍走既有 bind 边界，行为未实测）。
- **残余风险**：`g_guest_exe` 是路径字符串，不追踪执行文件被 rename/unlink 后的 `/proc/self/exe` 语义（例如 Linux 的 `" (deleted)"` 后缀），也不在文件被覆盖后回查 inode；非 own-pid / 未知 proc 叶子虽已 fail-closed，但属于明确未覆盖范围，生产若要完整 procfs 等价仍需独立工作包；x86_64 仅交叉编译未运行。
- **结论**：本单目标（P0-2 的 self/thread-self/own-pid exe、cwd、root 与 `/dev/fd/exe` 语义，含 readlink/readlinkat、exec 自重启、cwd/root 重锚、文件错误语义与生产依赖 BusyBox/Node 实跑）已在 App 域取得 E3 真机证据；未达到 E4，不构成生产准入或替换 proot 的依据。