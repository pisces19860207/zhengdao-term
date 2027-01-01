DONE

# 证道终端 v0.2.8 生产 cutover 与发布（2027-01-02）

## 0. 回执

| 项 | 值 |
|---|---|
| 分支 / 工作树 | `release/zd-vseat-0.2.8-20270102` @ `619288a01b36ffc245107eae20337a1f053f5e08`（干净 release 工作树 `D:\zd-wt\wt-zd-vseat-release-20270102`）；主 checkout 的既有 WIP（`docs/FEATURE-LEDGER.md`、`.workbuddy/`、`.workbook/`、`docs/ZD-*` 未跟踪文件）全程未 stage/commit/revert/覆盖；未动 zhengdao 主仓 |
| 用户批准 | 用户明确批准生产 cutover（合入 main、正式默认引擎切换、发布）并选定 **0.2.8 / versionCode 29**；批准 push main、创建 `v0.2.8` tag 与 GitHub Release；不移动 `v0.2.7` tag/Release、不改 v0.2.7 资产。hostname 偏差经用户确认「先发 0.2.8，hostname 下版修」 |
| 合入方式 | `main` 由 `a7e99299a6f271711e0e21faa8defad78c5cf2ec` **快进（ff）** 到 `619288a`；`origin/main` 由 `0435f0968c46a895be4bbe637135ca269412e392` 更新为 `619288a`（push `0435f09..619288a`）；E4 v5 `46114ff` 与全部 E4/M6 历史保留，无 rebase/amend；原本地 main 领先 origin 的提交全部在历史内（`origin/main..main` 共 140 个提交） |
| 合入链 | `46114ff`（E4 v5）→ `1dc2640`（v5 review 文档 `docs/ZD-VSEAT-E4-AB-V5-REVIEW-20270101.md`）→ `8d414be`（merge `26bc6cb` v4 review 文档 `docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md`）→ `619288a`（`release: v0.2.8`；101 files changed, 1027 insertions(+), 4 deletions(-)，含两份 review、版本/README/PROVENANCE、证据目录） |
| 版本 | `versionCode = 29` / `versionName = "0.2.8"`；`app/build.gradle.kts` 仅此两行改动；`ENGINE_LEGACY=0` 常量、`ProotBinaries.PINNED`、库行为均未改 |
| 0.2.8 release APK | `app/build/outputs/apk/release/app-release.apk`：**12,001,059 B / SHA-256 `21ece653fc6e1b9612825a28d54f750637e2537d20454610ed308a85f51672c5`**；`com.example.zhengdao.term` / versionCode 29 / versionName 0.2.8；签名 `CN=Zhengdao, O=Zhengdao, C=CN`（证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`，RSA 4096，v2 scheme，`apksigner` Verifies；`zipalign -P16` Verification successful）；`aapt2 badging`：`package: name='com.example.zhengdao.term' versionCode='29' versionName='0.2.8'`；83 entries |
| 包内 native libs（4 个） | `libzd_jni.so` 14,225,448 B / `5d03c795723627940ba69dda7eae4cfe55d3960a55f2a6ef0c8a26bbf06a84da`；`libzd_sv_launch.so` 196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f`；`libzd_proot.so` 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4`；`libandroidx.graphics.path.so` 10,096 B / `41e9a793c43a0f4fddb19e33f346bace464f30f888ba7b9eaf96294ea115bfb6`；**无 `libzd_sv.so`、无 C oracle**；与 E4 v5 B 逐字节一致 |
| 默认引擎 | release `BuildConfig`：`VSEAT_PROD=true`、`VSEAT_QA=false`、`DEBUG=false`、`VERSION_CODE=29`、`VERSION_NAME="0.2.8"`；`ENGINE_VSEAT` 生产默认（无需 QA 开关），内嵌 `libzd_sv_launch.so`（含 `ZD_ENGINE_IMPL=rust-m5`，无 `_oracle_c`/`libzd_sv.so` 引用）；rootfs 未就绪 fail-closed 拒绝回退系统 shell |
| release-delta | 0.2.8 相对 E4 v5 冻结 B（0.2.7/28，`25ed7c09cd09fe76c500ece57cd6dd3954c45b72d2729910aba9d94d658ef8fe`，12,001,051 B）条目名集合完全相同，仅 3 条差异：`AndroidManifest.xml`、`classes.dex`、`assets/dexopt/baseline.prof`（版本字段所致）；native libs 哈希逐项相同 |
| 真机 release-delta | PASS（PGT-AN10 / Android 17 / API 37，SN `AD3J023824001723`）：官方 v0.2.7 真实 UI 授权 + 安装本地缓存 rootfs → 写入 marker → `adb install -r` 0.2.8 `Success`（`firstInstallTime` 保持 `2027-01-02 00:24:27`，`lastUpdateTime=00:27:41`，设备 base.apk SHA=`21ece653…`）→ 生产默认启动 `libzd_sv_launch.so`，无 proot/系统 shell，guest Debian 13.8、marker 保留；F14 100,000 行 SHA 一致；F8 路径①（选区复制→粘贴）通过；清理完成、rootfs 原件不变 |
| CI | run **`53167491742`**（`619288a`，event push，attempt 1）：`completed / success`；job `build`（25 steps）success、job `proot-integration-arm64`（5 steps）success；`build` 唯一 annotation 为 actions/upload-artifact@v5 的 Node.js 20 弃用 warning（非阻断）。仓库 push 触发 workflow 仅 CI（`hermes-offline` 仅 `hermes-v*` tag、`rootfs`/`fdroid-repo` 为 dispatch/release 触发） |
| tag / Release | 轻量 tag **`v0.2.8`** → `619288a01b36ffc245107eae20337a1f053f5e08`（已 push）；GitHub Release `v0.2.8` id `506681668` **published**（`published_at=2027-01-01T16:49:31Z`，draft=false，prerelease=false，target `619288a`）；资产 `zhengdao-term-0.2.8-arm64.apk` 12,001,059 B，GitHub asset digest `sha256:21ece653fc6e1b9612825a28d54f750637e2537d20454610ed308a85f51672c5` = 构建产物；`v0.2.7` tag/Release 未动 |
| F-Droid 同步 | fdroid-repo workflow run **`53168562403`**：`completed / success`（job `sync` 11 steps 全 success）；`fdroid-repo` 分支 `aefc6dd5493b779c6b9c4f5065c2dfc222ef8bfe` → `1ccd63f54869c347e1164f50e5edbfcebefe9159`（`fdroid-repo: publish 0.2.8 (versionCode 29)`）；索引含 0.2.8 / versionCode 29 与 APK SHA-256 `21ece653…72c5`（详见 §10） |
| Obtainium / 更新端 | GitHub Releases `latest` API 返回 `v0.2.8`（`draft=false`、`prerelease=false`）+ 唯一 arm64 APK 资产（12,001,059 B / digest 一致），与 `v0.2.7` 相同资产命名约定，可直接被 Obtainium 取到 |
| 结论边界 | 本单 DONE 覆盖 release 源/版本/构建/包内容/release-delta 真机升级/CI/tag/Release/fdroid 索引；**不**代表重跑了完整 E4 行为/性能线（E4 v5 仍为 0.2.7/28 冻结 B 的行为/性能验收，0.2.8 是经版本差异校验的发布产物） |

## 1. 用户批准与执行边界

- 任务文本由用户于 2027-01-02 下达：作为 zhengdao-term 生产 cutover / 发布执行者，执行已获批准的生产 cutover（合入 main、正式默认引擎切换、发布），版本 **0.2.8 / versionCode 29**；任何失败即停并报告，不发布。
- 执行期间用户插入提问：`localhost怎么不是0.2.7版的zhengdao了啊？你一起改了吧。`（发现 0.2.8 终端提示符为 `root@localhost` 而非 0.2.7 的 `root@zhengdao`）。核实原因：proot 路径由 `rust/core/src/guest_identity.rs` 固定 `GUEST_HOSTNAME = "zhengdao"`，vseat 路径未虚拟化 hostname；E4 v5 报告 AMENDMENT-2 已登记 B 提示符为 `root@localhost`。若在本轮修需改 Rust 源码并重编 `.so`，属于非版本代码改动（违反「仅版本差异」红线，需另立 E4 v6 重采样 + 独立复审）。经询问用户选择 **「先发 0.2.8，hostname 下版修」**：本版保持候选不变、`root@localhost` 作为已知偏差登记到 README/PROVENANCE/Release 正文，下一版本随新 E4 修复。
- 未做：不强推、不重置 main、不改 `v0.2.7` tag/Release、不删除旧证据、不 rebase/amend E4 提交、不提交主 checkout 他人 WIP、不提交 APK 大文件入库（Release asset 另存）。

## 2. 合入 main 与提交链

- 合并前实测基线：本地 `main=a7e99299a6f271711e0e21faa8defad78c5cf2ec`，`origin/main=0435f0968c46a895be4bbe637135ca269412e392`，`origin/main` 是 `main` 祖先（本地领先 10 个提交）；`main` 是 E4 v5 `46114ff7176ebadc6fff046cda3ecb3d55eae103` 的祖先（ff 可行）。
- release 分支构建：在干净工作树 `D:\zd-wt\wt-zd-vseat-release-20270102` 从 `46114ff` 建 `release/zd-vseat-0.2.8-20270102`：
  1. `git merge --ff-only review/zd-vseat-e4-ab-v5-20270101` → `1dc2640`（仅新增 `docs/ZD-VSEAT-E4-AB-V5-REVIEW-20270101.md`，113 行）。
  2. `git merge --no-edit review/zd-vseat-e4-ab-v4-20270101` → `8d414be`（merge `26bc6cb`，仅新增 `docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md`，121 行）。
  3. 版本两行 + README/PROVENANCE 版本文字 + 证据目录 → `619288a` `release: v0.2.8`。
- 合入：`git branch -f main release/zd-vseat-0.2.8-20270102`（`main` 未被任何工作树检出，主 checkout 在 `proto/zd-sv` 且带 WIP，未碰）；实测 `origin/main` 是 `main` 祖先、`46114ff` 与旧 `a7e99299` 均为 `main` 祖先；`git push origin main` 输出 `0435f09..619288a  main -> main`（快进，无强推）。
- 未改 E4 历史：`46114ff`、`26bc6cb`、`1dc2640`、`8d414be` 均可从 main 到达，哈希不变。

## 3. 版本字段与「仅版本差异」核对

- `app/build.gradle.kts` diff（`619288a` 唯一代码/配置改动，两行）：
  ```diff
  -        versionCode = 28
  -        versionName = "0.2.7"
  +        versionCode = 29
  +        versionName = "0.2.8"
  ```
- 最终 release 源（`619288a`）相对 E4 v5 源（`46114ff`）的全部差异文件（`git diff --name-status 46114ff 619288a`）：`M PROVENANCE.md`、`M README.md`、`M app/build.gradle.kts`、`A docs/ZD-VSEAT-E4-AB-V4-REVIEW-20270101.md`、`A docs/ZD-VSEAT-E4-AB-V5-REVIEW-20270101.md`，以及 `tools/zd-sv/diff/evidence/cutover-0.2.8-20270102/` 证据目录（102 个文件，MANIFEST 102 条）。**无任何 `.kt/.java/.rs/.so/.apk/Cargo*/.gradle/.kts/AndroidManifest` 源码/库/默认语义变化**；`ENGINE_LEGACY=0`、`ProotBinaries.PINNED`、`rust/` 与 `jniLibs` 均未动。
- 构建后 `terminal-core` release `BuildConfig`：`VSEAT_PROD=true`、`VSEAT_QA=false`、`DEBUG=false`（`evidence/.../build/BuildConfig_release_0.2.8.txt`），与 E4 v5 B 的编译期默认一致。

## 4. Release 构建与产物身份

- 构建：`pwsh -File build-lock.ps1 -Repo D:\zd-wt\wt-zd-vseat-release-20270102 -Heavy -TimeoutMin 40 -Run ":app:assembleRelease --offline --max-workers=2 --no-build-cache"` → **BUILD SUCCESSFUL in 3m 46s**，161 actionable tasks: 161 executed（日志 `evidence/.../build/release_build.log`）。使用仓库既有 release signing 配置/真实 release key，未改用 debug 签名。
- 单测：`:app:testDebugUnitTest :terminal-core:testDebugUnitTest --offline --max-workers=2` → **BUILD SUCCESSFUL in 1m 48s**；XML 汇总：app 24 files / 167 tests / 0 failures / 0 errors / 1 skipped；terminal-core 57 files / 438 tests / 0 failures / 0 errors / 94 skipped（`build/unit_test_xml_summary.txt`、`build/gradle_unit_tests.log`）。
- 静态门禁（提交前实跑，全 exit 0，日志 `evidence/.../gates/`）：安全门禁最终版 `gate_security_final.txt` 通过（Manifest 导出面 / 原生产物来源 / Kotlin 宿主边界 / 密钥与 CI 权限）；`gate_unsafe.txt` 601 处（462 处带 SAFETY，允许模块 24 个）；`gate_purity.txt` 通过；`gate_jnibridge.txt` 88 项一致；`gate_prootmatrix.txt` 61 syscalls / 63 PASS markers；`gate_declarations.txt` files=47；`gate_jni_signatures.txt` 88 个方法描述符一致。
- 产物身份（`apk/apk_identity_0.2.8.txt`、`apk/apksigner_0.2.8.txt`、`apk/zipalign_0.2.8.txt`、`apk/aapt2_badging_0.2.8.txt`）：
  - 文件：`app/build/outputs/apk/release/app-release.apk`，12,001,059 B，SHA-256 `21ece653fc6e1b9612825a28d54f750637e2537d20454610ed308a85f51672c5`，83 entries。
  - 签名：`apksigner verify --print-certs`：Verified using v2 scheme = true；Signer #1 DN `CN=Zhengdao, O=Zhengdao, C=CN`；证书 SHA-256 `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2`；公钥 SHA-256 `070621cb…f1f7`；RSA 4096。
  - 对齐：`zipalign -c -P16 -v 4` → `Verification successful`，`EXIT=0`。
  - aapt2：`package: name='com.example.zhengdao.term' versionCode='29' versionName='0.2.8'`，`minSdkVersion 36` / `targetSdkVersion 36` / `compileSdkVersion 37`。

## 5. APK 内容与 native libs 对照 E4 v5 B

| 项 | 0.2.8 / 29（本单） | E4 v5 冻结 B（0.2.7 / 28） | 一致 |
|---|---|---|---|
| APK 字节 / SHA-256 | 12,001,059 B / `21ece653…72c5` | 12,001,051 B / `25ed7c09…ef8fe` | 差 8 B（版本字段） |
| entries | 83 | 83 | 同名集合，无 only_in_028 / only_in_B |
| 差异条目 | `AndroidManifest.xml`（9020 B）、`assets/dexopt/baseline.prof`（5823 B）、`classes.dex`（2,964,208 B） | — | 仅 3 条（`apk/apk_delta_vs_E4v5B.txt`） |
| `libzd_jni.so` | 14,225,448 B / `5d03c795723627940ba69dda7eae4cfe55d3960a55f2a6ef0c8a26bbf06a84da` | 同左 | 逐字节一致 |
| `libzd_sv_launch.so` | 196,648 B / `d8193372e9ca73c7ec37544a2b5a3e5277fbe402186734de50f62fba3db10d0f` | 同左 | 逐字节一致 |
| `libzd_proot.so` | 785,960 B / `c65711968e70a0076d84392e1b3d333d36e8dfb3057f474c3ce862f68fcda6a4` | 同左 | 逐字节一致 |
| `libandroidx.graphics.path.so` | 10,096 B / `41e9a793c43a0f4fddb19e33f346bace464f30f888ba7b9eaf96294ea115bfb6` | 同左 | 逐字节一致 |
| `libzd_sv.so` / C oracle | 无 / 无 | 无 / 无 | 一致 |
| 生产默认 | `VSEAT_PROD=true` / `ENGINE_VSEAT` | 同左 | 一致 |

`apk/compare_apk.py` 逐条目 SHA-256 对比输出见 `apk/apk_delta_vs_E4v5B.txt`：`only_in_028 []`、`only_in_B []`、`changed_entries 3`。native libs 任一哈希变化即停发的红线未触发。

## 6. release-delta 真机升级验收

设备：荣耀 PGT-AN10，Android 17（API 37），SN `AD3J023824001723`；rootfs 原件 `/sdcard/Download/证道/rootfs/debian-13.8-base-arm64.tar.zst` 201,999,860 B / `da37be1dc4d1388c4ce3aae17cf98817e504712e23ba7b5415d918cbd0a341db`（测后复核不变）。摘要与原始证据：`evidence/.../device/`（`00_DEVICE_DELTA_SUMMARY.txt` 及 00–30 系列 txt/png/xml/日志、`guest_scripts/`、`host_scripts/`）。

- **旧包（官方 v0.2.7，非 0.2.8 冒充）**：`v0.2.7` Release 资产 `zhengdao-term-0.2.7-arm64.apk`，本机归档副本（`_zd-backup/zhengdao-term-v0.2.7-20261226-2044/release/`）SHA-256 `e3c3e39b682801668700ccec9bad03b5e905c04cbd6e0fa9458e078d171af5aa`（11,806,737 B）与 GitHub Release API `digest` 一致；同签名 `b93169f2…c86ec2`；`aapt2` 28/0.2.7；`zipalign -P16` OK。`00:22` 开工前无 `com.example.zhengdao.term` 包（`00_state_before.txt`）。
- **安装与准备（00:24–00:27）**：`adb install` 官方 0.2.7 `Success`，`versionCode=28/0.2.7`，`firstInstallTime=2027-01-02 00:24:27`（`01_install_old_027.txt`）。真实 UI：首启「去授权」→ 系统「所有文件访问权限」开关置为 checked（`04`/`05`）→ 返回主界面点「打开终端并安装环境」→ 本地缓存归档安装完成，标题 `证道 - Debian 13.8`，提示符 `root@zhengdao:~#`（`06`–`08`）。旧版写 marker `/root/cutover_delta_marker.txt`=`CUTOVER_DELTA_MARKER 13.8 1798820832`；`out_old.txt`：`DEBIAN=13.8`、`TTY=/dev/pts/0`、`STTY=29 48`、`MAPS_PROOT=5`、`MAPS_LIBZDSV=0`；`ps -A`：app 21810 → `libzd_proot.so` 22394 → 22402（`09`/`10`）。
- **`adb install -r` 升级 0.2.8（00:27:39）**：`Success`；`versionCode=29/0.2.8`；`lastUpdateTime=2027-01-02 00:27:41`；**`firstInstallTime` 保持 `2027-01-02 00:24:27`**；设备 `base.apk` SHA-256 `21ece653…72c5`（`11_upgrade_028.txt`）。
- **生产默认新链（00:28）**：主界面显示「版本 0.2.8」、步骤 2/3 已完成（rootfs 保留，`13_028_main*`）；打开终端标题 `证道 - Debian 13.8`；`ps -A`：app 23064 → 子进程 23192 **`libzd_sv_launch.so`**，无 `libzd_proot.so`、无 `/system/bin/sh` 会话主体（`14_028_ps_fresh.txt`）。
- **guest 复核**（`15_028_check_out.txt`）：`DEBIAN=13.8`、`MARKER=CUTOVER_DELTA_MARKER 13.8 1798820832`（旧版写入，跨升级保留）、`TTY=/dev/pts/0`、`STTY=32 48`、`MAPS_LIBZDSV=4`、`MAPS_LIBZDSV_LAUNCH=4`、`MAPS_PROOT=0`，4 段 maps 原始路径全部指向 APK 内 `lib/arm64/libzd_sv_launch.so`，`/.zhengdao-rootfs-ok` 存在；`/proc/self/environ` 不可读（与 E4 v5 一致）。
- **F14 大输出**（`16_028_f14_bigout_check.txt`）：`seq 1 100000` 回显并落盘 `big_tee.txt`，100,000 行，SHA-256 `b2bc7d3f8b652d2ec96865b68ad8f80e22cca174abe1aed7889e242a747d590f`，与宿主参考及 E4 v4 记录一致。
- **F8 路径①（选区工具条复制 → 粘贴）**：长按输出行 `F8_DELTA_CHECK` → 工具条「复制」（`21_f8_longpress.png`）→ Toast「已复制 14 个字符」（`25_f8_copy2_toast.png`，logcat `HnCollectCenter` 剪贴板 text=`F8_DELTA_CHECK`）；输入 `echo ` → 长按 → 「粘贴」（`26_f8_sel_for_paste.png`）→ Toast「已粘贴 14 个字符」（`27_f8_paste_toast.png`）→ 回车再次输出 `F8_DELTA_CHECK`（`28b_f8_result.png`）。
- **过程说明**：截屏取证期间第三方浮窗 `com.phoenix.read`（左下角悬浮视频窗）遮挡终端，测试期间执行 `am force-stop com.phoenix.read` 临时关闭（未改系统设置/未清其数据）。
- **清理**（`29_guest_cleanup.png`、`30_final_state.txt`）：guest `rm -f /root/cutover_delta_marker.txt /workspace/cutover/out_*.txt`；设备侧 `/sdcard/Download/证道/cutover`、`/sdcard/Download/证道/e4abv2`、`/sdcard/cutover_ui.xml`、`/data/local/tmp/cutover_stage` 已删；rootfs 原件完整；生产 0.2.8 保留在设备（终态无 proot 残留进程）；`device-lock.ps1 -Release` 已释放（`FREE`）。
- **已知偏差（用户确认下版修）**：vseat 路径未虚拟化 guest hostname，提示符为 `root@localhost`（0.2.7 proot 为 `root@zhengdao`）；E4 v5 AMENDMENT-2 已登记 B 为 `root@localhost`。

