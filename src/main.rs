mod dock;
mod menu;
mod service;
mod url_guard;
mod webview_mac;
mod window_state;

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use tray_icon::menu::MenuEvent;
use tray_icon::{
    Icon as TrayIconImage, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder};

#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS};
#[cfg(target_os = "macos")]
use wry::WebViewBuilderExtDarwin;

use menu::{build_menus, MenuAction};
use service::ServiceId;
use url_guard::{
    is_allowed_download_url, is_allowed_in_app_url, is_allowed_in_app_url_for,
    is_allowed_zalo_in_app_url, is_blocked_facebook_nav_url, is_call_popup_url, is_chat_page_url,
    is_facebook_home_redirect, is_meta_download_url, is_meta_infra_url, is_service_download_url,
    is_service_trusted_origin, is_trusted_page_url, is_zalo_call_popup_url, is_zalo_download_url,
    safe_external_url, safe_external_url_for, sanitize_download_path, MESSENGER_URL,
};
use webview_mac::{
    clear_service_data_and_then, configure_unified_titlebar, install_mac_delegates,
    is_nsapp_hidden, prevent_app_nap, resolve_safe_download_destination, start_download_url,
    unhide_nsapp, ServiceWebViewHandles,
};
use window_state::{
    capture_normal_bounds, load_window_state, save_window_state, WindowBounds, MIN_HEIGHT,
    MIN_WIDTH,
};

const TOPBAR_HEIGHT: f64 = 40.0;
const SAVE_DEBOUNCE: Duration = Duration::from_millis(300);
const WARMUP_DELAY: Duration = Duration::from_millis(1800);
const MAX_CRASH_RELOADS_PER_WINDOW: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(30);

const SAFARI_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3 Safari/605.1.15";
const MESSENGER_INJECT_TEMPLATE: &str = include_str!("inject.js");
const ZALO_INJECT_TEMPLATE: &str = include_str!("inject_zalo.js");
const TOPBAR_HTML_TEMPLATE: &str = include_str!("topbar.html");
const OFFLINE_HTML_TEMPLATE: &str = include_str!("offline.html");
const TRAY_ICON_PNG: &[u8] = include_bytes!("../assets/trayTemplate@2x.png");

#[derive(Debug, Clone)]
enum UserEvent {
    TopbarReady,
    StartDrag,
    ToggleMaximize,
    SwitchService(ServiceId),
    Navigate(ServiceId, String),
    DownloadUrl(ServiceId, String),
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
    OpenExternal(ServiceId, String),
    RetryLoad(ServiceId),
    MenuAction(MenuAction),
    TrayToggle,
    SmokeTestDone,
}

