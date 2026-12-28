# zd_sv 原型：进程内系统调用虚拟化（第一方 · 仅验证）

> 状态：2026-12-27 落仓的可执行原型，2026-12-28 完成第三轮 review 修复（本地提交 `ec12e73`，真机 App 域全量探针通过）。**不进入 APK、不产出 `jniLibs`、不修改 `libzd_proot.so`、不改生产启动链**；用于验证 `SECCOMP_RET_TRAP + SIGSYS + 进程内 ELF exec` 这条路线。当前只存在于本地 `proto/zd-sv` 分支原型，未 push；`main`/`v0.2.7` 未改。

## 1. 命名与归属

- 项目内名称：**`zd_sv`**（Zhengdao Syscall Virtualizer，证道系统调用虚拟化原型）。
- 产物：`libzd_sv.so`（拦截与路径/ELF 虚拟化库）、`zd_sv_launch`（Android/bionic 启动器）；`smoke16.c` 为 16KB 页验证用的第一方 guest 源文件（非 `zd_sv` 本体，不打包 APK）；`smoke-mt.sh` 为非交互/非 PTY 并发 smoke；`smoke-exec.sh` 为 execve/execveat 收尾、多线程 exec、畸形 ELF 确定性回归与 2C-2 跨 exec 匿名映射/VmSize 稳定性回归；`smoke-gaps.sh` 为 2A 能力/边界回归（cwd/statfs/openat2/inotify/AF_UNIX/硬链兜底）；`smoke-install.sh` 为离线安装场景回归（dpkg/npm/uv/python/node/apt）；`smoke-paths.sh` 为 2C-1 相对路径越根钳制回归（AT_FDCWD/dirfd/chdir/fchdir/symlink/statfs/inotify/AF_UNIX/openat2）；`smoke-pathfuzz.sh` 为 2C 收尾的覆盖率驱动路径逃逸 fuzz（宿主哨兵、相对/绝对/dirfd/symlink/bind、truncate/xattr/AF_UNIX 发送、open_tree/io_uring 绕过面）；`smoke-policy.sh` 为 2C-3 `/proc`/`/sys` 暴露面收敛与只读回归（50 项白名单/隐藏/写拒绝断言）；`smoke-signals.c` 为 C 级信号掩码/`sa_mask` 回归；`smoke-userptr.c` 为坏指针 `EFAULT`/页尾有效字符串回归；`bench-zd-sv.sh`/`bench_summary.py` 为第 3 步 App 域基准驱动与汇总（复用 `tools/proot-fixtures/bench_proot.c` 7 场景夹具，探针 APK 临时打包静态 bench）；`probe/` 为真机 App 域验证探针源码与脚本（仅测试用，APK 二进制不入仓）。
- 环境变量统一用 `ZD_SV_*` 前缀：`ZD_SV_ROOT`（guest rootfs）、`ZD_SV_BINDS`（逗号分隔的 `guest=host` 绑定；init 对 root/bind host 做 `realpath` 规范化并处理尾斜杠）、`LD_PRELOAD` 仅作为原型注入通道。
- 所有源码文件带独立开发声明；许可沿用仓库根 `LICENSE`（第一方专有，保留所有权利），`tools/**` 已在 `LICENSE` 覆盖范围内。

## 2. 路线与边界

与 PTrace/USER_NOTIF 的外部 tracer 路线不同：`zd_sv` 把程序本身放在同一进程内，由 seccomp-BPF 只拦截必须翻译的 syscall，让它在 **SIGSYS 处理器内**完成路径重写或进程内 ELF `execve`，然后直接 `rt_sigreturn` 回到用户态；不再依赖外部 tracer 进程、PTrace 停靠或 user-notif 线程。

当前原型状态（`tools/zd-sv/zd_sv.c`，截至 `ec12e73`）：

- 拦截 61 项路径/信号/exec/clone/事件/套接字/fd 生命周期相关 syscall（aarch64 口径）：`openat`、`openat2`、`newfstatat`、`readlinkat`、`statx`、`statfs`、`faccessat`、`faccessat2`、`unlinkat`、`mkdirat`、`mknodat`、`fchmodat`、`fchmodat2`、`fchownat`、`utimensat`、`symlinkat`、`renameat`、`renameat2`、`linkat`、`inotify_add_watch`、`bind`、`connect`、`getsockname`、`getpeername`、`recvfrom`、`recvmsg`、`accept`（内部转发 `accept4`）、`accept4`、`chdir`、`fchdir`、`getcwd`、`truncate`、`setxattr`、`lsetxattr`、`getxattr`、`lgetxattr`、`listxattr`、`llistxattr`、`removexattr`、`lremovexattr`、`sendto`、`sendmsg`、`sendmmsg`、`open_tree`（返回 `-ENOSYS`）、`io_uring_setup`（返回 `-ENOSYS`）、`execve`、`execveat`、`rt_sigaction`、`rt_sigprocmask`、`clone3`（返回 `-ENOSYS`）、`vfork`、`close`、`close_range`、`dup`、`dup3`、`fcntl`、`getdents64`、`exit`、`exit_group`、`timer_create`、`timer_delete`；另按 flags 条件 trap legacy `clone`（仅含 `CLONE_VFORK` 时）；`rt_sigreturn` 始终放行，`mprotect` 不拦截。
- 第三轮 review 收紧（§3.14）：路径/信号/`openat2` `how`/AF_UNIX sockaddr/msghdr/addrlen/`execve`/`execveat` argv/envp/`getcwd` 写回统一经 `process_vm_readv/writev` 安全拷贝，坏指针返回 `-EFAULT`，页尾有效字符串按页分块读取；`rt_sigprocmask` 以每线程内核掩码为真源并剔除 `SIGSYS`，`rt_sigaction` 转发前清除 `sa_mask` 中的 `SIGSYS`；AF_UNIX bind retained fd 与最后一个 socket fd 引用生命周期绑定；`getdents64` 过滤 `/proc/*/fd` 中 `>=900` 的内部 fd 目录项并拒绝内部 fd 调用；seccomp filter 架构不匹配返回 `SECCOMP_RET_KILL_PROCESS`（缺失定义退回 `KILL`）。
- 路径解析支持绝对路径、bind 前缀、逐组件 symlink、`.`/`..`、相对路径按 guest cwd/dirfd 解析并在 rootfs/bind 根处钳制；相对 `execve`/`execveat` 路径同样按 guest cwd/dirfd 解析；`getcwd` 按 ABI 返回含 NUL 的长度。rootfs 根路径在安装 seccomp 前用 `realpath` 规范化（例如 `/data/user/0/...` 与 `/data/data/...` 是同一目录），`getcwd` 结果按规范根剥离回 guest 路径；逻辑 guest cwd 取代 fallback，在外层 seccomp 拦截 `getcwd` 时仍能工作。启动器若从 rootfs 外启动（例如 App 进程 cwd `/`），`zdsv_init` 用 `fchdir(g_rootfd)` 将宿主 cwd 锚定到 rootfs，逻辑 cwd 为 `/`，相对路径 syscall 不再落到宿主根目录。
- 2C-1 相对路径越根钳制（2026-12-27）：
  - 所有带路径的 trap syscall（`openat`/`openat2`/`newfstatat`/`readlinkat`/`statx`/`faccessat*`/`unlinkat`/`mkdirat`/`mknodat`/`fchmodat*`/`fchownat`/`utimensat`/`symlinkat`/`renameat*`/`linkat`/`statfs`/`inotify_add_watch`/`bind`/`connect`/`chdir`/`fchdir`，以及 2C 收尾新增的 `truncate`/xattr 路径族）统一先按 `AT_FDCWD` 的 guest cwd 或 dirfd 反查出的 guest 目录拼成 guest 绝对路径，再走 `resolve_abs_ex` 逐组件 symlink 解析，`..` 在 rootfs/bind 根处钳制；相对路径不再直接透传给内核。
  - `fchdir` 加入 trap：校验 fd 在 rootfs/bind 内（否则 `-EXDEV`，已关闭 fd `-EBADF`），成功后同步 `g_guest_cwd`；`chdir` 也按同样方式钳制并同步。`getcwd` 处理与 `fd_to_guest_path` 共用根/bind 映射，宿主 cwd 不在 guest 内时回退逻辑 guest cwd，不泄漏宿主路径。
  - `AT_EMPTY_PATH` 的 fd 操作（`newfstatat`/`statx`/`faccessat2`/`fchmodat2`/`fchownat`/`utimensat`/`linkat` 空 oldpath）保持直接走 fd；AF_UNIX 相对 pathname 先解析成宿主路径再绑定/连接，`getsockname`/`getpeername` 回写为绝对 guest 路径（与原生保留相对字符串不同）。
  - 残余语义：`openat2` 相对路径的 `RESOLVE_BENEATH` 以 rootfs/bind 边界钳制，不按起始 dirfd 边界拒绝上跳；dirfd 通过 `/proc/self/fd` 反查路径，已 rename 的目录可能映射不准、已 unlink 的目录返回 `-EXDEV` 失败收敛；宿主 cwd 不在 rootfs/bind 时相对路径回退逻辑 guest cwd 而非真实宿主 cwd。
- 2C-2 guest 匿名映射跨 exec 回收（2026-12-27）：
  - `zdsv_init` 与首次真正 exec 前对宿主 `/proc/self/maps` 全量快照（`g_base_maps`，上限 512 项）并记录 `g_base_brk`；后续各轮及 fork 子进程复用基线。
  - 旧映像清理后，用 keep-set 保护新 main/interp、新栈、旧 guest 主栈、vfork 通知页、当前调用线程栈与 TLS 映射，再按 `/proc/self/maps` 回收所有不与基线/keep-set 重叠的无名与 `[anon:*]` 映射（循环上限 2048），并把 guest heap `brk` 收缩回基线；`[heap]` 只走 `brk` 复位，`[stack]`/`[vdso]`/`[vvar]`/`[sigpage]` 等命名映射不回收；基线快照缺失或溢出时 fail-closed 不回收任何映射。
  - 当前线程栈/TLS 保护修复了多线程 worker 线程内 fork+exec 被误 unmap 栈/TLS 导致的子进程 SIGSEGV 与主线程 exec 后 `uv` glibc 探测失败；上一代 TLS 与非主线程栈延后到下一次 exec 回收，映射数保持常数偏移、不再逐轮增长。
- 2A 能力与边界（2026-12-27）：
  - `statfs`：绝对 guest 路径按 rootfs/bind 解析为宿主路径后转发；`df`/`os.statvfs`/`shutil.disk_usage` 不再看到宿主 `/` 或宿主 `/tmp`。
  - `openat2`：绝对 guest 路径按 rootfs 解析；`RESOLVE_BENEATH` 遇绝对路径返回 `EXDEV`；`RESOLVE_NO_SYMLINKS` 拒绝中间/最终 symlink（`ELOOP`），`O_NOFOLLOW` 透传；其余 resolve 标志随原始 `open_how` 交给最终内核调用，未完整模拟跨挂载/魔链语义；相对路径仍由内核按 rootfs 内宿主 cwd/dirfd 解析。
  - `inotify_add_watch`：绝对 guest 路径按 rootfs 解析并遵循 `IN_DONT_FOLLOW`；相对路径按 rootfs 内 cwd 解析；`inotify_init1`/`inotify_rm_watch` 无路径直接放行。
  - AF_UNIX pathname：绝对 `bind`/`connect` 路径按 rootfs 解析为宿主路径后转发；`getsockname`/`getpeername` 将 rootfs 前缀回写为 guest 路径；相对/abstract/未命名地址与非 AF_UNIX 地址直接放行；2C 收尾已补 `sendto`/`sendmsg`/`sendmmsg` 目标 sockaddr 翻译，宿主路径须能放入 `sun_path`（108 字节），深层 guest socket 路径可能返回 `ENAMETOOLONG`。
  - 硬链兜底：`linkat` 在 App 域被 SELinux 拒绝（`EACCES`/`EPERM`）时回退复制；普通文件复制内容并保留 mode，符号链接重建为符号链接，目标已存在仍 `EEXIST`；硬链身份/inode/link count 与原生不同，不保留 xattrs/时间戳，特殊文件返回 `EPERM`；`AT_EMPTY_PATH` 与跨文件系统 `EXDEV` 不走复制兜底。
  - 2C-3 `/proc`、`/sys` 暴露面收敛（2026-12-27）：
    - `resolve_abs_ex` 在解析完成时按最终宿主路径执行白名单：`/proc` 仅允许 `/proc/self`、`/proc/thread-self`、调用者自身 pid 及其子项（但 `exe`/`mounts`/`mountinfo`/`mountstats`/`smaps`/`smaps_rollup`/`numa_maps`/`pagemap`/`mem`/`map_files` 在任何层级隐藏，返回 `-ENOENT`），以及 `/proc/cpuinfo`、`/proc/meminfo`、`/proc/stat`、`/proc/loadavg`；`/proc` 根目录、其他 pid、`/proc/version`、`/proc/sys/*`、`/proc/uptime` 等一律 `-ENOENT`。`/sys` 仅允许 `/sys/devices/system/cpu/online|present|possible`，其余目录枚举与文件全部 `-ENOENT`。
    - 受保护 bind 的解析结果通过出参标记为只读：写 flags 的 `openat`/`openat2`、`truncate`、写类 xattr、`unlinkat`/`mkdirat`/`mknodat`/`fchmodat*`/`fchownat`/`utimensat`/`symlinkat`/`renameat*`/`linkat` 统一返回 `-EACCES`；`chdir`/`fchdir` 不允许进入 `/proc`、`/sys`。策略检查只对最终落在 `/proc`/`/sys` bind 的路径生效，普通 rootfs 路径零额外 `/proc` 查询；拒绝时若解析过程临时打开了目录 fd 会先关闭。
    - 残余（§3.14 更新）：`/proc/self/cmdline`、`/proc/self/environ`、`/proc/self/cwd`、`/proc/self/auxv`、`/proc/self/fdinfo/*` 已按白名单拒绝；`/proc/self/maps`、`/proc/self/status`/`comm`/`task`/`root` 与 `/proc/self/fd/<guest fd>` 仍共享宿主 procfs，`/proc/self/attr/current` 显示 App 域；`/proc/self/fd` 目录枚举会过滤 >=900 的内部 fd，其他 fd 仍可枚举；完整隔离需合成 procfs/pid namespace，原型暂不具备。
