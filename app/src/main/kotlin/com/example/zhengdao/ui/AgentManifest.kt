// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.ui

import android.content.Context
import android.util.Log
import androidx.core.content.edit
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.rust.CoreNative
import org.json.JSONArray

/**
 * Agent 清单 manifest：Kotlin 侧只保留数据模型与缓存编排。
 *
 * 第 24/25 项：抓取（Contents API → raw → jsDelivr）、Ed25519 验签（Rust `ed25519`）
 * 与清单 JSON 结构解析/字段白名单清洗全部收归 Rust `rust/core/src/agents.rs`
 * （`agents.fetch_verified` / `agents.parse`）；Kotlin 不保留正则解析与网络回退。
 * Rust 不可用时明确失败（抛异常），刷新失败沿用最近一次验签通过的缓存，从无缓存回退出厂版。
 */
object AgentManifest {

    private const val TAG = "AgentManifest"
    private const val PREFS = "zhengdao-agents-manifest"
    // 2027-01-02：Claude Code 切官方 apt 渠道；旧缓存里的 script 渠道会继续覆盖出厂版，
    // 故换缓存键强制升级后重新拉取新签名清单（拉取失败则回退出厂版 apt 配置）。
    private const val KEY_BODY = "verified_body_v2"
    private const val KEY_TIME = "verified_at_v2"
    private const val TTL_MS = 6 * 60 * 60 * 1000L

    /**
     * 固化在 APK 里的 Ed25519 公钥（32 字节 raw，base64）。
     * 私钥在发布者本地（仓库外 ~/.zhengdao-keys/），签发流程见 tools/sign-agents-manifest.py。
     */
    private const val PUBLIC_KEY_B64 = "LW7JtVXGiZGrFBFl8x1wlyPBtBez7tNNWzz4AhSI54Q="

    /** manifest 条目（数据模型；字段解析/清洗在 Rust `agents.parse`）。 */
    data class Entry(
        val id: String,
        val name: String,
        val desc: String,
        val launchCmd: String,
        val installCmd: String,
        val npmPackage: String? = null,
        val uninstallCmd: String? = null,
        val channel: String = "script",
        val version: String? = null,
        val url: String? = null,
        val sha256: String? = null,
        val entry: String? = null,
        val acpCmd: String? = null,
        val aptPackage: String? = null,
        val installDir: String? = null,
        val files: List<String> = emptyList(),
        val configs: List<String> = emptyList(),
    )

    /** 解析清单文本（只在验签通过后调用；Rust 完成字段清洗与白名单校验）。 */
    fun parse(text: String): List<Entry> {
        val canonical = CoreNative.op("agents.parse", text)
            ?: throw IllegalStateException("Rust agents.parse 不可用（libzd_jni.so 加载失败）")
        val arr = JSONArray(canonical)
        val out = ArrayList<Entry>(arr.length())
        for (i in 0 until arr.length()) {
            val o = arr.getJSONObject(i)
            fun optStr(k: String): String? =
                if (o.isNull(k)) null else o.optString(k).takeIf { it.isNotEmpty() }
            val filesArr = o.optJSONArray("files")
            val configsArr = o.optJSONArray("configs")
            fun listOf(a: JSONArray?): List<String> =
                if (a == null) emptyList() else (0 until a.length()).map { a.getString(it) }
            out += Entry(
                id = o.getString("id"),
                name = o.getString("name"),
                desc = o.optString("desc"),
                launchCmd = o.getString("launchCmd"),
                installCmd = o.getString("installCmd"),
                npmPackage = optStr("npmPackage"),
                uninstallCmd = optStr("uninstallCmd"),
                channel = o.optString("channel", "script"),
                version = optStr("version"),
                url = optStr("url"),
                sha256 = optStr("sha256"),
                entry = optStr("entry"),
                acpCmd = optStr("acpCmd"),
                aptPackage = optStr("aptPackage"),
                installDir = optStr("installDir"),
                files = listOf(filesArr),
                configs = listOf(configsArr),
            )
        }
        return out
    }

    /** 已安装 Agent 的版本探测：读 rootfs 内 npm 全局包的 package.json（host 侧直接可见）。 */
    fun installedVersion(ctx: Context, npmPackage: String): String? = try {
        val pkgJson = java.io.File(ctx.filesDir, "rootfs/usr/lib/node_modules/$npmPackage/package.json")
        if (pkgJson.isFile) {
            Regex("\"version\"\\s*:\\s*\"([^\"]+)\"").find(pkgJson.readText())?.groupValues?.get(1)
        } else null
    } catch (_: Throwable) {
        null
    }

    /** 最近一次验签通过的条目（无缓存/Rust 不可用返回 null = 调用方用出厂版）。 */
    fun cached(ctx: Context): List<Entry>? = try {
        val p = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        p.getString(KEY_BODY, null)?.let { parse(it) }
    } catch (t: Throwable) {
        Log.w(TAG, "清单缓存读取/解析失败，回退出厂版: $t")
        null
    }

    fun cachedVersionText(ctx: Context): String = try {
        val p = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        p.getString(KEY_BODY, null)
            ?.let { Regex("\"version\"\\s*:\\s*([0-9]+)").find(it)?.groupValues?.get(1) }
            ?: "出厂版"
    } catch (_: Throwable) {
        "出厂版"
    }

    /**
     * 刷新（后台线程调用；结果回调任意线程）。
     * 抓取 + 验签 + 解析校验全在 Rust `agents.fetch_verified`。
     * @param force true = 忽略 TTL 立即拉取（设置页手动按钮）；false = 6 小时内跳过
     */
    fun refresh(ctx: Context, force: Boolean = false, onDone: ((applied: Boolean) -> Unit)? = null) {
        Log.i(TAG, "refresh 被调用 force=$force")
        val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (!force &&
            System.currentTimeMillis() - prefs.getLong(KEY_TIME, 0) < TTL_MS &&
            prefs.contains(KEY_BODY)
        ) {
            onDone?.invoke(false)
            return
        }
        Thread {
            var applied = false
            try {
                val body = CoreNative.op("agents.fetch_verified", PUBLIC_KEY_B64, CoreNative.DYNAMIC_PROXY)
                    ?: throw IllegalStateException("Rust agents.fetch_verified 不可用（libzd_jni.so 加载失败）")
                // Rust 已在验签通过后完成 parse_manifest 校验；这里再按数据模型解析一次
                parse(body)
                prefs.edit(commit = true) {
                    putString(KEY_BODY, body)
                    putLong(KEY_TIME, System.currentTimeMillis())
                }
                Log.i(TAG, "Agent 清单已更新（${cachedVersionText(ctx)}）")
                RunLog.log("Agent 清单已更新（${cachedVersionText(ctx)}）")
                applied = true
            } catch (t: Throwable) {
                Log.w(TAG, "清单刷新失败: ${t.message}")
                RunLog.log("Agent 清单刷新失败，沿用现有清单：${t.message}")
            }
            onDone?.invoke(applied)
        }.apply { isDaemon = true; name = "zd-manifest-refresh" }.start()
    }
}