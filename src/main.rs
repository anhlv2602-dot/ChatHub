mod dock;
mod menu;
mod url_guard;
mod window_state;

use std::io::Cursor;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use tray_icon::menu::MenuEvent;
use tray_icon::{Icon as TrayIconImage, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use wry::{NewWindowResponse, WebViewBuilder};

#[cfg(target_os = "macos")]
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};

use menu::{build_menus, MenuAction};
use url_guard::{
    is_allowed_in_app_url, is_blocked_facebook_nav_url, is_call_popup_url, is_chat_page_url,
    is_facebook_home_redirect, is_meta_infra_url, safe_external_url, MESSENGER_URL,
};
use window_state::{load_window_state, save_window_state, MIN_HEIGHT, MIN_WIDTH};

const SAFARI_USER_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3 Safari/605.1.15";
const INJECT_SCRIPT_TEMPLATE: &str = include_str!("inject.js");
const OFFLINE_HTML_TEMPLATE: &str = include_str!("offline.html");
const TRAY_ICON_PNG: &[u8] = include_bytes!("../assets/trayTemplate@2x.png");

#[derive(Debug, Clone)]
enum UserEvent {
    Navigate(String),
    LogoutRequested,
    UnreadCountChanged(u32),
    OpenExternal(String),
    RetryLoad,
    MenuAction(MenuAction),
    TrayToggle,
    SmokeTestDone,
}

#[derive(Debug, Deserialize)]
struct IpcMessage {
    token: String,
    action: String,
    url: Option<String>,
    count: Option<u32>,
}

fn generate_ipc_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let stack_var = 0u8;
    let addr = (&stack_var as *const u8) as usize;
    format!("{nanos:x}-{pid:x}-{addr:x}")
}