- 进程内 `execve`/`execveat`：
  - `execveat` 支持绝对/相对（`AT_FDCWD` 与 dirfd）、`AT_EMPTY_PATH`（普通 fd 与 `O_PATH` fd）、`AT_SYMLINK_NOFOLLOW`；缺失路径返回 `ENOENT`、坏 fd 返回 `EBADF`、`NOFOLLOW` 遇 symlink 返回 `ELOOP`。
  - 两阶段 ELF 处理：`parse_elf_fd` 先完整校验 ELF 头/程序头/装载段/filesz<=memsz/offset 边界/对齐/`PT_INTERP`/`PT_PHDR`/entry 可执行/跨度上限（超过返回 `ENOMEM`，其余畸形返回 `ENOEXEC`）；`map_parsed_elf` 再按宿主页合并权限映射；`ET_EXEC` 用 `MAP_FIXED_NOREPLACE` 固定加载地址，`ET_DYN` 随机映射。
  - 旧映像收尾：在 unmap 前把 `guest_path`、过滤后的 envp、argv 快照到 512KB 静态缓冲；`terminate_other_threads` 扫描 `/proc/self/task`，向其他线程发线程定向 SIGSYS 让其执行单线程 `exit`；先映射 `ET_DYN` 主映像/解释器与带双侧 PROT_NONE guard page 的栈（防止 Android 17 上相邻匿名 VMA 合并后 `mprotect(PROT_EXEC)` 间歇 `EACCES`），再 unmap 旧 exec 区、按需映射 `ET_EXEC`，随后清理旧 guest 文件映射；旧栈通过 aarch64/x86_64 trampoline 延迟 `munmap`；unmap 后 `ET_EXEC` 建图失败无法回到旧 guest 时走 `exit_group(127)` 兜底。
  - 兼容 Debian glibc 的 `/lib/ld-linux-aarch64.so.1`、`/system/bin/linker64`、静态 ELF、静态非 PIE ELF；`#!` shebang 在进程内递归解析；新映像启动时拦截 `rt_sigaction(SIGSYS, ...)` 保留处理器；剥离 `LD_PRELOAD=` 避免新 linker 重新加载注入库。
  - `vfork`/`CLONE_VFORK` 仍按 B 方案模拟为私有 mm fork + 共享通知页 futex；补齐子进程早期错误路径也必须通知父进程，并修正父进程 `waitid` 返回值判断，避免缺失命令的 `subprocess`/`posix_spawn` 在子进程退出后永久等待。
- **Android App 域叠加 seccomp**（`untrusted_app` / `untrusted_app_34`，`Seccomp: 2; Seccomp_filters: 1`）：
  - 外来 trap（Android 自带策略触发的 SIGSYS）最终兜底返回 `-ENOSYS`，不再重发未知 syscall；`set_robust_list` 直接返回 0；`rt_sigprocmask` 自 §3.14 起直接读写当前线程内核掩码（剔除 SIGSYS 后返回 guest），并按 `uc_sigmask` 持久化 guest 设置，不再使用进程级影子掩码。
  - 处理器安装 `SA_NODEFER`：`gate6` 在 SIGSYS 处理器内转发 syscall 时，若外层（Android App）seccomp 再次 trap 该 syscall，会重入处理器而不是因 SIGSYS 被阻塞而杀进程；重入时检测指令指针位于 `zdsv_gate_start..zdsv_gate_end_sym` 内，直接给该次转发返回 `-ENOSYS`。因此在 App 域被外层策略挡住的具体 syscall（实测 x86_64 模拟器上为 `faccessat2`、`fchmodat2`）会优雅失败，guest 可走 glibc fallback。
  - x86_64 分支仅保留 NDK 编译检查：非 aarch64 设置 `ZD_SV_ROOT` 时在 `zdsv_init` 直接 `_exit(127)` fail-closed，不进入运行路径，不再复跑 16KB/`SMOKE16` 或新用例；之前“x86_64 分支为验证用测试路径”的口径已由 §3.13 起废止。
- 已知未做/限制：不恢复 guest 自带 `LD_PRELOAD`；guest 匿名映射已按宿主基线回收（2C-2/2C 残余补齐）：回收无名/`[anon:*]`、`/memfd:*`、`/dev/zero`、rootfs 与 bind 宿主路径的文件型映射并复位 `brk`；回收时保护当前线程栈与 TLS，上一代 TLS / 非主线程栈延迟到下一次 exec 回收；基线快照上限 512 项，缺失或溢出时 fail-closed 不回收；`ET_EXEC` 旧映像 unmap 后若新映像映射失败只能 `exit_group(127)` 终止，不能把错误回传旧 guest；`AT_EMPTY_PATH` 对已 unlink fd 不保证；`/proc/self/task` 不可读时线程清理直接返回错误；exec 已关闭 `FD_CLOEXEC`、按 `rt_sigaction` 记录重置已捕获信号、禁 altstack/删定时器，guest 信号掩码按每线程内核掩码持久化（§3.14）；`/proc`、`/sys` 已加白名单隐藏与只读收敛（2C-3），残余 `/proc/self/maps` 与 guest `fd/*` 仍暴露宿主 procfs 信息（`cmdline`/`environ`/`cwd`/`auxv`/`fdinfo` 已拒绝，内部 fd 目录项已过滤），无合成 procfs/pid namespace；硬链兜底为复制语义，不保留硬链身份/xattrs/时间戳；AF_UNIX 的 `sendto`/`sendmsg`/`sendmmsg` 目标地址与 `recvfrom`/`recvmsg`/`accept`/`accept4` peer sockaddr 均已翻译/回写 guest 路径（`accept` 内部转发 `accept4`，因真机 aarch64 直接 `accept` 返回 `ENOSYS`），坏指针统一返回 `-EFAULT`（§3.14）；`sendmmsg` 遇需翻译地址时逐条转 `sendmsg`，部分失败/并发语义可能与内核原生略有差异，且仍受 `sun_path` 长度限制；相对路径 `getsockname` 返回绝对 guest 路径；`openat2` 已支持 `NO_XDEV`/`NO_MAGICLINKS`/`BENEATH`/`IN_ROOT`/`CACHED`，但 `BENEATH`/`IN_ROOT` 仅在 rootfs 树内支持（bind 基址与从 `/` 进入 bind 根 fail-closed），`RESOLVE_CACHED` 恒返回 `-EAGAIN`，未知 flag 或 `IN_ROOT|BENEATH` 同时设置返回 `-EINVAL`；dirfd 通过 `/proc/self/fd` 反查在目录 rename/unlink 后可能失真或失败收敛；`clone3` 新特性/pidfd 不支持，统一返回 `ENOSYS` 让 glibc 回退 legacy clone；`vfork`/`CLONE_VFORK` 已按 B 方案模拟为私有 mm fork + 共享通知页 futex 同步，vfork 子进程在 exec 前再 fork 的极端情形共享通知页可能被孙进程继承，子进程未通知直接退出时父进程返回 pid 由调用方 wait，不可执行文件 `execve` 返回 `ENOEXEC` 而非 `EACCES`；trap 61 项 syscall（§3.14 含 `getdents64`），`pidfd_getfd` 等未 trap syscall 复制内部 fd 的边界仍存在（原型边界）；`open_tree`/`io_uring_setup` 统一 `-ENOSYS`（未验证依赖它们的 guest 工具），挂载类等其余 syscall 仍未覆盖；仍为 C 原型，未 Rust 化、未产出 `jniLibs`、未改生产 `.so`/APK/版本号。

## 3. 验证记录

### 3.1 真机 arm64 4KB：App 进程域 + 完整 Debian rootfs（2026-12-27）

