package vn.chathub.android.core.notification

import vn.chathub.android.core.data.TextNormalizer
import vn.chathub.android.core.model.MessageDirection
import vn.chathub.android.core.model.ParsedMessage
import vn.chathub.android.core.model.ParsedNotificationResult
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.model.RawNotificationPayload

/**
 * Pure Kotlin parser turning a RawNotificationPayload into a deterministic
 * threadKey + ordered list of ParsedMessages.
 */
object NotificationParser {

    private val selfNamesNormalized = setOf("ban", "you", "me", "toi")
    private val genericTitles = setOf("zalo", "messenger", "facebook messenger", "messenger lite")
    private val summaryTagRegex = Regex("(?i)(summary|group_summary|ranker_group|bundle)")
    private val namedRequestRegex = Regex(
        pattern = "^(.{2,60}?)\\s+(?:muốn gửi tin nhắn|đã gửi tin nhắn|muốn kết nối|đã nhắn tin|đã phản hồi|đã nhắc đến bạn|đã bày tỏ cảm xúc|đã gửi ảnh|đã gửi video|đã gửi nhãn dán|đã gọi|wants to message|sent you a message request|wants to connect|replied|reacted|mentioned you)(?:\\b.*)?$",
        option = RegexOption.IGNORE_CASE
    )
    private val genericRequestHintRegex = Regex(
        pattern = "(?:tin nhan (?:cho|dang cho|tu nguoi la)|nguoi la|message request|pending message)",
        option = RegexOption.IGNORE_CASE
    )

    fun parse(payload: RawNotificationPayload): ParsedNotificationResult {
        val verdict = MessengerZaloFilter.evaluate(payload)
        val accept = when (verdict) {
            is MessengerZaloFilter.FilterVerdict.Ignore ->
                return ParsedNotificationResult.Ignored(verdict.reason)
            is MessengerZaloFilter.FilterVerdict.HiddenPreview ->
                return ParsedNotificationResult.HiddenPreviewWarning(
                    platform = verdict.platform,
                    packageName = payload.packageName,
                    rawTitle = verdict.title,
                    rawText = verdict.text
                )
            is MessengerZaloFilter.FilterVerdict.Accept -> verdict
        }

        return if (payload.isMessagingStyle && payload.messagingMessages.isNotEmpty()) {
            parseMessagingStyle(payload, accept.platform, accept.isMissedCall)
        } else {
            parseLegacyExtras(payload, accept.platform, accept.isMissedCall)
        }
    }

    private fun parseMessagingStyle(
        payload: RawNotificationPayload,
        platform: Platform,
        isMissedCall: Boolean
    ): ParsedNotificationResult {
        val cleanConvTitle = TextNormalizer.sanitize(payload.conversationTitle, 140)
        val cleanTitle = TextNormalizer.sanitize(payload.title, 140)
        val selfNorm = TextNormalizer.normalizeVi(payload.selfDisplayName)

        val firstNonSelfSender = payload.messagingMessages
            .firstOrNull { !isSelfSender(it.senderName, it.isFromSelf, selfNorm) }
            ?.senderName
            ?.let { TextNormalizer.sanitize(it, 120) }
            .orEmpty()

        val isGroup = payload.isGroupConversation || (
            cleanConvTitle.isNotBlank() &&
                firstNonSelfSender.isNotBlank() &&
                TextNormalizer.normalizeVi(cleanConvTitle) != TextNormalizer.normalizeVi(firstNonSelfSender)
            )

        val threadTitle = when {
            cleanConvTitle.isNotBlank() && TextNormalizer.normalizeVi(cleanConvTitle) !in genericTitles -> cleanConvTitle
            cleanTitle.isNotBlank() && TextNormalizer.normalizeVi(cleanTitle) !in genericTitles -> cleanTitle
            firstNonSelfSender.isNotBlank() -> firstNonSelfSender
            else -> platform.displayName
        }

        val stableId = resolveStableId(payload, threadTitle, isGroup)
        val threadKey = buildThreadKey(payload.packageName, payload.userProfileId, stableId)

        val parsedMessages = mutableListOf<ParsedMessage>()
        var isRecallNotice = false
        var recallActor: String? = null

        for (rawMsg in payload.messagingMessages) {
            val bodyText = resolveMessageBody(rawMsg.text, rawMsg.dataMimeType)
            if (bodyText.isBlank()) continue

            val sender = TextNormalizer.sanitize(rawMsg.senderName, 120).ifBlank {
                if (rawMsg.isFromSelf) "Bạn" else threadTitle
            }
            val fromSelf = isSelfSender(rawMsg.senderName, rawMsg.isFromSelf, selfNorm)

            if (!fromSelf && MessengerZaloFilter.isRecallText(bodyText)) {
                isRecallNotice = true
                recallActor = sender
                continue
            }

            val direction = when {
                isMissedCall || MessengerZaloFilter.isMissedCallText(bodyText) -> MessageDirection.SYSTEM_CALL
                fromSelf -> MessageDirection.OUTGOING
                else -> MessageDirection.INCOMING
            }

            val ts = if (rawMsg.timestampMs > 0L) rawMsg.timestampMs else payload.postTimeMs
            val dedupKey = computeDedupKey(
                threadKey = threadKey,
                senderName = if (fromSelf) "__self__" else sender,
                body = bodyText,
                timestampMs = ts,
                mediaUri = rawMsg.dataUri
            )

            parsedMessages += ParsedMessage(
                senderName = if (fromSelf) "Bạn" else sender,
                body = bodyText,
                timestampMs = ts,
                direction = direction,
                mediaUri = rawMsg.dataUri,
                mediaMimeType = rawMsg.dataMimeType,
                dedupKey = dedupKey
            )
        }

        if (parsedMessages.isEmpty() && !isRecallNotice) {
            return ParsedNotificationResult.Ignored("messaging_style_no_valid_messages")
        }

        return ParsedNotificationResult.MessageBatch(
            threadKey = threadKey,
            platform = platform,
            packageName = payload.packageName,
            userProfileId = payload.userProfileId,
            stableId = stableId,
            title = threadTitle,
            isGroup = isGroup,
            messages = parsedMessages,
            isRecallNotice = isRecallNotice,
            recallActorName = recallActor
        )
    }

