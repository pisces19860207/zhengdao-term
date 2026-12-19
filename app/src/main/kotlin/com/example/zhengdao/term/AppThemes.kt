// 独立开发声明：本文件为本项目原创，不含对第三方源码的拷贝。
package com.example.zhengdao.term

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import com.example.zhengdao.terminal.TerminalPrefs

/**
 * 全局 App 主题：设置页选中的配色方案不只改终端画布，也同步驱动壳页、设置页、工作台、
 * 终端顶栏/快捷键条与管家面板（统一走 MaterialTheme.colorScheme）。
 *
 * 四套方案与 [TerminalPrefs.Scheme] 一一对应：
 * - 经典：主仓蓝白纸墨（固定浅色）
 * - 琥珀：黑底橙字（固定暗色）
 * - 复古绿：黑底绿字（固定暗色）
 * - 跟随系统：系统浅色 = 纸白黑字，系统暗色 = Catppuccin Mocha（用户 2026-12-19 定）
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
        // 主仓设计令牌：蓝白纸墨（背景 #F8FAFC、墨字 #1F2937、主蓝 #4F8CFF）
        TerminalPrefs.Scheme.CLASSIC -> lightColorScheme(
            primary = Color(0xFF4F8CFF),
            onPrimary = Color.White,
            primaryContainer = Color(0xFFDBEAFE),
            onPrimaryContainer = Color(0xFF1F2937),
            secondary = Color(0xFF6B7280),
            onSecondary = Color.White,
            secondaryContainer = Color(0xFFE5E7EB),
            onSecondaryContainer = Color(0xFF1F2937),
            tertiary = Color(0xFF3B82F6),
            onTertiary = Color.White,
            tertiaryContainer = Color(0xFFDBEAFE),
            onTertiaryContainer = Color(0xFF1F2937),
            error = Color(0xFFEF4444),
            onError = Color.White,
            errorContainer = Color(0xFFFEE2E2),
            onErrorContainer = Color(0xFF991B1B),
            background = Color(0xFFF8FAFC),
            onBackground = Color(0xFF1F2937),
            surface = Color.White,
            onSurface = Color(0xFF1F2937),
            surfaceVariant = Color(0xFFF1F5F9),
            onSurfaceVariant = Color(0xFF6B7280),
            outline = Color(0xFF9CA3AF),
            outlineVariant = Color(0xFFE5E7EB),
        )

        // 琥珀：黑底橙字
        TerminalPrefs.Scheme.AMBER -> darkColorScheme(
            primary = Color(0xFFFFB000),
            onPrimary = Color(0xFF14100A),
            primaryContainer = Color(0xFF3A2A10),
            onPrimaryContainer = Color(0xFFFFD48A),
            secondary = Color(0xFFC9A45C),
            onSecondary = Color(0xFF14100A),
            secondaryContainer = Color(0xFF2A2115),
            onSecondaryContainer = Color(0xFFFFE6B8),
            tertiary = Color(0xFFFFD48A),
            onTertiary = Color(0xFF14100A),
            tertiaryContainer = Color(0xFF3A2A10),
            onTertiaryContainer = Color(0xFFFFE6B8),
            error = Color(0xFFFF6B6B),
            onError = Color(0xFF14100A),
            errorContainer = Color(0xFF4A1F1A),
            onErrorContainer = Color(0xFFFFC7C2),
            background = Color(0xFF14100A),
            onBackground = Color(0xFFFFE6B8),
            surface = Color(0xFF1E180F),
            onSurface = Color(0xFFFFE6B8),
            surfaceVariant = Color(0xFF2A2115),
            onSurfaceVariant = Color(0xFFC9A45C),
            outline = Color(0xFF7A5D2A),
            outlineVariant = Color(0xFF3A2C17),
        )

        // 复古绿：黑底绿字
        TerminalPrefs.Scheme.GREEN -> darkColorScheme(
            primary = Color(0xFF3DF53D),
            onPrimary = Color(0xFF001208),
            primaryContainer = Color(0xFF0E3A1E),
            onPrimaryContainer = Color(0xFF8CFF8C),
            secondary = Color(0xFF6FBF6F),
            onSecondary = Color(0xFF001208),
            secondaryContainer = Color(0xFF0A2A17),
            onSecondaryContainer = Color(0xFFB8FFB8),
            tertiary = Color(0xFF8CFF8C),
            onTertiary = Color(0xFF001208),
            tertiaryContainer = Color(0xFF0E3A1E),
            onTertiaryContainer = Color(0xFFB8FFB8),
            error = Color(0xFFFF6B6B),
            onError = Color(0xFF001208),
            errorContainer = Color(0xFF3E1B18),
            onErrorContainer = Color(0xFFFFC7C2),
            background = Color(0xFF001208),
            onBackground = Color(0xFFB8FFB8),
            surface = Color(0xFF041B0E),
            onSurface = Color(0xFFB8FFB8),
            surfaceVariant = Color(0xFF0A2A17),
            onSurfaceVariant = Color(0xFF6FBF6F),
            outline = Color(0xFF2F6B3A),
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
                surface = Color(0xFF23211D),
                onSurface = Color(0xFFEDE9DF),
                surfaceVariant = Color(0xFF2E2B26),
                onSurfaceVariant = Color(0xFFB8B2A5),
                outline = Color(0xFF6B675C),
                outlineVariant = Color(0xFF45423A),
            )
        } else {
            lightColorScheme(
                primary = Color(0xFF1A1A1A),
                onPrimary = Color.White,
                primaryContainer = Color(0xFFE5E5E5),
                onPrimaryContainer = Color(0xFF1A1A1A),
                secondary = Color(0xFF666666),
                onSecondary = Color.White,
                secondaryContainer = Color(0xFFEAEAEA),
                onSecondaryContainer = Color(0xFF1A1A1A),
                tertiary = Color(0xFF444444),
                onTertiary = Color.White,
                tertiaryContainer = Color(0xFFEAEAEA),
                onTertiaryContainer = Color(0xFF1A1A1A),
                error = Color(0xFFB4432F),
                onError = Color.White,
                errorContainer = Color(0xFFF7E5E0),
                onErrorContainer = Color(0xFFB4432F),
                background = Color(0xFFF6F6F6),
                onBackground = Color(0xFF1A1A1A),
                surface = Color.White,
                onSurface = Color(0xFF1A1A1A),
                surfaceVariant = Color(0xFFEAEAEA),
                onSurfaceVariant = Color(0xFF666666),
                outline = Color(0xFF9A9A9A),
                outlineVariant = Color(0xFFD4D4D4),
            )
        }
    }
}