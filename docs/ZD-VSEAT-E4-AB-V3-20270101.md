DONE

# 证道终端虚席 E4 A/B v3 正式结果报告（2027-01-01）

## 0. 交付回执

| 项 | 值 |
|---|---|
| 分支 / 工作树 | `feat/zd-vseat-e4-ab-v3-20270101`，从 phase6 HEAD `f85cfd23c73e966b1dee2b105d2a4ef31174858e` 新建；工作树 `wt-zd-vseat-e4-ab-v3`；旧树/旧 E4 分支/phase6/M6a 证据只读未动，主 checkout WIP 未碰 |
| 预注册（冻结） | `docs/ZD-VSEAT-E4-AB-V3-PREREG-20270101.md`，commit **`b302cbfbbeb7b5ca7e84c2c0b2dcac05b14f3daf`**（2027-01-01 19:16:25 +0800），文件 SHA-256 **`f8f22bf9632ba46eb3d00a111ea26690adc9221979bce5d0f6f0cde8eeb145c2`**，168 行；随附 16 个冻结脚本逐字节复制 v2 冻结版，与预注册同 commit 入库；预注册之后 `git diff b302cbf -- docs/e4-ab-v3-20270101/scripts` 为空，无 amendment、无协议/阈值/ROI/脚本改动 |
| 基线与冻结引用（开工实测，全程未动） | `origin/main=0435f0968c46a895be4bbe637135ca269412e392`；`proto/zd-sv=4924734ea839f4bf3537fcb586a603f49b1c83f9`；`accept/20261228/zd-sv-contract^{}=d5e7ffc61f38f2e9203e6618d4d31fc556782383`；M6a 报告 `f85cfd2` |
| 执行日期 / 设备 | 2027-01-01 同日同设备；荣耀 PGT-AN10，Android 17（API 37），SN `AD3J023824001723`；全程 AC 插电在线 |
| 样本时间窗 | B 臂 APK 预飞 19:16:41–19:22；功能 F1–F15 19:16–19:39；性能 R1–R5 19:39:47–19:47:29；设备清理 19:52:14（均在预注册冻结 19:16:25 之后，先导/预飞不计正式统计） |
| 结果一句话 | **E4 v3 达到预注册标准（DONE）：B 臂预飞首次证明 M6a 冻结 QA 候选 APK 内 no_std 静态内嵌引擎启动器新链真机运行（`libzd_sv_launch.so` / `ZD_ENGINE_IMPL=rust-m5`，无 `libzd_sv.so`/proot/C oracle）；功能线 B 侧 F1–F15 全 PASS（含 F8 两臂两路径，LIMITED L1–L6 照旧不计）；性能线主指标 `app_ready→prompt_first` 配对差中位 `+0.0000s ≤ 阈值 0.3000s`（10/10 COLD/ok 全部有效）。本结论仅指本单预注册范围内的冻结候选 APK，不等于生产准入/切默认/发版，仍需作者外独立复审与用户验收。** |

## 1. 两臂与产物（开工逐一现场重核，全部一致）

