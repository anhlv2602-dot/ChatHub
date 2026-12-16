pub mod db;
pub mod export;
pub mod import_fb;
pub mod media;
pub mod text;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use wry::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use wry::http::{Response, StatusCode};

use crate::archive::db::{
    ArchiveDb, ArchiveSettings, ArchiveStats, BlacklistEntry, IncomingArchiveBatch,
    PendingMediaJob, SearchQuery, SearchResultsPage, ThreadArchiveHint, ThreadMessagesPage,
    ThreadSummary,
};
use crate::archive::export::{export_archive_to_file, ExportFormat, ExportReport, ExportScope};
use crate::archive::import_fb::{import_facebook_paths, ImportFbProgress, ImportFbReport};
use crate::archive::media::{default_archive_root_dir, is_valid_sha256_hex, MediaStore};
use crate::service::ServiceId;

pub const ARCHIVE_PROTOCOL_SCHEME: &str = "chathub-archive";
pub const ARCHIVE_VIEWER_URL: &str = "chathub-archive://localhost/archive.html";
pub const MAX_ARCHIVE_VIEWER_IPC_BODY_BYTES: usize = 16 * 1024;
const MAX_QUEUED_ARCHIVE_MEDIA_JOBS: usize = 512;
const DEFAULT_MAX_CONCURRENT_ARCHIVE_MEDIA: usize = 2;

pub fn is_archive_ipc_origin_allowed(uri: &str) -> bool {
    let Ok(parsed) = url::Url::parse(uri) else {
        return false;
    };
    parsed.scheme() == ARCHIVE_PROTOCOL_SCHEME
        && parsed.host_str() == Some("localhost")
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.path() == "/archive.html"
}

fn plain_archive_response(
    status: StatusCode,
    body: &'static [u8],
) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .body(Cow::Borrowed(body))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(body)))
}

/// Strictly serves `/archive.html` and validated `/media/<64-hex>` images from `media_store`.
/// Rejects any non-`localhost` host (`403`), non-64-hex IDs / traversal (`400`), and missing files (`404`).
pub fn build_archive_protocol_response(
    host: Option<&str>,
    uri_path: &str,
    archive_html: &str,
    media_store: &MediaStore,
) -> Response<Cow<'static, [u8]>> {
    if host != Some("localhost") {
        return plain_archive_response(StatusCode::FORBIDDEN, b"forbidden");
    }

    if uri_path == "/archive.html" {
        return Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, "text/html; charset=utf-8")
            .header(CACHE_CONTROL, "no-store")
            .body(Cow::Owned(archive_html.as_bytes().to_vec()))
            .unwrap_or_else(|_| plain_archive_response(StatusCode::INTERNAL_SERVER_ERROR, b"error"));
    }

    if let Some(sha) = uri_path.strip_prefix("/media/") {
        if !is_valid_sha256_hex(sha) {
            return plain_archive_response(StatusCode::BAD_REQUEST, b"invalid media hash");
        }
        let Some((path, mime)) = media_store.resolve_by_sha256(sha) else {
            return plain_archive_response(StatusCode::NOT_FOUND, b"media not found");
        };
        let Ok(bytes) = fs::read(&path) else {
            return plain_archive_response(StatusCode::NOT_FOUND, b"missing media");
        };
        return Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, mime)
            .header(CACHE_CONTROL, "private, max-age=86400")
            .header("X-Content-Type-Options", "nosniff")
            .body(Cow::Owned(bytes))
            .unwrap_or_else(|_| plain_archive_response(StatusCode::INTERNAL_SERVER_ERROR, b"error"));
    }

    plain_archive_response(StatusCode::NOT_FOUND, b"not found")
}

#[derive(Debug, Clone)]
pub struct ArchiveMediaJob {
    pub job_id: u64,
    pub service: ServiceId,
    pub url: String,
}

