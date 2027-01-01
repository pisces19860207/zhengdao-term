证据说明（独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝）
=====================================================================

本目录固化 M2 收口（2026-12-31）的原始差分证据。均为文本快照，可用
`tools/zd-sv/diff/run-policy-diff.sh` 在同一真机环境复现。

- policy_extract.inc   C oracle 函数文本：run-policy-diff.sh 从
  tools/zd-sv/zd_sv.c 按行号原样提取（935-1116、1213-1391、2009-2020、
  2103-2128、6465-6582；基线 cfcaa69 的 9,530 行源码，M2 未改该文件），
  未做任何语义改写。SHA-256 = 8fb53b6f42527f0b1248dfaf852ee610ea5209c93d85e19ba419ff316aaf18ec
- c_result.txt / rust_result.txt：C harness 与 rust/zd_sv
  zd_sv_policy_driver 在真机 AD3J023824001723（shell 域）按
  policy-corpus.txt（202 行 / 175 用例）同输入的逐例输出，二者逐字节一致
  （SHA-256 均 = cba5d918fc25749f4034cadebaaf8fd84e28c2f028cc365d078f854f4c42f0c4），
  run-policy-diff.sh 输出 POLICY_DIFF_OK cases=175。
- 复现命令：ANDROID_NDK_HOME=<ndk r27.2> bash tools/zd-sv/diff/run-policy-diff.sh
  （需 adb 真机在线；无设备时脚本输出 NOT_RUN，不伪造）。

注意：本目录证据只覆盖 M2 决策层（55 项 smoke-policy 检查的 policy/util
决策 + 词法/内部 fd 行为）。43 项 M3+ 接线层检查（fd 虚拟视图/变体路径
解析/magic-link reopen 等）不在本证据范围内，见
docs/ZD-VSEAT-RUSTIFY-PHASE2-M2GATE-AMENDMENT-20261231.md（待批草案）。

M3（resolve Rust 化 + 行为门禁）证据（2026-12-31，真机 AD3J023824001723）：
- m3_c_baseline_app_result.txt   C 基线全量 app_result（b983ff3 探针，C 引擎）：
  PATH_OK=114 / PATHFUZZ_CASES=950(COV_CELLS=503,NOVEL=142,ESCAPE=211) / POLICY_CHECKS=98；
  SHA-256 38bf0e5dc6af0b8ce4cad8a0c71370ec83d53223587d3ad1584e78517bdeb1f0。
- m3_rust_path_app_result.txt    Rust resolve 混合构建（ZD_RESOLVE_RUST）全量
  run-probe app_result：三套件区块与 C 基线逐行一致；SHA-256
  0d97bd6c79aa99b087f59ed0ccfab362fa114f00b246588186c88e9c11e424eb。
- m3_rust_path_run_probe.txt     该次 run-probe 完整日志（含 build-probe 构建标识
  ZD_RESOLVE_IMPL=rust-resolve-m3、ZD_RS_EXPORTED_SYMBOLS=38、ZD_ORACLE_C_SYMBOLS=36、
  文件 SHA-256、固定硬门标记结果与最终 ALL_EXIT_OK=0/缺 ALL_EXIT_OK=1）。
- m3_rust_path_direct_{paths,pathfuzz,policy}.out 与
  m3_c_oracle_recheck_direct_{paths,pathfuzz,policy}.out：同机直跑三套件原始输出，
  两臂逐字节一致（PATH_OK=114 / 950(503,142,211) / POLICY_CHECKS=98）。
- m3_c_rust_direct_suite_diff.txt 对照汇总（构建哈希、读数、run-probe 说明、缺陷复记）。
- 复现对照：python3 tools/zd-sv/diff/m3-compare-readings.py <c_app_result> <rust_app_result>。

M4（exec/ELF + vfork + userptr 依赖）证据（2026-12-31/2027-01-01 夜，真机 AD3J023824001723）：
- m4_rust_path_app_result.txt   Rust 路径（resolve+exec 均 Rust 混合构建，arm64/libzd_sv.so
  SHA-256 f813fdee…51de，标识 ZD_EXEC_IMPL=rust-exec-m4）全量 run-probe app_result：
  EXEC_OK 44 / malformed 19 / PATH_OK 114 / PATHFUZZ 950(503,142,211) / POLICY 98 全同读数；
  SHA-256 d802ae7355a97a278465cb7509850fba01b3bf480074e4cbb2810fc2845f14b4。
- m4_c_oracle_app_result.txt    C oracle 臂（ZD_RESOLVE_IMPL=c ZD_EXEC_IMPL=c，lib 133,560 B
  928d0a19…0586）同机全量 run-probe：同读数；SHA-256 1415d579…56b8。
- m4_rust_path_run_probe.txt / m4_c_oracle_run_probe.txt  两臂完整 run-probe 日志（含构建标识、
  符号计数、文件哈希、固定硬门结果、ALL_EXIT_OK=0 环境项说明）。
- m4_c_rust_suite_diff.txt     对照汇总（两臂构建哈希/符号/体积、逐项读数、体积跟踪与复现命令）。

