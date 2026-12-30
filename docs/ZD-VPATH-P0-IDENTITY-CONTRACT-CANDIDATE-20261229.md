# zd_sv 候选契约增补：P0-1 虚拟身份层（候选，未冻结）

> **状态：候选（2026-12-29），未冻结。** 本文是 `docs/ZD-SV-CONTRACT.md` 的候选增补，不修改冻结契约、不移动冻结 tag `accept/20261228/zd-sv-contract`（`d5e7ffc61f38f2e9203e6618d4d31fc556782383`）。实现位于候选分支 `feat/zd-vpath-p0-identity-20261229` 的本地提交链 `d5e7ffc` → `58cafc3cf2a690bfd9d9b9c2a3038ff6e32309ef`（初版实现）→ `c77e6814d08c2b3bfa45fcae809138b290aae6cf`（初版报告）→ `6b77aa43fdf63576145e5a8cc807ea5471d51a67`（B1 修复：`SO_PEERCRED` 短长度清零 uid/gid 字节）→ `5f9c9626293cfaebaa5195af826b1f025021d0ec`（B1 文档证据）→ 本次收尾精修提交（文档订正 + `smoke-identity.c` 测试加固，不改生产逻辑；`git log --oneline d5e7ffc..HEAD` 可见）；仅本地提交，不 push、不合 `proto/zd-sv`/`main`、不建 tag。
>
> 本候选只实现**静态 fake-root 虚拟身份层（opt-in）**，用于对齐生产 `zd_proot -0` 的可观察身份行为；**不实现动态 Linux real/effective/saved/fs UID/GID 状态机**。本候选是测试/探针候选，不是生产接入，不得据此宣称可替换 `zd_proot` 或通过生产准入。

## 1. 开关与默认行为

- **`ZD_SV_FAKE_ROOT`（opt-in）**：由 `zdsv_init()` 读取（`tools/zd-sv/zd_sv.c:7096-7099`）；仅当值精确为 `"1"` 时置 `g_fake_root = 1`（`:513-518`）。未设置、为空、`"0"` 或任何其他值均保持关闭。
- **默认关闭**：`g_fake_root == 0` 时，`install_filter()` 不追加身份 trap（`:7005-7025` 的 `if (g_fake_root)` 不执行），`handle_syscall()` 的身份分支不执行（`:4691-4733`），`zd_fast_stat_simple()` 与路径返回处不清零 uid/gid。既有路径翻译、fd、exec、硬门和旧用户行为不变；普通 App 进程仍返回真实 App UID/GID（本轮真机读数为 10161:10161），不会把未开启的进程假装成 root。
- **显式开启**：仅当探测/测试进程通过环境变量 `ZD_SV_FAKE_ROOT=1` 启动时，进入下述静态虚拟身份视图；该开关不是生产 launcher 的默认配置，也不是新的公共 CLI 参数。
- **fail-closed 不变**：开关不改变既有的 `ZD_SV_ROOT` 初始化、非 aarch64 `_exit(127)`（`:7081-7086`，`_exit(127)` 在 `:7085`）和 seccomp 安装失败 fail-closed 语义。

## 2. 开启时的 trap 与返回语义

`install_filter()` 在 `g_fake_root` 为真时追加以下 19 个 identity syscall 到 BPF trap 表（`tools/zd-sv/zd_sv.c:7005-7025`）：`getuid`、`geteuid`、`getgid`、`getegid`、`getresuid`、`getresgid`、`setuid`、`setgid`、`setreuid`、`setregid`、`setresuid`、`setresgid`、`setgroups`、`capset`、`fstat`、`getsockopt`、`chroot`、`sethostname`、`setdomainname`。`fchown`、`fchownat` 原本已在基础 trap 表中，开启时由身份分支接管。

SIGSYS 身份分支位于 `handle_syscall()` 顶部（`:4691-4733`），返回语义如下：

