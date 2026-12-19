// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import com.example.zhengdao.rootfs.GithubMirror
import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * 终端 git 加速 + 加固（2026-10-11，用户：「能不能给终端里的 git 加下速和加固一下」）。
 *
 * ## 为什么要重做（旧写法的问题）
 * `terminal/ProotLauncher.kt:355-367`（旧）只在 `/root/.gitconfig` **不存在**时写一段
 * ```
 * [url "https://gh-proxy.com/https://github.com/"]
 *     insteadOf = https://github.com/
 * ```
 * 两个毛病：
 * 1. **只判存在**：镜像表以后再改，老环境永远停在旧的 gh-proxy.com 上（与 E-085 修过的
 *    zz-npm-registry / zz-cursor-bar 是同一个坑）；
 * 2. **全局 `insteadOf` 连 `push` 一起改道**：写操作会被送到第三方镜像 —— 凭据/令牌外泄的风险，
 *    且镜像普遍不收 push，用户只会看到一个莫名其妙的失败。**这是本次"加固"要修的主项。**
 *
 * ## 现在的做法
 * - `.gitconfig` 只放**加固键**（HTTP/1.1、低速断开、协议 v2、并行取数、对象校验），
 *   **绝不写 `insteadOf`**；写入按内容比对、幂等，并会清掉历史遗留的镜像段。
 * - 镜像改由 `/usr/local/bin/git` **包装器**在每次调用内临时注入
 *   （`GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_0`/`GIT_CONFIG_VALUE_0`，git ≥ 2.31）：
 *   只对 `clone|fetch|pull|ls-remote|submodule|archive` 生效，**`push` 等写操作一律 exec 真实 git**，
 *   进程退出即失效、不落盘、不影响用户自己的 git 配置。
 * - 源顺序 = 直连 → [GithubMirror.GIT_CHAIN]（实测支持 git 智能 HTTP 的源）× 重试次数；
 *   任一源成功即结束。`ZZ_GIT_DIRECT=1` 只直连、`ZZ_NO_GIT_WRAPPER=1` 完全绕过包装器。
 * - 每次尝试都写 `/root/.zz-git-accel.log`（只留最近 200 行），失败时打印出来给用户看。
 */
object GitAccel {

    const val BEGIN = "# >>> zhengdao git accel >>>"
    const val END = "# <<< zhengdao git accel <<<"

    /** 包装器自识别标记：文件里没有它，就**不覆盖**（可能是用户自己装的 git）。 */
    const val WRAPPER_MARK = "# zhengdao git accel wrapper"

    const val WRAPPER_REL_PATH = "usr/local/bin/git"
    const val LOG_PATH = "/root/.zz-git-accel.log"

    /** 历史/在用的镜像前缀：合并配置时要清掉它们留下的 `insteadOf` 段（用户自己的镜像不动）。 */
    private val KNOWN_MIRROR_PREFIXES =
        (GithubMirror.DOWNLOAD_CHAIN + GithubMirror.GIT_CHAIN + listOf(
            "https://hk.gh-proxy.com/",
            "https://hub.gitmirror.com/",
            "https://gh.llkk.cc/",
        )).distinct()

    /**
     * 把托管段合进既有 `.gitconfig`：**返回 null 表示"无需写盘"**（内容已一致 ⇒ 幂等）。
     * 合并/清理规则唯一真源在 Rust `gitaccel.merge_config`；Rust 不可用直接抛异常（fail-closed）。
     */
    fun mergeConfig(existing: String?): String? {
        val out = CoreNative.op(
            "gitaccel.merge_config",
            existing,
            KNOWN_MIRROR_PREFIXES.joinToString("\n"),
        ) ?: throw IllegalStateException("Rust gitaccel.merge_config 不可用（libzd_jni.so 加载失败）")
        return if (out.isEmpty()) null else out
    }

    /**
     * `/usr/local/bin/git` 包装器正文（唯一真源在 Rust `gitaccel.wrapper_script`；
     * 镜像链由 [GithubMirror.GIT_CHAIN] 传入；Rust 不可用直接抛异常，不保留 Kotlin 备用脚本）。
     */
    fun wrapperScript(): String {
        val mirrors = GithubMirror.GIT_CHAIN.joinToString(" ")
        return CoreNative.op("gitaccel.wrapper_script", mirrors, LOG_PATH)
            ?: throw IllegalStateException("Rust gitaccel.wrapper_script 不可用（libzd_jni.so 加载失败）")
    }

    /**
     * 落盘：`<homeDir>/.gitconfig`（按内容比对）＋ `<rootfsDir>/usr/local/bin/git`（包装器）。
     * 返回给人看的动作列表（供调用方日志/单测断言）；幂等时返回空列表。
     */
    fun apply(rootfsDir: File, homeDir: File): List<String> {
        val actions = mutableListOf<String>()

        val gitconfig = File(homeDir, ".gitconfig")
        val existing = if (gitconfig.isFile) runCatching { gitconfig.readText() }.getOrNull() else null
        val merged = mergeConfig(existing)
        if (merged != null) {
            gitconfig.parentFile?.mkdirs()
            gitconfig.writeText(merged)
            actions += if (existing == null) {
                "git 加固配置已写入（${gitconfig.path}）"
            } else {
                "git 配置已更新（清掉旧镜像段 + 加固键，${gitconfig.path}）"
            }
        }

        val wrapper = File(rootfsDir, WRAPPER_REL_PATH)
        val want = wrapperScript()
        val current = if (wrapper.isFile) runCatching { wrapper.readText() }.getOrNull() else null
        when {
            current == null -> {
                if (wrapper.parentFile?.let { it.isDirectory || it.mkdirs() } == true) {
                    wrapper.writeText(want)
                    wrapper.setExecutable(true, false)
                    actions += "git 加速包装器已就绪（/${WRAPPER_REL_PATH}）"
                }
            }
            !current.contains(WRAPPER_MARK) ->
                actions += "警告：/${WRAPPER_REL_PATH} 已存在且不是证道的包装器，拒绝覆盖"
            current != want || !wrapper.canExecute() -> {
                wrapper.writeText(want)
                wrapper.setExecutable(true, false)
                actions += "git 加速包装器已更新（/${WRAPPER_REL_PATH}）"
            }
        }
        return actions
    }
}
