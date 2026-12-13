package vn.chathub.android.core.notification

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.model.RawNotificationPayload

class MessengerZaloFilterTest {

    private fun basePayload(
        pkg: String = "com.zing.zalo",
        flags: Int = 0,
        category: String? = "msg",
        title: String? = "Phương Thảo",
        text: String? = "Tối nay đi ăn nhé",
        isMessagingStyle: Boolean = false
    ) = RawNotificationPayload(
        sbnKey = "0|$pkg|1|null|1000",
        packageName = pkg,
        userProfileId = 0,
        postTimeMs = 1_700_000_000_000L,
        flags = flags,
        category = category,
        shortcutId = "conv_1",
        tag = null,
        title = title,
        text = text,
        bigText = null,
        subText = null,
        conversationTitle = null,
        selfDisplayName = null,
        isMessagingStyle = isMessagingStyle
    )

    @Test
    fun ignoresGroupSummaryAndOngoingNotifications() {
        val summary = basePayload(flags = MessengerZaloFilter.FLAG_GROUP_SUMMARY)
        val ongoing = basePayload(flags = MessengerZaloFilter.FLAG_ONGOING_EVENT)
        val chatHeads = basePayload(pkg = "com.facebook.orca", title = "Messenger", text = "Chat heads active")

        assertTrue(MessengerZaloFilter.evaluate(summary) is MessengerZaloFilter.FilterVerdict.Ignore)
        assertTrue(MessengerZaloFilter.evaluate(ongoing) is MessengerZaloFilter.FilterVerdict.Ignore)
        assertTrue(MessengerZaloFilter.evaluate(chatHeads) is MessengerZaloFilter.FilterVerdict.Ignore)
    }

    @Test
    fun ignoresUnsupportedPackages() {
        val gmail = basePayload(pkg = "com.google.android.gm")
        assertTrue(MessengerZaloFilter.evaluate(gmail) is MessengerZaloFilter.FilterVerdict.Ignore)
    }

    @Test
    fun acceptsMissedCallsEvenWithoutMessageCategory() {
        val zaloMissed = basePayload(
            pkg = "com.zing.zalo",
            category = "missed_call",
            title = "Phương Thảo",
            text = "Cuộc gọi thoại nhỡ"
        )
        val verdict = MessengerZaloFilter.evaluate(zaloMissed)
        assertTrue(verdict is MessengerZaloFilter.FilterVerdict.Accept)
        val accepted = verdict as MessengerZaloFilter.FilterVerdict.Accept
        assertEquals(Platform.ZALO, accepted.platform)
        assertTrue(accepted.isMissedCall)
    }

    @Test
    fun detectsHiddenPreviewPrivacyMode() {
        val hiddenZalo = basePayload(
            pkg = "com.zing.zalo",
            title = "Zalo",
            text = "Bạn có tin nhắn mới"
        )
        val verdict = MessengerZaloFilter.evaluate(hiddenZalo)
        assertTrue(verdict is MessengerZaloFilter.FilterVerdict.HiddenPreview)
        assertEquals(Platform.ZALO, (verdict as MessengerZaloFilter.FilterVerdict.HiddenPreview).platform)
    }

    @Test
    fun detectsRecallPhrasesInVietnameseAndEnglish() {
        assertTrue(MessengerZaloFilter.isRecallText("Tin nhắn đã được thu hồi"))
        assertTrue(MessengerZaloFilter.isRecallText("Phan Thanh Tài đã thu hồi một tin nhắn"))
        assertTrue(MessengerZaloFilter.isRecallText("Alice unsent a message"))
    }
}
