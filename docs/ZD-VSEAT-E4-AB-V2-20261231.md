DONE

# 证道终端虚席 E4 A/B v2 正式结果报告（2026-12-31）

## 0. 交付回执

| 项 | 值 |
|---|---|
| 分支 / 工作树 | `feat/zd-vseat-e4-ab-v2-20261231`（从 `f6db70e06bbb011a641875edb3f9d8a71f3c2855` 新建），工作树 `wt-zd-vseat-e4-ab-v2`；旧树与 E4 v1（`feat/zd-vseat-e4-ab-20261231`）只读保留未动 |
| 预注册（冻结） | `docs/ZD-VSEAT-E4-AB-V2-PREREG-20261231.md`，commit `2242e86`（2026-12-31 16:54:28 +0800），SHA-256 `0065c5e16fc2f2feef6dbfe67b1f8994fbb15b195859975e75c5ddc178ac33e7`，163 行；冻结后脚本零改动（`git diff 2242e86 -- docs/e4-ab-v2-20261231/scripts/e4v2_perf.py docs/e4-ab-v2-20261231/scripts/e4v2_detect.py docs/e4-ab-v2-20261231/scripts/guest` 为空） |
| 证据 + 报告提交 | 见 §7（首次证据+报告提交 `7213937`；回填提交 `3559f44` 对报告实改 4 处，非“仅两行”；本收口 docs-only 提交；历史版本与最终回执见 §7/提交信息） |
| 基线核对（开工 `git fetch` 后实测） | `origin/main=0435f0968c46a895be4bbe637135ca269412e392`、起点 `f6db70e06bbb011a641875edb3f9d8a71f3c2855`、`proto/zd-sv=4924734ea839f4bf3537fcb586a603f49b1c83f9`、冻结 tag `accept/20261228/zd-sv-contract^{}=d5e7ffc61f38f2e9203e6618d4d31fc556782383`，全程未动 |
| 执行日期 / 设备 | 2026-12-31（全部正式样本同日）；荣耀 PGT-AN10，Android 17，SN `AD3J023824001723`，全程在线 |
| 正式样本时间窗 | 功能 F1–F15：16:54:48–17:19:10；性能 R1–R5：17:19:40–17:27:26（均在预注册冻结 16:54:28 之后） |
| 结果一句话 | **E4 v2 达到预注册标准（DONE）：功能线 B 侧 F1–F15 全 PASS（含修正后 F8 在 A、B 两臂两路径真跑；LIMITED L1–L6 照旧不计）；性能线主指标为“主界面就绪→首个可用提示符（不含进程启动到主界面；TotalTime 单列）”，配对差中位 −0.1000s ≤ 阈值 0.3000s（B 五轮全部快于 A）→ 两条全满足。本结论仅指本单预注册标准，不等于生产准入/替代 proot/切默认；作者外独立复审已于 2026-12-31 18:52 候选级通过（阻断 0、非阻断 7），本单仅做 7 项非阻断留档收口，不改变结论。** |
| 作者外独立复审 | 2026-12-31 18:52：**候选级通过（阻断 0、非阻断 7）**，仅指 3559f44 E4 v2 预注册范围；不自动授权合并/切默认/发版；复审时设备离线，清理独立核验 **NOT_RUN**（本单收口只读补查见 §6，不替代复审者核验） |

## 1. 两臂与产物（开工逐一重核，全部一致）

| 项 | A（生产臂） | B（候选臂） |
|---|---|---|
| 包名 / 版本 | `com.example.zhengdao.term`，versionCode 28 / 0.2.7（已装，全程未卸载、未清数据、未改版本） | `com.example.zhengdao.term.vseatqa`，versionCode 28 / 0.2.7-qa（本单 `adb install`） |
| APK | 设备已装（`pm path` 现场记录，fn/A_f1_versions.txt） | `app-vseatqaRel.apk`，11,604,248 B，SHA-256 `c47e6d7bbafbd2a7d57f006937f000bb9083d3e2da97ed62eef42090381f1199`（一致） |
| 包内指纹 | — | `libzd_jni.so` 14,063,864 B `4744dd2e…`；`libzd_sv.so` 133,312 B `f66a21dc…`；`libzd_sv_launch.so` 6,496 B `3cfd74ad…`；无 `libzd_proot.so`、无 PTY 库（一致） |
| 引擎 | proot + 内核 PTY（ENGINE_LEGACY） | 零 PTY 虚席（libzd_sv / libzd_sv_launch） |
| 启动组件 | `com.example.zhengdao.term/com.example.zhengdao.term.MainActivity` | `com.example.zhengdao.term.vseatqa/com.example.zhengdao.term.MainActivity` |
| rootfs | 两臂同一缓存归档 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst`，201,999,860 B，SHA-256 `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（一致）；guest `/etc/debian_version`：A=13.8、B=13.8 | 同左 |

