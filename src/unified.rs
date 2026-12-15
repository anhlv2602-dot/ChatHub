use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::service::ServiceId;

pub const MAX_THREADS_PER_SERVICE: usize = 30;
const MAX_ID_CHARS: usize = 160;
const MAX_TITLE_CHARS: usize = 120;
const MAX_SNIPPET_CHARS: usize = 180;
const MAX_TIME_LABEL_CHARS: usize = 40;
const MAX_AVATAR_URL_CHARS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ViewTab {
    Unified,
    #[default]
    Messenger,
    Zalo,
}

impl ViewTab {
    pub fn as_str(self) -> &'static str {
        match self {
            ViewTab::Unified => "unified",
            ViewTab::Messenger => "messenger",
            ViewTab::Zalo => "zalo",
        }
    }

    pub fn from_str_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "unified" | "all" => Some(ViewTab::Unified),
            "messenger" => Some(ViewTab::Messenger),
            "zalo" => Some(ViewTab::Zalo),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ViewTab::Unified => "Tất cả",
            ViewTab::Messenger => "Messenger",
            ViewTab::Zalo => "Zalo",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ServiceFeedStatus {
    #[default]
    Loading,
    Ready,
    Auth,
    Offline,
}

impl ServiceFeedStatus {
    pub fn from_str_opt(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("ready") => ServiceFeedStatus::Ready,
            Some("auth") => ServiceFeedStatus::Auth,
            Some("offline") => ServiceFeedStatus::Offline,
            _ => ServiceFeedStatus::Loading,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawThreadItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub time_label: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub unread_count: u32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnifiedThreadItem {
    pub key: String,
    pub service: ServiceId,
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub time_label: String,
    pub avatar_url: Option<String>,
    pub unread: bool,
    pub unread_count: u32,
    pub muted: bool,
    pub active: bool,
    pub pinned: bool,
    pub sort_ms: u64,
    pub native_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnifiedSnapshotPayload {
    pub threads: Vec<UnifiedThreadItem>,
    pub messenger_status: ServiceFeedStatus,
    pub zalo_status: ServiceFeedStatus,
    pub active_service: ServiceId,
    pub messenger_unread: u32,
    pub zalo_unread: u32,
}

#[derive(Debug, Clone)]
struct ThreadClockEntry {
    sort_ms: u64,
    last_snippet: String,
    last_unread: bool,
    last_unread_count: u32,
    last_time_label: String,
    last_age_secs: Option<u64>,
    last_unpinned_index: usize,
}

#[derive(Debug, Clone)]
struct SanitizedThread {
    id: String,
    title: String,
    snippet: String,
    time_label: String,
    avatar_url: Option<String>,
    unread: bool,
    unread_count: u32,
    muted: bool,
    active: bool,
    pinned: bool,
    native_index: usize,
}

pub struct UnifiedAggregator {
    messenger_threads: Vec<SanitizedThread>,
    zalo_threads: Vec<SanitizedThread>,
    messenger_has_baseline: bool,
    zalo_has_baseline: bool,
    pub messenger_status: ServiceFeedStatus,
    pub zalo_status: ServiceFeedStatus,
    clock: HashMap<(ServiceId, String), ThreadClockEntry>,
    active_override: Option<(ServiceId, String, u64)>,
}

impl Default for UnifiedAggregator {
    fn default() -> Self {
        Self::new()
    }
}

impl UnifiedAggregator {
    pub fn new() -> Self {
        Self {
            messenger_threads: Vec::new(),
            zalo_threads: Vec::new(),
            messenger_has_baseline: false,
            zalo_has_baseline: false,
            messenger_status: ServiceFeedStatus::Loading,
            zalo_status: ServiceFeedStatus::Loading,
            clock: HashMap::new(),
            active_override: None,
        }
    }

    pub fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1_700_000_000_000)
    }

    pub fn set_service_status(&mut self, service: ServiceId, status: ServiceFeedStatus) {
        match service {
            ServiceId::Messenger => self.messenger_status = status,
            ServiceId::Zalo => self.zalo_status = status,
        }
    }

    pub fn clear_service(&mut self, service: ServiceId, next_status: ServiceFeedStatus) {
        match service {
            ServiceId::Messenger => {
                self.messenger_threads.clear();
                self.messenger_has_baseline = false;
                self.messenger_status = next_status;
            }
            ServiceId::Zalo => {
                self.zalo_threads.clear();
                self.zalo_has_baseline = false;
                self.zalo_status = next_status;
            }
        }
        self.clock.retain(|(svc, _), _| *svc != service);
        if self
            .active_override
            .as_ref()
            .is_some_and(|(svc, _, _)| *svc == service)
        {
            self.active_override = None;
        }
    }

    pub fn clear_active_override(&mut self) {
        self.active_override = None;
    }

    pub fn set_active_selection(&mut self, service: ServiceId, thread_id: String) {
        self.set_active_selection_at(service, thread_id, Self::now_ms());
    }

    pub fn set_active_selection_at(&mut self, service: ServiceId, thread_id: String, now_ms: u64) {
        let clean_id = clamp_text(&thread_id, MAX_ID_CHARS);
        if clean_id.is_empty() {
            return;
        }
        self.active_override = Some((service, clean_id.clone(), now_ms));

        let list = match service {
            ServiceId::Messenger => &mut self.messenger_threads,
            ServiceId::Zalo => &mut self.zalo_threads,
        };
        for item in list.iter_mut() {
            let matched = item.id == clean_id;
            item.active = matched;
            if matched {
                item.unread = false;
                item.unread_count = 0;
            }
        }
    }

    pub fn update_threads(
        &mut self,
        service: ServiceId,
        raw_threads: Vec<RawThreadItem>,
        status: ServiceFeedStatus,
    ) {
        self.update_threads_at(service, raw_threads, status, Self::now_ms());
    }

    pub fn update_threads_at(
        &mut self,
        service: ServiceId,
        raw_threads: Vec<RawThreadItem>,
        status: ServiceFeedStatus,
        now_ms: u64,
    ) {
        let has_baseline = match service {
            ServiceId::Messenger => self.messenger_has_baseline,
            ServiceId::Zalo => self.zalo_has_baseline,
        };

        let mut sanitized = Vec::with_capacity(raw_threads.len().min(MAX_THREADS_PER_SERVICE));
        let mut seen_ids = std::collections::HashSet::new();

        for raw in raw_threads.into_iter() {
            if sanitized.len() >= MAX_THREADS_PER_SERVICE {
                break;
            }
            let id = clamp_text(&raw.id, MAX_ID_CHARS);
            let title = clamp_text(&raw.title, MAX_TITLE_CHARS);
            if id.is_empty() || title.is_empty() || !seen_ids.insert(id.clone()) {
                continue;
            }
            let snippet = clamp_text(&raw.snippet, MAX_SNIPPET_CHARS);
            let time_label = clamp_text(&raw.time_label, MAX_TIME_LABEL_CHARS);
            let avatar_url = raw
                .avatar_url
                .as_deref()
                .and_then(|u| sanitize_avatar_url(service, u));
            let unread_count = raw.unread_count.min(999);
            let unread = raw.unread || unread_count > 0;
            let native_index = sanitized.len();

            sanitized.push(SanitizedThread {
                id,
                title,
                snippet,
                time_label,
                avatar_url,
                unread,
                unread_count,
                muted: raw.muted,
                active: raw.active,
                pinned: raw.pinned,
                native_index,
            });
        }

        let existing_non_empty = match service {
            ServiceId::Messenger => !self.messenger_threads.is_empty(),
            ServiceId::Zalo => !self.zalo_threads.is_empty(),
        };
        // Guard against transient empty Loading snapshots wiping cached threads after a baseline
        // has already been established (e.g. while virtualizer remounts or page recovers from wake).
        if sanitized.is_empty()
            && status == ServiceFeedStatus::Loading
            && has_baseline
            && existing_non_empty
        {
            return;
        }

        // Update hybrid monotonic event clock for each observed thread.
        // Compute unpinned_index per service so pinned chats (e.g. Zalo "My Documents" at row 0)
        // never block real new messages landing right underneath them from being recognized as top.
        let mut unpinned_cursor: usize = 0;
        let mut unpinned_entries: Vec<(String, Option<u64>)> = Vec::with_capacity(sanitized.len());

        for item in &sanitized {
            let unpinned_index = if item.pinned {
                usize::MAX
            } else {
                let idx = unpinned_cursor;
                unpinned_cursor += 1;
                idx
            };

            let key = (service, item.id.clone());
            let parsed_age_secs = parse_relative_time_age_secs(&item.time_label);
            let rank_index = if item.pinned {
                item.native_index
            } else {
                unpinned_index
            };
            let estimated_ms = estimate_timestamp_ms(now_ms, parsed_age_secs, rank_index);
            if !item.pinned {
                unpinned_entries.push((item.id.clone(), parsed_age_secs));
            }

            match self.clock.get_mut(&key) {
                Some(entry) => {
                    let is_fresh_age = parsed_age_secs.is_some_and(|age| age <= 180);
                    let is_old_thread = parsed_age_secs.is_some_and(|age| age >= 600);
                    let is_fresh_or_pending_time =
                        parsed_age_secs.is_none_or(|age| age <= 180);
                    let is_clock_time = is_clock_time_label(&item.time_label);

                    let snippet_changed =
                        !item.snippet.is_empty() && item.snippet != entry.last_snippet;
                    let unread_escalated = (!entry.last_unread && item.unread)
                        || (item.unread_count > entry.last_unread_count);
                    let time_changed = entry.last_time_label != item.time_label;
                    let age_decreased = !is_clock_time
                        && matches!(
                            (parsed_age_secs, entry.last_age_secs),
                            (Some(curr), Some(prev)) if curr < prev
                        );
                    let moved_to_top = has_baseline
                        && !item.pinned
                        && unpinned_index <= 1
                        && entry.last_unpinned_index > unpinned_index
                        && entry.last_unpinned_index != usize::MAX;
                    let live_clock_top_event = has_baseline
                        && !item.pinned
                        && is_clock_time
                        && unpinned_index <= 2
                        && (snippet_changed
                            || unread_escalated
                            || (is_clock_time_label(&entry.last_time_label) && time_changed));

                    let live_top_event = live_clock_top_event
                        || (has_baseline
                            && !is_old_thread
                            && ((is_fresh_age
                                && (snippet_changed
                                    || unread_escalated
                                    || (unpinned_index <= 1 && time_changed)))
                                || (unpinned_index == 0
                                    && is_fresh_or_pending_time
                                    && (snippet_changed || unread_escalated))
                                || (moved_to_top
                                    && is_fresh_age
                                    && (snippet_changed || unread_escalated || time_changed))));

                    if live_top_event {
                        // Live message event right now: stamp exact millisecond monotonically.
                        entry.sort_ms = now_ms.max(entry.sort_ms.saturating_add(1));
                    } else if moved_to_top
                        && (snippet_changed || unread_escalated || age_decreased)
                    {
                        // Thread jumped to #1/#2 while away (e.g. 4–9m ago): place accurately at estimated_ms
                        // (or now_ms if timestamp is pending/unknown) without jumping ahead of fresher chats.
                        let target_ms = if parsed_age_secs.is_some() {
                            estimated_ms
                        } else {
                            now_ms
                        };
                        entry.sort_ms = target_ms.max(entry.sort_ms.saturating_add(1));
                    } else if let Some(curr_age) = parsed_age_secs {
                        if curr_age >= 600
                            && !is_clock_time
                            && entry.sort_ms > estimated_ms.saturating_add(300_000)
                        {
                            // Correct any stale over-fresh baseline once an old timestamp (>=10m) resolves.
                            entry.sort_ms = estimated_ms;
                        } else if age_decreased
                            || (!is_old_thread && (snippet_changed || unread_escalated))
                        {
                            entry.sort_ms = estimated_ms.max(entry.sort_ms);
                        }
                    }

                    entry.last_snippet = item.snippet.clone();
                    entry.last_unread = item.unread;
                    entry.last_unread_count = item.unread_count;
                    entry.last_time_label = item.time_label.clone();
                    entry.last_age_secs = parsed_age_secs;
                    entry.last_unpinned_index = unpinned_index;
                }
                None => {
                    let is_live_new_top = has_baseline
                        && !item.pinned
                        && ((unpinned_index < 3
                            && parsed_age_secs.is_some_and(|age| age <= 180))
                            || (unpinned_index == 0
                                && item.unread
                                && parsed_age_secs.is_none()));
                    let sort_ms = if is_live_new_top {
                        now_ms.saturating_sub(unpinned_index as u64)
                    } else {
                        estimated_ms
                    };
                    self.clock.insert(
                        key,
                        ThreadClockEntry {
                            sort_ms,
                            last_snippet: item.snippet.clone(),
                            last_unread: item.unread,
                            last_unread_count: item.unread_count,
                            last_time_label: item.time_label.clone(),
                            last_age_secs: parsed_age_secs,
                            last_unpinned_index: unpinned_index,
                        },
                    );
                }
            }
        }

        // Enforce monotonic within-service ordering for unpinned threads when timestamps are
        // compatible (e.g., same "1 giờ" bucket or strictly fresher above older), so Messenger's
        // and Zalo's native newest-first ordering never drifts out of sync.
        if unpinned_entries.len() >= 2 {
            for idx in (0..unpinned_entries.len() - 1).rev() {
                let (ref hi_id, hi_age) = unpinned_entries[idx];
                let (ref lo_id, lo_age) = unpinned_entries[idx + 1];
                let age_compatible = match (hi_age, lo_age) {
                    (Some(h), Some(l)) => h <= l,
                    (None, None) => true,
                    _ => false,
                };
                if !age_compatible {
                    continue;
                }
                let lo_ms = self
                    .clock
                    .get(&(service, lo_id.clone()))
                    .map(|e| e.sort_ms)
                    .unwrap_or(0);
                if let Some(hi_entry) = self.clock.get_mut(&(service, hi_id.clone())) {
                    if hi_entry.sort_ms <= lo_ms {
                        hi_entry.sort_ms = lo_ms.saturating_add(1);
                    }
                }
            }
        }

        // Prevent unbounded clock map growth over multi-day sessions.
        if self.clock.len() > 400 {
            let live_keys: std::collections::HashSet<(ServiceId, String)> = self
                .messenger_threads
                .iter()
                .map(|t| (ServiceId::Messenger, t.id.clone()))
                .chain(
                    self.zalo_threads
                        .iter()
                        .map(|t| (ServiceId::Zalo, t.id.clone())),
                )
                .chain(sanitized.iter().map(|t| (service, t.id.clone())))
                .collect();
            self.clock.retain(|k, _| live_keys.contains(k));
        }

        // If native DOM reports a different active thread after an 800ms grace window
        // (avoiding in-flight stale snapshots right after clicking), release the optimistic override.
        if let Some((ov_svc, ov_id, set_at_ms)) = &self.active_override {
            if *ov_svc == service
                && now_ms.saturating_sub(*set_at_ms) >= 800
                && sanitized.iter().any(|t| t.active && t.id != *ov_id)
            {
                self.active_override = None;
            }
        }

        let effective_status = if !sanitized.is_empty() {
            ServiceFeedStatus::Ready
        } else {
            status
        };

        match service {
            ServiceId::Messenger => {
                self.messenger_threads = sanitized;
                if !self.messenger_threads.is_empty() {
                    self.messenger_has_baseline = true;
                } else if effective_status == ServiceFeedStatus::Auth {
                    self.messenger_has_baseline = false;
                }
                self.messenger_status = effective_status;
            }
            ServiceId::Zalo => {
                self.zalo_threads = sanitized;
                if !self.zalo_threads.is_empty() {
                    self.zalo_has_baseline = true;
                } else if effective_status == ServiceFeedStatus::Auth {
                    self.zalo_has_baseline = false;
                }
                self.zalo_status = effective_status;
            }
        }
    }

    pub fn build_snapshot(
        &self,
        active_service: ServiceId,
        messenger_unread: u32,
        zalo_unread: u32,
    ) -> UnifiedSnapshotPayload {
        let mut merged =
            Vec::with_capacity(self.messenger_threads.len() + self.zalo_threads.len());

        for (service, list) in [
            (ServiceId::Messenger, &self.messenger_threads),
            (ServiceId::Zalo, &self.zalo_threads),
        ] {
            for item in list {
                let sort_ms = self
                    .clock
                    .get(&(service, item.id.clone()))
                    .map(|e| e.sort_ms)
                    .unwrap_or(0);
                let is_active = if let Some((ov_svc, ov_id, _)) = &self.active_override {
                    if *ov_svc == active_service {
                        *ov_svc == service && *ov_id == item.id
                    } else {
                        service == active_service && item.active
                    }
                } else {
                    service == active_service && item.active
                };

                merged.push(UnifiedThreadItem {
                    key: format!("{}:{}", service.as_str(), item.id),
                    service,
                    id: item.id.clone(),
                    title: item.title.clone(),
                    snippet: item.snippet.clone(),
                    time_label: item.time_label.clone(),
                    avatar_url: item.avatar_url.clone(),
                    unread: item.unread,
                    unread_count: item.unread_count,
                    muted: item.muted,
                    active: is_active,
                    pinned: item.pinned,
                    sort_ms,
                    native_index: item.native_index,
                });
            }
        }

        merged.sort_by(|a, b| {
            b.sort_ms
                .cmp(&a.sort_ms)
                .then_with(|| b.unread.cmp(&a.unread))
                .then_with(|| a.native_index.cmp(&b.native_index))
                .then_with(|| a.service.as_str().cmp(b.service.as_str()))
                .then_with(|| a.id.cmp(&b.id))
        });

        UnifiedSnapshotPayload {
            threads: merged,
            messenger_status: self.messenger_status,
            zalo_status: self.zalo_status,
            active_service,
            messenger_unread,
            zalo_unread,
        }
    }
}

pub(crate) fn clamp_text(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    let mut count = 0usize;

    for ch in raw.chars() {
        if ch.is_control() {
            if !prev_space && !out.is_empty() && count < max_chars {
                out.push(' ');
                prev_space = true;
                count += 1;
            }
            continue;
        }
        // Strip bidirectional override/isolate characters to prevent spoofed UI rendering.
        if matches!(
            ch,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'
        ) {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space && !out.is_empty() && count < max_chars {
                out.push(' ');
                prev_space = true;
                count += 1;
            }
            continue;
        }
        if count >= max_chars {
            break;
        }
        out.push(ch);
        prev_space = false;
        count += 1;
    }

    out.trim().to_string()
}

fn host_matches_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn is_allowed_avatar_host(service: ServiceId, host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    match service {
        ServiceId::Messenger => {
            host_matches_domain(&lower, "fbcdn.net")
                || host_matches_domain(&lower, "fbsbx.com")
                || host_matches_domain(&lower, "facebook.com")
                || host_matches_domain(&lower, "cdninstagram.com")
        }
        ServiceId::Zalo => {
            host_matches_domain(&lower, "zadn.vn")
                || host_matches_domain(&lower, "zdn.vn")
                || host_matches_domain(&lower, "zaloapp.com")
                || host_matches_domain(&lower, "zalo.me")
                || host_matches_domain(&lower, "zalo.cloud")
        }
    }
}

pub fn sanitize_avatar_url(service: ServiceId, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_AVATAR_URL_CHARS {
        return None;
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '\'' || c == '<' || c == '>')
    {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    let host = parsed.host_str()?;
    if host.is_empty() || !is_allowed_avatar_host(service, host) {
        return None;
    }
    Some(parsed.to_string())
}

fn estimate_timestamp_ms(now_ms: u64, age_secs: Option<u64>, native_index: usize) -> u64 {
    // Preserve native visual ordering via a small 500ms step per index when time buckets collide.
    let index_penalty_ms = (native_index as u64).saturating_mul(500);
    let age_ms = match age_secs {
        Some(secs) => secs.saturating_mul(1000),
        // Unknown timestamp falls back behind recent items while preserving native order.
        None => 14u64
            .saturating_mul(86_400)
            .saturating_mul(1000)
            .saturating_add((native_index as u64).saturating_mul(60_000)),
    };
    now_ms
        .saturating_sub(age_ms)
        .saturating_sub(index_penalty_ms)
}

/// Returns true for 24-hour clock labels like `"11:42"` or `"9:05"` (synced with the
/// `"HH:MM"` branch in `parse_relative_time_age_secs`).
fn is_clock_time_label(raw: &str) -> bool {
    let trimmed = raw
        .trim()
        .trim_start_matches(['·', '•', '-', '–', '—', ' '])
        .trim();
    let Some((hours_raw, mins_raw)) = trimmed.split_once(':') else {
        return false;
    };
    let hours_part = hours_raw.trim();
    let mins_part = mins_raw.trim();
    if !(1..=2).contains(&hours_part.len())
        || mins_part.len() != 2
        || !hours_part.chars().all(|c| c.is_ascii_digit())
        || !mins_part.chars().all(|c| c.is_ascii_digit())
    {
        return false;
    }
    matches!(
        (hours_part.parse::<u8>(), mins_part.parse::<u8>()),
        (Ok(h), Ok(m)) if h <= 23 && m <= 59
    )
}

/// Normalizes Messenger and Zalo relative Vietnamese/English timestamps into approximate age in seconds.
pub fn parse_relative_time_age_secs(raw: &str) -> Option<u64> {
    let cleaned = raw
        .trim()
        .trim_start_matches(['·', '•', '-', '–', '—', ' '])
        .trim()
        .to_ascii_lowercase();
    if cleaned.is_empty() {
        return None;
    }

    // Unicode-aware lowercase for Vietnamese tokens.
    let lower = raw
        .trim()
        .trim_start_matches(['·', '•', '-', '–', '—', ' '])
        .trim()
        .to_lowercase();
    let lower = lower
        .strip_suffix(" trước")
        .or_else(|| lower.strip_suffix(" truoc"))
        .or_else(|| lower.strip_suffix(" ago"))
        .unwrap_or(&lower)
        .trim();

    if matches!(
        lower,
        "vài giây" | "vừa xong" | "ngay bây giờ" | "just now" | "now" | "<1m" | "< 1m"
    ) {
        return Some(5);
    }

    if lower == "hôm qua" || lower == "yesterday" {
        return Some(86_400);
    }

    if lower == "hôm nay" || lower == "today" {
        return Some(3_600);
    }

    // Compact or spaced numeric + unit tokens (e.g. "5 phút", "2 giờ", "6 ngày", "12m", "3h", "1w", "2y").
    let mut digits = String::new();
    let mut rest_start = 0usize;
    for (idx, ch) in lower.char_indices() {
        if ch.is_ascii_digit() {
            digits.push(ch);
            rest_start = idx + ch.len_utf8();
        } else {
            break;
        }
    }

    if !digits.is_empty() {
        if let Ok(value) = digits.parse::<u64>() {
            let unit = lower[rest_start..].trim();
            if matches!(unit, "s" | "sec" | "secs" | "giây") || unit.starts_with("second") {
                return Some(value.max(1));
            }
            if matches!(unit, "m" | "p" | "min" | "mins" | "phút" | "phut")
                || unit.starts_with("minute")
            {
                return Some(value.saturating_mul(60));
            }
            if matches!(unit, "h" | "g" | "hr" | "hrs" | "giờ" | "gio")
                || unit.starts_with("hour")
            {
                return Some(value.saturating_mul(3_600));
            }
            if matches!(unit, "d" | "ng" | "ngày" | "ngay") || unit.starts_with("day") {
                return Some(value.saturating_mul(86_400));
            }
            if matches!(unit, "w" | "wk" | "wks" | "tuần" | "tuan") || unit.starts_with("week") {
                return Some(value.saturating_mul(7 * 86_400));
            }
            if matches!(unit, "mo" | "mos" | "tháng" | "thang") || unit.starts_with("month") {
                return Some(value.saturating_mul(30 * 86_400));
            }
            if matches!(unit, "y" | "yr" | "yrs" | "năm" | "nam") || unit.starts_with("year") {
                return Some(value.saturating_mul(365 * 86_400));
            }
            // "HH:MM" clock format (same day)
            if is_clock_time_label(lower) {
                return Some(1_800);
            }
            // "DD/MM" or "DD/MM/YYYY" or "D thg M"
            if unit.starts_with('/') || unit.starts_with("thg") {
                return Some(14 * 86_400);
            }
        }
    }

    // Short weekday labels (Vietnamese / English) -> within the last few days.
    if matches!(
        lower,
        "t2" | "t3"
            | "t4"
            | "t5"
            | "t6"
            | "t7"
            | "cn"
            | "thứ 2"
            | "thứ 3"
            | "thứ 4"
            | "thứ 5"
            | "thứ 6"
            | "thứ 7"
            | "chủ nhật"
            | "mon"
            | "tue"
            | "wed"
            | "thu"
            | "fri"
            | "sat"
            | "sun"
    ) {
        return Some(3 * 86_400);
    }

    // English month-day strings like "nov 12" or "12 nov".
    if cleaned.contains("jan")
        || cleaned.contains("feb")
        || cleaned.contains("mar")
        || cleaned.contains("apr")
        || cleaned.contains("may")
        || cleaned.contains("jun")
        || cleaned.contains("jul")
        || cleaned.contains("aug")
        || cleaned.contains("sep")
        || cleaned.contains("oct")
        || cleaned.contains("nov")
        || cleaned.contains("dec")
    {
        return Some(20 * 86_400);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(id: &str, title: &str, snippet: &str, time_label: &str, unread: bool) -> RawThreadItem {
        RawThreadItem {
            id: id.to_string(),
            title: title.to_string(),
            snippet: snippet.to_string(),
            time_label: time_label.to_string(),
            avatar_url: None,
            unread,
            unread_count: u32::from(unread),
            muted: false,
            active: false,
            pinned: false,
        }
    }

    #[test]
    fn parses_vietnamese_and_english_relative_times() {
        assert_eq!(parse_relative_time_age_secs("Vài giây"), Some(5));
        assert_eq!(parse_relative_time_age_secs("Vài giây trước"), Some(5));
        assert_eq!(parse_relative_time_age_secs("· 1 phút"), Some(60));
        assert_eq!(parse_relative_time_age_secs("5 phút trước"), Some(300));
        assert_eq!(parse_relative_time_age_secs("2m ago"), Some(120));
        assert_eq!(parse_relative_time_age_secs("38 phút"), Some(38 * 60));
        assert_eq!(parse_relative_time_age_secs("2 giờ"), Some(7_200));
        assert_eq!(parse_relative_time_age_secs("Hôm qua"), Some(86_400));
        assert_eq!(parse_relative_time_age_secs("6 ngày"), Some(6 * 86_400));
        assert_eq!(parse_relative_time_age_secs("2w"), Some(14 * 86_400));
        assert_eq!(parse_relative_time_age_secs("T4"), Some(3 * 86_400));
        assert_eq!(parse_relative_time_age_secs("18:38"), Some(1_800));
        assert_eq!(parse_relative_time_age_secs("99:99"), None);
        assert_eq!(parse_relative_time_age_secs("24:00"), None);
        assert_eq!(parse_relative_time_age_secs("12/11"), Some(14 * 86_400));
        assert_eq!(parse_relative_time_age_secs("unknown"), None);
    }

    #[test]
    fn merges_and_sorts_messenger_and_zalo_deterministically() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/1", "Tung", "ok", "20 phút", false),
                raw("/messages/t/2", "An", "hi", "2 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![
                raw("z-1", "Phuong Thao", "Goi dien", "2 phút", true),
                raw("z-2", "My Docs", "file.zip", "6 ngày", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );

        let snap = agg.build_snapshot(ServiceId::Messenger, 0, 1);
        let titles: Vec<&str> = snap.threads.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["Phuong Thao", "Tung", "An", "My Docs"]);
    }

    #[test]
    fn bumps_thread_to_top_on_snippet_or_unread_change_without_jitter() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/1", "Alice", "old 1", "1 giờ", false),
                raw("/messages/t/2", "Bob", "old 2", "1 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![raw("z-1", "Zalo User", "hello", "10 phút", false)],
            ServiceFeedStatus::Ready,
            t0,
        );

        let before = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        assert_eq!(before.threads[0].title, "Zalo User");
        assert_eq!(before.threads[1].title, "Alice");
        assert_eq!(before.threads[2].title, "Bob");

        // Poll again with unchanged data -> zero jitter in exact sort_ms order.
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/1", "Alice", "old 1", "1 giờ", false),
                raw("/messages/t/2", "Bob", "old 2", "1 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 5_000,
        );
        let stable = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        assert_eq!(stable.threads[0].title, "Zalo User");
        assert_eq!(stable.threads[1].title, "Alice");
        assert_eq!(stable.threads[2].title, "Bob");

        // Bob sends a brand new message -> monotonic clock stamps now_ms and jumps Bob to #1!
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/2", "Bob", "new urgent msg!", "1 phút", true),
                raw("/messages/t/1", "Alice", "old 1", "1 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 10_000,
        );
        let after = agg.build_snapshot(ServiceId::Messenger, 1, 0);
        assert_eq!(after.threads[0].title, "Bob");
        assert_eq!(after.threads[0].sort_ms, t0 + 10_000);
    }

    #[test]
    fn sanitizes_avatar_urls_and_clamps_field_lengths() {
        assert_eq!(
            sanitize_avatar_url(ServiceId::Messenger, "javascript:alert(1)"),
            None
        );
        assert_eq!(
            sanitize_avatar_url(ServiceId::Messenger, "http://scontent.fbcdn.net/a.jpg"),
            None
        );
        assert_eq!(
            sanitize_avatar_url(ServiceId::Messenger, "data:image/png;base64,abc"),
            None
        );
        assert_eq!(
            sanitize_avatar_url(ServiceId::Messenger, "https://evil.example.com/pixel.png"),
            None
        );
        assert_eq!(
            sanitize_avatar_url(ServiceId::Messenger, "https://s120-ava-talk.zadn.vn/a.jpg"),
            None
        );
        assert_eq!(
            sanitize_avatar_url(ServiceId::Messenger, "https://scontent.fbcdn.net/v/a.jpg?x=1"),
            Some("https://scontent.fbcdn.net/v/a.jpg?x=1".to_string())
        );
        assert_eq!(
            sanitize_avatar_url(
                ServiceId::Messenger,
                "https://scontent.cdninstagram.com/v/ig.jpg"
            ),
            Some("https://scontent.cdninstagram.com/v/ig.jpg".to_string())
        );
        assert_eq!(
            sanitize_avatar_url(ServiceId::Zalo, "https://s120-ava-talk.zadn.vn/a.jpg"),
            Some("https://s120-ava-talk.zadn.vn/a.jpg".to_string())
        );
        assert_eq!(
            sanitize_avatar_url(ServiceId::Zalo, "https://evil-zadn.vn/a.jpg"),
            None
        );

        let mut agg = UnifiedAggregator::new();
        let long_title = "A".repeat(300);
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![RawThreadItem {
                id: "/messages/t/99".to_string(),
                title: format!("\u{202E}{long_title}\n\t"),
                snippet: "hello\r\nworld".to_string(),
                time_label: "1 phút".to_string(),
                avatar_url: Some("javascript:alert(1)".to_string()),
                unread: false,
                unread_count: 0,
                muted: false,
                active: false,
                pinned: false,
            }],
            ServiceFeedStatus::Ready,
            1_800_000_000_000,
        );
        let snap = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        assert_eq!(snap.threads.len(), 1);
        assert_eq!(snap.threads[0].title.chars().count(), MAX_TITLE_CHARS);
        assert!(!snap.threads[0].title.contains('\u{202E}'));
        assert_eq!(snap.threads[0].snippet, "hello world");
        assert_eq!(snap.threads[0].avatar_url, None);
    }

