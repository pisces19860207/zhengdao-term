DONE

# 证道终端虚径 P0-3 生产等价 launcher/session（虚径侧候选）报告（2026-12-30）

## 1. 基线、工作树、提交与边界

- 仓库：`C:\Users\guoli\AndroidStudioProjects\zhengdao-term`（主 checkout 当前检出 `proto/zd-sv`，其既有脏项未触碰）
- 独立工作树：`C:\Users\guoli\AndroidStudioProjects\wt-zd-vpath-prod-launch`
- 分支：`feat/zd-vpath-prod-launch-20261230`（仅本地分支）
- 基线：`proto/zd-sv` = `1ac9a88cc5a1c611e6247e59a43a90398c577f8e`（`merge(zd-sv): integrate vpath P0-1/P0-2/P0-4 with vseat closeout`）
- 保护引用核对：`main` = `a7e99299a6f271711e0e21faa8defad78c5cf2ec`；冻结 tag `accept/20261228/zd-sv-contract^{}` = `d5e7ffc61f38f2e9203e6618d4d31fc556782383`（均未移动）
- 实现提交 H1：`fcc8d7c62d20248d75b99f4df9e7e918a404c728`（`feat(zd-sv): add P0-3 prod-launch vpath launcher/session candidate`）
- 报告提交 H2：本文件所在 docs 提交（父提交为 H1；自引用 SHA 无法写入自身，最终 HEAD 以 `git log -1` 为准）
- 本单只做虚径侧生产等价启动规划与会话宿主候选，以及真实 Debian/CLI 验证；**未做生产接入、未做 E4、未做生产默认路径切换、未做虚径×虚席合流、未改虚席 seat ABI/行规程、未改 App/JNI/TerminalSession/zd_vt/UI、未改 `rust/session` 等共享文件**。生产仍走 proot＋内核 PTY，生产准入仍 NO-GO。
- 未 push、未 merge、未打 tag、未冻结、未删除任何分支/工作树；未触碰主 checkout 既有 WIP、`wt-zd-vseat-prod-wiring` 以及 `rust/*`、`tools/zd-sv/zd_sv.c`、`natural-core`/`terminal-core` 等既有对象。

### 1.1 基线独立复审证据缺口（如实披露）

- 开工前核对 `proto/zd-sv` 为 `1ac9a88cc5a1c611e6247e59a43a90398c577f8e`，但仓库内未找到该集成“已通过作者之外独立 reviewer 复审”的可核验记录（无对应复审报告、提交标记或机器可查的复审结论）。
- 因此本报告**不写“独立复审通过”**；本单以用户给定的 `1ac9a88` 为集成基线继续，未修改 `proto/zd-sv`。如后续复审有修正，需先对齐 `proto/zd-sv` 再进入下一单/合流；该证据缺口是待补的流程前置项。

### 1.2 改动文件与 SHA-256（H1 状态）

| 文件 | 改动 | 大小（bytes） | SHA-256 |
|---|---|---:|---|
| `tools/zd-sv/vpath-launch/Cargo.toml` | 新增纯 std、零第三方依赖规划库 crate | 361 | `9914AC3A1D7DF51DF2723E65FD788261964776B2144C0DE13550364D45F5A303` |
| `tools/zd-sv/vpath-launch/Cargo.lock` | 锁定无外部依赖 | 159 | `2B1DFD366E2287A4D4B122750C21EFCCE294026B649A3C33A525544B60552CD6` |
| `tools/zd-sv/vpath-launch/src/lib.rs` | 新增 `LaunchConfig/LaunchRequest/LaunchPlan/plan_launch` 及目录/环境/身份准备、校验、单元测试 | 43,114 | `65676C48AFD38DCDAE55523275DA655D75ED84F5D65848B33B598028A72E98D2` |
| `tools/zd-sv/vpath-host/Cargo.toml` | 新增候选宿主 crate（依赖第一方 `zd_pty`、`zd_vpath_launch` 与既有 `libc 0.2`，无新增第三方 crate） | 541 | `F6F929863B4AF8EF1952D202A7FCDD84032ED3C2D4BD611E91A63D01B1213690` |
| `tools/zd-sv/vpath-host/Cargo.lock` | 锁定依赖：`libc 0.2.191`、第一方 `zd_pty`/`zd_vpath_launch` | 537 | `9CE1861ED5623B2AEA18DE522BF684115F0F8473454EFB883F04A0E03679A245` |
| `tools/zd-sv/vpath-host/src/lib.rs` | 新增单 pane `SessionSpec`/`VpathSession` 会话宿主候选与退出码映射 | 20,297 | `451560569CA735C17DBBF8D5D32EC13E9E91E2668E876F221B334AB50D34BD6D` |
| `tools/zd-sv/vpath-host/src/main.rs` | 新增 `zd_vpath_host run` 候选 CLI（`--input-file`、结果文件、超时/信号/回收语义） | 18,837 | `293E2B0EAFD17E2EA28B5DA8F8156D95D2B8E3ECF46D694A7FFAC03A712051D6` |
| `tools/zd-sv/smoke-vpath-prod-launch.sh` | 新增真实 Debian 工具链验证套件（由 host/PTY 在 guest 内执行） | 9,759 | `EDEA518F3C65743E927A4FD813867973B4228B3B56687E1307B33D4B2281E36D` |
| `tools/zd-sv/probe/build-probe.sh` | 接入 `zd_vpath_host` arm64 release 交叉构建（NDK r27 linker、`max-page-size=16384`）、APK 打包与产物/SHA 列表 | 12,132 | `232B810524E4395E241641D4BCCAE63F114F4864E7FC55883B645BFA83707C68` |
| `tools/zd-sv/probe/run-probe.sh` | 部署工具链套件、校验 `zd_vpath_host`；新增 P0-3 marker/阈值/版本正则；修正 pipefail 大输出 SIGPIPE 误报 | 17,626 | `2BAFC989153F547E8D7321B886EEC535DABF3D5649803F923D94E3F3D65CF67F` |
| `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java` | 新增 `runVpathProdLaunchProbe()` 官方 App 域硬门（约 +437 行），调用 `libzd_vpath_host.so` 验证规划、真实工具链、退出码/信号/后台清理/超时/持久化/登录 shell | 53,238 | `F6DDEB0D97CE09861C546F6B58D277365EC2118F5D8324676ABBFB870B1EB142` |

