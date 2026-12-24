# 来源与出处声明（PROVENANCE）

本仓（`zhengdao-term`）是「证道」拆出的独立终端 App。这份文件回答一个问题：
**仓库里的东西都是从哪儿来的、各是什么许可、我们改了什么。**
README 的「许可与第三方」一节指向这里；正文在 [`licenses/`](licenses/)，义务对照在
[`THIRD-PARTY-LICENSES.md`](THIRD-PARTY-LICENSES.md)，外部贡献规则见 [`CLA.md`](CLA.md)。
第一方 `LICENSE` 的随包副本为 `app/src/main/assets/licenses/LICENSE.txt`（由单测与 CI 校验与仓根逐字节一致）。

> **当前状态（2026-12-18）**：终端内核、终端页与共享 `:core` / `:native-core` 源码均已在本仓；
> 原生组件（PTY / 探测 / 仿真 / proot / rootfs 解包与安装）已全部 Rust 化并同步源码与预编 `.so`。
> JNI 出口已统一收口为单一 `rust/zdjni` → `libzd_jni.so`（`com.example.zhengdao.zdjni.ZdJni`），
> `rust/core` / `rust/vt` / `rust/pty` / `rust/probe` 均为纯 `rlib` 静态编入，不再各自产出 `.so`。
> 终端仿真核心已从旧 `rust/term`（`zd_term`）切换为按公开规格独立实现的 `rust/vt`（`zd_vt`），
> 旧 `rust/term` 已删除；旧 `TerminalActivity`、`zd/view/**`、`zd/textselection/**` 与旧布局也已删除，
> 唯一终端页为第一方 Compose 视图层。`zd/terminal/` 下 `WcWidth` / `ByteQueue` / `TerminalSession` /
> `TerminalColors` / `TerminalColorScheme` / `TextStyle` 已全部重写为第一方 Kotlin 实现，`KeyHandler` 已删除，
> **仓内不再有 Termux 衍生源码或二进制**。
> 本文件按**实物**登记，不再有「将来会迁入」的条目；Debian rootfs 运行时版本已是 **13.8**
> （签名索引 `rootfs-13.8-2026.12.19` 发布于本仓 Releases，无 tmux 重建版），
> 13.7 只作为增量补丁的 `from` 版本存在；构建脚本 `rootfs/build-rootfs.sh` 同为 13.8。

## 1. 第一方代码（本项目原创，保留所有权利）

| 路径 | 内容 | 规模 |
|---|---|---|
| `app/src/main/kotlin/com/example/zhengdao/term/**` | 壳页（三步清单：授权 → 装环境 → 打开终端）、主题 | 12 个文件 |
| `app/src/main/res/**`、`app/src/main/assets/fonts/**` | 图标、文案、主题、颜色、终端字体（字体本体是第三方，见 §5） | — |
| `terminal-core/src/main/kotlin/com/example/zhengdao/terminal/**` | proot 启动、会话管理、包管理/缓存清理、体检依赖类、输入法探针、Ed25519 验签 | 45 个文件（含 `rootfs/**`） |
| `terminal-core/src/main/kotlin/com/example/zhengdao/rootfs/**` | 环境包下载 / 校验 / 解压 / 安装（`RootfsInstaller` 一族） | 同上 |
| `terminal-core/src/main/res/raw/hermes_env_repair.sh` | 依赖修复脚本（本仓自写，随资源打包） | 1 个文件 |
| `terminal-core/src/main/kotlin/com/example/zhengdao/zd/**` | 终端模型与界面（Kotlin）：`zd/compose/**` 的 Compose 视图层、`zd/terminal/**` 的宽度表/样式编码/调色板/字节队列/会话生命周期与 `ZdPtyJni` / `ZdTermNative` 等均为第一方原创实现 | — |
| `rust/vt/**` | 自研 Rust 终端仿真核心（crate `zd_vt`，纯 `rlib` 编入 `libzd_jni.so`；按 ECMA-48、DEC VT100/VT220、xterm ctlseqs、terminfo(5) 与 UCD 独立实现，不含 Termux 终端源码拷贝；显示宽度区间表由 `tools/gen_wcwidth.py` 从 UCD 15.1.0 生成，见 §3） | 12 个 `.rs` 文件（另 `Cargo.toml` / `Cargo.lock` / `tools/gen_wcwidth.py`） |
| `rust/pty/**` | 自研 Rust PTY 核心（crate `zd_pty`，纯 `rlib` 编入 `libzd_jni.so`，替换原 Termux C 版 `termux.c` / `libtermux.so`；JNI 导出统一在 `rust/zdjni/src/pty_api.rs`） | 5 个 `.rs` 文件（另 `Cargo.toml` / `Cargo.lock`） |
| `rust/probe/**` | 自研 Rust 内核能力探测（P0，crate `zd_probe`，纯 `rlib` 编入 `libzd_jni.so`；探 `no_new_privs` / seccomp user-notify+ADDFD / ptrace seize+syscall info） | 4 个 `.rs` 文件（另 `Cargo.toml` / `Cargo.lock`） |
| `rust/proot/**` | 自研 Clean-room Rust proot 引擎（P3，crate `zd_proot` + 可执行 → 预编 `jniLibs/arm64-v8a/libzd_proot.so`；ptrace 系统调用翻译 + 用户态 ELF loader + 路径/rootfs/bind 映射 + `-0` 伪 root + `--link2symlink`；scratch 槽位与 `MAX_ARG_STRLEN` 按系统页大小动态计算） | 7 个 `.rs` 文件（另 `Cargo.toml` / `Cargo.lock`） |
| `rust/scene3d/**` | 自研 Rust 3D 渲染核心（crate `zhengdao_scene3d`，纯 `rlib` 编入 `libzd_jni.so`；第一方 `Vec3/Mat4` 数学、程序化人体基模/换装/体型调节、第一方 Loop 细分曲面与高模/LOD 分层、XPBD 垂坠布料、写实向程序化人体、第一方程序化环境/BRDF LUT/皮肤预积分 LUT、Cook-Torrance PBR + split-sum IBL + 阴影 + 预积分皮肤/屏幕空间可分离 SSS + 皮肤双叶高光/毛孔血色噪声法线、眼睛角膜 Fresnel 反光与虹膜/瞳孔层次、hair cards 发片、ACES 色调映射 + FXAA 近似抗锯齿、模型导入的路径边界与规模上限校验（相对 URI + canonicalize 目录校验 + accessor/bufferView 边界检查 + GLB 声明长度自洽校验 + 解析前 JSON 值预算/文件 64MB/buffer 数量与预估累计字节/图元·节点·顶点·索引上限，均在分配与追加之前核对）；仅底层 GPU 抽象借用 `wgpu`，不依赖 glam/gltf/serde；JNI 导出在 `rust/zdjni/src/scene_api.rs`） | 9 个 `.rs` 文件（另 `Cargo.toml` / `Cargo.lock`） |
| `terminal-core/build.gradle.kts`、`app/build.gradle.kts`、`gradle/**` | 工程配置 | — |
| `README.md`、`LICENSE`、`CLA.md`、`PROVENANCE.md`、`THIRD-PARTY-LICENSES.md`、`licenses/`、`app/src/main/assets/licenses/LICENSE.txt` | 文档、贡献者许可协议（CLA）与许可证正文（第一方 + 第三方） | — |

上述代码**从证道主仓搬来**（第二百四十一 / 二百四十八批），搬家时只改包引用、不改行为；
git 历史在证道主仓，本仓历史从骨架期（第二百四十七批）开始。作者同一人 ⇒ 不涉及第三方义务。

图标来源：`assets/icon/`（本仓自建，SVG 源 + 512 PNG + 自适应图标）。
**不是**从证道主仓拷的 —— 主仓是白底「证」+ 绿光标，本仓是暗底 `>_`，刻意不同色系。

## 2. 第一方模块（同仓库源码/预编产物）

| 路径 | 内容 | 规模 |
|---|---|---|
| `rust/core/**` | 自研 Rust 核心（crate `zhengdao_core`，纯 `rlib` 编入 `libzd_jni.so`；sha256 / ed25519 验签 / tar+gzip+zstd（纯 Rust `ruzstd`）解包 / rootfs 安装标记、目录换位与清理 / 环境自愈、缓存清理、链接策略与 /proc 采样 / 通用工作台（进程快照、监听端口、危险命令识别） / 资料库（知识库）索引、检索与摘要 / `.docx` 正文提取 / 终端视图层纯算法 / proot 启动规则、Git 加速、rootfs 缓存与存储审计纯逻辑） | 源码 + `Cargo.lock` |
| `rust/zdjni/**` | 统一 JNI 桥（crate `zd_jni` → 预编 `native-core/src/main/jniLibs/arm64-v8a/libzd_jni.so`；`Java_com_example_zhengdao_zdjni_ZdJni_*` 单一出口，参数转换、统一调度/错误 JSON、句柄表与回调线程管理） | 源码 + `Cargo.lock` |
| `:core` / `:native-core` 模块源码 | 第一方共享模块（`core/`、`native-core/`，含 `CoreNative` JNI 桥、`RunLog`/`PathGuard` 等） | 源码 |

> 早期随仓的 `libs/zhengdao-core-2.2.1.aar` / `libs/zhengdao-native-2.2.1.aar` 已在迁移完成时移除，
> 现由本仓 `:core` / `:native-core` 模块直接源码构建，不再依赖主仓 AAR 或 `mavenLocal()`。

## 3. 第三方源码与数据（在仓）

| 组件 | 版本 | 路径 | 许可 | 改动 |
|---|---|---|---|---|
| ~~Termux `terminal-emulator` Kotlin 改写残留~~（2026-12-18 移除） | v0.119.0-beta.3 | 原 `zd/terminal/` 下 `KeyHandler` / `WcWidth` / `ByteQueue` / `TerminalSession` / `TerminalColors` / `TerminalColorScheme` / `TextStyle`；2026-12-17 已先删除旧 `zd/view/**`、`zd/textselection/**` 与旧布局 | Apache-2.0 | 2026-12-18 已全部替换：`KeyHandler` 删除，其余六个文件重写为第一方 Kotlin 实现（`WcWidth` 区间表同步自第一方 `rust/vt` 的 UCD 15.1.0 生成数据）。不再包含该上游源码 |
| ~~Termux 伪终端 JNI 的 native 半边~~（已移除） | v0.119.0-beta.3 | 原 `terminal-core/src/main/cpp/termux/termux.c` → `libtermux.so`，**2026-12-17 删除** | Apache-2.0 | 由自研 Rust 实现 `rust/pty`（经 `libzd_jni.so` 统一导出）逐条对齐行为后替换；不再包含该 Apache-2.0 源码 |
| ~~Termux `terminal-emulator` 的 Rust 移植~~（已移除） | v0.119.0-beta.3 | 原 `rust/term/**`（crate `zd_term`），**2026-12-17 删除** | Apache-2.0 | 已由按公开规格独立实现的第一方 `rust/vt`（`zd_vt`）替换；不再包含该衍生源码 |
| Unicode Character Database 15.1.0 数据（显示宽度区间表） | 15.1.0 | `rust/vt/src/wcwidth_tables.rs`（由 `rust/vt/tools/gen_wcwidth.py` 生成） | **Unicode License V3（Unicode Data Files）** | 仅提取 East Asian Width / 零宽字符区间为 Rust 常量表；随包附带 `licenses/UNICODE-LICENSE.txt` 与版权声明 |

> 历史记录：早期版本曾包含与 termux-app（`terminal-emulator` / `terminal-view`，Apache-2.0）相关的 Kotlin 改写；截至 2026-12-18 这些源码已全部删除或重写，仓内不再包含任何 Termux 衍生代码。本项目从未聚合 termux-app 主应用本体（GPL-3.0）。

## 4. 第一方预编原生库（`jniLibs/arm64-v8a/`，无第三方预编译二进制）

