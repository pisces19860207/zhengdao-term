// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 可参考的官方资料清单见仓库根目录 PROVENANCE.md。
package com.example.zhengdao.terminal

import android.content.Context
import android.graphics.Typeface
import android.util.Log
import android.view.View
import androidx.core.content.edit
import com.example.zhengdao.zd.terminal.TextStyle
import com.example.zhengdao.zd.terminal.TerminalColors

/**
 * 经典主题的 16 个 ANSI 色：取自证道主仓 UI 设计源图（蓝白山水 / 纸墨浅色）的设计令牌，
 * 背景 #F8FAFC、正文 #1F2937、主色 #4F8CFF，成功 #22C55E / 警告 #F59E0B / 危险 #EF4444 / 信息 #3B82F6。
 * 序号 7/15（white / bright white）在浅底上改用次墨灰与深墨，保证浅色背景下的可读性。
 */
private val CLASSIC_ANSI = intArrayOf(
    0xFF1F2937.toInt(), //  0 black           · 文本主
    0xFFEF4444.toInt(), //  1 red             · 危险
    0xFF22C55E.toInt(), //  2 green           · 成功
    0xFFF59E0B.toInt(), //  3 yellow          · 警告
    0xFF4F8CFF.toInt(), //  4 blue            · 主品牌
    0xFF8B5CF6.toInt(), //  5 magenta         · 紫
    0xFF0EA5E9.toInt(), //  6 cyan            · 清青
    0xFF6B7280.toInt(), //  7 white           · 文本次
    0xFF9CA3AF.toInt(), //  8 bright black    · 文本弱
    0xFFDC2626.toInt(), //  9 bright red      · 深红
    0xFF16A34A.toInt(), // 10 bright green    · 深绿
    0xFFD97706.toInt(), // 11 bright yellow   · 深琥珀
    0xFF3B82F6.toInt(), // 12 bright blue     · 信息
    0xFF7C3AED.toInt(), // 13 bright magenta  · 深紫
    0xFF38BDF8.toInt(), // 14 bright cyan     · 亮青
    0xFF374151.toInt(), // 15 bright white    · 深墨（浅底可读）
)

/**
 * Catppuccin Mocha 的 16 个 ANSI 色（0–7 normal，8–15 bright），ARGB。
 *
 * ⚠️ 看着像「复制粘贴错了」的地方**不是错**：Bright 的 red/green/yellow/blue/magenta/cyan
 * 与 Normal **完全同色**，只有 black / white 两档分深浅。Catppuccin 不用「亮一档」区分明暗，
 * 这是它的设计特点（上游调色板即如此）。
 *
 * 色值：Catppuccin 官方 Mocha 调色板，2026-10-10 由用户指定（见
 * `docs/acceptance/terminal-color-2026-10-10.md`）。
 */
private val CATPPUCCIN_MOCHA_ANSI = intArrayOf(
    0xFF45475A.toInt(), //  0 black           · surface1
    0xFFF38BA8.toInt(), //  1 red             · red
    0xFFA6E3A1.toInt(), //  2 green           · green
    0xFFF9E2AF.toInt(), //  3 yellow          · yellow
    0xFF89B4FA.toInt(), //  4 blue            · blue
    0xFFF5C2E7.toInt(), //  5 magenta         · pink
    0xFF94E2D5.toInt(), //  6 cyan            · teal
    0xFFBAC2DE.toInt(), //  7 white           · subtext1
    0xFF585B70.toInt(), //  8 bright black    · surface2
    0xFFF38BA8.toInt(), //  9 bright red      · 同 normal red
    0xFFA6E3A1.toInt(), // 10 bright green    · 同 normal green
    0xFFF9E2AF.toInt(), // 11 bright yellow   · 同 normal yellow
    0xFF89B4FA.toInt(), // 12 bright blue     · 同 normal blue
    0xFFF5C2E7.toInt(), // 13 bright magenta  · 同 normal magenta
    0xFF94E2D5.toInt(), // 14 bright cyan     · 同 normal cyan
    0xFFA6ADC8.toInt(), // 15 bright white    · subtext0
)

