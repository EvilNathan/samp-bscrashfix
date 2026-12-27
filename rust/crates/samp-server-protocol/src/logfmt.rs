//! Format pesan log — `re/phase2/query-rcon.md` §5 + string binary,
//! diperbarui Fase 4a worker4 (D-16/D-15 tuntas).
//!
//! **D-16 (TERAMATI):** baris file log = `strftime(logtimeformat)` +
//! satu spasi + pesan + `\n` bila `timestamp=1` (default 1, format
//! default `"[%H:%M:%S]"`); tanpa timestamp → pesan saja. Stdout hanya
//! bila `output=1` (default 0). Setiap baris file di-`fflush`.
//! Fungsi format pesan di bawah tetap menerima `prefix` dari caller;
//! prefix dibangun dengan [`log_prefix`] dari `logtimeformat`.
//!
//! Format `[artwork:...]` TIDAK disertakan — hanya TERAMATI di open.mp,
//! bukan di binary SA-MP (M-11).

use std::time::{SystemTime, UNIX_EPOCH};

/// Prefix kosong (baris sebelum config dibuat tidak berprefix —
/// `logprintf` dengan config NULL).
pub const NO_PREFIX: &str = "";

/// Format `logtimeformat` default (TERAMATI).
pub const DEFAULT_LOG_TIME_FORMAT: &str = "[%H:%M:%S]";

/// Format tanggal file ban `samp.ban` (TERAMATI; bukan format log).
pub const BAN_DATE_FORMAT: &str = "[%d/%m/%y | %H:%M:%S]";

// ---------------------------------------------------------------------------
// strftime subset + prefix log (D-16)
// ---------------------------------------------------------------------------

/// Komponen waktu lokal untuk `strftime` subset. Dibangun dari detik
/// Unix + offset UTC (std tidak menyediakan timezone lokal — caller
/// memasok offset; lihat [`parts_from_unix`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogTimeParts {
    /// Tahun (mis. 2026).
    pub year: i32,
    /// Bulan 1–12.
    pub month: u32,
    /// Hari 1–31.
    pub day: u32,
    /// Jam 0–23.
    pub hour: u32,
    /// Menit 0–59.
    pub minute: u32,
    /// Detik 0–59.
    pub second: u32,
    /// Hari dalam minggu 0=Minggu … 6=Sabtu.
    pub weekday: u32,
    /// Hari dalam tahun 1–366.
    pub yearday: u32,
}

/// Konversi detik Unix (+ offset UTC dalam detik) ke komponen waktu
/// (algoritme civil-from-days; 1970-01-01 = Kamis).
pub fn parts_from_unix(unix_secs: i64, utc_offset_secs: i64) -> LogTimeParts {
    let t = unix_secs + utc_offset_secs;
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    // Civil from days (Howard Hinnant): epoch digeser ke 0000-03-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (if month <= 2 { y + 1 } else { y }) as i32;
    // 1970-01-01 = Kamis (4 dengan 0=Minggu).
    let weekday = (days + 4).rem_euclid(7) as u32;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    const MONTH_DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut yearday = day;
    for (i, &md) in MONTH_DAYS.iter().enumerate() {
        if (i as u32) + 1 >= month {
            break;
        }
        yearday += md + u32::from(i == 1 && leap);
    }
    LogTimeParts {
        year,
        month,
        day,
        hour: (secs / 3600) as u32,
        minute: ((secs % 3600) / 60) as u32,
        second: (secs % 60) as u32,
        weekday,
        yearday,
    }
}

/// Komponen waktu UTC sekarang (offset 0; caller dengan timezone lokal
/// memakai [`parts_from_unix`] + offsetnya sendiri).
pub fn now_parts_utc() -> LogTimeParts {
    parts_from_unix(unix_now_secs(), 0)
}

/// Detik Unix sekarang (0 bila jam sistem sebelum epoch).
pub fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Komponen waktu **lokal** sekarang — padanan `localtime()` asli
/// (TERAMATI logprintf `0x80a91d0` W7-5a butir 7).
pub fn now_parts_local() -> LogTimeParts {
    let secs = unix_now_secs();
    parts_from_unix(secs, local_offset_at(secs))
}

/// Komponen waktu lokal pada detik Unix `unix_secs`.
pub fn local_parts_at(unix_secs: i64) -> LogTimeParts {
    parts_from_unix(unix_secs, local_offset_at(unix_secs))
}

/// Offset UTC lokal (detik, positif = timur UTC) pada `unix_secs`,
/// gaya `localtime()` glibc: env `TZ` (nama zona / path / string
/// POSIX), tanpa `TZ` → `/etc/localtime` (TZif). Zona dibaca sekali
/// (cache proses; perubahan env di tengah jalan tidak diambil —
/// server tidak memanggil tzset ulang). Gagal parse → 0 (UTC).
pub fn local_offset_at(unix_secs: i64) -> i64 {
    use std::sync::OnceLock;
    static TZ: OnceLock<LocalTz> = OnceLock::new();
    TZ.get_or_init(load_local_tz).offset_at(unix_secs)
}

/// Zona waktu lokal terparse (TZif atau POSIX).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalTz {
    /// Offset tetap (detik timur UTC).
    Fixed(i64),
    /// Aturan POSIX `std offset [dst [offset][,start,end]]`.
    Posix(PosixTz),
    /// File TZif: transisi terurut + info tipe + footer POSIX
    /// untuk waktu sesudah transisi terakhir.
    Tzif {
        /// (detik Unix transisi, indeks ttinfo).
        transitions: Vec<(i64, usize)>,
        /// Offset per ttinfo (detik timur UTC).
        offsets: Vec<i64>,
        /// isdst per ttinfo.
        is_dst: Vec<bool>,
        /// Aturan POSIX footer (bila ada).
        footer: Option<PosixTz>,
    },
}

/// Aturan POSIX TZ terparse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PosixTz {
    /// Offset standar (detik timur UTC).
    pub std_offset: i64,
    /// Offset DST; `None` = tanpa DST.
    pub dst_offset: Option<i64>,
    /// Aturan mulai DST (dalam waktu standar).
    pub start: TzRule,
    /// Aturan akhir DST (dalam waktu DST).
    pub end: TzRule,
}

