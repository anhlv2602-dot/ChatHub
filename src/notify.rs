use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::service::ServiceId;
use crate::unified::clamp_text;

pub const MAX_TITLE_CHARS: usize = 100;
pub const MAX_BODY_CHARS: usize = 240;
pub const MAX_THREAD_ID_CHARS: usize = 160;
pub const DEDUP_TTL: Duration = Duration::from_secs(8);
pub const CROSS_SOURCE_COOLDOWN: Duration = Duration::from_millis(1200);
pub const BURST_WINDOW: Duration = Duration::from_secs(3);
pub const BURST_THRESHOLD: usize = 4;
pub const WAKE_GRACE: Duration = Duration::from_secs(4);
pub const STARTUP_GRACE: Duration = Duration::from_secs(3);
pub const SUMMARY_COOLDOWN: Duration = Duration::from_millis(1500);
pub const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(10);
pub const RATE_LIMIT_MAX: usize = 12;
pub const MAX_DEDUP_ENTRIES: usize = 256;
const MAX_RECENT_WEB_EMITS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationSource {
    Web,
    Dom,
}

impl NotificationSource {
    pub fn from_str_opt(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("dom") => NotificationSource::Dom,
            _ => NotificationSource::Web,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingNotification {
    pub service: ServiceId,
    pub source: NotificationSource,
    pub title: String,
    pub body: String,
    pub thread_id: Option<String>,
    pub tag: Option<String>,
    pub active_thread_id: Option<String>,
    pub active_thread_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationDispatch {
    pub identifier: String,
    pub service: ServiceId,
    pub title: String,
    pub subtitle: Option<String>,
    pub body: String,
    pub thread_id: Option<String>,
    pub is_summary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuppressReason {
    Disabled,
    EmptyPayload,
    ViewingActiveConversation,
    Duplicate,
    RateLimited,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationDecision {
    Emit(NotificationDispatch),
    Suppress(SuppressReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationClickTarget {
    pub service: ServiceId,
    pub thread_id: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum DedupKey {
    TitleBody(ServiceId, String, String),
    ThreadBody(ServiceId, String, String),
}

#[derive(Debug, Clone)]
struct RecentWebEmit {
    service: ServiceId,
    norm_title: String,
    norm_thread_id: Option<String>,
    emitted_at: Instant,
}

#[derive(Debug, Default)]
struct ServiceNotifyState {
    emit_timestamps: VecDeque<Instant>,
    burst_timestamps: VecDeque<Instant>,
    loaded_at: Option<Instant>,
    grace_epoch_at: Option<Instant>,
    grace_count: usize,
    last_summary_at: Option<Instant>,
}

pub struct NotificationCoordinator {
    enabled: bool,
    next_seq: u64,
    last_wake_at: Option<Instant>,
    messenger: ServiceNotifyState,
    zalo: ServiceNotifyState,
    dedup: HashMap<DedupKey, Instant>,
    recent_web_emits: VecDeque<RecentWebEmit>,
}

impl NotificationCoordinator {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            next_seq: 0,
            last_wake_at: None,
            messenger: ServiceNotifyState::default(),
            zalo: ServiceNotifyState::default(),
            dedup: HashMap::new(),
            recent_web_emits: VecDeque::new(),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    #[allow(dead_code)]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn mark_system_wake(&mut self) {
        self.mark_system_wake_at(Instant::now());
    }

    pub fn mark_system_wake_at(&mut self, now: Instant) {
        self.last_wake_at = Some(now);
    }

    pub fn mark_service_loaded(&mut self, service: ServiceId) {
        self.mark_service_loaded_at(service, Instant::now());
    }

    pub fn mark_service_loaded_at(&mut self, service: ServiceId, now: Instant) {
        self.service_state_mut(service).loaded_at = Some(now);
    }

    pub fn evaluate(
        &mut self,
        incoming: IncomingNotification,
        active_service: ServiceId,
        window_visible: bool,
        window_focused: bool,
    ) -> NotificationDecision {
        self.evaluate_at(
            incoming,
            active_service,
            window_visible,
            window_focused,
            Instant::now(),
        )
    }

    pub fn evaluate_at(
        &mut self,
        incoming: IncomingNotification,
        active_service: ServiceId,
        window_visible: bool,
        window_focused: bool,
        now: Instant,
    ) -> NotificationDecision {
        if !self.enabled {
            return NotificationDecision::Suppress(SuppressReason::Disabled);
        }

        let service = incoming.service;
        let source = incoming.source;
        let _tag = incoming
            .tag
            .as_deref()
            .map(|s| clamp_text(s, MAX_THREAD_ID_CHARS))
            .filter(|s| !s.is_empty());

        let raw_title = clamp_text(&incoming.title, MAX_TITLE_CHARS);
        let body = clamp_text(&incoming.body, MAX_BODY_CHARS);
        let thread_id = incoming
            .thread_id
            .as_deref()
            .map(|s| clamp_text(s, MAX_THREAD_ID_CHARS))
            .filter(|s| !s.is_empty());
        let active_thread_id = incoming
            .active_thread_id
            .as_deref()
            .map(|s| clamp_text(s, MAX_THREAD_ID_CHARS))
            .filter(|s| !s.is_empty());
        let active_thread_title = incoming
            .active_thread_title
            .as_deref()
            .map(|s| clamp_text(s, MAX_TITLE_CHARS))
            .filter(|s| !s.is_empty());

        if (raw_title.is_empty() && body.is_empty())
            || (source == NotificationSource::Dom && raw_title.is_empty())
        {
            return NotificationDecision::Suppress(SuppressReason::EmptyPayload);
        }

        let title = if raw_title.is_empty() {
            service.display_name().to_string()
        } else {
            raw_title
        };

        let norm_title = norm_key(&title);
        let norm_tid = thread_id
            .as_deref()
            .map(|id| normalize_thread_id(service, id))
            .filter(|s| !s.is_empty());

        // Suppress only when user is actively viewing the exact same conversation in a visible, focused window.
        if window_visible && window_focused && active_service == service {
            let comparable_ids = match (thread_id.as_deref(), active_thread_id.as_deref()) {
                (Some(tid), Some(active_tid)) => {
                    tid.starts_with("title:") == active_tid.starts_with("title:")
                }
                _ => false,
            };

            let viewing_same_conversation = if comparable_ids {
                match (norm_tid.as_deref(), active_thread_id.as_deref()) {
                    (Some(nt), Some(active_tid)) => {
                        let na = normalize_thread_id(service, active_tid);
                        !na.is_empty() && nt == na
                    }
                    _ => false,
                }
            } else {
                let matches_active_title = active_thread_title.as_deref().is_some_and(|at| {
                    let na = norm_key(at);
                    !na.is_empty() && norm_title == na
                });
                let is_generic_service_title = norm_title == service.as_str()
                    || norm_title == service.display_name().to_lowercase();
                matches_active_title || is_generic_service_title
            };

            if viewing_same_conversation {
                return NotificationDecision::Suppress(SuppressReason::ViewingActiveConversation);
            }
        }

        // Layer 1 + Layer 2 deduplication (8s TTL) + cross-source cooldown (1200ms).
        self.prune_dedup_state(now);

        let norm_body = norm_dedup_body(&title, &body);
        let title_key = DedupKey::TitleBody(service, norm_title.clone(), norm_body.clone());
        let thread_key = norm_tid
            .as_ref()
            .map(|tid| DedupKey::ThreadBody(service, tid.clone(), norm_body.clone()));

        if self.dedup.contains_key(&title_key)
            || thread_key
                .as_ref()
                .is_some_and(|k| self.dedup.contains_key(k))
        {
            return NotificationDecision::Suppress(SuppressReason::Duplicate);
        }

        if source == NotificationSource::Dom {
            let blocked_by_recent_web = self.recent_web_emits.iter().any(|entry| {
                if entry.service != service
                    || now.saturating_duration_since(entry.emitted_at) > CROSS_SOURCE_COOLDOWN
                {
                    return false;
                }
                let same_thread = match (&entry.norm_thread_id, &norm_tid) {
                    (Some(a), Some(b)) => a == b,
                    _ => false,
                };
                same_thread || (!norm_title.is_empty() && entry.norm_title == norm_title)
            });
            if blocked_by_recent_web {
                return NotificationDecision::Suppress(SuppressReason::Duplicate);
            }
        }

        // Hard rate limit + wake/startup grace + burst coalescing.
        let wake_at = self.last_wake_at;
        let svc_state = self.service_state_mut(service);

        while svc_state
            .emit_timestamps
            .front()
            .is_some_and(|ts| now.saturating_duration_since(*ts) >= RATE_LIMIT_WINDOW)
        {
            svc_state.emit_timestamps.pop_front();
        }
        if svc_state.emit_timestamps.len() >= RATE_LIMIT_MAX {
            return NotificationDecision::Suppress(SuppressReason::RateLimited);
        }

        let active_wake = wake_at.filter(|w| now.saturating_duration_since(*w) < WAKE_GRACE);
        let active_startup = svc_state
            .loaded_at
            .filter(|l| now.saturating_duration_since(*l) < STARTUP_GRACE);
        let grace_epoch = match (active_wake, active_startup) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        while svc_state
            .burst_timestamps
            .front()
            .is_some_and(|ts| now.saturating_duration_since(*ts) >= BURST_WINDOW)
        {
            svc_state.burst_timestamps.pop_front();
        }

        let summary_count: Option<usize> = if let Some(epoch) = grace_epoch {
            if svc_state.grace_epoch_at != Some(epoch) {
                svc_state.grace_epoch_at = Some(epoch);
                svc_state.grace_count = 0;
            }
            svc_state.grace_count = svc_state.grace_count.saturating_add(1);
            if svc_state.grace_count >= 2 {
                Some(svc_state.grace_count)
            } else {
                svc_state.burst_timestamps.push_back(now);
                None
            }
        } else {
            svc_state.grace_epoch_at = None;
            svc_state.grace_count = 0;
            let recent_burst_emits = svc_state
                .emit_timestamps
                .iter()
                .filter(|ts| now.saturating_duration_since(**ts) < BURST_WINDOW)
                .count();
            svc_state.burst_timestamps.push_back(now);
            if recent_burst_emits >= BURST_THRESHOLD - 1 {
                Some(svc_state.burst_timestamps.len().max(BURST_THRESHOLD))
            } else {
                None
            }
        };

        let dispatch = if let Some(count) = summary_count {
            if svc_state
                .last_summary_at
                .is_some_and(|ts| now.saturating_duration_since(ts) < SUMMARY_COOLDOWN)
            {
                // This message was already absorbed into the summary count; record dedup so a
                // duplicate Layer 2 DOM event for the same message cannot double-count it.
                self.record_dedup_and_web_emit(
                    service,
                    source,
                    title_key,
                    thread_key,
                    norm_title,
                    norm_tid,
                    now,
                );
                return NotificationDecision::Suppress(SuppressReason::RateLimited);
            }
            svc_state.last_summary_at = Some(now);
            svc_state.emit_timestamps.push_back(now);
            NotificationDispatch {
                identifier: format!("chathub-summary-{}", service.as_str()),
                service,
                title: service.display_name().to_string(),
                subtitle: None,
                body: format!("Bạn có {count} tin nhắn mới"),
                thread_id: None,
                is_summary: true,
            }
        } else {
            svc_state.emit_timestamps.push_back(now);
            self.next_seq = self.next_seq.wrapping_add(1);
            let seq = self.next_seq;
            let subtitle = if title.eq_ignore_ascii_case(service.display_name()) {
                None
            } else {
                Some(service.display_name().to_string())
            };
            let final_body = if body.is_empty() {
                "Tin nhắn mới".to_string()
            } else {
                body
            };
            NotificationDispatch {
                identifier: format!("chathub-{}-{}", service.as_str(), seq),
                service,
                title,
                subtitle,
                body: final_body,
                thread_id,
                is_summary: false,
            }
        };

        self.record_dedup_and_web_emit(
            service,
            source,
            title_key,
            thread_key,
            norm_title,
            norm_tid,
            now,
        );

        NotificationDecision::Emit(dispatch)
    }

    #[allow(clippy::too_many_arguments)]
    fn record_dedup_and_web_emit(
        &mut self,
        service: ServiceId,
        source: NotificationSource,
        title_key: DedupKey,
        thread_key: Option<DedupKey>,
        norm_title: String,
        norm_tid: Option<String>,
        now: Instant,
    ) {
        self.record_dedup(title_key, now);
        if let Some(tk) = thread_key {
            self.record_dedup(tk, now);
        }
        if source == NotificationSource::Web {
            while self.recent_web_emits.len() >= MAX_RECENT_WEB_EMITS {
                self.recent_web_emits.pop_front();
            }
            self.recent_web_emits.push_back(RecentWebEmit {
                service,
                norm_title,
                norm_thread_id: norm_tid,
                emitted_at: now,
            });
        }
    }

    fn service_state_mut(&mut self, service: ServiceId) -> &mut ServiceNotifyState {
        match service {
            ServiceId::Messenger => &mut self.messenger,
            ServiceId::Zalo => &mut self.zalo,
        }
    }

    fn prune_dedup_state(&mut self, now: Instant) {
        self.dedup
            .retain(|_, ts| now.saturating_duration_since(*ts) <= DEDUP_TTL);
        while self
            .recent_web_emits
            .front()
            .is_some_and(|e| now.saturating_duration_since(e.emitted_at) > CROSS_SOURCE_COOLDOWN)
        {
            self.recent_web_emits.pop_front();
        }
    }

    fn record_dedup(&mut self, key: DedupKey, now: Instant) {
        if !self.dedup.contains_key(&key) && self.dedup.len() >= MAX_DEDUP_ENTRIES {
            if let Some(oldest_key) = self
                .dedup
                .iter()
                .min_by_key(|(_, ts)| **ts)
                .map(|(k, _)| k.clone())
            {
                self.dedup.remove(&oldest_key);
            }
        }
        self.dedup.insert(key, now);
    }
}

fn norm_key(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn normalize_thread_id(service: ServiceId, raw: &str) -> String {
    let lower = raw.trim().to_lowercase();
    let trimmed = lower.trim_end_matches('/');
    if service == ServiceId::Zalo {
        for prefix in ["conv-item-", "msg-item-", "friend-item-"] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                if !rest.is_empty() {
                    return rest.to_string();
                }
            }
        }
    }
    trimmed.to_string()
}

fn strip_sender_prefix<'a>(body: &'a str, sender: &str) -> Option<&'a str> {
    if sender.is_empty() {
        return None;
    }
    let rest = body.strip_prefix(sender)?.trim_start();
    let after_colon = rest.strip_prefix(':')?.trim();
    if after_colon.is_empty() {
        None
    } else {
        Some(after_colon)
    }
}

fn norm_dedup_body(title: &str, body: &str) -> String {
    let norm_b = norm_key(body);
    let norm_t = norm_key(title);
    if norm_b.is_empty() || norm_t.is_empty() {
        return norm_b;
    }

    if let Some(stripped) = strip_sender_prefix(&norm_b, &norm_t) {
        return stripped.to_string();
    }
    if let Some(first_token) = norm_t.split_whitespace().next() {
        if let Some(stripped) = strip_sender_prefix(&norm_b, first_token) {
            return stripped.to_string();
        }
    }
    if let Some(last_token) = norm_t.split_whitespace().last() {
        if let Some(stripped) = strip_sender_prefix(&norm_b, last_token) {
            return stripped.to_string();
        }
    }
    norm_b
}

#[cfg(target_os = "macos")]
mod macos {
    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread, DeclaredClass};
    use objc2_foundation::{NSBundle, NSDictionary, NSError, NSObjectProtocol, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    use super::{
        NotificationClickTarget, NotificationDispatch, MAX_THREAD_ID_CHARS, MAX_TITLE_CHARS,
    };
    use crate::service::ServiceId;
    use crate::unified::clamp_text;

    const DISMISS_ACTION_IDENTIFIER: &str = "com.apple.UNNotificationDismissActionIdentifier";

    pub fn has_app_bundle_identifier() -> bool {
        NSBundle::mainBundle()
            .bundleIdentifier()
            .is_some_and(|id| !id.to_string().trim().is_empty())
    }

    fn dict_string(dict: &NSDictionary, key: &str) -> Option<String> {
        let ns_key = NSString::from_str(key);
        let key_obj: &AnyObject = ns_key.as_ref();
        let value = dict.objectForKey(key_obj)?;
        value.downcast_ref::<NSString>().map(|s| s.to_string())
    }

    struct ChatHubNotificationDelegateIvars {
        on_click: Box<dyn Fn(NotificationClickTarget) + Send + Sync + 'static>,
    }

    // SAFETY: `ChatHubNotificationDelegate` inherits from `NSObject`, uses `AnyThread` because
    // `UserNotifications` invokes delegate callbacks on background XPC queues, stores only
    // `Send + Sync` ivars (`Box<dyn Fn(...) + Send + Sync>`), and implements the exact Objective-C
    // selectors required by `UNUserNotificationCenterDelegate`, always invoking completion handlers.
    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = AnyThread]
        #[ivars = ChatHubNotificationDelegateIvars]
        struct ChatHubNotificationDelegate;

        unsafe impl NSObjectProtocol for ChatHubNotificationDelegate {}

        unsafe impl UNUserNotificationCenterDelegate for ChatHubNotificationDelegate {
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present_notification(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                completion_handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                completion_handler.call((
                    UNNotificationPresentationOptions::Banner
                        | UNNotificationPresentationOptions::List
                        | UNNotificationPresentationOptions::Sound,
                ));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive_notification_response(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                completion_handler: &DynBlock<dyn Fn()>,
            ) {
                let action_id = response.actionIdentifier().to_string();
                if action_id != DISMISS_ACTION_IDENTIFIER {
                    let user_info = response.notification().request().content().userInfo();
                    if let Some(service) = dict_string(&user_info, "service")
                        .as_deref()
                        .and_then(ServiceId::from_str_id)
                    {
                        let thread_id = dict_string(&user_info, "thread_id")
                            .map(|s| clamp_text(&s, MAX_THREAD_ID_CHARS))
                            .filter(|s| !s.is_empty());
                        let title = dict_string(&user_info, "title")
                            .map(|s| clamp_text(&s, MAX_TITLE_CHARS))
                            .unwrap_or_default();
                        (self.ivars().on_click)(NotificationClickTarget {
                            service,
                            thread_id,
                            title,
                        });
                    }
                }
                completion_handler.call(());
            }
        }
    );

    impl ChatHubNotificationDelegate {
        fn new<F>(on_click: F) -> Retained<Self>
        where
            F: Fn(NotificationClickTarget) + Send + Sync + 'static,
        {
            let this = Self::alloc().set_ivars(ChatHubNotificationDelegateIvars {
                on_click: Box::new(on_click),
            });
            // SAFETY: `Self` inherits directly from `NSObject`, ivars are initialized via `set_ivars`,
            // and `init` is the designated initializer of `NSObject`.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct NotificationCenterGuard {
        _delegate: Retained<ChatHubNotificationDelegate>,
    }

    impl NotificationCenterGuard {
        pub fn request_authorization(&self) {
            if !has_app_bundle_identifier() {
                return;
            }
            let center = UNUserNotificationCenter::currentNotificationCenter();
            let completion = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
            center.requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert
                    | UNAuthorizationOptions::Sound
                    | UNAuthorizationOptions::Badge,
                &completion,
            );
        }

        pub fn post_notification(&self, dispatch: &NotificationDispatch) {
            if !has_app_bundle_identifier() {
                return;
            }
            let content = UNMutableNotificationContent::new();
            let title = NSString::from_str(&dispatch.title);
            content.setTitle(&title);
            if let Some(ref subtitle) = dispatch.subtitle {
                let ns_subtitle = NSString::from_str(subtitle);
                content.setSubtitle(&ns_subtitle);
            }
            let body = NSString::from_str(&dispatch.body);
            content.setBody(&body);
            let sound = UNNotificationSound::defaultSound();
            content.setSound(Some(&sound));
            if let Some(ref thread_id) = dispatch.thread_id {
                let ns_thread_id = NSString::from_str(thread_id);
                content.setThreadIdentifier(&ns_thread_id);
            }

            let k_service = NSString::from_str("service");
            let k_thread = NSString::from_str("thread_id");
            let k_title = NSString::from_str("title");
            let v_service = NSString::from_str(dispatch.service.as_str());
            let v_thread = NSString::from_str(if dispatch.is_summary {
                ""
            } else {
                dispatch.thread_id.as_deref().unwrap_or("")
            });
            let v_title = NSString::from_str(if dispatch.is_summary {
                ""
            } else {
                &dispatch.title
            });

            let typed_user_info = NSDictionary::<NSString, NSString>::from_slices(
                &[&*k_service, &*k_thread, &*k_title],
                &[&*v_service, &*v_thread, &*v_title],
            );

            // SAFETY: `typed_user_info` holds immutable `NSString` keys and values, which are valid
            // Objective-C property-list `AnyObject`s accepted by `UNMutableNotificationContent::setUserInfo`
            // (which copies the dictionary immediately on assignment).
            unsafe {
                let untyped_user_info: &NSDictionary = typed_user_info.cast_unchecked();
                content.setUserInfo(untyped_user_info);
            }

            let identifier = NSString::from_str(&dispatch.identifier);
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
                &identifier,
                &content,
                None,
            );
            let center = UNUserNotificationCenter::currentNotificationCenter();
            center.addNotificationRequest_withCompletionHandler(&request, None);
        }
    }

    impl Drop for NotificationCenterGuard {
        fn drop(&mut self) {
            if has_app_bundle_identifier() {
                let center = UNUserNotificationCenter::currentNotificationCenter();
                center.setDelegate(None);
            }
        }
    }

    pub fn install_notification_center<F>(on_click: F) -> Option<NotificationCenterGuard>
    where
        F: Fn(NotificationClickTarget) + Send + Sync + 'static,
    {
        if !has_app_bundle_identifier() {
            return None;
        }
        let delegate = ChatHubNotificationDelegate::new(on_click);
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let proto = ProtocolObject::from_ref(&*delegate);
        center.setDelegate(Some(proto));
        Some(NotificationCenterGuard {
            _delegate: delegate,
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod fallback {
    use super::{NotificationClickTarget, NotificationDispatch};

    pub fn has_app_bundle_identifier() -> bool {
        false
    }

    pub struct NotificationCenterGuard;

    impl NotificationCenterGuard {
        pub fn request_authorization(&self) {}

        pub fn post_notification(&self, _dispatch: &NotificationDispatch) {}
    }

    pub fn install_notification_center<F>(_on_click: F) -> Option<NotificationCenterGuard>
    where
        F: Fn(NotificationClickTarget) + Send + Sync + 'static,
    {
        None
    }
}

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(not(target_os = "macos"))]
pub use fallback::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(
        service: ServiceId,
        source: NotificationSource,
        title: &str,
        body: &str,
        thread_id: Option<&str>,
    ) -> IncomingNotification {
        IncomingNotification {
            service,
            source,
            title: title.to_string(),
            body: body.to_string(),
            thread_id: thread_id.map(str::to_string),
            tag: None,
            active_thread_id: None,
            active_thread_title: None,
        }
    }

    #[test]
    fn suppresses_when_disabled_and_recovers_when_enabled() {
        let now = Instant::now();
        let mut coord = NotificationCoordinator::new(false);
        assert!(!coord.is_enabled());
        assert_eq!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    "An",
                    "Xin chào",
                    Some("/messages/t/1")
                ),
                ServiceId::Zalo,
                true,
                true,
                now
            ),
            NotificationDecision::Suppress(SuppressReason::Disabled)
        );

        coord.set_enabled(true);
        assert!(coord.is_enabled());
        assert!(matches!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    "An",
                    "Xin chào",
                    Some("/messages/t/1")
                ),
                ServiceId::Zalo,
                true,
                true,
                now + Duration::from_millis(10)
            ),
            NotificationDecision::Emit(d) if d.title == "An" && d.body == "Xin chào" && !d.is_summary
        ));
    }

    #[test]
    fn suppresses_empty_payload_and_clamps_bidi_control_chars() {
        let now = Instant::now();
        let mut coord = NotificationCoordinator::new(true);

        assert_eq!(
            coord.evaluate_at(
                msg(ServiceId::Zalo, NotificationSource::Web, "   ", "\n\t", None),
                ServiceId::Messenger,
                false,
                false,
                now
            ),
            NotificationDecision::Suppress(SuppressReason::EmptyPayload)
        );
        assert_eq!(
            coord.evaluate_at(
                msg(
                    ServiceId::Zalo,
                    NotificationSource::Dom,
                    "",
                    "Tin nhắn",
                    Some("conv-1")
                ),
                ServiceId::Messenger,
                false,
                false,
                now
            ),
            NotificationDecision::Suppress(SuppressReason::EmptyPayload)
        );

        // Web notification with empty title falls back to service display name.
        let fallback_web = coord.evaluate_at(
            msg(
                ServiceId::Zalo,
                NotificationSource::Web,
                "",
                "Bạn có tin nhắn mới",
                None,
            ),
            ServiceId::Messenger,
            false,
            false,
            now,
        );
        assert!(matches!(
            fallback_web,
            NotificationDecision::Emit(d) if d.title == "Zalo" && d.subtitle.is_none() && d.body == "Bạn có tin nhắn mới"
        ));

        // Strips bidi override & control chars and clamps lengths.
        let long_title = format!("\u{202E}Nguyễn\t\tAn {}", "x".repeat(200));
        let long_body = format!("Chào\u{2066}\n{}", "y".repeat(400));
        let clamped = coord.evaluate_at(
            msg(
                ServiceId::Messenger,
                NotificationSource::Web,
                &long_title,
                &long_body,
                Some("/messages/t/999"),
            ),
            ServiceId::Zalo,
            false,
            false,
            now + Duration::from_millis(50),
        );
        match clamped {
            NotificationDecision::Emit(d) => {
                assert!(!d.title.contains('\u{202E}'));
                assert!(!d.body.contains('\u{2066}'));
                assert!(d.title.chars().count() <= MAX_TITLE_CHARS);
                assert!(d.body.chars().count() <= MAX_BODY_CHARS);
                assert_eq!(d.subtitle.as_deref(), Some("Messenger"));
            }
            other => panic!("expected Emit, got {other:?}"),
        }
    }

    #[test]
    fn suppresses_only_exact_active_conversation_not_other_chat_or_other_tab() {
        let now = Instant::now();
        let mut coord = NotificationCoordinator::new(true);

        // Viewing Chat A in Messenger (focused & visible) -> suppress Chat A
        let mut same_chat = msg(
            ServiceId::Messenger,
            NotificationSource::Web,
            "An",
            "Đang gõ nè",
            Some("/messages/t/111/"),
        );
        same_chat.active_thread_id = Some("/messages/t/111".to_string());
        same_chat.active_thread_title = Some("An".to_string());
        assert_eq!(
            coord.evaluate_at(same_chat, ServiceId::Messenger, true, true, now),
            NotificationDecision::Suppress(SuppressReason::ViewingActiveConversation)
        );

        // Viewing Chat A in Messenger -> Chat B arrives -> DO NOT suppress!
        let mut other_chat = msg(
            ServiceId::Messenger,
            NotificationSource::Web,
            "Bình",
            "Họp lúc 3h nhé",
            Some("/messages/t/222"),
        );
        other_chat.active_thread_id = Some("/messages/t/111".to_string());
        other_chat.active_thread_title = Some("An".to_string());
        assert!(matches!(
            coord.evaluate_at(
                other_chat,
                ServiceId::Messenger,
                true,
                true,
                now + Duration::from_millis(50)
            ),
            NotificationDecision::Emit(d) if d.title == "Bình"
        ));

        // Viewing Zalo tab -> Messenger Chat A arrives -> DO NOT suppress!
        let mut other_tab = msg(
            ServiceId::Messenger,
            NotificationSource::Web,
            "An",
            "Alo alo",
            Some("/messages/t/111"),
        );
        other_tab.active_thread_id = Some("/messages/t/111".to_string());
        other_tab.active_thread_title = Some("An".to_string());
        assert!(matches!(
            coord.evaluate_at(
                other_tab,
                ServiceId::Zalo,
                true,
                true,
                now + Duration::from_millis(100)
            ),
            NotificationDecision::Emit(d) if d.service == ServiceId::Messenger
        ));

        // Window unfocused -> even active Chat A must emit!
        let mut unfocused = msg(
            ServiceId::Messenger,
            NotificationSource::Web,
            "An",
            "Tin khi không focus",
            Some("/messages/t/111"),
        );
        unfocused.active_thread_id = Some("/messages/t/111".to_string());
        assert!(matches!(
            coord.evaluate_at(
                unfocused,
                ServiceId::Messenger,
                true,
                false,
                now + Duration::from_millis(150)
            ),
            NotificationDecision::Emit(_)
        ));

        // Active conversation matched by title fallback (no thread_id on Web notification)
        let mut title_match = msg(
            ServiceId::Zalo,
            NotificationSource::Web,
            "Nhóm Kế Toán",
            "Gửi báo cáo",
            None,
        );
        title_match.active_thread_title = Some("  nhóm   kế toán ".to_string());
        assert_eq!(
            coord.evaluate_at(
                title_match,
                ServiceId::Zalo,
                true,
                true,
                now + Duration::from_millis(200)
            ),
            NotificationDecision::Suppress(SuppressReason::ViewingActiveConversation)
        );
    }

    #[test]
    fn deduplicates_web_and_dom_with_sender_prefix_and_cross_source_cooldown() {
        let now = Instant::now();
        let mut coord = NotificationCoordinator::new(true);

        // Layer 1 Web emits "Xin chào"
        assert!(matches!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    "Nguyễn An",
                    "Xin chào",
                    Some("/messages/t/55")
                ),
                ServiceId::Zalo,
                false,
                false,
                now
            ),
            NotificationDecision::Emit(_)
        ));

        // Layer 2 DOM arrives 2s later (past cross-source cooldown) with "An: Xin chào" -> still deduped within 8s TTL!
        assert_eq!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Dom,
                    "Nguyễn An",
                    "An: Xin chào",
                    Some("/messages/t/55")
                ),
                ServiceId::Zalo,
                false,
                false,
                now + Duration::from_secs(2)
            ),
            NotificationDecision::Suppress(SuppressReason::Duplicate)
        );

        // Also dedupes "<first_token>: " prefix ("Nguyễn: Xin chào")
        assert_eq!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Dom,
                    "Nguyễn An",
                    "Nguyễn: Xin chào",
                    Some("/messages/t/55")
                ),
                ServiceId::Zalo,
                false,
                false,
                now + Duration::from_secs(3)
            ),
            NotificationDecision::Suppress(SuppressReason::Duplicate)
        );

        // Cross-source cooldown (1200ms): Web emits for thread 77, DOM arrives 500ms later with different snippet -> suppressed
        let t2 = now + Duration::from_secs(10);
        assert!(matches!(
            coord.evaluate_at(
                msg(
                    ServiceId::Zalo,
                    NotificationSource::Web,
                    "Minh",
                    "Đã gửi một hình ảnh",
                    Some("conv-77")
                ),
                ServiceId::Messenger,
                false,
                false,
                t2
            ),
            NotificationDecision::Emit(_)
        ));
        assert_eq!(
            coord.evaluate_at(
                msg(
                    ServiceId::Zalo,
                    NotificationSource::Dom,
                    "Minh",
                    "[Hình ảnh]",
                    Some("conv-77")
                ),
                ServiceId::Messenger,
                false,
                false,
                t2 + Duration::from_millis(500)
            ),
            NotificationDecision::Suppress(SuppressReason::Duplicate)
        );

        // After 8s TTL expires, same message can emit again (2-sided recovery).
        assert!(matches!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    "Nguyễn An",
                    "Xin chào",
                    Some("/messages/t/55")
                ),
                ServiceId::Zalo,
                false,
                false,
                now + Duration::from_secs(9)
            ),
            NotificationDecision::Emit(_)
        ));
    }

    #[test]
    fn coalesces_burst_of_four_or_more_within_three_seconds_and_recovers() {
        let now = Instant::now();
        let mut coord = NotificationCoordinator::new(true);

        for i in 1..=3 {
            let dec = coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    &format!("User {i}"),
                    &format!("Msg {i}"),
                    Some(&format!("/messages/t/{i}")),
                ),
                ServiceId::Zalo,
                false,
                false,
                now + Duration::from_millis(i as u64 * 200),
            );
            assert!(matches!(dec, NotificationDecision::Emit(d) if !d.is_summary));
        }

        // 4th message within 3s coalesces into fixed summary identifier
        let fourth = coord.evaluate_at(
            msg(
                ServiceId::Messenger,
                NotificationSource::Web,
                "User 4",
                "Msg 4",
                Some("/messages/t/4"),
            ),
            ServiceId::Zalo,
            false,
            false,
            now + Duration::from_millis(800),
        );
        match fourth {
            NotificationDecision::Emit(d) => {
                assert!(d.is_summary);
                assert_eq!(d.identifier, "chathub-summary-messenger");
                assert_eq!(d.title, "Messenger");
                assert_eq!(d.subtitle, None);
                assert_eq!(d.thread_id, None);
                assert_eq!(d.body, "Bạn có 4 tin nhắn mới");
            }
            other => panic!("expected summary Emit, got {other:?}"),
        }

        // 5th message inside SUMMARY_COOLDOWN (1500ms) is rate-limited
        assert_eq!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    "User 5",
                    "Msg 5",
                    Some("/messages/t/5"),
                ),
                ServiceId::Zalo,
                false,
                false,
                now + Duration::from_millis(1200),
            ),
            NotificationDecision::Suppress(SuppressReason::RateLimited)
        );

        // After BURST_WINDOW (3s) passes with no activity, normal individual emits recover.
        let recovered = coord.evaluate_at(
            msg(
                ServiceId::Messenger,
                NotificationSource::Web,
                "User 6",
                "Msg 6",
                Some("/messages/t/6"),
            ),
            ServiceId::Zalo,
            false,
            false,
            now + Duration::from_secs(5),
        );
        assert!(matches!(recovered, NotificationDecision::Emit(d) if !d.is_summary && d.title == "User 6"));
    }

    #[test]
    fn wake_grace_and_startup_grace_coalesce_from_second_message_and_recover() {
        let now = Instant::now();
        let mut coord = NotificationCoordinator::new(true);

        // Wake grace (4s)
        coord.mark_system_wake_at(now);
        let first = coord.evaluate_at(
            msg(ServiceId::Zalo, NotificationSource::Web, "A", "Tin 1", Some("1")),
            ServiceId::Messenger,
            false,
            false,
            now + Duration::from_millis(300),
        );
        assert!(matches!(first, NotificationDecision::Emit(d) if !d.is_summary));

        let second = coord.evaluate_at(
            msg(ServiceId::Zalo, NotificationSource::Web, "B", "Tin 2", Some("2")),
            ServiceId::Messenger,
            false,
            false,
            now + Duration::from_millis(600),
        );
        assert!(matches!(
            second,
            NotificationDecision::Emit(d)
                if d.is_summary
                    && d.identifier == "chathub-summary-zalo"
                    && d.body == "Bạn có 2 tin nhắn mới"
        ));

        // Third inside SUMMARY_COOLDOWN -> RateLimited (absorbed into grace count = 3)
        assert_eq!(
            coord.evaluate_at(
                msg(ServiceId::Zalo, NotificationSource::Web, "C", "Tin 3", Some("3")),
                ServiceId::Messenger,
                false,
                false,
                now + Duration::from_millis(1000),
            ),
            NotificationDecision::Suppress(SuppressReason::RateLimited)
        );

        // Duplicate DOM event for the cooldown-absorbed message 3 must be deduped (not double-counted)
        assert_eq!(
            coord.evaluate_at(
                msg(
                    ServiceId::Zalo,
                    NotificationSource::Dom,
                    "C",
                    "C: Tin 3",
                    Some("3")
                ),
                ServiceId::Messenger,
                false,
                false,
                now + Duration::from_millis(1300),
            ),
            NotificationDecision::Suppress(SuppressReason::Duplicate)
        );

        // Fourth after SUMMARY_COOLDOWN (still inside 4s wake grace) -> updates summary to 4 (not 5)
        let fourth = coord.evaluate_at(
            msg(ServiceId::Zalo, NotificationSource::Web, "D", "Tin 4", Some("4")),
            ServiceId::Messenger,
            false,
            false,
            now + Duration::from_millis(2300),
        );
        assert!(matches!(
            fourth,
            NotificationDecision::Emit(d) if d.is_summary && d.body == "Bạn có 4 tin nhắn mới"
        ));

        // Startup grace (3s) on Messenger
        let t_load = now + Duration::from_secs(10);
        coord.mark_service_loaded_at(ServiceId::Messenger, t_load);
        let s1 = coord.evaluate_at(
            msg(
                ServiceId::Messenger,
                NotificationSource::Web,
                "M1",
                "Hello 1",
                Some("/messages/t/10"),
            ),
            ServiceId::Zalo,
            false,
            false,
            t_load + Duration::from_millis(400),
        );
        assert!(matches!(s1, NotificationDecision::Emit(d) if !d.is_summary));

        let s2 = coord.evaluate_at(
            msg(
                ServiceId::Messenger,
                NotificationSource::Web,
                "M2",
                "Hello 2",
                Some("/messages/t/11"),
            ),
            ServiceId::Zalo,
            false,
            false,
            t_load + Duration::from_millis(800),
        );
        assert!(matches!(
            s2,
            NotificationDecision::Emit(d) if d.is_summary && d.body == "Bạn có 2 tin nhắn mới"
        ));

        // After 3s startup grace expires -> back to individual emits
        let s_after = coord.evaluate_at(
            msg(
                ServiceId::Messenger,
                NotificationSource::Web,
                "M3",
                "Hello 3",
                Some("/messages/t/12"),
            ),
            ServiceId::Zalo,
            false,
            false,
            t_load + Duration::from_secs(4),
        );
        assert!(matches!(s_after, NotificationDecision::Emit(d) if !d.is_summary && d.title == "M3"));
    }

    #[test]
    fn enforces_hard_rate_limit_per_service_and_recovers_after_window() {
        let base = Instant::now();
        let mut coord = NotificationCoordinator::new(true);

        // Emit 4 batches of 3 individual notifications spaced by 3.1s -> 12 emits within 10s
        let batch_offsets_ms: [u64; 12] = [
            0, 100, 200, 3100, 3200, 3300, 6200, 6300, 6400, 9300, 9400, 9500,
        ];
        for (idx, offset) in batch_offsets_ms.iter().enumerate() {
            let dec = coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    &format!("Sender {idx}"),
                    &format!("Unique message {idx}"),
                    Some(&format!("/messages/t/{idx}")),
                ),
                ServiceId::Zalo,
                false,
                false,
                base + Duration::from_millis(*offset),
            );
            assert!(
                matches!(dec, NotificationDecision::Emit(_)),
                "emit #{idx} at {offset}ms should succeed, got {dec:?}"
            );
        }

        // 13th within 10s -> RateLimited
        assert_eq!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    "Sender 12",
                    "Unique message 12",
                    Some("/messages/t/12"),
                ),
                ServiceId::Zalo,
                false,
                false,
                base + Duration::from_millis(9600),
            ),
            NotificationDecision::Suppress(SuppressReason::RateLimited)
        );

        // Other service (Zalo) is NOT blocked by Messenger's rate limit
        assert!(matches!(
            coord.evaluate_at(
                msg(
                    ServiceId::Zalo,
                    NotificationSource::Web,
                    "Zalo User",
                    "Still works",
                    Some("conv-z1"),
                ),
                ServiceId::Messenger,
                false,
                false,
                base + Duration::from_millis(9600),
            ),
            NotificationDecision::Emit(_)
        ));

        // After 10s window expires, Messenger recovers
        assert!(matches!(
            coord.evaluate_at(
                msg(
                    ServiceId::Messenger,
                    NotificationSource::Web,
                    "Sender 13",
                    "Recovered",
                    Some("/messages/t/13"),
                ),
                ServiceId::Zalo,
                false,
                false,
                base + Duration::from_millis(10_500),
            ),
            NotificationDecision::Emit(_)
        ));
    }

    #[test]
    fn parses_notification_source() {
        assert_eq!(
            NotificationSource::from_str_opt(Some("dom")),
            NotificationSource::Dom
        );
        assert_eq!(
            NotificationSource::from_str_opt(Some(" DOM ")),
            NotificationSource::Dom
        );
        assert_eq!(
            NotificationSource::from_str_opt(Some("web")),
            NotificationSource::Web
        );
        assert_eq!(
            NotificationSource::from_str_opt(None),
            NotificationSource::Web
        );
    }

    #[test]
    fn normalizes_zalo_dom_id_prefixes_for_active_suppress_and_dedup() {
        let now = Instant::now();
        let mut coord = NotificationCoordinator::new(true);

        // Active Zalo conversation with DOM id "conv-item-12345" matches Web Notification convId "12345"
        let mut viewing_same = msg(
            ServiceId::Zalo,
            NotificationSource::Web,
            "Sếp",
            "Gửi báo cáo nhé",
            Some("12345"),
        );
        viewing_same.active_thread_id = Some("conv-item-12345".to_string());
        assert_eq!(
            coord.evaluate_at(viewing_same, ServiceId::Zalo, true, true, now),
            NotificationDecision::Suppress(SuppressReason::ViewingActiveConversation)
        );

        // Different Zalo conversation "99999" while viewing "conv-item-12345" must NOT be suppressed
        let mut viewing_other = msg(
            ServiceId::Zalo,
            NotificationSource::Web,
            "Kế Toán",
            "Kiểm tra hóa đơn",
            Some("99999"),
        );
        viewing_other.active_thread_id = Some("conv-item-12345".to_string());
        assert!(matches!(
            coord.evaluate_at(
                viewing_other,
                ServiceId::Zalo,
                true,
                true,
                now + Duration::from_millis(50)
            ),
            NotificationDecision::Emit(d) if d.title == "Kế Toán"
        ));

        // Dedup ThreadBody matches "99999" (Web) with "msg-item-99999" (DOM) past 1200ms cooldown
        let dom_dup = msg(
            ServiceId::Zalo,
            NotificationSource::Dom,
            "Phòng Kế Toán",
            "Kiểm tra hóa đơn",
            Some("msg-item-99999"),
        );
        assert_eq!(
            coord.evaluate_at(
                dom_dup,
                ServiceId::Messenger,
                false,
                false,
                now + Duration::from_secs(2)
            ),
            NotificationDecision::Suppress(SuppressReason::Duplicate)
        );
    }
}