| 项 | A（生产臂） | B（候选臂，M6a 冻结 QA 候选） |
|---|---|---|
| 包名 / 版本 | `com.example.zhengdao.term`，versionCode 28 / 0.2.7（原装未卸载、未清数据、未改版本） | `com.example.zhengdao.term.vseatqa`，versionCode 28 / 0.2.7-qa，debug 签名（本单安装） |
| APK | `pm path` = `/data/app/~~EWmZQvEmDaY409h1m0AngQ==/com.example.zhengdao.term-GmmLKZVleBeGpolMxBcv_A==/base.apk` | `wt-zd-vseat-rustify-phase6/app/build/outputs/apk/vseatqaRel/app-vseatqaRel.apk`，**11,626,465 B / SHA-256 `9555be729f0902477fbc60649f10b8c9a0f003d71d12ec3151eca7ee754e1de3`**（构建源 `58cee4817b19ac40f5ac10d0fbea7fff4ed071e1`）；`pm path` = `/data/app/~~UTUH6Gh_N5WV4kfLka0EGA==/com.example.zhengdao.term.vseatqa-eHyfVoMEw7JRR7ObW-lNng==/base.apk` |
| 包内指纹 | 生产 proot 链（D2） | `libzd_jni.so` 14,062,776 B / `6864a8f958d63eec264980c522e8d059cb6a7cea4b764376d7b7dfd044eb4edc`；`libzd_sv_launch.so` **196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`**；`libandroidx.graphics.path.so` 10,096 B / `41e9a793…115bfb6`；全 ABI `libzd_sv.so` 计数 0、无 `libzd_proot.so`、无 PTY 库；启动器 `ZD_ENGINE_IMPL=rust-m5` 1、`_oracle_c` 0、`libzd_sv.so` 0、`LD_PRELOAD` 0 |
| 引擎 | 生产 proot + 内核 PTY（`ENGINE_LEGACY`） | no_std 静态内嵌引擎启动器，仅 `BuildConfig.VSEAT_QA=true` 显式测试路径进入；非旧 C vseat、非 E4 v2 候选（`c47e6d7b…f1199` 已作废） |
| 启动组件 | `com.example.zhengdao.term/com.example.zhengdao.term.MainActivity` | `com.example.zhengdao.term.vseatqa/com.example.zhengdao.term.MainActivity` |
| rootfs | 已装 13.8 | 真实 App UI 授权 → 从 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` **201,999,860 B / `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`** 安装到 app filesDir；guest `/etc/debian_version` A=13.8、B=13.8 |

## 2. B 臂 APK 预飞（补 M6a §8.5 NOT_RUN）

证据 `docs/e4-ab-v3-20270101/preflight/`（45 文件，摘要 `preflight/PREFLIGHT-SUMMARY.md`）。**结论：PASS，允许进入正式采样**；预飞数据不计入正式统计。

- 真实 App UI 三步首启（`02_first_launch.png`、`08_permission_screen.png`、`10_after_switch.png`、`12_setup_step2.png`、`14_install_env_screen.png`、`16_env_install_progress.png`、`23_banner_dismissed.png`）：「所有文件访问权限」开关 checked=true → 「打开终端并安装环境」→ 教程弹窗 → 终端页「安装完成！安装包已保留在缓存」与 `root@localhost:~#` 提示符；guest `cat /etc/debian_version` = 13.8。
- 运行库/进程实证：`ps -A` 见 `u0_a323 30712 com.example.zhengdao.term.vseatqa` 与子进程 **`u0_a323 31685 30712 libzd_sv_launch.so`**，无 proot 进程、无 `/system/bin/sh` 会话主体（`20_runtime_evidence.txt`）；guest `/proc/self/maps` 中 4 段 `libzd_sv` 映射全部指向 APK 内 `lib/arm64/libzd_sv_launch.so`，无 `libzd_sv.so`（`24_chain_check.sh`、`25_chain_check_out.txt`）；logcat 审计 tag `W libzd_sv_launch` 且执行路径为 `/data/data/com.example.zhengdao.term.vseatqa/files/rootfs/.../libc.so.6`（`22_nativeloader.txt`），证明 rootfs 位于 app filesDir。
- 冻结检测器适用性先导（不计正式统计）：`pilotA` E2E 1.3333s、`pilotB` 1.2333s（`preflight/pilot/`），B 白色提示符落在冻结 WTOP ROI 内，无需 amendment。

## 3. 功能 must-pass 判定（预注册 §3 冻结判据）

证据目录：`docs/e4-ab-v3-20270101/fn/`（93 文件，含 `actions.log` 239 行；A/B 截屏与文本输出、F8 logcat 原始输出）。

