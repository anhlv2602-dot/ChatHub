use std::collections::HashMap;

use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{
    AboutMetadata, CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};

use crate::service::ServiceId;
use crate::unified::ViewTab;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    ToggleVisible,
    SwitchTab(ViewTab),
    OpenArchive,
    SyncActiveChatHistory,
    GoHome,
    Reload,
    ToggleInfoPanel,
    ToggleZaloRail,
    ToggleNotifications,
    GoBack,
    GoForward,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Logout(ServiceId),
    Quit,
}

pub struct AppMenus {
    pub app_menu: Menu,
    pub tray_menu: Menu,
    pub tray_toggle_item: MenuItem,
    pub app_notifications_item: CheckMenuItem,
    pub tray_notifications_item: CheckMenuItem,
    pub actions: HashMap<MenuId, MenuAction>,
}

fn cmd_accel(code: Code) -> Option<Accelerator> {
    Some(Accelerator::new(Modifiers::META, code))
}

fn cmd_shift_accel(code: Code) -> Option<Accelerator> {
    Some(Accelerator::new(Modifiers::META | Modifiers::SHIFT, code))
}

fn cmd_alt_accel(code: Code) -> Option<Accelerator> {
    Some(Accelerator::new(Modifiers::META | Modifiers::ALT, code))
}