## 2. 功能 must-pass 判定（预注册 §2 冻结判据）

证据目录：`docs/e4-ab-v2-20261231/fn/`（105 文件：A/B 截屏 + 文本输出 + `actions.log` 222 行 + B 首启 SETUP `bsetup1..6.png`）；全部脚本 `docs/e4-ab-v2-20261231/scripts/`（随分支入库）。

| # | 项 | B 判定（PASS/FAIL） | A 对照 | 证据（fn/） |
|---|---|---|---|---|
| F1 | 并装与版本 | **PASS**：两包共存；A `versionCode=28 / 0.2.7` 全程未变；B `28 / 0.2.7-qa` | 同 | A_f1_versions.txt（packages / versionCode / versionName / pm path） |
| F2 | 安装 Debian 13.8 | **PASS**：B 首启经真实 App UI 授权 → 从缓存归档安装 Debian 13.8 → 进入终端出现提示符（SETUP 证据 bsetup1–6.png，预注册 §5 已登记）；正式复核 guest `cat /etc/debian_version` = `13.8` | PASS（原装 13.8） | B_f2_debian.png、A_f2_debian.png、bsetup1..6.png |
| F3 | 真实 tty 身份 | **PASS**：`tty`=`/dev/pts/0`、`ttyname(0)`=`/dev/pts/0`；`fstat(0)`=(90,1,8192,34816)==`stat(/dev/pts/0)`，`identity_match=True`；`/dev/tty` O_RDWR 打开 ok(fd=3)；`stty size`=18 48；t3b 直挂输出 `T0_OK / T1_OK / T2_OK / T12_DONE` | PASS：同命令，`fstat(0)`=(19,3,8192,34816)==stat_pts，identity_match=True，T0/T1/T2/T12_OK | B_b_tty.txt、A_a_tty.txt、B_f3_tt12.png、A_f3_tt12.png |
| F4 | 主 pane 与 split | **PASS**：绿点分屏 → 双 pane 各自独立提示符；黄点收起恢复单 pane | PASS（同操作） | B_f4_split.png、B_f4_split2.png、B_f4_collapsed.png；A_f4_split.png、A_f4_split2.png、A_f4_collapsed.png |
| F5 | resize（含 cell 像素） | **PASS**：`TIOCGWINSZ` 32×48(xpixel1200,ypixel2048) → 分屏 16×48(ypixel1024) → 收起复原 32×48 | PASS：32×48 → 16×48 → 32×48（逐项一致） | B_b_ws_base/split/restored.txt；A_a_ws_base/split/restored.txt |
| F6 | cwd | **PASS**：`pwd`=`/root`；`cd /workspace && pwd`=`/workspace`；`ls` 列出 agents/cache/docs/e4abv2/logs | PASS（同） | B_b_cwd.txt、A_a_cwd.txt |
| **F8** | **剪贴板复制回环（v2 修正版）** | **PASS**（两路径，详见 §2.1） | **PASS**（两路径） | 见 §2.1 清单 |
| F7 | IME 输入 | **PASS（预注册范围，保留 IME 弹出截屏缺口）**：点按终端聚焦 → `input text id` → 回车 → guest 输出 `uid=0(root) gid=0(root) groups=0(root),…`；核对 `A_f7_ime.png`/`B_f7_ime.png` 实际均为 `id` 后 `uid=0(root)` 画面、未见软键盘，IME 弹出缺直接截屏证据（不伪造补图）；tap 聚焦 + `input text id` + 回车 + `uid=0(root)` 的输入输出链路有实证 | PASS（同；A 侧另有 `dumpsys input_method` 实测 `mInputShown=true`） | B_f7_ime.png、A_f7_ime.png |
| F9 | Home 返回/会话重开 | **PASS**：Home 回桌面 → 重新 `am start` → 终端会话恢复、提示符在 | PASS（同） | B_f9_home.png、B_f9_reopen.png；A_f9_home.png、A_f9_reopen.png |
| F10 | 退出/重开 | **PASS**：`exit` → 会话结束显示 `[Process completed]`；回车无效；force-stop 重开 → 打开终端 → 新会话提示符 | PASS（同） | B_f10_exit.png、B_f10_reopen2.png、B_f10_newsession.png；A_f10_exit.png、A_f10_enter.png、A_f10_reopen2.png、A_f10_newsession.png |
| F11 | 强停重开+后台清理 | **PASS**：guest `sleep 300 &` PID 31853 → force-stop → 重开新会话 → 检查 `/proc/31853` 不存在（`old_proc_alive=no`） | PASS（PID 28721 → `old_proc_alive=no`） | B_b_bg_pid.txt、B_b_bgcheck.txt；A_a_bg_pid.txt、A_a_bgcheck.txt（注：guest `ps` 在 B 报 L1 错误，判据以 `/proc/<pid>` + 设备 `ps -A` 为准） |
| F12 | Ctrl-C/EOF/退出码/作业控制 | **PASS**：`sh -c 'exit 42'; echo $?` → `code=42`；`sleep 100 &` → kill → `wait` `wait_rc=143`；`sleep 60` + ^C → 回提示符；`cat` + Ctrl-D → 退出，随后 `echo AFTER_EOF` 输出 `AFTER_EOF` | PASS（同：42 / 143 / ^C 回提示符 / EOF 后 AFTER_EOF） | B_b_codes.txt、B_f12_sigint.png、B_f12_after_eof.png；A_a_codes.txt、A_f12_sigint.png、A_f12_after_eof.png |
| F13 | 全屏 TUI | **PASS**：`less /etc/os-release` 全屏显示、`q` 干净退出回提示符；rootfs python3 curses 画框 `E4AB CURSES OK 18x48`、`curses_rc=0` | PASS（同，`curses_rc=0`） | B_f13_less.png、B_f13_less_quit.png、B_f13_curses.png、B_b_curses_rc.txt；A_f13_less.png、A_f13_less_quit.png、A_f13_curses.png、A_a_curses_rc.txt |
| F14 | 大输出完整性/背压 | **PASS**：`seq 1 100000 \| tee big_tee.txt \| cat` → 行数 100000、SHA-256 `b2bc7d3f8b652d2ec96865b68ad8f80e22cca174abe1aed7889e242a747d590f` 与宿主 `seq 1 100000` 参考值一致；随后 `echo AFTER_BIG` 正常输出、终端可继续输入 | PASS（同哈希 `b2bc7d3f…`） | B_b_bigout.txt、B_f14_responsive.png；A_a_bigout.txt、A_f14_responsive.png |
| F15 | 无回退/进程面 | **PASS**：设备 `ps -A` 中 B 会话进程为 `libzd_sv_launch.so`（PID 31989，子于 app 31922），无 proot 进程、无 `/system/bin/sh` 会话主体 | PASS（A 可见 `libzd_proot.so` 链 28775→28841→28850） | B_b_ps.txt、A_a_ps.txt |