H1 diff 统计：`11 files changed, 3055 insertions(+), 10 deletions(-)`。

### 1.3 未改对象与产物纪律

- `rust/session`、`rust/core`、`rust/pty`、`rust/proot`、`tools/zd-sv/zd_sv.c`、虚席 seat ABI/行规程（`tools/zd-sv` 既有虚席 C/Rust 文件、`rust/vseat*` 等）、App/JNI/`TerminalSession`/`zd_vt`/终端 UI 均未修改。
- 既有 `native-core/src/main/jniLibs`、`terminal-core` 预编产物、`PROVENANCE.md`、`Provenance/PINNED` 哈希均未修改：本单没有改动任何既有 Rust 生产源码，只新增 `tools/zd-sv/vpath-*` 候选 crate；`zd_vpath_host` 的 arm64 交叉构建在探针产物中按 NDK r27 + 16384 页对齐生成，不进入 `jniLibs`、不改变生产包。
- 新路径默认关闭/仅候选：生产会话默认选择逻辑、`rust/session`、App 启动路径均未改；只有官方探针在受控 `MainActivity` 分支中显式调用 `libzd_vpath_host.so`。

## 2. 生产启动语义到 `zd_sv` 候选的映射表

对照来源为基线 `1ac9a88` 的 `rust/core/src/runtime_launch.rs`、`rust/core/src/prootrules.rs`、`rust/core/src/guest_identity.rs`、`rust/core/src/tmpmanager.rs`、`rust/session/src/host.rs`、`rust/pty/src/pty.rs`，以及虚径已有 P0-1/P0-2/P0-4 实现/报告。只列实际生产语义和本候选已落实的等价项与明确缺口。

