// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.TextUnit
import androidx.core.net.toUri
import androidx.core.view.WindowCompat
import com.example.zhengdao.core.RunLog
import com.example.zhengdao.term.R
import com.example.zhengdao.terminal.SessionManager
import com.example.zhengdao.terminal.TerminalPasteWriter
import com.example.zhengdao.terminal.TerminalPrefs
import com.example.zhengdao.terminal.nextPaneCountAfterClose
import com.example.zhengdao.terminal.nextPaneCountAfterSplit
import com.example.zhengdao.ui.InstallProgress
import com.example.zhengdao.zd.compose.TerminalView
import com.example.zhengdao.zd.compose.TerminalViewState
import com.example.zhengdao.zd.compose.TerminalZoom
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Compose 视图层终端页（2026-12-17 起；2026-12-18 起界面完全对齐旧 TerminalActivity）。
 *
 * 页面只做"宿主组装"：白边黑卡窗口、米色工具栏与红黄绿三灯、居中标题、复制/粘贴、
 * 状态横幅、Compose 终端区（[TerminalView]）、底部浅色两排快捷键条。会话仍由
 * [SessionManager] 进程级持有；终端渲染/输入/选区/滚动全部走 `zd/compose` 的新实现。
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
            val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            cm.setPrimaryClip(ClipData.newPlainText("zhengdao-term", text))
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

    // 界面外观状态（与旧 Activity 的 View 属性一一对应）。
    private val canvasBg = mutableIntStateOf(0xFF1C1B18.toInt())
    private val insetDp = mutableIntStateOf(TerminalPrefs.DEFAULT_INSET_DP)
    private val verticalInsetDp = mutableIntStateOf(4)
    private val fallback = mutableStateOf(false)
    private var paneCount = -1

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
        // 顶部状态栏/底部导航栏都铺在白色外框上，使用深色系统图标（与旧终端页的白色
        // 4dp 外框一致，不再让 App 的黑底压住状态栏）。
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.light(
                android.graphics.Color.TRANSPARENT,
                android.graphics.Color.TRANSPARENT,
            ),
            navigationBarStyle = SystemBarStyle.light(
                android.graphics.Color.TRANSPARENT,
                android.graphics.Color.TRANSPARENT,
            ),
        )
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = true
            isAppearanceLightNavigationBars = true
        }
        RunLog.init(
            applicationContext,
            legacyLogsDir = { com.example.zhengdao.core.ZhengdaoDirs.logsDir(it) },
            adoptFile = com.example.zhengdao.core.ZhengdaoDirs::adoptFile,
        )
        SessionManager.init(applicationContext)

        applyTerminalAppearance()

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
        fallback.value = SessionManager.isFallback

        setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                LaunchedEffect(Unit) {
                    if (!SessionManager.hasSession()) {
                        // 未装环境时不要静默起降级 shell：提示回首页安装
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
                    fallback.value = SessionManager.isFallback
                }
                ComposeTerminalScreen(
                    state = state,
                    canvasBg = canvasBg.intValue,
                    insetDp = insetDp.intValue,
                    verticalInsetDp = verticalInsetDp.intValue,
                    isFallback = fallback.value,
                    onClose = { finish() },
                    onCopy = ::copyVisibleScreen,
                    onPaste = ::doPaste,
                    onSplit = ::splitPane,
                    onCloseSplit = ::closePane,
                    onZoom = ::handlePinchZoom,
                )
            }
        }
    }

    private fun applyTerminalAppearance() {
        val scheme = TerminalPrefs.scheme(this)
        TerminalPrefs.writePalette(scheme)
        SessionManager.session?.emulator?.mColors?.reset()
        canvasBg.intValue = scheme.bg
        insetDp.intValue = TerminalPrefs.insetDp(this)
        verticalInsetDp.intValue = TerminalPrefs.spacing(this).paddingVerticalDp
    }

    override fun onResume() {
        super.onResume()
        installSessionCallbacks()
        SessionManager.session?.let { if (state.session !== it) state.attachSession(it) }
        fallback.value = SessionManager.isFallback
        applyTerminalAppearance()
        // 页面在后台期间可能收到过输出，先同步一次再继续。
        state.onScreenUpdated()
        // 设置页改了字号/行高/字体后回到本页即生效。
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

    /** 顶部「复制」：整屏可见区快拷（与旧 TerminalActivity 的 btn_copy_top 同口径）。 */
    private fun copyVisibleScreen() {
        val text = runCatching { state.visibleText() }.getOrNull()?.trimEnd()
        if (text.isNullOrEmpty()) {
            Toast.makeText(this, getString(R.string.term_nothing_to_copy), Toast.LENGTH_SHORT).show()
            return
        }
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("terminal", text))
        Toast.makeText(
            this,
            resources.getQuantityString(R.plurals.term_copied_screen, text.length, text.length),
            Toast.LENGTH_SHORT,
        ).show()
    }

    private fun noTmuxHint() {
        Toast.makeText(
            this,
            "分屏要靠 tmux（一个「关掉页面也不停」的会话管家）；当前会话没启用——" +
                "环境装好后下次启动自动启用。长按圆点可看三个点的说明",
            Toast.LENGTH_LONG,
        ).show()
    }

    /** 绿点：tmux 上下分屏（最多两块，与旧 TerminalActivity 同一即时键绑定 C-b "）。 */
    private fun splitPane() {
        when {
            !SessionManager.usesTmux -> noTmuxHint()
            paneCount >= 2 -> Toast.makeText(
                this,
                "已经是上下两块了（手机屏幕小，最多两块）",
                Toast.LENGTH_SHORT,
            ).show()
            else -> {
                runCatching { SessionManager.write(byteArrayOf(0x02, '"'.code.toByte())) }
                paneCount = nextPaneCountAfterSplit(paneCount)
                Toast.makeText(this, "已分成上下两块", Toast.LENGTH_SHORT).show()
            }
        }
    }

    /** 黄点：收起一块分屏（写 tmux prefix x）。 */
    private fun closePane() {
        when {
            !SessionManager.usesTmux -> noTmuxHint()
            paneCount == 1 -> Toast.makeText(this, "只剩一块，不用关", Toast.LENGTH_SHORT).show()
            else -> {
                runCatching { SessionManager.write(byteArrayOf(0x02, 'x'.code.toByte())) }
                paneCount = nextPaneCountAfterClose(paneCount)
            }
        }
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

private const val TRAFFIC_LIGHTS_HELP =
    "● 红点：关掉这个页面（命令还在后台跑，回来接着用）\n" +
        "● 绿点：上下分成两块（上面敲命令，下面看输出）\n" +
        "● 黄点：收回一块，合回一屏\n" +
        "← 屏幕最左边往右滑：一样是关掉这个页面\n" +
        "\n" +
        "关于「一个终端」：整个 App 只有这一条会话（tmux 里叫 zhengdao）。\n" +
        "· 点同一个 Agent：切回原来那个，不重启——聊到一半的上下文还在；\n" +
        "· 点别的 Agent / 点安装：这条会话整条换掉，不会两份东西并存；\n" +
        "· 分屏（绿点）是同一会话里分上下两块，不是开第二个会话。\n" +
        "环境还没装好时 tmux 不可用，只有红点能用。\n" +
        "\n" +
        "想再看一次说明：长按任意一个圆点。"

@Composable
private fun ComposeTerminalScreen(
    state: TerminalViewState,
    canvasBg: Int,
    insetDp: Int,
    verticalInsetDp: Int,
    isFallback: Boolean,
    onClose: () -> Unit,
    onCopy: () -> Unit,
    onPaste: () -> Unit,
    onSplit: () -> Unit,
    onCloseSplit: () -> Unit,
    onZoom: (Float) -> Float,
) {
    val context = LocalContext.current
    var showTrafficHelp by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!TerminalPrefs.dotsHintShown(context)) {
            showTrafficHelp = true
            TerminalPrefs.markDotsHintShown(context)
        }
    }
    if (showTrafficHelp) {
        AlertDialog(
            onDismissRequest = { showTrafficHelp = false },
            title = { Text("顶部三个圆点") },
            text = { Text(TRAFFIC_LIGHTS_HELP) },
            confirmButton = {
                TextButton(onClick = { showTrafficHelp = false }) { Text("知道了") }
            },
        )
    }

    val title = if (isFallback) "证道 - 系统 shell" else "证道 - Debian 13.7"
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.White)
            .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.ime))
            .padding(4.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(Color(0xFF1C1B18)),
        ) {
            // ── 顶栏：红黄绿三灯 + 居中标题 + 复制/粘贴（与 activity_main.xml 同规格） ──
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(48.dp)
                    .background(Color(0xFFF7F4ED))
                    .padding(horizontal = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TrafficDot(Color(0xFFFF5F57), onClick = onClose) { showTrafficHelp = true }
                Spacer(Modifier.width(2.dp))
                TrafficDot(Color(0xFFFFBC2E), onClick = onCloseSplit) { showTrafficHelp = true }
                Spacer(Modifier.width(2.dp))
                TrafficDot(Color(0xFF28C840), onClick = onSplit) { showTrafficHelp = true }
                Spacer(Modifier.width(6.dp))
                BoxWithConstraints(
                    modifier = Modifier
                        .weight(1f)
                        .padding(end = 32.dp),
                ) {
                    // 旧页 TextView 用 autoSize 12–17sp；这里按可用宽度与加权字数近似同一降号策略。
                    val units = title.sumOf { ch ->
                        if (ch.code > 0x2E80) 1.0 else 0.56
                    }.coerceAtLeast(1.0)
                    val fitted = (maxWidth.value * 0.96 / units).coerceIn(12.0, 17.0)
                    val fontSize = (fitted.toInt().coerceIn(12, 17)).sp
                    Text(
                        text = title,
                        color = Color(0xFF1F1E1B),
                        fontSize = fontSize,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                Text(
                    text = stringResource(R.string.copy_text),
                    color = Color(0xFF2C5F54),
                    fontSize = 13.sp,
                    maxLines = 1,
                    modifier = Modifier
                        .defaultMinSize(minWidth = 36.dp)
                        .clickable(onClick = onCopy)
                        .padding(horizontal = 4.dp, vertical = 12.dp),
                    textAlign = TextAlign.Center,
                )
                Text(
                    text = stringResource(R.string.paste_text),
                    color = Color(0xFF2C5F54),
                    fontSize = 13.sp,
                    maxLines = 1,
                    modifier = Modifier
                        .defaultMinSize(minWidth = 36.dp)
                        .clickable(onClick = onPaste)
                        .padding(horizontal = 4.dp, vertical = 12.dp),
                    textAlign = TextAlign.Center,
                )
            }

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(Color(0xFFDCD7C9)),
            )

            // ── 状态横幅（安装/网络提示，默认没有内容时不占位） ──
            val installStatus = InstallProgress.state.value
            var dismissedBanner by remember { mutableStateOf<String?>(null) }
            if (installStatus != null && installStatus.text != dismissedBanner) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(Color(0xFFEDE8DC))
                        .clickable { dismissedBanner = installStatus.text }
                        .padding(horizontal = 14.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = installStatus.text,
                        color = Color(0xFF856018),
                        fontSize = 12.sp,
                        maxLines = 3,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Spacer(Modifier.width(6.dp))
                    Image(
                        painter = painterResource(R.drawable.ic_banner_dismiss),
                        contentDescription = null,
                        modifier = Modifier.size(12.dp),
                    )
                }
            }

            // ── 终端画布区（留白写在容器上，与旧页 canvas_host 同口径） ──
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .background(Color(canvasBg))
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

            // ── 快捷键条：浅色两排（ESC/TAB/CTRL/SHIFT/^C + 方向/PGUP/PGDN/HOME/END/|/-///DEL） ──
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color(0xFFF5F5F7))
                    .padding(vertical = 4.dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(48.dp)
                        .padding(horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ComposeKey(
                        label = stringResource(R.string.term_key_esc),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("\u001b") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_tab),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) {
                        if (state.stickyShift) {
                            state.stickyShift = false
                            state.sendKeyBarInput("\u001b[Z")
                        } else {
                            state.sendKeyBarInput("\t")
                        }
                    }
                    ComposeKey(
                        label = stringResource(R.string.term_key_ctrl),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                        active = state.stickyCtrl,
                        onClick = { state.stickyCtrl = !state.stickyCtrl },
                    )
                    ComposeKey(
                        label = stringResource(R.string.term_key_shift),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                        active = state.stickyShift,
                        onClick = { state.stickyShift = !state.stickyShift },
                    )
                    ComposeKey(
                        label = stringResource(R.string.term_key_interrupt),
                        modifier = Modifier.weight(1f),
                        danger = true,
                        onClick = { state.sendInterrupt() },
                    )
                }
                Spacer(Modifier.height(4.dp))
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(48.dp)
                        .padding(horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ComposeKey(
                        label = stringResource(R.string.term_key_up),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("\u001b[A") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_down),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("\u001b[B") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_left),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("\u001b[D") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_right),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("\u001b[C") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_pgup),
                        modifier = Modifier.weight(1.35f).padding(end = 3.dp),
                        fontSize = 8.sp,
                    ) { state.sendKeyBarInput("\u001b[5~") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_pgdn),
                        modifier = Modifier.weight(1.35f).padding(end = 3.dp),
                        fontSize = 8.sp,
                    ) { state.sendKeyBarInput("\u001b[6~") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_home),
                        modifier = Modifier.weight(1.35f).padding(end = 3.dp),
                        fontSize = 8.sp,
                    ) { state.sendKeyBarInput("\u001b[H") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_end),
                        modifier = Modifier.weight(1.15f).padding(end = 3.dp),
                        fontSize = 9.sp,
                    ) { state.sendKeyBarInput("\u001b[F") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_pipe),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("|") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_minus),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("-") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_slash),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                    ) { state.sendKeyBarInput("/") }
                    ComposeKey(
                        label = stringResource(R.string.term_key_del),
                        modifier = Modifier.weight(1f).padding(end = 3.dp),
                        fontSize = 9.sp,
                    ) { state.sendKeyBarInput("\u001b[3~") }
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TrafficDot(
    color: Color,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
) {
    Box(
        modifier = Modifier
            .size(30.dp)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .size(11.dp)
                .background(color, CircleShape),
        )
    }
}