## 7. E4 v5 / v4 口径引用

- E4 v5 报告 `docs/ZD-VSEAT-E4-AB-V5-20270101.md`（`46114ff`，首行 DONE）：冻结 B = M6c `b489544` 构建产物 0.2.7/28 `25ed7c09…ef8fe`（12,001,051 B）；A = `main a7e99299` 重建 0.2.7/28 `41b5ceb8b8aaf8222291c032b19cc870a725611e6ba6fe0e42622e5d043a37d8`（11,802,181 B）；性能线脚本强制 AB/BA/AB/BA/AB、原始时间戳独立核验，冻结检测器主指标 `median(B−A) = −0.2666 s ≤ 0.3000 s` → PASS；功能线按 §2 继承 v4 复审已核 F1–F15 全 PASS（含 F8 两臂两路径），预飞复核继承条件成立。
- E4 v5 独立复审 `docs/ZD-VSEAT-E4-AB-V5-REVIEW-20270101.md`（`review/zd-vseat-e4-ab-v5-20270101 @ 1dc2640`）：**候选级 PASS**，列 N1–N6 非阻断注记。
- E4 v4 `docs/ZD-VSEAT-E4-AB-V4-20270101.md`（`81989e9` 更正后首行 FAIL）：独立复审 `review/zd-vseat-e4-ab-v4-20270101 @ 26bc6cb` 阻断 B1（性能执行顺序违反预注册），**FAIL 保留不改判**；v4 原始证据零改动。
- **口径声明**：E4 v5 仍是 **0.2.7/28 冻结 B** 的行为/性能验收；0.2.8/29 是经「仅版本差异 + release-delta 真机升级」校验的**发布产物**，本单不把它伪装成新的完整 E4，也不改写 v4/v5 结论。
- LIMITED L1–L6（沿用 E4 口径，不计 PASS/FAIL）：L1 `top`/procps（guest `/proc` 为宿主 passthrough）；L2 `/dev/pts` 遍历 EACCES；L3 `realpath /sdcard`；L4 `id` 补充组为宿主补充组；L5 `uname` 显示宿主内核；L6 真实 agent CLI NOT_RUN。

