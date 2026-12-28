DONE

# zd_sv 契约固化前收口：差距审计与收口决策清单（2026-12-28）

> **本轮仅审计**：只读静态核对源码、探针与 smoke 测试，并在独立 docs-only 分支产出本清单；未修改任何代码、测试、探针、库或既有文档，未重跑真机探针/四臂，未 push。
>
> **审计基线**：`proto/zd-sv` 的 `881b58d63ad821e359cf263b9e3cff2643726f94`（热路径 v2 已验收并入；v1 冻结对象/ tag 未动）。本清单工作树为 `C:\Users\guoli\AndroidStudioProjects\wt-zd-sv-contract-closure`，分支 `docs/zd-sv-contract-closure-20261228`。下文源码/测试行号均以 `881b58d` 树为准。
>
> **定位与路线**：`zd_sv` 是“可信 rootfs 场景替代旧后端”的 C 原型，**不是恶意 guest 安全沙箱**，不能宣称可替换 proot 或生产 `zd_proot`。按既有路线，先完成本清单的契约固化前收口，再契约固化，之后才进入 vPTY；本清单不是新冻结，也不改动 v1 冻结 tag `accept/20261228/zd-sv-prototype`（仍指向 `eb28de8`）。

## 1. 路线图清单逐项抄录与范围

`docs/ZD-SV-ROADMAP.md:104` 的“热路径优化后、契约固化前”整段要求处理以下条目（下方 §2 逐项编号对应）：

1. fd 型元数据 syscall：`fstatfs`、`fchmod`、`fchown`、`ftruncate`、`fsetxattr`、`fremovexattr`；
2. `BENEATH`/`IN_ROOT` 在 bind 基址上的行为；
3. `/proc/self/maps` 与 guest `/proc/self/fd/<n>` 视图（评估合成 procfs/pid namespace，或明确列为边界）；
4. `pidfd_getfd` 边界；
5. exec 语义尾巴：`AT_RANDOM`、execute 位检查、`set_robust_list`；
6. bind 挂载点下 socket peer 回写单独验证；
7. T19 `postinst`/联网安装 App 域验证（需带 INTERNET 权限测试包或可联网真机）；
8. rootfs 包重建/签发；
9. `io_uring_enter` 临时 sigset（当前 `io_uring_setup` 固定 `ENOSYS`，复查是否仍不可达）；
10. `accept` 地址写回失败保留 fd 的契约确认；
11. `CLOEXEC` 裸 `EBADF` helper；
12. 段内按需单列的非挡路项：`/sys` 白名单仅 3 个 CPU 文件。

对应残余背景见 `docs/ZD-SV-PROTOTYPE.md:50`、`:296`、`:299`、`:331`、`:338`、`:356`、`:380`、`:388`；其中 `:299` 与 `:380` 是同一批残余的详细登记。段外既有限制（本轮不得宣称已通过、也不应因本清单而放宽）仍保留：`x86_64` 仅编译检查（`docs/ZD-SV-PROTOTYPE.md:299`）、现代工具链完整 Android 矩阵未跑、16KB 运行时未验、P1-C App 域阻塞清位路径不可达/未验证（`smoke-review5.c:512-600`，`docs/ZD-SV-PROTOTYPE.md:331`）、旧后端基准使用 tracer 参数而非完整生产 launcher、非安全沙箱、不能宣称替换 proot；`/dev/shm` 01777 + bind 是探针/launcher 前置条件而非 `zd_sv` 自动保证（`MainActivity.java:58-67`、`docs/ZD-SV-PROTOTYPE.md:338`）。

## 2. 逐项审计

### 2.1 fd 型元数据 syscall：`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr`

- **现状事实**：
  - 六个 syscall 均不在 trap 列表（`tools/zd-sv/zd_sv.c:6186-6212`，aarch64 共 70 项；`docs/ZD-SV-PROTOTYPE.md:18`），`zd_sv.c` 中也没有对应 handler 分支；当前直接透传到宿主内核，不受 `/proc`、`/sys` 只读策略或内部 fd 保护检查约束。
  - 路径型对应物已 trap 并按解析路径做保护检查：`statfs` 在 `zd_sv.c:4595` 起；`truncate`/xattr 在 `zd_sv.c:4791-4852`，`fchmodat`/`fchmodat2`/`fchownat` 在 `zd_sv.c:5329-5470`；受保护路径在 `policy_check_resolved` 中标记 `ro`（`zd_sv.c:1010-1065`），但 fd 型入口绕过了这一层。
  - 内部 fd（rootfs/binds）在 `ensure_rootfd`/`ensure_bindfd` 以 `O_PATH|O_DIRECTORY` 打开并由 `zclaim_internal_fd_raw` 登记（`zd_sv.c:775-790`）；`is_internal_fd` 只按 fd 编号识别（`zd_sv.c:752`）。`O_PATH` fd 上多数修改类 syscall 会被内核以 `EBADF` 拒绝，但 `fstatfs` 等只读查询及未来若出现可写内部 fd 不受本层保护；`pidfd_getfd`（§2.4）若可复制内部 fd 为低号 fd，会绕过按编号识别。
  - 现有测试仅在 `smoke-exec.sh:409-416` 用 `os.ftruncate(memfd, ...)` 覆盖 memfd 的 `ftruncate`（这是应继续放行的正常用例）；没有覆盖六个 syscall 在 guest 普通 fd、受保护 `/proc`/`/sys` fd、内部 fd（900+）上的分支。
- **契约影响**：**契约前必须补代码（小改，第一批）**。普通 guest 文件 fd 的操作当前可通过内核工作，但“路径策略/内部 fd 边界在 fd 入口失效”属于契约一致性缺口，应在契约固化前收敛，且不得破坏 memfd/pipe/socket 等合法 fd 语义。
- **建议收口方式**：
  - 在 `zd_sv.c` trap 列表加入六个 `__NR_*`（带 `#ifndef` 数值兜底，arm64/x86_64 编译都要过）；新增公共 fd 元数据入口：
    1. `fd < 0` 或 `is_internal_fd(fd)` 返回 `-EBADF`；
    2. 用 `fd_to_guest_path(fd, gp, ...)`（`zd_sv.c:1504`）判定 guest 路径是否命中受保护 `/proc`、`/sys`（`policy_guest_path_protected`，`zd_sv.c:1056`）：`fstatfs` 是只读查询，允许透传（与路径 `statfs` 一致）；其余五个变更类命中受保护路径返回 `-EACCES`；
    3. 其余 fd（rootfs/bind 普通 fd、memfd、pipe、socket 等）透传 gate6，由内核返回正常结果/错误；`ftruncate(memfd)` 必须继续成功。
  - 代价/风险：只增加 6 个 trap 和约几十行分发，热路径 `open/stat/readlink` 不受影响；需要重新构建 arm64 库并跑完整探针 + hotpath 回归，不能沿用 v2 的 93,184 B/hash 宣称新结论。
  - 需补测试（建议 `smoke-paths.sh` 或新 C 回归，标记如 `ZD_SV_FD_META_OK`）：guest `/tmp` 文件 fd 的 `fchmod` 模式变化、`fchown`（同 uid/gid 或受支持范围）、`ftruncate` 缩放、`fstatfs` 与路径 `statfs` 一致、xattr 可用时 `fsetxattr`/`fremovexattr`（不支持则显式跳过并记录 `ENOTSUP`）；内部 fd 900 调六者返回 `EBADF`；`/proc/self/status` 只读 fd 调变更类返回 `EACCES`；memfd `ftruncate` 仍成功。
- **依赖/条件**：无新环境；需 NDK r27 重建、真机完整探针（当前固定探针与 hotpath 强制回归）复跑。

### 2.2 `BENEATH`/`IN_ROOT` 在 bind 基址上的行为

