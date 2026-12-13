package vn.chathub.android.core.notification

import android.app.PendingIntent
import androidx.core.app.NotificationCompat
import androidx.core.app.RemoteInput
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.ConcurrentHashMap

data class LiveThreadHandle(
    val threadKey: String,
    val sbnKey: String,
    val packageName: String,
    val replyAction: NotificationCompat.Action?,
    val remoteInput: RemoteInput?,
    val markAsReadAction: NotificationCompat.Action?,
    val contentIntent: PendingIntent?,
    val postedAtMs: Long
) {
    val canDirectReply: Boolean
        get() = replyAction?.actionIntent != null && remoteInput != null

    val canMarkAsRead: Boolean
        get() = markAsReadAction?.actionIntent != null
}

/**
 * In-memory registry of live Android notification handles (PendingIntent / RemoteInput).
 * Android PendingIntents cannot be persisted to SQLite; this registry is automatically
 * rehydrated in onListenerConnected() from getActiveNotifications().
 */
class LiveActionRegistry {

    private val byThreadKey = ConcurrentHashMap<String, LiveThreadHandle>()
    private val sbnKeyToThreadKey = ConcurrentHashMap<String, String>()
    // Preserve last known contentIntent even after notification dismissal so 1-tap jump
    // to the exact conversation keeps working as long as the source PendingIntent remains valid.
    private val cachedContentIntents = ConcurrentHashMap<String, PendingIntent>()

    private val _liveReplyThreadKeys = MutableStateFlow<Set<String>>(emptySet())
    val liveReplyThreadKeys: StateFlow<Set<String>> = _liveReplyThreadKeys.asStateFlow()

    fun register(handle: LiveThreadHandle) {
        byThreadKey[handle.threadKey] = handle
        sbnKeyToThreadKey[handle.sbnKey] = handle.threadKey
        handle.contentIntent?.let { cachedContentIntents[handle.threadKey] = it }
        publishLiveKeys()
    }

    fun getByThreadKey(threadKey: String): LiveThreadHandle? = byThreadKey[threadKey]

    fun getBestContentIntent(threadKey: String): PendingIntent? =
        byThreadKey[threadKey]?.contentIntent ?: cachedContentIntents[threadKey]

    fun invalidateContentIntent(threadKey: String) {
        cachedContentIntents.remove(threadKey)
    }

    /**
     * Removes the handle associated with a dismissed/removed notification sbnKey.
     * Returns the affected threadKey if it was tracked.
     */
    fun removeBySbnKey(sbnKey: String): String? {
        val threadKey = sbnKeyToThreadKey.remove(sbnKey) ?: return null
        val current = byThreadKey[threadKey]
        if (current != null && current.sbnKey == sbnKey) {
            byThreadKey.remove(threadKey)
        }
        publishLiveKeys()
        return threadKey
    }

    fun invalidateReply(threadKey: String) {
        val existing = byThreadKey[threadKey] ?: return
        byThreadKey[threadKey] = existing.copy(replyAction = null, remoteInput = null)
        publishLiveKeys()
    }

    fun clearAll() {
        byThreadKey.clear()
        sbnKeyToThreadKey.clear()
        publishLiveKeys()
    }

    private fun publishLiveKeys() {
        _liveReplyThreadKeys.value = byThreadKey.values
            .filter { it.canDirectReply }
            .map { it.threadKey }
            .toSet()
    }
}
