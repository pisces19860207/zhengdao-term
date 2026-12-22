// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

import com.example.zhengdao.zd.terminal.TerminalColorScheme

/**
 * 内置皮肤与旧 id 兼容。
 *
 * 经典 #F8FAFC 与跟随系统暗色 #1C1B18 的口径保持不变；另加一套「日光」高对比皮肤。
 * 「苹果」取 Safari/macOS 浅色壳（#F5F5F7 / #FFFFFF / #1D1D1F / #0071E3）配 macOS Terminal
 * 黑底与 Apple HIG 深色系 ANSI 色；蓝/紫适当提亮以满足黑底 4.5:1 可读性门槛。
 * 「跟随系统」浅色壳为白底、终端画布固定纯黑（白字），并紧随系统深浅切换；该预设只读。
 * 琥珀 / 复古绿 / 跟随系统浅色沿用原 xterm 16 色，只是显式写进皮肤模型，便于统一预览与编辑。
 */
object Skins {

    const val ID_CLASSIC = "classic"
    const val ID_AMBER = "amber"
    const val ID_GREEN = "green"
    const val ID_DAYLIGHT = "daylight"
    const val ID_APPLE = "apple"
    const val ID_SYSTEM = "system"

    private val xterm16: List<Int> = TerminalColorScheme.factoryAnsi16().toList()
    private val classic16: List<Int> = CLASSIC_ANSI.toList()
    private val mocha16: List<Int> = CATPPUCCIN_MOCHA_ANSI.toList()

    /** Apple HIG 深色系 ANSI：保留苹果色相，蓝/紫/青提亮以保证黑底 4.5:1 可读性。 */
    private val apple16: List<Int> = listOf(
        0xFF3A3A3C.toInt(), //  0 black           · systemGray4 dark
        0xFFFF453A.toInt(), //  1 red             · systemRed dark
        0xFF30D158.toInt(), //  2 green           · systemGreen dark
        0xFFFFD60A.toInt(), //  3 yellow          · systemYellow dark
        0xFF4DA3FF.toInt(), //  4 blue            · 提亮 systemBlue
        0xFFDA8FFF.toInt(), //  5 magenta         · 提亮 systemPurple
        0xFF63D2DF.toInt(), //  6 cyan            · 提亮 systemTeal
        0xFFE5E5EA.toInt(), //  7 white           · systemGray6 dark
        0xFF8E8E93.toInt(), //  8 bright black    · systemGray
        0xFFFF6961.toInt(), //  9 bright red      · 提亮 systemRed
        0xFF4CD964.toInt(), // 10 bright green    · 提亮 systemGreen
        0xFFFFE620.toInt(), // 11 bright yellow   · 提亮 systemYellow
        0xFF70B7FF.toInt(), // 12 bright blue     · 提亮 systemBlue
        0xFFE5A3FF.toInt(), // 13 bright magenta  · 提亮 systemPurple
        0xFF8BE0EA.toInt(), // 14 bright cyan     · 提亮 systemTeal
        0xFFFFFFFF.toInt(), // 15 bright white    · pure white
    )

    private val classicShell = ShellTokens(
        background = 0xFFF8FAFC.toInt(),
        surface = 0xFFFFFFFF.toInt(),
        surfaceVariant = 0xFFEDF2F7.toInt(),
        primary = 0xFF2F6BDE.toInt(),
        onPrimary = 0xFFFFFFFF.toInt(),
        primaryContainer = 0xFFDCE8FF.toInt(),
        onPrimaryContainer = 0xFF17325E.toInt(),
        secondary = 0xFF5B6B80.toInt(),
        onSecondary = 0xFFFFFFFF.toInt(),
        secondaryContainer = 0xFFE7EDF5.toInt(),
        onSecondaryContainer = 0xFF243142.toInt(),
        tertiary = 0xFF0F766E.toInt(),
        onTertiary = 0xFFFFFFFF.toInt(),
        tertiaryContainer = 0xFFD5F5F0.toInt(),
        onTertiaryContainer = 0xFF0B3B36.toInt(),
        error = 0xFFDC2626.toInt(),
        onError = 0xFFFFFFFF.toInt(),
        errorContainer = 0xFFFDE7E7.toInt(),
        onErrorContainer = 0xFF7F1D1D.toInt(),
        onBackground = 0xFF172033.toInt(),
        onSurface = 0xFF172033.toInt(),
        onSurfaceVariant = 0xFF5B6B80.toInt(),
        outline = 0xFF94A3B8.toInt(),
        outlineVariant = 0xFFDCE4EE.toInt(),
    )

