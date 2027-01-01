# 证道终端虚席 E4 A/B v4 预注册（冻结版，2027-01-01）

状态：FROZEN（本文件与随附冻结脚本在 E4 v4 任何正式样本采集开始前单独 commit；commit hash、提交时间、文件 SHA-256 与行数见结果报告首部回执）

## 0. 问题、边界与与 v1/v2/v3 的关系

- 问题：**生产默认已切 Rust vseat 的 release 生产候选 B** 相对 **既有生产 0.2.7（legacy proot + 内核 PTY）A** 的端到端功能与性能是否达到本预注册标准。
- 本单是 E4 v4：**新协议、新预注册、新预飞、新采样、新报告**。E4 v1（FAIL）、v2、v3（QA debug 候选 `9555be72…e1de3`，独立复审 PASS）只读，**不继承其旧数据/旧截图/旧结论/旧 APK**；v1 FAIL 不改判，v3 结论不自动贴到生产候选。
- **v3 → v4 的关键差异（明示，不隐藏）**：
  1. **DUT（B 臂）更换**：v3 的 B 是 M6a 冻结 QA debug 候选（`com.example.zhengdao.term.vseatqa`、`VSEAT_QA=true` 测试开关）；v4 的 B 是 M6c release 生产候选（`com.example.zhengdao.term`、`VSEAT_PROD=true`、release 签名、生产默认走 Rust vseat，不依赖 QA 包/QA 测试开关）。
  2. **A/B 关系更换**：v3 两臂包名不同可并装；v4 两臂**同包名、同 versionCode、同 versionName、同 release 签名**，**不能同时安装**，改用**同一安装槽 A/B 交替 `adb install -r` 覆盖**（§1）。
  3. **F1 重定义**：不沿用 v3 的并装 F1，改为「同包同版本同签名 A/B 可互相 `install -r` 覆盖、应用数据/rootfs 保留、每臂安装身份可核验」（§2 F1）。
  4. **F2–F15 / 性能判据/检测器/阈值**沿用 v2 冻结口径（不擅自改阈值/指标语义）。
- 边界：E4 v4 达到预注册标准 ≠ 生产准入、≠ 合并 main、≠ 正式切默认、≠ 发版；仍需作者外独立复审与用户明确批准。本单不改候选 APK/源码/默认/版本，不重打 A/B，不合并/发布/打 tag/冻结/发版，不删文件，不碰 `_zd-private`。
- 基线（开工实测，未动）：`main = a7e99299a6f271711e0e21faa8defad78c5cf2ec`；M6c HEAD `b489544287c55aa78daccddf2dce18f907760a9d`；新分支 `feat/zd-vseat-e4-ab-v4-20270101` / 工作树 `wt-zd-vseat-e4-ab-v4` 从 M6c HEAD `b489544` 新建。

## 1. 两臂与交替安装方案（重点）

