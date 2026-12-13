package vn.chathub.android.ui.inbox

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.automirrored.outlined.Reply
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.DoneAll
import androidx.compose.material.icons.outlined.MarkChatRead
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSwipeToDismissBoxState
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import vn.chathub.android.core.data.ThreadEntity
import vn.chathub.android.core.model.Platform
import vn.chathub.android.ui.InboxSubFilter
import vn.chathub.android.ui.ServiceScope
import vn.chathub.android.ui.TriageUiState
import vn.chathub.android.ui.components.AvatarWithServiceBadge
import vn.chathub.android.ui.components.ServiceBadgeIcon
import vn.chathub.android.ui.components.TimeFormatter
import vn.chathub.android.ui.theme.ChatHubThemeTokens

/**
 * 100% Native 120Hz Triage Hub (Phương án 2):
 *  - Tap any conversation row -> jumps straight into that exact chat in native Messenger / Zalo.
 *  - Tap the compact Reply icon (when live) or swipe right -> opens QuickReplySheet right over
 *    the list without navigating away or showing empty fake chat screens.
 *  - Zero WebView, zero re-login, zero Mac Zalo conflict, zero background battery drain.
 */
@Composable
fun TriageInboxPane(
    state: TriageUiState,
    permissionGranted: Boolean,
    postNotificationGranted: Boolean,
    headsUpEnabled: Boolean,
    hiddenPreviewPlatforms: Set<Platform>,
    onSearchChange: (String) -> Unit,
    onSubFilterChange: (InboxSubFilter) -> Unit,
    onSelectProfile: (Int?) -> Unit,
    onJumpToNativeChat: (ThreadEntity) -> Unit,
    onOpenQuickReply: (ThreadEntity) -> Unit,
    onMarkRead: (String) -> Unit,
    onTogglePin: (String, Boolean) -> Unit,
    onArchiveThread: (String) -> Unit,
    onDeleteThread: (String) -> Unit,
    onLaunchNativeApp: (Platform) -> Unit,
    onOpenSetup: () -> Unit,
    onRequestPostNotification: () -> Unit,
    onDismissHiddenPreview: (Platform) -> Unit,
    modifier: Modifier = Modifier
) {
    val colors = ChatHubThemeTokens.colors

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.bg)
            .navigationBarsPadding()
    ) {
        // ChatHub macOS header rhythm: Title left, count or quick native launch right
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 10.dp)
        ) {
            Text(
                text = when (state.serviceScope) {
                    ServiceScope.ALL -> "Đoạn chat"
                    ServiceScope.MESSENGER -> "Messenger"
                    ServiceScope.ZALO -> "Zalo"
                },
                style = MaterialTheme.typography.headlineSmall,
                color = colors.textPrimary,
                modifier = Modifier.weight(1f)
            )

            if (state.serviceScope != ServiceScope.ALL) {
                val targetPlatform = if (state.serviceScope == ServiceScope.MESSENGER) {
                    Platform.MESSENGER
                } else {
                    Platform.ZALO
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .height(30.dp)
                        .clip(RoundedCornerShape(9.dp))
                        .background(colors.surface)
                        .border(0.5.dp, colors.border, RoundedCornerShape(9.dp))
                        .clickable { onLaunchNativeApp(targetPlatform) }
                        .padding(horizontal = 10.dp)
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Outlined.OpenInNew,
                        contentDescription = null,
                        tint = colors.accent,
                        modifier = Modifier.size(14.dp)
                    )
                    Spacer(Modifier.width(5.dp))
                    Text(
                        text = "Mở ${targetPlatform.displayName}",
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = colors.textPrimary
                    )
                }
            } else if (state.scopedTotalCount > 0) {
                Text(
                    text = "${state.scopedTotalCount} gần đây",
                    fontSize = 12.5.sp,
                    fontWeight = FontWeight.Medium,
                    color = colors.textMuted
                )
            }
        }

        SearchBarPill(
            query = state.searchQuery,
            placeholder = when (state.serviceScope) {
                ServiceScope.ALL -> "Tìm Messenger & Zalo..."
                ServiceScope.MESSENGER -> "Tìm trong Messenger..."
                ServiceScope.ZALO -> "Tìm trong Zalo..."
            },
            onQueryChange = onSearchChange,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
        )

        Row(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 10.dp)
        ) {
            FilterPill(
                label = "Tất cả",
                selected = state.subFilter == InboxSubFilter.ALL,
                onClick = { onSubFilterChange(InboxSubFilter.ALL) }
            )
            FilterPill(
                label = "Chưa đọc",
                selected = state.subFilter == InboxSubFilter.UNREAD,
                onClick = { onSubFilterChange(InboxSubFilter.UNREAD) }
            )
            FilterPill(
                label = "Đã ghim",
                selected = state.subFilter == InboxSubFilter.PINNED,
                onClick = { onSubFilterChange(InboxSubFilter.PINNED) }
            )

            if (state.availableUserProfiles.size > 1) {
                FilterPill(
                    label = "Mọi không gian",
                    selected = state.selectedUserProfileId == null,
                    onClick = { onSelectProfile(null) }
                )
                state.availableUserProfiles.forEach { profileId ->
                    FilterPill(
                        label = if (profileId == 0) "Chính" else "Song song #$profileId",
                        selected = state.selectedUserProfileId == profileId,
                        onClick = { onSelectProfile(profileId) }
                    )
                }
            }
        }

        // Actionable quiet banners ONLY when user action is needed
        if (!permissionGranted) {
            StatusPillBanner(
                text = "Cần bật Truy cập thông báo để gom tin nhắn",
                ctaLabel = "Bật ngay",
                onClick = onOpenSetup,
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp)
            )
        } else if (headsUpEnabled && !postNotificationGranted) {
            StatusPillBanner(
                text = "Cho phép thông báo để hiện banner nổi & âm báo",
                ctaLabel = "Cho phép",
                onClick = onRequestPostNotification,
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp)
            )
        }

        hiddenPreviewPlatforms.forEach { platform ->
            StatusPillBanner(
                text = "${platform.displayName} đang ẩn xem trước tin nhắn",
                ctaLabel = "Đã hiểu",
                onClick = { onDismissHiddenPreview(platform) },
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp)
            )
        }

        if (state.threads.isEmpty()) {
            CalmEmptyTriage(
                hasFilterOrSearch = state.searchQuery.isNotBlank() || state.subFilter != InboxSubFilter.ALL,
                serviceScope = state.serviceScope,
                permissionGranted = permissionGranted,
                onClearFilter = {
                    onSearchChange("")
                    onSubFilterChange(InboxSubFilter.ALL)
                },
                onOpenSetup = onOpenSetup,
                onLaunchNativeApp = onLaunchNativeApp,
                modifier = Modifier.weight(1f)
            )
        } else {
            LazyColumn(
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
                modifier = Modifier.weight(1f)
            ) {
                items(
                    items = state.threads,
                    key = { it.threadKey }
                ) { thread ->
                    val canReplyNow = thread.threadKey in state.liveReplyKeys
                    SwipeableTriageRow(
                        thread = thread,
                        canReplyNow = canReplyNow,
                        onTapJumpNative = { onJumpToNativeChat(thread) },
                        onOpenQuickReply = { onOpenQuickReply(thread) },
                        onMarkRead = { onMarkRead(thread.threadKey) },
                        onTogglePin = { onTogglePin(thread.threadKey, !thread.isPinned) },
                        onArchive = { onArchiveThread(thread.threadKey) },
                        onDelete = { onDeleteThread(thread.threadKey) }
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun SwipeableTriageRow(
    thread: ThreadEntity,
    canReplyNow: Boolean,
    onTapJumpNative: () -> Unit,
    onOpenQuickReply: () -> Unit,
    onMarkRead: () -> Unit,
    onTogglePin: () -> Unit,
    onArchive: () -> Unit,
    onDelete: () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    var menuExpanded by remember { mutableStateOf(false) }

    val dismissState = rememberSwipeToDismissBoxState(
        confirmValueChange = { value ->
            when (value) {
                SwipeToDismissBoxValue.StartToEnd -> {
                    if (canReplyNow) onOpenQuickReply() else onMarkRead()
                    false
                }
                SwipeToDismissBoxValue.EndToStart -> {
                    onTogglePin()
                    false
                }
                SwipeToDismissBoxValue.Settled -> false
            }
        }
    )

    SwipeToDismissBox(
        state = dismissState,
        backgroundContent = {
            val isStartSwipe = dismissState.dismissDirection == SwipeToDismissBoxValue.StartToEnd
            Box(
                contentAlignment = if (isStartSwipe) Alignment.CenterStart else Alignment.CenterEnd,
                modifier = Modifier
                    .fillMaxSize()
                    .clip(RoundedCornerShape(12.dp))
                    .background(if (isStartSwipe) colors.surfaceActive else colors.surface)
                    .padding(horizontal = 18.dp)
            ) {
                Icon(
                    imageVector = when {
                        isStartSwipe && canReplyNow -> Icons.AutoMirrored.Outlined.Reply
                        isStartSwipe -> Icons.Outlined.MarkChatRead
                        else -> Icons.Outlined.PushPin
                    },
                    contentDescription = null,
                    tint = colors.accent,
                    modifier = Modifier.size(18.dp)
                )
            }
        }
    ) {
        val platform = Platform.fromId(thread.platform)
        val isUnread = thread.unreadCount > 0

        Box {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(colors.bg)
                    .combinedClickable(
                        onClick = onTapJumpNative,
                        onLongClick = { menuExpanded = true }
                    )
                    .padding(start = 10.dp, end = 8.dp, top = 9.dp, bottom = 9.dp)
            ) {
                AvatarWithServiceBadge(
                    avatarPath = thread.avatarLocalPath,
                    title = thread.title,
                    platform = platform,
                    size = 50.dp,
                    badgeRingColor = colors.bg
                )

                Spacer(Modifier.width(12.dp))

                Column(modifier = Modifier.weight(1f)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        if (thread.isPinned) {
                            Icon(
                                imageVector = Icons.Outlined.PushPin,
                                contentDescription = "Đã ghim",
                                tint = colors.textMuted,
                                modifier = Modifier.size(13.dp)
                            )
                            Spacer(Modifier.width(4.dp))
                        }
                        Text(
                            text = thread.title,
                            fontSize = 15.sp,
                            fontWeight = if (isUnread) FontWeight.Bold else FontWeight.Medium,
                            color = colors.textPrimary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f)
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = TimeFormatter.formatRelativeVi(thread.lastTimestampMs),
                            style = MaterialTheme.typography.labelSmall,
                            fontSize = 12.sp,
                            color = if (isUnread) colors.accent else colors.textMuted,
                            fontWeight = if (isUnread) FontWeight.SemiBold else FontWeight.Normal
                        )
                    }

                    Spacer(Modifier.height(3.dp))

                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        val preview = buildString {
                            if (thread.lastSenderName == "Bạn") {
                                append("Bạn: ")
                            } else if (thread.isGroup && thread.lastSenderName.isNotBlank()) {
                                append(thread.lastSenderName)
                                append(": ")
                            }
                            append(thread.lastMessageText)
                        }
                        Text(
                            text = preview,
                            fontSize = 13.5.sp,
                            color = if (isUnread) colors.textPrimary else colors.textSecondary,
                            fontWeight = if (isUnread) FontWeight.Medium else FontWeight.Normal,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f)
                        )

                        if (isUnread) {
                            Spacer(Modifier.width(8.dp))
                            if (platform == Platform.MESSENGER && thread.unreadCount == 1) {
                                Box(
                                    modifier = Modifier
                                        .size(9.dp)
                                        .clip(CircleShape)
                                        .background(colors.accent)
                                )
                            } else {
                                Box(
                                    contentAlignment = Alignment.Center,
                                    modifier = Modifier
                                        .defaultMinSize(minWidth = 18.dp)
                                        .height(18.dp)
                                        .clip(RoundedCornerShape(9.dp))
                                        .background(colors.unreadBadge)
                                        .padding(horizontal = 5.dp)
                                ) {
                                    Text(
                                        text = if (thread.unreadCount > 99) "99+" else thread.unreadCount.toString(),
                                        color = Color.White,
                                        fontSize = 10.5.sp,
                                        fontWeight = FontWeight.Bold,
                                        lineHeight = 11.sp
                                    )
                                }
                            }
                        }
                    }
                }

                // Crisp 1-tap inline Quick-Reply trigger (shown ONLY when live notification reply is active!)
                if (canReplyNow) {
                    Spacer(Modifier.width(8.dp))
                    Box(
                        contentAlignment = Alignment.Center,
                        modifier = Modifier
                            .size(34.dp)
                            .clip(CircleShape)
                            .background(colors.accentSoft)
                            .clickable(onClick = onOpenQuickReply)
                    ) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Outlined.Reply,
                            contentDescription = "Trả lời nhanh",
                            tint = colors.accent,
                            modifier = Modifier.size(17.dp)
                        )
                    }
                }
            }

            DropdownMenu(
                expanded = menuExpanded,
                onDismissRequest = { menuExpanded = false }
            ) {
                DropdownMenuItem(
                    text = {
                        Text(if (canReplyNow) "Xem tin mới & Trả lời nhanh" else "Xem tin mới gần nhất")
                    },
                    leadingIcon = {
                        Icon(Icons.AutoMirrored.Outlined.Reply, null, modifier = Modifier.size(18.dp))
                    },
                    onClick = {
                        menuExpanded = false
                        onOpenQuickReply()
                    }
                )
                DropdownMenuItem(
                    text = { Text("Mở trong ${platform.displayName}") },
                    leadingIcon = {
                        Icon(Icons.AutoMirrored.Outlined.OpenInNew, null, modifier = Modifier.size(18.dp))
                    },
                    onClick = {
                        menuExpanded = false
                        onTapJumpNative()
                    }
                )
                if (isUnread) {
                    DropdownMenuItem(
                        text = { Text("Đánh dấu đã đọc") },
                        leadingIcon = { Icon(Icons.Outlined.DoneAll, null, modifier = Modifier.size(18.dp)) },
                        onClick = {
                            menuExpanded = false
                            onMarkRead()
                        }
                    )
                }
                DropdownMenuItem(
                    text = { Text(if (thread.isPinned) "Bỏ ghim" else "Ghim lên đầu") },
                    leadingIcon = { Icon(Icons.Outlined.PushPin, null, modifier = Modifier.size(18.dp)) },
                    onClick = {
                        menuExpanded = false
                        onTogglePin()
                    }
                )
                DropdownMenuItem(
                    text = { Text("Ẩn khỏi danh sách") },
                    leadingIcon = { Icon(Icons.Outlined.VisibilityOff, null, modifier = Modifier.size(18.dp)) },
                    onClick = {
                        menuExpanded = false
                        onArchive()
                    }
                )
                DropdownMenuItem(
                    text = { Text("Xóa khỏi lịch sử", color = colors.danger) },
                    leadingIcon = {
                        Icon(Icons.Outlined.DeleteOutline, null, tint = colors.danger, modifier = Modifier.size(18.dp))
                    },
                    onClick = {
                        menuExpanded = false
                        onDelete()
                    }
                )
            }
        }
    }
}

