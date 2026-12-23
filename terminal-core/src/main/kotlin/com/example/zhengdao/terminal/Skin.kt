// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import java.util.Locale
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

private val OPAQUE_BLACK = 0xFF000000.toInt()
private val OPAQUE_WHITE = 0xFFFFFFFF.toInt()

/**
 * 全盘皮肤 v1 的数据模型：壳面（Material 壳页）与终端（画布/ANSI）共用一份皮肤。
 *
 * 颜色统一用不透明 ARGB Int 存储，不依赖 Compose，方便 :terminal-core 做纯 JVM 单测，
 * 也方便终端调色板直接写入。壳面的容器色与 onXxx 由核心令牌派生，避免改一个主色后
 * 按钮文字失去对比度；用户仍可在编辑页直接调正文 / 次要文字 / 描边。对话框另有一组
 * 独立令牌（底色、正文、危险主按钮、取消按钮与描边），让危险命令确认框随皮肤切换。
 */
data class ShellTokens(
    val background: Int,
    val surface: Int,
    val surfaceVariant: Int,
    val primary: Int,
    val onPrimary: Int,
    val primaryContainer: Int,
    val onPrimaryContainer: Int,
    val secondary: Int,
    val onSecondary: Int,
    val secondaryContainer: Int,
    val onSecondaryContainer: Int,
    val tertiary: Int,
    val onTertiary: Int,
    val tertiaryContainer: Int,
    val onTertiaryContainer: Int,
    val error: Int,
    val onError: Int,
    val errorContainer: Int,
    val onErrorContainer: Int,
    val onBackground: Int,
    val onSurface: Int,
    val onSurfaceVariant: Int,
    val outline: Int,
    val outlineVariant: Int,
    val dialogContainer: Int = SkinColor.mix(error, surface, 0.08),
    val onDialog: Int = SkinColor.ensureContrast(onSurface, dialogContainer, 7.0),
    val onDialogMuted: Int = SkinColor.ensureContrast(onSurfaceVariant, dialogContainer, 4.5),
    val dialogAction: Int = error,
    val onDialogAction: Int = SkinColor.ensureContrast(SkinColor.contrastText(error), error, 4.5),
    val dialogCancel: Int = SkinColor.mix(onSurface, dialogContainer, 0.10),
    val onDialogCancel: Int = SkinColor.ensureContrast(onSurface, dialogCancel, 7.0),
    val dialogOutline: Int = SkinColor.ensureContrast(
        SkinColor.mix(error, outline, 0.25),
        dialogContainer,
        1.6,
    ),
) {
    companion object {
        /** 从 10 个核心壳面色派生完整壳面令牌（容器、反色、描边与对话框配色）。 */
        fun derive(
            dark: Boolean,
            background: Int,
            surface: Int,
            surfaceVariant: Int,
            primary: Int,
            secondary: Int,
            tertiary: Int,
            error: Int,
            onBackground: Int,
            onSurfaceVariant: Int,
            outline: Int,
        ): ShellTokens {
            val mixRatio = if (dark) 0.24 else 0.14
            val primaryContainer = SkinColor.mix(primary, surface, mixRatio)
            val secondaryContainer = SkinColor.mix(secondary, surface, mixRatio)
            val tertiaryContainer = SkinColor.mix(tertiary, surface, mixRatio)
            val errorContainer = SkinColor.mix(error, surface, mixRatio)
            // 对话框独立成组：容器在壳面上抬一层，危险操作主按钮与取消按钮分别取错误色和中性抬升色。
            val dialogContainer = SkinColor.mix(error, surface, if (dark) 0.10 else 0.04)
            val onDialog = SkinColor.ensureContrast(onBackground, dialogContainer, 7.0)
            val onDialogMuted = SkinColor.ensureContrast(onSurfaceVariant, dialogContainer, 4.5)
            val onDialogAction = SkinColor.ensureContrast(SkinColor.contrastText(error), error, 4.5)
            val dialogCancel = SkinColor.mix(onBackground, dialogContainer, if (dark) 0.14 else 0.08)
            val onDialogCancel = SkinColor.ensureContrast(onBackground, dialogCancel, 7.0)
            val dialogOutline = SkinColor.ensureContrast(
                SkinColor.mix(error, outline, 0.25),
                dialogContainer,
                1.6,
            )
            return ShellTokens(
                background = background,
                surface = surface,
                surfaceVariant = surfaceVariant,
                primary = primary,
                onPrimary = SkinColor.contrastText(primary),
                primaryContainer = primaryContainer,
                onPrimaryContainer = SkinColor.ensureContrast(primary, primaryContainer, 7.0),
                secondary = secondary,
                onSecondary = SkinColor.contrastText(secondary),
                secondaryContainer = secondaryContainer,
                onSecondaryContainer = SkinColor.ensureContrast(secondary, secondaryContainer, 7.0),
                tertiary = tertiary,
                onTertiary = SkinColor.contrastText(tertiary),
                tertiaryContainer = tertiaryContainer,
                onTertiaryContainer = SkinColor.ensureContrast(tertiary, tertiaryContainer, 7.0),
                error = error,
                onError = SkinColor.contrastText(error),
                errorContainer = errorContainer,
                onErrorContainer = SkinColor.ensureContrast(error, errorContainer, 7.0),
                onBackground = onBackground,
                onSurface = onBackground,
                onSurfaceVariant = onSurfaceVariant,
                outline = outline,
                outlineVariant = SkinColor.mix(outline, surface, 0.35),
                dialogContainer = dialogContainer,
                onDialog = onDialog,
                onDialogMuted = onDialogMuted,
                dialogAction = error,
                onDialogAction = onDialogAction,
                dialogCancel = dialogCancel,
                onDialogCancel = onDialogCancel,
                dialogOutline = dialogOutline,
            )
        }
    }
}

