// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import com.example.zhengdao.terminal.AppSkin
import com.example.zhengdao.terminal.ShellTokens
import com.example.zhengdao.terminal.SkinColor
import com.example.zhengdao.terminal.SkinTextureSpec
import com.example.zhengdao.terminal.TerminalTokens
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.roundToInt

/**
 * 皮肤导入导出（v2）：带版本号与 kind 的 JSON 文件，颜色用 #RRGGBB 便于人读，
 * 自身不依赖 Android，可在 JVM 单测里验证往返与坏文件拒绝。
 *
 * 导入时只采信皮肤数据：id / builtIn / adaptive / sunlight 均由 [SkinStore.importCustom] 重写，
 * 防止手工改文件冒充内置皮肤或覆盖现有皮肤。
 */
object SkinCodec {

    const val KIND = "zhengdao-skin"
    const val SCHEMA = 2
    const val MAX_CHARS = 64_000

    enum class Reason {
        EMPTY,
        TOO_LARGE,
        INVALID_JSON,
        WRONG_FORMAT,
        BAD_COLOR,
        BAD_ANSI,
        BAD_TEXTURE,
    }

    sealed interface DecodeResult {
        data class Success(val skin: AppSkin) : DecodeResult
        data class Failure(val reason: Reason) : DecodeResult
    }

    private class InvalidSkin(val reason: Reason) : Exception()

    fun encode(skin: AppSkin): String {
        val root = JSONObject().apply {
            put("kind", KIND)
            put("schema", SCHEMA)
            put("name", skin.name)
            put("dark", skin.dark)
            put("shell", shellToJson(skin.shell))
            put("terminal", terminalToJson(skin.terminal))
            put("texture", textureToJson(skin.texture.sanitized()))
        }
        return root.toString(2)
    }

    fun decode(raw: String?): DecodeResult {
        if (raw.isNullOrBlank()) return DecodeResult.Failure(Reason.EMPTY)
        if (raw.length > MAX_CHARS) return DecodeResult.Failure(Reason.TOO_LARGE)
        val root = try {
            JSONObject(raw)
        } catch (_: Exception) {
            return DecodeResult.Failure(Reason.INVALID_JSON)
        }
        return try {
            if (root.optString("kind") != KIND) throw InvalidSkin(Reason.WRONG_FORMAT)
            val schema = root.optInt("schema", 0)
            if (schema !in 1..SCHEMA) throw InvalidSkin(Reason.WRONG_FORMAT)
            val name = root.optString("name").trim()
                .filterNot { it.isISOControl() }
                .take(24)
                .ifBlank { "Custom" }
            val shell = parseShell(root.optJSONObject("shell"))
            val terminal = parseTerminal(root.optJSONObject("terminal"))
            val texture = parseTexture(root.optJSONObject("texture"))
            DecodeResult.Success(
                AppSkin(
                    id = "",
                    name = name,
                    builtIn = false,
                    dark = root.optBoolean("dark", false),
                    adaptive = false,
                    sunlight = false,
                    shell = shell,
                    terminal = terminal,
                    texture = texture,
                ),
            )
        } catch (e: InvalidSkin) {
            DecodeResult.Failure(e.reason)
        } catch (_: Exception) {
            DecodeResult.Failure(Reason.INVALID_JSON)
        }
    }

    /** SAF 创建文档的默认文件名：保留中文等可读字符，仅替换文件系统保留字符。 */
    fun exportFileName(name: String): String {
        val reserved = "\\/:*?\"<>|"
        val cleaned = name.trim()
            .map { ch -> if (ch.isISOControl() || ch in reserved) '_' else ch }
            .joinToString("")
            .trim('.', '_', ' ')
            .take(32)
            .ifBlank { "skin" }
        return "zhengdao-skin-$cleaned.json"
    }

    private fun shellToJson(shell: ShellTokens): JSONObject = JSONObject().apply {
        put("background", SkinColor.formatHex(shell.background))
        put("surface", SkinColor.formatHex(shell.surface))
        put("surfaceVariant", SkinColor.formatHex(shell.surfaceVariant))
        put("primary", SkinColor.formatHex(shell.primary))
        put("onPrimary", SkinColor.formatHex(shell.onPrimary))
        put("primaryContainer", SkinColor.formatHex(shell.primaryContainer))
        put("onPrimaryContainer", SkinColor.formatHex(shell.onPrimaryContainer))
        put("secondary", SkinColor.formatHex(shell.secondary))
        put("onSecondary", SkinColor.formatHex(shell.onSecondary))
        put("secondaryContainer", SkinColor.formatHex(shell.secondaryContainer))
        put("onSecondaryContainer", SkinColor.formatHex(shell.onSecondaryContainer))
        put("tertiary", SkinColor.formatHex(shell.tertiary))
        put("onTertiary", SkinColor.formatHex(shell.onTertiary))
        put("tertiaryContainer", SkinColor.formatHex(shell.tertiaryContainer))
        put("onTertiaryContainer", SkinColor.formatHex(shell.onTertiaryContainer))
        put("error", SkinColor.formatHex(shell.error))
        put("onError", SkinColor.formatHex(shell.onError))
        put("errorContainer", SkinColor.formatHex(shell.errorContainer))
        put("onErrorContainer", SkinColor.formatHex(shell.onErrorContainer))
        put("onBackground", SkinColor.formatHex(shell.onBackground))
        put("onSurface", SkinColor.formatHex(shell.onSurface))
        put("onSurfaceVariant", SkinColor.formatHex(shell.onSurfaceVariant))
        put("outline", SkinColor.formatHex(shell.outline))
        put("outlineVariant", SkinColor.formatHex(shell.outlineVariant))
        put("dialogContainer", SkinColor.formatHex(shell.dialogContainer))
        put("onDialog", SkinColor.formatHex(shell.onDialog))
        put("onDialogMuted", SkinColor.formatHex(shell.onDialogMuted))
        put("dialogAction", SkinColor.formatHex(shell.dialogAction))
        put("onDialogAction", SkinColor.formatHex(shell.onDialogAction))
        put("dialogCancel", SkinColor.formatHex(shell.dialogCancel))
        put("onDialogCancel", SkinColor.formatHex(shell.onDialogCancel))
        put("dialogOutline", SkinColor.formatHex(shell.dialogOutline))
    }