| 语义域 | 生产 `zd_proot`/宿主现状 | 本候选映射（`vpath-launch`/`vpath-host`） | 状态/缺口 |
|---|---|---|---|
| `LaunchSpec.cmd` | proot 可执行文件路径（`base_args[0] = proot_bin`） | `LaunchPlan.cmd` = 规范化后的 `libzd_sv_launch.so` 宿主路径 | 已实现；设备 `ZD_VPATH_HOST_PLAN_cmd` 为 App `lib/arm64/libzd_sv_launch.so` |
| `LaunchSpec.args` 与 argv 布局 | `base_args` 以 proot_bin 开头；`guest_command_args` 返回 `["/bin/bash","-lc","<mem_prefix>exec /bin/bash -l"]`；`zd_pty::pty::spawn` 直接透传 args 为 argv，不自动补 argv[0]；`zd_sv_launch.c` 以 `execv(argv[1], &argv[1])` 启动 guest | 登录：`[launcher, "/bin/bash", "-lc", "<prefix>exec /bin/bash -l"]`；直接：`[launcher, guest_program, guest_args...]`；`mem_prefix` 同生产（`mem_limit_mb>0` 时 `ulimit -v <mb*1024>; `，上限 1048576 MB；默认 `0` 为空前缀） | 已实现并修复真实缺陷（见 4.2）；设备直接命令 `args_count=3/4`、登录 shell `args=[launcher, /bin/bash, -lc, exec /bin/bash -l]` 已实测 |
| `LaunchSpec.cwd` / guest cwd | `-w /root`；生产以 rootfs 锚点目录决定 guest cwd | `LaunchPlan.cwd` = rootfs 下 `root`（或 `--cwd`）真实目录锚点；`guest_cwd` 默认 `/root`；拒绝 `..`、非绝对路径、软链逃逸 | 已实现；设备 `PWD=/root`、`/proc/self/cwd=/root`、`GUEST_CWD=/root` |
| 基础环境变量（14 条） | `ops::proot_env_entries(tz)`：`PATH`、`HOME`、`TERM`、`COLORTERM`、`LANG`、`TZ`、`UV_LINK_MODE`、`BUN_FEATURE_FLAG_DISABLE_IPV6`、`DISABLE_TELEMETRY`、`DISABLE_ERROR_REPORTING`、`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`、`NO_PROXY`、`no_proxy`、`ZD_GUEST_HOSTNAME`；`TZ` 在 zoneinfo 存在时为 `Asia/Shanghai`，否则 `CST-8` | `base_env(tz)` 逐项保持 14 条；支持 `--env` 覆盖/追加，禁止覆盖 `LD_PRELOAD` 与 `ZD_SV_*` 控制键 | 已实现；设备 `env_count=18`（14 基础 + `LD_PRELOAD` + `ZD_SV_ROOT` + `ZD_SV_BINDS` + `ZD_SV_FAKE_ROOT`），`PATH`/`TZ`/`HOME`/`ZD_GUEST_HOSTNAME` 等有单测与套件断言 |
| 行列/几何 | 生产 `LaunchSpec` 的 PTY rows/cols 与 cell 像素传入 `zd_pty::pty::spawn`（TIOCSWINSZ）；resize 同步到 PTY | `SessionSpec` 校验 `cols/rows>0`、`cell_width/cell_height>=0`；`VpathSession::start` 以同一 `zd_pty::pty::spawn` 传参；提供 `resize(cols,rows)` 更新 TIOCSWINSZ | 初始几何设备实测 `PTY_SIZE=24 80`（`cols=80 rows=24 cell=10x20`），登录 shell `stty size` 亦 `24 80`；运行时 `resize()` 仅候选 API，设备动态 resize NOT_RUN |
| rootfs 与 binds | proot：`/dev`、`/proc`、`/sys`、home→`/root`；`dev_shm_backing` 在 rootfs 建 `run/zd-shm` 1777 并 bind 覆盖 `/dev/shm`；guest identity 文件 bind；共享存储时 bind `/storage/emulated/0`、`/sdcard` 并在 home 建 `工作区` 软链；workspace→`/workspace`；store→`/opt/zhengdao`；`SHARED_CACHE_BINDINGS=[]` 当前为空 | 默认 7 条目录 bind：`/dev=/dev`、`/proc=/proc`、`/sys=/sys`、`/dev/shm=<rootfs>/run/zd-shm`、`/root=<home>`、`/workspace=<workspace>`、`/opt/zhengdao=<store>`；共享模式按 `storage_granted && ws_shared` 追加 `/storage/emulated/0`、`/sdcard` 两个 bind 并生成按生产公式的 `工作区` 软链；拒绝软链目录、重复 guest/host、超过 `ZD_SV_MAX_BINDS=16`、`ZD_SV_BINDS>1023` 字节、非法字符及 rootfs 自绑定 | 默认路径设备实测 `binds_count=7`、`binds_spec_bytes=266`、`/dev/shm` 与 `/tmp` 均 1777、workspace/store/home bind 可读写；共享存储分支单测覆盖，设备 `ws_shared=0` NOT_RUN；共享缓存当前无条目，不额外生成 |
| guest 身份 | `guest_identity::prepare_binds`：rootfs `run/zd-proc/{hostname,meminfo}` 0444；`/etc/hostname`=`zhengdao`；宿主内存 `/12` 夹在 512 MiB..=1 GiB 生成合成 meminfo；proot 文件 bind `/proc/meminfo` 与 `/proc/sys/kernel/hostname`，并改写 `uname(2)` nodename | 同样准备 `run/zd-proc/hostname`/`meminfo`（0444）、`etc/hostname`=`zhengdao`（存在 `etc` 时）、`ZD_GUEST_HOSTNAME=zhengdao`、`mem_budget_kb`=`host_kb/12` clamp；**不生成文件 bind、不改 uname**；在 `warnings` 登记 `guest_identity_proc_binds=unavailable`、`guest_identity_uname=host_view` | 部分等价：`ZD_GUEST_HOSTNAME=zhengdao`、`/etc/hostname=zhengdao` 已实测；设备 `uname -n=localhost`、`/proc/meminfo MemTotal: 11406764 kB` 仍是宿主视图（缺口证据）；`mem_budget_kb=950563` 为生产同公式计算值 |
| `/tmp` | `tmpmanager::ensure_and_clean_rootfs_tmp`：真实目录 + 1777，fd/O_NOFOLLOW 加固，有界陈旧清理（默认 7 天、256 MiB、最多 4096 顶层条目、保护 60 秒新条目等）；失败阻断启动 | `ensure_tmp_dir_1777`：拒绝软链并创建真实目录、设 1777；**不执行陈旧清理、不复制 fd/O_NOFOLLOW 竞态加固**；`warnings` 登记 `tmp_stale_cleanup=not_implemented` | 基本等价的目录/权限已实测（1777）；清理与 O_NOFOLLOW 加固为已登记缺口，非阻断后续增强 |
| 文件描述符与 CLOEXEC | 生产与 `zd_pty::pty::spawn` 的 PTY master/slave、子进程 fd 清理由第一方 `zd_pty` 负责；既有虚径 P0/回归含 CLOEXEC/fd 检查 | `VpathSession` 复用仓库第一方 `zd_pty::pty::spawn`，不引入新的 guest fd；父进程 dup 出写端 fd、读线程持原 master fd，shutdown/失败路径关闭 | 复用同一第一方路径；设备/既有回归通过（`ZD_SV_CLOEXEC_RAW_OK` 等），未新增独立 fd 布局矩阵（未声称全部等价） |
| 会话/进程组/回收 | `rust/session/src/host.rs` 读线程 poll + OutputQueue；`wait_leader_then_cleanup_group` 在 `cfg(target_os="linux")` 使用 `waitid(WEXITED|WNOWAIT)` 后杀进程组再 waitpid；非 Linux（含 Android 目标）走 `zd_pty::pty::wait_for` 旧路径；`shutdown` 幂等；Drop 兜底 | `vpath-host`：256 KiB 有界输出队列、200ms poll 读线程；在 `cfg(any(target_os="linux", target_os="android"))` 用 `waitid(P_PID,WEXITED|WNOWAIT)` 等 leader 退出后 `SIGKILL(-pgid)` 再 `waitpid`；PID/PGID reaped 标记；`shutdown/destroy/Drop` 幂等；`prepare_session`/`SessionSpec` 校验 | **有意与当前生产 Android cfg 路径不同**：本候选在 Android 上采用更严格组清理，但未改共享 `rust/session`；需在虚席下一单/合流时统一。设备验证：`exit 42`、`SIGSEGV`→139/信号 11、后台 `sleep 300 &` 退出后 `BG_STOPPED=1`/`CLEANUP_OK`、超时 1500ms 杀组 `wait_status=-9/exit=137/signal=9/timed_out=1` |
| 退出码/信号语义 | 生产 wait 返回值：正常退出码 0..255，负值为信号号，`WAIT_FAILED` 为回收失败哨兵，调用方不得当 0 | `shell_exit_code`：0..255 原样，负信号→`128+sig`，`WAIT_FAILED`→125；`signal_of` 对 `WAIT_FAILED` 返回 0 并通过结果字段 `WAIT_FAILED` 区分；CLI：超时 124、规划/启动/输入/结果错误 125；结果文件保留 `WAIT_STATUS`（负信号号或 `WAIT_FAILED`） | 已实现；设备 `exit 42`、信号 139、超时 124（App 断言 CLI rc）、`WAIT_FAILED` 非 0 约定写入结果字段并被 App 检查 |
| 崩溃/退出回收与清理 | 生产 `SessionHost` 杀进程组、join 线程、关闭 fd、幂等 shutdown/Drop；失败 spawn 走 RAII 守卫 | `VpathSession::start` 对非法 fd/pid、dup/线程创建失败做杀组+回收+关 fd；`shutdown/destroy/Drop` 幂等；CLI 超时/输出 IO 错误也 shutdown | 已实现；设备后台残留检查 `BG_STOPPED=1`、超时回收、App 结束 `am force-stop` 后无 `zdsvprobe/libzd_vseat_host/libzd_sv_launch/libzd_vpath_host` 残留；宿主进程被外部 SIGKILL 的回收不属本候选覆盖范围 |
| rootfs 持久化 | 生产 rootfs/home/workspace/store 在 App 私有目录持久化，跨会话保留 | `/root`→home、`/workspace`→workspace、`/opt/zhengdao`→store 目录 bind；不覆盖或清空 home 下持久文件 | 设备两次独立会话写入/读回/删除 `/root/.zd_vpath_p03_persist` 成功（`PERSIST_OK`，宿主侧文件内容一致） |
| 共享缓存/其他 proot 专有包装 | `SHARED_CACHE_BINDINGS=[]`；proot 专有 `--kill-on-exit`/`--link2symlink`/包装脚本（如 banner/git accel/kb refresh 等）不属 `zd_sv` launcher 规划 | 不生成共享缓存 bind；不复制 proot 专有参数/包装；虚径已有 P0-1/P0-2/P0-4 语义保持不变 | 明确范围外；如需这些行为须在后续虚径功能单独立项，不在本单偷渡 |

