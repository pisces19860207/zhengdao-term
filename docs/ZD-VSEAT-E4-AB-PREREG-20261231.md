# 证道终端虚席 E4 A/B 预注册（冻结版，2026-12-31）

状态：FROZEN（本文件在正式 E4 采样开始前提交；commit hash 与提交时间见交付回执，先于任何正式样本）

## 0. 问题与边界

- 问题：B（虚席 vseat R8 QA 包）相对 A（生产 proot + 内核 PTY）的**端到端功能与性能是否达到本预注册标准**。
- 边界：E4 A/B 通过 ≠ 完整替代 proot/内核 PTY、≠ 生产准入、≠ 切生产默认、≠ 合并/发版。生产默认 `ENGINE_LEGACY`、`libzd_proot.so`、`ProotBinaries.kt PINNED`、versionCode/versionName 一律不动。
- 本单不改 Kotlin/Rust/构建脚本；E4 中发现代码 bug → 停止 E4、记录证据、另立修复单，候选修复后须重新预注册再跑。
- 不 push / 不 merge / 不打 tag / 不发版。

## 1. 两臂与产物（使用前已核对，2026-12-31）

| 项 | A（生产臂） | B（候选臂） |
|---|---|---|
| 包名 | `com.example.zhengdao.term` | `com.example.zhengdao.term.vseatqa` |
| 版本 | versionCode 28 / versionName 0.2.7（已装，实测 dumpsys 一致） | versionCode 28 / versionName 0.2.7-qa（本单安装） |
| APK | 设备已装（`pm path` 现场记录），不卸载、不清数据、不改版本 | `wt-zd-vseat-e4-prep/app/build/outputs/apk/vseatqaRel/app-vseatqaRel.apk`，11,604,248 B，SHA-256 `c47e6d7bbafbd2a7d57f006937f000bb9083d3e2da97ed62eef42090381f1199`（实测一致） |
| 引擎 | proot + 内核 PTY（ENGINE_LEGACY） | 零 PTY 虚席（libzd_sv / libzd_sv_launch） |
| 包内指纹 | — | `libzd_jni.so` 14,063,864 B `4744dd2ea4e00f1929b89559ba586bdd8df5701e246ef16451fa27e6821dfca9`；`libzd_sv.so` 133,312 B `f66a21dcd70ded9189de47a4d71c4897b7846f60967bd338f96603bcd59e8f9c`；`libzd_sv_launch.so` 6,496 B `3cfd74ade24d24f674eafe8980ead8c494251726526c61f547f812622e4edf4a`；无 `libzd_proot.so`、无 PTY 库（Python zipfile 实测一致） |
| 不可用包 | — | debug 包 42,032,338 B / `69459c3e…` **只作功能取证，不得用于性能/首启主指标** |

