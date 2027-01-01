# 证道终端虚席 E4 A/B v3 预注册（冻结版，2027-01-01）

状态：FROZEN（本文件与随附冻结脚本在 E4 v3 任何正式样本采集开始前单独 commit；commit hash、提交时间、文件 SHA-256 与行数见结果报告首部回执）

## 0. 问题、边界与与 v1/v2 的关系

- 问题：B（M6a 冻结 QA 候选 APK，no_std 静态内嵌引擎启动器新链）相对 A（生产 proot + 内核 PTY）的**端到端功能与性能是否达到本预注册标准**。
- 本单是 E4 v3：**新预注册、新预飞、新采样、新报告**。E4 v1（`feat/zd-vseat-e4-ab-20261231 @ f6db70e`，FAIL）与 E4 v2（`feat/zd-vseat-e4-ab-v2-20261231 @ 15c53d0`，DONE）的报告/预注册/证据**只读、不继承、不复用其旧数据/旧截图/旧结论**；v1 FAIL 不改判，v2 的 DONE 不自动继承到本候选。
- M6a 已完成并通过 A/B/C 预验（分支 `feat/zd-vseat-rustify-phase6-20270101 @ f85cfd23c73e966b1dee2b105d2a4ef31174858e`，M6a 报告 `docs/ZD-VSEAT-RUSTIFY-PHASE6-20270101.md` §8），但 M6a 只做了 APK 安装/首启/退出冒烟，**APK 内新链运行态为 NOT_RUN**；本单先做 B 臂 APK 预飞补齐该空白，再执行正式 E4。
- 边界：本单**不改生产默认、不做生产 cutover、不重打候选 APK、不改源码/版本号**；E4 v3 达到预注册标准 ≠ 完整替代 proot/内核 PTY、≠ 生产准入、≠ 切生产默认、≠ 合并/发版；结果仍需作者外独立复审与用户验收。E4 v3 结论仅针对本冻结候选 APK、本设备、本 rootfs、本时间段；生产/QA 签名差异（当前 B 为 debug 签名 QA 候选）结论不自动继承到未来 release 包。
- 不 push / 不 merge / 不打 tag / 不冻结 / 不发版 / 不重写历史 / 不删文件；只 stage/commit 本单文件，工作树 clean；不碰 `_zd-private`。

## 1. 基线与两臂（开工时逐一现场核实）

- 基线（2027-01-01 现场实测，全程未动）：`origin/main = 0435f0968c46a895be4bbe637135ca269412e392`；`proto/zd-sv = 4924734ea839f4bf3537fcb586a603f49b1c83f9`；冻结 tag `accept/20261228/zd-sv-contract^{} = d5e7ffc61f38f2e9203e6618d4d31fc556782383`；phase6 HEAD `f85cfd23c73e966b1dee2b105d2a4ef31174858e`（候选 APK 构建源 commit `58cee4817b19ac40f5ac10d0fbea7fff4ed071e1`，f85cfd2 为后续 docs-only）。
- 新分支 `feat/zd-vseat-e4-ab-v3-20270101`、新工作树 `wt-zd-vseat-e4-ab-v3` 从 phase6 HEAD `f85cfd2` 新建；旧树/旧 E4 分支/phase6/M6a 证据只读保留，主 checkout WIP 未动。

