# 证道终端 · 功能台账

> 本仓自 2026-10-28 起**自己记账**（此前记在主仓私有台账里）。
> 原则：**公开、朴素、可查**——这里记的是"终端这个 App 有什么、没有什么、哪些决定了不做"。
> 主仓只记"主仓的事"；终端的事以本表为准。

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
| 14 | **RootfsDelta 增量更新接通**：索引带 `patch{from,url,sha256,size}`，只补差异文件（约 59.5 MB，而非重下 200 MB）；Rust 侧对账 sha256，不符硬失败 | 0.1.12 `71bfd62` | 专项测试矩阵（含 PRoot 动态页大小）；资产已在 Release 上，**真机端到端仍待复测**（见 §三 T4） |
| 15 | **通用工作台五页签**（任务 / 环境 / 文件·服务 / 3D / Agent）＋ 终端体验修复（英文键盘联想、Hermes `python3` 符号链接、后台保活与 /proc 轮询按生命周期收口） | 0.1.13–0.1.14 | `WorkbenchScreen.kt`；软链接边界用 `canonicalFile` 判定 |
| 16 | **3D 工作台**：自研 `rust/scene3d`（wgpu ＋ 第一方数学与极简 GLB 解析，**不用 glam/gltf/serde、不用 egui**）——程序化人体换装、Loop 细分、XPBD 布料、Cook-Torrance PBR ＋ 程序化 IBL ＋ 阴影 ＋ SSS ＋ ACES/FXAA，三档（高模/LOD/经典）带面数与耗时读数 | 0.1.15 `0bc8051` → 0.1.16 | 纯逻辑 25 项测试；真机 90138 面、单帧 7.5–11.7 ms（`docs/验收-3D工作台-2026-12-18.md`） |
| 17 | **按四轮外部审查做安全与健壮加固**：glTF 路径/预算（预估前移、GLB 长度自洽）、GPU 适配器降级、SAF 导入限流＋原子落盘、预览三缓冲、四视图产物可回滚、危险命令文案改为「粗略提示」 | `acc4d4d` `bb9d27c` `b6b5924` | CI #115/#116/#117 全绿；真机 140 次拖动 ×3 轮：448 帧、Janky 0.22%、内存收敛 181→182 MB |

## 三、在做 / 待做