## 3. 新增接口与调用链

### 3.1 `zd_vpath_launch`（`tools/zd-sv/vpath-launch`，纯 std，零第三方依赖）

- `LaunchConfig`：`rootfs`、`home`、`workspace`、`store_root`、`guest_store_root`（默认 `/opt/zhengdao`）、`launcher`（`libzd_sv_launch.so`）、`preload`（`libzd_sv.so`）、`ws_shared`、`storage_granted`、`fake_root`、`storage_root`（默认 `/storage/emulated/0`）、`sdcard_root`（默认 `/sdcard`）、`system_root`（默认 None，仅测试可替换）。
- `LaunchRequest`：`login_shell(mem_limit_mb)` 或 `command(program, args, cwd)`；字段含 `program`、`args`、`cwd`、`env_overrides`、`mem_limit_mb`、`shell_login`。
- `plan_launch(&LaunchConfig, &LaunchRequest) -> Result<LaunchPlan, LaunchError>`：幂等准备 rootfs 锚点、`tmp`/`run/zd-shm`（1777）、guest store 锚点、`run/zd-proc`、`/etc/hostname`；生成目录 binds、`ZD_SV_BINDS`、`cmd/cwd/args/env`、identity、`warnings`；任何校验失败返回带原因错误（不吞错、不 `|| true`）。
- `LaunchPlan`：`cmd`、`cwd`、`args`、`env`、`guest_program`、`guest_cwd`、`rootfs`、`home`、`binds: Vec<BindMount>`、`binds_spec`、`identity: GuestIdentity`、`warnings: Vec<String>`；辅助方法 `env_value`、`bind_for_guest`；`plan_diagnostics` 输出稳定 key=value 摘要。
- 导出纯逻辑辅助：`normalize_guest_path`、`guest_mem_budget_kb_from_host_meminfo`、`tz_name_for`、`base_env`、`parse_mem_limit_mb`、`mem_limit_prefix`、`shared_storage_allowed`、`guest_symlink_target_for`。
- 明确拒绝：rootfs/home/workspace/store/launcher/preload 软链或错误类型；guest 路径相对/`..`/NUL/逗号/`=`；`ZD_SV_BINDS` 超 1023 字节或 bind 超 16；重复 guest/host bind；保留 env 覆盖；guest program 不可执行或落在 rootfs/binds 之外；cwd 软链逃逸。

### 3.2 `zd_vpath_host`（`tools/zd-sv/vpath-host`，复用第一方 `zd_pty`，无新增第三方 crate）

- 库 API：`SessionSpec { plan, cols, rows, cell_width, cell_height }`、`SessionSpec::from_plan`、`prepare_session(&LaunchConfig, &LaunchRequest, cols, rows, cell_w, cell_h)`、`VpathSession::{start, pane_id, pid, read_output, output_eof, exit_status, wait_exit_for, wait_exit, write_input, resize, size, shutdown, destroy}`（`Drop` 调 `shutdown`）；`shell_exit_code(wait_status)`、`signal_of(wait_status)`。
- CLI：`zd_vpath_host run --rootfs DIR --home DIR --workspace DIR --store-root DIR --launcher FILE --preload FILE [--guest-store-root PATH] [--cols 80 --rows 24 --cell-w 10 --cell-h 20] [--mem-limit-mb N] [--cwd /root] [--ws-shared 0|1] [--storage-granted 0|1] [--fake-root 0|1] [--timeout-ms N] [--result FILE] [--input-file HOST_FILE] [--env K=V]... (--shell-login | -- PROGRAM [ARGS...])`。
- 调用链：`zd_vpath_host::main::run` → 组装 `LaunchConfig`/`LaunchRequest` → `plan_launch` → `plan_diagnostics` → `SessionSpec::from_plan` → `VpathSession::start` → `zd_pty::pty::spawn(cmd,cwd,args,env,rows,cols,cell_w,cell_h)` → 读线程（200ms poll、256 KiB 队列、EOF）＋回收线程（`waitid` 等 leader 退出→`SIGKILL(-pgid)`→`waitpid`）→ CLI 排空输出并写 `--result` key=value 结果文件；退出码：guest 0..255 原样、信号 128+sig、超时 124、规划/启动/输入/IO 错误 125。
- `--input-file`：仅读取 ≤65536 字节主机文件，spawn 后写入 PTY，结果写 `INPUT_BYTES`；用于真实登录 shell 交互输入验证，不伪造输出。
- 结果文件字段包括：`ZD_VPATH_HOST_RESULT/OK/PLAN_OK/SPAWN_OK`、`CMD/CWD/GUEST_CWD/GUEST_PROGRAM/ARGS_COUNT/ENV_COUNT/BINDS_COUNT/BINDS_SPEC/BINDS_SPEC_BYTES`、`FAKE_ROOT/WS_SHARED/STORAGE_GRANTED/COLS/ROWS/CELL_W/CELL_H/MEM_LIMIT_MB/SHELL_LOGIN/PANE_PID`、`WAIT_STATUS/EXIT_CODE/SIGNAL/WAIT_FAILED/TIMED_OUT/OUTPUT_BYTES/INPUT_BYTES`、`PLAN_WARNINGS`；失败额外写 `ZD_VPATH_HOST_ERROR` 并非零退出。

### 3.3 探针接线（仅官方探针，不是生产接入）

- `build-probe.sh`：以 `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=<NDK r27 aarch64-linux-android35-clang>`、`RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"`、`cargo build --locked --release --offline --target aarch64-linux-android` 构建 `zd_vpath_host`，复制到探针产物 `arm64/zd_vpath_host` 与 `apkroot/lib/arm64-v8a/libzd_vpath_host.so`。
- `run-probe.sh`：部署 `smoke-vpath-prod-launch.sh` 到 `files/rootfs/tmp/zd_sv_vpath_prod_suite.sh` 并校验可执行；固定 marker/版本/阈值检查；修复 `printf "$RESULT" | grep -qF` 在 pipefail + 大输出下的 SIGPIPE 误报（改为直接 `grep ... "$OUT/app_result.txt"`）。
- `MainActivity.java`：`runVpathProdLaunchProbe()` 通过 `libzd_vpath_host.so` 调用登录/工具链套件、Node24/26 直接 `process.title` 与 `npx --version`、`exit 42`、`SIGSEGV`、后台 `sleep 300 &` 清理、1500ms 超时、`/root` 跨会话持久化、`--shell-login --input-file` 登录 shell；逐项检查结果文件字段与输出 marker，写入 `ZD_VPATH_P0_3_*` 硬门标记并计入 App 探针失败数。

