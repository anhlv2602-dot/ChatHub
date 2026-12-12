pub fn format_unread_badge(count: u32) -> Option<String> {
    if count == 0 {
        None
    } else if count > 99 {
        Some("99+".to_string())
    } else {
        Some(count.to_string())
    }
}

#[cfg(target_os = "macos")]
pub fn set_dock_badge(badge: Option<&str>) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let dock_tile = app.dockTile();
    let label = badge.map(NSString::from_str);
    dock_tile.setBadgeLabel(label.as_deref());
}

#[cfg(not(target_os = "macos"))]
pub fn set_dock_badge(_badge: Option<&str>) {}

#[cfg(test)]
mod tests {
    use super::format_unread_badge;

    #[test]
    fn formats_unread_badge_counts() {
        assert_eq!(format_unread_badge(0), None);
        assert_eq!(format_unread_badge(1), Some("1".to_string()));
        assert_eq!(format_unread_badge(99), Some("99".to_string()));
        assert_eq!(format_unread_badge(100), Some("99+".to_string()));
    }
}
