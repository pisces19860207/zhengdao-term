// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
//
// 第七十五批（结构拆分第四阶段，§B 80 切片）验收：ProotLauncher 启动计划纯逻辑
// 抽取至 ProotLaunchRules 后的行为对账。
//
// 三条证据链：
// 1. **改前/改后逐字节对账**（本文件核心）：把抽取前的 env 表 / proot argv /
//    回退计划按原样硬编码为「改前」基准，helper 输出必须与之逐字节一致——
//    顺序、字面量、插值结果全部钉死；
// 2. **逐函数行为**：每个函数 ≥3 例（正常 / 边界 / 空值 / 含空格与中文的路径）；
// 3. **源码门禁**：launcher 里不得残留第二份实现（env 表 / fallbackPlan /
//    内存前缀 / 登录 bash 命令），helper 调用点必须在位，副作用编排
//    （持锁 / 写盘 / RunLog / 软链 / IssueCenter）必须仍在 launcher。
package com.example.zhengdao.terminal

import com.example.zhengdao.SrcRoots
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.testkit.TestAssume

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File

/**
 * §B 80 切片「ProotLauncher 启动计划纯逻辑抽取」的验收（2026-10-20）。
 *
 * 被测对象 `ProotLaunchRules`（internal object）：`buildLaunchPlanLocked()`
 * 里「值进值出」的部分——env 表、proot 参数串、存储/权限判定、回退计划构造、
 * 启动就绪判定。文件查询（`isFile`/`canExecute`）、软链刷新、mkdirs、
 * AppPrefs 读、RunLog、持锁调用按派工单口径**留在 ProotLauncher**，本测试
 * 第三部分用源码门禁钉住这条分界。
 */
class ProotLaunchRulesTest {

    /** T13 阶段 2：ProotLaunchRules 已无 Kotlin 回退，全部转发 Rust op；无 libzd_jni 时跳过。 */
    @Before
    fun requireRust() {
        TestAssume.assume(
            CoreNative.isRustAvailable(),
            "启动规则已迁到 Rust proot.* op；JVM 无 libzd_jni 时由 Rust 单测/golden 覆盖",
        )
    }

    /** 内存上限夹取上界（与 Rust `prootrules.rs` 一致，1 TB 虚拟空间）。 */
    private val MAX_MEM_MB = 1024 * 1024

    /** Gradle 单测的工作目录是模块目录 `app/`（单测以模块目录为工作目录）。 */
    private fun appFile(rel: String): File =
        SrcRoots.find(rel)

    private fun launcherSrc(): String =
        appFile("src/main/kotlin/com/example/zhengdao/terminal/ProotLauncher.kt")
            .also { assertTrue("找不到 ProotLauncher.kt：${it.path}", it.isFile) }
            .readText()

    private fun rulesSrc(): String =
        appFile("src/main/kotlin/com/example/zhengdao/terminal/ProotLaunchRules.kt")
            .also { assertTrue("找不到 ProotLaunchRules.kt：${it.path}", it.isFile) }
            .readText()

    /**
     * 剥掉 Kotlin 行注释 / 块注释 / 字符串内容，只留代码骨架。
     * 纯度门禁要用它——helper 的 KDoc 里光明正大写着「不碰 Android Context」，
     * 直接扫全文会把注释里的名词误判成副作用用法。
     */
    private fun codeOnly(src: String): String {
        val sb = StringBuilder()
        var i = 0
        var inStr = false
        while (i < src.length) {
            val c = src[i]
            val n = if (i + 1 < src.length) src[i + 1] else ' '
            if (inStr) {
                if (c == '\\') { i += 2; continue }
                if (c == '"') inStr = false
                i++
                continue
            }
            if (c == '"') { inStr = true; i++; continue }
            if (c == '/' && n == '/') {
                while (i < src.length && src[i] != '\n') i++
                continue
            }
            if (c == '/' && n == '*') {
                i += 2
                while (i + 1 < src.length && !(src[i] == '*' && src[i + 1] == '/')) i++
                i += 2
                continue
            }
            sb.append(c)
            i++
        }
        return sb.toString()
    }

    // ── 一、改前/改后对账（核心证据） ──────────────────────────────────────
    // 「改前」基准 = 抽取前 buildLaunchPlanLocked 里的原样字面量（值已按样本
    // 输入代入）；路径样本刻意含空格与中文（真机 /storage/emulated/0 下的
    // 「工作区」「证道」目录），插值错一位都会被抓到。

