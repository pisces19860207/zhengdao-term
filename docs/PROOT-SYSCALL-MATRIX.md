# PRoot syscall 对照矩阵与回归策略（P0 第 8/9 项、P5 第 29/31① 项）

本文件是 `rust/proot` tracer 的 syscall 处理真源。CI 门禁
`python3 tools/check-proot-matrix.py` 会校验：第一张表至少 40 条唯一 syscall；
每条都有回归夹具标记；所有 `PASS(...)` 标记都真实存在于 `tools/proot-fixtures/*.c`；
`unit(...)` 指向的 Rust 单测真实存在；集成标记在 `tools/proot-integration-test.sh` 中可达。

CI 实际执行：ubuntu x86_64 跑 `path`/`scratch`/`policy` 的宿主单测；
`proot-integration-arm64`（ARM64 Linux runner）跑 `cargo test --lib`（含 tracer 单测）
以及 `tools/proot-integration-test.sh` 全部真实 ptrace 行为夹具。

> **seccomp 快路径（2026-12-26）**：loader 在 guest 入口前安装 BPF，下表列出的需翻译/模拟 syscall 才陷入 tracer（`SECCOMP_RET_TRACE` 或 `openat` 的 `SECCOMP_RET_USER_NOTIF`），其余 syscall 由内核原生执行；tracer 在 `PTRACE_EVENT_SECCOMP` 复用本表同一套入口处理。BPF 把 `openat` 放在最前，其余陷入项用排序后的平衡比较树，普通放行 syscall 不再逐项线性扫描。`openat` 由双 supervisor 线程经 `user_notif` 按同一 `Rootfs::resolve_bytes` 规则翻译并注入 fd（优先 `ADDFD_FLAG_SEND` 合并注入+回复，旧内核回退两步；`O_PATH` 因内核 ADDFD 不接受 O_PATH fd 改走 `SECCOMP_RET_TRACE`）；worker 读取路径采用首块 256B、后续按上限一次读取并在跨页短读时续读的策略，保留真实 errno；`ioctl_notif` 对 `EINTR` 重试，receiver/worker 线程用 `pthread_sigmask` 屏蔽信号；`loader_tids` 锁异常 fail-closed 且只记一次日志；`NOTIF_RECV` 瞬态错误不退出；引入 worker 存活计数，最后一个 worker 退出（或一个都没起成）时 tracer fail-fast，避免 guest openat 永久挂起。`ADDFD_FLAG_SEND` 首次启用/回退会打日志，旧内核回退 errno 含 `ENOSYS`。listener 不可用时 `openat` 降级为 TRACE，seccomp 不可用或 `ZD_PROOT_NO_SECCOMP=1` 时回退全 ptrace。语义与失败边界不变。

## 1. tracer 已处理 syscall 对照表（aarch64 asm-generic 编号）

