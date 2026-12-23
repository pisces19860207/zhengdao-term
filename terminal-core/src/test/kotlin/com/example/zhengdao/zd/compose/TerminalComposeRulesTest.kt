// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Compose 视图层纯逻辑单测：度量换算、选区几何、选词、特殊键映射、输入码点规则。
 * （画布绘制/手势/IME 需要真机；这里钉死不依赖 Android 框架的可计算口径。）
 */
class TerminalComposeRulesTest {

    // ── TerminalMetrics 纯算术 ──

    @Test
    fun columnsAndRowsMatchViewportFormula() {
        assertEquals(80, TerminalMetrics.columnsForWidth(800, 10f))
        assertEquals(4, TerminalMetrics.columnsForWidth(30, 10f)) // 下限 4
        assertEquals(30, TerminalMetrics.rowsForHeight(600, 20))
        assertEquals(4, TerminalMetrics.rowsForHeight(60, 20)) // 下限 4
    }

    @Test
    fun degenerateMetricsNeverDivideByZero() {
        assertEquals(4, TerminalMetrics.columnsForWidth(800, 0f))
        assertEquals(4, TerminalMetrics.rowsForHeight(800, 0))
        assertEquals(0, TerminalMetrics.columnForX(100f, 0f))
        assertEquals(0, TerminalMetrics.rowForY(100f, 0))
        assertEquals(1f, TerminalMetrics.normalizeMultiplier(0f), 0f)
        assertEquals(1.25f, TerminalMetrics.normalizeMultiplier(1.25f), 0f)
    }

    @Test
    fun pixelToCellMappingIsFloorAndClampedAtOrigin() {
        assertEquals(0, TerminalMetrics.columnForX(0f, 10f))
        assertEquals(2, TerminalMetrics.columnForX(29.9f, 10f))
        assertEquals(3, TerminalMetrics.columnForX(30f, 10f))
        assertEquals(0, TerminalMetrics.columnForX(-5f, 10f))
        assertEquals(0, TerminalMetrics.rowForY(0f, 20))
        assertEquals(2, TerminalMetrics.rowForY(45f, 20))
        assertEquals(0, TerminalMetrics.rowForY(-10f, 20))
    }

    // ── 选区几何 ──

    @Test
    fun selectionBoundsNormalizeReadingOrder() {
        val reversed = ComposeSelection(anchorRow = 3, anchorColumn = 4, focusRow = 1, focusColumn = 2)
        assertEquals(SelectionBounds(y1 = 1, x1 = 2, y2 = 3, x2 = 4), reversed.bounds())

        val sameRowReversed = ComposeSelection(anchorRow = 2, anchorColumn = 7, focusRow = 2, focusColumn = 3)
        assertEquals(SelectionBounds(y1 = 2, x1 = 3, y2 = 2, x2 = 7), sameRowReversed.bounds())

        val forward = ComposeSelection(1, 2, 3, 4)
        assertEquals(SelectionBounds(1, 2, 3, 4), forward.bounds())
    }

    @Test
    fun selectionShiftMovesBothEndpoints() {
        val shifted = ComposeSelection(1, 2, 3, 4).shiftRows(2)
        assertEquals(ComposeSelection(-1, 2, 1, 4), shifted)
        assertEquals(ComposeSelection(1, 2, 3, 4), shifted.shiftRows(-2))
    }

    @Test
    fun selectionRowRangeHonorsInclusiveEndpoints() {
        val bounds = SelectionBounds(y1 = 1, x1 = 2, y2 = 3, x2 = 4)
        assertNull(TerminalSelectionRules.rowRange(bounds, 0, 10))
        assertEquals(2..9, TerminalSelectionRules.rowRange(bounds, 1, 10))
        assertEquals(0..9, TerminalSelectionRules.rowRange(bounds, 2, 10))
        assertEquals(0..4, TerminalSelectionRules.rowRange(bounds, 3, 10))
        assertNull(TerminalSelectionRules.rowRange(bounds, 4, 10))
        assertNull(TerminalSelectionRules.rowRange(null, 1, 10))
    }