| # | 项 | B 判定 | A 对照 | 证据（fn/） |
|---|---|---|---|---|
| F1 | 并装与版本 | **PASS**：两包共存；A 28/0.2.7 未变；B 28/0.2.7-qa | 同 | `B_f1_versions.txt`、`A_f1_versions.txt` |
| F2 | 安装 Debian 13.8 | **PASS**：真实 App UI 首启安装（preflight 证据）→ 正式复核 guest `debian_version=13.8` | PASS（13.8） | `B_f2_debian.png`、`A_f2_debian.png`、`B_f3_tt12.png`、`preflight/12..23` |
| F3 | 真实 tty 身份 | **PASS**：`tty`=`/dev/pts/0`、`ttyname(0)`=`/dev/pts/0`；`fstat(0)`=(90,1,8192,34816)==`stat_pts`，`identity_match=True`；`/dev/tty` O_RDWR ok；`stty size`=32 48；直挂 `T0_OK/T1_OK/T2_OK/T12_DONE` | PASS：`identity_match=True`（19,3,8192,34816）、`T0/T1/T2/T12_OK` | `B_b_tty.txt`、`A_a_tty.txt`、`B_f3_tt12.png`、`A_f3_tt12.png` |
| F4 | 主 pane 与 split | **PASS**：绿点 (307,249) 分屏 → 双 pane 独立提示符；黄点 (198,249) 收起复原 | PASS | `B_f4_split.png`、`B_f4_split2.png`、`B_f4_collapsed.png`；`A_f4_*.png` |
| F5 | resize | **PASS**：`TIOCGWINSZ` 32×48(1200,2048) → 16×48(1200,1024) → 32×48 | PASS（逐项一致） | `B_b_ws_base/split/restored.txt`、`A_a_ws_base/split/restored.txt` |
| F6 | cwd | **PASS**：`/root` → `cd /workspace && pwd`=`/workspace` | PASS | `B_b_cwd.txt`、`A_a_cwd.txt` |
| F7 | IME 输入 | **PASS**：tap 聚焦 → `input text id` → 回车 → `uid=0(root)`；`dumpsys input_method` `mInputShown=true` 且截屏见软键盘/扩展键区 | PASS（同） | `B_f7_ime.png`、`A_f7_ime.png`、`B_f7_inputshown.txt`、`A_f7_inputshown.txt` |
| **F8** | **剪贴板复制回环（v2 修正判据）** | **PASS（两路径，详见 §3.1）** | **PASS（两路径）** | 见 §3.1 |
| F9 | Home 返回/会话重开 | **PASS**：Home → 重新 `am start` → 终端会话恢复、提示符在 | PASS | `B_f9_home.png`、`B_f9_reopen.png`；`A_f9_*.png` |
| F10 | 退出/重开 | **PASS**：`exit` → 会话结束 → force-stop 重开 → 新会话提示符 | PASS | `B_f10_exit.png`、`B_f10_newsession.png`；`A_f10_*.png` |
| F11 | 强停重开+后台清理 | **PASS**：`sleep 300 &` PID 11282 → force-stop → 重开 → `/proc/11282` 不存在（`old_proc_alive=no`） | PASS（PID 7895 → `no`） | `B_b_bg_pid.txt`、`B_b_bgcheck.txt`；`A_a_bg_pid.txt`、`A_a_bgcheck.txt` |
| F12 | Ctrl-C/EOF/退出码/作业控制 | **PASS**：`code=42`、`wait_rc=143`、`sleep 60`+^C 回提示符、`cat >/dev/null`+Ctrl-D 后 `AFTER_EOF` 输出 | PASS（同） | `B_b_codes.txt`、`B_f12_sigint.png`、`B_f12_after_eof.png`；`A_a_codes.txt`、`A_f12_*.png` |
| F13 | 全屏 TUI | **PASS**：`less /etc/os-release` 全屏、`q` 退出；curses 画框 `E4AB CURSES OK 32x48`、`curses_rc=0` | PASS（同） | `B_f13_less.png`、`B_f13_less_quit.png`、`B_f13_curses.png`、`B_b_curses_rc.txt`；`A_f13_*.png`、`A_a_curses_rc.txt` |
| F14 | 大输出完整性/背压 | **PASS**：100000 行，SHA-256 `b2bc7d3f8b652d2ec96865b68ad8f80e22cca174abe1aed7889e242a747d590f` 与宿主 `seq 1 100000` 一致；`AFTER_BIG` 正常输出 | PASS（同哈希） | `B_b_bigout.txt`、`B_f14_responsive.png`；`A_a_bigout.txt`、`A_f14_responsive.png` |
| F15 | 无回退/进程面 | **PASS**：设备 `ps -A` 中 B 会话进程 `u0_a323 11491 11337 libzd_sv_launch.so`（child of app 11337），无 proot、无 `/system/bin/sh` 会话主体；guest `ps` 报 L1 | PASS（A 可见 `libzd_proot.so` 链 7960→8028→8040） | `B_b_ps.txt`、`A_a_ps.txt`、`preflight/20_runtime_evidence.txt`、`preflight/25_chain_check_out.txt` |

