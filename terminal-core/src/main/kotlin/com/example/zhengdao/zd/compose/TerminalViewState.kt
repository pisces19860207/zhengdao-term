// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

import android.content.ClipboardManager
import android.content.Context
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import com.example.zhengdao.terminal.KnowledgeBaseHints
import com.example.zhengdao.terminal.SessionManager
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.example.zhengdao.zd.terminal.TerminalEmulator
import com.example.zhengdao.zd.terminal.TerminalSession
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

private val LINE_CHANGING_SEQUENCES = setOf("\u001b", "\u001b[A", "\u001b[B")

/**
 * Compose 终端视图的状态持有者（证道第一方代码）。
 *
 * 职责覆盖旧版视图层的核心语义（尺寸换算、滚动跟随、输入、选区、光标闪烁与重绘）：
 * - 会话绑定与尺寸同步（视口像素 → 行列 → `TerminalSession.updateSize`）；
 * - 输出到达时的滚动/选区跟随（`onScreenUpdated` 的 scroll counter 逻辑）；
 * - 输入（输入法文本、码点、特殊键、快捷键条）、鼠标上报；
 * - 选区生命周期（长按选词、拖拽扩展、手柄调整、复制）；
 * - Compose 重绘触发（[frameVersion] 与 [topRow]/[selection] 等 State）。
 *
 * 所有方法都必须在主线程调用（与 `TerminalEmulator`/`TerminalSession` 的线程约束一致）。
 */
