package vn.chathub.android.ui.settings

import android.widget.Toast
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import vn.chathub.android.core.data.QuickReplyEntity
import vn.chathub.android.core.data.UserSettings
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.notification.PermissionHelper
import vn.chathub.android.ui.components.ServiceBadgeIcon
import vn.chathub.android.ui.theme.ChatHubThemeTokens

@Composable
fun SettingsScreen(
    settings: UserSettings,
    quickReplies: List<QuickReplyEntity>,
    permissionGranted: Boolean,
    postNotificationGranted: Boolean,
    listenerConnected: Boolean,
    onBack: () -> Unit,
    onOpenDiagnostics: () -> Unit,
    onRequestPostNotification: () -> Unit,
    onToggleHeadsUp: (Boolean) -> Unit,
    onToggleInAppSound: (Boolean) -> Unit,
    onSendTestNotification: () -> Boolean,
    onToggleAutoSyncRead: (Boolean) -> Unit,
    onToggleKeepRecalled: (Boolean) -> Unit,
    onChangeRetentionDays: (Int) -> Unit,
    onAddQuickReply: (String) -> Unit,
    onDeleteQuickReply: (Long) -> Unit,
    onRunCleanup: ((Int) -> Unit) -> Unit,
    onClearAllHistory: () -> Unit,
    modifier: Modifier = Modifier
) {
    val colors = ChatHubThemeTokens.colors
    val context = LocalContext.current
    var newReplyText by remember { mutableStateOf("") }
    var confirmClearDialog by remember { mutableStateOf(false) }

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
                text = "Cài đặt",
                fontSize = 17.sp,
                fontWeight = FontWeight.SemiBold,
                color = colors.textPrimary
            )
        }
        HorizontalDivider(thickness = 0.5.dp, color = colors.border)

        LazyColumn(
            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
            modifier = Modifier.weight(1f)
        ) {
            // Section 1: Heads-up Notifications & Sound (Mode 2)
            item {
                SettingsGroup(title = "Thông báo nổi & Âm báo") {
                    SettingToggleRow(
                        title = "Thông báo nổi riêng của ChatHub",
                        subtitle = if (postNotificationGranted) {
                            "Hiện banner nổi kèm âm báo, nút Trả lời nhanh và chạm để mở thẳng vào ChatHub"
                        } else {
                            "Cần cấp quyền Thông báo để hiển thị banner nổi và âm báo"
                        },
                        checked = settings.headsUpNotificationsEnabled && postNotificationGranted,
                        onCheckedChange = { enabled ->
                            if (enabled && !postNotificationGranted) {
                                onToggleHeadsUp(true)
                                onRequestPostNotification()
                            } else {
                                onToggleHeadsUp(enabled)
                            }
                        }
                    )
                    InsetDivider()
                    SettingToggleRow(
                        title = "Âm báo nhẹ khi đang mở ChatHub",
                        subtitle = "Phát tiếng thông báo ngắn khi có tin mới đến lúc bạn đang dùng app",
                        checked = settings.inAppSoundEnabled,
                        onCheckedChange = onToggleInAppSound
                    )
                    InsetDivider()
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                if (!postNotificationGranted) {
                                    onRequestPostNotification()
                                } else {
                                    val ok = onSendTestNotification()
                                    if (!ok) {
                                        Toast.makeText(context, "Hãy bật thông báo cho ChatHub trong cài đặt", Toast.LENGTH_SHORT).show()
                                    }
                                }
                            }
                            .padding(horizontal = 16.dp, vertical = 13.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.NotificationsActive,
                            contentDescription = null,
                            tint = colors.accent,
                            modifier = Modifier.size(18.dp)
                        )
                        Spacer(Modifier.width(10.dp))
                        Text(
                            text = if (postNotificationGranted) "Gửi thông báo nổi thử nghiệm" else "Cấp quyền thông báo ngay",
                            fontSize = 14.5.sp,
                            fontWeight = FontWeight.Medium,
                            color = colors.accent
                        )
                    }
                    InsetDivider()
                    Column(modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
                        Text(
                            text = "Tránh báo trùng với Zalo & Messenger",
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                            color = colors.textPrimary
                        )
                        Spacer(Modifier.height(3.dp))
                        Text(
                            text = "Chuyển thông báo của app gốc sang Im lặng (không tắt hẳn) để chỉ ChatHub kêu chuông và hiện banner nổi.",
                            fontSize = 12.5.sp,
                            lineHeight = 17.sp,
                            color = colors.textSecondary
                        )
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            CompactAppNotifPill(
                                platform = Platform.MESSENGER,
                                onClick = {
                                    PermissionHelper.openAppNotificationSettings(
                                        context,
                                        Platform.MESSENGER.primaryPackage
                                    )
                                }
                            )
                            CompactAppNotifPill(
                                platform = Platform.ZALO,
                                onClick = {
                                    PermissionHelper.openAppNotificationSettings(
                                        context,
                                        Platform.ZALO.primaryPackage
                                    )
                                }
                            )
                        }
                    }
                }
            }

            // Section 2: Connection & Setup
            item {
                SettingsGroup(title = "Kết nối & Quyền hệ thống") {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable(onClick = onOpenDiagnostics)
                            .padding(horizontal = 16.dp, vertical = 14.dp)
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = "Thiết lập & Chẩn đoán",
                                fontSize = 14.5.sp,
                                fontWeight = FontWeight.Medium,
                                color = colors.textPrimary
                            )
                            Spacer(Modifier.height(2.dp))
                            Text(
                                text = when {
                                    permissionGranted && listenerConnected -> "Đang hoạt động với Messenger và Zalo"
                                    permissionGranted -> "Đã cấp quyền · Chờ kết nối hệ thống"
                                    else -> "Chưa bật quyền Truy cập thông báo"
                                },
                                fontSize = 12.5.sp,
                                color = if (permissionGranted && listenerConnected) colors.onlineDot else colors.warnText
                            )
                        }
                        Icon(
                            imageVector = Icons.AutoMirrored.Outlined.KeyboardArrowRight,
                            contentDescription = null,
                            tint = colors.textMuted,
                            modifier = Modifier.size(20.dp)
                        )
                    }
                    InsetDivider()
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                PermissionHelper.openAppNotificationSettings(context)
                            }
                            .padding(horizontal = 16.dp, vertical = 14.dp)
                    ) {
                        Text(
                            text = "Tùy chỉnh âm chuông & kênh ChatHub",
                            fontSize = 14.5.sp,
                            color = colors.textPrimary,
                            modifier = Modifier.weight(1f)
                        )
                        Icon(
                            imageVector = Icons.AutoMirrored.Outlined.KeyboardArrowRight,
                            contentDescription = null,
                            tint = colors.textMuted,
                            modifier = Modifier.size(20.dp)
                        )
                    }
                }
            }

            // Section 3: Sync & Storage Behavior
            item {
                SettingsGroup(title = "Đồng bộ và lưu trữ") {
                    SettingToggleRow(
                        title = "Tự đánh dấu đã đọc app gốc khi mở chat",
                        subtitle = "Tắt mặc định để giữ phiên trả lời nhanh luôn sống (bạn vẫn có thể vuốt hoặc bấm ✓✓ để đánh dấu đã đọc)",
                        checked = settings.autoSyncReadOnOpen,
                        onCheckedChange = onToggleAutoSyncRead
                    )
                    InsetDivider()
                    SettingToggleRow(
                        title = "Giữ bản ghi tin nhắn thu hồi",
                        subtitle = "Gắn nhãn nhẹ thay vì xóa nội dung đã ghi nhận trên máy",
                        checked = settings.keepRecalledMessages,
                        onCheckedChange = onToggleKeepRecalled
                    )
                    InsetDivider()
                    Column(modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
                        Text(
                            text = "Thời hạn lưu lịch sử cục bộ",
                            fontSize = 14.5.sp,
                            fontWeight = FontWeight.Medium,
                            color = colors.textPrimary
                        )
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            listOf(30 to "30 ngày", 90 to "90 ngày", 0 to "Không giới hạn").forEach { (days, label) ->
                                val selected = settings.retentionDays == days
                                Box(
                                    contentAlignment = Alignment.Center,
                                    modifier = Modifier
                                        .height(32.dp)
                                        .clip(RoundedCornerShape(8.dp))
                                        .background(if (selected) colors.accentSoft else colors.surface)
                                        .clickable { onChangeRetentionDays(days) }
                                        .padding(horizontal = 12.dp)
                                ) {
                                    Text(
                                        text = label,
                                        fontSize = 12.5.sp,
                                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                                        color = if (selected) colors.accent else colors.textSecondary
                                    )
                                }
                            }
                        }
                    }
                }
            }

            // Section 4: Quick Replies
            item {
                SettingsGroup(title = "Mẫu trả lời nhanh") {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 10.dp)
                    ) {
                        Box(
                            contentAlignment = Alignment.CenterStart,
                            modifier = Modifier
                                .weight(1f)
                                .height(38.dp)
                                .clip(RoundedCornerShape(10.dp))
                                .background(colors.surface)
                                .padding(horizontal = 12.dp)
                        ) {
                            if (newReplyText.isEmpty()) {
                                Text(
                                    text = "Thêm mẫu trả lời...",
                                    fontSize = 13.5.sp,
                                    color = colors.textMuted
                                )
                            }
                            BasicTextField(
                                value = newReplyText,
                                onValueChange = { newReplyText = it },
                                singleLine = true,
                                textStyle = MaterialTheme.typography.bodyMedium.copy(
                                    fontSize = 13.5.sp,
                                    color = colors.textPrimary
                                ),
                                cursorBrush = SolidColor(colors.accent),
                                modifier = Modifier.fillMaxWidth()
                            )
                        }
                        Spacer(Modifier.width(8.dp))
                        val enabled = newReplyText.isNotBlank()
                        Box(
                            contentAlignment = Alignment.Center,
                            modifier = Modifier
                                .size(38.dp)
                                .clip(RoundedCornerShape(10.dp))
                                .background(if (enabled) colors.accent else colors.surface)
                                .clickable(enabled = enabled) {
                                    onAddQuickReply(newReplyText)
                                    newReplyText = ""
                                }
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.Add,
                                contentDescription = "Thêm",
                                tint = if (enabled) Color.White else colors.textMuted,
                                modifier = Modifier.size(18.dp)
                            )
                        }
                    }

                    quickReplies.forEach { qr ->
                        InsetDivider()
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 16.dp, end = 6.dp, top = 4.dp, bottom = 4.dp)
                        ) {
                            Text(
                                text = qr.text,
                                fontSize = 14.sp,
                                color = colors.textPrimary,
                                modifier = Modifier.weight(1f)
                            )
                            IconButton(
                                onClick = { onDeleteQuickReply(qr.id) },
                                modifier = Modifier.size(34.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Outlined.Close,
                                    contentDescription = "Xóa mẫu",
                                    tint = colors.textMuted,
                                    modifier = Modifier.size(16.dp)
                                )
                            }
                        }
                    }
                }
            }

            // Section 5: Maintenance & Privacy
            item {
                SettingsGroup(title = "Dữ liệu cục bộ") {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                onRunCleanup { pruned ->
                                    Toast.makeText(
                                        context,
                                        "Đã dọn $pruned tệp tạm",
                                        Toast.LENGTH_SHORT
                                    ).show()
                                }
                            }
                            .padding(horizontal = 16.dp, vertical = 14.dp)
                    ) {
                        Text(
                            text = "Dọn tệp ảnh đệm mồ côi",
                            fontSize = 14.5.sp,
                            color = colors.textPrimary
                        )
                    }
                    InsetDivider()
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { confirmClearDialog = true }
                            .padding(horizontal = 16.dp, vertical = 14.dp)
                    ) {
                        Text(
                            text = "Xóa toàn bộ lịch sử cục bộ",
                            fontSize = 14.5.sp,
                            color = colors.danger
                        )
                    }
                }

                Spacer(Modifier.height(12.dp))

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.padding(horizontal = 6.dp)
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Lock,
                        contentDescription = null,
                        tint = colors.textMuted,
                        modifier = Modifier.size(14.dp)
                    )
                    Spacer(Modifier.width(6.dp))
                    Text(
                        text = "100% cục bộ trên máy: không xin quyền Internet, không đăng nhập lại, chỉ điều phối trực tiếp 2 ứng dụng Messenger và Zalo gốc.",
                        fontSize = 12.sp,
                        color = colors.textMuted
                    )
                }
            }
        }
    }

    if (confirmClearDialog) {
        AlertDialog(
            onDismissRequest = { confirmClearDialog = false },
            title = { Text("Xóa lịch sử cục bộ") },
            text = {
                Text("Thao tác này chỉ xóa bản lưu trong ChatHub, không ảnh hưởng tin nhắn trong ứng dụng Zalo và Messenger gốc.")
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        confirmClearDialog = false
                        onClearAllHistory()
                        Toast.makeText(context, "Đã xóa lịch sử cục bộ", Toast.LENGTH_SHORT).show()
                    }
                ) {
                    Text("Xóa hết", color = colors.danger)
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmClearDialog = false }) {
                    Text("Hủy")
                }
            }
        )
    }
}

