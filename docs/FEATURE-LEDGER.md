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

| T12 | **proot `--link2symlink` 硬链降级修复**（Hermes `update` 永久报已有更新运行中） | ✅ **已修并真机验证**（2026-12-19） | 根因：Android SELinux 拒绝 `linkat` 后，旧降级把硬链接做成指向源路径的软链并返回成功；Hermes `_publish_exclusive` 先 `os.link(tmp, marker)` 再 `finally: tmp.unlink()`，软链目标被删后留下悬空 marker，后续 update 永远判定已有更新（`started 0s ago`）。修复：`rust/proot/src/tracer.rs` 的 `Action::LinkFallback` 记录翻译后的宿主源路径，普通文件改为 O_EXCL 独立复制并保留权限位（目标已存在按硬链语义 EEXIST），源为符号链接则按原目标重建；新增 2 个单测。验证：Linux VM proot 17+3 测试全过；NDK r27 重建 `libzd_proot.so` 698392B `dc5bafa4…fd72`，`PROVENANCE.md`/`ProotBinaries.PINNED` 已同步；release APK `install -r` 真机冷启动正常；新 proot 下 `ln /tmp/ln_a /tmp/ln_b` 生成普通文件；删除旧悬空 marker 后 `hermes update` 正常进入 Pre-update snapshot / Update channel / Fetching updates，不再报锁。**未覆盖**：更新最终网络拉取完成结果受手机网络影响未单独确认；旧 proot 下递归 `find/grep` 偶发 EXDEV 已排入 §六 P0 第 8 项（CI aarch64 ptrace 覆盖排入 P0 第 9 项） |

## 四、决定了不做

| 事 | 为什么 |
|---|---|
| 与主仓合并 | 用户定：**两仓永不合并** |
| 云同步 / 账号 | 不做，纯本地 |
| ~~多会话（分屏/多终端）~~ → 只做**单主会话 + 至多一个原生分屏 pane** | 任意多会话/多终端仍是刻意不做；分屏由 P0 自研会话宿主原生提供（两个 `TerminalView`），不再依赖 tmux |
| egui 当图形界面 / 不用 egui | 管理面板直接用现有 Compose（零新依赖、零新许可证，IME/滚动现成）；数据与执行放 Rust 经 `zdjni` |
| WebView / Web UI / 内置浏览器 / 本地端口 | 用户明确「不喜欢绕来绕去、不要开两个 App、不要弄端口」；ACP 走 stdio JSON-RPC，会话界面 Compose 原生 |
| tmux / Termux 及其任何兼容 | 用户 2026-12-19 定：**看到 tmux 和 termux 就头疼**；P0 用自研 Rust 会话宿主替换并删干净（不装、不检测、不降级、不模拟 `$PREFIX`/环境变量/API） |
| npm 作为安装/更新渠道 | 旧版本太多；npm 包最多当静态 tgz 直下备选，Agent 装/更走 apt 源或直下包，脚本仅兜底 |
| 自研 X server / Wayland compositor | 用户明确否决（路线③，成本太高） |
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
- **无 WebView / 无浏览器 / 无 Web UI / 不开本地端口**：Agent 走终端 TUI 或 ACP 原生会话，ACP 用 stdio JSON-RPC。
- **不支持任何 tmux / Termux 的东西**：不装、不检测、不降级、不模拟 `$PREFIX` / 环境变量 / API；用户脚本自己调 `tmux` 即 command not found，不兜底。
- **不走 npm 安装渠道**（旧版本问题；npm 包最多当静态 tgz 直下备选）。
- **不做自研 X server / Wayland compositor**（已否决）。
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
8. **清账：旧 proot 下递归 `find`/`grep` 偶发 EXDEV（T12 另案，2026-12-19 排入）**：先复现抓根因（重点查 `linkat`/`rename` 降级、跨挂载/路径翻译边界），在 `rust/proot` tracer 改根因、不糊绕过补丁；补单测 + 真机递归 `find`/`grep` 压测验收；重编 `libzd_proot.so` 并同步 `PROVENANCE.md`/`ProotBinaries.PINNED`。
9. **补 CI 的 aarch64 ptrace 行为覆盖（2026-12-19 排入）**：tracer 状态机等与架构无关逻辑做成单测进 Linux CI；架构相关行为（syscall 路径翻译、fork/clone 初始 SIGSTOP 先于父事件、`linkat` 降级、`SO_PEERCRED` 改写、SIGSYS 模拟后 `in_syscall` 复位）用 qemu-user 或 ARM runner 跑 `zd_proot` 最小行为集成测试，纳入 CI 门禁。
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
16. **Agent 页**：签名清单 `agents.json` 扩展字段：`channel`（apt/direct/script）/ `version` / `url` / `sha256` / `entry` / `acpCmd` / `uninstall`；渠道优先级 **apt 源（Claude Code）→ 直下包（Codex `tar.gz`、Hermes AppImage 可 `--appimage-extract` 免 FUSE）→ 脚本兜底**；`~/.zhengdao/installed.json` 记来源/版本/文件清单；**更新** = 同渠道重取 + 版本比对（不再 `xx update`）；**卸载** = 按清单删文件 + 清配置（用户配置保留需确认）；出厂 4 Agent 迁到新清单；发布侧 `tools/sign-agents-manifest.py` 补字段重签（`agents.json` 不在本地仓，需发布方配合）。（2026-12-19 本地进展：Rust `agentstore.rs` + Kotlin `AgentStore.kt` 已落地记录读写/按清单卸载/直下包校验解包；清单解析补齐 `aptPackage`/`installDir`/`files`/`configs`，UI 已接入 apt/direct 渠道安装更新、版本比对更新按钮、保留/清理配置卸载确认与流式日志；真机验证 Agent 页显示卸载按钮与确认弹窗。尚缺真实已签名新 `agents.json` 与发布侧重签，出厂 4 Agent 仍由 APK 内置兜底；AppImage 直下解包模式待发布清单落地后补）
17. **联动**：Agent 页与进程页/会话宿主打通——「打开」可选终端 TUI（`restartPane(launchCmd)`）或 ACP 会话（P4）。

