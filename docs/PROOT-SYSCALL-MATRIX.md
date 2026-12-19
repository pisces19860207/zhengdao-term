# PRoot syscall 对照与回归矩阵（P5 第 29 项）

实现：`rust/proot/src/tracer.rs`（arm64 syscall 号见 `asm-generic/unistd.h` 常量表）。
回归：`rust/proot/src/tracer.rs` 单测 + `rust/proot/src/path.rs` 单测，由
`.github/workflows/ci.yml` 的 `proot-integration-arm64` 作业（`tools/proot-integration-test.sh`）在
aarch64 上执行。

## 1. 已处理 syscall 清单与语义

| 类别 | syscall | 语义 / 处理 | 回归 |
| --- | --- | --- | --- |
| 伪 root | `getuid` `geteuid` `getgid` `getegid` (`-0`) | 返回 0 | tracer 单测 + 真机 hermes `unsafe_control_peer` |
| 伪 root | `getresuid` `getresgid` | 三个输出指针写 0，返回 0 | tracer 单测 |
| 伪 root | `setuid` `setgid` `setreuid` `setregid` `setresuid` `setresgid` `setgroups` `capset` | 直接成功（返回 0） | tracer 单测 |
| 伪 root | `chroot` | 返回 0（不真正 chroot） | tracer 单测 |
| 伪 root | `fchown` `fchownat` | 路径翻译；`-0` 下返回 0 | tracer 单测 |
| 伪 root | `fstat` | 退出时把 stat 的 uid/gid 改写为 0 | tracer 单测 |
| 伪 root | `newfstatat` `statx` | 路径翻译 + 退出时改写 uid/gid 为 0 | tracer 单测 |
| 伪 root | `getsockopt` (`SO_PEERCRED`) | 退出时把 `struct ucred` uid/gid 改写为 0（T7） | tracer 单测 + 真机 |
| 路径翻译 | `openat` `openat2` | 翻译 pathname（dirfd/AT_FDCWD），按 `O_NOFOLLOW` 决定 follow | 真机 + path 单测 |
| 路径翻译 | `faccessat` `faccessat2` | 翻译 pathname，按 flags 决定 follow | 真机 + path 单测 |
| 路径翻译 | `readlinkat` | 翻译 pathname，退出时把目标反译回 guest；`/proc/self/exe` 等特殊处理 | tracer 单测 |
| 路径翻译 | `unlinkat` `mkdirat` `mknodat` `fchmodat` `fchmodat2` `utimensat` | 翻译 pathname（`utimensat` 空路径跳过） | 真机 + path 单测 |
| 路径翻译 | `symlinkat` | 翻译 linkpath（target 不翻译） | 真机 + path 单测 |
| 路径翻译 | `renameat` `renameat2` | 同时翻译 old/new 两个 pathname | tracer 单测 + 真机 |
| 路径翻译 | `linkat` | 翻译两个 pathname；SELinux 拒绝时 `--link2symlink` 普通文件走 `O_EXCL` 独立复制原子发布（T12） | tracer `link_fallback` 单测 + 真机 |
| 路径翻译 | `truncate` `statfs` | 翻译 pathname | 真机 |
| 路径翻译 | `getxattr` `setxattr` `removexattr` `listxattr` 及 `l*` 变体 | 翻译 pathname（`l*` 不 follow） | 真机 |
| 路径翻译 | `inotify_add_watch` | 翻译 pathname | 真机 |
| cwd | `getcwd` | 完全模拟：把 guest cwd 写回 tracee 缓冲区并返回长度 | tracer 单测 |
| cwd | `chdir` `fchdir` | 翻译并记录 guest cwd；`fchdir` 退出时更新 | tracer 单测 |
| 进程 | `clone` | 记录 flags 供 `PTRACE_EVENT_CLONE` 判断线程/进程；fork/clone 状态交接 | tracer 单测 + 真机 |
| 进程 | `execve` `execveat` | 路径翻译并切换到自研 ELF loader（`pending_loader`） | tracer 单测 + 真机 |
| 进程 | `execve` 后的 `PTRACE_EVENT_EXEC` | 保留 guest 视角 exe；失败 fail-closed | tracer 单测 |
| 进程 | `prctl` (`ZD_LOADER_MAGIC`) | loader 阶段交付 scratch 地址后切 guest 模式 | 真机 |
| 进程 | `process_vm_readv` `process_vm_writev` | 地址/长度校验，跨页部分读按已拷贝字节返回 | tracer 单测 |
| socket | `bind` `connect` | 翻译 AF_UNIX sockaddr 路径为宿主 rootfs 路径 | tracer 单测 + 真机 |
| seccomp | `set_robust_list` 及 SIGSYS TRAP 其它被拦 syscall | 模拟成功 / 返回 `ENOSYS` 并跳过触发指令 | tracer 单测 + 真机 |
| 失败封闭 | `PTRACE_SETREGSET` 替换失败 / 读寄存器失败 / 路径改写失败 | `fatal` 终止 tracee 线程组，绝不把未翻译路径放给内核 | tracer `syscall_rewrite_failure_is_fail_closed_not_override` 等单测 |

## 2. 未覆盖 syscall 策略（显式留痕）

`unsupported_syscall_errno()` 是唯一入口：返回 `Some(errno)` 时 tracer 在入口把该系统调用
替换成无害调用并返回该 errno，**不透传**给宿主内核。

| syscall | 号（aarch64） | 策略 | 理由 |
| --- | --- | --- | --- |
| `clone3` | 435 | 返回 `ENOSYS` | flags 位于结构体，当前状态交接依赖 `clone(2)` 的 x0；libc/pthread 见 `ENOSYS` 自动回退 `clone(2)` |

其余未列出的 syscall 走透传（不涉及 guest 路径/身份语义）；新增路径/身份相关 syscall 必须先进
本表并补 `NR_*` 常量与回归。

## 3. 高风险路径固化回归

- fork/clone 状态交接：`tracer.rs` 单测（`adopt_clone_state` / `last_clone_flags`）+ 真机终端会话。
- execve/execveat 切 loader：`pending_loader` / `pending_exe`，改写失败 fail-closed。
- `--link2symlink` 普通文件降级复制：`link_fallback_*` 单测（成功发布、目标存在 EEXIST、无临时残留）。
- `process_vm_readv` 跨页部分读：`vm_read` 跨页回退 + tracer 单测。
- mmap 页大小：`scratch.rs` 运行期 `sysconf(_SC_PAGESIZE)`，测试覆盖默认/异常回退。
- 路径翻译边界（AT_FDCWD/dirfd/长路径/非 NUL 结尾）：`path.rs` 372–547 行单测。
- trace 调试开关：`debug_enabled()` 仅在 `cfg!(debug_assertions)` 且设置 `ZD_PROOT_DEBUG` 时开启，
  发布构建零开销。