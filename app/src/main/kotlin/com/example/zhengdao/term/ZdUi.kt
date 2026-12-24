// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.clip
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * 证道 Compose 设计系统的最小公共件（2026-12-21 UI/UX 改版）。
 *
 * 只做外观与布局，不持有业务状态、不读 Context、不引任何新依赖；颜色全部来自
 * MaterialTheme.colorScheme，因此四套 [TerminalPrefs.Scheme] 与深浅色都会自动跟随。
 */

/** 状态语义色调：页面只描述「这是成功/警告/危险/中性/信息」，具体色值由主题决定。 */
enum class ZdTone { OK, WARN, ERROR, NEUTRAL, INFO }

@Composable
private fun toneColors(tone: ZdTone): Pair<Color, Color> {
    val c = MaterialTheme.colorScheme
    return when (tone) {
        ZdTone.OK -> c.tertiaryContainer to c.onTertiaryContainer
        ZdTone.WARN -> c.secondaryContainer to c.onSecondaryContainer
        ZdTone.ERROR -> c.errorContainer to c.onErrorContainer
        ZdTone.NEUTRAL -> c.surfaceVariant to c.onSurfaceVariant
        ZdTone.INFO -> c.primaryContainer to c.onPrimaryContainer
    }
}

/** 页面顶栏：左返回（可选）+ 标题/副标题 + 右侧操作区。 */
@Composable
fun ZdTopBar(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    onBack: (() -> Unit)? = null,
    backLabel: String = "返回",
    actions: @Composable RowScope.() -> Unit = {},
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) {
            IconButton(
                onClick = onBack,
                modifier = Modifier.semantics { contentDescription = backLabel },
            ) {
                Text(
                    text = "←",
                    color = MaterialTheme.colorScheme.onBackground,
                    fontSize = 20.sp,
                    fontWeight = FontWeight.Medium,
                )
            }
        } else {
            Spacer(Modifier.width(8.dp))
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleLarge,
                color = MaterialTheme.colorScheme.onBackground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (!subtitle.isNullOrBlank()) {
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        actions()
    }
}

/** 统一圆角卡片：表面色 + 细描边，替代直接铺在背景上的裸文本块。 */
@Composable
fun ZdCard(
    modifier: Modifier = Modifier,
    contentPadding: PaddingValues = PaddingValues(horizontal = 12.dp, vertical = 10.dp),
    containerColor: Color = MaterialTheme.colorScheme.surface,
    content: @Composable ColumnScope.() -> Unit,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.large,
        color = containerColor,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        tonalElevation = 1.dp,
    ) {
        Column(
            modifier = Modifier.padding(contentPadding),
            verticalArrangement = Arrangement.spacedBy(6.dp),
            content = content,
        )
    }
}

/**
 * 紧凑按钮：把操作明确包进边框/填充里，替代裸 TextButton / 可点文字。
 * 主操作用 [primary]，删除/卸载等破坏性操作用 [danger]；[small] 用于列表行内操作。
 * 传了 [containerColor]/[contentColor]/[borderColor] 时以调用方显式指定为准，
 * 供对话框等需要独立配色的场景复用同一套按钮尺寸与圆角。
 */
@Composable
fun ZdCompactButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    danger: Boolean = false,
    enabled: Boolean = true,
    small: Boolean = false,
    height: Dp = if (small) 32.dp else 36.dp,
    containerColor: Color? = null,
    contentColor: Color? = null,
    borderColor: Color? = null,
) {
    val c = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(10.dp)
    val padding = PaddingValues(horizontal = if (small) 10.dp else 12.dp, vertical = 0.dp)
    val label: @Composable () -> Unit = {
        Text(
            text = text,
            style = if (small) MaterialTheme.typography.labelSmall else MaterialTheme.typography.labelMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        )
    }
    if (primary) {
        val container = containerColor ?: if (danger) c.error else c.primary
        val content = contentColor ?: if (danger) c.onError else c.onPrimary
        Button(
            onClick = onClick,
            enabled = enabled,
            modifier = modifier.height(height),
            shape = shape,
            contentPadding = padding,
            colors = ButtonDefaults.buttonColors(
                containerColor = container,
                contentColor = content,
            ),
        ) { label() }
    } else {
        val content = contentColor ?: if (danger) c.error else c.onSurface
        OutlinedButton(
            onClick = onClick,
            enabled = enabled,
            modifier = modifier.height(height),
            shape = shape,
            contentPadding = padding,
            colors = ButtonDefaults.outlinedButtonColors(
                containerColor = containerColor ?: Color.Transparent,
                contentColor = content,
                disabledContainerColor = Color.Transparent,
                disabledContentColor = c.onSurface.copy(alpha = 0.38f),
            ),
            border = BorderStroke(
                1.dp,
                borderColor ?: when {
                    !enabled -> c.outlineVariant.copy(alpha = 0.5f)
                    danger -> c.error.copy(alpha = 0.55f)
                    else -> c.outlineVariant
                },
            ),
        ) { label() }
    }
}

/** 等宽分段 tabs（与微澜许可页同一版式）；超过 [perRow] 项时自动换行，避免横向滚动藏住入口。 */
@Composable
fun ZdSegmentedTabs(
    options: List<Pair<String, String>>,
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
    perRow: Int = options.size.coerceAtLeast(1),
) {
    val c = MaterialTheme.colorScheme
    val containerShape = RoundedCornerShape(14.dp)
    val itemShape = RoundedCornerShape(11.dp)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(containerShape)
            .background(c.surfaceVariant)
            .border(1.dp, c.outlineVariant, containerShape)
            .padding(3.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        options.chunked(perRow).forEach { rowItems ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                rowItems.forEach { (key, label) ->
                    val active = selected == key
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .clip(itemShape)
                            .background(if (active) c.surface else Color.Transparent)
                            .selectable(selected = active, role = Role.Tab, onClick = { onSelect(key) })
                            .padding(vertical = 9.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = label,
                            fontSize = 11.sp,
                            lineHeight = 15.sp,
                            fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                            color = if (active) c.primary else c.onSurfaceVariant,
                            textAlign = TextAlign.Center,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                repeat(perRow - rowItems.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

/** 卡片内小节标题 + 可选说明。 */
@Composable
fun ZdSectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSurface,
            )
            if (!subtitle.isNullOrBlank()) {
                Spacer(Modifier.height(2.dp))
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (trailing != null) {
            Spacer(Modifier.width(8.dp))
            trailing()
        }
    }
}

/** 状态胶囊：成功/警告/错误/中性/信息统一外观。 */
@Composable
fun ZdStatusPill(
    text: String,
    tone: ZdTone,
    modifier: Modifier = Modifier,
) {
    val (container, content) = toneColors(tone)
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(999.dp),
        color = container,
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.labelSmall,
            color = content,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
        )
    }
}

/** 键值信息行：标签固定宽、值自适应剩余宽度，长值换行而不是把行撑破。 */
@Composable
fun ZdInfoRow(
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    labelWidth: Dp = 96.dp,
    valueColor: Color = MaterialTheme.colorScheme.onSurface,
    monospace: Boolean = false,
) {
    Row(
        modifier = modifier.fillMaxWidth(),
        verticalAlignment = Alignment.Top,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.width(labelWidth).padding(end = 8.dp),
        )
        Text(
            text = value,
            style = MaterialTheme.typography.bodyMedium,
            color = valueColor,
            fontFamily = if (monospace) FontFamily.Monospace else null,
            modifier = Modifier.weight(1f),
        )
    }
}