/// Aturan transisi POSIX: hari + detik-dalam-hari (boleh negatif /
/// >86400 gaya glibc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TzRule {
    /// `Jn`: hari 1..365 (29 Feb tidak pernah dihitung).
    JulianNoLeap(u32, i64),
    /// `n`: hari 0..365 (29 Feb dihitung).
    DayOfYear(u32, i64),
    /// `Mm.w.d`: bulan, minggu 1..5 (5=terakhir), weekday 0=Minggu.
    MonthWeekDay(u32, u32, u32, i64),
}

impl LocalTz {
    /// Offset UTC (detik) pada `unix_secs`.
    pub fn offset_at(&self, unix_secs: i64) -> i64 {
        match self {
            LocalTz::Fixed(off) => *off,
            LocalTz::Posix(p) => p.offset_at(unix_secs),
            LocalTz::Tzif {
                transitions,
                offsets,
                is_dst,
                footer,
            } => {
                if offsets.is_empty() {
                    return 0;
                }
                match transitions.binary_search_by(|(t, _)| t.cmp(&unix_secs)) {
                    Ok(i) => offsets[transitions[i].1.min(offsets.len() - 1)],
                    Err(0) => {
                        // Sebelum transisi pertama: ttinfo non-DST
                        // pertama (glibc), selain itu ttinfo pertama.
                        let idx = is_dst.iter().position(|d| !*d).unwrap_or(0);
                        offsets[idx.min(offsets.len() - 1)]
                    }
                    Err(i) if i >= transitions.len() => match footer {
                        Some(p) => p.offset_at(unix_secs),
                        None => offsets[transitions[i - 1].1.min(offsets.len() - 1)],
                    },
                    Err(i) => offsets[transitions[i - 1].1.min(offsets.len() - 1)],
                }
            }
        }
    }
}

impl PosixTz {
    /// Offset pada `unix_secs` menurut aturan DST tahun berjalan.
    pub fn offset_at(&self, unix_secs: i64) -> i64 {
        let Some(dst) = self.dst_offset else {
            return self.std_offset;
        };
        // Tahun menurut waktu standar (cukup untuk memilih aturan;
        // transisi dihitung eksak sesudahnya).
        let year = parts_from_unix(unix_secs, self.std_offset).year;
        let start_utc = self.rule_utc(&self.start, year, self.std_offset);
        let end_utc = self.rule_utc(&self.end, year, dst);
        let in_dst = if start_utc < end_utc {
            unix_secs >= start_utc && unix_secs < end_utc
        } else {
            // Belahan selatan: DST melintasi pergantian tahun.
            unix_secs >= start_utc || unix_secs < end_utc
        };
        if in_dst {
            dst
        } else {
            self.std_offset
        }
    }

    /// Detik Unix transisi aturan `rule` pada `year`; `offset_before`
    /// = offset yang berlaku sebelum transisi (standar untuk mulai,
    /// DST untuk akhir).
    fn rule_utc(&self, rule: &TzRule, year: i32, offset_before: i64) -> i64 {
        let day_of_year0 = rule_day_of_year0(rule, year); // 0-based
        let secs_of_day = match rule {
            TzRule::JulianNoLeap(_, s) | TzRule::DayOfYear(_, s) | TzRule::MonthWeekDay(.., s) => {
                *s
            }
        };
        let days = days_from_civil(year, 1, 1) + i64::from(day_of_year0);
        days * 86_400 + secs_of_day - offset_before
    }
}

/// Hari-ke (0-based) dalam `year` untuk aturan transisi.
fn rule_day_of_year0(rule: &TzRule, year: i32) -> u32 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match *rule {
        TzRule::JulianNoLeap(n, _) => {
            // Jn 1..365 tanpa 29 Feb: sesudah 28 Feb tahun kabisat
            // digeser +1.
            let n = n.clamp(1, 365);
            if leap && n > 59 {
                n
            } else {
                n - 1
            }
        }
        TzRule::DayOfYear(n, _) => n.min(365),
        TzRule::MonthWeekDay(month, week, weekday, _) => {
            let month = month.clamp(1, 12);
            let first_dow = (days_from_civil(year, month, 1) + 4).rem_euclid(7) as u32;
            let mut day = 1 + (weekday + 7 - first_dow) % 7 + (week.saturating_sub(1)) * 7;
            if week >= 5 {
                // Minggu terakhir: mundur bila melewati akhir bulan.
                let dim = days_in_month(year, month);
                while day > dim {
                    day -= 7;
                }
            }
            day_of_year0(year, month, day)
        }
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    const DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    DAYS[(month - 1) as usize] + u32::from(month == 2 && leap)
}

fn day_of_year0(year: i32, month: u32, day: u32) -> u32 {
    let mut total = day - 1;
    for m in 1..month {
        total += days_in_month(year, m);
    }
    total
}

/// Hari sejak 1970-01-01 untuk tanggal civil (Hinnant days-from-civil).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Muat zona lokal proses: env `TZ` → file zona / string POSIX;
/// tanpa `TZ` → `/etc/localtime`; gagal → UTC.
fn load_local_tz() -> LocalTz {
    match std::env::var("TZ") {
        Ok(tz) => {
            let tz = tz.strip_prefix(':').unwrap_or(&tz);
            if tz.is_empty() {
                return LocalTz::Fixed(0);
            }
            if tz.starts_with('/') {
                if let Ok(bytes) = std::fs::read(tz) {
                    if let Some(z) = parse_tzif(&bytes) {
                        return z;
                    }
                }
            }
            let zone_path = format!("/usr/share/zoneinfo/{tz}");
            if let Ok(bytes) = std::fs::read(&zone_path) {
                if let Some(z) = parse_tzif(&bytes) {
                    return z;
                }
            }
            parse_posix_tz(tz).unwrap_or(LocalTz::Fixed(0))
        }
        Err(_) => match std::fs::read("/etc/localtime") {
            Ok(bytes) => parse_tzif(&bytes).unwrap_or(LocalTz::Fixed(0)),
            Err(_) => LocalTz::Fixed(0),
        },
    }
}