预编入库，**CI 不编译 `.so`**（CI 跑 `cargo test --locked` 单测）；全部由对应 `rust/*` crate 使用 NDK r27 交叉编译，
链接参数固定 `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`，`PT_LOAD.p_align >= 0x4000`。
一键重建脚本见 [`rust/build-android.sh`](rust/build-android.sh)（`--locked` 构建，输出即下方 sha256）。

| 文件 | 模块/来源 | 字节 | SHA256（小写） |
|---|---|---|---|
| `terminal-core/.../libzd_proot.so` | `rust/proot` | 702216 | `e71da66ec4d18eff977e6e826fa36cc83e1be83c962adc9a6e6504951e8d8ed1` |
| `native-core/.../libzd_jni.so` | `rust/zdjni`（静态编入 `rust/core` + `rust/vt` + `rust/pty` + `rust/probe` + `rust/scene3d` + `rust/session`） | 13979456 | `1bed9df7f6195697eb044c4a0c8e4e02a164bd43516fde76d525ace731fa107e` |

> **P3/P4（2026-12-17）**：原 Termux proot 四件套（GPL-2.0/LGPL-3.0/BSD-3）与 `libzstd-jni` 已整体删除。
> `rust/core` 的 zstd 解码改为纯 Rust `ruzstd`（不再有 zstd crate / 静态 C libzstd）；
> APK 中另有一个由 AndroidX 传递依赖带入的 `libandroidx.graphics.path.so`（Apache-2.0，非本仓预编）。

## 5. 第三方资源

| 资源 | 路径 | 许可 | 正文 |
|---|---|---|---|
| JetBrains Maple Mono NF（Regular，6,773,564 B，sha256 `10c8ea51ab6bb2df9a615424df1054ad6b3c08ad60a47e8bb3368039b92b5089`） | `app/src/main/assets/fonts/JetBrainsMapleMono-NF-Regular.ttf` | SIL OFL 1.1 | 同目录 `OFL.txt`（4,572 B） |

## 6. 不在仓里、但属于分发物的东西

| 东西 | 形态 | 说明 |
|---|---|---|
| Debian 13.8 rootfs（当前运行时包；13.7 仅作增量补丁的 `from` 版本） | **运行时下载**（或用户自备本地缓存包），进 `Download/证道` 与私有目录，**不进 git**；发布链见 §8.4 | 各 Debian 包各自许可，随包附带其 `/usr/share/doc/*/copyright`；本仓不重打包、不修改其内容 |

## 7. 与证道主仓的关系

本仓**不包含**证道主仓的任何源码（`terminal-core` 里 `com.example.zhengdao.**` 是搬家的产物，
git 历史留在主仓；原 `zd/terminal` 下的上游改写已于 2026-12-18 全部替换为第一方实现）。两边关系：

- 同一个作者、同一个品牌、**可并存安装**（`applicationId` 不同：`com.example.zhengdao.term`）；
- 单向依赖：本仓 `:core` / `:native-core` 源码在本仓内（不再引用主仓 AAR / `libs/`，见 §2）；
  主仓**不**依赖本仓（主仓已删终端代码与模块）；
- **本仓的许可登记以本仓这三件为准**：`LICENSE` / `THIRD-PARTY-LICENSES.md` / `PROVENANCE.md`。
  主仓的同名文件只覆盖主仓（抱朴 ＋ 玄览），**不覆盖本仓**，别去那边找清单。

## 8. 已知缺口（如实登记，别当已完成）

1. ~~许可证正文还没装配进 APK、App 内没有许可证阅读页~~（已闭合：`app/src/main/assets/licenses/`
   随包携带清单 + Apache-2.0 + `NOTICES.txt`，字体 OFL 随 `assets/fonts/`；设置页已可读取并展示全文，
   单测与 CI 解包校验副本一致性）。
2. ~~proot / libtalloc 的源码获取方式~~（P3 已随四件套移除而消失：现用自研 `zd_proot`）。
3. `libzd_proot.so` 的 sha256 由 `ProotBinaries.PINNED` 钉住（启动时校验），CI 还做
   **16KB 页对齐**硬判（`.github/workflows/ci.yml` 的「入库 .so 门禁」步骤，
   `PT_LOAD.p_align >= 0x4000`），并由 `tools/check-security-gates.py` 校验
   `PROVENANCE.md §4` / `ProotBinaries.PINNED` / 入库文件三方一致。

4. **环境包的发布链现在是断的**（2026-10-28 实测，第二百六十批登记；**本节末尾「改订三」已于
   2026-12-18 闭合此条，下面原文保留作过程记录**）：主仓 `d698ea03`（08:31）把「本次要不要
   重建 RootFS」改成恒 `false`，`c331db18`（09:34）又删掉主仓 `build.yml` 里构建 → Ed25519 签名 →
   `gh release upload latest` 那 8 个步骤；构建脚本本仓接手了（`rootfs/build-rootfs.sh`），但**没有任何
   workflow 跑它**（`.github/workflows/ci.yml` 只有编译／单测／两道门禁），签发脚本 `tools/sign-rootfs-index.py`
   **两仓都查无此件**（两边 `git ls-files` 各 0 命中）。⇒ 主仓 `latest`（App 取资产的那条滚动 Release，
   与固定版本 `v2.2.1` **是两条不同的 Release、资产不是一套**，逐件读数见下面改订二那段）上的 rootfs 与
   `rootfs-index.json` 是**存量资产**：新装能装上，但环境包与索引从此不会有更新。
   **待补**：要么在本仓落一条 rootfs 发布流水线（构建 → 生成索引 → 签发 → 上传），要么明确决定不再更新环境包 ——
   在两者落地前，别把「App 能装环境」当成「更新链还在」。
   **裁定（2026-10-28，第二百六十批改订二，蓝总管）**：走**前者** —— 发布链**在本仓重建**，主仓侧**声明不再更新**。
   README「环境包从哪来」那句按此写（「主仓 Releases 里的 rootfs 资产自 2026-10-28 起冻结，不再更新；新环境包见
   zhengdao-term Releases」），并且明确**不删主仓旧资产**（老版本 App 装机还要按老 URL 取，删了会把老版本的
   环境安装一起打断）。搬迁本身是她的在飞动作：把主仓那批 rootfs 资产发进 `zhengdao-term` Releases，再把
   `RootfsIndex.kt:133` 的索引 URL 改指过来。
   ⇒ **但这条缺口还没闭合**，本节仍是「断／待补」。当天取了两遍，**两遍都在案**（她中午真搬了，不把上午那遍抹掉）：上午那遍 ＋ 11:41–11:44 复取那遍。
   - 本仓 Releases（上午那遍；**11:41 复取时已被下一条取代**）：`release count: 1`，只有 `v0.1.0` 的 1 件资产（APK 38,897,816 B），**rootfs 资产 0 件**；
   - 本仓 Releases（**11:41 复取，现在的数**）：`release count: 2` —— `v0.1.0`（1 件 APK）＋ 新增 `rootfs-13.7-2026.10.28`（id `426231473`、`created` 2026-10-27T14:12:39Z、**`published` 2026-10-28T03:28:50Z**、`target_commitish: main`，轻量 tag 指向 `92d690d`）**7 件**：`debian-13.7-base-arm64.tar.zst` 200,223,802 B＋`.sha256` 65 B、`debian-13.7-copyright.tar.zst` 326,575 B＋`.sha256`、`rootfs-index.json` 469 B、`rootfs-manifest.txt` 2,117,771 B＋`.sha256`。**没有 `rootfs-index.json.sig`**。她写在发布正文里的那句与上面的裁定一致：「与主仓不再联动：主仓 Releases 里的 rootfs 资产自 2026-10-28 起冻结」；
   - 逐件比对用的是 GitHub asset API 返回的 `digest`（**不是我哈希了 200 MB**）：base `8d2f32e5a505ef…73683`、index `2f7755f509871e…68fb`、manifest `eefa3bb3e49417…40c4` 三件**本仓与主仓完全相同** ⇒ 搬的是同一份字节；
   - **缺 `.sig` 这条我跑命令实测过**（11:43，`python` ＋ `cryptography`）：取主仓 `rootfs-index.json` 469 B 与 `rootfs-index.json.sig` 88 B（base64 解出 64 B），用 APK 内置公钥 `RootfsIndex.kt:145` `INDEX_SIGNING_PUBKEY_B64 = o504TEF3…gxxk=` 做 Ed25519 验签 ⇒ **VERIFY = OK**。⇒ 签这份索引的私钥在蓝总管手里、对应的就是这把在 APK 里的公钥；因为本仓那份 index 与主仓逐字节相同，**把那 88 B 原样传进本仓这条 Release，现有 App 就能验过**，不换钥匙、不发新 APK；
   - **但别读成「传个 `.sig` 就完事」**：本仓那份 `rootfs-index.json` 里的 `url` 和 `manifestUrl` 仍然写着主仓 `github.com/pisces19860207/zhengdao/releases/download/latest/…`（与主仓逐字节相同，必然如此）。走完上面那步，App 拿到的索引还是把那个 200 MB 的包指回主仓那条**已冻结**的滚动 Release。要真脱离主仓，顺序是三步且缺一不可：① 重写索引里的两个 URL 指向本仓 tag → ② **重新签发**（`.sig` 是对索引字节签的，改一个字就废；而 `tools/sign-rootfs-index.py` 两仓 `git ls-files` 各 0 命中，见上面第 4 条与 §8.3——这一步现在没有现成脚本，得用私钥手工签）→ ③ 把 `RootfsIndex.kt:133` 的字面量改指本仓（**属功能变更，本批按 B-T7 红线未动**）；
   - 主仓 `latest`（App 真正取资产的那条 URL）：33 件资产里 rootfs **8 件**——`debian-13.7-base-arm64.tar.zst`
     200,223,802 B 与其 `.sha256`（65 B）、`debian-13.7-copyright.tar.zst` 326,575 B 与其 `.sha256`、
     `rootfs-index.json` 469 B、`rootfs-index.json.sig` 88 B、`rootfs-manifest.txt` 2,117,771 B 与其 `.sha256`，
     `updated_at` **全是 2026-10-23T06:42**（此后再没动过）；同日动过的只有 APK
     （`zhengdao-2.2.1-release.apk` 重传于 2026-10-28T02:59:43Z，7,535,889 B）；
   - 主仓 `latest` 11:41 复取：仍 **33 件**、rootfs 那 8 件 `updated_at` 一个没变（⇒「不删旧资产」这条她做到了）；当天变的还是 APK——`zhengdao-2.2.1-release.apk` 又重传了一次，`updated_at` 现为 2026-10-28T03:37:39Z，大小仍 7,535,889 B（上午记的是 02:59:43Z，同一大小）；
   - 主仓 `v2.2.1`（固定版本那条）：8 件、`updated_at` 2026-10-23T13:53Z，其中 rootfs 只有 **7 件**——
     **没有 `rootfs-index.json.sig`**。⇒ 签名资产只在 `latest` 上有，这两条不是同一套文件，登记时别合并成一个数。
   在 ①②③ 走完之前，§8.4 这条不许读成「已解决」；上面 11:41 那遍已经把「本仓一件 rootfs 都没有」这句**作废**了——现在有 7 件，但 App 还取不到（缺 `.sig`、且索引内直链没改），所以结论没变：**能装 ≠ 更新链在**。B-T7 的「别真改 URL」红线仍在，本批没动那个字面量。

**改订三（2026-12-18，rootfs 发布链闭合）**：上面 ①②③ 三步**已全部落地**，本节结论从「断／待补」改为
**「已闭合：更新链在」**。上面 2026-10-28 的两遍读数**原样保留**，只做取代、不抹旧账。本轮实测：