**LIMITED（B 预期内，不计 PASS/FAIL，与预注册 §2 / v1 一致）**：L1 `top`/procps（guest /proc 为宿主 passthrough，F11 中 guest `ps` 报 `mount -t proc proc /proc`）；L2 `/dev/pts` 遍历 EACCES；L3 `realpath /sdcard`；L4 `id` 补充组为宿主补充组（A/B 均输出 `groups=0(root),1077,3003,…`）；L5 `uname` 显示宿主内核；L6 真实 agent CLI 无 → NOT_RUN。

### 2.1 F8 剪贴板复制回环 —— 两臂两路径实测（预注册 §2.1）

**有效路径仅两条**；两臂各自按当前截屏确认选区条坐标（A：复制 (477,464)、粘贴 (656,464)；B：复制 (476,467)、粘贴 (656,467)；标题栏复制 (1176,207)；长按点 A (250,1405)/(250,1280)、B (200,1409)/(200,1430)），坐标与时刻均记入 `fn/actions.log`；长按均落在非空输出行。

**路径①（选区操作条 复制 → 粘贴，主判据路径）**

| 步骤 | A（`com.example.zhengdao.term`） | B（`com.example.zhengdao.term.vseatqa`） |
|---|---|---|
| 首次输入 | `echo CLIP_F8_CHECK` 回车 → 输出 `CLIP_F8_CHECK`（A_f8_a_s1.png） | 同（B_f8_b_s1.png） |
| 长按选区 | 17:00:32 长按 (250,1405) → 选区条出现（A_f8_a_s2.png） | 17:13:11 长按 (200,1409) → 选区条出现（B_f8_b_s2.png） |
| 点「复制」+ 硬证据 | 17:00:47 tap (477,464)；截屏 Toast **「已复制 13 个字符」**（A_f8_a_copy_toast.png）；logcat `setPrimaryClip callingPackage=com.example.zhengdao.term`（17:00:46.868，HnClipboardService + ClipboardService 两行，A_f8_logcat.txt 第 1、3 行） | 17:13:27 tap (476,467)；截屏 Toast **「已复制 13 个字符」** 且系统剪贴板预览条显示 `CLIP_F8_CHECK`（B_f8_b_copy_toast.png）；logcat `setPrimaryClip callingPackage=com.example.zhengdao.term.vseatqa`（17:13:26.910，B_f8_logcat.txt 第 1–2 行） |
| 点「粘贴」+ 硬证据 | 17:01:28 tap (656,464)；截屏 Toast **「正在粘贴 13 个字符...」** 且提示符命令行出现粘贴文本 `CLIP_F8_CHECK`（A_f8_a_paste_toast.png）；logcat `getPrimaryClip pkg=com.example.zhengdao.term … isAccessAlowed=true`（17:01:27.997，A_f8_logcat.txt 第 126–129 行） | 17:13:46 输入 `echo ` 前缀 → 17:14:03 tap (656,467)；截屏 Toast（粘贴提示，B_f8_b_paste_toast.png）；logcat `getPrimaryClip pkg=com.example.zhengdao.term.vseatqa … isAccessAlowed=true`（17:14:02.517，B_f8_logcat.txt 第 3 行） |
| 回车后第二次输出 | 17:02:02 输入 `echo ` 前缀 → 17:02:26 长按 (250,1280) 选中输出行 → 17:02:45 tap (656,464) 粘贴（Toast「已粘贴 13 个字符」、logcat `getPrimaryClip` 17:02:44.247）→ 17:02:48 回车 → **命令行出现第二条 `echo CLIP_F8_CHECK` 并输出第二次 `CLIP_F8_CHECK`**（A_f8_a_paste2.png、A_f8_a_result.png） | 17:14:03 粘贴 `CLIP_F8_CHECK` 到 `echo ` 之后 → 17:14:06 回车 → **命令行出现第二条 `echo CLIP_F8_CHECK` 并输出第二次 `CLIP_F8_CHECK`**，Toast「已粘贴 13 个字符」（B_f8_b_result.png） |
| 判定 | **PASS** | **PASS** |

