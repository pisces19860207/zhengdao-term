// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.terminal

/**
 * 内置皮肤与旧 id 兼容。
 *
 * 经典 #F8FAFC 与跟随系统暗色 #1C1B18 的口径保持不变；另加一套「日光」高对比皮肤。
 * 「苹果」取 Safari/macOS 浅色壳（#F5F5F7 / #FFFFFF / #1D1D1F / #0071E3）配 macOS Terminal
 * Pro 黑底与 Terminal.app 原版 16 色 ANSI 色板（默认蓝/红在黑底上偏暗，可读性评级为「良」）。
 * 其余五个内置预设（经典 / 琥珀 / 复古绿 / 日光 / 跟随系统）各配一套偏暖的多彩 ANSI 调色板，
 * 取向参考 Claude Code 的暖橙主色与多色强调，但色值按各自底色独立校对对比度；苹果保持原版不改。
 * 「跟随系统」浅色壳为白底、终端画布固定纯黑（白字），并紧随系统深浅切换；该预设只读。
 */
object Skins {

    const val ID_CLASSIC = "classic"
    const val ID_AMBER = "amber"
    const val ID_GREEN = "green"
    const val ID_DAYLIGHT = "daylight"
    const val ID_APPLE = "apple"
    const val ID_SYSTEM = "system"

    /** 经典：浅底纸墨上的暖彩，红/橙/绿/蓝/紫/青都压暗到对 #F8FAFC >= 4.5:1。 */
    private val warmClassic16: List<Int> = listOf(
        0xFF3A2E2A.toInt(), //  0 black           · 暖墨
        0xFFC0392B.toInt(), //  1 red
        0xFF247A4E.toInt(), //  2 green
        0xFFB45309.toInt(), //  3 yellow          · 暖琥珀
        0xFF2F6BDE.toInt(), //  4 blue
        0xFFB83280.toInt(), //  5 magenta
        0xFF0F7C8C.toInt(), //  6 cyan
        0xFF6B5B55.toInt(), //  7 white           · 暖灰
        0xFF8A7A73.toInt(), //  8 bright black
        0xFFC23A32.toInt(), //  9 bright red
        0xFF267847.toInt(), // 10 bright green
        0xFF9A4A08.toInt(), // 11 bright yellow   · 焦糖橙
        0xFF245FCB.toInt(), // 12 bright blue
        0xFF9B2F78.toInt(), // 13 bright magenta
        0xFF0B6E7F.toInt(), // 14 bright cyan
        0xFF4A3B35.toInt(), // 15 bright white    · 深暖墨（浅底可读）
    )

    /** 琥珀：黑棕底上的暖彩，橙黄为骨架，辅以珊瑚红、暖绿、天空蓝与玫瑰粉。 */
    private val warmAmber16: List<Int> = listOf(
        0xFF3B2E1F.toInt(), //  0 black
        0xFFFF7A6B.toInt(), //  1 red             · 珊瑚红
        0xFFA8D86E.toInt(), //  2 green           · 暖青柠
        0xFFFFD166.toInt(), //  3 yellow          · 琥珀黄
        0xFF7FB8FF.toInt(), //  4 blue            · 天空蓝
        0xFFFF9EB8.toInt(), //  5 magenta         · 玫瑰粉
        0xFF6FE3D2.toInt(), //  6 cyan            · 浅青
        0xFFFFE9C8.toInt(), //  7 white
        0xFF9A876A.toInt(), //  8 bright black
        0xFFFF9587.toInt(), //  9 bright red
        0xFFC7E882.toInt(), // 10 bright green
        0xFFFFE08A.toInt(), // 11 bright yellow
        0xFF9CCBFF.toInt(), // 12 bright blue
        0xFFFFB3CC.toInt(), // 13 bright magenta
        0xFF8AF0E2.toInt(), // 14 bright cyan
        0xFFFFF5E0.toInt(), // 15 bright white
    )

    /** 复古绿：深绿底上的暖彩，保留绿色通道的同时加入暖橙、金黄、珊瑚与粉紫。 */
    private val warmGreen16: List<Int> = listOf(
        0xFF12301E.toInt(), //  0 black
        0xFFFF7468.toInt(), //  1 red             · 珊瑚红
        0xFF6EE07A.toInt(), //  2 green           · 暖绿
        0xFFFFD166.toInt(), //  3 yellow          · 金黄
        0xFF7FB8FF.toInt(), //  4 blue            · 天空蓝
        0xFFFF93B8.toInt(), //  5 magenta         · 桃粉
        0xFF6FE3D0.toInt(), //  6 cyan            · 薄荷青
        0xFFC2FFC6.toInt(), //  7 white
        0xFF4A8F62.toInt(), //  8 bright black
        0xFFFF9A8E.toInt(), //  9 bright red
        0xFF8FF09A.toInt(), // 10 bright green
        0xFFFFE08A.toInt(), // 11 bright yellow
        0xFF9CCBFF.toInt(), // 12 bright blue
        0xFFFFB0CC.toInt(), // 13 bright magenta
        0xFF8AF0E2.toInt(), // 14 bright cyan
        0xFFE8FFE8.toInt(), // 15 bright white
    )