| 能力 | 语义 | 实现位置 |
|---|---|---|
| `getuid/geteuid/getgid/getegid` | 返回 0 | `zd_sv.c:4692-4696` |
| `getresuid/getresgid` | 成功向三个 guest `uid_t*`/`gid_t*` 写 0 并返回 0；任一指针为 NULL、不可写或整数溢出返回 `-EFAULT` | `:4697-4701`，helper `identity_getresx()` `:2295-2305` |
| `setuid/setgid/setreuid/setregid/setresuid/setresgid` | 返回 0（虚拟成功），不调用宿主 set* 身份 syscall，不改宿主真实身份 | `:4702-4707` |
| `setgroups` | 合法参数（`size==0`/`NULL`，或 `1..65536` 且列表可读）返回 0；`size>65536` 返回 `-EINVAL`；非空 size 且 `listp==NULL` 或列表不可读返回 `-EFAULT`；不调用宿主 setgroups | `:4708-4711`，helper `identity_validate_setgroups()` `:2328-2346` |
| `capset` | `capset(NULL,NULL)` 返回 0；非空 header/data 做 guest 可读校验，坏 header 或坏 data 指针返回 `-EFAULT`；不调用宿主 capset | `:4712-4715`，helper `identity_validate_capset()` `:2358-2376` |
| `fchown/fchownat` | 返回 0，不调用宿主 chown，不改宿主文件属主；不解析/校验路径参数（与生产 stub 的“无条件成功”一致） | `:4716-4719` |
| `fstat` | 校验 fd 非负、非内部 fd、存活（失败返回 `-EBADF`）；调宿主 `fstat` 保留其错误；成功时在本地 `struct stat` 把 `st_uid/st_gid` 置 0 后用 `zdsv_user_write` 写回 guest；guest 缓冲不可写返回 `-EFAULT` | `:4725-4728`，helper `identity_fstat_guest()` `:2438-2450` |
| `getsockopt(SOL_SOCKET, SO_PEERCRED)` | 只对 `getsockname()` 返回 `AF_UNIX` 的 fd，在内核调用成功后按实际返回长度 `out_len` 保留字节 0..3 的 `pid`，并把已返回窗口中从 `offsetof(struct ucred, uid)`（偏移 4）到 `min(out_len, sizeof(struct ucred))` 的 uid/gid 字节清零：`out_len <= 4` 不改（`1..3` 仅返回 pid 前缀，未写尾字节保持 guest sentinel；`4` 返回完整 pid）；`5 <= out_len < 12` 仍按内核返回的 `out_len` 写回，但窗口内已返回的 uid/gid 字节必须为 0，未写窗口的尾字节保持原 guest sentinel；`out_len >= 12` 清零完整 `struct ucred` 的 uid/gid 并保留 pid。不把 `optlen` 改成 12；失败返回内核错误，非 AF_UNIX 不误改。可读的负 `optlen` 在 `:2406` 进入内核前返回 `-EINVAL`，未完全复现 fd/非 socket 错误优先顺序（见第 4 节，本单不改生产代码） | `:4729-4733`，helper `identity_getsockopt()` `:2389-2436`（清零窗口 `:2415-2426`） |
| 其他 `getsockopt` | 非 `SOL_SOCKET/SO_PEERCRED` 原样经 `gate6` 透传，不改动任何字段 | `:2393-2397` |
| `chroot/sethostname/setdomainname` | 返回 0 的虚拟成功 stub，不调用宿主 syscall，不改宿主 root/UTS；**不是真实 guest root 切换** | `:4720-4724` |
| `fstat` 之外 stat 结果：`newfstatat`/`statx` | 保留既有路径翻译和错误语义；成功结果在写回 guest 前将 `st_uid/st_gid` 或 `stx_uid/stx_gid` 清零；快路径在 `zd_fast_stat_simple()` 写回前清零（`:4599-4637`，清零块 `:4623-4626`），慢路径/空路径在返回前由 `identity_fixup_stat_result()` 清零（调用点 `:6520-6524`、`:6710-6714`）；guest 缓冲不可写返回 `-EFAULT` | helper `:2307-2326`、`:2284-2293` |

## 3. 安全与不泄露约束

- 开启后只返回虚拟身份视图：不调用宿主 `setuid/setgid/setreuid/setregid/setresuid/setresgid/setgroups/capset/fchown/fchownat/chroot/sethostname/setdomainname`，不修改宿主凭据、文件属主、root 目录或 UTS。
- host UID/GID、宿主文件 owner 与 host UTS 不通过身份接口暴露给 guest；guest 内存写入统一经过 `zdsv_user_read/write`，坏指针/坏 fd/缺路径返回相应 `-EFAULT/-EBADF/-ENOENT`，不在 SIGSYS handler 中因 guest 指针崩溃。
- 关闭开关时不追加任何身份 trap，不放宽或伪装普通 App 进程的 UID/GID。
- 仍是同进程可信 guest 原型，不是安全沙箱；不防恶意 guest 直接调用宿主路径或篡改同地址空间。

## 4. 与生产 `zd_proot -0` 的已知差异（必须随候选保留）