**路径②（标题栏「复制」整屏 → 选区条「粘贴」，补充路径）**

| 步骤 | A | B |
|---|---|---|
| 标题栏复制 + 硬证据 | 17:03:19 tap (1176,207)；截屏 Toast **「已复制屏幕内容（496 字）」**（A_f8_a_p2_copy.png）；logcat `setPrimaryClip callingPackage=com.example.zhengdao.term`（17:03:18.754，A_f8_p2_logcat.txt 第 1–2 行） | 17:14:25 tap (1176,207)；截屏 Toast **「已复制屏幕内容（454 字）」** 且剪贴板预览条显示屏幕文本（B_f8_b_p2_copy.png）；logcat `setPrimaryClip callingPackage=com.example.zhengdao.term.vseatqa`（17:14:24.843，B_f8_p2_logcat.txt 第 1–2 行） |
| 粘贴 + 硬证据 | 17:03:24 长按 (250,1405) → 17:03:49 tap (656,464)；截屏 Toast **「正在粘贴 496 个字符...」** 且整屏文本出现在命令行（A_f8_a_p2_paste.png）；logcat `getPrimaryClip pkg=com.example.zhengdao.term … isAccessAlowed=true`（17:03:48.755，A_f8_p2_logcat.txt 第 3 行） | 17:14:43 长按 (200,1430) → 17:14:58 tap (656,467)；截屏 Toast **「正在粘贴 454 个字符...」** 且整屏文本出现在命令行（B_f8_b_p2_paste.png）；logcat `getPrimaryClip pkg=com.example.zhengdao.term.vseatqa … isAccessAlowed=true`（17:14:57.205，B_f8_p2_logcat.txt 第 3 行） |
| 回车后执行 | 17:03:52 回车 → 粘贴的多行整屏文本被 bash 执行（输出多条 bash 报错/提示后回到提示符）（A_f8_a_p2_result.png） | 17:15:00 回车 → 粘贴的多行整屏文本被 bash 执行（输出多条 bash 报错后回到提示符），Toast「已粘贴 454 个字符」（B_f8_b_p2_result.png） |
| 判定 | **PASS** | **PASS** |

**F8 结论**：v1 的失败（两臂同现）根因确认为测法缺口（自动化复制未写进剪贴板，3172efc）；v2 按 §2.1 修正测法后，A、B 两臂在「选区条复制→粘贴」与「标题栏复制→选区条粘贴」两条有效路径上均以 Toast + logcat `setPrimaryClip`/`getPrimaryClip` 双重硬证据闭环，命令行实际产生第二次 `CLIP_F8_CHECK` 输出（路径①）/整屏文本被回车执行（路径②）。**F8 两臂均 PASS，E4 v1 的 F8 FAIL 不改判，仅由本 v2 新预注册新样本重新判定。**