    @Test
    fun `env表_13项与P3收敛后逐字节一致`() {
        // P3：改用自研 libzd_proot.so 单二进制后，原 PROOT_TMP_DIR / LD_LIBRARY_PATH /
        // PROOT_LOADER 三项（talloc/shmem/loader 定位用）已随四件套一并移除。
        // （2026-12-08：删 UV_PYTHON=/usr/bin/python3——Hermes 要 Python 3.14，
        //   钉系统 3.13 会让 uv sync 直接失败；不钉后由 uv 按 requires-python 解析）
        // （2026-12-17：新增 COLORTERM=truecolor，启用终端 24-bit 真彩色输出）
        val expected = listOf(
            "PATH=/root/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
            "HOME=/root",
            "TERM=xterm-256color",
            "COLORTERM=truecolor",
            "LANG=C.UTF-8",
            "TZ=Asia/Shanghai",
            "UV_LINK_MODE=copy",
            "BUN_FEATURE_FLAG_DISABLE_IPV6=1",
            "DISABLE_TELEMETRY=1",
            "DISABLE_ERROR_REPORTING=1",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1",
            "NO_PROXY=localhost,127.0.0.1,::1",
            "no_proxy=localhost,127.0.0.1,::1",
        )
        val actual = ProotLaunchRules.envEntries(tzName = "Asia/Shanghai")
        assertEquals("env 项数变了（顺序即语义）", expected.size, actual.size)
        expected.forEachIndexed { i, want ->
            assertEquals("env[$i] 与期望不一致", want, actual[i])
        }
    }

    @Test
    fun `env表_TZ两种取值都随tzName原样流入`() {
        val geo = ProotLaunchRules.envEntries("Asia/Shanghai")
        assertEquals("TZ=Asia/Shanghai", geo[5])
        val posix = ProotLaunchRules.envEntries("CST-8")
        assertEquals("zoneinfo 缺失时退到 CST-8", "TZ=CST-8", posix[5])
        // 其余 12 项不受 tzName 影响
        assertEquals(geo - "TZ=Asia/Shanghai", posix - "TZ=CST-8")
    }

    @Test
    fun `完整argv_共享存储主会话mem512场景与改前逐字节一致`() {
        // 改前编排顺序（原 buildLaunchPlanLocked :501–628）：
        //   固定段 → [共享存储 bind + /sdcard] → 工作区 bind → 公共区 bind
        //   →（npm/pip 缓存 bind：bindSharedCache，未抽取，不参与本对账）
        //   → 收尾命令（永远在最后：bind 追加到 bash 之后会被当脚本路径执行，exit 127）
        val prootBinPath = "/data/app/~~p/lib/arm64/libzd_proot.so"
        val rootfsPath = "/data/user/0/com.example.zhengdao/files/rootfs"
        val homePath = "/data/user/0/com.example.zhengdao/files/home"
        val wsHostPath = "/storage/emulated/0/Android/data/com.example.zhengdao/files/工作区"
        val storeRootPath = "/storage/emulated/0/Download/证道"
        val expected = listOf(
            prootBinPath,
            "--kill-on-exit",
            "--link2symlink",
            "-r", rootfsPath,
            "-0",
            "-w", "/root",
            "-b", "/dev",
            "-b", "/proc",
            "-b", "/sys",
            "-b", "$homePath:/root",
            "-b", "/storage/emulated/0:/storage/emulated/0",
            "-b", "/sdcard:/sdcard",
            "-b", "$wsHostPath:/workspace",
            "-b", "$storeRootPath:/opt/zhengdao",
            "/bin/bash",
            "-lc",
            "ulimit -v 524288; exec /bin/bash -l",
        )
        val actual = buildList {
            addAll(ProotLaunchRules.baseArgs(prootBinPath, rootfsPath, homePath))
            addAll(ProotLaunchRules.sharedStorageBindArgs())
            addAll(ProotLaunchRules.workspaceBindArg(wsHostPath))
            addAll(ProotLaunchRules.storeRootBindArg(storeRootPath, "/opt/zhengdao"))
            addAll(ProotLaunchRules.guestCommandArgs(ProotLaunchRules.memLimitPrefix(512)))
        }
        assertEquals("argv 与改前不一致（共 ${expected.size} 项）", expected, actual)
    }

