//! RCON jarak jauh — `re/phase2/query-rcon.md` §4, diperbarui Fase
//! 4a/4b (format balasan dari string binary + decompile dispatcher).
//!
//! Format request (`0x80d323a`, TERAMATI): header 11 byte opcode `x` +
//! `u16 passLen LE` + password + `u16 cmdLen LE` + command.
//! Password plaintext, tanpa hash. Format reply (`0x80d30b0`, TERAMATI):
//! `[11-byte header][msgLen u16 LE][msg]`; satu command bisa menghasilkan
//! N datagram (satu per baris pesan console).
//!
//! Dispatcher penuh (command + fallback variable + `OnRconCommand`)
//! ada di `samp-server::console`; modul ini menyediakan framing,
//! format balasan murni, dan [`dispatch_rcon_command`] subset stateless
//! (dipakai fallback crate net bila hook tidak terpasang).
//!
//! Gate `rcon` aktif/mati adalah tanggung jawab CALLER — `handle_rcon`
//! mengasumsikan RCON diaktifkan (default variable `rcon` = 1).

use std::net::Ipv4Addr;

use crate::config::{buggy_strlower, strtok_space, ConsoleVars};
use crate::logfmt;

/// Pesan balasan bila password RCON salah — TERAMATI (string ADA di binary
/// `samp03svr` DAN di open.mp `query.cpp`).
pub const INVALID_PASSWORD_MSG: &str = "Invalid RCON password.";

/// Panjang minimal frame RCON: 11 header + 2 passLen (R-05).
pub const RCON_MIN_FRAME_LEN: usize = 13;

/// 20 perintah konsol (nama + urutan TERAMATI, §4.4; base tabel 037
/// `0x8196920`, 03DL `0x81a3940`). `password` BUKAN command di tabel
/// ini — ia console variable; format balasannya mengikuti string
/// binary `Password is %s` dst. (lihat [`password_reply`]; string itu
/// berasal dari RakNet ConsoleServer yang ter-link — jangkauannya via
/// RCON SA-MP adalah INFERENSI Fase 4b, probe 4d).
pub const RCON_COMMANDS: &[&str; 20] = &[
    "echo", "exec", "cmdlist", "varlist", "exit", "kick", "ban", "gmx", "changemode", "say",
    "reloadbans", "reloadlog", "players", "banip", "unbanip", "gravity", "weather", "loadfs",
    "unloadfs", "reloadfs",
];

// ---------------------------------------------------------------------------
// Framing
// ---------------------------------------------------------------------------

/// Frame RCON yang sudah di-parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RconFrame {
    /// 11 byte header request asli (termasuk opcode `x`).
    pub header: [u8; 11],
    /// Password (passLen byte, apa adanya).
    pub password: Vec<u8>,
    /// Command (cmdLen byte, UTF-8 lossy).
    pub command: String,
}

/// Parse frame RCON dengan validasi panjang eksak:
/// - < 13 byte → `None` (R-05).
/// - `passLen` melewati akhir paket → `None`.
/// - `cmdLen` ≠ sisa byte → `None` (R-06; perintah TIDAK dieksekusi,
///   TIDAK ada pesan invalid).
pub fn parse_rcon_frame(packet: &[u8]) -> Option<RconFrame> {
    if packet.len() < RCON_MIN_FRAME_LEN {
        return None;
    }
    let mut header = [0u8; 11];
    header.copy_from_slice(&packet[..11]);
    let pass_len = u16::from_le_bytes([packet[11], packet[12]]) as usize;
    let pass_start = 13;
    let pass_end = pass_start + pass_len;
    if packet.len() < pass_end + 2 {
        return None;
    }
    let password = packet[pass_start..pass_end].to_vec();
    let cmd_len = u16::from_le_bytes([packet[pass_end], packet[pass_end + 1]]) as usize;
    if packet.len() != pass_end + 2 + cmd_len {
        return None;
    }
    let command = String::from_utf8_lossy(&packet[pass_end + 2..]).into_owned();
    Some(RconFrame {
        header,
        password,
        command,
    })
}

/// Cek password plaintext.
/// R-03: `passLen` ≠ panjang password server → invalid TANPA membandingkan
/// isi (cek panjang dulu).
pub fn check_rcon_password(frame: &RconFrame, server_password: &str) -> bool {
    frame.password.len() == server_password.len()
        && frame.password == server_password.as_bytes()
}

/// Bangun satu datagram reply RCON: `[11-byte header][msgLen u16 LE][msg]`.
pub fn build_rcon_reply(header: &[u8; 11], message: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(13 + message.len());
    out.extend_from_slice(header);
    out.extend_from_slice(&(message.len() as u16).to_le_bytes());
    out.extend_from_slice(message.as_bytes());
    out
}

/// Satu pemain untuk perintah RCON `players` / `kick` / `ban`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RconPlayer {
    /// playerID.
    pub id: u16,
    /// Nama pemain.
    pub name: String,
    /// Ping.
    pub ping: i32,
    /// IP pemain.
    pub ip: Ipv4Addr,
}