/** 壳面透明纹理：内置程序化图案，不依赖图片/存储权限，低透明度叠加在背景上。 */
enum class SkinTexturePattern(val id: String) {
    NONE("none"),
    DOTS("dots"),
    GRID("grid"),
    DIAGONAL("diagonal"),
    PAPER("paper"),
}

data class SkinTextureSpec(
    val pattern: SkinTexturePattern = SkinTexturePattern.NONE,
    val opacity: Float = 0f,
) {
    /** 有效纹理；透明度上限 20%，保证只是氛围叠加，不压过正文对比度。 */
    val active: Boolean
        get() = pattern != SkinTexturePattern.NONE && opacity > 0f

    fun sanitized(): SkinTextureSpec = copy(
        opacity = if (pattern == SkinTexturePattern.NONE) 0f else opacity.coerceIn(0f, MAX_OPACITY),
    )

    companion object {
        const val MAX_OPACITY = 0.20f
        const val DEFAULT_OPACITY = 0.08f
        val None = SkinTextureSpec()

        fun pattern(id: String?): SkinTexturePattern? =
            SkinTexturePattern.values().firstOrNull { it.id == id }
    }
}

/**
 * 终端画布背景图：只作用于终端区域，图片本体保存在 App 私有目录，这里只记文件名。
 * [scrim] 是用终端底色压在图上的遮罩强度，保证文字在照片上也能辨认。
 */
data class TerminalBackgroundSpec(
    val imageName: String? = null,
    val scrim: Float = DEFAULT_SCRIM,
) {
    val hasImage: Boolean
        get() = !imageName.isNullOrBlank()

    fun sanitized(): TerminalBackgroundSpec = copy(
        imageName = imageName?.trim()?.takeIf { it.isNotEmpty() },
        scrim = scrim.coerceIn(0f, MAX_SCRIM),
    )

    companion object {
        const val MAX_SCRIM = 0.90f
        const val DEFAULT_SCRIM = 0.55f
        val None = TerminalBackgroundSpec()
    }
}

/** 终端令牌：画布底色、正文、光标、选区与 16 个 ANSI 色。 */
data class TerminalTokens(
    val background: Int,
    val foreground: Int,
    val cursor: Int,
    val selection: Int,
    val ansi: List<Int>,
    /** true 表示 ANSI 已被用户精细调整；改终端底色时不再自动覆盖。 */
    val ansiManual: Boolean = false,
) {
    fun withReadableAnsi(): TerminalTokens =
        copy(ansi = ansi.map { SkinColor.ensureContrast(it, background, 4.5) })
}

