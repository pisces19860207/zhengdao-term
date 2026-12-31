# 证道终端虚席 E4 A/B v2 预注册（冻结版，2026-12-31）

状态：FROZEN（本文件在 E4 v2 任何正式样本采集开始前单独 commit；commit hash 与提交时间见结果报告首部回执）

## 0. 问题、边界与与 v1 的关系

- 问题：B（虚席 vseat R8 QA 包）相对 A（生产 proot + 内核 PTY）的**端到端功能与性能是否达到本预注册标准**。
- 本单是 E4 v2：**新预注册、新采样、新报告**。E4 v1（分支 `feat/zd-vseat-e4-ab-20261231 @ f6db70e`）的报告/预注册/证据只读不改；F8 根因排查（`fix/f8-clipboard-paste-20261231 @ 3172efc`，判 DONE：回环正常，失败为自动化复制步骤未写进剪贴板——测法缺口）**不能代替 E4 v2 通过**，也不用于改判 v1。
- 边界：E4 v2 达到预注册标准 ≠ 完整替代 proot/内核 PTY、≠ 生产准入、≠ 切生产默认、≠ 合并/发版；E4 v2 结果仍需作者外独立复审。
- 本单不改产品代码、不重打候选 APK、不改 `versionCode/versionName`、不改 `libzd_proot.so` / `ProotBinaries.kt PINNED` / `libzd_sv*`、保持生产默认 `ENGINE_LEGACY`。发现产品 bug → 停止 E4 并另立修复单，不在本单边测边改。
- 不 push / 不 merge / 不打 tag / 不冻结 / 不发版。
- 基线（2026-12-31 16:2X `git fetch` 后实测）：`origin/main = 0435f0968c46a895be4bbe637135ca269412e392`；`proto/zd-sv = 4924734ea839f4bf3537fcb586a603f49b1c83f9`；冻结 tag `accept/20261228/zd-sv-contract^{} = d5e7ffc61f38f2e9203e6618d4d31fc556782383`（均未动）；E4 v2 分支 `feat/zd-vseat-e4-ab-v2-20261231` 从 `f6db70e06bbb011a641875edb3f9d8a71f3c2855` 新建，工作树 `wt-zd-vseat-e4-ab-v2`。

## 1. 两臂与产物（开工时逐一重核；与 v1 一致）

| 项 | A（生产臂） | B（候选臂） |
|---|---|---|
| 包名 | `com.example.zhengdao.term` | `com.example.zhengdao.term.vseatqa` |
| 版本 | versionCode 28 / versionName 0.2.7（设备已装，不卸载、不清数据、不改版本） | versionCode 28 / versionName 0.2.7-qa（本单 `adb install`） |
| APK | 设备已装（`pm path` 现场记录） | `wt-zd-vseat-e4-prep/app/build/outputs/apk/vseatqaRel/app-vseatqaRel.apk`，11,604,248 B，SHA-256 `c47e6d7bbafbd2a7d57f006937f000bb9083d3e2da97ed62eef42090381f1199`（本单实测一致） |
| 包内指纹 | — | `libzd_jni.so` 14,063,864 B `4744dd2ea4e00f1929b89559ba586bdd8df5701e246ef16451fa27e6821dfca9`；`libzd_sv.so` 133,312 B `f66a21dcd70ded9189de47a4d71c4897b7846f60967bd338f96603bcd59e8f9c`；`libzd_sv_launch.so` 6,496 B `3cfd74ade24d24f674eafe8980ead8c494251726526c61f547f812622e4edf4a`；无 `libzd_proot.so`、无 PTY 库（Python zipfile 实测一致） |
| 引擎 | proot + 内核 PTY（ENGINE_LEGACY） | 零 PTY 虚席（libzd_sv / libzd_sv_launch） |
| 启动组件（两臂启动器 Activity 均为 `com.example.zhengdao.term.MainActivity` 类） | `com.example.zhengdao.term/com.example.zhengdao.term.MainActivity` | `com.example.zhengdao.term.vseatqa/com.example.zhengdao.term.MainActivity` |

