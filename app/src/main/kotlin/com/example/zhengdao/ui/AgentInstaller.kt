// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.ui

import android.content.Context
import android.os.Handler
import android.os.Looper
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.core.ZhengdaoDirs
import com.example.zhengdao.rootfs.RootfsDownloader
import com.example.zhengdao.rust.CoreNative
import java.io.File
import com.example.zhengdao.terminal.Workspace

/**
 * AgentInstaller（M3 骨架 §3 简化版）：安装脚本本地化 + 安装前清障。
 *
 * - **脚本本地化**：安装脚本先由 App 侧下载到 `Download/证道/agents/scripts/`
 *   （guest 内可直接读，路径 `/opt/zhengdao/agents/scripts/`——公共区被单独 bind 到
 *   `/opt/zhengdao`，**不再挂在工作区下面**，因为工作区可能是用户自己的内容目录），
 *   2026-10-08 从 `.zhengdao/scripts` 搬来（老脚本会被自动迁移）；
 * - **安装前清障**（坑 #12 固化）：git 残锁（进程被杀留 .git/index.lock → 之后全部
 *   exit 128，表现酷似网络失败）安装前自动清除；UV_LINK_MODE=copy 前置 export；
 * - **一键到底**：安装成功自动启动 Agent，不逼用户回主页。
 *
 * ⚠️ **公共区只当缓存，不当执行源**（P3-2，2026-10-10）：脚本缓存在
 *   `Download/证道/agents/scripts/` 里，那是**共享存储**——任何拿到「所有文件访问权限」的
 *   App 都能改它。所以每次安装都**重新下载**一份干净的，而真正交给 `bash` 的是复制到
 *   `filesDir/home/.zhengdao/scripts/`（guest 内 `/root/.zhengdao/scripts`）的**私有副本**，
 *   复制后逐字节校验（见 [AgentInstaller.copyToPrivateScripts]）。落盘失败 ⇒ 退回官方
 *   `curl|bash`（HTTPS 直取），绝不执行共享存储里那份来路不明的字节。
 *   （2026-10-14 用户拍板：取消"本地缓存复用"这类便利，脚本一律重下。）
 *
 * ⚠️ 为什么 Agent 的**可执行文件**（`~/.local/bin`，agy 实测 201 MB）不搬公共区：
 *    `/sdcard` 是 **noexec** 挂载，放过去就再也执行不了（这正是"安装脚本能放、二进制
 *    不能放"的分界）。公共区只放**不需要执行权限**的东西：脚本、npm/uv/pip 包缓存。
 *
 * npm 类（opencode）不走脚本模式，沿用组合命令（镜像已在 guest 内全局配置）。
 */
object AgentInstaller {

    /** 各 Agent 的官方安装脚本 URL（npm 类为 null）。 */
    private val SCRIPT_URLS = mapOf(
        "claude-code" to "https://claude.ai/install.sh",
        "hermes" to "https://hermes-agent.nousresearch.com/install.sh",
        "antigravity" to "https://antigravity.google/cli/install.sh",
        // 2026-12-16：Codex 官方 standalone 安装器（npm 的 @openai/codex 是旧版，不再考虑）。
        "codex" to "https://chatgpt.com/codex/install.sh",
    )

    private val mainHandler = Handler(Looper.getMainLooper())

    /**
     * 组装一键安装命令（后台下载脚本，完成后回调）。
     * @param onReady 主线程回调，参数为可直接注入终端的 autocmd
     */
    fun prepareInstall(ctx: Context, agent: AppState.AgentInfo, onReady: (String) -> Unit) {
        Thread {
            // 组装命令失败也必须回调（否则卡片停在「准备中」不动）；兜底是原始 installCmd。
            val cmd = runCatching { installCommand(ctx, agent) }.getOrElse { e ->
                com.example.zhengdao.core.RunLog.log(
                    "AgentInstaller: ${agent.id} 组装安装命令失败（${e.message ?: e::class.java.simpleName}），退回原始命令"
                )
                runCatching { buildCommand(ctx, agent, agent.installCmd ?: "") }
                    .getOrElse { agent.installCmd ?: "" }
            }
            mainHandler.post { onReady(cmd) }
        }.apply { isDaemon = true; name = "zd-agent-install" }.start()
    }

