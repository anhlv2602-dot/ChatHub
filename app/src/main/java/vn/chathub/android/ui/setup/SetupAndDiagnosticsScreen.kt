package vn.chathub.android.ui.setup

import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import vn.chathub.android.core.model.InspectorEntry
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.notification.PermissionHelper
import vn.chathub.android.ui.ServiceScope
import vn.chathub.android.ui.components.BrandVectorIcon
import vn.chathub.android.ui.components.ServiceBadgeIcon
import vn.chathub.android.ui.components.TimeFormatter
import vn.chathub.android.ui.theme.ChatHubThemeTokens

@Composable
fun SetupAndDiagnosticsScreen(
    permissionGranted: Boolean,
    listenerConnected: Boolean,
    inspectorEntries: List<InspectorEntry>,
    onBack: () -> Unit,
    onClearInspector: () -> Unit,
    modifier: Modifier = Modifier
) {
    val colors = ChatHubThemeTokens.colors
    val context = LocalContext.current
    val zaloInstalled = PermissionHelper.isPlatformInstalled(context, Platform.ZALO)
    val messengerInstalled = PermissionHelper.isPlatformInstalled(context, Platform.MESSENGER)
    val batteryUnrestricted = PermissionHelper.isIgnoringBatteryOptimizations(context)
    val isHonor = PermissionHelper.isHonorOrHuaweiDevice()
    var showInspector by rememberSaveable { mutableStateOf(false) }

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.groupedBg)
            .statusBarsPadding()
            .navigationBarsPadding()
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .fillMaxWidth()
                .height(52.dp)
                .background(colors.barBg)
                .padding(horizontal = 4.dp)
        ) {
            IconButton(onClick = onBack, modifier = Modifier.size(40.dp)) {
                Icon(
                    imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                    contentDescription = "Quay lại",
                    tint = colors.textPrimary,
                    modifier = Modifier.size(21.dp)
                )
            }
            Text(
                text = "Thiết lập ChatHub",
                fontSize = 17.sp,
                fontWeight = FontWeight.SemiBold,
                color = colors.textPrimary,
                modifier = Modifier.weight(1f)
            )
            if (permissionGranted) {
                IconButton(
                    onClick = { PermissionHelper.requestRebindIfEnabled(context) },
                    modifier = Modifier.size(40.dp)
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Refresh,
                        contentDescription = "Kết nối lại",
                        tint = colors.textSecondary,
                        modifier = Modifier.size(19.dp)
                    )
                }
            }
        }
        HorizontalDivider(thickness = 0.5.dp, color = colors.border)

        LazyColumn(
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
            modifier = Modifier.weight(1f)
        ) {
            // Calm product header
            item {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.padding(horizontal = 4.dp, vertical = 4.dp)
                ) {
                    Box(
                        contentAlignment = Alignment.Center,
                        modifier = Modifier
                            .size(44.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(colors.cardBg)
                            .border(0.5.dp, colors.border, RoundedCornerShape(12.dp))
                    ) {
                        BrandVectorIcon(scope = ServiceScope.ALL, modifier = Modifier.size(24.dp))
                    }
                    Spacer(Modifier.width(12.dp))
                    Column {
                        Text(
                            text = "Hộp thư chung Messenger & Zalo",
                            fontSize = 16.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = colors.textPrimary
                        )
                        Text(
                            text = "Chạy cục bộ trên máy, không cần đăng nhập lại",
                            fontSize = 13.sp,
                            color = colors.textSecondary
                        )
                    }
                }
            }

            // Step 1: Notification Access
            item {
                SetupCard(
                    title = "Truy cập thông báo",
                    done = permissionGranted && listenerConnected
                ) {
                    Text(
                        text = when {
                            permissionGranted && listenerConnected -> "Đã kết nối và sẵn sàng nhận tin nhắn từ Messenger và Zalo"
                            permissionGranted -> "Đã bật quyền, đang chờ hệ thống kết nối"
                            else -> "Cho phép ChatHub nhận tin nhắn mới và trả lời nhanh trực tiếp"
                        },
                        fontSize = 13.sp,
                        lineHeight = 18.sp,
                        color = colors.textSecondary
                    )
                    Spacer(Modifier.height(12.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SetupButton(
                            label = if (permissionGranted) "Mở cài đặt quyền" else "Bật Truy cập thông báo",
                            primary = !permissionGranted,
                            onClick = { PermissionHelper.openNotificationListenerSettings(context) }
                        )
                        if (!permissionGranted && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                            SetupButton(
                                label = "Thông tin ứng dụng",
                                primary = false,
                                onClick = { PermissionHelper.openAppDetailsSettings(context) }
                            )
                        }
                    }
                    if (!permissionGranted && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        Spacer(Modifier.height(10.dp))
                        Text(
                            text = "Nếu Android báo cài đặt bị hạn chế: vào Thông tin ứng dụng → dấu 3 chấm (⋮) góc trên phải → Cho phép cài đặt bị hạn chế.",
                            fontSize = 12.sp,
                            lineHeight = 17.sp,
                            color = colors.textMuted
                        )
                    }
                }
            }

            // Step 2: Installed apps summary
            item {
                SetupCard(
                    title = "Ứng dụng đã cài trên máy",
                    done = zaloInstalled || messengerInstalled
                ) {
                    AppDetectedRow(Platform.MESSENGER, messengerInstalled)
                    Spacer(Modifier.height(8.dp))
                    AppDetectedRow(Platform.ZALO, zaloInstalled)
                }
            }

            // Step 3: Battery / MagicOS background launch
            item {
                SetupCard(
                    title = if (isHonor) "Giữ ổn định trên HONOR MagicOS" else "Tối ưu pin nền",
                    done = batteryUnrestricted
                ) {
                    Text(
                        text = if (isHonor) {
                            "Vào Thông tin ứng dụng → Pin → Khởi chạy ứng dụng → chuyển sang Quản lý thủ công để hệ thống không tự ngắt kết nối."
                        } else {
                            "Bỏ giới hạn pin để hệ thống duy trì kết nối nhận tin nhắn ổn định."
                        },
                        fontSize = 13.sp,
                        lineHeight = 18.sp,
                        color = colors.textSecondary
                    )
                    Spacer(Modifier.height(12.dp))
                    SetupButton(
                        label = "Mở cài đặt pin",
                        primary = false,
                        onClick = { PermissionHelper.openAppDetailsSettings(context) }
                    )
                }
            }

            // Collapsible advanced diagnostics (hidden from main experience)
            item {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(14.dp))
                        .background(colors.cardBg)
                        .border(0.5.dp, colors.border, RoundedCornerShape(14.dp))
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { showInspector = !showInspector }
                            .padding(horizontal = 16.dp, vertical = 14.dp)
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = "Chẩn đoán nâng cao",
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Medium,
                                color = colors.textPrimary
                            )
                            Text(
                                text = "${inspectorEntries.size} sự kiện thông báo gần đây trên ${Build.MODEL}",
                                fontSize = 12.sp,
                                color = colors.textMuted
                            )
                        }
                        Icon(
                            imageVector = if (showInspector) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore,
                            contentDescription = null,
                            tint = colors.textMuted
                        )
                    }
                    if (showInspector && inspectorEntries.isNotEmpty()) {
                        HorizontalDivider(thickness = 0.5.dp, color = colors.border)
                        Row(
                            horizontalArrangement = Arrangement.End,
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 6.dp)
                        ) {
                            Text(
                                text = "Xóa nhật ký",
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Medium,
                                color = colors.accent,
                                modifier = Modifier
                                    .clickable(onClick = onClearInspector)
                                    .padding(4.dp)
                            )
                        }
                    }
                }
            }

            if (showInspector) {
                if (inspectorEntries.isEmpty()) {
                    item {
                        Text(
                            text = "Chưa ghi nhận sự kiện nào từ Zalo hoặc Messenger.",
                            fontSize = 12.5.sp,
                            color = colors.textMuted,
                            modifier = Modifier.padding(horizontal = 6.dp)
                        )
                    }
                } else {
                    items(inspectorEntries) { entry ->
                        InspectorRow(entry)
                    }
                }
            }
        }
    }
}