- 设备：荣耀 PGT-AN10（Android 17），SN `AD3J023824001723`。**所有正式样本（功能与性能）必须同设备、同日（2026-12-31）完成**；设备离线 → BLOCKED/NOT_RUN，不用模拟或旧数据顶替。
- rootfs：两臂同源同版——`/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`，201,999,860 B，SHA-256 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（设备上实测一致）。A 已装 13.8；B 首装走 App UI 从同一归档安装。
- 若候选/包/rootfs/设备任一与上表不符 → 停止，不得以旧哈希名义跑新产物。

## 2. 功能 must-pass 清单（F1–F15，继承 v1；F8 按根因结论修正）

通用取证：宿主 `adb push` 脚本到 `/sdcard/Download/证道/e4abv2/scripts/`（guest 侧对应 `/workspace/e4abv2/scripts/`，输出写 `/workspace/e4abv2/out/`），宿主 `adb shell cat` 取回；UI 操作用 `adb shell input` + 截屏（截屏由作者查看判定并入库 `docs/e4-ab-v2-20261231/fn/`）。**全部驱动脚本随分支入库 `docs/e4-ab-v2-20261231/scripts/`**（v1 的教训：设备侧脚本已删无法复盘）。

已知支持面限制（**B 预期内，记 LIMITED，不算 PASS 也不算 FAIL**，与 E4-PREP §2.3 / v1 一致）：L1 `top`/procps（guest /proc 为宿主 passthrough）；L2 `/dev/pts` 目录遍历 EACCES；L3 `realpath /sdcard`；L4 `id` 补充组为宿主补充组；L5 `uname` 显示宿主内核；L6 真实 agent CLI 无 → NOT_RUN。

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
| **F8** | **剪贴板复制回环（v2 修正版）** | **见 §2.1，A、B 两臂都必须真跑**；B 侧 F8 不通过 = E4 FAIL | A 同新测法真跑 |
| F9 | Home 返回/会话重开 | Home 键返回桌面 → 重新 `am start` → 回到终端，提示符在（会话恢复） | 同 |
| F10 | 退出/重开 | `exit` → 会话结束/终端关闭（以实测为准）→ 重开 → 新会话提示符 | 同 |
| F11 | 强停重开+后台清理 | guest `sleep 300 &` 记 PID → force-stop → 重开 → 新会话 `/proc/<pid>` 不存在（进程组被清理） | 同 |
| F12 | Ctrl-C/EOF/退出码/作业控制 | ① `sleep 60` + ^C → 回提示符；② `cat >/dev/null` + Ctrl-D → 退出；③ `sh -c 'exit 42'; echo $?` = 42；④ `sleep 100 &` → `kill %1` → `wait` 得 143 | 同 |
| F13 | 全屏 TUI | `less /etc/os-release` 全屏反白、`q` 干净退出；rootfs python3 curses 画 box 成功 | 同 |
| F14 | 大输出完整性/背压 | `seq 1 100000 \| tee big_tee.txt \| cat`；PASS = 行数 100000、SHA-256 与宿主本地 `seq 1 100000` 参考值一致、无截断；完成后终端可继续输入 | 同 |
| F15 | 无回退/进程面 | B：设备 `ps -A` 无 proot 进程、无以 `/system/bin/sh` 为会话主体的进程；B 会话进程为 `libzd_sv_launch.so` 链；guest `ps` 只见 seat 内进程 | A：设备 `ps -A` 可见 proot（D2） |

### 2.1 F8 剪贴板复制回环 —— v2 修正判据（依据 F8 根因排查 3172efc）