@Composable
private fun SearchBarPill(
    query: String,
    placeholder: String,
    onQueryChange: (String) -> Unit,
    modifier: Modifier = Modifier
) {
    val colors = ChatHubThemeTokens.colors
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = modifier
            .height(38.dp)
            .clip(RoundedCornerShape(19.dp))
            .background(colors.surface)
            .padding(horizontal = 12.dp)
    ) {
        Icon(
            imageVector = Icons.Outlined.Search,
            contentDescription = null,
            tint = colors.textMuted,
            modifier = Modifier.size(16.dp)
        )
        Spacer(Modifier.width(8.dp))
        Box(modifier = Modifier.weight(1f)) {
            if (query.isEmpty()) {
                Text(
                    text = placeholder,
                    fontSize = 13.5.sp,
                    color = colors.textMuted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
            }
            BasicTextField(
                value = query,
                onValueChange = onQueryChange,
                singleLine = true,
                textStyle = MaterialTheme.typography.bodyMedium.copy(
                    fontSize = 13.5.sp,
                    color = colors.textPrimary
                ),
                cursorBrush = SolidColor(colors.accent),
                modifier = Modifier.fillMaxWidth()
            )
        }
        if (query.isNotEmpty()) {
            IconButton(
                onClick = { onQueryChange("") },
                modifier = Modifier.size(24.dp)
            ) {
                Icon(
                    imageVector = Icons.Outlined.Close,
                    contentDescription = "Xóa từ khóa",
                    tint = colors.textMuted,
                    modifier = Modifier.size(15.dp)
                )
            }
        }
    }
}