### P3 模型 / 供应商页（CC Switch 等价）

18. 读写各家配置（`~/.claude/settings.json`、`~/.codex/config.toml`、`~/.gemini/settings.json`、kimi / qwen / dsh 等）：列出 / 新增 / 切换供应商（base_url / api_key / model）；切换前备份、格式校验、原子写。（2026-12-19 本地已实现：Rust `providerstore.rs` 档案 `~/.zhengdao/providers.tsv` + `provider.list/put/switch/delete`，覆盖 claude/codex/gemini/kimi/qwen/dsh 配置文件；现有配置按 JSON/TOML 校验、生成内容二次校验、保存 `*.bak.<时间戳>` 备份、同目录临时文件原子替换；Codex 额外写 `~/.codex/auth.json`；Kotlin `ProviderStore.kt` 薄桥 + 管家面板「模型」页签支持新增/切换/删除与状态提示；Rust 4 个单测通过）

### P4 ACP 原生会话界面

19. **ACP 客户端**（Kotlin 侧）：stdio JSON-RPC over 子进程管道（子进程由会话宿主 / `ProotExec` 起），`initialize` / `session/new` / `session/prompt` / 流式 `session/update` / 权限请求（确认弹窗）/ 取消；Compose 会话页（消息流、工具调用折叠、输入框、停止），不用 WebView / 端口。（2026-12-19 本地已实现：Rust `acpsession.rs` 直接 spawn 宿主侧 proot 子进程并用独立 stdin/stdout/stderr 管道（非 PTY、非 shell），`acp.*` ops 暴露注册/启动/初始化/新会话/提示/取消/权限应答/轮询/登录状态；Kotlin `AcpNative.kt` 薄桥 + Compose `AcpSessionActivity.kt`（消息流、思考/工具调用折叠、输入框、停止、权限确认弹窗）；Rust 8 个 ACP 单测通过。真机验收 2026-12-19：以 Node Mock ACP（guest `/root/.local/bin/codebuddy`）端到端验证注册探测→initialize→session/new→prompt 流式消息/工具折叠/权限弹窗（Allow/Deny/拒绝取消）→停止取消回合→切换入口与 Hermes 终端 TUI 兜底；期间修复工具调用/回合结束后旧助手气泡 `▍` 流式光标未清除的问题；`terminal-core:testDebugUnitTest`、`:app:testDebugUnitTest` 与 JNI 78 项门禁通过。尚缺：真实 ACP Agent 端到端联调（当前仅用 Mock 验证，设备未装真实 Agent））**真机验收同时补 ACP 原生 UI 缺口（2026-12-19 用户确认，待开工）**：现状只有消息/思考折叠卡片、基础工具卡片（title/status/kind + 最多 600 字文本摘要）和权限弹窗；以下标准 ACP 事件/能力必须接成原生 UI，不能做到卡片和权限就收工：①`plan` 解析 `entries`（content/priority/status）并显示为可更新待办卡片，替换现在 Rust 已发但 UI 只加一行 `计划：…` 系统文本的临时显示；②`tool_call` / `tool_call_update` 解析完整 `content`（text / **diff**（oldText/newText 着色视图）/ terminal（terminalId 或输出）/ 图片资源）、`locations`（path+line，可点击）、`rawInput`/`rawOutput` 折叠，不能只截 600 字纯文本；③`available_commands_update` 保存 `availableCommands` 并在输入 `/` 时补全（Rust 当前直接忽略）；④`session/new` 响应的 modes / configOptions 及 `current_mode_update` / `config_option_update` 解析展示，并提供 `session/set_mode` / `session/set_config_option` 切换（Rust 当前落到 unknown `update` 事件）；⑤**客户端能力全开（按用户 2026-12-19 定调：做全，不限制大厂官方 Agent）**：`initialize` 响应声明 `clientCapabilities = { fs: { readTextFile: true, writeTextFile: true }, terminal: true }` 并补 `clientInfo`（名称/版本）；当前未声明且 Rust 对未声明能力回 -32601。Rust 实现：A. `terminal/create`、`terminal/output`、`terminal/wait_for_exit`、`terminal/kill`、`terminal/release`——命令必须跑在同一个 proot guest rootfs 内（复用 ProotExec/会话宿主，校验 cwd/env、argv 直传不走 shell），按 `outputByteLimit` 在字符边界截断保留输出，管理 `terminalId` 生命周期（取消/会话结束清理、release 后仍保留已嵌入 tool_call 的输出展示），Compose 工具卡片实时显示终端输出；B. `fs/read_text_file`——guest 绝对路径、支持 1-based `line` 与 `limit`，只读允许挂载根（rootfs/home/workspace 等）内 UTF-8 文本，限制大小并拒绝 `..`/软链逃逸；C. `fs/write_text_file`——整文件内容写入、文件不存在则创建，限制在允许根内并校验 `..`/软链，原子写（临时文件+rename），失败回 JSON-RPC 错误不崩。三项能力都实现前不得只声明不处理；⑥未识别 `sessionUpdate` 静默忽略不崩，Agent 不发对应事件时优雅降级。验收用真实 ACP Agent 真机走一遍计划、工具 diff/位置、权限、模式切换、斜杠命令、terminal/create 输出/等待/终止、fs 读写并截图。
20. **登录引导**：API Key → 设备码 / 二维码 → 首次 OAuth 跳一次系统浏览器后自动返回；状态落 `~/.zhengdao`。（2026-12-19 本地已实现：登录弹窗按 Agent `authMethods` 展示 API Key 输入 / 设备码二维码或其它方式 / OAuth 打开系统浏览器；状态原子写 `~/.zhengdao/acp-login-<app>.json`（Unix 0600）；API Key 对 claude-code-acp/codex-acp/gemini/kimi/qwen 映射为对应环境变量注入 ACP 子进程。真机 2026-12-19 已验证 Mock 声明 authMethods 后登录弹窗自动弹出、API Key 保存并认证成功、`~/.zhengdao/acp-login-codebuddy.json` 权限 0600 且内容正确。尚缺：OAuth/设备码分支真机走通、真实各家 Agent 的登录流程联调、二维码图片渲染（当前设备码方式为引导文本 + 浏览器/终端完成））
21. **ACP 入口**：`codebuddy --acp`、kimi、qwen、gemini `--acp`、dsh、`claude-code-acp` / `codex-acp` 适配器（Node，rootfs 已有 nodejs；社区包来源与版本 pin 待定）；无 ACP 的 Agent 用终端 TUI 兜底。ACP 注册表为接入依据。（2026-12-19 本地已实现：Rust 注册表按 guest `/usr/local/bin`、`/usr/bin`、`/root/.local/bin`、`/root/.npm-global/bin` 探测安装状态，只允许注册表内程序与固定参数启动；Agent 卡页新增「ACP 原生会话」入口，会话页内列出注册表并可切换，已装的 Hermes/AGY 等无 ACP Agent 提供「终端 TUI」兜底；真机 2026-12-19 已验证 7 个注册表入口探测（含 Mock 安装/卸载刷新状态）与 Hermes 终端 TUI 兜底启动。尚缺：各适配器社区包来源与版本 pin、真实新 `agents.json` 的 `acpCmd` 映射）