/**
 * Catppuccin Latte（浅色）16 色，供「Catppuccin 跟随系统」在系统浅色时使用。
 * 与 Mocha 同构：Normal/Bright 的 red/green/yellow/blue/magenta/cyan 同色，
 * 只有 black / white 分两档。
 */
private val CATPPUCCIN_LATTE_ANSI = intArrayOf(
    0xFF5C5F77.toInt(), //  0 black           · subtext1
    0xFFD20F39.toInt(), //  1 red             · red
    0xFF40A02B.toInt(), //  2 green           · green
    0xFFDF8E1D.toInt(), //  3 yellow          · yellow
    0xFF1E66F5.toInt(), //  4 blue            · blue
    0xFFEA76CB.toInt(), //  5 magenta         · pink
    0xFF179299.toInt(), //  6 cyan            · teal
    0xFFACB0BE.toInt(), //  7 white           · surface2
    0xFF6C6F85.toInt(), //  8 bright black    · subtext0
    0xFFD20F39.toInt(), //  9 bright red      · 同 normal red
    0xFF40A02B.toInt(), // 10 bright green    · 同 normal green
    0xFFDF8E1D.toInt(), // 11 bright yellow   · 同 normal yellow
    0xFF1E66F5.toInt(), // 12 bright blue     · 同 normal blue
    0xFFEA76CB.toInt(), // 13 bright magenta  · 同 normal magenta
    0xFF179299.toInt(), // 14 bright cyan     · 同 normal cyan
    0xFFBCC0CC.toInt(), // 15 bright white    · surface1
)

/**
 * 终端外观偏好（字号 + 配色 + 字体），存 SharedPreferences，设置页可调，进终端时应用。
 *
 * ⚠️ 三个易错点（改这里时务必留意）：
 * 1. **字号单位是 px 不是 dp**——Compose 终端层按 px 测宽并换算行列，保存/传递时必须 × density。
 * 2. **背景色要同时写进画布背景和调色板**——画布背景与 `COLOR_INDEX_BACKGROUND` 缺一会底色不一致。
 * 3. **字体度量要在字号、行高倍率变更后重新计算**——通过 `TerminalViewState.updateMetrics`
 *    一次性更新，否则列数/行数会与绘制错位。
 */
object TerminalPrefs {

    private const val PREFS = "zhengdao-ui"

    /**
     * 终端正文字体（assets 相对路径）。
     *
     * 为什么用 assets 而不是 `res/font/`：字体 10+ MB，放 `res/font` 会被 AAPT
     * 处理（压缩/校验，且 res 资源名有限制），assets 按原样打进 APK 更合适。
     * 为什么选 JetBrains Maple Mono NF：中英文严格 2:1（中文恰好占 2 个字符格），
     * 且带 Nerd Font 图标区，配 CLI 工具链不缺字形。
     * 来源与许可见仓库根目录 `PROVENANCE.md`（OFL 1.1）。
     */
    private const val FONT_ASSET = "fonts/JetBrainsMapleMono-NF-Regular.ttf"

    private const val TAG = "TerminalPrefs"

    /** 已加载的字体（进程内缓存：`createFromAsset` 解 20 MB 字体，别每次进终端都做）。 */
    private var cachedTypeface: Typeface? = null
    const val KEY_SIZE_DP = "terminal_text_size_dp"
    const val KEY_SCHEME = "terminal_color_scheme"
    /** 画布留白（dp，2026-10-08 新增）。 */
    const val KEY_INSET_DP = "terminal_canvas_inset_dp"
    /** 间距档位（2026-10-10 新增，见 [Spacing]）。 */
    const val KEY_SPACING = "terminal_spacing"
    /** 顶部三个圆点（关 / 分屏 / 收回）的功能说明是否已在首次进入时弹过（v1.1.1 阶段 2.2） */
    private const val KEY_DOTS_HINT_SHOWN = "terminal_dots_hint_shown"

    /** 默认字号（dp）。12dp 在 3.5 密度屏上约 50 列 × 29 行，接近桌面终端的信息密度。 */
    const val DEFAULT_SIZE_DP = 12