## 4. 真实 Debian / 工具链实测结果

### 4.1 最终有效 App 域运行（`_4`，全绿）

- 设备：`AD3J023824001723`，`PGT-AN10`，Android `17`/API `37`，`arm64-v8a`，`PAGE_SIZE=4096`，MagicOS；最终运行前后检查无 `zdsvprobe/libzd_vseat_host/libzd_sv_launch/libzd_vpath_host/yczn_android_arm64_baseline` 残留，结束后 `am force-stop com.example.zdsvprobe` 并复核 `NO_RESIDUAL`。
- 输出目录（全新目录）：`C:\Users\guoli\AppData\Local\Temp\zd_vpath_p03_probe_20261230_4`
- 结果文件：`app_result.txt`，101,460 bytes，SHA-256 `EB83E1E537EE365796EF0F0BEC3239626113C3532C663DECBBAFE0CC1570C91F`（最后写入 2026-12-30 19:59:18）
- 运行日志：`C:\Users\guoli\AppData\Local\Temp\zd_vpath_p03_probe_run_4.log`，136,069 bytes，SHA-256 `84997DA941F6390468DACDA0DF4A87A3D0B56F03EBB6774758FE85F3D373EC1F`
- 探针产物：
  - `zdsv-probe.apk`：967,519 bytes，SHA-256 `1C5F5E8209F8F815862EDB358ACDC12BC425DA73147335989D892976BA7AD60A`
  - `arm64/zd_vpath_host`（APK 内 `lib/arm64-v8a/libzd_vpath_host.so`）：439,704 bytes，SHA-256 `2B7B505719BCCAACB1E0BEA1F3DCD2EB38B36F407E75755B81C1C438B04A5C9A`
  - `arm64/libzd_sv.so`：133,152 bytes，SHA-256 `A1495442E205C4392BD717E67FFADB7A366E78D243DA6D66AA04FB00EF7612F9`
  - `arm64/libzd_sv_launch.so`：6,496 bytes，SHA-256 `3CFD74ADE24D24F674EAFE8980EAD8C494251726526C61F547F812622E4EDF4A`
  - `arm64/zd_sv_vseat_test`：488,520 bytes，SHA-256 `53B71D0A68E5B627F4DA064CDC3DCEF5242058A0A0A6E6AD5AA070A03EEA6419`
  - `arm64/zd_sv_argv_test`：440,232 bytes，SHA-256 `4FB3689BC23121AD1D3EF4CE6230E21423A66054F0729A09C7DEC726B1F6DA5C`
- rootfs：共享测试 rootfs `/data/user/0/com.example.zdsvprobe/files/rootfs`，Debian GNU/Linux 13（trixie），`/etc/debian_version`=`13.8`；Node 24 位于 `/opt/zd-node24/bin/node`（共享设备手工预置，不在仓库），Node 26 位于 `/usr/bin/node`。
- 最终读数（均从 `app_result.txt` 核对）：
  - 总体：`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`
  - P0-3 规划：`ZD_VPATH_P0_3_PLAN_ENV_COUNT=18`、`ZD_VPATH_P0_3_PLAN_BINDS_COUNT=7`、`ZD_VPATH_P0_3_PLAN_BINDS_SPEC=/dev=/dev,/proc=/proc,/sys=/sys,/dev/shm=/data/data/com.example.zdsvprobe/files/rootfs/run/zd-shm,/root=/data/data/com.example.zdsvprobe/files/home,/workspace=/data/data/com.example.zdsvprobe/files/workspace,/opt/zhengdao=/data/data/com.example.zdsvprobe/files/store`、`ZD_VPATH_P0_3_PLAN_MEM_LIMIT_MB=0`、`ZD_VPATH_P0_3_PLAN_WARNINGS=guest_identity_proc_binds=unavailable ... | guest_identity_uname=host_view ... | tmp_stale_cleanup=not_implemented ...`、`ZD_VPATH_P0_3_GAPS_RECORDED=1`、`ZD_VPATH_P0_3_PLAN_OK`
  - 会话基线：`ZD_VPATH_P0_3_PWD=/root`、`ZD_VPATH_P0_3_PROC_CWD=/root`、`ZD_VPATH_P0_3_HOME=/root`、`ZD_VPATH_P0_3_UID=0`、`ZD_VPATH_P0_3_HOSTNAME_ENV=zhengdao`（环境变量 `ZD_GUEST_HOSTNAME`）、`ZD_VPATH_P0_3_ETC_HOSTNAME=zhengdao`、`ZD_VPATH_P0_3_PTY_SIZE=24 80`、`ZD_VPATH_P0_3_DEV_SHM_MODE=1777`、`ZD_VPATH_P0_3_TMP_MODE=1777`、`ZD_VPATH_P0_3_WORKSPACE_STORE_DIRS_OK`、`ZD_VPATH_P0_3_HOME_BIND_OK`；缺口证据：`ZD_VPATH_P0_3_UNAME_N=localhost`、`ZD_VPATH_P0_3_MEMINFO_TOTAL_KB=11406764`
  - Shell/核心工具：`BASH_VERSION=5.2.37(1)-release`、`DASH_OK`、`COREUTILS_OK`、`BASH_OK`
  - Node 24：`NODE24_VERSION=v24.24.0`、`NODE24_TITLE_RAW=npm|v24.24.0`、`NODE24_PATH_NODE=/opt/zd-node24/bin/node`、`NODE24_NPM_VERSION=11.21.3`、`NODE24_NPX_VERSION=11.21.3`、对应 `_TITLE_OK/_NPM_OK/_NPX_OK`；App 直接运行 Node24 `process.title`/`npx --version` 也通过
  - Node 26：`NODE26_VERSION=v26.15.1`、`NODE26_TITLE_RAW=npm|v26.15.1`、`NODE26_NPM_VERSION=11.21.3`、`NODE26_NPX_VERSION=11.21.3`、对应 `_TITLE_OK/_NPM_OK/_NPX_OK`；App 直接运行 Node26 `process.title`/`npx --version` 也通过
  - 包与语言工具：`NPM_INSTALL_OK`（离线本地 npm 安装并执行模块）、`PYTHON_VERSION=Python 3.13.5` + `PYTHON_OK`（`/tmp` 文件读写与删除）、`UV_VERSION=uv 0.14.0 (aarch64-unknown-linux-gnu)` + `UV_OK`（离线 venv 执行）、`GIT_VERSION=git 2.47.3` + `GIT_LOG=zd vpath p0-3` + `GIT_OK`、`DPKG_QUERY=zd-vpath-p03-data 1.0` + `DPKG_DATA_INSTALL_OK`（隔离 `--instdir/--admindir` 数据安装）、`APT_SIM_OK`（`apt-get check`/`apt-get -s install bash`）
  - 真实 agent CLI：`AGENT_CLI=NOT_RUN`（rootfs 内未找到 `hermes/claude/codex/opencode/gemini`；未用探针脚本冒充）
  - 生命周期：`ZD_VPATH_P0_3_EXIT_CODE_OK`（退出 42）、`ZD_VPATH_P0_3_SIGNAL_OK`（SIGSEGV：`WAIT_STATUS=-11`/`EXIT_CODE=139`/`SIGNAL=11`）、`ZD_VPATH_P0_3_BG_PID=32694`/`ZD_VPATH_P0_3_BG_STOPPED=1`/`ZD_VPATH_P0_3_CLEANUP_OK`、`ZD_VPATH_P0_3_TIMEOUT_OK`（1500ms 超时：`WAIT_STATUS=-9`/`EXIT_CODE=137`/`SIGNAL=9`/`TIMED_OUT=1`/`ZD_VPATH_HOST_OK=0`，CLI rc 由 App 校验为 124；结果 `VPATH_P03_TIMEOUT_HOST_EXIT=124`）、`ZD_VPATH_P0_3_PERSIST_OK`（跨两次会话写入/读回/清理 `/root/.zd_vpath_p03_persist`，读回 token `ZD_VPATH_P0_3_PERSIST_TOKEN_7f3a`）、`ZD_VPATH_P0_3_LOGIN_SHELL_OK`（`ZD_VPATH_HOST_SHELL_LOGIN=1`、`INPUT_BYTES=47`、`OUTPUT_BYTES=288`、输出含 `ZD_VPATH_P0_3_LOGIN_OK`）
  - 硬门汇总：`ZD_VPATH_P0_3_HARD_GATE_OK`、`ZD_VPATH_P0_3_ALL_OK`
