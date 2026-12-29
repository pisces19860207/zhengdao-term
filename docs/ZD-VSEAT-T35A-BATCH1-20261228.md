# zd_vseat T35 A 第一批接入设计与验收（2026-12-28，候选，未冻结）

> 分支：`feat/zd-vpty-t35a-batch1-20261228`（在飞分支名沿用；新代码/测试/产物/证据统一用 `zd_vseat`／`ZD_VSEAT_*`）
> 工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vpty-t35a-batch1`
> 基线：`accept/20261228/zd-sv-contract`（annotated tag `b506a70f…`，解引用提交 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`；本批在 `9989a0f` 之后追加本地提交）
> 性质：与冻结 C `zd_sv` 原型配套的 vseat 新候选；不改冻结契约语义、不接生产 APK／`jniLibs`／`zd_proot`、不是安全沙箱、不是完整 vseat。最终全 Rust；本批 host 用第一方 Rust，guest 侧只在 C `zd_sv` 加 T35 A 最小 tty/seat 接入，C 是临时验证桥。

## 0. 一句话设计

测试宿主（App 主进程，Java）启动独立的 **vseat host 进程**（第一方 Rust，非 seccomp guest）；host 创建 `socketpair`、一个 `memfd`（或文件后备）共享 seat 页，**fork/exec 出独立 guest 子进程**（Android bionic 启动器 + `LD_PRELOAD=libzd_sv.so`），把 socketpair 从端 dup 到 guest 的 0/1/2，并在启动桥把 seat 页 fd 以固定号 `198` 传入（env `ZD_VSEAT_FD=198`）；guest 进入 `zd_sv` 构造器后，在运行任何 guest 代码前把 198 转移到内部 fd 保护域（`F_DUPFD_CLOEXEC` 取 ≥900，`g_vseat.seat_fd`），关闭 198 并 `unsetenv("ZD_VSEAT_FD")`。此后 guest 的 close／dup／dup2／dup3／fcntl／close_range／exec CLOEXEC 扫描及 `/proc/self/fd` 枚举都看不到、关不掉、复用不了该内部 seat fd；198 与 `ZD_VSEAT_FD` env 只是启动桥入口，不是长期接口。guest 在 `zd_sv` SIGSYS 引擎里按 syscall 拦截 `ioctl`／`fstat`／`newfstatat`／`statx`／`readlinkat`／`openat`，读取共享 seat 状态并返回虚拟 tty 身份；host 在用户态跑最小行规程（canonical/raw、echo、擦除、`VEOF`、`VINTR`），并按 seat 里的前台进程组发送 `SIGINT`／`SIGWINCH`。**不是内核 PTY 直通**；guest 的 0/1/2 实际是 socket。

## 1. 进程／启动链

```
App 主进程（com.example.zdsvprobe，Java，仅测试 APK）
  └─ ProcessBuilder 启动 libzd_vseat_host.so --suite（独立 vseat host 进程，Rust，不装 zd_sv seccomp）
       ├─ 创建 seat memfd（失败回退 files/zd_vseat_seat.bin）、mmap(MAP_SHARED)
       ├─ socketpair(AF_UNIX, SOCK_STREAM)，parent 留 master，child 拿 slave
       ├─ fork/exec（Command + pre_exec）：
       │    child 独立进程组 setpgid(0,0)
       │    dup2(slave, 0/1/2)
       │    dup2(seat_fd, 198) 且清理 FD_CLOEXEC
       │    env: ZD_SV_ROOT / ZD_SV_BINDS / LD_PRELOAD=libzd_sv.so / ZD_VSEAT_FD=198
       │    execve(nativeLibraryDir/libzd_sv_launch.so, [launcher, guest-path, ...args])
       │      └─ bionic 启动器 execv(guest-path) 被 zd_sv SIGSYS 拦截
       │           └─ zd_sv 构造器 vseat_init()：
       │                dup2(198 → F_DUPFD_CLOEXEC ≥900) → close(198) → unsetenv("ZD_VSEAT_FD")
       │           └─ zd_sv 进程内 ELF loader 装载 guest（后续 exec 也是进程内 userland exec）
       └─ parent：用户态行规程；读取 master 输出到测试观察端 stdout/内存；waitpid 回收 guest
```

- 不可逆 seccomp（`SECCOMP_RET_TRAP`）只安装在 guest 进程的 `zd_sv` 构造器里；host 进程和 App 主进程不安装该过滤器。host 继承 Android App 域既有 seccomp（host 自读 `Seccomp_filters=1`），guest 的过滤层数为 host+1（`Seccomp_filters=2`，含 zd_sv 过滤器）。
- guest 异常退出（崩溃、信号）只影响 guest；host 用 `waitpid` 回收并记录 raw wait status，继续运行后续用例或返回。
- guest 独立进程组（`setpgid(0,0)`）避免 host 的 `kill(-fg_pgid, ...)` 误伤 host／App 进程组。初始 seat `fg_pgid` 写为 guest 子进程的 pgid。
- 当前 C 注入桥保持现状：`libzd_sv_launch.so` + `LD_PRELOAD=libzd_sv.so` + `ZD_SV_ROOT`/`ZD_SV_BINDS`；**不使用 libc 级 `LD_PRELOAD` 包装 tty 函数**。tty 身份、ioctl、seat 同步全部走 `zd_sv` 的 trap 与 host Rust。
- 测试观察端：本批为 host 进程的 stdout／内存转录（不接 `zd_vt`、不接生产 App UI）；交互用例由 host `--suite` 内置脚本驱动并通过 stdout 标记与转录输出。

## 2. seat 状态：跨进程共享、内部 fd 保护与 exec 重映射

### 2.1 权威副本与布局

权威副本是 host 创建并持有的共享页（`MAP_SHARED`），guest 只映射同一对象。布局定义在 `tools/zd-sv/zd_vseat_seat.h`（`ZD_VSEAT_MAGIC "ZDVSEAT1"` 8 字节；`ZD_VSEAT_FD 198` 为启动桥号），Rust 侧 `tools/zd-sv/vseat-host/src/seat.rs` 用同偏移常量并以单测断言一致（C 侧 `_Static_assert`）。

| 偏移 | 大小 | 字段 | 说明 |
|---|---:|---|---|
| 0 | 8 | magic | `ZDVSEAT1` |
| 8 | 4 | version | 1 |
| 12 | 4 | page_size | 4096 |
| 16 | 4 | seq | 状态 seqlock 序号（奇数写入中） |
| 20 | 4 | lock | 写锁 CAS（0 空闲，1 占用） |
| 24 | 40 | reserved | 保留清零 |
| 64 | 36 | termios | Linux 内核 ABI：4×u32 flags + c_line(u8) + c_cc[19] |
| 104 | 8 | winsize | rows/cols/xpixel/ypixel，各 u16 LE |
| 112 | 4 | fg_pgid | 前台进程组（i32） |
| 116 | 4 | flush_seq | TCSETSF 输入冲刷请求计数 |
| 120 | 4 | host_pid | host 进程 pid |
| 124 | 4 | guest_pid | guest 初始子进程 pid |

