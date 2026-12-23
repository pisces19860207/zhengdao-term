// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import android.content.Context
import androidx.core.content.edit
import com.example.zhengdao.terminal.AppSkin
import com.example.zhengdao.terminal.ShellTokens
import com.example.zhengdao.terminal.SkinTexturePattern
import com.example.zhengdao.terminal.SkinTextureSpec
import com.example.zhengdao.terminal.Skins
import com.example.zhengdao.terminal.TerminalBackgroundSpec
import com.example.zhengdao.terminal.TerminalPrefs
import com.example.zhengdao.terminal.TerminalTokens
import org.json.JSONArray
import org.json.JSONObject

/**
 * 皮肤持久化（v1 用系统自带 SharedPreferences + org.json，零新增依赖）。
 *
 * - 选中的皮肤 id 与旧 `terminal_color_scheme` 共用同一个键，旧值 classic/amber/green/system
 *   以及更早的 paper/catppuccin_mocha 都由 [Skins.builtIn] 接住；
 * - 自定义皮肤单独存 JSON；删除/损坏时回落到「跟随系统」，不让页面起不来；
 * - 阳光模式是独立开关，不改写用户选中的皮肤。
 */
object SkinStore {

    private const val PREFS = "zhengdao-ui"
    private const val KEY_CUSTOM_SKINS = "theme_custom_skins_v1"
    private const val KEY_SUNLIGHT = "theme_sunlight_enabled"
    private const val CUSTOM_PREFIX = "custom_"

    const val SUNLIGHT_MIN_TEXT_DP = 14
    const val SUNLIGHT_MIN_LINE_HEIGHT = 1.15f
    const val SUNLIGHT_MIN_VERTICAL_INSET_DP = 4

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun sunlightEnabled(context: Context): Boolean =
        prefs(context).getBoolean(KEY_SUNLIGHT, false)

    fun setSunlightEnabled(context: Context, enabled: Boolean) {
        prefs(context).edit { putBoolean(KEY_SUNLIGHT, enabled) }
    }

    fun customSkins(context: Context): List<AppSkin> =
        parseSkins(prefs(context).getString(KEY_CUSTOM_SKINS, null))

    fun allSkins(context: Context): List<AppSkin> =
        Skins.builtIns + customSkins(context)

    /** 当前选中的基础皮肤（不含系统深浅/阳光模式解析）。 */
    fun current(context: Context): AppSkin {
        val id = TerminalPrefs.schemeId(context)
        Skins.builtIn(id)?.let { return it }
        return customSkins(context).firstOrNull { it.id == id } ?: Skins.systemLight
    }

    /** 当前最终生效形态：解析跟随系统与阳光模式。 */
    fun effective(context: Context, systemDark: Boolean): AppSkin =
        Skins.effective(current(context), systemDark, sunlightEnabled(context))

    fun select(context: Context, skin: AppSkin) {
        TerminalPrefs.saveSchemeId(context, skin.id)
    }

    /** 配置快照导入用：认得出 id 才切换，未知 id 回落跟随系统。 */
    fun selectById(context: Context, id: String?): AppSkin {
        val target = Skins.builtIn(id) ?: customSkins(context).firstOrNull { it.id == id }
            ?: Skins.systemLight
        TerminalPrefs.saveSchemeId(context, target.id)
        return target
    }

    /** 保存/覆盖一个自定义皮肤；内置皮肤（尤其「跟随系统」）只读，不写入自定义表。 */
    fun saveCustom(context: Context, skin: AppSkin) {
        if (skin.builtIn || skin.adaptive || skin.id == Skins.ID_SYSTEM) return
        if (!skin.id.startsWith(CUSTOM_PREFIX)) return
        val list = customSkins(context).toMutableList()
        val index = list.indexOfFirst { it.id == skin.id }
        if (index >= 0) list[index] = skin else list.add(skin)
        writeCustom(context, list)
        SkinBackgrounds.prune(context, list.map { it.terminalBackground.imageName })
    }