// ---------------------------------------------------------------------------
// Format balasan murni
// ---------------------------------------------------------------------------

/// Header `players` (TERAMATI).
pub const PLAYERS_HEADER: &str = "ID\tName\tPing\tIP";

/// Baris-baris `players` (TERAMATI handler `0x809f140` W7-5a):
/// header + baris hanya bila ada pemain terhubung; server kosong →
/// **tanpa baris sama sekali** (handler memeriksa jumlah pemain
/// RakNet ≠ 0 sebelum melog header).
pub fn players_lines(players: &[RconPlayer]) -> Vec<String> {
    if players.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(players.len() + 1);
    out.push(PLAYERS_HEADER.to_string());
    for p in players {
        out.push(format!("{}\t{}\t{}\t{}", p.id, p.name, p.ping, p.ip));
    }
    out
}

/// Format kick/ban TERAMATI (string binary): `%s <#%d - %s> has been
/// kicked.` — spasi sebelum `<#`, TANPA spasi sesudah `#`.
pub fn kick_ban_line(player: &RconPlayer, is_ban: bool) -> String {
    let verb = if is_ban { "banned" } else { "kicked" };
    format!("{} <#{} - {}> has been {}.", player.name, player.id, player.ip, verb)
}

/// `atoi` C penuh (TERAMATI pemakaian di handler kick/ban/gravity/
/// weather/banip W7-5a): lewati whitespace awal, tanda opsional,
/// digit prefix; **tanpa digit → 0** (bukan gagal). Overflow
/// mengikuti glibc `(int)strtol` (jenuh long lalu cast membungkus).
pub fn c_atoi(s: &str) -> i32 {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let mut sign: i64 = 1;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        if bytes[i] == b'-' {
            sign = -1;
        }
        i += 1;
    }
    let mut value: i64 = 0;
    let mut any = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        any = true;
        value = value
            .saturating_mul(10)
            .saturating_add(i64::from(bytes[i] - b'0'));
        i += 1;
    }
    if !any {
        return 0;
    }
    (sign * value) as i32
}

/// `atof` C (prefix float; tanpa digit → 0.0; `inf`/`nan` diterima
/// gaya strtod). Dipakai handler `gravity` (W7-5a TERAMATI).
pub fn c_atof(s: &str) -> f64 {
    let t = s.trim_start_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r'));
    let lower = t.to_ascii_lowercase();
    let (sign, rest) = if let Some(r) = lower.strip_prefix('-') {
        (-1.0, r)
    } else if let Some(r) = lower.strip_prefix('+') {
        (1.0, r)
    } else {
        (1.0, lower.as_str())
    };
    if rest.starts_with("inf") {
        return sign * f64::INFINITY;
    }
    if rest.starts_with("nan") {
        return f64::NAN;
    }
    // Prefix numerik terpanjang: digit* (. digit*)? ([eE][+-]?digit+)?
    let bytes = rest.as_bytes();
    let mut i = 0;
    let mut digits = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return 0.0;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let mut j = i + 1;
        if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    sign * rest[..i].parse::<f64>().unwrap_or(0.0)
}

/// Validasi IP handler `banip`/`unbanip` (TERAMATI `0x809ee90`
/// W7-5a): `strtok(".")` harus menghasilkan tepat 4 bagian
/// (strtok melewati delimiter berurutan), tiap bagian `atoi`
/// dalam 0..=255. Konsekuensi: `"*"` dan `"abc"` lolos (atoi=0),
/// `"1..2.3"` gagal (3 bagian), `"256.1.1.1"` gagal.
pub fn valid_ban_ip(ip: &str) -> bool {
    let parts: Vec<&str> = ip.split('.').filter(|p| !p.is_empty()).collect();
    parts.len() == 4 && parts.iter().all(|p| (0..=255).contains(&c_atoi(p)))
}

/// Target `kick` (TERAMATI handler `0x809ecb0` W7-5a): id =
/// `atoi(strtok(NULL,""))` atas **sisa baris utuh**; pemeriksaan
/// `(ushort)id < 1000` atas `id & 0xffff` (kuirk: `kick abc`
/// menendang pemain 0, `kick 65536` juga pemain 0). `None` =
/// tidak ada argumen / id di luar jangkauan / pemain tidak ada.
pub fn kick_target<'a>(rest: &str, players: &'a [RconPlayer]) -> Option<&'a RconPlayer> {
    if rest.is_empty() {
        return None;
    }
    let id = (c_atoi(rest) as u32 & 0xffff) as i32;
    if !(0..1000).contains(&id) {
        return None;
    }
    players.iter().find(|p| i32::from(p.id) == id)
}

/// Target `ban` (TERAMATI handler `0x809ed80` W7-5a): sama seperti
/// [`kick_target`] tetapi atoi atas **token pertama**
/// (`strtok(NULL," ")`); teks sesudah token diabaikan handler
/// (alasan ban selalu `"CONSOLE BAN"`).
pub fn ban_target<'a>(rest: &str, players: &'a [RconPlayer]) -> Option<&'a RconPlayer> {
    let (token, _) = strtok_space(rest)?;
    let id = (c_atoi(token) as u32 & 0xffff) as i32;
    if !(0..1000).contains(&id) {
        return None;
    }
    players.iter().find(|p| i32::from(p.id) == id)
}

