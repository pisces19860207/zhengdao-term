// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.runtime

import com.example.zhengdao.SrcRoots
import com.example.zhengdao.rootfs.EnvUpdatePolicy
import com.example.zhengdao.rootfs.IndexTrust
import com.example.zhengdao.rootfs.InstallGate
import com.example.zhengdao.rootfs.PatchRef
import com.example.zhengdao.rootfs.RootfsCache
import com.example.zhengdao.rootfs.RootfsDelta
import com.example.zhengdao.rootfs.RootfsIndex
import com.example.zhengdao.rootfs.RootfsIndexFetcher
import com.example.zhengdao.rootfs.RootfsIndexParser
import com.example.zhengdao.rootfs.RootfsInstaller
import com.example.zhengdao.rootfs.RootfsMarker
import com.example.zhengdao.rust.CoreNative
import com.example.zhengdao.terminal.ProotLaunchRules
import com.example.zhengdao.testkit.TestAssume
import com.example.zhengdao.terminal.ProotLauncher
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

/**
 * T13 阶段 0：消费 `fixtures/runtime/` 下的 golden JSON 行为冻结对照。
 *
 * 只验证现有 Kotlin/Rust 纯逻辑/文件行为与 golden 一致；不改生产代码。
 * 阶段 1/2/3 的 Rust runtime 迁移落地后，必须继续让这些夹具逐字节通过。
 */
class RuntimeGoldenTest {

    /** T13 阶段 1 起 rootfs 策略/文件行为唯一真源在 Rust；JVM 无 libzd_jni 时跳过，由 Rust host 夹具覆盖。 */
    private fun requireRust() {
        TestAssume.assume(
            CoreNative.isRustAvailable(),
            "rootfs 策略已迁到 Rust；JVM 单测需 libzd_jni.so，golden 行为由 Rust runtime_golden 测试覆盖",
        )
    }

    // ── 极简 JSON 解析（测试专用，不引依赖；支持对象/数组/字符串/数字/布尔/null） ──

    private sealed interface J {
        data class Obj(val map: Map<String, J>) : J
        data class Arr(val items: List<J>) : J
        data class Str(val value: String) : J
        data class Num(val raw: String) : J
        data class Bool(val value: Boolean) : J
        data object Null : J
    }

    private class MiniJson(private val text: String) {
        private var i = 0

        fun parse(): J {
            val v = value()
            ws()
            require(i == text.length) { "JSON 尾部有多余内容（位置 $i）" }
            return v
        }

        private fun ws() {
            while (i < text.length && text[i].isWhitespace()) i++
        }

        private fun value(): J {
            ws()
            require(i < text.length) { "JSON 意外结束" }
            return when (val c = text[i]) {
                '{' -> obj()
                '[' -> arr()
                '"' -> J.Str(str())
                't' -> literal("true", J.Bool(true))
                'f' -> literal("false", J.Bool(false))
                'n' -> literal("null", J.Null)
                else -> if (c == '-' || c.isDigit()) num() else error("JSON 非法字符 '$c'（位置 $i）")
            }
        }

        private fun literal(word: String, v: J): J {
            require(text.startsWith(word, i)) { "JSON 期望 $word（位置 $i）" }
            i += word.length
            return v
        }

        private fun obj(): J.Obj {
            i++ // {
            val m = LinkedHashMap<String, J>()
            ws()
            if (i < text.length && text[i] == '}') { i++; return J.Obj(m) }
            while (true) {
                ws()
                require(i < text.length && text[i] == '"') { "JSON 对象键必须是字符串（位置 $i）" }
                val k = str()
                ws()
                require(i < text.length && text[i] == ':') { "JSON 期望 ':'（位置 $i）" }
                i++
                m[k] = value()
                ws()
                require(i < text.length) { "JSON 对象未闭合" }
                when (text[i]) {
                    ',' -> i++
                    '}' -> { i++; return J.Obj(m) }
                    else -> error("JSON 对象期望 ',' 或 '}'（位置 $i）")
                }
            }
        }

