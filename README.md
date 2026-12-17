# 证道终端（Zhengdao Terminal）

从 [证道](https://github.com/pisces19860207/zhengdao) 拆出的**独立终端 App**：真 PTY、Debian 13.7 rootfs、PRoot 免 root。证道本体只保留认知型 harness（抱朴）与浏览器（玄览）；要 shell 的时候，用这个。

> **当前状态**：迁移已完成（2026-10-28）——终端内核（PTY / rootfs / proot）、终端页，以及共享的 `:core` / `:native-core` 源码都已随本仓；不再引用主仓的 AAR、URL 或 CI。首个可安装版本见 [Releases](https://github.com/pisces19860207/zhengdao-term/releases)。

## 它是什么

一个装在手机上的 Linux 终端，不是远程 SSH，也不是网页终端：

- **真 PTY**：终端内核为自研 Rust（PTY / 仿真 / proot 引擎），视图层 Kotlin 派生自 Termux `TerminalView`（Apache-2.0）；vim / htop / tmux 这类全屏程序正常跑。
- **真 Debian**：首次在 App 内下载 Debian 13.7（trixie）rootfs（约 200 MB，需联网），之后 `apt` 可用。
- **免 root**：自研 Rust proot 引擎（`rust/proot`）把 rootfs 映射进来，不需要 root、不需要 Termux、不需要 Shizuku，也不用连电脑。
- **单会话 tmux**：固定一个 tmux 会话；App 被杀重开后会话能接回来（不丢现场）。
- **Agent 安装卡**：Hermes / Claude Code / Codex / AGY CLI 都**不是预装**，点了安装才有；不装就不占地方。

## 与证道的关系

| | 证道（主仓） | 证道终端（本仓） |
|---|---|---|
| 定位 | 认知型 harness：抱朴 ＋ 玄览 | 终端：PTY ＋ rootfs ＋ proot |
| 跑命令 | 不跑 shell、不起子进程 | 就是用来跑命令的 |
| 安装包 | 一个 APK，Agent 不依赖终端 | 独立 APK，可与证道并存 |

两边可以装在同一台手机上，互不依赖；证道不会替终端做决定，终端也不接管抱朴。

## 图标

![证道终端图标](assets/icon/terminal-icon-512.png)

暗底 `>_`，与主仓白底「证」+ 绿光标区分开；SVG 源文件与 Android 自适应图标资源在 [`assets/icon/`](assets/icon/)。

## 要求

- **Android 16（API 36）或更高版本**
- **arm64-v8a** 设备（只提供 arm64 单架构包）
- 首次装环境需联网（约 200 MB）；之后终端可离线用

## 使用

1. 从 [Releases](https://github.com/pisces19860207/zhengdao-term/releases) 下载 APK 安装。
2. 首次打开，授权存储等权限；在 App 内下载 Debian 环境。
3. 下载完成后进入终端；`apt update`、`apt install` 按需装包。
4. 需要第三方 Agent 时，在安装卡里点安装，装好才有。

环境包支持**断点续传**；网络抖动不用从头下。
（**差分/增量更新目前没有接线**：`RootfsDelta` 整条链在生产路径上零调用点，见下方说明。）

> **环境包从哪来**（2026-10-28 起，第二百六十批改订二的裁定）：**主仓 Releases 里的 rootfs 资产自 2026-10-28 起
> 冻结，不再更新；新环境包见 [zhengdao-term Releases](https://github.com/pisces19860207/zhengdao-term/releases)。**
> 主仓那批旧资产**不删**——老版本 App 装机还要按老 URL 来取；当天 11:41 复取实测：主仓 `latest` 的 rootfs **8 件一件没少**、
> 时间戳仍是 2026-10-23T06:42，确实没删。
> **搬迁当天做了一半**（11:41–11:44 复取 `api.github.com`）：本仓已多出一条 Release `rootfs-13.7-2026.10.28`
> （2026-10-28T03:28:50Z 发布，7 件；`debian-13.7-base-arm64.tar.zst` 200,223,802 B，与主仓**同一个 sha256** `8d2f32e5…3683`，
> 是同一份字节搬过来的，不是重建的），但还差两步才接得上：
> ① 本仓这版**没有** `rootfs-index.json.sig`，而代码是「索引没签名就整份拒用」（`RootfsIndex.kt:148` 拼 `.sig`、`:195-197` 缺签即弃）；
> ② 本仓那份 `rootfs-index.json`（469 B，与主仓逐字节相同）里的 `url` 与 `manifestUrl` **仍指向主仓**；
> （2026-12-08 复核：`terminal-core/src/main/kotlin/com/example/zhengdao/rootfs/RootfsIndex.kt:133` 的代码常量
> **已经**改指本仓 `zhengdao-term/releases/download/rootfs-13.7-2026.10.28/rootfs-index.json`，这一条已不再是缺口。）
> ⇒ 所以「差分更新」到今天**仍未发生**；逐条缺口与验签读数在 [`PROVENANCE.md`](PROVENANCE.md) §8.4，别读成「已经解决」。

## 权限（为什么需要，照实说）

安装包在 `AndroidManifest.xml` 里**声明**了下面这些权限。本仓**没有应用内的权限对话框**：全仓唯一的授权动作是
入口页那个「授权」按钮，它跳的是**系统设置**页（`app/src/main/kotlin/com/example/zhengdao/term/MainActivity.kt:75-83`），
代码里没有 `requestPermissions(...)` / `registerForActivityResult` 申请点（第二百六十批实测 grep，命中 0）。
所以下表里属于运行时权限的那几条（如 `POST_NOTIFICATIONS`）只能你在系统设置里给；不给就少一块功能（发不出保活通知），
但 App 不会自己弹窗要你给。

| 权限 | 为什么需要 |
|---|---|
| `INTERNET` / `ACCESS_NETWORK_STATE` | 首次下载 Debian rootfs（约 200 MB）、`apt` 联网、你跑的联网命令；以及判断"现在能不能下" |
| `MANAGE_EXTERNAL_STORAGE`（所有文件访问） | **与 Termux 同款**：proot 里的进程就是 App 的 UID，要读写你选定的共享目录（`Download/证道`）就必须有它。⚠️ 这条**不能由 App 自己申请**，必须你在「系统设置 → 应用 → 证道终端 → 所有文件访问」里**单独授权**；不授权时终端只能在自己的私有目录里工作 |
| `READ_EXTERNAL_STORAGE` / `WRITE_EXTERNAL_STORAGE` | 共享存储的历史通道。Android 16 下这两条已不再授予共享存储访问，保留声明只为与主仓清单形态一致；真正通道是上一条 |
| `FOREGROUND_SERVICE` + `FOREGROUND_SERVICE_SPECIAL_USE` | 长会话保活：离开终端页后会话要继续跑。终端会话不属于任何既有前台服务类型，故用 `specialUse` |
| `POST_NOTIFICATIONS` | 保活通知（Android 13+ 运行时权限；不给就发不出，保活等于没提示） |
| `WAKE_LOCK` | 前台服务里持 `PARTIAL_WAKE_LOCK`，屏幕灭了会话不被 CPU 休眠掐断 |
| `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` | 一键跳「电池优化白名单」，只在**你确认后**跳转，不静默申请 |

**终端不是沙箱**（见下节），给了全盘权限之后更是如此：只运行你信任的命令。

## 安全（照实说）

⚠️ **终端不是安全沙箱**：里面的进程与 App 是同一个 Android UID、同一个内核与网络栈，能读写 App 能读写的文件。只运行你信任的命令；不要拿它跑来源不明的脚本。

## 许可与第三方

- 本仓第一方代码为项目原创；自 2026-10-11 起「保留所有权利」，只允许浏览/克隆源码与安装官方包，不允许自行构建、修改、反向工程或再分发（法律强制允许的除外）；商业使用需事先取得书面许可。
- 随包第三方组件各按其许可证分发：
  - Termux `terminal-emulator` / `terminal-view`（Apache-2.0，Kotlin 改写与 Rust `zd_term` 衍生）
  - AndroidX / Compose / Kotlin / OkHttp 与 Rust 依赖 crate（Apache-2.0 / MIT；含传递依赖带入的 `libandroidx.graphics.path.so`）
  - Debian rootfs 及其中的软件包（各自许可证；App 当前钉 13.7，`rootfs/build-rootfs.sh` 已跟进 13.8，待新 Release 签发后切换）
  - JetBrains Maple Mono 字体（OFL-1.1）
- 原 Termux proot 四件套（GPL/LGPL/BSD）与 `zstd-jni` 已删除，proot 引擎、PTY、终端仿真、rootfs 解包/落盘均为本仓自研 Rust（zstd 解码用纯 Rust `ruzstd`，无第三方预编译二进制）。
- 许可证正文在仓内 `licenses/`（Apache-2.0 / OFL.txt / `NOTICES.txt`）；
  **完整清单看本仓**的 [`THIRD-PARTY-LICENSES.md`](THIRD-PARTY-LICENSES.md) 与 [`PROVENANCE.md`](PROVENANCE.md)。
  ⚠️ `THIRD-PARTY-LICENSES.md` 已装配进 APK（`app/src/main/assets/licenses/`），但许可证正文与 App 内「开源许可」阅读页尚未装配 —— 以 `PROVENANCE.md` §8「已知缺口」为准。
- 本仓自己的同名文件：`LICENSE`（第一方条款）、`PROVENANCE.md`（来源与出处）、`THIRD-PARTY-LICENSES.md`（第三方清单与义务）；
  主仓（证道）的那三份**只覆盖主仓**（抱朴 ＋ 玄览），不覆盖本仓。

## 构建

官方包的构建口径（写在这里是为了可复现与可审计；**许可仍以 `LICENSE` 为准**——它不授权自行构建后再分发）：

- JDK 21、Gradle 9.6（wrapper 自带，无需另装）、AGP 9.4.0、Kotlin 2.2.10
- `compileSdk` = 37（只有它抬到 37）、`minSdk` / `targetSdk` = 36；ABI 只打 `arm64-v8a`
- `applicationId` = `com.example.zhengdao.term`（与证道主仓 `com.example.zhengdao` 不同，可并存安装）

```bash
./gradlew :app:assembleDebug      # 产物：app/build/outputs/apk/debug/app-debug.apk
```

本仓是**四个模块**：`:app`（壳与终端页）＋ `:terminal-core`（PTY / rootfs / proot，2026-10-27 第四刀整模块迁入）
＋ `:core` ＋ `:native-core`（共享层，2026-10-28 整模块搬进本仓，**不是**随仓 `libs/*.aar`——仓里也没有 `libs/` 目录）。
所以克隆本仓直接能编 —— 不需要 `mavenLocal()`，也不要求主仓先发布一次。

## 致谢

终端层建立在这些开源项目之上；没有它们就没有「手机上免 root 跑 Linux」这件事：

- [Termux](https://github.com/termux/termux-packages) —— terminal-emulator / terminal-view 终端引擎（Apache-2.0；本仓已 Kotlin 改写并 Rust 移植仿真核心）
- proot 引擎现为自研 Clean-room Rust 实现（`rust/proot`，不包含上游 proot 源码或二进制）
- [astral-sh/uv](https://github.com/astral-sh/uv) —— Hermes 等 Agent 环境安装用的 Python 包管理器
- [Debian](https://www.debian.org/) —— 13 作为终端环境底座
- [JetBrains Maple Mono](https://github.com/subframe7536/maple-font) —— 终端字体（OFL-1.1）

---

**English (short)**: Zhengdao Terminal is a standalone Android terminal app split out of [Zhengdao](https://github.com/pisces19860207/zhengdao): a real PTY, a Debian 13.7 rootfs and PRoot, no root, no Termux, no Shizuku. Zhengdao itself keeps only the agent harness (Baopu) and the browser (Xuanlan). Requires Android 16+ on arm64. The terminal is **not a security sandbox** — run only commands you trust. Migration is complete (fourth cut, 2026-10-27): the terminal core and the terminal screen both live in this repo, as four modules (`:app` + `:terminal-core` + `:core` + `:native-core`). Installable builds will appear under Releases.
