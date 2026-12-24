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
import com.example.zhengdao.terminal.Workspace
import java.io.File
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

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
 *   App 都能改它。所以每次安装都**重新下载**一份干净的，而真正交给 `bash` 的是**直接由
 *   内存中刚下载文本**写入 `filesDir/home/.zhengdao/scripts/`（guest 内 `/root/.zhengdao/scripts`）
 *   的私有副本：先写临时文件，再以内存文本的 SHA-256 校验落地字节，最后原子改名为正式脚本
 *   （见 [AgentInstaller.writePrivateScripts]）。落盘失败 ⇒ 退回官方 `curl|bash`（HTTPS 直取），
 *   绝不执行共享存储里那份来路不明的字节。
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
        var downloaded: String? = null
        ok = runCatching {
            val text = RootfsDownloader.fetchText(scriptUrl, trimEnds = false)
                ?: throw IllegalStateException("脚本下载失败")
            // 下到了、但内容不像脚本（代理拦截页 / 门户登录页 / 半截正文）：
            // 宁可判定失败退回 curl|bash，也不要把一份坏文件写进共享存储。
            if (!AgentInstallPrep.looksUsableScript(text)) {
                throw IllegalStateException("下载到的内容不像安装脚本（${text.length} 字符，疑似代理拦截页）")
            }
            downloaded = text
            tmp.writeText(text)
            if (!tmp.renameTo(script)) {
                tmp.copyTo(script, overwrite = true)
                tmp.delete()
            }
        }.onFailure { why = it.message }.isSuccess
        if (!ok) com.example.zhengdao.core.RunLog.log(
            "AgentInstaller: ${agent.id} 安装脚本下载失败（${why ?: "未知原因"}），退回 curl|bash 通道"
        )
        // ── P3-2（2026-10-10）：执行的是私有副本；字节直接来自内存中的下载文本，
        // 共享存储里的 script 文件只当缓存，绝不作为私有副本的复制/校验来源。──────
        val privateScript = if (ok) downloaded?.let { writePrivateScripts(ctx, agent.id, it) } else null
        val effectiveCmd = if (privateScript != null) {
            // guest 内 /root/.zhengdao/scripts（= filesDir/home/.zhengdao/scripts，
            // ProotLauncher 把 home 绑成 /root），以本地文件执行、不走网络
            "bash ${ZhengdaoDirs.GUEST_PRIVATE_SCRIPTS_DIR}/${privateScript.name}"
        } else {
            agent.installCmd ?: "" // 本地化失败：退回原始 curl|bash（HTTPS 直取，不经共享存储）
        }
        return buildCommand(ctx, agent, effectiveCmd)
    }

    // ── P3-2 的私有可执行副本落盘 ──────────────────────────────────────────────

    /**
     * 把**内存里刚下载并核对过的文本**写成私有执行副本，返回副本；落盘失败返回 null
     * （调用方退回 curl|bash）。
     */
    private fun writePrivateScripts(ctx: Context, agentId: String, text: String): File? = runCatching {
        val dir = ZhengdaoDirs.hostPrivateScriptsDir(ctx)
        writePrivateScript(dir, agentId, text) { CoreNative.sha256Hex(it) }
    }.onFailure {
        com.example.zhengdao.core.RunLog.log(
            "AgentInstaller: $agentId 私有执行副本落盘失败（${it.message ?: it::class.java.simpleName}），" +
                "退回官方 curl|bash"
        )
    }.getOrNull()

    /**
     * 私有脚本唯一落盘实现（可注入摘要函数便于 JVM 单测）：
     * 1. 以**内存文本字节**的 SHA-256 作为唯一基准；
     * 2. 先写同目录临时文件，再回读临时文件核对摘要；
     * 3. 校验通过后原子改名成正式脚本，失败绝不直接覆盖正式名或留下半截文件。
     */
    internal fun writePrivateScript(
        dir: File,
        agentId: String,
        text: String,
        hashBytes: (ByteArray) -> String,
    ): File {
        if (!dir.isDirectory && !dir.mkdirs()) {
            throw IllegalStateException("私有脚本目录建不出来：$dir")
        }
        val bytes = text.toByteArray(Charsets.UTF_8)
        val expected = hashBytes(bytes).trim().lowercase()
        if (expected.isEmpty()) throw IllegalStateException("下载脚本摘要为空，拒绝落盘")
        val dst = File(dir, "${agentId}-install.sh")
        val tmp = Files.createTempFile(dir.toPath(), ".$agentId-install.", ".part")
        try {
            Files.write(tmp, bytes)
            val actual = hashBytes(Files.readAllBytes(tmp)).trim().lowercase()
            if (actual != expected) {
                throw IllegalStateException("私有副本校验失败（落地字节与内存下载内容不一致）")
            }
            try {
                Files.move(
                    tmp,
                    dst.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE,
                )
            } catch (_: AtomicMoveNotSupportedException) {
                Files.move(tmp, dst.toPath(), StandardCopyOption.REPLACE_EXISTING)
            }
            return dst
        } finally {
            runCatching { Files.deleteIfExists(tmp) }
        }
    }

    /**
     * 组合命令：清上一轮残锁（坑 #12，E-059 扩面）→ copy 模式 → 安装 → 自动启动。
     *
     * 清障只在**新一轮的第一条命令**里跑，此刻旧会话已被 kill（路由：kill 旧会话 → 起新的），
     * 所以不存在"删掉别人正持有的锁"这种并发风险；清的是被打断那轮留下的死锁。
     */
    private fun buildCommand(ctx: Context, agent: AppState.AgentInfo, installCmd: String): String {
        val launch = agent.launchCmd.substringBefore(' ')
        return buildString {
            append(AgentInstallPrep.staleLockCleanup())
            append("export UV_LINK_MODE=copy; ")
            // TMPDIR 指向 home（uv 缓存与目标同侧，避免跨挂载点；WorkBuddy 建议）。
            append("mkdir -p /root/tmp; export TMPDIR=/root/tmp; ")
            append(installCmd)
            append("; __zd_rc=\$?; ")
            // 安装结局**必须落在文件上**，否则 App 只能靠固定 TTL 猜。
            // 退出码写进 home 层的 ~/.zhengdao/install-<id>.rc
            //（宿主侧 = filesDir/home/.zhengdao/），成功失败都留痕；
            // 进程被 Ctrl-C / 关页打断则文件不更新，由 AgentRepository 用「有没有进程」补判。
            append("mkdir -p /root/.zhengdao; echo \$__zd_rc > /root/.zhengdao/install-${agent.id}.rc; ")
            append("if [ \$__zd_rc -eq 0 ]; then ")
            append("echo \"[证道] 安装完成，正在启动 $launch（首次启动需初始化，请稍候）…\"; $launch; ")
            append("else echo \"[证道] 安装失败（退出码 \$__zd_rc）。原因就在上面几行；修好后回终端首页点「安装」重试。\"; fi")
        }
    }
}