    /**
     * 组装某个 Agent 的安装命令（**可能阻塞**：需要下载安装脚本，故只在后台线程调用）。
     */
    private fun installCommand(ctx: Context, agent: AppState.AgentInfo): String {
        val scriptUrl = SCRIPT_URLS[agent.id]
        if (scriptUrl == null) {
            // npm 类：清锁 + 原组合命令（镜像已在 guest 配置）
            return buildCommand(ctx, agent, agent.installCmd ?: "")
        }
        val dir = ZhengdaoDirs.agentScriptsDir(ctx)
        // 老落点搬家（一次性、幂等、两处都收）：脚本原先放在**工作区**下的
        // `.zhengdao/scripts`（工作区可能是用户设的自定义内容目录，所以这里走
        // Workspace.hostDir 而不是 ZhengdaoDirs.root），2026-10-08 换到公共区后
        // 公共区自己也短暂有过一份。搬完源目录空了会被删掉。
        runCatching { ZhengdaoDirs.adoptDir(dir, File(Workspace.hostDir(ctx), ".zhengdao/scripts")) }
        runCatching { ZhengdaoDirs.adoptDir(dir, File(ZhengdaoDirs.root(ctx), ".zhengdao/scripts")) }
        var ok = dir.isDirectory || runCatching { dir.mkdirs() }.getOrDefault(false)
        if (!ok) return buildCommand(ctx, agent, agent.installCmd ?: "")
        val script = File(dir, "${agent.id}-install.sh")
        // 2026-10-14 用户拍板：**不再复用本地缓存**（"判断能不能复用"要一份指纹记录 + 共享存储里
        // 那份字节可信，判错的代价是拿一份被改过的脚本去跑），每次安装都重新下载一份干净的。
        // 下载失败 ⇒ ok=false ⇒ 退回官方 curl|bash（HTTPS 直取），行为与从前一致。
        val tmp = File(dir, "${agent.id}-install.sh.part")
        var why: String? = null
        ok = runCatching {
            val text = RootfsDownloader.fetchText(scriptUrl, trimEnds = false)
                ?: throw IllegalStateException("脚本下载失败")
            // 下到了、但内容不像脚本（代理拦截页 / 门户登录页 / 半截正文）：
            // 宁可判定失败退回 curl|bash，也不要把一份坏文件写进共享存储。
            if (!AgentInstallPrep.looksUsableScript(text)) {
                throw IllegalStateException("下载到的内容不像安装脚本（${text.length} 字符，疑似代理拦截页）")
            }
            tmp.writeText(text)
            if (!tmp.renameTo(script)) {
                tmp.copyTo(script, overwrite = true)
                tmp.delete()
            }
        }.onFailure { why = it.message }.isSuccess
        if (!ok) com.example.zhengdao.core.RunLog.log(
            "AgentInstaller: ${agent.id} 安装脚本下载失败（${why ?: "未知原因"}），退回 curl|bash 通道"
        )
        // E-057：上游脚本的最后一步（gateway 服务）在 proot 里注定失败并把 rc 顶成 1，
        // 怡然于是永远显示「安装失败（退出码 1）」，而 hermes 本体早就装好了。执行前打一行
        // 本地补丁，让它只告警（锚点不在就原样放过，绝不乱改别人的脚本）。
        if (ok && script.isFile && agent.id == "hermes") {
            val outcome = runCatching { HermesInstallScript.ensurePatched(script) }
                .getOrElse { e ->
                    com.example.zhengdao.core.RunLog.log(
                        "AgentInstaller: hermes 安装脚本补丁失败：${e.message ?: e::class.java.simpleName}"
                    )
                    null
                }
            when (outcome) {
                HermesInstallScript.Outcome.PATCHED ->
                    com.example.zhengdao.core.RunLog.log("AgentInstaller: hermes 安装脚本已打 gateway 补丁（只告警不失败）")
                HermesInstallScript.Outcome.ALREADY -> Unit
                HermesInstallScript.Outcome.ANCHOR_MISSING ->
                    com.example.zhengdao.core.RunLog.log(
                        "AgentInstaller: hermes 安装脚本里找不到 gateway 那一句（上游改版？）——未打补丁，" +
                            "安装若仍以退出码 1 收尾，原因多半是它"
                    )
                HermesInstallScript.Outcome.NO_FILE, null -> Unit
            }
        }
        // ── P3-2（2026-10-10）：执行的是**私有副本**，不是公共区那份 ────────────────────
        val privateScript = if (ok && script.isFile) copyToPrivateScripts(ctx, agent.id, script) else null
        val effectiveCmd = if (privateScript != null) {
            // guest 内 /root/.zhengdao/scripts（= filesDir/home/.zhengdao/scripts，
            // ProotLauncher 把 home 绑成 /root），以本地文件执行、不走网络
            "bash ${ZhengdaoDirs.GUEST_PRIVATE_SCRIPTS_DIR}/${privateScript.name}"
        } else {
            agent.installCmd ?: "" // 本地化失败：退回原始 curl|bash（HTTPS 直取，不经共享存储）
        }
        return buildCommand(ctx, agent, effectiveCmd)
    }

