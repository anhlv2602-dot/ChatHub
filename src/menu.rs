use std::collections::HashMap;

use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{
    AboutMetadata, CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};

use crate::archive::export::ExportFormat;
use crate::service::ServiceId;
use crate::unified::ViewTab;

pub const MEDIA_QUOTA_500_MB: u64 = 500 * 1024 * 1024;
pub const MEDIA_QUOTA_2_GB: u64 = 2 * 1024 * 1024 * 1024;
pub const MEDIA_QUOTA_5_GB: u64 = 5 * 1024 * 1024 * 1024;
pub const MEDIA_QUOTA_10_GB: u64 = 10 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    ToggleVisible,
    SwitchTab(ViewTab),
    OpenArchive,
    ToggleBackfillActiveChat,
    ImportFbJson,
    ExportActiveThread(ExportFormat),
    SetMediaQuota(Option<u64>),
    WipeAllArchive,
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

pub struct ArchiveMenuHandles {
    pub backfill_item: MenuItem,
    pub media_off_item: CheckMenuItem,
    pub media_500mb_item: CheckMenuItem,
    pub media_2gb_item: CheckMenuItem,
    pub media_5gb_item: CheckMenuItem,
    pub media_10gb_item: CheckMenuItem,
}

pub fn sync_archive_media_menu_checks(
    handles: &ArchiveMenuHandles,
    media_enabled: bool,
    media_max_bytes: u64,
) {
    let off = !media_enabled || media_max_bytes == 0;
    handles.media_off_item.set_checked(off);
    handles
        .media_500mb_item
        .set_checked(!off && media_max_bytes == MEDIA_QUOTA_500_MB);
    handles
        .media_2gb_item
        .set_checked(!off && media_max_bytes == MEDIA_QUOTA_2_GB);
    handles
        .media_5gb_item
        .set_checked(!off && media_max_bytes == MEDIA_QUOTA_5_GB);
    handles
        .media_10gb_item
        .set_checked(!off && media_max_bytes == MEDIA_QUOTA_10_GB);
}

pub fn sync_backfill_menu_label(handles: &ArchiveMenuHandles, backfilling: bool) {
    let label = if backfilling {
        "Dừng kéo tin cũ"
    } else {
        "Kéo thêm tin cũ của đoạn chat hiện tại"
    };
    handles.backfill_item.set_text(label);
}

pub struct AppMenus {
    pub app_menu: Menu,
    pub tray_menu: Menu,
    pub tray_toggle_item: MenuItem,
    pub app_notifications_item: CheckMenuItem,
    pub tray_notifications_item: CheckMenuItem,
    pub archive_handles: ArchiveMenuHandles,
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
            &nav_home,
            &PredefinedMenuItem::separator(),
            &nav_back,
            &nav_forward,
        ],
    )
    .expect("failed to build Navigate submenu");

    // Archive top-level menu ("Lưu trữ")
    let archive_open_current = MenuItem::new(
        "Xem lịch sử đoạn chat hiện tại",
        true,
        cmd_shift_accel(Code::KeyH),
    );
    let archive_backfill_item =
        MenuItem::new("Kéo thêm tin cũ của đoạn chat hiện tại", true, None);
    let archive_import_fb = MenuItem::new("Import lịch sử Facebook (JSON)...", true, None);

    let export_html = MenuItem::new("HTML (.html)...", true, None);
    let export_md = MenuItem::new("Markdown (.md)...", true, None);
    let export_json = MenuItem::new("JSON (.json)...", true, None);
    let export_submenu = Submenu::with_items(
        "Xuất đoạn chat hiện tại",
        true,
        &[&export_html, &export_md, &export_json],
    )
    .expect("failed to build Export submenu");

    let media_off_item = CheckMenuItem::new("Tắt (chỉ lưu chữ)", true, false, None);
    let media_500mb_item = CheckMenuItem::new("500 MB", true, false, None);
    let media_2gb_item = CheckMenuItem::new("2 GB (Mặc định)", true, true, None);
    let media_5gb_item = CheckMenuItem::new("5 GB", true, false, None);
    let media_10gb_item = CheckMenuItem::new("10 GB", true, false, None);
    let media_quota_submenu = Submenu::with_items(
        "Lưu ảnh tự động",
        true,
        &[
            &media_off_item,
            &PredefinedMenuItem::separator(),
            &media_500mb_item,
            &media_2gb_item,
            &media_5gb_item,
            &media_10gb_item,
        ],
    )
    .expect("failed to build Media Quota submenu");

    let archive_wipe_all = MenuItem::new("Xóa toàn bộ kho lưu trữ...", true, None);

    actions.insert(archive_open_current.id().clone(), MenuAction::OpenArchive);
    actions.insert(
        archive_backfill_item.id().clone(),
        MenuAction::ToggleBackfillActiveChat,
    );
    actions.insert(archive_import_fb.id().clone(), MenuAction::ImportFbJson);
    actions.insert(
        export_html.id().clone(),
        MenuAction::ExportActiveThread(ExportFormat::Html),
    );
    actions.insert(
        export_md.id().clone(),
        MenuAction::ExportActiveThread(ExportFormat::Markdown),
    );
    actions.insert(
        export_json.id().clone(),
        MenuAction::ExportActiveThread(ExportFormat::Json),
    );
    actions.insert(
        media_off_item.id().clone(),
        MenuAction::SetMediaQuota(None),
    );
    actions.insert(
        media_500mb_item.id().clone(),
        MenuAction::SetMediaQuota(Some(MEDIA_QUOTA_500_MB)),
    );
    actions.insert(
        media_2gb_item.id().clone(),
        MenuAction::SetMediaQuota(Some(MEDIA_QUOTA_2_GB)),
    );
    actions.insert(
        media_5gb_item.id().clone(),
        MenuAction::SetMediaQuota(Some(MEDIA_QUOTA_5_GB)),
    );
    actions.insert(
        media_10gb_item.id().clone(),
        MenuAction::SetMediaQuota(Some(MEDIA_QUOTA_10_GB)),
    );
    actions.insert(archive_wipe_all.id().clone(), MenuAction::WipeAllArchive);

    let archive_submenu = Submenu::with_items(
        "Lưu trữ",
        true,
        &[
            &archive_open_current,
            &archive_backfill_item,
            &PredefinedMenuItem::separator(),
            &archive_import_fb,
            &export_submenu,
            &PredefinedMenuItem::separator(),
            &media_quota_submenu,
            &archive_wipe_all,
        ],
    )
    .expect("failed to build Archive submenu");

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
            &archive_submenu,
            &window_submenu,
        ])
        .expect("failed to append app menu items");

    // Tray context menu
    let tray_toggle_item = MenuItem::new("Ẩn ChatHub", true, None);
    let tray_unified = MenuItem::new("Mở Tất cả (Hộp thư chung)", true, None);
    let tray_messenger = MenuItem::new("Mở Messenger", true, None);
    let tray_zalo = MenuItem::new("Mở Zalo", true, None);
    let tray_archive = MenuItem::new("Xem lịch sử tin nhắn...", true, None);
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
        archive_handles: ArchiveMenuHandles {
            backfill_item: archive_backfill_item,
            media_off_item,
            media_500mb_item,
            media_2gb_item,
            media_5gb_item,
            media_10gb_item,
        },
        actions,
    }
}