- 旧回归（同一 `_4` 结果）：`IDENTITY_CHECKS=66`、`IDENTITY_OFF_CHECKS=24`、`ZD_SV_IDENTITY_OK`；`ZD_SV_PROC_P0_2_CHECKS=53`/`FAILS=0`；`ZD_SV_ARGV_LAYOUT_CHECKS=56`/`FAILS=0`、`ZD_SV_ARGV_NODE_CHECKS=10`/`FAILS=0`、`ZD_SV_ARGV_P0_4_OK`；`HOTPATH_ADV_CHECKS=1019`/`FAILS=0`、`HOTPATH_MT checks=960 fails=0`；所有既有虚席 closeout/P0-S/split marker 继续命中（`ALL_EXIT_OK=1`、`PROBE_DONE=1`）。

### 4.2 设备首轮暴露的真实缺陷与修复

- 首轮（`_1`）所有直接命令与登录 shell 在 guest 启动阶段均报 `zd_sv_launch: execv: No such file or directory`（exit 127）。根因不是 rootfs/权限，而是 `LaunchPlan.args` 漏了 launcher 自身 `argv[0]`：`zd_pty::pty::spawn` 直接透传 args 为 argv，而 `zd_sv_launch.c` 执行 `execv(argv[1], &argv[1])`；缺失 launcher 后 `argv[1]` 落到 `-e`/`-lc`。修复为所有模式 `args = [launcher_s, guest_program, guest_args...]`（与生产 `base_args[0]=proot_bin` 对齐），同步登录/直接命令/内存前缀索引单元测试并重跑设备全绿。
- 另修正会话套件中 `readlink -f /proc/self/cwd` 在 set -e 下导致提前退出的问题（保留 `readlink /proc/self/cwd` 仅作证据，硬断言仍为 `PWD=/root`）；把 Python 成功 marker 拆成精确 `ZD_VPATH_P0_3_PYTHON_OK` 行，避免 MainActivity 精确匹配失败。
- 过程轮次披露：`_1` 暴露 argv0 缺失与 readlink 提前退出；`_2` 暴露 Python marker 精确匹配失败；`_3` App 内 `ALL_EXIT_OK=1` 但 `run-probe.sh` 因 pipefail 下 `printf "$RESULT" | grep -qF` 大输出 SIGPIPE 误报缺少 marker；修复后 `_4` 全链路 rc=0 全绿。`_4` 之后仅在 `vpath-launch/src/lib.rs` 的 `#[cfg(test)]` 测试模块做了 Windows 测试清理调整（`TempTree` Drop 增加 `cmd rmdir` 兜底与注释；非测试库代码逐字节未变，见 5.4 备份差异核对），因此未重编 arm64 产物/未重跑设备；`_4` 仍是最终设备证据。

### 4.3 真实登录 shell 与持久化证据（`_4`）

- 登录 shell：`args=[launcher, /bin/bash, -lc, exec /bin/bash -l]`，`SHELL_LOGIN=1`、`--input-file` 写入 47 字节（`pwd`、`stty size`、`echo ZD_VPATH_P0_3_LOGIN_OK`、`exit`），输出含 `/root`、`24 80`、`ZD_VPATH_P0_3_LOGIN_OK`，宿主 `WAIT_STATUS=0/EXIT_CODE=0/OUTPUT_BYTES=288`。
- 持久化：会话 1 在 guest `/root/.zd_vpath_p03_persist` 写入 `ZD_VPATH_P0_3_PERSIST_TOKEN_7f3a`（宿主侧同步可见）；会话 2 读回同 token 并删除，`PERSIST_OK`。