| 项 | A（生产臂，现有生产基线，不改） | B（候选臂，M6a 冻结 QA 候选 APK） |
|---|---|---|
| 包名 | `com.example.zhengdao.term` | `com.example.zhengdao.term.vseatqa` |
| 版本 | versionCode 28 / versionName 0.2.7（现场 `dumpsys package` 实测；设备已装，不卸载、不清数据、不改版本） | versionCode 28 / versionName 0.2.7-qa（本单 `adb install`，debug 签名） |
| APK | 设备已装（现场 `pm path` = `/data/app/~~EWmZQvEmDaY409h1m0AngQ==/com.example.zhengdao.term-GmmLKZVleBeGpolMxBcv_A==/base.apk`） | `wt-zd-vseat-rustify-phase6/app/build/outputs/apk/vseatqaRel/app-vseatqaRel.apk`，**11,626,465 B / SHA-256 `9555be729f0902477fbc60649f10b8c9a0f003d71d12ec3151eca7ee754e1de3`**（现场实测一致） |
| 包内指纹 | 生产 `libzd_proot.so` 链（D2） | `lib/arm64-v8a/libzd_jni.so` 14,062,776 B / `6864a8f958d63eec264980c522e8d059cb6a7cea4b764376d7b7dfd044eb4edc`；`lib/arm64-v8a/libzd_sv_launch.so` **196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`**；`libandroidx.graphics.path.so` 10,096 B / `41e9a793…115bfb6`；**全 ABI `libzd_sv.so` 计数 0、无 `libzd_proot.so`、无 PTY 库**（现场 Python zipfile 实测一致） |
| 引擎 | 生产 proot + 内核 PTY（`ENGINE_LEGACY`） | **no_std 静态内嵌引擎启动器**：`ZD_ENGINE_IMPL=rust-m5`（`.init_array` 构造器自装 seccomp filter，无 `LD_PRELOAD`、无独立 `libzd_sv.so`、无 C oracle `_oracle_c` 符号）；仅 `BuildConfig.VSEAT_QA=true` 显式测试路径（`VSEAT_QA` / `ENGINE_VSEAT`）进入新链，**不是旧 C vseat，也不是 E4 v2 的候选**（v2 候选 `c47e6d7b…f1199` 含 `libzd_sv.so` 133,312 B 与 6,496 B C 启动器，已作废） |
| 启动组件（两臂 Activity 类相同） | `com.example.zhengdao.term/com.example.zhengdao.term.MainActivity` | `com.example.zhengdao.term.vseatqa/com.example.zhengdao.term.MainActivity` |
| rootfs 部署 | 现有已装 13.8 | **首次安装走真实 App UI 授权 → 从 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 安装到 app filesDir**；该归档 **201,999,860 B / SHA-256 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`**（现场实测一致）；全新安装无 rootfs 时 B 按设计 **fail-closed 不回落 legacy/proot**，不得为通过而改候选/补非 UI 注入 |

- 若候选 APK、包内指纹、rootfs、设备、A 臂版本任一与上表不符 → 立即停止，不得以旧哈希名义跑新产物。
- 不重打候选 B，不改 `ENGINE_LEGACY=0`、`SessionHostNative` 默认、VSEAT_QA 测试开关语义、`libzd_proot.so` / `ProotBinaries.kt PINNED`、`versionCode/versionName`。

## 2. 设备、环境控制与 B 臂 APK 预飞（正式采样前）

- 设备：荣耀 PGT-AN10，Android 17（API 37），SN `AD3J023824001723`，arm64-v8a。开工现场读数：AC powered / 100%、电池温度 27.0°C、thermalservice battery 31.0°C、亮度 15（mode 1）、WiFi enabled、当前焦点桌面。**所有正式样本（功能与性能）必须同设备、同日（2027-01-01）完成**；设备离线 → BLOCKED/NOT_RUN，不用模拟或旧数据顶替。
- 环境控制：电量全程插电；屏幕亮度、自动亮度、旋转、浮窗视频窗等系统设置**保持现状不修改**，每样本记录为环境常量（亮度值/模式、焦点、WiFi、电量/温度）；每轮录屏/截屏确认浮窗状态一致（浮窗位于屏幕底部 y>1700，不入任何检测 ROI）。正式采样期间不安装/更新其他 App、不换 rootfs、不重启设备、不改任何系统设置。
- **B 臂 APK 预飞（正式采样前必做，补 M6a §8.5 NOT_RUN）**：并装 A（生产 0.2.7）与 B（QA 候选），给 B 通过真实 App UI 部署 rootfs 到 app filesDir，按 QA 显式测试路径进入新链；核实并记录：B 实际运行库为内嵌 `libzd_sv_launch.so`（196,648 B / `d8193372…0d0f`）、无 `libzd_sv.so`、无 proot、无 `LD_PRELOAD`、无 C oracle，进程/库/版本/包 SHA/启动日志，以及提示符颜色与位置（用于确认 §3.2 冻结检测器对 B 臂适用）。预飞证据入 `docs/e4-ab-v3-20270101/preflight/`。预飞**不替代正式 E4**，其数据不计入正式功能/性能统计。
- **预飞闸门**：若 B 无法起新链、回退 legacy/proot、或需要改 APK/源码才能跑 → **停止正式采样**，记录实际错误/证据，报告 BLOCKED/FAIL（视性质）；不得修改候选后仍用同一预注册，也不得拿 M6a static 探针 51/51 代替 APK 运行。预飞后测后卸载探针、清理临时物、保留 rootfs 原件。

