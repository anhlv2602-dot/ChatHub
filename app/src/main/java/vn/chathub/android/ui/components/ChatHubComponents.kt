package vn.chathub.android.ui.components

import android.graphics.BitmapFactory
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vn.chathub.android.R
import vn.chathub.android.core.data.TextNormalizer
import vn.chathub.android.core.model.Platform
import vn.chathub.android.ui.ServiceScope
import vn.chathub.android.ui.theme.ChatHubThemeTokens
import java.io.File
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import kotlin.math.abs

private val AvatarPalette = listOf(
    Color(0xFF3B82F6),
    Color(0xFF0EA5E9),
    Color(0xFF14B8A6),
    Color(0xFF6366F1),
    Color(0xFF8B5CF6),
    Color(0xFFEC4899),
    Color(0xFFF59E0B),
    Color(0xFF10B981)
)

fun pickAvatarColor(seed: String): Color {
    var hash = 0
    for (ch in seed) {
        hash = hash * 31 + ch.code
    }
    return AvatarPalette[abs(hash) % AvatarPalette.size]
}

@Composable
fun rememberLocalImageBitmap(path: String?): ImageBitmap? {
    val bitmap by produceState<ImageBitmap?>(initialValue = null, key1 = path) {
        value = if (path.isNullOrBlank()) {
            null
        } else {
            withContext(Dispatchers.IO) {
                runCatching {
                    val file = File(path)
                    if (file.exists() && file.length() > 0L) {
                        BitmapFactory.decodeFile(file.absolutePath)?.asImageBitmap()
                    } else {
                        null
                    }
                }.getOrNull()
            }
        }
    }
    return bitmap
}

@Composable
fun BrandVectorIcon(
    scope: ServiceScope,
    modifier: Modifier = Modifier.size(16.dp),
    alpha: Float = 1f
) {
    val resId = when (scope) {
        ServiceScope.ALL -> R.drawable.ic_brand_all
        ServiceScope.MESSENGER -> R.drawable.ic_brand_messenger
        ServiceScope.ZALO -> R.drawable.ic_brand_zalo
    }
    Image(
        painter = painterResource(id = resId),
        contentDescription = null,
        modifier = modifier.alpha(alpha)
    )
}

@Composable
fun ServiceBadgeIcon(
    platform: Platform,
    modifier: Modifier = Modifier.size(18.dp)
) {
    val resId = when (platform) {
        Platform.MESSENGER -> R.drawable.ic_brand_messenger
        Platform.ZALO -> R.drawable.ic_brand_zalo
    }
    Image(
        painter = painterResource(id = resId),
        contentDescription = platform.displayName,
        modifier = modifier
    )
}

@Composable
fun AvatarWithServiceBadge(
    avatarPath: String?,
    title: String,
    platform: Platform,
    modifier: Modifier = Modifier,
    size: Dp = 48.dp,
    badgeRingColor: Color = ChatHubThemeTokens.colors.bg
) {
    val imageBitmap = rememberLocalImageBitmap(avatarPath)
    val colors = ChatHubThemeTokens.colors
    val badgeSize = 20.dp

    Box(modifier = modifier.size(size)) {
        if (imageBitmap != null) {
            Image(
                bitmap = imageBitmap,
                contentDescription = title,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .fillMaxSize()
                    .clip(CircleShape)
                    .background(colors.surface)
            )
        } else {
            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier
                    .fillMaxSize()
                    .clip(CircleShape)
                    .background(pickAvatarColor(title))
            ) {
                Text(
                    text = TextNormalizer.computeInitials(title),
                    color = Color.White,
                    fontSize = (size.value * 0.32f).sp,
                    fontWeight = FontWeight.SemiBold
                )
            }
        }

        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .offset(x = 2.dp, y = 2.dp)
                .size(badgeSize)
                .clip(CircleShape)
                .background(badgeRingColor)
        ) {
            ServiceBadgeIcon(
                platform = platform,
                modifier = Modifier.size(16.dp)
            )
        }
    }
}

/**
 * Unified ChatHub macOS-inspired top bar with centered segmented switcher
 * ([Tất cả] [Messenger] [Zalo]) and quiet monochrome right toolbar actions.
 */