### P5 收尾

22. 文档同步（README 去 tmux 描述、PROVENANCE、THIRD-PARTY-LICENSES 无新增、本表）；CI 门禁全绿（tmux/termux grep、**语言纯度门禁：`app`/`terminal-core`/`core`/`native-core` 的 `src/main` 只许 `.kt` + 资源，`rust/` 只许 `.rs`，生产源集出现 `.java`/`.py`/`.go`/`.c`/`.cpp`/`.h` 即红；Gradle/Cargo 新增第三方依赖须写明理由**、许可证、JNI 描述符比对、`.so` 16KB 对齐与指纹、Rust/Kotlin 单测）；真机验收清单逐项跑。
23. **Rust 依赖瘦身（2026-12-19 定案，只换划算的三项）**：`hex`（几十行）、`pollster`（block_on，几十行）、`num-bigint`/`num-traits`（Ed25519 改第一方定长 `[u64;4]` 256 位算术，约 200 行，更快更可控）→ 第一方自研，改完重编 `libzd_jni.so` 并同步 `PROVENANCE.md`/指纹门禁；`libc`/`jni`/`sha2`/`tar`/`flate2`/`ruzstd`/`wgpu` 保留第三方（平台 ABI 或复杂编解码器，自研不划算）。
24. **去 OkHttp：自研 HTTP/1.1 + rustls（2026-12-19 定案，方案见 §6.3，待开工）**：HTTP 协议层第一方 Rust 自写，TLS 用 `rustls` + `rustls-platform-verifier`（复用 Android 系统证书库）；不引 reqwest/hyper/tokio，不自研 TLS。**必须把现有网络加固补丁一并迁入 Rust 网络层，不能只写个能发 GET 的客户端**：①镜像策略（`GithubMirror`）：直连放首位、下载链与 git 智能 HTTP 链分开（`DOWNLOAD_CHAIN` 不转 git 协议，不能塞进 clone 链）、镜像地址不二次套娃；②`RootfsDownloader`：慢速换源（前 15s 宽限、192 KB/s 阈值、仅还有备用源时中止）、大文件 25s `readTimeout`、残件保留交给下一源续传、完成后 SHA-256 校验、失败分类诊断；③`GitAccel`：仅 clone/fetch/pull/ls-remote/submodule/archive 等读操作走镜像，push 永远直连 github.com，不写全局 `insteadOf`，设 `http.version=HTTP/1.1` 规避代理/中间设备掐断 HTTP/2；脚本生成收归 Rust（随第 25 项删 Kotlin 备用实现）；④`EnvSelfHeal` / `env.ensure_dns`：`resolv.conf` 多 DNS + 重试参数自愈与 `hosts` 兜底；⑤Rust HTTP 客户端补齐 OkHttp 现有能力：系统代理/VPN（含 `CONNECT`）、DNS 与 IPv4/IPv6 回退、重定向（含 GitHub Release → `objects.githubusercontent.com` 跨域且不泄露 Authorization）、keep-alive 连接池、连接/读取超时与重试、流式下载中触发速度守卫、取消与退后台内存清理、Range 断点续传；⑥验收：现有 `GitAccelTest` / `RootfsDownloader` 速度与续传 / `UrlTransformTest` / `EnvSelfHealDnsTest` 等策略单测迁到 Rust 对等通过，真机跑通 GitHub 索引与资产下载、慢速换源、断流续传、代理环境、镜像失败回退，性能不低于 OkHttp 基线后再删 OkHttp/Okio（MPL-2.0 随之退出），不得保留 Kotlin 备用 HTTP 实现。
25. **清掉 Kotlin 双实现 / 静默回退，统一 Rust 单实现（2026-12-19 盘点，待开工）**：同一逻辑不许 Kotlin、Rust 各留一份（两边漂移就会反复打补丁），Rust 不可用一律**明确失败**（与 T1 同口径，fail-closed）。本节是 §6.0「能不用 JVM 就不用」红线的存量清理清单，样板见 `/tmp` 管理（`tmpmanager.rs` + `GuestTmp.kt`，commit `4146bbd`）和 `link_fallback` 纯 Rust 降级链（commit `a98a4b5`）：
    - `terminal-core/.../crypto/Ed25519.kt`：删 Kotlin 版 Ed25519 与「平台对拍/回退」，`Ed25519Verify` 只走 Rust 核心；单测用 RFC 8032 向量对 Rust 实现；
    - `terminal-core/.../terminal/EnvSelfHeal.kt`：删 `ensure_dns` / `ensure_timezone` / `ensure_uv` / `ensure_hermes_wrappers` 的 Kotlin 回退与内嵌脚本常量，只调 `env.*` op；
    - `terminal-core/.../terminal/GitAccel.kt`：删 `wrapperScript()` 里的 Kotlin 备用脚本与 `merge_config` 回退，只调 `gitaccel.*`；
    - `core/.../doc/DocxTextExtractor.kt`：删 `readDocumentXml` / `xmlToText` 等 Kotlin zip+xml 回退，只走 `docx.extract_*`；
    - `terminal-core/.../rootfs/RootfsDownloader.kt`：删 `platformSha256Of` 平台回退（随手拼进第 24 项）；
    - 生成 guest 脚本文本（`CacheCleaner` 的 `zzclean`、`HermesEnv` 的 repair 脚本、`ProotLauncher` 的启动文件铺设等）统一由 Rust 产出/收进 Rust 会话宿主；`HermesEnv` 的 uv/repair 打补丁逻辑是否随 P2 直下包渠道淘汰，须先按第 31 项在真机验证后再决定，未验证前不得删除；
    - `AgentManifest.kt` 的抓取 + 验签 + JSON 解析并进 Rust（随第 24 项 HTTP 一起收口），Kotlin 只留数据模型；
    - 保留在 Kotlin 的只有 Android 平台接口本身：Compose UI、Activity/Service/通知、权限/SAF、剪贴板、SharedPreferences、生命周期。
