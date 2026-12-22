// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
// 作为 Compose 视图层的绘制后端：只读 TerminalEmulator 的快照/调色板，把网格画进 Android Canvas。
package com.example.zhengdao.zd.compose

import android.graphics.Canvas
import android.graphics.Paint
import com.example.zhengdao.zd.terminal.TerminalEmulator
import com.example.zhengdao.zd.terminal.TerminalRow
import com.example.zhengdao.zd.terminal.TextStyle
import com.example.zhengdao.zd.terminal.WcWidth
import kotlin.math.abs

/**
 * 终端网格绘制器（Compose `Canvas` 的原生画布后端）。
 *
 * 渲染规则（与旧视图层行为合同一致，按规格重新实现）：
 * - 整屏底色 = 背景色；反向视频（DECSCNM）时改用前景色铺底；
 * - 每个单元格按 `TextStyle` 解码前后景/效果：索引色查 256 色调色板（粗体 0..7 提亮到 8..15），
 *   真彩色 `0xFFRRGGBB` 直接用；INVERSE 与反向视频异或交换前后景；
 * - 选区：优先用调色板里的选区底色（259），未指定（0）则交换前后景；
 * - OSC 8 链接：文字染链接色并加下划线；
 * - 光标：块状占满整格并反色文字、下划线占底部 1/4、竖线占左侧 1/4，颜色取光标色；
 * - BOLD/BLINK 用假粗体，ITALIC 用 -0.35 倾斜，UNDERLINE/STRIKETHROUGH 用文字装饰，
 *   INVISIBLE 不画字，DIM 把前景各通道压到 2/3；
 * - 字形宽度与列宽不一致的 run 以 run 左边界为轴横向缩放，保证列对齐；
 * - 样式/选区/光标/链接任一变化、或宽度不匹配时切分 run。
 */