| syscall | nr | tracer 语义 | 回归夹具 |
|---|---:|---|---|
| `setxattr` | 5 | path1 按 guest 路径翻译；写入的是 rootfs 内文件 | `PASS(setxattr)`、`PASS(getxattr)` |
| `lsetxattr` | 6 | path1 翻译，不跟随末分量软链 | `PASS(lsetxattr)`、`PASS(lgetxattr)` |
| `getxattr` | 8 | path1 翻译；值缓冲区由内核直接写回 | `PASS(getxattr)` |
| `lgetxattr` | 9 | path1 翻译，不跟随末分量软链 | `PASS(lgetxattr)` |
| `listxattr` | 11 | path1 翻译；名字列表写回 guest 缓冲区 | `PASS(listxattr)` |
| `llistxattr` | 12 | path1 翻译，不跟随末分量软链 | `PASS(llistxattr)` |
| `removexattr` | 14 | path1 翻译 | `PASS(removexattr)` |
| `lremovexattr` | 15 | path1 翻译，不跟随末分量软链 | `PASS(lremovexattr)` |
| `getcwd` | 17 | 返回 guest 视图 cwd（宿主路径反查回 guest 路径） | `PASS(getcwd)`、`unit(path.rs::reverse_maps_host_to_guest)` |
| `inotify_add_watch` | 27 | path1 翻译，watch 落到 rootfs 真实文件；bind/软链别名目录 watch 的事件 `name` 仍为 guest 相对文件名 | `PASS(inotify_add_watch)`、`PASS(inotify_alias_name)` |
| `mknodat` | 33 | dirfd + 相对/绝对路径翻译（`AT_FDCWD` 用 `st.cwd`） | `PASS(mknodat)` |
| `mkdirat` | 34 | dirfd + 路径翻译 | `PASS(mkdirat)` |
| `unlinkat` | 35 | dirfd + 路径翻译；`AT_REMOVEDIR` 透传 flags | `PASS(unlinkat)` |
| `symlinkat` | 36 | 新链接路径翻译；软链目标原样保留 guest 目标 | `PASS(symlinkat)` |
| `linkat` | 37 | 源/目标路径均翻译；`--link2symlink` 下进入 `LinkFallback`：内核成功保持硬链，EPERM/EACCES/EXDEV/EROFS/ENOSYS/EOPNOTSUPP 回退为独立普通文件复制（跨文件系统 EXDEV 与已存在目标 EEXIST 由 CI 夹具验证） | `PASS(linkat)`、`integration(link2symlink)`、`unit(policy.rs::link_fallback_covers_selinux_and_cross_mount_errors_only)`、`unit(tracer.rs::link_fallback_copies_regular_file_and_survives_source_unlink)` |
| `renameat` | 38 | old/new 两个路径与各自 dirfd 翻译 | `PASS(renameat)` |
| `statfs` | 43 | path1 翻译后取宿主文件系统信息 | `PASS(statfs)` |
| `truncate` | 45 | path1 翻译并按 guest 路径截断 | `PASS(truncate)` |
| `faccessat` | 48 | dirfd + 路径翻译（含 `AT_EACCESS` 等 flags 透传） | `PASS(faccessat)` |
| `faccessat2` | 439 | 同 `faccessat`，额外透传 flags | `PASS(faccessat2)` |
| `chdir` | 49 | 路径翻译后更新宿主 cwd，并记录 guest 视图 cwd | `PASS(chdir)`、`PASS(getcwd)` |
| `fchdir` | 50 | 依据 dirfd 反查 guest cwd；fd 必须位于 rootfs/bind 内 | `PASS(fchdir)`、`PASS(getcwd)` |
| `chroot` | 51 | 伪 root 下模拟成功（不改宿主 root）；非伪 root 透传 | `PASS(chroot)` |
| `fchmodat` | 53 | dirfd + 路径翻译；`AT_SYMLINK_NOFOLLOW` 透传 | `PASS(fchmodat)` |
| `fchmodat2` | 452 | dirfd + 路径翻译，flags 透传；内核未实现时保留 ENOSYS | `PASS(fchmodat2)` |
| `fchownat` | 54 | 伪 root 下模拟成功（不触及宿主文件属主） | `PASS(fchownat)` |
| `fchown` | 55 | 伪 root 下模拟成功（按 fd 语义不翻译路径） | `PASS(fchown)` |
| `openat` | 56 | dirfd + 路径翻译；`O_CREAT`/`O_EXCL` 等 flags 透传；`O_PATH` 命中时绕过 USER_NOTIF 走 TRACE | `PASS(openat)`、`PASS(openat_o_path)`、`unit(seccomp.rs::bpf_filter_rules_match_policy)`、`unit(seccomp.rs::seccomp_uapi_struct_sizes)`、`unit(seccomp.rs::addfd_send_fallback_covers_old_kernel_errnos)`、`unit(seccomp.rs::remote_cstring_reads_long_path_and_enforces_limit)` |
| `openat2` | 437 | dirfd + 路径翻译；`struct open_how` 原样透传 | `PASS(openat2)` |
| `readlinkat` | 78 | 入参路径翻译；退出时把宿主绝对目标反查为 guest 软链目标 | `PASS(readlinkat)`、`unit(path.rs::resolves_guest_absolute_symlink_inside_rootfs)` |
| `newfstatat` | 79 | dirfd + 路径翻译；伪 root 下 uid/gid 改写为 0 | `PASS(newfstatat)` |
| `fstat` | 80 | 伪 root 下退出时把 stat.uid/gid 改写为 0 | `PASS(fstat)` |
| `statx` | 291 | dirfd + 路径翻译；伪 root 下改写 `stx_uid/stx_gid` 为 0 | `PASS(statx)` |
| `utimensat` | 88 | dirfd + 路径翻译；`path==NULL` 时按 fd 语义不翻译 | `PASS(utimensat)` |
| `capset` | 91 | 伪 root 下模拟成功，避免 guest 能力探测因宿主 uid 失败 | `PASS(capset)` |
| `set_robust_list` | 99 | seccomp `RET_TRAP` 产生 SIGSYS 时模拟成功，推进 pc 并复位 `in_syscall`；其它被拦 syscall 模拟返回 ENOSYS 且同样复位 | `PASS(set_robust_list_sigsys_reset)`、`PASS(sigsys_other_enosys_reset)`、`unit(policy.rs::sigsys_emulation_matches_robust_list_success_and_enosys_fallback)` |
| `setregid` | 143 | 伪 root 下模拟成功 | `PASS(setregid)` |
| `setgid` | 144 | 伪 root 下模拟成功 | `PASS(setgid)` |
| `setreuid` | 145 | 伪 root 下模拟成功 | `PASS(setreuid)` |
| `setuid` | 146 | 伪 root 下模拟成功 | `PASS(setuid)` |
| `setresuid` | 147 | 伪 root 下模拟成功 | `PASS(setresuid)` |
| `getresuid` | 148 | 伪 root 下三个输出指针都写 0 | `PASS(getresuid)` |
| `setresgid` | 149 | 伪 root 下模拟成功 | `PASS(setresgid)` |
| `getresgid` | 150 | 伪 root 下三个输出指针都写 0 | `PASS(getresgid)` |
| `getgroups` | 158 | 伪 root 下只虚拟返回 gid 0（size=0 返回组数 1；size>0 写 guest 列表并返回 1；负 size→EINVAL，空/越界 list→EFAULT），不泄露宿主补充组 | `unit(tracer.rs::fake_root_getgroups_matches_zero_gid_contract)` |
| `setgroups` | 159 | 伪 root 下模拟成功 | `PASS(setgroups)` |
| `uname` | 160 | 伪 root 下退出成功时把 `struct utsname.nodename`（偏移 65、长 65）写为 guest 主机名（`ZD_GUEST_HOSTNAME`，默认 `zhengdao`）；`release/version/machine` 保留真实内核值 | `PASS(uname_nodename)` |
| `sethostname` | 161 | 伪 root 下模拟成功，不修改宿主 UTS；`/proc/sys/kernel/hostname` 由只读 bind 文件保持同源 | `PASS(sethostname)` |
| `setdomainname` | 162 | 伪 root 下模拟成功，不修改宿主 UTS | `PASS(setdomainname)` |
| `prctl` | 167 | 识别 loader 内部握手 `ZD_LOADER_MAGIC`（交付 scratch 地址），其余透传 | `integration(zd-dyn-echo)` |
| `getuid` | 174 | 伪 root 下返回 0 | `PASS(getuid)` |
| `geteuid` | 175 | 伪 root 下返回 0 | `PASS(geteuid)` |
| `getgid` | 176 | 伪 root 下返回 0 | `PASS(getgid)` |
| `getegid` | 177 | 伪 root 下返回 0 | `PASS(getegid)` |
| `bind` | 200 | AF_UNIX pathname sockaddr 翻译到 guest `/tmp/...` 实际路径；abstract/非 AF_UNIX 原样透传 | `PASS(bind)`、`PASS(connect)` |
| `connect` | 203 | AF_UNIX pathname sockaddr 翻译；与 `bind` 同一 guest 路径可达 | `PASS(connect)` |
| `getsockopt` | 209 | 伪 root 下 `SOL_SOCKET/SO_PEERCRED` 退出时把 uid/gid 改写为 0，pid 保留真实值 | `PASS(getsockopt_so_peercred)`、`integration(zd-dirfd)` |
| `clone` | 220 | 解析 x0 flags 区分 `CLONE_THREAD` 线程与 fork 子进程，继承/移交状态并登记 tracee | `PASS(fork_clone)`、`PASS(pthread_clone_threads)`、`integration(zd-thread)` |
| `execve` | 221 | 改写为宿主可执行文件/用户态 loader 启动，重建 guest argv/envp；失败 fail-closed | `PASS(execveat)`、`integration(zd-dyn-echo)`、`unit(tracer.rs::syscall_rewrite_failure_is_fail_closed_not_override)` |
| `renameat2` | 276 | old/new 路径翻译；`RENAME_NOREPLACE` 等 flags 透传 | `PASS(renameat2)` |
| `execveat` | 281 | dirfd/相对路径解析后复用 execve 改写路径；CI 用 `AT_FDCWD` + dirfd `/bin` 启动 busybox echo | `PASS(execveat)` |
| `clone3` | 435 | 显式 fail-closed：入口返回 `-ENOSYS`，让 libc/pthread 回退 `clone(2)` | `PASS(clone3)`、`unit(policy.rs::clone3_fails_closed_with_enosys_and_known_syscalls_pass_through_policy)`、`unit(tracer.rs::clone3_is_explicitly_unsupported_with_enosys)` |