    @Test
    fun `完整argv_仅私有模式无mem场景与改前逐字节一致`() {
        val prootBinPath = "/data/app/~~p/lib/arm64/libzd_proot.so"
        val rootfsPath = "/data/user/0/com.example.zhengdao/files/rootfs"
        val homePath = "/data/user/0/com.example.zhengdao/files/home"
        val wsHostPath = "/storage/emulated/0/Android/data/com.example.zhengdao/files/工作区"
        val storeRootPath = "/storage/emulated/0/Download/证道"
        val expected = listOf(
            prootBinPath,
            "--kill-on-exit",
            "--link2symlink",
            "-r", rootfsPath,
            "-0",
            "-w", "/root",
            "-b", "/dev",
            "-b", "/proc",
            "-b", "/sys",
            "-b", "$homePath:/root",
            // 仅私有模式：无共享存储 bind、无 /sdcard（sharedStorageAllowed=false）
            "-b", "$wsHostPath:/workspace",
            "-b", "$storeRootPath:/opt/zhengdao",
            "/bin/bash",
            "-lc",
            "exec /bin/bash -l",
        )
        val actual = buildList {
            addAll(ProotLaunchRules.baseArgs(prootBinPath, rootfsPath, homePath))
            addAll(ProotLaunchRules.workspaceBindArg(wsHostPath))
            addAll(ProotLaunchRules.storeRootBindArg(storeRootPath, "/opt/zhengdao"))
            addAll(ProotLaunchRules.guestCommandArgs(ProotLaunchRules.memLimitPrefix(0)))
        }
        assertEquals("argv 与改前不一致（共 ${expected.size} 项）", expected, actual)
        assertTrue("guest 入口应为 login bash", actual.last().endsWith("exec /bin/bash -l"))
    }

    @Test
    fun `回退计划_五处字段与改前逐字节一致_路径含空格与中文`() {
        // 改前：private fun fallbackPlan(filesDir, cacheDir) = LaunchPlan(...)（:830–843）
        val filesDir = File("/data/user/0/com.example.zhengdao/files")
        val cacheDir = File("/data/user/0/com.example.zhengdao/cache")
        val plan = ProotLaunchRules.fallbackPlan(filesDir, cacheDir)
        assertEquals("/system/bin/sh", plan.cmd)
        assertEquals(listOf("-l"), plan.args.toList())
        assertEquals(
            listOf(
                "PATH=/system/bin:/system/xbin:/vendor/bin",
                "HOME=${filesDir.absolutePath}",
                "TMPDIR=${cacheDir.absolutePath}",
                "TERM=xterm-256color",
                "COLORTERM=truecolor",
                "LANG=C.UTF-8",
            ),
            plan.env.toList(),
        )
        assertTrue("isFallback 必须为 true（调用方据此撤问题）", plan.isFallback)
    }

    // ── 二、逐函数行为（每函数 ≥3 例） ────────────────────────────────────

    @Test
    fun `tzNameFor_有zoneinfo用地理名_没有退POSIX自包含写法`() {
        assertEquals("Asia/Shanghai", ProotLaunchRules.tzNameFor(true))
        assertEquals("CST-8", ProotLaunchRules.tzNameFor(false))
    }

    @Test
    fun `baseArgs_固定段与改前逐字节一致_顺序即语义`() {
        // 16 个元素：proot 本体 + 2 开关 + (-r rootfs) + -0 + (-w /root) + 4 组 bind。
        // home bind 必须是最后一项（其后是调用点追加的存储/缓存 bind 与收尾命令）。
        val expected = listOf(
            "/data/app/~~p/lib/arm64/libzd_proot.so",
            "--kill-on-exit",
            "--link2symlink",
            "-r", "/data/user/0/com.example.zhengdao/files/rootfs",
            "-0",
            "-w", "/root",
            "-b", "/dev",
            "-b", "/proc",
            "-b", "/sys",
            "-b", "/data/user/0/com.example.zhengdao/files/home:/root",
        )
        val actual = ProotLaunchRules.baseArgs(
            prootBinPath = "/data/app/~~p/lib/arm64/libzd_proot.so",
            rootfsPath = "/data/user/0/com.example.zhengdao/files/rootfs",
            homePath = "/data/user/0/com.example.zhengdao/files/home",
        )
        assertEquals(expected, actual)
        // home bind 必须是最后一项（其后是调用点追加的存储/缓存 bind 与收尾命令）
        assertTrue(
            "home bind 不在固定段末尾：${actual.last()}",
            actual.last() == "/data/user/0/com.example.zhengdao/files/home:/root",
        )
    }