    private val amberShell = ShellTokens(
        background = 0xFF14100A.toInt(),
        surface = 0xFF1D170E.toInt(),
        surfaceVariant = 0xFF2B2317.toInt(),
        primary = 0xFFFFC24B.toInt(),
        onPrimary = 0xFF1A1206.toInt(),
        primaryContainer = 0xFF3D2C11.toInt(),
        onPrimaryContainer = 0xFFFFE2AD.toInt(),
        secondary = 0xFFD0AE70.toInt(),
        onSecondary = 0xFF1A1206.toInt(),
        secondaryContainer = 0xFF2C2317.toInt(),
        onSecondaryContainer = 0xFFFFE9C4.toInt(),
        tertiary = 0xFFFFD48A.toInt(),
        onTertiary = 0xFF1A1206.toInt(),
        tertiaryContainer = 0xFF3A2A10.toInt(),
        onTertiaryContainer = 0xFFFFE6B8.toInt(),
        error = 0xFFFF7B72.toInt(),
        onError = 0xFF2A0B08.toInt(),
        errorContainer = 0xFF4A1F1A.toInt(),
        onErrorContainer = 0xFFFFC7C2.toInt(),
        onBackground = 0xFFFFE9C8.toInt(),
        onSurface = 0xFFFFE9C8.toInt(),
        onSurfaceVariant = 0xFFD0AE70.toInt(),
        outline = 0xFF80652E.toInt(),
        outlineVariant = 0xFF3A2C17.toInt(),
    )

    private val greenShell = ShellTokens(
        background = 0xFF001208.toInt(),
        surface = 0xFF051D10.toInt(),
        surfaceVariant = 0xFF0E2C19.toInt(),
        primary = 0xFF45F06A.toInt(),
        onPrimary = 0xFF001A0A.toInt(),
        primaryContainer = 0xFF0E3A1E.toInt(),
        onPrimaryContainer = 0xFF9CFFA6.toInt(),
        secondary = 0xFF7DCB84.toInt(),
        onSecondary = 0xFF001A0A.toInt(),
        secondaryContainer = 0xFF0E2C19.toInt(),
        onSecondaryContainer = 0xFFC2FFC6.toInt(),
        tertiary = 0xFF8CFF8C.toInt(),
        onTertiary = 0xFF001208.toInt(),
        tertiaryContainer = 0xFF0E3A1E.toInt(),
        onTertiaryContainer = 0xFFB8FFB8.toInt(),
        error = 0xFFFF7B72.toInt(),
        onError = 0xFF2A0B08.toInt(),
        errorContainer = 0xFF3E1B18.toInt(),
        onErrorContainer = 0xFFFFC7C2.toInt(),
        onBackground = 0xFFC2FFC6.toInt(),
        onSurface = 0xFFC2FFC6.toInt(),
        onSurfaceVariant = 0xFF7DCB84.toInt(),
        outline = 0xFF3A7B48.toInt(),
        outlineVariant = 0xFF143C20.toInt(),
    )

    private val appleShell = ShellTokens(
        background = 0xFFF5F5F7.toInt(),
        surface = 0xFFFFFFFF.toInt(),
        surfaceVariant = 0xFFE8E8ED.toInt(),
        primary = 0xFF0071E3.toInt(),
        onPrimary = 0xFFFFFFFF.toInt(),
        primaryContainer = 0xFFE1F0FF.toInt(),
        onPrimaryContainer = 0xFF00427A.toInt(),
        secondary = 0xFF6E6E73.toInt(),
        onSecondary = 0xFFFFFFFF.toInt(),
        secondaryContainer = 0xFFE8E8ED.toInt(),
        onSecondaryContainer = 0xFF1D1D1F.toInt(),
        tertiary = 0xFF5856D6.toInt(),
        onTertiary = 0xFFFFFFFF.toInt(),
        tertiaryContainer = 0xFFE5E4FC.toInt(),
        onTertiaryContainer = 0xFF26247A.toInt(),
        error = 0xFFD70015.toInt(),
        onError = 0xFFFFFFFF.toInt(),
        errorContainer = 0xFFFFE5E5.toInt(),
        onErrorContainer = 0xFF8B0000.toInt(),
        onBackground = 0xFF1D1D1F.toInt(),
        onSurface = 0xFF1D1D1F.toInt(),
        onSurfaceVariant = 0xFF5F5F63.toInt(),
        outline = 0xFFC7C7CC.toInt(),
        outlineVariant = 0xFFDCDCE0.toInt(),
    )

