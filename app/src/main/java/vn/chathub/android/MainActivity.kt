package vn.chathub.android

import android.Manifest
import android.content.Intent
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import kotlinx.coroutines.flow.MutableStateFlow
import vn.chathub.android.core.AppContainer
import vn.chathub.android.core.model.Platform
import vn.chathub.android.core.notification.ChatHubNotifier
import vn.chathub.android.core.notification.PermissionHelper
import vn.chathub.android.ui.MainViewModel
import vn.chathub.android.ui.ServiceScope
import vn.chathub.android.ui.components.UnifiedTopBar
import vn.chathub.android.ui.inbox.QuickReplySheet
import vn.chathub.android.ui.inbox.TriageInboxPane
import vn.chathub.android.ui.settings.SettingsScreen
import vn.chathub.android.ui.setup.SetupAndDiagnosticsScreen
import vn.chathub.android.ui.theme.ChatHubTheme
import vn.chathub.android.ui.theme.ChatHubThemeTokens

private enum class AppRoute {
    MAIN,
    SETUP,
    SETTINGS
}

class MainActivity : ComponentActivity() {

    private val pendingOpenThreadKey = MutableStateFlow<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        captureDeepLink(intent)

        val container = (application as ChatHubApp).container
        setContent {
            val darkTheme = isSystemInDarkTheme()
            DisposableEffect(darkTheme) {
                enableEdgeToEdge(
                    statusBarStyle = SystemBarStyle.auto(
                        AndroidColor.TRANSPARENT,
                        AndroidColor.TRANSPARENT
                    ) { darkTheme },
                    navigationBarStyle = SystemBarStyle.auto(
                        AndroidColor.TRANSPARENT,
                        AndroidColor.TRANSPARENT
                    ) { darkTheme }
                )
                onDispose {}
            }

            ChatHubTheme(darkTheme = darkTheme) {
                Surface(
                    color = ChatHubThemeTokens.colors.bg,
                    modifier = Modifier.fillMaxSize()
                ) {
                    val vm: MainViewModel = viewModel(factory = MainViewModel.factory(container))
                    val deepLinkKey by pendingOpenThreadKey.collectAsStateWithLifecycle()
                    ChatHubRoot(
                        container = container,
                        viewModel = vm,
                        deepLinkThreadKey = deepLinkKey,
                        onConsumeDeepLink = { pendingOpenThreadKey.value = null }
                    )
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        captureDeepLink(intent)
    }

    private fun captureDeepLink(intent: Intent?) {
        val threadKey = intent?.getStringExtra(ChatHubNotifier.EXTRA_OPEN_THREAD_KEY)
        if (!threadKey.isNullOrBlank()) {
            pendingOpenThreadKey.value = threadKey
            intent.removeExtra(ChatHubNotifier.EXTRA_OPEN_THREAD_KEY)
            intent.removeExtra(ChatHubNotifier.EXTRA_OPEN_PLATFORM)
            intent.removeExtra(ChatHubNotifier.EXTRA_OPEN_TITLE)
        }
    }
}

@Composable
private fun ChatHubRoot(
    container: AppContainer,
    viewModel: MainViewModel,
    deepLinkThreadKey: String?,
    onConsumeDeepLink: () -> Unit
) {
    val context = LocalContext.current
    var permissionGranted by remember {
        mutableStateOf(PermissionHelper.isNotificationListenerEnabled(context))
    }
    var postNotificationGranted by remember {
        mutableStateOf(PermissionHelper.hasPostNotificationsPermission(context))
    }
    var route by rememberSaveable {
        mutableStateOf(if (permissionGranted) AppRoute.MAIN else AppRoute.SETUP)
    }

    val postNotifPermissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission()
    ) { granted ->
        postNotificationGranted = granted || PermissionHelper.hasPostNotificationsPermission(context)
        if (postNotificationGranted) {
            container.notifier.ensureChannels()
        }
    }

    fun requestPostNotificationPermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            postNotifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            postNotificationGranted = true
        }
    }

    LifecycleEventEffect(Lifecycle.Event.ON_START) {
        container.isAppInForeground.set(true)
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) {
        container.isAppInForeground.set(false)
    }

    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        val nowGranted = PermissionHelper.isNotificationListenerEnabled(context)
        val wasGranted = permissionGranted
        permissionGranted = nowGranted
        postNotificationGranted = PermissionHelper.hasPostNotificationsPermission(context)
        if (nowGranted) {
            PermissionHelper.requestRebindIfEnabled(context)
            if (!wasGranted && route == AppRoute.SETUP) {
                route = AppRoute.MAIN
            }
        }
    }

    LaunchedEffect(deepLinkThreadKey) {
        if (!deepLinkThreadKey.isNullOrBlank()) {
            route = AppRoute.MAIN
            viewModel.selectServiceScope(ServiceScope.ALL)
            viewModel.openQuickReply(deepLinkThreadKey)
            onConsumeDeepLink()
        }
    }

    val triageState by viewModel.triageState.collectAsStateWithLifecycle()
    val quickReplyThread by viewModel.quickReplyThread.collectAsStateWithLifecycle()
    val quickReplyMessages by viewModel.quickReplyMessages.collectAsStateWithLifecycle()
    val quickReplies by viewModel.quickReplies.collectAsStateWithLifecycle()
    val hiddenPreviewPlatforms by viewModel.hiddenPreviewPlatforms.collectAsStateWithLifecycle()
    val inspectorEntries by viewModel.inspectorEntries.collectAsStateWithLifecycle()
    val listenerConnected by viewModel.listenerConnected.collectAsStateWithLifecycle()
    val settings by viewModel.settings.collectAsStateWithLifecycle()
    val colors = ChatHubThemeTokens.colors

    LaunchedEffect(route, quickReplyThread?.threadKey) {
        container.activeVisibleThreadKey.set(
            if (route == AppRoute.MAIN) quickReplyThread?.threadKey else null
        )
    }

    when (route) {
        AppRoute.SETUP -> {
            BackHandler { route = AppRoute.MAIN }
            SetupAndDiagnosticsScreen(
                permissionGranted = permissionGranted,
                listenerConnected = listenerConnected,
                inspectorEntries = inspectorEntries,
                onBack = { route = AppRoute.MAIN },
                onClearInspector = viewModel::clearInspectorLogs
            )
        }
        AppRoute.SETTINGS -> {
            BackHandler { route = AppRoute.MAIN }
            SettingsScreen(
                settings = settings,
                quickReplies = quickReplies,
                permissionGranted = permissionGranted,
                postNotificationGranted = postNotificationGranted,
                listenerConnected = listenerConnected,
                onBack = { route = AppRoute.MAIN },
                onOpenDiagnostics = { route = AppRoute.SETUP },
                onRequestPostNotification = ::requestPostNotificationPermission,
                onToggleHeadsUp = viewModel::setHeadsUpNotificationsEnabled,
                onToggleInAppSound = viewModel::setInAppSoundEnabled,
                onSendTestNotification = viewModel::sendTestHeadsUpNotification,
                onToggleAutoSyncRead = viewModel::setAutoSyncReadOnOpen,
                onToggleKeepRecalled = viewModel::setKeepRecalledMessages,
                onChangeRetentionDays = viewModel::setRetentionDays,
                onAddQuickReply = viewModel::addQuickReply,
                onDeleteQuickReply = viewModel::deleteQuickReply,
                onRunCleanup = viewModel::runManualCleanup,
                onClearAllHistory = viewModel::clearAllLocalHistory
            )
        }
        AppRoute.MAIN -> {
            BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
                val isExpandedWidth = maxWidth >= 600.dp
                val showAttentionDot = !permissionGranted || !listenerConnected
                val openScopedNativeApp: (() -> Unit)? = when (triageState.serviceScope) {
                    ServiceScope.MESSENGER -> { { viewModel.launchNativeApp(Platform.MESSENGER) } }
                    ServiceScope.ZALO -> { { viewModel.launchNativeApp(Platform.ZALO) } }
                    ServiceScope.ALL -> null
                }

                Column(modifier = Modifier.fillMaxSize()) {
                    UnifiedTopBar(
                        activeScope = triageState.serviceScope,
                        totalUnread = triageState.totalUnread,
                        messengerUnread = triageState.messengerUnread,
                        zaloUnread = triageState.zaloUnread,
                        isExpandedWidth = isExpandedWidth,
                        showAttentionDot = showAttentionDot,
                        onSelectScope = viewModel::selectServiceScope,
                        onOpenActiveNativeApp = openScopedNativeApp,
                        onOpenSettings = { route = AppRoute.SETTINGS }
                    )

                    // On unfolded HONOR Magic V5 (>=600dp), center cleanly at comfortable reading width
                    // with zero wasted blank chat pane.
                    Box(
                        contentAlignment = Alignment.TopCenter,
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth()
                            .background(if (isExpandedWidth) colors.groupedBg else colors.bg)
                    ) {
                        TriageInboxPane(
                            state = triageState,
                            permissionGranted = permissionGranted,
                            postNotificationGranted = postNotificationGranted,
                            headsUpEnabled = settings.headsUpNotificationsEnabled,
                            hiddenPreviewPlatforms = hiddenPreviewPlatforms,
                            onSearchChange = viewModel::updateSearchQuery,
                            onSubFilterChange = viewModel::selectSubFilter,
                            onSelectProfile = viewModel::selectUserProfile,
                            onJumpToNativeChat = { thread -> viewModel.jumpToNativeChat(thread) },
                            onOpenQuickReply = { thread -> viewModel.openQuickReply(thread.threadKey) },
                            onMarkRead = viewModel::markThreadRead,
                            onTogglePin = viewModel::togglePin,
                            onArchiveThread = viewModel::archiveThread,
                            onDeleteThread = viewModel::deleteThread,
                            onLaunchNativeApp = { p -> viewModel.launchNativeApp(p) },
                            onOpenSetup = { route = AppRoute.SETUP },
                            onRequestPostNotification = ::requestPostNotificationPermission,
                            onDismissHiddenPreview = viewModel::dismissHiddenPreviewBanner,
                            modifier = Modifier
                                .widthIn(max = 680.dp)
                                .fillMaxHeight()
                        )
                    }
                }

                val activeSheetThread = quickReplyThread
                if (activeSheetThread != null) {
                    QuickReplySheet(
                        thread = activeSheetThread,
                        messages = quickReplyMessages,
                        quickReplies = quickReplies,
                        canReplyNow = activeSheetThread.threadKey in triageState.liveReplyKeys,
                        onDismiss = { viewModel.openQuickReply(null) },
                        onSendReply = viewModel::sendReply,
                        onJumpToNativeChat = { thread -> viewModel.jumpToNativeChat(thread) }
                    )
                }
            }
        }
    }
}