## 8. CI

- 推送 `619288a` 后该 commit 的 workflow runs：仅 **CI** 一个（仓库 `.github/workflows/` 中 `hermes-offline` 仅 `hermes-v*-linux-arm64` tag 或 dispatch 触发、`rootfs` 仅 dispatch、`fdroid-repo` 仅 release published；无独立的 readings/docs push workflow）。
- run **`53167491742`**（https://github.com/pisces19860207/zhengdao-term/actions/runs/53167491742）：
  - 结论：`completed / success`（attempt 1，创建 2027-01-01T16:40:37Z，更新 16:46:21Z）。
  - job `build`（164641749528）：`success`，25 steps 全部 success：Debug APK 编译、Gradle 单元测试、Rust 核心单测、soak、proot syscall 矩阵门禁、aarch64 交叉编译与导出符号校验、语言纯度、unsafe 边界、JNI 桥清单、JNI 描述符、安全边界门禁、入库 `.so` 16KB 页对齐、许可证三件门禁等。
  - job `proot-integration-arm64`（164641749184）：`success`（ubuntu-24.04-arm，PRoot aarch64 集成测试）。
  - annotations：`build` 1 条 `warning`（`Node.js 20 is deprecated. … actions/upload-artifact@v5 …`，CI 基础设施告警，非阻断，与代码无关）；`proot-integration-arm64` 0 条。