## 2. 未覆盖 syscall 策略（fail-closed / 透传留痕）

- **显式 fail-closed**：`clone3(435)` 返回 `ENOSYS`（见 `rust/proot/src/policy.rs::unsupported_syscall_errno`），
  不把带结构体 flags 的 clone3 直接透传给宿主内核，避免 fork/clone 状态交接错位。
- **默认透传**：本表以外的 syscall 由宿主内核原样执行，tracer 不替换 syscall 号、不模拟返回值。
  这条策略适用于与 rootfs 路径/身份无关的纯计算、内存、网络、信号类调用；它**不**意味着
  新出现的“带路径或身份语义”的 syscall 可以自动安全透传。
- **新增 syscall 的合入门槛**：任何会影响 guest 可见路径、uid/gid、可执行映像或进程关系的新
  syscall，必须同时在 `tracer.rs` 增加处理、在本文件第一张表登记语义与夹具、并接入
  `tools/proot-integration-test.sh`。`tools/check-proot-matrix.py` 会检查表行数、夹具标记与
  关键高风险章节存在，防止“代码改了、矩阵没留痕”。
- **不静默降级**：翻译失败（`read_cstring` 无 NUL、路径越界、scratch 不可用等）由
  `skip_with_errno` / fail-closed 路径返回明确 errno，不允许带错误宿主路径继续执行。

