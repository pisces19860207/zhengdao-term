# unsafe 边界审计清单（P5 第 30 项）

审计日期：2026-12-20（2026-12-31 增补 `rust/zd_vseat`）。范围：`rust/*/src/**/*.rs`（不含 `target/`）。
本仓目标**不是零 unsafe**：JNI/FFI、ptrace、syscall、GPU 外部句柄本来就必须 unsafe；
要求的是边界少而集中、调用前提写清、新增可被 CI 拦住。

## 门禁

- `python3 tools/check-unsafe.py`（CI 执行）：
  - 新增 `unsafe` 只允许出现在 `tools/check-unsafe.py` 的 `ALLOWED_PREFIXES` 登记的
    专用 FFI / syscall 薄封装文件中；业务模块出现 `unsafe` 直接失败；
  - 新增（或显式改写的）`unsafe` 上方 3 行内必须有 `// SAFETY: <不变式与调用前提>`；
  - 存量以 `tools/unsafe-baseline.tsv` 逐文件、逐代码行文本计数豁免（挪行不产生噪音，
    新增同文本行会超出计数而失败）；存量清理后运行 `--write-baseline` 同步减小；
- 零 unsafe crate 强制 `#![forbid(unsafe_code)]`：当前 `rust/vt` 已加；
- 不引入 `cargo geiger` 等第三方门禁工具。

## 存量清单与审查结论（共 145 处）

风险分级：**高**＝用户输入/路径/跨进程内存可达；**中**＝进程生命周期、文件权限、
GPU/JNI 资源；**低**＝固定 ABI 探测与只读 syscall。

