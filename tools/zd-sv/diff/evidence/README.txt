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
