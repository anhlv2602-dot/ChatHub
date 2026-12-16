use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::archive::db::{ArchiveDb, ImportedMessageInput};
use crate::archive::media::MediaStore;
use crate::archive::text::sha256_hex;
use crate::service::ServiceId;

const MAX_SCAN_DEPTH: usize = 8;
const MAX_JSON_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Decodes Facebook JSON mojibake (UTF-8 bytes stored as Latin-1 `\u00xx` code points)
/// while preserving already-valid Unicode text (Vietnamese NFC/NFD, emoji, etc.).
pub fn fix_fb_mojibake(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut latin1_buf: Vec<u8> = Vec::new();

    let flush_latin1 = |buf: &mut Vec<u8>, dst: &mut String| {
        if buf.is_empty() {
            return;
        }
        if !buf.iter().any(|&b| b >= 0x80) {
            // Pure ASCII fast path
            if let Ok(s) = std::str::from_utf8(buf) {
                dst.push_str(s);
            }
            buf.clear();
            return;
        }
        if let Ok(decoded) = std::str::from_utf8(buf) {
            dst.push_str(decoded);
            buf.clear();
            return;
        }
        // Partial scan: decode any valid multi-byte UTF-8 subsequences while leaving lone
        // Latin-1 bytes (like proper "café") intact.
        let mut i = 0;
        while i < buf.len() {
            let b = buf[i];
            if b < 0x80 {
                dst.push(b as char);
                i += 1;
                continue;
            }
            let seq_len = if (0xC2..=0xDF).contains(&b) {
                2
            } else if (0xE0..=0xEF).contains(&b) {
                3
            } else if (0xF0..=0xF4).contains(&b) {
                4
            } else {
                0
            };
            if seq_len >= 2 && i + seq_len <= buf.len() {
                if let Ok(decoded) = std::str::from_utf8(&buf[i..i + seq_len]) {
                    dst.push_str(decoded);
                    i += seq_len;
                    continue;
                }
            }
            dst.push(b as char);
            i += 1;
        }
        buf.clear();
    };

    for ch in input.chars() {
        if (ch as u32) <= 0xFF {
            latin1_buf.push(ch as u8);
        } else {
            flush_latin1(&mut latin1_buf, &mut out);
            out.push(ch);
        }
    }
    flush_latin1(&mut latin1_buf, &mut out);
    out
}

