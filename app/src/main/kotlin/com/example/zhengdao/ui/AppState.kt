// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.ui

import android.content.Context
import android.os.Build
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import com.example.zhengdao.terminal.SoftwareNative
import java.io.File

/**
 * 「运行环境是否已安装」的**可观察**状态（v1.2 修复：状态卡装完不刷新）。
 *
 * 背景：`AppState.rootfsInstalled(ctx)` 是一次性读文件的普通函数。原先各页面直接
 * 在组合里调用它，等于把一次快照当成常量用——Compose 不会为它建立任何失效关系，
 * 只有"恰好有别的 State 变化引发重组"时才会顺带重算。真机实测（2026-10-07）：
 * 环境装完回到主页，状态卡依旧显示「环境未安装」，「安装运行环境」按钮照常亮着，
 * 必须杀进程重进才变「环境就绪」。
 *
 * 修法：把判定结果装进 State，由两处驱动刷新——
 *   1. 页面回到前台（ON_RESUME）调 [refresh]；
 *   2. 安装器写完成标记后调 [markInstalled]（同进程即时生效，不必等回前台）。
 *
 * 不持有 Context（只作参数传入），故可作进程级单例，无泄漏风险。
 */
object RootfsState {
    private val _installed = mutableStateOf(false)

    /** 供 Composable 以 `by` 读取；只读，避免调用方误写。 */
    val installed: State<Boolean> get() = _installed

    /** 重新读一次磁盘判定（ON_RESUME 用）。 */
    fun refresh(ctx: Context) {
        _installed.value = AppState.rootfsInstalled(ctx)
    }

    /** 安装器写完成标记后调用：立刻置位，不等回前台。 */
    fun markInstalled() {
        _installed.value = true
    }

    /** 环境被卸载/清除后调用（目前由 refresh 兜底，保留给显式卸载路径）。 */
    fun markRemoved() {
        _installed.value = false
    }
}

/**
 * 轻量应用状态：环境安装状态与 Agent 卡片数据（第一批为静态卡片 + 文件探测，
 * M3 起由服务器 manifest 驱动）。
 */
object AppState {

    /** Agent 卡片定义与实时安装状态。 */
    data class AgentInfo(
        val id: String,
        val name: String,
        val desc: String,
        val launchCmd: String,
        val installCmd: String?,          // null = 安装命令待定（按钮禁用）
        val installed: Boolean,
        val npmPackage: String? = null,   // 非空时可探测已装版本 + 查 npm 最新版
        val installedVersion: String? = null, // node_modules package.json 探测；null = 版本未知
        val uninstallCmd: String? = null, // P3：卸载命令（guest 内执行）
        // P2 签名清单扩展渠道字段
        val channel: String = "script",
        val version: String? = null,
        val url: String? = null,
        val acpCmd: String? = null,
        val entry: String? = null,
        val sha256: String? = null,
        val aptPackage: String? = null,
        val installDir: String? = null,
        val files: List<String> = emptyList(),
        val configs: List<String> = emptyList(),
        // 142：体积提示（实测占用），展示在描述末尾、次墨色、不新开一行（设计约束：
        // 别让用户装完才发现存储不够）。null = 没有实测值就不显示——不编数字。
        // manifest 条目不带这个字段（Entry 没有对应项）⇒ 未知 id 一律无提示。
        val sizeHint: String? = null,
    )

    fun rootfsInstalled(ctx: Context): Boolean =
        File(ctx.filesDir, "rootfs/.zhengdao-rootfs-ok").isFile

    private fun firstExisting(ctx: Context, relative: List<String>): Boolean =
        relative.any { existsInHost(ctx, it) }

