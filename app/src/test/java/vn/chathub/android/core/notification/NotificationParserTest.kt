package vn.chathub.android.core.notification

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import vn.chathub.android.core.model.MessageDirection
import vn.chathub.android.core.model.ParsedNotificationResult
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.model.RawNotificationPayload
import vn.chathub.android.core.model.RawStyleMessage

class NotificationParserTest {

    @Test
    fun parsesMessengerGroupMessagingStyleWithSelfReply() {
        val payload = RawNotificationPayload(
            sbnKey = "0|com.facebook.orca|101|null|1000",
            packageName = "com.facebook.orca",
            userProfileId = 0,
            postTimeMs = 1_700_000_100_000L,
            flags = 0,
            category = "msg",
            shortcutId = "fb_group_888",
            tag = null,
            title = "Hội chủ tịch & nông dân",
            text = "Lan: Hú hú mai caphe ko mấy bạn",
            bigText = null,
            subText = null,
            conversationTitle = "Hội chủ tịch & nông dân",
            selfDisplayName = "Anh Le",
            isMessagingStyle = true,
            isGroupConversation = true,
            messagingMessages = listOf(
                RawStyleMessage(
                    senderName = "Lan",
                    senderKey = "user_lan",
                    text = "Hú hú mai caphe ko mấy bạn",
                    timestampMs = 1_700_000_090_000L
                ),
                RawStyleMessage(
                    senderName = "Anh Le",
                    senderKey = "self",
                    text = "Ok chốt 9h nhé",
                    timestampMs = 1_700_000_098_000L,
                    isFromSelf = true
                )
            ),
            hasReplyAction = true,
            hasMarkAsReadAction = true,
            hasContentIntent = true
        )

        val result = NotificationParser.parse(payload)
        assertTrue(result is ParsedNotificationResult.MessageBatch)
        val batch = result as ParsedNotificationResult.MessageBatch
        assertEquals(Platform.MESSENGER, batch.platform)
        assertEquals("com.facebook.orca|u0|sc:fb_group_888", batch.threadKey)
        assertEquals("Hội chủ tịch & nông dân", batch.title)
        assertTrue(batch.isGroup)
        assertEquals(2, batch.messages.size)
        assertEquals(MessageDirection.INCOMING, batch.messages[0].direction)
        assertEquals("Lan", batch.messages[0].senderName)
        assertEquals(MessageDirection.OUTGOING, batch.messages[1].direction)
        assertEquals("Bạn", batch.messages[1].senderName)
    }

    @Test
    fun separatesDualProfileThreadsByUserProfileId() {
        val base = RawNotificationPayload(
            sbnKey = "0|com.zing.zalo|1|null|1000",
            packageName = "com.zing.zalo",
            userProfileId = 0,
            postTimeMs = 1_700_000_000_000L,
            flags = 0,
            category = "msg",
            shortcutId = "zalo_conv_42",
            tag = null,
            title = "Phương Thảo",
            text = "Chào bạn",
            bigText = null,
            subText = null,
            conversationTitle = null,
            selfDisplayName = null
        )
        val parallelSpace = base.copy(userProfileId = 100)

        val b1 = NotificationParser.parse(base) as ParsedNotificationResult.MessageBatch
        val b2 = NotificationParser.parse(parallelSpace) as ParsedNotificationResult.MessageBatch
        assertNotEquals(b1.threadKey, b2.threadKey)
        assertEquals("com.zing.zalo|u0|sc:zalo_conv_42", b1.threadKey)
        assertEquals("com.zing.zalo|u100|sc:zalo_conv_42", b2.threadKey)
    }

