use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tao::dpi::{LogicalPosition, LogicalSize};
use tao::monitor::MonitorHandle;
use wry::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use wry::http::{Response, StatusCode};

use crate::webview_mac::{release_download_destination, reserve_download_destination};

pub const MAX_BASE64_IMAGE_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_HTTP_IMAGE_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_VIEWER_WINDOWS: usize = 6;
pub const VIEWER_CHROME_HEIGHT: f64 = 42.0;
pub const VIEWER_MIN_WIDTH: f64 = 420.0;
pub const VIEWER_MIN_HEIGHT: f64 = 340.0;
pub const VIEWER_CASCADE_STEP: f64 = 28.0;
pub const PREVIEW_PROTOCOL_SCHEME: &str = "chathub-preview";
pub const PREVIEW_VIEWER_URL: &str = "chathub-preview://localhost/viewer.html";

const STAGE_PADDING: f64 = 16.0;
const HEADER_SNIFF_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
    Bmp,
    Heic,
    Avif,
}

impl ImageFormat {
    pub fn mime_type(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Webp => "image/webp",
            ImageFormat::Gif => "image/gif",
            ImageFormat::Bmp => "image/bmp",
            ImageFormat::Heic => "image/heic",
            ImageFormat::Avif => "image/avif",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Webp => "webp",
            ImageFormat::Gif => "gif",
            ImageFormat::Bmp => "bmp",
            ImageFormat::Heic => "heic",
            ImageFormat::Avif => "avif",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ValidatedPreviewImage {
    pub image_id: String,
    pub file_path: PathBuf,
    pub format: ImageFormat,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct PreviewEntry {
    pub path: PathBuf,
    pub mime: &'static str,
}

pub type PreviewProtocolRegistry = Arc<Mutex<HashMap<String, PreviewEntry>>>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn monitor_rect_from_handle(monitor: &MonitorHandle) -> MonitorRect {
    let scale = monitor.scale_factor();
    let pos: LogicalPosition<f64> = monitor.position().to_logical(scale);
    let size: LogicalSize<f64> = monitor.size().to_logical(scale);
    MonitorRect {
        x: pos.x,
        y: pos.y,
        width: size.width.max(640.0),
        height: size.height.max(480.0),
    }
}

pub fn is_valid_image_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn is_viewer_ipc_origin_allowed(uri: &str) -> bool {
    let Ok(parsed) = url::Url::parse(uri) else {
        return false;
    };
    parsed.scheme() == PREVIEW_PROTOCOL_SCHEME
        && parsed.host_str() == Some("localhost")
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.path() == "/viewer.html"
}

pub fn strip_data_url_base64(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("data:") {
        if let Some(idx) = rest.find(";base64,") {
            return &rest[idx + ";base64,".len()..];
        }
    }
    trimmed
}

fn b64_val(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Pure-Rust strict Base64 decoder that checks maximum decoded size before allocating.
pub fn decode_base64_with_limit(input: &str, max_bytes: usize) -> Result<Vec<u8>, ()> {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err(());
    }

    let len = bytes.len();
    let pad = if bytes[len - 1] == b'=' {
        if bytes[len - 2] == b'=' {
            2
        } else {
            1
        }
    } else {
        0
    };
    let expected_len = (len / 4) * 3 - pad;
    if expected_len > max_bytes {
        return Err(());
    }

    let mut out = Vec::with_capacity(expected_len);
    let chunks = len / 4;
    for chunk_idx in 0..chunks {
        let i = chunk_idx * 4;
        let is_last = chunk_idx + 1 == chunks;
        let (b0, b1, b2, b3) = (bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]);

        let v0 = b64_val(b0).ok_or(())?;
        let v1 = b64_val(b1).ok_or(())?;

        if b2 == b'=' {
            if !is_last || b3 != b'=' {
                return Err(());
            }
            out.push((v0 << 2) | (v1 >> 4));
        } else if b3 == b'=' {
            if !is_last {
                return Err(());
            }
            let v2 = b64_val(b2).ok_or(())?;
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
        } else {
            let v2 = b64_val(b2).ok_or(())?;
            let v3 = b64_val(b3).ok_or(())?;
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
            out.push((v2 << 6) | v3);
        }
    }
    Ok(out)
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>, ()> {
    decode_base64_with_limit(input, MAX_BASE64_IMAGE_BYTES)
}

fn is_valid_bmp_dib_size(dib_size: u32) -> bool {
    matches!(dib_size, 12 | 40 | 52 | 56 | 64 | 108 | 124)
}

/// Validates exact binary magic bytes for supported raster image formats.
/// Explicitly rejects HTML, SVG, JS, PDF, ZIP, ELF, PE/MZ, Mach-O, and MP4 videos.
pub fn detect_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some(ImageFormat::Png);
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some(ImageFormat::Gif);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageFormat::Webp);
    }
    if bytes.len() >= 26 && &bytes[..2] == b"BM" {
        let dib_size = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
        if is_valid_bmp_dib_size(dib_size) {
            return Some(ImageFormat::Bmp);
        }
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let box_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        if box_size >= 12 {
            let major = &bytes[8..12];
            if major == b"avif" || major == b"avis" {
                return Some(ImageFormat::Avif);
            }
            if matches!(major, b"heic" | b"heix" | b"hevc" | b"hevx") {
                return Some(ImageFormat::Heic);
            }
            if matches!(major, b"mif1" | b"msf1") {
                let scan_end = bytes.len().min(box_size).min(256);
                let mut offset = 16;
                while offset + 4 <= scan_end {
                    let brand = &bytes[offset..offset + 4];
                    if brand == b"avif" || brand == b"avis" {
                        return Some(ImageFormat::Avif);
                    }
                    if matches!(brand, b"heic" | b"heix" | b"hevc" | b"hevx") {
                        return Some(ImageFormat::Heic);
                    }
                    offset += 4;
                }
                return Some(ImageFormat::Heic);
            }
        }
    }
    None
}