- 共享页创建：host 先 `memfd_create("zd-vseat-seat", MFD_CLOEXEC)`，`ftruncate(4096)`，`mmap(PROT_READ|PROT_WRITE, MAP_SHARED)`；若 App 域不允许 memfd，则回退 `files/zd_vseat_seat.bin`（`O_RDWR|O_CREAT|O_TRUNC`，同样 mmap）。创建失败则 host 失败退出，不启动 guest。
- 启动桥传递：host 在 `pre_exec` 把 seat fd `dup2` 到固定号 `198`（`dup2` 清 CLOEXEC），env `ZD_VSEAT_FD=198`（host 常量 `BOOTSTRAP_FD=198`／`FD_ENV="ZD_VSEAT_FD"`，见 `vseat-host/src/seat.rs:8-11`）。**198 与 env 仅在启动桥存在**：`zd_sv` 构造器在任何 guest 代码运行前 `zclaim_internal_fd_raw(198)` 把 fd dup 到 ≥900 的内部保护域、关闭 198、`unsetenv("ZD_VSEAT_FD")`（`zd_sv.c:2530-2556`）；之后 guest 看到 198 为 `EBADF`/`ENOENT`，env 不存在，`/proc/self/fd` 枚举也不含 198 或 ≥900 内部 fd。
- 并发：读写者使用 seq/lock 的 seqlock 协议；termios/winsize/fg_pgid 同属一个状态块，写入后对 host 可见。读者重试上限 1024 次，失败返回 `-EIO`；写者抢锁上限 10000 次，失败返回 `-EBUSY`（文档与测试覆盖坏指针/竞争失败路径的错误契约）。
- 初始值：canonical + echo + ISIG（`ICANON|ECHO|ECHOE|ECHOK|ISIG|IEXTEN`）、`ICRNL|IXON`、`OPOST|ONLCR`、`CS8|CREAD|B38400`，winsize 24×80，标准 `c_cc`（VINTR=3、VERASE=127、VKILL=21、VEOF=4、VTIME=0、VMIN=1、VSUSP=26 等）。

### 2.2 seat fd 内部保护设计（为什么 guest 关不掉）

1. **转移入口**：`vseat_init()`（`zd_sv.c:2530`）读取 `ZD_VSEAT_FD`，校验值必须是 `"198"`，记录 guest fd 0 的 socket dev/ino 作为 seat 流身份；用 `zclaim_internal_fd_raw(ZD_VSEAT_FD)`（`zd_sv.c:976`，`F_DUPFD_CLOEXEC` 取 `ZD_INTERNAL_FD_MIN=900`）把 198 复制到 ≥900 得到 `g_vseat.seat_fd`，随后关闭 198 并 `unsetenv("ZD_VSEAT_FD")`。校验/映射失败时关闭已得内部 fd、`seat_fd=-1`、`configured=1/failed=1`，保持 fail-closed，不回落普通 socket。
2. **guest 所有 fd 目标 syscall 都先过 `is_internal_fd()`**（`zd_sv.c:952`）：该函数包含 `g_vseat.seat_fd`（以及 rootfd/bind fds）。`zd_sv` 的 SIGSYS trap 清单包含 `close`／`close_range`／`dup`／`dup3`／`fcntl`／`getdents64`／`fstat`／`ioctl`（`zd_sv.c:7391-7393`；`dup2` 分支在定义该 ABI 号的平台启用，aarch64 走 `dup3`）。`handle_syscall` 对 `close`、`dup`、`dup2`/`dup3`、`fcntl` 的 fd 参数命中 `is_internal_fd()` 时直接返回 `-EBADF`（`zd_sv.c:5009-5084`），guest 无法关闭、复用、改 CLOEXEC/dup 该 fd。
3. **目录枚举隐藏**：guest `getdents64` 走 `getdents64_filter()`，`is_internal_fd(fd)` 的项被过滤（`zd_sv.c:5000`、`3676`），因此 `/proc/self/fd` 看不到内部 seat fd。`fstat`/`ioctl` 对 `fd >= 900` 或 `is_internal_fd()` 返回 `-EBADF`（`zd_sv.c:5047-5051`、`2644-2646`），`/proc/self/fd/<internal>` 路径 readlink/reopen 也按内部 fd 拒绝（`zd_sv.c:1177`/`1919`/`4826`/`6948` 等既有路径）。guest 流 fd（0/1/2 或 dup、`/dev/tty` 重开所得）仍按 socket dev/ino 识别，不把内部 fd 当 seat 流。
4. **close_range 保护**：`handle_syscall` trap `close_range`（`zd_sv.c:5085`），`close_range_skip_internal()`（`zd_sv.c:4724`）把 rootfd、`g_vseat.seat_fd`、bind fds 纳入 `internal[]` 排序并按子区间拆分 `close_range`，跳过内部 fd；`CLOSE_RANGE_CLOEXEC` / `CLOSE_RANGE_UNSHARE` 也保留该拆分（UNSHARE 先用 rootfd 触发内核 unshare，再拆分）。因此 `close_range(3, ~0)` 不会关闭 seat fd。
5. **exec CLOEXEC 扫描保护**：`zd_close_cloexec_fds()`（`zd_sv.c:3639`）扫描 `/proc/self/fd` 时跳过 `is_internal_fd(fd)`，因此即使内部 seat fd 带 `FD_CLOEXEC`，进程内 userland exec 也不会关闭它；`vseat_seat_pre_exec()` 只 unmap 旧 seat 页，exec 成功后 `vseat_seat_remap_after_exec()`（`zd_sv.c:2580`）校验 `g_vseat.seat_fd >= 900 && zfd_alive()`，直接 `mmap(g_vseat.seat_fd)`，失败再用动态 `vseat_proc_fd_path(g_vseat.seat_fd)` 拼 `/proc/self/fd/<seat_fd>` 重开再 mmap（不再写死 198）。
6. **宿主侧共享页对象与 guest 隔离**：host 进程持有 memfd/文件与 `MAP_SHARED` 映射，fork/exec 仅传 fd 编号到 guest；guest 内部 fd 保护依赖 `zd_sv` 的 SIGSYS trap 层（同地址空间 SECCOMP trap 原型，不是恶意 guest 安全沙箱），在正常 guest 程序（包括 `close_range(3, ~0)`、Python `subprocess` 默认 `close_fds=True`、CLOEXEC 扫描）路径下 guest 的 fd 操作无法关掉、复用或枚举内部 seat fd。

### 2.3 exec 后映射生命周期与受控故障注入（fail-closed）

