// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.rootfs

import com.example.zhengdao.rust.CoreNative

/**
 * GitHub 加速镜像策略（全项目唯一的镜像表）。
 *
 * T13 阶段 1：镜像链常量与候选补全全部唯一真源在 Rust
 * （`rootfs.mirror_chain` / `rootfs.github_candidates`）；Kotlin 不再保留字面量镜像表。
 * Rust 不可用一律抛错（fail-closed），调用方明确失败。
 *
 * 两条通道必须分开配：下载最快的 ghfast.top 不转 git 协议；两条链都保留直连在首位，
 * 镜像转发的是同一份字节（下载侧另有 SHA256 校验、git 侧有对象哈希）。
 */
object GithubMirror {

    private fun chain(which: String): List<String> {
        val out = CoreNative.op("rootfs.mirror_chain", which)
            ?: throw IllegalStateException("Rust rootfs.mirror_chain($which) 不可用")
        return out.split('\n').filter { it.isNotEmpty() }
    }

    /** 下载通道（release 资产 / rootfs / 更新包 …）。 */
    val DOWNLOAD_CHAIN: List<String> get() = chain("download")

    /** git 智能 HTTP 通道（clone / fetch）：只放实测支持 git 协议的源。 */
    val GIT_CHAIN: List<String> get() = chain("git")

    /**
     * 给一个 github.com 直链补镜像候选（主源在首位）。已经是某个镜像地址的不二次套娃。
     */
    fun candidates(url: String, chain: List<String> = DOWNLOAD_CHAIN): List<String> {
        val out = CoreNative.op("rootfs.github_candidates", url, chain.joinToString("\n"))
            ?: throw IllegalStateException("Rust rootfs.github_candidates 不可用")
        return out.split('\n').filter { it.isNotEmpty() }
    }
}