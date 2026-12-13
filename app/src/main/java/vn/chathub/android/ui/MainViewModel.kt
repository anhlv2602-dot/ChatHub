package vn.chathub.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import vn.chathub.android.core.AppContainer
import vn.chathub.android.core.data.MessageEntity
import vn.chathub.android.core.data.QuickReplyEntity
import vn.chathub.android.core.data.TextNormalizer
import vn.chathub.android.core.data.ThreadEntity
import vn.chathub.android.core.data.UserSettings
import vn.chathub.android.core.model.InspectorEntry
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.notification.ReplyDispatchResult

enum class ServiceScope {
    ALL,
    MESSENGER,
    ZALO
}

enum class InboxSubFilter {
    ALL,
    UNREAD,
    PINNED
}

data class TriageUiState(
    val threads: List<ThreadEntity> = emptyList(),
    val scopedTotalCount: Int = 0,
    val totalCount: Int = 0,
    val totalUnread: Int = 0,
    val messengerUnread: Int = 0,
    val zaloUnread: Int = 0,
    val liveReplyKeys: Set<String> = emptySet(),
    val availableUserProfiles: List<Int> = emptyList(),
    val selectedUserProfileId: Int? = null,
    val searchQuery: String = "",
    val serviceScope: ServiceScope = ServiceScope.ALL,
    val subFilter: InboxSubFilter = InboxSubFilter.ALL
)

@OptIn(ExperimentalCoroutinesApi::class)
class MainViewModel(private val container: AppContainer) : ViewModel() {

    private val repo = container.repository

    private val _searchQuery = MutableStateFlow("")
    private val _messageMatchThreadKeys = MutableStateFlow<Set<String>>(emptySet())
    private val _serviceScope = MutableStateFlow(ServiceScope.ALL)
    private val _subFilter = MutableStateFlow(InboxSubFilter.ALL)
    private val _selectedUserProfileId = MutableStateFlow<Int?>(null)
    private val _quickReplyThreadKey = MutableStateFlow<String?>(null)

    val quickReplyThreadKey: StateFlow<String?> = _quickReplyThreadKey.asStateFlow()

    val quickReplies: StateFlow<List<QuickReplyEntity>> = repo.quickReplies.stateIn(
        scope = viewModelScope,
        started = SharingStarted.WhileSubscribed(5_000),
        initialValue = emptyList()
    )
    val hiddenPreviewPlatforms: StateFlow<Set<Platform>> = container.inspector.hiddenPreviewPlatforms
    val inspectorEntries: StateFlow<List<InspectorEntry>> = container.inspector.entries
    val listenerConnected: StateFlow<Boolean> = container.inspector.listenerConnected
    val settings: StateFlow<UserSettings> = container.preferences.settings

    private val queryAndScopeFlow = combine(
        _searchQuery,
        _messageMatchThreadKeys,
        _serviceScope,
        _subFilter,
        _selectedUserProfileId
    ) { query, msgMatches, scope, subFilter, profileId ->
        FilterParams(query, msgMatches, scope, subFilter, profileId)
    }

    val triageState: StateFlow<TriageUiState> = combine(
        repo.activeThreads,
        repo.liveReplyThreadKeys,
        queryAndScopeFlow
    ) { allThreads, liveKeys, params ->
        val normQuery = TextNormalizer.normalizeVi(params.query)
        val profiles = allThreads.map { it.userProfileId }.distinct().sorted()

        val scoped = allThreads.filter { thread ->
            when (params.serviceScope) {
                ServiceScope.ALL -> true
                ServiceScope.MESSENGER -> thread.platform == Platform.MESSENGER.id
                ServiceScope.ZALO -> thread.platform == Platform.ZALO.id
            }
        }

        val filtered = scoped.filter { thread ->
            val matchesSub = when (params.subFilter) {
                InboxSubFilter.ALL -> true
                InboxSubFilter.UNREAD -> thread.unreadCount > 0
                InboxSubFilter.PINNED -> thread.isPinned
            }
            val matchesProfile = params.profileId == null || thread.userProfileId == params.profileId
            val matchesQuery = if (normQuery.isBlank()) {
                true
            } else {
                thread.titleNormalized.contains(normQuery) ||
                    TextNormalizer.normalizeVi(thread.lastMessageText).contains(normQuery) ||
                    thread.threadKey in params.msgMatches
            }
            matchesSub && matchesProfile && matchesQuery
        }

        val messengerUnread = allThreads
            .filter { it.platform == Platform.MESSENGER.id }
            .sumOf { it.unreadCount }
        val zaloUnread = allThreads
            .filter { it.platform == Platform.ZALO.id }
            .sumOf { it.unreadCount }

        TriageUiState(
            threads = filtered,
            scopedTotalCount = scoped.size,
            totalCount = allThreads.size,
            totalUnread = messengerUnread + zaloUnread,
            messengerUnread = messengerUnread,
            zaloUnread = zaloUnread,
            liveReplyKeys = liveKeys,
            availableUserProfiles = profiles,
            selectedUserProfileId = params.profileId,
            searchQuery = params.query,
            serviceScope = params.serviceScope,
            subFilter = params.subFilter
        )
    }.stateIn(
        scope = viewModelScope,
        started = SharingStarted.WhileSubscribed(5_000),
        initialValue = TriageUiState()
    )