1. **`getresuid/getresgid` 坏指针**：生产 tracer 忽略 `vm_write` 结果并可能返回 0；本候选按本批硬要求对 NULL/不可写/溢出返回 `-EFAULT`。合法指针行为一致（三个 0）。
2. **`setgroups`/`capset` 畸形参数**：生产 fake-root 无条件模拟成功；本候选对明显畸形输入（`size>65536`、NULL 非空列表、坏指针、坏 capset 指针）返回 `-EINVAL/-EFAULT`，合法调用保持成功。这是候选契约的负例硬化，不改变生产 fixture 覆盖的合法调用结果。
3. **`SO_PEERCRED` 适用范围、短长度与负 `optlen` 错误顺序**：本候选只在 fd 为 `AF_UNIX` 时改写；非 Unix socket 即使内核返回 `ucred` 也不改写，非 socket 调用保留内核 `ENOTSOCK` 错误。对 `AF_UNIX`，短 `optlen` 按内核截断长度写回：`optlen=1..3` 仅返回 pid 前缀且未写尾字节保持 sentinel、不会出现 uid/gid 字节；`optlen=4` 仅 pid；`optlen=5..11` 清除所有已返回 uid/gid 字节（pid 保留，窗口外尾字节为 guest 原 sentinel），`optlen=8` 时 uid=0、未返回的 gid 保持 sentinel；`optlen>=12` 清零完整 uid/gid。可读的负 `optlen` 在 `zd_sv.c:2406` 进入内核前直接返回 `-EINVAL`，未完全复现内核在非法 fd/非 socket 与负 `optlen` 并存时的错误优先顺序（例如坏 fd 的 `EBADF` 或非 socket 的 `ENOTSOCK` 优先）；这不返回任何 uid/gid 字节，不构成泄露，留作后续精修，本单不改生产代码、另单处理。生产 fixture 的 Unix socket 场景与本候选一致，但非 AF_UNIX 的极边缘路径不宣称完全等同。
4. **`chroot` 仅 stub**：与生产当前 fake-root 行为一致返回成功，不做真实根目录切换；不提供 chroot jail 视图隔离。
5. **不在本候选范围**：`uname` nodename（“zhengdao”）、`/proc/sys/kernel/hostname`、`/etc/hostname`（原审计 P1-2）与 `/proc/meminfo` 合成（P1-1）未实现；动态 UID/GID 状态机、`setfsuid/setfsgid`、`getgroups`、exec set-id、补充组存储、apt `DropPrivileges` 状态转换未实现（列为后续扩展）。
6. **平台范围**：本轮只在 arm64 Android 17（API 37）App 域验证，页面大小 4096；未验证 16KB 运行时、其他 Android/内核版本；x86_64 仅随探针构建编译，运行时由初始化 fail-closed 拒绝（`:7081-7086`），不宣称支持。

## 5. 测试入口与预期 marker

- 测试二进制：`tools/zd-sv/smoke-identity.c`（自写，独立开发声明在文件头）；`fake` 模式输出 `IDENTITY_CHECKS=66`、`IDENTITY_FAILS=0`、`ZD_SV_IDENTITY_FAKE_OK`（含 `optlen=1/2/3/4/5/8/11` 的 `SO_PEERCRED` 短长度回归、`fake_peercred_peer_direction` 精确 `expected_pid`、非 socket `errno=ENOTSOCK`、`fake_getresgid_null_efault`、`fake_capset_header_bad_data_efault`）；`off` 模式输出 `IDENTITY_OFF_CHECKS=24`、`IDENTITY_OFF_FAILS=0`、`ZD_SV_IDENTITY_OFF_OK`。B1 修复提交 `6b77aa43fdf63576145e5a8cc807ea5471d51a67` 的变异红（关闭 `out_len<12` 清零窗口）与恢复后真机 E3 绿记录见候选报告 `docs/ZD-VPATH-P0-IDENTITY-20261229.md`；本单未改生产逻辑，未新增变异，最新 E3 读数见报告 6.1。
- App 域接线：`tools/zd-sv/probe/build-probe.sh:174-176,221,226` 构建并哈希 helper；`tools/zd-sv/probe/run-probe.sh:94,123-124,148-153,182,188,192-199` 部署、检查 31 个固定 marker、`SMOKE_INSTALL_POSTINST_(OK|UNVERIFIED)` 正则项与 HOTPATH 阈值（`HOTPATH_ADV_CHECKS>=1019`、`HOTPATH_MT checks>=960`），并在 arm64 硬门检查 `ZD_SV_IDENTITY_FAKE_OK ZD_SV_IDENTITY_OFF_OK ZD_SV_IDENTITY_OK`；`MainActivity.java:312-321,534-592` 以 `ZD_SV_FAKE_ROOT=1` 与未开启两种模式运行并核对宿主 owner 前后不变。
- 候选状态的验收以本候选报告 `docs/ZD-VPATH-P0-IDENTITY-20261229.md` 所列真机 E3 读数为准；未接入生产 launcher/PTY/session，E4 未完成。