    /** 日光：纯白底上的高对比暖彩，全部主色对白底 >= 4.5:1。 */
    private val warmDaylight16: List<Int> = listOf(
        0xFF2B211B.toInt(), //  0 black
        0xFFB42318.toInt(), //  1 red
        0xFF1E7E3B.toInt(), //  2 green
        0xFF8A5A00.toInt(), //  3 yellow          · 暖赭黄
        0xFF1D5FD0.toInt(), //  4 blue
        0xFF9B2C7A.toInt(), //  5 magenta
        0xFF0B6E7F.toInt(), //  6 cyan
        0xFF4B5563.toInt(), //  7 white
        0xFF6B7280.toInt(), //  8 bright black
        0xFFD92D20.toInt(), //  9 bright red
        0xFF22863A.toInt(), // 10 bright green
        0xFFA15C00.toInt(), // 11 bright yellow   · 焦糖橙
        0xFF2563EB.toInt(), // 12 bright blue
        0xFFB23A8F.toInt(), // 13 bright magenta
        0xFF0E7C8F.toInt(), // 14 bright cyan
        0xFF111827.toInt(), // 15 bright white
    )

    /** 跟随系统：同一套暖彩用于浅色纯黑终端与暗色 #1C1B18 终端，两边主色均 >= 4.5:1。 */
    private val warmSystem16: List<Int> = listOf(
        0xFF3A3630.toInt(), //  0 black
        0xFFFF6F61.toInt(), //  1 red             · 珊瑚红
        0xFF9AD870.toInt(), //  2 green           · 暖青柠
        0xFFFFD166.toInt(), //  3 yellow          · 琥珀黄
        0xFF82B8FF.toInt(), //  4 blue            · 天空蓝
        0xFFFF9FC0.toInt(), //  5 magenta         · 玫瑰粉
        0xFF72E3D2.toInt(), //  6 cyan            · 浅青
        0xFFF0EDE6.toInt(), //  7 white
        0xFF8A857C.toInt(), //  8 bright black
        0xFFFF8A7E.toInt(), //  9 bright red
        0xFFB4E888.toInt(), // 10 bright green
        0xFFFFE08A.toInt(), // 11 bright yellow
        0xFFA3CCFF.toInt(), // 12 bright blue
        0xFFFFB6D0.toInt(), // 13 bright magenta
        0xFF95F0E3.toInt(), // 14 bright cyan
        0xFFFFFFFF.toInt(), // 15 bright white
    )

