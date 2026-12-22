// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.zd.compose

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import android.view.ViewConfiguration
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.math.abs
import kotlin.math.hypot

/**
 * 自研 Compose 终端视图（视图层重写第一版）。
 *
 * - 绘制：`Canvas` + [TerminalTextPainter]（原生画布后端，零 View 依赖）；
 * - 输入法：隐藏的 [BasicTextField] + 哨兵字符收集 IME 提交（组合输入期间不发送，提交后整段进终端）；
 * - 硬件键盘：`onPreviewKeyEvent` 拦截特殊键与 Ctrl/Alt 组合，其余可打印字符由文本字段路径提交；
 * - 手势：单指拖动回滚（备用屏/鼠标模式转方向键/滚轮）、惯性滚动、长按选词并拖拽扩展、拖手柄调整、
 *   点击展开软键盘（命中 OSC 8 链接时交给 [TerminalViewState.onOpenLink]）、滚轮事件；
 * - 光标闪烁由 `LaunchedEffect` 定时切换并触发重绘。
 *
 * 该可组合项只画在宿主给它的区域里；留白/顶栏/快捷键条由宿主页面（:app）负责。
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun TerminalView(
    state: TerminalViewState,
    modifier: Modifier = Modifier,
    copyLabel: String = "复制",
    pasteLabel: String = "粘贴",
    cancelLabel: String = "取消",
    onPasteRequest: (() -> Unit)? = null,
    onZoom: ((Float) -> Float)? = null,
    onFocused: (() -> Unit)? = null,
    transparentBackground: Boolean = false,
) {
    val context = LocalContext.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val haptic = LocalHapticFeedback.current
    val coroutineScope = rememberCoroutineScope()
    val imeFocusRequester = remember { FocusRequester() }
    val currentOnZoom by rememberUpdatedState(onZoom)
    val currentOnFocused by rememberUpdatedState(onFocused)
    val minFlingVelocity = remember(context) {
        ViewConfiguration.get(context).scaledMinimumFlingVelocity.toFloat()
    }

    // 隐藏输入法字段：保留最近提交文本（前缀 1–3 个零宽哨兵，见 TerminalImeInputTracker），
    // 让英文键盘能看到当前词/前文做联想与纠错；提交后按 diff 只发送增量或整词替换。
    val imeTracker = remember { TerminalImeInputTracker() }
    var imeValue by remember {
        mutableStateOf(TextFieldValue(imeTracker.currentSentinel, TextRange(imeTracker.currentSentinel.length)))
    }
    fun resetImeField() {
        val fresh = imeTracker.reset()
        imeValue = TextFieldValue(fresh, TextRange(fresh.length))
    }
    val externalImeReset = state.externalImeResetEpoch
    LaunchedEffect(externalImeReset) {
        if (externalImeReset != 0) resetImeField()
    }

    // 光标闪烁：每次输入重置相位；速率 <= 0 表示常亮不闪。
    val emulator = state.emulator
    val blinkRate = state.cursorBlinkRate
    val inputTick = state.inputTick
    LaunchedEffect(emulator, blinkRate, inputTick) {
        val em = emulator ?: return@LaunchedEffect
        em.setCursorBlinkState(true)
        if (blinkRate <= 0) {
            em.setCursorBlinkingEnabled(false)
            state.bump()
            return@LaunchedEffect
        }
        em.setCursorBlinkingEnabled(true)
        state.bump()
        var visible = true
        while (true) {
            delay(blinkRate.toLong())
            visible = !visible
            em.setCursorBlinkState(visible)
            state.bump()
        }
    }

    Box(
        modifier = modifier
            .then(if (transparentBackground) Modifier else Modifier.background(Color.Black))
            .clipToBounds()
            .onSizeChanged { state.onViewportSize(it.width, it.height) }
            .onPreviewKeyEvent { event ->
                if (event.type == KeyEventType.KeyDown) {
                    val native = event.nativeKeyEvent
                    state.handleHardwareKeyDown(native.keyCode, native.metaState, native.unicodeChar)
                } else {
                    false
                }
            }
            .pointerInput(state) {
                // 专用滚轮循环：纯 Scroll 事件没有按下动作，放进 awaitEachGesture 里永远收不到。
                awaitPointerEventScope {
                    while (true) {
                        val event = awaitPointerEvent()
                        if (event.type != PointerEventType.Scroll) continue
                        val change = event.changes.firstOrNull() ?: continue
                        val scrollY = change.scrollDelta.y
                        if (scrollY != 0f) {
                            val em = state.emulator
                            val cols = em?.mColumns ?: 1
                            val rows = em?.mRows ?: 1
                            val col = TerminalMetrics.columnForX(
                                change.position.x, state.metrics.cellWidth.coerceAtLeast(1f),
                            ).coerceIn(0, cols - 1)
                            val row = TerminalMetrics.rowForY(
                                change.position.y, state.metrics.lineSpacing,
                            ).coerceIn(0, rows - 1)
                            state.scrollRows(if (scrollY > 0f) 3 else -3, col, row)
                        }
                        change.consume()
                    }
                }
            }
            .pointerInput(state) {
                val minHandleRadiusPx = 24.dp.toPx()
                val longPressTimeout = viewConfiguration.longPressTimeoutMillis
                val touchSlop = viewConfiguration.touchSlop
                // 跨手势保留累计缩放因子，由宿主回调在切档后返回 1.0 重置（与旧页 mScaleFactor 一致）。
                var zoomAccumulator = 1f

                fun currentCellWidth(): Float = state.metrics.cellWidth.coerceAtLeast(1f)
                fun currentLineSpacing(): Float = state.metrics.lineSpacing.toFloat().coerceAtLeast(1f)
                fun columnAt(x: Float): Int {
                    val em = state.emulator
                    val cols = em?.mColumns ?: 1
                    return TerminalMetrics.columnForX(x, currentCellWidth()).coerceIn(0, cols - 1)
                }
                fun rowAt(y: Float): Int {
                    val em = state.emulator
                    val rows = em?.mRows ?: 1
                    return TerminalMetrics.rowForY(y, state.metrics.lineSpacing).coerceIn(0, rows - 1)
                }
                fun handleHit(position: Offset): Int {
                    val bounds = state.selection?.bounds() ?: return -1
                    val lineSpacing = currentLineSpacing()
                    val cellWidth = currentCellWidth()
                    val top = state.topRow
                    fun point(y: Int, x: Int): Offset = Offset(
                        x * cellWidth,
                        (y - top) * lineSpacing + lineSpacing,
                    )
                    val start = point(bounds.y1, bounds.x1)
                    if (hypot(position.x - start.x, position.y - start.y) <= minHandleRadiusPx) return 0
                    val end = point(bounds.y2, bounds.x2)
                    if (hypot(position.x - end.x, position.y - end.y) <= minHandleRadiusPx) return 1
                    return -1
                }
                fun requestKeyboard() {
                    currentOnFocused?.invoke()
                    runCatching { imeFocusRequester.requestFocus() }
                    keyboardController?.show()
                }

                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    // 选择工具条上的按钮等子组件已经消费的按下事件不再当终端手势处理
                    if (down.isConsumed) return@awaitEachGesture
                    val downPos = down.position
                    val pointerId: PointerId = down.id
                    // 0=未决 1=滚动 2=拖选 3=拖起点手柄 4=拖终点手柄 5=物理鼠标上报 6=双指捏合缩放
                    var mode = 0
                    var lastY = downPos.y
                    var lastTime = down.uptimeMillis
                    var velocityScroll = 0f // 与滚动方向同号：正 = 手指上移 / 内容向更新处滚动
                    var scrollRemainder = 0f
                    var scrolled = false
                    var lastPinchDistance = 0f

                    if (state.isSelectingText()) {
                        val hit = handleHit(downPos)
                        if (hit >= 0) mode = 3 + hit
                    } else if (down.type == PointerType.Mouse && state.emulator?.isMouseTrackingActive == true) {
                        state.sendMouseLeftButton(columnAt(downPos.x), rowAt(downPos.y), true)
                        mode = 5
                    }

                    while (true) {
                        val event: PointerEvent? = if (mode == 0) {
                            withTimeoutOrNull(longPressTimeout) { awaitPointerEvent() }
                        } else {
                            awaitPointerEvent()
                        }
                        if (event == null) {
                            if (mode == 0) {
                                state.startSelectionAt(columnAt(downPos.x), rowAt(downPos.y))
                                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                mode = 2
                            }
                            continue
                        }
                        if (event.type == PointerEventType.Scroll) continue

                        val pressedChanges = event.changes.filter { it.pressed }
                        if (pressedChanges.size >= 2 && state.emulator != null && !state.isSelectingText()) {
                            if (mode != 6) {
                                mode = 6
                                lastPinchDistance = 0f
                                scrollRemainder = 0f
                            }
                            val p0 = pressedChanges[0].position
                            val p1 = pressedChanges[1].position
                            val distance = hypot(p0.x - p1.x, p0.y - p1.y)
                            if (lastPinchDistance > 1f && distance > 1f) {
                                val zoom = distance / lastPinchDistance
                                if (zoom.isFinite() && zoom > 0f && abs(zoom - 1f) > 0.0001f) {
                                    zoomAccumulator *= zoom
                                    zoomAccumulator = currentOnZoom?.invoke(zoomAccumulator) ?: zoomAccumulator
                                }
                            }
                            lastPinchDistance = distance
                            event.changes.forEach { it.consume() }
                            continue
                        }
                        if (mode == 6) {
                            // 捏合结束（至少一指抬起）：吞掉本轮剩余事件，不把残余手指当点击/滚动。
                            event.changes.forEach { it.consume() }
                            break
                        }

                        val change = event.changes.firstOrNull { it.id == pointerId } ?: break

                        val pos = change.position
                        // 与旧 GestureDetector 的 distanceY 同号：手指上移为正
                        val scrollDy = lastY - pos.y
                        val dt = (change.uptimeMillis - lastTime).coerceAtLeast(1L)
                        if (abs(scrollDy) > 0.01f) {
                            velocityScroll = (scrollDy / dt) * 1000f
                        }
                        val distance = hypot(pos.x - downPos.x, pos.y - downPos.y)

                        if (!change.pressed) {
                            if (mode == 5) {
                                if (state.emulator?.isMouseTrackingActive == true) {
                                    state.sendMouseLeftButton(columnAt(pos.x), rowAt(pos.y), false)
                                }
                                break
                            }
                            if (mode == 0 && !scrolled && distance <= touchSlop) {
                                // 单指轻点
                                val em = state.emulator
                                val col = columnAt(downPos.x)
                                val row = rowAt(downPos.y)
                                if (state.isSelectingText()) {
                                    state.clearSelection()
                                } else {
                                    val uri = state.linkAt(col, row)
                                    if (uri != null && state.onOpenLink?.invoke(uri) == true) {
                                        // 链接已由宿主处理
                                    } else {
                                        requestKeyboard()
                                        if (em != null && em.isMouseTrackingActive) {
                                            state.sendMouseLeftClick(col, row)
                                        }
                                    }
                                }
                            }
                            if (mode == 1 && scrolled && abs(velocityScroll) > minFlingVelocity) {
                                val flingCol = columnAt(pos.x)
                                val flingRow = rowAt(pos.y)
                                coroutineScope.launch {
                                    var vy = velocityScroll
                                    var carry = 0f
                                    val spacing = currentLineSpacing()
                                    while (abs(vy) > 120f) {
                                        delay(16L)
                                        vy *= 0.92f
                                        carry += vy * 0.016f
                                        val rows = (carry / spacing).toInt()
                                        if (rows != 0) {
                                            carry -= rows * spacing
                                            state.scrollRows(rows, flingCol, flingRow)
                                        }
                                    }
                                }
                            }
                            break
                        }

                        if (mode == 0) {
                            if (distance > touchSlop) {
                                if (state.isSelectingText()) {
                                    mode = 2
                                    state.extendSelectionTo(columnAt(pos.x), rowAt(pos.y))
                                } else {
                                    mode = 1
                                }
                            } else {
                                lastY = pos.y
                                lastTime = change.uptimeMillis
                                continue
                            }
                        }

                        when (mode) {
                            1 -> {
                                val em = state.emulator ?: break
                                scrollRemainder += scrollDy
                                val spacing = currentLineSpacing()
                                val deltaRows = (scrollRemainder / spacing).toInt()
                                scrollRemainder -= deltaRows * spacing
                                if (deltaRows != 0) {
                                    if (em.isMouseTrackingActive) {
                                        val clamped = deltaRows.coerceIn(-MAX_WHEEL_ROWS, MAX_WHEEL_ROWS)
                                        state.scrollRows(clamped, columnAt(pos.x), rowAt(pos.y))
                                    } else {
                                        state.scrollRows(deltaRows, columnAt(pos.x), rowAt(pos.y))
                                    }
                                    scrolled = true
                                }
                            }
                            2 -> state.extendSelectionTo(columnAt(pos.x), rowAt(pos.y))
                            3 -> state.dragSelectionEndpoint(true, columnAt(pos.x), rowAt(pos.y))
                            4 -> state.dragSelectionEndpoint(false, columnAt(pos.x), rowAt(pos.y))
                            5 -> if (state.emulator?.isMouseTrackingActive == true) {
                                state.sendMouseDrag(columnAt(pos.x), rowAt(pos.y))
                            }
                        }

                        lastY = pos.y
                        lastTime = change.uptimeMillis
                        change.consume()
                    }
                }
            },
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            // 在绘制阶段读取这些 State：任一变化都会让 Canvas 只重绘、不重组整棵界面树。
            val frame = state.frameVersion
            val em = state.emulator
            val topRow = state.topRow
            val selection = state.selection
            if (em == null) {
                if (!transparentBackground) drawRect(Color.Black)
                return@Canvas
            }
            if (frame < 0L) return@Canvas
            val bounds = selection?.bounds()
            drawIntoCanvas { canvas ->
                state.textPainter.draw(
                    canvas = canvas.nativeCanvas,
                    emulator = em,
                    topRow = topRow,
                    selection = bounds,
                    drawBackground = !transparentBackground,
                )
            }
            if (bounds != null) {
                val lineSpacing = state.metrics.lineSpacing.toFloat()
                val cellWidth = state.metrics.cellWidth
                val handleRadius = 7.dp.toPx()
                val handleColor = Color(0xFF5B8DEF)
                val startScreenRow = bounds.y1 - topRow
                if (startScreenRow in 0 until em.mRows) {
                    drawCircle(
                        color = handleColor,
                        radius = handleRadius,
                        center = Offset(bounds.x1 * cellWidth, (startScreenRow + 1) * lineSpacing),
                    )
                }
                val endScreenRow = bounds.y2 - topRow
                if (endScreenRow in 0 until em.mRows) {
                    drawCircle(
                        color = handleColor,
                        radius = handleRadius,
                        center = Offset(bounds.x2 * cellWidth, (endScreenRow + 1) * lineSpacing),
                    )
                }
            }
        }

        BasicTextField(
            value = imeValue,
            onValueChange = { newValue ->
                val composing = newValue.composition
                val raw = newValue.text
                if (composing != null) {
                    val markerCount = imeTracker.leadingMarkerCount(raw)
                    if (markerCount > 0) {
                        imeTracker.noteComposing(raw)
                        imeValue = newValue
                    } else {
                        val prefix = imeTracker.currentSentinel
                        imeValue = TextFieldValue(
                            text = prefix + raw,
                            selection = TextRange(
                                newValue.selection.start + prefix.length,
                                newValue.selection.end + prefix.length,
                            ),
                            composition = TextRange(
                                composing.start + prefix.length,
                                composing.end + prefix.length,
                            ),
                        )
                    }
                } else {
                    val result = imeTracker.onCommitted(raw)
                    when (val action = result.action) {
                        is ImeInputAction.WriteText -> state.commitText(action.text)
                        is ImeInputAction.DeleteBack -> repeat(action.count) { state.sendDeleteBack() }
                        is ImeInputAction.ReplaceSuffix -> {
                            repeat(action.deleteBack) { state.sendDeleteBack() }
                            state.commitText(action.text)
                        }
                        ImeInputAction.None -> Unit
                    }
                    imeValue = TextFieldValue(result.fieldText, TextRange(result.fieldText.length))
                }
            },
            modifier = Modifier
                .size(1.dp)
                .align(Alignment.TopStart)
                .focusRequester(imeFocusRequester),
            textStyle = TextStyle(color = Color.Transparent, fontSize = 1.sp),
            cursorBrush = SolidColor(Color.Transparent),
        )

        if (state.selection != null) {
            Row(
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = 8.dp)
                    .background(Color(0xE02B2B2B), RoundedCornerShape(10.dp))
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SelectionAction(
                    label = copyLabel,
                    onClick = {
                        state.copySelection()
                        state.clearSelection()
                    },
                )
                SelectionAction(
                    label = pasteLabel,
                    onClick = {
                        if (onPasteRequest != null) {
                            onPasteRequest.invoke()
                        } else {
                            val text = state.readClipboardText()
                            if (text.isNotEmpty()) {
                                state.emulator?.paste(text)
                                resetImeField()
                            }
                        }
                        state.clearSelection()
                    },
                )
                SelectionAction(label = cancelLabel, onClick = { state.clearSelection() })
            }
        }
    }
}

@Composable
private fun SelectionAction(label: String, onClick: () -> Unit) {
    androidx.compose.foundation.layout.Box(
        modifier = Modifier
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 10.dp),
    ) {
        androidx.compose.foundation.text.BasicText(
            text = label,
            style = TextStyle(color = Color.White, fontSize = 14.sp),
        )
    }
}

private const val MAX_WHEEL_ROWS = 10