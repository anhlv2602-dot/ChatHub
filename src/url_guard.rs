use url::Url;

pub const MESSENGER_URL: &str = "https://www.facebook.com/messages/";

const ALLOWED_PREFIXES: &[&str] = &[
    "/messages",
    "/t",
    "/e2ee",
    "/messenger_media",
    "/groupcall",
    "/videocall",
    "/call",
    "/login",
    "/login.php",
    "/checkpoint",
    "/two_step_verification",
    "/two_factor",
    "/recover",
    "/auth",
    "/privacy/consent",
    "/cookie",
    "/consent",
];

const CHAT_PREFIXES: &[&str] = &["/messages", "/t", "/e2ee"];
const CALL_PREFIXES: &[&str] = &["/groupcall", "/videocall", "/call"];

fn path_matches_any(path: &str, prefixes: &[&str]) -> bool {
    let lower = path.to_ascii_lowercase();
    prefixes.iter().any(|prefix| {
        lower == *prefix
            || (lower.starts_with(prefix) && lower.as_bytes().get(prefix.len()) == Some(&b'/'))
    })
}

pub fn is_redirect_shim_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "l.facebook.com" || lower == "lm.facebook.com"
}

pub fn is_trusted_meta_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    if is_redirect_shim_host(&lower) {
        return false;
    }
    lower == "facebook.com"
        || lower.ends_with(".facebook.com")
        || lower == "messenger.com"
        || lower.ends_with(".messenger.com")
}

pub fn is_meta_infra_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "fbsbx.com"
        || lower.ends_with(".fbsbx.com")
        || lower == "fbcdn.net"
        || lower.ends_with(".fbcdn.net")
        || lower == "facebook.net"
        || lower.ends_with(".facebook.net")
}

pub fn is_meta_infra_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    is_meta_infra_host(host)
}

pub fn is_chat_page_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    is_trusted_meta_host(host) && path_matches_any(parsed.path(), CHAT_PREFIXES)
}

pub fn is_allowed_in_app_url(raw: &str) -> bool {
    if raw == "about:blank"
        || raw == "about:srcdoc"
        || raw.starts_with("blob:")
        || raw.starts_with("data:")
    {
        return true;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if !is_trusted_meta_host(host) {
        return false;
    }
    if host.eq_ignore_ascii_case("accountscenter.facebook.com") {
        return true;
    }
    path_matches_any(parsed.path(), ALLOWED_PREFIXES)
}

pub fn is_facebook_home_redirect(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if !is_trusted_meta_host(host) {
        return false;
    }
    let path = parsed.path();
    path == "/" || path.eq_ignore_ascii_case("/home.php")
}

pub fn is_blocked_facebook_nav_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    is_trusted_meta_host(host) && !is_allowed_in_app_url(raw)
}