## 3. 功能 must-pass 清单（F1–F15，沿用 v2，不擅改判据）

通用取证：宿主 `adb push` 脚本到 `/sdcard/Download/证道/e4abv3/scripts/`（guest 侧对应 `/workspace/e4abv3/scripts/`，输出写 `/workspace/e4abv3/out/`），宿主 `adb shell cat` 取回；UI 操作用 `adb shell input` + 截屏（截屏由作者查看判定并入库 `docs/e4-ab-v3-20270101/fn/`）。**全部驱动脚本随分支入库 `docs/e4-ab-v3-20270101/scripts/`**（沿用 v2 冻结脚本逐字节副本，见 §4.3）。

已知支持面限制（**B 预期内，记 LIMITED，不算 PASS 也不算 FAIL**，与 E4-PREP §2.3 / v1 / v2 一致）：L1 `top`/procps（guest /proc 为宿主 passthrough）；L2 `/dev/pts` 目录遍历 EACCES；L3 `realpath /sdcard`；L4 `id` 补充组为宿主补充组；L5 `uname` 显示宿主内核；L6 真实 agent CLI 无 → NOT_RUN。

预期差异（A/B 允许不同，判据不看数值相同）：D1 tty 身份按**自洽**判（`ttyname(0)` 非 NULL 且与 `tty` 一致；`fstat(0)` 与 `stat("/dev/pts/N")` 一致；`[ -t 0 ]/[ -t 1 ]/[ -t 2 ]` 为真）；D2 进程面（A 可见 proot 进程；B 可见 `libzd_sv_launch.so /bin/bash`、无 proot）；D3 提示符主机名允许不同（A `root@zhengdao`，B `root@localhost`；A 提示符 salmon 色、B 白色，属渲染差异，不影响功能判据）。

| # | 项 | PASS 判定（B 侧） | A 对照 |
|---|---|---|---|
| F1 | 并装与版本 | A `versionCode=28 / 0.2.7` 未被改（dumpsys）；B 安装成功、两包并装共存 | F1 即 A 侧 |
| F2 | 安装 Debian 13.8 | B 从真实 App UI：授权 → 从缓存归档完成安装（UI 显示完成）→ 进入终端出现提示符；guest `cat /etc/debian_version` = 13.x 且与 A 一致 | A guest 同命令记录 |
| F3 | 真实 tty 身份 | 按 D1 自洽判据 + `stty size` 有行列输出 + `/dev/tty` 可 O_RDWR 打开 + stdin/stdout/stderr 均为 seat | 同脚本在 A 跑，自洽即 PASS |
| F4 | 主 pane 与 split | 绿点分屏 → 双 pane 各自独立提示符（截屏）；黄点收起恢复单 pane | A 同操作 |
| F5 | resize | 初始 `stty size` → 分屏/收起后变化合理；python 探针 `ioctl(TIOCGWINSZ)` 记录 `ws_row/col/xpixel/ypixel` 两次对比 | A 同 |
| F6 | cwd | `pwd` 输出合理（~）；`cd /workspace && pwd` 成功且两侧同一宿主目录语义 | 同 |
| F7 | IME 输入 | tap 终端聚焦 → IME 弹出 → `input text` 输入 `id` → 回车 → guest 输出含 `uid=0`（截屏） | 同 |
| **F8** | **剪贴板复制回环（v2 修正版）** | **见 §3.1，A、B 两臂都必须真跑**；B 侧 F8 不通过 = E4 FAIL | A 同新测法真跑 |
| F9 | Home 返回/会话重开 | Home 键返回桌面 → 重新 `am start` → 回到终端，提示符在（会话恢复） | 同 |
| F10 | 退出/重开 | `exit` → 会话结束/终端关闭（以实测为准）→ 重开 → 新会话提示符 | 同 |
| F11 | 强停重开+后台清理 | guest `sleep 300 &` 记 PID → force-stop → 重开 → 新会话 `/proc/<pid>` 不存在（进程组被清理） | 同 |
| F12 | Ctrl-C/EOF/退出码/作业控制 | ① `sleep 60` + ^C → 回提示符；② `cat >/dev/null` + Ctrl-D → 退出；③ `sh -c 'exit 42'; echo $?` = 42；④ `sleep 100 &` → `kill %1` → `wait` 得 143 | 同 |
| F13 | 全屏 TUI | `less /etc/os-release` 全屏反白、`q` 干净退出；rootfs python3 curses 画 box 成功 | 同 |
| F14 | 大输出完整性/背压 | `seq 1 100000 \| tee big_tee.txt \| cat`；PASS = 行数 100000、SHA-256 与宿主本地 `seq 1 100000` 参考值一致、无截断；完成后终端可继续输入 | 同 |
| F15 | 无回退/进程面 | **B：设备 `ps -A` 无 proot 进程、无以 `/system/bin/sh` 为会话主体的进程；B 会话进程是 Rust 内嵌启动器链（`libzd_sv_launch.so`，app 进程子进程），并核对 `/proc/<pid>/maps` 加载 `libzd_sv_launch.so`、无 `libzd_sv.so`/`LD_PRELOAD`；guest `ps` 只见 seat 内进程** | A：设备 `ps -A` 可见 proot（D2） |

