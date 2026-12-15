use std::collections::HashSet;
use std::path::{Path, PathBuf};

use url::Url;

use crate::service::ServiceId;
pub use crate::service::MESSENGER_URL;

const ALLOWED_PREFIXES: &[&str] = &[
    "/messages",
    "/t",
    "/e2ee",
    "/messenger",
    "/messenger_media",
    "/messenger_e2ee",
    "/settings",
    "/encrypted_backups",
    "/secure_storage",
    "/groupcall",
    "/videocall",
    "/call",
    "/login",
    "/login.php",
    "/login_alerts",
    "/checkpoint",
    "/two_step_verification",
    "/two_factor",
    "/recover",
    "/auth",
    "/auth_platform",
    "/x",
    "/oidc",
    "/device",
    "/interstitial",
    "/security",
    "/nt",
    "/zero",
    "/account",
    "/common",
    "/r.php",
    "/privacy",
    "/cookie",
    "/consent",
];

const CHAT_PREFIXES: &[&str] = &["/messages", "/t", "/e2ee"];
const CALL_PREFIXES: &[&str] = &["/groupcall", "/videocall", "/call"];

fn is_http_scheme(parsed: &Url) -> bool {
    parsed.scheme() == "http" || parsed.scheme() == "https"
}

fn host_matches_domain(host: &str, domain: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == domain
        || (lower.len() > domain.len()
            && lower.ends_with(domain)
            && lower.as_bytes()[lower.len() - domain.len() - 1] == b'.')
}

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

pub fn is_meta_auth_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "auth.meta.com"
        || lower.ends_with(".auth.meta.com")
        || lower == "accountscenter.meta.com"
        || lower == "accountscenter.facebook.com"
        || lower == "accountscenter.instagram.com"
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
        || is_meta_auth_host(&lower)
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
    if !is_http_scheme(&parsed) {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    is_meta_infra_host(host)
}

pub fn is_meta_download_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !is_http_scheme(&parsed) {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower_host = host.to_ascii_lowercase();
    if lower_host == "lookaside.fbsbx.com"
        || lower_host == "cdn.fbsbx.com"
        || lower_host.ends_with(".cdn.fbsbx.com")
    {
        return true;
    }
    if lower_host == "fbcdn.net" || lower_host.ends_with(".fbcdn.net") {
        let lower_path = parsed.path().to_ascii_lowercase();
        if lower_path.contains("/rsrc.php") {
            return false;
        }
        if parsed.query_pairs().any(|(k, v)| k == "dl" && v == "1") {
            return true;
        }
        return lower_path.contains("/v/") && !lower_host.starts_with("static.");
    }
    false
}

pub fn is_chat_page_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !is_http_scheme(&parsed) {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    is_trusted_meta_host(host) && path_matches_any(parsed.path(), CHAT_PREFIXES)
}

pub fn is_allowed_in_app_url(raw: &str) -> bool {
    if raw == "about:blank" || raw == "about:srcdoc" || raw.starts_with("blob:") {
        return true;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !is_http_scheme(&parsed) {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if !is_trusted_meta_host(host) {
        return false;
    }
    if is_meta_auth_host(host) {
        return true;
    }
    path_matches_any(parsed.path(), ALLOWED_PREFIXES)
}

pub fn is_facebook_home_redirect(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !is_http_scheme(&parsed) {
        return false;
    }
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
    if !is_http_scheme(&parsed) {
        return false;
    }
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
    if !is_http_scheme(&parsed) {
        return false;
    }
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
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    if let Some(host) = parsed.host_str() {
        if is_trusted_meta_host(host) {
            return None;
        }
    }
    Some(parsed.to_string())
}

// --- Zalo URL guards ---

pub fn is_trusted_zalo_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "zalo.me"
        || lower.ends_with(".zalo.me")
        || lower == "zaloapp.com"
        || lower.ends_with(".zaloapp.com")
        || lower == "zalo.cloud"
        || lower.ends_with(".zalo.cloud")
}

pub fn is_zalo_infra_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "zadn.vn"
        || lower.ends_with(".zadn.vn")
        || lower == "zdn.vn"
        || lower.ends_with(".zdn.vn")
}