    private fun parseLegacyExtras(
        payload: RawNotificationPayload,
        platform: Platform,
        isMissedCall: Boolean
    ): ParsedNotificationResult {
        val rawConvTitle = TextNormalizer.sanitize(payload.conversationTitle, 140)
        val rawTitle = TextNormalizer.sanitize(payload.title, 140)
        val primaryBody = TextNormalizer.sanitize(
            payload.bigText?.takeIf { it.isNotBlank() } ?: payload.text,
            1000
        )

        // Handle "Group Name: Sender" or "Sender" in title.
        var threadTitle = rawConvTitle.ifBlank { rawTitle }
        var titleSender: String? = null
        var isGroup = payload.isGroupConversation

        if (rawConvTitle.isNotBlank() && rawTitle.isNotBlank() &&
            TextNormalizer.normalizeVi(rawConvTitle) != TextNormalizer.normalizeVi(rawTitle)
        ) {
            isGroup = true
            threadTitle = rawConvTitle
            titleSender = rawTitle
        } else if (threadTitle.contains(": ")) {
            val parts = threadTitle.split(": ", limit = 2)
            if (parts[0].isNotBlank() && parts[1].isNotBlank()) {
                isGroup = true
                threadTitle = parts[0].trim()
                titleSender = parts[1].trim()
            }
        }

        if (threadTitle.isBlank() || TextNormalizer.normalizeVi(threadTitle) in genericTitles) {
            // Capture stranger / message-request notifications even when title is "Messenger" / "Zalo".
            val namedMatch = namedRequestRegex.find(primaryBody)
            if (namedMatch != null) {
                val extractedName = TextNormalizer.sanitize(namedMatch.groupValues[1], 120)
                if (extractedName.isNotBlank() &&
                    TextNormalizer.normalizeVi(extractedName) !in genericTitles &&
                    TextNormalizer.normalizeVi(extractedName) != "ban"
                ) {
                    threadTitle = extractedName
                }
            }
            if (threadTitle.isBlank() || TextNormalizer.normalizeVi(threadTitle) in genericTitles) {
                val normBody = TextNormalizer.normalizeVi(primaryBody)
                if (genericRequestHintRegex.containsMatchIn(normBody)) {
                    threadTitle = if (platform == Platform.ZALO) {
                        "Tin nhắn từ người lạ"
                    } else {
                        "Tin nhắn đang chờ"
                    }
                } else if (primaryBody.isNotBlank() || payload.textLines.isNotEmpty()) {
                    // Never drop real non-noise Zalo/Messenger alerts that use a generic app title.
                    threadTitle = "${platform.displayName} · Thông báo mới"
                } else {
                    return ParsedNotificationResult.Ignored("generic_or_empty_title")
                }
            }
        }

        val rawLines = if (payload.textLines.isNotEmpty()) {
            payload.textLines.map { TextNormalizer.sanitize(it, 1000) }.filter { it.isNotBlank() }
        } else if (primaryBody.isNotBlank()) {
            listOf(primaryBody)
        } else {
            emptyList()
        }

        if (rawLines.isEmpty()) {
            return ParsedNotificationResult.Ignored("empty_body")
        }

        val stableId = resolveStableId(payload, threadTitle, isGroup)
        val threadKey = buildThreadKey(payload.packageName, payload.userProfileId, stableId)

        val parsedMessages = mutableListOf<ParsedMessage>()
        var isRecallNotice = false
        var recallActor: String? = null

        rawLines.forEachIndexed { idx, line ->
            var sender = titleSender ?: threadTitle
            var body = line

            if (titleSender == null && line.contains(": ")) {
                val colonIdx = line.indexOf(": ")
                if (colonIdx in 1..48) {
                    val maybeSender = line.substring(0, colonIdx).trim()
                    val maybeBody = line.substring(colonIdx + 2).trim()
                    if (maybeSender.isNotBlank() && maybeBody.isNotBlank() &&
                        !maybeSender.startsWith("http", ignoreCase = true)
                    ) {
                        sender = maybeSender
                        body = maybeBody
                        if (TextNormalizer.normalizeVi(maybeSender) != TextNormalizer.normalizeVi(threadTitle) &&
                            TextNormalizer.normalizeVi(maybeSender) !in selfNamesNormalized
                        ) {
                            isGroup = true
                        }
                    }
                }
            }

            val fromSelf = isSelfSender(sender, isFromSelfFlag = false, selfNorm = "")
            if (!fromSelf && MessengerZaloFilter.isRecallText(body)) {
                isRecallNotice = true
                recallActor = sender
                return@forEachIndexed
            }

            val direction = when {
                isMissedCall || MessengerZaloFilter.isMissedCallText(body) -> MessageDirection.SYSTEM_CALL
                fromSelf -> MessageDirection.OUTGOING
                else -> MessageDirection.INCOMING
            }

            val ts = payload.postTimeMs + idx
            val dedupKey = computeDedupKey(
                threadKey = threadKey,
                senderName = if (fromSelf) "__self__" else sender,
                body = body,
                timestampMs = ts,
                mediaUri = null
            )

            parsedMessages += ParsedMessage(
                senderName = if (fromSelf) "Bạn" else sender,
                body = body,
                timestampMs = ts,
                direction = direction,
                mediaUri = null,
                mediaMimeType = null,
                dedupKey = dedupKey
            )
        }

        if (parsedMessages.isEmpty() && !isRecallNotice) {
            return ParsedNotificationResult.Ignored("legacy_no_valid_messages")
        }

        return ParsedNotificationResult.MessageBatch(
            threadKey = threadKey,
            platform = platform,
            packageName = payload.packageName,
            userProfileId = payload.userProfileId,
            stableId = stableId,
            title = threadTitle,
            isGroup = isGroup,
            messages = parsedMessages,
            isRecallNotice = isRecallNotice,
            recallActorName = recallActor
        )
    }

