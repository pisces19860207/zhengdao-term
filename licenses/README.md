# 许可证正文（licenses/）

> **P3/P4（2026-12-17）**：proot 四件套（GPL-2.0 / LGPL-3.0 / BSD-3）已整体移除并改为自研
> `libzd_proot.so`；`zstd-jni`（BSD-2-Clause / BSD-3-Clause）也已移除，zstd 改由自研 Rust 核心
> （纯 Rust `ruzstd`）解压。对应 `GPL-2.0.txt` / `GPL-3.0.txt` / `LGPL-3.0.txt` / `BSD-3-Clause.txt` /
> `BSD-2-Clause.txt` / `BSD-3-Clause-zstd.txt` 六份正文随之退役删除。终端仿真核心切换为独立实现
> `rust/vt` 后，新增 Unicode Data Files 许可正文。本目录现保留 Apache-2.0 正文、
> Unicode License V3 正文与 NOTICE 汇总；原 OkHttp 内置 Public Suffix List 的
> `MPL-2.0.txt` 已随 P5 第 24 项（去 OkHttp/Okio）删除。
> **2027-01-02（v0.2.9 起）**：自研 `libzd_proot.so` 与内核 PTY 已冻结并切离 APK，不再随包；
> 当前随包自研原生库为 `libzd_jni.so` 与 `libzd_sv_launch.so`。
>
> **这个目录是什么**：本仓**随分发物提供**的第三方许可证正文。凡是聚合进本 App 的组件，
> 其许可证要求的**文本副本**放在这里，逐份可核（Apache-2.0 第 4(a) 条、GPL/LGPL 第 3 条、
> BSD 系 2/3-Clause 的「复现声明」要求）。Apache-2.0 第 4(d) 条要求的 **NOTICE 归属声明**
> 也在本目录（`NOTICES.txt`，照录上游原文）。
> **谁需要哪份正文**：见仓库根 [`THIRD-PARTY-LICENSES.md`](../THIRD-PARTY-LICENSES.md)。
> **来源与改动登记**：见仓库根 [`PROVENANCE.md`](../PROVENANCE.md)。

## 一、正文清单（与证道主仓同一批取回，逐字节相同）

| 文件 | 许可证 | 覆盖的组件 | 字节数 | 行数 | SHA256（小写） |
|---|---|---|---|---|---|
| [`Apache-2.0.txt`](Apache-2.0.txt) | Apache License 2.0 | AndroidX / Compose / Kotlin（含 `graphics-path`）；rustls / rustls-platform-verifier / ring（Apache-2.0/MIT/ISC 部分）；Rust 依赖 crate（Apache-2.0/MIT 部分） | 11,358 | 202 | `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30` |
| [`UNICODE-LICENSE.txt`](UNICODE-LICENSE.txt) | Unicode License V3（Unicode Data Files） | `rust/vt` 显示宽度区间表（由 Unicode Character Database 15.1.0 生成，`rust/vt/src/wcwidth_tables.rs`） | 1,994 | 38 | `8fa201617d2c10c64205a88903dfac046417e6b95748e36b492026fbc38c5b94` |
| [`NOTICES.txt`](NOTICES.txt) | 第三方 NOTICE 汇总（**不是**许可证全文） | 当前无随包 NOTICE；历史存档：Commons Compress 与 OkHttp Public Suffix List 的 NOTICE（均已从依赖移除，仅保留归属记录） | 2,907 | 49 | `c1dd49111fc6b1126c493c292244aa24d4d5af6de78d77e78e70051547f6375d` |

### 不放在本目录、但同样是「随附正文」的两份

| 正文 | 位置 | 覆盖 | 字节数 | SHA256（小写） |
|---|---|---|---|---|
| SIL OFL 1.1 | [`app/src/main/assets/fonts/OFL.txt`](../app/src/main/assets/fonts/OFL.txt) | JetBrains Maple Mono（终端默认字体） | 4,572 | `6728aae70e0be6316b28681c5a806827b4d7daafe45fb767b932c790216c2533` |
| 第一方声明 | [`../LICENSE`](../LICENSE) | 本仓自写代码（专有 / 保留所有权利）；随 APK 复制为 `app/src/main/assets/licenses/LICENSE.txt` | 见文件 | 见文件 |

> 字体那份**故意留在字体同目录**：OFL 的惯例是「正文随字体一起分发」，而它在本仓是
> assets 资源、不是第三方组件目录。

## 二、校验

```bash
cd <仓库根>
sha256sum licenses/*.txt app/src/main/assets/fonts/OFL.txt     # 与上表逐一比对
```

`.gitattributes` 里 `* text=auto eol=lf`，所以任何平台检出后字节数一致；
若对不上，先 `git ls-files --eol licenses` 看属性是否生效，**不要改上表的数字去迁就工作区**。

## 三、装配与阅读状态

1. 正文已装配进 APK：`app/src/main/assets/licenses/` 下随包携带第一方 `LICENSE.txt`（对应仓根 `LICENSE`）与第三方 `THIRD-PARTY-LICENSES.md`、
   `Apache-2.0.txt`、`UNICODE-LICENSE.txt`、`NOTICES.txt`，字体 `OFL.txt` 随 `app/src/main/assets/fonts/` 打包；
   单测（`TermSettingsGateTest`）与 CI 会解包 APK 核对副本与仓根逐字节一致。
2. App 内「设置 → 查看随包许可证」阅读页会依次读取并展示第一方 `LICENSE` 与上述第三方完整正文。
3. 改动本目录正文或第一方 `LICENSE` 时，必须同步更新 `app/src/main/assets/licenses/` 副本与 `THIRD-PARTY-LICENSES.md`。

## 四、维护规则

1. 新增聚合进 APK 的第三方组件 ⇒ 先确认它要哪份正文，正文放进本目录，**同步更新上表**
   （字节数、行数、SHA256），并在 `THIRD-PARTY-LICENSES.md` 加一行。
2. 正文一律取官方原文，不自行排版、不改换行、不加 BOM。
3. 升级组件版本 ⇒ 复核许可证是否变更；换正文则同步更新摘要。
4. 本目录只放**正文**，不放第三方源码；解释性文档在仓库根两份文件里。
