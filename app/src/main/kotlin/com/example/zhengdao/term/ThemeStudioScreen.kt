// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.zhengdao.terminal.AppSkin
import com.example.zhengdao.terminal.ReadabilityLevel
import com.example.zhengdao.terminal.ShellTokens
import com.example.zhengdao.terminal.SkinColor
import com.example.zhengdao.terminal.SkinReadabilityCheck
import com.example.zhengdao.terminal.SkinTexturePattern
import com.example.zhengdao.terminal.SkinTextureSpec
import com.example.zhengdao.terminal.Skins
import com.example.zhengdao.terminal.TerminalBackgroundSpec
import com.example.zhengdao.terminal.TerminalTokens
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** 内置皮肤的资源名；自定义皮肤直接用用户起的名字。 */
internal fun builtInSkinNameRes(id: String): Int? = when (id) {
    Skins.ID_CLASSIC -> R.string.term_settings_theme_classic
    Skins.ID_AMBER -> R.string.term_settings_theme_amber
    Skins.ID_GREEN -> R.string.term_settings_theme_green
    Skins.ID_SYSTEM -> R.string.term_settings_theme_system
    Skins.ID_DAYLIGHT -> R.string.term_settings_theme_daylight
    Skins.ID_APPLE -> R.string.term_settings_theme_apple
    else -> null
}

@Composable
internal fun SkinReadabilityBadge(
    level: ReadabilityLevel,
    modifier: Modifier = Modifier,
) {
    val c = MaterialTheme.colorScheme
    val (container, content, labelRes) = when (level) {
        ReadabilityLevel.EXCELLENT -> Triple(c.tertiaryContainer, c.onTertiaryContainer, R.string.term_settings_readability_excellent)
        ReadabilityLevel.GOOD -> Triple(c.primaryContainer, c.onPrimaryContainer, R.string.term_settings_readability_good)
        ReadabilityLevel.NEEDS_ADJUST -> Triple(c.errorContainer, c.onErrorContainer, R.string.term_settings_readability_needs)
    }
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(999.dp),
        color = container,
    ) {
        Text(
            text = stringResource(labelRes),
            style = MaterialTheme.typography.labelSmall,
            color = content,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp),
        )
    }
}

/**
 * 主题工坊的小预览卡：壳背景 + 主色按钮 + 两行终端示例（含真实选区与光标）。
 * 颜色全部直接取 [skin]，不是 Material 当前主题，所以能如实预览尚未保存的自定义配色。
 */