/// Priority-aware background media download scheduler:
/// - Caps concurrent background `WKDownload` jobs at 1–2 (`max_concurrent`)
/// - Immediately yields whenever a user-initiated `ImageViewer` preview or file download is active
/// - Deduplicates URLs and supports per-service cancellation on logout.
pub struct ArchiveMediaQueue {
    max_concurrent: usize,
    next_job_id: u64,
    pending: VecDeque<(ServiceId, String)>,
    pending_keys: HashSet<(ServiceId, String)>,
    in_flight: HashMap<u64, (ServiceId, String)>,
    in_flight_keys: HashSet<(ServiceId, String)>,
    active_user_previews: usize,
    active_user_downloads: usize,
}

impl ArchiveMediaQueue {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            max_concurrent: max_concurrent.clamp(1, 2),
            next_job_id: 0,
            pending: VecDeque::new(),
            pending_keys: HashSet::new(),
            in_flight: HashMap::new(),
            in_flight_keys: HashSet::new(),
            active_user_previews: 0,
            active_user_downloads: 0,
        }
    }

    pub fn enqueue(&mut self, job: PendingMediaJob) -> bool {
        let key = (job.service, job.url);
        if self.in_flight_keys.contains(&key) || self.pending_keys.contains(&key) {
            return false;
        }
        if self.pending.len() >= MAX_QUEUED_ARCHIVE_MEDIA_JOBS {
            if let Some(dropped) = self.pending.pop_front() {
                self.pending_keys.remove(&dropped);
            }
        }
        self.pending_keys.insert(key.clone());
        self.pending.push_back(key);
        true
    }

    pub fn set_user_preview_busy(&mut self, delta: isize) {
        if delta >= 0 {
            self.active_user_previews = self.active_user_previews.saturating_add(delta as usize);
        } else {
            self.active_user_previews = self
                .active_user_previews
                .saturating_sub(delta.unsigned_abs());
        }
    }

    pub fn set_user_download_busy(&mut self, delta: isize) {
        if delta >= 0 {
            self.active_user_downloads = self.active_user_downloads.saturating_add(delta as usize);
        } else {
            self.active_user_downloads = self
                .active_user_downloads
                .saturating_sub(delta.unsigned_abs());
        }
    }

    pub fn is_yielding_to_user(&self) -> bool {
        self.active_user_previews > 0 || self.active_user_downloads > 0
    }

    pub fn pop_next_dispatchable(&mut self) -> Option<ArchiveMediaJob> {
        if self.is_yielding_to_user() || self.in_flight.len() >= self.max_concurrent {
            return None;
        }
        let (service, url) = self.pending.pop_front()?;
        let key = (service, url.clone());
        self.pending_keys.remove(&key);

        self.next_job_id = self.next_job_id.wrapping_add(1).max(1);
        let job_id = self.next_job_id;
        self.in_flight_keys.insert(key.clone());
        self.in_flight.insert(job_id, key);
        Some(ArchiveMediaJob {
            job_id,
            service,
            url,
        })
    }

    pub fn complete_job(&mut self, job_id: u64) -> Option<(ServiceId, String)> {
        let entry = self.in_flight.remove(&job_id)?;
        self.in_flight_keys.remove(&entry);
        Some(entry)
    }

    pub fn clear_service(&mut self, service: ServiceId) {
        self.pending.retain(|(svc, _)| *svc != service);
        self.pending_keys.retain(|(svc, _)| *svc != service);
    }

    pub fn clear_all_pending(&mut self) {
        self.pending.clear();
        self.pending_keys.clear();
    }

    #[cfg(test)]
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    #[cfg(test)]
    pub fn in_flight_len(&self) -> usize {
        self.in_flight.len()
    }
}

impl Default for ArchiveMediaQueue {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_CONCURRENT_ARCHIVE_MEDIA)
    }
}