    /**
     * 宿主视角下"这条路径是不是一个可执行文件" —— **逐段解析软链**（§B 顺序 26，2026-10-14）。
     *
     * ## 为什么不能只解开一跳
     * Agent 安装脚本**在 guest 里**创建命令软链，目标是 guest 的绝对路径，例如
     *     /root/.local/bin/claude -> /root/.local/share/claude/versions/2.1.292
     * 而 guest 的 /root 是 App 端 `files/home` bind 进去的（设计文档 §8）。App 在**宿主**侧
     * 用 File.isFile() 读它是悬空的 ⇒ 明明装好了却显示「安装」。更要紧的是**两跳**链（真机实测，
     * Codex CLI 正是这条）：
     *     ~/.local/bin/codex -> ~/.codex/packages/standalone/current/bin/codex
     *                        -> releases/<ver>/bin/codex
     * 旧实现只把 /root/ 映射一跳 ⇒ 第二跳仍然悬空 ⇒ 判定失败。这也解释了为什么旧实现下
     * agy（真身文件）能认出、claude（一跳链）能认出、**codex（两跳链）认不出**。
     *
     * ## 算法：按**路径分量**逐段走（不是"循环 readSymbolicLink N 次"）
     * 从 filesDir 起、按相对路径的分量一段段前进；遇到**在宿主上到不了**的软链，就把它的目标里
     * 的 /root/ 前缀重写成 home/（guest 的 /root == App 的 files/home），再与**剩余分量**重拼，
     * 从起点重走一遍。跳数封顶 [MAX_LINK_HOPS]（防自指/环），超限即判「没装」。
     *
     * ⚠️ 上一版试过"循环 readSymbolicLink 直到不抛异常"——真机已回退：那样每次只解开**整条
     * 路径的最后一段**，中间分量若是链就永远走不过去。逐段走才对。
     *
     * ⚠️ 跨平台：判 /root 前缀时两种分隔符都认 —— Windows 上 `readSymbolicLink().toString()`
     * 给的是 `\root\...`（反斜杠），只判 `/root/` 会漏（AgentCatalogTest 那条软链用例在"能建
     * 软链的 Windows 机器"上真红就是这个原因，本刀一并修掉）。
     */
    private fun existsInHost(ctx: Context, relative: String): Boolean {
        val base = ctx.filesDir
        var rest = relative.replace('\\', '/').trim('/')
        repeat(MAX_LINK_HOPS + 1) { hop ->
            if (File(base, rest).isFile) return true
            if (hop == MAX_LINK_HOPS) return false
            rest = resolveFirstDanglingLink(base, rest) ?: return false
        }
        return false
    }

    /** 宿主侧软链最多解几跳（防自指/环）。Codex 那条链是两跳，留一倍余量。 */
    private const val MAX_LINK_HOPS = 4

    /**
     * 从 [base] 起逐分量走 [rest]，把**第一条宿主上到不了的软链**换成宿主可解的相对路径并返回；
     * 走完全程都没遇到这种链则返回 null（= 这条路径在宿主上到不了 ⇒ 判「没装」）。
     *
     * 只解"到不了的"链：宿主上本来就能正常解析的链（比如将来某条链指向宿主真路径）保持原样，
     * 不必也不该改写。
     */
    private fun resolveFirstDanglingLink(base: File, rest: String): String? {
        val parts = rest.split('/').filter { it.isNotEmpty() }
        var acc = ""
        for (i in parts.indices) {
            acc = if (acc.isEmpty()) parts[i] else "$acc/${parts[i]}"
            val cur = File(base, acc)
            if (cur.exists()) continue // 真实存在（含能正常解析的链）⇒ 继续往下走
            if (!isSymbolicLink(cur)) return null // 真实分量就缺了 ⇒ 这条路径到此为止
            val target = readLinkOrNull(cur) ?: return null
            val mapped = mapGuestRootToHome(target) ?: return null
            val remainder = parts.drop(i + 1).joinToString("/")
            return if (remainder.isEmpty()) mapped else "$mapped/$remainder"
        }
        return null
    }

    private fun isSymbolicLink(f: File): Boolean =
        runCatching { java.nio.file.Files.isSymbolicLink(f.toPath()) }.getOrDefault(false)

    private fun readLinkOrNull(f: File): String? =
        runCatching { java.nio.file.Files.readSymbolicLink(f.toPath()).toString() }.getOrNull()