- 设备：PGT-AN10 / Android 17（API 37）/ arm64-v8a（`AD3J023824001723`），`/data/user/0/com.example.zdsvprobe/files/rootfs` 为完整 Debian 13.8 rootfs（约 800 MB 解压；`rootfs_min` 约 73 MB 保留），探针以 App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`、`Seccomp: 2; Seccomp_filters: 1` 启动。
- 最终 `libzd_sv.so`（arm64，24,872 B，SHA-256 `86119993a396b8641013317aed7de4fde2ad76aefad278d766204ef02270ac34`）在 App 域通过全部用例：TRUE、ECHO、BASH_C、BUSYBOX、SMOKE、SMOKE_FULL（apt/dpkg、Python 3.13.5、Node v26.15.1、npm 11.21.3、uv 0.14.0）以及 APT、DPKG、PYTHON、NODE、NPM、PY_SCRIPT、UV，全部 exit 0，输出 `ZD_SV_DEBIAN_SMOKE_OK` 与 `ZD_SV_FULL_ROOTFS_SMOKE_OK`。
- 同源早期原型（落仓更名之前，逻辑一致）在真机 5 轮中位数对比如下，仅作方向参考（非本次重新采样）：

| 场景 | 原型 | 同轮原生 | 倍数 | 旧 `zd_proot`（更早读数） |
|---|---:|---:|---:|---:|
| `open_close` | 8.80 µs/op | 4.15 µs/op | 2.12x | 160.08 µs/op |
| `stat` | 6.07 µs/op | 1.43 µs/op | 4.25x | 101.04 µs/op |
| `readlink` | 4.84 µs/op | 1.20 µs/op | 4.04x | 75.06 µs/op |
| `open_read_close` | 7.83 µs/op | 3.25 µs/op | 2.41x | 173.56 µs/op |
| `walk_2000` | 7.60 µs/op | 3.02 µs/op | 2.52x | 62.84 µs/op |
| `exec_100` | 18.66 ms/进程 | 21.28 ms/进程 | 0.88x | 52.5 ms/进程 |
| `mt_open_4x` | 5.33 µs/op | 3.44 µs/op | 1.55x | 56.03 µs/op |

### 3.2 16KB 页环境：x86_64 Android 16 模拟器 App 域（限定口径）

- 口径：x86_64 Android 16 API 36 AVD `zd16k`（`emulator-5554`），`PAGE_SIZE=16384`，App 域 `u:r:untrusted_app:s0:c213,c256,c512,c768`、`Seccomp: 2; Seccomp_filters: 1`，最小 rootfs 放 16KB-clean 的 bionic 静态 guest。**不等同 arm64 16KB 真机，也不代表标准 Debian 4KB 用户态可在 16KB 运行**。
- 关键定位：x86_64 静态 glibc busybox（4KB 页假设）在 16KB 内核上原生就不可运行——同一 `busybox echo` 原生执行返回 `Segmentation fault`（RC 139），因此它只能作为负对照；标准 Debian amd64 动态 glibc 在 16K 上也会因 ELF load 对齐失败。arm64 16KB AVD 无法在 x86_64 主机启动。
- 验证 guest：`tools/zd-sv/smoke16.c`，以 NDK bionic 静态链接、`-fno-PIE -Wl,-z,max-page-size=16384` 编为非 PIE ET_EXEC（无 PT_INTERP、装载段 `p_align=0x4000`）；`-DSMOKE16_EXEC_TARGET -Wl,--image-base=0x600000` 编为 in-process `execve` 目标 `/bin/exec16`（与 `/bin/smoke16` 的 0x200000 不同基址，避免 `MAP_FIXED_NOREPLACE` 冲突）。注：`-static-pie` 的 bionic guest 在该模拟器上**原生直接运行即 SIGSEGV（RC 139）**，已弃用，不是 `zd_sv` 缺陷。
- 最终 `libzd_sv.so`（x86_64，27,240 B，SHA-256 `d7eca2b1e19dc3e33ffe2494cbca495249ed0c1ebc97d0cf737e061de1e96e0d`）在 App 域通过 `SMOKE16`：openat/write/read、stat/newfstatat、symlinkat/readlinkat、renameat、faccessat、fchmodat、utimensat、statx、chdir/getcwd（含根）、`rt_sigaction`、`rt_sigprocmask`、根钳制，并以进程内 `execve` 进入 `/bin/exec16` 输出 `EXEC16_OK`，整体 exit 0。
- 16KB 验证中发现的正式修复（已写回 `zd_sv.c`）：
  1. `SA_NODEFER` + gate 内嵌套 trap 检测：修复外层 App seccomp 拦截转发 syscall（实测 `faccessat2`、`fchmodat2`）导致嵌套 SIGSYS 不可捕获、进程被 SIGSYS 杀掉（exit 159）的问题；修复后返回 `-ENOSYS` 供 guest 回退。
  2. rootfs 根路径 `realpath` 规范化：修复 `/data/user/0/...` 与宿主 `getcwd()` 返回的 `/data/data/...` 别名不匹配、`getcwd` 泄漏宿主路径的问题。
  3. 逻辑 guest cwd 兜底：外层策略挡住宿主 `getcwd` 时仍按 guest 语义返回，并保持相对 `chdir` 可用。
- 16KB 口径内的正常差异：`linkat` 在 App 域返回 `EACCES` 是 SELinux 拒绝 `untrusted_app` 对 `app_data_file` 建硬链（`run-as` 下原生 `ln` 同样被拒），`faccessat2`/`fchmodat2` 返回 `ENOSYS` 是外层 seccomp 策略拦截后的优雅降级。
- 负对照：同一 rootfs 下 4KB 静态 glibc `/bin/true` 仍 exit 0，`/bin/echo` 仍 exit 159（与原生 139 对应，是其 4K 页假设在 16K 内核崩溃的体现）。

## 4. 法律与合规说明（重点）

1. **第一方原创、专有许可**：`tools/zd-sv/**` 为本项目独立编写的原型代码，属于 `LICENSE` 覆盖的第一方内容（保留所有权利）。仓库不采用 GPL/MIT/Apache 开源许可；外部贡献须按 `CLA.md`。
2. **Clean-room、无 PRoot 代码或二进制**：原型实现只依据 Linux 内核 UAPI/ABI、ELF 与 seccomp 公开机制独立编写；未复制、未改写、未链接、未分发 PRoot、termux-proot、proot-rs、proot-distro 等任何上游源码或预编译二进制，也不含 `talloc` 等其依赖。`smoke16.c` 同为第一方测试 guest，仅链接 Android NDK bionic（系统运行库，不随仓库分发）。仓库 `PROVENANCE.md` 与 `THIRD-PARTY-LICENSES.md` 已记录旧第三方 proot 套件在 P3/P4 移除；本原型不重新引入任何 GPL/LGPL 组件。
3. **技术谱系与商标边界**：`zd_sv` 与 PRoot 同属“系统调用翻译 + 用户态根文件系统视图”思路，但代码实现、拦截机制（进程内 SIGSYS 而非外部 ptrace）和命名均独立。PRoot 是独立项目的名称与商标；本仓产品标识、二进制名、库名、环境变量均不使用 PRoot/Termux 名称、Logo 或暗示隶属/背书。文档中提及 PRoot 仅用于说明技术差异与历史对照（指明性使用）。
4. **思想与表达区分**：接口、系统调用号、文件格式和公开机制本身不构成代码版权；本原型没有使用受版权保护的第三方表达。即使未来立项产品化，也应继续保持独立实现，不把 PRoot 源码拷入或链接；如确需评估任何第三方代码，须先走许可证审查并更新 `PROVENANCE.md`/`THIRD-PARTY-LICENSES.md`。
5. **当前分发边界**：原型只在仓库 `tools/zd-sv/` 与本地测试目录存在；构建脚本输出到 `tools/zd-sv/out/`，不进入 APK、不入 `jniLibs`、不在 `ProotBinaries.PINNED` 或生产 `zd_proot` 中引用。

## 5. 构建与复验

```bash
# 任意平台（需设置 NDK 或 CC，例如 NDK r27.2.12479018）；默认 aarch64，已带 16KB 链接对齐
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash tools/zd-sv/build-proto.sh
# 16KB x86_64 模拟器验证库
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 ANDROID_TARGET=x86_64-linux-android35 bash tools/zd-sv/build-proto.sh out-x86

# 16KB-clean guest（bionic 静态非 PIE；目标程序换不同 image-base）
CC=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/clang
CFLAGS="--target=x86_64-linux-android35 -O2 -fno-stack-protector -fno-builtin -Wl,-z,max-page-size=16384 -static -fno-PIE"
$CC $CFLAGS tools/zd-sv/smoke16.c -o smoke16
$CC $CFLAGS -DSMOKE16_EXEC_TARGET -Wl,--image-base=0x600000 tools/zd-sv/smoke16.c -o exec16

# 推到设备临时目录后，在 rootfs 内运行（App 域由真实 App 进程/探针注入；shell 域仅作人工调试）：
#   PATH=... HOME=/root ZD_SV_ROOT=<rootfs> ZD_SV_BINDS=/dev=/dev,/proc=/proc,/sys=/sys \
#   LD_PRELOAD=<out>/libzd_sv.so <out>/zd_sv_launch /bin/bash --noprofile --norc /tmp/smoke-debian.sh

# App 域一键复验（探针源码/构建/运行脚本均在 tools/zd-sv/probe/；APK 现编不入仓）：
bash tools/zd-sv/probe/build-probe.sh [out-dir]
ANDROID_SERIAL=<serial> bash tools/zd-sv/probe/run-probe.sh [out-dir]
# 并发 smoke（非 PTY/非交互，作为探针 SMOKE_MT 段在 App 域运行）：
#   /bin/bash --noprofile --norc /tmp/zd_sv_smoke_mt.sh
# 2A 能力/边界与离线安装 smoke（探针 SMOKE_GAPS / SMOKE_INSTALL 段）：
#   /bin/bash --noprofile --norc /tmp/zd_sv_smoke_gaps.sh
#   /bin/bash --noprofile --norc /tmp/zd_sv_smoke_install.sh
# 2C-1 相对路径越根钳制/路径 fuzz smoke（探针 SMOKE_PATHS 段）：
#   /bin/bash --noprofile --norc /tmp/zd_sv_smoke_paths.sh
# 2C-3 /proc /sys 暴露面收敛 smoke（探针 SMOKE_POLICY 段）：
#   /bin/bash --noprofile --norc /tmp/zd_sv_smoke_policy.sh
```

### 3.3 第 1 步：可复现真机探针与非 PTY 并发 smoke（2026-12-27）

- 仓库内脚本收口：`tools/zd-sv/probe/`（`AndroidManifest.xml`、`MainActivity.java`、`build-probe.sh`、`run-probe.sh`）与 `tools/zd-sv/smoke-mt.sh`；探针 APK 由脚本现编现签名，不将二进制入仓。
- 复验入口：`ANDROID_SERIAL=<serial> bash tools/zd-sv/probe/run-probe.sh`；脚本从当前 HEAD 构建 `libzd_sv.so` 与探针 APK，安装/更新探针，把库与 smoke 脚本部署到 App 私有目录，触发 `MainActivity` 在 `untrusted_app` 域执行并校验 `files/app_result.txt`。
- 真机结果（PGT-AN10 / Android 17 API37 / arm64 / 4KB，域 `u:r:untrusted_app_34`，最终 arm64 `libzd_sv.so` 24,872 B，SHA-256 `86119993…0ac34`）：`DIAG`、`TRUE`、`ECHO`、`BASH_C`、`BUSYBOX`、`SMOKE`、`SMOKE_FULL`、`SMOKE_MT`、`APT`、`DPKG`、`PYTHON`、`NODE`、`NPM`、`PY_SCRIPT`、`UV` 全部 exit 0；`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
- `smoke-mt.sh`：8 个 shell 并行作业 + 8 线程 Python 并发路径操作（每线程 60 轮 open/stat/read/symlink/readlink/rename/unlink）+ 每线程 12 次 `fork+execv`（共 96 次并发 exec）全部通过，输出 `MT_PY_OK threads=8`。
- 并发 smoke 发现（已在 §3.4 按 B 方案修复）：`os.posix_spawn`/`subprocess.run` 走的 vfork/`CLONE_VM` 路径在 App 域下直接 SIGSYS exit 159；对照实验 `os.fork+os.execv` 正常。
- 范围：PTY 与交互未做（用户明确先不急）；x86_64 16KB 探针分支本次只验证构建通过，未重启模拟器重跑（16KB 结论仍沿用 §3.2，库哈希一致）。

### 3.4 P1 修复：`posix_spawn`/`vfork` 兼容（B 方案，2026-12-27）

- **根因**：Debian 13.8 glibc 2.41 的 `posix_spawn` 优先调用 `clone3`，flags 含 `CLONE_CLEAR_SIGHAND | CLONE_VM | CLONE_VFORK`；内核清掉子进程 SIGSYS 处理器导致首个 trapped syscall 致命，且共享 mm 下子进程致命信号会带走父进程（exit 159）。只让 `clone3` 返回 `ENOSYS` 后，glibc 回退 legacy `clone(CLONE_VM|CLONE_VFORK)` 仍共享 mm 并阻塞父进程；同时 `POSIX_SPAWN_CLOSEFROM 3` 会关闭子进程 fd 表里的 rootfd/bind fd 导致 EBADF。外部查证与 Docker 23.0/containerd 的 `clone3 -> ENOSYS` 兼容做法、VineOS Userland 同类规则、glibc spawni 注释、LWN clone3+seccomp 分析一致。
- **实现**（`tools/zd-sv/zd_sv.c`）：`clone3` 返回 `-ENOSYS`；带 `CLONE_VFORK` 的 legacy `clone` 与 `vfork` 在 trap 内用 gate 调用 `clone(SIGCHLD, 0)` 做私有 mm fork，子进程通过信号帧 SP 改为 guest 传入的 `child_stack`（`child_stack==0` 有保护）并置 x0=0；父子用 `MAP_SHARED|MAP_ANONYMOUS` 通知页 + futex 同步，子进程在进程内 exec 成功后写 1 唤醒，失败写负 errno 唤醒，父进程回收子进程并把错误返回 guest（`FileNotFoundError` 恢复）；vfork 子进程在 exec 前统一重建 rootfd 与全部 bind fd（仅此生命周期启用，正常路径不加 fcntl 开销）；线程 clone 与普通 fork 放行；`set_saved_sp` 同时兼容 aarch64 与 x86_64。
- **真机验证**（PGT-AN10 / Android 17 API37 / arm64 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`，`Seccomp: 2; Seccomp_filters: 1`，最终 arm64 `libzd_sv.so` 25,928 B，SHA-256 `5a01034935dd829274646612657d07fc948e989356b898da05f019718f4834bd`）：
  - `ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 一键 App 域复验通过：`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全 exit 0，输出 `ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
  - `smoke-mt.sh` 新增回归通过：默认 `subprocess.run`（含 `capture_output`）、`Popen(["/bin/sleep","1"])` 创建耗时 `create=0.004s` 且 `wait=1.004s`（父进程不阻塞）、缺失命令抛 `FileNotFoundError`、8 线程 16 次 `subprocess.run`；原有 8 shell 并行、8 线程 60 轮文件操作、96 次 `fork+execv` 仍通过，输出 `MT_SPAWN_OK threads=8`。
  - 另在 `run-as` 域用同源 v3 构建与 `t_b.py`/`t_b2.py` 覆盖 `os.posix_spawn` 空 `file_actions` / `CLOSEFROM 3` / `CLOSE 3`、`subprocess` 默认/`capture_output`/`close_fds=False`、并发 `Popen sleep` + `subprocess.run echo`、stdin/stdout/stderr 管道、非零 exit 7、cwd/env 覆盖、timeout kill，全部通过；最终仓库构建产物随后又在 App 域通过 `run-probe.sh` 全套复验（见上）。
- **x86_64**：最终 `libzd_sv.so` 29,040 B，SHA-256 `514e88b7e7e760f89ef5f563a93ef5640fc729fc469db5ff75653d67094b0fe1`，NDK r27.2 编译通过；未在 x86_64 模拟器/真机复跑本轮 B 用例。
- **残余**：`clone3` 新特性（pidfd 等）不支持；vfork 子进程 exec 前再 fork 的共享通知页继承边界；子进程未通知直接退出时父进程返回 pid；不可执行文件返回 `ENOEXEC` 而非 `EACCES`（既有差异）；PTY/交互/性能/生产接入仍未做。

### 3.5 第 2 步（1+3）：execve 收尾、execveat 与畸形 ELF 回归（2026-12-27）

- **范围**：`execve` 旧映像/旧栈/guest 文件映射收尾、多线程 exec 清理、`execveat`、畸形 ELF 确定性回归；PTY/交互/性能/生产接入仍后置，未扩展 `openat2`/Unix socket/`inotify`/`statfs`。
- **实现要点**（`tools/zd-sv/zd_sv.c`）：`parse_elf_fd`/`map_parsed_elf` 两阶段校验/映射；unmap 前把路径/argv/envp 快照到 512KB 静态缓冲；`ET_DYN` 主映像与解释器加双侧 `PROT_NONE` guard page、新栈加双侧 guard page；先映射 `ET_DYN` 与栈，再 unmap 旧 exec 区，再按需映射 `ET_EXEC`；清理旧 guest 文件映射；旧栈通过 trampoline 延迟 unmap；`terminate_other_threads` 用线程定向 SIGSYS 退出其他线程；`execveat` 支持绝对/相对/dirfd/`AT_EMPTY_PATH`/`AT_SYMLINK_NOFOLLOW`。调试中定位并修复：`dash exec`/Python 自 exec 的旧 argv UAF；相邻匿名 VMA 合并后 `mprotect(PROT_EXEC)` 间歇 `EACCES`（表现为 `Permission denied`/自 exec 随机失败）；`ET_EXEC` 先 unmap 后映射失败会跳回旧映像；以及新 `execveat` 分支早期错误路径未唤醒 vfork 通知页、父进程 `waitid` 判断错误导致的 `subprocess` 缺失命令挂起。
- **新增回归**：`tools/zd-sv/smoke-exec.sh`（Python/ctypes + shell），覆盖 10 个 execve/execveat 用例（绝对、普通 fd `AT_EMPTY_PATH`、`O_PATH` fd、`AT_FDCWD` 相对、dirfd 相对、symlink follow、`AT_SYMLINK_NOFOLLOW`→`ELOOP`、缺失路径→`ENOENT`、坏 fd→`EBADF`、普通 `execv` 相对路径）、19 个畸形 ELF 确定性用例（空文件/坏魔数/截断头/ELFCLASS32/错机器/phentsize/phnum 0 或超限/phoff 越界/无 PT_LOAD/filesz>memsz/offset 越界/非 2 次幂 p_align/entry 不在可执行段/phdr 不在 PT_LOAD/PT_INTERP 相对路径/无 NUL/重复/跨度>1GB→`ENOMEM`）、shebang、bash `exec` builtin、ET_EXEC Python 自 exec 链 8 轮（校验 `rootfs_maps` 稳定）、PIE bash 自 exec 链 8 轮、4 忙循环线程后 exec 清理（线程数 5→1）。接入 `probe/MainActivity.java` 的 `SMOKE_EXEC` 段、`probe/run-probe.sh` 部署与标记校验；`PROVENANCE.md` 登记 `smoke-exec.sh`。
- **真机验收**：PGT-AN10 / Android 17 API37 / arm64 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 35,960 B，SHA-256 `0712eb9edd6625a1aa12e8629ba72e810a0ab3ac8b3506f3529750a6af80c39f`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全部 exit 0，输出 `ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。另在 `run-as` 域用最终库连跑 5 轮 `smoke-exec.sh` 全部 `ZD_SV_EXEC_SMOKE_OK`，3 轮 `smoke-mt.sh` 全部 `ZD_SV_MT_SMOKE_OK`；自 exec 链中 `total_maps` 从 173 增至 203，`rootfs_maps` 稳定为 26。
- **x86_64**：最终 `libzd_sv.so` 39,808 B，SHA-256 `98c7a567d648e261e8e3f2f9a00002fbdcaa4edd477c016ee91b3b9d64855366`，NDK r27.2 编译通过；未在 x86_64 模拟器复跑本轮新用例（16KB 结论仍沿用 §3.2）。
- **未验/残余**：19 个畸形 ELF 为确定性回归，不是覆盖率驱动 fuzz；未做路径逃逸/长路径/符号链接环 fuzz；guest 匿名 mmap 跨 exec 回收在 2C-2 已补（见 §3.8）；`ET_EXEC` 旧映像 unmap 后建图失败走 `exit_group(127)`；`AT_EMPTY_PATH` 对 unlinked fd 不保证；`/proc/self/task` 异常时线程清理返回错误；openat2/Unix socket/inotify/statfs 未覆盖。

### 3.6 第 2 步 2A/2B：真实安装采样、syscall 缺口与硬链兜底（2026-12-27）

- **基线采样**（run-as 域人工探测，定位用）：`df /`、`os.statvfs("/")` 返回宿主 `/`（1,014,179 blocks、可用 0）而不是 rootfs；`openat2` 未 trap，绝对路径可命中宿主文件（如 `/data/user/0/.../files/libzd_sv.so`）；`inotify_add_watch` 与 AF_UNIX 绝对路径 `bind` 在宿主 `/tmp` 上被 SELinux 拒绝；`linkat` 返回 `EACCES`，导致 `dpkg` 备份 `status-old` 失败。`npm --version`、`uv --version`、`npm install --offline` 本地包与 `uv venv --offline` 本身可通过。
- **实现**（`tools/zd-sv/zd_sv.c`）：trap 列表扩至 32 项，新增 `openat2`、`statfs`、`inotify_add_watch`、`bind`、`connect`、`getsockname`、`getpeername`；`statfs`/`inotify_add_watch`/AF_UNIX 绝对路径按 rootfs/bind 解析（`resolve_abs_ex` + `/proc/self/fd` 宿主路径）；`getsockname`/`getpeername` 回写 guest 路径；`openat2` 支持绝对路径、`..` 归一化、`O_NOFOLLOW`、`RESOLVE_NO_SYMLINKS`（`ELOOP`）、绝对路径 `RESOLVE_BENEATH`（`EXDEV`）；`zdsv_init` 启动时将宿主 cwd 锚定到 rootfs；`linkat` 在 `EACCES`/`EPERM` 时复制普通文件/重建符号链接（含 `EEXIST` 保持、mode 保持）。
- **新增回归**：`tools/zd-sv/smoke-gaps.sh`（16 项断言：启动相对路径、statfs 同文件系统/可用空间、openat2 绝对/`..`/宿主路径拒绝/`RESOLVE_BENEATH`/`NO_SYMLINKS`、inotify 事件、AF_UNIX 绝对/相对 bind+connect+getsockname、硬链复制/`EEXIST`/符号链接兜底）；`tools/zd-sv/smoke-install.sh`（dpkg 本地包构建+临时 root 安装+`dpkg-query`、硬链条目 .deb 解包、npm 本地离线安装、uv 离线 venv、Python tempfile/disk_usage、Node `statfsSync`、`apt-get check`/`-s install bash`）；接入 `probe/MainActivity.java` 的 `SMOKE_GAPS`/`SMOKE_INSTALL` 段与 `probe/run-probe.sh` 部署/标记校验；`PROVENANCE.md` 登记两脚本。
- **真机验收**：PGT-AN10 / Android 17 API37 / arm64 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 40,832 B，SHA-256 `ea22079db6df815e029c209b72ed48ef6e0b89f04f1dc04e4b40c32c35613a86`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全 exit 0，`ZD_SV_GAPS_SMOKE_OK`、`ZD_SV_INSTALL_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。`SMOKE_GAPS` 16 项全 `GAP_OK`；`SMOKE_INSTALL` 输出 `DPKG_INSTALL_OK`、`DPKG_HARDLINK_EXTRACT_OK`、`NPM_INSTALL_OK 42`、`UV_VENV_OK`、`PYTHON_TMP_DISK_OK`、`NODE_STATFS_OK`、`APT_SIM_OK`。
- **x86_64**：最终 `libzd_sv.so` 43,576 B，SHA-256 `74d8b33ee863cf5e9ca8dd3098a5804b075e4c7e907bd63d9a6e40ea751982b4`，NDK r27.2 编译通过；未在 x86_64 模拟器复跑本轮新用例。
- **残余**（2C-1 已补相对路径 `..` 越根钳制，见 §3.7；其余仍保留）：`/proc`/`/sys` 仍为宿主只读 bind 暴露（仅登记边界）；硬链兜底是复制语义，不保留 inode/link count/xattrs/时间戳，特殊文件返回 `EPERM`，`AT_EMPTY_PATH`/`EXDEV` 不兜底；AF_UNIX `sendto`/`sendmsg` 目标地址未翻译且受 `sun_path` 长度限制；`openat2` 未完整模拟所有 resolve 标志；`postinst` 脚本执行、网络 apt/npm/uv 安装未在本轮验证（App 域无 INTERNET 权限，全部离线）。

### 3.7 第 2 步 2C-1：相对路径越根钳制与路径 fuzz（2026-12-27）

- **问题**：2A 只把启动宿主 cwd 锚定进 rootfs，相对路径 syscall（`openat(AT_FDCWD, "../../...")`、dirfd 相对、相对 `chdir`/`fchdir`、相对 `statfs`/`inotify`/AF_UNIX）仍直接交给内核按宿主 cwd 解析，`..` 可越过 rootfs 根命中宿主文件；相对 AF_UNIX 路径也可能在 host 侧建 socket。
- **实现**（`tools/zd-sv/zd_sv.c`）：
  - 新增 `host_path_to_guest`、`cwd_to_guest_base`、`guest_abs_for_at`、`resolve_at_ex`、`resolve_at_host_path`；所有带路径 trap syscall 统一把绝对/相对路径转成 guest 绝对路径后走 `resolve_abs_ex`，逐组件解析 symlink 并在 rootfs/bind 根钳制 `..`。
  - `fchdir` 加入 trap（总 trap 33 项）：fd 必须在 rootfs/bind 内，否则 `-EXDEV`/已关闭 `-EBADF`；成功后同步 `g_guest_cwd`。`chdir` 同样钳制并同步。
  - `getcwd` / `fd_to_guest_path` 共用根/bind 映射；宿主 cwd 不在 guest 内时回退逻辑 guest cwd，不泄漏宿主路径。
  - `AT_EMPTY_PATH` 的 fd 操作保持直接走 fd；`linkat` 空 oldpath + `AT_EMPTY_PATH` 不参与复制兜底；相对 AF_UNIX 路径解析为宿主路径后绑定/连接，`getsockname` 回写绝对 guest 路径。
  - 相对 `openat2` 走同一解析；`RESOLVE_NO_SYMLINKS` 仍拒绝 symlink，`RESOLVE_BENEATH` 相对路径仅按 rootfs/bind 边界钳制（不按起始 dirfd 边界，已记残余）。
- **新增回归**：`tools/zd-sv/smoke-paths.sh`（34 项 `PATH_OK`）：AT_FDCWD 多级 `..` 读/写/建目录/rename/symlink/link/chmod/unlink；多级 `..` + `system/build.prop` 宿主路径全部拒绝；dirfd 多级 `..`、stat、readlink、无效 fd `EBADF`；`chdir`/`fchdir` 钳制与 guest cwd 同步；symlink + `..` 按目标父目录解析；相对 `statfs`、`inotify_add_watch`、`openat2`、AF_UNIX bind/connect；长路径、符号链接环、`RESOLVE_NO_SYMLINKS` 相对 openat2。接入 `probe/MainActivity.java` 的 `SMOKE_PATHS` 与 `probe/run-probe.sh` 部署/标记校验，`PROVENANCE.md` 登记。
- **真机验收**：PGT-AN10 / Android 17 API37 / arm64 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`；最终 arm64 `libzd_sv.so` 42,504 B，SHA-256 `8fc204ad5d1a7851d921261c7076b2b9b8356b998c4b98301786e99953f1f4e2`。`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`SMOKE_PATHS_EXIT=0`、34 项 `PATH_OK`、`ZD_SV_PATHS_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；既有 `SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL` 等全部保持通过。探针 APK 21,042 B，SHA-256 `1e7d1284f297506bf6131861aecc9bab4d9b50efb44d6a61e91bee6eedb00320`（仅测试包，不入仓）。
- **x86_64**：最终 `libzd_sv.so` 45,104 B，SHA-256 `9232172ea8ae940fcac888af391f2875d9774e5e9742d8ce7bbb28b08ebf66f8`，仅编译通过，未在 x86_64 模拟器复跑。
- **残余**：相对 `openat2` 的 `RESOLVE_BENEATH` 精确起始 dirfd 边界未模拟；dirfd 通过 `/proc/self/fd` 反查路径，目录 rename 后可能映射不准、unlink 后返回 `EXDEV` 失败收敛；相对 AF_UNIX `getsockname` 返回绝对 guest 路径；覆盖率驱动的路径 fuzz 已在 §3.9 补齐；`/proc`、`/sys` 暴露面仍仅登记；本轮确定性 fuzz 不代表覆盖率驱动完备性（§3.9 已补覆盖单元统计，但非编译器覆盖率）。

### 3.8 第 2 步 2C-2：guest 匿名映射跨 exec 回收（2026-12-27）

- **问题**：2C-1 及之前仅清理旧 guest ELF 映像/rootfs 文件映射和旧主栈，guest 运行时动态分配的匿名映射（heap 扩展、libc bss、malloc/mmap、线程栈等）跨 exec 持续残留，连续自 exec 时 `/proc/self/maps` 映射总数逐轮增长。
- **实现**（`tools/zd-sv/zd_sv.c`）：
  - `/proc/self/maps` 扫描基础设施：`scan_self_maps`、`maps_line_range`、`find_mapping_containing`、`current_thread_pointer`；基线快照 `snapshot_base_maps` 在 `zdsv_init` 和首次真正 exec 前（`!old_was_mapped`）各做一次，记录最多 512 项宿主机映射与 `g_base_brk`，之后各轮及 fork 子进程复用首次基线。
  - `do_execve_fd` 在 `unmap_exec_regions` / `unmap_guest_file_mappings` 之后、`old_was_mapped` 时构造 keep-set（上限 8 项）：新 main/interp 映射、新栈 `[stk, stk_total]`、旧 guest 主栈、vfork 通知页（active 时）、调用线程当前栈映射（以栈上局部变量地址反查 `/proc/self/maps`）、调用线程 TLS 映射（aarch64 `tpidr_el0` / x86_64 `fs:0` 反查）。
  - `reclaim_guest_anon_mappings`：若 `brk(0) > g_base_brk` 则先 `brk(g_base_brk)` 收缩 guest heap；再循环扫描 `/proc/self/maps`（上限 2048 次），仅对无路径名或 `[anon:*]` 且不与基线/keep-set 重叠的映射 `munmap`；`[heap]` 只走 brk 复位，`[stack]`/`[vdso]`/`[vvar]`/`[sigpage]` 等命名映射不回收；基线快照缺失或溢出时 fail-closed 不回收任何映射。
  - 修复定位：首次真机全量探针中 `SMOKE_MT`（多线程 fork+exec 子进程 SIGSEGV）与 `SMOKE_INSTALL`（`uv` 无法探测 glibc/musl 版本）失败，根因是回收误 unmap 调用线程自身的匿名栈/TLS——主线程 TLS 与 worker 线程栈/TLS 都不在宿主基线内；加入当前线程栈/TLS 保护后两项均恢复通过。
- **新增回归**（`tools/zd-sv/smoke-exec.sh`）：
  - Python 自 exec 链每轮在 exec 前通过 libc `mmap(NULL, 1MiB, PROT_RW, MAP_PRIVATE|MAP_ANONYMOUS)` 分配 4 个 1 MiB 真匿名映射并 touch 首 4KB（CPython `mmap.mmap(-1, ...)` 在当前环境落到 `/dev/zero (deleted)` 文件型映射，不适用），每轮输出 `total_maps`/`anon_maps`/`rootfs_maps`/`vmsize_kb`；断言 `rootfs_maps` 唯一、`total_maps` 与 `anon_maps` spread ≤4、`vmsize_kb` spread ≤12288 KB。
  - PIE bash 自 exec 链每轮读取 `/proc/self/maps` 统计 `maps=`，断言 spread ≤4。
- **真机验收**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 46,016 B，SHA-256 `689f789c033870c2c80c4b4428f3ad55c93aff7f6cd76be8dae4f599ba4b4c9a`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`EXEC_CHAIN total_maps 174~175`（spread=1）、`anon_maps 90~91`（spread=1）、`rootfs_maps=0` 恒定、`vmsize_kb` spread=92 KB、`BASH_CHAIN maps=153`（spread=1）、`EXEC_MT_BEFORE=5`/`EXEC_MT_AFTER=1`、`SMOKE_MT_EXIT=0`（`MT_SPAWN_OK`/`MT_PY_OK`/`ZD_SV_MT_SMOKE_OK`）、`SMOKE_INSTALL_EXIT=0`（`UV_VENV_OK`/`ZD_SV_INSTALL_SMOKE_OK`），以及 `SMOKE`/`SMOKE_FULL`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_PATHS`/其余工具段全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。探针 APK 21,042 B，SHA-256 `e98a7c90be763025c014db0f2c7948e8e9ca04e672a1c26cb669aa5c26385419`（仅测试包，不入仓）。
- **x86_64**：最终 `libzd_sv.so` 48,840 B，SHA-256 `c36f4ac2b0906f8767b57e806df2904e14d6250267a0c8214dc485963dcc6da1`，仅 NDK 编译通过，未在 x86_64 模拟器复跑。
- **残余与未做**：仅回收无名/`[anon:*]` 映射；`/dev/zero (deleted)`、memfd、bind 下的文件型映射不回收；当前线程栈/TLS 受保护，上一代 TLS 与非主线程栈延迟到下一次 exec 回收（表现为恒定 1 个映射级偏移，而非逐轮增长）；基线快照上限 512 项、溢出时 fail-closed 不回收；未写 syscall/开销计数；覆盖率驱动路径 fuzz 已在 §3.9 补齐，`/proc`/`/sys` 边界收敛、`postinst`/联网安装仍未做。

### 3.9 第 2 步 2C 收尾：路径逃逸 fuzz、漏 trap 加固与覆盖率驱动回归（2026-12-27）

- **范围**：`tools/zd-sv/zd_sv.c`（补 trap 与路径/地址翻译、绕过面拦截）、新增 `tools/zd-sv/smoke-pathfuzz.sh`、探针 `SMOKE_PATHFUZZ` 与宿主哨兵创建/篡改检查、`probe/run-probe.sh` 部署与标记校验、`PROVENANCE.md` 登记；仍只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **基线探测发现（真机 App 域 run-as 域，先在 rootfs 外准备 `files/host_outside_sentinel`）**：
  - `truncate` 未 trap：guest 执行 `os.truncate("../host_outside_sentinel", 0)` 成功把 rootfs 外宿主哨兵从 `HOST_SENTINEL` 截成 0 字节。
  - xattr 路径族未 trap：`setxattr("../host_outside_sentinel", "user.zdtest", "ESCAPE")` 成功，`getxattr` 读回 `ESCAPE`。
  - AF_UNIX `sendto`/`sendmsg`/`sendmmsg` 目标地址未翻译：对 `../host_outside_sentinel` 发送返回 `ECONNREFUSED(111)` 而非 guest `ENOENT`，说明内核解析到了宿主路径。
  - `open_tree(428)` 在 App 域可用且返回指向任意外部路径的 O_PATH fd（`../host_outside_sentinel`、`..`、`/` 均可拿到，`/proc/self/fd/N` 显示宿主路径且 `fstat` 成功）；`io_uring_setup(425)` 返回 fd，构成 seccomp 路径翻译绕过面。
- **修复（33 → 47 项 trap）**：
  - `sendto`：带目标地址且为 AF_UNIX pathname 时用 `translate_unix_sockaddr(..., follow=1)` 翻译到栈上 `sockaddr_un` 再转发；非 UNIX/abstract/unnamed 透传；翻译错误返回负 errno。
  - `sendmsg`：拷贝 64 位布局 `zd_msghdr`，翻译 `msg_name` 后以本地副本转发；否则原样转发。
  - `sendmmsg`：`vlen==0` 或 `vlen>1024` 原样转发；先扫描数组，若无需翻译地址则原样转发；否则逐条用 `__NR_sendmsg` 发送并回写 `msg_len`，支持部分成功计数。
  - `truncate` 与 xattr 路径族（`setxattr`/`lsetxattr`/`getxattr`/`lgetxattr`/`listxattr`/`llistxattr`/`removexattr`/`lremovexattr`）：统一经 `resolve_at_host_path(AT_FDCWD, path, follow, ...)` 解析到 rootfs/bind 内宿主路径后转发；`truncate` 与 xattr 族 `follow=1`，`l*` 族 `follow=0`。
  - `open_tree`、`io_uring_setup`：直接返回 `-ENOSYS`，强制调用方回落受检查的 syscall 路径。
- **新增回归**（`tools/zd-sv/smoke-pathfuzz.sh`，固定种子/轮次）：
  - 宿主侧由探针在 `files/zd_sv_escape_guard` 写入 `ZD_SV_HOST_GUARD\n`，并在 `SMOKE_PATHFUZZ` 结束后读回比对，篡改/删除即失败。
  - 固定种子 `ZD_SV_FUZZ_SEED=1515803734`（`0x5A445356`）、`ZD_SV_FUZZ_ROUNDS=420`、`MIN_CELLS=300`；guest 侧创建真实文件/目录/symlink（相对目标、绝对宿主目标、`link_host_dir`、`/proc/self/root` 魔链、`sym3/esc_dir` 越界目录链接、符号链接环）作为夹具。
  - 214 项确定性逃逸断言：4 个 cwd × `open/stat/readlink/statfs/openat2/faccessat2/truncate/8 xattr/sendto/sendmsg/sendmmsg` + 7 条绝对/符号链接/魔链/根链接逃逸路径 × 路径 API + 8 个 dirfd（`/`、`/tmp`、probe、real、link_in_rel、`/proc`、`/sys`、`/dev`）× 路径 API + `open_tree`（绝对/相对）与 `io_uring_setup` 必须 `ENOSYS`；guest 侧 `truncate` 与 `setxattr/getxattr/removexattr` 正常功能断言；最终输出 `PATHFUZZ_ESCAPE_MATRIX_OK=1`、`PATHFUZZ_BLOCKERS_OK=1`、`PATHFUZZ_GUEST_OPS_OK=1`、`ZD_SV_PATHFUZZ_SMOKE_OK`。
  - 覆盖率驱动语料：覆盖单元为 `(api, dirfd/cwd 基址, 路径形状, 结果)`；种子覆盖 API/基址/路径形状/结果关键轴，420 轮确定性变异（追加/替换组件、多级 `..`、`//`、尾斜杠、类型切换）只把产生新单元的用例加入语料；要求关键 API/形状/结果全出现、单元总数 ≥300、novelty >0。单次真机 `PATHFUZZ_CASES=1040`、`PATHFUZZ_CORPUS=255`、`PATHFUZZ_COV_CELLS=580`、`PATHFUZZ_COV_NOVEL=165`，连续两次运行结果一致。
- **真机验收**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 47,160 B，SHA-256 `b63319f7e546a2e0dbe15b1b4106a66a7cdbbeaf7d5a432f090c436739a7cc0c`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：新增 `SMOKE_PATHFUZZ_EXIT=0`、`ZD_SV_PATHFUZZ_SMOKE_OK`，既有 `SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；宿主哨兵比对通过（无 `PATHFUZZ_GUARD_TAMPERED`/`GUARD_CHECK_ERR`）。探针 APK 21,042 B，SHA-256 `03359dc0f78367f83442cfe4ea9460fc88ad1301be9734bd687229fdc22e6abd`（仅测试包，不入仓）。
- **x86_64**：最终 `libzd_sv.so` 50,576 B，SHA-256 `84b46792fa2124710ab55e14065caa976927460c061e21a3d6d002b78b091c23`，NDK r27.2 编译通过；未在 x86_64 模拟器复跑本轮新用例。
- **残余与未做**：`recvfrom`/`recvmsg`/`accept` 返回的 peer sockaddr 尚未回写 guest 路径；`sendmmsg` 需翻译地址时逐条转 `sendmsg`，部分成功计数与并发语义和内核原生批处理可能有细微差异；`open_tree`/`io_uring_setup` 统一 `ENOSYS`，未验证确实依赖它们的 guest 工具（当前完整 Debian 工具链 smoke 未受影响）；覆盖率 fuzz 是特征空间覆盖（API×基址×路径形状×结果），不是编译器插桩代码覆盖率；`/proc`、`/sys` 暴露面已在 §3.10（2C-3）收敛；`openat2` 相对 `RESOLVE_BENEATH` 精确 dirfd 边界与 dirfd 反查 rename/unlink 残余仍在；`postinst`/联网安装未验；未做 syscall 计数与性能基准（第 3 步）。

### 3.10 第 2 步 2C-3：`/proc`、`/sys` 暴露面实测评估与只读收敛（2026-12-27）

- **基线实测**（真机 `runas_app` 域 + App rootfs，先用旧库调查，随后在 App 域 `untrusted_app_34` 复测确认）：
  - `/proc` 目录可列出 959 项（含大量宿主 pid）；`/proc/self/mounts`、`/proc/mounts` 泄漏宿主挂载表（`/dev/block/dm-15 ... erofs`、tmpfs、proc 等）；`/proc/self/maps`（160 行）泄漏宿主 `/data/app/.../libzd_sv_launch.so`、`/data/user/0/.../libzd_sv.so`；`/proc/self/exe`、`/proc/self/cwd` `readlink` 泄漏宿主 launcher/rootfs 绝对路径；`/proc/self/cmdline` 暴露宿主 launcher argv；`/proc/self/status`/`task` 可用。
  - `/proc/self/comm`、`/proc/self/oom_score_adj` 在 runas 域 `O_WRONLY` 打开成功；`/proc/version` 在 runas 域 EACCES（App 域由探针确认）；`/sys` 目录列 EACCES，`/sys/devices/system/cpu/online` 可读 `0-7`，`/sys/kernel/osrelease`、`/sys/kernel/uevent_seqnum`、`/sys/class/net/lo/address` 不可读/不可写。
- **实现**（`tools/zd-sv/zd_sv.c`）：
  - `bind_ent` 增加 `kind`（`/proc`、`/sys`、普通 bind），`resolve_abs_ex` 跟踪最终命中的 bind（含绝对 symlink 重置回 rootfs/bind）；解析完成时对 `/proc`/`/sys` 目标调用 `policy_check_resolved`，按 `fd_to_host_path` 得到的最终宿主路径做白名单判定，拒绝返回 `-ENOENT`；普通 rootfs 路径不增加 `/proc` 查询。
  - `/proc` 白名单：仅 `/proc/self`、`/proc/thread-self`、调用者自身 pid 及其子项，以及 `cpuinfo`/`meminfo`/`stat`/`loadavg`；自身 pid 子项中任意层级含 `exe`、`mounts`、`mountinfo`、`mountstats`、`smaps`、`smaps_rollup`、`numa_maps`、`pagemap`、`mem`、`map_files` 一律隐藏。`/sys` 白名单：仅 `/sys/devices/system/cpu/online`、`present`、`possible`。
  - 受保护 bind 解析结果通过每个调用点的出参 `ro` 标记（不使用 TLS/全局状态，避免 SIGSYS 处理器内多线程共享/线程局部状态问题）；`openat`/`openat2` 的写 flags、`truncate`、写类 xattr、`unlinkat`/`mkdirat`/`mknodat`/`fchmodat*`/`fchownat`/`utimensat`/`symlinkat`/`renameat*`/`linkat` 返回 `-EACCES`；`chdir`/`fchdir` 拒绝进入 `/proc`、`/sys`。绝对路径 symlink 离开受保护 bind 后重新按目标 bind 判定。
- **新增回归**（`tools/zd-sv/smoke-policy.sh`，探针 `SMOKE_POLICY` 段）：50 项断言，覆盖 `/proc`/`/sys` 根与跨进程隐藏、自身只读视图可用（`status`/`maps`/`comm`/`cpuinfo`/`meminfo`/`task`/`stat`）、`/proc/self/root` 仍钳制到 guest root、`/proc/self/fd` 只读链接、mounts/exe/smaps/version 等隐藏、写/截断/unlink/mkdir/rename/symlink/chmod/xattr/openat2 写 flags 被拒、`chdir`/`fchdir` 拒绝、`/sys` 仅 CPU 枚举文件可读且不可写；输出 `POLICY_CHECKS=50` 与 `ZD_SV_POLICY_SMOKE_OK`。
- **真机验收**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 51,440 B，SHA-256 `f00924edb084dc51352bd2787559fcb9eb24394a804286e0224705c3815f6c05`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`SMOKE_POLICY_EXIT=0`、`POLICY_CHECKS=50`、`ZD_SV_POLICY_SMOKE_OK`；既有 `SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/`SMOKE_PATHFUZZ`/APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`，宿主哨兵未被篡改。由于 `/proc`、`/sys` 根 dirfd 已被策略拒绝，`smoke-pathfuzz.sh` 自动跳过这两个 dirfd 基址，本轮覆盖读数相应为 `PATHFUZZ_CASES=948`、`PATHFUZZ_CORPUS=240`、`PATHFUZZ_COV_CELLS=496`、`PATHFUZZ_COV_NOVEL=140`、`PATHFUZZ_ESCAPE_CHECKS=209`（其余逃逸与绕过断言全通过）。探针 APK 21,042 B，SHA-256 `f767a0e6379aa410d5d4c1e7729a72c3bdbbed1d7ff9c6a6e76daad1858e2cc9`（仅测试包，不入仓）。
- **x86_64（2C-3 当时快照）**：当时最终 `libzd_sv.so` 55,080 B，SHA-256 `85e2037edb70ee99db67c0c6aa9b69d3f9ace715e98063c99a9feba3e0e12d96`，NDK r27.2 编译通过；当时未在 x86_64 模拟器复跑新用例。后续 §3.13/§3.14 已改为非 aarch64 初始化 fail-closed，当前只保留 NDK 编译检查（5,840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`，不用于运行），不再补跑模拟器用例。
- **残余（2C-3 当时快照；当前以 §3.14 末条为准）**：当时 `/proc/self/maps`、`/proc/self/cmdline`、`/proc/self/environ`、`/proc/self/fd/*` 仍为宿主 procfs 共享视图；随后 §3.13 已拒绝 `cmdline`/`environ`/`cwd`/`auxv`/`fdinfo`，§3.14 已过滤 `/proc/self/fd` 中 `>=900` 的内部 fd 目录项，当前仍剩 `maps`、`status`/`comm`/`task`/`root`、`attr/current` 与 guest `/proc/self/fd/<n>` 自身视图；完整隔离仍需合成 procfs/pid namespace。`/sys` 仍仅放 3 个 CPU 枚举文件，按需扩展。

### 3.11 第 3 步：App 域性能基线、可开关统计与基准脚本（2026-12-27，非阻断趋势）

- **范围**：`zd_sv.c` 增加 `ZD_SV_STATS=1` 可开关统计；`tools/proot-fixtures/bench_proot.c` 增加向后兼容的 `--only <scenario>`；`tools/zd-sv/probe/` 打包静态第一方 bench 夹具并新增 `zd_mode=bench` 模式；新增 `tools/zd-sv/bench-zd-sv.sh` 与 `bench_summary.py`。不改 `main`/`v0.2.7`/生产产物、不 push、不新增第三方依赖。
- **统计实现**：仅在构造时读取 `ZD_SV_STATS=1`；关闭时只保留可预测分支，trap 列表与正常路径不变。开启时额外 trap `exit_group`，退出前经原始 `write(2)` 向 stderr 输出单行 `ZD_SV_STATS ...`；统计 trap 总数、各 syscall 次数、`resolve_abs_ex` 调用/组件步数/内部 symlink 读取、`/proc/self/fd` 反查次数、策略检查次数、exec/vfork/clone3 次数。fork 子进程不重复输出；多线程计数非原子、仅作近似；`exec_100` 的 100 个子进程 execve 不汇总，主进程行内 `exec=1` 为 launcher 自身交接。
- **真机条件**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `untrusted_app_34`、`Seccomp: 2; Seccomp_filters: 1`（`AD3J023824001723`）；原生与 zd_sv 使用同一静态第一方夹具、同一 App 域，每场景 1 轮预热 + 5 轮取中位数并记录范围。
- **读数**（2026-12-28 复跑；设备频点/热状态有波动，仅作趋势）：

| 场景 | 原生中位数（范围） | zd_sv 中位数（范围） | 倍数 |
|---|---:|---:|---:|
| `open_close` | 2.63 µs（2.31–3.17） | 8.31 µs（7.44–8.99） | 3.16x |
| `stat` | 1.53 µs（1.51–1.78） | 8.43 µs（7.37–8.75） | 5.49x |
| `readlink` | 2.67 µs（1.90–3.14） | 7.26 µs（6.45–7.93） | 2.72x |
| `open_read_close` | 7.35 µs（3.34–8.91） | 10.24 µs（9.07–13.53） | 1.39x |
| `walk_2000` | 5.18 µs（3.30–6.06） | 12.72 µs（11.36–12.78） | 2.46x |
| `exec_100` | 1.42 ms（0.84–1.96） | 3.75 ms（3.19–4.36） | 2.64x |
| `mt_open_4x` | 2.18 µs（2.09–2.32） | 3.38 µs（3.09–3.93） | 1.55x |

- **zd_sv 统计**（单进程主进程快照）：`open_close` traps=10016 / openat=10006 / resolve=10010 / steps=30018；`stat` traps=10016 / newfstatat=10001 / steps=30018；`readlink` traps=10016 / readlinkat=10000（resolver 不跟随末尾 symlink，故 symlinks=0）；`open_read_close` traps=3016 / openat=3006；`walk_2000` traps=6139 / newfstatat=6061 / openat=69；`exec_100` traps=16（主进程，仅含 launcher 交接）；`mt_open_4x` traps≈12039 / openat≈12005 / steps≈35428（并发近似）。绝对路径 `/bench/data/x.txt` 每次解析 3 个组件（`steps≈3×resolve`），路径解析仍是主要耗时来源；`fdlookup=0` 仅在绝对路径场景成立，相对路径 dirfd 场景才会触发 `/proc/self/fd` 反查。
- **结论**：文件类操作约 7–13 µs/op，较旧 `zd_proot` 真机基线（open_close 160 µs、stat 101 µs、readlink 75 µs、walk 63 µs）快约 5–19 倍；相对同域原生约 1.4–5.5 倍。`mt_open_4x` 3.38 µs 接近单线程 `open_close` 8.31 µs 的并发分摊，说明多线程可并行；`exec_100` 4.72→2.64 倍区间，受设备频率波动影响大。下一优化优先级应为减少路径解析组件/转发 syscall 次数（如路径缓存或更短的解析路径），而不是先扩大 trap 覆盖。
- **复现**：`ANDROID_SERIAL=<serial> bash tools/zd-sv/bench-zd-sv.sh`（默认 5 轮，内部构建探针 APK、部署库、跑完后清理设备上的 benchmark 夹具；`ZD_SV_BENCH_KEEP_OUT=1` 保留输出）。
- **回归**：既有全量探针（含 `SMOKE_POLICY`、`SMOKE_PATHFUZZ`、APT/DPKG/PYTHON/NODE/NPM/UV）在新增统计代码后重新通过：`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；统计关闭时行为不变。最终 arm64 `libzd_sv.so` 59,552 B，SHA-256 `d5be8df126c2f161dd451f5df7bc82da8778ee3cd925bc4b0ebac348aca3d4b6`；x86_64 `libzd_sv.so` 63,104 B，SHA-256 `2dc49fc743342e8c851d38be2314421600aef4befd1c28ccb42a41447eb8aabd`（仅编译）。探针 APK 内静态 arm64 bench 432,776 B，SHA-256 `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`（仅测试包，不入仓）。
- **未做/边界**：未设回归阈值（先做非阻断趋势）；未做逐 trap 计时/编译器插桩覆盖率；未与 `zd_proot` 同轮重跑（旧读数来自 §6.47，仅作方向）；未验证 x86_64 模拟器上的 bench 模式与 stats。

### 3.12 第 2 步 2C 残余补齐：AF_UNIX peer 回写、openat2 resolve 标志、扩展映射回收（2026-12-28，真机 App 域通过）

- **范围**：`tools/zd-sv/zd_sv.c`（新增 trap 与回写、openat2 标志、扩展文件型映射回收、stats 列表）、`tools/zd-sv/smoke-paths.sh`（+20 项 `PATH_OK`）、`tools/zd-sv/smoke-exec.sh`（memfd 映射压力与 `file_maps` 断言）；仍只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **AF_UNIX peer 地址回写（trap 47→51）**：
  - 新增 trap `recvfrom`/`recvmsg`/`accept`/`accept4`（`trap_jeq` 容量 64 不变，列表按实际 trap 数同步），在 `getsockname`/`getpeername` 之外对 `recvfrom` 的 `src_addr/addrlen`、`recvmsg` 的 `msghdr.msg_name/msg_namelen`、`accept`/`accept4` 的 peer sockaddr 做 guest 路径回写。
  - 真机 aarch64 直接 `accept(202)` 返回 `ENOSYS`，因此 `accept` 内部统一转发 `accept4(fd, addr, len, 0)`；`accept4` 保留调用方 flags。
  - stats 命名表同步新增 4 项。
- **openat2 resolve 标志**：
  - 新增 `RESOLVE_NO_XDEV`（按 bind/rootfs 挂载归属比较，跨挂载返回 `-EXDEV`，不检测 rootfs 内部子挂载）、`RESOLVE_NO_MAGICLINKS`（`/proc` bind 内 symlink 拒绝 `-ELOOP`）、`RESOLVE_BENEATH`/`RESOLVE_IN_ROOT`（新增 `resolve_rooted_ex`，从 dirfd/cwd 本身出发：`BENEATH` 禁止绝对路径、`..` 越基址、绝对 symlink、越界 symlink；`IN_ROOT` 将绝对路径和绝对 symlink 重新锚定到基址并钳制 `..`）、`RESOLVE_CACHED` 恒返回 `-EAGAIN`（不判断内核 dcache）；未知 flag 或 `IN_ROOT|BENEATH` 同时设置返回 `-EINVAL`。
  - 当前 `BENEATH`/`IN_ROOT` 仅在 rootfs 树内支持；bind 基址或从 `/` 进入 bind 根 fail-closed 返回 `-EACCES`/`-EXDEV`。`resolve_abs_ex` 增加 `no_magiclinks` 形参，`resolve_at_ex` 保留原签名并由 `resolve_at_ex_flags` 承载新参数。
- **exec 映射回收扩展**：`anon_find_cb` 改为 `guest_map_find_cb`，`reclaim_guest_anon_mappings` 保留原函数名但候选范围扩到无名/`[anon:*]`、`/memfd:*`、`/dev/zero`、rootfs 宿主路径与所有 bind 宿主路径；仍受基线快照与 keep-set 保护，基线缺失/溢出 fail-closed。
- **新增回归**：
  - `smoke-paths.sh` 增至 54 项 `PATH_OK`：新增 `unix_peer_rewrite`（DGRAM `recvfrom`/`recvmsg`、STREAM `accept4`/原生 `SYS_accept`）与 openat2 flag 用例（`BENEATH` inside/dotdot/symlink/abs、`IN_ROOT` abs/dotdot/abs-symlink/no-escape、`NO_XDEV` bind/rootfs、`NO_MAGICLINKS`、`CACHED` EAGAIN、`IN_ROOT|BENEATH` EINVAL、unknown EINVAL、bind base denied）。
  - `smoke-exec.sh` 的 Python 自 exec 链每轮额外创建 1 MiB `os.memfd_create` + `mmap` 映射并关闭 fd，输出 `file_maps=`；断言 `EXEC_CHAIN_file_maps_MAX <= 1`。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。首次全量探针仅 `PATH_FAIL unix_accept_raw_peer_rewrite fd=-1 errno=38`，改为内部转发 `accept4` 后第二次全量探针通过：`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/`SMOKE_PATHFUZZ`/`SMOKE_POLICY` 全 exit 0，`PATH_OK` 54 项、`ZD_SV_PATHS_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；exec 链 `total_maps` spread=2、`anon_maps` spread=2、`vmsize_kb` spread=8 KB、`file_maps_MAX=0`、`EXEC_CHAIN_MAPS_STABLE=1`；pathfuzz 读数 `948 cases / 240 corpus / 498 cells / 139 novel / 209 escape checks`，逃逸/绕过/正常操作断言全过。最终 arm64 `libzd_sv.so` 66,608 B，SHA-256 `2b64714ad8b784fc82d4d505322944ad3df7af14be6d5867dd2f5ae5bd07ea1e`；探针 APK 414,403 B，SHA-256 `7144b4064be9806f1e0de84e3835540042c1792957680993491745fd38d936f8`（仅测试包，不入仓）。
- **性能复核**：改后复跑 `bench-zd-sv.sh`（5 轮）`FAILS=0`、`ZD_SV_BENCH_OK`，7 场景倍数 1.58–5.13x，与 §3.11 同量级；非正式基线、不设阈值。
- **x86_64（2C 残余补齐当时快照）**：当时最终 `libzd_sv.so` 70,704 B，SHA-256 `4826520ec06f205d65edd96e8fb4e4886c86e2cfd783a7b22899bf0bfef216f4`，NDK r27.2 仅编译通过，当时未在 x86_64 模拟器复跑新用例；后续 §3.13 起已改为非 aarch64 初始化 fail-closed，当前仅编译检查（当前产物 5,840 B / `25c4…`，不用于运行）。
- **残余/未做（2C 残余补齐当时快照；后续见 §3.11、§3.13、§3.14）**：`/proc/self/maps`/`cmdline`/`environ`/`fd/*` 当时仍共享宿主 procfs（后续 `cmdline`/`environ`/`cwd`/`auxv`/`fdinfo` 已拒绝，`/proc/self/fd` 枚举已过滤内部 fd，仍剩 `maps`/`status`/`comm`/`task`/`root` 与 guest `fd/<n>`）；`/sys` 白名单仅 3 个 CPU 文件；`postinst` 脚本执行/联网安装在 App 域仍未验证（探针无 INTERNET 权限）；`resolve_at_ex` 的 `RESOLVE_CACHED` 恒 `-EAGAIN` 仅保语义不加速；`openat2` `BENEATH`/`IN_ROOT` 不支持 bind 基址；`recvfrom` 等坏指针已在 §3.14 统一安全拷贝为 `EFAULT`。当时还写“未做 syscall 计数/性能基准”：§3.11/§6.58 已补 `ZD_SV_STATS=1` 与旧代码 7 场景基线；当前 `ec12e73` 加入安全拷贝等改动，正式新基线待 review 收口后重跑。

### 3.13 review 修复与回归：内部 fd 隔离、TOCTOU 收紧、exec/信号语义与 fail-closed（2026-12-28，真机 App 域通过）

- **范围**：针对冻结候选 `c0cf8e6` 的只读 review（P0/P1 及可行 P2），修改 `tools/zd-sv/zd_sv.c`、`tools/zd-sv/smoke-paths.sh`（+9 项 `PATH_OK`，总数 54→63）、`tools/zd-sv/smoke-exec.sh`（`test_exec_semantics()` +5 项 `EXEC_OK`）；只提交在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **威胁模型（本原型定位）**：`SECCOMP_RET_TRAP + SIGSYS` 在 guest 同一进程地址空间内运行，过滤器只按指令指针位于 gate 区间放行，且未拦截 `mprotect`/`mmap`/`munmap`。因此 **进程内原型只防误操作与非恶意 guest 的越界访问，不作为恶意 guest 的安全隔离边界**；若需要防恶意 guest，必须改为独立进程/独立地址空间并补映射白名单。本轮 review 的 P0/P1 修复均在此定位下收紧。
- **内部 fd 隔离（P0）**：`zclaim_internal_fd_raw` 用 `F_DUPFD_CLOEXEC` 把 `g_rootfd`/`g_binds[].fd` 提升到 `ZD_INTERNAL_FD_MIN=900` 以上并登记 `g_retained`；`ensure_rootfd`/`ensure_bindfd` 在每次使用前可恢复，不再只在 `g_spawn_child` 时建立。trap `close`/`close_range`/`dup`/`dup3`/`fcntl`，拒绝 guest 关闭/复用/修改内部 fd；`close_range` 按区间分段跳过内部 fd；`/proc/self/fd/<n>` 对内部 fd 的目录项与 `readlink` 隐藏。
- **路径 TOCTOU 与 fd 泄漏（P0/P1）**：新增 `open_pinned_final`（`O_PATH|O_NOFOLLOW` 后 `fstat` 判 symlink，竞态返回 `-EAGAIN`）、`open_final_atomic`（follow 路径带 `O_NOFOLLOW` 并对 `O_PATH` 结果做 `fstat` 校验）、`resolution_proc_path`/`fd_proc_path`；`resolve_abs_ex`/`resolve_at_ex_flags_xdev` 统一 fail-cleanup 关闭 owned fd，且不再自行拼宿主路径字符串后重解析；路径型 syscall（`openat`/`openat2`/`newfstatat`/`statx`/`faccessat*`/`chdir`/`truncate`/xattr/`statfs`/`inotify_add_watch`/`fchmodat*`/`fchownat`/`utimensat`/`unlinkat`/`mkdirat`/`mknodat`/`symlinkat`/`renameat*`/`linkat`/`readlinkat`）切到最终组件 pin 或 `(dfd, name)` + proc 路径；`linkat` follow 用 pin() 防止宿主硬链；`AT_EMPTY_PATH` 与 `utimensat(fd, NULL)` 补 guest fd/策略校验（非法 fd `EBADF`、受保护路径 `EACCES`）。
- **openat2 语义**：`RESOLVE_NO_XDEV` 在解析途中记录当前挂载归属，绝对 symlink 重启后挂载归属变化返回 `-EXDEV`（覆盖 `/proc/self/root/etc/...` 中途跨挂载）；`resolve_rooted_ex` 支持 `no_magiclinks`（`/proc` 下返回 `-ELOOP`）；`how` 结构长度校验（`<24` EINVAL、`>24` E2BIG）并拷贝到内核本地 `how2`；follow 加 `RESOLVE_NO_SYMLINKS` 并在 `ELOOP` 时重解析。
- **exec / 信号 / vfork（P1）**：`zd_close_cloexec_fds` 扫描 `/proc/self/fd` 关闭 `FD_CLOEXEC` fd（保护内部 fd）；`zd_reset_guest_signals` 把已捕获信号处置重置为 `SIG_DFL`（保留 `SIG_IGN`）、禁用 altstack、删除 POSIX 定时器；trap `rt_sigaction` 记录 guest 处置，`rt_sigprocmask` 曾以 `g_guest_sigmask` 影子维护掩码（§3.14 已改为每线程内核掩码真源并删除该全局变量），同时更新 `rt_sigreturn` 的 `uc_sigmask`；`zd_notify_exec_parent` 统一通知，unmap 后映射失败在 `exit_group(127)` 前写负 errno；`exit`/`exit_group`/`timer_create`/`timer_delete` 纳入 trap；`execveat(AT_EMPTY_PATH)` 只允许 guest 路径或 `/memfd:`（无效 fd `EBADF`、非 guest fd `EACCES`）；`emulate_vfork_clone` 在子进程未通知即退出时由父进程 `wait4` 回收并返回错误。
- **初始化与架构 fail-closed（P1）**：`ZD_SV_ROOT` 缺失时仍 no-op；设置后 `realpath` root、规范化 bind（`guest=host`、尾斜杠）、claim fd、读取初始 sigmask；任一步失败、`sigaction` 失败或 `install_filter()!=0` 一律 `_exit(127)`；非 aarch64 构建在设置 `ZD_SV_ROOT` 时直接 `_exit(127)`（x86_64 只保留编译检查，不再作为运行实现或受保护实现）。
- **AF_UNIX（P2）**：`translate_unix_sockaddr` 重写并接入 bind（保留父目录 fd，构造 `/proc/self/fd/<dfd>/<name>`）；connect/send 用 `open_pinned_final` 固定最终 socket inode 后传 `/proc/self/fd/<pfd>`；`rewrite_unix_sockname` 经 `unix_stored_to_guest` 支持 rootfs/bind 路径回写；`sendmmsg` 改为逐条 translate+sendmsg，保留逐条部分成功语义。
- **trap 列表**：aarch64 实际 61 项（§3.13 的 60 项 + §3.14 新增 `getdents64`；含 `vfork`；`exit_group` 常驻 trap），新增 `close`/`close_range`/`dup`/`dup3`/`fcntl`/`exit`/`exit_group`/`timer_create`/`timer_delete`/`getdents64`，移除 stats-only `exit_group` 特例；`install_filter` 增加 `ntrap>=64` fail-closed 校验。
- **新增回归**（真机 App 域新增 9+5 项均过）：`smoke-paths.sh` 增加 `internal_fd_close_denied`、`internal_fd_readlink_denied`、`close_range_skips_internal`、`rootfd_alive_after_close_range`、`bindfd_alive_after_close_range`、`toctou_final_swap_no_escape`（并发在普通文件与 `/proc/self/cmdline` symlink 间原子替换最终组件，反复 open 不得读到非 `SAFE_RACE_CONTENT` 数据）、`openat2_no_xdev_mid_mount`、`error_path_fd_no_leak`（300 轮失败路径后 `/proc/self/fd` 数量不增）、`proc_self_new_denied`（`cwd`/`auxv`/`fdinfo` 拒绝）；`smoke-exec.sh` 增加 `exec_closes_cloexec_fd`、`exec_resets_sigaction`、`exec_preserves_sigmask_block`、`exec_sigmask_unblock_persists`、`vfork_spawn_error_reported`。
- **真机验证**（PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34`）：`run-probe.sh /tmp/zdsv-out-review` 全量通过，`SMOKE`、`SMOKE_FULL`、`SMOKE_MT`、`SMOKE_EXEC`、`SMOKE_GAPS`、`SMOKE_INSTALL`、`SMOKE_PATHS`、`SMOKE_PATHFUZZ`、`SMOKE_POLICY` 全 exit 0；`PATH_OK` 63 项、`EXEC_OK` 34 项、`POLICY_CHECKS=50`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；pathfuzz 仍为 `948 cases / 240 corpus / 498 cells / 139 novel / 209 escape checks`；exec 链 `file_maps_MAX <= 1` 断言通过。最终 arm64 `libzd_sv.so` 79,832 B，SHA-256 `5075fda541d338e3e78135b7816594338998aa57ea1f17997acc1332f3291a39`；x86_64 NDK r27.2 仅编译通过（因非 aarch64 初始化直接 fail-closed，产物被优化为 5,840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`，不用于运行）。
- **未修/残余（P2 及本轮边界）**：`AF_UNIX` 的 `translate_unix_sockaddr`、`sendmsg`/`sendmmsg`/`recvfrom`/`recvmsg`/`accept` 曾直接解引用 guest 指针，坏指针可能得到 `SIGSEGV` 而非 `EFAULT`（已在 §3.14 经 `process_vm_readv/writev` 安全拷贝统一修复并有 `smoke-userptr.c` 真机回归）；`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr` 等 fd 型元数据 syscall 未纳入 trap（路径型入口已做 fd/策略校验）；`AT_RANDOM` 每次 exec 复用、`open_guest_file_follow` 不检查 execute 位、`set_robust_list` 返回 0；bind 下 socket peer 回写未单独真机测试（现有 unix peer 用例在 rootfs `/tmp`）；x86_64 不再运行 smoke16/新用例（仅编译检查）；TOCTOU 用例为并发压力回归，不构成形式化证明。

### 3.14 第三轮 review 修复：信号掩码/`sa_mask`、AF_UNIX 保留 fd、坏指针 `EFAULT` 与 P2 收口（2026-12-28，真机 App 域通过）

- **范围**：针对二次 review 对 `85c6e4b` 的只读审查，修改 `tools/zd-sv/zd_sv.c`、`tools/zd-sv/smoke-paths.sh`、`tools/zd-sv/smoke-exec.sh`、新增 `tools/zd-sv/smoke-signals.c` 与 `tools/zd-sv/smoke-userptr.c`、`tools/zd-sv/probe/build-probe.sh`、`tools/zd-sv/probe/run-probe.sh`、`tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java` 与文档；全部改动只在本地 `proto/zd-sv` 提交，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **P1-1 `rt_sigprocmask` 改为每线程内核真源**：删除全局 `g_guest_sigmask` 影子；每次调用先用 `gate6(__NR_rt_sigprocmask, 0, NULL, &kcur, 8, ...)` 读取当前线程真实掩码，剔除 SIGSYS 后作为 guest 可见旧掩码；`SIG_BLOCK`/`SIG_UNBLOCK`/`SIG_SETMASK` 基于该掩码计算，写回时再次剔除 SIGSYS 并同步 `uc->uc_sigmask`，不再用进程级影子覆盖信号处理器自动加的 `sa_mask`/当前信号位或破坏多线程 per-thread 语义。旧掩码写回与新掩码读入改用安全拷贝辅助函数（坏指针返回 `-EFAULT`）。
- **P1-2 `rt_sigaction` 清除 `sa_mask` 中的 SIGSYS**：转发前把 guest `struct zd_ksigaction.mask` 的 SIGSYS 位清零并传清理后的本地结构；记录清理后的 handler/flags，避免 `sigfillset(&sa.sa_mask)` 在信号处理器期间阻塞 SIGSYS 导致 seccomp 翻译失效。C 级回归安装带 `sigfillset` 的 SIGUSR1 handler，并在 handler 内执行被 trap 的 `openat/read/close`、查询 `sa_mask`/当前信号位与 `SIGSYS` 隐藏、在 handler 内 UNBLOCK/BLOCK SIGUSR2，真机通过。
- **P1-3 AF_UNIX bind 保留 fd 与 socket 生命周期绑定**：第一版 bind 成功后立即释放 retained fd，导致内核保存的 `/proc/self/fd/N/name` 在关闭 fd 后无法翻译回 guest 路径（probe3 的 `getsockname`/`recvfrom`/`recvmsg`/`accept`/`accept4` 出现 5 个 `PATH_FAIL`）。最终实现新增 `ZD_MAX_BOUND_SOCKS=256` 与 `g_bound_socks[]`，bind 成功后保留父目录 retained fd 并与 socket fd 绑定；拦截 `close`/`dup`/`dup2`/`dup3`/`fcntl(F_DUPFD/F_DUPFD_CLOEXEC)`/`close_range`/exec 的 `zd_close_cloexec_fds`，在最后一个 socket fd 引用关闭或 exec 关闭时 `unretain_internal_fd`，bind 失败立即释放。新增 48 轮 bind/unlink 回归与 bind 最终组件 symlink（`unix_bind_final_symlink_no_follow`）回归均真机通过。
- **P2 修复**：
  - seccomp filter 架构不匹配从 `ALLOW` 改为 `SECCOMP_RET_KILL_PROCESS`（头文件缺失时退回 `SECCOMP_RET_KILL`），filter 层真正 fail-closed；`zdsv_init` 的非 aarch64 `_exit(127)` 保持不变。
  - `resolution_proc_path` 对解析结果为 `"."` 的路径（如 `/tmp/.`、尾斜杠目录）追加 `/.`，修正 `l*xattr` / `inotify_add_watch(DONT_FOLLOW)` 对 proc magiclink 自身操作的问题；`lxattr_dot_directory` 真机通过。
  - 新增 `getdents64` trap 与 `getdents64_filter`：对 `/proc/*/fd` 目录枚举跳过 `is_internal_fd` 的目录项，并拒绝 guest 用内部 fd 调用 `getdents64`；重入循环避免过滤后返回 0 提前结束；`internal_fd_dirent_hidden` 真机通过。
  - `openat2` 在 `RESOLVE_IN_ROOT|RESOLVE_NO_XDEV` 且绝对路径时按 dirfd 计算 `base_guest`（不再固定为 `/`）；`BENEATH`/`IN_ROOT` 的 bind 基址仍 fail-closed `EACCES`（登记残余）；新增 `openat2_in_root_no_xdev_bind_denied`（`fd_proc` + `/status` + `IN_ROOT|NO_XDEV` 返回 `EACCES`，不再误报 `EXDEV`）真机通过。
  - 删除无调用者的 `resolve_abs_host_path`/`resolve_at_host_path` 与包装函数 `policy_finish_resolve`/`open_guest_file`/`do_execve`，删除 `handle_syscall` 重复的 `dup2`/`dup3` 分支；NDK r27.2 以 `-Wall -Wextra` 编译 arm64 无告警。探针 `MainActivity` 的 `hasSmoke16` 在 x86 ABI 下跳过 `SMOKE16`/`TARGET16`。
  - 文档同步：`/proc/self/cmdline`/`environ`/`cwd`/`auxv`/`fdinfo` 已拒绝，`maps` 与 guest `fd/<n>` 仍可见；`g_retained` 只登记临时保留 fd，root/bind fd 由 `g_rootfd`/`g_binds[].fd` 直接保存；`ZD_SV_BINDS` 为 `guest=host`。
- **P2-6 用户指针坏指针统一 `EFAULT`**：新增 `zdsv_user_read`/`zdsv_user_write`（经 `process_vm_readv`/`process_vm_writev` 对自身做内核校验拷贝）、`zdsv_user_strcpy`（按页边界分块读取 NUL 结尾字符串，避免有效字符串位于映射页末尾时读取下一未映射页）与 `zdsv_copy_user_vec`（复制 `execve`/`execveat` 的 argv/envp 指针数组和字符串）。已覆盖路径族（`openat`/`newfstatat`/`readlinkat`/`statx`/`faccessat*`/`openat2`/`statfs`/`inotify_add_watch`/`chdir`/`truncate`/xattr 路径族/`unlinkat`/`mkdirat`/`mknodat`/`fchmodat*`/`fchownat`/`utimensat`/`symlinkat`/`renameat*`/`linkat`）、`rt_sigprocmask`/`rt_sigaction`/`openat2 how`、`timer_create`、`getcwd` 写回、AF_UNIX 的 `translate_unix_sockaddr`/`rewrite_unix_sockname` 与 `sendmsg`/`sendmmsg`/`recvmsg`/`getsockname`/`recvfrom`/`accept` 的 sockaddr/msghdr/addrlen 读写，以及 `execve`/`execveat` 的路径与 argv/envp。新增 `smoke-userptr.c` 对路径、信号、AF_UNIX、`openat2`、`exec` 坏指针（`(void*)1`）及页尾有效字符串做 C 级回归，真机输出 `ZD_SV_USERPTR_REGRESS_OK`；同时确认 App 域允许对自身调用 `process_vm_readv`。
- **真机验证**（PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`）：`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh /tmp/zdsv-out-review10` 全量通过，`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/`SMOKE_PATHFUZZ`/`SMOKE_POLICY` 与工具段全部 exit 0，`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；`PATH_OK` 68 项（63+5：`unix_bind_retained_fd_released` 48 轮、`internal_fd_dirent_hidden`、`lxattr_dot_directory`、`openat2_in_root_no_xdev_bind_denied`、`unix_bind_final_symlink_no_follow`），`EXEC_OK` 35 项（34+`sigmask_per_thread_independent`），C 级回归输出 `ZD_SV_SIG_REGRESS_OK` 与 `ZD_SV_USERPTR_REGRESS_OK`，`EXEC_TESTS_FAIL=0`，`POLICY_CHECKS=50`；pathfuzz `948 cases / 240 corpus / 498 cells / 139 novel / 209 escape checks`。最终 arm64 `libzd_sv.so` 84,424 B，SHA-256 `ea19373828fb8736e067d80c91c93bbab7046b630e2168be6469d909bd3473a7`；x86_64 NDK r27.2 仅编译通过，产物 5,840 B（因非 aarch64 初始化 fail-closed 被优化），SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`，不用于运行。
- **仍存在的原型边界（非第三轮 review P0/P1/P2，未在本轮扩围）**：`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr` 等 fd 型元数据 syscall 未 trap；`/proc/self/maps` 与 guest `/proc/self/fd/<n>` 仍共享宿主 procfs 视图（完整隔离需合成 procfs/pid namespace）；`/sys` 白名单仅 3 个 CPU 文件；`postinst`/联网安装在 App 域未验证（探针无 INTERNET 权限）；`RESOLVE_CACHED` 恒返回 `-EAGAIN` 未加速；`BENEATH`/`IN_ROOT` 的 bind 基址仍 fail-closed `EACCES`；`pidfd_getfd` 等未 trap syscall 复制内部 fd 的边界已登记；`AT_RANDOM` 每次 exec 复用、`open_guest_file_follow` 不检查 execute 位、`set_robust_list` 返回 0、bind 挂载点下 socket peer 回写未单独真机验证；x86_64 仅编译检查。

### 3.15 第四轮 review 修复：临时信号掩码、AF_UNIX 地址身份、并发 exec 与 P2 语义收口（2026-12-28，真机 App 域通过）

- **范围与基线**：基于 `ec12e73`/`981ef55` 的第四轮只读 review，修改 `tools/zd-sv/zd_sv.c`、新增 `tools/zd-sv/smoke-review4.c`（20 项 C 级真调用回归），并接入 `probe/build-probe.sh`、`probe/run-probe.sh`、`MainActivity.java`、`smoke-exec.sh`；不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号，不引入第三方依赖，本地提交 `10368e8`，不 push。
- **P1-1 临时信号掩码不再挡 SIGSYS**：trap 新增 `rt_sigsuspend`/`rt_sigtimedwait`/`ppoll`/`pselect6`/`epoll_pwait`/`epoll_pwait2`（`zd_sv.c:4580-4660`），对每个传入 sigset 走安全拷贝、校验长度并把 `SIGSYS` 位清零后再转发；`pselect6` 第 6 参数嵌套 `sigmask` 按 64 位布局拷贝并校验 `ss_len`；`rt_sigreturn` 走 trap（`zd_sv.c:5686-5691`），`zdsv_sanitize_rt_sigreturn`（`zd_sv.c:5641-5657`）在恢复前清洗信号帧 `uc_sigmask` 的 SIGSYS 位；`sigsys_handler` 入口同步清洗 `ucontext.uc_sigmask`（`zd_sv.c:5663-5669`），`rt_sigprocmask` 校验后剔除 SIGSYS（`zd_sv.c:4663-4718`），exec 成功路径强制清当前线程掩码并在 `do_execve_fd` 终止兄弟线程前调用 `zd_force_sigsys_unblocked`（`zd_sv.c:2798-2810`、`2981`、`4871-4876`）；线程终止仍用线程定向 SIGSYS，但对外部可见的 SIGSYS 掩码不再能被 guest 临时/永久置位，exec 后线程组 leader zombie 通过 `task_is_zombie` 跳过（`zd_sv.c:2566-2598`），`zdsv_user_read/write` 改用当前线程 TID 寻址 `process_vm_*`（`zd_sv.c:1866-1890`），避免非主线程 exec 后组 leader zombie（`mm=NULL`）导致 `EFAULT`。
- **P1-2 AF_UNIX 地址身份与 fd 生命周期**：`bind` 不再使用 `/proc/self/fd/<parent_fd>/<name>` 作为持久地址，而是直接构造稳定宿主路径（`dirhost + "/" + name`，`zd_sv.c:3440-3467`）；`connect`/`sendto`/`sendmsg`/`sendmmsg` 仅瞬态 pin 最终 socket fd 并通过 `/proc/self/fd/N` 传入，syscall 返回即关闭（`zd_sv.c:3470-3503`）。因此 accepted fd 无需登记、listener 关闭不影响已 accept 的 `getsockname`、跨进程 `getpeername` 不依赖接收方 fd 表；旧的 `g_bound_socks`/`g_retained` 上限表已整体删除（无 32/256 容量上限、无静默丢跟踪）。`unix_stored_to_guest`（`zd_sv.c:3511-3519`）只接受 rootfs/bind 宿主路径到 guest 路径的映射，显式拒绝 `/proc/self/fd/` 与 ` (deleted)`，映射失败 fail-closed（不向 guest 泄漏内部字符串）；`unix_copy_addr_to_guest`（`zd_sv.c:3563-3578`）对地址/长度写回检查 `zdsv_user_write` 并传播 `-EFAULT`，不再吞写回错误；`recvmmsg` 纳入 trap 并逐条回写 `msg_name`/`msg_namelen`/`msg_len`（`zd_sv.c:4149-4257`）；`sendmmsg` 对每个 `msg_name` 做同样翻译（`zd_sv.c:3959-4014`）。
- **P1-3 并发 exec 串行化与共享缓冲生命周期**：新增进程级原子 owner 锁 `exec_lock_acquire/release/reset_after_exec`（`zd_sv.c:2522-2550`），`handle_syscall` 的 `execve/execveat` 在拷贝参数前加锁、失败释放、成功后解锁（`zd_sv.c:4734`、`4871-4887`）；`g_exec_arg_buf`/`g_exec_user_buf`/`g_exec_user_argv`/`g_exec_user_envp`/`argv/envp/new_argv/new_env/shebang` 缓冲以及首次 `snapshot_base_maps()` 均在锁内使用（`zd_sv.c:2943-2977`、`3003`），两个线程同时 exec 只会有一个成功替换地址空间，其余线程由 owner 的 `g_exec_kill_owner`（原子读写，`zd_sv.c:2652-2667`、`5672-5679`）终止；`exec_concurrent_stress` 覆盖双线程并发 exec 长 argv、exec 与 fork/posix_spawn、exec 与信号处理并发。
- **P1-4 sendmmsg `vlen > 1024`**：删除整体透传分支；按内核 `UIO_MAXIOV` 语义截断为 `min(vlen, 1024)`，逐条安全读取 `mmsghdr`、翻译 AF_UNIX 地址并以 `sendmsg` 发送、回写 `msg_len`（`zd_sv.c:3959-4014`）；`vlen=1025` 且第 1025 项指向宿主哨兵的回归确认不再触碰宿主命名空间。
- **P2 收口**：
  - `openat`/`openat2` 的 `O_CREAT|O_EXCL` 在最终组件为 symlink（悬空或已存在目标）时不跟随并返回 `-EEXIST`（`zd_sv.c:5457-5490`、`4404/4460-4464`）。
  - exec 相对路径不再先做词法折叠：`make_guest_abs` 只拼接 cwd/base 与相对路径（`zd_sv.c:1795-1811`），由逐组件解析器按内核语义跟随 `symlink/..`；`execveat(dirfd,...)` 同样按 dirfd base 拼接（`zd_sv.c:4833-4845`）；shebang 递归路径继续走 `do_execve_path_depth`（`zd_sv.c:2862-2876`）。
  - `argv/envp` 上限从 128 扩至 `ZD_MAX_EXEC_VEC=16384`、参数字符串总量 `ZD_EXEC_STR_CAP=512 KiB`（`zd_sv.c:304-305`），所有拷贝处保留 `E2BIG` 边界检查，shebang 展开同上限；回归覆盖 129 与 1000 参数以及 shebang。
  - `zd_close_cloexec_fds` 改为两遍 `/proc/self/fd` 扫描（`zd_sv.c:2728-2789`），不再有固定 2048 上限，包含 fd 0/1/2 与 >2048 fd；内部 fd 由 `is_internal_fd` 保护。回归中 0/1/2 使用独特目标文件 + 识别 bionic `__libc_init_AT_SECURE` 重开的 `/dev/null`，高 fd（>2100）要求 `fcntl(F_GETFD)` 返回 `EBADF`。
  - guest `SIGSYS` 虚拟 disposition：`rt_sigaction(SIGSYS,...)` 读写 `g_guest_sigacts[SIGSYS]`，查询返回虚拟 disposition（默认 `SIG_DFL`，不返回内部 handler 地址），设置/查询都不得覆盖内部 trap（`zd_sv.c:4892-4960`）；真实 SIGSYS 仅在 `si_code == SYS_SECCOMP` 时翻译，非 seccomp 的 SIGSYS 由 `dispatch_guest_sigsys` 按 guest disposition 分发，`SIG_DFL` 终止、`SIG_IGN` 忽略（`zd_sv.c:5580-5634`、`5680-5684`）。
  - `rt_sigprocmask` 先校验 `sigsiz`/`how`/新集合指针与大小，再读取并写回 `oldset`（`zd_sv.c:4663-4718`）。
  - `rewrite_unix_sockname` 的写回错误由 `unix_copy_addr_to_guest` 传播并返回 `-EFAULT`（`zd_sv.c:3563-3578`、`4037-4087`）。
  - `close_range(UNSHARE)` 在拆分内部 fd 区间前显式用内部 fd 触发内核 `CLOSE_RANGE_UNSHARE|CLOSE_RANGE_CLOEXEC`，即使请求范围只包含内部 fd 也始终产生内核 unshare 副作用（`zd_sv.c:3675-3686`）。
  - `newfstatat(fd,"",AT_EMPTY_PATH)` 对 pipe/socket 等 `O_PATH` 不可达的 fd 直接转发给内核，不再因路径解析返回 `EBADF`（`zd_sv.c:5438-5453`）。
  - bind 路径根 `..`（如 `/dev/../tmp/x.sock`）按 guest 根钳制解析并绑定到 `/tmp/x.sock`，回归 `unix_bind_root_dotdot` 通过；稳定宿主路径地址身份同时消除了该路径的旧 `/proc/self/fd` 依赖。
- **新增 C 级回归**（`tools/zd-sv/smoke-review4.c`，20 项，静态 aarch64 真调用）：`sig_temp_masks`、`sigsuspend_exec_kills_thread`、`exec_mask_cleared`、`signal_bad_ptrs`、`unix_accept_close_crossproc`、`unix_dup_close_range_exec`、`unix_cap_300_sockets`、`unix_recvmmsg_peer`、`unix_sendmmsg_vlen1025_sentinel`、`unix_bind_root_dotdot`、`exec_concurrent_stress`、`open_excl_symlink`、`exec_many_args_env_shebang`、`exec_relative_symlink_dotdot`、`cloexec_low_high_fds`、`guest_sigsys_virtual`、`sigprocmask_validate_order`、`unix_writeback_error`、`close_range_unshare`、`empty_path_pipe_socket`。对照 HEAD `981ef55` 的旧库运行同一套测试为 18/20 FAIL（仅 `signal_bad_ptrs` 与 `unix_dup_close_range_exec` 这类旧实现本已正确的回归守卫通过），改后 20/20 PASS。测试中 0/1/2 的 `EBADF` 直接观测受 bionic `__libc_init_AT_SECURE` 自动重开 `/dev/null` 限制，当前用“独特目标文件消失且 fd 指向 `/dev/null`”等价判定，>2100 fd 严格 `EBADF`。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`，`run-probe.sh /tmp/zdsv-out-review4-final` 全量通过：`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/`SMOKE_PATHFUZZ`/`SMOKE_POLICY` 与 APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全部 exit 0，`ZD_SV_REVIEW4_REGRESS_OK`（20/20 PASS）、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`、`SCRIPT_RC=0`；`PATH_OK=68`、`EXEC_OK=35`、`EXEC_TESTS_FAIL=0`、`POLICY_CHECKS=50`、pathfuzz `948 cases / 240 corpus / 501 cells / 142 novel / 209 escape checks`。
- **产物与门禁**：NDK r27.2 arm64/x86_64 均编译通过，`-Wall -Wextra`（arm64 与 x86_64）0 告警；最终 arm64 `libzd_sv.so` 90,256 B，SHA-256 `a0c238486552456c889d9c39875fc91bb13c28e826794d7a31efc88a1690e8ec`；x86_64 `libzd_sv.so` 5,840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（仅编译检查，非 aarch64 初始化 fail-closed，不用于运行）；测试构建产物不入库。`bash -n`、`git diff --check`、`check-security-gates.py`、`check-purity-and-deps.py` 通过。
- **未跑/边界**：x86_64 未运行模拟器用例（沿用 §3.14 仅编译检查口径）；16KB 真机/完整 rootfs 未重跑（本轮沿用 4KB 真机，`x86_64` 仅为编译检查）；0/1/2 的裸 ELF `fcntl(F_GETFD)==EBADF` 未另写 helper；其余既有原型边界（fd 型元数据 syscall、`/proc/self/maps` 与 guest `/proc/self/fd/<n>`、`BENEATH/IN_ROOT` bind 基址、`RESOLVE_CACHED` 未加速等）不在第四轮 review 范围内，保持登记。