    @Test
    fun `baseArgs_路径含空格与中文时原样拼入不做转义`() {
        val actual = ProotLaunchRules.baseArgs(
            prootBinPath = "/data/app/~~p/lib/arm64/libzd_proot.so",
            rootfsPath = "/storage/emulated/0/Download/证道/rootfs",
            homePath = "/storage/emulated/0/Android/data/com.example.zhengdao/files/home 目录",
        )
        assertEquals("/storage/emulated/0/Download/证道/rootfs", actual[4])
        assertEquals(
            "/storage/emulated/0/Android/data/com.example.zhengdao/files/home 目录:/root",
            actual.last(),
        )
    }

    @Test
    fun `sharedStorageBindArgs_固定两个bind_共享原路径加sdcard视图`() {
        assertEquals(
            listOf("-b", "/storage/emulated/0:/storage/emulated/0", "-b", "/sdcard:/sdcard"),
            ProotLaunchRules.sharedStorageBindArgs(),
        )
    }

    @Test
    fun `guestSymlinkTargetFor_共享路径去掉前缀挂到sdcard视图`() {
        assertEquals(
            "/sdcard/Download/证道",
            ProotLaunchRules.guestSymlinkTargetFor("/storage/emulated/0/Download/证道"),
        )
    }

    @Test
    fun `guestSymlinkTargetFor_恰好是共享根本身时落到sdcard根本身`() {
        assertEquals("/sdcard", ProotLaunchRules.guestSymlinkTargetFor("/storage/emulated/0"))
    }

    @Test
    fun `guestSymlinkTargetFor_非共享路径原样挂载不变`() {
        // 仅私有模式的工作区在 App 私有目录：removePrefix 不命中 ⇒ 原路径追加
        val priv = "/data/user/0/com.example.zhengdao/files/workspace"
        assertEquals("/sdcard$priv", ProotLaunchRules.guestSymlinkTargetFor(priv))
    }

    @Test
    fun `guestSymlinkTargetFor_路径含空格与中文时保持原样`() {
        assertEquals(
            "/sdcard/Android/data/com.example.zhengdao/files/工作区 备份",
            ProotLaunchRules.guestSymlinkTargetFor(
                "/storage/emulated/0/Android/data/com.example.zhengdao/files/工作区 备份"
            ),
        )
    }

    @Test
    fun `workspaceBindArg_工作区目录绑到guest的workspace`() {
        assertEquals(
            listOf("-b", "/storage/emulated/0/Android/data/com.example.zhengdao/files/工作区:/workspace"),
            ProotLaunchRules.workspaceBindArg(
                "/storage/emulated/0/Android/data/com.example.zhengdao/files/工作区"
            ),
        )
    }

    @Test
    fun `workspaceBindArg_仅私有模式的私有目录也走同一格式`() {
        assertEquals(
            listOf("-b", "/data/user/0/com.example.zhengdao/files/workspace:/workspace"),
            ProotLaunchRules.workspaceBindArg("/data/user/0/com.example.zhengdao/files/workspace"),
        )
    }

    @Test
    fun `storeRootBindArg_公共存放区绑到指定guest挂载点`() {
        assertEquals(
            listOf("-b", "/storage/emulated/0/Download/证道:/opt/zhengdao"),
            ProotLaunchRules.storeRootBindArg("/storage/emulated/0/Download/证道", "/opt/zhengdao"),
        )
    }

    @Test
    fun `storeRootBindArg_换挂载点时guest侧跟着换`() {
        assertEquals(
            listOf("-b", "/storage/emulated/0/Download/证道:/opt/other"),
            ProotLaunchRules.storeRootBindArg("/storage/emulated/0/Download/证道", "/opt/other"),
        )
    }