## 5. 安全/门禁/回归/变异读数

### 5.1 静态门禁（最终提交状态，Git Bash / PowerShell）

- `bash tools/zd-sv/check-declarations.sh`：`ZD_SV_DECLARATIONS_OK files=44`
- `bash -n tools/zd-sv/probe/build-probe.sh`：rc=0
- `bash -n tools/zd-sv/probe/run-probe.sh`：rc=0
- `bash -n tools/zd-sv/smoke-vpath-prod-launch.sh`：rc=0
- `python tools/check-security-gates.py`：通过（Manifest 导出面、原生产物来源、Kotlin 宿主边界、密钥与 CI 权限全部通过）
- `git diff --check`（提交前/最终）：通过

### 5.2 Rust 单元测试（Windows 宿主，最终恢复状态）

- `cd tools/zd-sv/vpath-launch && cargo test --offline --locked`：`7 passed; 0 failed`（登录 shell 参数/18 条 env、直接命令映射与覆盖、内存上限前缀、拒绝不安全路径/重复 bind/超 16/超 1023、rootfs 软链拒绝、共享存储软链/路径公式）。
- `vpath-host` 使用 Unix `zd_pty`/`libc` 信号与 `waitid`，Windows 宿主无法直接 `cargo test`；其 arm64 交叉构建与设备实际运行由 `build-probe.sh`/`_4` 覆盖（不把 Windows 不能编译当作产品缺陷）。

### 5.3 单文件变异红绿（仅从自身备份恢复，未用 `git checkout/reset`）

- 最终源码备份：`%TEMP%\vpath_launch_lib_final.rs`（SHA-256 `65676C48AFD38DCDAE55523275DA655D75ED84F5D65848B33B598028A72E98D2`）。
- 变异：仅改 `tools/zd-sv/vpath-launch/src/lib.rs`，去掉登录 shell `args` 中 `launcher_s` 这一项（模拟 4.2 的真实 argv0 缺陷），其余文件/代码未动。
- 红灯：`cargo test --offline --locked` rc=101，`5 passed; 2 failed`：`login_shell_plan_matches_production_env_and_args` 因 `left=["/bin/bash","-lc","exec /bin/bash -l"]` 缺少 launcher argv0 失败；`mem_limit_prefix_and_guest_command_equivalence` 因 `args[3]` 越界（len=3/index=3）失败。日志 `%TEMP%\zd_vpath_p03_evidence_20261230\mutation_red.log`，1,853 bytes，SHA-256 `12213645893B7EEDD1D97F3FB3E0C3A4AA1079B45BB0CAE083ECEAEF65264954`。
- 恢复：仅从上述备份还原单文件，核对 SHA-256 回到 `65676C48AFD38DCDAE55523275DA655D75ED84F5D65848B33B598028A72E98D2`，未使用 `git checkout -- .`/`git reset --hard`。
- 转绿：`cargo test --offline --locked` rc=0，`7 passed; 0 failed`；日志 `%TEMP%\zd_vpath_p03_evidence_20261230\mutation_green.log`，1,034 bytes，SHA-256 `353F732B4F054B74576977F9B2246F1CA3ABAA632911C7D15B9390B4AC06512B`。变异只验证单元测试红绿，未为变异重跑设备探针；设备绿灯证据为 4.1 的 `_4`。

### 5.4 最终源码与设备构建版差异核对

- `_4` 设备构建所用 `vpath-launch/src/lib.rs` 对应备份 `%TEMP%\vpath_launch_lib_backup.rs`（SHA-256 `F320B0D92C3268A55F05FBE57C64BE0147F7351BE84A16E23904803B5D8FBC42`）。
- 最终提交版与备份的差异仅在 `#[cfg(test)] mod tests`：`TempTree::new` 注释，以及 Windows 上 `TempTree::drop` 在直接 `remove_dir_all` 可能卡住/留空壳时增加 `cmd /C rmdir /S /Q` 兜底；非测试库代码无差异。最终 `lib.rs` SHA-256 为 `65676C48AFD38DCDAE55523275DA655D75ED84F5D65848B33B598028A72E98D2`。
- Windows 宿主上，测试进程位于工作树 `target/debug/deps` 时删除测试临时目录会受宿主文件过滤行为影响（独立程序/复制到 TEMP 运行可正常删除）；测试临时根因此使用短名 `z<pid><seq>`，空目录不被 git 跟踪，测试结束后人工清空。该现象不影响 Linux/Android 构建与运行。

## 6. 对虚席下一单的接口契约

