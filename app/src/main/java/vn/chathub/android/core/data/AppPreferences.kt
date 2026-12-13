package vn.chathub.android.core.data

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

data class UserSettings(
    val retentionDays: Int = 90, // 0 = unlimited
    val autoSyncReadOnOpen: Boolean = false,
    val keepRecalledMessages: Boolean = true,
    val headsUpNotificationsEnabled: Boolean = true,
    val inAppSoundEnabled: Boolean = true
)

class AppPreferences(context: Context) {

    private val prefs = context.getSharedPreferences("chathub_settings", Context.MODE_PRIVATE)

    private val _settings = MutableStateFlow(load())
    val settings: StateFlow<UserSettings> = _settings.asStateFlow()

    private fun load(): UserSettings = UserSettings(
        retentionDays = prefs.getInt(KEY_RETENTION_DAYS, 90),
        autoSyncReadOnOpen = prefs.getBoolean(KEY_AUTO_SYNC_READ, false),
        keepRecalledMessages = prefs.getBoolean(KEY_KEEP_RECALLED, true),
        headsUpNotificationsEnabled = prefs.getBoolean(KEY_HEADS_UP_ENABLED, true),
        inAppSoundEnabled = prefs.getBoolean(KEY_IN_APP_SOUND, true)
    )

    fun setRetentionDays(days: Int) {
        prefs.edit().putInt(KEY_RETENTION_DAYS, days).apply()
        _settings.value = _settings.value.copy(retentionDays = days)
    }

    fun setAutoSyncReadOnOpen(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_AUTO_SYNC_READ, enabled).apply()
        _settings.value = _settings.value.copy(autoSyncReadOnOpen = enabled)
    }

    fun setKeepRecalledMessages(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_KEEP_RECALLED, enabled).apply()
        _settings.value = _settings.value.copy(keepRecalledMessages = enabled)
    }

    fun setHeadsUpNotificationsEnabled(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_HEADS_UP_ENABLED, enabled).apply()
        _settings.value = _settings.value.copy(headsUpNotificationsEnabled = enabled)
    }

    fun setInAppSoundEnabled(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_IN_APP_SOUND, enabled).apply()
        _settings.value = _settings.value.copy(inAppSoundEnabled = enabled)
    }

    companion object {
        private const val KEY_RETENTION_DAYS = "retention_days"
        private const val KEY_AUTO_SYNC_READ = "auto_sync_read_on_open_v2"
        private const val KEY_KEEP_RECALLED = "keep_recalled_messages"
        private const val KEY_HEADS_UP_ENABLED = "heads_up_notifications_enabled"
        private const val KEY_IN_APP_SOUND = "in_app_sound_enabled"
    }
}