/// Parse string POSIX TZ: `std offset [dst [offset][,start[/t],end[/t]]]`.
/// Offset POSIX = detik yang ditambahkan ke lokal untuk UTC
/// (tanda terbalik dari gmtoff).
pub fn parse_posix_tz(s: &str) -> Option<LocalTz> {
    let bytes = s.as_bytes();
    let mut pos = 0usize;
    parse_tz_name(bytes, &mut pos)?;
    let std_gmtoff = -parse_posix_offset(bytes, &mut pos)?;
    if pos >= bytes.len() {
        return Some(LocalTz::Fixed(std_gmtoff));
    }
    // Nama DST.
    parse_tz_name(bytes, &mut pos)?;
    let mut dst_gmtoff = std_gmtoff + 3600;
    if pos < bytes.len() && bytes[pos] != b',' {
        dst_gmtoff = -parse_posix_offset(bytes, &mut pos)?;
    }
    // Aturan default glibc (US) bila tidak ditulis.
    let mut start = TzRule::MonthWeekDay(3, 2, 0, 2 * 3600);
    let mut end = TzRule::MonthWeekDay(11, 1, 0, 2 * 3600);
    if pos < bytes.len() && bytes[pos] == b',' {
        pos += 1;
        start = parse_tz_rule(bytes, &mut pos)?;
        if pos >= bytes.len() || bytes[pos] != b',' {
            return None;
        }
        pos += 1;
        end = parse_tz_rule(bytes, &mut pos)?;
    }
    if pos != bytes.len() {
        return None;
    }
    Some(LocalTz::Posix(PosixTz {
        std_offset: std_gmtoff,
        dst_offset: Some(dst_gmtoff),
        start,
        end,
    }))
}

fn parse_tz_name(bytes: &[u8], pos: &mut usize) -> Option<()> {
    if *pos < bytes.len() && bytes[*pos] == b'<' {
        let start = *pos + 1;
        let mut i = start;
        while i < bytes.len() && bytes[i] != b'>' {
            i += 1;
        }
        if i >= bytes.len() || i == start {
            return None;
        }
        *pos = i + 1;
        return Some(());
    }
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos].is_ascii_alphabetic() {
        *pos += 1;
    }
    if *pos - start < 3 {
        return None;
    }
    Some(())
}

/// Offset POSIX `[-]hh[:mm[:ss]]` (tanda + = barat UTC).
fn parse_posix_offset(bytes: &[u8], pos: &mut usize) -> Option<i64> {
    let mut sign: i64 = 1;
    if *pos < bytes.len() && (bytes[*pos] == b'+' || bytes[*pos] == b'-') {
        if bytes[*pos] == b'-' {
            sign = -1;
        }
        *pos += 1;
    }
    let hh = parse_u32_digits(bytes, pos)?;
    if hh > 24 {
        return None;
    }
    let mut total = i64::from(hh) * 3600;
    for scale in [60i64, 1] {
        if *pos < bytes.len() && bytes[*pos] == b':' {
            *pos += 1;
            let v = parse_u32_digits(bytes, pos)?;
            if v > 59 {
                return None;
            }
            total += i64::from(v) * scale;
        }
    }
    Some(sign * total)
}

