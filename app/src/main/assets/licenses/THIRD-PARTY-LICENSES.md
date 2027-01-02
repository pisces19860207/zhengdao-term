# 第三方组件清单（THIRD-PARTY-LICENSES）

本仓的第三方组件、它们的许可证、以及我们**怎么用**它们（链接方式决定义务范围）。
README 的「许可与第三方」一节指向这里；来源与改动登记见 [`PROVENANCE.md`](PROVENANCE.md)，
正文见 [`licenses/`](licenses/)，第一方许可见 [`LICENSE`](LICENSE)（随 APK 为 `assets/licenses/LICENSE.txt`），外部贡献规则见 [`CLA.md`](CLA.md)。

> **当前状态（2027-01-02）**：终端内核已在仓内 —— 下表 §2 是**构建期依赖**，
> §3 是**在仓的第三方源码**，§4 是**在仓的第三方二进制**，§5 是**资源**，§6 是**不在仓但随分发物**。
> 全部条目都是现在的事实，没有「将来会有」。终端仿真、虚径 guest 引擎（`zd_sv` + `libzd_sv_launch.so`）、
> 虚席会话宿主（`zd_vseat`）与启动规划、Compose 视图层与 `zd/terminal/` 模型/会话代码均为第一方原创，仓内已无 Termux 衍生源码或二进制。

## 1. 一句话结论

- **Apache-2.0 / MIT / ISC**（AndroidX/Compose/Kotlin、rustls、rustls-platform-verifier、ring 等）：
  义务是保留版权与许可声明、附带 NOTICE（若有）⇒ 由 `licenses/Apache-2.0.txt` ＋
  `licenses/NOTICES.txt` 覆盖。
- **Unicode License V3（Unicode Data Files）**：`rust/vt` 的显示宽度区间表由 UCD 15.1.0 生成；
  随包附带版权与许可声明 `licenses/UNICODE-LICENSE.txt`。
- **P3/P4（2026-12-17）起不再分发任何 GPL/LGPL 或预编译第三方原生二进制**：原 Termux proot 四件套
  （GPL-2.0/LGPL-3.0/BSD-3）改为自研 `libzd_proot.so`（自研 proot 引擎与内核 PTY 已于 2027-01-02 冻结并切离，v0.2.9 起不再打包）；zstd-jni（BSD-2/BSD-3）已删除，zstd 改由自研 Rust 核心
  （`rust/core`，纯 Rust `ruzstd` 解码，不再静态链接 C libzstd）。
  **2026-12-18**：`zd/terminal/` 下最后一批 Kotlin 模型/辅助类也已完成第一方重写，仓内不再有 Termux 衍生源码。
  **2027-01-02（v0.2.8 起默认，v0.2.9 起唯一）**：生产引擎为第一方 Rust 虚径 `libzd_sv_launch.so`（静态内嵌 `zd_sv` 引擎）+ 虚席 `zd_vseat` host，仍无任何第三方原生组件；APK 已不含 `libzd_proot.so`。
  APK 中唯一随依赖带入的原生 `.so` 是 AndroidX `graphics-path`（Apache-2.0），另 `rust/core` 的
  `sha2` crate 可启用其仓库内 `sha2-asm` 汇编优化（同样属 Rust crate 依赖，非外部预编译二进制）。

## 2. 构建期依赖（Maven，源码不进仓）

