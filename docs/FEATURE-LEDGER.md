# 证道终端 · 功能台账

> 本仓自 2026-10-28 起**自己记账**（此前记在主仓私有台账里）。
> 原则：**公开、朴素、可查**——这里记的是"终端这个 App 有什么、没有什么、哪些决定了不做"。 **顶部阅读提示（2026-12-28 当前状态 · 契约冻结已完成）**：本地 `proto/zd-sv` 已从代码基线 `0d101b518f11b192dc44b9633917f520501a7dce`（`0d101b5`）经候选 `53291b2 → 0138ad6` 以 `--ff-only` 并入契约文档，**2026-12-28 完成契约冻结**；本次 docs-only 冻结记录提交见 `git log` 最新，本地 annotated tag `accept/20261228/zd-sv-contract` 指向该冻结记录提交（不 push）；旧 v1 冻结对象未动：代码 `0b849c0`＋文档 `baf7041`、冻结记录 `eb28de8`、tag `accept/20261228/zd-sv-prototype` 仍指向 `eb28de8`。
> 主仓只记"主仓的事"；终端的事以本表为准。 **第二批读数、门禁与下一步（2026-12-28）**：`tools/zd-sv/zd_sv.c` 与 `ba6f7b2` 逐字节一致（blob `97cab300d4e131caf66d72c435dc58928a748a18`，工作树 SHA-256 `bb0ed55514887a42d06695dcacc5d0b5f6ddcab7d2dcbf2b0480582a87c9d102`）；arm64 `libzd_sv.so` 101,384 B / SHA-256 `45ba0b8a4f6d55107b4666a08a21a88e47da9c7a86363417f46ea119e0decbf2`（4 个 LOAD `p_align=0x4000`）；x86_64 仅编译检查 5,840 B / `25c4e64c…0a9e2`；WP-3 已并入：`AT_RANDOM` 每次 exec 刷新（`getrandom`／非阻塞 `/dev/urandom`／混合降级，不阻塞、不使 exec 失败，16B 布局不变），execute 位检查覆盖 `execve`／`execveat`／`AT_EMPTY_PATH`（`faccessat2`，`ENOSYS` 时 `fstat` 位回退，不覆盖补组/ACL），缺 x 位 `-EACCES` 不执行；WP-4 已并入：guest `/proc/self/fd/<n>` 虚拟 readlink／reopen 视图（thread-self、own-pid、rootfs／普通 bind、`" (deleted)"` 后缀、socket/pipe/memfd 非路径字符串与 `-ENXIO` reopen 契约、内部 fd 900／关闭 fd `-ENOENT`），非规范等价路径（`.`／重复斜杠／尾随斜杠／dirfd 相对等 9 形态）统一回译，**任何落到 proc fd 项的 guest readlink 都虚拟回译，合法结果不得泄露宿主 rootfs／bind 前缀**，不可映射路径 fail-closed `-EACCES`，未合成 procfs／pid namespace、未扩大 `/proc` 白名单，`/proc/self/maps` 等共享视图仍只读；`EXEC_AT_RANDOM_FRESH_OK`、`EXEC_MODE_CHECK_OK`、`ZD_SV_PROC_FD_VIEW_OK`、`ZD_SV_PROC_FD_VARIANT_OK` 均为 `run-probe.sh` 硬门，缺任一即非 0，`POLICY_CHECKS=98`（66→98，新增 32 项变体断言）；canonical 探针 `%TEMP%\zd_batch2_wp4_variant_final\app_result.txt` 21,011 B / `2b32398691113e648d4674c2c7390e529bafbfa7cc9431c2ff1b004bbc78b15b`（完整日志 `%TEMP%\zd_batch2_wp4_variant_final\run-probe.log` 26,977 B / `5f101e00d26d92fa69b1572f919981003c7d4a149e2c2177dd65832c06e1fa39`，`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`、hotpath 1019／960、`POLICY_CHECKS=98`、PATHFUZZ 950／240／503／142／211、review4／5／6 全过）；修复前 `%TEMP%\zd_batch2_wp4_variant_pre\app_result.txt`（21,846 B / `2528e885…b3da`）与负例 `%TEMP%\zd_batch2_wp4_variant_neg\app_result.txt`（21,846 B / `a2859237…282df1`）各 15 项变体失败（`SMOKE_POLICY_EXIT=1`、`ALL_EXIT_OK=0`），证明测试有牙；`ZD_SV_DECLARATIONS_OK files=27`、`bash -n`、`git diff --check` 通过；`postinst` 仍 `SMOKE_INSTALL_POSTINST_UNVERIFIED`（条件项，不算通过）；未重跑四臂，性能证据仍属 `5ff69ab`；未做 WP-5、联网安装、rootfs 重建/签发、P1-C、16KB/x86_64 运行时、现代工具链完整矩阵；`AT_RANDOM` 降级分支未真机强制触发；仍不是安全沙箱，不能宣称可替换 proot；契约固化/冻结已于 2026-12-28 完成（见顶部阅读提示及 `docs/ZD-SV-CONTRACT.md`），后续才进入 vPTY 阶段。

## 一、现状（这个 App 是什么）

一个**只有终端**的 App：PTY ＋ rootfs 环境 ＋ 终端 UI。不含抱朴（对话/玄览/知识库），
不含法典与治理机制——那些在主仓 `zhengdao`。两仓**永不合并**。

- 包名：`com.example.zhengdao.term`
- 入口：`term/MainActivity`（落地页：授权 / 进终端 / 进工作台）
- 核心：`:app` ＋ `:terminal-core` ＋ 本仓内的 `:core` / `:native-core`（**已不再引用主仓 AAR，`libs/*.aar` 已退役**）；
  终端仿真 / PTY / proot / 探测 / rootfs 落盘 / 3D 渲染核心为 `rust/` 下自研 Rust crate
- 环境包：**本仓 Releases** `rootfs-13.8-2026.12.18`（**十件套**：base＋copyright＋manifest 各带 `.sha256`、
  `rootfs-index.json` 808B、`rootfs-index.json.sig` 88B，外加**增量补丁**
  `rootfs-patch-f29b58512d083c96-to-04c641b0f3ec4825.tar.zst` 59,568,025B ＋ `.sha256`；
  由 `.github/workflows/rootfs.yml` run #5 构建 → 签发 → 上传，App 侧公钥验签本机实测通过，见 `PROVENANCE.md` §8.4 改订三）
- CI：`ci.yml`（assembleDebug ＋ Kotlin/Rust 单测 ＋ JNI 交叉编译与描述符比对 ＋ `.so` 16KB 对齐门禁 ＋
  许可证门禁 ＋ aarch64 proot 行为集成测试）；`rootfs.yml`（手动触发：构建环境包 → 生成索引 → Ed25519 签发 → 上传 Release）

## 二、已做（有证据的）

| # | 事 | 版本/提交 | 证据 |
|---|---|---|---|
| 1 | 整仓拆出（PTY/proot/rootfs/终端 UI 全部搬离主仓） | 2026-10-27 起 | 主仓 `grep terminal` 零命中 |
| 2 | 依赖改为随仓 AAR（不再依赖主仓 `mavenLocal`） | — | CI 从红转绿（runner 无 `~/.m2`） |
| 3 | rootfs 环境包从主仓迁入本仓 Releases | `rootfs-13.7-2026.10.28` | 七件套齐＋sha256 校验一致 |
| 4 | 索引 URL 指回本仓（钉 tag，不跟 `latest`） | `1d57ee7` | `RootfsIndex.URL` |
| 5 | **索引 Ed25519 验签接上电（fail-closed）** | PR #2 | 每个源各验各的；坏签名/无签名/格式坏三态分开 |
| 6 | 索引签名工具 `tools/sign-rootfs-index.py --verify` | PR #2 | 发布后可自查 |
| 7 | 文档死链收尾（mavenLocal/PROVENANCE/README/KDoc） | PR #1 | — |
| 8 | CI 只在 push main / PR / 手动时触发（特性分支不跑） | — | 已踩过一次坑：分支"绿"其实没跑 |
| 9 | **安装提速 T1**：下载后不再重复整包哈希（完整性交给 Rust 解包内那一遍流式 sha256）；Rust 不可用／流水线失败**明确失败并留 `FALLBACK_REFUSED`**，不再静默回退 Java 慢路径 | `perf/install-verify-t1` → main（2026-10-29 验收入口见 `docs/验收-终端1-2026-10-29.md`） | 分支内 65 套件／503 例／0 失败＋六条负例逐条改红后还原；合入 main 后复跑 69 套件／533 例／0 失败 |
| 10 | **proot 启动恢复**：`useLegacyPackaging=true`——安装时 .so 真解压进 nativeLibraryDir（0.1.3 起默认 `extractNativeLibs=false`，proot `execve` 找不到 `libproot.so`，会话一直落系统 shell） | 0.1.4 `0f12c97` | 真机：`lib/arm64/` 出现 8 个带执行位 .so、启动决策 proot=true；构建侧：merged manifest `extractNativeLibs="true"`、APK 内 8 个 .so 压缩存储 |
| 11 | **回退会话不再自动重装**：环境标记在就提前返回＋`autoInstallTried` 一次性 CAS，断开「装完 → 回退 → 又装」死循环（2026-10-29 真机 5 秒一轮、连装十余次） | 0.1.5 `731743b` | 门禁 `TerminalAutoInstallGateTest` 2 例；删掉提前返回即红（2026-10-29 蓝总管复验，按原字节还原 sha256 一致） |
| 12 | **Termux 依赖清零 ＋ 核心 Rust 化**：移除 Termux 四件套与 `libs/*.aar`，仿真（`zd_vt`）/PTY/proot（`zd_proot`）/探测/核心 ops（含 rootfs 落盘、Ed25519 验签、zstd 解包）落自研 Rust；`zd/terminal/**` 纯算法重写为第一方 Kotlin | v0.1.11 `e18be55` → v0.1.12 `6baf92a` | 仓内无 Termux 衍生源码/二进制（`PROVENANCE.md` §0）；CI 的 JNI 描述符比对 63 项一致 |
| 13 | **rootfs 13.8 发布链在本仓重建并闭合**：`rootfs/build-rootfs.sh` 造 13.8 → `tools/rootfs-manifest.py` 出清单 → `tools/sign-rootfs-index.py` 用纯标准库 Ed25519 签发 → `.github/workflows/rootfs.yml` 一键跑完并传 Release；索引 URL 与 App 常量都改指本仓 tag | `rootfs-13.8-2026.12.18`（run #5 success，2026-12-18T03:46:22Z） | 十件套资产＋GitHub API digest 对账；本机取回索引 808B 用 APK 内置公钥验签 **VERIFY = True**（`PROVENANCE.md` §8.4 改订三） |
| 14 | **RootfsDelta 增量更新接通**：索引带 `patch{from,url,sha256,size}`，只补差异文件（约 59.5 MB，而非重下 200 MB）；Rust 侧对账 sha256，不符硬失败 | 0.1.12 `71bfd62` | 专项测试矩阵（含 PRoot 动态页大小）；资产已在 Release 上，**真机端到端已复测通过**（2026-12-18，见 §三 T4） |
| 15 | **通用工作台五页签**（任务 / 环境 / 文件·服务 / 3D / Agent）＋ 终端体验修复（英文键盘联想、Hermes `python3` 符号链接、后台保活与 /proc 轮询按生命周期收口） | 0.1.13–0.1.14 | `WorkbenchScreen.kt`；软链接边界用 `canonicalFile` 判定；后续 Agent 页由文档页替换、3D 页于 2026-12-22 撤下（见 T14 / T15） |
| 16 | **3D 工作台**：自研 `rust/scene3d`（wgpu ＋ 第一方数学与极简 GLB 解析，**不用 glam/gltf/serde、不用 egui**）——程序化人体换装、Loop 细分、XPBD 布料、Cook-Torrance PBR ＋ 程序化 IBL ＋ 阴影 ＋ SSS ＋ ACES/FXAA，三档（高模/LOD/经典）带面数与耗时读数 | 0.1.15 `0bc8051` → 0.1.16 | 纯逻辑 25 项测试；真机 90138 面、单帧 7.5–11.7 ms（`docs/验收-3D工作台-2026-12-18.md`） |
| 17 | **按四轮外部审查做安全与健壮加固**：glTF 路径/预算（预估前移、GLB 长度自洽）、GPU 适配器降级、SAF 导入限流＋原子落盘、预览三缓冲、四视图产物可回滚、危险命令文案改为「粗略提示」 | `acc4d4d` `bb9d27c` `b6b5924` | CI #115/#116/#117 全绿；真机 140 次拖动 ×3 轮：448 帧、Janky 0.22%、内存收敛 181→182 MB |

## 三、事项台账（在做 / 待验收 / 已收口）

| # | 事 | 状态 | 备注 |
|---|---|---|---|
| T1 | **安装提速**：去掉下载后重复的全量 sha；Rust 不可用时**明确失败、不静默回退 Java 解压** | ✅ 已合并（2026-10-29 验收，见 `docs/验收-终端1-2026-10-29.md`）：分支内 65 套件／503 例／0 失败／0 错误／5 跳过；合入 main 后 69 套件／533 例／0 失败；六条负例逐条改红后还原 | 用户 2026-10-28：「原先 rust 解压超级快，回退了超级慢」。**实测校正**：机上 0.1.3 那个包里 Rust 是活的（`.so` 在包内、16KB 对齐、JNI 符号齐），所以那个包上并没有发生过回退；省掉的那遍哈希，拿设备上 200,223,802B 的缓存包量是 0.23s（shell 侧 toybox `sha256sum`）／纯读盘 0.17s ⇒ 「总时长降 ≥30%」在这条口径上做不到，要再快只能动解包本身（Rust 源，本批不许改）。真机三项读数与「改一字节被 ShaMismatch 拦下」还欠一次授权的设备跑 |
| T2 | **补设置页**（字体/重装/清缓存/镜像源/关于） | ✅ 已做并合入（266，`b206160`；报告 `docs/设置页-2026-10-28.md`） | 66 套件／517 例／0 失败；真机三处未拍满（清缓存读数／改字号生效／按下确认重装），复验步骤见报告 §4.4 |
| T3 | 索引验签的**真机实证**（改一字节被拒／删 `.sig` 被拒／正确通过） | 待授权（并入终端1 欠账：T1 设备读数／0.1.5 回退复验） | 原写「与 T1 同一条路，顺手验」——T1 做完发现**顺不了**：改缓存包那一字节会先被「缓存命中检查」那遍 `verifySha256`（`TerminalActivity.kt:1916`）挡下并触发重下，重下完的是好包 ⇒ Rust 解包内那遍 `ShaMismatch` 永远轮不到；走「本地包」入口也一样（`:1856` 先校验）。要让 `ShaMismatch` 真开口，得有个直接调 `CoreNative.extract(改过的包, 目标目录, 索引 sha)` 的探针（本仓没有 androidTest 源集），或者用另一个 `applicationIdSuffix` 的探针包（不碰她机上那个安装） |
| T4 | **rootfs 增量更新的真机端到端**：装机后走 `RootfsDelta` 打补丁到 13.8，验 `etc/zhengdao-rootfs.info` 的 distro 真的翻过来 | ✅ **已复测通过**（2026-12-18 21:22 真机 HONOR PGT-AN10） | 终端标题栏显示 `证道 - Debian 13.8`，会话首屏有 `[环境] 增量更新完成！`；13.8 发布链与设备侧增量安装两侧对上。残留：sha256 不符时的硬失败路径仍未真机验证（见 T3 同理，正常链路上轮不到） |
| T5 | 3D 工作台后续（正交相机、角色参数读档、Mali/PowerVR 兼容矩阵、长时发热曲线） | ❄️ **冻结**（用户 2026-12-18：「3D 的事以后再说」） | 缺口清单见 `docs/验收-3D工作台-2026-12-18.md` §五；工作台入口已于 2026-12-22 撤下（T15），仅保留冻结代码与资产；解冻前不再往 3D 加功能 |
| T6 | **覆盖安装后首次开终端会失败一次**：屏幕报 `error creating /tmp/tmux-0/default (No such file or directory)` 后 `[Process completed - press Enter]`，再开一次即正常 | ✅ **已修**（2026-12-18 23:24 真机复验：`install -r` + `force-stop` 冷启动 ×5 轮全部一次成功） | 根因**不是** /tmp 目录没建：`zd_proot` 的 seccomp-SIGSYS 模拟路径（Android App 域会把 `set_robust_list` 等拦成 SIGSYS）模拟完没把该线程的 `in_syscall` 复位；seccomp TRAP 本就不产生 syscall-exit 停，于是该线程的下一次 syscall-entry 被当成 exit，此后整条线程“进/出”全错位——路径翻译在入口不再生效，tmux server 的 `bind()` 把未翻译的 `/tmp/tmux-0/default` 交给内核 → ENOENT。修前复现率约五成（冷启动后第一次常败、重开即好）。修复：`rust/proot/src/tracer.rs` SIGSYS 模拟成功后 `in_syscall=false`、`action=None`（随 `libzd_proot.so` 重建，`ProotBinaries.PINNED`/`PROVENANCE.md` 同步） |
| T7 | **hermes 报 `Error: Gateway inaccessible: unsafe_control_peer`** | ✅ **已修**（2026-12-18 23:29 真机复验通过） | 根因：`-0` 伪 root 下 guest `os.getuid()==0`，而 `getsockopt(SO_PEERCRED)` 内核回的是宿主 uid（10240），hermes gateway 客户端按 uid 校验对端即判 `unsafe_control_peer`。修复：`rust/proot/src/tracer.rs` 拦截 `getsockopt(SOL_SOCKET, SO_PEERCRED)`（arm64 nr 209），退出时把 `struct ucred` 的 uid/gid 改写为 0（pid 保留）。真机：对活的 `/root/.hermes/gateway.sock` 取 `SO_PEERCRED` → peer uid=0 / gid=0；`hermes gateway status` → `✓ Gateway is running (PID 4052)` rc=0；裸 `hermes` 输出里 `unsafe_control_peer` / `Gateway inaccessible` 计数均为 0（TUI 正常起，探针 20s 超时主动打断） |
| T8 | **两轮静态审查 23 项加固**（proot 12 + ptrace/probe 11）：scratch 槽位独占、ET_EXEC 映射不覆盖、ELF/栈/地址算术防溢出、vm_write 清 errno、正反向 tie-break 互逆、翻译失败 fail-closed、argv 超限报 E2BIG、dirfd 越界收紧、父/子状态与 tgid 兜底、probe 的 syscall-info 探测与位图、入口字节安全、auxv/随机数等 | ✅ **已修并验证**（2026-12-18 23:5x） | **A 真错**：① 槽位按 `tid&255` 改 `pick_free_slot` 独占分配（256 满回 EAGAIN，不覆盖）；② ET_EXEC 改 `MAP_FIXED_NOREPLACE`+落点复核，ET_DYN 仅在自己预约区间 `MAP_FIXED`；③ `p_vaddr+p_memsz`/对齐 checked，`p_filesz>p_memsz` 在 elf 解析即拒；④ `StackBuilder` 带 `floor` 越界返回 Err（loader 退 127），`getrandom` 失败不再用时间戳兜底；⑤ `vm_write` PEEK 前补 `clear_errno`。**B**：正反向等长 tie-break 统一按“后登记者胜”；所有 `set_regs` 失败与翻译失败改 `skip_syscall`+`Override(-errno)`（含 execve 改写出错）；`read_argv` 超 1024 报 E2BIG；dirfd 指映射外路径改 `EXDEV`。**C**：`kill_on_exit` 注释写明 EXITKILL 恒开只管正常退出；缺状态时从 `/proc/<pid>` 反查 tgid/cwd；`PTRACE_EVENT_CLONE` tgid 重试、仍失败按 clone 入口记下的 `CLONE_THREAD` 位区分线程/进程；**且若子线程的初始 SIGSTOP/首个 syscall-stop 先于父的 PTRACE_EVENT_* 到达，不再用父状态覆盖子已有状态**（真机线程压测 9/400 `err:2` ENOENT 的根因：父事件后到把子在途的 `in_syscall` 冲回 false，整条线程进出错位，open 不再翻译落宿主 → ENOENT）；`vm_*`/`read_cstring` 的 `addr+len` 全 checked；scratch 缺失回 ENOMEM、槽满回 EAGAIN 不再借 ENOENT。**D**：probe `ptrace_sysinfo` 改为 SEIZE(TRACESYSGOOD)→INTERRUPT→SYSCALL→syscall-stop 再 `GET_SYSCALL_INFO`（真机 selftest 由 0 变 1：`ptrace_sysinfo=1`）；位图加 `BIT_PROBE_OK` 区分“没跑成”；子进程用 libc `__errno` 不走 std；seccomp BPF 先校验 `AUDIT_ARCH_*`；新增 4 个纯逻辑单测 + 修正 ZdProbeGateTest 注释。**E**：`-r/-w/-b` 与 Rootfs 全程字节（`Rootfs::new_bytes`）；删除 6 个死 str API；auxv 用具名常量并透传 `AT_SYSINFO_EHDR`；`-b` 只在“`:` 后跟 `/`”时拆 host/guest。验证：proot 主机单测 15 例 + 入口 3 例全过；zd_proot 交叉编译 0 新警告；probe selftest 真机 6 项全 1；真机线程压测 15 轮×40 线程×50 次 open（30000 次）bad=0；300 线程同时占槽 ok=255 / EAGAIN(11)=45、释放后复用 bad=0；`hermes gateway status` 真机 ✓ running；libzd_proot.so 681056B `d75862db…5c68`、libzd_jni.so 6901960B `9cd6ec6f…ce9e`（指纹与源码一致）。**未覆盖**：`tracer.rs`/`loader.rs`/`linux.rs` 的 aarch64 行为只有真机端到端与 selftest 实测，Linux CI 未加 ptrace 行为测试；scratch 38/136MiB 只是虚拟地址空间，RSS 未实测 |
| T9 | **第二轮静态审查 16 项加固**（core/vt/pty/scene3d）：硬链 linkname 路径穿越、等待状态误报 0、宿主 PATH 回退、`chdir` 失败继续 exec、rename 降级丢硬链/mtime、sha 写盘失败不抛、越界软链静默占位、fork 后 fd 解析溢出、`sub_mod` 下溢、解析器 `unreachable!`、winsize 钳制不一致、tmp 删除竞态、`wait_path_gone` 超时不报错、双读取舍、gltf 上限注释 | ✅ **已修并验证**（2026-12-19） | **A 真错**：① `extract.rs` 新增 `resolve_hardlink_source`：硬链 linkname 按 tar 规范相对归档根解释并词法归一，拒绝空/等于根/出树，不再复用软链（链接所在目录为基）的 `link_stays_inside`；两阶段都只认归一后源路径；② `cleanup_partial` 文档写明调用方须持安装锁（Kotlin `RootfsInstaller.cleanupPartial` 用进程内 CAS 锁保证）。**B**：`wait_for` 在 `waitpid==-1`（非 EINTR）等失败时返回 `WAIT_FAILED=i32::MIN`，Kotlin 显示 `(wait failed)`；`env_path` 删宿主 PATH 回退；子进程 `chdir` 失败写 stderr 后 `_exit(1)`；`copy_tree_inner` 保留 mtime/atime 并在 Unix 按 `(dev,ino)` 用硬链复刻多硬链（symlink mtime 仍未保留）；`write_last_archive_sha` 改 `Result<bool, InstallError>`，JNI 抛 RuntimeException、Kotlin 记录告警不判安装失败；越界软链改全平台整包 `BadArchive`，不再空文件占位。**C**：`parse_fd_name` 改 checked 运算防 fork 后 panic；删冗余判断；`winsize::encode` 四项统一 `max(0)`；`ed25519::sub_mod` 改归约后比较相减，任意大数不下溢；vt parser 不可达分支改 `debug_assert!` 并忽略；`wait_path_gone` 超时改返回 `AlreadyExists` 错误。**D**：D1 保留“先哈希再解压”双读（安全优先，不改成边解边删树）；D2 仅补注释并真机 NDK 探针 `zd_mem192` 实测 192MiB 分配+触页成功（非 gltf 满载峰值）。验证：Linux VM `core` 99/99、`pty` 11/11（含 wait_for 已回收子进程、无 PATH 不借宿主、chdir 失败退出 1、fd 名溢出拒绝）、`vt` 86/86、`scene3d` 25/25；Windows Gradle `:terminal-core:testDebugUnitTest :app:testDebugUnitTest --rerun-tasks --offline` 73 套件/623 例/0 失败/0 错误/7 跳过；`zdjni` Android release 交叉编译通过，`libzd_jni.so` 6911912B `1ce2d202…54b3`（`PROVENANCE.md` 已同步）；`assembleRelease` 成功，APK 9222943B 真机 `install -r` 冷启动打开终端成功（4 个 zd_proot），真机 `zd_pty_selftest` 退出码 7/-15 通过。**未覆盖**：gltf 192MiB 仅分配探针、非完整解析峰值；B4 软链 mtime 未保留；真机未单独跑安装器硬链/mtime 落盘用例 |
| T10 | **第三轮静态审查 14 项加固**（core/zdjni/vt 边界）：storageaudit JSON 递归无深度上限、JNI 字符串数组按不可信 len 预分配、docx.extract_b64 无输入上限、进度回调一次失败永久熔断且每次 find_class、host_file_for_guest 未校验 `..`、guard 拦 panic 后对象半更新、`to_string_lossy` 字节安全、docx 每行 Vec<char> 放大与 unwrap、句柄表同线程重入死锁、kb scan_raw 截断标志与目录栈无上限 | ✅ **已修并验证**（2026-12-19） | **A**：storageaudit::Parser 加 depth 计数与 `>32` 拒绝（与 ops.rs 同口径，10 万层嵌套快速返回 None 不爆栈）。**B**：`read_string_array` 初始预分配封顶 4096（不再按 jint 直接分配）；`docx.extract_b64` 加 64MB base64 输入上限＋40MB 解码输出上限，预分配同时受两上限约束；进度回调失败后改 2s 冷却的半开重试（成功即恢复），`ZdJni` 类用 `Mutex<Option<GlobalRef>>` 缓存，不再每次 find_class；`host_file_for_guest` 改 `Option`：只接受 `/root` 或 `/root/...` 且逐段拒 `..`/NUL，不合法跳过该安装目录清理判断；`HandleTable::with` 捕获闭包 panic 后先把句柄从表摘除再继续 unwind，后续访问得到无效句柄而非半更新对象，`guard()` 注释说明不做事务回滚。**C**：JNI 字符串统一改 `String::from(JavaStr)`（按 CESU-8 正确还原补充平面字符，孤立代理项仍只能 U+FFFD；Java String 无法表达非法路径字节属接口固有限制）；docx `normalize` 改流式折叠不再每行 `Vec<char>`；去掉 `unescape_xml` 的 `unwrap`；`HandleTable` 用线程局部活动集检测同线程同 ID 重入并返回 None（不再死锁）；kb `scan_raw_with_limits` 在文件数/目录数上限触发时一律置 `truncated`（含 0 上限边界），新增 `MAX_SCAN_DIRS=10000` 同时限制访问目录数与待访问栈（`count_raw` 同步）。验证：Linux VM `core` 103/103、`zdjni` handles 6/6（含重入、panic 失效、并发）；Android release 交叉编译通过；`libzd_jni.so` 6940632B `186e6e29…8bea`，内嵌源码指纹 `4dd3b43c…5e9d` 与当前源码算得一致，`PROVENANCE.md` 已同步；Gradle 73 套件/623 例/0 失败/0 错误/7 跳过；`assembleRelease` 成功，APK 9228643B 真机 `install -r` 冷启动打开终端成功（4 个 zd_proot，无 FATAL）。**未覆盖**：`jni_support`/`callback` 为 Android-only，其单元测试未在真机执行，仅靠交叉编译与设备冒烟；进度回调半开恢复与类缓存未做真机故障注入；JNI 非法字节路径的固有损失未改变 |
| T11 | **ChatGPT 审查 7 项加固**（3 P1 + 4 P2）：proot syscall 替换失败 fail-closed；HandleTable panic 失效与等待线程隔离；gltf 外部 buffer TOCTOU/预算；JNI 数组/字符串/字节数组总预算；3D 工作台 Bitmap 所有权；PRoot scratch 握手解耦 `/proc` 与 VMA 命名；RootFS 复制/解包文件语义能力矩阵 | ✅ **已修并验证**（2026-12-19） | **P1-01**：`tracer.rs` 新增 `TaskState.fatal` / `apply_skip_result` / `override_ret`，所有 syscall 替换（getuid/getresuid/setuid/fchown/chroot/getcwd/readlink 等）失败置 fatal 且不 resume，事件循环 `kill_fatal_task` 杀整个线程组后正常收尸；新增 `syscall_rewrite_failure_is_fail_closed_not_override` 单测。**P1-02**：`handles.rs` 槽位改 `HandleSlot { valid: AtomicBool, value: Mutex<Option<T>> }`，闭包 panic 持锁置无效并摘除表项、锁外析构再 unwind；`remove/clear` 先置 invalid，等待线程拿旧 Arc 获锁后见失效返回 None；新增等待线程失效与 remove 延后析构测试。**P1-03**：`gltf_min.rs` 引入 `BufSource/PlannedBuffer`、`plan_buffers` + `read_planned_buffers`，预扫描即打开稳定文件句柄（`O_NOFOLLOW`、metadata 校验），单块 >64MiB 或累计 >192MiB 读取前拒绝，读取按同一句柄 `take(limit+1)` 限长并核对“单块上限”；新增 7 测试（替换路径仍读旧句柄、符号链接越界、sparse 超限、累计超限等）。**P2-01**：新增 `zdjni/budgets.rs`（4096 数组元素 / 1MiB 字符串 / 8MiB 数组总量 / 64MiB 字节数组），`read_string_array` 三层预算、新增 `read_byte_array`，`nativeSha256Hex`/`nativeVerifyEd25519` 改用之；4 个预算单测。**P2-02**：`Scene3DWorkbench` 移除三缓冲复用，每帧新分配独立 Bitmap 写后交 Compose，`snapshot` 只读 copy，旧帧由 GC 回收。**P2-03**：`loader.rs` `create_scratch` 命名/maps 失败降级 warn 不再阻断，握手改为 `prctl(ZD_LOADER_MAGIC, scratch_addr)` 传址；`tracer.rs` 删除 `find_scratch`，`ensure_slot` 读 `st.scratch`，握手时校验非 0 且页对齐。真机冷启动发现并修掉一个竞态回归：fork 子进程初始 SIGSTOP/首个 syscall-stop 早于父 `PTRACE_EVENT_FORK` 时 `task_from_proc` 丢 scratch 导致首屏 `cat` 报 `Cannot allocate memory`，新增 `adopt_clone_state`（按 tgid/ppid 继承 scratch、槽位与共享 cwd）并在已有子状态分支补继承，复验首屏横幅与提示符正常、无报错。**P2-04**：`core/extract.rs` + `install.rs` 新增 `SemanticsReport`（软/硬链、权限、时间戳保留/降级、特殊文件计数及 `to_json`），extract 建档回读校验 mode/mtime、Unix 软链失败整包 `BadArchive`、硬链优先 `hard_link` 失败回退 copy 并记账、FIFO/设备跳过计数；install `SwapOutcome` 增加 `used_copy_fallback/copy_semantics`，`copy_tree` 返回语义报告并逐项校验，JNI extract/nativeSwap JSON 输出对应字段；core 新增端到端断言。验证：Linux VM `core` 104/104、`zdjni` 17/17、`scene3d` 32/32；Windows Android release 交叉编译 `zdjni`/`proot` 通过；Gradle 单测 73 套件/623 例/0 失败/0 错误/7 跳过；`assembleRelease` 成功，APK 9237291B 真机 `install -r` 冷启动开终端横幅/提示符正常（4 个 zd_proot，无 FATAL），`ls`/`cat /etc/hostname` 实测正常；`libzd_jni.so` 6952984B `66404447…5cca`、`libzd_proot.so` 685664B `585c5b63…4e1e`，`PROVENANCE.md`/`ProotBinaries.PINNED` 已同步。**未覆盖**：proot aarch64 单测未在 Android 真机执行（仅交叉编译+真机端到端）；P1-01 故障注入仅单测；P2-03 无 `/proc`/无 VMA 命名环境未实测降级；3D 工作台新帧快照未做真机连续渲染/切后台视觉验收；`jni_support`/`core_api` Android-only 单测未在 host 跑 |

| T12 | **proot `--link2symlink` 硬链降级修复**（Hermes `update` 永久报已有更新运行中） | ✅ **已修并真机验证**（2026-12-19） | 根因：Android SELinux 拒绝 `linkat` 后，旧降级把硬链接做成指向源路径的软链并返回成功；Hermes `_publish_exclusive` 先 `os.link(tmp, marker)` 再 `finally: tmp.unlink()`，软链目标被删后留下悬空 marker，后续 update 永远判定已有更新（`started 0s ago`）。修复：`rust/proot/src/tracer.rs` 的 `Action::LinkFallback` 记录翻译后的宿主源路径，普通文件改为 O_EXCL 独立复制并保留权限位（目标已存在按硬链语义 EEXIST），源为符号链接则按原目标重建；新增 2 个单测。验证：Linux VM proot 17+3 测试全过；NDK r27 重建 `libzd_proot.so` 698392B `dc5bafa4…fd72`，`PROVENANCE.md`/`ProotBinaries.PINNED` 已同步；release APK `install -r` 真机冷启动正常；新 proot 下 `ln /tmp/ln_a /tmp/ln_b` 生成普通文件；删除旧悬空 marker 后 `hermes update` 正常进入 Pre-update snapshot / Update channel / Fetching updates，不再报锁。**未覆盖**：更新最终网络拉取完成结果受手机网络影响未单独确认；旧 proot 下递归 `find/grep` 偶发 EXDEV 已排入 §六 P0 第 8 项（CI aarch64 ptrace 覆盖排入 P0 第 9 项） |
| T13 | **Rust 运行时收口**：ProotLauncher + 环境初始化 + rootfs 全流程进 Rust runtime，Kotlin 只留 Compose UI + Android 薄壳 | ✅ **已完成（2026-12-21）**（阶段 0–4：`a694ad3`→`5e793ee`，含 `196d7e6`/`26507a2` 等） | 独立技术债，不改 P0–P5 已完成主体与 §6.5 验收欠账；按阶段 0→1→2→3 逐段合入、每段可独立回滚；**零新增第三方依赖/许可证** |
| T14 | **工作台「文档」页签**：替换原 Agent 页签；`txt` / `md`（UTF-8 only）分页阅读 + 编辑 + 保存到 sdcard，功能稍微齐全（查找替换、字号、状态栏、记住位置等）；并向终端里的 Agent 暴露文档能力 | ✅ **已完成（2026-12-21）**（`a558064`、`c5dc944`、`6e1d693`） | 排在 T13 之后，独立小条目；零新增第三方依赖/许可证；不做编码转换/Markdown 渲染/Office/IDE；终端 Agent 走同 App 内 Unix socket + guest CLI 桥，不监听网络；MCP 只在以后确有需要时加薄适配层 |
| T15 | **工作台撤下「3D」页签**：工作台保留四页签（任务 / 环境 / 文件·服务 / 文档），不再补画板或硬凑第五页签 | ✅ **已完成（2026-12-22）**（见 §6.12） | 用户 2026-12-22 定：3D 不实用、Agent 已收口管家；`Scene3DWorkbench` 与 `rust/scene3d` 继续冻结保留，仅撤下工作台入口，不删资产、不动 Rust/JNI；零新增第三方依赖/许可证 |
| T16 | **Hermes Agent 自维护离线 CLI 包并切 direct 渠道**：本仓 Release 发布 v1.0.8 linux-arm64 离线包，签名清单与 App 出厂兜底切 direct，整包安装/启动/卸载真机闭环 | ✅ **已完成（2026-12-22）**（`36ba676`、`82fd723`、`9e39a74`、`1abb790`；详见 §6.15） | 文件级增量更新与失败回退按用户 2026-12-22 口径暂缓，等上游发新稳定版后另开项；现有 direct 首版只支持整包更新 |
| T17 | **第一方代码许可证收至最紧并随 APK 打包**：全仓第一方改为专有 / 保留所有权利，补 CLA，APK 内置 `assets/licenses/LICENSE.txt` 并在设置页首位展示 | ✅ **已完成（2026-12-22）**（`18e191d`；见 §6.16） | 零新增第三方依赖/许可证；第三方许可证与历史 GPL 版本说明保留；不写针对特定公司的自定义限制条款；随包副本与根 `LICENSE` SHA-256 一致 |
| T18 | **Node/npm/npx 启动 SIGSEGV 修复与 vt 强壮化**：`rust/proot/src/loader.rs` 初始栈改为按 `argv[0]..argv[argc-1]` 地址递增连续布局（与内核 `execve` 一致），修复 libuv `uv_setup_args()` 计算 `process.title` 容量下溢触发 `memset` 写穿；`proot-integration-test.sh` 加 argv 布局/libuv 容量回归夹具，`rust/vt` 加全 CSI 终止字节与伪随机字节流不 panic 测试 | ✅ **已修并真机验证（2026-12-22）** | 真机 `npm -v` / `npx --version` 输出 `11.21.3`，Node 24 + npm 10.9.2 与 Node 26 的 `process.title='npm'` 均正常；`rust/vt` 90 passed、`rust/proot` 20+3 passed、Kotlin 单测与全部静态门禁通过；`libzd_proot.so` / `libzd_jni.so` 已同步哈希并更新 `PROVENANCE.md`，未改版本号、未发版 |
| T19 | **Hermes proot 环境实测修复**：取消 `/root/.npm`、`/root/.cache/pip` 到 Android MediaProvider FUSE 的 bind；启动时在 rootfs 私有盘建 1777 的 `run/zd-shm` 并 bind 到 `/dev/shm`；`http.lowSpeedTime` 30→120；`rootfs/build-rootfs.sh` 增装 `python3-pip`/`python3-venv`/`jq`/`unzip`（不含 tmux） | ✅ **App 层已修并真机验证（2026-12-22）；rootfs 包待下次重建/签发** | VM `rust/core` 316 passed / 3 ignored + 5 integration passed、`rust/proot` 24+3 passed；Gradle 单测 BUILD SUCCESSFUL；release APK 真机启动参数已无 npm/pip bind 且出现 `rootfs/run/zd-shm:/dev/shm`，guest 实测 `/dev/shm` 1777、`multiprocessing.Lock`/`SharedMemory`/`Pool` 全通过、`/root/.npm` 为 f2fs、`http.lowSpeedTime=120`；FUSE symlink/flock/chmod 属 Android 系统限制不做假模拟，`/dev` readdir 与 ptrace 属 Android 沙箱不做放宽；未改版本号、未发版 |
| T20 | **UI/UX 统一紧凑化**：收紧全局字阶、圆角、卡片内边距与模块间距；新增 `ZdCompactButton` 把「删除/恢复默认/刷新/操作」等裸文字操作统一包进有边界的按钮；设置页主题卡/按钮/语言三项并排与「关于」前置，工作台页签/文件行/操作弹窗同步压缩，文档最近打开补可见删除按钮 | ✅ **已完成并真机验证（2026-12-22）**（`39ec55a`；见 §6.18） | 10 个 Kotlin 文件，零新增依赖、无 Rust/`.so` 变化；本地 `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` 通过；release APK 覆盖安装 PGT-AN10 验证入口/中英文设置页/工作台文件页与删除弹窗；CI `build` + `proot-integration-arm64` 均 success；未改版本号、未发版 |
| T21 | **rootfs 开箱工具链补齐**：在 `python3-pip`/`python3-venv` 基础上预装 C/C++ 构建（`build-essential`/`pkg-config`/`python3-dev`/`libssl-dev`/`libffi-dev`/`zlib1g-dev`）、`openssh-client`/`rsync`、`zip`/`bzip2`/`tree`/`file`/`nano` 与 DNS/网络诊断工具（`bind9-dnsutils`/`netcat-openbsd`/`iputils-ping`）；构建末尾逐项断言并加 gcc 冒烟；包体积门禁调至 300MB（仍不含 tmux） | 🔜 **脚本与文案已更新（2026-12-22），待下次重建/签发 rootfs 生效** | 已核对 Debian trixie arm64 包索引全部包名存在，按包体估算新增约 70–80MB；`git diff --check` 通过；无 Rust/`.so` 变化、不改版本号、不发版 |
| T22 | **运行时保真度与稳定性加固**：PRoot guest 身份（`hostname=zhengdao`、合成 `/proc/meminfo` 预算、`uname`/`sethostname`/`setdomainname`、`zdcap`）+ inotify 别名事件 + 软硬链能力探测；PTY leader 退出后同组后台回收、真实 `Ctrl+C`/`jobs` 作业控制回归与 200 轮 soak；VT 多码点 grapheme（ZWJ/肤色/RI/键帽）与回滚单元格预算 + fuzz；Kotlin painter 同步宽字符消费 | ✅ **已完成并真机验证（2026-12-22），未发版**（见 §6.20） | VM `core` 319 passed / 3 ignored、`session` 24 + soak 2 + ignored 1、`proot` 24+3；Windows `vt` 94 passed；静态门禁通过；NDK r27 重建 `libzd_jni.so` 13,962,816 B / `efc7788a…211d`、`libzd_proot.so` 702,216 B / `e71da66e…8ed1`（16KB 对齐），`ProotBinaries.PINNED`/`PROVENANCE.md` 已同步；PGT-AN10 真机实测提示符 `root@zhengdao`、`zdcap` 通过、`Ctrl+C` RC:130、`sleep 30 &`/`jobs`/`kill %1` 通过；未改版本号、不发版 |

| T23 | **内嵌 GUI 显示宿主（单应用全屏）**：单 APK 单 SurfaceView + 单 compositor + 单 GUI 进程组；Agent 页签启动 AppImage/.deb GUI，关闭回终端；动态已安装清单 + 事务式安装；ACP 原生会话入口下线 | 🔜 **方案定案，未实现**（2026-12-23，见 §七） | 用户定：不做桌面 / 多窗口 / 平铺 / 多显示器 / 多任务 / 标题栏拖拽；只支持 1 个 GUI 会话；AppImage/.deb 从管家 Agent 页签启动；安装成功删原包、失败保留；手机按 1–2 个 Agent 设计，每个约 0.5–2GB；优先零新增第三方依赖，Rust 边界与 unsafe 按 §7.9 执行 |
| T24 | **终端快捷键条语义修复**：方向键/Home/End 跟随 DECCKM，粘滞 Ctrl/Shift/Alt 作用于特殊键并一次消费（SHIFT 不再残留大写锁定）；快捷键条特殊键与硬件键盘共用映射入口 | ✅ **已完成并真机验证（2026-12-23，`6ad781a`）** | 见 §6.24；单测、release 构建与 CI 均通过；未改版本号、未发版。~~已知未修：快捷键条编辑/补全不同步 `inputLine`，见 §6.5 E1~~（已由 T25 修复） |
| T25 | **E1 高危确认命令行缓冲同步 + E2 SAF 本地包信任门**：高危确认改为从终端屏幕提取提示符后的当前命令行（覆盖快捷键条方向键/Home/End/DEL/TAB 补全与硬件 Ctrl 编辑）；SAF 自选包校验、归一临时包与缓存替换，走 `IndexTrust.gateForLocal` + SHA256 后才安装 | ✅ **已完成（2026-12-23，`d3cfa91`）** | 见 §6.25；单测与 release 构建通过；E1 在 PGT-AN10 真机验证 HOME+DEL 与 TAB 补全后弹窗均显示实际命令 `shutdown`；E2 由代码门禁与既有 Rust gate 单测覆盖，未清数据走首次安装 SAF UI |
| T26 | **危险命令对话框主题化与按钮统一**：`ShellTokens` 新增 8 个对话框配色令牌并补齐经典/琥珀/复古绿/日光/苹果/跟随系统（含系统暗色）；危险命令确认框改用主题对话框底色、代码块、危险主按钮「仍然执行」与描边取消按钮「取消」，终端页其余弹窗同步收进紧凑按钮 | ✅ **已完成并真机验证（2026-12-23，`ba03322`）** | 见 §6.26；仅 Kotlin 改动，零新增依赖，无 Rust/`.so` 变化；本地单测、release 构建、CI 与 PGT-AN10 真机验收（跟随系统浅色 / 琥珀暗色 / 苹果浅色）通过；未改版本号、未发版 |
| T27 | **许可阅读页版式对齐微澜**：`LicenseScreen` 从「全部许可拼成一页」改为顶栏副标题 + 6 项分段 tabs（3×2）+ 单份正文卡片；整页滚动、正文可长按选择，默认首项仍为第一方 LICENSE；新增 `ZdSegmentedTabs` 公共组件与中英文文案 | ✅ **已完成（2026-12-24，未发版）** | 见 §6.30；仅 Kotlin / strings / 测试改动，零新增依赖，无 Rust/`.so` 变化；本地 `:app:testDebugUnitTest :app:assembleRelease` 通过；PGT-AN10 覆盖安装实测首项「第一方许可」与切换「第三方声明」正文更新、6 项分段 tabs 版式正常 |
| T28 | **权限申请集中显化 + 终端常驻通知**：工作台「任务」页新增「权限申请」卡，按 通知权限 → 所有文件访问 → 电池优化白名单 排序逐项显示真实状态与申请/去设置按钮；明确**新装默认不授予**，首次进入即可逐项申请，不假设默认已有。通知权限走运行时申请，拒绝后转系统通知设置；会话常驻通知补贴并支持通知栏「停止会话」 | ✅ **已完成并真机验证（2026-12-24，未发版）** | 见 §6.31；新增 `PermissionsVisibilityGateTest`；本地单测与 release 构建通过；PGT-AN10 实测新装通知权限 `granted=false` → 卡片「未允许」→ 系统弹窗允许 → 状态变「已允许」→ 终端通知栏出现「证道 · 会话运行中」及「停止会话 / 暂停保活」 |
| T29 | **OSC 133 语义提示 + 命令完成通知 + 命令时间线**：`zd_vt` 解析 OSC 133 A/B/C/D；来宾 bash 启动时注入 `zz-osc133.sh` 发标记；按 pane 追踪命令并在后台发完成/失败通知；命令时间线落管家面板「命令」页签，提示符提取优先使用 B 标记语义提示符 | ✅ **已完成（2026-12-24，未发版）** | 见 §6.35；`rust/vt` 96 passed；云主机 `rust/core` 324 passed / 3 ignored + 5 integration passed；本地 `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` 与静态门禁全通过；NDK r27 重建 `libzd_jni.so` 13,979,456 B / `1bed9df7…fa107e`（4 个 PT_LOAD 均 0x4000 对齐）；未改版本号、未发版 |
| T30 | **Debian 13 rootfs 适配层（overlay）P0+P1**：只放配置的 overlay，不改 Debian 包/二进制、不改版本号。**P0**＝overlay 清单化（文件+SHA-256+适用 Debian 版本，Rust 在 rootfs 安装/升级时重放、校验、自愈）＋ `/etc/apt/apt.conf.d/99zhengdao`（`APT::Sandbox::User "root"` 固化、非交互、不装 recommends、弱网重试）＋ `/usr/sbin/policy-rc.d` 写 `exit 101` ＋ `/etc/dpkg/dpkg.cfg.d/zz-zhengdao` 排除 doc/man（保留 `copyright`）。**P1**＝TERM/terminfo、`LANG=C.UTF-8`、inputrc（bracketed paste 按 VT 能力）、`/etc/profile.d/zz-*` 统一落点（PATH 防重置/npm registry/OSC 133 已有）＋ CI `dpkg -S` 冲突门禁 ＋ rootfs 升版重放冒烟（apt update/install、bash、locale、terminfo、curl、`tty`/`stty size`） | 🟡 **P0+P1 代码已落地（2027-01-02，见 §6.68）；rootfs 重建/签发待做（A9）** | 实现：Rust `rootfs_overlay` 单一真源清单（路径+模式+SHA-256+Debian 13 判定）在安装/升级写标记前与每次环境准备时重放/校验/自愈，父目录逐段拒绝软链；`build-rootfs.sh` 加 T30 `dpkg-query -S` 冲突门禁、实建 venv+pip、npm/npx、terminfo 断言；`~/.npmrc` 默认镜像与 `~/.inputrc` bracketed paste 随环境自愈落位。边界：overlay 全部走专用路径，必须覆盖 dpkg 文件时用 `dpkg-divert`；零新增依赖。不含 P2（Rust 原生 `.deb` 解包、Codex 切 `direct` 均为可选，未立项）；详见 §6.5 D |
| T31 | **终端核心防畸形输入加固第一批**：补丁元数据首成员超限 fail-closed；`parse_patch_info` 严格校验非注释删除行数并拒绝 NUL；VT CSI 参数/子参数溢出丢弃多余数字；补边界与动盘前拒绝回归测试 | ✅ **已完成并真机验证（2026-12-27，未发版）** | 见 §6.43；提交 `34a0739`、`1a86e39`；`rust/core` 325 passed / 3 ignored + 5 integration passed、`rust/vt` 97 passed；静态门禁全过；重建 `libzd_jni.so` 13,934,368 B / `66714b1e…`，APK 真机覆盖安装并执行终端 `echo zd_ok` 通过；CI run `52062289442` 的 `build` 与 `proot-integration-arm64` 均 success |
| T32 | **proot 路径解析 TOCTOU 加固（B 类转待做，分阶段）**：不改内核/不加依赖，只在 `zd_proot` 第一方 Rust 里做。① 攻击/回归夹具：并发把路径组件换成指向宿主绝对路径的软链，openat supervisor 与 ptrace tracer 各一条（测试构建可在 resolve 与 open 之间加可控停顿做确定性复现），断言无法读写 rootfs/bind 外宿主文件；② `openat` 热路径（`seccomp.rs::handle_openat_notif`）从「`resolve_bytes` → 宿主路径字符串 → `libc::openat`」改为 openat2 锚定式（rootfs/bind 各锚点 fd + `RESOLVE_IN_ROOT`/`RESOLVE_BENEATH` + `RESOLVE_NO_MAGICLINKS`，保留 `/proc` `/sys` `/dev`、identity bind 与跨挂载绝对软链语义；落地前真机确认 App 域 seccomp 允许 `openat2`）；③ 按 `PROOT-SYSCALL-MATRIX` 清点其余 tracer 路径类 syscall（含 `O_PATH`，不能靠 ADDFD 注 fd），逐个评估 fd 锚定或 supervisor on-behalf 代执行 | 🔜 **已登记待做（2026-12-27 用户定）** | 调研结论见 §6.41；Landlock 在 5.15/6.1/6.6 GKI 无 `CONFIG_SECURITY_LANDLOCK`（16-6.12 才有），本机 5.15 不指望；**TOCTOU 加固≠沙箱**：策略档（只读/只写工作区）、可信的进程树标记、网络管控另立项未记；③ 未完成前不宣称硬安全边界；零新增依赖、不改版本号、不发版 |
| T33 | **proot 策略沙箱（整会话档先行）**：叠在 T32 边界上的策略层，零新增依赖，仍走 `zd_proot` 第一方 Rust。**第一批（整会话档）**：启动参数给整个 proot 会话带 profile（`read-only` / `workspace-write`）；`workspace-write` 写白名单 ＝ `/root/work`（`/workspace`）＋ `/tmp` ＋ 各 agent 配置/状态目录白名单，其余一律只读；判定挂在 `resolve_bytes`/`handle_openat_notif`/`translate_path` 现有收口点，拒绝返回 `EACCES`；`policy.rs` 放纯逻辑判定 + 跨宿主单测，aarch64 集成夹具覆盖读写档。**后续另行评估**：按进程子树挂 profile（`zd_session`/App 可信通道下发并核验 pid，不接受 guest 自报环境变量）；网络档（整会话禁网会断模型 API，不做）。 | 🔜 **已登记待做（2026-12-27 用户定，仅立项未开工）** | 设计要点与验收设想见 §6.44，背景见 §6.41；依赖 T32 边界可信，T32 第③阶段完成前只算防误操作/常规策略、不宣称硬安全边界；不做读拒绝（首批只限写）、不做内核 namespace/bubblewrap/VM 隔离、不含 T23 GUI 沙箱；不改版本号、不发版 |
| T34 | **Debian rootfs 自动清理（T33 配套，非沙箱策略本体）**：宿主侧（`zd_session`/`zd_core`，不靠 guest 自己跑脚本）按白名单回收可再生空间：`/var/cache/apt/archives/*.deb`、apt lists（可选）、`/var/log` 旧日志、`/tmp`、`/var/tmp` 过期文件、npm/uv/pip 缓存、`~/.cache` 内可再生项；**不碰** `/root/work`、`/sdcard`、`~/.ssh`、agent 配置/凭据与已装 agent 本体。触发：关闭当前 agent 后自动执行（agent 正常退出、或在管家页/通知栏「停止会话」后），不在会话进行中清理；默认只清可再生缓存，随清理结果返回可释放报告；`read-only`/`workspace-write` 策略档下也能执行（宿主可信动作，不经 guest 写策略） | 🔜 **已登记待做（2026-12-27 用户定，仅立项未开工）** | 与 T33 正交：T33 管「能不能写」，T34 管「已占的怎么回收」；不自动 `autoremove` 防拆环境，不动 dpkg 数据库与已装包；设计与验收见 §6.45；零新增依赖、不改版本号、不发版 |
| T35 | **终端架构远期脑暴备选**：D Rust 原生 Surface 渲染（屏幕不过 JNI）、A vPTY 用户态终端（SIGSYS + socketpair + 用户态行规程）、B fd3 双通道结构化终端、C `:term` 会话 broker 进程，以及与 `zd_sv`（§6.48）的合流设想 | ⏸️ **远期备选（2026-12-27 登记，仅记录脑暴；未立项、未开工、不排期）** | 0.2.7 已稳定，不急于动生产；先等 `zd_sv` 在真机跑通完整 200MB rootfs、App 进程域（无 `LD_PRELOAD` + Android seccomp 叠加）、16KB 页三关并补齐 exec/多线程/static/non-PIE/shebang 尾巴后再评估。四路正交可分别验证；HH 只坐非输入门铃层；输入始终 JNI 直通。详见 §6.49 |

## 四、决定了不做

| 事 | 为什么 |
|---|---|
| 与主仓合并 | 用户定：**两仓永不合并** |
| 云同步 / 账号 | 不做，纯本地 |
| ~~多会话（分屏/多终端）~~ → 只做**单主会话 + 至多一个原生分屏 pane** | 任意多会话/多终端仍是刻意不做；分屏由 P0 自研会话宿主原生提供（两个 `TerminalView`），不再依赖 tmux |
| egui 当图形界面 / 不用 egui | 管理面板直接用现有 Compose（零新依赖、零新许可证，IME/滚动现成）；数据与执行放 Rust 经 `zdjni` |
| WebView / Web UI / 内置浏览器 / 本地端口（作为 Agent 主通道） | 用户明确「不喜欢绕来绕去、不要开两个 App、不要弄端口」；2026-12-23 起 GUI Agent 走内嵌 compositor 单应用全屏（§七），不再用 WebView/本地端口；ACP 原生会话入口随之下线（Rust 代码可暂留） |
| tmux / Termux 及其任何兼容 | 用户 2026-12-19 定：**看到 tmux 和 termux 就头疼**；P0 用自研 Rust 会话宿主替换并删干净（不装、不检测、不降级、不模拟 `$PREFIX`/环境变量/API） |
| npm 作为安装/更新渠道 | 旧版本太多；npm 包最多当静态 tgz 直下备选，Agent 装/更走 apt 源或直下包，脚本仅兜底 |
| 桌面形态 / 多窗口 / 平铺 / 多显示器 / 多任务 / 标题栏拖拽 | 用户 2026-12-23 定：不做；只做单 GUI 应用全屏会话，关闭后回终端界面 |
| 桌面级 X server / 通用 Wayland compositor | 不做；2026-12-23 改订：只做单 GUI 应用内嵌 Wayland compositor（见 §七），不做桌面 / 窗口管理 / 多任务（原 §四「自研 X server / Wayland compositor 否决」收窄为不做桌面级方案） |
| CC Switch 等外部桌面配置工具 | 不装；面板「模型」页签做等价功能（读写各家配置文件） |
| ~~自动更新 rootfs~~ → 改为**签名索引驱动的按需更新** | 原先登记「冻结在 13.7、不做自动更新」；现况是：索引钉**具体 tag**（不跟 `latest`）、App 每次比对 `env` 值，有新版就下 base 或增量 patch ——**没有后台定时任务，也没有静默覆盖**（2026-12-18 随 13.8 发布链闭合改订） |
| rar/7z 解包 | 只需 zip/tar 系列（打包解包能力在主仓抱朴里做） |

## 五、运维便条（给以后的自己）

1. ~~AAR 是手动拷的~~ → **AAR 已退役**：`:core` / `:native-core` 源码就在本仓；改原生核心后在本仓
   `rust/` 里交叉编译（`rust/build-android.sh`，`--locked`），替换 `jniLibs/arm64-v8a/libzd_jni.so`
   ＋ `llvm-strip`，并**同步 `PROVENANCE.md` 的字节数与 sha256**（CI 有指纹门禁，不一致就红）。
2. **rootfs 怎么出新版本**：跑 workflow **`RootFS Build`**（`.github/workflows/rootfs.yml`，只能
   `workflow_dispatch` 手动触发；可传 `release_tag`，留空则自动生成 `rootfs-13.8-YYYY.MM.DD`；
   可传 `base_manifest_url` 作为增量基线，留空就不产 patch）。它依次做：装 debootstrap/qemu 依赖 →
   下载上一版 `rootfs-manifest.txt` → `rootfs/build-rootfs.sh` 造包 → 产物存在性＋索引自检
   （`distro`/`version`/`env`/`sha256`）→ `tools/sign-rootfs-index.py` 签发并 `--verify` 自校 →
   `gh release create` 把 base／copyright／manifest（各带 `.sha256`）＋ index ＋ `.sig` ＋ patch 传成一条 Release。
   **它不会替 App 改地址**：`RootfsIndex.kt:171` 的 tag 常量得手动改到新 tag 并发版，否则 App 仍取旧那一版。
   签发私钥配在仓库 Secret `ROOTFS_INDEX_SIGNING_KEY_PEM`（本地跑则用同名环境变量或 `--key`）；
   公钥钉在 `RootfsIndex.kt` 里 —— **换钥匙必须连 APK 一起发**，否则老 App 一律验签失败。
3. **特性分支不触发 CI**：要验就跑 PR，或 `workflow_dispatch`。
4. **主仓 Releases 里的旧 rootfs 资产**仍保留（老版本 App 装机要取），但**不再更新**。

## 六、终版计划（2026-12-19 定案）：去 tmux 会话宿主 → Compose 原生面板 → ACP

### 6.0 定案与红线

- **技术栈**：第一方 Kotlin/Compose（UI 与交互）＋ 第一方 Rust（`zd_vt` / `zd_pty` / `zd_proot` / `zd_probe` / `zd_core` / `zdjni`，新增**会话宿主**）经 `zdjni` 进 App 进程；**不引入新第三方组件、不新增许可证**（尽量少引）。
- **能不用 JVM 就不用，逻辑优先全 Rust（2026-12-19 用户定，长期红线）**：新功能默认用 Rust 写，Kotlin 只保留 Compose UI、Android 平台接口（Activity/Service/通知/权限/SAF/剪贴板/SharedPreferences/生命周期）和薄 JNI 转发；**不许在 Kotlin/JVM 侧另写一份备用/兼容实现**（`mkdirs()`、字面量默认值、`MessageDigest`、zip/xml 解析之类的兜底一律不留）。Rust 不可用或出错就返回 null/抛错，由调用点明确失败（fail-closed）；JVM 单测里 Rust 不可用时应断言失败路径，而不是给 Kotlin 留回退。**先例**（照这个方式做）：① `/tmp` 管理——`rust/core/src/tmpmanager.rs` 是唯一实现，`GuestTmp.kt` 只拼参数解析 9 列统计，删掉 `isRustAvailable()` 的 `mkdirs()` 与 `envEntry()` 字面量兜底，`ProotLauncher` 把 `GuestTmp.ensure(...)` 提出 `runCatching`、失败落日志并阻断启动（commit `4146bbd`）；② proot `link_fallback`——SELinux 拒 `linkat` 后的降级链也在 Rust 内闭环（同目录临时文件 → `renameat2(RENAME_NOREPLACE)` 原子发布 → 独占复制兜底 → 清理临时文件），不借 Kotlin 层（commit `a98a4b5`）。与 P5 第 25 项同一口径，后续所有阶段（P1–P5）新增代码都按此执行。**语言门禁（已排入 P5 第 22 项收尾）**：CI 增加检查——`app` / `terminal-core` / `core` / `native-core` 的 `src/main` 只允许 `.kt`（Compose/Android 壳）和资源；`rust/` 只允许 `.rs`；生产源集出现 `.java` / `.py` / `.go` / `.c` / `.cpp` / `.h` 等新文件即红；Gradle 依赖与 `Cargo.toml` 新增第三方依赖须在提交说明里写明理由，否则审查打回。其他语言只允许出现在 `tools/` 构建脚本、测试夹具或 rootfs 内 guest 侧工具里，不得进入 App 实现。
- **不用 egui**：管理面板直接用现有 Compose（零新依赖，IME/滚动/无障碍现成）。
- **无 WebView / 无浏览器 / 无 Web UI / 不开本地端口（作为 Agent 主通道）**：Agent 走终端 TUI，GUI Agent 走内嵌 compositor 单应用全屏（§七）；ACP 原生会话入口下线（Rust 代码可暂留）。
- **不支持任何 tmux / Termux 的东西**：不装、不检测、不降级、不模拟 `$PREFIX` / 环境变量 / API；用户脚本自己调 `tmux` 即 command not found，不兜底。
- **不走 npm 安装渠道**（旧版本问题；npm 包最多当静态 tgz 直下备选）。
- ~~**不做自研 X server / Wayland compositor**~~（2026-12-23 改订：不做桌面级 compositor；只做单 GUI 应用内嵌 Wayland compositor，见 §七）。
- **单主会话 + 至多一个分屏 pane**：原生分屏替代 tmux split；会话保活仍靠前台服务（宿主与 App 同进程，App 被杀一起没，与现状一致）。
- **不装 CC Switch**：面板「模型」页签做等价功能。

### 6.1 阶段总览（先后即优先级）

| 阶段 | 内容 | 为什么排这里 |
|---|---|---|
| **P0** | 去 tmux：Rust 会话宿主 + 原生分屏 + rootfs 移除 tmux | 终端启动路径的地基；不先换掉，后面「打开 Agent / 切会话」都还靠 tmux |
| **P1** | 顶栏 `[管家][复制]` + Compose 面板骨架 + `ProotExec` + 进程页 + 工作台收敛 | 用户第一入口；最小可用管理 |
| **P2** | 软件页（dpkg/apt）+ Agent 页（apt 源 / 直下包 / 更新 / 卸载） | 日常安装卸载刚需 |
| **P3** | 模型/供应商页（CC Switch 等价） | 独立小项，无依赖 |
| **P4** | ACP 客户端 + Compose 会话界面 + 登录引导 | 体验升级，依赖 P1 的 `ProotExec` 与 P2 的 Agent 渠道 |
| **P5** | 文档 / 门禁 / 真机验收收尾 | 收口 |

### P0 去 tmux：自研 Rust 会话宿主（地基）

1. **Rust 会话宿主**（`rust/session` 或 `zdjni` 内 `session_host`）：`zd_proot` 起一次 `/bin/bash -l`（不再套 `tmux new-session`）；持有 PTY master，I/O 双向转发、`SIGWINCH` resize、子进程组回收；有上限的字节回滚缓冲（回滚/搜索/选择仍由 `zd_vt` + `TerminalViewState` 做）；attach/detach 语义——离开终端页宿主继续读 PTY，回来接着显示。
2. **pane 模型**：主 pane + 至多一个副 pane；`splitPane()` / `closePane()` / `restartPane(cmd)`（切 Agent = 结束旧子进程组、起 `launchCmd`）；Compose 端两个 `TerminalView` 上下分屏 + 焦点切换，绿点/黄点改调宿主 API（不再改 `~/.tmux.conf`、不模拟 prefix 键）。
3. **删代码分支**：`ProotLauncher` 的 `tmuxConfAppend` / `has_tmux` / `tmuxSession` / `File(rootfs, "usr/bin/tmux")`；`rust/core/src/prootrules.rs` `guest_command_args` 的 tmux 分支（只留 `mem_prefix + exec /bin/bash -l`）；`SessionManager` / `SessionRouter` / `SessionService` 的 tmux 命令拼接；`CacheCleaner` 的 `tmux-0` 保留项；`zd_proot` 里仅服务 tmux socket 的路径补丁（确认无其他依赖后删）。
4. **rootfs**：`rootfs/build-rootfs.sh` 去掉 `tmux` 安装项、`command -v tmux` 断言、`GPU_SIM` 保护名单里的 tmux、tools 校验列表里的 tmux；**顺带落地 `/var/lib/zhengdao/base-packages`（P2 基线，一次重打包省一轮）**；重建 rootfs（13.8 之后新版本）→ `RootFS Build` workflow → Ed25519 签发 → 改 `RootfsIndex.kt` 的 tag 常量 → 产出增量基线。
5. **文案/测试/文档**：`TRAFFIC_LIGHTS_HELP`、「tmux 上下分屏」字符串（`strings_term.xml` / `values-en`）、`TmuxConfAppendTest`、`ProotLaunchRulesTest` 的 tmux 断言、README / PROVENANCE / FEATURE-LEDGER；升级老设备时清残留 `/usr/bin/tmux` 与 `~/.tmux.conf` 里我们写过的托管段。
6. **门禁**：代码 / 构建脚本 / 字符串资源 grep `tmux|termux` 命中即红（历史台账与许可证“已移除”记录除外）。
7. **Rust `/tmp` 管理模块（2026-12-19 定案，纯第一方 Rust，不绕 Kotlin）**：放 `rust/core`（或会话宿主启动逻辑），经 `zdjni` 导出；启动时确保 `rootfs/tmp` 存在且权限 `1777`、清理陈旧条目（仅限 rootfs 内、不跟随软链、不越界、有上限）、按需设 `TMPDIR`、可加容量上限/最旧优先回收；迁移 `ProotLauncher` 里写入 guest `/tmp` 的 banner 临时文件等零散逻辑，跟 tmux 一起清掉；无内核 tmpfs（proot 无挂载权限，不做用户态模拟）。
8. **清账：旧 proot 下递归 `find`/`grep` 偶发 EXDEV（T12 另案，2026-12-19 排入）**：先复现抓根因（重点查 `linkat`/`rename` 降级、跨挂载/路径翻译边界），在 `rust/proot` tracer 改根因、不糊绕过补丁；补单测 + 真机递归 `find`/`grep` 压测验收；重编 `libzd_proot.so` 并同步 `PROVENANCE.md`/`ProotBinaries.PINNED`。（2026-12-20 复核与补证：根因是旧 proot 用未规范化的 rootfs/bind 宿主路径前缀去匹配 `/proc/<tid>/fd` readlink 的规范路径，经软链路径传 rootfs/bind 时 dirfd 相对 syscall 被误判越界返回 EXDEV；`rust/proot/src/path.rs::canonicalize_host_bytes` 已在启动阶段规范化 rootfs 与全部 bind。本次新增 `path.rs::resolve_rejects_embedded_nul_and_overlong_paths`，并在 aarch64 CI 加入软链 rootfs/bind 别名下 15 轮递归 `find`/`grep -R`（12 个文件+软链）断言无 EXDEV；真机递归 find/grep 压测 2026-12-20 通过：PGT-AN10 上对 `/root/zd_stress` 与 `/sdcard/Download/zd_stress` 各 25 轮 `find -type f` + `grep -R -q ZDNEEDLE`，`STRESS_DONE loops=25 fail=0`，无 EXDEV）
9. **补 CI 的 aarch64 ptrace 行为覆盖（2026-12-19 排入）**：tracer 状态机等与架构无关逻辑做成单测进 Linux CI；架构相关行为（syscall 路径翻译、fork/clone 初始 SIGSTOP 先于父事件、`linkat` 降级、`SO_PEERCRED` 改写、SIGSYS 模拟后 `in_syscall` 复位）用 qemu-user 或 ARM runner 跑 `zd_proot` 最小行为集成测试，纳入 CI 门禁。（2026-12-20 补齐：`rust/proot/src/policy.rs` 抽出架构无关策略并进 Ubuntu x86_64 与 ARM64 Linux 单测（clone3 fail-closed、link 回退 errno、SIGSYS 模拟、debug 开关）；ARM64 runner 的 `proot-integration-arm64` 新增真实行为夹具：58 条 syscall 矩阵（`syscall_matrix.c`）、`seccomp_reset.c` 安装 BPF RET_TRAP 验证 set_robust_list/ENOSYS SIGSYS 后 `in_syscall` 复位、`thread_clone.c` fork+24 线程 clone 压测、`execveat`、跨 `/dev/shm` tmpfs 触发真实 EXDEV 的 link2symlink 回退、SO_PEERCRED、软链路径递归 find/grep；全部由 `tools/proot-integration-test.sh` 串起并纳入 CI 门禁）
- **顺序硬约束**：先宿主跑通（vim / htop / 全屏 TUI、分屏/收屏、切 Agent、前后台切换、离开再回不丢输出）→ 再删 rootfs 的 tmux → 再删代码分支。第 8、9 项可与宿主并行、在删 tmux 代码分支前收口。
- **验收**：无 tmux 的 rootfs 上冷启动一次开终端成功；分屏/收屏/切 Agent 正常；grep 清零；递归 `find`/`grep` 无 EXDEV；ptrace 行为 CI 覆绿。

### P1 顶栏入口 + Compose 面板骨架 + 进程页

10. **顶栏**：`复制` 挪到最右原「粘贴」位（保留长按复制历史）；原「复制」位放 **`管家`** 开关（2026-12-19 用户定名，英文字符串 `Manage`/`Butler`，无障碍描述「管理面板」）——点击展开、再点收回；`TerminalView` 选中操作条里的「粘贴」保留不动（顶栏去掉“粘贴”不丢功能）。
11. **面板骨架**：Compose 原生全屏管理面板覆盖终端画布（不新建 Activity、不开端口），四页签：**进程 / 软件 / Agent / 模型**；点 `管家` 展开、再点收回；返回键先收回面板；与 `onOverlayChanged` 联动（打开时暂停终端输入与危险命令弹窗）。
12. **`ProotExec` 一次性通道（Rust）**：argv 数组不拼 shell、命令白名单、超时/取消、进程组回收、流式输出回调、apt 全局互斥锁；经 `zdjni` 导出。面板所有装/卸/更新/查询都走它，不往常驻会话里敲命令。
13. **进程页**：Rust 读 `/proc`（guest pid == host pid），列 PID / PPID / UID / STAT / CPU% / RSS / 命令行；可结束进程或进程组（SIGTERM → SIGKILL）；关键进程保护（会话宿主、`zd_proot`、面板自身等）；前台 1Hz 刷新、离屏即停；操作前确认弹窗。
14. **工作台收敛**：删 `WorkbenchScreen`「任务」页的旧只读进程列表（由进程页接管）；Agent 卡片只留「打开」；采集逻辑抽到 `WorkbenchNative` 共用；`TermSettingsScreen` 不动。

### P2 软件页 + Agent 页

15. **软件页**：`dpkg-query` 已装列表（名称/版本/大小/描述/搜索）；**默认只显示用户自己装的软件（像 Windows「已安装的应用」）：减去 `/var/lib/zhengdao/base-packages` 基线，并只取 `apt-mark showmanual` / `/var/lib/apt/extended_states` 里 `Auto-Installed: 0` 的包；X11/`lib*`/`*-dev` 等 base 自带或依赖包默认隐藏，另设「显示系统组件」开关可查看，不提供批量删依赖**（2026-12-19 已在 P1 骨架 `TerminalManagerPanel.kt` 落地临时过滤：读 `base-packages` + `extended_states` 并过滤 X11/lib*/*-dev/essential/required 等，带「显示系统组件」开关；P2 正式软件页把列表与过滤逻辑迁到 Rust）；`/var/lib/zhengdao/base-packages` 基线锁定 base 包禁止卸载；操作——卸载（`apt-get purge/remove` + 依赖清理提示）、安装（`apt-get install`）、更新（指定包 `--only-upgrade`）、搜索；流式日志 + 进度；apt 锁互斥；镜像源复用设置页。
16. **Agent 页**：签名清单 `agents.json` 扩展字段：`channel`（apt/direct/script）/ `version` / `url` / `sha256` / `entry` / `acpCmd` / `uninstall`；渠道优先级 **apt 源（Claude Code）→ 直下包（Codex `tar.gz`、Hermes AppImage 可 `--appimage-extract` 免 FUSE）→ 脚本兜底**；`~/.zhengdao/installed.json` 记来源/版本/文件清单；**更新** = 同渠道重取 + 版本比对（不再 `xx update`）；**卸载** = 按清单删文件 + 清配置（用户配置保留需确认）；出厂 4 Agent 迁到新清单；发布侧 `tools/sign-agents-manifest.py` 补字段重签（`agents.json` 不在本地仓，需发布方配合）。（2026-12-19 本地进展：Rust `agentstore.rs` + Kotlin `AgentStore.kt` 已落地记录读写/按清单卸载/直下包校验解包；清单解析补齐 `aptPackage`/`installDir`/`files`/`configs`，UI 已接入 apt/direct 渠道安装更新、版本比对更新按钮、保留/清理配置卸载确认与流式日志；真机验证 Agent 页显示卸载按钮与确认弹窗。2026-12-19 已由发布侧签名并发布新版 `rootfs/agents.json` + `.sig`（提交 `c63365b`）；真机刷新后 4 个出厂卡片迁入新清单待干活的 agent 验收；Hermes AppImage 直下模式已收口（2026-12-21）：官方 v1.0.8 arm64 AppImage 实为 Electron GUI 桌面包（`AppRun` 启动 `Hermes Agent` GUI，约 943MB，含 Chromium/Vulkan，需显示/Electron 环境），不适合证道终端/PRoot 无头 CLI 形态；已解包核实但不切换签名清单，Hermes 保持 `script` 渠道，`direct` 直下能力保留给未来 CLI 专用压缩包；2026-12-22 后续收口：改以本仓 Release 的无头 CLI 离线包切 `direct` 并完成真机安装/启动/卸载验收，见 §6.15）
17. **联动**：Agent 页与进程页/会话宿主打通——「打开」可选终端 TUI（`restartPane(launchCmd)`）或 ACP 会话（P4）。

### P3 模型 / 供应商页（CC Switch 等价）

18. 读写各家配置（`~/.claude/settings.json`、`~/.codex/config.toml`、`~/.gemini/settings.json`、kimi / qwen / dsh 等）：列出 / 新增 / 切换供应商（base_url / api_key / model）；切换前备份、格式校验、原子写。（2026-12-19 本地已实现：Rust `providerstore.rs` 档案 `~/.zhengdao/providers.tsv` + `provider.list/put/switch/delete`，覆盖 claude/codex/gemini/kimi/qwen/dsh 配置文件；现有配置按 JSON/TOML 校验、生成内容二次校验、保存 `*.bak.<时间戳>` 备份、同目录临时文件原子替换；Codex 额外写 `~/.codex/auth.json`；Kotlin `ProviderStore.kt` 薄桥 + 管家面板「模型」页签支持新增/切换/删除与状态提示；Rust 4 个单测通过）

### P4 ACP 原生会话界面

19. **ACP 客户端**（Kotlin 侧）：stdio JSON-RPC over 子进程管道（子进程由会话宿主 / `ProotExec` 起），`initialize` / `session/new` / `session/prompt` / 流式 `session/update` / 权限请求（确认弹窗）/ 取消；Compose 会话页（消息流、工具调用折叠、输入框、停止），不用 WebView / 端口。（2026-12-19 本地已实现：Rust `acpsession.rs` 直接 spawn 宿主侧 proot 子进程并用独立 stdin/stdout/stderr 管道（非 PTY、非 shell），`acp.*` ops 暴露注册/启动/初始化/新会话/提示/取消/权限应答/轮询/登录状态；Kotlin `AcpNative.kt` 薄桥 + Compose `AcpSessionActivity.kt`（消息流、思考/工具调用折叠、输入框、停止、权限确认弹窗）；Rust 8 个 ACP 单测通过。真机验收 2026-12-19：以 Node Mock ACP（guest `/root/.local/bin/codebuddy`）端到端验证注册探测→initialize→session/new→prompt 流式消息/工具折叠/权限弹窗（Allow/Deny/拒绝取消）→停止取消回合→切换入口与 Hermes 终端 TUI 兜底；期间修复工具调用/回合结束后旧助手气泡 `▍` 流式光标未清除的问题；`terminal-core:testDebugUnitTest`、`:app:testDebugUnitTest` 与 JNI 78 项门禁通过。尚缺：真实 ACP Agent 端到端联调（当前仅用 Mock 验证，设备未装真实 Agent））**真机验收同时补 ACP 原生 UI 缺口（2026-12-19 已本地实现，并已真机验收）**：现状只有消息/思考折叠卡片、基础工具卡片（title/status/kind + 最多 600 字文本摘要）和权限弹窗；以下标准 ACP 事件/能力必须接成原生 UI，不能做到卡片和权限就收工：①`plan` 解析 `entries`（content/priority/status）并显示为可更新待办卡片，替换现在 Rust 已发但 UI 只加一行 `计划：…` 系统文本的临时显示；②`tool_call` / `tool_call_update` 解析完整 `content`（text / **diff**（oldText/newText 着色视图）/ terminal（terminalId 或输出）/ 图片资源）、`locations`（path+line，可点击）、`rawInput`/`rawOutput` 折叠，不能只截 600 字纯文本；③`available_commands_update` 保存 `availableCommands` 并在输入 `/` 时补全（Rust 当前直接忽略）；④`session/new` 响应的 modes / configOptions 及 `current_mode_update` / `config_option_update` 解析展示，并提供 `session/set_mode` / `session/set_config_option` 切换（Rust 当前落到 unknown `update` 事件）；⑤**客户端能力全开（按用户 2026-12-19 定调：做全，不限制大厂官方 Agent）**：`initialize` 响应声明 `clientCapabilities = { fs: { readTextFile: true, writeTextFile: true }, terminal: true }` 并补 `clientInfo`（名称/版本）；当前未声明且 Rust 对未声明能力回 -32601。Rust 实现：A. `terminal/create`、`terminal/output`、`terminal/wait_for_exit`、`terminal/kill`、`terminal/release`——命令必须跑在同一个 proot guest rootfs 内（复用 ProotExec/会话宿主，校验 cwd/env、argv 直传不走 shell），按 `outputByteLimit` 在字符边界截断保留输出，管理 `terminalId` 生命周期（取消/会话结束清理、release 后仍保留已嵌入 tool_call 的输出展示），Compose 工具卡片实时显示终端输出；B. `fs/read_text_file`——guest 绝对路径、支持 1-based `line` 与 `limit`，只读 UTF-8 文本并限制大小；**路径映射必须复用 proot 的 guest 视图，不得把能力圈死在 App 私有目录**：除 `/root`、rootfs、`/workspace`、`/opt/zhengdao` 外，用户已授予存储权限且共享模式开启时，`/storage/emulated/0/...` 与 `/sdcard/...` 视图下的手机存储（用户 sdcard 文件）同样可读；仅拒绝未授权范围及 `..`/软链逃逸；C. `fs/write_text_file`——整文件内容写入、文件不存在则创建，允许写入上述同一 guest 视图（含已授权的 sdcard/共享存储与 `/workspace`），校验 `..`/软链逃逸，原子写（临时文件+rename），失败回 JSON-RPC 错误不崩；Agent 的查找/搜索走 terminal 或自身工具，看到的是与 proot 一致的完整 guest 文件系统（含 `/sdcard`），不得额外设私有目录白名单限制。三项能力都实现前不得只声明不处理；⑥未识别 `sessionUpdate` 静默忽略不崩，Agent 不发对应事件时优雅降级；⑦**全模态输入/附件（2026-12-19 用户定调：AI 已全模态，看图片、PPT、Word、Excel 是理所应当）**：输入栏不只纯文本，支持选图片/音频/文件附件并按 Agent `promptCapabilities` 发送——`image`（base64 + mimeType）给支持 `promptCapabilities.image` 的 Agent、`audio` 同理、`resource_link`（guest 路径/URI + name + mimeType）给任意 Agent、`embeddedContext` 的 `resource`（文本/blob）给支持者；图片在 Compose 里显示缩略图/预览；Word/Excel/PPT/PDF 等二进制文档通过 `resource_link` + guest 路径交给 Agent（Agent 在 rootfs 里用 Python/office 库或命令行读取，ACP `fs/read_text_file` 仅文本，不承担二进制），并确认 guest 能直接访问 `/sdcard`、`/storage/emulated/0`、`/workspace` 下这些文件；输出/工具侧 `agent_message_chunk`、`tool_call` 的 content blocks 也要支持 image/resource/resource_link 渲染（缩略图/文件卡片/查看器），不能只取 text。验收用真实 ACP Agent 真机走一遍计划、工具 diff/位置、权限、模式切换、斜杠命令、terminal/create 输出/等待/终止、fs 读写、图片附件与 sdcard 上的 Word/Excel/PPT 读取并截图。（2026-12-19 本地实现：Rust 新增 `acpfs.rs`/`acpterm.rs` 并扩展 `acpsession.rs`：`initialize` 声明并实现 `clientCapabilities={fs:{readTextFile:true,writeTextFile:true},terminal:true}`，fs 读写复用 proot guest 视图（`/root`、rootfs、`/workspace`、`/opt/zhengdao`，授权且共享时含 `/sdcard`、`/storage/emulated/0`；拒绝 `..`/软链/控制字符；写文件临时文件+rename 原子替换）；`terminal/create|output|wait_for_exit|kill|release` 在同一 rootfs 内 argv 直传执行（不经 shell，校验 cwd/env/输出上限，独立进程组清理，输出按 UTF-8 边界截断）；事件补全 `tool_call/tool_call_update` 的 text/diff/terminal/image/audio/resource/resource_link content 与 locations/rawInput/rawOutput、`plan`、`available_commands_update`、modes/configOptions 及 `session/set_mode`/`session/set_config_option`、未知 sessionUpdate 静默忽略；`prompt` 按 `promptCapabilities` 支持图片/音频 base64、embeddedContext 文本与 resource_link 附件及媒体表；注册表增加 `antigravity`（`agy acp`）。Kotlin 重写 `AcpNative.kt`/`AcpSessionActivity.kt`：计划待办卡、工具完整内容/diff 着色/终端实时输出/位置点击预览/raw 折叠、`/` 命令补全、模式与配置下拉切换、最多 8 个附件（SAF 共享存储直映射 `/sdcard`、其它复制到 `~/.zhengdao/acp-attachments` 并以 guest `/root/...` 发送；图片缩略图/预览）、消息与工具中的图片/资源渲染；Rust ACP 单测 18 项（acpsession 13 + acpfs 3 + acpterm 2）通过，`:terminal-core:testDebugUnitTest` 通过。真机验收与真实 Agent 联调记录见下。真机验收 2026-12-19（Mock v3，release APK）：修复两处协议缺陷后端到端通过——①`session/prompt` 参数里 `sessionId` 被双重引号包裹导致 Agent 无法解析首个 prompt；②`session/request_permission` 字符串类型 request id 带引号导致「允许/拒绝」回包无法匹配。真机实测：思考过程折叠、计划待办 3 项、`/` 命令补全（compact/test/help）点击填入、工具卡完整内容（diff 红删绿增着色、terminal 输出与退出码 0、locations 点击调用 `acp.read_text` 预览 `/root/readme.txt` 第 2 行、rawInput/rawOutput 折叠）、权限弹窗允许回包 `selected/allow`、最终消息 + 图片（image/png 70 B）+ resource_link 文件卡、未知 sessionUpdate 忽略不崩；`fs/write_text_file`、`fs/read_text_file`、`terminal/create`、`terminal/wait_for_exit` 均在 guest rootfs 实际执行；共享存储 SAF 附件经 Downloads/Media provider 映射为 guest `/sdcard/Download/zd_attach_test.txt`（数值文档 id 按显示名回退共享 Downloads）；模式 Plan/模型 Smart 切换正常。测试：Rust ACP 19 项、`:terminal-core:testDebugUnitTest`、`:app:testDebugUnitTest` 通过，`libzd_jni.so` 7,539,336 B / `c1296d78…f13e`。尚缺真实 codex-acp/AGY 等 Agent 安装后的真机联调）
20. **登录引导**：API Key → 设备码 / 二维码 → 首次 OAuth 跳一次系统浏览器后自动返回；状态落 `~/.zhengdao`。（2026-12-19 本地已实现：登录弹窗按 Agent `authMethods` 展示 API Key 输入 / 设备码二维码或其它方式 / OAuth 打开系统浏览器；状态原子写 `~/.zhengdao/acp-login-<app>.json`（Unix 0600）；API Key 对 claude-code-acp/codex-acp/gemini/kimi/qwen 映射为对应环境变量注入 ACP 子进程。真机 2026-12-19 已验证 Mock 声明 authMethods 后登录弹窗自动弹出、API Key 保存并认证成功、`~/.zhengdao/acp-login-codebuddy.json` 权限 0600 且内容正确。尚缺：OAuth/设备码分支真机走通、真实各家 Agent 的登录流程联调、二维码图片渲染（当前设备码方式为引导文本 + 浏览器/终端完成））（2026-12-19 本地补齐登录引导：按 `authMethods` 区分 API Key / 设备码（含二维码）/ OAuth / 终端方式；OAuth 主要指引 codex-acp（ChatGPT OAuth/设备码）与 antigravity（Google OAuth，可 `agy acp --login`），首次 OAuth 打开系统浏览器后返回会话页会自动再次 `authenticate` 确认；设备码/二维码分支使用第一方纯 Kotlin `AcpQr.kt`（字节模式/纠错 L/版本 1–6，无第三方依赖，超长链接回退文本）；附件把共享存储 SAF 文档直接映射 guest `/sdcard/...`，其它 SAF/content 复制到 `~/.zhengdao/acp-attachments` 后以 guest `/root/.zhengdao/acp-attachments/...` 发送；登录状态仍原子写 `~/.zhengdao/acp-login-<app>.json` 0600，新增保存 `deviceCode` 字段；真实 Agent（codex-acp/AGY 等）设备尚未安装，登录流程真机联调仍待验收；真机 Mock 验收 2026-12-19：登录弹窗 OAuth/设备码二维码（第一方 `AcpQr`）与 API Key 卡片显示正常，OAuth 打开 Chrome 返回后自动认证成功并写登录状态，设备码按钮「开始认证/提交设备码」回包 AuthOk 后弹窗关闭且就绪状态保持「会话已就绪」，OAuth/设备码按钮已改为全宽单行布局）
21. **ACP 入口**：`codebuddy --acp`、kimi、qwen、gemini `--acp`、dsh、`claude-code-acp` / `codex-acp` 适配器（Node，rootfs 已有 nodejs；社区包来源与版本 pin 待定）；无 ACP 的 Agent 用终端 TUI 兜底。ACP 注册表为接入依据。（2026-12-19 本地已实现：Rust 注册表按 guest `/usr/local/bin`、`/usr/bin`、`/root/.local/bin`、`/root/.npm-global/bin` 探测安装状态，只允许注册表内程序与固定参数启动；Agent 卡页新增「ACP 原生会话」入口，会话页内列出注册表并可切换，已装的 Hermes/AGY 等无 ACP Agent 提供「终端 TUI」兜底；真机 2026-12-19 已验证 7 个注册表入口探测（含 Mock 安装/卸载刷新状态）与 Hermes 终端 TUI 兜底启动。尚缺：各适配器社区包来源与版本 pin、真实新 `agents.json` 的 `acpCmd` 映射）（2026-12-19 本地补充：ACP 注册表增加 `antigravity`（`agy acp`，`agent_ids=antigravity`），当前 8 项：codebuddy、kimi、qwen、gemini、dsh、claude-code-acp、codex-acp、antigravity；入口选择页注明 ACP 启动口径、OAuth 主要适用 codex-acp/AGY、未安装入口按官方渠道或后续签名 `agents.json` 发布渠道安装。新 `agents.json` 定稿（出厂 4 Agent：claude-code/hermes/antigravity/codex，含 `acpCmd` 映射与版本字段）及由发布新版 DSH 会话用 `tools/sign-agents-manifest.py` 签名发布 `rootfs/agents.json` + `.sig`、再按 id 迁入出厂卡片的完整步骤，已写入 `docs/AGENTS-MANIFEST-RELEASE.md`；本会话按用户要求不实际签名发布。（2026-12-19 发布记录：发布侧已写入并签名 `rootfs/agents.json` + `.sig`，提交 `c63365b` 已推 main；本地与 GitHub raw 在线取回字节一致（1925 B / 88 B，json SHA-256 `9552d0288f5b1edd390a8c11deb13ab7423086a17f7115cbfb0efe58c9a7fa3c`），`tools/sign-agents-manifest.py --verify` 输出 `[通过]`；真机刷新后的卡片状态：待干活的 agent 验收）

### P5 收尾

22. 文档同步（README 去 tmux 描述、PROVENANCE、THIRD-PARTY-LICENSES 无新增、本表）；CI 门禁全绿（tmux/termux grep、**语言纯度门禁：`app`/`terminal-core`/`core`/`native-core` 的 `src/main` 只许 `.kt` + 资源，`rust/` 只许 `.rs`，生产源集出现 `.java`/`.py`/`.go`/`.c`/`.cpp`/`.h` 即红；Gradle/Cargo 新增第三方依赖须写明理由**、许可证、JNI 描述符比对、`.so` 16KB 对齐与指纹、Rust/Kotlin 单测）；真机验收清单逐项跑。（2026-12-19 已补门禁：README 已无 tmux 描述；新增 `tools/check-purity-and-deps.py` 并在 CI 执行——检查 4 个 Android 生产源集只许 `.kt`+资源、`rust/*/src` 只许 `.rs`、去 tmux/termux 扫描、Cargo 直接依赖与 Gradle 运行时依赖必须在 `THIRD-PARTY-LICENSES.md` 登记；PROVENANCE/THIRD-PARTY 与 23 项同步，随包许可证副本已同步；2026-12-20 真机统一验收已跑：终端冷启动/8000 行渲染、设置「检查环境更新」HTTPS 索引验签、Rust core 设备 shell 12/12 HTTP + 164/168 全量单测、proot 25 轮 find/grep/`SO_PEERCRED`/`--link2symlink`、Hermes 修复后 `--version`/`pm status`/`update --check`；遗留未绿：Hermes gateway 未运行且旧 update journal 仍在（旧设备 12/19 中断更新遗留），4 项 core 单测因 `/data/local/tmp` SELinux 禁硬链接环境失败；2026-12-20 晚已纠正并重测「检查环境更新」：设备旧 marker 实际是旧 env `04c641b0f3ec4825`（缺 `archive-sha256` 行，不是 `installedEnv` 为空），新增 `EnvUpdatePolicy` 纯决策/确认弹窗/取消恢复/安装失败恢复旧会话，Rust HTTP 分片续传与镜像单路慢速换源后，真机 UI 完整走通两轮 192MB 全量下载+安装（直连一轮；代理屏蔽直连、ghfast DNS 失败后经 gh-proxy.org 镜像一轮），并修复进度轮询在读 `.part.total` 时的 TOCTOU（`RootfsDownloader.readMarkerTotal`），最终 marker 为 `env=64e5e26d4fbe48f3` / `archive-sha256=da37be1d…`）
23. **Rust 依赖瘦身（2026-12-19 定案，只换划算的三项）**：`hex`（几十行）、`pollster`（block_on，几十行）、`num-bigint`/`num-traits`（Ed25519 改第一方定长 `[u64;4]` 256 位算术，约 200 行，更快更可控）→ 第一方自研，改完重编 `libzd_jni.so` 并同步 `PROVENANCE.md`/指纹门禁；`libc`/`jni`/`sha2`/`tar`/`flate2`/`ruzstd`/`wgpu` 保留第三方（平台 ABI 或复杂编解码器，自研不划算）。（2026-12-19 已实现：新增 `rust/core/src/hexcodec.rs` 替换 `hex`；新增 `rust/scene3d/src/block_on.rs` 以 std `Wake` + park/unpark 替换 `pollster`；`ed25519.rs` 改为第一方定长 `[u64;4]` 256 位算术（模 p=2^255-19 快速约减 + L 约减，新增真实 `rootfs/agents.json`+签名验签回归锁）；`Cargo.toml` 与锁文件删除直接依赖 `hex`/`pollster`/`num-bigint`/`num-traits`（`num-traits` 仅剩 `wgpu→naga` 传递依赖，项目代码无直接依赖）。核心单测 140 项通过（Ed25519 8 项、hexcodec 1 项），scene3d 编译通过；`libzd_jni.so` 重编为 7,429,336 B / `e8e2c4c8e47e3e52539bb99fbca6739223fdee0508693375bbe05adb5fa5683a`，4 个 PT_LOAD 均 0x4000 对齐；`PROVENANCE.md` §4 与第 12 条已同步）
24. **去 OkHttp：自研 HTTP/1.1 + rustls（2026-12-19 定案，方案见 §6.3，2026-12-20 已落地）**：HTTP 协议层第一方 Rust 自写，TLS 用 `rustls` + `rustls-platform-verifier`（复用 Android 系统证书库）；不引 reqwest/hyper/tokio，不自研 TLS。**必须把现有网络加固补丁一并迁入 Rust 网络层，不能只写个能发 GET 的客户端**：①镜像策略（`GithubMirror`）：直连放首位、下载链与 git 智能 HTTP 链分开（`DOWNLOAD_CHAIN` 不转 git 协议，不能塞进 clone 链）、镜像地址不二次套娃；②`RootfsDownloader`：慢速换源（前 15s 宽限、192 KB/s 阈值、仅还有备用源时中止）、大文件 25s `readTimeout`、残件保留交给下一源续传、完成后 SHA-256 校验、失败分类诊断；③`GitAccel`：仅 clone/fetch/pull/ls-remote/submodule/archive 等读操作走镜像，push 永远直连 github.com，不写全局 `insteadOf`，设 `http.version=HTTP/1.1` 规避代理/中间设备掐断 HTTP/2；脚本生成收归 Rust（随第 25 项删 Kotlin 备用实现）；④`EnvSelfHeal` / `env.ensure_dns`：`resolv.conf` 多 DNS + 重试参数自愈与 `hosts` 兜底；⑤Rust HTTP 客户端补齐 OkHttp 现有能力：系统代理/VPN（含 `CONNECT`）、DNS 与 IPv4/IPv6 回退、重定向（含 GitHub Release → `objects.githubusercontent.com` 跨域且不泄露 Authorization）、keep-alive 连接池、连接/读取超时与重试、流式下载中触发速度守卫、取消与退后台内存清理、Range 断点续传；⑥验收：现有 `GitAccelTest` / `RootfsDownloader` 速度与续传 / `UrlTransformTest` / `EnvSelfHealDnsTest` 等策略单测迁到 Rust 对等通过，真机跑通 GitHub 索引与资产下载、慢速换源、断流续传、代理环境、镜像失败回退，性能不低于 OkHttp 基线后再删 OkHttp/Okio（MPL-2.0 随之退出），不得保留 Kotlin 备用 HTTP 实现。（2026-12-20 已落地：自研 HTTP/1.1 + rustls/rustls-platform-verifier 编入 `rust/core/src/http.rs`（12 单测：302/chunked/206/416/超时/慢速换源/分片降级/4MiB 上限/取消/代理/连接池），Kotlin `RootfsDownloader`/`GithubMirror`/`AgentManifest` 改 Rust 薄壳并删除 OkHttp/Okio 与 MPL-2.0（许可证/NOTICE/随包 assets/门禁已同步）；`ZhengdaoApp.onCreate` 调 `CoreNative.httpInit(this)`，proguard 保留 `org.rustls.platformverifier.**`；`assembleRelease` 已通过且 APK 内无 okhttp/okio 类与 MPL 资源；`libzd_jni.so` 13,074,408 B / `db088cff…8506`，PROVENANCE 已同步。2026-12-20 真机复跑修复：Android 17（SDK 37）上上游 AAR 0.1.1 的 `CertificateVerifier` 在 `checkServerTrusted` 通过后又用 `PKIXBuilderParameters(AndroidCAStore)` 二次校链，抛 `CertPathValidatorException` 并统一映射成 `Revoked`，导致所有 HTTPS 抓取失败；改为本仓第一方薄桥 `app/src/main/kotlin/org/rustls/platformverifier/{CertificateVerifier,VerificationResult}.kt`（只调用系统 `X509TrustManagerExtensions.checkServerTrusted`，不随包引入上游 AAR；`native-core` 的 AAR 依赖与 `settings.gradle.kts` 的 cargo-maven 仓库块移除，`THIRD-PARTY-LICENSES.md` 同步）。真机验收：GitHub rootfs 索引 HTTPS 抓取并验签通过（`RootfsIndexFetcher: 索引验签通过`）；aarch64 真机 shell 运行 `zhengdao_core` 的 12 项 `http::tests` 全绿（302/chunked、206/416、断流续传、慢速/退避、代理绝对 URL、分片降级、取消、连接池、超时分类），全量 core 单测 164/168 通过（4 项因 `/data/local/tmp` SELinux 禁硬链接的环境限制失败）；2026-12-20 晚补齐 UI 验收：旧 marker（实际 `env=04c641b0f3ec4825`，非 `installedEnv` 为空）触发更新有确认弹窗与取消恢复，直连一轮 192MB 分片下载+安装成功，代理屏蔽直连 GitHub 且 ghfast.top DNS 失败后自动切到 `gh-proxy.org` 镜像完整下载 192MB+安装成功（新 `env=64e5e26d4fbe48f3` / `archive-sha256=da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`）；顺带修复镜像下载 100% 后进度轮询读 `.part.total` 的 TOCTOU，新增 `RootfsDownloaderProgressRaceTest`，aarch64 `http::tests` 14/14 通过）
25. **清掉 Kotlin 双实现 / 静默回退，统一 Rust 单实现（2026-12-19 盘点，2026-12-20 已完成清单项；保留项见下）**：同一逻辑不许 Kotlin、Rust 各留一份（两边漂移就会反复打补丁），Rust 不可用一律**明确失败**（与 T1 同口径，fail-closed）。本节是 §6.0「能不用 JVM 就不用」红线的存量清理清单，样板见 `/tmp` 管理（`tmpmanager.rs` + `GuestTmp.kt`，commit `4146bbd`）和 `link_fallback` 纯 Rust 降级链（commit `a98a4b5`）：（2026-12-20 已完成清单项：Ed25519/Docx/EnvSelfHeal/GitAccel/CacheCleaner/HermesEnv prune/AgentManifest/ProotLauncher 启动脚本文本/Banner/UV shim/repair 脚本全部改为 Rust 单源或 Rust-only（无回退，Rust 不可用 fail-closed）；`hermes_env_repair.sh` 移入 `rust/core/assets/`；迁移的 Kotlin 测试删除或加 JVM Assume（`StorageAuditTest` 目录体积统计依赖 `fs.file_lengths`）；`:app:testDebugUnitTest :terminal-core:testDebugUnitTest` 通过）
    - `terminal-core/.../crypto/Ed25519.kt`：删 Kotlin 版 Ed25519 与「平台对拍/回退」，`Ed25519Verify` 只走 Rust 核心；单测用 RFC 8032 向量对 Rust 实现；
    - `terminal-core/.../terminal/EnvSelfHeal.kt`：删 `ensure_dns` / `ensure_timezone` / `ensure_uv` / `ensure_hermes_wrappers` 的 Kotlin 回退与内嵌脚本常量，只调 `env.*` op；
    - `terminal-core/.../terminal/GitAccel.kt`：删 `wrapperScript()` 里的 Kotlin 备用脚本与 `merge_config` 回退，只调 `gitaccel.*`；
    - `core/.../doc/DocxTextExtractor.kt`：删 `readDocumentXml` / `xmlToText` 等 Kotlin zip+xml 回退，只走 `docx.extract_*`；
    - `terminal-core/.../rootfs/RootfsDownloader.kt`：删 `platformSha256Of` 平台回退（随手拼进第 24 项）；
    - 生成 guest 脚本文本（`CacheCleaner` 的 `zzclean`、`HermesEnv` 的 repair 脚本、`ProotLauncher` 的启动文件铺设等）统一由 Rust 产出/收进 Rust 会话宿主；`HermesEnv` 的 uv/repair 打补丁逻辑是否随 P2 直下包渠道淘汰，须先按第 31 项在真机验证后再决定，未验证前不得删除；
    - `AgentManifest.kt` 的抓取 + 验签 + JSON 解析并进 Rust（随第 24 项 HTTP 一起收口），Kotlin 只留数据模型；
    - 保留在 Kotlin 的只有 Android 平台接口本身：Compose UI、Activity/Service/通知、权限/SAF、剪贴板、SharedPreferences、生命周期。
    - 2026-12-20 收尾判定：清单项已完成。**有意保留、不阻断**：`CoreNative` / `ZdTermNative` 等 Kotlin 薄门面（仅做 JNI 转发与少量参数/JSON 整理，用于稳定既有调用点；核心逻辑不含 Kotlin 双实现，唯一残留是未在生产路径被调用的 `CoreNative.sha256Hex` 兼容 helper），以及 `HermesEnv` 的 `facts.json` 检查/宿主侧恢复编排（见第 31 项）；Android 平台接口按上行保留。
26. **自研 JNI 绑定替换 `jni` crate（2026-12-19 盘点，2026-12-20 已落地）**：`zdjni` 只用了 JNI 的一小撮接口（`GetStringUTFChars`/`NewStringUTF`、数组长度与读写、`Call*Method`、`NewGlobalRef`、`FindClass`、`ThrowNew`、`ExceptionCheck/Clear` 等）；按 NDK `jni.h` 的稳定 ABI 自写一套最小 Rust 绑定（JNIEnv 函数表 + 类型别名 + modified UTF-8/CESU-8 字符串转换 + 引用/异常封装），删掉 `jni` crate 及其传递依赖；入口导出保持 `extern "system"` 与现有 63 项 JNI 描述符一致（走现有描述符门禁 + 指纹门禁），重编 `.so` 同步 `PROVENANCE.md`。`libc`/`wgpu`/编解码类 crate 仍保留。（2026-12-20 已实现：新增 `rust/zdjni/src/jni_compat.rs` 第一方最小 JNI 绑定（JNIEnv/JNIInvokeInterface 槽位对照 NDK r27 jni.h，覆盖字符串/数组/方法调用/GlobalRef/异常/Attach），`zdjni` 不再直接依赖 `jni` crate；`rustls-platform-verifier` Android 初始化经 `rust/core/src/android_jni.rs`（jni 0.21 仅作 core Android 目标依赖保留，已登记 ALLOWED_PREFIXES 与 UNSAFE-AUDIT）；84 项导出/描述符门禁通过，`libzd_jni.so` 重编并同步 PROVENANCE。2026-12-20 真机加载/终端启动/HTTPS 索引抓取回归通过）
27. **减少 JNI 往返（性能项，2026-12-19 记入，2026-12-20 已落地）**：真正的开销不是 `jni` crate 封装本身（第 26 项对性能影响很小），而是**过边界次数 + 每次过界的数据分配/编码**。现状热点：`TerminalRow.fromNative` 每行每帧 3 次 JNI（`nativeGetRowText` 返回 Java String 走 UTF-8→CESU-8、`nativeGetRowStyles` 新 `LongArray`、`nativeGetRowLinks` 再编字符串），约 60 行 × 3 = 180 次/帧。改法：①`zd_vt` 出整屏快照 op，一次 JNI 调用拷完文本+样式+链接（UTF-16 `short[]` 或直接对 DirectByteBuffer 写入，避免每行建对象）；②Kotlin 侧复用缓冲、只重绘脏行（Rust 记 dirty 行号位图）；③新增的「管家」/终端管理高频调用走二进制数组通道，JSON 字符串只留低频一次性操作；④Rust→Kotlin 回调合并节流（进度/状态 1Hz 或按变化量）。可用 `TerminalRow` 快照与 `CoreNative.op` 返回前做基准测试对比。（2026-12-20 已实现：新增 `nativeFillScreen(handle, firstRow, rowCount, out: ByteArray)` 一次 JNI 填整屏/区间打包快照（UTF-16LE 文本 + u64 样式 + UTF-8 链接 + Rust 行哈希比较生成的 dirty 行位图），Kotlin `TerminalBuffer` 复用 ByteArray、整屏每帧只过界一次并按 dirty 复用 TerminalRow；进度回调增加 1Hz 合并节流；整屏渲染真机帧率验收见下；终端管理低频 JSON 通道保留，高频已走二进制快照；2026-12-20 真机验收：PGT-AN10 连续输出 8000 行（含颜色序列与中文换行），1.4s 输出完成并显示末尾行；gfxinfo 总 176 帧、janky 6.25%、p50 5ms / p90 10ms / p95 18ms / p99 24ms、Missed Vsync 0）
28. **JNI 桥收口（2026-12-19 记入，2026-12-20 已收尾）**：桥本身已是第一方代码（`ZdJni.kt` 288 行 + `rust/zdjni` 约 3,200 行），但形态偏散：75 个 `external fun` 与 68 个 `Java_com_example_zhengdao_zdjni_ZdJni_*` 出口靠手工两边对齐，另有 `nativeOp(op,a,b,c,d)` 字符串 JSON 通道（约 80 个 op）并存，`CoreNative`/`ZdTermNative` 等 Kotlin 门面只是薄转发。收口方案：①建一张单一来源的桥清单（函数名+签名+说明），用脚本生成 Kotlin `external` 声明、Rust `extern "system"` 出口壳、描述符门禁和文档，消灭手工并行；②高频调用改单一二进制入口（opId + 打包载荷走 `DirectByteBuffer`/数组），JSON 字符串只留低频一次性操作（与第 27 项一起做）；③删掉纯转发的 Kotlin 薄层和加载失败回退（随第 25 项）；④JNI 本身保留——它是 Android 上 Rust↔Kotlin 唯一稳定进程内通道，不引 UniFFI 等第三方绑定层（反而带回 proc-macro 依赖且底下还是 JNI）。（2026-12-20 已落地单一来源清单：新增 `tools/jni-bridge.tsv`（84 项：name/descriptor/Kotlin 声明/Rust 文件/说明）与 `tools/jni_bridge_manifest.py`，`--generate` 生成 ZdJni.kt external 声明区、`rust/zdjni/src/bridge_generated.rs` 描述符表与 `docs/JNI-BRIDGE.md`，`--check` 接入 CI；`check_jni_signatures.py` 84 项通过。**有意保留（非阻断）**：CoreNative/ZdTermNative 等 Kotlin 薄门面仅转发到 ZdJni/整理参数，以稳定既有调用点；未引入 UniFFI）
29. **proot 加固与回归矩阵（2026-12-19 盘点，2026-12-20 已完成，含真机验收）**：`zd_proot` 已是纯第一方（约 4,400 行：tracer 2,574 / loader 716 / path 529 / elf 209 / scratch 190 / main 168），第三方只剩 `libc`（系统调用 ABI，不替换），Termux proot 四件套已清零；没有「再自研替换」的空间，剩下的是可靠性。与 P0 第 8/9 项配套：①把 tracer 已处理的 syscall 清单及语义（openat/openat2/statx/faccessat2/fchmodat2/renameat2/execveat/linkat/symlinkat/unlinkat/bind/connect/SO_PEERCRED/`-0` 伪 root 等 40+ 项）写成对照表，每条配一个回归夹具并纳入 aarch64 CI；②把近期真机反复修的高风险路径固化为回归：fork/clone 子进程状态交接、execve/execveat 切 loader、link2symlink 普通文件降级复制、`process_vm_readv` 跨页部分读、mmap 页大小、路径翻译边界（AT_FDCWD/dirfd/长路径/非 NUL 结尾）；③未覆盖的新 syscall（如 clone3 等）明确 fail-closed 或透传策略并留痕，避免静默绕过翻译；④trace 调试开关与日志只在调试构建开启，发布构建零额外开销。（2026-12-20 已落地：新增 `docs/PROOT-SYSCALL-MATRIX.md` 逐项列出 tracer 已处理 syscall 语义与回归夹具（fork/clone 交接、execve/execveat loader、link2symlink 普通文件复制、process_vm_readv 跨页、mmap 页大小、路径边界）；未覆盖 `clone3` 显式 `ENOSYS` fail-closed（含单测 `clone3_is_explicitly_unsupported_with_enosys`）；`trace` 调试开关仅在 debug 构建 + `ZD_PROOT_DEBUG` 开启；`libzd_proot.so` 重编 700,200 B / `4990f29e…137b`，ProotBinaries.PINNED 与 PROVENANCE 已同步；aarch64 CI 由 `proot-integration-arm64` 执行）（2026-12-20 补齐：`docs/PROOT-SYSCALL-MATRIX.md` 扩为 58 条唯一 syscall 对照（含编号、语义、逐条 PASS/unit/integration 夹具引用）与高风险矩阵；`tools/proot-fixtures/{syscall_matrix,seccomp_reset,thread_clone}.c` + 集成脚本真实执行；新增 `tools/check-proot-matrix.py` 校验表行数 ≥40、PASS 标记真实存在、unit 测试函数存在、integration 标记在脚本可达，并接入 CI；`libzd_proot.so` 已重编同步。2026-12-20 真机验收：PGT-AN10（Android 17）上 `SO_PEERCRED` 读到 pid=15409 uid=0 gid=0 rc=0；`--link2symlink` 跨 `/sdcard/Download` 独立复制成功（`copy_is_regular=yes copy_is_symlink=no copy_mode=660`，删源后保留、EEXIST 不覆盖；同文件系统 `/root` 受 Android SELinux 限制回退为独立复制、inode 不同）；`/root` 与 `/sdcard/Download` 各 25 轮递归 find/grep 全部成功无 EXDEV）
30. **unsafe 边界审计与收口（2026-12-19 记入，2026-12-20 已完成）**：目标**不是追求零 `unsafe`**（JNI/FFI、ptrace/mmap/ioctl 等本来就必须 unsafe），而是把它控制在少而集中、前提写清、可审查的薄边界内。①盘点 `rust/` 现有 `unsafe`（proot/tracer、proot/loader、proot/probe、pty、core/tmpmanager、core/prootexec、zdjni 等），按风险分级：优先看用户输入/路径可达的 proot 路径翻译与 `process_vm_readv`/`vm_write`、zdjni 裸指针/句柄表、tmpmanager 路径与权限；其次 pty/session、scene3d。②**规矩**：新增 `unsafe` 只允许出现在专用 FFI/syscall 薄封装模块，必须写 `// SAFETY:` 说明不变式与调用前提，业务层禁止直接写 `unsafe`；每个边界对外只暴露安全 Rust API，unsafe 块尽量缩小并配单测/边界断言；上层 crate 能 `#![forbid(unsafe_code)]` 的就禁。③**门禁**：CI 检查新增 `unsafe` 是否位于允许目录并带 SAFETY 说明，提交说明写理由；不把 `cargo geiger` 等第三方工具设为硬依赖（可选辅助）。④**验收**：出一份 unsafe 清单（文件/位置/不变式/风险级别/审查结论），高风险模块逐块复核并补关键边界测试，真机回归随第 29 项，新增裸 unsafe 门禁进 CI。不作为 P0–P4 阻断项，但 P5 收尾前完成。（2026-12-20 已实现：盘点 `rust/*/src` 共 145 处存量 `unsafe`（17 个文件），新增 `docs/UNSAFE-AUDIT.md` 按文件记录处数/风险级别/边界不变式/审查结论，并逐项复核 proot tracer/loader、tmpmanager、zdjni 入参、pty/session/prootexec 等高风险边界；新增 `tools/check-unsafe.py` 与 `tools/unsafe-baseline.tsv`：新增 `unsafe` 只许出现在 11 个登记薄封装模块且上方 3 行内必须有 `// SAFETY:`，存量按文件+代码行文本计数豁免（挪行不误报、新增同文本行会计数超限失败），未登记业务模块出现 `unsafe` 直接红；`rust/vt` 加 `#![forbid(unsafe_code)]` 并 `cargo check` 通过；门禁接入 CI 与 README 命令清单，本机 `check-unsafe.py` / `check-purity-and-deps.py` 均通过）
31. **Hermes 兼容修复补丁保留与 Rust 收口（2026-12-19 记入，2026-12-20 已收尾；有意保留与设备遗留见下）**：Hermes 现在依赖多项 Android/proot 补丁；后续重构、P2 直下包渠道、去 OkHttp、清 Kotlin 双实现时**不得静默丢弃**。逐项确认在 P2 渠道下是否仍需要，仍需要的统一收归 Rust 生成/执行（不再留 Kotlin 内嵌脚本双份），并纳入真机回归：①**proot 层**：`SO_PEERCRED` 在伪 root `-0` 下把 peer uid/gid 改写为 0，修复 `Error: Gateway inaccessible: unsafe_control_peer`（T7）；`--link2symlink` 下 SELinux 拒 `linkat` 时普通文件改 `O_EXCL` 独立复制而非悬空软链，修复 `hermes update` 永久报已有更新运行中（T12）；随第 29 项补回归。②**安装脚本补丁**：`HermesInstallScript` / `hermes.patch_gateway`——proot 无 systemd，官方 `install.sh` 的 `hermes gateway install` 会报 `Service installation not supported on this platform` 并导致整包误判失败；需幂等打补丁并把 gateway 安装失败降级为提示手动 `hermes gateway run`，官方脚本更新后重新校验是否仍匹配（AppImage/直下包渠道同样覆盖）。③**依赖环境修复**：`HermesEnv`——`facts.json` 必须写 guest 视角路径（`/root/...`）并正确映射回宿主文件；坏依赖代指针修复/备份、陈旧锁清理（`.recovery.lock` / `.repair-incomplete` / `.hermes-update-in-progress.lock`）；`hermes-env-repair.sh` 只落 App 私有目录（guest `/root/.zhengdao/scripts/`）。④**uv 硬链接规避**：`/etc/uv/uv.toml` 设 `link-mode=copy`（belt），主防护是 `ensureHermesUvWrappers` 扫描所有 `uv-*` 目录（不钉版本；真身挪 `uv.real`、原路径放 shim 强制 `UV_LINK_MODE=copy`），`ProotLauncher` 每次启动巡检；避免 `hermes pm install` 报 `failed to hardlink ... Operation not permitted`。⑤**路径与缓存**：`/usr/local/bin/hermes` 软链到 `/root/.local/bin/hermes`，`/usr/local/bin` 经 `zz-local-bin-path.sh` 进 PATH（Debian `/etc/profile` 会重置 PATH）；uv/npm/pip 缓存必须全部留私有 f2fs、不能 bind 到共享存储（FUSE 无 symlink/flock/chmod+x；2026-12-22 真机实测修正早先「npm/pip 可进公共区」的误判）。⑥**网络补丁**：`GitAccel`（clone/fetch/pull 等读操作走镜像、push 直连、HTTP/1.1）、`zz-npm-registry.sh`（`NPM_CONFIG_REGISTRY=https://registry.npmmirror.com`，按有效赋值行判重不误认注释）、DNS 自愈；随第 24 项迁入 Rust 网络层。⑦**验收**：真机 `hermes --version`、`hermes gateway status`（运行中、无 `unsafe_control_peer`）、`hermes update`（能过锁并完成网络拉取）、`hermes pm install/repair`（不报硬链接 EPERM）、重装/搬家后 facts.json 路径正确；P2 若改直下包先验证上述项仍适用再决定去留。（2026-12-20 已确认并留档 `docs/HERMES-PATCHES.md`：①proot SO_PEERCRED 与 link2symlink 补丁保留并配单测；②systemd 降级走 `hermes.patch_gateway`；③repair 脚本/uv wrappers/AI 缓存等脚本正文已收归 Rust，facts.json 检查仍由 Kotlin 编排；④uv copy 模式与 wrapper 巡检保留；⑤/usr/local/bin/hermes 软链与 zz-local-bin-path 由 Rust `proot.startup_script` 产出；⑥GitAccel/npm registry/DNS 自愈为 Rust 单源；⑦真机验收（hermes --version/gateway status/update/pm install/repair/facts 路径）见下方 2026-12-20 真机复跑记录，未验证前不删任何补丁）（2026-12-20 补齐 #31① 回归：`SO_PEERCRED` 伪 root 改写由 `syscall_matrix.c` 的 `PASS(getsockopt_so_peercred)` + 脚本 `zd-dirfd --peer` 双覆盖；`--link2symlink` 普通文件独立复制由脚本在 `/dev/shm` 跨文件系统真实触发 EXDEV 回退（校验普通文件/0600 权限/删除源后内容保留/EEXIST 不覆盖，并校验同文件系统硬链接 inode 不变），补 `policy.rs` errno 集合单测；`docs/HERMES-PATCHES.md` 已同步。2026-12-20 真机验收：设备遗留 2026-12-19 中断的 `hermes update`（`/root/.hermes/.hermes-update-in-progress.lock` 与 paused-gateway claim，git 树 `flake.lock`/`pm/uv.lock` 被删除），先用仓内 `hermes_env_repair.sh` 恢复两文件并清 in-progress lock，之后 `hermes --version` rc=0（Hermes Agent vgit.3158e07 / Python 3.14.9 / OpenAI SDK 2.54.0）、`hermes pm status` rc=0；`hermes update --check` 能解析到 stable v1.0.7，但自动续跑旧 update 时因遗留进程锁报 `RuntimeError: an update is still running`（rc=124）；`hermes gateway status` rc=0 但提示上次 update 拉起的新代码未重启 gateway / stale `gateway_state.json`，gateway 未处于运行态。属旧设备中断更新遗留，非本次 proot/Native 回归；repair 脚本恢复是手推执行，App 内 `HermesEnv.writeRepairScript` 尚无调用点，后续需补 UI wiring 或清理旧 update journal；**收尾口径**：`HermesEnv` 的 `facts.json` 检查与宿主侧恢复编排留在 Kotlin 属有意保留、不阻断（Rust 负责脚本正文与 guest 侧修复），`writeRepairScript` 无调用点记为可选后续；旧设备 update journal/gateway stale 属设备状态遗留，非代码阻断，未验证前不删补丁）

### 6.2 终态栈（还剩哪些第三方）

- **第一方**：Kotlin / Compose（UI 与交互）＋ 自研 Rust（`vt` / `pty` / `proot` / `probe` / `core` / 新会话宿主 / `/tmp` 管理 / `scene3d` / `zdjni`）。
- **无法去掉的第三方**：Android 平台与 AndroidX / Compose / Kotlin 标准库（必须）；Rust crates（`libc` / `ruzstd` / `tar` / `flate2` / `sha2` / `wgpu` 等，MIT / Apache-2.0；`hex` / `pollster` / `num-bigint` / `num-traits` 已按 P5 第 23 项改第一方，`num-traits` 仅作为 `wgpu→naga` 传递依赖保留；`jni` 按 P5 第 26 项改第一方；`rustls` + `rustls-platform-verifier` 按 P5 第 24 项接 TLS）；字体 JetBrains Maple Mono NF（OFL 1.1）；Debian rootfs 用户态（bash / coreutils / apt / dpkg / nodejs / python3 等）；各家 AI Agent 本体（第三方二进制或脚本，我们只做管理）。OkHttp/Okio 已按 P5 第 24 项删除（MPL-2.0 随 Public Suffix List 数据退出）。
- **已消除**：Termux 全部（源码/二进制已清零，且不再做任何兼容）；tmux（P0 后二进制、代码、文案、测试全无）；egui（不用）；GPL/LGPL 预编译原生二进制（为零）。

### 6.3 去 OkHttp 方案（2026-12-19 定案，2026-12-20 已落地，见 P5 第 24 项）

> 用户定：选路线 1（自研 HTTP + rustls）。本节保留为定案与验收依据；已于 2026-12-20 按本方案落地。

- **目标**：删掉 OkHttp / Okio / MPL-2.0（Public Suffix List）义务；把下载逻辑从 `terminal-core/.../rootfs/RootfsDownloader.kt`（约 640 行）迁到 Rust（新 `rust/http` 小 crate 或并入 `rust/core`，编入 `libzd_jni.so`），Kotlin 侧只留同名薄壳（`download`/`fetchBytes`/`fetchText`/`sha256Of`/`verifySha256` 保持签名不变，调用点零改动；`sha256Of` 的 Rust 路径已存在，平台回退可留）。
- **TLS**：`rustls` + `rustls-platform-verifier`（Android 上走系统证书库/TrustManager）。**不自研 TLS**；不引 `reqwest`/`hyper`/`tokio` 重栈，保持同步阻塞 I/O + 线程模型与现状一致。
- **协议层自研范围（HTTP/1.1）**：请求/响应解析；`Content-Length` 与 `chunked`；`Range`/`206`/`416`；301/302/303/307/308 跟随（跳数上限、https→http 拒绝）；SNI、超时（连接 20s，读 60s / 大 25s）；流式读取、进度回调节流 512KB、取消；连接池可清空（`releaseIdleResources`）。
- **行为对齐清单（照 `RootfsDownloader.kt` 逐项保留）**：
  - 多候选 URL 依序尝试；每源最多 3 次 + 指数退避（800ms 起、上限 8s）；
  - 慢速看护 `SpeedGuard`（192KB/s 阈值、15s 宽限、最后一个候选永不中断）；
  - `.part` Range 续传；HTTP 416 删残件重下；提前中断报错；
  - 分片下载：全新且远端支持 Range 且总长 ≥16MiB 时 4 连接并行，任何探测/分片失败静默退回单连接；`.part.s0…s3` 残片清理与合并；
  - `fetchBytes` 4MiB 流式上限（不信 Content-Length）、`fetchText` 强制 UTF-8 + `trimEnds` 可关（验签走 `fetchBytes`）；
  - 异常分类：`DownloadFailed` / `ShaMismatch` / `SlowTransfer` / HTTP 错误 / 超时 / 断连；`sha256Of` 走 Rust 核心优先。
- **测试与验收**：Rust 侧本地 TCP 测试服（可加自签 TLS）覆盖 302、chunked、206/416、提前中断、超时、慢速换源、分片降级、4MiB 上限；Kotlin 现有 `InstallShaGateTest` 等注入点不动；`assembleRelease` 无误；APK 内无 okhttp/okio；`THIRD-PARTY-LICENSES.md` 删除 OkHttp 与 MPL-2.0 正文/NOTICE（若 MPL 仅此一处）；重编 `libzd_jni.so` 并同步 `PROVENANCE.md` 与指纹门禁；真机走一遍 rootfs 增量下载 + 断网续传 + 镜像换源。
- **排期**：P5 第 23 项（hex/pollster/num-bigint）已完成；随后做第 24 项；动工前先确认 rustls 依赖树许可证（MIT/Apache/ISC，无 MPL）并登记。
- **命名备忘（2026-12-20，用户定）**：第一方 HTTP/1.1 客户端统一命名为 **`zdhttp`**（Rust crate/模块名用 `zdhttp`，实际实现已收尾并重命名为 `rust/core/src/zdhttp/` 模块，见 §6.4）；后续代码注释与文档不再自称为「自研版 OkHttp」，改为「证道 HTTP/1.1 客户端（zdhttp）」；历史台账、PROVENANCE 与许可证中提及 OkHttp/Okio 的字样仅作为依赖已移除的审计记录保留。

### 6.4 P5 追加 · zdhttp HTTP/1.1 客户端补齐（2026-12-20 落地，已随 v0.2.0 发版）

> 用户追加：让第一方 Rust HTTP 够格当「主仓替代候选」（不改主仓），并顺手完成 `zdhttp` 改名落地。

- **改名落地**：删除 `rust/core/src/http.rs`，迁入 `rust/core/src/zdhttp/{mod.rs,dns.rs,multipart.rs,sse.rs,oauth.rs,hf.rs}`；`lib.rs` 导出 `pub mod zdhttp;`，`ops.rs` / `agents.rs` / `rust/zdjni/src/http_api.rs` 改调 `zdhttp`；User-Agent 改为 `zdhttp/1.0`。JNI 导出名与描述符不变（84 项门禁通过）。
- **请求/响应**：`Body::{Empty,Bytes,Multipart}`；POST/PUT/DELETE；`application/x-www-form-urlencoded`、`application/json`、自定义与重复请求头；响应保留 `raw_headers` + `headers_all(name)`（重复 Set-Cookie 不丢）；gzip/deflate 流式解压（`BodyDecoder`，压缩响应不复用连接池）；大响应流式读取与 `read_body_cancellable`；超时/取消；301/302/303 改 GET 丢 body、307/308 同源保留 body、跨域带 body 拒绝、跨域去 Authorization/Proxy-Authorization/Cookie/Host、https→http 拒绝。
- **SSE**：`SseParser` 增量解析 `data:`/`event:`/`id:`/`retry:`、多行 data、注释/心跳、UTF-8 跨块；`stream_sse` 逐事件回调、取消、`Last-Event-ID` 条件重连、非幂等请求不重放。
- **multipart**：`Multipart` 随机 boundary、`escape_param` 去 CR/LF/NUL 并转义引号/反斜杠、文件 part 按 64KiB 流式写出、`content_length` 预计算。
- **OAuth**：PKCE S256（RFC 7636 向量）、state 随机与常量时间比较、`127.0.0.1` 随机端口 loopback 回调（state 错 400 拒收）、`exchange_code` / `refresh_token`（form POST + `follow_redirects=false`）、401/403/429/400 错误归类、`TokenSet` Debug 脱敏。
- **外网强化**：`ProxyKind::{Http,Socks5}`（含 `socks5h://` 域名 CONNECT）；`connect_tcp_addrs` Happy Eyeballs + IPv6/IPv4 交错；`dns.rs` 支持系统 / DoH / DoT、TTL 缓存、多解析器回退、失败后强制重解析（默认系统解析，保持既有行为）；`send_with_retry` + jitter 重试（仅幂等方法）、429 `Retry-After`、`CircuitBreaker`（连续失败 3 次冷却 60s）；`HttpResponse.trace` 记录每跳 URL（去查询串）/状态/耗时/动作；条件请求 304。
- **Hugging Face 下载**：`hf.rs` 默认端点顺序 `huggingface.co → hf-mirror.com → modelscope.cn`，支持重定向到 cdn-lfs/xet（跨域去 Authorization）、Range 续传/分片、ETag/If-Modified-Since（本地无文件时 304 自动回退无条件重取）、LFS oid SHA-256 校验、401/403/429 分类与 429 `Retry-After` 退避、`HF_TOKEN` 仅输入/环境读取且只发官方域（第三方镜像一律剥 Authorization）、失败保留 `.part` 供续传。
- **单测**：`zdhttp::` 43 项本地 TCP 测试在真机 aarch64 全过（含原 14 项下载加固测试零回归）；另有 3 项 `#[ignore]` 外网实测（GitHub / 公共 SSE / HF 直连与 hf-mirror）。外网实测读数（2026-12-20，Linux 云主机）：GitHub raw 13 B / sha256 `03ba204e…ab340` / 1.07 s；SSE `postman-echo.com/server-events/2` 2 事件 / 136 B / 4.19 s；HF 直连 631 B / sha256 `8feeb7fe…2faef` / 3.73 s，hf-mirror 631 B / 同 sha256 / 4.66 s。真机在 43 项单测通过后 adb 断开，3 项外网实测未能在真机复跑。**未做/可选**：HTTP/2（需求标注可选，未实现 ALPN）；DoT 仅有 wire/解析测试与真实 DoH 回退测试，未做本地 DoT TLS 测试服；OAuth 未与真实 provider 联调。
- **产物**：`libzd_jni.so` 重编并同步 `PROVENANCE.md` §4（当轮 `versionCode`/`versionName` 未改；随后随 v0.2.0 发版，见 §6.13）。

### 6.5 未完成 / 待验收清单（2026-12-20 汇总，2026-12-23 复核）

> 口径：只列「明确未做」或「已完成但还差真机/外部条件验收」的事项；已关闭条目里的单项测试覆盖说明仍留在原条目，不重复列。完成一项就在此划掉并回填证据。
> **2026-12-23 核账**：已关闭项保持 ✅ 标注；补齐此前散落在旧报告/审计里的未挂账项（A9–A10、B13–B14、E1–E2）；核对 GitHub Releases 最新 rootfs 仍为 `rootfs-13.8-2026.12.19`，GitHub open issues/PR 为 0。

**A. 等待设备 / 外部条件的验收**
1. **zdhttp 真机外网实测**：`zdhttp::live_tests` 的 3 项 `#[ignore]` 实测（GitHub raw、公共 SSE、HF 直连＋hf-mirror）仅在 Linux 云主机通过；真机 43 项本地单测通过后 adb 断开，外网 3 项未在真机复跑。
2. **T1 / T3 / T4 残余安全负例**：T1 设备读数与 0.1.5 回退复验；T3 索引验签真机实证（改一字节被拒／删 `.sig` 被拒／正确通过）；T4 增量更新端到端已复测通过（§三 T4），仍欠 rootfs 包内 `ShaMismatch`（正常链路会先被缓存命中校验或本地包验签挡下）与增量补丁 sha256 不符硬失败路径的真机实证。
3. **T2 设置页三处真机复验**：清缓存读数、改字号生效、按下确认重装尚未拍满。
4. **P4 第 19 / 20 / 21 项真实 ACP Agent 联调**：设备尚未安装真实 codex-acp / AGY 等 Agent；真实 Agent 的 initialize、工具/diff、fs/terminal、权限、模式切换、斜杠命令，以及 OAuth／设备码登录流程端到端真机联调待做（目前仅以 Mock ACP 验收；Hermes 终端 TUI 真机验收见 §6.15，但不属于 ACP）。**2026-12-23 口径**：T23 方案已定将下线 ACP 原生入口（§7.5），T23 落地前仍留账；T23 完成后随入口下线一并关闭，不再补真实 ACP Agent 联调。
5. ~~**P2 第 16 项收尾**~~ **✅ 已关闭（2026-12-21，Hermes AppImage 路径收口）**：新签名 `rootfs/agents.json` 已发布（`c63365b`），App 清单刷新触发已修（`6408e10`）；Hermes AppImage `--appimage-extract` 直下解包代码已落地并写入 `docs/AGENTS-MANIFEST-RELEASE.md` §4（`75076f8`/`ba8ebfc`）。2026-12-21 下载并解包官方最新稳定版 `v1.0.8` linux-arm64 AppImage（`HermesBundled-1.0.8-linux-arm64.AppImage`，943,587,290 B，SHA-256 `4e8ac297420be73df7463d3df73a1fba2ae810f1b98c08a14b122da3bc64ac89`）：确认为 Electron 桌面 GUI 包（`AppRun` 启动 `Hermes Agent` GUI，内置 Chromium/Vulkan/SwiftShader，`resources/agent-payload` 虽含 `bin/hermes` CLI 但整体面向桌面/显示环境），不适合证道终端/PRoot 无头 CLI 形态。因此不直接采用官方 AppImage；后续 2026-12-22 以官方稳定版按 Debian 13 aarch64 / PRoot 无头 CLI 重打包为离线包并发布 `hermes-v1.0.8-linux-arm64`，签名清单与 App 出厂兜底均切 `direct`，已完成真机安装/启动/卸载验收，见 T16 与 §6.15。
6. ~~**第 31 项设备遗留与可选后续**~~ **✅ 已关闭（2026-12-20，Android 17 / PGT-AN10 真机清理并复验）**：确认无 `hermes` 进程运行后，清理旧设备 12/19 中断 update 遗留：`/root/.local/state/hermes/gateway-locks/host-update-restart-8a4017c4cabfe15f.json`（pid 19101、expected_sha 364f65…，与当前代码 3158e07 不符）、`/root/.hermes/gateway.lock`（pid 7990 已不存在）与 `/root/.hermes/.hermes-update-in-progress.lock`；`hermes gateway status` 现 rc=0 且无旧 update 未重启 / stale `gateway_state.json` 告警，输出 `Gateway is not running`，Recent gateway health 仅保留自动启动 gateway idle 600s 的正常退出原因；`pgrep -af hermes` 无残留，`hermes --version` 仍为 `git.3158e07 / Python 3.14.9 / OpenAI SDK 2.54.0`。`HermesEnv.writeRepairScript` 尚无 App UI 调用点仍记为可选后续（不挂账、不阻断）；未验证前不删任何 Hermes 补丁。
7. ~~**Android 系统 TrustManager 端到端矩阵**~~ **✅ 已关闭（2026-12-20，Android 17 / API 37 / PGT-AN10 真机，证据与读数见 §6.9）**：平台 `TrustManagerFactory(PKIX)` 实现为 `com.android.org.conscrypt.TrustManagerImpl`；以受控测试根/中间/叶证书与临时 `app_process` 探针（不入仓）实测：有效链通过并返回 leaf→intermediate→root 3 链；过期、尚未生效分别抛 `CertificateExpiredException` / `CertificateNotYetValidException`（嵌套在 `CertificateException: Chain validation failed` 内）；不受信任 CA、缺中间证书（新进程首次校验）均报 `Trust anchor for certification path not found`；仅 clientAuth EKU 被拒；无 CRL/无装订时系统 TrustManager 不主动检查吊销（已吊销证书仍通过）；显式调用平台 `PKIXRevocationChecker` 并经本地 HTTP 分发点加载 CRL 时，已吊销链抛 `CertificateRevokedException`、未吊销链通过。从设备已安装 APK 直接加载 `CertificateVerifier` 实测：真实 GitHub（Sectigo 3 链）`code=0`；`now` 在叶证书生效前/过期后返回 `code=2`；仅 clientAuth EKU `code=3`；自签测试链 `code=3`（Trust anchor not found）；空链/畸形 DER `code=5`；装订 OCSP 的 good/revoked/错配/过期由前一条设备探针与 JVM 7/7 覆盖。**边界（已写入桥注释）**：Android 17 系统 `X509TrustManagerExtensions.checkServerTrusted` 的 `host` 参数仅用于证书钉扎/按主机策略，不校验主机名（错误域名直接调 Kotlin 桥返回 `code=0`）；完整应用链路由 `rustls-platform-verifier 0.6.2` 在 `code=0` 后调用 `rustls::client::verify_server_name` 拒绝错配。系统 TrustManager 默认不做 CRL/无装订 OCSP 在线吊销检查，本桥只消费装订 OCSP；CRL 由平台 PKIXRevocationChecker 显式验证。
8. ~~**云手机/真实 Android 设备完整回归记录**~~ **✅ 已关闭（2026-12-20，授权真机 Android 17 / API 37 / PGT-AN10 代替云手机完成，详见 §6.9）**：用与本机 release keystore 同签名的 `app-release.apk`（11,068,576 B，证书 SHA-256 `b93169f2…6ec2`，versionCode 20 / versionName 0.1.19）执行 `adb install -r` 覆盖安装成功，`firstInstallTime` 保持 `2026-12-16 13:02:18`、`lastUpdateTime` 更新为 `2026-12-20 20:36:34`，数据保留；冷启动进入首页，终端页标题 `证道 - Debian 13.8`。设备安装目录内 `libzd_jni.so` 13,306,960 B / `97d34b36…c2d06`、`libzd_proot.so` 700,200 B / `a6f69581…7c8a` 与 `PROVENANCE.md` §4 完全一致，运行中 `.so mmap` 43,520 KB。终端内实测：`echo JNI_OK` → `JNI_OK`；`cat /etc/debian_version` → `13.8`，`PRETTY_NAME="Debian GNU/Linux 13 (trixie)"`，`dpkg --print-architecture` → `arm64`；`uname -a` → `Linux localhost 5.15.194-android13-8-gd1cdcc28f0f7 … aarch64 GNU/Linux`；`tty` → `/dev/pts/0`，`stty size` → `18 49`（PTY 交互正常）；`id` → `uid=0(root)`、`gid=0(root)`；`which python3` → `/usr/bin/python3`。真实 Agent：`hermes --version` → `Hermes Agent vgit.3158e07 (2026.9.24) · stable · local 3158e0779add / Python 3.14.9 / OpenAI SDK 2.54.0`；`hermes chat -q hi` 成功启动真实 TUI（`deepseek-flash · 20 tools · provider: deepseek`），发送 `Reply with only OK` 收到守书人回复 `OK`（19.7s，read 2 skills），退出摘要 `Messages: 7 (2 user, 3 tool calls)`、`Duration: 19m24s`。设备遗留的 Hermes gateway/update 锁已于 2026-12-20 清理，`hermes gateway status` 现无 stale 告警，`Gateway is not running` 为正常停止状态（详见 A6）；真实 ACP Agent（codex-acp/AGY）仍未安装，A4 继续留账。
9. **A9 T19 / T21 rootfs 包重建与签发**：T19/T21 脚本与 2027-01-02 T30 加固（实建 venv+pip、npm/npx、terminfo、T30 冲突门禁）已落地，但 GitHub Releases 最新 rootfs 仍是 `rootfs-13.8-2026.12.19`（旧包缺 `pip3`/`ensurepip`、`gcc/g++/make/pkg-config`、Python/OpenSSL 头文件及 jq/unzip/zip/rsync/ssh/file/nano/dig/nc/ping）；须手动或按明确指令跑 `RootFS Build` 重建、签发并切 App 三处 rootfs URL/tag 后才在用户环境包生效（AGENTS 禁止擅自发 Release/上传 rootfs 资产）。
10. **A10 运行时保真度真机遗留**：`Ctrl+Z`/`fg`/`bg` 与 vim/htop/less 全屏 TUI；双开/多会话 RSS 与 LMK；开启 phantom process killer 后的长跑（见 `docs/LINUX-RUNTIME-FIDELITY-AUDIT.md` §9.3/§9.5）。

**B. 明确未实现的可选项**
10. **B10 zdhttp HTTP/2（ALPN）**：需求标注可选，未实现。
11. ~~**B11 zdhttp DoT 本地 TLS 测试服**~~ **✅ 已完成（2026-12-23，T28）**：`zdhttp/mod.rs` 抽出内部 `open_conn_ex_tls` / `dot_exchange_with_tls` 仅供测试注入受信根证书；新增 `rust/core/tests/fixtures/dot-localhost-{cert,key}.pem` 与本地 rustls DoT 测试服，覆盖 2 字节长度前缀回包、DNS 解析结果与零长度响应拒绝，生产路径仍走系统证书验证器。
12. **B12 zdhttp OAuth 真实 provider 联调**：仅本地 TCP 测试服与 PKCE/state 单测，未接真实 provider 走通授权码交换与刷新。
- **B13 ProviderStore API Key 独立存储 / Android Keystore 主密钥评估**：仅完成列表脱敏与事务化，未做。
- ~~**B14 OAuth token 响应改用统一 JSON AST**~~ **✅ 已完成（2026-12-23，T28）**：`oauth.rs` 删除手写 `json_get_string` / `json_get_u64`，改用 `providerstore::{parse_json, J}` 严格解析顶层字段，拒绝畸形 JSON、错类型字段与空 `access_token`，嵌套诱饵字段不再命中。
- **B15 终端裸 URL 点击接入（可选 P2，以后再说）**：将 `TerminalLinkScanner` / `link.scan` 的裸 URL 识别接入终端点击命中链路（当前 `TerminalView.linkAt` 只认 OSC 8 超链接，`ComposeTerminalActivity.openLink` 已有 `ACTION_VIEW` 跳转能力）；接入后普通 `https://…` 可轻点打开系统浏览器，需与选字/滚屏互斥并沿用未滚动且位移小于 `touchSlop` 的点击判定。2026-12-23 用户定「以后再说」，暂不实现。
- **B16 终端核心自研加固后续（盘点剩余项，未开工）**：① rootfs 安装/更新/验签链负例与故障注入（索引或归档改一字节、删 `.sig`、公钥错配、截断包、磁盘满、原子替换失败回滚等）；② `rust/session`/`rust/pty`、`rust/zdjni`、`docbridge` 轻量审计。2026-12-27 盘点登记；本轮只完成 T31 第一批（补丁元数据与 VT CSI 防畸形输入），其余尚未实现、未打勾。
- **B17 终端核心自研加固与优化候选补充（✅ B17⑥ 步骤①基线及剩余场景补测已完成，其余未开工，2026-12-27 盘点登记）**：① 信任根 `rust/core/src/ed25519.rs` 验签补 RFC 8032 官方向量与负例（非规范 S、小阶点、截断/错长度），以及 `rootfs-index`/`agents.json` 校验 fail-closed 的变异测试（与 B16① 的故障注入互补，不重复）；② `zd_proot` 策略绕过面与 `probe` 扩展：T33 前明确拦截或纳入 `io_uring_setup/enter/register`，定期核对“表外 syscall 默认透传”清单，扩展 `rust/probe` 探测 openat2/Landlock/seccomp-unotify/io_uring 并落真机能力表；③ 自研协议/解析器健壮性：`zdhttp` 补 chunked/头部/重定向/代理 CONNECT 的 fuzz 与负例并复跑 A1 真机 3 项 `#[ignore]`；`acpsession.rs` 补畸形 JSON-RPC、超大消息、流式增量、取消/超时与子进程回收；`docbridge`/`textdoc` 补超大文件/路径越界/外部修改竞态压测；`rust/vt` 补整字节流 fuzz 与大吞吐渲染基准；④ `session`/`pty` 长跑与边界：200 轮 `#[ignore]` soak 进定期 CI/真机，补 PTY 背压、pane 快速 split/close 竞态、EOF/EIO/winsize 边界（`pty` 轻量审计与 B16② 合并）；⑤ `zdjni` 边界压测与 `jni_compat.rs` 审查：大数组/大字符串、句柄表打满/并发释放、teardown 后回调、local ref 表溢出（审计与 B16② 合并）；⑥ `zd_proot` 性能基线与热路径优化（✅ 步骤①“性能基线”已完成，2026-12-27，`d9b7eed`；步骤②–⑥未开工；2026-12-27 起其中 ptrace/USER_NOTIF 专用未开工项标注 ⏸️ 暂停备选，T32/VT 共用项不暂停，见 §6.46）：先建可复现基准（`/bin/true` 启动循环、2000 次 `openat`、`git status`/`npm install` 等路径密集负载、大输出、多线程编译）并统计热点 syscall，再评估 cwd/dirfd 反查与 bind/rootfs 前缀表缓存（严格随 `chdir`/`close`/`dup2`/`fork`/`exec` 失效，不缓存会过期的解析结果）、短路径栈缓冲/减少分配、supervisor worker 与唤醒调优、高频只读元数据 syscall 迁 USER_NOTIF 的可行性、结合 T32 openat2 锚定式做安全＋性能对照，以及构建级 LTO/`codegen-units=1`（需重建 `.so` 并同步 `PROVENANCE.md`/`PINNED`）；任何优化以不退化 T32 路径边界和 2000 次 `openat` 回归门槛为前提。详见 §6.46。

**C. 冻结 / 有意保留（不算待办）**
- **T5 3D 工作台后续**（正交相机、角色参数读档、Mali/PowerVR 兼容矩阵、长时发热曲线）处于冻结状态；用户 2026-12-18 定「3D 的事以后再说」，解冻前不做；工作台入口已随 T15 撤下，代码与资产保留。
- Kotlin 薄门面（`CoreNative` / `ZdTermNative`）与 `HermesEnv` 的 `facts.json` 检查/宿主侧恢复编排为有意保留，不阻断。
- **Hermes direct 增量更新**：首版/当前 direct 渠道只支持整包更新；文件级增量补丁与失败回退按用户 2026-12-22 口径暂缓，等上游发新稳定版后另开项，不挂当前待办。

**D. 已立项未实现**
- **T23 内嵌 GUI 显示宿主**：方案定案（见 §七、§7.11 待实现清单），尚未开工；含单应用 Wayland compositor、`GuiSessionService`/`GuiActivity`、Agent 页签改造与安装器、ACP 入口下线。
- **T30 Debian 13 rootfs 适配层（overlay）P0+P1**：2026-12-27 登记待做，范围与边界见 §三 T30；只做 P0（overlay 清单化 ＋ apt 沙箱用户/非交互/弱网参数 ＋ policy-rc.d ＋ dpkg 排除 doc/man）与 P1（TERM/terminfo、C.UTF-8、inputrc、profile.d 统一落点 ＋ `dpkg -S` 冲突门禁 ＋ rootfs 升版冒烟），不改 Debian 包与版本号；P2（Rust 原生 `.deb` 解包、Codex 切 `direct`）为可选未立项。
- **T32 proot 路径解析 TOCTOU 加固（B 类转待做，2026-12-27 登记）**：先写攻击/回归夹具，再把 `openat` 热路径改 openat2 锚定式，再按矩阵清点其余 tracer 路径类 syscall；范围与边界见 §三 T32，调研结论见 §6.41；不含沙箱策略层（只读/只写工作区档、进程树标记、网络管控另立项未记）。
- **T33 proot 策略沙箱（整会话档先行，2026-12-27 登记）**：叠在 T32 边界上的策略层；第一批整会话 `read-only` / `workspace-write` 档（写白名单 + 复用现有拦截点判定），进程子树标记与网络档另行评估；范围与边界见 §三 T33、设计要点见 §6.44；不含内核 namespace 隔离与 T23 GUI 沙箱。
- **T34 Debian rootfs 自动清理（T33 配套，2026-12-27 登记）**：宿主侧按白名单回收可再生空间（apt 缓存/lists、旧日志、过期临时文件、npm/uv/pip 缓存等），不碰工作区/凭据/已装 agent；与 T33 正交，见 §三 T34 与 §6.45。
- ~~**T28 权限申请集中显化（2026-12-24 用户定，先记不急着开工）**~~：已改为正式开工并完成（2026-12-24，见 §6.31）。在工作台「任务」页把通知、所有文件访问、电池优化白名单三项按顺序显化并逐项提供申请/去设置入口；新装默认未授予。

**E. 已修缺陷（原「已知未修」）**
- ~~**E1 快捷键条编辑/补全与高危确认行缓冲不同步**~~ **✅ 已修（2026-12-23，T25，`d3cfa91`）**：高危确认改由 `TerminalCommandLine.extract` 从终端屏幕提取提示符后的当前命令行，不再依赖 `inputLine`；快捷键条方向键/Home/End/DEL/TAB 等编辑键同时清空 `KnowledgeBaseHints` 旧行缓存。真机 PGT-AN10 验证 `xshutdown` + HOME + DEL 与 `shutd` + TAB 补全两种路径，弹窗均显示实际命令 `shutdown`。
- ~~**E2 `installFromSafUri` 本地自选包无期望校验值**~~ **✅ 已修（2026-12-23，T25，`d3cfa91`）**：`installFromSafUri` 改走统一 `installGatedLocalArchive`，过 `IndexTrust.gateForLocal`（验签索引 / 本机上次装成的记录）并逐字节核对 SHA-256 后才安装；校验通过前只写 `.saf.part`，拒绝时不动已有缓存包。

> **已完成/已关闭项**：A 中 5–8、B11、B14、TerminalLinkScanner 误报校准（§6.28）、E1–E2 已划掉并标 ✅；其余已完成事项见 §三 T1–T28 与 §六各节（2026-12-23 核对）。


### 6.6 ChatGPT 审查整改（2026-12-20，`4146bbd → fd6ac43` 批次）

依据外部审查报告，本轮只做稳定性与安全边界加固，不新增大功能、3D 保持冻结：

- **ZDHTTP-001 非幂等重放**：`zdhttp::request_send()` 复用连接失效恢复仅允许幂等方法；POST/PATCH 等已可能送达服务器后断连时直接返回错误，不再自动重放。回归：`reused_connection_never_replays_non_idempotent_post`。
- **ZDHTTP-002 请求输入校验**：新增 HTTP token/method/header/URL 控制字符校验，建连前拒绝 CRLF/非法方法/路径注入；禁止调用方覆盖 `Host`/`Content-Length`/`Transfer-Encoding`/`Connection`/`Trailer`/`Upgrade`/`Proxy-Connection`，`Content-Length` 始终按实际 body 计算。回归：`rejects_injected_headers_url_method_and_protocol_overrides_before_network`。
- **ZDHTTP-004 响应 framing/时间预算/资源回收**：拒绝多/冲突 `Content-Length`、TE+CL 并存、非单一 chunked、坏响应头；chunk trailer ≤32 条/8192B；`header_timeout_ms`（默认 60s）与 `total_timeout_ms` 双层 deadline；Happy Eyeballs 最多 8 地址、成功即取消其余尝试、单地址 connect 最长 10s。回归：`response_framing_ambiguity_and_trailer_limit_are_rejected`、`header_timeout_and_total_deadline_bound_trickle_servers`。
- **ZDHTTP-003 取消令牌**：删除错误的双集合逻辑，`reset_cancel()` 直接移除 `cancel_set` 条目；并发安全回归 `cancel_reset_removes_token_and_is_concurrency_safe`。
- **ACPFS-001 文件访问句柄化**：Unix 下以 rootfs/home/workspace/store/shared 目录 fd 为根 `openat(O_NOFOLLOW)` 逐段解析 guest 路径（保留 guest 软链语义），读取用同一最终 fd `fstat` + `take(MAX+1)` 硬上限，写入在已解析父 fd 内 `openat(O_CREAT|O_EXCL|O_NOFOLLOW)` + `renameat` 原子替换。回归：`fd_walker_keeps_guest_symlink_semantics_and_blocks_escape`、`read_budget_is_enforced_on_single_fd_and_parent_symlink_swap_rejected`。
- **AGENT-001 卸载路径安全**： `/usr`、`/usr/bin`、`/etc`、`/var`、`/bin`、`/lib`、`/opt` 等共享系统目录禁止进入卸载目标；目录只允许空目录 `rmdir`（不再 `remove_dir_all`）；父目录经 home/rootfs fd 逐段 `O_NOFOLLOW` 打开，`unlinkat`/`AT_REMOVEDIR` 删除；解包目标拒绝软链。回归：`uninstall_never_recursively_deletes_dirs_or_follows_parent_symlink`。
- **AGENT-002 安装记录并发**：`record_put`/`record_delete` 全局互斥；临时文件改用 `create_new` 唯一名、`sync_all` 后 rename。回归：`concurrent_record_put_and_delete_do_not_lose_updates`。
- **PROVIDER-001 多文件事务与凭据脱敏**：`provider_switch()` 两阶段（备份 → 全部写同目录临时文件 → 写 journal → 逐个提交），任一失败/最终 `save_profiles()` 失败按备份回滚；启动操作前 `recover_switch_journal()` 处理崩溃残留；`provider_list()` 的 `api_key` 改掩码（`****`+末 4 位）。回归：`provider_list_redacts_api_keys`、`switch_transaction_rollback_and_journal_recovery_restore_old_config`、`staged_commit_failure_leaves_no_temp_and_rollback_restores`。**未做**：API Key 独立存储/Android Keystore 主密钥评估，仅完成列表脱敏与事务化。
- **P2-07 OAuth loopback**：严格 `/callback` 或 `/callback?` 路径；错误 state/缺 code/相似路径只回 400/404 并继续监听，累计 8 次无效请求才失败；单连接 3s 读写超时。回归：`loopback_ignores_wrong_state_and_accepts_valid_code`、`loopback_caps_invalid_state_attempts`。**未做**：~~token 响应手写字段提取改统一 JSON AST（当前仍自带解析器）~~ **✅ 已完成（2026-12-23，T28；`oauth.rs` 改用 `providerstore::{parse_json, J}`，见 §6.28）**。
- **P2-02/03 ACP 生命周期与输出**：`Terminal` 用 Condvar 退出通知替代 20ms 轮询；同一 terminal 的 `wait_for_exit` 复用等待队列并上限 64，首个等待者才启动共享分发线程；`append_pipe` 溢出保留最新完整 UTF-8 尾部不再清空丢当前块；`spawn_acp_process`/`spawn_terminal` 的 `setpgid` 失败改为启动失败。回归：`pipe_overflow_keeps_latest_complete_utf8_tail`、`terminal_waiters_are_deduped_and_capped`。
- **ProotExec 故障注入**：`setpgid` 失败改为启动错误；reader 线程创建失败回收子进程与另一 reader 并返回错误；超时/取消竞态与父退出后后台孙进程持管道由进程组 SIGKILL 回收。回归（Linux）：`prootexec::tests::spawn_faults::*` 4 项。
- **TLS 桥**：`CertificateVerifier` 抽出 `classifyTrustFailure()` 并将系统 TrustManager 异常统一归档；新增 EKU 允许集合校验（`serverAuth` 等，叶证书无 EKU 扩展视为不限制）；JVM 单测覆盖错误归档与 EKU 限制。~~系统 TrustManager 端到端真机正反例矩阵仍待补（见 §6.5）~~ **✅ 已于 2026-12-20 在 Android 17 / PGT-AN10 真机完成（见 §6.5 A7 / §6.9）**。
- **测试迁移映射**：新增 `docs/TEST-MIGRATION.md`，逐项列出 10 个被删 Kotlin 测试对应的新 Rust 测试/边界/CI 任务/真机状态；补 `ops.rs` 的 DNS 自愈与 uv wrapper 幂等回归。

验证读数（Linux 云主机，2026-12-20）：`cargo test --lib -p zhengdao_core` 共 220 项通过 / 0 失败 / 3 ignored（外网 live），原 43 项 zdhttp 测试全部保留通过；其余 6 个 Rust crate CI 循环通过；Windows 本机 `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` 通过、`:app:assembleDebug` 成功；`check-purity-and-deps.py` / `check-unsafe.py`（199 处，acpfs/agentstore 目录句柄薄封装登记并按处 SAFETY）/ JNI 84 项 / proot 58 条矩阵门禁通过；`.so` 重编哈希见 `PROVENANCE.md` §4。真机验收与 §6.5 待验收项未在本轮假装完成（设备已连但现有安装为不同签名，未做破坏性卸载重装）。


### 6.7 独立仓复核 P2-01..05 整改（2026-12-20，`abee971` 之后）

依据用户上传的独立仓验收报告，对 `abee971` 逐项复核并修复（不新增功能、3D 继续冻结）：

- **P2-01 ProviderStore 事务一致性**：把 `providers` 档案文件（active 状态）也纳入 `provider_switch()` 同一事务——与配置文件一起备份、写同目录临时文件、写 journal（`phase\trollback` + 每个 `file\t目标\t备份`）并逐个原子 rename；删除 journal 才是提交点。任何失败或删除 journal 失败都全量回滚，回滚失败则保留 journal。`recover_switch_journal()` 恢复失败/日志损坏时保留 journal 并返回错误（不再静默删除），只有全部恢复成功才清理 journal；`provider_put/delete/list/switch` 不再忽略恢复错误。回归：`simulated_crash_after_profiles_commit_restores_config_and_active_together`（提交 profiles 后、删 journal 前模拟进程被杀，恢复后配置与 active 同时回旧值）、`failed_journal_recovery_keeps_journal_and_retry_completes`、`malformed_journal_is_preserved_for_manual_recovery`。
- **P2-02 AgentStore 卸载一致性**：`delete_guest_path()` 区分不存在（`Ok(false)`）与删除失败（`Err`，含权限/占用/目录非空）；`uninstall()` 任一目标失败即返回错误并**保留安装记录**（已删文件下次按不存在跳过），全部成功/确认不存在才删记录；整段 `uninstall()` 全程持有安装记录互斥锁（记录删除用内部 `record_delete_locked`，避免重入死锁），与 `record_put/delete` 串行化；非 Unix 的 `delete_path()` 同样区分不存在与失败。回归：`uninstall_partial_failure_keeps_record_and_retry_succeeds`、`uninstall_missing_file_is_not_treated_as_failure`、`uninstall_serializes_against_record_put_for_other_agents`，并强化目录非空与软链拒绝用例保留记录断言。
- **P2-03 OAuth loopback 慢连接/分片**：监听线程只做非阻塞 accept；每个回环连接交给独立有界读取线程，按 HTTP 头结束符循环拼装请求，单连接总读取期限 `min(3s, 授权总 deadline)`，请求上限 8192B、请求头 ≤64、请求目标 ≤2048B；总连接数上限 16，8 次无效请求仍按旧口径失败；慢连接不再阻塞监听与合法回调，分片请求可正确重组，超限/畸形请求回 400 后继续监听。回归：`loopback_slow_connection_does_not_block_valid_callback`、`loopback_reassembles_fragmented_request_and_rejects_oversized`、`loopback_connection_cap_bounds_idle_connection_flood`（原有用例保留）。
- **P2-04 Happy Eyeballs 回收**：每个地址的连接尝试按 150ms 切片执行并循环检查 `done`；首个成功连接后，其他尝试在下一切片退出并关闭 socket，不再被 `connect_timeout` 拖到完整 10s；总地址数仍限 8、单地址总时限仍限 10s；生产路径增加可注入活动计数仅用于测试。回归：`zdhttp::tests::happy_eyeballs_success_releases_losing_connect_attempts`（多地址竞争胜出后 800ms 内活动尝试归零）。
- **P2-05 TLS 桥说明与验收口径**：`CertificateVerifier.kt` 补充平台语义注释（`ocspResponse`/`now` 为 rustls-platform-verifier 0.6.2 统一接口参数，Android 分支会传入；本桥不直接使用，链/主机名/当前有效期/吊销策略全部委托系统 `X509TrustManagerExtensions`，按系统时钟与平台证书库/吊销策略处理）；明确 JVM 单测不等于 Android 系统 TrustManager 端到端验收，完整矩阵与云手机/真机证据继续列在 §6.5 A7/A8，不在本轮假装关闭。

验证读数（**Linux 云主机**，`Linux 6.6.95.bck.4-rc5-amd64 x86_64`，2 核，`rustc 1.100.1`）：`cd rust/core && cargo test --lib` → **230 passed / 0 failed / 3 ignored**（3 项为外网 `live_tests`，本轮未跑外网）；CI 的 7 个 Rust crate 循环（core/pty/probe/vt/zdjni/proot/session）`cargo test --quiet --locked` 全部 exit 0；`check-purity-and-deps.py`、`check-unsafe.py`（199 处）、`check-proot-matrix.py`（58 syscall/58 PASS）通过；Windows 本机：`:terminal-core:testDebugUnitTest :app:testDebugUnitTest :app:assembleDebug` 通过（app 19 套件 / 138 例 / 0 失败 / 1 跳过，terminal-core 49 套件 / 382 例 / 0 失败 / 3 跳过；`CertificateVerifierTest` 5/5）；`jni_bridge_manifest.py --check` 84 项与 `check_jni_signatures.py` 84 项均通过；debug APK 42,258,144 B 生成（未发版，`versionCode`/`versionName` 未改）。云主机仅完成代码级/单测验收，Android 真机/云手机安装与系统 TLS 矩阵仍按 §6.5 留账。补充设备探针（Android 17 / API 37 / PGT-AN10，临时 `app_process` 探针不入仓）：平台 `CertPathValidator("PKIX")` 由 `sun.security.provider.CertPathProvider` 提供，`PKIXRevocationChecker` 实现为 `sun.security.provider.certpath.RevocationChecker`；good OCSP 通过、revoked 抛 `CertificateRevokedException`、错配与过期响应拒绝，验证了 Android 17 上该平台路径可用且实际消费装订响应。

### 6.8 独立仓二次复核 P2-A/B/C 整改（2026-12-20，`16649357` 之后）

针对新一轮验收报告列出的 3 项继续收紧底层边界（不新增功能、3D 冻结）：

- **P2-A AgentStore 卸载父目录缺失**：`guest_parent_fd()` 的 `create=false` 路径改为 `Result<Option<(OwnedFd, String)>, String>`；`open_dir_raw_maybe_missing()` 与逐段 `openat` 对 `ENOENT` 返回 `Ok(None)`，`delete_guest_path()` 将父目录任意一级（含 home/rootfs 根）不存在按目标不存在处理（`Ok(false)`），不再误报删除失败；`ELOOP`（软链）、`ENOTDIR`、`EACCES` 等其他错误仍返回 `Err` 并由 `uninstall()` 保留安装记录。回归：`uninstall_missing_parent_directories_are_absent_not_failure`（缺失父链、rootfs 缺失、普通文件挡住父目录触发 `ENOTDIR` 三分支）。
- **P2-B ProviderStore 跨操作事务锁**：新增 per-home `home_lock()`（`OnceLock<HashMap<PathBuf, Arc<Mutex<()>>>>`，key 用 canonicalize 后路径），`provider_put/list/delete/switch` 与公开 `recover_switch_journal` 均在锁内调用 `recover_switch_journal_locked` 并覆盖完整读改写/提交/清理，避免并发读旧状态、争写 journal、旧 profiles 覆盖新更新与双重恢复。回归：`concurrent_put_switch_delete_are_serialized`（5 线程 Barrier 同时交错 put/switch/delete，断言 8 个新增 profile 不丢、4 个待删 profile 全删、active 唯一且配置 URL 一致、journal 已清理）、`concurrent_journal_recovery_is_serialized`（4 线程并发恢复同一 journal 全成功且恢复/清理完成）。
- **P2-C TLS 桥 `now` / 装订 OCSP 实际消费**：`verifyCertificateChain()` 先用 `now`（毫秒）检查叶证书有效期；系统 TrustManager 返回有效链后，若 `ocspResponse` 非空则对 `validChain` 用显式 `TrustAnchor(链尾)` + `PKIXRevocationChecker(ONLY_END_ENTITY)` 隔离校验并消费响应，不访问 `AndroidCAStore`、不重建链（规避 Android 17 已知回归）；已吊销返回 code 4，响应无效/过期/错配/畸形/篡改返回 code 3（fail-closed）；无装订响应时不启动第二次 PKIX 校链。自生成测试夹具（`ocsp-ca.pem`/`ocsp-leaf.pem` 与 SHA-1 CertID 的 good/revoked/wrong-cert/expired DER，证书有效期 2026-12-01..2027-12-01）与回归：`supplied_now_participates_in_leaf_validity`、`stapled_ocsp_is_consumed_and_reports_good_revoked_invalid`（good→VALID、revoked→REVOKED、错配/过期/畸形/字节篡改→INVALID、空/null→null）。**仍保留边界**：CRL 与无装订 OCSP 的网络吊销由 Android 系统 TrustManager 平台策略负责，本桥未独立证明其完整生效；§6.5 A7 真机矩阵与 A8 云手机/真机完整回归继续留账，不因 JVM 单测关闭（已于 2026-12-20 真机验收关闭，见 §6.9）。

验证读数（**Linux 云主机**，`Linux 6.6.95.bck.4-rc5-amd64 x86_64`，2 核，`rustc 1.100.1`）：`cd rust/core && cargo test --lib` → **233 passed / 0 failed / 3 ignored**（3 项外网 `live_tests` 未跑）；7 个 Rust crate 循环 `cargo test --quiet --locked` 全部 exit 0；`check-purity-and-deps.py`、`check-unsafe.py`（199 处）、`check-proot-matrix.py`（58 syscall/58 PASS）、`jni_bridge_manifest.py --check`（84 项）通过。Windows 本机：`:terminal-core:testDebugUnitTest :app:testDebugUnitTest :app:assembleDebug` 通过（app 19 套件 / 140 例 / 0 失败 / 1 跳过，terminal-core 49 套件 / 382 例 / 0 失败 / 3 跳过；`CertificateVerifierTest` 7/7）；`check_jni_signatures.py` 84 项通过；debug APK 42,261,888 B（未发版，`versionCode`/`versionName` 未改）。云主机仅完成代码级/单测验收，Android 真机/云手机安装与系统 TLS 矩阵仍按 §6.5 留账。

### 6.9 Android 17 真机 TrustManager 矩阵与完整回归（2026-12-20，验收关账）

**设备与构建**：HONOR PGT-AN10（`AD3J023824001723`），Android 17 / SDK 37；release APK 11,068,576 B，证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`，versionCode=20 / versionName=0.1.19（未改版本号、未发版）。

**APK 覆盖安装/启动**：`adb install -r app\build\outputs\apk\release\app-release.apk` 成功；`firstInstallTime=2026-12-16 13:02:18` 未变、`lastUpdateTime=2026-12-20 20:36:34`；冷启动 `MainActivity` 成功，首页文件访问与 Debian 环境均 ✓，点击“打开终端”进入 `证道 - Debian 13.8`。

**原生库与 JNI**：设备 `/data/app/.../lib/arm64/libzd_jni.so` 13,306,960 B / SHA-256 `97d34b36f05725b10ceccca413a022eb9b3264f7a7ab84b11a01f174573c2d06`，`libzd_proot.so` 700,200 B / SHA-256 `a6f69581aa896a13a8db495d2f2e3d7789e834f1d3b54ec2d536319c21047c8a`，均与 `PROVENANCE.md` §4 一致；应用进程 `.so mmap` 43,520 KB；终端页可执行命令，`libzd_jni.so` / `libzd_proot.so` 实际参与运行。

**Debian / PTY（guest 终端内实测）**：
- `cat /etc/debian_version` → `13.8`；`grep PRETTY_NAME /etc/os-release` → `PRETTY_NAME="Debian GNU/Linux 13 (trixie)"`；`dpkg --print-architecture` → `arm64`。
- `uname -a` → `Linux localhost 5.15.194-android13-8-gd1cdcc28f0f7 #1 SMP PREEMPT Tue Nov 3 08:40:08 UTC 2026 aarch64 GNU/Linux`。
- `tty` → `/dev/pts/0`；`stty size` → `18 49`；`echo JNI_OK` → `JNI_OK`（PTY 输入/回显/换行/提示符返回均正常）。
- `id` → `uid=0(root) gid=0(root) groups=0(root),...`；`which python3` → `/usr/bin/python3`。

**真实 Agent**：`hermes --version` 输出 `Hermes Agent vgit.3158e07 (2026.9.24) · stable · local 3158e0779add / Install directory: /root/.hermes/hermes-agent / Install method: git / Python: 3.14.9 / OpenAI SDK: 2.54.0`；`hermes chat -q hi` 启动真实 TUI，状态行 `deepseek-flash · 20 tools · toolsets: browser, clarify, code_execution, computer_use, connections, cronjob, delegation, file, image_gen, memory, mobile_device, session_search, skills, terminal, todo, tts, vision, web, world-book-mcp · provider: deepseek`；发送 `Reply with only OK` 后，模型经真实网络请求返回 `守书人: OK`（`19.7s · read 2 skills`）；收到 Ctrl+C 后退出摘要 `Messages: 7 (2 user, 3 tool calls)`、`Duration: 19m24s`。

**TrustManager 正反例矩阵（临时 `app_process` 探针不入仓；夹具为静态证书/CRL 数据）**：

| 用例 | 层 | 实测结果 |
| --- | --- | --- |
| 有效链（leaf+intermediate，受控测试根） | Android Conscrypt `TrustManagerImpl` | 通过，返回 leaf→intermediate→root 3 链 |
| 证书过期 | Android Conscrypt `TrustManagerImpl` | 拒绝：`CertificateException: Chain validation failed` → `CertPathValidatorException: timestamp check failed` → `CertificateExpiredException` |
| 证书尚未生效 | Android Conscrypt `TrustManagerImpl` | 拒绝：同上链路 → `CertificateNotYetValidException` |
| 不受信任 CA | Android Conscrypt `TrustManagerImpl` | 拒绝：`Trust anchor for certification path not found` |
| 缺中间证书（新进程首次） | Android Conscrypt `TrustManagerImpl` | 拒绝：`Trust anchor for certification path not found` |
| 仅 clientAuth EKU | Android Conscrypt `TrustManagerImpl` | 拒绝：`End-entity certificate does not have a valid extendedKeyUsage` |
| 已吊销但无 CRL/OCSP | Android Conscrypt `TrustManagerImpl` | 通过（系统 TrustManager 默认不做在线吊销检查） |
| CRL：已吊销 + 证书分发点 HTTP 提供 CRL | Android 平台 `PKIXRevocationChecker`（`PREFER_CRLS`） | 拒绝：`CertPathValidatorException` ← `CertificateRevokedException` |
| CRL：未吊销 + 同一 CRL | Android 平台 `PKIXRevocationChecker` | 通过 |
| 真实系统信任库：GitHub 链 + 正确域名 | 已安装 APK `CertificateVerifier.verifyCertificateChain` | `code=0` |
| 错误域名（同一有效 GitHub 链，传入 `wrong.example`） | Kotlin 桥 `X509TrustManagerExtensions` | Kotlin 桥 `code=0`（host 仅用于钉扎/策略）；完整链路在 Rust `rustls-platform-verifier 0.6.2` 的 `rustls::client::verify_server_name` 拒绝（上游 `src/verification/android.rs`） |
| 传入 `now` 早于叶证书生效时间 / 晚于过期时间 | 已安装 APK `CertificateVerifier` | `code=2`（分别返回 not-yet-valid / expired 消息） |
| 允许 EKU=serverAuth 但链为仅 clientAuth EKU | 已安装 APK `CertificateVerifier` | `code=3`（`证书扩展密钥用法不允许服务器认证`） |
| 受控测试链（自签根，系统不信任） | 已安装 APK `CertificateVerifier` | `code=3`（`Trust anchor for certification path not found`） |
| 空链 / 畸形 DER | 已安装 APK `CertificateVerifier` | `code=5`（`空证书链` / `证书解析失败: ... No certificate found`） |
| 装订 OCSP good / revoked / wrong-cert / expired | Android 平台 `PKIXRevocationChecker` + 桥（`0c91005`） | good 通过；revoked 抛 `CertificateRevokedException`；错配/过期拒绝；JVM `CertificateVerifierTest` 7/7 |

**说明**：本轮仅修改 `CertificateVerifier.kt` 的平台语义注释以纠正“主机名由系统 TrustManager 校验”的表述，未改生产逻辑、未改 `versionCode`/`versionName`、未发版；所有临时探针、夹具生成脚本均在仓外临时目录，未引入 Rust/Kotlin 之外的新仓内语言。CI 结果见本轮后续推送记录。

### 6.10 Rust 运行时收口：ProotLauncher + 环境初始化 + rootfs（2026-12-20 入账，2026-12-21 已完成）

> 调研稿：`docs/RUST-RUNTIME-CONSOLIDATION.md`。本项为独立技术债（T13），不改变 P0–P5 已完成主体与 §6.5 验收欠账；**零新增第三方依赖/许可证**。**完成记录（2026-12-21）**：阶段 0–4 已并入 main（`a694ad3`、`bf84675`、`155fee9`、`83d727d`、`04082bc`、`196d7e6`、`26507a2`、`5e793ee`）；环境/rootfs/启动状态机现在由 Rust `runtime_*` 负责，Kotlin 只剩 Android 薄壳与 Compose。

**目标**：Rust 负责整套运行时状态机——rootfs 检查/规划 → 缓存或下载 → 验签/验 SHA → 解包/补丁 → 原子替换 → 环境自愈 → 生成 proot 启动计划；Kotlin 只做 Compose UI + Android 薄壳（`Context` 目录、权限、通知、进度、线程生命周期）。UI 不搬（主题/交互留 Compose）；不新增多窗口/常驻 supervisor/新功能。

**现状**：重活已在 Rust（`extract`、`install`、`zdhttp`、`sha256`、`ed25519`、`rootfscache`、`prootrules`、`env.ensure_*` 等）；Kotlin 剩约 4046 行策略/编排/薄包装（rootfs 12 文件 3028 行 + `ProotLauncher` 622 行 + `ProotLaunchRules` 280 行 + `EnvSelfHeal` 116 行）。遗留问题：`ProotLaunchRules` / `RootfsMarker` 等仍有 Kotlin 字面量回退，违背 §6.0 fail-closed 红线，迁移时一并清除。

**方案与落点**：

- Rust 落点放 `rust/core/src/`（不新增 crate）：新增 `runtime_policy.rs`（EnvUpdatePolicy/IndexTrust/RootfsIndex schema）、`runtime_cache.rs`、`runtime_rootfs.rs`（安装/更新/修复状态机）、`runtime_env.rs`（环境自愈）；扩展 `prootrules.rs` 为完整启动计划；`ops.rs` 统一入口 `runtime.prepare_launch`、`runtime.rootfs_plan/install/repair/cleanup/status`。
- 契约优先沿用 `CoreNative.op` + 结构化 JSON（复用 `json.rs` 手拼，**不引 serde**）；操作锁与进度快照分离，**不在持操作锁时回调 JVM**，取消用原子标记。若后续确需专用 JNI 结构体再单议。
- Kotlin 薄壳只传纯数据：`filesDir` / `cacheDir` / `nativeLibDir` / 公共目录 / `workspaceHost` / `workspaceShared` / `storageGranted` / `memLimitMb` / 相关偏好；接收结构化事件映射到 `InstallTrace` / `InstallPulse` / `RunLog` / `IssueCenter`。
- 不搬进 Rust：Compose UI/主题、Activity/Service/通知/权限/SAF、`SharedPreferences`、生命周期、KnowledgeBase UI 编排；`OldTreeCleaner` 调度留 Kotlin，删除底层调 Rust。

**迁移顺序（每段独立合入、独立回滚；每段重编 `libzd_jni.so` 并同步 `PROVENANCE.md`）**：

1. **阶段 0 冻结行为**：用 golden fixtures 固定启动计划（`cmd/args/env/isFallback` + 应写文件清单）与 rootfs 状态矩阵（全新/缓存/本地包/增量/无签名/坏签名/SHA 不符/包损坏/补丁基线不符/替换中断恢复/安装中重入/共享存储 FUSE）；保留现有测试。
2. **阶段 1 纯策略进 Rust**：`EnvUpdatePolicy` → `IndexTrust` 判定 → `RootfsIndex` schema/签名归一 → `RootfsMarker` 剩余读写 → `RootfsCache` 选择/清理 → `GithubMirror`/`patchinfo` 收口；删除 Kotlin 回退。
3. **阶段 2 `runtime.prepare_launch`**：收口 `ProotLauncher` + `EnvSelfHeal`：pinned 二进制校验、rootfs 就绪/回退判定、DNS/时区/uv/Hermes wrapper/profile.d/zzclean/git 加固/tmp 校验/banner/`~/.profile`/`~/.ignore`、共享存储/工作区/缓存 bind、最终启动计划；锁统一 Rust 状态。
4. **阶段 3 rootfs 高层状态机**：3a 本地安装（`RootfsInstaller` 的锁/空间/tmp/extract/marker/swap/残局）→ 3b 索引与更新计划（`RootfsIndex`/`IndexTrust`/`EnvUpdatePolicy`）→ 3c 增量补丁（`RootfsDelta`）→ 3d 下载/缓存/清理（`RootfsDownloader`/`RootfsCache`，底层 `zdhttp` 已是 Rust）。
5. **阶段 4 清理与门禁**：删除死代码/Kotlin 回退；更新 JNI 清单/文档/`PROVENANCE.md`；Rust 单测 + 真机 E2E 全绿。

**注意点 / 红线**：

1. **零新增第三方依赖、零新增许可证**：只用 std + 仓内已有依赖（`sha2`/`ruzstd`/`tar`/`flate2`/`rustls`/`rustls-platform-verifier`/`libc`/既有 Android `jni`）；JSON 用 `json.rs`，不引 `serde`/外部框架/外部源码；`Cargo.toml`/`Cargo.lock`/Gradle 依赖声明保持不动；`tools/check-purity-and-deps.py` 与许可证门禁必须绿。
2. **签名与信任链**：Ed25519 验签 fail-closed；无签名/坏签名/格式坏三态分开；本地包信任顺序为签名索引 > 本地 `.sha256` sidecar > 本机 remember SHA；不信任线上 sidecar；补丁基线/元数据必须与索引一致。
3. **解包与替换安全**：路径穿越/硬链穿越防护、流式 SHA 对账、原子 `swap`、残局清理与恢复、后台删旧树、共享存储 FUSE 下 uv 缓存必须在私有 f2fs。
4. **并发与回调**：安装与准备会话互斥；操作锁不跨 JNI 回调；`InstallTrace`/`InstallPulse` 只在 Kotlin 映射；取消/后台生命周期由 Kotlin 薄壳接。
5. **行为不变**：先策略后编排；golden 逐字节对比；真机回归冷启动、双 pane 分屏、全新/缓存/本地包安装、13.x 增量更新、坏签/SHA 不符/中断恢复、Hermes+DSH、`zzclean`、banner/DNS/时区。
6. **工程门禁**：按 `AGENTS.md` §1/§2，Rust 改动须 NDK r27 重编 `libzd_jni.so` 并同步 `PROVENANCE.md`，跑受影响 cargo/Kotlin 测试与 JNI 描述符门禁；不夹带工作区其他 WIP。
7. **不越界**：不顺手改 UI/多窗口/常驻 supervisor/新功能；不做 systemd 伪装、地区绕过等既有红线。

**粗估**：阶段 0–2 约 3–6 个工作日；阶段 3 约 5–8 个工作日；阶段 4 约 2–3 个工作日；合计约 2–3 周（单人，含测试与真机验收）。

### 6.11 工作台「文档」页签：txt/md 分页编辑器（2026-12-20 入账，2026-12-21 已完成）

> 排期：排在 T13 之后（避免同改 `rust/core` 与 `libzd_jni.so` 冲突）；独立小条目，**零新增第三方依赖/许可证**。

**定位与入口**：

- 工作台 5 个页签中，把「Agent」替换为「文档」；原 Agent 页只剩打开入口，安装/更新/卸载已在「管家」，属于重复入口，不保留。
- 只做 `txt` / `md` 纯文本（**UTF-8 only**）分页阅读 + 编辑；不做编码转换（GBK/UTF-16 等直接提示不支持）、不做 Markdown 渲染、不做 docx/xlsx、不做 IDE、不引第三方编辑器/码表/Office 库。

**交互 / 功能（稍微齐全）**：

- **文件**：文件列表 + 最近打开；新建 / 打开（sdcard 浏览或 SAF）/ 保存 / 另存为；记住上次打开的文件、页码/光标位置。
- **分页**：按逻辑行切页，每页约 1500–3000 字（优先在换行处断页，超长行硬切）；上一页/下一页、页码或百分比跳转；字号 `A-`/`A+`、自动换行、深浅色跟随现有 Compose 主题；改字号或旋转后重新分页并尽量停在当前页首行。
- **编辑**：当前页直接编辑（`BasicTextField` / `TextFieldState`），翻页前提交 IME 与增量 patch；未保存标记；支持查找/替换（跨页查找并定位，替换可单次/全部）；状态栏显示页码/总页数、字数、行/字节、UTF-8；撤销/重做作为可选加分项，不阻塞 v1。
- **冲突**：保存前比对文件 mtime/大小；若 Agent 或其他 App 已修改同一文件，提示「重新加载 / 覆盖」，不静默覆盖。
- **大小**：支持 20MB 级别小说（只加载当前页切片，不把整本塞进单个 Compose 输入框）；硬上限建议 50MB（超过提示只读/拒绝）；非法 UTF-8 直接拒绝并提示不支持。

**保存到 sdcard**：

- 已授予「所有文件访问」（现有 `MANAGE_EXTERNAL_STORAGE`）时，直接读写 `/storage/emulated/0/...`（默认 `Download/证道/` 或原路径）；
- 未授权或通过 SAF 打开/新建的文件，用系统 `OpenDocument` / `CreateDocument` 流式读写，不额外要权限；
- 保存用「同目录临时文件 + fsync + rename」原子替换；SAF 走流式回写；只接受合法 UTF-8，不自动改编码/换行。

**Rust / Compose 分工**：

- **Rust**：第一方 `TextDocument`（不引新依赖）——读文件与 UTF-8 校验、piece table（或等价分块结构）+ 行索引、按页切片、增量 patch、跨页查找/替换、流式原子保存、mtime/size 冲突信息；20MB 文档常驻 Rust，JNI 只传当前页切片与 diff。
- **Compose / Kotlin**：文档页签 UI、文件列表/SAF 选择器、当前页 `TextFieldState`、工具栏/状态栏/主题、翻页与输入法同步；不把全文拉进 JVM，不每键跨 JNI 复制整本。

**向同 App 终端 Agent 暴露文档能力（硬要求）**：

- 终端 Agent（Hermes / DSH 等）跑在本 App 的 proot guest 里，与 App **同 UID、同沙箱、同内核**；它本来就能通过共享视图 `/sdcard`、`/workspace` 直接读写 txt/md。真正要暴露的是「文档」页签的 App 能力：打开到页签、按页切片、跨页查找/替换、当前页/保存状态、保存后刷新 UI。
- **不走网络 MCP**：同 App 同 UID 不需要 TCP 端口、Bearer 令牌那一套。改用 **Unix domain socket（UDS）**：Rust core 用 `std::os::unix::net::UnixListener` 在 App 私有目录监听（宿主 `filesDir/home/.zhengdao/zd.sock`，guest 即 `/root/.zhengdao/zd.sock`，放在私有 ext4/f2fs 上，不放 `/sdcard` FUSE）；目录 0700、socket 0600；**不监听任何 TCP/UDP 端口**，靠 Android 沙箱 + 同 UID 文件权限隔离，**零新增依赖**。
- **guest 侧入口**：rootfs 提供 `zd` 小命令（**纯 `/bin/sh` 脚本 + rootfs 已安装的 `curl --unix-socket`**，不发任何新包、不新增语言）；通过 UDS 调极简 HTTP/1.1 JSON 接口（Rust 侧手写请求行/头/体解析，仍只用 std；不引 HTTP/序列化库）；Hermes / DSH 直接用自带 shell 跑 `zd doc list/read/search/replace/open/save/status`，不需要 MCP 客户端，也不需要额外协议栈。
- **MCP 以后再说**：v1 不做 MCP；若将来确有只支持 MCP、又没有 shell 的 Agent，再在同一个 UDS/`zd` 后端上加一个薄适配层（stdio 或本机 HTTP），不另起一套文档引擎，也不默认开网络监听。
- **shell 执行**：终端 Agent 已经在本 App 的 Debian guest 里，自带 shell 就能用 `python3`/`git`/`apt` 等工具；ACP Agent 已有 ACP `terminal/create` 走同一 guest 执行。因此 v1 不再单独造 `shell.exec` MCP 工具；只有将来出现既无 shell 又只接 MCP 的极简 Agent 时，再按需加一个只落在 Debian guest 内、复用 `ProotExec` 的可选薄工具。
- **v1 工具集**（`zd` 子命令，与文档页签共用同一 Rust `TextDocument`/文件锁，避免 UI 与 Agent 双写丢更新）：
  - `zd doc list`：列出允许目录内的 txt/md（路径、大小、mtime）；
  - `zd doc read`：按路径 + 页/行或字节范围读取 UTF-8 文本，返回页信息、字数、mtime/size，不一次拉整本；
  - `zd doc search` / `zd doc replace`：跨页查找、替换（单次/全部），返回命中/变更摘要；写盘走同目录临时文件 + fsync + rename 原子保存，并做 mtime/size 冲突检测；
  - `zd doc open`：在「文档」页签打开/定位到指定文件与页码，方便用户旁观或接手；
  - `zd doc save` / `zd doc status`：保存或查询未保存改动/版本；非 UTF-8、超限、白名单外路径返回结构化错误而非崩溃。
- **安全与边界**：UDS 只服务本 App UID 的 guest 进程（校验 `SO_PEERCRED` 同 UID）；路径仅限白名单根（默认 `/storage/emulated/0/Download/证道`、`/workspace`、`/root/.zhengdao` 等允许目录），复用现有 guest/ACP 路径校验拒绝 `..` 与软链逃逸，不暴露任意宿主路径；限制请求大小/并发；App 启动清残 socket、退出/关闭文档桥即删 socket；不提供 Android 宿主 shell。
- **与终端直写的协同**：Agent 仍可直接编辑共享目录文件；文档页签在重获焦点/保存前比对 mtime/size，发现外部改动提示「重新加载 / 覆盖」，不静默覆盖；`zd` 写入同样更新/失效页签缓存。
- **验收**：真机 Hermes 用 shell 实测 `zd doc list/read/search/replace/open/save/status`，UI 切页/内容与保存结果一致；`zd` 在 Debian guest 内可用、无任何新增 TCP 监听端口；非本 App UID 无法连接 socket；终端直写触发冲突提示；退出 App 后 socket 清理；零新增依赖/许可证。

**注意点**：

- 替换 Agent 页签前确认原页签仅保留 Agent 打开入口（当前 `AgentToolsTab` 即如此；安装/更新/卸载已在管家）；若发现还有唯一功能，先迁移到文件/服务或管家再删。
- 跨页编辑按行索引从当前页往后重排，不整本重排；切页/保存前先提交未上屏 IME 内容，防止丢字。
- 保持 T13 的 Rust 运行时边界：不新增 Kotlin 备用实现；Rust 改动按 `AGENTS.md` §1/§2 重编 `libzd_jni.so` 并同步 `PROVENANCE.md`。
- **零新增第三方依赖/许可证**：不引 Markdown 渲染库、编辑器库、编码库、Apache POI/LibreOffice 等；只用 Compose 现有组件 + Rust 标准库 + 仓内已有依赖。

**验收**：

- Rust 单测：UTF-8 校验/拒绝、piece table 插删/行索引、分页/重分页、查找替换、20MB 临时文件读写与原子保存、mtime 冲突；
- JVM/真机（Android 17 PGT-AN10）：Agent→文档页签替换；打开/编辑/保存/另存为 sdcard（直写与 SAF 两条路）；20MB UTF-8 小说翻页流畅、编辑一页保存后重开一致；GBK/非法 UTF-8 提示不支持；外部修改冲突提示；深浅色/字号/重启记住位置；
- `assembleRelease`、单测、CI 门禁、JNI 描述符与 `.so` 指纹全绿；不破坏工作台其余页签与管家 Agent 功能。

**状态**：已完成并并入 main（`a558064`、`c5dc944`、`6e1d693`）。Rust `textdoc`/`docbridge` + guest `zd doc` CLI 文档桥已落地，Compose 文档页签已替换原工作台 Agent 页签。

**2026-12-22 补充**：文档页签顶部「SAF 打开」入口移除，替换为 App 内「SD 卡」目录浏览器（`/storage/emulated/0`，支持上级与 `Download/证道` 快捷入口，点 `.txt/.md` 直接打开/编辑）；Rust `docbridge` 在共享存储授权时把 `/storage/emulated/0` 整盘加入文档白名单；「文件/服务」页同步改为 App 内 SD 卡文件管理（不再展示 `/root` 与主界面当前路径，支持打开、重命名、删除、新建文件夹、导出与刷新；原 SAF 导入按钮改为「从私有导入」弹窗，只读浏览 guest `/root` 宿主目录 `filesDir/home` 并把文件/目录复制到当前 SD 卡目录），SAF 只作为导出时的系统文件选择器补充入口。真机 PGT-AN10 实测 SD 卡列目录、txt 切文档页签打开、新建/重命名/删除落盘、图片经系统图库打开均通过。

**阶段 0 进展（2026-12-20，已完成并提交）**：

- 新增 `fixtures/runtime/`：`launch_plan.golden.json`（8 个启动/回退场景的 `cmd/args/env/isFallback` + 应写路径/条件软链清单）、`rootfs_matrix.golden.json`（更新决策、下载/本地信任门、SHA 候选链、marker、索引解析、补丁元数据、安装 env 信任锚与文件树残局矩阵）、`README.md`。
- 新增 Kotlin 对照测试 `terminal-core/src/test/kotlin/com/example/zhengdao/runtime/RuntimeGoldenTest.kt`（7 个用例，手写零依赖 JSON 解析，调用现有 `ProotLaunchRules`/`ProotLauncher`/`rootfs/*` 并使 golden 逐字段通过）；保留全部既有测试。
- 新增 Rust host 夹具骨架 `rust/core/tests/runtime_golden.rs`（2 个用例，零新增依赖解析同一份 golden，校验现有 `proot.*`、`marker.render/parse`、`patchinfo.parse`、`rootfs_index.parse` ops）。
- 验证：Windows 本机 `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` 通过；Linux 云主机 `rust/core` `cargo test --quiet --locked` 通过（233 单测 + 2 golden）；`check-purity-and-deps.py`、`check_jni_signatures.py`、`check-unsafe.py`、`jni_bridge_manifest.py --check` 全绿。
- 范围说明：本阶段只新增夹具与测试，不改生产代码/行为/依赖/UI/版本号；Rust 生产 `src` 与 `Cargo.toml`/`Cargo.lock` 未变，`libzd_jni.so` 源码指纹不变（下一阶段改 Rust 生产逻辑时按 `AGENTS.md` §1 重编并同步 `PROVENANCE.md`）。下一阶段进入阶段 1：`EnvUpdatePolicy`/`IndexTrust`/`RootfsIndex` schema 等纯策略进 Rust。

### 6.12 工作台撤下「3D」页签，保留四页签（2026-12-22 定案并完成）

> 原 T15 规划为「3D 换成 2D 画板」；用户 2026-12-22 确认画板没有必要，Agent 相关入口已全部收口到终端「管家」面板，工作台不再硬凑第五个页签。零新增第三方依赖/许可证。

**改动**：

- 工作台页签从「任务 / 环境 / 文件·服务 / 3D / 文档」改为「任务 / 环境 / 文件·服务 / 文档」，移除 `Scene3DWorkbench` 入口派发；
- `Scene3DWorkbench.kt` 与 `rust/scene3d` 保持冻结保留，不删除源码/资产，不改 Rust/JNI，不重编 `libzd_jni.so`；
- About / 首页简介与 README 去掉工作台 3D 描述，避免已撤下的入口继续对外宣传；
- 不改工作台其他页签与管家功能，不新增画板、3D 或其它第五页签。

**验收**：

- `:app:testDebugUnitTest` 通过；
- `:app:assembleDebug` 通过；
- `tools/check-purity-and-deps.py` 通过；零新增依赖、零新增许可证；
- 页面层核验：工作台只渲染四个页签，源码中不再有 `Scene3DWorkbench()` 入口调用（组件文件仍保留）。

**状态**：已完成（2026-12-22）。
### 6.13 v0.2.0 大改版发版记录（2026-12-21）

- **版本 / 提交**：v0.2.0 / versionCode 21，提交 `aa461f7`（release: v0.2.0），tag `v0.2.0`，GitHub Release 已发布。
- **范围**：自研 zd_session 会话宿主与原生分屏、管家四页签（进程/软件/Agent/模型）、ACP 原生会话与登录引导、自研 zdhttp 与网络切换自愈、T13 Rust 运行时收口（rootfs/更新/环境/启动计划）、T14 工作台文档页签与 guest zd 文档桥、统一 Compose 设计系统，以及软键盘提示符/Agent 清单刷新等修复。工作台「画板」（T15）当时仍为未开工规划，3D 工作台继续冻结保留；后于 2026-12-22 改定为直接撤下 3D 入口、保留四页签（见 §6.12）。
- **校验**：APK 11,507,940 B，SHA-256 `003a0d64bb5bb8760a990befd748473cfdc8fab44c322926f7bf00e1fb1e7a3c`；签名证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`；libzd_jni.so 13,942,600 B / `b28056aa…9f83`，libzd_proot.so 700,200 B / `a6f69581…7c8a`（与 PROVENANCE / ProotBinaries.PINNED 一致）。
- **测试 / CI**：本地 Gradle `:app:testDebugUnitTest` 19 套件 / 140 例 / 0 失败（1 跳过）、`:terminal-core:testDebugUnitTest` 51 套件 / 388 例 / 0 失败（78 跳过，Windows native 相关按 TestAssume 跳过）；CI run `50792940315`（`aa461f7`）`build` + `proot-integration-arm64` 均 success。
- **真机**：PGT-AN10 覆盖安装成功，确认 versionCode 21 / versionName 0.2.0，新首页显示「版本 0.2.0」。

### 6.14 v0.2.1 About 文案补丁（2026-12-21）

- **版本 / 提交**：v0.2.1 / versionCode 22，提交 `ab3a073`，修复 v0.2.0 的 About / 首页简介仍只描述旧终端核心范围的问题：补全 zd_session、运行时、zdhttp、ACP、管家、签名 Agent 清单、工作台文档与 3D（其中 3D 表述已于 2026-12-22 随 T15 撤下）。
- **发布关系**：v0.2.0 已发布 tag/APK 保持不动；本版为新的补丁版本，确保已安装 0.2.0 可通过同签名升级。

### 6.15 Hermes Agent 自维护离线包与月度更新（2026-12-21 定案，2026-12-22 已完成；2027-01-02 升级 v1.1.3）

- **来源与版本**：以 `NousResearch/hermes-agent` GitHub 稳定 tag（当前 `v1.1.3`，2027-01-01，MIT）为源，按 aarch64 Debian 13 / PRoot 无头 CLI 构建离线包；不运行官方 `install.sh`，不打包 Electron 桌面与浏览器。
- **分发与下载链接**：包挂在本仓 GitHub Release（与 rootfs 同一发布通道），资产命名 `hermes-<版本>-linux-arm64.tar.zst` 并附 `.sha256`；App 清单里的下载 URL 使用本仓 Release 链接，不走官方链接/官网安装器。
- **更新节奏**：每月维护窗口检查上游稳定 tag，确认兼容后重建并发布新包，递增签名清单条目的 `version`；不做后台自动更新，也不在启动时联网拉取。
- **清单切换**：现有 `script` 渠道先保留；首个 CLI 离线包发布并通过真机安装/卸载验收后，再把签名 `rootfs/agents.json` 的 `hermes` 条目切为 `channel=direct`（`url` + `sha256` + `entry` + `files`/`configs`），并重签 `agents.json.sig`。
- **兼容与边界**：继续保留 `docs/HERMES-PATCHES.md` 所记 proot/uv/facts 修复；安装/卸载仍走 `AgentStore` 的 SHA-256 校验、路径安全与按清单删除；不把第三方运行时并进 APK 或 Rust 依赖，Hermes 及依赖的 MIT/第三方声明随工具包保留。
- **通用化保留**：uv 硬链接 copy 模式、弱网并发/超时默认值、uv 包装器巡检、安装阶段重试不是 Hermes 专属，不随直下包退役；迁移为通用 Agent 环境基线，所有在 guest 内自带 uv/安装器的 Agent 共用，Hermes 只是首个接入方；涉及 Rust/JNI 改名时按 AGENTS.md 走 .so 重编与桥清单门禁。
- **本仓路径收口**：Hermes 工具包、签名清单、rootfs 增量补丁全部走本仓 `pisces19860207/zhengdao-term`：发布使用固定 tag `hermes-v<版本>-linux-arm64`，资产 `hermes-<版本>-linux-arm64.tar.zst` + `.sha256`，URL 固定为 `https://github.com/pisces19860207/zhengdao-term/releases/download/hermes-v<版本>-linux-arm64/hermes-<版本>-linux-arm64.tar.zst`（不跟 `latest`）；签名清单仍是本仓 `rootfs/agents.json` + `.sig`；rootfs 增量继续用本仓 `rootfs-index.json`/patch 链。guest 安装目录定为 `/root/.zhengdao/agents/hermes`，入口 `/root/.local/bin/hermes` 指向包内 wrapper。
- **切换顺序与待改点**：① 新增离线包构建脚本/CI（按 Debian 13 aarch64/PRoot 无头 CLI 布局，内置依赖、通用 uv/弱网基线，并生成完整文件清单）；② 将首包发布到本仓 Release 并真机验证安装/启动/卸载；③ 再把签名 `rootfs/agents.json` 的 `hermes` 条目切为 `channel=direct`（`url`/`sha256`/`installDir`/`entry`/`files`/`configs`）并重签 `agents.json.sig`；④ 通过后再改 `AppState.factoryAgents` 的 Hermes 出厂兜底与旧 `AgentInstaller` 脚本路径；⑤ 首版用全量包，Agent 增量补丁另开项（现有 `direct` 渠道只支持整包解压）。在首包可下载并验签前不得先把下载路径切到本仓，否则安装会指向不存在的资产。
- **可选大组件按需**：Hermes 的 Chromium/Playwright 浏览器（`agent-browser`/`chromium`）与 computer-use 驱动（`cua-driver`）不随离线包分发，首包构建与首次启动都不安装、不自动下载。Chromium 主要面向桌面端且体积大，Agent 自身已有搜索/抓取能力，故**不在 App 内做安装入口、不列入基础验收**，只保留上游 `hermes pm install chromium` 手动后门；`cua-driver` 同样默认不提供入口，需要时从终端手动安装。二者若手动安装，复用通用 uv/弱网/镜像基线并落在私有可执行目录，失败不阻断 Hermes 主程序。
- **状态**：已完成（2026-12-22）。离线包构建脚本/CI、入口软链与受控递归卸载（direct 渠道）已就绪；修复“连同配置卸载”对非空 `/root/.hermes` 只做空目录 rmdir 导致失败的问题（仅允许 `/root/<name>` 或 `/root/.config/<name>` 的独立配置目录受控递归清理，排除共享目录且不跟随软链），Rust 316 项单测与静态门禁通过，真机已用临时 direct 清单验证离线包安装、入口软链、启动与“修复后连同配置卸载”闭环（`/root/.hermes`、`/root/.zhengdao/agents/hermes`、`/root/.local/bin/hermes` 及 installed.json 记录均清理）。2026-12-22 首包发布完成：修复 `hermes-offline.yml` 产物校验管道 `grep -q` 触发 SIGPIPE（提交 `1abb790`），以 `workflow_dispatch` 重跑 run `50855519006` 成功，发布 Release `hermes-v1.0.8-linux-arm64`（资产 `hermes-1.0.8-linux-arm64.tar.zst` 604,774,168 B，SHA-256 `6e100bfa82fb0caa4953c74ecbd632bb0ec52236c66b54dac85f289020d44448`，附 `.sha256`）；签名 `rootfs/agents.json` 已切 `hermes` 为 `direct` 并重签（提交 `36ba676`，raw 线上文件字节一致且 `--verify` 通过）；`AppState.factoryAgents` Hermes 出厂兜底已切 direct、`AgentInstaller` 旧 Hermes 脚本 URL 与专用脚本分支已移除（提交 `82fd723`）；同时同步 Rust `ed25519.rs` 的真实清单签名回归锁并重编 `libzd_jni.so` 为 13,950,080 B / `affe693f839feffec80fe606d2938ad9e187ac8ae6442e8f022493862bbd9901`（提交 `9e39a74`，4 个 PT_LOAD 均 0x4000 对齐），`:app:testDebugUnitTest`、静态门禁与 VM `rust/core` 316 passed / 0 failed / 3 ignored 通过，CI run `50861885249` 的 `build` 与 `proot-integration-arm64` 均 success（仅 Node.js 20 弃用 warning）。真机验收完成（2026-12-22 02:3x，Honor PGT-AN10 / Android 17 / arm64）：`adb install -r` 覆盖安装正式 release 构建成功，清数据后新用户流程重装 Debian 环境（本机共享缓存 rootfs 包因缺同名 `.sha256` 被 fail-closed 拦截，临时改名后联网下载 201,999,860 B 安装成功，验证后删除临时备份）；进入 Agent 页走内嵌 direct 出厂兜底（`渠道 direct · 清单版本 1.0.8`），直下正式 Release `hermes-1.0.8-linux-arm64.tar.zst` 并解包 91,225 项 / 2,311,542,979 B，创建 `/root/.local/bin/hermes -> /root/.zhengdao/agents/hermes/bin/hermes`，`installed.json` 记录 `channel=direct` / `version=1.0.8`；`启动` 进入 `hermes` 首次引导，`hermes --version` 输出 `Hermes Agent v1.0.8 · stable`（Python 3.14.9 / OpenAI SDK 2.54.0）；「连同配置卸载」后 `/root/.hermes`、`/root/.zhengdao/agents/hermes`、`/root/.local/bin/hermes` 均清理且 `installed.json` 为 `{"schema":1,"agents":{}}`，随后再次安装成功，真机当前保持已安装。备注：本轮在线签名清单刷新请求在等待窗口内未返回/未落缓存，新用户路径实际使用内嵌 direct 兜底；线上 raw 清单验签仍由 CI 与本地 `--verify` 保证。
- **1.1.3 升级（2027-01-02）**：上游 `NousResearch/hermes-agent` 稳定版 v1.1.3 的官方 AppImage `HermesBundled-1.1.3-linux-arm64.AppImage`（859,251,880 B / SHA-256 `d7fb35b9fbf02a7db248c822bd820400aaf55d25f7b35d1d07188e430e9292a8`，squashfs 偏移 936456）登记进 `tools/build-hermes-offline.sh`（提交 `0499f9f`）；推送 tag `hermes-v1.1.3-linux-arm64` 触发 `Hermes Offline CLI Build` run `53228882678` 全绿并发布 Release `hermes-v1.1.3-linux-arm64`，资产 `hermes-1.1.3-linux-arm64.tar.zst` 535,009,808 B / SHA-256 `afc4538c62671a04504dc0eee482af0ced3b53e6ca8a959422d6189c6d32505a` + 同名 `.sha256`（Release API digest 与 `.sha256` 一致）。签名 `rootfs/agents.json` 的 hermes 条目更新为 1.1.3 并重签（提交 `40c9438`，raw 线上字节一致、`--verify` 通过）；`AppState.factoryAgents` 出厂兜底同步（提交 `40c9438`）；`rust/core/src/ed25519.rs` 真实清单签名回归锁切新签名并重编 `libzd_jni.so`（生产 9,696,352 B / `e4010c84d24a6b4540d93ca03f049a453b3d7122f6417c1d916003d4ce9f21d7`、QA 9,591,048 B / `27a28f23f5cdefccf544fadb55079e9196b7cfea7005c3280057a878e1b710cd`，见 PROVENANCE 第 63 条）。验证：云主机 `rust/core` 325 passed / 0 failed / 3 ignored + 5 integration passed、安全门禁 PASS；本轮未做真机安装/启动验收。

### 6.16 第一方许可证收紧与随包许可（2026-12-22 已完成）

- **许可口径**：重写根 `LICENSE` 为全仓第一方专有 / 保留所有权利，覆盖 `app/**`、`terminal-core/**`、`core/**`、`native-core/**`、`rust/**`、`tools/**`、`fixtures/**`、`rootfs/**`、`docs/**`、`.github/**`、`assets/**` 第一方内容；明确未授予任何默示许可、禁止自行从源码构建；历史 GPL 版本说明保留。不写针对特定公司的自定义限制条款。
- **外部贡献**：新增 `CLA.md`，外部贡献须签永久版权许可、sublicense/relicense 与专利许可。
- **随 APK 打包**：第一方 `LICENSE` 复制到 `app/src/main/assets/licenses/LICENSE.txt`，`TermSettingsActions.LICENSE_ASSETS` 首位展示；设置页标题改为「随包许可证 / Bundled licenses」，第三方许可证继续随包展示。
- **文档与门禁**：同步 `THIRD-PARTY-LICENSES.md`、`licenses/README.md`、`README.md`、`PROVENANCE.md`、中英文文案与 `TermSettingsGateTest`，并加强许可证门禁。
- **验收**：提交 `18e191d`；本地 `:app:testDebugUnitTest`、`:app:assembleDebug`、`tools/check-purity-and-deps.py` 通过；APK 解包 `assets/licenses/LICENSE.txt` 与根 `LICENSE` 字节一致（SHA-256 `7eae2292b99468f4…`）；CI run `50964839228` 的 `build` 与 `proot-integration-arm64` 均 success。
- **补充审计**：`docs/PROOT-CODE-INDEPENDENCE-AUDIT.md`（提交 `0c5b525`）记录第一方 Rust proot 源码独立性核查。
### 6.17 v0.2.2 小改版发版记录（2026-12-22）

- **版本 / 提交**：`0.2.2` / `versionCode 23`，提交 `f2d04c8`（`release: v0.2.2`），tag `v0.2.2`；GitHub Release 已发布。
- **内容**：单应用语言设置与中英文切换；Hermes 切为 `hermes-v1.0.8-linux-arm64` 离线 CLI 的签名 `direct` 清单与 APK 内嵌 direct 兜底；第一方专有许可收紧、随 APK 打包 `LICENSE` 并新增 `CLA.md`；工作台撤下 3D 页签、保留四页签；README/PROVENANCE 同步，并修复 PROVENANCE 历史条目转义字符损坏。
- **校验**：APK 11,484,269 B / SHA-256 `5d4784b3865ca7be838241c5c8979d8e238bf40453cffdb9e8bd74dd8d30b451`；签名证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`；`libzd_jni.so` 13,950,080 B / `affe693f…d9901`，`libzd_proot.so` 700,200 B / `a6f69581…7c8a`。
- **测试 / CI**：本地 `:app:testDebugUnitTest` 19 套件 / 142 例 / 0 失败（1 跳过）、`:terminal-core:testDebugUnitTest` 51 套件 / 388 例 / 0 失败（78 跳过，Windows native 相关 TestAssume）；CI run `50974720313`（`f2d04c8`）`build` + `proot-integration-arm64` 均 success。
- **真机**：PGT-AN10 覆盖安装成功，确认 `versionCode 23` / `versionName 0.2.2`，首页显示「版本 0.2.2」。

### 6.18 UI/UX 统一紧凑化（2026-12-22）

- **提交**：`39ec55a style(ui): 统一紧凑界面并把裸操作收进按钮`（10 个 Kotlin 文件，零新增依赖，无 Rust/`.so` 变化）。
- **设计口径**：壳页向终端密度靠拢，保持「紧凑、有边界、信息优先」。全局字阶收紧（标题 20sp / 正文 13sp / 标签 12sp），统一圆角为卡片 16dp / 容器 12dp / 小控件 10dp；`ZdCard` 默认内边距 16/14 → 12/10、内部间距 8 → 6，页面根列间距 12 → 8。
- **按钮统一**：新增 `ZdCompactButton`（普通描边 / 主操作 / 危险操作 / 行内小按钮），替换设置页、工作台文件操作弹窗、文档弹窗与最近打开、管家面板、模型供应商、Agent 安装卡中的裸 `TextButton` / 可点文字；「删除」「卸载」类操作使用红色危险样式，确认弹窗与取消按钮同步收进紧凑按钮。
- **设置页**：主题预览卡缩小；创建副本/恢复默认、导入/导出、编辑/删除改为两列紧凑按钮；阳光模式与行高按钮降低高度；界面语言由 3 行单选改为 3 个并排选项（中英文均验证不截断）；「关于」卡片移到「运行日志」之前，真机两次短滑动即可看到。
- **工作台与关联页**：页签胶囊、任务/环境卡片、文件列表行高和操作按钮收紧；文件「操作」弹窗的打开/重命名/删除/导出等均为明确按钮；入口页按钮与留白同步收紧；文档最近打开列表新增可见「删除」按钮（不再只依赖长按）。
- **验证**：本地 `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` BUILD SUCCESSFUL（含设置页门禁）；`:app:assembleRelease` 签名构建成功并覆盖安装 PGT-AN10，实测入口页、设置页中文/英文与语言切换、工作台文件页及「删除」操作弹窗；CI（`39ec55a`）`build`（job `157620640358`）与 `proot-integration-arm64`（job `157620640930`）均 success，仅既有 `actions/upload-artifact@v5` Node.js 20 deprecation warning。未改版本号、未打 tag、未发版。
### 6.19 v0.2.3 皮肤主题与文件管理发版记录（2026-12-22）

- **版本 / 提交**：`0.2.3` / `versionCode 24`，提交 `a803d5e`（`release: v0.2.3`），tag `v0.2.3`；GitHub Release 已发布。
- **内容**：全盘皮肤主题系统与主题工坊（实时预览、可读性护栏、JSON 导入导出、精细 ANSI 0–15、透明纹理、跟随系统/阳光模式）；App 内 SD 卡文件管理（文件/服务与文档页签，SAF 补充入口）；统一紧凑 UI；proot 初始栈 argv、/dev/shm、缓存 bind 与 Git 低速阈值修复。
- **校验**：APK 11,648,933 B / SHA-256 `0a2d87207b270aff4c8506babcc384f8e21fe994319d401e415d6b59a2b4c874`；签名证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`；`libzd_jni.so` 13,925,800 B / `a6c7eaa2572fd6349ca716346f59c1facfe1d355b6f7d4e496182de73b8e3d03`，`libzd_proot.so` 701,264 B / `5755d0c6ef9093a49f0001df9ce94c7d43b1f3bf7b5588c389e4861a13e81ef7`。
- **测试 / CI**：干净 worktree 本地 `:app:testDebugUnitTest` 20 套件 / 149 例 / 0 失败（1 跳过）、`:terminal-core:testDebugUnitTest` 52 套件 / 400 例 / 0 失败（78 跳过，Windows native 相关 TestAssume）；CI run `51053572212`（`a803d5e`）`build` + `proot-integration-arm64` 均 success。
- **真机**：PGT-AN10 覆盖安装成功，确认 `versionCode 24` / `versionName 0.2.3`。
- **发布后主线**：`5418a46` 为 tag 之后推送的 rootfs 开箱工具链/文案准备提交，不包含在本版 APK；其 CI run `51054353744` 亦 success。

### 6.20 运行时保真度、终端兼容性与稳定性加固（2026-12-22，未发版）

- **PRoot 语义边角**：新增 `rust/core/src/guest_identity.rs`，启动前生成 0444 的 `run/zd-proc/{hostname,meminfo}` 与 `etc/hostname` 并 bind 覆盖 `/proc/meminfo`、`/proc/sys/kernel/hostname`；guest hostname 固定 `zhengdao`，meminfo 按宿主内存的 1/12 夹取 512MiB–1GiB（SwapTotal/SwapFree=0）；`rust/proot/src/tracer.rs` 模拟伪 root 下 `uname`/`sethostname`/`setdomainname`；新增 `rust/core/assets/zdcap.sh`（`/usr/local/bin/zdcap`）与 `ZD_GUEST_HOSTNAME` 环境项。`inotify` 夹具补绑定别名目录事件名断言；软/硬链能力探测写入 `zdcap` 输出；修复 shebang 解释器 `argv[0]` 被解析为软链真实路径导致 `#!/bin/sh` → busybox 误判 applet 的问题（保留 shebang 原路径）。Android SELinux/`/proc` 硬边界与只读态语义记录在 `docs/LINUX-RUNTIME-FIDELITY-AUDIT.md` §9。
- **PTY/会话稳定性**：`rust/session/src/host.rs` 在 Linux 下用 `waitid(WEXITED|WNOWAIT)` 等待 shell leader 退出、清理同进程组后台残留后再回收，避免 shell 退出后 `cmd &` 泄漏；新增真实 PTY `Ctrl+C`（`AFTER:130`）与 `jobs` 后台作业回归，`rust/session/tests/soak.rs` 覆盖多轮 spawn/exit、3×2000 行输出、8 次 pane split/close 与 200 轮 `--ignored` 长跑（fd/线程/VmRSS）；CI 显式运行 ignored soak。
- **VT grapheme 与回滚预算**：`rust/vt/src/emulator.rs` 将 ZWJ、肤色修饰符、区域指示符配对与键帽组合保留在单格（无法附着的修饰符丢弃，避免退化成独立基字符）；回滚行数按 256Ki 单元格预算收紧；新增 4 个回归（含固定种子 fuzz 与宽屏预算）；Kotlin `TerminalTextPainter.kt` 同步 RI 宽 2 与同格 grapheme 消费（该改动已随并发皮肤提交 `795e097` 入库）。
- **验证与产物**：Linux 云主机 `rust/core` 319 passed / 0 failed / 3 ignored（`runtime_golden` 5 passed）、`rust/session` 24 + soak 2 + ignored 1 passed、`rust/proot` 24+3 passed（含 `aarch64-unknown-linux-gnu` cargo check）；Windows `rust/vt` 94 passed；`check_jni_signatures.py`、`check-proot-matrix.py`、`check-unsafe.py`、`check-purity-and-deps.py`、`jni_bridge_manifest.py --check` 通过；NDK r27.2.12479018 重建 `libzd_jni.so` 13,962,816 B / `efc7788a7e2b1bd5fd0f0c65c0daf6cb32d52bb77c608db8db1ca590a4ec211d`（源码 digest `b718086a…8dbd3` 匹配）、`libzd_proot.so` 702,216 B / `e71da66ec4d18eff977e6e826fa36cc83e1be83c962adc9a6e6504951e8d8ed1`，均 16KB 页对齐；`ProotBinaries.PINNED` 与 `PROVENANCE.md` 已同步；未改 `versionCode`/`versionName`、未发版。
- **CI 与真机**：ARM64 集成测试初轮暴露 `#!/bin/sh` 被解析成 busybox 导致 `zdcap: applet not found`，已由 `3154010` 修复 shebang 解释器 `argv[0]` 并重编，CI run `51074877254` 的 `build` 与 `proot-integration-arm64` 均 success。干净 worktree 从 `3154010` 构建 release APK（11,681,553 B / SHA-256 `498d1e7016cf4d0541f89ce8e1117a4e0d51987f3f2b1a8b4014f408aebf9845`）并覆盖安装 PGT-AN10（Android 17 / API 37）：终端提示符为 `root@zhengdao`；`cat /etc/hostname`、`cat /proc/sys/kernel/hostname`、`uname -n` 均为 `zhengdao`；`zdcap` 输出 `hostname=zhengdao`、`proc_hostname=zhengdao`、`proc_mem_total_kb=950563`、`uname_release=5.15.194-android13-8-gd1cdcc28f0f7`、`uname_machine=aarch64`、`dev_shm=writable`、`flock_root=ok`、`flock_workspace=unsupported`、`hardlink_root/workspace=copied-not-linked`（真机进一步手工探测 `/root`、`/tmp`、`/dev/shm`、`/workspace` 的硬链均为不同 inode / `nlink=1`：App 启动始终带 `--link2symlink`，`NR_LINKAT` 对普通文件统一走独立复制回退，并非仅共享存储；详见审计 §9.3）。真实 PTY 中 `sleep 30` 经 `^C` 立即打断并返回 `RC:130`，`sleep 30 &` 显示 `[1] 31739`，`jobs` 显示 `Running sleep 30 &`，`kill %1` 后显示 `Terminated`。后台边界：该机 `settings_enable_monitor_phantom_procs=false` 且 app 在电池优化白名单，后台 FGS/guest 实测存活 20+ 分钟；但强停/系统回收/覆盖安装会带走内存会话且不可恢复，`START_STICKY` 重建无会话时自停、不假装恢复（审计 §9.5）。未改版本号、未发版。

### 6.20 主题工坊支持终端背景图（2026-12-22）

- **提交**：`795e097 feat(skin): 主题工坊支持终端背景图与遮罩`（12 个文件，零新增第三方依赖，无 Rust/`.so` 变化，未改版本号/未打 tag）。
- **交互口径**：只在主题工坊的终端页签新增「终端背景图」：可从系统照片选择器选图、更换、移除，并用「背景遮罩」滑杆（0–90%，默认 55%）调节终端底色压图强度；编辑器内小预览、大预览和主题卡片缩略图实时更新，随自定义皮肤保存。选中的照片压缩成最长边 1600px 的 JPEG（按 EXIF 纠正方向）存入 App 私有目录 `files/skin-backgrounds`，按皮肤引用文件名关联，不随皮肤 JSON 导出/导入；删除、复制皮肤与取消编辑时按引用清理或复制图片。阳光模式自动关闭背景图，壳页仍只使用纯色与程序化纹理。
- **渲染**：`AppSkin` 新增 `terminalBackground: TerminalBackgroundSpec(imageName, scrim)`；`TerminalView` 新增透明底色模式，`TerminalTextPainter` 可跳过默认底色填充，仅终端画布层叠加照片与终端底色遮罩，默认单元格透明让照片透出，反显/选区/光标仍正常绘制。
- **验证**：本地 `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` 通过（含新增背景规格、阳光关闭、导出 JSON 不含图片测试与设置页门禁）；`:app:assembleRelease` 签名构建成功；PGT-AN10 覆盖安装实测选图、遮罩滑杆 55%→18% 实时预览、大预览与主题卡缩略图、终端画布照片背景及 `ls` 文本/彩色输出；随后删除测试皮肤确认回落到默认。真机测试推送的临时照片与编辑取消产生的临时背景图均已清理。`check-purity-and-deps.py` 通过。CI run `51072104064`（`795e097`）的 `build`（job `157695062372`）与 `proot-integration-arm64`（job `157695061703`）均 success；仅 `build` 有 1 条既有 `actions/upload-artifact@v5` Node.js 20 deprecation warning，无失败 annotation。

### 6.21 增加苹果预设主题并把跟随系统排到第六（2026-12-22）

- **提交**：`72ddce0 feat(skin): 增加苹果预设主题并调整内置顺序`（5 个文件，零新增依赖，无 Rust/`.so` 变化，未改版本号/未打 tag）。
- **样式**：新增内置预设「苹果 / Apple」（id `apple`）：壳面取 Safari/macOS 浅色口径（背景 `#F5F5F7`、表面 `#FFFFFF`、文字 `#1D1D1F`、主色 `#0071E3`、次级灰 `#6E6E73`），终端取 macOS Terminal Pro 黑底（`#000000` + `#FFFFFF` 文字、白色光标、`#3A3A3C` 选区）配 Terminal.app 原版 16 色 ANSI 色板（`#C23621` 红、`#25BC24` 绿、`#ADAD27` 黄、`#492EE1` 蓝、`#D338D3` 品红、`#33BBC8` 青及对应高亮色，不做提亮改写）；因原版蓝/红在黑底上对比度低于 4.5:1，可读性评级为 GOOD（良），其余正文与终端前景仍 ≥15:1。
- **顺序**：内置预设固定为 经典 / 琥珀 / 复古绿 / 日光 / 苹果 / 跟随系统，设置页两列布局中「跟随系统」位于第六格；中英文资源与 `builtInSkinNameRes` 同步，内置皮肤只读且可复制编辑。
- **验证**：本地 `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` 通过（新增苹果可读性与第六位顺序回归）；`:app:assembleRelease` 签名构建成功；PGT-AN10 覆盖安装实测主题卡片顺序、选中苹果后的设置壳与终端黑底配色（提示符红色 `#C23621`、`ls --color=always /` 目录品红 `#D338D3`、链接青色），验收后已恢复「跟随系统」。CI run `51078340433`（`72ddce0`）的 `build`（job `157716590314`）与 `proot-integration-arm64`（job `157716589610`）均 success；仅 `build` 有 1 条既有 Node.js 20 deprecation warning，无失败 annotation。

### 6.22 五个非苹果预设各补一套偏暖多彩 ANSI 色板（2026-12-22）

- **范围**：按用户口径，经典 / 琥珀 / 复古绿 / 日光 / 跟随系统各补一套「五颜六色、偏暖」的 ANSI 16 色板（参考 Claude Code 暖橙与多色强调取向，但色值独立校对）；「苹果」保持 Terminal.app 原版色板不变。
- **色板**：`SkinPresets.kt` 新增 `warmClassic16`（浅底暖彩）、`warmAmber16`（黑棕底暖彩）、`warmGreen16`（深绿底暖彩）、`warmDaylight16`（纯白底高对比暖彩）、`warmSystem16`（跟随系统浅/暗终端共用）；经典/琥珀/复古绿/跟随系统浅色替换原 xterm/classic/mocha ANSI，日光在 `sunlight(classic)` 基础上显式套用 `warmDaylight16`。
- **验证**：新增单测断言五套暖彩互不相同、跟随系统浅/暗共用一套、五套对应皮肤均保持 EXCELLENT 且 ANSI 主色 ≥ 4.5:1，苹果仍为 Terminal.app 原版色板与 GOOD；本地 `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` 通过，`:app:assembleRelease` 构建成功，PGT-AN10 覆盖安装实测经典预设终端提示符暖红与 `ls` 彩色输出，验收后恢复「跟随系统」。
### 6.23 v0.2.4 主题增强与运行时加固发版记录（2026-12-22）

- **版本 / 提交**：`0.2.4` / `versionCode 25`，提交 `3f1923c`（`release: v0.2.4`），tag `v0.2.4`；GitHub Release 已发布。
- **内容**：主题工坊终端背景图/遮罩、苹果预设与五套暖彩 ANSI 预设；PRoot guest 身份（hostname `zhengdao`、合成 `/proc/meminfo`、`uname`/`sethostname`、`zdcap`/inotify）、VT grapheme、PTY 作业控制/回收、busybox shebang `argv[0]`；并入 rootfs 开箱工具链脚本与约 300 MB 文案口径（签名 rootfs 包尚未重建）。同步修复 PROVENANCE 原生库哈希表滞后和条目编号重复。
- **校验**：APK 11,683,853 B / SHA-256 `0615109278bf37c6e80133da9c2b25019386dff1e78219d9a7350392e4406e8f`；签名证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`；`libzd_jni.so` 13,962,816 B / `efc7788a…4ec211d`，`libzd_proot.so` 702,216 B / `e71da66e…e8d8ed1`。
- **测试 / CI**：本地 `:app:testDebugUnitTest` 20 套件 / 149 例 / 0 失败（1 跳过）、`:terminal-core:testDebugUnitTest` 52 套件 / 403 例 / 0 失败（78 跳过，Windows native 相关 TestAssume）；CI run `51102933565`（`3f1923c`）`build` + `proot-integration-arm64` 均 success。
- **真机**：PGT-AN10 覆盖安装成功，确认 `versionCode 25` / `versionName 0.2.4`。

### 6.24 终端快捷键条语义修复（2026-12-23，未发版）

- **提交**：`6ad781a fix(terminal): 快捷键条方向键遵循 DECCKM 并消费粘滞修饰`（5 个 Kotlin 源码/测试文件，零新增依赖，无 Rust/`.so` 变化，未改版本号、未发版）。
- **修复**：`TerminalKeyMap.keyBarSequenceFor()` 统一生成快捷键条序列，方向键/Home/End 按 `emulator.isCursorKeysApplicationMode`（DECCKM）输出 `ESC O A/H/F/C` 或 `ESC [ A/H/F/C`，并合并粘滞 Ctrl/Shift/Alt 修饰；`TerminalViewState.sendKeyBarSpecialKey()` 一次发送并清空三个粘滞状态，`SHIFT` 在 `commitText`/`sendKeyBarInput` 后立即消费（不再像大写锁定）；快捷键条特殊键与硬件键盘共用映射入口。
- **验证**：新增 `keyBarSequencesHonorCursorModeAndStickyModifiers` 与快捷键条接线源码门禁；Windows `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` BUILD SUCCESSFUL；签名 release APK 覆盖安装 PGT-AN10 实测普通模式 ↑→`^[[A`，`tput smkx` 后 ↑/Home/End/→→`^[OA/^[OH/^[OF/^[OC`，Ctrl+↑→`^[[1;5A` 且后续 `x` 为小写，Shift+←→`^[[1;2D` 且后续 `ab` 为小写，Shift+Tab→`^[[Z` 且后续 `cd` 为小写，TAB 补全 `ec`→`echo`；CI run `51282494551` 的 `build` 与 `proot-integration-arm64` 均 success（仅既有 Node.js 20 deprecation warning）。
- **已知未修**：~~快捷键条编辑/补全不同步 `TerminalViewState.inputLine`，已登记 §6.5 E1~~（已由 T25 修复，见 §6.25）。

### 6.25 E1/E2 修复与真机验证（2026-12-23，`d3cfa91`，未发版）

- **E1 高危确认读取真实命令行**：新增 `TerminalCommandLine.extract(rows, cursorRow, prompt)` 从终端可见屏幕提取提示符后的当前行；`TerminalViewState` 首次输入前捕获提示符前缀，回车时从屏幕取命令，屏幕不可用才退回 `inputLine`。方向键/Home/End/DEL/TAB 等编辑键清空 `KnowledgeBaseHints` 旧行缓存；`sendKeyBarSpecialKey` 语义修复保留。覆盖快捷键条 HOME+DEL、TAB 补全、硬件 Ctrl 编辑等修改 shell 行缓冲但 `inputLine` 不知情的路径。
- **E2 SAF 自选包校验**：`ComposeTerminalActivity.installFromSafUri` 不再直接 `RootfsInstaller.install(appContext, archive)`；复制到 `.saf.part` 后走与本地缓存包共用的 `installGatedLocalArchive()`：`IndexTrust.gateForLocal`（签名索引/本机上次装成记录；SAF 无 sidecar 传空）→ `RootfsDownloader.verifySha256` 逐字节校验 → 通过后才替换正式缓存名并带 `expectedSha` 安装；拒绝时删除临时包且不动原缓存。
- **文件**：`TerminalCommandLine.kt`（新增）、`TerminalViewState.kt`、`ComposeTerminalActivity.kt`、`TerminalCommandLineTest.kt`（新增 5 例）、`TerminalSessionWiringGateTest.kt`（新增 E1/E2 源码门禁 2 例）；仅 Kotlin 改动，零新增依赖，未触碰 Rust/`.so`，未改版本号、未发版。
- **验证**：`:terminal-core:testDebugUnitTest :app:testDebugUnitTest` BUILD SUCCESSFUL；`:app:assembleRelease` 成功并覆盖安装 PGT-AN10。真机 E1：定义无害同名函数 `shutdown(){ echo SAFE_E1_BYPASS; }` 后，① 输入 `xshutdown` → 快捷键条 HOME → DEL → 回车，弹窗显示 `shutdown`（旧实现会显示/检测 `xshutdown`）；② 输入 `shutd` → 快捷键条 TAB 补全为 `shutdown ` → 回车，弹窗显示 `shutdown`；取消后提示符干净，已 `unset -f shutdown` 清理。E2 本轮只做源码门禁 + 既有 Rust `gate_for_local` 单测覆盖，未清数据触发首次安装 SAF UI，真机 SAF 选择路径待下次首次安装时复验。
- **CI**：run `51297805653`（`bdc646a`）的 `build` 与 `proot-integration-arm64` 均 success；仅既有 `actions/upload-artifact@v5` Node.js 20 deprecation warning（非本批引入）。

### 6.26 危险命令对话框主题化与按钮统一（2026-12-23，未发版）

- **范围**：`ShellTokens` 新增 `dialogContainer`、`onDialog`、`onDialogMuted`、`dialogAction`、`onDialogAction`、`dialogCancel`、`onDialogCancel`、`dialogOutline` 八个令牌；六套内置预设（经典 / 琥珀 / 复古绿 / 日光 / 苹果 / 跟随系统）与跟随系统暗色变体逐套显式配色，自定义皮肤与阳光变体由核心色派生，旧版皮肤 JSON 缺少这些字段时自动派生补齐，存在但格式非法仍拒绝。
- **对话框**：危险命令确认框改为主题化底色与圆角，顶部用 `errorContainer` 警示徽标，命令正文放入等宽代码块（`dialogCancel` 底 + `dialogOutline` 边），原因与「粗略提示」说明分层显示；「仍然执行」为填充式危险主按钮（`dialogAction`/`onDialogAction`），「取消」为带底色与描边的包裹按钮（`dialogCancel`/`onDialogCancel`/`dialogOutline`），不再使用裸 `TextButton`。终端页「复制历史」「顶部三个圆点」弹窗同步使用主题对话框色并改为 `ZdCompactButton`；`AppThemes` 将 `surfaceContainer*` 映射到皮肤，其他页面默认 Material 弹窗不再回落基线色。
- **验证**：新增全预设对话框对比度测试（正文 ≥7:1、辅助文字 ≥4.5:1、按钮文字 ≥4.5:1、描边 ≥1.5:1，同时校验默认弹窗 `onSurface`/`onSurfaceVariant` 在对话框底色上可读）、旧皮肤缺字段回退与坏色拒绝测试、危险命令对话框接线源码门禁；本地 `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` BUILD SUCCESSFUL；`git diff --check` 通过；CI run `51301367859` 的 `build` 与 `proot-integration-arm64` 均 success（仅既有 Node.js 20 deprecation warning）。
- **真机验收**：用本机 release keystore 构建 APK（11,696,841 B）并覆盖安装 PGT-AN10（Android 17，0.2.4 数据保留）；在终端输入 `shutdown` 触发危险命令对话框，实测「跟随系统」浅色、「琥珀」暗色与「苹果」浅色三套主题：圆角对话框底色/文字/描边、危险徽标、等宽命令块、粗体原因、次要提示与两个包裹按钮均正确随主题切换；点「取消」后对话框关闭、提示符恢复且无残留命令；验收后恢复「跟随系统」主题。未改版本号、未发版。

### 6.27 终端顶栏标题字号统一（2026-12-23，未发版）

- **改动**：`ComposeTerminalActivity.kt` 顶栏共享标题 `Text` 在 `titleSmall` 基础上显式设 `fontSize = 18.sp`、`lineHeight = 24.sp`；Debian 标题「证道 - Debian $distroLabel」与回退系统 shell 标题「证道 - 系统 shell」共用同一居中标题槽和字阶，切换环境时字号与位置一致。仅 Kotlin UI 改动，无 Rust/`.so`/版本号变化。
- **验证**：本地 `:app:testDebugUnitTest :app:assembleRelease` BUILD SUCCESSFUL；PGT-AN10 覆盖安装后终端顶栏截图确认标题为 18sp 且居中显示。

### 6.28 ✅ B14/B11 与 TerminalLinkScanner 误报校准（2026-12-23，未发版）

- ✅ **B14 OAuth 统一 JSON AST**：`rust/core/src/zdhttp/oauth.rs` 删除手写 `json_get_string` / `json_get_u64`，改用 `providerstore::{parse_json, J}` 按顶层字段严格取 `access_token` / `refresh_token` / `token_type` / `expires_in` / `scope`；畸形 JSON、根节点非对象、错类型字段与空 `access_token` 明确报 `OAuthError::Protocol`，嵌套对象里的同名诱饵字段不再被误读；保留 `expires_in` 数字或数字字符串兼容。新增 `token_response_uses_top_level_json_ast_and_rejects_malformed`。
- ✅ **B11 DoT 本地 TLS 测试服**：`zdhttp/mod.rs` 抽出私有 `open_conn_ex_tls` 与 `dot_exchange_with_tls`，仅测试可注入带本地自签根证书的 `ClientConfig`，生产 `dot_exchange` 仍走系统证书验证器；新增自签测试 fixture `rust/core/tests/fixtures/dot-localhost-{cert,key}.pem`（SAN `localhost`/`127.0.0.1`，仅测试用）与本地 rustls DoT 服务测试，验证 2 字节长度前缀收发、DNS 响应解析（203.0.113.9 / TTL 60）及零长度响应被拒绝；测试服保持连接至断言结束后释放，避免 Linux 下提前关闭触发 RST 竞态。
- ✅ **TerminalLinkScanner 误报校准**：Rust `ops::scan_links` 与 Kotlin `TerminalLinkScanner` 同步新增三条过滤：① URL 起点紧贴路径/标识符拼接字符（ASCII 字母数字、`_`、`.`、`/`、`-`、`:`）不命中（拦 `/tmp/https://…`、`xhttps://…`）；② 源码/配置字符串字面量（前置引号且行前缀以 `=`、`:`、`(`、`,`、`=>`、`return` 结尾）不命中，保留 `git clone https://…`、`echo "https://…"` 与括号/方括号中链接；③ authority 主机必须非空、首尾非 `.`/`-` 且含字母数字（过滤 `https://...`、`https:///path`、`https://.bad/x`）。尾标点/闭合符与 UTF-16 坐标口径不变。
- **验证**：Linux 上 `rust/core` 全量 `cargo test --locked` 通过（322 个 lib + 5 个 golden，3 个 live 测试按设计忽略），DoT 本地 TLS 用例 30 次连续复跑通过；Rust `cargo check --tests --target aarch64-linux-android --locked` 通过；Windows `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` BUILD SUCCESSFUL（含新增 Kotlin 扫描器正负例）；NDK r27.2.12479018 重建 `libzd_jni.so` 13,967,456 B / `5dc2946ac3b017608fccaf9dfa8b94fc17eb13868af3bdde144777b5b07f010b`（4 个 PT_LOAD 均 0x4000 对齐），同步 `PROVENANCE.md` §4 与第 47 条；未改版本号、未发版。

---

## 七、内嵌 GUI 显示宿主方案（2026-12-23 定案，未实现）

> 用户 2026-12-23 定：证道终端内置 GUI 显示宿主，单 APK、单 GUI 应用全屏、无桌面；只做单应用内嵌 Wayland compositor，不做桌面级 compositor。
> 本节取代 §四 / §6.0 中“否决一切 Wayland compositor”的旧口径；**当前仅定案与调研，尚未落代码**。手机按“最多一两个 Agent”设计，单个装好后约 0.5–2GB。

### 7.1 产品边界（硬约束）

- **单 APK**：APK 内置显示宿主（Android Surface + Rust compositor）；rootfs 只负责跑 Linux 应用，不把显示服务塞进 rootfs。
- **单 GUI 应用全屏会话**：同一时间只允许 1 个 GUI 应用；不支持第二个、第三个并存。
- **不做桌面**：不做多窗口、平铺、标题栏拖拽、多显示器、多任务、窗口自由缩放；不提供桌面形态。
- **显示方向**：输出分辨率跟手机，旋转和缩放跟随 Android Activity 方向。
- **后台保活**：GUI 应用退到后台时不能被系统杀；由前台服务 `GuiSessionService` 持有会话和进程组。实际仍受 Android 系统边界约束（强停、系统回收、覆盖安装、默认开启的 phantom process killer 不承诺永不被杀，参见 `docs/LINUX-RUNTIME-FIDELITY-AUDIT.md` §9.5）。
- **入口与出口**：从“管家 → Agent 页签”的“启动”进入；关闭 GUI 应用或退出后 kill 进程组，回到终端界面，而不是桌面。
- **Agent 页签**：只动态显示已安装 Agent；沿用现有“启动 / 卸载”按钮；未安装不出现；右上角“＋ 添加 Agent”进入目录页安装，不让用户进终端敲命令。
- **包管理**：安装成功后自动删除原包；只有安装失败才保留原包供重试；`.deb` 优先 `dpkg-deb -x` 解包，AppImage 在 proot 无 FUSE，走解包运行。
- **ACP 下线**：现有 ACP 原生会话入口下线；GUI Agent 自带界面，控制面 harness 也只走自己的 GUI 启动 CLI，不需要证道做 ACP 宿主。Rust `acpsession`/`acpfs`/`acpterm` 代码可暂留但不再暴露 UI。
- **依赖与许可证口径**：依赖尽量少；不引入第三方源码、不新增第三方代码与许可证义务，依赖除外；架构参考只读文档、不复制代码。

### 7.2 总体架构

```
Compose UI / Android 壳（Kotlin）
  管家 Agent 页签 / ＋添加 Agent / 详情与进度
  GuiActivity（单 SurfaceView）/ GuiSessionService（前台服务）
                 │
            rust/zdjni（单一 JNI 桥，禁止双实现）
                 │
  Rust（静态编入 libzd_jni.so）
   rust/gui：最小 Wayland compositor 数据面 + Surface/EGL + 输入队列
   rust/core：agentstore / 安装器 / prootexec / zdhttp / manifest 校验
   rust/session：进程组与生命周期
                 │
        zd_proot（rootfs 运行环境）
                 │
  Debian 13.8 guest：单个 GUI 应用（AppImage / .deb）
  Wayland / XWayland + Turnip/PanVK + Mesa Zink + wl_shm
```

| 层 | 负责 | 明确不做 |
|---|---|---|
| Kotlin / Compose | 管家 Agent 页签、目录页、安装进度、`GuiSessionService` / `GuiActivity`、Surface 生命周期、通知、权限、触摸/键盘事件采集、旋转配置变化、剪贴板桥 | 不写 compositor 逻辑、协议解析、安装校验、进程组管理；不留 Kotlin 备用实现 |
| Rust `rust/gui`（建议新建，纯 rlib 静态编入 `libzd_jni.so`，不新增 `.so`） | 最小 Wayland 服务端、`wl_shm` 缓冲与合成、单应用全屏输出、输入事件转发、输出 transform、帧同步；Android Surface/EGL 仅放薄 `sys` 模块 | 不引 Smithay / winit / egui 整套框架；不复制第三方 compositor 源码；不做窗口管理、任务栈、标题栏、多输出 |
| Rust `rust/core` | `agentstore`、目录 manifest 解析/验签、事务式安装器（下载/校验/staging/原子切换/删原包）、`prootexec`、启动计划、卸载清理 | 不把 `dpkg`/`apt`/可执行脚本暴露给 UI 当命令执行；不执行 `.deb` 的任意 maintainer scripts |
| `zd_proot` + Debian 13.8 rootfs | 承载单个 GUI 应用及其依赖、Wayland/XWayland、字体、输入法、GPU 用户态驱动 | 不承载桌面环境；不跑 systemd；不承诺 FUSE / 嵌套 ptrace / 真 root |

**Rust 边界约定**：新逻辑默认 Rust；Kotlin 只留 Compose UI、Activity/Service/通知、权限、Surface 生命周期和薄 JNI 转发；Rust 出错由调用点明确失败（fail-closed），不静默回退 Kotlin。

### 7.3 底层显示、输入与图形栈

- **显示路径**：`GuiActivity` 仅 1 个 `SurfaceView` → Surface/EGL → Rust compositor → guest Wayland/XWayland 应用。一个 GUI 会话 = 一个 Surface + 一个 compositor + 一个 GUI 进程组。
- **单应用合成**：只合成当前应用；应用自己的子窗口/模态对话框仍合成到同一个 Surface，不映射成新的 Android Task；不实现窗口装饰、任务切换、平铺。
- **缓冲路径**：优先 `wl_shm`（CPU 共享内存）→ EGL 纹理 → Surface；首版优先正确与兼容，damage/零拷贝/三缓冲按实测再优化。`MESA_VK_WSI_DEBUG=sw` 让 Mesa Zink 走软件 WSI 输出到 `wl_shm`，避免 Vulkan WSI 直接抢 Android Surface。
- **GPU 路径**：
  - 高通 Adreno 6xx+：Turnip KGSL + Mesa Zink；
  - Mali：PanVK-kbase（Mali v10+）+ Mesa Zink；
  - 非高通/不可用：VirGL → lavapipe → llvmpipe 逐级回退；
  - 启动前用 `vulkaninfo` / `eglinfo` / 设备节点探测，探测失败不硬闯硬件路径。
- **XWayland 分阶段**：先原生 Wayland；Electron/X11 应用先走 rootful XWayland 兜底；rootless + XWM 视实际应用兼容性后补，不作为首版目标。
- **输入**：Android 触摸/鼠标、硬键盘、软键盘、剪贴板 → Wayland `wl_seat` / pointer / keyboard / touch / text-input → guest；中文输入法需验证 rootfs 内 fcitx5（Wayland text-input / XWayland XIM）链路。
- **旋转与缩放**：Activity 配置变化 → Surface 尺寸变化 → compositor 更新输出尺寸/transform → guest 收到输出变化；不提供应用内自由缩放和拖拽窗口。
- **音频（可选）**：PipeWire → AAudio；首版不阻塞 GUI 主链路。
- **帧同步**：保留 vsync + 基本 frame pacing/双缓冲；单应用全屏不需要多窗口 FramePacer 调度器。

### 7.4 进程模型与关键流程

**服务与状态**

- `GuiSessionService`：前台服务，唯一会话 owner；通知常驻，提供“返回 GUI / 关闭会话”。
- `GuiSession` 状态：`idle → starting → running → stopping → idle`；同一时刻只允许一个 `running`。
- 进程组：GUI 应用与子进程统一放入独立进程组；记录 `pgid`；关闭时对整组 `SIGTERM → 超时 → SIGKILL`，回收所有子进程。

**启动流程**

1. Agent 页签点“启动” → 检查 installed manifest、包目录、入口可执行。
2. 启动 `GuiSessionService` 前台服务 → 校验系统门槛（Debian/glibc/KVM 等）→ 生成启动计划（proot 参数、env、`XDG_*`、Wayland socket、rootfs bind）。
3. 启动 compositor（`rust/gui`）并创建 Wayland socket；启动 guest GUI 进程组。
4. `GuiActivity` 绑定 SurfaceView → compositor 输出到 Surface → 应用全屏显示。
5. 启动失败：清理进程组和 socket、停止服务、回 Agent 页签给出错误原因（不留下半启动状态）。

**后台与关闭**

- 用户切后台：Activity 可销毁/重建，服务与 GUI 进程组继续运行；前台通知保活；必要时按现有逻辑申请电池优化白名单。
- 用户返回：Activity 重新绑定同一 Surface 输出，不重启应用。
- 用户关闭/退出：发关闭请求 → 终止整个 GUI 进程组 → compositor 清理 Wayland socket/缓冲 → 停止前台服务 → 回到终端界面。
- 应用崩溃：guest 进程组退出 → 服务检测到 leader 退出 → 清理整组、停止服务；不假装恢复。
- 第二个 GUI 启动请求：直接拒绝并提示“先关闭当前 GUI 应用”，不做多会话排队。

### 7.5 安装、Agent 页签与存储

**Agent 页签（复用现有 UI）**

- 主列表只列已安装 Agent；保留“启动 / 卸载”。
- 右上角“＋ 添加 Agent” → 目录页（内置 `agents-catalog.json` 兜底 + 启动时从证道 HTTPS 拉最新目录；沿用现有 Ed25519 验签/HTTPS + 包 SHA-256 校验思路）。
- 目录条目字段：`id` / 名称 / 厂商 / 分类（自带 Agent、控制面 harness、IDE）/ 版本 / 包格式（`.deb` / AppImage）/ 架构（arm64）/ 下载 URL / SHA-256 / 下载大小 / 安装后预计占用 / `minDebian` / `minGlibc` / `requiresKvm` / 入口 / 卸载清理项。
- 详情页显示大小、占用、系统门槛、来源；不满足门槛按钮置灰并写明原因。

**安装事务（成功删原包，失败保留）**

1. 下载到 App 私有临时目录（记录进度、可取消；下载源用厂商官方地址，不把安装包塞进 APK）。
2. 校验 SHA-256 / 包类型。
3. 解到 `staging`：`.deb` 用 `dpkg-deb -x`（不跑 maintainer scripts）；AppImage 用 `--appimage-extract`（或 `APPIMAGE_EXTRACT_AND_RUN=1`），proot 无 FUSE 时不走 FUSE。
4. 验证入口（`AppRun` 可执行、`.desktop` 的 `Exec` 可解析、目录无越界软链）。
5. 原子 rename 切换为正式安装目录；写 installed manifest；**成功后删除临时原包和 staging 残留**。
6. 失败：不写 manifest、不破坏旧版本、**保留原包**供“重试”；更新时新包装到新 staging，成功后切新删旧，失败保留旧版本与新包。
7. 卸载：删除安装目录 + manifest + 该 Agent 的 XDG 数据/缓存（用户项目目录不动；用户配置是否清理可在卸载确认框选择）。

**存储口径**

- 共享同一个 rootfs，不为每个 Agent 建独立 rootfs；每个 Agent 只占自己的安装目录 + `~/.config` / `~/.local/share` / `~/.cache`。
- 手机按 1–2 个 Agent 设计：单个 0.5–2GB 常见，两个 2–4GB；AppImage 解包后约为原包 2 倍左右，必须只留一份。
- Hermes Agent Desktop 只有 AppImage，首次启动会解 payload 到 `$XDG_DATA_HOME/hermes/bundles`，启动前保证该目录可写。
- 低存储设备建议一次只留一个；安装前展示预计占用；不保留历史版本。

**ACP 入口**

- `AgentCardsScreen` 中 ACP 原生会话入口移除或隐藏；`AcpSessionActivity` 不再作为用户路径。
- Rust `acpsession` / `acpfs` / `acpterm` 可暂留（是否删除另开清理项）；GUI 应用内部的 ACP（如 Zed/Kiro 等）不属于证道 ACP 宿主。

### 7.6 Agent 清单（2026-12-23 口径）

> 用户 2026-12-23 定：**Hermes Agent、OpenCode 保留**；上一轮“小公司/个人项目全剔除”的口径放宽为保留这两个；其余仍以主流大厂 + 少量保留项目为主；本地模型/通用聊天类（LM Studio、Jan、AnythingLLM、Cherry Studio、Chatbox 等）不考虑。

| 产品 | 归属 | ARM64 Linux 包 | 备注 |
|---|---|---|---|
| **Claude Desktop Linux** | Anthropic | 官方 `.deb`；社区 AppImage | Ubuntu 22.04+/Debian 12+；Cowork 依赖 QEMU/KVM，proot 内禁用/隐藏；Chat / Claude Code 可用 |
| **ChatGPT Desktop（含 Codex）** | OpenAI | `.deb` / `.rpm` | Ubuntu 24.04/26.04 或 Debian 13；Linux preview；无 AppImage |
| **Google Antigravity** | Google | `.deb`/APT + AppImage + tar.gz | glibc 2.28+；大厂里目前唯一同时有 ARM64 `.deb` 和 AppImage 的 |
| **Kiro IDE** | AWS | `.deb` / tar.gz | Ubuntu 24+/Debian 13+；无 AppImage；Amazon Q Developer IDE 插件已进入 EOL 流程 |
| **Trae** | 字节跳动 | `.deb` / `.rpm` | Ubuntu 20.04+/Debian 10+；无 AppImage |
| **Qoder** | 阿里 | `.deb` / `.rpm` | arm64；无 AppImage |
| **VS Code + GitHub Copilot** | Microsoft | `.deb` / `.rpm` / tar.gz | 可选，IDE + Agents 窗口形态，不是独立 Agent 客户端 |
| **OpenCode Desktop** | 保留 | `.deb` / `.rpm` / AppImage | ARM64 齐全；v2.6.x 已迁到 Rust/Rune 原生桌面；Linux 需 glibc 2.31+ |
| **Hermes Agent Desktop** | 保留 | AppImage（无 `.deb`） | ARM64；官方要求 Ubuntu 24.04 / Debian 13（glibc 2.39）+ FUSE；proot 必须解包运行；v1.0.8 AppImage 实测约 943MB；首次启动解 payload 到 XDG 目录 |
| **ZCode** | 智谱 / Z.ai（可留） | `.deb` / `.rpm` / AppImage | ARM64 齐全；v4.2.1，Electron 44 / Chromium 152；官方推荐 Debian/Ubuntu 用 `.deb`；AppImage 需 `libfuse2`；登录 Z.ai 或 API Key |
| **DSH（DeepSeek Harness）** | DeepSeek | ❌ 无 Linux 桌面安装包 | 目前只有 `npx @deepseek-ai/dsh web` 本地 Web UI、headless CLI、SDK；Node 24+；developer preview，有 breaking changes。暂不按原生 Linux GUI 进清单；若以后支持 Web Agent 模式再单独接 |

**排除**：小公司/个人/社区 harness（Emdash、CodeAgentSwarm、T3 Code、Orca、Pane、Paneflow、Ultralytics Lite、Mixdog、cc-haha 等）；x64-only/无 Linux 安装包（OpenHands、Paseo、Parallel Code、Jan、Witsy、Windsurf/Devin Desktop、UI-TARS 等）；本地模型/通用聊天类（LM Studio、Jan、AnythingLLM、Cherry Studio、Chatbox 等）。

### 7.7 方案来源与架构来源（2026-12-23 核对）

> **使用原则**：以下只作公开架构/安装信息参考，**不复制第三方源码、不把参考项目代码/二进制 vendoring 进仓、不引入其许可证义务**；需要依赖时只允许正式声明的最小依赖并登记许可证。

**A. 显示宿主与图形栈参考**

| 来源 | 链接 | 参考点 / 本仓取舍 |
|---|---|---|
| Omalauncher 架构文档（master，2026-12-23 核对） | https://raw.githubusercontent.com/SimonSchubert/omalauncher/master/docs/ARCHITECTURE.md | Compose + Proot + App 内 Wayland server；单窗口渲染线程、FramePacer 60fps、damage、三缓冲；`wl_shm`；Turnip KGSL（Adreno 6xx+）/ PanVK-kbase（Mali v10+）+ 修补版 Mesa Zink；`MESA_VK_WSI_DEBUG=sw`；`vulkaninfo`/`eglinfo` 探测失败回退 lavapipe/llvmpipe。**本仓只取单应用全屏路径，不做多窗口/每窗一个 Android Task。** |
| Local Desktop 文档与博客 | https://localdesktop.github.io/ ；https://localdesktop.github.io/docs/user/getting-started/ ；https://localdesktop.github.io/blog/ | Rust NativeActivity + Smithay Wayland compositor、Proot、XWayland、Turnip+Zink、PipeWire→AAudio、Phantom Process Killer 处理、Presentation 外接屏。**本仓不采用外接屏/桌面/Xfce；只参考 Rust compositor、音频与保活边界。** |
| TAWC（Tess 的 Android Wayland compositor）报道 | https://brevfeed.com/cluster/tess-s-android-wayland-compositor-tawc-enables-running-linux ；https://maidanchyk.com.ua/d/320-tawc-linux-na-android-bez-root-cerez-wayland-kompozitor-sophie-winter | Rust/Smithay + tawcroot + libhybris fork + XWayland；Android 10+；无 desktop GL。**参考轻量 compositor 与 XWayland 路径，不复制代码。** |
| Tessera | https://daryandev.me/tessera-linux/ | 每应用独立 X server（Termux:X11 fork），X 窗口映射独立 Android 任务，Turnip+Zink。**参考单应用隔离；不采用每窗一个 Android Task。** |
| Termux:X11 | https://platform.beeknoee.com/github/termux/termux-x11 | Android 8+，APK + 配套包，sharedUid APK 规避后台 CPU 限速；GPL-3.0。**仅读文档参考后台/输入经验，不引源码、不链接其库；许可证不作为本仓依赖。** |
| XWayland 文档 / Xwayland 26.1（2026-12-16） | https://wayland.freedesktop.org/docs/book/Xwayland.html ；https://news.tuxmachines.org/n/2026/12/16/Xwayland_26_1_X11_Compatibility_Layer_for_Wayland_Released_as_a_Standalone_Project.shtml | rootful/rootless XWayland 模式与 X11 兼容层现状。本仓先原生 Wayland，Electron/X11 用 rootful XWayland 兜底。 |
| Droidspaces GPU 文档 | https://www.droidspaces.org/docs/graphics-and-audio.html | llvmpipe / VirGL / Turnip 与 GPU 节点、容器内图形栈参考；用于 GPU 探测与回退顺序。 |
| FluxLinux（F-Droid 页面） | https://linsui.gitlab.io/fdroid-website/en/packages/com.ivarna.fluxlinux/ | 单 APK 内嵌终端 + libXlorie X11、PRoot/Chroot、Turnip/PanVK/VirGL 参考；说明单 APK 内嵌显示可行。 |
| 本仓运行时审计 | `docs/LINUX-RUNTIME-FIDELITY-AUDIT.md` §9.5（2026-12-22 真机） | 后台 FGS / proot 子进程在电池白名单、phantom killer 关闭的设备上存活 20+ 分钟；强停/系统回收/覆盖安装会杀会话且不可恢复；不能承诺永不被杀。 |

**B. Agent 官方安装与版本来源（2026-12-23 核对）**

- OpenCode Desktop：https://opencode.ai/zh/desktop ；https://opencode.ai/changelog/v2.6.0 ；https://opencode.ai/docs/
- Hermes Agent：https://hermes-agent.nousresearch.com/docs/getting-started/installation ；https://releasebot.io/updates/nousresearch/hermes-agent
- ZCode：https://zcode.z.ai/cn/docs/install ；https://zcode.z.ai/en/docs/linux-wsl ；https://zcode.z.ai/cn/docs/agents ；占用参考 https://www.bitdoze.com/zcode-ai-review/
- Claude Desktop Linux：https://code.claude.com/docs/en/desktop-linux ；社区 AppImage 参考 https://patrickjaja.github.io/claude-desktop-bin/
- ChatGPT Desktop Linux preview：https://parallelcode.app/blog/ai-coding-agents-on-linux/ （第三方汇总，落地前以 OpenAI 官方页复核）
- Google Antigravity：https://antigravity.google/download/ ；https://antigravity.google/docs/getting-started/ ；Homebrew cask 跟踪 https://raw.githubusercontent.com/Homebrew/homebrew-cask/master/Casks/a/antigravity.rb
- Kiro：https://kiro.dev/docs/getting-started/installation/ ；Amazon Q 过渡说明 https://aws.amazon.com/blogs/devops/amazon-q-developer-end-of-support-announcement/
- Trae：https://docs.trae.ai/ide/get-started-with-trae-desktop ；https://docs.volcengine.com/docs/trae-cn/system-requirements?lang=zh
- Qoder：https://docs.qoder.com/qoder/install-linux ；https://qoder.com/en/download
- VS Code + Copilot：https://code.visualstudio.com/updates/v1_150 ；https://code.visualstudio.com/updates/v1_146
- DSH（暂不进原生 GUI 清单）：https://dshai.org/ ；https://zicode.com/blog/dsh-practical-guide/ ；https://www.eesel.ai/blog/deepseek-harness

### 7.8 优化方向

1. **单应用 compositor 极简化**：只实现单输出、单应用、全屏；不写窗口管理器、任务栈、标题栏、多输出调度；应用子窗口直接合成到同一 Surface。
2. **协议最小集**：只实现单应用所需 Wayland 接口（`wl_registry` / `wl_compositor` / `wl_surface` / `wl_shm` / `wl_seat` / `wl_pointer` / `wl_keyboard` / `wl_touch` / `xdg_wm_base` / `wl_data_device` / text-input 等）；优先第一方最小实现，不引整套 compositor 框架。
3. **缓冲路径**：首版 `wl_shm` 保证兼容；后续再评估 damage、局部更新、三缓冲、EGLImage/硬件缓冲零拷贝；避免为优化把首版复杂度拉爆。
4. **GPU 探测与回退**：Turnip/PanVK + Zink 优先，`MESA_VK_WSI_DEBUG=sw` 强制 `wl_shm`；按 `vulkaninfo`/`eglinfo` 探测回退 VirGL/lavapipe/llvmpipe；不在启动失败时反复重试必然失败的路径。
5. **XWayland 惰性启动**：只有检测到应用需要 X11 时才启动 rootful XWayland，避免纯 Wayland 应用多起一套 X 服务；rootless/XWM 后置。
6. **安装器单一事务**：下载/校验/staging/验证/原子切换/删原包一条状态机；`.deb` 优先 `dpkg-deb -x`，AppImage 解包后删原包；不跑 `.deb` maintainer scripts，不在 UI 暴露 shell 命令。
7. **Agent 页签轻量化**：只列已安装；目录页独立；显示大小和门槛；不预装多个；不保留历史版本；一个 Agent 卸载干净。
8. **保活与省电**：前台服务 + 通知 + 进程组；按需 WakeLock，不常驻；后台只保持当前会话，不做后台多 Agent 并行；退出即停服务。
9. **JNI 低往返**：Surface 帧、输入事件、合成状态只走二进制数组/DirectByteBuffer 或最小 op；低频安装/进度才用 JSON；不在每帧 JNI 里创建大量对象。
10. **可观测**：安装、启动、合成、GPU 回退、进程组回收写结构化日志（脱敏、不记录 API Key）；真机 gfxinfo / 帧率 / 内存 / 退出耗时留验收读数。

### 7.9 Rust 边界、`unsafe` 与依赖 / 许可证红线

**边界**

- 新增 GUI 逻辑放 Rust；Kotlin 只做 Compose UI、Activity/Service/通知、Surface 生命周期、输入事件原样转发、权限和薄 JNI；不写 Kotlin 备用合成/安装逻辑。
- **建议新增 `rust/gui` crate**（纯 rlib，静态编入 `libzd_jni.so`，不新增 jniLibs 产物；落地时同步 `AGENTS.md` §1 crate 列表、`rust/zdjni/Cargo.toml`、`rust/build-android.sh` 与 `PROVENANCE.md`）。纯协议/状态/队列模块 `#![forbid(unsafe_code)]`；Android Surface/EGL 与 syscall 封装放专用 `sys` 模块。
- JNI 出口统一走 `rust/zdjni`：新增导出登记 `tools/jni-bridge.tsv`，跑 `tools/jni_bridge_manifest.py --check` / `tools/check_jni_signatures.py`；不引 UniFFI 等第三方绑定层。
- 业务层禁止直接 `unsafe`；`unsafe` 只允许在 `tools/check-unsafe.py` 的 `ALLOWED_PREFIXES` 登记薄封装模块内，每处必须有 `// SAFETY:` 说明不变式；新增模块同步 `docs/UNSAFE-AUDIT.md` 与 `tools/unsafe-baseline.tsv`；不引 `cargo geiger` 等第三方门禁工具。
- 所有从 Android/guest 来的路径、长度、尺寸、字符串按不可信输入处理：`checked_*`、上限预算、`O_NOFOLLOW`、拒绝 `..`/NUL/越界软链；失败 fail-closed。

**依赖与许可证**

- **目标零新增第三方依赖**；Wayland 协议若确需依赖，只允许单个最小协议绑定 crate（MIT/Apache-2.0 等），必须在 `Cargo.toml` / `Cargo.lock`、`THIRD-PARTY-LICENSES.md`、`PROVENANCE.md` 登记并说明理由；不引 Smithay/winit/egui/完整 Wayland 工具链。
- **不引入第三方源码/预编译二进制**：Omalauncher、Local Desktop、TAWC、Tessera、Termux:X11、FluxLinux 等只读文档与架构，不复制代码、不 vendoring、不链接 GPL/AGPL 项目。
- **不新增第三方代码与许可证义务**：第一方代码继续按根 `LICENSE` 专有；依赖除外（AndroidX/Compose/Kotlin、现有 Rust crates 等按原登记）；APK 内不塞入第三方 Agent 源码或二进制；运行时由用户安装的 Claude/ChatGPT/Hermes/ZCode 等属于用户安装的第三方应用，不随 APK 分发、不入仓。
- 动 Rust / Cargo.toml / Cargo.lock / JNI 后按 `AGENTS.md`：用 NDK `27.2.12479018` 重编 `libzd_jni.so`（及如动 proot 则重编 `libzd_proot.so`），同步 `PROVENANCE.md` §4 / `ProotBinaries.PINNED`，保持 16KB 页对齐；禁止只改 Rust 不更新 `.so`。

### 7.10 注意事项与验收门禁

- **Android 后台不是绝对**：`docs/LINUX-RUNTIME-FIDELITY-AUDIT.md` §9.5 已实测 FGS 在电池白名单 + phantom killer 关闭的设备上可存活 20+ 分钟；默认开启 phantom process killer 的机型、Doze、强停、覆盖安装、系统回收仍会杀会话；不承诺永不被杀，强停/回收后不假装恢复。
- **系统门槛过滤**：Claude Desktop 需 Debian 12+ 且 Cowork 需 KVM（proot 内隐藏/禁用）；ChatGPT Desktop、Kiro 需 Debian 13 / Ubuntu 24.04+；Hermes 需 Debian 13 / glibc 2.39；Antigravity 需 glibc 2.28+；Trae 需 Ubuntu 20.04+/Debian 10+；目录页必须按实际 rootfs 版本过滤，不能列出起不来的项。
- **AppImage**：proot 无 `/dev/fuse`，一律解包；解包后删原包；Hermes 首次启动写 `$XDG_DATA_HOME/hermes/bundles`，需确保目录可写；ZCode/Electron 应用可能需 `--no-sandbox` / 软件渲染兜底，按实测配置。
- **`.deb`**：`dpkg-deb -x` 解包到私有目录，不执行 maintainer scripts；需要 postinst 才能用的应用必须由 Catalog 提供第一方受控的 postInstall 步骤，不执行包内任意脚本。
- **单会话**：第二个 GUI 启动请求必须拒绝；关闭时 kill 整个进程组（含子进程）；清理 Wayland socket、EGL 资源、通知、服务；避免残留端口/socket/进程。
- **窗口与输入**：应用自己弹的子窗口/对话框仍合到同一 Surface；不创建第二个 Android Task；旋转/尺寸变化要通知 guest；IME/剪贴板需真机验证。
- **存储**：单 Agent 0.5–2GB 常见；AppImage 解包后可能翻倍；只留一份；卸载清安装目录 + XDG 数据/缓存，不动用户项目目录；低存储提示一次只留一个。
- **安全**：Catalog 与包校验（HTTPS + SHA-256/Ed25519）不可省；不执行未知脚本；不把 `sudo`/root 暴露给 UI；proot 不是安全沙箱（README 既有口径不变）。
- **测试/门禁**：Rust `cargo test --quiet --locked`；Kotlin `:app:testDebugUnitTest :terminal-core:testDebugUnitTest`；`python3 tools/check_jni_signatures.py`；`python3 tools/check-purity-and-deps.py`；`python3 tools/check-unsafe.py`；`python3 tools/jni_bridge_manifest.py --check`；CI 的 `build` + `proot-integration-arm64`；真机矩阵覆盖 Turnip / llvmpipe、旋转、前后台、关闭回收、安装失败重试、卸载清理。
- **发布边界**：不擅自改 `versionCode` / `versionName`、不打 tag、不发 Release；按用户约定验收提交推送 `main`，发版等明确指令。

### 7.11 待实现清单（建议顺序）

1. **可行性探针（真机）**：SurfaceView + EGL 最小渲染；Wayland socket 最小 echo；`vulkaninfo`/`eglinfo` 在 Adreno / Mali 真机读数；proot 内启动一个最小 Wayland 客户端 / XWayland 应用。
2. **`rust/gui` 最小 compositor**：单输出、`wl_shm`、`wl_surface`、`wl_seat`、`xdg_wm_base`；先跑通一个全屏 Wayland 客户端；再接 XWayland rootful。
3. **`GuiSessionService` + `GuiActivity`**：单 SurfaceView、前台服务、启动/关闭/进程组回收、旋转与前后台；先用手动启动验证，不接 Agent 页签。
4. **安装器**：目录 manifest 解析/验签、下载/SHA-256/staging/入口校验/原子切换/成功后删原包/失败保留；`.deb` 与 AppImage 两条路径。
5. **Agent 页签改造**：复用启动/卸载；只列已安装；新增“＋ 添加 Agent”目录页与详情/进度/失败重试；按 Debian/glibc/KVM 门槛过滤。
6. **首批 Agent 接入**：OpenCode、Hermes、ZCode 先跑通；再验证 Claude Desktop、ChatGPT、Antigravity、Kiro、Trae、Qoder 的 ARM64 包；记录每个包的真实大小、启动参数、GPU 回退和关闭行为。
7. **ACP 入口下线**：隐藏/移除 `AcpSessionActivity` 入口；`acpsession` 代码是否删除另开清理项。
8. **验收与文档**：真机矩阵报告写回本节；同步 README / PROVENANCE / AGENTS（若新增 `rust/gui` crate）/ CI 门禁；未改版本号、不发版。
### 6.29 v0.2.5 稳定性与安全修复发版记录（2026-12-23）

- **版本 / 提交**：`0.2.5` / `versionCode 26`，提交 `54c656e`（`release: v0.2.5`），tag `v0.2.5`；GitHub Release 已发布。
- **内容**：快捷键条 DECCKM/粘滞修饰；高危确认读终端屏幕真实命令行；SAF 本地环境包信任门 + SHA-256；危险命令对话框主题 + 按钮收口；终端顶栏 18sp 统一；OAuth JSON AST、本地 DoT TLS 测试与链接误报校准；README 增加 Obtainium/ObtainX 与自建 F-Droid 源说明，许可改为第一方纯保留所有权利 + 官方安装包个人非商业使用许可。
- **校验**：APK 11,700,309 B / SHA-256 `c29a3324c51f8d85b9df0e6c32555b5cfc1af83b58b0aee96023fafc6e3ea735`；签名证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`；`libzd_jni.so` 13,967,456 B / `5dc2946a…b07f010b`，`libzd_proot.so` 702,216 B / `e71da66e…8ed1`。
- **测试 / CI**：本地 `:app:testDebugUnitTest` 20 套件 / 154 例 / 0 失败（1 跳过）、`:terminal-core:testDebugUnitTest` 53 套件 / 412 例 / 0 失败（78 跳过，Windows native TestAssume）；CI run `51357273912`（`54c656e`）`build` + `proot-integration-arm64` 均 success。
- **真机**：PGT-AN10 覆盖安装成功，确认 `versionCode 26` / `versionName 0.2.5`。
### 6.30 许可阅读页版式对齐微澜（2026-12-24，未发版）

- **范围**：`TermSettingsScreen.kt` 的 `LicenseScreen` 与微澜许可页同版式：外层整页滚动 + 顶栏标题/副标题 + 分段 tabs（6 项按 3×2 等宽排布）+ 单份正文卡片（12sp / 19sp、14dp 内边距、可长按选择复制）；不再把 6 份许可拼成一页长文。默认仍展示第一方 `licenses/LICENSE.txt`，其余 5 项各占一页；分段 tabs 抽为 `ZdUi.kt` 的 `ZdSegmentedTabs`（沿用微澜 14dp 外圆角 / 11dp 内圆角 / 1dp 描边 / 选中项 surface 底与 primary 文字，全部取自 Material 主题色，6 套皮肤自动跟随）。
- **数据**：`TermSettingsActions` 新增 `licenseAssets()` 与 `licenseDocument(ctx, asset)` 单份读取；`LICENSE_ASSETS` 顺序不变，既有 `licenseText` 保留、阅读页不再调用。
- **验证**：新增门禁 `随包许可证阅读页必须分页展示单份正文`（禁止回退拼接 `licenseText`）；本地 `:app:testDebugUnitTest :app:assembleRelease` BUILD SUCCESSFUL（单测通过、release 包生成）；PGT-AN10 覆盖安装真机验收：许可页默认展示第一方许可，6 项 3×2 分段 tabs 与单份正文卡片版式正常，点「第三方声明」正文切换为第三方组件清单，返回箭头可回设置页。

### 6.31 权限申请集中显化 + 终端常驻通知（2026-12-24，已完成，未发版）

- **用户口径**：把各种权限的申请显化，排在工作台「任务」页电池优化白名单前面；权限**不默认授予**，新用户下载安装 App 后首次进入就要逐项显化并引导申请；作为终端 App，通知栏尽量仿 Termux 的常驻会话入口。
- **实现（`WorkbenchScreen.kt`）**：任务页首张卡改为「权限申请」，按 通知权限 → 所有文件访问 → 电池优化白名单 三项逐项展示真实状态（已允许/未允许或已加入/未加入）、影响说明和操作按钮。
  - 通知权限：用 `ContextCompat.checkSelfPermission(POST_NOTIFICATIONS)` 初始化，未授予时 `ActivityResultContracts.RequestPermission()` 走系统运行时申请；拒绝后转 `Settings.ACTION_APP_NOTIFICATION_SETTINGS`，授权回来自动刷新。
  - 所有文件访问：`EnvironmentScope.hasAllFilesAccess(context)`；未授权时跳 `ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION`（失败回退全量管理页）。
  - 电池优化白名单：`isIgnoringBatteryOptimizations`；未加入时跳 `ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`，已加入时跳设置页。三项均随 `ON_RESUME` 重读真实状态，不写死默认已授权。
- **终端常驻通知（`SessionService.kt`）**：前台会话通知继续保持 ongoing、点击回终端（`open_terminal` 额外参数）、动作「停止会话 / 暂停保活（或保持运行）」；补充 `FOREGROUND_SERVICE_IMMEDIATE`、`ONLY_ALERT_ONCE`、`CATEGORY_SERVICE`，避免 30 秒巡检刷新重复提醒；新增 `ACTION_REFRESH_NOTIFICATION` / `SessionService.refresh(context)`，在用户刚授予通知权限且服务已运行时立即补贴通知，不因刷新拉起新服务。`InstallNotifier` 权限注释同步改为 targetSdk 36 口径。
- **测试**：新增 `PermissionsVisibilityGateTest`（权限顺序、未授权初始化、三项入口、停止会话动作、刷新补贴）；本地 `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` BUILD SUCCESSFUL。
- **构建与真机**：`:app:assembleRelease` 成功，APK 11,752,997 B / SHA-256 `3c818fa553a880e3f984607770dc357a4471fd7826a6435033e1328783d5ac52`；PGT-AN10（Android 17 / API 37）覆盖安装。真机核对：覆盖安装后 `POST_NOTIFICATIONS: granted=false`，任务页显示「通知权限 未允许」+「允许通知」；点击后弹出系统权限框，允许后权限变 `granted=true`，卡片变「已允许」+「通知设置」。进入终端后 `dumpsys notification` 出现 id=42 常驻通知：`flags=ONGOING_EVENT|ONLY_ALERT_ONCE|NO_CLEAR|FOREGROUND_SERVICE`、标题「证道 · 会话运行中」、动作「停止会话」「暂停保活」；通知栏截图确认展示正常。所有文件访问/电池优化在本机此前已授权，仅验证已授权态与入口；未清数据复测未授权路径（代码路径与门禁覆盖）。未改版本号、未发版。

### 6.32 外部链接安全收口：终端 OSC 8 / ACP 链接（2026-12-24，未发版）

- **P1 修复**：`ComposeTerminalActivity.openLink()` 不再直接 `ACTION_VIEW` 终端 OSC 8 URI，先经 `TerminalLinkPolicy.classify(uri, trustedLinkHosts)` 分类；`CONFIRM` 与 `OPEN_SYSTEM` 弹 `ExternalLinkConfirmDialog` 展示完整 URL，确认后才打开；http/https 打开成功后才把 host 记入会话信任簿（上限 64，LRU 淘汰），`REJECT` 只提示拦截。
- **P2 修复**：`AcpSessionActivity.openUrl()`、登录链接与 `ResourceLink` 非 `file://` 分支统一走 `TerminalLinkPolicy` + `ExternalLinkOpener`；去掉 `startsWith("http")` 宽松判断和裸 `ACTION_VIEW`。`ExternalLinkOpener` 为本项目自研，不引第三方浏览器库；只使用系统 `ACTION_VIEW`/`ACTION_DIAL`，web 链接加 `CATEGORY_BROWSABLE` 并对 `Uri.host` 与策略 host 再做一致性校验，歧义即拒绝。
- **解析加固**：scheme/host/classify 的纯规则只在 Rust `rust/core/src/ops.rs` 维护一份；Kotlin `TerminalLinkPolicy` 只是 JNI 薄封装（`link.classify/link.host/link.scheme`，原生不可用或未知值 fail-closed），不再保留第二套 Kotlin 解析。解析拒绝控制字符、空白、反斜杠、双向控制/零宽字符、非 ASCII host、空标签/前后点/连续点、非法端口与未加括号 IPv6；`intent/file/content/android-app` 与未知 scheme 一律拒绝。`mailto/tel/sms/geo` 也必须确认后交系统应用（`tel` 走 `ACTION_DIAL`）。
- **测试**：新增 `ExternalLinkWiringGateTest` 锁定终端/ACP 必须经过策略与确认弹窗、禁止裸 `ACTION_VIEW` 回归，并锁定 `TerminalLinkPolicy` 只调用 Rust 三个 op、Kotlin 不再手写 host/scheme 解析；Rust `ops.rs` 新增严格解析/危险输入/信任簿单测，Android 真机运行 `zhengdao_core` 链接相关 12 项单测通过。本地 `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` BUILD SUCCESSFUL。Windows NDK 重建 `libzd_jni.so` 为 13,970,960 B / `58cfff06bb1e7386811f2accc71f72074a74151346df939d35d0d326cbe77aed`（4 个 PT_LOAD 均 0x4000 对齐）。
- **真机**：release 签名包覆盖安装 `AD3J023824001723`；终端内打印 OSC 8 `https://example.com` 链接，点击弹出「要打开这个链接吗」并展示完整 URL；点「打开」跳转 Chrome；返回终端再次点击同一链接直接打开 Chrome（信任簿生效）。ACP 登录/资源链接路径由统一策略与门禁测试覆盖，未在真机触发 Agent 登录流程。未改版本号、未发版。

### 6.33 工作台职责重整 + 许可证/外链卡/六套预设界面统一（2026-12-24，未发版）

- **工作台信息架构（`WorkbenchScreen.kt`）**：由旧 4 页签「任务 / 环境 / 文件/服务 / 文档」改为五个 2 字职责页签 **权限 / 会话 / 环境 / 文件 / 文档**，顶栏用 `ZdTopBar` 副标题说明当前页职责，页签与许可证页共用 `ZdSegmentedTabs(perRow = 5)`。
  - 权限：只承载权限申请（通知权限 → 所有文件访问 → 电池优化白名单）；会话：前台保活服务/终端会话状态与保活开关，不伪造任务队列，提示进程列表已收口到终端「管家」；环境：环境体检 + 配置快照导入导出 + 本机监听端口（127.0.0.1）；文件：只保留 SD 卡文件管理；文档：只承载 txt/md 文档。
  - 删除未挂载的旧 `AgentToolsTab` 死代码，Agent 安装卡继续由终端「管家」的 Agent 页承载；`AgentCardWiringGateTest` 同步为管家入口门禁。
  - 工作台内所有裸 `Button` / `OutlinedButton` 收口为 `ZdCompactButton`；五页根列水平内边距统一 14dp；`DocTab` 空状态卡片改用 `ZdCard`，移除与上方工具栏重复的「新建文档 / 浏览文件」按钮，过期文案「文件/服务」改为「文件」页。
- **随包许可证（`TermSettingsScreen.kt`）**：继续 `ZdSegmentedTabs(perRow = 3)` + 单份正文卡片；tabs 到正文间距 8dp，正文卡片改回 `ZdCard` 默认内边距，页面 gutter 与工作台同为 14dp。
- **终端外链确认卡（`ExternalLinkOpener.kt`）**：`ExternalLinkConfirmDialog` 改用 `SkinStore.effective(...).shell` 的对话框底色/正文/代码块/取消色/描边令牌，确认与取消按钮改用 `ZdCompactButton`，移除裸 `Button` / `TextButton`；六套预设通过既有 `ShellTokens` 对话框令牌自动跟随。
- **文案**：设置「关于」摘要、README 工作台章节同步为五页签职责；3D 保持冻结，不新增/恢复任何入口。
- **测试**：新增 `WorkbenchUiConsistencyGateTest`（五页签与职责、复用组件、无裸按钮、旧 `AgentToolsTab`/旧文案清除、外链卡主题令牌、六套预设令牌完整）；本地 `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` BUILD SUCCESSFUL（app 23 套件 / 164 例 / 0 失败 / 1 跳过；terminal-core 53 套件 / 416 例 / 0 失败 / 94 跳过）；`:app:assembleRelease` 成功。
- **真机**：PGT-AN10（Android 17 / API 37）覆盖安装最终签名包（11,751,853 B / SHA-256 `0a69fc7988be4751c3f28450de1d871d81cd063ff6ffa22c8144becd1422da86`）；核对五个工作台页签与副标题、文件页按钮、文档页空状态、随包许可证 3×2 tabs 与正文卡片、复古绿深色预设下工作台令牌跟随，随后恢复原「跟随系统」皮肤。未改版本号、未发版。

### 6.34 CI 安全门禁固化（2026-12-24，未发版）

- **新增 `tools/check-security-gates.py`**：把高风险自研边界固化成静态门禁，代替反复人肉审计。覆盖四类：
  1. `AndroidManifest.xml`：强制 `allowBackup=false`、禁止 `debuggable=true`、仅 `.MainActivity`（MAIN/LAUNCHER）可导出、所有组件显式声明 `android:exported`、只允许不导出的 `androidx.core.content.FileProvider` 且 authority 跟随 `${applicationId}`。
  2. 原生产物与来源：`jniLibs` 只允许 `native-core/.../libzd_jni.so` 与 `terminal-core/.../libzd_proot.so` 两个第一方 aarch64 `.so`；`PROVENANCE.md §4` 的字节数与 SHA-256 必须与磁盘一致；`ProotBinaries.PINNED` 必须同步 `libzd_proot.so`；`libzd_jni.so` 内嵌 `zd-jni-source:<sha256>` 必须匹配当前 Rust 源码（与 `rust/zdjni/build.rs`、CI 同口径，按 LF 归一化）。
  3. Kotlin 宿主边界：生产 Kotlin 禁止 `Runtime.exec` / `ProcessBuilder` / 动态 DEX 加载 / `System.load(` / WebView 相关导入与危险配置；显式 `Intent.ACTION_VIEW` 只允许 `ExternalLinkOpener.kt`（链接策略网关）与 `WorkbenchScreen.kt`（受控 127.0.0.1 端口与 FileProvider 选择器），其余新增入口必须在审查后同步白名单。
  4. 密钥与 CI 自身：扫描源码中的真实 PEM 私钥块（头 + base64 正文）与 GitHub token；禁止 `app/build.gradle.kts` 的 `storePassword`/`keyPassword` 写字符串字面量；要求 `.github/workflows/ci.yml` 顶层 `permissions: contents: read`、禁用 `pull_request_target`、且实际调用本门禁。
- **CI 收口（`.github/workflows/ci.yml`）**：顶层新增 `permissions: contents: read`，在 JNI 描述符门禁后新增「安全边界门禁」步骤；同步更新 `AGENTS.md`、`README.md` 门禁列表与 `PROVENANCE.md` 说明。
- **验证**：在干净 HEAD 工作树中 `python tools/check-security-gates.py` 四类检查全通过（本地主工作树当时存在并发任务未提交的 `rust/core/src/docbridge.rs` 改动，故该工作树直接跑会按设计报 JNI 源码指纹待重编；仅提交本任务文件）。未改 Rust / `.so` / 版本号，未发版。

### 6.35 OSC 133 语义提示 + 命令完成通知 + 命令时间线（2026-12-24，未发版）

- **Rust VT（`rust/vt/src/emulator.rs`）**：`Output` trait 新增默认空 `semantic_mark(mark, exit_code)`，公开 `SemanticMark { PromptStart, PromptEnd, CommandStart, CommandEnd }`；`handle_osc` 新增 `"133"` 分支解析 `A/B/C/D`，`D` 读取紧随其后的退出码（缺失/非法为 `None`），未知子标记忽略，不写屏幕、不产生 PTY 应答。`rust/vt/src/tests.rs` 新增 2 项回归（标记与退出码、跨 chunk 不泄漏到屏幕）；`rust/vt` 96 passed。
- **JNI 与会话链**：`rust/zdjni/src/term_api.rs` 新增 `CallbackEvent::SemanticMark { mark, exit_code }`（`mark` 为 ASCII，无退出码传 `-1`），经 FIFO 回调 Kotlin `onSemanticMark(II)V`；`TerminalOutput` / `TerminalSessionClient` / `TerminalSession` 默认空实现后逐层转发。`TerminalSession` 在 B 标记从当前行 `cursorCol` 前缀捕获 `semanticPrompt`，C 标记提取 `semanticCommand`；`TerminalViewState.currentCommandLine()` 优先使用 `semanticPrompt`，缺失时回退 `linePrompt`/`inputLine`，无 shell 集成不回归。
- **来宾 bash 注入**：`rust/core/src/ops.rs` 新增 `PROOT_OSC133_SCRIPT` 与 `"osc133"` 启动脚本分支；`runtime_launch.rs` 在可写 profile 分区时写入 `/etc/profile.d/zz-osc133.sh`（与 `zz-colors.sh` 同样按内容精确写），`prepare_launch_writes_profile_cache_and_plan` 增加对应断言。脚本幂等、仅交互 bash 生效；`PROMPT_COMMAND` 前置 `precmd`（输出 `D;<exit>` + `A` 并透传原退出码）、后置 `postcmd`（bash 4.4+ 给 `PS0` 前置 `C`，给 `PS1` 追加 `B`），保留已有字符串/数组 `PROMPT_COMMAND` 与主题 `PS1`。
- **命令追踪 / 时间线 / 通知**：新增 `SemanticCommandTracker`（纯 Kotlin、注入时钟、按 pane 维护 `promptActive` 与 `running`，忽略首个仅 D、无 C 的 D、空白命令与运行中伪造标记，`-1` 归 `null`）、`TerminalCommandTimeline`（上限 100、最新在前、带锁、`pane` 异常退出标已结束）、`AppVisibility`（前台 Activity 计数）、`TerminalCommandNotifier`（复用 `AppNotifications.AGENT` 渠道；仅后台且退出码非 0 或运行 ≥ 3 秒提醒；正文只写主屏/分屏、用时、退出码，不写命令文本；点击显式打开 `ComposeTerminalActivity`；`NOTIF_ID=20261224`、`REQ_COMMAND_DONE=4107` 已登记）。`SessionManager` 按 pane 驱动 tracker/timeline，销毁/主会话结束/副 pane 退出同步清理；`ComposeTerminalActivity.onResume` 撤销通知。
- **管家面板 UI（`TerminalManagerPanel.kt`）**：页签由 4 个改为 5 个 `进程 / 命令 / 软件 / Agent / 模型`；新增「命令」页签订阅时间线，显示 pane、开始时间、状态（运行中/退出码/已结束）、命令（最多 3 行）、耗时，点击复制命令，支持清空与空状态说明；全部使用现有 `Panel*` 令牌与 `ZdCompactButton`。
- **测试与验证**：新增 `SemanticCommandTrackerTest`（10 例，覆盖 tracker/timeline/通知门槛与耗时格式/`AppVisibility`）；本地 `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` BUILD SUCCESSFUL；云主机 `rust/core` 324 passed / 0 failed / 3 ignored + 5 integration passed；`check-security-gates.py`、`check_jni_signatures.py`、`jni_bridge_manifest.py --check`、`check-purity-and-deps.py`、`check-unsafe.py` 全通过；Windows NDK r27.2.12479018 重建 `libzd_jni.so` 13,979,456 B / `1bed9df7f6195697eb044c4a0c8e4e02a164bd43516fde76d525ace731fa107e`（4 个 PT_LOAD 均 0x4000 对齐）。未改版本号、未发版；真机未实跑。
- **安全边界**：OSC 133 可由任意来宾程序伪造，只用于提示符/时间线/通知，不参与危险命令判定；通知正文刻意不包含命令文本。

### 6.36 proot 性能改造 P0+P1+P2（2026-12-26，未发版）

- **P0 seccomp-BPF 过滤（`rust/proot/src/seccomp.rs`、`loader.rs`、`tracer.rs`）**：loader 跳到 guest 前先 `PR_SET_NO_NEW_PRIVS` 并安装 BPF：只对需路径翻译/模拟的 syscall 返回 `SECCOMP_RET_TRACE`，其余 `SECCOMP_RET_ALLOW` 原生执行；`openat` 返回 `SECCOMP_RET_USER_NOTIF`。loader 通过 `ZD_PROOT_NOTIFY_FD` socketpair + `SCM_RIGHTS` 把 listener 交给 tracer；tracer 打开 `PTRACE_O_TRACESECCOMP`，在 `PTRACE_EVENT_SECCOMP` 做入口处理，只有需要退出修复或 execve 时才 `PTRACE_SYSCALL` 等退出，纯入口翻译直接 `PTRACE_CONT`。后续 exec 的 loader 由 envp 注入 `ZD_PROOT_SECCOMP_ACTIVE=1` 避免叠第二层过滤器；`ZD_PROOT_NOTIFY_FD`/`ZD_PROOT_SECCOMP_ACTIVE` 在 `copy_environ()` 被过滤，不进入 guest。不支持 `NEW_LISTENER` 降级为 `openat` 也走 TRACE；seccomp 不可用或 `ZD_PROOT_NO_SECCOMP=1` 回退全 ptrace。
- **P2 openat 多线程 supervisor**：tracer 起 receiver + 2 个 worker 线程；worker 用 `process_vm_readv` 读 guest 路径（不调 ptrace），按 tracee 的 `/proc/<tid>/cwd` 或 `/proc/<tid>/fd/<dirfd>` 反查 guest 基目录、`Rootfs::resolve_bytes` 翻译、对 `/proc/self`、`/proc/thread-self`、`/dev/fd/*`、`/dev/stdin|stdout|stderr` 改写为 tracee 自身 proc 路径、在宿主 `openat` 后 `SECCOMP_IOCTL_NOTIF_ADDFD` 注入 fd；`O_CREAT|O_TMPFILE` 按 tracee `/proc/<tid>/status` 的 `Umask` 预掩码（tracer 自身 umask 置 0）。loader 阶段由共享 `loader_tids` 集合判定并回 `CONTINUE` 放行其宿主路径 ELF 打开，guest 路径翻译失败绝不 `CONTINUE`。
- **P1 热路径**：`cwd_shared` 改 `Arc<SharedCwd>`（原子 generation 快路径，仅 chdir 后加锁克隆）；事件循环 `take_task` 取出/回塞免去每个 syscall 的 `TaskState` 克隆；`on_syscall_exit` 对 `Action::None`（非 pending loader）直接返回，省去每次退出的 `GETREGSET`；`translate_path` 对绝对路径/`AT_FDCWD` 去掉 base guest 的 `Vec` 分配；`trace!` 仅 debug 构建展开。同时把 `-w` 指定的初始 guest cwd 在 fork 子进程里真实 `chdir` 到 rootfs/bind 对应的宿主目录，使 openat supervisor 读 `/proc/<tid>/cwd` 反查 guest 相对路径在初始态也成立（CI aarch64 集成测试 `-w /work cat ./rel.txt` 暴露后修复）。
- **边界与排除**：用户明确永久排除的 P3（proroot/LD_PRELOAD 二进制 patch、glibc-runner、chroot/VM）未做；`openat2` 等仍走 TRACE；setgid/default ACL 等 open 附加语义未单独实测。
- **测试与验证**：Windows 宿主 `rust/proot` `cargo test --quiet --locked` 24 passed（x86 跨平台子集）；aarch64-linux-android `cargo check` 通过；Windows NDK r27.2.12479018 重建 `libzd_proot.so` 769,848 B / `df2775f14756f2b0f2e19ce6d83ed125c80978744500db16df7b2b9a488743f2`（4 个 PT_LOAD 均 0x4000 对齐），`ProotBinaries.PINNED` 与 `PROVENANCE.md` 已同步。真机 `AD3J023824001723` 提取 Debian 13.7 rootfs 实测：`/proc/self/status` 为 `Seccomp: 2` / `Seccomp_filters: 1`；`-w /work cat ./rel.txt`、`cd /work/sub && cat ../rel.txt && cat deep.txt` 等相对 cwd 路径通过；aarch64 目标 `cargo test --lib --no-run` 编出的 35 项单测在真机全通过；bash 管道/后台/重定向/软链/绑定挂载/伪 root/动态 ELF/shebang/`/proc/self/exe` 再 exec（过滤器仍为 1 层）、Python 8 线程并发读写、`dir_fd` 相对 openat、长路径、`O_NOFOLLOW`/`O_CREAT|O_EXCL`/非法 dirfd、umask=022 新建文件 0644、`O_CLOEXEC`、`/proc/self` 与 `/proc/thread-self` 重写均通过；300 次 `cat /etc/debian_version` 子进程循环 wall time 19.5s（`ZD_PROOT_NO_SECCOMP=1` 全 ptrace 对照 37.3s，单机 adb 测量，非基准）。未改 `libzd_jni.so`、`versionCode`/`versionName`，未发版。

### 6.37 v0.2.6 发版撤回记录（2026-12-26）

- **撤回**：用户 2026-12-26 18:46 说「撤回，那个优化有问题」；v0.2.6 发版撤回。
- **渠道**：GitHub Release `v0.2.6` 已删（`gh release view v0.2.6` → not found，Latest 回到 `v0.2.5`），tag `v0.2.6` 本地/远程均已删；`fdroid-repo` 分支以 revert `bda3e98` 回到发版前（`71b47b86` 的父树），index-v1.json 实测只剩 versionCode 26 / 0.2.5，`com.example.zhengdao.term_27.apk` 404。
- **主分支**：revert 提交 `a390c08` 撤回 `667b5f2`（release: v0.2.6）与 `798b3c4`（docs(ledger)），四文件回到发版前（与 `c757521` 树相等）；`versionCode` 26 / `versionName` 0.2.5。原 6.37 发版读数作废，不再当有效读数。
- **未动**：`main` 上 proot 的 seccomp-BPF / 多线程 openat 优化代码（`6ab6cbf`、`5f53187`、`c757521`）仍在，待用户说明问题后再定修或回滚（后由 6.38 定位为 openat `O_PATH` 经 ADDFD 注入回 EBADF 并修复）。
- **勘误**：6.36 的 `libzd_proot.so` 字节数笔误 767,440 → 769,848（哈希 `df2775f1…` 与 `PROVENANCE.md` 一致）保留更正。

### 6.38 proot openat O_PATH 回归修复（2026-12-26，未发版）

- **现象**：真机终端启动 Hermes 时网关报 `/root/.hermes/state.db` 打开失败：`OSError: [Errno 9] Bad file descriptor`，TUI 随即退出。
- **根因**：Hermes 的 `_chmod_pinned_inode()` 用 `os.open(path, O_PATH | O_NOFOLLOW | O_CLOEXEC)` 固定 inode；`openat` 命中 seccomp `USER_NOTIF` 后，`SECCOMP_IOCTL_NOTIF_ADDFD` 的内核 `fget` 拒绝 `O_PATH` 文件描述符并返回 EBADF，supervisor 把该错误回给 guest。直接复现命令 `os.open("/root/.hermes/state.db", O_PATH|O_NOFOLLOW|O_CLOEXEC)` 在修复前同样报 EBADF。
- **修复**：`rust/proot/src/seccomp.rs` 的 `openat` BPF 规则读取 `args[2]`（flags 低 32 位），命中 `O_PATH`（010000000）时返回 `SECCOMP_RET_TRACE`，经 tracer 原有 ptrace 路径翻译执行；普通 `openat` 继续走 `SECCOMP_RET_USER_NOTIF` 双 supervisor 快路径。零新增依赖。
- **产物与验证**：Windows 宿主 `rust/proot` `cargo test --quiet --locked` 24 passed（21+3）；Windows NDK r27.2.12479018 重建 `libzd_proot.so` 为 770,296 B / `96f155847e2ac813d94068cc93f86e3d458af123d4c3f12e7869d4882e7c2f47`（4 个 PT_LOAD 均 0x4000 对齐），`ProotBinaries.PINNED`、`PROVENANCE.md` §4 与第 53 条已同步。真机 `AD3J023824001723` 覆盖安装 release APK 后：`os.open(state.db, O_PATH|O_NOFOLLOW|O_CLOEXEC)` 返回 fd 3、`fstat` 模式 `0o100600`；`hermes` 正常启动并拉起网关与 world-book MCP，Ctrl+C 优雅退出（「下次来喝茶」），不再出现 EBADF。未改 `libzd_jni.so`、`versionCode`/`versionName`，未发版。

### 6.39 proot seccomp 过滤快路径与 supervisor 健壮化（2026-12-26，未发版）

- **BPF 过滤链**：`rust/proot/src/seccomp.rs` 把最热的 `openat` 规则移到 arch 校验后的最前位置；其余需翻译/模拟 syscall（含伪 root 专属项）先排序去重，再生成平衡比较树（`jge` + 前向跳转），普通 `ALLOW` syscall 从逐项线性扫描降为 O(log N) 次比较。
- **ADDFD 合并回复**：普通 `openat` 注入优先使用 `SECCOMP_ADDFD_FLAG_SEND`，一次 ioctl 完成 fd 注入与通知回复；若内核返回 `EINVAL`/`ENOTTY`/`EOPNOTSUPP` 则标记不支持并回退原 `ADDFD + NOTIF_SEND` 两步流程。打开前后的 `ID_VALID` 校验保留；`O_PATH` 仍分流 `SECCOMP_RET_TRACE`。
- **失败边界**：`loader_tids.read()` 锁中毒由 `unwrap_or(true)`（CONTINUE 未翻译路径）改为回 `EIO` fail-closed；`NOTIF_RECV` 对 `EINTR/ENOENT/EAGAIN` 重试，其他瞬态错误短暂休眠后重试，避免 worker 减员到 0 导致后续 openat 永久挂起；receiver/worker 线程创建失败输出 stderr，无 worker 时关闭 listener、receiver 起不来时关闭 tracer 侧 socketpair，`send_fd` 加 `MSG_NOSIGNAL` 防 loader 被 SIGPIPE 打断；`process_vm_readv` 改用栈缓冲、保留真实 errno 并重试 `EINTR`。
- **测试与验证**：新增 `seccomp.rs::bpf_filter_rules_match_policy`（纯 Rust BPF 解释器覆盖 openat/O_PATH/高 32 位 flags/prctl/getsockopt/全部陷入 syscall/错误 ABI）与 `seccomp_uapi_struct_sizes`；`tools/proot-fixtures/syscall_matrix.c` 新增 `PASS(openat_o_path)` 并由 `proot-integration-test.sh` 对账。`cargo check --lib --tests --target aarch64-linux-android --locked` 通过；aarch64 测试二进制真机 37 passed / 0 failed；`check-security-gates.py`、`check-proot-matrix.py` 通过；Windows NDK r27.2.12479018 重建 `libzd_proot.so` 为 781,024 B / `1418f42aa3cf6f22508611e894692adbbba948aae0d124696f3170ea71f67a1d`（4 个 PT_LOAD 均 0x4000 对齐），`ProotBinaries.PINNED`、`PROVENANCE.md` §4 与第 54 条已同步。真机 `AD3J023824001723` 覆盖安装 release APK 后在 guest 实测：Android App 基线 1 层 + proot 1 层，guest `Seccomp_filters: 2`；`zd-notif-0`/`zd-notif-1` 线程存在；O_PATH 打开 `state.db` 得 fd 3 / `0o100600`；2000 次普通 openat 循环 0.132s、8 线程各 300 次并发 openat、umask 027 新建文件 640 均通过；`hermes` 启动 Hermes Agent v1.0.8（world-book-mcp 工具集）并 Ctrl+C 优雅退出（「下次来喝茶。🍵」）。未改 `libzd_jni.so`、`versionCode`/`versionName`，未发版。

### 6.40 proot supervisor 失败兜底、信号隔离与读取优化（2026-12-26，未发版）

- **worker fail-fast（A1）**：`rust/proot/src/seccomp.rs` 新增 `WorkerGuard` 与 `Arc<AtomicUsize>` 存活计数；supervisor worker 因 `NOTIF_RECV` 致命 errno 或 panic unwind 退出时递减，最后一个 worker 消失即输出 `all seccomp supervisor workers exited; terminating tracer` 并 `_exit(127)`，由 `PTRACE_O_EXITKILL` 清掉 tracee，不再留下无人消费的 listener 让 guest openat 永久挂起；receiver 一个 worker 都没起成时同样 fail-fast（原为只关 listener）。
- **信号隔离与 EINTR（A2）**：新增 `block_supervisor_signals()`，receiver 与 worker 线程入口以 `pthread_sigmask(SIG_BLOCK)` 屏蔽全部可捕获信号，进程级信号留给 tracer 主线程；`ioctl_notif` 统一对 `EINTR` 重试（覆盖 `NOTIF_RECV`/`NOTIF_SEND`/`ID_VALID`/`ADDFD`），worker 宿主 `openat`、tracer `process_vm_readv`/`process_vm_writev` 也补 `EINTR` 重试。
- **ADDFD 可观测性与回退项（A3）**：`ADDFD_FLAG_SEND` 回退 errno 增加 `ENOSYS`，状态改为具名常量并用原子 compare_exchange/swap 控制一次性 stderr 日志（首次启用打印 `ADDFD_FLAG_SEND enabled`，首次回退打印 unsupported errno 与 fallback）；`loader_tids` 锁中毒只打一次日志并继续回 `EIO` fail-closed，tracer `set_loader_shared` 写锁失败也输出日志。
- **读取微优化（A4/B）**：`read_remote_cstring` 首块仍为 256B（短路径不增加拷贝），未命中 NUL 后按剩余上限（最多 4096B）一次 `process_vm_readv`，跨页短读继续续读；tracer `read_cstring_limit` 首块 128B、后续 2 KiB 分块，长路径/argv 减少 `process_vm_readv` 次数。没有缓存 `tracee_umask`，没有改 worker 数量，没有把 `openat2` 迁出 TRACE。
- **测试与验证**：新增 `seccomp.rs::addfd_send_fallback_covers_old_kernel_errnos`（覆盖 `EINVAL/ENOTTY/EOPNOTSUPP/ENOSYS` 与非回退 errno）与 `remote_cstring_reads_long_path_and_enforces_limit`（1200B 长路径 + 超过 4096B 回 `ENAMETOOLONG`）；`cargo check --lib --tests --target aarch64-linux-android --locked` 通过；Windows 宿主 `cargo test --quiet --locked` 24 passed（21+3）；aarch64 测试二进制真机 `AD3J023824001723` 跑 **39 passed / 0 failed**；`check-security-gates.py`、`check-proot-matrix.py`（61 syscalls / 63 PASS / 12 unit refs）、`check-unsafe.py` 均通过。Windows NDK r27.2.12479018 重建 `libzd_proot.so` 为 785960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`（4 个 PT_LOAD 均 0x4000 对齐），`ProotBinaries.PINNED`、`PROVENANCE.md` §4 与第 55 条已同步。
- **真机实测**（release APK 11,806,737 B 覆盖安装）：guest `Seccomp_filters: 2`；tracer 线程 `libzd_proot.so`、`zd-notif-0`、`zd-notif-1` 存在，两个 worker 的 `/proc/<tid>/status` `SigBlk=ffffec00fffbfeff`（主线程仅 `0000000080000000`），信号屏蔽生效；2000 次普通 openat 循环 0.116s（上一轮同机读数 0.132s，非受控基准）；485 字节长路径递归目录读取通过；`O_PATH` 打开 `state.db` 得 `mode=100600`；8 线程各 300 次并发 openat 通过。未改 `libzd_jni.so`、`versionCode`/`versionName`，未发版。

### 6.41 未决缺口：proot 路径解析 TOCTOU 加固（B 类，2026-12-26 登记，未实现；2026-12-27 调研补充，转 T32 分阶段待做）

- **问题**：`Rootfs::resolve_bytes` 在用户态逐段 `symlink_metadata`/`read_link` 解析 guest 路径，之后 seccomp supervisor 或 ptrace tracer 再把拼出的宿主路径字符串交给内核 `openat`/`openat2`/stat/unlink 等 syscall。恶意 guest 可以在“解析完成 → 内核打开”之间并发把路径组件替换为指向 rootfs/bind 之外的宿主绝对软链，造成 proot 路径边界逃逸；`openat` USER_NOTIF worker 与 ptrace 路径类 syscall 都存在同一窗口。这是 proot 类方案的共性弱点，不是本轮 A/B 引入。
- **影响范围**：所有经 `resolve_bytes` 翻译的路径类 syscall（`openat`、`openat2`、`newfstatat`、`statx`、`faccessat*`、`readlinkat`、`unlinkat`、`renameat*`、`linkat`、`symlinkat`、`mkdirat`、`mknodat`、`fchmodat*`、`utimensat` 等）；`/proc`、`/sys`、`/dev` 与 host==guest identity bind 有独立 passthrough 语义，需一并考虑。
- **待办**：① 先写攻击/回归夹具（并发替换软链，断言无法打开 rootfs 外宿主文件）；② 评估 fd-based 逐组件 `O_PATH|O_NOFOLLOW` 或 `openat2(RESOLVE_BENEATH|RESOLVE_NO_MAGICLINKS)` 安全解析方案，必须保留 `/proc`、`/dev`、identity bind 与 guest 绝对软链语义；③ 只修 worker 无法覆盖 tracer 的字符串路径路径，需要整体设计。
- **2026-12-27 调研补充**：
  - **同类风险与资料**：seccomp USER_NOTIF 用 `CONTINUE` 放行时，supervisor 检查与内核解析不是同一时刻，仍留竞态（nalar.dev，2026-09）；给 agent 文件工具的「先检查路径再 open」也正被软链竞态打穿（dreaming.press，2026-07）。openat2（Linux 5.6+）的 `RESOLVE_IN_ROOT`/`RESOLVE_BENEATH`/`RESOLVE_NO_MAGICLINKS` 能在一次 syscall 内原子解析并约束，`O_PATH` fd 结果不受后续 rename 影响（luth.io，2026-09；LPC 2025 路径安全）；本仓 syscall 矩阵已处理 `openat2`（437），但 Android App 域 seccomp 是否允许直接调用需真机验证。
  - **Landlock 可用性**：Sandlock（arXiv 2605.26298，2026-05）用 Landlock + seccomp-bpf + USER_NOTIF 分工，但硬性要求 Landlock ABI 6（Linux 6.12+）；AOSP GKI `gki_defconfig` 的 android13-5.15 / android14-6.1 / android15-6.6 未见 `CONFIG_SECURITY_LANDLOCK`，android16-6.12 已有 `CONFIG_SECURITY_LANDLOCK=y`。本机 PGT-AN10 为 5.15.194-android13，默认不指望（真要解得真机探测 `/proc/config.gz` 或直接调 `landlock_create_ruleset`）；且 worker 代开 fd 会绕过 tracee 的 Landlock 域，不能指望它替本项兜底。
  - **同类项目**：proot-distro 2026 年三个 CVE（CVE-2026-54574 安装 tar 绝对软链逃逸、GHSA-mfr4 copy 路径穿越、CVE-2026-54727 restore 跨容器硬链）都在安装/复制/恢复层；搜索未见 PRoot 上游对运行期 TOCTOU 的公开修复，proot-next 架构文档也未提。agentsh 的做法可借鉴：元数据 syscall 走 USER_NOTIF、封 `io_uring` 防绕过、先把 `/proc/self/fd/N` 等魔术链接解成真实目标再判策略；其 `ID_VALID` 夹逼只保证通知有效，不锁路径。
  - **仓库现状复核（2026-12-27）**：`6dbf177`/`fb07537`/`49a7b34` 是 seccomp 性能与 supervisor 健壮化，不含访问控制；`seccomp.rs::handle_openat_notif` 仍是 `resolve_bytes` → 宿主路径串 → `libc::openat`，`notif_id_valid` 在 open 之后只校通知；tracer `translate_path` 仍把宿主路径写进 tracee scratch 交其自己执行；`policy.rs` 无策略档。
  - **分阶段建议（已登记 §三 T32）**：① 夹具先行；② openat 热路径改 openat2 锚定式（绑定挂载/跨挂载软链与 `/proc` 等直通语义逐条保真）；③ 按 61 syscall 矩阵清点其余 tracer 路径类 syscall，逐个定 fd 锚定或 on-behalf 代执行。
  - **与沙箱的关系**：TOCTOU 加固只解决「边界守不守得住」，不提供任何读写/网络策略；策略沙箱（只读/只写工作区档、可信进程树标记、按子树禁网）需另立项，两者共用同一张 syscall 覆盖表，但不是一个东西。
- **状态**：未实现（2026-12-27 转入 T32 分阶段待做，第①–③ 阶段均未开工）；不计入本轮 A/B 交付。

### 6.42 v0.2.7 修复重发记录（2026-12-26）

- **版本 / 提交**：`0.2.7` / `versionCode 28`（跳过已撤回的 v0.2.6 / 27），提交 `e49fad4`（`release: v0.2.7`），tag `v0.2.7`；GitHub Release 已发布（非 draft / 非 prerelease），资产 `zhengdao-term-0.2.7-arm64.apk` 11,806,737 B。
- **内容**：`6dbf177` O_PATH openat 回归修复（改走 ptrace），`fb07537` seccomp 过滤快路径与 supervisor 健壮化，`49a7b34` supervisor fail-fast / 信号隔离 / 长路径读取优化；继承 v0.2.6 的 OSC 133 命令时间线/通知、权限显化与工作台五页签、外链确认与信任策略、安全门禁与 F-Droid 同步等全部变更。
- **校验**：APK 11,806,737 B / SHA-256 `e3c3e39b682801668700ccec9bad03b5e905c04cbd6e0fa9458e078d171af5aa`；签名证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`（`CN=Zhengdao, O=Zhengdao, C=CN`）；APK 内 `libzd_jni.so` 13,979,456 B / `1bed9df7f6195697eb044c4a0c8e4e02a164bd43516fde76d525ace731fa107e`、`libzd_proot.so` 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4` 与仓内源一致，均 0x4000 对齐；`aapt2` 实测 versionCode 28 / versionName 0.2.7 / targetSdk 36 / arm64-v8a；随包 6 份许可资产与仓内逐字节一致。
- **本地测试 / 门禁**：`.\gradlew.bat :app:testDebugUnitTest :terminal-core:testDebugUnitTest :app:assembleRelease --console=plain` → BUILD SUCCESSFUL（4m58s，236 actionable tasks）；JUnit XML 本次新生成：app 24 套件 / 167 例 / 0 失败 / 0 错误 / 1 跳过（mtime 2026-12-26 20:46:43）；terminal-core 54 套件 / 426 例 / 0 失败 / 0 错误 / 94 跳过（20:45:09）。静态门禁 check-purity-and-deps、check-unsafe、jni_bridge_manifest --check、check_jni_signatures（84 个方法）、check-proot-matrix（61 syscalls / 63 PASS / 12 unit refs）、check-security-gates 全 rc=0。
- **CI**：run `51950106660`（`e49fad4`）`build` + `proot-integration-arm64` 均 success。F-Droid：首次 release 事件 run `51952634357` 失败（API 建 release 后先触发，APK 尚未上传，下载步骤 no assets to download）；上传资产后手动 dispatch run `51952848482` success，`fdroid-repo` 分支提交 `aefc6dd` `fdroid-repo: publish 0.2.7 (versionCode 28)`；index-v1.json 实测 versionCode 28 / 0.2.7 且无 27；pages 部署 run `51952888741` success。
- **真机**：PGT-AN10（Android 17 / API 37）从 0.2.5 覆盖安装 0.2.7 成功（`adb install -r`），`dumpsys package` 确认 versionCode 28 / versionName 0.2.7。

### 6.43 终端核心防畸形输入加固第一批（2026-12-27，未发版）

- **补丁元数据首成员超限 fail-closed**：`rust/core/src/extract.rs::read_first_member_bytes` 改为最多读取 `max_bytes + 1`；超过上限直接返回 `ExtractError::BadArchive`（文案「成员 {wanted_name} 超过读取上限 {max_bytes} 字节」），不再让被截断的 `.zhengdao-patch-info` 继续被解析。`install.rs` 补恰好等于上限允许、上限减一报错的边界单测。
- **补丁元数据严格校验**：`rust/core/src/ops.rs::parse_patch_info` 除原有 `deletes_raw.len() < count` 检查外，统计非注释非空删除行并要求严格等于声明数量（保留注释、空行、重复路径能力），同时拒绝删除段含 NUL 的行；未改 `../escape` 的拒绝时机与既有 `failureKind` 语义。`runtime_delta.rs` 新增畸形元数据动盘前拒绝回归测试（额外删除行、>1MiB 元数据均在 patchinfo 阶段拒绝，tmp/sentinel、旧 rootfs 与 marker 保持不变）。
- **VT CSI 参数/子参数溢出语义修正**：`rust/vt/src/parser.rs` 新增 `csi_drop_value` 状态，参数达到 32 个或子参数达到 8 个后，忽略多余数字与 `;` 直到开新参数或序列结束，不再把溢出数字折入末尾参数；新增 `csi_param_and_subparam_overflow_ignores_extra_digits` 单测。
- **本地测试 / 门禁**：Linux 宿主 `cargo test --manifest-path rust/core/Cargo.toml --quiet --locked` → 325 passed / 0 failed / 3 ignored + 5 integration passed；`rust/vt` → 97 passed / 0 failed。`check-security-gates.py`、`check-purity-and-deps.py`、`check-unsafe.py`、`jni_bridge_manifest.py --check`（84 项）、`check_jni_signatures.py`（84 个方法）、`check-proot-matrix.py`（61 syscalls / 63 PASS / 12 unit refs）全 rc=0。
- **产物与验证**：NDK r27c（27.2.12479018）aarch64-linux-android release 重建 `libzd_jni.so` 为 13,934,368 B / `66714b1e32d404a1401caac5169f44c7da48d0779c3b12fc6033b0e501bd69d3`（4 个 PT_LOAD 均 0x4000 对齐），`PROVENANCE.md` §4 已同步；`libzd_proot.so` 未重编（785,960 B / `c6571196…` 不变）。`app-release.apk` 11,802,253 B 内 `lib/arm64-v8a/libzd_jni.so` 与仓内逐字节一致；真机 PGT-AN10（Android 17 / API 37）覆盖安装后打开终端执行 `echo zd_ok` 正常回显、无 AndroidRuntime 异常；GitHub Actions run `52062289442` 的 `build` 与 `proot-integration-arm64` 均 success。未改 `versionCode`/`versionName`、未发版。

### 6.44 待做设计：proot 策略沙箱（T33，2026-12-27 登记，未实现）

- **目标**：在 `zd_proot` 内给终端/agent 会话提供确定性读写策略（语义对齐 Codex 的 `read-only` / `workspace-write`），不引第三方 crate、不改 Debian 包/二进制、不改 `versionCode`/`versionName`；与 T32 共用同一张路径 syscall 覆盖表，先做「整会话档」，进程子树与网络档后置。
- **第一批（整会话档）**：
  - profile 由 `zd_session`/启动参数传给 `zd_proot`，整个 proot 会话生效；`read-only` 全盘只读；`workspace-write` 只允许写 `/root/work`（bind 自 `/workspace`）、`/tmp` 与各 agent 配置/状态目录白名单（具体目录按已装 agent 定），其余只读；读取仍全放行（首批不做 denyRead）。
  - 判定点复用现有收口：`Rootfs::resolve_bytes`（翻译后按 guest 规范化路径判定，防 `..`/软链绕过）、`seccomp.rs::handle_openat_notif`（按 openat flags 判读写）、`tracer.rs::translate_path` 及各路径 syscall 分发（openat2/O_PATH open、unlink/rename/link/symlink/mkdir/mknod/chmod/truncate/utimensat/xattr 等写类与元数据类）；拒绝返回 `EACCES`。
  - 纯判定逻辑放 `policy.rs`（跨宿主编译 + 单测）；`zd-proot` 集成夹具覆盖读写档语义；真机冒烟（工作区内读写正常、`/etc` 等系统路径写被拒、agent 配置目录可写）。
- **后续另行评估**：① 按进程子树挂 profile（`zd_session`/App 可信通道下发并核验 pid，不接受 guest 自报环境变量；覆盖「agent 本体可写配置、它派生的命令受限」场景）；② 网络档（整会话禁网会断模型 API，需按子树/目的地或代理白名单设计）；③ 读拒绝/敏感路径（如凭据目录）。
- **非目标/边界**：不做内核 namespace / bubblewrap / VM 隔离；不替代 T32（T32 第③阶段完成前只算防误操作/常规策略，不宣称硬安全边界）；不含 T23 GUI 沙箱；首批不做域名代理白名单。
- **验收设想**：单测覆盖前缀边界（`/root/workx` 不算 `/root/work` 内）、`..` 归一、软链解析后落点判定、白名单目录内写/外写；集成夹具覆盖 `read-only` 下 `touch /etc/x` 报 EACCES、`workspace-write` 下工作区与 `/tmp` 写成功、`ln -s /etc/passwd work/l && echo x > work/l` 拒绝、append/truncate/rename 覆盖同样拒绝；性能回归看 2000 次 openat 循环读数无显著回退。
- **状态**：仅立项，未开工；未改任何代码或产物。

### 6.45 待做设计：Debian rootfs 自动清理（T34，2026-12-27 登记，未实现）

- **定位**：T33 的配套能力，不是策略沙箱本体——T33 决定「能不能写」，T34 决定「已经占下来的空间怎么回收」；由宿主侧 Rust（`zd_session`/`zd_core`）直接按白名单删宿主路径，不执行 guest 里的 `apt-get autoremove` 等脚本。
- **默认清理白名单（只清可再生缓存）**：`/var/cache/apt/archives/*.deb`（对应 `apt-get clean`）、`/var/log` 旧日志（保留近期/轮转上限）、`/tmp` 与 `/var/tmp` 中超过时限的普通文件、npm/uv/pip 缓存目录（现有实现已落私有 f2fs）、`~/.cache` 下明确可再生子项；apt lists 默认保留，可选「深度清理」再清（代价是下次 `apt update` 重新下载）。
- **绝不触碰**：`/root/work`、`/workspace`、`/sdcard`、`/storage`、`~/.ssh`、各 agent 配置/凭据目录、已装 agent 本体、rootfs 系统文件与 dpkg 数据库、当前会话仍在用的临时文件。
- **触发与安全**：触发点＝关闭当前 agent 后自动执行（agent 正常退出、在管家页关闭、或通知栏「停止会话」后）；不在 agent 运行中清理，不另做空闲/低存储定时触发；执行前干跑统计并返回可释放报告，默认只清可再生缓存；不 `autoremove`、不删已装包；清理由宿主发起，因此 `read-only`/`workspace-write` 策略档下也可工作（不经过 guest 的写策略，也不接受 guest 传任意路径）。
- **验收设想**：单测覆盖白名单/禁区路径判定（前缀边界、软链不跟随、`..` 归一）、干跑报告字节数与实际删除一致；集成/真机验证清理后 `apt install` 仍可用、工作区与 agent 可正常运行、已装包未少；性能上清理只做目录遍历与删除，不阻塞终端会话退出。
- **状态**：仅立项，未开工；未改任何代码或产物。

### 6.46 待做盘点：终端核心自研加固与优化候选补充（B17，2026-12-27 登记；✅ ①与⑥步骤①已完成，其余未实现；⑥ ptrace/USER_NOTIF 专用未开工项已 ⏸️ 暂停备选）

- **定位**：承接 T31 第一批与 B16 盘点，记录尚未进入 T 编号排期的自研健壮化/优化候选；不改变既有顺序（T32 → T33/T34 → B17）。2026-12-27 ✅ 完成 B17⑥ 步骤①的基线夹具/脚本、真机首测与剩余场景补测/热点 syscall 计数，其余候选及 B17⑥ 步骤②–⑥热路径优化仍未开工；同日因 `SECCOMP_RET_TRAP + SIGSYS` 进程内 exec 原型在真机跑通（原型源码后已落仓 `tools/zd-sv/`，仍仅验证、未接入生产/未入 APK，见 §6.48），B17⑥ 中仅服务于旧 `zd_proot` ptrace/USER_NOTIF 实现的未开工项标注 ⏸️ 暂停备选（不删除），待新路线通过替换门禁后再评估。
- **① 信任根与验签回归**（✅ 2027-01-02 安全批次完成，见 [`docs/ZD-SECURITY-FIXES-20270102.md`](ZD-SECURITY-FIXES-20270102.md)）：`rust/core/src/ed25519.rs` 增加小阶点 A/R 拒绝（`[8]P == O`，覆盖全零/单位元退化输入）与 `S >= L` 拒绝；补非规范 S（`S+L`/`S==L`）、截断/超长签名与公钥、非规范 `y>=p`、R/S 比特翻转测试；`agents.rs` 补 `verify_manifest` 篡改/坏 base64/非法公钥 fail-closed 测试，`runtime_rootfs` 原有 RFC 8032 官方向量与索引篡改测试保持通过。与 B16① 分工不变。
- **② proot 策略绕过面与 `probe` 扩展**：T33 落地前明确拦截或纳入 `io_uring_setup/enter/register`（避免 io_uring 绕过路径策略）；「表外 syscall 默认透传」按新内核定期核对，新增带路径/身份语义的 syscall 必须入矩阵与夹具；扩展 `rust/probe`（当前 3 文件/573 行/6 `#[test]`，全仓最薄）探测 openat2/Landlock/seccomp-unotify/io_uring 并落真机能力表，作为 T32/T33 与故障排查依据。
- **③ 自研协议/解析器健壮性**：`zdhttp` 补 chunked/头部/重定向/代理 CONNECT 的 fuzz 与负例，并复跑 B 项 A1 的真机 3 项 `#[ignore]` 外网实测；`acpsession.rs`（110,287 B，全仓最大单文件）补畸形 JSON-RPC、超大消息、流式增量、取消/超时与子进程回收健壮性（DSH 等仅 ACP 的 agent 依赖此路径）；`docbridge`/`textdoc` 补超大文件、路径越界、外部修改竞态压测；`rust/vt` 在现有 97 `#[test]` 与 grapheme fuzz 基础上补整字节流 fuzz（OSC/DCS/APC/CSI 超长与组合、鼠标编码、括号粘贴、resize 竞态）和大吞吐渲染基准。
- **④ `rust/session`/`rust/pty` 长跑与边界**：`rust/session/tests/soak.rs` 的 200 轮 `#[ignore]` 长跑（`soak_sustained_spawn_exit_fd_thread_rss_stable`）进定期 CI 或真机；补 PTY 背压（不读时写满）、pane 快速 split/close 竞态、EOF/EIO 与 winsize 边界；`rust/pty` 仅 621 行/11 `#[test]`，轻量审计与 B16② 合并执行。真机遗留（`Ctrl+Z`/`fg`/`bg`、全屏 TUI、双开会话 RSS/LMK、phantom process killer 长跑）仍归 A10，不重复。
- **⑤ `rust/zdjni` 边界压测**：补大数组/大字符串、句柄表打满与并发释放、teardown 后回调到达、local ref 表溢出（循环长时间 JNI 调用）压测；`jni_compat.rs`（29,296 B，替换上游 `jni` crate 后的第一方绑定）重点审查，审计部分与 B16② 合并。
- **⑥ `zd_proot` 性能基线与热路径优化**：目标是在保持 T32 路径边界、零新增依赖、不碰永久排除的 P3（proroot/LD_PRELOAD/二进制 patch、glibc-runner、chroot/VM）的前提下，降低路径密集负载耗时与终端体感延迟，不改语义。
  - **现状读数**：P0/P1/P2 已完成；剩余开销集中在必须翻译的 syscall——`openat` 的 USER_NOTIF 唤醒＋worker 解析＋代开 fd 注入、其余路径 syscall 的 ptrace 停靠、`execve` 每次的路径翻译与 ELF/PT_INTERP 解析，以及路径字符串分配与 supervisor 锁竞争。`rust/build-android.sh` 当前只调 `cargo build --release --locked`（RUSTFLAGS 仅 16KB 页对齐链接参数），未开 LTO/`codegen-units=1`。
  - **步骤**：① ✅ 先建可复现基准（`/bin/true` 启动循环、2000 次 `openat`、`git status`/`npm install`、大输出、多线程编译，含真机与 CI 子集）并统计热点 syscall 占比（已完成，见 §6.47）；② ⏸️ 零语义变化 micro-opt（暂停备选，ptrace/USER_NOTIF 专用）：cwd/dirfd 反查与 bind/rootfs 前缀表缓存（严格随 `chdir`/`close`/`dup2`/`fork`/`exec` 失效，不缓存会过期的解析结果以免制造新 TOCTOU）、短路径栈缓冲、减少 `read_mem → resolve → CString` 分配拷贝、supervisor worker 数与唤醒/锁竞争调优；③ 继续（T32 共用路径安全）：把 T32 的 openat2 锚定式设计成安全＋性能联合项做 A/B（纯 rootfs 路径优先内核在 rootfs dirfd 下解析，bind 路径仍用户态映射）；④ ⏸️ 评估把 `statx`/`newfstatat` 等高频只读元数据 syscall 迁到多线程 USER_NOTIF 的收益与风险；⑤ ⏸️ 构建级优化（暂停备选）：LTO、`codegen-units = 1`（再评估 `panic = \"abort\"`/PGO），必须重建 `.so`、更新 `PROVENANCE.md`/`ProotBinaries.kt` 并过安全门禁；⑥ 继续（VT 共用）：体感侧同步看 VT 输出合批/脏行重绘/减少 JNI 往返（与 B17③ 合并）。
  - **⏸️ 暂停标注（2026-12-27 用户定）**：因 `SECCOMP_RET_TRAP + SIGSYS` 进程内 exec 原型已在真机跑通（bionic/shell 域；最小 Debian 13.8 glibc rootfs 烟雾测试已通过，仍待 App 域/16KB/完整 rootfs 验证），B17⑥ 中只服务于旧 `zd_proot` ptrace/USER_NOTIF 实现、尚未开工的优化——② 的 cwd/dirfd 反查、路径前缀缓存、短路径栈缓冲、`read_mem → resolve → CString` 分配削减、supervisor worker/唤醒/锁竞争调优，④ `statx`/`newfstatat` 迁多线程 USER_NOTIF，⑤ LTO/`codegen-units=1`/PGO——**暂停（备选，不删除）**，不再按旧路线继续投入，待 SIGSYS 主路线通过替换门禁后再评估；其中路径缓存/栈缓冲思路保留作新路线参考。**不暂停**：③ T32 路径安全（含共用 openat2 方向）、⑥ VT 输出合批/渲染，以及 rootfs/loader/路径语义等与拦截机制无关的工作；已完成的 P0/P1/P2 和步骤①基线继续保留为兜底/对照/回归基线。
  - **首轮基线（✅ 2026-12-27 步骤①完成，提交 `d9b7eed`）**：新增 `tools/proot-fixtures/bench_proot.c`、`tools/proot-fixtures/bench_workloads.c` 与 `tools/proot-bench.sh`；在 PGT-AN10 / Android 17 / arm64-v8a 真机以 `adb shell`（shell 域）与外部最小 rootfs 对原生和 `zd_proot` 采样取中位数，读数、条件、方差与未验项见 §6.47。本轮未改 `rust/proot` 源码、未重建 `libzd_proot.so`；`tools/proot-bench.sh` 面向 aarch64 Linux/CI，尚未在该环境实跑；热点 syscall 占比已用仓库外临时统计副本采一次（非发布构建，不入仓），真机与 CI 仍需在后续优化迭代固化。
  - **门槛**：基准脚本可复现；2000 次 `openat` 无显著回退且 T32 攻击夹具全过；未实测真机项不得写成已达标。
  - **PRoot 绕过方案调研附注（2026-12-27 检索）**：原厂未 root 且无虚拟化的 Android 上，任意 Debian rootfs 必须做路径翻译，未找到可替代 PRoot 的通用路线——Termux 原生走 bionic 且非 FHS，需要重编包；root + chroot/LXC/Droidspaces 需解锁并常需定制内核；Android 16 的 AVF Debian VM 只覆盖部分芯片/机型且仅平台签名应用可申请 pVM；QEMU 用户态不解决路径隔离；fakechroot/LD_PRELOAD/glibc-runner/patchelf 对静态二进制、直接 syscall、绝对路径不通用且属 P3 永久排除；Syscall User Dispatch 仍是用户态拦截路线，信号开销与兼容性未见替换 PRoot 的成熟方案。结论：维持 PRoot 路线，优化与 T32/T33 是正路；AVF 仅作为特定机型的未来可选方向观察，不立项。
- **建议顺序**：T32 → T33/T34 → ~~B17①（短平快、护信任根）~~ ✅ → B17②（T33 前置）→ B17⑥（步骤①已完成；剩余 ptrace/USER_NOTIF 专用优化已 ⏸️ 暂停备选，T32/VT 共用项继续）→ B17③ → B17④/B17⑤（与 B16② 合并）。
- **状态**：✅ B17⑥ 步骤①（2026-12-27，提交 `d9b7eed`，见 §6.47）与 B17①（2027-01-02 安全批次，见 §6.64）已完成；其余候选及 B17⑥ 步骤②–⑥性能优化未开工；其中 2026-12-27 已把仅服务于旧 `zd_proot` ptrace/USER_NOTIF 的未开工优化标注 ⏸️ 暂停备选（不删除），T32/VT 共用项不暂停；未改 Rust 源码与入库 `.so`。

### 6.47 B17⑥ 步骤①：zd_proot 性能基线首测（✅ 2026-12-27 完成，提交 `d9b7eed`）

- **范围**：只建可复现基准并采首轮真机读数，不做任何 `zd_proot` 热路径改动；不改版本号、不重建入库 `.so`、不发版。
- **新增文件**：
  - `tools/proot-fixtures/bench_proot.c`：第一方 C 夹具（Linux/aarch64 与 Android 通用），`--prepare` 在 rootfs 生成 `data/open.txt`、`data/read.bin`、`data/link` 及 `tree/d00..d19/f000..f099` 共 2000 个文件；计时场景固定 7 项，输出 `BENCH <name> <ops> <nanoseconds>`：
    - `open_close`：10000 次 `open(O_RDONLY|O_CLOEXEC)`+`close`
    - `stat`：10000 次 `fstatat(AT_FDCWD, path, 0)`
    - `readlink`：10000 次 `readlinkat(AT_FDCWD, link, ...)`
    - `open_read_close`：3000 次 open+read 4096B+close
    - `walk_2000`：2000 文件树递归 `opendir/readdir/lstat`，3 遍（6000 文件项）
    - `exec_100`：100 次 `fork` + 动态 ELF 自举 `execl(--noop)` + `waitpid`
    - `mt_open_4x`：4 线程各 3000 次 open+close（共 12000 次）
  - `tools/proot-bench.sh`：面向 aarch64 Linux/CI 的一键对照脚本（编译 `zd_proot` 与夹具、搭最小 rootfs 并 `ldd` 复制动态依赖、预热 1 轮、记录 3 轮取中位数，输出 ns/op、总耗时与倍数；支持 `PROOT_BENCH_ROUNDS`、`PROOT_BENCH_WARMUP=0`）。**未验项**：该脚本本身尚未在 aarch64 Linux/CI 实跑（本机 Windows 无 bash，云主机为 x86_64）；真机读数来自用 NDK 编译同一 C 夹具后以等价 adb 命令手工执行。首次接入 CI 前需在 aarch64 Linux 上实跑确认。
- **真机测试条件**：
  - 设备：PGT-AN10，Android 17（API 37），arm64-v8a；adb serial `AD3J023824001723`；`adb shell`（shell 域，非已装 App 的私有 Debian rootfs）。
  - `zd_proot`：用 NDK `27.2.12479018` / `aarch64-linux-android35-clang` 从 HEAD `2774a70`（未改源码）临时构建 release 版，785,960 B，SHA-256 `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`；测试后未回填入库 `.so`。
  - 夹具：同一 NDK 编译的 `bench_proot.c`，15,328 B，SHA-256 `0dcb929542fbf3f58c862af009d08955b125bd6f7424baef77d273eff39f9ff9`，放在外部 rootfs `/opt/zd-bench`（真机 `/data/local/tmp/zd-bench/rootfs`），`--prepare` 在外部生成数据。
  - 原生：直接执行外部 rootfs 里的夹具，`--root <外部 rootfs>`；PRoot：`zd_proot -r <绝对 rootfs 路径> -w / -b /system -b /apex -b /dev -b /proc -b /sys -b /linkerconfig /opt/zd-bench --root / --exec /opt/zd-bench`（注意 `-r` 必须为绝对路径，否则 `chdir failed`）。
  - 采样：先各 1 轮冒烟，再原生连续 5 轮、PRoot 连续 5 轮；无 taskset/热控锁定，屏幕与前后台未严格隔离；取 5 轮中位数。
- **读数（中位数，括号内为 PRoot 5 轮最小–最大）**：

| 场景 | 原生 ns/op | PRoot ns/op | 倍数 | 原生总耗时 ms | PRoot 总耗时 ms |
|---|---:|---:|---:|---:|---:|
| `open_close` (10000) | 2,289.3 | 160,080.1 | 69.93x | 22.9 | 1,600.8（1,202.4–1,763.5） |
| `stat` (10000) | 1,099.6 | 101,042.1 | 91.89x | 11.0 | 1,010.4（516.3–1,566.3） |
| `readlink` (10000) | 853.6 | 75,062.1 | 87.94x | 8.5 | 750.6（676.9–2,628.2） |
| `open_read_close` (3000) | 2,100.6 | 173,559.1 | 82.62x | 6.3 | 520.7（419.5–560.2） |
| `walk_2000` (6000) | 1,776.5 | 62,842.1 | 35.37x | 10.7 | 377.1（334.0–1,140.2） |
| `exec_100` (100) | 15,008,240.1 | 52,510,567.7 | 3.50x | 1,500.8 | 5,251.1（5,231.4–5,503.5） |
| `mt_open_4x` (12000) | 1,630.0 | 56,033.6 | 34.38x | 19.6 | 672.4（557.4–756.6） |

- **观察与后续优先级**：
  - 单线程路径类操作落在约 63–174 µs/op，原生为 0.85–2.29 µs/op；`openat`（70x）与 `stat`/`readlink`/`walk`（35–92x）都值得优化，不能只盯 `openat`。
  - 4 线程并发 open 的 PRoot 墙钟 ns/op 从单线程 160 µs 降到 56 µs（约 2.9x 吞吐收益），说明多线程 supervisor/并发重叠已减轻唤醒等待，但仍离原生 1.63 µs/op 很远；worker 数/唤醒/锁竞争调优有空间。
  - 动态 ELF 的 `fork+exec` 每进程约 52.5 ms（原生 15.0 ms，+37.5 ms/进程）；本夹具总耗时约 5.25 s 花在 `exec_100`（约占 PRoot 总耗时一半），命令密集负载首要看 `execve` 路径翻译与 ELF/PT_INTERP 解析，文件密集负载则看 `openat`/元数据 syscall。
  - 真机 shell 域方差明显（`readlink` 与 `walk_2000` 最大值约为中位数 3 倍量级），该表用于确定优化方向与量级，不宜当作严格回归门禁；后续回归应固定轮数、取中位数，并在 aarch64 Linux CI 用 `tools/proot-bench.sh` 与真机复测双轨对照。
  - `zd_proot` 发布构建没有 syscall 级计数；首轮未产出热点 syscall 次数占比，随后在“剩余场景补测”中用仓库外临时统计副本补齐（非发布构建能力，不入仓）；不把场景耗时当成 syscall 占比。
  - 门槛核对：夹具与脚本已入仓，真机可复现；`tools/proot-bench.sh` 待 aarch64 Linux 实跑；2000 次 `openat` 回归门槛与 T32 攻击夹具对照待进入优化迭代时执行；T32/T33 策略边界本轮未触碰。

- **剩余场景补测（同日第二轮，步骤①收尾）**：
  - **新增夹具**：`tools/proot-fixtures/bench_workloads.c`（第一方 C，Linux/aarch64 与 Android 通用）：`--prepare-tree` 生成 20 目录 × 100 文件的 2000 文件树；`--synth` 跑 `open_unique_2000`（2000 个不同文件各 open+close 一次）、`write_16m`、`read_16m`、`stdout_16m`（写到 `/dev/null`）；`--spawn NAME RUNS CWD PROG [ARGS...]` 以 fork+exec+wait 重复启动进程，统一输出 `BENCH <name> <ops> <nanoseconds>`。用 NDK r27 `-O2 -Wall -Wextra` 构建无告警；真机二进制 13,576 B，SHA-256 `c9555f84ea9b4705ec4d9137cc5fa1f26c1f9b26bbf508f819d5a542e65b3efa`。
  - **测试条件**：同为 PGT-AN10 / Android 17（API 37）/ arm64-v8a、`adb shell`（shell 域）；`zd_proot` 仍为 HEAD `f2f655d` 源码临时 release 构建（785,960 B，SHA-256 `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`，与首轮同一份，未回填入库 `.so`）。外部 rootfs 用 TUNA Debian trixie arm64 镜像的 487 个 `.deb` 重组为**最小子集**（设备上 642 MB；git 2.47.3 / gcc 14.2.0 / GNU Make 4.4.1 / Node v20.19.2 / npm 9.2.0；无 dpkg 数据库、无 docs/locales，不是官方完整 Debian 13.8 rootfs）；guest 为 `uid=2000(shell)`。
  - **环境限制与规避**：`/data/local/tmp` 上 shell 域 SELinux 拒绝 `mkfifo` 与 `link()`（proot 内外均如此）；因此 `make -j4` 用 `--jobserver-style=pipe`（默认 FIFO jobserver 在 `/tmp/GmFifo*` 报 Permission denied），`npm install` 仅在临时测试中用 `NODE_OPTIONS=--require /opt/zd-link-fallback.cjs` 把 cacache 的 `fs.link` 在 `EACCES/EPERM/EXDEV` 时降级为复制（shim 未入仓，不改 proot 源码，不把宿主 SELinux 限制当成 proot 性能问题）。
  - **采样**：合成场景与 `/bin/true` 各 5 轮；`git status`、`npm install`、`make -j4` 各 5 轮；`make -j1` 3 轮；均取中位数，未做 taskset/热控锁定。
  - **读数（中位数；括号内为 PRoot 5 轮最小–最大，`make -j1` 为 3 轮）**：

| 场景 | 原生 | PRoot | 倍数 / 说明 |
|---|---:|---:|---:|
| `open_unique_2000`（2000 个不同文件 open+close） | 15.31 ms（7,654 ns/op） | 612.73 ms / 306,363 ns/op（202.4–634.1 ms） | 40.03x |
| `write_16m` | 17.43 ms | 46.77 ms（19.77–55.34 ms） | 2.68x |
| `read_16m` | 6.65 ms | 10.12 ms（7.92–11.71 ms） | 1.52x |
| `stdout_16m`（重定向 `/dev/null`） | 0.051 ms | 0.093 ms（0.071–0.111 ms） | 1.81x |
| `/bin/true` 启动循环（10 次 spawn/轮） | toybox 28.02 ms/次（10 次合计 280.2 ms） | toybox 107.70 ms/次（10 次合计 1,077.0 ms）；Debian `/bin/true` 65.38 ms/次（10 次合计 653.8 ms） | 同二进制 toybox 3.84x；Debian `/bin/true` 无原生对照 |
| `git status --porcelain`（2000 文件 clean repo，含进程启动） | —（Debian ELF 无法在 bionic 原生运行） | 361.6 ms（344.7–396.5 ms） | 仅 PRoot 读数 |
| `npm install --offline`（40 个本地 `file:` 依赖，冷 cache） | — | 4,215.9 ms（3,886.8–4,422.0 ms），rc=0，40 包 | 仅 PRoot 读数；带 link→copy shim |
| `make -j4 --jobserver-style=pipe`（12 个 gcc `-O2 -c` 文件） | — | 3,196.9 ms（3,158.5–3,246.8 ms），12 个 `.o` | 仅 PRoot 读数 |
| `make -j1`（对照） | — | 10,358.8 ms（10,171.1–10,459.9 ms） | j4 相对 j1 约 3.24x |

  - **热点 syscall 占比（临时统计构建，单次采样）**：在仓库外复制 `rust/proot`，临时在 `on_syscall_entry`（非 loader 模式）与 `handle_openat_notif` 加原子计数后编译（副本二进制 786,432 B，SHA-256 `c5b073444c21d5e85be032816270c0d6caccbb2e7258a8d0a8490332388c35ec`；仓库内 Rust 源码未改、统计构建不入仓）。计数口径是**被 proot 拦截/翻译的 syscall**（`openat` 走 USER_NOTIF，其余走 `TRACE_SYSCALLS`；`read/write/close` 等直接放行项不计），含各负载进程动态加载器启动时的少量拦截：

| 负载 | 被拦截总数 | 主要 syscall（次数 / 占比） |
|---|---:|---|
| 合成 `--synth` | 2,081 | `openat` 2,031 / 97.6%；`faccessat` 29 / 1.4%；`newfstatat` 10 / 0.5%；`readlinkat` 10 / 0.5% |
| `git status` | 2,174 | `newfstatat` 2,076 / 95.5%；`openat` 65 / 3.0%；`faccessat` 16 / 0.7%；`getcwd` 6 / 0.3%；`clone` 4 / 0.2% |
| `make -j4` | 2,461 | `newfstatat` 891 / 36.2%；`readlinkat` 744 / 30.2%；`openat` 333 / 13.5%；`faccessat` 269 / 10.9%；`execve` 74 / 3.0%；`clone` 37、`clone3` 36 |
| `npm install` | 9,758 | `statx` 4,858 / 49.8%；`openat` 3,544 / 36.3%；`mkdirat` 587 / 6.0%；`unlinkat` 401 / 4.1%；`newfstatat` 213 / 2.2% |

  - **结论与下一步依据**：
    - 合成 2000 次不同文件 open 的 PRoot 约 306 µs/op，高于首轮单文件 `open_close` 的 160 µs/op，说明不同路径的重复解析/反查开销更重；PRoot 方差也大（202–634 ms）。
    - 真实负载不是只靠 `openat`：`git status` 95.5% 是 `newfstatat`，`npm install` 49.8% 是 `statx`（再加 36.3% `openat`），`make -j4` 还有 `readlinkat` 30.2% + `faccessat` 10.9%；原据此建议的 B17⑥ 步骤②路径解析缓存与步骤④元数据迁 USER_NOTIF 已随 ptrace/USER_NOTIF 专用项标注 ⏸️ 暂停备选（见 §6.46），热点分布仍作为 SIGSYS 主路线路径覆盖与后续优化的参考。
    - 大块 I/O 与 `/dev/null` 输出接近原生（1.5–2.7x，数据路径不经路径翻译）；进程启动仍是固定成本大头（`/bin/true` 65–108 ms/次），原要在步骤②/④跟踪的 ptrace/USER_NOTIF 优化现已标注 ⏸️ 暂停备选（见 §6.46）。
  - **未验与残余风险**：`tools/proot-bench.sh` 仍未在 aarch64 Linux/CI 实跑；剩余场景尚未做成入仓的一键脚本，npm link→copy shim 与最小 rootfs 只在临时目录；Debian ELF 负载无原生对照；syscall 计数为单次临时构建采样，不是回归门禁；App 私有完整 rootfs、aarch64 Linux CI 与真实 agent 负载仍需复测。B17⑥ 只完成步骤①基线，步骤②–⑥（热路径优化）未开工；其中仅服务于旧 `zd_proot` ptrace/USER_NOTIF 的未开工优化已于 2026-12-27 标注 ⏸️ 暂停备选（不删除，见 §6.46）。

> **zd_sv 系列阅读提示（2026-12-28 更新）**：§6.48–§6.63 为按时间追加的阶段记录，各节中的 x86_64 产物编号与“残余/未做”均为当轮快照，不应直接当作当前状态。**当前状态：第七轮最终短复核=可过；`zd_sv` 原型契约冻结在代码 `0b849c0` + 文档 `baf7041`**（本地冻结标记 `accept/20261228/zd-sv-prototype`，不 push）；冻结记录见 §6.63 末尾“冻结记录”条。第七轮 6 项 P2 已由 `0b849c0`（`terminate_other_threads()` 清零路径）与 `baf7041`（P2-10 文档归因）收尾；第六轮问题已在 `63e463b` 收口，其全量 App 域日志（canonical `/tmp/zd_r7_probe_final/app_result.txt`，13,491 B / `c0d7b61c…542cb`，`children=14`）为前一版证据，不冒充冻结版新探针。§6.62 的“20/20 PASS”仅指第四轮当轮 `smoke-review4.c` 20 项通过，不代表第四轮 review 已全部闭环或全部覆盖。冻结产物 arm64 `libzd_sv.so` 90,952 B / SHA-256 `10c4db1e…2b5540`（冻结前仅编译/静态核对，冻结版新探针与基线待跑）；x86_64 自 §6.60 起仅保留 NDK 编译检查（非 aarch64 初始化 fail-closed，5,840 B / `25c4e64c…0a9e2`，不用于运行）；`/proc/self` 的 `cmdline`/`environ`/`cwd`/`auxv`/`fdinfo` 已拒绝、`/proc/self/fd` 枚举已过滤 `>=900` 内部 fd，仍剩 `maps`/`status`/`comm`/`task`/`root` 与 guest `/proc/self/fd/<n>` 视图（完整隔离需合成 procfs/pid namespace）；syscall 统计见 §6.58（旧代码基线，正式新基线待冻结版重跑）。**2026-12-28 追加当前状态**：冻结版完整 App 域探针已通过（canonical `%TEMP%\zd_r8_probe_frozen\app_result.txt`，13,491 B / `751f70ff…ee11e`，`ALL_EXIT_OK=1`、`PROBE_DONE=1`），正式性能基线完成（原生/zd_sv/旧后端七场景各 5 次独立重复；旧后端实际为 v0.2.7 `zd_proot` 经 `run-as` 同 App UID/rootfs 运行，非 untrusted_app/seccomp 2；完整读数、原始值账与限制见 `docs/ZD-SV-PERF-BASELINE-2026-12-28.md`）。**旧后端同域对照已完成并核验**（benchmark-only 分支 `bench/zd-sv-appdomain-oldbackend` 的 `dbd753b`，基于 `f6dae44`，报告见 `docs/ZD-SV-APP-DOMAIN-OLD-BACKEND-2026-12-28.md`）：三后端同 App 域、同包、同 UID 10161、同 rootfs、同夹具、同协议；实测 `zd_proot` 5/5 次为 UID=10161、`u:r:untrusted_app_34:s0:c161,c256,c512,c768`、`Seccomp:2; Seccomp_filters:2`（不是 `runas_app`、不是 `Seccomp:0`）；`native` 同域 `Seccomp:2; filters:1`；`zd_sv` 为 App 进程内 LD_PRELOAD（guest 读 `attr/current` 因既有 `/proc/self` 白名单策略返回 `ERR_OPEN`，身份按同进程 App 域＋UID＋seccomp 校验）；`run-as` 只用于每轮读取结果文本、删除旧结果文件，未用于启动测量进程。同域公平比值（25 个计时样本／后端／场景，5 次独立重复，中位数）：`zd_sv/native` 2.14x–4.79x（`exec_100` 3.19x）；`zd_proot/native` 11.43x–64.12x（`exec_100` 28.75x）；`zd_sv/zd_proot` 0.05x–0.21x，即旧后端/zd_sv 4.70x–19.70x（七个场景逐项以报告 §4.1 为准）。**更正旧口径**：`f6dae44` 中 run-as／`Seccomp:0` 的旧后端列只是历史参考，不能把当时“10–37 倍”当同域公平结论，也不得把上一份 native/zd_sv 数字与本轮旧后端数字拼接算倍数；公平口径以本轮 4.70–19.70 倍为准。保留限制：旧后端本次用基准 tracer 参数，不是完整生产 launcher 参数（未含 `--kill-on-exit`、`--link2symlink`、`-0`、`-w /root`、`-b home:/root`）；设备负载约 13.79–15.97，`exec_100` CV 37.0%／37.9%／12.9%，异常轮全部保留未剔除；不能宣称可替换 proot／生产 `zd_proot`、安全沙箱、现代工具链完整 Android 矩阵、16KB 运行时或 P1-C 已通过；本轮只测不改，未做热路径优化、参数调整或回归阈值。**下一步：旧后端同域对照已完成，等待决定是否进入热路径优化。**

### 6.48 zd_sv 原型落仓：进程内系统调用虚拟化（2026-12-27，第一方 clean-room 原型，未接生产）

- **落仓位置**：`tools/zd-sv/`（`zd_sv.c`、`zd_sv_launch.c`、`smoke16.c`、`build-proto.sh`、`smoke-debian.sh`、`smoke-full.sh`）与 `docs/ZD-SV-PROTOTYPE.md`；第一方名称 **`zd_sv`**（Zhengdao Syscall Virtualizer），产物 `libzd_sv.so` / `zd_sv_launch`，环境变量统一 `ZD_SV_ROOT` / `ZD_SV_BINDS`。
- **路线**：`SECCOMP_RET_TRAP + SIGSYS` 进程内路径翻译 + 进程内 ELF `execve`，不经外部 tracer/ptrace/USER_NOTIF 线程；初始 trap 22 个 syscall（`openat`、`newfstatat`、`readlinkat`、`statx`、`faccessat`、`faccessat2`、`unlinkat`、`mkdirat`、`mknodat`、`fchmodat`、`fchmodat2`、`fchownat`、`utimensat`、`symlinkat`、`renameat`、`renameat2`、`linkat`、`chdir`、`getcwd`、`execve`、`rt_sigaction`、`rt_sigprocmask`；2026-12-27 方案 B 另有 `clone3`/`vfork`/条件 `clone(CLONE_VFORK)`，见 §6.51），`rt_sigreturn` 放行；相对 `chdir` 按 guest cwd 解析并钳制在 rootfs 根；`getcwd` 按 ABI 返回含 NUL 长度。支持 ET_DYN/ET_EXEC（非 PIE 用 `MAP_FIXED_NOREPLACE`）、静态 ELF、进程内 `#!` shebang 递归与整段映射 + 宿主页权限并集。
- **App 域与 16KB 加固（2026-12-27 本轮写回源码）**：
  - Android App 域（`untrusted_app`/`untrusted_app_34`，`Seccomp: 2; Seccomp_filters: 1`）：外来 trap 兜底 `-ENOSYS`、`set_robust_list` 返回 0、`rt_sigprocmask` 转发后由 `rt_sigreturn` 恢复掩码；处理器加 `SA_NODEFER`，`gate6` 转发 syscall 被外层 App seccomp 再次 trap 时重入处理器并检测指令指针在 gate 区间内直接返回 `-ENOSYS`，修复嵌套 SIGSYS 不可捕获导致进程被杀（exit 159，实测 x86_64 App 域 `faccessat2`/`fchmodat2`）；根路径 `realpath` 规范化修复 `/data/user/0` 与 `/data/data` 别名导致 `getcwd` 泄漏宿主路径；新增逻辑 guest cwd 兜底。
  - 16KB 页口径：x86_64 Android 16 API36 AVD `zd16k`（`PAGE_SIZE=16384`）+ App 域 + 16KB-clean bionic 静态非 PIE guest `smoke16`/`exec16`（`p_align=0x4000`；`-static-pie` bionic guest 在该模拟器上原生即 SIGSEGV 已弃用）；`SMOKE16` 全部通过并经进程内 `execve` 输出 `EXEC16_OK`（exit 0），`TRUE` exit 0，4KB 静态 glibc busybox `ECHO` exit 159 作负对照（原生直接运行 `busybox echo` 为 SIGSEGV RC 139，不是 `zd_sv` 故障）。App 域 `linkat` 返回 `EACCES` 为 SELinux 拒绝 `untrusted_app` 对 `app_data_file` 建硬链（`run-as` 原生 `ln` 同样被拒）。
- **边界与未做**：仍为 C 可执行原型，未 Rust 化、未产出 `jniLibs`、未改 `libzd_proot.so`/APK/版本号；不恢复 guest 自带 `LD_PRELOAD`；旧映像不 unmap、未清理其他线程、未支持 `execveat`、未持久化 guest 信号掩码；x86_64 路径仅验证用；16KB 结论仅限 x86_64 模拟器 App 域 + bionic 静态 guest，不冒充 arm64 16KB 真机或标准 Debian 4KB 用户态在 16KB 可运行；arm64 4KB 的 4KB `p_align` ELF 整段映射在 16KB 宿主页上可能合并出 RWX 并集页。
- **合规**：第一方独立实现，仅依据 Linux UAPI/ABI 与公开 ELF/seccomp 机制编写；`smoke16.c` 为第一方测试 guest，仅链接 Android 系统 bionic，不随仓库分发；不含、不链接、不分发 PRoot/termux-proot/proot-rs/proot-distro 源码或二进制，不含 GPL/LGPL 组件；不使用 PRoot/Termux 名称或标识；`PROVENANCE.md` §1 已登记，`LICENSE` 的 `tools/**` 范围覆盖。
- **验证**：① arm64 4KB 真机 PGT-AN10 / Android 17（API 37，`AD3J023824001723`）App 域 `untrusted_app_34` + 完整 Debian 13.8 rootfs（解压约 800 MB）：最终 arm64 `libzd_sv.so`（24,872 B，SHA-256 `86119993a396b8641013317aed7de4fde2ad76aefad278d766204ef02270ac34`）跑通 TRUE/ECHO/BASH_C/BUSYBOX/SMOKE/SMOKE_FULL（apt 3.0.4、dpkg、Python 3.13.5、Node v26.15.1、npm 11.21.3、uv 0.14.0）及 APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV，全部 exit 0，输出 `ZD_SV_DEBIAN_SMOKE_OK` 与 `ZD_SV_FULL_ROOTFS_SMOKE_OK`。② x86_64 16KB 模拟器 App 域（`emulator-5554`，API 36，`PAGE_SIZE=16384`）：最终 x86_64 `libzd_sv.so`（27,240 B，SHA-256 `d7eca2b1e19dc3e33ffe2494cbca495249ed0c1ebc97d0cf737e061de1e96e0d`）SMOKE16 全 PASS 并 EXEC16_OK，exit 0。③ 门禁：`bash -n tools/zd-sv/build-proto.sh tools/zd-sv/smoke-full.sh`、`python tools/check-security-gates.py`、`python tools/check-purity-and-deps.py`、`git diff --check` 均通过。未 push、未更新 CI；早期 5 轮中位数基准读数保留在 `docs/ZD-SV-PROTOTYPE.md` 作方向参考，非本轮重新采样、非回归门禁。

### 6.49 远期脑暴备选：Rust 原生 Surface 渲染与终端第三条路（2026-12-27 登记，未立项，等 `zd_sv` 三关跑通再评估）

- **登记口径**：用户 2026-12-27 定：0.2.7 已稳定，终端这边不急于动生产；先等 `zd_sv` 在真机跑通完整 200MB rootfs（apt/Python/Node/uv）、App 进程域（无 `LD_PRELOAD`、Android seccomp 叠加）、16KB 页三关，并补齐 exec 旧映像 unmap、多线程 exec/线程清理、static/non-PIE ELF、原生 shebang 等尾巴后，再决定是否恢复折腾。本项仅记录头脑风暴，不改代码、不改版本、不排期、不影响发版。
- **要解决的问题**：当前 host 路径每块 4KB PTY 输出两次跨 JNI（`TerminalSession` 的 `SessionHostNative.read` → Kotlin 队列 → 主线程 `nativeAppend` 回 Rust `zd_vt`）；渲染侧 `TerminalView` 的 `TerminalTextPainter` 每帧在 Kotlin 侧逐行取快照、切 run、逐段 `drawText`；`TerminalBuffer` 已做整屏打包快照 + 行缓存。目标是少过桥，并把屏幕绘制从 Compose 逐格绘制里拿出来。
- **四条可组合路线**（均为可选实验，不是已定方案；参考公开思路但不引第三方 crate/源码）：
  - **D：Rust 原生 Surface 渲染器（最先想玩的）**。Compose 里只放 `AndroidView(SurfaceView)`；Surface 交 Rust，`zd_vt` 的网格/样式/调色板/脏行由 Rust renderer 直接画到 `ANativeWindow`（先软件 `lock/unlockAndPost`，后续再评估 EGL/Vulkan）。输入/IME/选区手柄/链接菜单/背景图 overlay 仍由 Compose 叠加；字形优先 Kotlin 生成一次图集交 Rust，ASCII 单字走快路径，CJK/emoji/组合字符按 run 级缓存兜底。JNI 只剩图集更新、输入、IME、选区与控制，逐帧屏幕数据不再过 JNI。参考 Alacritty/Ghostty 的「PTY/VT 内核线程 + 渲染线程/damage」分层。风险：主题背景图（SurfaceView 不透明洞/Z 序/透明 Surface/改由 Rust 画背景纹理）、字形回退、复杂文本、选区/无障碍、Surface 生命周期。**最小验证**：实验 Activity + SurfaceView，Rust 画 80×24 色块 + 光标；再接 ASCII 字形图集出字。不要先动 `TerminalTextPainter` 主路径。
  - **A：vPTY（用户态终端）**。guest 的 0/1/2 改用 `socketpair`；host Rust 跑用户态行规程（termios/canonical/raw/echo/行编辑/前台 pgid/本地回显直接进 `zd_vt`）；guest 侧自研 Rust bootstrap 正常 exec 一次，再装 SIGSYS 引擎（路径翻译 + userland exec），只 trap tty 相关 `ioctl`（`TCGETS/TCSETS/TIOCGWINSZ/TIOCSPGRP/...`），读写共享 termios/winsize/fg_pgid 页；`Ctrl-C`/`Ctrl-Z`/`SIGWINCH` 由 host 发给前台进程组。可参考 Motor OS/rmux「无内核 PTY」、Linux `n_tty` 用户态库行为、Keyix 结构化协议思路；行规程按行为自写最小实现，不引第三方 crate。不得把不可逆 seccomp 和 guest 崩点塞进 App 主进程，guest 必须是独立子进程。风险：`SIGTTIN/SIGTTOU/TOSTOP` 可能要额外 trap `read/write`，`/dev/tty`、`ttyname`、bash job control、vim/top/tmux 兼容；跑不通就退化成「内核 PTY 当作业控制壳 + 用户态行规程/回显」。**最小验证**：用 `zd_sv` 现有原型 + socketpair + 最小 ldisc 跑 `dash`/`busybox sh`，验 `test -t 0`、`stty -a`、`read`、echo、Ctrl-C。
  - **B：双通道终端（fd3 结构化语义通道）**。PTY 继续给传统程序；host 启动 guest 时多传一个 socketpair fd（如 fd 3、`ZD_TERM_FD=3`；`rust/pty` 的 `close_extra_fds()` 需受控放行，proot/userland-exec 链要透传），自研 CLI/agent/harness 把命令起止、stdout 块、进度、表格、diff、文件/图片引用、权限请求以 JSON/CBOR 帧写入；host Rust 读成结构化事件，Compose 画卡片/时间线，老程序输出照旧走 PTY→`zd_vt`，两路在 host 合流。OSC 133 相当于它的低配版。**成本最低、最容易先出效果**；最小验证是 guest 小工具写 fd3 帧、host 打印/画一张卡，不动 PTY/VT/JNI 主路径。
  - **C：独立 `:term` broker 进程**。PTY + `zd_vt` 屏幕真源搬出 UI 进程；UI 用 Binder/Unix socket attach，画面走 `memfd`/`ASharedMemory` 双缓冲 + `eventfd`/futex；UI 进程重建/崩溃后可重新 attach，多个 viewer（终端页、通知、命令时间线、未来 SSH/串口桥）共享同一会话。参考 tmux server 持 PTY + screen grid 供 client attach、systemd 263 实验性 `systemd-ptybrokerd` 独立持 PTY 支持重连；本仓 `rust/session/src/host.rs` 已持 PTY + OutputQueue，差 VT 与进程边界。风险：Android 进程组清理、FGS、fd 生命周期、共享内存权限。**最小验证**：先同进程内建 VT 验证功能，再起最小 `:term` 进程，杀 Activity 重建后重新 attach。
  - **横切：HH 神经元/树突/钙**。只坐非输入「门铃调度」层（输出洪峰合批、紧急事件立即唤醒、钙的迟滞/不应期/模式切换）；不参与输入、PTY/VT/渲染主路径。输入始终 JNI 直写 PTY，逐条、保序、不攒批、不进 ring、不等帧。
- **合流关系**：D 只换渲染后端；A 换 guest 运行时/vPTY；B 给自研程序加带外语义通道；C 换会话边界。四者正交、可分别验证，最终在 host 的 `zd_vt` 合流。`zd_sv` 原型（§6.48）落 Guest 侧，D 落 Host/UI 侧；过渡顺序可先「内核 PTY + `zd_sv` guest + 现有 `zd_vt` + D renderer」，再换 vPTY，最后按需要上 broker。届时先在独立实验分支/独立 Activity 玩，不直接影响生产终端路径。

### 6.50 zd_sv 后续路线落盘与第 1 步：可复现真机探针 + 非 PTY 并发 smoke（2026-12-27）

- **路线落盘**：新增 `docs/ZD-SV-ROADMAP.md`（问题清单 P0–P4 与五步路线）。用户口径：PTY 先不急、交互也先不急；第 1 步只做“可复现真机验证 + 非交互/非 PTY 并发 smoke”，第 2 步能力与安全边界、第 3 步性能复测与回归门禁、第 4 步 16KB 真机/rootfs 独立评估、第 5 步 Rust 化与生产接入（PTY/交互后置）。原型仍只在本地 `proto/zd-sv`，不碰 `main`/`v0.2.7`/生产 `.so`/APK/版本号，不 push。
- **第 1 步落仓**：`tools/zd-sv/probe/AndroidManifest.xml`、`tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`、`tools/zd-sv/probe/build-probe.sh`、`tools/zd-sv/probe/run-probe.sh`、`tools/zd-sv/smoke-mt.sh`；探针 APK 由脚本现编现签（`*.apk` 已被 `.gitignore` 忽略，不入仓）。同步 `docs/ZD-SV-PROTOTYPE.md`（§1/§2/§3.3/§5/残余风险）与 `PROVENANCE.md` 的 `tools/zd-sv/**` 清单。
- **验证**：`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 从 HEAD 构建探针与 `libzd_sv.so`（arm64 24,872 B，SHA-256 `86119993…0ac34`，x86_64 27,240 B，SHA-256 `d7eca2b1…6e0d`，均与 `0469a7c` 一致）、`adb install -r`、部署到 `com.example.zdsvprobe` 私有目录并触发 `MainActivity`；真机 PGT-AN10 / Android 17 API37 / arm64 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768` 下 `DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全部 exit 0，输出 `ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。`smoke-mt.sh` 含 8 个并行 shell 作业、8 线程并发文件操作（每线程 60 轮）与每线程 12 次 `fork+execv`（共 96 次并发 exec），输出 `MT_PY_OK threads=8`。
- **本轮发现（登记 P1，已于 §6.51 按 B 方案修复）**：App 域下 `python3` 的 `os.posix_spawn`/`subprocess.run`（vfork/`CLONE_VM` 路径）直接 SIGSYS exit 159（Bad system call）；对照 `os.fork+os.execv` 正常。`smoke-mt.sh` 当时暂用 `fork+execv` 并注释，后续 §6.51 已补回归。
- **范围/未跑**：PTY 与交互未做（用户明确先不急）；未扩 syscall、未改 `zd_sv.c` 行为；x86_64 16KB 分支只验证构建通过，本轮未重启模拟器重跑（16KB 结论仍沿用 §6.48/§3.2，库哈希未变）；门禁与提交结果：`bash -n`、`check-security-gates.py`、`check-purity-and-deps.py`、`git diff --check` 通过，提交到本地 `proto/zd-sv`（未 push）。

### 6.51 zd_sv P1 修复：`posix_spawn`/`vfork` 按 B 方案（2026-12-27，真机 App 域通过）

- **背景与决策**：§6.50 发现 `subprocess`/`posix_spawn` 在 App 域 SIGSYS exit 159；联网查证 Docker 23.0/containerd 的 `clone3 -> ENOSYS` 兼容、VineOS Userland 同类规则、glibc spawni 的 `CLONE_VFORK` 说明与 LWN clone3+seccomp 两条路分析后，用户确认按方案 B：`clone3` 返回 `ENOSYS` 让 glibc 回退 legacy clone，legacy `clone(CLONE_VFORK)`/`vfork` 在 trap 内模拟为私有 mm fork，并回传 exec 失败错误、处理 `POSIX_SPAWN_CLOSEFROM 3` 关闭 rootfd/bind fd。
- **实现**：`tools/zd-sv/zd_sv.c`：`__NR_clone3 -> -ENOSYS`；`__NR_clone` 且 flags 含 `CLONE_VFORK` 与 `__NR_vfork` 走 `emulate_vfork_clone`（gate 内 `clone(SIGCHLD,0)` 私有 mm fork，子进程信号帧 SP 改为 guest `child_stack`、x0=0，`child_stack==0` 保护）；`MAP_SHARED|MAP_ANONYMOUS` 共享页 + futex 同步：父进程在 fork 后等子进程进程内 exec 完成或退出，exec 成功写 1/wake/munmap，失败写负 errno/wake/munmap，父进程 wait4 回收并向 guest 返回该负错误（缺失命令恢复 `FileNotFoundError`），子进程未通知直接退出（waitid `WEXITED|WNOHANG|WNOWAIT`）时返回 pid；vfork 子进程生命周期内启用 `g_spawn_child`，`ensure_rootfd`/`ensure_bindfd` 在 match_bind/resolve_abs 及 execve 前重建被 closefrom 关闭的 fd（正常路径不加 fcntl 开销）；线程 clone 与普通 fork 放行；`set_saved_sp` 兼容 aarch64 与 x86_64；bind host 缓存扩为 512。
- **测试用例**：`tools/zd-sv/smoke-mt.sh` 新增默认 `subprocess.run`（`capture_output`）、`Popen(["/bin/sleep","1"])` 非阻塞断言 `<0.5s`、缺失命令 `FileNotFoundError` 回归；保留 8 shell 并行 + 8 线程 60 轮文件操作 + 96 次 `fork+execv`；移除旧的“不支持 posix_spawn”注释。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64 4KB，最终由仓库 `build-proto.sh` 构建的 arm64 `libzd_sv.so` 25,928 B（SHA-256 `5a01034935dd829274646612657d07fc948e989356b898da05f019718f4834bd`）在 App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）经 `ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 一键复验：`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全 exit 0，`MT_SPAWN_OK threads=8`、`MT_PY_OK threads=8`、`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。另在 `run-as` 域用 `t_b.py`/`t_b2.py` 覆盖 `os.posix_spawn`（空 file_actions / `CLOSEFROM 3` / `CLOSE 3`）、`subprocess` 默认/`capture_output`/`close_fds=False`、`Popen sleep 1` 异步、并发 Popen+subprocess、stdin/stdout/stderr 管道、非零 exit 7、cwd/env 覆盖、timeout kill、8 线程 16 次 spawn，均通过；早期 `smoke-debian`/`smoke-full`/`smoke-mt` 在 B 库下也全 RC=0。
- **x86_64**：最终 x86_64 `libzd_sv.so` 29,040 B（SHA-256 `514e88b7e7e760f89ef5f563a93ef5640fc729fc469db5ff75653d67094b0fe1`）NDK r27.2 编译通过；未在 x86_64 模拟器复跑本轮 B 用例，16KB 结论仍沿用 §6.48（库哈希变化但逻辑仅增 B，不冒充已复测）。
- **残余**：`clone3` 新特性/pidfd 不支持（统一 `ENOSYS` 回退）；vfork 子进程在 exec 前再 fork 的共享通知页继承边界；子进程未通知即退出时父进程返回 pid 由调用方 wait；不可执行文件返回 `ENOEXEC` 而非 `EACCES`（B 之前既有，本轮未改）；PTY/交互/性能/生产接入仍未做；原型仍在 `proto/zd-sv`，未 push、不碰 `main`/`v0.2.7`/生产 `.so`/APK/版本号。
- **门禁**：`bash -n tools/zd-sv/smoke-mt.sh`、`python3 tools/check-security-gates.py`、`python3 tools/check-purity-and-deps.py`、`git diff --check` 均通过（以提交前实跑为准）。

### 6.52 zd_sv 第 2 步“1+3”：execve 收尾、execveat 与畸形 ELF 回归（2026-12-27，真机 App 域通过）

- **范围**：`tools/zd-sv/zd_sv.c` 的 `execve` 收尾（旧映像/旧栈/guest 文件映射清理、多线程 exec 线程退出）、`execveat`、畸形 ELF 确定性回归与 App 域探针接入；仍只存在于本地 `proto/zd-sv`，不改生产 `.so`/APK/版本号、不 push。PTY/交互/性能/生产接入仍后置；`openat2`/Unix socket/`inotify`/`statfs` 与覆盖率驱动路径 fuzz 仍未做。
- **实现**：
  - `parse_elf_fd` + `map_parsed_elf` 两阶段解析/映射：校验 ELF 头/程序头/装载段/filesz<=memsz/offset 边界/2 次幂 p_align/entry 可执行/`PT_INTERP`/`PT_PHDR`/跨度上限（超限 `-ENOMEM`，其余畸形 `-ENOEXEC`）；`ET_EXEC` 用 `MAP_FIXED_NOREPLACE`，`ET_DYN` 随机映射。
  - unmap 前将 `guest_path`/argv/过滤后 envp 快照至 512KB 静态缓冲 `g_exec_arg_buf`，修复旧主映像被 munmap 后读取 argv 的 UAF；`ET_DYN` 主映像/解释器加双侧 `PROT_NONE` guard page，新栈加双侧 guard page，避免相邻匿名 VMA 合并后 Android 17 上 `mprotect(PROT_EXEC)` 间歇 `EACCES`；先映射 `ET_DYN` 与栈，再 unmap 旧 exec 区，随后按需映射 `ET_EXEC`；`unmap_guest_file_mappings` 清理旧 guest 文件映射；旧栈经 `zd_exec_success_trampoline` 延迟 munmap；`terminate_other_threads` 扫描 `/proc/self/task` 并以线程定向 SIGSYS 让其他线程执行单线程 `exit`；`ET_EXEC` unmap 后建图失败无法返回旧 guest 时走 `exit_group(127)`。
  - `execveat` 支持绝对/`AT_FDCWD` 相对/dirfd 相对/`AT_EMPTY_PATH`（普通 fd、`O_PATH` fd）/`AT_SYMLINK_NOFOLLOW`。
  - 修复新分支引入的 `vfork` 通知问题：exec 分支所有早期错误路径统一走 `exec_finish` 通知父进程；父进程 `waitid` 判断改为 `wi == 0 && si.si_pid == pid`，避免子进程退出后永久等待。
- **测试与探针**：新增 `tools/zd-sv/smoke-exec.sh`（10 个 execve/execveat 用例 + 19 个畸形 ELF 确定性用例 + shebang/bash `exec` builtin + ET_EXEC Python 自 exec 链 8 轮 + PIE bash 自 exec 链 8 轮 + 4 线程 exec 清理）；`probe/MainActivity.java` 增加 `SMOKE_EXEC` 段；`probe/run-probe.sh` 部署 `smoke-exec.sh` 并校验 `ZD_SV_EXEC_SMOKE_OK`；`PROVENANCE.md` 登记 `smoke-exec.sh`。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 35,960 B，SHA-256 `0712eb9edd6625a1aa12e8629ba72e810a0ab3ac8b3506f3529750a6af80c39f`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_APP_DOMAIN_PROBE_OK`；`SMOKE_EXEC` 数据：execveat/execve 10 项全 `EXEC_OK`，19 项畸形 ELF 全 `EXEC_OK`，`EXEC_TESTS_FAIL=0`，Python 自 exec 链 `rootfs_maps` 恒定 26（`total_maps` 173→203），bash PIE 自 exec 链完成，线程数 5→1。另在 `run-as` 域用最终库连跑 5 轮 `smoke-exec.sh` 全 `ZD_SV_EXEC_SMOKE_OK`，3 轮 `smoke-mt.sh` 全 `ZD_SV_MT_SMOKE_OK`（`MT_SPAWN_OK threads=8`、`MT_PY_OK threads=8`）。
- **x86_64**：最终 `libzd_sv.so` 39,808 B，SHA-256 `98c7a567d648e261e8e3f2f9a00002fbdcaa4edd477c016ee91b3b9d64855366`，NDK r27.2 编译通过；未在 x86_64 模拟器复跑本轮新用例。
- **残余**：19 个畸形 ELF 是确定性回归不是覆盖率驱动 fuzz；未做路径逃逸/长路径/符号链接环 fuzz；guest 匿名 mmap 未回收，自 exec 时 `total_maps` 每轮约 +2~5（`rootfs_maps` 稳定）；`ET_EXEC` 旧映像 unmap 后建图失败走 `exit_group(127)`；`AT_EMPTY_PATH` 对 unlinked fd 不保证；`/proc/self/task` 异常时线程清理返回错误；`openat2`/Unix socket/`inotify`/`statfs` 未覆盖；`clone3` 新特性/pidfd 仍 `ENOSYS`；x86_64 仅编译。
- **门禁**：`bash -n tools/zd-sv/smoke-exec.sh tools/zd-sv/smoke-mt.sh tools/zd-sv/probe/run-probe.sh tools/zd-sv/probe/build-probe.sh tools/zd-sv/build-proto.sh`、`python3 tools/check-security-gates.py`、`python3 tools/check-purity-and-deps.py`、`git diff --check` 均通过。

### 6.53 zd_sv 第 2 步 2A/2B：真实安装采样、syscall 缺口与硬链兜底（2026-12-27，真机 App 域通过）

- **范围**：`tools/zd-sv/zd_sv.c`（`openat2`、`statfs`、`inotify_add_watch`、AF_UNIX 绝对路径、启动 cwd 锚定、SELinux 硬链复制兜底）、新增 `tools/zd-sv/smoke-gaps.sh` 与 `tools/zd-sv/smoke-install.sh`、探针接入与 `PROVENANCE.md` 登记；仍只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **基线采样**（run-as 域人工探测，定位用）：`df /`、`os.statvfs("/")` 返回宿主 `/`（1,014,179 blocks、可用 0）；`openat2` 未 trap，绝对路径读到宿主 `/data/user/0/.../files/libzd_sv.so`；`inotify_add_watch` 与 AF_UNIX 绝对路径 `bind` 在宿主 `/tmp` 被拒；`linkat` 返回 `EACCES`，`dpkg --instdir=... -i` 报 `error creating new backup file '/tmp/.../status-old': Permission denied`。Node `fs.statfsSync('/')` 基线错误；`npm install --offline`、`uv venv --offline`、`apt-get check`/`apt-get -s install bash` 基线可通过。`python3 -m venv` 失败确认为 rootfs 缺 `/usr/lib/python3.13/venv/scripts/common/Activate.ps1`（镜像缺文件，未纳入回归）。
- **实现**：
  - 新增 `resolve_abs_ex(..., reject_symlinks)`（`resolve_abs` 作 wrapper）、`fd_to_host_path`、`resolve_abs_host_path`、`struct zd_open_how`、`translate_unix_sockaddr`、`rewrite_unix_sockname`、`copy_link_fallback`；`zdsv_init` 在宿主 cwd 不在 rootfs 时 `fchdir(g_rootfd)` 并令逻辑 cwd 为 `/`。
  - 新增 trap 至 32 项：`openat2`、`statfs`、`inotify_add_watch`、`bind`、`connect`、`getsockname`、`getpeername`；BPF `filter[80]→[128]`、`trap_jeq[32]→[48]`。
  - `openat2` 绝对路径按 rootfs 预解析后带原 `open_how`/size 调内核；`RESOLVE_BENEATH`+绝对路径返回 `EXDEV`；支持 `O_NOFOLLOW` 与 `RESOLVE_NO_SYMLINKS`（中间/最终 symlink 拒绝→`ELOOP`）；相对路径透传。
  - `statfs` 绝对路径经 `resolve_abs_host_path` 翻译；`inotify_add_watch` 绝对路径翻译并遵循 `IN_DONT_FOLLOW`；AF_UNIX 仅绝对 pathname `bind`（不 follow）/`connect`（follow）翻译，相对/abstract/非 UNIX 透传；`getsockname`/`getpeername` 回写 rootfs 前缀为 guest 路径。
  - `linkat` 在 `EACCES`/`EPERM` 时 `copy_link_fallback`：普通文件复制内容并 `fchmodat` 保留 mode，目标 `O_EXCL` 保持 `EEXIST`；源 symlink 用 `readlinkat`+`symlinkat` 重建；特殊文件返回 `EPERM`；不保留 owner/xattr/timestamps/inode/link count，`AT_EMPTY_PATH`/`EXDEV` 不走兜底。
- **测试与探针**：`smoke-gaps.sh` 16 项断言（启动相对 cwd、statfs 根/tmp/guest 文件同文件系统且可用空间 >0、openat2 绝对/`..`/拒绝宿主路径/`RESOLVE_BENEATH`→`EXDEV`/symlink follow/`RESOLVE_NO_SYMLINKS`→`ELOOP`、inotify guest 事件、AF_UNIX 绝对/相对 bind+connect + `getsockname` 回写、硬链复制/`EEXIST`/symlink 兜底）；`smoke-install.sh` 覆盖 dpkg 本地包构建+`--instdir` 安装、硬链条目 `.deb` 解包、npm 本地离线安装、uv 离线 venv 与执行、Python tempfile+`shutil.disk_usage`、Node `fs.statfsSync`、`apt-get check`+`-s install bash`；`probe/MainActivity.java` 新增 `SMOKE_GAPS`/`SMOKE_INSTALL`，`probe/run-probe.sh` 部署两脚本并校验两个新 marker；`PROVENANCE.md` 登记两脚本。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 40,832 B，SHA-256 `ea22079db6df815e029c209b72ed48ef6e0b89f04f1dc04e4b40c32c35613a86`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`DIAG`/`TRUE`/`ECHO`/`BASH_C`/`BUSYBOX`/`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全 exit 0，`ZD_SV_GAPS_SMOKE_OK`、`ZD_SV_INSTALL_SMOKE_OK`、`ZD_SV_DEBIAN_SMOKE_OK`、`ZD_SV_FULL_ROOTFS_SMOKE_OK`、`ZD_SV_MT_SMOKE_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；`SMOKE_GAPS` 16 项全 `GAP_OK`；`SMOKE_INSTALL` 输出 `DPKG_INSTALL_OK`、`DPKG_HARDLINK_EXTRACT_OK`、`NPM_INSTALL_OK 42`、`UV_VENV_OK`、`PYTHON_TMP_DISK_OK`、`NODE_STATFS_OK`、`APT_SIM_OK`。修复后手工探针：cwd 相对写成功；statfs `/`、`/tmp`、`/etc/debian_version` 均 `58,145,792 blocks`；openat2 `/etc/debian_version` 读 `13.8`、宿主 `/system/build.prop` `ENOENT`；Unix 绝对 socket `getsockname` 返回 `/tmp/zd_sv_gap_sock`。
- **x86_64**：最终 `libzd_sv.so` 43,576 B，SHA-256 `74d8b33ee863cf5e9ca8dd3098a5804b075e4c7e907bd63d9a6e40ea751982b4`，NDK r27.2 编译通过；未在 x86_64 模拟器复跑本轮新用例。
- **残余**：相对路径 `..` 越过 rootfs 根的钳制仍未硬化；`/proc`、`/sys` 仍为宿主只读 bind 暴露（`/proc/self/attr/current` 为 App 域、`/proc/self/exe` 指向宿主 launcher、`/proc/self/maps` 混合宿主与进程内 guest 映像），本轮仅登记边界；硬链兜底为复制语义，不保留 inode/link count/xattrs/时间戳，特殊文件 `EPERM`，`AT_EMPTY_PATH`/`EXDEV` 不兜底；AF_UNIX `sendto`/`sendmsg` 目标地址未翻译，宿主 `sun_path` 108 字节限制可能令深层 guest socket `ENAMETOOLONG`；`openat2` 未完整模拟跨挂载/魔链 resolve 语义；`postinst` 脚本执行、网络 apt/npm/uv 安装未验证（App 域无 INTERNET 权限，全部离线）；覆盖率驱动路径/长路径/符号链接环 fuzz 与 guest 匿名映射跨 exec 回收仍属 2C 待做。
- **门禁**：`bash -n tools/zd-sv/smoke-gaps.sh tools/zd-sv/smoke-install.sh tools/zd-sv/smoke-exec.sh tools/zd-sv/smoke-mt.sh tools/zd-sv/probe/run-probe.sh tools/zd-sv/probe/build-probe.sh tools/zd-sv/build-proto.sh`、`python3 tools/check-security-gates.py`、`python3 tools/check-purity-and-deps.py`、`git diff --check` 均通过。

### 6.54 zd_sv 第 2 步 2C-1：相对路径越根钳制、fchdir trap 与路径边界回归（2026-12-27，真机 App 域通过）

- **范围**：`tools/zd-sv/zd_sv.c`（相对路径/dirfd 统一 guest 解析与根钳制、`fchdir` trap、getcwd/反查共用根/bind 映射）、新增 `tools/zd-sv/smoke-paths.sh`、探针 `SMOKE_PATHS` 接入与 `PROVENANCE.md` 登记；仍只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **问题**：2A 仅将启动宿主 cwd 锚定到 rootfs；相对路径 syscall（`openat(AT_FDCWD, "../../...")`、dirfd 相对、相对 `chdir`/`fchdir`、相对 `statfs`/`inotify`/AF_UNIX）仍交给内核按宿主 cwd 解析，`..` 可越过 rootfs 根命中宿主文件；`fchdir` 未 trap 时 guest cwd 与 `g_guest_cwd` 也会失步。
- **实现**：
  - 新增 `host_path_to_guest`、`cwd_to_guest_base`、`guest_abs_for_at`、`resolve_at_ex`、`resolve_at_host_path`；所有带路径 trap syscall 把绝对/相对路径统一转为 guest 绝对路径后走 `resolve_abs_ex`，逐组件解析 symlink 并在 rootfs/bind 根钳制 `..`，相对路径不再透传内核。
  - `fchdir` 加入 trap（总 trap 33 项；BPF `filter[128]`/`trap_jeq[48]` 不变）：fd 须在 rootfs/bind 内（否则 `-EXDEV`，已关闭 `-EBADF`），成功后同步 `g_guest_cwd`；`chdir` 同样钳制并同步。
  - `getcwd` 处理与 `fd_to_guest_path` 共用根/bind 映射；宿主 cwd 不在 guest 内时回退逻辑 guest cwd，不泄漏宿主路径；`getcwd` 被外层 seccomp 拒绝时仍走逻辑 cwd。
  - `AT_EMPTY_PATH` 的 fd 操作（`newfstatat`/`statx`/`faccessat2`/`fchmodat2`/`fchownat`/`utimensat`/`linkat` 空 oldpath）直接走 fd；`linkat` 空 oldpath 不走复制兜底。
  - 相对 AF_UNIX pathname 解析为宿主路径后 bind/connect，`getsockname`/`getpeername` 回写绝对 guest 路径；`statfs`/`inotify_add_watch`/`openat2` 相对路径同走新解析，`openat2` 相对 `RESOLVE_NO_SYMLINKS` 仍拒绝 symlink。
- **新增回归**：`tools/zd-sv/smoke-paths.sh`（34 项 `PATH_OK`）：AT_FDCWD 多级 `..` 读/写/建目录/rename/symlink/link/chmod/unlink；多级 `..` + `system/build.prop` 宿主路径全部拒绝；dirfd 多级 `..`、stat、readlink、无效 fd `EBADF`；`chdir`/`fchdir` 钳制与 guest cwd 同步；symlink + `..` 按目标父目录解析；相对 `statfs`/`inotify_add_watch`/`openat2`/AF_UNIX bind+connect；长路径、符号链接环、`RESOLVE_NO_SYMLINKS` 相对 openat2。接入 `probe/MainActivity.java` 的 `SMOKE_PATHS` 与 `probe/run-probe.sh` 部署/标记校验，`PROVENANCE.md` 登记。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 42,504 B，SHA-256 `8fc204ad5d1a7851d921261c7076b2b9b8356b998c4b98301786e99953f1f4e2`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`SMOKE_PATHS_EXIT=0`、34 项 `PATH_OK`、`ZD_SV_PATHS_SMOKE_OK`；既有 `SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`APT`/`DPKG`/`PYTHON`/`NODE`/`NPM`/`PY_SCRIPT`/`UV` 全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。探针 APK 21,042 B，SHA-256 `1e7d1284f297506bf6131861aecc9bab4d9b50efb44d6a61e91bee6eedb00320`（仅测试包，不入仓）。
- **x86_64**：最终 `libzd_sv.so` 45,104 B，SHA-256 `9232172ea8ae940fcac888af391f2875d9774e5e9742d8ce7bbb28b08ebf66f8`，仅编译通过，未在 x86_64 模拟器复跑。
- **残余**：相对 `openat2` 的 `RESOLVE_BENEATH` 仅按 rootfs/bind 边界钳制（不按起始 dirfd 边界拒绝上跳）；dirfd 通过 `/proc/self/fd` 反查路径，目录 rename 后可能映射不准、unlink 后返回 `EXDEV` 失败收敛；相对 AF_UNIX `getsockname` 返回绝对 guest 路径；`smoke-paths.sh` 是确定性用例，不等于覆盖率驱动 fuzz 完备；guest 匿名映射跨 exec 回收与 `/proc`/`/sys` 暴露面收敛仍在 2C 待做。
- **门禁**：`bash -n tools/zd-sv/smoke-paths.sh tools/zd-sv/smoke-gaps.sh tools/zd-sv/smoke-install.sh tools/zd-sv/smoke-exec.sh tools/zd-sv/smoke-mt.sh tools/zd-sv/probe/run-probe.sh tools/zd-sv/probe/build-probe.sh tools/zd-sv/build-proto.sh`、`python3 tools/check-security-gates.py`、`python3 tools/check-purity-and-deps.py`、`git diff --check` 均通过。

### 6.55 zd_sv 第 2 步 2C-2：guest 匿名映射跨 exec 回收与映射稳定性回归（2026-12-27，真机 App 域通过）

- **范围**：`tools/zd-sv/zd_sv.c`（宿主 mapping 基线快照、keep-set 保护、guest 匿名映射回收与 `brk` 复位）、`tools/zd-sv/smoke-exec.sh`（自 exec 链匿名 mmap 压力与 maps/VmSize 稳定性断言）；仍只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **问题**：此前仅清理旧 guest ELF 映像、rootfs 文件映射与旧主栈；guest 动态分配的匿名映射（heap 扩展、libc bss、malloc/mmap、线程栈）跨 exec 持续残留，连续自 exec 时 `/proc/self/maps` 总映射数逐轮增长。
- **实现**：
  - 新增 `/proc/self/maps` 扫描辅助 `scan_self_maps`、`maps_line_range`、`find_mapping_containing`、`current_thread_pointer`；`snapshot_base_maps` 在 `zdsv_init` 与首次真正 exec 前（`!old_was_mapped`）快照宿主全部 mapping（`g_base_maps`，上限 512 项）与 `g_base_brk`，后续轮次及 fork 子进程复用。
  - `do_execve_fd` 在 `unmap_exec_regions`、`unmap_guest_file_mappings` 之后，如 `old_was_mapped` 构造 keep-set（上限 8 项）：新 main/interp 映射、新栈、旧 guest 主栈、vfork 通知页（active 时）、调用线程当前栈（栈上局部变量地址反查 maps）、调用线程 TLS（aarch64 `tpidr_el0` / x86_64 `fs:0` 反查 maps），再调用 `reclaim_guest_anon_mappings`。
  - 回收逻辑：`brk(0) > g_base_brk` 时先 `brk(g_base_brk)` 收缩 guest heap；循环扫描 `/proc/self/maps`（上限 2048 次），仅 `munmap` 无 pathname 或 `[anon:*]` 且不与基线/keep-set 重叠的映射；`[heap]` 只走 brk 复位，`[stack]`/`[vdso]`/`[vvar]`/`[sigpage]` 等命名映射不回收；基线快照缺失或溢出（>512 项）时 fail-closed 不回收任何映射。
  - 失败定位与修复：首次真机全量探针出现 `SMOKE_MT` 失败（8 线程并发 fork+exec 子进程 SIGSEGV，raw status=11）与 `SMOKE_INSTALL` 失败（`uv venv` 报无法检测 glibc/musl 版本）；定位为回收误 unmap 调用线程自身匿名栈/TLS（worker 线程栈/TLS 与主线程 TLS 均不在宿主基线），将当前线程栈/TLS 加入 keep-set 后两项恢复通过。
- **新增回归**（`smoke-exec.sh`）：
  - Python 自 exec 链每轮 exec 前以 libc `mmap(NULL, 1MiB, PROT_RW, MAP_PRIVATE|MAP_ANONYMOUS)` 分配 4 个 1 MiB 真匿名映射并 touch 首 4KB（CPython `mmap.mmap(-1, ...)` 在当前环境落为 `/dev/zero (deleted)` 文件型映射，不适用），每轮输出 `total_maps`/`rootfs_maps`/`anon_maps`/`vmsize_kb`；断言 `rootfs_maps` 唯一、`total_maps`/`anon_maps` spread ≤4、`vmsize_kb` spread ≤12288 KB。
  - PIE bash 自 exec 链每轮统计 `/proc/self/maps` 行数 `maps=`，断言 spread ≤4；修正 `rootfs_maps` awk 解析以兼容新增字段。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 46,016 B，SHA-256 `689f789c033870c2c80c4b4428f3ad55c93aff7f6cd76be8dae4f599ba4b4c9a`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`EXEC_CHAIN total_maps 174~175`（spread=1）、`anon_maps 90~91`（spread=1）、`rootfs_maps=0` 恒定、`vmsize_kb` spread=92 KB、`BASH_CHAIN maps=153`（spread=1）、`EXEC_MT_BEFORE=5`/`EXEC_MT_AFTER=1`、`SMOKE_MT_EXIT=0`（`MT_SPAWN_OK`/`MT_PY_OK`/`ZD_SV_MT_SMOKE_OK`）、`SMOKE_INSTALL_EXIT=0`（`UV_VENV_OK`/`ZD_SV_INSTALL_SMOKE_OK`），`SMOKE`/`SMOKE_FULL`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_PATHS` 及 APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。探针 APK 21,042 B，SHA-256 `e98a7c90be763025c014db0f2c7948e8e9ca04e672a1c26cb669aa5c26385419`（仅测试包，不入仓）。
- **x86_64**：最终 `libzd_sv.so` 48,840 B，SHA-256 `c36f4ac2b0906f8767b57e806df2904e14d6250267a0c8214dc485963dcc6da1`，仅 NDK 编译通过，未在 x86_64 模拟器复跑。
- **残余**：仅回收无名/`[anon:*]` 映射，`/dev/zero (deleted)`/memfd/bind 文件型映射不回收；当前线程栈/TLS 保护使上一代 TLS 与非主线程栈延迟到下一次 exec 回收（恒定小偏移，不逐轮增长）；基线快照上限 512 项、溢出 fail-closed；未写 syscall/开销计数；覆盖率驱动路径 fuzz、`/proc`/`/sys` 边界收敛、`postinst`/联网安装仍未做。
- **门禁**：`bash -n tools/zd-sv/smoke-exec.sh tools/zd-sv/smoke-mt.sh tools/zd-sv/smoke-install.sh`、`git diff --check`、`python3 tools/check-security-gates.py`、`python3 tools/check-purity-and-deps.py` 均通过。

### 6.56 zd_sv 第 2 步 2C 收尾：路径逃逸 fuzz、漏 trap 加固与覆盖率驱动回归（2026-12-27，真机 App 域通过）

- **范围**：`tools/zd-sv/zd_sv.c`（新增 14 项 trap 与翻译/拦截）、新增 `tools/zd-sv/smoke-pathfuzz.sh`、探针 `SMOKE_PATHFUZZ` 与宿主哨兵读写校验、`probe/run-probe.sh` 部署/标记、`PROVENANCE.md` 登记、文档更新；仍只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **基线探测发现（真机 App 域 run-as 域，先在 rootfs 外准备 `files/host_outside_sentinel`）**：
  - `truncate` 未 trap：guest `os.truncate("../host_outside_sentinel", 0)` 成功把宿主哨兵截成 0 字节。
  - xattr 路径族未 trap：`setxattr("../host_outside_sentinel", "user.zdtest", "ESCAPE")` 成功，`getxattr` 读回 `ESCAPE`。
  - AF_UNIX `sendto`/`sendmsg`/`sendmmsg` 目标地址未翻译：对宿主哨兵路径发送返回 `ECONNREFUSED(111)` 而非 `ENOENT`，说明内核解析到了宿主路径。
  - `open_tree(428)` 在 App 域可用且返回 O_PATH fd 指向任意外部路径（`../host_outside_sentinel`、`..`、`/` 均可拿到，`/proc/self/fd/N` 显示宿主路径）；`io_uring_setup(425)` 返回 fd，构成绕过 seccomp 路径翻译的入口。
- **修复（trap 33→47；`trap_jeq` 48→64）**：
  - `zd_sv.c` 补 `__NR_open_tree 428`/`__NR_io_uring_setup 425` 兜底宏与 64 位 `zd_msghdr`/`zd_mmsghdr` 布局。
  - `sendto`：目标地址为 AF_UNIX pathname 时 `translate_unix_sockaddr(..., follow=1)` 到栈上 `sockaddr_un` 再转发；其他地址透传；翻译错误返回负 errno。`sendmsg`：拷贝消息头、翻译 `msg_name` 后转发本地副本。`sendmmsg`：`vlen==0` 或 >1024 原样转发；先扫描数组，无需翻译则原样转发；否则逐条 `__NR_sendmsg` 发送并回写 `msg_len`、保留部分成功计数。
  - 新增 path-only 分支：`truncate` 与 8 个 xattr 路径族（`setxattr`/`lsetxattr`/`getxattr`/`lgetxattr`/`listxattr`/`llistxattr`/`removexattr`/`lremovexattr`）经 `resolve_at_host_path(AT_FDCWD, path, follow, ...)` 解析后再转发；`truncate` 与 xattr 非 `l*` 用 `follow=1`，`l*` 用 `follow=0`。
  - `open_tree`、`io_uring_setup` 直接返回 `-ENOSYS`。
  - 头部注释同步 47 项 trap 与新增语义。
- **新增回归**（`tools/zd-sv/smoke-pathfuzz.sh`，固定种子/轮次）：
  - 宿主侧由探针写入 `files/zd_sv_escape_guard`（内容 `ZD_SV_HOST_GUARD\n`）；`SMOKE_PATHFUZZ` 结束后读回比对，篡改/删除即写 `PATHFUZZ_GUARD_TAMPERED=1` 并计入失败。
  - 固定种子 `ZD_SV_FUZZ_SEED=1515803734`（`0x5A445356`）、`ZD_SV_FUZZ_ROUNDS=420`、`MIN_CELLS=300`；guest 侧创建 `/tmp/zd_sv_pf_<pid>` 夹具（真实文件/目录、相对/绝对宿主目标/`/proc/self/root` 魔链/`sym3/esc_dir` 越界目标 symlink、符号链接环、长路径）。
  - 214 项确定性逃逸断言：4 cwd ×（`open/stat/readlink/statfs/openat2/faccessat2/truncate/8 xattr/sendto/sendmsg/sendmmsg`）+ 7 条绝对/符号链接/魔链/根链接路径 × 路径 API + 8 个 dirfd（`/`、`/tmp`、probe、real、link_in_rel、`/proc`、`/sys`、`/dev`）× 路径 API + `open_tree`（绝对/相对）与 `io_uring_setup` 必须 `ENOSYS`；guest 正常 `truncate`/`setxattr`/`getxattr`/`removexattr` 断言；l* xattr 对“最终组件是 guest symlink”场景跳过（只测试中间 symlink 逃逸或缺失最终组件），避免把对 guest symlink 自身的合法操作误判为逃逸。
  - 覆盖单元 `(api, 基址, 路径形状, 结果)`；种子覆盖关键轴，420 轮确定性变异（追加/替换组件、多级 `..`、`//`、尾斜杠、类型切换）仅保留产生新单元的语料；断言关键 API/形状/结果全覆盖、单元数 ≥300、novelty >0；输出 `PATHFUZZ_SEED/ROUNDS/CASES/CORPUS/COV_CELLS/COV_NOVEL/ESCAPE_CHECKS`。真机读数 `PATHFUZZ_CASES=1040`、`PATHFUZZ_CORPUS=255`、`PATHFUZZ_COV_CELLS=580`、`PATHFUZZ_COV_NOVEL=165`、`PATHFUZZ_ESCAPE_CHECKS=214`，连续两次运行结果一致。
  - 首次真机草稿暴露出 oracle 问题（l* xattr 在最终 symlink 夹具上成功/`EPERM`、`ENODATA` 属正常；脚本 `record_cell="none"` 被当作真值导致 novelty 误计为 0），均已修正后复跑通过。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 47,160 B，SHA-256 `b63319f7e546a2e0dbe15b1b4106a66a7cdbbeaf7d5a432f090c436739a7cc0c`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`SMOKE_PATHFUZZ_EXIT=0`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`PATHFUZZ_ESCAPE_MATRIX_OK=1`、`PATHFUZZ_BLOCKERS_OK=1`、`PATHFUZZ_GUEST_OPS_OK=1`，既有 `SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`，宿主哨兵比对无 `PATHFUZZ_GUARD_TAMPERED`/`PATHFUZZ_GUARD_CHECK_ERR`。探针 APK 21,042 B，SHA-256 `03359dc0f78367f83442cfe4ea9460fc88ad1301be9734bd687229fdc22e6abd`（仅测试包，不入仓）。
- **x86_64（2C 收尾当时快照）**：当时最终 `libzd_sv.so` 50,576 B，SHA-256 `84b46792fa2124710ab55e14065caa976927460c061e21a3d6d002b78b091c23`，NDK r27.2 编译通过；当时未在 x86_64 模拟器复跑本轮新用例（后续 x86_64 自 §6.60 起仅保留编译检查，当前见 §6.61）。
- **残余（2C 收尾当时快照；后续见 §6.57、§6.59、§6.60、§6.61）**：`recvfrom`/`recvmsg`/`accept` 返回的 peer sockaddr 尚未回写 guest 路径；`sendmmsg` 需翻译地址时逐条转 `sendmsg`，部分失败/并发语义与内核原生批处理可能有细微差异；`open_tree`/`io_uring_setup` 统一 `ENOSYS`，未验证确实依赖它们的 guest 工具（当前完整 Debian 工具链 smoke 未受影响）；覆盖 fuzz 为特征空间覆盖（API×基址×路径形状×结果），非编译器插桩代码覆盖率；`/proc`、`/sys` 暴露面已在 §6.57 收敛（残余自视图限制见该节）；`openat2` 相对 `RESOLVE_BENEATH` 精确 dirfd 边界、dirfd 反查 rename/unlink 失真仍在；`postinst`/联网安装未验；未做 syscall 计数与性能基准（第 3 步；后续 §6.58 已补统计与旧代码基线，当前 `ec12e73` 新基线待 review 收口后重跑）。
- **门禁**：`bash -n tools/zd-sv/smoke-pathfuzz.sh tools/zd-sv/probe/run-probe.sh`、`git diff --check`、`python3 tools/check-security-gates.py`、`python3 tools/check-purity-and-deps.py` 均通过（见本轮交付记录）。

### 6.57 zd_sv 第 2 步 2C-3：`/proc`/`/sys` 暴露面实测评估与只读收敛（2026-12-27，真机 App 域通过）

- **范围**：`tools/zd-sv/zd_sv.c`（bind 类型与最终目标白名单、只读出参标记、写类 syscall 与 chdir/fchdir 拒绝）、新增 `tools/zd-sv/smoke-policy.sh`、探针 `SMOKE_POLICY` 与 `run-probe.sh` 部署/标记校验、`PROVENANCE.md` 加 `smoke-policy.sh`、`ZD-SV-PROTOTYPE.md`/`ZD-SV-ROADMAP.md` 更新；仍在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **基线实测（真机 runas 域 + App 域复测）**：
  - `/proc` 目录可列出 959 项（含大量宿主 pid）；`/proc/self/mounts`、`/proc/mounts` 泄漏宿主挂载表；`/proc/self/maps`（160 行）泄漏宿主 launcher/rootfs 库路径；`/proc/self/exe`、`/proc/self/cwd` 泄漏宿主绝对路径；`/proc/self/cmdline` 暴露宿主 launcher argv。
  - 写入面：runas 域 `/proc/self/comm`、`/proc/self/oom_score_adj` 可 `O_WRONLY` 打开成功；`/proc/version` 在 runas 域 EACCES；`/sys/devices/system/cpu/online` 可读（`0-7`），`/sys/kernel/*`、`/sys/class/net/lo/address` 不可读，`/sys` 目录列 EACCES。
  - `/proc/uptime` 在 App 域即使放行也返回宿主 EACCES 且无必要，未纳入白名单。
- **修复**：
  - `bind_ent` 增加 `kind`（`ZD_BIND_NORMAL`/`PROC`/`SYS`）；`resolve_abs_ex` 跟踪当前 bind 并在解析完成后调用 `policy_check_resolved` 校验最终宿主路径；`/proc` 仅允许 `/proc/self`、`/proc/thread-self`、动态自身 pid（`zgetpid()` 走 `gate6(getpid)`，兼容 fork 后 pid 变化）及其子项，静态文件仅 `cpuinfo`/`meminfo`/`stat`/`loadavg`；自身 pid 子项任一层级命中 `exe`/`mounts`/`mountinfo`/`mountstats`/`smaps`/`smaps_rollup`/`numa_maps`/`pagemap`/`mem`/`map_files` 一律 `ENOENT`；`/sys` 仅放 `devices/system/cpu/online|present|possible`，其余及目录枚举 `ENOENT`。
  - 只读强化：`resolve_at_ex`/`resolve_at`/`resolve_at_host_path`/`resolve_abs_host_path` 增加可选 `int *out_ro`，向各 syscall 传递“目标位于受保护 bind”标记；写 flags `openat`/`openat2`、`truncate`、写类 xattr、`unlinkat`/`mkdirat`/`mknodat`/`fchmodat*`/`fchownat`/`utimensat`/`symlinkat`/`renameat*`/`linkat` 返回 `EACCES`；`chdir` 进入受保护 bind 返回 `EACCES`，`fchdir` 按 `fd_to_guest_path` 判定 guest `/proc`/`/sys` 后拒绝。
  - 关键踩坑：最初用 `_Thread_local` 标记只读状态，导致 SIGSYS 处理器内多线程 guest（Python 多线程文件/fork、npm）出现 SIGSEGV，旧库对照正常；改 `initial-exec` TLS 仍崩溃；最终彻底移除 TLS，改为显式出参后问题消失。经验：不要在 SIGSYS handler 里使用 TLS/共享全局状态。
- **新增回归**（`tools/zd-sv/smoke-policy.sh`，探针 `SMOKE_POLICY`）：50 项断言（`POLICY_CHECKS=50`），覆盖 `/proc` 根与其他 pid 拒绝、自身 `status`/`maps`/`comm`/`task`/`cpuinfo`/`meminfo` 可读、`/proc/self/root/etc/debian_version` 仍落到 guest root、`/proc/self/fd/N` readlink 可用、自身 pid 隐藏 mounts/mountinfo/mountstats/smaps/smaps_rollup/numa_maps/pagemap/mem/exe/version/uptime、写打开与截断/unlink/mkdir/rename/symlink/chmod/xattr 拒绝、`openat2` 读允许写拒绝、`chdir`/`fchdir` 拒绝、`/sys` 根与 kernel/class 隐藏、`/sys/devices/system/cpu/online` 可读不可写；输出 `ZD_SV_POLICY_SMOKE_OK`。
- **真机全量验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。最终 arm64 `libzd_sv.so` 51,440 B，SHA-256 `f00924edb084dc51352bd2787559fcb9eb24394a804286e0224705c3815f6c05`；`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/probe/run-probe.sh` 全量通过：`SMOKE_POLICY_EXIT=0`、`POLICY_CHECKS=50`、`ZD_SV_POLICY_SMOKE_OK`，既有 `SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/`SMOKE_PATHFUZZ`/APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。因 `/proc`、`/sys` 根 dirfd 被策略拒绝，pathfuzz 按既有 `except OSError: pass` 跳过这两类基址，读数由 1040/255/580/165/214 变为 `PATHFUZZ_CASES=948`、`PATHFUZZ_CORPUS=240`、`PATHFUZZ_COV_CELLS=496`、`PATHFUZZ_COV_NOVEL=140`、`PATHFUZZ_ESCAPE_CHECKS=209`，`PATHFUZZ_ESCAPE_MATRIX_OK=1`、`PATHFUZZ_BLOCKERS_OK=1`、`PATHFUZZ_GUEST_OPS_OK=1` 仍全过。探针 APK 21,042 B，SHA-256 `f767a0e6379aa410d5d4c1e7729a72c3bdbbed1d7ff9c6a6e76daad1858e2cc9`（仅测试包，不入仓）。
- **x86_64（2C-3 当时快照）**：当时最终 `libzd_sv.so` 55,080 B，SHA-256 `85e2037edb70ee99db67c0c6aa9b69d3f9ace715e98063c99a9feba3e0e12d96`，NDK r27.2 编译通过；当时未在 x86_64 模拟器复跑本轮新用例。后续 §6.60/§6.61 已改为非 aarch64 初始化 fail-closed，当前只保留 NDK 编译检查（5,840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`，不用于运行），不再补跑模拟器用例。
- **残余与未做（2C-3 当时快照；当前见 §6.61）**：当时 `/proc/self/maps`、`cmdline`、`environ`、`/proc/self/fd/*`、`/proc/self/status` 等自身视图仍共享宿主 procfs；后续 §6.60 已拒绝 `cmdline`/`environ`/`cwd`/`auxv`/`fdinfo`，§6.61 已过滤 `/proc/self/fd` 中 `>=900` 的内部 fd 目录项，当前仍剩 `maps`、`status`/`comm`/`task`/`root`、`attr/current` 与 guest `/proc/self/fd/<n>` 自身视图（完整隐藏需合成 procfs/pid namespace）；`/sys` 白名单仍仅 3 个 CPU 文件，工具若依赖更多项需按需扩；`postinst`/联网安装仍未验证（探针无 INTERNET 权限）。当时写“本轮未做 syscall 计数/性能基准”：后续 §6.58 已补 `ZD_SV_STATS=1` 与旧代码 7 场景基线，但当前 `ec12e73` 尚未重跑正式新基线（待 review 收口后）。
- **门禁**：`bash -n tools/zd-sv/smoke-policy.sh tools/zd-sv/probe/run-probe.sh`、`python tools/check-security-gates.py`、`python tools/check-purity-and-deps.py`、`git diff --check` 均通过。

### 6.58 zd_sv 第 3 步：App 域性能基线、可开关 syscall 统计与基准脚本（2026-12-28，真机 App 域通过，非阻断趋势；旧代码基线）

- **基线适用性说明**：本节读数来自 review 修复前（2C 残余补齐后）的代码；第三轮 `ec12e73` 新增 `process_vm_readv/writev` 安全拷贝、sigmask/`sa_mask`、AF_UNIX retained fd 生命周期等改动，尚未在 `ec12e73` 上重跑正式基线，不能直接作为当前代码基线。正式新基线排在用户 review 收口冻结后。

- **范围**：`tools/zd-sv/zd_sv.c` 增加 `ZD_SV_STATS=1` 可开关统计；`tools/proot-fixtures/bench_proot.c` 增加向后兼容 `--only <scenario>`；`tools/zd-sv/probe/build-probe.sh` 编译并在测试 APK 内临时打包静态第一方 bench（不产出 `jniLibs`）；`MainActivity.java` 支持 `zd_mode=bench`；新增 `tools/zd-sv/bench-zd-sv.sh` 与 `tools/zd-sv/bench_summary.py`；`PROVENANCE.md` 登记新脚本及探针测试夹具；仍只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **统计实现**：
  - 构造时仅识别 `ZD_SV_STATS=1`，默认关闭；关闭时不改变 trap 列表与正常翻译路径，仅在热点计数点保留可预测分支。开启时 seccomp 额外 trap `exit_group`，在 `handle_syscall` 中经原始 `write(2)` 输出单行 `ZD_SV_STATS ...` 后再调用真实 `exit_group`。
  - 计数项：trap 总数、各 syscall 次数（输出 27 个命名 syscall）、`resolve_abs_ex` 调用次数/组件步数/内部 symlink 读取次数、`/proc/self/fd` 反查次数、策略检查次数、exec/vfork/clone3 次数。多线程下计数非原子（仅近似）；fork 子进程通过启动 pid 判断不重复输出；`exec_100` 主进程快照中 `exec=1` 为 launcher 交接，100 个子进程 execve 不汇总。
- **基准夹具与探针**：
  - 复用 `tools/proot-fixtures/bench_proot.c` 的 7 个场景（open_close/stat/readlink/open_read_close/walk_2000/exec_100/mt_open_4x），新增 `--only` 逐场景运行；默认不带 `--only` 行为不变。静态链接 NDK bionic（`-static -pthread -s`，16KB max-page-size），作为 `libzd_bench.so` 临时打入测试 APK（414,403 B 测试包，不入仓），同时由探针复制到 guest `/tmp/zd_sv_bench`。
  - `MainActivity` 通过 intent extra `zd_mode=bench`、`zd_rounds=N` 进入基准模式：原生进程直接运行 nativeLibraryDir 的 `libzd_bench.so`，zd_sv 经 `libzd_sv_launch.so + LD_PRELOAD=files/libzd_sv.so` 运行；同一 App 域、同一静态夹具、同一 `rootfs/bench` 数据；每场景 1 轮预热 + N 轮计时，另单独跑一次 `ZD_SV_STATS=1` 统计；结果写 `files/bench_result.txt`。
  - `bench-zd-sv.sh` 一键构建/部署/触发/取回/汇总并清理设备上的 `files/rootfs/bench`、`files/rootfs/tmp/zd_sv_bench` 与 `files/bench_result.txt`；`bench_summary.py` 计算中位数/范围并输出 Markdown 表与 zd_sv 统计表。
- **真机条件**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `untrusted_app_34`、`Seccomp: 2; Seccomp_filters: 1`（`AD3J023824001723`），`ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/bench-zd-sv.sh`（默认 5 轮，1 轮预热丢弃）。
- **读数**（2026-12-28 正式 5 轮，中位数与最小–最大范围；设备频点/热状态波动明显，仅作趋势，不设阈值）：

| 场景 | 原生中位数（范围） | zd_sv 中位数（范围） | 倍数 |
|---|---:|---:|---:|
| open_close | 2.63 µs（2.31–3.17） | 8.31 µs（7.44–8.99） | 3.16x |
| stat | 1.53 µs（1.51–1.78） | 8.43 µs（7.37–8.75） | 5.49x |
| readlink | 2.67 µs（1.90–3.14） | 7.26 µs（6.45–7.93） | 2.72x |
| open_read_close | 7.35 µs（3.34–8.91） | 10.24 µs（9.07–13.53） | 1.39x |
| walk_2000 | 5.18 µs（3.30–6.06） | 12.72 µs（11.36–12.78） | 2.46x |
| exec_100 | 1.42 ms（0.84–1.96） | 3.75 ms（3.19–4.36） | 2.64x |
| mt_open_4x | 2.18 µs（2.09–2.32） | 3.38 µs（3.09–3.93） | 1.55x |

- **zd_sv 统计快照**：

| 场景 | traps | openat | newfstatat | readlinkat | resolve | steps | symlinks | exec | vfork | clone3 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| open_close | 10016 | 10006 | 1 | 0 | 10010 | 30018 | 0 | 1 | 0 | 0 |
| stat | 10016 | 6 | 10001 | 0 | 10010 | 30018 | 0 | 1 | 0 | 0 |
| readlink | 10016 | 6 | 1 | 10000 | 10010 | 30018 | 0 | 1 | 0 | 0 |
| open_read_close | 3016 | 3006 | 1 | 0 | 3010 | 9018 | 0 | 1 | 0 | 0 |
| walk_2000 | 6139 | 69 | 6061 | 0 | 6133 | 24384 | 0 | 1 | 0 | 0 |
| exec_100 | 16 | 6 | 1 | 0 | 10 | 18 | 0 | 1 | 0 | 0 |
| mt_open_4x | 12039 | 12005 | 1 | 0 | 12010 | 35428 | 0 | 1 | 0 | 0 |

（`mt_open_4x` 为并发近似值；`readlink` 场景 resolver 不跟随末尾 symlink，故 symlinks=0，syscall 转发计数为 readlinkat=10000；绝对路径 `/bench/data/x.txt` 每次解析 3 个组件，故 steps≈3×resolve；fdlookup=0 仅因本夹具全部为绝对路径，相对 dirfd 场景才会触发 `/proc/self/fd` 反查。）
- **观察**：
  - 文件类 syscall 约 7–13 µs/op；对比 §6.47 旧 `zd_proot` 真机基线（open_close 160.1 µs、stat 101.0 µs、readlink 75.1 µs、walk 62.8 µs）约快 5–19 倍；相对同域原生约 1.4–5.5 倍。此前早期原型读数（§3.1，8.80/6.07/4.84/7.83 µs）与本轮同量级。
  - 路径解析是主要开销：每次 trapped 路径 syscall 都重新逐组件解析并做 `readlinkat` 探测（3 组件 → 3 步），统计显示 `resolve≈trapped 路径 syscall 数`、`steps≈3×resolve`；后续优化优先考虑减少解析组件/转发 syscall 次数（路径缓存或更短解析路径）。
  - `mt_open_4x` 3.38 µs 接近单线程 `open_close` 8.31 µs 的并发分摊，说明多线程可并行；`exec_100` 原生与 zd_sv 范围内波动大（1.42 ms vs 3.75 ms），仅作趋势；本轮不设回归阈值。
  - 结果复跑两次 5 轮趋势一致（首次 5 轮：8.38/7.48/7.26/10.55/11.39 µs、3.49 ms、3.39 µs；比值 3.08/4.39/3.37/1.38/2.04/4.22/1.65x），差异来自设备频点/热状态，非代码变化。
- **回归与产物**：
  - 既有全量 App 域探针（`run-probe.sh`）在加入统计代码和 bench 探针改动后重新通过：`SMOKE_POLICY`/`SMOKE_PATHFUZZ`/APT/DPKG/PYTHON/NODE/NPM/UV 等全 exit 0，`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
  - 最终 arm64 `libzd_sv.so` 59,552 B，SHA-256 `d5be8df126c2f161dd451f5df7bc82da8778ee3cd925bc4b0ebac348aca3d4b6`；x86_64 `libzd_sv.so` 63,104 B，SHA-256 `2dc49fc743342e8c851d38be2314421600aef4befd1c28ccb42a41447eb8aabd`（仅编译，未跑 x86_64 模拟器）；arm64 静态 bench `libzd_bench.so` 432,776 B，SHA-256 `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`；x86_64 bench 433,680 B，SHA-256 `f6d8078ec104ca31594f4424574dca2abfa15d697761f1cfa1287df42b8b4926`（仅测试打包，不入仓/不进 `jniLibs`）。
- **未做/边界**：未设回归阈值；未做逐 trap 计时与编译器插桩覆盖率；未与 `zd_proot` 同轮复测（旧读数仅方向参考）；未在 x86_64 模拟器验证 bench 模式；`exec_100` 子进程 execve 统计未汇总；多线程计数非原子仅近似；第 2 步残余可选项仍未做。
- **门禁**：`bash -n tools/zd-sv/bench-zd-sv.sh tools/zd-sv/probe/build-probe.sh tools/zd-sv/probe/run-probe.sh`、`python -m py_compile tools/zd-sv/bench_summary.py`、`python tools/check-security-gates.py`、`python tools/check-purity-and-deps.py`、`git diff --check` 均通过。

### 6.59 zd_sv 第 2 步 2C 残余补齐：AF_UNIX peer 回写、openat2 resolve 标志、扩展映射回收与冻结候选（2026-12-28，真机 App 域通过）

- **范围**：`tools/zd-sv/zd_sv.c`、`tools/zd-sv/smoke-paths.sh`、`tools/zd-sv/smoke-exec.sh`，文档同步 `docs/ZD-SV-PROTOTYPE.md`、`docs/ZD-SV-ROADMAP.md`；仍只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **AF_UNIX peer 地址回写（trap 47→51）**：
  - 新增 trap `recvfrom`、`recvmsg`、`accept`、`accept4`（`trap_jeq` 容量 64 不变）：`recvfrom` 回写 `src_addr/addrlen`，`recvmsg` 回写 `msghdr.msg_name/msg_namelen`，`accept`/`accept4` 回写 peer sockaddr；stats 命名表同步新增 4 项。
  - 真机 aarch64 直接 `accept(202)` 返回 `ENOSYS(38)`，因此 `accept` trap 内部统一转发 `accept4(fd, addr, len, 0)`，`accept4` 保留调用方 flags。
- **openat2 resolve 标志**：
  - 新增 `RESOLVE_NO_XDEV`（按 bind/rootfs 挂载归属比较，跨挂载 `-EXDEV`，不检测 rootfs 内部子挂载）、`RESOLVE_NO_MAGICLINKS`（`/proc` bind 内 symlink 拒绝 `-ELOOP`）、`RESOLVE_BENEATH`/`RESOLVE_IN_ROOT`（新增 `resolve_rooted_ex`，从 dirfd/cwd 本身出发：`BENEATH` 禁止绝对路径、`..` 越基址、绝对 symlink、越界 symlink；`IN_ROOT` 把绝对路径和绝对 symlink 重新锚定到基址并钳制 `..`）、`RESOLVE_CACHED` 恒返回 `-EAGAIN`（不判断内核 dcache）。
  - 未知 flag 或 `IN_ROOT|BENEATH` 同时设置返回 `-EINVAL`；`BENEATH`/`IN_ROOT` 当前仅在 rootfs 树内支持，bind 基址或从 `/` 进入 bind 根 fail-closed 返回 `-EACCES`/`-EXDEV`。`resolve_abs_ex` 增加 `no_magiclinks` 形参，`resolve_at_ex` 保留原签名并由 `resolve_at_ex_flags` 承载新参数。
- **exec 映射回收扩展**：`anon_find_cb` 改为 `guest_map_find_cb`，`reclaim_guest_anon_mappings` 保留原函数名但候选范围扩到无名/`[anon:*]`、`/memfd:*`、`/dev/zero`、rootfs 宿主路径与所有 bind 宿主路径；仍受基线快照与 keep-set 保护，基线缺失/溢出 fail-closed。
- **新增/扩展回归**：
  - `smoke-paths.sh` 34→54 项 `PATH_OK`：新增 `unix_peer_rewrite`（DGRAM `recvfrom`/`recvmsg`、STREAM `accept4`/原生 `SYS_accept`）与 16 项 openat2 flag 用例（`BENEATH` inside/dotdot/symlink/abs、`IN_ROOT` abs/dotdot/abs-symlink/no-escape、`NO_XDEV` bind/rootfs、`NO_MAGICLINKS`、`CACHED` EAGAIN、`IN_ROOT|BENEATH` EINVAL、unknown EINVAL、bind base denied）。
  - `smoke-exec.sh` Python 自 exec 链每轮额外创建 1 MiB `os.memfd_create` + `mmap` 并关闭 fd，输出 `file_maps=`；断言 `EXEC_CHAIN_file_maps_MAX <= 1`。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768`（`Seccomp: 2; Seccomp_filters: 1`）。首次全量探针仅 `PATH_FAIL unix_accept_raw_peer_rewrite fd=-1 errno=38`；改为内部转发 `accept4` 后第二次全量探针通过：`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/`SMOKE_PATHFUZZ`/`SMOKE_POLICY` 及工具段全 exit 0，`PATH_OK` 54 项、`ZD_SV_PATHS_SMOKE_OK`、`ALL_EXIT_OK=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；exec 链 `total_maps` spread=2、`anon_maps` spread=2、`vmsize_kb` spread=8 KB、`file_maps_MAX=0`、`EXEC_CHAIN_MAPS_STABLE=1`；pathfuzz `948 cases / 240 corpus / 498 cells / 139 novel / 209 escape checks`，逃逸矩阵/绕过/正常操作断言全过。最终 arm64 `libzd_sv.so` 66,608 B，SHA-256 `2b64714ad8b784fc82d4d505322944ad3df7af14be6d5867dd2f5ae5bd07ea1e`；探针 APK 414,403 B，SHA-256 `7144b4064be9806f1e0de84e3835540042c1792957680993491745fd38d936f8`（仅测试包，不入仓）。
- **性能复核（非正式基线、不设阈值）**：改后复跑 `ANDROID_SERIAL=AD3J023824001723 bash tools/zd-sv/bench-zd-sv.sh`，`FAILS=0`、`ZD_SV_BENCH_OK`；5 轮中位数原生/zd_sv 倍数：`open_close` 3.10/8.78 µs（2.84x）、`stat` 1.69/8.65 µs（5.13x）、`readlink` 2.56/7.66 µs（2.99x）、`open_read_close` 6.99/11.25 µs（1.61x）、`walk_2000` 4.88/12.56 µs（2.57x）、`exec_100` 1.46/4.15 ms（2.84x）、`mt_open_4x` 2.11/3.34 µs（1.58x），与 §6.58 同量级。
- **x86_64（2C 残余补齐当时快照）**：当时最终 `libzd_sv.so` 70,704 B，SHA-256 `4826520ec06f205d65edd96e8fb4e4886c86e2cfd783a7b22899bf0bfef216f4`，NDK r27.2 仅编译通过，当时未在 x86_64 模拟器复跑新用例（后续 §6.60/§6.61 起仅保留编译检查，当前 5,840 B / `25c4…`，不用于运行）。
- **残余/未做（2C 残余补齐当时快照；当前见 §6.61）**：`/proc/self/maps`/`cmdline`/`environ`/`fd/*` 当时仍共享宿主 procfs（后续 `cmdline`/`environ`/`cwd`/`auxv`/`fdinfo` 已拒绝，`/proc/self/fd` 枚举已过滤内部 fd，仍剩 `maps`/`status`/`comm`/`task`/`root` 与 guest `fd/<n>`）；`/sys` 白名单仅 3 个 CPU 文件；`postinst` 脚本执行/联网安装在 App 域未验证（探针无 INTERNET 权限）；`RESOLVE_CACHED` 恒 `-EAGAIN`、`BENEATH`/`IN_ROOT` 不支持 bind 基址；`recvfrom` 等回写前读取用户 `addrlen`/`msghdr` 指针已在 §6.61 统一安全拷贝为 `EFAULT`。
- **门禁**：`bash -n tools/zd-sv/smoke-paths.sh tools/zd-sv/smoke-exec.sh tools/zd-sv/smoke-pathfuzz.sh tools/zd-sv/bench-zd-sv.sh tools/zd-sv/probe/run-probe.sh`、`python -m py_compile tools/zd-sv/bench_summary.py`、`python tools/check-security-gates.py`、`python tools/check-purity-and-deps.py`、`git diff --check` 均通过。

### 6.60 zd_sv 冻结候选 c0cf8e6 review 修复与回归：内部 fd 隔离、TOCTOU 收紧、exec/信号语义、fail-closed（2026-12-28，真机 App 域通过，本地提交 `85c6e4b`；第三轮后续见 §6.61）

- **范围**：`tools/zd-sv/zd_sv.c`、`tools/zd-sv/smoke-paths.sh`（54→63 项 `PATH_OK`）、`tools/zd-sv/smoke-exec.sh`（+5 项 `EXEC_OK`，共 34 项），文档同步 `docs/ZD-SV-PROTOTYPE.md` §3.13 与 §残余、`docs/ZD-SV-ROADMAP.md`；只在本地 `proto/zd-sv`，不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不 push、不引入第三方依赖。
- **review 结论与定位**：`c0cf8e6` 方向正确，但 P0 为路径最终组件 TOCTOU、内部 fd 暴露且可被 guest 关闭/复用、进程内威胁模型未明示；P1 为 exec 缺 `FD_CLOEXEC`/信号处置重置、`rt_sigprocmask` 不持久、vfork 未通知即退出误判成功、`resolve_abs_ex` 错误路径 fd 泄漏、`openat2 NO_XDEV` 漏中途跨挂载、init/filter fail-open、x86_64 未受保护却可运行、`execveat(AT_EMPTY_PATH)` 可执行宿主 fd；P2 含 AF_UNIX 坏指针、bind peer、fd 型元数据 syscall 等。**威胁模型明确**：进程内 `SECCOMP_RET_TRAP + SIGSYS` 与 guest 共享地址空间，过滤器只按 IP 区间放行且不拦截 `mprotect`/`mmap`/`munmap`，本原型只防误操作与非恶意 guest 越界，**不作为恶意 guest 安全隔离边界**；恶意 guest 需独立进程/地址空间。
- **P0 修复**：
  - 内部 fd 隔离：`zclaim_internal_fd_raw` 以 `F_DUPFD_CLOEXEC` 提到 `ZD_INTERNAL_FD_MIN=900` 以上并登记 `g_retained`；`ensure_rootfd`/`ensure_bindfd` 始终可恢复；trap `close`/`close_range`/`dup`/`dup3`/`fcntl` 拒绝 guest 操作内部 fd；`close_range` 分段跳过内部 fd；`/proc/self/fd/<n>` 隐藏内部 fd 与 `readlink` 拒绝。
  - 路径 TOCTOU：新增 `open_pinned_final`（`O_PATH|O_NOFOLLOW` + `fstat` 判 symlink，竞态返回 `-EAGAIN`）、`open_final_atomic`（follow 加 `O_NOFOLLOW`，`O_PATH` 后 `fstat` 校验）、`resolution_proc_path`/`fd_proc_path`；`resolve_abs_ex`/`resolve_at_ex_flags_xdev` 统一 fail-cleanup；路径型 syscall 改用最终组件 pin 或 `(dfd, name)` + proc 路径，不再拼宿主路径字符串重解析；`linkat` follow 防宿主硬链；`AT_EMPTY_PATH`/`utimensat(fd,NULL)` 补 guest fd/策略校验。
- **P1 修复**：
  - exec/信号：`zd_close_cloexec_fds` 扫描 `/proc/self/fd` 关闭 `FD_CLOEXEC`（保护内部 fd）；`zd_reset_guest_signals` 重置已捕获信号为 `SIG_DFL`（保留 `SIG_IGN`）、禁 altstack、删 POSIX 定时器；trap `rt_sigaction` 记录处置，`rt_sigprocmask` 曾维护 `g_guest_sigmask` 影子并强制真实掩码去掉 `SIGSYS`（§6.61 已改为每线程内核掩码真源并删除影子变量），同步更新 `rt_sigreturn` 的 `uc_sigmask`；`zd_notify_exec_parent` 统一通知，unmap 后映射失败在 `exit_group(127)` 前写负 errno；`exit`/`exit_group`/`timer_create`/`timer_delete` 纳入 trap；`execveat(AT_EMPTY_PATH)` 仅允许 guest 路径或 `/memfd:`；vfork 子进程未通知即退出时父进程 `wait4` 回收并返回错误。
  - openat2：`NO_XDEV` 解析途中记录挂载归属，绝对 symlink 重启后变化返回 `-EXDEV`；`resolve_rooted_ex` 支持 `no_magiclinks`；`how` 长度 `<24` EINVAL、`>24` E2BIG 并拷贝到 `how2`；follow 加 `RESOLVE_NO_SYMLINKS` 并在 `ELOOP` 重试。
  - fail-closed：`ZD_SV_ROOT` 设置后 `realpath` root、规范化 bind（`guest=host`、尾斜杠）、claim fd、读初始 sigmask；任一步/`sigaction`/`install_filter` 失败一律 `_exit(127)`；非 aarch64 设置 root 即 `_exit(127)`（x86_64 只保留编译检查，不再作为运行/受保护实现）。
- **P2 部分修复**：AF_UNIX bind 保留父目录 fd 构造 `/proc/self/fd/<dfd>/<name>`；connect/send 用 `open_pinned_final` 固定最终 inode 后传 `/proc/self/fd/<pfd>`；`rewrite_unix_sockname` 经 `unix_stored_to_guest` 支持 rootfs/bind；`sendmmsg` 逐条 translate+sendmsg 保留部分成功语义。
- **trap 列表**：aarch64 实际 60 项（含 `vfork`），新增 `close`/`close_range`/`dup`/`dup3`/`fcntl`/`exit`/`exit_group`/`timer_create`/`timer_delete`；`install_filter` 增加 `ntrap>=64` fail-closed。
- **新增回归**（真机均过）：`smoke-paths.sh` +9：`internal_fd_close_denied`、`internal_fd_readlink_denied`、`close_range_skips_internal`、`rootfd_alive_after_close_range`、`bindfd_alive_after_close_range`、`toctou_final_swap_no_escape`（并发在普通文件与 `/proc/self/cmdline` symlink 间原子替换最终组件，反复 open 不得读到非 `SAFE_RACE_CONTENT` 数据）、`openat2_no_xdev_mid_mount`、`error_path_fd_no_leak`（300 轮失败路径 `/proc/self/fd` 数量不增）、`proc_self_new_denied`（`cwd`/`auxv`/`fdinfo` 拒绝）；`smoke-exec.sh` +5：`exec_closes_cloexec_fd`、`exec_resets_sigaction`、`exec_preserves_sigmask_block`、`exec_sigmask_unblock_persists`、`vfork_spawn_error_reported`。
- **真机验证**：PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34`（`run-probe.sh /tmp/zdsv-out-review`）：`SMOKE`/`SMOKE_FULL`/`SMOKE_MT`/`SMOKE_EXEC`/`SMOKE_GAPS`/`SMOKE_INSTALL`/`SMOKE_PATHS`/`SMOKE_PATHFUZZ`/`SMOKE_POLICY` 及工具段全 exit 0，`PATH_OK` 63、`EXEC_OK` 34、`POLICY_CHECKS=50`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`；pathfuzz `948 cases / 240 corpus / 498 cells / 139 novel / 209 escape checks`；exec 链 `file_maps_MAX <= 1` 断言通过。
- **产物**：最终 arm64 `libzd_sv.so` 79,832 B，SHA-256 `5075fda541d338e3e78135b7816594338998aa57ea1f17997acc1332f3291a39`；x86_64 NDK r27.2 仅编译通过（因非 aarch64 初始化直接 fail-closed，产物优化为 5,840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`，不用于运行；此前 smoke16/16KB 模拟器口径不再适用）。
- **未修/残余（本轮当时；AF_UNIX 坏指针等已由 §6.61 修复，当前残余以 §6.61 末条为准）**：AF_UNIX 的 `translate_unix_sockaddr`、`sendmsg`/`sendmmsg`/`recvfrom`/`recvmsg`/`accept` 当时仍直接解引用 guest 指针，坏指针可能 `SIGSEGV` 而非 `EFAULT`（§6.61 已统一安全拷贝为 `EFAULT`）；`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr` 未 trap；`AT_RANDOM` 每次 exec 复用、`open_guest_file_follow` 不检查 execute 位、`set_robust_list` 返回 0；bind socket peer 未单独真机测试；TOCTOU 为并发压力回归非形式化证明；`/proc/self/maps`/`cmdline`/`environ`/`fd/*`（除内部 fd）当时仍共享宿主 procfs（§6.61 已拒绝 `cmdline`/`environ`/`cwd`/`auxv`/`fdinfo` 并过滤内部 fd 目录项，仍剩 `maps` 与 guest `fd/<n>` 视图）。
- **门禁**：`python tools/check-security-gates.py`、`python tools/check-purity-and-deps.py`、`bash -n tools/zd-sv/smoke-paths.sh tools/zd-sv/smoke-exec.sh tools/zd-sv/smoke-policy.sh tools/zd-sv/smoke-pathfuzz.sh tools/zd-sv/probe/run-probe.sh tools/zd-sv/bench-zd-sv.sh`、`git diff --check` 均通过。

### 6.61 zd_sv 第三轮 review 修复：sigmask 内核真源、sa_mask 去 SIGSYS、AF_UNIX 保留 fd 生命周期与坏指针 EFAULT 收口（2026-12-28，真机 App 域通过，本地提交 `ec12e73`）

- **当前状态（2026-12-28）**：本轮修复已本地提交 `ec12e73`（不 push），真机 App 域探针全绿；当前处于用户再次 review 阶段，代码不再改动。后续排期：review 收口冻结 → 正式性能新基线（旧 §6.58 不适用）→ 热路径优化（含 `RESOLVE_CACHED` 加速、降低安全拷贝开销）→ 契约固化前收口语义/安全边界待做 → 契约固化 → vPTY/交互替换 → Rust 化/生产接入；`/sys` 白名单与 `postinst`/联网安装按需/需带 INTERNET 权限真机，不挡基线。
- **范围**：`tools/zd-sv/zd_sv.c`、`tools/zd-sv/smoke-paths.sh`、`tools/zd-sv/smoke-exec.sh`、新增 `tools/zd-sv/smoke-signals.c` 与 `tools/zd-sv/smoke-userptr.c`、`tools/zd-sv/probe/build-probe.sh`、`tools/zd-sv/probe/run-probe.sh`、`tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`，文档同步 `docs/ZD-SV-PROTOTYPE.md` §3.14、`docs/ZD-SV-ROADMAP.md`；只在本地 `proto/zd-sv` 提交，不 push、不改 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号、不引入第三方依赖。
- **P1 修复**：
  - P1-1：删除全局 `g_guest_sigmask`；`rt_sigprocmask` 每次先 `gate6` 读当前线程内核掩码、剔除 SIGSYS 作为 guest 旧掩码，按 `SIG_BLOCK`/`SIG_UNBLOCK`/`SIG_SETMASK` 计算并写回内核（再次剔 SIGSYS），同步 `uc->uc_sigmask`；不覆盖信号处理器自动加的 `sa_mask`/当前信号位，多线程 per-thread 独立；旧掩码写回/新掩码读入走安全拷贝。
  - P1-2：`rt_sigaction` 转发前清除 guest `sa_mask` 的 SIGSYS 位并传本地清理后的结构，避免 `sigfillset` 处理器阻塞 SIGSYS 导致被 trap syscall 失效；C 级 handler 回归验证 handler 内 trapped openat/read/close 及掩码查询/设置。
  - P1-3：第一版 bind 成功后立即释放 retained fd 导致 peer 回写出现 5 个 `PATH_FAIL`；最终改为 `ZD_MAX_BOUND_SOCKS=256`/`g_bound_socks[]` 跟踪 bound socket 生命周期，在最后一个 socket fd 引用通过 `close`/`dup`/`dup2`/`dup3`/`fcntl(F_DUPFD*)`/`close_range`/exec 关闭时释放 retained fd，bind 失败立即释放；`unix_bind_retained_fd_released` 48 轮与所有 AF_UNIX peer 回写真机通过。
- **P2 修复**：seccomp filter arch 不匹配改 `SECCOMP_RET_KILL_PROCESS`（缺失定义退回 `KILL`）；`resolution_proc_path` 对 `"."` 追加 `/.` 修正 `l*xattr`/`inotify`；新增 `getdents64` trap 与 `getdents64_filter` 隐藏并拒绝枚举 >=900 内部 fd；`openat2 IN_ROOT|NO_XDEV` 绝对路径按 dirfd 计算基址（bind 基址仍 fail-closed `EACCES`）；删除无调用者的 `resolve_abs_host_path`/`resolve_at_host_path`/`policy_finish_resolve`/`open_guest_file`/`do_execve` 与重复 `dup2`/`dup3` 分支；探针 x86 跳过 `SMOKE16`/`TARGET16`；文档修正 `/proc/self` 残余与 `g_retained` 口径。
- **P2-6 坏指针 `EFAULT`**：新增 `zdsv_user_read`/`zdsv_user_write`（经 `process_vm_readv/writev` 对自身安全拷贝）、`zdsv_user_strcpy`（按页边界分块读以支持映射页末尾的有效路径）与 `zdsv_copy_user_vec`（exec argv/envp 复制）；覆盖路径族、`rt_sigprocmask`/`rt_sigaction`/`openat2 how`、`timer_create`、`getcwd` 写回、AF_UNIX sockaddr/msghdr/addrlen 读写与 `execve`/`execveat` 路径及 argv/envp。新增 `smoke-userptr.c` 用坏指针 `(void*)1` 与页尾有效字符串做 C 级回归。
- **回归与真机验证**：`smoke-paths.sh` +5 项（`unix_bind_retained_fd_released` 48 轮、`internal_fd_dirent_hidden`、`lxattr_dot_directory`、`openat2_in_root_no_xdev_bind_denied`、`unix_bind_final_symlink_no_follow`，63→68 `PATH_OK`）；`smoke-exec.sh` +1 项 `sigmask_per_thread_independent`（34→35 `EXEC_OK`）并调用 C 级 `zd_sv_sigtest` / `zd_sv_userptr_test`。PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768` 下 `run-probe.sh /tmp/zdsv-out-review10` 全量通过：所有 `SMOKE`/工具段 exit 0，`PATH_OK=68`、`EXEC_OK=35`、`EXEC_TESTS_FAIL=0`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`POLICY_CHECKS=50`、pathfuzz `948 cases / 240 corpus / 498 cells / 139 novel / 209 escape checks`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。
- **产物与门禁**：NDK r27.2 arm64/x86_64 编译通过，`-Wall -Wextra`（arm64）0 告警；最终 arm64 `libzd_sv.so` 84,424 B，SHA-256 `ea19373828fb8736e067d80c91c93bbab7046b630e2168be6469d909bd3473a7`；x86_64 `libzd_sv.so` 5,840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（仅编译检查，不用于运行）；测试构建产物不入库。`bash -n`、`git diff --check`、`python tools/check-security-gates.py`、`python tools/check-purity-and-deps.py` 通过；本地提交不 push。
- **尚未纳入本轮的原型边界（非第三轮 review P0/P1/P2）**：`fstatfs`/`fchmod`/`fchown`/`ftruncate`/`fsetxattr`/`fremovexattr` 等 fd 型元数据 syscall 未 trap；`/proc/self/maps` 与 guest `/proc/self/fd/<n>` 仍共享宿主 procfs；`/sys` 白名单仅 3 个 CPU 文件；`postinst`/联网安装未验证；`RESOLVE_CACHED` 未加速；`BENEATH`/`IN_ROOT` bind 基址仍 fail-closed `EACCES`；`pidfd_getfd` 等未 trap syscall 复制内部 fd 边界登记；`AT_RANDOM` 复用、不可执行文件不检查 execute 位、`set_robust_list` 返回 0、bind 挂载点下 socket peer 未单独真机测试。
### 6.62 zd_sv 第四轮 review 修复：临时掩码、AF_UNIX 地址身份、并发 exec、sendmmsg 截断与 P2 收口（2026-12-28 当轮记录，本地提交 `10368e8`；20/20 仅指当轮测试集，不代表全部闭环）

- **当前状态（已由第五轮 review 更正）**：第四轮当轮登记项已修复并本地提交 `10368e8`（不 push），当轮真机 App 域全量探针通过；但“20/20 PASS”只表示 `smoke-review4.c` 那 20 项 C 级回归通过，**不代表第四轮 review 已全部闭环或全部覆盖**——第五轮收口复审在该基线仍发现 P1-A/B/C 与 P2-4..10（见 §6.63）。范围：`tools/zd-sv/zd_sv.c`、新增 `tools/zd-sv/smoke-review4.c`、`tools/zd-sv/probe/build-probe.sh`、`run-probe.sh`、`probe/src/com/example/zdsvprobe/MainActivity.java`、`tools/zd-sv/smoke-exec.sh`；同步 `docs/ZD-SV-PROTOTYPE.md` §3.15、`docs/ZD-SV-ROADMAP.md`。不 push、不动 `main`/`v0.2.7`/生产 `libzd_proot.so`/APK/版本号，不碰 `.workbuddy/`、`.worldbook/`，不引入第三方依赖。
- **P1-1 临时信号掩码**：`rt_sigsuspend`/`rt_sigtimedwait`/`ppoll`/`pselect6`/`epoll_pwait`/`epoll_pwait2` 纳入 trap，对 sigset/嵌套 pselect6 sigmask 做安全拷贝与长度校验后清除 SIGSYS 再转发（`zd_sv.c:4580-4660`）；`rt_sigreturn` 纳入 trap 并在恢复前清洗信号帧 `uc_sigmask`（`zd_sv.c:5641-5657`、`5686-5691`）；`sigsys_handler` 入口同步清洗 `uc_sigmask`（`5663-5669`）；exec 成功清当前线程掩码、终止兄弟线程前 `zd_force_sigsys_unblocked`（`2798-2810`、`2981`、`4871-4876`）；线程定向 SIGSYS 终止通道不再被 guest 掩码挡死；`task_is_zombie` 跳过不可回收 zombie leader（`2566-2598`），`zdsv_user_read/write` 按当前线程 TID 调 `process_vm_*`（`1866-1890`），修复非主线程 exec 后动态 loader `EFAULT`。
- **P1-2 AF_UNIX 地址身份/生命周期**：bind 直接使用稳定宿主路径作为持久地址（`zd_sv.c:3440-3467`），connect/send 仅瞬态 pin fd 后关闭（`3470-3503`）；删除有 32/256 上限的 retained/bound fd 表，accepted fd 无需登记、listener 关闭后 getsockname 可用、跨进程 getpeername 不依赖接收方 fd 表、上限满不再静默丢跟踪；`unix_stored_to_guest` 拒绝 `/proc/self/fd/` 与 `(deleted)` 并 fail-closed（`3511-3519`）；`unix_copy_addr_to_guest` 传播 `zdsv_user_write` 错误（`3563-3578`）；`recvmmsg` 纳入 trap 并逐条回写（`4149-4257`）。
- **P1-3 并发 exec**：新增进程级原子 owner 锁 `exec_lock_acquire/release/reset_after_exec`（`2522-2550`），`execve/execveat` 全流程串行化并在锁内使用 `g_exec_arg_buf`/`g_exec_user_buf`/`g_exec_user_argv`/`g_exec_user_envp` 与首次 `g_base_maps` 快照（`2943-2977`、`3003`、`4734`、`4871-4887`）；`g_exec_kill_owner` 原子读写（`2652-2667`、`5672-5679`），成功者清理兄弟线程，失败释放锁；压力回归覆盖双线程同时 exec 不同长 argv、exec 与 fork/posix_spawn、exec 与信号处理并发。
- **P1-4 sendmmsg vlen>1024**：删除整体透传，按内核语义取 `min(vlen, 1024)` 逐条安全读 `mmsghdr`、翻译 AF_UNIX 地址、发送并回写 `msg_len`（`zd_sv.c:3959-4014`）；`vlen=1025` 宿主哨兵回归确认不再触碰宿主命名空间。
- **P2 收口**：`openat`/`openat2` 的 `O_CREAT|O_EXCL` 最终 symlink 返回 `-EEXIST` 不跟随（`5457-5490`、`4404/4460-4464`）；exec 相对路径与 `execveat` 经 `make_guest_abs` 不做词法折叠（`1795-1811`、`4833-4845`），shebang 沿 `do_execve_path_depth`（`2862-2876`）；`argv/envp` 上限扩至 `ZD_MAX_EXEC_VEC=16384`/`ZD_EXEC_STR_CAP=512 KiB` 并保留 `E2BIG` 边界（`304-305`）；CLOEXEC 扫描覆盖 fd 0/1/2 与 >2048 且无固定上限（`2728-2789`）；guest SIGSYS 虚拟 disposition、非 seccomp 分发与默认终止（`4892-4960`、`5580-5634`、`5680-5684`）；`rt_sigprocmask` 先校验后写 `oldset`（`4663-4718`）；AF_UNIX 写回错误传播；`close_range(UNSHARE)` 始终触发内核 unshare（`3675-3686`）；`newfstatat(fd,"",AT_EMPTY_PATH)` 对 pipe/socket 直接转发（`5438-5453`）；bind 根 `..` 按 guest 根钳制（`unix_bind_root_dotdot`）。
- **回归与真机验证**：新增 `smoke-review4.c` 20 项 C 级真调用回归并接入 `run-probe.sh`/`smoke-exec.sh`；同一套新测试对照 HEAD `981ef55` 旧库为 18/20 FAIL（仅旧实现本已正确的 `signal_bad_ptrs`、`unix_dup_close_range_exec` 通过），新库 `ZD_SV_REVIEW4_REGRESS_OK`（仅该测试集 20 项通过，不代表第四轮全部覆盖）。PGT-AN10 / Android 17 API37 / arm64-v8a / 4KB / App 域 `u:r:untrusted_app_34:s0:c161,c256,c512,c768` 下 `run-probe.sh /tmp/zdsv-out-review4-final` 全量通过：`ZD_SV_REVIEW4_REGRESS_OK`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`、`ZD_SV_PATHFUZZ_SMOKE_OK`、`ZD_SV_POLICY_SMOKE_OK`、`PATH_OK=68`、`EXEC_OK=35`、`EXEC_TESTS_FAIL=0`、`POLICY_CHECKS=50`、pathfuzz `948 cases / 240 corpus / 501 cells / 142 novel / 209 escape checks`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`、`SCRIPT_RC=0`；APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全部 EXIT=0。
- **产物与门禁**：NDK r27.2 arm64/x86_64 编译通过，`-Wall -Wextra`（arm64 与 x86_64）0 告警；arm64 `libzd_sv.so` 90,256 B，SHA-256 `a0c238486552456c889d9c39875fc91bb13c28e826794d7a31efc88a1690e8ec`；x86_64 仅编译检查 5,840 B，SHA-256 `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`；测试构建产物不入库。`bash -n`、`git diff --check`、`python tools/check-security-gates.py`、`python tools/check-purity-and-deps.py` 通过；本地提交不 push。
- **未跑/边界**：x86_64 未运行模拟器用例（沿用仅编译检查口径）；16KB 真机/完整 rootfs 与 App 域 16KB 范围未重跑；0/1/2 的 `fcntl(F_GETFD)==EBADF` 因 bionic `__libc_init_AT_SECURE` 自动重开 `/dev/null` 无法在普通 C guest 中直接观察，回归以独特目标文件消失且 fd 指向 `/dev/null` 等价判定，>2100 fd 严格 EBADF，未另写裸 ELF helper；其余既有原型边界沿用 §6.61 末条。

### 6.63 zd_sv 第五轮收口复审修复与第七轮纠偏（第六轮限定复审在 `63e463b` 收口；第七轮限定复审=有条件，仅剩本轮 6 项 P2 收尾／短复核；2026-12-28）

- **第七轮限定复审结论与本轮状态（2026-12-28，基线 `63e463b`）**：第七轮限定复审结论=**有条件**——第六轮问题已在 `63e463b` 收口，仅剩 6 项 P2：`terminate_other_threads()` 中 `g_exec_kill_owner` 清零移到 `zgettid()` 早退前（代码，已修并重编两架构）、顶部状态/ROADMAP/阅读提示/P2-10 旧新对照/canonical `app_result` 证据口径（5 项文档）。本轮**仍未冻结、不是安全沙箱、不替换 proot、现代工具链未通过**；不跑正式基线、不碰 vPTY，等待对这 6 项的短复核。第六轮历史结论保留：P1-B、P2-6/P2-7 等已闭环；P1-C App 域阻塞测试为空测/未验证；P2-4 bind 公式、P2-10 生产前置与 tie-break 已由 `63e463b` 修复。第六轮修复在 `b41a628` 基础上由 `63e463b` 收口，改 `tools/zd-sv/zd_sv.c`、`smoke-review5.c`、新增 `smoke-review6.c`、`probe/src/.../MainActivity.java`、`build-probe.sh`/`run-probe.sh`/`smoke-exec.sh` 及文档；不 push、不改 `main`/`v0.2.7`、不碰未跟踪 `docs/ZD-SV-PRIOR-ART.md`/`.workbuddy/`/`.worldbook/`。
- **范围与基线**：以 `proto/zd-sv` 的 `10368e8`（代码）+`69d0691`（文档）为基线，只修第五轮收口复审 P1-A/B/C 与 P2-4..11；不改 `main`/`v0.2.7`、不加 vPTY/新功能、不改生产 `libzd_proot.so`/APK/版本号、不 push、不碰 `.workbuddy/`/`.worldbook/`；`docs/ZD-SV-PRIOR-ART.md` 只是未跟踪背景调研，未提交、未修改、不据此宣称首创。改动 `tools/zd-sv/zd_sv.c`、`tools/zd-sv/smoke-review5.c`（新增）、`tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java`、`build-probe.sh`、`run-probe.sh`、`smoke-exec.sh`，同步 `docs/ZD-SV-PROTOTYPE.md` §3.15/§3.16、`docs/ZD-SV-ROADMAP.md`、`README.md`、`PROVENANCE.md`。
- **P1-A**：`g_exec_kill_owner` 打包 `(tgid << 32) | owner_tid`，SIGSYS handler 仅在 `SI_TKILL`/`SI_USER` 且 tgid 匹配当前进程、tid 非自身时执行单线程 `SYS_exit`；`exec_lock_acquire` 对 `/proc/self/task` 中不存在或僵尸的继承 owner 用 CAS 接管，fork 子进程不再永久自旋；`emulate_vfork_clone` 子分支清零 `g_exec_lock_owner`/`g_exec_kill_owner`。新增真实重叠 `p1a_fork_exec_overlap`/`p1a_posix_spawn_exec_overlap`/`p1a_fork_exec_signal_overlap`（子进程真正 exec，不用 `_exit` 或先停循环冒充）；旧库 `10368e8` 三项全 FAIL（`FORK_EXEC_SPUN_UNDER_LOCK`/`POSIX_SPAWN_SPUN_UNDER_LOCK`/`FORK_SIGNAL_EXEC_SPUN`），新库三项 PASS。
- **P1-B**：`zdsv_sanitize_rt_sigreturn` 检查 `zdsv_user_write` 完整 8 字节写回；读帧掩码失败或写回失败（只读页、跨页帧）调用 `zdsv_sigreturn_fail_closed()` 经 gate `exit_group(128+SIGSEGV)`（退出码 139）并停住，绝不继续原 `rt_sigreturn`。`p1b_rt_sigreturn_readonly`/`p1b_rt_sigreturn_crosspage` 用 6 页映射合成信号帧；旧库两项 FAIL（`RT_SIGRETURN_BAD_EXIT ... st=0x1f`，未走 fail-closed 139 且目标标记未置位；旧实现实际被 SIGSYS 终止），新库两项 PASS。
- **P1-C（第七轮纠正验收口径）**：`io_pgetevents` 纳入 trap（aarch64 trap 共 70 项）与临时 sigmask 分支：安全拷贝 `struct __aio_sigset`（16B）及指向的 8B sigset、校验 `sigsetsize==8`、清 SIGSYS 后转发本地 pair，NULL sigmask 忽略 `sigsetsize`，坏指针 `EFAULT`/错长度 `EINVAL`。错误优先级对齐 Linux `do_io_pgetevents`：timeout 先于 wrapper 拷贝、wrapper 先于 `sigsetsize` 校验；`p1c_io_pgetevents_priority` 断言坏 timeout+坏 sigsetsize → `EFAULT`（旧库 `EINVAL` 红）、坏 timeout+坏 usig → `EFAULT`、NULL timeout+坏 sigsetsize → `EINVAL`、NULL timeout+坏 usig → `EFAULT`。**App 域阻塞测试是空测**：外层 seccomp 使 `io_pgetevents` 恒 `ENOSYS`，线程在 `started=1` 后立即返回，旧 `P1C_IO_PGETEVENTS_BLOCK_EXEC_OK` 不代表阻塞清位路径通过；现已改为输出 `P1C_IO_PGETEVENTS_THREAD_ENOSYS`、`TRAP_BAD_USIG_OK`、`BLOCK_PATH_UNVERIFIED`，App 域只证明 trap 入口与坏 usig `EFAULT`，阻塞清位路径不可达/未验证（实现按静态核对），未在允许 `io_pgetevents` 的本地 Linux 补测、未加改变生产语义的测试钩子。`io_uring_enter` 的 `sig`/`sigsz` 仍因 `io_uring_setup` 固定 `ENOSYS` 不可达，列为复查残余。
- **P2-4 / P2-A（第七轮改为 bind 动态公式）**：长 `sun_path` 采用“宿主稳定路径计入 108 字节”的契约，通用公式 **`guest_max = 107 − H_bind + G_bind`**：`H_bind` 为实际落到的 canonical 宿主前缀长度（rootfs 或 bind 宿主目录），`G_bind` 为 bind 的 guest 前缀长度；rootfs 直系 `G_bind=0` 即 `107 − strlen(canonical_realpath(rootfs))`（本机 H=45 → 62 成功/63 `ENAMETOOLONG`）；`/dev/shm=<rootfs>/run/zd-shm` 的 `H_bind=56`、`G_bind=8` → `guest_max=59`（59 成功/60 `ENAMETOOLONG`）。`p2_4_sun_path_contract` 同时测 rootfs 62/63 与 `/dev/shm` 59/60（`SUNPATH_ROOTFS_CONTRACT_OK`、`SUNPATH_SHM_CONTRACT_OK`），缺 `/dev/shm` bind 显式 `SUNPATH_SHM_BIND_MISSING` 不假通过；旧/新库均通过（契约澄清，无旧红），不再声称通用 62。
- **P2-5 / P2-D**：`getsockname`/`getpeername`/`recvfrom`/`recvmsg`/`recvmmsg`/`accept`/`accept4` 使用完整 `sockaddr_un` 内核缓冲，拿回完整地址、重写 guest 路径后按 guest cap 截断拷贝并写回完整长度；**`accept` 契约写全**：accept 前坏 `addrlen` 指针 → `EFAULT` 且不丢 backlog；accept 成功后未映射/只读 addr 缓冲、只读 addrlen 均忽略写回错误、保留 accepted fd 并返回 fd/成功，明确与原生 Linux 对坏地址返回 `EFAULT` 不同。`p2_5_addrlen_truncation` 覆盖 cap 16/20/全长与只读页；`p2d_accept_writeback_edges` 覆盖 accept 前坏 addrlen 指针 `EFAULT`+backlog 保留、未映射 addr 保留 fd 可用、只读 addrlen 保留 fd 可用。旧/新库均通过（契约/测试加强；旧 `p2_5` 旧红为 cap/只读语义，本轮 accept 边角无旧红）。
- **P2-6**：`unix_stored_to_guest` 仅拒 `/proc/self/fd/` 来源 deleted 路径，不误伤 rootfs 下字面 `" (deleted)"` 结尾 socket；`p2_6_deleted_literal_socket` 旧库 FAIL（`errno=13`）、新库 PASS。
- **P2-7**：`zd_reset_guest_signals` 仅复位捕获型 handler 为 `SIG_DFL`，保留 `SIGSYS` 的 `SIG_IGN`；`p2_7_sigsys_ign_after_exec` 以 `raise(SIGSYS)` 与父进程 `kill(pid,SIGSYS)` 测忽略型继续退出 7、捕获型 exec 后按默认被杀；旧库 FAIL（忽略型 `st=0x1f`），新库两子项 PASS。
- **P2-8 / P2-F（第七轮补边角顺序）**：`sendmmsg` 按 `__sys_sendmmsg` 顺序：无效/内部/dead fd → `EBADF`；非 socket → `ENOTSOCK`；`vlen==0` → 0（即使 `mvec==NULL`）；`!mvec` → `EFAULT`；主路径保持 `min(vlen,1024)` 截断、逐条翻译、流式 socket 首条 partial 即停止返回已发条数。`p2_8_sendmmsg_partial_fd_order` 保持坏 fd+坏 mvec、partial-send、`vlen=1025` 哨兵；`p2f_sendmmsg_edges` 新增合法 socket+NULL mvec+vlen0→0、普通文件+bad mvec→`ENOTSOCK`、普通文件+vlen0→`ENOTSOCK`；旧库 3 个边角均 `EFAULT`（`errno=14`）红，新库 `P2F_SENDMMSG_EDGES_OK` 绿。
- **P2-9 / P2-G（第七轮改准上限账）**：`zdsv_copy_user_vec` 保留超限 `-E2BIG`；新增 `ZD_MAX_EXEC_ITEMS = ZD_MAX_EXEC_VEC - 2 = 16382`，直 exec argv/envp 各最多 **16382 项**（16383 `E2BIG`）；shebang 占 2 槽（interp+script path），无 `-opt` 时原 argc 最多 **16381**（16382 `E2BIG`），带 opt 再减 1；argv+envp 仍共享 `512 KiB`。`p2g_argv_envp_limits` 实测 direct 16382 成功/16383 E2BIG、shebang 16381 成功/16382 E2BIG；旧/新库均通过（文档/实现统一与测试加强，无旧红）。
- **P2-10 / P2-E（第七轮补生产前置与 tie-break）**：`MainActivity.guestBindsWithShm()` 在 rootfs 建 `run/zd-shm` 并 `chmod 01777`，binds 追加 `/dev/shm=<abs>`；**01777 权限与 `/dev/shm` bind 是生产 launcher 必须复刻的前置条件，不是 `zd_sv` 内部保证**；`benchGuestEnv()` 不再静默回退丢 `/dev/shm`，失败抛 `IOException` 拒绝启动。`match_bind`/`host_path_to_guest` 统一为声明顺序首个最长 guest 前缀胜（`>=` 改 `>`），启动解析 bind 时拒绝重复 guest 前缀、重复 canonical host、bind host 等于 rootfs（exit 127；探针验证 `BINDS_DUP_GUEST/HOST/ROOTFS_ALIAS_EXIT=127`）。探针 `PY_MP` 验证 `/dev/shm` 01777、fork Queue+Process、SharedMemory 创建/写 `ZDOK`/按名打开/unlink。**旧/新对照按实际日志纠正**：旧库对照日志 `%TEMP%\zd_r7_probe_old\app_result_review.txt`（Git Bash `/tmp/zd_r7_probe_old/app_result_review.txt`）是旧库 review5／review6 专项对比（OLD-RUN 夹具），**不是当前正式 `smoke-exec.sh` 的完整流程**；其 SMOKE_EXEC 段头为 `== OLD-RUN review5/review6`，只用于取 review5／review6 的差分，不能叫“旧库全量实测／旧全量日志”。日志读数：review5 通过；review6 fails=3（P1-1、P1-C 优先级、P2-F）；`PY_MP_EXIT=0`、`BINDS_DUP_GUEST/HOST/ROOTFS_ALIAS_EXIT=0`、`SMOKE_EXEC_EXIT=0`、`ALL_EXIT_OK=0`；其中 `ALL_EXIT_OK=0` 来自三个 BINDS_* 启动拒绝检查返回 0（未返回 127）各计一次失败，review6 fails=3 是另一组独立结果，能与 `SMOKE_EXEC_EXIT=0` 并存是因为旧库用 OLD-RUN 对比夹具、没有走当前正式 `smoke-exec.sh` 的 review6 失败拦截。当前 `0b849c0` 的正式 `smoke-exec.sh` 在 review6 失败时会 exit 1，`run-probe.sh` 要求 `ZD_SV_REVIEW6_REGRESS_OK` 标记；故“review6 失败会被拦截”在新库探针里成立，不要把旧日志的 `SMOKE_EXEC_EXIT=0` 当成新库门禁漏洞。`PY_MP_EXIT=1` 是 `10368e8` 第五轮旧库历史值，不能算到 `b41a628` 头上；`b41a628` 旧库不拒绝重复/别名 bind（`BINDS_*_EXIT=0`，新库 `63e463b` 拒绝 127），旧库 `PY_MP_EXIT=0`。`p2e_bind_roundtrip` 验证 `/dev/shm` getsockname 反向映射。`postinst`、联网安装、rootfs 包重建/签发仍未验。
- **P2-11 + 旧 proot 台账对应**：§3.15/§6.62 的“第四轮 P1/P2 已全部闭环、20/20 PASS”已改成仅代表当轮 `smoke-review4.c` 20 项通过，并同步 README/ROADMAP/PROVENANCE；`docs/ZD-SV-PRIOR-ART.md` 仅背景调研、不据此宣称首创。旧 proot 台账：T6 属生产 `zd_proot` 已修项，本次未改生产 `.so`，zd_sv 用独立 SIGSYS gate/嵌套 trap 路线回归；T11 主要为生产 Rust/JNI 已修项，本次未改，zd_sv 仅保留自身 init/filter/arch fail-closed、坏指针 `EFAULT` 与 exec 失败回滚，不宣称等价；T12 生产 `--link2symlink` 修复未改，zd_sv `linkat` 复制兜底语义仍按既有残余登记；T18 生产 proot loader 未改，zd_sv 自有 ELF loader 的 NODE/NPM/UV 本轮探针通过（x86_64 仅编译）；T19 的 App 层 `/dev/shm` 1777 与 Python multiprocessing/SharedMemory 本轮 zd_sv 已验证，rootfs 包重建/签发、`postinst`、联网安装仍按旧台账（含 A9）明确未验。
- **验证（第五轮历史记录 + 第七轮纠偏 + 本轮 6 项 P2 收尾）**：`smoke-review5.c` 12 项接入 `build-probe.sh`/`run-probe.sh`/`smoke-exec.sh`；第五轮旧库临时重编 90,264 B（SHA-256 `8794750e4ffad68ae6777fe8e050a9d93a30ebc94b8538dea70bfd37e07ef9fb`）仅历史记录，其 `/tmp/zd_r5/old_libzd_sv.so` 已随临时目录清理；以仓库同 flags 从 `10368e8` 复现为 90,256 B / `a0c238486552456c889d9c39875fc91bb13c28e826794d7a31efc88a1690e8ec`，与第四轮入库值一致，8 B 差异归于上轮临时编译环境/布局而非源码，不再作为基线。上一轮 `app_result.txt` 文档写 12,453 B、设备实测 12,454 B，以实测为准；本轮新全量 canonical 为 `%TEMP%\zd_r7_probe_final\app_result.txt`（Git Bash `/tmp/zd_r7_probe_final/app_result.txt`）13,491 B（SHA-256 `c0d7b61cb83b963a3ae9a6b6118300a95009703d7519084e28c1d60c4ca542cb`，`children=14`）；旧库 review5/6 对照日志 10,623 B（SHA-256 `3390d8a31cb863d10d1d195edb672a1b479142718a6ff4a091bc432367efe1ec`）。`P2C children=12/14` 为运行时波动：`/tmp/zd_r7_probe_new` 13,491 B / `ccba2fd66b8b972fcef020a69da2620a5ee96d647f08b15c558e2a3c7e0a6c8c`（children=12）与设备后跑 13,492 B / `d99903d6…`（children=14）是不同次运行变体，带运行时字段的日志 hash 不作固定证据。第五轮新库历史 arm64 90,168 B / `e386ec26…68400`；`63e463b` 新库 arm64 90,952 B / `011c587b202005a1a49d32c3f2448065ced3729183b4a76a3b6d1fe9175899e7`（真机全量对应此版）；**当前 6 项 P2 收尾重编 arm64 90,952 B / `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`**，x86_64 仅编译检查 5,840 B / `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（重编后与该次产物相同）；测试 APK 418,499 B / `be1ba76fd0528180a8f1ab84482b3c5e829d6f035656d76ebbf0f02b6020d5ba`（仅测试包，不入仓）。**新库只是编译/静态核对（0 告警、LOAD `p_align=0x4000`），未泛跑全量探针；63e463b 的全量真机日志是前一版证据，不冒充新库全量。**
- **第七轮收口验证（在 `b41a628` 基础上由 `63e463b` 收口，2026-12-28）**：新增 `smoke-review6.c` 7 项（P1-1 嵌套信号 exec、P1-C 错误优先级、P2-C fork/kill 窗口、P2-D accept 写回边角、P2-E `/dev/shm` bind 回环、P2-F sendmmsg 边角、P2-G argv 上限）并接入三脚本；`smoke-review5.c` 改 P1-C 空测口径、P2-4 `/dev/shm` 59/60、P2-H 跨页帧起点 `-172`。`63e463b` 新库全量真机日志 canonical `/tmp/zd_r7_probe_final/app_result.txt`（13,491 B / `c0d7b61c…542cb`，`children=14`）：`ZD_SV_REVIEW4_REGRESS_OK`、`ZD_SV_REVIEW5_REGRESS_OK`、`ZD_SV_REVIEW6_REGRESS_OK`（`P1_1_NESTED_EAGAIN_LOCK_HELD_AND_RELEASED_OK nested_errno=11 a_errno=29 b_errno=29`、`P1C_IO_PGETEVENTS_PRIORITY_OK`、`P2C_FORK_KILL_WINDOW_OK children=14`、`P2D_ACCEPT_WRITEBACK_EDGES_OK`、`P2E_BIND_ROUNDTRIP_OK`、`P2F_SENDMMSG_EDGES_OK`、`P2G_ARGV_ENVP_LIMITS_OK direct=16382/16383 shebang=16381/16382`）、`P1C_IO_PGETEVENTS_THREAD_ENOSYS`/`TRAP_BAD_USIG_OK`/`BLOCK_PATH_UNVERIFIED`、`SUNPATH_ROOTFS_CONTRACT_OK host_prefix=45 guest_max=62`、`SUNPATH_SHM_CONTRACT_OK H_bind=56 G_bind=8 guest_max=59`、`BINDS_*_EXIT=127`、`ZD_SV_SIG_REGRESS_OK`、`ZD_SV_USERPTR_REGRESS_OK`、`ZD_SV_EXEC_SMOKE_OK`、`ZD_SV_PATHS_SMOKE_OK`（`PATH_OK=68`）、`ZD_SV_PATHFUZZ_SMOKE_OK`（948/240/501/142/209）、`ZD_SV_POLICY_SMOKE_OK`（50）、`PY_MP_OK`、APT/DPKG/PYTHON/NODE/NPM/PY_SCRIPT/UV 全 exit 0、`EXEC_OK=35`、`EXEC_TESTS_FAIL=0`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_APP_DOMAIN_PROBE_OK`。旧库 `b41a628` 临时编译（90,168 B / `6574e603439d80cdf15dbcfd63d1b81451876641474677c6ddbcf08b981a4edd`）的 `%TEMP%\zd_r7_probe_old\app_result_review.txt` 是 OLD-RUN review5/review6 专项对比夹具（SMOKE_EXEC 段头 `== OLD-RUN review5/review6`，非当前正式 `smoke-exec.sh` 完整流程），读数：review5 通过（契约澄清；P1-C 阻塞项已改口径），review6 `fails=3`（P1-1 `NESTED_BAD r=-1 errno=2`+`B_ENTERED_WHILE_A_HELD_LOCK`、P1-C 优先级坏 timeout+坏 sigsetsize `errno=22`、P2-F 3 个边角 `errno=14`）；`PY_MP_EXIT=0`、`BINDS_DUP_GUEST/HOST/ROOTFS_ALIAS_EXIT=0`、`SMOKE_EXEC_EXIT=0`、`ALL_EXIT_OK=0`，其中 `ALL_EXIT_OK=0` 来自三个 BINDS_* 启动拒绝检查未返回 127 各计一次失败（review6 fails=3 是另一组独立结果；当前 `0b849c0` 正式 `smoke-exec.sh` review6 失败 exit 1、`run-probe.sh` 要求 `ZD_SV_REVIEW6_REGRESS_OK`，旧日志 `SMOKE_EXEC_EXIT=0` 不是新库门禁漏洞）；P2-C/D/E/G 旧库也通过，如实记为契约/测试加强或静态清白，不冒充旧红；`PY_MP_EXIT=1` 只属 `10368e8` 第五轮旧库历史值。
- **第七轮新增修复细节（P1-1 / P2-C / P2-H / P2-I）**：
  - **P1-1**：`exec_lock_acquire` 见 `owner==self` 返回 `-EAGAIN`（fail-closed），exec 分支锁获取失败直接返回 `r[0]=-EAGAIN`，不覆盖共享 `g_exec_user_buf`/argv/envp、不改 vfork 通知、不提前清外层锁；仅最外层成功/失败收尾释放/重置。回归 `p1_1_nested_signal_exec_lock`：A 持锁阻塞 FIFO 时收到 SIGUSR1，handler 嵌套失败 `execve("/no/such/file")`，断言 `EAGAIN`、A 仍持锁、B 不提前进入、A 结束后 B 可收尾、外层参数不改；新库绿，旧库 `b41a628` 红（嵌套 `errno=2` 且 B 提前进入）。注：App 进程继承的 SIGUSR1 被阻塞曾导致测试 `NESTED_NOT_RUN`，测试内显式 `pthread_sigmask` 置空后正常，属测试环境修正非库行为。
  - **P2-C（本轮 6 项 P2 收尾代码修复）**：`terminate_other_threads()` 把 `g_exec_kill_owner` 清零移到 `self = zgettid(); if (self <= 0) return -EAGAIN;` 之前，覆盖 `gettid` 失败等所有早退路径；`rem==0`/扫描失败/`tgid<=0`/超时及 `exec_lock_reset_after_exec` 亦清；fork 子进程 stale owner 接管时也清继承值。回归 `p2c_fork_kill_window`：父 exec 窗口内 fork，子 SIGSYS `SIG_IGN` 后 exec+自发 `kill -31 $$`，上一版真机日志通过（probe_final `children=14` canonical；probe_new 变体 `children=12`，为运行时波动）；旧库也通过，登记为静态核对/回归守卫。本轮新库仅编译/静态核对，未重跑全量探针。
  - **P2-H**：`smoke-review5.c::run_sigreturn_fail_closed_case` 帧起点改 `base+ps*3-172`，使 `F+168` 的 8 字节掩码真跨 RW/RO 边界（前 4B RW、后 4B RO）；实现已有完整 8B 写回检查未改，旧/新库通过（无旧红）。
  - **P2-I 证据账**：见上“验证”段；90,256 B/`a0c23848…0e8ec` 可复现，90,264 B 为上轮临时重编残留、目录/命令未留存不可复现，仅作历史记录；12,453→12,454 B 纠偏、canonical `zd_r7_probe_final` 13,491 B/`c0d7b61c…542cb`（children=14）、`probe_new` 13,491 B/`ccba2fd6…a6c8c`（children=12）与设备后跑 13,492 B/`d99903d6…`（children=14）运行变体、旧库对照 10,623 B 均留记录；带运行时字段的日志 hash 不作固定证据。
- **冻结记录（2026-12-28，只追加当前状态）**：第七轮最终短复核只读核过文档 `baf7041`，结论=**可过**；`zd_sv` 原型契约冻结在**代码 `0b849c0` + 文档 `baf7041`**，本地冻结标记 `accept/20261228/zd-sv-prototype`（不 push）。冻结产物 arm64 `libzd_sv.so` 90,952 B / SHA-256 `10c4db1efcb2abee6be4e7c7f3c4bf338d2aa3d3ddfe57b572663638be2b5540`；x86_64 5,840 B / `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（仅编译检查、设置 `ZD_SV_ROOT` 即 fail-closed）。冻结后不再改 `zd_sv.c`/探针逻辑；历史轮次记录保留不改。边界与残余：未进入 APK/`jniLibs`、不改生产 `zd_proot`、不改 `main`/`v0.2.7`、不是安全沙箱、不宣称替换 proot 或现代工具链已通过；现代工具链完整矩阵、16KB 运行时、P1-C App 域阻塞清位路径、CLOEXEC 裸 `EBADF`、共享 `/proc/self/maps`、guest `/proc/self/fd/<n>`、fd 型元数据未 trap、`io_uring_enter` 临时 sigset 不可达、`postinst`/联网安装/rootfs 包重建签发仍按既有台账未验。冻结版完整 App 域探针与正式性能基线另追加记录。
- **冻结版探针与正式基线（2026-12-28 追加，冻结记录提交 `eb28de8`）**：完整 App 域探针通过，新 canonical `%TEMP%\zd_r8_probe_frozen\app_result.txt` 13,491 B / SHA-256 `751f70ffa8ba700826c1c3163ba2d1830625acf167558c0ab963840a173ee11e`（`P2C_FORK_KILL_WINDOW_OK children=12`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`、`ZD_SV_REVIEW4/5/6_REGRESS_OK`）。正式性能基线同机同 rootfs 七场景、5 次独立重复×每次 1 预热+5 计时轮：App 域双后端（UID 10161、`untrusted_app_34`、`Seccomp:2/filters:1`）zd_sv 中位数/原生 2.31x–9.63x（`exec_100` 4.87x；`open_close` 14.98 µs、`stat` 14.37 µs、`exec_100` 5.900 ms）；旧后端实际为 v0.2.7 钉住 `zd_proot`（785,960 B / `c6571196…da6a4`），因冻结探针无旧后端模式经 `run-as` 同 App UID/rootfs/夹具运行（`runas_app`、`Seccomp:0`，非 untrusted_app 域）。完整方法、原始值文件 hash、范围/CV、R1 与 `exec_100` 波动、旧后端域/顺序限制及不能声称项见 `docs/ZD-SV-PERF-BASELINE-2026-12-28.md`；基线通过只代表冻结版有可复现对照读数，不代表可替换 proot、安全沙箱或现代工具链/16KB/P1-C 通过。
- **旧后端同域对照回填（2026-12-28 追加，benchmark-only 分支 `dbd753b`，基于 `f6dae44`）**：报告已原样回填 `docs/ZD-SV-APP-DOMAIN-OLD-BACKEND-2026-12-28.md`（顶部加回填说明；原始提交 `dbd753b6be04d7578d0faf9ea1f2017feff89439`，原始证据在 `%TEMP%\zd_r8_appdomain_bench\`）；本轮只回填文档/账本，不改冻结代码、探针、库、夹具、APK、脚本或 tag，不合并 benchmark-only 分支，不 push。三后端同 App 域、同包、同 UID 10161、同 rootfs、同夹具、同协议；实测 `zd_proot` 5/5 次为 UID=10161、`u:r:untrusted_app_34:s0:c161,c256,c512,c768`、`Seccomp:2; Seccomp_filters:2`（不是 `runas_app`、不是 `Seccomp:0`）；`native` 同域 `Seccomp:2; filters:1`；`zd_sv` 为 App 进程内 LD_PRELOAD（guest 读 `attr/current` 因既有 `/proc/self` 白名单策略返回 `ERR_OPEN`，身份按同进程 App 域＋UID＋seccomp 校验）；`run-as` 只用于每轮读取结果文本、删除旧结果文件，未用于启动测量进程。同域公平比值（25 个计时样本／后端／场景，5 次独立重复，中位数）：`zd_sv/native` 2.14x–4.79x（`exec_100` 3.19x）；`zd_proot/native` 11.43x–64.12x（`exec_100` 28.75x）；`zd_sv/zd_proot` 0.05x–0.21x，即旧后端/zd_sv 4.70x–19.70x（七个场景逐项以报告 §4.1 为准）。**更正旧口径**：上一份基线 `f6dae44` 中 run-as／`Seccomp:0` 的旧后端列只是历史参考，不能把当时“10–37 倍”当同域公平结论，也不得把上一份 native/zd_sv 数字与本轮旧后端数字拼接算倍数；公平口径以本轮 4.70–19.70 倍为准。保留限制：旧后端本次使用基准 tracer 参数，不是完整生产 launcher 参数（未含 `--kill-on-exit`、`--link2symlink`、`-0`、`-w /root`、`-b home:/root`）；设备负载约 13.79–15.97，`exec_100` CV 37.0%／37.9%／12.9%，异常轮全部保留未剔除；不能宣称可替换 proot／生产 `zd_proot`、安全沙箱、现代工具链完整 Android 矩阵、16KB 运行时或 P1-C 已通过；本轮只测不改，未做热路径优化、参数调整或回归阈值。**下一步：旧后端同域对照已完成，等待决定是否进入热路径优化。**

### 6.64 安全审计修复批次（2027-01-02，基线 `40e2c16`）

- **范围**：按 2027-01-02 只读审计修复 P1 OSC 52 剪贴板自动读/静默写、P2 粘贴绕过 `zd_vt::Emulator::paste()`、P2 fake-root `getgroups(2)` 未 trap（`zd_sv` + `proot`）、P2 虚席 `try_feed_input`/`apply_winsize` check→kill TOCTOU、B17① Ed25519 严格验签与信任根负例；补单测、重建并入库 5 个 `.so`（`PROVENANCE.md`/`ProotBinaries.PINNED` 同步）。详见 [`docs/ZD-SECURITY-FIXES-20270102.md`](ZD-SECURITY-FIXES-20270102.md)。
- **关键结果**：OSC 52 `?` 查询在 `zd_vt` 忽略（不再触发 `paste_from_clipboard`），OSC 52 写改由 `ClipboardWriteConfirmDialog` 用户确认，`SessionManager.onPasteTextFromClipboard` 不再自动粘贴；`nativePreparePaste`（JNI 桥 89 项）为活动 pane 生成换行归一 + bracketed 包裹载荷，后台分块定向写同一会话；`zd_sv`/`proot` fake-root `getgroups` 只返回 gid 0（proot 矩阵 62 项）；`zd_vseat` 以 `pidfd_open`+`starttime` 复核+`pidfd_send_signal` 替代 check→kill（`ENOSYS` 旧内核回退旧路径并登记残余）；`ed25519::verify` 拒小阶点 A/R 与 `S>=L`。
- **验证**：云主机 host 单测 `core` 327+5、`vt` 98、`zdjni` 26、`zd_sv` 52、`zd_vseat` 56、`zd_sv_launch` 4、`proot` 24+3 全过；安全门禁 / unsafe / purity / proot-matrix / JNI 桥 89 项 / 声明头 47 文件全 PASS；云主机无 Android SDK，Kotlin/Gradle 与 `check_jni_signatures.py`（需 `ZdJni.class`）未跑、由 CI 验证；proot tracer 新单测在 ARM CI 执行；未跑真机、未发版。
- **未做/后续**：T32 proot 路径 TOCTOU、T33 proot 策略沙箱、T34 rootfs 自动清理及 B17②–⑥ 仍按既有台账未开工；v0.2.8 历史 LIMITED L4（`id` 补充组）代码层已在本批修复，但未进入已发布 APK、未做真机复核。

### 6.65 会话引擎切割：proot 与内核 PTY 停止维护、终端只走虚径 + 虚席（2027-01-02，基线 `fefe38e`）

- **用户决策（2027-01-02）**：proot 与内核 PTY 不再维护；终端会话只保留 Rust 虚径（`rust/zd_sv` + `rust/zd_sv_launch`）与 Rust 虚席（`rust/zd_vseat`）。能切割的会话路径本批直接切除，C 语言版虚径/虚席 oracle 与 `rust/pty`/`rust/session` 源码冻结为历史档案，不再继续功能维护。
- **本批已切割（会话引擎 / 生产库）**：
  - `rust/zdjni/Cargo.toml` 删除 `legacy-pty` 特性与 `zd_pty`/`zd_session` 依赖，`default = []`；`vseat-qa` 仅保留为 QA 变体开关（编译期移除 `prootexec_api`）。删除 `rust/zdjni/src/pty_api.rs` 与 JNI 桥 5 个 PTY 导出，桥清单 89 → 84 项并重新生成 `ZdJni.kt` / `bridge_generated.rs` / `docs/JNI-BRIDGE.md`。
  - `rust/zdjni/src/session_api.rs`、`vseat_backend.rs` 纯虚席化：默认且唯一后端为 `ENGINE_VSEAT`，`sessionHostSetEngine(0)`（旧 proot + 内核 PTY）恒 fail-closed；`sessionHostCreate` 必须已配置 `configureVseatPlan`，不再走 `zd_session::SessionHost` / `LaunchSpec`。生产 `libzd_jni.so` 仍导出 `prootExec*` 供 ACP/管理面板过渡使用；QA 变体继续不导出。
  - Kotlin：`terminal-core` debug/release `VSEAT_PROD=true`、vseatqa/vseatqaRel `VSEAT_QA=true`，所有变体 `VseatCutover.ENABLED` 恒 true；`TerminalSession` 删除 `ZdPtyJni` 与内核 PTY 分支，只接受虚席 `HostBinding`；删除 `ZdPtyJni.kt`；`SessionHostNative.engine()` 不可用时返回 `ENGINE_VSEAT`；`ZdPtyGateTest` 改为 `LegacyPtyRemovedGateTest`（断言 ZdJni 无旧 PTY 方法、`rust/zdjni` 无 legacy-pty/zd_pty/zd_session、`pty_api.rs`/`ZdPtyJni.kt` 已删、预编 `libzd_jni.so` 不含 5 个旧 PTY 导出）。
  - 安全门禁 `tools/check-security-gates.py` 新增生产 `libzd_jni.so` 零旧 PTY 导出 + 虚席必需导出断言；`PROVENANCE.md` §4 与 `rust/zdjni/build.rs` 源码指纹同步。
  - 重编产物（云主机 rustc 1.101.0 + NDK r27c，16KB 页对齐）：生产 `libzd_jni.so` 9,640,776 B / `3505a2c8e5f9d352f333e0558ced5be3edf51c8728d5ccebbe1cb08546d0d5b6`（JNI 导出 84 项，源码指纹 `68833442310b026b48e4147399407490967aec9c33814ea6ab339d38f3a004d6`）；QA `vseatqa/libzd_jni.so` 9,600,600 B / `af8501752c90d97cac9902c356f411a06d9e849296e543407a17ed4a25181af2`（导出 81 项，无 `prootExec`）。`libzd_proot.so`（550,120 B / `3d5c6f56…f49d97`）与 `libzd_sv_launch.so`（210,976 B / `5b904615…5b1399`）本批未改。
- **冻结/保留边界（不伪称已全删）**：
  - `rust/pty`（`zd_pty`）与 `rust/session`（`zd_session`）源码留在仓内作冻结档案，不再编入 `libzd_jni.so`、不进 APK；CI 历史单测保留作防回潮，不再新增功能。`tools/zd-sv/zd_sv.c`、`zd_vseat_seat.h` 等 C oracle 保持冻结，不重编、不维护。
  - **`rust/proot` / `libzd_proot.so` 暂未完全删除**：`rust/core/src/acpsession.rs`、`acpterm.rs`、`agentstore.rs`（AppImage 解包）与 `prootexec.rs`/管家软件面板仍以 `libzd_proot.so` 执行一次性 guest 命令；删除会使 ACP 原生会话、软件管理、Agent 安装失效。故本批只把它退出终端会话引擎并停止功能扩展，`libzd_proot.so` 继续随包仅供上述过渡路径，安全门禁/单测暂保留；后续用虚席一次性执行通道替换 ACP/ProotExec/AppImage 后，再删除 `rust/proot`、`libzd_proot.so`、`ProotBinaries.PINNED` 与 proot CI/矩阵门禁。该阻塞项已登记为本节欠账。
- **验证**：云主机 `rust/zdjni` host 单测 25/25 通过；生产 + `vseat-qa` aarch64-linux-android release 交叉编译通过；`check-security-gates.py`、`check-unsafe.py`（604 处/465 SAFETY）、`check-purity-and-deps.py`、`jni_bridge_manifest.py --check`（84 项）、`check-proot-matrix.py`（62/63/13）、`tools/zd-sv/check-declarations.sh`（47 文件）、`git diff --check` 全 PASS；云主机无 Android SDK，Kotlin/Gradle 编译与单测未在本地跑，由 CI 验证；未跑真机、未改 versionCode/versionName、未打 tag/发版。
- **后续闭合**：上述“`rust/proot`/`libzd_proot.so` 暂未完全删除”欠账已在 §6.66 闭合（2027-01-02，`rust/proot` 冻结为源码档案，`libzd_proot.so` 已删除，一次性 guest 执行改走 `GuestExec` + `libzd_sv_launch.so`）。


### 6.66 proot 彻底切除：一次性 guest 执行统一迁到虚径启动器（2027-01-02，基线 `2e3cf1d`）

- **用户决策（2027-01-02）**：未完成的 proot 依赖迁移直接在云主机完成；从此以后 APK 不再包含 proot 和内核 PTY，只维护 Rust 虚径（`zd_sv` + `zd_sv_launch`）和虚席（`zd_vseat`）。C 语言版虚径/虚席不维护、不推送。
- **Rust 迁移**：
  - 新增 `rust/core/src/vseat_exec.rs`：`plan_vseat(...)` 封装 `zd_vpath_launch::{LaunchConfig, LaunchRequest, plan_launch}`（`fake_root=true`，`ws_shared`/`storage_granted` 取共享存储，workspace/store 为空回退 `home/.zhengdao/workspace`、`home/.zhengdao/store`），返回 `program/args/cwd/env`，`args[0]=libzd_sv_launch.so`，env 含 `ZD_SV_ROOT`/`ZD_SV_BINDS`/`ZD_SV_FAKE_ROOT`；`rust/core/Cargo.toml` 新增 path 依赖 `zd_vpath_launch`，锁文件同步。
  - `prootexec.rs` 改名 `guestexec.rs`：`build_plan` / `build_appimage_extract_plan` 接收 `launcher_bin, rootfs, home, workspace, store_root, shared_storage, ...`，不再拼 proot `--kill-on-exit/-0/-r/-w/-b` 参数；固定 env、AppImage/路径校验、超时/取消/进程组逻辑保留。
  - `acpsession.rs`、`acpterm.rs`：ACP 原生会话与 ACP terminal 改走 `vseat_exec::plan_vseat`；`Conn.proot_bin` 改名 `launcher_bin`；无安装程序时回落 `/usr/bin/<program>`；错误文案改“虚径启动器不存在”。`agentstore.rs`：`extract_direct_with_proot` 改名 `extract_direct_with_launcher`，`agent.extract` 第 4 段 payload 扩为 `dest\tsha\tlauncher\tworkspace\tstore\tshared`，错误文案改虚径启动器。
  - `lib.rs` 导出 `guestexec`/`vseat_exec`；`workbench.rs` 引擎进程识别改 `libzd_sv_launch.so/zd_sv_launch`；`tools/unsafe-baseline.tsv`/`check-unsafe.py` 路径改 `guestexec.rs`（4 处 unsafe/总计 604 处不变）。
- **JNI/产物**：`rust/zdjni/src/prootexec_api.rs` 改名 `guestexec_api.rs`，导出 `guestExecStart`（`(String,String,String,String,String,Z,[String],J,J)J`）/`guestExecCancel`/`guestExecRelease`；`vseat-qa` 编译期排除 `guestexec_api`；`tools/jni-bridge.tsv`、`ZdJni.kt`、`bridge_generated.rs`、`docs/JNI-BRIDGE.md` 重新生成，桥仍 84 项。删除 `terminal-core/src/main/jniLibs/arm64-v8a/libzd_proot.so`；合并上游 `33fb81a`（虚席 guest 环境准备 + Agent 镜像链）后重编生产 `libzd_jni.so` 9,657,664 B / SHA-256 `234d59f04849d4976525aedbf43031364cb626631bb7333f83f01e66edb3374f`（源码指纹 `zd-jni-source:7b934d615a6f296a9b1a6d8770bdeeec4ed8a2c87dc3f3e77c14215f8d8921d8`，84 导出、含 `guestExecStart`、不含 `prootExec`）；QA `vseatqa/libzd_jni.so` 9,617,024 B / SHA-256 `963bc679d5516953e0174895f6d81e08ad0cda911f157b3d85be8a37bb396214`（81 导出、不含 `prootExec`/`guestExecStart`）；两者 4 个 `PT_LOAD` 均 `p_align=0x4000`。`libzd_sv_launch.so` 未改（210,976 B / `5b9046154bc1ebe74896f7f823e93ac95f6d3b715d890b675508b060ce5b1399`）。
- **Kotlin/构建/门禁**：`ProotBinaries.kt`→`VseatBinaries.kt`（`PINNED` 仅钉 `libzd_sv_launch.so`，`launcherSo`/`nativeLibDir`）；`ProotExec.kt`/`ProotExecNative.kt`→`GuestExec.kt`/`GuestExecNative.kt`；`AcpNative.start` 参数改 `launcherBin`，`AcpSessionActivity`、`AgentCardsScreen`、`WorkbenchScreen`、`TerminalManagerPanel`、`AgentStore.extractDirect` 全部改传 `libzd_sv_launch.so`/workspace/store/shared；`SessionManager` 删除 `VseatCutover.ENABLED` 旧分支与 `ProotLauncher.buildLaunchPlan` 调用，恒走虚席；`ProotLauncher` 仅保留 rootfs URL/`LaunchPlan`/`storageGranted`/`sharedCacheBindings`；`RuntimeLaunchCodec` 删除未再使用的 `encodePayload`/`optHex`。`rust/build-android.sh` 只构建/安装 `libzd_jni.so`，`app/build.gradle.kts` 防御式排除 `**/libzd_proot.so`；CI 移除 `rust/proot` 单测、`check-proot-matrix.py` 与 `proot-integration-arm64` job。`tools/check-security-gates.py` 禁止生产/QA 任何 `libzd_proot.so`、只允许 `libzd_jni`/`libzd_sv_launch`、核对 `VseatBinaries.PINNED`、禁止 `ProotBinaries/ProotExec` 残留、生产库禁止 `prootExec` 并要求 `guestExecStart`、QA 禁止 `guestExec*`。删除 `ZdProotGateTest.kt`，新增 `ProotRemovedGateTest.kt`（5 组门禁）；`ProotLaunchRulesTest` 旧启动器源门禁改为断言已无 `runtime.prepare_launch`/`encodePayload`/`KnowledgeBase.refresh`；“`RuntimeGoldenTest` 应写落点”改为直接核对 `KnowledgeBase` 的 `F_AGENTS`/`F_CLAUDE` 常量（旧 `ProotLauncher` 死分支删除后 `KnowledgeBase.refresh(context)` 调用点已不在生产源内，写入实现仍在 `KnowledgeBase.kt`）。`PROVENANCE.md`、`AGENTS.md`、`README.md` 同步；`rust/proot` 保留为冻结源码档案（不再构建/打包），`tools/proot-*` 历史脚本留档但 CI 不调用。
- **验证（实跑）**：
  - 合并边界：本方提交 rebase 到 GitHub `main` `33fb81a` 之上（上游三个提交：`cd6f7c0` 虚席 guest 环境准备 + Agent 直链镜像链、`2ea924e`/`33fb81a` 重建指纹 `1684319f` 的 `libzd_jni.so`）；`SessionManager` 保留上游「虚席起会话前 `prepareGuestEnvForVseat`」并删除旧 `VseatCutover.ENABLED` 分支，`AgentCardsScreen` 保留镜像链改动并改 `GuestExec`，`README` 保留上游镜像修复条目；合并后 Rust 源码变化故按新树重编生产/QA `libzd_jni.so` 并更新 `PROVENANCE.md` §4（生产 9,657,664 B / `234d59f0…3374f`，QA 9,617,024 B / `963bc679…96214`，源码指纹 `zd-jni-source:7b934d61…21d8`；`libzd_sv_launch.so` 未改）。
  - 云主机 Rust：`rust/core` `cargo test --quiet --locked` → 333 项（330 passed + 3 ignored）+ 集成 5 passed；`rust/zdjni` `cargo test --quiet --locked` → 25 passed。
  - Windows（临时共享克隆，最终提交 `3ed8245`）：`:native-core:compileDebugKotlin`、`:terminal-core:testDebugUnitTest`（440 tests / 0 failed / 94 skipped）、`:app:testDebugUnitTest`（167 tests / 0 failed / 1 skipped）、`:app:assembleDebug` 全通过；APK `lib/arm64-v8a/` 仅 `libandroidx.graphics.path.so`、`libzd_jni.so`、`libzd_sv_launch.so`（无 `libzd_proot.so`）；`check_jni_signatures.py` → 84 个 JNI 方法名与完整描述符一致。
  - 静态门禁：`check-security-gates.py`、`check-unsafe.py`（605 处/466 SAFETY/24 模块）、`check-purity-and-deps.py`、`jni_bridge_manifest.py --check`（84 项）、`zd-sv/check-declarations.sh`（47 文件）、`git diff --check` 全 PASS。
- **CI（推送后核对）**：GitHub Actions run `53247970934`（head `3ed8245d2dcae97ced0834b82e05784428690b27`）`completed/success`，`build` job 全部步骤 `success`（Debug APK 编译、两模块单测、9 个 Rust crate 单测、soak、aarch64 `zd_jni` 交叉编译与导出符号、语言纯度、unsafe、JNI 桥清单、JNI 描述符、安全边界门禁、16KB 页对齐、许可证三件门禁），无失败注解。
- **未做/边界**：未改 `versionCode`/`versionName`、未打 tag、未发 Release、未跑真机；`rust/proot` 仅冻结未物理删源码，历史 `tools/proot-*` 未删除但不再进 CI/构建/APK。

### 6.67 虚径/虚席健壮化批次（2027-01-02，基线 `63825af`）

- **范围**（2027-01-02 只读审查 A1–A5 + B1–B3 与卫生项）：
  - **A1 座位页锁 owner 死亡恢复 + 读写退避**：共享页 `OFF_LOCK` 由 0/1 改为存 owner pid（偏移/布局不变）；`rust/zd_vseat/src/unix.rs`（host）与 `rust/zd_sv/src/vseat.rs`（guest）写锁获取失败时检查 owner 进程是否仍存活（`/proc/<pid>/stat` 状态非 Z/X；host 在 `pre_exec` 传 `recover=false`，不做文件 IO/分配），确认死亡即 CAS 强拆并把奇数 seq 补成偶数；读方重试 1024→16384、每 64 次 `yield_now`/`sched_yield`，写方重试 10000→20000 并让出 CPU；`pid<=1` 保守视为存活（兼容旧 0/1 锁值与 init）。
  - **A2 exec 杀兄弟线程的 SIGSYS 可识别**：`scan_task_tids` 由 `tgkill` 改 `rt_tgsigqueueinfo(SIGSYS, si_code=SI_QUEUE, si_pid=tgid, si_sigval=ZD_EXEC_KILL_MAGIC)`；`sigsys_handler` 先按 `si_code==SI_QUEUE && magic && si_pid==getpid()` 判 exec-kill 并 `NR_EXIT` 当前线程，再走 kill_owner/guest 虚拟处置——超时路径清零 kill_owner 后迟到的信号仍终止目标线程，不会落入 guest 的 SIGSYS 处置。
  - **A3 exec 锁总超时**：`exec_lock_acquire` 2500×2ms≈5s 超时返回 `-EAGAIN`（原为持锁者非 zombie 时无限等待）。
  - **A4 流控序号单事务递增**：guest 新增 `seat_bump_u32`（`TCFLSH`/`TCSETSF`/`TCSBRK`）、host 新增 `SharedSeat::bump_u32`（`bump_eof_seq`），消除并发 read-modify-write 丢事件。
  - **A5 AT_RANDOM 缺失 fail-closed**：`rust/zd_sv/src/init.rs` 不再回落固定 `[0x5a;16]`，改 `getrandom(278)` 取 16 字节，失败 `abort()`。
  - **B1–B3**：`filter.rs` BPF 指令槽与 jt/jf 偏移越界检查（超限返回 -1）+ 指令预算测试；`userptr.rs` 页大小校验（2 的幂且 ≥4096，否则 4096）+ 单测；`rust/zdjni/src/vseat_backend.rs` `VseatHost::resize_with_cells` 失败回滚 `total_cols/total_rows`。
  - **卫生**：`SharedSeat::create` 失败路径删除 fallback 文件；`init_binds` 长度校验前移到 open 之前（不泄漏内部 fd）；删未用常量 `STATE_REL_FLUSH_SEQ` 与死变量 `zh`。
- **产物重编（Windows rustc 1.99.0 + NDK r27.2.12479018，16KB 页对齐，`--remap-path-prefix` 清理构建机路径）**：
  - 生产 `libzd_jni.so` 9,678,976 B / `34366976cfb509ce6698b69c002f86cbf74f12c0eadca5c34bbc40f28655b2d1`、QA `libzd_jni.so` 9,637,088 B / `3a885e4ea9517ecfee259b1a6669fc8b5b3e2c6dd31743df60e9a5004848258c`（源码指纹 `zd-jni-source:4b08c0d6…9c589`）；生产/QA `libzd_sv_launch.so` 212,720 B / `5ed9b619a9c8f2d2606d1463c03413323cfa66b477076e6254189838f67d39ee`；`VseatBinaries.PINNED`、`PROVENANCE.md` §4 同步。
- **验证**：本机 `rust/zd_sv` host 单测 54 passed、`zd_sv` aarch64 `ffi,pure,embed` 编译通过；`rust/zd_vseat` 的 unix 单测在 Windows 不编译（由 Linux CI 覆盖）；`check-security-gates.py`、`check-unsafe.py`、`check-purity-and-deps.py`、`jni_bridge_manifest.py --check` 全过。**真机行为未跑**（A1/A2/A4 运行时路径待 CI 与后续真机验证）；`versionCode`/`versionName` 未改、未打 tag、未发版。

### 6.68 rootfs 支撑、现代工具链与虚径入口加固（2027-01-02，基线 `5b7932d`）

- **范围**：按 2027-01-02 只读审计在云主机修复可落地的 P1/P2 BUG 与加固项：T30 overlay、rootfs 构建断言、ACP/GuestExec 环境自愈与 npm 镜像、ACP `/workspace` cwd、apt/dpkg 超时与恢复；不触碰版本号/Release/真机。
- **合并说明**：上游 `5b7932d` 已占用 `§6.67`（虚径/虚席健壮化批次），本批记录顺延为 `§6.68`；rebase 冲突仅 `PROVENANCE.md`、账本章节与两个 `libzd_jni.so`，二进制在合并后按最终树重新编译覆盖，`libzd_sv_launch.so` 与 `VseatBinaries.PINNED` 保留上游值。
- **修复与最小回归**：
  - **T30 Debian 13 rootfs 适配层**：新增 `rust/core/src/rootfs_overlay.rs`（唯一清单：`etc/apt/apt.conf.d/99zhengdao`、`usr/sbin/policy-rc.d`、`etc/dpkg/dpkg.cfg.d/zz-zhengdao`，含权限/SHA-256/仅 Debian 13 适用）；`install::write_marker_file` 在安装/增量升级落标记前重放，`runtime_launch::guest_env_scripts_ensure` 每次环境准备时校验/自愈，父目录逐段 `O_NOFOLLOW` 拒绝软链、目标软链替换不跟随、临时文件+rename 原子写。单测覆盖摘要一致、跳过非 13、幂等、被篡改修复、软链目标/父目录拒绝、安装标记路径重放、`build-rootfs.sh` 路径门禁清单一致；`build-rootfs.sh` 新增 `dpkg-query -S` 冲突门禁、实建 `python3 -m venv` + venv 内 pip 断言、`npm/npx` 与 `infocmp xterm-256color` 断言。
  - **统一 guest 环境自愈**：`runtime_launch::ensure_guest_env_scripts` 供 ACP（`acp.start` 后）与 GuestExec（`guestexec_api::guestExecStart` 计划校验后）复用，仅做 DNS/uv/npmrc/overlay/profile.d 幂等准备，不清理 `/tmp`、不消费启动横幅；空工作区不再把 `.ignore` 写到宿主相对路径；`~/.npmrc` 自动写默认 `https://registry.npmmirror.com`（已有自定义 registry 不覆盖）；`~/.inputrc` 自动启用 bracketed paste（有 `/etc/inputrc` 时 include 保留默认）。
  - **ACP `/workspace` cwd**：`acpsession::valid_cwd` 允许 `/root` 与已挂载 `/workspace` 子树（拒绝 `..`/重复斜杠），`build_acp_plan_ex` 与 `acp.new_session` 校验 `/workspace` 必须已挂载；`AcpSessionActivity` 有工作区时默认 cwd 用 `/workspace`（无工作区回落 `/root`），两个 `newSession` 调用点同步传 cwd。
  - **apt/dpkg 超时与恢复**：`guestexec::MAX_TIMEOUT_MS` 300s → 900s；软件管理/Agent 安装卸载调用同步 900s（刷新索引 300s）；`guestexec` 白名单新增唯一形态 `/usr/bin/dpkg --configure -a` 并纳入全局 apt 锁，`software::plan_action("repair")` 产出该固定 argv；超时后管理面板与 Agent 页自动尝试 `dpkg --configure -a` 并把结果写入日志/状态提示。
- **验证（实跑）**：合并边界：本批 rebase 到 GitHub `main` `5b7932d`（虚径/虚席健壮化批次 `§6.67`）之上，保留上游健壮化改动与本批修改；合并后云主机 `rust/core` 单测通过（根集成 5 passed、无失败）、`rust/zdjni` 25 passed、`rust/zd_vseat` 56 passed；`check-security-gates.py`、`check-unsafe.py`（605 处/466 SAFETY/24 模块）、`check-purity-and-deps.py`、`jni_bridge_manifest.py --check`（84 项）、`zd-sv/check-declarations.sh`（47 文件）、`git diff --check`、`bash -n rootfs/build-rootfs.sh` 全 PASS；Windows 临时克隆 `:native-core:compileDebugKotlin`、`:terminal-core:testDebugUnitTest`、`:app:testDebugUnitTest`、`:app:assembleDebug` 全通过（BUILD SUCCESSFUL）。云主机 rustc 1.101.0 + NDK r27c 在合并后的树重编并同步 `PROVENANCE.md` §4：生产 `libzd_jni.so` 9,671,192 B / SHA-256 `6fa2b41036be4dae8e5490c9e7dd8c78e5073a5c342d339fb4e862fe9a39f007`，QA `vseatqa/libzd_jni.so` 9,626,056 B / `c22e499b0c6258a9eaf293fdb5286f1d8a301ce0dfe1bca6b6e4408fd187856d`，两者源码指纹 `zd-jni-source:bc2061f65d231df071625fac678919d43056a5e90297a087395b782f0a9addc2`；`libzd_sv_launch.so` 沿用上游健壮化版 212,720 B / `5ed9b619…39ee`（本批未改）。旧 `rust/core` 全量单测首次出现一次 `zdhttp::tests::segment_failure_wakes_stalled_workers_promptly` 时序抖动失败，单测复跑与全量复跑均通过。
- **未做/边界**：未重建/签发 rootfs（App 三处 URL 仍指 `rootfs-13.8-2026.12.19`，旧包工具链缺口仍在，需明确授权后跑 RootFS Build 并切 URL，A9 留账）；未做真机 `apt update/install`（postinst）联网冒烟与真机验收；T33 vseat 写策略沙箱/密钥隔离、Agent 安装脚本钉哈希未开工（属产品安全边界立项，非本轮 bugfix）；未改 `versionCode`/`versionName`、未打 tag/发 Release。

### 6.69 主题色彩查询闭环（G1/G2/G3，2027-01-02，基线 `011ebe2`）

- **G1 OSC 颜色查询响应**（`rust/vt/src/emulator.rs`）：`OSC 4;<idx>;?`、`OSC 10/11/12;?` 此前被静默丢弃，导致 neovim 0.10+ 自动明暗检测、fzf/zsh 主题脚本退化到猜测。现按 xterm 口径以 `rgb:RRRR/GGGG/BBBB`（8bit→16bit ×0x101）回当前色，BEL 结尾，经既有 `output.write` 通道写回 guest 侧输入（与 DA1/DA2/DSR 同通道）；非法索引/非数字索引不响应，查询不改色不触发 colors_changed。配套单测 `osc_color_queries_respond_with_current_rgb`（`rust/vt` 99 passed）。
- **G2 COLORFGBG 兜底**（`rust/core/src/ops.rs`）：`proot_env_entries` / `proot_fallback_env` 各加 `COLORFGBG=15;0`（App 终端背景恒深色 → 白字黑底），供无法走 OSC 查询的程序推断明暗；`fixtures/runtime/launch_plan.golden.json` 三个场景同步（golden 为精确顺序比对）。ops 单测更新长度断言并新增 fallback 断言（`proot_env_has_truecolor`、`proot_fallback_env_has_truecolor_and_colorfgbg`）。
- **G3 色彩链路回归测试**：`rust/vt` OSC 查询单测（见 G1）；`rust/zd_vseat/src/ldisc.rs` 新增 `escape_sequences_pass_through_untouched`（真彩 SGR/OSC 字节在 raw 与 canonical 行规程下原样透传、OPOST 只加 \r 不动 ESC；`zd_vseat` 47 passed）。
- **产物重编**（Windows rustc 1.99.0-gnu + NDK r27.2.12479018，16KB 页对齐，`--remap-path-prefix` 清理构建路径）：生产 `libzd_jni.so` 9,677,024 B / `1bc2d402…3564`、QA 9,634,768 B / `9a56a785…913d`（源码指纹 `zd-jni-source:1d9652e0…b739`），PROVENANCE §4 两行同步；`libzd_sv.so` / `libzd_sv_launch.so` 未动（zd_sv/zd_sv_launch 本次无改动）。
- **验证**：本机 `zd_vt` 99 passed、`zd_vseat` 47 passed；`check-security-gates.py`、`check-unsafe.py`（605 处）、`check-purity-and-deps.py`、`jni_bridge_manifest.py --check` 全过。本机 Windows 因 host 工具链缺 `as.exe`（windows-sys 导入库需 dlltool）无法跑 `rust/core` 测试——G2 的 golden 比对与 ops 断言由 CI（ubuntu）`cargo test` 定论。真机未跑（OSC 查询响应的 guest 侧行为待真机验收）。versionCode/versionName 未改、未打 tag、未发版。

### 6.70 Agent 页 Claude Code 切官方签名 apt 包渠道（2027-01-02，rebase 基线 `3efaf73`）

- **合并说明**：上游 `572740c` 已占用 `§6.69`（主题色彩查询闭环），本批顺延为 `§6.70`；rebase 期间上游又提交 `45e24c2`（修正 `runtime_launch` 环境数断言并重编），本批回基到 `45e24c2` 后重新编译产物，并顺延回基到 `3efaf73`（仅 README 状态区文档改动）；冲突仅 `PROVENANCE.md` 与两个 `libzd_jni.so`。最终 diff 不含 `rust/core/src/runtime_launch.rs`（采用上游修正版）。
- **需求**：用户确认三个 Agent 中只有 Claude Code 有官方 `.deb` 分发后，要求把 Agent 页 Claude Code 从官方 curl 安装脚本改为官方签名 apt / `.deb` 包安装与卸载。
- **Rust（`rust/core`）**：
  - 新增 `aptrepo.rs`：固定登记表仅允许 `claude-code`；`ensure_agent_repo(rootfs, pkg, proxy)` 从 `https://downloads.claude.ai/keys/claude-code.asc` 下载官方签名密钥（经 `zdhttp::fetch_bytes`），内置指纹 `31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE`，成功后才写入受控 keyring `etc/apt/keyrings/claude-code.asc` 与 `etc/apt/sources.list.d/claude-code.list`（`deb [signed-by=...] https://downloads.claude.ai/claude-code/apt/stable stable main`，0644）；已有密钥指纹匹配时跳过下载。`remove_agent_repo` 只删这两个受控文件，缺失忽略、遇目录拒绝、遇软链不跟随。内置纯 std OpenPGP ASCII armor + CRC24 + 首公钥包 v4 指纹（SHA-1）校验。
  - `rootfs_overlay.rs` 新增 `write_managed_bytes`（同内容同权限跳过、父目录逐段拒软链、原子替换软链目标、目标为目录报错）；`software.rs` 新增 `installed_version`（读 dpkg status）、`software.installed_version`/`software.ensure_apt_repo`/`software.remove_apt_repo` 调度；`agents.rs` 对 `channel=="apt"` 且 `aptPackage` 非法的条目剔除；`ed25519.rs` 真实清单验签回归锁同步新签名。
  - 单测覆盖离线测试公钥的 armor/CRC24/v4 指纹、已有匹配 key 跳过、移除 source/key、目录/未知包拒绝、清单清洗、dpkg 版本读取；最终树 `rust/core` 342 passed + 3 ignored + 集成 5 passed，`rust/vt` 99 passed、`rust/zd_vseat` 57 passed、`rust/zdjni` 25 passed。
- **清单**：`rootfs/agents.json` Claude 条目改 `channel=apt`、`aptPackage=claude-code`、`version=2027.01.02`、`entry=/usr/bin/claude`、`files=[]`，移除 `installCmd`；`rootfs/agents.json.sig` 用发布侧 Ed25519 密钥重签并通过 `sign-agents-manifest.py --verify`（正文 SHA-256 `54683669…844f0`）。
- **Kotlin**：
  - `SoftwareNative` 新增 `installedVersion`/`ensureAptRepo`/`removeAptRepo` 薄桥。
  - `AppState.agents` 合并签名清单与出厂 Claude 时查询 dpkg 版本；删除 `claude-code → @anthropic-ai/claude-code` npm 隐式映射；出厂 Claude 配置改为 apt 渠道并兼容旧脚本安装路径识别。
  - `AgentCardsScreen` apt 分支：先 `SoftwareNative.ensureAptRepo` 准备官方源，再 `SoftwareNative.plan(rootfs, "update_lists")` + `GuestExec.run(..., 300_000)`，失败显式报错不降级到 curl；已装则 `update`，未装或旧脚本迁移走 `install`；超时复用 `recoverDpkgAfterTimeout`；成功后以 `installedVersion != null` 校验并清理旧脚本 home 路径；卸载仅对 dpkg 已装包执行 `apt purge`，随后 `removeAptRepo` 并清理旧脚本。
  - `AgentManifest` 缓存键升为 `verified_body_v2`/`verified_at_v2`，强制重拉签名清单，避免旧缓存 script 渠道覆盖出厂 apt 配置；`AgentRepository.recordVersion` 对 apt 渠道按清单版本记账，避免 dpkg 真实版本（如 `2.1.x`）导致更新按钮常亮。
  - `AgentCardWiringGateTest` 新增 Claude 官方 apt 渠道静态门禁；`AgentInstaller.SCRIPT_URLS` 保留 Claude 脚本映射仅用于旧缓存清单回退。
- **产物与门禁**：
  - 云主机 rustc 1.101.0 + NDK r27c 在 rebase 后最终树（`45e24c2` 之上）重编：生产 `libzd_jni.so` 9,709,424 B / SHA-256 `f53cf69beac6528635d6f8ccc5c96d6f4aa2dfbcf1abb4365bd37b5982e61ecc`；QA `vseatqa/libzd_jni.so` 9,668,368 B / SHA-256 `6fe90855bcbe42121dec01d1d561b9e4857191e9e3e5f111a33c5cd7fdfae417`；两者源码指纹 `zd-jni-source:b2c1616074b8f4b777d810b17bfa09d565dbcd4315d68423b9d9b5714c42b76a`，4 个 `PT_LOAD` 均 `p_align=0x4000`；`PROVENANCE.md` §4 同步，`libzd_sv_launch.so` 未改。
  - 验证：`check-security-gates.py`、`check-unsafe.py`、`check-purity-and-deps.py`、`jni_bridge_manifest.py --check`、`zd-sv/check-declarations.sh`、`check_jni_signatures.py`、`git diff --check` 通过；Kotlin 编译/单测由 CI 验证（云主机无 Android SDK）。
- **边界与未验**：云主机访问 `https://downloads.claude.ai/keys/claude-code.asc` 返回 503 上游超时，无法在云主机实测真实官方密钥下载、真实 apt 仓库解析/安装与 arm64 包内容；现有检测以 dpkg status 为准，`entry=/usr/bin/claude` 为官方文档假设，待可联网环境/真机验；未重建/签发 rootfs（A9 留账）；未改 `versionCode`/`versionName`、未打 tag/发 Release。

### 6.71 v0.2.9 发版记录（2027-01-02）

- **版本 / 提交**：`0.2.9` / `versionCode 30`，提交 `5d0920d`（`release: v0.2.9`），tag `v0.2.9`；GitHub Release 已发布（非 draft / 非 prerelease，`releases/latest` 实测为 `v0.2.9`），资产 `zhengdao-term-0.2.9-arm64.apk` 11,054,565 B。
- **内容**：彻底切除 proot 与内核 PTY（APK 不再含 `libzd_proot.so`），一次性 guest 执行统一走 `GuestExec` + `zd_vpath_launch` + `libzd_sv_launch.so`；修 v0.2.8 的 hostname / guest 环境准备回归，安全审计修复、OSC 颜色查询、Claude Code apt 渠道、Hermes 1.1.3、虚径/虚席健壮化、rootfs overlay / ACP cwd / apt-dpkg 超时恢复等（§6.64–6.70，PROVENANCE 第 65 条）。
- **校验**：APK 11,054,565 B / SHA-256 `c40b782b99dcca78839c4f3bb69717fde4608daeb41f1150530eccd77295d09b`；签名证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`；`aapt2` package `com.example.zhengdao.term` versionCode 30 / versionName 0.2.9 / targetSdk 36 / arm64-v8a；APK 内 3 个 .so：`libzd_jni.so` 9,709,424 B / `f53cf69beac6528635d6f8ccc5c96d6f4aa2dfbcf1abb4365bd37b5982e61ecc`、`libzd_sv_launch.so` 212,720 B / `5ed9b619a9c8f2d2606d1463c03413323cfa66b477076e6254189838f67d39ee`、`libandroidx.graphics.path.so` 10,096 B，均 0x4000 对齐；无 `libzd_proot.so`；两份自研 .so 与仓内一致；6 份许可资产与仓内逐字节一致。
- **本地测试 / 门禁**：`.\gradlew.bat :app:testDebugUnitTest :terminal-core:testDebugUnitTest :app:assembleRelease --console=plain` → BUILD SUCCESSFUL（4m24s，242 actionable tasks：167 executed / 75 from cache，config cache stored）；JUnit XML 新生成：app 24 套件 / 168 例 / 0 失败 / 0 错误 / 1 跳过（mtime 2027-01-02 16:15:29）；terminal-core 57 套件 / 440 例 / 0 失败 / 0 错误 / 94 跳过（16:14:51）。静态门禁 check-purity-and-deps、check-unsafe（605 处/466 SAFETY）、jni_bridge_manifest --check（84 项）、check_jni_signatures（84 个方法）、check-security-gates、zd-sv/check-declarations（47 files）全 rc=0。
- **CI**：run `53271284348`（`5d0920d`）`build` success。F-Droid：release 事件 run `53272019390` success；`fdroid-repo` head `64acee4f`（`fdroid-repo: publish 0.2.9 (versionCode 30)`），index-v1.json 实测最新 `0.2.9 / versionCode 30`，size 11,054,565、hash `c40b782b…`；pages 部署 run `53272079720` success，公开 Pages index 已含 0.2.9 / versionCode 30。
- **真机**：PGT-AN10（Android 17 / API 37）从 0.2.8 覆盖安装 0.2.9 成功（`adb install -r`），`dumpsys package` 确认 versionCode 30 / versionName 0.2.9、`firstInstallTime=2027-01-02 00:24:27` 保持；本轮仅覆盖安装+版本确认。
### 6.72 v0.2.10「关于」与随包许可证文案修正发版记录（2027-01-02）

- **版本 / 提交**：`0.2.10` / `versionCode 31`，提交 `7222df2`（`release: v0.2.10`），tag `v0.2.10`；GitHub Release 已发布（非 draft / 非 prerelease，Latest = v0.2.10），资产 `zhengdao-term-0.2.10-arm64.apk` 11,054,857 B。
- **原因**：v0.2.9 发布后用户指出手机端「关于」与随包第三方许可证仍是旧引擎文案（proot / PTY）。本版只修文案与版本号，不改功能或原生库。
- **改动**：`term_settings_about_summary`（中/英文）与 `about_pending` 改为终端仿真、虚径 guest 引擎（zd_sv + libzd_sv_launch.so）、虚席会话宿主（zd_vseat）；根 `LICENSE` / `THIRD-PARTY-LICENSES.md` 与 `app/src/main/assets/licenses/` 副本同步（APK 不再包含 `libzd_proot.so`，当前自研原生库只列 `libzd_jni.so` 与 `libzd_sv_launch.so`，补充 v0.2.9 起不再打包旧引擎）；同步改 Workbench 环境体检副标题、Hermes 依赖记录提示 / 安装脚本、EnvSelfHeal 的旧 proot 措辞；`licenses/README.md` 加历史说明。
- **校验**：APK 11,054,857 B / SHA-256 `48ccadbd53710d0c68d9fa66a9ff15b2b902fe0a1fab89e0e20298a93f2c4f42`；签名证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`；`aapt2` package `com.example.zhengdao.term` versionCode 31 / versionName 0.2.10 / targetSdk 36 / arm64-v8a；APK 内 3 个 .so 与 v0.2.9 相同（`libzd_jni.so` 9,709,424 B / `f53cf69b…`、`libzd_sv_launch.so` 212,720 B / `5ed9b619…`、`libandroidx.graphics.path.so` 10,096 B），均 0x4000；解包实测 `assets/licenses/LICENSE.txt`、`THIRD-PARTY-LICENSES.md` 与仓根逐字节一致；`aapt2 dump strings` 确认新「关于」文案且无 proot / PTY 残留。
- **本地测试 / 门禁**：`.\gradlew.bat :app:testDebugUnitTest :terminal-core:testDebugUnitTest :app:assembleRelease --console=plain` → BUILD SUCCESSFUL（5m24s，242 actionable tasks：159 executed / 83 from cache）；JUnit XML 新生成：app 24 套件 / 168 例 / 0 失败 / 0 错误 / 1 跳过（mtime 2027-01-02 16:59:15）；terminal-core 57 套件 / 440 例 / 0 失败 / 0 错误 / 94 跳过（16:58:15）。静态门禁 check-purity-and-deps、check-unsafe（605 处/466 SAFETY）、jni_bridge_manifest --check（84 项）、check_jni_signatures（84 个方法）、check-security-gates、zd-sv/check-declarations（47 files）全 rc=0。
- **CI**：run `53276048344`（`7222df2`）`build` success。F-Droid：release 事件 run `53276932401` success；`fdroid-repo` head `bd0197a7`（`fdroid-repo: publish 0.2.10 (versionCode 31)`），index-v1.json 实测最新 `0.2.10 / versionCode 31`，size 11,054,857、hash 前缀 `48ccadbd…`；pages 部署 run `53276986267` success，公开 Pages index 实测含 0.2.10 / 31。
- **真机**：PGT-AN10（Android 17 / API 37）0.2.9 → 0.2.10 覆盖安装成功（`adb install -r`），`dumpsys package` 确认 versionCode 31 / versionName 0.2.10；手机设置 →「关于」页面实读到版本 0.2.10 与新的虚径/虚席说明（无旧 proot 文案）；「查看随包许可证」第一方许可与第三方声明两份正文在手机上都已是新文本（含 `libzd_sv_launch.so`、无“现 proot 引擎”旧句）。