| # | 事 | 状态 | 备注 |
|---|---|---|---|
| T1 | **安装提速**：去掉下载后重复的全量 sha；Rust 不可用时**明确失败、不静默回退 Java 解压** | ✅ 已合并（2026-10-29 验收，见 `docs/验收-终端1-2026-10-29.md`）：分支内 65 套件／503 例／0 失败／0 错误／5 跳过；合入 main 后 69 套件／533 例／0 失败；六条负例逐条改红后还原 | 用户 2026-10-28：「原先 rust 解压超级快，回退了超级慢」。**实测校正**：机上 0.1.3 那个包里 Rust 是活的（`.so` 在包内、16KB 对齐、JNI 符号齐），所以那个包上并没有发生过回退；省掉的那遍哈希，拿设备上 200,223,802B 的缓存包量是 0.23s（shell 侧 toybox `sha256sum`）／纯读盘 0.17s ⇒ 「总时长降 ≥30%」在这条口径上做不到，要再快只能动解包本身（Rust 源，本批不许改）。真机三项读数与「改一字节被 ShaMismatch 拦下」还欠一次授权的设备跑 |
| T2 | **补设置页**（字体/重装/清缓存/镜像源/关于） | ✅ 已做并合入（266，`b206160`；报告 `docs/设置页-2026-10-28.md`） | 66 套件／517 例／0 失败；真机三处未拍满（清缓存读数／改字号生效／按下确认重装），复验步骤见报告 §4.4 |
| T3 | 索引验签的**真机实证**（改一字节被拒／删 `.sig` 被拒／正确通过） | 待授权（并入终端1 欠账：T1 设备读数／0.1.5 回退复验） | 原写「与 T1 同一条路，顺手验」——T1 做完发现**顺不了**：改缓存包那一字节会先被「缓存命中检查」那遍 `verifySha256`（`TerminalActivity.kt:1916`）挡下并触发重下，重下完的是好包 ⇒ Rust 解包内那遍 `ShaMismatch` 永远轮不到；走「本地包」入口也一样（`:1856` 先校验）。要让 `ShaMismatch` 真开口，得有个直接调 `CoreNative.extract(改过的包, 目标目录, 索引 sha)` 的探针（本仓没有 androidTest 源集），或者用另一个 `applicationIdSuffix` 的探针包（不碰她机上那个安装） |
| T4 | **rootfs 增量更新的真机端到端**：装机后走 `RootfsDelta` 打补丁到 13.8，验 `etc/zhengdao-rootfs.info` 的 distro 真的翻过来 | ✅ **已复测通过**（2026-12-18 21:22 真机 HONOR PGT-AN10） | 终端标题栏显示 `证道 - Debian 13.8`，会话首屏有 `[环境] 增量更新完成！`；13.8 发布链与设备侧增量安装两侧对上。残留：sha256 不符时的硬失败路径仍未真机验证（见 T3 同理，正常链路上轮不到） |
| T5 | 3D 工作台后续（正交相机、角色参数读档、Mali/PowerVR 兼容矩阵、长时发热曲线） | ❄️ **冻结**（用户 2026-12-18：「3D 的事以后再说」） | 缺口清单见 `docs/验收-3D工作台-2026-12-18.md` §五；解冻前不再往 3D 加功能 |
| T6 | **覆盖安装后首次开终端会失败一次**：屏幕报 `error creating /tmp/tmux-0/default (No such file or directory)` 后 `[Process completed - press Enter]`，再开一次即正常 | ✅ **已修**（2026-12-18 23:24 真机复验：`install -r` + `force-stop` 冷启动 ×5 轮全部一次成功） | 根因**不是** /tmp 目录没建：`zd_proot` 的 seccomp-SIGSYS 模拟路径（Android App 域会把 `set_robust_list` 等拦成 SIGSYS）模拟完没把该线程的 `in_syscall` 复位；seccomp TRAP 本就不产生 syscall-exit 停，于是该线程的下一次 syscall-entry 被当成 exit，此后整条线程“进/出”全错位——路径翻译在入口不再生效，tmux server 的 `bind()` 把未翻译的 `/tmp/tmux-0/default` 交给内核 → ENOENT。修前复现率约五成（冷启动后第一次常败、重开即好）。修复：`rust/proot/src/tracer.rs` SIGSYS 模拟成功后 `in_syscall=false`、`action=None`（随 `libzd_proot.so` 重建，`ProotBinaries.PINNED`/`PROVENANCE.md` 同步） |
| T7 | **hermes 报 `Error: Gateway inaccessible: unsafe_control_peer`** | ✅ **已修**（2026-12-18 23:29 真机复验通过） | 根因：`-0` 伪 root 下 guest `os.getuid()==0`，而 `getsockopt(SO_PEERCRED)` 内核回的是宿主 uid（10240），hermes gateway 客户端按 uid 校验对端即判 `unsafe_control_peer`。修复：`rust/proot/src/tracer.rs` 拦截 `getsockopt(SOL_SOCKET, SO_PEERCRED)`（arm64 nr 209），退出时把 `struct ucred` 的 uid/gid 改写为 0（pid 保留）。真机：对活的 `/root/.hermes/gateway.sock` 取 `SO_PEERCRED` → peer uid=0 / gid=0；`hermes gateway status` → `✓ Gateway is running (PID 4052)` rc=0；裸 `hermes` 输出里 `unsafe_control_peer` / `Gateway inaccessible` 计数均为 0（TUI 正常起，探针 20s 超时主动打断） |
| T8 | **两轮静态审查 23 项加固**（proot 12 + ptrace/probe 11）：scratch 槽位独占、ET_EXEC 映射不覆盖、ELF/栈/地址算术防溢出、vm_write 清 errno、正反向 tie-break 互逆、翻译失败 fail-closed、argv 超限报 E2BIG、dirfd 越界收紧、父/子状态与 tgid 兜底、probe 的 syscall-info 探测与位图、入口字节安全、auxv/随机数等 | ✅ **已修并验证**（2026-12-18 23:5x） | **A 真错**：① 槽位按 `tid&255` 改 `pick_free_slot` 独占分配（256 满回 EAGAIN，不覆盖）；② ET_EXEC 改 `MAP_FIXED_NOREPLACE`+落点复核，ET_DYN 仅在自己预约区间 `MAP_FIXED`；③ `p_vaddr+p_memsz`/对齐 checked，`p_filesz>p_memsz` 在 elf 解析即拒；④ `StackBuilder` 带 `floor` 越界返回 Err（loader 退 127），`getrandom` 失败不再用时间戳兜底；⑤ `vm_write` PEEK 前补 `clear_errno`。**B**：正反向等长 tie-break 统一按“后登记者胜”；所有 `set_regs` 失败与翻译失败改 `skip_syscall`+`Override(-errno)`（含 execve 改写出错）；`read_argv` 超 1024 报 E2BIG；dirfd 指映射外路径改 `EXDEV`。**C**：`kill_on_exit` 注释写明 EXITKILL 恒开只管正常退出；缺状态时从 `/proc/<pid>` 反查 tgid/cwd；`PTRACE_EVENT_CLONE` tgid 重试、仍失败按 clone 入口记下的 `CLONE_THREAD` 位区分线程/进程；**且若子线程的初始 SIGSTOP/首个 syscall-stop 先于父的 PTRACE_EVENT_* 到达，不再用父状态覆盖子已有状态**（真机线程压测 9/400 `err:2` ENOENT 的根因：父事件后到把子在途的 `in_syscall` 冲回 false，整条线程进出错位，open 不再翻译落宿主 → ENOENT）；`vm_*`/`read_cstring` 的 `addr+len` 全 checked；scratch 缺失回 ENOMEM、槽满回 EAGAIN 不再借 ENOENT。**D**：probe `ptrace_sysinfo` 改为 SEIZE(TRACESYSGOOD)→INTERRUPT→SYSCALL→syscall-stop 再 `GET_SYSCALL_INFO`（真机 selftest 由 0 变 1：`ptrace_sysinfo=1`）；位图加 `BIT_PROBE_OK` 区分“没跑成”；子进程用 libc `__errno` 不走 std；seccomp BPF 先校验 `AUDIT_ARCH_*`；新增 4 个纯逻辑单测 + 修正 ZdProbeGateTest 注释。**E**：`-r/-w/-b` 与 Rootfs 全程字节（`Rootfs::new_bytes`）；删除 6 个死 str API；auxv 用具名常量并透传 `AT_SYSINFO_EHDR`；`-b` 只在“`:` 后跟 `/`”时拆 host/guest。验证：proot 主机单测 15 例 + 入口 3 例全过；zd_proot 交叉编译 0 新警告；probe selftest 真机 6 项全 1；真机线程压测 15 轮×40 线程×50 次 open（30000 次）bad=0；300 线程同时占槽 ok=255 / EAGAIN(11)=45、释放后复用 bad=0；`hermes gateway status` 真机 ✓ running；libzd_proot.so 681056B `d75862db…5c68`、libzd_jni.so 6901960B `9cd6ec6f…ce9e`（指纹与源码一致）。**未覆盖**：`tracer.rs`/`loader.rs`/`linux.rs` 的 aarch64 行为只有真机端到端与 selftest 实测，Linux CI 未加 ptrace 行为测试；scratch 38/136MiB 只是虚拟地址空间，RSS 未实测 |
| T9 | **第二轮静态审查 16 项加固**（core/vt/pty/scene3d）：硬链 linkname 路径穿越、等待状态误报 0、宿主 PATH 回退、`chdir` 失败继续 exec、rename 降级丢硬链/mtime、sha 写盘失败不抛、越界软链静默占位、fork 后 fd 解析溢出、`sub_mod` 下溢、解析器 `unreachable!`、winsize 钳制不一致、tmp 删除竞态、`wait_path_gone` 超时不报错、双读取舍、gltf 上限注释 | ✅ **已修并验证**（2026-12-19） | **A 真错**：① `extract.rs` 新增 `resolve_hardlink_source`：硬链 linkname 按 tar 规范相对归档根解释并词法归一，拒绝空/等于根/出树，不再复用软链（链接所在目录为基）的 `link_stays_inside`；两阶段都只认归一后源路径；② `cleanup_partial` 文档写明调用方须持安装锁（Kotlin `RootfsInstaller.cleanupPartial` 用进程内 CAS 锁保证）。**B**：`wait_for` 在 `waitpid==-1`（非 EINTR）等失败时返回 `WAIT_FAILED=i32::MIN`，Kotlin 显示 `(wait failed)`；`env_path` 删宿主 PATH 回退；子进程 `chdir` 失败写 stderr 后 `_exit(1)`；`copy_tree_inner` 保留 mtime/atime 并在 Unix 按 `(dev,ino)` 用硬链复刻多硬链（symlink mtime 仍未保留）；`write_last_archive_sha` 改 `Result<bool, InstallError>`，JNI 抛 RuntimeException、Kotlin 记录告警不判安装失败；越界软链改全平台整包 `BadArchive`，不再空文件占位。**C**：`parse_fd_name` 改 checked 运算防 fork 后 panic；删冗余判断；`winsize::encode` 四项统一 `max(0)`；`ed25519::sub_mod` 改归约后比较相减，任意大数不下溢；vt parser 不可达分支改 `debug_assert!` 并忽略；`wait_path_gone` 超时改返回 `AlreadyExists` 错误。**D**：D1 保留“先哈希再解压”双读（安全优先，不改成边解边删树）；D2 仅补注释并真机 NDK 探针 `zd_mem192` 实测 192MiB 分配+触页成功（非 gltf 满载峰值）。验证：Linux VM `core` 99/99、`pty` 11/11（含 wait_for 已回收子进程、无 PATH 不借宿主、chdir 失败退出 1、fd 名溢出拒绝）、`vt` 86/86、`scene3d` 25/25；Windows Gradle `:terminal-core:testDebugUnitTest :app:testDebugUnitTest --rerun-tasks --offline` 73 套件/623 例/0 失败/0 错误/7 跳过；`zdjni` Android release 交叉编译通过，`libzd_jni.so` 6911912B `1ce2d202…54b3`（`PROVENANCE.md` 已同步）；`assembleRelease` 成功，APK 9222943B 真机 `install -r` 冷启动打开终端成功（4 个 zd_proot），真机 `zd_pty_selftest` 退出码 7/-15 通过。**未覆盖**：gltf 192MiB 仅分配探针、非完整解析峰值；B4 软链 mtime 未保留；真机未单独跑安装器硬链/mtime 落盘用例 |
| T10 | **第三轮静态审查 14 项加固**（core/zdjni/vt 边界）：storageaudit JSON 递归无深度上限、JNI 字符串数组按不可信 len 预分配、docx.extract_b64 无输入上限、进度回调一次失败永久熔断且每次 find_class、host_file_for_guest 未校验 `..`、guard 拦 panic 后对象半更新、`to_string_lossy` 字节安全、docx 每行 Vec<char> 放大与 unwrap、句柄表同线程重入死锁、kb scan_raw 截断标志与目录栈无上限 | ✅ **已修并验证**（2026-12-19） | **A**：storageaudit::Parser 加 depth 计数与 `>32` 拒绝（与 ops.rs 同口径，10 万层嵌套快速返回 None 不爆栈）。**B**：`read_string_array` 初始预分配封顶 4096（不再按 jint 直接分配）；`docx.extract_b64` 加 64MB base64 输入上限＋40MB 解码输出上限，预分配同时受两上限约束；进度回调失败后改 2s 冷却的半开重试（成功即恢复），`ZdJni` 类用 `Mutex<Option<GlobalRef>>` 缓存，不再每次 find_class；`host_file_for_guest` 改 `Option`：只接受 `/root` 或 `/root/...` 且逐段拒 `..`/NUL，不合法跳过该安装目录清理判断；`HandleTable::with` 捕获闭包 panic 后先把句柄从表摘除再继续 unwind，后续访问得到无效句柄而非半更新对象，`guard()` 注释说明不做事务回滚。**C**：JNI 字符串统一改 `String::from(JavaStr)`（按 CESU-8 正确还原补充平面字符，孤立代理项仍只能 U+FFFD；Java String 无法表达非法路径字节属接口固有限制）；docx `normalize` 改流式折叠不再每行 `Vec<char>`；去掉 `unescape_xml` 的 `unwrap`；`HandleTable` 用线程局部活动集检测同线程同 ID 重入并返回 None（不再死锁）；kb `scan_raw_with_limits` 在文件数/目录数上限触发时一律置 `truncated`（含 0 上限边界），新增 `MAX_SCAN_DIRS=10000` 同时限制访问目录数与待访问栈（`count_raw` 同步）。验证：Linux VM `core` 103/103、`zdjni` handles 6/6（含重入、panic 失效、并发）；Android release 交叉编译通过；`libzd_jni.so` 6940632B `186e6e29…8bea`，内嵌源码指纹 `4dd3b43c…5e9d` 与当前源码算得一致，`PROVENANCE.md` 已同步；Gradle 73 套件/623 例/0 失败/0 错误/7 跳过；`assembleRelease` 成功，APK 9228643B 真机 `install -r` 冷启动打开终端成功（4 个 zd_proot，无 FATAL）。**未覆盖**：`jni_support`/`callback` 为 Android-only，其单元测试未在真机执行，仅靠交叉编译与设备冒烟；进度回调半开恢复与类缓存未做真机故障注入；JNI 非法字节路径的固有损失未改变 |
| T11 | **ChatGPT 审查 7 项加固**（3 P1 + 4 P2）：proot syscall 替换失败 fail-closed；HandleTable panic 失效与等待线程隔离；gltf 外部 buffer TOCTOU/预算；JNI 数组/字符串/字节数组总预算；3D 工作台 Bitmap 所有权；PRoot scratch 握手解耦 `/proc` 与 VMA 命名；RootFS 复制/解包文件语义能力矩阵 | ✅ **已修并验证**（2026-12-19） | **P1-01**：`tracer.rs` 新增 `TaskState.fatal` / `apply_skip_result` / `override_ret`，所有 syscall 替换（getuid/getresuid/setuid/fchown/chroot/getcwd/readlink 等）失败置 fatal 且不 resume，事件循环 `kill_fatal_task` 杀整个线程组后正常收尸；新增 `syscall_rewrite_failure_is_fail_closed_not_override` 单测。**P1-02**：`handles.rs` 槽位改 `HandleSlot { valid: AtomicBool, value: Mutex<Option<T>> }`，闭包 panic 持锁置无效并摘除表项、锁外析构再 unwind；`remove/clear` 先置 invalid，等待线程拿旧 Arc 获锁后见失效返回 None；新增等待线程失效与 remove 延后析构测试。**P1-03**：`gltf_min.rs` 引入 `BufSource/PlannedBuffer`、`plan_buffers` + `read_planned_buffers`，预扫描即打开稳定文件句柄（`O_NOFOLLOW`、metadata 校验），单块 >64MiB 或累计 >192MiB 读取前拒绝，读取按同一句柄 `take(limit+1)` 限长并核对“单块上限”；新增 7 测试（替换路径仍读旧句柄、符号链接越界、sparse 超限、累计超限等）。**P2-01**：新增 `zdjni/budgets.rs`（4096 数组元素 / 1MiB 字符串 / 8MiB 数组总量 / 64MiB 字节数组），`read_string_array` 三层预算、新增 `read_byte_array`，`nativeSha256Hex`/`nativeVerifyEd25519` 改用之；4 个预算单测。**P2-02**：`Scene3DWorkbench` 移除三缓冲复用，每帧新分配独立 Bitmap 写后交 Compose，`snapshot` 只读 copy，旧帧由 GC 回收。**P2-03**：`loader.rs` `create_scratch` 命名/maps 失败降级 warn 不再阻断，握手改为 `prctl(ZD_LOADER_MAGIC, scratch_addr)` 传址；`tracer.rs` 删除 `find_scratch`，`ensure_slot` 读 `st.scratch`，握手时校验非 0 且页对齐。真机冷启动发现并修掉一个竞态回归：fork 子进程初始 SIGSTOP/首个 syscall-stop 早于父 `PTRACE_EVENT_FORK` 时 `task_from_proc` 丢 scratch 导致首屏 `cat` 报 `Cannot allocate memory`，新增 `adopt_clone_state`（按 tgid/ppid 继承 scratch、槽位与共享 cwd）并在已有子状态分支补继承，复验首屏横幅与提示符正常、无报错。**P2-04**：`core/extract.rs` + `install.rs` 新增 `SemanticsReport`（软/硬链、权限、时间戳保留/降级、特殊文件计数及 `to_json`），extract 建档回读校验 mode/mtime、Unix 软链失败整包 `BadArchive`、硬链优先 `hard_link` 失败回退 copy 并记账、FIFO/设备跳过计数；install `SwapOutcome` 增加 `used_copy_fallback/copy_semantics`，`copy_tree` 返回语义报告并逐项校验，JNI extract/nativeSwap JSON 输出对应字段；core 新增端到端断言。验证：Linux VM `core` 104/104、`zdjni` 17/17、`scene3d` 32/32；Windows Android release 交叉编译 `zdjni`/`proot` 通过；Gradle 单测 73 套件/623 例/0 失败/0 错误/7 跳过；`assembleRelease` 成功，APK 9237291B 真机 `install -r` 冷启动开终端横幅/提示符正常（4 个 zd_proot，无 FATAL），`ls`/`cat /etc/hostname` 实测正常；`libzd_jni.so` 6952984B `66404447…5cca`、`libzd_proot.so` 685664B `585c5b63…4e1e`，`PROVENANCE.md`/`ProotBinaries.PINNED` 已同步。**未覆盖**：proot aarch64 单测未在 Android 真机执行（仅交叉编译+真机端到端）；P1-01 故障注入仅单测；P2-03 无 `/proc`/无 VMA 命名环境未实测降级；3D 工作台新帧快照未做真机连续渲染/切后台视觉验收；`jni_support`/`core_api` Android-only 单测未在 host 跑 |