    // ── P3-2 的两个小工具：指纹计算 + 私有副本落盘 ────────────────────────────────

    /** 文件 sha256（小写）；算不出来（读不动 / 核心不可用）返回 null —— 调用方按"不可信"处理。 */
    private fun fingerprintOf(f: File): String? =
        runCatching { RootfsDownloader.sha256Of(f).trim().lowercase() }.getOrNull()?.takeIf { it.isNotEmpty() }

    /**
     * 把**已核对的**脚本复制成私有执行副本，返回副本；复制/复核失败返回 null（调用方退回 curl|bash）。
     *
     * 复制完成后再核一次指纹：落地字节必须与源一致（复制途中被杀、存储写满都会留下半截文件）。
     */
    private fun copyToPrivateScripts(ctx: Context, agentId: String, source: File): File? = runCatching {
        val dir = ZhengdaoDirs.hostPrivateScriptsDir(ctx)
        if (!dir.isDirectory && !dir.mkdirs()) throw IllegalStateException("私有脚本目录建不出来：$dir")
        val dst = File(dir, "${agentId}-install.sh")
        // R-28（审计第 2 期）：这里原先直接 copyTo 到**执行副本的正式名** —— 中途被杀 / 写满
        // 会在正式名下留半截，而 buildCommand 随后就用 `bash <该副本>` 执行它。改成与本文件
        // 下载脚本那段（tmp `.part` → renameTo）同一范式：正式名只有"完整副本"或"旧副本"两态。
        val tmp = File(dir, "${agentId}-install.sh.part")
        source.copyTo(tmp, overwrite = true)
        if (!tmp.renameTo(dst)) {
            tmp.copyTo(dst, overwrite = true)
            tmp.delete()
        }
        if (fingerprintOf(dst) != fingerprintOf(source)) throw IllegalStateException("私有副本与源不一致")
        dst
    }.onFailure {
        com.example.zhengdao.core.RunLog.log(
            "AgentInstaller: $agentId 私有执行副本落盘失败（${it.message ?: it::class.java.simpleName}），" +
                "退回官方 curl|bash"
        )
    }.getOrNull()