    private val systemLightShell = ShellTokens(
        background = 0xFFF6F6F6.toInt(),
        surface = 0xFFFFFFFF.toInt(),
        surfaceVariant = 0xFFECEDEE.toInt(),
        primary = 0xFF262626.toInt(),
        onPrimary = 0xFFFFFFFF.toInt(),
        primaryContainer = 0xFFE6E6E6.toInt(),
        onPrimaryContainer = 0xFF1A1A1A.toInt(),
        secondary = 0xFF5F6368.toInt(),
        onSecondary = 0xFFFFFFFF.toInt(),
        secondaryContainer = 0xFFECECEC.toInt(),
        onSecondaryContainer = 0xFF1A1A1A.toInt(),
        tertiary = 0xFF2C5F54.toInt(),
        onTertiary = 0xFFFFFFFF.toInt(),
        tertiaryContainer = 0xFFD9EFE9.toInt(),
        onTertiaryContainer = 0xFF12352E.toInt(),
        error = 0xFFB4432F.toInt(),
        onError = 0xFFFFFFFF.toInt(),
        errorContainer = 0xFFF7E5E0.toInt(),
        onErrorContainer = 0xFFB4432F.toInt(),
        onBackground = 0xFF1F1F1F.toInt(),
        onSurface = 0xFF1F1F1F.toInt(),
        onSurfaceVariant = 0xFF5F6368.toInt(),
        outline = 0xFF9A9FA4.toInt(),
        outlineVariant = 0xFFD8DADF.toInt(),
    )

    private val systemDarkShell = ShellTokens(
        background = 0xFF1C1B18.toInt(),
        surface = 0xFF24221E.toInt(),
        surfaceVariant = 0xFF302D27.toInt(),
        primary = 0xFF89B4FA.toInt(),
        onPrimary = 0xFF11111B.toInt(),
        primaryContainer = 0xFF313244.toInt(),
        onPrimaryContainer = 0xFFCDD6F4.toInt(),
        secondary = 0xFFA6ADC8.toInt(),
        onSecondary = 0xFF11111B.toInt(),
        secondaryContainer = 0xFF45475A.toInt(),
        onSecondaryContainer = 0xFFCDD6F4.toInt(),
        tertiary = 0xFFF9E2AF.toInt(),
        onTertiary = 0xFF11111B.toInt(),
        tertiaryContainer = 0xFF45475A.toInt(),
        onTertiaryContainer = 0xFFF9E2AF.toInt(),
        error = 0xFFF38BA8.toInt(),
        onError = 0xFF11111B.toInt(),
        errorContainer = 0xFF4A2633.toInt(),
        onErrorContainer = 0xFFF5C2E7.toInt(),
        onBackground = 0xFFEDE9DF.toInt(),
        onSurface = 0xFFEDE9DF.toInt(),
        onSurfaceVariant = 0xFFB8B2A5.toInt(),
        outline = 0xFF767063.toInt(),
        outlineVariant = 0xFF45423A.toInt(),
    )

    val classic: AppSkin = AppSkin(
        id = ID_CLASSIC,
        name = "经典",
        builtIn = true,
        dark = false,
        shell = classicShell,
        terminal = TerminalTokens(
            background = 0xFFF8FAFC.toInt(),
            foreground = 0xFF1F2937.toInt(),
            cursor = 0xFF4F8CFF.toInt(),
            selection = 0xFFDBEAFE.toInt(),
            ansi = classic16,
        ),
    )