| 项 | A（生产基线，旧生产 0.2.7 release） | B（M6c 生产默认 Rust vseat release 候选） |
|---|---|---|
| 包名 / 版本 | `com.example.zhengdao.term` / 28 / 0.2.7 | `com.example.zhengdao.term` / 28 / 0.2.7 |
| 来源 | 由 `main @ a7e99299a6f271711e0e21faa8defad78c5cf2ec` 用 `:app:assembleRelease --offline --max-workers=2 --no-build-cache` + 既有 release 签名重建（设备无旧 A APK 归档）；构建树 `wt-zd-vseat-e4-ab-v4-armA`（detached HEAD，只读复用） | M6c `b489544` 构建的 `app/build/outputs/apk/release/app-release.apk`（`wt-zd-vseat-rustify-cutover`，只读复用） |
| APK 字节 / SHA-256 | **11,802,181 B / `41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8`** | **12,001,051 B / `25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe`** |
| 签名 | release `CN=Zhengdao, O=Zhengdao, C=CN`，证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`（RSA 4096，v2 scheme） | 同一证书 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`（v2 scheme） |
| 包内库 | `libzd_jni.so` 13,934,368 B / `66714b1e32d404a1401caac5169f44c7da48d0779c3b12fc6033b0e501bd69d3`；`libzd_proot.so` 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`；无 `libzd_sv_launch.so`、无 `libzd_sv.so`（82 entries） | `libzd_sv_launch.so` 196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`；`libzd_jni.so` 14,225,448 B / `5d03c795723627940ba69dda7eae4cfe55d3960a55f2a6ef0c8a26bbf06a84da`；`libzd_proot.so` 785,960 B / `c6571196…`；无 `libzd_sv.so`、C oracle 0（83 entries） |
| 引擎 | 生产 legacy proot + 内核 PTY（`ENGINE_LEGACY`） | 生产默认 Rust vseat（`VSEAT_PROD=true`，`ENGINE_VSEAT`，no_std 静态内嵌 `libzd_sv_launch.so`，`ZD_ENGINE_IMPL=rust-m5`） |