    /**
     * guest 视角的绝对路径 → 宿主相对路径（相对 filesDir）。
     *
     * guest 的 `/root` 就是 App 的 `files/home`（设计文档 §8）⇒ `/root/x` → `home/x`。
     * 两种分隔符都认（Windows 的 readSymbolicLink 会给 `\root\...`）。
     * 其它绝对路径（如 guest 的 `/usr/...`，对应宿主 `files/rootfs/usr/...`）**不映射** ——
     * 与改动前口径一致（判「没装」），不猜根。
     */
    private fun mapGuestRootToHome(target: String): String? {
        val t = target.replace('\\', '/')
        return when {
            t == "/root" -> "home"
            t.startsWith("/root/") -> "home/" + t.removePrefix("/root/")
            else -> null
        }
    }

    /**
     * Agent 卡片列表（M3 起由验签 manifest 驱动，骨架 §2）：
     * - 内置清单 = 出厂版兜底（APK 同源发布，manifest 双通道全挂时仍可用）；
     * - manifest 已缓存条目按 id 覆盖内置（安装命令免发版更新），未知 id 追加为新卡片；
     * - 安装探测：已知 id 走专用路径；manifest 新增 id 通用探测（~/.local/bin 与
     *   /usr/local/bin 下的启动命令名）。
     */
    fun agents(ctx: Context): List<AgentInfo> {
        val rootfsInstalled = rootfsInstalled(ctx)
        val rootfs = File(ctx.filesDir, "rootfs")
        val factory = factoryAgents(ctx, rootfsInstalled)
        val manifest = AgentManifest.cached(ctx)

        // apt 渠道以 dpkg status 为准（同时拿到真实已装版本）；Rust 不可用时返回 null，
        // 由下面的文件探测兜底，避免 JVM 单测/极端环境直接失去已安装判定。
        val aptVersion: (String?) -> String? = { pkg ->
            pkg?.trim()?.takeIf { rootfsInstalled && it.isNotEmpty() }
                ?.let { SoftwareNative.installedVersion(rootfs, it) }
        }
        val detectFor: (String, String) -> Boolean = { _, launchCmd ->
            val cmd = launchCmd.substringBefore(' ').trim()
            rootfsInstalled && cmd.isNotBlank() && firstExisting(
                ctx, listOf(
                    "home/.local/bin/$cmd", "rootfs/usr/local/bin/$cmd", "rootfs/usr/bin/$cmd",
                )
            )
        }
        val byId = factory.associateBy { it.id }.toMutableMap()
        // npm 包名仅由清单显式声明；Claude Code 已切到官方 apt 包，不再探测 npm 全局目录。
        val npmFor: (String) -> String? = { id ->
            manifest?.firstOrNull { it.id == id }?.npmPackage
        }
        // manifest 卡片合并：按 id 覆盖内置（安装命令免发版更新），未知 id 追加
        manifest?.forEach { m ->
            val known = byId[m.id]
            val pkg = npmFor(m.id)
            val channel = if (m.channel.isNotBlank()) m.channel else known?.channel ?: "script"
            byId[m.id] = if (known != null) {
                val aptPkg = m.aptPackage ?: known.aptPackage
                val aptVer = if (channel == "apt") aptVersion(aptPkg) else null
                known.copy(
                    name = m.name.ifBlank { known.name },
                    desc = m.desc.ifBlank { known.desc },
                    launchCmd = m.launchCmd.ifBlank { known.launchCmd },
                    installCmd = m.installCmd.ifBlank { known.installCmd },
                    uninstallCmd = m.uninstallCmd ?: known.uninstallCmd,
                    channel = channel,
                    version = m.version ?: known.version,
                    url = m.url ?: known.url,
                    acpCmd = m.acpCmd ?: known.acpCmd,
                    entry = m.entry ?: known.entry,
                    sha256 = m.sha256 ?: known.sha256,
                    aptPackage = aptPkg,
                    installDir = m.installDir ?: known.installDir,
                    files = m.files.ifEmpty { known.files },
                    configs = m.configs.ifEmpty { known.configs },
                    npmPackage = pkg ?: known.npmPackage,
                    installed = if (channel == "apt") aptVer != null || known.installed else known.installed,
                    installedVersion = aptVer ?: pkg?.let { AgentManifest.installedVersion(ctx, it) },
                )
            } else {
                val aptVer = if (channel == "apt") aptVersion(m.aptPackage) else null
                AgentInfo(
                    id = m.id, name = m.name, desc = m.desc,
                    launchCmd = m.launchCmd, installCmd = m.installCmd,
                    installed = if (channel == "apt") aptVer != null || detectFor(m.id, m.launchCmd)
                    else detectFor(m.id, m.launchCmd),
                    npmPackage = pkg,
                    installedVersion = aptVer ?: pkg?.let { AgentManifest.installedVersion(ctx, it) },
                    uninstallCmd = m.uninstallCmd,
                    channel = channel,
                    version = m.version,
                    url = m.url,
                    acpCmd = m.acpCmd,
                    entry = m.entry,
                    sha256 = m.sha256,
                    aptPackage = m.aptPackage,
                    installDir = m.installDir,
                    files = m.files,
                    configs = m.configs,
                )
            }
        }
        // 展示顺序：出厂顺序优先，manifest 新增排后面；全部补版本探测
        val order = factory.map { it.id } + (manifest?.map { it.id } ?: emptyList())
            .filter { it !in factory.map { f -> f.id } }
        return order.mapNotNull { byId[it] }.map { a ->
            if (a.installedVersion == null) {
                if (a.channel == "apt") {
                    val v = aptVersion(a.aptPackage)
                    if (v != null) a.copy(installed = true, installedVersion = v) else a
                } else if (a.npmPackage == null) {
                    val pkg = npmFor(a.id)
                    a.copy(npmPackage = pkg, installedVersion = pkg?.let { AgentManifest.installedVersion(ctx, it) })
                } else a
            } else a
        }
    }