@Composable
private fun FilterPill(
    label: String,
    selected: Boolean,
    onClick: () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .height(30.dp)
            .clip(RoundedCornerShape(15.dp))
            .background(if (selected) colors.accentSoft else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp)
    ) {
        Text(
            text = label,
            fontSize = 13.sp,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
            color = if (selected) colors.accent else colors.textSecondary
        )
    }
}

@Composable
private fun StatusPillBanner(
    text: String,
    ctaLabel: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val colors = ChatHubThemeTokens.colors
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(colors.warnBg)
            .border(0.5.dp, colors.warnBorder, RoundedCornerShape(10.dp))
            .padding(horizontal = 12.dp, vertical = 8.dp)
    ) {
        Text(
            text = text,
            fontSize = 12.5.sp,
            color = colors.warnText,
            modifier = Modifier.weight(1f)
        )
        Spacer(Modifier.width(8.dp))
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .clip(RoundedCornerShape(7.dp))
                .background(colors.accent)
                .clickable(onClick = onClick)
                .padding(horizontal = 10.dp, vertical = 5.dp)
        ) {
            Text(
                text = ctaLabel,
                fontSize = 12.sp,
                fontWeight = FontWeight.SemiBold,
                color = Color.White
            )
        }
    }
}

@Composable
private fun CalmEmptyTriage(
    hasFilterOrSearch: Boolean,
    serviceScope: ServiceScope,
    permissionGranted: Boolean,
    onClearFilter: () -> Unit,
    onOpenSetup: () -> Unit,
    onLaunchNativeApp: (Platform) -> Unit,
    modifier: Modifier = Modifier
) {
    val colors = ChatHubThemeTokens.colors
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 32.dp)
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.height(56.dp)
        ) {
            if (serviceScope == ServiceScope.ALL) {
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .offset(x = (-14).dp)
                        .size(44.dp)
                        .clip(CircleShape)
                        .background(colors.surface)
                ) {
                    ServiceBadgeIcon(platform = Platform.MESSENGER, modifier = Modifier.size(26.dp))
                }
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .offset(x = 14.dp)
                        .size(44.dp)
                        .clip(CircleShape)
                        .background(colors.bg)
                        .border(2.dp, colors.bg, CircleShape)
                        .background(colors.surface)
                ) {
                    ServiceBadgeIcon(platform = Platform.ZALO, modifier = Modifier.size(26.dp))
                }
            } else {
                val p = if (serviceScope == ServiceScope.MESSENGER) Platform.MESSENGER else Platform.ZALO
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .size(48.dp)
                        .clip(CircleShape)
                        .background(colors.surface)
                ) {
                    ServiceBadgeIcon(platform = p, modifier = Modifier.size(28.dp))
                }
            }
        }

        Spacer(Modifier.height(14.dp))

        Text(
            text = when {
                hasFilterOrSearch -> "Không tìm thấy đoạn chat"
                !permissionGranted -> "Bật quyền để gom tin nhắn"
                else -> "Sẵn sàng điều phối Messenger & Zalo"
            },
            fontSize = 16.sp,
            fontWeight = FontWeight.SemiBold,
            color = colors.textPrimary,
            textAlign = TextAlign.Center
        )

        Spacer(Modifier.height(6.dp))

        Text(
            text = when {
                hasFilterOrSearch -> "Thử từ khóa khác hoặc bỏ bộ lọc đang chọn"
                !permissionGranted -> "Cho phép ChatHub đọc thông báo để gom tin nhắn Messenger và Zalo ngay trên máy"
                else -> "Tin nhắn mới sẽ tự động gom về đây. Chạm vào bất kỳ dòng nào để mở thẳng đúng cuộc trò chuyện trên app gốc."
            },
            fontSize = 13.5.sp,
            lineHeight = 19.sp,
            color = colors.textSecondary,
            textAlign = TextAlign.Center
        )

        Spacer(Modifier.height(20.dp))

        when {
            hasFilterOrSearch -> {
                QuietActionPill(label = "Xem tất cả", primary = false, onClick = onClearFilter)
            }
            !permissionGranted -> {
                QuietActionPill(label = "Mở hướng dẫn bật quyền", primary = true, onClick = onOpenSetup)
            }
            else -> {
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    if (serviceScope != ServiceScope.ZALO) {
                        AppLaunchPill(
                            platform = Platform.MESSENGER,
                            onClick = { onLaunchNativeApp(Platform.MESSENGER) }
                        )
                    }
                    if (serviceScope != ServiceScope.MESSENGER) {
                        AppLaunchPill(
                            platform = Platform.ZALO,
                            onClick = { onLaunchNativeApp(Platform.ZALO) }
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun AppLaunchPill(
    platform: Platform,
    onClick: () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .height(36.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(colors.surface)
            .border(0.5.dp, colors.border, RoundedCornerShape(10.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp)
    ) {
        ServiceBadgeIcon(platform = platform, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(7.dp))
        Text(
            text = "Mở ${platform.displayName}",
            fontSize = 13.sp,
            fontWeight = FontWeight.Medium,
            color = colors.textPrimary
        )
    }
}

@Composable
private fun QuietActionPill(
    label: String,
    primary: Boolean,
    onClick: () -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .height(36.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(if (primary) colors.accent else colors.surface)
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp)
    ) {
        Text(
            text = label,
            fontSize = 13.sp,
            fontWeight = FontWeight.Medium,
            color = if (primary) Color.White else colors.textPrimary
        )
    }
}
