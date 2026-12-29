DONE

# 虚径 P0-1 / ADD-P0-A 虚拟身份层候选实现报告（2026-12-29）

> **结论边界：本批是候选实现，仅本地提交。** 已实现并验证的是**默认关闭、`ZD_SV_FAKE_ROOT=1` opt-in 的静态 fake-root 虚拟身份层**，覆盖生产 `zd_proot -0` 的身份可观察语义子集；**动态 Linux UID/GID 状态机未实现**。未做 Rust 化、生产接入、`vPTY`/`zd_session`，未 push、未合 `main`/`proto/zd-sv`、未建 tag。**E4 生产链路未完成，不能宣称已替换 proot 或通过生产准入。**

## 1. 基线、工作树与提交链

- **仓库与工作树**：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term` 的独立工作树 `C:\Users\guoli\AndroidStudioProjects\wt-zd-vpath-p0-identity`，分支 `feat/zd-vpath-p0-identity-20261229`。
- **虚径冻结基线**：`proto/zd-sv` 冻结契约对象 `d5e7ffc61f38f2e9203e6618d4d31fc556782383`，tag `accept/20261228/zd-sv-contract`（未移动、未改冻结契约）。
- **提交链**：基线 `d5e7ffc61f38f2e9203e6618d4d31fc556782383` → 初版实现 `58cafc3cf2a690bfd9d9b9c2a3038ff6e32309ef`（`feat(zd-sv): add opt-in fake-root virtual identity layer (P0-1 candidate)`）→ 初版文档 `c77e6814d08c2b3bfa45fcae809138b290aae6cf`（`docs: add P0-1 identity candidate contract and report`）→ B1 修复 `6b77aa43fdf63576145e5a8cc807ea5471d51a67`（`fix(zd-sv): mask short SO_PEERCRED uid/gid bytes`）→ 本次文档更新提交（仅改报告与候选契约；`git log --oneline d5e7ffc..HEAD` 可见）。初版 `identity_getsockopt()` 仅在 `out_len>=12` 时清零 uid/gid，`optlen=5..11` 会泄露已返回的 uid/gid 字节；复验阻断 B1 已在 `6b77aa43...` 修复并以下述新回归、变异红绿与 E3 证据复核。
- **未动的对象**：`proto/zd-sv`、冻结 tag、`docs/ZD-SV-CONTRACT.md`、虚席 batch3/batch4、现有 vseat 工作树、其他工作树、旧报告/旧证据、`jniLibs`、`libzd_proot.so`、生产 APK、原审计与 Zdroid 增补报告均未修改。
- **实现前读取的对照**：原审计 `docs/ZD-VPATH-PROOT-PARITY-AUDIT-20261229.md` 的 A15/DEP-01/P0-1、`ZD-SV-PARITY-01`（第 35/72/160/227 行）；Zdroid 增补 `docs/ZD-VPATH-PROOT-PARITY-AUDIT-ZDROID-ADDENDUM-20261229.md` 的 A15/ADD-P0-A/ZD-ADD-01/02（第 92/155-156/203 行）；生产 `rust/proot/src/seccomp.rs:203-224`、`tracer.rs:1912-2065`、`docs/PROOT-SYSCALL-MATRIX.md`、`tools/proot-fixtures/syscall_matrix.c::test_identity`（L93-173）和 `test_filesystem`（L240-268）；Zdroid v0.4.5 的 `identity.rs`、`handler.rs`、`sysno.rs`、`golden.sh` 仅作只读行为/用例参考，未复制其代码或许可资产。

### 改动文件与 SHA-256

| 文件 | 说明 | SHA-256 |
|---|---|---|
| `tools/zd-sv/zd_sv.c` | opt-in 虚拟身份层、19 项身份 trap 与 helper（含 B1 短长度清零修复） | `D8F1FF375282EEF14E997A6D716B17F2DED98AC3AE36E5F4060D3F2AEEC4DBF2` |
| `tools/zd-sv/smoke-identity.c` | 自写 identity 测试 helper（含独立开发声明头；B1 新增 optlen=5/8/11 回归） | `C107EA45DB5AF2E29BE810CBDC4FC39F242320D23F9290320E82E4E507E69B73` |
| `tools/zd-sv/probe/build-probe.sh` | 构建、输出和哈希 `zd_sv_identity_test` | — |
| `tools/zd-sv/probe/run-probe.sh` | 部署 helper、部署校验与 3 个新 marker 硬门 | — |
| `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java` | fake/off 双模式探针、宿主 owner 前后比对、`ZD_SV_IDENTITY_OK` | — |
| `docs/ZD-VPATH-P0-IDENTITY-CONTRACT-CANDIDATE-20261229.md` | 候选契约增补（状态：候选、未冻结） | — |

## 2. 实现摘要（file:line）

- **开关**：`zdsv_init()` 在 `tools/zd-sv/zd_sv.c:7091-7096` 读取环境变量 `ZD_SV_FAKE_ROOT`，仅精确值 `"1"` 置 `g_fake_root=1`（全局说明与默认关闭语义 `:513-518`）。设置 `ZD_SV_ROOT` 才安装过滤器；非 aarch64 仍在 `:7077-7082` `_exit(127)` fail-closed。
- **trap 表**：`install_filter()` 在 `:7001-7021` 仅当 `g_fake_root` 为真时追加 19 项：`getuid/geteuid/getgid/getegid/getresuid/getresgid/setuid/setgid/setreuid/setregid/setresuid/setresgid/setgroups/capset/fstat/getsockopt/chroot/sethostname/setdomainname`；`fchown/fchownat` 原本已在基础 trap 表。BPF 数组仍为 192，未改变关闭时的 trap 集合。
- **SIGSYS 入口**：`handle_syscall()` 顶部 `if (g_fake_root)` 分支 `:4682-4729`：
  - `getuid/geteuid/getgid/getegid` → 0（`:4688-4692`）；
  - `getresuid/getresgid` → `identity_getresx()` `:2295-2305`，安全写三个 0，NULL/坏指针/溢出返回 `-EFAULT`（`:4693-4697`）；
  - `setuid/setgid/setreuid/setregid/setresuid/setresgid` → 0，不触碰宿主（`:4698-4703`）；
  - `setgroups` → `identity_validate_setgroups()` `:2328-2346`（0/NULL 或合法列表成功；`size>65536` 返回 `-EINVAL`；空列表指针/坏指针返回 `-EFAULT`），不触碰宿主（`:4704-4707`）；
  - `capset` → `identity_validate_capset()` `:2358-2376`（`NULL,NULL` 成功；非空只做 guest 可读校验，坏指针 `-EFAULT`），不触碰宿主（`:4708-4711`）；
  - `fchown/fchownat` → 0，不触碰宿主文件属主（`:4712-4715`）；
  - `chroot/sethostname/setdomainname` → 0 的生产式 stub，不改宿主 root/UTS（`:4716-4720`）；
  - `fstat` → `identity_fstat_guest()` `:2438-2450`（fd 校验、保留 `EBADF`/内核错误、`st_uid/st_gid` 归零、`zdsv_user_write` 保留 `EFAULT`）（`:4721-4724`）；
  - `getsockopt` → `identity_getsockopt()` `:2389-2436`（非 `SOL_SOCKET/SO_PEERCRED` 原样 `gate6` 透传；`SO_PEERCRED` 经内核读取且 fd 为 `AF_UNIX` 成功后，保留字节 0..3 的 pid，并从 `offsetof(struct ucred, uid)` 起清零至 `min(out_len, sizeof(struct ucred))` 的所有已返回 uid/gid 字节：`out_len<=4` 不改，`5<=out_len<12` 仍按内核返回的 `out_len` 写回但窗口内 uid/gid 字节全为 0、窗口外尾字节保持 guest sentinel，`out_len>=12` 清零完整 uid/gid；不把 `optlen` 改成 12；失败/非 AF_UNIX 不误改）（`:2415-2426`、`:4725-4728`）。
- **stat 路径**：`zd_fast_stat_simple()` `:4595-4621` 在 `g_fake_root` 下写回前把本地 `struct stat` 的 `st_uid/st_gid` 置 0；慢路径与空路径在 `newfstatat`/`statx` 返回后由 `identity_fixup_stat_result()` `:2307-2326` 只清零 guest buffer 的 uid/gid 字段（调用点 `:6517-6519`、`:6707-6709`）；原路径翻译与错误语义未改。
- **内存安全**：所有 guest 读写走既有 `zdsv_user_read/write`；`identity_zero_guest_u32()` 在地址加法前做溢出检查（`:2284-2293`）。关闭开关时以上分支全部不执行，普通 App 进程身份保持宿主 10161:10161。

## 3. 生产 parity 矩阵（本批硬门）

证据等级：E3 = 本仓 arm64 Android 17 App 域探针实跑；E1 = 源码/契约；E4 = 生产链路端到端（本批未达）。下表“生产对照”来自本仓生产源码/fixture/原审计，不是本批实跑生产。

| 能力 ID | 生产对照（file:line/测试） | 生产实际依赖 | 虚径实现与测试（本批） | 证据等级 | 结果 |
|---|---|---|---|---|---|
| ID-01 getuid/geteuid/getgid/getegid | 生产 `seccomp.rs:203-224`、`tracer.rs:1915-1949`；`syscall_matrix.c:93-173::test_identity` | 是（`-0`、`id -u`、Hermes peer） | `zd_sv.c:4688-4692`；`smoke-identity.c:150-153` `fake_getuid_0/euid/gid/egid_0` | E3（真机 App 域） | 已过；最终结果 `IDENTITY_OK fake_getuid_0` 等全部通过 |
| ID-02 getresuid/getresgid 三个 0 + 坏指针 EFAULT | 生产 `tracer.rs:1912-1946`（生产忽略 `vm_write` 结果返回 0） | 是（身份探测） | `zd_sv.c:2295-2305,4693-4697`；`smoke-identity.c:157-170`（三个 0、坏指针 EFAULT、NULL EFAULT） | E3 | 合法指针已过；坏指针按本批硬门返回 `-EFAULT`（与生产细节差异见第 4 节） |
| ID-03 setuid/setgid/setreuid/setregid/setresuid/setresgid 成功且不改宿主 | 生产 `tracer.rs:1949-1965`、fixture `test_identity` | 是（`apt`/`postinst` root 语义） | `zd_sv.c:4698-4703`；`smoke-identity.c:173-178`；`/proc/self/status` 前后比对 `:195-199` | E3 | 已过；宿主 UID/GID 前后均为 10161，`IDENTITY_HOST_STATUS_UNCHANGED=1` |
| ID-04 setgroups/capset 成功 | 生产 `seccomp.rs` fake-root、fixture `setgroups(0,NULL)`/`capset(NULL,NULL)` | 是（包管理与权限工具） | `zd_sv.c:2328-2376,4704-4711`；`smoke-identity.c:179-192`（0/NULL、1 项合法、坏指针 EFAULT、超限 EINVAL、capset NULL/NULL、坏指针 EFAULT） | E3 | 已过；合法调用返回 0，负例按契约拒绝且不改宿主 |
| ID-05 fchown/fchownat 成功不改宿主属主 | 生产 `seccomp.rs:203-224`、`tracer.rs:2043-2065`、fixture `test_filesystem:240-268` | 是（包管理/chown 脚本） | `zd_sv.c:4712-4715`；`smoke-identity.c:211-217`（fd/path/AT_EMPTY_PATH） | E3 | 已过；宿主 owner 检查 `IDENTITY_FAKE_HOST_OWNER_CHECK=OK`（前后 10161:10161） |
| ID-06 fstat/newfstatat/statx uid/gid=0 | 生产 `tracer.rs:2387-2405`、fixture `test_filesystem` 身份项 | 是（`stat` 所有者、安装器属主判断） | `zd_sv.c:2307-2326,2438-2450,4595-4621,6517-6519,6707-6709`；`smoke-identity.c:208-257`（fstat、newfstatat、AT_EMPTY_PATH、statx、EBADF、EFAULT、ENOENT） | E3 | 已过；错误语义与路径翻译保留，成功结果 uid/gid=0 |
| ID-07 SO_PEERCRED uid/gid=0 且 pid 保留；非 peercred 不改 | 生产 `tracer.rs:1912-1990`、`seccomp.rs:203-224`；ZD-ADD-02 | 是（Hermes gateway `unsafe_control_peer`、OpenSSH mux） | `zd_sv.c:2378-2436,2415-2426,4725-4728`；`smoke-identity.c:259-366`（双向 peer、pid>0、SO_TYPE/SO_SNDBUF 不变、`optlen=4` 仅 pid、`optlen=5/8/11` 已返回 uid/gid 字节全 0 且未返回尾字节保持 sentinel、NULL/bad optlen EFAULT、非 socket 拒绝） | E3 | 已过；B1 短长度修复后 `IDENTITY_CHECKS=61/FAILS=0`；仅 AF_UNIX 对端改写，其他 getsockopt 透传 |
| ID-08 chroot/sethostname/setdomainname 成功不改宿主 | 生产 `tracer.rs:1969-1978`、fixture `test_identity` | 是（chroot 语义 stub、hostname 工具返回码） | `zd_sv.c:4716-4720`；`smoke-identity.c:370-384`（`chroot("/")`、`chroot("/tmp")`、`/bin/sh` 仍可见、`sethostname`/`setdomainname`=0、`uname` 前后一致） | E3 | 已过；这是 stub，不是真实 root 切换 |
| ID-09 fake-root 关闭旧行为 | 生产无对应（默认 `prootrules.rs:15` 固定 `-0`）；虚径旧契约 | 旧虚拟化路径与普通用户行为 | 未开启时不追加 trap；`smoke-identity.c:396-487` 24 项（真实 UID/GID 10161、set*/chown/chroot/sethostname/setdomainname 失败、stat 真实 uid/gid、peercred 真实 uid/gid） | E3 | 已过；`IDENTITY_OFF_CHECKS=24`、`IDENTITY_OFF_FAILS=0`、`ZD_SV_IDENTITY_OFF_OK` |

## 4. 生产 fixture 逐项对照与已知差异

### 4.1 `tools/proot-fixtures/syscall_matrix.c::test_identity` / `test_filesystem` 对照

| 生产 fixture 项 | 本批对应 | 状态/原因 |
|---|---|---|
| `getuid/geteuid/getgid/getegid` 为 0 | `fake_getuid_0` 等 4 项 | 已覆盖；E3 通过 |
| `getresuid/getresgid` 三个 0 | `fake_getresuid_zero/fake_getresgid_zero` | 已覆盖；E3 通过 |
| `setuid/setgid/setreuid/setregid/setresuid/setresgid` 返回 0 | 6 项 `fake_set*_0` | 已覆盖；E3 通过 |
| `setgroups(0,NULL)`、`capset(NULL,NULL)` 返回 0 | `fake_setgroups_0_null`、`fake_capset_null_null_0` | 已覆盖；E3 通过（另加负例） |
| `socketpair` 后 `SO_PEERCRED` uid/gid=0、pid>0 | `fake_peercred_zero_uid_gid_pid`、`fake_peercred_peer_direction`、`fake_peercred_len8_uid_zero_gid_sentinel`、`fake_peercred_len5_uid_prefix_zero_tail_sentinel`、`fake_peercred_len11_uid_gid_zero_tail_sentinel` 等 | 已覆盖；E3 通过（短缓冲 optlen=4/5/8/11 逐字节验证 uid/gid 不泄露、pid 正确、未写尾字节保持 sentinel） |
| `fchown/fchownat`、`fstat/newfstatat/statx` uid/gid=0 | `fake_fchown_fd_0`、`fake_newfstatat_owner_zero`、`fake_statx_owner_zero` 等 | 已覆盖；E3 通过 |
| `chroot("/")` 返回 0 | `fake_chroot_root_0`（另测 `/tmp` 与视图不变） | 已覆盖；E3 通过（stub） |
| `sethostname/setdomainname` 返回 0 且 hostname 保持 `zhengdao` | `fake_sethostname_0/fake_setdomainname_0`、`host_uts_unchanged` | **部分覆盖**：验证返回成功且 `uname` 快照不变；未验证 `uname.nodename=="zhengdao"`、`/proc/sys/kernel/hostname`、`/etc/hostname`，因 P1-2 不在本批范围 |
| `uname.nodename`/合成 hostname | — | **未覆盖**：P1-2，非本批实现范围 |
| `/proc/meminfo` 合成（P1-1） | — | **未覆盖**：P1-1，非本批实现范围 |
| `postinst`/apt 身份序列、Hermes 控制 socket、生产链路 | — | **未执行**：需真实生产启动器/会话与 E4，不在本批 |
| `/proc/self/status` 宿主 UID/GID 读取面 | 测试用它验证宿主身份未被改动（`IDENTITY_HOST_UID/GID=10161`） | 观察：`/proc` 直通面仍显示宿主 App UID/GID，本批未做 `/proc` 身份净化；列入未覆盖边界，后续随 P1-2/P1-1 统一评估 |

### 4.2 与生产 `zd_proot -0` 的实现细节差异（必须保留说明）

1. **`getresuid/getresgid` 坏指针**：生产 tracer 对 `vm_write` 结果不检查（写失败仍可能返回 0）；本实现按本批硬要求返回 `-EFAULT`。合法指针三个 0 一致。
2. **`setgroups`/`capset` 畸形参数**：生产 fake-root 对合法与畸形调用均倾向于无条件成功；本实现对 `size>65536`/坏列表/坏 capset 指针返回 `-EINVAL/-EFAULT`，合法调用仍成功。
3. **`SO_PEERCRED`**：本实现只在 fd 为 `AF_UNIX` 时改写；非 AF_UNIX 的 `SO_PEERCRED` 不误改。对 `AF_UNIX` 按内核实际返回长度保留 pid，并把已返回窗口内的 uid/gid 字节全部清零（`optlen<=4` 仅 pid；`5..11` 仍返回原长度但已返回 uid/gid 字节为 0、窗口外尾字节不动；`>=12` 清零完整 `ucred` 的 uid/gid）；不把 `optlen` 改成 12。初版仅在 `out_len>=12` 清零，B1 修复前 `optlen=8` 会读到宿主 UID；该缺陷已修复并由新回归覆盖。生产 fixture 的 Unix socket 场景与本候选一致，但非 Unix 极边缘路径不宣称完全等同。
4. **`chroot`**：本实现与生产当前 stub 一样只返回成功，不做真实根目录切换；因此不能提供 chroot jail 视图隔离，若未来实现真实 guest root 切换必须另行定义差异并加视图测试（本批未做）。
5. **`fchown/fchownat`**：无条件返回 0、不校验路径/指针、不改宿主（对齐生产 stub 行为）。
6. **不泄露/不改宿主证据**：身份 trap 均未调用宿主 set*/chown/chroot/UTS；探测前后 `/proc/self/status` 的宿主 UID/GID 均为 10161，宿主 owner 文件前后均为 10161:10161，host UTS 结构前后一致。注意 `/proc/self/status` 本身仍是宿主直通读取面（见 4.1 末行）。

## 5. 动态身份扩展目标：未完成清单

> 本批**没有**实现完整动态 Linux 身份状态机；以下全部标为**未实现/未验证**，不得把静态伪装 root 写成“完整身份状态机”或“P0-1 全面完成”。

| 扩展能力 | 状态 | 说明 |
|---|---|---|
| real/effective/saved/fs UID/GID 状态机（按内核转换规则） | 未实现 | 当前 `set*` 只返回 0，不保存任何身份状态 |
| `getgroups` 与补充组存储 | 未实现/未 trap | 未验证 |
| `setfsuid/setfsgid` | 未实现/未 trap | 未验证 |
| `setgroups` 0/64/65 边界与真实补充组上限语义 | 部分覆盖：0、1、>65536；未测 64/65 | 64/65 具体内核行为未测；仅做指针/数量校验 |
| 临时降权后可恢复/不可恢复等规则 | 未实现 | 无状态机，不验证 |
| exec set-id / 文件 capability 继承 | 未实现/未测 | 本轮 exec 路径未改动 |
| apt `DropPrivileges` 序列、OpenSSH mux、真实 Hermes 控制 socket | 未执行 | 需真实 guest 工具与 E4 生产链路，不能拿 Zdroid 结果代替本仓通过 |
| `/proc` 身份合成（status/self、meminfo、hostname） | 未实现 | 属 P1-1/P1-2 后续范围；`/proc/self/status` 仍显示宿主 10161 |

## 6. 测试与验证记录

### 6.1 App 域 E3 最终运行（全新输出目录，未覆盖旧证据）

- **设备/环境**：`AD3J023824001723`，型号 PGT-AN10，Android 17（API 37），`arm64-v8a`，页大小 4096；探针 App UID 10161（`uid=10161(u0_a161)`），在 Android App 域运行；测试进程由 `MainActivity` 以 `zd_sv_launch` + `LD_PRELOAD=files/libzd_sv.so` 启动。运行前确认共享设备无其他探针/宿主机 `run-probe.sh` 进程且 `/data/local/tmp/zdsv-probe-stage` 不存在。
- **最终 E3 输出目录（B1 修复后，权威证据）**：`%TEMP%\zd_vpath_p0_identity_fix1_final_out`（`C:\Users\guoli\AppData\Local\Temp\zd_vpath_p0_identity_fix1_final_out`）；结果 `app_result.txt`，SHA-256 `9DA25B46F048122E33BB4D163DFF7243F98539EE44865E140D72AC72CB3A4792`，大小 24598 字节；运行日志 `%TEMP%\zd_vpath_p0_identity_fix1_final_run.log`。初版 `%TEMP%\zd_vpath_p0_identity_final_out` 为 B1 修复前旧证据，保留未删但已被本次结果取代（旧结果 58 项未覆盖短长度，不得作为最终依据）。
- **命令**：Git Bash `bash tools/zd-sv/probe/run-probe.sh /c/Users/guoli/AppData/Local/Temp/zd_vpath_p0_identity_fix1_final_out`；返回 `FINAL_RUN_EXIT=0`。
- **最终读数**：
  - 身份 fake 模式：`IDENTITY_CHECKS=61`、`IDENTITY_FAILS=0`、`ZD_SV_IDENTITY_FAKE_OK`、`IDENTITY_FAKE_EXIT=0`；`IDENTITY_FAKE_HOST_OWNER_CHECK=OK`（前后 UID/GID=10161:10161）；新增 `IDENTITY_OK fake_peercred_len8_uid_zero_gid_sentinel`、`fake_peercred_len5_uid_prefix_zero_tail_sentinel`、`fake_peercred_len11_uid_gid_zero_tail_sentinel`，并保留 `fake_peercred_short_len_no_uid_leak`（optlen=4）。
  - 身份关闭模式：`IDENTITY_OFF_CHECKS=24`、`IDENTITY_OFF_FAILS=0`、`ZD_SV_IDENTITY_OFF_OK`、`IDENTITY_OFF_EXIT=0`。
  - 联合 marker：`ZD_SV_IDENTITY_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
  - **旧硬门回归**：`run-probe.sh:182` 要求的 32 个 marker（28 项既有硬门 + 3 项 identity + `ALL_EXIT_OK=1`）全部命中，`MISSING=` 为空；既有 Debian/full rootfs/MT/exec/install/path/fd/proc/policy/review4/5/6/CLOEXEC/hotpath 等套件均在同一 App 域运行通过。原有 28 项 marker 未被删除或改写。