    /**
     * 组合命令：清上一轮残锁（坑 #12，E-059 扩面）→ copy 模式 → 安装 → 自动启动。
     *
     * 清障只在**新一轮的第一条命令**里跑，此刻旧会话已被 kill（路由：kill 旧会话 → 起新的），
     * 所以不存在"删掉别人正持有的锁"这种并发风险；清的是被打断那轮留下的死锁。
     */
    private fun buildCommand(ctx: Context, agent: AppState.AgentInfo, installCmd: String): String {
        val launch = agent.launchCmd.substringBefore(' ')
        // hermes：包装器在**注入命令之前**由宿主侧落盘（不在命令里拼 base64，见下）
        if (agent.id == "hermes") prepareHermesUvWrapperOnHost(ctx)
        // hermes 且安装脚本已本地化 ⇒ **按阶段跑**（每阶段前重新包 uv）；脚本本地化失败
        // （退回官方 curl|bash）时手里没有可 --stage 的本地脚本，仍走整轮一把梭。
        val ladderScript = installCmd.takeIf {
            agent.id == "hermes" && it.startsWith("bash ${ZhengdaoDirs.GUEST_PRIVATE_SCRIPTS_DIR}/")
        }?.removePrefix("bash ")?.trim()
        val body = if (ladderScript != null) {
            hermesStageLadder(
                script = ladderScript,
                wrap = "${ZhengdaoDirs.GUEST_PRIVATE_SCRIPTS_DIR}/$HERMES_UV_WRAP_NAME",
            )
        } else {
            buildString {
                // ⚠️ hermes 的 uv 包装器（2026-10-05 官方 install.sh 源码核实）：
                // 它把 pinned uv 自装到 ~/.hermes/tools/uv-<ver>-<target>/uv，
                // 且 ensure_uv 注释明写 "never a uv already on PATH"——系统 PATH 上的 uv
                // （包括此前的包装尝试）根本不会被调用；脚本还全局 UV_NO_CONFIG=1、pm 剥离
                // UV_* 环境变量。唯一可靠的注入点是它自己的二进制：真实 uv 挪为 uv.real，
                // 原路径放 shim（exec 前补回 UV_LINK_MODE=copy，pm 剥环境变量剥不到二进制内部）。
                // **不钉版本**（2026-12-08 改）：不再预置某个固定 uv 目录；每次安装/启动都扫
                // 所有 uv-* 目录做包装（EnvSelfHeal.ensureHermesUvWrappers），hermes 升到
                // 0.13.5 / Python 3.14 都无需改代码。
                //
                // 🔧 2026-10-07 改：这一整段（挪真身 + 写包装器 + chmod）从**命令里**搬到
                //    **宿主侧落盘**（见 prepareHermesUvWrapperOnHost）。原因：包装器是 1.5KB
                //    的 base64，`echo … | base64 -d` 会被 bash 整行回显——真机实测点「安装」后
                //    整整一屏全是 base64 乱码，用户完全看不到安装进度。宿主侧写的是同一个文件
                //    （filesDir/home ⇄ guest /root 是同一个 bind），结果一样，终端里只剩可读输出。
                append(installCmd)
                append("; __zd_rc=\$?; ")
                if (agent.id == "hermes") {
                    // 2026-10-23 / 2026-12-08（用户「UV 怎么总是追新版」）：官方每升一次
                    // UV pin（0.12.3 → 0.13.5），宿主预置目录就失效 ⇒ ensure_uv 重新下载
                    // 新目录，裸奔一次就撞硬链接（uv sync exited 2）。现在不再预置固定版本，
                    // 但保留这道兜底：安装失败时扫所有 uv-* 目录，把 ELF 挪成 uv.real、写
                    // 通用 shim（export UV_LINK_MODE=copy），然后**自动重跑一遍**。
                    append("if [ \$__zd_rc -ne 0 ]; then ")
                    append("for d in /root/.hermes/tools/uv-*-linux-arm64; do ")
                    append("[ -x \"\$d/uv\" ] && [ ! -e \"\$d/uv.real\" ] || continue; ")
                    append("mv \"\$d/uv\" \"\$d/uv.real\"; ")
                    append("printf '#!/bin/sh\\nexport UV_LINK_MODE=copy\\nexec \"\$(dirname \"\$0\")/uv.real\" \"\$@\"\\n' > \"\$d/uv\"; ")
                    append("chmod 755 \"\$d/uv\"; echo \"[证道] 新 pinned uv 已套 copy 包装器：\$d\"; ")
                    append("done; ")
                    append("echo \"[证道] 首次安装失败，uv 已修复，自动重跑一次…\"; ")
                    append(installCmd)
                    append("; __zd_rc=\$?; fi; ")
                }
            }
        }
        return buildString {
            append(AgentInstallPrep.staleLockCleanup())
            append("export UV_LINK_MODE=copy; ")
            // TMPDIR 指向 home（uv 缓存与目标同侧，避免跨挂载点；WorkBuddy 建议）。
            // TMPDIR 不带 UV_ 前缀，hermes pm 的 UV_* 剥离不影响它（未实测·推断）
            append("mkdir -p /root/tmp; export TMPDIR=/root/tmp; ")
            // 2026-12-08：hermes 的 pm 自己设 UV_PYTHON=sys.executable 且
            // UV_PYTHON_DOWNLOADS=never；系统 python3=3.13 时对项目要求 3.14 必失败。
            // 这条前缀把 uv 装好的 3.14 做成只在本条安装命令里生效的 python3 shim。
            if (agent.id == "hermes") append(hermesPy314Prefix())
            append(body)
            // 安装结局**必须落在文件上**，否则 App 只能靠固定 TTL 猜 —— 而 hermes 官方
            // 安装器要 clone 1.1GB 仓库再建 Python 环境，真机实测远超 15 分钟：安装还在
            // 正常跑，卡片已经翻成「上次安装未完成」，用户看到一条假警报（2026-10-07 报）。
            // 这里把退出码写进 home 层的 ~/.zhengdao/install-<id>.rc
            //（宿主侧 = filesDir/home/.zhengdao/），成功失败都留痕；
            // 进程被 Ctrl-C / 关页打断则文件不更新，由 AgentRepository 用「有没有进程」补判。
            append("mkdir -p /root/.zhengdao; echo \$__zd_rc > /root/.zhengdao/install-${agent.id}.rc; ")
            // E-057 顺带（真机：装完敲 `hermes` 报 command not found）：hermes 把命令发布在
            // ~/.local/bin，而**当时那个 shell 的 PATH 是启动时的快照**（Debian 的 /etc/profile
            // 还会显式重置 PATH，root 分支里没有 ~/.local/bin）。往 /usr/local/bin——系统层、
            // 天然在所有 shell 的 PATH 里——补一条软链，装完当场可敲，不必重启 App。
            // （新开 login shell 的兜底见 ProotLauncher 的 profile.d 那一段。）
            if (agent.id == "hermes") {
                append("[ -f /root/.local/bin/hermes ] && ln -sf /root/.local/bin/hermes /usr/local/bin/hermes 2>/dev/null; ")
            }
            append("if [ \$__zd_rc -eq 0 ]; then ")
            append("echo \"[证道] 安装完成，正在启动 $launch（首次启动需初始化，请稍候）…\"; $launch; ")
            append("else echo \"[证道] 安装失败（退出码 \$__zd_rc）。原因就在上面几行；修好后回终端首页点「安装」重试。\"; fi")
        }
    }