| T12 | **proot `--link2symlink` 硬链降级修复**（Hermes `update` 永久报已有更新运行中） | ✅ **已修并真机验证**（2026-12-19） | 根因：Android SELinux 拒绝 `linkat` 后，旧降级把硬链接做成指向源路径的软链并返回成功；Hermes `_publish_exclusive` 先 `os.link(tmp, marker)` 再 `finally: tmp.unlink()`，软链目标被删后留下悬空 marker，后续 update 永远判定已有更新（`started 0s ago`）。修复：`rust/proot/src/tracer.rs` 的 `Action::LinkFallback` 记录翻译后的宿主源路径，普通文件改为 O_EXCL 独立复制并保留权限位（目标已存在按硬链语义 EEXIST），源为符号链接则按原目标重建；新增 2 个单测。验证：Linux VM proot 17+3 测试全过；NDK r27 重建 `libzd_proot.so` 698392B `dc5bafa4…fd72`，`PROVENANCE.md`/`ProotBinaries.PINNED` 已同步；release APK `install -r` 真机冷启动正常；新 proot 下 `ln /tmp/ln_a /tmp/ln_b` 生成普通文件；删除旧悬空 marker 后 `hermes update` 正常进入 Pre-update snapshot / Update channel / Fetching updates，不再报锁。**未覆盖**：更新最终网络拉取完成结果受手机网络影响未单独确认；旧 proot 下递归 `find/grep` 偶发 EXDEV 另案未动 |

## 四、决定了不做

| 事 | 为什么 |
|---|---|
| 与主仓合并 | 用户定：**两仓永不合并** |
| 云同步 / 账号 | 不做，纯本地 |
| 多会话（分屏/多终端） | 单会话模型是刻意设计，见主仓私有侧历史文档 |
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