    @Test
    fun `parseMemLimitMb_正常数字原样解析`() {
        assertEquals(512, ProotLaunchRules.parseMemLimitMb("512"))
        assertEquals(1, ProotLaunchRules.parseMemLimitMb("1"))
        assertEquals(0, ProotLaunchRules.parseMemLimitMb("0"))
    }

    @Test
    fun `parseMemLimitMb_读不到与非法值都归零_默认关闭`() {
        assertEquals(0, ProotLaunchRules.parseMemLimitMb(null))
        assertEquals(0, ProotLaunchRules.parseMemLimitMb(""))
        assertEquals(0, ProotLaunchRules.parseMemLimitMb("abc"))
        assertEquals(0, ProotLaunchRules.parseMemLimitMb("1.5"))
        assertEquals(0, ProotLaunchRules.parseMemLimitMb("512MB"))
        assertEquals(0, ProotLaunchRules.parseMemLimitMb(" "))
    }

    @Test
    fun `parseMemLimitMb_负值按toIntOrNull原样返回_由前缀规则兜底成空`() {
        // 与原实现一致：解析层不夹负值，负值在 memLimitPrefix 处落地为空串
        assertEquals(-3, ProotLaunchRules.parseMemLimitMb("-3"))
        assertEquals("", ProotLaunchRules.memLimitPrefix(-3))
    }

    @Test
    fun `memLimitPrefix_开启时才生成ulimit前缀`() {
        assertEquals("ulimit -v 524288; ", ProotLaunchRules.memLimitPrefix(512))
        assertEquals("ulimit -v 1048576; ", ProotLaunchRules.memLimitPrefix(1024))
    }

    @Test
    fun `memLimitPrefix_关闭与零值一律空串`() {
        assertEquals("", ProotLaunchRules.memLimitPrefix(0))
        assertEquals("", ProotLaunchRules.memLimitPrefix(-1))
    }

    @Test
    fun `memLimitPrefix_MB换算成KB倍乘1024`() {
        // ulimit -v 的单位是 KB：memLimitMb * 1024
        assertEquals("ulimit -v 1024; ", ProotLaunchRules.memLimitPrefix(1))
        assertEquals("ulimit -v 10240; ", ProotLaunchRules.memLimitPrefix(10))
    }

    /** 从 `ulimit -v <KB>; ` 里把 KB 数抠出来（用于"是不是正数"的断言）。 */
    private fun ulimitKb(prefix: String): Long =
        prefix.removePrefix("ulimit -v ").removeSuffix("; ").toLong()

    @Test
    fun `memLimitPrefix_超大的值不再溢出成负数`() {
        // 旧实现是 Int 乘 Int：2097152 * 1024 溢出成 -2147483648 ⇒ ulimit 直接报错。
        val out = ProotLaunchRules.memLimitPrefix(2_097_152)
        assertTrue("ulimit 的 KB 数必须是正数", ulimitKb(out) > 0L)
        assertEquals(
            "ulimit -v ${MAX_MEM_MB.toLong() * 1024L}; ",
            out,
        )
    }

    @Test
    fun `memLimitPrefix_恰好在上界内按原值换算`() {
        // 上界本身（1 TB 虚拟空间）不被夹
        assertEquals(
            "ulimit -v ${MAX_MEM_MB.toLong() * 1024L}; ",
            ProotLaunchRules.memLimitPrefix(MAX_MEM_MB),
        )
        // 上界减 1 也不被夹
        assertEquals(
            "ulimit -v ${(MAX_MEM_MB - 1).toLong() * 1024L}; ",
            ProotLaunchRules.memLimitPrefix(MAX_MEM_MB - 1),
        )
    }

    @Test
    fun `memLimitPrefix_Int最大值也不会产出负数`() {
        val out = ProotLaunchRules.memLimitPrefix(Int.MAX_VALUE)
        assertTrue("ulimit 的 KB 数必须是正数", ulimitKb(out) > 0L)
        assertTrue(out.startsWith("ulimit -v "))
    }

    @Test
    fun `guestCommandArgs_直接以登录bash为入口`() {
        assertEquals(
            listOf("/bin/bash", "-lc", "exec /bin/bash -l"),
            ProotLaunchRules.guestCommandArgs(""),
        )
    }