    /**
     * hermes 安装命令的前缀：给 pm 找一个 3.14 解释器（**只在本条命令生效**）。
     *
     * 背景（2026-12-08 真机）：Hermes v0.23.6 的 `pm/environment.py` 自己设
     * `UV_PYTHON=sys.executable` + `UV_PYTHON_DOWNLOADS=never`，而系统 `python3`
     * 是 Debian 13.8 自带的 Python 3.13.x ⇒ 对 `requires-python ==3.14.*` 必然失败，
     * 且 `unset UV_PYTHON` / `UV_PYTHON=3.14` 都会被它覆盖。
     * 做法：优先用 uv 已装好的 3.14；没有就 `uv python install 3.14` 一次；然后
     * 在 `~/.hermes/tools/.py314bin` 放一个 `python3 -> python3.14` 的 shim 并只
     * 把该目录前置到 PATH。**不动 /usr/bin/python3**（apt 依赖它），也不影响其它会话。
     */
    internal fun hermesPy314Prefix(): String = CoreNative.op("hermes.py314_prefix") ?: buildString {
        fun find() = "for d in /root/.local/share/uv/python/cpython-3.14-*/bin; do " +
            "[ -x \"\$d/python3.14\" ] && PY314=\"\$d\" && break; done; "
        append("PY314=\"\"; ")
        append(find())
        append("if [ -z \"\$PY314\" ]; then uv python install 3.14 >/dev/null 2>&1 || true; ")
        append(find())
        append("fi; ")
        append("if [ -n \"\$PY314\" ]; then ")
        append("mkdir -p /root/.hermes/tools/.py314bin; ")
        append("ln -sf \"\$PY314/python3.14\" /root/.hermes/tools/.py314bin/python3; ")
        append("export PATH=/root/.hermes/tools/.py314bin:\$PATH; ")
        append("fi; ")
    }