26. **自研 JNI 绑定替换 `jni` crate（2026-12-19 盘点，待开工）**：`zdjni` 只用了 JNI 的一小撮接口（`GetStringUTFChars`/`NewStringUTF`、数组长度与读写、`Call*Method`、`NewGlobalRef`、`FindClass`、`ThrowNew`、`ExceptionCheck/Clear` 等）；按 NDK `jni.h` 的稳定 ABI 自写一套最小 Rust 绑定（JNIEnv 函数表 + 类型别名 + modified UTF-8/CESU-8 字符串转换 + 引用/异常封装），删掉 `jni` crate 及其传递依赖；入口导出保持 `extern "system"` 与现有 63 项 JNI 描述符一致（走现有描述符门禁 + 指纹门禁），重编 `.so` 同步 `PROVENANCE.md`。`libc`/`wgpu`/编解码类 crate 仍保留。
27. **减少 JNI 往返（性能项，2026-12-19 记入，待开工）**：真正的开销不是 `jni` crate 封装本身（第 26 项对性能影响很小），而是**过边界次数 + 每次过界的数据分配/编码**。现状热点：`TerminalRow.fromNative` 每行每帧 3 次 JNI（`nativeGetRowText` 返回 Java String 走 UTF-8→CESU-8、`nativeGetRowStyles` 新 `LongArray`、`nativeGetRowLinks` 再编字符串），约 60 行 × 3 = 180 次/帧。改法：①`zd_vt` 出整屏快照 op，一次 JNI 调用拷完文本+样式+链接（UTF-16 `short[]` 或直接对 DirectByteBuffer 写入，避免每行建对象）；②Kotlin 侧复用缓冲、只重绘脏行（Rust 记 dirty 行号位图）；③新增的「管家」/终端管理高频调用走二进制数组通道，JSON 字符串只留低频一次性操作；④Rust→Kotlin 回调合并节流（进度/状态 1Hz 或按变化量）。可用 `TerminalRow` 快照与 `CoreNative.op` 返回前做基准测试对比。
28. **JNI 桥收口（2026-12-19 记入，待开工）**：桥本身已是第一方代码（`ZdJni.kt` 288 行 + `rust/zdjni` 约 3,200 行），但形态偏散：75 个 `external fun` 与 68 个 `Java_com_example_zhengdao_zdjni_ZdJni_*` 出口靠手工两边对齐，另有 `nativeOp(op,a,b,c,d)` 字符串 JSON 通道（约 80 个 op）并存，`CoreNative`/`ZdTermNative` 等 Kotlin 门面只是薄转发。收口方案：①建一张单一来源的桥清单（函数名+签名+说明），用脚本生成 Kotlin `external` 声明、Rust `extern "system"` 出口壳、描述符门禁和文档，消灭手工并行；②高频调用改单一二进制入口（opId + 打包载荷走 `DirectByteBuffer`/数组），JSON 字符串只留低频一次性操作（与第 27 项一起做）；③删掉纯转发的 Kotlin 薄层和加载失败回退（随第 25 项）；④JNI 本身保留——它是 Android 上 Rust↔Kotlin 唯一稳定进程内通道，不引 UniFFI 等第三方绑定层（反而带回 proc-macro 依赖且底下还是 JNI）。
29. **proot 加固与回归矩阵（2026-12-19 盘点，待开工）**：`zd_proot` 已是纯第一方（约 4,400 行：tracer 2,574 / loader 716 / path 529 / elf 209 / scratch 190 / main 168），第三方只剩 `libc`（系统调用 ABI，不替换），Termux proot 四件套已清零；没有「再自研替换」的空间，剩下的是可靠性。与 P0 第 8/9 项配套：①把 tracer 已处理的 syscall 清单及语义（openat/openat2/statx/faccessat2/fchmodat2/renameat2/execveat/linkat/symlinkat/unlinkat/bind/connect/SO_PEERCRED/`-0` 伪 root 等 40+ 项）写成对照表，每条配一个回归夹具并纳入 aarch64 CI；②把近期真机反复修的高风险路径固化为回归：fork/clone 子进程状态交接、execve/execveat 切 loader、link2symlink 普通文件降级复制、`process_vm_readv` 跨页部分读、mmap 页大小、路径翻译边界（AT_FDCWD/dirfd/长路径/非 NUL 结尾）；③未覆盖的新 syscall（如 clone3 等）明确 fail-closed 或透传策略并留痕，避免静默绕过翻译；④trace 调试开关与日志只在调试构建开启，发布构建零额外开销。
30. **unsafe 边界审计与收口（2026-12-19 记入，待开工）**：目标**不是追求零 `unsafe`**（JNI/FFI、ptrace/mmap/ioctl 等本来就必须 unsafe），而是把它控制在少而集中、前提写清、可审查的薄边界内。①盘点 `rust/` 现有 `unsafe`（proot/tracer、proot/loader、proot/probe、pty、core/tmpmanager、core/prootexec、zdjni 等），按风险分级：优先看用户输入/路径可达的 proot 路径翻译与 `process_vm_readv`/`vm_write`、zdjni 裸指针/句柄表、tmpmanager 路径与权限；其次 pty/session、scene3d。②**规矩**：新增 `unsafe` 只允许出现在专用 FFI/syscall 薄封装模块，必须写 `// SAFETY:` 说明不变式与调用前提，业务层禁止直接写 `unsafe`；每个边界对外只暴露安全 Rust API，unsafe 块尽量缩小并配单测/边界断言；上层 crate 能 `#![forbid(unsafe_code)]` 的就禁。③**门禁**：CI 检查新增 `unsafe` 是否位于允许目录并带 SAFETY 说明，提交说明写理由；不把 `cargo geiger` 等第三方工具设为硬依赖（可选辅助）。④**验收**：出一份 unsafe 清单（文件/位置/不变式/风险级别/审查结论），高风险模块逐块复核并补关键边界测试，真机回归随第 29 项，新增裸 unsafe 门禁进 CI。不作为 P0–P4 阻断项，但 P5 收尾前完成。
31. **Hermes 兼容修复补丁保留与 Rust 收口（2026-12-19 记入，待开工）**：Hermes 现在依赖多项 Android/proot 补丁；后续重构、P2 直下包渠道、去 OkHttp、清 Kotlin 双实现时**不得静默丢弃**。逐项确认在 P2 渠道下是否仍需要，仍需要的统一收归 Rust 生成/执行（不再留 Kotlin 内嵌脚本双份），并纳入真机回归：①**proot 层**：`SO_PEERCRED` 在伪 root `-0` 下把 peer uid/gid 改写为 0，修复 `Error: Gateway inaccessible: unsafe_control_peer`（T7）；`--link2symlink` 下 SELinux 拒 `linkat` 时普通文件改 `O_EXCL` 独立复制而非悬空软链，修复 `hermes update` 永久报已有更新运行中（T12）；随第 29 项补回归。②**安装脚本补丁**：`HermesInstallScript` / `hermes.patch_gateway`——proot 无 systemd，官方 `install.sh` 的 `hermes gateway install` 会报 `Service installation not supported on this platform` 并导致整包误判失败；需幂等打补丁并把 gateway 安装失败降级为提示手动 `hermes gateway run`，官方脚本更新后重新校验是否仍匹配（AppImage/直下包渠道同样覆盖）。③**依赖环境修复**：`HermesEnv`——`facts.json` 必须写 guest 视角路径（`/root/...`）并正确映射回宿主文件；坏依赖代指针修复/备份、陈旧锁清理（`.recovery.lock` / `.repair-incomplete` / `.hermes-update-in-progress.lock`）；`hermes-env-repair.sh` 只落 App 私有目录（guest `/root/.zhengdao/scripts/`）。④**uv 硬链接规避**：`/etc/uv/uv.toml` 设 `link-mode=copy`（belt），主防护是 `ensureHermesUvWrappers` 扫描所有 `uv-*` 目录（不钉版本；真身挪 `uv.real`、原路径放 shim 强制 `UV_LINK_MODE=copy`），`ProotLauncher` 每次启动巡检；避免 `hermes pm install` 报 `failed to hardlink ... Operation not permitted`。⑤**路径与缓存**：`/usr/local/bin/hermes` 软链到 `/root/.local/bin/hermes`，`/usr/local/bin` 经 `zz-local-bin-path.sh` 进 PATH（Debian `/etc/profile` 会重置 PATH）；uv 缓存必须留私有 f2fs、不能 bind 到共享存储（FUSE 无 symlink/flock），npm/pip 缓存可进公共区。⑥**网络补丁**：`GitAccel`（clone/fetch/pull 等读操作走镜像、push 直连、HTTP/1.1）、`zz-npm-registry.sh`（`NPM_CONFIG_REGISTRY=https://registry.npmmirror.com`，按有效赋值行判重不误认注释）、DNS 自愈；随第 24 项迁入 Rust 网络层。⑦**验收**：真机 `hermes --version`、`hermes gateway status`（运行中、无 `unsafe_control_peer`）、`hermes update`（能过锁并完成网络拉取）、`hermes pm install/repair`（不报硬链接 EPERM）、重装/搬家后 facts.json 路径正确；P2 若改直下包先验证上述项仍适用再决定去留。