**Ctrl+V 观察项（按预注册 §2.1.1 不判 FAIL，本单未重跑）**：F8 根因排查 3172efc 已定性 Ctrl+V 按终端语义发送字面 `^V`（quoted-insert），与 xterm/Termux 同类，属设计行为；本单不将其列入 must-pass，也未在 v2 重测。

## 3. 性能（预注册 §3；主界面就绪→首个可用提示符，不含进程启动到主界面；TotalTime 单列）

方法：`scripts/e4v2_perf.py` 每样本 HOME → force-stop → 3s 冷置 → 设备录屏 15s → 2s 预热 → 同一条 shell `am start -W -n <component>; sleep 1.0; input tap 656 1563` → 4.5s 后采 meminfo/env → 拉回录像；`scripts/e4v2_detect.py`（冻结参数，两臂统一 ROI）在视频 pts 时间轴（30fps）取 `app_ready`（主界面就绪帧）与 `prompt_first`（首个可用提示符首帧，A 为 salmon 色 `root@zhengdao:~#`，B 为白色 `root@localhost:~#`），`E2E_s=(prompt_first−app_ready)/30`。顺序预写定 AB / BA / AB / BA / AB，全部正式样本同日同设备、全程插电。

口径说明：本节主指标只计 **主界面就绪帧（app_ready）→ 首个可用提示符首帧（prompt_first）**，不含进程启动到主界面段；`am start -W` 的 `TotalTime` 中位 A 200ms / B 207ms 仅作次要指标单列，不参与主指标公式或判定。

| 轮（顺序） | 帧号 A: ready→prompt | A E2E(s) | 帧号 B: ready→prompt | B E2E(s) | 配对差 d=B−A(s) | A/B TotalTime(ms) | A/B PSS(KB) |
|---|---|---|---|---|---|---|---|
| R1（AB） | 68→107 | 1.3000 | 72→108 | 1.2000 | −0.1000 | 215 / 219 | 109,994 / 107,521 |
| R2（BA） | 70→109 | 1.3000 | 71→108 | 1.2333 | −0.0667 | 189 / 207 | 109,954 / 107,990 |
| R3（AB） | 72→110 | 1.2667 | 72→109 | 1.2333 | −0.0334 | 190 / 196 | 110,104 / 107,964 |
| R4（BA） | 90→130 | 1.3333 | 71→108 | 1.2333 | −0.1000 | 200 / 216 | 108,848 / 108,023 |
| R5（AB） | 69→109 | 1.3333 | 72→109 | 1.2333 | −0.1000 | 201 / 193 | 110,117 / 107,860 |
| **中位** | — | **1.3000** | — | **1.2333** | **−0.1000** | 200 / 207 | 109,994 / 107,964 |

- 样本量：5 配对轮 × 2 臂 = 10 样本，**全部有效，无排除、无补跑**；每样本 `am start` 原始输出均为 `Status: ok / LaunchState: COLD`（`perf/R*_amstart.txt`）；录屏全部可解码（`perf/R*.mp4`，SHA-256 见 `MANIFEST.sha256`，如 R1_A `e8cb18ef…`、R1_B `e6200a07…`、R4_A `e0fe08e7…`）。
- 通过线（预注册 §3.6 写死）：`median(d) ≤ max(10%×median(A), 0.300s)` = max(0.1300, 0.3000) = **0.3000s**；实测 **−0.1000s ≤ 0.3000s → 性能线 PASS（B 非劣，且五轮 B 全部快于 A）**。
- 次要指标（只描述，不参与判定）：`TotalTime` 中位 A 200ms / B 207ms；提示符后 PSS 中位 A 109,994 KB / B 107,964 KB；T_nav（终端页首帧→提示符，描述用）A 0.2667–0.4000s / B 0.2667–0.3000s。
- 环境常量（全部样本一致）：电量 100%、AC 插电、电池温度 28.0°C、亮度 21（mode 1）、焦点 ok、WiFi enabled；每轮轮内间隔 ≥15s、轮间冷却 ≥45s（`perf/R*_env.txt` 的 done 时刻实测：R1 17:20:29、R2 17:22:10、R3 17:24:04、R4 17:25:45、R5 17:27:26）。浮窗视频窗 `com.phoenix.read` 位于屏幕底部 y>1700，不入任何 ROI。
- 原始检测输出 `perf/detection_results.json`（SHA-256 `151d1b03f687aacc70444552729203cd702323762a239cc8c07d91a09602c6a8`）；统计 `perf/stats.json`（`c4c1f924ae7fb7a80aa5225cb5d1bf79749be2de72f8fa3dd98f660c3818c618`）；关键帧 20 张 `perf/keyframes/`（含 R4_A_app_ready_f090.jpg 目视为「打开终端」主界面就绪、R4_A_prompt_first_f130.jpg 为 `root@zhengdao:~#`）。

