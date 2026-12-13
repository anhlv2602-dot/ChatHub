package vn.chathub.android.core.notification

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.Rect
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.RingtoneManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat
import androidx.core.graphics.drawable.IconCompat
import vn.chathub.android.MainActivity
import vn.chathub.android.R
import vn.chathub.android.core.data.MessageEntity
import vn.chathub.android.core.data.ThreadEntity
import vn.chathub.android.core.model.MessageDirection
import vn.chathub.android.core.model.Platform
import java.io.File

class ChatHubNotifier(private val context: Context) {

    private val notificationManager =
        context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

    fun ensureChannels() {
        val soundUri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)
        val audioAttrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_NOTIFICATION)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()

        val msgChannel = NotificationChannel(
            CHANNEL_MESSAGES,
            "Tin nhắn Messenger & Zalo",
            NotificationManager.IMPORTANCE_HIGH
        ).apply {
            description = "Thông báo nổi và âm báo khi có tin nhắn mới từ Messenger hoặc Zalo"
            enableVibration(true)
            vibrationPattern = longArrayOf(0L, 120L, 80L, 120L)
            setShowBadge(true)
            setSound(soundUri, audioAttrs)
        }

        val callChannel = NotificationChannel(
            CHANNEL_CALLS,
            "Cuộc gọi nhỡ Messenger & Zalo",
            NotificationManager.IMPORTANCE_HIGH
        ).apply {
            description = "Thông báo cuộc gọi thoại hoặc video bị nhỡ"
            enableVibration(true)
            setShowBadge(true)
            setSound(soundUri, audioAttrs)
        }

        notificationManager.createNotificationChannel(msgChannel)
        notificationManager.createNotificationChannel(callChannel)
    }

    fun hasPostPermission(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
        return ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.POST_NOTIFICATIONS
        ) == PackageManager.PERMISSION_GRANTED
    }

    fun showMessageHeadsUp(
        thread: ThreadEntity,
        recentMessages: List<MessageEntity>,
        canReplyNow: Boolean
    ) {
        if (!hasPostPermission()) return
        ensureChannels()

        val platform = Platform.fromId(thread.platform)
        val notifId = notificationIdFor(thread.threadKey)
        val latestIsMissedCall = recentMessages.lastOrNull()?.direction == MessageDirection.SYSTEM_CALL.name
        val channelId = if (latestIsMissedCall) CHANNEL_CALLS else CHANNEL_MESSAGES
        val accentColor = if (platform == Platform.MESSENGER) 0xFF0084FF.toInt() else 0xFF0068FF.toInt()

        val avatarBitmap = loadCircularAvatar(thread.avatarLocalPath)

        val openIntent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra(EXTRA_OPEN_THREAD_KEY, thread.threadKey)
            putExtra(EXTRA_OPEN_PLATFORM, thread.platform)
            putExtra(EXTRA_OPEN_TITLE, thread.title)
        }
        val contentPendingIntent = PendingIntent.getActivity(
            context,
            notifId,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val selfPerson = Person.Builder().setName("Bạn").build()
        val style = NotificationCompat.MessagingStyle(selfPerson)
        style.isGroupConversation = thread.isGroup
        if (thread.isGroup) {
            style.conversationTitle = thread.title
        }

        val tail = recentMessages.takeLast(5)
        for (msg in tail) {
            val dir = runCatching { MessageDirection.valueOf(msg.direction) }
                .getOrDefault(MessageDirection.INCOMING)
            if (dir == MessageDirection.OUTGOING) {
                style.addMessage(msg.body, msg.timestampMs, selfPerson)
            } else {
                val senderName = if (thread.isGroup && msg.senderName.isNotBlank()) {
                    msg.senderName
                } else {
                    thread.title
                }
                val senderBuilder = Person.Builder().setName(senderName)
                if (!thread.isGroup && avatarBitmap != null) {
                    senderBuilder.setIcon(IconCompat.createWithBitmap(avatarBitmap))
                }
                style.addMessage(msg.body, msg.timestampMs, senderBuilder.build())
            }
        }

        val builder = NotificationCompat.Builder(context, channelId)
            .setSmallIcon(R.drawable.ic_stat_chathub)
            .setColor(accentColor)
            .setSubText(platform.displayName)
            .setContentTitle(thread.title)
            .setContentText(thread.lastMessageText)
            .setStyle(style)
            .setContentIntent(contentPendingIntent)
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(
                if (latestIsMissedCall) NotificationCompat.CATEGORY_MISSED_CALL
                else NotificationCompat.CATEGORY_MESSAGE
            )
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setWhen(thread.lastTimestampMs)
            .setShowWhen(true)
            .setDefaults(NotificationCompat.DEFAULT_ALL)

        if (avatarBitmap != null) {
            builder.setLargeIcon(avatarBitmap)
        }

        // Direct Reply right on ChatHub's heads-up banner!
        if (canReplyNow) {
            val remoteInput = RemoteInput.Builder(KEY_BANNER_REPLY_TEXT)
                .setLabel("Trả lời qua ${platform.displayName}...")
                .build()
            val replyIntent = Intent(context, ChatHubNotificationReceiver::class.java).apply {
                action = ACTION_BANNER_REPLY
                putExtra(EXTRA_THREAD_KEY, thread.threadKey)
                putExtra(EXTRA_NOTIF_ID, notifId)
            }
            val replyFlags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
            } else {
                PendingIntent.FLAG_UPDATE_CURRENT
            }
            val replyPendingIntent = PendingIntent.getBroadcast(
                context,
                notifId + 10_000,
                replyIntent,
                replyFlags
            )
            val replyAction = NotificationCompat.Action.Builder(
                R.drawable.ic_stat_chathub,
                "Trả lời",
                replyPendingIntent
            )
                .addRemoteInput(remoteInput)
                .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
                .setShowsUserInterface(false)
                .build()
            builder.addAction(replyAction)
        }

        // Mark-as-read action right on ChatHub's banner
        val markReadIntent = Intent(context, ChatHubNotificationReceiver::class.java).apply {
            action = ACTION_BANNER_MARK_READ
            putExtra(EXTRA_THREAD_KEY, thread.threadKey)
            putExtra(EXTRA_NOTIF_ID, notifId)
        }
        val markReadPendingIntent = PendingIntent.getBroadcast(
            context,
            notifId + 20_000,
            markReadIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        builder.addAction(
            NotificationCompat.Action.Builder(
                0,
                "Đánh dấu đã đọc",
                markReadPendingIntent
            )
                .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ)
                .setShowsUserInterface(false)
                .build()
        )

        runCatching {
            NotificationManagerCompat.from(context).notify(notifId, builder.build())
        }
    }

    fun showTestHeadsUp(): Boolean {
        if (!hasPostPermission()) return false
        ensureChannels()

        val openIntent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val contentPi = PendingIntent.getActivity(
            context,
            TEST_NOTIF_ID,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val notif = NotificationCompat.Builder(context, CHANNEL_MESSAGES)
            .setSmallIcon(R.drawable.ic_stat_chathub)
            .setColor(0xFF0068FF.toInt())
            .setSubText("ChatHub")
            .setContentTitle("Thông báo nổi đã sẵn sàng")
            .setContentText("Tin nhắn mới từ Messenger & Zalo sẽ nổi lên như thế này kèm âm báo.")
            .setContentIntent(contentPi)
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setDefaults(NotificationCompat.DEFAULT_ALL)
            .build()

        return runCatching {
            NotificationManagerCompat.from(context).notify(TEST_NOTIF_ID, notif)
            true
        }.getOrDefault(false)
    }

    fun playSubtleInAppSound() {
        runCatching {
            val audioManager = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
            if (audioManager?.ringerMode != AudioManager.RINGER_MODE_NORMAL) return
            val uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION) ?: return
            val ringtone = RingtoneManager.getRingtone(context, uri) ?: return
            ringtone.play()
        }
    }

    fun cancelForThread(threadKey: String) {
        runCatching {
            NotificationManagerCompat.from(context).cancel(notificationIdFor(threadKey))
        }
    }

    fun cancelById(notifId: Int) {
        runCatching {
            NotificationManagerCompat.from(context).cancel(notifId)
        }
    }

    private fun notificationIdFor(threadKey: String): Int =
        (threadKey.hashCode() and 0x00FFFFFF) + 2_000

    private fun loadCircularAvatar(path: String?): Bitmap? {
        if (path.isNullOrBlank()) return null
        return runCatching {
            val file = File(path)
            if (!file.exists()) return null
            val src = BitmapFactory.decodeFile(file.absolutePath) ?: return null
            val size = minOf(src.width, src.height).coerceAtLeast(1)
            val output = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(output)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG)
            val rect = Rect(0, 0, size, size)
            canvas.drawCircle(size / 2f, size / 2f, size / 2f, paint)
            paint.xfermode = PorterDuffXfermode(PorterDuff.Mode.SRC_IN)
            canvas.drawBitmap(src, rect, rect, paint)
            src.recycle()
            output
        }.getOrNull()
    }

    companion object {
        const val CHANNEL_MESSAGES = "chathub_messages_high"
        const val CHANNEL_CALLS = "chathub_calls_high"
        const val EXTRA_OPEN_THREAD_KEY = "vn.chathub.android.EXTRA_OPEN_THREAD_KEY"
        const val EXTRA_OPEN_PLATFORM = "vn.chathub.android.EXTRA_OPEN_PLATFORM"
        const val EXTRA_OPEN_TITLE = "vn.chathub.android.EXTRA_OPEN_TITLE"
        const val EXTRA_THREAD_KEY = "vn.chathub.android.EXTRA_THREAD_KEY"
        const val EXTRA_NOTIF_ID = "vn.chathub.android.EXTRA_NOTIF_ID"
        const val KEY_BANNER_REPLY_TEXT = "vn.chathub.android.KEY_BANNER_REPLY_TEXT"
        const val ACTION_BANNER_REPLY = "vn.chathub.android.ACTION_BANNER_REPLY"
        const val ACTION_BANNER_MARK_READ = "vn.chathub.android.ACTION_BANNER_MARK_READ"
        private const val TEST_NOTIF_ID = 900_001
    }
}