        private fun arr(): J.Arr {
            i++ // [
            val l = ArrayList<J>()
            ws()
            if (i < text.length && text[i] == ']') { i++; return J.Arr(l) }
            while (true) {
                l.add(value())
                ws()
                require(i < text.length) { "JSON 数组未闭合" }
                when (text[i]) {
                    ',' -> i++
                    ']' -> { i++; return J.Arr(l) }
                    else -> error("JSON 数组期望 ',' 或 ']'（位置 $i）")
                }
            }
        }

        private fun str(): String {
            i++ // "
            val sb = StringBuilder()
            while (i < text.length) {
                val c = text[i++]
                when (c) {
                    '"' -> return sb.toString()
                    '\\' -> {
                        require(i < text.length) { "JSON 转义未结束" }
                        when (val e = text[i++]) {
                            '"' -> sb.append('"')
                            '\\' -> sb.append('\\')
                            '/' -> sb.append('/')
                            'b' -> sb.append('\b')
                            'f' -> sb.append('\u000C')
                            'n' -> sb.append('\n')
                            'r' -> sb.append('\r')
                            't' -> sb.append('\t')
                            'u' -> {
                                require(i + 4 <= text.length) { "JSON \\u 转义不完整" }
                                sb.append(text.substring(i, i + 4).toInt(16).toChar())
                                i += 4
                            }
                            else -> error("JSON 非法转义 \\$e（位置 $i）")
                        }
                    }
                    else -> sb.append(c)
                }
            }
            error("JSON 字符串未闭合")
        }

        private fun num(): J.Num {
            val start = i
            if (text[i] == '-') i++
            while (i < text.length && (text[i].isDigit() || text[i] == '.' || text[i] == 'e' || text[i] == 'E' || text[i] == '+' || text[i] == '-')) i++
            return J.Num(text.substring(start, i))
        }
    }

    private fun J?.obj(): J.Obj = this as? J.Obj ?: error("期望 JSON 对象，实际 $this")
    private fun J?.arr(): List<J> = (this as? J.Arr)?.items ?: error("期望 JSON 数组，实际 $this")
    private fun J?.objOrNull(): J.Obj? = this as? J.Obj
    private fun J?.strOrNull(): String? = when (this) {
        is J.Str -> value
        J.Null, null -> null
        else -> error("期望 JSON 字符串或 null，实际 $this")
    }
    private fun J?.str(): String = strOrNull() ?: error("期望非空 JSON 字符串，实际 $this")
    private fun J?.long(): Long = (this as? J.Num)?.raw?.toLong() ?: (this as? J.Str)?.value?.toLong()
        ?: error("期望 JSON 数字，实际 $this")
    private fun J?.bool(): Boolean = (this as? J.Bool)?.value ?: error("期望 JSON 布尔，实际 $this")
    private operator fun J?.get(key: String): J? = (this as? J.Obj)?.map?.get(key)
    private fun J?.obj(key: String): J.Obj = this[key].obj()
    private fun J?.str(key: String): String = this[key].str()
    private fun J?.strOrNull(key: String): String? = this[key].strOrNull()
    private fun J?.long(key: String): Long = this[key].long()
    private fun J?.bool(key: String): Boolean = this[key].bool()
    private fun J?.strList(): List<String> = arr().map { it.str() }

    private fun fixture(name: String): J.Obj {
        val candidates = listOf(
            File("../fixtures/runtime/$name"),
            File("fixtures/runtime/$name"),
            File("../../fixtures/runtime/$name"),
        )
        val f = candidates.firstOrNull { it.isFile }
            ?: error("找不到 golden fixture $name（试过：${candidates.joinToString { it.path }}）")
        return MiniJson(f.readText(Charsets.UTF_8)).parse().obj()
    }