#[derive(Debug)]
pub enum ArchiveCommand {
    IngestBatch(IncomingArchiveBatch),
    FinalizeDownloadedMedia {
        service: ServiceId,
        url: String,
        temp_path: PathBuf,
    },
    MarkMediaDownloadFailed {
        service: ServiceId,
        url: String,
    },
    TouchMedia {
        sha256: String,
    },
    QueryThreads {
        request_id: u64,
        service: Option<ServiceId>,
        filter_text: Option<String>,
        limit: usize,
        offset: usize,
    },
    QueryMessages {
        request_id: u64,
        thread_pk: i64,
        limit: usize,
        before_id: Option<i64>,
        around_id: Option<i64>,
    },
    GetThreadArchiveHint {
        service: ServiceId,
        thread_key: String,
        thread_title: Option<String>,
    },
    ResolveAndQueryMessages {
        request_id: u64,
        service: ServiceId,
        thread_key: String,
        thread_title: Option<String>,
        limit: usize,
        around_id: Option<i64>,
    },
    Search {
        request_id: u64,
        query: SearchQuery,
    },
    SearchUnified {
        request_id: u64,
        query: SearchQuery,
    },
    GetStats,
    UpdateSettings {
        settings: ArchiveSettings,
    },
    SetBlacklist {
        service: ServiceId,
        thread_key: String,
        title: String,
        blocked: bool,
    },
    ListBlacklist,
    DeleteThread {
        thread_pk: i64,
    },
    WipeAll,
    ImportFbPaths {
        paths: Vec<PathBuf>,
        tz_offset_mins: i32,
    },
    ExportArchive {
        scope: ExportScope,
        format: ExportFormat,
        dest_path: PathBuf,
    },
    ExportThreadByKey {
        service: ServiceId,
        thread_key: String,
        thread_title: Option<String>,
        format: ExportFormat,
        dest_path: PathBuf,
    },
    RequestServiceConfigs,
    LoadPendingMedia {
        limit: usize,
    },
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum ArchiveEvent {
    BatchIngested {
        thread_pk: Option<i64>,
        changed_count: usize,
        pending_media: Vec<PendingMediaJob>,
    },
    MediaStored {
        updated_messages: usize,
    },
    PendingMediaLoaded(Vec<PendingMediaJob>),
    ServiceArchiveConfig {
        media_enabled: bool,
        media_max_bytes: u64,
        messenger_excluded: Vec<String>,
        zalo_excluded: Vec<String>,
    },
    ThreadArchiveHint(ThreadArchiveHint),
    ThreadsLoaded {
        request_id: u64,
        threads: Vec<ThreadSummary>,
    },
    MessagesLoaded {
        request_id: u64,
        page: ThreadMessagesPage,
    },
    ResolvedThreadNotFound {
        request_id: u64,
        service: ServiceId,
        thread_key: String,
        title: String,
    },
    SearchResults {
        request_id: u64,
        page: SearchResultsPage,
    },
    UnifiedSearchResults {
        request_id: u64,
        query: String,
        page: SearchResultsPage,
    },
    StatsLoaded(ArchiveStats),
    SettingsUpdated(ArchiveStats),
    BlacklistUpdated {
        list: Vec<BlacklistEntry>,
        stats: ArchiveStats,
    },
    BlacklistLoaded(Vec<BlacklistEntry>),
    ThreadDeleted {
        thread_pk: i64,
        stats: ArchiveStats,
    },
    ArchiveWiped(ArchiveStats),
    ImportProgress(ImportFbProgress),
    ImportCompleted {
        report: ImportFbReport,
        stats: ArchiveStats,
    },
    ExportCompleted(ExportReport),
    Error(String),
}

pub struct ArchiveWorkerHandle {
    tx: Sender<ArchiveCommand>,
    media_store: MediaStore,
    join_handle: Option<JoinHandle<()>>,
    ephemeral_dir: Option<PathBuf>,
}

impl ArchiveWorkerHandle {
    pub fn spawn_default<F>(on_event: F) -> Result<Self, String>
    where
        F: Fn(ArchiveEvent) + Send + 'static,
    {
        let root = default_archive_root_dir()?;
        let db_path = root.join("archive.db");
        let media_dir = root.join("archive_media");
        let media_store = MediaStore::new(media_dir);
        media_store.ensure_dirs()?;
        media_store.cleanup_tmp_dir();

        let (tx, rx) = mpsc::channel::<ArchiveCommand>();
        let worker_media = media_store.clone();
        let join_handle = thread::Builder::new()
            .name("chathub-archive".to_string())
            .spawn(move || {
                let db = match ArchiveDb::open_file(&db_path) {
                    Ok(db) => db,
                    Err(err) => {
                        on_event(ArchiveEvent::Error(err));
                        return;
                    }
                };
                run_worker_loop(db, worker_media, rx, on_event);
            })
            .map_err(|e| format!("failed spawning archive worker thread: {e}"))?;

        Ok(Self {
            tx,
            media_store,
            join_handle: Some(join_handle),
            ephemeral_dir: None,
        })
    }