## 4. 排除与偏差（全部登记，无静默弃样）

- **技术性排除：0 次；补跑：0 次。** 10/10 性能样本与全部功能样本均有效；无崩溃、无 adb 断连、无录屏损坏、15s 录制窗内提示符均出现（最晚 R4_A prompt 4.333s）。性能慢未被当作异常删除。
- 冻结后新增的辅助脚本（仅取证/汇总，未改采样流程、ROI 或阈值）：`scripts/e4v2_fn.py`（功能 UI 动作与截屏助手）、`scripts/e4v2_detect_all.py`（批量调用冻结检测器）、`scripts/e4v2_dump_keys.py`（导出关键帧）、`scripts/e4v2_stats.py`（配对统计）、`scripts/guest/t3b_tt12.sh`（F3 直挂 tty 判据补证）。冻结脚本 `e4v2_perf.py` / `e4v2_detect.py` / 既有 guest 脚本零改动。
- F3 测法补证（`t3b_tt12.sh`，无 amendment）：`t3_tty.sh` 将 stdout/stderr 重定向到文件，导致 `[ -t 1 ]/[ -t 2 ]` 在脚本内为 no；`t3b_tt12.sh` 是预注册冻结后新增的辅助脚本，直接输出 `T0_OK/T1_OK/T2_OK/T12_DONE`，用于纠正该测法误判，两臂均全 OK（A_f3_tt12.png、B_f3_tt12.png）。F3 判据本身未变，未改采样流程/ROI/阈值/产品；属于程序性测法补证，下一轮预注册应内置。未倒签 amendment、未修改预注册文件；是否另行补正式 amendment 留复审/用户决定。
- F8 路径① A 臂中间态：首次粘贴未加 `echo ` 前缀直接落提示符，回车后 bash 报 `CLIP_F8_CHECK: command not found`；随后加 `echo ` 前缀重贴并回车，产生第二次 `CLIP_F8_CHECK` 输出（判据满足）。
- F8 §4 Toast 描述纠正：核对截屏后确认 `A_f8_a_p2_result.png` 无 Toast；残留的「已粘贴 13 个字符」Toast 实际出现在路径①结果截屏 `A_f8_a_result.png`（对应路径① 13 字粘贴），不是路径② 496 字整屏文本的结果截屏。路径② A/B 的 496/454 字复制、粘贴与回车执行证据仍完整（`A_f8_a_p2_copy.png`、`A_f8_a_p2_paste.png`、`A_f8_a_p2_result.png` 及 B 侧对应文件），不影响 F8 两臂两路径 PASS 判定。
- F7 IME 留档缺口：核对 `A_f7_ime.png`/`B_f7_ime.png` 与 `actions.log`：两图均显示 `id` 后 `uid=0(root)` 的画面、未见软键盘（仅终端扩展键区/底部工具栏与浮窗）；IME 弹出缺直接截屏证据，但 tap 聚焦 + `input text id` + 回车 + `uid=0(root)` 的输入输出链路有实证（A 侧另有 `dumpsys input_method` `mInputShown=true` 记录）；未伪造补图，F7 仍按预注册范围 PASS 并保留缺口说明。
- R4_A 的 `app_ready` 落在 f090（3.0s），其余 A 样本为 68–72（2.27–2.40s）：该次启动入场动画/按钮淡入较慢，`darkbar` 签名较晚满足；按冻结检测器保留原值、未做人工调整（关键帧目视为主界面就绪），该轮 E2E 仍为 A 最大（1.3333s），配对差 −0.1000s。
- 预注册冻结前已完成并已在 §5 登记的事项（不计正式统计）：B `adb install` 并装、B 首启 UI 授权与从缓存归档安装 Debian 13.8（`fn/bsetup1..6.png`）、两臂先导录像 `pilot/pilotA2`（E2E 1.2667s）与 `pilot/pilotB2`（E2E 1.2333s）。

## 5. 已知限制与结论边界