- **本仓 Release `rootfs-13.8-2026.12.18`**（id `487363324`、`published` 2026-12-18T03:46:22Z、`prerelease=false`）
  **10 件资产**：`debian-13.8-base-arm64.tar.zst` 202,684,097 B（digest `aef1b664…98f3d14`）＋ `.sha256`、
  `debian-13.8-copyright.tar.zst` 325,956 B ＋ `.sha256`、`rootfs-manifest.txt` 2,116,996 B ＋ `.sha256`、
  `rootfs-index.json` 808 B、`rootfs-index.json.sig` 88 B、
  **增量补丁** `rootfs-patch-f29b58512d083c96-to-04c641b0f3ec4825.tar.zst` 59,568,025 B ＋ `.sha256`
  （digest 取自 GitHub asset API 的 `digest` 字段，未本机重算 200 MB）。
- **① 索引内直链已指本仓**：取回的 808 B 索引里 `schema: 2`、`distro: debian-13.8`、`version: 13.8`、
  `env: 04c641b0f3ec4825`，`url` / `manifestUrl` / `patch.url` 三条**全部**是
  `github.com/pisces19860207/zhengdao-term/releases/download/rootfs-13.8-2026.12.18/…`，
  不再有主仓 `…/zhengdao/releases/download/latest/…`；索引里的 base `sha256` 与上条 API digest 逐字符相同。
- **② 已重新签发**：`rootfs-index.json.sig`（88 B base64 → 64 B 签名）**本机跑命令实测**——
  用 APK 内置公钥 `RootfsIndex.kt:183` `INDEX_SIGNING_PUBKEY_B64 = o504TEF3…gxxk=`，
  与仓内纯标准库实现 `tools/sign-rootfs-index.py::verify()`（RFC 8032，无第三方依赖）验签 ⇒ **VERIFY = True**。
  上一轮登记的「`tools/sign-rootfs-index.py` 两仓查无此件」现已作废：**本仓有此件，16,749 B**。
- **③ App 侧索引 URL 已改指本仓**：`RootfsIndex.kt:171` =
  `https://github.com/pisces19860207/zhengdao-term/releases/download/rootfs-13.8-2026.12.18/rootfs-index.json`。
  原 B-T7 的「本批别动那个字面量」红线，按 2026-10-28 裁定（发布链在本仓重建）由本次收尾执行完毕。
- **流水线在跑**：`.github/workflows/rootfs.yml`（手动 `workflow_dispatch`）共 5 次运行 —— #5 **success**
  （head `b9ede0b`，2026-12-18T03:46:25Z，与上面 `published` 时间吻合 ⇒ 这条 Release 就是它产出的）；
  #2 / #3 / #4 曾失败，分别由 `8202f8a`（Ubuntu 26.04 构建依赖）、`5fc0329`（13.8 断言 SIGPIPE）、
  `a1679b1`（索引生成缺 `json` import）、`b9ede0b`（签名步骤输出目录属主）修掉。
  主 App 侧 CI 也已连绿：`ci.yml` #115 / #116 / #117 全 **success**（含 3D 加固两个提交）。
- **主仓侧仍按裁定冻结**：主仓 `latest` 与 `v2.2.1` 的旧 rootfs 资产**一件没删**（老版本 App 仍按老 URL 取包）。

⇒ 于是 §8.4 那句「能装 ≠ 更新链在」现在可以正面说了：**能装，且更新链在**。
2026-12-23 复核：原「仍未覆盖」的两件事——
- ~~真机端走增量补丁（`RootfsDelta`）到 13.8 的端到端~~ **✅ 已完成（2026-12-18 21:22 真机 HONOR PGT-AN10）**：终端标题栏显示 `证道 - Debian 13.8`，会话首屏出现 `[环境] 增量更新完成！`，见 `docs/FEATURE-LEDGER.md` §三 T4。
- **rootfs 流水线仍是手动触发**（`.github/workflows/rootfs.yml` 只有 `workflow_dispatch`，不是 push 自动跑）：这是有意保留的流程口径，不是缺陷；如需定期更新另加调度。

## 8.5 收尾后仍挂着的事（2026-12-18 登记，2026-12-23 核账）

> 2026-12-23 核账：第 1 条已完成划掉；第 2 条为有意流程口径；第 3 条继续按用户指示冻结。

1. ~~**rootfs 真机端到端未复测**~~ **✅ 已完成（2026-12-18 21:22 真机 HONOR PGT-AN10，T4）**：索引（808 B）、`.sig`（88 B）、base 与增量 patch 资产都在本仓 Release 上，App 侧公钥验签通过，且在设备上跑完「旧环境 → `RootfsDelta` 打补丁 → `etc/zhengdao-rootfs.info` 的 distro 变 `debian-13.8`」全流程；终端标题栏显示 `证道 - Debian 13.8`，会话首屏出现 `[环境] 增量更新完成！`（见 `docs/FEATURE-LEDGER.md` §三 T4）。
2. **rootfs 流水线是手动触发**：`.github/workflows/rootfs.yml` 靠 `workflow_dispatch`，不是 push 自动跑
   （有意如此——一次构建要拉 Debian 包并压 200 MB，不该每次 push 都来一遍）。要定期更新环境包，
   得有人手动点，或另加调度；当前最新签发包仍为 `rootfs-13.8-2026.12.19`，T19/T21 的 rootfs 包待下次重建（见台账 §6.5 A9）。
3. **3D 工作台按用户指示冻结**（2026-12-18：「3D 的事以后再说」）：v0.1.16 已交付写实管线与四轮审查加固，
   本仓此后**不再往 3D 堆新功能**。下次若要接续，缺口清单见
   [`docs/验收-3D工作台-2026-12-18.md`](docs/验收-3D工作台-2026-12-18.md) 第五节，主要是：
   定妆视图改正交相机、角色参数存档的读档回填入口、Mali / PowerVR 与低内存机型的 GPU 兼容矩阵、
   长时间渲染的发热降频与内存曲线、以及帧缓冲撕裂若真机复现时改「交付不可变帧快照」的显式帧所有权。
4. **v0.1.17 正式发版（2026-12-18）**：`versionCode` 18 / `versionName` `0.1.17`，tag 与 GitHub Release 由维护者发布；
   此前过程中产生的 `v0.1.14`–`v0.1.16` 只是未挂 GitHub Release 的临时 tag，已清理（对应提交仍在 main 历史中）。
   3D 线冻结后终端转入定型 / 维护模式。
5. **v0.1.18 维护修复（2026-12-18）**：修复 proot fork/SIGSTOP 子进程交接、seccomp-SIGSYS 模拟后的 syscall 状态复位与伪 root 下 `SO_PEERCRED` uid/gid，对应 hermes tracing stop、首次开终端 tmux ENOENT 与 `unsafe_control_peer`。
6. **v0.1.19 审查加固发版（2026-12-19）**：合并 T8–T11 四轮审查的 60 项安全 / 稳定性加固（proot/probe 23、core/pty/vt 16、core/zdjni/vt 14、ChatGPT 审查 7），`versionCode` 20 / `versionName` `0.1.19`；当前入库 `libzd_proot.so` 685,664 B / `585c5b63…4e1e`、`libzd_jni.so` 6,952,984 B / `66404447…5cca`，与 `ProotBinaries.PINNED` / PROVENANCE 一致。
7. **T13 Git 加速超时修复（2026-12-19，未发版）**：Git 包装器对 `fetch|pull` 加单源/总预算超时（直连 60s、单源 90s、总预算 240s，保证在 Hermes 300s 前换镜像或收尾），`ls-remote|archive|submodule` 为 30/60/120s，超时退出 124/137 记日志并切换镜像；对 `status|checkout|reset|merge` 等本地命令在 promisor / partial clone 下注入首选镜像，避免 lazy fetch 绕过镜像。`libzd_jni.so` 更新为 6,956,520 B / `2dafb7ff…e7aa`（`versionCode`/`versionName` 未改，未发版）。
8. **P0 去 tmux 地基（2026-12-19，未发版，未接 UI）**：新增第一方 `rust/session` 会话宿主 crate（多 pane 模型、输出队列、PTY 宿主）并在 `rust/zdjni` 增加 `sessionHost*` 导出；`rust/core` 新增 `tmpmanager`（guest `/tmp` 权限/清理/限额，op `tmp.ensure`/`tmp.clean`/`tmp.env`）。`libzd_jni.so` 更新为 7,073,216 B / `79f61c93…6495`（`versionCode`/`versionName` 未改，未发版）。`libzd_proot.so` 同步更新为 701,576 B / `e17d8a57…cc18`：启动时规范化 rootfs/bind 宿主路径（对齐 `/proc/<tid>/fd` readlink 的规范路径）修复 dirfd 反查误判 EXDEV；`fd_to_guest` 失败分支补 debug 诊断日志（区分 readlink 失败与映射越界）。
9. **P0 去 tmux 收尾（2026-12-19，未发版，未重编 `.so`）**：`ProotLauncher` 删除 `tmuxConfAppend`/会话名参数/二进制探测与横幅 `TMUX` 判断，`rust/core/src/prootrules.rs` 的 `guest_command_args` 收口为 `mem_prefix + exec /bin/bash -l`（保持旧 3 参 ABI 兼容当前 `.so`），`SessionManager`/`ComposeTerminalActivity`/`StorageAudit`/文案移除 tmux 分支；启动时幂等清理老设备 `/usr/bin/tmux` 与 `~/.tmux.conf` 托管行；`rootfs/build-rootfs.sh` 去掉 tmux 安装项/保护名单/断言并落 `/var/lib/zhengdao/base-packages`（P2 基线）；新增 `LegacyManagerGrepGateTest` 门禁。rootfs 需走 `RootFS Build` 重建与 Ed25519 签发后切换 `RootfsIndex.kt` tag，当前本地未执行。
10. **P4 ACP 原生会话（2026-12-19，未发版）**：新增 `rust/core/src/acpsession.rs`（ops `acp.registry/start/initialize/new_session/prompt/cancel_prompt/authenticate/permission/poll/cancel/stop/release/login_get/login_set`；proot 子进程独立 stdin/stdout/stderr 管道，非 PTY，不用 WebView/端口；ACP 入口注册表含 `codebuddy --acp`、kimi、qwen `--acp`、gemini `--acp`、dsh、`claude-code-acp`、`codex-acp`；JSON-RPC 2.0 解析为语义事件，含流式消息/思考、工具调用折叠更新、`session/request_permission` 确认、取消与登录状态落 `~/.zhengdao/acp-login-*.json` 0600）；Kotlin 薄桥 `AcpNative.kt` + Compose `AcpSessionActivity.kt`（入口选择、消息流、工具折叠、输入框/停止、权限弹窗、登录引导 API Key / 设备码二维码 / 首次 OAuth 跳系统浏览器，以及无 ACP Agent 的终端 TUI 兜底）；Agent 页新增「ACP 原生会话」入口。`libzd_jni.so` 更新为 7,403,976 B / `40551bc3…14f7`（`versionCode`/`versionName` 未改，未发版）。
11. **P4 ACP 追加能力（2026-12-19，未发版）**：`rust/core` 新增 `acpfs.rs`、`acpterm.rs`，扩展 `acpsession.rs`：`initialize` 声明并实现 `clientCapabilities={fs:{readTextFile:true,writeTextFile:true},terminal:true}`；fs 读写走完整 proot guest 视图（`/root`、rootfs、`/workspace`、`/opt/zhengdao`，授权后含 `/sdcard`、`/storage/emulated/0`；拒绝 `..`/软链与控制字符；写文件原子替换）；`terminal/*` 在同一 rootfs 内 argv 直传执行（不经 shell，校验 cwd/env/输出上限，进程组清理）；事件补全 `tool_call/tool_call_update` 全量 content（text/diff/terminal/image/audio/resource/resource_link）与 locations/rawInput/rawOutput、`plan`、`available_commands_update`、modes/configOptions 及切换、未知 sessionUpdate 静默忽略；`prompt` 支持图片/音频/嵌入文本/资源链接附件并处理媒体表；新增注册表 `antigravity`（`agy acp`）。Kotlin 重写 `AcpNative.kt` 与 `AcpSessionActivity.kt`：计划待办卡、工具完整内容/diff/终端实时输出/位置点击预览/raw 折叠、`/` 命令补全、模式与配置切换、附件选择与缩略图、图片/资源输出渲染、第一方 `AcpQr.kt` 二维码与 API Key/设备码/OAuth/终端登录引导（OAuth 返回自动确认）。`libzd_jni.so` 更新为 7,539,336 B / `c1296d78…f13e`（`versionCode`/`versionName` 未改，未发版）；修正 `session/prompt` 参数中 `sessionId` 双重引号导致首个 prompt 无法被 Agent 解析、以及字符串类型权限请求 id 带引号导致确认无法匹配的问题，并补回归测试。
12. **P5 第 23 项 Rust 依赖瘦身（2026-12-19，未发版）**：移除直接依赖 `hex`、`pollster`、`num-bigint`、`num-traits`：新增第一方 `rust/core/src/hexcodec.rs`（小写编码 + 严格解码）、`rust/scene3d/src/block_on.rs`（std `Wake` + park/unpark 极简同步执行器，替换 `pollster::block_on`）；`rust/core/src/ed25519.rs` 的大整数改为第一方定长 `[u64; 4]` 256 位算术（模 p=2^255-19 快速约减 + 子群阶 L 约减，保留 RFC 8032 向量与真实 `rootfs/agents.json`+签名回归锁；不再依赖通用大整数库）。`num-traits` 仅作为 `wgpu → naga` 的传递依赖留在锁文件，本项目代码无直接依赖。核心单测 140 项通过（含 Ed25519 8 项、hexcodec 1 项），scene3d 编译通过；`libzd_jni.so` 更新为 7,429,336 B / `e8e2c4c8…683a`（`versionCode`/`versionName` 未改，未发版）。
13. **P5 第 30 项 unsafe 边界审计（2026-12-20，未发版）**：新增 `docs/UNSAFE-AUDIT.md` 与 `tools/check-unsafe.py`（存量 145 处基线、新增仅限 11 个 FFI/syscall 薄封装模块且带 `SAFETY:`），`rust/vt` 加 `#![forbid(unsafe_code)]`；因 `rust/vt` 源码指纹变化重编 `libzd_jni.so`，更新为 7,429,336 B / `9d06b51c…b762`（4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
14. **P5 第 24–29/31 项收尾（2026-12-20，未发版）**：去 OkHttp——第一方阻塞 HTTP/1.1 + `rustls`/`rustls-platform-verifier`（系统证书库）编入 core，Kotlin `RootfsDownloader`/`GithubMirror`/`AgentManifest` 均为 Rust 薄壳，OkHttp/Okio 与 MPL-2.0 退出；清 Kotlin 双实现（Ed25519/Docx/EnvSelfHeal/GitAccel/CacheCleaner/HermesEnv/ProotLauncher 脚本等单一 Rust 产出）；第 26 项 `zdjni` 改第一方 `src/jni_compat.rs` 最小 JNI 绑定（不再直接依赖 `jni` crate，平台证书验证器初始化经 `rust/core/src/android_jni.rs` 桥接），新增 `tools/jni_bridge_manifest.py` + `tools/jni-bridge.tsv` 单一来源清单（84 项）；第 27 项整屏打包快照 `nativeFillScreen`（一次 JNI + 复用 ByteArray + dirty 位图）与进度回调 1Hz 节流；第 29 项 `clone3` 显式 `ENOSYS`、trace 仅 debug 构建；`docs/PROOT-SYSCALL-MATRIX.md`、`docs/HERMES-PATCHES.md`。`libzd_jni.so` 更新为 13,074,408 B / `db088cff…8506`（首轮 CI 暴露的 3 项 Rust 单测修复后重编），`libzd_proot.so` 更新为 700,200 B / `4990f29e…137b`（`versionCode`/`versionName` 未改，未发版）。