### 3.1 F8 剪贴板复制回环 —— v2 修正判据（不擅改）

1. **有效路径只认两条**（App 自己的剪贴板入口）：
   - 路径①：选区操作条「复制」→ 选区操作条「粘贴」（主判据路径，A/B 两臂都跑）；
   - 路径②：标题栏「复制」（整屏）→ 选区操作条「粘贴」（A/B 两臂都跑的补充路径）。
   - **Ctrl+V 从 must-pass 判据移除**：按终端语义发字面 `^V`（quoted-insert）是设计行为，只作为产品 UX 观察项记录，不判 FAIL。
2. **复制步骤硬证据（缺一 = 本步无效、重来，不得带着空剪贴板进入粘贴判据）**：
   - 点「复制」后 ~2 秒内截屏出现 Toast「**已复制 N 个字符**」（或整屏复制「已复制屏幕内容(N 字)」）；
   - 且/或 logcat 出现 `setPrimaryClip callingPackage=<本臂包名>`（优先两者都有；两臂各自包名）。
3. **粘贴判据**：点「粘贴」后截屏出现「正在粘贴 N 个字符…」Toast 且命令行出现粘贴内容 → 回车后**实际产生第二次 `CLIP_F8_CHECK` 输出**（路径①目标文本为 `CLIP_F8_CHECK`；路径②粘贴整屏文本，以「命令行出现粘贴文本 + 回车后被执行」为准）。
4. **点击坐标不得沿用旧会话固定坐标**：每次长按/复制/粘贴前按**当前截屏**确认选区条实际位置与按钮坐标，坐标记入 `fn/actions.log`；长按目标必须落在**非空输出行**上（选区塌缩时 `copySelection()` 静默返回 false，无 Toast）。
5. **F8 必须在 A、B 两臂都真跑**；两臂各留存：复制 Toast 截屏、粘贴 Toast/命令行截屏、回车后第二次输出截屏、logcat 原始输出。

判定：**F1–F15 在 B 侧全部 PASS（LIMITED 项除外）才满足 E4 v3 功能线**；A 侧对照项若 FAIL → 先怀疑测法，停下复核，不得把 A 的失败当 B 的结果。

## 4. 性能指标与观测方法（沿用 v2 冻结方法，不改阈值/ROI/指标语义）

### 4.1 主指标

- 主指标 **E2E**：**App 启动后的首个可见就绪帧（`app_ready`）→ 首个可用提示符首帧（`prompt_first`）**的端到端墙钟（视频 pts 时间轴，帧号/30 = 秒），**不含进程启动到主界面**；把「点击导航到终端页 + 会话建立 + 提示符出现」计入。
- 两臂统一流程（`scripts/e4v2_perf.py`，每样本 ~18s，逐字节沿用 v2 冻结版）：
  1. `input keyevent 3`（HOME 回桌面，使录像起点恒为桌面，避免上一臂界面残留）；
  2. `am force-stop <pkg>`；sleep 3.0（冷置）；
  3. 设备侧 `screenrecord --time-limit 15 --bit-rate 4000000 /sdcard/e4v2_<tag>.mp4`（后台）；
  4. sleep 2.0（录屏预热）；
  5. 同一条设备侧 shell：`am start -W -n <component>; sleep 1.0; input tap 656 1563`（「打开终端」按钮中心，uiautomator bounds `[56,1479][1256,1647]`）；`am start -W` 原始输出完整落盘；tap 固定 1.0s 延迟两臂一致；
  6. sleep 4.5 后采集 `dumpsys meminfo <pkg>`、`dumpsys battery`、`dumpsys thermalservice`、亮度/亮度模式、当前焦点、WiFi 状态；
  7. 等录屏自然结束（15s），`adb pull` 回宿主并删除设备侧文件；录像 SHA-256 入库。