**LIMITED（B 预期内，不计 PASS/FAIL）**：L1 `top`/procps（guest /proc 宿主 passthrough，F11 中 guest `ps` 报 `mount -t proc proc /proc`）；L2 `/dev/pts` 遍历 EACCES；L3 `realpath /sdcard`；L4 `id` 补充组为宿主补充组；L5 `uname` 显示宿主内核；L6 真实 agent CLI 无 → NOT_RUN。

### 3.1 F8 剪贴板复制回环 —— 两臂两路径实测（预注册 §3.1）

坐标按当前截屏逐次确认并记入 `fn/actions.log`；长按均落在非空输出行。A：目标行 (250,710)、复制 (477,464)、粘贴 (656,464)、标题栏复制 (1176,207)；B：目标行 (250,454)、复制 (476,467)、粘贴 (656,467)、标题栏复制 (1176,207)。

**路径①（选区条 复制 → 粘贴，主判据路径）**

| 步骤 | A（`com.example.zhengdao.term`） | B（`com.example.zhengdao.term.vseatqa`） |
|---|---|---|
| 首次输入 | `echo CLIP_F8_CHECK` → 输出 `CLIP_F8_CHECK`（`A_f8_a_clean1.png`、`A_f8_a_s1.png`） | 同（`B_f8_b_s1.png`） |
| 复制 + 硬证据 | 长按 (250,710) → 点 (477,464)；Toast **「已复制 13 个字符」**（`A_f8_a_copy_toast.png`）；logcat `setPrimaryClip callingPackage=com.example.zhengdao.term`（`A_f8_logcat.txt`） | 长按 (250,454) → 点 (476,467)；Toast **「已复制 13 个字符」**（`B_f8_b_copy_toast.png`）；logcat `setPrimaryClip callingPackage=com.example.zhengdao.term.vseatqa`（`B_f8_logcat.txt`） |
| 粘贴 + 回车后第二次输出 | 输入 `echo ` → 长按 (250,710) → 点 (656,464)；Toast **「已粘贴 13 个字符」**（`A_f8_a_paste_toast.png`），logcat `getPrimaryClip pkg=com.example.zhengdao.term`；回车 → 命令行 `echo CLIP_F8_CHECK` 并**输出第二次 `CLIP_F8_CHECK`**（`A_f8_a_result.png`） | 输入 `echo ` → 长按 (250,454) → 点 (656,467)；Toast **「已粘贴 13 个字符」**（`B_f8_b_paste_toast.png`），logcat `getPrimaryClip pkg=com.example.zhengdao.term.vseatqa`；回车 → **输出第二次 `CLIP_F8_CHECK`**（`B_f8_b_result.png`） |
| 判定 | **PASS** | **PASS** |