    /// Isolated in-memory SQLite + ephemeral temp media directory used by `--smoke-test`
    /// so smoke tests NEVER touch `~/Library/Application Support/ChatHub/`.
    pub fn spawn_in_memory<F>(on_event: F) -> Result<Self, String>
    where
        F: Fn(ArchiveEvent) + Send + 'static,
    {
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_root = std::env::temp_dir().join(format!("chathub-smoke-archive-{pid}-{nanos}"));
        let media_store = MediaStore::new(temp_root.join("archive_media"));
        media_store.ensure_dirs()?;

        let (tx, rx) = mpsc::channel::<ArchiveCommand>();
        let worker_media = media_store.clone();
        let join_handle = thread::Builder::new()
            .name("chathub-archive-smoke".to_string())
            .spawn(move || {
                let db = match ArchiveDb::open_in_memory() {
                    Ok(db) => db,
                    Err(err) => {
                        on_event(ArchiveEvent::Error(err));
                        return;
                    }
                };
                run_worker_loop(db, worker_media, rx, on_event);
            })
            .map_err(|e| format!("failed spawning smoke archive worker: {e}"))?;

        Ok(Self {
            tx,
            media_store,
            join_handle: Some(join_handle),
            ephemeral_dir: Some(temp_root),
        })
    }

    pub fn media_store(&self) -> &MediaStore {
        &self.media_store
    }