fn decode_tray_icon() -> Result<TrayIconImage, Box<dyn std::error::Error>> {
    let decoder = png::Decoder::new(Cursor::new(TRAY_ICON_PNG));
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buf)?;
    let rgba = buf[..info.buffer_size()].to_vec();
    Ok(TrayIconImage::from_rgba(rgba, info.width, info.height)?)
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

    allowed.iter().all(|u| is_allowed_in_app_url(u))
        && is_chat_page_url("https://www.facebook.com/messages/")
        && !is_chat_page_url("https://www.facebook.com/login/")
        && is_meta_infra_url("https://www.fbsbx.com/test")
        && safe_external_url("https://www.fbsbx.com/test").is_none()
        && blocked
            .iter()
            .all(|u| !is_allowed_in_app_url(u) && is_blocked_facebook_nav_url(u))
        && dock::format_unread_badge(0).is_none()
        && dock::format_unread_badge(3).as_deref() == Some("3")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let is_smoke_test = std::env::args().any(|arg| arg == "--smoke-test");
    let ipc_token = generate_ipc_token();
    let init_script = INJECT_SCRIPT_TEMPLATE.replace("__IPC_TOKEN__", &ipc_token);
    let _offline_html = OFFLINE_HTML_TEMPLATE.replace("__IPC_TOKEN__", &ipc_token);

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Regular);

    let proxy = event_loop.create_proxy();

    let monitors: Vec<_> = event_loop.available_monitors().collect();
    let initial_state = load_window_state(&monitors);

    let mut window_builder = WindowBuilder::new()
        .with_title("Messenger")
        .with_inner_size(LogicalSize::new(initial_state.width, initial_state.height))
        .with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT))
        .with_visible(!is_smoke_test);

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
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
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
        .with_tooltip("Messenger")
        .with_icon_templated(tray_icon_img)
        .with_menu(Box::new(menus.tray_menu))
        .with_menu_on_left_click(false)
        .build()?;

    // Clear any stale Dock badge on launch.
    dock::set_dock_badge(None);

    let nav_proxy = proxy.clone();
    let ipc_proxy = proxy.clone();
    let expected_token = ipc_token.clone();

    let initial_url = if is_smoke_test {
        "about:blank"
    } else {
        MESSENGER_URL
    };

    let webview = WebViewBuilder::new()
        .with_user_agent(SAFARI_USER_AGENT)
        .with_url(initial_url)
        .with_initialization_script(&init_script)
        .with_navigation_handler(move |url| {
            if is_allowed_in_app_url(&url) || is_meta_infra_url(&url) {
                return true;
            }
            if is_facebook_home_redirect(&url) {
                let _ = nav_proxy.send_event(UserEvent::Navigate(MESSENGER_URL.to_string()));
                return false;
            }
            false
        })
        .with_new_window_req_handler(|url, _features| {
            if is_call_popup_url(&url) {
                return NewWindowResponse::Allow;
            }
            if let Some(ext) = safe_external_url(&url) {
                let _ = open::that_detached(ext);
            }
            NewWindowResponse::Deny
        })
        .with_ipc_handler(move |req| {
            if let Ok(msg) = serde_json::from_str::<IpcMessage>(req.body()) {
                if msg.token == expected_token {
                    match msg.action.as_str() {
                        "logout" => {
                            let _ = ipc_proxy.send_event(UserEvent::LogoutRequested);
                        }
                        "retry" => {
                            let _ = ipc_proxy.send_event(UserEvent::RetryLoad);
                        }
                        "open_external" => {
                            if let Some(url) = msg.url {
                                let _ = ipc_proxy.send_event(UserEvent::OpenExternal(url));
                            }
                        }
                        "unread_count" => {
                            if let Some(count) = msg.count {
                                let _ = ipc_proxy.send_event(UserEvent::UnreadCountChanged(count));
                            }
                        }
                        _ => {}
                    }
                }
            }
        })
        .build(&window)?;

    if is_smoke_test {
        let smoke_proxy = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let _ = smoke_proxy.send_event(UserEvent::SmokeTestDone);
        });
    }

    let mut is_quitting = false;
    let mut is_visible = !is_smoke_test;
    let mut zoom_level: f64 = 1.0;

    let tray_toggle_item = menus.tray_toggle_item;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                save_window_state(&window);
                if cfg!(target_os = "macos") && !is_quitting {
                    window.set_visible(false);
                    is_visible = false;
                    tray_toggle_item.set_text("Hiện Messenger");
                } else {
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::Moved(_),
                ..
            } => {
                if !is_smoke_test {
                    save_window_state(&window);
                }
            }
            Event::Reopen { .. } => {
                window.set_visible(true);
                window.set_focus();
                is_visible = true;
                tray_toggle_item.set_text("Ẩn Messenger");
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::Navigate(url) => {
                    let _ = webview.load_url(&url);
                }
                UserEvent::RetryLoad => {
                    let _ = webview.load_url(MESSENGER_URL);
                }
                UserEvent::UnreadCountChanged(count) => {
                    let badge = dock::format_unread_badge(count);
                    dock::set_dock_badge(badge.as_deref());
                    let tooltip = match badge {
                        Some(b) => format!("Messenger ({b} tin chưa đọc)"),
                        None => "Messenger".to_string(),
                    };
                    let _ = tray_icon.set_tooltip(Some(tooltip));
                }
                UserEvent::OpenExternal(url) => {
                    if let Some(ext) = safe_external_url(&url) {
                        let _ = open::that_detached(ext);
                    }
                }
                UserEvent::TrayToggle => {
                    if is_visible && window.is_focused() {
                        window.set_visible(false);
                        is_visible = false;
                        tray_toggle_item.set_text("Hiện Messenger");
                    } else {
                        window.set_visible(true);
                        window.set_focus();
                        is_visible = true;
                        tray_toggle_item.set_text("Ẩn Messenger");
                    }
                }
                UserEvent::LogoutRequested => {
                    window.set_visible(true);
                    window.set_focus();
                    is_visible = true;
                    tray_toggle_item.set_text("Ẩn Messenger");

                    let choice = rfd::MessageDialog::new()
                        .set_level(rfd::MessageLevel::Info)
                        .set_title("Đăng xuất Facebook")
                        .set_description(
                            "Bạn có chắc muốn đăng xuất khỏi tài khoản Messenger hiện tại?\nPhiên đăng nhập sẽ bị xóa và ứng dụng sẽ quay lại màn hình đăng nhập.",
                        )
                        .set_buttons(rfd::MessageButtons::OkCancelCustom(
                            "Đăng xuất".to_string(),
                            "Hủy".to_string(),
                        ))
                        .show();

                    if choice == rfd::MessageDialogResult::Custom("Đăng xuất".to_string())
                        || choice == rfd::MessageDialogResult::Ok
                    {
                        let _ = webview.clear_all_browsing_data();
                        dock::set_dock_badge(None);
                        let _ = tray_icon.set_tooltip(Some("Messenger"));
                        let _ = webview.load_url(MESSENGER_URL);
                    }
                }
                UserEvent::MenuAction(action) => match action {
                    MenuAction::ToggleVisible => {
                        let _ = proxy.send_event(UserEvent::TrayToggle);
                    }
                    MenuAction::GoHome => {
                        window.set_visible(true);
                        window.set_focus();
                        is_visible = true;
                        tray_toggle_item.set_text("Ẩn Messenger");
                        let _ = webview.load_url(MESSENGER_URL);
                    }
                    MenuAction::Reload => {
                        let _ = webview.evaluate_script("window.location.reload()");
                    }
                    MenuAction::GoBack => {
                        let _ = webview.evaluate_script("window.history.back()");
                    }
                    MenuAction::GoForward => {
                        let _ = webview.evaluate_script("window.history.forward()");
                    }
                    MenuAction::ZoomIn => {
                        zoom_level = (zoom_level + 0.1).min(2.5);
                        let _ = webview.zoom(zoom_level);
                    }
                    MenuAction::ZoomOut => {
                        zoom_level = (zoom_level - 0.1).max(0.5);
                        let _ = webview.zoom(zoom_level);
                    }
                    MenuAction::ZoomReset => {
                        zoom_level = 1.0;
                        let _ = webview.zoom(zoom_level);
                    }
                    MenuAction::HideWindow => {
                        window.set_visible(false);
                        is_visible = false;
                        tray_toggle_item.set_text("Hiện Messenger");
                    }
                    MenuAction::Logout => {
                        let _ = proxy.send_event(UserEvent::LogoutRequested);
                    }
                    MenuAction::Quit => {
                        is_quitting = true;
                        save_window_state(&window);
                        *control_flow = ControlFlow::Exit;
                    }
                },
                UserEvent::SmokeTestDone => {
                    let guards_ok = run_smoke_test_guards();
                    println!(
                        "SMOKE_TEST_OK window=true tray=true menu=true guards={guards_ok}"
                    );
                    std::process::exit(if guards_ok { 0 } else { 1 });
                }
            },
            Event::LoopDestroyed => {
                if !is_smoke_test {
                    save_window_state(&window);
                }
            }
            _ => {}
        }
    });
}
