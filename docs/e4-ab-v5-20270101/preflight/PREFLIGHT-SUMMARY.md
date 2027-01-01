# E4 v5 预飞总结（2027-01-01，预飞数据不计正式统计）

- 预注册：`docs/ZD-VSEAT-E4-AB-V5-PREREG-20270101.md`，commit **`a620d5e611421b29d754aec5852001dc7dd475ed`**（2027-01-01 23:03:59 +0800）；紧随的清理提交 `5365872520c98e1e397ed87e009a0d488d34a9fe`（23:04:06，仅删 `__pycache__`，预注册与冻结脚本内容零改动）。预注册 SHA-256 `aba5b80411d21592acc0f8e2a61eb8f8a569d4f26fafeb0c3710b46aa62527be`，83 行。
- 设备：荣耀 PGT-AN10 / Android 17（API 37）/ SN `AD3J023824001723`；AC 100%、亮度 21（mode 1）。
- rootfs 原件：`/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 201,999,860 B / `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（`00_identity.txt`）。

## 1. 候选与身份（`00_identity.txt`）

- A：`wt-zd-vseat-e4-ab-v4-armA/.../app-release.apk`，11,802,181 B / `41b5ceb8…37d8`；`apksigner` v2 通过、证书 `CN=Zhengdao, O=Zhengdao, C=CN` / SHA-256 `b93169f2…c86ec2`（RSA 4096）；`aapt2` `com.example.zhengdao.term` 28 / 0.2.7；`zipalign -P16` OK。
- B：`wt-zd-vseat-rustify-cutover/.../app-release.apk`，12,001,051 B / `25ed7c09…ef8fe`；同证书同包名同版本；`zipalign -P16` OK。
- 两者与 v4 冻结值逐字节一致；未改候选/源码/默认/版本/签名。

## 2. 安装与 rootfs（A 真实 UI，`01_install_A.txt`–`08_A_install_progress.png`）

- `01_install_A.txt`：`adb install -r` A 23:04:36.900 → Success，设备 `base.apk` SHA=`41b5ceb8…`，`firstInstallTime=2027-01-01 23:04:38`。
- `03_A_first.png`：首启「去授权」；`04_A_perm.png`→`05_A_perm_checked.png`：系统「所有文件访问权限」开关置为 checked；`07_A_install_screen.png`：教程弹窗；`08_A_install_progress.png`：本地缓存归档安装完成（「安装完成！安装包已保留在缓存」）+ 提示符 `root@zhengdao:~#`（mtime 23:05）。
- guest 检查（`persist_write.sh`/`persist_check.sh`，`A_check_a1.txt`/`09_A_write.png`/`10_A_check.png`，23:06）：
  `DEBIAN=13.8`；`MARKER=PERSIST_MARKER_v5 13.8 1798816005`；`MAPS_LIBZDSV=0`；`ROOTFS_MARKER=-rw-------. 1 root root 142 Jan 1 23:05 /.zhengdao-rootfs-ok`；`LD_PRELOAD=`。
- A 进程面（`A_ps.txt`）：app 17426 → `libzd_proot.so` 17999 ← 17965（proot 链）。

## 3. A↔B `install -r` 互换与数据保留

- A→B（`11_switch_A_to_B.txt`，23:07:05.429）：Success，设备 `base.apk` SHA=`25ed7c09…`，`versionCode=28/0.2.7`，`firstInstallTime` 仍为 `23:04:38`（覆盖安装、未清数据）。
- B 生产默认新链（`B_check_b1.txt`/`14_B_terminal.png`/`15_B_check.png`/`B_ps.txt`，23:07）：
  `DEBIAN=13.8`；`MARKER=PERSIST_MARKER_v5 13.8 1798816005`（A 写入的标记在 B 读回）；`MAPS_LIBZDSV=4`、`MAPS_LIBZDSV_LAUNCH=4`，4 段原始路径全部为 APK 内 `lib/arm64/libzd_sv_launch.so`（`MAPS_LINES_BEGIN..END`）；`ROOTFS_MARKER` 同上存在；`LD_PRELOAD=`（guest `/proc/self/environ` 不可读，脚本记录 stderr，不伪报）；`ps -A`：app 18747 → 子进程 18842 `libzd_sv_launch.so`，无 proot、无 `/system/bin/sh` 会话主体。
- B→A（`16_switch_B_to_A.txt`，23:07:34.876）：Success，`base.apk` SHA=`41b5ceb8…`，`firstInstallTime` 仍 `23:04:38`。
- A 二次检查（`A_check_a2.txt`/`20_A_check.png`/`A_ps2.txt`，23:07）：`DEBIAN=13.8`；marker 读回同值；`ROOTFS_MARKER` 存在；`ps`：app 19237 → `libzd_proot.so` 19325 ← 19314。
- 结论：A→B→A 同槽 `install -r` 交替成立，rootfs（`/.zhengdao-rootfs-ok`）、`/root/e4v5_persist.txt` 与 Debian 13.8 保留；B 生产默认新链成立（内嵌 `libzd_sv_launch.so`，无 proot）。

## 4. 顺序编排自检（`pilot/`，pilot 显式 BA，不计正式统计）

- 命令：`python scripts/e4v5_rounds.py pilot BA preflight/pilot`（23:07:59.597 起，1m19s）。
- 实际执行（`pilot/PILOT_ORDER.json` + `ORDER_CHECK.json` + `P1_*_install.json`）：
  - position 1 = **B**：install 23:07:59.597→23:08:02.606（`mode=install`，设备 SHA `25ed7c09…`），sample t_home 23:08:11.122、t_rec_done 23:08:31.014。
  - position 2 = **A**：install 23:08:46.385→23:08:49.414（`mode=install`，设备 SHA `41b5ceb8…`），sample t_home 23:08:57.907、t_rec_done 23:09:17.551。
  - `prereg_order=BA`、`actual_order=BA`，时间单调检查全 true；两样本 `Status: ok / LaunchState: COLD`。
- 冻结检测器适用性（`pilot/P1_B_detect.json`/`P1_A_detect.json`，`e4v2_detect.py` 原样）：P1_B `app_ready`=65、`prompt_first`=95、E2E=1.0000s；P1_A `app_ready`=71、`prompt_first`=109、E2E=1.2667s；均正常检出、无检测器改动。
- pilot 输出在 `preflight/pilot/`（`P1_*.mp4` 命名非 `R*`，不进入正式 `perf/` 检测与统计）。

## 5. 结论

预飞全部通过（候选/签名/设备/rootfs/A 真实 UI 安装/A↔B 数据保留/B 新链/检测器适用/顺序编排 B 先 A 后实测成立），进入正式 5 配对轮 `python scripts/e4v5_rounds.py run perf`（硬编码 R1=AB, R2=BA, R3=AB, R4=BA, R5=AB）。
