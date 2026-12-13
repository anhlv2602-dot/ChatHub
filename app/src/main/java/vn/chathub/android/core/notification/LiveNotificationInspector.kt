package vn.chathub.android.core.notification

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import vn.chathub.android.core.model.InspectorEntry
import vn.chathub.android.core.model.Platform

class LiveNotificationInspector(private val maxEntries: Int = 35) {

    private val lock = Any()
    private val ring = ArrayDeque<InspectorEntry>(maxEntries)

    private val _entries = MutableStateFlow<List<InspectorEntry>>(emptyList())
    val entries: StateFlow<List<InspectorEntry>> = _entries.asStateFlow()

    private val _hiddenPreviewPlatforms = MutableStateFlow<Set<Platform>>(emptySet())
    val hiddenPreviewPlatforms: StateFlow<Set<Platform>> = _hiddenPreviewPlatforms.asStateFlow()

    private val _listenerConnected = MutableStateFlow(false)
    val listenerConnected: StateFlow<Boolean> = _listenerConnected.asStateFlow()

    fun setListenerConnected(connected: Boolean) {
        _listenerConnected.value = connected
    }

    fun record(entry: InspectorEntry) {
        synchronized(lock) {
            if (ring.size >= maxEntries) {
                ring.removeLast()
            }
            ring.addFirst(entry)
            _entries.value = ring.toList()
        }
    }

    fun reportHiddenPreview(platform: Platform) {
        _hiddenPreviewPlatforms.value = _hiddenPreviewPlatforms.value + platform
    }

    fun clearHiddenPreview(platform: Platform) {
        if (platform in _hiddenPreviewPlatforms.value) {
            _hiddenPreviewPlatforms.value = _hiddenPreviewPlatforms.value - platform
        }
    }

    fun clearEntries() {
        synchronized(lock) {
            ring.clear()
            _entries.value = emptyList()
        }
    }
}
