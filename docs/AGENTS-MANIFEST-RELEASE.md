# 新 `agents.json` 定稿与签名发布（留交发布新版 DSH 会话执行）

本文件只记录**定稿内容与发布做法**，本会话不实际签名、不写入 `rootfs/agents.json`、不改动
App 内出厂卡片。发布由负责发新版的 DSH 会话按下列步骤完成；随后再把出厂 4 个 Agent
按 id 迁入新清单（App 侧已有按 id 合并能力，无需改代码）。

## 1. 定稿 `rootfs/agents.json`

字段口径：
- `version` 是该条目在清单中的**清单版本**（用于更新提示/记录，不等于上游 CLI 版本）；
  每次修订清单递增/改日期即可。
- `acpCmd` 对齐 Rust ACP 注册表（`rust/core/src/acpsession.rs` 的 `ACP_AGENTS`）：
  - `claude-code` → `claude-code-acp`（注册表入口 `claude-code-acp`，`agent_ids=claude-code`）
  - `codex` → `codex-acp`（注册表入口 `codex-acp`，`agent_ids=codex`）
  - `antigravity` → `agy acp`（注册表入口 `antigravity`，程序 `agy` 固定参数 `acp`）
  - `hermes` 当前无 ACP 接口 → `acpCmd` 留空（省略），走终端 TUI 兜底。
- `channel=script` 条目必须有 `installCmd`；`files` 同时作为卸载清单（现有校验要求）。
- 共享存储/工作区等挂载由 ACP 会话按 `Workspace`/存储授权动态 bind，清单不写宿主路径。

定稿 JSON（UTF-8 无 BOM，签名覆盖原样字节）：

```json
{
  "schema": 1,
  "generatedAt": "2026-12-19",
  "agents": [
    {
      "id": "claude-code",
      "name": "Claude Code",
      "desc": "Anthropic 官方编程助手，官方账号登录即用",
      "channel": "script",
      "version": "2026.12.19",
      "launchCmd": "claude",
      "acpCmd": "claude-code-acp",
      "installCmd": "curl -fsSL https://claude.ai/install.sh | bash",
      "entry": "/root/.local/bin/claude",
      "files": ["/root/.local/bin/claude"],
      "configs": ["/root/.claude"]
    },
    {
      "id": "hermes",
      "name": "Hermes Agent",
      "desc": "本项目通道的多技能 AI 助手",
      "channel": "script",
      "version": "2026.12.19",
      "launchCmd": "hermes",
      "installCmd": "curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash",
      "entry": "/root/.local/bin/hermes",
      "files": ["/root/.local/bin/hermes"],
      "configs": ["/root/.hermes"]
    },
    {
      "id": "antigravity",
      "name": "AGY CLI（Antigravity）",
      "desc": "Google 账号登录，Gemini/Claude 模型",
      "channel": "script",
      "version": "2026.12.19",
      "launchCmd": "agy",
      "acpCmd": "agy acp",
      "installCmd": "curl -fsSL https://antigravity.google/cli/install.sh | bash",
      "entry": "/root/.local/bin/agy",
      "files": ["/root/.local/bin/agy"],
      "configs": ["/root/.config/antigravity"]
    },
    {
      "id": "codex",
      "name": "Codex CLI",
      "desc": "OpenAI 官方编程 Agent，官方登录或换自己的 Key 换基底（DeepSeek 可）",
      "channel": "script",
      "version": "2026.12.19",
      "launchCmd": "codex --no-daemon",
      "acpCmd": "codex-acp",
      "installCmd": "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
      "entry": "/root/.local/bin/codex",
      "files": ["/root/.local/bin/codex", "/root/.codex/packages/standalone"],
      "configs": ["/root/.codex"]
    }
  ]
}
```

注意事项：
- 与 App 内出厂定义（`app/src/main/kotlin/com/example/zhengdao/ui/AppState.kt` 的
  `factoryAgents`）保持一致：id 必须是 `claude-code` / `hermes` / `antigravity` / `codex`，
  App 按 id 合并覆盖，未知 id 追加为卡片。
- `acpCmd` 目前是声明字段，ACP 会话仍以 Rust 注册表白名单为准；后续若改为清单驱动，
  必须继续只允许注册表内程序与固定参数，不能把 `acpCmd` 当任意 shell 执行。
- JSON 内不能有注释/尾随逗号；数组与对象内部格式保持稳定，避免无意义重排引起 `.sig`
  过期或缓存抖动。

## 2. 签名与发布（由发布新版的 DSH 会话执行）

签名私钥在本机（仓库外）：`~/.zhengdao-keys/agents-manifest.ed25519.key`，对应公钥固化在
`app/src/main/kotlin/com/example/zhengdao/ui/AgentManifest.kt` 的 `PUBLIC_KEY_B64`
（`tools/sign-agents-manifest.py` 会核对私钥与公钥一致）。

步骤：