- **现状事实**：
  - `resolve_rooted_ex` 明确 fail-closed：`!in_root && path[0]=='/'` 直接 `-EXDEV`（`zd_sv.c:1686`）；dirfd 基线落在任意 bind（含 `/proc`、`/dev/shm`、`/dev`）下返回 `-EACCES`（`zd_sv.c:1690`）；从 `/` 逐组件进入 bind 根返回 `-EXDEV`（`zd_sv.c:1762-1769`）。
  - 支持范围仅为 rootfs 树内；`RESOLVE_CACHED` 恒返回 `-EAGAIN`、未知 flag 或 `IN_ROOT|BENEATH` 同时设置返回 `-EINVAL`（`docs/ZD-SV-PROTOTYPE.md:50`）。快路径 `zd_fast_open_simple`/`zd_fast_stat_simple`/`zd_fast_readlink_simple` 遇保护 bind 或普通 bind 根会回退（`zd_sv.c:3895-4050`），不会绕过 fail-closed。
  - 测试：`smoke-paths.sh:632-644` 覆盖 `/proc/self` 作为 dirfd + `IN_ROOT|NO_XDEV` 返回 `EACCES`（`openat2_in_root_no_xdev_bind_denied`）；`smoke-pathfuzz.sh:597-606` 覆盖 escape 守卫；但没有显式用例验证“从 `/` 进入 bind 根返回 `EXDEV`”，也没有 `/dev/shm` bind 基址的显式用例。
- **契约影响**：**可以明确写进边界（维持 fail-closed），只差补测试证据（第一批测试项）**。对可信 rootfs 原型无需在契约固化前实现 bind 基址上的完整 `BENEATH`/`IN_ROOT` 语义；显式拒绝比“看似支持但跨 bind 语义不一致”更安全。
- **建议收口方式**：
  - 不改 `zd_sv.c`；在 `smoke-paths.sh` 增加：
    - `openat2(AT_FDCWD, "/dev/null", O_RDONLY, RESOLVE_BENEATH)` 与 `IN_ROOT` 均断言 `EXDEV`（`/dev` 是 bind 根，命中 `zd_sv.c:1768`）；
    - dirfd 打开 `/dev/shm`（普通 bind 基址）后 `openat2(dirfd, "x", ..., BENEATH/IN_ROOT)` 断言 `EACCES`（命中 `zd_sv.c:1690`）；
    - 补一个 `NO_XDEV` 从 `/` 进入 bind 根的 `EXDEV` 用例，与既有 `/proc` 用例成对。
  - 文档在契约文本中写明：`openat2` 的 `BENEATH`/`IN_ROOT` 仅保证 rootfs 树内；bind 基址/跨入 bind 根 fail-closed；`RESOLVE_CACHED` 恒 `-EAGAIN`；不宣称为内核完整 `openat2` 语义。
- **依赖/条件**：无；仅测试与文档同步。

### 2.3 `/proc/self/maps` 与 guest `/proc/self/fd/<n>` 视图（合成 procfs/pid namespace 评估）

- **现状事实**：
  - `/proc`/`/sys` 为受保护 bind，只读策略在 `policy_check_resolved` 标记 `ro`（`zd_sv.c:1010-1065`）；`/proc` 白名单 `proc_suffix_allowed`/`proc_self_subpath_allowed` 只放行 `self`/`thread-self`、`status`、`maps`、`comm`、`task`、`root`、`fd`、`fd/<digits>`、`cpuinfo`/`meminfo`/`stat`/`loadavg`（`zd_sv.c:911-991`）；`cmdline`/`environ`/`cwd`/`auxv`/`fdinfo` 拒绝；内部 fd 目录项在 `proc_suffix_allowed` 隐藏（`zd_sv.c:942-961`）并在 `getdents64` 过滤（`docs/ZD-SV-PROTOTYPE.md:293`）。
  - `/proc/self/maps` 仅作为宿主 procfs 文件被放行；打开后读到的是宿主进程 maps（包含宿主库/宿主 rootfs 路径等混合映射），没有合成 procfs，也没有 pid namespace。测试 `smoke-policy.sh:51-55` 只断言 `maps` 可读，没有断言内容经过虚拟化。
  - guest `/proc/self/fd/<n>`：`smoke-policy.sh:80-86` 只读 `readlink` 并断言字符串以 `/` 开头；`smoke-paths.sh:739-745` 断言内部 fd 900 的 `readlink` 被拒/为空。实际 `readlinkat` handler 直接把宿主 procfs 的 `readlinkat` 返回给 guest（`zd_sv.c:5866-5871`），因此 guest 打开 rootfs 文件得到的 fd 链接会暴露宿主路径（如 `/data/user/0/.../rootfs/...`），未做 guest 路径回译。
  - 进一步静态路径：对 `follow_final=1` 的打开（如 `open("/proc/self/fd/N")`），解析器读到 `/proc/self/fd/N` 的 magic symlink 后把它当普通 symlink 展开（`zd_sv.c:1208-1246`）；宿主绝对目标不匹配 guest bind（`:1218-1239`），会被当作 rootfs 内相对路径处理，rootfs/bind 文件 fd 很可能返回 `ENOENT`。现有测试没有 reopen guest `/proc/self/fd/<n>` 的用例。
  - 合成 procs/pid namespace 未实现；App 域无 mount/procfs 特权，kernel pid namespace 也不可用，只能在进程内做路径拦截/虚拟文件层。
- **契约影响**：拆成两类：
  - guest `/proc/self/fd/<n>` 的 readlink/reopen 行为：**契约前必须补代码（小范围，建议第二批，因触及路径解析/绑定回归）**。这是 guest 可观察的基础语义（如 shell/fd 重定向/工具读取自身 fd 链接），当前会泄漏宿主路径且 reopen 静态看有失败风险。
  - `/proc/self/maps` 及 `/proc/self/status`/`comm`/`task`/`root` 共享宿主 procfs、无合成 procfs/pid namespace：**可以明确写进边界（第三批/架构评估，不挡契约前收口）**。原型定位是可信 rootfs 替代旧后端，不是隔离沙箱；完整 procfs/pid namespace 合成成本/风险远高于本轮收口收益，建议列为后续架构评估项，不在本轮实现。
- **建议收口方式**：
  - guest `/proc/self/fd/<n>` 最小改法：
    1. 在 `readlinkat` handler（`zd_sv.c:5866-5871`）识别解析结果属于 `/proc/<self-pid>/fd/<digits>` 的最终链接：若 `fd_to_guest_path(fd, ...)` 成功，输出 guest 路径（保留 ` (deleted)` 语义）；否则回退宿主 `readlinkat` 结果（socket/pipe/memfd 等非路径对象仍为 `socket:[...]` 等形式，但不得出现宿主 rootfs 前缀）。
    2. 在 `resolve_abs_ex` 处理 `/proc` 内 magic symlink 时（`zd_sv.c:1208-1246`），若 `cur_bind->kind == ZD_BIND_PROC` 且 symlink 目标可经 `host_path_to_guest` 映射为 guest 路径，则把 `linkbuf` 替换为 guest 路径后继续解析，使 `open("/proc/self/fd/N")` 走 guest 路径/guest fd 语义；不可映射则保持 fail-closed/原行为并在测试中记录。
    3. 不改 `/proc/self/maps` 内容，不引入合成 procfs/pid namespace；在 `docs/ZD-SV-PROTOTYPE.md` 与契约文档明确写边界：maps/status/comm/task/root 仍为宿主 procfs 只读视图，内部 fd 已隐藏、受保护路径写操作拒绝，不宣称 procfs 隔离。
  - 代价/风险：改路径解析与 readlink 两条核心路径，需完整探针 + hotpath 强制回归 + 新增用例；只翻译可映射的宿主路径，其他 fd 保持原样，避免破坏 socket/pipe/memfd 文本。
  - 需补测试（`smoke-policy.sh`/`smoke-paths.sh`，标记如 `ZD_SV_PROC_FD_VIEW_OK`）：guest 打开 `/etc/debian_version` 后 `readlink("/proc/self/fd/N") == "/etc/debian_version"`；`open("/proc/self/fd/N")` 能读到同样内容（若实现选择不支持 reopen，则必须给出明确 `errno` 契约测试并记录为边界，不能静默 `ENOENT`）；socketpair fd 的 readlink 不包含宿主 rootfs 路径；内部 fd 900 仍拒绝；`/proc/self/maps` 仅验证可读/只读边界，不伪造内容断言。
  - 合成 procfs/pid namespace 评估结论：不建议在契约固化前做；若未来要求完整 maps/路径视图，应作为 vPTY 前/后独立架构项，明确选型（只读虚拟文件拦截 vs 受限合成层），并接受无法在 App 域获得真实 mount/pid namespace 的现实。
