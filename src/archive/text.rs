use crate::service::ServiceId;

/// Folds Vietnamese (both NFC precomposed and NFD combining marks) and common Latin
/// diacritics into lowercase ASCII equivalents suitable for accent-insensitive search.
/// Specifically maps `đ`/`Đ` -> `d`, strips combining diacritical marks, and collapses whitespace.
pub fn fold_vietnamese_search_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;

    for raw_ch in input.chars() {
        if is_combining_mark(raw_ch) {
            continue;
        }
        for lower in raw_ch.to_lowercase() {
            if is_combining_mark(lower) {
                continue;
            }
            if lower.is_control() && !lower.is_whitespace() {
                continue;
            }
            if lower.is_whitespace() {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
                continue;
            }
            let folded = fold_latin_char(lower);
            out.push(folded);
            prev_space = false;
        }
    }

    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

fn fold_latin_char(ch: char) -> char {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ạ' | 'ả' | 'ấ' | 'ầ' | 'ẩ'
        | 'ẫ' | 'ậ' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'đ' | 'ď' | 'ð' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ẹ' | 'ẻ' | 'ẽ' | 'ế' | 'ề'
        | 'ể' | 'ễ' | 'ệ' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ỉ' | 'ị' => 'i',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ơ' | 'ọ' | 'ỏ' | 'ố' | 'ồ'
        | 'ổ' | 'ỗ' | 'ộ' | 'ớ' | 'ờ' | 'ở' | 'ỡ' | 'ợ' => 'o',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' | 'ụ' | 'ủ' | 'ứ'
        | 'ừ' | 'ử' | 'ữ' | 'ự' => 'u',
        'ý' | 'ÿ' | 'ŷ' | 'ỳ' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// Incremental pure-Rust FIPS 180-4 SHA-256 hasher (zero external dependencies).
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
    0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
    0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
    0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
    0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                0x1f83d9ab, 0x5be0cd19,
            ],
            block: [0u8; 64],
            block_len: 0,
            total_bytes: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);

        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                let blk = self.block;
                self.compress(&blk);
                self.block_len = 0;
            }
        }

        while data.len() >= 64 {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[..64]);
            self.compress(&blk);
            data = &data[64..];
        }

        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.block_len = data.len();
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.block[self.block_len] = 0x80;
        self.block_len += 1;

        if self.block_len > 56 {
            self.block[self.block_len..64].fill(0);
            let blk = self.block;
            self.compress(&blk);
            self.block_len = 0;
        }
        self.block[self.block_len..56].fill(0);
        self.block[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let blk = self.block;
        self.compress(&blk);

        let mut digest = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        digest
    }

    pub fn finalize_hex(self) -> String {
        let digest = self.finalize();
        let mut hex = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        hex
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize_hex()
}

/// Civil date helpers (Howard Hinnant's exact algorithm, days since 1970-01-01).
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    (year as i32, m as u32, d as u32)
}