    #[test]
    fn caps_threads_per_service_to_max_limit() {
        let mut agg = UnifiedAggregator::new();
        let many: Vec<RawThreadItem> = (0..60)
            .map(|i| raw(&format!("z-{i}"), &format!("Chat {i}"), "hi", "1 phút", false))
            .collect();
        agg.update_threads_at(
            ServiceId::Zalo,
            many,
            ServiceFeedStatus::Ready,
            1_800_000_000_000,
        );
        let snap = agg.build_snapshot(ServiceId::Zalo, 0, 0);
        assert_eq!(snap.threads.len(), MAX_THREADS_PER_SERVICE);
    }

    #[test]
    fn holds_active_override_through_stale_inflight_snapshot_grace_window() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        let mut a = raw("/messages/t/a", "Alice", "hi", "1 phút", false);
        a.active = true;
        let b = raw("/messages/t/b", "Bob", "yo", "2 phút", false);
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![a.clone(), b.clone()],
            ServiceFeedStatus::Ready,
            t0,
        );

        agg.set_active_selection_at(ServiceId::Messenger, "/messages/t/b".to_string(), t0 + 100);

        // Stale snapshot arrives 200ms later still reporting Alice active -> Bob stays selected!
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![a.clone(), b.clone()],
            ServiceFeedStatus::Ready,
            t0 + 300,
        );
        let during_grace = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        let active_id = during_grace
            .threads
            .iter()
            .find(|t| t.active)
            .map(|t| t.id.as_str());
        assert_eq!(active_id, Some("/messages/t/b"));

        // After 800ms grace window, native DOM selection takes over cleanly.
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![a, b],
            ServiceFeedStatus::Ready,
            t0 + 1_200,
        );
        let after_grace = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        let active_id_after = after_grace
            .threads
            .iter()
            .find(|t| t.active)
            .map(|t| t.id.as_str());
        assert_eq!(active_id_after, Some("/messages/t/a"));
    }

    #[test]
    fn never_live_bumps_old_thread_above_recent_threads() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/1", "Recent", "hi", "20 phút", false),
                raw("/messages/t/2", "Hourly", "ok", "1 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );

        // Old 4-day thread appears at index 2 (e.g., pinned or unread hydrated late) -> must NOT jump above 1 giờ!
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/1", "Recent", "hi", "20 phút", false),
                raw("/messages/t/2", "Hourly", "ok", "1 giờ", false),
                raw("/messages/t/3", "Old Pinned", "sent a photo", "4 ngày", true),
            ],
            ServiceFeedStatus::Ready,
            t0 + 2_000,
        );
        // Even if its snippet text reformats while timestamp is still "4 ngày", it must stay sorted at 4 ngày.
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/1", "Recent", "hi", "20 phút", false),
                raw("/messages/t/2", "Hourly", "ok", "1 giờ", false),
                raw("/messages/t/3", "Old Pinned", "Ana đã gửi 1 ảnh.", "4 ngày", true),
            ],
            ServiceFeedStatus::Ready,
            t0 + 4_000,
        );

        let snap = agg.build_snapshot(ServiceId::Messenger, 1, 0);
        let titles: Vec<&str> = snap.threads.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["Recent", "Hourly", "Old Pinned"]);
    }

    #[test]
    fn bumps_new_zalo_message_below_pinned_row_to_unified_top() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        let mut pinned_docs = raw("z-docs", "My Documents", "file.zip", "6 ngày", false);
        pinned_docs.pinned = true;

        agg.update_threads_at(
            ServiceId::Messenger,
            vec![raw("/messages/t/1", "Phan Thanh Tài", "bắt đi ngủ", "25 phút", false)],
            ServiceFeedStatus::Ready,
            t0,
        );
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![
                pinned_docs.clone(),
                raw("z-thao", "Phương Thảo", "Cuộc gọi thoại đến", "1 giờ", false),
                raw("z-khoa", "KHOA SHOPEE", "Deal cũ", "2 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );

        // Muted group KHOA SHOPEE gets a new message and moves to index 1 (right under pinned row 0).
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![
                pinned_docs,
                raw("z-khoa", "KHOA SHOPEE", "Deal mới vừa lên", "vài giây", false),
                raw("z-thao", "Phương Thảo", "Cuộc gọi thoại đến", "1 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 10_000,
        );

        let snap = agg.build_snapshot(ServiceId::Zalo, 0, 0);
        let titles: Vec<&str> = snap.threads.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["KHOA SHOPEE", "Phan Thanh Tài", "Phương Thảo", "My Documents"]
        );
    }

    #[test]
    fn places_away_new_message_accurately_between_live_and_older_threads() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/1", "Phan Thanh Tài", "bắt đi ngủ", "25 phút", false),
                raw("/messages/t/2", "Huynh Đệ", "tin cũ", "45 phút", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![raw("z-1", "Phương Thảo", "Alo mới", "1 phút", true)],
            ServiceFeedStatus::Ready,
            t0 + 5 * 60_000,
        );

        // Returning 5m later: Huynh Đệ moved to #1 on Messenger with a 4-minute-old message.
        // It must jump above Phan Thanh Tài (30 phút) while staying below Phương Thảo (1 phút).
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/2", "Huynh Đệ", "tin mới 4p trước", "4 phút", false),
                raw("/messages/t/1", "Phan Thanh Tài", "bắt đi ngủ", "30 phút", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 5 * 60_000,
        );

        let snap = agg.build_snapshot(ServiceId::Messenger, 0, 1);
        let titles: Vec<&str> = snap.threads.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["Phương Thảo", "Huynh Đệ", "Phan Thanh Tài"]);
    }

    #[test]
    fn preserves_within_service_monotonic_order_in_same_time_bucket() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        // Initially B is above A in Messenger.
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/b", "Tung Nguyen", "ok", "1 giờ", false),
                raw("/messages/t/a", "Phuong Thao", "file", "1 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );

        // Later Messenger orders Phuong Thao above Tung Nguyen in the same "1 giờ" bucket.
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/a", "Phuong Thao", "file", "1 giờ", false),
                raw("/messages/t/b", "Tung Nguyen", "ok", "1 giờ", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 60_000,
        );

        let snap = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        let titles: Vec<&str> = snap.threads.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["Phuong Thao", "Tung Nguyen"]);
    }

    #[test]
    fn gates_stale_cross_service_active_override_and_clears_cleanly() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        let mut msg_a = raw("/messages/t/a", "Alice", "hi", "2 phút", false);
        msg_a.active = true;
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![msg_a],
            ServiceFeedStatus::Ready,
            t0,
        );
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![raw("z-1", "Zalo Friend", "yo", "1 phút", false)],
            ServiceFeedStatus::Ready,
            t0,
        );

        // User clicked Zalo Friend in Unified -> override points to Zalo.
        agg.set_active_selection_at(ServiceId::Zalo, "z-1".to_string(), t0 + 100);
        let zalo_snap = agg.build_snapshot(ServiceId::Zalo, 0, 0);
        assert_eq!(
            zalo_snap.threads.iter().find(|t| t.active).map(|t| t.id.as_str()),
            Some("z-1")
        );

        // Even before explicit clear, switching active_service to Messenger must NOT keep Zalo highlighted.
        let msg_snap = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        assert_eq!(
            msg_snap.threads.iter().find(|t| t.active).map(|t| t.id.as_str()),
            Some("/messages/t/a")
        );

        agg.clear_active_override();
        // Immediate native Zalo snapshot within 800ms grace window takes effect because override was cleared.
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![raw("z-1", "Zalo Friend", "yo", "1 phút", false)],
            ServiceFeedStatus::Ready,
            t0 + 150,
        );
        let zalo_after_clear = agg.build_snapshot(ServiceId::Zalo, 0, 0);
        assert!(zalo_after_clear.threads.iter().all(|t| !t.active));
    }

    #[test]
    fn places_brand_new_unread_top_thread_with_pending_timestamp_at_top() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        agg.update_threads_at(
            ServiceId::Messenger,
            vec![raw("/messages/t/1", "Existing", "old", "10 phút", false)],
            ServiceFeedStatus::Ready,
            t0,
        );

        // New unread thread appears at unpinned_index 0 before its relative timestamp renders.
        agg.update_threads_at(
            ServiceId::Messenger,
            vec![
                raw("/messages/t/new", "New Sender", "Chào anh!", "", true),
                raw("/messages/t/1", "Existing", "old", "10 phút", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 5_000,
        );

        let snap = agg.build_snapshot(ServiceId::Messenger, 1, 0);
        let titles: Vec<&str> = snap.threads.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["New Sender", "Existing"]);
    }

    #[test]
    fn bumps_zalo_clock_label_top_thread_above_recent_messenger_on_new_message() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        agg.update_threads_at(
            ServiceId::Messenger,
            vec![raw("/messages/t/1", "Messenger 2m", "tin cũ 2p", "2 phút", false)],
            ServiceFeedStatus::Ready,
            t0,
        );
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![
                raw("z-1", "Zalo Clock", "tin sáng nay", "11:42", false),
                raw("z-2", "Zalo Older", "hello", "10:15", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );

        let before = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        assert_eq!(before.threads[0].title, "Messenger 2m");

        // Zalo #1 receives a new message (snippet changed, clock label still "11:42") -> must jump to #1.
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![
                raw("z-1", "Zalo Clock", "tin mới vừa gửi!", "11:42", true),
                raw("z-2", "Zalo Older", "hello", "10:15", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 10_000,
        );
        let after_snippet = agg.build_snapshot(ServiceId::Messenger, 0, 1);
        assert_eq!(after_snippet.threads[0].title, "Zalo Clock");
        assert_eq!(after_snippet.threads[0].sort_ms, t0 + 10_000);

        // Next routine unchanged poll must NOT revert Zalo Clock back to 30m ago!
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![
                raw("z-1", "Zalo Clock", "tin mới vừa gửi!", "11:42", true),
                raw("z-2", "Zalo Older", "hello", "10:15", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 13_000,
        );
        let after_unchanged_poll = agg.build_snapshot(ServiceId::Messenger, 0, 1);
        assert_eq!(after_unchanged_poll.threads[0].title, "Zalo Clock");
        assert_eq!(after_unchanged_poll.threads[0].sort_ms, t0 + 10_000);

        // Time-only change ("11:42" -> "11:45") on Zalo #1 also stamps a fresh live sort_ms.
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![
                raw("z-1", "Zalo Clock", "tin mới vừa gửi!", "11:45", true),
                raw("z-2", "Zalo Older", "hello", "10:15", false),
            ],
            ServiceFeedStatus::Ready,
            t0 + 20_000,
        );
        let after_time_change = agg.build_snapshot(ServiceId::Messenger, 0, 1);
        assert_eq!(after_time_change.threads[0].title, "Zalo Clock");
        assert_eq!(after_time_change.threads[0].sort_ms, t0 + 20_000);
    }

    #[test]
    fn preserves_cached_threads_on_transient_empty_loading_snapshot_after_baseline() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        agg.update_threads_at(
            ServiceId::Zalo,
            vec![
                raw("z-1", "Zalo A", "hello", "1 phút", true),
                raw("z-2", "Zalo B", "world", "5 phút", false),
            ],
            ServiceFeedStatus::Ready,
            t0,
        );
        let before = agg.build_snapshot(ServiceId::Zalo, 0, 1);
        assert_eq!(before.threads.len(), 2);
        assert_eq!(before.zalo_status, ServiceFeedStatus::Ready);

        // Transient empty Loading snapshot after baseline must NOT wipe cached threads.
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![],
            ServiceFeedStatus::Loading,
            t0 + 2_000,
        );
        let after_loading = agg.build_snapshot(ServiceId::Zalo, 0, 1);
        assert_eq!(after_loading.threads.len(), 2);
        assert_eq!(after_loading.threads[0].title, "Zalo A");
        assert_eq!(after_loading.zalo_status, ServiceFeedStatus::Ready);

        // Explicit Auth empty snapshot MUST still clear threads (e.g. logged out).
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![],
            ServiceFeedStatus::Auth,
            t0 + 4_000,
        );
        let after_auth = agg.build_snapshot(ServiceId::Zalo, 0, 0);
        assert!(after_auth.threads.is_empty());
        assert_eq!(after_auth.zalo_status, ServiceFeedStatus::Auth);

        // Re-entering Loading while logging back in after Auth must update status to Loading (not stay stuck on Auth).
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![],
            ServiceFeedStatus::Loading,
            t0 + 6_000,
        );
        let after_relogin_loading = agg.build_snapshot(ServiceId::Zalo, 0, 0);
        assert!(after_relogin_loading.threads.is_empty());
        assert_eq!(after_relogin_loading.zalo_status, ServiceFeedStatus::Loading);
    }

    #[test]
    fn does_not_bump_thread_when_relative_label_rolls_over_to_clock_without_new_message() {
        let mut agg = UnifiedAggregator::new();
        let t0 = 1_800_000_000_000u64;

        agg.update_threads_at(
            ServiceId::Messenger,
            vec![raw("/messages/t/1", "Messenger 2m", "tin mới 2p", "2 phút", false)],
            ServiceFeedStatus::Ready,
            t0,
        );
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![raw("z-1", "Zalo Old", "tin cũ gần 1 tiếng", "59 phút", false)],
            ServiceFeedStatus::Ready,
            t0,
        );

        let before = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        assert_eq!(before.threads[0].title, "Messenger 2m");

        // Zalo rolls "59 phút" -> "10:50" with identical snippet and unread=false -> must NOT jump above Messenger 2m!
        agg.update_threads_at(
            ServiceId::Zalo,
            vec![raw("z-1", "Zalo Old", "tin cũ gần 1 tiếng", "10:50", false)],
            ServiceFeedStatus::Ready,
            t0 + 10_000,
        );
        let after = agg.build_snapshot(ServiceId::Messenger, 0, 0);
        assert_eq!(after.threads[0].title, "Messenger 2m");
        assert_eq!(after.threads[1].title, "Zalo Old");
    }
}