- **依赖/条件**：readlink/reopen 小改无新环境；合成 procfs/pid namespace 需用户拍板是否投入（见 §5）。

### 2.4 `pidfd_getfd` 边界

- **现状事实**：
  - `__NR_pidfd_getfd` 不在 trap 列表（`zd_sv.c:6186-6212`），`zd_sv.c` 无对应定义/分支；`pidfd_open`/`pidfd_getfd` 均透传内核。
  - 内部 fd 仅按编号登记/识别（`zd_sv.c:752`、`:775-790`），若内核/Android 域允许 `pidfd_open(getpid())` + `pidfd_getfd`，guest 可把内部 fd 复制为低号 fd，绕过只检查编号的 `is_internal_fd`（例如后续 fd 元数据/close/dup 路径）。没有测试覆盖；`docs/ZD-SV-PROTOTYPE.md:299`、`:380` 已登记“`pidfd_getfd` 等未 trap syscall 复制内部 fd 的边界”。
  - 当前 App 域外层 seccomp 是否放行 `pidfd_getfd` 未在真机逐项验证；静态契约不应依赖外层行为。
- **契约影响**：**契约前必须补代码（小改，第一批）**。无需在原型里实现真实的跨进程 fd 复制语义；应显式 fail-closed，消除“内部 fd 可按低号复制”的缺口。
- **建议收口方式**：
  - 在 `zd_sv.c` 增加 `#ifndef __NR_pidfd_getfd #define __NR_pidfd_getfd 438`，加入 trap 列表；handler 与 `open_tree`/`io_uring_setup` 同姿态返回 `-ENOSYS`（`zd_sv.c:4869` 附近统一分支），让调用方自然回退；`pidfd_open` 不必 trap（无 fd 复制副作用）。
  - 代价/风险：无普通 rootfs 工具依赖 `pidfd_getfd`；若未来需要真实复制 guest fd，再在 Rust/生产层做 fd 来源追踪，不在本轮扩展。
  - 需补测试（`smoke-pathfuzz.sh` 或 `smoke-exec.sh`）：直接 `syscall(__NR_pidfd_getfd, ...)` 返回 `ENOSYS`（若 `pidfd_open` 被外层拦截，测试也应接受并打印明确标记，但 `zd_sv` trap 应保证不落内核）；标记如 `ZD_SV_PIDFD_GETFD_DENIED`。
- **依赖/条件**：无；需重建与完整探针复跑。

### 2.5 exec 语义尾巴：`AT_RANDOM`、execute 位检查、`set_robust_list`

#### 2.5.1 `AT_RANDOM`

- **现状事实**：`g_random[16]` 仅在 zd_sv 初始化时从宿主 `getauxval(AT_RANDOM)` 复制一次（`zd_sv.c:483`、`:6302-6304`）；每次 exec 构造栈时都是同一块 `g_random`（`zd_sv.c:3266`），没有刷新；`smoke-exec.sh` 及 review 回归均未检查 `AT_RANDOM` 唯一性。
- **契约影响**：**契约前必须补代码（小改，建议第二批，exec 核心路径）**。可信 rootfs 下不影响启动，但每次 exec 复用同一 16B 随机数不符合 exec ABI，也会让 glibc/stack canary 等在同一进程多次 exec 间复用熵。
- **建议收口方式**：在 `do_execve_fd` 压栈前（`zd_sv.c:2939` 起、`:3266` 前）刷新 16B：优先用 `gate6(__NR_getrandom, g_random, 16, 0, ...)`（定义缺失则补数值，不新增依赖）；失败时退回 `open("/dev/urandom")` 读取或至少混合 `clock_gettime`/pid/计数器（记录降级路径），保持 16B 布局不变。测试：`smoke-exec.sh` 增加连续两次 exec 子进程输出 `getauxval(AT_RANDOM)` 16B hex 比较，断言两次不同；标记如 `EXEC_AT_RANDOM_FRESH_OK`。
- **依赖/条件**：无新环境；完整探针 + hotpath 回归。

#### 2.5.2 execute 位检查

- **现状事实**：`open_guest_file_follow` 仅以 `O_RDONLY|O_CLOEXEC` 打开目标（`zd_sv.c:2006-2024`），未检查 `X_OK`/文件模式；`do_execve_fd` 直接 `parse_elf_fd` 解析并加载 ELF，或对非 ELF 读 shebang 回退（`zd_sv.c:2939-2975`），整个 exec 路径无 execute 位检查。因此一个 0644 的可读 ELF 仍可被 `execve`（模式 000 时打开阶段可能被宿主 `EACCES` 拦住，但 0644 会通过打开）；非 ELF 不可执行文件则返回 `ENOEXEC`（`docs/ZD-SV-PROTOTYPE.md:50` 已记此限制，但未列 execute 位测试）。
- **契约影响**：**契约前必须补代码（小改，建议第二批，exec 核心路径）**。这是 guest 可观察的权限语义，可信 rootfs 下也可能被安装脚本/工具依赖。
- **建议收口方式**：在 `do_execve_fd` 入口（解析 ELF/shebang 之前）检查目标 fd 的真实执行权限：用 `fd_proc_path` 得到 `/proc/self/fd/N` 宿主路径，调用 `gate6(__NR_faccessat2, AT_FDCWD, proc_path, X_OK, AT_EACCESS, 0, 0)`（`__NR_faccessat2` 已有 trap 口径；若当前内核不支持则回退 `fstat` + `S_IXUSR/G/O` 检查并记录）；`execveat(AT_EMPTY_PATH)` 同样走该入口，确保覆盖。失败返回 `-EACCES`，不加载/不执行；保留 shebang 脚本同样需要目标文件 x 位。测试：`smoke-exec.sh` 复制 `/bin/echo` 到 `/tmp/...` 并 `chmod 0644`，`execve` 返回 `EACCES`（同时测试 shebang 脚本 0644 返回 `EACCES`、0755 正常）；标记如 `EXEC_MODE_CHECK_OK`。
- **依赖/条件**：无；需确认 NDK 头文件 `faccessat2` 常量存在（已有 trap 列表使用 `__NR_faccessat2`，`zd_sv.c:6188`）。

#### 2.5.3 `set_robust_list`

- **现状事实**：`__NR_set_robust_list` 不在 zd_sv trap 列表（`zd_sv.c:6186-6212`）；仅当外层 Android seccomp trap 到达 handler 时，`zd_sv.c:5951-5956` 无条件返回 0，不校验 `len`、不安装 robust list；非 App 域则由宿主内核真实执行，行为随环境不一致。没有测试；`docs/ZD-SV-PROTOTYPE.md:299` 登记“返回 0”。
- **契约影响**：**契约前必须补代码（最小参数校验）+ 明确边界（第一批/第二批之间的低风险项，建议随第一批 trap 加固）**。原型无法获得被外层 seccomp 拦截的真实 robust list 安装；可信 rootfs 下可接受不实现持有者死亡清理，但不应向 guest 宣称非法参数成功。
- **建议收口方式**：将 `__NR_set_robust_list` 加入 trap 列表（`#ifndef` 数值兜底），使 App/非 App 行为确定；在 handler 中按 Linux ABI 校验 `len == sizeof(struct robust_list_head)`（64 位为 3 个指针 = 24B，可定义本地等价结构或使用系统头），不相等返回 `-EINVAL`；合法长度继续返回 0 但不安装真实 robust list。契约文档明确：`set_robust_list` 为校验后 no-op，不提供 robust futex 持有者死亡清理语义。测试（`smoke-exec.sh` 或 `smoke-review5` 邻近）：错误 `len` 返回 `EINVAL`，正确 `len` 返回 0；标记如 `SET_ROBUST_LIST_ABI_OK`；不测试“线程死亡自动解锁”以免把未实现能力写成通过。
- **依赖/条件**：无；需重建/完整探针。唯一需用户确认的是是否接受“no-op + 边界”而非实现真 robust list（后者通常不可在 App 域绕过外层 seccomp）。

