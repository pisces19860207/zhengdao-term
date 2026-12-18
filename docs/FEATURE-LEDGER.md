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
