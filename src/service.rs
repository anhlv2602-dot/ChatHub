use serde::{Deserialize, Serialize};

pub const MESSENGER_URL: &str = "https://www.facebook.com/messages/";
pub const ZALO_URL: &str = "https://chat.zalo.me/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ServiceId {
    #[default]
    Messenger,
    Zalo,
}

impl ServiceId {
    pub fn as_str(self) -> &'static str {
        match self {
            ServiceId::Messenger => "messenger",
            ServiceId::Zalo => "zalo",
        }
    }

    pub fn from_str_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "messenger" => Some(ServiceId::Messenger),
            "zalo" => Some(ServiceId::Zalo),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ServiceId::Messenger => "Messenger",
            ServiceId::Zalo => "Zalo",
        }
    }

    pub fn home_url(self) -> &'static str {
        match self {
            ServiceId::Messenger => MESSENGER_URL,
            ServiceId::Zalo => ZALO_URL,
        }
    }

    /// Stable 16-byte UUID for isolated macOS 14+ WKWebsiteDataStore persistence.
    pub fn data_store_identifier(self) -> [u8; 16] {
        match self {
            ServiceId::Messenger => [
                0x43, 0x68, 0x61, 0x74, 0x48, 0x75, 0x62, 0x2d, 0x4d, 0x65, 0x73, 0x73, 0x00, 0x00,
                0x00, 0x01,
            ],
            ServiceId::Zalo => [
                0x43, 0x68, 0x61, 0x74, 0x48, 0x75, 0x62, 0x2d, 0x5a, 0x61, 0x6c, 0x6f, 0x00, 0x00,
                0x00, 0x02,
            ],
        }
    }

    /// Fallback domain matching used on macOS 13 where isolated WKWebsiteDataStore is unavailable.
    pub fn matches_data_record_domain(self, domain: &str) -> bool {
        let lower = domain.trim().to_ascii_lowercase();
        match self {
            ServiceId::Messenger => {
                lower == "facebook.com"
                    || lower.ends_with(".facebook.com")
                    || lower == "messenger.com"
                    || lower.ends_with(".messenger.com")
                    || lower == "meta.com"
                    || lower.ends_with(".meta.com")
                    || lower == "accountscenter.instagram.com"
                    || lower == "fbsbx.com"
                    || lower.ends_with(".fbsbx.com")
                    || lower == "fbcdn.net"
                    || lower.ends_with(".fbcdn.net")
                    || lower == "facebook.net"
                    || lower.ends_with(".facebook.net")
            }
            ServiceId::Zalo => {
                lower == "zalo.me"
                    || lower.ends_with(".zalo.me")
                    || lower == "zaloapp.com"
                    || lower.ends_with(".zaloapp.com")
                    || lower == "zalo.cloud"
                    || lower.ends_with(".zalo.cloud")
                    || lower == "zadn.vn"
                    || lower.ends_with(".zadn.vn")
                    || lower == "zdn.vn"
                    || lower.ends_with(".zdn.vn")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ServiceId;

    #[test]
    fn parses_service_ids() {
        assert_eq!(ServiceId::from_str_id("messenger"), Some(ServiceId::Messenger));
        assert_eq!(ServiceId::from_str_id("ZALO"), Some(ServiceId::Zalo));
        assert_eq!(ServiceId::from_str_id("unknown"), None);
    }

    #[test]
    fn data_stores_are_distinct() {
        assert_ne!(
            ServiceId::Messenger.data_store_identifier(),
            ServiceId::Zalo.data_store_identifier()
        );
    }

    #[test]
    fn domain_records_do_not_overlap() {
        assert!(ServiceId::Messenger.matches_data_record_domain("facebook.com"));
        assert!(ServiceId::Messenger.matches_data_record_domain("auth.meta.com"));
        assert!(ServiceId::Messenger.matches_data_record_domain("accountscenter.instagram.com"));
        assert!(!ServiceId::Messenger.matches_data_record_domain("chat.zalo.me"));
        assert!(ServiceId::Zalo.matches_data_record_domain("chat.zalo.me"));
        assert!(ServiceId::Zalo.matches_data_record_domain("id.zalo.me"));
        assert!(!ServiceId::Zalo.matches_data_record_domain("www.facebook.com"));
        assert!(!ServiceId::Zalo.matches_data_record_domain("auth.meta.com"));
    }
}