    /** guest 侧「阶段前重新包 uv」脚本的文件名（宿主侧落盘到私有脚本目录）。 */
    internal const val HERMES_UV_WRAP_NAME = "hermes-uv-wrap.sh"

    /**
     * hermes 安装的**阶段梯子**（纯函数，JVM 可测）：逐阶段跑官方 install.sh，
     * **每个阶段前都重新包一次 uv**，某阶段失败则重包后重试该阶段一次。
     *
     * 为什么不能整轮一把梭（2026-12-08 真机）：hermes 的 pm 会按 `pm/lock.json` 的
     * 哈希校验 store 里的 uv，shim（几十字节）对不上就**把真二进制重新下载回来**，
     * 于是"安装前包一次"在后续阶段（实测是 products）又裸奔 ⇒
     * `uv sync exited 2: failed to hardlink … Operation not permitted`。
     * 阶段前重包是确定性的，整轮重跑则是把已经装好的 python-deps 再来一遍。
     *
     * 跳过的两个阶段：
     * - `setup` / `gateway`：proot 里没有服务管理器，gateway 注定失败并把退出码顶成 1
     *   （E-057），`--non-interactive` 下 setup 本来也要用户输入。
     * - `repository`：**仅当**盘上源码树可用而对象库已坏时跳过（见 [__zd_broken]）。
     */
    internal fun hermesStageLadder(script: String, wrap: String): String =
        CoreNative.op("hermes.stage_ladder", script, wrap) ?: buildString {
        append("__zd_wrap() { bash \"$wrap\"; }; ")
        // 源码树完整的最低判据：pm/runtime.py 算环境身份时必须读这几个文件（实测缺
        // pm/uv.lock 直接 FileNotFoundError）。2026-12-16 真机：partial clone/checkout
        // 中断留下 ` D pm/uv.lock / uv.lock / flake.lock` 的半截工作树。
        append("__zd_tree_ok() { R=/root/.hermes/hermes-agent; ")
        append("[ -f \"\$R/pm/lock.json\" ] && [ -f \"\$R/pm/uv.lock\" ] && ")
        append("[ -f \"\$R/uv.lock\" ] && [ -f \"\$R/pyproject.toml\" ]; }; ")
        // 从本地对象库/远端懒取补回工作树被删的跟踪文件（无输出时 xargs -r 不执行）。
        append("__zd_repair() { R=/root/.hermes/hermes-agent; [ -d \"\$R/.git\" ] || return 1; ")
        append("git -C \"\$R\" ls-files -d -z 2>/dev/null | xargs -0 -r git -C \"\$R\" checkout --; }; ")
        // 对象库坏 = HEAD 解析不出来，或 pack 里有**悬空软链**（proot --link2symlink 把
        // git 的硬链接降级成指向临时 clone 目录的软链，install.sh 把目录 mv 走后就悬空）。
        append("__zd_broken() { R=/root/.hermes/hermes-agent; [ -d \"\$R\" ] || return 1; ")
        append("[ -f \"\$R/pm/lock.json\" ] || return 1; ")
        append("git -C \"\$R\" rev-parse --verify HEAD >/dev/null 2>&1 || return 0; ")
        append("for f in \"\$R\"/.git/objects/pack/pack-*.pack; do ")
        append("[ -L \"\$f\" ] || continue; [ -e \"\$f\" ] && continue; return 0; done; return 1; }; ")
        append("__zd_stage() { s=\"\$1\"; ")
        append("if [ \"\$s\" = repository ]; then ")
        append("__zd_repair; ")
        append("if __zd_broken && __zd_tree_ok; then ")
        append("echo \"[证道] 仓库对象库已损坏（proot 把硬链接降级成了悬空软链），跳过 repository 阶段、沿用盘上源码树；hermes update 暂时不可用\"; return 0; fi; fi; ")
        append("__zd_wrap; ")
        append("bash \"$script\" --stage \"\$s\" --non-interactive --no-gateway-service; rc=\$?; ")
        append("if [ \$rc -ne 0 ]; then ")
        append("echo \"[证道] 阶段 \$s 失败（rc=\$rc），重新包 uv 后重试一次…\"; ")
        append("__zd_wrap; ")
        append("bash \"$script\" --stage \"\$s\" --non-interactive --no-gateway-service; rc=\$?; fi; ")
        append("if [ \"\$s\" = repository ] && [ \$rc -eq 0 ]; then ")
        append("__zd_repair; ")
        append("if ! __zd_tree_ok; then echo \"[证道] 仓库工作树不完整（缺 pm/uv.lock 或 uv.lock），请检查网络后重试\"; rc=1; fi; fi; ")
        append("return \$rc; }; ")
        append("__zd_rc=0; ")
        append("for s in prerequisites repository venv python-deps config products complete; do ")
        append("__zd_stage \"\$s\" || { __zd_rc=\$?; echo \"[证道] 阶段 \$s 失败，停止安装\"; break; }; ")
        append("done; ")
    }