fn parse_u32_digits(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let start = *pos;
    let mut value: u32 = 0;
    while *pos < bytes.len() && bytes[*pos].is_ascii_digit() {
        value = value.checked_mul(10)?.checked_add(u32::from(bytes[*pos] - b'0'))?;
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    Some(value)
}

fn parse_tz_rule(bytes: &[u8], pos: &mut usize) -> Option<TzRule> {
    let rule = if *pos < bytes.len() && bytes[*pos] == b'J' {
        *pos += 1;
        let n = parse_u32_digits(bytes, pos)?;
        if !(1..=365).contains(&n) {
            return None;
        }
        TzRule::JulianNoLeap(n, 2 * 3600)
    } else if *pos < bytes.len() && bytes[*pos] == b'M' {
        *pos += 1;
        let month = parse_u32_digits(bytes, pos)?;
        if *pos >= bytes.len() || bytes[*pos] != b'.' {
            return None;
        }
        *pos += 1;
        let week = parse_u32_digits(bytes, pos)?;
        if *pos >= bytes.len() || bytes[*pos] != b'.' {
            return None;
        }
        *pos += 1;
        let weekday = parse_u32_digits(bytes, pos)?;
        if !(1..=12).contains(&month) || !(1..=5).contains(&week) || weekday > 6 {
            return None;
        }
        TzRule::MonthWeekDay(month, week, weekday, 2 * 3600)
    } else {
        let n = parse_u32_digits(bytes, pos)?;
        if n > 365 {
            return None;
        }
        TzRule::DayOfYear(n, 2 * 3600)
    };
    if *pos < bytes.len() && bytes[*pos] == b'/' {
        *pos += 1;
        let secs = parse_rule_time(bytes, pos)?;
        return Some(match rule {
            TzRule::JulianNoLeap(n, _) => TzRule::JulianNoLeap(n, secs),
            TzRule::DayOfYear(n, _) => TzRule::DayOfYear(n, secs),
            TzRule::MonthWeekDay(m, w, d, _) => TzRule::MonthWeekDay(m, w, d, secs),
        });
    }
    Some(rule)
}

/// Waktu aturan `[-]hh[:mm[:ss]]` (glibc: -167..167 jam).
fn parse_rule_time(bytes: &[u8], pos: &mut usize) -> Option<i64> {
    let mut sign: i64 = 1;
    if *pos < bytes.len() && (bytes[*pos] == b'+' || bytes[*pos] == b'-') {
        if bytes[*pos] == b'-' {
            sign = -1;
        }
        *pos += 1;
    }
    let hh = parse_u32_digits(bytes, pos)?;
    if hh > 167 {
        return None;
    }
    let mut total = i64::from(hh) * 3600;
    for scale in [60i64, 1] {
        if *pos < bytes.len() && bytes[*pos] == b':' {
            *pos += 1;
            let v = parse_u32_digits(bytes, pos)?;
            if v > 59 {
                return None;
            }
            total += i64::from(v) * scale;
        }
    }
    Some(sign * total)
}

/// Parse file TZif (v1/v2/v3/v4). Blok 64-bit dipakai bila versi ≥2.
pub fn parse_tzif(bytes: &[u8]) -> Option<LocalTz> {
    fn be32(b: &[u8], off: usize) -> Option<i64> {
        let v = u32::from_be_bytes([*b.get(off)?, *b.get(off + 1)?, *b.get(off + 2)?, *b.get(off + 3)?]);
        Some(i64::from(v as i32))
    }
    fn header(b: &[u8], off: usize) -> Option<(u8, [usize; 6])> {
        if b.get(off..off + 4)? != b"TZif" {
            return None;
        }
        let version = *b.get(off + 4)?;
        let mut counts = [0usize; 6];
        for (i, c) in counts.iter_mut().enumerate() {
            *c = be32(b, off + 20 + i * 4)? as usize;
        }
        Some((version, counts))
    }
    fn block_len(counts: &[usize; 6], wide: bool) -> usize {
        let [isutcnt, isstdcnt, leapcnt, timecnt, typecnt, charcnt] = *counts;
        let tsize = if wide { 8 } else { 4 };
        timecnt * tsize + timecnt + typecnt * 6 + charcnt + leapcnt * (tsize + 4) + isstdcnt + isutcnt
    }
    fn read_block(
        b: &[u8],
        mut off: usize,
        counts: &[usize; 6],
        wide: bool,
    ) -> Option<(Vec<(i64, usize)>, Vec<i64>, Vec<bool>, usize)> {
        let [_, _, leapcnt, timecnt, typecnt, charcnt] = *counts;
        let mut times = Vec::with_capacity(timecnt);
        for _ in 0..timecnt {
            if wide {
                let hi = be32(b, off)?;
                let lo = be32(b, off + 4)? as u32 as i64;
                times.push((hi << 32) | lo);
                off += 8;
            } else {
                times.push(be32(b, off)?);
                off += 4;
            }
        }
        let mut transitions = Vec::with_capacity(timecnt);
        for t in times {
            let idx = *b.get(off)? as usize;
            off += 1;
            transitions.push((t, idx));
        }
        let mut offsets = Vec::with_capacity(typecnt);
        let mut is_dst = Vec::with_capacity(typecnt);
        for _ in 0..typecnt {
            offsets.push(be32(b, off)?);
            is_dst.push(*b.get(off + 4)? != 0);
            off += 6;
        }
        off += charcnt + leapcnt * (if wide { 12 } else { 8 });
        Some((transitions, offsets, is_dst, off))
    }

    let (version, counts) = header(bytes, 0)?;
    if version == 0 || version == b'1' {
        let (transitions, offsets, is_dst, _) = read_block(bytes, 44, &counts, false)?;
        return Some(LocalTz::Tzif {
            transitions,
            offsets,
            is_dst,
            footer: None,
        });
    }
    let second = 44 + block_len(&counts, false);
    let (_, counts2) = header(bytes, second)?;
    let (transitions, offsets, is_dst, end) = read_block(bytes, second + 44, &counts2, true)?;
    // Footer: "\n<POSIX TZ>\n" sesudah blok kedua.
    let footer = bytes.get(end..).and_then(|rest| {
        let text = std::str::from_utf8(rest).ok()?;
        let inner = text.strip_prefix('\n')?.strip_suffix('\n')?;
        if inner.is_empty() {
            return None;
        }
        match parse_posix_tz(inner) {
            Some(LocalTz::Posix(p)) => Some(p),
            Some(LocalTz::Fixed(off)) => Some(PosixTz {
                std_offset: off,
                dst_offset: None,
                start: TzRule::MonthWeekDay(3, 2, 0, 7200),
                end: TzRule::MonthWeekDay(11, 1, 0, 7200),
            }),
            _ => None,
        }
    });
    Some(LocalTz::Tzif {
        transitions,
        offsets,
        is_dst,
        footer,
    })
}

const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const DAYS_LONG: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// `strftime` subset C locale: `%Y %y %m %d %e %H %I %M %S %p %j %b %B
/// %a %A %F %T %n %t %%`. Specifier tak dikenal disalin literal
/// (perilaku glibc). `%%` → `%`.
pub fn format_strftime(format: &str, parts: &LogTimeParts) -> String {
    let mut out = String::with_capacity(format.len() + 16);
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let Some(spec) = chars.next() else {
            out.push('%');
            break;
        };
        match spec {
            'Y' => out.push_str(&format!("{:04}", parts.year)),
            'y' => out.push_str(&format!("{:02}", parts.year.rem_euclid(100))),
            'm' => out.push_str(&format!("{:02}", parts.month)),
            'd' => out.push_str(&format!("{:02}", parts.day)),
            'e' => out.push_str(&format!("{:2}", parts.day)),
            'H' => out.push_str(&format!("{:02}", parts.hour)),
            'I' => {
                let h = parts.hour % 12;
                out.push_str(&format!("{:02}", if h == 0 { 12 } else { h }));
            }
            'M' => out.push_str(&format!("{:02}", parts.minute)),
            'S' => out.push_str(&format!("{:02}", parts.second)),
            'p' => out.push_str(if parts.hour < 12 { "AM" } else { "PM" }),
            'j' => out.push_str(&format!("{:03}", parts.yearday)),
            'b' | 'h' => out.push_str(MONTHS_SHORT[(parts.month.max(1) - 1) as usize]),
            'B' => out.push_str(MONTHS_LONG[(parts.month.max(1) - 1) as usize]),
            'a' => out.push_str(DAYS_SHORT[(parts.weekday % 7) as usize]),
            'A' => out.push_str(DAYS_LONG[(parts.weekday % 7) as usize]),
            'F' => out.push_str(&format!(
                "{:04}-{:02}-{:02}",
                parts.year, parts.month, parts.day
            )),
            'T' => out.push_str(&format!(
                "{:02}:{:02}:{:02}",
                parts.hour, parts.minute, parts.second
            )),
            'n' => out.push('\n'),
            't' => out.push('\t'),
            '%' => out.push('%'),
            other => {
                out.push('%');
                out.push(other);
            }
        }
    }
    out
}