| 组件 | 许可 | 用法 | 义务 | 正文 |
|---|---|---|---|---|
| AndroidX `core-ktx` / `activity-compose` / `graphics-path` | Apache-2.0 | 编译进 APK；`graphics-path` 通过 Compose `ui-graphics` 传递依赖带入 `libandroidx.graphics.path.so`（约 10 KB） | 保留声明 | `Apache-2.0.txt` |
| Compose（`ui` / `ui-graphics` / `material3` / BOM） | Apache-2.0 | 编译进 APK | 保留声明 | 同上 |
| Kotlin 标准库 / Compose 编译器插件 | Apache-2.0 | 编译进 APK | 保留声明 | 同上 |
| `rustls`（TLS 1.2/1.3 协议栈，crate 直接依赖） | Apache-2.0 OR ISC OR MIT | 静态编入 `libzd_jni.so`（P5 第 24 项自研 HTTP 客户端，替代 OkHttp 的 TLS） | 保留版权与许可声明 | `Apache-2.0.txt`；crate 内 LICENSE-APACHE/ISC/MIT |
| `rustls-platform-verifier`（Android 系统证书库校验，crate 直接依赖） | MIT OR Apache-2.0 | 静态编入 `libzd_jni.so`；经 `init_with_env` 复用 Android 系统 TrustManager。Android 侧桥接类 `org.rustls.platformverifier.{CertificateVerifier,VerificationResult}` 因上游 AAR 0.1.1 在 Android 17 重复 PKIX 校链误报 Revoked，改为本仓第一方薄实现（只调系统 `X509TrustManagerExtensions`，不随包引入上游 AAR） | 保留版权与许可声明 | `Apache-2.0.txt`；crate 内 LICENSE-MIT/APACHE |
| `ring`（rustls 的密码学原语，传递依赖） | ISC 风格（另含 OpenSSL/BSD 风格声明） | 静态编入 `libzd_jni.so`（仅由 rustls 使用） | 保留版权与许可声明 | crate 内 `LICENSE`；`Apache-2.0.txt` 覆盖其中 Apache 部分 |
| Rust crates（`ruzstd` / `tar` / `flate2` / `sha2`(+`sha2-asm`) / `jni` / `libc` / `wgpu` 等，版本锁定见各 `rust/*/Cargo.lock`） | MIT / Apache-2.0 | 静态编入自研 `libzd_jni.so` / `libzd_sv_launch.so` | 保留版权与许可声明；不链接旧 `zstd` C 库 | 仓内 `LICENSE` / `THIRD-PARTY-LICENSES.md` 登记；分发文本见 `Apache-2.0.txt` |

> ~~Apache Commons Compress / Lang3~~ 已于 2026-12 从 `terminal-core` 依赖移除（rootfs 解包与安装落盘改由 Rust 核心完成），不再编译进 APK。

版本以 `gradle/libs.versions.toml` 为准（**单一真源**，本文件不重复版本号，免得两处漂移）。

## 3. 在仓的第三方源码

| 组件 | 许可 | 用法 | 义务 | 正文 |
|---|---|---|---|---|
| ~~Termux `terminal-emulator` Kotlin 改写残留~~（2026-12-18 移除） | Apache-2.0 | 原 `zd/terminal/` 下 `KeyHandler` / `WcWidth` / `ByteQueue` / `TerminalSession` / `TerminalColors` / `TerminalColorScheme` / `TextStyle` 已全部删除或重写为第一方实现（`WcWidth` 区间表同步自第一方 `rust/vt` 的 UCD 15.1.0 数据）；旧视图层/选区层此前已删除 | 不再包含该源码，无分发义务 | — |
| ~~Termux 伪终端 JNI native 半边~~（2026-12-17 移除） | Apache-2.0 | 原 `termux.c` → `libtermux.so` 已删除；其后自研 `rust/pty` 亦于 2027-01-02 冻结留档、不再编入 APK | 不再包含该源码，无分发义务 | — |
| ~~Termux `terminal-emulator` 的 Rust 移植~~（2026-12-17 移除） | Apache-2.0 | 原 `rust/term/**`（crate `zd_term`）已删除，终端仿真核心改为按公开规格独立实现的第一方 `rust/vt`（crate `zd_vt`） | 不再包含该源码，无分发义务 | — |
| Unicode Character Database 15.1.0 数据（显示宽度区间表，`rust/vt/src/wcwidth_tables.rs`） | Unicode License V3（Unicode Data Files） | 源码内生成常量表，编译进 `libzd_jni.so` | 保留版权与许可声明；随包附带 `UNICODE-LICENSE.txt` | `UNICODE-LICENSE.txt` |

> 当前仓内没有 Termux 源码或二进制，仅保留上述移除记录以便审计；本项目也未聚合 termux-app 主应用本体（GPL-3.0）。

## 4. 在仓的第三方二进制（`*/src/main/jniLibs/arm64-v8a/`）

