package vn.chathub.android.core.notification

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.RemoteInput
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import vn.chathub.android.ChatHubApp

class ChatHubNotificationReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent?) {
        if (intent == null) return
        val app = context.applicationContext as? ChatHubApp ?: return
        val container = app.container
        val threadKey = intent.getStringExtra(ChatHubNotifier.EXTRA_THREAD_KEY) ?: return
        val notifId = intent.getIntExtra(ChatHubNotifier.EXTRA_NOTIF_ID, -1)

        val pendingResult = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            try {
                when (intent.action) {
                    ChatHubNotifier.ACTION_BANNER_REPLY -> {
                        val replyText = RemoteInput.getResultsFromIntent(intent)
                            ?.getCharSequence(ChatHubNotifier.KEY_BANNER_REPLY_TEXT)
                            ?.toString()
                            ?.trim()
                            .orEmpty()
                        if (replyText.isNotEmpty()) {
                            container.repository.sendReply(threadKey, replyText)
                        }
                        if (notifId > 0) {
                            container.notifier.cancelById(notifId)
                        } else {
                            container.notifier.cancelForThread(threadKey)
                        }
                    }
                    ChatHubNotifier.ACTION_BANNER_MARK_READ -> {
                        container.repository.markThreadRead(threadKey, syncToSourceApp = true)
                        if (notifId > 0) {
                            container.notifier.cancelById(notifId)
                        } else {
                            container.notifier.cancelForThread(threadKey)
                        }
                    }
                }
            } finally {
                pendingResult.finish()
            }
        }
    }
}