| 文件 | 处数 | 风险 | 边界与不变式 | 审查结论 |
|---|---:|---|---|---|
| `rust/proot/src/tracer.rs` | 38 | 高 | ptrace PTRACE_*、`process_vm_readv`/`process_vm_writev`、堆上 syscall 参数缓冲区；所有远端地址必须来自被 tracee 且经 `read_mem` 有界拷贝，失败走 `EIO/EFAULT` fail-closed | 已复核：部分读/写按实际返回字节处理，路径翻译失败不回落宿主路径；回归见 Rust 单测与 aarch64 CI（第 29 项继续扩矩阵） |
| `rust/proot/src/loader.rs` | 17 | 高 | 静态 ELF 映射 `mmap/mprotect`、跳转入口、`_exit`；尺寸/段边界来自已解析 ELF，映射前校验 `p_offset+p_filesz<=file_len`、页对齐 | 已复核：以 Rust 端检查后进入 syscall；loader 在独立进程运行，失败直接退出不继续执行坏映射 |
| `rust/core/src/acpfs.rs` | 19 | 高 | ACPFS guest 路径 `openat(O_NOFOLLOW)`/`fstatat`/`readlinkat`/`mkdirat`/`renameat`；fd 由 OwnedFd 持有，CString 拒 NUL；读/写均落在已解析目录 fd 内 | 2026-12-20 审查整改新增，已逐处加 `// SAFETY:`，2 项软链/预算/父目录替换单测 |
| `rust/core/src/agentstore.rs` | 15 | 高 | Agent 卸载/解包目录 fd `openat`/`fstatat`/`unlinkat`/`mkdirat`；只操作 home/rootfs fd 下经 O_NOFOLLOW 校验的路径，拒绝软链与共享系统目录 | 2026-12-20 审查整改新增，已逐处加 `// SAFETY:`，并发与软链逃逸回归 |
| `rust/core/src/tmpmanager.rs` | 26 | 高 | `openat/fstatat/fstat/unlinkat/unlinkat(AT_REMOVEDIR)/fchmod/fdopendir/readdir/close/utimensat`；只对已 `O_NOFOLLOW|O_DIRECTORY` 打开的 dirfd 操作，路径用 CString（拒 NUL），权限固定 0700/1777，拒绝软链 | 已复核：目录句柄 RAII 关闭，`readdir` 仅在 dirp 有效期间解引用，errno 经线程局部读取；11 项 Rust 单测覆盖软链拒绝/权限/陈旧清理/配额 |
| `rust/core/src/android_jni.rs` | 2 | 低 | 仅做 `jni::JNIEnv::from_raw`/`JObject::from_raw` 指针桥接，把 zdjni 第一方 JNI 句柄转给 `rustls-platform-verifier::android::init_with_env`；不取得对象所有权、不保存引用 | 已复核：调用方为 `nativeHttpInit`，保证 env 属于当前附着线程、context 为调用帧内有效引用；失败返回错误，不跨 FFI 保留 |
| `rust/core/src/docpeer.rs` | 1 | 低 | `getsockopt(SO_PEERCRED)` 查询本地 UDS 对端 UID；fd 来自当前 `UnixStream`，栈上 `ucred` 零初始化并按返回长度校验，失败返回 errno 不读未初始化内存 | 2026-12-21 T14 新增：只供文档桥校验 guest 与本 App 同 UID，不保留任何内核凭据 |
| `rust/proot/src/scratch.rs` | 1 | 低 | `sysconf(_SC_PAGESIZE)` 只读查询 | 通过；失败返回固定 4096 |
| `rust/pty/src/pty.rs` | 19 | 中 | `openpty`/`ioctl(TIOCSWINSZ/TCSETS/TIOCSCTTY)`/`read/write/close`/`waitpid`；fd 来自本模块创建并受 `OwnedFd` 管理 | 已复核：fd 生命周期由 RAII 持有，`waitpid` 校验 pid；JNI 层只暴露 fd 整数且句柄可关闭 |
| `rust/pty/src/bin/zd_pty_selftest.rs` | 3 | 低 | PTY 自测二进制中的 `isatty`/`tcgetattr` 调用 | 通过（仅测试工具） |
| `rust/probe/src/linux.rs` | 8 | 低 | `pipe/fork/exec/waitpid/ptrace` 探测内核能力；子进程路径固定 | 通过：探测失败返回 unknown 不阻断启动 |
| `rust/session/src/host.rs` | 7 | 中 | 会话宿主 `setsid/setpgid/kill/waitpid/dup2`；pid/pgid 来自本进程创建的子进程 | 已复核：信号只发给同会话子进程组，不做任意 pid kill |
| `rust/zd_vseat/src/unix.rs` | 32 | 中 | 虚席 host（原 `tools/zd-sv/vseat-host`，2026-12-31 Rustify Phase 1 收编）：共享页 `mmap/munmap` + `read_volatile/write_volatile` seqlock 读写、`memfd_create`、fork/setsid/waitpid/waitid/kill/poll/recv/send/`_exit`；共享页只经原子/volatile 访问并与 guest 按 seqlock/CAS 协议同步，kill 目标来自本模块创建的会话/进程组或经 /proc stat 核验的成员 | 2026-12-31 收编时逐处补 `// SAFETY:` 并登记本表；行为与收编前逐字节等价（仅注释新增），vseat-host 全部单测与套件回归不变 |
| `rust/zd_vseat/src/unix.rs` | 32 | 中 | 虚席 host（原 `tools/zd-sv/vseat-host`，2026-12-31 Rustify Phase 1 收编）：共享页 `mmap/munmap` + `read_volatile/write_volatile` seqlock 读写、`memfd_create`、fork/setsid/waitpid/waitid/kill/poll/recv/send/`_exit`；共享页只经原子/volatile 访问并与 guest 按 seqlock/CAS 协议同步，kill 目标来自本模块创建的会话/进程组或经 /proc stat 核验的成员 | 2026-12-31 收编时逐处补 `// SAFETY:` 并登记本表；行为与收编前逐字节等价（仅注释新增），vseat-host 全部单测与套件回归不变 |
| `rust/zd_sv_launch/src/main.rs` | 2 | 低 | 启动器 Rust 等价（M1 新增，M3 补登记）：`execv`/`perror` 薄 FFI；参数为 `CString`（已拒内部 NUL），字符串只读本地静态/参数缓冲，不跨 FFI 保留指针 | 2026-12-31 M3 补登记（Phase 1 新增该文件时漏登 ALLOWED_PREFIXES，HEAD 基线 `check-unsafe.py` 实为失败；本单补齐后门禁通过，行为未改） |
| `rust/zd_sv/src/sys.rs` | 216 | 高 | zd_sv M3+M4+M4.5 桥唯一 unsafe 边界（`resolve.rs`/`exec.rs`/`userptr.rs`/`exec_abi.rs`/`vseat.rs`/`vseat_abi.rs` 均为零 unsafe）：① M3 resolve 段：`zd_rs_resolve_*` 跳板与 C 引擎态薄封装、44 项 resolve ABI 自检；② M4 exec 段（新增 102 处）：`zd_rs_exec_*`/`zd_c_exec_*` glue 的引擎 exec 区全局态（`g_exec_*` 缓冲/区域表/基线快照/锁/通知页/guest sigacts/random/aux 值）经指针句柄访问；任意地址内存写（新 exec 栈压栈、ELF 段零填充、ucontext 寄存器/SP/PC）、`current_thread_pointer`（只读 tpidr_el0）、vfork 共享页 volatile 读写、`process_vm_readv/writev` 用户指针拷贝 iovec；`zd_rs_*` 跳板先做 162 项 exec 常量/布局 ABI 自检，失配 `-EIO` fail-closed；宿主机桩不进入引擎态 | 2026-12-31 M4 新增：所有裸指针/裸地址访问经 `CStrPtr`/`PtrList`/`ExecArena`/`write_mem` 等带界句柄收敛在 sys.rs；C 侧 `_Static_assert` 锁 `exec_region`/`guest_sigaction`/`ksigaction`/`stack_t`/`siginfo_t`/`timespec` 布局；真机 run-probe 全量：EXEC_OK 44 / 畸形 ELF 19 / 路径 114 / pathfuzz 950 / policy 98 与 C 基线同读数。2027-01-01 M4.5 新增 32 处（173→205）：③ vseat 段：`zd_rs_vseat_*` 13 入口跳板、`g_vseat` 字段访问器（index 0-7）、共享页 volatile/原子读写/CAS/栅栏/`yield`（`seat_map_*`，调用方持映射有效期与 seqlock 协议）、`uc_sigmask`/`getenv`/`unsetenv` glue、`AnonMap` 匿名 mmap 缓冲（Drop 时 munmap）、212 项 vseat 常量/布局 ABI 自检 fail-closed；`vseat.rs`（44+1 个函数迁移）与 `vseat_abi.rs` 零 unsafe。2027-01-01 M5 新增 11 处（205→216）：④ dispatch/signal 支撑段：`guest_cwd_mut`/`timer_id_set`（fchdir 与 timer_create 的引擎态写）、`cstr_bytes_static`（environ/静态 C 串读取）、`copy_mem`（ucontext 拷贝）、`call_guest_handler3/1`（guest 信号处理函数指针 transmute 调用）、`ExecCellU64::atomic_load`（g_exec_kill_owner 原子读）、`PtrMutList::new_raw`、recvmmsg 引擎 mmap 缓冲读写（read_u32_at/write_u32_at/read_u64_at/seat_copy_names）；`write_mem_checked` 语义并入 userptr（信号帧清洗走 process_vm 语义与 C 一致） |
| `rust/zd_sv/src/state.rs` | 12 | 中 | zd_sv M5 引擎全局态（`Raw<T>` 静态裸访问器）：g_rootfd/g_root_host/g_binds/g_vseat/g_exec_*（regions/base_maps/reclaim/exec buffers/shebang 数组）/g_guest_cwd/g_guest_exe/g_random/g_guest_sigacts/g_timer_ids/g_stats 等静态的 `get()` 基址访问，语义与 C 版直接读写 static 等价；调用方约束与 C 引擎一致（exec 锁串行化 / SIGSYS handler 单线程 / 初始化期单线程）；zclaim_internal_fd_raw 真实执行版为安全封装（gate6 调用） | 2027-01-01 M5 新增（混合构建不链接本模块；纯 Rust 构建 pure.rs 的 zd_c_* glue 全部指向本模块静态） |
| `rust/zd_sv/src/init.rs` | 7 | 中 | zd_sv M5 构造器：libc `getenv/realpath/getauxval/unsetenv` FFI（仅环境查询/路径规范化，动态链接器装载期解析）、`canon`（realpath 栈缓冲）、`.init_array` 构造器登记（与 C `__attribute__((constructor))` 等价）、sigsys 处理函数地址获取；初始化失败 exit_group(127) fail-closed | 2027-01-01 M5 新增（zdsv_init 逐分支等价迁移自 zd_sv.c:10135-10310） |
| `rust/zd_sv/src/pure.rs` | 61 | 中 | zd_sv M5 纯 Rust glue（仅 feature=pure Android 编译）：全部 `zd_c_*` 引擎态访问器落到 state.rs 静态（binds/rootfd/vseat/exec 区态/aux/random/sigacts/timers）、`zd_c_uc_set_sp/pc`（ucontext 字段写，偏移探针核验）、`zd_c_uc_sigmask_get`、地址访问器（gate 汇编符号，函数项直转裸指针/`addr_of!` 取真实符号地址）、`zd_c_zfd_alive`（gate6 fcntl F_GETFD，不递归回调 sys::zfd_alive）；布局由 C `_Static_assert` 与 Rust const assert 双重锁定 | 2027-01-01 M5 新增（混合构建由 zd_sv.c glue 承担同批函数）；真机 gate 修复去掉 2 处 `unsafe` 块（63→61；全仓 599→597 / SAFETY 460→458） |
| `rust/zd_sv/src/tramp.rs` | 1 | 高 | zd_sv M5 gate/跳板汇编：`global_asm!` 提供 `zdsv_gate_start`（raw syscall 门，与 C `__asm__` 逐指令一致）、`zdsv_gate_sigreturn`（rt_sigreturn）、`zdsv_jump_raw`/`zdsv_exec_trampoline`（exec 寄存器清零跳转）；extern 声明与 C 符号对齐；非 aarch64 目标 init 阶段 fail-closed | 2027-01-01 M5 新增（仅纯 Rust 构建编译；混合构建由 zd_sv.c 汇编提供同名符号） |
| `rust/zd_sv/src/signal.rs` | 3 | 高 | zd_sv M5 SIGSYS handler：guest 处理函数指针调用经 sys.rs `call_guest_handler3/1`（transmute，地址来自 rt_sigaction 登记的引擎态）；rt_sigreturn 信号帧清洗（读改写 uc_sigmask 经 userptr process_vm 语义，与 C zdsv_user_read/write 一致）；siginfo 布局常量（si_code@8/_syscall@24）为 arm64 内核 ABI | 2027-01-01 M5 新增（sigsys_handler/dispatch_guest_sigsys/zdsv_sanitize_rt_sigreturn 逐分支迁移） |
| `rust/core/src/prootexec.rs` | 4 | 中 | ACP/宿主 exec 子进程 `spawn`、`killpg`、等待；argv 直传不经 shell，进程组由本模块创建 | 已复核：超时/取消走 killpg，子进程失败回报结构化错误；4 项单测 |
| `rust/core/src/acpsession.rs` | 4 | 中 | ACP 子进程管道读写/关闭与进程组清理；ffi 句柄均来自 `File`/`Child` 自有对象 | 已复核：独立 stdout/stderr 管道非 PTY，关闭句柄后不再读写 |
| `rust/core/src/acpterm.rs` | 4 | 中 | ACP `terminal/*` 子进程创建、输出读取与终止；cwd/env 校验后 argv 直传 | 已复核：输出按上限截断，超时/取消清理进程组 |
| `rust/core/src/workbench.rs` | 5 | 中 | `geteuid` 与 `kill(pid/pgid, SIGTERM/SIGKILL/0)` 进程探活/终止；只接受调用方传入的候选进程组 | 已复核：`kill(0)` 仅探活，信号有上限重试，不作为安全边界单独信任 |
| `rust/scene3d/src/renderer.rs` | 2 | 中 | wgpu 外部 surface/句柄 FFI；句柄生命周期绑定 Renderer 实例 | 已复核：释放后置空，不重复释放 |
| `rust/zdjni/src/core_api.rs` | 1 | 中 | JNI 数组/字符串边界中的裸指针构造（`JByteArray::from_raw` 等） | 已复核：统一经 `jni_support` 校验长度/空指针，输入预算限制最大字节数 |
| `rust/zdjni/src/jni_support.rs` | 1 | 高 | JNI 入参 `JObjectArray`/`JString` 裸对象转换；只转换本次 native 调用携带的局部引用 | 已复核：转换前判空、UTF-8 失败返回结构化错误，回调失败清 pending exception 不冒顶 |
| `rust/zdjni/src/scene_api.rs` | 4 | 中 | Renderer 裸指针句柄 `Box::into_raw/from_raw` 及内存拷贝；句柄由 Kotlin 侧传入且校验非空 | 已复核：错误路径不二次释放；后续第 26/28 项迁入统一句柄表/自研绑定 |
| `rust/zdjni/src/session_api.rs` | 1 | 中 | 会话句柄表 `Box::from_raw` 释放 | 已复核：统一句柄表移除后释放一次 |

