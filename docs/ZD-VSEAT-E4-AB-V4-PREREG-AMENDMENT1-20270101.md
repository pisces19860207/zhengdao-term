# E4 v4 预注册修正案 1（AMENDMENT-1，2027-01-01）

时间：2027-01-01 21:32 +0800（**正式采样开始之前**，预飞阶段发现；尚未采集任何正式 F1–F15 或正式性能样本）
提交：随预注册冻结脚本一起新 commit（不改预注册原文）；预注册冻结 commit `2b61dd24` 之后、正式采样之前。

## 修改内容（仅采样驱动标识适配，不改协议/阈值/ROI/指标/检测器）

- 问题：v2/v3 冻结的 `e4v2_perf.py` 将 B 臂写死为 QA 包 `com.example.zhengdao.term.vseatqa` / `com.example.zhengdao.term.vseatqa/com.example.zhengdao.term.MainActivity`；v4 协议中 A、B 同为生产包 `com.example.zhengdao.term`（交替安装），预飞用 `e4v2_perf.py sample B` 时 `am start` 报 `Activity class {com.example.zhengdao.term.vseatqa/...} does not exist`，录像停留在桌面（预飞失败已记录，非正式样本）。
- 适配：
  1. 新增 `scripts/e4v4_perf.py` = `e4v2_perf.py` 逐字节复制后**仅改 2 行**：`COMP["B"]`、`PKG["B"]` 的包名 `.vseatqa` → `com.example.zhengdao.term`（A/B 同一组件，靠每样本前安装/校验身份与根目录/提示符区分）。
  2. 新增 `scripts/e4v4_fn.py` = `e4v2_fn.py` 逐字节复制后仅改 `PKG["B"]` 包名与设备目录 `e4abv2`→`e4abv4`（v4 证据目录），其余动作/坐标逻辑不变。
  3. 检测/统计脚本 `e4v2_detect.py`（`aa0454d7…ad8bf`）、`e4v2_detect_all.py`、`e4v2_dump_keys.py`、`e4v2_stats.py` 与 guest 脚本 10 个**保持与 v2 完全同一 blob**，不改一字。
- 采样流程、ROI、检测参数、冷置/录屏/点击时序、5 配对轮顺序 AB/BA/AB/BA/AB、通过线 `median(d) ≤ max(10%×median(A), 0.300s)`、F1–F15 判据与排除规则全部不变。
- 说明：预飞环境实测亮度 21（mode 1）、电量 100% AC、WiFi enabled（未修改系统设置）；每样本 `*_env.txt` 记录实际值作为环境常量，正式性能样本要求两臂同环境且逐样本可核对。
- 本修正案在**未看到任何正式结果前**提交；不涉及采样后改检测器/阈值/候选。
