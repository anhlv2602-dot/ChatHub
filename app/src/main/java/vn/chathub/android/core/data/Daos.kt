package vn.chathub.android.core.data

import androidx.room.Dao
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.Query
import androidx.room.Transaction
import androidx.room.Update
import kotlinx.coroutines.flow.Flow

@Dao
interface ThreadDao {

    @Query(
        """
        SELECT * FROM threads
        WHERE isArchived = 0
        ORDER BY isPinned DESC, lastTimestampMs DESC
        """
    )
    fun observeActiveThreads(): Flow<List<ThreadEntity>>

    @Query("SELECT * FROM threads WHERE threadKey = :threadKey LIMIT 1")
    fun observeThread(threadKey: String): Flow<ThreadEntity?>

    @Query("SELECT * FROM threads WHERE isArchived = 0 ORDER BY lastTimestampMs DESC")
    suspend fun getAllActiveThreadsOnce(): List<ThreadEntity>

    @Query("SELECT * FROM threads WHERE threadKey = :threadKey LIMIT 1")
    suspend fun getThread(threadKey: String): ThreadEntity?

    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertIgnore(thread: ThreadEntity): Long

    @Update
    suspend fun update(thread: ThreadEntity)

    /**
     * Safe upsert that NEVER uses SQLite INSERT OR REPLACE (which internally executes
     * DELETE + INSERT and would trigger ON DELETE CASCADE wiping all messages!).
     */
    @Transaction
    suspend fun upsertSafely(thread: ThreadEntity) {
        if (insertIgnore(thread) == -1L) {
            update(thread)
        }
    }

    @Query(
        """
        UPDATE threads
        SET unreadCount = 0, updatedAtMs = :nowMs
        WHERE threadKey = :threadKey AND unreadCount > 0
        """
    )
    suspend fun markRead(threadKey: String, nowMs: Long)

    @Query(
        """
        UPDATE threads
        SET hasLiveReply = :hasLiveReply, updatedAtMs = :nowMs
        WHERE threadKey = :threadKey
        """
    )
    suspend fun updateLiveReplyState(threadKey: String, hasLiveReply: Boolean, nowMs: Long)

    @Query("UPDATE threads SET hasLiveReply = 0")
    suspend fun clearAllLiveReplyFlags()

    @Query("UPDATE threads SET isPinned = :pinned, updatedAtMs = :nowMs WHERE threadKey = :threadKey")
    suspend fun setPinned(threadKey: String, pinned: Boolean, nowMs: Long)

    @Query("UPDATE threads SET isArchived = :archived, updatedAtMs = :nowMs WHERE threadKey = :threadKey")
    suspend fun setArchived(threadKey: String, archived: Boolean, nowMs: Long)

    @Query("UPDATE threads SET avatarLocalPath = :path WHERE threadKey = :threadKey")
    suspend fun updateAvatarPath(threadKey: String, path: String)

    @Query("SELECT DISTINCT threadKey FROM messages WHERE bodyNormalized LIKE '%' || :queryNorm || '%'")
    suspend fun findThreadKeysMatchingMessage(queryNorm: String): List<String>

    @Query("SELECT avatarLocalPath FROM threads WHERE avatarLocalPath IS NOT NULL")
    suspend fun getAllAvatarPaths(): List<String>

    @Query("DELETE FROM threads WHERE threadKey = :threadKey")
    suspend fun deleteThread(threadKey: String)

    @Query("DELETE FROM threads WHERE lastTimestampMs < :cutoffMs AND isPinned = 0")
    suspend fun deleteThreadsOlderThan(cutoffMs: Long): Int

    @Query("DELETE FROM threads")
    suspend fun deleteAll()
}

@Dao
interface MessageDao {

    @Query(
        """
        SELECT * FROM messages
        WHERE threadKey = :threadKey
        ORDER BY timestampMs ASC, id ASC
        """
    )
    fun observeMessages(threadKey: String): Flow<List<MessageEntity>>

    @Query(
        """
        SELECT * FROM messages
        WHERE threadKey = :threadKey
        ORDER BY timestampMs DESC, id DESC
        LIMIT :limit
        """
    )
    suspend fun getRecentMessages(threadKey: String, limit: Int = 40): List<MessageEntity>

    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertIgnore(message: MessageEntity): Long

    @Query("UPDATE messages SET deliveryStatus = :status WHERE id = :id")
    suspend fun updateDeliveryStatus(id: Long, status: String)

    @Query(
        """
        UPDATE messages
        SET isRecalledOnSource = 1
        WHERE id = (
            SELECT id FROM messages
            WHERE threadKey = :threadKey AND direction = 'INCOMING' AND isRecalledOnSource = 0
            ORDER BY timestampMs DESC, id DESC
            LIMIT 1
        )
        """
    )
    suspend fun markLatestIncomingAsRecalled(threadKey: String): Int

    @Query("SELECT mediaLocalPath FROM messages WHERE mediaLocalPath IS NOT NULL")
    suspend fun getAllMediaPaths(): List<String>

    @Query("DELETE FROM messages WHERE timestampMs < :cutoffMs")
    suspend fun deleteMessagesOlderThan(cutoffMs: Long): Int

    @Query("DELETE FROM messages")
    suspend fun deleteAll()
}

@Dao
interface QuickReplyDao {

    @Query("SELECT * FROM quick_replies ORDER BY sortOrder ASC, id ASC")
    fun observeAll(): Flow<List<QuickReplyEntity>>

    @Query("SELECT COUNT(*) FROM quick_replies")
    suspend fun count(): Int

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun insert(item: QuickReplyEntity): Long

    @Query("DELETE FROM quick_replies WHERE id = :id")
    suspend fun deleteById(id: Long)
}
