use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::archive::text::Sha256;
use crate::image_viewer::{
    copy_validated_file_to_preview_cache, detect_image_format, extract_image_dimensions,
    is_valid_image_id, ValidatedPreviewImage, MAX_HTTP_IMAGE_BYTES,
};

pub const KNOWN_MEDIA_EXTENSIONS: &[&str] = &["jpg", "png", "webp", "gif", "bmp", "heic", "avif"];
const HEADER_SNIFF_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub struct StoredMedia {
    pub sha256: String,
    pub ext: String,
    pub mime: String,
    pub size_bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub rel_path: String,
}

struct SniffedMedia {
    sha256: String,
    format: crate::image_viewer::ImageFormat,
    dims: Option<(u32, u32)>,
    size_bytes: u64,
}

#[cfg(unix)]
pub fn set_unix_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
pub fn set_unix_mode(_path: &Path, _mode: u32) {}

pub fn default_archive_root_dir() -> Result<PathBuf, String> {
    let base = dirs::data_dir()
        .or_else(|| {
            std::env::var_os("HOME").map(|h| {
                PathBuf::from(h)
                    .join("Library")
                    .join("Application Support")
            })
        })
        .ok_or_else(|| "cannot resolve Application Support directory".to_string())?;
    Ok(base.join("ChatHub"))
}

pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn mime_for_known_extension(ext: &str) -> Option<&'static str> {
    match ext {
        "jpg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        "heic" => Some("image/heic"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

pub fn media_rel_path(sha256: &str, ext: &str) -> String {
    format!("{}/{sha256}.{ext}", &sha256[..2])
}

#[derive(Debug, Clone)]
pub struct MediaStore {
    media_dir: PathBuf,
}

impl MediaStore {
    pub fn new(media_dir: PathBuf) -> Self {
        Self { media_dir }
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.media_dir.join(".tmp")
    }

    pub fn ensure_dirs(&self) -> Result<(), String> {
        if let Some(parent) = self.media_dir.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create archive root dir: {e}"))?;
            set_unix_mode(parent, 0o700);
        }
        fs::create_dir_all(&self.media_dir)
            .map_err(|e| format!("failed to create archive_media dir: {e}"))?;
        set_unix_mode(&self.media_dir, 0o700);

        let tmp = self.tmp_dir();
        fs::create_dir_all(&tmp)
            .map_err(|e| format!("failed to create archive_media/.tmp dir: {e}"))?;
        set_unix_mode(&tmp, 0o700);
        Ok(())
    }

    pub fn cleanup_tmp_dir(&self) {
        let tmp = self.tmp_dir();
        if let Ok(entries) = fs::read_dir(&tmp) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }

    pub fn allocate_temp_path(&self, job_id: u64, nonce_hex: &str) -> Result<PathBuf, String> {
        if !is_valid_image_id(nonce_hex) {
            return Err("invalid archive media temp nonce".to_string());
        }
        self.ensure_dirs()?;
        Ok(self.tmp_dir().join(format!("arc-{job_id}-{nonce_hex}.part")))
    }

    fn ensure_shard_dir(&self, sha256: &str) -> Result<PathBuf, String> {
        let shard = self.media_dir.join(&sha256[..2]);
        fs::create_dir_all(&shard)
            .map_err(|e| format!("failed to create media shard dir: {e}"))?;
        set_unix_mode(&shard, 0o700);
        Ok(shard)
    }

    /// Validates magic bytes, hashes with SHA-256, and stores content-addressed bytes
    /// at `archive_media/<2-hex>/<sha256>.<ext>` (`0o600`). Deduplicates existing hashes.
    pub fn store_bytes(&self, bytes: &[u8]) -> Result<StoredMedia, String> {
        if bytes.is_empty() || bytes.len() > MAX_HTTP_IMAGE_BYTES {
            return Err("archive media payload size out of bounds".to_string());
        }
        let format = detect_image_format(bytes)
            .ok_or_else(|| "archive media failed magic-byte validation".to_string())?;
        let dims = extract_image_dimensions(bytes, format);

        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let sha256 = hasher.finalize_hex();
        let ext = format.extension();
        let rel_path = media_rel_path(&sha256, ext);

        self.ensure_dirs()?;
        let shard = self.ensure_shard_dir(&sha256)?;
        let abs_path = shard.join(format!("{sha256}.{ext}"));

        if !abs_path.exists() {
            let tmp_path = self.tmp_dir().join(format!("mem-{sha256}.part"));
            let mut opts = OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts
                .open(&tmp_path)
                .map_err(|e| format!("failed to create temp media file: {e}"))?;
            if let Err(err) = f.write_all(bytes) {
                drop(f);
                let _ = fs::remove_file(&tmp_path);
                return Err(format!("failed to write temp media file: {err}"));
            }
            drop(f);
            set_unix_mode(&tmp_path, 0o600);
            if let Err(err) = fs::rename(&tmp_path, &abs_path) {
                let _ = fs::remove_file(&tmp_path);
                if !abs_path.exists() {
                    return Err(format!("failed to finalize media file: {err}"));
                }
            }
            set_unix_mode(&abs_path, 0o600);
        }

        let size_bytes = fs::metadata(&abs_path)
            .map(|m| m.len())
            .unwrap_or(bytes.len() as u64);

        Ok(StoredMedia {
            sha256,
            ext: ext.to_string(),
            mime: format.mime_type().to_string(),
            size_bytes,
            width: dims.map(|(w, _)| w),
            height: dims.map(|(_, h)| h),
            rel_path,
        })
    }

    fn sniff_and_hash_file(path: &Path) -> Result<SniffedMedia, String> {
        let meta = fs::metadata(path).map_err(|e| format!("media file missing: {e}"))?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_HTTP_IMAGE_BYTES as u64 {
            return Err("media file size out of bounds".to_string());
        }

        let mut file = File::open(path).map_err(|e| format!("failed to open media file: {e}"))?;
        let mut hasher = Sha256::new();
        let mut header = Vec::new();
        let mut buf = [0u8; 64 * 1024];
        let mut total: u64 = 0;

        loop {
            let n = file
                .read(&mut buf)
                .map_err(|e| format!("failed reading media file: {e}"))?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            if total > MAX_HTTP_IMAGE_BYTES as u64 {
                return Err("media file exceeded max bytes during read".to_string());
            }
            hasher.update(&buf[..n]);
            if header.len() < HEADER_SNIFF_BYTES {
                let take = (HEADER_SNIFF_BYTES - header.len()).min(n);
                header.extend_from_slice(&buf[..take]);
            }
        }

        let format = detect_image_format(&header)
            .ok_or_else(|| "downloaded media failed magic-byte validation".to_string())?;
        let dims = extract_image_dimensions(&header, format);
        let sha256 = hasher.finalize_hex();
        Ok(SniffedMedia {
            sha256,
            format,
            dims,
            size_bytes: total,
        })
    }

    /// Validates a WKDownload `.part` file in `archive_media/.tmp/`, moves it into
    /// content-addressed storage (`0o600`), and always cleans up `tmp_path` on error or dedup.
    pub fn finalize_downloaded_file(&self, tmp_path: &Path) -> Result<StoredMedia, String> {
        let fail = |msg: String| -> Result<StoredMedia, String> {
            let _ = fs::remove_file(tmp_path);
            Err(msg)
        };

        let SniffedMedia {
            sha256,
            format,
            dims,
            size_bytes,
        } = match Self::sniff_and_hash_file(tmp_path) {
            Ok(v) => v,
            Err(e) => return fail(e),
        };

        let ext = format.extension();
        let rel_path = media_rel_path(&sha256, ext);
        if let Err(e) = self.ensure_dirs() {
            return fail(e);
        }
        let shard = match self.ensure_shard_dir(&sha256) {
            Ok(s) => s,
            Err(e) => return fail(e),
        };
        let abs_path = shard.join(format!("{sha256}.{ext}"));

        if abs_path.exists() {
            let _ = fs::remove_file(tmp_path);
        } else {
            set_unix_mode(tmp_path, 0o600);
            if let Err(e) = fs::rename(tmp_path, &abs_path) {
                // Fallback across mount boundaries if rename fails.
                if let Err(copy_err) = fs::copy(tmp_path, &abs_path) {
                    let _ = fs::remove_file(&abs_path);
                    return fail(format!(
                        "failed to finalize downloaded media: rename={e}, copy={copy_err}"
                    ));
                }
                let _ = fs::remove_file(tmp_path);
            }
            set_unix_mode(&abs_path, 0o600);
        }

        Ok(StoredMedia {
            sha256,
            ext: ext.to_string(),
            mime: format.mime_type().to_string(),
            size_bytes,
            width: dims.map(|(w, _)| w),
            height: dims.map(|(_, h)| h),
            rel_path,
        })
    }

    /// Imports an existing local image (e.g. Facebook JSON export `photos/`) by copying into
    /// content-addressed storage without modifying the original source file.
    pub fn import_local_image_file(&self, src_path: &Path) -> Result<StoredMedia, String> {
        let SniffedMedia {
            sha256,
            format,
            dims,
            size_bytes,
        } = Self::sniff_and_hash_file(src_path)?;
        let ext = format.extension();
        let rel_path = media_rel_path(&sha256, ext);

        self.ensure_dirs()?;
        let shard = self.ensure_shard_dir(&sha256)?;
        let abs_path = shard.join(format!("{sha256}.{ext}"));

        if !abs_path.exists() {
            let tmp_path = self.tmp_dir().join(format!("imp-{sha256}.part"));
            fs::copy(src_path, &tmp_path)
                .map_err(|e| format!("failed copying local image: {e}"))?;
            set_unix_mode(&tmp_path, 0o600);
            if let Err(err) = fs::rename(&tmp_path, &abs_path) {
                let _ = fs::remove_file(&tmp_path);
                if !abs_path.exists() {
                    return Err(format!("failed finalizing imported image: {err}"));
                }
            }
            set_unix_mode(&abs_path, 0o600);
        }

        Ok(StoredMedia {
            sha256,
            ext: ext.to_string(),
            mime: format.mime_type().to_string(),
            size_bytes,
            width: dims.map(|(w, _)| w),
            height: dims.map(|(_, h)| h),
            rel_path,
        })
    }

    /// Resolves a stored media file strictly by 64-char lowercase hex SHA-256, verifying
    /// canonical containment inside `self.media_dir`.
    pub fn resolve_by_sha256(&self, sha256: &str) -> Option<(PathBuf, &'static str)> {
        if !is_valid_sha256_hex(sha256) {
            return None;
        }
        let canonical_root = fs::canonicalize(&self.media_dir).ok()?;
        let shard_dir = self.media_dir.join(&sha256[..2]);
        for &ext in KNOWN_MEDIA_EXTENSIONS {
            let candidate = shard_dir.join(format!("{sha256}.{ext}"));
            if candidate.is_file() {
                let canonical = fs::canonicalize(&candidate).ok()?;
                if canonical.starts_with(&canonical_root) {
                    let mime = mime_for_known_extension(ext)?;
                    return Some((canonical, mime));
                }
            }
        }
        None
    }

    /// Validates a database `rel_path` strictly matching `<2-hex>/<64-hex>.<known-ext>`
    /// and verifies canonical containment inside `self.media_dir`.
    pub fn resolve_safe_rel_path(&self, rel_path: &str) -> Option<PathBuf> {
        let mut parts = rel_path.split('/');
        let shard = parts.next()?;
        let filename = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        if shard.len() != 2 || !shard.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        let (stem, ext) = filename.rsplit_once('.')?;
        if !is_valid_sha256_hex(stem) || !stem.starts_with(shard) {
            return None;
        }
        mime_for_known_extension(ext)?;

        let canonical_root = fs::canonicalize(&self.media_dir).ok()?;
        let candidate = self.media_dir.join(shard).join(filename);
        let canonical = fs::canonicalize(&candidate).ok()?;
        if canonical.starts_with(&canonical_root) && canonical.is_file() {
            Some(canonical)
        } else {
            None
        }
    }

    pub fn remove_rel_path(&self, rel_path: &str) {
        if let Some(safe_path) = self.resolve_safe_rel_path(rel_path) {
            let _ = fs::remove_file(safe_path);
        }
    }

    pub fn wipe_all(&self) {
        if self.media_dir.exists() {
            if let Ok(entries) = fs::read_dir(&self.media_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        let _ = fs::remove_dir_all(&path);
                    } else {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
        }
        let _ = self.ensure_dirs();
    }

    /// Copy-on-open bridge to PA 3+ floating ImageViewer: copies archived image to
    /// `preview_cache_dir()` under a fresh token so closing the viewer NEVER deletes the archive copy.
    pub fn copy_to_preview_cache(
        &self,
        sha256: &str,
        new_preview_id: &str,
    ) -> Result<ValidatedPreviewImage, String> {
        let (abs_path, _mime) = self
            .resolve_by_sha256(sha256)
            .ok_or_else(|| "archived media file not found".to_string())?;
        copy_validated_file_to_preview_cache(&abs_path, new_preview_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_viewer::copy_validated_file_to_preview_cache_in_dir;

    fn sample_png(width: u32, height: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        buf.extend_from_slice(&13u32.to_be_bytes());
        buf.extend_from_slice(b"IHDR");
        buf.extend_from_slice(&width.to_be_bytes());
        buf.extend_from_slice(&height.to_be_bytes());
        buf.extend_from_slice(&[8, 6, 0, 0, 0]);
        buf
    }

    fn temp_media_dir(tag: &str) -> PathBuf {
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("chathub-archive-media-test-{tag}-{pid}-{nanos}"))
    }

    #[test]
    fn stores_dedups_validates_and_copies_to_preview_without_mutating_archive() {
        let dir = temp_media_dir("store");
        let preview_dir = temp_media_dir("preview");
        let store = MediaStore::new(dir.clone());

        let png = sample_png(640, 480);
        let first = store.store_bytes(&png).expect("store valid png");
        assert!(is_valid_sha256_hex(&first.sha256));
        assert_eq!(first.ext, "png");
        assert_eq!(first.mime, "image/png");
        assert_eq!(first.width, Some(640));
        assert_eq!(first.height, Some(480));
        let first_path = store
            .resolve_safe_rel_path(&first.rel_path)
            .expect("resolve stored path");
        assert!(first_path.exists());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = fs::metadata(&first_path).unwrap().permissions().mode() & 0o777;
            let dir_mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600);
            assert_eq!(dir_mode, 0o700);
        }

        // Content-addressed dedup returns identical sha256 & rel_path
        let second = store.store_bytes(&png).expect("dedup valid png");
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(first.rel_path, second.rel_path);

        // Rejects HTML & SVG payloads
        assert!(store.store_bytes(b"<html><script>alert(1)</script></html>").is_err());
        assert!(store.store_bytes(b"<svg xmlns='http://www.w3.org/2000/svg'></svg>").is_err());

        // Rejects traversal in resolve_by_sha256 / resolve_safe_rel_path
        assert!(store.resolve_by_sha256("../etc/passwd").is_none());
        assert!(store.resolve_safe_rel_path("../../etc/passwd").is_none());
        assert!(store.resolve_by_sha256(&first.sha256).is_some());

        // Copy-on-open into preview dir; deleting preview copy keeps archive file intact
        let token = "0123456789abcdef0123456789abcdef";
        let preview =
            copy_validated_file_to_preview_cache_in_dir(&preview_dir, &first_path, token)
                .expect("copy to preview cache");
        assert!(preview.file_path.exists());
        assert_ne!(preview.file_path, first_path);
        fs::remove_file(&preview.file_path).unwrap();
        assert!(first_path.exists(), "archive media file must stay intact");

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&preview_dir);
    }

    #[test]
    fn finalizes_downloaded_file_and_cleans_invalid_temp() {
        let dir = temp_media_dir("dl");
        let store = MediaStore::new(dir.clone());
        let tmp_good = store
            .allocate_temp_path(1, "abcdef0123456789abcdef0123456789")
            .unwrap();
        fs::write(&tmp_good, sample_png(320, 240)).unwrap();
        let stored = store.finalize_downloaded_file(&tmp_good).expect("finalize good");
        assert!(!tmp_good.exists());
        assert!(store.resolve_safe_rel_path(&stored.rel_path).is_some());

        let tmp_bad = store
            .allocate_temp_path(2, "fedcba9876543210fedcba9876543210")
            .unwrap();
        fs::write(&tmp_bad, b"<!DOCTYPE html>not an image").unwrap();
        assert!(store.finalize_downloaded_file(&tmp_bad).is_err());
        assert!(!tmp_bad.exists(), "invalid temp file must be deleted");

        let _ = fs::remove_dir_all(&dir);
    }
}