### 2.6 bind 挂载点下 socket peer 回写单独验证

- **现状事实**：
  - 地址翻译：`translate_unix_sockaddr`（`zd_sv.c:3538` 起）与 `unix_rewrite_local`/`host_path_to_guest` 处理 rootfs 与普通 bind 的双向映射；`unix_copy_addr_to_guest`（`zd_sv.c:3694-3708`）对发送/接受方的地址与长度做安全写回；`accept`/`recvfrom`/`recvmsg`/`recvmmsg` 等已 trap 并接入翻译（`docs/ZD-SV-PROTOTYPE.md:50`、`:297`）。
  - 测试：`smoke-paths.sh:115-190` 的 `unix_peer_rewrite` 使用 rootfs 内 `/tmp` 路径（调用处 `:683` 附近）；`smoke-review6.c:547-584` 的 `p2e_bind_roundtrip` 只验证 `/dev/shm` bind 上 `bind`+`getsockname` 回环，未验证 bind 挂载点上 `accept`/`recvfrom`/`recvmsg` 的 peer 地址回写；探针已提供 `/dev/shm` 01777 bind（`MainActivity.java:58-67,78,250`）。
- **契约影响**：**只差补测试证据（第一批测试项）**。代码路径按静态看应覆盖 bind 前缀，但契约要求“单独验证”，不能以 rootfs 用例外推。
- **建议收口方式**：无需预期改代码；扩展 `smoke-review6.c` 的 P2-E（或新增独立 case，标记 `ZD_SV_BIND_PEER_OK`）：在 `/dev/shm` 下分别绑定短名 server/client（注意 guest `sun_path` 上限公式与 host 前缀，路径取短），完成 `connect`/`accept`/`sendto`/`recvfrom`/`sendmsg`/`recvmsg`（至少 `accept` + `recvfrom` + `recvmsg`），断言所有 peer `sun_path` 均为 `/dev/shm/...` guest 路径、不含宿主 rootfs/run 前缀；同时保留 `getsockname` 结果对照。若失败，再修 `unix_rewrite_local`/`host_path_to_guest` 对嵌套 bind（`/dev` 与 `/dev/shm`）的最长前缀处理。
- **依赖/条件**：无；仅测试；`MainActivity` 已具备 `/dev/shm` 前置，不需要新权限。

### 2.7 T19 `postinst`/联网安装 App 域验证

- **现状事实**：
  - `smoke-install.sh:5-19` 构造的测试 `.deb` 只有 `data.tar.zst` 与基本 control，没有 `preinst`/`postinst`/`prerm`/`postrm`；`:24-42` 用 `dpkg --force-not-root --instdir=/tmp/zd_install_test -i` 离线安装并核对文件/权限，未覆盖维护者脚本执行。
  - 探针 `AndroidManifest.xml:1-11` 无任何 `uses-permission`（因此无 `INTERNET`）；生产 App manifest 已有 `INTERNET`（`app/src/main/AndroidManifest.xml:13`），但探针是独立测试包。`MainActivity.java:250` 仅传入 `ZD_SV_BINDS`/rootfs 等环境，没有联网安装测试；`run-probe.sh:87-122` 只部署既有 smoke/回归二进制，未包含联网安装。
  - `docs/ZD-SV-PROTOTYPE.md:299`、`:338`、`:356` 登记 `postinst`/联网安装未验；T19 历史台账见 `docs/FEATURE-LEDGER.md:68-70`、`:258`。
- **契约影响**：拆成两项：
  - `postinst`（离线维护者脚本）：**只差补测试证据（第一批测试项）**，不需要新环境；
  - 联网安装（apt/npm/uv 等需网络）：**等环境条件（条件批次）**，需要带 `INTERNET` 权限的测试包或可联网真机/生产 App 调试包。
- **建议收口方式**：
  - `postinst`：在 `smoke-install.sh` 增加第二个最小 `.deb`（带 `DEBIAN/postinst`，脚本只用 `/bin/sh` + 固定标记，如写 `/tmp/zd_postinst_marker` 或 `$DPKG_ROOT/tmp/...`，避免依赖 systemd/网络），安装后断言 `dpkg` 退出 0 且 marker 出现；若当前 `--force-not-root --instdir` 环境确认不执行维护者脚本，则不要把空跑记为通过，改为在条件项用真实 rootfs 安装链验证并保持边界。
  - 联网安装：列为条件工作包；前置条件为新增/使用带 `INTERNET` 权限的测试 APK（不改冻结探针，可单独测试包）或使用已有生产 App 调试构建，在线真机，且使用可回滚的 rootfs 副本；测试 apt-get/npm/uv 至少各一个最小安装；未执行时契约文档明确“App 域联网安装未验证”，不得引用离线 dpkg 通过代替。
- **依赖/条件**：`postinst` 仅依赖现有 App 域探针重建；联网安装依赖权限、网络、可回滚 rootfs；是否允许测试包加 `INTERNET` 需用户拍板（§5）。

### 2.8 rootfs 包重建/签发

- **现状事实**：
  - 重建/清单/索引脚本齐全：`rootfs/build-rootfs.sh:543-607` 生成 `rootfs-manifest.txt`、差分补丁（有基线时）和 `rootfs-index.json`；CI `.github/workflows/rootfs.yml:4` 要求仓库 Secret `ROOTFS_INDEX_SIGNING_KEY_PEM`，`:102-111` 调 `tools/sign-rootfs-index.py` 签名并验证 `.sig`，`:113-135` 发布 GitHub Release。
  - T21 预装工具链改动已写入 `rootfs/build-rootfs.sh:140-150`（T19 App/探针侧修复见 `docs/FEATURE-LEDGER.md:68`、`docs/ZD-SV-PROTOTYPE.md:338`），但现有最新发布环境包 `rootfs-13.8-2026.12.19` 早于这些改动（`docs/FEATURE-LEDGER.md:258`）；`zd_sv` 现有探针/验证使用的是已解包/现有 rootfs，不是本轮重建签发产物。没有 zd_sv 侧代码改动需求。
- **契约影响**：**等环境条件（发布链）**。不阻塞 `zd_sv` 代码契约收口，但必须明确：现有 zd_sv 验证不能声称验证了“重建/重签发后的 T19/T21 rootfs 包”。
- **建议收口方式**：不修改 `zd_sv` 代码；待用户授权发布链操作后，由有 Secret 的维护者触发 `rootfs.yml`（或等价本地签名链），核对新 release tag、index/sig、manifest 与包哈希；在独立测试包/探针中解包新 rootfs 跑完整探针 + T19 离线/联网项；任何 `RootfsIndex.kt` 固定 tag 变更属于发布动作，不夹带进契约收口 docs-only/代码提交。若未执行，文档记录边界：本轮未验证重建/签发 rootfs 包，T19/T21 新包未进入当前 zd_sv 证据。
- **依赖/条件**：rootfs 构建环境/网络、GitHub Actions 权限、`ROOTFS_INDEX_SIGNING_KEY_PEM` Secret、Release 操作权限；以及是否现在发布由用户拍板。

### 2.9 `io_uring_enter` 临时 sigset