@Composable
fun UnifiedTopBar(
    activeScope: ServiceScope,
    totalUnread: Int,
    messengerUnread: Int,
    zaloUnread: Int,
    isExpandedWidth: Boolean,
    showAttentionDot: Boolean,
    onSelectScope: (ServiceScope) -> Unit,
    onOpenActiveNativeApp: (() -> Unit)?,
    onOpenSettings: () -> Unit,
    modifier: Modifier = Modifier
) {
    val colors = ChatHubThemeTokens.colors

    Box(
        modifier = modifier
            .fillMaxWidth()
            .background(colors.barBg)
            .statusBarsPadding()
    ) {
        if (isExpandedWidth) {
            // macOS-proportion 3-column header for HONOR Magic V5 unfolded display
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(48.dp)
                    .padding(horizontal = 12.dp)
            ) {
                // Left quiet brand mark
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.align(Alignment.CenterStart)
                ) {
                    BrandVectorIcon(
                        scope = ServiceScope.ALL,
                        modifier = Modifier.size(18.dp)
                    )
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = "ChatHub",
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = colors.textPrimary
                    )
                }

                // Centered segmented switcher
                SegmentedServiceSwitcher(
                    activeScope = activeScope,
                    totalUnread = totalUnread,
                    messengerUnread = messengerUnread,
                    zaloUnread = zaloUnread,
                    compact = false,
                    onSelectScope = onSelectScope,
                    modifier = Modifier.align(Alignment.Center)
                )

                // Right quiet monochrome actions
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                    modifier = Modifier.align(Alignment.CenterEnd)
                ) {
                    if (onOpenActiveNativeApp != null) {
                        IconButton(
                            onClick = onOpenActiveNativeApp,
                            modifier = Modifier.size(34.dp)
                        ) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Outlined.OpenInNew,
                                contentDescription = "Mở ứng dụng gốc",
                                tint = colors.textSecondary,
                                modifier = Modifier.size(18.dp)
                            )
                        }
                    }
                    SettingsIconButton(
                        showAttentionDot = showAttentionDot,
                        onClick = onOpenSettings
                    )
                }
            }
        } else {
            // Compact cover-display header: Segmented switcher fills main width + quiet settings gear
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(52.dp)
                    .padding(start = 12.dp, end = 6.dp)
            ) {
                SegmentedServiceSwitcher(
                    activeScope = activeScope,
                    totalUnread = totalUnread,
                    messengerUnread = messengerUnread,
                    zaloUnread = zaloUnread,
                    compact = true,
                    onSelectScope = onSelectScope,
                    modifier = Modifier.weight(1f)
                )
                Spacer(Modifier.width(6.dp))
                SettingsIconButton(
                    showAttentionDot = showAttentionDot,
                    onClick = onOpenSettings
                )
            }
        }

        HorizontalDivider(
            thickness = 0.5.dp,
            color = colors.border,
            modifier = Modifier.align(Alignment.BottomCenter)
        )
    }
}

@Composable
private fun SettingsIconButton(
    showAttentionDot: Boolean,
    onClick: () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Box {
        IconButton(
            onClick = onClick,
            modifier = Modifier.size(36.dp)
        ) {
            Icon(
                imageVector = Icons.Outlined.Settings,
                contentDescription = "Cài đặt",
                tint = colors.textSecondary,
                modifier = Modifier.size(19.dp)
            )
        }
        if (showAttentionDot) {
            Box(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .offset(x = (-6).dp, y = 7.dp)
                    .size(7.dp)
                    .clip(CircleShape)
                    .background(Color(0xFFE89B1C))
            )
        }
    }
}

