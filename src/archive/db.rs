use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::archive::media::{set_unix_mode, MediaStore, StoredMedia};
use crate::archive::text::{
    build_fts_query, compute_dedup_key, fold_vietnamese_search_text, is_recalled_placeholder,
    normalize_dom_date_time, normalized_from_exact_ms,
};
use crate::image_viewer::{decode_base64, strip_data_url_base64};
use crate::service::ServiceId;
use crate::url_guard::is_allowed_image_preview_url;

pub const DEFAULT_MEDIA_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GB
pub const MAX_BATCH_MESSAGES: usize = 200;
pub const MAX_MESSAGE_BODY_BYTES: usize = 16 * 1024;
const CURRENT_SCHEMA_VERSION: i32 = 1;

pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn clamp_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn clean_single_line(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max_chars)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveSettings {
    pub media_save_enabled: bool,
    pub media_max_bytes: u64,
}

impl Default for ArchiveSettings {
    fn default() -> Self {
        Self {
            media_save_enabled: true,
            media_max_bytes: DEFAULT_MEDIA_MAX_BYTES,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct IncomingArchiveMessage {
    pub platform_msg_id: Option<String>,
    #[serde(default)]
    pub sender: String,
    #[serde(default)]
    pub is_outgoing: bool,
    #[serde(default)]
    pub body: String,
    pub raw_date_header: Option<String>,
    pub raw_time_label: Option<String>,
    #[serde(default)]
    pub bucket_seq: u32,
    pub media_url: Option<String>,
    pub media_base64: Option<String>,
    #[serde(default)]
    pub is_recalled: bool,
}

#[derive(Debug, Clone)]
pub struct IncomingArchiveBatch {
    pub service: ServiceId,
    pub thread_key: String,
    pub thread_title: String,
    pub is_backfill: bool,
    pub captured_at_ms: i64,
    pub tz_offset_mins: i32,
    pub messages: Vec<IncomingArchiveMessage>,
}

#[derive(Debug, Clone)]
pub struct ImportedMessageInput {
    pub platform_msg_id: String,
    pub sender: String,
    pub is_outgoing: bool,
    pub body: String,
    pub sent_at_ms: i64,
    pub tz_offset_mins: i32,
    pub media: Option<StoredMedia>,
    pub is_recalled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PendingMediaJob {
    pub service: ServiceId,
    pub url: String,
}

#[derive(Debug, Clone, Default)]
pub struct IngestBatchResult {
    pub thread_pk: Option<i64>,
    pub inserted_count: usize,
    pub updated_count: usize,
    pub skipped_blacklisted: bool,
    pub pending_media: Vec<PendingMediaJob>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadSummary {
    pub id: i64,
    pub service: String,
    pub thread_key: String,
    pub title: String,
    pub last_message_at_ms: i64,
    pub last_preview: String,
    pub message_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadArchiveHint {
    pub service: String,
    pub thread_key: String,
    pub thread_pk: Option<i64>,
    pub total_count: i64,
    pub oldest_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveMessageRow {
    pub id: i64,
    pub thread_pk: i64,
    pub service: String,
    pub thread_key: String,
    pub thread_title: String,
    pub sender: String,
    pub is_outgoing: bool,
    pub body: String,
    pub sent_at_ms: i64,
    pub sent_date: String,
    pub time_label: String,
    pub source: String,
    pub media_sha256: Option<String>,
    pub media_ext: Option<String>,
    pub media_mime: Option<String>,
    pub media_width: Option<u32>,
    pub media_height: Option<u32>,
    pub media_status: String,
    pub is_recalled: bool,
    pub recalled_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadMessagesPage {
    pub thread: Option<ThreadSummary>,
    pub messages: Vec<ArchiveMessageRow>,
    pub has_more_older: bool,
    pub has_more_newer: bool,
    pub total_in_thread: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub query: String,
    pub service: Option<String>,
    pub thread_pk: Option<i64>,
    #[serde(default)]
    pub has_media: bool,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResultsPage {
    pub items: Vec<ArchiveMessageRow>,
    pub total_matched: i64,
    pub highlight_terms: Vec<String>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlacklistEntry {
    pub service: String,
    pub thread_key: String,
    pub title: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveStats {
    pub thread_count: i64,
    pub message_count: i64,
    pub media_count: i64,
    pub media_bytes: u64,
    pub db_bytes: u64,
    pub blacklist_count: i64,
    pub settings: ArchiveSettings,
}

fn harden_sqlite_sidecar_permissions(db_path: &Path) -> bool {
    set_unix_mode(db_path, 0o600);
    let mut wal_os = db_path.as_os_str().to_os_string();
    wal_os.push("-wal");
    let wal_path = PathBuf::from(wal_os);
    let wal_exists = wal_path.exists();
    if wal_exists {
        set_unix_mode(&wal_path, 0o600);
    }

    let mut shm_os = db_path.as_os_str().to_os_string();
    shm_os.push("-shm");
    let shm_path = PathBuf::from(shm_os);
    if shm_path.exists() {
        set_unix_mode(&shm_path, 0o600);
    }
    wal_exists
}

pub struct ArchiveDb {
    conn: Connection,
    db_path: Option<PathBuf>,
    sidecars_hardened: bool,
}

impl ArchiveDb {
    pub fn open_file(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create archive db dir: {e}"))?;
            set_unix_mode(parent, 0o700);
        }
        let conn = Connection::open(db_path).map_err(|e| format!("failed to open archive.db: {e}"))?;
        let mut db = Self {
            conn,
            db_path: Some(db_path.to_path_buf()),
            sidecars_hardened: false,
        };
        db.init_pragmas_and_schema()?;
        db.sidecars_hardened = harden_sqlite_sidecar_permissions(db_path);
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory()
            .map_err(|e| format!("failed to open in-memory archive db: {e}"))?;
        let mut db = Self {
            conn,
            db_path: None,
            sidecars_hardened: true,
        };
        db.init_pragmas_and_schema()?;
        Ok(db)
    }

    fn harden_sidecars_if_needed(&mut self) {
        if !self.sidecars_hardened {
            if let Some(ref p) = self.db_path {
                self.sidecars_hardened = harden_sqlite_sidecar_permissions(p);
            }
        }
    }

    fn init_pragmas_and_schema(&mut self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;
                 PRAGMA foreign_keys = ON;
                 PRAGMA temp_store = MEMORY;
                 PRAGMA busy_timeout = 5000;",
            )
            .map_err(|e| format!("failed setting SQLite PRAGMAs: {e}"))?;

        let user_version: i32 = self
            .conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))
            .map_err(|e| format!("failed reading user_version: {e}"))?;

        if user_version < CURRENT_SCHEMA_VERSION {
            self.conn
                .execute_batch(
                    "BEGIN;
                     CREATE TABLE IF NOT EXISTS threads (
                         id INTEGER PRIMARY KEY,
                         service TEXT NOT NULL,
                         thread_key TEXT NOT NULL,
                         title TEXT NOT NULL,
                         title_fold TEXT NOT NULL,
                         last_message_at_ms INTEGER NOT NULL DEFAULT 0,
                         last_preview TEXT NOT NULL DEFAULT '',
                         message_count INTEGER NOT NULL DEFAULT 0,
                         updated_at_ms INTEGER NOT NULL DEFAULT 0,
                         UNIQUE(service, thread_key)
                     );
                     CREATE INDEX IF NOT EXISTS idx_threads_recent
                         ON threads(last_message_at_ms DESC, id DESC);

                     CREATE TABLE IF NOT EXISTS media (
                         sha256 TEXT PRIMARY KEY,
                         ext TEXT NOT NULL,
                         mime TEXT NOT NULL,
                         size_bytes INTEGER NOT NULL,
                         width INTEGER,
                         height INTEGER,
                         rel_path TEXT NOT NULL,
                         source_url TEXT,
                         created_at_ms INTEGER NOT NULL,
                         last_accessed_at_ms INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_media_source_url ON media(source_url);
                     CREATE INDEX IF NOT EXISTS idx_media_lru
                         ON media(last_accessed_at_ms ASC, created_at_ms ASC);

                     CREATE TABLE IF NOT EXISTS messages (
                         id INTEGER PRIMARY KEY,
                         thread_pk INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                         service TEXT NOT NULL,
                         dedup_key TEXT NOT NULL UNIQUE,
                         platform_msg_id TEXT,
                         sender TEXT NOT NULL,
                         sender_fold TEXT NOT NULL,
                         thread_title_fold TEXT NOT NULL DEFAULT '',
                         is_outgoing INTEGER NOT NULL DEFAULT 0,
                         body TEXT NOT NULL,
                         body_fold TEXT NOT NULL,
                         sent_at_ms INTEGER NOT NULL,
                         sent_date TEXT NOT NULL,
                         time_label TEXT NOT NULL,
                         source TEXT NOT NULL,
                         media_sha256 TEXT REFERENCES media(sha256) ON DELETE SET NULL,
                         media_url_pending TEXT,
                         media_status TEXT NOT NULL DEFAULT 'none',
                         is_recalled INTEGER NOT NULL DEFAULT 0,
                         recalled_at_ms INTEGER,
                         created_at_ms INTEGER NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS idx_messages_thread_order
                         ON messages(thread_pk, sent_at_ms ASC, id ASC);
                     CREATE INDEX IF NOT EXISTS idx_messages_media_sha
                         ON messages(media_sha256);
                     CREATE INDEX IF NOT EXISTS idx_messages_media_pending
                         ON messages(media_status) WHERE media_status = 'pending';
                     CREATE INDEX IF NOT EXISTS idx_messages_sent_date
                         ON messages(sent_date);

                     CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                         body_fold,
                         sender_fold,
                         thread_title_fold,
                         content='messages',
                         content_rowid='id',
                         tokenize='unicode61 remove_diacritics 0'
                     );

                     CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
                         INSERT INTO messages_fts(rowid, body_fold, sender_fold, thread_title_fold)
                         VALUES (new.id, new.body_fold, new.sender_fold, new.thread_title_fold);
                     END;

                     CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
                         INSERT INTO messages_fts(messages_fts, rowid, body_fold, sender_fold, thread_title_fold)
                         VALUES ('delete', old.id, old.body_fold, old.sender_fold, old.thread_title_fold);
                     END;

                     CREATE TRIGGER IF NOT EXISTS messages_au
                     AFTER UPDATE OF body_fold, sender_fold, thread_title_fold ON messages BEGIN
                         INSERT INTO messages_fts(messages_fts, rowid, body_fold, sender_fold, thread_title_fold)
                         VALUES ('delete', old.id, old.body_fold, old.sender_fold, old.thread_title_fold);
                         INSERT INTO messages_fts(rowid, body_fold, sender_fold, thread_title_fold)
                         VALUES (new.id, new.body_fold, new.sender_fold, new.thread_title_fold);
                     END;

                     CREATE TABLE IF NOT EXISTS archive_blacklist (
                         service TEXT NOT NULL,
                         thread_key TEXT NOT NULL,
                         title TEXT NOT NULL,
                         created_at_ms INTEGER NOT NULL,
                         PRIMARY KEY(service, thread_key)
                     );

                     CREATE TABLE IF NOT EXISTS archive_settings (
                         key TEXT PRIMARY KEY,
                         value TEXT NOT NULL
                     );

                     INSERT OR IGNORE INTO archive_settings(key, value) VALUES ('media_save_enabled', '1');
                     INSERT OR IGNORE INTO archive_settings(key, value) VALUES ('media_max_bytes', '2147483648');

                     PRAGMA user_version = 1;
                     COMMIT;",
                )
                .map_err(|e| format!("failed applying archive schema v1: {e}"))?;
        }
        Ok(())
    }

    pub fn get_settings(&self) -> ArchiveSettings {
        let enabled = self
            .conn
            .query_row(
                "SELECT value FROM archive_settings WHERE key = 'media_save_enabled'",
                [],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .is_none_or(|v| v != "0");

        let max_bytes = self
            .conn
            .query_row(
                "SELECT value FROM archive_settings WHERE key = 'media_max_bytes'",
                [],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(DEFAULT_MEDIA_MAX_BYTES);

        ArchiveSettings {
            media_save_enabled: enabled,
            media_max_bytes: max_bytes,
        }
    }

    pub fn update_settings(
        &mut self,
        settings: &ArchiveSettings,
        media_store: &MediaStore,
    ) -> Result<ArchiveSettings, String> {
        let enabled_str = if settings.media_save_enabled { "1" } else { "0" };
        self.conn
            .execute(
                "INSERT INTO archive_settings(key, value) VALUES('media_save_enabled', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![enabled_str],
            )
            .map_err(|e| format!("failed saving media_save_enabled: {e}"))?;

        // Disabling automatic image saving keeps the previous media_max_bytes quota
        // untouched and never evicts images that were already archived locally.
        if settings.media_save_enabled {
            let max_bytes_str = settings.media_max_bytes.to_string();
            self.conn
                .execute(
                    "INSERT INTO archive_settings(key, value) VALUES('media_max_bytes', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![max_bytes_str],
                )
                .map_err(|e| format!("failed saving media_max_bytes: {e}"))?;

            self.enforce_media_quota(media_store)?;
        }
        Ok(self.get_settings())
    }

    pub fn is_blacklisted(&self, service: ServiceId, thread_key: &str) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM archive_blacklist WHERE service = ?1 AND thread_key = ?2",
                params![service.as_str(), thread_key.trim()],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn set_blacklist(
        &mut self,
        service: ServiceId,
        thread_key: &str,
        title: &str,
        blocked: bool,
    ) -> Result<(), String> {
        let tk = thread_key.trim();
        if tk.is_empty() {
            return Err("thread_key cannot be empty".to_string());
        }
        if blocked {
            let clean_title = clean_single_line(title, 120);
            self.conn
                .execute(
                    "INSERT INTO archive_blacklist(service, thread_key, title, created_at_ms)
                     VALUES(?1, ?2, ?3, ?4)
                     ON CONFLICT(service, thread_key) DO UPDATE SET title = excluded.title",
                    params![service.as_str(), tk, clean_title, now_epoch_ms()],
                )
                .map_err(|e| format!("failed adding blacklist entry: {e}"))?;
        } else {
            self.conn
                .execute(
                    "DELETE FROM archive_blacklist WHERE service = ?1 AND thread_key = ?2",
                    params![service.as_str(), tk],
                )
                .map_err(|e| format!("failed removing blacklist entry: {e}"))?;
        }
        Ok(())
    }

    pub fn list_blacklist(&self) -> Result<Vec<BlacklistEntry>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT service, thread_key, title, created_at_ms
                 FROM archive_blacklist
                 ORDER BY created_at_ms DESC",
            )
            .map_err(|e| format!("failed preparing blacklist query: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(BlacklistEntry {
                    service: row.get(0)?,
                    thread_key: row.get(1)?,
                    title: row.get(2)?,
                    created_at_ms: row.get(3)?,
                })
            })
            .map_err(|e| format!("failed querying blacklist: {e}"))?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(|e| format!("failed reading blacklist row: {e}"))?);
        }
        Ok(out)
    }

    pub fn blacklisted_keys_for_service(&self, service: ServiceId) -> Vec<String> {
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT thread_key FROM archive_blacklist WHERE service = ?1")
        else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![service.as_str()], |row| row.get::<_, String>(0))
        else {
            return Vec::new();
        };
        rows.flatten().collect()
    }

    /// Resolves or creates the `threads` row for `(service, thread_key)` inside a transaction.
    /// Returns `(thread_pk, title_fold, effective_thread_key, upgraded_from_key)`:
    /// - When a canonical key arrives and a unique `title:*` thread exists for the same `(service, title_fold)`,
    ///   upgrades that row in-place to the canonical key so the conversation is never split in two.
    /// - When a fallback `title:*` key arrives and a unique canonical thread already exists for `(service, title_fold)`,
    ///   reuses the canonical thread & key so messages deduplicate cleanly.
    fn upsert_thread_in_tx(
        tx: &rusqlite::Transaction<'_>,
        service: ServiceId,
        thread_key: &str,
        thread_title: &str,
        now_ms: i64,
    ) -> Result<(i64, String, String, Option<String>), String> {
        let svc = service.as_str();
        let tk = thread_key.trim();
        let clean_title = clean_single_line(thread_title, 128);
        let fallback_title = if clean_title.is_empty() {
            format!("{} ({tk})", service.display_name())
        } else {
            clean_title
        };
        let title_fold = fold_vietnamese_search_text(&fallback_title);

        let existing: Option<(i64, String, String)> = tx
            .query_row(
                "SELECT id, title, title_fold FROM threads WHERE service = ?1 AND thread_key = ?2",
                params![svc, tk],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|e| format!("failed querying thread: {e}"))?;

        if let Some((id, old_title, old_fold)) = existing {
            if !thread_title.trim().is_empty() && fallback_title != old_title {
                tx.execute(
                    "UPDATE threads SET title = ?1, title_fold = ?2, updated_at_ms = ?3 WHERE id = ?4",
                    params![&fallback_title, &title_fold, now_ms, id],
                )
                .map_err(|e| format!("failed updating thread title: {e}"))?;
                if title_fold != old_fold {
                    tx.execute(
                        "UPDATE messages SET thread_title_fold = ?1 WHERE thread_pk = ?2 AND thread_title_fold != ?1",
                        params![&title_fold, id],
                    )
                    .map_err(|e| format!("failed propagating thread_title_fold: {e}"))?;
                }
                return Ok((id, title_fold, tk.to_string(), None));
            }
            return Ok((id, old_fold, tk.to_string(), None));
        }

        if !title_fold.is_empty() {
            if !tk.starts_with("title:") {
                let title_fallback_key = format!("title:{title_fold}");
                let mut stmt = tx
                    .prepare(
                        "SELECT id, thread_key, title_fold
                         FROM threads
                         WHERE service = ?1
                           AND (thread_key = ?2 OR (thread_key LIKE 'title:%' AND title_fold = ?3))
                         LIMIT 2",
                    )
                    .map_err(|e| format!("failed preparing title-upgrade lookup: {e}"))?;
                let matches: Vec<(i64, String, String)> = stmt
                    .query_map(params![svc, &title_fallback_key, &title_fold], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    })
                    .map_err(|e| format!("failed querying title-upgrade lookup: {e}"))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("failed reading title-upgrade row: {e}"))?;
                drop(stmt);

                if matches.len() == 1 {
                    let (id, old_key, old_fold) = &matches[0];
                    tx.execute(
                        "UPDATE threads
                         SET thread_key = ?1, title = ?2, title_fold = ?3, updated_at_ms = ?4
                         WHERE id = ?5",
                        params![tk, &fallback_title, &title_fold, now_ms, id],
                    )
                    .map_err(|e| format!("failed upgrading title thread to canonical key: {e}"))?;
                    if title_fold != *old_fold {
                        tx.execute(
                            "UPDATE messages SET thread_title_fold = ?1 WHERE thread_pk = ?2 AND thread_title_fold != ?1",
                            params![&title_fold, id],
                        )
                        .map_err(|e| format!("failed propagating upgraded thread_title_fold: {e}"))?;
                    }
                    return Ok((*id, title_fold, tk.to_string(), Some(old_key.clone())));
                }
            } else {
                let mut stmt = tx
                    .prepare(
                        "SELECT id, thread_key, title_fold
                         FROM threads
                         WHERE service = ?1
                           AND thread_key NOT LIKE 'title:%'
                           AND title_fold = ?2
                         LIMIT 2",
                    )
                    .map_err(|e| format!("failed preparing canonical lookup for title key: {e}"))?;
                let matches: Vec<(i64, String, String)> = stmt
                    .query_map(params![svc, &title_fold], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    })
                    .map_err(|e| format!("failed querying canonical lookup for title key: {e}"))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("failed reading canonical lookup row: {e}"))?;
                drop(stmt);

                if matches.len() == 1 {
                    let (id, canonical_key, old_fold) = matches.into_iter().next().unwrap();
                    return Ok((id, old_fold, canonical_key, None));
                }
            }
        }

