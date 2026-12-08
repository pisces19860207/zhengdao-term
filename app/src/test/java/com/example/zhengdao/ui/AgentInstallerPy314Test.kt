// 独立开发声明：本文件为本项目原创。可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.ui

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * hermes 安装前缀的判据（2026-12-08）。
 *
 * 真机事故：Hermes v0.23.6 的 pm 自己设 `UV_PYTHON=sys.executable` 且
 * `UV_PYTHON_DOWNLOADS=never`，系统 python3=3.13.5 对 `==3.14.*` 必然失败。
 * 修复必须满足：
 * - 只作用于本条安装命令（不写 /usr/bin/python3、不改全局 PATH 文件）；
 * - 认 uv 已装的任意 3.14 补丁版本（`cpython-3.14-*`），不许钉死 3.14.9；
 * - 没有 3.14 时尝试 `uv python install 3.14` 一次。
 */
class AgentInstallerPy314Test {

    private val prefix = AgentInstaller.hermesPy314Prefix()

    @Test
    fun `前缀认任意 3_14 补丁版本_不钉死`() {
        assertTrue("必须按 cpython-3.14-* 发现目录", prefix.contains("cpython-3.14-*"))
        assertFalse("不许把 3.14.9 写死（hermes 会继续升补丁号）", prefix.contains("cpython-3.14.9"))
        assertTrue("没有 3.14 时要能自动装一次", prefix.contains("uv python install 3.14"))
    }

    @Test
    fun `前缀只做临时 shim_不动系统 python3`() {
        assertTrue("必须建 python3 -> python3.14 的 shim", prefix.contains(".py314bin"))
        assertTrue("shim 必须指向 python3.14", prefix.contains("python3.14"))
        assertTrue("必须只把 shim 目录前置到 PATH", prefix.contains("export PATH="))
        assertFalse("不许改 /usr/bin/python3（apt 依赖它）", prefix.contains("/usr/bin/python3"))
    }
}