    fun duplicate(context: Context, source: AppSkin, name: String): AppSkin {
        val existing = customSkins(context)
        val copiedBackground = source.terminalBackground.copy(
            imageName = SkinBackgrounds.copyToNew(context, source.terminalBackground.imageName),
        )
        val copy = AppSkin(
            id = newCustomId(existing.map { it.id }.toSet()),
            name = uniqueName(name, existing.map { it.name }.toSet() + reservedPresetNames(context)),
            builtIn = false,
            dark = source.dark,
            adaptive = false,
            sunlight = false,
            shell = source.shell,
            terminal = source.terminal,
            texture = source.texture.sanitized(),
            terminalBackground = copiedBackground,
        )
        saveCustom(context, copy)
        return copy
    }

    /** 导入一份皮肤草稿：忽略文件里的 id/内置标记，分配新 id 与不冲突的名字。 */
    fun importCustom(context: Context, draft: AppSkin): AppSkin {
        val existing = customSkins(context)
        val imported = draft.copy(
            id = newCustomId(existing.map { it.id }.toSet()),
            name = uniqueName(draft.name, existing.map { it.name }.toSet() + reservedPresetNames(context)),
            builtIn = false,
            adaptive = false,
            sunlight = false,
            texture = draft.texture.sanitized(),
            // 导出 JSON 只带配色，不打包图片；导入后沿用纯色画布。
            terminalBackground = TerminalBackgroundSpec.None,
        )
        saveCustom(context, imported)
        return imported
    }

    /** 内置预设（尤其「跟随系统」）只读：自定义皮肤不能占用它们的名字，避免看起来像被替换。 */
    private fun reservedPresetNames(context: Context): Set<String> =
        Skins.builtIns.flatMap { preset ->
            listOfNotNull(preset.name, builtInSkinNameRes(preset.id)?.let { context.getString(it) })
        }.toSet()

    private fun newCustomId(used: Set<String>): String {
        var candidate: String
        var n = 0
        do {
            candidate = CUSTOM_PREFIX + System.currentTimeMillis().toString(36) + "_" + n
            n++
        } while (candidate in used)
        return candidate
    }

    private fun uniqueName(raw: String, existing: Set<String>): String {
        val base = raw.trim().filterNot { it.isISOControl() }.take(24).ifBlank { "Custom" }
        if (base !in existing) return base
        var i = 2
        while (true) {
            val suffix = " $i"
            val candidate = base.take((24 - suffix.length).coerceAtLeast(1)) + suffix
            if (candidate !in existing) return candidate
            i++
        }
    }

    /** 删除自定义皮肤；若删的是当前皮肤，返回 true 表示已回落到默认。 */
    fun deleteCustom(context: Context, id: String): Boolean {
        val list = customSkins(context)
        if (list.none { it.id == id }) return false
        val remaining = list.filterNot { it.id == id }
        writeCustom(context, remaining)
        SkinBackgrounds.prune(context, remaining.map { it.terminalBackground.imageName })
        val wasSelected = TerminalPrefs.schemeId(context) == id
        if (wasSelected) TerminalPrefs.saveSchemeId(context, Skins.ID_SYSTEM)
        return wasSelected
    }

    /** 恢复默认主题：回到跟随系统并关闭阳光模式；自定义皮肤保留，避免误删用户作品。 */
    fun resetToDefault(context: Context) {
        TerminalPrefs.saveSchemeId(context, Skins.ID_SYSTEM)
        setSunlightEnabled(context, false)
    }

    fun effectiveSizeDp(context: Context): Int {
        val configured = TerminalPrefs.sizeDp(context)
        return if (sunlightEnabled(context)) {
            maxOf(configured, SUNLIGHT_MIN_TEXT_DP)
        } else {
            configured
        }
    }

    fun effectiveLineHeightMultiplier(context: Context): Float {
        val configured = TerminalPrefs.spacing(context).lineHeightMultiplier
        return if (sunlightEnabled(context)) {
            maxOf(configured, SUNLIGHT_MIN_LINE_HEIGHT)
        } else {
            configured
        }
    }

    fun effectiveVerticalInsetDp(context: Context): Int {
        val configured = TerminalPrefs.spacing(context).paddingVerticalDp
        return if (sunlightEnabled(context)) {
            maxOf(configured, SUNLIGHT_MIN_VERTICAL_INSET_DP)
        } else {
            configured
        }
    }

    // ── JSON 编码（SharedPreferences 内部使用；所有失败都安全回落） ─────────────

