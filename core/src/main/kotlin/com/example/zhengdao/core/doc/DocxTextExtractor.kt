// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 依据的公开标准：ECMA-376（Office Open XML）、ZIP 容器格式（RFC 1951/deflate）、XML 1.0。
// ZIP/XML 解析已统一收归 Rust `docx` 模块（`docx.extract_b64` / `docx.extract_file`）。
package com.example.zhengdao.core.doc

import com.example.zhengdao.rust.CoreNative
import java.io.File
import java.util.Base64

/**
 * 资料库 **P3a · `.docx` 正文提取**（Kotlin 侧薄壳）。
 *
 * 解析（解 zip → `word/document.xml` → `<w:t>` 文本 + XML 实体还原 + 空白收敛）
 * 唯一真源在 Rust `rust/core/src/docx.rs`；这里只负责调用 `docx.extract_*`。
 * Rust 不可用一律 fail-closed 返回空串（调用方据此跳过），不保留 Kotlin 解析回退。
 */
object DocxTextExtractor {

    /** 提取出的正文长度上限（够 AI 读，不至于把内存/上下文撑爆）。 */
    const val MAX_TEXT_CHARS = 200_000

    /** 单个 `.docx` 文件大小上限：超过直接不试（避免白白解压一个巨大文件）。 */
    const val MAX_DOCX_BYTES = 40L * 1024 * 1024

    /** 判断是不是我们能处理的 `.docx`（按扩展名，不猜内容）。 */
    fun canHandle(name: String): Boolean = name.lowercase().endsWith(".docx")

    /**
     * 从 `.docx` 的**原始字节**里抽出正文（走 Rust `docx.extract_b64`）。
     * @return 提取出的纯文本；失败/Rust 不可用返回空串（**绝不是 null**）
     */
    fun extract(bytes: ByteArray): String {
        if (bytes.isEmpty()) return ""
        val out = CoreNative.op("docx.extract_b64", Base64.getEncoder().encodeToString(bytes))
            ?: return ""
        return out.take(MAX_TEXT_CHARS)
    }

    /** 直接从文件路径走 Rust `docx.extract_file`（避免大文件在 JVM 再走一遍 base64）。 */
    fun extractFile(file: File): String {
        if (!file.isFile || file.length() > MAX_DOCX_BYTES) return ""
        val out = CoreNative.op("docx.extract_file", file.absolutePath) ?: return ""
        return out.take(MAX_TEXT_CHARS)
    }
}