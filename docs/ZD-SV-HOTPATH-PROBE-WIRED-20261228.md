DONE

# zd_sv 热路径 v2 · 固定探针 hotpath 接线补记（2026-12-28）

本补记只记录「把 `tools/zd-sv/hotpath-adv-test.c` 接进固定探针并重跑真机 App 域全量探针」这一轮；性能主判据与四臂数据仍属于前一轮 `5ff69ab`，本轮未改 `zd_sv.c`、未重跑四臂。

## 1. 提交链与范围

- 既有提交链（未重写）：`ed8c0df` 协议 → `71a0930` 实现 → `0cb7560` 对抗回归 → `2b52b16` 测量记录 → `5ff69ab` 最终报告。
- 本轮接线提交：`808bbafa7be6352ead3e4dffe9037204cfd4c768` — `test(zd-sv): wire hotpath adversarial regression into fixed probe`。
- 本补记文档提交：紧随 `808bbaf` 的 docs-only 本地提交（见 `git log` 最新一条；未 push）。
- 仅改固定探针允许的 3 个文件与本补记文档；没有改 `tools/zd-sv/zd_sv.c`、`tools/zd-sv/hotpath-adv-test.c`、冻结版探针原判定逻辑或任何库产物。
- `git diff 5ff69ab..HEAD -- tools/zd-sv/zd_sv.c`：无输出（exit 0）。

### `git show --stat --oneline 808bbaf`

```text
808bbaf test(zd-sv): wire hotpath adversarial regression into fixed probe
 tools/zd-sv/probe/build-probe.sh                   | 11 ++++-
 tools/zd-sv/probe/run-probe.sh                     | 21 +++++++-
 .../src/com/example/zdsvprobe/MainActivity.java    | 56 ++++++++++++++++++++++
 3 files changed, 85 insertions(+), 3 deletions(-)
```

## 2. 接线改动与 file:行

- `tools/zd-sv/probe/build-probe.sh:162-165`：按既有静态测试构建方式，为 arm64 与 x86_64 分别编译 `$OUT/$abi/zd_sv_hotpath_test`（`-O2 -static -pthread -s -Wl,-z,max-page-size=16384`，源文件 `tools/zd-sv/hotpath-adv-test.c`）；arm64 实际运行，x86_64 仅编译检查。`build-probe.sh:208,212` 将该测试二进制加入产物列表与 SHA-256 输出。
- `tools/zd-sv/probe/run-probe.sh:92`：把 `$OUT/$ABI/zd_sv_hotpath_test` 推到设备 stage。
- `tools/zd-sv/probe/run-probe.sh:117-118`：按 `zd_sv_review4/5/6_test` 同款方式写入 guest `files/rootfs/tmp/zd_sv_hotpath_test` 并 `chmod 755`。
- `tools/zd-sv/probe/run-probe.sh:130-135`：新增部署确认，`run-as` 检查 `test -x files/rootfs/tmp/zd_sv_hotpath_test`，缺位即 exit 1。
- `tools/zd-sv/probe/src/com/example/zdsvprobe/MainActivity.java:307-309`：正常 probe 的 Debian guest 测试段调用 `runHotpathGuest()`，返回值计入 `fails`；失败会使 `ALL_EXIT_OK=0`。
- `MainActivity.java:468-520`：`runHotpathGuest()` 以 `launcher, "/tmp/zd_sv_hotpath_test"` 在 App 域 guest 内实际执行，边输出边写入 `app_result.txt`；仅在退出码 0、`HOTPATH_ADV_OK`、`HOTPATH_ADV_FAILS=0`、`HOTPATH_ADV_CHECKS>=1019` 且 `HOTPATH_MT checks>=960 fails=0` 全部满足时输出 `ZD_SV_HOTPATH_REGRESS_OK`，否则输出 `ZD_SV_HOTPATH_REGRESS_FAIL=1` 并让 `fails++`。
- `tools/zd-sv/probe/run-probe.sh:164`：arm64 硬性标记新增 `HOTPATH_ADV_OK`、`HOTPATH_ADV_FAILS=0`、`ZD_SV_HOTPATH_REGRESS_OK`；`run-probe.sh:170-178` 额外解析并校验 `HOTPATH_ADV_CHECKS>=1019`、`HOTPATH_MT checks>=960 fails=0`，缺任一标记或数值不足即 exit 1。

## 3. 构建与探针命令

- 独立构建检查（工作树 `C:\Users\guoli\AndroidStudioProjects\wt-zd-sv-hotpath`）：