/// Baris-baris `cmdlist` (TERAMATI string binary): header
/// `Console Commands:` + satu nama per baris (urutan tabel) + baris
/// kosong penutup (asli melog baris kosong sesudah iterasi).
pub fn cmdlist_lines() -> Vec<String> {
    let mut out = Vec::with_capacity(RCON_COMMANDS.len() + 2);
    out.push("Console Commands:".to_string());
    out.extend(RCON_COMMANDS.iter().map(|s| format!("  {s}")));
    out.push(String::new());
    out
}

/// Baris-baris `varlist` dari registry (format biner
/// [`ConsoleVars::varlist_lines`]).
pub fn varlist_lines(vars: &ConsoleVars) -> Vec<String> {
    vars.varlist_lines()
}

/// Balasan perintah `password` (string binary; jangkauan via RCON =
/// INFERENSI Fase 4b — probe 4d). Mengembalikan `(balasan, password_baru)`
/// dengan `password_baru = Some(...)` bila ada perubahan:
/// - tanpa arg: `Password is %s` / `No password is set.`
/// - arg berawalan `'0'`: `Password cleared` → set `""`
/// - arg lain: `Password changed to %s`
pub fn password_reply(current: &str, arg: Option<&str>) -> (String, Option<String>) {
    match arg {
        None => {
            if current.is_empty() {
                ("No password is set.".to_string(), None)
            } else {
                (format!("Password is {current}"), None)
            }
        }
        Some(p) if p.starts_with('0') => ("Password cleared".to_string(), Some(String::new())),
        Some(p) => (format!("Password changed to {p}"), Some(p.to_string())),
    }
}

/// Nama file untuk `exec <token>`: `sprintf("%s.cfg", token)` (TERAMATI).
pub fn exec_cfg_filename(token: &str) -> String {
    format!("{token}.cfg")
}

/// Baris usage `exec` tanpa argumen (TERAMATI decompile: dua
/// `logprintf` terpisah `Usage:` lalu `  exec <filename>`).
pub fn exec_usage_lines() -> Vec<String> {
    vec!["Usage:".to_string(), "  exec <filename>".to_string()]
}

/// Baris `Unable to exec file '%s'.` (TERAMATI; `file` termasuk `.cfg`).
pub fn exec_unable_line(file: &str) -> String {
    logfmt::unable_to_exec_file(logfmt::NO_PREFIX, file)
}

/// Balasan `reloadlog` (TERAMATI log-open `0x80a9370` W7-5a):
/// 4 baris `""`, `----------`, `Reloaded log file:
/// "server_log.txt".`, `----------`. Caller membuka ulang file
/// log (action); bila buka gagal handler asli hanya melog
/// `Failed to load log file: "server_log.txt".` — jalur gagal itu
/// dicatat caller sesudah reopen (kasus langka).
pub fn reloadlog_lines() -> Vec<String> {
    vec![
        String::new(),
        "----------".to_string(),
        logfmt::reloaded_log_file(logfmt::NO_PREFIX),
        "----------".to_string(),
    ]
}

/// Balasan `reloadbans` (TERAMATI LoadBans `0x80af1a0` W7-5a):
/// handler tidak punya string sendiri; LoadBans melog 5 baris
/// bila `samp.ban` berhasil dibuka, senyap bila tidak ada.
/// Caller memasok keberadaan file di base dir dan memuat ulang
/// ban list tanpa melog ulang (baris ini adalah log-nya).
pub fn reloadbans_lines(samp_ban_exists: bool) -> Vec<String> {
    if !samp_ban_exists {
        return Vec::new();
    }
    vec![
        String::new(),
        "Ban list".to_string(),
        "--------".to_string(),
        " Loaded: samp.ban".to_string(),
        String::new(),
    ]
}

/// Balasan `banip` TERAMATI (string binary): `IP %s has been banned.`
pub fn banip_line(ip: &str) -> String {
    format!("IP {ip} has been banned.")
}

/// Baris perintah tak dikenal (TERAMATI decompile dispatcher):
/// satu `logprintf` `"Unknown command or variable:\n  %s"` dengan
/// `%s` = token pertama sesudah `strlower` buggy.
pub fn unknown_command_line(token: &str) -> String {
    format!("Unknown command or variable:\n  {}", buggy_strlower(token))
}

/// Broadcast `say` (TERAMATI handler `0x809f0a0` W7-5a):
/// `sprintf("* Admin: %.230s")` — teks dipotong 230 byte.
pub fn say_broadcast_line(text: &str) -> String {
    let mut end = text.len().min(230);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("* Admin: {}", &text[..end])
}

/// Warna broadcast `say` (TERAMATI handler `0x809f0a0` W7-5a:
/// `0x80add20(server, 0x2587ceaa, buf)`).
pub const SAY_COLOR_RGBA: u32 = 0x2587_CEAA;

// ---------------------------------------------------------------------------
// Login RCON in-game (paket 201)
// ---------------------------------------------------------------------------