/// Prefix baris file log: bila `timestamp_enabled`, hasil `strftime`
/// + tepat satu spasi; selain itu kosong (D-16 TERAMATI).
pub fn log_prefix(log_time_format: &str, timestamp_enabled: bool, parts: &LogTimeParts) -> String {
    if timestamp_enabled {
        format!("{} ", format_strftime(log_time_format, parts))
    } else {
        String::new()
    }
}

/// Satu baris file log utuh (tanpa `\n` akhir): prefix + pesan.
pub fn format_log_line(
    message: &str,
    log_time_format: &str,
    timestamp_enabled: bool,
    parts: &LogTimeParts,
) -> String {
    format!("{}{}", log_prefix(log_time_format, timestamp_enabled, parts), message)
}

/// Apakah baris log ditulis ke stdout? Hanya bila `output=1`
/// (TERAMATI; default 0 → stdout senyap).
pub fn should_write_stdout(output_enabled: bool) -> bool {
    output_enabled
}

/// String `lanmode` untuk baris Started server: `"ON"`/`"OFF"` huruf
/// besar (D-15 TERAMATI).
pub fn lanmode_str(lan_mode: bool) -> &'static str {
    if lan_mode {
        "ON"
    } else {
        "OFF"
    }
}

/// Alasan `[part]` (D-15 TERAMATI): 0=timeout/crash/connection-lost,
/// 1=quit, 2=kick/ban.
pub const PART_REASON_TIMEOUT: u32 = 0;
/// `[part]` reason 1 = quit.
pub const PART_REASON_QUIT: u32 = 1;
/// `[part]` reason 2 = kick/ban.
pub const PART_REASON_KICK_BAN: u32 = 2;

// ---------------------------------------------------------------------------
// Format pesan (bagian sesudah prefix)
// ---------------------------------------------------------------------------

/// `[join] %s has joined the server (%u:%s)` — §5 L-02.
/// `%u` pertama = player id, `%s` = alamat IP pemain.
pub fn join(prefix: &str, name: &str, player_id: u32, ip: &str) -> String {
    format!("{prefix}[join] {name} has joined the server ({player_id}:{ip})")
}

/// `[part] %s has left the server (%u:%u)` — §5 L-03.
/// `%u` kedua = reason disconnect (0/1/2, lihat `PART_REASON_*`).
pub fn part(prefix: &str, name: &str, player_id: u32, part_reason: u32) -> String {
    format!("{prefix}[part] {name} has left the server ({player_id}:{part_reason})")
}

/// `[npc:join] %s has joined the server (%u:%s)` — §5 L-04.
pub fn npc_join(prefix: &str, name: &str, player_id: u32, ip: &str) -> String {
    format!("{prefix}[npc:join] {name} has joined the server ({player_id}:{ip})")
}

/// `[npc:part] %s has left the server (%u:%u)` — §5 L-05.
pub fn npc_part(prefix: &str, name: &str, player_id: u32, part_reason: u32) -> String {
    format!("{prefix}[npc:part] {name} has left the server ({player_id}:{part_reason})")
}

/// `[query:%c] from %s` — §5 L-06 (Q-14).
/// `%c` = opcode query ('i'/'p'/'c'/'d'/'r'/'x').
pub fn query(prefix: &str, opcode: char, ip: &str) -> String {
    format!("{prefix}[query:{opcode}] from {ip}")
}

/// `BAD RCON ATTEMPT BY: %s` — §5 L-07 (R-14).
pub fn bad_rcon_attempt(prefix: &str, ip: &str) -> String {
    format!("{prefix}BAD RCON ATTEMPT BY: {ip}")
}

/// `Started server on port: %d, with maxplayers: %d lanmode is %s.`
/// — §5 L-08. `lanmode` dari [`lanmode_str`] (`"ON"`/`"OFF"`).
/// Catatan: di server asli baris ini `printf` langsung (bukan
/// `logprintf`) — lihat [`started_server_printf`].
pub fn started_server(prefix: &str, port: u32, max_players: u32, lanmode: &str) -> String {
    format!("{prefix}Started server on port: {port}, with maxplayers: {max_players} lanmode is {lanmode}.")
}

/// `Started server on %s:%d, with maxplayers: %d lanmode is %s.`
/// — §5 L-09 (varian bind).
pub fn started_server_bind(
    prefix: &str,
    bind: &str,
    port: u32,
    max_players: u32,
    lanmode: &str,
) -> String {
    format!("{prefix}Started server on {bind}:{port}, with maxplayers: {max_players} lanmode is {lanmode}.")
}

/// Teks `printf` Started server persis (TERAMATI Init):
/// `"\nStarted server on port: %d, with maxplayers: %d lanmode is %s.\n\n"`.
pub fn started_server_printf(port: u32, max_players: u32, lan_mode: bool) -> String {
    format!(
        "\nStarted server on port: {port}, with maxplayers: {max_players} lanmode is {}.\n\n",
        lanmode_str(lan_mode)
    )
}

/// Varian bind dari [`started_server_printf`]:
/// `"\nStarted server on %s:%d, with maxplayers: %d lanmode is %s.\n\n"`.
pub fn started_server_bind_printf(bind: &str, port: u32, max_players: u32, lan_mode: bool) -> String {
    format!(
        "\nStarted server on {bind}:{port}, with maxplayers: {max_players} lanmode is {}.\n\n",
        lanmode_str(lan_mode)
    )
}

/// `Loaded log file: "server_log.txt".` — §5 L-10.
pub fn loaded_log_file(prefix: &str) -> String {
    format!("{prefix}Loaded log file: \"server_log.txt\".")
}

/// `Failed to load log file: "server_log.txt".` — §5 L-11.
pub fn failed_to_load_log_file(prefix: &str) -> String {
    format!("{prefix}Failed to load log file: \"server_log.txt\".")
}