- **职责边界**：本单的 `zd_vpath_host` 是**单 pane**会话候选，等价于生产 `SessionHost` 的单 pane 生命周期；多 pane、split/focus、pane 拓扑、布局/窗口像素分摊、会话持久化协调由虚席/会话管理层负责，不塞进 `VpathSession`，也不改虚席 seat ABI/行规程。
- **launch 规划输入/输出**：虚席侧每个 pane 启动前必须调用 `zd_vpath_launch::plan_launch(&LaunchConfig, &LaunchRequest)`（或 `zd_vpath_host::prepare_session`），直接把返回的 `LaunchPlan.cmd/cwd/args/env` 交给 `zd_pty::pty::spawn`/`rust/session`/`VpathSession`；不得自行拼 `args` 或漏掉 `plan.args[0]`（必须是 launcher 自身），否则会复现 `execv` ENOENT/exit 127。配置需由上层传入真实 `rootfs/home/workspace/store_root/launcher/preload`，`ws_shared`/`storage_granted`/`fake_root`/`guest_store_root` 走强类型字段，不从环境变量猜。
- **PTY/几何契约**：spawn 必须提供非零 `rows/cols` 和非负 `cell_width/cell_height`；初始几何按生产 TIOCSWINSZ 生效（`24 80`、`10x20` 已设备验证）；`resize(cols,rows)` 供上层动态调整（本单仅 API 与代码实现，设备动态 resize NOT_RUN，虚席接线时需补验证）。
- **退出/回收契约**：Wait 返回值必须保留生产口径（正常 0..255、负信号号、`WAIT_FAILED` 哨兵不得当 0）；CLI/宿主层用 `shell_exit_code` 映射为 0..255 / 128+sig / 125，超时 124 且必须写 `TIMED_OUT=1`/`WAIT_FAILED` 等结果字段；虚席若接管进程组清理，必须保留“leader 未回收前按登记 pgid 杀组”的 avoids PID reuse 顺序，并在 `shutdown/destroy/Drop` 保持幂等。注意当前共享 `rust/session` 的 `wait_leader_then_cleanup_group` 仅 `cfg(target_os="linux")`，Android 上走旧 `wait_for`；本单未改共享文件，下一单若让虚席生产路径使用 `rust/session`，需在协调后统一该 Android 分支或显式接入候选会话层。
- **环境/bind 契约**：默认必须带 18 条（14 生产基础 env + `LD_PRELOAD`/`ZD_SV_ROOT`/`ZD_SV_BINDS`/`ZD_SV_FAKE_ROOT`）；`ZD_SV_BINDS` 不得超过 1023 字节、bind 不超过 16 个、只接受真实目录、不允许重复 guest/host 或软链；共享存储仅在 `storage_granted && ws_shared` 时追加 `/storage/emulated/0`、`/sdcard` 并按 `guest_symlink_target_for` 维护 `home/工作区` 软链。
- **已知缺口不得被虚席侧当等价**：`/proc/meminfo` 与 `/proc/sys/kernel/hostname` 仍是宿主视图（`uname -n` host 视图），`/tmp` 陈旧清理与 fd/O_NOFOLLOW 竞态加固未实现，proot 专有包装/共享缓存未复制；虚席侧如要对外宣称“生产等价”必须等这些缺口在对应单补齐或由用户明确接受，不得把候选规划说成已等价。
- **共享文件协调**：本单没有触碰 `rust/session` 等与下一单虚席接线共享的文件；下一单如需把 `LaunchPlan` 接进 `rust/session` 或扩展 `SessionSpec`，应先明确接口差异（特别是 Android 组清理、单 pane→多 pane 拓扑、resize/输出队列所有权）再由用户批准后实施，避免与正在进行的 `wt-zd-vseat-prod-wiring` 并发改同一批文件。
- **默认关闭**：本候选没有任何 feature flag 接到生产默认路径；虚席下一单合并时也必须保持新的启动路径默认关闭/显式 opt-in，生产仍 proot＋内核 PTY，未经 E4 A/B 不得切换。

## 7. 未做、NOT_RUN、残余边界

- **明确未做/不宣称**：不宣称生产接入、不宣称 E4、不宣称生产可替换 proot、不宣称虚径×虚席合流、不宣称独立复审通过；不宣称 0.2.7 功能矩阵、现代工具链整矩阵完成；不做 P0-1 动态 UID/GID 状态机、P1、chroot/postinst 硬实现、AppImage/.deb 全矩阵、虚席 seat ABI/行规程改动。
- **NOT_RUN**：真实 agent CLI（环境不存在，`AGENT_CLI=NOT_RUN`）；`--ws-shared 1 --storage-granted 1` 共享存储/`工作区` 软链设备实测（仅 Windows 单测覆盖公式，非 Unix 环境 symlink 分支跳过）；`mem_limit_mb>0` 的 `ulimit -v` 设备实测（仅单测覆盖前缀/钳制）；`VpathSession::resize` 动态窗口设备实测；失败/崩溃注入的宿主外部 SIGKILL 回收；chroot/postinst；独立复审与 E4 A/B。
- **已知缺口/风险**：`/proc/meminfo`、`/proc/sys/kernel/hostname`、`uname(2)` nodename 仍是宿主视图（`/etc/hostname` 与 env 已设为 `zhengdao`）；`/tmp` 仅真实目录+1777，未做生产 `tmpmanager` 的 fd/O_NOFOLLOW 加固与 7 天/256 MiB 有界清理；`rust/session` Android 进程组清理路径与本候选不同且未改共享文件；`zd_sv`/虚席预编 `.so`、`PROVENANCE`/`PINNED` 未改；x86_64 `zd_vpath_host` 未构建/未运行（仅 arm64 候选）；共享测试设备 rootfs 中的 Node24 为共享环境预置，干净环境复跑需重新准备。
- **基线证据缺口**：`proto/zd-sv=1ac9a88` 的作者之外独立复审可核验记录缺失（见 1.1），需在合流前补齐/确认。

## 8. 清洁回执与复现命令

### 8.1 清洁回执

- H1 后工作树状态：仅 H1 已提交的 11 个文件；H2 只新增本报告；最终 `git status --short --untracked-files=all` 为空（clean）。
- 未使用 `git checkout -- .`/`git reset --hard`，未触碰主 checkout 既有 WIP 或其他 worktree；未 push/merge/tag/冻结/删除分支或工作树。
- 测试临时目录 `tools/zd-sv/vpath-launch/z*` 与 `target/vpath-launch-test` 已清理，无 cargo/测试残留进程，无锁文件；设备已 `am force-stop com.example.zdsvprobe` 并复核 `NO_RESIDUAL`。
- 证据留存于仓库外 `%TEMP%`：`zd_vpath_p03_probe_20261230_4/`、`zd_vpath_p03_probe_run_4.log`、`zd_vpath_p03_evidence_20261230/`；未纳入仓库、未污染工作树。

### 8.2 可复现命令

```bash
cd /c/Users/guoli/AndroidStudioProjects/wt-zd-vpath-prod-launch
# 1) 纯规划库单测
(cd tools/zd-sv/vpath-launch && cargo test --offline --locked)
# 2) 静态门禁
bash tools/zd-sv/check-declarations.sh
bash -n tools/zd-sv/probe/build-probe.sh
bash -n tools/zd-sv/probe/run-probe.sh
bash -n tools/zd-sv/smoke-vpath-prod-launch.sh
python tools/check-security-gates.py
git diff --check
# 3) 官方 App 域探针（设备空闲、rootfs 已备 Node24/26；每次使用全新输出目录，约 4-6 分钟）
ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh /c/Users/guoli/AppData/Local/Temp/<fresh_out_dir>
```

- 构建工具链：`rustc/cargo 1.99.0`；NDK r27 `C:\Users\guoli\AppData\Local\Android\Sdk\ndk\27.2.12479018`；linker `aarch64-linux-android35-clang.cmd`；`RUSTFLAGS` 含 `-C link-arg=-Wl,-z,max-page-size=16384`。`run-probe.sh` 自动完成 `build-probe.sh`、部署、App 执行与 marker 校验。
