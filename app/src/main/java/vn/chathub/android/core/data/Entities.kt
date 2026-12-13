package vn.chathub.android.core.data

import androidx.room.Entity
import androidx.room.ForeignKey
import androidx.room.Index
import androidx.room.PrimaryKey

@Entity(
    tableName = "threads",
    indices = [
        Index(value = ["lastTimestampMs"]),
        Index(value = ["platform"]),
        Index(value = ["isArchived", "isPinned", "lastTimestampMs"])
    ]
)
data class ThreadEntity(
    @PrimaryKey val threadKey: String,
    val platform: String, // "messenger" | "zalo"
    val packageName: String,
    val userProfileId: Int,
    val stableId: String,
    val title: String,
    val titleNormalized: String,
    val isGroup: Boolean,
    val avatarLocalPath: String?,
    val lastMessageText: String,
    val lastSenderName: String,
    val lastTimestampMs: Long,
    val unreadCount: Int,
    val isPinned: Boolean = false,
    val isArchived: Boolean = false,
    val hasLiveReply: Boolean = false,
    val updatedAtMs: Long
)

@Entity(
    tableName = "messages",
    foreignKeys = [
        ForeignKey(
            entity = ThreadEntity::class,
            parentColumns = ["threadKey"],
            childColumns = ["threadKey"],
            onDelete = ForeignKey.CASCADE
        )
    ],
    indices = [
        Index(value = ["dedupKey"], unique = true),
        Index(value = ["threadKey", "timestampMs"])
    ]
)
data class MessageEntity(
    @PrimaryKey(autoGenerate = true) val id: Long = 0,
    val threadKey: String,
    val dedupKey: String,
    val senderName: String,
    val senderNormalized: String,
    val direction: String, // INCOMING | OUTGOING | SYSTEM_CALL
    val body: String,
    val bodyNormalized: String,
    val mediaLocalPath: String? = null,
    val mediaMimeType: String? = null,
    val timestampMs: Long,
    val deliveryStatus: String, // RECEIVED | SENDING | SENT | FAILED
    val isRecalledOnSource: Boolean = false
)

@Entity(tableName = "quick_replies")
data class QuickReplyEntity(
    @PrimaryKey(autoGenerate = true) val id: Long = 0,
    val text: String,
    val sortOrder: Int
)