fn sanitize_dims(w: u32, h: u32) -> Option<(u32, u32)> {
    if w > 0 && h > 0 && w <= 65_535 && h <= 65_535 {
        Some((w, h))
    } else {
        None
    }
}

fn parse_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    while pos + 1 < bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;

        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if pos + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            break;
        }

        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof {
            if seg_len >= 7 {
                let height = u16::from_be_bytes([bytes[pos + 3], bytes[pos + 4]]) as u32;
                let width = u16::from_be_bytes([bytes[pos + 5], bytes[pos + 6]]) as u32;
                return sanitize_dims(width, height);
            }
            return None;
        }
        pos += seg_len;
    }
    None
}

fn parse_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 25 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    match &bytes[12..16] {
        b"VP8 " => {
            if bytes.len() >= 30 && bytes[23] == 0x9D && bytes[24] == 0x01 && bytes[25] == 0x2A {
                let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
                let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
                sanitize_dims(w, h)
            } else {
                None
            }
        }
        b"VP8L" => {
            if bytes.len() >= 25 && bytes[20] == 0x2F {
                let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
                let w = (bits & 0x3FFF) + 1;
                let h = ((bits >> 14) & 0x3FFF) + 1;
                sanitize_dims(w, h)
            } else {
                None
            }
        }
        b"VP8X" => {
            if bytes.len() >= 30 {
                let w =
                    1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
                let h =
                    1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
                sanitize_dims(w, h)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn extract_image_dimensions(bytes: &[u8], fmt: ImageFormat) -> Option<(u32, u32)> {
    match fmt {
        ImageFormat::Png => {
            if bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
                let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
                let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
                sanitize_dims(w, h)
            } else {
                None
            }
        }
        ImageFormat::Gif => {
            if bytes.len() >= 10 {
                let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
                let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
                sanitize_dims(w, h)
            } else {
                None
            }
        }
        ImageFormat::Bmp => {
            if bytes.len() >= 26 {
                let dib_size = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
                if dib_size == 12 {
                    let w = u16::from_le_bytes([bytes[18], bytes[19]]) as u32;
                    let h = u16::from_le_bytes([bytes[20], bytes[21]]) as u32;
                    sanitize_dims(w, h)
                } else if dib_size >= 40 {
                    let w =
                        i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
                    let h =
                        i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
                    sanitize_dims(w, h)
                } else {
                    None
                }
            } else {
                None
            }
        }
        ImageFormat::Webp => parse_webp_dimensions(bytes),
        ImageFormat::Jpeg => parse_jpeg_dimensions(bytes),
        ImageFormat::Heic | ImageFormat::Avif => None,
    }
}

pub fn preview_cache_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Caches")
            .join("local.chathub.mac.rust")
            .join("preview"),
    )
}

#[cfg(unix)]
fn set_unix_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn set_unix_mode(_path: &Path, _mode: u32) {}

pub fn ensure_preview_cache_dir() -> Result<PathBuf, String> {
    let dir = preview_cache_dir().ok_or_else(|| "HOME not set".to_string())?;
    fs::create_dir_all(&dir).map_err(|e| format!("failed to create preview cache dir: {e}"))?;
    set_unix_mode(&dir, 0o700);
    Ok(dir)
}