- CI 通过后才创建 tag 与 Release。

## 9. tag / Release / 资产校验

- 本地与远端 tag：轻量 tag `v0.2.8` → `619288a01b36ffc245107eae20337a1f053f5e08`（与 `v0.2.7` 同为轻量 tag 风格）；`git push origin v0.2.8` → `[new tag] v0.2.8 -> v0.2.8`。`v0.2.7` 仍指向 `e49fad417676236032cf87ac959ded5a24fbb183`，未移动。
- GitHub Release `v0.2.8`：先以 draft 创建（id `506681668`），上传资产后 PATCH 发布（`published_at 2027-01-01T16:49:31Z`；draft=false、prerelease=false、make_latest；`target_commitish` 解析为 `619288a…`）。正文含：Rust vseat 生产默认说明、E4 v5 独立复审 PASS / E4 v4 FAIL 保留、release-delta 验收、已知偏差 `root@localhost`、LIMITED L1–L6、APK/SHA/签名/版本/libs 哈希、本地测试数、真机升级、CI run。
- 资产核对（发布后 API 复核）：`zhengdao-term-0.2.8-arm64.apk`，size **12,001,059**，`digest=sha256:21ece653fc6e1b9612825a28d54f750637e2537d20454610ed308a85f51672c5`，`state=uploaded`，下载地址 `https://github.com/pisces19860207/zhengdao-term/releases/download/v0.2.8/zhengdao-term-0.2.8-arm64.apk`；与构建产物字节/SHA/版本（29/0.2.8）/签名（同证书）一致。
- `v0.2.7` Release（id `498429273`）及其资产未修改。