    @Test
    fun selectionRowRangeClampsOutOfBoundsColumns() {
        val wide = SelectionBounds(y1 = 0, x1 = -5, y2 = 1, x2 = 99)
        assertEquals(0..9, TerminalSelectionRules.rowRange(wide, 0, 10))
        assertEquals(0..9, TerminalSelectionRules.rowRange(wide, 1, 10))

        val inverted = SelectionBounds(y1 = 0, x1 = 8, y2 = 0, x2 = 3)
        assertNull(TerminalSelectionRules.rowRange(inverted, 0, 10))
        assertNull(TerminalSelectionRules.rowRange(wide, 0, 0))
    }

    @Test
    fun selectionHandleColumnsOnlyOnBoundaryRows() {
        val bounds = SelectionBounds(y1 = 1, x1 = 2, y2 = 3, x2 = 4)
        assertNull(TerminalSelectionRules.handleColumns(bounds, 0, 10))
        assertEquals(listOf(2, -1), TerminalSelectionRules.handleColumns(bounds, 1, 10)!!.toList())
        assertNull(TerminalSelectionRules.handleColumns(bounds, 2, 10))
        assertEquals(listOf(-1, 4), TerminalSelectionRules.handleColumns(bounds, 3, 10)!!.toList())
        assertNull(TerminalSelectionRules.handleColumns(bounds, 4, 10))
    }

    // ── 行快照拆格与长按选词 ──

    @Test
    fun cellsOfCountsWideCharactersAsTwoColumns() {
        val text = "a中b".toCharArray()
        val cells = TerminalCellOps.cellsOf(text, text.size, 10)
        assertEquals(3, cells.size)
        assertEquals(TerminalCellOps.Cell(0, 1, 'a'.code), cells[0])
        assertEquals(TerminalCellOps.Cell(1, 2, '中'.code), cells[1])
        assertEquals(TerminalCellOps.Cell(3, 1, 'b'.code), cells[2])
    }

    @Test
    fun cellsOfSkipsZeroWidthCombiningCharacters() {
        val text = "e\u0301x".toCharArray() // e + combining acute + x
        val cells = TerminalCellOps.cellsOf(text, text.size, 10)
        assertEquals(2, cells.size)
        assertEquals(TerminalCellOps.Cell(0, 1, 'e'.code), cells[0])
        assertEquals(TerminalCellOps.Cell(1, 1, 'x'.code), cells[1])
    }

    @Test
    fun wordRangeSelectsContiguousNonWhitespace() {
        val text = "foo bar".toCharArray()
        assertEquals(0..2, TerminalCellOps.wordRangeAt(text, text.size, 0, 10))
        assertEquals(0..2, TerminalCellOps.wordRangeAt(text, text.size, 2, 10))
        assertEquals(4..6, TerminalCellOps.wordRangeAt(text, text.size, 5, 10))
        // 空格处退化为单格
        assertEquals(3..3, TerminalCellOps.wordRangeAt(text, text.size, 3, 10))
        // 超出内容的位置退化为按压列
        assertEquals(9..9, TerminalCellOps.wordRangeAt(text, text.size, 9, 10))
    }

    @Test
    fun wordRangeHandlesWideCharactersAndContinuationColumn() {
        val text = "中a b".toCharArray()
        // 连续非空白（含宽字符与后续 ASCII）整体成词：按在宽字符首格/续格/a 上覆盖 0..2
        assertEquals(0..2, TerminalCellOps.wordRangeAt(text, text.size, 0, 10))
        assertEquals(0..2, TerminalCellOps.wordRangeAt(text, text.size, 1, 10))
        assertEquals(0..2, TerminalCellOps.wordRangeAt(text, text.size, 2, 10))
        assertEquals(4..4, TerminalCellOps.wordRangeAt(text, text.size, 4, 10))
        // 单独宽字符词只覆盖自己的两列
        assertEquals(0..1, TerminalCellOps.wordRangeAt("中 b".toCharArray(), 4, 1, 10))
    }

    @Test
    fun wordRangeOnBlankRowFallsBackToSingleCell() {
        assertEquals(5..5, TerminalCellOps.wordRangeAt(CharArray(0), 0, 5, 10))
        assertEquals(9..9, TerminalCellOps.wordRangeAt("abc".toCharArray(), 3, 99, 10))
    }

    // ── 硬件特殊键映射 ──

