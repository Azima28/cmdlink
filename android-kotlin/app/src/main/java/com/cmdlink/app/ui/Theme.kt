package com.cmdlink.app.ui

import android.os.Build
import android.view.ViewParent
import android.view.Window
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat

@Immutable
data class WorkbenchColors(
    val isDark: Boolean,
    val canvas: Color,
    val terminalBg: Color,
    val surface: Color,
    val surfaceAlt: Color,
    val border: Color,
    val borderInteractive: Color,
    val inkPrimary: Color,
    val inkSecondary: Color,
    val accent: Color,
    val onAccent: Color,
    val live: Color,
    val danger: Color,
    val info: Color,
    val keyCapBg: Color,
    val keyCapBorder: Color,
    val accentText: Color,
    val accentMuted: Color,
    val liveText: Color
)

val DarkWorkbench = WorkbenchColors(
    isDark = true,
    canvas = Color(0xFF0B0E14),
    terminalBg = Color(0xFF070A0F),
    surface = Color(0xFF131822),
    surfaceAlt = Color(0xFF1B2230),
    border = Color(0xFF222B3B),
    borderInteractive = Color(0xFF2E3A4E),
    inkPrimary = Color(0xFFF1F5F9),
    inkSecondary = Color(0xFF94A3B8),
    accent = Color(0xFF2563EB),
    onAccent = Color(0xFFFFFFFF),
    live = Color(0xFF22C55E),
    danger = Color(0xFFEF4444),
    info = Color(0xFF60A5FA),
    keyCapBg = Color(0xFF1A2232),
    keyCapBorder = Color(0xFF2A3548),
    accentText = Color(0xFF58A6FF),
    accentMuted = Color(0x262563EB),
    liveText = Color(0xFF4ADE80)
)

val LightWorkbench = WorkbenchColors(
    isDark = false,
    canvas = Color(0xFFF6F8FB),
    terminalBg = Color(0xFFFFFFFF),
    surface = Color(0xFFFFFFFF),
    surfaceAlt = Color(0xFFECF1F8),
    border = Color(0xFFE2E8F0),
    borderInteractive = Color(0xFFCBD5E1),
    inkPrimary = Color(0xFF0F172A),
    inkSecondary = Color(0xFF475569),
    accent = Color(0xFF0B6EFD),
    onAccent = Color(0xFFFFFFFF),
    live = Color(0xFF16A34A),
    danger = Color(0xFFDC2626),
    info = Color(0xFF1D4ED8),
    keyCapBg = Color(0xFFEEF2F7),
    keyCapBorder = Color(0xFFCBD5E1),
    accentText = Color(0xFF0B6EFD),
    accentMuted = Color(0x180B6EFD),
    liveText = Color(0xFF15803D)
)

val LocalWorkbench = staticCompositionLocalOf { DarkWorkbench }

private val CmdLinkTypography = Typography(
    headlineSmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 20.sp,
        lineHeight = 26.sp
    ),
    titleMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 15.sp,
        lineHeight = 20.sp
    ),
    bodyMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 14.sp,
        lineHeight = 20.sp
    ),
    labelMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Medium,
        fontSize = 12.sp,
        lineHeight = 16.sp
    )
)

@Composable
fun CmdLinkTheme(
    darkTheme: Boolean,
    content: @Composable () -> Unit
) {
    val wb = if (darkTheme) DarkWorkbench else LightWorkbench
    val scheme = if (darkTheme) {
        darkColorScheme(
            primary = wb.accent,
            onPrimary = wb.onAccent,
            background = wb.canvas,
            onBackground = wb.inkPrimary,
            surface = wb.surface,
            onSurface = wb.inkPrimary,
            surfaceVariant = wb.surfaceAlt,
            onSurfaceVariant = wb.inkSecondary,
            outline = wb.borderInteractive,
            error = wb.danger,
            onError = Color.White
        )
    } else {
        lightColorScheme(
            primary = wb.accent,
            onPrimary = wb.onAccent,
            background = wb.canvas,
            onBackground = wb.inkPrimary,
            surface = wb.surface,
            onSurface = wb.inkPrimary,
            surfaceVariant = wb.surfaceAlt,
            onSurfaceVariant = wb.inkSecondary,
            outline = wb.borderInteractive,
            error = wb.danger,
            onError = Color.White
        )
    }

    CompositionLocalProvider(LocalWorkbench provides wb) {
        MaterialTheme(
            colorScheme = scheme,
            typography = CmdLinkTypography,
            content = content
        )
    }
}

@Composable
fun SyncSheetSystemBars(statusDark: Boolean, navDark: Boolean = statusDark) {
    val view = LocalView.current
    SideEffect {
        var cur: Any? = view
        var dialogWindow: Window? = null
        while (cur != null) {
            if (cur is DialogWindowProvider) {
                dialogWindow = cur.window
                break
            }
            cur = (cur as? ViewParent)?.parent
        }
        dialogWindow?.let { win ->
            val ctrl = WindowCompat.getInsetsController(win, view)
            ctrl.isAppearanceLightStatusBars = !statusDark
            ctrl.isAppearanceLightNavigationBars = !navDark
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                win.isNavigationBarContrastEnforced = false
            }
        }
    }
}
