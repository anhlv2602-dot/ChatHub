package vn.chathub.android.core.model

enum class Platform(
    val id: String,
    val displayName: String,
    val packageNames: Set<String>
) {
    MESSENGER(
        id = "messenger",
        displayName = "Messenger",
        packageNames = setOf("com.facebook.orca", "com.facebook.mlite")
    ),
    ZALO(
        id = "zalo",
        displayName = "Zalo",
        packageNames = setOf("com.zing.zalo")
    );

    val primaryPackage: String
        get() = packageNames.first()

    companion object {
        fun fromPackage(packageName: String): Platform? =
            entries.firstOrNull { packageName in it.packageNames }

        fun fromId(id: String): Platform =
            entries.firstOrNull { it.id == id } ?: MESSENGER
    }
}

enum class MessageDirection {
    INCOMING,
    OUTGOING,
    SYSTEM_CALL
}

enum class DeliveryStatus {
    RECEIVED,
    SENDING,
    SENT,
    FAILED
}

data class RawStyleMessage(
    val senderName: String?,
    val senderKey: String?,
    val text: String,
    val timestampMs: Long,
    val dataUri: String? = null,
    val dataMimeType: String? = null,
    val isFromSelf: Boolean = false
)

data class RawNotificationPayload(
    val sbnKey: String,
    val packageName: String,
    val userProfileId: Int,
    val postTimeMs: Long,
    val flags: Int,
    val category: String?,
    val shortcutId: String?,
    val tag: String?,
    val title: String?,
    val text: String?,
    val bigText: String?,
    val subText: String?,
    val conversationTitle: String?,
    val selfDisplayName: String?,
    val textLines: List<String> = emptyList(),
    val isMessagingStyle: Boolean = false,
    val isGroupConversation: Boolean = false,
    val messagingMessages: List<RawStyleMessage> = emptyList(),
    val hasReplyAction: Boolean = false,
    val hasMarkAsReadAction: Boolean = false,
    val hasContentIntent: Boolean = false
)

data class ParsedMessage(
    val senderName: String,
    val body: String,
    val timestampMs: Long,
    val direction: MessageDirection,
    val mediaUri: String?,
    val mediaMimeType: String?,
    val dedupKey: String
)

sealed interface ParsedNotificationResult {
    data class Ignored(val reason: String) : ParsedNotificationResult

    data class HiddenPreviewWarning(
        val platform: Platform,
        val packageName: String,
        val rawTitle: String,
        val rawText: String
    ) : ParsedNotificationResult

    data class MessageBatch(
        val threadKey: String,
        val platform: Platform,
        val packageName: String,
        val userProfileId: Int,
        val stableId: String,
        val title: String,
        val isGroup: Boolean,
        val messages: List<ParsedMessage>,
        val isRecallNotice: Boolean = false,
        val recallActorName: String? = null
    ) : ParsedNotificationResult
}

data class InspectorEntry(
    val timestampMs: Long,
    val eventType: String, // POSTED | REMOVED
    val packageName: String,
    val userProfileId: Int,
    val sbnKey: String,
    val shortcutId: String?,
    val tag: String?,
    val flagsHex: String,
    val category: String?,
    val isMessagingStyle: Boolean,
    val isGroup: Boolean,
    val messageCount: Int,
    val hasReplyAction: Boolean,
    val hasMarkAsReadAction: Boolean,
    val hasContentIntent: Boolean,
    val outcome: String
)