pub fn is_call_popup_url(raw: &str) -> bool {
    if raw == "about:blank" {
        return true;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    is_trusted_meta_host(host) && path_matches_any(parsed.path(), CALL_PREFIXES)
}

pub fn unwrap_external_url(raw: &str) -> String {
    let Ok(parsed) = Url::parse(raw) else {
        return raw.to_string();
    };
    let Some(host) = parsed.host_str() else {
        return raw.to_string();
    };
    if is_redirect_shim_host(host) && parsed.path() == "/l.php" {
        for (key, val) in parsed.query_pairs() {
            if key == "u" {
                if let Ok(target) = Url::parse(&val) {
                    if target.scheme() == "http" || target.scheme() == "https" {
                        return target.to_string();
                    }
                }
            }
        }
    }
    raw.to_string()
}

pub fn safe_external_url(raw: &str) -> Option<String> {
    let candidate = unwrap_external_url(raw);
    if is_blocked_facebook_nav_url(&candidate) || is_meta_infra_url(&candidate) {
        return None;
    }
    let parsed = Url::parse(&candidate).ok()?;
    if parsed.scheme() == "http" || parsed.scheme() == "https" {
        Some(parsed.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_messenger_and_auth_urls() {
        let allowed = [
            "about:blank",
            "about:srcdoc",
            "blob:https://www.facebook.com/1234",
            "data:text/plain;base64,SGVsbG8=",
            "https://www.facebook.com/messages/",
            "https://www.facebook.com/messages/t/12345",
            "https://www.facebook.com/e2ee/t/999",
            "https://www.facebook.com/login/",
            "https://www.facebook.com/login.php?next=https%3A%2F%2Fwww.facebook.com%2Fmessages%2F",
            "https://www.facebook.com/two_step_verification/",
            "https://www.facebook.com/checkpoint/",
            "https://www.facebook.com/groupcall/123",
            "https://accountscenter.facebook.com/",
        ];
        for url in allowed {
            assert!(is_allowed_in_app_url(url), "expected allowed: {url}");
        }
    }

    #[test]
    fn blocks_non_chat_facebook_urls() {
        let blocked = [
            "https://www.facebook.com/",
            "https://www.facebook.com/home.php",
            "https://www.facebook.com/watch",
            "https://www.facebook.com/reel/123",
            "https://www.facebook.com/marketplace",
            "https://www.facebook.com/groups/feed/",
            "https://www.facebook.com/gaming",
            "https://www.facebook.com/zuck",
        ];
        for url in blocked {
            assert!(!is_allowed_in_app_url(url), "expected blocked: {url}");
            assert!(is_blocked_facebook_nav_url(url), "expected blocked fb nav: {url}");
            assert_eq!(safe_external_url(url), None);
        }
    }

    #[test]
    fn handles_meta_infra_domains() {
        let infra = [
            "https://www.fbsbx.com/desktop_login_iframe",
            "https://lookaside.fbsbx.com/file/123",
            "https://static.xx.fbcdn.net/rsrc.php/abc",
            "https://connect.facebook.net/en_US/sdk.js",
        ];
        for url in infra {
            assert!(is_meta_infra_url(url), "expected infra url: {url}");
            assert_eq!(safe_external_url(url), None, "must never open infra externally: {url}");
        }
    }

    #[test]
    fn identifies_chat_page_urls() {
        assert!(is_chat_page_url("https://www.facebook.com/messages/"));
        assert!(is_chat_page_url("https://www.facebook.com/messages/t/12345"));
        assert!(is_chat_page_url("https://www.facebook.com/e2ee/t/999"));
        assert!(!is_chat_page_url("https://www.facebook.com/login/"));
    }

    #[test]
    fn handles_home_redirect_and_call_popups() {
        assert!(is_facebook_home_redirect("https://www.facebook.com/"));
        assert!(is_facebook_home_redirect("https://www.facebook.com/home.php"));
        assert!(!is_facebook_home_redirect("https://www.facebook.com/messages/"));

        assert!(is_call_popup_url("about:blank"));
        assert!(is_call_popup_url("https://www.facebook.com/groupcall/123"));
        assert!(is_call_popup_url("https://www.facebook.com/videocall/abc"));
        assert!(!is_call_popup_url("https://www.facebook.com/watch"));
    }

    #[test]
    fn unwraps_redirect_shim_safely() {
        let wrapped = "https://l.facebook.com/l.php?u=https%3A%2F%2Fexample.com%2Fdocs&h=abc";
        assert_eq!(unwrap_external_url(wrapped), "https://example.com/docs");
        assert_eq!(
            safe_external_url(wrapped),
            Some("https://example.com/docs".to_string())
        );

        let blocked_wrapped = "https://lm.facebook.com/l.php?u=https%3A%2F%2Fwww.facebook.com%2Fwatch";
        assert_eq!(safe_external_url(blocked_wrapped), None);

        let infra_wrapped = "https://l.facebook.com/l.php?u=https%3A%2F%2Fwww.fbsbx.com%2Ffoo";
        assert_eq!(safe_external_url(infra_wrapped), None);

        assert_eq!(safe_external_url("javascript:alert(1)"), None);
    }
}