@Composable
private fun SetupCard(
    title: String,
    done: Boolean,
    content: @Composable () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(colors.cardBg)
            .border(0.5.dp, colors.border, RoundedCornerShape(14.dp))
            .padding(16.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                imageVector = if (done) Icons.Outlined.CheckCircle else Icons.Outlined.RadioButtonUnchecked,
                contentDescription = null,
                tint = if (done) colors.onlineDot else colors.textMuted,
                modifier = Modifier.size(19.dp)
            )
            Spacer(Modifier.width(8.dp))
            Text(
                text = title,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                color = colors.textPrimary
            )
        }
        Spacer(Modifier.height(8.dp))
        content()
    }
}

@Composable
private fun AppDetectedRow(platform: Platform, installed: Boolean) {
    val colors = ChatHubThemeTokens.colors
    Row(verticalAlignment = Alignment.CenterVertically) {
        ServiceBadgeIcon(platform = platform, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(10.dp))
        Text(
            text = platform.displayName,
            fontSize = 14.sp,
            color = colors.textPrimary,
            modifier = Modifier.weight(1f)
        )
        Text(
            text = if (installed) "Đã cài" else "Chưa cài",
            fontSize = 12.5.sp,
            color = if (installed) colors.onlineDot else colors.textMuted
        )
    }
}

@Composable
private fun SetupButton(
    label: String,
    primary: Boolean,
    onClick: () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .height(36.dp)
            .clip(RoundedCornerShape(9.dp))
            .background(if (primary) colors.accent else colors.surface)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp)
    ) {
        Text(
            text = label,
            fontSize = 13.sp,
            fontWeight = FontWeight.Medium,
            color = if (primary) Color.White else colors.textPrimary
        )
    }
}

@Composable
private fun InspectorRow(entry: InspectorEntry) {
    val colors = ChatHubThemeTokens.colors
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(colors.cardBg)
            .border(0.5.dp, colors.border, RoundedCornerShape(10.dp))
            .padding(10.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "[${entry.eventType}] ${entry.packageName} (u${entry.userProfileId})",
                fontSize = 11.sp,
                fontWeight = FontWeight.SemiBold,
                fontFamily = FontFamily.Monospace,
                color = colors.textPrimary,
                modifier = Modifier.weight(1f)
            )
            Text(
                text = TimeFormatter.formatClock(entry.timestampMs),
                fontSize = 11.sp,
                color = colors.textMuted
            )
        }
        Spacer(Modifier.height(3.dp))
        Text(
            text = "outcome=${entry.outcome}\n" +
                "shortcut=${entry.shortcutId ?: "-"} tag=${entry.tag ?: "-"} flags=${entry.flagsHex}\n" +
                "style=${entry.isMessagingStyle} grp=${entry.isGroup} msgs=${entry.messageCount} " +
                "reply=${entry.hasReplyAction} markRead=${entry.hasMarkAsReadAction}",
            fontSize = 10.5.sp,
            lineHeight = 14.sp,
            fontFamily = FontFamily.Monospace,
            color = colors.textSecondary
        )
    }
}