- **现状事实**：
  - trap 列表只包含 `__NR_io_uring_setup`（`zd_sv.c:6205`），handler 在 `zd_sv.c:4869` 与 `open_tree` 一起固定返回 `-ENOSYS`；`smoke-pathfuzz.sh:597-606` 已断言 `io_uring_setup`/`open_tree` 返回 `ENOSYS`。
  - `io_uring_enter` 不在 trap 列表（`zd_sv.c:6186-6212` 无该符号），没有 handler；静态上 guest 无法通过 `io_uring_setup` 创建 ring fd；正常 launcher 也不向 guest 传入 ring fd，Android 外层 seccomp 还可能额外拦截。因此正常原型启动契约下“当前不可达”。
  - 但这不是 fail-closed：如果未来有继承/`SCM_RIGHTS` 传入的有效 ring fd，或 shell/guest 代码直接对猜测 fd 调 `io_uring_enter`，会绕过 trap 并可能把 `sig`/`sigsz` 临时 sigset 送入内核，重现与 P1-C 同类的 SIGSYS 临时掩码风险；当前没有 `io_uring_enter` 拒绝测试。
- **契约影响**：**契约前必须补代码（小改 fail-closed，第一批）**。即使当前不可达，也应把入口显式关闭，避免把安全性建立在“没有合法 fd 可继承”的隐含条件上。
- **建议收口方式**：在 `zd_sv.c` 定义 `__NR_io_uring_enter` 兜底（aarch64 426）并加入 trap 列表；handler 与 `io_uring_setup` 同分支返回 `-ENOSYS`（无需解析 sigset，因为直接拒绝）；测试在 `smoke-pathfuzz.sh:597-606` 增加直接 syscall `io_uring_enter` 返回 `ENOSYS`（同时保留 setup 断言）；标记如 `BLOCK_IO_URING_ENTER_OK`。
- **依赖/条件**：无；需重建/完整探针复跑。

### 2.10 `accept` 地址写回失败保留 fd 的契约确认

- **现状事实**：
  - `zd_sv.c:4562-4592`：进入 accept 前先用安全读取出 `addrlen`（坏 `addrlen` 指针立即 `-EFAULT`，`zd_sv.c:4565-4569`，此时尚未 accept，连接保持 pending）；accept4 成功后若 `has_addr`，调用 `unix_copy_addr_to_guest` 写回，忽略其返回值 `(void)ur`，接受 fd 保留返回（`:4582-4590`）；注释明确这是有意契约：accept 已成功，写回失败不关闭已建立连接。
  - 测试已覆盖：`smoke-review6.c:447-541`（P2-D：坏 addr/addrlen、只读 addrlen、连接仍可用）和 `smoke-review5.c:757-875`（addrlen 截断、只读写回后 accepted fd 仍可用），`docs/ZD-SV-PROTOTYPE.md:380` 记录该行为。
  - 该行为与 Linux 原生 `accept` 在地址写回失败时的错误/清理路径不同（原生会丢弃新连接），属于原型有意保留的语义差异。
- **契约影响**：**可以明确写进边界（契约确认项，无需改代码）**。在契约文本中固定：pre-accept 坏 addrlen 指针 `EFAULT` 且连接可重试；post-accept 写回失败仍返回 accepted fd（调用方收到 fd，可能拿不到 peer 地址）；不伪装成原生 `EFAULT` 行为。若未来要求原生语义，需另行设计关闭/回滚 accepted fd，不在本轮。
- **建议收口方式**：不改代码；在契约文档/测试注释中补一句正式契约描述，并在 `smoke-review6.c` 现有用例旁保留标记；如需加强，补一个 `accept4(SOCK_CLOEXEC)` + 写回失败组合测试（可放第一批测试项，但不阻塞）。
- **依赖/条件**：无。

### 2.11 `CLOEXEC` 裸 `EBADF` helper

- **现状事实**：
  - 实现：`zd_close_cloexec_fds` 两遍扫描 `/proc/self/fd`，收集并关闭所有带 `FD_CLOEXEC` 的非内部 fd（`zd_sv.c:2817-2882`），覆盖 0/1/2 与 >2048；`smoke-review4.c:1273-1360` 的 `fn_cloexec_low_high_fds` 有回归，`:1778` 注册 `run_case`。
  - 限制：`helper_cloexec_check` 对 fd 0/1/2 只能接受“fd 指向 `/dev/null`”作为等价判定（`smoke-review4.c:1275-1293`），因为 bionic 启动会先重开 `/dev/null`；真正裸 `EBADF` 需要不经过 libc 的裸 ELF helper，目前未写（`docs/ZD-SV-PROTOTYPE.md:356`）。
- **契约影响**：**只差补测试证据（第一批测试项）**。实现按静态看已正确处理 0/1/2 与高号 fd，但缺少无 libc 干扰的直接证据。
- **建议收口方式**：不预期改 `zd_sv.c`；新增 `tools/zd-sv/smoke-cloexec-raw.c`（`-nostdlib -static -fno-stack-protector -Wl,-e,_start`，仅用原始 syscall，支持 arm64 与 x86_64 编译；入口解析原始栈或由父进程用约定 fd 号，直接对 0/1/2/2300 调 `fcntl(F_GETFD)`，全部 `EBADF` 则 `exit_group(0)`，否则非 0）。在 `probe/build-probe.sh:130-165` 编译并 `run-probe.sh` 推送；`smoke-review4.c` 或 `smoke-exec.sh` 先设置这些 fd 的 `FD_CLOEXEC` 再 `execve` 裸 helper，断言退出 0（标记如 `ZD_SV_CLOEXEC_RAW_OK`）。保留现有 bionic 等价测试。
- **依赖/条件**：需改测试构建/推送脚本（`build-probe.sh`、`run-probe.sh`，以及若由 MainActivity 启动则 `MainActivity.java`），无需新设备环境或权限。

### 2.12 `/sys` 白名单（非挡路项）

- **现状事实**：`sys_suffix_allowed` 只放行 `/devices/system/cpu/online`、`/devices/system/cpu/present`、`/devices/system/cpu/possible` 三个文件（`zd_sv.c:993-1005`）；`smoke-policy.sh:170-192` 已断言 `/sys/devices/system/cpu/online` 可读、`/sys/devices/system/cpu/cpu0` 拒绝。其余 `/sys` 在 `policy_check_resolved` 隐藏/只读收敛（`zd_sv.c:1010-1065`）。
- **契约影响**：**可以明确写进边界（非挡路项）**。对可信 rootfs 原型，3 个 CPU 文件足够用于 `nproc`/基础运行时探测；不因其它工具需求在本轮盲目扩大白名单。
- **建议收口方式**：不改代码；契约文档列出这三个允许文件与其余 `/sys` 拒绝规则；如未来具体工具缺文件，再按“新增单文件白名单 + 正反测试”逐项加，不开放整个 `/sys`。
- **依赖/条件**：无。

## 3. 收口分类汇总

| 条目 | 分类 | 建议批次 | 是否改 `zd_sv.c` |
|---|---|---|---|
| 2.1 fd 元数据六 syscall | 契约前必须补代码（小改） | 第一批 | 是 |
| 2.2 `BENEATH`/`IN_ROOT` bind 基址 | 可明确写进边界 + 补测试 | 第一批（测试-only） | 否（维持 fail-closed） |
| 2.3 `/proc/self/fd/<n>` readlink/reopen | 契约前必须补代码（小范围） | 第二批 | 是 |
| 2.3 `/proc/self/maps` 与合成 procfs/pid ns | 可明确写进边界 / 架构评估 | 第三批/架构评估 | 否（本轮不做） |
| 2.4 `pidfd_getfd` | 契约前必须补代码（小改） | 第一批 | 是 |
| 2.5.1 `AT_RANDOM` | 契约前必须补代码（小改） | 第二批 | 是 |
| 2.5.2 execute 位 | 契约前必须补代码（小改） | 第二批 | 是 |
| 2.5.3 `set_robust_list` | 契约前必须补代码（最小校验）+ 边界 | 第一批 | 是 |
| 2.6 bind 下 socket peer | 只差补测试证据 | 第一批（测试-only） | 否（失败再修） |
| 2.7 `postinst` | 只差补测试证据 | 第一批（测试-only） | 否 |
| 2.7 联网安装 | 等环境条件 | 条件项 | 否 |
| 2.8 rootfs 重建/签发 | 等环境条件（发布链） | 条件项 | 否 |
| 2.9 `io_uring_enter` 临时 sigset | 契约前必须补代码（小改 fail-closed） | 第一批 | 是 |
| 2.10 accept 写回失败保留 fd | 可明确写进边界（契约确认） | 第一批（文档/确认） | 否 |
| 2.11 CLOEXEC 裸 `EBADF` helper | 只差补测试证据 | 第一批（测试-only） | 否 |
| 2.12 `/sys` 白名单 | 可明确写进边界（非挡路） | 记录边界 | 否 |