    @Test
    fun `guestCommandArgs_内存前缀原样拼在命令最前面`() {
        assertEquals(
            listOf(
                "/bin/bash",
                "-lc",
                "ulimit -v 524288; exec /bin/bash -l",
            ),
            ProotLaunchRules.guestCommandArgs("ulimit -v 524288; "),
        )
        assertEquals(
            listOf(
                "/bin/bash",
                "-lc",
                "ulimit -v 1048576; exec /bin/bash -l",
            ),
            ProotLaunchRules.guestCommandArgs("ulimit -v 1048576; "),
        )
    }

    @Test
    fun `sharedStorageAllowed_真值表四种组合全对`() {
        assertTrue(ProotLaunchRules.sharedStorageAllowed(true, true))
        assertFalse("没存储权限不该 bind", ProotLaunchRules.sharedStorageAllowed(false, true))
        assertFalse("仅私有模式不该 bind", ProotLaunchRules.sharedStorageAllowed(true, false))
        assertFalse(ProotLaunchRules.sharedStorageAllowed(false, false))
    }

    @Test
    fun `rootfsReady_三项全就绪才走Debian`() {
        assertTrue(
            ProotLaunchRules.rootfsReady(
                prootIsFile = true, prootExecutable = true, markerIsFile = true,
            )
        )
    }

    @Test
    fun `rootfsReady_任何一项缺失都不就绪`() {
        assertFalse(ProotLaunchRules.rootfsReady(false, true, true))
        assertFalse(ProotLaunchRules.rootfsReady(true, false, true))
        assertFalse("安装标记缺失＝完全没装环境", ProotLaunchRules.rootfsReady(true, true, false))
        assertFalse(ProotLaunchRules.rootfsReady(false, false, false))
    }

    @Test
    fun `fallbackPlan_相同输入构造结果稳定可重复`() {
        val filesDir = File("/data/user/0/com.example.zhengdao/files")
        val cacheDir = File("/data/user/0/com.example.zhengdao/cache")
        val a = ProotLaunchRules.fallbackPlan(filesDir, cacheDir)
        val b = ProotLaunchRules.fallbackPlan(filesDir, cacheDir)
        // LaunchPlan 用数组字段，equals 按引用比——逐字段比内容
        assertEquals(a.cmd, b.cmd)
        assertEquals(a.args.toList(), b.args.toList())
        assertEquals(a.env.toList(), b.env.toList())
        assertEquals(a.isFallback, b.isFallback)
    }

    // ── 三、源码门禁（结构不回归） ────────────────────────────────────────

    private fun rustSrc(rel: String): String {
        val candidates = listOf(
            File("rust/$rel"),
            File("../rust/$rel"),
            File("../../rust/$rel"),
        )
        return candidates.firstOrNull { it.isFile }?.readText()
            ?: error("找不到 Rust 源码 $rel（试过：${candidates.joinToString { it.path }}）")
    }

    @Test
    fun `launcher_已切离proot启动规划_只保留虚席共享缓存清单`() {
        val launcher = launcherSrc()
        val code = codeOnly(launcher)
        assertTrue("必须保留共享缓存清单", launcher.contains("sharedCacheBindings"))
        assertFalse("不应再调用旧 runtime.prepare_launch", code.contains("runtime.prepare_launch"))
        assertFalse("不应再打包旧 encodePayload", code.contains("RuntimeLaunchCodec.encodePayload("))
        assertFalse("不应再触发旧资料库刷新编排", code.contains("KnowledgeBase.refresh(context)"))
        for (bad in listOf(
            "withPrepareLock", "buildLaunchPlanLocked", "withInstallLock",
            "writeText(", "Os.symlink", "mkdirs(", "deleteRecursively",
            "ProotLaunchRules.", "EnvSelfHeal.", "GitAccel.", "LegacySessionCleanup.",
            "PinnedAssets.", "DISABLE_TELEMETRY=1", "PATH=/root/.local/bin",
            "ulimit -v", "/storage/emulated/0", "CST-8",
        )) {
            assertFalse("launcher 里不应再出现「$bad」（策略/副作用应全部在 Rust）", launcher.contains(bad))
        }
    }