pub fn is_zalo_infra_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !is_http_scheme(&parsed) {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    is_zalo_infra_host(host)
}

pub fn is_allowed_zalo_in_app_url(raw: &str) -> bool {
    if raw == "about:blank" || raw == "about:srcdoc" || raw.starts_with("blob:") {
        return true;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !is_http_scheme(&parsed) {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    is_trusted_zalo_host(host) || is_zalo_infra_host(host)
}

pub fn is_zalo_call_popup_url(raw: &str) -> bool {
    if raw == "about:blank" {
        return true;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !is_http_scheme(&parsed) {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if !is_trusted_zalo_host(host) {
        return false;
    }
    let lower_host = host.to_ascii_lowercase();
    let lower_path = parsed.path().to_ascii_lowercase();
    lower_host.starts_with("call.")
        || lower_path.contains("/call")
        || lower_path.contains("/groupcall")
        || lower_path.contains("/videocall")
}

pub fn is_zalo_download_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if !is_http_scheme(&parsed) {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower_host = host.to_ascii_lowercase();
    if is_zalo_infra_host(&lower_host) || lower_host.ends_with(".zalo.cloud") {
        let lower_path = parsed.path().to_ascii_lowercase();
        if lower_host.starts_with("stc-")
            || lower_host.starts_with("static")
            || lower_path.ends_with(".js")
            || lower_path.ends_with(".css")
        {
            return false;
        }
        let has_dl_subdomain = lower_host.contains("dl.")
            || lower_host.contains("-dl.")
            || lower_host.contains("-zpc")
            || lower_host.contains("-zpg")
            || lower_host.contains("-zvc")
            || lower_host.contains("file")
            || lower_host.contains("f-zalo");
        let has_dl_hint = lower_path.contains("download")
            || lower_path.contains("attachment")
            || lower_path.contains("/file/")
            || parsed
                .query_pairs()
                .any(|(k, _)| k.eq_ignore_ascii_case("dl") || k.eq_ignore_ascii_case("download"));
        return has_dl_subdomain || has_dl_hint;
    }
    false
}

pub fn safe_external_url_for(service: ServiceId, raw: &str) -> Option<String> {
    match service {
        ServiceId::Messenger => safe_external_url(raw),
        ServiceId::Zalo => {
            if is_zalo_infra_url(raw) || is_zalo_download_url(raw) {
                return None;
            }
            let parsed = Url::parse(raw).ok()?;
            if parsed.scheme() != "http" && parsed.scheme() != "https" {
                return None;
            }
            let host = parsed.host_str()?;
            if host.eq_ignore_ascii_case("id.zalo.me")
                || host.eq_ignore_ascii_case("chat.zalo.me")
                || host.eq_ignore_ascii_case("auth.zalo.me")
            {
                return None;
            }
            Some(parsed.to_string())
        }
    }
}

pub fn is_allowed_in_app_url_for(service: ServiceId, raw: &str) -> bool {
    match service {
        ServiceId::Messenger => is_allowed_in_app_url(raw) || is_meta_infra_url(raw),
        ServiceId::Zalo => is_allowed_zalo_in_app_url(raw),
    }
}

/// Allows `<iframe>` subframes (such as Google reCAPTCHA Enterprise, Meta/Zalo auth,
/// media, and security-challenge embeds) over safe schemes without weakening top-level
/// navigation blocking (Feed, Reels, Watch, Marketplace, Groups, Gaming).
pub fn is_allowed_subframe_url(service: ServiceId, raw: &str) -> bool {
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
    if !is_http_scheme(&parsed) {
        return false;
    }
    if service == ServiceId::Messenger && is_blocked_facebook_nav_url(raw) {
        return false;
    }
    true
}

pub fn is_service_download_url(service: ServiceId, raw: &str) -> bool {
    match service {
        ServiceId::Messenger => is_meta_download_url(raw),
        ServiceId::Zalo => is_zalo_download_url(raw),
    }
}

pub fn is_allowed_download_url(service: ServiceId, raw: &str) -> bool {
    if raw.starts_with("blob:") || raw.starts_with("data:") {
        return true;
    }
    match service {
        ServiceId::Messenger => is_allowed_in_app_url(raw) || is_meta_infra_url(raw),
        ServiceId::Zalo => is_allowed_zalo_in_app_url(raw),
    }
}

pub fn is_service_trusted_origin(service: ServiceId, raw_uri: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_uri) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    match service {
        ServiceId::Messenger => is_trusted_meta_host(host),
        ServiceId::Zalo => is_trusted_zalo_host(host),
    }
}

pub fn is_trusted_page_url(service: ServiceId, raw: &str) -> bool {
    is_service_trusted_origin(service, raw)
}

/// Strict allowlist for remote `https://` image URLs fetched via `WKDownload` into the
/// isolated image preview cache. Blocks plaintext HTTP, non-HTTP schemes, userinfo,
/// redirect shims, and untrusted third-party domains.
pub fn is_allowed_image_preview_url(service: ServiceId, raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if is_redirect_shim_host(host) {
        return false;
    }

    match service {
        ServiceId::Messenger => {
            if host_matches_domain(host, "fbcdn.net") {
                let lower_path = parsed.path().to_ascii_lowercase();
                if lower_path.contains("/rsrc.php") {
                    return false;
                }
                return true;
            }
            if host_matches_domain(host, "facebook.com") {
                let lower_path = parsed.path().to_ascii_lowercase();
                if lower_path == "/l.php"
                    || lower_path.starts_with("/l.php/")
                    || lower_path == "/flx/warn"
                    || lower_path.starts_with("/flx/warn/")
                {
                    return false;
                }
                return true;
            }
            host_matches_domain(host, "fbsbx.com")
        }
        ServiceId::Zalo => {
            host_matches_domain(host, "zadn.vn")
                || host_matches_domain(host, "zdn.vn")
                || host_matches_domain(host, "zalo.cloud")
                || host_matches_domain(host, "zaloapp.com")
                || host_matches_domain(host, "zalo.me")
        }
    }
}

fn truncate_utf8_bytes(raw: &str, max_bytes: usize) -> &str {
    if raw.len() <= max_bytes {
        return raw;
    }
    let mut end = max_bytes;
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    &raw[..end]
}

/// Sanitizes an untrusted `suggestedFilename` from WKWebView and anchors it safely
/// inside `downloads_dir` with `(1)`, `(2)` collision avoidance, macOS `:` replacement,
/// APFS 255-byte UTF-8 clamping, and in-flight concurrent download reservation avoidance.
pub fn sanitize_download_path_with_reserved(
    downloads_dir: &Path,
    raw_suggested_name: &str,
    reserved: &HashSet<PathBuf>,
) -> PathBuf {
    let last_segment = raw_suggested_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();

    let cleaned: String = last_segment
        .chars()
        .filter(|c| !c.is_control() && *c != '/' && *c != '\\' && *c != '\0')
        .map(|c| if c == ':' { '-' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');

    let raw_safe = if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "download".to_string()
    } else {
        trimmed.to_string()
    };

    let (raw_stem, raw_ext) = match raw_safe.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() && e.len() <= 24 => {
            (s.to_string(), format!(".{e}"))
        }
        _ => (raw_safe, String::new()),
    };

    // Keep total filename comfortably under APFS's 255-byte UTF-8 limit even with " (10000)" suffix.
    let max_stem_bytes = 220usize.saturating_sub(raw_ext.len());
    let clamped_stem = truncate_utf8_bytes(&raw_stem, max_stem_bytes).trim();
    let stem = if clamped_stem.is_empty() {
        "download".to_string()
    } else {
        clamped_stem.to_string()
    };
    let ext = raw_ext;
    let safe_name = format!("{stem}{ext}");

    let mut candidate = downloads_dir.join(&safe_name);
    if !candidate.starts_with(downloads_dir) {
        candidate = downloads_dir.join("download");
    }

    if !candidate.exists() && !reserved.contains(&candidate) {
        return candidate;
    }

    let mut counter: u32 = 1;
    loop {
        let numbered = downloads_dir.join(format!("{stem} ({counter}){ext}"));
        if (!numbered.exists() && !reserved.contains(&numbered)) || counter >= 10_000 {
            return numbered;
        }
        counter += 1;
    }
}

pub fn sanitize_download_path(downloads_dir: &Path, raw_suggested_name: &str) -> PathBuf {
    let empty = HashSet::new();
    sanitize_download_path_with_reserved(downloads_dir, raw_suggested_name, &empty)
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
            "https://www.facebook.com/messages/",
            "https://www.facebook.com/messages/t/12345",
            "https://www.facebook.com/e2ee/t/999",
            "https://www.facebook.com/login/",
            "https://www.facebook.com/login.php?next=https%3A%2F%2Fwww.facebook.com%2Fmessages%2F",
            "https://www.facebook.com/two_step_verification/",
            "https://www.facebook.com/auth_platform/afad/",
            "https://www.facebook.com/checkpoint/",
            "https://www.facebook.com/login_alerts/",
            "https://www.facebook.com/x/oauth/status",
            "https://www.facebook.com/messenger_e2ee/pin/",
            "https://www.facebook.com/groupcall/123",
            "https://accountscenter.facebook.com/",
            "https://auth.meta.com/login/",
            "https://accountscenter.meta.com/profiles/",
        ];
        for url in allowed {
            assert!(is_allowed_in_app_url(url), "expected allowed: {url}");
        }
        assert!(is_allowed_subframe_url(
            ServiceId::Messenger,
            "https://www.facebook.com/common/referer_frame.php"
        ));
        assert!(is_allowed_subframe_url(
            ServiceId::Messenger,
            "https://www.google.com/recaptcha/enterprise/anchor?k=abc"
        ));
        assert!(is_allowed_subframe_url(
            ServiceId::Messenger,
            "https://www.recaptcha.net/recaptcha/enterprise/bframe?k=abc"
        ));
        assert!(is_allowed_subframe_url(
            ServiceId::Zalo,
            "https://www.google.com/recaptcha/api2/anchor?k=abc"
        ));
        assert!(!is_allowed_subframe_url(
            ServiceId::Messenger,
            "https://www.facebook.com/watch"
        ));
        assert!(!is_allowed_subframe_url(
            ServiceId::Messenger,
            "file:///etc/passwd"
        ));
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
    fn handles_meta_infra_and_download_domains() {
        let infra = [
            "https://www.fbsbx.com/desktop_login_iframe",
            "https://lookaside.fbsbx.com/file/123",
            "https://cdn.fbsbx.com/v/t59.2708-21/report.pdf",
            "https://static.xx.fbcdn.net/rsrc.php/abc",
            "https://connect.facebook.net/en_US/sdk.js",
        ];
        for url in infra {
            assert!(is_meta_infra_url(url), "expected infra url: {url}");
            assert_eq!(
                safe_external_url(url),
                None,
                "must never open infra externally: {url}"
            );
        }

        // Login iframe on www.fbsbx.com must NOT trigger download
        assert!(!is_meta_download_url(
            "https://www.fbsbx.com/desktop_login_iframe"
        ));
        assert!(!is_meta_download_url(
            "https://static.xx.fbcdn.net/rsrc.php/abc"
        ));
        // Real attachment hosts DO trigger internal authenticated download
        assert!(is_meta_download_url("https://lookaside.fbsbx.com/file/123"));
        assert!(is_meta_download_url(
            "https://cdn.fbsbx.com/v/t59.2708-21/report.pdf"
        ));
        assert!(is_meta_download_url(
            "https://scontent.fsgn5-2.fna.fbcdn.net/v/t1.15752-9/photo.jpg?dl=1"
        ));
        assert!(is_allowed_download_url(
            ServiceId::Messenger,
            "blob:https://www.facebook.com/e2ee-file-uuid"
        ));
    }

    #[test]
    fn handles_zalo_urls_and_external_links() {
        assert!(is_allowed_zalo_in_app_url("https://chat.zalo.me/"));
        assert!(is_allowed_zalo_in_app_url("https://id.zalo.me/account/login"));
        assert!(is_allowed_zalo_in_app_url("https://s120-ava-talk.zadn.vn/a.jpg"));
        assert!(is_allowed_zalo_in_app_url("blob:https://chat.zalo.me/abc"));
        assert!(!is_allowed_zalo_in_app_url("https://example.com/docs"));

        assert!(is_zalo_download_url(
            "https://f-dl.zdn.vn/123456/baocao.pdf"
        ));
        assert!(is_zalo_download_url(
            "https://files.zadn.vn/file/report.xlsx"
        ));
        assert!(is_zalo_download_url(
            "https://b-f10-zpc.zdn.vn/123456/hopdong.pdf"
        ));
        assert!(is_zalo_download_url(
            "https://f1-zpcloud.zdn.vn/123456/hoadon.pdf"
        ));
        assert!(is_zalo_download_url(
            "https://f48-zpg-r.zdn.vn/123456/photo.jpg"
        ));
        assert!(is_zalo_download_url(
            "https://v1-zvc-r.zdn.vn/123456/clip.mp4"
        ));
        assert!(!is_allowed_zalo_in_app_url("data:text/html,<script>alert(1)</script>"));
        assert!(is_allowed_download_url(
            ServiceId::Zalo,
            "data:image/png;base64,iVBORw0KGgo="
        ));
        assert!(!is_zalo_download_url(
            "https://stc-chat.zdn.vn/assets/app.js"
        ));
        assert!(!is_zalo_download_url("https://chat.zalo.me/"));

        assert_eq!(
            safe_external_url_for(ServiceId::Zalo, "https://example.com/docs"),
            Some("https://example.com/docs".to_string())
        );
        assert_eq!(
            safe_external_url_for(ServiceId::Zalo, "https://id.zalo.me/account"),
            None
        );
        assert_eq!(
            safe_external_url_for(ServiceId::Zalo, "https://f-dl.zdn.vn/file/a.pdf"),
            None
        );
        assert_eq!(
            safe_external_url_for(ServiceId::Zalo, "javascript:alert(1)"),
            None
        );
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

        assert!(is_zalo_call_popup_url("https://call.zalo.me/room/123"));
        assert!(!is_zalo_call_popup_url("https://example.com/call"));
    }

    #[test]
    fn unwraps_redirect_shim_safely() {
        let wrapped = "https://l.facebook.com/l.php?u=https%3A%2F%2Fexample.com%2Fdocs&h=abc";
        assert_eq!(unwrap_external_url(wrapped), "https://example.com/docs");
        assert_eq!(
            safe_external_url(wrapped),
            Some("https://example.com/docs".to_string())
        );

        let blocked_wrapped =
            "https://lm.facebook.com/l.php?u=https%3A%2F%2Fwww.facebook.com%2Fwatch";
        assert_eq!(safe_external_url(blocked_wrapped), None);

        let infra_wrapped = "https://l.facebook.com/l.php?u=https%3A%2F%2Fwww.fbsbx.com%2Ffoo";
        assert_eq!(safe_external_url(infra_wrapped), None);

        assert_eq!(safe_external_url("javascript:alert(1)"), None);
        assert_eq!(
            safe_external_url("https://www.facebook.com/messages/t/12345"),
            None
        );
        assert_eq!(
            safe_external_url("https://www.messenger.com/t/12345"),
            None
        );
    }

    #[test]
    fn rejects_non_http_schemes_in_guards_and_origins() {
        assert!(!is_allowed_in_app_url("data:text/html,<h1>Fake Login</h1>"));
        assert!(is_allowed_download_url(
            ServiceId::Messenger,
            "data:text/plain;base64,SGVsbG8="
        ));
        assert!(!is_allowed_in_app_url("file://www.facebook.com/messages/x"));
        assert!(!is_allowed_in_app_url("smb://www.facebook.com/messages/x"));
        assert!(!is_meta_infra_url("file://www.fbsbx.com/x"));
        assert!(!is_call_popup_url("file://www.facebook.com/groupcall/123"));
        assert!(!is_zalo_call_popup_url("file://call.zalo.me/room/1"));
        assert!(!is_service_trusted_origin(
            ServiceId::Messenger,
            "http://www.facebook.com/messages/"
        ));
        assert!(!is_service_trusted_origin(
            ServiceId::Zalo,
            "http://chat.zalo.me/"
        ));
        assert!(!is_service_trusted_origin(
            ServiceId::Messenger,
            "file://www.facebook.com/messages/"
        ));
        assert!(!is_service_trusted_origin(
            ServiceId::Zalo,
            "smb://chat.zalo.me/"
        ));
        assert!(!is_allowed_download_url(
            ServiceId::Messenger,
            "file://www.facebook.com/messages/secret"
        ));
    }

    #[test]
    fn sanitizes_download_paths_and_avoids_collisions() {
        let tmp = std::env::temp_dir().join(format!("chathub-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let p1 = sanitize_download_path(&tmp, "../../etc/passwd");
        assert_eq!(p1, tmp.join("passwd"));
        assert!(p1.starts_with(&tmp));

        let p2 = sanitize_download_path(&tmp, "/absolute/path/report.2026.pdf");
        assert_eq!(p2, tmp.join("report.2026.pdf"));
        std::fs::write(&p2, b"test").unwrap();

        let p3 = sanitize_download_path(&tmp, "report.2026.pdf");
        assert_eq!(p3, tmp.join("report.2026 (1).pdf"));

        let p4 = sanitize_download_path(&tmp, "..");
        assert_eq!(p4, tmp.join("download"));

        let p5 = sanitize_download_path(&tmp, "evil\\..\\secret.txt\0");
        assert_eq!(p5, tmp.join("secret.txt"));

        // macOS ':' replacement
        let p6 = sanitize_download_path(&tmp, "anh_23:59:01.jpg");
        assert_eq!(p6, tmp.join("anh_23-59-01.jpg"));

        // Long Vietnamese UTF-8 filename stays under APFS 255-byte limit cleanly
        let long_vi = format!("{}.pdf", "Hồ_sơ_kế_toán_".repeat(20));
        let p7 = sanitize_download_path(&tmp, &long_vi);
        let p7_name = p7.file_name().unwrap().to_str().unwrap();
        assert!(p7_name.ends_with(".pdf"));
        assert!(p7_name.len() <= 230);

        // Concurrent reservation avoids duplicate path before first file hits disk
        let mut reserved = HashSet::new();
        let r1 = sanitize_download_path_with_reserved(&tmp, "photo.jpg", &reserved);
        assert_eq!(r1, tmp.join("photo.jpg"));
        reserved.insert(r1);
        let r2 = sanitize_download_path_with_reserved(&tmp, "photo.jpg", &reserved);
        assert_eq!(r2, tmp.join("photo (1).jpg"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn allows_e2ee_backup_and_settings_urls_while_blocking_non_chat_facebook() {
        let e2ee_settings_urls = [
            "https://www.facebook.com/settings",
            "https://www.facebook.com/settings/privacy/encrypted_backups/",
            "https://www.facebook.com/encrypted_backups/restore/",
            "https://www.facebook.com/secure_storage/pin/",
        ];
        for url in e2ee_settings_urls {
            assert!(is_allowed_in_app_url(url), "expected in-app allowed: {url}");
            assert!(
                is_allowed_subframe_url(ServiceId::Messenger, url),
                "expected subframe allowed: {url}"
            );
            assert!(
                !is_chat_page_url(url),
                "settings/backup page must not be classified as chat page: {url}"
            );
        }

        let still_blocked = [
            "https://www.facebook.com/",
            "https://www.facebook.com/home.php",
            "https://www.facebook.com/watch",
            "https://www.facebook.com/reel/123",
            "https://www.facebook.com/marketplace",
            "https://www.facebook.com/groups/feed/",
            "https://www.facebook.com/gaming",
        ];
        for url in still_blocked {
            assert!(!is_allowed_in_app_url(url), "expected in-app blocked: {url}");
            assert!(
                !is_allowed_subframe_url(ServiceId::Messenger, url),
                "expected subframe blocked: {url}"
            );
        }
    }

    #[test]
    fn enforces_strict_image_preview_url_allowlist() {
        let messenger_ok = [
            "https://scontent.fsgn5-2.fna.fbcdn.net/v/t1.15752-9/photo.jpg?oh=abc&oe=123",
            "https://external.fsgn5-1.fna.fbcdn.net/emg1/v/t13/pic.png",
            "https://cdn.fbsbx.com/v/t59.2708-21/image.png",
            "https://lookaside.fbsbx.com/messenger_media/?attachment_id=999",
            "https://www.facebook.com/messenger_media/?attachment_id=999",
        ];
        for url in messenger_ok {
            assert!(
                is_allowed_image_preview_url(ServiceId::Messenger, url),
                "expected messenger image allowed: {url}"
            );
            assert!(
                !is_allowed_image_preview_url(ServiceId::Zalo, url),
                "expected cross-service messenger image blocked for zalo: {url}"
            );
        }

        let zalo_ok = [
            "https://f48-zpg-r.zdn.vn/123456/photo.jpg",
            "https://s120-ava-talk.zadn.vn/media/pic.webp",
            "https://f1-zpcloud.zdn.vn/123456/img.png",
            "https://media.zalo.cloud/file/pic.jpg",
            "https://chat.zalo.me/img/pic.png",
            "https://dl.zaloapp.com/img/pic.jpg",
        ];
        for url in zalo_ok {
            assert!(
                is_allowed_image_preview_url(ServiceId::Zalo, url),
                "expected zalo image allowed: {url}"
            );
            assert!(
                !is_allowed_image_preview_url(ServiceId::Messenger, url),
                "expected cross-service zalo image blocked for messenger: {url}"
            );
        }

        let blocked_all = [
            "http://scontent.fsgn5-2.fna.fbcdn.net/v/photo.jpg",
            "http://f48-zpg-r.zdn.vn/photo.jpg",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:image/png;base64,iVBORw0KGgo=",
            "blob:https://www.facebook.com/1234",
            "https://l.facebook.com/l.php?u=https%3A%2F%2Fevil.com%2Fa.jpg",
            "https://lm.facebook.com/l.php?u=https%3A%2F%2Fevil.com%2Fa.jpg",
            "https://fbcdn.net.evil.com/photo.jpg",
            "https://evilfbcdn.net/photo.jpg",
            "https://zdn.vn.evil.com/photo.jpg",
            "https://myzalo.me/photo.jpg",
            "https://user:pass@scontent.fbcdn.net/photo.jpg",
            "https://user@f48-zpg-r.zdn.vn/photo.jpg",
            "https://static.xx.fbcdn.net/rsrc.php/v3/ab/r/script.js",
            "https://www.facebook.com/l.php?u=https%3A%2F%2Fevil.com%2Fa.jpg",
            "https://www.facebook.com/flx/warn/?u=https%3A%2F%2Fevil.com%2Fa.jpg",
            "https://example.com/photo.jpg",
        ];
        for url in blocked_all {
            assert!(
                !is_allowed_image_preview_url(ServiceId::Messenger, url),
                "expected blocked for messenger: {url}"
            );
            assert!(
                !is_allowed_image_preview_url(ServiceId::Zalo, url),
                "expected blocked for zalo: {url}"
            );
        }
    }
}
