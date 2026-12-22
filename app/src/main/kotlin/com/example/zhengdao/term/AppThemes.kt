// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.example.zhengdao.terminal.AppSkin
import com.example.zhengdao.terminal.Skins

/**
 * 全局 App 主题：把当前生效的 [AppSkin] 映射成 Material 3 配色。
 *
 * v1 起主题不再写死四套 when 分支：壳页、设置页、工作台、终端顶栏与管家面板全部读取
 * MaterialTheme.colorScheme，任何内置或自定义皮肤（含阳光变体）都会同步驱动全盘。
 * 壳面 24 个令牌来自皮肤模型；经典 #F8FAFC 与跟随系统暗色 #1C1B18 的定义在
 * :terminal-core 的 `SkinPresets.kt`，默认口径不变。
 */
object AppThemes {

    /** 浅色界面（系统栏用深色图标）；暗色界面用浅色图标。 */
    fun isLight(skin: AppSkin, systemDark: Boolean): Boolean =
        !Skins.effective(skin, systemDark, sunlight = skin.sunlight).dark

    @Suppress("UNUSED_PARAMETER")
    fun colorScheme(skin: AppSkin, systemDark: Boolean): ColorScheme {
        val resolved = Skins.effective(skin, systemDark, sunlight = skin.sunlight)
        val c = resolved.shell
        return if (resolved.dark) {
            darkColorScheme(
                primary = Color(c.primary),
                onPrimary = Color(c.onPrimary),
                primaryContainer = Color(c.primaryContainer),
                onPrimaryContainer = Color(c.onPrimaryContainer),
                secondary = Color(c.secondary),
                onSecondary = Color(c.onSecondary),
                secondaryContainer = Color(c.secondaryContainer),
                onSecondaryContainer = Color(c.onSecondaryContainer),
                tertiary = Color(c.tertiary),
                onTertiary = Color(c.onTertiary),
                tertiaryContainer = Color(c.tertiaryContainer),
                onTertiaryContainer = Color(c.onTertiaryContainer),
                error = Color(c.error),
                onError = Color(c.onError),
                errorContainer = Color(c.errorContainer),
                onErrorContainer = Color(c.onErrorContainer),
                background = Color(c.background),
                onBackground = Color(c.onBackground),
                surface = Color(c.surface),
                onSurface = Color(c.onSurface),
                surfaceVariant = Color(c.surfaceVariant),
                onSurfaceVariant = Color(c.onSurfaceVariant),
                outline = Color(c.outline),
                outlineVariant = Color(c.outlineVariant),
            )
        } else {
            lightColorScheme(
                primary = Color(c.primary),
                onPrimary = Color(c.onPrimary),
                primaryContainer = Color(c.primaryContainer),
                onPrimaryContainer = Color(c.onPrimaryContainer),
                secondary = Color(c.secondary),
                onSecondary = Color(c.onSecondary),
                secondaryContainer = Color(c.secondaryContainer),
                onSecondaryContainer = Color(c.onSecondaryContainer),
                tertiary = Color(c.tertiary),
                onTertiary = Color(c.onTertiary),
                tertiaryContainer = Color(c.tertiaryContainer),
                onTertiaryContainer = Color(c.onTertiaryContainer),
                error = Color(c.error),
                onError = Color(c.onError),
                errorContainer = Color(c.errorContainer),
                onErrorContainer = Color(c.onErrorContainer),
                background = Color(c.background),
                onBackground = Color(c.onBackground),
                surface = Color(c.surface),
                onSurface = Color(c.onSurface),
                surfaceVariant = Color(c.surfaceVariant),
                onSurfaceVariant = Color(c.onSurfaceVariant),
                outline = Color(c.outline),
                outlineVariant = Color(c.outlineVariant),
            )
        }
    }

    /** 统一字阶：标题略收紧、正文行高放宽，设置/工作台长文更好读。 */
    fun typography(): Typography = Typography(
        headlineMedium = TextStyle(
            fontWeight = FontWeight.Bold,
            fontSize = 28.sp,
            lineHeight = 34.sp,
            letterSpacing = (-0.3).sp,
        ),
        titleLarge = TextStyle(
            fontWeight = FontWeight.Bold,
            fontSize = 22.sp,
            lineHeight = 28.sp,
        ),
        titleMedium = TextStyle(
            fontWeight = FontWeight.SemiBold,
            fontSize = 16.sp,
            lineHeight = 22.sp,
        ),
        titleSmall = TextStyle(
            fontWeight = FontWeight.SemiBold,
            fontSize = 14.sp,
            lineHeight = 20.sp,
        ),
        bodyLarge = TextStyle(
            fontWeight = FontWeight.Normal,
            fontSize = 15.sp,
            lineHeight = 22.sp,
        ),
        bodyMedium = TextStyle(
            fontWeight = FontWeight.Normal,
            fontSize = 14.sp,
            lineHeight = 20.sp,
        ),
        bodySmall = TextStyle(
            fontWeight = FontWeight.Normal,
            fontSize = 12.sp,
            lineHeight = 17.sp,
        ),
        labelLarge = TextStyle(
            fontWeight = FontWeight.SemiBold,
            fontSize = 14.sp,
            lineHeight = 18.sp,
        ),
        labelMedium = TextStyle(
            fontWeight = FontWeight.Medium,
            fontSize = 12.sp,
            lineHeight = 16.sp,
        ),
        labelSmall = TextStyle(
            fontWeight = FontWeight.Medium,
            fontSize = 11.sp,
            lineHeight = 14.sp,
        ),
    )

    /** 统一圆角：卡片 20dp、常规容器 14dp、小控件 10dp。 */
    fun shapes(): Shapes = Shapes(
        small = RoundedCornerShape(10.dp),
        medium = RoundedCornerShape(14.dp),
        large = RoundedCornerShape(20.dp),
    )
}