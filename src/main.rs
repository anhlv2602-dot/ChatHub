mod archive;
mod dock;
mod image_viewer;
mod menu;
mod notify;
mod service;
mod unified;
mod url_guard;
mod webview_mac;
mod window_state;

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder, WindowId};
use tray_icon::menu::MenuEvent;
use tray_icon::{
    Icon as TrayIconImage, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
};
use wry::{
    BackgroundThrottlingPolicy, NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder,
};

#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS};
#[cfg(target_os = "macos")]
use wry::WebViewBuilderExtDarwin;

use archive::db::{
    ArchiveSettings, IncomingArchiveBatch, IncomingArchiveMessage, SearchQuery,
    DEFAULT_MEDIA_MAX_BYTES, MAX_BATCH_MESSAGES,
};
use archive::export::{ExportFormat, ExportScope};
use archive::media::is_valid_sha256_hex;
use archive::text::{build_fts_query, fold_vietnamese_search_text};
use archive::{
    build_archive_protocol_response, is_archive_ipc_origin_allowed, ArchiveCommand, ArchiveEvent,
    ArchiveMediaQueue, ArchiveWorkerHandle, ARCHIVE_PROTOCOL_SCHEME, ARCHIVE_VIEWER_URL,
    MAX_ARCHIVE_VIEWER_IPC_BODY_BYTES,
};
use image_viewer::{
    allocate_preview_temp_path, build_protocol_response, clamp_position_to_monitor,
    cleanup_preview_cache_dir, compute_initial_or_cascade_position, compute_viewer_window_size,
    compute_viewer_window_size_for_bounds, configure_main_window_stage_manager,
    copy_image_file_to_pasteboard, decode_base64, detach_viewer_window_from_parent,
    detect_image_format, is_viewer_ipc_origin_allowed, monitor_rect_from_handle,
    open_preview_image_in_mac_preview, order_viewer_window_relative_to_parent,
    save_preview_image_to_downloads, strip_data_url_base64, sync_viewer_window_stage_manager,
    validate_and_finalize_downloaded_preview, write_preview_image_bytes, MonitorRect, PreviewEntry,
    PreviewProtocolRegistry, ValidatedPreviewImage, MAX_VIEWER_WINDOWS, PREVIEW_PROTOCOL_SCHEME,
    PREVIEW_VIEWER_URL, VIEWER_MIN_HEIGHT, VIEWER_MIN_WIDTH,
};
use menu::{build_menus, sync_archive_media_menu_checks, sync_backfill_menu_label, MenuAction};
use service::ServiceId;
use unified::{
    RawThreadItem, ServiceFeedStatus, UnifiedAggregator, UnifiedSnapshotPayload, ViewTab,
};
use url_guard::{
    is_allowed_download_url, is_allowed_image_preview_url, is_allowed_in_app_url,
    is_allowed_in_app_url_for, is_allowed_zalo_in_app_url, is_blocked_facebook_nav_url,
    is_call_popup_url, is_chat_page_url, is_facebook_home_redirect, is_meta_download_url,
    is_meta_infra_url, is_service_download_url, is_service_trusted_origin, is_trusted_page_url,
    is_zalo_call_popup_url, is_zalo_download_url, safe_external_url, safe_external_url_for,
    sanitize_download_path, MESSENGER_URL,
};
use webview_mac::{
    clear_service_data_and_then, configure_unified_titlebar, install_mac_delegates,
    install_wake_observer, is_nsapp_hidden, prevent_app_nap, release_download_destination,
    reserve_download_destination, start_archive_media_download_url, start_download_url,
    start_preview_download_url, unhide_nsapp, ArchiveMediaDownloadResult, PreviewDownloadResult,
    ServiceWebViewHandles,
};
use window_state::{
    capture_normal_bounds, load_window_state, save_window_state, WindowBounds, MIN_HEIGHT,
    MIN_WIDTH,
};

const TOPBAR_HEIGHT: f64 = 40.0;
const DEFAULT_SIDEBAR_WIDTH: u32 = 373;
const SAVE_DEBOUNCE: Duration = Duration::from_millis(300);
const WARMUP_DELAY: Duration = Duration::from_millis(1800);
const TOOLTIP_RESET_DELAY: Duration = Duration::from_secs(6);
const VISIBILITY_SYNC_DELAY: Duration = Duration::from_millis(350);
const SYSTEM_WAKE_DEBOUNCE: Duration = Duration::from_secs(2);
const WAKE_REFRESH_DELAY: Duration = Duration::from_millis(2200);
const MAX_TRACKED_DOWNLOAD_ENTRIES: usize = 128;
const MAX_CRASH_RELOADS_PER_WINDOW: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(30);
const MAX_IPC_BODY_BYTES: usize = 29 * 1024 * 1024;
const MAX_CONTROL_IPC_BODY_BYTES: usize = 64 * 1024;
const MAX_VIEWER_IPC_BODY_BYTES: usize = 8 * 1024;

const SAFARI_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3 Safari/605.1.15";
const MESSENGER_INJECT_TEMPLATE: &str = include_str!("inject.js");
const ZALO_INJECT_TEMPLATE: &str = include_str!("inject_zalo.js");
const TOPBAR_HTML_TEMPLATE: &str = include_str!("topbar.html");
const UNIFIED_HTML_TEMPLATE: &str = include_str!("unified.html");
const OFFLINE_HTML_TEMPLATE: &str = include_str!("offline.html");
const IMAGE_VIEWER_HTML_TEMPLATE: &str = include_str!("image_viewer.html");
const ARCHIVE_VIEWER_HTML_TEMPLATE: &str = include_str!("archive_viewer.html");
const TRAY_ICON_PNG: &[u8] = include_bytes!("../assets/trayTemplate@2x.png");

#[derive(Debug, Clone)]
enum ImagePreviewSource {
    RemoteUrl(String),
    Base64(String),
}

#[derive(Debug, Clone)]
enum UserEvent {
    TopbarReady,
    UnifiedReady,
    StartDrag,
    ToggleMaximize,
    SwitchTab(ViewTab),
    OpenUnifiedThread {
        service: ServiceId,
        thread_id: String,
        title: String,
    },
    DeepSearch {
        service: ServiceId,
        query: String,
    },
    ThreadsSnapshot {
        service: ServiceId,
        threads: Vec<RawThreadItem>,
        status: ServiceFeedStatus,
    },
    OverlayYieldChanged {
        service: ServiceId,
        yielded: bool,
    },
    Navigate(ServiceId, String),
    DownloadUrl(ServiceId, String),
    UserDownloadStarted,
    DownloadCompleted {
        service: ServiceId,
        filename: Option<String>,
        success: bool,
    },
    PageLoadFinished {
        service: ServiceId,
        url: String,
    },
    NavigationFailed {
        service: ServiceId,
        provisional: bool,
    },
    WebContentTerminated(ServiceId),
    ConnectionStateChanged {
        service: ServiceId,
        online: bool,
    },
    LogoutRequested(ServiceId),
    LogoutDataCleared(ServiceId),
    UnreadCountChanged(ServiceId, u32),
    SidebarWidthChanged {
        width: u32,
        collapsed: bool,
    },
    OpenExternal(ServiceId, String),
    RetryLoad(ServiceId),
    IncomingNotification(notify::IncomingNotification),
    NotificationClicked(notify::NotificationClickTarget),
    OpenImagePreview {
        service: ServiceId,
        source: ImagePreviewSource,
        title_hint: Option<String>,
    },
    PreviewDownloadCompleted(PreviewDownloadResult),
    ImageViewerReady(WindowId),
    ImageViewerTogglePin(WindowId),
    ImageViewerCopy(WindowId),
    ImageViewerSave(WindowId),
    ImageViewerOpenPreviewApp(WindowId),
    ImageViewerClose(WindowId),
    ImageViewerDimensions(WindowId, u32, u32),
    OpenArchive,
    ActiveThreadChanged {
        service: ServiceId,
        thread_id: String,
        thread_title: String,
    },
    OpenInlineArchive {
        service: ServiceId,
        thread_id: String,
        thread_title: String,
    },
    UnifiedSearchArchive {
        request_id: u64,
        query: String,
        service: Option<String>,
        limit: usize,
    },
    OpenArchiveHit {
        service: ServiceId,
        thread_pk: i64,
        thread_key: String,
        title: String,
        message_id: i64,
        query: String,
    },
    ArchiveMessagesBatch(IncomingArchiveBatch),
    ArchiveBackfillStatus {
        service: ServiceId,
        thread_id: String,
        added: usize,
        scanned: usize,
        done: bool,
        reason: String,
    },
    ArchiveMediaDownloadCompleted(ArchiveMediaDownloadResult),
    ArchiveWorkerEvent(Box<ArchiveEvent>),
    ArchiveViewerIpc(Box<ArchiveViewerIpcMessage>),
    MenuAction(MenuAction),
    TrayToggle,
    SystemWake,
    SmokeTestDone,
}

#[derive(Debug, Deserialize)]
struct IpcMessage {
    token: String,
    action: String,
    service: Option<String>,
    tab: Option<String>,
    url: Option<String>,
    data_base64: Option<String>,
    count: Option<u32>,
    width: Option<u32>,
    collapsed: Option<bool>,
    online: Option<bool>,
    yielded: Option<bool>,
    status: Option<String>,
    threads: Option<Vec<RawThreadItem>>,
    thread_id: Option<String>,
    title: Option<String>,
    body: Option<String>,
    source: Option<String>,
    tag: Option<String>,
    active_thread_id: Option<String>,
    active_thread_title: Option<String>,
    query: Option<String>,
    thread_title: Option<String>,
    is_backfill: Option<bool>,
    captured_at_ms: Option<i64>,
    tz_offset_mins: Option<i32>,
    messages: Option<Vec<IncomingArchiveMessage>>,
    added: Option<usize>,
    scanned: Option<usize>,
    done: Option<bool>,
    reason: Option<String>,
    request_id: Option<u64>,
    thread_pk: Option<i64>,
    thread_key: Option<String>,
    message_id: Option<i64>,
    limit: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
struct ArchiveViewerIpcMessage {
    token: String,
    action: String,
    request_id: Option<u64>,
    service: Option<String>,
    filter_text: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    thread_pk: Option<i64>,
    before_id: Option<i64>,
    around_id: Option<i64>,
    query: Option<String>,
    has_media: Option<bool>,
    date_from: Option<String>,
    date_to: Option<String>,
    sha256: Option<String>,
    title: Option<String>,
    scope: Option<String>,
    format: Option<String>,
    tz_offset_mins: Option<i32>,
    media_save_enabled: Option<bool>,
    media_max_bytes: Option<u64>,
    thread_key: Option<String>,
    blocked: Option<bool>,
}

#[derive(Debug, Clone)]
enum ArchiveOverlayTarget {
    ActiveThread {
        service: ServiceId,
        thread_key: String,
        thread_title: String,
        around_id: Option<i64>,
        highlight_query: Option<String>,
    },
    ThreadPk {
        thread_pk: i64,
        around_id: Option<i64>,
        highlight_query: Option<String>,
    },
    AllThreads,
}

struct ArchiveOverlayRuntime {
    webview: WebView,
    ready: bool,
    pending_target: Option<ArchiveOverlayTarget>,
    viewed_thread: Option<(ServiceId, String, String)>,
    pending_highlight: Option<(Option<i64>, Vec<String>)>,
    prepend_req_ids: HashSet<u64>,
    append_search_req_ids: HashSet<u64>,
}

#[derive(Debug, Deserialize)]
struct ViewerIpcMessage {
    token: String,
    action: String,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImageViewerPayload {
    image_url: String,
    service_label: String,
    title: String,
    width: Option<u32>,
    height: Option<u32>,
    pinned: bool,
}

struct ImageViewerRuntime {
    window: Window,
    webview: WebView,
    image_id: String,
    file_path: PathBuf,
    title: String,
    service: ServiceId,
    pinned: bool,
    ordered_above: bool,
    user_moved: bool,
    was_cascaded: bool,
    last_programmatic_pos: Option<LogicalPosition<f64>>,
    suppress_moved_until: Option<Instant>,
    handed_to_preview: bool,
    ready: bool,
    needs_dimension_fit: bool,
    pending_payload: Option<ImageViewerPayload>,
    open_seq: u64,
}

struct ServiceRuntime {
    service: ServiceId,
    webview: WebView,
    mac_handles: Option<ServiceWebViewHandles>,
    offline_html: String,
    unread_count: u32,
    is_offline_page: bool,
    is_online: bool,
    has_committed_page: bool,
    expecting_manual_load: bool,
    deferred_load: bool,
    needs_bounds_sync: bool,
    is_logging_out: bool,
    overlay_yielded: bool,
    sidebar_collapsed: bool,
    archive_backfilling: bool,
    active_thread_key: Option<String>,
    active_thread_title: Option<String>,
    crash_timestamps: Vec<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TopbarUiState {
    active_tab: ViewTab,
    active_service: ServiceId,
    messenger_unread: u32,
    zalo_unread: u32,
    messenger_offline: bool,
    zalo_offline: bool,
}

impl TopbarUiState {
    fn from_runtimes(
        active_tab: ViewTab,
        active_service: ServiceId,
        messenger: &ServiceRuntime,
        zalo: &ServiceRuntime,
    ) -> Self {
        Self {
            active_tab,
            active_service,
            messenger_unread: messenger.unread_count,
            zalo_unread: zalo.unread_count,
            messenger_offline: messenger.is_offline_page || !messenger.is_online,
            zalo_offline: zalo.is_offline_page || !zalo.is_online,
        }
    }
}

fn should_update_topbar_state(
    last_state: &mut Option<TopbarUiState>,
    next: TopbarUiState,
    force: bool,
) -> bool {
    if !force && *last_state == Some(next) {
        return false;
    }
    *last_state = Some(next);
    true
}

fn compute_next_deadline(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

fn ensure_service_loaded(rt: &mut ServiceRuntime) -> bool {
    if !rt.deferred_load {
        return false;
    }
    rt.deferred_load = false;
    rt.expecting_manual_load = true;
    let _ = rt.webview.load_url(rt.service.home_url());
    true
}

fn sync_bounds_if_needed(rt: &mut ServiceRuntime, content_rect: Rect) {
    if rt.needs_bounds_sync {
        rt.needs_bounds_sync = false;
        let _ = rt.webview.set_bounds(content_rect);
    }
}

fn generate_ipc_token() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        if file.read_exact(&mut bytes).is_ok() {
            let mut hex = String::with_capacity(32);
            for byte in bytes {
                use std::fmt::Write as _;
                let _ = write!(&mut hex, "{byte:02x}");
            }
            return hex;
        }
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let stack_var = 0u8;
    let addr = (&stack_var as *const u8) as u64;
    let hi = (nanos >> 64) as u64 ^ (pid << 32) ^ addr;
    let lo = (nanos as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ addr.rotate_left(17);
    format!("{hi:016x}{lo:016x}")
}

fn render_offline_html(service: ServiceId, ipc_token: &str) -> String {
    let host_label = match service {
        ServiceId::Messenger => "facebook.com/messages",
        ServiceId::Zalo => "chat.zalo.me",
    };
    OFFLINE_HTML_TEMPLATE
        .replace("__IPC_TOKEN__", ipc_token)
        .replace("__SERVICE_NAME__", service.display_name())
        .replace("__SERVICE_ID__", service.as_str())
        .replace("__SERVICE_HOST__", host_label)
        .replace("__SERVICE_HOME_URL__", service.home_url())
}

fn decode_tray_icon() -> Result<TrayIconImage, Box<dyn std::error::Error>> {
    let decoder = png::Decoder::new(Cursor::new(TRAY_ICON_PNG));
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buf)?;
    let rgba = buf[..info.buffer_size()].to_vec();
    Ok(TrayIconImage::from_rgba(rgba, info.width, info.height)?)
}

fn compute_layout_rects_for_size(size: LogicalSize<f64>) -> (Rect, Rect) {
    let total_w = size.width.max(1.0);
    let total_h = size.height.max(1.0);
    let topbar_h = TOPBAR_HEIGHT.min(total_h);
    let content_h = (total_h - topbar_h).max(1.0);

    let topbar_rect = Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(total_w, topbar_h).into(),
    };
    let content_rect = Rect {
        position: LogicalPosition::new(0.0, topbar_h).into(),
        size: LogicalSize::new(total_w, content_h).into(),
    };
    (topbar_rect, content_rect)
}

fn compute_layout_rects(window: &Window) -> (Rect, Rect) {
    let scale = window.scale_factor();
    let size: LogicalSize<f64> = window.inner_size().to_logical(scale);
    compute_layout_rects_for_size(size)
}

#[derive(Debug, Clone, Copy)]
struct SidebarLayoutMetrics {
    base_width: u32,
    effective_width: u32,
    zoom_level: f64,
}

fn compute_sidebar_metrics(
    messenger_sidebar_width: Option<u32>,
    zoom_level: f64,
) -> SidebarLayoutMetrics {
    let base_width = messenger_sidebar_width.unwrap_or(DEFAULT_SIDEBAR_WIDTH);
    SidebarLayoutMetrics {
        base_width,
        effective_width: effective_sidebar_width(messenger_sidebar_width, zoom_level),
        zoom_level,
    }
}

fn compute_unified_sidebar_rect_for_size(
    size: LogicalSize<f64>,
    metrics: SidebarLayoutMetrics,
) -> (Rect, bool) {
    let total_w = size.width.max(1.0);
    let total_h = size.height.max(1.0);
    let topbar_h = TOPBAR_HEIGHT.min(total_h);
    let content_h = (total_h - topbar_h).max(1.0);
    // Match Zalo's CSS-pixel `(targetSidebarX + 360)` threshold at every zoom level so the
    // Unified overlay auto-hides before Zalo reverts its sidebar width and never overhangs.
    let min_total_w = (((metrics.base_width + 360) as f64) * metrics.zoom_level)
        .max((metrics.effective_width + 360) as f64);
    let can_show = total_w >= min_total_w;
    // +1px so unified sidebar's 1px border-right lands on exact pixel column [effective_width, effective_width + 1).
    let overlay_w = ((metrics.effective_width + 1) as f64).min(total_w);

    let rect = Rect {
        position: LogicalPosition::new(0.0, topbar_h).into(),
        size: LogicalSize::new(overlay_w, content_h).into(),
    };
    (rect, can_show)
}

fn compute_unified_sidebar_rect(window: &Window, metrics: SidebarLayoutMetrics) -> (Rect, bool) {
    let scale = window.scale_factor();
    let size: LogicalSize<f64> = window.inner_size().to_logical(scale);
    compute_unified_sidebar_rect_for_size(size, metrics)
}

fn compute_archive_overlay_rect_for_size(
    size: LogicalSize<f64>,
    active_tab: ViewTab,
    metrics: SidebarLayoutMetrics,
    unified_blocked: bool,
) -> Rect {
    let total_w = size.width.max(1.0);
    let total_h = size.height.max(1.0);
    let topbar_h = TOPBAR_HEIGHT.min(total_h);
    let content_h = (total_h - topbar_h).max(1.0);

    let (unified_rect, can_show) = compute_unified_sidebar_rect_for_size(size, metrics);
    if active_tab == ViewTab::Unified && can_show && !unified_blocked {
        let overlay_w = match unified_rect.size {
            wry::dpi::Size::Logical(ls) => ls.width,
            wry::dpi::Size::Physical(ps) => ps.width as f64,
        };
        let x = overlay_w.min(total_w);
        let w = (total_w - x).max(1.0);
        Rect {
            position: LogicalPosition::new(x, topbar_h).into(),
            size: LogicalSize::new(w, content_h).into(),
        }
    } else {
        Rect {
            position: LogicalPosition::new(0.0, topbar_h).into(),
            size: LogicalSize::new(total_w, content_h).into(),
        }
    }
}

fn compute_archive_overlay_rect(
    window: &Window,
    active_tab: ViewTab,
    metrics: SidebarLayoutMetrics,
    unified_blocked: bool,
) -> Rect {
    let scale = window.scale_factor();
    let size: LogicalSize<f64> = window.inner_size().to_logical(scale);
    compute_archive_overlay_rect_for_size(size, active_tab, metrics, unified_blocked)
}

fn is_ipc_origin_allowed(service: ServiceId, action: &str, uri: &str) -> bool {
    let is_blank = uri.is_empty() || uri == "about:blank";
    match action {
        "retry" => is_blank || is_service_trusted_origin(service, uri),
        "logout"
        | "open_external"
        | "unread_count"
        | "connection_state"
        | "threads_snapshot"
        | "overlay_yield"
        | "notify"
        | "open_image_preview"
        | "archive_messages_batch"
        | "archive_backfill_status"
        | "active_thread_changed"
        | "open_inline_archive" => is_service_trusted_origin(service, uri),
        "sidebar_width" => {
            service == ServiceId::Messenger && is_service_trusted_origin(service, uri)
        }
        _ => false,
    }
}

fn debug_log_enabled() -> bool {
    std::env::var_os("CHATHUB_DEBUG").is_some()
}

struct ServiceLaunchOptions {
    is_smoke_test: bool,
    visible: bool,
    load_immediately: bool,
}

struct UnifiedOverlayRuntime {
    webview: WebView,
    ready: bool,
    visible: bool,
    scrapers_enabled: Option<bool>,
    aggregator: UnifiedAggregator,
    last_snapshot: Option<UnifiedSnapshotPayload>,
}

fn should_navigate_new_window_in_app(service: ServiceId, url: &str) -> bool {
    service == ServiceId::Messenger
        && (url.starts_with("https://") || url.starts_with("http://"))
        && is_allowed_in_app_url(url)
}

type DownloadQueueMap = Arc<Mutex<HashMap<String, VecDeque<(String, PathBuf)>>>>;

fn build_service_runtime(
    window: &Window,
    content_rect: Rect,
    service: ServiceId,
    ipc_token: &str,
    launch: ServiceLaunchOptions,
    proxy: &EventLoopProxy<UserEvent>,
) -> Result<ServiceRuntime, Box<dyn std::error::Error>> {
    let init_template = match service {
        ServiceId::Messenger => MESSENGER_INJECT_TEMPLATE,
        ServiceId::Zalo => ZALO_INJECT_TEMPLATE,
    };
    let init_script = init_template.replace("__IPC_TOKEN__", ipc_token);
    let offline_html = render_offline_html(service, ipc_token);

    let deferred_load = !launch.is_smoke_test && !launch.load_immediately;
    let initial_url = if launch.is_smoke_test || deferred_load {
        "about:blank"
    } else {
        service.home_url()
    };

    let nav_proxy = proxy.clone();
    let new_win_proxy = proxy.clone();
    let load_proxy = proxy.clone();
    let ipc_proxy = proxy.clone();
    let dl_start_proxy = proxy.clone();
    let dl_complete_proxy = proxy.clone();
    let expected_token = ipc_token.to_string();
    let download_names: DownloadQueueMap = Arc::new(Mutex::new(HashMap::new()));
    let dl_start_names = download_names.clone();

    let builder = WebViewBuilder::new()
        .with_bounds(content_rect)
        .with_user_agent(SAFARI_USER_AGENT)
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        .with_url(initial_url)
        .with_initialization_script(&init_script)
        .with_navigation_handler(move |url| {
            let debug = debug_log_enabled();
            if is_allowed_in_app_url_for(service, &url) {
                if debug {
                    eprintln!("[chathub:{:?}] NAV ALLOW {url}", service);
                }
                return true;
            }
            if service == ServiceId::Messenger && is_facebook_home_redirect(&url) {
                if debug {
                    eprintln!("[chathub:{:?}] NAV HOME_REDIRECT {url}", service);
                }
                let _ = nav_proxy.send_event(UserEvent::Navigate(
                    ServiceId::Messenger,
                    MESSENGER_URL.to_string(),
                ));
                return false;
            }
            if debug {
                eprintln!("[chathub:{:?}] NAV BLOCK {url}", service);
            }
            false
        })
        .with_new_window_req_handler(move |url, _features| {
            let allow_call = match service {
                ServiceId::Messenger => is_call_popup_url(&url),
                ServiceId::Zalo => is_zalo_call_popup_url(&url),
            };
            if allow_call {
                return NewWindowResponse::Allow;
            }
            if is_service_download_url(service, &url) {
                let _ = new_win_proxy.send_event(UserEvent::DownloadUrl(service, url));
                return NewWindowResponse::Deny;
            }
            if should_navigate_new_window_in_app(service, &url) {
                let _ = new_win_proxy.send_event(UserEvent::Navigate(ServiceId::Messenger, url));
                return NewWindowResponse::Deny;
            }
            if let Some(ext) = safe_external_url_for(service, &url) {
                let _ = open::that_detached(ext);
            }
            NewWindowResponse::Deny
        })
        .with_download_started_handler(move |url, path| {
            if !is_allowed_download_url(service, &url) {
                return false;
            }
            let raw_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("download")
                .to_string();
            let safe_dest = reserve_download_destination(&raw_name);
            let file_label = safe_dest
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("download")
                .to_string();
            if let Ok(mut map) = dl_start_names.lock() {
                let total_entries: usize = map.values().map(VecDeque::len).sum();
                if total_entries >= MAX_TRACKED_DOWNLOAD_ENTRIES {
                    if let Some(oldest_key) = map.keys().next().cloned() {
                        if let Some(queue) = map.get_mut(&oldest_key) {
                            if let Some((_, stale_path)) = queue.pop_front() {
                                release_download_destination(&stale_path);
                            }
                            if queue.is_empty() {
                                map.remove(&oldest_key);
                            }
                        }
                    }
                }
                map.entry(url)
                    .or_default()
                    .push_back((file_label, safe_dest.clone()));
            }
            *path = safe_dest;
            let _ = dl_start_proxy.send_event(UserEvent::UserDownloadStarted);
            true
        })
        .with_download_completed_handler(move |url, completed_path, success| {
            let entry = download_names.lock().ok().and_then(|mut map| {
                let popped = map.get_mut(&url).and_then(VecDeque::pop_front);
                if map.get(&url).is_some_and(VecDeque::is_empty) {
                    map.remove(&url);
                }
                popped
            });
            let filename = entry.map(|(label, reserved_path)| {
                release_download_destination(&reserved_path);
                label
            });
            if let Some(p) = completed_path {
                release_download_destination(&p);
            }
            let _ = dl_complete_proxy.send_event(UserEvent::DownloadCompleted {
                service,
                filename,
                success,
            });
        })
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = load_proxy.send_event(UserEvent::PageLoadFinished { service, url });
            }
        })
        .with_ipc_handler(move |req| {
            if req.body().len() > MAX_IPC_BODY_BYTES {
                return;
            }
            let origin_uri = req.uri().to_string();
            if let Ok(msg) = serde_json::from_str::<IpcMessage>(req.body()) {
                if msg.token != expected_token {
                    return;
                }
                if !is_ipc_origin_allowed(service, &msg.action, &origin_uri) {
                    return;
                }
                match msg.action.as_str() {
                    "logout" => {
                        let _ = ipc_proxy.send_event(UserEvent::LogoutRequested(service));
                    }
                    "retry" => {
                        let _ = ipc_proxy.send_event(UserEvent::RetryLoad(service));
                    }
                    "open_external" => {
                        if let Some(url) = msg.url {
                            let _ = ipc_proxy.send_event(UserEvent::OpenExternal(service, url));
                        }
                    }
                    "unread_count" => {
                        if let Some(count) = msg.count {
                            let _ =
                                ipc_proxy.send_event(UserEvent::UnreadCountChanged(service, count));
                        }
                    }
                    "sidebar_width" => {
                        if service == ServiceId::Messenger {
                            let collapsed = msg.collapsed.unwrap_or(false);
                            let width = msg.width.unwrap_or(0);
                            if (collapsed && width <= 220)
                                || (!collapsed && (220..=520).contains(&width))
                            {
                                let _ = ipc_proxy.send_event(UserEvent::SidebarWidthChanged {
                                    width,
                                    collapsed,
                                });
                            }
                        }
                    }
                    "connection_state" => {
                        if let Some(online) = msg.online {
                            let _ = ipc_proxy.send_event(UserEvent::ConnectionStateChanged {
                                service,
                                online,
                            });
                        }
                    }
                    "threads_snapshot" => {
                        let threads = msg.threads.unwrap_or_default();
                        let status = ServiceFeedStatus::from_str_opt(msg.status.as_deref());
                        if debug_log_enabled() {
                            eprintln!(
                                "[chathub:{service:?}] SNAPSHOT status={status:?} count={} diag={}",
                                threads.len(),
                                msg.query.as_deref().unwrap_or("")
                            );
                        }
                        let _ = ipc_proxy.send_event(UserEvent::ThreadsSnapshot {
                            service,
                            threads,
                            status,
                        });
                    }
                    "overlay_yield" => {
                        if let Some(yielded) = msg.yielded {
                            let _ = ipc_proxy.send_event(UserEvent::OverlayYieldChanged {
                                service,
                                yielded,
                            });
                        }
                    }
                    "notify" => {
                        let source = notify::NotificationSource::from_str_opt(msg.source.as_deref());
                        if debug_log_enabled() {
                            eprintln!("[chathub:{service:?}] NOTIFY source={source:?}");
                        }
                        let _ = ipc_proxy.send_event(UserEvent::IncomingNotification(
                            notify::IncomingNotification {
                                service,
                                source,
                                title: msg.title.unwrap_or_default(),
                                body: msg.body.unwrap_or_default(),
                                thread_id: msg.thread_id,
                                tag: msg.tag,
                                active_thread_id: msg.active_thread_id,
                                active_thread_title: msg.active_thread_title,
                            },
                        ));
                    }
                    "open_image_preview" => {
                        let title_hint = msg.title.and_then(|t| {
                            let clean: String = t
                                .chars()
                                .filter(|c| !c.is_control())
                                .take(96)
                                .collect();
                            let trimmed = clean.trim().to_string();
                            if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed)
                            }
                        });
                        if let Some(data_b64) = msg.data_base64.filter(|s| !s.trim().is_empty()) {
                            let _ = ipc_proxy.send_event(UserEvent::OpenImagePreview {
                                service,
                                source: ImagePreviewSource::Base64(data_b64),
                                title_hint,
                            });
                        } else if let Some(url) = msg.url {
                            if is_allowed_image_preview_url(service, &url) {
                                let _ = ipc_proxy.send_event(UserEvent::OpenImagePreview {
                                    service,
                                    source: ImagePreviewSource::RemoteUrl(url),
                                    title_hint,
                                });
                            }
                        }
                    }
                    "archive_messages_batch" => {
                        let thread_key = msg.thread_id.unwrap_or_default().trim().to_string();
                        let mut messages = msg.messages.unwrap_or_default();
                        if !thread_key.is_empty() && !messages.is_empty() {
                            if messages.len() > MAX_BATCH_MESSAGES {
                                messages.truncate(MAX_BATCH_MESSAGES);
                            }
                            if debug_log_enabled() {
                                eprintln!(
                                    "[chathub:{service:?}] ARCHIVE_BATCH count={} backfill={}",
                                    messages.len(),
                                    msg.is_backfill.unwrap_or(false)
                                );
                            }
                            let _ = ipc_proxy.send_event(UserEvent::ArchiveMessagesBatch(
                                IncomingArchiveBatch {
                                    service,
                                    thread_key,
                                    thread_title: msg.thread_title.unwrap_or_default(),
                                    is_backfill: msg.is_backfill.unwrap_or(false),
                                    captured_at_ms: msg.captured_at_ms.unwrap_or(0),
                                    tz_offset_mins: msg.tz_offset_mins.unwrap_or(0),
                                    messages,
                                },
                            ));
                        }
                    }
                    "archive_backfill_status" => {
                        let _ = ipc_proxy.send_event(UserEvent::ArchiveBackfillStatus {
                            service,
                            thread_id: msg.thread_id.unwrap_or_default(),
                            added: msg.added.unwrap_or(0),
                            scanned: msg.scanned.unwrap_or(0),
                            done: msg.done.unwrap_or(false),
                            reason: msg.reason.unwrap_or_default(),
                        });
                    }
                    "active_thread_changed" => {
                        let thread_id = msg.thread_id.unwrap_or_default().trim().to_string();
                        let thread_title = msg.thread_title.unwrap_or_default().trim().to_string();
                        let _ = ipc_proxy.send_event(UserEvent::ActiveThreadChanged {
                            service,
                            thread_id,
                            thread_title,
                        });
                    }
                    "open_inline_archive" => {
                        let thread_id = msg.thread_id.unwrap_or_default().trim().to_string();
                        let thread_title = msg.thread_title.unwrap_or_default().trim().to_string();
                        let _ = ipc_proxy.send_event(UserEvent::OpenInlineArchive {
                            service,
                            thread_id,
                            thread_title,
                        });
                    }
                    _ => {}
                }
            }
        });

    #[cfg(target_os = "macos")]
    let builder = {
        let crash_proxy = proxy.clone();
        builder
            .with_data_store_identifier(service.data_store_identifier())
            .with_on_web_content_process_terminate_handler(move || {
                let _ = crash_proxy.send_event(UserEvent::WebContentTerminated(service));
            })
    };

    let webview = builder.build_as_child(window)?;
    let _ = webview.set_visible(launch.visible);

    let fail_proxy = proxy.clone();
    let mac_dl_proxy = proxy.clone();
    let mac_preview_proxy = proxy.clone();
    let mac_archive_media_proxy = proxy.clone();
    let mac_handles = install_mac_delegates(
        &webview,
        service,
        Box::new(move |svc, provisional, _code, _desc| {
            let _ = fail_proxy.send_event(UserEvent::NavigationFailed {
                service: svc,
                provisional,
            });
        }),
        Box::new(move |svc, filename, success| {
            let _ = mac_dl_proxy.send_event(UserEvent::DownloadCompleted {
                service: svc,
                filename,
                success,
            });
        }),
        Box::new(move |result| {
            let _ = mac_preview_proxy.send_event(UserEvent::PreviewDownloadCompleted(result));
        }),
        Box::new(move |result| {
            let _ = mac_archive_media_proxy
                .send_event(UserEvent::ArchiveMediaDownloadCompleted(result));
        }),
    );

    Ok(ServiceRuntime {
        service,
        webview,
        mac_handles,
        offline_html,
        unread_count: 0,
        is_offline_page: false,
        is_online: true,
        has_committed_page: false,
        expecting_manual_load: !launch.is_smoke_test && !deferred_load,
        deferred_load,
        needs_bounds_sync: false,
        is_logging_out: false,
        overlay_yielded: false,
        sidebar_collapsed: false,
        archive_backfilling: false,
        active_thread_key: None,
        active_thread_title: None,
        crash_timestamps: Vec::new(),
    })
}