M4.5/M5a（虚席 guest 桥 zd_sv::vseat）证据（2027-01-01，真机 AD3J023824001723，rootfs debian-13.8-base-arm64）：
- m45_rust_path_app_result.txt   Rust 路径（ZD_RESOLVE_IMPL=rust ZD_EXEC_IMPL=rust ZD_VSEAT_IMPL=rust，
  arm64/libzd_sv.so 1,398,472 B，SHA-256 9097f4db9a1914c28018b2a348cb4268dbb245ba4314e3f325f2bb3935ec2328，
  标识 ZD_RESOLVE_IMPL=rust-resolve-m3 / ZD_EXEC_IMPL=rust-exec-m4 / ZD_VSEAT_IMPL=rust-vseat-m45）全量
  run-probe app_result：ZD_VSEAT_CASE 51/51 PASS、ZD_VSEAT_SUITE failed_cases=0 all_pass=1、
  ZD_VSEAT_HOST_EXIT=0、7 项 T35A *_HARD_GATE_OK 全在、ZD_VSEAT_*_FAILS=0（4 类）与
  ZD_VSEAT_SEAT_LOST_FAIL_CLOSED_OK/STATIC_RAW/TTY_IDENTITY/EXEC_SEAT/HOST_SURVIVED 全在、无
  ZD_VSEAT_FAIL:/ZD_VSEAT_ASSERT_FAIL；M3/M4 回归 PATH_OK 114 / PATHFUZZ 950(503,142,211) /
  POLICY 98 / EXEC_OK 44（malformed 19）；SHA-256 9f0e383450781639a6957e6914257b5397a589d7c25d24fb26001cb36427127f。
- m45_c_oracle_app_result.txt    C oracle 臂（ZD_RESOLVE_IMPL=c ZD_EXEC_IMPL=c ZD_VSEAT_IMPL=c，
  arm64/libzd_sv.so 133,720 B，SHA-256 53987072644c5309026a6a8875707fa1d628ac5023c432c2c0f5dbc7c368765f，
  标识三处 oracle-c，ZD_RS_EXPORTED_SYMBOLS=0）同机全量 run-probe：同读数（51/51、4 类 FAILS=0、
  7 项 HARD_GATE_OK、114/950/98/44/19）；SHA-256 c510e19d5bd0847936d38c5df6b0b663530cd10008654cc3acc0eda450860c7f。
- m45_rust_path_run_probe.txt / m45_c_oracle_run_probe.txt  两臂完整 run-probe 日志（含构建标识、
  符号计数 ZD_RS_EXPORTED_SYMBOLS=70 / ZD_ORACLE_C_SYMBOLS=129（Rust 臂）、文件哈希、固定硬门结果、
  两臂共有 ALL_EXIT_OK=0（缺 ALL_EXIT_OK=1，原因为既有 node24/node26/VPATH 环境缺口）说明）。
- m45_c_rust_suite_diff.txt     对照汇总：m45-compare-readings.py 输出（M45_COMPARE_RESULT=OK）、
  141 项 run-probe 固定硬门标记覆盖（两臂缺失集合一致=28 项既有环境项；M4 基线亦同）、规范化 vseat
  读数行 359 行两臂完全一致、原始 app_result 差异仅噪声、两臂构建哈希/符号/体积。
- 复现对照：python3 tools/zd-sv/diff/m45-compare-readings.py <c_app_result> <rust_app_result>。
- 开发期缺陷（已修复并记入报告）：首版 handle_ppoll_syscall 回写 guest pollfd 数组时误写整个
  mmap 页（4096 B）而非 nfds*8 字节，导致 guest 栈越界 EFAULT、ppoll 全部 -1 并连带 epoll/tui_watch
  失败；改为写 `&map.as_slice()[..bytes]` 后真机直跑 51/51 PASS、两臂 run-probe 同读数。

M5（2027-01-01，真机 AD3J023824001723，rootfs debian-13.8-base-arm64，HEAD bae3497）：
- m5_pure_app_result.txt / m5_oracle_app_result.txt  两臂全量 run-probe app_result：
  pure 臂 `ZD_ENGINE_IMPL=pure`（纯 Rust cdylib 943,392 B / `53681f137edf…9313`，标识
  `ZD_ENGINE_IMPL=rust-m5`，`_oracle_c` 0，QA `libzd_sv.so` 逐字节同 SHA）；oracle 臂
  `ZD_ENGINE_IMPL=oracle`（133,720 B / `53987072644c…765f`，三处 `oracle-c`）。
  两臂均 51/51 PASS、7/7 T35A HARD_GATE_OK、4 类 FAILS=0、PATH_OK 114 /
  PATHFUZZ 950(503,142,211) / POLICY 98 / EXEC_OK 44(malformed 19)、PROBE_DONE=1。
- m5_pure_run_probe.txt / m5_oracle_run_probe.txt / m5_build_pure.txt / m5_build_oracle.txt
  两臂完整 run-probe 日志与构建日志（141 项固定硬门标记、缺失集合均 28 项 M4.5 已知环境项、
  0 新增）。
- m5_compare.txt      `m45-compare-readings.py <oracle> <pure>` 输出 `M45_COMPARE_RESULT=OK`、
  规范化 vseat 359 行 only_c=0 only_r=0，附缺失集合汇总。
- m5_library_evidence.txt   两枚库字节数/SHA/标识/符号/ELF 对齐、设备/rootfs/HEAD/时刻。
- 复现对照：ZD_ENGINE_IMPL=pure|oracle bash tools/zd-sv/probe/run-probe.sh <out-dir>；
  python3 tools/zd-sv/diff/m45-compare-readings.py <oracle_app_result> <pure_app_result>。