    private fun writeCustom(context: Context, skins: List<AppSkin>) {
        val array = JSONArray()
        skins.forEach { array.put(skinToJson(it)) }
        prefs(context).edit { putString(KEY_CUSTOM_SKINS, array.toString()) }
    }

    private fun skinToJson(skin: AppSkin): JSONObject = JSONObject().apply {
        put("id", skin.id)
        put("name", skin.name)
        put("dark", skin.dark)
        put("shell", shellToJson(skin.shell))
        put("terminal", terminalToJson(skin.terminal))
        put("texture", textureToJson(skin.texture))
        put("terminalBackground", terminalBackgroundToJson(skin.terminalBackground))
    }

    private fun shellToJson(shell: ShellTokens): JSONObject = JSONObject().apply {
        put("background", shell.background)
        put("surface", shell.surface)
        put("surfaceVariant", shell.surfaceVariant)
        put("primary", shell.primary)
        put("onPrimary", shell.onPrimary)
        put("primaryContainer", shell.primaryContainer)
        put("onPrimaryContainer", shell.onPrimaryContainer)
        put("secondary", shell.secondary)
        put("onSecondary", shell.onSecondary)
        put("secondaryContainer", shell.secondaryContainer)
        put("onSecondaryContainer", shell.onSecondaryContainer)
        put("tertiary", shell.tertiary)
        put("onTertiary", shell.onTertiary)
        put("tertiaryContainer", shell.tertiaryContainer)
        put("onTertiaryContainer", shell.onTertiaryContainer)
        put("error", shell.error)
        put("onError", shell.onError)
        put("errorContainer", shell.errorContainer)
        put("onErrorContainer", shell.onErrorContainer)
        put("onBackground", shell.onBackground)
        put("onSurface", shell.onSurface)
        put("onSurfaceVariant", shell.onSurfaceVariant)
        put("outline", shell.outline)
        put("outlineVariant", shell.outlineVariant)
        put("dialogContainer", shell.dialogContainer)
        put("onDialog", shell.onDialog)
        put("onDialogMuted", shell.onDialogMuted)
        put("dialogAction", shell.dialogAction)
        put("onDialogAction", shell.onDialogAction)
        put("dialogCancel", shell.dialogCancel)
        put("onDialogCancel", shell.onDialogCancel)
        put("dialogOutline", shell.dialogOutline)
    }

    private fun terminalToJson(terminal: TerminalTokens): JSONObject = JSONObject().apply {
        put("background", terminal.background)
        put("foreground", terminal.foreground)
        put("cursor", terminal.cursor)
        put("selection", terminal.selection)
        put("ansi", JSONArray().apply { terminal.ansi.forEach { put(it) } })
        put("ansiManual", terminal.ansiManual)
    }

    private fun textureToJson(texture: SkinTextureSpec): JSONObject = JSONObject().apply {
        put("pattern", texture.pattern.id)
        put("opacity", texture.opacity.toDouble())
    }

    private fun terminalBackgroundToJson(background: TerminalBackgroundSpec): JSONObject = JSONObject().apply {
        background.imageName?.let { put("imageName", it) }
        put("scrim", background.scrim.toDouble())
    }

    private fun parseTerminalBackground(obj: JSONObject?): TerminalBackgroundSpec {
        if (obj == null) return TerminalBackgroundSpec.None
        val imageName = obj.optString("imageName").trim().takeIf { it.isNotEmpty() }
        val scrim = obj.optDouble("scrim", TerminalBackgroundSpec.DEFAULT_SCRIM.toDouble()).toFloat()
        return TerminalBackgroundSpec(imageName = imageName, scrim = scrim).sanitized()
    }