    /**
     * macOS Terminal.app 原版 16 色 ANSI 色板（背景 #000000、前景 #FFFFFF）。
     * 色值与 Wikipedia ANSI escape code 的 Terminal.app 列一致，不做提亮/改写。
     */
    private val apple16: List<Int> = listOf(
        0xFF0C0C0C.toInt(), //  0 black           · (12, 12, 12)
        0xFFC23621.toInt(), //  1 red             · (194, 54, 33)
        0xFF25BC24.toInt(), //  2 green           · (37, 188, 36)
        0xFFADAD27.toInt(), //  3 yellow          · (173, 173, 39)
        0xFF492EE1.toInt(), //  4 blue            · (73, 46, 225)
        0xFFD338D3.toInt(), //  5 magenta         · (211, 56, 211)
        0xFF33BBC8.toInt(), //  6 cyan            · (51, 187, 200)
        0xFFCBCCCD.toInt(), //  7 white           · (203, 204, 205)
        0xFF818383.toInt(), //  8 bright black    · (129, 131, 131)
        0xFFFC391F.toInt(), //  9 bright red      · (252, 57, 31)
        0xFF31E722.toInt(), // 10 bright green    · (49, 231, 34)
        0xFFEAEC23.toInt(), // 11 bright yellow   · (234, 236, 35)
        0xFF5833FF.toInt(), // 12 bright blue     · (88, 51, 255)
        0xFFF935F8.toInt(), // 13 bright magenta  · (249, 53, 248)
        0xFF14F0F0.toInt(), // 14 bright cyan     · (20, 240, 240)
        0xFFE9EBEB.toInt(), // 15 bright white    · (233, 235, 235)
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
        dialogContainer = 0xFFF1F5FB.toInt(),
        onDialog = 0xFF172033.toInt(),
        onDialogMuted = 0xFF4F6078.toInt(),
        dialogAction = 0xFFDC2626.toInt(),
        onDialogAction = 0xFFFFFFFF.toInt(),
        dialogCancel = 0xFFE2EAF4.toInt(),
        onDialogCancel = 0xFF172033.toInt(),
        dialogOutline = 0xFFB9C8DC.toInt(),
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
        dialogContainer = 0xFF2A2115.toInt(),
        onDialog = 0xFFFFE9C8.toInt(),
        onDialogMuted = 0xFFCDAF7A.toInt(),
        dialogAction = 0xFFFF7B72.toInt(),
        onDialogAction = 0xFF2A0B08.toInt(),
        dialogCancel = 0xFF3B2E1C.toInt(),
        onDialogCancel = 0xFFFFE9C8.toInt(),
        dialogOutline = 0xFF6B5330.toInt(),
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
        dialogContainer = 0xFF0B2416.toInt(),
        onDialog = 0xFFC2FFC6.toInt(),
        onDialogMuted = 0xFF8AD494.toInt(),
        dialogAction = 0xFFFF7B72.toInt(),
        onDialogAction = 0xFF2A0B08.toInt(),
        dialogCancel = 0xFF173B25.toInt(),
        onDialogCancel = 0xFFC2FFC6.toInt(),
        dialogOutline = 0xFF2E6B45.toInt(),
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
        dialogContainer = 0xFFFFFFFF.toInt(),
        onDialog = 0xFF1D1D1F.toInt(),
        onDialogMuted = 0xFF5F5F63.toInt(),
        dialogAction = 0xFFD70015.toInt(),
        onDialogAction = 0xFFFFFFFF.toInt(),
        dialogCancel = 0xFFF0F0F5.toInt(),
        onDialogCancel = 0xFF1D1D1F.toInt(),
        dialogOutline = 0xFFC7C7CC.toInt(),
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
        dialogContainer = 0xFFFFFFFF.toInt(),
        onDialog = 0xFF1F1F1F.toInt(),
        onDialogMuted = 0xFF5F6368.toInt(),
        dialogAction = 0xFFB4432F.toInt(),
        onDialogAction = 0xFFFFFFFF.toInt(),
        dialogCancel = 0xFFECECEC.toInt(),
        onDialogCancel = 0xFF1F1F1F.toInt(),
        dialogOutline = 0xFFB8BCC2.toInt(),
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
        dialogContainer = 0xFF2B2823.toInt(),
        onDialog = 0xFFEDE9DF.toInt(),
        onDialogMuted = 0xFFBDB6A8.toInt(),
        dialogAction = 0xFFF38BA8.toInt(),
        onDialogAction = 0xFF11111B.toInt(),
        dialogCancel = 0xFF3B3730.toInt(),
        onDialogCancel = 0xFFEDE9DF.toInt(),
        dialogOutline = 0xFF5A5449.toInt(),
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
            ansi = warmClassic16,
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
            ansi = warmAmber16,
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
            ansi = warmGreen16,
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
            ansi = warmSystem16,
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
            ansi = warmSystem16,
        ),
    )

    val daylight: AppSkin = run {
        val base = SkinMath.sunlight(classic)
        base.copy(
            id = ID_DAYLIGHT,
            name = "日光",
            builtIn = true,
            adaptive = false,
            shell = base.shell.copy(
                dialogContainer = 0xFFFFFFFF.toInt(),
                onDialog = 0xFF0A0A0A.toInt(),
                onDialogMuted = 0xFF2F3742.toInt(),
                dialogAction = 0xFFAD1E1E.toInt(),
                onDialogAction = 0xFFFFFFFF.toInt(),
                dialogCancel = 0xFFEEF2F6.toInt(),
                onDialogCancel = 0xFF0A0A0A.toInt(),
                dialogOutline = 0xFF8B98A8.toInt(),
            ),
            terminal = base.terminal.copy(ansi = warmDaylight16),
        )
    }

    /** 苹果风预设：Safari/macOS 浅色壳 + macOS Terminal 黑底与 Terminal.app 原版 ANSI 色。 */
    val apple: AppSkin = AppSkin(
        id = ID_APPLE,
        name = "苹果",
        builtIn = true,
        dark = false,
        shell = appleShell,
        terminal = TerminalTokens(
            background = 0xFF000000.toInt(),
            foreground = 0xFFFFFFFF.toInt(),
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