## 10. F-Droid 与 Obtainium

- `fdroid-repo` workflow（`.github/workflows/fdroid-repo.yml`）由 `release: published` 触发：run **`53168562403`**（创建 2027-01-01T16:49:33Z，完成 16:50:11Z）：`completed / success`，job `sync`（164645147260）11 steps 全 success：解析目标 tag `v0.2.8`、读取 versionCode 29 / versionName 0.2.8、下载 Release APK（一次成功）、生成索引、重签索引 jar、提交并推送 `fdroid-repo`。
- 同步提交：`fdroid-repo` 分支 `aefc6dd5493b779c6b9c4f5065c2dfc222ef8bfe` → `1ccd63f54869c347e1164f50e5edbfcebefe9159`（`fdroid-repo: publish 0.2.8 (versionCode 29)`，2027-01-01T16:50:05Z）。索引复核：`index-v1.json` 与 `index.xml` 均含 `com.example.zhengdao.term` / versionName `0.2.8` / versionCode `29` / apkName `com.example.zhengdao.term_29.apk` / hash `21ece653fc6e1b9612825a28d54f750637e2537d20454610ed308a85f51672c5` / signer `b93169f211c6b3d9fdae36b2c614c23bef28eae3582e4d8bca0657c27ac86ec2` / size 12,001,059 B；`0.2.7`（28）仍在列；`fdroid/repo/com.example.zhengdao.term_29.apk` 已入库 12,001,059 B；`index-v1.jar` 经 `jarsigner -verify` 「jar 已验证」（自签名仓库证书，符合既有配置）。
- Obtainium / 更新端：GitHub Releases `latest` 指向 `v0.2.8`（非 draft/非 prerelease），唯一 arm64 APK 资产与 `v0.2.7` 同命名模式（`*-arm64.apk`），Obtainium 以 GitHub Releases 为源可直接发现 0.2.8/29；F-Droid 源版本以 `fdroid-repo` 分支索引为准。未在 Obtainium App 内做实机点更新（见 §11）。