    // ── 1. 启动计划 golden ────────────────────────────────────────────────

    @Test
    fun `launch plan golden 全部场景逐字节一致`() {
        requireRust()
        val root = fixture("launch_plan.golden.json")
        val paths = root["paths"].obj()
        val filesDir = paths.str("filesDir")
        val cacheDir = paths.str("cacheDir")
        val prootBin = paths.str("prootBinPath")
        val rootfsDir = paths.str("rootfsDir")
        val homeDir = paths.str("homeDir")
        val wsHost = paths.str("wsHost")
        val storeRoot = paths.str("storeRoot")
        val cacheRoot = paths.str("sharedCacheRoot")
        val envs = root["env"].obj()
        val writes = root["writes"].obj()
        val commonWrites = writes["installedCommon"].strList()
        assertEquals("已安装态应写路径数被改动，需同步 golden", 20, commonWrites.size)

        val scenarios = root["scenarios"].arr()
        assertTrue("至少要有安装/回退 8 个场景", scenarios.size >= 8)
        for (raw in scenarios) {
            val sc = raw.obj()
            val id = sc.str("id")
            val inp = sc["inputs"].obj()
            val exp = sc["expected"].obj()
            val ready = ProotLaunchRules.rootfsReady(
                inp.bool("prootIsFile"), inp.bool("prootExecutable"), inp.bool("markerIsFile")
            )
            if (!ready) {
                val p = ProotLaunchRules.fallbackPlan(File(filesDir), File(cacheDir))
                assertEquals("[$id] fallback cmd", exp.str("cmd"), p.cmd)
                assertEquals("[$id] fallback args", exp["args"].strList(), p.args.toList())
                // Windows 主机的 File.absolutePath 会加盘符/反斜杠；把测试路径归一化回 Android 语义再比。
                val normEnv = p.env.map {
                    it.replace(File(filesDir).absolutePath, filesDir)
                        .replace(File(cacheDir).absolutePath, cacheDir)
                }
                assertEquals("[$id] fallback env", envs[exp.str("env")].strList(), normEnv)
                assertTrue("[$id] isFallback", p.isFallback)
                assertEquals("[$id] 早返点不写 rootfs/home", "none", exp.str("writesProfile"))
                continue
            }

            val tz = ProotLaunchRules.tzNameFor(inp.bool("zoneinfoPresent"))
            val env = ProotLaunchRules.envEntries(tz)
            assertEquals("[$id] env", envs[exp.str("env")].strList(), env)

            val shared = ProotLaunchRules.sharedStorageAllowed(
                inp.bool("storageGranted"), inp.bool("wsShared")
            )
            val args = mutableListOf<String>()
            args.addAll(ProotLaunchRules.baseArgs(prootBin, rootfsDir, homeDir))
            if (shared) args.addAll(ProotLaunchRules.sharedStorageBindArgs())
            args.addAll(ProotLaunchRules.workspaceBindArg(wsHost))
            args.addAll(ProotLaunchRules.storeRootBindArg(storeRoot, "/opt/zhengdao"))
            if (shared) {
                for ((kind, rel) in ProotLauncher.sharedCacheBindings()) {
                    args.add("-b")
                    args.add("$cacheRoot/$kind:/root/$rel")
                }
            }
            val memPrefix = ProotLaunchRules.memLimitPrefix(inp.long("memLimitMb").toInt())
            args.addAll(ProotLaunchRules.guestCommandArgs(memPrefix))

            assertEquals("[$id] cmd", exp.str("cmd"), prootBin)
            assertEquals("[$id] args", exp["args"].strList(), args)
            assertFalse("[$id] isFallback", exp.bool("isFallback"))
            assertEquals("[$id] writesProfile", "installedCommon", exp.str("writesProfile"))
            assertEquals("[$id] workspaceSymlink 条件", exp.bool("workspaceSymlink"), shared)
            assertEquals("[$id] sharedCacheBinds 条件", exp.bool("sharedCacheBinds"), shared)

            if (shared) {
                val wsLink = writes["conditional"].arr().map { it.obj() }
                    .first { it.str("path") == "{home}/工作区" }
                assertEquals(
                    "[$id] 工作区软链目标",
                    wsLink.str("target"),
                    ProotLaunchRules.guestSymlinkTargetFor(wsHost),
                )
            }
        }
    }

