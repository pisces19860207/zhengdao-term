// 独立开发声明：本文件为本项目原创。可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.ui

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * hermes 按阶段安装的判据（2026-12-08 真机）。
 *
 * 真机事故链：
 * 1. pm 会按 `pm/lock.json` 的哈希校验 store 里的 uv，shim 对不上就把真二进制**重新下载
 *    回来** ⇒ 「安装前包一次」在后续阶段（实测 products）又裸奔 ⇒ `uv sync exited 2:
 *    failed to hardlink … Operation not permitted`。⇒ 必须**每个阶段前**重包。
 * 2. proot `--link2symlink` 把 install.sh staged clone 的 pack 硬链接降级成**指向临时目录的
 *    软链**，目录被 `mv` 走后悬空 ⇒ `git fsck` 满屏 `invalid sha1 pointer`，repository 阶段
 *    必然失败。⇒ 盘上源码树可用时**跳过 repository**，而不是让整轮安装失败。
 * 3. gateway 阶段在 proot 里注定失败并把退出码顶成 1 ⇒ 不跑 setup / gateway。
 */
class AgentInstallerStageLadderTest {

    private val ladder = AgentInstaller.hermesStageLadder(
        script = "/root/.zhengdao/scripts/hermes-install.sh",
        wrap = "/root/.zhengdao/scripts/hermes-uv-wrap.sh",
    )

    @Test
    fun `按阶段跑且跳过 setup 与 gateway`() {
        assertTrue(
            "阶段表必须是官方 ladder 去掉 setup/gateway",
            ladder.contains(
                "for s in prerequisites repository venv python-deps config products complete; do"
            ),
        )
        assertTrue("必须用 --stage 逐阶段跑", ladder.contains("--stage \"\$s\""))
        assertTrue("gateway 在 proot 里必失败，必须显式不装", ladder.contains("--no-gateway-service"))
        assertTrue("非交互", ladder.contains("--non-interactive"))
        assertFalse(
            "阶段表里不许出现 setup（需要用户输入）",
            Regex("for s in [^;]*\\bsetup\\b").containsMatchIn(ladder),
        )
        assertFalse(
            "阶段表里不许出现 gateway（proot 无服务管理器）",
            Regex("for s in [^;]*\\bgateway\\b").containsMatchIn(ladder),
        )
    }

    @Test
    fun `每个阶段前都重新包 uv`() {
        assertTrue("阶段函数必须先重包再跑", ladder.contains("__zd_stage() { s=\"\$1\"; "))
        assertTrue("重包入口", ladder.contains("__zd_wrap() { bash \"/root/.zhengdao/scripts/hermes-uv-wrap.sh\"; }; "))
        // 阶段体里：跳过分支之后立刻 __zd_wrap，再 bash install.sh
        val stageBody = ladder.substringAfter("__zd_stage() {").substringBefore("__zd_rc=0;")
        val firstWrap = stageBody.indexOf("__zd_wrap; ")
        val firstRun = stageBody.indexOf("--stage \"\$s\"")
        assertTrue("先重包、后跑阶段", firstWrap in 0 until firstRun)
    }

    @Test
    fun `阶段失败时重包后重试一次`() {
        assertTrue("失败要提示重试", ladder.contains("重新包 uv 后重试一次"))
        val retry = ladder.substringAfter("if [ \$rc -ne 0 ]; then ")
        assertTrue("重试前必须再包一次", retry.indexOf("__zd_wrap; ") < retry.indexOf("--stage \"\$s\""))
        assertTrue("重试仍是同一阶段", retry.contains("bash \"/root/.zhengdao/scripts/hermes-install.sh\" --stage \"\$s\""))
    }

    @Test
    fun `对象库损坏时跳过 repository 阶段`() {
        assertTrue("守卫函数", ladder.contains("__zd_broken() {"))
        assertTrue("认悬空软链（proot --link2symlink 遗留）", ladder.contains("pack-*.pack"))
        assertTrue("只认悬空的（-L 且 ! -e）", ladder.contains("[ -L \"\$f\" ] || continue; [ -e \"\$f\" ] && continue; return 0;"))
        assertTrue("HEAD 解析不出来也算坏", ladder.contains("rev-parse --verify HEAD"))
        assertTrue("盘上源码树不可用时不许跳过", ladder.contains("[ -f \"\$R/pm/lock.json\" ] || return 1; "))
        assertTrue("只在 repository 阶段生效", ladder.contains("if [ \"\$s\" = repository ]; then "))
        assertTrue("跳过必须同时要求源码树完整", ladder.contains("if __zd_broken && __zd_tree_ok; then "))
        assertTrue("跳过要看得见", ladder.contains("跳过 repository 阶段"))
    }

    @Test
    fun `工作树缺文件时先修复_缺锁文件不许继续`() {
        assertTrue("要有源码树完整性判据", ladder.contains("__zd_tree_ok() {"))
        assertTrue("pm/uv.lock 缺失必须算不完整（pm/runtime.py 必读）",
            ladder.contains("[ -f \"\$R/pm/uv.lock\" ]"))
        assertTrue("uv.lock 缺失必须算不完整", ladder.contains("[ -f \"\$R/uv.lock\" ]"))
        assertTrue("缺文件时从 git 补回", ladder.contains("__zd_repair() {"))
        assertTrue("只补工作树被删的跟踪文件", ladder.contains("git -C \"\$R\" ls-files -d -z"))
        assertTrue("补回后 checkout", ladder.contains("| xargs -0 -r git -C \"\$R\" checkout --; }; "))
        assertTrue("repository 阶段前先修一次", ladder.contains("if [ \"\$s\" = repository ]; then __zd_repair; "))
        assertTrue("repository 跑完再修一次并复核",
            ladder.contains("if [ \"\$s\" = repository ] && [ \$rc -eq 0 ]; then __zd_repair; "))
        assertTrue("修不好要明确停住而不是到 python-deps 才 FileNotFoundError",
            ladder.contains("仓库工作树不完整（缺 pm/uv.lock 或 uv.lock），请检查网络后重试\"; rc=1;"))
    }

    @Test
    fun `最终退出码落在 __zd_rc 上`() {
        assertTrue("初始 0", ladder.contains("__zd_rc=0; "))
        assertTrue("失败时取阶段 rc 并停止", ladder.contains("__zd_stage \"\$s\" || { __zd_rc=\$?; "))
        assertTrue("停止安装", ladder.contains("break; }; "))
    }

    @Test
    fun `重包脚本认 ELF 并写同一个 shim`() {
        val s = AgentInstaller.hermesUvWrapScript()
        assertTrue("扫所有 uv-* 目录（不钉版本）", s.contains("for d in /root/.hermes/tools/uv-*; do"))
        assertTrue("只包真二进制（ELF 魔数）", s.contains("[ \"\$magic\" = 7f454c46 ] || continue"))
        assertTrue("真身挪成 uv.real", s.contains("mv -f \"\$d/uv\" \"\$d/uv.real\""))
        assertTrue("shim 用 heredoc 内联", s.contains("<<'ZD_UV_SHIM'") && s.contains("\nZD_UV_SHIM\n"))
        assertTrue("内联的就是 EnvSelfHeal 那一份 shim", s.contains("export UV_LINK_MODE=copy"))
        assertTrue("必须可执行", s.contains("chmod 755 \"\$d/uv\""))
    }
}