    val quickReplyThread: StateFlow<ThreadEntity?> = _quickReplyThreadKey
        .flatMapLatest { key ->
            if (key == null) flowOf(null) else repo.observeThread(key)
        }
        .stateIn(
            scope = viewModelScope,
            started = SharingStarted.WhileSubscribed(5_000),
            initialValue = null
        )

    val quickReplyMessages: StateFlow<List<MessageEntity>> = _quickReplyThreadKey
        .flatMapLatest { key ->
            if (key == null) flowOf(emptyList()) else repo.observeMessages(key)
        }
        .stateIn(
            scope = viewModelScope,
            started = SharingStarted.WhileSubscribed(5_000),
            initialValue = emptyList()
        )

    fun updateSearchQuery(query: String) {
        _searchQuery.value = query
        viewModelScope.launch {
            _messageMatchThreadKeys.value = if (query.isBlank()) {
                emptySet()
            } else {
                repo.findThreadKeysMatchingMessage(query)
            }
        }
    }

    fun selectServiceScope(scope: ServiceScope) {
        _serviceScope.value = scope
    }

    fun selectSubFilter(filter: InboxSubFilter) {
        _subFilter.value = filter
    }

    fun selectUserProfile(profileId: Int?) {
        _selectedUserProfileId.value = profileId
    }

    /**
     * Primary tap action in Phương án 2: jump straight into the exact conversation in native
     * Messenger or native Zalo BEFORE clearing local unread state (never cancels live PendingIntent).
     */
    fun jumpToNativeChat(thread: ThreadEntity): Boolean {
        val launched = repo.openConversationInNativeApp(thread.threadKey, thread.packageName)
        viewModelScope.launch {
            repo.markThreadRead(thread.threadKey, syncToSourceApp = false)
        }
        return launched
    }

    fun openQuickReply(threadKey: String?) {
        _quickReplyThreadKey.value = threadKey
        if (threadKey != null) {
            viewModelScope.launch {
                val syncToSource = container.preferences.settings.value.autoSyncReadOnOpen
                repo.markThreadRead(threadKey, syncToSourceApp = syncToSource)
            }
        }
    }

    fun markThreadRead(threadKey: String) {
        viewModelScope.launch {
            repo.markThreadRead(threadKey, syncToSourceApp = true)
        }
    }

    fun togglePin(threadKey: String, pinned: Boolean) {
        viewModelScope.launch {
            repo.togglePin(threadKey, pinned)
        }
    }

    fun archiveThread(threadKey: String) {
        viewModelScope.launch {
            if (_quickReplyThreadKey.value == threadKey) {
                _quickReplyThreadKey.value = null
            }
            repo.archiveThread(threadKey, archived = true)
        }
    }

    fun deleteThread(threadKey: String) {
        viewModelScope.launch {
            if (_quickReplyThreadKey.value == threadKey) {
                _quickReplyThreadKey.value = null
            }
            repo.deleteThread(threadKey)
        }
    }

    fun sendReply(
        threadKey: String,
        text: String,
        onResult: (ReplyDispatchResult) -> Unit
    ) {
        viewModelScope.launch {
            val result = repo.sendReply(threadKey, text)
            onResult(result)
        }
    }

    fun launchNativeApp(platform: Platform): Boolean =
        repo.launchNativeApp(platform.primaryPackage)

    fun addQuickReply(text: String) {
        viewModelScope.launch { repo.addQuickReply(text) }
    }

    fun deleteQuickReply(id: Long) {
        viewModelScope.launch { repo.deleteQuickReply(id) }
    }

    fun setRetentionDays(days: Int) {
        container.preferences.setRetentionDays(days)
    }

    fun setAutoSyncReadOnOpen(enabled: Boolean) {
        container.preferences.setAutoSyncReadOnOpen(enabled)
    }

    fun setKeepRecalledMessages(enabled: Boolean) {
        container.preferences.setKeepRecalledMessages(enabled)
    }

    fun setHeadsUpNotificationsEnabled(enabled: Boolean) {
        container.preferences.setHeadsUpNotificationsEnabled(enabled)
    }

    fun setInAppSoundEnabled(enabled: Boolean) {
        container.preferences.setInAppSoundEnabled(enabled)
    }

    fun sendTestHeadsUpNotification(): Boolean =
        repo.sendTestHeadsUpNotification()

    fun runManualCleanup(onDone: (Int) -> Unit) {
        viewModelScope.launch {
            val days = container.preferences.settings.value.retentionDays
            if (days > 0) {
                val cutoff = System.currentTimeMillis() - days * 86_400_000L
                repo.pruneOlderThan(cutoff)
            }
            val prunedFiles = repo.pruneOrphanMediaFiles()
            onDone(prunedFiles)
        }
    }

    fun clearAllLocalHistory() {
        viewModelScope.launch {
            _quickReplyThreadKey.value = null
            repo.clearAllLocalHistory()
        }
    }

    fun clearInspectorLogs() {
        container.inspector.clearEntries()
    }

    fun dismissHiddenPreviewBanner(platform: Platform) {
        container.inspector.clearHiddenPreview(platform)
    }

    private data class FilterParams(
        val query: String,
        val msgMatches: Set<String>,
        val serviceScope: ServiceScope,
        val subFilter: InboxSubFilter,
        val profileId: Int?
    )

    companion object {
        fun factory(container: AppContainer): ViewModelProvider.Factory =
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    MainViewModel(container) as T
            }
    }
}