@Composable
internal fun SkinPreviewCard(
    skin: AppSkin,
    label: String,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val shell = skin.shell
    val terminal = skin.terminal
    Surface(
        modifier = modifier.selectable(
            selected = selected,
            role = Role.RadioButton,
            onClick = onClick,
        ),
        shape = RoundedCornerShape(12.dp),
        color = Color(shell.surface),
        border = BorderStroke(
            if (selected) 2.dp else 1.dp,
            if (selected) Color(shell.primary) else Color(shell.outlineVariant),
        ),
        tonalElevation = 0.dp,
    ) {
        Column(
            modifier = Modifier.padding(6.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(6.dp))
                    .background(Color(shell.background))
                    .skinTextureBackground(skin)
                    .padding(horizontal = 6.dp, vertical = 3.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "Aa",
                    color = Color(shell.onBackground),
                    fontSize = 9.sp,
                    fontWeight = FontWeight.Bold,
                )
                Spacer(Modifier.weight(1f))
                Box(
                    modifier = Modifier
                        .width(16.dp)
                        .height(5.dp)
                        .clip(RoundedCornerShape(999.dp))
                        .background(Color(shell.primary)),
                )
            }
            TerminalBackgroundSurface(
                imageName = skin.terminalBackground.imageName,
                scrim = skin.terminalBackground.scrim,
                backgroundColor = Color(terminal.background),
                maxDimensionPx = 320,
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(6.dp)),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 6.dp, vertical = 4.dp),
                    verticalArrangement = Arrangement.spacedBy(1.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            text = ">_",
                            color = Color(terminal.cursor),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 8.sp,
                        )
                        Spacer(Modifier.width(3.dp))
                        Text(
                            text = "ls",
                            color = Color(terminal.foreground),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 8.sp,
                        )
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(2.dp))
                                .background(Color(terminal.selection))
                                .padding(horizontal = 2.dp),
                        ) {
                            Text(
                                text = "README",
                                color = Color(terminal.foreground),
                                fontFamily = FontFamily.Monospace,
                                fontSize = 8.sp,
                            )
                        }
                        Spacer(Modifier.width(2.dp))
                        Box(
                            modifier = Modifier
                                .width(3.dp)
                                .height(8.dp)
                                .background(Color(terminal.cursor), RoundedCornerShape(1.dp)),
                        )
                    }
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = label,
                    style = MaterialTheme.typography.labelSmall,
                    color = Color(shell.onSurface),
                    fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (selected) {
                    Spacer(Modifier.width(4.dp))
                    Text(
                        text = stringResource(R.string.term_settings_theme_selected),
                        style = MaterialTheme.typography.labelSmall,
                        color = Color(shell.primary),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

/** 设置页里的主题编辑页：顶部实时预览 + 可读性护栏 + 整体/壳面/终端三组调色。 */
@Composable
internal fun SkinEditorScreen(
    initial: AppSkin,
    onCancel: () -> Unit,
    onSave: (AppSkin) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var skin by remember(initial) { mutableStateOf(initial) }
    var nameInput by remember(initial.id) { mutableStateOf(initial.name) }
    var tab by remember { mutableStateOf(0) }
    var ansiIndex by remember(initial.id) { mutableStateOf(0) }
    var fixedOnce by remember(initial.id) { mutableStateOf(false) }
    var bgBusy by remember { mutableStateOf(false) }
    var bgFailed by remember { mutableStateOf(false) }
    val defaultName = stringResource(R.string.term_settings_theme_default_name)
    val readability = remember(skin) { SkinReadabilityCheck.evaluate(skin) }

    fun currentName() = nameInput.trim().ifBlank { defaultName }.take(24)
    fun cancelEditor() {
        SkinBackgrounds.prune(context, SkinStore.customSkins(context).map { it.terminalBackground.imageName })
        onCancel()
    }

    val bgPicker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        bgBusy = true
        bgFailed = false
        scope.launch {
            val picked = withContext(Dispatchers.IO) { SkinBackgrounds.importFromUri(context, uri) }
            bgBusy = false
            if (picked == null) {
                bgFailed = true
            } else {
                skin = skin.copy(
                    terminalBackground = skin.terminalBackground
                        .copy(imageName = picked)
                        .sanitized(),
                )
            }
        }
    }

    BackHandler { cancelEditor() }

    Column(modifier = Modifier.fillMaxSize()) {
        ZdTopBar(
            title = stringResource(R.string.term_settings_theme_editor_title),
            subtitle = skin.name,
            onBack = { cancelEditor() },
            backLabel = stringResource(R.string.term_settings_back),
            actions = {
                ZdCompactButton(
                    text = stringResource(R.string.term_settings_theme_save),
                    onClick = { onSave(skin.copy(name = currentName())) },
                    small = true,
                    height = 32.dp,
                )
            },
        )
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(start = 12.dp, end = 12.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            ZdCard {
                ZdSectionHeader(title = stringResource(R.string.term_settings_theme_preview))
                SkinLargePreview(skin = skin)
            }

            ZdCard {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = stringResource(R.string.term_settings_theme_preview),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.weight(1f),
                    )
                    SkinReadabilityBadge(level = readability.level)
                }
                Text(
                    text = stringResource(
                        R.string.term_settings_readability_summary,
                        formatRatio(readability.bodyMin),
                        formatRatio(readability.secondaryMin),
                        formatRatio(readability.terminalForeground),
                        formatRatio(readability.ansiMainMin),
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = stringResource(
                        if (readability.level == ReadabilityLevel.EXCELLENT) {
                            R.string.term_settings_readability_hint_ok
                        } else {
                            R.string.term_settings_readability_hint_adjust
                        },
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (readability.level != ReadabilityLevel.EXCELLENT) {
                    OutlinedButton(
                        onClick = {
                            skin = SkinReadabilityCheck.repair(skin)
                            fixedOnce = true
                        },
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text(stringResource(R.string.term_settings_theme_fix))
                    }
                }
                if (fixedOnce && readability.level == ReadabilityLevel.EXCELLENT) {
                    Text(
                        text = stringResource(R.string.term_settings_theme_fixed),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.tertiary,
                    )
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                StudioTabButton(
                    text = stringResource(R.string.term_settings_theme_tab_overall),
                    selected = tab == 0,
                    modifier = Modifier.weight(1f),
                    onClick = { tab = 0 },
                )
                StudioTabButton(
                    text = stringResource(R.string.term_settings_theme_tab_shell),
                    selected = tab == 1,
                    modifier = Modifier.weight(1f),
                    onClick = { tab = 1 },
                )
                StudioTabButton(
                    text = stringResource(R.string.term_settings_theme_tab_terminal),
                    selected = tab == 2,
                    modifier = Modifier.weight(1f),
                    onClick = { tab = 2 },
                )
            }

            when (tab) {
                0 -> ZdCard {
                    OutlinedTextField(
                        value = nameInput,
                        onValueChange = { nameInput = it.take(24) },
                        label = { Text(stringResource(R.string.term_settings_theme_name)) },
                        placeholder = { Text(stringResource(R.string.term_settings_theme_name_hint)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(12.dp),
                    )
                    Text(
                        text = stringResource(R.string.term_settings_theme_mode),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        StudioTabButton(
                            text = stringResource(R.string.term_settings_theme_mode_light),
                            selected = !skin.dark,
                            modifier = Modifier.weight(1f),
                            onClick = { skin = skin.copy(dark = false) },
                        )
                        StudioTabButton(
                            text = stringResource(R.string.term_settings_theme_mode_dark),
                            selected = skin.dark,
                            modifier = Modifier.weight(1f),
                            onClick = { skin = skin.copy(dark = true) },
                        )
                    }
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 4.dp)
                            .height(1.dp)
                            .background(MaterialTheme.colorScheme.outlineVariant),
                    )
                    TextureEditor(skin = skin, onChange = { skin = it })
                }

                1 -> ZdCard {
                    Text(
                        text = stringResource(R.string.term_settings_theme_shell_presets),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    SkinPresetRow(
                        skins = Skins.builtIns,
                        swatchOf = { listOf(it.shell.background, it.shell.primary, it.shell.surface) },
                        onPick = { preset ->
                            skin = skin.copy(shell = preset.shell, dark = preset.dark)
                        },
                    )
                    Text(
                        text = stringResource(R.string.term_settings_theme_shell_auto_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    SHELL_FIELDS.forEach { field ->
                        ColorFieldRow(
                            label = stringResource(field.labelRes),
                            color = field.get(skin),
                            onChange = { skin = field.update(skin, it) },
                        )
                    }
                }

                else -> ZdCard {
                    Text(
                        text = stringResource(R.string.term_settings_theme_terminal_presets),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    SkinPresetRow(
                        skins = Skins.builtIns,
                        swatchOf = { listOf(it.terminal.background, it.terminal.foreground, it.terminal.cursor) },
                        onPick = { preset ->
                            skin = skin.copy(terminal = preset.terminal)
                        },
                    )
                    Text(
                        text = stringResource(R.string.term_settings_theme_terminal_auto_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    TERMINAL_FIELDS.forEach { field ->
                        ColorFieldRow(
                            label = stringResource(field.labelRes),
                            color = field.get(skin),
                            onChange = { skin = field.update(skin, it) },
                        )
                    }
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 4.dp)
                            .height(1.dp)
                            .background(MaterialTheme.colorScheme.outlineVariant),
                    )
                    TerminalBackgroundEditor(
                        skin = skin,
                        busy = bgBusy,
                        error = bgFailed,
                        onPick = {
                            bgFailed = false
                            bgPicker.launch(
                                PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly),
                            )
                        },
                        onRemove = {
                            bgFailed = false
                            skin = skin.copy(
                                terminalBackground = skin.terminalBackground.copy(imageName = null).sanitized(),
                            )
                        },
                        onChange = { skin = it },
                    )
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 4.dp)
                            .height(1.dp)
                            .background(MaterialTheme.colorScheme.outlineVariant),
                    )
                    AnsiPaletteEditor(
                        skin = skin,
                        selectedIndex = ansiIndex,
                        onSelectIndex = { ansiIndex = it },
                        onChange = { skin = it },
                    )
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                ZdCompactButton(
                    text = stringResource(R.string.common_cancel),
                    onClick = { cancelEditor() },
                    modifier = Modifier.weight(1f),
                )
                ZdCompactButton(
                    text = stringResource(R.string.term_settings_theme_save),
                    onClick = { onSave(skin.copy(name = currentName())) },
                    modifier = Modifier.weight(1f),
                    primary = true,
                )
            }
        }
    }
}

@Composable
private fun SkinLargePreview(skin: AppSkin) {
    val shell = skin.shell
    val terminal = skin.terminal
    Surface(
        color = Color(shell.background),
        shape = RoundedCornerShape(16.dp),
        border = BorderStroke(1.dp, Color(shell.outlineVariant)),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Box(modifier = Modifier.fillMaxWidth().skinTextureBackground(skin)) {
            Column(
                modifier = Modifier.padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = "Aa",
                    color = Color(shell.onBackground),
                    style = MaterialTheme.typography.titleLarge,
                )
                Spacer(Modifier.weight(1f))
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(Color(shell.primary))
                        .padding(horizontal = 12.dp, vertical = 5.dp),
                ) {
                    Text(
                        text = "OK",
                        color = Color(shell.onPrimary),
                        style = MaterialTheme.typography.labelSmall,
                    )
                }
            }
            Surface(
                color = Color(shell.surface),
                shape = RoundedCornerShape(12.dp),
                border = BorderStroke(1.dp, Color(shell.outlineVariant)),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        text = "Zhengdao",
                        color = Color(shell.onSurface),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Text(
                        text = "subtitle sample",
                        color = Color(shell.onSurfaceVariant),
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Box(
                        modifier = Modifier
                            .padding(top = 4.dp)
                            .clip(RoundedCornerShape(999.dp))
                            .background(Color(shell.primaryContainer))
                            .padding(horizontal = 8.dp, vertical = 3.dp),
                    ) {
                        Text(
                            text = "tag",
                            color = Color(shell.onPrimaryContainer),
                            style = MaterialTheme.typography.labelSmall,
                        )
                    }
                }
            }
            TerminalBackgroundSurface(
                imageName = skin.terminalBackground.imageName,
                scrim = skin.terminalBackground.scrim,
                backgroundColor = Color(terminal.background),
                maxDimensionPx = 1200,
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp)),
            ) {
                Column(
                    modifier = Modifier.padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            text = ">_",
                            color = Color(terminal.cursor),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                        )
                        Spacer(Modifier.width(4.dp))
                        Text(
                            text = "ls -la",
                            color = Color(terminal.foreground),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                        )
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(3.dp))
                                .background(Color(terminal.selection))
                                .padding(horizontal = 3.dp, vertical = 1.dp),
                        ) {
                            Text(
                                text = "README.md",
                                color = Color(terminal.foreground),
                                fontFamily = FontFamily.Monospace,
                                fontSize = 12.sp,
                            )
                        }
                        Spacer(Modifier.width(3.dp))
                        Box(
                            modifier = Modifier
                                .width(6.dp)
                                .height(14.dp)
                                .background(Color(terminal.cursor), RoundedCornerShape(1.dp)),
                        )
                    }
                }
            }
        }
    }
}
}

