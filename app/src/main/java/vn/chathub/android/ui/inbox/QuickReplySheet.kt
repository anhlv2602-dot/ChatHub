package vn.chathub.android.ui.inbox

import android.widget.Toast
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.automirrored.rounded.Send
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import vn.chathub.android.core.data.MessageEntity
import vn.chathub.android.core.data.QuickReplyEntity
import vn.chathub.android.core.data.ThreadEntity
import vn.chathub.android.core.model.DeliveryStatus
import vn.chathub.android.core.model.MessageDirection
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.notification.ReplyDispatchResult
import vn.chathub.android.ui.components.AvatarWithServiceBadge
import vn.chathub.android.ui.components.ServiceBadgeIcon
import vn.chathub.android.ui.components.TimeFormatter
import vn.chathub.android.ui.components.rememberLocalImageBitmap
import vn.chathub.android.ui.theme.ChatHubThemeTokens

/**
 * Compact 120Hz Quick-Glance & Quick-Reply Bottom Sheet:
 *  - Slides smoothly over TriageInboxPane when user taps the Reply button on a row.
 *  - Shows the latest captured messages cleanly (never a giant empty chat screen).
 *  - Lets user send a 1-line text reply / quick-reply chip immediately, OR tap
 *    "Mở Messenger / Zalo" to jump straight into the full native app for photos/files/history.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QuickReplySheet(
    thread: ThreadEntity,
    messages: List<MessageEntity>,
    quickReplies: List<QuickReplyEntity>,
    canReplyNow: Boolean,
    onDismiss: () -> Unit,
    onSendReply: (String, String, (ReplyDispatchResult) -> Unit) -> Unit,
    onJumpToNativeChat: (ThreadEntity) -> Unit
) {
    val colors = ChatHubThemeTokens.colors
    val context = LocalContext.current
    val platform = Platform.fromId(thread.platform)
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var draft by rememberSaveable(thread.threadKey) { mutableStateOf("") }
    var sending by rememberSaveable(thread.threadKey) { mutableStateOf(false) }

    val displayMessages = if (messages.isNotEmpty()) {
        messages.takeLast(12)
    } else if (thread.lastMessageText.isNotBlank()) {
        listOf(
            MessageEntity(
                id = -1L,
                threadKey = thread.threadKey,
                dedupKey = "fallback_${thread.threadKey}",
                senderName = thread.lastSenderName.ifBlank { thread.title },
                senderNormalized = "",
                direction = if (thread.lastSenderName == "Bạn") {
                    MessageDirection.OUTGOING.name
                } else {
                    MessageDirection.INCOMING.name
                },
                body = thread.lastMessageText,
                bodyNormalized = "",
                timestampMs = thread.lastTimestampMs,
                deliveryStatus = DeliveryStatus.RECEIVED.name
            )
        )
    } else {
        emptyList()
    }

    val listState = rememberLazyListState()
    LaunchedEffect(displayMessages.size) {
        if (displayMessages.isNotEmpty()) {
            listState.scrollToItem(displayMessages.lastIndex)
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = colors.bg,
        contentColor = colors.textPrimary,
        shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp)
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .imePadding()
        ) {
            // Header: Avatar + Title + Primary 1-tap Jump into Native App
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 4.dp)
            ) {
                AvatarWithServiceBadge(
                    avatarPath = thread.avatarLocalPath,
                    title = thread.title,
                    platform = platform,
                    size = 42.dp,
                    badgeRingColor = colors.bg
                )
                Spacer(Modifier.width(12.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = thread.title,
                        fontSize = 15.5.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = colors.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                    Text(
                        text = if (canReplyNow) {
                            "${platform.displayName} · Sẵn sàng trả lời nhanh"
                        } else {
                            "${platform.displayName} · Mở app gốc để nhắn tiếp"
                        },
                        fontSize = 12.sp,
                        color = if (canReplyNow) colors.onlineDot else colors.textMuted,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                }
                Spacer(Modifier.width(8.dp))
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .height(34.dp)
                        .clip(RoundedCornerShape(10.dp))
                        .background(colors.surface)
                        .border(0.5.dp, colors.border, RoundedCornerShape(10.dp))
                        .clickable {
                            onDismiss()
                            onJumpToNativeChat(thread)
                        }
                        .padding(horizontal = 10.dp)
                ) {
                    ServiceBadgeIcon(platform = platform, modifier = Modifier.size(15.dp))
                    Spacer(Modifier.width(5.dp))
                    Text(
                        text = "Mở",
                        fontSize = 12.5.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = colors.textPrimary
                    )
                    Spacer(Modifier.width(3.dp))
                    Icon(
                        imageVector = Icons.AutoMirrored.Outlined.OpenInNew,
                        contentDescription = null,
                        tint = colors.textSecondary,
                        modifier = Modifier.size(13.dp)
                    )
                }
            }

            Spacer(Modifier.height(10.dp))
            HorizontalDivider(thickness = 0.5.dp, color = colors.border)

            // Compact recent messages preview
            LazyColumn(
                state = listState,
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 72.dp, max = 240.dp)
            ) {
                items(displayMessages, key = { it.dedupKey }) { msg ->
                    QuickPreviewBubble(
                        message = msg,
                        platform = platform,
                        showSender = thread.isGroup
                    )
                }
            }

            HorizontalDivider(thickness = 0.5.dp, color = colors.border)

            if (canReplyNow) {
                // Quick-reply template chips (1-tap fills composer so user never misfires)
                if (quickReplies.isNotEmpty()) {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState())
                            .padding(horizontal = 16.dp, vertical = 10.dp)
                    ) {
                        quickReplies.forEach { qr ->
                            Box(
                                contentAlignment = Alignment.Center,
                                modifier = Modifier
                                    .height(30.dp)
                                    .clip(RoundedCornerShape(15.dp))
                                    .background(colors.surface)
                                    .border(0.5.dp, colors.border, RoundedCornerShape(15.dp))
                                    .clickable { draft = qr.text }
                                    .padding(horizontal = 12.dp)
                            ) {
                                Text(
                                    text = qr.text,
                                    fontSize = 12.5.sp,
                                    color = colors.textPrimary,
                                    maxLines = 1
                                )
                            }
                        }
                    }
                } else {
                    Spacer(Modifier.height(10.dp))
                }

                // Inline text composer
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 16.dp, end = 16.dp, bottom = 14.dp)
                ) {
                    Box(
                        contentAlignment = Alignment.CenterStart,
                        modifier = Modifier
                            .weight(1f)
                            .heightIn(min = 42.dp, max = 100.dp)
                            .clip(RoundedCornerShape(21.dp))
                            .background(colors.surface)
                            .padding(horizontal = 14.dp, vertical = 10.dp)
                    ) {
                        if (draft.isEmpty()) {
                            Text(
                                text = "Trả lời nhanh qua ${platform.displayName}...",
                                fontSize = 14.sp,
                                color = colors.textMuted
                            )
                        }
                        BasicTextField(
                            value = draft,
                            onValueChange = { draft = it },
                            maxLines = 4,
                            textStyle = MaterialTheme.typography.bodyMedium.copy(
                                fontSize = 14.sp,
                                color = colors.textPrimary
                            ),
                            cursorBrush = SolidColor(colors.accent),
                            modifier = Modifier.fillMaxWidth()
                        )
                    }

                    Spacer(Modifier.width(8.dp))

                    val canSend = draft.trim().isNotEmpty() && !sending
                    Box(
                        contentAlignment = Alignment.Center,
                        modifier = Modifier
                            .size(40.dp)
                            .clip(CircleShape)
                            .background(if (canSend) colors.accent else colors.surface)
                            .clickable(enabled = canSend) {
                                val textToSend = draft.trim()
                                sending = true
                                onSendReply(thread.threadKey, textToSend) { result ->
                                    sending = false
                                    when (result) {
                                        is ReplyDispatchResult.Sent -> {
                                            draft = ""
                                            Toast.makeText(
                                                context,
                                                "Đã gửi qua ${platform.displayName}",
                                                Toast.LENGTH_SHORT
                                            ).show()
                                        }
                                        is ReplyDispatchResult.ExpiredHandle -> {
                                            Toast.makeText(
                                                context,
                                                "Phiên trả lời đã hết hạn — chạm Mở để nhắn trong ${platform.displayName}",
                                                Toast.LENGTH_SHORT
                                            ).show()
                                        }
                                        is ReplyDispatchResult.Failed -> {
                                            Toast.makeText(
                                                context,
                                                "Chưa gửi được — chạm Mở để nhắn trong ${platform.displayName}",
                                                Toast.LENGTH_SHORT
                                            ).show()
                                        }
                                    }
                                }
                            }
                    ) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Rounded.Send,
                            contentDescription = "Gửi",
                            tint = if (canSend) Color.White else colors.textMuted,
                            modifier = Modifier.size(18.dp)
                        )
                    }
                }
            } else {
                // Clean native-jump CTA when quick-reply notification expired
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 14.dp)
                ) {
                    Text(
                        text = "Cần gửi ảnh, tệp hoặc nhắn tiếp?",
                        fontSize = 13.sp,
                        color = colors.textSecondary,
                        modifier = Modifier.weight(1f)
                    )
                    Spacer(Modifier.width(10.dp))
                    Box(
                        contentAlignment = Alignment.Center,
                        modifier = Modifier
                            .height(36.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .background(colors.accent)
                            .clickable {
                                onDismiss()
                                onJumpToNativeChat(thread)
                            }
                            .padding(horizontal = 14.dp)
                    ) {
                        Text(
                            text = "Mở ${platform.displayName}",
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = Color.White
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun QuickPreviewBubble(
    message: MessageEntity,
    platform: Platform,
    showSender: Boolean
) {
    val colors = ChatHubThemeTokens.colors
    val isOutgoing = message.direction == MessageDirection.OUTGOING.name
    val isFailed = message.deliveryStatus == DeliveryStatus.FAILED.name
    val mediaBitmap = rememberLocalImageBitmap(message.mediaLocalPath)
    val outgoingBg = if (platform == Platform.MESSENGER) colors.messengerBubble else colors.zaloBubble

    Column(
        horizontalAlignment = if (isOutgoing) Alignment.End else Alignment.Start,
        modifier = Modifier.fillMaxWidth()
    ) {
        if (!isOutgoing && showSender && message.senderName.isNotBlank()) {
            Text(
                text = message.senderName,
                fontSize = 11.5.sp,
                fontWeight = FontWeight.Medium,
                color = colors.textMuted,
                modifier = Modifier.padding(start = 6.dp, bottom = 2.dp)
            )
        }

        Column(
            modifier = Modifier
                .widthIn(max = 290.dp)
                .clip(RoundedCornerShape(14.dp))
                .background(if (isOutgoing) outgoingBg else colors.incomingBubble)
                .padding(horizontal = 12.dp, vertical = 8.dp)
        ) {
            if (mediaBitmap != null) {
                Image(
                    bitmap = mediaBitmap,
                    contentDescription = "Ảnh đính kèm",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = 140.dp)
                        .clip(RoundedCornerShape(10.dp))
                )
                Spacer(Modifier.height(6.dp))
            }

            Row(
                verticalAlignment = Alignment.Bottom,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Text(
                    text = message.body,
                    fontSize = 14.sp,
                    lineHeight = 19.sp,
                    fontStyle = if (message.isRecalledOnSource) FontStyle.Italic else FontStyle.Normal,
                    color = if (isOutgoing) Color.White else colors.textPrimary,
                    modifier = Modifier.weight(1f, fill = false)
                )
                Text(
                    text = TimeFormatter.formatClock(message.timestampMs),
                    fontSize = 10.5.sp,
                    color = if (isOutgoing) Color.White.copy(alpha = 0.72f) else colors.textMuted
                )
            }

            if (isFailed) {
                Text(
                    text = "Chưa gửi được",
                    fontSize = 11.sp,
                    color = if (isOutgoing) Color(0xFFFFD6D6) else colors.danger,
                    modifier = Modifier.padding(top = 2.dp)
                )
            }
        }
    }
}