## 11. 已知偏差、LIMITED 与未做项

- 已知偏差：guest hostname 未虚拟化 → 提示符 `root@localhost`（0.2.7 为 `root@zhengdao`）；已登记 README/PROVENANCE/Release 正文，用户确认下一版本随新 E4 修复；本版不改候选。
- LIMITED L1–L6 未变（见 §7）。
- 未做 / 不在本单范围：
  1. 未重跑完整 E4 F1–F15 功能线与性能线；真机只做 release-delta 最小回归集（升级保留、0.2.8/29 版本、生产默认 `libzd_sv_launch.so`、无 proot/系统 shell、guest Debian 13.8、F14、F8 路径①复制→粘贴、清理）。F8 另一路径未在本轮复验（E4 v4 复审已核两臂两路径）。
  2. 未在 Obtainium App 或 F-Droid 客户端内实机点更新/安装 0.2.8；只核到 GitHub Releases API 与 `fdroid-repo` 索引/提交。
  3. 未做多设备/多 Android 版本/多 rootfs 重验；LIMITED L6 真实 agent CLI 仍 NOT_RUN。
  4. 未改 `ENGINE_LEGACY=0`、`PINNED`、库行为、发版策略、主仓 zhengdao。
- 残余风险：vseat 生产默认链路的完整行为/性能结论仍以 E4 v5（0.2.7/28 B）为准；0.2.8 仅版本差异 + delta 升级证据；hostname 行为与 0.2.7 不同（`root@localhost`）；本轮 fdroid-repo 同步与索引签名已验证通过（§10）。