    private fun parseSkins(raw: String?): List<AppSkin> {
        if (raw.isNullOrBlank()) return emptyList()
        val out = ArrayList<AppSkin>()
        runCatching {
            val array = JSONArray(raw)
            for (i in 0 until array.length()) {
                val obj = array.optJSONObject(i) ?: continue
                val id = obj.optString("id")
                if (!id.startsWith(CUSTOM_PREFIX)) continue
                val shell = parseShell(obj.optJSONObject("shell") ?: continue) ?: continue
                val terminal = parseTerminal(obj.optJSONObject("terminal") ?: continue) ?: continue
                val texture = parseTexture(obj.optJSONObject("texture"))
                val terminalBackground = parseTerminalBackground(obj.optJSONObject("terminalBackground"))
                val name = obj.optString("name", "Custom").trim().filterNot { it.isISOControl() }
                    .take(24).ifBlank { "Custom" }
                out.add(
                    AppSkin(
                        id = id,
                        name = name,
                        builtIn = false,
                        dark = obj.optBoolean("dark", false),
                        adaptive = false,
                        sunlight = false,
                        shell = shell,
                        terminal = terminal,
                        texture = texture,
                        terminalBackground = terminalBackground,
                    ),
                )
            }
        }
        return out
    }

    private fun parseShell(obj: JSONObject?): ShellTokens? {
        if (obj == null) return null
        val base = ShellTokens(
            background = obj.optLong("background").toInt(),
            surface = obj.optLong("surface").toInt(),
            surfaceVariant = obj.optLong("surfaceVariant").toInt(),
            primary = obj.optLong("primary").toInt(),
            onPrimary = obj.optLong("onPrimary").toInt(),
            primaryContainer = obj.optLong("primaryContainer").toInt(),
            onPrimaryContainer = obj.optLong("onPrimaryContainer").toInt(),
            secondary = obj.optLong("secondary").toInt(),
            onSecondary = obj.optLong("onSecondary").toInt(),
            secondaryContainer = obj.optLong("secondaryContainer").toInt(),
            onSecondaryContainer = obj.optLong("onSecondaryContainer").toInt(),
            tertiary = obj.optLong("tertiary").toInt(),
            onTertiary = obj.optLong("onTertiary").toInt(),
            tertiaryContainer = obj.optLong("tertiaryContainer").toInt(),
            onTertiaryContainer = obj.optLong("onTertiaryContainer").toInt(),
            error = obj.optLong("error").toInt(),
            onError = obj.optLong("onError").toInt(),
            errorContainer = obj.optLong("errorContainer").toInt(),
            onErrorContainer = obj.optLong("onErrorContainer").toInt(),
            onBackground = obj.optLong("onBackground").toInt(),
            onSurface = obj.optLong("onSurface").toInt(),
            onSurfaceVariant = obj.optLong("onSurfaceVariant").toInt(),
            outline = obj.optLong("outline").toInt(),
            outlineVariant = obj.optLong("outlineVariant").toInt(),
        )
        return base.copy(
            dialogContainer = obj.optLong("dialogContainer", base.dialogContainer.toLong()).toInt(),
            onDialog = obj.optLong("onDialog", base.onDialog.toLong()).toInt(),
            onDialogMuted = obj.optLong("onDialogMuted", base.onDialogMuted.toLong()).toInt(),
            dialogAction = obj.optLong("dialogAction", base.dialogAction.toLong()).toInt(),
            onDialogAction = obj.optLong("onDialogAction", base.onDialogAction.toLong()).toInt(),
            dialogCancel = obj.optLong("dialogCancel", base.dialogCancel.toLong()).toInt(),
            onDialogCancel = obj.optLong("onDialogCancel", base.onDialogCancel.toLong()).toInt(),
            dialogOutline = obj.optLong("dialogOutline", base.dialogOutline.toLong()).toInt(),
        )
    }

    private fun parseTerminal(obj: JSONObject?): TerminalTokens? {
        if (obj == null) return null
        val ansiArray = obj.optJSONArray("ansi") ?: return null
        if (ansiArray.length() < 16) return null
        val ansi = List(16) { ansiArray.optLong(it).toInt() }
        val background = obj.optLong("background").toInt()
        return TerminalTokens(
            background = background,
            foreground = obj.optLong("foreground").toInt(),
            cursor = obj.optLong("cursor").toInt(),
            selection = obj.optLong("selection").toInt(),
            ansi = ansi,
            ansiManual = obj.optBoolean("ansiManual", false),
        )
    }

    private fun parseTexture(obj: JSONObject?): SkinTextureSpec {
        if (obj == null) return SkinTextureSpec.None
        val pattern = SkinTextureSpec.pattern(obj.optString("pattern")) ?: SkinTexturePattern.NONE
        return SkinTextureSpec(pattern, obj.optDouble("opacity", 0.0).toFloat()).sanitized()
    }
}