    private fun readRustSource(rel: String): String {
        val candidates = listOf(
            File("rust/$rel"),
            File("../rust/$rel"),
            File("../../rust/$rel"),
        )
        val f = candidates.firstOrNull { it.isFile }
            ?: error("找不到 Rust 源码 $rel（试过：${candidates.joinToString { it.path }}）")
        return f.readText(Charsets.UTF_8)
    }

    @Test
    fun `launch plan golden 的应写文件仍能在现有启动准备实现中找到落点`() {
        val root = fixture("launch_plan.golden.json")
        val common = root["writes"].obj()["installedCommon"].strList()
        val launcher = SrcRoots.find("src/main/kotlin/com/example/zhengdao/terminal/ProotLauncher.kt").readText()
        val envSelfHeal = SrcRoots.find("src/main/kotlin/com/example/zhengdao/terminal/EnvSelfHeal.kt").readText()
        val gitAccel = SrcRoots.find("src/main/kotlin/com/example/zhengdao/terminal/GitAccel.kt").readText()
        val rust = readRustSource("core/src/runtime_launch.rs") + "\n" +
            readRustSource("core/src/ops.rs") + "\n" +
            readRustSource("core/src/gitaccel.rs")
        val kb = SrcRoots.find("src/main/kotlin/com/example/zhengdao/core/kb/KnowledgeBase.kt").readText()
        val combined = launcher + "\n" + envSelfHeal + "\n" + gitAccel + "\n" + kb + "\n" + rust
        val probes = mapOf(
            "{rootfs}/etc/resolv.conf" to "resolv.conf",
            "{rootfs}/etc/hosts" to "etc/hosts",
            "{rootfs}/etc/localtime" to "ensure_timezone",
            "{rootfs}/etc/timezone" to "ensure_timezone",
            "{home}/.profile" to ".profile",
            "{rootfs}/etc/profile.d/zz-cursor-bar.sh" to "zz-cursor-bar.sh",
            "{rootfs}/usr/local/bin/zzclean" to "zzclean",
            "{rootfs}/etc/profile.d/zz-npm-registry.sh" to "zz-npm-registry.sh",
            "{rootfs}/etc/profile.d/zz-local-bin-path.sh" to "zz-local-bin-path.sh",
            "{rootfs}/etc/profile.d/zz-colors.sh" to "zz-colors.sh",
            "{rootfs}/etc/uv/uv.toml" to "ensure_uv_config",
            "{home}/.gitconfig" to ".gitconfig",
            "{rootfs}/usr/local/bin/git" to "usr/local/bin/git",
            "{home}/AGENTS.md" to "F_AGENTS",
            "{home}/CLAUDE.md" to "F_CLAUDE",
            "{wsHost}/.ignore" to ".ignore",
            "{rootfs}/opt/zhengdao/" to "opt/zhengdao",
            "{rootfs}/tmp/" to "ensure_and_clean_rootfs_tmp",
            "{rootfs}/etc/profile.d/zz-banner.sh" to "zz-banner.sh",
            "{rootfs}/tmp/.zhengdao-banner-pending" to ".zhengdao-banner-pending",
        )
        for (path in common) {
            val needle = probes[path] ?: error("golden 新增了未登记应写路径：$path")
            assertTrue("应写路径 $path 的实现落点「$needle」在现有代码中缺失", combined.contains(needle))
        }
    }

    // ── 2. rootfs 矩阵 golden ─────────────────────────────────────────────