/// Pesan sukses login in-game (TERAMATI decompile pkt201).
pub const RCON_LOGIN_SUCCESS_MSG: &str = "SERVER: You are logged in as admin.";
/// Pesan gagal login in-game (TERAMATI).
pub const RCON_LOGIN_BAD_PASSWORD_MSG: &str =
    "SERVER: Bad admin password. Repeated attempts will get you banned.";
/// Pesan perintah kosong sesudah login (TERAMATI).
pub const RCON_FORGOT_COMMAND_MSG: &str = "You forgot the RCON command!";
/// Warna client-message balasan in-game: -1 (0xFFFFFFFF, TERAMATI).
pub const RCON_INGAME_MSG_COLOR: u32 = 0xFFFF_FFFF;

/// Hasil pemrosesan satu perintah RCON in-game (paket 201, TERAMATI
/// decompile `0x80ad830`). Caller (world/net) mengeksekusi efek:
/// set flag admin, callback `OnRconLoginAttempt(ip, password, success)`,
/// log, dan client-message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IngameRconOutcome {
    /// `login <pw>` cocok: set admin, callback success=1, log
    /// `RCON (In-Game): Player #%d (%s) has logged in.`, pesan sukses.
    LoggedIn {
        /// Password yang dicoba (untuk callback).
        password: String,
    },
    /// `login <pw>` tidak cocok: callback success=0, log failed,
    /// pesan bad-password. (Tidak ada auto-ban teramati — D-09.)
    BadPassword {
        /// Password yang dicoba (untuk callback).
        password: String,
    },
    /// Sudah login + perintah kosong: pesan `You forgot the RCON command!`.
    ForgotCommand,
    /// Sudah login + perintah non-kosong: log
    /// `RCON (In-Game): Player [%s] sent command: %s` lalu dispatcher
    /// konsol dengan balasan diarahkan ke pemain ini.
    Command(String),
    /// Belum login + bukan `login <pw>` valid: diabaikan diam-diam.
    Ignored,
}