```bash
ANDROID_NDK_HOME=C:/Users/guoli/AppData/Local/Android/Sdk/ndk/27.2.12479018 \
  bash tools/zd-sv/probe/build-probe.sh C:/Users/guoli/AppData/Local/Temp/zd_r8_hotpath_probe_wired/buildcheck
```

- 真机 App 域完整探针（设备 `AD3J023824001723`，Android 17/arm64/4KB，同一 rootfs）：

```bash
ANDROID_SERIAL=AD3J023824001723 \
ANDROID_NDK_HOME=C:/Users/guoli/AppData/Local/Android/Sdk/ndk/27.2.12479018 \
  bash tools/zd-sv/probe/run-probe.sh C:/Users/guoli/AppData/Local/Temp/zd_r8_hotpath_probe_wired/probe_v2_wired
```

- 接线后构建的 arm64 `libzd_sv.so`：93,184 B / SHA-256 `2f29373170cde6a7602e20313b86c4c434e50797c66941b4f2c1e6fad812a92a`（与冻结 v2 库一致，hash 未变）；设备 `run-as` 读到的 `files/libzd_sv.so` 同为该 SHA-256。
- x86_64 `libzd_sv.so` 仍为 5,840 B / `25c4e64ce145c9318dfeb668965a45abce81571fa14513cefa976b876590a9e2`（仅编译检查）；x86_64 `zd_sv_hotpath_test` 为 440,816 B / `5ff0e2ab3c171c6d2adf6ca4efdd12f62aa2da1542f81907997f46e83f839a9d`（仅编译检查）；arm64 `zd_sv_hotpath_test` 为 440,456 B / `270404bf4f8f034b7d1fab5006caebdbf49c8a5909adc5fdf39753a81c81e18f`。
- 基准夹具 `libzd_bench.so`：432,776 B / `8fb472860d5d903b04824b193ec2d5433d64137b1d001b15f3e1e637a6ffb213`（与协议一致）。

## 4. 新 canonical 探针证据

- `app_result.txt`：`C:\Users\guoli\AppData\Local\Temp\zd_r8_hotpath_probe_wired\probe_v2_wired\app_result.txt`
  - 大小：15,722 B
  - SHA-256：`b3b4729484e0ca7e9dc5d9ff34582c805af5eaeabe8f586ba19b88ad5da46357`
- `run-probe` 完整日志：`C:\Users\guoli\AppData\Local\Temp\zd_r8_hotpath_probe_wired\probe_v2_wired.run.log`
  - 大小：21,840 B；SHA-256：`9ffce838cc8069ab1297bf16422c37fd564e3776efc10977f6855b9f14c9e83e`
- 探针 APK：`probe_v2_wired\zdsv-probe.apk`，418,499 B / `d44cf76f9ffd07374fd337e61f44094ce48cd6104775ea32ccf165dbe7f75971`。
- 探针退出码：`run-probe.sh` exit 0；末尾输出 `ZD_SV_APP_DOMAIN_PROBE_OK`。

### 完整关键读数（来自 canonical `app_result.txt`）

头信息：

```text
APP_ABI=arm64-v8a
APP_UID=10161
APP_DOMAIN=u:r:untrusted_app_34:s0:c161,c256,c512,c768
APP_SECCOMP=NoNewPrivs:	0;Seccomp:	2;Seccomp_filters:	1;
```

原有判定标记全部通过：

```text
ZD_SV_DEBIAN_SMOKE_OK
ZD_SV_FULL_ROOTFS_SMOKE_OK
ZD_SV_MT_SMOKE_OK
ZD_SV_SIG_REGRESS_OK
ZD_SV_USERPTR_REGRESS_OK
ZD_SV_REVIEW4_REGRESS_OK
ZD_SV_REVIEW5_REGRESS_OK
ZD_SV_REVIEW6_REGRESS_OK
ZD_SV_EXEC_SMOKE_OK
ZD_SV_GAPS_SMOKE_OK
ZD_SV_INSTALL_SMOKE_OK
ZD_SV_PATHS_SMOKE_OK
ZD_SV_PATHFUZZ_SMOKE_OK
ZD_SV_POLICY_SMOKE_OK
```

原有退出码与统计：