    private fun indexOf(case: J.Obj, fx: J.Obj): RootfsIndex {
        val patchFrom = case["patchFrom"].strOrNull()
        val patch = patchFrom?.let {
            PatchRef(
                from = it,
                url = fx.str("patchUrl"),
                sha256 = fx.str("patchSha"),
                size = fx.long("patchSize"),
            )
        }
        return RootfsIndex(
            schema = 2,
            distro = fx.str("distro"),
            version = fx.str("version"),
            env = case["indexEnv"].strOrNull(),
            url = fx.str("indexUrl"),
            sha256 = case["indexSha"].strOrNull() ?: fx.str("fullSha"),
            size = case["indexSize"]?.let { n -> (n as? J.Num)?.raw?.toLong() } ?: fx.long("fullSize"),
            manifestUrl = null,
            patch = patch,
        )
    }

    private fun fetchOf(case: J.Obj, fx: J.Obj): RootfsIndexFetcher.FetchResult {
        val source = case["fetchSource"].strOrNull() ?: "test"
        return when (case.str("fetch")) {
            "ok" -> RootfsIndexFetcher.FetchResult.Ok(indexOf(case, fx), source)
            "unsigned" -> RootfsIndexFetcher.FetchResult.Unsigned(source)
            "bad_signature" -> RootfsIndexFetcher.FetchResult.BadSignature(source)
            "malformed" -> RootfsIndexFetcher.FetchResult.Malformed(source)
            "unreachable" -> RootfsIndexFetcher.FetchResult.Unreachable
            else -> error("未知 fetch 类型：${case.str("fetch")}")
        }
    }

    private fun markerOf(case: J.Obj, fx: J.Obj): RootfsMarker.Data? {
        val m = case["marker"].objOrNull() ?: return null
        return RootfsMarker.Data(
            distro = m["distro"].strOrNull(),
            env = m["env"].strOrNull(),
            installedAt = fx.str("installedAt"),
            archiveSha256 = m["archiveSha256"].strOrNull(),
        )
    }

    @Test
    fun `rootfs 更新决策矩阵逐字段一致`() {
        requireRust()
        val root = fixture("rootfs_matrix.golden.json")
        val fx = root["fixtures"].obj()
        val cases = root["updatePolicyCases"].arr()
        assertTrue(cases.size >= 10)
        for (raw in cases) {
            val c = raw.obj()
            val id = c.str("id")
            val d = EnvUpdatePolicy.decide(
                fetchOf(c, fx),
                c["installedEnv"].strOrNull(),
                markerOf(c, fx),
            )
            val exp = c["expected"].obj()
            when (exp.str("kind")) {
                "up_to_date" -> {
                    assertTrue("[$id] 期望 UpToDate，实际 $d", d is EnvUpdatePolicy.Decision.UpToDate)
                    d as EnvUpdatePolicy.Decision.UpToDate
                    assertEquals("[$id] distro", exp.str("distro"), d.distro)
                    assertEquals("[$id] env", exp.str("env"), d.env)
                    assertEquals("[$id] backfillEnv", exp["backfillEnv"].strOrNull(), d.backfillEnv)
                }
                "update_available" -> {
                    assertTrue("[$id] 期望 UpdateAvailable，实际 $d", d is EnvUpdatePolicy.Decision.UpdateAvailable)
                    d as EnvUpdatePolicy.Decision.UpdateAvailable
                    assertEquals("[$id] distro", exp.str("distro"), d.distro)
                    assertEquals("[$id] latestEnv", exp.str("latestEnv"), d.latestEnv)
                    assertEquals("[$id] installedEnv", exp["installedEnv"].strOrNull(), d.installedEnv)
                    assertEquals("[$id] canUseDelta", exp.bool("canUseDelta"), d.canUseDelta)
                    assertEquals("[$id] legacyMarker", exp.bool("legacyMarker"), d.legacyMarker)
                    assertEquals("[$id] fullSize", exp.long("fullSize"), d.fullSize)
                    assertEquals("[$id] patchSize", exp.long("patchSize"), d.patchSize)
                }
                "unavailable" -> {
                    assertTrue("[$id] 期望 Unavailable，实际 $d", d is EnvUpdatePolicy.Decision.Unavailable)
                    d as EnvUpdatePolicy.Decision.Unavailable
                    assertEquals("[$id] message", exp.str("message"), d.message)
                    assertEquals("[$id] log", exp.str("log"), d.log)
                }
                else -> error("未知期望 kind: $id")
            }
        }
    }