1. `vseat_init()` 成功后记录共享页映射；之后每次 guest 内 exec 成功，`vseat_seat_remap_after_exec()` 重新映射 `g_vseat.seat_fd` 指向的对象。正常 exec 多次（helper 自 exec 两阶段）termios/winsize/fg_pgid 保持一致，host 共享页快照一致。
2. **受控故障注入验证 fail-closed**：不再让 guest 给 198 设 CLOEXEC（198 在 guest 运行前已关闭）。改由 host 测试夹具 `Session::spawn_with_bad_seat_page()`（`vseat-host/src/unix.rs:297`；`run_seat_lost()` 调用 `session_with_bad_seat()`）在 guest launch 前把 host 共享页 `seat.map` 第 0 字节写为 `'X'` 制造坏 magic（不暴露任何生产 seat fd），使 guest 端 seat 映射校验失败进入 `failed` 状态。helper `seat-fault-check`（`smoke-vseat.c:494`）验证：旧启动号 198 已在 guest 端 `EBADF`/关闭；白名单 tty 操作全部 `-EIO`：`TCGETS`、seat 流 `fstat`、`/proc/self/fd/0` `readlinkat`、虚拟路径 `stat`、`statx`、`openat("/dev/tty")`、`openat("/dev/pts/0")`；普通 socket I/O（0/1/2 read/write）仍可写回错误标记。host 断言 `ZD_VSEAT_OK:lost_bridge_fd_closed` 与全部 `lost_*_EIO` 及 `ZD_VSEAT_SEAT_LOST_FAILS=0`，输出 `ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK`（`suite.rs:351`）。
3. host 端若 seat 页自身创建/mmap 失败直接拒绝启动 guest；guest 端 map 失败不崩溃，按失败契约返回 `-EIO`。`vseat_seat_pre_exec()` 在旧映像 unmap 前显式 `munmap` seat 页并置 `active=0/failed=1`，即使随后 remap 失败也不会在旧栈上继续跑。

## 3. tty ioctl 契约（syscall 级）

- seccomp trap 清单新增 `__NR_ioctl`、`__NR_fstat`。`handle_syscall` 对这两个 nr 先分流；非 seat fd 原样 `gate6(__NR_ioctl/__NR_fstat)` 透传（保持所有既有程序语义，绝不吞无关 ioctl）。
- seat 流 fd 识别：启动时记录 guest fd 0（socket）的 `st_dev/st_ino`；任意 fd（含 dup、`/dev/tty` 打开所得）`fstat` 后 dev/ino 相同即视为 seat 流（`vseat_fd_is_seat()`，显式排除 ≥900 与内部 fd）。guest 0/1/2 指向同一 socket 时全部命中。关闭了 0/1/2 中某个不影响其余；若全部关闭，`/dev/tty` 找不到 seat 流返回 `-ENXIO`。
- 处理表（`request & 0xffffffff` 比较；所有 guest 指针经 `zdsv_user_read/write` 安全拷贝，坏指针 `-EFAULT`）：

| request | 行为 |
|---|---|
| `TCGETS` 0x5401 | 安全写 36 字节 termios 到 guest |
| `TCSETS` 0x5402 / `TCSETSW` 0x5403 | 安全读 36 字节 termios，seqlock 写入共享页 |
| `TCSETSF` 0x5404 | 同 TCSETS，并递增 `flush_seq`（host 清空未交付的 canonical 行缓冲；已写入 socket 的字节不撤回） |
| `TIOCGWINSZ` 0x5413 | 安全写 8 字节 winsize |
| `TIOCSWINSZ` 0x5414 | 安全读 8 字节并写共享页；尺寸变化时向 seat `fg_pgid` 发 `SIGWINCH`（正值） |
| `TIOCGPGRP` 0x540f | 安全写 i32 当前 `fg_pgid` |
| `TIOCSPGRP` 0x5410 | 安全读 i32 pgrp，要求 >1，写入 `fg_pgid`；否则 `-EINVAL` |
| `TIOCGPTN` 0x80045430 | 安全写 i32 `0`（单 seat 虚拟 `/dev/pts/0`） |
| `TIOCSPTLCK` 0x40045431 | 安全读 i32 解锁值（接受）；返回 0 |
| `FIONBIO`/`FIOASYNC`/`FIOCLEX`/`FIONCLEX` | 透传给底层 socket fd |
| `FIONREAD`/`TIOCINQ` 0x541b | 透传给底层 socket fd（host 只在完整 canonical 行/raw 字节交付后写入 socket，读数与可读语义一致） |
| 其他 request 且 fd 是 seat | `-ENOTTY` |
| 任意 request 且 fd 非 seat | `gate6(__NR_ioctl)` 原样透传 |

- `ioctl` 的第三个参数为 NULL 时：只要该 request 需要指针即 `-EFAULT`；`FIONBIO` 等透传由内核判定。
- seat 失效（见 §2.3）时，命中上表白名单的 request 返回 `-EIO`（`vseat_handle_ioctl()` 的 `seat_failed` 分支，`zd_sv.c:2652-2697`），非白名单 seat request 仍 `-ENOTTY`，非 seat 透传不变。

## 4. 虚拟 tty 身份与路径契约

- 单 seat 虚拟节点固定为 **`/dev/pts/0`**（`ZD_VSEAT_TTY_PATH`，不读环境变量、不接受 guest 配置）。不合成通用 procfs/pid namespace，不扩大既有 `/proc`、`/sys` 白名单。
- 身份常量：`st_mode = S_IFCHR|0620`；`st_rdev = makedev(136,0)`（0x8800）；虚拟 `st_dev = 0x5a`、`st_ino = 1`（与 `statx` 的 dev_major=0、dev_minor=0x5a、ino=1 一致）；`st_uid/st_gid` 用 guest 启动时的 uid/gid；`st_nlink=1`、`st_blksize=4096`。
- `fstat`（新增 trap）：fd 是 seat 流且 seat 正常 → 先内核 fstat 再覆写为上述字符设备身份，安全写回；seat 失效 → `-EIO`；内部 fd（≥900/内部保护域）→ `-EBADF`；普通 fd → 透传。
- `stat`/`fstatat`（`newfstatat`）：
  - 空路径 + `AT_EMPTY_PATH` 且 fd 是 seat 流 → 合成身份；失效 → `-EIO`。
  - guest 绝对/相对词法规范化后等于 `/dev/pts/0` → 合成身份；失效 → `-EIO`。
  - `/proc/self/fd/<n>`（含 `thread-self`、own-pid、`.`/重复斜杠等既有等价拼写）指向 guest seat 流 fd → 同样合成身份；失效 → `-EIO`。
  - 其余保持既有路径解析与快速路径，不改变。