**无**（第三方预编译二进制为零，目录内仅第一方自研产物）。P3 起原 Termux proot 四件套（`libproot.so` / `libproot-loader.so`、`libtalloc.so`、
`libandroid-shmem.so`，GPL-2.0-or-later / LGPL-3.0-or-later / BSD-3-Clause）已整体删除；P4 起
`libzstd-jni-1.5.6-4.so`（BSD-2-Clause + BSD-3-Clause）也已移除，zstd 解压统一走自研 Rust 核心
（`rust/core` 的纯 Rust `ruzstd`）。`terminal-core/src/main/jniLibs/arm64-v8a/` 现为自研 Rust 产物
（`libzd_sv_launch.so`——第一方 Rust 虚径引擎的静态内嵌启动器；`libzd_proot.so` 已于 v0.2.9 切离并删除）；`native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so` 为统一 JNI 桥（静态编入
`rust/core` / `rust/vt` / `rust/probe` / `rust/scene3d` / `rust/zd_vseat`
与第一方启动规划库 `tools/zd-sv/vpath-launch`），均属第一方，见 `PROVENANCE.md` §4；
`*/src/vseatqa/jniLibs/` 为 QA 变体第一方产物（`libzd_jni.so`、`libzd_sv.so` 档案/测试夹具、
`libzd_sv_launch.so`）。
APK 内另有 AndroidX 传递依赖带入的 `libandroidx.graphics.path.so`（Apache-2.0，见 §2），非本仓预编。

## 5. 在仓的第三方资源

| 组件 | 许可 | 用法 | 义务 | 正文 |
|---|---|---|---|---|
| JetBrains Maple Mono NF（子集，Regular） | SIL OFL 1.1 | 终端默认字体（`app/src/main/assets/fonts/`） | 保留字体名与版权声明；改名分发需注意 OFL 的保留字体名条款 | 同目录 `OFL.txt` |

## 6. 不在仓、但属于分发物

| 组件 | 许可 | 形态 | 义务 |
|---|---|---|---|
| Debian 13.8 rootfs（当前运行时包；13.7 仅作增量补丁基线） | 各 Debian 包各自许可 | **运行时下载**（或用户自备缓存包），不进 git | 不修改其内容、不重打包；随包附带其 `/usr/share/doc/*/copyright`；本仓只做下载/校验/解压 |

## 7. 义务怎么落地（含**尚未落地**的部分）

已落地：

1. 第三方正文入库 `licenses/`（`Apache-2.0.txt`、`UNICODE-LICENSE.txt`、`NOTICES.txt`，另加字体 `OFL.txt`），逐份记字节数 / 行数 / SHA256，见 `licenses/README.md`；原 OkHttp 内置 Public Suffix List 的 `MPL-2.0.txt` 已随 P5 第 24 项去 OkHttp 一并删除。
2. ~~GPL/LGPL 组件的源码获取方式~~（P3 已移除 GPL/LGPL 组件，不再适用）；P4 起不再随仓分发第三方预编译二进制（APK 内 AndroidX `graphics-path` 与本仓 Rust 依赖的 `sha2-asm` 汇编除外，见 §1/§2）。
3. 二进制入库时记 sha256（`PROVENANCE.md` §4 表），CI 做存在性 + 16KB 页对齐检查。
4. 正文已装配进 APK：`app/src/main/assets/licenses/` 随包携带第一方 `LICENSE.txt`（对应仓根 `LICENSE`）与第三方 `THIRD-PARTY-LICENSES.md`、`Apache-2.0.txt`、`UNICODE-LICENSE.txt`、`NOTICES.txt`，字体 `OFL.txt` 随 `assets/fonts/` 打包；单测与 CI 校验副本与仓根逐字节一致。
5. App 内已有「查看随包许可证」阅读页（设置页入口），依次展示第一方 `LICENSE`、第三方清单、Apache-2.0、Unicode、NOTICE 与字体 OFL 全文。

## 8. 不属于第三方的东西

- `assets/icon/**`、`app/src/main/res/**` 的图标与文案：本仓自建，属第一方。
- `terminal-core/src/main/kotlin/com/example/zhengdao/**`：从证道主仓搬来的**第一方**代码
  （同一作者），不涉及第三方义务。
- `:core` / `:native-core` 模块（含 `libzd_jni.so` 源码与构建脚本）：同一作者的第一方构件，见 `PROVENANCE.md` §2。