1. LIMITED L1–L6 照旧（E4-PREP §2.3 口径），不计 PASS/FAIL，生产前清单不变。
2. Ctrl+V 按预注册 §2.1 移出 must-pass（3172efc 定性为终端语义 `^V`），本单未重跑，仅作 UX 观察项。
3. 本结论仅覆盖：该候选包（11,604,248 B / `c47e6d7b…`）、该 rootfs 归档（`da37be1d…`）、该设备（PGT-AN10 / Android 17 / SN AD3J023824001723）、2026-12-31 同日 5 配对轮；30fps 抽帧量化分辨率 33ms。
4. E4 v2 达到预注册标准 ≠ 完整替代 proot/内核 PTY、≠ 生产准入、≠ 切生产默认、≠ 合并/发版；**作者外独立复审（2026-12-31 18:52）结论为候选级通过（阻断 0、非阻断 7）**；本单仅做 7 项非阻断报告/留档收口，不改变候选级通过结论，也不自动授权生产/合并/切默认/发版。
5. 本单未改产品代码、未重打候选 APK、未改 `versionCode/versionName`、未改 `libzd_proot.so` / `ProotBinaries.kt PINNED` / `libzd_sv*`，生产默认 `ENGINE_LEGACY` 全程未动；未 push / 未 merge / 未打 tag / 未冻结 / 未发版。
6. 未做边界：未跑真实 agent CLI（L6，rootfs 与 App 均无）；未测多设备/多日/多 rootfs；未测 B 臂在 Android 其他版本上的行为。
7. 性能主指标口径：仅“主界面就绪帧（app_ready）→ 首个可用提示符首帧（prompt_first）”，不含进程启动到主界面；`am start -W` 的 `TotalTime`（中位 A 200ms / B 207ms）仅单列次要指标，不进入主指标公式或判定。

## 6. 设备清理回执（2026-12-31 17:2X 设备在线复核）

- QA 包 `com.example.zhengdao.term.vseatqa` 已 `adb uninstall` → `Success`；`pm list packages | grep zhengdao` 仅剩 `com.example.zhengdao.test`、`com.example.zhengdao`、`com.example.zhengdao.term`。
- 生产 0.2.7（versionCode 28 / versionName 0.2.7）在位，未卸载、数据未清。
- 作者测试目录 `/sdcard/Download/证道/e4abv2` 已删除（`ls` 报 No such file）；`/sdcard/Download/证道/` 仅剩用户原有项：`agents`、`cache`、`docs`、`logs`、`rootfs`、`产物`、`判决经验`、`截屏`、`技能`、`抱朴记忆`、`知识库`、`记忆`、`proot环境实测与问题清单_20261222.txt`。设备侧临时文件 `/sdcard/wt_dump.xml`、`/sdcard/e4v2_*.mp4` 已删除。
- 进程面：`ps -A` 仅生产 App 进程 6368 与其自身 `libzd_proot.so` 链（6518 → 6534），无 QA / `libzd_sv*` 残留。
- 全程未删除任何用户文件。
- 清理独立核验状态：**作者外独立复审（2026-12-31 18:52）时设备离线，清理独立核验栏为 NOT_RUN**（保留原口径，不改写为“已独立通过”）。本单收口时（2026-12-31 18:56，SN AD3J023824001723 在线）做只读补查：`pm list packages --user 0 | grep zhengdao` 仅见 `com.example.zhengdao.test`/`com.example.zhengdao`/`com.example.zhengdao.term`（QA `com.example.zhengdao.term.vseatqa` 未安装，`pm path com.example.zhengdao.term.vseatqa` 为空）；`/sdcard/Download/证道/e4abv2` 不存在；生产 `com.example.zhengdao.term` versionCode 28 / versionName 0.2.7 在位；`ps -A` 未见 `zhengdao/vseatqa/libzd_sv/libzd_proot/proot` 残留进程。蓝总管 18:51 亦只读见过同状态。以上为收口时的补充事实，不是复审者的独立核验，不替代原 NOT_RUN。

## 7. 文件清单与提交

| 项 | 值 |
|---|---|
| 预注册（冻结）commit | `2242e86`（2026-12-31 16:54:28 +0800），`docs/ZD-VSEAT-E4-AB-V2-PREREG-20261231.md`，SHA-256 `0065c5e16fc2f2feef6dbfe67b1f8994fbb15b195859975e75c5ddc178ac33e7`，163 行 |
| 证据 + 报告首次提交 | commit `7213937`（`721393747691c7b2d729d60c3dee2b1a5a2647cd`，2026-12-31），183 files changed, 2756 insertions(+)，含报告首次版（历史版 SHA/行数见该提交信息）与 `docs/e4-ab-v2-20261231/` 全部证据（210 证据文件 + MANIFEST 共 211 文件） |
| 报告回填提交（3559f44） | commit `3559f44fc9be78eafb890789914f8f0357d58f9d`（2026-12-31）：对报告实改 **4 处**（非“仅两行”）：§7 两行表 + §7 证据计数 210→211（210 证据文件 + MANIFEST）+ §7 perf 文件计数 58→77；未改数据/阈值/判定（历史版报告 SHA/行数见该提交信息） |
| 本收口提交（docs-only） | 仅修改本报告以收口 7 项非阻断报告/留档问题（不动预注册/证据/产品）；当前报告 SHA-256 与行数记录在本次收口提交信息与交付回执中（不在报告内写入旧版或自指 SHA/行数） |