fn sync_topbar_ui(
    topbar_webview: &WebView,
    last_state: &mut Option<TopbarUiState>,
    active_tab: ViewTab,
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
    force: bool,
) {
    let next = TopbarUiState::from_runtimes(active_tab, active_service, messenger, zalo);
    if !should_update_topbar_state(last_state, next, force) {
        return;
    }
    let script = format!(
        "window.__chathubUpdateState && window.__chathubUpdateState({{activeTab:{:?},activeService:{:?},messengerUnread:{},zaloUnread:{},messengerOffline:{},zaloOffline:{}}});",
        next.active_tab.as_str(),
        next.active_service.as_str(),
        next.messenger_unread,
        next.zalo_unread,
        next.messenger_offline,
        next.zalo_offline,
    );
    let _ = topbar_webview.evaluate_script(&script);
}

fn sync_unified_sidebar_data(
    unified: &mut UnifiedOverlayRuntime,
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
    force: bool,
) {
    if !unified.ready {
        return;
    }
    let payload = unified.aggregator.build_snapshot(
        active_service,
        messenger.unread_count,
        zalo.unread_count,
    );
    if !force && unified.last_snapshot.as_ref() == Some(&payload) {
        return;
    }
    if let Ok(json) = serde_json::to_string(&payload) {
        unified.last_snapshot = Some(payload);
        let script =
            format!("window.__chathubRenderUnified && window.__chathubRenderUnified({json});");
        let _ = unified.webview.evaluate_script(&script);
    }
}

fn effective_sidebar_width(messenger_sidebar_width: Option<u32>, zoom_level: f64) -> u32 {
    let base = messenger_sidebar_width.unwrap_or(DEFAULT_SIDEBAR_WIDTH) as f64;
    (base * zoom_level).round().clamp(240.0, 680.0) as u32
}

fn should_enable_unified_scrapers(
    window: &Window,
    active_tab: ViewTab,
    metrics: SidebarLayoutMetrics,
    active_collapsed: bool,
) -> bool {
    if active_tab != ViewTab::Unified || !is_app_window_visible(window) || active_collapsed {
        return false;
    }
    let (_, can_show) = compute_unified_sidebar_rect(window, metrics);
    can_show
}

fn should_enable_unified_scrapers_for_size(
    window: &Window,
    size: LogicalSize<f64>,
    active_tab: ViewTab,
    metrics: SidebarLayoutMetrics,
    active_collapsed: bool,
) -> bool {
    if active_tab != ViewTab::Unified || !is_app_window_visible(window) || active_collapsed {
        return false;
    }
    let (_, can_show) = compute_unified_sidebar_rect_for_size(size, metrics);
    can_show
}

fn sync_unified_service_scrapers(
    unified: &mut UnifiedOverlayRuntime,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
    enabled: bool,
    force: bool,
) {
    if !force && unified.scrapers_enabled == Some(enabled) {
        return;
    }
    unified.scrapers_enabled = Some(enabled);
    let script =
        format!("window.__chathubSetUnifiedActive && window.__chathubSetUnifiedActive({enabled});");
    if !messenger.deferred_load {
        let _ = messenger.webview.evaluate_script(&script);
    }
    if !zalo.deferred_load {
        let _ = zalo.webview.evaluate_script(&script);
    }
}

fn sync_unified_overlay_for_rect(
    unified: &mut UnifiedOverlayRuntime,
    overlay_rect: Rect,
    can_show: bool,
    active_tab: ViewTab,
    active_blocked: bool,
) {
    let should_show = active_tab == ViewTab::Unified && can_show && !active_blocked;
    if should_show {
        let _ = unified.webview.set_bounds(overlay_rect);
    }
    if unified.visible != should_show {
        unified.visible = should_show;
        let _ = unified.webview.set_visible(should_show);
    }
}

fn sync_unified_overlay(
    window: &Window,
    unified: &mut UnifiedOverlayRuntime,
    active_tab: ViewTab,
    active_blocked: bool,
    metrics: SidebarLayoutMetrics,
) {
    let (overlay_rect, can_show) = compute_unified_sidebar_rect(window, metrics);
    sync_unified_overlay_for_rect(unified, overlay_rect, can_show, active_tab, active_blocked);
}

fn is_active_service_collapsed(
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
) -> bool {
    match active_service {
        ServiceId::Messenger => messenger.sidebar_collapsed,
        ServiceId::Zalo => zalo.sidebar_collapsed,
    }
}

fn is_active_service_overlay_blocked(
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
) -> bool {
    let rt = match active_service {
        ServiceId::Messenger => messenger,
        ServiceId::Zalo => zalo,
    };
    rt.overlay_yielded || rt.sidebar_collapsed || rt.is_offline_page
}

fn maybe_switch_away_from_offline_service(
    window: &Window,
    active_tab: ViewTab,
    active_service: &mut ServiceId,
    failed_service: ServiceId,
    messenger: &mut ServiceRuntime,
    zalo: &mut ServiceRuntime,
) -> bool {
    if active_tab != ViewTab::Unified || *active_service != failed_service {
        return false;
    }
    let other_ready = match failed_service {
        ServiceId::Messenger => {
            !zalo.is_offline_page && zalo.has_committed_page && !zalo.deferred_load
        }
        ServiceId::Zalo => {
            !messenger.is_offline_page && messenger.has_committed_page && !messenger.deferred_load
        }
    };
    if !other_ready {
        return false;
    }
    let next_service = match failed_service {
        ServiceId::Messenger => ServiceId::Zalo,
        ServiceId::Zalo => ServiceId::Messenger,
    };
    *active_service = next_service;
    let (_, content_rect) = compute_layout_rects(window);
    match next_service {
        ServiceId::Messenger => {
            sync_bounds_if_needed(messenger, content_rect);
            let _ = messenger.webview.set_visible(true);
            let _ = zalo.webview.set_visible(false);
            let _ = messenger.webview.focus();
        }
        ServiceId::Zalo => {
            sync_bounds_if_needed(zalo, content_rect);
            let _ = zalo.webview.set_visible(true);
            let _ = messenger.webview.set_visible(false);
            let _ = zalo.webview.focus();
        }
    }
    true
}

fn sync_single_service_active_state(
    window: &Window,
    active_tab: ViewTab,
    active_service: ServiceId,
    rt: &ServiceRuntime,
) {
    if rt.deferred_load {
        return;
    }
    let active = (active_service == rt.service || active_tab == ViewTab::Unified)
        && is_app_window_visible(window);
    let script = format!("window.__chathubSetActive && window.__chathubSetActive({active});");
    let _ = rt.webview.evaluate_script(&script);
}

fn sync_service_active_states(
    window: &Window,
    active_tab: ViewTab,
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
) {
    sync_single_service_active_state(window, active_tab, active_service, messenger);
    sync_single_service_active_state(window, active_tab, active_service, zalo);
}

fn sync_zalo_sidebar_width(zalo: &ServiceRuntime, width: Option<u32>) {
    if zalo.deferred_load {
        return;
    }
    if let Some(w) = width {
        let script =
            format!("window.__chathubSetSidebarWidth && window.__chathubSetSidebarWidth({w});");
        let _ = zalo.webview.evaluate_script(&script);
    }
}

fn sync_badge_and_tooltip(
    tray_icon: &tray_icon::TrayIcon,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
) {
    let total = messenger.unread_count.saturating_add(zalo.unread_count);
    let badge = dock::format_unread_badge(total);
    dock::set_dock_badge(badge.as_deref());
    let tooltip = dock::format_tray_tooltip(messenger.unread_count, zalo.unread_count);
    let _ = tray_icon.set_tooltip(Some(tooltip));
}

fn is_app_window_visible(window: &Window) -> bool {
    window.is_visible() && !window.is_minimized() && !is_nsapp_hidden()
}

fn sync_tray_toggle_label(window: &Window, tray_toggle_item: &tray_icon::menu::MenuItem) {
    if is_app_window_visible(window) {
        tray_toggle_item.set_text("Ẩn ChatHub");
    } else {
        tray_toggle_item.set_text("Hiện ChatHub");
    }
}

fn build_viewer_window_title(service: ServiceId, title_hint: Option<&str>) -> String {
    if let Some(hint) = title_hint.map(str::trim).filter(|s| !s.is_empty()) {
        format!("{hint} — {} · ChatHub", service.display_name())
    } else {
        format!("Ảnh {} — ChatHub", service.display_name())
    }
}

