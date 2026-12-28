# zd_vpty T35 A 第一批接入设计（2026-12-28，候选，未冻结）

> 分支：`feat/zd-vpty-t35a-batch1-20261228`
> 基线：`accept/20261228/zd-sv-contract`（解引用 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`）
> 性质：与冻结 C `zd_sv` 原型配套的 vPTY 新候选；不改冻结契约语义、不接生产 APK／`jniLibs`／`zd_proot`、不是安全沙箱、不是完整 vPTY。最终全 Rust；本批 host 用第一方 Rust，guest 侧只在 C `zd_sv` 加 T35 A 最小 tty/seat 接入，C 是临时验证桥。

## 0. 一句话设计

测试宿主（App 主进程，Java）启动独立的 **vPTY host 进程**（第一方 Rust，非 seccomp guest）；host 创建 `socketpair`、一个 `memfd`（或文件后备）共享 seat 页，**fork/exec 出独立 guest 子进程**（Android bionic 启动器 + `LD_PRELOAD=libzd_sv.so`），把 socketpair 从端 dup 到 guest 的 0/1/2，把 seat 页 fd 以固定号 `198` 传入；guest 在 `zd_sv` SIGSYS 引擎里按 syscall 拦截 `ioctl`／`fstat`／`newfstatat`／`statx`／`readlinkat`／`openat`，读取共享 seat 状态并返回虚拟 tty 身份；host 在用户态跑最小行规程（canonical/raw、echo、擦除、`VEOF`、`VINTR`），并按 seat 里的前台进程组发送 `SIGINT`／`SIGWINCH`。**不是内核 PTY 直通**；guest 的 0/1/2 实际是 socket。

## 1. 进程／启动链

```
App 主进程（com.example.zdsvprobe，Java，仅测试 APK）
  └─ ProcessBuilder 启动 libzd_vpty_host.so --suite（独立 vPTY host 进程，Rust，不装 zd_sv seccomp）
       ├─ 创建 seat memfd（失败回退 files/seat 文件）、mmap(MAP_SHARED)
       ├─ socketpair(AF_UNIX, SOCK_STREAM)，parent 留 master，child 拿 slave
       ├─ fork/exec（Command + pre_exec）：
       │    child 独立进程组 setpgid(0,0)
       │    dup2(slave, 0/1/2)
       │    dup2(seat_fd, 198) 且清理 FD_CLOEXEC
       │    env: ZD_SV_ROOT / ZD_SV_BINDS / LD_PRELOAD=libzd_sv.so / ZD_VPTY_SEAT_FD=198
       │    execve(nativeLibraryDir/libzd_sv_launch.so, [launcher, guest-path, ...args])
       │      └─ bionic 启动器 execv(guest-path) 被 zd_sv SIGSYS 拦截
       │           └─ zd_sv 进程内 ELF loader 装载 guest（后续 exec 也是进程内 userland exec）
       └─ parent：用户态行规程；读取 master 输出到测试观察端 stdout/内存；waitpid 回收 guest