    pub fn send(&self, cmd: ArchiveCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn shutdown_and_join(&mut self) {
        let _ = self.tx.send(ArchiveCommand::Shutdown);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
        self.media_store.cleanup_tmp_dir();
        if let Some(ref dir) = self.ephemeral_dir {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

impl Drop for ArchiveWorkerHandle {
    fn drop(&mut self) {
        self.shutdown_and_join();
    }
}

fn emit_service_configs<F>(db: &ArchiveDb, on_event: &F)
where
    F: Fn(ArchiveEvent),
{
    let settings = db.get_settings();
    let media_enabled = settings.media_save_enabled && settings.media_max_bytes > 0;
    on_event(ArchiveEvent::ServiceArchiveConfig {
        media_enabled,
        media_max_bytes: settings.media_max_bytes,
        messenger_excluded: db.blacklisted_keys_for_service(ServiceId::Messenger),
        zalo_excluded: db.blacklisted_keys_for_service(ServiceId::Zalo),
    });
}

fn resolve_thread_for_key_or_title(
    db: &ArchiveDb,
    service: ServiceId,
    thread_key: &str,
    thread_title: Option<&str>,
) -> Result<Option<ThreadSummary>, String> {
    if let Some(found) = db.find_thread_by_key(service, thread_key)? {
        return Ok(Some(found));
    }
    if let Some(title) = thread_title.map(str::trim).filter(|t| !t.is_empty()) {
        return db.find_thread_by_title(service, title);
    }
    Ok(None)
}

fn run_worker_loop<F>(
    mut db: ArchiveDb,
    media_store: MediaStore,
    rx: mpsc::Receiver<ArchiveCommand>,
    on_event: F,
) where
    F: Fn(ArchiveEvent) + Send + 'static,
{
    while let Ok(cmd) = rx.recv() {
        match cmd {
            ArchiveCommand::IngestBatch(batch) => match db.ingest_batch(&batch, &media_store) {
                Ok(res) => {
                    let changed_count = res.inserted_count.saturating_add(res.updated_count);
                    if !res.skipped_blacklisted
                        && (changed_count > 0 || !res.pending_media.is_empty())
                    {
                        let thread_pk = res.thread_pk;
                        on_event(ArchiveEvent::BatchIngested {
                            thread_pk,
                            changed_count,
                            pending_media: res.pending_media,
                        });
                        if changed_count > 0 {
                            if let Some(pk) = thread_pk {
                                if let Ok(hint) = db.get_thread_archive_hint_for_pk(
                                    batch.service,
                                    &batch.thread_key,
                                    pk,
                                ) {
                                    on_event(ArchiveEvent::ThreadArchiveHint(hint));
                                }
                            }
                        }
                    }
                }
                Err(err) => {
                    on_event(ArchiveEvent::Error(err));
                }
            },
            ArchiveCommand::FinalizeDownloadedMedia {
                service,
                url,
                temp_path,
            } => match media_store.finalize_downloaded_file(&temp_path) {
                Ok(stored) => match db.attach_downloaded_media(service, &url, &stored, &media_store)
                {
                    Ok(updated_messages) => {
                        on_event(ArchiveEvent::MediaStored { updated_messages });
                    }
                    Err(err) => {
                        on_event(ArchiveEvent::Error(err));
                    }
                },
                Err(_) => {
                    let _ = db.mark_media_download_failed(service, &url);
                }
            },
            ArchiveCommand::MarkMediaDownloadFailed { service, url } => {
                let _ = db.mark_media_download_failed(service, &url);
            }
            ArchiveCommand::TouchMedia { sha256 } => {
                if is_valid_sha256_hex(&sha256) {
                    db.touch_media(&sha256);
                }
            }
            ArchiveCommand::QueryThreads {
                request_id,
                service,
                filter_text,
                limit,
                offset,
            } => match db.list_threads(service, filter_text.as_deref(), limit, offset) {
                Ok(threads) => on_event(ArchiveEvent::ThreadsLoaded {
                    request_id,
                    threads,
                }),
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::QueryMessages {
                request_id,
                thread_pk,
                limit,
                before_id,
                around_id,
            } => match db.list_messages(thread_pk, limit, before_id, around_id) {
                Ok(page) => on_event(ArchiveEvent::MessagesLoaded { request_id, page }),
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::GetThreadArchiveHint {
                service,
                thread_key,
                thread_title,
            } => match db.get_thread_archive_hint(service, &thread_key) {
                Ok(hint) if hint.thread_pk.is_some() => {
                    on_event(ArchiveEvent::ThreadArchiveHint(hint));
                }
                Ok(empty_hint) => {
                    if let Some(title) = thread_title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                        match db.find_thread_by_title(service, title) {
                            Ok(Some(thread)) => {
                                match db.get_thread_archive_hint_for_pk(service, &thread_key, thread.id) {
                                    Ok(hint) => on_event(ArchiveEvent::ThreadArchiveHint(hint)),
                                    Err(message) => on_event(ArchiveEvent::Error(message)),
                                }
                            }
                            Ok(None) => on_event(ArchiveEvent::ThreadArchiveHint(empty_hint)),
                            Err(message) => on_event(ArchiveEvent::Error(message)),
                        }
                    } else {
                        on_event(ArchiveEvent::ThreadArchiveHint(empty_hint));
                    }
                }
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::ResolveAndQueryMessages {
                request_id,
                service,
                thread_key,
                thread_title,
                limit,
                around_id,
            } => match resolve_thread_for_key_or_title(
                &db,
                service,
                &thread_key,
                thread_title.as_deref(),
            ) {
                Ok(Some(thread)) => match db.list_messages(thread.id, limit, None, around_id) {
                    Ok(page) => on_event(ArchiveEvent::MessagesLoaded { request_id, page }),
                    Err(message) => on_event(ArchiveEvent::Error(message)),
                },
                Ok(None) => on_event(ArchiveEvent::ResolvedThreadNotFound {
                    request_id,
                    service,
                    thread_key,
                    title: thread_title.unwrap_or_default(),
                }),
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::Search { request_id, query } => match db.search_messages(&query) {
                Ok(page) => on_event(ArchiveEvent::SearchResults { request_id, page }),
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::SearchUnified { request_id, query } => {
                let raw_query = query.query.clone();
                match db.search_messages(&query) {
                    Ok(page) => on_event(ArchiveEvent::UnifiedSearchResults {
                        request_id,
                        query: raw_query,
                        page,
                    }),
                    Err(message) => on_event(ArchiveEvent::Error(message)),
                }
            }
            ArchiveCommand::GetStats => match db.get_stats() {
                Ok(stats) => on_event(ArchiveEvent::StatsLoaded(stats)),
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::UpdateSettings { settings } => {
                match db.update_settings(&settings, &media_store) {
                    Ok(_) => {
                        emit_service_configs(&db, &on_event);
                        match db.get_stats() {
                            Ok(stats) => on_event(ArchiveEvent::SettingsUpdated(stats)),
                            Err(message) => on_event(ArchiveEvent::Error(message)),
                        }
                    }
                    Err(message) => on_event(ArchiveEvent::Error(message)),
                }
            }
            ArchiveCommand::SetBlacklist {
                service,
                thread_key,
                title,
                blocked,
            } => match db.set_blacklist(service, &thread_key, &title, blocked) {
                Ok(()) => {
                    emit_service_configs(&db, &on_event);
                    match (db.list_blacklist(), db.get_stats()) {
                        (Ok(list), Ok(stats)) => {
                            on_event(ArchiveEvent::BlacklistUpdated { list, stats })
                        }
                        (Err(message), _) | (_, Err(message)) => {
                            on_event(ArchiveEvent::Error(message))
                        }
                    }
                }
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::ListBlacklist => match db.list_blacklist() {
                Ok(list) => on_event(ArchiveEvent::BlacklistLoaded(list)),
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::DeleteThread { thread_pk } => {
                match db.delete_thread(thread_pk, &media_store) {
                    Ok(_) => match db.get_stats() {
                        Ok(stats) => on_event(ArchiveEvent::ThreadDeleted { thread_pk, stats }),
                        Err(message) => on_event(ArchiveEvent::Error(message)),
                    },
                    Err(message) => on_event(ArchiveEvent::Error(message)),
                }
            }
            ArchiveCommand::WipeAll => match db.wipe_all(&media_store) {
                Ok(()) => match db.get_stats() {
                    Ok(stats) => on_event(ArchiveEvent::ArchiveWiped(stats)),
                    Err(message) => on_event(ArchiveEvent::Error(message)),
                },
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::ImportFbPaths {
                paths,
                tz_offset_mins,
            } => match import_facebook_paths(&mut db, &media_store, &paths, tz_offset_mins, |progress| {
                on_event(ArchiveEvent::ImportProgress(progress));
            }) {
                Ok(report) => match db.get_stats() {
                    Ok(stats) => on_event(ArchiveEvent::ImportCompleted { report, stats }),
                    Err(message) => on_event(ArchiveEvent::Error(message)),
                },
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::ExportArchive {
                scope,
                format,
                dest_path,
            } => match export_archive_to_file(&db, &media_store, &scope, format, &dest_path) {
                Ok(report) => on_event(ArchiveEvent::ExportCompleted(report)),
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::ExportThreadByKey {
                service,
                thread_key,
                thread_title,
                format,
                dest_path,
            } => match resolve_thread_for_key_or_title(
                &db,
                service,
                &thread_key,
                thread_title.as_deref(),
            ) {
                Ok(Some(thread)) => match export_archive_to_file(
                    &db,
                    &media_store,
                    &ExportScope::Thread(thread.id),
                    format,
                    &dest_path,
                ) {
                    Ok(report) => on_event(ArchiveEvent::ExportCompleted(report)),
                    Err(message) => on_event(ArchiveEvent::Error(message)),
                },
                Ok(None) => on_event(ArchiveEvent::Error(
                    "Đoạn chat hiện tại chưa có tin nhắn nào được lưu để xuất.".to_string(),
                )),
                Err(message) => on_event(ArchiveEvent::Error(message)),
            },
            ArchiveCommand::RequestServiceConfigs => {
                emit_service_configs(&db, &on_event);
            }
            ArchiveCommand::LoadPendingMedia { limit } => {
                let jobs = db.list_pending_media(limit);
                if !jobs.is_empty() {
                    on_event(ArchiveEvent::PendingMediaLoaded(jobs));
                }
            }
            ArchiveCommand::Shutdown => {
                let _ = db.checkpoint_truncate();
                media_store.cleanup_tmp_dir();
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_png() -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        buf.extend_from_slice(&13u32.to_be_bytes());
        buf.extend_from_slice(b"IHDR");
        buf.extend_from_slice(&80u32.to_be_bytes());
        buf.extend_from_slice(&80u32.to_be_bytes());
        buf.extend_from_slice(&[8, 6, 0, 0, 0]);
        buf
    }

    #[test]
    fn archive_protocol_and_origin_guards_block_traversal_and_wrong_host() {
        assert!(is_archive_ipc_origin_allowed(ARCHIVE_VIEWER_URL));
        assert!(!is_archive_ipc_origin_allowed("chathub-archive://evil.com/archive.html"));
        assert!(!is_archive_ipc_origin_allowed("chathub-archive://localhost/other.html"));
        assert!(!is_archive_ipc_origin_allowed("https://localhost/archive.html"));
        assert!(!is_archive_ipc_origin_allowed("about:blank"));

        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("chathub-proto-test-{pid}-{nanos}"));
        let store = MediaStore::new(dir.clone());
        let stored = store.store_bytes(&sample_png()).unwrap();

        assert_eq!(
            build_archive_protocol_response(Some("evil.com"), "/archive.html", "<html>", &store)
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            build_archive_protocol_response(Some("localhost"), "/archive.html", "<html>", &store)
                .status(),
            StatusCode::OK
        );
        assert_eq!(
            build_archive_protocol_response(
                Some("localhost"),
                "/media/../../etc/passwd",
                "<html>",
                &store
            )
            .status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            build_archive_protocol_response(
                Some("localhost"),
                "/media/abc%2fdef",
                "<html>",
                &store
            )
            .status(),
            StatusCode::BAD_REQUEST
        );
        let ok_resp = build_archive_protocol_response(
            Some("localhost"),
            &format!("/media/{}", stored.sha256),
            "<html>",
            &store,
        );
        assert_eq!(ok_resp.status(), StatusCode::OK);
        assert_eq!(
            ok_resp.headers().get("X-Content-Type-Options").and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn media_queue_yields_to_user_preview_and_limits_concurrency() {
        let mut q = ArchiveMediaQueue::new(2);
        assert!(q.enqueue(PendingMediaJob {
            service: ServiceId::Messenger,
            url: "https://scontent.fbcdn.net/v/1.jpg".to_string(),
        }));
        // Duplicate URL ignored
        assert!(!q.enqueue(PendingMediaJob {
            service: ServiceId::Messenger,
            url: "https://scontent.fbcdn.net/v/1.jpg".to_string(),
        }));
        assert!(q.enqueue(PendingMediaJob {
            service: ServiceId::Zalo,
            url: "https://f48-zpg-r.zdn.vn/2.jpg".to_string(),
        }));
        assert!(q.enqueue(PendingMediaJob {
            service: ServiceId::Messenger,
            url: "https://scontent.fbcdn.net/v/3.jpg".to_string(),
        }));

        // User preview busy -> yields completely
        q.set_user_preview_busy(1);
        assert!(q.pop_next_dispatchable().is_none());
        q.set_user_preview_busy(-1);

        // User download busy -> yields completely
        q.set_user_download_busy(1);
        assert!(q.pop_next_dispatchable().is_none());
        q.set_user_download_busy(-1);

        // Max 2 concurrent
        let j1 = q.pop_next_dispatchable().expect("job 1");
        let j2 = q.pop_next_dispatchable().expect("job 2");
        assert!(q.pop_next_dispatchable().is_none());
        assert_eq!(q.in_flight_len(), 2);
        assert_eq!(q.pending_len(), 1);

        // Logout clears Messenger pending jobs without touching Zalo
        q.clear_service(ServiceId::Messenger);
        assert_eq!(q.pending_len(), 0);

        assert!(q.complete_job(j1.job_id).is_some());
        assert!(q.complete_job(j2.job_id).is_some());
        assert_eq!(q.in_flight_len(), 0);
    }
}