@Composable
private fun SegmentedServiceSwitcher(
    activeScope: ServiceScope,
    totalUnread: Int,
    messengerUnread: Int,
    zaloUnread: Int,
    compact: Boolean,
    onSelectScope: (ServiceScope) -> Unit,
    modifier: Modifier = Modifier
) {
    val colors = ChatHubThemeTokens.colors
    val outerRadius = 10.dp
    val innerRadius = 8.dp // outerRadius (10) - padding (2) = nested radius!

    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        modifier = modifier
            .height(34.dp)
            .clip(RoundedCornerShape(outerRadius))
            .background(colors.trackBg)
            .padding(2.dp)
    ) {
        val items = listOf(
            Triple(ServiceScope.ALL, "Tất cả", totalUnread),
            Triple(ServiceScope.MESSENGER, "Messenger", messengerUnread),
            Triple(ServiceScope.ZALO, "Zalo", zaloUnread)
        )
        val compactWeights = mapOf(
            ServiceScope.ALL to 0.92f,
            ServiceScope.MESSENGER to 1.26f,
            ServiceScope.ZALO to 0.82f
        )

        items.forEach { (scope, label, unread) ->
            val selected = activeScope == scope
            val pillBg by animateColorAsState(
                targetValue = if (selected) colors.pillBg else Color.Transparent,
                animationSpec = tween(durationMillis = 120),
                label = "segBg"
            )
            val textColor by animateColorAsState(
                targetValue = if (selected) colors.textPrimary else colors.textSecondary,
                animationSpec = tween(durationMillis = 120),
                label = "segFg"
            )

            val itemModifier = if (compact) {
                Modifier.weight(compactWeights[scope] ?: 1f)
            } else {
                Modifier.defaultMinSize(minWidth = 96.dp)
            }

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.Center,
                modifier = itemModifier
                    .height(30.dp)
                    .then(
                        if (selected && !colors.isDark) {
                            Modifier.shadow(
                                elevation = 1.5.dp,
                                shape = RoundedCornerShape(innerRadius),
                                ambientColor = Color(0x18000000),
                                spotColor = Color(0x18000000)
                            )
                        } else {
                            Modifier
                        }
                    )
                    .clip(RoundedCornerShape(innerRadius))
                    .background(pillBg)
                    .then(
                        if (selected) {
                            Modifier.border(0.5.dp, colors.pillBorder, RoundedCornerShape(innerRadius))
                        } else {
                            Modifier
                        }
                    )
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        onClick = { onSelectScope(scope) }
                    )
                    .padding(horizontal = if (compact) 4.dp else 12.dp)
            ) {
                BrandVectorIcon(
                    scope = scope,
                    modifier = Modifier.size(if (compact) 15.dp else 16.dp),
                    alpha = if (selected) 1f else 0.72f
                )
                Spacer(Modifier.width(if (compact) 4.dp else 6.dp))
                Text(
                    text = label,
                    fontSize = if (compact) 12.sp else 12.5.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    color = textColor,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
                if (unread > 0) {
                    Spacer(Modifier.width(5.dp))
                    Box(
                        contentAlignment = Alignment.Center,
                        modifier = Modifier
                            .defaultMinSize(minWidth = 16.dp)
                            .height(16.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .background(colors.unreadBadge)
                            .padding(horizontal = 4.dp)
                    ) {
                        Text(
                            text = if (unread > 99) "99+" else unread.toString(),
                            color = Color.White,
                            fontSize = 10.sp,
                            fontWeight = FontWeight.SemiBold,
                            lineHeight = 10.sp
                        )
                    }
                }
            }
        }
    }
}

object TimeFormatter {
    private val hmFormat = SimpleDateFormat("HH:mm", Locale.getDefault())
    private val dmFormat = SimpleDateFormat("dd/MM", Locale.getDefault())
    private val fullDateFormat = SimpleDateFormat("dd/MM/yyyy", Locale.getDefault())

    fun formatRelativeVi(timestampMs: Long, nowMs: Long = System.currentTimeMillis()): String {
        if (timestampMs <= 0L) return ""
        val diff = (nowMs - timestampMs).coerceAtLeast(0L)
        val minutes = diff / 60_000L
        if (minutes < 1L) return "Vừa xong"
        if (minutes < 60L) return "$minutes phút"

        val nowCal = Calendar.getInstance().apply { timeInMillis = nowMs }
        val tsCal = Calendar.getInstance().apply { timeInMillis = timestampMs }
        val sameYear = nowCal.get(Calendar.YEAR) == tsCal.get(Calendar.YEAR)
        val dayDiff = if (sameYear) {
            nowCal.get(Calendar.DAY_OF_YEAR) - tsCal.get(Calendar.DAY_OF_YEAR)
        } else {
            (diff / 86_400_000L).toInt()
        }

        return when {
            dayDiff == 0 -> hmFormat.format(Date(timestampMs))
            dayDiff == 1 -> "Hôm qua"
            dayDiff in 2..6 -> when (tsCal.get(Calendar.DAY_OF_WEEK)) {
                Calendar.MONDAY -> "T2"
                Calendar.TUESDAY -> "T3"
                Calendar.WEDNESDAY -> "T4"
                Calendar.THURSDAY -> "T5"
                Calendar.FRIDAY -> "T6"
                Calendar.SATURDAY -> "T7"
                else -> "CN"
            }
            else -> dmFormat.format(Date(timestampMs))
        }
    }

    fun formatClock(timestampMs: Long): String = hmFormat.format(Date(timestampMs))

    fun formatSessionHeader(timestampMs: Long, nowMs: Long = System.currentTimeMillis()): String {
        val nowCal = Calendar.getInstance().apply { timeInMillis = nowMs }
        val tsCal = Calendar.getInstance().apply { timeInMillis = timestampMs }
        val sameYear = nowCal.get(Calendar.YEAR) == tsCal.get(Calendar.YEAR)
        val dayDiff = if (sameYear) {
            nowCal.get(Calendar.DAY_OF_YEAR) - tsCal.get(Calendar.DAY_OF_YEAR)
        } else {
            ((nowMs - timestampMs).coerceAtLeast(0L) / 86_400_000L).toInt()
        }
        val clock = hmFormat.format(Date(timestampMs))
        return when (dayDiff) {
            0 -> "Hôm nay $clock"
            1 -> "Hôm qua $clock"
            else -> "${fullDateFormat.format(Date(timestampMs))} $clock"
        }
    }
}