## 高风险模块复核要点

- **proot 路径翻译与内存读写**（`tracer.rs`）：`ptrace` 返回值、`process_vm_readv/iovec`
  长度均以内核返回值为准并做上界裁剪；路径翻译只输出 guest 映射内路径，无法解析时返回
  错误让系统调用失败，不退回宿主原路径。`clone3` 等未覆盖 syscall 由第 29 项矩阵兜底。
- **`/tmp` 目录句柄**（`tmpmanager.rs`）：使用 `openat2` 风格逐级 `O_NOFOLLOW` 打开，
  `fstatat/readdir` 只作用于已验证 fd；拒绝软链、校验 1777、配额/陈旧清理有单测。
- **JNI 入参**（`zdjni`）：字符串、数组长度统一经 `jni_support` 做预算限制与空指针检查；
  裸引用只存活于当前调用栈，不跨线程保存（缓存类/回调使用 `GlobalRef`）。
- **业务层**：`rust/vt` 已 `#![forbid(unsafe_code)]`；其余纯逻辑模块（json/ed25519/http 等）
  禁止直接引入 `unsafe`。

## 后续约束

- 第 26 项替换 `jni` crate 时，所有新 FFI 绑定只能放在 `rust/zdjni/src/jni_*.rs`
  薄封装内，并逐块写 `// SAFETY:`；句柄表继续只暴露安全 Rust API。
- 第 24 项自研 HTTP/TLS 层不写 `unsafe`（`rustls` 安全 API 足够）；如确需平台回调 FFI，
  单独登记允许文件并更新本清单与基线。