    /**
     * guest 侧「重新包 uv」脚本（纯函数，JVM 可测）：扫 `/root/.hermes/tools/uv-*`，
     * 把仍是 ELF 的真二进制挪成 `uv.real`、原路径写 [EnvSelfHeal.HERMES_UV_WRAPPER_SCRIPT]。
     *
     * 与宿主侧的 [EnvSelfHeal.ensureHermesUvWrappers] 是同一件事的两处入口：宿主侧在
     * 启动巡检与安装前跑，**这一份在每个阶段前由 guest 自己跑**（pm 会在阶段中途把
     * shim 覆盖回真二进制，宿主侧来不及）。内容用 heredoc 内联同一个 shim，避免两处漂移。
     */
    internal fun hermesUvWrapScript(): String =
        CoreNative.op("hermes.uv_wrap_script", com.example.zhengdao.terminal.EnvSelfHeal.HERMES_UV_WRAPPER_SCRIPT)
            ?: buildString {
        append("#!/bin/sh\n")
        append("# zhengdao: 阶段前重新包 hermes 自带的 uv（pm 会按 pm/lock.json 的哈希把 shim 覆盖回真二进制）\n")
        append("for d in /root/.hermes/tools/uv-*; do\n")
        append("  [ -d \"\$d\" ] || continue\n")
        append("  [ -x \"\$d/uv\" ] || continue\n")
        append("  magic=\"\$(head -c 4 \"\$d/uv\" 2>/dev/null | od -An -tx1 | tr -d ' \\n')\"\n")
        append("  [ \"\$magic\" = 7f454c46 ] || continue\n")
        append("  mv -f \"\$d/uv\" \"\$d/uv.real\" || continue\n")
        append("  cat > \"\$d/uv\" <<'ZD_UV_SHIM'\n")
        append(com.example.zhengdao.terminal.EnvSelfHeal.HERMES_UV_WRAPPER_SCRIPT)
        append("ZD_UV_SHIM\n")
        append("  chmod 755 \"\$d/uv\"\n")
        append("  echo \"[证道] uv 已重新包装：\$d\"\n")
        append("done\n")
    }