### 残余风险

- 16KB 上 4KB `p_align` 的 ELF 经整段映射后，相邻段合并出的宿主页可能同时出现 R/W/X 并集（原型已修复覆盖问题，但未消除权限并集）。
- x86_64 分支自 §3.13 起在设置 `ZD_SV_ROOT` 时直接 `_exit(127)` fail-closed，只保留 NDK 编译检查，不再用于运行验证；16KB 场景目前仍缺 arm64 16KB 真机与完整 Debian rootfs 实测。
- guest 映射回收覆盖无名/`[anon:*]`、`/memfd:*`、`/dev/zero`、rootfs 与 bind 宿主路径的文件型映射；线程栈/TLS 保护使上一代 TLS/非主线程栈延迟一轮回收；`ET_EXEC` unmap 后映射失败只能 `exit_group(127)`（已在退出前向父进程写负 errno）；`AT_RANDOM` 每次 exec 复用、`open_guest_file_follow` 不检查 execute 位、`set_robust_list` 返回 0 等 exec 语义边界仍在（见 §3.13 未修/残余）。
- App 域对外层 seccomp 拦截的 syscall 只能优雅返回 `-ENOSYS`（不保证与原生 Android 行为逐位一致）；SELinux 拒绝的硬链改走复制兜底，语义与原硬链不同。
- `clone3` 新特性/pidfd 不支持，统一返回 `ENOSYS` 触发 glibc 回退；`vfork` 子进程在 exec 前再 fork 的共享通知页继承仍属极端路径；不可执行文件 `execve` 返回 `ENOEXEC` 而非 `EACCES`。
- 只 trap 61 项 syscall（aarch64 含 `vfork`，§3.14 新增 `getdents64`）；`open_tree`/`io_uring_setup` 统一返回 `ENOSYS`；AF_UNIX peer 地址回写覆盖 `recvfrom`/`recvmsg`/`accept`/`accept4`，坏指针已由 §3.14 安全拷贝统一转 `EFAULT`（真机 `smoke-userptr.c` 回归），bind 挂载点下 socket peer 未单独真机测试；`openat2` 已支持 `NO_XDEV`/`NO_MAGICLINKS`/`BENEATH`/`IN_ROOT`/`CACHED`，但 `BENEATH`/`IN_ROOT` 仅支持 rootfs 树内（bind 基址 fail-closed）、`CACHED` 恒 `-EAGAIN`；dirfd 路径反查在 rename/unlink 后的极端场景可能失真或失败收敛；`/proc`/`/sys` 已做白名单隐藏与只读收敛（2C-3）并在 §3.13 收紧 `/proc/self` 的 `cwd`/`auxv`/`fdinfo` 与内部 fd 暴露，但 `/proc/self/maps` 与 guest `/proc/self/fd/<n>` 仍共享宿主 procfs（`cmdline`/`environ`/`cwd`/`auxv`/`fdinfo` 已在 2C-3/§3.13 拒绝，内部 fd 目录项已由 §3.14 过滤）；fd 型元数据 syscall（`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr`）未纳入 trap；覆盖率驱动路径 fuzz 已做特征空间覆盖，已加可开关 syscall/解析计数（统计非原子、并发近似），但未做编译器代码覆盖率、逐 trap 计时与回归阈值。