#[derive(Debug, Deserialize)]
struct IpcMessage {
    token: String,
    action: String,
    service: Option<String>,
    url: Option<String>,
    count: Option<u32>,
    online: Option<bool>,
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
    crash_timestamps: Vec<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TopbarUiState {
    active: ServiceId,
    messenger_unread: u32,
    zalo_unread: u32,
    messenger_offline: bool,
    zalo_offline: bool,
}

impl TopbarUiState {
    fn from_runtimes(
        active: ServiceId,
        messenger: &ServiceRuntime,
        zalo: &ServiceRuntime,
    ) -> Self {
        Self {
            active,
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
    let pid = std::process::id();
    let stack_var = 0u8;
    let addr = (&stack_var as *const u8) as usize;
    format!("{nanos:x}-{pid:x}-{addr:x}")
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

fn compute_layout_rects(window: &Window) -> (Rect, Rect) {
    let scale = window.scale_factor();
    let size: LogicalSize<f64> = window.inner_size().to_logical(scale);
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

fn is_ipc_origin_allowed(service: ServiceId, action: &str, uri: &str) -> bool {
    let is_blank = uri.is_empty() || uri == "about:blank";
    match action {
        "retry" => is_blank || is_service_trusted_origin(service, uri),
        "logout" | "open_external" | "unread_count" | "connection_state" => {
            is_service_trusted_origin(service, uri)
        }
        _ => false,
    }
}

fn debug_log_enabled() -> bool {
    std::env::var_os("CHATHUB_DEBUG").is_some()
}

fn build_service_runtime(
    window: &Window,
    content_rect: Rect,
    service: ServiceId,
    ipc_token: &str,
    is_smoke_test: bool,
    active: bool,
    proxy: &EventLoopProxy<UserEvent>,
) -> Result<ServiceRuntime, Box<dyn std::error::Error>> {
    let init_template = match service {
        ServiceId::Messenger => MESSENGER_INJECT_TEMPLATE,
        ServiceId::Zalo => ZALO_INJECT_TEMPLATE,
    };
    let init_script = init_template.replace("__IPC_TOKEN__", ipc_token);
    let offline_html = render_offline_html(service, ipc_token);

    let deferred_load = !is_smoke_test && !active;
    let initial_url = if is_smoke_test || deferred_load {
        "about:blank"
    } else {
        service.home_url()
    };

    let nav_proxy = proxy.clone();
    let new_win_proxy = proxy.clone();
    let load_proxy = proxy.clone();
    let ipc_proxy = proxy.clone();
    let dl_complete_proxy = proxy.clone();
    let expected_token = ipc_token.to_string();
    let download_names: Arc<Mutex<HashMap<String, String>>> = Arc::new(Mutex::new(HashMap::new()));
    let dl_start_names = download_names.clone();

    let builder = WebViewBuilder::new()
        .with_bounds(content_rect)
        .with_user_agent(SAFARI_USER_AGENT)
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
            let safe_dest = resolve_safe_download_destination(&raw_name);
            let file_label = safe_dest
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("download")
                .to_string();
            if let Ok(mut map) = dl_start_names.lock() {
                map.insert(url, file_label);
            }
            *path = safe_dest;
            true
        })
        .with_download_completed_handler(move |url, _path, success| {
            let filename = download_names.lock().ok().and_then(|mut map| map.remove(&url));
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
                    "connection_state" => {
                        if let Some(online) = msg.online {
                            let _ = ipc_proxy.send_event(UserEvent::ConnectionStateChanged {
                                service,
                                online,
                            });
                        }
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
    let _ = webview.set_visible(active);

    let fail_proxy = proxy.clone();
    let mac_dl_proxy = proxy.clone();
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
        expecting_manual_load: !is_smoke_test && !deferred_load,
        deferred_load,
        needs_bounds_sync: false,
        is_logging_out: false,
        crash_timestamps: Vec::new(),
    })
}

fn sync_topbar_ui(
    topbar_webview: &WebView,
    last_state: &mut Option<TopbarUiState>,
    active_service: ServiceId,
    messenger: &ServiceRuntime,
    zalo: &ServiceRuntime,
    force: bool,
) {
    let next = TopbarUiState::from_runtimes(active_service, messenger, zalo);
    if !should_update_topbar_state(last_state, next, force) {
        return;
    }
    let script = format!(
        "window.__chathubUpdateState && window.__chathubUpdateState({{active:{:?},messengerUnread:{},zaloUnread:{},messengerOffline:{},zaloOffline:{}}});",
        next.active.as_str(),
        next.messenger_unread,
        next.zalo_unread,
        next.messenger_offline,
        next.zalo_offline,
    );
    let _ = topbar_webview.evaluate_script(&script);
}

fn sync_zalo_active_state(window: &Window, active_service: ServiceId, zalo: &ServiceRuntime) {
    if zalo.deferred_load {
        return;
    }
    let active = active_service == ServiceId::Zalo && is_app_window_visible(window);
    let script = format!("window.__chathubSetActive && window.__chathubSetActive({active});");
    let _ = zalo.webview.evaluate_script(&script);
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
    window.is_visible() && !is_nsapp_hidden()
}

fn sync_tray_toggle_label(window: &Window, tray_toggle_item: &tray_icon::menu::MenuItem) {
    if is_app_window_visible(window) {
        tray_toggle_item.set_text("Ẩn ChatHub");
    } else {
        tray_toggle_item.set_text("Hiện ChatHub");
    }
}

fn run_smoke_test_guards() -> bool {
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

    allowed.iter().all(|u| is_allowed_in_app_url(u))
        && is_chat_page_url("https://www.facebook.com/messages/")
        && !is_chat_page_url("https://www.facebook.com/login/")
        && is_meta_infra_url("https://www.fbsbx.com/test")
        && !is_meta_download_url("https://www.fbsbx.com/desktop_login_iframe")
        && is_meta_download_url("https://lookaside.fbsbx.com/file/123")
        && is_allowed_zalo_in_app_url("https://chat.zalo.me/")
        && is_zalo_download_url("https://f-dl.zdn.vn/file/report.pdf")
        && safe_external_url("https://www.fbsbx.com/test").is_none()
        && safe_external_url_for(ServiceId::Zalo, "https://example.com").is_some()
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
    let ipc_token = generate_ipc_token();
    let topbar_html = TOPBAR_HTML_TEMPLATE.replace("__IPC_TOKEN__", &ipc_token);

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Regular);

    let proxy = event_loop.create_proxy();

    let monitors: Vec<_> = event_loop.available_monitors().collect();
    let initial_state = load_window_state(&monitors);
    let mut normal_bounds: WindowBounds = initial_state.normal_bounds();
    let mut active_service = initial_state.active_service;

    let mut window_builder = WindowBuilder::new()
        .with_title(format!("ChatHub — {}", active_service.display_name()))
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
    if initial_state.maximized {
        window.set_maximized(true);
    }

    // Build macOS application menu + tray menu
    let menus = build_menus();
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
                    "switch_service" => {
                        if let Some(svc) = msg.service.as_deref().and_then(ServiceId::from_str_id) {
                            let _ = topbar_ipc_proxy.send_event(UserEvent::SwitchService(svc));
                        }
                    }
                    "toggle_info_panel" => {
                        let _ = topbar_ipc_proxy
                            .send_event(UserEvent::MenuAction(MenuAction::ToggleInfoPanel));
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
    let mut messenger = build_service_runtime(
        &window,
        content_rect,
        ServiceId::Messenger,
        &ipc_token,
        is_smoke_test,
        active_service == ServiceId::Messenger,
        &proxy,
    )?;
    let mut zalo = build_service_runtime(
        &window,
        content_rect,
        ServiceId::Zalo,
        &ipc_token,
        is_smoke_test,
        active_service == ServiceId::Zalo,
        &proxy,
    )?;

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

    let mut is_quitting = false;
    let mut zoom_level: f64 = 1.0;
    let mut save_deadline: Option<Instant> = None;
    let mut warmup_deadline: Option<Instant> = if is_smoke_test {
        None
    } else {
        Some(Instant::now() + WARMUP_DELAY)
    };
    let mut last_topbar_state: Option<TopbarUiState> = None;

    let tray_toggle_item = menus.tray_toggle_item;

    event_loop.run(move |event, _, control_flow| {
        let _keep_app_nap_guard = &_app_nap_guard;
        let mut should_exit = false;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                save_deadline = None;
                if !is_smoke_test {
                    save_window_state(&window, &mut normal_bounds, active_service);
                }
                if cfg!(target_os = "macos") && !is_quitting {
                    window.set_visible(false);
                    tray_toggle_item.set_text("Hiện ChatHub");
                    sync_zalo_active_state(&window, active_service, &zalo);
                } else {
                    should_exit = true;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                let (new_topbar_rect, new_content_rect) = compute_layout_rects(&window);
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
                if !is_smoke_test {
                    capture_normal_bounds(&window, &mut normal_bounds);
                    save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Moved(_),
                ..
            } => {
                if !is_smoke_test {
                    capture_normal_bounds(&window, &mut normal_bounds);
                    save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Focused(_),
                ..
            } => {
                sync_tray_toggle_label(&window, &tray_toggle_item);
            }
            Event::Reopen { .. } => {
                unhide_nsapp();
                window.set_visible(true);
                window.set_focus();
                let active_rt = match active_service {
                    ServiceId::Messenger => &messenger,
                    ServiceId::Zalo => &zalo,
                };
                let _ = active_rt.webview.focus();
                tray_toggle_item.set_text("Ẩn ChatHub");
                sync_zalo_active_state(&window, active_service, &zalo);
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::TopbarReady => {
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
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
                UserEvent::SwitchService(target) => {
                    if !is_app_window_visible(&window) {
                        unhide_nsapp();
                        window.set_visible(true);
                        window.set_focus();
                        tray_toggle_item.set_text("Ẩn ChatHub");
                    } else if !window.is_focused() {
                        window.set_focus();
                    }

                    if active_service != target {
                        active_service = target;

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
                                let _ = messenger.webview.focus();
                            }
                            ServiceId::Zalo => {
                                ensure_service_loaded(&mut zalo);
                                let _ = zalo.webview.set_visible(true);
                                let _ = messenger.webview.set_visible(false);
                                let _ = zalo.webview.focus();
                            }
                        }

                        if !messenger.deferred_load && !zalo.deferred_load {
                            warmup_deadline = None;
                        }

                        window.set_title(&format!("ChatHub — {}", active_service.display_name()));
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                        if !is_smoke_test {
                            save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
                        }
                    } else {
                        let active_rt = match active_service {
                            ServiceId::Messenger => &mut messenger,
                            ServiceId::Zalo => &mut zalo,
                        };
                        ensure_service_loaded(active_rt);
                        let _ = active_rt.webview.focus();
                    }

                    sync_zalo_active_state(&window, active_service, &zalo);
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
                    let _ = start_download_url(&rt.webview, rt.mac_handles.as_ref(), &url);
                }
                UserEvent::DownloadCompleted {
                    service,
                    filename,
                    success,
                } => {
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
                }
                UserEvent::PageLoadFinished { service, url } => {
                    if is_trusted_page_url(service, &url) {
                        let rt = match service {
                            ServiceId::Messenger => &mut messenger,
                            ServiceId::Zalo => &mut zalo,
                        };
                        rt.is_offline_page = false;
                        rt.is_online = true;
                        rt.has_committed_page = true;
                        rt.expecting_manual_load = false;
                        rt.deferred_load = false;
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                        if service == ServiceId::Zalo {
                            sync_zalo_active_state(&window, active_service, &zalo);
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
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    if rt.is_logging_out || rt.deferred_load {
                        // Ignore errors while clearing website data store or still on deferred about:blank.
                    } else if provisional || !rt.has_committed_page || rt.expecting_manual_load {
                        rt.is_offline_page = true;
                        rt.is_online = false;
                        rt.expecting_manual_load = false;
                        let _ = rt.webview.load_html(&rt.offline_html);
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                    }
                }
                UserEvent::WebContentTerminated(service) => {
                    let rt = match service {
                        ServiceId::Messenger => &mut messenger,
                        ServiceId::Zalo => &mut zalo,
                    };
                    if rt.deferred_load {
                        // Ignore termination of idle about:blank placeholder before warmup.
                    } else {
                        let now = Instant::now();
                        rt.crash_timestamps
                            .retain(|ts| now.duration_since(*ts) <= CRASH_WINDOW);
                        rt.crash_timestamps.push(now);
                        if rt.crash_timestamps.len() <= MAX_CRASH_RELOADS_PER_WINDOW {
                            rt.expecting_manual_load = true;
                            let _ = rt.webview.load_url(service.home_url());
                        } else {
                            rt.is_offline_page = true;
                            rt.is_online = false;
                            let _ = rt.webview.load_html(&rt.offline_html);
                            sync_topbar_ui(
                                &topbar_webview,
                                &mut last_topbar_state,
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
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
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
                    let _ = rt.webview.load_url(service.home_url());
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );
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
                        sync_badge_and_tooltip(&tray_icon, &messenger, &zalo);
                        sync_topbar_ui(
                            &topbar_webview,
                            &mut last_topbar_state,
                            active_service,
                            &messenger,
                            &zalo,
                            false,
                        );
                    }
                }
                UserEvent::OpenExternal(service, url) => {
                    if let Some(ext) = safe_external_url_for(service, &url) {
                        let _ = open::that_detached(ext);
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
                        let active_rt = match active_service {
                            ServiceId::Messenger => &messenger,
                            ServiceId::Zalo => &zalo,
                        };
                        let _ = active_rt.webview.focus();
                        tray_toggle_item.set_text("Ẩn ChatHub");
                    }
                    sync_zalo_active_state(&window, active_service, &zalo);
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
                    let _ = rt.webview.load_url(service.home_url());
                    if !messenger.deferred_load && !zalo.deferred_load {
                        warmup_deadline = None;
                    }
                    sync_badge_and_tooltip(&tray_icon, &messenger, &zalo);
                    sync_topbar_ui(
                        &topbar_webview,
                        &mut last_topbar_state,
                        active_service,
                        &messenger,
                        &zalo,
                        false,
                    );
                }
                UserEvent::MenuAction(action) => match action {
                    MenuAction::ToggleVisible => {
                        let _ = proxy.send_event(UserEvent::TrayToggle);
                    }
                    MenuAction::SwitchService(svc) => {
                        let _ = proxy.send_event(UserEvent::SwitchService(svc));
                    }
                    MenuAction::GoHome => {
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
                        let _ = rt.webview.load_url(rt.service.home_url());
                        let _ = rt.webview.focus();
                        if !messenger.deferred_load && !zalo.deferred_load {
                            warmup_deadline = None;
                        }
                    }
                    MenuAction::Reload => {
                        let rt = match active_service {
                            ServiceId::Messenger => &mut messenger,
                            ServiceId::Zalo => &mut zalo,
                        };
                        if rt.deferred_load {
                            ensure_service_loaded(rt);
                        } else if rt.is_offline_page {
                            rt.expecting_manual_load = true;
                            rt.is_offline_page = false;
                            let _ = rt.webview.load_url(rt.service.home_url());
                        } else {
                            let _ = rt.webview.reload();
                        }
                        let _ = rt.webview.focus();
                        if !messenger.deferred_load && !zalo.deferred_load {
                            warmup_deadline = None;
                        }
                    }
                    MenuAction::ToggleInfoPanel => {
                        let rt = match active_service {
                            ServiceId::Messenger => &messenger,
                            ServiceId::Zalo => &zalo,
                        };
                        let _ = rt.webview.evaluate_script(
                            "window.__chathubToggleInfoPanel && window.__chathubToggleInfoPanel();",
                        );
                        let _ = rt.webview.focus();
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
                    }
                    MenuAction::ZoomOut => {
                        zoom_level = (zoom_level - 0.1).max(0.5);
                        let _ = messenger.webview.zoom(zoom_level);
                        let _ = zalo.webview.zoom(zoom_level);
                    }
                    MenuAction::ZoomReset => {
                        zoom_level = 1.0;
                        let _ = messenger.webview.zoom(zoom_level);
                        let _ = zalo.webview.zoom(zoom_level);
                    }
                    MenuAction::Logout(svc) => {
                        let _ = proxy.send_event(UserEvent::LogoutRequested(svc));
                    }
                    MenuAction::Quit => {
                        is_quitting = true;
                        save_deadline = None;
                        if !is_smoke_test {
                            save_window_state(&window, &mut normal_bounds, active_service);
                        }
                        should_exit = true;
                    }
                },
                UserEvent::SmokeTestDone => {
                    let guards_ok = run_smoke_test_guards();
                    println!(
                        "SMOKE_TEST_OK window=true tray=true menu=true services=2 guards={guards_ok}"
                    );
                    std::process::exit(if guards_ok { 0 } else { 1 });
                }
            },
            Event::LoopDestroyed if !is_smoke_test => {
                save_window_state(&window, &mut normal_bounds, active_service);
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
                        save_window_state(&window, &mut normal_bounds, active_service);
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

            if let Some(next_deadline) = compute_next_deadline(save_deadline, warmup_deadline) {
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
        compute_next_deadline, generate_ipc_token, is_ipc_origin_allowed,
        should_update_topbar_state, TopbarUiState,
    };
    use crate::service::ServiceId;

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
    }

    #[test]
    fn skips_redundant_topbar_ui_updates() {
        let mut last = None;
        let state_a = TopbarUiState {
            active: ServiceId::Messenger,
            messenger_unread: 1,
            zalo_unread: 0,
            messenger_offline: false,
            zalo_offline: false,
        };
        let state_b = TopbarUiState {
            active: ServiceId::Zalo,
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
        let later = base + Duration::from_millis(1800);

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
    }
}