- `statx`：与 `newfstatat` 同一匹配面（路径、`AT_EMPTY_PATH`、proc fd 路径）合成 256 字节 `struct statx`（`stx_mask=STATX_BASIC_STATS` 等字段）；失效 → `-EIO`。
- `readlinkat`：`/proc/self/fd/<guest seat 流 fd>`（任意等价路径）返回虚拟字符串 `/dev/pts/0`，按既有 readlink 截断/错误语义；失效 → `-EIO`。其余 `/proc/self/fd` 仍走既有 WP-4 虚拟视图；内部 seat fd 不可枚举/不可 readlink；绝不泄露宿主 rootfs／devpts／`/dev` 路径。
- `openat`：规范化路径等于 `/dev/tty` 或 `/dev/pts/0` 时，若 seat 正常则复制一个 seat 流 fd（`F_DUPFD`/`F_DUPFD_CLOEXEC`，保留 `O_CLOEXEC`），若找不到 seat 流 `-ENXIO`，seat 失效 `-EIO`；`O_DIRECTORY` 返回 `-ENOTDIR`。返回的 fd 通过 socket inode 比较仍是 seat，fstat/readlink 身份一致。
- `faccessat`/`faccessat2` 对 `/dev/pts/0`、`/dev/tty`：seat 正常时 `F_OK/R_OK/W_OK` 成功，`X_OK` 返回 `-EACCES`；失效 `-EIO`。
- `ttyname()` 链路：`isatty(0)`（TCGETS 成功）→ `/proc/self/fd/0` readlink 得 `/dev/pts/0` → `stat("/dev/pts/0")` 与 `fstat(0)` dev/ino/rdev 一致，返回 `/dev/pts/0`。测试同时用直接 syscall 验证 readlinkat/stat/fstat/statx，避免只在动态 glibc 成立。
- 不把 `/dev/tty` 或 `/dev/pts/0` 变成通用 procfs 合成；只做上述精确路径与 fd 身份翻译，属于 vseat 本批新增语义，不按 WP-5 处理。

## 5. host 用户态行规程（Rust）

- 位置：`tools/zd-sv/vseat-host/`（第一方 Rust，零第三方 crate，Cargo.lock 入库）。`src/ldisc.rs` 为纯状态机（可在宿主单测），`src/seat.rs` 共享页布局、seqlock 与启动桥常量／单测，`src/unix.rs` 负责 socketpair/fork-exec/waitpid/轮询与测试专用坏页故障注入 `spawn_with_bad_seat_page()`，`src/suite.rs` 为真机探针套件，`src/main.rs` 提供 `--suite` 与 `--host` 模式。
- 支持：
  - `ICANON` 开：行缓冲；`\n`（及 `ICRNL` 下 `\r`）提交整行；`VERASE` 删除上一字节并回显 `\b \b`（`ECHO` 开时）；`VEOF` 在有缓冲时提交缓冲（不带换行），空缓冲 VEOF 暂不承诺 guest `read(0)` 返回 0（列为下一批）。
  - `ICANON` 关（raw）：字节立即写入 socket；`ISIG` 开时 VINTR 不写入，而是 host 向 `fg_pgid` 发送 `SIGINT` 并回显 `^C\r\n`、清空行缓冲；`ISIG` 关时 `0x03` 原样透传。
  - `ECHO` 开时回显可打印字节；`ECHO` 关时不回显；输出按 `OPOST|ONLCR` 把 `\n` 转为 `\r\n`（避免重复 `\r\n`）；host 输出（回显+guest 输出）统一写测试观察端。
  - `VINTR` 之外：`VQUIT`/`VSUSP`（Ctrl-\\、Ctrl-Z）本批不产生 `SIGQUIT`/`SIGTSTP`，在 canonical 模式按普通控制字节丢弃/透传的边界在设计列明（见 §6），不当作已支持。
  - host API：`resize(rows, cols)` 更新共享 winsize 并向当前 `fg_pgid` 发 `SIGWINCH`；`inject_intr()` 等价 VINTR；`snapshot_seat()` 读取共享页供测试断言。
- 明确不支持/本批不承诺（下一批）：
  - `VMIN/VTIME` 非规范读超时语义（非 canonical 立即转发，忽略 VMIN/VTIME）；
  - 空缓冲 `VEOF` 的独立 read(0)==0 语义；
  - `VKILL`/`VWERASE`/`VLNEXT`/`VREPRINT` 行编辑扩展（只保证 `VERASE`）；
  - `IXON`/`IXOFF` 流控、`ISTRIP`/`PARMRK`/其他 iflag、`OCRNL`/`ONOCR`/`ONLRET` 等输出标志；
  - 输入 `SIGTSTP`/`SIGTTIN`/`SIGTTOU`、`TOSTOP`、完整 `jobs/fg/bg`、停住/继续（本批只验证 `jobs` 与后台作业显示/运行和 Ctrl-C 终止前台；不做 Ctrl-Z 停止、`fg/bg` 切换验收，列入下一批）。
- 状态观察：host 启动时写 `host_pid`，fork 后写 `guest_pid`；初始 termios 与 winsize 写入共享页后才允许 guest 启动。

## 6. 信号与作业控制覆盖边界

- `TIOCSPGRP` 从 guest 写入共享 `fg_pgid`；host 每次处理 VINTR 时读取最新 `fg_pgid`，仅当 `>1` 时 `kill(-fg_pgid, SIGINT)`；host 自身及 App 主进程不在该进程组。
- 窗口 resize：host `resize()` 写共享 winsize 并 `kill(-fg_pgid, SIGWINCH)`；guest 侧 `TIOCSWINSZ` 写入新尺寸后同样向当前 `fg_pgid` 发 `SIGWINCH`。后台进程组不是 fg_pgid，不会收到上述信号（测试检查后台 sleep 不会被 Ctrl-C 误杀）。
- 本批已验证：Ctrl-C 终止前台 `sleep`；后台 `sleep &` + `jobs` 正常；bash 不报 “no job control”；窗口 resize 对前台进程组发 `SIGWINCH`（helper 捕获并读回新 winsize）。
- 本批**未实现/未验证**（下一批）：Ctrl-Z／`SIGTSTP` 停止与继续、`SIGTTIN`/`SIGTTOU`/`TOSTOP`、`fg`/`bg` 完整作业切换、会话首进程/控制终端 `TIOCSCTTY`/`setsid` 语义、跨会话多 seat、多窗口。文档与最终报告不得写成已验证。

## 7. C `zd_sv` 最小接入范围（临时桥）

