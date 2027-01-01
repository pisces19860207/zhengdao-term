# E4 v3 B 臂 APK 预飞回执（2027-01-01 19:16–19:22 +0800）

结论：**PASS — B 臂新链运行态已补 M6a §8.5 NOT_RUN 空白，允许进入正式采样**。本预飞数据不计入正式功能/性能统计。

## 1. 并装与候选一致性

- A 生产包 `com.example.zhengdao.term` 28 / 0.2.7 在位未动（`pm path` 见 `00_install.txt`）；B `adb install -r` 成功，包名 `com.example.zhengdao.term.vseatqa`、versionCode 28 / 0.2.7-qa、primaryCpuAbi arm64-v8a（现场实测一致）。
- 候选 APK `app-vseatqaRel.apk` 11,626,465 B / SHA-256 `9555be729f0902477fbc60649f10b8c9a0f003d71d12ec3151eca7ee754e1de3`；包内 `libzd_jni.so` 14,062,776 B / `6864a8f9…4edc`、`libzd_sv_launch.so` 196,648 B / `d8193372…0d0f`、全 ABI `libzd_sv.so` 0；启动器 `ZD_ENGINE_IMPL=rust-m5` 1、`_oracle_c` 0、`libzd_sv.so` 0、`LD_PRELOAD` 0。

## 2. rootfs 与显式测试路径

- 真实 App UI：首次启动显示「授予所有文件访问」「安装 Debian 环境」「打开终端」三步（`02_first_launch.png`）；点击「去授权」→ 系统设置开关 `android:id/switch_widget` 置 checked=true（`08_permission_screen.png`、`09_permission_ui.xml`、`10_after_switch.png`、`11_after_switch_ui.xml`）→ 返回 App「打开终端并安装环境」→ 教程弹窗「知道了」→ 终端页显示「安装完成！安装包已保留在缓存（重装免下载）」与 `root@localhost:~#` 提示符（`12_setup_step2.png`、`14_install_env_screen.png`、`16_env_install_progress.png`、`23_banner_dismissed.png`）。
- guest `cat /etc/debian_version` = `13.8`（`21_guest_debian_version.png`、`25_chain_check_out.txt` CHK_DEBIAN=13.8）；logcat SELinux 审计显示 `/data/data/com.example.zhengdao.term.vseatqa/files/rootfs/usr/lib/aarch64-linux-gnu/libc.so.6` 执行（`22_nativeloader.txt`），证明 rootfs 部署在 app filesDir，归档源 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 201,999,860 B / `da37be1d…41db` 未动。

## 3. 内嵌启动器新链证据（关键）

- 设备 `ps -A`：`u0_a323 30712 1790 com.example.zhengdao.term.vseatqa` 与子进程 **`u0_a323 31685 30712 libzd_sv_launch.so`**；**无 proot 进程、无以 `/system/bin/sh` 为会话主体的进程**（`20_runtime_evidence.txt`）。
- guest `/proc/self/maps`：`CHK_MAPS_LIBZDSV=4`，4 段映射全部指向 `/data/app/.../com.example.zhengdao.term.vseatqa-.../lib/arm64/libzd_sv_launch.so`；无 `libzd_sv.so` 映射（`24_chain_check.sh`、`25_chain_check_out.txt`）。
- logcat 审计 tag 为 `W libzd_sv_launch`（`22_nativeloader.txt`），与进程名一致。
- guest `/proc/self/cmdline`、`/proc/self/environ` 因 guest /proc 宿主 passthrough 限制不可读（属 LIMITED L1 同类限制），故 `LD_PRELOAD` 通过 APK 内 `libzd_sv_launch.so` 字节 0 + M6a 源码/产物指纹 + 启动器链映射闭环证明，不伪称从 guest environ 直接读到。

## 4. 环境偏差与预采样恢复（登记）

- 开工现场发现浮窗 `com.phoenix.read` 位于 `frame=[Rect(35, 1236 - 1278, 1935)]`，覆盖预注册所述「y>1700、不入任何检测 ROI」前提及主界面按钮（Tap 656 1563）。
- 19:17:27 在正式采样前通过拖拽将该浮窗移回 `frame=[Rect(35, 2114 - 1278, 2813)]`（`06_overlay_restore.txt`、`07_after_overlay_restore.png`），恢复预注册环境常量；未改任何系统设置、未改 ROI/阈值/脚本/候选。此后浮窗位置保持恒定并逐样本记录。

## 5. 冻结检测器适用性先导（不计正式统计）

- 使用冻结脚本 `e4v2_perf.py` / `e4v2_detect.py` 原样跑 A/B 各一次先导（`preflight/pilot/`）：
  - pilotA：`app_ready=65`、`terminal_first=95`、`prompt_first=105`、`E2E_s=1.3333`（salmon 分支）；
  - pilotB：`app_ready=71`、`terminal_first=100`、`prompt_first=108`、`E2E_s=1.2333`（白色分支，提示符在 y≈355–415，落在冻结 WTOP ROI 内）。
- 说明冻结检测器在当前环境对两臂均有效，无需 amendment；先导数据不纳入正式功能/性能统计。