    /**
     * hermes 的 uv 包装器：**宿主侧直接落盘**，不走终端。
     *
     * 为什么（2026-10-07，真机截图驱动）：包装器本身是 1.5KB 的 base64，原先在命令里
     * `echo <base64> | base64 -d > …/uv` 写入 —— bash 会把这一整行**回显**出来，
     * 于是点「安装」的第一屏就是满屏 base64 乱码，用户看不到任何进度，
     * 正是他报的"hermes 安装有问题"里最直观的那一条。
     *
     * 宿主侧写的是同一个文件：proot 用 `-b $D/home:/root` 把 filesDir/home 绑成 guest
     * 的 /root，两边就是同一份存储（这条 bind 也是 rc 文件、启动脚本能互通的原因）。
     * 逻辑复用 [EnvSelfHeal.ensureHermesUvWrappers]（每次启动的巡检走的是同一函数），
     * ensurePinnedDir=true 额外保证 pinned 目录已存在——install.sh 的 ensure_uv
     * 见路径上有可执行文件就跳过下载，预置包装器即接管。
     */
    private fun prepareHermesUvWrapperOnHost(ctx: Context) {
        // 返回值是「本次有没有改动」（幂等巡检：已最新就是 false），**不是成功与否**。
        // 2026-10-09（E-056）：原先打成 `ok=false`，昨晚日志里连出三条让人以为预置失败，
        // 白查了一轮；改成说得清的中文。
        val outcome = runCatching {
            com.example.zhengdao.terminal.EnvSelfHeal
                .ensureHermesUvWrappers(File(ctx.filesDir, "home"))
        }
        val text = outcome.fold(
            onSuccess = { changed -> if (changed) "已写入/更新" else "已是最新（本次无需改动）" },
            onFailure = { e -> "预置失败：${e.message ?: e::class.java.simpleName}" },
        )
        com.example.zhengdao.core.RunLog.log("hermes uv 包装器宿主侧预置：$text")
        // 阶段前重包脚本同样宿主侧落盘（同一个私有脚本目录，guest 路径 = GUEST_PRIVATE_SCRIPTS_DIR）。
        runCatching {
            val dir = ZhengdaoDirs.hostPrivateScriptsDir(ctx)
            if (!dir.isDirectory && !dir.mkdirs()) throw IllegalStateException("私有脚本目录建不出来：$dir")
            val dst = File(dir, HERMES_UV_WRAP_NAME)
            val tmp = File(dir, "$HERMES_UV_WRAP_NAME.part")
            tmp.writeText(hermesUvWrapScript())
            if (!tmp.renameTo(dst)) {
                tmp.copyTo(dst, overwrite = true)
                tmp.delete()
            }
            com.example.zhengdao.core.RunLog.log("hermes 阶段前重包脚本已落盘：${dst.name}")
        }.onFailure {
            com.example.zhengdao.core.RunLog.log(
                "hermes 阶段前重包脚本落盘失败：${it.message ?: it::class.java.simpleName}（阶段中途 uv 可能裸奔）"
            )
        }
    }
}
