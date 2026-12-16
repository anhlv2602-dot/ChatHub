use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::archive::db::{now_epoch_ms, ArchiveDb, ArchiveMessageRow, SearchQuery};
use crate::archive::media::{set_unix_mode, MediaStore};

const MAX_INLINE_HTML_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TOTAL_INLINE_HTML_BYTES: u64 = 50 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Html,
    Markdown,
    Json,
}

impl ExportFormat {
    pub fn from_str_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "html" => Some(Self::Html),
            "md" | "markdown" => Some(Self::Markdown),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Markdown => "md",
            Self::Json => "json",
        }
    }
}

#[derive(Debug, Clone)]
pub enum ExportScope {
    Thread(i64),
    Search(SearchQuery),
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportReport {
    pub path: String,
    pub format: ExportFormat,
    pub message_count: usize,
    pub embedded_images: usize,
}

pub fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };

        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(TABLE[(b2 & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

pub fn render_export_html(
    title: &str,
    subtitle: &str,
    messages: &[ArchiveMessageRow],
    media_store: &MediaStore,
) -> (String, usize) {
    let mut html = String::with_capacity(messages.len() * 256 + 2048);
    let mut embedded_images = 0usize;
    let mut total_embedded_bytes = 0u64;

    let _ = write!(
        html,
        r#"<!DOCTYPE html>
<html lang="vi">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none';">
<title>{title_esc} — Kho Lưu Trữ ChatHub</title>
<style>
:root {{ color-scheme: light dark; --bg:#f5f6f8; --card:#ffffff; --out:#e3f1ff; --text:#181a1f; --muted:#5f6672; --border:rgba(0,0,0,0.09); --warn:#b45309; }}
@media (prefers-color-scheme: dark) {{
  :root {{ --bg:#141519; --card:#1f2128; --out:#1b3554; --text:#f2f4f8; --muted:#9aa1ad; --border:rgba(255,255,255,0.1); --warn:#fbbf24; }}
}}
body {{ margin:0; padding:24px; background:var(--bg); color:var(--text); font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text","Helvetica Neue",sans-serif; font-size:14px; line-height:1.5; }}
.wrap {{ max-width:860px; margin:0 auto; }}
header {{ border-bottom:1px solid var(--border); padding-bottom:14px; margin-bottom:20px; }}
h1 {{ margin:0 0 6px; font-size:20px; }}
.sub {{ color:var(--muted); font-size:12.5px; }}
.day {{ text-align:center; margin:20px 0 12px; color:var(--muted); font-size:12px; font-weight:600; }}
.msg {{ background:var(--card); border:1px solid var(--border); border-radius:12px; padding:10px 14px; margin-bottom:8px; }}
.msg.out {{ background:var(--out); }}
.meta {{ display:flex; flex-wrap:wrap; gap:8px; align-items:baseline; margin-bottom:4px; font-size:12px; color:var(--muted); }}
.sender {{ font-weight:600; color:var(--text); }}
.badge {{ font-size:11px; padding:1px 6px; border-radius:999px; border:1px solid var(--border); }}
.recalled {{ color:var(--warn); font-weight:600; }}
.body {{ white-space:pre-wrap; word-break:break-word; }}
.photo {{ display:block; margin-top:8px; max-width:420px; max-height:420px; border-radius:8px; border:1px solid var(--border); }}
.note {{ margin-top:6px; font-size:12px; color:var(--muted); font-style:italic; }}
@media print {{ body {{ background:#fff; color:#111; padding:0; }} .msg {{ break-inside:avoid; }} }}
</style>
</head>
<body>
<div class="wrap">
<header>
  <h1>{title_esc}</h1>
  <div class="sub">{sub_esc}</div>
</header>
"#,
        title_esc = escape_html(title),
        sub_esc = escape_html(subtitle),
    );

    let mut current_date = "";
    for msg in messages {
        if msg.sent_date != current_date {
            current_date = &msg.sent_date;
            let _ = writeln!(
                html,
                r#"<div class="day">{}</div>"#,
                escape_html(current_date)
            );
        }

        let cls = if msg.is_outgoing { "msg out" } else { "msg" };
        let svc_label = if msg.service == "zalo" {
            "Zalo"
        } else {
            "Messenger"
        };
        let _ = write!(
            html,
            r#"<article class="{cls}"><div class="meta"><span class="sender">{sender}</span><span>{time}</span><span class="badge">{svc}</span>"#,
            sender = escape_html(&msg.sender),
            time = escape_html(&msg.time_label),
            svc = svc_label,
        );
        if msg.is_recalled {
            html.push_str(r#"<span class="badge recalled">Đã thu hồi trên web (đã bảo toàn)</span>"#);
        }
        html.push_str("</div>");

        if !msg.body.is_empty() {
            let _ = write!(html, r#"<div class="body">{}</div>"#, escape_html(&msg.body));
        }

        if let Some(ref sha) = msg.media_sha256 {
            if let Some((path, mime)) = media_store.resolve_by_sha256(sha) {
                let len = fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX);
                if len > 0
                    && len <= MAX_INLINE_HTML_IMAGE_BYTES
                    && total_embedded_bytes.saturating_add(len) <= MAX_TOTAL_INLINE_HTML_BYTES
                {
                    if let Ok(bytes) = fs::read(&path) {
                        let b64 = encode_base64(&bytes);
                        let _ = write!(
                            html,
                            r#"<img class="photo" alt="Ảnh đính kèm" src="data:{mime};base64,{b64}">"#
                        );
                        embedded_images += 1;
                        total_embedded_bytes = total_embedded_bytes.saturating_add(len);
                    }
                } else {
                    html.push_str(r#"<div class="note">[Ảnh vượt ngưỡng nhúng — xem bản gốc trong Kho lưu trữ ChatHub]</div>"#);
                }
            }
        } else if msg.media_status == "expired" {
            html.push_str(r#"<div class="note">[Ảnh đã hết hạn hoặc bị dọn khỏi bộ nhớ đệm]</div>"#);
        }

        html.push_str("</article>\n");
    }

    html.push_str("</div>\n</body>\n</html>\n");
    (html, embedded_images)
}

pub fn render_export_markdown(
    title: &str,
    subtitle: &str,
    messages: &[ArchiveMessageRow],
) -> String {
    let mut md = String::with_capacity(messages.len() * 128 + 256);
    let _ = writeln!(md, "# {title}\n");
    let _ = writeln!(md, "> {subtitle}\n");

    let mut current_date = "";
    for msg in messages {
        if msg.sent_date != current_date {
            current_date = &msg.sent_date;
            let _ = writeln!(md, "\n## {current_date}\n");
        }
        let recall_tag = if msg.is_recalled {
            " *(đã thu hồi trên web)*"
        } else {
            ""
        };
        let time_part = if msg.time_label.is_empty() {
            String::new()
        } else {
            format!("[{}] ", msg.time_label)
        };
        let _ = write!(md, "- **{time_part}{}**{recall_tag}: ", msg.sender);
        if !msg.body.is_empty() {
            let safe_inline = msg.body.replace('\n', "\n  ");
            md.push_str(&safe_inline);
        }
        if let Some(ref sha) = msg.media_sha256 {
            if !msg.body.is_empty() {
                md.push(' ');
            }
            let _ = write!(md, "`[Ảnh: {}]`", &sha[..12.min(sha.len())]);
        } else if msg.media_status == "expired" {
            md.push_str(" `[Ảnh đã dọn LRU]`");
        }
        md.push('\n');
    }
    md
}

#[derive(Serialize)]
struct ExportJsonEnvelope<'a> {
    schema_version: u32,
    exported_at_ms: i64,
    title: &'a str,
    subtitle: &'a str,
    message_count: usize,
    messages: &'a [ArchiveMessageRow],
}

pub fn export_archive_to_file(
    db: &ArchiveDb,
    media_store: &MediaStore,
    scope: &ExportScope,
    format: ExportFormat,
    dest_path: &Path,
) -> Result<ExportReport, String> {
    let (title, subtitle, messages) = match scope {
        ExportScope::Thread(thread_pk) => {
            let thread = db
                .get_thread(*thread_pk)?
                .ok_or_else(|| "Hội thoại không tồn tại".to_string())?;
            let msgs = db.list_all_messages_in_thread(*thread_pk)?;
            let svc = if thread.service == "zalo" {
                "Zalo"
            } else {
                "Messenger"
            };
            let sub = format!("{svc} · {} tin nhắn", msgs.len());
            (thread.title, sub, msgs)
        }
        ExportScope::Search(q) => {
            let mut full_q = q.clone();
            full_q.limit = Some(500);
            full_q.offset = Some(0);
            let res = db.search_messages(&full_q)?;
            let label = if q.query.trim().is_empty() {
                "Kết quả lọc Kho lưu trữ".to_string()
            } else {
                format!("Tìm kiếm: {}", q.query.trim())
            };
            let sub = format!("{} tin nhắn khớp (hiển thị tối đa 500)", res.total_matched);
            (label, sub, res.items)
        }
    };

    let (content, embedded_images) = match format {
        ExportFormat::Html => render_export_html(&title, &subtitle, &messages, media_store),
        ExportFormat::Markdown => (render_export_markdown(&title, &subtitle, &messages), 0),
        ExportFormat::Json => {
            let env = ExportJsonEnvelope {
                schema_version: 1,
                exported_at_ms: now_epoch_ms(),
                title: &title,
                subtitle: &subtitle,
                message_count: messages.len(),
                messages: &messages,
            };
            let json = serde_json::to_string_pretty(&env)
                .map_err(|e| format!("failed serializing export JSON: {e}"))?;
            (json, 0)
        }
    };

    fs::write(dest_path, content.as_bytes())
        .map_err(|e| format!("failed writing export file: {e}"))?;
    set_unix_mode(dest_path, 0o600);

    Ok(ExportReport {
        path: dest_path.display().to_string(),
        format,
        message_count: messages.len(),
        embedded_images,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::db::{IncomingArchiveBatch, IncomingArchiveMessage};
    use crate::service::ServiceId;

    fn sample_png() -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        buf.extend_from_slice(&13u32.to_be_bytes());
        buf.extend_from_slice(b"IHDR");
        buf.extend_from_slice(&100u32.to_be_bytes());
        buf.extend_from_slice(&100u32.to_be_bytes());
        buf.extend_from_slice(&[8, 6, 0, 0, 0]);
        buf
    }

    #[test]
    fn html_export_escapes_xss_and_embeds_images_safely() {
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("chathub-export-test-{pid}-{nanos}"));
        let store = MediaStore::new(dir.join("media"));
        let mut db = ArchiveDb::open_in_memory().unwrap();

        let b64_png = encode_base64(&sample_png());
        let res = db
            .ingest_batch(
                &IncomingArchiveBatch {
                    service: ServiceId::Messenger,
                    thread_key: "/messages/t/xss".to_string(),
                    thread_title: "<script>alert('title')</script>".to_string(),
                    is_backfill: false,
                    captured_at_ms: 1_735_689_600_000,
                    tz_offset_mins: 420,
                    messages: vec![IncomingArchiveMessage {
                        platform_msg_id: Some("x1".to_string()),
                        sender: "<img src=x onerror=alert(1)>".to_string(),
                        is_outgoing: false,
                        body: "Hello <b>\"world\"</b> & <script>evil()</script>".to_string(),
                        raw_date_header: Some("2025-01-01".to_string()),
                        raw_time_label: Some("10:00".to_string()),
                        bucket_seq: 0,
                        media_url: None,
                        media_base64: Some(format!("data:image/png;base64,{b64_png}")),
                        is_recalled: false,
                    }],
                },
                &store,
            )
            .unwrap();
        let tpk = res.thread_pk.unwrap();

        let html_path = dir.join("out.html");
        let report = export_archive_to_file(
            &db,
            &store,
            &ExportScope::Thread(tpk),
            ExportFormat::Html,
            &html_path,
        )
        .unwrap();
        assert_eq!(report.message_count, 1);
        assert_eq!(report.embedded_images, 1);
        let html = fs::read_to_string(&html_path).unwrap();
        assert!(!html.contains("<script>alert"));
        assert!(!html.contains("<script>evil"));
        assert!(!html.contains("<img src=x onerror"));
        assert!(html.contains("&lt;script&gt;evil()&lt;/script&gt;"));
        assert!(html.contains("src=\"data:image/png;base64,"));

        let md_path = dir.join("out.md");
        let md_report = export_archive_to_file(
            &db,
            &store,
            &ExportScope::Thread(tpk),
            ExportFormat::Markdown,
            &md_path,
        )
        .unwrap();
        assert_eq!(md_report.message_count, 1);
        let md = fs::read_to_string(&md_path).unwrap();
        assert!(md.contains("## 2025-01-01"));

        let json_path = dir.join("out.json");
        export_archive_to_file(
            &db,
            &store,
            &ExportScope::Thread(tpk),
            ExportFormat::Json,
            &json_path,
        )
        .unwrap();
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&json_path).unwrap()).unwrap();
        assert_eq!(parsed["message_count"], 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