/// `Reloaded log file: "server_log.txt".` — §5 L-12.
pub fn reloaded_log_file(prefix: &str) -> String {
    format!("{prefix}Reloaded log file: \"server_log.txt\".")
}

/// `Unable to exec file '%s'.` — handler `exec` gagal fopen (TERAMATI;
/// `file` termasuk ekstensi `.cfg`).
pub fn unable_to_exec_file(prefix: &str, file: &str) -> String {
    format!("{prefix}Unable to exec file '{file}'.")
}

/// `Server password has been removed.` — callback `password` (TERAMATI).
pub fn server_password_removed(prefix: &str) -> String {
    format!("{prefix}Server password has been removed.")
}

/// `Setting server password to: "%s"` — callback `password` (TERAMATI).
pub fn setting_server_password(prefix: &str, password: &str) -> String {
    format!("{prefix}Setting server password to: \"{password}\"")
}

/// `  Loading filterscript '%s.amx'...` — §5 L-13 (dua spasi di depan).
pub fn loading_filterscript(prefix: &str, name: &str) -> String {
    format!("{prefix}  Loading filterscript '{name}.amx'...")
}

/// `  Loaded %d filterscripts.` — §5 L-14.
pub fn loaded_filterscripts(prefix: &str, count: u32) -> String {
    format!("{prefix}  Loaded {count} filterscripts.")
}

/// ` Loading plugin: %s` — §5 L-15 (satu spasi di depan).
pub fn loading_plugin(prefix: &str, name: &str) -> String {
    format!("{prefix} Loading plugin: {name}")
}

/// ` Loaded %d plugins.` — §5 L-16.
pub fn loaded_plugins(prefix: &str, count: u32) -> String {
    format!("{prefix} Loaded {count} plugins.")
}

/// `RCON (In-Game): Player #%d (%s) has logged in.` — §5 L-17.
pub fn rcon_ingame_login(prefix: &str, player_id: u32, name: &str) -> String {
    format!("{prefix}RCON (In-Game): Player #{player_id} ({name}) has logged in.")
}

/// `RCON (In-Game): Player #%d (%s) failed login.` — §5 L-18.
pub fn rcon_ingame_failed_login(prefix: &str, player_id: u32, name: &str) -> String {
    format!("{prefix}RCON (In-Game): Player #{player_id} ({name}) failed login.")
}

/// `RCON (In-Game): Player [%s] sent command: %s` — §5 L-19.
pub fn rcon_ingame_command(prefix: &str, name: &str, command: &str) -> String {
    format!("{prefix}RCON (In-Game): Player [{name}] sent command: {command}")
}

/// `SERVER: Bad admin password. Repeated attempts will get you banned.`
/// — §5 L-20.
pub fn bad_admin_password(prefix: &str) -> String {
    format!("{prefix}SERVER: Bad admin password. Repeated attempts will get you banned.")
}

/// `I couldn't load any gamemode scripts. Please verify your server.cfg`
/// — §5 L-21.
pub fn no_gamemode_scripts(prefix: &str) -> String {
    format!("{prefix}I couldn't load any gamemode scripts. Please verify your server.cfg")
}

/// `It needs a gamemode0 line at the very least.` — §5 L-22.
pub fn gamemode0_needed(prefix: &str) -> String {
    format!("{prefix}It needs a gamemode0 line at the very least.")
}

/// `Error: Your password must be changed from the default password, please change it.`
/// — §5 L-23 (D-14 fatal).
pub fn default_password_must_change(prefix: &str) -> String {
    format!("{prefix}Error: Your password must be changed from the default password, please change it.")
}

/// `Unable to start server on %s:%d. Port in use?` — §5 L-24.
pub fn unable_to_start_server(prefix: &str, bind: &str, port: u32) -> String {
    format!("{prefix}Unable to start server on {bind}:{port}. Port in use?")
}

/// Banner versi 0.3.7 (TERAMATI worker4):
/// `SA-MP Dedicated Server\n----------------------\nv0.3.7-R2, (C)2005-2015 SA-MP Team\n`.
pub fn banner_037() -> String {
    "SA-MP Dedicated Server\n----------------------\nv0.3.7-R2, (C)2005-2015 SA-MP Team\n"
        .to_string()
}