    val amber: AppSkin = AppSkin(
        id = ID_AMBER,
        name = "琥珀",
        builtIn = true,
        dark = true,
        shell = amberShell,
        terminal = TerminalTokens(
            background = 0xFF14100A.toInt(),
            foreground = 0xFFFFB000.toInt(),
            cursor = 0xFFFFD48A.toInt(),
            selection = 0xFF4A3516.toInt(),
            ansi = xterm16,
        ),
    )

    val green: AppSkin = AppSkin(
        id = ID_GREEN,
        name = "复古绿",
        builtIn = true,
        dark = true,
        shell = greenShell,
        terminal = TerminalTokens(
            background = 0xFF001208.toInt(),
            foreground = 0xFF3DF53D.toInt(),
            cursor = 0xFF8CFF8C.toInt(),
            selection = 0xFF144A24.toInt(),
            ansi = xterm16,
        ),
    )

    // 「跟随系统」是锁定预设：不能改名/删除/覆盖；浅色壳配纯黑终端，暗色由 systemDark 接管。
    val systemLight: AppSkin = AppSkin(
        id = ID_SYSTEM,
        name = "跟随系统",
        builtIn = true,
        dark = false,
        adaptive = true,
        shell = systemLightShell,
        terminal = TerminalTokens(
            background = 0xFF000000.toInt(),
            foreground = 0xFFF5F5F5.toInt(),
            cursor = 0xFFFFFFFF.toInt(),
            selection = 0xFF334155.toInt(),
            ansi = xterm16,
        ),
    )

    val systemDark: AppSkin = AppSkin(
        id = ID_SYSTEM,
        name = "跟随系统",
        builtIn = true,
        dark = true,
        adaptive = false,
        shell = systemDarkShell,
        terminal = TerminalTokens(
            background = 0xFF1C1B18.toInt(),
            foreground = 0xFFEDE9DF.toInt(),
            cursor = 0xFFF5E0DC.toInt(),
            selection = 0xFF585B70.toInt(),
            ansi = mocha16,
        ),
    )

    val daylight: AppSkin = SkinMath.sunlight(classic).copy(
        id = ID_DAYLIGHT,
        name = "日光",
        builtIn = true,
        adaptive = false,
    )

    /** 苹果风预设：Safari/macOS 浅色壳 + macOS Terminal 黑底与 Apple HIG ANSI 色。 */
    val apple: AppSkin = AppSkin(
        id = ID_APPLE,
        name = "苹果",
        builtIn = true,
        dark = false,
        shell = appleShell,
        terminal = TerminalTokens(
            background = 0xFF000000.toInt(),
            foreground = 0xFFF5F5F7.toInt(),
            cursor = 0xFFFFFFFF.toInt(),
            selection = 0xFF3A3A3C.toInt(),
            ansi = apple16,
        ),
    )

    /**
     * 设置页展示的内置皮肤（跟随系统的暗色变体不单列卡片）。
     * 顺序固定：经典 / 琥珀 / 复古绿 / 日光 / 苹果 / 跟随系统（第六位）。
     */
    val builtIns: List<AppSkin> = listOf(classic, amber, green, daylight, apple, systemLight)

    /** 供测试/兼容旧 id：paper 与 catppuccin_mocha 归并到跟随系统。 */
    fun builtIn(id: String?): AppSkin? = when (id) {
        ID_CLASSIC -> classic
        ID_AMBER -> amber
        ID_GREEN -> green
        ID_SYSTEM, "paper", "catppuccin_mocha" -> systemLight
        ID_DAYLIGHT -> daylight
        ID_APPLE -> apple
        else -> null
    }

    fun isBuiltInId(id: String?): Boolean = builtIn(id) != null

    /**
     * 把保存的皮肤解析成最终生效形态：
     * 1. 「跟随系统」按 systemDark 取浅/深变体；
     * 2. 阳光模式开启时套用高对比阳光变体（本就是「日光」则保持原样）。
     */
    fun effective(skin: AppSkin, systemDark: Boolean, sunlight: Boolean): AppSkin {
        val resolved = when {
            skin.adaptive && systemDark -> Skins.systemDark
            skin.id == ID_SYSTEM && systemDark -> Skins.systemDark
            else -> skin
        }
        if (!sunlight) return resolved
        return if (resolved.id == ID_DAYLIGHT || resolved.sunlight) resolved else SkinMath.sunlight(resolved)
    }
}