/**
 * 一套完整皮肤。
 *
 * - [builtIn]：内置皮肤不可改名/删除，只能复制后编辑；
 * - [adaptive]：目前只有「跟随系统」使用，深浅切换由 [Skins.effective] 解析；
 * - [sunlight]：标记该对象本身就是高对比阳光变体（内置「日光」或派生结果）；
 * - [texture]：v2 壳面透明纹理（阳光变体自动关闭，保证强光可读）；
 * - [terminalBackground]：终端画布背景图（只作用于终端，阳光变体自动关闭）。
 */
data class AppSkin(
    val id: String,
    val name: String,
    val builtIn: Boolean,
    val dark: Boolean,
    val adaptive: Boolean = false,
    val sunlight: Boolean = false,
    val shell: ShellTokens,
    val terminal: TerminalTokens,
    val texture: SkinTextureSpec = SkinTextureSpec.None,
    val terminalBackground: TerminalBackgroundSpec = TerminalBackgroundSpec.None,
)

enum class ReadabilityLevel { EXCELLENT, GOOD, NEEDS_ADJUST }

data class SkinReadability(
    val bodyOnBackground: Double,
    val bodyOnSurface: Double,
    val secondaryOnSurface: Double,
    val secondaryOnVariant: Double,
    val terminalForeground: Double,
    val ansiMainMin: Double,
    val level: ReadabilityLevel,
) {
    val bodyMin: Double get() = min(bodyOnBackground, bodyOnSurface)
    val secondaryMin: Double get() = min(secondaryOnSurface, secondaryOnVariant)
}

/** WCAG 2.1 相对亮度 / 对比度与颜色调整工具（纯函数，无平台依赖）。 */
object SkinColor {

    fun red(argb: Int): Int = (argb ushr 16) and 0xFF
    fun green(argb: Int): Int = (argb ushr 8) and 0xFF
    fun blue(argb: Int): Int = argb and 0xFF

    fun luminance(argb: Int): Double {
        fun channel(v: Int): Double {
            val s = v / 255.0
            return if (s <= 0.04045) s / 12.92 else ((s + 0.055) / 1.055).pow(2.4)
        }
        return 0.2126 * channel(red(argb)) + 0.7152 * channel(green(argb)) + 0.0722 * channel(blue(argb))
    }

    fun contrast(a: Int, b: Int): Double {
        val la = luminance(a)
        val lb = luminance(b)
        val hi = max(la, lb)
        val lo = min(la, lb)
        return (hi + 0.05) / (lo + 0.05)
    }

    /** 按比例混合两个不透明色：[fractionOfA] 为 0 返回 [b]，为 1 返回 [a]。 */
    fun mix(a: Int, b: Int, fractionOfA: Double): Int {
        val t = fractionOfA.coerceIn(0.0, 1.0)
        fun channel(x: Int, y: Int): Int =
            (x * t + y * (1.0 - t)).roundToInt().coerceIn(0, 255)
        return (0xFF shl 24) or
            (channel(red(a), red(b)) shl 16) or
            (channel(green(a), green(b)) shl 8) or
            channel(blue(a), blue(b))
    }

    /** 在纯黑/纯白中选对比度更高的文字色。 */
    fun contrastText(background: Int): Int =
        if (contrast(OPAQUE_BLACK, background) >= contrast(OPAQUE_WHITE, background)) {
            OPAQUE_BLACK
        } else {
            OPAQUE_WHITE
        }

    /**
     * 把 [foreground] 朝黑或白方向渐变，直到对 [background] 的对比度达到 [minRatio]。
     * 已达标原样返回；极端中灰底上黑/白都达不到时，返回对比度更高的那一端。
     */
    fun ensureContrast(foreground: Int, background: Int, minRatio: Double): Int {
        if (contrast(foreground, background) >= minRatio) return foreground
        val target = contrastText(background)
        if (contrast(target, background) < minRatio) return target
        var low = 0.0
        var high = 1.0
        repeat(24) {
            val mid = (low + high) / 2.0
            val mixed = mix(foreground, target, mid)
            // fraction = 0 是目标黑/白（对比度最高），1 是原前景；找仍达标且最接近原前景的比例。
            if (contrast(mixed, background) >= minRatio) low = mid else high = mid
        }
        return mix(foreground, target, low)
    }

