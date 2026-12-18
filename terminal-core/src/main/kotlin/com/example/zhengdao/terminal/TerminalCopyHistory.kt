// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import android.content.Context
import org.json.JSONArray

/** 复制历史（本机 SharedPreferences，最多 12 条，单条最多 8KB）。 */
object TerminalCopyHistory {

    private const val PREFS = "zhengdao-copy-history"
    private const val KEY = "items"
    private const val MAX_ITEMS = 12
    private const val MAX_CHARS = 8192

    fun list(ctx: Context): List<String> {
        val raw = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY, null) ?: return emptyList()
        return runCatching {
            val arr = JSONArray(raw)
            (0 until arr.length()).mapNotNull { arr.optString(it, "").takeIf { s -> s.isNotEmpty() } }
        }.getOrDefault(emptyList())
    }

    fun add(ctx: Context, text: String) {
        val clean = text.trimEnd()
        if (clean.isBlank()) return
        val capped = if (clean.length > MAX_CHARS) clean.take(MAX_CHARS) else clean
        val next = (listOf(capped) + list(ctx).filter { it != capped }).take(MAX_ITEMS)
        save(ctx, next)
    }

    fun clear(ctx: Context) = save(ctx, emptyList())

    private fun save(ctx: Context, items: List<String>) {
        val arr = JSONArray()
        items.forEach { arr.put(it) }
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putString(KEY, arr.toString()).apply()
    }
}