    /** 出厂默认配色（2026-10-10 起是 Catppuccin Mocha）。用户没选过、或存的 id 认不出来时用它。 */
    private const val DEFAULT_SCHEME = "catppuccin_mocha"

    /**
     * 默认画布留白（dp）。0 表示文字贴边（旧观感）。
     *
     * 为什么默认给 8dp 而不是 0：文字顶到屏幕边缘时，长行与边框黏在一起、观感廉价；
     * 留白让画布看起来是"一块有边界的面板"。代价是可用宽度变小、列数随之减少
     * （8dp × 2 在 375dp 宽屏上约占 4%），所以留了「无」这一档给不想损失宽度的人。
     */
    const val DEFAULT_INSET_DP = 8

    /** 字号档位（dp）。越小显示内容越多。 */
    val SIZE_OPTIONS: List<Int> = listOf(10, 11, 12, 14, 16, 18)

    /** 画布留白档位（dp）。0 = 贴边。 */
    val INSET_OPTIONS: List<Int> = listOf(0, 8, 14)

    /**
     * 间距档位（2026-10-10 阶段二）。默认 [COMFORTABLE]。
     *
     * 三处间距都收在这里：
     * 1. **行高倍率**——传给 `TerminalViewState.updateMetrics`，只放大行盒高度，字形宽度不变，
     *    所以中英文 2:1 不受影响；同样屏幕高度下行数按比例变少。
     * 2. **画布上下内边距**——只设上下（左右沿用用户选的「画布留白」，默认 8dp），由 Compose 终端页应用。
     * 3. **快捷键条单键高度**——由 Compose 终端页按此档位布局。
     */
    enum class Spacing(
        val id: String,
        val label: String,
        /** 行高倍率：1.0 = 字体原生行高。 */
        val lineHeightMultiplier: Float,
        /** 画布容器上下内边距（dp）；左右内边距由 [insetDp] 决定。 */
        val paddingVerticalDp: Int,
        /** 快捷键条单键高度（dp）。 */
        val keyHeightDp: Int,
    ) {
        COMFORTABLE("comfortable", "舒适", 1.15f, 4, 48),
        COMPACT("compact", "紧凑", 1.0f, 0, 48),
        ;

        companion object {
            val DEFAULT = COMFORTABLE
            fun of(id: String?): Spacing = values().firstOrNull { it.id == id } ?: DEFAULT
        }
    }

    enum class Scheme(
        val id: String,
        val label: String,
        /** 背景（ARGB） */
        val bg: Int,
        /** 前景 / 默认文字色（ARGB） */
        val fg: Int,
        /** 光标色（ARGB） */
        val cursor: Int,
        /**
         * 选区底色（ARGB）。0 = 本配色不指定，渲染层退回老做法（把选中格前景/背景互换）。
         * 见 `TextStyle.COLOR_INDEX_SELECTION`。
         */
        val selection: Int = 0,
        /**
         * 16 个 ANSI 色（0–7 normal、8–15 bright）。null = 用引擎自带调色板
         * （`TerminalColorScheme` 的出厂 xterm 色），也就是本次改动之前所有配色的行为。
         */
        val ansi: IntArray? = null,
    ) {
        CLASSIC(
            // 2026-12-19：经典主题改用主仓设计源图的蓝白纸墨色板（浅底 #F8FAFC + 墨字 #1F2937 + 主蓝 #4F8CFF）。
            // 名字保持短标签「经典」，与设置页其它主题按钮同宽同样式；不把色板描述塞进按钮。
            "classic", "经典",
            0xFFF8FAFC.toInt(), 0xFF1F2937.toInt(), 0xFF4F8CFF.toInt(),
            0xFFDBEAFE.toInt(), CLASSIC_ANSI,
        ),
        AMBER("amber", "琥珀 · 黑底橙字", 0xFF14100A.toInt(), 0xFFFFB000.toInt(), 0xFFFFD48A.toInt()),
        GREEN("green", "复古绿 · 黑底绿字", 0xFF001208.toInt(), 0xFF3DF53D.toInt(), 0xFF8CFF8C.toInt()),
        PAPER("paper", "浅色 · 白底黑字", 0xFFF6F6F6.toInt(), 0xFF1A1A1A.toInt(), 0xFF666666.toInt()),
        CATPPUCCIN_MOCHA(
            // 2026-10-22 第一百三十七批：底色/默认前景跟到全站墨底（§15.2「让终端也是墨底成立」），
            // 16 个 ANSI 色仍是 Catppuccin Mocha 官方值——那是用户命令输出的色彩，属内容不属皮肤。
            "catppuccin_mocha", "Catppuccin Mocha",
            0xFF1C1B18.toInt(), 0xFFEDE9DF.toInt(), 0xFFF5E0DC.toInt(),
            0xFF585B70.toInt(), CATPPUCCIN_MOCHA_ANSI,
        ),
        ;

        companion object {
            fun of(id: String?): Scheme = values().firstOrNull { it.id == id } ?: default()

            /** 出厂默认配色。跟 [DEFAULT_SCHEME] 必须指向同一项（新装用户走这里）。 */
            fun default(): Scheme = values().first { it.id == DEFAULT_SCHEME }
        }
    }