1. **有效路径只认两条**（App 自己的剪贴板入口）：
   - 路径①：选区操作条「复制」→ 选区操作条「粘贴」（主判据路径，A/B 两臂都跑）；
   - 路径②：标题栏「复制」（整屏）→ 选区操作条「粘贴」（A/B 两臂都跑的补充路径）。
   - **Ctrl+V 从 must-pass 判据移除**：按终端语义发字面 `^V`（quoted-insert）是设计行为（xterm/Termux 同类），只作为产品 UX 观察项记录，不判 FAIL；除非另行改产品。
2. **复制步骤硬证据（缺一 = 本步无效、重来，不得带着空剪贴板进入粘贴判据）**：
   - 点「复制」后 ~2 秒内截屏出现 Toast「**已复制 N 个字符**」（或整屏复制「已复制屏幕内容(N 字)」）；
   - 且/或 logcat 出现 `setPrimaryClip callingPackage=<本臂包名>`（优先两者都有；两臂各自包名）。
3. **粘贴判据**：点「粘贴」后截屏出现「正在粘贴 N 个字符…」Toast 且命令行出现粘贴内容 → 回车后**实际产生第二次 `CLIP_F8_CHECK` 输出**（路径①目标文本为 `CLIP_F8_CHECK`；路径②粘贴整屏文本，以「命令行出现粘贴文本 + 回车后被执行」为准）。
4. **点击坐标不得沿用旧会话固定坐标**：每次长按/复制/粘贴前按**当前截屏**确认选区条实际位置与按钮坐标，坐标记入 `fn/actions.log`；长按目标必须落在**非空输出行**上（选区塌缩时 `copySelection()` 静默返回 false，无 Toast）。
5. **F8 必须在 A、B 两臂都真跑**（v1 的 B 臂 F8 为 NOT_RUN）；两臂各留存：复制 Toast 截屏、粘贴 Toast/命令行截屏、回车后第二次输出截屏、logcat 原始输出。

判定：**F1–F15 在 B 侧全部 PASS（LIMITED 项除外）才满足 E4 功能线**；A 侧对照项若 FAIL → 先怀疑测法，停下复核，不得把 A 的失败当 B 的结果。

## 3. 性能指标与观测方法（端到端冷启动 → 首个可用提示符）

### 3.1 主指标（与 v1 的根本区别）

- v1 主指标 `TotalTime + T_nav` **作废**：它漏掉「清屏/启动到终端页首帧」整段（v1 R1_B 15.53s 被排除、报告未解释），且 v1 帧检测把灰色文本误计为 salmon（`R>180 & 90<G<200 & 90<B<200` 命中灰色 181–199），实际在终端页首帧即触发，T_nav≈0。v2 **不再使用 v1 指标，也不使用 v1 检测脚本**。
- v2 主指标 **E2E**：**App 启动后的首个可见就绪帧 → 首个可用提示符首帧**的端到端墙钟（视频 pts 时间轴，帧号/30 = 秒），把「启动 + 点击导航到终端页 + 会话建立 + 提示符出现」全部计入。
- 两臂统一流程（`scripts/e4v2_perf.py`，每样本 ~18s）：
  1. `input keyevent 3`（HOME 回桌面，使录像起点恒为桌面，避免上一臂界面残留）；
  2. `am force-stop <pkg>`；sleep 3.0（冷置）；
  3. 设备侧 `screenrecord --time-limit 15 --bit-rate 4000000 /sdcard/e4v2_<tag>.mp4`（后台）；
  4. sleep 2.0（录屏预热）；
  5. 同一条设备侧 shell：`am start -W -n <component>; sleep 1.0; input tap 656 1563`（「打开终端」按钮中心，uiautomator bounds `[56,1479][1256,1647]`）；`am start -W` 原始输出完整落盘；tap 固定 1.0s 延迟两臂一致；
  6. sleep 4.5 后采集 `dumpsys meminfo <pkg>`、`dumpsys battery`、`dumpsys thermalservice`（battery/CPU 摘要）、亮度/亮度模式、当前焦点、WiFi 状态；
  7. 等录屏自然结束（15s），`adb pull` 回宿主并删除设备侧文件；录像 SHA-256 入库。