## 12. 证据与 MANIFEST

- 证据目录：`tools/zd-sv/diff/evidence/cutover-0.2.8-20270102/`（不覆盖旧证据；已随 `619288a` 入库；APK 大文件不入库，Release 资产另存）。
- `MANIFEST.sha256`：102 条（含文本/PNG 证据、`apk/` 对比、`build/` 日志、`gates/` 门禁、`device/` 真机证据与脚本），统一 LF 后重建并 `sha256sum -c --quiet` 通过。
- 关键文件：`apk/apk_identity_0.2.8.txt`、`apk/apk_delta_vs_E4v5B.txt`、`apk/apk_0.2.8_entries.sha256`、`apk/apk_E4v5B_entries.sha256`、`build/BuildConfig_release_0.2.8.txt`、`build/release_build.log`、`build/unit_test_xml_summary.txt`、`gates/gate_*.txt`、`device/00_DEVICE_DELTA_SUMMARY.txt` 及 00–30 号原始证据。
- 证据来源工作区（未入库）：`D:\zd-wt\evidence-cutover\`（原始采集与整理脚本）、`D:\zd-wt\device\`（新旧 APK 副本与 adb 驱动脚本）。
- 报告日期：2027-01-02（+08:00）。报告本文件随 release 分支后续 docs 提交入 main。