- 新增 `tools/zd-sv/zd_vseat_seat.h`（布局/常量/静态断言，`ZD_VSEAT_MAGIC`、`ZD_VSEAT_FD`）。
- `tools/zd-sv/zd_sv.c` 改动限定：
  1. 包含头文件与 vseat 全局状态（含 `g_vseat.seat_fd`，静态初值 -1，`zd_sv.c:506`）；
  2. `is_internal_fd()` 纳入 `g_vseat.seat_fd`（`zd_sv.c:952-956`）；`close_range_skip_internal()` 纳入 seat_fd（`zd_sv.c:4724-4740`）；
  3. `vseat_init()`（`zd_sv.c:2530`；构造器内 `snapshot_base_maps()` 后、安装 seccomp 前）完成 198→≥900 转移、关闭 198、`unsetenv("ZD_VSEAT_FD")`；
  4. `vseat_seat_pre_exec()` / `vseat_seat_remap_after_exec()`（`zd_sv.c:2568-2616`）按内部 `g_vseat.seat_fd` 重映射，fallback 动态拼 `/proc/self/fd/<seat_fd>`；
  5. `handle_syscall` 新增 `ioctl`/`fstat` 分支、路径族中虚拟 tty 身份、`proc_fd_readlink_view` seat 分支、`openat` `/dev/tty`/`/dev/pts/0` 分支、`faccessat*` 分支；
  6. `install_filter` trap 清单新增 `__NR_ioctl`、`__NR_fstat`（并已含 `close`/`close_range`/`dup`/`dup3`/`fcntl`，`zd_sv.c:7391-7393`）。
- **不重写** guest ELF loader/路径解析/并发引擎；不加入 libc 级 `LD_PRELOAD` tty 桩；不改冻结的 `docs/ZD-SV-CONTRACT.md` 与 `docs/FEATURE-LEDGER.md`；不产 `jniLibs`。
- Rust 化替换计划：本批 host `tools/zd-sv/vseat-host` 的状态机、seat 协议、信号/进程模型按可直接迁入 `rust/zd_vseat` 拆分（`ldisc`/`seat`/`session` 模块），guest 侧 C 接入点在契约固定后按 `zd_sv` 现有声明式 syscall 分发等价迁入 Rust，不改变本设计契约。当前桥与测试专用 launch 路径不进入生产 APK/`zd_proot`。

## 8. 验证门禁与测试矩阵

- **固定硬门**：MainActivity 把 `libzd_vseat_host.so --suite` 作为独立子进程运行，先检查 15 个 `ZD_VSEAT_*` 功能标记（`ZD_VSEAT_T35A_BATCH1_OK`、`ZD_VSEAT_HOST_SURVIVED_OK`、`ZD_VSEAT_STATIC_RAW_OK`、`ZD_VSEAT_TTY_IDENTITY_OK`、`ZD_VSEAT_EXEC_SEAT_OK`、`ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK`、`ZD_VSEAT_BASH_I_OK`、`ZD_VSEAT_DASH_I_OK`、`ZD_VSEAT_INTR_OK`、`ZD_VSEAT_JOBS_OK`、`ZD_VSEAT_WINCH_OK`、`ZD_VSEAT_READ_LINE_OK`、`ZD_VSEAT_CLOSE_RANGE_EXEC_OK`、`ZD_VSEAT_PY_SUBPROCESS_OK`、`ZD_VSEAT_SEAT_FD_HIDDEN_OK`），全存在才写 `ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`；缺失写 `ZD_VSEAT_MISSING_MARKER=<m>` 与 `ZD_VSEAT_T35A_BATCH1_HARD_GATE_FAIL=1`。`run-probe.sh` 固定 marker 列表同时要求全部 16 个 vseat 标记（含 `ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`）、原有 27 个 zd_sv 标记 + `ALL_EXIT_OK=1`（原 28 项硬门口径）+ `SMOKE_INSTALL_POSTINST_(OK|UNVERIFIED)`、`HOTPATH_ADV_CHECKS>=1019`、`HOTPATH_MT checks>=960 fails=0`；缺任一或任何 marker 缺失使 `run-probe.sh` 非 0。
- **seat fd 保护新增硬门**：
  1. `seat_close_range_exec`：helper 设 `VERASE=8`、winsize `rows=37 cols=111`、记录当前 pgrp；raw `close_range(3, 0xffffffff, 0)`，再 exec `/bin/sh -c "test -t 0 && tty ... && stty -a ... && exec /tmp/zd_sv_vseat_test close-range-check"`；check 模式 raw 验证 `TCGETS`/winsize/`fg_pgid`/fstat(0)/open `/dev/tty` 后输出 `ZD_VSEAT_CLOSE_RANGE_AFTER_OK=1`；host 断言 `TCGETS`、winsize、fg_pgid、`SH_TTY_OK`、`SH_STTY_OK`、`CLOSE_RANGE_AFTER_OK`、`FAILS=0` 并输出 `ZD_VSEAT_CLOSE_RANGE_EXEC_OK`（`suite.rs:406-471`；helper `smoke-vseat.c:540-641`）。
  2. `seat_py_subprocess`：在 vseat 交互 `bash -i` 中运行 `/usr/bin/python3 -c "import os, subprocess; ..."`，子进程用默认 `close_fds=True` 的 `subprocess.run(['/bin/sh','-c',...])`；host 断言父 `os.isatty(0)`/`ttyname=/dev/pts/0`、子 `ZD_VSEAT_SUBPROC_ISATTY_OK=1`、精确 `ZD_VSEAT_SUBPROC_CHILD_TTY=/dev/pts/0`、`ZD_VSEAT_SUBPROC_STTY_OK=1`、`RC=0` 并输出 `ZD_VSEAT_PY_SUBPROCESS_OK`（`suite.rs:473-540`）。
  3. `seat_fd_hidden`：helper raw `getdents64` 扫描 `/proc/self/fd`，要求含 0/1/2、不含 198、不含 ≥900；`getenv("ZD_VSEAT_FD")==NULL`；对 198 的 `F_GETFD`/`close`/`F_SETFD` CLOEXEC/`F_DUPFD_CLOEXEC` 全部 `EBADF`；`/proc/self/fd/198` readlink `ENOENT`；随后 seat ioctl/fstat 仍正常；输出 `ZD_VSEAT_SEAT_FD_HIDDEN_OK=1`；host 输出 `ZD_VSEAT_SEAT_FD_HIDDEN_OK`（`suite.rs:543-611`；helper `smoke-vseat.c:643-755`）。
- **受控故障注入**：`seat_lost` 不再暴露/操作生产 seat fd；host 坏页夹具 `spawn_with_bad_seat_page()` 破坏共享页 magic，helper `seat-fault-check` 断言 198 关闭及白名单 tty 操作全部 `-EIO`，host 断言全部 `lost_*_EIO` 并输出 `ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK`。
- **变异要求（每轮改动后只恢复单文件，禁止 `git checkout -- .`）**：至少 2 个有效变异并恢复——① 把 seat fd 从内部保护域放回 guest 可关闭（移除 `is_internal_fd()` 的 seat_fd 与 `close_range_skip_internal()` 的 seat_fd）→ `seat_close_range_exec`／`seat_py_subprocess`／`seat_fd_hidden` 等必须红；② 让故障注入后的 TCGETS 仍返回成功（`vseat_handle_ioctl()` TCGETS 的 `seat_failed` 分支改 `return 0`）→ `seat_lost`／`ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK` 必须红；恢复后重跑全绿。实际红绿证据见 §11。
- **其他门禁**：host Rust `cargo fmt --check`、`cargo test --locked --offline`（17 项）、`cargo clippy --all-targets -- -D warnings`、`cargo check --target aarch64-linux-android --locked --offline`；NDK r27 重建 arm64 `libzd_sv.so`/`zd_vseat_host`/helper/APK 并记录字节数/SHA-256；x86_64 `libzd_sv.so`/helper 仅编译检查；arm64 三个 ELF LOAD `p_align=0x4000`；`check-declarations.sh`；`bash -n`；`git diff --check`；`tools/check-security-gates.py`；旧名 `git grep` 核对。
- 范围外：不接生产 `zd_pty`/`zd_session`/`zd_proot`/APK；不做 `vim`/`htop`/`tmux` 全屏长跑/多会话/多窗口/16KB 运行时/x86_64 运行时；不重跑四臂；不宣称性能/实时性/可替换 proot；不把本批称为完整 vseat。