### 4.2 帧检测冻结参数（`scripts/e4v2_detect.py`，30fps，两臂统一 ROI）

坐标基于 1312×2848 原图（ROI x 限 30–1280，排除终端页左右白边条）：

| 量 | ROI (y0–y1, x0–x1) | 判据 |
|---|---|---|
| `dark` 终端页 | 348–2600, 30–1280 | `mean(R<60) >= 0.50` |
| `lightbg` 主界面浅底 | 300–1450, 100–1200 | `mean(R,G,B 全>200) >= 0.85` |
| `darkbar` 主界面按钮 | 1500–1660, 100–1200 | `mean(R<90) >= 0.50` |
| `settled` 入场结束 | 348–1600, 1150–1280 | `mean(R<60) >= 0.90`（终端页右缘全黑） |
| `salmon` 提示符(A 色) | 348–900, 30–1280 | `R>=200 & 90<=G<=190 & 80<=B<=190 & R-G>=50 & -30<=G-B<=40` 计数 |
| `wtop` 顶部白字 | 348–425, 30–1280 | `min(R,G,B)>220` 计数 |
| `wbelow` 下方白字 | 430–900, 30–1280 | `min(R,G,B)>220` 计数 |

锚定链（全部在视频 pts 时间轴）：
- `app_ready` = 首个 `lightbg>=0.85 且 darkbar>=0.50` 的帧（App 主界面就绪帧）；
- `terminal_first` = `app_ready` 之后首个 `dark>=0.50` 帧（终端页首帧）；
- `prompt_first` = `app_ready` 之后首个 `dark>=0.50 且 settled>=0.90 且（salmon>=300 或（wtop>=300 且 wbelow<=100））` 的帧；
- **主指标 `E2E_s = (prompt_first - app_ready) / 30`**；次要描述 `T_nav_s = (prompt_first - terminal_first)/30`。
- 预飞须确认 B 臂提示符仍落在 ROI 内且可被白色分支检出；若不满足，须在正式采样前写 amendment（不得采样后改检测器凑绿）。

### 4.3 冻结脚本（逐字节复制 v2 冻结版，预注册 commit 一并入库，采样后零改动）

| 文件 | SHA-256 |
|---|---|
| `scripts/e4v2_perf.py` | `8236554041b769f01eb2e5320e5d9e8b39cb15c687a2284ceb307c5b8302a97f` |
| `scripts/e4v2_detect.py` | `aa0454d7bafb28a4732f33b1c8702b4a2eeafae921e940fb6a854a24d68ad8bf` |
| `scripts/e4v2_detect_all.py` | `69d63172b94764e02032699eac4c8d502f32831fae62d2fa373b2051c63baf94` |
| `scripts/e4v2_dump_keys.py` | `1341204d679898d9b85ca4776553b025a2ab2341c196d5770237701babb93581` |
| `scripts/e4v2_fn.py` | `395a80282116d839938f55493f4281c0c8b8011855fbed9ebdaf7a4fc53078cc` |
| `scripts/e4v2_stats.py` | `e79395ccc1d5ce54325153786ea9e93ea0a80b668afc3979cc89ae6e687e386b` |

guest 脚本（10 个）：`t3_tty.sh 85bdda11cb4f`、`t3b_tt12.sh ddf82208553a`、`t5_probe.sh fdc5703aeeb4`、`t6_cwd.sh 34651a4890a6`、`t11a_bg.sh 486aa2e8a8c1`、`t11b_check.sh 6db6b96a2f42`、`t12_codes.sh f6071cee4158`、`t13_curses.sh 821dc871d31f`、`t13py.py 3bc59f63c859`、`t14_bigout.sh d390cc936d9f`（全量哈希见 `MANIFEST.sha256`）。