    private fun terminalToJson(terminal: TerminalTokens): JSONObject = JSONObject().apply {
        put("background", SkinColor.formatHex(terminal.background))
        put("foreground", SkinColor.formatHex(terminal.foreground))
        put("cursor", SkinColor.formatHex(terminal.cursor))
        put("selection", SkinColor.formatHex(terminal.selection))
        put("ansi", JSONArray().apply { terminal.ansi.forEach { put(SkinColor.formatHex(it)) } })
        put("ansiManual", terminal.ansiManual)
    }

    private fun textureToJson(texture: SkinTextureSpec): JSONObject = JSONObject().apply {
        put("pattern", texture.pattern.id)
        put("opacity", ((texture.opacity * 1000.0).roundToInt() / 1000.0))
    }

    private fun parseShell(obj: JSONObject?): ShellTokens {
        if (obj == null) throw InvalidSkin(Reason.BAD_COLOR)
        val base = ShellTokens(
            background = color(obj, "background"),
            surface = color(obj, "surface"),
            surfaceVariant = color(obj, "surfaceVariant"),
            primary = color(obj, "primary"),
            onPrimary = color(obj, "onPrimary"),
            primaryContainer = color(obj, "primaryContainer"),
            onPrimaryContainer = color(obj, "onPrimaryContainer"),
            secondary = color(obj, "secondary"),
            onSecondary = color(obj, "onSecondary"),
            secondaryContainer = color(obj, "secondaryContainer"),
            onSecondaryContainer = color(obj, "onSecondaryContainer"),
            tertiary = color(obj, "tertiary"),
            onTertiary = color(obj, "onTertiary"),
            tertiaryContainer = color(obj, "tertiaryContainer"),
            onTertiaryContainer = color(obj, "onTertiaryContainer"),
            error = color(obj, "error"),
            onError = color(obj, "onError"),
            errorContainer = color(obj, "errorContainer"),
            onErrorContainer = color(obj, "onErrorContainer"),
            onBackground = color(obj, "onBackground"),
            onSurface = color(obj, "onSurface"),
            onSurfaceVariant = color(obj, "onSurfaceVariant"),
            outline = color(obj, "outline"),
            outlineVariant = color(obj, "outlineVariant"),
        )
        // 旧版 v2 导出没有对话框色：缺失时按核心色派生，存在但格式错误仍拒绝。
        return base.copy(
            dialogContainer = optionalColor(obj, "dialogContainer", base.dialogContainer),
            onDialog = optionalColor(obj, "onDialog", base.onDialog),
            onDialogMuted = optionalColor(obj, "onDialogMuted", base.onDialogMuted),
            dialogAction = optionalColor(obj, "dialogAction", base.dialogAction),
            onDialogAction = optionalColor(obj, "onDialogAction", base.onDialogAction),
            dialogCancel = optionalColor(obj, "dialogCancel", base.dialogCancel),
            onDialogCancel = optionalColor(obj, "onDialogCancel", base.onDialogCancel),
            dialogOutline = optionalColor(obj, "dialogOutline", base.dialogOutline),
        )
    }

    private fun parseTerminal(obj: JSONObject?): TerminalTokens {
        if (obj == null) throw InvalidSkin(Reason.BAD_COLOR)
        val ansiArray = obj.optJSONArray("ansi") ?: throw InvalidSkin(Reason.BAD_ANSI)
        if (ansiArray.length() != 16) throw InvalidSkin(Reason.BAD_ANSI)
        val ansi = List(16) { index ->
            parseColor(ansiArray.opt(index)) ?: throw InvalidSkin(Reason.BAD_ANSI)
        }
        return TerminalTokens(
            background = color(obj, "background"),
            foreground = color(obj, "foreground"),
            cursor = color(obj, "cursor"),
            selection = color(obj, "selection"),
            ansi = ansi,
            ansiManual = obj.optBoolean("ansiManual", false),
        )
    }

    private fun parseTexture(obj: JSONObject?): SkinTextureSpec {
        if (obj == null) return SkinTextureSpec.None
        val pattern = SkinTextureSpec.pattern(obj.optString("pattern", "none"))
            ?: throw InvalidSkin(Reason.BAD_TEXTURE)
        val opacityValue = obj.opt("opacity")
        val opacity = when (opacityValue) {
            null -> 0f
            is Number -> opacityValue.toFloat()
            else -> throw InvalidSkin(Reason.BAD_TEXTURE)
        }
        if (!opacity.isFinite()) throw InvalidSkin(Reason.BAD_TEXTURE)
        return SkinTextureSpec(pattern, opacity).sanitized()
    }

    private fun color(obj: JSONObject, key: String): Int =
        parseColor(obj.opt(key)) ?: throw InvalidSkin(Reason.BAD_COLOR)

    private fun optionalColor(obj: JSONObject, key: String, fallback: Int): Int =
        if (obj.has(key)) color(obj, key) else fallback

    private fun parseColor(value: Any?): Int? = when (value) {
        is String -> SkinColor.parseHex(value)
        is Number -> {
            val raw = value.toLong()
            if (raw < 0L || raw > 0xFFFFFFFFL || (raw ushr 24) != 0xFFL) null else raw.toInt()
        }
        else -> null
    }
}