## 9. 预实验对齐验收项（真机 App 域）

1. 独立进程 & seccomp：host 与 guest pid 不同，host 自读 `Seccomp_filters`，guest 读 `Seccomp_filters` 为 host+1（zd_sv 过滤器），guest 崩溃被 host 回收且 host 后续用例继续。
2. `bash -i`：交互提示符、可执行命令、退出码正常，无 “no job control” 警告。
3. `dash -i`：交互提示符、命令、退出码正常，无 job control 警告。
4. `test -t 0` 为真；`tty` 输出 `/dev/pts/0`；`stty -a` 成功且包含 icanon/echo/isig。
5. Python `os.isatty(0)` 为真、`os.ttyname(0) == "/dev/pts/0"`、`os.tcgetpgrp(0) > 0`。
6. `read` 输入 `abX\bY\n`：host 回显含 `abX\b \bY`，guest 得到 `abY`。
7. `/dev/tty` 可写：shell 重定向与 helper open 均输出成功。
8. Ctrl-C：host 处理 VINTR 向 fg_pgid 发 SIGINT，前台 `sleep 20` 被终止并回到提示符，后台 sleep 不受影响。
9. `jobs` 与后台作业：`sleep 20 &`、`jobs` 看到后台作业；bash 转录无 “no job control”。
10. 虚拟身份：`stat`/`fstat`、`statx`、`/proc/self/fd/0` readlink 与 `ttyname()` 一致，不出现宿主 rootfs／devpts 路径。
11. 直接 syscall + 静态 helper：`smoke-vseat` 静态二进制用 raw `syscall(__NR_ioctl/readlinkat/newfstatat/fstat/statx)` 验证全部通过。
12. seat 跨进程与 exec：helper 连续自 exec（stage0→stage1→stage2）后 termios/winsize/fg_pgid 保持一致，host 共享页快照一致。
13. seat 失联 fail-closed：host 坏页故障注入下旧 198 `EBADF`、白名单 tty ioctl/fstat/readlink/stat/statx/open `/dev/tty`/`/dev/pts/0` 全部 `-EIO`，helper 仍能写回错误标记。
14. 窗口 resize：host resize 后前台 helper 捕获 SIGWINCH 并读回新 rows/cols；host 只向共享 `fg_pgid` 发 `SIGWINCH`（后台组不误收 SIGWINCH 本批未单列真机测试）。
15. 新增 seat fd 保护矩阵：`close_range(3, ~0)` 后 exec 外部命令 tty 仍可用；bash 内 Python `subprocess` 默认 `close_fds=True` 子进程 tty 正常；`/proc/self/fd` 枚举看不到 198/≥900，对 198 的 close/fcntl 无影响。
16. 非 PTY 回归：原有 28 项硬门（27 个固定 marker + `ALL_EXIT_OK=1`）、EXEC、POLICY、PATHFUZZ、hotpath、review4/5/6 全过，新 3 个 vseat 硬门成为固定门禁。

## 10. 已知未做 / 未验边界

- 未 Rust 化 guest `zd_sv`、未接生产、未完成 vseat 冻结；本批只是 T35 A 第一批候选（整体改名 + seat fd 内部保护）。
- 不做完整 `SIGTTIN/SIGTTOU/TOSTOP`、Ctrl-Z/SIGTSTP、完整 jobs/fg/bg；`VEOF` 空缓冲、`VMIN/VTIME`、完整 termios 字段支持见 §5 限制。
- 不做多 seat/多窗口、`zd_vt` 接线、真实 Android 屏幕/终窗口 resize 事件（探针用 host API 调 resize）；不做 16KB/x86_64 运行时、`vim`/`htop`/`tmux` 长跑、四臂性能。
- 设备为 SDK 37 / 4KB 页 / arm64 App 域探针；不是安全沙箱；不 push、不合 `main`、不建新 tag、不动冻结 proto/zd-sv／`accept/20261228/zd-sv-contract` 及其他工作树。
- 旧名证据目录保留但不作为本轮最终证据；本轮最终证据仅用新目录 `%TEMP%\zd_vseat_t35a_b1_*`。

## 11. 实施与真机验收证据（2026-12-29）

- 工作树/分支：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vpty-t35a-batch1`，`feat/zd-vpty-t35a-batch1-20261228`（在飞分支/worktree 旧路径仅作引用；新代码/产物/证据均用 `zd_vseat`/`ZD_VSEAT_*`）；基线 `accept/20261228/zd-sv-contract`（annotated tag `b506a70f…` → 提交 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`）；本批在 `9989a0f` 之后追加本地提交（不 amend）。本文件与实现同批本地提交；不 push、不合并 `main`、不建 tag，不改冻结契约／`docs/FEATURE-LEDGER.md`／生产 APK／`jniLibs`／`zd_proot`。
- 本地门禁（最终代码，`gates.log` 记录原始输出与 exit 0）：host Rust `cargo fmt --check`、`cargo test --locked --offline`（17 passed）、`cargo clippy --all-targets -- -D warnings`、`cargo check --target aarch64-linux-android --locked --offline` 全部通过；`bash tools/zd-sv/check-declarations.sh` → `ZD_SV_DECLARATIONS_OK files=35`；`bash -n tools/zd-sv/probe/{build-probe,run-probe}.sh tools/zd-sv/check-declarations.sh`、`git diff --check`、`python3 tools/check-security-gates.py` 全部通过。
- 构建产物（最终绿 `%TEMP%\zd_vseat_t35a_b1_final_out`；`%TEMP%` = `C:\Users\guoli\AppData\Local\Temp`）：
  - arm64 `libzd_sv.so`：109360 B，SHA-256 `2eb682a398d95ea1a8df26ebcbff4d3574332c1a0e37b41ec183c874f2871fa1`（4 个 LOAD `p_align=0x4000`）。
  - arm64 `zd_vseat_host`：429912 B，SHA-256 `1e05cd213b6bb67d6ca37371c9e45849da71533557c347c616cc28bceb2e6ea0`（4 个 LOAD `p_align=0x4000`）。
  - arm64 `zd_sv_vseat_test`：444648 B，SHA-256 `505b01f2cfa96714d9157fe808a0367c71fbf205336147201bfe29ed0fb22ab6`（4 个 LOAD `p_align=0x4000`；静态二进制）。
  - 最终绿 `zdsv-probe.apk`：635664 B，SHA-256 `01a59494589d3e26f44a6fc81aa6a2a93b68f85359ca0cba822530cafc11fe9c`。
  - x86_64 仅编译检查：`libzd_sv.so` 5840 B / `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`；`zd_sv_vseat_test` 446608 B / `ac8615e52486523a4c6526df445b6c687ccd99eeb38febbd2caad3405cb1cba0`。