- 设备：AD3J023824001723（荣耀 PGT-AN10，Android 17）。**所有正式样本（功能与性能）必须同设备、同日（2026-12-31）完成**；设备离线 → BLOCKED/NOT_RUN，不得用模拟或旧数据顶替。
- rootfs：两臂同源同版——缓存归档 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`，201,999,860 B，SHA-256 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（设备上实测）。A 已装 13.8（终端标题栏实测「证道 - Debian 13.8」；正式采样时在 guest 内 `cat /etc/debian_version` 复核记录）；B 首装走 App UI 从同一归档安装，安装后同样记录 guest `/etc/debian_version` 与必要包基线。**若 A 的 guest 实际版本 ≠ 13.8 → 按偏差处理（§7），不得静默继续。**
- A 的生产用户数据不动；A 保持已安装状态，不清数据、不卸载、不改版本。

## 2. 功能 must-pass 清单（逐项 PASS/FAIL 判定）

通用取证方式：宿主机 `adb push` 测试脚本到 `/workspace/e4ab/`（guest `/workspace` ↔ 宿主 `/sdcard/Download/证道/`，已实测打通）；guest 内 `sh /workspace/e4ab/<case>.sh` 把结果写到 `/workspace/e4ab/out/`，宿主 `adb shell cat` 取回。UI 操作用 `adb shell input tap/text/keyevent` + 截屏（截屏由 AI 查看判定并在报告中登记）。每项证据落盘 `docs/e4-ab-20261231/`。

已知支持面限制（**B 预期内，记 LIMITED，不算 PASS 也不算 FAIL**，与 E4-PREP §2.3 一致）：
- L1 `top`/procps（guest /proc 为宿主 passthrough，读不到 Linux 语义 /proc/stat 与 per-pid 视图）
- L2 `/dev/pts` 目录遍历 EACCES（宿主 bind 权限；不影响 ttyname）
- L3 `realpath /sdcard` 报 No such file（别名软链；内容读写等价）
- L4 `id` 补充组为 Android 宿主补充组
- L5 `uname` 显示宿主内核（用户态虚拟化现状）
- L6 真实 agent CLI：rootfs 与 App 均无 → NOT_RUN，不冒充

预期差异（A/B 允许不同，预注册写死判据不看数值相同）：
- D1 tty 身份判据 = **自洽**：`ttyname(0)` 非 NULL 且与 `tty` 输出一致；`fstat(0)` 的 `st_dev/st_ino/st_rdev` 与 `stat("/dev/pts/N")` 一致；`[ -t 0 ] && [ -t 1 ] && [ -t 2 ]` 为真。不要求 A（真实 dev）与 B（虚拟 dev=5a ino=1）的数值相同。
- D2 进程面：A 会话期设备 `ps -A` 可见 proot 进程；B 可见 `libzd_sv_launch.so /bin/bash`、无 proot。
- D3 提示符主机名允许不同（A 实测 `root@zhengdao`，B 预期 `root@localhost`）。

| # | 项 | PASS 判定（B 侧） | A 对照 |
|---|---|---|---|
| F1 | 并装与版本 | A `versionCode=28 / 0.2.7` 未被改（dumpsys）；B 安装成功且两包并装共存 | F1 即 A 侧 |
| F2 | 安装 Debian 13.8 | B 从真实 App UI 启动 → 授权检查 → 从缓存归档完成安装（UI 显示已完成）→ 进入终端出现提示符；guest `cat /etc/debian_version` = 13.x 且与 A 一致 | A guest 同命令记录 |
| F3 | 真实 tty 身份 | 按 D1 自洽判据：`tty`/`ttyname(0)`/`fstat vs stat`/`[ -t 0 1 2 ]`/`stty size` 有行列输出/`/dev/tty` 可 O_RDWR 打开；stdin/stdout/stderr 均为 seat（python 探针记录三个 fd 的身份） | 同脚本在 A 跑，自洽即 PASS |
| F4 | 主 pane 与 split | 绿点分屏 → 双 pane 各自独立提示符（截屏）；黄点收起恢复单 pane | A 同操作 |
| F5 | resize | 初始 `stty size` 记录 → 分屏/收起后 `stty size` 变化合理（行列改变）；python 探针 `ioctl(TIOCGWINSZ)` 记录 `ws_row/col/xpixel/ypixel` 两次对比 | A 同操作 |
| F6 | cwd | `pwd` 输出合理（~）；`cd /workspace && pwd` 成功且两侧同一宿主目录语义 | 同 |
| F7 | IME 输入 | tap 输入行聚焦 → IME 弹出 → 点按键盘输入 `id` → 回车 → guest 输出含 `uid=0`（截屏） | 同 |
| F8 | 剪贴板复制 | 运行 `echo CLIP_E4AB_12345` → 长按选中该文本 → 复制 → 长按输入行粘贴 → 回车 → 输出含第二次 `CLIP_E4AB_12345`（截屏全程） | 同 |
| F9 | Home 返回/会话重开 | Home 键返回桌面 → 重新 am start → 回到终端，提示符在（会话恢复） | 同 |
| F10 | 退出/重开 | `exit` → 会话结束/终端关闭（App 行为以实测为准）→ 重开 → 新会话提示符 | 同 |
| F11 | 强停重开+后台清理 | guest `sleep 300 &` 记 PID → force-stop → 重开 → 新会话 `ps -ef` 无该 PID（进程组被清理） | 同 |
| F12 | Ctrl-C/EOF/退出码/作业控制 | ① `sleep 60` + ^C 工具栏键 → 回提示符；② `cat >/dev/null` + Ctrl-D → 退出；③ `sh -c 'exit 42'; echo $?` = 42；④ `sleep 100 &` → `jobs` → `kill %1` → `wait` 得 143 | 同 |
| F13 | 全屏 TUI | `less /etc/os-release` 全屏反白、`q` 干净退出；rootfs python3 curses 画 box 成功 | 同 |
| F14 | 大输出完整性/背压 | `sh /workspace/e4ab/bigout.sh`：`seq 1 100000` tee 到 `/workspace/e4ab/out/big.txt` 同时经 stdout 由终端消费；PASS = big.txt 行数 100000、SHA-256 与宿主本地 `seq 1 100000` 参考值一致、无截断；完成后终端可继续输入（背压不卡死） | 同 |
| F15 | 无回退/进程面 | B：设备 `ps -A` 无 proot 进程、无以 `/system/bin/sh` 为会话主体的进程；B 会话进程为 `libzd_sv_launch.so` 链；guest `ps` 只见 seat 内进程 | A：设备 `ps -A` 可见 proot（D2） |

判定：**F1–F15 在 B 侧全部 PASS（LIMITED 项除外）才满足 E4 功能线**；任一 FAIL = E4 FAIL 或 PARTIAL（视 §6 总判定规则）。A 侧对照项若 FAIL → 先怀疑测法，停下复核，不得把 A 的失败当 B 的结果。

## 3. 性能指标与观测方法（无手工掐表）

### 3.1 主指标：冷启动到首个可用提示符

定义（复现步骤，两臂完全同流程）：
1. `adb shell am force-stop <pkg>`；sleep 3（冷置）。
2. `adb shell am start -W -n <pkg>/.MainActivity` → 记录 `TotalTime`（ms）与 `LaunchState`。
3. `adb shell "sleep 2; input tap 656 1563"`（「打开终端」按钮，uiautomator 实测 bounds [566,1534][746,1593] 中心；tap 在 am start 后固定 2 秒发出，宿主 tap 延迟不进指标）。
4. 观测终点 = 终端页出现**首个可用提示符**。

计时方法（试点已验证，30fps 抽帧、分辨率 33ms）：
- `adb shell screenrecord --time-limit 30 /sdcard/e4ab_R<r>_<arm>.mp4` 于步骤 1 前启动（后台任务）。
- 抽帧后用检测脚本（e4_detect.py，逻辑冻结于本预注册）：先定位「强停清屏帧」（终端区黑像素占比 ≥50% → <50% 的第一帧），其后第一帧「终端区黑占比 ≥50%」= **终端页首帧**；其后第一帧「终端区黑占比 ≥50% 且 ROI(y400-800) salmon(R>180,90<G<200,90<B<200) 像素 ≥500」= **提示符首帧**。
- **T_nav = pts(提示符首帧) − pts(终端页首帧)**（视频内部差值，pts 与墙钟同基准，VFR 静止期不写帧但 pts 保留墙时间隔）。
- **主指标 = TotalTime(ms)/1000 + T_nav(秒)**，单位秒，保留 3 位小数。
- 试点量级（不纳入正式统计）：A 臂 TotalTime 202ms、T_nav ≈ 0.2s。若落地态直接恢复终端页（试点 13:31 观测过一次），则无 tap，终端页首帧即锚点，流程不变。

### 3.2 次要指标（只做描述统计，不事后加判据）

- am start -W `TotalTime`（App 冷启动，ms）单独记录。
- 资源指标：提示符出现后约 5 秒记录 `dumpsys meminfo <pkg>` 的 TOTAL PSS（KB）；设备 `ps -A` 中该臂会话进程的 RSS（若系统返回）。至少记录 PSS 一项。

### 3.3 样本量与顺序

- **5 个配对轮次，每臂 5 次**；轮内顺序预写定并平衡：**R1=AB, R2=BA, R3=AB, R4=BA, R5=AB**。
- 每轮开始记录环境（`dumpsys battery`、`dumpsys thermalservice` 摘要、时间戳）；轮内 A/B 间隔 ≥15 秒；轮间冷却 ≥45 秒。
- 所有正式样本于 2026-12-31 同日完成。

### 3.4 通过线（看正式数据前写死）

- **主指标配对差 d_i = B_i − A_i（i=1..5），取配对差的中位数。通过线：中位数 ≤ max(10% × A 臂中位数, 300ms)（取较宽者）。**
- 依据：30fps 抽帧量化噪声 ≈ 33ms/边界 × 2 ≈ 66ms；300ms ≈ 4.5× 噪声底，覆盖会话建立期 IO 抖动；10% 相对界兜底更大基数场景。试点值（A≈0.4s 设备侧）下绝对界 300ms 生效——对应「B 相对 A 慢半秒以内视为非劣」，功能线（F1–F15）才是主要门槛。
- 不得看完正式数据再定/改阈值。

## 4. 环境控制与排除规则

- 同一设备、同日；屏幕亮度固定、关闭自动亮度/自动旋转（若原本开启）；电量全程插电充电并每轮记录 `dumpsys battery`；温度每轮记录（`dumpsys thermalservice` 摘要）。
- 用户悬浮小窗视频（com.phoenix.read）**保持现状不关闭**（用户内容），作为环境常量登记；其位于屏幕底部，不进入检测 ROI。每轮截屏确认其状态一致。
- 网络保持现状（WiFi）；正式采样期间不安装/更新任何 App、不换 rootfs、不重启设备。
- 技术性排除（仅限）：App 崩溃、adb 断连、录屏文件损坏、提示符 30 秒录制窗内未出现（此时该轮记 FAIL/无效并保留数据与原因，是否补跑必须登记原因，不得静默重跑）。**性能慢本身不得当异常删除。**
- 排除/补跑全部记入报告「排除与偏差」节。

## 5. 执行顺序（预注册 commit 之后）

1. 安装 B（`adb install` vseatqaRel APK）→ 并装确认 → B 首启 UI 安装 Debian 13.8（缓存归档）→ 进入终端冒烟（SETUP，不计入正式样本）。
2. 功能 must-pass：A 对照与 B 全项（§2），证据落盘 `docs/e4-ab-20261231/`。
3. 性能 5 配对轮（§3）。
4. 设备收尾：卸载 QA 包（两层包名相同，按实际已装者）、删除 `/workspace/e4ab` 等作者测试文件、确认无 QA/proot/zd_sv 残留进程、生产 0.2.7 与用户数据保留，出清理回执。
5. 报告 `docs/ZD-VSEAT-E4-AB-20261231.md`。

## 6. 判定规则

- 功能线：F1–F15 B 侧全 PASS（LIMITED 不计）。
- 性能线：主指标配对中位数 B−A ≤ max(10%×A 中位数, 300ms)。
- 两条全满足 = E4 达到预注册标准（DONE）；功能线全过但性能未达 = PARTIAL；功能线任一 FAIL = FAIL。
- 次要指标只报描述统计，不参与判定。
- 不得用「总体看起来可以」改判。

## 7. 偏差与追加

- 任何协议变更须先停止执行、写 amendment（新 commit + 时间戳）、说明「未看相关正式结果前」修改的原因；不得静默改协议、改候选、改阈值。
- 先导/试点数据（本预注册 §3.1 试点值、2026-12-31 13:31–13:53 的四轮试点）仅用于方法可行性与阈值设定，**不纳入正式统计**。

## 8. 冻结声明

本文件提交（git commit）后即冻结。正式采样开始时间、预注册 commit hash、设备与两臂哈希在结果报告首部回执中引用。
