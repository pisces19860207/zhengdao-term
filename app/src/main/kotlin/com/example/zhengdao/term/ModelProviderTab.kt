// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.zhengdao.terminal.ProviderStore
import com.example.zhengdao.ui.AgentRepository
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val PROVIDER_APPS = listOf(
    "claude" to "Claude Code",
    "codex" to "Codex",
    "gemini" to "Gemini",
    "kimi" to "Kimi",
    "qwen" to "Qwen",
    "dsh" to "DSH",
)

private fun appLabel(app: String): String =
    PROVIDER_APPS.firstOrNull { it.first == app }?.second ?: app

private fun maskKey(key: String): String = when {
    key.isEmpty() -> "（未填写）"
    key.length <= 8 -> "••••"
    else -> key.take(3) + "…" + key.takeLast(4)
}

@Composable
internal fun ModelProviderTab() {
    val context = LocalContext.current
    val home = remember { AgentRepository.homeDir(context) }
    val scope = rememberCoroutineScope()

    var app by remember { mutableStateOf("claude") }
    var providers by remember { mutableStateOf<List<ProviderStore.Provider>?>(null) }
    var refresh by remember { mutableIntStateOf(0) }
    var notice by remember { mutableStateOf<String?>(null) }
    var noticeError by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var showAdd by remember { mutableStateOf(false) }
    var deleteTarget by remember { mutableStateOf<ProviderStore.Provider?>(null) }

    fun report(msg: String, error: Boolean = false) {
        notice = msg
        noticeError = error
    }

    LaunchedEffect(refresh) {
        val loaded = withContext(Dispatchers.IO) { ProviderStore.list(home) }
        providers = loaded
        if (loaded == null && notice == null) {
            report("原生核心不可用，无法读取供应商配置", error = true)
        }
    }

    val current = providers?.filter { it.app == app } ?: emptyList()
    val active = current.firstOrNull { it.active }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "模型 / 供应商",
                    color = MaterialTheme.colorScheme.onBackground,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = "读写各家 CLI 配置；切换前自动备份，写入前校验格式并原子替换。",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                )
            }
            ZdCompactButton(
                text = "刷新",
                onClick = { refresh++ },
                small = true,
                height = 30.dp,
            )
        }
        Spacer(Modifier.height(6.dp))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            PROVIDER_APPS.forEach { (id, label) ->
                val selected = app == id
                Column(
                    modifier = Modifier
                        .background(
                            if (selected) MaterialTheme.colorScheme.primary
                            else MaterialTheme.colorScheme.surfaceVariant,
                            RoundedCornerShape(8.dp),
                        )
                        .clickable {
                            app = id
                            notice = null
                        }
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = label,
                        color = if (selected) MaterialTheme.colorScheme.onPrimary
                        else MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 12.sp,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                    )
                }
            }
        }
        Spacer(Modifier.height(8.dp))

        val configRel = current.firstOrNull()?.configRel ?: appConfigRel(app)
        Text(
            text = "目标配置：~/$configRel" +
                (if (current.any { it.configExists }) "（已存在，切换前备份）" else "（尚未创建）"),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 11.sp,
        )
        if (active != null) {
            Text(
                text = "当前启用：${active.name}（${active.model}）",
                color = MaterialTheme.colorScheme.primary,
                fontSize = 12.sp,
                modifier = Modifier.padding(top = 2.dp),
            )
        } else {
            Text(
                text = "当前未通过本页设置启用供应商",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 12.sp,
                modifier = Modifier.padding(top = 2.dp),
            )
        }
        notice?.let {
            Text(
                text = it,
                color = if (noticeError) MaterialTheme.colorScheme.error
                else MaterialTheme.colorScheme.primary,
                fontSize = 12.sp,
                modifier = Modifier.padding(top = 4.dp),
            )
        }
        Spacer(Modifier.height(10.dp))

        when {
            providers == null -> Text(
                text = "供应商数据不可用（fail-closed）",
                color = MaterialTheme.colorScheme.error,
                fontSize = 12.sp,
            )
            current.isEmpty() -> Text(
                text = "还没有为 ${appLabel(app)} 添加供应商。点击下方「新增供应商」填写 base_url / api_key / model。",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 12.sp,
                modifier = Modifier.padding(vertical = 6.dp),
            )
            else -> current.forEach { p ->
                ProviderCard(
                    provider = p,
                    busy = busy,
                    onSwitch = {
                        if (!busy) {
                            busy = true
                            report("正在切换到 ${p.name}…")
                            scope.launch {
                                val res = withContext(Dispatchers.IO) {
                                    ProviderStore.switch(home, p.app, p.id)
                                }
                                busy = false
                                if (res == null) {
                                    report("切换失败：请检查输入或查看现有配置格式是否损坏", error = true)
                                } else {
                                    val backup = res.lines().firstOrNull { it.startsWith("backup\t") }
                                        ?.removePrefix("backup\t")?.takeIf { it != "-" }
                                    report("已切换到 ${p.name}" + (backup?.let { "，原配置已备份到 ${it.substringAfterLast('/')}" } ?: ""))
                                }
                                refresh++
                            }
                        }
                    },
                    onDelete = { deleteTarget = p },
                )
                Spacer(Modifier.height(8.dp))
            }
        }

        Spacer(Modifier.height(4.dp))
        Button(
            onClick = { showAdd = true },
            enabled = providers != null && !busy,
        ) {
            Text("新增供应商")
        }
        Spacer(Modifier.height(24.dp))
    }

    if (showAdd) {
        AddProviderDialog(
            app = app,
            onDismiss = { showAdd = false },
            onSave = { id, name, baseUrl, apiKey, model ->
                busy = true
                scope.launch {
                    val ok = withContext(Dispatchers.IO) {
                        ProviderStore.put(home, app, id, name, baseUrl, apiKey, model)
                    }
                    busy = false
                    if (ok) {
                        showAdd = false
                        report("已保存 ${name}（${appLabel(app)}）")
                        refresh++
                    } else {
                        showAdd = false
                        report("保存失败：请检查 id（字母数字 . _ -）、base_url（http/https）、model 非空", error = true)
                    }
                }
            },
        )
    }

    deleteTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { deleteTarget = null },
            title = { Text("删除供应商 ${target.name}？") },
            text = { Text("只删除本页保存的供应商档案，不会回滚已写入的配置文件。") },
            confirmButton = {
                ZdCompactButton(
                    text = "删除",
                    primary = true,
                    danger = true,
                    onClick = {
                        deleteTarget = null
                        if (!busy) {
                            busy = true
                            scope.launch {
                                val ok = withContext(Dispatchers.IO) {
                                    ProviderStore.delete(home, target.app, target.id)
                                }
                                busy = false
                                if (ok) {
                                    report("已删除 ${target.name}")
                                } else {
                                    report("删除失败：当前启用的供应商不能删除", error = true)
                                }
                                refresh++
                            }
                        }
                    },
                )
            },
            dismissButton = {
                ZdCompactButton(text = "取消", onClick = { deleteTarget = null })
            },
        )
    }
}

