// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao

import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.term.R
import com.example.zhengdao.terminal.SessionManager
import com.example.zhengdao.terminal.TerminalPasteWriter
import com.example.zhengdao.terminal.TerminalPrefs
import com.example.zhengdao.zd.compose.TerminalView
import com.example.zhengdao.zd.compose.TerminalViewState
import com.example.zhengdao.zd.compose.TerminalZoom
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Compose 视图层的新终端页（2026-12-17，与旧 [TerminalActivity] 并存，供实机比对）。
 *
 * 页面只做"宿主组装"：顶栏（标题/关闭/粘贴）、自研 Compose 终端区（[TerminalView]）、
 * 底部快捷键条。会话仍由 [SessionManager] 进程级持有——两页共用同一条 tmux 会话；
 * 终端渲染/输入/选区/滚动全部走 `zd/compose` 的新实现，不引用旧 `zd/view` 的 View 控件。
 */
class ComposeTerminalActivity : ComponentActivity() {

    private lateinit var state: TerminalViewState

    private val pasteExecutor: ExecutorService = Executors.newSingleThreadExecutor { r ->
        Thread(r, "zd-compose-paste").apply { isDaemon = true }
    }
    private val pasteWriter by lazy { TerminalPasteWriter(pasteExecutor) }

    private val mainHandler = Handler(Looper.getMainLooper())
    private val screenUpdateQueued = AtomicBoolean(false)
    private val screenUpdateRunnable = Runnable {
        screenUpdateQueued.set(false)
        if (!isDestroyed) state.onScreenUpdated()
    }

    // 与旧 TerminalActivity 共用 SessionManager 的全局回调：用固定实例注册，销毁时按身份清除，
    // 避免误清掉旧页 / 或因并存页面覆盖而丢回调。
    private val viewUpdateCallback: () -> Unit = { scheduleScreenUpdate() }
    private val sessionDiedCallback: (Int) -> Unit = { code ->
        mainHandler.post {
            if (isDestroyed) return@post
            state.onScreenUpdated()
            android.util.Log.i("TerminalSession", "session finished code=$code")
            Toast.makeText(
                this,
                "这一屏的会话已经结束了。命令在后台跑完了，下次进来就是新的一屏。",
                Toast.LENGTH_LONG,
            ).show()
        }
    }
    private val copyTextCallback: (String) -> Unit = { text ->
        mainHandler.post {
            if (isDestroyed || text.isEmpty()) return@post
            val cm = getSystemService(android.content.Context.CLIPBOARD_SERVICE)
                as android.content.ClipboardManager
            cm.setPrimaryClip(android.content.ClipData.newPlainText("zhengdao-term", text))
            Toast.makeText(
                this,
                resources.getQuantityString(R.plurals.term_copied_chars, text.length, text.length),
                Toast.LENGTH_SHORT,
            ).show()
        }
    }
    private val pasteRequestCallback: () -> Unit = {
        mainHandler.post { if (!isDestroyed && !isFinishing) doPaste() }
    }

    private fun installSessionCallbacks() {
        SessionManager.onViewUpdate = viewUpdateCallback
        SessionManager.onSessionDied = sessionDiedCallback
        SessionManager.onCopyText = copyTextCallback
        SessionManager.onPasteRequest = pasteRequestCallback
    }

