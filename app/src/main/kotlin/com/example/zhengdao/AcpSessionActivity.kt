// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.zhengdao.term.AppThemes
import com.example.zhengdao.terminal.AcpNative
import com.example.zhengdao.terminal.ProotBinaries
import com.example.zhengdao.terminal.TerminalPrefs
import com.example.zhengdao.ui.AgentRepository
import com.example.zhengdao.ui.AppState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/**
 * P4 ACP 原生会话页：全程 Compose + Rust stdio JSON-RPC，不用 WebView/端口。
 * 进程、协议、登录状态均由 `rust/core/src/acpsession.rs` 负责，Kotlin 只做薄桥与界面。
 */
class AcpSessionActivity : ComponentActivity() {
    private var nativeHandle: Long = 0L

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val appId = intent.getStringExtra("app_id")?.takeIf { it.isNotBlank() }
        val label = intent.getStringExtra("app_label")?.takeIf { it.isNotBlank() }
        setContent {
            AcpSessionTheme {
                AcpSessionScreen(
                    initialAppId = appId,
                    initialLabel = label,
                    onHandle = { nativeHandle = it },
                    onBack = { finish() },
                )
            }
        }
    }

    override fun onDestroy() {
        if (nativeHandle != 0L) {
            val h = nativeHandle
            nativeHandle = 0L
            runCatching { AcpNative.stop(h) }
            runCatching { AcpNative.release(h) }
        }
        super.onDestroy()
    }
}

@Composable
private fun AcpSessionTheme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    MaterialTheme(
        colorScheme = AppThemes.colorScheme(TerminalPrefs.scheme(context), isSystemInDarkTheme()),
        content = {
            Surface(
                modifier = Modifier.fillMaxSize(),
                color = MaterialTheme.colorScheme.background,
            ) { content() }
        },
    )
}

private sealed interface ChatEntry {
    data class User(val text: String) : ChatEntry
    data class Assistant(val text: String, val streaming: Boolean) : ChatEntry
    data class Thought(val text: String) : ChatEntry
    data class Tool(val id: String, val title: String, val status: String, val kind: String, val detail: String = "") : ChatEntry
    data class System(val text: String, val error: Boolean = false) : ChatEntry
}

private fun jsonEscape(s: String): String {
    val out = StringBuilder(s.length + 8)
    for (ch in s) {
        when (ch) {
            '"' -> out.append("\\\"")
            '\\' -> out.append("\\\\")
            '\n' -> out.append("\\n")
            '\r' -> out.append("\\r")
            '\t' -> out.append("\\t")
            else -> if (ch.code < 0x20) out.append(String.format("\\u%04x", ch.code)) else out.append(ch)
        }
    }
    return out.toString()
}

private fun jsonStringField(raw: String, key: String): String? {
    val m = Regex("\"${Regex.escape(key)}\"\\s*:\\s*\"((?:\\\\.|[^\"\\\\])*)\"").find(raw) ?: return null
    val s = m.groupValues[1]
    val out = StringBuilder(s.length)
    var i = 0
    while (i < s.length) {
        val c = s[i]
        if (c == '\\' && i + 1 < s.length) {
            when (val n = s[i + 1]) {
                'n' -> out.append('\n')
                'r' -> out.append('\r')
                't' -> out.append('\t')
                '"' -> out.append('"')
                '\\' -> out.append('\\')
                else -> out.append(n)
            }
            i += 2
        } else {
            out.append(c)
            i++
        }
    }
    return out.toString()
}

private fun jsonBoolField(raw: String, key: String): Boolean =
    Regex("\"${Regex.escape(key)}\"\\s*:\\s*true").containsMatchIn(raw)

private fun tuiCommandFor(appId: String): String = when (appId) {
    "claude-code", "claude-code-acp" -> "claude"
    "codex", "codex-acp" -> "codex --no-daemon"
    "codebuddy" -> "codebuddy"
    "kimi" -> "kimi"
    "qwen" -> "qwen"
    "gemini" -> "gemini"
    "dsh" -> "dsh"
    else -> appId
}

