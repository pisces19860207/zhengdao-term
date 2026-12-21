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
import com.example.zhengdao.terminal.TerminalPrefs

/**
 * 全局 App 主题：设置页选中的配色方案不只改终端画布，也同步驱动壳页、设置页、工作台、
 * 终端顶栏/快捷键条与管家面板（统一走 MaterialTheme.colorScheme）。
 *
 * 四套方案与 [TerminalPrefs.Scheme] 一一对应：
 * - 经典：蓝白纸墨（固定浅色）
 * - 琥珀：黑底橙字（固定暗色）
 * - 复古绿：黑底绿字（固定暗色）
 * - 跟随系统：系统浅色 = 纸白黑字，系统暗色 = Catppuccin Mocha（用户 2026-12-19 定）
 *
 * 视觉层级（2026-12-21 改版）：降低大面积纯白刺眼感，拉开 background / surface / surfaceVariant
 * 三层表面；主色偏沉稳蓝，强调色用青绿辅助；圆角与字阶统一由 [shapes] / [typography] 提供，
 * 页面只引用语义色与 MaterialTheme 令牌，不再各写一套硬编码。
 */
object AppThemes {

    /** 浅色界面（系统栏用深色图标）；暗色界面用浅色图标。 */
    fun isLight(scheme: TerminalPrefs.Scheme, systemDark: Boolean): Boolean = when (scheme) {
        TerminalPrefs.Scheme.CLASSIC -> true
        TerminalPrefs.Scheme.AMBER,
        TerminalPrefs.Scheme.GREEN,
        -> false
        TerminalPrefs.Scheme.SYSTEM -> !systemDark
    }