/// Proses input RCON in-game (teks sesudah `/rcon `, apa adanya dari
/// paket 201). Semantik persis decompile:
/// - belum admin: token pertama harus `login` (case-insensitive) dan
///   token kedua ada; selain itu diam. Token kedua dibandingkan
///   `strcmp` persis ke `rcon_password`.
/// - sudah admin: input kosong persis → [`IngameRconOutcome::ForgotCommand`];
///   selain itu [`IngameRconOutcome::Command`] (termasuk `login ...`
///   yang kemudian jatuh ke dispatcher sebagai perintah tak dikenal).
pub fn handle_ingame_rcon(is_admin: bool, rcon_password: &str, input: &str) -> IngameRconOutcome {
    if is_admin {
        if input.is_empty() {
            return IngameRconOutcome::ForgotCommand;
        }
        return IngameRconOutcome::Command(input.to_string());
    }
    let Some((first, rest)) = strtok_space(input) else {
        return IngameRconOutcome::Ignored;
    };
    if !first.eq_ignore_ascii_case("login") {
        return IngameRconOutcome::Ignored;
    }
    let Some((attempt, _)) = strtok_space(rest) else {
        return IngameRconOutcome::Ignored;
    };
    if attempt == rcon_password {
        IngameRconOutcome::LoggedIn {
            password: attempt.to_string(),
        }
    } else {
        IngameRconOutcome::BadPassword {
            password: attempt.to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Dispatch subset stateless + handle_rcon
// ---------------------------------------------------------------------------

/// Dispatch subset perintah konsol yang tidak butuh state server
/// (fallback crate net). Nama perintah dicocokkan case-insensitive
/// (dispatcher asli: `strlower` + `strcasecmp`).
///
/// Terimplementasi di sini: `echo` (sisa baris apa adanya —
/// `strtok(NULL, "")`), `players`, `kick`/`ban` (format saja; efek
/// samping caller), `cmdlist`, usage `exec` tanpa argumen
/// (`loadfs`/`unloadfs`/`reloadfs` tanpa argumen senyap —
/// TERAMATI W7-5a). Perintah stateful lain (`varlist`, `gravity`,
/// `weather`, `say`, `password`, `exec <file>`, …) dan perintah
/// tak dikenal mengembalikan kosong — dispatcher penuhnya adalah
/// `samp-server::console::dispatch_console_command`.
pub fn dispatch_rcon_command(command: &str, players: &[RconPlayer]) -> Vec<String> {
    let Some((name, rest)) = strtok_space(command) else {
        return Vec::new();
    };
    match name.to_ascii_lowercase().as_str() {
        // echo: sisa baris apa adanya sesudah token (strtok(NULL, "")).
        "echo" => vec![rest.to_string()],
        "players" => players_lines(players),
        "kick" => match kick_target(rest, players) {
            Some(p) => vec![kick_ban_line(p, false)],
            None => Vec::new(),
        },
        "ban" => match ban_target(rest, players) {
            Some(p) => vec![kick_ban_line(p, true)],
            None => Vec::new(),
        },
        "cmdlist" => cmdlist_lines(),
        "exec" => {
            if strtok_space(rest).is_none() {
                exec_usage_lines()
            } else {
                Vec::new()
            }
        }
        // loadfs/unloadfs/reloadfs tanpa argumen: senyap (TERAMATI
        // W7-5a — handler hanya berjalan bila strtok(NULL,"") ada).
        "loadfs" | "unloadfs" | "reloadfs" => Vec::new(),
        _ => Vec::new(),
    }
}

/// Hasil `handle_rcon`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RconOutcome {
    /// Datagram balasan yang harus dikirim (satu per baris pesan).
    pub replies: Vec<Vec<u8>>,
    /// Baris log yang harus dicatat bila password salah
    /// (`BAD RCON ATTEMPT BY: <ip>`, R-14). `None` bila tidak ada.
    pub bad_attempt: Option<String>,
}

impl RconOutcome {
    /// Tanpa balasan, tanpa log (frame tidak valid).
    pub fn none() -> Self {
        Self {
            replies: Vec::new(),
            bad_attempt: None,
        }
    }
}

/// Tangani satu paket RCON (opcode `x`, sudah lolos gate query + flood).
///
/// - Frame tidak valid (R-05/R-06) → tanpa respons.
/// - Password salah → 1 datagram `Invalid RCON password.` + baris log
///   `BAD RCON ATTEMPT BY: <ip>` (R-02/R-03/R-14), TANPA ban.
/// - Password benar → jalankan perintah via [`dispatch_rcon_command`];
///   tiap baris balasan = 1 datagram (R-01).
///
/// Gate `rcon` aktif/mati adalah tanggung jawab caller.
pub fn handle_rcon(
    packet: &[u8],
    src_ip: Ipv4Addr,
    server_password: &str,
    players: &[RconPlayer],
) -> RconOutcome {
    let Some(frame) = parse_rcon_frame(packet) else {
        return RconOutcome::none();
    };
    if !check_rcon_password(&frame, server_password) {
        return RconOutcome {
            replies: vec![build_rcon_reply(&frame.header, INVALID_PASSWORD_MSG)],
            bad_attempt: Some(logfmt::bad_rcon_attempt(logfmt::NO_PREFIX, &src_ip.to_string())),
        };
    }
    let lines = dispatch_rcon_command(&frame.command, players);
    let replies = lines
        .iter()
        .map(|l| build_rcon_reply(&frame.header, l))
        .collect();
    RconOutcome {
        replies,
        bad_attempt: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn header_x() -> [u8; 11] {
        let mut h = [0u8; 11];
        h.copy_from_slice(&unhex("53414D507F000001611E78"));
        h
    }

    fn rcon_packet(password: &str, command: &str) -> Vec<u8> {
        let mut p = header_x().to_vec();
        p.extend_from_slice(&(password.len() as u16).to_le_bytes());
        p.extend_from_slice(password.as_bytes());
        p.extend_from_slice(&(command.len() as u16).to_le_bytes());
        p.extend_from_slice(command.as_bytes());
        p
    }

    fn players() -> Vec<RconPlayer> {
        vec![RconPlayer {
            id: 0,
            name: "Farhan".to_string(),
            ping: 45,
            ip: Ipv4Addr::new(1, 2, 3, 4),
        }]
    }

    #[test]
    fn rcon_frame_r01_valid_echo() {
        // R-01 (TERAMATI): request header('x') + pass + cmd;
        // response = 11-byte request prefix + u16 msgLen + msg.
        let packet = rcon_packet("changeme", "echo hello");
        let frame = parse_rcon_frame(&packet).expect("parse R-01");
        assert_eq!(frame.header, header_x());
        assert_eq!(frame.password, b"changeme");
        assert_eq!(frame.command, "echo hello");
        assert!(check_rcon_password(&frame, "changeme"));
        let outcome = handle_rcon(&packet, Ipv4Addr::new(1, 2, 3, 4), "changeme", &[]);
        assert_eq!(outcome.bad_attempt, None);
        assert_eq!(outcome.replies.len(), 1);
        assert_eq!(
            outcome.replies[0],
            unhex("53414D507F000001611E78050068656C6C6F")
        );
    }

    #[test]
    fn rcon_frame_r02_wrong_password() {
        // R-02 (TERAMATI): password salah → "Invalid RCON password." (22 byte)
        // + log BAD RCON ATTEMPT BY.
        let packet = rcon_packet("salah", "echo hello");
        let outcome = handle_rcon(&packet, Ipv4Addr::new(1, 2, 3, 4), "changeme", &[]);
        assert_eq!(outcome.replies.len(), 1);
        assert_eq!(
            outcome.replies[0],
            unhex("53414D507F000001611E781600496E76616C69642052434F4E2070617373776F72642E")
        );
        assert_eq!(
            outcome.bad_attempt.as_deref(),
            Some("BAD RCON ATTEMPT BY: 1.2.3.4")
        );
    }

    #[test]
    fn rcon_frame_r03_passlen_mismatch_same_message() {
        // R-03 (TERAMATI): passLen (3) ≠ panjang password server (8) →
        // pesan yang sama seperti R-02 (msgLen 22; byte 0x17 di
        // vectors.jsonl adalah typo — lihat vectors.md R-03).
        let packet = rcon_packet("cha", "echo hello");
        let outcome = handle_rcon(&packet, Ipv4Addr::new(1, 2, 3, 4), "changeme", &[]);
        assert_eq!(outcome.replies.len(), 1);
        assert_eq!(
            outcome.replies[0],
            unhex("53414D507F000001611E781600496E76616C69642052434F4E2070617373776F72642E")
        );
        assert_eq!(outcome.replies[0][11..13], [0x16, 0x00]);
        assert_eq!(INVALID_PASSWORD_MSG.len(), 22);
    }

    #[test]
    fn rcon_frame_r05_truncated_no_response() {
        // R-05 (TERAMATI): paket RCON terpotong (< 13 byte) → tanpa respons.
        let packet = unhex("53414D507F000001611E78");
        assert_eq!(parse_rcon_frame(&packet), None);
        let outcome = handle_rcon(&packet, Ipv4Addr::new(1, 2, 3, 4), "changeme", &[]);
        assert_eq!(outcome, RconOutcome::none());
        let mut p2 = header_x().to_vec();
        p2.extend_from_slice(&[0x08, 0x00]);
        assert_eq!(parse_rcon_frame(&p2), None);
    }

    #[test]
    fn rcon_frame_r06_cmdlen_mismatch_no_response() {
        // R-06 (TERAMATI): cmdLen ≠ sisa byte → tanpa respons.
        let mut packet = rcon_packet("changeme", "echo hello");
        packet[21] = 0xE7;
        packet[22] = 0x03;
        assert_eq!(parse_rcon_frame(&packet), None);
        let outcome = handle_rcon(&packet, Ipv4Addr::new(1, 2, 3, 4), "changeme", &[]);
        assert_eq!(outcome, RconOutcome::none());
        let mut packet2 = rcon_packet("changeme", "echo hello");
        packet2[21] = 0x02;
        packet2[22] = 0x00;
        assert_eq!(parse_rcon_frame(&packet2), None);
    }

    #[test]
    fn rcon_command_table_has_20_entries_no_openmp_only() {
        assert_eq!(RCON_COMMANDS.len(), 20);
        for cmd in ["echo", "exec", "cmdlist", "varlist", "exit", "kick", "ban", "gmx", "changemode", "say", "reloadbans", "reloadlog", "players", "banip", "unbanip", "gravity", "weather", "loadfs", "unloadfs", "reloadfs"] {
            assert!(RCON_COMMANDS.contains(&cmd), "perintah {cmd} hilang");
        }
        for cmd in ["password", "sleep", "dynticks", "tickrate", "worldtime"] {
            assert!(
                !RCON_COMMANDS.contains(&cmd),
                "perintah open.mp-only {cmd} tidak boleh ada"
            );
        }
    }

    #[test]
    fn cmdlist_header_plus_names() {
        let lines = cmdlist_lines();
        // Urutan penuh persis tabel command.data 037/03DL.
        let expected: Vec<String> = std::iter::once("Console Commands:".to_string())
            .chain(
                [
                    "echo", "exec", "cmdlist", "varlist", "exit", "kick", "ban", "gmx",
                    "changemode", "say", "reloadbans", "reloadlog", "players", "banip",
                    "unbanip", "gravity", "weather", "loadfs", "unloadfs", "reloadfs",
                ]
                .iter()
                .map(|c| format!("  {c}")),
            )
            .chain(std::iter::once(String::new()))
            .collect();
        assert_eq!(lines, expected);
        assert_eq!(lines[0], "Console Commands:");
        assert_eq!(lines.len(), 22); // header + 20 nama + baris kosong
        assert_eq!(lines[1], "  echo");
        assert_eq!(lines[20], "  reloadfs");
        assert_eq!(lines[21], "");
        assert_eq!(dispatch_rcon_command("cmdlist", &[]), lines);
        assert_eq!(dispatch_rcon_command("CMDLIST", &[]), lines);
    }

    #[test]
    fn rcon_players_header_always() {
        // W7-5a TERAMATI (handler 0x809f140): server kosong → tanpa
        // baris (header hanya bila jumlah pemain ≠ 0). Test Fase 4b
        // "header saja" diganti bukti decompile ini.
        assert_eq!(dispatch_rcon_command("players", &[]), Vec::<String>::new());
        assert_eq!(
            dispatch_rcon_command("players", &players()),
            vec!["ID\tName\tPing\tIP".to_string(), "0\tFarhan\t45\t1.2.3.4".to_string()]
        );
        let packet = rcon_packet("changeme", "players");
        let outcome = handle_rcon(&packet, Ipv4Addr::new(9, 9, 9, 9), "changeme", &players());
        assert_eq!(outcome.replies.len(), 2);
        assert_eq!(
            outcome.replies[0],
            build_rcon_reply(&header_x(), "ID\tName\tPing\tIP")
        );
    }

    #[test]
    fn rcon_echo_rest_verbatim() {
        // R-09: `echo abc 123` → `abc 123`; sisa baris apa adanya
        // (strtok(NULL, "") — spasi ganda sesudah token dipertahankan).
        assert_eq!(
            dispatch_rcon_command("echo abc 123", &[]),
            vec!["abc 123".to_string()]
        );
        assert_eq!(
            dispatch_rcon_command("ECHO Hello", &[]),
            vec!["Hello".to_string()]
        );
        assert_eq!(
            dispatch_rcon_command("echo  hi", &[]),
            vec![" hi".to_string()]
        );
        assert_eq!(dispatch_rcon_command("echo", &[]), vec!["".to_string()]);
    }

    #[test]
    fn rcon_kick_ban_format_no_space_after_hash() {
        // String binary: `%s <#%d - %s> has been kicked.` (menggantikan
        // format lama `<# %d`).
        assert_eq!(
            dispatch_rcon_command("kick 0", &players()),
            vec!["Farhan <#0 - 1.2.3.4> has been kicked.".to_string()]
        );
        assert_eq!(
            dispatch_rcon_command("ban 0", &players()),
            vec!["Farhan <#0 - 1.2.3.4> has been banned.".to_string()]
        );
        // W7-5a TERAMATI (handler 0x809ecb0): atoi penuh C —
        // "Farhan"/"abc" → 0 → menendang pemain 0 (kuirk asli);
        // 65536 & 0xffff = 0; -1 → 0xffff ≥ 1000 → tidak.
        assert_eq!(
            dispatch_rcon_command("kick Farhan", &players()),
            vec!["Farhan <#0 - 1.2.3.4> has been kicked.".to_string()]
        );
        assert_eq!(dispatch_rcon_command("kick 9", &players()), Vec::<String>::new());
        assert_eq!(
            dispatch_rcon_command("kick abc", &players()),
            vec!["Farhan <#0 - 1.2.3.4> has been kicked.".to_string()]
        );
        assert_eq!(
            dispatch_rcon_command("kick 65536", &players()),
            vec!["Farhan <#0 - 1.2.3.4> has been kicked.".to_string()]
        );
        assert_eq!(dispatch_rcon_command("kick", &players()), Vec::<String>::new());
        assert_eq!(dispatch_rcon_command("kick -1", &players()), Vec::<String>::new());
    }

    #[test]
    fn password_reply_matrix() {
        assert_eq!(password_reply("", None), ("No password is set.".to_string(), None));
        assert_eq!(
            password_reply("rahasia", None),
            ("Password is rahasia".to_string(), None)
        );
        assert_eq!(
            password_reply("", Some("baru123")),
            ("Password changed to baru123".to_string(), Some("baru123".to_string()))
        );
        assert_eq!(
            password_reply("rahasia", Some("0")),
            ("Password cleared".to_string(), Some(String::new()))
        );
        assert_eq!(
            password_reply("rahasia", Some("0123")),
            ("Password cleared".to_string(), Some(String::new()))
        );
    }

    #[test]
    fn exec_and_filterscript_helpers() {
        assert_eq!(exec_cfg_filename("server"), "server.cfg");
        assert_eq!(exec_cfg_filename("server.cfg"), "server.cfg.cfg");
        assert_eq!(exec_usage_lines(), vec!["Usage:", "  exec <filename>"]);
        assert_eq!(exec_unable_line("foo.cfg"), "Unable to exec file 'foo.cfg'.");
        assert_eq!(dispatch_rcon_command("exec", &[]), exec_usage_lines());
        // W7-5a TERAMATI: loadfs/unloadfs/reloadfs/changemode tanpa
        // argumen senyap (usage-line INFERENSI Fase 4b dihapus).
        assert_eq!(dispatch_rcon_command("loadfs", &[]), Vec::<String>::new());
        assert_eq!(dispatch_rcon_command("unloadfs", &[]), Vec::<String>::new());
        assert_eq!(dispatch_rcon_command("reloadfs", &[]), Vec::<String>::new());
        assert_eq!(
            reloadlog_lines(),
            vec![
                "".to_string(),
                "----------".to_string(),
                "Reloaded log file: \"server_log.txt\".".to_string(),
                "----------".to_string()
            ]
        );
        // reloadbans: 5 baris LoadBans bila samp.ban ada, senyap
        // bila tidak (string "Banlist reloded." tidak ada di binary).
        assert_eq!(reloadbans_lines(false), Vec::<String>::new());
        assert_eq!(
            reloadbans_lines(true),
            vec![
                "".to_string(),
                "Ban list".to_string(),
                "--------".to_string(),
                " Loaded: samp.ban".to_string(),
                "".to_string()
            ]
        );
        assert_eq!(banip_line("1.2.3.4"), "IP 1.2.3.4 has been banned.");
        assert_eq!(say_broadcast_line("Halo"), "* Admin: Halo");
        // Truncasi %.230s handler say.
        let long = "x".repeat(300);
        assert_eq!(say_broadcast_line(&long).len(), "* Admin: ".len() + 230);
        assert_eq!(SAY_COLOR_RGBA, 0x2587CEAA);
    }

    #[test]
    fn unknown_command_line_binary_format() {
        assert_eq!(
            unknown_command_line("nonsense"),
            "Unknown command or variable:\n  nonsense"
        );
        // Token melewati strlower buggy: 'N'→'.'.
        assert_eq!(
            unknown_command_line("Nonsense"),
            "Unknown command or variable:\n  .onsense"
        );
    }

    #[test]
    fn ingame_rcon_login_matrix() {
        // Belum login: hanya `login <pw>` diproses.
        assert_eq!(handle_ingame_rcon(false, "rahasia", "kick 1"), IngameRconOutcome::Ignored);
        assert_eq!(handle_ingame_rcon(false, "rahasia", "login"), IngameRconOutcome::Ignored);
        assert_eq!(handle_ingame_rcon(false, "rahasia", ""), IngameRconOutcome::Ignored);
        assert_eq!(
            handle_ingame_rcon(false, "rahasia", "login rahasia"),
            IngameRconOutcome::LoggedIn { password: "rahasia".to_string() }
        );
        assert_eq!(
            handle_ingame_rcon(false, "rahasia", "LOGIN rahasia"),
            IngameRconOutcome::LoggedIn { password: "rahasia".to_string() }
        );
        assert_eq!(
            handle_ingame_rcon(false, "rahasia", "login salah"),
            IngameRconOutcome::BadPassword { password: "salah".to_string() }
        );
        // Password server kosong: token apa pun gagal (strcmp vs "").
        assert_eq!(
            handle_ingame_rcon(false, "", "login x"),
            IngameRconOutcome::BadPassword { password: "x".to_string() }
        );
        // Sudah login: kosong → forgot; selain itu command.
        assert_eq!(handle_ingame_rcon(true, "rahasia", ""), IngameRconOutcome::ForgotCommand);
        assert_eq!(
            handle_ingame_rcon(true, "rahasia", "kick 1"),
            IngameRconOutcome::Command("kick 1".to_string())
        );
        assert_eq!(
            handle_ingame_rcon(true, "rahasia", "login rahasia"),
            IngameRconOutcome::Command("login rahasia".to_string())
        );
        assert_eq!(RCON_LOGIN_SUCCESS_MSG, "SERVER: You are logged in as admin.");
        assert_eq!(
            RCON_LOGIN_BAD_PASSWORD_MSG,
            "SERVER: Bad admin password. Repeated attempts will get you banned."
        );
        assert_eq!(RCON_FORGOT_COMMAND_MSG, "You forgot the RCON command!");
    }

    #[test]
    fn rcon_stateful_commands_need_console_dispatcher() {
        // Subset stateless: perintah stateful → kosong di sini
        // (dispatcher penuh di samp-server::console).
        for cmd in [
            "exec foo",
            "varlist",
            "exit",
            "gmx",
            "changemode grandlarc",
            "say Halo semua",
            "reloadbans",
            "reloadlog",
            "banip 1.2.3.4",
            "unbanip 1.2.3.4",
            "gravity 0.008",
            "weather 10",
            "loadfs base",
            "unloadfs base",
            "reloadfs base",
            "password",
            "nonsense 1 2 3",
        ] {
            assert_eq!(
                dispatch_rcon_command(cmd, &players()),
                Vec::<String>::new(),
                "perintah stateful {cmd} harus kosong di subset stateless"
            );
        }
    }

    #[test]
    fn w7_c_atoi_atof_and_ban_ip_validation() {
        // atoi C penuh (W7-5a): tanpa digit → 0; prefix digit menang.
        assert_eq!(c_atoi("abc"), 0);
        assert_eq!(c_atoi("  -12x"), -12);
        assert_eq!(c_atoi("+7"), 7);
        assert_eq!(c_atoi(""), 0);
        assert_eq!(c_atoi("65536"), 65536);
        // atof: prefix float; tanpa digit → 0.0.
        assert_eq!(c_atof("0.008"), 0.008);
        assert_eq!(c_atof("abc"), 0.0);
        assert_eq!(c_atof("-1.5e2x"), -150.0);
        assert_eq!(c_atof(".5"), 0.5);
        // Validasi IP banip (0x809ee90): 4 bagian atoi 0..255.
        assert!(valid_ban_ip("1.2.3.4"));
        assert!(valid_ban_ip("1.2.3.*"));
        assert!(valid_ban_ip("1.2.3.abc")); // atoi=0 lolos (kuirk)
        assert!(!valid_ban_ip("256.1.1.1"));
        assert!(!valid_ban_ip("1..2.3"));
        assert!(!valid_ban_ip("1.2.3"));
        assert!(!valid_ban_ip("1.2.3.4.5"));
        assert!(!valid_ban_ip("-1.2.3.4"));
        assert!(!valid_ban_ip(""));
    }

    #[test]
    fn rcon_reply_builder_format() {
        let reply = build_rcon_reply(&header_x(), "hello");
        assert_eq!(reply, unhex("53414D507F000001611E78050068656C6C6F"));
        let empty = build_rcon_reply(&header_x(), "");
        assert_eq!(empty.len(), 13);
        assert_eq!(empty[11..13], [0x00, 0x00]);
    }
}
