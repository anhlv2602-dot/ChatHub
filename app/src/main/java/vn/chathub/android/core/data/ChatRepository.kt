package vn.chathub.android.core.data

import android.graphics.drawable.Icon
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import vn.chathub.android.core.model.DeliveryStatus
import vn.chathub.android.core.model.MessageDirection
import vn.chathub.android.core.model.ParsedNotificationResult
import vn.chathub.android.core.notification.ChatHubNotifier
import vn.chathub.android.core.notification.LiveActionRegistry
import vn.chathub.android.core.notification.LiveNotificationInspector
import vn.chathub.android.core.notification.LiveThreadHandle
import vn.chathub.android.core.notification.MessageDeduplicator
import vn.chathub.android.core.notification.ReplyDispatchResult
import vn.chathub.android.core.notification.ReplyDispatcher
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

class ChatRepository(
    private val database: ChatHubDatabase,
    private val mediaStore: AvatarMediaStore,
    private val registry: LiveActionRegistry,
    private val replyDispatcher: ReplyDispatcher,
    private val notifier: ChatHubNotifier,
    private val inspector: LiveNotificationInspector,
    private val preferences: AppPreferences,
    private val isAppInForeground: AtomicBoolean,
    private val activeVisibleThreadKey: AtomicReference<String?>
) {

    private val threadDao = database.threadDao()
    private val messageDao = database.messageDao()
    private val quickReplyDao = database.quickReplyDao()

    val activeThreads: Flow<List<ThreadEntity>> = threadDao.observeActiveThreads()
    val quickReplies: Flow<List<QuickReplyEntity>> = quickReplyDao.observeAll()
    val liveReplyThreadKeys: StateFlow<Set<String>> = registry.liveReplyThreadKeys

    fun observeThread(threadKey: String): Flow<ThreadEntity?> = threadDao.observeThread(threadKey)

    fun observeMessages(threadKey: String): Flow<List<MessageEntity>> =
        messageDao.observeMessages(threadKey)

    suspend fun ensureDefaultQuickReplies() {
        if (quickReplyDao.count() == 0) {
            val defaults = listOf(
                "Ok bạn nhé",
                "Đợi mình chút nhé",
                "Mình đang bận, nhắn lại sau nhé",
                "Đã nhận thông tin",
                "Cảm ơn bạn"
            )
            defaults.forEachIndexed { idx, text ->
                quickReplyDao.insert(QuickReplyEntity(text = text, sortOrder = idx))
            }
        }
    }

    /**
     * Self-heals threads whose messages were wiped by an earlier schema/cascade bug
     * by restoring their persisted lastMessageText into the messages table.
     */
    suspend fun backfillEmptyThreadsFromLastMessage() {
        val threads = threadDao.getAllActiveThreadsOnce()
        for (thread in threads) {
            if (thread.lastMessageText.isBlank()) continue
            val existing = messageDao.getRecentMessages(thread.threadKey, limit = 1)
            if (existing.isEmpty()) {
                val isSelf = thread.lastSenderName == "Bạn"
                val sender = thread.lastSenderName.ifBlank { thread.title }
                val dir = if (isSelf) MessageDirection.OUTGOING else MessageDirection.INCOMING
                messageDao.insertIgnore(
                    MessageEntity(
                        threadKey = thread.threadKey,
                        dedupKey = TextNormalizer.sha256Hex(
                            "backfill|${thread.threadKey}|${thread.lastTimestampMs}|${thread.lastMessageText}"
                        ),
                        senderName = sender,
                        senderNormalized = TextNormalizer.normalizeVi(sender),
                        direction = dir.name,
                        body = thread.lastMessageText,
                        bodyNormalized = TextNormalizer.normalizeVi(thread.lastMessageText),
                        timestampMs = thread.lastTimestampMs,
                        deliveryStatus = if (isSelf) DeliveryStatus.SENT.name else DeliveryStatus.RECEIVED.name
                    )
                )
            }
        }
    }

    suspend fun addQuickReply(text: String) {
        val clean = TextNormalizer.sanitize(text, 120)
        if (clean.isBlank()) return
        val order = quickReplyDao.count()
        quickReplyDao.insert(QuickReplyEntity(text = clean, sortOrder = order))
    }

    suspend fun deleteQuickReply(id: Long) {
        quickReplyDao.deleteById(id)
    }

    suspend fun findThreadKeysMatchingMessage(rawQuery: String): Set<String> {
        val norm = TextNormalizer.normalizeVi(rawQuery)
        if (norm.isBlank()) return emptySet()
        return threadDao.findThreadKeysMatchingMessage(norm).toSet()
    }

    suspend fun ingestNotification(
        batch: ParsedNotificationResult.MessageBatch,
        liveHandle: LiveThreadHandle,
        avatarIcon: Icon?,
        isRehydratePass: Boolean = false
    ): Int {
        inspector.clearHiddenPreview(batch.platform)
        registry.register(liveHandle)

        val nowMs = System.currentTimeMillis()
        val existingThread = threadDao.getThread(batch.threadKey)
        val avatarPath = mediaStore.saveAvatarFromIcon(batch.threadKey, avatarIcon)
            ?: existingThread?.avatarLocalPath

        if (existingThread == null) {
            val firstMsg = batch.messages.lastOrNull()
            threadDao.upsertSafely(
                ThreadEntity(
                    threadKey = batch.threadKey,
                    platform = batch.platform.id,
                    packageName = batch.packageName,
                    userProfileId = batch.userProfileId,
                    stableId = batch.stableId,
                    title = batch.title,
                    titleNormalized = TextNormalizer.normalizeVi(batch.title),
                    isGroup = batch.isGroup,
                    avatarLocalPath = avatarPath,
                    lastMessageText = firstMsg?.body ?: if (batch.isRecallNotice) "Tin nhắn đã được thu hồi" else "",
                    lastSenderName = firstMsg?.senderName ?: batch.recallActorName.orEmpty(),
                    lastTimestampMs = firstMsg?.timestampMs ?: nowMs,
                    unreadCount = 0,
                    isPinned = false,
                    isArchived = false,
                    hasLiveReply = liveHandle.canDirectReply,
                    updatedAtMs = nowMs
                )
            )
        }

        val recentRows = messageDao.getRecentMessages(batch.threadKey, limit = 50)
        val fingerprints = recentRows.map { row ->
            MessageDeduplicator.ExistingMessageFingerprint(
                id = row.id,
                dedupKey = row.dedupKey,
                senderNormalized = row.senderNormalized,
                bodyNormalized = row.bodyNormalized,
                direction = runCatching { MessageDirection.valueOf(row.direction) }
                    .getOrDefault(MessageDirection.INCOMING),
                deliveryStatus = runCatching { DeliveryStatus.valueOf(row.deliveryStatus) }
                    .getOrDefault(DeliveryStatus.RECEIVED),
                timestampMs = row.timestampMs
            )
        }.toMutableList()

        var insertedIncomingCount = 0
        var latestMsg: MessageEntity? = null

        for (parsed in batch.messages) {
            when (val decision = MessageDeduplicator.decide(parsed, fingerprints)) {
                is MessageDeduplicator.Decision.SkipDuplicate -> Unit
                is MessageDeduplicator.Decision.ConfirmOutgoing -> {
                    messageDao.updateDeliveryStatus(
                        id = decision.existingMessageId,
                        status = DeliveryStatus.SENT.name
                    )
                    val idx = fingerprints.indexOfFirst { it.id == decision.existingMessageId }
                    if (idx >= 0) {
                        fingerprints[idx] = fingerprints[idx].copy(deliveryStatus = DeliveryStatus.SENT)
                    }
                }
                is MessageDeduplicator.Decision.InsertNew -> {
                    val savedMedia = mediaStore.saveImagePreviewFromUri(
                        dedupKey = parsed.dedupKey,
                        rawUri = parsed.mediaUri,
                        mimeType = parsed.mediaMimeType
                    )
                    val entity = MessageEntity(
                        threadKey = batch.threadKey,
                        dedupKey = parsed.dedupKey,
                        senderName = parsed.senderName,
                        senderNormalized = TextNormalizer.normalizeVi(parsed.senderName),
                        direction = parsed.direction.name,
                        body = parsed.body,
                        bodyNormalized = TextNormalizer.normalizeVi(parsed.body),
                        mediaLocalPath = savedMedia,
                        mediaMimeType = parsed.mediaMimeType,
                        timestampMs = parsed.timestampMs,
                        deliveryStatus = if (parsed.direction == MessageDirection.OUTGOING) {
                            DeliveryStatus.SENT.name
                        } else {
                            DeliveryStatus.RECEIVED.name
                        }
                    )
                    val insertedId = messageDao.insertIgnore(entity)
                    if (insertedId > 0L) {
                        if (parsed.direction != MessageDirection.OUTGOING) {
                            insertedIncomingCount += 1
                        }
                        latestMsg = entity.copy(id = insertedId)
                        fingerprints.add(
                            0,
                            MessageDeduplicator.ExistingMessageFingerprint(
                                id = insertedId,
                                dedupKey = entity.dedupKey,
                                senderNormalized = entity.senderNormalized,
                                bodyNormalized = entity.bodyNormalized,
                                direction = parsed.direction,
                                deliveryStatus = DeliveryStatus.valueOf(entity.deliveryStatus),
                                timestampMs = entity.timestampMs
                            )
                        )
                    }
                }
            }
        }

        if (batch.isRecallNotice && preferences.settings.value.keepRecalledMessages) {
            messageDao.markLatestIncomingAsRecalled(batch.threadKey)
        }

        val isViewingThisThreadNow = isAppInForeground.get() &&
            activeVisibleThreadKey.get() == batch.threadKey

        val currentThread = threadDao.getThread(batch.threadKey)
        var updatedThread: ThreadEntity? = currentThread
        if (currentThread != null) {
            val newestTimestamp = maxOf(
                currentThread.lastTimestampMs,
                latestMsg?.timestampMs ?: currentThread.lastTimestampMs
            )
            val newUnread = when {
                isViewingThisThreadNow -> 0
                isRehydratePass && currentThread.unreadCount > 0 -> currentThread.unreadCount
                latestMsg?.direction == MessageDirection.OUTGOING.name -> 0
                insertedIncomingCount > 0 -> (currentThread.unreadCount + insertedIncomingCount).coerceAtMost(999)
                else -> currentThread.unreadCount
            }

            updatedThread = currentThread.copy(
                title = batch.title.ifBlank { currentThread.title },
                titleNormalized = TextNormalizer.normalizeVi(batch.title.ifBlank { currentThread.title }),
                isGroup = batch.isGroup || currentThread.isGroup,
                avatarLocalPath = avatarPath ?: currentThread.avatarLocalPath,
                lastMessageText = latestMsg?.body ?: currentThread.lastMessageText,
                lastSenderName = latestMsg?.senderName ?: currentThread.lastSenderName,
                lastTimestampMs = newestTimestamp,
                unreadCount = newUnread,
                isArchived = if (insertedIncomingCount > 0) false else currentThread.isArchived,
                hasLiveReply = liveHandle.canDirectReply,
                updatedAtMs = nowMs
            )
            threadDao.upsertSafely(updatedThread)
        }

        // Fire ChatHub's own heads-up banner / subtle in-app sound for fresh incoming messages.
        if (insertedIncomingCount > 0 && !isRehydratePass && updatedThread != null) {
            val userSettings = preferences.settings.value
            if (isAppInForeground.get()) {
                if (userSettings.inAppSoundEnabled) {
                    notifier.playSubtleInAppSound()
                }
                if (isViewingThisThreadNow && userSettings.autoSyncReadOnOpen) {
                    replyDispatcher.triggerMarkAsReadOnSource(batch.threadKey)
                }
            } else if (userSettings.headsUpNotificationsEnabled) {
                val tailMessages = messageDao.getRecentMessages(batch.threadKey, limit = 6).reversed()
                notifier.showMessageHeadsUp(
                    thread = updatedThread,
                    recentMessages = tailMessages,
                    canReplyNow = liveHandle.canDirectReply
                )
            }
        }

        return insertedIncomingCount
    }

    suspend fun handleNotificationRemoved(sbnKey: String, dismissedBySourceApp: Boolean): String? {
        val threadKey = registry.removeBySbnKey(sbnKey) ?: return null
        val nowMs = System.currentTimeMillis()
        threadDao.updateLiveReplyState(threadKey, hasLiveReply = false, nowMs = nowMs)
        if (dismissedBySourceApp) {
            threadDao.markRead(threadKey, nowMs = nowMs)
            notifier.cancelForThread(threadKey)
        }
        return threadKey
    }

    suspend fun clearAllLiveReplyFlags() {
        registry.clearAll()
        threadDao.clearAllLiveReplyFlags()
    }

    suspend fun markThreadRead(threadKey: String, syncToSourceApp: Boolean = true) {
        val nowMs = System.currentTimeMillis()
        threadDao.markRead(threadKey, nowMs)
        notifier.cancelForThread(threadKey)
        if (syncToSourceApp) {
            replyDispatcher.triggerMarkAsReadOnSource(threadKey)
        }
    }

    suspend fun togglePin(threadKey: String, pinned: Boolean) {
        threadDao.setPinned(threadKey, pinned, System.currentTimeMillis())
    }

    suspend fun archiveThread(threadKey: String, archived: Boolean = true) {
        threadDao.setArchived(threadKey, archived, System.currentTimeMillis())
        notifier.cancelForThread(threadKey)
    }

    suspend fun deleteThread(threadKey: String) {
        threadDao.deleteThread(threadKey)
        notifier.cancelForThread(threadKey)
        pruneOrphanMediaFiles()
    }

    suspend fun sendReply(threadKey: String, rawText: String): ReplyDispatchResult {
        val clean = TextNormalizer.sanitize(rawText, 2000)
        if (clean.isBlank()) return ReplyDispatchResult.Failed("empty_text")

        val nowMs = System.currentTimeMillis()
        val dedupKey = TextNormalizer.sha256Hex("local_out|$threadKey|$nowMs|$clean")
        val pendingEntity = MessageEntity(
            threadKey = threadKey,
            dedupKey = dedupKey,
            senderName = "Bạn",
            senderNormalized = "ban",
            direction = MessageDirection.OUTGOING.name,
            body = clean,
            bodyNormalized = TextNormalizer.normalizeVi(clean),
            timestampMs = nowMs,
            deliveryStatus = DeliveryStatus.SENDING.name
        )
        val localId = messageDao.insertIgnore(pendingEntity)

        val result = replyDispatcher.sendDirectReply(threadKey, clean)
        when (result) {
            is ReplyDispatchResult.Sent -> {
                if (localId > 0L) {
                    messageDao.updateDeliveryStatus(localId, DeliveryStatus.SENT.name)
                }
                notifier.cancelForThread(threadKey)
                val thread = threadDao.getThread(threadKey)
                if (thread != null) {
                    threadDao.upsertSafely(
                        thread.copy(
                            lastMessageText = clean,
                            lastSenderName = "Bạn",
                            lastTimestampMs = maxOf(thread.lastTimestampMs, nowMs),
                            unreadCount = 0,
                            updatedAtMs = nowMs
                        )
                    )
                }
            }
            is ReplyDispatchResult.ExpiredHandle -> {
                if (localId > 0L) {
                    messageDao.updateDeliveryStatus(localId, DeliveryStatus.FAILED.name)
                }
                threadDao.updateLiveReplyState(threadKey, hasLiveReply = false, nowMs = nowMs)
            }
            is ReplyDispatchResult.Failed -> {
                if (localId > 0L) {
                    messageDao.updateDeliveryStatus(localId, DeliveryStatus.FAILED.name)
                }
            }
        }
        return result
    }

    fun sendTestHeadsUpNotification(): Boolean = notifier.showTestHeadsUp()

    fun openConversationInNativeApp(threadKey: String, packageName: String): Boolean =
        replyDispatcher.openConversationInNativeApp(threadKey, packageName)

    fun launchNativeApp(packageName: String): Boolean =
        replyDispatcher.launchPackage(packageName)

    suspend fun pruneOlderThan(cutoffMs: Long) {
        messageDao.deleteMessagesOlderThan(cutoffMs)
        threadDao.deleteThreadsOlderThan(cutoffMs)
    }

    suspend fun pruneOrphanMediaFiles(): Int {
        val validAvatars = threadDao.getAllAvatarPaths().toSet()
        val validMedia = messageDao.getAllMediaPaths().toSet()
        return mediaStore.pruneOrphanFiles(validAvatars, validMedia)
    }

    suspend fun clearAllLocalHistory() {
        messageDao.deleteAll()
        threadDao.deleteAll()
        mediaStore.clearAllFiles()
    }
}