15. **P0 第 8/9 项 + P5 第 29/31① 项收尾（2026-12-20，未发版）**：`rust/proot` 抽出跨宿主编译的 `src/policy.rs`（clone3 fail-closed、link 回退 errno 集合、SIGSYS 模拟、debug 开关单测）；补齐 aarch64 CI 行为夹具 `tools/proot-fixtures/{syscall_matrix,seccomp_reset,thread_clone}.c` 与 `tools/proot-integration-test.sh` 的 58 条 syscall 标记、真实跨文件系统 EXDEV link2symlink 回退、SIGSYS 复位、pthread clone 压测、软链 rootfs/bind 递归 find/grep 压测；新增 `tools/check-proot-matrix.py` 门禁并重写 `docs/PROOT-SYSCALL-MATRIX.md`（58 条 syscall 对照）；`libzd_proot.so` 更新为 700,200 B / `a6f69581…7c8a`（`versionCode`/`versionName` 未改，未发版）。
16. **环境更新检查与分片慢速换源/断点续传修复（2026-12-20，未发版）**：`rust/core/src/http.rs` 的 `download_segmented` 接入按时间窗计算的慢速看护（阈值按分片数均摊，四片合计仍受 192KB/s + 15s 宽限约束），慢速/超时/取消不再静默退回同一慢源单连接，而是上报外层按候选源顺序切换镜像；分片失败与换源时保留分片与 `.part.total` 续传，镜像源改为单路串行续传避免并发限流，单源有落盘进度时重置连续失败计数（弱网大包可跨多次超时/换源累计下完），最终失败摘要按源记录尝试次数与错误（不写签名查询串）；新增 aarch64 单测 `segmented_slow_source_falls_back_to_mirror` 与 `segmented_progress_survives_source_switch_and_resumes`（14/14 HTTP 单测真机通过）；`libzd_jni.so` 更新为 13,037,480 B / `dde3d954…0f7d`（`versionCode`/`versionName` 未改，未发版）。Kotlin 侧新增 `EnvUpdatePolicy` 纯决策（索引失败/无签名/验签失败/损坏/非法 env 不触发安装；旧标记缺 env 时同 `archive-sha256` 可无重装补写，否则更新前确认并说明全量约 192MB），`checkEnvUpdate` 改为先生效当前终端、再弹确认，修复栈内 Activity 的 `onNewIntent` 未消费检查更新 extra 的遗漏；另修复镜像下载 100% 后进度轮询在读 `.part.total` 时的 TOCTOU（`RootfsDownloader.readMarkerTotal` 读取失败退化为未知总长，`RootfsDownloaderProgressRaceTest` 4 例），避免已完成的下载被误报为「文件找不到」；`app` / `terminal-core` 单测通过；真机 UI 验收结果见 `docs/FEATURE-LEDGER.md`。
17. **P5 追加 · zdhttp HTTP/1.1 客户端补齐与改名落地（2026-12-20，未发版）**：`rust/core/src/http.rs` 迁为 `rust/core/src/zdhttp/{mod.rs,dns.rs,multipart.rs,sse.rs,oauth.rs,hf.rs}` 并导出 `zdhttp`；补齐 POST/PUT/DELETE、表单/JSON、自定义与重复请求头、gzip/deflate 流式解压、大响应流式读/取消、SSE 增量解析与条件重连、multipart 流式上传、OAuth PKCE + loopback + token 交换/刷新、SOCKS5 代理、Happy Eyeballs、DoH/DoT 解析缓存回退、jitter 幂等重试/熔断/条件请求/结构化 trace、Hugging Face 三源（huggingface.co → hf-mirror.com → modelscope.cn）下载与 LFS oid 校验/429 Retry-After/token 隔离；未引入 reqwest/hyper/tokio，未实现可选 HTTP/2。`zdhttp::` 43 项单测真机 aarch64 全过；原 `libzd_jni.so`（该轮产物 13,208,536 B / `812d5666…b9ae`）已由第 18 条审查整改版本取代（`versionCode`/`versionName` 未改，未发版）。细节见 `docs/FEATURE-LEDGER.md` §6.4。

18. **ChatGPT 审查整改（2026-12-20，未发版）**：修复 zdhttp 非幂等重放 / 请求注入与协议头覆盖 / 响应 framing 歧义与总 deadline / 取消令牌；ACPFS 目录 fd 逐段解析 + 同 fd 有界读取 + fd 内原子写；AgentStore 禁删共享系统目录、目录仅空删、父目录 O_NOFOLLOW + 安装记录并发锁；ProviderStore 两阶段切换 + journal 回滚/崩溃恢复 + 列表 API Key 掩码；OAuth loopback 忽略伪回调并限次；ACP terminal wait Condvar 去重/上限与输出缓冲保留最新尾部；ProotExec setpgid/reader 线程失败回收与进程组故障注入；TLS Kotlin 桥错误归档/EKU 校验与 JVM 回归测试；新增 `docs/TEST-MIGRATION.md` 映射 10 个旧 Kotlin 测试。核心单测 220 项通过（3 项外网 live ignored）；`libzd_jni.so` 重编为 13,232,536 B / `65133eb7fc4c3d3dfd1601b76647f9adaaa56c469425aff38a6f1d103ab9f3d4`（4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。