    fun parseHex(input: String): Int? {
        val raw = input.trim().removePrefix("#")
        if (raw.length != 6) return null
        if (raw.any { it !in '0'..'9' && it !in 'a'..'f' && it !in 'A'..'F' }) return null
        val rgb = raw.toIntOrNull(16) ?: return null
        return (0xFF shl 24) or rgb
    }

    fun formatHex(argb: Int): String =
        String.format(Locale.US, "#%06X", argb and 0xFFFFFF)
}

/** 可读性评估与一键修正：目标正文 ≥7:1、次要文字 ≥4.5:1、终端前景 ≥7:1、ANSI 主色 ≥4.5:1。 */
object SkinReadabilityCheck {

    private val MAIN_ANSI_INDICES = intArrayOf(1, 2, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14)

    fun evaluate(skin: AppSkin): SkinReadability {
        val sh = skin.shell
        val tm = skin.terminal
        val bodyBackground = SkinColor.contrast(sh.onBackground, sh.background)
        val bodySurface = SkinColor.contrast(sh.onSurface, sh.surface)
        val secondarySurface = SkinColor.contrast(sh.onSurfaceVariant, sh.surface)
        val secondaryVariant = SkinColor.contrast(sh.onSurfaceVariant, sh.surfaceVariant)
        val terminal = SkinColor.contrast(tm.foreground, tm.background)
        val ansiMain = MAIN_ANSI_INDICES.minOf { idx ->
            SkinColor.contrast(tm.ansi.getOrElse(idx) { tm.foreground }, tm.background)
        }
        val body = min(bodyBackground, bodySurface)
        val secondary = min(secondarySurface, secondaryVariant)
        val level = when {
            body >= 7.0 && secondary >= 4.5 && terminal >= 7.0 && ansiMain >= 4.5 ->
                ReadabilityLevel.EXCELLENT
            body >= 7.0 && secondary >= 4.5 && terminal >= 7.0 ->
                ReadabilityLevel.GOOD
            else -> ReadabilityLevel.NEEDS_ADJUST
        }
        return SkinReadability(
            bodyOnBackground = bodyBackground,
            bodyOnSurface = bodySurface,
            secondaryOnSurface = secondarySurface,
            secondaryOnVariant = secondaryVariant,
            terminalForeground = terminal,
            ansiMainMin = ansiMain,
            level = level,
        )
    }