pub fn cleanup_preview_cache_dir() {
    if let Some(dir) = preview_cache_dir() {
        if dir.exists() {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

pub fn allocate_preview_temp_path(request_id: u64, nonce_hex: &str) -> Result<PathBuf, String> {
    if !is_valid_image_id(nonce_hex) {
        return Err("invalid preview temp nonce".to_string());
    }
    let dir = ensure_preview_cache_dir()?;
    Ok(dir.join(format!("dl-{request_id}-{nonce_hex}.part")))
}

pub fn write_preview_image_bytes_in_dir(
    dir: &Path,
    bytes: &[u8],
    token_hex: &str,
) -> Result<ValidatedPreviewImage, String> {
    if !is_valid_image_id(token_hex) {
        return Err("invalid preview token".to_string());
    }
    if bytes.is_empty() || bytes.len() > MAX_BASE64_IMAGE_BYTES {
        return Err("image payload size out of bounds".to_string());
    }
    let format =
        detect_image_format(bytes).ok_or_else(|| "unsupported or invalid image format".to_string())?;
    let dims = extract_image_dimensions(bytes, format);

    fs::create_dir_all(dir).map_err(|e| format!("failed to create cache dir: {e}"))?;
    set_unix_mode(dir, 0o700);

    let file_path = dir.join(format!("{token_hex}.{}", format.extension()));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let mut file = opts
        .open(&file_path)
        .map_err(|e| format!("failed to create preview file: {e}"))?;
    if let Err(err) = file.write_all(bytes) {
        drop(file);
        let _ = fs::remove_file(&file_path);
        return Err(format!("failed to write preview image: {err}"));
    }
    drop(file);
    set_unix_mode(&file_path, 0o600);

    Ok(ValidatedPreviewImage {
        image_id: token_hex.to_string(),
        file_path,
        format,
        width: dims.map(|(w, _)| w),
        height: dims.map(|(_, h)| h),
    })
}

pub fn write_preview_image_bytes(
    bytes: &[u8],
    token_hex: &str,
) -> Result<ValidatedPreviewImage, String> {
    let dir = ensure_preview_cache_dir()?;
    write_preview_image_bytes_in_dir(&dir, bytes, token_hex)
}

pub fn validate_and_finalize_downloaded_preview_in_dir(
    dir: &Path,
    tmp_path: &Path,
    new_hex_id: &str,
) -> Result<ValidatedPreviewImage, String> {
    let fail = |msg: String| -> Result<ValidatedPreviewImage, String> {
        let _ = fs::remove_file(tmp_path);
        Err(msg)
    };

    if !is_valid_image_id(new_hex_id) {
        return fail("invalid preview token".to_string());
    }
    let meta = match fs::metadata(tmp_path) {
        Ok(m) => m,
        Err(e) => return fail(format!("downloaded file missing: {e}")),
    };
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_HTTP_IMAGE_BYTES as u64 {
        return fail("downloaded image size out of bounds".to_string());
    }

    let mut header = Vec::new();
    match File::open(tmp_path) {
        Ok(file) => {
            if let Err(e) = file.take(HEADER_SNIFF_BYTES as u64).read_to_end(&mut header) {
                return fail(format!("failed to read downloaded image header: {e}"));
            }
        }
        Err(e) => return fail(format!("failed to open downloaded image: {e}")),
    }

    let Some(format) = detect_image_format(&header) else {
        return fail("downloaded payload failed image magic-byte validation".to_string());
    };
    let dims = extract_image_dimensions(&header, format);

    set_unix_mode(tmp_path, 0o600);
    let final_path = dir.join(format!("{new_hex_id}.{}", format.extension()));
    if let Err(e) = fs::rename(tmp_path, &final_path) {
        return fail(format!("failed to finalize preview file: {e}"));
    }
    set_unix_mode(&final_path, 0o600);

    Ok(ValidatedPreviewImage {
        image_id: new_hex_id.to_string(),
        file_path: final_path,
        format,
        width: dims.map(|(w, _)| w),
        height: dims.map(|(_, h)| h),
    })
}

pub fn validate_and_finalize_downloaded_preview(
    tmp_path: &Path,
    new_hex_id: &str,
) -> Result<ValidatedPreviewImage, String> {
    let dir = ensure_preview_cache_dir()?;
    validate_and_finalize_downloaded_preview_in_dir(&dir, tmp_path, new_hex_id)
}

/// Copies a validated local image file (e.g., from `archive_media/`) into `dir` under a fresh
/// preview ID so closing the floating Image Viewer never removes the archived original.
pub fn copy_validated_file_to_preview_cache_in_dir(
    dir: &Path,
    src_path: &Path,
    new_hex_id: &str,
) -> Result<ValidatedPreviewImage, String> {
    if !is_valid_image_id(new_hex_id) {
        return Err("invalid preview token".to_string());
    }
    let meta = fs::metadata(src_path).map_err(|e| format!("source image missing: {e}"))?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_HTTP_IMAGE_BYTES as u64 {
        return Err("source image size out of bounds".to_string());
    }

    let mut header = Vec::new();
    let file = File::open(src_path).map_err(|e| format!("failed to open source image: {e}"))?;
    file.take(HEADER_SNIFF_BYTES as u64)
        .read_to_end(&mut header)
        .map_err(|e| format!("failed to read source image header: {e}"))?;

    let format = detect_image_format(&header)
        .ok_or_else(|| "source payload failed image magic-byte validation".to_string())?;
    let dims = extract_image_dimensions(&header, format);

    fs::create_dir_all(dir).map_err(|e| format!("failed to create preview cache dir: {e}"))?;
    set_unix_mode(dir, 0o700);

    let final_path = dir.join(format!("{new_hex_id}.{}", format.extension()));
    fs::copy(src_path, &final_path).map_err(|e| format!("failed to copy preview image: {e}"))?;
    set_unix_mode(&final_path, 0o600);

    Ok(ValidatedPreviewImage {
        image_id: new_hex_id.to_string(),
        file_path: final_path,
        format,
        width: dims.map(|(w, _)| w),
        height: dims.map(|(_, h)| h),
    })
}

pub fn copy_validated_file_to_preview_cache(
    src_path: &Path,
    new_hex_id: &str,
) -> Result<ValidatedPreviewImage, String> {
    let dir = ensure_preview_cache_dir()?;
    copy_validated_file_to_preview_cache_in_dir(&dir, src_path, new_hex_id)
}

fn plain_response(status: StatusCode, body: &'static [u8]) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .body(Cow::Borrowed(body))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(body)))
}

/// Strictly serves only `/viewer.html` and registered `/image/<32-hex>` entries from memory.
/// Rejects path traversal, arbitrary filenames, and unregistered IDs.
pub fn build_protocol_response(
    uri_path: &str,
    viewer_html: &str,
    registry: &PreviewProtocolRegistry,
) -> Response<Cow<'static, [u8]>> {
    if uri_path == "/viewer.html" {
        return Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, "text/html; charset=utf-8")
            .header(CACHE_CONTROL, "no-store")
            .body(Cow::Owned(viewer_html.as_bytes().to_vec()))
            .unwrap_or_else(|_| plain_response(StatusCode::INTERNAL_SERVER_ERROR, b"error"));
    }

    if let Some(id) = uri_path.strip_prefix("/image/") {
        if !is_valid_image_id(id) {
            return plain_response(StatusCode::BAD_REQUEST, b"invalid image id");
        }
        let entry = registry.lock().ok().and_then(|map| map.get(id).cloned());
        let Some(entry) = entry else {
            return plain_response(StatusCode::NOT_FOUND, b"not found");
        };
        let Ok(bytes) = fs::read(&entry.path) else {
            return plain_response(StatusCode::NOT_FOUND, b"missing image");
        };
        return Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, entry.mime)
            .header(CACHE_CONTROL, "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .body(Cow::Owned(bytes))
            .unwrap_or_else(|_| plain_response(StatusCode::INTERNAL_SERVER_ERROR, b"error"));
    }

    plain_response(StatusCode::NOT_FOUND, b"not found")
}

pub fn compute_viewer_window_size_for_bounds(
    img_w: Option<u32>,
    img_h: Option<u32>,
    monitor: Option<MonitorRect>,
) -> LogicalSize<f64> {
    let (mon_w, mon_h) = monitor
        .map(|m| (m.width, m.height))
        .unwrap_or((1440.0, 900.0));
    let max_w = (mon_w * 0.75).max(VIEWER_MIN_WIDTH);
    let max_h = (mon_h * 0.75).max(VIEWER_MIN_HEIGHT);
    let avail_w = (max_w - STAGE_PADDING).max(200.0);
    let avail_h = (max_h - VIEWER_CHROME_HEIGHT - STAGE_PADDING).max(200.0);

    match (img_w.filter(|&w| w > 0), img_h.filter(|&h| h > 0)) {
        (Some(w), Some(h)) => {
            let iw = w as f64;
            let ih = h as f64;
            let scale = (avail_w / iw).min(avail_h / ih).min(1.0);
            let win_w = (iw * scale + STAGE_PADDING).clamp(VIEWER_MIN_WIDTH, max_w).round();
            let win_h = (ih * scale + VIEWER_CHROME_HEIGHT + STAGE_PADDING)
                .clamp(VIEWER_MIN_HEIGHT, max_h)
                .round();
            LogicalSize::new(win_w, win_h)
        }
        _ => LogicalSize::new(
            760.0_f64.clamp(VIEWER_MIN_WIDTH, max_w).round(),
            580.0_f64.clamp(VIEWER_MIN_HEIGHT, max_h).round(),
        ),
    }
}

pub fn compute_viewer_window_size(
    img_w: Option<u32>,
    img_h: Option<u32>,
    monitor: Option<&MonitorHandle>,
) -> LogicalSize<f64> {
    let rect = monitor.map(monitor_rect_from_handle);
    compute_viewer_window_size_for_bounds(img_w, img_h, rect)
}

pub fn clamp_position_to_monitor(
    pos: LogicalPosition<f64>,
    win_size: LogicalSize<f64>,
    monitor: Option<MonitorRect>,
) -> LogicalPosition<f64> {
    let Some(m) = monitor else {
        return LogicalPosition::new(pos.x.round(), pos.y.round());
    };
    let min_x = m.x;
    let min_y = m.y + 28.0;
    let max_x = (m.x + m.width - win_size.width).max(min_x);
    let max_y = (m.y + m.height - win_size.height).max(min_y);
    LogicalPosition::new(
        pos.x.clamp(min_x, max_x).round(),
        pos.y.clamp(min_y, max_y).round(),
    )
}

pub fn compute_initial_or_cascade_position(
    win_size: LogicalSize<f64>,
    main_bounds: Option<MonitorRect>,
    last_viewer_pos: Option<LogicalPosition<f64>>,
    monitor: Option<MonitorRect>,
) -> LogicalPosition<f64> {
    if let Some(prev) = last_viewer_pos {
        let candidate =
            LogicalPosition::new(prev.x + VIEWER_CASCADE_STEP, prev.y + VIEWER_CASCADE_STEP);
        let clamped = clamp_position_to_monitor(candidate, win_size, monitor);
        if (clamped.x - prev.x).abs() < 8.0 && (clamped.y - prev.y).abs() < 8.0 {
            if let Some(m) = monitor {
                return clamp_position_to_monitor(
                    LogicalPosition::new(m.x + 56.0, m.y + 64.0),
                    win_size,
                    monitor,
                );
            }
        }
        return clamped;
    }

    if let Some(main_r) = main_bounds {
        let centered = LogicalPosition::new(
            main_r.x + (main_r.width - win_size.width) * 0.5,
            main_r.y + (main_r.height - win_size.height) * 0.5,
        );
        return clamp_position_to_monitor(centered, win_size, monitor);
    }

    if let Some(m) = monitor {
        let centered = LogicalPosition::new(
            m.x + (m.width - win_size.width) * 0.5,
            m.y + (m.height - win_size.height) * 0.5,
        );
        return clamp_position_to_monitor(centered, win_size, Some(m));
    }

    LogicalPosition::new(120.0, 90.0)
}

/// Copies the actual bitmap image file onto the macOS system pasteboard (`NSPasteboard`).
#[cfg(target_os = "macos")]
pub fn copy_image_file_to_pasteboard(path: &Path) -> bool {
    use objc2::runtime::ProtocolObject;
    use objc2::AnyThread;
    use objc2_app_kit::{NSImage, NSPasteboard, NSPasteboardWriting};
    use objc2_foundation::{NSArray, NSString};

    let ns_path = NSString::from_str(&path.to_string_lossy());
    let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &ns_path) else {
        return false;
    };
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let writing_obj: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*image);
    let objects = NSArray::from_slice(&[writing_obj]);
    pasteboard.writeObjects(&objects)
}