19. **独立仓复核 P2-01..05 整改（2026-12-20，未发版）**：ProviderStore 把 `providers` active 档案纳入同一 journal 事务并把删 journal 作为提交点，恢复失败/日志损坏保留 journal；AgentStore 卸载区分不存在与删除失败，部分失败保留安装记录，整段卸载持互斥锁；OAuth loopback 改非阻塞 accept + 独立有界读取线程（分片拼装、8192B/64 头/2048B URL/3s 单连接/16 连接/8 次无效限额）；Happy Eyeballs 连接尝试 150ms 切片并在胜出后回收；`CertificateVerifier.kt` 补充 `now`/`ocspResponse` 平台委托与验收口径注释（~~系统 TrustManager 真机矩阵仍为欠账~~ **2026-12-23 核账：已于 2026-12-20 真机完成，见 `docs/FEATURE-LEDGER.md` §6.5 A7/§6.9**）。Linux 云主机 core 单测 230 passed / 0 failed / 3 ignored，7 个 Rust crate 循环通过；`libzd_jni.so` 重编为 13,296,408 B / `1e42573996eba54320ffde10e8839c8756519d86202635137040585853dd1ffa`（4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
20. **独立仓二次复核 P2-A/B/C 整改（2026-12-20，未发版）**：AgentStore 删除路径的 `guest_parent_fd()`/`open_dir_raw_maybe_missing()` 对父目录任意一级 `ENOENT`（含 home/rootfs 根缺失）返回目标不存在，软链/`ENOTDIR`/权限错误仍保留安装记录；ProviderStore 增加 per-home 事务锁覆盖 put/list/delete/switch 与 journal 恢复，补 5 线程 put/switch/delete 交错与 4 线程并发恢复测试；TLS 桥用 `now` 校验叶证书有效期，并在 `ocspResponse` 非空时对系统 TrustManager 已验证链用显式 TrustAnchor + `PKIXRevocationChecker` 消费装订 OCSP 响应（不访问 AndroidCAStore、不重建链；无装订不启动第二遍 PKIX），吊销→code 4、无效/过期/错配/畸形→code 3；新增自生成 OCSP good/revoked/wrong-cert/expired 夹具及 JVM 回归。Linux 云主机 core 单测 233 passed / 0 failed / 3 ignored，7 个 Rust crate 循环通过；`libzd_jni.so` 重编为 13,306,960 B / `97d34b36f05725b10ceccca413a022eb9b3264f7a7ab84b11a01f174573c2d06`（4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
21. **T13 阶段 3c/3d/4：rootfs 增量补丁、下载归档统一收口到 Rust（2026-12-21，未发版）**：新增 `rust/core/src/runtime_delta.rs`（`runtime.rootfs_apply_delta`）接管增量补丁全流程——进程级安装锁、基线预检（动盘前）、补丁元数据读取与索引契约核对、清 tmp/整树克隆、Rust 解包（跳过 `.zhengdao-patch-info` + 流式 SHA 对账 + 进度桥）、删除清单、写新标记、原子换树、失败清理 tmp；新增 `rust/core/src/runtime_archive.rs`（`runtime.rootfs_ensure_archive` / `runtime.rootfs_archive_progress`）接管 rootfs 安装包/补丁包的多源回退、侧车 SHA 拉取与 3 轮重取、续传/分片/慢速换源策略封装、取消令牌与 Rust 侧进度快照；Kotlin `RootfsDelta`/`RootfsDownloader` 仅保留载荷组装、异常映射、日志与旧树清理/UI 进度调度；删除已无调用方的 `RootfsInstaller.extractArchive`、`withInstallLock`、`swapIntoPlace`、`swapLocked`、`ensureFreeSpaceForDelta`、`envForActualSha` 等旧 Kotlin 路径（全量安装入口已是 `runtime.rootfs_install_local`），同步更新源码门禁；Linux 云主机 core 单测 271 passed / 0 failed / 3 ignored（另 integration 5 passed），7 个 crate 循环通过，`tools/check-purity-and-deps.py`、`check-unsafe.py`、`jni_bridge_manifest.py --check` 通过；Windows `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` 通过；`libzd_jni.so` 重编为 13,586,528 B / `d537ae22658cbf6e90da4fc85c03ef182957817dc4b8d136f02ef04b23c18edd`（4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
22. **T13 阶段 4 剩余纯策略收口（2026-12-21，未发版）**：`RootfsInstaller.envForMarker` 改为转发 Rust `runtime.rootfs_marker_env`（`runtime_policy::env_for_marker`：索引 env/sha 齐全且索引 sha == 实际校验 sha 才认索引 env，大小写/空白口径与旧实现一致）；`needsPreExtractVerify` 改为转发 Rust `runtime.pre_extract_verify`（`runtime_policy::needs_pre_extract_verify`，Rust 不可用时调用方 fail-closed 保留整包校验）；删除 Kotlin `envForReinstall` 纯策略与 `resolveEnv` 回调接线，改为 `RootfsInstaller.install/installInto(..., reuseReinstallEnv: Boolean)` 显式标志进入 `runtime.rootfs_install_local`，由 Rust `resolve_reinstall_env` 按实际 sha 核对旧标记后决定是否沿用 env，`TermSettingsActions.reinstall` 改传 `reuseReinstallEnv = true`；新增 Rust 单测覆盖 `env_for_marker`/`pre_extract_verify` 与 dispatch，补源码门禁防策略回流 Kotlin；Linux 云主机 core 单测 273 passed / 0 failed / 3 ignored（另 integration 5 passed），7 个 Rust crate 循环测试通过，`tools/check-purity-and-deps.py`、`check-unsafe.py`、`jni_bridge_manifest.py --check` 通过，Windows `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` 通过；`libzd_jni.so` 重编为 13,584,576 B / `1d0f88874b46ae8d18f8e2e2c1b4fcb6d3ef0aad3e71390dae5d6eb9b6d3dd9d`（内嵌源码 digest `75022fbabf0c635dcda2e51504ae2138464461db2da4ec1111f25a31b98d06d1` 与当前 106 个源码/dep 文件一致；4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
23. **T13 二次审计 P1/P2 整改与 A5 AppImage 直下模式（2026-12-21，未发版）**：P1 `runtime_launch.rs` 的 `validate_pinned()` 改为返回明确校验结果，`libzd_proot.so` 缺失继续走显式 Android shell 回退，而类型异常（目录/非普通文件/符号链接，`symlink_metadata` 判定，校验后再复查）、无法读取、SHA256 不匹配一律返回 fatal（`proot_type`/`proot_unreadable`/`proot_hash`）阻断启动、不生成正常 proot 启动计划且不写可信戳记；P2 在 `install.rs` 新增 `prepare_empty_dir()`（删除后 `symlink_metadata` 确认不存在再建空目录，失败不吞），`runtime_install.rs`/`runtime_delta.rs` 的 PREPARE 阶段改为失败即终止（`failureKind=prepare_tmp`），不会继续 extract/clone/marker/swap，失败回执清理错误也不再被静默丢弃；补故障注入/真实文件系统测试覆盖正确/错误 SHA、缺失、目录、符号链接、不可读、戳记失效、tmp 清理失败时旧 rootfs/marker 不变；A5 `agentstore.rs` 识别 ELF AppImage（`AI\x01`/`AI\x02`）并在校验 SHA256 后通过 `prootexec.rs` 新增的固定 `--appimage-extract` 计划在 guest proot 内以目标安装目录为 cwd 自解包，校验下载路径必须位于 `/root/.zhengdao/downloads/` 且非软链，Kotlin `AgentStore.extractDirect`/`AgentCardsScreen` 透传 `ProotBinaries.prootSo(context)`；Linux 云主机 core 单测 285 passed / 0 failed / 3 ignored（另 integration 5 passed），其余 6 个 Rust crate 测试通过，`tools/check-purity-and-deps.py`、`check-unsafe.py`、`jni_bridge_manifest.py --check` 与 `sign-agents-manifest.py --verify` 通过；Windows `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` 通过；`libzd_jni.so` 重编为 13,668,920 B / `97787e1537cdd576ee62bc3a101f7f35582ac5659b9c751a6239b756bd1832f8`（内嵌源码 digest `ce193c86964e1b8d546a0af9ee15562e34e1f0f381b30a5c99df7d19cb03cedc` 与当前 106 个源码/dep 文件一致；4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。Android 真机验收未做，留给用户（2026-12-23 核账：T13 阶段 0–4 已全部合入 main 并完成真机 E2E，见 `docs/FEATURE-LEDGER.md` T13/§6.10）。