        tx.execute(
            "INSERT INTO threads(service, thread_key, title, title_fold, updated_at_ms)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![svc, tk, &fallback_title, &title_fold, now_ms],
        )
        .map_err(|e| format!("failed inserting thread: {e}"))?;
        let id = tx.last_insert_rowid();
        Ok((id, title_fold, tk.to_string(), None))
    }

    fn refresh_thread_summary_in_tx(
        tx: &rusqlite::Transaction<'_>,
        thread_pk: i64,
        now_ms: i64,
    ) -> Result<(), String> {
        let count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE thread_pk = ?1",
                params![thread_pk],
                |row| row.get(0),
            )
            .map_err(|e| format!("failed counting thread messages: {e}"))?;

        let latest: Option<(i64, String, Option<String>, bool)> = tx
            .query_row(
                "SELECT sent_at_ms, body, media_sha256, is_recalled
                 FROM messages
                 WHERE thread_pk = ?1
                 ORDER BY sent_at_ms DESC, id DESC
                 LIMIT 1",
                params![thread_pk],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get::<_, i64>(3)? != 0,
                    ))
                },
            )
            .optional()
            .map_err(|e| format!("failed reading latest message: {e}"))?;

        let (last_ms, preview) = match latest {
            Some((ms, body, media_sha, recalled)) => {
                let text = if !body.trim().is_empty() {
                    clean_single_line(&body, 140)
                } else if media_sha.is_some() {
                    "[Hình ảnh]".to_string()
                } else if recalled {
                    "[Tin nhắn đã thu hồi]".to_string()
                } else {
                    String::new()
                };
                (ms, text)
            }
            None => (0, String::new()),
        };

        tx.execute(
            "UPDATE threads
             SET last_message_at_ms = ?1, last_preview = ?2, message_count = ?3, updated_at_ms = ?4
             WHERE id = ?5",
            params![last_ms, preview, count, now_ms, thread_pk],
        )
        .map_err(|e| format!("failed updating thread summary: {e}"))?;
        Ok(())
    }

    fn upsert_media_row_in_tx(
        tx: &rusqlite::Transaction<'_>,
        stored: &StoredMedia,
        source_url: Option<&str>,
        now_ms: i64,
    ) -> Result<(), String> {
        tx.execute(
            "INSERT INTO media(
                 sha256, ext, mime, size_bytes, width, height, rel_path,
                 source_url, created_at_ms, last_accessed_at_ms
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
             ON CONFLICT(sha256) DO UPDATE SET
                 last_accessed_at_ms = excluded.last_accessed_at_ms,
                 source_url = COALESCE(media.source_url, excluded.source_url),
                 width = COALESCE(media.width, excluded.width),
                 height = COALESCE(media.height, excluded.height)",
            params![
                &stored.sha256,
                &stored.ext,
                &stored.mime,
                stored.size_bytes as i64,
                stored.width.map(i64::from),
                stored.height.map(i64::from),
                &stored.rel_path,
                source_url,
                now_ms,
            ],
        )
        .map_err(|e| format!("failed upserting media row: {e}"))?;
        Ok(())
    }

    /// Ingests a passive-capture or backfill batch from Messenger/Zalo DOM.
    pub fn ingest_batch(
        &mut self,
        batch: &IncomingArchiveBatch,
        media_store: &MediaStore,
    ) -> Result<IngestBatchResult, String> {
        let tk = batch.thread_key.trim();
        if tk.is_empty() || batch.messages.is_empty() {
            return Ok(IngestBatchResult::default());
        }
        if self.is_blacklisted(batch.service, tk) {
            return Ok(IngestBatchResult {
                skipped_blacklisted: true,
                ..Default::default()
            });
        }

        let settings = self.get_settings();
        let allow_media = settings.media_save_enabled && settings.media_max_bytes > 0;
        let now_ms = if batch.captured_at_ms > 0 {
            batch.captured_at_ms
        } else {
            now_epoch_ms()
        };
        let source = if batch.is_backfill {
            "backfill"
        } else {
            "passive"
        };

        // Decode any inline base64 images BEFORE opening the write transaction so file I/O
        // never holds a SQLite write lock.
        let mut decoded_inline: Vec<Option<StoredMedia>> =
            vec![None; batch.messages.len().min(MAX_BATCH_MESSAGES)];
        let mut stored_any_media = false;
        if allow_media {
            for (idx, msg) in batch.messages.iter().take(MAX_BATCH_MESSAGES).enumerate() {
                if let Some(raw_b64) = msg.media_base64.as_deref().filter(|s| !s.trim().is_empty())
                {
                    let stripped = strip_data_url_base64(raw_b64);
                    if let Ok(bytes) = decode_base64(stripped) {
                        if let Ok(stored) = media_store.store_bytes(&bytes) {
                            decoded_inline[idx] = Some(stored);
                            stored_any_media = true;
                        }
                    }
                }
            }
        }

        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("failed starting ingest transaction: {e}"))?;

        let (thread_pk, thread_title_fold, effective_tk, upgraded_from_key) =
            Self::upsert_thread_in_tx(&tx, batch.service, tk, &batch.thread_title, now_ms)?;

        // Collect candidate legacy `title:*` keys so messages initially captured before the
        // canonical thread key resolved are migrated in-place instead of duplicated.
        let mut legacy_keys: Vec<String> = Vec::new();
        if let Some(ref old_k) = upgraded_from_key {
            if old_k != &effective_tk {
                legacy_keys.push(old_k.clone());
            }
        }
        if !effective_tk.starts_with("title:") {
            if !thread_title_fold.is_empty() {
                let folded_k = format!("title:{thread_title_fold}");
                if folded_k != effective_tk && !legacy_keys.contains(&folded_k) {
                    legacy_keys.push(folded_k);
                }
            }
            let lower_title = clean_single_line(&batch.thread_title, 128).to_lowercase();
            if !lower_title.is_empty() {
                let raw_k = format!("title:{lower_title}");
                if raw_k != effective_tk && !legacy_keys.contains(&raw_k) {
                    legacy_keys.push(raw_k);
                }
            }
        }

        let mut inserted_count = 0usize;
        let mut updated_count = 0usize;
        let mut pending_set: HashSet<PendingMediaJob> = HashSet::new();

        for (idx, msg) in batch.messages.iter().take(MAX_BATCH_MESSAGES).enumerate() {
            let body = clamp_utf8_bytes(msg.body.trim(), MAX_MESSAGE_BODY_BYTES);
            let sender = clean_single_line(&msg.sender, 128);
            let sender_final = if sender.is_empty() {
                if msg.is_outgoing {
                    "Bạn".to_string()
                } else {
                    clean_single_line(&batch.thread_title, 128)
                }
            } else {
                sender
            };

            let media_url_clean = msg
                .media_url
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty() && is_allowed_image_preview_url(batch.service, u));

            let inline_stored = decoded_inline[idx].as_ref();
            if body.is_empty() && media_url_clean.is_none() && inline_stored.is_none() {
                continue;
            }

            let recalled = msg.is_recalled || is_recalled_placeholder(&body);
            let norm = normalize_dom_date_time(
                msg.raw_date_header.as_deref(),
                msg.raw_time_label.as_deref(),
                now_ms,
                batch.tz_offset_mins,
            );

            let sender_fold = fold_vietnamese_search_text(&sender_final);
            let body_fold = fold_vietnamese_search_text(&body);

            // Resolve media state
            let mut media_sha256: Option<String> = None;
            let mut media_url_pending: Option<String> = None;
            let mut media_status = "none";

            if let Some(stored) = inline_stored {
                Self::upsert_media_row_in_tx(&tx, stored, media_url_clean, now_ms)?;
                media_sha256 = Some(stored.sha256.clone());
                media_status = "stored";
            } else if let Some(url) = media_url_clean {
                if allow_media {
                    let cached_sha: Option<String> = tx
                        .query_row(
                            "SELECT sha256 FROM media WHERE source_url = ?1 LIMIT 1",
                            params![url],
                            |row| row.get(0),
                        )
                        .optional()
                        .map_err(|e| format!("failed checking cached media url: {e}"))?;

                    if let Some(sha) = cached_sha {
                        let _ = tx.execute(
                            "UPDATE media SET last_accessed_at_ms = ?1 WHERE sha256 = ?2",
                            params![now_ms, &sha],
                        );
                        media_sha256 = Some(sha);
                        media_status = "stored";
                    } else {
                        media_url_pending = Some(url.to_string());
                        media_status = "pending";
                    }
                } else {
                    media_status = "disabled";
                }
            }

            let media_hint = media_sha256
                .as_deref()
                .or(media_url_clean);

            let dedup_key = compute_dedup_key(
                batch.service,
                &effective_tk,
                msg.platform_msg_id.as_deref(),
                &norm.sent_date,
                &norm.time_cluster,
                &sender_fold,
                &body_fold,
                media_hint,
                msg.bucket_seq,
            );

            let mut existing_row: Option<(String, Option<String>, String, bool, String)> = tx
                .query_row(
                    "SELECT body, media_sha256, media_status, is_recalled, thread_title_fold
                     FROM messages WHERE dedup_key = ?1",
                    params![&dedup_key],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get::<_, i64>(3)? != 0,
                            row.get(4)?,
                        ))
                    },
                )
                .optional()
                .map_err(|e| format!("failed probing dedup_key: {e}"))?;

            // If this thread was upgraded from a fallback `title:*` key to a canonical key,
            // locate the previously ingested row by `platform_msg_id` or legacy `dedup_key`
            // and re-key its `dedup_key` in place so zero messages are duplicated.
            if existing_row.is_none() && !legacy_keys.is_empty() {
                let clean_pid = msg
                    .platform_msg_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let mut migrated: Option<(i64, String, Option<String>, String, bool, String)> =
                    None;

                if let Some(pid) = clean_pid {
                    migrated = tx
                        .query_row(
                            "SELECT id, body, media_sha256, media_status, is_recalled, thread_title_fold
                             FROM messages
                             WHERE thread_pk = ?1 AND platform_msg_id = ?2
                             LIMIT 1",
                            params![thread_pk, pid],
                            |row| {
                                Ok((
                                    row.get(0)?,
                                    row.get(1)?,
                                    row.get(2)?,
                                    row.get(3)?,
                                    row.get::<_, i64>(4)? != 0,
                                    row.get(5)?,
                                ))
                            },
                        )
                        .optional()
                        .map_err(|e| format!("failed probing upgraded platform_msg_id: {e}"))?;
                }

                if migrated.is_none() {
                    for lk in &legacy_keys {
                        let legacy_dk = compute_dedup_key(
                            batch.service,
                            lk,
                            clean_pid,
                            &norm.sent_date,
                            &norm.time_cluster,
                            &sender_fold,
                            &body_fold,
                            media_hint,
                            msg.bucket_seq,
                        );
                        migrated = tx
                            .query_row(
                                "SELECT id, body, media_sha256, media_status, is_recalled, thread_title_fold
                                 FROM messages
                                 WHERE thread_pk = ?1 AND dedup_key = ?2
                                 LIMIT 1",
                                params![thread_pk, &legacy_dk],
                                |row| {
                                    Ok((
                                        row.get(0)?,
                                        row.get(1)?,
                                        row.get(2)?,
                                        row.get(3)?,
                                        row.get::<_, i64>(4)? != 0,
                                        row.get(5)?,
                                    ))
                                },
                            )
                            .optional()
                            .map_err(|e| format!("failed probing legacy dedup_key: {e}"))?;
                        if migrated.is_some() {
                            break;
                        }
                    }
                }

                if let Some((row_id, old_body, old_sha, old_mstatus, old_recalled, old_tfold)) =
                    migrated
                {
                    tx.execute(
                        "UPDATE messages SET dedup_key = ?1 WHERE id = ?2",
                        params![&dedup_key, row_id],
                    )
                    .map_err(|e| format!("failed migrating upgraded dedup_key: {e}"))?;
                    existing_row = Some((old_body, old_sha, old_mstatus, old_recalled, old_tfold));
                }
            }

            let existing_was_expired = existing_row
                .as_ref()
                .is_some_and(|(_, _, old_ms, _, _)| old_ms == "expired");

            if let Some((old_body, old_sha, old_mstatus, old_recalled, old_tfold)) = existing_row {
                let media_unchanged = old_mstatus == "stored"
                    || old_mstatus == "pending"
                    || old_mstatus == "expired"
                    || media_status != "pending";
                let no_meaningful_change = old_body == body
                    && old_recalled == recalled
                    && old_tfold == thread_title_fold
                    && (old_sha.is_some() || media_sha256.is_none() || old_mstatus == "expired")
                    && media_unchanged;
                if no_meaningful_change {
                    if old_mstatus == "pending" {
                        if let Some(ref pending_url) = media_url_pending {
                            pending_set.insert(PendingMediaJob {
                                service: batch.service,
                                url: pending_url.clone(),
                            });
                        }
                    }
                    continue;
                }
                updated_count += 1;
            } else {
                inserted_count += 1;
            }

            let recalled_at_ms = if recalled { Some(now_ms) } else { None };
            tx.execute(
                "INSERT INTO messages (
                     thread_pk, service, dedup_key, platform_msg_id,
                     sender, sender_fold, thread_title_fold, is_outgoing,
                     body, body_fold, sent_at_ms, sent_date, time_label, source,
                     media_sha256, media_url_pending, media_status,
                     is_recalled, recalled_at_ms, created_at_ms
                 ) VALUES (
                     ?1, ?2, ?3, ?4,
                     ?5, ?6, ?7, ?8,
                     ?9, ?10, ?11, ?12, ?13, ?14,
                     ?15, ?16, ?17,
                     ?18, ?19, ?20
                 )
                 ON CONFLICT(dedup_key) DO UPDATE SET
                     thread_title_fold = excluded.thread_title_fold,
                     body = CASE
                         WHEN excluded.is_recalled = 1 AND (messages.body != '' OR messages.media_sha256 IS NOT NULL) THEN messages.body
                         WHEN messages.is_recalled = 1 AND (messages.body != '' OR messages.media_sha256 IS NOT NULL) THEN messages.body
                         WHEN excluded.body != '' THEN excluded.body
                         ELSE messages.body
                     END,
                     body_fold = CASE
                         WHEN excluded.is_recalled = 1 AND (messages.body != '' OR messages.media_sha256 IS NOT NULL) THEN messages.body_fold
                         WHEN messages.is_recalled = 1 AND (messages.body != '' OR messages.media_sha256 IS NOT NULL) THEN messages.body_fold
                         WHEN excluded.body != '' THEN excluded.body_fold
                         ELSE messages.body_fold
                     END,
                     media_sha256 = CASE
                         WHEN excluded.is_recalled = 1 AND messages.media_sha256 IS NOT NULL THEN messages.media_sha256
                         WHEN messages.media_sha256 IS NOT NULL THEN messages.media_sha256
                         WHEN messages.media_status = 'expired' THEN NULL
                         ELSE excluded.media_sha256
                     END,
                     media_url_pending = CASE
                         WHEN excluded.is_recalled = 1 THEN messages.media_url_pending
                         WHEN messages.media_sha256 IS NOT NULL THEN NULL
                         WHEN messages.media_status = 'expired' THEN NULL
                         WHEN messages.media_status = 'pending' AND messages.media_url_pending IS NOT NULL THEN messages.media_url_pending
                         ELSE excluded.media_url_pending
                     END,
                     media_status = CASE
                         WHEN excluded.is_recalled = 1 AND (messages.media_sha256 IS NOT NULL OR messages.media_status = 'stored') THEN messages.media_status
                         WHEN messages.media_sha256 IS NOT NULL THEN 'stored'
                         WHEN messages.media_status = 'expired' THEN 'expired'
                         WHEN excluded.media_sha256 IS NOT NULL THEN 'stored'
                         WHEN messages.media_status = 'pending' THEN 'pending'
                         ELSE excluded.media_status
                     END,
                     is_recalled = CASE
                         WHEN messages.is_recalled = 1 OR excluded.is_recalled = 1 THEN 1
                         ELSE 0
                     END,
                     recalled_at_ms = CASE
                         WHEN messages.is_recalled = 1 OR excluded.is_recalled = 1
                             THEN COALESCE(messages.recalled_at_ms, excluded.recalled_at_ms, excluded.created_at_ms)
                         ELSE messages.recalled_at_ms
                     END",
                params![
                    thread_pk,
                    batch.service.as_str(),
                    &dedup_key,
                    msg.platform_msg_id.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                    &sender_final,
                    &sender_fold,
                    &thread_title_fold,
                    i64::from(msg.is_outgoing),
                    &body,
                    &body_fold,
                    norm.sent_at_ms,
                    &norm.sent_date,
                    &norm.time_label,
                    source,
                    media_sha256.as_deref(),
                    media_url_pending.as_deref(),
                    media_status,
                    i64::from(recalled),
                    recalled_at_ms,
                    now_ms,
                ],
            )
            .map_err(|e| format!("failed upserting message: {e}"))?;

            if media_status == "pending" && !existing_was_expired {
                if let Some(pending_url) = media_url_pending {
                    pending_set.insert(PendingMediaJob {
                        service: batch.service,
                        url: pending_url,
                    });
                }
            }
        }

        if inserted_count > 0 || updated_count > 0 {
            Self::refresh_thread_summary_in_tx(&tx, thread_pk, now_ms)?;
        }

        tx.commit()
            .map_err(|e| format!("failed committing ingest batch: {e}"))?;
        self.harden_sidecars_if_needed();

        if stored_any_media {
            self.enforce_media_quota(media_store)?;
        }

        Ok(IngestBatchResult {
            thread_pk: Some(thread_pk),
            inserted_count,
            updated_count,
            skipped_blacklisted: false,
            pending_media: pending_set.into_iter().collect(),
        })
    }

    /// Batch import used by the Facebook JSON importer (exact timestamps + local media).
    pub fn ingest_imported_thread_messages(
        &mut self,
        service: ServiceId,
        thread_key: &str,
        thread_title: &str,
        messages: &[ImportedMessageInput],
        media_store: &MediaStore,
    ) -> Result<(usize, usize), String> {
        if thread_key.trim().is_empty() || messages.is_empty() {
            return Ok((0, 0));
        }
        let now_ms = now_epoch_ms();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("failed starting import transaction: {e}"))?;

        let (thread_pk, thread_title_fold, _, _) =
            Self::upsert_thread_in_tx(&tx, service, thread_key, thread_title, now_ms)?;

        let mut inserted = 0usize;
        let mut media_inserted = 0usize;

        for item in messages {
            let body = clamp_utf8_bytes(item.body.trim(), MAX_MESSAGE_BODY_BYTES);
            let sender = clean_single_line(&item.sender, 128);
            let sender_final = if sender.is_empty() {
                "Unknown".to_string()
            } else {
                sender
            };
            let sender_fold = fold_vietnamese_search_text(&sender_final);
            let body_fold = fold_vietnamese_search_text(&body);
            let norm = normalized_from_exact_ms(item.sent_at_ms, item.tz_offset_mins);
            let recalled = item.is_recalled || is_recalled_placeholder(&body);

            let (media_sha256, media_status) = if let Some(ref stored) = item.media {
                Self::upsert_media_row_in_tx(&tx, stored, None, now_ms)?;
                media_inserted += 1;
                (Some(stored.sha256.as_str()), "stored")
            } else {
                (None, "none")
            };

            let dedup_key = compute_dedup_key(
                service,
                thread_key,
                Some(&item.platform_msg_id),
                &norm.sent_date,
                &norm.time_cluster,
                &sender_fold,
                &body_fold,
                media_sha256,
                0,
            );

            let changes = tx
                .execute(
                    "INSERT OR IGNORE INTO messages (
                         thread_pk, service, dedup_key, platform_msg_id,
                         sender, sender_fold, thread_title_fold, is_outgoing,
                         body, body_fold, sent_at_ms, sent_date, time_label, source,
                         media_sha256, media_url_pending, media_status,
                         is_recalled, recalled_at_ms, created_at_ms
                     ) VALUES (
                         ?1, ?2, ?3, ?4,
                         ?5, ?6, ?7, ?8,
                         ?9, ?10, ?11, ?12, ?13, 'fb_json',
                         ?14, NULL, ?15,
                         ?16, ?17, ?18
                     )",
                    params![
                        thread_pk,
                        service.as_str(),
                        &dedup_key,
                        &item.platform_msg_id,
                        &sender_final,
                        &sender_fold,
                        &thread_title_fold,
                        i64::from(item.is_outgoing),
                        &body,
                        &body_fold,
                        norm.sent_at_ms,
                        &norm.sent_date,
                        &norm.time_label,
                        media_sha256,
                        media_status,
                        i64::from(recalled),
                        if recalled { Some(norm.sent_at_ms) } else { None },
                        now_ms,
                    ],
                )
                .map_err(|e| format!("failed inserting imported message: {e}"))?;

            if changes > 0 {
                inserted += 1;
            }
        }

        Self::refresh_thread_summary_in_tx(&tx, thread_pk, now_ms)?;
        tx.commit()
            .map_err(|e| format!("failed committing imported thread: {e}"))?;
        self.harden_sidecars_if_needed();

        if media_inserted > 0 {
            self.enforce_media_quota(media_store)?;
        }

        Ok((inserted, media_inserted))
    }

    pub fn attach_downloaded_media(
        &mut self,
        service: ServiceId,
        source_url: &str,
        stored: &StoredMedia,
        media_store: &MediaStore,
    ) -> Result<usize, String> {
        let now_ms = now_epoch_ms();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("failed starting media attach tx: {e}"))?;

        Self::upsert_media_row_in_tx(&tx, stored, Some(source_url), now_ms)?;

        let updated = tx
            .execute(
                "UPDATE messages
                 SET media_sha256 = ?1, media_status = 'stored', media_url_pending = NULL
                 WHERE service = ?2 AND media_url_pending = ?3 AND media_status = 'pending'",
                params![&stored.sha256, service.as_str(), source_url],
            )
            .map_err(|e| format!("failed attaching downloaded media to messages: {e}"))?;

        tx.commit()
            .map_err(|e| format!("failed committing media attach tx: {e}"))?;
        self.harden_sidecars_if_needed();

        self.enforce_media_quota(media_store)?;
        Ok(updated)
    }

    pub fn mark_media_download_failed(
        &mut self,
        service: ServiceId,
        source_url: &str,
    ) -> Result<usize, String> {
        self.conn
            .execute(
                "UPDATE messages
                 SET media_status = 'failed', media_url_pending = NULL
                 WHERE service = ?1 AND media_url_pending = ?2 AND media_status = 'pending'",
                params![service.as_str(), source_url],
            )
            .map_err(|e| format!("failed marking media download failed: {e}"))
    }

    pub fn list_pending_media(&self, limit: usize) -> Vec<PendingMediaJob> {
        let settings = self.get_settings();
        if !settings.media_save_enabled || settings.media_max_bytes == 0 {
            return Vec::new();
        }
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT DISTINCT service, media_url_pending
             FROM messages
             WHERE media_status = 'pending' AND media_url_pending IS NOT NULL
             ORDER BY created_at_ms DESC
             LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) else {
            return Vec::new();
        };
        rows.flatten()
            .filter_map(|(svc_str, url)| {
                let svc = ServiceId::from_str_id(&svc_str)?;
                if is_allowed_image_preview_url(svc, &url) {
                    Some(PendingMediaJob { service: svc, url })
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn touch_media(&mut self, sha256: &str) {
        let _ = self.conn.execute(
            "UPDATE media SET last_accessed_at_ms = ?1 WHERE sha256 = ?2",
            params![now_epoch_ms(), sha256],
        );
    }

    /// Evicts least-recently-used media files when total stored media exceeds `media_max_bytes`.
    /// Keeps every `messages` row intact and updates its `media_status = 'expired'`.
    pub fn enforce_media_quota(&mut self, media_store: &MediaStore) -> Result<usize, String> {
        let settings = self.get_settings();
        let max_bytes = settings.media_max_bytes;

        let mut total_bytes: u64 = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(size_bytes), 0) FROM media",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map_err(|e| format!("failed summing media size: {e}"))?
            .max(0) as u64;

        if total_bytes <= max_bytes {
            return Ok(0);
        }

        let mut evicted_files: Vec<String> = Vec::new();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("failed starting LRU eviction tx: {e}"))?;

        while total_bytes > max_bytes {
            let candidates: Vec<(String, String, u64)> = {
                let mut stmt = tx
                    .prepare(
                        "SELECT sha256, rel_path, size_bytes
                         FROM media
                         ORDER BY last_accessed_at_ms ASC, created_at_ms ASC
                         LIMIT 32",
                    )
                    .map_err(|e| format!("failed querying LRU candidates: {e}"))?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, i64>(2)?.max(0) as u64,
                        ))
                    })
                    .map_err(|e| format!("failed reading LRU candidates: {e}"))?;
                let mut batch = Vec::new();
                for r in rows {
                    batch.push(r.map_err(|e| format!("LRU row read error: {e}"))?);
                }
                batch
            };

            if candidates.is_empty() {
                break;
            }

            for (sha, rel_path, size_bytes) in candidates {
                if total_bytes <= max_bytes {
                    break;
                }
                tx.execute(
                    "UPDATE messages
                     SET media_sha256 = NULL, media_status = 'expired'
                     WHERE media_sha256 = ?1",
                    params![&sha],
                )
                .map_err(|e| format!("failed marking message media expired: {e}"))?;
                tx.execute("DELETE FROM media WHERE sha256 = ?1", params![&sha])
                    .map_err(|e| format!("failed deleting evicted media row: {e}"))?;
                evicted_files.push(rel_path);
                total_bytes = total_bytes.saturating_sub(size_bytes);
            }
        }

        tx.commit()
            .map_err(|e| format!("failed committing LRU eviction: {e}"))?;

        let count = evicted_files.len();
        for rel in evicted_files {
            media_store.remove_rel_path(&rel);
        }
        Ok(count)
    }

    pub fn list_threads(
        &self,
        service_filter: Option<ServiceId>,
        filter_text: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ThreadSummary>, String> {
        let mut sql = String::from(
            "SELECT id, service, thread_key, title, last_message_at_ms, last_preview, message_count
             FROM threads WHERE 1=1",
        );
        let mut values: Vec<Value> = Vec::new();

        if let Some(svc) = service_filter {
            sql.push_str(" AND service = ?");
            values.push(Value::Text(svc.as_str().to_string()));
        }
        if let Some(q) = filter_text.map(fold_vietnamese_search_text).filter(|s| !s.is_empty()) {
            sql.push_str(" AND title_fold LIKE ?");
            values.push(Value::Text(format!("%{q}%")));
        }
        sql.push_str(" ORDER BY last_message_at_ms DESC, id DESC LIMIT ? OFFSET ?");
        values.push(Value::Integer(limit.clamp(1, 500) as i64));
        values.push(Value::Integer(offset as i64));

        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| format!("failed preparing list_threads: {e}"))?;
        let rows = stmt
            .query_map(params_from_iter(values), |row| {
                Ok(ThreadSummary {
                    id: row.get(0)?,
                    service: row.get(1)?,
                    thread_key: row.get(2)?,
                    title: row.get(3)?,
                    last_message_at_ms: row.get(4)?,
                    last_preview: row.get(5)?,
                    message_count: row.get(6)?,
                })
            })
            .map_err(|e| format!("failed querying threads: {e}"))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("failed reading thread row: {e}"))?);
        }
        Ok(out)
    }

    pub fn get_thread(&self, thread_pk: i64) -> Result<Option<ThreadSummary>, String> {
        self.conn
            .query_row(
                "SELECT id, service, thread_key, title, last_message_at_ms, last_preview, message_count
                 FROM threads WHERE id = ?1",
                params![thread_pk],
                |row| {
                    Ok(ThreadSummary {
                        id: row.get(0)?,
                        service: row.get(1)?,
                        thread_key: row.get(2)?,
                        title: row.get(3)?,
                        last_message_at_ms: row.get(4)?,
                        last_preview: row.get(5)?,
                        message_count: row.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed reading thread summary: {e}"))
    }

    pub fn find_thread_by_key(
        &self,
        service: ServiceId,
        thread_key: &str,
    ) -> Result<Option<ThreadSummary>, String> {
        let tk = thread_key.trim();
        if tk.is_empty() {
            return Ok(None);
        }
        self.conn
            .query_row(
                "SELECT id, service, thread_key, title, last_message_at_ms, last_preview, message_count
                 FROM threads WHERE service = ?1 AND thread_key = ?2",
                params![service.as_str(), tk],
                |row| {
                    Ok(ThreadSummary {
                        id: row.get(0)?,
                        service: row.get(1)?,
                        thread_key: row.get(2)?,
                        title: row.get(3)?,
                        last_message_at_ms: row.get(4)?,
                        last_preview: row.get(5)?,
                        message_count: row.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed finding thread by key: {e}"))
    }

    pub fn find_thread_by_title(
        &self,
        service: ServiceId,
        title: &str,
    ) -> Result<Option<ThreadSummary>, String> {
        let fold = fold_vietnamese_search_text(title);
        if fold.is_empty() {
            return Ok(None);
        }
        self.conn
            .query_row(
                "SELECT id, service, thread_key, title, last_message_at_ms, last_preview, message_count
                 FROM threads
                 WHERE service = ?1 AND title_fold = ?2
                 ORDER BY message_count DESC, last_message_at_ms DESC, id DESC
                 LIMIT 1",
                params![service.as_str(), fold],
                |row| {
                    Ok(ThreadSummary {
                        id: row.get(0)?,
                        service: row.get(1)?,
                        thread_key: row.get(2)?,
                        title: row.get(3)?,
                        last_message_at_ms: row.get(4)?,
                        last_preview: row.get(5)?,
                        message_count: row.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed finding thread by title: {e}"))
    }

    pub fn get_thread_archive_hint_for_pk(
        &self,
        service: ServiceId,
        thread_key: &str,
        thread_pk: i64,
    ) -> Result<ThreadArchiveHint, String> {
        let (total_count, oldest_ms): (i64, Option<i64>) = self
            .conn
            .query_row(
                "SELECT COUNT(*), MIN(sent_at_ms) FROM messages WHERE thread_pk = ?1",
                params![thread_pk],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| format!("failed computing thread archive hint: {e}"))?;
        Ok(ThreadArchiveHint {
            service: service.as_str().to_string(),
            thread_key: thread_key.trim().to_string(),
            thread_pk: Some(thread_pk),
            total_count,
            oldest_ms: if total_count > 0 { oldest_ms } else { None },
        })
    }

    pub fn get_thread_archive_hint(
        &self,
        service: ServiceId,
        thread_key: &str,
    ) -> Result<ThreadArchiveHint, String> {
        let tk = thread_key.trim();
        if let Some(thread) = self.find_thread_by_key(service, tk)? {
            return self.get_thread_archive_hint_for_pk(service, tk, thread.id);
        }
        Ok(ThreadArchiveHint {
            service: service.as_str().to_string(),
            thread_key: tk.to_string(),
            thread_pk: None,
            total_count: 0,
            oldest_ms: None,
        })
    }

    fn map_message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ArchiveMessageRow> {
        Ok(ArchiveMessageRow {
            id: row.get(0)?,
            thread_pk: row.get(1)?,
            service: row.get(2)?,
            thread_key: row.get(3)?,
            thread_title: row.get(4)?,
            sender: row.get(5)?,
            is_outgoing: row.get::<_, i64>(6)? != 0,
            body: row.get(7)?,
            sent_at_ms: row.get(8)?,
            sent_date: row.get(9)?,
            time_label: row.get(10)?,
            source: row.get(11)?,
            media_sha256: row.get(12)?,
            media_ext: row.get(13)?,
            media_mime: row.get(14)?,
            media_width: row.get::<_, Option<i64>>(15)?.and_then(|v| u32::try_from(v).ok()),
            media_height: row.get::<_, Option<i64>>(16)?.and_then(|v| u32::try_from(v).ok()),
            media_status: row.get(17)?,
            is_recalled: row.get::<_, i64>(18)? != 0,
            recalled_at_ms: row.get(19)?,
        })
    }

    const MSG_SELECT_PREFIX: &'static str = "
        SELECT m.id, m.thread_pk, m.service, t.thread_key, t.title,
               m.sender, m.is_outgoing, m.body, m.sent_at_ms, m.sent_date,
               m.time_label, m.source, m.media_sha256, md.ext, md.mime,
               md.width, md.height, m.media_status, m.is_recalled, m.recalled_at_ms
        FROM messages m
        JOIN threads t ON t.id = m.thread_pk
        LEFT JOIN media md ON md.sha256 = m.media_sha256";

    pub fn list_messages(
        &self,
        thread_pk: i64,
        limit: usize,
        before_id: Option<i64>,
        around_id: Option<i64>,
    ) -> Result<ThreadMessagesPage, String> {
        let thread = self.get_thread(thread_pk)?;
        let Some(thread_info) = thread else {
            return Ok(ThreadMessagesPage {
                thread: None,
                messages: Vec::new(),
                has_more_older: false,
                has_more_newer: false,
                total_in_thread: 0,
            });
        };

        let clamped_limit = limit.clamp(1, 500) as i64;
        let mut messages: Vec<ArchiveMessageRow> = Vec::new();
        let has_more_older;
        let has_more_newer;

        if let Some(target_id) = around_id {
            let anchor: Option<(i64, i64)> = self
                .conn
                .query_row(
                    "SELECT sent_at_ms, id FROM messages WHERE thread_pk = ?1 AND id = ?2",
                    params![thread_pk, target_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|e| format!("failed resolving around_id: {e}"))?;

            if let Some((anchor_ms, anchor_id)) = anchor {
                let half = (clamped_limit / 2).max(10);
                let older_sql = format!(
                    "{} WHERE m.thread_pk = ?1
                        AND (m.sent_at_ms < ?2 OR (m.sent_at_ms = ?2 AND m.id <= ?3))
                     ORDER BY m.sent_at_ms DESC, m.id DESC
                     LIMIT ?4",
                    Self::MSG_SELECT_PREFIX
                );
                let mut older_stmt = self
                    .conn
                    .prepare(&older_sql)
                    .map_err(|e| format!("failed preparing around older query: {e}"))?;
                let mut older_rows: Vec<ArchiveMessageRow> = older_stmt
                    .query_map(params![thread_pk, anchor_ms, anchor_id, half + 1], Self::map_message_row)
                    .map_err(|e| format!("failed querying around older rows: {e}"))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("failed collecting around older rows: {e}"))?;
                has_more_older = older_rows.len() as i64 > half;
                if has_more_older {
                    older_rows.truncate(half as usize);
                }
                older_rows.reverse();

                let newer_sql = format!(
                    "{} WHERE m.thread_pk = ?1
                        AND (m.sent_at_ms > ?2 OR (m.sent_at_ms = ?2 AND m.id > ?3))
                     ORDER BY m.sent_at_ms ASC, m.id ASC
                     LIMIT ?4",
                    Self::MSG_SELECT_PREFIX
                );
                let mut newer_stmt = self
                    .conn
                    .prepare(&newer_sql)
                    .map_err(|e| format!("failed preparing around newer query: {e}"))?;
                let mut newer_rows: Vec<ArchiveMessageRow> = newer_stmt
                    .query_map(params![thread_pk, anchor_ms, anchor_id, half + 1], Self::map_message_row)
                    .map_err(|e| format!("failed querying around newer rows: {e}"))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("failed collecting around newer rows: {e}"))?;
                has_more_newer = newer_rows.len() as i64 > half;
                if has_more_newer {
                    newer_rows.truncate(half as usize);
                }

                messages.extend(older_rows);
                messages.extend(newer_rows);
            } else {
                return self.list_messages(thread_pk, limit, None, None);
            }
        } else if let Some(cursor_id) = before_id {
            let cursor: Option<(i64, i64)> = self
                .conn
                .query_row(
                    "SELECT sent_at_ms, id FROM messages WHERE thread_pk = ?1 AND id = ?2",
                    params![thread_pk, cursor_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|e| format!("failed resolving before_id: {e}"))?;

            let (cursor_ms, cid) = cursor.unwrap_or((i64::MAX, cursor_id));
            let sql = format!(
                "{} WHERE m.thread_pk = ?1
                    AND (m.sent_at_ms < ?2 OR (m.sent_at_ms = ?2 AND m.id < ?3))
                 ORDER BY m.sent_at_ms DESC, m.id DESC
                 LIMIT ?4",
                Self::MSG_SELECT_PREFIX
            );
            let mut stmt = self
                .conn
                .prepare(&sql)
                .map_err(|e| format!("failed preparing before_id query: {e}"))?;
            let mut rows: Vec<ArchiveMessageRow> = stmt
                .query_map(params![thread_pk, cursor_ms, cid, clamped_limit + 1], Self::map_message_row)
                .map_err(|e| format!("failed querying before_id rows: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("failed collecting before_id rows: {e}"))?;
            has_more_older = rows.len() as i64 > clamped_limit;
            if has_more_older {
                rows.truncate(clamped_limit as usize);
            }
            rows.reverse();
            messages = rows;
            has_more_newer = true;
        } else {
            // Default: load most recent N messages in chronological order
            let sql = format!(
                "{} WHERE m.thread_pk = ?1
                 ORDER BY m.sent_at_ms DESC, m.id DESC
                 LIMIT ?2",
                Self::MSG_SELECT_PREFIX
            );
            let mut stmt = self
                .conn
                .prepare(&sql)
                .map_err(|e| format!("failed preparing latest messages query: {e}"))?;
            let mut rows: Vec<ArchiveMessageRow> = stmt
                .query_map(params![thread_pk, clamped_limit + 1], Self::map_message_row)
                .map_err(|e| format!("failed querying latest messages: {e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("failed collecting latest messages: {e}"))?;
            has_more_older = rows.len() as i64 > clamped_limit;
            if has_more_older {
                rows.truncate(clamped_limit as usize);
            }
            rows.reverse();
            messages = rows;
            has_more_newer = false;
        }

        let total_in_thread = thread_info.message_count;
        Ok(ThreadMessagesPage {
            thread: Some(thread_info),
            messages,
            has_more_older,
            has_more_newer,
            total_in_thread,
        })
    }

    pub fn list_all_messages_in_thread(&self, thread_pk: i64) -> Result<Vec<ArchiveMessageRow>, String> {
        let sql = format!(
            "{} WHERE m.thread_pk = ?1 ORDER BY m.sent_at_ms ASC, m.id ASC",
            Self::MSG_SELECT_PREFIX
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| format!("failed preparing export messages query: {e}"))?;
        let rows = stmt
            .query_map(params![thread_pk], Self::map_message_row)
            .map_err(|e| format!("failed querying export messages: {e}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("failed reading export message row: {e}"))?);
        }
        Ok(out)
    }

    pub fn search_messages(&self, req: &SearchQuery) -> Result<SearchResultsPage, String> {
        let limit = req.limit.unwrap_or(80).clamp(1, 500) as i64;
        let offset = req.offset.unwrap_or(0) as i64;

        let fts_parsed = build_fts_query(&req.query);
        let (fts_expr, highlight_terms) = match fts_parsed {
            Some((expr, toks)) => (Some(expr), toks),
            None => (None, Vec::new()),
        };

        let mut from_clause = String::from(
            "FROM messages m
             JOIN threads t ON t.id = m.thread_pk
             LEFT JOIN media md ON md.sha256 = m.media_sha256",
        );
        let mut where_parts: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();

        if let Some(ref expr) = fts_expr {
            from_clause = String::from(
                "FROM messages_fts f
                 JOIN messages m ON m.id = f.rowid
                 JOIN threads t ON t.id = m.thread_pk
                 LEFT JOIN media md ON md.sha256 = m.media_sha256",
            );
            where_parts.push("messages_fts MATCH ?".to_string());
            values.push(Value::Text(expr.clone()));
        }

        if let Some(svc) = req.service.as_deref().and_then(ServiceId::from_str_id) {
            where_parts.push("m.service = ?".to_string());
            values.push(Value::Text(svc.as_str().to_string()));
        }
        if let Some(tpk) = req.thread_pk {
            where_parts.push("m.thread_pk = ?".to_string());
            values.push(Value::Integer(tpk));
        }
        if req.has_media {
            where_parts.push("m.media_sha256 IS NOT NULL".to_string());
        }
        if let Some(df) = req
            .date_from
            .as_deref()
            .map(str::trim)
            .filter(|s| s.len() == 10)
        {
            where_parts.push("m.sent_date >= ?".to_string());
            values.push(Value::Text(df.to_string()));
        }
        if let Some(dt) = req
            .date_to
            .as_deref()
            .map(str::trim)
            .filter(|s| s.len() == 10)
        {
            where_parts.push("m.sent_date <= ?".to_string());
            values.push(Value::Text(dt.to_string()));
        }

        let where_sql = if where_parts.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", where_parts.join(" AND "))
        };

        let count_sql = format!("SELECT COUNT(*) {from_clause} {where_sql}");
        let total_matched: i64 = self
            .conn
            .query_row(&count_sql, params_from_iter(values.iter().cloned()), |row| {
                row.get(0)
            })
            .map_err(|e| format!("failed counting search matches: {e}"))?;

        let select_sql = format!(
            "SELECT m.id, m.thread_pk, m.service, t.thread_key, t.title,
                    m.sender, m.is_outgoing, m.body, m.sent_at_ms, m.sent_date,
                    m.time_label, m.source, m.media_sha256, md.ext, md.mime,
                    md.width, md.height, m.media_status, m.is_recalled, m.recalled_at_ms
             {from_clause}
             {where_sql}
             ORDER BY m.sent_at_ms DESC, m.id DESC
             LIMIT ? OFFSET ?"
        );
        let mut query_vals = values;
        query_vals.push(Value::Integer(limit + 1));
        query_vals.push(Value::Integer(offset));

        let mut stmt = self
            .conn
            .prepare(&select_sql)
            .map_err(|e| format!("failed preparing search query: {e}"))?;
        let mut items: Vec<ArchiveMessageRow> = stmt
            .query_map(params_from_iter(query_vals), Self::map_message_row)
            .map_err(|e| format!("failed running search query: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed reading search rows: {e}"))?;

        let has_more = items.len() as i64 > limit;
        if has_more {
            items.truncate(limit as usize);
        }

        Ok(SearchResultsPage {
            items,
            total_matched,
            highlight_terms,
            has_more,
        })
    }

    pub fn delete_thread(
        &mut self,
        thread_pk: i64,
        media_store: &MediaStore,
    ) -> Result<bool, String> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("failed starting delete_thread tx: {e}"))?;

        // Explicitly delete messages BEFORE deleting the thread so SQLite AFTER DELETE
        // triggers fire for `messages_fts` (ON DELETE CASCADE does not invoke triggers).
        tx.execute(
            "DELETE FROM messages WHERE thread_pk = ?1",
            params![thread_pk],
        )
        .map_err(|e| format!("failed deleting thread messages: {e}"))?;

        let deleted_threads = tx
            .execute("DELETE FROM threads WHERE id = ?1", params![thread_pk])
            .map_err(|e| format!("failed deleting thread: {e}"))?;

        // Reclaim unreferenced media rows & files
        let orphans: Vec<(String, String)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT sha256, rel_path FROM media
                     WHERE NOT EXISTS (
                         SELECT 1 FROM messages WHERE messages.media_sha256 = media.sha256
                     )",
                )
                .map_err(|e| format!("failed finding orphan media: {e}"))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| format!("failed reading orphan media: {e}"))?;
            let mut list = Vec::new();
            for r in rows {
                list.push(r.map_err(|e| format!("orphan media row error: {e}"))?);
            }
            list
        };

        for (sha, _) in &orphans {
            tx.execute("DELETE FROM media WHERE sha256 = ?1", params![sha])
                .map_err(|e| format!("failed deleting orphan media row: {e}"))?;
        }

        tx.commit()
            .map_err(|e| format!("failed committing delete_thread tx: {e}"))?;

        for (_, rel_path) in orphans {
            media_store.remove_rel_path(&rel_path);
        }
        Ok(deleted_threads > 0)
    }

    pub fn wipe_all(&mut self, media_store: &MediaStore) -> Result<(), String> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("failed starting wipe_all tx: {e}"))?;
        tx.execute("DELETE FROM messages", [])
            .map_err(|e| format!("failed wiping messages: {e}"))?;
        tx.execute("DELETE FROM threads", [])
            .map_err(|e| format!("failed wiping threads: {e}"))?;
        tx.execute("DELETE FROM media", [])
            .map_err(|e| format!("failed wiping media rows: {e}"))?;
        tx.commit()
            .map_err(|e| format!("failed committing wipe_all tx: {e}"))?;

        media_store.wipe_all();
        let _ = self.checkpoint_truncate();
        Ok(())
    }

    pub fn get_stats(&self) -> Result<ArchiveStats, String> {
        let thread_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM threads", [], |r| r.get(0))
            .map_err(|e| format!("failed counting threads: {e}"))?;
        let message_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
            .map_err(|e| format!("failed counting messages: {e}"))?;
        let (media_count, media_bytes_i64): (i64, i64) = self
            .conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM media",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| format!("failed querying media stats: {e}"))?;
        let blacklist_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM archive_blacklist", [], |r| r.get(0))
            .map_err(|e| format!("failed counting blacklist: {e}"))?;

        let db_bytes = self
            .db_path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);

        Ok(ArchiveStats {
            thread_count,
            message_count,
            media_count,
            media_bytes: media_bytes_i64.max(0) as u64,
            db_bytes,
            blacklist_count,
            settings: self.get_settings(),
        })
    }

    pub fn checkpoint_truncate(&mut self) -> Result<(), String> {
        self.conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|e| format!("failed WAL checkpoint: {e}"))?;
        if let Some(ref p) = self.db_path {
            self.sidecars_hardened = harden_sqlite_sidecar_permissions(p);
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn check_fts_integrity(&self) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO messages_fts(messages_fts) VALUES('integrity-check')",
                [],
            )
            .map_err(|e| format!("FTS5 integrity check failed: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::text::days_from_civil;

    fn sample_png(width: u32, height: u32, extra_bytes: usize) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        buf.extend_from_slice(&13u32.to_be_bytes());
        buf.extend_from_slice(b"IHDR");
        buf.extend_from_slice(&width.to_be_bytes());
        buf.extend_from_slice(&height.to_be_bytes());
        buf.extend_from_slice(&[8, 6, 0, 0, 0]);
        buf.extend(std::iter::repeat_n(0x42u8, extra_bytes));
        buf
    }

    fn temp_media_dir(tag: &str) -> PathBuf {
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("chathub-archive-db-test-{tag}-{pid}-{nanos}"))
    }

    #[test]
    fn fts5_search_vietnamese_and_recall_preservation_and_thread_rename() {
        let dir = temp_media_dir("fts");
        let store = MediaStore::new(dir.clone());
        let mut db = ArchiveDb::open_in_memory().expect("open in-memory db");

        let cap_ms = (days_from_civil(2026, 5, 10) * 86_400 + 8 * 3600) * 1000;
        let batch = IncomingArchiveBatch {
            service: ServiceId::Zalo,
            thread_key: "conv_999".to_string(),
            thread_title: "Nguyễn Văn Đạt".to_string(),
            is_backfill: false,
            captured_at_ms: cap_ms,
            tz_offset_mins: 420,
            messages: vec![
                IncomingArchiveMessage {
                    platform_msg_id: Some("bb_msg_id_101".to_string()),
                    sender: "Nguyễn Văn Đạt".to_string(),
                    is_outgoing: false,
                    body: "Gửi anh hợp đồng thuê văn phòng tháng 5".to_string(),
                    raw_date_header: Some("Hôm nay".to_string()),
                    raw_time_label: Some("10:15".to_string()),
                    bucket_seq: 0,
                    media_url: None,
                    media_base64: None,
                    is_recalled: false,
                },
                IncomingArchiveMessage {
                    platform_msg_id: None,
                    sender: "Bạn".to_string(),
                    is_outgoing: true,
                    body: "Ok".to_string(),
                    raw_date_header: Some("Hôm nay".to_string()),
                    raw_time_label: Some("10:16".to_string()),
                    bucket_seq: 0,
                    media_url: None,
                    media_base64: None,
                    is_recalled: false,
                },
                IncomingArchiveMessage {
                    platform_msg_id: None,
                    sender: "Bạn".to_string(),
                    is_outgoing: true,
                    body: "Ok".to_string(),
                    raw_date_header: Some("Hôm nay".to_string()),
                    raw_time_label: Some("10:16".to_string()),
                    bucket_seq: 1,
                    media_url: None,
                    media_base64: None,
                    is_recalled: false,
                },
            ],
        };

        let res = db.ingest_batch(&batch, &store).expect("ingest");
        assert_eq!(res.inserted_count, 3);
        let thread_pk = res.thread_pk.unwrap();

        // Accent-insensitive Vietnamese search matches "hợp đồng" via "hop dong" and "Đạt" via "dat"
        let search = db
            .search_messages(&SearchQuery {
                query: "hop dong dat".to_string(),
                ..Default::default()
            })
            .expect("search");
        assert_eq!(search.total_matched, 1);
        assert_eq!(search.items[0].body, "Gửi anh hợp đồng thuê văn phòng tháng 5");

        // Special characters in query must not error FTS5
        let weird = db
            .search_messages(&SearchQuery {
                query: "hop \"dong\" * -OR (test):".to_string(),
                ..Default::default()
            })
            .expect("special chars search");
        assert_eq!(weird.total_matched, 0);

        // Recall update with same platform_msg_id MUST preserve original body
        let recall_batch = IncomingArchiveBatch {
            service: ServiceId::Zalo,
            thread_key: "conv_999".to_string(),
            thread_title: "Đạt — Công Ty ABC".to_string(), // Also rename thread!
            is_backfill: false,
            captured_at_ms: cap_ms + 60_000,
            tz_offset_mins: 420,
            messages: vec![IncomingArchiveMessage {
                platform_msg_id: Some("bb_msg_id_101".to_string()),
                sender: "Nguyễn Văn Đạt".to_string(),
                is_outgoing: false,
                body: "Tin nhắn đã được thu hồi".to_string(),
                raw_date_header: Some("Hôm nay".to_string()),
                raw_time_label: Some("10:15".to_string()),
                bucket_seq: 0,
                media_url: None,
                media_base64: None,
                is_recalled: true,
            }],
        };
        db.ingest_batch(&recall_batch, &store).expect("recall ingest");

        let page = db.list_messages(thread_pk, 20, None, None).expect("list messages");
        assert_eq!(page.messages.len(), 3);
        let first = &page.messages[0];
        assert!(first.is_recalled);
        assert_eq!(first.body, "Gửi anh hợp đồng thuê văn phòng tháng 5");

        // Thread rename updated messages.thread_title_fold in FTS5!
        let by_new_title = db
            .search_messages(&SearchQuery {
                query: "cong ty abc".to_string(),
                ..Default::default()
            })
            .expect("search by renamed thread title");
        assert_eq!(by_new_title.total_matched, 3);

        db.check_fts_integrity().expect("FTS integrity before delete");

        // Delete thread MUST keep FTS5 integrity clean!
        assert!(db.delete_thread(thread_pk, &store).expect("delete thread"));
        db.check_fts_integrity().expect("FTS integrity after delete");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blacklist_and_lru_media_eviction_keep_messages_intact() {
        let dir = temp_media_dir("lru");
        let store = MediaStore::new(dir.clone());
        let mut db = ArchiveDb::open_in_memory().expect("open db");

        // Blacklist test
        db.set_blacklist(ServiceId::Messenger, "/messages/t/secret", "Secret Chat", true)
            .unwrap();
        let blocked_res = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "/messages/t/secret".to_string(),
                    thread_title: "Secret Chat".to_string(),
                    is_backfill: false,
                    captured_at_ms: 1_700_000_000_000,
                    tz_offset_mins: 420,
                    messages: vec![IncomingArchiveMessage {
                        platform_msg_id: Some("m1".to_string()),
                        sender: "A".to_string(),
                        is_outgoing: false,
                        body: "do not archive".to_string(),
                        raw_date_header: None,
                        raw_time_label: None,
                        bucket_seq: 0,
                        media_url: None,
                        media_base64: None,
                        is_recalled: false,
                    }],
                },
                &store,
            )
            .unwrap();
        assert!(blocked_res.skipped_blacklisted);
        assert_eq!(blocked_res.inserted_count, 0);

        // LRU eviction test: two images of ~1033 bytes each, quota = 1500 bytes -> oldest evicted
        let img1 = store.store_bytes(&sample_png(100, 100, 1000)).unwrap();
        let img2 = store.store_bytes(&sample_png(200, 200, 1000)).unwrap();
        assert!(store.resolve_safe_rel_path(&img1.rel_path).is_some());
        assert!(store.resolve_safe_rel_path(&img2.rel_path).is_some());

        let url1 = "https://scontent.fbcdn.net/v/img1.png";
        let url2 = "https://scontent.fbcdn.net/v/img2.png";

        let res = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "/messages/t/photos".to_string(),
                    thread_title: "Album".to_string(),
                    is_backfill: false,
                    captured_at_ms: 1_700_000_000_000,
                    tz_offset_mins: 420,
                    messages: vec![
                        IncomingArchiveMessage {
                            platform_msg_id: Some("p1".to_string()),
                            sender: "A".to_string(),
                            is_outgoing: false,
                            body: "Ảnh 1".to_string(),
                            raw_date_header: None,
                            raw_time_label: Some("09:00".to_string()),
                            bucket_seq: 0,
                            media_url: Some(url1.to_string()),
                            media_base64: None,
                            is_recalled: false,
                        },
                        IncomingArchiveMessage {
                            platform_msg_id: Some("p2".to_string()),
                            sender: "A".to_string(),
                            is_outgoing: false,
                            body: "Ảnh 2".to_string(),
                            raw_date_header: None,
                            raw_time_label: Some("09:05".to_string()),
                            bucket_seq: 0,
                            media_url: Some(url2.to_string()),
                            media_base64: None,
                            is_recalled: false,
                        },
                    ],
                },
                &store,
            )
            .unwrap();
        let tpk = res.thread_pk.unwrap();
        assert_eq!(res.pending_media.len(), 2);

        db.attach_downloaded_media(ServiceId::Messenger, url1, &img1, &store)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        db.attach_downloaded_media(ServiceId::Messenger, url2, &img2, &store)
            .unwrap();

        // Lower quota to 1500 bytes -> img1 evicted, img2 kept, BOTH messages preserved!
        db.update_settings(
            &ArchiveSettings {
                media_save_enabled: true,
                media_max_bytes: 1500,
            },
            &store,
        )
        .unwrap();

        assert!(
            store.resolve_safe_rel_path(&img1.rel_path).is_none(),
            "oldest image must be evicted from disk"
        );
        assert!(
            store.resolve_safe_rel_path(&img2.rel_path).is_some(),
            "newer image must remain on disk"
        );

        let msgs = db.list_messages(tpk, 10, None, None).unwrap().messages;
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].body, "Ảnh 1");
        assert_eq!(msgs[0].media_status, "expired");
        assert!(msgs[0].media_sha256.is_none());
        assert_eq!(msgs[1].body, "Ảnh 2");
        assert_eq!(msgs[1].media_status, "stored");
        assert_eq!(msgs[1].media_sha256.as_deref(), Some(img2.sha256.as_str()));

        // Re-ingesting the exact batch whose media was LRU-evicted MUST NOT re-queue
        // pending media or write media_url_pending back (neither unchanged nor on thread rename).
        let reingest_same = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "/messages/t/photos".to_string(),
                    thread_title: "Album".to_string(),
                    is_backfill: false,
                    captured_at_ms: 1_700_000_060_000,
                    tz_offset_mins: 420,
                    messages: vec![IncomingArchiveMessage {
                        platform_msg_id: Some("p1".to_string()),
                        sender: "A".to_string(),
                        is_outgoing: false,
                        body: "Ảnh 1".to_string(),
                        raw_date_header: None,
                        raw_time_label: Some("09:00".to_string()),
                        bucket_seq: 0,
                        media_url: Some(url1.to_string()),
                        media_base64: None,
                        is_recalled: false,
                    }],
                },
                &store,
            )
            .unwrap();
        assert!(
            reingest_same.pending_media.is_empty(),
            "expired media must not re-queue pending download"
        );
        assert_eq!(reingest_same.updated_count, 0);

        let reingest_renamed = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "/messages/t/photos".to_string(),
                    thread_title: "Album Đổi Tên".to_string(),
                    is_backfill: false,
                    captured_at_ms: 1_700_000_120_000,
                    tz_offset_mins: 420,
                    messages: vec![IncomingArchiveMessage {
                        platform_msg_id: Some("p1".to_string()),
                        sender: "A".to_string(),
                        is_outgoing: false,
                        body: "Ảnh 1".to_string(),
                        raw_date_header: None,
                        raw_time_label: Some("09:00".to_string()),
                        bucket_seq: 0,
                        media_url: Some(url1.to_string()),
                        media_base64: None,
                        is_recalled: false,
                    }],
                },
                &store,
            )
            .unwrap();
        assert!(
            reingest_renamed.pending_media.is_empty(),
            "expired media must stay expired even when thread title updates"
        );
        assert!(db.list_pending_media(10).is_empty());

        db.check_fts_integrity().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hardens_sqlite_wal_and_shm_sidecar_permissions_to_0600() {
        let dir = temp_media_dir("perms");
        let db_path = dir.join("archive.db");
        let store = MediaStore::new(dir.join("media"));
        let mut db = ArchiveDb::open_file(&db_path).expect("open file db");

        db.ingest_batch(
            &IncomingArchiveBatch {
                service: ServiceId::Messenger,
                thread_key: "/messages/t/perms".to_string(),
                thread_title: "Perms".to_string(),
                is_backfill: false,
                captured_at_ms: 1_700_000_000_000,
                tz_offset_mins: 420,
                messages: vec![IncomingArchiveMessage {
                    platform_msg_id: Some("p_perm_1".to_string()),
                    sender: "A".to_string(),
                    is_outgoing: false,
                    body: "hello".to_string(),
                    raw_date_header: None,
                    raw_time_label: Some("10:00".to_string()),
                    bucket_seq: 0,
                    media_url: None,
                    media_base64: None,
                    is_recalled: false,
                }],
            },
            &store,
        )
        .unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let db_mode = std::fs::metadata(&db_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(db_mode, 0o600);
            for suffix in ["-wal", "-shm"] {
                let mut os = db_path.as_os_str().to_os_string();
                os.push(suffix);
                let p = PathBuf::from(os);
                if p.exists() {
                    let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
                    assert_eq!(mode, 0o600, "sidecar {suffix} must be 0600");
                }
            }
        }

        db.checkpoint_truncate().unwrap();
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_thread_by_key_and_archive_hint_return_counts_and_oldest_ms() {
        let dir = temp_media_dir("hint");
        let store = MediaStore::new(dir.clone());
        let mut db = ArchiveDb::open_in_memory().expect("open db");

        let empty_hint = db
            .get_thread_archive_hint(ServiceId::Messenger, "/messages/t/missing")
            .unwrap();
        assert_eq!(empty_hint.thread_pk, None);
        assert_eq!(empty_hint.total_count, 0);
        assert_eq!(empty_hint.oldest_ms, None);
        assert!(db
            .find_thread_by_key(ServiceId::Messenger, "/messages/t/missing")
            .unwrap()
            .is_none());

        let cap_ms = (days_from_civil(2026, 6, 15) * 86_400 + 8 * 3600) * 1000;
        let res = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "/messages/t/ducle".to_string(),
                    thread_title: "Duc Le".to_string(),
                    is_backfill: false,
                    captured_at_ms: cap_ms,
                    tz_offset_mins: 420,
                    messages: vec![
                        IncomingArchiveMessage {
                            platform_msg_id: Some("m_old".to_string()),
                            sender: "Duc Le".to_string(),
                            is_outgoing: false,
                            body: "Tin cũ hôm qua".to_string(),
                            raw_date_header: Some("10/06/2026".to_string()),
                            raw_time_label: Some("08:30".to_string()),
                            bucket_seq: 0,
                            media_url: None,
                            media_base64: None,
                            is_recalled: false,
                        },
                        IncomingArchiveMessage {
                            platform_msg_id: Some("m_new".to_string()),
                            sender: "Bạn".to_string(),
                            is_outgoing: true,
                            body: "Tin mới hôm nay".to_string(),
                            raw_date_header: Some("15/06/2026".to_string()),
                            raw_time_label: Some("14:00".to_string()),
                            bucket_seq: 0,
                            media_url: None,
                            media_base64: None,
                            is_recalled: false,
                        },
                    ],
                },
                &store,
            )
            .unwrap();
        let expected_pk = res.thread_pk.expect("thread_pk");

        let found = db
            .find_thread_by_key(ServiceId::Messenger, "/messages/t/ducle")
            .unwrap()
            .expect("thread by key");
        assert_eq!(found.id, expected_pk);
        assert_eq!(found.title, "Duc Le");
        assert_eq!(found.message_count, 2);

        let hint = db
            .get_thread_archive_hint(ServiceId::Messenger, "/messages/t/ducle")
            .unwrap();
        assert_eq!(hint.thread_pk, Some(expected_pk));
        assert_eq!(hint.total_count, 2);
        let oldest = hint.oldest_ms.expect("oldest_ms");
        let msgs = db.list_messages(expected_pk, 10, None, None).unwrap().messages;
        assert_eq!(oldest, msgs[0].sent_at_ms);
        assert!(oldest < msgs[1].sent_at_ms);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabling_media_save_preserves_media_max_bytes_and_existing_images() {
        let dir = temp_media_dir("disable_media");
        let store = MediaStore::new(dir.clone());
        let mut db = ArchiveDb::open_in_memory().expect("open db");

        let img = store.store_bytes(&sample_png(120, 120, 600)).unwrap();
        let url1 = "https://f48-zpg-r.zdn.vn/photo-keep.png";
        let res = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Zalo,
                    thread_key: "conv_tv".to_string(),
                    thread_title: "Thúy Vy".to_string(),
                    is_backfill: false,
                    captured_at_ms: 1_700_000_000_000,
                    tz_offset_mins: 420,
                    messages: vec![IncomingArchiveMessage {
                        platform_msg_id: Some("bb_msg_id_1".to_string()),
                        sender: "Thúy Vy".to_string(),
                        is_outgoing: false,
                        body: "Gửi ảnh".to_string(),
                        raw_date_header: None,
                        raw_time_label: Some("09:00".to_string()),
                        bucket_seq: 0,
                        media_url: Some(url1.to_string()),
                        media_base64: None,
                        is_recalled: false,
                    }],
                },
                &store,
            )
            .unwrap();
        let tpk = res.thread_pk.unwrap();
        db.attach_downloaded_media(ServiceId::Zalo, url1, &img, &store)
            .unwrap();

        let before = db.get_settings();
        assert!(before.media_save_enabled);
        assert_eq!(before.media_max_bytes, DEFAULT_MEDIA_MAX_BYTES);

        // Turn off automatic image saving (even if caller passes 0 for media_max_bytes).
        let after = db
            .update_settings(
                &ArchiveSettings {
                    media_save_enabled: false,
                    media_max_bytes: 0,
                },
                &store,
            )
            .unwrap();
        assert!(!after.media_save_enabled);
        assert_eq!(
            after.media_max_bytes, DEFAULT_MEDIA_MAX_BYTES,
            "media_max_bytes must be preserved when media_save_enabled is turned off"
        );
        assert!(
            store.resolve_safe_rel_path(&img.rel_path).is_some(),
            "previously archived image must NOT be deleted when disabling auto media save"
        );

        // New incoming image should not queue download while disabled.
        let new_res = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Zalo,
                    thread_key: "conv_tv".to_string(),
                    thread_title: "Thúy Vy".to_string(),
                    is_backfill: false,
                    captured_at_ms: 1_700_000_060_000,
                    tz_offset_mins: 420,
                    messages: vec![IncomingArchiveMessage {
                        platform_msg_id: Some("bb_msg_id_2".to_string()),
                        sender: "Thúy Vy".to_string(),
                        is_outgoing: false,
                        body: "Ảnh mới".to_string(),
                        raw_date_header: None,
                        raw_time_label: Some("09:01".to_string()),
                        bucket_seq: 0,
                        media_url: Some("https://f48-zpg-r.zdn.vn/photo-new.png".to_string()),
                        media_base64: None,
                        is_recalled: false,
                    }],
                },
                &store,
            )
            .unwrap();
        assert!(new_res.pending_media.is_empty());

        let msgs = db.list_messages(tpk, 10, None, None).unwrap().messages;
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].media_status, "stored");
        assert_eq!(msgs[0].media_sha256.as_deref(), Some(img.sha256.as_str()));
        assert_eq!(msgs[1].media_status, "disabled");
        assert!(msgs[1].media_sha256.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrades_title_fallback_thread_to_canonical_key_without_splitting_or_duplicating() {
        let dir = temp_media_dir("upgrade_title");
        let store = MediaStore::new(dir.clone());
        let mut db = ArchiveDb::open_in_memory().expect("open db");

        let cap_ms = (days_from_civil(2026, 6, 15) * 86_400 + 8 * 3600) * 1000;

        // 1. Initial capture arrives with fallback `title:duc le` before canonical link resolved
        let first_msgs = vec![
            IncomingArchiveMessage {
                platform_msg_id: Some("mid.1001".to_string()),
                sender: "Duc Le".to_string(),
                is_outgoing: false,
                body: "Chào anh, gửi anh tài liệu".to_string(),
                raw_date_header: Some("15/06/2026".to_string()),
                raw_time_label: Some("10:00".to_string()),
                bucket_seq: 0,
                media_url: None,
                media_base64: None,
                is_recalled: false,
            },
            IncomingArchiveMessage {
                platform_msg_id: None,
                sender: "Bạn".to_string(),
                is_outgoing: true,
                body: "Ok".to_string(),
                raw_date_header: Some("15/06/2026".to_string()),
                raw_time_label: Some("10:01".to_string()),
                bucket_seq: 0,
                media_url: None,
                media_base64: None,
                is_recalled: false,
            },
            IncomingArchiveMessage {
                platform_msg_id: None,
                sender: "Bạn".to_string(),
                is_outgoing: true,
                body: "Ok".to_string(),
                raw_date_header: Some("15/06/2026".to_string()),
                raw_time_label: Some("10:01".to_string()),
                bucket_seq: 1,
                media_url: None,
                media_base64: None,
                is_recalled: false,
            },
        ];

        let r1 = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "title:duc le".to_string(),
                    thread_title: "Duc Le".to_string(),
                    is_backfill: false,
                    captured_at_ms: cap_ms,
                    tz_offset_mins: 420,
                    messages: first_msgs.clone(),
                },
                &store,
            )
            .unwrap();
        assert_eq!(r1.inserted_count, 3);
        let pk1 = r1.thread_pk.unwrap();

        // 2. Next capture resolves canonical `/messages/e2ee/t/1000123` with same 3 messages + 1 new
        let mut second_msgs = first_msgs.clone();
        second_msgs.push(IncomingArchiveMessage {
            platform_msg_id: Some("mid.1004".to_string()),
            sender: "Duc Le".to_string(),
            is_outgoing: false,
            body: "Hẹn gặp chiều nay nhé".to_string(),
            raw_date_header: Some("15/06/2026".to_string()),
            raw_time_label: Some("10:05".to_string()),
            bucket_seq: 0,
            media_url: None,
            media_base64: None,
            is_recalled: false,
        });
        let r2 = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "/messages/e2ee/t/1000123".to_string(),
                    thread_title: "Duc Le".to_string(),
                    is_backfill: false,
                    captured_at_ms: cap_ms + 300_000,
                    tz_offset_mins: 420,
                    messages: second_msgs,
                },
                &store,
            )
            .unwrap();
        assert_eq!(r2.thread_pk, Some(pk1), "must upgrade existing thread in-place");
        assert_eq!(r2.inserted_count, 1, "only the 1 brand-new message should be inserted");

        let threads = db.list_threads(Some(ServiceId::Messenger), None, 20, 0).unwrap();
        assert_eq!(threads.len(), 1, "must NOT split into 2 threads");
        assert_eq!(threads[0].thread_key, "/messages/e2ee/t/1000123");
        assert_eq!(threads[0].message_count, 4);

        // 3. Subsequent transient fallback `title:duc le` reuses canonical thread without duplicating
        let r3 = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "title:duc le".to_string(),
                    thread_title: "Duc Le".to_string(),
                    is_backfill: false,
                    captured_at_ms: cap_ms + 360_000,
                    tz_offset_mins: 420,
                    messages: vec![
                        first_msgs[0].clone(),
                        IncomingArchiveMessage {
                            platform_msg_id: None,
                            sender: "Bạn".to_string(),
                            is_outgoing: true,
                            body: "Đã nhận".to_string(),
                            raw_date_header: Some("15/06/2026".to_string()),
                            raw_time_label: Some("10:06".to_string()),
                            bucket_seq: 0,
                            media_url: None,
                            media_base64: None,
                            is_recalled: false,
                        },
                    ],
                },
                &store,
            )
            .unwrap();
        assert_eq!(r3.thread_pk, Some(pk1));
        assert_eq!(r3.inserted_count, 1);

        let threads_after = db.list_threads(Some(ServiceId::Messenger), None, 20, 0).unwrap();
        assert_eq!(threads_after.len(), 1);
        assert_eq!(threads_after[0].thread_key, "/messages/e2ee/t/1000123");
        assert_eq!(threads_after[0].message_count, 5);

        // 4. Vietnamese accented title key (`title:thúy vy`) -> canonical Zalo key (`conv_tv_99`)
        let z_msg = IncomingArchiveMessage {
            platform_msg_id: None,
            sender: "Thúy Vy".to_string(),
            is_outgoing: false,
            body: "Báo giá tháng 12".to_string(),
            raw_date_header: Some("15/06/2026".to_string()),
            raw_time_label: Some("11:00".to_string()),
            bucket_seq: 0,
            media_url: None,
            media_base64: None,
            is_recalled: false,
        };
        let z1 = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Zalo,
                    thread_key: "title:thúy vy".to_string(),
                    thread_title: "Thúy Vy".to_string(),
                    is_backfill: false,
                    captured_at_ms: cap_ms,
                    tz_offset_mins: 420,
                    messages: vec![z_msg.clone()],
                },
                &store,
            )
            .unwrap();
        let z2 = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Zalo,
                    thread_key: "conv_tv_99".to_string(),
                    thread_title: "Thúy Vy".to_string(),
                    is_backfill: false,
                    captured_at_ms: cap_ms + 60_000,
                    tz_offset_mins: 420,
                    messages: vec![z_msg],
                },
                &store,
            )
            .unwrap();
        assert_eq!(z2.thread_pk, z1.thread_pk);
        assert_eq!(z2.inserted_count, 0);
        let z_threads = db.list_threads(Some(ServiceId::Zalo), None, 20, 0).unwrap();
        assert_eq!(z_threads.len(), 1);
        assert_eq!(z_threads[0].thread_key, "conv_tv_99");
        assert_eq!(z_threads[0].message_count, 1);

        db.check_fts_integrity().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