#[derive(Debug, Deserialize)]
struct FbPhoto {
    uri: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FbShare {
    link: Option<String>,
    share_text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FbMessage {
    sender_name: Option<String>,
    timestamp_ms: Option<i64>,
    content: Option<String>,
    photos: Option<Vec<FbPhoto>>,
    share: Option<FbShare>,
    #[serde(default)]
    is_unsent: bool,
}

#[derive(Debug, Deserialize)]
struct FbThreadFile {
    title: Option<String>,
    thread_path: Option<String>,
    messages: Option<Vec<FbMessage>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportFbProgress {
    pub files_done: usize,
    pub files_total: usize,
    pub threads_imported: usize,
    pub messages_imported: usize,
    pub media_imported: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportFbReport {
    pub files_scanned: usize,
    pub threads_imported: usize,
    pub messages_imported: usize,
    pub media_imported: usize,
    pub skipped_files: usize,
}

/// Safely resolves a `photo.uri` inside `canonical_root` without ever allowing path traversal
/// (`..`, absolute paths, backslashes, or symlinks escaping `canonical_root`).
pub fn resolve_safe_fb_photo_path(
    canonical_root: &Path,
    json_dir: &Path,
    raw_uri: &str,
) -> Option<PathBuf> {
    let trimmed = raw_uri.trim();
    if trimmed.is_empty()
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.starts_with('/')
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
    {
        return None;
    }

    let rel = Path::new(trimmed);
    let mut clean_parts: Vec<&std::ffi::OsStr> = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => clean_parts.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if clean_parts.is_empty() {
        return None;
    }

    let mut clean_rel = PathBuf::new();
    for p in &clean_parts {
        clean_rel.push(p);
    }

    let check_candidate = |candidate: PathBuf| -> Option<PathBuf> {
        let canonical = fs::canonicalize(&candidate).ok()?;
        if canonical.starts_with(canonical_root) && canonical.is_file() {
            Some(canonical)
        } else {
            None
        }
    };

    // 1. Direct relative to selected export root
    if let Some(found) = check_candidate(canonical_root.join(&clean_rel)) {
        return Some(found);
    }

    // 2. Strip progressive leading prefix segments (e.g. user selected `messages/inbox/`
    // instead of the top-level `your_facebook_activity/` export folder) while still enforcing
    // strict canonical containment inside `canonical_root`.
    for skip in 1..clean_parts.len() {
        let mut suffix = PathBuf::new();
        for p in &clean_parts[skip..] {
            suffix.push(p);
        }
        if let Some(found) = check_candidate(canonical_root.join(&suffix)) {
            return Some(found);
        }
        if let Some(found) = check_candidate(json_dir.join(&suffix)) {
            return Some(found);
        }
    }

    None
}

fn collect_fb_json_files_recursive(
    dir: &Path,
    canonical_root: &Path,
    depth: usize,
    out: &mut Vec<PathBuf>,
    visited_dirs: &mut HashSet<PathBuf>,
) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(canon_dir) = fs::canonicalize(dir) else {
        return;
    };
    if !canon_dir.starts_with(canonical_root) || !visited_dirs.insert(canon_dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(sym_meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if sym_meta.file_type().is_symlink() {
            continue;
        }
        if sym_meta.is_dir() {
            collect_fb_json_files_recursive(&path, canonical_root, depth + 1, out, visited_dirs);
        } else if sym_meta.is_file() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_ascii_lowercase();
                if lower.starts_with("message_") && lower.ends_with(".json") {
                    out.push(path);
                }
            }
        }
    }
}

fn discover_inputs(paths: &[PathBuf]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut files: Vec<(PathBuf, PathBuf)> = Vec::new();
    for raw in paths {
        let canonical =
            fs::canonicalize(raw).map_err(|e| format!("cannot access selected path: {e}"))?;
        if canonical.is_dir() {
            let mut found = Vec::new();
            let mut visited = HashSet::new();
            collect_fb_json_files_recursive(&canonical, &canonical, 0, &mut found, &mut visited);
            found.sort();
            for f in found {
                files.push((canonical.clone(), f));
            }
        } else if canonical.is_file() {
            let root = canonical
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| canonical.clone());
            files.push((root, canonical));
        }
    }
    Ok(files)
}

/// Imports Facebook Messages JSON exports (folder or file list) into `ArchiveDb` and `MediaStore`.
/// Automatically repairs UTF-8-in-Latin-1 mojibake, imports local `photos/` with strict
/// path-traversal protection, and deduplicates safely if re-imported multiple times.
pub fn import_facebook_paths<F>(
    db: &mut ArchiveDb,
    media_store: &MediaStore,
    paths: &[PathBuf],
    tz_offset_mins: i32,
    mut on_progress: F,
) -> Result<ImportFbReport, String>
where
    F: FnMut(ImportFbProgress),
{
    let discovered = discover_inputs(paths)?;
    let files_total = discovered.len();
    let settings = db.get_settings();
    let allow_media = settings.media_save_enabled && settings.media_max_bytes > 0;

    let mut threads_seen: HashSet<String> = HashSet::new();
    let mut messages_imported = 0usize;
    let mut media_imported = 0usize;
    let mut skipped_files = 0usize;

    for (idx, (canonical_root, file_path)) in discovered.iter().enumerate() {
        let meta = match fs::metadata(file_path) {
            Ok(m) if m.is_file() && m.len() <= MAX_JSON_FILE_BYTES => m,
            _ => {
                skipped_files += 1;
                continue;
            }
        };
        let _ = meta;
        let Ok(raw_text) = fs::read_to_string(file_path) else {
            skipped_files += 1;
            continue;
        };
        let Ok(parsed) = serde_json::from_str::<FbThreadFile>(&raw_text) else {
            skipped_files += 1;
            continue;
        };
        let Some(raw_messages) = parsed.messages else {
            skipped_files += 1;
            continue;
        };
        if raw_messages.is_empty() {
            continue;
        }

        let title = parsed
            .title
            .as_deref()
            .map(fix_fb_mojibake)
            .unwrap_or_else(|| {
                file_path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("Facebook Chat")
                    .to_string()
            });

        let raw_thread_path = parsed
            .thread_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                let folder = file_path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown");
                format!("inbox/{folder}")
            });
        let thread_key = format!("fbjson:{raw_thread_path}");
        let json_dir = file_path.parent().unwrap_or(canonical_root);

        let mut dup_counter: HashMap<String, u32> = HashMap::new();
        let mut batch_inputs: Vec<ImportedMessageInput> = Vec::with_capacity(raw_messages.len());