1. 将上面的定稿写入仓库 `rootfs/agents.json`（UTF-8 无 BOM）。
2. 运行校验并签名（原始字节口径，输出 `rootfs/agents.json.sig`，内容为 Ed25519 签名的 base64）：
   ```bash
   python tools/sign-agents-manifest.py rootfs/agents.json
   ```
   若私钥不在默认位置，使用 `--key /path/to/agents-manifest.ed25519.key`，或设置
   `AGENTS_MANIFEST_SIGNING_KEY_PEM`（注意工具要求私钥与 `PUBLIC_KEY_B64` 匹配，否则退出码 3）。
3. 立即自检：
   ```bash
   python tools/sign-agents-manifest.py --verify rootfs/agents.json
   ```
   必须输出 `[通过]`。
4. 把 `rootfs/agents.json` 与 `rootfs/agents.json.sig` **成对**提交并推送 `main`；
   两者不要再改动（签名覆盖原样字节，`.sig` 不是 base64 带换行也可，但必须与 `--verify` 匹配）。
   App 三条抓取通道会读取：
   - GitHub Contents API：`rootfs/agents.json` / `rootfs/agents.json.sig`
   - raw：`https://raw.githubusercontent.com/pisces19860207/zhengdao-term/main/rootfs/agents.json(.sig)`
   - jsDelivr：`https://cdn.jsdelivr.net/gh/pisces19860207/zhengdao-term@main/rootfs/agents.json(.sig)`
5. 验证线上可读且验签通过后，App 侧刷新机制（启动/设置页强制刷新，TTL 6 小时，验签通过才写缓存）
   会把 4 个出厂 Agent 按 id 合并进新清单：`claude-code` / `hermes` / `antigravity` / `codex`；
   新清单里的 `acpCmd` 与卡片字段随之生效。验签失败/双通道不可达时沿用旧缓存或回退出厂版。
6. 发布完成后在 `docs/FEATURE-LEDGER.md` 第 21 项追加一行实际发布记录（提交号、`.sig`
   校验结果、真机刷新后的卡片状态）。

## 3. 登录方式口径（供发布说明引用）

- OAuth 主要涉及 `codex-acp`（ChatGPT 账号浏览器 OAuth / 设备码）与 `antigravity`（AGY，
  Google OAuth；可在终端执行 `agy acp --login`）。首次 OAuth 跳一次系统浏览器，返回会话页后
  自动向 Agent 再次确认登录；登录状态落 `~/.zhengdao/acp-login-<app>.json`（0600）。
- 其余入口使用 API Key（claude-code-acp → `ANTHROPIC_API_KEY`，codex-acp/qwen →
  `OPENAI_API_KEY`，gemini/antigravity → `GEMINI_API_KEY`，kimi → `MOONSHOT_API_KEY`）或按
  Agent `authMethods` 提示；设备码/二维码分支使用第一方 `AcpQr.kt`（无第三方依赖），链接过长时
  回退为打开链接文本。

## 4. `direct` 渠道与 Hermes AppImage 直下包

- `direct` 条目必须提供 `https://` 或 `http://` 的 `url` 与小写 64 位 `sha256`；可选
  `installDir`（必须位于 `/root/` 下，缺省 `/root/.zhengdao/agents/<id>`）以及 `entry`、`files`、`configs`。
- AppImage 由 Rust `agent.extract` 按 ELF + `AI\x01`/`AI\x02` 魔数识别：下载文件必须位于
  `/root/.zhengdao/downloads/`（宿主 `<home>/.zhengdao/downloads/`，拒绝符号链接与路径穿越），
  SHA256 校验通过后才在 guest proot（`libzd_proot.so`）内以目标安装目录为 cwd 执行
  `<archive> --appimage-extract`，产出 `<installDir>/squashfs-root`。
- 因此 Hermes AppImage 条目需显式写 `entry`（如 `/root/.zhengdao/agents/hermes/squashfs-root/AppRun` 或实际启动脚本路径）和 `files`（卸载清单：列具体文件/软链，不能只写非空目录，卸载只允许删文件与空目录）；`launchCmd` 按解包后的真实入口填写。
- 普通 tar/tar.gz/tar.zst 直下包仍走原解包流水线，不受 AppImage 通道影响。

### 4.1 Hermes 无头 CLI 离线包（账本 §6.15）

- 构建脚本：`tools/build-hermes-offline.sh <version> <outdir>`；来源为官方稳定版 AppImage 内
  `resources/agent-payload`（已含 aarch64 Python 3.14.9、venv、Hermes CLI 与工具），不运行
  `install.sh`，不打包 Electron 桌面壳；构建时剔除 `cua-driver`、`uv-cache` 与 `computer-use` 默认特性。
- 固定发布口径：GitHub Release tag `hermes-v<version>-linux-arm64`，资产
  `hermes-<version>-linux-arm64.tar.zst` 与同名 `.sha256`；CI 由 `.github/workflows/hermes-offline.yml`
  通过推送该 tag 触发，构建后自动 `gh release create/upload`。