pub fn build_menus(notifications_enabled: bool) -> AppMenus {
    let mut actions = HashMap::new();

    // Application menu (macOS top menu bar)
    let app_menu = Menu::new();

    let about_meta = AboutMetadata {
        name: Some("ChatHub".to_string()),
        version: Some(env!("CARGO_PKG_VERSION").to_string()),
        comments: Some("Native Rust macOS wrapper for Messenger & Zalo".to_string()),
        ..Default::default()
    };

    let app_notifications_item =
        CheckMenuItem::new("Thông báo tin nhắn", true, notifications_enabled, None);
    let app_logout_messenger = MenuItem::new("Đăng xuất Messenger...", true, None);
    let app_logout_zalo = MenuItem::new("Đăng xuất Zalo...", true, None);
    let app_quit = MenuItem::new("Thoát ChatHub", true, cmd_accel(Code::KeyQ));
    actions.insert(
        app_notifications_item.id().clone(),
        MenuAction::ToggleNotifications,
    );
    actions.insert(
        app_logout_messenger.id().clone(),
        MenuAction::Logout(ServiceId::Messenger),
    );
    actions.insert(
        app_logout_zalo.id().clone(),
        MenuAction::Logout(ServiceId::Zalo),
    );
    actions.insert(app_quit.id().clone(), MenuAction::Quit);

    let chathub_submenu = Submenu::with_items(
        "ChatHub",
        true,
        &[
            &PredefinedMenuItem::about(Some("Giới thiệu ChatHub"), Some(about_meta)),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(Some("Dịch vụ")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Ẩn ChatHub")),
            &PredefinedMenuItem::hide_others(Some("Ẩn các ứng dụng khác")),
            &PredefinedMenuItem::show_all(Some("Hiện tất cả")),
            &PredefinedMenuItem::separator(),
            &app_notifications_item,
            &PredefinedMenuItem::separator(),
            &app_logout_messenger,
            &app_logout_zalo,
            &PredefinedMenuItem::separator(),
            &app_quit,
        ],
    )
    .expect("failed to build ChatHub submenu");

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

    let view_reload = MenuItem::new("Tải lại tab hiện tại", true, cmd_accel(Code::KeyR));
    let view_toggle_info = MenuItem::new(
        "Ẩn / Hiện bảng thông tin đoạn chat",
        true,
        cmd_accel(Code::KeyI),
    );
    let view_toggle_zalo_rail = MenuItem::new(
        "Ẩn / Hiện thanh điều hướng Zalo",
        true,
        cmd_accel(Code::Backslash),
    );
    let view_zoom_reset = MenuItem::new("Kích thước mặc định", true, cmd_accel(Code::Digit0));
    let view_zoom_in = MenuItem::new("Phóng to", true, cmd_accel(Code::Equal));
    let view_zoom_out = MenuItem::new("Thu nhỏ", true, cmd_accel(Code::Minus));
    actions.insert(view_reload.id().clone(), MenuAction::Reload);
    actions.insert(view_toggle_info.id().clone(), MenuAction::ToggleInfoPanel);
    actions.insert(
        view_toggle_zalo_rail.id().clone(),
        MenuAction::ToggleZaloRail,
    );
    actions.insert(view_zoom_reset.id().clone(), MenuAction::ZoomReset);
    actions.insert(view_zoom_in.id().clone(), MenuAction::ZoomIn);
    actions.insert(view_zoom_out.id().clone(), MenuAction::ZoomOut);

    let view_submenu = Submenu::with_items(
        "View",
        true,
        &[
            &view_reload,
            &view_toggle_info,
            &view_toggle_zalo_rail,
            &PredefinedMenuItem::separator(),
            &view_zoom_reset,
            &view_zoom_in,
            &view_zoom_out,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::fullscreen(Some("Toàn màn hình")),
        ],
    )
    .expect("failed to build View submenu");

    let nav_unified = MenuItem::new("Tất cả (Hộp thư chung)", true, cmd_accel(Code::Digit1));
    let nav_messenger = MenuItem::new("Messenger", true, cmd_accel(Code::Digit2));
    let nav_zalo = MenuItem::new("Zalo", true, cmd_accel(Code::Digit3));
    let nav_open_archive = MenuItem::new(
        "Kho lưu trữ tin nhắn...",
        true,
        cmd_shift_accel(Code::KeyH),
    );
    let nav_sync_chat = MenuItem::new("Đồng bộ lịch sử đoạn chat này", true, None);
    let nav_home = MenuItem::new(
        "Trang chính tab hiện tại",
        true,
        cmd_alt_accel(Code::KeyH),
    );
    let nav_back = MenuItem::new("Quay lại", true, cmd_accel(Code::BracketLeft));
    let nav_forward = MenuItem::new("Đi tiếp", true, cmd_accel(Code::BracketRight));
    actions.insert(
        nav_unified.id().clone(),
        MenuAction::SwitchTab(ViewTab::Unified),
    );
    actions.insert(
        nav_messenger.id().clone(),
        MenuAction::SwitchTab(ViewTab::Messenger),
    );
    actions.insert(nav_zalo.id().clone(), MenuAction::SwitchTab(ViewTab::Zalo));
    actions.insert(nav_open_archive.id().clone(), MenuAction::OpenArchive);
    actions.insert(
        nav_sync_chat.id().clone(),
        MenuAction::SyncActiveChatHistory,
    );
    actions.insert(nav_home.id().clone(), MenuAction::GoHome);
    actions.insert(nav_back.id().clone(), MenuAction::GoBack);
    actions.insert(nav_forward.id().clone(), MenuAction::GoForward);

    let nav_submenu = Submenu::with_items(
        "Điều hướng",
        true,
        &[
            &nav_unified,
            &nav_messenger,
            &nav_zalo,
            &PredefinedMenuItem::separator(),
            &nav_open_archive,
            &nav_sync_chat,
            &PredefinedMenuItem::separator(),
            &nav_home,
            &PredefinedMenuItem::separator(),
            &nav_back,
            &nav_forward,
        ],
    )
    .expect("failed to build Navigate submenu");

    // Use native close_window so Cmd+W closes focused call popups properly and
    // triggers WindowEvent::CloseRequested on the main window.
    let window_submenu = Submenu::with_items(
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(Some("Thu nhỏ")),
            &PredefinedMenuItem::maximize(Some("Phóng to / Khôi phục")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::close_window(Some("Đóng cửa sổ")),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::bring_all_to_front(Some("Đưa tất cả lên trên")),
        ],
    )
    .expect("failed to build Window submenu");

    app_menu
        .append_items(&[
            &chathub_submenu,
            &edit_submenu,
            &view_submenu,
            &nav_submenu,
            &window_submenu,
        ])
        .expect("failed to append app menu items");

    // Tray context menu
    let tray_toggle_item = MenuItem::new("Ẩn ChatHub", true, None);
    let tray_unified = MenuItem::new("Mở Tất cả (Hộp thư chung)", true, None);
    let tray_messenger = MenuItem::new("Mở Messenger", true, None);
    let tray_zalo = MenuItem::new("Mở Zalo", true, None);
    let tray_archive = MenuItem::new("Kho lưu trữ tin nhắn...", true, None);
    let tray_reload = MenuItem::new("Tải lại tab hiện tại", true, None);
    let tray_notifications_item =
        CheckMenuItem::new("Thông báo tin nhắn", true, notifications_enabled, None);
    let tray_logout_messenger = MenuItem::new("Đăng xuất Messenger...", true, None);
    let tray_logout_zalo = MenuItem::new("Đăng xuất Zalo...", true, None);
    let tray_quit = MenuItem::new("Thoát ChatHub", true, None);

    actions.insert(tray_toggle_item.id().clone(), MenuAction::ToggleVisible);
    actions.insert(
        tray_unified.id().clone(),
        MenuAction::SwitchTab(ViewTab::Unified),
    );
    actions.insert(
        tray_messenger.id().clone(),
        MenuAction::SwitchTab(ViewTab::Messenger),
    );
    actions.insert(
        tray_zalo.id().clone(),
        MenuAction::SwitchTab(ViewTab::Zalo),
    );
    actions.insert(tray_archive.id().clone(), MenuAction::OpenArchive);
    actions.insert(tray_reload.id().clone(), MenuAction::Reload);
    actions.insert(
        tray_notifications_item.id().clone(),
        MenuAction::ToggleNotifications,
    );
    actions.insert(
        tray_logout_messenger.id().clone(),
        MenuAction::Logout(ServiceId::Messenger),
    );
    actions.insert(
        tray_logout_zalo.id().clone(),
        MenuAction::Logout(ServiceId::Zalo),
    );
    actions.insert(tray_quit.id().clone(), MenuAction::Quit);

    let tray_menu = Menu::new();
    tray_menu
        .append_items(&[
            &tray_toggle_item,
            &tray_unified,
            &tray_messenger,
            &tray_zalo,
            &tray_archive,
            &tray_reload,
            &PredefinedMenuItem::separator(),
            &tray_notifications_item,
            &PredefinedMenuItem::separator(),
            &tray_logout_messenger,
            &tray_logout_zalo,
            &PredefinedMenuItem::separator(),
            &tray_quit,
        ])
        .expect("failed to append tray menu items");

    AppMenus {
        app_menu,
        tray_menu,
        tray_toggle_item,
        app_notifications_item,
        tray_notifications_item,
        actions,
    }
}