    @Test
    fun `rootfs 下载与本地准入矩阵一致`() {
        requireRust()
        val root = fixture("rootfs_matrix.golden.json")
        val fx = root["fixtures"].obj()

        for (raw in root["downloadGateCases"].arr()) {
            val c = raw.obj()
            val id = c.str("id")
            val exp = c["expected"].obj()
            val gate = IndexTrust.gateForDownload(fetchOf(c, fx))
            when (exp.str("kind")) {
                "allow" -> {
                    assertTrue("[$id] 期望 Allow，实际 $gate", gate is InstallGate.Allow)
                    gate as InstallGate.Allow
                    assertEquals("[$id] sha", exp.str("sha256"), gate.sha256)
                    assertEquals("[$id] source", exp.str("source"), gate.source)
                    assertEquals("[$id] fromSignedIndex", exp.bool("fromSignedIndex"), gate.fromSignedIndex)
                }
                "deny" -> {
                    assertTrue("[$id] 期望 Deny，实际 $gate", gate is InstallGate.Deny)
                    gate as InstallGate.Deny
                    assertEquals("[$id] title", exp.str("title"), gate.title)
                }
                else -> error("未知 gate 类型: $id")
            }
        }

        for (raw in root["localGateCases"].arr()) {
            val c = raw.obj()
            val id = c.str("id")
            val exp = c["expected"].obj()
            val gate = IndexTrust.gateForLocal(
                result = fetchOf(c, fx),
                localName = c.str("localName"),
                localSize = c.long("localSize"),
                sidecar = c["sidecar"].strOrNull(),
                remembered = c["remembered"].strOrNull(),
            )
            when (exp.str("kind")) {
                "allow" -> {
                    assertTrue("[$id] 期望 Allow，实际 $gate", gate is InstallGate.Allow)
                    gate as InstallGate.Allow
                    assertEquals("[$id] sha", exp.str("sha256"), gate.sha256)
                    assertEquals("[$id] source", exp.str("source"), gate.source)
                    assertEquals("[$id] note", exp["note"].strOrNull(), gate.note)
                    assertEquals("[$id] fromSignedIndex", exp.bool("fromSignedIndex"), gate.fromSignedIndex)
                    val wantAlts = exp["alternates"].arr().map { row ->
                        val p = row.arr()
                        p[0].str() to p[1].str()
                    }
                    assertEquals("[$id] alternates", wantAlts, gate.alternates)
                }
                "deny" -> {
                    assertTrue("[$id] 期望 Deny，实际 $gate", gate is InstallGate.Deny)
                    gate as InstallGate.Deny
                    assertEquals("[$id] title", exp.str("title"), gate.title)
                }
                else -> error("未知 gate 类型: $id")
            }
        }
    }