### 3.2 帧检测冻结参数（`scripts/e4v2_detect.py`；两臂统一 ROI；试点两臂均已检出）

视频按 `fps=30` 抽帧，分辨率 33.3ms；坐标基于 1312×2848 原图（ROI x 限 30–1280，排除终端页左右白边条）：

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
- `app_ready` = 首个 `lightbg>=0.85 且 darkbar>=0.50` 的帧 = **App 主界面就绪帧**（冷启动入场动画结束、「打开终端」按钮可点；两臂同一 UI/动画，系统偏移一致）；
- `terminal_first` = `app_ready` 之后首个 `dark>=0.50` 帧（终端页首帧）；
- `prompt_first` = `app_ready` 之后首个 `dark>=0.50 且 settled>=0.90 且（salmon>=300 或（wtop>=300 且 wbelow<=100））` 的帧 = **首个可用提示符首帧**。A 臂提示符为 salmon 色（`root@zhengdao:~#`），B 臂提示符为白色（`root@localhost:~#`）；白色分支附加 `settled` 与 `wbelow<=100`，用于排除 A 臂提示符前的白色提示行（`[提示]/[网络]`，试点 A 实测 `salmon=0`、`wbelow≈14k`，不触发）；
- **主指标 `E2E_s = (prompt_first - app_ready) / 30`**；次要描述 `T_nav_s = (prompt_first - terminal_first)/30`。
- ROI 覆盖 A 提示符（y≈628–666）与 B 提示符（y≈355–415），不会漏 B 提示符位置。

### 3.3 试点/先导验证（不计入正式统计；`docs/e4-ab-v2-20261231/pilot/`）

| 试点 | app_ready | terminal_first | prompt_first | E2E_s | 说明 |
|---|---|---|---|---|---|
| pilotA2（A） | 68 (2.267s) | 97 (3.233s) | 106 (3.533s) | 1.2667 | 提示符 salmon 检出，帧图核验为 `root@zhengdao:~#` |
| pilotB2（B） | 72 (2.400s) | 100 (3.333s) | 109 (3.633s) | 1.2333 | 提示符白色检出，帧图核验为 `root@localhost:~#` |

试点暴露并已修正的检测缺陷（记录备查）：① 起始锚点最初用「绿色 logo+浅底」会在桌面图标/转场帧误触发 → 改为 `lightbg+darkbar` 主界面签名；② B 提示符为白色，原 salmon 判据漏检 → 增白色分支；③ 终端页左右白边条被计入白字 → ROI x 限 30–1280；④ 未回桌面时上一臂主界面残留会污染起始锚点 → 流程加 HOME。试点数据不纳入正式统计；正式参数以 §3.2 冻结为准。

### 3.4 次要指标（只做描述统计，不事后加判据）

- `am start -W` 的 `TotalTime`/`LaunchState`（原始输出入库）。
- 提示符后约 5 秒 `dumpsys meminfo <pkg>` 的 TOTAL PSS（KB，原始输出入库）。
- 电量/温度/亮度/焦点/浮窗状态（每样本 `*_env.txt`）。

### 3.5 样本量与顺序

- **5 个配对轮次，每臂 5 次**；顺序预写定并平衡：**R1=AB, R2=BA, R3=AB, R4=BA, R5=AB**。
- 每轮记录环境；轮内 A/B 间隔 ≥15 秒；轮间冷却 ≥45 秒；全部正式样本于 2026-12-31 同日完成。

### 3.6 通过线（看正式数据前写死）

- 配对差 `d_i = B_i − A_i`（i=1..5，E2E_s），取中位数。
- **通过线：median(d_i) ≤ max(10% × median(A_i), 0.300s)**。
- 依据：30fps 抽帧量化噪声 ≈ 33ms/边界 × 2 ≈ 66ms；300ms ≈ 4.5× 噪声底，覆盖会话建立期 IO 抖动；10% 相对界兜底更大基数场景。试点 A≈1.27s 下 10%≈0.127s，绝对界 300ms 生效（对应「B 相对 A 慢 0.3s 以内视为非劣」）；功能线（F1–F15）才是主要门槛。不得看完正式数据再改阈值。