    @Test
    fun `rules_只留Rust转发_无Kotlin回退字面量`() {
        val rules = rulesSrc()
        for (lit in listOf(
            "DISABLE_TELEMETRY=1",
            "BUN_FEATURE_FLAG_DISABLE_IPV6=1",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1",
            "PATH=/root/.local/bin:/usr/local/sbin",
            "CST-8", "ulimit -v", "/storage/emulated/0", "/system/bin/sh",
        )) {
            assertFalse("rules 里不应保留回退字面量「$lit」", rules.contains(lit))
        }
        for (op in listOf(
            "proot.env", "proot.base_args", "proot.shared_storage_bind_args",
            "proot.guest_symlink_target", "proot.workspace_bind_arg",
            "proot.store_root_bind_arg", "proot.parse_mem_limit_mb",
            "proot.mem_limit_prefix", "proot.guest_command_args",
            "proot.shared_storage_allowed", "proot.rootfs_ready",
            "proot.fallback_plan", "proot.tz_name",
        )) {
            assertTrue("rules 必须转发 $op", rules.contains("\"$op\""))
        }
        assertEquals("helper 里 fallbackPlan 定义应恰好一份", 1, rules.split("fun fallbackPlan(").size - 1)
    }

    @Test
    fun `helper_必须是纯计算_不碰任何Android副作用`() {
        val code = codeOnly(rulesSrc())
        for (bad in listOf(
            "Context", "RunLog", "writeText", "mkdirs", "Os.symlink",
            "AppPrefs", "synchronized", "android.system", "IssueCenter",
        )) {
            assertFalse("helper 代码里出现了副作用符号「$bad」——纯逻辑层被污染", code.contains(bad))
        }
    }

    @Test
    fun `已纯函数未搬_sharedCacheBindings仍在launcher且helper没有第二份`() {
        val launcher = launcherSrc()
        val rules = rulesSrc()
        assertTrue("sharedCacheBindings 应仍在 launcher（薄转发 Rust op）", launcher.contains("fun sharedCacheBindings"))
        assertTrue("共享缓存清单必须走 Rust op", launcher.contains("runtime.shared_cache_bindings"))
        assertFalse("sharedCacheBindings 不该被搬进 rules（避免两份实现）", rules.contains("fun sharedCacheBindings"))
    }

    @Test
    fun `rust_是启动准备与t13策略唯一真源`() {
        val launch = rustSrc("core/src/runtime_launch.rs")
        for (needle in listOf(
            "\"runtime.prepare_launch\"", "install_busy", "GATE_CV", "install_begin",
            "install_end", "is_installing", "legacy_cleanup", "proot-asset-sha",
            "proot-fallback", "selfheal-dns", "selfheal-timezone", "selfheal-uv",
            "selfheal-uv-wrapper", "zz-cursor-bar.sh", "zzclean",
            "zz-npm-registry.sh", "zz-local-bin-path.sh", "zz-colors.sh",
            "zz-banner.sh", ".zhengdao-banner-pending", ".profile", ".ignore",
            "opt/zhengdao", "ensure_and_clean_rootfs_tmp", "shared_storage_bind_args",
            "guest_symlink_target_for", "workspace_bind_arg", "store_root_bind_arg",
            "guest_command_args", "proot.fallback_plan", "runtime.shared_cache_bindings",
        )) {
            assertTrue("Rust runtime_launch.rs 缺少唯一真源标记「$needle」", launch.contains(needle))
        }
        val prootrules = rustSrc("core/src/prootrules.rs") + "\n" + rustSrc("core/src/ops.rs")
        for (needle in listOf("DISABLE_TELEMETRY=1", "CST-8", "ulimit -v", "/storage/emulated/0")) {
            assertTrue("Rust prootrules/ops 缺少策略字面量「$needle」", prootrules.contains(needle))
        }
        val gitaccel = rustSrc("core/src/gitaccel.rs")
        for (needle in listOf(".gitconfig", "usr/local/bin/git", "gitaccel.apply", "known_mirror_prefixes")) {
            assertTrue("Rust gitaccel.rs 缺少唯一真源标记「$needle」", gitaccel.contains(needle))
        }
        val envSelfHeal = appFile("src/main/kotlin/com/example/zhengdao/terminal/EnvSelfHeal.kt").readText()
        for (bad in listOf("writeText", "mkdirs", "Os.symlink", "deleteRecursively")) {
            assertFalse("EnvSelfHeal 不应再自己做磁盘写操作「$bad」", envSelfHeal.contains(bad))
        }
    }
}