```text
DIAG_EXIT=0
BINDS_DUP_GUEST_EXIT=127
BINDS_DUP_HOST_EXIT=127
BINDS_ROOTFS_ALIAS_EXIT=127
TRUE_EXIT=0
ECHO_EXIT=0
BASH_C_EXIT=0
BUSYBOX_EXIT=0
SMOKE_EXIT=0
SMOKE_FULL_EXIT=0
SMOKE_MT_EXIT=0
SMOKE_EXEC_EXIT=0
SMOKE_GAPS_EXIT=0
SMOKE_INSTALL_EXIT=0
SMOKE_PATHS_EXIT=0
SMOKE_PATHFUZZ_EXIT=0
SMOKE_POLICY_EXIT=0
APT_EXIT=0
DPKG_EXIT=0
PYTHON_EXIT=0
PY_MP_EXIT=0
NODE_EXIT=0
NPM_EXIT=0
PY_SCRIPT_EXIT=0
UV_EXIT=0
PATHFUZZ_ROUNDS=420
PATHFUZZ_CASES=948
PATHFUZZ_COV_CELLS=501
PATHFUZZ_ESCAPE_MATRIX_OK=1
PATHFUZZ_BLOCKERS_OK=1
PATHFUZZ_GUEST_OPS_OK=1
POLICY_CHECKS=50
```

新增 hotpath 读数与门禁标记：

```text
HOTPATH_MT checks=960 fails=0
HOTPATH_ADV_CHECKS=1019
HOTPATH_ADV_FAILS=0
HOTPATH_ADV_OK
HOTPATH_ADV_EXIT=0
HOTPATH_ADV_PARSED_CHECKS=1019
HOTPATH_ADV_PARSED_MT_CHECKS=960
ZD_SV_HOTPATH_REGRESS_OK
ALL_EXIT_OK=1
PROBE_DONE=1
ZD_SV_APP_DOMAIN_PROBE_OK
```

逐项输出共 59 条 `HOTPATH_PASS`、0 条 `HOTPATH_FAIL`；`HOTPATH_INFO trailing_slash_legacy_parity rc=0 errno=17` 为冻结版既有词法归一化语义对照并通过。

## 5. 门禁负例验证（接线提交之后执行）

- 对象：`tools/zd-sv/hotpath-adv-test.c`。先在提交 `808bbaf` 后把原文件备份到 `C:\Users\guoli\AppData\Local\Temp\zd_r8_hotpath_probe_wired\neg\hotpath-adv-test.c.orig`（原文件 SHA-256 `56064be6d33559cb8702edabe21ffa3bb9ffa3e0f464b95ba82a1c40a618a6f9`）。
- 注入：在 `hotpath-adv-test.c` 的清理/汇总前临时加入 `g_fails++;`，使测试实际执行但输出失败。
- 负例命令：

```bash
ANDROID_SERIAL=AD3J023824001723 \
ANDROID_NDK_HOME=C:/Users/guoli/AppData/Local/Android/Sdk/ndk/27.2.12479018 \
  bash tools/zd-sv/probe/run-probe.sh C:/Users/guoli/AppData/Local/Temp/zd_r8_hotpath_probe_wired/neg/probe_negative
```

- 负例结果：`run-probe.sh` 退出码 **1**；stderr 明确报 `缺少标记: HOTPATH_ADV_OK`；负例 `app_result.txt` 中出现 `HOTPATH_ADV_CHECKS=1019`、`HOTPATH_ADV_FAILS=1`、`HOTPATH_ADV_BAD`、`HOTPATH_ADV_EXIT=1`、`ZD_SV_HOTPATH_REGRESS_FAIL=1`、`ALL_EXIT_OK=0`、`PROBE_DONE=1`，且没有 `HOTPATH_ADV_OK`/`ZD_SV_HOTPATH_REGRESS_OK`。
  - 负例 `app_result.txt`：15,727 B / `d892a4ab5675c5885913ee05d7ba8c6b68c13bddac9d155ef7346b426ad2fcd8`
  - 负例日志：21,950 B / `3687ae453bd4cbf787ce548d0771e3e17244d3c87119c018db4a58aa120835f8`
- 恢复：用 `Copy-Item -LiteralPath <备份> -Destination <原文件> -Force` 只恢复该单个文件（未使用 `git checkout -- .`）；恢复后文件 SHA-256 回到 `56064be6d33559cb8702edabe21ffa3bb9ffa3e0f464b95ba82a1c40a618a6f9`，`git status --short` 为空，`git diff --quiet -- tools/zd-sv/hotpath-adv-test.c` exit 0。
- 恢复后再次执行同一正例命令（输出目录仍为 `probe_v2_wired`），`run-probe.sh` exit 0，重新生成上述 canonical `app_result.txt`（15,722 B / `b3b4729484e0ca7e9dc5d9ff34582c805af5eaeabe8f586ba19b88ad5da46357`）。

