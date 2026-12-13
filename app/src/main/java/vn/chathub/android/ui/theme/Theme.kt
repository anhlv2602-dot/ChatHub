package vn.chathub.android.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

@Immutable
data class ChatHubPalette(
    val isDark: Boolean,
    val bg: Color,
    val barBg: Color,
    val groupedBg: Color,
    val cardBg: Color,
    val surface: Color,
    val surfaceHover: Color,
    val surfaceActive: Color,
    val trackBg: Color,
    val pillBg: Color,
    val pillBorder: Color,
    val border: Color,
    val textPrimary: Color,
    val textSecondary: Color,
    val textMuted: Color,
    val accent: Color,
    val accentSoft: Color,
    val messengerBubble: Color,
    val zaloBubble: Color,
    val incomingBubble: Color,
    val unreadBadge: Color,
    val onlineDot: Color,
    val warnBg: Color,
    val warnBorder: Color,
    val warnText: Color,
    val danger: Color,
    val dangerBg: Color
)

private val LightChatHubPalette = ChatHubPalette(
    isDark = false,
    bg = Color(0xFFFFFFFF),
    barBg = Color(0xFFF6F6F7),
    groupedBg = Color(0xFFF5F6F8),
    cardBg = Color(0xFFFFFFFF),
    surface = Color(0xFFF2F3F5),
    surfaceHover = Color(0xFFF3F5F8),
    surfaceActive = Color(0xFFEAF3FF),
    trackBg = Color(0x0F000000),
    pillBg = Color(0xFFFFFFFF),
    pillBorder = Color(0x12000000),
    border = Color(0x14000000),
    textPrimary = Color(0xFF1C1E21),
    textSecondary = Color(0xFF606770),
    textMuted = Color(0xFF8A8F98),
    accent = Color(0xFF0068FF),
    accentSoft = Color(0x1C0068FF),
    messengerBubble = Color(0xFF0084FF),
    zaloBubble = Color(0xFF0068FF),
    incomingBubble = Color(0xFFF0F2F5),
    unreadBadge = Color(0xFFE03131),
    onlineDot = Color(0xFF22A06B),
    warnBg = Color(0xFFFFF8E6),
    warnBorder = Color(0x298A5A00),
    warnText = Color(0xFF8A5A00),
    danger = Color(0xFFC92A2A),
    dangerBg = Color(0x1AC92A2A)
)

private val DarkChatHubPalette = ChatHubPalette(
    isDark = true,
    bg = Color(0xFF1D1E21),
    barBg = Color(0xFF18191C),
    groupedBg = Color(0xFF141518),
    cardBg = Color(0xFF1F2125),
    surface = Color(0xFF2A2C31),
    surfaceHover = Color(0xFF282A30),
    surfaceActive = Color(0xFF1F324D),
    trackBg = Color(0x14FFFFFF),
    pillBg = Color(0xFF32343A),
    pillBorder = Color(0x1AFFFFFF),
    border = Color(0x17FFFFFF),
    textPrimary = Color(0xFFF2F3F5),
    textSecondary = Color(0xFFA0A6B0),
    textMuted = Color(0xFF757C87),
    accent = Color(0xFF4DA3FF),
    accentSoft = Color(0x2E4DA3FF),
    messengerBubble = Color(0xFF0A84FF),
    zaloBubble = Color(0xFF2575FC),
    incomingBubble = Color(0xFF2C2E34),
    unreadBadge = Color(0xFFE03131),
    onlineDot = Color(0xFF2ECC71),
    warnBg = Color(0xFF332A14),
    warnBorder = Color(0x38FFD166),
    warnText = Color(0xFFFFD166),
    danger = Color(0xFFFF6B6B),
    dangerBg = Color(0x26FF6B6B)
)

val LocalChatHubPalette = staticCompositionLocalOf { LightChatHubPalette }

object ChatHubThemeTokens {
    val colors: ChatHubPalette
        @Composable get() = LocalChatHubPalette.current
}

private fun toMaterialScheme(p: ChatHubPalette) = if (p.isDark) {
    darkColorScheme(
        primary = p.accent,
        onPrimary = Color(0xFF001B3E),
        primaryContainer = p.surfaceActive,
        onPrimaryContainer = Color(0xFFD6E7FF),
        secondary = p.textSecondary,
        onSecondary = p.bg,
        secondaryContainer = p.surface,
        onSecondaryContainer = p.textPrimary,
        background = p.bg,
        onBackground = p.textPrimary,
        surface = p.cardBg,
        onSurface = p.textPrimary,
        surfaceVariant = p.surface,
        onSurfaceVariant = p.textSecondary,
        outline = p.border,
        outlineVariant = p.border,
        error = p.danger
    )
} else {
    lightColorScheme(
        primary = p.accent,
        onPrimary = Color.White,
        primaryContainer = p.surfaceActive,
        onPrimaryContainer = Color(0xFF004099),
        secondary = p.textSecondary,
        onSecondary = Color.White,
        secondaryContainer = p.surface,
        onSecondaryContainer = p.textPrimary,
        background = p.bg,
        onBackground = p.textPrimary,
        surface = p.cardBg,
        onSurface = p.textPrimary,
        surfaceVariant = p.surface,
        onSurfaceVariant = p.textSecondary,
        outline = p.border,
        outlineVariant = p.border,
        error = p.danger
    )
}

private val ChatHubTypography = Typography(
    headlineSmall = TextStyle(
        fontSize = 22.sp,
        lineHeight = 28.sp,
        fontWeight = FontWeight.Bold,
        letterSpacing = (-0.4).sp
    ),
    titleMedium = TextStyle(
        fontSize = 16.sp,
        lineHeight = 22.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.1).sp
    ),
    titleSmall = TextStyle(
        fontSize = 14.5.sp,
        lineHeight = 20.sp,
        fontWeight = FontWeight.Medium
    ),
    bodyMedium = TextStyle(
        fontSize = 14.5.sp,
        lineHeight = 20.sp,
        fontWeight = FontWeight.Normal
    ),
    bodySmall = TextStyle(
        fontSize = 13.sp,
        lineHeight = 18.sp,
        fontWeight = FontWeight.Normal
    ),
    labelMedium = TextStyle(
        fontSize = 12.5.sp,
        lineHeight = 16.sp,
        fontWeight = FontWeight.Medium
    ),
    labelSmall = TextStyle(
        fontSize = 11.5.sp,
        lineHeight = 15.sp,
        fontWeight = FontWeight.Normal,
        fontFeatureSettings = "tnum"
    )
)

@Composable
fun ChatHubTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit
) {
    val palette = if (darkTheme) DarkChatHubPalette else LightChatHubPalette
    CompositionLocalProvider(LocalChatHubPalette provides palette) {
        MaterialTheme(
            colorScheme = toMaterialScheme(palette),
            typography = ChatHubTypography,
            content = content
        )
    }
}