    private fun resolveMessageBody(rawText: String, mimeType: String?): String {
        val clean = TextNormalizer.sanitize(rawText, 1000)
        if (clean.isNotBlank()) return clean
        val mime = mimeType?.lowercase().orEmpty()
        return when {
            mime.startsWith("image/") -> "[Hình ảnh]"
            mime.startsWith("video/") -> "[Video]"
            mime.startsWith("audio/") -> "[Tin nhắn thoại]"
            mime.isNotBlank() -> "[Tệp đính kèm]"
            else -> ""
        }
    }

    private fun isSelfSender(senderName: String?, isFromSelfFlag: Boolean, selfNorm: String): Boolean {
        if (isFromSelfFlag) return true
        val norm = TextNormalizer.normalizeVi(senderName)
        if (norm.isEmpty()) return false
        if (norm in selfNamesNormalized) return true
        if (selfNorm.isNotEmpty() && norm == selfNorm) return true
        return false
    }

    fun resolveStableId(payload: RawNotificationPayload, threadTitle: String, isGroup: Boolean): String {
        val shortcut = TextNormalizer.sanitize(payload.shortcutId, 160)
        if (shortcut.isNotBlank()) {
            return "sc:$shortcut"
        }
        val tag = TextNormalizer.sanitize(payload.tag, 160)
        if (tag.isNotBlank() && !summaryTagRegex.containsMatchIn(tag)) {
            return "tag:$tag"
        }
        val kind = if (isGroup) "grp" else "dm"
        return "$kind:${TextNormalizer.normalizeVi(threadTitle)}"
    }

    fun buildThreadKey(packageName: String, userProfileId: Int, stableId: String): String =
        "$packageName|u$userProfileId|$stableId"

    fun computeDedupKey(
        threadKey: String,
        senderName: String,
        body: String,
        timestampMs: Long,
        mediaUri: String?
    ): String {
        // Bucket timestamps to 2-second granularity to absorb minor timestamp shifts on re-post.
        val timeBucket = timestampMs / 2_000L
        val seed = buildString {
            append(threadKey)
            append('|')
            append(TextNormalizer.normalizeVi(senderName))
            append('|')
            append(timeBucket)
            append('|')
            append(TextNormalizer.normalizeVi(body))
            if (!mediaUri.isNullOrBlank()) {
                append('|')
                append(mediaUri.trim())
            }
        }
        return TextNormalizer.sha256Hex(seed)
    }
}