    @Test
    fun parsesZaloLegacyGroupColonFormatAndRecall() {
        val groupLegacy = RawNotificationPayload(
            sbnKey = "0|com.zing.zalo|5|null|1000",
            packageName = "com.zing.zalo",
            userProfileId = 0,
            postTimeMs = 1_700_000_200_000L,
            flags = 0,
            category = "msg",
            shortcutId = null,
            tag = "conv_lop2",
            title = "ÔN THI TIẾNG ANH - LỚP 2",
            text = "Minh Hiền: Hình ảnh",
            bigText = null,
            subText = null,
            conversationTitle = null,
            selfDisplayName = null
        )
        val parsed = NotificationParser.parse(groupLegacy) as ParsedNotificationResult.MessageBatch
        assertTrue(parsed.isGroup)
        assertEquals("ÔN THI TIẾNG ANH - LỚP 2", parsed.title)
        assertEquals("Minh Hiền", parsed.messages[0].senderName)
        assertEquals("Hình ảnh", parsed.messages[0].body)
        assertFalse(parsed.isRecallNotice)

        val recallPayload = groupLegacy.copy(
            text = "Minh Hiền: Tin nhắn đã được thu hồi"
        )
        val recallParsed = NotificationParser.parse(recallPayload) as ParsedNotificationResult.MessageBatch
        assertTrue(recallParsed.isRecallNotice)
        assertTrue(recallParsed.messages.isEmpty())
    }

    @Test
    fun parsesStrangerAndMessageRequestNotificationsWithGenericAppTitle() {
        val messengerRequest = RawNotificationPayload(
            sbnKey = "0|com.facebook.orca|90|null|1000",
            packageName = "com.facebook.orca",
            userProfileId = 0,
            postTimeMs = 1_700_000_300_000L,
            flags = 0,
            category = "msg",
            shortcutId = null,
            tag = null,
            title = "Messenger",
            text = "Trần Minh muốn gửi tin nhắn cho bạn",
            bigText = null,
            subText = null,
            conversationTitle = null,
            selfDisplayName = null
        )
        val parsedMsg = NotificationParser.parse(messengerRequest) as ParsedNotificationResult.MessageBatch
        assertEquals(Platform.MESSENGER, parsedMsg.platform)
        assertEquals("Trần Minh", parsedMsg.title)
        assertEquals(1, parsedMsg.messages.size)
        assertEquals("Trần Minh muốn gửi tin nhắn cho bạn", parsedMsg.messages[0].body)

        val zaloStranger = RawNotificationPayload(
            sbnKey = "0|com.zing.zalo|91|null|1000",
            packageName = "com.zing.zalo",
            userProfileId = 0,
            postTimeMs = 1_700_000_305_000L,
            flags = 0,
            category = "msg",
            shortcutId = null,
            tag = null,
            title = "Zalo",
            text = "Bạn có tin nhắn từ người lạ",
            bigText = null,
            subText = null,
            conversationTitle = null,
            selfDisplayName = null
        )
        val parsedZalo = NotificationParser.parse(zaloStranger) as ParsedNotificationResult.MessageBatch
        assertEquals(Platform.ZALO, parsedZalo.platform)
        assertEquals("Tin nhắn từ người lạ", parsedZalo.title)
    }

    @Test
    fun capturesGenericTitleReactionsAndUnrecognizedNonNoiseAlertsWithoutDropping() {
        val zaloReaction = RawNotificationPayload(
            sbnKey = "0|com.zing.zalo|92|null|1000",
            packageName = "com.zing.zalo",
            userProfileId = 0,
            postTimeMs = 1_700_000_310_000L,
            flags = 0,
            category = "msg",
            shortcutId = null,
            tag = null,
            title = "Zalo",
            text = "Nguyễn An đã phản hồi tin nhắn của bạn",
            bigText = null,
            subText = null,
            conversationTitle = null,
            selfDisplayName = null
        )
        val parsedReaction = NotificationParser.parse(zaloReaction) as ParsedNotificationResult.MessageBatch
        assertEquals("Nguyễn An", parsedReaction.title)
        assertEquals("Nguyễn An đã phản hồi tin nhắn của bạn", parsedReaction.messages[0].body)

        val zaloNovelAlert = zaloReaction.copy(
            sbnKey = "0|com.zing.zalo|93|null|1000",
            text = "Bạn có lời mời tham gia nhóm Dự án X"
        )
        val parsedNovel = NotificationParser.parse(zaloNovelAlert) as ParsedNotificationResult.MessageBatch
        assertEquals("Zalo · Thông báo mới", parsedNovel.title)
        assertEquals("Bạn có lời mời tham gia nhóm Dự án X", parsedNovel.messages[0].body)
    }
}