@Stable
class TerminalViewState(
    context: Context,
    textSizePx: Int = defaultTextSizePx(context),
    typeface: Typeface = defaultTypeface(),
    lineHeightMultiplier: Float = 1f,
) {
    private val appContext: Context = context.applicationContext
    private val mainHandler = Handler(Looper.getMainLooper())

    var metrics: TerminalMetrics by mutableStateOf(
        TerminalMetrics(textSizePx, typeface, lineHeightMultiplier),
    )
        private set

    private var painter: TerminalTextPainter = TerminalTextPainter(metrics)

    /** 当前度量对应的绘制器（度量变化时同步重建）。 */
    val textPainter: TerminalTextPainter
        get() = painter

    var session: TerminalSession? by mutableStateOf(null)
        private set

    var emulator: TerminalEmulator? by mutableStateOf(null)
        private set

    /** 当前会话标题（OSC 0/2）；由输出回调刷新，供宿主顶栏直接作为 Compose State 读取。 */
    var title: String? by mutableStateOf(null)
        private set

    private var appliedCellWidthPx: Int = -1
    private var appliedCellHeightPx: Int = -1

    /** 顶部可见外部行号（0 = 贴底，负数 = 回看回滚区）。 */
    var topRow: Int by mutableIntStateOf(0)
        private set

    /** 重绘版本号：任何影响画面的变化都会自增，Compose 绘制阶段读它触发重绘。 */
    var frameVersion: Long by mutableLongStateOf(0L)
        private set

    var selection: ComposeSelection? by mutableStateOf(null)
        private set

    var viewportWidthPx: Int by mutableIntStateOf(0)
        private set

    var viewportHeightPx: Int by mutableIntStateOf(0)
        private set

    /** 光标闪烁间隔（毫秒；0 = 不闪烁）。 */
    var cursorBlinkRate: Int by mutableIntStateOf(DEFAULT_CURSOR_BLINK_RATE)

    /** 粘滞修饰键（快捷键条 / 硬件键盘共用）。 */
    var stickyCtrl: Boolean by mutableStateOf(false)
    var stickyAlt: Boolean by mutableStateOf(false)
    var stickyShift: Boolean by mutableStateOf(false)

    /** 危险命令回车保护（默认开）：命中高危命令时先暂停发送，由宿主弹窗确认。 */
    var commandGuardEnabled: Boolean by mutableStateOf(true)

    /** 待确认的高危命令（非空 = 宿主应弹确认框）。 */
    var pendingDangerousCommand: String? by mutableStateOf(null)
        private set

    /** 待确认命令的风险提示文案。 */
    var pendingDangerousReason: String? by mutableStateOf(null)
        private set

    private val inputLine = StringBuilder()
    /** 输入前捕获的当前提示符（含提示符后的空格）；用于从屏幕提取真实命令行。 */
    private var linePrompt: String? = null
    private var pendingDangerousSuffix: String = ""

    /** 确认执行待确认的高危命令（补发当初被拦下的回车与余下文本）。 */
    fun confirmDangerousCommand() {
        val activeSession = session ?: return
        if (pendingDangerousCommand == null) return
        val suffix = pendingDangerousSuffix
        pendingDangerousCommand = null
        pendingDangerousReason = null
        pendingDangerousSuffix = ""
        inputLine.setLength(0)
        linePrompt = null
        if (suffix.isNotEmpty()) {
            commitText(suffix)
        } else {
            activeSession.writeCodePoint(false, '\r'.code)
        }
        bump()
    }

    /** 取消待确认的高危命令：发 Ctrl-U 清掉 shell 行缓冲。 */
    fun cancelDangerousCommand() {
        if (pendingDangerousCommand == null) return
        pendingDangerousCommand = null
        pendingDangerousReason = null
        pendingDangerousSuffix = ""
        inputLine.setLength(0)
        linePrompt = null
        writeRawSequence("\u0015")
    }

    /** 从终端屏幕提取提示符后的当前命令行；屏幕不可用时退回本地缓冲。 */
    private fun currentCommandLine(): String {
        val em = emulator
        if (em != null) {
            val rows = ArrayList<String>(em.mRows)
            for (r in 0 until em.mRows) {
                val snap = em.screen.getRowSnapshot(r)
                rows.add(String(snap.mText, 0, snap.spaceUsed.coerceAtMost(snap.mText.size)))
            }
            // 优先用 OSC 133 B 标记捕获的真实提示符；没有 shell 集成（或提示符不匹配，
            // 如嵌套 shell）时回退到首次输入前的猜测。
            val prompts = listOfNotNull(session?.semanticPrompt, linePrompt).distinct()
            for (prompt in prompts) {
                TerminalCommandLine.extract(rows, em.cursorRow, prompt)?.let { return it }
            }
        }
        return inputLine.toString().trim()
    }

    /**
     * 在用户第一次输入前记下提示符前缀（光标左侧文本）。之后 shell 的 readline
     * 补全/方向键编辑只改屏幕，不再依赖 App 侧 `inputLine` 猜测。
     */
    private fun capturePromptIfNeeded() {
        if (linePrompt != null) return
        val em = emulator ?: return
        if (em.isAlternateBufferActive) return
        val row = em.cursorRow
        val col = em.cursorCol
        if (row !in 0 until em.mRows || col <= 0) return
        val snap = em.screen.getRowSnapshot(row)
        val end = snap.findStartOfColumn(col).coerceIn(0, snap.spaceUsed)
        if (end <= 0) return
        val prefix = String(snap.mText, 0, end)
        if (prefix.isNotBlank()) linePrompt = prefix
    }

    /** 回车保护检查：返回 true 表示已拦下并进入待确认状态。 */
    private fun guardEnter(): Boolean {
        val line = if (commandGuardEnabled) currentCommandLine().trim() else ""
        linePrompt = null
        inputLine.setLength(0)
        if (!commandGuardEnabled || line.isEmpty()) return false
        val risk = com.example.zhengdao.terminal.WorkbenchNative.commandRisk(line)
        val msg = com.example.zhengdao.terminal.WorkbenchNative.riskMessage(risk) ?: return false
        pendingDangerousCommand = line
        pendingDangerousReason = msg
        pendingDangerousSuffix = ""
        return true
    }

    /** 每次用户输入自增，交由组合项重置光标闪烁相位。 */
    var inputTick: Int by mutableIntStateOf(0)
        private set

    /** 非输入法通道（快捷键条/硬件键）发生输入时递增，供 Compose 视图重置隐藏输入框上下文。 */
    var externalImeResetEpoch: Int by mutableIntStateOf(0)
        private set

    /** 回调：仿真器重建（首次 spawn / 尺寸变化）后通知宿主。 */
    var onEmulatorSet: (() -> Unit)? = null

    /** 回调：选区是否处于激活态发生变化。 */
    var onSelectionChanged: ((Boolean) -> Unit)? = null

    /** 回调：已复制文本（宿主弹提示）。 */
    var onCopied: ((String) -> Unit)? = null

    /** 回调：需要提示用户（如剪贴板为空）。 */
    var onNotice: ((String) -> Unit)? = null

    /** 回调：点击命中了 OSC 8 链接；返回 true 表示宿主已处理。 */
    var onOpenLink: ((String) -> Boolean)? = null

    // ── 会话与尺寸 ──

    /** 绑定会话；尺寸已知时立刻按当前度量算行列并驱动 `updateSize`。 */
    fun attachSession(newSession: TerminalSession) {
        if (session === newSession) return
        clearSelectionInternal()
        topRow = 0
        emulator = null
        title = null
        appliedCellWidthPx = -1
        appliedCellHeightPx = -1
        session = newSession
        linePrompt = null
        inputLine.setLength(0)
        applyResize()
        title = emulator?.title ?: newSession.emulator?.title
        bump()
    }

    fun onViewportSize(widthPx: Int, heightPx: Int) {
        if (widthPx == viewportWidthPx && heightPx == viewportHeightPx) return
        viewportWidthPx = widthPx
        viewportHeightPx = heightPx
        applyResize()
        bump()
    }

    /** 更新字号 / 字体 / 行高倍率并重新计算行列（与设置页共用口径）。 */
    fun updateMetrics(textSizePx: Int, typeface: Typeface, lineHeightMultiplier: Float) {
        val next = TerminalMetrics(textSizePx, typeface, lineHeightMultiplier)
        if (next.cellWidth == metrics.cellWidth &&
            next.lineSpacing == metrics.lineSpacing &&
            next.textSizePx == metrics.textSizePx &&
            next.typeface == metrics.typeface
        ) {
            return
        }
        metrics = next
        painter = TerminalTextPainter(next)
        applyResize()
        bump()
    }

    private fun applyResize() {
        val activeSession = session ?: return
        val width = viewportWidthPx
        val height = viewportHeightPx
        if (width <= 0 || height <= 0) return
        val columns = metrics.columnsFor(width)
        val rows = metrics.rowsFor(height)
        val cellWidthPx = metrics.cellWidth.toInt()
        val cellHeightPx = metrics.lineSpacing
        val current = emulator
        if (current != null && current.mColumns == columns && current.mRows == rows &&
            appliedCellWidthPx == cellWidthPx && appliedCellHeightPx == cellHeightPx
        ) return

        activeSession.updateSize(columns, rows, cellWidthPx, cellHeightPx)
        appliedCellWidthPx = cellWidthPx
        appliedCellHeightPx = cellHeightPx
        val nextEmulator = activeSession.emulator
        emulator = nextEmulator
        title = nextEmulator?.title
        onEmulatorSet?.invoke()

        var restoredTopRow = 0
        if (nextEmulator != null) {
            val history = nextEmulator.screen.activeTranscriptRows
            restoredTopRow = nextEmulator.getTopRow().coerceIn(-history, 0)
        }
        updateTopRow(restoredTopRow)
        clearSelectionInternal()
    }

    // ── 输出回调与滚动 ──

    /** 会话输出到达：处理回滚跟随与选区/自动滚动锁定（语义对齐旧 `TerminalView.onScreenUpdated`）。 */
    fun onScreenUpdated(skipScrollingIn: Boolean = false) {
        val em = emulator ?: return
        title = em.title
        var skipScrolling = skipScrollingIn
        val rowsInHistory = em.screen.activeTranscriptRows
        if (topRow < -rowsInHistory) updateTopRow(-rowsInHistory)

        if (selection != null || em.isAutoScrollDisabled) {
            val rowShift = em.getScrollCounter()
            if (-topRow + rowShift > rowsInHistory) {
                if (selection != null) clearSelectionInternal()
                if (em.isAutoScrollDisabled) {
                    updateTopRow(-rowsInHistory)
                    skipScrolling = true
                }
            } else {
                skipScrolling = true
                updateTopRow(topRow - rowShift)
                if (rowShift != 0) {
                    selection = selection?.shiftRows(rowShift)
                }
            }
        }

        if (!skipScrolling && topRow != 0) updateTopRow(0)
        em.clearScrollCounter()
        bump()
    }

    fun updateTopRow(row: Int) {
        topRow = row
        emulator?.setTopRow(row)
        bump()
    }

    /**
     * 按行滚动（手指拖动 / 惯性滚动 / 滚轮）：每行按当前模式走鼠标滚轮、备用屏方向键或回滚区。
     */
    fun scrollRows(rowsDown: Int, pointerColumn: Int = 0, pointerRow: Int = 0) {
        if (rowsDown == 0) return
        val up = rowsDown < 0
        val amount = abs(rowsDown)
        var sent = 0
        for (i in 0 until amount) {
            val em = emulator ?: return
            if (em.isMouseTrackingActive) {
                val col = pointerColumn.coerceIn(0, em.mColumns - 1)
                val row = pointerRow.coerceIn(0, em.mRows - 1)
                em.sendMouseEvent(
                    if (up) TerminalEmulator.MOUSE_WHEELUP_BUTTON else TerminalEmulator.MOUSE_WHEELDOWN_BUTTON,
                    col, row, true,
                )
            } else if (em.isAlternateBufferActive) {
                handleSpecialKey(if (up) KeyEvent.KEYCODE_DPAD_UP else KeyEvent.KEYCODE_DPAD_DOWN)
            } else {
                val history = em.screen.activeTranscriptRows
                updateTopRow(min(0, max(-history, topRow + if (up) -1 else 1)))
            }
            sent++
        }
        if (sent > 0) bump()
    }

    // ── 输入 ──

    /** 发送单个码点（软键盘 / 快捷键条 / 硬件组合键共用）。 */
    fun sendCodePoint(
        codePoint: Int,
        controlDownFromEvent: Boolean = false,
        altDownFromEvent: Boolean = false,
    ) {
        val activeSession = session ?: return
        emulator?.setCursorBlinkState(true)
        inputTick++

        val controlDown = controlDownFromEvent || stickyCtrl
        val altDown = altDownFromEvent || stickyAlt
        if (stickyCtrl) stickyCtrl = false
        if (stickyAlt) stickyAlt = false

        if (!controlDown && !altDown) {
            when (codePoint) {
                '\r'.code, '\n'.code -> if (guardEnter()) {
                    bump()
                    return
                }
                0x7f, 0x08 -> if (inputLine.isNotEmpty()) inputLine.setLength(inputLine.length - 1)
                0x03 -> inputLine.setLength(0)
                else -> if (codePoint >= 0x20) {
                    capturePromptIfNeeded()
                    inputLine.appendCodePoint(codePoint)
                }
            }
        } else if (controlDown && codePoint == 0x03) {
            inputLine.setLength(0)
        }

        val resolved = TerminalInputRules.resolve(codePoint, controlDown, altDown)
        if (resolved.codePoint > -1) {
            if (!controlDown && KnowledgeBaseHints.onUserCodePoint(appContext, codePoint, ctrlDown = false) { payload ->
                    writeToSession(activeSession, payload)
                }) return
            activeSession.writeCodePoint(resolved.prependEscape, resolved.codePoint)
        }
        bump()
    }

    /** 输入法提交的一段文本（逐码点按软键盘/Ctrl/Alt 规则写入）。 */
    fun commitText(text: String) {
        if (text.isEmpty()) return
        val activeSession = session ?: return
        emulator?.setCursorBlinkState(true)
        inputTick++

        val shift = stickyShift
        if (stickyShift) stickyShift = false
        if (inputLine.isEmpty()) capturePromptIfNeeded()
        val cps = TerminalInputRules.codePointsOf(text)
        for (index in cps.indices) {
            val rawCodePoint = cps[index]
            val transformed = TerminalInputRules.transformCommittedCodePoint(rawCodePoint, shift)
            val controlDown = transformed.controlHeld || stickyCtrl
            val altDown = stickyAlt
            if (stickyCtrl) stickyCtrl = false
            if (stickyAlt) stickyAlt = false

            if (!controlDown && !altDown) {
                if (transformed.codePoint == '\r'.code || transformed.codePoint == '\n'.code) {
                    val rest = if (index + 1 < cps.size) {
                        val sb = StringBuilder()
                        for (j in index + 1 until cps.size) sb.appendCodePoint(cps[j])
                        sb.toString()
                    } else ""
                    if (guardEnter()) {
                        pendingDangerousSuffix = rest
                        bump()
                        return
                    }
                } else if (transformed.codePoint == 0x7f || transformed.codePoint == 0x08) {
                    if (inputLine.isNotEmpty()) inputLine.setLength(inputLine.length - 1)
                } else if (transformed.codePoint == 0x03) {
                    inputLine.setLength(0)
                } else if (transformed.codePoint >= 0x20) {
                    inputLine.appendCodePoint(transformed.codePoint)
                }
            } else if (controlDown && transformed.codePoint == 0x03) {
                inputLine.setLength(0)
            }

            val resolved = TerminalInputRules.resolve(transformed.codePoint, controlDown, altDown)
            if (resolved.codePoint > -1) {
                if (!controlDown && KnowledgeBaseHints.onUserCodePoint(appContext, transformed.codePoint, ctrlDown = false) { payload ->
                        writeToSession(activeSession, payload)
                    }) return
                activeSession.writeCodePoint(resolved.prependEscape, resolved.codePoint)
            }
        }
        bump()
    }

    /** 输入法退格：发送 DEL(0x7f)。 */
    fun sendDeleteBack() = sendCodePoint(0x7f)

    /** 快捷键条：单字符走码点通道（应用粘滞修饰），多字节转义序列直接写 pty。 */
    fun sendKeyBarInput(sequence: String) {
        if (sequence.isEmpty()) return
        externalImeResetEpoch++
        if (sequence.length == 1) {
            sendCodePoint(sequence[0].code)
            if (stickyShift) stickyShift = false
        } else {
            if (sequence in LINE_CHANGING_SEQUENCES) {
                KnowledgeBaseHints.clearLine()
                inputLine.setLength(0)
            }
            if ((sequence == "\r" || sequence == "\n") && guardEnter()) {
                bump()
                return
            }
            if (sequence == "\u0003") inputLine.setLength(0)
            writeRawSequence(sequence)
        }
    }

    /**
     * 快捷键条特殊键：按当前 DECCKM/DECKPAM 与粘滞 Ctrl/Shift/Alt 生成序列；
     * 修饰键随本次按键一起消费，不再泄漏到下一个字符。
     */
    fun sendKeyBarSpecialKey(keyCode: Int) {
        externalImeResetEpoch++
        val em = emulator
        val sequence = TerminalKeyMap.keyBarSequenceFor(
            keyCode,
            ctrl = stickyCtrl,
            shift = stickyShift,
            alt = stickyAlt,
            cursorAppMode = em?.isCursorKeysApplicationMode ?: false,
            keypadAppMode = em?.isKeypadApplicationMode ?: false,
        )
        stickyCtrl = false
        stickyAlt = false
        stickyShift = false
        if (sequence == null) return
        clearLineForSpecialKey(keyCode)
        if (sequence.length == 1) {
            sendCodePoint(sequence[0].code)
        } else {
            writeRawSequence(sequence)
        }
    }

    /** 「^C」中断键：独立直发 ETX，不经过粘滞修饰。 */
    fun sendInterrupt() {
        KnowledgeBaseHints.clearLine()
        inputLine.setLength(0)
        linePrompt = null
        writeRawSequence("\u0003")
    }

    /** 资料库线索的 pty 出口：优先当前会话，失败只落日志。 */
    private fun writeToSession(session: TerminalSession?, payload: String) {
        mainHandler.post {
            runCatching {
                val s = SessionManager.session ?: session
                if (s != null) {
                    val bytes = payload.toByteArray(Charsets.UTF_8)
                    s.write(bytes, 0, bytes.size)
                } else {
                    SessionManager.write(payload)
                }
            }.onFailure { android.util.Log.w("ZdKnowledge", "线索写入终端失败: ${it.message}") }
        }
    }

    private fun writeRawSequence(sequence: String) {
        val activeSession = session ?: return
        emulator?.setCursorBlinkState(true)
        inputTick++
        runCatching {
            val bytes = sequence.toByteArray(Charsets.UTF_8)
            activeSession.write(bytes, 0, bytes.size)
        }.onFailure { onNotice?.invoke(it.message ?: "发送失败") }
        bump()
    }

    /** 改行/编辑语义的特殊键：清掉资料库线索；高危命令则从屏幕重新取当前命令行。 */
    private fun clearLineForSpecialKey(keyCode: Int) {
        when (keyCode) {
            KeyEvent.KEYCODE_ESCAPE,
            KeyEvent.KEYCODE_DPAD_UP,
            KeyEvent.KEYCODE_DPAD_DOWN -> {
                KnowledgeBaseHints.clearLine()
                inputLine.setLength(0)
            }
            KeyEvent.KEYCODE_DPAD_LEFT,
            KeyEvent.KEYCODE_DPAD_RIGHT,
            KeyEvent.KEYCODE_MOVE_HOME,
            KeyEvent.KEYCODE_MOVE_END,
            KeyEvent.KEYCODE_FORWARD_DEL,
            KeyEvent.KEYCODE_TAB,
            KeyEvent.KEYCODE_PAGE_UP,
            KeyEvent.KEYCODE_PAGE_DOWN -> KnowledgeBaseHints.clearLine()
        }
    }

    /** 发送特殊键的 xterm 转义序列（方向键/Home/End/PGUP/PGDN/Tab/Esc/功能键）。 */
    fun handleSpecialKey(keyCode: Int, metaState: Int = 0): Boolean {
        val em = emulator ?: return false
        val sequence = TerminalKeyMap.sequenceFor(
            keyCode, metaState,
            em.isCursorKeysApplicationMode, em.isKeypadApplicationMode,
        ) ?: return false
        clearLineForSpecialKey(keyCode)
        writeRawSequence(sequence)
        return true
    }

    /**
     * 硬件键盘按下事件：特殊键直接消费；带 Ctrl/Alt/Meta 的组合键在此换算发送；
     * 无修饰键的可打印字符也在这里直接发送并消费（不经过隐藏文本字段，避免连续快速按键时
     * 受控 TextFieldValue 尚未重组导致的旧缓冲重复/丢字）；仅非文本键返回 false 交给系统。
     */
    fun handleHardwareKeyDown(keyCode: Int, metaState: Int, unicodeChar: Int): Boolean {
        val handled = handleHardwareKeyDownInner(keyCode, metaState, unicodeChar)
        if (handled) externalImeResetEpoch++
        return handled
    }

    private fun handleHardwareKeyDownInner(keyCode: Int, metaState: Int, unicodeChar: Int): Boolean {
        if (emulator == null) return false
        // 硬件回车/退格单独喂行缓冲：回车仍受粘滞 Ctrl 守卫，退格不受影响。
        if (keyCode == KeyEvent.KEYCODE_ENTER || keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER) {
            if (!stickyCtrl && guardEnter()) {
                bump()
                return true
            }
            if (!stickyCtrl && KnowledgeBaseHints.onUserCodePoint(
                    appContext, '\r'.code, ctrlDown = false
                ) { payload -> writeToSession(session, payload) }
            ) return true
        }
        if (keyCode == KeyEvent.KEYCODE_DEL || keyCode == KeyEvent.KEYCODE_FORWARD_DEL) {
            KnowledgeBaseHints.onUserBackspace()
        }
        if (TerminalKeyMap.isSpecialKey(keyCode)) {
            return handleSpecialKey(keyCode, metaState)
        }
        val ctrl = (metaState and KeyEvent.META_CTRL_ON) != 0
        val alt = (metaState and KeyEvent.META_ALT_ON) != 0
        val meta = (metaState and KeyEvent.META_META_ON) != 0
        if (!ctrl && !alt && !meta) {
            if (unicodeChar > 0 && !Character.isISOControl(unicodeChar)) {
                commitText(String(Character.toChars(unicodeChar)))
                return true
            }
            return false
        }
        val shift = (metaState and KeyEvent.META_SHIFT_ON) != 0
        var codePoint = unicodeChar
        if (keyCode in KeyEvent.KEYCODE_A..KeyEvent.KEYCODE_Z) {
            codePoint = 'a'.code + (keyCode - KeyEvent.KEYCODE_A)
            if (shift) codePoint = Character.toUpperCase(codePoint)
        }
        if (codePoint <= 0) return false
        sendCodePoint(codePoint, controlDownFromEvent = ctrl, altDownFromEvent = alt)
        return true
    }

    // ── 鼠标上报 ──

    fun sendMouseLeftClick(column: Int, row: Int) {
        val em = emulator ?: return
        val col = column.coerceIn(0, em.mColumns - 1)
        val r = row.coerceIn(0, em.mRows - 1)
        em.sendMouseEvent(TerminalEmulator.MOUSE_LEFT_BUTTON, col, r, true)
        em.sendMouseEvent(TerminalEmulator.MOUSE_LEFT_BUTTON, col, r, false)
    }

    fun sendMouseLeftButton(column: Int, row: Int, pressed: Boolean) {
        val em = emulator ?: return
        val col = column.coerceIn(0, em.mColumns - 1)
        val r = row.coerceIn(0, em.mRows - 1)
        em.sendMouseEvent(TerminalEmulator.MOUSE_LEFT_BUTTON, col, r, pressed)
    }

    fun sendMouseDrag(column: Int, row: Int) {
        val em = emulator ?: return
        val col = column.coerceIn(0, em.mColumns - 1)
        val r = row.coerceIn(0, em.mRows - 1)
        em.sendMouseEvent(TerminalEmulator.MOUSE_LEFT_BUTTON_MOVED, col, r, true)
    }

    // ── 选区与剪贴板 ──

    fun isSelectingText(): Boolean = selection != null

    /** 长按选词：选中按压位置的连续非空白词（空白处退化为单格）。 */
    fun startSelectionAt(screenColumn: Int, viewportRow: Int) {
        val em = emulator ?: return
        val col = screenColumn.coerceIn(0, em.mColumns - 1)
        val externalRow = topRow + viewportRow
        val snapshot = em.screen.getRowSnapshot(externalRow)
        val range = TerminalCellOps.wordRangeAt(
            snapshot.mText, snapshot.spaceUsed, col, em.mColumns,
        )
        selection = ComposeSelection(externalRow, range.first, externalRow, range.last)
        notifySelectionChanged(true)
        bump()
    }

    /** 拖拽扩展选区：焦点移到手指所在格（列闭区间，含端点）。 */
    fun extendSelectionTo(screenColumn: Int, viewportRow: Int) {
        val em = emulator ?: return
        val current = selection ?: return
        val row = (topRow + viewportRow).coerceIn(-em.screen.activeTranscriptRows, em.mRows - 1)
        val col = screenColumn.coerceIn(0, em.mColumns - 1)
        selection = ComposeSelection(current.anchorRow, current.anchorColumn, row, col)
        bump()
    }

    /** 拖拽选区手柄：调整起点或终点。 */
    fun dragSelectionEndpoint(isStart: Boolean, screenColumn: Int, viewportRow: Int) {
        val em = emulator ?: return
        val current = selection ?: return
        val bounds = current.bounds()
        val row = (topRow + viewportRow).coerceIn(-em.screen.activeTranscriptRows, em.mRows - 1)
        val col = screenColumn.coerceIn(0, em.mColumns - 1)
        selection = if (isStart) {
            ComposeSelection(row, col, bounds.y2, bounds.x2)
        } else {
            ComposeSelection(bounds.y1, bounds.x1, row, col)
        }
        bump()
    }

    fun clearSelection() {
        if (selection != null) {
            clearSelectionInternal()
            bump()
        }
    }

    private fun clearSelectionInternal() {
        if (selection != null) {
            selection = null
            notifySelectionChanged(false)
        }
    }

    private fun notifySelectionChanged(selecting: Boolean) {
        onSelectionChanged?.invoke(selecting)
    }

    fun selectedText(): String? {
        val bounds = selection?.bounds() ?: return null
        val em = emulator ?: return null
        return em.screen.getSelectedText(bounds.x1, bounds.y1, bounds.x2, bounds.y2)
    }

    /** 复制当前选区到系统剪贴板；无选区/空选区返回 false。 */
    fun copySelection(): Boolean {
        val text = selectedText()
        if (text.isNullOrEmpty()) return false
        val clipboard = appContext.getSystemService(ClipboardManager::class.java)
        clipboard?.setPrimaryClip(android.content.ClipData.newPlainText("zhengdao-term", text))
        onCopied?.invoke(text)
        return true
    }

    /** 读系统剪贴板文本（粘贴入口用）。 */
    fun readClipboardText(): String {
        val clipboard = appContext.getSystemService(ClipboardManager::class.java) ?: return ""
        return clipboard.primaryClip?.getItemAt(0)?.coerceToText(appContext)?.toString().orEmpty()
    }

    /** 当前可见区顶部的外部行号（顶部整屏复制用）。 */
    /** 回滚缓冲全文（用于检索）。 */
    fun transcriptText(): String = emulator?.screen?.getTranscriptText().orEmpty()

    fun visibleTopRow(): Int = topRow

    /** 当前可见区文本（无障碍/整屏复制口径）。 */
    fun visibleText(): String {
        val em = emulator ?: return ""
        return em.screen.getSelectedText(0, topRow, em.mColumns, topRow + em.mRows)
    }

    /** 点按位置的 OSC 8 链接（列相对屏幕、行相对视口，均 0 起）。 */
    fun linkAt(screenColumn: Int, viewportRow: Int): String? {
        val em = emulator ?: return null
        return em.screen.getLinkAt(topRow + viewportRow, screenColumn)
    }

    /** 标题（OSC 0/2 更新）。 */
    fun title(): String? = emulator?.title

    fun bump() {
        frameVersion++
    }

    companion object {
        const val DEFAULT_CURSOR_BLINK_RATE = 600

        @JvmStatic
        fun defaultTextSizePx(context: Context): Int {
            val density = context.resources.displayMetrics.density
            return (12 * density).toInt().coerceAtLeast(1)
        }

        @JvmStatic
        fun defaultTypeface(): Typeface = Typeface.MONOSPACE
    }
}