    fun colorScheme(scheme: TerminalPrefs.Scheme, systemDark: Boolean): ColorScheme = when (scheme) {
        // 经典：蓝白纸墨。背景沿用主仓设计令牌 #F8FAFC，正文改用更深的墨蓝提高对比度，
        // 主色收深到 #2F6BDE（纯白底链接对比度约 5:1），避免原 #4F8CFF 在浅底发虚。
        TerminalPrefs.Scheme.CLASSIC -> lightColorScheme(
            primary = Color(0xFF2F6BDE),
            onPrimary = Color.White,
            primaryContainer = Color(0xFFDCE8FF),
            onPrimaryContainer = Color(0xFF17325E),
            secondary = Color(0xFF5B6B80),
            onSecondary = Color.White,
            secondaryContainer = Color(0xFFE7EDF5),
            onSecondaryContainer = Color(0xFF243142),
            tertiary = Color(0xFF0F766E),
            onTertiary = Color.White,
            tertiaryContainer = Color(0xFFD5F5F0),
            onTertiaryContainer = Color(0xFF0B3B36),
            error = Color(0xFFDC2626),
            onError = Color.White,
            errorContainer = Color(0xFFFDE7E7),
            onErrorContainer = Color(0xFF7F1D1D),
            background = Color(0xFFF8FAFC),
            onBackground = Color(0xFF172033),
            surface = Color.White,
            onSurface = Color(0xFF172033),
            surfaceVariant = Color(0xFFEDF2F7),
            onSurfaceVariant = Color(0xFF5B6B80),
            outline = Color(0xFF94A3B8),
            outlineVariant = Color(0xFFDCE4EE),
        )

        // 琥珀：黑底橙字，表面做暖色分层，避免大面积同色糊成一块。
        TerminalPrefs.Scheme.AMBER -> darkColorScheme(
            primary = Color(0xFFFFC24B),
            onPrimary = Color(0xFF1A1206),
            primaryContainer = Color(0xFF3D2C11),
            onPrimaryContainer = Color(0xFFFFE2AD),
            secondary = Color(0xFFD0AE70),
            onSecondary = Color(0xFF1A1206),
            secondaryContainer = Color(0xFF2C2317),
            onSecondaryContainer = Color(0xFFFFE9C4),
            tertiary = Color(0xFFFFD48A),
            onTertiary = Color(0xFF1A1206),
            tertiaryContainer = Color(0xFF3A2A10),
            onTertiaryContainer = Color(0xFFFFE6B8),
            error = Color(0xFFFF7B72),
            onError = Color(0xFF2A0B08),
            errorContainer = Color(0xFF4A1F1A),
            onErrorContainer = Color(0xFFFFC7C2),
            background = Color(0xFF14100A),
            onBackground = Color(0xFFFFE9C8),
            surface = Color(0xFF1D170E),
            onSurface = Color(0xFFFFE9C8),
            surfaceVariant = Color(0xFF2B2317),
            onSurfaceVariant = Color(0xFFD0AE70),
            outline = Color(0xFF80652E),
            outlineVariant = Color(0xFF3A2C17),
        )

        // 复古绿：黑底绿字，同样拉开三层表面。
        TerminalPrefs.Scheme.GREEN -> darkColorScheme(
            primary = Color(0xFF45F06A),
            onPrimary = Color(0xFF001A0A),
            primaryContainer = Color(0xFF0E3A1E),
            onPrimaryContainer = Color(0xFF9CFFA6),
            secondary = Color(0xFF7DCB84),
            onSecondary = Color(0xFF001A0A),
            secondaryContainer = Color(0xFF0E2C19),
            onSecondaryContainer = Color(0xFFC2FFC6),
            tertiary = Color(0xFF8CFF8C),
            onTertiary = Color(0xFF001208),
            tertiaryContainer = Color(0xFF0E3A1E),
            onTertiaryContainer = Color(0xFFB8FFB8),
            error = Color(0xFFFF7B72),
            onError = Color(0xFF2A0B08),
            errorContainer = Color(0xFF3E1B18),
            onErrorContainer = Color(0xFFFFC7C2),
            background = Color(0xFF001208),
            onBackground = Color(0xFFC2FFC6),
            surface = Color(0xFF051D10),
            onSurface = Color(0xFFC2FFC6),
            surfaceVariant = Color(0xFF0E2C19),
            onSurfaceVariant = Color(0xFF7DCB84),
            outline = Color(0xFF3A7B48),
            outlineVariant = Color(0xFF143C20),
        )

        // 跟随系统：系统浅色 = 纸白黑字，系统暗色 = Catppuccin Mocha
        TerminalPrefs.Scheme.SYSTEM -> if (systemDark) {
            darkColorScheme(
                primary = Color(0xFF89B4FA),
                onPrimary = Color(0xFF11111B),
                primaryContainer = Color(0xFF313244),
                onPrimaryContainer = Color(0xFFCDD6F4),
                secondary = Color(0xFFA6ADC8),
                onSecondary = Color(0xFF11111B),
                secondaryContainer = Color(0xFF45475A),
                onSecondaryContainer = Color(0xFFCDD6F4),
                tertiary = Color(0xFFF9E2AF),
                onTertiary = Color(0xFF11111B),
                tertiaryContainer = Color(0xFF45475A),
                onTertiaryContainer = Color(0xFFF9E2AF),
                error = Color(0xFFF38BA8),
                onError = Color(0xFF11111B),
                errorContainer = Color(0xFF4A2633),
                onErrorContainer = Color(0xFFF5C2E7),
                background = Color(0xFF1C1B18),
                onBackground = Color(0xFFEDE9DF),
                surface = Color(0xFF24221E),
                onSurface = Color(0xFFEDE9DF),
                surfaceVariant = Color(0xFF302D27),
                onSurfaceVariant = Color(0xFFB8B2A5),
                outline = Color(0xFF767063),
                outlineVariant = Color(0xFF45423A),
            )
        } else {
            lightColorScheme(
                primary = Color(0xFF262626),
                onPrimary = Color.White,
                primaryContainer = Color(0xFFE6E6E6),
                onPrimaryContainer = Color(0xFF1A1A1A),
                secondary = Color(0xFF5F6368),
                onSecondary = Color.White,
                secondaryContainer = Color(0xFFECECEC),
                onSecondaryContainer = Color(0xFF1A1A1A),
                tertiary = Color(0xFF2C5F54),
                onTertiary = Color.White,
                tertiaryContainer = Color(0xFFD9EFE9),
                onTertiaryContainer = Color(0xFF12352E),
                error = Color(0xFFB4432F),
                onError = Color.White,
                errorContainer = Color(0xFFF7E5E0),
                onErrorContainer = Color(0xFFB4432F),
                background = Color(0xFFF6F6F6),
                onBackground = Color(0xFF1F1F1F),
                surface = Color.White,
                onSurface = Color(0xFF1F1F1F),
                surfaceVariant = Color(0xFFECEDEE),
                onSurfaceVariant = Color(0xFF5F6368),
                outline = Color(0xFF9A9FA4),
                outlineVariant = Color(0xFFD8DADF),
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