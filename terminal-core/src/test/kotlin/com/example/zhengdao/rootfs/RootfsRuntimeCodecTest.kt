// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.rootfs

import com.example.zhengdao.rootfs.RootfsIndexFetcher.FetchResult
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * T13 阶段 3b：Rust `runtime.rootfs_fetch_index` / `runtime.rootfs_check_update`
 * 行协议响应的 Kotlin 薄壳解码矩阵（纯 JVM，不依赖 libzd_jni.so）。
 */
class RootfsRuntimeCodecTest {

    private val latestEnv = "64e5e26d4fbe48f3"
    private val oldEnv = "04c641b0f3ec4825"
    private val fullSha = "a".repeat(64)
    private val patchSha = "b".repeat(64)
    private val source = "http://127.0.0.1:1234/index.json"

    private fun h(s: String) = RootfsRuntimeCodec.hex(s)

    private fun fetchLinesOk(): MutableList<String> = mutableListOf(
        "V1", "FETCH", "ok", h(source),
        "2", h("debian-13.8"), h("13.8"), h(latestEnv.uppercase()),
        h("https://example.invalid/full.tar.zst"), h(fullSha), "201999860", "-",
        "1", h("04C641B0F3EC4825"), h("https://example.invalid/p.tar.zst"), h(patchSha), "59503051",
        "EVENTS", "2",
        "warn\t${h("该源的索引验签不通过：x")}",
        "info\t${h("索引验签通过：$source")}",
    )

    @Test
    fun `fetch响应解析_ok与补丁字段一致`() {
        val decoded = RootfsRuntimeCodec.decodeFetchResponse(fetchLinesOk().joinToString("\n"))
        requireNotNull(decoded)
        val ok = decoded.first as? FetchResult.Ok ?: error("期望 Ok，实际 ${decoded.first}")
        assertEquals(source, ok.source)
        assertEquals(2, ok.index.schema)
        assertEquals("debian-13.8", ok.index.distro)
        assertEquals("13.8", ok.index.version)
        assertEquals(latestEnv, ok.index.env)
        assertEquals(fullSha, ok.index.sha256)
        assertEquals(201999860L, ok.index.size)
        assertNull(ok.index.manifestUrl)
        val patch = ok.index.patch
        requireNotNull(patch)
        assertEquals(oldEnv, patch.from)
        assertEquals("https://example.invalid/p.tar.zst", patch.url)
        assertEquals(patchSha, patch.sha256)
        assertEquals(59503051L, patch.size)
        assertEquals(2, decoded.second.size)
        assertEquals("warn", decoded.second[0].level)
        assertTrue(decoded.second[1].message.contains("索引验签通过"))
    }

    @Test
    fun `fetch响应解析_四类失败与损坏响应`() {
        val unreachable = RootfsRuntimeCodec.decodeFetchResponse(
            listOf(
                "V1", "FETCH", "unreachable", "", "EVENTS", "1",
                "warn\t${h("索引抓取失败（已试全部源，一个字节都没拿到）")}",
            ).joinToString("\n"),
        )
        requireNotNull(unreachable)
        assertEquals(FetchResult.Unreachable, unreachable.first)
        assertEquals("warn", unreachable.second.single().level)

        val bad = RootfsRuntimeCodec.decodeFetchResponse(
            listOf(
                "V1", "FETCH", "bad_signature", h(source), "EVENTS", "1",
                "runlog\t${h("环境索引验签失败")}",
            ).joinToString("\n"),
        )
        requireNotNull(bad)
        assertEquals(FetchResult.BadSignature(source), bad.first)
        assertEquals("runlog", bad.second.single().level)

        val unsigned = RootfsRuntimeCodec.decodeFetchResponse(
            listOf("V1", "FETCH", "unsigned", h(source), "EVENTS", "0").joinToString("\n"),
        )
        assertEquals(FetchResult.Unsigned(source), unsigned?.first)
        val malformed = RootfsRuntimeCodec.decodeFetchResponse(
            listOf("V1", "FETCH", "malformed", h(source), "EVENTS", "0").joinToString("\n"),
        )
        assertEquals(FetchResult.Malformed(source), malformed?.first)

        // 非法十六进制 / 缺少 EVENTS / 未知日志级别：一律拒绝而不是吞掉。
        val badHex = fetchLinesOk().also { it[3] = "zz" }.joinToString("\n")
        assertNull(RootfsRuntimeCodec.decodeFetchResponse(badHex))
        val missingEvents = fetchLinesOk().dropLast(3).joinToString("\n")
        assertNull(RootfsRuntimeCodec.decodeFetchResponse(missingEvents))
        val badLevel = fetchLinesOk().also { it[it.size - 1] = "fatal\t${h("x")}" }.joinToString("\n")
        assertNull(RootfsRuntimeCodec.decodeFetchResponse(badLevel))
    }