    /** 出厂版（APK 内置，等于 agents.json 的首发快照）。 */
    private fun factoryAgents(ctx: Context, rootfsInstalled: Boolean): List<AgentInfo> = listOf(
            AgentInfo(
                id = "claude-code",
                name = "Claude Code",
                // 2027-01-02：官方已提供签名 apt 仓库，改走 Debian 官方 .deb 包；
                // 仍兼容旧脚本安装路径用于迁移识别（更新/卸载时清理旧脚本入口）。
                desc = "Anthropic 官方编程助手，官方 apt 包安装，官方账号登录即用",
                launchCmd = "claude",
                installCmd = null,
                channel = "apt",
                version = "2027.01.02",
                aptPackage = "claude-code",
                entry = "/usr/bin/claude",
                files = emptyList(),
                configs = listOf("/root/.claude"),
                installed = rootfsInstalled && (
                    SoftwareNative.installedVersion(File(ctx.filesDir, "rootfs"), "claude-code") != null ||
                        firstExisting(
                            ctx,
                            listOf(
                                "home/.local/bin/claude",
                                "rootfs/usr/local/bin/claude",
                                "rootfs/usr/bin/claude",
                            )
                        )
                    ),
            ),
            AgentInfo(
                id = "hermes",
                name = "Hermes Agent",
                // 142 批：「本项目通道」＝走抱朴内置的模型来源，与终端 agent 各自的
                // 官方登录/Key 是两套并存的体系，UI 上不混写（设计文档 §10/§2）
                desc = "本项目通道的多技能 AI 助手",
                launchCmd = "hermes",
                installCmd = null,
                channel = "direct",
                version = "1.1.3",
                url = "https://github.com/pisces19860207/zhengdao-term/releases/download/hermes-v1.1.3-linux-arm64/hermes-1.1.3-linux-arm64.tar.zst",
                sha256 = "afc4538c62671a04504dc0eee482af0ced3b53e6ca8a959422d6189c6d32505a",
                installDir = "/root/.zhengdao/agents/hermes",
                entry = "/root/.local/bin/hermes",
                files = listOf("/root/.local/bin/hermes", "/root/.zhengdao/agents/hermes"),
                configs = listOf("/root/.hermes"),
                installed = rootfsInstalled && firstExisting(
                    ctx, listOf("home/.local/bin/hermes", "rootfs/usr/local/bin/hermes")
                ),
            ),
            AgentInfo(
                id = "antigravity",
                name = "AGY CLI（Antigravity）",
                // 142 批：说人话＝Google 账号登录；体积提示收在描述末尾（实测 201MB，
                // 次墨色不新开一行——装之前就让用户知道要占多少存储）
                desc = "Google 账号登录，Gemini/Claude 模型",
                sizeHint = "约 201MB",
                launchCmd = "agy",
                installCmd = "curl -fsSL https://antigravity.google/cli/install.sh | bash",
                channel = "script",
                entry = "/root/.local/bin/agy",
                files = listOf("/root/.local/bin/agy"),
                configs = listOf("/root/.config/antigravity"),
                installed = rootfsInstalled && firstExisting(
                    ctx, listOf(
                        "home/.local/bin/agy", "rootfs/usr/local/bin/agy",
                        "rootfs/usr/local/lib/agy",
                    )
                ),
            ),
            AgentInfo(
                id = "codex",
                name = "Codex CLI",
                // 142 批：官方登录或换自己的 Key 换基底（DeepSeek 可）——与抱朴的
                // 模型来源分开，不混写（设计文档 §10）
                desc = "OpenAI 官方编程 Agent，官方登录或换自己的 Key 换基底（DeepSeek 可）",
                // `--no-daemon` 不是装饰：非 root 的 Android 上 bubblewrap 起不来
                // （/proc/sys/kernel/overflowuid 读不到）⇒ Codex 的 pid-managed app-server
                // 子进程秒退。它是**顶层**标志，写在 exec 后面会报 unexpected argument。
                launchCmd = "codex --no-daemon",
                // 2026-12-16：官方 standalone 安装器（最新方式；npm 的 @openai/codex 是旧版，
                // 不再考虑）。装到 ~/.local/bin/codex，不预置任何配置，装完走官方登录；
                // 想换基底（DeepSeek 等）由用户自己在 guest 里配 —— 卡不做这件事。
                installCmd = "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
                channel = "script",
                entry = "/root/.local/bin/codex",
                files = listOf("/root/.local/bin/codex", "/root/.codex/packages/standalone"),
                configs = listOf("/root/.codex"),
                installed = rootfsInstalled && firstExisting(
                    ctx, listOf(
                        "rootfs/usr/bin/codex", "rootfs/usr/local/bin/codex", "home/.local/bin/codex",
                    )
                ),
                // 卸载只删程序，配置 ~/.codex 保留（与 claude-code / hermes 同一口径）；
                // standalone 安装器的程序本体在 ~/.codex/packages/standalone 与 ~/.local/bin/codex。
                uninstallCmd = "rm -f /root/.local/bin/codex 2>/dev/null; " +
                    "rm -rf /root/.codex/packages/standalone 2>/dev/null; " +
                    "echo '[卸载] Codex CLI 已删除（配置 ~/.codex 保留）'",
            ),
        )

    /** 状态卡折叠态的一行摘要。 */
    fun summaryLine(ctx: Context): String {
        val installedCount = agents(ctx).count { it.installed }
        val env = if (rootfsInstalled(ctx)) {
            val label = runCatching {
                com.example.zhengdao.rootfs.RootfsMarker.read(File(ctx.filesDir, "rootfs"))
                    ?.distro?.removePrefix("debian-")
            }.getOrNull()?.takeIf { it.isNotBlank() } ?: "13.8"
            "Debian $label 已安装"
        } else "环境未安装"
        return "Android ${Build.VERSION.RELEASE} · ${Build.SUPPORTED_ABIS.firstOrNull() ?: "未知"} · $env · $installedCount 个 Agent"
    }
}