    fun sizeDp(ctx: Context): Int =
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getInt(KEY_SIZE_DP, DEFAULT_SIZE_DP)
            .coerceIn(SIZE_OPTIONS.first(), SIZE_OPTIONS.last())

    fun scheme(ctx: Context): Scheme =
        Scheme.of(
            ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .getString(KEY_SCHEME, DEFAULT_SCHEME)
        )

    fun saveSize(ctx: Context, dp: Int) {
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putInt(KEY_SIZE_DP, dp) }
    }

    /** 保存终端配色主题；设置页主题选择使用，回到终端页时由 applyTerminalAppearance 生效。 */
    fun saveScheme(ctx: Context, scheme: Scheme) {
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(KEY_SCHEME, scheme.id) }
    }

    fun insetDp(ctx: Context): Int =
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getInt(KEY_INSET_DP, DEFAULT_INSET_DP)
            .coerceIn(INSET_OPTIONS.first(), INSET_OPTIONS.last())

    /**
     * ⚠️ 待删（第二十七批清单，2026-10-18）：零调用，且**不该再接**。
     *
     * 与 [saveScheme] 同一处定稿决定：画布留白只展示、不给选项（`SettingsDataActivity.kt:455-458`）。
     * 删除需一并处理 `KEY_INSET_DP`：删掉后 [insetDp] 恒回 `DEFAULT_INSET_DP`（当前就是如此）。
     */
    fun saveInset(ctx: Context, dp: Int) {
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putInt(KEY_INSET_DP, dp) }
    }

    fun spacing(ctx: Context): Spacing =
        Spacing.of(
            ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .getString(KEY_SPACING, Spacing.DEFAULT.id)
        )

    fun saveSpacing(ctx: Context, spacing: Spacing) {
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(KEY_SPACING, spacing.id) }
    }

    /** 三点说明是否已看过（只看一次，之后靠长按圆点复查）。 */
    fun dotsHintShown(ctx: Context): Boolean =
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_DOTS_HINT_SHOWN, false)

    fun markDotsHintShown(ctx: Context) {
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit { putBoolean(KEY_DOTS_HINT_SHOWN, true) }
    }

    /**
     * 终端正文字体：assets 里的 JetBrains Maple Mono（NF Regular）。
     *
     * 失败（asset 缺失/损坏/OOM）时**回退系统等宽**，不抛异常——字体属于外观，
     * 不该让终端起不来。加载结果进程内缓存，重复调用零成本。
     *
     * 首次加载会打一条 `Log.i`，记下 `createFromAsset` 的真实耗时（含从 APK 里解压
     * 17.94 MB 资产的成本）。这条日志是**故意留在代码里的**：将来评估
     * `androidResources.noCompress` 或做子集化时，它是唯一的对照基线
     * （见 `docs/acceptance/terminal-font-2026-10-10.md` §六）。
     */
    fun typeface(ctx: Context): Typeface {
        cachedTypeface?.let { return it }
        val startedAtNanos = System.nanoTime()
        val loaded = try {
            Typeface.createFromAsset(ctx.assets, FONT_ASSET)
        } catch (t: Throwable) {
            Log.w(TAG, "字体 $FONT_ASSET 加载失败，回退系统等宽", t)
            Typeface.MONOSPACE
        }
        val elapsedMs = (System.nanoTime() - startedAtNanos) / 1_000_000
        Log.i(
            TAG,
            "字体首次加载：$FONT_ASSET，createFromAsset 耗时 ${elapsedMs}ms" +
                "（在此线程阻塞；此后走进程内缓存）",
        )
        cachedTypeface = loaded
        return loaded
    }

    /**
     * 把配色的颜色写进（全局）调色板：先整张恢复出厂值，再写 16 个 ANSI 色与本配色的
     * 背景/前景/光标/选区。
     *
     * 与 [applyScheme] 分开是为了能在 JVM 单测里直接断言调色板结果——写调色板是纯数据操作，
     * 不需要 View/Context（见 `CatppuccinPaletteTest`）。
     */
    fun writePalette(scheme: Scheme) {
        applyPalette(
            bg = scheme.bg,
            fg = scheme.fg,
            cursor = scheme.cursor,
            selection = scheme.selection,
            ansi = scheme.ansi,
        )
    }

    /**
     * 跟随系统的配色写入（用户 2026-12-19 指定：Catppuccin 与 浅色跟随系统深浅色）：
     * - Catppuccin：系统暗色 → Mocha，系统浅色 → Latte；
     * - 浅色：系统浅色 → 白底黑字，系统暗色 → 墨底浅字；
     * - 经典 / 琥珀 / 复古绿保持各自固定配色。
     */
    fun writeAdaptivePalette(scheme: Scheme, systemDark: Boolean) {
        when {
            scheme == Scheme.CATPPUCCIN_MOCHA && !systemDark -> applyPalette(
                bg = 0xFFEFF1F5.toInt(),
                fg = 0xFF4C4F69.toInt(),
                cursor = 0xFFDC8A78.toInt(),
                selection = 0xFFCCD0DA.toInt(),
                ansi = CATPPUCCIN_LATTE_ANSI,
            )
            scheme == Scheme.PAPER && systemDark -> applyPalette(
                bg = 0xFF1A1A1A.toInt(),
                fg = 0xFFF6F6F6.toInt(),
                cursor = 0xFF9A9A9A.toInt(),
                selection = 0xFF3A3A3A.toInt(),
                ansi = null,
            )
            else -> writePalette(scheme)
        }
    }

    /** 与 [writeAdaptivePalette] 同口径的画布背景色（Compose 画布底色必须和调色板一致）。 */
    fun adaptiveBackground(scheme: Scheme, systemDark: Boolean): Int = when {
        scheme == Scheme.CATPPUCCIN_MOCHA && !systemDark -> 0xFFEFF1F5.toInt()
        scheme == Scheme.PAPER && systemDark -> 0xFF1A1A1A.toInt()
        else -> scheme.bg
    }

    private fun applyPalette(
        bg: Int,
        fg: Int,
        cursor: Int,
        selection: Int,
        ansi: IntArray?,
    ) {
        TerminalColors.COLOR_SCHEME.reset()
        val palette = TerminalColors.COLOR_SCHEME.mDefaultColors
        // ANSI 0–15：只有本配色显式给了 16 色才覆盖，否则保持出厂 xterm 色。
        ansi?.copyInto(palette, 0)
        palette[TextStyle.COLOR_INDEX_BACKGROUND] = bg
        palette[TextStyle.COLOR_INDEX_FOREGROUND] = fg
        palette[TextStyle.COLOR_INDEX_CURSOR] = cursor
        // 0 = 未指定 ⇒ 渲染层用反色画选区（前面 4 个内置配色的老行为）。
        palette[TextStyle.COLOR_INDEX_SELECTION] = selection
    }
}
