# 证道终端（Zhengdao Terminal）

装在手机上的 Linux 终端与 Agent 运行环境：真 PTY、Debian rootfs、自研 Rust 内核。**免 root、免第三方终端套件、免 Shizuku，不用连电脑。**

它从 [证道](https://github.com/pisces19860207/zhengdao) 拆出，是一个独立 App：不依赖抱朴，也不由抱朴接管。

> **当前状态（2026-12-19）**
>
> - **定型 / 维护模式**：Rust 核心与 Kotlin/Compose 界面已收口，3D 工作台完成真机验收并冻结；后续除非使用中发现问题，不再规划新功能。
> - **维护期 proot 修复（0.1.18）**：fork/SIGSTOP 交接补登记、seccomp-SIGSYS 模拟后 syscall 状态复位、`SO_PEERCRED` 在伪 root 下改写 uid/gid，修复 hermes 停在 tracing stop、首次开终端 `ENOENT` 与 `unsafe_control_peer`。
> - **安全 / 稳定性加固（0.1.19，T8–T11 四轮审查 60 项）**：proot/probe 23 项（scratch 槽位独占、ELF 映射防覆盖与溢出、clone 子状态竞态、ptrace sysinfo 探测等）；core/pty/vt 16 项（tar 硬链路径穿越、wait/exec 错误路径、copy_tree 保留硬链与 mtime、越界软链拒绝等）；core/zdjni/vt 14 项（JSON 深度、JNI 数组与 docx/b64 上限、句柄重入与 panic 失效、知识库扫描上限等）；ChatGPT 审查 7 项（syscall 替换失败 fail-closed、glTF 外部 buffer TOCTOU/预算、JNI 总预算、Bitmap 所有权、scratch 握手解耦、rootfs 复制/解包语义报告）。`libzd_jni.so` 6,952,984 B，`libzd_proot.so` 685,664 B。
> - 终端核心已全部自研 Rust：PTY、终端仿真（`zd_vt`）、proot 引擎（ptrace + 用户态 ELF loader）、能力探测、rootfs 解包/落盘、哈希/签名、环境逻辑等。**不再依赖任何第三方终端模拟器、PTY 库或旧 proot 四件套。**
> - JNI 统一收口为 `rust/zdjni` → `libzd_jni.so`；proot 引擎另编为独立可执行 `libzd_proot.so`。
> - UI 层已收敛：旧 `TerminalActivity`、`zd/view/**`、`zd/textselection/**` 与旧布局已删除；唯一终端页是第一方 **Compose 终端视图层**（`ComposeTerminalActivity` + `zd/compose/`）。首页、设置页、终端页均已适配状态栏；终端顶栏保持三灯与 17sp 标题。
> - `zd/terminal/` 下的 `WcWidth`、`ByteQueue`、`TerminalSession`、`TerminalColors`、`TerminalColorScheme`、`TextStyle` 已全部重写为第一方 Kotlin 实现，原 `KeyHandler` 已删除；App 内终端代码均为第一方实现。
> - 非核心逻辑已完成部分 Rust 化：rootfs 索引/标记/补丁元数据解析与解包落盘、Ed25519 验签、环境包缓存遍历/清理、环境自愈配置生成、Hermes 安装脚本生成与补丁、HTTP 客户端（自研 HTTP/1.1 + rustls，替代 OkHttp）与断点续传/镜像回退等均调用 `rust/core`；仍留在 Kotlin 的主要是 Android 侧编排与接入（`SessionManager`/`SessionService` 的会话生命周期、设置页 SharedPreferences/SAF、Agent 安装流程调度等）。目标形态是 **Rust 做核心，Kotlin 只留外壳、UI 与系统接入**。

## 它是什么

- **真 PTY**：PTY 与终端仿真核心由自研 Rust 实现，vim / htop 这类全屏 TUI 程序可正常运行。
- **真 Debian**：首次在 App 内下载 Debian rootfs（约 200 MB，需联网），之后 `apt` 可用。当前运行时环境包为 **Debian 13.8**（`rootfs-13.8-2026.12.18`，签名索引已发布）；环境更新支持增量补丁（13.7→13.8 补丁已发布；命中基线时走 `RootfsDelta`，失败自动回退全量）。
- **免 root**：自研 Rust proot 引擎 `zd_proot` 把 rootfs 映射进来——不需要 root、不需要第三方终端套件、不需要 Shizuku。
- **单主会话 + 原生分屏**：自研 `zd_session` 宿主托管主会话与至多一个分屏 pane；离开终端页不结束会话（前台服务保活）。App 进程若被系统杀掉，会话也随之结束，重进是全新会话。
- **Agent 安装卡**：Hermes / Claude Code / Codex / AGY CLI 都**不是预装**，点了安装才有；安装进度与报错在终端可见，失败可重试。
- **工作台**：首页入口的通用工具箱，5 个页签：任务、环境、文件/服务、3D、Agent。3D 页由自研 Rust 核心离屏渲染，内置程序化 3D 人体（4 套服装、6 种衣色、4 种肤色、身高/体型调节），支持写实高模 / 写实 LOD / 经典低模切换：Loop 细分曲面（高模 2 次 / LOD 1 次）、XPBD 垂坠布料、Cook-Torrance PBR + 程序化 split-sum IBL + 阴影 + 预积分皮肤 SSS + 皮肤双叶高光与毛孔/血色噪声法线、眼睛角膜 Fresnel 反光与虹膜/瞳孔层次、hair cards 发片、ACES 色调映射与 FXAA 近似抗锯齿，并显示顶点/面数/构建与渲染耗时；可一键导出「定妆四视图」（前/右/后/左，统一俯仰与缩放）并附角色参数存档 JSON 以便复现，生成期间预览自动让路，产物先写临时文件再统一改名、失败可整体回滚；预览区支持拖动旋转、双指缩放与双击复位视角；也支持从 `/root/3d/` 或系统文件选择器加载 GLB/glTF 模型（导入按 64 MB 上限边拷边计数、先写临时文件再原子改名，导入前还会在解析层校验 JSON 值预算、buffer 数量与预估累计字节、GLB 声明长度自洽、图元/节点/顶点/索引上限）。真机压测与验收数据见 `docs/验收-3D工作台-2026-12-18.md`。

## 架构

### Rust 核心（`rust/`）

| crate / 目录 | 产物 | 负责 |
|---|---|---|
| `rust/zdjni` | `libzd_jni.so` | 统一 JNI 桥 `ZdJni`：参数转换、模块调度、统一错误、资源句柄、回调；静态编入 core / vt / pty / probe / scene3d |
| `rust/core` | 静态库（`rlib`） | 纯 Rust 核心：SHA-256、Ed25519 验签、tar/zstd 解包（`ruzstd`）、rootfs 落盘安装、目录统计、ops、Git 加速、知识库与 `.docx` 正文解析、缓存判定、终端视图层纯算法（`pure.rs`）与终端纯规则（`rules.rs`）、存储审计等 |
| `rust/vt` | 静态库（`rlib`） | 终端仿真核心 `zd_vt`：按 ECMA-48 / DEC VT100 / VT220 / xterm ctlseqs / terminfo / UCD 公开规格独立实现；parser、emulator、buffer、row、termcap、wcwidth、真彩色、256 色、组合字符 |
| `rust/pty` | 静态库（`rlib`） | 自研 PTY 核心 `zd_pty`，替换旧第三方 PTY 库 |
| `rust/proot` | `libzd_proot.so`（独立可执行） | clean-room 自研 Rust proot 引擎 `zd_proot`：ptrace 系统调用翻译、路径/bind 映射、用户态 ELF loader、伪 root、`--link2symlink` |
| `rust/probe` | 静态库（`rlib`） | 内核能力探测 `zd_probe`（`no_new_privs` / seccomp / ptrace） |
| `rust/scene3d` | 静态库（`rlib`） | 自研 3D 渲染核心 `zhengdao_scene3d`：第一方 Vec3/Mat4 数学、程序化人体基模/换装/体型调节、Loop 细分曲面与高模/LOD、XPBD 布料、写实向程序化人体、程序化环境/BRDF LUT/皮肤预积分 LUT、Cook-Torrance PBR + split-sum IBL + 阴影 + SSS + 皮肤双叶高光/毛孔噪声、眼睛角膜反光与虹膜层次、hair cards、ACES + FXAA、极简 GLB/glTF 2.0 解析；GPU 抽象使用 `wgpu` |

- `rust/vt`、`rust/pty`、`rust/proot` 均为**第一方自研**，不再携带第三方终端源码；旧的 `rust/term`（`zd_term`）已删除。
- 原第三方 proot 四件套（`libproot.so` / loader / talloc / shmem）与 `zstd-jni` 已删除。仓库内 `jniLibs` 只有第一方预编产物：`libzd_jni.so`、`libzd_proot.so`。
- CI 校验 `libzd_jni.so` 的源码指纹与导出符号、入库 `.so` 的 16 KB 页对齐，并在 aarch64 Linux 上跑 proot 真实行为集成测试（`tools/proot-integration-test.sh`）。

### Kotlin 外壳与界面

- 四个 Gradle 模块：`:app`（外壳、入口/设置/Agent 卡、终端页）、`:terminal-core`（视图与剩余逻辑）、`:core`、`:native-core`（JNI 桥 Kotlin 入口 + 预编 `libzd_jni.so`）。
- **终端页** `ComposeTerminalActivity` + `terminal-core/.../zd/compose/`：第一方 Compose 视图层，是唯一终端页；渲染、IME、选区、缩放与状态栏适配都在 Kotlin/Compose，仿真与缓冲由 `zd_vt` 提供。
- `zd/terminal/` 已全部为第一方实现：宽度表随 `rust/vt` 的 Unicode 15.1.0 数据同步生成，样式编码、调色板、字节队列与会话生命周期均由本仓独立编写。
- 剩余 Kotlin 逻辑以平台编排与接入为主（会话编排、rootfs 下载/索引、设置逻辑、Agent 安装等）；可明显下沉的纯逻辑已基本迁完，不再规划大规模迁移。

## 与证道的关系

| | 证道（主仓） | 证道终端（本仓） |
|---|---|---|
| 定位 | 认知型 harness：抱朴 ＋ 玄览 | 终端环境：PTY ＋ rootfs ＋ proot 引擎 |
| 跑命令 | 不跑 shell、不起子进程 | 就是用来跑命令的 |
| 安装包 | 独立 APK，Agent 不依赖终端 | 独立 APK，可与证道并存 |

两仓永不合并、互不接管；证道不会替终端做决定，终端也不接管抱朴。

## 要求

- **Android 16（API 36）或更高版本**
- **arm64-v8a** 设备（只提供 arm64 单架构包）
- 首次装环境需联网（约 200 MB）；装好之后终端可离线用

## 使用

1. 从 [Releases](https://github.com/pisces19860207/zhengdao-term/releases) 下载 APK 安装（同签名可覆盖升级，数据保留）。
2. 首次打开，在系统设置里授予「所有文件访问」；在 App 内下载 Debian 环境（支持断点续传）。
3. 下载完成后打开终端；`apt install` 按需装包。
4. 需要 Agent 时，进「Agent 安装卡」点安装，装好后启动。

环境包从本仓 [Releases](https://github.com/pisces19860207/zhengdao-term/releases) 发布；主仓 2026-10-28 之前的 rootfs 资产只留给旧版 App 取用，不再更新。

## 权限（为什么需要）

| 权限 | 用途 |
|---|---|
| `INTERNET` / `ACCESS_NETWORK_STATE` | 下载 rootfs、`apt` 与终端内命令联网、判断网络状态 |
| `MANAGE_EXTERNAL_STORAGE`（所有文件访问） | 终端进程要读写共享目录（如 `Download/证道`）；需在系统设置里单独授予，不授予只能在 App 私有目录工作 |
| `FOREGROUND_SERVICE` / `FOREGROUND_SERVICE_SPECIAL_USE` | 长会话保活：离开终端页后会话继续运行 |
| `POST_NOTIFICATIONS` | 保活通知；不给则通知不可见 |
| `WAKE_LOCK` | 前台服务持 `PARTIAL_WAKE_LOCK`，屏幕熄灭时避免 CPU 休眠掐断会话（空闲时自动释放） |
| `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` | 在用户确认后跳转电池优化白名单 |

## 安全

⚠️ **终端不是安全沙箱**：里面的进程与 App 是同一个 Android UID、同一个内核与网络栈，能读写 App 能读写的文件。只运行你信任的命令，不要拿它跑来源不明的脚本。

## 许可与第三方

- 本仓第一方代码为项目原创；自 2026-10-11 起「保留所有权利」，只允许浏览/克隆源码与安装官方包，不允许自行构建、修改、反向工程或再分发（法律强制允许的除外）；商业使用需事先取得书面许可。条款见 [`LICENSE`](LICENSE)。
- 第三方组件与数据（完整清单见 [`THIRD-PARTY-LICENSES.md`](THIRD-PARTY-LICENSES.md)，来源与改动见 [`PROVENANCE.md`](PROVENANCE.md)）：
  - 当前仓内无第三方终端项目衍生源码：原 Kotlin 模型/辅助文件已全部重写为第一方实现，视图层、选区层与旧布局已删除，终端仿真核心 `rust/vt` 为独立规格实现。本项目未聚合任何第三方终端主应用本体（GPL-3.0）。
  - AndroidX / Compose / Kotlin 与 Rust 依赖 crate（Apache-2.0 / MIT / ISC 等；含 Compose 传递依赖带入的 `libandroidx.graphics.path.so`；TLS 用 `rustls` + `rustls-platform-verifier`，曾用的 OkHttp/MPL-2.0 已随 P5 第 24 项移除）。
  - `Unicode License V3`：`rust/vt/src/wcwidth_tables.rs` 的显示宽度区间表由 Unicode Character Database 15.1.0 生成；随包附带 `UNICODE-LICENSE.txt`。
  - Debian rootfs 及其中的软件包（各自许可证；当前运行时 13.8）。
  - JetBrains Maple Mono 字体（OFL-1.1，已子集化）。
- 原第三方 proot 四件套（GPL/LGPL/BSD）与 `zstd-jni` 已删除；proot 引擎、PTY、终端仿真、rootfs 解包/落盘均为本仓自研 Rust（zstd 解码用纯 Rust `ruzstd`）。仓库 `jniLibs` 无第三方预编译库。
- 许可证正文在 [`licenses/`](licenses/)；APK 已随包装配第三方清单、Apache-2.0、Unicode 许可、NOTICE 与字体 OFL 全文，并可在「设置 → 查看随包许可证」内阅读。

## 构建与测试

官方包的构建口径（仅用于可复现与可审计；**许可仍以 `LICENSE` 为准**，不授权自行构建后再分发）：

- JDK 21、Gradle 9.6（wrapper 自带）、AGP 9.4.0、Kotlin 2.2.10
- `compileSdk` = 37，`minSdk` / `targetSdk` = 36，ABI 仅 `arm64-v8a`
- `applicationId` = `com.example.zhengdao.term`（与主仓 `com.example.zhengdao` 不同，可并存安装）
- Rust 工具链 + Android NDK r27（`27.2.12479018`）重建原生库
- 克隆后可直接 Gradle 构建：Rust 预编产物已入库，不需要 `mavenLocal()`，也不依赖主仓先发布

```bash
# Android / Kotlin
./gradlew :app:assembleDebug      # 产物：app/build/outputs/apk/debug/app-debug.apk
./gradlew :app:testDebugUnitTest :terminal-core:testDebugUnitTest

# Rust 核心单测
for crate in rust/core rust/pty rust/probe rust/vt rust/zdjni rust/proot rust/scene3d; do
  (cd "$crate" && cargo test --quiet --locked)
done

# 重建 aarch64-linux-android 原生库（在 Linux/macOS 或 WSL/Git Bash）
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash rust/build-android.sh

# proot 真实行为集成测试（需 aarch64 Linux；CI 有独立 job）
bash tools/proot-integration-test.sh

# 重新生成显示宽度表（Unicode 15.1.0）
python3 rust/vt/tools/gen_wcwidth.py

# 语言纯度 / 去 tmux(termux) / 第三方依赖登记门禁（CI 同款）
python3 tools/check-purity-and-deps.py
# unsafe 边界门禁（新增只许在允许模块 + 紧邻 SAFETY 说明；存量见 docs/UNSAFE-AUDIT.md）
python3 tools/check-unsafe.py
# JNI 桥单一来源清单门禁（Kotlin external 声明 / Rust 描述符 / docs/JNI-BRIDGE.md 一致）
python3 tools/jni_bridge_manifest.py --check
# PRoot syscall 对照矩阵 / 夹具标记 / 单测引用一致性门禁（P5 第 29 项）
python3 tools/check-proot-matrix.py
```

改动 Rust 源码后必须重建入库 `.so`，CI 会校验源码指纹、导出符号、16 KB 页对齐与许可证装配。参与开发或代理作业前必读 [`AGENTS.md`](AGENTS.md)（原生产物同提交、测试门禁、CI 结论核实与发布边界）。

## 致谢

- 早期终端形态的灵感来源是第三方 Android 终端项目；当前仓内已无其衍生源码或二进制
- [Debian](https://www.debian.org/) —— 终端环境底座
- [astral-sh/uv](https://github.com/astral-sh/uv) —— Hermes 等 Agent 安装依赖用的 Python 包管理器
- [JetBrains Maple Mono](https://github.com/subframe7536/maple-font) —— 终端字体（OFL-1.1）
- Rust 依赖 crate 与 [Unicode Character Database](https://www.unicode.org/) 显示宽度数据（Unicode License V3）
- 终端仿真 `zd_vt`、PTY `zd_pty`、proot 引擎 `zd_proot` 均为本仓自研实现，不含上游源码拷贝

---

**English (short)**: Zhengdao Terminal is a standalone Android app for a Linux terminal and Agent environment: a real PTY, Debian rootfs, and a self-developed Rust kernel (terminal emulation `zd_vt`, PTY, clean-room proot engine, rootfs extraction/installation, hashing/signing and more) behind a unified JNI layer (`libzd_jni.so`) plus standalone `libzd_proot.so`. The old Kotlin terminal view, selection layer and layouts are removed; the only terminal page is a first-party Kotlin/Compose view, and all former `zd/terminal` helpers are now first-party implementations. No third-party terminal-derived source or binaries remain. Kotlin keeps the shell/UI and some logic still being migrated. Requires Android 16+ on arm64. The terminal is **not a security sandbox** — run only commands you trust. Full details, licenses and build commands are above.