## 4. 环境控制与排除规则

- 同一设备、同日；电量全程插电充电（当前 AC powered / 100%）；屏幕亮度、自动亮度、旋转、浮窗视频窗（`com.phoenix.read`）**保持现状不修改**，每样本记录为环境常量（亮度值/模式、焦点、WiFi 状态）；每轮截屏/录像确认浮窗状态一致（浮窗位于屏幕底部 y>1700，不进入任何检测 ROI）。
- 正式采样期间不安装/更新其他 App、不换 rootfs、不重启设备、不改任何系统设置。
- 技术性排除（仅限）：App 崩溃、adb 断连、录屏文件损坏（无法解码/moov 缺失）、15 秒录制窗内提示符未出现（该样本记无效并保留数据与原因）、`am start` 非 COLD/启动失败。**性能慢本身不得当异常删除。**
- 排除与补跑（原因、次数、重跑前后样本号）全部登记报告「排除与偏差」节；不静默重跑。

## 5. 执行顺序与冻结前已完成事项

- 冻结前已完成（仅 SETUP 与先导，不计正式样本）：B `adb install` 并装确认；B 首启 UI 授权（所有文件访问）→ 从缓存归档安装 Debian 13.8 → 进入终端（证据 `fn/bsetup1..6.png`，guest `cat /etc/debian_version` = 13.8）；A/B 各一次先导录像（`pilot/`，§3.3）。**未开始任何正式功能/性能样本**。正式阶段 F2 复核：包版本/并装状态、guest `debian_version`、终端提示符。
- 冻结后按序执行：
2. 功能 must-pass：A 对照与 B 全项（§2，含 F8 两臂新测法，§2.1）；证据落盘 `docs/e4-ab-v2-20261231/fn/`。
3. 性能 5 配对轮（§3）：`scripts/e4v2_perf.py round <r> <order> <outdir>`；逐段 `scripts/e4v2_detect.py` 得检测 JSON。
4. 设备收尾：卸载 QA 包、删除作者测试目录 `/sdcard/Download/证道/e4abv2` 与设备侧临时文件、确认生产 0.2.7 与用户数据保留、无 QA/zd_sv 残留进程，出清理回执。
5. 报告 `docs/ZD-VSEAT-E4-AB-V2-20261231.md`（首行结论 + commit/SHA/行数回填 + 全部原始证据）。

## 6. 判定规则

- 功能线：F1–F15 在 B 侧全部 PASS（LIMITED 不计；F8 按 §2.1）。
- 性能线：主指标配对差中位数 `median(B−A) ≤ max(10%×median(A), 300ms)`。
- 两条全满足 = E4 v2 达到预注册标准（`DONE`）；功能线全过但性能未达 = `PARTIAL`；功能线任一 FAIL = `FAIL`；设备/外部条件阻塞致无法完成 = `BLOCKED`。
- 次要指标只报描述统计，不参与判定。不得用「总体看起来可以」改判。
- 任何采样后分析层修正须先写 amendment（新 commit + 时间戳）、两臂统一、保留原始结果；不涉采样层的 ROI/检测缺陷可登记修正，但不得改变指标语义或事后改阈值。

## 7. 偏差与追加

- 任何协议变更须先停止执行、写 amendment（新 commit + 时间戳），说明「未看相关正式结果前」修改的原因；不得静默改协议、改候选、改阈值。
- 先导/试点数据（§3.3）仅用于方法可行性与参数标定，**不纳入正式统计**。

## 8. 冻结声明

本文件提交（git commit）后即冻结。正式采样开始时间、预注册 commit hash、设备与两臂哈希在结果报告首部回执中引用。