## 6. 新增测试覆盖项

`hotpath-adv-test.c` 在 guest 内以当前构建的 v2 `zd_sv` 执行（真实 App 域，`LD_PRELOAD=files/libzd_sv.so`），覆盖：

- 基础 flags／尾随斜杠既有语义兼容（`HOTPATH_INFO trailing_slash_legacy_parity`）；
- 软链接创建、follow／lstat、`O_NOFOLLOW`／`O_EXCL`、目标变更、dangling、循环与 `readlink`；改名、删除、目录软链接引用变更；
- bind `/dev/shm`（含 01777 权限）、`/dev/null`、`/proc/status` 可读而 `/proc/attr/current` 拒绝、`..` 归一化；
- 相对 dirfd 的 `openat`／`fstatat`／`readlinkat`、软链接变更、`..`；
- 越界路径、宿主逃逸哨兵 `files/zd_sv_escape_guard`、长组件、深层缺失路径、符号链接逃逸；
- 错误 guest 指针的 EFAULT（stat/readlink/open）；
- 8 线程并发 960 项检查（改名／删除／软链接变更）；总计 `HOTPATH_ADV_CHECKS=1019`、`HOTPATH_ADV_FAILS=0`。

## 7. 明确未做项与边界

- 性能结论仍只属于 `5ff69ab` 那一轮：六场景 `v2/v1` 几何平均 0.6898、降耗 31.02%、6/6 场景 ≤0.85、`exec_100` 0.961x；本轮 `zd_sv.c` 与库未变，**未重跑四臂**，没有新的性能声明。
- 旧残余仍在：x86_64 仅编译检查、现代工具链矩阵未跑、16KB 运行时验证未跑、P1-C（`ZD_SV_REVIEW5` 中 `P1C_IO_PGETEVENTS_THREAD_ENOSYS` / `P1C_IO_PGETEVENTS_BLOCK_PATH_UNVERIFIED` 等旧口径）未改变。
- 冻结对象未动：`proto/zd-sv` 仍为 `f6cf121`；冻结代码 `0b849c0` + 文档 `baf7041`、冻结记录 `eb28de8`、tag `accept/20261228/zd-sv-prototype` 未动；`main`、`v0.2.7`、vPTY、主工作树 WIP 均未触碰。
- benchmark-only 分支 `bench/zd-sv-hotpath-20261228`（`809baae`）保持独立，未合并；`proto/zd-sv` 未合并；本轮未 push。

## 验收并入补记（2026-12-28）

- 本补记所示固定探针接线与 v2 热路径优化已通过验收并本地并入 `proto/zd-sv`：`git merge --ff-only perf/zd-sv-hotpath-20261228` 从 `f6cf121` 快进到 `77ec870`（`f6cf121 → ed8c0df → 71a0930 → 0cb7560 → 2b52b16 → 5ff69ab → 808bbaf → 77ec870`，无 merge commit）；并入后代码树 HEAD 为 `77ec870`，随后追加本轮 docs-only 状态更新提交（最终 `proto/zd-sv` HEAD 见 `git log` 最新一条）。上方第 7 节“`proto/zd-sv` 仍为 `f6cf121`／未合并”是接线当时的原始边界记录，保留不改；当前状态以本补记为准。
- **v2 是已验收并入 `proto/zd-sv` 的热路径优化版，不是新的冻结 tag**；v1 冻结对象（代码 `0b849c0`＋文档 `baf7041`、冻结记录 `eb28de8`、tag `accept/20261228/zd-sv-prototype`）仍未动。fixed probe canonical 结果不变（`%TEMP%\zd_r8_hotpath_probe_wired\probe_v2_wired\app_result.txt` 15,722 B / `b3b4729484e0ca7e9dc5d9ff34582c805af5eaeabe8f586ba19b88ad5da46357`，含 `HOTPATH_ADV_CHECKS=1019`、8 线程 960 项、`ZD_SV_HOTPATH_REGRESS_OK`、`ALL_EXIT_OK=1`、`PROBE_DONE=1`）；代码与测试树与本补记接线版本一致，本轮未重跑探针或四臂。下一步按既有 roadmap 进入契约固化前收口，再等契约固化后才进 vPTY；旧限制（x86_64 仅编译检查、现代工具链矩阵、16KB 运行时、P1-C、旧后端基准 tracer 参数、非安全沙箱、不能宣称替换 proot）均保留。