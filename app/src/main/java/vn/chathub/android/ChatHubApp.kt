package vn.chathub.android

import android.app.Application
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import vn.chathub.android.core.AppContainer
import vn.chathub.android.core.data.StorageCleanupWorker

class ChatHubApp : Application() {

    lateinit var container: AppContainer
        private set

    private val appScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onCreate() {
        super.onCreate()
        container = AppContainer(this)
        container.notifier.ensureChannels()
        StorageCleanupWorker.schedule(this)
        appScope.launch {
            container.repository.ensureDefaultQuickReplies()
            container.repository.backfillEmptyThreadsFromLastMessage()
        }
    }
}
