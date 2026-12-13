package vn.chathub.android.core.notification

import android.app.Notification
import android.content.Context
import android.graphics.drawable.Icon
import android.os.Process
import android.os.UserManager
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationCompat
import androidx.core.app.RemoteInput
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import vn.chathub.android.ChatHubApp
import vn.chathub.android.core.data.TextNormalizer
import vn.chathub.android.core.model.InspectorEntry
import vn.chathub.android.core.model.ParsedNotificationResult
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.model.RawNotificationPayload
import vn.chathub.android.core.model.RawStyleMessage

class ChatNotificationListenerService : NotificationListenerService() {

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private val appContainer
        get() = (application as ChatHubApp).container

    private val markAsReadLabelRegex = Regex(
        pattern = "(?:danh dau.*da doc|da doc|mark.*(?:as )?read)",
        option = RegexOption.IGNORE_CASE
    )

    override fun onListenerConnected() {
        super.onListenerConnected()
        appContainer.inspector.setListenerConnected(true)
        serviceScope.launch {
            runCatching {
                appContainer.repository.clearAllLiveReplyFlags()
                val active = activeNotifications ?: return@runCatching
                for (sbn in active) {
                    processPosted(sbn, isRehydratePass = true)
                }
            }
        }
    }

    override fun onListenerDisconnected() {
        super.onListenerDisconnected()
        appContainer.inspector.setListenerConnected(false)
    }

    override fun onDestroy() {
        super.onDestroy()
        appContainer.inspector.setListenerConnected(false)
        serviceScope.cancel()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        if (sbn == null) return
        if (sbn.packageName == packageName) return
        if (Platform.fromPackage(sbn.packageName) == null) return
        serviceScope.launch {
            runCatching {
                processPosted(sbn, isRehydratePass = false)
            }
        }
    }

    override fun onNotificationRemoved(
        sbn: StatusBarNotification?,
        rankingMap: RankingMap?,
        reason: Int
    ) {
        if (sbn == null) return
        if (sbn.packageName == packageName) return
        if (Platform.fromPackage(sbn.packageName) == null) return
        serviceScope.launch {
            runCatching {
                // REASON_APP_CANCEL (8) / REASON_APP_CANCEL_ALL (9): user read the chat on Mac or native app.
                val dismissedBySourceApp = reason == REASON_APP_CANCEL || reason == REASON_APP_CANCEL_ALL
                val affectedThread = appContainer.repository.handleNotificationRemoved(
                    sbnKey = sbn.key,
                    dismissedBySourceApp = dismissedBySourceApp
                )
                appContainer.inspector.record(
                    InspectorEntry(
                        timestampMs = System.currentTimeMillis(),
                        eventType = "REMOVED",
                        packageName = sbn.packageName,
                        userProfileId = resolveUserProfileId(sbn),
                        sbnKey = sbn.key,
                        shortcutId = sbn.notification?.shortcutId,
                        tag = sbn.tag,
                        flagsHex = "0x%x".format(sbn.notification?.flags ?: 0),
                        category = sbn.notification?.category,
                        isMessagingStyle = false,
                        isGroup = false,
                        messageCount = 0,
                        hasReplyAction = false,
                        hasMarkAsReadAction = false,
                        hasContentIntent = false,
                        outcome = "reason=$reason autoRead=$dismissedBySourceApp thread=${affectedThread ?: "untracked"}"
                    )
                )
            }
        }
    }

    private suspend fun processPosted(sbn: StatusBarNotification, isRehydratePass: Boolean) {
        val notification = sbn.notification ?: return
        val actions = collectAllActions(notification)
        val (replyAction, remoteInput) = findReplyAction(actions)
        val markAsReadAction = findMarkAsReadAction(actions)

        val userProfileId = resolveUserProfileId(sbn)
        val style = runCatching {
            NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(notification)
        }.getOrNull()

        val payload = extractPayload(
            sbn = sbn,
            notification = notification,
            style = style,
            userProfileId = userProfileId,
            hasReplyAction = replyAction != null && remoteInput != null,
            hasMarkAsReadAction = markAsReadAction != null
        )

        val parsed = NotificationParser.parse(payload)
        val outcomeLabel = when (parsed) {
            is ParsedNotificationResult.Ignored -> "IGNORED:${parsed.reason}"
            is ParsedNotificationResult.HiddenPreviewWarning -> {
                appContainer.inspector.reportHiddenPreview(parsed.platform)
                "HIDDEN_PREVIEW:${parsed.platform.id}"
            }
            is ParsedNotificationResult.MessageBatch -> {
                val avatarIcon = extractAvatarIcon(notification, style)
                val liveHandle = LiveThreadHandle(
                    threadKey = parsed.threadKey,
                    sbnKey = sbn.key,
                    packageName = sbn.packageName,
                    replyAction = replyAction,
                    remoteInput = remoteInput,
                    markAsReadAction = markAsReadAction,
                    contentIntent = notification.contentIntent,
                    postedAtMs = sbn.postTime
                )
                val inserted = appContainer.repository.ingestNotification(
                    batch = parsed,
                    liveHandle = liveHandle,
                    avatarIcon = avatarIcon,
                    isRehydratePass = isRehydratePass
                )
                "OK:msgs=${parsed.messages.size} new=$inserted recall=${parsed.isRecallNotice} grp=${parsed.isGroup}"
            }
        }

        appContainer.inspector.record(
            InspectorEntry(
                timestampMs = System.currentTimeMillis(),
                eventType = if (isRehydratePass) "REHYDRATE" else "POSTED",
                packageName = sbn.packageName,
                userProfileId = userProfileId,
                sbnKey = sbn.key,
                shortcutId = payload.shortcutId,
                tag = payload.tag,
                flagsHex = "0x%x".format(payload.flags),
                category = payload.category,
                isMessagingStyle = payload.isMessagingStyle,
                isGroup = payload.isGroupConversation,
                messageCount = payload.messagingMessages.size,
                hasReplyAction = payload.hasReplyAction,
                hasMarkAsReadAction = payload.hasMarkAsReadAction,
                hasContentIntent = payload.hasContentIntent,
                outcome = outcomeLabel
            )
        )
    }