- direct 清单字段（Hermes）：
  - `channel`: `direct`
  - `url`: `https://github.com/pisces19860207/zhengdao-term/releases/download/hermes-v<version>-linux-arm64/hermes-<version>-linux-arm64.tar.zst`
  - `sha256`: 对应 `.sha256` 的 64 位小写值
  - `installDir`: `/root/.zhengdao/agents/hermes`
  - `entry`: `/root/.local/bin/hermes`（包外入口；App 解包后自动创建软链到
    `/root/.zhengdao/agents/hermes/bin/hermes`，Rust `agent.entry.link`）
  - `files`: `["/root/.local/bin/hermes", "/root/.zhengdao/agents/hermes"]`（卸载时软链按文件删，
    direct 默认安装根 `/root/.zhengdao/agents/<id>` 由 `AgentStore` 受控递归删除，不跟随软链）
  - `configs`: `["/root/.hermes"]`
- 归档根即为安装目录布局（`bin/hermes`、`hermes-agent/`、`venv/`、`tools/`、`pm-runtime/`），
  `bin/hermes` 自身处理入口软链的路径解析；`launchCmd` 保持 `hermes`（走 `/root/.local/bin` PATH）。
- 清单切换顺序：先发布并验证离线包资产/真机安装卸载，再改签名 `rootfs/agents.json` 为 direct 并重签
  `agents.json.sig`；首包发布前不得先切下载路径。旧 `script` 渠道在 direct 真机验收通过前保留。
- 首版发布记录（2026-12-22）：Release `hermes-v1.0.8-linux-arm64` 已发布，资产 `hermes-1.0.8-linux-arm64.tar.zst` 604,774,168 B，SHA-256 `6e100bfa82fb0caa4953c74ecbd632bb0ec52236c66b54dac85f289020d44448`（附同名 `.sha256`）；tag 首次构建因 `grep -q` 管道触发 SIGPIPE 在校验步骤失败，修复提交 `1abb790` 后以 `workflow_dispatch` 重跑 run `50855519006` 成功。签名清单 `rootfs/agents.json` 已切 `hermes` 为 `direct` 并重签（提交 `36ba676`，raw 线上字节一致且 `--verify` 通过）；App 出厂兜底切 direct、旧 `AgentInstaller` Hermes 脚本 URL 与专用脚本分支已移除（提交 `82fd723`）；同步 Rust 真实清单签名回归锁并重编 `libzd_jni.so`（提交 `9e39a74`，13,950,080 B / `affe693f839feffec80fe606d2938ad9e187ac8ae6442e8f022493862bbd9901`），CI run `50861885249` 全绿。真机验收（2026-12-22，Honor PGT-AN10 / Android 17 / arm64）：正式 release 构建清数据后走 direct 兜底安装成功，解包 91,225 项 / 2,311,542,979 B，`hermes --version` 为 `Hermes Agent v1.0.8 · stable`（Python 3.14.9 / OpenAI SDK 2.54.0）；「连同配置卸载」清理 `/root/.hermes`、`/root/.zhengdao/agents/hermes`、`/root/.local/bin/hermes` 与 `installed.json` 记录，二次重装成功；当前真机保持已安装。在线清单刷新本轮未在等待窗口内落缓存，实际走内嵌 direct 兜底。
- 1.1.3 更新记录（2027-01-02）：上游 `NousResearch/hermes-agent` 稳定版 v1.1.3 的官方 AppImage `HermesBundled-1.1.3-linux-arm64.AppImage`（859,251,880 B，SHA-256 `d7fb35b9fbf02a7db248c822bd820400aaf55d25f7b35d1d07188e430e9292a8`，squashfs 偏移 936456）已登记进 `tools/build-hermes-offline.sh`（提交 `0499f9f`）；推送 tag `hermes-v1.1.3-linux-arm64` 触发 `Hermes Offline CLI Build` run `53228882678` 全绿并发布 Release `hermes-v1.1.3-linux-arm64`，资产 `hermes-1.1.3-linux-arm64.tar.zst` 535,009,808 B，SHA-256 `afc4538c62671a04504dc0eee482af0ced3b53e6ca8a959422d6189c6d32505a`（附同名 `.sha256`，Release API digest 与之一致）。签名 `rootfs/agents.json` 已更新 `hermes` 为 1.1.3 并重签（提交 `40c9438`，raw 线上字节一致且 `--verify` 通过）；`AppState.factoryAgents` Hermes 出厂兜底同步（提交 `40c9438`）；同步 Rust 真实清单签名回归锁并重编 `libzd_jni.so`（生产 9,696,352 B / `e4010c84d24a6b4540d93ca03f049a453b3d7122f6417c1d916003d4ce9f21d7`、QA 9,591,048 B / `27a28f23f5cdefccf544fadb55079e9196b7cfea7005c3280057a878e1b710cd`，见 PROVENANCE 第 63 条）；云主机 `rust/core` 325 passed / 0 failed / 3 ignored + 5 integration passed、安全门禁 PASS。本轮未做真机安装/启动验收。
