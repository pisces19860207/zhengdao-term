// 独立开发声明：本文件为本项目原创。可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

/**
 * hermes 自带 uv 包装器的**去钉死**判据（2026-12-08）。
 *
 * 真机事故：hermes 升级到 uv 0.13.5 + Python 3.14 后，
 * 1. 包装器只认 `uv-0.12.3-linux-arm64` ⇒ 新目录裸奔 ⇒ `uv sync exited 2`
 *    （failed to hardlink ... Operation not permitted）；
 * 2. 环境变量钉了 `UV_PYTHON=/usr/bin/python3` ⇒ uv 强制用系统 3.13，
 *    报 "incompatible with the project's Python requirement: ==3.14.*"。
 *
 * 本测试锁住修复后的两条口径：
 * - 包装器 shim 里**不许**再出现任何固定 uv 版本/下载地址（只做 copy 注入）；
 * - 目录发现必须命中任意 `uv-*` 版本，且忽略非 uv 目录与空目录。
 */
class EnvSelfHealUvWrapperTest {

    private fun tmp(): File = Files.createTempDirectory("zd-uv-wrap").toFile()

    @Test
    fun `shim 不钉 uv 版本也不带下载地址`() {
        val s = EnvSelfHeal.HERMES_UV_WRAPPER_SCRIPT
        assertFalse("shim 里不许再出现 0.12.3 这种固定版本", s.contains("0.12.3"))
        assertFalse("shim 里不许再出现 0.13.5 这种固定版本", s.contains("0.13.5"))
        assertFalse("shim 不许再下载任何东西", s.contains("github.com") || s.contains("curl"))
        assertTrue("必须注入 copy 模式（proot 无硬链接）", s.contains("UV_LINK_MODE=copy"))
        assertTrue("必须 exec 真身 uv.real", s.contains("uv.real"))
        assertTrue("uv.real 缺失时要能退回系统 uv", s.contains("/usr/local/bin/uv"))
        assertTrue("必须是可执行 shell 脚本", s.startsWith("#!/bin/sh"))
    }

    @Test
    fun `目录发现命中任意 uv 版本_忽略非 uv 与空目录`() {
        val tools = File(tmp(), "tools").apply { mkdirs() }
        File(tools, "uv-0.12.3-linux-arm64").apply { mkdirs(); File(this, "uv").writeText("x") }
        File(tools, "uv-0.13.5-linux-arm64").apply { mkdirs(); File(this, "uv").writeText("x") }
        File(tools, "chromium-1208-linux-arm64").apply { mkdirs(); File(this, "chrome").writeText("x") }
        File(tools, "uv-empty").mkdirs() // 没有 uv 文件：不参与包装

        val dirs = EnvSelfHeal.hermesUvDirs(tools).map { it.name }

        assertEquals(
            "必须命中任意版本、按名字排序，且不碰 chromium / 空目录",
            listOf("uv-0.12.3-linux-arm64", "uv-0.13.5-linux-arm64"),
            dirs,
        )
    }

    @Test
    fun `目录不存在时返回空表_不抛异常`() {
        assertTrue(EnvSelfHeal.hermesUvDirs(File(tmp(), "missing")).isEmpty())
    }
}