    @Test
    fun `rootfs SHA 候选链与 marker 文本解析渲染一致`() {
        requireRust()
        val root = fixture("rootfs_matrix.golden.json")

        for (raw in root["shaChoiceCases"].arr()) {
            val c = raw.obj()
            val id = c.str("id")
            val got = RootfsCache.pickExpectedSha(
                localName = c.str("localName"),
                localSize = c.long("localSize"),
                indexUrl = c["indexUrl"].strOrNull(),
                indexSize = c.long("indexSize"),
                indexSha = c["indexSha"].strOrNull(),
                sidecar = c["sidecar"].strOrNull(),
                onlineSha = c["onlineSha"].strOrNull(),
                rememberedSha = c["remembered"].strOrNull(),
            )
            val exp = c["expected"].obj()
            assertEquals("[$id] sha", exp.str("sha"), got.sha)
            assertEquals("[$id] source", exp.str("source"), got.source)
            assertEquals("[$id] staleSidecar", exp.bool("staleSidecar"), got.staleSidecar)
            val wantAlts = exp["alternates"].arr().map { row ->
                val p = row.arr()
                p[0].str() to p[1].str()
            }
            assertEquals("[$id] alternates", wantAlts, got.alternates)
        }

        for (raw in root["markerCases"].arr()) {
            val c = raw.obj()
            val id = c.str("id")
            val exp = c["expected"].objOrNull()
            if (exp != null) {
                val got = RootfsMarker.parse(c.str("inputText"))
                assertEquals("[$id] distro", exp["distro"].strOrNull(), got.distro)
                assertEquals("[$id] env", exp["env"].strOrNull(), got.env)
                assertEquals("[$id] installedAt", exp["installedAt"].strOrNull(), got.installedAt)
                assertEquals("[$id] archiveSha256", exp["archiveSha256"].strOrNull(), got.archiveSha256)
            } else {
                val inp = c["input"].obj()
                val got = RootfsMarker.render(
                    distro = inp["distro"].strOrNull(),
                    env = inp["env"].strOrNull(),
                    installedAt = inp["installedAt"].strOrNull(),
                    archiveSha256 = inp["archiveSha256"].strOrNull(),
                )
                assertEquals("[$id] render 正文", c.str("expectedText"), got)
            }
        }
    }

    @Test
    fun `rootfs 索引解析 补丁元数据与 env 信任锚一致`() {
        requireRust()
        val root = fixture("rootfs_matrix.golden.json")
        val fx = root["fixtures"].obj()

        for (raw in root["indexParseCases"].arr()) {
            val c = raw.obj()
            val id = c.str("id")
            val got = RootfsIndexParser.parse(c.str("json"))
            val exp = c["expected"].objOrNull()
            if (exp == null) {
                assertNull("[$id] 应解析失败", got)
            } else {
                requireNotNull(got) { "[$id] 应解析成功" }
                assertEquals("[$id] schema", exp.long("schema").toInt(), got.schema)
                assertEquals("[$id] distro", exp.str("distro"), got.distro)
                assertEquals("[$id] version", exp.str("version"), got.version)
                assertEquals("[$id] env", exp.str("env"), got.env)
                assertEquals("[$id] url", exp.str("url"), got.url)
                assertEquals("[$id] sha256", exp.str("sha256"), got.sha256)
                assertEquals("[$id] size", exp.long("size"), got.size)
                assertEquals("[$id] manifestUrl", exp["manifestUrl"].strOrNull(), got.manifestUrl)
                val p = exp["patchFrom"].strOrNull()
                if (p == null) assertNull("[$id] patch", got.patch) else {
                    val patch = got.patch ?: error("[$id] patch 不应为空")
                    assertEquals("[$id] patch.from", p, patch.from)
                    assertEquals("[$id] patch.url", exp.str("patchUrl"), patch.url)
                    assertEquals("[$id] patch.sha256", exp.str("patchSha256"), patch.sha256)
                    assertEquals("[$id] patch.size", exp.long("patchSize"), patch.size)
                }
            }
        }

        for (raw in root["deltaCases"].arr()) {
            val c = raw.obj()
            val id = c.str("id")
            when {
                c["text"].strOrNull() != null -> {
                    val got = RootfsDelta.parsePatchInfo(c.str("text"))
                    val exp = c["expected"].objOrNull()
                    if (exp == null) assertNull("[$id] 应拒绝", got) else {
                        requireNotNull(got) { "[$id] 应解析成功" }
                        assertEquals("[$id] base", exp.str("base"), got.base)
                        assertEquals("[$id] new", exp.str("new"), got.new)
                        assertEquals("[$id] deletes", exp["deletes"].strList(), got.deletes)
                    }
                }
                else -> {
                    val patch = PatchRef(c.str("patchFrom"), fx.str("patchUrl"), fx.str("patchSha"), fx.long("patchSize"))
                    assertEquals(
                        "[$id] canApplyTo",
                        c.bool("expected"),
                        RootfsDelta.canApplyTo(c["installedEnv"].strOrNull(), patch),
                    )
                }
            }
        }

        for (raw in root["installerEnvCases"].arr()) {
            val c = raw.obj()
            val id = c.str("id")
            assertEquals(
                "[$id] envForMarker",
                c["expected"].strOrNull(),
                RootfsInstaller.envForMarker(c.str("indexEnv"), c.str("indexSha"), c.str("actualSha")),
            )
        }
    }