/// Banner versi 0.3DL — L-01 (TERAMATI):
/// `SA-MP Dedicated Server\n----------------------\nv0.3.DL-R1, (C)2005-2018 SA-MP Team\n`.
pub fn banner_03dl() -> String {
    "SA-MP Dedicated Server\n----------------------\nv0.3.DL-R1, (C)2005-2018 SA-MP Team\n"
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts_123456() -> LogTimeParts {
        LogTimeParts {
            year: 2026,
            month: 12,
            day: 7,
            hour: 12,
            minute: 34,
            second: 56,
            weekday: 1,
            yearday: 341,
        }
    }

    #[test]
    fn strftime_subset_and_default_prefix() {
        let p = parts_123456();
        assert_eq!(format_strftime(DEFAULT_LOG_TIME_FORMAT, &p), "[12:34:56]");
        assert_eq!(
            log_prefix(DEFAULT_LOG_TIME_FORMAT, true, &p),
            "[12:34:56] "
        );
        assert_eq!(log_prefix(DEFAULT_LOG_TIME_FORMAT, false, &p), "");
        assert_eq!(
            format_log_line("halo", DEFAULT_LOG_TIME_FORMAT, true, &p),
            "[12:34:56] halo"
        );
        assert_eq!(format_log_line("halo", DEFAULT_LOG_TIME_FORMAT, false, &p), "halo");
        // Format kosong + timestamp → satu spasi (fprintf "%s %s").
        assert_eq!(log_prefix("", true, &p), " ");
        assert_eq!(
            format_strftime("%Y-%m-%d %H:%M:%S", &p),
            "2026-12-07 12:34:56"
        );
        assert_eq!(format_strftime("%d/%m/%y", &p), "07/12/26");
        assert_eq!(format_strftime("%I %p", &p), "12 PM");
        assert_eq!(format_strftime("100%%", &p), "100%");
        assert_eq!(format_strftime("%Q", &p), "%Q");
        assert_eq!(
            format_strftime(BAN_DATE_FORMAT, &p),
            "[07/12/26 | 12:34:56]"
        );
    }

    #[test]
    fn parts_from_unix_known_timestamps() {
        let epoch = parts_from_unix(0, 0);
        assert_eq!(
            (epoch.year, epoch.month, epoch.day, epoch.hour, epoch.minute, epoch.second),
            (1970, 1, 1, 0, 0, 0)
        );
        assert_eq!(epoch.weekday, 4); // Kamis
        assert_eq!(epoch.yearday, 1);
        // 1700000000 = 2023-11-14 22:13:20 UTC (Selasa).
        let t = parts_from_unix(1_700_000_000, 0);
        assert_eq!(
            (t.year, t.month, t.day, t.hour, t.minute, t.second, t.weekday),
            (2023, 11, 14, 22, 13, 20, 2)
        );
        // Offset +7 jam (WIB).
        let wib = parts_from_unix(1_700_000_000, 7 * 3600);
        assert_eq!((wib.day, wib.hour), (15, 5));
        // Tahun kabisat: 2024-02-29.
        let leap = parts_from_unix(1_709_164_800, 0);
        assert_eq!((leap.year, leap.month, leap.day, leap.yearday), (2024, 2, 29, 60));
    }

    #[test]
    fn stdout_only_when_output_enabled() {
        assert!(should_write_stdout(true));
        assert!(!should_write_stdout(false));
    }

    #[test]
    fn logfmt_join_part_npc() {
        // L-02/L-03/L-04/L-05 (TERAMATI, §5).
        assert_eq!(
            join(NO_PREFIX, "Farhan", 0, "1.2.3.4"),
            "[join] Farhan has joined the server (0:1.2.3.4)"
        );
        assert_eq!(
            part(NO_PREFIX, "Farhan", 0, PART_REASON_QUIT),
            "[part] Farhan has left the server (0:1)"
        );
        assert_eq!(PART_REASON_TIMEOUT, 0);
        assert_eq!(PART_REASON_KICK_BAN, 2);
        assert_eq!(
            npc_join(NO_PREFIX, "NPC1", 5, "127.0.0.1"),
            "[npc:join] NPC1 has joined the server (5:127.0.0.1)"
        );
        assert_eq!(
            npc_part(NO_PREFIX, "NPC1", 5, 1),
            "[npc:part] NPC1 has left the server (5:1)"
        );
    }

    #[test]
    fn logfmt_query_line_q14() {
        // Q-14 (TERAMATI): baris log query; opcode 'i', IP pengirim.
        assert_eq!(
            query(NO_PREFIX, 'i', "1.2.3.4"),
            "[query:i] from 1.2.3.4"
        );
        assert_eq!(
            query(NO_PREFIX, 'p', "10.0.0.9"),
            "[query:p] from 10.0.0.9"
        );
    }

    #[test]
    fn logfmt_bad_rcon_attempt() {
        // L-07 (TERAMATI) — R-14.
        assert_eq!(
            bad_rcon_attempt(NO_PREFIX, "1.2.3.4"),
            "BAD RCON ATTEMPT BY: 1.2.3.4"
        );
    }

    #[test]
    fn logfmt_started_server() {
        // L-08/L-09 (TERAMATI); lanmode "ON"/"OFF" (D-15).
        assert_eq!(lanmode_str(true), "ON");
        assert_eq!(lanmode_str(false), "OFF");
        assert_eq!(
            started_server(NO_PREFIX, 8192, 50, lanmode_str(false)),
            "Started server on port: 8192, with maxplayers: 50 lanmode is OFF."
        );
        assert_eq!(
            started_server_bind(NO_PREFIX, "0.0.0.0", 8192, 50, lanmode_str(true)),
            "Started server on 0.0.0.0:8192, with maxplayers: 50 lanmode is ON."
        );
        assert_eq!(
            started_server_printf(8192, 50, false),
            "\nStarted server on port: 8192, with maxplayers: 50 lanmode is OFF.\n\n"
        );
        assert_eq!(
            started_server_bind_printf("127.0.0.1", 8192, 50, true),
            "\nStarted server on 127.0.0.1:8192, with maxplayers: 50 lanmode is ON.\n\n"
        );
    }

    #[test]
    fn logfmt_log_file_lines() {
        // L-10/L-11/L-12 (TERAMATI).
        assert_eq!(
            loaded_log_file(NO_PREFIX),
            "Loaded log file: \"server_log.txt\"."
        );
        assert_eq!(
            failed_to_load_log_file(NO_PREFIX),
            "Failed to load log file: \"server_log.txt\"."
        );
        assert_eq!(
            reloaded_log_file(NO_PREFIX),
            "Reloaded log file: \"server_log.txt\"."
        );
        assert_eq!(
            unable_to_exec_file(NO_PREFIX, "server.cfg"),
            "Unable to exec file 'server.cfg'."
        );
        assert_eq!(
            server_password_removed(NO_PREFIX),
            "Server password has been removed."
        );
        assert_eq!(
            setting_server_password(NO_PREFIX, "rahasia"),
            "Setting server password to: \"rahasia\""
        );
    }

    #[test]
    fn logfmt_filterscript_plugin_lines() {
        // L-13..L-16 (TERAMATI) — perhatikan jumlah spasi di depan.
        assert_eq!(
            loading_filterscript(NO_PREFIX, "base"),
            "  Loading filterscript 'base.amx'..."
        );
        assert_eq!(
            loaded_filterscripts(NO_PREFIX, 4),
            "  Loaded 4 filterscripts."
        );
        assert_eq!(
            loading_plugin(NO_PREFIX, "streamer"),
            " Loading plugin: streamer"
        );
        assert_eq!(loaded_plugins(NO_PREFIX, 2), " Loaded 2 plugins.");
    }

    #[test]
    fn logfmt_rcon_ingame_lines() {
        // L-17/L-18/L-19 (TERAMATI).
        assert_eq!(
            rcon_ingame_login(NO_PREFIX, 0, "Farhan"),
            "RCON (In-Game): Player #0 (Farhan) has logged in."
        );
        assert_eq!(
            rcon_ingame_failed_login(NO_PREFIX, 0, "Farhan"),
            "RCON (In-Game): Player #0 (Farhan) failed login."
        );
        assert_eq!(
            rcon_ingame_command(NO_PREFIX, "Farhan", "kick 1"),
            "RCON (In-Game): Player [Farhan] sent command: kick 1"
        );
    }

    #[test]
    fn logfmt_misc_lines() {
        // L-20..L-24 (TERAMATI).
        assert_eq!(
            bad_admin_password(NO_PREFIX),
            "SERVER: Bad admin password. Repeated attempts will get you banned."
        );
        assert_eq!(
            no_gamemode_scripts(NO_PREFIX),
            "I couldn't load any gamemode scripts. Please verify your server.cfg"
        );
        assert_eq!(
            gamemode0_needed(NO_PREFIX),
            "It needs a gamemode0 line at the very least."
        );
        assert_eq!(
            default_password_must_change(NO_PREFIX),
            "Error: Your password must be changed from the default password, please change it."
        );
        assert_eq!(
            unable_to_start_server(NO_PREFIX, "0.0.0.0", 8192),
            "Unable to start server on 0.0.0.0:8192. Port in use?"
        );
    }

    #[test]
    fn logfmt_prefix_is_caller_supplied() {
        // Prefix dari log_prefix (D-16) ditempel apa adanya.
        let p = parts_123456();
        let prefix = log_prefix(DEFAULT_LOG_TIME_FORMAT, true, &p);
        assert_eq!(
            join(&prefix, "Farhan", 0, "1.2.3.4"),
            "[12:34:56] [join] Farhan has joined the server (0:1.2.3.4)"
        );
    }

    #[test]
    fn w7_posix_tz_fixed_and_dst() {
        // WIB: POSIX "WIB-7" → gmtoff +7 jam.
        let wib = parse_posix_tz("WIB-7").unwrap();
        assert_eq!(wib.offset_at(0), 7 * 3600);
        assert_eq!(wib.offset_at(1_700_000_000), 7 * 3600);
        // EST5EDT aturan US eksplisit: musim panas -4, dingin -5.
        let est = parse_posix_tz("EST5EDT,M3.2.0/2,M11.1.0/2").unwrap();
        let summer = 1_719_792_000; // 2024-07-01T00:00Z
        let winter = 1_704_067_200; // 2024-01-01T00:00Z
        assert_eq!(est.offset_at(summer), -4 * 3600);
        assert_eq!(est.offset_at(winter), -5 * 3600);
        // Transisi 2024: mulai 10 Mar 02:00 EST = 07:00Z; akhir
        // 3 Nov 02:00 EDT = 06:00Z.
        let start_utc = 1_710_054_000; // 2024-03-10T07:00Z
        assert_eq!(est.offset_at(start_utc - 1), -5 * 3600);
        assert_eq!(est.offset_at(start_utc), -4 * 3600);
        let end_utc = 1_730_613_600; // 2024-11-03T06:00Z
        assert_eq!(est.offset_at(end_utc - 1), -4 * 3600);
        assert_eq!(est.offset_at(end_utc), -5 * 3600);
        // Aturan Jn + belahan selatan (NZST-12NZDT,M9.5.0,M4.1.0/3).
        let nz = parse_posix_tz("NZST-12NZDT,M9.5.0,M4.1.0/3").unwrap();
        assert_eq!(nz.offset_at(1_704_067_200), 13 * 3600); // Jan: DST
        assert_eq!(nz.offset_at(1_719_792_000), 12 * 3600); // Jul: standar
        // String rusak → None.
        assert!(parse_posix_tz("").is_none());
        assert!(parse_posix_tz("AB1").is_none()); // nama <3
        assert!(parse_posix_tz("EST").is_none()); // tanpa offset
    }

    #[test]
    fn w7_tzif_v1_parse() {
        // TZif v1 sintetis: 2 ttinfo (+7 standar, +8 DST), 1
        // transisi pada t=1000 ke ttinfo 1.
        let mut b = Vec::new();
        b.extend_from_slice(b"TZif");
        b.push(0); // versi 1
        b.extend_from_slice(&[0u8; 15]);
        let counts: [u32; 6] = [0, 0, 0, 1, 2, 8]; // isut,isstd,leap,time,type,char
        for c in counts {
            b.extend_from_slice(&c.to_be_bytes());
        }
        b.extend_from_slice(&1000i32.to_be_bytes()); // transisi
        b.push(1); // indeks ttinfo
        // ttinfo 0: +25200, isdst 0, abbr 0
        b.extend_from_slice(&25200i32.to_be_bytes());
        b.push(0);
        b.push(0);
        // ttinfo 1: +28800, isdst 1, abbr 4
        b.extend_from_slice(&28800i32.to_be_bytes());
        b.push(1);
        b.push(4);
        b.extend_from_slice(b"WIB\0WIT\0");
        let tz = parse_tzif(&b).unwrap();
        assert_eq!(tz.offset_at(0), 25200); // sebelum transisi: non-DST pertama
        assert_eq!(tz.offset_at(999), 25200);
        assert_eq!(tz.offset_at(1000), 28800);
        assert_eq!(tz.offset_at(2_000_000), 28800);
        // Magic rusak → None.
        assert!(parse_tzif(b"bukan tzif").is_none());
        // local_parts_at memakai zona proses (di test ini hanya
        // memeriksa konsistensi parts_from_unix+offset).
        let p = local_parts_at(0);
        assert_eq!(p, parts_from_unix(0, local_offset_at(0)));
    }

    #[test]
    fn logfmt_banners() {
        assert_eq!(
            banner_037(),
            "SA-MP Dedicated Server\n----------------------\nv0.3.7-R2, (C)2005-2015 SA-MP Team\n"
        );
        assert_eq!(
            banner_03dl(),
            "SA-MP Dedicated Server\n----------------------\nv0.3.DL-R1, (C)2005-2018 SA-MP Team\n"
        );
    }
}