        for msg in raw_messages {
            let Some(ts_ms) = msg.timestamp_ms.filter(|&t| t > 0) else {
                continue;
            };
            let sender = msg
                .sender_name
                .as_deref()
                .map(fix_fb_mojibake)
                .unwrap_or_else(|| "Unknown".to_string());

            let mut body_parts: Vec<String> = Vec::new();
            if let Some(c) = msg.content.as_deref().map(fix_fb_mojibake) {
                let trimmed = c.trim();
                if !trimmed.is_empty() {
                    body_parts.push(trimmed.to_string());
                }
            }
            if let Some(share) = msg.share {
                if let Some(st) = share.share_text.as_deref().map(fix_fb_mojibake) {
                    let trimmed = st.trim();
                    if !trimmed.is_empty() {
                        body_parts.push(trimmed.to_string());
                    }
                }
                if let Some(link) = share.link.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    body_parts.push(link.to_string());
                }
            }
            let body = body_parts.join("\n");

            let photos = msg.photos.unwrap_or_default();
            if photos.is_empty() {
                if body.is_empty() && !msg.is_unsent {
                    continue;
                }
                let sig = format!("{ts_ms}|{sender}|{body}");
                let sig_hash = &sha256_hex(sig.as_bytes())[..16];
                let seq = dup_counter
                    .entry(sig_hash.to_string())
                    .and_modify(|c| *c += 1)
                    .or_insert(0);
                let platform_msg_id = format!("fbjson:{ts_ms}:{sig_hash}:{seq}");

                batch_inputs.push(ImportedMessageInput {
                    platform_msg_id,
                    sender,
                    is_outgoing: false,
                    body,
                    sent_at_ms: ts_ms,
                    tz_offset_mins,
                    media: None,
                    is_recalled: msg.is_unsent,
                });
            } else {
                for (p_idx, photo) in photos.iter().enumerate() {
                    let uri = photo.uri.as_deref().unwrap_or("");
                    let stored_media = if allow_media && !uri.is_empty() {
                        resolve_safe_fb_photo_path(canonical_root, json_dir, uri)
                            .and_then(|p| media_store.import_local_image_file(&p).ok())
                    } else {
                        None
                    };
                    let msg_body = if p_idx == 0 {
                        body.clone()
                    } else {
                        String::new()
                    };
                    let sig = format!("{ts_ms}|{sender}|{msg_body}|{uri}");
                    let sig_hash = &sha256_hex(sig.as_bytes())[..16];
                    let seq = dup_counter
                        .entry(sig_hash.to_string())
                        .and_modify(|c| *c += 1)
                        .or_insert(0);
                    let platform_msg_id = format!("fbjson:{ts_ms}:{sig_hash}:{seq}:p{p_idx}");

                    batch_inputs.push(ImportedMessageInput {
                        platform_msg_id,
                        sender: sender.clone(),
                        is_outgoing: false,
                        body: msg_body,
                        sent_at_ms: ts_ms,
                        tz_offset_mins,
                        media: stored_media,
                        is_recalled: msg.is_unsent,
                    });
                }
            }
        }

        if !batch_inputs.is_empty() {
            let (ins_msgs, ins_media) = db.ingest_imported_thread_messages(
                ServiceId::Messenger,
                &thread_key,
                &title,
                &batch_inputs,
                media_store,
            )?;
            threads_seen.insert(thread_key);
            messages_imported += ins_msgs;
            media_imported += ins_media;
        }

        on_progress(ImportFbProgress {
            files_done: idx + 1,
            files_total,
            threads_imported: threads_seen.len(),
            messages_imported,
            media_imported,
        });
    }

    Ok(ImportFbReport {
        files_scanned: files_total,
        threads_imported: threads_seen.len(),
        messages_imported,
        media_imported,
        skipped_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::db::SearchQuery;

    fn sample_png() -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        buf.extend_from_slice(&13u32.to_be_bytes());
        buf.extend_from_slice(b"IHDR");
        buf.extend_from_slice(&320u32.to_be_bytes());
        buf.extend_from_slice(&240u32.to_be_bytes());
        buf.extend_from_slice(&[8, 6, 0, 0, 0]);
        buf
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("chathub-fb-import-test-{tag}-{pid}-{nanos}"))
    }

    #[test]
    fn fixes_facebook_mojibake_while_preserving_valid_unicode_and_emoji() {
        // "\u00c4\u0091" -> "đ"
        assert_eq!(fix_fb_mojibake("\u{00c4}\u{0091}"), "đ");
        // Vietnamese sentence + emoji encoded as Latin-1 UTF-8 bytes
        let mojibake = "Nguy\u{00e1}\u{00bb}\u{0085}n V\u{00c4}\u{0083}n \u{00c4}\u{0090}\u{00e1}\u{00ba}\u{00a1}t \u{00f0}\u{009f}\u{0098}\u{0080}";
        assert_eq!(fix_fb_mojibake(mojibake), "Nguyễn Văn Đạt 😀");

        // Already valid UTF-8 Vietnamese + emoji MUST NOT be corrupted
        let clean = "Tiếng Việt có dấu đ Đ chuẩn 100% 🎉🚀";
        assert_eq!(fix_fb_mojibake(clean), clean);

        // Regular Latin-1 word without UTF-8 encoding stays untouched
        assert_eq!(fix_fb_mojibake("café"), "café");
    }

    #[test]
    fn imports_fb_json_with_photos_blocks_traversal_and_dedups_reimport() {
        let export_root = temp_dir("export");
        let media_dir = temp_dir("media");
        let outside_secret = temp_dir("outside");
        fs::create_dir_all(export_root.join("messages/inbox/dat_123/photos")).unwrap();
        fs::create_dir_all(&outside_secret).unwrap();

        let good_photo = export_root.join("messages/inbox/dat_123/photos/p1.png");
        fs::write(&good_photo, sample_png()).unwrap();
        let secret_file = outside_secret.join("secret.png");
        fs::write(&secret_file, sample_png()).unwrap();

        let fb_json = r#"{
            "title": "Nguy\u00e1\u00bb\u0085n \u00c4\u0090\u00e1\u00ba\u00a1t",
            "thread_path": "inbox/dat_123",
            "messages": [
                {
                    "sender_name": "Nguy\u00e1\u00bb\u0085n \u00c4\u0090\u00e1\u00ba\u00a1t",
                    "timestamp_ms": 1735689600000,
                    "content": "H\u00e1\u00bb\u00a3p \u00c4\u0091\u00e1\u00bb\u0093ng \u00c4\u0091\u00c3\u00a3 k\u00c3\u00bd",
                    "photos": [
                        { "uri": "messages/inbox/dat_123/photos/p1.png" }
                    ]
                },
                {
                    "sender_name": "Attacker",
                    "timestamp_ms": 1735689700000,
                    "content": "traversal test",
                    "photos": [
                        { "uri": "../../../../../etc/passwd" },
                        { "uri": "/etc/passwd" }
                    ]
                }
            ]
        }"#;
        fs::write(
            export_root.join("messages/inbox/dat_123/message_1.json"),
            fb_json,
        )
        .unwrap();

        let canonical_root = fs::canonicalize(&export_root).unwrap();
        let json_dir = canonical_root.join("messages/inbox/dat_123");
        assert!(resolve_safe_fb_photo_path(
            &canonical_root,
            &json_dir,
            "../../../../../etc/passwd"
        )
        .is_none());
        assert!(resolve_safe_fb_photo_path(&canonical_root, &json_dir, "/etc/passwd").is_none());
        assert!(resolve_safe_fb_photo_path(
            &canonical_root,
            &json_dir,
            "messages/inbox/dat_123/photos/p1.png"
        )
        .is_some());

        let store = MediaStore::new(media_dir.clone());
        let mut db = ArchiveDb::open_in_memory().unwrap();

        let report1 =
            import_facebook_paths(&mut db, &store, std::slice::from_ref(&export_root), 420, |_| {})
                .unwrap();
        assert_eq!(report1.files_scanned, 1);
        assert_eq!(report1.threads_imported, 1);
        assert_eq!(report1.messages_imported, 3); // 1 msg + 2 traversal photo entries (no media imported for traversal)
        assert_eq!(report1.media_imported, 1);

        // Search repaired Vietnamese text without accents
        let res = db
            .search_messages(&SearchQuery {
                query: "hop dong da ky".to_string(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(res.total_matched, 1);
        assert_eq!(res.items[0].thread_title, "Nguyễn Đạt");
        assert_eq!(res.items[0].body, "Hợp đồng đã ký");
        assert!(res.items[0].media_sha256.is_some());

        // Re-importing the exact same directory MUST insert 0 duplicates
        let report2 =
            import_facebook_paths(&mut db, &store, std::slice::from_ref(&export_root), 420, |_| {})
                .unwrap();
        assert_eq!(report2.messages_imported, 0);

        let stats = db.get_stats().unwrap();
        assert_eq!(stats.message_count, 3);
        assert_eq!(stats.media_count, 1);
        db.check_fts_integrity().unwrap();

        let _ = fs::remove_dir_all(&export_root);
        let _ = fs::remove_dir_all(&media_dir);
        let _ = fs::remove_dir_all(&outside_secret);
    }
}