### 6.2 终态栈（还剩哪些第三方）

- **第一方**：Kotlin / Compose（UI 与交互）＋ 自研 Rust（`vt` / `pty` / `proot` / `probe` / `core` / 新会话宿主 / `/tmp` 管理 / `scene3d` / `zdjni`）。
- **无法去掉的第三方**：Android 平台与 AndroidX / Compose / Kotlin 标准库（必须）；Rust crates（`libc` / `ruzstd` / `tar` / `flate2` / `sha2` / `wgpu` 等，MIT / Apache-2.0；`hex` / `pollster` / `num-bigint` / `num-traits` 按 P5 第 23 项改第一方；`jni` 按 P5 第 26 项改第一方；`rustls` + `rustls-platform-verifier` 按 P5 第 24 项接 TLS）；字体 JetBrains Maple Mono NF（OFL 1.1）；Debian rootfs 用户态（bash / coreutils / apt / dpkg / nodejs / python3 等）；各家 AI Agent 本体（第三方二进制或脚本，我们只做管理）。OkHttp 当前 5.5.1（Apache-2.0 + MPL-2.0 的 Public Suffix List 数据），P5 第 24 项落地后删除。
- **已消除**：Termux 全部（源码/二进制已清零，且不再做任何兼容）；tmux（P0 后二进制、代码、文案、测试全无）；egui（不用）；GPL/LGPL 预编译原生二进制（为零）。

### 6.3 去 OkHttp 方案（2026-12-19 定案，待开工）

> 用户定：选路线 1（自研 HTTP + rustls）。用户当前仍在修手上的问题，**先定方案，不动代码**；开工前按本节核对。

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
- **排期**：P5 第 23 项（hex/pollster/num-bigint）之后做第 24 项；动工前先确认 rustls 依赖树许可证（MIT/Apache/ISC，无 MPL）并登记。