- **最终构建产物哈希（同一次 `fix1_final_run.log`）**：
  - `arm64/libzd_sv.so`：`9a7940c038b117fc606681b7900f79ebd6217bb870fe096056c14ad6d2ca1cdf`
  - `x86_64/libzd_sv.so`：`25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（x86_64 仅编译 stub，初始化 fail-closed，未运行）
  - `arm64/zd_sv_identity_test`：`e599dc00d876714ca6fa8c888abbc8b58321c318cad3d66040ccd4992f297eab`
  - `x86_64/zd_sv_identity_test`：`b3b7c3d6d9e273571090baacfd0129b6f61488969a09db5a780a96ef3018a723`
  - `arm64/libzd_bench.so`：`8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`；`x86_64/libzd_bench.so`：`f6d8078ec104ca31594f4424574dca2abfa15d697761f1cfa1287df42b8b4926`
  - `arm64/zd_sv_hotpath_test`：`270404bf4f8f034b7d1fab5006caebdbf49c8a5909adc5fdf39753a81c81e18f`；`x86_64/zd_sv_hotpath_test`：`5ff0e2ab3c171c6d2adf6ca4efdd12f62aa2da1542f81907997f46e83f839a9d`
  - `zdsv-probe.apk`：`28e142bd4f2bdbaf8aeb47d25f66f1cd9e19e66b0db20cd4da4cf8b601cea568`
- **探针接线位置**：`MainActivity.java:312-320` 调用 fake/off 两模式并写 `ZD_SV_IDENTITY_OK/FAIL`；`:534-592` 生成 owner 文件、传入 `ZD_SV_FAKE_ROOT=1`、等待进程、比对宿主 owner；`build-probe.sh:174-176,217-226`；`run-probe.sh:94,123-124,148-153,182`。

### 6.2 静态门禁 / 脚本门禁

| 检查 | 命令 | 结果 |
|---|---|---|
| 声明头门禁 | `bash tools/zd-sv/check-declarations.sh` | `ZD_SV_DECLARATIONS_OK files=28`，退出 0 |
| Shell 语法 | `bash -n tools/zd-sv/probe/build-probe.sh`、`bash -n tools/zd-sv/probe/run-probe.sh` | 通过（`BASH_N_OK`），退出 0 |
| 安全门禁 | `python tools/check-security-gates.py` | 通过（Manifest/原生产物/Kotlin 边界/密钥 CI 全部通过），退出 0 |
| 空白/冲突检查 | `git diff --check`（工作树）及提交后 `git diff --check d5e7ffc..HEAD` | 通过，退出 0 |
| Rust 相关门禁 | — | 本批未改 Rust、未触碰 `jniLibs` 或生产 APK，未运行 cargo；无生产产物重建 |

### 6.3 单文件变异红绿记录

#### 6.3.1 B1 复验补修变异（本次最新证据）

- **原文件与备份**：修复后 `zd_sv.c` SHA-256 `D8F1FF375282EEF14E997A6D716B17F2DED98AC3AE36E5F4060D3F2AEEC4DBF2`（备份 `%TEMP%\zd_sv_p0_identity_fix1_original.c`）；`smoke-identity.c` SHA-256 `C107EA45DB5AF2E29BE810CBDC4FC39F242320D23F9290320E82E4E507E69B73`（变异只改 `zd_sv.c`）。
- **变异**：将 `identity_getsockopt()` 的短长度清零条件单行改为 `if (clear_end > clear_start && out_len >= (int)sizeof(struct ucred))`（即关闭 `out_len<12` 清零分支，恢复旧条件）；变异后 `zd_sv.c` SHA-256 `98A7D557304EF4FA7AF0DF1805F02650B6C270192479899105B3C57093E55246`。运行全新目录 `%TEMP%\zd_vpath_p0_identity_fix1_mutation_red_out`，日志 `%TEMP%\zd_vpath_p0_identity_fix1_mutation_red_run.log`。
- **变异红（有效）**：探针退出码 `MUTATION_RUN_EXIT=1`；`IDENTITY_FAIL fake_peercred_len8_uid_zero_gid_sentinel errno=0`、`IDENTITY_FAIL fake_peercred_len5_uid_prefix_zero_tail_sentinel errno=0`、`IDENTITY_FAIL fake_peercred_len11_uid_gid_zero_tail_sentinel errno=0`；`IDENTITY_CHECKS=61`、`IDENTITY_FAILS=3`；关闭模式仍 `IDENTITY_OFF_CHECKS=24`、`IDENTITY_OFF_FAILS=0`、`ZD_SV_IDENTITY_OFF_OK`；`ZD_SV_IDENTITY_FAIL=1`、`ALL_EXIT_OK=0`、`PROBE_DONE=1`，硬门缺少 `ZD_SV_IDENTITY_FAKE_OK`。红证据 `app_result.txt` SHA-256 `CCB54A15918FEA03C977F8999F7E3A3ADFDB8AADA1CC97A71A4FF663D011DB0F`（24609 字节）；变异版 arm64 `libzd_sv.so` SHA-256 `93be16640cad72aa99fff3438668163f3cfa7b76271f1025554ddfa00a4bdeaa`，APK SHA-256 `e6d010782bb2a18baaac48672581c97f6f37f76bfb2d5bbd47bd996afe716bce`；`arm64/zd_sv_identity_test` 仍为修复测试 `e599dc00d876714ca6fa8c888abbc8b58321c318cad3d66040ccd4992f297eab`。
- **恢复与最终绿**：禁止 `git checkout -- .`；仅用备份恢复 `zd_sv.c` 并核对 SHA-256 回到 `D8F1FF375282EEF14E997A6D716B17F2DED98AC3AE36E5F4060D3F2AEEC4DBF2`，touch 后在新目录 `%TEMP%\zd_vpath_p0_identity_fix1_final_out` 重编并运行，得到 `FINAL_RUN_EXIT=0`、`IDENTITY_CHECKS=61/FAILS=0`、`IDENTITY_OFF_CHECKS=24/FAILS=0`、32/32 marker 全绿（见 6.1）。

#### 6.3.2 初版 getuid 变异（历史记录，B1 修复前）

- **变异**：初版 `getuid/geteuid/getgid/getegid` 分支 `r[0] = 0;` 单行改为 `r[0] = 1;`，原 `zd_sv.c` SHA-256 `251077D94AC4E9136C08CC1044928AF8CE709DC259F68CE2FDE43CE872196401`，变异后 SHA-256 `B6637C37E31B77492B0D1E38D749436125B22084AA57B04B47C9BDC0B468E08C`；输出 `%TEMP%\zd_vpath_p0_identity_mutation_red_out`。
- **红/绿**：`IDENTITY_FAIL fake_getuid_0/fake_geteuid_0/fake_getgid_0/fake_getegid_0`，`IDENTITY_CHECKS=58`、`IDENTITY_FAILS=4`、`ALL_EXIT_OK=0`、`PROBE_DONE=1`，红 `app_result.txt` SHA-256 `E98E6BD87799C175FA57122273114B3A8F59445EB804090A0AC16E055CAF641A`；从备份恢复原 SHA 后旧目录 `%TEMP%\zd_vpath_p0_identity_final_out` 绿（58/0、24/0、32/32，已被 B1 修复后的 `fix1_final_out` 取代）。第一次变异尝试因共享设备 stage 被并发删除而在 `chmod` 失败，无 `app_result.txt`，不计红证据。

## 7. 未做 / 未验范围与结论

- **未完成**：动态身份状态机及第 5 节全部扩展项；P1-1 `/proc/meminfo` 合成、P1-2 uname/hostname 合成；真实 `chroot` 视图；`/proc/self/status` 身份隐藏；x86_64 运行时；16KB 页运行时；其他 Android/内核版本；生产启动链/session/vPTY/Hermes gateway/apt postinst E4；Rust 化与生产 APK 接入。
- **本批结论**：**生产 `zd_proot -0` 静态身份 parity 子集（含 B1 `SO_PEERCRED` 短长度修复，E3 读数 fake 61/0、off 24/0、32/32 marker）已在 App 域通过；Zdroid 式动态扩展未完成，E4 未完成，不能判定 P0-1 全面闭合，更不能判定可替换 proot 或通过生产准入。** 本批仅作为候选实现提交，保留候选契约与未覆盖清单供后续评审/决策。
- **复现入口**：`bash tools/zd-sv/probe/run-probe.sh <全新输出目录>`；仅使用本仓自写 `smoke-identity.c`，未复制 Zdroid 代码或以其发布门禁替代本仓证据。