**路径②（标题栏「复制」整屏 → 选区条「粘贴」，补充路径）**

| 步骤 | A | B |
|---|---|---|
| 标题栏复制 + 硬证据 | 点 (1176,207)；Toast **「已复制屏幕内容（201 字）」**（`A_f8_a_p2_copy.png`）；logcat `setPrimaryClip callingPackage=com.example.zhengdao.term`（`A_f8_p2_logcat.txt`） | 点 (1176,207)；Toast **「已复制屏幕内容（119 字）」**（`B_f8_b_p2_copy.png`）；logcat `setPrimaryClip callingPackage=com.example.zhengdao.term.vseatqa`（`B_f8_p2_logcat.txt`） |
| 粘贴 + 回车执行 | 长按 (250,710) → 点 (656,464) → 整屏文本进入命令行，logcat `getPrimaryClip`（`A_f8_a_p2_paste.png`、`A_f8_p2_logcat.txt`）；回车 → 多行整屏文本被 bash 执行（`A_f8_a_p2_result.png`） | 长按 (250,454) → 点 (656,467) → 整屏文本进入命令行，logcat `getPrimaryClip`（`B_f8_b_p2_paste.png`、`B_f8_p2_logcat.txt`）；回车 → 多行整屏文本被 bash 执行（`B_f8_b_p2_result.png`） |
| 判定 | **PASS** | **PASS** |

**Ctrl+V 观察项**：按预注册 §3.1 移出 must-pass（终端语义字面 `^V`），本单未重测。

## 4. 性能（预注册 §4；主界面就绪→首个可用提示符，不含进程启动到主界面；TotalTime 单列）

方法：冻结脚本 `scripts/e4v2_perf.py` 与 `e4v2_detect.py` 原样执行，HOME → force-stop → 3s 冷置 → 15s 录屏 → 2s 预热 → `am start -W; sleep 1.0; input tap 656 1563` → 4.5s 后 meminfo/env；30fps 抽帧、冻结 ROI 与锚定链，`E2E_s=(prompt_first−app_ready)/30`。顺序预写定 AB/BA/AB/BA/AB。

| 轮（顺序） | 帧号 A: ready→prompt | A E2E(s) | 帧号 B: ready→prompt | B E2E(s) | 配对差 d=B−A(s) | A/B TotalTime(ms) | A/B PSS(KB) |
|---|---|---|---|---|---|---|---|
| R1（AB） | 70→114 | 1.4667 | 69→106 | 1.2333 | −0.2334 | 221 / 199 | 110,139 / 107,626 |
| R2（BA） | 70→106 | 1.2000 | 71→108 | 1.2333 | +0.0333 | 183 / 183 | 109,857 / 107,692 |
| R3（AB） | 72→109 | 1.2333 | 72→109 | 1.2333 | +0.0000 | 176 / 193 | 109,708 / 107,621 |
| R4（BA） | 72→109 | 1.2333 | 75→112 | 1.2333 | +0.0000 | 197 / 193 | 109,821 / 107,458 |
| R5（AB） | 72→109 | 1.2333 | 73→110 | 1.2333 | +0.0000 | 184 / 195 | 109,918 / 107,576 |
| **中位** | — | **1.2333** | — | **1.2333** | **+0.0000** | **184 / 193** | **109,857 / 107,621** |

