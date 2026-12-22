// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.unit.dp
import com.example.zhengdao.terminal.AppSkin
import com.example.zhengdao.terminal.SkinTexturePattern

/**
 * 壳面透明纹理（v2）：用正文墨色按低透明度画程序化图案，叠在背景色之上、内容之下。
 *
 * 不读图片、不申请存储权限、不引第三方库；图案透明度上限 20%，只做氛围，不参与对比度计算；
 * 阳光模式在 [com.example.zhengdao.terminal.SkinMath.sunlight] 里强制关闭纹理。
 */
internal fun Modifier.skinTextureBackground(skin: AppSkin): Modifier = drawBehind {
    drawSkinTexture(skin)
}

private fun DrawScope.drawSkinTexture(skin: AppSkin) {
    val texture = skin.texture
    if (!texture.active) return
    val alpha = texture.opacity.coerceIn(0f, 0.20f)
    val ink = Color(skin.shell.onBackground).copy(alpha = alpha)
    when (texture.pattern) {
        SkinTexturePattern.NONE -> Unit

        SkinTexturePattern.DOTS -> {
            val spacing = 22.dp.toPx()
            val radius = 1.3.dp.toPx()
            var y = spacing / 2f
            var row = 0
            while (y < size.height) {
                var x = if (row % 2 == 0) spacing / 2f else spacing
                while (x < size.width) {
                    drawCircle(ink, radius, Offset(x, y))
                    x += spacing
                }
                y += spacing
                row++
            }
        }

        SkinTexturePattern.GRID -> {
            val spacing = 28.dp.toPx()
            val stroke = 1.dp.toPx()
            var x = spacing
            while (x < size.width) {
                drawLine(ink, Offset(x, 0f), Offset(x, size.height), stroke)
                x += spacing
            }
            var y = spacing
            while (y < size.height) {
                drawLine(ink, Offset(0f, y), Offset(size.width, y), stroke)
                y += spacing
            }
        }

        SkinTexturePattern.DIAGONAL -> {
            val spacing = 20.dp.toPx()
            val stroke = 1.1.dp.toPx()
            var offset = -size.height
            while (offset < size.width) {
                drawLine(ink, Offset(offset, size.height), Offset(offset + size.height, 0f), stroke)
                offset += spacing
            }
        }

        SkinTexturePattern.PAPER -> {
            val cell = 26.dp.toPx()
            val len = 6.dp.toPx()
            val stroke = 1.dp.toPx()
            var row = 0
            var y = cell / 2f
            while (y < size.height) {
                var col = 0
                var x = cell / 2f
                while (x < size.width) {
                    val seed = (row * 73856093) xor (col * 19349663) xor 0x5bd1e995
                    val dx = (((seed ushr 3) and 0xFF) / 255f - 0.5f) * len * 2f
                    val dy = (((seed ushr 11) and 0xFF) / 255f - 0.5f) * len
                    drawLine(ink, Offset(x - dx, y - dy), Offset(x + dx * 0.3f, y + dy * 0.3f), stroke)
                    x += cell
                    col++
                }
                y += cell
                row++
            }
        }
    }
}