## 3. 高风险路径与回归夹具

| 高风险路径 | 处理要点 | 回归夹具 / 单测 |
|---|---|---|
| fork / clone 状态交接（P0 第 9 项） | `PTRACE_O_TRACEFORK/VFORK/CLONE`；`CLONE_THREAD` 共享地址空间、线程独立 scratch 槽位；父/子事件竞争用 pending/`adopt_clone_state` 收敛 | `tools/proot-fixtures/thread_clone.c`（fork + 24 线程 × 80 轮 guest 路径翻译）；`scratch.rs::pick_free_slot_never_shares_a_slot_between_threads`、`pick_free_slot_reuses_only_own_slot_after_exec` |
| execve / execveat（P0 第 9 项） | 读取 guest 路径与 argv/envp，解析 ELF/PT_INTERP 后经用户态 loader 启动；`execveat` 复用 dirfd 解析；失败 fail-closed | 脚本 `[2/7]` 的 `exec /bin/cat`、动态 ELF `/opt/zd-dyn-echo`；`PASS(execveat)`；`tracer.rs::syscall_rewrite_failure_is_fail_closed_not_override` |
| link2symlink / linkat 降级（P0 第 9 项、P5 第 31①） | 内核硬链接成功不复制；EPERM/EACCES/EXDEV/EROFS/ENOSYS/EOPNOTSUPP 走 `link_fallback` 独立复制普通文件/重建软链，唯一临时名发布，EEXIST 不覆盖 | 脚本 `[6/7]` 跨 `/dev/shm` tmpfs 触发真实 EXDEV 回退 + 同文件系统硬链接 inode 保持；`policy.rs::link_fallback_covers_selinux_and_cross_mount_errors_only`；`tracer.rs::link_fallback_copies_regular_file_and_survives_source_unlink`、`link_fallback_recreates_symlink_source`、`link_fallback_leaves_no_temp_files_after_publish` |
| SO_PEERCRED 伪 root 改写（P5 第 31①） | `getsockopt(SOL_SOCKET, SO_PEERCRED)` 退出时仅改写 uid/gid 为 0，pid 不变；其它 getsockopt 不动 | `PASS(getsockopt_so_peercred)`（socketpair）与脚本 `[5/7]` 的 `zd-dirfd --peer`（`-0` 下输出 `peer_uid_gid=0:0`） |
| guest 身份与 `/proc` 白名单（G2） | `ZD_GUEST_HOSTNAME=zhengdao` 同步 `uname.nodename`、`/proc/sys/kernel/hostname`、`/etc/hostname`；`run/zd-proc/{hostname,meminfo}` 0444 生成并精确 bind 覆盖，`/proc/self`、`/proc/<pid>`、`/proc/net` 仍直通；`meminfo` 按 `clamp(host MemTotal/12, 512MiB, 1GiB)` 合成且 `SwapTotal=0` | 脚本 `[5b/7]` 的 `zdcap`（`hostname`/`proc_hostname`/`proc_mem_total_kb`）；`PASS(uname_nodename)`、`PASS(sethostname)`、`PASS(setdomainname)`、`PASS(proc_meminfo)`；`guest_identity.rs` 两个单测 + `runtime_launch.rs::prepare_launch_writes_profile_cache_and_plan` |
| inotify 别名事件路径（G4） | 目录 watch 经两个 bind 别名与 rootfs 软链别名指向同一宿主目录时，事件 `name` 仍是 guest 相对文件名，不泄露宿主路径 | `PASS(inotify_alias_name)`（目录 watch + `/mnt/inotify-a` bind + `/tmp/zdm/ino-work/linkdir` 软链写入校验） |
| PTY job control（G4） | Ctrl+C 经 PTY ISIG 只打断前台作业组；交互 shell 的 `jobs` 可列出后台作业；shell 退出时回收线程对同进程组后台残留执行进程组 SIGKILL | `rust/session/src/host.rs::interactive_ctrl_c_and_background_job_control_survive_pty`、`natural_exit_reaps_same_pgrp_background_child` |
| 跨页 `process_vm_readv/writev` | tracer 读 guest 字符串/写回结果时按页边界分段读取，跨不可读页保留已读前缀并返回 EFAULT，不静默截断 | ARM CI `cargo test --lib`：`tracer.rs::vm_read_keeps_partial_bytes_before_unreadable_page`、`read_cstring_terminated_at_last_byte_before_unreadable_page`、`read_cstring_crosses_two_readable_pages`、`read_cstring_without_nul_is_efault_not_silent_truncation`、`read_cstring_after_unmap_is_efault` |
| mmap 页大小 / scratch 布局 | scratch 槽位与最大参数字符串按宿主实际页大小计算；不假设 4K，16K 页设备同样成立 | `scratch.rs::max_arg_strlen_follows_page_size`、`slot_can_hold_one_max_arg_plus_paths_and_argv_table`、`slot_size_matches_actual_page_at_least_old_64k`（x86 与 ARM CI 都跑） |
| 路径边界（AT_FDCWD / dirfd / 长路径 / 非 NUL 结尾） | `AT_FDCWD` 用 `st.cwd`；dirfd 经 `/proc/<tid>/fd` readlink 反查并依赖 rootfs/bind 宿主路径规范化；>4096 字节返回 ENAMETOOLONG；无 NUL 返回 EFAULT | `PASS(openat)`/`PASS(readlinkat)` 等矩阵夹具 + 脚本 `[5/7]` 的 `zd-dirfd`（绝对/相对/软链 bind）；`path.rs::resolve_rejects_embedded_nul_and_overlong_paths`、`canonicalize_host_bytes_resolves_symlinked_root_and_keeps_missing`；`tracer.rs::read_arg_cstring_accepts_long_argv_beyond_path_max`、`read_cstring_without_nul_is_efault_not_silent_truncation` |
| SIGSYS / seccomp 模拟复位（P0 第 9 项） | Android App 域 seccomp `RET_TRAP` 触发 SIGSYS：`set_robust_list` 模拟成功并推进 pc；其它模拟 `-ENOSYS`；两种情况都清零 `in_syscall` 与 action，随后路径翻译必须恢复 | `tools/proot-fixtures/seccomp_reset.c`（真实安装 BPF 过滤器触发 `set_robust_list`/`getppid` SIGSYS，随后 `open("/data/target.txt")` 校验路径翻译） |
| seccomp-BPF / openat USER_NOTIF | `openat` 规则前置，其余陷入项平衡比较树；`O_PATH` 分流 TRACE；`ADDFD_FLAG_SEND` 合并注入+回复并保留旧内核回退；`loader_tids` 锁中毒 fail-closed、`NOTIF_RECV` 瞬态错误重试、`process_vm_readv` 保留 errno 并对 EINTR 重试 | `seccomp.rs::bpf_filter_rules_match_policy`（纯 Rust BPF 解释器覆盖 openat/O_PATH/prctl/getsockopt/全部陷入 syscall）、`seccomp_uapi_struct_sizes`；真机验证 `zd-notif-0/1`、O_PATH `fstat`、2000 次 openat 与 8 线程并发 |
| 递归 find/grep 偶发 EXDEV（P0 第 8 项） | 根因：旧实现用未规范化的 rootfs/bind 宿主路径前缀去匹配 `/proc/<tid>/fd` readlink 返回的规范路径，经软链路径（如 Android `/data/data`）传入时 dirfd 相对 syscall 被误判越界返回 EXDEV；修复为启动时 `canonicalize_host_bytes` 规范化 rootfs 与所有 bind | 脚本 `[7/7]`：rootfs 与 bind 都以软链别名传入，15 轮递归 `find` + `grep -R` 覆盖 12 个文件与软链，断言输出与无 EXDEV stderr；`path.rs::canonicalize_host_bytes_resolves_symlinked_root_and_keeps_missing` |
| 16 KB 页对齐与系统调用号 | `clone3` 等新 syscall 失败不清空寄存器；aarch64 syscall 号集中常量；`NR_CLONE3` 等策略在 `policy.rs` 跨宿主编译 | `PROVENANCE.md` 16 KB 门禁 + ARM CI 集成夹具；`policy.rs` 4 项单测在 Ubuntu x86 与 ARM64 均执行 |

## 4. 真机验收（设备可用时执行，不计入上述 CI 绿判定）

1. 安装新 release APK，确认 `libzd_proot.so` 启动正常；在 Hermes guest 内执行
   `for i in $(seq 1 20); do find /root /workspace -type f -exec grep -q . {} \; || break; done`，
   观察无 `EXDEV`、无卡死。
2. `hermes gateway status`、`hermes --version`、`hermes update` 以及 gateway 控制面连接，
   验收 `SO_PEERCRED` 伪 root 改写（`unsafe_control_peer` 不再因 uid 不一致拒绝）。
3. 在 `/sdcard` 或 `/root` 跨挂载点执行 `ln`，确认 `--link2symlink` 回退为独立普通文件复制；
   同文件系统 `ln` 仍保持 inode 相同。
4. 运行 P0 第 8 项压测（递归 find/grep 多轮）并记录无 EXDEV；结果补写回
   `docs/FEATURE-LEDGER.md` 第 8 项。