@Composable
private fun CompactAppNotifPill(
    platform: Platform,
    onClick: () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .height(34.dp)
            .clip(RoundedCornerShape(9.dp))
            .background(colors.surface)
            .border(0.5.dp, colors.border, RoundedCornerShape(9.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp)
    ) {
        ServiceBadgeIcon(platform = platform, modifier = Modifier.size(15.dp))
        Spacer(Modifier.width(6.dp))
        Text(
            text = "TB ${platform.displayName}",
            fontSize = 12.5.sp,
            fontWeight = FontWeight.Medium,
            color = colors.textPrimary
        )
    }
}

@Composable
private fun SettingsGroup(
    title: String,
    content: @Composable () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Column {
        Text(
            text = title,
            fontSize = 12.5.sp,
            fontWeight = FontWeight.Medium,
            color = colors.textSecondary,
            modifier = Modifier.padding(start = 6.dp, bottom = 8.dp)
        )
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(14.dp))
                .background(colors.cardBg)
                .border(0.5.dp, colors.border, RoundedCornerShape(14.dp))
        ) {
            content()
        }
    }
}

@Composable
private fun InsetDivider() {
    HorizontalDivider(
        thickness = 0.5.dp,
        color = ChatHubThemeTokens.colors.border,
        modifier = Modifier.padding(start = 16.dp)
    )
}

@Composable
private fun SettingToggleRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 12.dp)
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                fontSize = 14.5.sp,
                fontWeight = FontWeight.Medium,
                color = colors.textPrimary
            )
            Spacer(Modifier.height(2.dp))
            Text(
                text = subtitle,
                fontSize = 12.5.sp,
                lineHeight = 17.sp,
                color = colors.textSecondary
            )
        }
        Spacer(Modifier.width(12.dp))
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}
