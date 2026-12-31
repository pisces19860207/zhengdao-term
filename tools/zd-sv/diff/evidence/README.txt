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