```

- 不可逆 seccomp（`SECCOMP_RET_TRAP`）只安装在 guest 进程的 `zd_sv` 构造器里；host 进程和 App 主进程不安装该过滤器。host 继承 Android App 域既有 seccomp（Test 中记录 host `/proc/self/status` 的 `Seccomp_filters`），guest 的过滤层数应比 host 多 1（zd_sv 过滤器）。
- guest 异常退出（崩溃、信号）只影响 guest；host 用 `waitpid` 回收并记录 raw wait status，继续运行后续用例或返回。
- guest 独立进程组（`setpgid(0,0)`）避免 host 的 `kill(-fg_pgid, ...)` 误伤 host／App 进程组。初始 seat `fg_pgid` 写为 guest 子进程的 pgid。
- 当前 C 注入桥保持现状：`libzd_sv_launch.so` + `LD_PRELOAD=libzd_sv.so` + `ZD_SV_ROOT`/`ZD_SV_BINDS`；**不使用 libc 级 `LD_PRELOAD` 包装 tty 函数**。tty 身份、ioctl、seat 同步全部走 `zd_sv` 的 trap 与 host Rust。
- 测试观察端：本批为 host 进程的 stdout／内存转录（不接 `zd_vt`、不接生产 App UI）；交互用例由 host `--suite` 内置脚本驱动并通过 stdout 标记与转录输出。

## 2. seat 状态：跨进程共享与 exec 重映射

### 2.1 权威副本与布局

权威副本是 host 创建并持有的共享页（`MAP_SHARED`），guest 只映射同一对象。布局定义在 `tools/zd-sv/zd_vpty_seat.h`，Rust 侧 `tools/zd-sv/vpty-host/src/seat.rs` 用同偏移常量并以单测断言一致（C 侧 `_Static_assert`）。

| 偏移 | 大小 | 字段 | 说明 |
|---|---:|---|---|
| 0 | 8 | magic | `ZDVPTY01` |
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

- 共享页创建：host 先 `memfd_create("zd-vpty-seat", MFD_CLOEXEC)`，`ftruncate(4096)`，`mmap(PROT_READ|PROT_WRITE, MAP_SHARED)`；若 App 域不允许 memfd，则回退 `files/zd_vpty_seat.bin`（`O_RDWR|O_CREAT|O_TRUNC`，同样 mmap）。创建失败则 host 失败退出，不启动 guest。
- 传递：host 在 `pre_exec` 把 seat fd `dup2` 到固定号 `198`（`dup2` 清 CLOEXEC），env `ZD_VPTY_SEAT_FD=198`。以后每次 guest 内 `execve` 只是 userland exec，不改变内核 fd 表；198 仍指向同一可重开对象。
- 并发：读写者使用 seq/lock 的 seqlock 协议；termios/winsize/fg_pgid 同属一个状态块，写入后对 host 可见。读者重试上限 1024 次，失败返回 `-EIO`；写者抢锁上限 10000 次，失败返回 `-EBUSY`（文档与测试覆盖坏指针/竞争失败路径的错误契约）。
- 初始值：canonical + echo + ISIG（`ICANON|ECHO|ECHOE|ECHOK|ISIG|IEXTEN`）、`ICRNL|IXON`、`OPOST|ONLCR`、`CS8|CREAD|B38400`，winsize 24×80，标准 `c_cc`（VINTR=3、VERASE=127、VKILL=21、VEOF=4、VTIME=0、VMIN=1、VSUSP=26 等）。

### 2.2 exec 后映射生命周期与失败窗口

1. `zd_sv` 构造器在 `snapshot_base_maps()` 之后调用 `vpty_init()`：校验 env、`mmap(198, 4096, MAP_SHARED, offset 0)`、校验 magic/version/page_size，记录 guest 0 的 socket dev/ino 作为 seat 流身份；`ZD_VPTY_SEAT_FD` 存在但任何校验失败都置 `status=failed`（fail-closed，不回落成普通 socket）。
2. **每次** `zd_sv` 进程内 exec 成功后调用 `vpty_seat_remap_after_exec()`：先 `munmap` 旧映射，再用 fd 198 直接 `mmap`；直接 mmap 失败时尝试 `open("/proc/self/fd/198", O_RDWR|O_CLOEXEC)` 重开后备对象再 mmap（memfd 与文件后备都可通过 `/proc/self/fd` 重开，避免把“不可重开的匿名共享页”当唯一真源）。
3. 对非首次 exec（`old_was_mapped`），在旧映像 unmap 前调用 `vpty_seat_pre_exec()` 显式 `munmap` seat 页并把 `map_valid=0`；该动作处于 exec 不可返回点之后；即使随后 remap 失败，也不会在旧栈上继续跑。
4. 每次 exec 在 `zd_close_cloexec_fds()` 之后才 remap：若 guest 故意给 198 设 `FD_CLOEXEC`、或 fd 被关闭，则 `zd_close_cloexec_fds`（模拟内核 exec 的 CLOEXEC）关闭 198，remap 必然失败，`status=failed/map_valid=0`。之后所有 tty 服务**明确失败**：白名单 tty ioctl 返回 `-EIO`，seat fd 的 `fstat` 返回 `-EIO`，`readlinkat /proc/self/fd/<seat>` 返回 `-EIO`，虚拟路径 `stat` 返回 `-EIO`，`openat("/dev/tty"|"/dev/pts/0")` 返回 `-EIO`；普通 socket I/O（0/1/2 的 read/write）不经过 seat，仍可将错误标记写回 host。该路径有独立测试（helper 给 198 设 CLOEXEC 后 exec 自身，断言 EIO 且进程不崩溃）。
5. host 端若 seat 页自身映射失败（创建/mmap 失败）直接拒绝启动 guest；guest 端 map 失败不崩溃，按失败契约返回 EIO。
6. 状态一致性：guest 仅通过 ioctl 改共享页；host 行规程每处理一个输入字节前读取 termios/fg_pgid；`SIGWINCH` 由 host resize 或 guest `TIOCSWINSZ` 触发。测试验证 guest 多次 exec（helper 自 exec 两阶段）后 termios/winsize/fg_pgid 仍一致，且 host 进程看到的共享页快照与 guest 读数相同。

## 3. tty ioctl 契约（syscall 级）

- seccomp trap 清单新增 `__NR_ioctl`、`__NR_fstat`。`handle_syscall` 对这两个 nr 先分流；非 seat fd 原样 `gate6(__NR_ioctl/__NR_fstat)` 透传（保持所有既有程序语义，绝不吞无关 ioctl）。
- seat fd 识别：启动时记录 guest fd 0（socket）的 `st_dev/st_ino`；任意 fd（含 dup、`/dev/tty` 打开所得）`fstat` 后 dev/ino 相同即视为 seat 流。guest 0/1/2 指向同一 socket 时全部命中。关闭了 0/1/2 中某个不影响其余；若全部关闭，`/dev/tty` 找不到 seat 流返回 `-ENXIO`。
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
- seat 失效（见 §2.2）时，命中上表白名单的 request 返回 `-EIO`，非白名单 seat request 仍 `-ENOTTY`，非 seat 透传不变。

## 4. 虚拟 tty 身份与路径契约

- 单 seat 虚拟节点固定为 **`/dev/pts/0`**（`ZD_VPTY_TTY_PATH`，不读环境变量、不接受 guest 配置）。不合成通用 procfs/pid namespace，不扩大既有 `/proc`、`/sys` 白名单。
- 身份常量：`st_mode = S_IFCHR|0620`；`st_rdev = makedev(136,0)`（0x8800）；虚拟 `st_dev = 0x5a`、`st_ino = 1`（与 `statx` 的 dev_major=0、dev_minor=0x5a、ino=1 一致）；`st_uid/st_gid` 用 guest 启动时的 uid/gid；`st_nlink=1`、`st_blksize=4096`。
- `fstat`（新增 trap）：fd 是 seat 且 seat 正常 → 先内核 fstat 再覆写为上述字符设备身份，安全写回；seat 失效 → `-EIO`；内部 fd（≥900）→ `-EBADF`；普通 fd → 透传。
- `stat`/`fstatat`（`newfstatat`）：
  - 空路径 + `AT_EMPTY_PATH` 且 fd 是 seat → 合成身份；失效 → `-EIO`。
  - guest 绝对/相对词法规范化后等于 `/dev/pts/0` → 合成身份；失效 → `-EIO`。
  - `/proc/self/fd/<n>`（含 `thread-self`、own-pid、`.`/重复斜杠等既有等价拼写）指向 seat fd → 同样合成身份；失效 → `-EIO`。
  - 其余保持既有路径解析与快速路径，不改变。
- `statx`：与 `newfstatat` 同一匹配面（路径、`AT_EMPTY_PATH`、proc fd 路径）合成 256 字节 `struct statx`（`stx_mask=STATX_BASIC_STATS` 等字段）；失效 → `-EIO`。
- `readlinkat`：`/proc/self/fd/<seat fd>`（任意等价路径）返回虚拟字符串 `/dev/pts/0`，按既有 readlink 截断/错误语义；失效 → `-EIO`。其余 `/proc/self/fd` 仍走既有 WP-4 虚拟视图；绝不泄露宿主 rootfs／devpts／`/dev` 路径。
- `openat`：规范化路径等于 `/dev/tty` 或 `/dev/pts/0` 时，若 seat 正常则复制一个 seat 流 fd（`F_DUPFD`/`F_DUPFD_CLOEXEC`，保留 `O_CLOEXEC`），若找不到 seat 流 `-ENXIO`，seat 失效 `-EIO`；`O_DIRECTORY` 返回 `-ENOTDIR`。返回的 fd 通过 socket inode 比较仍是 seat，fstat/readlink 身份一致。
- `faccessat`/`faccessat2` 对 `/dev/pts/0`、`/dev/tty`：seat 正常时 `F_OK/R_OK/W_OK` 成功，`X_OK` 返回 `-EACCES`；失效 `-EIO`。
- `ttyname()` 链路：`isatty(0)`（TCGETS 成功）→ `/proc/self/fd/0` readlink 得 `/dev/pts/0` → `stat("/dev/pts/0")` 与 `fstat(0)` dev/ino/rdev 一致，返回 `/dev/pts/0`。测试同时用直接 syscall 验证 readlinkat/stat/fstat/statx，避免只在动态 glibc 成立。
- 不把 `/dev/tty` 或 `/dev/pts/0` 变成通用 procfs 合成；只做上述精确路径与 fd 身份翻译，属于 vPTY 本批新增语义，不按 WP-5 处理。

## 5. host 用户态行规程（Rust）

- 位置：`tools/zd-sv/vpty-host/`（第一方 Rust，零第三方 crate，Cargo.lock 入库）。`src/ldisc.rs` 为纯状态机（可在宿主单测），`src/seat.rs` 共享页布局与 seqlock，`src/unix.rs` 负责 socketpair/fork-exec/waitpid/轮询，`src/suite.rs` 为真机探针套件，`src/main.rs` 提供 `--suite` 与 `--host` 模式。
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

- 新增 `tools/zd-sv/zd_vpty_seat.h`（布局/常量/静态断言）。
- `tools/zd-sv/zd_sv.c` 改动限定：
  1. 包含头文件与 vpty 全局状态；
  2. `vpty_init()`（构造器内 `snapshot_base_maps()` 后、安装 seccomp 前）；
  3. exec 路径 `vpty_seat_pre_exec()` / `vpty_seat_remap_after_exec()`；
  4. `handle_syscall` 新增 `ioctl`/`fstat` 分支、路径族中虚拟 tty 身份、`proc_fd_readlink_view` seat 分支、`openat` `/dev/tty`/`/dev/pts/0` 分支、`faccessat*` 分支；
  5. `install_filter` trap 清单新增 `__NR_ioctl`、`__NR_fstat`。
- 不重写 guest ELF loader/路径解析/并发引擎；不加入 libc 级 `LD_PRELOAD` tty 桩；不改冻结的 `docs/ZD-SV-CONTRACT.md` 与 `docs/FEATURE-LEDGER.md`；不产 `jniLibs`。
- Rust 化替换计划：本批 host `tools/zd-sv/vpty-host` 的状态机、seat 协议、信号/进程模型按可直接迁入 `rust/zd_vpty` 拆分（`ldisc`/`seat`/`session` 模块），guest 侧 C 接入点在契约固定后按 `zd_sv` 现有声明式 syscall 分发等价迁入 Rust，不改变本设计契约。当前桥与测试专用 launch 路径不进入生产 APK/`zd_proot`。

## 8. 验证门禁（M1 对齐 + 补齐项）

- **先红后绿**：在未给 `zd_sv.c` 加 vPTY 接入的冻结基线上，用 host 探针运行新 vPTY 测试，必须得到失败（缺少 vPTY 能力、`ALL_EXIT_OK=0`，旧非 PTY 检查仍 pass），保存日志；接入 C 后转绿。
- **硬门**：MainActivity 把 `libzd_vpty_host.so --suite` 作为独立子进程运行，输出解析后写入 `app_result.txt`；`run-probe.sh` 要求所有 vPTY 标记（含 `ZD_VPTY_T35A_BATCH1_OK`、`ZD_VPTY_T35A_BATCH1_HARD_GATE_OK`、`ZD_VPTY_HOST_SURVIVED_OK`、`ZD_VPTY_STATIC_RAW_OK`、`ZD_VPTY_TTY_IDENTITY_OK`、`ZD_VPTY_EXEC_SEAT_OK`、`ZD_VPTY_SEAT_LOST_FAIL_CLOSED_OK`、`ZD_VPTY_BASH_I_OK`、`ZD_VPTY_DASH_I_OK`、`ZD_VPTY_INTR_OK`、`ZD_VPTY_JOBS_OK`、`ZD_VPTY_WINCH_OK`、`ZD_VPTY_READ_LINE_OK`）和既有 28 项硬门＋EXEC／POLICY／PATHFUZZ／hotpath／review4/5/6 全部存在；缺任一或 vPTY 失败使 `ALL_EXIT_OK=0`／`run-probe.sh` 非 0。
- 真实设备：`AD3J023824001723` App 域探针；新证据目录放新目录（不覆盖旧 canonical/负例证据），记录路径/大小/SHA-256。
- 变异：至少两个单文件变异并恢复（① 去掉 exec 后 seat 重映射 → 第 5 条红；② 去掉 TCGETS 处理或改坏 stat/fstat tty 身份 → 第 2/4 条红），记录红→只恢复被改文件→再绿，恢复后 `git diff --check`/工作树干净。
- 其他门禁：host Rust `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --locked`；NDK r27 重建 arm64 `libzd_sv.so` + x86_64 仅编译检查；新 arm64 库字节数/SHA-256；`check-declarations.sh`；`bash -n`；`git diff --check`。
- 范围外：不接生产 `zd_pty`/`zd_session`/`zd_proot`/APK；不做 `vim`/`htop`/`tmux` 全屏长跑/多会话/多窗口/16KB 运行时/x86_64 运行时；不重跑四臂；不宣称性能/实时性/可替换 proot；不把本批称为完整 vPTY。
- **执行结果**：先红后绿、两个单文件变异红绿、真机 App 域证据均已执行，详见 §11。

## 9. 预实验对齐验收项（真机 App 域）

1. 独立进程 & seccomp：host 与 guest pid 不同，host 自读 `Seccomp_filters`，guest 读 `Seccomp_filters` 为 host+1（zd_sv 过滤器），guest 崩溃被 host 回收且 host 后续用例继续。
2. `bash -i`：交互提示符、可执行命令、退出码正常。
3. `dash -i`：交互提示符、命令、退出码正常，无 job control 警告。
4. `test -t 0` 为真；`tty` 输出 `/dev/pts/0`；`stty -a` 成功且包含 icanon/echo/isig。
5. Python `os.isatty(0)` 为真、`os.ttyname(0) == "/dev/pts/0"`、`os.tcgetpgrp(0) > 0`。
6. `read` 输入 `abX\bY\n`：host 回显含 `abX\b \bY`，guest 得到 `abY`。
7. `/dev/tty` 可写：shell 重定向与 helper open 均输出成功。
8. Ctrl-C：host 处理 VINTR 向 fg_pgid 发 SIGINT，前台 `sleep 30` 被终止并回到提示符，后台 sleep 不受影响。
9. `jobs` 与后台作业：`sleep 20 &`、`jobs` 看到后台作业；bash 转录无 “no job control”。
10. 虚拟身份：`stat`/`fstat`、`statx`、`/proc/self/fd/0` readlink 与 `ttyname()` 一致，不出现宿主 rootfs／devpts 路径。
11. 直接 syscall + 静态 helper：`smoke-vpty` 静态二进制用 raw `syscall(__NR_ioctl/readlinkat/newfstatat/fstat/statx)` 验证全部通过。
12. seat 跨进程与 exec：helper 连续自 exec（stage0→stage1→stage2）后 termios/winsize/fg_pgid 保持一致，host 共享页快照一致；198 fd 设 CLOEXEC 后 exec 的丢失路径返回 EIO 且 helper 报告 fail-closed。
13. 窗口 resize：host resize 后前台 helper 捕获 SIGWINCH 并读回新 rows/cols；host 只向共享 `fg_pgid` 发 `SIGWINCH`（代码路径），后台组不误收 SIGWINCH 本批未单列真机测试（后台组不被 Ctrl-C 误杀已验证，见第 8 条）。
14. 非 PTY 回归：既有 28 硬门、EXEC、POLICY、PATHFUZZ、hotpath、review4/5/6 全过，新 vPTY 测试成为硬门。

## 10. 已知未做 / 未验边界（本批结束时按实际复核）

- 未 Rust 化 guest `zd_sv`、未接生产、未完成 vPTY 冻结；本批只是 T35 A 第一批候选。
- 不做完整 `SIGTTIN/SIGTTOU/TOSTOP`、Ctrl-Z/SIGTSTP、完整 jobs/fg/bg；`VEOF` 空缓冲、`VMIN/VTIME`、完整 termios 字段支持见 §5 限制。
- 不做多 seat/多窗口、`zd_vt` 接线、真实 Android 屏幕/终窗口 resize 事件（探针用 host API 调 resize）；不做 16KB/x86_64 运行时、`vim`/`htop`/`tmux` 长跑、四臂性能。
- 设备为 SDK 37 / 4KB 页 / arm64 App 域探针；不是安全沙箱。

## 11. 实施与真机验收证据（2026-12-29）

- 工作树/分支：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vpty-t35a-batch1`，`feat/zd-vpty-t35a-batch1-20261228`；基线 `accept/20261228/zd-sv-contract` = `d5e7ffc61f38f2e9203e6618d4d31fc556782383`。本文件与实现同批本地提交；不 push、不合并 `main`、不建 tag，不改冻结契约／`docs/FEATURE-LEDGER.md`／生产 APK／`jniLibs`／`zd_proot`。
- 本地门禁：host Rust `cargo fmt --check`、`cargo test --locked --offline`（16 passed）、`cargo clippy --all-targets --locked --offline -- -D warnings`、`cargo check --target aarch64-linux-android --locked --offline` 通过；NDK r27 arm64/x86_64 构建与 probe APK 构建通过；`check-declarations.sh` → `ZD_SV_DECLARATIONS_OK files=35`；`bash -n tools/zd-sv/probe/{build-probe,run-probe}.sh`、`git diff --check` 通过。
- 构建产物（最终绿 `%TEMP%\zd_vpty_t35a_b1_green_after_mut2_out`；`%TEMP%` = `C:\Users\guoli\AppData\Local\Temp`）：
  - 冻结基线源码经 `build-probe.sh` 仅编译的 arm64 `libzd_sv.so`：101384 B，SHA-256 `45ba0b8a4f6d55107b4666a08a21a88e47da9c7a86363417f46ea119e0decbf2`（仅用于基线红，未改源码语义）。
  - 新 arm64 `libzd_sv.so`：107448 B，SHA-256 `f9ab3a6c66d3e83a3be5a74ef3160d46eb5c93057072261a1949079d27dab091`。
  - x86_64 `libzd_sv.so`（只编译检查）：5840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`。
  - arm64 `zd_vpty_host`：421624 B，SHA-256 `f819c8b2acc69abcddd8089ec73b24f095a1c1ddcea9fbd96975691ee85d917d`。
  - arm64 `zd_sv_vpty_test`：439176 B，SHA-256 `6151eb98f7455ff9523f8e0f962e7bb8d334913421b27459a73f0f6b88478d4b`。
  - 最终绿 `zdsv-probe.apk`：635663 B，SHA-256 `b0ec9427deddc3db23b9208ddb419f94dc2fa9d0bb0e3492c355392aeae3e2b2`（较早绿 `green3` APK 为 635663 B / `d49cc408a79fc0dde9125292a73050ea63842c88bd30bd52edf602901947b440`，差异仅签名/打包时间，库与 host 哈希一致）。
- 真机证据（设备 `AD3J023824001723`，Android App 域；全部使用新目录，未覆盖旧 canonical/负例证据）：
  - 基线红：`%TEMP%\zd_vpty_t35a_b1_baseline_red_out\app_result.txt` 29194 B，SHA-256 `2ef8e77a8ef439b4e721095f61730d6ec408f9ed556ccb6043e05ada09a94583`；日志 `%TEMP%\zd_vpty_t35a_b1_baseline_red.log` 37931 B，SHA-256 `f5d5e61d109c09ae197c9de8664b3dbec815ecbeba241c3b7c37e52f6f901b27`。读数：`VPTY_HOST_EXIT=1`、`ZD_VPTY_SUITE failed_cases=7 all_pass=0`、`ZD_VPTY_T35A_BATCH1_FAIL=1`、`ALL_EXIT_OK=0`、`PROBE_DONE=1`，缺少 11 个 vPTY 标记；`ZD_VPTY_STATIC_RAW_READINGS exit_ok=false basic_fails=25 guest_filters=2 host_filters=1`（guest 过滤器已比 host 多 1，但缺 vPTY trap）；旧非 PTY 硬门读数均通过（run-probe 因缺 `ZD_VPTY_T35A_BATCH1_HARD_GATE_OK` 非 0）。
  - 实现绿（首次全过）：`%TEMP%\zd_vpty_t35a_b1_green3_out\app_result.txt` 26953 B，SHA-256 `078338d222de8a9a253c5abde259942b950e01ce6d58deed9e84d9f3d006fb8e`；日志 `%TEMP%\zd_vpty_t35a_b1_green3.log` 34856 B，SHA-256 `d4e2b7a9d51d7fd5618f927e2c74a63280519615386401186c8c7f794914a294`。读数：`ZD_VPTY_SUITE failed_cases=0 all_pass=1`、`ZD_VPTY_T35A_BATCH1_OK`、`VPTY_HOST_EXIT=0`、`ZD_VPTY_T35A_BATCH1_HARD_GATE_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
  - 变异 1（单文件，`zd_sv.c:4222` 的 `vpty_seat_remap_after_exec();` 注释掉，不重映射 exec 后 seat）：`%TEMP%\zd_vpty_t35a_b1_mut1_red_out\app_result.txt` 26866 B，SHA-256 `7f96669d92aa6b4c9177f59f71c410c315c13f2599abb36e7326ffc1131ff145`；日志 35242 B，SHA-256 `9d57736428587044d128d632f4c445cdc03eeddb35776334072b5b0a4a8890f8`；变异库 arm64 106888 B / `dc5296191ef38daa939d6998f2f6050e2263347ae97bc749416e3b8abf814709`。读数：`exec_seat=FAIL`（`exec_seat:exit0`、`stage1`、`stage2`、`host_seat_snapshot` 全红），缺 `ZD_VPTY_EXEC_SEAT_OK`；`ZD_VPTY_SUITE failed_cases=3 all_pass=0`、`VPTY_HOST_EXIT=1`、`ALL_EXIT_OK=0`。仅从备份恢复 `zd_sv.c`（SHA-256 回到 `e42540b5f90f518d9f43fb50831c016a7543e088e4f259074fc2389472261875`）后复绿：`%TEMP%\zd_vpty_t35a_b1_green_after_mut1_out\app_result.txt` 26907 B，SHA-256 `a28285be7808cd6f8eecf6ee9220391acba248d0d3555d208f098728b7c83f68`；日志 35012 B，SHA-256 `cb46f534287c5c0f77ac936477f3b020aa29fc780d293c4857fff8ab21e94c36`，exit 0 / `ZD_SV_APP_DOMAIN_PROBE_OK`。
  - 变异 2（单文件，`zd_sv.c:2612` 的 `case TCGETS:` 改为不匹配常量，去掉 TCGETS 处理）：`%TEMP%\zd_vpty_t35a_b1_mut2_red_out\app_result.txt` 27291 B，SHA-256 `dd1588da55b8b768b2502bbec89e59745f5573f41488f67d7baa1ada7a735364`；日志 35673 B，SHA-256 `ea9cf5348e1aadc02a2f1ebce0e92269a05bd2bf33f2319f33c34c02572824db`；变异库 arm64 107448 B / `fe3d287af2ce91cc6d962775c2c4606fbee8b44da9f316adac61646f6ffe8fe9`。读数：`static_raw_basic=FAIL`（`static_raw_basic:unknown_ioctl_enotty`、`VPty_OK:TCGETS` 红；`basic_fails=4`），缺 `ZD_VPTY_STATIC_RAW_OK`、`ZD_VPTY_TTY_IDENTITY_OK` 等；`ZD_VPTY_SUITE failed_cases=5 all_pass=0`、`VPTY_HOST_EXIT=1`、`ALL_EXIT_OK=0`。恢复 `zd_sv.c` 后最终复绿：`%TEMP%\zd_vpty_t35a_b1_green_after_mut2_out\app_result.txt` 26912 B，SHA-256 `65ad36a855a35b8d41863ca258d25087bd5473d8b841c0ca80e5f03e6e08a7a0`；日志 35017 B，SHA-256 `142824a374fdf7fc4f81cfb1d9992bb4b28559776724c1ad6d30b988759dc0eb`，exit 0 / `ZD_VPTY_SUITE failed_cases=0 all_pass=1` / `ZD_VPTY_T35A_BATCH1_HARD_GATE_OK` / `ALL_EXIT_OK=1` / `ZD_SV_APP_DOMAIN_PROBE_OK`。