    @Test
    fun `check响应解析_更新计划与标记`() {
        val lines = fetchLinesOk()
        lines += listOf(
            "DECISION", "UPDATE",
            h("debian-13.8"), h(latestEnv), h(oldEnv), "1", "0", "201999860", "59503051",
            "MARKER", "1",
            h("debian-13.8"), h(oldEnv), "-", h(fullSha),
        )
        val parsed = RootfsRuntimeCodec.decodeCheckResponse(lines.joinToString("\n"))
        requireNotNull(parsed)
        assertTrue(parsed.fetch is FetchResult.Ok)
        val decision = parsed.decision as? EnvUpdatePolicy.Decision.UpdateAvailable
            ?: error("期望 UpdateAvailable，实际 ${parsed.decision}")
        assertEquals(latestEnv, decision.latestEnv)
        assertEquals(oldEnv, decision.installedEnv)
        assertTrue(decision.canUseDelta)
        assertFalse(decision.legacyMarker)
        assertEquals(201999860L, decision.fullSize)
        assertEquals(59503051L, decision.patchSize)
        val marker = parsed.marker
        requireNotNull(marker)
        assertEquals("debian-13.8", marker.distro)
        assertEquals(oldEnv, marker.env)
        assertNull(marker.installedAt)
        assertEquals(fullSha, marker.archiveSha256)
        assertEquals(2, parsed.events.size)
    }

    @Test
    fun `check响应解析_最新补写与不可用`() {
        val upToDate = RootfsRuntimeCodec.decodeCheckResponse(
            listOf(
                "V1", "FETCH", "unreachable", "", "EVENTS", "1", "warn\t${h("不可达")}",
                "DECISION", "UP_TO_DATE", h("debian-13.8"), h(latestEnv), h(oldEnv),
                "MARKER", "0",
            ).joinToString("\n"),
        )
        requireNotNull(upToDate)
        assertEquals(FetchResult.Unreachable, upToDate.fetch)
        val d = upToDate.decision as? EnvUpdatePolicy.Decision.UpToDate
            ?: error("期望 UpToDate，实际 ${upToDate.decision}")
        assertEquals(latestEnv, d.env)
        assertEquals(oldEnv, d.backfillEnv)
        assertNull(upToDate.marker)

        val unavailable = RootfsRuntimeCodec.decodeCheckResponse(
            listOf(
                "V1", "FETCH", "unreachable", "", "EVENTS", "1", "warn\t${h("不可达")}",
                "DECISION", "UNAVAILABLE", h("取不到环境索引"), h("检查环境更新：索引不可达"),
                "MARKER", "1", h("debian-13.8"), h(oldEnv), h("2026-12-18T20:49:18+08:00"), h(fullSha),
            ).joinToString("\n"),
        )
        requireNotNull(unavailable)
        val u = unavailable.decision as? EnvUpdatePolicy.Decision.Unavailable
            ?: error("期望 Unavailable，实际 ${unavailable.decision}")
        assertEquals("取不到环境索引", u.message)
        assertEquals("检查环境更新：索引不可达", u.log)
        assertEquals("2026-12-18T20:49:18+08:00", unavailable.marker?.installedAt)
    }

    @Test
    fun `decision解析_非法布尔标记与缺失字段返回null`() {
        val badFlag = listOf(
            "UPDATE", h("debian-13.8"), h(latestEnv), "-", "x", "0", "1", "2",
        ).joinToString("\n")
        assertNull(RootfsRuntimeCodec.decodeDecision(RootfsRuntimeCodec.LineCursor(badFlag)))

        val missing = listOf("UPDATE", h("debian-13.8"), h(latestEnv)).joinToString("\n")
        assertNull(RootfsRuntimeCodec.decodeDecision(RootfsRuntimeCodec.LineCursor(missing)))

        val badHex = listOf("UP_TO_DATE", h("debian-13.8"), "zz", "-").joinToString("\n")
        assertNull(RootfsRuntimeCodec.decodeDecision(RootfsRuntimeCodec.LineCursor(badHex)))

        val unknown = RootfsRuntimeCodec.decodeDecision(RootfsRuntimeCodec.LineCursor("WHAT"))
        assertNull(unknown)
    }
}