    private fun scheduleScreenUpdate() {
        if (screenUpdateQueued.compareAndSet(false, true)) {
            mainHandler.post(screenUpdateRunnable)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        enableEdgeToEdge()
        RunLog.init(
            applicationContext,
            legacyLogsDir = { com.example.zhengdao.core.ZhengdaoDirs.logsDir(it) },
            adoptFile = com.example.zhengdao.core.ZhengdaoDirs::adoptFile,
        )
        SessionManager.init(applicationContext)

        // 与旧页同口径：配色先写全局调色板；已有会话的调色板同步重置。
        TerminalPrefs.writePalette(TerminalPrefs.scheme(this))
        SessionManager.session?.emulator?.mColors?.reset()

        val density = resources.displayMetrics.density
        state = TerminalViewState(
            context = applicationContext,
            textSizePx = (TerminalPrefs.sizeDp(this) * density).toInt(),
            typeface = TerminalPrefs.typeface(this),
            lineHeightMultiplier = TerminalPrefs.spacing(this).lineHeightMultiplier,
        )
        state.onNotice = { message -> Toast.makeText(this, message, Toast.LENGTH_SHORT).show() }
        state.onCopied = { text ->
            Toast.makeText(
                this,
                resources.getQuantityString(R.plurals.term_copied_chars, text.length, text.length),
                Toast.LENGTH_SHORT,
            ).show()
        }
        state.onOpenLink = { uri -> openLink(uri) }

        // 已有会话（例如从旧终端页切过来）：立刻挂上，避免白屏一帧。
        SessionManager.session?.let { state.attachSession(it) }

        setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                LaunchedEffect(Unit) {
                    if (!SessionManager.hasSession()) {
                        // 未装环境时不要静默起降级 shell：提示回首页安装（新页只是预览入口）
                        val marker = java.io.File(applicationContext.filesDir, "rootfs/.zhengdao-rootfs-ok")
                        if (!marker.isFile) {
                            Toast.makeText(
                                this@ComposeTerminalActivity,
                                getString(R.string.term_compose_need_env),
                                Toast.LENGTH_LONG,
                            ).show()
                            finish()
                            return@LaunchedEffect
                        }
                        val plan = withContext(Dispatchers.IO) {
                            SessionManager.prepareLaunchPlan(applicationContext)
                        }
                        if (!SessionManager.hasSession()) {
                            SessionManager.start(applicationContext, plan)
                        }
                    }
                    SessionManager.session?.let { state.attachSession(it) }
                }
                ComposeTerminalScreen(
                    state = state,
                    onClose = { finish() },
                    onPaste = ::doPaste,
                    onZoom = ::handlePinchZoom,
                )
            }
        }
    }

    override fun onResume() {
        super.onResume()
        installSessionCallbacks()
        SessionManager.session?.let { if (state.session !== it) state.attachSession(it) }
        // 页面在后台期间可能收到过输出，先同步一次再继续。
        state.onScreenUpdated()
        // 设置页改了字号/行高/配色后回到本页即生效。
        val density = resources.displayMetrics.density
        state.updateMetrics(
            textSizePx = (TerminalPrefs.sizeDp(this) * density).toInt(),
            typeface = TerminalPrefs.typeface(this),
            lineHeightMultiplier = TerminalPrefs.spacing(this).lineHeightMultiplier,
        )
    }

    override fun onPause() {
        mainHandler.removeCallbacks(screenUpdateRunnable)
        screenUpdateQueued.set(false)
        super.onPause()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        // 硬件键盘在隐藏输入框尚未获得焦点时也能发送特殊键/组合键；返回 false 的可打印键继续交给 Compose/IME。
        if (::state.isInitialized && event.action == KeyEvent.ACTION_DOWN &&
            state.handleHardwareKeyDown(event.keyCode, event.metaState, event.unicodeChar)
        ) {
            return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onDestroy() {
        mainHandler.removeCallbacksAndMessages(null)
        if (SessionManager.onViewUpdate === viewUpdateCallback) SessionManager.onViewUpdate = null
        if (SessionManager.onSessionDied === sessionDiedCallback) SessionManager.onSessionDied = null
        if (SessionManager.onCopyText === copyTextCallback) SessionManager.onCopyText = null
        if (SessionManager.onPasteRequest === pasteRequestCallback) SessionManager.onPasteRequest = null
        pasteExecutor.shutdownNow()
        super.onDestroy()
    }

    private fun openLink(uri: String): Boolean {
        val ok = runCatching { startActivity(Intent(Intent.ACTION_VIEW, uri.toUri())) }.isSuccess
        if (!ok) Toast.makeText(this, getString(R.string.term_browser_failed, ""), Toast.LENGTH_SHORT).show()
        return ok
    }

    /** 双指捏合切字号档位（与旧 TerminalActivity.onScale 同口径），返回新的累计缩放因子。 */
    private fun handlePinchZoom(accumulatedScale: Float): Float {
        val result = TerminalZoom.apply(
            accumulatedScale = accumulatedScale,
            currentSizeDp = TerminalPrefs.sizeDp(this),
            options = TerminalPrefs.SIZE_OPTIONS,
            defaultSizeDp = TerminalPrefs.DEFAULT_SIZE_DP,
        )
        if (result.changed) {
            TerminalPrefs.saveSize(this, result.sizeDp)
            val density = resources.displayMetrics.density
            state.updateMetrics(
                textSizePx = (result.sizeDp * density).toInt(),
                typeface = TerminalPrefs.typeface(this),
                lineHeightMultiplier = TerminalPrefs.spacing(this).lineHeightMultiplier,
            )
            Toast.makeText(this, "字号 ${result.sizeDp}", Toast.LENGTH_SHORT).show()
        }
        return result.accumulatedScale
    }

    /** 粘贴：大段文本走后台单线程通道分块写入，避免主线程被 pty 背压卡死。 */
    private fun doPaste() {
        val text = state.readClipboardText()
        if (text.isEmpty()) {
            Toast.makeText(this, getString(R.string.term_clipboard_empty), Toast.LENGTH_SHORT).show()
            return
        }
        if (SessionManager.session?.isRunning != true) {
            Toast.makeText(this, getString(R.string.term_session_not_ready), Toast.LENGTH_SHORT).show()
            return
        }
        Toast.makeText(
            this,
            resources.getQuantityString(R.plurals.term_pasting, text.length, text.length),
            Toast.LENGTH_SHORT,
        ).show()
        pasteWriter.submit(
            text = text,
            isSessionAlive = { SessionManager.session?.isRunning == true },
            writeChunk = { SessionManager.write(it) },
        ) { result ->
            runOnUiThread {
                result
                    .onSuccess {
                        Toast.makeText(
                            this,
                            resources.getQuantityString(R.plurals.term_pasted, it, it),
                            Toast.LENGTH_SHORT,
                        ).show()
                    }
                    .onFailure {
                        Toast.makeText(
                            this,
                            getString(R.string.term_paste_failed, it.message.orEmpty()),
                            Toast.LENGTH_SHORT,
                        ).show()
                    }
            }
        }
    }
}

@Composable
private fun ComposeTerminalScreen(
    state: TerminalViewState,
    onClose: () -> Unit,
    onPaste: () -> Unit,
    onZoom: (Float) -> Float,
) {
    val insetDp = 8
    val verticalInsetDp = 4
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xFF1C1B18))
            .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.ime)),
    ) {
        // 顶栏：关闭 + 标题 + 粘贴
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(44.dp)
                .background(Color(0xFF26241F))
                .padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = "✕",
                color = Color(0xFFFF5F57),
                fontSize = 18.sp,
                modifier = Modifier.clickable(onClick = onClose).padding(4.dp),
            )
            val title = state.title
            Text(
                text = if (title.isNullOrBlank()) stringResource(R.string.term_compose_title) else title,
                color = Color(0xFFEDE9DF),
                fontSize = 14.sp,
                fontFamily = FontFamily.Monospace,
                modifier = Modifier.weight(1f),
                maxLines = 1,
            )
            Text(
                text = stringResource(R.string.paste_text),
                color = Color(0xFFEDE9DF),
                fontSize = 13.sp,
                modifier = Modifier.clickable(onClick = onPaste).padding(horizontal = 6.dp, vertical = 4.dp),
            )
        }

        // 终端画布区（留白由外层容器负责，与旧页口径一致）
        Box(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .padding(horizontal = insetDp.dp, vertical = verticalInsetDp.dp),
        ) {
            TerminalView(
                state = state,
                modifier = Modifier.fillMaxSize(),
                copyLabel = stringResource(R.string.copy_text),
                pasteLabel = stringResource(R.string.paste_text),
                cancelLabel = stringResource(R.string.common_cancel),
                onPasteRequest = onPaste,
                onZoom = onZoom,
            )
            if (state.emulator == null) {
                Text(
                    text = stringResource(R.string.term_compose_starting),
                    color = Color(0xFF9E9A90),
                    fontSize = 13.sp,
                    modifier = Modifier.align(Alignment.Center),
                )
            }
        }

        // 快捷键条：横向滚动，CTRL/ALT/SHIFT 为粘滞修饰键
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(Color(0xFF26241F))
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 6.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ComposeKey(label = stringResource(R.string.term_key_esc)) {
                state.sendKeyBarInput("\u001b")
            }
            ComposeKey(
                label = stringResource(R.string.term_key_ctrl),
                active = state.stickyCtrl,
                onClick = { state.stickyCtrl = !state.stickyCtrl },
            )
            ComposeKey(
                label = stringResource(R.string.term_key_alt),
                active = state.stickyAlt,
                onClick = { state.stickyAlt = !state.stickyAlt },
            )
            ComposeKey(
                label = stringResource(R.string.term_key_shift),
                active = state.stickyShift,
                onClick = { state.stickyShift = !state.stickyShift },
            )
            ComposeKey(label = stringResource(R.string.term_key_tab)) {
                state.sendKeyBarInput("\t")
            }
            ComposeKey(label = stringResource(R.string.term_key_up)) {
                state.handleSpecialKey(android.view.KeyEvent.KEYCODE_DPAD_UP)
            }
            ComposeKey(label = stringResource(R.string.term_key_down)) {
                state.handleSpecialKey(android.view.KeyEvent.KEYCODE_DPAD_DOWN)
            }
            ComposeKey(label = stringResource(R.string.term_key_left)) {
                state.handleSpecialKey(android.view.KeyEvent.KEYCODE_DPAD_LEFT)
            }
            ComposeKey(label = stringResource(R.string.term_key_right)) {
                state.handleSpecialKey(android.view.KeyEvent.KEYCODE_DPAD_RIGHT)
            }
            ComposeKey(label = stringResource(R.string.term_key_home)) {
                state.handleSpecialKey(android.view.KeyEvent.KEYCODE_MOVE_HOME)
            }
            ComposeKey(label = stringResource(R.string.term_key_end)) {
                state.handleSpecialKey(android.view.KeyEvent.KEYCODE_MOVE_END)
            }
            ComposeKey(label = stringResource(R.string.term_key_pgup)) {
                state.handleSpecialKey(android.view.KeyEvent.KEYCODE_PAGE_UP)
            }
            ComposeKey(label = stringResource(R.string.term_key_pgdn)) {
                state.handleSpecialKey(android.view.KeyEvent.KEYCODE_PAGE_DOWN)
            }
            ComposeKey(label = stringResource(R.string.term_key_interrupt)) {
                state.sendCodePoint('c'.code, controlDownFromEvent = true)
            }
            ComposeKey(label = stringResource(R.string.term_key_del)) {
                state.sendKeyBarInput("\u007f")
            }
        }
    }
}

@Composable
private fun ComposeKey(label: String, active: Boolean = false, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .height(44.dp)
            .background(
                color = if (active) Color(0xFF3C6E62) else Color(0xFF34312B),
                shape = RoundedCornerShape(6.dp),
            )
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = if (active) Color.White else Color(0xFFD8D3C8),
            fontSize = 13.sp,
            fontFamily = FontFamily.Monospace,
        )
    }
}