/// Returns ISO weekday (1 = Monday .. 7 = Sunday) for Unix day number.
fn weekday_from_days(days: i64) -> u32 {
    // 1970-01-01 was Thursday (4).
    ((days + 3).rem_euclid(7) + 1) as u32
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn max_day_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn is_valid_date(year: i32, month: u32, day: u32) -> bool {
    (1970..=2100).contains(&year)
        && (1..=12).contains(&month)
        && day >= 1
        && day <= max_day_in_month(year, month)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedDateTime {
    pub sent_at_ms: i64,
    pub sent_date: String,
    pub time_label: String,
    pub time_cluster: String,
}

/// Formats a UTC millisecond timestamp with `tz_offset_mins` (local minus UTC, e.g. +420 for UTC+7)
/// into `NormalizedDateTime`.
pub fn normalized_from_exact_ms(sent_at_ms: i64, tz_offset_mins: i32) -> NormalizedDateTime {
    let offset_ms = i64::from(tz_offset_mins) * 60_000;
    let local_ms = sent_at_ms.saturating_add(offset_ms);
    let local_secs = local_ms.div_euclid(1000);
    let local_days = local_secs.div_euclid(86_400);
    let sec_of_day = local_secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(local_days);
    let hour = sec_of_day / 3600;
    let minute = (sec_of_day % 3600) / 60;
    let time_str = format!("{hour:02}:{minute:02}");
    NormalizedDateTime {
        sent_at_ms,
        sent_date: format!("{y:04}-{m:02}-{d:02}"),
        time_label: time_str.clone(),
        time_cluster: time_str,
    }
}

/// Normalizes relative/localized DOM date headers & time labels from Messenger/Zalo
/// (e.g. `Hôm nay`, `Hôm qua`, `T2..CN`, `12/05`, `12 Tháng 5, 2025`, `14:32`, `2:30 PM`,
/// year rollover `28/12` read in January) into canonical `YYYY-MM-DD`, `HH:MM`, and UTC ms.
///
/// `tz_offset_mins` is local offset east of UTC in minutes (e.g., `+420` for UTC+7, `-300` for UTC-5).
pub fn normalize_dom_date_time(
    raw_date: Option<&str>,
    raw_time: Option<&str>,
    captured_at_ms: i64,
    tz_offset_mins: i32,
) -> NormalizedDateTime {
    let offset_ms = i64::from(tz_offset_mins) * 60_000;
    let local_now_ms = captured_at_ms.saturating_add(offset_ms);
    let local_now_secs = local_now_ms.div_euclid(1000);
    let today_days = local_now_secs.div_euclid(86_400);
    let now_sec_of_day = local_now_secs.rem_euclid(86_400);
    let (now_y, _now_m, _now_d) = civil_from_days(today_days);

    let date_clean = raw_date.map(str::trim).unwrap_or("");
    let time_clean = raw_time.map(str::trim).unwrap_or("");

    let parsed_time = parse_time_hm(time_clean).or_else(|| parse_time_hm(date_clean));
    let parsed_days = parse_date_days(date_clean, today_days, now_y)
        .or_else(|| parse_date_days(time_clean, today_days, now_y));

    let resolved_days = match parsed_days {
        Some(d) => d,
        None => {
            if let Some((h, m)) = parsed_time {
                // If only HH:MM was given and it is more than 15 minutes ahead of local clock,
                // it likely came from yesterday.
                let msg_sec = i64::from(h) * 3600 + i64::from(m) * 60;
                if msg_sec > now_sec_of_day + 900 {
                    today_days - 1
                } else {
                    today_days
                }
            } else {
                today_days
            }
        }
    };

    let (y, m, d) = civil_from_days(resolved_days);
    let sent_date = format!("{y:04}-{m:02}-{d:02}");

    let (sent_at_ms, time_label, time_cluster) = if let Some((hour, minute)) = parsed_time {
        let local_secs = resolved_days * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60;
        let utc_ms = local_secs * 1000 - offset_ms;
        let hm = format!("{hour:02}:{minute:02}");
        (utc_ms, hm.clone(), hm)
    } else if parsed_days.is_some() {
        let local_secs = resolved_days * 86_400;
        let utc_ms = local_secs * 1000 - offset_ms;
        let label = if !time_clean.is_empty() {
            time_clean.chars().take(24).collect()
        } else {
            String::new()
        };
        (utc_ms, label, "day".to_string())
    } else {
        let label = if !time_clean.is_empty() {
            time_clean.chars().take(24).collect()
        } else {
            let h = now_sec_of_day / 3600;
            let min = (now_sec_of_day % 3600) / 60;
            format!("{h:02}:{min:02}")
        };
        (captured_at_ms, label, "day".to_string())
    };

    NormalizedDateTime {
        sent_at_ms,
        sent_date,
        time_label,
        time_cluster,
    }
}

fn parse_time_hm(raw: &str) -> Option<(u32, u32)> {
    if raw.is_empty() {
        return None;
    }
    let folded = fold_vietnamese_search_text(raw);
    let bytes = folded.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < len && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let h_len = i - start;
            if (1..=2).contains(&h_len) && i < len && bytes[i] == b':' {
                let colon = i;
                let m_start = colon + 1;
                let mut m_end = m_start;
                while m_end < len && bytes[m_end].is_ascii_digit() {
                    m_end += 1;
                }
                if m_end - m_start == 2 {
                    // Reject timestamps with seconds already? No, allow optional :SS after MM.
                    let hour: u32 = folded[start..colon].parse().ok()?;
                    let minute: u32 = folded[m_start..m_end].parse().ok()?;
                    if minute < 60 && hour <= 23 {
                        let rest = folded[m_end..].trim_start();
                        let meridiem = rest
                            .split(|c: char| !c.is_ascii_alphanumeric())
                            .next()
                            .unwrap_or("");
                        let mut adjusted_h = hour;
                        if matches!(meridiem, "pm" | "ch" | "chieu" | "toi") {
                            if (1..=11).contains(&adjusted_h) {
                                adjusted_h += 12;
                            }
                        } else if matches!(meridiem, "am" | "sa" | "sang") && adjusted_h == 12 {
                            adjusted_h = 0;
                        }
                        if adjusted_h <= 23 {
                            return Some((adjusted_h, minute));
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

fn parse_date_days(raw: &str, today_days: i64, now_year: i32) -> Option<i64> {
    if raw.is_empty() {
        return None;
    }
    let folded = fold_vietnamese_search_text(raw);
    if folded.is_empty() {
        return None;
    }

    // 1. ISO YYYY-MM-DD
    if let Some(days) = parse_iso_ymd(&folded) {
        return Some(days);
    }

    // 2. Numeric DD/MM/YYYY, DD/MM/YY, DD/MM, DD-MM-YYYY, DD.MM.YYYY
    if let Some(days) = parse_dmy_numeric(&folded, today_days, now_year) {
        return Some(days);
    }

    // 3. Vietnamese month form: "12 thang 5, 2025", "12 thg 5, 2025", "12 thang 5"
    if let Some(days) = parse_vi_named_month(&folded, today_days, now_year) {
        return Some(days);
    }

    // 4. English month form: "may 12, 2025", "12 may 2025", "dec 28"
    if let Some(days) = parse_en_named_month(&folded, today_days, now_year) {
        return Some(days);
    }

    // 5. Relative keywords ("hom nay", "today", "hom qua", "yesterday")
    if folded.contains("hom nay") || has_word(&folded, "today") || folded.contains("vua xong") {
        return Some(today_days);
    }
    if folded.contains("hom qua") || has_word(&folded, "yesterday") {
        return Some(today_days - 1);
    }

    // 6. Relative weekday ("t2".."t7", "cn", "thu 2".."thu 7", "chu nhat", "mon".."sun")
    if let Some(target_wd) = parse_weekday(&folded) {
        let today_wd = weekday_from_days(today_days);
        let diff = (i64::from(today_wd) - i64::from(target_wd)).rem_euclid(7);
        let delta = if diff == 0 { 7 } else { diff };
        return Some(today_days - delta);
    }

    None
}

fn resolve_year_rollover(month: u32, day: u32, today_days: i64, now_year: i32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let clamped_day = day.min(max_day_in_month(now_year, month));
    if !is_valid_date(now_year, month, clamped_day) {
        return None;
    }
    let candidate = days_from_civil(now_year, month, clamped_day);
    // If candidate date is more than 1 day in the future (e.g., "28/12" read on "05/01"), roll back 1 year.
    if candidate > today_days + 1 {
        let prev_year = now_year - 1;
        let prev_day = day.min(max_day_in_month(prev_year, month));
        if is_valid_date(prev_year, month, prev_day) {
            return Some(days_from_civil(prev_year, month, prev_day));
        }
    }
    Some(candidate)
}

fn parse_iso_ymd(s: &str) -> Option<i64> {
    let bytes = s.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    for i in 0..=bytes.len() - 10 {
        if bytes[i..i + 4].iter().all(u8::is_ascii_digit)
            && bytes[i + 4] == b'-'
            && bytes[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            && bytes[i + 7] == b'-'
            && bytes[i + 8..i + 10].iter().all(u8::is_ascii_digit)
        {
            let y: i32 = s[i..i + 4].parse().ok()?;
            let m: u32 = s[i + 5..i + 7].parse().ok()?;
            let d: u32 = s[i + 8..i + 10].parse().ok()?;
            if is_valid_date(y, m, d) {
                return Some(days_from_civil(y, m, d));
            }
        }
    }
    None
}

fn parse_dmy_numeric(s: &str, today_days: i64, now_year: i32) -> Option<i64> {
    for raw_tok in s.split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '(' || c == ')')
    {
        let tok = raw_tok.trim();
        let sep = if tok.contains('/') {
            '/'
        } else if tok.contains('-') {
            '-'
        } else if tok.contains('.') {
            '.'
        } else {
            continue;
        };
        let parts: Vec<&str> = tok.split(sep).collect();
        if parts.len() == 3 {
            let p0: u32 = match parts[0].parse() {
                Ok(v) => v,
                Err(_) => continue,
            };
            let p1: u32 = match parts[1].parse() {
                Ok(v) => v,
                Err(_) => continue,
            };
            let p2: i32 = match parts[2].parse() {
                Ok(v) => v,
                Err(_) => continue,
            };
            let year = if (0..=99).contains(&p2) {
                2000 + p2
            } else {
                p2
            };
            if is_valid_date(year, p1, p0) {
                return Some(days_from_civil(year, p1, p0));
            }
        } else if parts.len() == 2 {
            let d: u32 = match parts[0].parse() {
                Ok(v) => v,
                Err(_) => continue,
            };
            let m: u32 = match parts[1].parse() {
                Ok(v) => v,
                Err(_) => continue,
            };
            if (1..=12).contains(&m) && (1..=31).contains(&d) {
                if let Some(days) = resolve_year_rollover(m, d, today_days, now_year) {
                    return Some(days);
                }
            }
        }
    }
    None
}

fn parse_vi_named_month(s: &str, today_days: i64, now_year: i32) -> Option<i64> {
    let tokens: Vec<&str> = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    for i in 0..tokens.len() {
        if tokens[i] == "thang" || tokens[i] == "thg" {
            let Some(month) = tokens.get(i + 1).and_then(|t| t.parse::<u32>().ok()) else {
                continue;
            };
            if !(1..=12).contains(&month) {
                continue;
            }
            // Pattern A: "<day> thang <month> [nam] [<year>]"
            if i >= 1 {
                if let Ok(day) = tokens[i - 1].parse::<u32>() {
                    if (1..=31).contains(&day) {
                        let year_opt = tokens
                            .get(i + 2)
                            .and_then(|t| {
                                if *t == "nam" {
                                    tokens.get(i + 3).and_then(|y| y.parse::<i32>().ok())
                                } else {
                                    t.parse::<i32>().ok()
                                }
                            })
                            .filter(|y| (1970..=2100).contains(y));
                        return match year_opt {
                            Some(y) if is_valid_date(y, month, day) => {
                                Some(days_from_civil(y, month, day))
                            }
                            None => resolve_year_rollover(month, day, today_days, now_year),
                            _ => None,
                        };
                    }
                }
            }
            // Pattern B: "thang <month> <day> [<year>]"
            if let Some(day) = tokens.get(i + 2).and_then(|t| t.parse::<u32>().ok()) {
                if (1..=31).contains(&day) {
                    let year_opt = tokens
                        .get(i + 3)
                        .and_then(|t| t.parse::<i32>().ok())
                        .filter(|y| (1970..=2100).contains(y));
                    return match year_opt {
                        Some(y) if is_valid_date(y, month, day) => {
                            Some(days_from_civil(y, month, day))
                        }
                        None => resolve_year_rollover(month, day, today_days, now_year),
                        _ => None,
                    };
                }
            }
        }
    }
    None
}

fn en_month_number(tok: &str) -> Option<u32> {
    match tok {
        "jan" | "january" => Some(1),
        "feb" | "february" => Some(2),
        "mar" | "march" => Some(3),
        "apr" | "april" => Some(4),
        "may" => Some(5),
        "jun" | "june" => Some(6),
        "jul" | "july" => Some(7),
        "aug" | "august" => Some(8),
        "sep" | "sept" | "september" => Some(9),
        "oct" | "october" => Some(10),
        "nov" | "november" => Some(11),
        "dec" | "december" => Some(12),
        _ => None,
    }
}

fn parse_en_named_month(s: &str, today_days: i64, now_year: i32) -> Option<i64> {
    let tokens: Vec<&str> = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    for i in 0..tokens.len() {
        let Some(month) = en_month_number(tokens[i]) else {
            continue;
        };
        // Pattern A: "May 12, 2025" or "May 12"
        if let Some(day) = tokens.get(i + 1).and_then(|t| t.parse::<u32>().ok()) {
            if (1..=31).contains(&day) {
                let year_opt = tokens
                    .get(i + 2)
                    .and_then(|t| t.parse::<i32>().ok())
                    .filter(|y| (1970..=2100).contains(y));
                return match year_opt {
                    Some(y) if is_valid_date(y, month, day) => {
                        Some(days_from_civil(y, month, day))
                    }
                    None => resolve_year_rollover(month, day, today_days, now_year),
                    _ => None,
                };
            }
        }
        // Pattern B: "12 May 2025" or "12 May"
        if i >= 1 {
            if let Ok(day) = tokens[i - 1].parse::<u32>() {
                if (1..=31).contains(&day) {
                    let year_opt = tokens
                        .get(i + 1)
                        .and_then(|t| t.parse::<i32>().ok())
                        .filter(|y| (1970..=2100).contains(y));
                    return match year_opt {
                        Some(y) if is_valid_date(y, month, day) => {
                            Some(days_from_civil(y, month, day))
                        }
                        None => resolve_year_rollover(month, day, today_days, now_year),
                        _ => None,
                    };
                }
            }
        }
    }
    None
}

fn has_word(haystack: &str, needle: &str) -> bool {
    haystack
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == needle)
}

fn parse_weekday(folded: &str) -> Option<u32> {
    if folded.contains("chu nhat") || has_word(folded, "cn") || has_word(folded, "sun") || has_word(folded, "sunday") {
        return Some(7);
    }
    if folded.contains("thu 2") || folded.contains("thu hai") || folded.contains("th 2") || has_word(folded, "t2") || has_word(folded, "mon") || has_word(folded, "monday") {
        return Some(1);
    }
    if folded.contains("thu 3") || folded.contains("thu ba") || folded.contains("th 3") || has_word(folded, "t3") || has_word(folded, "tue") || has_word(folded, "tues") || has_word(folded, "tuesday") {
        return Some(2);
    }
    if folded.contains("thu 4") || folded.contains("thu tu") || folded.contains("th 4") || has_word(folded, "t4") || has_word(folded, "wed") || has_word(folded, "wednesday") {
        return Some(3);
    }
    if folded.contains("thu 5") || folded.contains("thu nam") || folded.contains("th 5") || has_word(folded, "t5") || has_word(folded, "thu") || has_word(folded, "thur") || has_word(folded, "thurs") || has_word(folded, "thursday") {
        return Some(4);
    }
    if folded.contains("thu 6") || folded.contains("thu sau") || folded.contains("th 6") || has_word(folded, "t6") || has_word(folded, "fri") || has_word(folded, "friday") {
        return Some(5);
    }
    if folded.contains("thu 7") || folded.contains("thu bay") || folded.contains("th 7") || has_word(folded, "t7") || has_word(folded, "sat") || has_word(folded, "saturday") {
        return Some(6);
    }
    None
}

/// Strips ephemeral query strings from CDN media URLs so Tier-2 fingerprints stay
/// deterministic across CDN token/signature refreshes.
fn stable_media_fingerprint_part(media_hint: Option<&str>) -> String {
    let Some(raw) = media_hint.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    if let Ok(parsed) = url::Url::parse(raw) {
        let host = parsed.host_str().unwrap_or("");
        return format!("{host}{}", parsed.path());
    }
    raw.to_string()
}

/// Two-tier deduplication key:
/// - Tier 1: `pid:<service>:<thread_key>:<platform_msg_id>`
/// - Tier 2: `fp:<service>:<thread_key>:<YYYY-MM-DD>:<time_cluster>:<sender_fold>:<sha256_prefix>:<bucket_seq>`
#[allow(clippy::too_many_arguments)]
pub fn compute_dedup_key(
    service: ServiceId,
    thread_key: &str,
    platform_msg_id: Option<&str>,
    sent_date: &str,
    time_cluster: &str,
    sender_fold: &str,
    body_fold: &str,
    media_hint: Option<&str>,
    bucket_seq: u32,
) -> String {
    let svc = service.as_str();
    let tk = thread_key.trim();
    if let Some(pid) = platform_msg_id.map(str::trim).filter(|s| !s.is_empty()) {
        return format!("pid:{svc}:{tk}:{pid}");
    }

    let media_part = stable_media_fingerprint_part(media_hint);
    let content_norm = if media_part.is_empty() {
        body_fold.to_string()
    } else if body_fold.is_empty() {
        format!("media:{media_part}")
    } else {
        format!("{body_fold}|media:{media_part}")
    };
    let hash_hex = sha256_hex(content_norm.as_bytes());
    let prefix = &hash_hex[..16];
    format!("fp:{svc}:{tk}:{sent_date}:{time_cluster}:{sender_fold}:{prefix}:{bucket_seq}")
}

/// Detects Messenger & Zalo unsent/recalled message placeholders while avoiding
/// false positives on long regular conversation sentences that merely discuss recall.
pub fn is_recalled_placeholder(body: &str) -> bool {
    let folded = fold_vietnamese_search_text(body);
    if folded.is_empty() || folded.len() > 140 {
        return false;
    }
    let exact_or_prefix = [
        "tin nhan da duoc thu hoi",
        "tin nhan nay da bi xoa",
        "tin nhan da bi xoa",
        "ban da thu hoi mot tin nhan",
        "ban da thu hoi tin nhan",
        "you unsent a message",
        "this message was unsent",
        "this message was deleted",
        "message was unsent",
        "message was deleted",
        "message recalled",
    ];
    if exact_or_prefix.iter().any(|p| folded == *p) {
        return true;
    }
    folded.ends_with("da thu hoi mot tin nhan")
        || folded.ends_with("da thu hoi tin nhan")
        || folded.ends_with("unsent a message")
        || folded.ends_with("removed a message")
}

/// Tokenizes user search input into safe FTS5 prefix terms (`"token"*`) so special
/// punctuation (`"`, `*`, `-`, `(`, `)`, `:`, `^`, `AND`, `OR`, `NOT`, `NEAR`) can never
/// trigger FTS5 syntax errors.
pub fn build_fts_query(raw: &str) -> Option<(String, Vec<String>)> {
    let folded = fold_vietnamese_search_text(raw);
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();

    for ch in folded.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            if !tokens.contains(&current) {
                tokens.push(std::mem::take(&mut current));
                if tokens.len() >= 16 {
                    break;
                }
            } else {
                current.clear();
            }
        }
    }
    if !current.is_empty() && tokens.len() < 16 && !tokens.contains(&current) {
        tokens.push(current);
    }

    if tokens.is_empty() {
        return None;
    }

    let fts_expr = tokens
        .iter()
        .map(|tok| format!("\"{tok}\"*"))
        .collect::<Vec<_>>()
        .join(" ");
    Some((fts_expr, tokens))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_vietnamese_nfc_nfd_and_d_stroke() {
        assert_eq!(
            fold_vietnamese_search_text("Nguyễn Văn Đạt — ĐỒNG HỢP TÁC"),
            "nguyen van dat — dong hop tac"
        );
        // NFD decomposed "Nguyễn Đạt" (e + circumflex + tilde, a + dot below)
        let nfd = "Nguye\u{0302}\u{0303}n \u{0110}a\u{0323}t";
        assert_eq!(fold_vietnamese_search_text(nfd), "nguyen dat");
        // NFD "ờ ự ặ" (horn + grave / dot below)
        let nfd_horn = "o\u{031B}\u{0300} u\u{031B}\u{0323} a\u{0306}\u{0323}";
        assert_eq!(fold_vietnamese_search_text(nfd_horn), "o u a");
        // Collapses extra spaces and control chars
        assert_eq!(
            fold_vietnamese_search_text("  Xin   chào\t\n  Đà\x07 Nẵng  "),
            "xin chao da nang"
        );
    }

    #[test]
    fn sha256_matches_nist_test_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Streaming test for 1,000,000 'a's
        let mut h = Sha256::new();
        let chunk = [b'a'; 1000];
        for _ in 0..1000 {
            h.update(&chunk);
        }
        assert_eq!(
            h.finalize_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn normalizes_dom_dates_weekdays_and_year_rollover() {
        // 2026-01-05 15:00 local (UTC+7 = +420 mins) -> 2026-01-05 08:00 UTC
        // 2026-01-05 is Monday (weekday = 1)
        let cap_days = days_from_civil(2026, 1, 5);
        let cap_utc_ms = (cap_days * 86_400 + 8 * 3600) * 1000;

        let today = normalize_dom_date_time(Some("Hôm nay"), Some("14:32"), cap_utc_ms, 420);
        assert_eq!(today.sent_date, "2026-01-05");
        assert_eq!(today.time_label, "14:32");
        assert_eq!(today.time_cluster, "14:32");

        let yest = normalize_dom_date_time(Some("Hôm qua 09:15"), None, cap_utc_ms, 420);
        assert_eq!(yest.sent_date, "2026-01-04");
        assert_eq!(yest.time_label, "09:15");

        // Sunday ("CN") relative to Monday 2026-01-05 -> 2026-01-04
        let sun = normalize_dom_date_time(Some("CN 20:05"), None, cap_utc_ms, 420);
        assert_eq!(sun.sent_date, "2026-01-04");
        assert_eq!(sun.time_label, "20:05");

        // Friday ("T6") relative to Monday 2026-01-05 -> 2026-01-02
        let fri = normalize_dom_date_time(Some("T6"), Some("18:45"), cap_utc_ms, 420);
        assert_eq!(fri.sent_date, "2026-01-02");
        assert_eq!(fri.time_label, "18:45");

        // Year rollover: "28/12" read on 2026-01-05 -> 2025-12-28
        let rollover = normalize_dom_date_time(Some("28/12"), Some("23:50"), cap_utc_ms, 420);
        assert_eq!(rollover.sent_date, "2025-12-28");
        assert_eq!(rollover.time_label, "23:50");

        // Vietnamese named month with full year + PM time
        let vi_full = normalize_dom_date_time(
            Some("12 Tháng 5, 2025"),
            Some("2:32 PM"),
            cap_utc_ms,
            420,
        );
        assert_eq!(vi_full.sent_date, "2025-05-12");
        assert_eq!(vi_full.time_label, "14:32");

        // English named month with rollover
        let en_roll = normalize_dom_date_time(Some("Dec 29, 9:05 AM"), None, cap_utc_ms, 420);
        assert_eq!(en_roll.sent_date, "2025-12-29");
        assert_eq!(en_roll.time_label, "09:05");
    }

    #[test]
    fn parse_time_hm_does_not_misread_weekday_words_as_pm_or_am() {
        let cap_days = days_from_civil(2026, 1, 5);
        let cap_utc_ms = (cap_days * 86_400 + 8 * 3600) * 1000;

        // "Chủ nhật" starts with "ch", "Saturday" starts with "sa" — MUST NOT shift hour
        let sun_morning = normalize_dom_date_time(Some("10:00 Chủ nhật"), None, cap_utc_ms, 420);
        assert_eq!(sun_morning.sent_date, "2026-01-04");
        assert_eq!(sun_morning.time_label, "10:00");

        let sat_noon = normalize_dom_date_time(Some("12:30 Saturday"), None, cap_utc_ms, 420);
        assert_eq!(sat_noon.sent_date, "2026-01-03");
        assert_eq!(sat_noon.time_label, "12:30");

        // Explicit Vietnamese CH/SA tokens still convert properly
        let vi_pm = normalize_dom_date_time(Some("Hôm nay"), Some("2:30 CH"), cap_utc_ms, 420);
        assert_eq!(vi_pm.time_label, "14:30");
        let vi_am = normalize_dom_date_time(Some("Hôm nay"), Some("12:05 SA"), cap_utc_ms, 420);
        assert_eq!(vi_am.time_label, "00:05");

        // Leading non-numeric "tháng" word does not abort parsing later "12 tháng 5, 2025"
        let multi_thang = normalize_dom_date_time(
            Some("Tháng trước 12 tháng 5, 2025"),
            Some("08:15"),
            cap_utc_ms,
            420,
        );
        assert_eq!(multi_thang.sent_date, "2025-05-12");
        assert_eq!(multi_thang.time_label, "08:15");
    }

    #[test]
    fn dedup_keys_distinguish_repeated_short_messages_with_bucket_seq() {
        let k1 = compute_dedup_key(
            ServiceId::Messenger,
            "/messages/t/100",
            None,
            "2026-01-05",
            "14:32",
            "an",
            "ok",
            None,
            0,
        );
        let k2 = compute_dedup_key(
            ServiceId::Messenger,
            "/messages/t/100",
            None,
            "2026-01-05",
            "14:32",
            "an",
            "ok",
            None,
            1,
        );
        assert_ne!(k1, k2);
        assert!(k1.starts_with("fp:messenger:/messages/t/100:2026-01-05:14:32:an:"));

        let pid = compute_dedup_key(
            ServiceId::Zalo,
            "conv_1",
            Some("bb_msg_id_9988"),
            "2026-01-05",
            "14:32",
            "an",
            "ok",
            None,
            0,
        );
        assert_eq!(pid, "pid:zalo:conv_1:bb_msg_id_9988");
    }

    #[test]
    fn detects_recalled_placeholders_safely() {
        assert!(is_recalled_placeholder("Tin nhắn đã được thu hồi"));
        assert!(is_recalled_placeholder("Bạn đã thu hồi một tin nhắn"));
        assert!(is_recalled_placeholder("Nguyễn Văn A đã thu hồi một tin nhắn"));
        assert!(is_recalled_placeholder("You unsent a message"));
        assert!(is_recalled_placeholder("Lan removed a message"));
        assert!(!is_recalled_placeholder("Hôm nay gửi hợp đồng nhé"));
        assert!(!is_recalled_placeholder(
            "Hôm qua tôi thấy trên màn hình ghi là tin nhắn đã được thu hồi nên tôi nhắn lại để xác nhận thông tin chuyển khoản và số hóa đơn VAT của quý này."
        ));
    }

    #[test]
    fn builds_safe_fts_queries_from_special_characters() {
        let (expr, toks) = build_fts_query("Nguyễn \"Đạt\" * -OR (test):123").unwrap();
        assert_eq!(toks, vec!["nguyen", "dat", "or", "test", "123"]);
        assert_eq!(expr, "\"nguyen\"* \"dat\"* \"or\"* \"test\"* \"123\"*");
        assert_eq!(build_fts_query("   *** --- \"\"\"   "), None);
    }
}