@Composable
private fun AcpSessionScreen(
    initialAppId: String?,
    initialLabel: String?,
    onHandle: (Long) -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val home = remember { AgentRepository.homeDir(context) }
    val rootfs = remember { AgentRepository.rootfsDir(context) }
    var chosenAppId by remember { mutableStateOf(initialAppId) }
    var chosenLabel by remember { mutableStateOf(initialLabel) }

    if (chosenAppId == null) {
        AcpChooser(
            rootfs = rootfs,
            home = home,
            onBack = onBack,
            onPick = { entry ->
                chosenAppId = entry.id
                chosenLabel = entry.label
            },
            onOpenTerminal = { cmd, agentId ->
                val intent = Intent(context, ComposeTerminalActivity::class.java).apply {
                    putExtra("autocmd", cmd)
                    if (agentId != null) putExtra("agent_id", agentId)
                }
                context.startActivity(intent)
            },
        )
    } else {
        AcpSessionView(
            appId = chosenAppId!!,
            label = chosenLabel ?: chosenAppId!!,
            rootfs = rootfs,
            home = home,
            onHandle = onHandle,
            onBack = onBack,
            onSwitchAgent = {
                chosenAppId = null
                chosenLabel = null
            },
            onOpenTerminal = {
                val intent = Intent(context, ComposeTerminalActivity::class.java).apply {
                    putExtra("autocmd", tuiCommandFor(chosenAppId!!))
                }
                context.startActivity(intent)
            },
        )
    }
}

@Composable
private fun AcpChooser(
    rootfs: File,
    home: File,
    onBack: () -> Unit,
    onPick: (AcpNative.RegistryEntry) -> Unit,
    onOpenTerminal: (String, String?) -> Unit,
) {
    val context = LocalContext.current
    BackHandler { onBack() }
    var entries by remember { mutableStateOf<List<AcpNative.RegistryEntry>?>(null) }
    var refresh by remember { mutableIntStateOf(0) }
    LaunchedEffect(refresh) {
        entries = withContext(Dispatchers.IO) { AcpNative.registry(rootfs, home) }
    }
    val agents = remember(refresh) {
        runCatching { AppState.agents(context).filter { it.installed } }.getOrDefault(emptyList())
    }
    val acpAgentIds = entries.orEmpty().flatMap { it.agentIds }.toSet()
    val tuiOnly = agents.filter { it.id !in acpAgentIds }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.statusBars)
            .windowInsetsPadding(WindowInsets.navigationBars)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onBack) { Text("返回") }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "ACP 原生会话",
                    color = MaterialTheme.colorScheme.onBackground,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = "Rust 直连子进程 stdio JSON-RPC；不用 WebView、不监听端口。",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                )
            }
            TextButton(onClick = { refresh++ }) { Text("刷新") }
        }

        if (entries == null) {
            Text(
                text = if (com.example.zhengdao.rust.CoreNative.isRustAvailable()) {
                    "正在读取 ACP 入口注册表…"
                } else {
                    "Rust 核心不可用：ACP 会话已按 fail-closed 停用。"
                },
                color = if (com.example.zhengdao.rust.CoreNative.isRustAvailable()) {
                    MaterialTheme.colorScheme.onSurfaceVariant
                } else {
                    MaterialTheme.colorScheme.error
                },
                fontSize = 12.sp,
            )
        } else {
            entries!!.forEach { entry ->
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                    color = MaterialTheme.colorScheme.surface,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = entry.label,
                                color = MaterialTheme.colorScheme.onSurface,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = entry.cmd,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                fontSize = 11.sp,
                            )
                        }
                        if (entry.installed) {
                            Text(
                                text = "已安装",
                                color = MaterialTheme.colorScheme.primary,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(end = 8.dp),
                            )
                            Button(onClick = { onPick(entry) }) { Text("开始会话") }
                        } else {
                            Text(
                                text = "未安装",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(end = 8.dp),
                            )
                            OutlinedButton(onClick = {}, enabled = false) { Text("不可用") }
                        }
                    }
                }
            }
        }

        if (tuiOnly.isNotEmpty()) {
            Text(
                text = "无 ACP 接口的 Agent（终端 TUI 兜底）",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                modifier = Modifier.padding(top = 6.dp),
            )
            tuiOnly.forEach { agent ->
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                    color = MaterialTheme.colorScheme.surface,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = agent.name,
                                color = MaterialTheme.colorScheme.onSurface,
                                fontSize = 14.sp,
                            )
                            Text(
                                text = "终端 TUI：${agent.launchCmd}",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                fontSize = 11.sp,
                            )
                        }
                        OutlinedButton(onClick = { onOpenTerminal(agent.launchCmd, agent.id) }) {
                            Text("终端 TUI")
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(20.dp))
    }
}

