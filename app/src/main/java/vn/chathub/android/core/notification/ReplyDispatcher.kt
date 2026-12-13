package vn.chathub.android.core.notification

import android.app.ActivityOptions
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.core.app.RemoteInput
import vn.chathub.android.core.model.InspectorEntry

sealed interface ReplyDispatchResult {
    data object Sent : ReplyDispatchResult
    data object ExpiredHandle : ReplyDispatchResult
    data class Failed(val reason: String) : ReplyDispatchResult
}

class ReplyDispatcher(
    private val context: Context,
    private val registry: LiveActionRegistry,
    private val inspector: LiveNotificationInspector
) {

    fun sendDirectReply(threadKey: String, messageText: String): ReplyDispatchResult {
        val cleanText = messageText.trim()
        if (cleanText.isEmpty()) return ReplyDispatchResult.Failed("empty_text")

        val handle = registry.getByThreadKey(threadKey)
        if (handle == null) {
            recordReplyLog(threadKey, "unknown", "EXPIRED:no_live_handle")
            return ReplyDispatchResult.ExpiredHandle
        }

        val replyAction = handle.replyAction
        val remoteInput = handle.remoteInput
        val actionIntent = replyAction?.actionIntent
        if (replyAction == null || remoteInput == null || actionIntent == null) {
            recordReplyLog(threadKey, handle.packageName, "EXPIRED:missing_reply_action")
            return ReplyDispatchResult.ExpiredHandle
        }

        val allRemoteInputs = replyAction.remoteInputs
            ?.takeIf { it.isNotEmpty() }
            ?: arrayOf(remoteInput)

        val fillInIntent = Intent()
        val results = Bundle().apply {
            putCharSequence(remoteInput.resultKey, cleanText)
        }
        RemoteInput.addResultsToIntent(allRemoteInputs, fillInIntent, results)
        RemoteInput.setResultsSource(fillInIntent, RemoteInput.SOURCE_FREE_FORM_INPUT)

        return try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                val opts = ActivityOptions.makeBasic()
                    .setPendingIntentBackgroundActivityStartMode(
                        ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED
                    )
                    .toBundle()
                actionIntent.send(context, 0, fillInIntent, null, null, null, opts)
            } else {
                actionIntent.send(context, 0, fillInIntent)
            }
            recordReplyLog(
                threadKey,
                handle.packageName,
                "SENT:key=${remoteInput.resultKey} title=${replyAction.title}"
            )
            ReplyDispatchResult.Sent
        } catch (_: PendingIntent.CanceledException) {
            registry.invalidateReply(threadKey)
            recordReplyLog(threadKey, handle.packageName, "EXPIRED:CanceledException")
            ReplyDispatchResult.ExpiredHandle
        } catch (t: Throwable) {
            val reason = "${t.javaClass.simpleName}:${t.message ?: ""}"
            recordReplyLog(threadKey, handle.packageName, "FAILED:$reason")
            ReplyDispatchResult.Failed(reason)
        }
    }

    fun triggerMarkAsReadOnSource(threadKey: String): Boolean {
        val handle = registry.getByThreadKey(threadKey) ?: return false
        val intent = handle.markAsReadAction?.actionIntent ?: return false
        return try {
            val fillIn = Intent()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                val opts = ActivityOptions.makeBasic()
                    .setPendingIntentBackgroundActivityStartMode(
                        ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED
                    )
                    .toBundle()
                intent.send(context, 0, fillIn, null, null, null, opts)
            } else {
                intent.send(context, 0, fillIn)
            }
            true
        } catch (_: Throwable) {
            false
        }
    }

    /**
     * Opens the exact conversation via notification contentIntent when live,
     * otherwise launches the native Zalo / Messenger app directly.
     */
    fun openConversationInNativeApp(threadKey: String, fallbackPackageName: String): Boolean {
        val contentIntent = registry.getBestContentIntent(threadKey)
        if (contentIntent != null) {
            val launched = try {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    val opts = ActivityOptions.makeBasic()
                        .setPendingIntentBackgroundActivityStartMode(
                            ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED
                        )
                        .toBundle()
                    contentIntent.send(context, 0, null, null, null, null, opts)
                } else {
                    contentIntent.send()
                }
                true
            } catch (_: PendingIntent.CanceledException) {
                registry.invalidateContentIntent(threadKey)
                false
            } catch (_: Throwable) {
                false
            }
            if (launched) return true
        }
        return launchPackage(fallbackPackageName)
    }

    fun launchPackage(packageName: String): Boolean {
        val launchIntent = context.packageManager.getLaunchIntentForPackage(packageName) ?: return false
        launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return runCatching {
            context.startActivity(launchIntent)
            true
        }.getOrDefault(false)
    }

    private fun recordReplyLog(threadKey: String, pkg: String, outcome: String) {
        inspector.record(
            InspectorEntry(
                timestampMs = System.currentTimeMillis(),
                eventType = "REPLY",
                packageName = pkg,
                userProfileId = 0,
                sbnKey = threadKey,
                shortcutId = null,
                tag = null,
                flagsHex = "0x0",
                category = null,
                isMessagingStyle = false,
                isGroup = false,
                messageCount = 1,
                hasReplyAction = true,
                hasMarkAsReadAction = false,
                hasContentIntent = false,
                outcome = outcome
            )
        )
    }
}