## 4. 可直接派工的分批清单

> 约定：以下为后续实现阶段工作包；本轮只审计，不改这些文件。任何改 `tools/zd-sv/zd_sv.c` 的工作包提交后都必须用 NDK r27 重建 arm64 `libzd_sv.so`（并做 x86_64 编译检查），记录新字节数/SHA-256，重新跑完整 App 域探针（含 hotpath 强制回归与全部 `ZD_SV_*_REGRESS_OK` 标记）；不因这些语义收口而重跑四臂性能，除非另行声明。

### 第一批（先做：范围小、收益明确、无需新环境）

**WP-1 系统调用边界收紧（代码）**
- 预计改动文件：`tools/zd-sv/zd_sv.c`（trap 列表 `:6186-6212`、handler 分发；新增 fd 元数据入口与 helper；`:4869` 统一 `open_tree/io_uring_setup/io_uring_enter` 分支；`:5951-5956` robust list 校验；`:1208` 之外的 trap 数值宏）。
- 内容：§2.1 六个 fd 元数据 trap + 内部 fd/受保护路径处理；§2.4 `pidfd_getfd` → `ENOSYS`；§2.9 `io_uring_enter` → `ENOSYS`；§2.5.3 `set_robust_list` 加入 trap 并做 `len` 校验（合法长度仍 no-op 且契约写明）。
- 核心测试：`smoke-paths.sh`（fd 元数据 guest/内部/受保护/memfd，`ZD_SV_FD_META_OK`）；`smoke-pathfuzz.sh`（`io_uring_setup` + `io_uring_enter`、`pidfd_getfd` 均 `ENOSYS`，既有 `BLOCK_IO_URING_SETUP_OK`/`BLOCK_OPEN_TREE` 保持）；`smoke-exec.sh`（`set_robust_list` 错误/正确 `len`，`SET_ROBUST_LIST_ABI_OK`）。
- 验收判据：NDK 构建通过且 16KB 对齐；arm64/x86_64 编译无告警；`run-probe.sh` 全部既有标记通过（含 `ZD_SV_REVIEW4/5/6_REGRESS_OK`、`ZD_SV_HOTPATH_REGRESS_OK`、`HOTPATH_ADV_CHECKS`/`FAILS=0`、`ZD_SV_REVIEW*`），新标记全部出现；`git diff --check` 通过；文档同步 `docs/ZD-SV-PROTOTYPE.md`/`docs/FEATURE-LEDGER.md` 记录新 trap 数量（由 70 调整）与边界。

**WP-2 验证性测试补齐（测试-only）**
- 预计改动文件：`tools/zd-sv/smoke-paths.sh`（§2.2 bind 根 `EXDEV`/bind 基址 `EACCES`）；`tools/zd-sv/smoke-review6.c`（§2.6 `/dev/shm` bind peer `recvfrom`/`accept`/`recvmsg` 回写）；`tools/zd-sv/smoke-install.sh`（§2.7 离线 `postinst` 最小包）；`tools/zd-sv/smoke-cloexec-raw.c`（新增，§2.11）、`tools/zd-sv/probe/build-probe.sh`、`tools/zd-sv/probe/run-probe.sh`、必要时 `MainActivity.java`/`smoke-review4.c` 接入裸 helper；`docs/` 契约文本记录 §2.10 accept 语义与 §2.12 `/sys` 边界。
- 核心测试：新增标记 `BINDS_OPENAT2_ROOT_EXDEV_OK`、`P2E_BIND_PEER_OK`、`SMOKE_INSTALL_POSTINST_OK`、`ZD_SV_CLOEXEC_RAW_OK`；保持现有 `ZD_SV_REVIEW4/5/6_REGRESS_OK` 与 `ZD_SV_INSTALL_SMOKE_OK`。
- 验收判据：各测试在真实 App 域通过；`postinst` 若因非 root/`--instdir` 环境确实不执行脚本，必须如实标记 not-verified 并转入条件项，不能空跑算通过；裸 helper 0/1/2/2300 全 `EBADF` 退出 0；新测试不改变生产库语义，不破坏 hotpath 回归。

### 第二批（语义较深、需更多回归的代码项）

**WP-3 exec 语义尾巴（代码）**
- 预计改动文件：`tools/zd-sv/zd_sv.c`（`open_guest_file_follow`/`do_execve_fd`：`AT_RANDOM` 刷新、execute 位 `faccessat2` 检查；`:2939-2975`、`:3266`、`:6302-6304`）；`tools/zd-sv/smoke-exec.sh`。
- 核心测试：`AT_RANDOM` 连续两次 exec 16B 不同；`chmod 0644` ELF 与 shebang 脚本 exec 返回 `EACCES`，0755 正常；保留既有 `EXEC_OK` 全部通过；测试标记 `EXEC_AT_RANDOM_FRESH_OK`、`EXEC_MODE_CHECK_OK`。
- 验收判据：完整探针 + hotpath 强制回归；`execveat(AT_EMPTY_PATH)` 也被 execute 位检查覆盖；错误码与系统语义一致；文档记录 `AT_RANDOM` 降级路径（若 getrandom 失败）但不掩盖。

**WP-4 guest `/proc/self/fd/<n>` 视图最小修正（代码）**
- 预计改动文件：`tools/zd-sv/zd_sv.c`（`resolve_abs_ex` `:1208-1246`、`readlinkat` handler `:5866-5871`，新增 guest 路径回译 helper）；`tools/zd-sv/smoke-policy.sh`/`smoke-paths.sh`；`docs/ZD-SV-PROTOTYPE.md`/契约文本。
- 核心测试：guest fd readlink 回译到 `/etc/debian_version` 等 guest 路径；`open("/proc/self/fd/N")` 行为按预期定义（能读或明确 errno 契约），socket/pipe 无宿主前缀；内部 fd 900 仍拒绝；`/proc/self/maps` 只读边界不变；标记 `ZD_SV_PROC_FD_VIEW_OK`。
- 验收判据：完整探针 + hotpath 强制回归；不引入合成 procfs；不放松 `/proc` 白名单；路径解析快路回退逻辑仍一致；文档明确 `/proc/self/maps`/status/comm/task/root 仍共享宿主 procfs 的边界。

### 第三批 / 架构评估（不挡本轮契约前收口）

**WP-5 合成 procfs / pid namespace 评估**
- 预计改动文件：评估报告（docs-only，可后续单独建文档）+ 如决定实施再改 `zd_sv.c`；本轮不改代码。
- 核心评估项：App 域无 mount/CAP_SYS_ADMIN 与 pid namespace 条件下，是否值得做只读虚拟文件层（拦截 `/proc/self/maps`、`/proc/self/fdinfo`、`/proc/self/status` 等）或仅维持边界；评估动态内存映射、多线程、并发读取、seek/fstat 语义与性能开销。
- 验收判据：形成明确决策（继续作为边界 / 排入后续独立架构阶段），不在无决策情况下引入半成品虚拟 procfs。

### 条件项（需用户拍板或特殊环境）

