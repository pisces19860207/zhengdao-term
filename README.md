# 证道终端（Zhengdao Terminal）

装在手机上的 Linux 终端与 Agent 环境：真 PTY、自研 Rust 终端核心、自研 Rust proot 引擎、Debian rootfs。**免 root、免 Termux、免 Shizuku、不用连电脑。**

它从 [证道](https://github.com/pisces19860207/zhengdao) 拆出，是两个独立 App；本仓的终端不依赖抱朴，也不由抱朴接管。

> **当前状态（2026-12-17）**
>
> 终端底层核心已 Rust 化：终端仿真、PTY、proot 引擎（ptrace + 用户态 ELF loader）、rootfs 解包/落盘、哈希/签名校验、缓存与环境自愈、Git 加速、知识库索引等。JNI 出口统一收口为 `rust/zdjni` → `libzd_jni.so`，proot 引擎独立编为 `libzd_proot.so`。
>
> Kotlin 保留外壳与界面，以及仍在迁移中的部分编排/会话/下载逻辑——本 README 不把未完成的迁移写成已完成。逐项进度以仓库 `main` 和 [Releases](https://github.com/pisces19860207/zhengdao-term/releases) 为准。

## 它是什么

- **真 PTY**：PTY、终端仿真核心均由自研 Rust 实现；vim / htop / tmux 这类全屏程序可正常运行。界面渲染、输入法、选区仍由 Kotlin 的终端视图层承担（视图层源自 Termux `terminal-view`，Apache-2.0）。
- **真 Debian**：首次在 App 内下载 Debian rootfs（约 200 MB，需联网），之后 `apt` 可用。当前运行时环境包为 Debian 13.7；`rootfs/build-rootfs.sh` 已跟进 13.8，待新环境包重建并签发后切换。
- **免 root**：自研 Rust proot 引擎 `zd_proot` 把 rootfs 映射进来——不需要 root、不需要 Termux、不需要 Shizuku。
- **单会话 tmux**：固定一个 tmux 会话 `zhengdao`，分屏在 tmux 内进行；离开终端页不结束会话（前台服务保活）。App 进程若被系统杀掉，会话也随之结束，重进是全新会话。
- **Agent 安装卡**：Hermes / Claude Code / Codex / AGY CLI 都**不是预装**，点了安装才有；安装进度与报错在终端可见，失败可重试。

## Rust 核心

| crate / 目录 | 产物 | 负责 |
|---|---|---|
| `rust/zdjni` | `libzd_jni.so` | 统一 JNI 桥（`ZdJni`）：参数转换、模块调度、错误、句柄、回调；静态编入 core / vt / pty / probe |
| `rust/core` | 静态库 | 纯 Rust 核心：SHA-256、Ed25519、tar/zstd 解包、rootfs 落盘安装、目录统计、ops、Git 加速、知识库索引、存储审计等 |
| `rust/vt` | 静态库 | 终端仿真核心（`zd_vt`）：按 ECMA-48 / xterm 规格独立实现；parser / emulator / buffer / row / termcap / wcwidth / 真彩色 / 256 色与组合字符 |
| `rust/pty` | 静态库 | 自研 PTY 核心，替换原 Termux `libtermux.so` |
| `rust/proot` | `libzd_proot.so`（独立可执行） | **clean-room 自研 Rust proot 引擎**：ptrace 系统调用翻译、路径与 bind 映射、用户态 ELF loader、伪 root、`--link2symlink` |
| `rust/probe` | 静态库 | 内核能力探测（no_new_privs / seccomp / ptrace） |

- 原 Termux proot 四件套（`libproot.so` / loader / talloc / shmem）已删除；`zstd-jni` 也已删除，zstd 解压走纯 Rust `ruzstd`。
- 入库的预编译原生库为第一方自研产物；CI 校验 `libzd_jni.so` 的源码指纹、导出符号与 16 KB 页对齐。
- Kotlin 侧仍在收尾的部分（会话编排、rootfs 下载与索引、缓存清理、环境自愈、设置逻辑、Agent 安装流程等）以源码为准；架构方向是 **Rust 做核心逻辑，Kotlin 做外壳与 UI**。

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

- 本仓第一方代码为项目原创；自 2026-10-11 起「保留所有权利」，只允许浏览/克隆源码与安装官方包，不允许自行构建、修改、反向工程或再分发（法律强制允许的除外）；商业使用需事先取得书面许可。
- 随包 / 构建期第三方组件：
  - Termux `terminal-emulator` / `terminal-view` / `textselection`（Apache-2.0）：仅视图与终端模型层为 Kotlin 改写；仿真核心 `rust/vt` 已改为按公开规格独立实现的第一方代码
  - AndroidX / Compose / Kotlin / OkHttp 与 Rust 依赖 crate（Apache-2.0 / MIT；含传递依赖带入的 `libandroidx.graphics.path.so`）
  - Unicode Character Database 15.1.0 显示宽度数据（Unicode License V3，用于 `rust/vt/src/wcwidth_tables.rs`）
  - Debian rootfs 及其中的软件包（各自许可证）
  - JetBrains Maple Mono 字体（OFL-1.1）
- 原 Termux proot 四件套（GPL/LGPL/BSD）与 `zstd-jni` 已删除；proot 引擎、PTY、终端仿真、rootfs 解包/落盘为本仓自研 Rust（zstd 解码用纯 Rust `ruzstd`）。
- 完整清单见 [`THIRD-PARTY-LICENSES.md`](THIRD-PARTY-LICENSES.md)、来源与改动见 [`PROVENANCE.md`](PROVENANCE.md)，许可证正文在 [`licenses/`](licenses/)。APK 已随包装配第三方清单、Apache-2.0 正文、MPL-2.0 正文、Unicode 许可、NOTICE 与字体 OFL 全文，并可在「设置 → 查看随包许可证」内阅读。
- 本仓第一方条款见 [`LICENSE`](LICENSE)；主仓的条款文件只覆盖主仓，不覆盖本仓。

## 构建与测试

官方包的构建口径（仅用于可复现与可审计；**许可仍以 `LICENSE` 为准**，不授权自行构建后再分发）：

- JDK 21、Gradle 9.6（wrapper 自带）、AGP 9.4.0、Kotlin 2.2.10
- `compileSdk` = 37，`minSdk` / `targetSdk` = 36，ABI 仅 `arm64-v8a`
- `applicationId` = `com.example.zhengdao.term`（与主仓 `com.example.zhengdao` 不同，可并存安装）
- 四个 Gradle 模块：`:app`（外壳/UI/终端页）、`:terminal-core`（终端逻辑与视图）、`:core`、`:native-core`（JNI 桥 Kotlin 入口 + 预编 `libzd_jni.so`）
- Rust 工具链 + Android NDK r27（`27.2.12479018`）重建原生库

```bash
# Android / Kotlin
./gradlew :app:assembleDebug      # 产物：app/build/outputs/apk/debug/app-debug.apk
./gradlew :app:testDebugUnitTest :terminal-core:testDebugUnitTest

# Rust 核心单测
for crate in rust/core rust/pty rust/probe rust/vt rust/zdjni rust/proot; do
  (cd "$crate" && cargo test --quiet --locked)
done

# 重建 aarch64-linux-android 原生库（在 Linux/macOS 或 WSL/Git Bash）
ANDROID_NDK_HOME=/path/to/ndk/27.2.12479018 bash rust/build-android.sh
```

Rust 核心产物已入库（`native-core/.../libzd_jni.so`、`terminal-core/.../libzd_proot.so`），克隆本仓即可直接 Gradle 编；改动 Rust 源码后需要重建并用 CI 的指纹/符号门禁复核。仓库不需要 `mavenLocal()`，也不依赖主仓先发布。

## 致谢

- [Termux](https://github.com/termux/termux-packages) —— `terminal-view` / `terminal-emulator` 的行为契约与视图层源码来源（Apache-2.0）
- [Debian](https://www.debian.org/) —— 终端环境底座
- [astral-sh/uv](https://github.com/astral-sh/uv) —— Hermes 等 Agent 安装依赖用的 Python 包管理器
- [JetBrains Maple Mono](https://github.com/subframe7536/maple-font) —— 终端字体（OFL-1.1）
- proot 引擎现为本仓 clean-room Rust 实现（`rust/proot`），不含上游 proot 源码或二进制

---

**English (short)**: Zhengdao Terminal is a standalone Android app: a Linux terminal and Agent environment with a real PTY, Debian rootfs, and a self-developed Rust proot engine — no root, no Termux, no Shizuku. The terminal core (emulation, PTY, proot, rootfs extraction/installation, hashing/signing, and more) is written in Rust behind a unified JNI layer (`libzd_jni.so`) plus a standalone `libzd_proot.so`; Kotlin keeps the shell/UI and the remaining logic still being migrated. Requires Android 16+ on arm64. The terminal is **not a security sandbox** — run only commands you trust. Full details, licenses, and build commands are above.
