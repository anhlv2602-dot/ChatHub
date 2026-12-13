package vn.chathub.android.core.notification

import vn.chathub.android.core.data.TextNormalizer
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.model.RawNotificationPayload

/**
 * Pure Kotlin filter for Zalo & Messenger Android notifications.
 * Uses Android Notification flag bitmasks directly so it runs in plain JVM unit tests.
 */
object MessengerZaloFilter {

    const val FLAG_ONGOING_EVENT = 0x00000002
    const val FLAG_FOREGROUND_SERVICE = 0x00000040
    const val FLAG_GROUP_SUMMARY = 0x00000200
    const val FLAG_LOCAL_ONLY = 0x00000100

    private val ignoredCategories = setOf("progress", "service", "status", "sys", "transport")

    private val noiseTextRegex = Regex(
        pattern = "^(?:" +
            "chat heads active|" +
            "bong bong chat dang hoat dong|" +
            "dang ket noi.*|" +
            "connecting.*|" +
            "waiting for network.*|" +
            "dang dong bo.*|" +
            "syncing.*|" +
            "dang tai.*|" +
            "uploading.*|" +
            "downloading.*|" +
            "zalo dang chay.*|" +
            "dang goi.*|" +
            "cuoc goi dang dien ra.*|" +
            "ongoing call.*|" +
            "incoming call.*|" +
            "cuoc goi den.*" +
            ")$",
        option = RegexOption.IGNORE_CASE
    )

    private val missedCallRegex = Regex(
        pattern = "(?:cuoc goi.*nho|bo lo cuoc goi|missed (?:audio |video |voice )?call)",
        option = RegexOption.IGNORE_CASE
    )

    private val hiddenPreviewTextRegex = Regex(
        pattern = "^(?:" +
            "ban co \\d*\\s*tin nhan moi.*|" +
            "co \\d+ tin nhan moi.*|" +
            "tin nhan moi|" +
            "you have \\d*\\s*new messages?.*|" +
            "new messages?|" +
            "\\d+ tin nhan moi.*|" +
            "\\d+ new messages?.*|" +
            "da gui (?:mot )?tin nhan|" +
            "sent (?:you )?a message" +
            ")$",
        option = RegexOption.IGNORE_CASE
    )

    private val recallNoticeRegex = Regex(
        pattern = "(?:tin nhan da (?:duoc )?thu hoi|da thu hoi (?:mot )?tin nhan|unsent a message|recalled a message|message recalled|removed a message)",
        option = RegexOption.IGNORE_CASE
    )

    private val genericAppTitles = setOf("zalo", "messenger", "facebook messenger", "messenger lite")

    sealed interface FilterVerdict {
        data class Accept(val platform: Platform, val isMissedCall: Boolean) : FilterVerdict
        data class HiddenPreview(val platform: Platform, val title: String, val text: String) : FilterVerdict
        data class Ignore(val reason: String) : FilterVerdict
    }

    fun evaluate(payload: RawNotificationPayload): FilterVerdict {
        val platform = Platform.fromPackage(payload.packageName)
            ?: return FilterVerdict.Ignore("unsupported_package:${payload.packageName}")

        if ((payload.flags and FLAG_GROUP_SUMMARY) != 0) {
            return FilterVerdict.Ignore("group_summary")
        }

        val combinedText = TextNormalizer.sanitize(
            payload.bigText?.takeIf { it.isNotBlank() } ?: payload.text
        )
        val cleanTitle = TextNormalizer.sanitize(
            payload.conversationTitle?.takeIf { it.isNotBlank() } ?: payload.title
        )
        val normTitle = TextNormalizer.normalizeVi(cleanTitle)
        val normText = TextNormalizer.normalizeVi(combinedText)

        val isMissedCall = payload.category == "missed_call" ||
            missedCallRegex.containsMatchIn(normText) ||
            missedCallRegex.containsMatchIn(normTitle)

        if (!isMissedCall) {
            if ((payload.flags and FLAG_ONGOING_EVENT) != 0 ||
                (payload.flags and FLAG_FOREGROUND_SERVICE) != 0
            ) {
                return FilterVerdict.Ignore("ongoing_or_foreground_service")
            }

            if (payload.category != null && payload.category.lowercase() in ignoredCategories) {
                return FilterVerdict.Ignore("ignored_category:${payload.category}")
            }

            if (payload.category == "call" && !payload.isMessagingStyle) {
                return FilterVerdict.Ignore("active_call_notification")
            }
        }

        if (!payload.isMessagingStyle && payload.messagingMessages.isEmpty()) {
            if (cleanTitle.isBlank() && combinedText.isBlank() && payload.textLines.isEmpty()) {
                return FilterVerdict.Ignore("empty_notification")
            }
            if (normText.isNotEmpty() && noiseTextRegex.matches(normText)) {
                return FilterVerdict.Ignore("noise_text:$normText")
            }
            if (normTitle.isNotEmpty() && noiseTextRegex.matches(normTitle)) {
                return FilterVerdict.Ignore("noise_title:$normTitle")
            }

            // Detect privacy mode where Zalo/Messenger hides sender + message preview.
            if (normTitle in genericAppTitles && hiddenPreviewTextRegex.matches(normText)) {
                return FilterVerdict.HiddenPreview(
                    platform = platform,
                    title = cleanTitle,
                    text = combinedText
                )
            }
        }

        return FilterVerdict.Accept(platform = platform, isMissedCall = isMissedCall)
    }

    fun isRecallText(rawText: String?): Boolean {
        val norm = TextNormalizer.normalizeVi(rawText)
        return norm.isNotEmpty() && recallNoticeRegex.containsMatchIn(norm)
    }

    fun isMissedCallText(rawText: String?): Boolean {
        val norm = TextNormalizer.normalizeVi(rawText)
        return norm.isNotEmpty() && missedCallRegex.containsMatchIn(norm)
    }
}