- **同一安装槽交替安装**：由于 A/B 同 `applicationId`，不能并装。正式流程为：仅在需要切换臂时执行 `adb install -r <对应 APK>`（同签名同版本覆盖安装）；每次切换后记录：`pm path com.example.zhengdao.term`、安装后 base.apk 的 SHA-256（`adb shell sha256sum <pm path>` 或 `adb pull` 后计算）、`dumpsys package` versionCode/versionName、APK 源文件 SHA-256 与 `apksigner` 证书指纹、`/data/data/com.example.zhengdao.term/files/rootfs/.zhengdao-rootfs-ok` 存在性与 `cat /etc/debian_version`。**必须证明切换后数据/rootfs 保留**（不清数据、不重装）。
- **rootfs**：原件 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`，201,999,860 B / SHA-256 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（现场实测）。先在 A 上通过真实 App UI 完成授权与安装 Debian 13.8（应用数据/rootfs 落在 `com.example.zhengdao.term` filesDir），再 `install -r` 切到 B 验证同一 rootfs 保留且 B 生产默认新链起会话；两臂会话 `cat /etc/debian_version` 均为 13.x（期望 13.8）。
- 若任一 APK 的包名/版本/签名/SHA 与上表不符、A/B 无法 `install -r` 互换、或切换后数据/rootfs 丢失 → 停止正式采样，报告 BLOCKED/FAIL。
- 设备：荣耀 PGT-AN10，Android 17（API 37），SN `AD3J023824001723`，arm64-v8a。开工环境：AC 插电 100%、亮度 15（mode 1）、WiFi enabled、浮窗 `com.phoenix.read` 保持现状（每样本记录其 frame，不修改系统设置）。所有正式样本须同设备、同日（2027-01-01）完成。
- **记录来源**：A/B APK 均只读复用构建产物（不提交 APK 大文件），在报告中记录路径、源 commit、字节、SHA、签名证书。

## 2. 功能 must-pass 清单（F1 重定义；F2–F15 沿用 v2）

通用取证：宿主 `adb push` 脚本到 `/sdcard/Download/证道/e4abv4/scripts/`（guest 侧 `/workspace/e4abv4/scripts/`，输出 `/workspace/e4abv4/out/`），`adb shell cat` 取回；UI 操作 `adb shell input` + 截屏（截屏由作者查看判定并入库 `docs/e4-ab-v4-20270101/fn/`）；全部驱动脚本随分支入库 `docs/e4-ab-v4-20270101/scripts/`。

已知支持面限制（B 预期内，LIMITED，不计 PASS/FAIL，与 v2/v3 一致）：L1 `top`/procps（guest /proc 宿主 passthrough）；L2 `/dev/pts` 遍历 EACCES；L3 `realpath /sdcard`；L4 `id` 补充组为宿主补充组；L5 `uname` 显示宿主内核；L6 真实 agent CLI 无 → NOT_RUN。

预期差异（允许不同，判据不看数值相同）：D1 tty 身份按自洽判（`ttyname(0)` 非 NULL 且与 `tty` 一致；`fstat(0)` 与 `stat("/dev/pts/N")` 一致；`[ -t 0 ]/[ -t 1 ]/[ -t 2 ]` 为真）；D2 进程面（A 可见 proot 链；B 可见 app 子进程 `libzd_sv_launch.so`、无 proot）；D3 提示符主机名/颜色允许不同（A `root@zhengdao` salmon 色，B `root@localhost` 白色）。

| # | 项 | PASS 判定 | A 对照 |
|---|---|---|---|
| **F1** | **同包同版本同签名 A/B 交替 `install -r` 覆盖 + 数据保留 + 身份可核验** | **A/B 两 APK 均为 `com.example.zhengdao.term` 28/0.2.7、同一 release 证书 `b93169f2…c86ec2`；A→B、B→A 至少各一次 `adb install -r` 成功；每次切换后 `pm path` + 安装文件 SHA 与目标臂一致（`41b5ceb8…` / `25ed7c09…`）、versionCode/versionName 不变、rootfs 就绪标记与 `cat /etc/debian_version` = 13.x 保留、用户 rootfs 未被清数据** | F1 即两臂对照 |
| F2 | 安装 Debian 13.8 | B 在继承的 A rootfs 上起终端出现提示符，guest `cat /etc/debian_version` = 13.x 且与 A 一致（首装由 A 真实 UI 完成，证据入库） | A 同命令记录 |
| F3 | 真实 tty 身份 | 按 D1 自洽判据 + `stty size` 行列输出 + `/dev/tty` O_RDWR 可开 + stdin/stdout/stderr 均为 seat + 直挂 `T0_OK/T1_OK/T2_OK` | 同脚本在 A 跑 |
| F4 | 主 pane 与 split | 绿点分屏 → 双 pane 各自独立提示符；黄点收起恢复单 pane | A 同操作 |
| F5 | resize | `stty size`/`TIOCGWINSZ` 初始、分屏、收起三次对比合理 | A 同 |
| F6 | cwd | `pwd` 合理（~）；`cd /workspace && pwd` 成功 | A 同 |
| F7 | IME 输入 | tap 终端聚焦 → IME 弹出（`mInputShown=true`/截屏）→ `input text id` → 回车 → guest 输出含 `uid=0` | A 同 |
| **F8** | **剪贴板复制回环（v2 修正判据）** | **A、B 两臂都真跑两路径**（§2.1）；B 侧 F8 不通过 = E4 FAIL | A 同新测法真跑 |
| F9 | Home 返回/会话重开 | Home → 重新 `am start` → 回到终端提示符在（会话恢复） | A 同 |
| F10 | 退出/重开 | `exit` → 会话结束 → force-stop 重开 → 新会话提示符 | A 同 |
| F11 | 强停重开+后台清理 | guest `sleep 300 &` 记 PID → force-stop → 重开新会话 → `/proc/<pid>` 不存在 | A 同 |
| F12 | Ctrl-C/EOF/退出码/作业控制 | ① `sleep 60` + ^C → 回提示符；② `cat >/dev/null` + Ctrl-D → 退出；③ `sh -c 'exit 42'; echo $?`=42；④ `sleep 100 &` → `kill %1` → `wait`=143 | A 同 |
| F13 | 全屏 TUI | `less /etc/os-release` 全屏、`q` 干净退出；rootfs python3 curses 画 box、`curses_rc=0` | A 同 |
| F14 | 大输出完整性/背压 | `seq 1 100000 \| tee big_tee.txt \| cat` → 100000 行、SHA-256 与宿主 `seq 1 100000`（`b2bc7d3f…590f`）一致、无截断；随后可继续输入 | A 同 |
| F15 | 无回退/进程面 | **B：设备 `ps -A` 无 proot 进程、无 `/system/bin/sh` 会话主体；B 会话进程是 app 子进程 `libzd_sv_launch.so`；guest `/proc/self/maps` 中 `libzd_sv` 映射全部指向 APK 内 `libzd_sv_launch.so`、无 `libzd_sv.so`/C oracle/`LD_PRELOAD`** | A：设备 `ps -A` 可见 `libzd_proot.so` 链（D2） |

### 2.1 F8 剪贴板复制回环 —— v2 修正判据（不擅改）

1. **有效路径只认两条**：路径①选区操作条「复制」→ 选区操作条「粘贴」（主判据，A/B 两臂都跑）；路径②标题栏「复制」（整屏）→ 选区条「粘贴」（A/B 两臂都跑）。Ctrl+V 按终端语义发字面 `^V` 属设计行为，不作 must-pass。
2. **复制步骤硬证据（缺一 = 本步无效，重来）**：点「复制」后 ~2 秒内截屏出现 Toast「已复制 N 个字符」（或整屏「已复制屏幕内容(N 字)」）且/或 logcat 出现 `setPrimaryClip callingPackage=com.example.zhengdao.term`（两臂包名相同，以当臂切换身份/时间戳区分）。
3. **粘贴判据**：点「粘贴」后截屏出现「正在粘贴 N 个字符…」Toast 且命令行出现粘贴内容 → 回车后**实际产生第二次 `CLIP_F8_CHECK` 输出**（路径①目标 13 字符 `CLIP_F8_CHECK`）；路径②以「整屏文本进入命令行 + 回车被执行」为准。
4. **点击坐标不得沿用旧会话固定坐标**：每次长按/复制/粘贴前按当前截屏确认选区条位置与坐标，坐标记入 `fn/actions.log`；长按目标必须落在非空输出行。
5. **两臂各留存**：复制 Toast 截屏、粘贴 Toast/命令行截屏、回车后结果截屏、logcat 原始输出。

判定：**F1–F15 在 B 侧全部 PASS（LIMITED 除外）才满足 E4 v4 功能线**；A 侧对照项若 FAIL → 先怀疑测法，停下复核。

## 3. 性能指标与观测方法（沿用 v2/v3 冻结口径，不改阈值/检测器/ROI）

- 主指标 **E2E**：`app_ready → prompt_first`（视频 pts 时间轴，帧号/30 秒，30fps 抽帧），不含进程启动到主界面。
- 冻结脚本逐字节复制自 v2/v3（与 v2 同 blob，预注册 commit 一并入库，采样后零改动）：`e4v2_perf.py`（`82365540…2a97f`）、`e4v2_detect.py`（`aa0454d7…ad8bf`）、`e4v2_detect_all.py`（`69d63172…af94`）、`e4v2_dump_keys.py`（`1341204d…3581`）、`e4v2_fn.py`（`395a8028…78cc`）、`e4v2_stats.py`（`e79395cc…e386b`）；guest 脚本 10 个同 v2/v3（见 MANIFEST）。
- 每样本流程（冻结 `e4v2_perf.py`）：HOME → force-stop → 3s 冷置 → 设备录屏 15s（`--bit-rate 4000000`）→ 2s 预热 → 同一条设备 shell：`am start -W -n com.example.zhengdao.term/com.example.zhengdao.term.MainActivity; sleep 1.0; input tap 656 1563` → 4.5s 后采集 `dumpsys meminfo`/battery/thermalservice/亮度/焦点/WiFi → 等录屏结束并 pull，删除设备侧 mp4。
- **交替安装对性能的影响控制**：
  1. 每样本开始前由宿主编排执行「安装/校验该臂」：若当前设备身份不是目标臂，先 `adb install -r <目标 APK>`，再校验 `pm path`/base.apk SHA/version + rootfs 标记；若已是目标臂则只校验不重装。
  2. 安装/校验完成后固定等待 **8.0 秒** 再进入冻结 `e4v2_perf.py`（其自身再从 HOME + force-stop + 3s 冷置开始），确保安装写入/RS 同步不落入性能窗口；安装与校验时间不计入任何样本。
  3. 每轮固定切换一次（轮内 A→B 或 B→A 均需安装目标臂），轮内 A/B 间隔 ≥15 秒、轮间冷却 ≥45 秒；顺序预写定 **R1=AB, R2=BA, R3=AB, R4=BA, R5=AB**。
  4. 每样本记录 `*_install.txt`（安装/校验输出、pm path、SHA、rootfs 标记、时间戳）与冻结脚本产生的 `*_amstart.txt`/`*_meminfo.txt`/`*_env.txt`/`*_sample.json`。
- 冻结检测参数（`e4v2_detect.py`，1312×2848 原图）：`app_ready`=lightbg>=0.85 且 darkbar>=0.50；`terminal_first`=其后首个 dark>=0.50；`prompt_first`=其后首个 dark>=0.50 且 settled>=0.90 且（salmon>=300 或（wtop>=300 且 wbelow<=100））。A 提示符 salmon 色、B 白色，预飞须确认 B 提示符在冻结 ROI 内可检出。
- 次要指标（只描述，不参与判定）：`am start -W` 的 TotalTime/LaunchState、meminfo TOTAL PSS、电量/温度/亮度/焦点（每样本 `*_env.txt`）。
- 通过线（写死）：配对差 `d_i = B_i − A_i`，**median(d_i) ≤ max(10% × median(A_i), 0.300s)**。
- 技术性排除仅限：App 崩溃、adb 断连、录屏损坏（无法解码/moov 缺失）、15s 录制窗内提示符未出现、`am start` 非 COLD/启动失败；性能慢不得删样。排除/补跑逐条登记报告。

## 4. 执行顺序与判定规则

1. 预注册 + 冻结脚本单独 commit（本文件冻结）。
2. 预飞（不计正式统计）：设备安装 A（`install -r`）→ A 真实 UI 授权并安装 Debian 13.8 → 记录 rootfs/数据保留；`install -r B` → 校验身份/数据保留 → B 生产默认新链起会话（`libzd_sv_launch.so`、无 proot、guest 13.8）；`install -r A` 回切 → 校验身份/数据保留 → A proot 链；先导 A/B 各一次录像用冻结检测器确认适用（`preflight/`）。预飞失败即停止正式采样。
3. 正式功能 F1–F15（两臂，F8 两路径）→ 证据 `docs/e4-ab-v4-20270101/fn/`。
4. 正式性能 5 配对轮（按 §3 交替安装编排；每样本 `e4v2_perf.py sample`）→ `docs/e4-ab-v4-20270101/perf/`；`e4v2_detect_all.py`/`e4v2_stats.py`/`e4v2_dump_keys.py` 原样运行。
5. 设备清理：卸载 `com.example.zhengdao.term`、删除 `/sdcard/Download/证道/e4abv4` 与设备临时物、保留 rootfs 原件；报告 `docs/ZD-VSEAT-E4-AB-V4-20270101.md` + `MANIFEST.sha256`。
- 判定：功能线 B 全 PASS + 性能线达成 = `DONE`；功能线过但性能未达 = `PARTIAL`；功能线任一 FAIL = `FAIL`；设备/外部阻塞 = `BLOCKED`。
- 协议/阈值/ROI/指标任何修改须在看到正式结果前另写 amendment（新 commit+时间戳）并说明原因；采样后不得改脚本/检测器/候选；超出既有 E4 口径需用户批准。

## 5. 冻结声明

本文件与冻结脚本提交后即冻结。正式采样开始时间、预注册 commit hash、A/B APK SHA/签名、设备与样本时间窗在结果报告首部回执中引用。