private fun appConfigRel(app: String): String = when (app) {
    "claude" -> ".claude/settings.json"
    "codex" -> ".codex/config.toml"
    "gemini" -> ".gemini/settings.json"
    "kimi" -> ".kimi/config.toml"
    "qwen" -> ".qwen/settings.json"
    "dsh" -> ".dsh/config.json"
    else -> ""
}

@Composable
private fun ProviderCard(
    provider: ProviderStore.Provider,
    busy: Boolean,
    onSwitch: () -> Unit,
    onDelete: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surface, RoundedCornerShape(10.dp))
            .border(
                BorderStroke(
                    1.dp,
                    if (provider.active) MaterialTheme.colorScheme.primary
                    else MaterialTheme.colorScheme.outlineVariant,
                ),
                RoundedCornerShape(10.dp),
            )
            .padding(10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = provider.name,
                color = MaterialTheme.colorScheme.onBackground,
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = if (provider.active) "当前启用" else "未启用",
                color = if (provider.active) MaterialTheme.colorScheme.primary
                else MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 11.sp,
            )
        }
        Spacer(Modifier.height(4.dp))
        Text(
            text = "base_url: ${provider.baseUrl}",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 12.sp,
        )
        Text(
            text = "model: ${provider.model} · api_key: ${maskKey(provider.apiKey)}",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 12.sp,
        )
        Spacer(Modifier.height(6.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            ZdCompactButton(
                text = if (provider.active) "已启用" else "切换",
                onClick = onSwitch,
                enabled = !provider.active && !busy,
                primary = true,
                height = 34.dp,
            )
            ZdCompactButton(
                text = "删除",
                onClick = onDelete,
                enabled = !provider.active && !busy,
                danger = true,
                height = 34.dp,
            )
        }
    }
}

@Composable
private fun AddProviderDialog(
    app: String,
    onDismiss: () -> Unit,
    onSave: (id: String, name: String, baseUrl: String, apiKey: String, model: String) -> Unit,
) {
    var id by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var baseUrl by remember { mutableStateOf("") }
    var apiKey by remember { mutableStateOf("") }
    var model by remember { mutableStateOf("") }
    var localError by remember { mutableStateOf<String?>(null) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("新增供应商 · ${appLabel(app)}") },
        text = {
            Column(
                verticalArrangement = Arrangement.spacedBy(6.dp),
                modifier = Modifier.verticalScroll(rememberScrollState()),
            ) {
                OutlinedTextField(
                    value = id,
                    onValueChange = { id = it },
                    label = { Text("id（字母数字 . _ -）") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("显示名称") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = baseUrl,
                    onValueChange = { baseUrl = it },
                    label = { Text("base_url（https://…）") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = apiKey,
                    onValueChange = { apiKey = it },
                    label = { Text("api_key（本地无鉴权可留空）") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = model,
                    onValueChange = { model = it },
                    label = { Text("model") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                localError?.let {
                    Text(it, color = MaterialTheme.colorScheme.error, fontSize = 11.sp)
                }
            }
        },
        confirmButton = {
            ZdCompactButton(
                text = "保存",
                primary = true,
                onClick = {
                    val err = when {
                        id.isBlank() -> "请填写 id"
                        name.isBlank() -> "请填写显示名称"
                        !(baseUrl.startsWith("https://") || baseUrl.startsWith("http://")) ->
                            "base_url 必须以 http:// 或 https:// 开头"
                        model.isBlank() -> "请填写 model"
                        else -> null
                    }
                    if (err != null) {
                        localError = err
                    } else {
                        localError = null
                        onSave(id.trim(), name.trim(), baseUrl.trim(), apiKey, model.trim())
                    }
                },
            )
        },
        dismissButton = {
            ZdCompactButton(text = "取消", onClick = onDismiss)
        },
    )
}