    private fun extractPayload(
        sbn: StatusBarNotification,
        notification: Notification,
        style: NotificationCompat.MessagingStyle?,
        userProfileId: Int,
        hasReplyAction: Boolean,
        hasMarkAsReadAction: Boolean
    ): RawNotificationPayload {
        val extras = notification.extras
        val title = extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()
        val text = extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString()
        val bigText = extras?.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()
        val subText = extras?.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString()
        val extraConvTitle = extras?.getCharSequence(Notification.EXTRA_CONVERSATION_TITLE)?.toString()
        val textLines = extras?.getCharSequenceArray(Notification.EXTRA_TEXT_LINES)
            ?.mapNotNull { it?.toString() }
            .orEmpty()

        val selfName = style?.user?.name?.toString()
        val selfKey = style?.user?.key
        val styleMessages = style?.messages?.map { msg ->
            val person = msg.person
            val isSelf = person == null ||
                (!selfKey.isNullOrBlank() && person.key == selfKey) ||
                (!selfName.isNullOrBlank() && person.name?.toString() == selfName)
            RawStyleMessage(
                senderName = person?.name?.toString(),
                senderKey = person?.key,
                text = msg.text?.toString().orEmpty(),
                timestampMs = msg.timestamp,
                dataUri = msg.dataUri?.toString(),
                dataMimeType = msg.dataMimeType,
                isFromSelf = isSelf
            )
        }.orEmpty()

        return RawNotificationPayload(
            sbnKey = sbn.key,
            packageName = sbn.packageName,
            userProfileId = userProfileId,
            postTimeMs = sbn.postTime,
            flags = notification.flags,
            category = notification.category,
            shortcutId = notification.shortcutId,
            tag = sbn.tag,
            title = title,
            text = text,
            bigText = bigText,
            subText = subText,
            conversationTitle = style?.conversationTitle?.toString() ?: extraConvTitle,
            selfDisplayName = selfName,
            textLines = textLines,
            isMessagingStyle = style != null,
            isGroupConversation = style?.isGroupConversation == true,
            messagingMessages = styleMessages,
            hasReplyAction = hasReplyAction,
            hasMarkAsReadAction = hasMarkAsReadAction,
            hasContentIntent = notification.contentIntent != null
        )
    }

    private fun collectAllActions(notification: Notification): List<NotificationCompat.Action> {
        val collected = mutableListOf<NotificationCompat.Action>()
        val count = NotificationCompat.getActionCount(notification)
        for (i in 0 until count) {
            runCatching { NotificationCompat.getAction(notification, i) }
                .getOrNull()
                ?.let { collected += it }
        }
        runCatching { NotificationCompat.WearableExtender(notification).actions }
            .getOrNull()
            ?.let { collected += it }
        return collected
    }

    private fun findReplyAction(
        actions: List<NotificationCompat.Action>
    ): Pair<NotificationCompat.Action?, RemoteInput?> {
        // Priority 1: semantic REPLY action with RemoteInput.
        for (action in actions) {
            if (action.semanticAction == NotificationCompat.Action.SEMANTIC_ACTION_REPLY) {
                val ri = action.remoteInputs?.firstOrNull { it.allowFreeFormInput }
                    ?: action.remoteInputs?.firstOrNull()
                if (ri != null && action.actionIntent != null) {
                    return action to ri
                }
            }
        }
        // Priority 2: any action carrying a free-form RemoteInput.
        for (action in actions) {
            val ri = action.remoteInputs?.firstOrNull { it.allowFreeFormInput }
                ?: action.remoteInputs?.firstOrNull()
            if (ri != null && action.actionIntent != null) {
                return action to ri
            }
        }
        return null to null
    }

    private fun findMarkAsReadAction(
        actions: List<NotificationCompat.Action>
    ): NotificationCompat.Action? {
        for (action in actions) {
            if (action.semanticAction == NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ &&
                action.actionIntent != null
            ) {
                return action
            }
        }
        for (action in actions) {
            if (!action.remoteInputs.isNullOrEmpty() || action.actionIntent == null) continue
            val normTitle = TextNormalizer.normalizeVi(action.title?.toString())
            if (normTitle.isNotEmpty() && markAsReadLabelRegex.containsMatchIn(normTitle)) {
                return action
            }
        }
        return null
    }

    private fun extractAvatarIcon(
        notification: Notification,
        style: NotificationCompat.MessagingStyle?
    ): Icon? {
        val senderIconCompat = style?.messages
            ?.lastOrNull { msg ->
                val person = msg.person
                person?.icon != null && person.name?.toString() != style.user.name?.toString()
            }
            ?.person
            ?.icon
        if (senderIconCompat != null) {
            runCatching { return senderIconCompat.toIcon(this) }
        }
        return notification.getLargeIcon()
    }

    private fun resolveUserProfileId(sbn: StatusBarNotification): Int {
        val userManager = getSystemService(Context.USER_SERVICE) as? UserManager ?: return 0
        val selfSerial = userManager.getSerialNumberForUser(Process.myUserHandle())
        val sbnSerial = userManager.getSerialNumberForUser(sbn.user)
        return if (sbnSerial == selfSerial || sbnSerial < 0L) 0 else sbnSerial.toInt()
    }
}
