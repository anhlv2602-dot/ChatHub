pub fn parse_unread_badge(title: &str) -> Option<String> {
    let trimmed = title.trim_start();
    let rest = trimmed.strip_prefix('(')?;
    let end = rest.find(')')?;
    let candidate = &rest[..end];
    if candidate.is_empty() {
        return None;
    }

    let (digits, plus) = match candidate.strip_suffix('+') {
        Some(prefix) => (prefix, true),
        None => (candidate, false),
    };

    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    if plus {
        Some(format!("{digits}+"))
    } else {
        Some(digits.to_string())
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
    use super::parse_unread_badge;

    #[test]
    fn parses_unread_counts_from_title() {
        assert_eq!(parse_unread_badge("(3) Messenger | Facebook"), Some("3".to_string()));
        assert_eq!(parse_unread_badge("(20+) Messenger"), Some("20+".to_string()));
        assert_eq!(parse_unread_badge("Messenger | Facebook"), None);
        assert_eq!(parse_unread_badge("(abc) Messenger"), None);
        assert_eq!(parse_unread_badge("() Messenger"), None);
    }
}