- 样本量：5 配对轮 × 2 臂 = 10 样本，**全部有效，无排除、无补跑**；每样本 `am start` 原始输出均为 `Status: ok / LaunchState: COLD`（10/10，`perf/R*_amstart.txt`）；10 个 MP4 全部可解码（SHA-256 见 `perf/R*_sample.json` 与 `MANIFEST.sha256`）。
- 通过线（预注册 §4.6 写死）：`median(d) ≤ max(10%×median(A), 0.300s)` = max(0.1233, 0.3000) = **0.3000s**；实测 **+0.0000s ≤ 0.3000s → 性能线 PASS（非劣）**。
- 次要指标（不参与判定）：`TotalTime` 中位 A 184ms / B 193ms；PSS 中位 A 109,857 KB / B 107,621 KB；T_nav A 0.2333–0.4667s / B 0.2667–0.3000s。
- 环境常量（10 样本一致）：AC powered / 100%、电池温度 24.0–25.0°C、thermalservice battery 31.0°C、亮度 15（mode 1）、WiFi enabled、焦点均为对应臂 `ComposeTerminalActivity`；浮窗 `com.phoenix.read` 位于 `frame=[Rect(35, 2114 - 1278, 2813)]`（不入 `darkbar`/`settled` ROI）；轮内间隔 ≥15s、轮间冷却 ≥45s（`perf/R*_env.txt` 完成时刻：R1 19:40:43、R2 19:42:25、R3 19:44:06、R4 19:45:47、R5 19:47:28）。
- 原始输出：`perf/detection_results.json`、`perf/stats.json`、`perf/keyframes/`（20 张关键帧，目视复核 R1_A_app_ready_f070 为主界面就绪、R1_A_prompt_first_f114 为 `root@zhengdao:~#`、R4_B_prompt_first_f112 为白色 `root@localhost:~#`）。

## 5. 排除与偏差（全部登记，无静默弃样/改协议）

- **技术性排除：0 次；补跑：0 次。** 10/10 性能样本与全部功能样本有效；性能慢未被当异常删除。无 amendment，预注册后冻结脚本与阈值零改动。
- **浮窗环境偏差（正式采样前恢复）**：开工现场（`19:17:27` 前）浮窗 `com.phoenix.read` 位于 `frame=[Rect(35, 1236 - 1278, 1935)]`，覆盖预注册所述 y>1700 前提及主界面按钮；在正式采样前通过拖拽移回 `frame=[Rect(35, 2114 - 1278, 2813)]`（`preflight/06_overlay_restore.txt`、`07_after_overlay_restore.png`），恢复预注册环境常量，未改系统设置/ROI/检测器/候选，此后全程恒定。
- **F8 测法坐标重取（非协议变更）**：A 首次路径①长按落在 11 字符行、B 首次路径①长按落在 17 字符提示符行，均未取得 13 字符 `CLIP_F8_CHECK`；按预注册 §3.1.4「按当前截屏确认坐标」清会话重取，最终证据全为 13 字符闭环，全过程记入 `fn/actions.log`。
- **F13/F14 取证补正**：F13 curses `getch()` 由随后回车满足后才拉取 `curses_rc.txt`（`curses_rc=0`）；F14 `big_tee.txt` 由 `adb exec-out cat` 二进制取回，避免 Git Bash `adb shell cat` 的 LF→CRLF 转换造成哈希误判（二进制取回 SHA 与宿主参考值 `b2bc7d3f…590f` 一致）。测法补正未改产品、协议或阈值。
- **F3b 直挂 tty 补证**：预注册已内置 `t3b_tt12.sh` 避免 v2 的重定向误判，A/B 均 T0/T1/T2_OK。

## 6. 已知限制与结论边界

1. LIMITED L1–L6 照旧，不计 PASS/FAIL，生产前清单不变。
2. 本结论仅覆盖：该冻结候选 APK（11,626,465 B / `9555be72…e1de3`）、该 rootfs 归档（`da37be1d…41db`）、该设备（PGT-AN10 / Android 17 / SN AD3J023824001723）、2027-01-01 同日 5 配对轮；30fps 抽帧量化分辨率 33ms。
3. B 为 **debug 签名 QA 候选**，结论不自动继承到未来 release 包；未测多设备/多日/多 rootfs/其他 Android 版本，未跑真实 agent CLI（L6）。
4. **E4 v3 DONE ≠ 生产准入、≠ 替代 proot/内核 PTY、≠ 切生产默认、≠ 合并/发版**；仍需作者外独立复审与用户验收后另行决定。当前生产仍 proot + 内核 PTY、NO-GO；整体 Rust 化未完成。
5. 本单未改产品代码/源码/默认 `ENGINE_LEGACY=0`/`SessionHostNative` 默认/VSEAT_QA 语义/`libzd_proot.so`/PINNED/`versionCode-versionName`，未重打候选，未 push/merge/tag/冻结/发版。