class TerminalTextPainter(private val metrics: TerminalMetrics) {

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
    }

    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = metrics.typeface
        textSize = metrics.textSizePx.toFloat()
    }

    private val asciiWidths = FloatArray(127).also { table ->
        val probe = CharArray(1)
        for (code in table.indices) {
            probe[0] = code.toChar()
            table[code] = textPaint.measureText(probe, 0, 1)
        }
    }

    fun draw(
        canvas: Canvas,
        emulator: TerminalEmulator,
        topRow: Int,
        selection: SelectionBounds?,
        drawBackground: Boolean = true,
    ) {
        val palette = emulator.mColors.mCurrentColors
        val reverseVideo = emulator.isReverseVideo
        val background = if (reverseVideo) {
            palette[TextStyle.COLOR_INDEX_FOREGROUND]
        } else {
            palette[TextStyle.COLOR_INDEX_BACKGROUND]
        }
        if (drawBackground) {
            canvas.drawColor(background)
        }

        val columns = emulator.mColumns
        val rows = emulator.mRows
        val cursorRow = emulator.cursorRow
        val cursorColumn = emulator.cursorCol
        val cursorVisible = emulator.shouldCursorBeVisible() &&
            palette[TextStyle.COLOR_INDEX_CURSOR] != 0
        val cursorStyle = emulator.cursorStyle
        val rowHeight = metrics.lineSpacing.toFloat()

        for (screenRow in 0 until rows) {
            val externalRow = topRow + screenRow
            val snapshot = emulator.screen.getRowSnapshot(externalRow)
            val top = screenRow * rowHeight
            val baseline = top + metrics.baselineOffset
            val selectionRange = TerminalSelectionRules.rowRange(selection, externalRow, columns)
            val cursorOnRow = cursorVisible && externalRow == cursorRow &&
                cursorColumn in 0 until columns
            drawRow(
                canvas = canvas,
                snapshot = snapshot,
                columns = columns,
                top = top,
                baseline = baseline,
                rowHeight = rowHeight,
                palette = palette,
                reverseVideo = reverseVideo,
                selectionRange = selectionRange,
                cursorOnRow = cursorOnRow,
                cursorColumn = cursorColumn,
                cursorStyle = cursorStyle,
            )
        }
    }

    private fun drawRow(
        canvas: Canvas,
        snapshot: TerminalRow,
        columns: Int,
        top: Float,
        baseline: Float,
        rowHeight: Float,
        palette: IntArray,
        reverseVideo: Boolean,
        selectionRange: IntRange?,
        cursorOnRow: Boolean,
        cursorColumn: Int,
        cursorStyle: Int,
    ) {
        val line = snapshot.mText
        val used = snapshot.spaceUsed.coerceAtMost(line.size)
        val cellWidth = metrics.cellWidth

        var lastRunStyle = 0L
        var lastRunCursor = false
        var lastRunSelection = false
        var lastRunLink = false
        var lastRunStartColumn = -1
        var lastRunStartChar = 0
        var lastRunMismatch = false
        var lastRunMeasuredWidth = 0f

        var charIndex = 0
        var column = 0
        while (column < columns) {
            val charAt = if (charIndex < used) line[charIndex] else ' '
            val highSurrogate = Character.isHighSurrogate(charAt) && charIndex + 1 < used
            val charsForCodePoint = if (highSurrogate) 2 else 1
            val codePoint = if (highSurrogate) {
                Character.toCodePoint(charAt, line[charIndex + 1])
            } else {
                charAt.code
            }
            // 区域指示符单码点宽度为 1，但国旗簇（RI+RI）按终端约定占 2 列；
            // 与 Rust zd_vt 的 print_char / 行快照宽度合同保持一致。
            val cellWidthColumns = if (isRegionalIndicator(codePoint)) {
                2
            } else {
                WcWidth.widthLocal(codePoint).let { if (it <= 0) 1 else it }
            }

            val insideCursor = cursorOnRow &&
                (column == cursorColumn || (cellWidthColumns == 2 && cursorColumn == column + 1))
            val insideSelection = selectionRange != null && column >= selectionRange.first &&
                column <= selectionRange.last
            val style = snapshot.getStyle(column.coerceIn(0, columns - 1))
            val insideLink = snapshot.getLinkAt(column) != null

            val measured = if (charIndex < used) measureCodePoint(line, charIndex, charsForCodePoint, codePoint) else cellWidth
            val widthMismatch = abs(measured / cellWidth - cellWidthColumns) > 0.01f

            val mustSplit = style != lastRunStyle ||
                insideCursor != lastRunCursor ||
                insideSelection != lastRunSelection ||
                insideLink != lastRunLink ||
                widthMismatch ||
                lastRunMismatch
            if (mustSplit) {
                if (column != 0) {
                    flushRun(
                        canvas = canvas,
                        line = line,
                        palette = palette,
                        top = top,
                        baseline = baseline,
                        rowHeight = rowHeight,
                        startColumn = lastRunStartColumn,
                        runColumns = column - lastRunStartColumn,
                        startCharIndex = lastRunStartChar,
                        runChars = charIndex - lastRunStartChar,
                        measuredWidth = lastRunMeasuredWidth,
                        style = lastRunStyle,
                        insideCursor = lastRunCursor,
                        insideSelection = lastRunSelection,
                        insideLink = lastRunLink,
                        reverseVideo = reverseVideo || (lastRunCursor &&
                            cursorStyle == TerminalEmulator.TERMINAL_CURSOR_STYLE_BLOCK),
                        paletteForCursor = palette,
                        cursorStyle = cursorStyle,
                    )
                }
                lastRunMeasuredWidth = 0f
                lastRunStyle = style
                lastRunCursor = insideCursor
                lastRunSelection = insideSelection
                lastRunLink = insideLink
                lastRunStartColumn = column
                lastRunStartChar = charIndex
                lastRunMismatch = widthMismatch
            }

            lastRunMeasuredWidth += measured
            column += cellWidthColumns
            charIndex += charsForCodePoint
            // 同一单元格内的 grapheme 簇成员（组合/变体、ZWJ emoji、国旗第二枚、肤色修饰）
            // 全部属于当前 run，不推进列号；与 Rust Cell.combining 的挂载规则一致。
            var prevBase = codePoint
            var prevRi = isRegionalIndicator(codePoint)
            var afterZwj = false
            while (charIndex < used) {
                val c = line[charIndex]
                val high = Character.isHighSurrogate(c) && charIndex + 1 < used
                val step = if (high) 2 else 1
                val cp = if (high) Character.toCodePoint(c, line[charIndex + 1]) else c.code
                if (cp == 0x200D) {
                    charIndex += step
                    afterZwj = true
                    prevRi = false
                    continue
                }
                val width = WcWidth.widthLocal(cp)
                if (width <= 0) {
                    charIndex += step
                    continue
                }
                if (afterZwj) {
                    if (isEmojiBase(cp)) {
                        charIndex += step
                        afterZwj = false
                        prevBase = cp
                        prevRi = false
                        continue
                    }
                    afterZwj = false
                }
                if (prevRi && isRegionalIndicator(cp)) {
                    charIndex += step
                    prevRi = false
                    prevBase = 0
                    continue
                }
                if (isEmojiModifier(cp) && isEmojiBase(prevBase)) {
                    charIndex += step
                    prevBase = 0
                    continue
                }
                break
            }
        }

        if (lastRunStartColumn >= 0) {
            flushRun(
                canvas = canvas,
                line = line,
                palette = palette,
                top = top,
                baseline = baseline,
                rowHeight = rowHeight,
                startColumn = lastRunStartColumn,
                runColumns = columns - lastRunStartColumn,
                startCharIndex = lastRunStartChar,
                runChars = charIndex - lastRunStartChar,
                measuredWidth = lastRunMeasuredWidth,
                style = lastRunStyle,
                insideCursor = lastRunCursor,
                insideSelection = lastRunSelection,
                insideLink = lastRunLink,
                reverseVideo = reverseVideo || (lastRunCursor &&
                    cursorStyle == TerminalEmulator.TERMINAL_CURSOR_STYLE_BLOCK),
                paletteForCursor = palette,
                cursorStyle = cursorStyle,
            )
        }
    }

    private fun isRegionalIndicator(cp: Int): Boolean = cp in 0x1F1E6..0x1F1FF

    private fun isEmojiModifier(cp: Int): Boolean = cp in 0x1F3FB..0x1F3FF

    private fun isEmojiBase(cp: Int): Boolean =
        (cp in 0x1F000..0x1FAFF || cp in 0x2600..0x27BF || cp in 0x2300..0x23FF ||
            cp in 0x2B00..0x2BFF || cp in 0x2190..0x21FF || cp in 0x25A0..0x25FF ||
            cp == 0x00A9 || cp == 0x00AE || cp == 0x203C || cp == 0x2049 ||
            cp == 0x2122 || cp == 0x2139 || cp == 0x3030 || cp == 0x303D ||
            cp == 0x3297 || cp == 0x3299) &&
            !isRegionalIndicator(cp) && !isEmojiModifier(cp)

    private fun measureCodePoint(line: CharArray, charIndex: Int, chars: Int, codePoint: Int): Float =
        if (codePoint in asciiWidths.indices && charIndex + chars <= line.size) {
            asciiWidths[codePoint]
        } else {
            textPaint.measureText(line, charIndex, chars.coerceAtMost(line.size - charIndex))
        }

    private fun flushRun(
        canvas: Canvas,
        line: CharArray,
        palette: IntArray,
        top: Float,
        baseline: Float,
        rowHeight: Float,
        startColumn: Int,
        runColumns: Int,
        startCharIndex: Int,
        runChars: Int,
        measuredWidth: Float,
        style: Long,
        insideCursor: Boolean,
        insideSelection: Boolean,
        insideLink: Boolean,
        reverseVideo: Boolean,
        paletteForCursor: IntArray,
        cursorStyle: Int,
    ) {
        var foreColor = TextStyle.decodeForeColor(style)
        var backColor = TextStyle.decodeBackColor(style)
        val effect = TextStyle.decodeEffect(style)
        val bold = (effect and (TextStyle.CHARACTER_ATTRIBUTE_BOLD or TextStyle.CHARACTER_ATTRIBUTE_BLINK)) != 0
        val underline = (effect and TextStyle.CHARACTER_ATTRIBUTE_UNDERLINE) != 0 || insideLink
        val italic = (effect and TextStyle.CHARACTER_ATTRIBUTE_ITALIC) != 0
        val strikeThrough = (effect and TextStyle.CHARACTER_ATTRIBUTE_STRIKETHROUGH) != 0
        val dim = (effect and TextStyle.CHARACTER_ATTRIBUTE_DIM) != 0

        if ((foreColor and 0xFF000000.toInt()) != 0xFF000000.toInt()) {
            if (bold && foreColor in 0..7) foreColor += 8
            foreColor = palette[foreColor.coerceIn(0, palette.lastIndex)]
        }
        if ((backColor and 0xFF000000.toInt()) != 0xFF000000.toInt()) {
            backColor = palette[backColor.coerceIn(0, palette.lastIndex)]
        }

        val reverseHere = reverseVideo xor ((effect and TextStyle.CHARACTER_ATTRIBUTE_INVERSE) != 0)
        if (reverseHere) {
            val swap = foreColor
            foreColor = backColor
            backColor = swap
        }

        if (insideSelection) {
            val selectionColor = palette[TextStyle.COLOR_INDEX_SELECTION]
            if (selectionColor != 0) {
                backColor = selectionColor
            } else {
                val swap = foreColor
                foreColor = backColor
                backColor = swap
            }
        }

        if (insideLink) foreColor = LINK_COLOR

        val cellWidth = metrics.cellWidth
        val left = startColumn * cellWidth
        val right = left + runColumns * cellWidth
        val expectedWidth = right - left
        val needsScale = measuredWidth > 0.01f && abs(measuredWidth - expectedWidth) > 0.01f * cellWidth
        if (needsScale) {
            canvas.save()
            canvas.scale(expectedWidth / measuredWidth, 1f, left, 0f)
        }

        if (backColor != palette[TextStyle.COLOR_INDEX_BACKGROUND]) {
            fillPaint.color = backColor
            canvas.drawRect(left, top, right, top + rowHeight, fillPaint)
        }

        if (insideCursor) {
            val cursorColor = paletteForCursor[TextStyle.COLOR_INDEX_CURSOR]
            if (cursorColor != 0) {
                fillPaint.color = cursorColor
                var cursorLeft = left
                var cursorRight = right
                var cursorTop = top
                val cursorBottom = top + rowHeight
                when (cursorStyle) {
                    TerminalEmulator.TERMINAL_CURSOR_STYLE_UNDERLINE -> cursorTop = top + rowHeight * 0.75f
                    TerminalEmulator.TERMINAL_CURSOR_STYLE_BAR -> cursorRight = left + expectedWidth * 0.25f
                    else -> Unit
                }
                canvas.drawRect(cursorLeft, cursorTop, cursorRight, cursorBottom, fillPaint)
            }
        }

        if ((effect and TextStyle.CHARACTER_ATTRIBUTE_INVISIBLE) == 0) {
            var color = foreColor
            if (dim) {
                val red = ((color shr 16) and 0xFF) * 2 / 3
                val green = ((color shr 8) and 0xFF) * 2 / 3
                val blue = (color and 0xFF) * 2 / 3
                color = 0xFF000000.toInt() or (red shl 16) or (green shl 8) or blue
            }
            textPaint.isFakeBoldText = bold
            textPaint.isUnderlineText = underline
            textPaint.textSkewX = if (italic) -0.35f else 0f
            textPaint.isStrikeThruText = strikeThrough
            textPaint.color = color
            val count = runChars.coerceAtMost(line.size - startCharIndex)
            if (count > 0) {
                canvas.drawText(line, startCharIndex, count, left, baseline, textPaint)
            }
        }

        if (needsScale) canvas.restore()
    }

    companion object {
        const val LINK_COLOR = 0xFF8AB4F8.toInt()
    }
}