@Composable
private fun AcpSessionView(
    appId: String,
    label: String,
    rootfs: File,
    home: File,
    onHandle: (Long) -> Unit,
    onBack: () -> Unit,
    onSwitchAgent: () -> Unit,
    onOpenTerminal: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val entries = remember { mutableStateOf<List<AcpNative.RegistryEntry>?>(null) }
    var entry by remember { mutableStateOf<AcpNative.RegistryEntry?>(null) }
    var handle by remember { mutableStateOf(0L) }
    var status by remember { mutableStateOf("准备中…") }
    var fatal by remember { mutableStateOf<String?>(null) }
    var ready by remember { mutableStateOf(false) }
    var running by remember { mutableStateOf(false) }
    var input by remember { mutableStateOf("") }
    var agentName by remember { mutableStateOf(label) }
    var authMethods by remember { mutableStateOf<List<AcpNative.AuthMethod>>(emptyList()) }
    var showLogin by remember { mutableStateOf(false) }
    var loginRaw by remember { mutableStateOf("{}") }
    var loginBusy by remember { mutableStateOf(false) }
    var loginNotice by remember { mutableStateOf<String?>(null) }
    var apiKeyInput by remember { mutableStateOf("") }
    var savedApiKey by remember { mutableStateOf("") }
    var savedMethod by remember { mutableStateOf("") }
    var authenticated by remember { mutableStateOf(false) }
    var oauthOpened by remember { mutableStateOf(false) }

    val chat = remember { mutableStateListOf<ChatEntry>() }
    val pendingPermissions = remember { mutableStateListOf<AcpNative.Event.PermissionRequest>() }
    val listState = rememberLazyListState()

    BackHandler { onBack() }

    fun stopStreaming() {
        for (i in chat.indices) {
            val item = chat[i]
            if (item is ChatEntry.Assistant && item.streaming) {
                chat[i] = item.copy(streaming = false)
            }
        }
    }

    LaunchedEffect(Unit) {
        val reg = withContext(Dispatchers.IO) { AcpNative.registry(rootfs, home) }
        entries.value = reg
        val found = reg?.firstOrNull { it.id == appId }
        entry = found
        if (reg == null) {
            fatal = "原生核心不可用，ACP 会话已按 fail-closed 停用。"
            status = "不可用"
            return@LaunchedEffect
        }
        if (found == null) {
            fatal = "未在 ACP 注册表中找到入口：$appId"
            status = "不可知入口"
            return@LaunchedEffect
        }
        if (!found.installed) {
            fatal = "未检测到 ${found.cmd}。请先在终端安装该 ACP Agent，或改用终端 TUI。"
            status = "未安装"
            return@LaunchedEffect
        }
        val proot = ProotBinaries.prootSo(context)
        if (!proot.isFile || !rootfs.isDirectory) {
            fatal = "运行环境未装好（proot 或 rootfs 缺失）。"
            status = "环境不可用"
            return@LaunchedEffect
        }
        val h = withContext(Dispatchers.IO) { AcpNative.start(proot, rootfs, home, appId) }
        if (h == null) {
            fatal = "启动 ACP 进程失败（请检查 Rust 核心与 rootfs）。"
            status = "启动失败"
            return@LaunchedEffect
        }
        handle = h
        onHandle(h)
        val rawLogin = withContext(Dispatchers.IO) { AcpNative.loginGet(home, appId) } ?: "{}"
        loginRaw = rawLogin
        savedApiKey = jsonStringField(rawLogin, "apiKey") ?: ""
        savedMethod = jsonStringField(rawLogin, "method") ?: ""
        authenticated = jsonBoolField(rawLogin, "authenticated")
        oauthOpened = jsonBoolField(rawLogin, "oauthOpened")
        if (!AcpNative.initialize(h)) {
            fatal = "发送 initialize 失败。"
            status = "初始化失败"
            return@LaunchedEffect
        }
        status = "正在初始化…"
    }

    // 轮询事件循环：只在拿到句柄后启动；退出/释放时取消。
    LaunchedEffect(handle) {
        val h = handle
        if (h <= 0L) return@LaunchedEffect
        var activeAssistant = -1
        var activeThought = -1
        while (isActive && handle == h) {
            val ev = withContext(Dispatchers.IO) { AcpNative.poll(h) }
            if (ev != null) {
                when (ev) {
                    is AcpNative.Event.Init -> {
                        agentName = ev.agentName.ifBlank { label }
                        authMethods = ev.authMethods
                        status = "正在创建会话…"
                        if (ev.authMethods.isNotEmpty() && !authenticated) {
                            showLogin = true
                        }
                        if (!AcpNative.newSession(h)) {
                            fatal = "发送 session/new 失败。"
                            status = "创建会话失败"
                        }
                    }
                    is AcpNative.Event.SessionReady -> {
                        ready = true
                        status = "会话已就绪"
                        if (chat.isEmpty()) {
                            chat += ChatEntry.System("已连接 ${agentName} · session ${ev.sessionId.take(12)}…")
                        }
                    }
                    is AcpNative.Event.MessageChunk -> {
                        if (activeAssistant in chat.indices && chat[activeAssistant] is ChatEntry.Assistant) {
                            val old = chat[activeAssistant] as ChatEntry.Assistant
                            chat[activeAssistant] = old.copy(text = old.text + ev.text)
                        } else {
                            activeAssistant = chat.size
                            chat += ChatEntry.Assistant(ev.text, true)
                        }
                        activeThought = -1
                    }
                    is AcpNative.Event.ThoughtChunk -> {
                        stopStreaming()
                        if (activeThought in chat.indices && chat[activeThought] is ChatEntry.Thought) {
                            val old = chat[activeThought] as ChatEntry.Thought
                            chat[activeThought] = old.copy(text = old.text + ev.text)
                        } else {
                            activeThought = chat.size
                            chat += ChatEntry.Thought(ev.text)
                        }
                        activeAssistant = -1
                    }
                    is AcpNative.Event.ToolCall -> {
                        stopStreaming()
                        activeAssistant = -1
                        activeThought = -1
                        val idx = chat.indexOfFirst { it is ChatEntry.Tool && it.id == ev.id }
                        val item = ChatEntry.Tool(ev.id, ev.title, ev.status, ev.kind)
                        if (idx >= 0) chat[idx] = item else chat += item
                    }
                    is AcpNative.Event.ToolUpdate -> {
                        stopStreaming()
                        activeAssistant = -1
                        activeThought = -1
                        val idx = chat.indexOfFirst { it is ChatEntry.Tool && it.id == ev.id }
                        if (idx >= 0) {
                            val old = chat[idx] as ChatEntry.Tool
                            chat[idx] = old.copy(
                                status = ev.status.ifBlank { old.status },
                                detail = ev.detail.ifBlank { old.detail },
                            )
                        } else {
                            chat += ChatEntry.Tool(ev.id, ev.detail.ifBlank { "工具调用" }, ev.status, "", ev.detail)
                        }
                    }
                    is AcpNative.Event.Plan -> {
                        chat += ChatEntry.System("计划：${ev.text}")
                    }
                    is AcpNative.Event.PermissionRequest -> {
                        pendingPermissions += ev
                    }
                    is AcpNative.Event.Done -> {
                        stopStreaming()
                        activeAssistant = -1
                        activeThought = -1
                        running = false
                        status = "会话已就绪"
                    }
                    is AcpNative.Event.AuthOk -> {
                        authenticated = true
                        loginBusy = false
                        loginNotice = "认证成功"
                        showLogin = false
                        val method = savedMethod.ifBlank { "acp" }
                        val payload = buildString {
                            append("{\"method\":").append('"').append(jsonEscape(method)).append('"')
                            if (savedApiKey.isNotBlank()) {
                                append(",\"apiKey\":\"").append(jsonEscape(savedApiKey)).append('"')
                            }
                            append(",\"authenticated\":true")
                            if (oauthOpened) append(",\"oauthOpened\":true")
                            append(",\"updatedAt\":").append(System.currentTimeMillis()).append('}')
                        }
                        loginRaw = payload
                        withContext(Dispatchers.IO) { AcpNative.loginSet(home, appId, payload) }
                        status = "认证成功，会话已就绪"
                    }
                    is AcpNative.Event.Failure -> {
                        if (ev.phase == "authenticate") {
                            loginBusy = false
                            loginNotice = "认证失败：${ev.message}"
                        } else if (ev.phase == "initialize" || ev.phase == "session/new") {
                            fatal = "Agent 返回错误（${ev.phase}）：${ev.message}"
                            status = "初始化失败"
                        } else {
                            if (ev.phase == "session/prompt") {
                                stopStreaming()
                                running = false
                                activeAssistant = -1
                                activeThought = -1
                            }
                            chat += ChatEntry.System("${ev.phase}：${ev.message}", error = true)
                            status = "会话已就绪"
                        }
                    }
                    is AcpNative.Event.Stderr -> {
                        if (ev.text.isNotBlank()) {
                            chat += ChatEntry.System("stderr：${ev.text.take(400)}", error = true)
                        }
                    }
                    is AcpNative.Event.Exited -> {
                        stopStreaming()
                        activeAssistant = -1
                        activeThought = -1
                        fatal = "Agent 进程已退出（退出码 ${ev.code}）。"
                        status = "进程已退出"
                        ready = false
                        running = false
                    }
                    is AcpNative.Event.Info -> Unit
                }
                if (ev is AcpNative.Event.Exited) break
            }
            delay(60)
        }
    }

    LaunchedEffect(chat.size) {
        if (chat.isNotEmpty()) {
            runCatching { listState.animateScrollToItem(chat.size - 1) }
        }
    }

    fun openUrl(url: String) {
        runCatching {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        }.onFailure {
            Toast.makeText(context, "无法打开浏览器：${it.message}", Toast.LENGTH_SHORT).show()
        }
    }

    fun saveLoginState(method: String, apiKey: String, oauth: Boolean, auth: Boolean = false) {
        savedMethod = method
        if (apiKey.isNotEmpty()) savedApiKey = apiKey
        val payload = buildString {
            append("{\"method\":").append('"').append(jsonEscape(method)).append('"')
            if (savedApiKey.isNotBlank()) {
                append(",\"apiKey\":\"").append(jsonEscape(savedApiKey)).append('"')
            }
            if (oauth) append(",\"oauthOpened\":true")
            if (auth) append(",\"authenticated\":true")
            append(",\"updatedAt\":").append(System.currentTimeMillis()).append('}')
        }
        loginRaw = payload
        scope.launch(Dispatchers.IO) { AcpNative.loginSet(home, appId, payload) }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .windowInsetsPadding(WindowInsets.statusBars)
            .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime)),
    ) {
        // 顶栏
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = onBack) { Text("返回") }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = agentName,
                    color = MaterialTheme.colorScheme.onBackground,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                )
                Text(
                    text = status,
                    color = if (fatal != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                    maxLines = 1,
                )
            }
            if (authMethods.isNotEmpty()) {
                TextButton(onClick = { showLogin = true }) {
                    Text(if (authenticated) "已登录" else "登录")
                }
            }
            TextButton(onClick = onSwitchAgent) { Text("切换") }
            TextButton(onClick = onOpenTerminal) { Text("TUI") }
        }

        fatal?.let { msg ->
            Surface(
                color = MaterialTheme.colorScheme.errorContainer,
                shape = RoundedCornerShape(10.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 4.dp),
            ) {
                Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(msg, color = MaterialTheme.colorScheme.onErrorContainer, fontSize = 12.sp)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = onSwitchAgent) { Text("选择其他入口") }
                        OutlinedButton(onClick = onOpenTerminal) { Text("终端 TUI 兜底") }
                    }
                }
            }
        }

        // 消息流
        LazyColumn(
            state = listState,
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .padding(horizontal = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(chat) { item ->
                when (item) {
                    is ChatEntry.User -> Bubble(text = item.text, user = true)
                    is ChatEntry.Assistant -> Bubble(
                        text = item.text + if (item.streaming) "▍" else "",
                        user = false,
                    )
                    is ChatEntry.Thought -> CollapsibleCard(
                        title = "思考过程",
                        body = item.text,
                        accent = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    is ChatEntry.Tool -> CollapsibleCard(
                        title = "工具 · ${item.title} · ${item.status.ifBlank { "pending" }}",
                        body = buildString {
                            if (item.kind.isNotBlank()) append("类型：${item.kind}\n")
                            if (item.detail.isNotBlank()) append(item.detail)
                            if (isEmpty()) append("（暂无更多输出）")
                        },
                        accent = MaterialTheme.colorScheme.primary,
                    )
                    is ChatEntry.System -> Text(
                        text = item.text,
                        color = if (item.error) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 11.sp,
                        modifier = Modifier.padding(horizontal = 4.dp),
                    )
                }
            }
        }

        // 输入栏
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            OutlinedTextField(
                value = input,
                onValueChange = { input = it },
                modifier = Modifier.weight(1f),
                enabled = ready && fatal == null,
                placeholder = { Text(if (ready) "输入消息…" else "等待会话就绪") },
                maxLines = 4,
            )
            if (running) {
                OutlinedButton(
                    onClick = {
                        val h = handle
                        if (h > 0L) {
                            scope.launch(Dispatchers.IO) { AcpNative.cancelPrompt(h) }
                            status = "正在取消当前回合…"
                        }
                    },
                ) { Text("停止") }
            } else {
                Button(
                    onClick = {
                        val h = handle
                        val text = input.trim()
                        if (h <= 0L || !ready || text.isEmpty()) return@Button
                        if (AcpNative.prompt(h, text)) {
                            chat += ChatEntry.User(text)
                            input = ""
                            running = true
                            status = "思考中…"
                        } else {
                            chat += ChatEntry.System("发送失败（会话未就绪或消息被拒绝）", error = true)
                        }
                    },
                    enabled = ready && fatal == null && input.isNotBlank(),
                ) { Text("发送") }
            }
        }
    }

    // 权限确认弹窗（一次只显示队首）
    pendingPermissions.firstOrNull()?.let { req ->
        AlertDialog(
            onDismissRequest = { /* 权限请求必须明确选择或取消 */ },
            title = { Text("允许工具调用？") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(req.title.ifBlank { "Agent 请求执行工具" }, fontWeight = FontWeight.Medium)
                    if (req.kind.isNotBlank()) Text("类型：${req.kind}", fontSize = 12.sp)
                    if (req.toolCallId.isNotBlank()) Text("调用：${req.toolCallId}", fontSize = 11.sp)
                }
            },
            confirmButton = {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    req.options.forEach { opt ->
                        val label = opt.name.ifBlank { opt.optionId }
                        if (opt.kind.startsWith("reject") || opt.optionId.contains("deny", true)) {
                            OutlinedButton(onClick = {
                                val h = handle
                                if (h > 0L) {
                                    scope.launch(Dispatchers.IO) {
                                        AcpNative.permission(h, req.requestId, opt.optionId)
                                    }
                                }
                                pendingPermissions.removeAt(0)
                            }) { Text(label) }
                        } else {
                            Button(onClick = {
                                val h = handle
                                if (h > 0L) {
                                    scope.launch(Dispatchers.IO) {
                                        AcpNative.permission(h, req.requestId, opt.optionId)
                                    }
                                }
                                pendingPermissions.removeAt(0)
                            }) { Text(label) }
                        }
                    }
                }
            },
            dismissButton = {
                TextButton(onClick = {
                    val h = handle
                    if (h > 0L) {
                        scope.launch(Dispatchers.IO) {
                            AcpNative.permission(h, req.requestId, null)
                        }
                    }
                    pendingPermissions.removeAt(0)
                }) { Text("拒绝/取消") }
            },
        )
    }

    // 登录引导弹窗：API Key → 设备码/二维码 → 首次 OAuth 跳系统浏览器
    if (showLogin) {
        AlertDialog(
            onDismissRequest = { if (!loginBusy) showLogin = false },
            title = { Text("登录 $agentName") },
            text = {
                Column(
                    modifier = Modifier
                        .height(360.dp)
                        .verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = if (authenticated) "已完成认证；可关闭此窗口继续对话。" else
                            "按 Agent 支持的登录方式完成认证。状态只写入 ~/.zhengdao/acp-login-$appId.json（权限 0600）。",
                        fontSize = 11.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (authMethods.isEmpty()) {
                        Text("该 Agent 未声明登录方式，可直接发送消息。", fontSize = 12.sp)
                    }
                    authMethods.forEach { m ->
                        val fingerprint = (m.id + " " + m.name + " " + m.kindOrEmpty()).lowercase()
                        Surface(
                            shape = RoundedCornerShape(10.dp),
                            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
                            color = MaterialTheme.colorScheme.surface,
                        ) {
                            Column(
                                modifier = Modifier.padding(10.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(
                                    text = m.name.ifBlank { m.id },
                                    fontWeight = FontWeight.Medium,
                                    fontSize = 14.sp,
                                )
                                if (m.description.isNotBlank()) {
                                    Text(m.description, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                                when {
                                    fingerprint.contains("api") || fingerprint.contains("key") -> {
                                        Text("API Key 方式", fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                                        OutlinedTextField(
                                            value = if (apiKeyInput.isNotEmpty()) apiKeyInput else savedApiKey,
                                            onValueChange = { apiKeyInput = it },
                                            label = { Text("API Key") },
                                            singleLine = true,
                                            modifier = Modifier.fillMaxWidth(),
                                        )
                                        Button(
                                            enabled = !loginBusy && (apiKeyInput.ifBlank { savedApiKey }).isNotBlank(),
                                            onClick = {
                                                val key = apiKeyInput.ifBlank { savedApiKey }.trim()
                                                loginBusy = true
                                                loginNotice = null
                                                saveLoginState(m.id, key, oauthOpened, auth = false)
                                                val h = handle
                                                if (h <= 0L || !AcpNative.authenticate(h, m.id)) {
                                                    loginBusy = false
                                                    loginNotice = "发送认证请求失败（请确认已保存 Key 后重试）"
                                                }
                                            },
                                        ) { Text("保存 Key 并认证") }
                                    }
                                    fingerprint.contains("oauth") || fingerprint.contains("browser") -> {
                                        Text("首次 OAuth 会跳一次系统浏览器，完成后返回本页。", fontSize = 11.sp)
                                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                            if (m.url.isNotBlank()) {
                                                Button(
                                                    enabled = !loginBusy,
                                                    onClick = {
                                                        if (!oauthOpened) {
                                                            saveLoginState(m.id, "", oauth = true, auth = false)
                                                            openUrl(m.url)
                                                        } else {
                                                            Toast.makeText(context, "已跳转过浏览器；如未登录请手动重新打开", Toast.LENGTH_SHORT).show()
                                                            openUrl(m.url)
                                                        }
                                                    },
                                                ) { Text(if (oauthOpened) "再次打开浏览器" else "打开浏览器 OAuth") }
                                            }
                                            OutlinedButton(
                                                enabled = !loginBusy,
                                                onClick = {
                                                    loginBusy = true
                                                    loginNotice = null
                                                    saveLoginState(m.id, "", oauth = true, auth = false)
                                                    val h = handle
                                                    if (h <= 0L || !AcpNative.authenticate(h, m.id)) {
                                                        loginBusy = false
                                                        loginNotice = "发送认证请求失败"
                                                    }
                                                },
                                            ) { Text("我已登录，继续") }
                                        }
                                        if (m.url.isBlank()) {
                                            Text("该 Agent 未提供浏览器地址：请在终端完成 OAuth 后回来点「我已登录，继续」。", fontSize = 11.sp)
                                        }
                                    }
                                    else -> {
                                        Text("设备码 / 二维码或其它认证方式", fontSize = 11.sp, color = MaterialTheme.colorScheme.primary)
                                        Text(
                                            "请先在下方开始认证，按 Agent 提示复制设备码或二维码到浏览器完成登录；完成后返回本页。",
                                            fontSize = 11.sp,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                            if (m.url.isNotBlank()) {
                                                OutlinedButton(onClick = { openUrl(m.url) }) { Text("打开登录页") }
                                            }
                                            Button(
                                                enabled = !loginBusy,
                                                onClick = {
                                                    loginBusy = true
                                                    loginNotice = null
                                                    saveLoginState(m.id, "", oauth = false, auth = false)
                                                    val h = handle
                                                    if (h <= 0L || !AcpNative.authenticate(h, m.id)) {
                                                        loginBusy = false
                                                        loginNotice = "发送认证请求失败"
                                                    }
                                                },
                                            ) { Text("开始认证") }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    loginNotice?.let { msg ->
                        Text(
                            text = msg,
                            fontSize = 12.sp,
                            color = if (msg.startsWith("认证失败") || msg.contains("失败")) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                        )
                    }
                    if (loginBusy) {
                        Text("等待 Agent 响应认证…", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showLogin = false }, enabled = !loginBusy) { Text("关闭") }
            },
        )
    }
}

private fun AcpNative.AuthMethod.kindOrEmpty(): String = ""

@Composable
private fun Bubble(text: String, user: Boolean) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = if (user) Arrangement.End else Arrangement.Start,
    ) {
        Surface(
            shape = RoundedCornerShape(12.dp),
            color = if (user) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceVariant,
            modifier = Modifier.fillMaxWidth(0.88f),
        ) {
            Text(
                text = text,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                fontSize = 13.sp,
                color = if (user) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun CollapsibleCard(title: String, body: String, accent: Color) {
    var expanded by remember { mutableStateOf(false) }
    Surface(
        shape = RoundedCornerShape(10.dp),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        color = MaterialTheme.colorScheme.surface,
        modifier = Modifier
            .fillMaxWidth()
            .clickable { expanded = !expanded },
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = title,
                    color = accent,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.weight(1f),
                    maxLines = 2,
                )
                Text(
                    text = if (expanded) "收起" else "展开",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                )
            }
            if (expanded) {
                Text(
                    text = body,
                    fontSize = 11.sp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}