1. **联网安装 App 域验证**：前置条件为带 `INTERNET` 权限的测试 APK（或生产 App 调试包）+ 可联网真机 + 可回滚 rootfs 副本；执行 apt/npm/uv 最小联网安装并记录日志。未满足时契约文档写明“App 域联网安装未验”，不得以离线 dpkg 结果代替；需用户决定是否允许新增测试包权限及何时跑真机。
2. **rootfs 包重建/签发**：前置条件为有 `ROOTFS_INDEX_SIGNING_KEY_PEM` Secret 的 CI/发布权限、网络与构建环境；触发 `rootfs.yml` 生成新 tag + manifest/index + `.sig`，再以新 rootfs 跑完整探针/ T19 验证。未满足时明确“当前证据针对既有 rootfs，不是重建/重签发产物”，不修改 `RootfsIndex.kt` 固定 tag，除非用户明确发版指令。
3. **P1-C App 域阻塞清位路径**：App 域外层 seccomp 使 `io_pgetevents` 恒 `ENOSYS`，阻塞清位路径不可达/未验证（`smoke-review5.c:512-600`，`docs/ZD-SV-PROTOTYPE.md:331`）；若要在真实环境验证，需允许 `io_pgetevents` 的非 App 域/特殊测试环境（如本地 Linux arm64 实跑；x86_64 当前 fail-closed 不可代替），否则保持“仅 trap 入口与参数校验已验证、阻塞清位静态核对/未验证”的边界。需用户决定是否投入该特殊环境。
4. **`BENEATH`/`IN_ROOT` bind 基址支持**：若用户要求把 bind 基址支持纳入本轮而非维持 fail-closed，需升级为第二批/代码项并增加跨 bind 解析回归与安全审查；默认建议维持边界（§2.2）。

## 5. 需要用户拍板的点

1. **`/proc/self/maps` 与剩余 procfs 视图**：接受“共享宿主 procfs 只读视图、内部 fd 隐藏、不合成 procfs/pid namespace”的边界（推荐，便于先契约固化），还是要求契约前投入虚拟 procfs/pid namespace 架构评估/实现？
2. **`BENEATH`/`IN_ROOT` bind 基址**：确认维持 fail-closed（`EACCES`/`EXDEV`，仅补测试，推荐），还是要求支持 bind 基址？
3. **联网安装与 rootfs 重建/签发**：是否现在授权做带 `INTERNET` 权限的测试包联网安装，以及触发 rootfs 重建/签发（需要 Secret/发布操作）？若暂不做，是否同意在契约中保留这两个“未验”边界？
4. **P1-C 阻塞清位路径**：接受保持“App 域不可达/未验证，仅静态核对与参数校验”的边界（推荐），还是安排允许 `io_pgetevents` 的特殊 Linux 环境补测？

## 6. 本轮未做项与交付边界

- **本轮仅审计**：未修改 `zd_sv.c`、`zd_sv_launch.c`、任何 smoke/探针/rootfs 脚本/库/冻结文档；未重跑真机探针或四臂；未 push。
- 未改冻结对象：v1 代码 `0b849c0`＋文档 `baf7041`、冻结记录 `eb28de8`、tag `accept/20261228/zd-sv-prototype` 未动；未创建新冻结 tag；未改 `main`/`v0.2.7`/`perf/zd-sv-hotpath-20261228`/benchmark-only 分支及其他 worktree；未碰 `proto/zd-sv` 主工作树既有 WIP（`docs/FEATURE-LEDGER.md` 未提交修改与既有未跟踪文件）。
- 未验证项：上述第一批/第二批代码项尚未实施；联网安装、rootfs 重建/签发、P1-C 阻塞清位、合成 procfs/pid namespace、16KB 运行时、现代工具链矩阵、x86_64 运行时仍按既有边界记录；热路径 v2 性能结论仍属 `5ff69ab` 那一轮四臂证据，本轮未重跑。
- 本文件为后续契约收口工作的派工输入；实施代码时须遵守仓库门禁：Rust/原生产物与文档证据一致、`git diff --check`、不夹带既有 WIP、不擅改冻结/tag/发布版本。

> **执行状态补记（2026-12-28 追加，不改原文）**：审计文档已随 `47e3c3f` 并入本地 `proto/zd-sv`；第一批 WP-1／WP-2 提交 `18a26d5` 已快进并入（并入链 `881b58d → 47e3c3f → 18a26d5`），声明头门禁 `9135bfd` 已 cherry-pick 到其上，随后 docs-only 状态提交见 `git log` 最新。WP-1 新 arm64 库 93,520 B / SHA-256 `79ad58c937b668f8ecc6f2bbf04c61ae3bec7878fc8f1c22a78bff3f554d2572`；完整固定 App 域探针 canonical `%TEMP%\zd_batch1_probe_final\app_result.txt` 18,311 B / `085a4520d75954502520f816186231f4fb42383773836133938bc81337ccc508`（`ALL_EXIT_OK=1`、`PROBE_DONE=1`）；负例 ftruncate 去 trap 证据 `%TEMP%\zd_batch1_neg_ftruncate\app_result.txt`（errno=22 want=EACCES，`ALL_EXIT_OK=0`）；`postinst` 仍 `SMOKE_INSTALL_POSTINST_UNVERIFIED`。`tools/zd-sv/check-declarations.sh` 输出 `ZD_SV_DECLARATIONS_OK files=27` 并已接入 `build-proto.sh`/`probe/build-probe.sh`，`PROVENANCE.md` 已收该脚本。v1 冻结对象/ tag `eb28de8` 未动；本轮不是新冻结 tag、未重跑四臂（性能证据仍属 `5ff69ab`）。下一步：第二批 WP-3／WP-4（`AT_RANDOM`、execute 位、`/proc/self/fd` 回译等），再由用户决定契约固化；vPTY 等契约固化后。