@Composable
private fun ComposeKey(
    label: String,
    modifier: Modifier = Modifier,
    active: Boolean = false,
    danger: Boolean = false,
    fontSize: TextUnit = 11.sp,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val shape = RoundedCornerShape(if (danger) 6.dp else 8.dp)
    val bg = when {
        danger -> if (pressed) Color(0xFFB0241B) else Color(0xFFD93025)
        else -> if (pressed) Color(0xFFD7D9DE) else Color(0xFFFFFFFF)
    }
    val borderColor = if (danger) null else if (pressed) Color(0xFFC8CAD0) else Color(0xFFE3E3E8)
    Box(
        modifier = modifier
            .height(48.dp)
            .then(
                if (borderColor != null) {
                    Modifier.border(0.5.dp, borderColor, shape)
                } else {
                    Modifier
                }
            )
            .background(bg, shape)
            .clickable(
                interactionSource = interaction,
                indication = null,
                onClick = onClick,
            )
            .padding(horizontal = 2.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = when {
                danger -> Color.White
                active -> Color(0xFF0F7A0F)
                else -> Color(0xFF191919)
            },
            fontSize = if (danger) 12.sp else fontSize,
            fontWeight = if (danger) FontWeight.Bold else FontWeight.Normal,
            maxLines = 1,
        )
    }
}