### 4.4 次要指标（只做描述统计，不事后加判据）

- `am start -W` 的 `TotalTime`/`LaunchState`（原始输出入库）；
- 提示符后约 5 秒 `dumpsys meminfo <pkg>` 的 TOTAL PSS（KB，原始输出入库）；
- 电量/温度/亮度/焦点/浮窗状态（每样本 `*_env.txt`）。

### 4.5 样本量与顺序

- **5 个配对轮次，每臂 5 次**；顺序预写定并平衡：**R1=AB, R2=BA, R3=AB, R4=BA, R5=AB**。
- 每轮记录环境；轮内 A/B 间隔 ≥15 秒；轮间冷却 ≥45 秒；全部正式样本于 2027-01-01 同日完成。

### 4.6 通过线（看正式数据前写死）

- 配对差 `d_i = B_i − A_i`（i=1..5，E2E_s），取中位数。
- **通过线：median(d_i) ≤ max(10% × median(A_i), 0.300s)**。
- 依据同 v2：30fps 抽帧量化噪声 ≈66ms，300ms ≈4.5× 噪声底；10% 相对界兜底更大基数场景。不得看完正式数据再改阈值。

## 5. 执行顺序与证据目录

1. 本预注册与冻结脚本在正式采样前**单独 commit**；commit hash、文件 SHA-256 记入报告首部回执。
2. B 臂 APK 预飞（§2）：证据 `docs/e4-ab-v3-20270101/preflight/`；预飞失败即停正式采样。
3. 功能 must-pass：A 对照与 B 全项（§3，含 F8 两臂两路径），证据 `docs/e4-ab-v3-20270101/fn/`（文件名/时间/SHA 清单化）。
4. 性能 5 配对轮（§4）：`scripts/e4v2_perf.py round <r> <order> <outdir>`；逐段 `scripts/e4v2_detect.py` 得检测 JSON；证据 `docs/e4-ab-v3-20270101/perf/`（录屏、am start 原始输出、meminfo、env、检测/stats、关键帧、SHA）。
5. 设备收尾：卸载 B QA 包，**卸载/清理本单安装的 A**（按任务清理要求；生产 0.2.7 卸载后可在报告如实记录，rootfs 原件保留），删除作者测试目录 `/sdcard/Download/证道/e4abv3` 与设备侧临时文件，确认无 QA/zd_sv/proot 调试残留进程，出清理回执。
6. 报告 `docs/ZD-VSEAT-E4-AB-V3-20270101.md`（首行结论 + commit/SHA/逐项结果/性能/排除偏差/结论范围）+ `docs/e4-ab-v3-20270101/MANIFEST.sha256`；同分支提交，worktree clean；不 push/merge/tag/发版。大视频/录屏按 E4 既有证据规范入库并在报告记录 hash，不额外外传。

## 6. 判定规则

- 功能线：F1–F15 在 B 侧全部 PASS（LIMITED 不计；F8 按 §3.1）。
- 性能线：主指标配对差中位数 `median(d) ≤ max(10%×median(A), 300ms)`。
- **两条全满足 = `DONE`；功能线全过但性能未达 = `PARTIAL`；功能线任一 FAIL = `FAIL`；设备/外部条件阻塞致无法完成 = `BLOCKED`**。
- 次要指标只报描述统计，不参与判定。不得用「总体看起来可以」改判。

## 7. 排除规则与偏差/追加

- 技术性排除（仅限）：App 崩溃、adb 断连、录屏文件损坏（无法解码/moov 缺失）、15 秒录制窗内提示符未出现（该样本记无效并保留数据与原因）、`am start` 非 COLD/启动失败。**性能慢本身不得当异常删除。**
- 排除与补跑（原因、次数、重跑前后样本号）全部登记报告「排除与偏差」节；不静默重跑。
- 如需修改任何协议/阈值/ROI/指标，必须在看到正式结果前写 amendment（新 commit + 时间戳）并说明原因；不得采样后改，不得改脚本/检测器来凑绿；若变更超出既有 E4 口径需用户批准，报告注明待批。

## 8. 冻结声明

本文件与冻结脚本提交（git commit）后即冻结。正式采样开始时间、预注册 commit hash、设备与两臂哈希在结果报告首部回执中引用。