## 7. 设备清理回执（2027-01-01 19:52:14，设备在线复核）

- `adb uninstall com.example.zhengdao.term.vseatqa` → Success；`adb uninstall com.example.zhengdao.term` → Success（按本单清理要求卸载 A/B；生产 0.2.7 数据随卸载清除，rootfs 归档原件保留）；`pm path com.example.zhengdao.term.vseatqa` 为空；`pm list packages | grep zhengdao` 仅剩 `com.example.zhengdao.test`、`com.example.zhengdao`。
- 作者测试目录 `/sdcard/Download/证道/e4abv2`、`/sdcard/Download/证道/e4abv3` 及 `/sdcard/wt_dump.xml`、`/sdcard/e4v2_*.mp4` 已删除；`/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 原件完整（201,999,860 B / `da37be1d…41db`），用户原有目录未动。
- `ps -A | grep -E 'zhengdao|proot|libzd_sv'` 为空；device-lock `-Release` 后状态 FREE（release 脚本按其默认行为执行 `pm clear com.example.zhengdao`，APK 保留）；证据 `preflight/90_cleanup.txt`。

## 8. 文件清单与提交

| 项 | 值 |
|---|---|
| 预注册（冻结）commit | `b302cbfbbeb7b5ca7e84c2c0b2dcac05b14f3daf`（2027-01-01 19:16:25 +0800），`docs/ZD-VSEAT-E4-AB-V3-PREREG-20270101.md` SHA-256 `f8f22bf9632ba46eb3d00a111ea26690adc9221979bce5d0f6f0cde8eeb145c2`，168 行 |
| 证据目录 | `docs/e4-ab-v3-20270101/`：**231 个证据文件 + `MANIFEST.sha256` 共 232 文件**，约 55 MB；逐文件 SHA-256 见 `MANIFEST.sha256`（SHA-256 `36948916fa9c4af8a3830c06ee5b2bc4d92b938dcdfec3542fa0a41af84abd21`） |
| 子目录 | `preflight/` 45 文件（B APK 预飞链/进程/maps/UI/环境恢复/先导/清理）；`fn/` 93 文件（F1–F15 两臂截屏、文本、F8 logcat、`actions.log` 239 行）；`perf/` 77 文件（10 样本 MP4、amstart/meminfo/env/sample、`detection_results.json`、`stats.json`、`keyframes/` 20 张）；`scripts/` 16 文件（6 宿主 + 10 guest，与 v2 冻结版逐字节一致） |
| 冻结脚本 SHA-256 | `e4v2_perf.py 82365540…2a97f`、`e4v2_detect.py aa0454d7…ad8bf`、`e4v2_detect_all.py 69d63172…af94`、`e4v2_dump_keys.py 1341204d…3581`、`e4v2_fn.py 395a8028…78cc`、`e4v2_stats.py e79395cc…e386b`（全量见 `MANIFEST.sha256`） |
| 提交状态 | 报告、预注册、脚本与全部证据同分支 `feat/zd-vseat-e4-ab-v3-20270101` 提交，工作树 clean；`fn/actions.log` 命中 `.gitignore:*.log` 按 E4 既有规范 `git add -f` 强制入库；未 push、未 merge、未切默认、未打 tag、未发版 |

> 本报告不写入自身或证据提交的哈希，以免自指；以 `git log` 与 `MANIFEST.sha256` 为准。
