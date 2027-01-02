// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.zhengdao.term.SkinStore
import com.example.zhengdao.term.ZdCompactButton

/**
 * OSC 52 写剪贴板确认：终端内程序请求覆盖系统剪贴板时，先展示将要写入的内容，
 * 由用户明确允许后才写入；取消/返回是默认安全出口。
 */
@Composable
fun ClipboardWriteConfirmDialog(
    text: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val shell = SkinStore.effective(context, isSystemInDarkTheme()).shell
    val preview = if (text.length > 400) text.take(400) + "…" else text
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = MaterialTheme.shapes.large,
        containerColor = Color(shell.dialogContainer),
        tonalElevation = 0.dp,
        titleContentColor = Color(shell.onDialog),
        textContentColor = Color(shell.onDialog),
        title = {
            Text(
                text = "终端程序请求写入剪贴板",
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.Bold,
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = "终端内的程序试图通过 OSC 52 覆盖系统剪贴板（共 ${text.length} 字符）。请核对内容后再决定是否允许：",
                    style = MaterialTheme.typography.bodySmall,
                    color = Color(shell.onDialogMuted),
                )
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = Color(shell.dialogCancel),
                    border = BorderStroke(1.dp, Color(shell.dialogOutline)),
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = 220.dp),
                ) {
                    SelectionContainer {
                        Text(
                            text = preview,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            lineHeight = 17.sp,
                            color = Color(shell.onDialog),
                            modifier = Modifier
                                .verticalScroll(rememberScrollState())
                                .padding(horizontal = 10.dp, vertical = 8.dp),
                        )
                    }
                }
            }
        },
        confirmButton = {
            ZdCompactButton(
                text = "允许写入",
                primary = true,
                containerColor = Color(shell.primary),
                contentColor = Color(shell.onPrimary),
                onClick = onConfirm,
            )
        },
        dismissButton = {
            ZdCompactButton(
                text = "拒绝",
                containerColor = Color(shell.dialogCancel),
                contentColor = Color(shell.onDialogCancel),
                borderColor = Color(shell.dialogOutline),
                onClick = onDismiss,
            )
        },
    )
}