    @Test
    fun arrowsHonorCursorApplicationMode() {
        assertEquals("\u001b[A", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_UP))
        assertEquals("\u001b[B", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_DOWN))
        assertEquals("\u001b[C", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_RIGHT))
        assertEquals("\u001b[D", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_LEFT))
        assertEquals("\u001bOA", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_UP, cursorAppMode = true))
        assertEquals("\u001bOD", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_LEFT, cursorAppMode = true))
        assertEquals("\u001bOH", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_MOVE_HOME, cursorAppMode = true))
        assertEquals("\u001b[F", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_MOVE_END))
    }

    @Test
    fun keyBarSequencesHonorCursorModeAndStickyModifiers() {
        // 快捷键条与硬件键盘共用同一套 xterm 口径：DECCKM 应用光标模式 + Ctrl/Shift 修饰位
        assertEquals("\u001bOA", TerminalKeyMap.keyBarSequenceFor(KeyEvent.KEYCODE_DPAD_UP, cursorAppMode = true))
        assertEquals("\u001bOH", TerminalKeyMap.keyBarSequenceFor(KeyEvent.KEYCODE_MOVE_HOME, cursorAppMode = true))
        assertEquals("\u001b[1;5A", TerminalKeyMap.keyBarSequenceFor(
            KeyEvent.KEYCODE_DPAD_UP, ctrl = true, cursorAppMode = true,
        ))
        assertEquals("\u001b[1;2D", TerminalKeyMap.keyBarSequenceFor(
            KeyEvent.KEYCODE_DPAD_LEFT, shift = true,
        ))
        assertEquals("\u001b[5;5~", TerminalKeyMap.keyBarSequenceFor(
            KeyEvent.KEYCODE_PAGE_UP, ctrl = true,
        ))
        assertEquals("\u001b[3;2~", TerminalKeyMap.keyBarSequenceFor(
            KeyEvent.KEYCODE_FORWARD_DEL, shift = true,
        ))
        assertEquals("\u001b[Z", TerminalKeyMap.keyBarSequenceFor(KeyEvent.KEYCODE_TAB, shift = true))
        assertEquals("\t", TerminalKeyMap.keyBarSequenceFor(KeyEvent.KEYCODE_TAB))
        assertEquals("\u001b", TerminalKeyMap.keyBarSequenceFor(KeyEvent.KEYCODE_ESCAPE))
        assertNull(TerminalKeyMap.keyBarSequenceFor(KeyEvent.KEYCODE_A))
    }

    @Test
    fun modifiedArrowsUseXtermModifierParameter() {
        val ctrl = KeyEvent.META_CTRL_ON
        assertEquals("\u001b[1;5A", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_UP, ctrl))
        val shift = KeyEvent.META_SHIFT_ON
        assertEquals("\u001b[1;2D", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_LEFT, shift))
        val altCtrl = KeyEvent.META_ALT_ON or KeyEvent.META_CTRL_ON
        assertEquals("\u001b[1;7C", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DPAD_RIGHT, altCtrl))
    }

    @Test
    fun editingAndFunctionKeys() {
        assertEquals("\u001b[2~", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_INSERT))
        assertEquals("\u001b[3~", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_FORWARD_DEL))
        assertEquals("\u001b[5~", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_PAGE_UP))
        assertEquals("\u001b[6~", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_PAGE_DOWN))
        assertEquals("\u007f", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DEL))
        assertEquals("\r", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_ENTER))
        assertEquals("\t", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_TAB))
        assertEquals("\u001b[Z", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_TAB, KeyEvent.META_SHIFT_ON))
        assertEquals("\u001b", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_ESCAPE))
        // xterm 口径：F1 默认 SS3（ESC O P），带修饰键走 CSI 1;mod；不随 DECKPAM 改变
        assertEquals("\u001bOP", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_F1))
        assertEquals("\u001bOP", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_F1, keypadAppMode = true))
        assertEquals("\u001b[1;5P", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_F1, KeyEvent.META_CTRL_ON))
        assertEquals("\u001bOS", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_F4))
        assertEquals("\u001b[24~", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_F12))
        assertEquals("\u0008", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DEL, KeyEvent.META_CTRL_ON))
        assertEquals("\u001b\u007f", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_DEL, KeyEvent.META_ALT_ON))
        assertEquals("\u001b\r", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_ENTER, KeyEvent.META_ALT_ON))
        assertEquals("\u001bOM", TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_NUMPAD_ENTER, keypadAppMode = true))
        assertNull(TerminalKeyMap.sequenceFor(KeyEvent.KEYCODE_A))
        assertTrue(TerminalKeyMap.isSpecialKey(KeyEvent.KEYCODE_DPAD_UP))
        assertFalse(TerminalKeyMap.isSpecialKey(KeyEvent.KEYCODE_A))
    }

    @Test
    fun localWcWidthAgreesWithReferenceCases() {
        assertEquals(0, com.example.zhengdao.zd.terminal.WcWidth.widthLocal(0x0301))
        assertEquals(1, com.example.zhengdao.zd.terminal.WcWidth.widthLocal('a'.code))
        assertEquals(2, com.example.zhengdao.zd.terminal.WcWidth.widthLocal('中'.code))
        assertEquals(2, com.example.zhengdao.zd.terminal.WcWidth.widthLocal(0x1F600))
        assertEquals(0, com.example.zhengdao.zd.terminal.WcWidth.widthLocal(0x200B))
    }

    // ── 双指捏合缩放档位 ──

    @Test
    fun zoomStaysInDeadZoneUntilThresholdCrossed() {
        val options = listOf(10, 11, 12, 14, 16, 18)
        val half = TerminalZoom.apply(1.05f, 12, options, 12)
        assertFalse(half.changed)
        assertEquals(12, half.sizeDp)
        assertEquals(1.05f, half.accumulatedScale, 0.0001f)

        val boundary = TerminalZoom.apply(1.1f, 12, options, 12)
        assertFalse(boundary.changed)
        assertEquals(1.1f, boundary.accumulatedScale, 0.0001f)
    }

    @Test
    fun zoomInAndOutStepsOneOptionAndResetsAccumulator() {
        val options = listOf(10, 11, 12, 14, 16, 18)
        val zoomIn = TerminalZoom.apply(1.11f, 12, options, 12)
        assertTrue(zoomIn.changed)
        assertEquals(14, zoomIn.sizeDp)
        assertEquals(1f, zoomIn.accumulatedScale, 0f)

        val zoomOut = TerminalZoom.apply(0.89f, 12, options, 12)
        assertTrue(zoomOut.changed)
        assertEquals(11, zoomOut.sizeDp)
        assertEquals(1f, zoomOut.accumulatedScale, 0f)
    }

    @Test
    fun zoomAtBoundsDoesNotChangeButStillResetsAccumulator() {
        val options = listOf(10, 11, 12, 14, 16, 18)
        val max = TerminalZoom.apply(1.2f, 18, options, 12)
        assertFalse(max.changed)
        assertEquals(18, max.sizeDp)
        assertEquals(1f, max.accumulatedScale, 0f)

        val min = TerminalZoom.apply(0.8f, 10, options, 12)
        assertFalse(min.changed)
        assertEquals(10, min.sizeDp)
        assertEquals(1f, min.accumulatedScale, 0f)
    }

    @Test
    fun zoomFallsBackToDefaultOptionWhenCurrentSizeNotInList() {
        val options = listOf(10, 12, 14)
        val result = TerminalZoom.apply(1.2f, 13, options, 12)
        assertTrue(result.changed)
        assertEquals(14, result.sizeDp)
        assertEquals(1f, result.accumulatedScale, 0f)
    }

    // ── 输入码点规则 ──

    @Test
    fun committedNewlineBecomesCarriageReturn() {
        val transformed = TerminalInputRules.transformCommittedCodePoint('\n'.code, shiftDown = false)
        assertTrue(transformed.controlHeld)
        val resolved = TerminalInputRules.resolve(transformed.codePoint, transformed.controlHeld, altDown = false)
        assertEquals('\r'.code, resolved.codePoint)
        assertFalse(resolved.prependEscape)
    }

    @Test
    fun shiftUppercasesCommittedLetters() {
        val transformed = TerminalInputRules.transformCommittedCodePoint('a'.code, shiftDown = true)
        assertEquals('A'.code, transformed.codePoint)
        assertFalse(transformed.controlHeld)
        assertEquals('A'.code, TerminalInputRules.resolve(transformed.codePoint, false, false).codePoint)
    }

    @Test
    fun controlCombinationsMatchTerminalConvention() {
        assertEquals(1, TerminalInputRules.applyControl('a'.code, true))
        assertEquals(26, TerminalInputRules.applyControl('Z'.code, true))
        assertEquals(0, TerminalInputRules.applyControl(' '.code, true))
        assertEquals(0, TerminalInputRules.applyControl('2'.code, true))
        assertEquals(27, TerminalInputRules.applyControl('['.code, true))
        assertEquals(27, TerminalInputRules.applyControl('3'.code, true))
        assertEquals(28, TerminalInputRules.applyControl('\\'.code, true))
        assertEquals(29, TerminalInputRules.applyControl(']'.code, true))
        assertEquals(30, TerminalInputRules.applyControl('^'.code, true))
        assertEquals(31, TerminalInputRules.applyControl('_'.code, true))
        assertEquals(31, TerminalInputRules.applyControl('/'.code, true))
        assertEquals(127, TerminalInputRules.applyControl('8'.code, true))
        assertEquals('b'.code, TerminalInputRules.applyControl('b'.code, false))
        assertEquals('~'.code, TerminalInputRules.applyControl('~'.code, true))
    }

    @Test
    fun altSetsEscapePrefixFlag() {
        val resolved = TerminalInputRules.resolve('x'.code, controlDown = false, altDown = true)
        assertEquals('x'.code, resolved.codePoint)
        assertTrue(resolved.prependEscape)
        val both = TerminalInputRules.resolve('a'.code, controlDown = true, altDown = true)
        assertEquals(1, both.codePoint)
        assertTrue(both.prependEscape)
    }

    @Test
    fun codePointsOfSplitsSurrogatePairsAndReplacesLoneSurrogates() {
        assertEquals(listOf('a'.code, 0x1F600, 'b'.code), TerminalInputRules.codePointsOf("a\uD83D\uDE00b"))
        assertEquals(
            listOf(TerminalInputRules.UNICODE_REPLACEMENT_CHAR),
            TerminalInputRules.codePointsOf("\uD83D"),
        )
        assertEquals(
            listOf(TerminalInputRules.UNICODE_REPLACEMENT_CHAR, 'x'.code),
            TerminalInputRules.codePointsOf("\uDE00x"),
        )
        assertNotNull(TerminalInputRules.resolve('a'.code, false, false))
    }

    // ── 隐藏输入法字段增量追踪 ──

    @Test
    fun imeTrackerDoesNotRepeatStaleBufferOnFastKeys() {
        val tracker = TerminalImeInputTracker()
        val s = tracker.currentSentinel
        // 模拟受控值还没重组：字段缓冲依次是 e、ec、ech、echo
        assertEquals(ImeInputAction.WriteText("e"), tracker.onCommitted(s + "e").action)
        assertEquals(ImeInputAction.WriteText("c"), tracker.onCommitted(s + "ec").action)
        assertEquals(ImeInputAction.WriteText("h"), tracker.onCommitted(s + "ech").action)
        assertEquals(ImeInputAction.WriteText("o"), tracker.onCommitted(s + "echo").action)
        assertEquals(ImeInputAction.None, tracker.onCommitted(s + "echo").action)
        // 字段保留前文上下文，继续输入只发送新增字符
        val cont = tracker.onCommitted(s + "echox")
        assertEquals(ImeInputAction.WriteText("x"), cont.action)
        assertEquals("隐藏字段要保留前文给英文联想", s + "echox", cont.fieldText)
        // 显式重置后字段清空，下一个词从头写入
        val fresh = tracker.reset()
        assertTrue("重置时轮换哨兵", fresh != s)
        assertEquals(ImeInputAction.WriteText("y"), tracker.onCommitted(fresh + "y").action)
    }

    @Test
    fun imeTrackerKeepsRepeatedCharsAcrossCommits() {
        val tracker = TerminalImeInputTracker()
        val s = tracker.currentSentinel
        assertEquals(ImeInputAction.WriteText("0"), tracker.onCommitted(s + "0").action)
        // 字段未变化时同一次回调重复不应再次发送
        assertEquals(ImeInputAction.None, tracker.onCommitted(s + "0").action)
        // 字段保留缓冲后再敲一个 0：只发送新增的那个 0
        assertEquals(ImeInputAction.WriteText("0"), tracker.onCommitted(s + "00").action)
        // 重置后再敲 0 也必须发送
        val fresh = tracker.reset()
        assertEquals(ImeInputAction.WriteText("0"), tracker.onCommitted(fresh + "0").action)
    }

    @Test
    fun imeTrackerHandlesSentinelBackspaceAndStaleDeletion() {
        val tracker = TerminalImeInputTracker()
        val s = tracker.currentSentinel
        assertEquals(ImeInputAction.WriteText("abc"), tracker.onCommitted(s + "abc").action)
        // 缓冲没清时退格：字段依次变为 ab、a
        assertEquals(ImeInputAction.DeleteBack(1), tracker.onCommitted(s + "ab").action)
        assertEquals(ImeInputAction.DeleteBack(1), tracker.onCommitted(s + "a").action)
        assertEquals(ImeInputAction.DeleteBack(1), tracker.onCommitted(s).action)
        // 哨兵本身被删：字段清空后再按一次退格
        assertEquals(ImeInputAction.DeleteBack(1), tracker.onCommitted("").action)
        assertEquals(ImeInputAction.None, tracker.onCommitted(s).action)
        // 哨兵恢复后重新输入（即使字符和之前相同也应发送）
        val fresh = tracker.reset()
        assertEquals(ImeInputAction.WriteText("a"), tracker.onCommitted(fresh + "a").action)
    }

    @Test
    fun imeTrackerComposingThenCommitOnlySendsFinalText() {
        val tracker = TerminalImeInputTracker()
        val s = tracker.currentSentinel
        // 组合输入期间不提交，只同步字段哨兵
        tracker.noteComposing(s + "ni")
        val committed = tracker.onCommitted(s + "你")
        assertEquals(ImeInputAction.WriteText("你"), committed.action)
        assertEquals(s + "你", committed.fieldText)
        // 字段保留已提交的“你”，下一段拼音在它后面组合、提交时只发新增汉字
        tracker.noteComposing(s + "你hao")
        assertEquals(ImeInputAction.WriteText("好"), tracker.onCommitted(s + "你好").action)
    }

    @Test
    fun imeTrackerDeleteBackCountsCodePointsNotUtf16Units() {
        val tracker = TerminalImeInputTracker()
        val s = tracker.currentSentinel
        assertEquals(ImeInputAction.WriteText("a😀"), tracker.onCommitted(s + "a😀").action)
        // 删掉 emoji 一次退格即可，不能按 UTF-16 长度退两格把 a 也删掉
        assertEquals(ImeInputAction.DeleteBack(1), tracker.onCommitted(s + "a").action)
        assertEquals(ImeInputAction.None, tracker.onCommitted(s + "a").action)
        // 哨兵也被清空时同样按剩余码点数计
        val t2 = TerminalImeInputTracker()
        val s2 = t2.currentSentinel
        t2.onCommitted(s2 + "x😀")
        assertEquals(ImeInputAction.DeleteBack(2), t2.onCommitted("").action)
    }

    @Test
    fun imeTrackerSupportsEnglishSuggestionReplacementAndNewlineReset() {
        val tracker = TerminalImeInputTracker()
        val s = tracker.currentSentinel
        assertEquals(ImeInputAction.WriteText("t"), tracker.onCommitted(s + "t").action)
        assertEquals(ImeInputAction.WriteText("e"), tracker.onCommitted(s + "te").action)
        assertEquals(ImeInputAction.WriteText("h"), tracker.onCommitted(s + "teh").action)
        // 输入法点候选把 teh 改成 the：只退掉旧后缀 eh、写入 he
        assertEquals(
            ImeInputAction.ReplaceSuffix(2, "he"),
            tracker.onCommitted(s + "the").action,
        )
        // 联想加空格：纯追加
        assertEquals(ImeInputAction.WriteText(" "), tracker.onCommitted(s + "the ").action)
        // 换行后自动清空字段上下文并轮换哨兵
        val nl = tracker.onCommitted(s + "the \n")
        assertEquals(ImeInputAction.WriteText("\n"), nl.action)
        assertTrue(nl.nextSentinel != s)
        assertEquals(nl.nextSentinel, nl.fieldText)
        // 新行从空上下文开始，不会把上一行旧词当成前缀
        assertEquals(ImeInputAction.WriteText("p"), tracker.onCommitted(nl.nextSentinel + "p").action)
    }
}