@Composable
private fun SkinPresetRow(
    skins: List<AppSkin>,
    swatchOf: (AppSkin) -> List<Int>,
    onPick: (AppSkin) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        skins.forEach { preset ->
            Surface(
                modifier = Modifier
                    .width(104.dp)
                    .clickable { onPick(preset) },
                shape = RoundedCornerShape(12.dp),
                color = MaterialTheme.colorScheme.surfaceVariant,
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            ) {
                Column(
                    modifier = Modifier.padding(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        swatchOf(preset).forEach { argb ->
                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .height(18.dp)
                                    .clip(RoundedCornerShape(3.dp))
                                    .background(Color(argb))
                                    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(3.dp)),
                            )
                        }
                    }
                    Text(
                        text = builtInSkinNameRes(preset.id)?.let { stringResource(it) } ?: preset.name,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun StudioTabButton(
    text: String,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val shape = RoundedCornerShape(10.dp)
    if (selected) {
        Button(
            onClick = onClick,
            modifier = modifier.height(36.dp),
            shape = shape,
            contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 6.dp, vertical = 4.dp),
        ) {
            Text(text = text, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    } else {
        OutlinedButton(
            onClick = onClick,
            modifier = modifier.height(36.dp),
            shape = shape,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 6.dp, vertical = 4.dp),
        ) {
            Text(text = text, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun TerminalBackgroundEditor(
    skin: AppSkin,
    busy: Boolean,
    error: Boolean,
    onPick: () -> Unit,
    onRemove: () -> Unit,
    onChange: (AppSkin) -> Unit,
) {
    val background = skin.terminalBackground.sanitized()
    val hasImage = background.hasImage
    Text(
        text = stringResource(R.string.term_settings_theme_bg_title),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Text(
        text = stringResource(R.string.term_settings_theme_bg_hint),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    if (hasImage) {
        TerminalBackgroundSurface(
            imageName = background.imageName,
            scrim = background.scrim,
            backgroundColor = Color(skin.terminal.background),
            maxDimensionPx = 720,
            modifier = Modifier
                .fillMaxWidth()
                .height(92.dp)
                .clip(RoundedCornerShape(10.dp)),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = ">_ ls -la",
                    color = Color(skin.terminal.foreground),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                )
                Text(
                    text = "README.md  src/",
                    color = Color(skin.terminal.foreground),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                )
            }
        }
    } else {
        Text(
            text = stringResource(R.string.term_settings_theme_bg_none),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        ZdCompactButton(
            text = stringResource(
                if (hasImage) R.string.term_settings_theme_bg_change else R.string.term_settings_theme_bg_pick,
            ),
            onClick = onPick,
            enabled = !busy,
            modifier = Modifier.weight(1f),
        )
        if (hasImage) {
            ZdCompactButton(
                text = stringResource(R.string.term_settings_theme_bg_remove),
                onClick = onRemove,
                enabled = !busy,
                modifier = Modifier.weight(1f),
            )
        }
    }
    if (error) {
        Text(
            text = stringResource(R.string.term_settings_theme_bg_pick_failed),
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.error,
        )
    }
    if (hasImage) {
        val percent = (background.scrim * 100f).roundToInt()
        Text(
            text = stringResource(R.string.term_settings_theme_bg_scrim, percent),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Slider(
            value = background.scrim,
            onValueChange = { value ->
                onChange(
                    skin.copy(
                        terminalBackground = skin.terminalBackground.copy(scrim = value).sanitized(),
                    ),
                )
            },
            valueRange = 0f..TerminalBackgroundSpec.MAX_SCRIM,
            modifier = Modifier.fillMaxWidth(),
        )
        Text(
            text = stringResource(R.string.term_settings_theme_bg_scrim_hint),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun TextureEditor(
    skin: AppSkin,
    onChange: (AppSkin) -> Unit,
) {
    Text(
        text = stringResource(R.string.term_settings_theme_texture_title),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Text(
        text = stringResource(R.string.term_settings_theme_texture_hint),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        TEXTURE_OPTIONS.forEach { (pattern, labelRes) ->
            StudioTabButton(
                text = stringResource(labelRes),
                selected = skin.texture.pattern == pattern,
                modifier = Modifier.width(66.dp),
                onClick = {
                    val opacity = when {
                        pattern == SkinTexturePattern.NONE -> 0f
                        skin.texture.opacity <= 0f -> SkinTextureSpec.DEFAULT_OPACITY
                        else -> skin.texture.opacity
                    }
                    onChange(skin.copy(texture = SkinTextureSpec(pattern, opacity).sanitized()))
                },
            )
        }
    }
    val percent = (skin.texture.opacity.coerceIn(0f, SkinTextureSpec.MAX_OPACITY) * 100f).roundToInt()
    Text(
        text = stringResource(R.string.term_settings_theme_texture_opacity, percent),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Slider(
        value = skin.texture.opacity.coerceIn(0f, SkinTextureSpec.MAX_OPACITY),
        onValueChange = { value ->
            onChange(skin.copy(texture = skin.texture.copy(opacity = value).sanitized()))
        },
        valueRange = 0f..SkinTextureSpec.MAX_OPACITY,
        enabled = skin.texture.pattern != SkinTexturePattern.NONE,
        modifier = Modifier.fillMaxWidth(),
    )
}

@Composable
private fun AnsiPaletteEditor(
    skin: AppSkin,
    selectedIndex: Int,
    onSelectIndex: (Int) -> Unit,
    onChange: (AppSkin) -> Unit,
) {
    Text(
        text = stringResource(R.string.term_settings_theme_ansi_title),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Text(
        text = stringResource(
            if (skin.terminal.ansiManual) {
                R.string.term_settings_theme_ansi_manual_hint
            } else {
                R.string.term_settings_theme_terminal_auto_hint
            },
        ),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (row in 0 until 4) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                for (col in 0 until 4) {
                    val index = row * 4 + col
                    val argb = skin.terminal.ansi.getOrElse(index) { skin.terminal.foreground }
                    val selected = index == selectedIndex
                    Surface(
                        modifier = Modifier
                            .weight(1f)
                            .height(36.dp)
                            .selectable(
                                selected = selected,
                                role = Role.RadioButton,
                                onClick = { onSelectIndex(index) },
                            ),
                        shape = RoundedCornerShape(8.dp),
                        color = Color(argb),
                        border = BorderStroke(
                            if (selected) 2.dp else 1.dp,
                            if (selected) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.45f)
                            },
                        ),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Text(
                                text = index.toString().padStart(2, '0'),
                                color = Color(SkinColor.contrastText(argb)),
                                style = MaterialTheme.typography.labelSmall,
                                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                            )
                        }
                    }
                }
            }
        }
    }
    val selectedColor = skin.terminal.ansi.getOrElse(selectedIndex) { skin.terminal.foreground }
    ColorFieldRow(
        label = stringResource(R.string.term_settings_theme_ansi_slot, selectedIndex),
        color = selectedColor,
        resetKey = selectedIndex to selectedColor,
        onChange = { color ->
            val updated = skin.terminal.ansi.toMutableList().also { list ->
                if (selectedIndex in list.indices) list[selectedIndex] = color
            }
            onChange(
                skin.copy(
                    terminal = skin.terminal.copy(ansi = updated, ansiManual = true),
                ),
            )
        },
    )
    if (skin.terminal.ansiManual) {
        OutlinedButton(
            onClick = {
                val fixed = skin.terminal.ansi.map { argb ->
                    SkinColor.ensureContrast(argb, skin.terminal.background, 4.5)
                }
                onChange(
                    skin.copy(
                        terminal = skin.terminal.copy(ansi = fixed, ansiManual = false),
                    ),
                )
            },
            modifier = Modifier.fillMaxWidth().height(36.dp),
            shape = RoundedCornerShape(10.dp),
        ) {
            Text(stringResource(R.string.term_settings_theme_ansi_auto_reset))
        }
    }
}

private val TEXTURE_OPTIONS: List<Pair<SkinTexturePattern, Int>> = listOf(
    SkinTexturePattern.NONE to R.string.term_settings_theme_texture_none,
    SkinTexturePattern.DOTS to R.string.term_settings_theme_texture_dots,
    SkinTexturePattern.GRID to R.string.term_settings_theme_texture_grid,
    SkinTexturePattern.DIAGONAL to R.string.term_settings_theme_texture_diagonal,
    SkinTexturePattern.PAPER to R.string.term_settings_theme_texture_paper,
)

@Composable
private fun ColorFieldRow(
    label: String,
    color: Int,
    resetKey: Any = color,
    onChange: (Int) -> Unit,
) {
    var text by remember(resetKey) { mutableStateOf(SkinColor.formatHex(color)) }
    var touched by remember(resetKey) { mutableStateOf(false) }
    val valid = SkinColor.parseHex(text) != null
    val showError = touched && text.isNotEmpty() && !valid
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(36.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(Color(color))
                    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(10.dp)),
            )
            Text(
                text = label,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurface,
                modifier = Modifier.weight(1f),
            )
            OutlinedTextField(
                value = text,
                onValueChange = { raw ->
                    if (raw.length <= 7) {
                        val filtered = raw.filterIndexed { index, ch ->
                            (index == 0 && ch == '#') || ch in '0'..'9' || ch in 'a'..'f' || ch in 'A'..'F'
                        }
                        text = filtered
                        touched = true
                        SkinColor.parseHex(filtered)?.let { parsed ->
                            if (parsed != color) onChange(parsed)
                        }
                    }
                },
                singleLine = true,
                isError = showError,
                textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                modifier = Modifier.width(112.dp),
                shape = RoundedCornerShape(10.dp),
            )
        }
        if (showError) {
            Text(
                text = stringResource(R.string.term_settings_theme_hex_error),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.error,
                modifier = Modifier.padding(start = 46.dp, top = 2.dp),
            )
        }
    }
}

private fun formatRatio(value: Double): String = String.format(Locale.US, "%.1f", value)

private data class ColorFieldSpec(
    val labelRes: Int,
    val get: (AppSkin) -> Int,
    val update: (AppSkin, Int) -> AppSkin,
)

private fun editShell(skin: AppSkin, block: (ShellTokens) -> ShellTokens): AppSkin {
    val edited = block(skin.shell)
    return skin.copy(
        shell = ShellTokens.derive(
            dark = skin.dark,
            background = edited.background,
            surface = edited.surface,
            surfaceVariant = edited.surfaceVariant,
            primary = edited.primary,
            secondary = edited.secondary,
            tertiary = edited.tertiary,
            error = edited.error,
            onBackground = edited.onBackground,
            onSurfaceVariant = edited.onSurfaceVariant,
            outline = edited.outline,
        ),
    )
}

private fun editTerminalBackground(skin: AppSkin, color: Int): AppSkin {
    val terminal = skin.terminal
    val ansi = if (terminal.ansiManual) {
        terminal.ansi
    } else {
        terminal.ansi.map { SkinColor.ensureContrast(it, color, 4.5) }
    }
    return skin.copy(terminal = terminal.copy(background = color, ansi = ansi))
}

private fun editTerminal(skin: AppSkin, block: (TerminalTokens) -> TerminalTokens): AppSkin =
    skin.copy(terminal = block(skin.terminal))

private val SHELL_FIELDS: List<ColorFieldSpec> = listOf(
    ColorFieldSpec(R.string.term_settings_color_background, { it.shell.background }, { s, c -> editShell(s) { it.copy(background = c) } }),
    ColorFieldSpec(R.string.term_settings_color_surface, { it.shell.surface }, { s, c -> editShell(s) { it.copy(surface = c) } }),
    ColorFieldSpec(R.string.term_settings_color_surface_variant, { it.shell.surfaceVariant }, { s, c -> editShell(s) { it.copy(surfaceVariant = c) } }),
    ColorFieldSpec(R.string.term_settings_color_primary, { it.shell.primary }, { s, c -> editShell(s) { it.copy(primary = c) } }),
    ColorFieldSpec(R.string.term_settings_color_secondary, { it.shell.secondary }, { s, c -> editShell(s) { it.copy(secondary = c) } }),
    ColorFieldSpec(R.string.term_settings_color_tertiary, { it.shell.tertiary }, { s, c -> editShell(s) { it.copy(tertiary = c) } }),
    ColorFieldSpec(R.string.term_settings_color_error, { it.shell.error }, { s, c -> editShell(s) { it.copy(error = c) } }),
    ColorFieldSpec(R.string.term_settings_color_on_background, { it.shell.onBackground }, { s, c -> editShell(s) { it.copy(onBackground = c) } }),
    ColorFieldSpec(R.string.term_settings_color_on_surface_variant, { it.shell.onSurfaceVariant }, { s, c -> editShell(s) { it.copy(onSurfaceVariant = c) } }),
    ColorFieldSpec(R.string.term_settings_color_outline, { it.shell.outline }, { s, c -> editShell(s) { it.copy(outline = c) } }),
)

private val TERMINAL_FIELDS: List<ColorFieldSpec> = listOf(
    ColorFieldSpec(R.string.term_settings_color_terminal_background, { it.terminal.background }, { s, c -> editTerminalBackground(s, c) }),
    ColorFieldSpec(R.string.term_settings_color_terminal_foreground, { it.terminal.foreground }, { s, c -> editTerminal(s) { it.copy(foreground = c) } }),
    ColorFieldSpec(R.string.term_settings_color_terminal_cursor, { it.terminal.cursor }, { s, c -> editTerminal(s) { it.copy(cursor = c) } }),
    ColorFieldSpec(R.string.term_settings_color_terminal_selection, { it.terminal.selection }, { s, c -> editTerminal(s) { it.copy(selection = c) } }),
)