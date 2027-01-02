# 证道终端（Zhengdao Terminal）

装在手机上的 Linux 终端与 Agent 工作环境：Debian rootfs、自研 Rust 内核（虚径 guest 引擎 + 虚席会话宿主），以及原生 Compose 的终端、管家、ACP 会话与工作台。**免 root、免第三方终端套件、免 Shizuku，不用连电脑。**

它从 [证道](https://github.com/pisces19860207/zhengdao) 拆出，是一个独立 App：不依赖抱朴，也不由抱朴接管。

> **当前状态（2027-01-02）**：最新发布版为 **v0.2.10**（versionCode 31）。会话引擎已彻底切到自研 Rust 虚径（`zd_sv` + `libzd_sv_launch.so`）+ 虚席（`zd_vseat`），proot 与内核 PTY 已删除不再打包。近期变更**自上而下大致由新到旧**，历史条目保留当时的口径（产物状态以最新条为准）。
>
> - **`v0.2.10` 文案修正（2027-01-02）**：设置「关于」页（中英文）从旧的「PTY / 会话宿主 / proot 引擎」改为虚径 guest 引擎（zd_sv + libzd_sv_launch.so）与虚席会话宿主（zd_vseat）；同步更新随包第一方 LICENSE、第三方清单 THIRD-PARTY-LICENSES 及环境体检 / Hermes 提示中的旧 proot 措辞；功能与原生库无改动。
> - **`v0.2.9` 修复与加固（2027-01-02）**：彻底切除 proot 与内核 PTY（APK 只保留虚径启动器 `libzd_sv_launch.so` 与虚席，所有一次性 guest 执行走 `GuestExec`）；修复 v0.2.8 的提示符 hostname 与虚席环境准备回归（补齐启动横幅与彩色提示符）；安全审计修复（OSC 52 剪贴板写入改为确认弹窗并关闭 `?` 查询、粘贴走 Rust 统一处理、getgroups 虚拟化、pidfd 防 TOCTOU、Ed25519 严格验签）；主题支持 OSC 4/10/11/12 颜色查询与 COLORFGBG 兜底；Claude Code 改走官方签名 apt 渠道；含虚径/虚席健壮化、rootfs overlay 与 ACP cwd 等加固。
> - **主题色彩查询闭环（2027-01-02，未发版，main）**：`zd_vt` 补齐 `OSC 4;<idx>;?` 与 `OSC 10/11/12;?` 颜色查询响应（此前被静默丢弃，neovim 0.10+ 自动明暗检测、fzf/zsh 主题脚本会退化到猜测），按 xterm `rgb:` 口径回当前色；会话环境加 `COLORFGBG=15;0` 兜底；新增真彩 SGR/OSC 字节在行规程 raw/canonical 下的透传回归测试。详见 [`docs/FEATURE-LEDGER.md`](docs/FEATURE-LEDGER.md) §6.69。
> - **虚径/虚席健壮化批次（2027-01-02，未发版，main）**：共享座位页锁记录 owner 并支持持锁进程死亡后强拆恢复（Android phantom process killer 场景）；exec 清理兄弟线程的 SIGSYS 改带 SI_QUEUE+魔数可识别，超时后迟到信号不落入 guest 处置；exec 锁 5s 总超时；流控/EOF 序号单事务递增防并发丢事件；`AT_RANDOM` 缺失改 `getrandom` fail-closed；BPF 指令槽/跳转偏移越界检查等 8 项。详见 [`docs/FEATURE-LEDGER.md`](docs/FEATURE-LEDGER.md) §6.67。
>
> - **会话引擎与 proot 彻底切割（2027-01-02，未发版，main）**：proot 与内核 PTY 停止维护，终端会话与一次性 guest 执行全部只保留 Rust 虚径（`zd_sv` + `zd_sv_launch`）与虚席（`zd_vseat`）。ACP 原生会话、ACP terminal、管家软件面板一次性命令与 Agent AppImage 解包统一改走 `GuestExec`（`guestExec*` JNI）+ `zd_vpath_launch::plan_launch` + `libzd_sv_launch.so`；删除 `libzd_proot.so`、`ProotBinaries.kt`、`ProotExec.kt`/`ProotExecNative.kt`、`prootexec_api.rs`（改名 `guestexec_api.rs`，JNI 桥 84 项），CI 移除 proot 单测/矩阵/集成 job，`rust/proot` 冻结为源码档案不再构建；所有构建变体一律虚席，旧引擎回退 fail-closed。重编生产/QA `libzd_jni.so` 并同步 PROVENANCE，新增门禁禁止任何 APK 再打包 `libzd_proot.so` 与旧 PTY 导出；详见 [`docs/FEATURE-LEDGER.md`](docs/FEATURE-LEDGER.md) §6.65/§6.66。
> - **`main` 未发版修复（2027-01-02，第二批）**：虚席路径起会话前补齐与 proot 路径同一套 guest 环境准备（DNS/时区自愈、`/etc/profile.d/` 脚本注入、`/tmp` 清理、启动提示横幅）——修正 v0.2.8 虚席会话缺启动提示横幅、纯新装环境缺彩色提示符/命令时间线（OSC 133）的回归；Agent 安装卡 direct 直链下载改走镜像候选链（多源/分片/续传在 Rust 下载内核），修正 Hermes 1.1.3（535MB）直连 GitHub 下载极慢的问题。后续同一提交链完成 runtime/rootfs overlay 与 ACP cwd 加固（`011ebe2`）。详见提交记录与 [`PROVENANCE.md`](PROVENANCE.md) 条目 63。
> - **安全审计修复批次（2027-01-02，未发版，main）**：关闭 OSC 52 剪贴板自动读取（`?` 查询忽略）与静默写入（改为用户确认弹窗）；粘贴改由 Rust `paste_payload`/`nativePreparePaste` 按当前 pane 做换行归一与 bracketed paste 包裹后后台分块定向写入；`zd_sv` 与 `proot` fake-root 补 `getgroups(2)` 虚拟化（只返回 gid 0）；虚席 `try_feed_input`/`apply_winsize` 改用 `pidfd_open`+`starttime` 复核+`pidfd_send_signal` 消除 check→kill TOCTOU；`ed25519::verify` 严格拒绝小阶点 A/R 与非规范 `S>=L` 并补 B17① 负例。重编生产/QA `libzd_jni.so`、`libzd_proot.so`、`libzd_sv_launch.so` 并同步 PROVENANCE；云主机 host 单测与安全门禁全过，Kotlin/Gradle 与真机未在云主机跑、由 CI/后续复核。详见 [`docs/ZD-SECURITY-FIXES-20270102.md`](docs/ZD-SECURITY-FIXES-20270102.md)。
>
> - **`main` 未发版修复（2027-01-02）**：Rust 虚席引擎在 fake-root 下 trap `uname(2)` 并把 `nodename` 改写为 `ZD_GUEST_HOSTNAME`（`zhengdao`），修正 v0.2.8 生产默认路径终端提示符显示 `root@localhost` 的已知偏差（v0.2.7 的 proot 路径为 `root@zhengdao`）；已重编 `libzd_sv_launch.so`/`libzd_jni.so` 并同步 PROVENANCE，版本号未改，随下一版本发布，详见 [`docs/ZD-VSEAT-HOSTNAME-FIX-20270102.md`](docs/ZD-VSEAT-HOSTNAME-FIX-20270102.md)。
> - **0.2.8 两个新件加固收口（2027-01-02，未发版）**：`zd_sv`/`zd_vseat` 生产库在云主机（rustc 1.101.0 + NDK r27c，基于 hostname 修复 `a9926a3`）重编——构建脚本加 `--remap-path-prefix` 清理构建机路径（旧库 `guoli` 308 / `rustup` 38 / `C:\` 308 处残留，新库 0），`libzd_jni.so`/`libzd_proot.so` 以 `[profile.release] strip = "symbols"` 去掉 `.symtab`（14,225,224→9,696,352 B、785,960→555,176 B，`libzd_sv_launch.so` 197,360→210,720 B），五个 crate 的 release 加 `overflow-checks = true`；`zd_vseat::suite` 5,003 行探针套件改 `suite` feature（默认关，`zd_vseat_host` 带 `required-features`）不再随生产/QA `libzd_jni.so` 编译（旧库符号表已无 suite 符号，属编译期收口）；BTI/PAC-RET 经评估不做（stable 无 `-Z branch-protection`，预编译 std 无 GNU property）；`unix.rs` 两处 check→kill TOCTOU 残余只登记（同日安全批次已改用 pidfd 修复，见 [`docs/ZD-SECURITY-FIXES-20270102.md`](docs/ZD-SECURITY-FIXES-20270102.md)）。详见 [`docs/ZD-HARDENING-20270102.md`](docs/ZD-HARDENING-20270102.md)。
> - **`v0.2.8` 正式切换默认引擎**：release 版会话默认走 Rust 虚席（`VSEAT_PROD=true`、`ENGINE_VSEAT`，内嵌 no_std 静态启动器 `libzd_sv_launch.so`，包内不含 `libzd_sv.so`/C oracle），旧的 proot + 内核 PTY 路径仅保留为显式回退常量，不再作为默认；rootfs 未就绪时明确 fail-closed 拒绝回退系统 shell。E4 A/B v5 经作者外独立复审候选级 PASS（E4 v4 的 FAIL 判定保留不改判），本版按 0.2.8/29 release-delta 验收发布；打包在包内的 `libzd_proot.so` 保留但默认不经由它启动。其余功能与 `v0.2.7` 一致。
> - **安装与许可**：支持 Obtainium / ObtainX 跟进 GitHub Releases 与自建 F-Droid 源（含签名指纹）；第一方源码为纯「保留所有权利」，官方安装包另给个人非商业使用许可（源码许可不放宽）。`v0.2.5` 的快捷键、可信本地包校验与链接安全修复全部保留。
> - **自研为主的技术栈**：Kotlin / Compose 负责界面与 Android 平台接入，Rust 负责终端仿真、虚径 guest 引擎与启动规划、虚席会话宿主、能力探测、rootfs/运行时、网络与业务核心（`rust/scene3d` 冻结保留）；经 `rust/zdjni` 的单一 JNI 桥进入 App。proot 与内核 PTY（`zd_pty`/`zd_session`）均已冻结不编入，APK 不再包含 `libzd_proot.so`；管理侧一次性 guest 执行（ACP/软件面板/AppImage 解包）统一走虚径启动器。生产路径不再保留 Kotlin 备用实现，原生核心不可用时明确失败（fail-closed）。
> - **历史原型与契约（2026-12-28 → 2027-01-01，已收编为生产引擎）**：`zd_sv`（证道·虚径）最初是本地 `proto/zd-sv` 分支的 App 域进程内系统调用/路径与 ELF exec 虚拟化原型（七轮复核、热路径 v2、契约收口 WP-1–4，权威短契约 [`docs/ZD-SV-CONTRACT.md`](docs/ZD-SV-CONTRACT.md) 冻结于代码基线 `0d101b5`，本地 tag `accept/20261228/zd-sv-contract`）；2026-12-31 起按 [`docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md`](docs/ZD-SV-VSEAT-RUSTIFICATION-20261231.md) 逐族 Rust 化，现为第一方生产 crate `rust/zd_sv` / `rust/zd_vseat` / `rust/zd_sv_launch`（v0.2.8 起 release 生产默认引擎，见 [`PROVENANCE.md`](PROVENANCE.md) §2/§4）。历史性能基线与口径（同域对照、非安全沙箱、宿主内核视图项与 `/proc` 白名单等限制）见 [`docs/ZD-SV-PERF-BASELINE-2026-12-28.md`](docs/ZD-SV-PERF-BASELINE-2026-12-28.md)、[`docs/ZD-SV-APP-DOMAIN-OLD-BACKEND-2026-12-28.md`](docs/ZD-SV-APP-DOMAIN-OLD-BACKEND-2026-12-28.md)、[`docs/ZD-SV-PROTOTYPE.md`](docs/ZD-SV-PROTOTYPE.md) 与 [`docs/ZD-SV-ROADMAP.md`](docs/ZD-SV-ROADMAP.md)。
> - **无第三方终端栈**：终端仿真 `zd_vt`、虚径 guest 引擎 `zd_sv`、虚席会话宿主 `zd_vseat` 均为第一方 Rust 实现；旧 `zd_pty`/`zd_session`、`rust/proot` 与 C oracle 冻结留档，不再构建/打包；旧第三方终端、proot 套件、zstd-jni 及其兼容层均已清零。
> - **无第三方 HTTP 客户端**：`zdhttp` 是 Rust 自研的 HTTP/1.1 客户端，TLS 使用 `rustls` + `rustls-platform-verifier`（复用 Android 系统证书库）；原 HTTP 依赖与对应的 MPL-2.0 文本已移除。
> - **当前 UI**：首页、设置、终端、工作台、Agent 安装卡、ACP 原生会话均为 Compose；终端顶栏提供「管家」全屏管理面板，首页提供 5 页签工作台（权限 / 会话 / 环境 / 文件 / 文档）。

## 核心能力

### 终端会话

- **自研终端核心**：终端仿真由 `zd_vt` 提供，虚席 host（`zd_vseat`：共享页 seat、行规程、pane 管理）+ 虚径 guest 引擎（`zd_sv` + 静态内嵌 `libzd_sv_launch.so`，进程内 seccomp 虚拟化）是所有构建变体唯一的会话引擎；vim / htop 这类全屏 TUI 程序正常运行。旧 `zd_session` 内核 PTY 与 proot 会话回退已于 2027-01-02 切离并冻结。
- **原生分屏与保活**：虚席宿主支持一个主 pane + 一个分屏 pane，离开终端页不结束会话（前台服务保活）；App 进程被系统杀掉后会话结束，重进是全新会话。
- **Compose 终端页**：`ComposeTerminalActivity` + `terminal-core/.../zd/compose/`；渲染、IME、选区、缩放、复制/粘贴、回滚搜索和状态栏适配都是第一方 Compose/Kotlin，仿真与缓冲由 `zd_vt` 提供。
- **整屏快照**：每帧一次 JNI 调用取回整屏文本、样式和链接，不再逐行跨桥；终端顶栏保留三灯与完整标题。修复了软键盘弹收导致提示符重复写入回滚区的问题。
- **Shell Integration 与命令时间线**：`zd_vt` 解析 OSC 133（A/B/C/D）；App 启动时向 guest 写入 `etc/profile.d/zz-osc133.sh`，来宾 bash 自动在提示符与命令起止处发标记（保留已有 `PROMPT_COMMAND` 与主题 `PS1`，仅交互 bash 生效）。终端据此记录命令时间线（主屏/分屏、运行中/退出码、耗时、开始时间，最多 100 条，点击复制），并用真实的 B 标记提示符替代逐字猜测的命令行提取；无 shell 集成时自动回退旧路径。OSC 133 可由任意来宾程序伪造，只作提示与时间线，不参与危险命令安全边界。
- **后台命令完成通知**：App 在后台时，命令运行 ≥ 3 秒或退出码非 0 会通过既有 `agent` 通知渠道发完成/失败通知（只显示主屏/分屏、用时、退出码，不显示命令文本）；回到终端页自动撤销通知。

### 输入与命令确认

- **快捷键条**：提供 ESC / TAB / CTRL / SHIFT / 方向键 / Home / End / PgUp / PgDn / DEL 等按键；方向键遵循 DECCKM 模式，粘滞修饰键消费后清除，英文输入法联想不干扰终端输入。
- **高风险命令确认**：对危险命令弹窗，提取终端屏幕提示符后的真实命令行展示，而不是只读输入框行缓冲；对话框跟随当前皮肤配色、按钮统一收口。通过 SAF 选择的本地环境包同样过统一信任门与 SHA-256 校验，校验通过前不改动已有缓存。

### 皮肤与主题

- **全盘皮肤**：首页、设置、终端、管家、工作台、ACP 会话统一应用同一皮肤，内置预设顺序为经典、琥珀、复古绿、日光、苹果、跟随系统，并支持自定义皮肤；「跟随系统」浅色终端固定为纯黑，阳光模式提供高对比与最小字号/行距保护。经典/琥珀/复古绿/日光/跟随系统使用五套暖彩 ANSI 色板，「苹果」使用 Terminal.app 原版色板。
- **主题工坊**：外观实时预览、可读性检查与一键修正；整体 / 壳面 / 终端三组调色，壳面色板与终端 ANSI 0–15 精细调色，背景透明纹理（点阵 / 网格 / 斜纹 / 纸纹）；终端页签可设置照片背景图与 0–90% 遮罩（图片压缩存 App 私有目录，随自定义皮肤保存，不进皮肤 JSON）；复制后编辑、保存、删除，支持 JSON 导出/导入（颜色、ANSI 完整度、纹理与大小校验）。

### 内置 Debian 与自研引擎（虚层 / 虚席）

- **唯一会话引擎（2027-01-02 起）**：debug/release/QA 全部走 Rust 虚席——`libzd_sv_launch.so` 静态内嵌 `zd_sv` 引擎（进程内 `SECCOMP_RET_TRAP + SIGSYS` 系统调用/路径/exec 虚拟化，无 LD_PRELOAD、无独立 `libzd_sv.so`）+ `zd_vseat` host；旧 proot + 内核 PTY 会话路径已切离并 fail-closed，rootfs 未就绪时拒绝回退系统 shell。`libzd_proot.so` 已移除；ACP 原生会话/软件面板/Agent AppImage 解包统一走 `GuestExec` + `libzd_sv_launch.so`。
- **Debian 13.8**：运行时环境来自本仓 Release [`rootfs-13.8-2026.12.19`](https://github.com/pisces19860207/zhengdao-term/releases/tag/rootfs-13.8-2026.12.19)（签名索引已发布）；首次下载约 300 MB，之后可离线使用、`apt` 可安装软件。
- **签名索引与增量更新**：`schema 2` 的 rootfs 索引由 Ed25519 签名；App 按 `env` 比对版本，命中基线走 `RootfsDelta` 增量补丁（13.7→13.8 已发布），失败自动回退全量；下载支持断点续传、镜像与分片。
- **免 root**：由虚席引擎在进程内映射 rootfs 视图（见上）；管理侧一次性 guest 执行统一复用 `zd_sv_launch` 静态内嵌虚径引擎，不依赖任何 proot 或第三方二进制。
- **兼容修复**：按 Hermes 实测修复 `/dev/shm`、缓存 bind 与 Git 低速阈值；修正初始栈 argv/env 排列，避免 Node/npm/npx 在 libuv `process.title` 下溢时崩溃；保留 shebang 解释器 `argv[0]` 以兼容 busybox `/bin/sh`。
- **运行时保真度**：虚席起会话前执行 guest 环境准备（DNS/时区自愈、`/etc/profile.d/` 脚本、`/tmp` 清理、启动提示横幅）；客户机 hostname 固定 `zhengdao`（`uname(2)` nodename 改写 + `/etc/hostname`）；虚席/虚径路径 `/proc` 为宿主直通（`/proc/meminfo` 为宿主视图、`/proc/sys/kernel/hostname` 隐藏，见 launch plan 告警）；PTY leader 退出后同组后台回收、`Ctrl+C`/`jobs` 作业控制回归与 200 轮 soak；VT 将 ZWJ、肤色修饰符、区域指示符与键帽保留为单格 grapheme。

### 管家面板（终端顶栏）

终端顶栏「管家」展开 Compose 全屏面板，5 个页签，不新建 Activity、不开本地端口：

- **进程**：列出 PID / PPID / UID / STAT / CPU% / RSS / 命令行；保护会话宿主与关键进程，确认后结束进程或进程组（SIGTERM → SIGKILL）；前台每秒刷新，离屏即停。
- **命令**：OSC 133 命令时间线，按最新在前列出主屏/分屏命令、运行中或退出码、耗时与开始时间，点击命令复制，可一键清空；没有记录时显示空状态说明。
- **软件**：`dpkg` 已装列表、搜索、`apt` 源搜索与安装/更新/卸载；默认隐藏 base/依赖/X11/lib 等系统包，可切换「显示系统组件」；基线包锁定，不批量清理依赖。
- **Agent**：安装/更新/卸载与入口管理。清单为 Ed25519 签名的 `rootfs/agents.json`，支持 `apt` / `direct` / `script` 渠道、版本比较与安装记录；direct 直链走镜像候选链（多源/分片/断点续传，与 rootfs 下载同一内核）；出厂 4 个 Agent（Claude Code、Hermes、AGY CLI、Codex）按 id 合并，未知 id 追加；卸载按文件清单执行并可选择保留或清理配置。
- **模型 / 供应商**：为 Claude、Codex、Gemini、Kimi、Qwen、DSH 读写各自配置；列出/新增/切换/删除供应商（`base_url` / `api_key` / `model`），切换前备份、格式校验、原子替换并带事务回滚；列表仅显示脱敏后的 Key。

### ACP 原生会话

- Rust 侧 `acpsession` / `acpfs` / `acpterm` 通过 **stdio JSON-RPC** 驱动 Agent；`AcpSessionActivity` 提供原生 Compose 消息流、思考折叠、计划待办、工具调用（text / diff 着色 / terminal 输出 / image / resource 卡片）、权限确认、取消与停止，不使用 WebView。
- 客户端能力包括 `fs/read_text_file`、`fs/write_text_file` 和 `terminal/create|output|wait_for_exit|kill|release`，统一走虚径 guest 视图；支持模式/配置切换、`/` 命令补全、图片/音频/资源附件与 `resource_link`。
- ACP 入口注册表共 8 项：CodeBuddy、Kimi、Qwen、Gemini、DSH、`claude-code-acp`、`codex-acp`、Antigravity；无 ACP 的 Agent 可回退终端 TUI。
- 登录引导覆盖 API Key、设备码/二维码（第一方 `AcpQr`）和 OAuth（打开系统浏览器、PKCE/loopback 回调后自动确认）；登录状态原子写到 `~/.zhengdao`，权限 0600。

### 工作台（首页）

首页「工作台」是通用工具箱，5 个职责单一的页签：**权限 / 会话 / 环境 / 文件 / 文档**。原 `3D` 页签已撤下入口，`Scene3DWorkbench` 与 `rust/scene3d` 继续冻结保留，不再在 App 内展示；进程列表收口在终端顶栏「管家」面板。

- **权限**：通知权限 → 所有文件访问 → 电池优化白名单，逐项展示真实状态与入口；新装默认未授予，首次进入即显化引导。
- **会话**：前台保活服务与终端会话状态、保活开关；不伪造任务队列，进程列表归「管家」。
- **环境**：环境体检（发行版 / 虚径启动器 / 根文件系统占用 / 可清理缓存）、配置快照导入导出、本机监听端口（127.0.0.1）状态与快捷打开。
- **文件**：App 内 SD 卡文件管理（浏览、打开、重命名、删除、新建文件夹、从私有目录导入、导出），不再混放端口。
- **文档**：`txt` / `md`（仅 UTF-8）分页阅读与编辑；查找/替换、字号与换行设置、页码/字数/行字节状态、最近打开按日期分组与长按删除、未保存关闭确认、记住上次位置、外部修改冲突提示与原子保存；新建/打开/保存统一在上方工具栏，文件浏览优先 App 内 SD 卡浏览器，SAF 仅作补充入口，仍支持直写 sdcard。Rust `textdoc` 常驻文档切片与行索引，Compose 只取当前页；guest 可用 `zd doc list|read|search|replace|open|save|status` 经私有 Unix socket 文档桥操作同一份文档（不监听 TCP 端口）。

### 自研网络层 `zdhttp`

`rust/core/src/zdhttp/` 是第一方 Rust HTTP/1.1 客户端，不再使用 OkHttp：支持 GET/POST/PUT/DELETE、chunked、gzip/deflate（多 member 流式解压 + CRC32/ISIZE 完整性校验）、Range/206/416 续传、multipart、SSE、OAuth PKCE + loopback、HTTP/SOCKS5 代理、系统/DNS-over-HTTPS/DNS-over-TLS 解析、Happy Eyeballs、幂等重试、429 `Retry-After` 与熔断；弱网/网络切换带下载看门狗、动态代理/断点续传/动态 DNS 自愈；Hugging Face 下载带镜像回退、ETag 条件请求与 LFS SHA-256 校验。

## 架构

```
Compose UI / Android 平台接入（Kotlin）
                 │
           rust/zdjni（统一 JNI 桥）
                 │
  Rust：core / vt / probe / scene3d / zd_sv / zd_vseat / zd_sv_launch（编入产物）
  冻结档案：pty / session / proot（不再编入 APK）
```

### Rust 核心（`rust/`）

| crate | 产物 | 负责 |
|---|---|---|
| `rust/zdjni` | `libzd_jni.so` | 统一 JNI 桥 `ZdJni`：参数/数组预算、错误映射、句柄、回调、模块调度；静态编入 core / vt / probe / scene3d / zd_vseat（及 read-only `zd_vpath_launch`）。内核 PTY / `zd_session` 已于 2027-01-02 切离。桥声明、Rust 出口与文档由单一清单门禁对齐。 |
| `rust/core` | 静态库（`rlib`） | 第一方业务与系统核心：SHA-256 / Ed25519、`runtime_*`（环境自愈、启动计划、rootfs 安装/索引/增量/归档）、`zdhttp`、`acpsession`/`acpfs`/`acpterm`、`textdoc`/`docbridge`、`agentstore`、`providerstore`、`software`、`guestexec`/`vseat_exec`、文档/知识库、场景/工作台逻辑、日志与存储审计等。 |
| `rust/vt` | 静态库（`rlib`） | 终端仿真核心 `zd_vt`：按 ECMA-48、DEC VT100/VT220、xterm ctlseqs、terminfo 与 Unicode 公开数据独立实现；解析、缓冲、真彩色、wcwidth、组合字符等。 |
| `rust/pty` | 源码档案（冻结） | 第一方 PTY 核心 `zd_pty`；2027-01-02 起不再编入 `libzd_jni.so` / 不进 APK。 |
| `rust/session` | 源码档案（冻结） | 第一方内核 PTY 会话宿主 `zd_session`；2027-01-02 起不再编入 `libzd_jni.so` / 不进 APK。 |
| `rust/proot` | 冻结源码档案（不构建/不打包） | 历史 `zd_proot` Clean-room 实现（2027-01-02 切离生产包，`libzd_proot.so` 已删除）；仅保留源码与历史文档 [`docs/PROOT-SYSCALL-MATRIX.md`](docs/PROOT-SYSCALL-MATRIX.md)。 |
| `rust/zd_sv` | 静态库（`staticlib`，内嵌进启动器） | 虚席 guest 引擎：进程内 `SECCOMP_RET_TRAP + SIGSYS` 系统调用/路径/exec 虚拟化；`--features ffi,pure,embed` 产出 `libzd_sv.a` 静态编入 `libzd_sv_launch.so`（C 版 `tools/zd-sv/zd_sv.c` 仅作冻结 oracle）。 |
| `rust/zd_vseat` | 静态库（`rlib`，编入 `libzd_jni.so`） | 虚席 host：行规程、共享页 seat 编解码、输出队列、pane 管理、会话 spawn/信号/resize 与回收。 |
| `rust/zd_sv_launch` | `libzd_sv_launch.so`（独立 ET_DYN） | no_std 静态内嵌引擎启动器：`.init_array` 构造器自装 seccomp filter 后 execv 装载 guest ELF；v0.2.8 起 release 生产默认。 |
| `rust/probe` | 静态库（`rlib`） | 内核能力探测 `zd_probe`（`no_new_privs`、seccomp、ptrace）。 |
| `rust/scene3d` | 静态库（`rlib`） | 3D 核心 `zhengdao_scene3d`：第一方数学、程序化人体、Loop 细分、XPBD 布料、PBR/IBL/SSS、ACES/FXAA、极简 GLB/glTF 2.0 解析；GPU 抽象使用 `wgpu`。 |

- Rust 预编产物（生产）共两个：`native-core/.../libzd_jni.so`、`terminal-core/.../libzd_sv_launch.so`（APK 不含 `libzd_proot.so`）；另有 `vseatqa` 变体专用 jniLibs（`libzd_jni.so` / `libzd_sv.so` 档案 / `libzd_sv_launch.so`，同为第一方）。均在仓库内预编、同提交更新源码指纹/大小/SHA-256 并受 CI 校验（见 [`PROVENANCE.md`](PROVENANCE.md) §4）。
- **运行时收口（T13）**：环境自愈、启动计划、rootfs 安装/更新计划、增量补丁与归档编排全部由 `rust/core` 的 `runtime_*` 状态机负责；Kotlin 只做 Compose、Android 权限/生命周期与薄 JNI 调用。
- 第三方 Rust 依赖已大幅收紧：`hex`、`pollster`、`num-bigint` 改为第一方，JNI 绑定第一方实现；保留 `libc`、`sha2`、`tar`、`flate2`、`ruzstd`、`rustls` 系、`wgpu` 等必要底层库。`unsafe` 仅允许在登记的 FFI/syscall 薄边界内并带 `SAFETY` 说明（见 [`docs/UNSAFE-AUDIT.md`](docs/UNSAFE-AUDIT.md)）。

### Kotlin / Compose 外壳

- 四个 Gradle 模块：`:app`（首页、设置、终端、工作台、Agent 卡、ACP 会话）、`:terminal-core`（Compose 终端视图与 Android 适配）、`:core`、`:native-core`（JNI Kotlin 入口 + 预编 `libzd_jni.so`）。
- Kotlin 只保留 Compose UI、Activity/Service/通知/权限/SAF/剪贴板/SharedPreferences 等 Android 平台接口及薄 JNI 转发；核心算法、网络、解析、事务与状态逻辑均以 Rust 为唯一真源。Rust 不可用或校验失败时直接显式失败，不静默回退到 Kotlin 备用实现。

## 与证道的关系

| | 证道（主仓） | 证道终端（本仓） |
|---|---|---|
| 定位 | 认知型 harness：抱朴 ＋ 玄览 | 终端环境：虚席/虚径 ＋ rootfs ＋ Agent 工作台 |
| 跑命令 | 不跑 shell、不起子进程 | 就是用来跑命令的 |
| 安装包 | 独立 APK，Agent 不依赖终端 | 独立 APK，可与证道并存 |

两仓永不合并、互不接管；证道不会替终端做决定，终端也不接管抱朴。

## 要求

- **Android 16（API 36）或更高版本**
- **arm64-v8a** 设备（只提供 arm64 单架构包）
- 首次装环境需联网（约 300 MB）；装好之后终端可离线用

## 使用

1. 从 [Releases](https://github.com/pisces19860207/zhengdao-term/releases) 下载 APK 安装（同签名可覆盖升级，数据保留）。
2. **不想每次手动下载更新**：装 [Obtainium](https://f-droid.org/app/dev.imranr.obtainium.fdroid)（F-Droid 上可装；或其分支 [ObtainX](https://f-droid.org/packages/dev.bikram.obtainx)）→「添加应用」→ 填本仓库地址 `https://github.com/pisces19860207/zhengdao-term`，之后它会自动跟进本仓库 Releases 并提醒更新（APK 资产名需含 `arm64`）。
3. **用 F-Droid 类客户端（自建源）**：F-Droid / Droid-ify / Neo Store 里「设置 → 存储库 → 添加存储库」填 `https://pisces19860207.github.io/zhengdao-term/fdroid/repo`，即可搜索、安装并接收本仓签名的更新。这是闭源的**自建源**（不是 F-Droid 官方主仓）；仓库签名证书 SHA-256：`C0:4C:50:DC:53:73:91:F5:BD:29:75:72:F0:B8:D4:6F:18:B7:13:D3:D0:2E:DC:44:67:72:73:FA:E8:54:21:3C`。
4. 首次打开，在系统设置里授予「所有文件访问」；在 App 内下载 Debian 环境（支持断点续传与增量更新）。
5. 打开终端后用 `apt install` 按需装包；终端顶栏点「管家」管理进程、命令、软件、Agent 与模型供应商。
6. 需要 Agent 时进「Agent 安装卡」安装；已安装的 Agent 可从卡片进入终端 TUI，或在 ACP 入口打开原生 ACP 会话。
7. 首页「工作台」提供 权限 / 会话 / 环境 / 文件 / 文档 五页签。

环境包与签名 Agent 清单都从本仓 Release / `main` 发布：`rootfs/agents.json` 与 `.sig` 在仓库内成对维护，Ed25519 公钥固化在 APK；rootfs 索引同样验签后才生效。主仓 2026-10-28 之前的 rootfs 资产只留给旧版 App 取用，不再更新。

## 权限（为什么需要）

工作台「权限」页集中展示通知、所有文件访问、电池优化白名单三项状态与申请入口（按此顺序）；**新装默认未授予**，不会假设已有权限。未授予通知权限时前台保活服务仍可运行，但通知不会出现在通知栏。

| 权限 | 用途 |
|---|---|
| `INTERNET` / `ACCESS_NETWORK_STATE` | 下载 rootfs 与 Agent、`apt` 与终端内命令联网、判断网络状态 |
| `MANAGE_EXTERNAL_STORAGE`（所有文件访问） | 终端进程读写共享目录（如 `Download/证道`）；不授予只能在 App 私有目录工作 |
| `FOREGROUND_SERVICE` / `FOREGROUND_SERVICE_SPECIAL_USE` | 长会话保活：离开终端页后会话继续运行 |
| `POST_NOTIFICATIONS` | 保活通知（常驻会话状态、停止会话入口）；新装默认关闭，未授权时通知不可见 |
| `WAKE_LOCK` | 前台服务持 `PARTIAL_WAKE_LOCK`，屏幕熄灭时避免 CPU 休眠掐断会话（空闲时自动释放） |
| `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` | 在用户确认后跳转电池优化白名单 |

## 安全

⚠️ **终端不是安全沙箱**：里面的进程与 App 是同一个 Android UID、同一个内核与网络栈，能读写 App 能读写的文件。只运行你信任的命令，不要拿它跑来源不明的脚本。

已经落地的边界包括：rootfs 索引与 Agent 清单的 Ed25519 验签、下载/安装 SHA-256 校验、Agent 文件与路径的目录 fd / `O_NOFOLLOW` 防逃逸、卸载与供应商切换的事务回滚、JNI 数组/字符串预算、虚径/虚席引擎系统调用 fail-closed、TLS 证书链与装订 OCSP 校验。安全边界与未覆盖范围见 [`docs/FEATURE-LEDGER.md`](docs/FEATURE-LEDGER.md) 与 [`docs/UNSAFE-AUDIT.md`](docs/UNSAFE-AUDIT.md)。

## 许可与第三方

- 本仓第一方代码为项目原创；自 2026-10-11 起「保留所有权利」，不授予任何明示或默示许可，不允许自行从源码构建、修改、反向工程、反编译或反汇编，不得再分发或商用（仅法律强制允许的情形及第三方组件依其各自许可证享有的权利除外）；商业使用需事先取得书面许可。官方发布的安装包可免费下载、安装并运行（个人非商业使用），见 LICENSE §二.4；源码许可不因此放宽。条款见 [`LICENSE`](LICENSE)；外部贡献须先签署 [`CLA.md`](CLA.md)。
- 第三方组件与数据（完整清单见 [`THIRD-PARTY-LICENSES.md`](THIRD-PARTY-LICENSES.md)，来源与改动见 [`PROVENANCE.md`](PROVENANCE.md)）：
  - AndroidX / Compose / Kotlin、Rust 依赖 crate（Apache-2.0 / MIT / ISC 等；含 Compose 传递依赖带入的 `libandroidx.graphics.path.so`；TLS 使用 `rustls` + `rustls-platform-verifier`）。
  - `Unicode License V3`：`rust/vt/src/wcwidth_tables.rs` 显示宽度区间表由 Unicode Character Database 15.1.0 生成；随包附带 `UNICODE-LICENSE.txt`。
  - Debian rootfs 及其中的软件包（各自许可证；当前运行时 13.8）。
  - JetBrains Maple Mono 字体（OFL-1.1，已子集化）。
- 仓库内无第三方终端衍生源码或第三方预编译原生库；`jniLibs` 只有第一方自研产物（`libzd_jni.so`、`libzd_sv_launch.so`，及 `vseatqa` 变体目录内的 QA 产物；不含 `libzd_proot.so`），见 [`PROVENANCE.md`](PROVENANCE.md) §4。许可证正文在 [`licenses/`](licenses/)，APK 随包装配第一方 `LICENSE`、第三方清单、许可证正文与 NOTICE，可在「设置 → 查看随包许可证」内阅读。

## 构建与测试

官方包的构建口径（仅用于可复现与可审计；**许可仍以 `LICENSE` 为准**，不授权自行构建后再分发）：

- JDK 21、Gradle 9.6（wrapper 自带）、AGP 9.4.0、Kotlin 2.2.10
- `compileSdk` = 37，`minSdk` / `targetSdk` = 36，ABI 仅 `arm64-v8a`
- `applicationId` = `com.example.zhengdao.term`（与主仓不同，可并存安装）
- Rust 工具链 + Android NDK r27（`27.2.12479018`）重建原生库
- 克隆后可直接 Gradle 构建：Rust 预编产物已入库，不需要 `mavenLocal()`，也不依赖主仓先发布

```bash
# Android / Kotlin
./gradlew :app:assembleDebug      # 产物：app/build/outputs/apk/debug/app-debug.apk
./gradlew :app:testDebugUnitTest :terminal-core:testDebugUnitTest

# Rust 核心单测（与 CI 同口径的 9 个 crate；rust/scene3d 冻结不在测试环）
for crate in rust/core rust/pty rust/probe rust/vt rust/zdjni rust/session rust/zd_vseat rust/zd_sv rust/zd_sv_launch; do
  (cd "$crate" && cargo test --quiet --locked)
done

# 重建 aarch64-linux-android 原生库（Linux/macOS 或 WSL/Git Bash）
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash rust/build-android.sh

# 重建静态内嵌引擎启动器 libzd_sv_launch.so（v0.2.8 起 release 生产默认）
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash tools/zd-sv/build-proto.sh


# 重新生成显示宽度表（Unicode 15.1.0）
python3 rust/vt/tools/gen_wcwidth.py

# 仓库门禁（与 CI 同口径）
python3 tools/check-purity-and-deps.py          # 语言纯度 / 旧名 / 依赖登记
python3 tools/check-unsafe.py                    # unsafe 边界与 SAFETY 登记
python3 tools/jni_bridge_manifest.py --check     # JNI 桥单一来源清单
python3 tools/check_jni_signatures.py            # JNI 描述符
python3 tools/check-security-gates.py           # 安全边界：Manifest / 原生产物来源 / Kotlin 宿主边界 / 密钥与 CI 权限
```

改动 Rust 源码后必须重建入库 `.so`，CI 会校验源码指纹、导出符号、16 KB 页对齐、安全边界与许可证装配。参与开发或代理作业前必读 [`AGENTS.md`](AGENTS.md)（原生产物同提交、测试门禁、CI 结论核实与发布边界）。

## 致谢

- [Debian](https://www.debian.org/) —— 终端环境底座
- [astral-sh/uv](https://github.com/astral-sh/uv) —— Hermes 等 Agent 安装依赖用的 Python 包管理器
- [JetBrains Maple Mono](https://github.com/subframe7536/maple-font) —— 终端字体（OFL-1.1）
- Rust 依赖 crate 与 [Unicode Character Database](https://www.unicode.org/) 显示宽度数据（Unicode License V3）
- 终端仿真 `zd_vt`、虚径 `zd_sv`、虚席 `zd_vseat` 均为本仓自研实现；旧 `zd_pty`/`zd_session`/`rust/proot` 冻结留档不再打包

---

**English (short)**: Zhengdao Terminal is a standalone Android app for a Linux terminal and Agent environment. A Debian 13.8 rootfs runs exclusively through the first-party Rust vseat in-process engine (`zd_vseat` + `zd_sv`); the legacy proot + kernel-PTY stack has been fully cut: `libzd_proot.so` is removed, `rust/proot` is frozen as source archive only, and ACP/software management/AppImage extraction run through the same `libzd_sv_launch.so` path. Terminal emulation (`zd_vt`) is first-party. The Kotlin/Compose app adds a native management panel (processes, command timeline, apt software, signed agents, model providers), native ACP sessions over stdio JSON-RPC, and a five-tab workbench (permissions, sessions, environment, files, documents) with a UTF-8 document editor, in-app SD-card file management, and a full-app skin studio with terminal background photos/scrim, Apple and warm ANSI presets, JSON import/export, transparent textures and fine ANSI palette tuning (the former 3D tab entry is removed while the `scene3d` crate stays frozen in the repository). Network access uses the first-party Rust `zdhttp` HTTP/1.1 client with system-backed TLS, and rootfs/update/launch state machines are consolidated in Rust. No third-party terminal emulator, terminal multiplexer, or HTTP client remains. Requires Android 16+ on arm64. The terminal is **not a security sandbox** — run only commands you trust. Updates are published as GitHub Releases; adding this repository's GitHub URL to Obtainium (or ObtainX) gives automatic release-tracking and update notifications. F-Droid-compatible clients can also add the self-hosted repo `https://pisces19860207.github.io/zhengdao-term/fdroid/repo` (closed-source self-hosted repo, not the official F-Droid main repository). Full details, licensing and build commands are above.