- 最终真机证据（设备 `AD3J023824001723`，Android App 域；日志与 `app_result.txt` 同目录，未覆盖旧证据）：
  - `%TEMP%\zd_vseat_t35a_b1_final_out\app_result.txt`：29595 B，SHA-256 `5656a3e36cf38bb291f2ef0cbe17d4ba3ea27c18c2d4fa3b30a78e0fd19127f9`。
  - `%TEMP%\zd_vseat_t35a_b1_final_out\run_probe.log`：37522 B，SHA-256 `50368f1d97d335ceced871ea78ddbad318db64e52a77d7fe47fc7eca658879de`；`run-probe.sh` exit 0、`ZD_VSEAT_SUITE failed_cases=0 all_pass=1`、`ZD_VSEAT_T35A_BATCH1_OK`、`ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
- 最终绿读数：
  - 原硬门/回归：`EXEC_TESTS_FAIL=0`、`POLICY_CHECKS=98`、`PATHFUZZ_CASES=950`/`CORPUS=240`/`COV_CELLS=503`/`COV_NOVEL=142`/`ESCAPE_CHECKS=211`、`HOTPATH_ADV_CHECKS=1019`/`FAILS=0`、`HOTPATH_MT checks=960 fails=0`、`SMOKE_INSTALL_POSTINST_UNVERIFIED`（条件项不变）；原 27 个固定 zd_sv 标记 + `ALL_EXIT_OK=1` 与 `ZD_SV_DEBIAN/FULL_ROOTFS/MT/EXEC/GAPS/INSTALL/PATHS/POLICY/PATHFUZZ/REVIEW4/5/6/HOTPATH` 等全过。
  - 独立进程/seccomp：`ZD_VSEAT_HOST_SECCOMP_FILTERS=1`、`ZD_VSEAT_GUEST_SECCOMP_FILTERS=2`、host_pid=27531 / guest_pid=27533、`ZD_VSEAT_CRASH_EXIT=signal=31`、`ZD_VSEAT_HOST_SURVIVED_OK`。
  - 虚拟身份/基础：`ZD_VSEAT_READLINK0=/dev/pts/0`、`ZD_VSEAT_IDENTITY_MATCH=1`、`ZD_VSEAT_BIONIC_TTYNAME=/dev/pts/0`、`ZD_VSEAT_BASIC_FAILS=0`、`static_raw_basic=PASS`、`ZD_VSEAT_STATIC_RAW_OK`、`ZD_VSEAT_TTY_IDENTITY_OK`。
  - exec/seat 快照：`ZD_VSEAT_EXEC_STAGE0=set verase=8 rows=37 cols=111 pgrp=27539`、`STAGE1_SEAT_OK=1 verase=8 rows=37 cols=111 pgrp=27539`、`STAGE2_SEAT_OK=1 verase=127 rows=41 cols=99 pgrp=27539`、`ZD_VSEAT_HOST_SEAT_SNAPSHOT rows=41 cols=99 verase=127 fg_pgid=27539`、`exec_seat=PASS`、`ZD_VSEAT_EXEC_SEAT_OK`。
  - 受控故障注入：`seat_lost_fault_injected` 转录 `ZD_VSEAT_OK:lost_bridge_fd_closed` 及 `lost_TCGETS_EIO`/`lost_fstat_EIO`/`lost_readlink_EIO`/`lost_stat_EIO`/`lost_statx_EIO`/`lost_open_devtty_EIO`/`lost_open_pts0_EIO`、`ZD_VSEAT_SEAT_LOST_FAILS=0`、`ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK`、`seat_lost=PASS`。
  - 新增 `seat_close_range_exec`：`ZD_VSEAT_CLOSE_RANGE_PREP=1 verase=8 rows=37 cols=111 pgrp=27562`、`ZD_VSEAT_CLOSE_RANGE_RC=0`、`SH_TTY_OK=1`、`SH_STTY_OK=1`、`ZD_VSEAT_CLOSE_RANGE_FINAL verase=8 rows=37 cols=111 pgrp=27562 getpgrp=27562`、`ZD_VSEAT_CLOSE_RANGE_FAILS=0`、`ZD_VSEAT_CLOSE_RANGE_AFTER_OK=1`、`seat_close_range_exec=PASS`、`ZD_VSEAT_CLOSE_RANGE_EXEC_OK`。
  - 新增 `seat_py_subprocess`：`ZD_VSEAT_SUBPROC_PARENT_TTY True /dev/pts/0`、`ZD_VSEAT_SUBPROC_RC=0`、`ZD_VSEAT_SUBPROC_ISATTY_OK=1`、`ZD_VSEAT_SUBPROC_CHILD_TTY=/dev/pts/0`、`ZD_VSEAT_SUBPROC_STTY_OK=1`、`seat_py_subprocess=PASS`、`ZD_VSEAT_PY_SUBPROCESS_OK`。
  - 新增 `seat_fd_hidden`：`ZD_VSEAT_PROC_FD_SCAN numeric=4 has0=1 has1=1 has2=1 sees198=0 sees_ge900=0 list=0,1,2,4`、`ZD_VSEAT_OK:hidden_bootstrap_env_absent`、`hidden_fcntl198_EBADF`/`hidden_close198_EBADF`/`hidden_cloexec198_EBADF`/`hidden_dup198_EBADF`/`hidden_proc_198_ENOENT`/`hidden_seat_ioctl_after_198`/`hidden_seat_fstat_after_198`、`ZD_VSEAT_SEAT_FD_HIDDEN_FAILS=0`、`seat_fd_hidden=PASS`、`ZD_VSEAT_SEAT_FD_HIDDEN_OK`。
  - 交互/作业控制/窗口：`ZD_VSEAT_BASH_I_OK`、`ZD_VSEAT_DASH_I_OK`、`ZD_VSEAT_INTR_OK`（`ZD_VSEAT_INTR_ELAPSED_MS=402`）、`ZD_VSEAT_JOBS_OK`（`ZD_VSEAT_BG_STARTED=27553`）、`ZD_VSEAT_WINCH_OK`（`rows=40 cols=100`、`got=1 timeout=0 rows=33 cols=101`）、`ZD_VSEAT_READ_LINE_OK`、`ZD_VSEAT_WINCH_OK` 全部出现。
  - MainActivity 15 项 vseat 标记检查通过并写出 `ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`；`run-probe.sh` 16 项 vseat 标记（含 `HARD_GATE_OK`）+ 原 27 项 zd_sv 标记 + `ALL_EXIT_OK=1` 全部存在。
- 变异红绿证据（均只改 `tools/zd-sv/zd_sv.c` 单文件，改前备份、改后单文件恢复；未使用 `git checkout -- .`）：
  - 变异 1（移除 `is_internal_fd()` 的 seat_fd 判断与 `close_range_skip_internal()` 的 seat_fd 分支，把 seat fd 放回 guest 可关闭状态）：改动前源码 SHA-256 `a00c739923f0d400aea24423ad85df9955519a37341ec1d98bae5921c0969758`，变异后 `1c65775d5edd62a9d1c88dcb2e49b12bd645d5b1df1a0bef1ea5328fe35873b2`。红证据 `%TEMP%\zd_vseat_t35a_b1_mut1_red\app_result.txt` 32156 B / `a8ae6e3041524f8e2ad75a14f0927a62f5d7638f48c9ac25732f5d1896807bde`；`run_probe.log` 41423 B / `a002172eea0b29da3bad2ff5e659ba1437270da97a3f031e4e9dbfb9c78831ce`；`mutation.diff` 1639 B / `30eb570c96517af8f8347af662e5289457170f74ff9bca34bdb7dfb452519112`；`restore.txt` 110 B / `cec870fafe9ff14c1a2aead037c36a57c822588d8deca02923e5159ff1024e2f`。读数：`run-probe.sh` 非 0（exit 1），`ZD_VSEAT_SUITE failed_cases=8 all_pass=0`（`static_raw_basic`、`exec_seat`、`winch`、`bash_interactive`、`dash_interactive`、`seat_close_range_exec`、`seat_py_subprocess`、`seat_fd_hidden` 共 8 项 FAIL；`seat_close_range_exec=FAIL`、`py_subprocess` 缺 `ZD_VSEAT_SUBPROC_CHILD_TTY`、`seat_fd_hidden` 的 `ioctl_after`/`fstat_after`/`fails0`/`helper_marker` 红——exec CLOEXEC 扫描关掉 seat 后助手失去 seat），缺 `ZD_VSEAT_CLOSE_RANGE_EXEC_OK`/`ZD_VSEAT_PY_SUBPROCESS_OK`/`ZD_VSEAT_SEAT_FD_HIDDEN_OK` 等标记，`ALL_EXIT_OK=0`；变异库 arm64 `libzd_sv.so` 108248 B / `d9ef895a3407bc3c54dcd45b063f7d3ae63c4ff7e5bdaf68af3548c5ea85625e`。
  - 变异 1 恢复：从 `%TEMP%\zd_vseat_t35a_b1_mut_meta\mut1_zd_sv.c.pristine` 单文件复制回 `tools/zd-sv/zd_sv.c`，恢复后 SHA-256 回到 `a00c739923f0d400aea24423ad85df9955519a37341ec1d98bae5921c0969758`（`restore.txt` 已记）。
  - 变异 2（把 `vseat_handle_ioctl()` 的 `case TCGETS` 中 `if (seat_failed) return -EIO;` 改为 `return 0;`，让故障注入后的 tty 服务误返回成功）：改动前同 `a00c…`，变异后 `c8cc6b6b1e01c4030a20651ec02e2699a33f4946c262f35547f6c5b56aa5a609`。红证据 `%TEMP%\zd_vseat_t35a_b1_mut2_red\app_result.txt` 29829 B / `d624e684b809d7774df7379136e781853b6879e3893f6196ef8c7e93914b229d`；`run_probe.log` 37853 B / `29612e5ce8a9f066f395b444198325a96c32130d76d17be02161ece365cb8b9e`；`mutation.diff` 1128 B / `eaa265540e92204af571f8c54d6a0195196b29a6239e2ed5621bb0e4b5dd5ea2`；`restore.txt` 110 B / `cec870fafe9ff14c1a2aead037c36a57c822588d8deca02923e5159ff1024e2f`。读数：`run-probe.sh` 非 0（exit 1），`ZD_VSEAT_FAIL:lost_TCGETS_EIO a=0 b=0 errno=0`、`ZD_VSEAT_SEAT_LOST_FAILS=1`、`seat_lost=FAIL`、`ZD_VSEAT_CASE seat_lost=FAIL`、`ZD_VSEAT_SUITE failed_cases=1 all_pass=0`，缺 `ZD_VSEAT_T35A_BATCH1_OK`、`ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK`、`ZD_VSEAT_T35A_BATCH1_HARD_GATE_OK`，`ALL_EXIT_OK=0`；变异库 arm64 `libzd_sv.so` 109288 B / `0e528f114ef278f13aac01ee0a878891def63fc29ff7a0a7d04dd3cb48ae9dcc`。
  - 变异 2 恢复：从 `%TEMP%\zd_vseat_t35a_b1_mut_meta\mut2_zd_sv.c.pristine` 单文件复制回 `tools/zd-sv/zd_sv.c`，恢复后 SHA-256 回到 `a00c739923f0d400aea24423ad85df9955519a37341ec1d98bae5921c0969758`；随后最终全量探针全绿（上述 `final_out`）。
- 旧名残留核对：对约定的旧名 token 在本分支工作树执行 `git grep` 零命中（`oldname_check.log` 记录 exit 1/matches 0）；任务范围内代码、测试、脚本、标记、文档零旧名。旧冻结历史文档（`docs/ZD-SV-*`、`docs/FEATURE-LEDGER.md`、`README.md` 等）中既有旧称历史文字未动；分支名/工作树路径按在飞引用保留，不用于新代码/产物/证据目录。
- 范围复核（仍不做/不宣称）：guest `zd_sv` 未 Rust 化、未接生产 `zd_pty`/`zd_session`/`zd_proot`/APK、未完成 vseat 冻结；不做完整 `SIGTTIN/SIGTTOU/TOSTOP`、Ctrl-Z/SIGTSTP、完整 jobs/fg/bg、`VEOF` 空缓冲、`VMIN/VTIME` 及 §5 未列 termios 字段；不做多 seat/多窗口、`zd_vt` 接线、真实 Android 屏幕 resize 事件；不做 `vim`/`htop`/`tmux` 长跑、16KB/x86_64 运行时、四臂性能、性能/实时性/可替换 proot 声明；后台组“不误收 SIGWINCH”未单列真机测试（代码仅向共享 `fg_pgid` 发信号；后台组不被 Ctrl-C 误杀已测）。本批未改冻结 `proto/zd-sv`/`accept/20261228/zd-sv-contract`，未 push、未合 `main`、未建 tag、未动其他工作树。