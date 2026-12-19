// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.rust.CoreNative
import java.io.File

/**
 * P3 模型 / 供应商页宿主侧薄桥：
 * 档案读写、切换前备份/格式校验/原子写全部在 Rust `providerstore.rs`。
 * Rust 不可用时一律 fail-closed 返回 null / false。
 */
object ProviderStore {

    val apps: List<String> = listOf("claude", "codex", "gemini", "kimi", "qwen", "dsh")

    data class Provider(
        val app: String,
        val id: String,
        val name: String,
        val baseUrl: String,
        val apiKey: String,
        val model: String,
        val active: Boolean,
        val configRel: String,
        val configExists: Boolean,
    )

    private fun homePath(home: File) = home.absolutePath

    fun list(home: File): List<Provider>? {
        val raw = CoreNative.op("provider.list", homePath(home), null, null, null) ?: return null
        if (raw.isBlank()) return emptyList()
        val out = mutableListOf<Provider>()
        for (line in raw.lines()) {
            if (line.isBlank()) continue
            val c = line.split('\t')
            if (c.size < 9) return null
            out += Provider(
                app = c[0],
                id = c[1],
                name = c[2],
                baseUrl = c[3],
                apiKey = c[4],
                model = c[5],
                active = c[6] == "1",
                configRel = c[7],
                configExists = c[8] == "1",
            )
        }
        return out
    }

    fun put(home: File, app: String, id: String, name: String, baseUrl: String, apiKey: String, model: String): Boolean {
        val payload = "$name\n$baseUrl\n$apiKey\n$model"
        return CoreNative.op("provider.put", homePath(home), app, id, payload) != null
    }

    /** 切换供应商；返回 Rust 的写入/备份报告，失败返回 null。 */
    fun switch(home: File, app: String, id: String): String? =
        CoreNative.op("provider.switch", homePath(home), app, id, null)?.takeIf { it.isNotBlank() }

    fun delete(home: File, app: String, id: String): Boolean =
        CoreNative.op("provider.delete", homePath(home), app, id, null) != null
}