    /** 一键修正：只动文字/前景/光标/选区与 ANSI，不推翻用户选定的背景与表面色。 */
    fun repair(skin: AppSkin): AppSkin {
        val sh = skin.shell

        val primary = SkinColor.ensureContrast(sh.primary, sh.background, 4.5)
        val tertiary = SkinColor.ensureContrast(sh.tertiary, sh.background, 4.5)
        val error = SkinColor.ensureContrast(sh.error, sh.background, 4.5)
        var secondaryText = SkinColor.ensureContrast(sh.onSurfaceVariant, sh.surface, 4.5)
        if (SkinColor.contrast(secondaryText, sh.surfaceVariant) < 4.5) {
            secondaryText = SkinColor.ensureContrast(secondaryText, sh.surfaceVariant, 4.5)
        }
        if (SkinColor.contrast(secondaryText, sh.surface) < 4.5) {
            secondaryText = SkinColor.ensureContrast(secondaryText, sh.surface, 4.5)
        }
        val repairedShell = sh.copy(
            primary = primary,
            tertiary = tertiary,
            error = error,
            onPrimary = SkinColor.ensureContrast(sh.onPrimary, primary, 4.5),
            onPrimaryContainer = SkinColor.ensureContrast(sh.onPrimaryContainer, sh.primaryContainer, 4.5),
            onSecondary = SkinColor.ensureContrast(sh.onSecondary, sh.secondary, 4.5),
            onSecondaryContainer = SkinColor.ensureContrast(sh.onSecondaryContainer, sh.secondaryContainer, 4.5),
            onTertiary = SkinColor.ensureContrast(sh.onTertiary, tertiary, 4.5),
            onTertiaryContainer = SkinColor.ensureContrast(sh.onTertiaryContainer, sh.tertiaryContainer, 4.5),
            onError = SkinColor.ensureContrast(sh.onError, error, 4.5),
            onErrorContainer = SkinColor.ensureContrast(sh.onErrorContainer, sh.errorContainer, 4.5),
            onBackground = SkinColor.ensureContrast(sh.onBackground, sh.background, 7.0),
            onSurface = SkinColor.ensureContrast(sh.onSurface, sh.surface, 7.0),
            onSurfaceVariant = secondaryText,
            outline = SkinColor.ensureContrast(sh.outline, sh.background, 3.0),
            dialogAction = error,
            onDialog = SkinColor.ensureContrast(sh.onDialog, sh.dialogContainer, 7.0),
            onDialogMuted = SkinColor.ensureContrast(sh.onDialogMuted, sh.dialogContainer, 4.5),
            onDialogAction = SkinColor.ensureContrast(sh.onDialogAction, error, 4.5),
            onDialogCancel = SkinColor.ensureContrast(sh.onDialogCancel, sh.dialogCancel, 7.0),
            dialogOutline = SkinColor.ensureContrast(sh.dialogOutline, sh.dialogContainer, 1.6),
        )

        val tm = skin.terminal
        val foreground = SkinColor.ensureContrast(tm.foreground, tm.background, 7.0)
        val cursor = SkinColor.ensureContrast(tm.cursor, tm.background, 4.5)
        var selection = tm.selection
        if (selection == 0 ||
            SkinColor.contrast(selection, tm.background) < 1.5 ||
            SkinColor.contrast(foreground, selection) < 4.5
        ) {
            selection = SkinColor.mix(foreground, tm.background, 0.18)
        }
        val ansi = tm.ansi.map { SkinColor.ensureContrast(it, tm.background, 4.5) }
        return skin.copy(
            shell = repairedShell,
            terminal = tm.copy(
                foreground = foreground,
                cursor = cursor,
                selection = selection,
                ansi = ansi,
            ),
        )
    }
}

/** 阳光变体与皮肤选择解析。 */
object SkinMath {

    /**
     * 阳光模式：浅底近黑字，正文/终端对比度 ≥12:1 的量级；强制关闭透明纹理，
     * 加强光标与选区，保留原皮肤的主色倾向（压暗到对白底 ≥7:1 后作为强调色）。
     */
    fun sunlight(base: AppSkin): AppSkin {
        val primary = SkinColor.ensureContrast(base.shell.primary, OPAQUE_WHITE, 7.0)
        val secondary = SkinColor.ensureContrast(base.shell.secondary, OPAQUE_WHITE, 7.0)
        val tertiary = SkinColor.ensureContrast(base.shell.tertiary, OPAQUE_WHITE, 7.0)
        val error = SkinColor.ensureContrast(base.shell.error, OPAQUE_WHITE, 7.0)
        val shell = ShellTokens.derive(
            dark = false,
            background = OPAQUE_WHITE,
            surface = OPAQUE_WHITE,
            surfaceVariant = 0xFFF0F3F7.toInt(),
            primary = primary,
            secondary = secondary,
            tertiary = tertiary,
            error = error,
            onBackground = 0xFF0A0A0A.toInt(),
            onSurfaceVariant = 0xFF2F3742.toInt(),
            outline = 0xFF4A5563.toInt(),
        )
        val ansi = base.terminal.ansi.map { SkinColor.ensureContrast(it, OPAQUE_WHITE, 4.5) }
        val terminal = TerminalTokens(
            background = OPAQUE_WHITE,
            foreground = 0xFF0A0A0A.toInt(),
            cursor = OPAQUE_BLACK,
            selection = 0xFFA8C7FA.toInt(),
            ansi = ansi,
        )
        return base.copy(
            dark = false,
            sunlight = true,
            shell = shell,
            terminal = terminal,
            texture = SkinTextureSpec.None,
            terminalBackground = TerminalBackgroundSpec.None,
        )
    }
}