**证据目录 `docs/e4-ab-v2-20261231/`（210 个证据文件 + `MANIFEST.sha256` 共 211 文件，约 128 MB；逐文件 SHA-256 见 `MANIFEST.sha256`，SHA-256 `d54949cc8ac3fbe3d49b04e960282e63323247f1b503296c450c14290e8194fb`；清单哈希按仓库内提交内容计算，文本文件已按 git 规范化为 LF）**

> 注：`fn/actions.log` 命中仓库 `.gitignore` 的 `*.log`，已用 `git add -f` 强制入库（它是本单 UI 动作与坐标的原始记录，属证据，不是构建日志）。

| 子目录 | 内容 |
|---|---|
| `fn/`（105 文件） | A/B 功能截屏与文本证据（F1–F15，含 F8 两臂两路径全部截屏与 logcat 原始输出 A_f8_logcat.txt / A_f8_p2_logcat.txt / B_f8_logcat.txt / B_f8_p2_logcat.txt）、`actions.log`（222 行，全部 UI 动作时间戳与坐标）、`bsetup1..6.png`（B 首启 SETUP） |
| `perf/`（77 文件：57 个样本/检测/统计文件 + `keyframes/` 20 张） | R1–R5 × A/B 共 10 个样本的 `R*_A/B.mp4`、`_amstart.txt`（`am start -W` 原始输出）、`_meminfo.txt`（`dumpsys meminfo` 原始输出）、`_env.txt`（电量/温度/亮度/焦点/WiFi）、`_sample.json`（录像 SHA 等）、`R1..R5_env.txt`（轮次顺序与完成时刻）、`detection_results.json`、`stats.json`、`keyframes/`（20 张关键帧） |
| `pilot/`（12 文件） | 先导 pilotA2 / pilotB2 录像、amstart/meminfo/env/sample/detect（不计正式统计） |
| `scripts/`（6 个宿主脚本 + `guest/` 10 个） | 见下表；`e4v2_perf.py`、`e4v2_detect.py` 为冻结版 |

**脚本 SHA-256（宿主）**

| 文件 | SHA-256 | 说明 |
|---|---|---|
| `scripts/e4v2_perf.py` | `8236554041b769f01eb2e5320e5d9e8b39cb15c687a2284ceb307c5b8302a97f` | 性能采样驱动（冻结） |
| `scripts/e4v2_detect.py` | `aa0454d7bafb28a4732f33b1c8702b4a2eeafae921e940fb6a854a24d68ad8bf` | 帧检测（冻结） |
| `scripts/e4v2_detect_all.py` | `69d63172b94764e02032699eac4c8d502f32831fae62d2fa373b2051c63baf94` | 批量检测 → detection_results.json |
| `scripts/e4v2_dump_keys.py` | `1341204d679898d9b85ca4776553b025a2ab2341c196d5770237701babb93581` | 导出关键帧 |
| `scripts/e4v2_fn.py` | `395a80282116d839938f55493f4281c0c8b8011855fbed9ebdaf7a4fc53078cc` | 功能测试 UI 助手 |
| `scripts/e4v2_stats.py` | `e79395ccc1d5ce54325153786ea9e93ea0a80b668afc3979cc89ae6e687e386b` | 配对统计 → stats.json |

**guest 脚本（`scripts/guest/`，SHA-256 前 12 位）**：`t3_tty.sh 85bdda11cb4f`、`t3b_tt12.sh ddf82208553a`、`t5_probe.sh fdc5703aeeb4`、`t6_cwd.sh 34651a4890a6`、`t11a_bg.sh 486aa2e8a8c1`、`t11b_check.sh 6db6b96a2f42`、`t12_codes.sh f6071cee4158`、`t13_curses.sh 821dc871d31f`、`t13py.py 3bc59f63c859`、`t14_bigout.sh d390cc936d9f`（全量哈希见 `MANIFEST.sha256`）。

**提交状态**：全部改动留在分支 `feat/zd-vseat-e4-ab-v2-20261231`，工作树 clean；未 push、未 merge、未切默认、未打 tag、未发版。本次为 docs-only 收口提交，不重写 `2242e86`/`7213937`/`3559f44`。