24. **手机网络切换自愈（2026-12-21，未发版）**：`rust/core/src/zdhttp/netstate.rs` 新增默认网络快照/代际（Wi‑Fi/蜂窝/VPN/系统代理/DNS 语义变化才递增，忽略 metered/validated 抖动）；`zdhttp` 新增 `@system` 动态代理哨兵，每次连接尝试实时读取当前系统代理，切网时清理连接池/DNS 缓存/熔断器，小文件抓取与下载（单连接/分片）按网络代际立即换新连接并保留 `.part` 续传，离线短时等待恢复；Rust `env.ensure_dns` 改为按当前网络 DNS 生成 guest `/etc/resolv.conf`（最多 3 个、公共 DNS 兜底）；新增 Kotlin `NetworkMonitor`（`registerDefaultNetworkCallback`）启动时同步快照并在网络变化时推给 Rust、已安装 rootfs 时刷新 guest DNS，Agent 清单/rootfs 索引与下载全部改用 `@system` 动态代理。Linux 云主机 core 单测 289 passed / 0 failed / 3 ignored（另 integration 5 passed），Windows `:terminal-core:compileDebugKotlin :app:compileDebugKotlin` 通过；`libzd_jni.so` 重编为 13,692,952 B / `4a800e1f00deaf0f3576bc30940801750e3485d5e99e0ab64b8ed4d9da1ee3cd`（内嵌源码 digest `33d7d365222d2c8fcc9c798ea22550b77094623a6c25ccacdb70fa68b7daa799`；4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
25. **弱网/网络波动下载卡顿修复（2026-12-21，未发版）**：`zdhttp` 下载默认 connect/read/header 超时收紧为 10s（此前 connect 20s、read 25s、响应头 deadline 可阻塞 60s），小文件 `fetch_bytes` 单次读/头/连接停顿上限 10s（保留调用方总预算）；每次下载尝试增加 `NetWatch` + `NetInterrupts` 看门狗（约 40ms 轮询网络代际/取消/分片停止标志，变化即 `shutdown` 本轮已建立的 socket），网络切换或分片失败时立即唤醒阻塞在 `read` 上的单连接/分片线程，分片 `join` 不再额外干等一个读超时；读异常与 EOF 后复查取消/网络代际，避免看门狗打断被误判为完成或普通 IO；失败重试前清空空闲连接池避免复用半死连接；分片模式对无备源（单源/镜像）也启用慢速窗口保护，低于阈值时保留进度重建连接续传而非放弃源；新增 `network_change_interrupts_stalled_download_promptly` 与 `segment_failure_wakes_stalled_workers_promptly` 两个 Rust 单测。同时调优 `hermes update` 实际使用的 guest `uv`：`HERMES_UV_WRAPPER_SCRIPT` 与 `uv python install 3.14` 注入 `UV_CONCURRENT_DOWNLOADS=4`、`UV_HTTP_TIMEOUT=15`、`UV_HTTP_CONNECT_TIMEOUT=6`、`UV_HTTP_RETRIES=6`（可用同名环境变量覆盖），`ensure_hermes_uv_wrappers` 按内容刷新已存在的旧 shim 而不重复搬移 `uv.real`。Linux 云主机 core 单测 291 passed / 0 failed / 3 ignored（另 integration 5 passed）；`libzd_jni.so` 重编为 13,709,088 B / `c2a6137164f19ad3fd9eb8b697d8bd7f05435d3ccfc99789ed20c4f77b8daa97`（内嵌源码 digest `9b3a1b8616551fb75db956e1292d03fc8d43dbf37b0920f65a056fca6be06ba5`；4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
26. **软键盘弹出/收起导致终端重复提示符修复（2026-12-21，未发版）**：`rust/vt/src/buffer.rs` 的 `Buffer::resize` 在列数不变、仅行数变化时改走 `resize_height`：收缩时把屏幕顶部行移入回滚区并夹紧光标，增高时只在底部补空行，不再把回滚区重新并回屏幕；修复软键盘展开/收起动画逐帧触发多次行数变化时，旧 `root@localhost:~#` prompt 被反复从回滚区复制到屏幕、且夹杂空行的问题。列数变化仍走原有 reflow。新增 `height_only_resize_keeps_scrollback_boundary_and_does_not_duplicate_prompt` 与 `height_only_shrink_keeps_bottom_lines_and_grow_adds_blank_rows` 两个 Rust 单测；Linux 云主机 `rust/vt` 单测 88 passed / 0 failed，`rust/core` 291 passed / 0 failed / 3 ignored；`libzd_jni.so` 重编为 13,709,976 B / `78bd0fc1566e839e2845bda7d0a67383a444b1111fcac9e17ce5b9d1809fdcba`（内嵌源码 digest `c622d84842a6acbb18b9f8f17dbaa96129451dbd63dc05cc0828fffee04c5f70`；4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
27. **软键盘开关导致回滚历史重复提示符修复（2026-12-21，未发版）**：用户复验反馈“上滑就能看到重复 root@localhost”；进一步定位到 `resize_height` 收缩时无条件把屏幕顶部 `rows - new_rows` 行推入回滚区，而提示符在顶行、下方全为空行时，每开关一次键盘都会把同一个 prompt 推进回滚历史，反复累积成“提示符 + 空行”的回滚记录。`resize_height` 改为按内容/光标计算需要推出的行数：先取最后非空行与光标行的较大者，仅把超出新行数、为保持内容与光标可见而必须离开顶部的行推入回滚，其余从底部裁掉尾部空行；增高校验保持底部补空行、光标行不偏移。补 `height_only_shrink_drops_top_only_to_keep_cursor_visible` 并更新高度变化回归测试验证多轮开关后回滚区不再出现重复提示符。Linux 云主机 `rust/vt` 89 passed / 0 failed；`libzd_jni.so` 重编为 13,709,744 B / `1105b474b2786e408f82db22956b9e658a0ec05d014488ce378b310bfde94116`（内嵌源码 digest `1c8683d9b5c60ee38da3b18a13a630aa36592783ca2a0d41321a736c531fef20`；4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
28. **HTTP gzip 流式解压与完整性校验整改（2026-12-21，未发版）**：`rust/core/src/zdhttp/mod.rs` 的 `BodyDecoder` 按 RFC 1952 重写 gzip 边界处理：修正可选头字段位序（FTEXT/FHCRC/FEXTRA/FNAME/FCOMMENT），支持 gzip 头与尾部跨任意 `read` 分片到达，并按 IEEE CRC32 校验 FHCRC（头）与 CRC32/ISIZE（尾）；替换原先遇到未消费字节即报“压缩响应解压停滞”的逻辑，仅对真正的解压停滞报错，等待头/尾收齐时继续读取底层报文；解压流结束后通过 `finish_decoded()` 读完 chunked 终止块等 HTTP 分帧再回收连接，避免复用被污染的连接。新增 `crc32_matches_standard_vector_across_chunks`、`gzip_header_and_trailer_split_at_every_byte_decode_and_validate`、`gzip_http_split_packets_decode_and_bad_trailer_fails` 三个 Rust 单测，覆盖可选头逐字节拆分、尾部逐字节拆分、损坏 CRC32/ISIZE/FHCRC、截断 trailer；Linux 云主机 `rust/core` 294 passed / 0 failed / 3 ignored（另 integration 5 passed）；`libzd_jni.so` 重编为 13,711,472 B / `4702b7c52c0b2d11f77580e9384398d2ca840b7a9014f4083aac2227cd4b5ce1`（内嵌源码 digest `5a9a5c3e9bb6b4b6865d6d72b5eced09cfc1679323ebbf99e6180f80368af6a3`；4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
29. **T14 文档页签与 guest `zd` 文档桥（2026-12-21，未发版）**：新增第一方 `rust/core/src/textdoc.rs`（piece table、UTF-8 校验、行索引与 2000/3000 字逻辑分页、增量 patch/rev、跨页查找替换、同目录临时文件 + fsync + rename 原子保存、mtime/size 冲突检测、50MB 上限）、`docbridge.rs`（单文档注册表、`doc.*` ops、宿主机文件扫描，以及 `<filesDir>/home/.zhengdao/zd.sock` 的 UDS HTTP/JSON 文档桥：0700/0600、SO_PEERCRED 同 UID、白名单根目录、逐段解析软链、仅 `.txt/.md`、请求/响应上限与并发超时）和 `docpeer.rs`（`SO_PEERCRED` 薄封装，1 处带 `SAFETY:` 的 unsafe，已登记 `tools/check-unsafe.py` 与 `docs/UNSAFE-AUDIT.md`）；`rust/core/assets/zd_cli.sh` 提供 guest `/usr/local/bin/zd doc list/read/search/replace/open/save/status`，`runtime_launch.rs` 启动时写入。Kotlin 新增 `terminal-core` 的 `DocBridge`、app 的 `DocTab`（分页阅读/编辑、翻页、字号、查找替换、状态栏、最近打开、SAF 流式打开/新建/保存、冲突提示、轮询 Agent `open` 请求），`WorkbenchScreen` 将 Agent 页签替换为“文档”，`ZhengdaoApp` 启动时拉起文档桥。Linux 云主机 `rust/core` 全量测试 309 passed / 0 failed / 3 ignored（含 doc 19 项），并用真实 UDS 服务端对 `zd` CLI 做了端到端验证（含引号/反斜杠/换行转义替换）；Windows 端 Kotlin 编译通过，`tools/check-unsafe.py`、`check-purity-and-deps.py`、`check_jni_signatures.py`、`jni_bridge_manifest.py --check` 通过；`libzd_jni.so` 重编为 13,916,216 B / `cd65b5123932e1ea69a1bee31f6f43377542a323ae485d192aa4b37f14df19e7`（内嵌源码 digest `79ac9fd455320e245706b750a85a87e37bb283cefb09ae5fb5aa92da143e7ede`；4 个 PT_LOAD 均 0x4000 对齐；真机复验发现原子保存后轮询 `doc.check` 会将自身保存误报为外部修改（Android FUSE rename 后立刻 stat 目标路径命中旧属性缓存），改为以已 sync 的临时文件元数据作为保存基线，并修正 guest UDS 响应重复 `path` 字段；`versionCode`/`versionName` 未改，未发版）。
30. **T14 文档页签审查整改（2026-12-21，未发版）**：关闭文档时若 `localDirty || dirtyRust` 先弹保存/放弃/取消对话框，未保存新文档走 SAF 新建并在回调中自动关闭；SAF 暂存文件名改为 `SHA-256(URI)` 前 12 字节 hex 加清洗后显示名，避免同名文件互相覆盖，并在同 URI 重开前显式关闭旧会话；`textdoc.rs` 增加 50MB 编辑总长上限（修改前 `checked_add`）、`replace_many` 原位重建片段表与 piece table 死片段压缩、按 4096 字节块存储累计换行的压缩行索引（修复跨块多字节 UTF-8 行号/行首定位），新增上限/压缩/跨块 UTF-8 测试；SAF 保存前比对内容大小与 SHA-256 指纹（读取失败或缺少打开时指纹明确要求重新加载/覆盖），写回前备份原 SAF 内容并分类写入结果（成功/未改变/已从备份恢复/未知），失败保留脏标记且未知状态保留备份路径；`zdhttp` 的 gzip 解压支持跨分块的多 member 并拒绝尾部非 gzip 垃圾；`docbridge.rs` UDS 连接线程创建失败时回收 `active` 计数；新增 Kotlin `DocStagingIdentityTest`。Linux 云主机 `rust/core` 全量测试 313 passed / 0 failed / 3 ignored（另 integration 5 passed），Windows `:app:compileDebugKotlin`、`:terminal-core:testDebugUnitTest`、`:app:testDebugUnitTest` 通过，`check-unsafe.py`、`check-purity-and-deps.py`、`check_jni_signatures.py`、`jni_bridge_manifest.py --check` 通过；`libzd_jni.so` 重编为 13,942,600 B / `b28056aa7232e98849e7bcada0c683ec74e8871647656ea8ea568a739fab9f83`（内嵌源码 digest `9d2ad4bd44ff4f2a3b14e7c33ef797625f2e44a18bd6fd6dde6e8cc634595532`；4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。
31. **v0.2.0 大版发版（2026-12-21）**：`versionCode` 21 / `versionName` `0.2.0`；当时入库 `libzd_jni.so` 13,942,600 B / `b28056aa7232e98849e7bcada0c683ec74e8871647656ea8ea568a739fab9f83`、`libzd_proot.so` 700,200 B / `a6f69581aa896a13a8db495d2f2e3d7789e834f1d3b54ec2d536319c21047c8a`。本版收口自研会话宿主/原生分屏、管家面板、ACP 原生会话、自研 `zdhttp`、T13 Rust 运行时（rootfs/更新/环境/启动计划全进 Rust）、T14 文档页签与 guest `zd` 文档桥、统一 Compose 设计系统，以及弱网自愈、软键盘提示符和 Agent 清单刷新修复；`v0.2.0` tag 与 GitHub Release 已发布。

32. **v0.2.1 About 文案补丁（2026-12-21）**：`versionCode` 22 / `versionName` `0.2.1`。`v0.2.0` 发布后同步 About 与首页简介，补全会话宿主、rootfs 运行时、`zdhttp`、ACP、管家、签名 Agent 清单、文档工作台与 3D 能力；不改原生二进制（`libzd_jni.so` 13,942,600 B / `b28056aa…9f83`、`libzd_proot.so` 700,200 B / `a6f69581…7c8a`），`v0.2.0` tag 与 Release 不移动、不覆盖。

33. **Hermes 离线 CLI 包入口软链与构建流水线（2026-12-21，未发版）**：`rust/core/src/agentstore.rs` 新增 `agent.entry.link`（direct 包入口软链创建/替换，父目录逐段 `O_NOFOLLOW`，拒绝覆盖普通文件/目录）与 direct 默认安装根受控递归卸载 `delete_guest_tree`（仅 `/root/.zhengdao/agents/[id]`，不跟随软链，逐项删除文件/软链/空目录）；新增 `tools/build-hermes-offline.sh`（从官方 Hermes v1.0.8 AppImage 提取 `resources/agent-payload`，剔除 `cua-driver`/`uv-cache`/`computer-use`，生成 `hermes-1.0.8-linux-arm64.tar.zst` + `.sha256`）与 `.github/workflows/hermes-offline.yml`（tag `hermes-v*-linux-arm64` 构建并发布本仓 Release）。Linux 云主机 `rust/core` 全量测试 315 passed / 0 failed / 3 ignored；`libzd_jni.so` 重编为 13,946,544 B / `fa0a8f9de65f09c976415d7a5aae284b85642f8ea4ee49b1c678b68ae3547d7f`（4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。

34. **Hermes 配置目录卸载修复（2026-12-21，未发版）**：`rust/core/src/agentstore.rs` 的 `uninstall` 在 `clear_config=true` 时此前对配置目录只做空目录 `rmdir`，非空 `/root/.hermes` 必然失败并保留安装记录；新增 `config_dir_recursive_allowed`，仅允许对 `/root/<name>` 或 `/root/.config/<name>` 且排除 `.local`/`.zhengdao`/`.config`/`.cache`/`.ssh`/`.gnupg` 等共享目录的配置项执行受控递归删除（仍走逐段 `O_NOFOLLOW`、不跟随软链的 `delete_guest_tree`），系统路径与共享目录继续只做 `rmdir`。新增单测覆盖嵌套配置清理、配置内软链不越界与共享目录拒绝递归。Linux 云主机 `rust/core` 316 passed / 0 failed / 3 ignored；`libzd_jni.so` 重编为 13,950,080 B / `d3f1f16ff6e1f389071da672e91f586d0b1dedb187cc7c837ba3cd3266809fb1`（4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。

35. **Hermes direct 清单回归测试与原生库同步（2026-12-22，未发版）**：`rootfs/agents.json` 的 Hermes 条目切为 direct（Release `hermes-v1.0.8-linux-arm64`，SHA-256 `6e100bfa82fb0caa4953c74ecbd632bb0ec52236c66b54dac85f289020d44448`），Rust `rust/core/src/ed25519.rs` 的 `真实agents清单_验签通过且篡改失败` 回归锁同步为新的发布侧签名。`libzd_jni.so` 重编为 13,950,080 B / `affe693f839feffec80fe606d2938ad9e187ac8ae6442e8f022493862bbd9901`（4 个 PT_LOAD 均 0x4000 对齐；`versionCode`/`versionName` 未改，未发版）。

36. **v0.2.2 补丁版（2026-12-22）**：`versionCode` 23 / `versionName` `0.2.2`；纳入单应用语言设置与中英文切换、Hermes 离线 CLI 直下包及 direct 出厂兜底、第一方专有许可证收紧并随 APK 打包 `LICENSE`/新增 `CLA.md`、工作台撤下 3D 页签并保留四页签；当前入库 `libzd_jni.so` 13,950,080 B / `affe693f839feffec80fe606d2938ad9e187ac8ae6442e8f022493862bbd9901`、`libzd_proot.so` 700,200 B / `a6f69581aa896a13a8db495d2f2e3d7789e834f1d3b54ec2d536319c21047c8a`；`v0.2.2` tag 与 GitHub Release 已发布。

37. **PRoot 初始栈 argv 布局修复与 vt 强壮化（2026-12-22，未发版）**：`rust/proot/src/loader.rs` 的 `loader_main` 改为逆序分配 guest argv/env 字符串，使初始栈按 `argv[0]..argv[argc-1]` 地址递增连续排列、与内核 `execve` 一致；修复 libuv `uv_setup_args()` 用末个 argv 末尾减 `argv[0]` 计算 `process.title` 容量时下溢，导致 Node 26/24 下 `process.title='npm'`（`npm`/`npx` 启动必经）`memset` 写穿触发 SIGSEGV 的问题。`tools/proot-integration-test.sh` 新增内联 C 夹具回归 argv 顺序/连续性与 libuv 容量 `memset` 覆盖，`rust/vt/src/tests.rs` 新增全 CSI 终止字节 + 固定种子伪随机字节流不 panic/不破坏行宽不变量测试（`rust/vt` 90 passed）。真机验证：`npm -v`/`npx --version` 输出 `11.21.3`，Node 24 + npm 10.9.2 与 Node 26 下 `process.title='npm'` 均正常。`libzd_proot.so` 重编为 701,264 B / `5755d0c6ef9093a49f0001df9ce94c7d43b1f3bf7b5588c389e4861a13e81ef7`、`libzd_jni.so` 重编为 13,950,080 B / `e14f35c0541d4eb3296d04dbda3c9543290123563f049a93472c462255a8ec2f`（均 16KB 页对齐；`versionCode`/`versionName` 未改，未发版）。