#[cfg(not(target_os = "macos"))]
pub fn copy_image_file_to_pasteboard(_path: &Path) -> bool {
    false
}

/// Copies a validated preview image into `~/Downloads` using the app's existing
/// collision-safe download path reservation helper.
pub fn save_preview_image_to_downloads(path: &Path, suggested_name: &str) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty())
        .unwrap_or("png");
    let trimmed = suggested_name.trim();
    let base_name = if trimmed.is_empty() {
        format!("chathub-image.{ext}")
    } else if Path::new(trimmed)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        trimmed.to_string()
    } else {
        format!("{trimmed}.{ext}")
    };

    let dest = reserve_download_destination(&base_name);
    let copy_result = fs::copy(path, &dest);
    release_download_destination(&dest);

    match copy_result {
        Ok(_) => Ok(dest
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image")
            .to_string()),
        Err(err) => Err(format!("failed to save image: {err}")),
    }
}

#[cfg(target_os = "macos")]
pub fn open_preview_image_in_mac_preview(path: &Path) -> Result<(), String> {
    open::with_detached(path, "Preview").map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
pub fn open_preview_image_in_mac_preview(path: &Path) -> Result<(), String> {
    open::that_detached(path).map_err(|e| e.to_string())
}

/// Marks the main ChatHub window explicitly as a macOS Stage Manager primary window so
/// auxiliary image viewers can stay alongside it without Stage Manager sweeping ChatHub away.
#[cfg(target_os = "macos")]
pub fn configure_main_window_stage_manager(main_window: &tao::window::Window) {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
    use objc2_foundation::MainThreadMarker;
    use tao::platform::macos::WindowExtMacOS;

    if MainThreadMarker::new().is_none() {
        return;
    }
    let ptr = main_window.ns_window() as *const NSWindow;
    // SAFETY: `main_window` is a live `tao::window::Window` on the macOS main thread,
    // so its non-null `ns_window()` pointer refers to a valid AppKit `NSWindow`.
    let Some(main_ns) = (unsafe { ptr.as_ref() }) else {
        return;
    };
    let current = main_ns.collectionBehavior();
    let stage_role_mask = NSWindowCollectionBehavior::Primary
        | NSWindowCollectionBehavior::Auxiliary
        | NSWindowCollectionBehavior::CanJoinAllApplications;
    let next = (current & !stage_role_mask) | NSWindowCollectionBehavior::Primary;
    main_ns.setCollectionBehavior(next);
}

#[cfg(not(target_os = "macos"))]
pub fn configure_main_window_stage_manager(_main_window: &tao::window::Window) {}

/// Configures a floating image viewer window so macOS Stage Manager ("One at a time")
/// keeps the main ChatHub window visible alongside it:
/// - Unpinned: `Auxiliary | FullScreenAuxiliary | MoveToActiveSpace` and attached as a
///   child window above `main_window` so opening/focusing the viewer never swaps ChatHub
///   into the left Stage Manager strip.
/// - Pinned (`📌`): detached from `main_window` with `CanJoinAllApplications |
///   FullScreenAuxiliary | CanJoinAllSpaces` so it stays floating across Stage Manager
///   app switches (e.g., over Chrome/Excel) without hiding ChatHub.
#[cfg(target_os = "macos")]
pub fn sync_viewer_window_stage_manager(
    viewer_window: &tao::window::Window,
    main_window: &tao::window::Window,
    pinned: bool,
    attach_if_unpinned: bool,
) {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior, NSWindowOrderingMode};
    use objc2_foundation::MainThreadMarker;
    use tao::platform::macos::WindowExtMacOS;

    if MainThreadMarker::new().is_none() {
        return;
    }
    let viewer_ptr = viewer_window.ns_window() as *const NSWindow;
    let main_ptr = main_window.ns_window() as *const NSWindow;
    // SAFETY: Both `viewer_window` and `main_window` are live `tao::window::Window`
    // instances on the macOS main thread; non-null pointers refer to valid `NSWindow` objects.
    let (Some(viewer_ns), Some(main_ns)) = (unsafe { (viewer_ptr.as_ref(), main_ptr.as_ref()) })
    else {
        return;
    };
    if std::ptr::eq(viewer_ns, main_ns) {
        return;
    }

    let current = viewer_ns.collectionBehavior();
    let clear_mask = NSWindowCollectionBehavior::Primary
        | NSWindowCollectionBehavior::Auxiliary
        | NSWindowCollectionBehavior::CanJoinAllApplications
        | NSWindowCollectionBehavior::FullScreenPrimary
        | NSWindowCollectionBehavior::FullScreenAuxiliary
        | NSWindowCollectionBehavior::FullScreenNone
        | NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::MoveToActiveSpace;
    let base = current & !clear_mask;
    viewer_ns.setHidesOnDeactivate(false);

    if pinned {
        main_ns.removeChildWindow(viewer_ns);
        let next = base
            | NSWindowCollectionBehavior::CanJoinAllApplications
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::CanJoinAllSpaces;
        viewer_ns.setCollectionBehavior(next);
    } else {
        let next = base
            | NSWindowCollectionBehavior::Auxiliary
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::MoveToActiveSpace;
        viewer_ns.setCollectionBehavior(next);
        if attach_if_unpinned {
            // SAFETY: `main_ns` and `viewer_ns` are distinct live `NSWindow` objects on
            // the main thread (checked above), so no parent-child cycle can occur.
            unsafe {
                main_ns.addChildWindow_ordered(viewer_ns, NSWindowOrderingMode::Above);
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn sync_viewer_window_stage_manager(
    _viewer_window: &tao::window::Window,
    _main_window: &tao::window::Window,
    _pinned: bool,
    _attach_if_unpinned: bool,
) {
}

/// Re-orders an attached unpinned viewer window either `Above` or `Below` `main_window`
/// while preserving the AppKit parent-child relationship so macOS Stage Manager ("One at a time")
/// keeps both windows in the same stage without sweeping ChatHub away.
#[cfg(target_os = "macos")]
pub fn order_viewer_window_relative_to_parent(
    viewer_window: &tao::window::Window,
    main_window: &tao::window::Window,
    above: bool,
) {
    use objc2_app_kit::{NSWindow, NSWindowOrderingMode};
    use objc2_foundation::MainThreadMarker;
    use tao::platform::macos::WindowExtMacOS;

    if MainThreadMarker::new().is_none() {
        return;
    }
    let viewer_ptr = viewer_window.ns_window() as *const NSWindow;
    let main_ptr = main_window.ns_window() as *const NSWindow;
    // SAFETY: Both `viewer_window` and `main_window` are live `tao::window::Window`
    // instances on the macOS main thread; non-null pointers refer to valid `NSWindow` objects.
    let (Some(viewer_ns), Some(main_ns)) = (unsafe { (viewer_ptr.as_ref(), main_ptr.as_ref()) })
    else {
        return;
    };
    if std::ptr::eq(viewer_ns, main_ns) {
        return;
    }
    let mode = if above {
        NSWindowOrderingMode::Above
    } else {
        NSWindowOrderingMode::Below
    };
    // SAFETY: `main_ns` and `viewer_ns` are distinct live `NSWindow` objects on the main
    // thread (checked above). Calling `addChildWindow:ordered:` on an already-attached child
    // updates its relative ordering cleanly without detaching it from Stage Manager's stage.
    unsafe {
        main_ns.addChildWindow_ordered(viewer_ns, mode);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn order_viewer_window_relative_to_parent(
    _viewer_window: &tao::window::Window,
    _main_window: &tao::window::Window,
    _above: bool,
) {
}

/// Detaches a viewer window from `main_window`'s AppKit child-window list before closing.
#[cfg(target_os = "macos")]
pub fn detach_viewer_window_from_parent(
    viewer_window: &tao::window::Window,
    main_window: &tao::window::Window,
) {
    use objc2_app_kit::NSWindow;
    use objc2_foundation::MainThreadMarker;
    use tao::platform::macos::WindowExtMacOS;

    if MainThreadMarker::new().is_none() {
        return;
    }
    let viewer_ptr = viewer_window.ns_window() as *const NSWindow;
    let main_ptr = main_window.ns_window() as *const NSWindow;
    // SAFETY: Both `viewer_window` and `main_window` are live `tao::window::Window`
    // instances on the macOS main thread prior to drop.
    let (Some(viewer_ns), Some(main_ns)) = (unsafe { (viewer_ptr.as_ref(), main_ptr.as_ref()) })
    else {
        return;
    };
    if !std::ptr::eq(viewer_ns, main_ns) {
        main_ns.removeChildWindow(viewer_ns);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn detach_viewer_window_from_parent(
    _viewer_window: &tao::window::Window,
    _main_window: &tao::window::Window,
) {
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn sample_jpeg(width: u16, height: u16, sof_marker: u8) -> Vec<u8> {
        let mut buf = vec![0xFF, 0xD8];
        // APP0 segment (length 16)
        buf.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x10]);
        buf.extend_from_slice(&[0u8; 14]);
        // SOF segment (length 11): precision + height + width + components
        buf.extend_from_slice(&[0xFF, sof_marker, 0x00, 0x0B, 0x08]);
        buf.extend_from_slice(&height.to_be_bytes());
        buf.extend_from_slice(&width.to_be_bytes());
        buf.extend_from_slice(&[0x03, 0x01, 0x11, 0x00]);
        buf.extend_from_slice(&[0xFF, 0xD9]);
        buf
    }

    #[test]
    fn decodes_valid_and_rejects_invalid_base64() {
        assert_eq!(decode_base64(""), Ok(Vec::new()));
        assert_eq!(decode_base64("Zg=="), Ok(b"f".to_vec()));
        assert_eq!(decode_base64("Zm8="), Ok(b"fo".to_vec()));
        assert_eq!(decode_base64("Zm9v"), Ok(b"foo".to_vec()));
        assert_eq!(
            decode_base64("SGVsbG8gd29ybGQ="),
            Ok(b"Hello world".to_vec())
        );

        assert_eq!(
            strip_data_url_base64("data:image/png;base64,Zm9v"),
            "Zm9v"
        );

        // Invalid length, characters, misplaced padding, size limit exceeded
        assert_eq!(decode_base64("abc"), Err(()));
        assert_eq!(decode_base64("Zm9*"), Err(()));
        assert_eq!(decode_base64("=m9v"), Err(()));
        assert_eq!(decode_base64("Z=9v"), Err(()));
        assert_eq!(decode_base64("Zm=v"), Err(()));
        assert_eq!(decode_base64("Zm==Zm9v"), Err(()));
        assert_eq!(decode_base64_with_limit("SGVsbG8gd29ybGQ=", 5), Err(()));
    }

    #[test]
    fn detects_real_image_formats_and_rejects_non_image_payloads() {
        assert_eq!(
            detect_image_format(&sample_png(100, 100)),
            Some(ImageFormat::Png)
        );
        assert_eq!(
            detect_image_format(&sample_jpeg(800, 600, 0xC0)),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(
            detect_image_format(b"GIF89a\x20\x00\x20\x00"),
            Some(ImageFormat::Gif)
        );
        assert_eq!(
            detect_image_format(b"RIFF\x24\x00\x00\x00WEBPVP8L\x0d\x00\x00\x00\x2f\x00\x00\x00\x00"),
            Some(ImageFormat::Webp)
        );

        let mut bmp = vec![0u8; 26];
        bmp[0] = b'B';
        bmp[1] = b'M';
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        assert_eq!(detect_image_format(&bmp), Some(ImageFormat::Bmp));

        let heic = b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00mif1heic";
        assert_eq!(detect_image_format(heic), Some(ImageFormat::Heic));

        let avif = b"\x00\x00\x00\x1cftypmif1\x00\x00\x00\x00miafavif";
        assert_eq!(detect_image_format(avif), Some(ImageFormat::Avif));

        // Disguised / dangerous payloads MUST be rejected
        let rejected: &[&[u8]] = &[
            b"",
            b"<html><body><script>alert(1)</script></body></html>",
            b"<!DOCTYPE html><html></html>",
            b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>",
            b"<?xml version='1.0'?><svg></svg>",
            b"\xCF\xFA\xED\xFE\x07\x00\x00\x01\x03\x00\x00\x00", // Mach-O 64-bit
            b"\x7FELF\x02\x01\x01\x00\x00\x00\x00\x00",         // ELF
            b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00",      // PE/MZ
            b"PK\x03\x04\x14\x00\x00\x00",                      // ZIP
            b"%PDF-1.7\n%fake",                                 // PDF
            b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isommp41", // MP4 video
            b"BM not a real bitmap header at all!!",            // Text starting with BM
        ];
        for payload in rejected {
            assert_eq!(
                detect_image_format(payload),
                None,
                "must reject non-image payload"
            );
        }
    }

    #[test]
    fn extracts_dimensions_for_png_jpeg_gif_bmp_and_webp() {
        let png = sample_png(1920, 1080);
        assert_eq!(
            extract_image_dimensions(&png, ImageFormat::Png),
            Some((1920, 1080))
        );

        let jpg_baseline = sample_jpeg(1600, 900, 0xC0);
        assert_eq!(
            extract_image_dimensions(&jpg_baseline, ImageFormat::Jpeg),
            Some((1600, 900))
        );

        let jpg_progressive = sample_jpeg(1080, 2280, 0xC2);
        assert_eq!(
            extract_image_dimensions(&jpg_progressive, ImageFormat::Jpeg),
            Some((1080, 2280))
        );

        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&640u16.to_le_bytes());
        gif.extend_from_slice(&480u16.to_le_bytes());
        assert_eq!(
            extract_image_dimensions(&gif, ImageFormat::Gif),
            Some((640, 480))
        );

        let mut bmp = vec![0u8; 26];
        bmp[0] = b'B';
        bmp[1] = b'M';
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&320i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-240i32).to_le_bytes());
        assert_eq!(
            extract_image_dimensions(&bmp, ImageFormat::Bmp),
            Some((320, 240))
        );

        // WebP VP8L (width = 500 -> 499, height = 300 -> 299)
        let mut webp_l = b"RIFF\x20\x00\x00\x00WEBPVP8L\x0d\x00\x00\x00".to_vec();
        webp_l.push(0x2F);
        let bits = 499u32 | (299u32 << 14);
        webp_l.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(
            extract_image_dimensions(&webp_l, ImageFormat::Webp),
            Some((500, 300))
        );

        // WebP VP8X (width = 1280 -> 1279, height = 720 -> 719)
        let mut webp_x = vec![0u8; 30];
        webp_x[0..4].copy_from_slice(b"RIFF");
        webp_x[8..12].copy_from_slice(b"WEBP");
        webp_x[12..16].copy_from_slice(b"VP8X");
        let w_m1 = 1279u32;
        let h_m1 = 719u32;
        webp_x[24] = (w_m1 & 0xFF) as u8;
        webp_x[25] = ((w_m1 >> 8) & 0xFF) as u8;
        webp_x[26] = ((w_m1 >> 16) & 0xFF) as u8;
        webp_x[27] = (h_m1 & 0xFF) as u8;
        webp_x[28] = ((h_m1 >> 8) & 0xFF) as u8;
        webp_x[29] = ((h_m1 >> 16) & 0xFF) as u8;
        assert_eq!(
            extract_image_dimensions(&webp_x, ImageFormat::Webp),
            Some((1280, 720))
        );
    }

    #[test]
    fn computes_viewer_sizes_and_cascade_positions_within_monitor() {
        let mon = MonitorRect {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        };
        let max_w = 1440.0 * 0.75;
        let max_h = 900.0 * 0.75;

        // 16:9 wide landscape -> wide landscape capped at 75% monitor
        let wide = compute_viewer_window_size_for_bounds(Some(1920), Some(1080), Some(mon));
        assert!(wide.width <= max_w && wide.height <= max_h);
        assert!(wide.width > wide.height);

        // 9:19 tall portrait -> compact width, tall height capped at 75% monitor
        let tall = compute_viewer_window_size_for_bounds(Some(1080), Some(2280), Some(mon));
        assert!(tall.width <= max_w && tall.height <= max_h);
        assert!(tall.height > tall.width);
        assert!(tall.width >= VIEWER_MIN_WIDTH);

        // Tiny image -> clamped to minimum size
        let tiny = compute_viewer_window_size_for_bounds(Some(120), Some(120), Some(mon));
        assert_eq!(tiny, LogicalSize::new(VIEWER_MIN_WIDTH, VIEWER_MIN_HEIGHT));

        // Initial centered position & cascade (+28, +28)
        let main_r = MonitorRect {
            x: 100.0,
            y: 60.0,
            width: 1180.0,
            height: 760.0,
        };
        let p0 = compute_initial_or_cascade_position(wide, Some(main_r), None, Some(mon));
        let p1 = compute_initial_or_cascade_position(wide, Some(main_r), Some(p0), Some(mon));
        assert_eq!(p1.x, (p0.x + VIEWER_CASCADE_STEP).min(mon.width - wide.width));
        assert_eq!(
            p1.y,
            (p0.y + VIEWER_CASCADE_STEP).min(mon.height - wide.height)
        );
    }

    #[test]
    fn validates_cache_write_finalize_and_protocol_path_guards() {
        let tmp_dir =
            std::env::temp_dir().join(format!("chathub-imgviewer-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let id = "0123456789abcdef0123456789abcdef";
        let png = sample_png(640, 360);
        let validated = write_preview_image_bytes_in_dir(&tmp_dir, &png, id).unwrap();
        assert_eq!(validated.format, ImageFormat::Png);
        assert_eq!(validated.width, Some(640));
        assert_eq!(validated.height, Some(360));
        assert!(validated.file_path.exists());

        // Disguised HTML in downloaded .part file MUST fail and delete .part immediately
        let bad_part = tmp_dir.join("dl-1-bad.part");
        fs::write(&bad_part, b"<html>not an image</html>").unwrap();
        let bad_res = validate_and_finalize_downloaded_preview_in_dir(
            &tmp_dir,
            &bad_part,
            "fedcba9876543210fedcba9876543210",
        );
        assert!(bad_res.is_err());
        assert!(!bad_part.exists(), "invalid .part file must be removed");

        // Protocol guard tests
        let registry: PreviewProtocolRegistry = Arc::new(Mutex::new(HashMap::new()));
        registry.lock().unwrap().insert(
            id.to_string(),
            PreviewEntry {
                path: validated.file_path.clone(),
                mime: validated.format.mime_type(),
            },
        );

        let html_resp = build_protocol_response("/viewer.html", "<html>ok</html>", &registry);
        assert_eq!(html_resp.status(), StatusCode::OK);
        assert_eq!(html_resp.body().as_ref(), b"<html>ok</html>");

        let img_resp = build_protocol_response(&format!("/image/{id}"), "", &registry);
        assert_eq!(img_resp.status(), StatusCode::OK);
        assert_eq!(img_resp.body().as_ref(), png.as_slice());

        // Traversal / invalid IDs / unregistered IDs must be blocked
        for bad_path in [
            "/image/../../etc/passwd",
            "/image/..%2f..%2fetc%2fpasswd",
            "/image/not-hex-32",
            &format!("/image/{id}.png"),
            "/image/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "/etc/passwd",
            "/",
        ] {
            let r = build_protocol_response(bad_path, "", &registry);
            assert!(
                r.status() == StatusCode::BAD_REQUEST || r.status() == StatusCode::NOT_FOUND,
                "expected 400/404 for {bad_path}, got {}",
                r.status()
            );
        }

        // Viewer IPC origin validation
        assert!(is_viewer_ipc_origin_allowed(PREVIEW_VIEWER_URL));
        assert!(is_viewer_ipc_origin_allowed(
            "chathub-preview://localhost/viewer.html?v=1"
        ));
        assert!(!is_viewer_ipc_origin_allowed("about:blank"));
        assert!(!is_viewer_ipc_origin_allowed(
            "chathub-preview://evil.com/viewer.html"
        ));
        assert!(!is_viewer_ipc_origin_allowed(
            "chathub-preview://user:pass@localhost/viewer.html"
        ));
        assert!(!is_viewer_ipc_origin_allowed(
            "chathub-preview://localhost:8080/viewer.html"
        ));
        assert!(!is_viewer_ipc_origin_allowed(
            "https://www.facebook.com/messages/"
        ));

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