- 预实验对齐 10 项与补齐读数（最终绿/首次绿 transcript）：
  1. 独立进程与 seccomp：`ZD_VPTY_HOST_SECCOMP_FILTERS=1`；`VPty_HELPER_STATIC=1`、`VPty_GUEST_SECCOMP_FILTERS=2`、`host_pid=28346` / `guest_pid=28347`（不同进程）；`crash_reap=PASS`（`VPty_CRASH_EXIT=signal=31`、`VPty_CRASH_REAP_OK=1`）；`ZD_VPTY_HOST_SURVIVED_OK`。
  2. `bash -i`：`VPty_BASH_PROMPT_SEEN=true`、`VPty_BASH_I_OK=1`、`VPty_BASH_ISATTY_OK=1`、`VPty_TTY_CMD=/dev/pts/0`、`bash_interactive=PASS`、`ZD_VPTY_BASH_I_OK`；无 “no job control”/“cannot set terminal process group” 警告。
  3. `dash -i`：`dash_interactive=PASS`、`ZD_VPTY_DASH_I_OK`、`VPty_DASH_ISATTY_OK=1`、`VPty_DASH_TTY=/dev/pts/0`。
  4. `test -t 0` 与 `stty -a`：`VPty_BASH_ISATTY_OK=1`；`stty -a` 成功输出 `speed 38400 baud; rows 24; columns 80; ... isig icanon iexten echo echoe echok ...`，含 `icanon`/`echo`/`isig`。
  5. Python：`VPty_PYTTY True /dev/pts/0 28365`（`os.isatty(0)` 真、`os.ttyname(0)=/dev/pts/0`、`os.tcgetpgrp(0)>0`）。
  6. `read` 回显/擦除：`VPty_READ_RESULT=[abY]`；helper `VPty_READ_LINE_VAL=[abY\n]`、`VPty_READ_LINE_OK=1`、`len=4`；raw 字节回显模式 `abX\x08 \x08Y` 由 suite 断言通过；`read_line_static=PASS`。
  7. `/dev/tty`：shell `echo ... > /dev/tty` 输出 `VPty_DEVT_TTY_SHELL_OK=1`；helper `VPty_DEVT_TTY_OPEN_OK=1`、`VPty_OK:dev_tty_open_fstat_identity`、`VPty_OK:dev_tty_write`；`/dev/pts/0` open 同样成功。
  8. Ctrl-C：`VPty_INTR_ELAPSED_MS=402`、`VPty_AFTER_INTR_OK=1`、`VPty_BG_ALIVE_AFTER_INTR=1`、`ZD_VPTY_INTR_OK`；后台 `sleep 20` 在 host 向 fg_pgid 发 SIGINT 后存活。
  9. `jobs`：`VPty_BG_STARTED=28370`、`VPty_JOB: [1]+ Running sleep 20 &`、`ZD_VPTY_JOBS_OK`；`jobs`/后台作业正常。
  10. 虚拟 tty 身份与直接 syscall：静态 helper raw syscall 通过 `VPty_OK:TCGETS/TIOCGWINSZ/TIOCGPGRP/TIOCGPTN`、`VPty_READLINK0=/dev/pts/0`、`VPty_IDENTITY_MATCH=1`、`fstat0_char_identity`/`stat_pts0_char_identity`/`fstat_stat_identity_match`/`stat_proc_self_fd0_identity`/`statx_pts0_identity`、`badptr_TC*_EFAULT`（10 项坏指针）、`unknown_seat_ioctl_ENOTTY`、`non_seat_*` 透传，`VPty_BASIC_PROCFD_BADPTR=1`、`VPty_BASIC_FAILS=0`、`VPty_BIONIC_TTYNAME=/dev/pts/0`、`VPty_BIONIC_TTYNAME_OK=1`；`static_raw_basic=PASS`、`ZD_VPTY_STATIC_RAW_OK`、`ZD_VPTY_TTY_IDENTITY_OK`。
  11. 跨进程 seat 与 exec：`exec_seat=PASS`、`ZD_VPTY_EXEC_SEAT_OK`；transcript 中 stage0 `verase=8 rows=37 cols=111 pgrp=21972`、stage1/stage2 `SEAT_OK=1`、stage2 最终 `verase=127 rows=41 cols=99 pgrp=21972`；`VPty_HOST_SEAT_SNAPSHOT rows=41 cols=99 verase=127 fg_pgid=21972`；`seat_lost=PASS`、`VPty_LOSE_SEAT_CLOEXEC_SET=1`、`lost_*_EIO`（TCGETS/fstat/readlink/stat/statx/open devtty/open pts0）全通过、`ZD_VPTY_SEAT_LOST_FAIL_CLOSED_OK`。
  12. 窗口 resize：`winch=PASS`、`VPty_WINCH_OK=1 rows=40 cols=100`；`VPty_WINCH_IOCTL_OK=1 got=1 timeout=0 rows=33 cols=101 r1=0 r2=0`；`ZD_VPTY_WINCH_OK`；host 共享页快照与 guest 一致。
  13. 非 PTY 回归：最终绿/首次绿 `ZD_SV_APP_DOMAIN_PROBE_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`；`EXEC_TESTS_FAIL=0`、`POLICY_CHECKS=98`、`PATHFUZZ_CASES=950`/`CORPUS=240`/`COV_CELLS=503`/`COV_NOVEL=142`/`ESCAPE_CHECKS=211`、`HOTPATH_ADV_CHECKS=1019`/`FAILS=0`、`HOTPATH_MT checks=960 fails=0`、`SMOKE_INSTALL_POSTINST_UNVERIFIED`（条件项不变）、`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_GAPS_SMOKE_OK`、`ZD_SV_INSTALL_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK`、`ZD_SV_REVIEW4/5/6_REGRESS_OK`、`ZD_SV_HOTPATH_REGRESS_OK`、`BINDS_OPENAT2_ROOT_EXDEV_OK`、`ZD_SV_FD_META_OK`、`ZD_SV_PROC_FD_VIEW_OK`/`VARIANT_OK`、`ZD_SV_PIDFD_GETFD_DENIED`、`BLOCK_IO_URING_SETUP_OK`/`ENTER_OK`、`SET_ROBUST_LIST_ABI_OK`、`EXEC_AT_RANDOM_FRESH_OK`/`EXEC_MODE_CHECK_OK`、`P2E_BIND_PEER_OK`；12 个 `ZD_VPTY_*` 硬门标记与 `ZD_VPTY_T35A_BATCH1_HARD_GATE_OK` 全部由 `run-probe.sh`/`MainActivity` 校验存在。
