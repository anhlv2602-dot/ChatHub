use std::collections::HashMap;

use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{AboutMetadata, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    ToggleVisible,
    GoHome,
    Reload,
    GoBack,
    GoForward,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    HideWindow,
    Logout,
    Quit,
}

pub struct AppMenus {
    pub app_menu: Menu,
    pub tray_menu: Menu,
    pub tray_toggle_item: MenuItem,
    pub actions: HashMap<MenuId, MenuAction>,
}

fn cmd_accel(code: Code) -> Option<Accelerator> {
    Some(Accelerator::new(Modifiers::META, code))
}

pub fn build_menus() -> AppMenus {
    let mut actions = HashMap::new();

    // Application menu (macOS top menu bar)
    let app_menu = Menu::new();

    let about_meta = AboutMetadata {
        name: Some("Messenger".to_string()),
        version: Some("1.0.0".to_string()),
        comments: Some("Native Rust macOS wrapper for Facebook Messenger".to_string()),
        ..Default::default()
    };

    let app_logout = MenuItem::new("Đăng xuất Facebook...", true, None);
    let app_quit = MenuItem::new("Thoát Messenger", true, cmd_accel(Code::KeyQ));
    actions.insert(app_logout.id().clone(), MenuAction::Logout);
    actions.insert(app_quit.id().clone(), MenuAction::Quit);

    let messenger_submenu = Submenu::with_items(
        "Messenger",
        true,
        &[
            &PredefinedMenuItem::about(Some("Giới thiệu Messenger"), Some(about_meta)),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(Some("Dịch vụ")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Ẩn Messenger")),
            &PredefinedMenuItem::hide_others(Some("Ẩn các ứng dụng khác")),
            &PredefinedMenuItem::show_all(Some("Hiện tất cả")),
            &PredefinedMenuItem::separator(),
            &app_logout,
            &PredefinedMenuItem::separator(),
            &app_quit,
        ],
    )
    .expect("failed to build Messenger submenu");

    let edit_submenu = Submenu::with_items(
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
        ],
    )
    .expect("failed to build Edit submenu");

    let view_reload = MenuItem::new("Tải lại", true, cmd_accel(Code::KeyR));
    let view_zoom_reset = MenuItem::new("Kích thước mặc định", true, cmd_accel(Code::Digit0));
    let view_zoom_in = MenuItem::new("Phóng to", true, cmd_accel(Code::Equal));
    let view_zoom_out = MenuItem::new("Thu nhỏ", true, cmd_accel(Code::Minus));
    actions.insert(view_reload.id().clone(), MenuAction::Reload);
    actions.insert(view_zoom_reset.id().clone(), MenuAction::ZoomReset);
    actions.insert(view_zoom_in.id().clone(), MenuAction::ZoomIn);
    actions.insert(view_zoom_out.id().clone(), MenuAction::ZoomOut);

    let view_submenu = Submenu::with_items(
        "View",
        true,
        &[
            &view_reload,
            &PredefinedMenuItem::separator(),
            &view_zoom_reset,
            &view_zoom_in,
            &view_zoom_out,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::fullscreen(Some("Toàn màn hình")),
        ],
    )
    .expect("failed to build View submenu");

    let nav_home = MenuItem::new("Trang tin nhắn", true, cmd_accel(Code::Digit1));
    let nav_back = MenuItem::new("Quay lại", true, cmd_accel(Code::BracketLeft));
    let nav_forward = MenuItem::new("Đi tiếp", true, cmd_accel(Code::BracketRight));
    actions.insert(nav_home.id().clone(), MenuAction::GoHome);
    actions.insert(nav_back.id().clone(), MenuAction::GoBack);
    actions.insert(nav_forward.id().clone(), MenuAction::GoForward);

    let nav_submenu = Submenu::with_items(
        "Điều hướng",
        true,
        &[
            &nav_home,
            &PredefinedMenuItem::separator(),
            &nav_back,
            &nav_forward,
        ],
    )
    .expect("failed to build Navigate submenu");

    let win_close = MenuItem::new("Đóng cửa sổ", true, cmd_accel(Code::KeyW));
    actions.insert(win_close.id().clone(), MenuAction::HideWindow);

    let window_submenu = Submenu::with_items(
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(Some("Thu nhỏ")),
            &PredefinedMenuItem::maximize(Some("Phóng to / Khôi phục")),
            &PredefinedMenuItem::separator(),
            &win_close,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::bring_all_to_front(Some("Đưa tất cả lên trên")),
        ],
    )
    .expect("failed to build Window submenu");

    app_menu
        .append_items(&[
            &messenger_submenu,
            &edit_submenu,
            &view_submenu,
            &nav_submenu,
            &window_submenu,
        ])
        .expect("failed to append app menu items");

    // Tray context menu
    let tray_toggle_item = MenuItem::new("Ẩn Messenger", true, None);
    let tray_home = MenuItem::new("Mở trang tin nhắn", true, None);
    let tray_reload = MenuItem::new("Tải lại", true, None);
    let tray_logout = MenuItem::new("Đăng xuất Facebook...", true, None);
    let tray_quit = MenuItem::new("Thoát Messenger", true, None);

    actions.insert(tray_toggle_item.id().clone(), MenuAction::ToggleVisible);
    actions.insert(tray_home.id().clone(), MenuAction::GoHome);
    actions.insert(tray_reload.id().clone(), MenuAction::Reload);
    actions.insert(tray_logout.id().clone(), MenuAction::Logout);
    actions.insert(tray_quit.id().clone(), MenuAction::Quit);

    let tray_menu = Menu::new();
    tray_menu
        .append_items(&[
            &tray_toggle_item,
            &tray_home,
            &tray_reload,
            &PredefinedMenuItem::separator(),
            &tray_logout,
            &PredefinedMenuItem::separator(),
            &tray_quit,
        ])
        .expect("failed to append tray menu items");

    AppMenus {
        app_menu,
        tray_menu,
        tray_toggle_item,
        actions,
    }
}