38. **Hermes proot 环境实测修复（2026-12-22，未发版）**：按 Hermes 在真机 proot 内的实测报告：① `rust/core/src/runtime_launch.rs` 把 `SHARED_CACHE_BINDINGS` 置空，不再把 `/root/.npm`、`/root/.cache/pip` bind 到共享存储（Android MediaProvider FUSE 不支持 symlink/flock/xattr/chmod+x，npm/npx 全局安装、pnpm、pip 会失败），启动时在 rootfs 私有盘创建 1777 的 `run/zd-shm` 并以更长前缀 bind 到 `/dev/shm`，恢复 Python `multiprocessing`/`SharedMemory`（`rust/proot/src/path.rs` 补 `/dev/shm` 覆盖 `/dev` passthrough 的映射单测）；② `rust/core/src/gitaccel.rs` `http.lowSpeedTime` 由 30 放宽到 120（GitHub RTT 15–25s 下 clone 不再 30s 判死）；③ `rootfs/build-rootfs.sh` 增装 `python3-pip`、`python3-venv`、`jq`、`unzip` 并在构建末尾断言（不进 tmux；rootfs 需下次重建/签发后生效）。共享存储 FUSE 的 symlink/flock/chmod 限制属 Android 系统分区存储能力，不在 proot 层模拟；`/dev` readdir、`ptrace` attach、`/proc/swaps` 等属 Android 沙箱/宿主限制，不做放宽。`libzd_jni.so` 重编为 13,925,920 B / `c84e8d51d694b093df2ae683dfe546d68680c2b6d1da67700376abccecff889f`（`versionCode`/`versionName` 未改，未发版）。验证：VM `rust/core` 316 passed / 3 ignored + runtime golden 5 passed、`rust/proot` 24+3 passed；Gradle `:terminal-core:testDebugUnitTest :app:testDebugUnitTest` BUILD SUCCESSFUL；干净 worktree 构建 release APK 覆盖安装真机，启动参数无 npm/pip bind 且含 `rootfs/run/zd-shm:/dev/shm`；guest 实测 `/dev/shm` 1777、`multiprocessing.Lock`/`SharedMemory`/`Pool` 通过、`/root/.npm` 为 f2fs、`http.lowSpeedTime=120`。

39. **文档页签 SD 卡 App 内浏览（2026-12-22，未发版）**：`DocTab.kt` 移除顶部「SAF 打开」入口，替换为 App 内「SD 卡」目录浏览器（`/storage/emulated/0`，支持上级、`Download/证道` 快捷入口，点击 `.txt/.md` 直接打开/编辑，其他文件提示用「文件/服务」导出）；未授权时在对话框内引导去系统设置授权。`rust/core/src/docbridge.rs` 在共享存储授权（`shared=true`）时把 `/storage/emulated/0` 整盘加入文档白名单（仍限制 `.txt/.md` 普通文件、白名单与软链解析），支持直接读写 sdcard 文档；新增 `shared_storage_root_covers_sdcard_documents` 单测。`WorkbenchScreen.kt` 的「文件/服务」文件卡保留 SAF 导入/导出作为补充入口并调整文案；`DocBridge.kt` 记录启动时的共享授权状态，权限变化后在恢复前台时安全重启文档桥以更新 Rust 白名单/共享视图；不改版本号、不发版。验证：Linux 云主机 `rust/core` 317 passed / 3 ignored（含 docbridge 5 项）；Windows `:terminal-core:testDebugUnitTest :app:testDebugUnitTest`、静态门禁通过；`libzd_jni.so` 重编为 13,925,800 B / `a6c7eaa2572fd6349ca716346f59c1facfe1d355b6f7d4e496182de73b8e3d03`（4 个 PT_LOAD 均 0x4000 对齐）。

40. **工作台「文件/服务」改为 App 内 SD 卡文件管理（2026-12-22，未发版）**：按用户口径不再在「文件/服务」展示 `/root`，改为直接浏览 SD 卡（`/storage/emulated/0`，显示为 `/sdcard`）：支持刷新/上级/新建文件夹、目录优先列表（隐藏点文件、数量上限 500）；不再在主界面显示「当前路径」，也不再保留 SAF 导入按钮，改为「从私有导入」弹窗浏览 guest `/root`（宿主 `filesDir/home`，隐藏项与符号链接不展示）并把文件或整个目录复制到当前 SD 卡目录（同名自动加序号，失败清理半成品），SAF 仅保留「导出到…」；点击 `.txt/.md` 切到「文档」页签打开，其它文件经 `FileProvider`（`${applicationId}.fileprovider`，`res/xml/file_paths.xml`）以只读 `content://` 交给系统应用；每行「操作」支持重命名、删除（目录递归删除并确认）和导出到系统文档选择器；未授权时引导去「所有文件访问权限」并在 `ON_RESUME` 自动刷新。`DocTab.kt` 增加 `initialHostPath` 一次性打开入口；`AndroidManifest.xml` 新增 `androidx.core.content.FileProvider`（仅授权读取，不导出）。无 Rust/`.so` 变化，不改版本号、不发版。验证：Windows `:terminal-core:testDebugUnitTest :app:testDebugUnitTest :app:assembleDebug` BUILD SUCCESSFUL，`check-purity-and-deps.py`/`check-unsafe.py`/`check_jni_signatures.py`/`jni_bridge_manifest.py --check` 通过；真机 PGT-AN10 覆盖安装 release APK（保留原数据）实测：`/sdcard` 目录列表与路径显示正常，进入 `Download/证道` 点 `.txt` 自动切到「文档」页签并打开，`Download` 下新建文件夹、重命名、删除均落盘生效，点 `.jpg` 弹出系统选择器并经图库成功打开（`FileProvider` 只读 `content://` 生效）；发现并修复三按钮等宽时「新建文件夹」被默认按钮内边距截断的问题（减小水平 contentPadding）。随后按用户口径去除主界面当前路径显示，并将 SAF 导入按钮改为「从私有导入」弹窗（只读浏览 guest `/root` 即宿主 `filesDir/home`，复制文件或整个目录到当前 SD 卡目录，失败清理半成品）；真机 PGT-AN10 覆盖安装验证 `/root` 下 `AGENTS.md` 成功导入为 `/sdcard/AGENTS.md`，空目录 `tmp/` 导入提示「没有可导入的文件」且不在 SD 卡留下空目录，测试文件已清理。

41. **rootfs 开箱工具链补齐（2026-12-22，未发版）**：`rootfs/build-rootfs.sh` §2.2 在上一轮 `python3-pip`/`python3-venv` 基础上继续预装常用工具链：C/C++ 构建 `build-essential`/`pkg-config`/`python3-dev`/`libssl-dev`/`libffi-dev`/`zlib1g-dev`；远程与网络 `openssh-client`/`rsync`/`bind9-dnsutils`/`netcat-openbsd`/`iputils-ping`；归档与终端小工具 `zip`/`bzip2`/`tree`/`file`/`nano`（`tmux` 仍明确不装）。§2.9 增补对应命令存在性断言、`python3-config --includes`、`pkg-config --exists openssl libffi zlib` 与 gcc 编译/运行冒烟；§2.11 包体积门禁按 Debian arm64 包体估算新增约 70–80 MB 调整到 300MB。同步 README 与入口提示文案「约 300 MB」。无 Rust/`.so` 变化，不改版本号、不发版；rootfs 包待下次重建/签发后生效（当前 13.8 签发包仍不含上述新增包）。

42. **运行时保真度、终端兼容性与稳定性加固（2026-12-22，未发版）**：① **PRoot guest 身份与环境边界**：新增 `rust/core/src/guest_identity.rs`（guest hostname 固定 `zhengdao`；按宿主 `MemTotal/12` 生成 512MiB–1GiB 预算的合成 `/proc/meminfo`，Swap 为 0；启动前物化 `run/zd-proc/{hostname,meminfo}` 与 `etc/hostname`，并以 bind 覆盖 guest `/proc/meminfo`、`/proc/sys/kernel/hostname`）；`rust/proot/src/tracer.rs` 在伪 root 下对 `uname`/`sethostname`/`setdomainname` 做 guest 语义模拟并回写 nodename；修复 shebang 解释器 `argv[0]` 被解析成软链真实路径（`#!/bin/sh` → `/bin/busybox` 被 busybox 误当 applet 名）的问题，改为保留 shebang 原路径；新增 `rust/core/assets/zdcap.sh`（启动时写到 `/usr/local/bin/zdcap`）输出 guest 身份与文件系统能力探测；`proot_env_entries` 增加 `ZD_GUEST_HOSTNAME`。syscall 夹具补 `uname_nodename`/`sethostname`/`setdomainname`/`proc_meminfo`/`inotify_alias_name`，集成脚本与 `docs/PROOT-SYSCALL-MATRIX.md` 同步（61 syscalls/62 PASS 标记/8 unit refs）。② **PTY/会话稳定性**：`rust/session/src/host.rs` 在 Linux 下先以 `waitid(WEXITED|WNOWAIT)` 等 shell leader 退出并清理同进程组后台残留，再回收 leader；新增真实 PTY 交互式 `Ctrl+C`（`AFTER:130`）与后台作业 `jobs` 作业控制回归；新增 `rust/session/tests/soak.rs`（24 轮 spawn/exit fd/线程稳定、3×2000 行大输出、8 次 pane split/close 回收、200 轮 `--ignored` 长跑 RSS/fd/线程稳定），并接入 CI 显式 step。③ **VT 多码点 grapheme 与回滚预算**：`rust/vt/src/emulator.rs` 支持 ZWJ/肤色修饰/区域指示符配对/键帽组合保持在单格，无法附着的修饰符直接丢弃；回滚行数按 `MAX_TRANSCRIPT_CELLS=256Ki` 单元格预算收紧；新增 grapheme 保持与右边界换行、固定种子 fuzz 不破坏行宽不变量、宽屏回滚预算 4 个回归；Kotlin `TerminalTextPainter.kt` 同步 RI 宽 2 与同格 grapheme 消费。④ **自动化与文档**：新增 `docs/LINUX-RUNTIME-FIDELITY-AUDIT.md` §9、`docs/TEST-MIGRATION.md` 本轮新增测试清单。验证：Linux 云主机 `rust/core` 319 passed / 0 failed / 3 ignored（另 `runtime_golden` 5 passed）、`rust/session` 24 + soak 2 + ignored 1 passed、`rust/proot` 24+3 passed（x86_64 单测 + `aarch64-unknown-linux-gnu` cargo check）；Windows `rust/vt` 94 passed；静态门禁 `check_jni_signatures.py`、`check-proot-matrix.py`、`check-unsafe.py`、`check-purity-and-deps.py`、`jni_bridge_manifest.py --check` 通过。Windows NDK r27.2.12479018 重建入库：`libzd_jni.so` 13,962,816 B / `efc7788a7e2b1bd5fd0f0c65c0daf6cb32d52bb77c608db8db1ca590a4ec211d`（内嵌源码 digest `b718086a9722f4036185f4776e018a0f1709f261bfab84f6c89eceb1cda8dbd3` 与当前源码一致；4 个 PT_LOAD 均 0x4000 对齐）、`libzd_proot.so` 702,216 B / `e71da66ec4d18eff977e6e826fa36cc83e1be83c962adc9a6e6504951e8d8ed1`（4 个 PT_LOAD 均 0x4000 对齐）；`ProotBinaries.PINNED` 已同步；`versionCode`/`versionName` 未改，未发版。CI run `51074877254` 的 `build` 与 `proot-integration-arm64` 均 success；PGT-AN10 真机覆盖安装验证提示符 `root@zhengdao`、`/etc/hostname`/`/proc/sys/kernel/hostname`/`uname -n` 一致、`zdcap` 全项输出（`flock_workspace=unsupported`；硬链 `copied-not-linked` 在 `/root`、`/tmp`、`/dev/shm`、`/workspace` 均复查为不同 inode，属 `--link2symlink` + SELinux 回退独立复制，详见 `docs/LINUX-RUNTIME-FIDELITY-AUDIT.md` §9.3/§9.5）、PTY `Ctrl+C` 返回 `RC:130`、`sleep 30 &`/`jobs`/`kill %1` 作业控制正常。