- 真机调试中发现并修复的两处测试断言问题（均属 host suite，不改变契约）：① Python pgrp 行可能带 bash readline 的 ANSI CSI 前缀（`\x1b[?2004l`），`sanitize()` 未剥离导致解析误判；已改为剥离 CSI 并在等待后轮询解析 pgrp；② `smoke-vpty` `read-line` 的 `VPty_READ_LINE_VAL=[abY\n]` 含换行，suite 断言原按单行匹配；已按实际包含换行的值断言，并保留回显字节模式断言。修复后 green3/最终绿 `failed_cases=0 all_pass=1`。
- 范围复核（仍不做/不宣称）：guest `zd_sv` 未 Rust 化、未接生产 `zd_pty`/`zd_session`/`zd_proot`/APK、未完成 vPTY 冻结；不做完整 `SIGTTIN/SIGTTOU/TOSTOP`、Ctrl-Z/SIGTSTP、完整 jobs/fg/bg、`VEOF` 空缓冲、`VMIN/VTIME` 及 §5 未列 termios 字段；不做多 seat/多窗口、`zd_vt` 接线、真实 Android 屏幕 resize 事件；不做 `vim`/`htop`/`tmux` 长跑、16KB/x86_64 运行时、四臂性能、性能/实时性/可替换 proot 声明；后台组“不误收 SIGWINCH”未单列真机测试（代码仅向共享 `fg_pgid` 发信号；后台组不被 Ctrl-C 误杀已测）。