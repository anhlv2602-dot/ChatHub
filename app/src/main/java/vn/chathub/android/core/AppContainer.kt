package vn.chathub.android.core

import android.content.Context
import vn.chathub.android.core.data.AppPreferences
import vn.chathub.android.core.data.AvatarMediaStore
import vn.chathub.android.core.data.ChatHubDatabase
import vn.chathub.android.core.data.ChatRepository
import vn.chathub.android.core.notification.ChatHubNotifier
import vn.chathub.android.core.notification.LiveActionRegistry
import vn.chathub.android.core.notification.LiveNotificationInspector
import vn.chathub.android.core.notification.ReplyDispatcher
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

class AppContainer(context: Context) {
    private val appContext = context.applicationContext

    val preferences = AppPreferences(appContext)
    val inspector = LiveNotificationInspector()
    val liveActionRegistry = LiveActionRegistry()
    val mediaStore = AvatarMediaStore(appContext)
    val database = ChatHubDatabase.build(appContext)
    val replyDispatcher = ReplyDispatcher(appContext, liveActionRegistry, inspector)
    val notifier = ChatHubNotifier(appContext)

    // Tracks foreground UI visibility so we suppress redundant heads-up banners when already in ChatHub.
    val isAppInForeground = AtomicBoolean(false)
    val activeVisibleThreadKey = AtomicReference<String?>(null)

    val repository = ChatRepository(
        database = database,
        mediaStore = mediaStore,
        registry = liveActionRegistry,
        replyDispatcher = replyDispatcher,
        notifier = notifier,
        inspector = inspector,
        preferences = preferences,
        isAppInForeground = isAppInForeground,
        activeVisibleThreadKey = activeVisibleThreadKey
    )
}