43. **v0.2.3 皮肤主题与文件管理（2026-12-22）**：`versionCode` 24 / `versionName` `0.2.3`；新增全盘皮肤主题系统与主题工坊（实时预览、可读性护栏、JSON 导入导出、精细 ANSI 0–15 调色、透明纹理、跟随系统/阳光模式），文件/服务与文档页签改用 App 内 SD 卡文件管理（SAF 补充入口），统一紧凑 UI；修复 Node/npm 初始栈 argv、`/dev/shm`、缓存 bind 与 Git 低速阈值。当前入库 `libzd_jni.so` 13,925,800 B / `a6c7eaa2572fd6349ca716346f59c1facfe1d355b6f7d4e496182de73b8e3d03`、`libzd_proot.so` 701,264 B / `5755d0c6ef9093a49f0001df9ce94c7d43b1f3bf7b5588c389e4861a13e81ef7`；`v0.2.3` tag 与 GitHub Release 已发布。

44. **v0.2.4 主题背景图与运行时加固（2026-12-22）**：`versionCode` 25 / `versionName` `0.2.4`；主题工坊新增终端背景图与 0–90% 遮罩，新增「苹果」预设（Terminal.app 原版 ANSI）与五套暖彩 ANSI 预设；运行时加固 PRoot guest 身份（hostname `zhengdao`、合成 `/proc/meminfo`、`uname`/`sethostname`/`setdomainname`、`zdcap`、inotify）、VT grapheme 与作业控制/PTY 回收，修复 busybox `/bin/sh` shebang `argv[0]`；rootfs 开箱工具链脚本与约 300 MB 文案纳入本版。当前入库 `libzd_jni.so` 13,962,816 B / `efc7788a7e2b1bd5fd0f0c65c0daf6cb32d52bb77c608db8db1ca590a4ec211d`、`libzd_proot.so` 702,216 B / `e71da66ec4d18eff977e6e826fa36cc83e1be83c962adc9a6e6504951e8d8ed1`；`v0.2.4` tag 与 GitHub Release 已发布。

45. **终端快捷键条语义修复（2026-12-23，`6ad781a`，未发版）**：`TerminalKeyMap.keyBarSequenceFor()` 让快捷键条方向键/Home/End 跟随 DECCKM 并合并粘滞 Ctrl/Shift/Alt；`TerminalViewState.sendKeyBarSpecialKey()` 一次消费粘滞修饰，`SHIFT` 不再残留大写锁定；`ComposeTerminalActivity.kt` 快捷键条特殊键改走共用入口，`TerminalComposeRulesTest` 与 `TerminalSessionWiringGateTest` 更新。仅 Kotlin 源码/测试改动，未触碰 Rust/`.so`、`versionCode`/`versionName` 未改、未发版；真机 PGT-AN10 验证与 CI run `51282494551` 全绿，详见 `docs/FEATURE-LEDGER.md` §6.24。~~已知未修：快捷键条编辑/补全不同步 `inputLine`，记 §6.5 E1~~（已由下文第 46 条修复）。

46. **E1/E2 修复：高危确认读屏 + SAF 本地包校验（2026-12-23，`d3cfa91`，未发版）**：新增 `TerminalCommandLine.kt` 从终端屏幕提取提示符后的当前命令行；`TerminalViewState.guardEnter()` 改读屏幕命令（首次输入前捕获提示符，屏幕不可用退回 `inputLine`），快捷键条方向键/Home/End/DEL/TAB 清空 `KnowledgeBaseHints` 旧行缓存；`ComposeTerminalActivity.installFromSafUri` 改走 `installGatedLocalArchive`，经 `IndexTrust.gateForLocal` + `RootfsDownloader.verifySha256` 后才替换缓存并安装。仅 Kotlin 改动，未触碰 Rust/`.so`、未改版本号、未发版；单测、release 构建、真机 PGT-AN10（HOME+DEL 与 TAB 补全后弹窗均显示实际命令 `shutdown`）与 CI 见 `docs/FEATURE-LEDGER.md` §6.25。

47. **B14/B11 与终端链接误报校准（2026-12-23，未发版）**：`rust/core/src/zdhttp/oauth.rs` 删除手写字段提取，改用 `providerstore::{parse_json, J}` 统一 JSON AST 按顶层字段解析 token 响应，拒绝畸形 JSON、错类型字段与空 `access_token`（嵌套诱饵字段不再命中）；`zdhttp/mod.rs` 抽出内部 `open_conn_ex_tls` / `dot_exchange_with_tls` 仅测试注入受信根证书，新增 `rust/core/tests/fixtures/dot-localhost-{cert,key}.pem` 自签测试证书与本地 rustls DoT 测试服（服务端保持连接至断言结束，避免 Linux 下提前关闭触发 RST 竞态），验证 2 字节长度前缀回包、解析结果与零长度响应拒绝；`rust/core/src/ops.rs` 的 `scan_links` 与 Kotlin `TerminalLinkScanner` 同步校准，过滤紧贴路径/标识符拼接（`/tmp/https://…`、`xhttps://…`）、源码/配置字符串字面量（赋值、JSON 字段、函数实参）与畸形/占位主机（`https://...`、`https:///path`），保留 `git clone`、`echo "…"`、括号/方括号中裸 URL 与既有尾标点规则。零新增第三方依赖；Windows NDK r27.2.12479018 重建 `libzd_jni.so` 为 13,967,456 B / `5dc2946ac3b017608fccaf9dfa8b94fc17eb13868af3bdde144777b5b07f010b`（4 个 PT_LOAD 均 0x4000 对齐）；`versionCode`/`versionName` 未改，未发版；验证见 `docs/FEATURE-LEDGER.md` §6.28。
48. **v0.2.5 稳定性与安全修复（2026-12-23）**：`versionCode` 26 / `versionName` `0.2.5`；快捷键条方向键遵循 DECCKM 并消费粘滞修饰；高风险命令确认改读终端屏幕实际命令行；SAF 本地环境包走统一信任门与 SHA-256 校验；危险命令对话框接入主题并统一按钮；终端顶栏标题统一 18sp；OAuth 响应解析统一 JSON AST、补齐本地 DoT TLS 测试并校准链接识别误报。许可改为第一方纯保留所有权利，官方安装包另给个人非商业使用许可；README 补 Obtainium/ObtainX 与自建 F-Droid 源地址、仓库签名指纹。当前入库 `libzd_jni.so` 13,967,456 B / `5dc2946ac3b017608fccaf9dfa8b94fc17eb13868af3bdde144777b5b07f010b`、`libzd_proot.so` 702,216 B / `e71da66ec4d18eff977e6e826fa36cc83e1be83c962adc9a6e6504951e8d8ed1`；`v0.2.5` tag 与 GitHub Release 已发布。

49. **外部链接策略收口为 Rust 单一解析（2026-12-24，未发版）**：`rust/core/src/ops.rs` 的 `scheme_of`/`host_of`/`classify_link` 改为严格 RFC 3986 ASCII scheme 与域名/端口/IPv6 解析，拒绝控制字符、空白、反斜杠、双向控制/零宽字符、非 ASCII host、空标签/前后点/连续点、非法端口与畸形 IPv6；Kotlin `TerminalLinkPolicy` 删除第二套解析，只保留 `CoreNative.op("link.classify"/"link.scheme"/"link.host")` JNI 薄封装（原生不可用或未知 verdict fail-closed 为 `REJECT`/null）。新增 Rust 单测覆盖正常/畸形/Unicode 混淆/危险输入与信任簿；Android 真机运行 `zhengdao_core` 链接相关 12 项单测通过。Windows NDK r27.2.12479018 重建 `libzd_jni.so` 为 13,970,960 B / `58cfff06bb1e7386811f2accc71f72074a74151346df939d35d0d326cbe77aed`（内嵌源码 digest `2685eb5a2b4839720c68e4ba859e7447be6ab9551d90c025e92b7aed15892c53`；4 个 PT_LOAD 均 0x4000 对齐）；`versionCode`/`versionName` 未改，未发版。

50. **文档桥重启 socket 与 Agent 安装脚本来源修复（2026-12-24，未发版）**：`rust/core/src/docbridge.rs` 的 `unix_bridge::start` 把停旧桥、删除旧 socket、bind 新 socket 全部收进同一把 slot 锁，并在线程创建失败时清理新 socket；修复共享存储授权变化触发重启时旧句柄的 `stop_bridge_locked` 删除新 `zd.sock` 的问题，新增重启后 socket 仍存在且 `op=list` 可用的回归断言。`app/.../ui/AgentInstaller.kt` 的私有执行副本改为直接由内存中刚下载的脚本文本写入临时文件，使用 `CoreNative.sha256Hex` 对内存文本与落地字节做 SHA-256 核对，成功后才原子改名成正式脚本，共享存储文件不再作为复制/校验来源；新增 `AgentInstallerPrivateScriptTest` 覆盖成功落盘、摘要不一致不覆盖旧脚本与源码门禁。验证：Linux 云主机 `rust/core` 全量单测 324 passed / 0 failed / 3 ignored（`docbridge` 5 项，含重启回归）；Windows `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` BUILD SUCCESSFUL；`check-security-gates.py`、`check-purity-and-deps.py`、`check-unsafe.py`、`check_jni_signatures.py`、`jni_bridge_manifest.py --check` 通过；Windows NDK r27.2.12479018 重建 `libzd_jni.so` 为 13,974,056 B / `a787f320bebaa0db4c61ffc651d912f026712323d1c99c244f441f9b8c4ad0e0`（4 个 PT_LOAD 均 0x4000 对齐）；`versionCode`/`versionName` 未改，未发版。

51. **OSC 133 语义提示与命令时间线（2026-12-24，未发版）**：`rust/vt` 的 `Output` trait 新增 `semantic_mark(mark, exit_code)`，`handle_osc` 新增 `133` 分支解析 A/B/C/D 与 D 后的退出码，不写屏幕不产生应答；`rust/zdjni` 新增 `CallbackEvent::SemanticMark` 并经 JNI 回调 Kotlin `onSemanticMark(II)V`。`rust/core` 新增 `PROOT_OSC133_SCRIPT` 启动脚本，`runtime_launch.rs` 启动时写入 `/etc/profile.d/zz-osc133.sh`，仅交互 bash 生效并保留已有 `PROMPT_COMMAND` 与主题 `PS1`。Kotlin 新增 `SemanticCommandTracker`、`TerminalCommandTimeline`、`AppVisibility`、`TerminalCommandNotifier`（后台且退出码非 0 或运行 ≥ 3 秒提醒，正文不含命令文本），`TerminalSession` 用 B 标记捕获语义提示符供命令行提取优先使用；管家面板新增「命令」页签（5 页签）。零新增第三方依赖；验证：`rust/vt` 96 passed；云主机 `rust/core` 324 passed / 3 ignored + 5 integration passed；本地 `:app:testDebugUnitTest :terminal-core:testDebugUnitTest` BUILD SUCCESSFUL；静态门禁全通过；Windows NDK r27.2.12479018 重建 `libzd_jni.so` 为 13,979,456 B / `1bed9df7f6195697eb044c4a0c8e4e02a164bd43516fde76d525ace731fa107e`（4 个 PT_LOAD 均 0x4000 对齐）；`versionCode`/`versionName` 未改，未发版。