fn build_viewer_save_name(service: ServiceId, window_title: &str) -> String {
    let default_title = format!("Ảnh {} — ChatHub", service.display_name());
    if window_title != default_title {
        let suffix = format!(" — {} · ChatHub", service.display_name());
        if let Some(stem) = window_title.strip_suffix(&suffix) {
            let trimmed = stem.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    format!("chathub-{}", service.as_str())
}

fn remove_viewer_cache_entry(
    registry: &PreviewProtocolRegistry,
    image_id: &str,
    file_path: &Path,
    handed_to_preview: bool,
) {
    if let Ok(mut map) = registry.lock() {
        map.remove(image_id);
    }
    if !handed_to_preview {
        let _ = std::fs::remove_file(file_path);
    }
}

fn eval_viewer_load_image(webview: &WebView, payload: &ImageViewerPayload) {
    if let Ok(json) = serde_json::to_string(payload) {
        let script =
            format!("window.__chathubLoadImage && window.__chathubLoadImage({json});");
        let _ = webview.evaluate_script(&script);
    }
}

fn eval_viewer_toast(webview: &WebView, message: &str, is_error: bool) {
    if let Ok(msg_json) = serde_json::to_string(message) {
        let script = format!(
            "window.__chathubShowToast && window.__chathubShowToast({msg_json}, {is_error});"
        );
        let _ = webview.evaluate_script(&script);
    }
}

fn main_window_monitor_and_bounds(window: &Window) -> (Option<MonitorRect>, Option<MonitorRect>) {
    let monitor = window.current_monitor().map(|m| monitor_rect_from_handle(&m));
    let scale = window.scale_factor();
    let size: LogicalSize<f64> = window.inner_size().to_logical(scale);
    let bounds = window.outer_position().ok().map(|p| {
        let lp: LogicalPosition<f64> = p.to_logical(scale);
        MonitorRect {
            x: lp.x,
            y: lp.y,
            width: size.width,
            height: size.height,
        }
    });
    (monitor, bounds)
}

const VIEWER_PROGRAMMATIC_MOVE_GRACE: Duration = Duration::from_millis(120);

fn resize_and_position_existing_viewer(
    rt: &mut ImageViewerRuntime,
    new_size: LogicalSize<f64>,
    main_window: &Window,
    keep_cascade_pos: bool,
) {
    let monitor_rect = rt
        .window
        .current_monitor()
        .or_else(|| main_window.current_monitor())
        .map(|m| monitor_rect_from_handle(&m));
    let (_, main_bounds) = main_window_monitor_and_bounds(main_window);
    let cur_pos = rt.window.outer_position().ok().map(|phys| {
        let scale = rt.window.scale_factor();
        phys.to_logical::<f64>(scale)
    });

    let should_keep_pos = rt.user_moved || (keep_cascade_pos && rt.was_cascaded);
    let target_pos = if should_keep_pos {
        cur_pos.map(|p| clamp_position_to_monitor(p, new_size, monitor_rect))
    } else {
        if !keep_cascade_pos {
            rt.was_cascaded = false;
        }
        Some(compute_initial_or_cascade_position(
            new_size,
            main_bounds,
            None,
            monitor_rect,
        ))
    };

    // Record programmatic intent BEFORE `set_inner_size` so any Cocoa `windowDidMove:`
    // emitted during resize/reposition never falsely marks `user_moved = true`.
    rt.suppress_moved_until = Some(Instant::now() + VIEWER_PROGRAMMATIC_MOVE_GRACE);
    if let Some(pos) = target_pos {
        rt.last_programmatic_pos = Some(pos);
    }

    rt.window.set_inner_size(new_size);

    if let Some(pos) = target_pos {
        let needs_move = !should_keep_pos
            || cur_pos.is_none_or(|c| (pos.x - c.x).abs() > 1.0 || (pos.y - c.y).abs() > 1.0);
        if needs_move {
            rt.window.set_outer_position(pos);
        }
    }

    if let Ok(phys) = rt.window.outer_position() {
        let scale = rt.window.scale_factor();
        rt.last_programmatic_pos = Some(phys.to_logical::<f64>(scale));
    }
}

struct ImageViewerStore {
    viewers: HashMap<WindowId, ImageViewerRuntime>,
    registry: PreviewProtocolRegistry,
    viewer_html: String,
    ipc_token: String,
    next_open_seq: u64,
}

impl ImageViewerStore {
    fn new(viewer_html: String, ipc_token: String) -> Self {
        Self {
            viewers: HashMap::new(),
            registry: Arc::new(Mutex::new(HashMap::new())),
            viewer_html,
            ipc_token,
            next_open_seq: 0,
        }
    }

    fn close_viewer(&mut self, window_id: WindowId, main_window: &Window) {
        if let Some(rt) = self.viewers.remove(&window_id) {
            detach_viewer_window_from_parent(&rt.window, main_window);
            remove_viewer_cache_entry(
                &self.registry,
                &rt.image_id,
                &rt.file_path,
                rt.handed_to_preview,
            );
            drop(rt);
            if is_app_window_visible(main_window) {
                main_window.set_focus();
            }
        }
    }

    fn shutdown_all(&mut self, main_window: &Window, clean_cache_dir: bool) {
        for (_, rt) in self.viewers.drain() {
            detach_viewer_window_from_parent(&rt.window, main_window);
            remove_viewer_cache_entry(&self.registry, &rt.image_id, &rt.file_path, false);
        }
        if let Ok(mut map) = self.registry.lock() {
            map.clear();
        }
        if clean_cache_dir {
            cleanup_preview_cache_dir();
        }
    }

    fn open_validated(
        &mut self,
        validated: ValidatedPreviewImage,
        service: ServiceId,
        title_hint: Option<String>,
        event_loop_target: &EventLoopWindowTarget<UserEvent>,
        main_window: &Window,
        proxy: &EventLoopProxy<UserEvent>,
    ) {
        if let Ok(mut map) = self.registry.lock() {
            map.insert(
                validated.image_id.clone(),
                PreviewEntry {
                    path: validated.file_path.clone(),
                    mime: validated.format.mime_type(),
                },
            );
        } else {
            let _ = std::fs::remove_file(&validated.file_path);
            return;
        }

        let title = build_viewer_window_title(service, title_hint.as_deref());
        let image_url = format!("{PREVIEW_PROTOCOL_SCHEME}://localhost/image/{}", validated.image_id);
        let needs_dimension_fit = validated.width.is_none() || validated.height.is_none();

        // Reuse an unpinned viewer if one exists; otherwise if MAX_VIEWER_WINDOWS is reached,
        // recycle the oldest viewer so we never silently fail or leak windows.
        let reuse_id = self
            .viewers
            .iter()
            .filter(|(_, rt)| !rt.pinned)
            .max_by_key(|(_, rt)| rt.open_seq)
            .map(|(&id, _)| id)
            .or_else(|| {
                if self.viewers.len() >= MAX_VIEWER_WINDOWS {
                    self.viewers
                        .iter()
                        .min_by_key(|(_, rt)| rt.open_seq)
                        .map(|(&id, _)| id)
                } else {
                    None
                }
            });

        self.next_open_seq = self.next_open_seq.wrapping_add(1);
        let open_seq = self.next_open_seq;

        if let Some(target_id) = reuse_id {
            if let Some(rt) = self.viewers.get_mut(&target_id) {
                remove_viewer_cache_entry(
                    &self.registry,
                    &rt.image_id,
                    &rt.file_path,
                    rt.handed_to_preview,
                );
                rt.image_id = validated.image_id;
                rt.file_path = validated.file_path;
                rt.title = title.clone();
                rt.service = service;
                rt.handed_to_preview = false;
                rt.needs_dimension_fit = needs_dimension_fit;
                rt.open_seq = open_seq;

                let monitor_handle = rt
                    .window
                    .current_monitor()
                    .or_else(|| main_window.current_monitor());
                let new_size = compute_viewer_window_size(
                    validated.width,
                    validated.height,
                    monitor_handle.as_ref(),
                );
                resize_and_position_existing_viewer(rt, new_size, main_window, false);
                rt.window.set_title(&title);

                let payload = ImageViewerPayload {
                    image_url,
                    service_label: service.display_name().to_string(),
                    title,
                    width: validated.width,
                    height: validated.height,
                    pinned: rt.pinned,
                };
                if rt.ready {
                    eval_viewer_load_image(&rt.webview, &payload);
                } else {
                    rt.pending_payload = Some(payload);
                }

                if rt.window.is_minimized() {
                    rt.window.set_minimized(false);
                }
                sync_viewer_window_stage_manager(
                    &rt.window,
                    main_window,
                    rt.pinned,
                    is_app_window_visible(main_window),
                );
                rt.ordered_above = true;
                rt.window.set_visible(true);
                rt.window.set_focus();
                let _ = rt.webview.focus();
                return;
            }
        }

        let last_viewer_pos = self
            .viewers
            .values()
            .max_by_key(|rt| rt.open_seq)
            .and_then(|rt| {
                let scale = rt.window.scale_factor();
                rt.window
                    .outer_position()
                    .ok()
                    .map(|p| p.to_logical::<f64>(scale))
            });
        let was_cascaded = last_viewer_pos.is_some();
        let (mon_rect, main_bounds) = main_window_monitor_and_bounds(main_window);
        let win_size =
            compute_viewer_window_size_for_bounds(validated.width, validated.height, mon_rect);
        let win_pos =
            compute_initial_or_cascade_position(win_size, main_bounds, last_viewer_pos, mon_rect);

        let viewer_window = match WindowBuilder::new()
            .with_title(&title)
            .with_inner_size(win_size)
            .with_min_inner_size(LogicalSize::new(VIEWER_MIN_WIDTH, VIEWER_MIN_HEIGHT))
            .with_position(win_pos)
            .with_visible(false)
            .build(event_loop_target)
        {
            Ok(w) => w,
            Err(_) => {
                remove_viewer_cache_entry(
                    &self.registry,
                    &validated.image_id,
                    &validated.file_path,
                    false,
                );
                return;
            }
        };

        let viewer_win_id = viewer_window.id();
        let proto_html = self.viewer_html.clone();
        let proto_registry = self.registry.clone();
        let ipc_proxy = proxy.clone();
        let expected_token = self.ipc_token.clone();

        let viewer_webview = match WebViewBuilder::new()
            .with_incognito(true)
            .with_accept_first_mouse(true)
            .with_custom_protocol(
                PREVIEW_PROTOCOL_SCHEME.to_string(),
                move |_webview_id, request| {
                    if request.uri().host() != Some("localhost") {
                        return wry::http::Response::builder()
                            .status(wry::http::StatusCode::FORBIDDEN)
                            .header(wry::http::header::CACHE_CONTROL, "no-store")
                            .body(std::borrow::Cow::Borrowed(&b"forbidden"[..]))
                            .unwrap_or_else(|_| {
                                wry::http::Response::new(std::borrow::Cow::Borrowed(
                                    &b"forbidden"[..],
                                ))
                            });
                    }
                    build_protocol_response(request.uri().path(), &proto_html, &proto_registry)
                },
            )
            .with_url(PREVIEW_VIEWER_URL)
            .with_navigation_handler(|url| is_viewer_ipc_origin_allowed(&url))
            .with_new_window_req_handler(|_url, _features| NewWindowResponse::Deny)
            .with_ipc_handler(move |req| {
                if req.body().len() > MAX_VIEWER_IPC_BODY_BYTES {
                    return;
                }
                if !is_viewer_ipc_origin_allowed(&req.uri().to_string()) {
                    return;
                }
                let Ok(msg) = serde_json::from_str::<ViewerIpcMessage>(req.body()) else {
                    return;
                };
                if msg.token != expected_token {
                    return;
                }
                match msg.action.as_str() {
                    "ready" => {
                        let _ = ipc_proxy.send_event(UserEvent::ImageViewerReady(viewer_win_id));
                    }
                    "toggle_pin" => {
                        let _ =
                            ipc_proxy.send_event(UserEvent::ImageViewerTogglePin(viewer_win_id));
                    }
                    "copy" => {
                        let _ = ipc_proxy.send_event(UserEvent::ImageViewerCopy(viewer_win_id));
                    }
                    "save" => {
                        let _ = ipc_proxy.send_event(UserEvent::ImageViewerSave(viewer_win_id));
                    }
                    "open_preview" => {
                        let _ = ipc_proxy
                            .send_event(UserEvent::ImageViewerOpenPreviewApp(viewer_win_id));
                    }
                    "close" => {
                        let _ = ipc_proxy.send_event(UserEvent::ImageViewerClose(viewer_win_id));
                    }
                    "dimensions" => {
                        if let (Some(w), Some(h)) = (msg.width, msg.height) {
                            if w > 0 && h > 0 {
                                let _ = ipc_proxy.send_event(UserEvent::ImageViewerDimensions(
                                    viewer_win_id,
                                    w,
                                    h,
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            })
            .build(&viewer_window)
        {
            Ok(wv) => wv,
            Err(_) => {
                remove_viewer_cache_entry(
                    &self.registry,
                    &validated.image_id,
                    &validated.file_path,
                    false,
                );
                drop(viewer_window);
                return;
            }
        };

        let payload = ImageViewerPayload {
            image_url,
            service_label: service.display_name().to_string(),
            title: title.clone(),
            width: validated.width,
            height: validated.height,
            pinned: false,
        };

        // Configure Stage Manager auxiliary + child-window attachment BEFORE first order-front
        // so macOS Stage Manager ("One at a time") never sweeps the main ChatHub window away.
        sync_viewer_window_stage_manager(
            &viewer_window,
            main_window,
            false,
            is_app_window_visible(main_window),
        );
        viewer_window.set_visible(true);
        viewer_window.set_focus();
        let _ = viewer_webview.focus();

        self.viewers.insert(
            viewer_win_id,
            ImageViewerRuntime {
                window: viewer_window,
                webview: viewer_webview,
                image_id: validated.image_id,
                file_path: validated.file_path,
                title,
                service,
                pinned: false,
                ordered_above: true,
                user_moved: false,
                was_cascaded,
                last_programmatic_pos: Some(win_pos),
                suppress_moved_until: Some(Instant::now() + VIEWER_PROGRAMMATIC_MOVE_GRACE),
                handed_to_preview: false,
                ready: false,
                needs_dimension_fit,
                pending_payload: Some(payload),
                open_seq,
            },
        );
    }
}

fn escape_json_for_js_script(json: &str) -> String {
    json.replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn eval_archive_overlay_event(overlay: &ArchiveOverlayRuntime, payload: &serde_json::Value) {
    if !overlay.ready {
        return;
    }
    if let Ok(json) = serde_json::to_string(payload) {
        let safe_json = escape_json_for_js_script(&json);
        let script = format!(
            "window.__chathubArchiveReceive && window.__chathubArchiveReceive({safe_json});"
        );
        let _ = overlay.webview.evaluate_script(&script);
    }
}

fn push_thread_archive_hint_to_service(
    rt: &ServiceRuntime,
    hint: &archive::db::ThreadArchiveHint,
) {
    if rt.deferred_load || rt.is_offline_page {
        return;
    }
    let payload = serde_json::json!({
        "threadId": hint.thread_key,
        "totalCount": hint.total_count,
        "oldestMs": hint.oldest_ms,
    });
    if let Ok(json) = serde_json::to_string(&payload) {
        let safe_json = escape_json_for_js_script(&json);
        let script = format!(
            "window.__chathubSetThreadArchiveHint && window.__chathubSetThreadArchiveHint({safe_json});"
        );
        let _ = rt.webview.evaluate_script(&script);
    }
}

fn flush_archive_capture_on_service(rt: &ServiceRuntime) {
    if rt.deferred_load || rt.is_offline_page || rt.is_logging_out {
        return;
    }
    let _ = rt.webview.evaluate_script(
        "window.__chathubFlushArchiveCapture && window.__chathubFlushArchiveCapture();",
    );
}

fn detect_local_tz_offset_mins(fallback: Option<i32>) -> i32 {
    if let Ok(out) = std::process::Command::new("/bin/date").arg("+%z").output() {
        if out.status.success() {
            if let Ok(s) = std::str::from_utf8(&out.stdout) {
                let s = s.trim();
                if s.len() == 5 {
                    let sign = match &s[0..1] {
                        "+" => Some(1i32),
                        "-" => Some(-1i32),
                        _ => None,
                    };
                    if let (Some(sign), Ok(hh), Ok(mm)) = (
                        sign,
                        s[1..3].parse::<i32>(),
                        s[3..5].parse::<i32>(),
                    ) {
                        return sign * (hh * 60 + mm);
                    }
                }
            }
        }
    }
    fallback.unwrap_or(0)
}

fn sync_service_visibility_with_archive(
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
    archive_open: bool,
) {
    match active_service {
        ServiceId::Messenger => {
            let show_active = !archive_open || messenger.archive_backfilling;
            let _ = messenger.webview.set_visible(show_active);
            let _ = zalo.webview.set_visible(false);
        }
        ServiceId::Zalo => {
            let show_active = !archive_open || zalo.archive_backfilling;
            let _ = zalo.webview.set_visible(show_active);
            let _ = messenger.webview.set_visible(false);
        }
    }
}

fn dispatch_archive_overlay_target(
    overlay: &mut ArchiveOverlayRuntime,
    target: ArchiveOverlayTarget,
    worker: &ArchiveWorkerHandle,
) {
    match target {
        ArchiveOverlayTarget::ActiveThread {
            service,
            thread_key,
            thread_title,
            around_id,
            highlight_query,
        } => {
            let terms = highlight_query
                .as_deref()
                .and_then(build_fts_query)
                .map(|(_, toks)| toks)
                .unwrap_or_default();
            overlay.pending_highlight = if around_id.is_some() || !terms.is_empty() {
                Some((around_id, terms.clone()))
            } else {
                None
            };
            eval_archive_overlay_event(
                overlay,
                &serde_json::json!({
                    "type": "set_highlight",
                    "message_id": around_id,
                    "terms": terms,
                    "query": highlight_query.unwrap_or_default(),
                }),
            );
            worker.send(ArchiveCommand::ResolveAndQueryMessages {
                request_id: 0,
                service,
                thread_key,
                thread_title: if thread_title.trim().is_empty() {
                    None
                } else {
                    Some(thread_title)
                },
                limit: 120,
                around_id,
            });
        }
        ArchiveOverlayTarget::ThreadPk {
            thread_pk,
            around_id,
            highlight_query,
        } => {
            let terms = highlight_query
                .as_deref()
                .and_then(build_fts_query)
                .map(|(_, toks)| toks)
                .unwrap_or_default();
            overlay.pending_highlight = if around_id.is_some() || !terms.is_empty() {
                Some((around_id, terms.clone()))
            } else {
                None
            };
            eval_archive_overlay_event(
                overlay,
                &serde_json::json!({
                    "type": "set_highlight",
                    "message_id": around_id,
                    "terms": terms,
                    "query": highlight_query.unwrap_or_default(),
                }),
            );
            worker.send(ArchiveCommand::QueryMessages {
                request_id: 0,
                thread_pk,
                limit: 120,
                before_id: None,
                around_id,
            });
        }
        ArchiveOverlayTarget::AllThreads => {
            overlay.viewed_thread = None;
            overlay.pending_highlight = None;
            worker.send(ArchiveCommand::QueryThreads {
                request_id: 0,
                service: None,
                filter_text: None,
                limit: 200,
                offset: 0,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn open_archive_overlay(
    archive_overlay: &mut Option<ArchiveOverlayRuntime>,
    target: ArchiveOverlayTarget,
    archive_viewer_html: &str,
    archive_ipc_token: &str,
    media_store: &archive::media::MediaStore,
    window: &Window,
    active_tab: ViewTab,
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
    sidebar_metrics: SidebarLayoutMetrics,
    worker: &ArchiveWorkerHandle,
    proxy: &EventLoopProxy<UserEvent>,
) {
    let unified_blocked = is_active_service_overlay_blocked(active_service, messenger, zalo);
    let rect = compute_archive_overlay_rect(window, active_tab, sidebar_metrics, unified_blocked);

    if let Some(ref mut av) = archive_overlay {
        let _ = av.webview.set_bounds(rect);
        sync_service_visibility_with_archive(active_service, messenger, zalo, true);
        let _ = av.webview.focus();
        if av.ready {
            dispatch_archive_overlay_target(av, target, worker);
        } else {
            av.pending_target = Some(target);
        }
        return;
    }

    let proto_html = archive_viewer_html.to_string();
    let proto_media = media_store.clone();
    let ipc_proxy = proxy.clone();
    let expected_token = archive_ipc_token.to_string();

    let Ok(wv) = WebViewBuilder::new()
        .with_bounds(rect)
        .with_incognito(true)
        .with_accept_first_mouse(true)
        .with_custom_protocol(
            ARCHIVE_PROTOCOL_SCHEME.to_string(),
            move |_webview_id, request| {
                build_archive_protocol_response(
                    request.uri().host(),
                    request.uri().path(),
                    &proto_html,
                    &proto_media,
                )
            },
        )
        .with_url(ARCHIVE_VIEWER_URL)
        .with_navigation_handler(|url| is_archive_ipc_origin_allowed(&url))
        .with_new_window_req_handler(|_url, _features| NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if req.body().len() > MAX_ARCHIVE_VIEWER_IPC_BODY_BYTES {
                return;
            }
            if !is_archive_ipc_origin_allowed(&req.uri().to_string()) {
                return;
            }
            let Ok(msg) = serde_json::from_str::<ArchiveViewerIpcMessage>(req.body()) else {
                return;
            };
            if msg.token != expected_token {
                return;
            }
            let _ = ipc_proxy.send_event(UserEvent::ArchiveViewerIpc(Box::new(msg)));
        })
        .build_as_child(window)
    else {
        return;
    };

    sync_service_visibility_with_archive(active_service, messenger, zalo, true);
    let _ = wv.focus();

    *archive_overlay = Some(ArchiveOverlayRuntime {
        webview: wv,
        ready: false,
        pending_target: Some(target),
        viewed_thread: None,
        pending_highlight: None,
        prepend_req_ids: HashSet::new(),
        append_search_req_ids: HashSet::new(),
    });
}

fn close_archive_overlay(
    archive_overlay: &mut Option<ArchiveOverlayRuntime>,
    window: &Window,
    active_service: ServiceId,
    messenger: &mut ServiceRuntime,
    zalo: &mut ServiceRuntime,
) -> bool {
    if archive_overlay.take().is_none() {
        return false;
    }
    let (_, content_rect) = compute_layout_rects(window);
    match active_service {
        ServiceId::Messenger => sync_bounds_if_needed(messenger, content_rect),
        ServiceId::Zalo => sync_bounds_if_needed(zalo, content_rect),
    }
    sync_service_visibility_with_archive(active_service, messenger, zalo, false);
    let focus_rt = match active_service {
        ServiceId::Messenger => &*messenger,
        ServiceId::Zalo => &*zalo,
    };
    let _ = focus_rt.webview.focus();
    true
}

fn sync_archive_overlay_bounds(
    archive_overlay: &Option<ArchiveOverlayRuntime>,
    window: &Window,
    active_tab: ViewTab,
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
    sidebar_metrics: SidebarLayoutMetrics,
) {
    if let Some(ref av) = archive_overlay {
        let unified_blocked = is_active_service_overlay_blocked(active_service, messenger, zalo);
        let rect =
            compute_archive_overlay_rect(window, active_tab, sidebar_metrics, unified_blocked);
        let _ = av.webview.set_bounds(rect);
    }
}

fn sync_archive_overlay_bounds_for_size(
    archive_overlay: &Option<ArchiveOverlayRuntime>,
    size: LogicalSize<f64>,
    active_tab: ViewTab,
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
    sidebar_metrics: SidebarLayoutMetrics,
) {
    if let Some(ref av) = archive_overlay {
        let unified_blocked = is_active_service_overlay_blocked(active_service, messenger, zalo);
        let rect = compute_archive_overlay_rect_for_size(
            size,
            active_tab,
            sidebar_metrics,
            unified_blocked,
        );
        let _ = av.webview.set_bounds(rect);
    }
}

fn sync_service_archive_config(rt: &ServiceRuntime, media_enabled: bool, excluded: &[String]) {
    if rt.deferred_load || rt.is_offline_page {
        return;
    }
    let payload = serde_json::json!({
        "mediaEnabled": media_enabled,
        "excludedThreadKeys": excluded,
    });
    if let Ok(json) = serde_json::to_string(&payload) {
        let safe_json = escape_json_for_js_script(&json);
        let script = format!(
            "window.__chathubSetArchiveConfig && window.__chathubSetArchiveConfig({safe_json});"
        );
        let _ = rt.webview.evaluate_script(&script);
    }
}

fn dispatch_pending_archive_media(
    queue: &mut ArchiveMediaQueue,
    worker: &ArchiveWorkerHandle,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
) {
    while let Some(job) = queue.pop_next_dispatchable() {
        let rt = match job.service {
            ServiceId::Messenger => messenger,
            ServiceId::Zalo => zalo,
        };
        if rt.deferred_load || rt.is_offline_page || rt.is_logging_out {
            queue.complete_job(job.job_id);
            continue;
        }
        let nonce = generate_ipc_token();
        let Ok(dest_tmp) = worker.media_store().allocate_temp_path(job.job_id, &nonce) else {
            queue.complete_job(job.job_id);
            continue;
        };
        let started = start_archive_media_download_url(
            &rt.webview,
            rt.mac_handles.as_ref(),
            job.job_id,
            job.service,
            &job.url,
            dest_tmp.clone(),
        );
        if !started {
            let _ = std::fs::remove_file(&dest_tmp);
            queue.complete_job(job.job_id);
            worker.send(ArchiveCommand::MarkMediaDownloadFailed {
                service: job.service,
                url: job.url,
            });
        }
    }
}

fn start_backfill_on_service(
    service: ServiceId,
    scope: &str,
    messenger: &mut ServiceRuntime,
    zalo: &mut ServiceRuntime,
) -> bool {
    let clean_scope = match scope {
        "3m" | "1y" | "all" => scope,
        _ => "3m",
    };
    let rt = match service {
        ServiceId::Messenger => messenger,
        ServiceId::Zalo => zalo,
    };
    if rt.deferred_load || rt.is_offline_page || rt.is_logging_out {
        return false;
    }
    rt.archive_backfilling = true;
    let script = format!(
        "window.__chathubStartBackfill && window.__chathubStartBackfill({clean_scope:?});"
    );
    let _ = rt.webview.evaluate_script(&script);
    true
}

fn stop_backfill_on_service(rt: &mut ServiceRuntime) {
    if rt.archive_backfilling {
        rt.archive_backfilling = false;
    }
    if !rt.deferred_load {
        let _ = rt
            .webview
            .evaluate_script("window.__chathubStopBackfill && window.__chathubStopBackfill();");
    }
}

fn run_smoke_test_guards(archive_media_store: &archive::media::MediaStore) -> bool {
    let allowed = [
        "https://www.facebook.com/messages/",
        "https://www.facebook.com/messages/t/12345",
        "https://www.facebook.com/login/",
        "https://www.facebook.com/two_step_verification/",
        "https://www.facebook.com/groupcall/123",
    ];
    let blocked = [
        "https://www.facebook.com/",
        "https://www.facebook.com/watch",
        "https://www.facebook.com/reel/123",
        "https://www.facebook.com/marketplace",
        "https://www.facebook.com/groups/feed/",
        "https://www.facebook.com/gaming",
    ];

    let tmp_dir = std::env::temp_dir();
    let sanitized = sanitize_download_path(&tmp_dir, "../../evil.pdf");
    let token_a = generate_ipc_token();
    let token_b = generate_ipc_token();
    let unbundled_notify_safe = if notify::has_app_bundle_identifier() {
        true
    } else {
        notify::install_notification_center(|_| {}).is_none()
    };
    let mut notify_smoke = notify::NotificationCoordinator::new(true);
    let notify_emits = matches!(
        notify_smoke.evaluate_at(
            notify::IncomingNotification {
                service: ServiceId::Messenger,
                source: notify::NotificationSource::Web,
                title: "Smoke".to_string(),
                body: "Ping".to_string(),
                thread_id: Some("/messages/t/1".to_string()),
                tag: None,
                active_thread_id: None,
                active_thread_title: None,
            },
            ServiceId::Zalo,
            false,
            false,
            Instant::now(),
        ),
        notify::NotificationDecision::Emit(_)
    );

    let empty_preview_registry: PreviewProtocolRegistry = Arc::new(Mutex::new(HashMap::new()));
    let viewer_protocol_ok = build_protocol_response("/viewer.html", "ok", &empty_preview_registry)
        .status()
        == wry::http::StatusCode::OK
        && build_protocol_response("/image/../../etc/passwd", "ok", &empty_preview_registry)
            .status()
            == wry::http::StatusCode::BAD_REQUEST;
    let archive_protocol_ok = build_archive_protocol_response(
        Some("localhost"),
        "/archive.html",
        "ok",
        archive_media_store,
    )
    .status()
        == wry::http::StatusCode::OK
        && build_archive_protocol_response(
            Some("evil.com"),
            "/archive.html",
            "ok",
            archive_media_store,
        )
        .status()
            == wry::http::StatusCode::FORBIDDEN
        && build_archive_protocol_response(
            Some("localhost"),
            "/media/../../etc/passwd",
            "ok",
            archive_media_store,
        )
        .status()
            == wry::http::StatusCode::BAD_REQUEST;
    let png_magic_ok =
        detect_image_format(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR").is_some()
            && detect_image_format(b"<html><body>bad</body></html>").is_none();
    let base64_ok =
        decode_base64("SGVsbG8=").as_deref() == Ok(&b"Hello"[..]) && decode_base64("bad*").is_err();

    allowed.iter().all(|u| is_allowed_in_app_url(u))
        && is_chat_page_url("https://www.facebook.com/messages/")
        && !is_chat_page_url("https://www.facebook.com/login/")
        && is_meta_infra_url("https://www.fbsbx.com/test")
        && !is_meta_download_url("https://www.fbsbx.com/desktop_login_iframe")
        && is_meta_download_url("https://lookaside.fbsbx.com/file/123")
        && is_allowed_zalo_in_app_url("https://chat.zalo.me/")
        && is_zalo_download_url("https://f-dl.zdn.vn/file/report.pdf")
        && is_allowed_image_preview_url(
            ServiceId::Messenger,
            "https://scontent.fsgn5-2.fna.fbcdn.net/v/photo.jpg",
        )
        && is_allowed_image_preview_url(ServiceId::Zalo, "https://f48-zpg-r.zdn.vn/123/photo.jpg")
        && !is_allowed_image_preview_url(ServiceId::Messenger, "https://evil.example.com/a.jpg")
        && !is_allowed_image_preview_url(ServiceId::Zalo, "http://f48-zpg-r.zdn.vn/123/photo.jpg")
        && base64_ok
        && png_magic_ok
        && viewer_protocol_ok
        && archive_protocol_ok
        && is_viewer_ipc_origin_allowed(PREVIEW_VIEWER_URL)
        && !is_viewer_ipc_origin_allowed("about:blank")
        && is_archive_ipc_origin_allowed(ARCHIVE_VIEWER_URL)
        && !is_archive_ipc_origin_allowed("about:blank")
        && !is_archive_ipc_origin_allowed("chathub-archive://evil.com/archive.html")
        && is_ipc_origin_allowed(
            ServiceId::Messenger,
            "archive_messages_batch",
            "https://www.facebook.com/messages/t/123",
        )
        && is_ipc_origin_allowed(
            ServiceId::Zalo,
            "archive_backfill_status",
            "https://chat.zalo.me/",
        )
        && is_ipc_origin_allowed(
            ServiceId::Messenger,
            "active_thread_changed",
            "https://www.facebook.com/messages/",
        )
        && is_ipc_origin_allowed(
            ServiceId::Zalo,
            "open_inline_archive",
            "https://chat.zalo.me/",
        )
        && !is_ipc_origin_allowed(
            ServiceId::Messenger,
            "open_inline_archive",
            "about:blank",
        )
        && !is_ipc_origin_allowed(
            ServiceId::Zalo,
            "archive_messages_batch",
            "http://chat.zalo.me/",
        )
        && safe_external_url("https://www.fbsbx.com/test").is_none()
        && safe_external_url_for(ServiceId::Zalo, "https://example.com").is_some()
        && is_ipc_origin_allowed(
            ServiceId::Messenger,
            "notify",
            "https://www.facebook.com/messages/",
        )
        && is_ipc_origin_allowed(ServiceId::Zalo, "notify", "https://chat.zalo.me/")
        && !is_ipc_origin_allowed(ServiceId::Zalo, "notify", "about:blank")
        && is_ipc_origin_allowed(
            ServiceId::Messenger,
            "open_image_preview",
            "https://www.facebook.com/messages/t/123",
        )
        && is_ipc_origin_allowed(
            ServiceId::Zalo,
            "open_image_preview",
            "https://chat.zalo.me/",
        )
        && !is_ipc_origin_allowed(
            ServiceId::Zalo,
            "open_image_preview",
            "https://evil.example.com/",
        )
        && unbundled_notify_safe
        && notify_emits
        && blocked
            .iter()
            .all(|u| !is_allowed_in_app_url(u) && is_blocked_facebook_nav_url(u))
        && sanitized.starts_with(&tmp_dir)
        && sanitized.file_name().and_then(|s| s.to_str()) == Some("evil.pdf")
        && dock::format_unread_badge(0).is_none()
        && dock::format_unread_badge(3).as_deref() == Some("3")
        && dock::format_tray_tooltip(2, 3) == "ChatHub — Messenger: 2 · Zalo: 3"
        && token_a.len() >= 16
        && token_a != token_b
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let is_smoke_test = std::env::args().any(|arg| arg == "--smoke-test");
    if !is_smoke_test {
        cleanup_preview_cache_dir();
    }
    let ipc_token = generate_ipc_token();
    let viewer_ipc_token = generate_ipc_token();
    let archive_ipc_token = generate_ipc_token();
    let topbar_html = TOPBAR_HTML_TEMPLATE.replace("__IPC_TOKEN__", &ipc_token);
    let unified_html = UNIFIED_HTML_TEMPLATE.replace("__IPC_TOKEN__", &ipc_token);
    let image_viewer_html =
        IMAGE_VIEWER_HTML_TEMPLATE.replace("__VIEWER_IPC_TOKEN__", &viewer_ipc_token);
    let archive_viewer_html =
        ARCHIVE_VIEWER_HTML_TEMPLATE.replace("__ARCHIVE_IPC_TOKEN__", &archive_ipc_token);
    let mut viewer_store = ImageViewerStore::new(image_viewer_html, viewer_ipc_token);

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Regular);

    let proxy = event_loop.create_proxy();

    let archive_event_proxy = proxy.clone();
    let mut archive_worker = if is_smoke_test {
        ArchiveWorkerHandle::spawn_in_memory(move |ev| {
            let _ = archive_event_proxy.send_event(UserEvent::ArchiveWorkerEvent(Box::new(ev)));
        })?
    } else {
        ArchiveWorkerHandle::spawn_default(move |ev| {
            let _ = archive_event_proxy.send_event(UserEvent::ArchiveWorkerEvent(Box::new(ev)));
        })?
    };
    if !is_smoke_test {
        archive_worker.send(ArchiveCommand::RequestServiceConfigs);
        archive_worker.send(ArchiveCommand::LoadPendingMedia { limit: 64 });
    }

    let monitors: Vec<_> = event_loop.available_monitors().collect();
    let initial_state = load_window_state(&monitors);
    let mut normal_bounds: WindowBounds = initial_state.normal_bounds();
    let mut active_service = initial_state.active_service;
    let mut notifications_enabled = initial_state.notifications_enabled;
    let mut active_tab = if initial_state.unified_mode {
        ViewTab::Unified
    } else {
        match active_service {
            ServiceId::Messenger => ViewTab::Messenger,
            ServiceId::Zalo => ViewTab::Zalo,
        }
    };

    let mut window_builder = WindowBuilder::new()
        .with_title(format!("ChatHub — {}", active_tab.display_name()))
        .with_inner_size(LogicalSize::new(initial_state.width, initial_state.height))
        .with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT))
        .with_visible(!is_smoke_test);

    #[cfg(target_os = "macos")]
    {
        window_builder = window_builder
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true);
    }

    if let (Some(x), Some(y)) = (initial_state.x, initial_state.y) {
        window_builder = window_builder.with_position(LogicalPosition::new(x, y));
    }

    let window = window_builder.build(&event_loop)?;
    if !is_smoke_test {
        configure_main_window_stage_manager(&window);
    }
    if initial_state.maximized {
        window.set_maximized(true);
    }

    // Build macOS application menu + tray menu
    let menus = build_menus(notifications_enabled);
    #[cfg(target_os = "macos")]
    menus.app_menu.init_for_nsapp();

    let action_map = menus.actions;
    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if let Some(&action) = action_map.get(&event.id) {
            let _ = menu_proxy.send_event(UserEvent::MenuAction(action));
        }
    })));

    let tray_proxy = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = tray_proxy.send_event(UserEvent::TrayToggle);
        }
    }));

    let tray_icon_img = decode_tray_icon()?;
    let tray_icon = TrayIconBuilder::new()
        .with_tooltip("ChatHub")
        .with_icon_templated(tray_icon_img)
        .with_menu(Box::new(menus.tray_menu))
        .with_menu_on_left_click(false)
        .build()?;

    dock::set_dock_badge(None);

    let (topbar_rect, content_rect) = compute_layout_rects(&window);

    // 1. Unified macOS titlebar + segmented switcher WebView (40px top bar)
    let topbar_ipc_proxy = proxy.clone();
    let topbar_load_proxy = proxy.clone();
    let topbar_expected_token = ipc_token.clone();
    let topbar_webview = WebViewBuilder::new()
        .with_bounds(topbar_rect)
        .with_accept_first_mouse(true)
        .with_html(&topbar_html)
        .with_navigation_handler(|url| url == "about:blank")
        .with_on_page_load_handler(move |event, _url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = topbar_load_proxy.send_event(UserEvent::TopbarReady);
            }
        })
        .with_ipc_handler(move |req| {
            let uri = req.uri().to_string();
            if !uri.is_empty() && uri != "about:blank" {
                return;
            }
            if req.body().len() > MAX_CONTROL_IPC_BODY_BYTES {
                return;
            }
            if let Ok(msg) = serde_json::from_str::<IpcMessage>(req.body()) {
                if msg.token != topbar_expected_token {
                    return;
                }
                match msg.action.as_str() {
                    "start_drag" => {
                        let _ = topbar_ipc_proxy.send_event(UserEvent::StartDrag);
                    }
                    "toggle_maximize" => {
                        let _ = topbar_ipc_proxy.send_event(UserEvent::ToggleMaximize);
                    }
                    "switch_tab" => {
                        if let Some(tab) = msg.tab.as_deref().and_then(ViewTab::from_str_id) {
                            let _ = topbar_ipc_proxy.send_event(UserEvent::SwitchTab(tab));
                        }
                    }
                    "switch_service" => {
                        if let Some(tab) = msg.service.as_deref().and_then(ViewTab::from_str_id) {
                            let _ = topbar_ipc_proxy.send_event(UserEvent::SwitchTab(tab));
                        }
                    }
                    "toggle_info_panel" => {
                        let _ = topbar_ipc_proxy
                            .send_event(UserEvent::MenuAction(MenuAction::ToggleInfoPanel));
                    }
                    "toggle_zalo_rail" => {
                        let _ = topbar_ipc_proxy
                            .send_event(UserEvent::MenuAction(MenuAction::ToggleZaloRail));
                    }
                    "reload_active" => {
                        let _ = topbar_ipc_proxy
                            .send_event(UserEvent::MenuAction(MenuAction::Reload));
                    }
                    "logout" => {
                        if let Some(svc) = msg.service.as_deref().and_then(ServiceId::from_str_id) {
                            let _ = topbar_ipc_proxy.send_event(UserEvent::LogoutRequested(svc));
                        }
                    }
                    _ => {}
                }
            }
        })
        .build_as_child(&window)?;

    configure_unified_titlebar(&topbar_webview);

    // 2. Messenger & Zalo parallel child WebViews
    let load_both_now = active_tab == ViewTab::Unified;
    let mut messenger = build_service_runtime(
        &window,
        content_rect,
        ServiceId::Messenger,
        &ipc_token,
        ServiceLaunchOptions {
            is_smoke_test,
            visible: active_service == ServiceId::Messenger,
            load_immediately: active_service == ServiceId::Messenger || load_both_now,
        },
        &proxy,
    )?;
    let mut zalo = build_service_runtime(
        &window,
        content_rect,
        ServiceId::Zalo,
        &ipc_token,
        ServiceLaunchOptions {
            is_smoke_test,
            visible: active_service == ServiceId::Zalo,
            load_immediately: active_service == ServiceId::Zalo || load_both_now,
        },
        &proxy,
    )?;

    // 3. Unified Inbox Overlay Sidebar WebView (added LAST so it sits strictly above Messenger & Zalo in Cocoa z-order).
    let (initial_unified_rect, initial_unified_can_show) =
        compute_unified_sidebar_rect(&window, compute_sidebar_metrics(None, 1.0));
    let initial_unified_visible = active_tab == ViewTab::Unified && initial_unified_can_show;
    let unified_ipc_proxy = proxy.clone();
    let unified_load_proxy = proxy.clone();
    let unified_expected_token = ipc_token.clone();
    let unified_webview = WebViewBuilder::new()
        .with_bounds(initial_unified_rect)
        .with_accept_first_mouse(true)
        .with_html(&unified_html)
        .with_navigation_handler(|url| url == "about:blank")
        .with_new_window_req_handler(|_url, _features| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, _url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = unified_load_proxy.send_event(UserEvent::UnifiedReady);
            }
        })
        .with_ipc_handler(move |req| {
            let uri = req.uri().to_string();
            if !uri.is_empty() && uri != "about:blank" {
                return;
            }
            if req.body().len() > MAX_CONTROL_IPC_BODY_BYTES {
                return;
            }
            if let Ok(msg) = serde_json::from_str::<IpcMessage>(req.body()) {
                if msg.token != unified_expected_token {
                    return;
                }
                match msg.action.as_str() {
                    "open_thread" => {
                        if let (Some(svc), Some(thread_id)) = (
                            msg.service.as_deref().and_then(ServiceId::from_str_id),
                            msg.thread_id,
                        ) {
                            let _ = unified_ipc_proxy.send_event(UserEvent::OpenUnifiedThread {
                                service: svc,
                                thread_id,
                                title: msg.title.unwrap_or_default(),
                            });
                        }
                    }
                    "deep_search" => {
                        if let (Some(svc), Some(query)) = (
                            msg.service.as_deref().and_then(ServiceId::from_str_id),
                            msg.query,
                        ) {
                            let _ = unified_ipc_proxy
                                .send_event(UserEvent::DeepSearch { service: svc, query });
                        }
                    }
                    "switch_tab" => {
                        if let Some(tab) = msg.tab.as_deref().and_then(ViewTab::from_str_id) {
                            let _ = unified_ipc_proxy.send_event(UserEvent::SwitchTab(tab));
                        }
                    }
                    "search_archive" => {
                        if let Some(query) = msg.query {
                            let _ = unified_ipc_proxy.send_event(UserEvent::UnifiedSearchArchive {
                                request_id: msg.request_id.unwrap_or(0),
                                query,
                                service: msg.service,
                                limit: msg.limit.unwrap_or(12),
                            });
                        }
                    }
                    "open_archive_hit" => {
                        if let (Some(svc), Some(thread_pk), Some(message_id)) = (
                            msg.service.as_deref().and_then(ServiceId::from_str_id),
                            msg.thread_pk,
                            msg.message_id,
                        ) {
                            let _ = unified_ipc_proxy.send_event(UserEvent::OpenArchiveHit {
                                service: svc,
                                thread_pk,
                                thread_key: msg.thread_key.unwrap_or_default(),
                                title: msg.title.unwrap_or_default(),
                                message_id,
                                query: msg.query.unwrap_or_default(),
                            });
                        }
                    }
                    _ => {}
                }
            }
        })
        .build_as_child(&window)?;
    let _ = unified_webview.set_visible(initial_unified_visible);

    let mut unified = UnifiedOverlayRuntime {
        webview: unified_webview,
        ready: false,
        visible: initial_unified_visible,
        scrapers_enabled: None,
        aggregator: UnifiedAggregator::new(),
        last_snapshot: None,
    };

    if !is_smoke_test {
        let active_rt = match active_service {
            ServiceId::Messenger => &messenger,
            ServiceId::Zalo => &zalo,
        };
        let _ = active_rt.webview.focus();
    }

    if is_smoke_test {
        let smoke_proxy = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let _ = smoke_proxy.send_event(UserEvent::SmokeTestDone);
        });
    }

    let _app_nap_guard = if is_smoke_test {
        None
    } else {
        prevent_app_nap()
    };
    let _wake_observer_guard = if is_smoke_test {
        None
    } else {
        let wake_proxy = proxy.clone();
        install_wake_observer(move || {
            let _ = wake_proxy.send_event(UserEvent::SystemWake);
        })
    };
    let mut notification_coordinator = notify::NotificationCoordinator::new(notifications_enabled);
    let native_notifier = if is_smoke_test {
        None
    } else {
        let click_proxy = proxy.clone();
        let guard = notify::install_notification_center(move |target| {
            let _ = click_proxy.send_event(UserEvent::NotificationClicked(target));
        });
        if let Some(ref notifier) = guard {
            notifier.request_authorization();
        }
        guard
    };
    let mut pending_open_thread: Option<(ServiceId, String, String)> = None;

    let mut is_quitting = false;
    let mut zoom_level: f64 = 1.0;
    let mut save_deadline: Option<Instant> = None;
    let mut warmup_deadline: Option<Instant> =
        if is_smoke_test || (!messenger.deferred_load && !zalo.deferred_load) {
            None
        } else {
            Some(Instant::now() + WARMUP_DELAY)
        };
    let mut tooltip_reset_deadline: Option<Instant> = None;
    let mut visibility_sync_deadline: Option<Instant> = None;
    let mut wake_refresh_deadline: Option<Instant> = None;
    let mut last_system_wake: Option<Instant> = None;
    let mut last_focus_refresh: Option<Instant> = None;
    let mut last_topbar_state: Option<TopbarUiState> = None;
    let mut messenger_sidebar_width: Option<u32> = None;

    let tray_toggle_item = menus.tray_toggle_item;
    let app_notifications_item = menus.app_notifications_item;
    let tray_notifications_item = menus.tray_notifications_item;
    let archive_menu_handles = menus.archive_handles;

    let main_window_id = window.id();
    let mut next_preview_request_id: u64 = 0;
    let mut archive_overlay: Option<ArchiveOverlayRuntime> = None;
    let mut archive_media_queue = ArchiveMediaQueue::default();
    let mut latest_archive_config: Option<(bool, u64, Vec<String>, Vec<String>)> = None;
    let mut last_known_tz_offset_mins: Option<i32> = None;
    let mut last_archive_live_refresh: Option<Instant> = None;

    event_loop.run(move |event, event_loop_target, control_flow| {
        let _keep_app_nap_guard = &_app_nap_guard;
        let _keep_wake_observer_guard = &_wake_observer_guard;
        let _keep_native_notifier = &native_notifier;
        let mut should_exit = false;

        match event {
            Event::WindowEvent {
                window_id,
                event: win_event,
                ..
            } => {
                if window_id == main_window_id {
                    match win_event {
                        WindowEvent::CloseRequested => {
                            save_deadline = None;
                            if !is_smoke_test {
                                save_window_state(
                                    &window,
                                    &mut normal_bounds,
                                    active_service,
                                    active_tab == ViewTab::Unified,
                                    notifications_enabled,
                                );
                            }
                            if cfg!(target_os = "macos") && !is_quitting {
                                window.set_visible(false);
                                tray_toggle_item.set_text("Hiện ChatHub");
                                sync_service_active_states(
                                    &window,
                                    active_tab,
                                    active_service,
                                    &messenger,
                                    &zalo,
                                );
                                sync_unified_service_scrapers(
                                    &mut unified,
                                    &messenger,
                                    &zalo,
                                    false,
                                    false,
                                );
                            } else {
                                should_exit = true;
                            }
                        }
                        WindowEvent::Resized(_) => {
                            let (new_topbar_rect, new_content_rect) =
                                compute_layout_rects(&window);
                            let _ = topbar_webview.set_bounds(new_topbar_rect);
                            match active_service {
                                ServiceId::Messenger => {
                                    let _ = messenger.webview.set_bounds(new_content_rect);
                                    messenger.needs_bounds_sync = false;
                                    zalo.needs_bounds_sync = true;
                                }
                                ServiceId::Zalo => {
                                    let _ = zalo.webview.set_bounds(new_content_rect);
                                    zalo.needs_bounds_sync = false;
                                    messenger.needs_bounds_sync = true;
                                }
                            }
                            let sidebar_w =
                                compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                            sync_unified_overlay(
                                &window,
                                &mut unified,
                                active_tab,
                                is_active_service_overlay_blocked(
                                    active_service,
                                    &messenger,
                                    &zalo,
                                ),
                                sidebar_w,
                            );
                            sync_archive_overlay_bounds(
                                &archive_overlay,
                                &window,
                                active_tab,
                                active_service,
                                &messenger,
                                &zalo,
                                sidebar_w,
                            );
                            let scrapers_on = should_enable_unified_scrapers(
                                &window,
                                active_tab,
                                sidebar_w,
                                is_active_service_collapsed(active_service, &messenger, &zalo),
                            );
                            sync_unified_service_scrapers(
                                &mut unified,
                                &messenger,
                                &zalo,
                                scrapers_on,
                                false,
                            );
                            if !is_smoke_test {
                                capture_normal_bounds(&window, &mut normal_bounds);
                                save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                            }
                        }
                        WindowEvent::ScaleFactorChanged {
                            scale_factor,
                            new_inner_size,
                        } => {
                            let logical_size: LogicalSize<f64> =
                                new_inner_size.to_logical(scale_factor);
                            let (new_topbar_rect, new_content_rect) =
                                compute_layout_rects_for_size(logical_size);
                            let _ = topbar_webview.set_bounds(new_topbar_rect);
                            match active_service {
                                ServiceId::Messenger => {
                                    let _ = messenger.webview.set_bounds(new_content_rect);
                                    messenger.needs_bounds_sync = false;
                                    zalo.needs_bounds_sync = true;
                                }
                                ServiceId::Zalo => {
                                    let _ = zalo.webview.set_bounds(new_content_rect);
                                    zalo.needs_bounds_sync = false;
                                    messenger.needs_bounds_sync = true;
                                }
                            }
                            let sidebar_w =
                                compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                            let (overlay_rect, can_show) =
                                compute_unified_sidebar_rect_for_size(logical_size, sidebar_w);
                            sync_unified_overlay_for_rect(
                                &mut unified,
                                overlay_rect,
                                can_show,
                                active_tab,
                                is_active_service_overlay_blocked(
                                    active_service,
                                    &messenger,
                                    &zalo,
                                ),
                            );
                            sync_archive_overlay_bounds_for_size(
                                &archive_overlay,
                                logical_size,
                                active_tab,
                                active_service,
                                &messenger,
                                &zalo,
                                sidebar_w,
                            );
                            let scrapers_on = should_enable_unified_scrapers_for_size(
                                &window,
                                logical_size,
                                active_tab,
                                sidebar_w,
                                is_active_service_collapsed(active_service, &messenger, &zalo),
                            );
                            sync_unified_service_scrapers(
                                &mut unified,
                                &messenger,
                                &zalo,
                                scrapers_on,
                                false,
                            );
                            if !is_smoke_test {
                                capture_normal_bounds(&window, &mut normal_bounds);
                                save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                            }
                        }
                        WindowEvent::Moved(_) => {
                            if !is_smoke_test {
                                capture_normal_bounds(&window, &mut normal_bounds);
                                save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                            }
                        }
                        WindowEvent::Focused(focused) => {
                            sync_tray_toggle_label(&window, &tray_toggle_item);
                            let sidebar_metrics =
                                compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                            let scrapers_on = should_enable_unified_scrapers(
                                &window,
                                active_tab,
                                sidebar_metrics,
                                is_active_service_collapsed(active_service, &messenger, &zalo),
                            );
                            sync_service_active_states(
                                &window,
                                active_tab,
                                active_service,
                                &messenger,
                                &zalo,
                            );
                            sync_unified_service_scrapers(
                                &mut unified,
                                &messenger,
                                &zalo,
                                scrapers_on,
                                false,
                            );

                            if focused {
                                for rt in viewer_store.viewers.values_mut() {
                                    if !rt.pinned && rt.ordered_above {
                                        order_viewer_window_relative_to_parent(
                                            &rt.window, &window, false,
                                        );
                                        rt.ordered_above = false;
                                    }
                                }
                                visibility_sync_deadline = None;
                                if active_tab == ViewTab::Unified && !is_smoke_test {
                                    let now = Instant::now();
                                    let should_refresh = last_focus_refresh.is_none_or(|prev| {
                                        now.duration_since(prev) >= Duration::from_millis(1500)
                                    });
                                    if should_refresh {
                                        last_focus_refresh = Some(now);
                                        let script = "window.__chathubRefreshUnified && window.__chathubRefreshUnified();";
                                        if !messenger.deferred_load {
                                            let _ = messenger.webview.evaluate_script(script);
                                        }
                                        if !zalo.deferred_load {
                                            let _ = zalo.webview.evaluate_script(script);
                                        }
                                    }
                                }
                            } else if !is_smoke_test {
                                // On macOS, Cmd+H (NSApp.hide) and Cmd+M (miniaturize) complete slightly after
                                // windowDidResignKey; re-check visibility once after 350ms so hidden/minimized
                                // windows reliably pause background pollers while side-by-side windows stay live.
                                visibility_sync_deadline =
                                    Some(Instant::now() + VISIBILITY_SYNC_DELAY);
                            }
                        }
                        _ => {}
                    }
                } else if viewer_store.viewers.contains_key(&window_id) {
                    match win_event {
                        WindowEvent::CloseRequested => {
                            viewer_store.close_viewer(window_id, &window);
                        }
                        WindowEvent::Focused(true) => {
                            if let Some(rt) = viewer_store.viewers.get_mut(&window_id) {
                                if !rt.pinned && !rt.ordered_above && is_app_window_visible(&window)
                                {
                                    order_viewer_window_relative_to_parent(
                                        &rt.window, &window, true,
                                    );
                                    rt.ordered_above = true;
                                }
                            }
                        }
                        WindowEvent::Moved(phys_pos) => {
                            if let Some(rt) = viewer_store.viewers.get_mut(&window_id) {
                                let scale = rt.window.scale_factor();
                                let pos: LogicalPosition<f64> = phys_pos.to_logical(scale);
                                let now = Instant::now();
                                if rt.suppress_moved_until.is_some_and(|until| now <= until) {
                                    rt.last_programmatic_pos = Some(pos);
                                } else {
                                    rt.suppress_moved_until = None;
                                    let is_programmatic = rt.last_programmatic_pos.is_some_and(|p| {
                                        (p.x - pos.x).abs() <= 4.0 && (p.y - pos.y).abs() <= 4.0
                                    });
                                    if !is_programmatic {
                                        rt.user_moved = true;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::Reopen { .. } => {
                unhide_nsapp();
                window.set_visible(true);
                window.set_focus();
                if let Some(ref av) = archive_overlay {
                    let _ = av.webview.focus();
                } else {
                    let active_rt = match active_service {
                        ServiceId::Messenger => &messenger,
                        ServiceId::Zalo => &zalo,
                    };
                    let _ = active_rt.webview.focus();
                }
                tray_toggle_item.set_text("Ẩn ChatHub");
                sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                let scrapers_on = should_enable_unified_scrapers(
                    &window,
                    active_tab,
                    sidebar_w,
                    is_active_service_collapsed(active_service, &messenger, &zalo),
                );
                sync_unified_service_scrapers(&mut unified, &messenger, &zalo, scrapers_on, false);
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::TopbarReady => {
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        true,
                    );
                }
                UserEvent::UnifiedReady => {
                    unified.ready = true;
                    sync_unified_sidebar_data(
                        &mut unified,
                        active_service,
                        &messenger,
                        &zalo,
                        true,
                    );
                }
                UserEvent::StartDrag => {
                    let _ = window.drag_window();
                }
                UserEvent::ToggleMaximize => {
                    window.set_maximized(!window.is_maximized());
                }
                UserEvent::SwitchTab(target_tab) => {
                    close_archive_overlay(
                        &mut archive_overlay,
                        &window,
                        active_service,
                        &mut messenger,
                        &mut zalo,
                    );
                    let was_hidden = !is_app_window_visible(&window);
                    if was_hidden {
                        unhide_nsapp();
                        window.set_visible(true);
                        window.set_focus();
                        tray_toggle_item.set_text("Ẩn ChatHub");
                    } else if !window.is_focused() {
                        window.set_focus();
                    }

                    let prev_tab = active_tab;
                    let prev_service = active_service;
                    active_tab = target_tab;
                    match target_tab {
                        ViewTab::Messenger => active_service = ServiceId::Messenger,
                        ViewTab::Zalo => active_service = ServiceId::Zalo,
                        ViewTab::Unified => {
                            ensure_service_loaded(&mut messenger);
                            ensure_service_loaded(&mut zalo);
                        }
                    }

                    if active_service != prev_service {
                        let target_needs_bounds = match active_service {
                            ServiceId::Messenger => messenger.needs_bounds_sync,
                            ServiceId::Zalo => zalo.needs_bounds_sync,
                        };
                        if target_needs_bounds {
                            let (_, content_rect) = compute_layout_rects(&window);
                            match active_service {
                                ServiceId::Messenger => {
                                    sync_bounds_if_needed(&mut messenger, content_rect)
                                }
                                ServiceId::Zalo => sync_bounds_if_needed(&mut zalo, content_rect),
                            }
                        }

                        // Warm & show the target WebView BEFORE hiding the previous one (zero flash).
                        match active_service {
                            ServiceId::Messenger => {
                                ensure_service_loaded(&mut messenger);
                                let _ = messenger.webview.set_visible(true);
                                let _ = zalo.webview.set_visible(false);
                            }
                            ServiceId::Zalo => {
                                ensure_service_loaded(&mut zalo);
                                let _ = zalo.webview.set_visible(true);
                                let _ = messenger.webview.set_visible(false);
                            }
                        }
                    } else {
                        let active_rt = match active_service {
                            ServiceId::Messenger => &mut messenger,
                            ServiceId::Zalo => &mut zalo,
                        };
                        ensure_service_loaded(active_rt);
                    }

                    if !messenger.deferred_load && !zalo.deferred_load {
                        warmup_deadline = None;
                    }
                    if prev_tab != active_tab || prev_service != active_service {
                        pending_open_thread = None;
                        unified.aggregator.clear_active_override();
                    }

                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    sync_unified_overlay(
                        &window,
                        &mut unified,
                        active_tab,
                        is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                        sidebar_w,
                    );
                    let scrapers_on = should_enable_unified_scrapers(
                        &window,
                        active_tab,
                        sidebar_w,
                        is_active_service_collapsed(active_service, &messenger, &zalo),
                    );
                    sync_unified_service_scrapers(
                        &mut unified,
                        &messenger,
                        &zalo,
                        scrapers_on,
                        prev_tab != active_tab || was_hidden,
                    );
                    if active_tab == ViewTab::Unified {
                        sync_unified_sidebar_data(
                            &mut unified,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                    }

                    let focus_rt = match active_service {
                        ServiceId::Messenger => &messenger,
                        ServiceId::Zalo => &zalo,
                    };
                    let _ = focus_rt.webview.focus();

                    if prev_tab != active_tab || prev_service != active_service {
                        window.set_title(&format!("ChatHub — {}", active_tab.display_name()));
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                        if !is_smoke_test {
                            save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                        }
                    }

                    sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                }
                UserEvent::OpenUnifiedThread {
                    service,
                    thread_id,
                    title,
                } => {
                    close_archive_overlay(
                        &mut archive_overlay,
                        &window,
                        active_service,
                        &mut messenger,
                        &mut zalo,
                    );
                    pending_open_thread = None;
                    let prev_service = active_service;
                    active_service = service;
                    match service {
                        ServiceId::Messenger => {
                            if !thread_id.trim().is_empty() {
                                messenger.active_thread_key = Some(thread_id.trim().to_string());
                            }
                            if !title.trim().is_empty() {
                                messenger.active_thread_title = Some(title.trim().to_string());
                            }
                        }
                        ServiceId::Zalo => {
                            if !thread_id.trim().is_empty() {
                                zalo.active_thread_key = Some(thread_id.trim().to_string());
                            }
                            if !title.trim().is_empty() {
                                zalo.active_thread_title = Some(title.trim().to_string());
                            }
                        }
                    }

                    let target_needs_bounds = match active_service {
                        ServiceId::Messenger => messenger.needs_bounds_sync,
                        ServiceId::Zalo => zalo.needs_bounds_sync,
                    };
                    if target_needs_bounds {
                        let (_, content_rect) = compute_layout_rects(&window);
                        match active_service {
                            ServiceId::Messenger => {
                                sync_bounds_if_needed(&mut messenger, content_rect)
                            }
                            ServiceId::Zalo => sync_bounds_if_needed(&mut zalo, content_rect),
                        }
                    }

                    match active_service {
                        ServiceId::Messenger => {
                            ensure_service_loaded(&mut messenger);
                            if prev_service != ServiceId::Messenger {
                                let _ = messenger.webview.set_visible(true);
                                let _ = zalo.webview.set_visible(false);
                            }
                        }
                        ServiceId::Zalo => {
                            ensure_service_loaded(&mut zalo);
                            if prev_service != ServiceId::Zalo {
                                let _ = zalo.webview.set_visible(true);
                                let _ = messenger.webview.set_visible(false);
                            }
                        }
                    }

                    if !messenger.deferred_load && !zalo.deferred_load {
                        warmup_deadline = None;
                    }

                    if let (Ok(id_json), Ok(title_json)) =
                        (serde_json::to_string(&thread_id), serde_json::to_string(&title))
                    {
                        if debug_log_enabled() {
                            eprintln!(
                                "[chathub:{service:?}] OPEN_THREAD id={thread_id} title={title}"
                            );
                        }
                        let script = format!(
                            "window.__chathubOpenThread && window.__chathubOpenThread({id_json}, {title_json});"
                        );
                        let target_rt = match active_service {
                            ServiceId::Messenger => &messenger,
                            ServiceId::Zalo => &zalo,
                        };
                        let _ = target_rt.webview.focus();
                        let _ = target_rt.webview.evaluate_script(&script);
                    }

                    unified.aggregator.set_active_selection(service, thread_id);
                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    sync_unified_overlay(
                        &window,
                        &mut unified,
                        active_tab,
                        is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                        sidebar_w,
                    );
                    let scrapers_on = should_enable_unified_scrapers(
                        &window,
                        active_tab,
                        sidebar_w,
                        is_active_service_collapsed(active_service, &messenger, &zalo),
                    );
                    sync_unified_service_scrapers(
                        &mut unified,
                        &messenger,
                        &zalo,
                        scrapers_on,
                        false,
                    );
                    sync_unified_sidebar_data(
                        &mut unified,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );
                    sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                    if !is_smoke_test && prev_service != active_service {
                        save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                    }
                }
                UserEvent::DeepSearch { service, query } => {
                    close_archive_overlay(
                        &mut archive_overlay,
                        &window,
                        active_service,
                        &mut messenger,
                        &mut zalo,
                    );
                    let target_tab = match service {
                        ServiceId::Messenger => ViewTab::Messenger,
                        ServiceId::Zalo => ViewTab::Zalo,
                    };
                    active_tab = target_tab;
                    active_service = service;

                    let (_, content_rect) = compute_layout_rects(&window);
                    match service {
                        ServiceId::Messenger => {
                            sync_bounds_if_needed(&mut messenger, content_rect);
                            ensure_service_loaded(&mut messenger);
                            let _ = messenger.webview.set_visible(true);
                            let _ = zalo.webview.set_visible(false);
                        }
                        ServiceId::Zalo => {
                            sync_bounds_if_needed(&mut zalo, content_rect);
                            ensure_service_loaded(&mut zalo);
                            let _ = zalo.webview.set_visible(true);
                            let _ = messenger.webview.set_visible(false);
                        }
                    }

                    if !messenger.deferred_load && !zalo.deferred_load {
                        warmup_deadline = None;
                    }
                    unified.aggregator.clear_active_override();

                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    sync_unified_overlay(
                        &window,
                        &mut unified,
                        active_tab,
                        is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                        sidebar_w,
                    );
                    sync_unified_service_scrapers(&mut unified, &messenger, &zalo, false, false);

                    if let Ok(query_json) = serde_json::to_string(&query) {
                        let script = format!(
                            "window.__chathubFocusSearch && window.__chathubFocusSearch({query_json});"
                        );
                        let target_rt = match service {
                            ServiceId::Messenger => &messenger,
                            ServiceId::Zalo => &zalo,
                        };
                        let _ = target_rt.webview.focus();
                        let _ = target_rt.webview.evaluate_script(&script);
                    }

                    window.set_title(&format!("ChatHub — {}", active_tab.display_name()));
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );
                    sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                    if !is_smoke_test {
                        save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                    }
                }
                UserEvent::ThreadsSnapshot {
                    service,
                    threads,
                    status,
                } => {
                    unified.aggregator.update_threads(service, threads, status);
                    if active_tab == ViewTab::Unified {
                        sync_unified_sidebar_data(
                            &mut unified,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                    }
                }
                UserEvent::OverlayYieldChanged { service, yielded } => {
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    if rt.overlay_yielded != yielded {
                        rt.overlay_yielded = yielded;
                        let sidebar_w =
                            compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                        sync_unified_overlay(
                            &window,
                            &mut unified,
                            active_tab,
                            is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                            sidebar_w,
                        );
                        sync_archive_overlay_bounds(
                            &archive_overlay,
                            &window,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            sidebar_w,
                        );
                    }
                }
                UserEvent::Navigate(service, url) => {
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    rt.deferred_load = false;
                    let _ = rt.webview.load_url(&url);
                }
                UserEvent::DownloadUrl(service, url) => {
                    let rt = match service {
                        ServiceId::Messenger => &messenger,
                        ServiceId::Zalo => &zalo,
                    };
                    if start_download_url(&rt.webview, rt.mac_handles.as_ref(), &url) {
                        archive_media_queue.set_user_download_busy(1);
                    }
                }
                UserEvent::UserDownloadStarted => {
                    archive_media_queue.set_user_download_busy(1);
                }
                UserEvent::DownloadCompleted {
                    service,
                    filename,
                    success,
                } => {
                    archive_media_queue.set_user_download_busy(-1);
                    dispatch_pending_archive_media(
                        &mut archive_media_queue,
                        &archive_worker,
                        &messenger,
                        &zalo,
                    );
                    let name = filename.as_deref().unwrap_or("tệp");
                    let status = if success {
                        format!(
                            "ChatHub — Đã lưu {} ({}) vào Downloads",
                            name,
                            service.display_name()
                        )
                    } else {
                        format!(
                            "ChatHub — Lỗi tải {} ({})",
                            name,
                            service.display_name()
                        )
                    };
                    let _ = tray_icon.set_tooltip(Some(status));
                    tooltip_reset_deadline = Some(Instant::now() + TOOLTIP_RESET_DELAY);
                }
                UserEvent::PageLoadFinished { service, url } => {
                    if is_trusted_page_url(service, &url) {
                        notification_coordinator.mark_service_loaded(service);
                        let rt = match service {
                            ServiceId::Messenger => &mut messenger,
                            ServiceId::Zalo => &mut zalo,
                        };
                        rt.is_offline_page = false;
                        rt.is_online = true;
                        rt.has_committed_page = true;
                        rt.expecting_manual_load = false;
                        rt.deferred_load = false;
                        rt.overlay_yielded = false;
                        if pending_open_thread
                            .as_ref()
                            .is_some_and(|(pending_svc, _, _)| *pending_svc == service)
                        {
                            if let Some((_, pending_tid, pending_title)) =
                                pending_open_thread.take()
                            {
                                if let (Ok(id_json), Ok(title_json)) = (
                                    serde_json::to_string(&pending_tid),
                                    serde_json::to_string(&pending_title),
                                ) {
                                    let script = format!(
                                        "window.__chathubOpenThread && window.__chathubOpenThread({id_json}, {title_json});"
                                    );
                                    let _ = rt.webview.evaluate_script(&script);
                                }
                            }
                        }
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                        match service {
                            ServiceId::Messenger => {
                                sync_single_service_active_state(
                                    &window,
                                    active_tab,
                                    active_service,
                                    &messenger,
                                );
                                if let Some((media_en, _, ref msg_ex, _)) = latest_archive_config {
                                    sync_service_archive_config(&messenger, media_en, msg_ex);
                                }
                            }
                            ServiceId::Zalo => {
                                sync_single_service_active_state(
                                    &window,
                                    active_tab,
                                    active_service,
                                    &zalo,
                                );
                                sync_zalo_sidebar_width(&zalo, messenger_sidebar_width);
                                if let Some((media_en, _, _, ref zalo_ex)) = latest_archive_config {
                                    sync_service_archive_config(&zalo, media_en, zalo_ex);
                                }
                            }
                        }
                        dispatch_pending_archive_media(
                            &mut archive_media_queue,
                            &archive_worker,
                            &messenger,
                            &zalo,
                        );
                        let sidebar_w =
                            compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                        sync_unified_overlay(
                            &window,
                            &mut unified,
                            active_tab,
                            is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                            sidebar_w,
                        );
                        sync_archive_overlay_bounds(
                            &archive_overlay,
                            &window,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            sidebar_w,
                        );
                        if active_tab == ViewTab::Unified {
                            let scrapers_on = should_enable_unified_scrapers(
                                &window,
                                active_tab,
                                sidebar_w,
                                is_active_service_collapsed(active_service, &messenger, &zalo),
                            );
                            sync_unified_service_scrapers(
                                &mut unified,
                                &messenger,
                                &zalo,
                                scrapers_on,
                                true,
                            );
                        }

                        // Once the active tab commits, immediately warm up the deferred background tab.
                        if !is_smoke_test {
                            let other = match service {
                                ServiceId::Messenger => &mut zalo,
                                ServiceId::Zalo => &mut messenger,
                            };
                            ensure_service_loaded(other);
                            if !messenger.deferred_load && !zalo.deferred_load {
                                warmup_deadline = None;
                            }
                        }
                    }
                }
                UserEvent::NavigationFailed {
                    service,
                    provisional,
                } => {
                    enum NavFailOutcome {
                        Ignore,
                        LoadOfflinePage,
                        MarkTransientOffline,
                    }

                    let outcome = {
                        let rt = match service {
                            ServiceId::Messenger => &mut messenger,
                            ServiceId::Zalo => &mut zalo,
                        };
                        if rt.is_logging_out || rt.deferred_load {
                            NavFailOutcome::Ignore
                        } else if !rt.has_committed_page || rt.expecting_manual_load {
                            rt.is_offline_page = true;
                            rt.is_online = false;
                            rt.expecting_manual_load = false;
                            rt.overlay_yielded = false;
                            let _ = rt.webview.load_html(&rt.offline_html);
                            NavFailOutcome::LoadOfflinePage
                        } else if provisional {
                            rt.is_online = false;
                            NavFailOutcome::MarkTransientOffline
                        } else {
                            NavFailOutcome::Ignore
                        }
                    };

                    match outcome {
                        NavFailOutcome::Ignore => {}
                        NavFailOutcome::LoadOfflinePage => {
                            unified
                                .aggregator
                                .set_service_status(service, ServiceFeedStatus::Offline);
                            if maybe_switch_away_from_offline_service(
                                &window,
                                active_tab,
                                &mut active_service,
                                service,
                                &mut messenger,
                                &mut zalo,
                            ) {
                                unified.aggregator.clear_active_override();
                                sync_service_active_states(
                                    &window,
                                    active_tab,
                                    active_service,
                                    &messenger,
                                    &zalo,
                                );
                            }
                            let sidebar_w =
                                compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                            sync_unified_overlay(
                                &window,
                                &mut unified,
                                active_tab,
                                is_active_service_overlay_blocked(
                                    active_service,
                                    &messenger,
                                    &zalo,
                                ),
                                sidebar_w,
                            );
                            sync_archive_overlay_bounds(
                                &archive_overlay,
                                &window,
                                active_tab,
                                active_service,
                                &messenger,
                                &zalo,
                                sidebar_w,
                            );
                            let scrapers_on = should_enable_unified_scrapers(
                                &window,
                                active_tab,
                                sidebar_w,
                                is_active_service_collapsed(active_service, &messenger, &zalo),
                            );
                            sync_unified_service_scrapers(
                                &mut unified,
                                &messenger,
                                &zalo,
                                scrapers_on,
                                false,
                            );
                            sync_topbar_ui(
                                &topbar_webview,
                                &mut last_topbar_state,
                                active_tab,
                                active_service,
                                &messenger,
                                &zalo,
                                false,
                            );
                            if active_tab == ViewTab::Unified {
                                sync_unified_sidebar_data(
                                    &mut unified,
                                    active_service,
                                    &messenger,
                                    &zalo,
                                    false,
                                );
                            }
                        }
                        NavFailOutcome::MarkTransientOffline => {
                            unified
                                .aggregator
                                .set_service_status(service, ServiceFeedStatus::Offline);
                            let failed_rt = match service {
                                ServiceId::Messenger => &messenger,
                                ServiceId::Zalo => &zalo,
                            };
                            let _ = failed_rt.webview.evaluate_script(
                                "window.__chathubScheduleOnlineRecheck && window.__chathubScheduleOnlineRecheck();",
                            );
                            sync_topbar_ui(
                                &topbar_webview,
                                &mut last_topbar_state,
                                active_tab,
                                active_service,
                                &messenger,
                                &zalo,
                                false,
                            );
                            if active_tab == ViewTab::Unified {
                                sync_unified_sidebar_data(
                                    &mut unified,
                                    active_service,
                                    &messenger,
                                    &zalo,
                                    false,
                                );
                            }
                        }
                    }
                }
                UserEvent::WebContentTerminated(service) => {
                    let entered_offline = {
                        let rt = match service {
                            ServiceId::Messenger => &mut messenger,
                            ServiceId::Zalo => &mut zalo,
                        };
                        if rt.deferred_load {
                            false
                        } else {
                            let now = Instant::now();
                            rt.crash_timestamps
                                .retain(|ts| now.duration_since(*ts) <= CRASH_WINDOW);
                            rt.crash_timestamps.push(now);
                            if rt.crash_timestamps.len() <= MAX_CRASH_RELOADS_PER_WINDOW {
                                rt.expecting_manual_load = true;
                                let _ = rt.webview.load_url(service.home_url());
                                false
                            } else {
                                rt.is_offline_page = true;
                                rt.is_online = false;
                                rt.overlay_yielded = false;
                                let _ = rt.webview.load_html(&rt.offline_html);
                                true
                            }
                        }
                    };
                    if entered_offline {
                        unified
                            .aggregator
                            .set_service_status(service, ServiceFeedStatus::Offline);
                        if maybe_switch_away_from_offline_service(
                            &window,
                            active_tab,
                            &mut active_service,
                            service,
                            &mut messenger,
                            &mut zalo,
                        ) {
                            unified.aggregator.clear_active_override();
                            sync_service_active_states(
                                &window,
                                active_tab,
                                active_service,
                                &messenger,
                                &zalo,
                            );
                        }
                        let sidebar_w =
                            compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                        sync_unified_overlay(
                            &window,
                            &mut unified,
                            active_tab,
                            is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                            sidebar_w,
                        );
                        sync_archive_overlay_bounds(
                            &archive_overlay,
                            &window,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            sidebar_w,
                        );
                        let scrapers_on = should_enable_unified_scrapers(
                            &window,
                            active_tab,
                            sidebar_w,
                            is_active_service_collapsed(active_service, &messenger, &zalo),
                        );
                        sync_unified_service_scrapers(
                            &mut unified,
                            &messenger,
                            &zalo,
                            scrapers_on,
                            false,
                        );
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                        if active_tab == ViewTab::Unified {
                            sync_unified_sidebar_data(
                                &mut unified,
                                active_service,
                                &messenger,
                                &zalo,
                                false,
                            );
                        }
                    }
                }
                UserEvent::ConnectionStateChanged { service, online } => {
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    if rt.is_online != online {
                        rt.is_online = online;
                        if !online {
                            unified
                                .aggregator
                                .set_service_status(service, ServiceFeedStatus::Offline);
                        } else if !rt.is_offline_page {
                            let cur_status = match service {
                                ServiceId::Messenger => unified.aggregator.messenger_status,
                                ServiceId::Zalo => unified.aggregator.zalo_status,
                            };
                            if cur_status == ServiceFeedStatus::Offline {
                                let restored = if rt.has_committed_page {
                                    ServiceFeedStatus::Ready
                                } else {
                                    ServiceFeedStatus::Loading
                                };
                                unified.aggregator.set_service_status(service, restored);
                            }
                        }
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                        if active_tab == ViewTab::Unified {
                            if online {
                                let target_rt = match service {
                                    ServiceId::Messenger => &messenger,
                                    ServiceId::Zalo => &zalo,
                                };
                                if !target_rt.deferred_load {
                                    let _ = target_rt.webview.evaluate_script(
                                        "window.__chathubRefreshUnified && window.__chathubRefreshUnified();",
                                    );
                                }
                            }
                            sync_unified_sidebar_data(
                                &mut unified,
                                active_service,
                                &messenger,
                                &zalo,
                                false,
                            );
                        }
                    }
                }
                UserEvent::RetryLoad(service) => {
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    rt.deferred_load = false;
                    rt.expecting_manual_load = true;
                    rt.is_offline_page = false;
                    rt.overlay_yielded = false;
                    rt.sidebar_collapsed = false;
                    rt.archive_backfilling = false;
                    rt.active_thread_key = None;
                    rt.active_thread_title = None;
                    let _ = rt.webview.load_url(service.home_url());
                    sync_backfill_menu_label(
                        &archive_menu_handles,
                        messenger.archive_backfilling || zalo.archive_backfilling,
                    );
                    unified
                        .aggregator
                        .set_service_status(service, ServiceFeedStatus::Loading);
                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    sync_unified_overlay(
                        &window,
                        &mut unified,
                        active_tab,
                        is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                        sidebar_w,
                    );
                    let scrapers_on = should_enable_unified_scrapers(
                        &window,
                        active_tab,
                        sidebar_w,
                        is_active_service_collapsed(active_service, &messenger, &zalo),
                    );
                    sync_unified_service_scrapers(
                        &mut unified,
                        &messenger,
                        &zalo,
                        scrapers_on,
                        false,
                    );
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );
                    if active_tab == ViewTab::Unified {
                        sync_unified_sidebar_data(
                            &mut unified,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                    }
                }
                UserEvent::UnreadCountChanged(service, count) => {
                    let changed = match service {
                        ServiceId::Messenger => {
                            let prev = messenger.unread_count;
                            messenger.unread_count = count;
                            prev != count
                        }
                        ServiceId::Zalo => {
                            let prev = zalo.unread_count;
                            zalo.unread_count = count;
                            prev != count
                        }
                    };
                    if changed {
                        tooltip_reset_deadline = None;
                        sync_badge_and_tooltip(&tray_icon, &messenger, &zalo);
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                        if active_tab == ViewTab::Unified {
                            if is_app_window_visible(&window) {
                                let target_rt = match service {
                                    ServiceId::Messenger => &messenger,
                                    ServiceId::Zalo => &zalo,
                                };
                                if !target_rt.deferred_load {
                                    let _ = target_rt.webview.evaluate_script(
                                        "window.__chathubRefreshUnified && window.__chathubRefreshUnified();",
                                    );
                                }
                            }
                            sync_unified_sidebar_data(
                                &mut unified,
                                active_service,
                                &messenger,
                                &zalo,
                                false,
                            );
                        }
                    }
                }
                UserEvent::SidebarWidthChanged { width, collapsed } => {
                    let mut changed = false;
                    if messenger.sidebar_collapsed != collapsed {
                        messenger.sidebar_collapsed = collapsed;
                        changed = true;
                    }
                    if !collapsed
                        && (220..=520).contains(&width)
                        && messenger_sidebar_width != Some(width)
                    {
                        messenger_sidebar_width = Some(width);
                        sync_zalo_sidebar_width(&zalo, messenger_sidebar_width);
                        changed = true;
                    }
                    if changed {
                        let sidebar_w =
                            compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                        sync_unified_overlay(
                            &window,
                            &mut unified,
                            active_tab,
                            is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                            sidebar_w,
                        );
                        sync_archive_overlay_bounds(
                            &archive_overlay,
                            &window,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            sidebar_w,
                        );
                        let scrapers_on = should_enable_unified_scrapers(
                            &window,
                            active_tab,
                            sidebar_w,
                            is_active_service_collapsed(active_service, &messenger, &zalo),
                        );
                        sync_unified_service_scrapers(
                            &mut unified,
                            &messenger,
                            &zalo,
                            scrapers_on,
                            false,
                        );
                    }
                }
                UserEvent::OpenExternal(service, url) => {
                    if let Some(ext) = safe_external_url_for(service, &url) {
                        let _ = open::that_detached(ext);
                    }
                }
                UserEvent::IncomingNotification(incoming) => {
                    let visible = is_app_window_visible(&window);
                    let focused = window.is_focused();
                    match notification_coordinator.evaluate(
                        incoming,
                        active_service,
                        visible,
                        focused,
                    ) {
                        notify::NotificationDecision::Emit(dispatch) => {
                            if debug_log_enabled() {
                                eprintln!(
                                    "[chathub:{:?}] NOTIFY_EMIT summary={}",
                                    dispatch.service, dispatch.is_summary
                                );
                            }
                            if let Some(ref notifier) = native_notifier {
                                notifier.post_notification(&dispatch);
                            }
                        }
                        notify::NotificationDecision::Suppress(reason) => {
                            if debug_log_enabled() {
                                eprintln!("[chathub] NOTIFY_SUPPRESS reason={reason:?}");
                            }
                        }
                    }
                }
                UserEvent::NotificationClicked(click) => {
                    close_archive_overlay(
                        &mut archive_overlay,
                        &window,
                        active_service,
                        &mut messenger,
                        &mut zalo,
                    );
                    let was_hidden = !is_app_window_visible(&window);
                    unhide_nsapp();
                    if window.is_minimized() {
                        window.set_minimized(false);
                    }
                    window.set_visible(true);
                    window.set_focus();
                    tray_toggle_item.set_text("Ẩn ChatHub");

                    let prev_tab = active_tab;
                    let prev_service = active_service;
                    active_service = click.service;
                    if active_tab != ViewTab::Unified {
                        active_tab = match click.service {
                            ServiceId::Messenger => ViewTab::Messenger,
                            ServiceId::Zalo => ViewTab::Zalo,
                        };
                    }

                    let target_needs_bounds = match active_service {
                        ServiceId::Messenger => messenger.needs_bounds_sync,
                        ServiceId::Zalo => zalo.needs_bounds_sync,
                    };
                    if target_needs_bounds {
                        let (_, content_rect) = compute_layout_rects(&window);
                        match active_service {
                            ServiceId::Messenger => {
                                sync_bounds_if_needed(&mut messenger, content_rect)
                            }
                            ServiceId::Zalo => sync_bounds_if_needed(&mut zalo, content_rect),
                        }
                    }

                    let triggered_deferred_load = match active_service {
                        ServiceId::Messenger => {
                            let started = ensure_service_loaded(&mut messenger);
                            if prev_service != ServiceId::Messenger {
                                let _ = messenger.webview.set_visible(true);
                                let _ = zalo.webview.set_visible(false);
                            }
                            let _ = messenger.webview.focus();
                            started
                        }
                        ServiceId::Zalo => {
                            let started = ensure_service_loaded(&mut zalo);
                            if prev_service != ServiceId::Zalo {
                                let _ = zalo.webview.set_visible(true);
                                let _ = messenger.webview.set_visible(false);
                            }
                            let _ = zalo.webview.focus();
                            started
                        }
                    };

                    if !messenger.deferred_load && !zalo.deferred_load {
                        warmup_deadline = None;
                    }

                    let target_thread_id = click.thread_id.unwrap_or_default();
                    let target_title = click.title;
                    if !target_thread_id.is_empty() || !target_title.is_empty() {
                        if triggered_deferred_load {
                            pending_open_thread = Some((
                                click.service,
                                target_thread_id.clone(),
                                target_title,
                            ));
                        } else {
                            pending_open_thread = None;
                            if let (Ok(id_json), Ok(title_json)) = (
                                serde_json::to_string(&target_thread_id),
                                serde_json::to_string(&target_title),
                            ) {
                                let script = format!(
                                    "window.__chathubOpenThread && window.__chathubOpenThread({id_json}, {title_json});"
                                );
                                let target_rt = match active_service {
                                    ServiceId::Messenger => &messenger,
                                    ServiceId::Zalo => &zalo,
                                };
                                let _ = target_rt.webview.evaluate_script(&script);
                            }
                        }
                        if !target_thread_id.is_empty() {
                            unified
                                .aggregator
                                .set_active_selection(click.service, target_thread_id);
                        }
                    } else {
                        pending_open_thread = None;
                        if prev_tab != active_tab || prev_service != active_service {
                            unified.aggregator.clear_active_override();
                        }
                    }

                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    sync_unified_overlay(
                        &window,
                        &mut unified,
                        active_tab,
                        is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                        sidebar_w,
                    );
                    let scrapers_on = should_enable_unified_scrapers(
                        &window,
                        active_tab,
                        sidebar_w,
                        is_active_service_collapsed(active_service, &messenger, &zalo),
                    );
                    sync_unified_service_scrapers(
                        &mut unified,
                        &messenger,
                        &zalo,
                        scrapers_on,
                        prev_tab != active_tab || was_hidden,
                    );
                    if active_tab == ViewTab::Unified {
                        sync_unified_sidebar_data(
                            &mut unified,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                    }
                    window.set_title(&format!("ChatHub — {}", active_tab.display_name()));
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );
                    sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                    if !is_smoke_test && (prev_tab != active_tab || prev_service != active_service)
                    {
                        save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                    }
                }
                UserEvent::TrayToggle => {
                    if is_app_window_visible(&window) && window.is_focused() {
                        window.set_visible(false);
                        tray_toggle_item.set_text("Hiện ChatHub");
                    } else {
                        unhide_nsapp();
                        window.set_visible(true);
                        window.set_focus();
                        if let Some(ref av) = archive_overlay {
                            let _ = av.webview.focus();
                        } else {
                            let active_rt = match active_service {
                                ServiceId::Messenger => &messenger,
                                ServiceId::Zalo => &zalo,
                            };
                            let _ = active_rt.webview.focus();
                        }
                        tray_toggle_item.set_text("Ẩn ChatHub");
                    }
                    sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    let scrapers_on = should_enable_unified_scrapers(
                        &window,
                        active_tab,
                        sidebar_w,
                        is_active_service_collapsed(active_service, &messenger, &zalo),
                    );
                    sync_unified_service_scrapers(
                        &mut unified,
                        &messenger,
                        &zalo,
                        scrapers_on,
                        false,
                    );
                }
                UserEvent::LogoutRequested(service) => {
                    let already_logging_out = match service {
                        ServiceId::Messenger => messenger.is_logging_out,
                        ServiceId::Zalo => zalo.is_logging_out,
                    };
                    if already_logging_out {
                        // Guard against duplicate clicks while dialog/wipe is in flight.
                    } else {
                        unhide_nsapp();
                        window.set_visible(true);
                        window.set_focus();
                        tray_toggle_item.set_text("Ẩn ChatHub");

                        match service {
                            ServiceId::Messenger => messenger.is_logging_out = true,
                            ServiceId::Zalo => zalo.is_logging_out = true,
                        }

                        let svc_name = service.display_name();
                        let choice = rfd::MessageDialog::new()
                            .set_level(rfd::MessageLevel::Info)
                            .set_title(format!("Đăng xuất {svc_name}"))
                            .set_description(format!(
                                "Bạn có chắc muốn đăng xuất khỏi tài khoản {svc_name}?\nPhiên đăng nhập {svc_name} sẽ bị xóa mà không ảnh hưởng tab còn lại."
                            ))
                            .set_buttons(rfd::MessageButtons::OkCancelCustom(
                                "Đăng xuất".to_string(),
                                "Hủy".to_string(),
                            ))
                            .show();

                        if choice == rfd::MessageDialogResult::Custom("Đăng xuất".to_string())
                            || choice == rfd::MessageDialogResult::Ok
                        {
                            let done_proxy = proxy.clone();
                            let rt = match service {
                                ServiceId::Messenger => &mut messenger,
                                ServiceId::Zalo => &mut zalo,
                            };
                            clear_service_data_and_then(&rt.webview, service, move || {
                                let _ = done_proxy.send_event(UserEvent::LogoutDataCleared(service));
                            });
                        } else {
                            match service {
                                ServiceId::Messenger => messenger.is_logging_out = false,
                                ServiceId::Zalo => zalo.is_logging_out = false,
                            }
                        }
                    }
                }
                UserEvent::LogoutDataCleared(service) => {
                    if pending_open_thread
                        .as_ref()
                        .is_some_and(|(pending_svc, _, _)| *pending_svc == service)
                    {
                        pending_open_thread = None;
                    }
                    close_archive_overlay(
                        &mut archive_overlay,
                        &window,
                        active_service,
                        &mut messenger,
                        &mut zalo,
                    );
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    rt.is_logging_out = false;
                    rt.deferred_load = false;
                    rt.unread_count = 0;
                    rt.is_offline_page = false;
                    rt.has_committed_page = false;
                    rt.expecting_manual_load = true;
                    rt.overlay_yielded = false;
                    rt.sidebar_collapsed = false;
                    rt.active_thread_key = None;
                    rt.active_thread_title = None;
                    let was_backfilling = rt.archive_backfilling;
                    stop_backfill_on_service(rt);
                    archive_media_queue.clear_service(service);
                    let any_backfilling = messenger.archive_backfilling || zalo.archive_backfilling;
                    sync_backfill_menu_label(&archive_menu_handles, any_backfilling);
                    if was_backfilling {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "backfill_status",
                                    "status": {
                                        "service": service.as_str(),
                                        "done": true,
                                        "reason": "stopped",
                                    }
                                }),
                            );
                        }
                    }
                    let rt_reload = match service {
                        ServiceId::Messenger => &messenger,
                        ServiceId::Zalo => &zalo,
                    };
                    let _ = rt_reload.webview.load_url(service.home_url());
                    unified.aggregator.clear_service(service, ServiceFeedStatus::Auth);
                    if !messenger.deferred_load && !zalo.deferred_load {
                        warmup_deadline = None;
                    }
                    // If logging out the currently displayed service while in Unified mode,
                    // switch to that service's standalone tab so the full login/QR screen is unobstructed.
                    if active_tab == ViewTab::Unified && service == active_service {
                        active_tab = match service {
                            ServiceId::Messenger => ViewTab::Messenger,
                            ServiceId::Zalo => ViewTab::Zalo,
                        };
                        window.set_title(&format!("ChatHub — {}", active_tab.display_name()));
                        sync_unified_service_scrapers(&mut unified, &messenger, &zalo, false, false);
                    }
                    sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    sync_unified_overlay(
                        &window,
                        &mut unified,
                        active_tab,
                        is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                        sidebar_w,
                    );
                    tooltip_reset_deadline = None;
                    sync_badge_and_tooltip(&tray_icon, &messenger, &zalo);
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );
                    sync_unified_sidebar_data(
                        &mut unified,
                        active_service,
                        &messenger,
                        &zalo,
                        true,
                    );
                    if !is_smoke_test {
                        save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                    }
                }
                UserEvent::OpenImagePreview {
                    service,
                    source,
                    title_hint,
                } => match source {
                    ImagePreviewSource::Base64(raw_b64) => {
                        let stripped = strip_data_url_base64(&raw_b64);
                        if let Ok(bytes) = decode_base64(stripped) {
                            next_preview_request_id = next_preview_request_id.wrapping_add(1);
                            let image_id = generate_ipc_token();
                            if let Ok(validated) = write_preview_image_bytes(&bytes, &image_id) {
                                viewer_store.open_validated(
                                    validated,
                                    service,
                                    title_hint,
                                    event_loop_target,
                                    &window,
                                    &proxy,
                                );
                            }
                        }
                    }
                    ImagePreviewSource::RemoteUrl(url) => {
                        if is_allowed_image_preview_url(service, &url) {
                            next_preview_request_id = next_preview_request_id.wrapping_add(1);
                            let req_id = next_preview_request_id;
                            let nonce = generate_ipc_token();
                            if let Ok(tmp_path) = allocate_preview_temp_path(req_id, &nonce) {
                                let rt = match service {
                                    ServiceId::Messenger => &messenger,
                                    ServiceId::Zalo => &zalo,
                                };
                                let started = start_preview_download_url(
                                    &rt.webview,
                                    rt.mac_handles.as_ref(),
                                    req_id,
                                    service,
                                    &url,
                                    tmp_path.clone(),
                                    title_hint,
                                );
                                if started {
                                    archive_media_queue.set_user_preview_busy(1);
                                } else {
                                    let _ = std::fs::remove_file(&tmp_path);
                                }
                            }
                        }
                    }
                },
                UserEvent::PreviewDownloadCompleted(result) => {
                    archive_media_queue.set_user_preview_busy(-1);
                    dispatch_pending_archive_media(
                        &mut archive_media_queue,
                        &archive_worker,
                        &messenger,
                        &zalo,
                    );
                    if debug_log_enabled() {
                        eprintln!(
                            "[chathub:{:?}] PREVIEW_DOWNLOAD_DONE req={} ok={}",
                            result.service, result.request_id, result.success
                        );
                    }
                    let is_stale = result.request_id != next_preview_request_id;
                    if !result.success || is_stale {
                        let _ = std::fs::remove_file(&result.temp_path);
                    } else {
                        let new_id = generate_ipc_token();
                        if let Ok(validated) =
                            validate_and_finalize_downloaded_preview(&result.temp_path, &new_id)
                        {
                            viewer_store.open_validated(
                                validated,
                                result.service,
                                result.title_hint,
                                event_loop_target,
                                &window,
                                &proxy,
                            );
                        }
                    }
                }
                UserEvent::ImageViewerReady(win_id) => {
                    if let Some(rt) = viewer_store.viewers.get_mut(&win_id) {
                        rt.ready = true;
                        if let Some(payload) = rt.pending_payload.take() {
                            eval_viewer_load_image(&rt.webview, &payload);
                        }
                    }
                }
                UserEvent::ImageViewerTogglePin(win_id) => {
                    if let Some(rt) = viewer_store.viewers.get_mut(&win_id) {
                        rt.pinned = !rt.pinned;
                        rt.window.set_always_on_top(rt.pinned);
                        sync_viewer_window_stage_manager(
                            &rt.window,
                            &window,
                            rt.pinned,
                            is_app_window_visible(&window),
                        );
                        rt.ordered_above = true;
                        let script = format!(
                            "window.__chathubSetPinned && window.__chathubSetPinned({});",
                            rt.pinned
                        );
                        let _ = rt.webview.evaluate_script(&script);
                        let msg = if rt.pinned {
                            "Đã ghim nổi trên cùng"
                        } else {
                            "Đã bỏ ghim"
                        };
                        eval_viewer_toast(&rt.webview, msg, false);
                    }
                }
                UserEvent::ImageViewerCopy(win_id) => {
                    if let Some(rt) = viewer_store.viewers.get(&win_id) {
                        if copy_image_file_to_pasteboard(&rt.file_path) {
                            eval_viewer_toast(&rt.webview, "Đã sao chép ảnh", false);
                        } else {
                            eval_viewer_toast(&rt.webview, "Không thể sao chép ảnh", true);
                        }
                    }
                }
                UserEvent::ImageViewerSave(win_id) => {
                    if let Some(rt) = viewer_store.viewers.get(&win_id) {
                        let suggested = build_viewer_save_name(rt.service, &rt.title);
                        match save_preview_image_to_downloads(&rt.file_path, &suggested) {
                            Ok(saved_name) => {
                                eval_viewer_toast(
                                    &rt.webview,
                                    &format!("Đã lưu {saved_name} vào Downloads"),
                                    false,
                                );
                            }
                            Err(_) => {
                                eval_viewer_toast(
                                    &rt.webview,
                                    "Không thể lưu ảnh vào Downloads",
                                    true,
                                );
                            }
                        }
                    }
                }
                UserEvent::ImageViewerOpenPreviewApp(win_id) => {
                    if let Some(rt) = viewer_store.viewers.get_mut(&win_id) {
                        match open_preview_image_in_mac_preview(&rt.file_path) {
                            Ok(()) => {
                                rt.handed_to_preview = true;
                                eval_viewer_toast(&rt.webview, "Đã mở bằng Preview", false);
                            }
                            Err(_) => {
                                eval_viewer_toast(&rt.webview, "Không thể mở Preview", true);
                            }
                        }
                    }
                }
                UserEvent::ImageViewerClose(win_id) => {
                    viewer_store.close_viewer(win_id, &window);
                }
                UserEvent::ImageViewerDimensions(win_id, img_w, img_h) => {
                    if let Some(rt) = viewer_store.viewers.get_mut(&win_id) {
                        if rt.needs_dimension_fit && img_w > 0 && img_h > 0 {
                            rt.needs_dimension_fit = false;
                            let monitor_handle = rt
                                .window
                                .current_monitor()
                                .or_else(|| window.current_monitor());
                            let new_size = compute_viewer_window_size(
                                Some(img_w),
                                Some(img_h),
                                monitor_handle.as_ref(),
                            );
                            resize_and_position_existing_viewer(rt, new_size, &window, true);
                        }
                    }
                }
                UserEvent::OpenArchive => {
                    unhide_nsapp();
                    if window.is_minimized() {
                        window.set_minimized(false);
                    }
                    window.set_visible(true);
                    window.set_focus();
                    tray_toggle_item.set_text("Ẩn ChatHub");

                    let active_rt = match active_service {
                        ServiceId::Messenger => &messenger,
                        ServiceId::Zalo => &zalo,
                    };
                    flush_archive_capture_on_service(active_rt);

                    let target = match active_rt.active_thread_key.as_deref().filter(|k| !k.is_empty())
                    {
                        Some(tk) => ArchiveOverlayTarget::ActiveThread {
                            service: active_service,
                            thread_key: tk.to_string(),
                            thread_title: active_rt
                                .active_thread_title
                                .clone()
                                .unwrap_or_default(),
                            around_id: None,
                            highlight_query: None,
                        },
                        None => ArchiveOverlayTarget::AllThreads,
                    };

                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    open_archive_overlay(
                        &mut archive_overlay,
                        target,
                        &archive_viewer_html,
                        &archive_ipc_token,
                        archive_worker.media_store(),
                        &window,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        sidebar_w,
                        &archive_worker,
                        &proxy,
                    );
                }
                UserEvent::ActiveThreadChanged {
                    service,
                    thread_id,
                    thread_title,
                } => {
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    if thread_id.is_empty() {
                        rt.active_thread_key = None;
                        rt.active_thread_title = None;
                    } else {
                        rt.active_thread_key = Some(thread_id.clone());
                        if !thread_title.is_empty() {
                            rt.active_thread_title = Some(thread_title.clone());
                        }
                        archive_worker.send(ArchiveCommand::GetThreadArchiveHint {
                            service,
                            thread_key: thread_id,
                            thread_title: if thread_title.is_empty() {
                                None
                            } else {
                                Some(thread_title)
                            },
                        });
                    }
                }
                UserEvent::OpenInlineArchive {
                    service,
                    thread_id,
                    thread_title,
                } => {
                    unhide_nsapp();
                    if window.is_minimized() {
                        window.set_minimized(false);
                    }
                    window.set_visible(true);
                    window.set_focus();
                    tray_toggle_item.set_text("Ẩn ChatHub");

                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    if !thread_id.is_empty() {
                        rt.active_thread_key = Some(thread_id.clone());
                    }
                    if !thread_title.is_empty() {
                        rt.active_thread_title = Some(thread_title.clone());
                    }
                    flush_archive_capture_on_service(rt);

                    let target = if !thread_id.is_empty() {
                        ArchiveOverlayTarget::ActiveThread {
                            service,
                            thread_key: thread_id,
                            thread_title,
                            around_id: None,
                            highlight_query: None,
                        }
                    } else {
                        ArchiveOverlayTarget::AllThreads
                    };
                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    open_archive_overlay(
                        &mut archive_overlay,
                        target,
                        &archive_viewer_html,
                        &archive_ipc_token,
                        archive_worker.media_store(),
                        &window,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        sidebar_w,
                        &archive_worker,
                        &proxy,
                    );
                }
                UserEvent::UnifiedSearchArchive {
                    request_id,
                    query,
                    service,
                    limit,
                } => {
                    archive_worker.send(ArchiveCommand::SearchUnified {
                        request_id,
                        query: SearchQuery {
                            query,
                            service,
                            limit: Some(limit.clamp(1, 25)),
                            offset: Some(0),
                            ..Default::default()
                        },
                    });
                }
                UserEvent::OpenArchiveHit {
                    service,
                    thread_pk,
                    thread_key,
                    title,
                    message_id,
                    query,
                } => {
                    // Activate the real conversation in the background WITHOUT closing `archive_overlay`.
                    pending_open_thread = None;
                    let prev_service = active_service;
                    active_service = service;

                    let target_needs_bounds = match active_service {
                        ServiceId::Messenger => messenger.needs_bounds_sync,
                        ServiceId::Zalo => zalo.needs_bounds_sync,
                    };
                    if target_needs_bounds {
                        let (_, content_rect) = compute_layout_rects(&window);
                        match active_service {
                            ServiceId::Messenger => {
                                sync_bounds_if_needed(&mut messenger, content_rect)
                            }
                            ServiceId::Zalo => sync_bounds_if_needed(&mut zalo, content_rect),
                        }
                    }

                    let triggered_deferred_load = match active_service {
                        ServiceId::Messenger => {
                            if !thread_key.trim().is_empty() {
                                messenger.active_thread_key = Some(thread_key.trim().to_string());
                            }
                            if !title.trim().is_empty() {
                                messenger.active_thread_title = Some(title.trim().to_string());
                            }
                            ensure_service_loaded(&mut messenger)
                        }
                        ServiceId::Zalo => {
                            if !thread_key.trim().is_empty() {
                                zalo.active_thread_key = Some(thread_key.trim().to_string());
                            }
                            if !title.trim().is_empty() {
                                zalo.active_thread_title = Some(title.trim().to_string());
                            }
                            ensure_service_loaded(&mut zalo)
                        }
                    };

                    if !messenger.deferred_load && !zalo.deferred_load {
                        warmup_deadline = None;
                    }

                    if !thread_key.trim().is_empty() || !title.trim().is_empty() {
                        if triggered_deferred_load {
                            pending_open_thread = Some((service, thread_key.clone(), title.clone()));
                        } else if let (Ok(id_json), Ok(title_json)) = (
                            serde_json::to_string(&thread_key),
                            serde_json::to_string(&title),
                        ) {
                            let safe_id = escape_json_for_js_script(&id_json);
                            let safe_title = escape_json_for_js_script(&title_json);
                            let script = format!(
                                "window.__chathubOpenThread && window.__chathubOpenThread({safe_id}, {safe_title});"
                            );
                            let target_rt = match active_service {
                                ServiceId::Messenger => &messenger,
                                ServiceId::Zalo => &zalo,
                            };
                            let _ = target_rt.webview.evaluate_script(&script);
                        }
                        if !thread_key.trim().is_empty() {
                            unified
                                .aggregator
                                .set_active_selection(service, thread_key.clone());
                        }
                    }

                    let sidebar_w = compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    sync_unified_overlay(
                        &window,
                        &mut unified,
                        active_tab,
                        is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                        sidebar_w,
                    );
                    if active_tab == ViewTab::Unified {
                        sync_unified_sidebar_data(
                            &mut unified,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                    }
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );

                    open_archive_overlay(
                        &mut archive_overlay,
                        ArchiveOverlayTarget::ThreadPk {
                            thread_pk,
                            around_id: Some(message_id),
                            highlight_query: if query.trim().is_empty() {
                                None
                            } else {
                                Some(query)
                            },
                        },
                        &archive_viewer_html,
                        &archive_ipc_token,
                        archive_worker.media_store(),
                        &window,
                        active_tab,
                        active_service,
                        &messenger,
                        &zalo,
                        sidebar_w,
                        &archive_worker,
                        &proxy,
                    );
                    if !is_smoke_test && prev_service != active_service {
                        save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                    }
                }
                UserEvent::ArchiveMessagesBatch(batch) => {
                    last_known_tz_offset_mins = Some(batch.tz_offset_mins);
                    let rt = match batch.service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    if rt.active_thread_key.is_none() && !batch.thread_key.trim().is_empty() {
                        rt.active_thread_key = Some(batch.thread_key.trim().to_string());
                    }
                    if rt.active_thread_title.is_none() && !batch.thread_title.trim().is_empty() {
                        rt.active_thread_title = Some(batch.thread_title.trim().to_string());
                    }
                    archive_worker.send(ArchiveCommand::IngestBatch(batch));
                }
                UserEvent::ArchiveBackfillStatus {
                    service,
                    thread_id,
                    added,
                    scanned,
                    done,
                    reason,
                } => {
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    if rt.archive_backfilling != !done {
                        rt.archive_backfilling = !done;
                        let any_backfilling =
                            messenger.archive_backfilling || zalo.archive_backfilling;
                        sync_backfill_menu_label(&archive_menu_handles, any_backfilling);
                        if archive_overlay.is_some() {
                            sync_service_visibility_with_archive(
                                active_service,
                                &messenger,
                                &zalo,
                                true,
                            );
                        }
                    }
                    if let Some(ref av) = archive_overlay {
                        eval_archive_overlay_event(
                            av,
                            &serde_json::json!({
                                "type": "backfill_status",
                                "status": {
                                    "service": service.as_str(),
                                    "thread_id": thread_id,
                                    "added": added,
                                    "scanned": scanned,
                                    "done": done,
                                    "reason": reason,
                                }
                            }),
                        );
                    }
                }
                UserEvent::ArchiveMediaDownloadCompleted(result) => {
                    if debug_log_enabled() {
                        eprintln!(
                            "[chathub:{:?}] ARCHIVE_MEDIA_DONE job={} ok={}",
                            result.service, result.job_id, result.success
                        );
                    }
                    if let Some((svc, url)) = archive_media_queue.complete_job(result.job_id) {
                        if result.success {
                            archive_worker.send(ArchiveCommand::FinalizeDownloadedMedia {
                                service: svc,
                                url,
                                temp_path: result.temp_path,
                            });
                        } else {
                            let _ = std::fs::remove_file(&result.temp_path);
                            archive_worker.send(ArchiveCommand::MarkMediaDownloadFailed {
                                service: svc,
                                url,
                            });
                        }
                    } else {
                        let _ = std::fs::remove_file(&result.temp_path);
                    }
                    dispatch_pending_archive_media(
                        &mut archive_media_queue,
                        &archive_worker,
                        &messenger,
                        &zalo,
                    );
                }
                UserEvent::ArchiveWorkerEvent(ev) => match *ev {
                    ArchiveEvent::BatchIngested {
                        thread_pk,
                        changed_count,
                        pending_media,
                    } => {
                        for job in pending_media {
                            archive_media_queue.enqueue(job);
                        }
                        dispatch_pending_archive_media(
                            &mut archive_media_queue,
                            &archive_worker,
                            &messenger,
                            &zalo,
                        );
                        if changed_count > 0 {
                            if let Some(ref av) = archive_overlay {
                                let now = Instant::now();
                                let should_push = last_archive_live_refresh.is_none_or(|prev| {
                                    now.duration_since(prev) >= Duration::from_millis(900)
                                });
                                if should_push {
                                    last_archive_live_refresh = Some(now);
                                    eval_archive_overlay_event(
                                        av,
                                        &serde_json::json!({
                                            "type": "live_update",
                                            "thread_pk": thread_pk,
                                        }),
                                    );
                                }
                            }
                        }
                    }
                    ArchiveEvent::MediaStored { updated_messages } => {
                        if updated_messages > 0 {
                            if let Some(ref av) = archive_overlay {
                                eval_archive_overlay_event(
                                    av,
                                    &serde_json::json!({ "type": "live_update" }),
                                );
                            }
                        }
                    }
                    ArchiveEvent::PendingMediaLoaded(jobs) => {
                        for job in jobs {
                            archive_media_queue.enqueue(job);
                        }
                        dispatch_pending_archive_media(
                            &mut archive_media_queue,
                            &archive_worker,
                            &messenger,
                            &zalo,
                        );
                    }
                    ArchiveEvent::ServiceArchiveConfig {
                        media_enabled,
                        media_max_bytes,
                        messenger_excluded,
                        zalo_excluded,
                    } => {
                        if !media_enabled {
                            archive_media_queue.clear_all_pending();
                        }
                        sync_archive_media_menu_checks(
                            &archive_menu_handles,
                            media_enabled,
                            media_max_bytes,
                        );
                        sync_service_archive_config(&messenger, media_enabled, &messenger_excluded);
                        sync_service_archive_config(&zalo, media_enabled, &zalo_excluded);
                        latest_archive_config = Some((
                            media_enabled,
                            media_max_bytes,
                            messenger_excluded,
                            zalo_excluded,
                        ));
                    }
                    ArchiveEvent::ThreadArchiveHint(hint) => {
                        if let Some(svc) = ServiceId::from_str_id(&hint.service) {
                            let target_rt = match svc {
                                ServiceId::Messenger => &messenger,
                                ServiceId::Zalo => &zalo,
                            };
                            push_thread_archive_hint_to_service(target_rt, &hint);
                        }
                    }
                    ArchiveEvent::ThreadsLoaded {
                        request_id,
                        threads,
                    } => {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "threads",
                                    "request_id": request_id,
                                    "force_list": request_id == 0,
                                    "threads": threads,
                                }),
                            );
                        }
                    }
                    ArchiveEvent::MessagesLoaded { request_id, page } => {
                        if let Some(ref mut av) = archive_overlay {
                            let prepend = av.prepend_req_ids.remove(&request_id);
                            if let Some(ref t) = page.thread {
                                if let Some(svc) = ServiceId::from_str_id(&t.service) {
                                    av.viewed_thread =
                                        Some((svc, t.thread_key.clone(), t.title.clone()));
                                }
                            }
                            let (hl_msg_id, hl_terms) = if request_id == 0 {
                                av.pending_highlight
                                    .take()
                                    .map(|(mid, terms)| (mid, Some(terms)))
                                    .unwrap_or((None, None))
                            } else {
                                (None, None)
                            };
                            let mut payload = serde_json::json!({
                                "type": "messages",
                                "request_id": request_id,
                                "prepend": prepend,
                                "page": page,
                            });
                            if let Some(mid) = hl_msg_id {
                                payload["highlight_message_id"] = serde_json::json!(mid);
                            }
                            if let Some(terms) = hl_terms {
                                payload["highlight_terms"] = serde_json::json!(terms);
                            }
                            eval_archive_overlay_event(av, &payload);
                        }
                    }
                    ArchiveEvent::ResolvedThreadNotFound {
                        request_id,
                        service,
                        thread_key,
                        title,
                    } => {
                        if let Some(ref mut av) = archive_overlay {
                            av.viewed_thread = None;
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "resolved_not_found",
                                    "request_id": request_id,
                                    "service": service.as_str(),
                                    "thread_key": thread_key,
                                    "title": title,
                                }),
                            );
                        }
                    }
                    ArchiveEvent::SearchResults { request_id, page } => {
                        if let Some(ref mut av) = archive_overlay {
                            let append = av.append_search_req_ids.remove(&request_id);
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "search_results",
                                    "request_id": request_id,
                                    "append": append,
                                    "page": page,
                                }),
                            );
                        }
                    }
                    ArchiveEvent::UnifiedSearchResults {
                        request_id,
                        query,
                        page,
                    } => {
                        if unified.ready {
                            let payload = serde_json::json!({
                                "request_id": request_id,
                                "query": query,
                                "page": page,
                            });
                            if let Ok(json) = serde_json::to_string(&payload) {
                                let safe_json = escape_json_for_js_script(&json);
                                let script = format!(
                                    "window.__chathubRenderArchiveHits && window.__chathubRenderArchiveHits({safe_json});"
                                );
                                let _ = unified.webview.evaluate_script(&script);
                            }
                        }
                    }
                    ArchiveEvent::StatsLoaded(stats) => {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "stats",
                                    "stats": stats,
                                }),
                            );
                        }
                    }
                    ArchiveEvent::SettingsUpdated(stats) => {
                        sync_archive_media_menu_checks(
                            &archive_menu_handles,
                            stats.settings.media_save_enabled,
                            stats.settings.media_max_bytes,
                        );
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "toast",
                                    "message": "Đã cập nhật cài đặt lưu ảnh.",
                                }),
                            );
                        }
                    }
                    ArchiveEvent::BlacklistUpdated { list, stats } => {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "blacklist",
                                    "list": list,
                                    "stats": stats,
                                    "toast": "Đã cập nhật danh sách loại trừ.",
                                }),
                            );
                        }
                    }
                    ArchiveEvent::BlacklistLoaded(list) => {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "blacklist",
                                    "list": list,
                                }),
                            );
                        }
                    }
                    ArchiveEvent::ThreadDeleted { thread_pk, stats } => {
                        if let Some(ref mut av) = archive_overlay {
                            av.viewed_thread = None;
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "thread_deleted",
                                    "thread_pk": thread_pk,
                                    "stats": stats,
                                }),
                            );
                        }
                    }
                    ArchiveEvent::ArchiveWiped(stats) => {
                        archive_media_queue.clear_all_pending();
                        if let Some(ref mut av) = archive_overlay {
                            av.viewed_thread = None;
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "archive_wiped",
                                    "stats": stats,
                                }),
                            );
                        } else {
                            let _ = tray_icon
                                .set_tooltip(Some("ChatHub — Đã xóa toàn bộ kho lưu trữ cục bộ"));
                            tooltip_reset_deadline = Some(Instant::now() + TOOLTIP_RESET_DELAY);
                        }
                    }
                    ArchiveEvent::ImportProgress(progress) => {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "import_progress",
                                    "progress": progress,
                                }),
                            );
                        }
                    }
                    ArchiveEvent::ImportCompleted { report, stats } => {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "import_completed",
                                    "report": report,
                                    "stats": stats,
                                }),
                            );
                        } else {
                            let _ = tray_icon.set_tooltip(Some(format!(
                                "ChatHub — Import xong {} tin ({} hội thoại)",
                                report.messages_imported, report.threads_imported
                            )));
                            tooltip_reset_deadline = Some(Instant::now() + TOOLTIP_RESET_DELAY);
                        }
                    }
                    ArchiveEvent::ExportCompleted(report) => {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "export_completed",
                                    "report": report,
                                }),
                            );
                        } else {
                            let _ = tray_icon.set_tooltip(Some(format!(
                                "ChatHub — Đã xuất {} tin nhắn",
                                report.message_count
                            )));
                            tooltip_reset_deadline = Some(Instant::now() + TOOLTIP_RESET_DELAY);
                        }
                    }
                    ArchiveEvent::Error(message) => {
                        if let Some(ref av) = archive_overlay {
                            eval_archive_overlay_event(
                                av,
                                &serde_json::json!({
                                    "type": "error",
                                    "message": message,
                                }),
                            );
                        } else {
                            let _ = rfd::MessageDialog::new()
                                .set_level(rfd::MessageLevel::Warning)
                                .set_title("Kho lưu trữ ChatHub")
                                .set_description(&message)
                                .set_buttons(rfd::MessageButtons::Ok)
                                .show();
                        }
                    }
                },
                UserEvent::ArchiveViewerIpc(msg) => {
                    let msg = *msg;
                    let req_id = msg.request_id.unwrap_or(0);
                    match msg.action.as_str() {
                        "ready" => {
                            if let Some(ref mut av) = archive_overlay {
                                av.ready = true;
                                archive_worker.send(ArchiveCommand::ListBlacklist);
                                if messenger.archive_backfilling || zalo.archive_backfilling {
                                    let svc = if messenger.archive_backfilling {
                                        ServiceId::Messenger
                                    } else {
                                        ServiceId::Zalo
                                    };
                                    eval_archive_overlay_event(
                                        av,
                                        &serde_json::json!({
                                            "type": "backfill_status",
                                            "status": {
                                                "service": svc.as_str(),
                                                "done": false,
                                                "reason": "running",
                                            }
                                        }),
                                    );
                                }
                                let initial_target = av
                                    .pending_target
                                    .take()
                                    .unwrap_or(ArchiveOverlayTarget::AllThreads);
                                dispatch_archive_overlay_target(
                                    av,
                                    initial_target,
                                    &archive_worker,
                                );
                            }
                        }
                        "close_archive" => {
                            close_archive_overlay(
                                &mut archive_overlay,
                                &window,
                                active_service,
                                &mut messenger,
                                &mut zalo,
                            );
                        }
                        "resolve_thread" => {
                            if let (Some(svc), Some(tk)) = (
                                msg.service.as_deref().and_then(ServiceId::from_str_id),
                                msg.thread_key,
                            ) {
                                archive_worker.send(ArchiveCommand::ResolveAndQueryMessages {
                                    request_id: req_id,
                                    service: svc,
                                    thread_key: tk,
                                    thread_title: msg.title.filter(|t| !t.trim().is_empty()),
                                    limit: 120,
                                    around_id: None,
                                });
                            }
                        }
                        "get_stats" => {
                            archive_worker.send(ArchiveCommand::GetStats);
                        }
                        "query_threads" => {
                            if let Some(ref mut av) = archive_overlay {
                                av.viewed_thread = None;
                            }
                            let svc = msg.service.as_deref().and_then(ServiceId::from_str_id);
                            archive_worker.send(ArchiveCommand::QueryThreads {
                                request_id: req_id,
                                service: svc,
                                filter_text: msg.filter_text,
                                limit: msg.limit.unwrap_or(200),
                                offset: msg.offset.unwrap_or(0),
                            });
                        }
                        "query_messages" => {
                            if let Some(thread_pk) = msg.thread_pk {
                                if msg.before_id.is_some() {
                                    if let Some(ref mut av) = archive_overlay {
                                        av.prepend_req_ids.insert(req_id);
                                    }
                                }
                                archive_worker.send(ArchiveCommand::QueryMessages {
                                    request_id: req_id,
                                    thread_pk,
                                    limit: msg.limit.unwrap_or(120),
                                    before_id: msg.before_id,
                                    around_id: msg.around_id,
                                });
                            }
                        }
                        "search" => {
                            let offset = msg.offset.unwrap_or(0);
                            if msg.thread_pk.is_none() {
                                if let Some(ref mut av) = archive_overlay {
                                    av.viewed_thread = None;
                                }
                            }
                            if offset > 0 {
                                if let Some(ref mut av) = archive_overlay {
                                    av.append_search_req_ids.insert(req_id);
                                }
                            }
                            archive_worker.send(ArchiveCommand::Search {
                                request_id: req_id,
                                query: SearchQuery {
                                    query: msg.query.unwrap_or_default(),
                                    service: msg.service,
                                    thread_pk: msg.thread_pk,
                                    has_media: msg.has_media.unwrap_or(false),
                                    date_from: msg.date_from,
                                    date_to: msg.date_to,
                                    limit: msg.limit,
                                    offset: Some(offset),
                                },
                            });
                        }
                        "open_media" => {
                            if let Some(sha) = msg.sha256.filter(|s| is_valid_sha256_hex(s)) {
                                let svc = msg
                                    .service
                                    .as_deref()
                                    .and_then(ServiceId::from_str_id)
                                    .unwrap_or(ServiceId::Messenger);
                                archive_worker.send(ArchiveCommand::TouchMedia {
                                    sha256: sha.clone(),
                                });
                                let preview_id = generate_ipc_token();
                                match archive_worker
                                    .media_store()
                                    .copy_to_preview_cache(&sha, &preview_id)
                                {
                                    Ok(validated) => {
                                        viewer_store.open_validated(
                                            validated,
                                            svc,
                                            msg.title,
                                            event_loop_target,
                                            &window,
                                            &proxy,
                                        );
                                    }
                                    Err(_) => {
                                        if let Some(ref av) = archive_overlay {
                                            eval_archive_overlay_event(
                                                av,
                                                &serde_json::json!({
                                                    "type": "toast",
                                                    "message": "Không tìm thấy tệp ảnh cục bộ này.",
                                                    "is_error": true,
                                                }),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        "start_backfill" => {
                            let scope = msg.scope.as_deref().unwrap_or("all");
                            let viewed_mismatch = archive_overlay
                                .as_ref()
                                .and_then(|av| av.viewed_thread.as_ref())
                                .is_some_and(|(v_svc, v_key, v_title)| {
                                    let active_rt = match active_service {
                                        ServiceId::Messenger => &messenger,
                                        ServiceId::Zalo => &zalo,
                                    };
                                    let same_thread = *v_svc == active_service
                                        && match active_rt.active_thread_key.as_deref() {
                                            Some(ak) if ak == v_key.as_str() => true,
                                            Some(ak)
                                                if !ak.starts_with("title:")
                                                    && !v_key.starts_with("title:") =>
                                            {
                                                false
                                            }
                                            Some(_) => {
                                                let vf = fold_vietnamese_search_text(v_title);
                                                !vf.is_empty()
                                                    && active_rt
                                                        .active_thread_title
                                                        .as_deref()
                                                        .is_some_and(|at| {
                                                            fold_vietnamese_search_text(at) == vf
                                                        })
                                            }
                                            None => false,
                                        };
                                    !same_thread
                                });
                            if viewed_mismatch {
                                if let Some(ref av) = archive_overlay {
                                    eval_archive_overlay_event(
                                        av,
                                        &serde_json::json!({
                                            "type": "backfill_status",
                                            "status": {
                                                "service": active_service.as_str(),
                                                "done": true,
                                                "reason": "wrong_thread",
                                            }
                                        }),
                                    );
                                    eval_archive_overlay_event(
                                        av,
                                        &serde_json::json!({
                                            "type": "toast",
                                            "message": "Hãy bấm 'Quay lại chat' và mở đúng đoạn chat này trước khi kéo thêm tin cũ.",
                                            "is_error": true,
                                        }),
                                    );
                                }
                            } else {
                                let started = start_backfill_on_service(
                                    active_service,
                                    scope,
                                    &mut messenger,
                                    &mut zalo,
                                );
                                if started {
                                    sync_backfill_menu_label(&archive_menu_handles, true);
                                    if archive_overlay.is_some() {
                                        sync_service_visibility_with_archive(
                                            active_service,
                                            &messenger,
                                            &zalo,
                                            true,
                                        );
                                    }
                                } else if let Some(ref av) = archive_overlay {
                                    eval_archive_overlay_event(
                                        av,
                                        &serde_json::json!({
                                            "type": "backfill_status",
                                            "status": {
                                                "service": active_service.as_str(),
                                                "done": true,
                                                "reason": "not_in_chat",
                                            }
                                        }),
                                    );
                                }
                            }
                        }
                        "stop_backfill" => {
                            stop_backfill_on_service(&mut messenger);
                            stop_backfill_on_service(&mut zalo);
                            sync_backfill_menu_label(&archive_menu_handles, false);
                            if archive_overlay.is_some() {
                                sync_service_visibility_with_archive(
                                    active_service,
                                    &messenger,
                                    &zalo,
                                    true,
                                );
                            }
                        }
                        "import_fb_json" => {
                            let tz = msg
                                .tz_offset_mins
                                .unwrap_or_else(|| detect_local_tz_offset_mins(last_known_tz_offset_mins));
                            if let Some(folder) = rfd::FileDialog::new()
                                .set_title("Chọn thư mục Facebook Messages JSON (messages hoặc inbox)")
                                .pick_folder()
                            {
                                archive_worker.send(ArchiveCommand::ImportFbPaths {
                                    paths: vec![folder],
                                    tz_offset_mins: tz,
                                });
                            }
                        }
                        "export_archive" => {
                            let fmt = msg
                                .format
                                .as_deref()
                                .and_then(ExportFormat::from_str_id)
                                .unwrap_or(ExportFormat::Html);
                            let scope_opt = match msg.scope.as_deref() {
                                Some("search") => Some(ExportScope::Search(SearchQuery {
                                    query: msg.query.unwrap_or_default(),
                                    service: msg.service,
                                    thread_pk: msg.thread_pk,
                                    has_media: msg.has_media.unwrap_or(false),
                                    date_from: msg.date_from,
                                    date_to: msg.date_to,
                                    limit: Some(500),
                                    offset: Some(0),
                                })),
                                _ => msg.thread_pk.map(ExportScope::Thread),
                            };
                            if let Some(scope) = scope_opt {
                                let ext = fmt.extension();
                                let default_name = format!("chathub-archive.{ext}");
                                if let Some(dest) = rfd::FileDialog::new()
                                    .set_title("Xuất lịch sử tin nhắn ChatHub")
                                    .set_file_name(&default_name)
                                    .add_filter(ext.to_ascii_uppercase(), &[ext])
                                    .save_file()
                                {
                                    archive_worker.send(ArchiveCommand::ExportArchive {
                                        scope,
                                        format: fmt,
                                        dest_path: dest,
                                    });
                                }
                            }
                        }
                        "update_settings" => {
                            let current_max = latest_archive_config
                                .as_ref()
                                .map(|(_, max_b, _, _)| *max_b)
                                .unwrap_or(DEFAULT_MEDIA_MAX_BYTES);
                            let enabled = msg.media_save_enabled.unwrap_or(true);
                            let settings = ArchiveSettings {
                                media_save_enabled: enabled,
                                media_max_bytes: if enabled {
                                    msg.media_max_bytes.unwrap_or(current_max)
                                } else {
                                    current_max
                                },
                            };
                            archive_worker.send(ArchiveCommand::UpdateSettings { settings });
                        }
                        "set_blacklist" => {
                            if let (Some(svc), Some(tk)) = (
                                msg.service.as_deref().and_then(ServiceId::from_str_id),
                                msg.thread_key,
                            ) {
                                archive_worker.send(ArchiveCommand::SetBlacklist {
                                    service: svc,
                                    thread_key: tk,
                                    title: msg.title.unwrap_or_default(),
                                    blocked: msg.blocked.unwrap_or(true),
                                });
                            }
                        }
                        "list_blacklist" => {
                            archive_worker.send(ArchiveCommand::ListBlacklist);
                        }
                        "delete_thread" => {
                            if let Some(thread_pk) = msg.thread_pk {
                                archive_worker.send(ArchiveCommand::DeleteThread { thread_pk });
                            }
                        }
                        "wipe_all" => {
                            archive_worker.send(ArchiveCommand::WipeAll);
                        }
                        _ => {}
                    }
                }
                UserEvent::MenuAction(action) => {
                    let focused_viewer_id = viewer_store
                        .viewers
                        .iter()
                        .find(|(_, rt)| rt.window.is_focused())
                        .map(|(&id, _)| id);

                    let secondary_handled = if let Some(viewer_id) = focused_viewer_id {
                        match action {
                            MenuAction::ZoomIn => {
                                if let Some(rt) = viewer_store.viewers.get(&viewer_id) {
                                    let _ = rt.webview.evaluate_script(
                                        "window.__chathubViewerZoom && window.__chathubViewerZoom('in');",
                                    );
                                }
                                true
                            }
                            MenuAction::ZoomOut => {
                                if let Some(rt) = viewer_store.viewers.get(&viewer_id) {
                                    let _ = rt.webview.evaluate_script(
                                        "window.__chathubViewerZoom && window.__chathubViewerZoom('out');",
                                    );
                                }
                                true
                            }
                            MenuAction::ZoomReset => {
                                if let Some(rt) = viewer_store.viewers.get(&viewer_id) {
                                    let _ = rt.webview.evaluate_script(
                                        "window.__chathubViewerZoom && window.__chathubViewerZoom('reset');",
                                    );
                                }
                                true
                            }
                            MenuAction::Reload
                            | MenuAction::ToggleInfoPanel
                            | MenuAction::ToggleZaloRail
                            | MenuAction::GoBack
                            | MenuAction::GoForward => true,
                            _ => false,
                        }
                    } else {
                        false
                    };

                    if !secondary_handled {
                        match action {
                    MenuAction::ToggleVisible => {
                        let _ = proxy.send_event(UserEvent::TrayToggle);
                    }
                    MenuAction::SwitchTab(tab) => {
                        let _ = proxy.send_event(UserEvent::SwitchTab(tab));
                    }
                    MenuAction::OpenArchive => {
                        let _ = proxy.send_event(UserEvent::OpenArchive);
                    }
                    MenuAction::ToggleBackfillActiveChat => {
                        let any_running =
                            messenger.archive_backfilling || zalo.archive_backfilling;
                        if any_running {
                            stop_backfill_on_service(&mut messenger);
                            stop_backfill_on_service(&mut zalo);
                            sync_backfill_menu_label(&archive_menu_handles, false);
                            if archive_overlay.is_some() {
                                sync_service_visibility_with_archive(
                                    active_service,
                                    &messenger,
                                    &zalo,
                                    true,
                                );
                            }
                            if let Some(ref av) = archive_overlay {
                                eval_archive_overlay_event(
                                    av,
                                    &serde_json::json!({
                                        "type": "backfill_status",
                                        "status": {
                                            "service": active_service.as_str(),
                                            "done": true,
                                            "reason": "stopped",
                                        }
                                    }),
                                );
                            }
                        } else {
                            let started = start_backfill_on_service(
                                active_service,
                                "all",
                                &mut messenger,
                                &mut zalo,
                            );
                            if started {
                                sync_backfill_menu_label(&archive_menu_handles, true);
                                if archive_overlay.is_some() {
                                    sync_service_visibility_with_archive(
                                        active_service,
                                        &messenger,
                                        &zalo,
                                        true,
                                    );
                                }
                            }
                        }
                    }
                    MenuAction::ImportFbJson => {
                        let tz = detect_local_tz_offset_mins(last_known_tz_offset_mins);
                        if let Some(folder) = rfd::FileDialog::new()
                            .set_title("Chọn thư mục Facebook Messages JSON (messages hoặc inbox)")
                            .pick_folder()
                        {
                            archive_worker.send(ArchiveCommand::ImportFbPaths {
                                paths: vec![folder],
                                tz_offset_mins: tz,
                            });
                        }
                    }
                    MenuAction::ExportActiveThread(format) => {
                        let active_rt = match active_service {
                            ServiceId::Messenger => &messenger,
                            ServiceId::Zalo => &zalo,
                        };
                        let target_info = archive_overlay
                            .as_ref()
                            .and_then(|av| av.viewed_thread.clone())
                            .or_else(|| {
                                active_rt.active_thread_key.as_ref().map(|tk| {
                                    (
                                        active_service,
                                        tk.clone(),
                                        active_rt
                                            .active_thread_title
                                            .clone()
                                            .unwrap_or_default(),
                                    )
                                })
                            });
                        if let Some((svc, thread_key, thread_title)) = target_info {
                            let ext = format.extension();
                            let default_name = format!("chathub-chat.{ext}");
                            if let Some(dest) = rfd::FileDialog::new()
                                .set_title("Xuất lịch sử đoạn chat hiện tại")
                                .set_file_name(&default_name)
                                .add_filter(ext.to_ascii_uppercase(), &[ext])
                                .save_file()
                            {
                                archive_worker.send(ArchiveCommand::ExportThreadByKey {
                                    service: svc,
                                    thread_key,
                                    thread_title: if thread_title.trim().is_empty() {
                                        None
                                    } else {
                                        Some(thread_title)
                                    },
                                    format,
                                    dest_path: dest,
                                });
                            }
                        } else {
                            let _ = rfd::MessageDialog::new()
                                .set_level(rfd::MessageLevel::Info)
                                .set_title("Xuất đoạn chat hiện tại")
                                .set_description(
                                    "Hãy mở một đoạn chat trên Messenger hoặc Zalo trước khi xuất lịch sử.",
                                )
                                .set_buttons(rfd::MessageButtons::Ok)
                                .show();
                        }
                    }
                    MenuAction::SetMediaQuota(opt_bytes) => {
                        let current_max = latest_archive_config
                            .as_ref()
                            .map(|(_, max_b, _, _)| *max_b)
                            .unwrap_or(DEFAULT_MEDIA_MAX_BYTES);
                        let settings = match opt_bytes {
                            None => ArchiveSettings {
                                media_save_enabled: false,
                                media_max_bytes: current_max,
                            },
                            Some(max_bytes) => ArchiveSettings {
                                media_save_enabled: true,
                                media_max_bytes: max_bytes,
                            },
                        };
                        sync_archive_media_menu_checks(
                            &archive_menu_handles,
                            settings.media_save_enabled,
                            settings.media_max_bytes,
                        );
                        archive_worker.send(ArchiveCommand::UpdateSettings { settings });
                    }
                    MenuAction::WipeAllArchive => {
                        unhide_nsapp();
                        window.set_visible(true);
                        window.set_focus();
                        let choice = rfd::MessageDialog::new()
                            .set_level(rfd::MessageLevel::Warning)
                            .set_title("Xóa toàn bộ kho lưu trữ?")
                            .set_description(
                                "Mọi hội thoại, tin nhắn và ảnh đã lưu cục bộ trong ChatHub sẽ bị xóa vĩnh viễn khỏi máy này.\nTin nhắn trên tài khoản Messenger và Zalo không bị ảnh hưởng.",
                            )
                            .set_buttons(rfd::MessageButtons::OkCancelCustom(
                                "Xóa toàn bộ".to_string(),
                                "Hủy".to_string(),
                            ))
                            .show();
                        if choice == rfd::MessageDialogResult::Custom("Xóa toàn bộ".to_string())
                            || choice == rfd::MessageDialogResult::Ok
                        {
                            archive_worker.send(ArchiveCommand::WipeAll);
                        }
                    }
                    MenuAction::GoHome => {
                        close_archive_overlay(
                            &mut archive_overlay,
                            &window,
                            active_service,
                            &mut messenger,
                            &mut zalo,
                        );
                        unhide_nsapp();
                        window.set_visible(true);
                        window.set_focus();
                        tray_toggle_item.set_text("Ẩn ChatHub");
                        let rt = match active_service {
                            ServiceId::Messenger => &mut messenger,
                            ServiceId::Zalo => &mut zalo,
                        };
                        rt.deferred_load = false;
                        rt.expecting_manual_load = true;
                        rt.is_offline_page = false;
                        rt.overlay_yielded = false;
                        rt.sidebar_collapsed = false;
                        rt.active_thread_key = None;
                        rt.active_thread_title = None;
                        let _ = rt.webview.load_url(rt.service.home_url());
                        let _ = rt.webview.focus();
                        if !messenger.deferred_load && !zalo.deferred_load {
                            warmup_deadline = None;
                        }
                        unified.aggregator.clear_active_override();
                        let sidebar_w =
                            compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                        sync_unified_overlay(
                            &window,
                            &mut unified,
                            active_tab,
                            is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                            sidebar_w,
                        );
                        sync_archive_overlay_bounds(
                            &archive_overlay,
                            &window,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            sidebar_w,
                        );
                        let scrapers_on = should_enable_unified_scrapers(
                            &window,
                            active_tab,
                            sidebar_w,
                            is_active_service_collapsed(active_service, &messenger, &zalo),
                        );
                        sync_unified_service_scrapers(
                            &mut unified,
                            &messenger,
                            &zalo,
                            scrapers_on,
                            false,
                        );
                        sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                    }
                    MenuAction::Reload => {
                        close_archive_overlay(
                            &mut archive_overlay,
                            &window,
                            active_service,
                            &mut messenger,
                            &mut zalo,
                        );
                        let was_offline = {
                            let rt = match active_service {
                                ServiceId::Messenger => &mut messenger,
                                ServiceId::Zalo => &mut zalo,
                            };
                            let offline = rt.is_offline_page;
                            if rt.deferred_load {
                                ensure_service_loaded(rt);
                            } else if rt.is_offline_page {
                                rt.expecting_manual_load = true;
                                rt.is_offline_page = false;
                                rt.overlay_yielded = false;
                                rt.sidebar_collapsed = false;
                                let _ = rt.webview.load_url(rt.service.home_url());
                            } else {
                                rt.expecting_manual_load = true;
                                let _ = rt.webview.reload();
                            }
                            let _ = rt.webview.focus();
                            offline
                        };
                        if !messenger.deferred_load && !zalo.deferred_load {
                            warmup_deadline = None;
                        }
                        if was_offline {
                            let sidebar_w =
                                compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                            sync_unified_overlay(
                                &window,
                                &mut unified,
                                active_tab,
                                is_active_service_overlay_blocked(
                                    active_service,
                                    &messenger,
                                    &zalo,
                                ),
                                sidebar_w,
                            );
                            sync_archive_overlay_bounds(
                                &archive_overlay,
                                &window,
                                active_tab,
                                active_service,
                                &messenger,
                                &zalo,
                                sidebar_w,
                            );
                            let scrapers_on = should_enable_unified_scrapers(
                                &window,
                                active_tab,
                                sidebar_w,
                                is_active_service_collapsed(active_service, &messenger, &zalo),
                            );
                            sync_unified_service_scrapers(
                                &mut unified,
                                &messenger,
                                &zalo,
                                scrapers_on,
                                false,
                            );
                        }
                    }
                    MenuAction::ToggleInfoPanel => {
                        close_archive_overlay(
                            &mut archive_overlay,
                            &window,
                            active_service,
                            &mut messenger,
                            &mut zalo,
                        );
                        let rt = match active_service {
                            ServiceId::Messenger => &messenger,
                            ServiceId::Zalo => &zalo,
                        };
                        let _ = rt.webview.evaluate_script(
                            "window.__chathubToggleInfoPanel && window.__chathubToggleInfoPanel();",
                        );
                        let _ = rt.webview.focus();
                    }
                    MenuAction::ToggleZaloRail => {
                        close_archive_overlay(
                            &mut archive_overlay,
                            &window,
                            active_service,
                            &mut messenger,
                            &mut zalo,
                        );
                        if active_tab == ViewTab::Zalo && !zalo.deferred_load {
                            let _ = zalo.webview.evaluate_script(
                                "window.__chathubToggleZaloRail && window.__chathubToggleZaloRail();",
                            );
                            let _ = zalo.webview.focus();
                        }
                    }
                    MenuAction::ToggleNotifications => {
                        notifications_enabled = !notifications_enabled;
                        notification_coordinator.set_enabled(notifications_enabled);
                        app_notifications_item.set_checked(notifications_enabled);
                        tray_notifications_item.set_checked(notifications_enabled);
                        if !is_smoke_test {
                            save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                        }
                    }
                    MenuAction::GoBack => {
                        let rt = match active_service {
                            ServiceId::Messenger => &messenger,
                            ServiceId::Zalo => &zalo,
                        };
                        let _ = rt.webview.go_back();
                    }
                    MenuAction::GoForward => {
                        let rt = match active_service {
                            ServiceId::Messenger => &messenger,
                            ServiceId::Zalo => &zalo,
                        };
                        let _ = rt.webview.go_forward();
                    }
                    MenuAction::ZoomIn => {
                        zoom_level = (zoom_level + 0.1).min(2.5);
                        let _ = messenger.webview.zoom(zoom_level);
                        let _ = zalo.webview.zoom(zoom_level);
                        let sidebar_w =
                            compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                        sync_unified_overlay(
                            &window,
                            &mut unified,
                            active_tab,
                            is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                            sidebar_w,
                        );
                        sync_archive_overlay_bounds(
                            &archive_overlay,
                            &window,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            sidebar_w,
                        );
                        let scrapers_on = should_enable_unified_scrapers(
                            &window,
                            active_tab,
                            sidebar_w,
                            is_active_service_collapsed(active_service, &messenger, &zalo),
                        );
                        sync_unified_service_scrapers(
                            &mut unified,
                            &messenger,
                            &zalo,
                            scrapers_on,
                            false,
                        );
                    }
                    MenuAction::ZoomOut => {
                        zoom_level = (zoom_level - 0.1).max(0.5);
                        let _ = messenger.webview.zoom(zoom_level);
                        let _ = zalo.webview.zoom(zoom_level);
                        let sidebar_w =
                            compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                        sync_unified_overlay(
                            &window,
                            &mut unified,
                            active_tab,
                            is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                            sidebar_w,
                        );
                        sync_archive_overlay_bounds(
                            &archive_overlay,
                            &window,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            sidebar_w,
                        );
                        let scrapers_on = should_enable_unified_scrapers(
                            &window,
                            active_tab,
                            sidebar_w,
                            is_active_service_collapsed(active_service, &messenger, &zalo),
                        );
                        sync_unified_service_scrapers(
                            &mut unified,
                            &messenger,
                            &zalo,
                            scrapers_on,
                            false,
                        );
                    }
                    MenuAction::ZoomReset => {
                        zoom_level = 1.0;
                        let _ = messenger.webview.zoom(zoom_level);
                        let _ = zalo.webview.zoom(zoom_level);
                        let sidebar_w =
                            compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                        sync_unified_overlay(
                            &window,
                            &mut unified,
                            active_tab,
                            is_active_service_overlay_blocked(active_service, &messenger, &zalo),
                            sidebar_w,
                        );
                        sync_archive_overlay_bounds(
                            &archive_overlay,
                            &window,
                            active_tab,
                            active_service,
                            &messenger,
                            &zalo,
                            sidebar_w,
                        );
                        let scrapers_on = should_enable_unified_scrapers(
                            &window,
                            active_tab,
                            sidebar_w,
                            is_active_service_collapsed(active_service, &messenger, &zalo),
                        );
                        sync_unified_service_scrapers(
                            &mut unified,
                            &messenger,
                            &zalo,
                            scrapers_on,
                            false,
                        );
                    }
                    MenuAction::Logout(svc) => {
                        let _ = proxy.send_event(UserEvent::LogoutRequested(svc));
                    }
                    MenuAction::Quit => {
                        is_quitting = true;
                        save_deadline = None;
                        archive_overlay = None;
                        archive_worker.shutdown_and_join();
                        viewer_store.shutdown_all(&window, !is_smoke_test);
                        if !is_smoke_test {
                            save_window_state(
                                &window,
                                &mut normal_bounds,
                                active_service,
                                active_tab == ViewTab::Unified,
                                notifications_enabled,
                            );
                        }
                        should_exit = true;
                    }
                        }
                    }
                }
                UserEvent::SystemWake => {
                    let now = Instant::now();
                    let debounced = last_system_wake
                        .is_some_and(|prev| now.duration_since(prev) < SYSTEM_WAKE_DEBOUNCE);
                    if !debounced {
                        last_system_wake = Some(now);
                        notification_coordinator.mark_system_wake();
                        let wake_script =
                            "window.__chathubOnSystemWake && window.__chathubOnSystemWake();";
                        if !messenger.deferred_load && !messenger.is_offline_page {
                            let _ = messenger.webview.evaluate_script(wake_script);
                        }
                        if !zalo.deferred_load && !zalo.is_offline_page {
                            let _ = zalo.webview.evaluate_script(wake_script);
                        }
                        wake_refresh_deadline = Some(now + WAKE_REFRESH_DELAY);
                    }
                }
                UserEvent::SmokeTestDone => {
                    let guards_ok = run_smoke_test_guards(archive_worker.media_store());
                    archive_overlay = None;
                    archive_worker.shutdown_and_join();
                    println!(
                        "SMOKE_TEST_OK window=true tray=true menu=true services=2 guards={guards_ok}"
                    );
                    std::process::exit(if guards_ok { 0 } else { 1 });
                }
            },
            Event::LoopDestroyed if !is_smoke_test => {
                archive_overlay = None;
                archive_worker.shutdown_and_join();
                viewer_store.shutdown_all(&window, true);
                save_window_state(
                    &window,
                    &mut normal_bounds,
                    active_service,
                    active_tab == ViewTab::Unified,
                    notifications_enabled,
                );
            }
            _ => {}
        }

        if should_exit {
            *control_flow = ControlFlow::Exit;
        } else {
            let now = Instant::now();
            if let Some(deadline) = save_deadline {
                if now >= deadline {
                    save_deadline = None;
                    if !is_smoke_test {
                        save_window_state(
                            &window,
                            &mut normal_bounds,
                            active_service,
                            active_tab == ViewTab::Unified,
                            notifications_enabled,
                        );
                    }
                    if messenger.needs_bounds_sync || zalo.needs_bounds_sync {
                        let (_, settled_content_rect) = compute_layout_rects(&window);
                        sync_bounds_if_needed(&mut messenger, settled_content_rect);
                        sync_bounds_if_needed(&mut zalo, settled_content_rect);
                    }
                }
            }
            if let Some(deadline) = warmup_deadline {
                if now >= deadline {
                    warmup_deadline = None;
                    if !is_smoke_test {
                        ensure_service_loaded(&mut messenger);
                        ensure_service_loaded(&mut zalo);
                    }
                }
            }
            if let Some(deadline) = tooltip_reset_deadline {
                if now >= deadline {
                    tooltip_reset_deadline = None;
                    sync_badge_and_tooltip(&tray_icon, &messenger, &zalo);
                }
            }
            if let Some(deadline) = visibility_sync_deadline {
                if now >= deadline {
                    visibility_sync_deadline = None;
                    sync_tray_toggle_label(&window, &tray_toggle_item);
                    sync_service_active_states(&window, active_tab, active_service, &messenger, &zalo);
                    let sidebar_metrics =
                        compute_sidebar_metrics(messenger_sidebar_width, zoom_level);
                    let scrapers_on = should_enable_unified_scrapers(
                        &window,
                        active_tab,
                        sidebar_metrics,
                        is_active_service_collapsed(active_service, &messenger, &zalo),
                    );
                    sync_unified_service_scrapers(
                        &mut unified,
                        &messenger,
                        &zalo,
                        scrapers_on,
                        false,
                    );
                }
            }
            if let Some(deadline) = wake_refresh_deadline {
                if now >= deadline {
                    wake_refresh_deadline = None;
                    if active_tab == ViewTab::Unified && is_app_window_visible(&window) {
                        let script =
                            "window.__chathubRefreshUnified && window.__chathubRefreshUnified();";
                        if !messenger.deferred_load && !messenger.is_offline_page {
                            let _ = messenger.webview.evaluate_script(script);
                        }
                        if !zalo.deferred_load && !zalo.is_offline_page {
                            let _ = zalo.webview.evaluate_script(script);
                        }
                    }
                }
            }

            let next_deadline = compute_next_deadline(
                compute_next_deadline(
                    compute_next_deadline(save_deadline, warmup_deadline),
                    compute_next_deadline(tooltip_reset_deadline, visibility_sync_deadline),
                ),
                wake_refresh_deadline,
            );
            if let Some(next_deadline) = next_deadline {
                *control_flow = ControlFlow::WaitUntil(next_deadline);
            } else {
                *control_flow = ControlFlow::Wait;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        compute_next_deadline, effective_sidebar_width, generate_ipc_token, is_ipc_origin_allowed,
        should_navigate_new_window_in_app, should_update_topbar_state, TopbarUiState,
    };
    use crate::service::ServiceId;
    use crate::unified::ViewTab;

    #[test]
    fn generates_unique_random_ipc_tokens() {
        let a = generate_ipc_token();
        let b = generate_ipc_token();
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn validates_ipc_origins_strictly() {
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "logout",
            "https://www.facebook.com/messages/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "logout",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "open_external",
            "about:blank"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "retry",
            "about:blank"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Zalo,
            "unread_count",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "unread_count",
            "https://evil.example.com/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "sidebar_width",
            "https://www.facebook.com/messages/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "sidebar_width",
            "https://chat.zalo.me/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "threads_snapshot",
            "https://www.facebook.com/messages/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Zalo,
            "threads_snapshot",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "threads_snapshot",
            "https://evil.example.com/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "overlay_yield",
            "https://www.facebook.com/messages/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "overlay_yield",
            "about:blank"
        ));
        // Unencrypted http:// must always be rejected for service IPC
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "sidebar_width",
            "http://www.facebook.com/messages/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "threads_snapshot",
            "http://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "overlay_yield",
            "http://www.facebook.com/messages/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "notify",
            "https://www.facebook.com/messages/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Zalo,
            "notify",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "notify",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "notify",
            "about:blank"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "notify",
            "http://chat.zalo.me/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "open_image_preview",
            "https://www.facebook.com/messages/t/12345"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Zalo,
            "open_image_preview",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "open_image_preview",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "open_image_preview",
            "about:blank"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "open_image_preview",
            "http://www.facebook.com/messages/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "archive_messages_batch",
            "https://www.facebook.com/messages/t/12345"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Zalo,
            "archive_backfill_status",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "archive_messages_batch",
            "about:blank"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "archive_backfill_status",
            "http://www.facebook.com/messages/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Messenger,
            "active_thread_changed",
            "https://www.facebook.com/messages/"
        ));
        assert!(is_ipc_origin_allowed(
            ServiceId::Zalo,
            "open_inline_archive",
            "https://chat.zalo.me/"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Messenger,
            "open_inline_archive",
            "about:blank"
        ));
        assert!(!is_ipc_origin_allowed(
            ServiceId::Zalo,
            "active_thread_changed",
            "http://chat.zalo.me/"
        ));
    }

    #[test]
    fn skips_redundant_topbar_ui_updates() {
        let mut last = None;
        let state_a = TopbarUiState {
            active_tab: ViewTab::Unified,
            active_service: ServiceId::Messenger,
            messenger_unread: 1,
            zalo_unread: 0,
            messenger_offline: false,
            zalo_offline: false,
        };
        let state_b = TopbarUiState {
            active_tab: ViewTab::Zalo,
            active_service: ServiceId::Zalo,
            ..state_a
        };

        assert!(should_update_topbar_state(&mut last, state_a, false));
        assert!(!should_update_topbar_state(&mut last, state_a, false));
        assert!(should_update_topbar_state(&mut last, state_a, true));
        assert!(should_update_topbar_state(&mut last, state_b, false));
        assert!(!should_update_topbar_state(&mut last, state_b, false));
    }

    #[test]
    fn picks_earliest_event_loop_deadline() {
        let base = Instant::now();
        let sooner = base + Duration::from_millis(300);
        let middle = base + Duration::from_millis(1800);
        let later = base + Duration::from_secs(6);

        assert_eq!(compute_next_deadline(None, None), None);
        assert_eq!(compute_next_deadline(Some(sooner), None), Some(sooner));
        assert_eq!(compute_next_deadline(None, Some(later)), Some(later));
        assert_eq!(
            compute_next_deadline(Some(later), Some(sooner)),
            Some(sooner)
        );
        assert_eq!(
            compute_next_deadline(Some(sooner), Some(later)),
            Some(sooner)
        );
        assert_eq!(
            compute_next_deadline(
                compute_next_deadline(Some(later), Some(middle)),
                Some(sooner)
            ),
            Some(sooner)
        );
    }

    #[test]
    fn computes_unified_overlay_visibility_for_logical_sizes() {
        use super::{compute_sidebar_metrics, compute_unified_sidebar_rect_for_size};
        use tao::dpi::LogicalSize;

        let default_1x = compute_sidebar_metrics(Some(373), 1.0);
        assert!(
            compute_unified_sidebar_rect_for_size(LogicalSize::new(1200.0, 800.0), default_1x).1
        );
        assert!(
            compute_unified_sidebar_rect_for_size(LogicalSize::new(733.0, 800.0), default_1x).1
        );
        assert!(
            !compute_unified_sidebar_rect_for_size(LogicalSize::new(732.0, 800.0), default_1x).1
        );

        // At 1.5x zoom, Zalo's CSS-pixel breakpoint (373 + 360) maps to 1099.5 logical px.
        let zoom_1_5x = compute_sidebar_metrics(Some(373), 1.5);
        assert!(
            !compute_unified_sidebar_rect_for_size(LogicalSize::new(1050.0, 800.0), zoom_1_5x).1
        );
        assert!(
            compute_unified_sidebar_rect_for_size(LogicalSize::new(1100.0, 800.0), zoom_1_5x).1
        );

        // At 0.8x zoom, preserve at least effective_width + 360 (298 + 360 = 658 logical px).
        let zoom_0_8x = compute_sidebar_metrics(Some(373), 0.8);
        assert!(
            !compute_unified_sidebar_rect_for_size(LogicalSize::new(657.0, 800.0), zoom_0_8x).1
        );
        assert!(compute_unified_sidebar_rect_for_size(LogicalSize::new(658.0, 800.0), zoom_0_8x).1);

        // Clamped high zoom (base 500 @ 2.0x -> min_total_w = 1720 logical px).
        let zoom_2x = compute_sidebar_metrics(Some(500), 2.0);
        assert!(
            !compute_unified_sidebar_rect_for_size(LogicalSize::new(1719.0, 900.0), zoom_2x).1
        );
        assert!(compute_unified_sidebar_rect_for_size(LogicalSize::new(1720.0, 900.0), zoom_2x).1);
    }

    #[test]
    fn restricts_new_window_in_app_navigation_to_http_messenger_urls() {
        assert!(should_navigate_new_window_in_app(
            ServiceId::Messenger,
            "https://www.facebook.com/messages/t/12345"
        ));
        assert!(!should_navigate_new_window_in_app(
            ServiceId::Messenger,
            "blob:https://www.facebook.com/e2ee-media-uuid"
        ));
        assert!(!should_navigate_new_window_in_app(
            ServiceId::Messenger,
            "about:srcdoc"
        ));
        assert!(!should_navigate_new_window_in_app(
            ServiceId::Messenger,
            "about:blank"
        ));
        assert!(!should_navigate_new_window_in_app(
            ServiceId::Zalo,
            "https://chat.zalo.me/"
        ));
    }

    #[test]
    fn scales_effective_sidebar_width_with_zoom_safely() {
        assert_eq!(effective_sidebar_width(None, 1.0), 373);
        assert_eq!(effective_sidebar_width(Some(373), 1.2), 448);
        assert_eq!(effective_sidebar_width(Some(373), 0.8), 298);
        assert_eq!(effective_sidebar_width(Some(373), 0.5), 240);
        assert_eq!(effective_sidebar_width(Some(500), 2.0), 680);
    }

    #[test]
    fn computes_archive_overlay_rect_for_unified_and_single_tabs() {
        use super::{compute_archive_overlay_rect_for_size, compute_sidebar_metrics, TOPBAR_HEIGHT};
        use tao::dpi::LogicalSize;
        use wry::dpi::{Position, Size};

        let metrics = compute_sidebar_metrics(Some(373), 1.0);

        // Unified tab wide window: right half strictly starting at overlay_w = effective_width + 1 = 374
        let r_unified = compute_archive_overlay_rect_for_size(
            LogicalSize::new(1200.0, 800.0),
            ViewTab::Unified,
            metrics,
            false,
        );
        match (r_unified.position, r_unified.size) {
            (Position::Logical(p), Size::Logical(s)) => {
                assert_eq!(p.x, 374.0);
                assert_eq!(p.y, TOPBAR_HEIGHT);
                assert_eq!(s.width, 826.0);
                assert_eq!(s.height, 800.0 - TOPBAR_HEIGHT);
            }
            _ => panic!("expected logical rect"),
        }

        // Unified tab narrow window (!can_show): full content area below topbar
        let r_narrow = compute_archive_overlay_rect_for_size(
            LogicalSize::new(700.0, 800.0),
            ViewTab::Unified,
            metrics,
            false,
        );
        match (r_narrow.position, r_narrow.size) {
            (Position::Logical(p), Size::Logical(s)) => {
                assert_eq!(p.x, 0.0);
                assert_eq!(p.y, TOPBAR_HEIGHT);
                assert_eq!(s.width, 700.0);
                assert_eq!(s.height, 800.0 - TOPBAR_HEIGHT);
            }
            _ => panic!("expected logical rect"),
        }

        // Unified tab when sidebar blocked: full content area below topbar
        let r_blocked = compute_archive_overlay_rect_for_size(
            LogicalSize::new(1200.0, 800.0),
            ViewTab::Unified,
            metrics,
            true,
        );
        match (r_blocked.position, r_blocked.size) {
            (Position::Logical(p), Size::Logical(s)) => {
                assert_eq!(p.x, 0.0);
                assert_eq!(s.width, 1200.0);
            }
            _ => panic!("expected logical rect"),
        }

        // Single tab (Messenger / Zalo): full content area below topbar
        for tab in [ViewTab::Messenger, ViewTab::Zalo] {
            let r_single = compute_archive_overlay_rect_for_size(
                LogicalSize::new(1200.0, 800.0),
                tab,
                metrics,
                false,
            );
            match (r_single.position, r_single.size) {
                (Position::Logical(p), Size::Logical(s)) => {
                    assert_eq!(p.x, 0.0);
                    assert_eq!(p.y, TOPBAR_HEIGHT);
                    assert_eq!(s.width, 1200.0);
                    assert_eq!(s.height, 800.0 - TOPBAR_HEIGHT);
                }
                _ => panic!("expected logical rect"),
            }
        }
    }
}