> **执行状态补记（二）（2026-12-28 追加，不改原文）**：第二批 WP-3／WP-4 与 WP-4 等价路径补修已验收并入本地 `proto/zd-sv`：从 `ce2d51f5d63690d47afc6d0fead6e9efd8e04cf0` 以 `--ff-only` 快进并入 `07e1d91（WP-3/WP-4 实现）→ 631641b（文档）→ 6314e05（WP-4 等价路径补修）→ ba6f7b2（补修文档）`，随后追加本次 docs-only 状态提交（最终 HEAD 以 `git log` 最新与交付报告为准；无 merge commit、**不是新冻结 tag**）。`tools/zd-sv/zd_sv.c` 与 `ba6f7b2:tools/zd-sv/zd_sv.c` 逐字节一致（git blob `97cab300d4e131caf66d72c435dc58928a748a18`，工作树 SHA-256 `bb0ed55514887a42d06695dcacc5d0b5f6ddcab7d2dcbf2b0480582a87c9d102`）；arm64 库 101,384 B / `45ba0b8a4f6d55107b4666a08a21a88e47da9c7a86363417f46ea119e0decbf2`（4 个 LOAD `p_align=0x4000`），x86_64 仅编译检查 5,840 B / `25c4e64c…0a9e2`；本轮不重建库、不重跑真机探针或四臂。WP-3 已并入：`AT_RANDOM` 每次 exec 刷新（`getrandom`／非阻塞 `/dev/urandom`／混合降级，不阻塞、不使 exec 失败，16B 布局不变）；execute 位检查覆盖 `execve`／`execveat`／`AT_EMPTY_PATH`（`faccessat2`，`ENOSYS` 时 `fstat` 位回退，不覆盖补组/ACL）；`set_robust_list` WP-1 校验与其他 exec 语义未动。WP-4 已并入：guest `/proc/self/fd/<n>` 虚拟 readlink／reopen 视图（含 thread-self、own-pid、rootfs／普通 bind、`" (deleted)"` 后缀、socket/pipe/memfd 非路径字符串与 `-ENXIO` reopen 契约、内部 fd 900／关闭 fd `-ENOENT`）；非规范等价路径（`.`／重复斜杠／尾随斜杠／dirfd 相对等 9 形态）经安全归一化与最终 magic-link 兜底统一回译，**所有落到 proc fd 项的 readlink 都虚拟回译，合法结果不得泄露宿主 rootfs／bind 前缀**，不可映射路径 fail-closed `-EACCES`；`open`／`openat`／`openat2` 跟随读同一 guest 文件，`O_NOFOLLOW` 保持 `ELOOP`、`O_CREAT|O_EXCL` 在只读 `/proc` 保持 `EACCES`；未合成 procfs／pid namespace，未扩大 `/proc` 白名单。测试与门禁：`EXEC_AT_RANDOM_FRESH_OK`、`EXEC_MODE_CHECK_OK`、`ZD_SV_PROC_FD_VIEW_OK`、`ZD_SV_PROC_FD_VARIANT_OK` 均为 `run-probe.sh` 固定硬门，缺任一即非 0；`POLICY_CHECKS` 66→98（新增 32 项变体断言）；canonical 真机 App 域探针 `%TEMP%\zd_batch2_wp4_variant_final\app_result.txt` 21,011 B / SHA-256 `2b32398691113e648d4674c2c7390e529bafbfa7cc9431c2ff1b004bbc78b15b`（完整日志 `%TEMP%\zd_batch2_wp4_variant_final\run-probe.log` 26,977 B / `5f101e00d26d92fa69b1572f919981003c7d4a149e2c2177dd65832c06e1fa39`），`run-probe.sh` exit 0、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`，hotpath 1019／960、EXEC、POLICY_CHECKS=98、PATHFUZZ 950 cases／240 corpus／503 cells／142 novel／211 escape checks 及 review4／5／6 标记全过；修复前 `%TEMP%\zd_batch2_wp4_variant_pre\app_result.txt`（21,846 B / `2528e885…b3da`）与负例 `%TEMP%\zd_batch2_wp4_variant_neg\app_result.txt`（21,846 B / `a2859237…282df1`）各 15 项变体失败（`SMOKE_POLICY_EXIT=1`、`ALL_EXIT_OK=0`），恢复后源码回到 `bb0ed555…d102` 并重跑正例通过。收尾核对：`bash tools/zd-sv/check-declarations.sh` 输出 `ZD_SV_DECLARATIONS_OK files=27`，修改过的 shell 脚本 `bash -n` 与 `git diff --check` 通过；`postinst` 仍 `SMOKE_INSTALL_POSTINST_UNVERIFIED`（条件项）；未做 WP-5、联网安装、rootfs 重建/签发、P1-C、16KB／x86_64 运行时、现代工具链完整矩阵；`AT_RANDOM` 降级分支未真机强制触发；未重跑四臂，性能证据仍属 `5ff69ab`；不是安全沙箱，不能宣称可替换 proot；下一步由用户决定契约固化，vPTY 必须等契约固化后。

> **执行状态补记（三）（2026-12-28 追加，不改原文）**：WP-1／WP-2／WP-3／WP-4 及 WP-4 等价路径补修**均已并入本地 `proto/zd-sv`**（WP-1／WP-2 见补记一，WP-3／WP-4 与等价路径补修见补记二），当前 `proto/zd-sv` 基线为 `0d101b518f11b192dc44b9633917f520501a7dce`（`0d101b5`），现在进入**契约冻结候选阶段**：已从该基线新建 docs-only 候选分支 `docs/zd-sv-contract-freeze-20261228` 与独立工作树 `wt-zd-sv-contract-freeze`，新增权威短契约 [`docs/ZD-SV-CONTRACT.md`](ZD-SV-CONTRACT.md)（顶部写明冻结候选、验收前不是已冻结版本、基线 `0d101b5`），并只追加更新 README、`docs/ZD-SV-PROTOTYPE.md`、`docs/ZD-SV-ROADMAP.md` 与本文件。候选未改 `tools/zd-sv/**`、未改 `docs/FEATURE-LEDGER.md`、未重编库、未重跑真机探针或四臂、未 push、未并入 `proto/zd-sv`、未创建新 tag；v1 冻结对象（代码 `0b849c0`＋文档 `baf7041`、冻结记录 `eb28de8`、tag `accept/20261228/zd-sv-prototype`）未动。**仍保留的条件项／未做项**：WP-5／合成 procfs／pid namespace 不做（后续独立评估）；`BENEATH`／`IN_ROOT` bind 基址维持 fail-closed；`postinst` 仍 `SMOKE_INSTALL_POSTINST_UNVERIFIED`（条件项，不算通过）；联网安装、rootfs 重建/签发、P1-C App 域阻塞清位路径、16KB 运行时、x86_64 运行时、现代工具链完整矩阵、`AT_RANDOM` 降级分支真机强制触发均未验；性能证据仍属 `5ff69ab`，本轮不重跑四臂，**在线硬时间／最大延迟与长尾延迟未测，不能把跑批墙钟或四臂平均值当实时性证明，实时性里程碑留作后续针对目标手机 App 域单独立项**；仍不是安全沙箱，不能宣称可替换 proot；vPTY／交互会话／作业控制／终端 ioctl 尚未实现/未验，归入契约固化后的下一阶段。下一步：等待蓝总管验收候选契约后再安排并入 `proto/zd-sv` 与打新冻结 tag（旧 v1 tag 永不移动）。

> **执行状态补记（四）（2026-12-28 追加，不改原文）**：WP-1～WP-4 及 WP-4 等价路径补修均已并入本地 `proto/zd-sv`，**契约冻结已于 2026-12-28 完成**。候选分支 `docs/zd-sv-contract-freeze-20261228` 以代码基线 `0d101b518f11b192dc44b9633917f520501a7dce`（`0d101b5`）为基线，经 `53291b2`（冻结候选）→ `0138ad6`（两处文字修正）以 `--ff-only` 并入 `proto/zd-sv`（无 merge commit），随后追加本次 docs-only 冻结记录提交（见 `git log` 最新）；冻结对象为代码基线 `0d101b5`＋权威短契约 [`docs/ZD-SV-CONTRACT.md`](ZD-SV-CONTRACT.md)（顶部已改为冻结版/已冻结 2026-12-28），本地 annotated tag `accept/20261228/zd-sv-contract` 指向本次冻结记录提交（不 push）；旧 v1 冻结对象（代码 `0b849c0`＋文档 `baf7041`、冻结记录 `eb28de8`、tag `accept/20261228/zd-sv-prototype`）未动。冻结记录提交只改文档（含 `docs/FEATURE-LEDGER.md` 顶部阅读提示），未改 `tools/zd-sv/**`、代码/测试/脚本/二进制/PROVENANCE，未重编库、未重跑真机探针或四臂（性能证据仍属 `5ff69ab`）、未 push、未合 `main`/`v0.2.7`；主工作树账本原 WIP 已备份并按原 patch 恢复、未进入提交。核对：`tools/zd-sv/zd_sv.c` 与 `0d101b5` 逐字节一致（blob `97cab300d4e131caf66d72c435dc58928a748a18`，SHA-256 `bb0ed55514887a42d06695dcacc5d0b5f6ddcab7d2dcbf2b0480582a87c9d102`）；arm64 `libzd_sv.so` 101,384 B / `45ba0b8a4f6d55107b4666a08a21a88e47da9c7a86363417f46ea119e0decbf2`（4 个 LOAD `p_align=0x4000`）；x86_64 仅编译检查 5,840 B / `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`；canonical 探针 `%TEMP%\zd_batch2_wp4_variant_final\app_result.txt` 21,011 B / `2b32398691113e648d4674c2c7390e529bafbfa7cc9431c2ff1b004bbc78b15b`（`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`POLICY_CHECKS=98`）；`bash tools/zd-sv/check-declarations.sh` 输出 `ZD_SV_DECLARATIONS_OK files=27`、`git diff --check` 通过。**仍保留的条件项／未做项不变**：WP-5／合成 procfs／pid namespace 不做；`BENEATH`／`IN_ROOT` bind 基址维持 fail-closed；`postinst` 仍 `SMOKE_INSTALL_POSTINST_UNVERIFIED`（条件项）；联网安装、rootfs 重建/签发、P1-C、16KB／x86_64 运行时、现代工具链完整矩阵、`AT_RANDOM` 降级分支真机强制触发未验；在线硬时间／最大延迟与长尾延迟未测，实时性留待后续针对目标手机 App 域单独立项；仍不是安全沙箱，不能宣称可替换 proot。冻结后任何 `tools/zd-sv/**` 语义或探针变化须另立候选、重新验证、重新冻结；旧 v1 tag 永不移动。**后续才进入 vPTY（原型路线下一段，非内核 PTY）／交互会话／作业控制／终端 ioctl 阶段，再后 Rust 化/生产接入。**