    @Test
    fun `rootfs 文件树残局矩阵一致`() {
        requireRust()
        val root = fixture("rootfs_matrix.golden.json")
        val fx = root["fixtures"].obj()
        for (raw in root["filesystemCases"].arr()) {
            val c = raw.obj()
            val id = c.str("id")
            val dir = Files.createTempDirectory("zd-t13-golden").toFile()
            try {
                when (id) {
                    "marker-remembered-survives-rootfs-deletion" -> {
                        val files = File(dir, "files").apply { mkdirs() }
                        val rootfs = File(files, "rootfs").apply { mkdirs() }
                        val sha = c.str("archiveSha256")
                        RootfsMarker.write(rootfs, c.str("distro"), c.str("env"), fx.str("installedAt"), sha)
                        assertTrue(RootfsMarker.writeLastArchiveSha(files, sha))
                        assertEquals("env 读取一致", c.str("env"), RootfsMarker.installedEnv(rootfs))
                        assertEquals("根外副本一致", sha, RootfsMarker.rememberedArchiveSha(files))
                        rootfs.deleteRecursively()
                        assertNull("rootfs 删除后 marker 不可读", RootfsMarker.installedEnv(rootfs))
                        assertEquals("根外 still remembered", sha, RootfsMarker.rememberedArchiveSha(files))
                    }
                    "delta-baseline-mismatch-preserves-old-tree-and-tmp" -> {
                        val rootfs = File(dir, "rootfs")
                        RootfsMarker.write(rootfs, fx.str("distro"), c.str("installedEnv"), fx.str("installedAt"))
                        val keep = File(rootfs, "user-data.txt").apply { writeText("keep-me") }
                        val markerBefore = RootfsMarker.fileIn(rootfs).readText()
                        val tmp = File(dir, com.example.zhengdao.rootfs.RootfsInstaller.TMP_NAME)
                        tmp.mkdirs()
                        val tmpSentinel = File(tmp, "unfinished").apply { writeText("x") }
                        val patch = File(dir, "patch.tar.zst").apply { writeText("not-an-archive") }
                        val info = RootfsDelta.PatchInfo(c.str("patchBase"), c.str("patchNew"), listOf("etc/old"))
                        assertThrows(RootfsDelta.BaseMismatch::class.java) {
                            RootfsDelta.applyTo(rootfs, tmp, patch, info)
                        }
                        assertEquals("旧树文件未动", "keep-me", keep.readText())
                        assertEquals("marker 未动", markerBefore, RootfsMarker.fileIn(rootfs).readText())
                        assertTrue("基线失败发生在克隆/清理之前，tmp 不被清", tmpSentinel.isFile)
                    }
                    else -> error("未知 filesystemCase：$id")
                }
            } finally {
                dir.deleteRecursively()
            }
        }
    }
}