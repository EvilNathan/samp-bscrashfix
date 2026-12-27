//! Query UDP + flood gate — `re/phase2/query-rcon.md` §3.
//!
//! Header 11 byte (`BASE_QUERY_SIZE = 11`, TERAMATI): `SAMP` + IPv4 server
//! (4 byte, network order) + port (2 byte, LE) + opcode (1 byte, offset 10).
//! Semua integer multi-byte dalam paket query/RCON adalah little-endian.
//!
//! Flood gate (`0x80d3040`, TERAMATI): throttle **GLOBAL** 24 ms + quirk
//! IP-sama-tidak-pernah-di-throttle — direplikasi apa adanya, BUKAN
//! "rate limit per IP" yang intuitif.
//!
//! Catatan gate: `handle_query` di sini TIDAK menerapkan gate config
//! `query` dan TIDAK menerapkan flood gate — keduanya tanggung jawab
//! caller (urutan §3.5: config `query` → flood gate → log → switch).
//! `handle_query` hanya memvalidasi bentuk paket + membangun balasan.

use std::net::Ipv4Addr;

/// Magic header query: `SAMP` = `0x504d4153` (LE: byte `53 41 4D 50`).
pub const QUERY_MAGIC: &[u8; 4] = b"SAMP";
/// Panjang header query: 11 byte.
pub const QUERY_HEADER_LEN: usize = 11;
/// Panjang paket ping `p`: 11 header + 4 byte cookie.
pub const QUERY_PING_LEN: usize = 15;
/// Batas pemain respons `c`/`d`: count > 100 → tanpa reply (Q-06).
/// Batas 0x64 TERAMATI di decompile 037; verifikasi 03DL + probe D-05
/// masih terbuka.
pub const QUERY_MAX_PLAYERS: usize = 100;
/// Ambang flood gate: 24 ms (TERAMATI, `0x80d3040`).
pub const FLOOD_THRESHOLD_MS: u32 = 24;

/// Bangun header query 11 byte: `SAMP` + IPv4 + port LE + opcode.
pub fn build_query_header(ip: Ipv4Addr, port: u16, opcode: u8) -> [u8; 11] {
    let mut h = [0u8; 11];
    h[0..4].copy_from_slice(QUERY_MAGIC);
    h[4..8].copy_from_slice(&ip.octets());
    h[8..10].copy_from_slice(&port.to_le_bytes());
    h[10] = opcode;
    h
}

/// Data untuk respons info `i`.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryInfo {
    /// passworded u8 (config `password` tidak kosong).
    pub passworded: bool,
    /// playerCount u16 — menghitung semua pemain termasuk NPC (Q-03/Q-16).
    pub player_count: u16,
    /// maxplayers dari config (sebelum dikurangi NPC).
    pub max_players: u16,
    /// npcCount — dikurangi dari max_players di field info (Q-03/Q-16).
    pub npc_count: u16,
    /// hostname (dari cfg).
    pub hostname: String,
    /// gamemode — INPUT EKSPLISIT ke builder. JANGAN hardcode `"Unknown"`
    /// sebagai default SA-MP (itu default open.mp; nilai SA-MP asli saat
    /// `gamemodetext` tidak ada di cfg adalah INFERENSI, Q-02).
    /// Kosong bila tidak ada di cfg.
    pub gamemode: String,
    /// language — INPUT EKSPLISIT ke builder. JANGAN hardcode `"EN"`
    /// sebagai default SA-MP (default open.mp; SA-MP asli INFERENSI, Q-02).
    /// Kosong bila tidak ada di cfg.
    pub language: String,
}

/// Satu pemain untuk respons `c`/`d`. Slot NPC (`is_npc == true`) dilewati
/// builder `c`/`d` (TERAMATI, world-sync.md §6) tetapi TETAP dihitung
/// `player_count` opcode `i` (Q-16 — count datang dari `QueryInfo`,
/// bukan dari panjang daftar ini).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryPlayer {
    /// playerID u8 (hanya dipakai opcode `d`).
    pub id: u8,
    /// Nama pemain.
    pub name: String,
    /// Score i32.
    pub score: i32,
    /// Ping i32 (hanya dipakai opcode `d`).
    pub ping: i32,
    /// `true` bila slot ini NPC — dilewati respons `c`/`d`.
    pub is_npc: bool,
}

/// Nilai satu rule opcode `r` — render per tipe (§3.2, helper `0x809f550`):
/// 0=float `"%f"`, 1=int `"%d"`, 2=byte/bool `"%d"`, 3=string.
#[derive(Debug, Clone, PartialEq)]
pub enum RuleValue {
    /// Tipe 0 — render `"%f"` (C: 6 desimal).
    Float(f32),
    /// Tipe 1 — render `"%d"`.
    Int(i32),
    /// Tipe 2 — render `"%d"`.
    Byte(u8),
    /// Tipe 3 — string langsung.
    Text(String),
}

impl RuleValue {
    /// Render nilai rule menjadi string seperti helper `0x809f550`.
    pub fn render(&self) -> String {
        match self {
            // C "%f" = 6 angka desimal.
            RuleValue::Float(v) => format!("{v:.6}"),
            RuleValue::Int(v) => format!("{v}"),
            RuleValue::Byte(v) => format!("{v}"),
            RuleValue::Text(v) => v.clone(),
        }
    }
}

/// Batas potong (clamp) panjang string respons info `i`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoClamps {
    /// Clamp hostname.
    pub hostname: usize,
    /// Clamp gamemode.
    pub gamemode: usize,
    /// Clamp language.
    pub language: usize,
}

/// Clamp SA-MP asli (TERAMATI, decompile `0x80d348d`): 50/30/30.
/// Dipakai default oleh [`handle_query`].
pub const SAMP_INFO_CLAMPS: InfoClamps = InfoClamps {
    hostname: 50,
    gamemode: 30,
    language: 30,
};

/// Clamp open.mp (TERAMATI open.mp): 63/39/39 — konstanta ALTERNATIF
/// untuk test Q-12. JANGAN dipakai sebagai default SA-MP.
pub const OPENMP_INFO_CLAMPS: InfoClamps = InfoClamps {
    hostname: 63,
    gamemode: 39,
    language: 39,
};

/// Konteks query (state server yang dibaca builder).
#[derive(Debug, Clone, PartialEq)]
pub struct QueryContext<'a> {
    /// Data info `i`.
    pub info: &'a QueryInfo,
    /// Daftar pemain non-NPC untuk `c`/`d`.
    pub players: &'a [QueryPlayer],
    /// Daftar rule untuk `r` (nama, nilai). Builder mengurutkan alfabetis.
    pub rules: &'a [(String, RuleValue)],
}

/// Hasil `handle_query`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryAction {
    /// Balasan yang harus dikirim kembali (byte balasan).
    Reply(Vec<u8>),
    /// Paket RCON (opcode `x`) — SERAHKAN ke modul [`crate::rcon`]
    /// (`handle_rcon`), BUKAN tanpa balasan diam-diam.
    Rcon,
    /// Tanpa balasan (opcode tak dikenal, ukuran salah, count > 100,
    /// opcode `o` open.mp-only, bukan paket query).
    NoReply,
}

/// Bangun respons info `i` (Q-02/Q-03/Q-12/Q-16):
/// header, lalu passworded u8, playerCount u16, maxPlayers u16
/// (= maxplayers − npcCount, saturating), hostnameLen u32 + hostname,
/// gamemodeLen u32 + gamemode, languageLen u32 + language.
/// Panjang string di-clamp sesuai `clamps` (SA-MP 50/30/30 default).
pub fn build_info_reply(header: &[u8; 11], info: &QueryInfo, clamps: &InfoClamps) -> Vec<u8> {
    let hostname = truncate_str(&info.hostname, clamps.hostname);
    let gamemode = truncate_str(&info.gamemode, clamps.gamemode);
    let language = truncate_str(&info.language, clamps.language);
    let mut out = Vec::with_capacity(28 + hostname.len() + gamemode.len() + language.len());
    out.extend_from_slice(header);
    out.push(u8::from(info.passworded));
    out.extend_from_slice(&info.player_count.to_le_bytes());
    out.extend_from_slice(&info.max_players.saturating_sub(info.npc_count).to_le_bytes());
    out.extend_from_slice(&(hostname.len() as u32).to_le_bytes());
    out.extend_from_slice(hostname.as_bytes());
    out.extend_from_slice(&(gamemode.len() as u32).to_le_bytes());
    out.extend_from_slice(gamemode.as_bytes());
    out.extend_from_slice(&(language.len() as u32).to_le_bytes());
    out.extend_from_slice(language.as_bytes());
    out
}

/// Potong string ke `max` byte (batas byte, bukan karakter — nama SA-MP
/// adalah ASCII; pemotongan di tengah karakter UTF-8 dihindari dengan
/// memotong di batas karakter terakhir yang utuh).
fn truncate_str(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Bangun respons players `c` (Q-04/Q-05/Q-06):
/// header + count u16 + per pemain `[len u8][nama][score i32 LE]`.
/// `None` bila count > 100 (Q-06 — tanpa reply).
pub fn build_players_reply(header: &[u8; 11], players: &[QueryPlayer]) -> Option<Vec<u8>> {
    // Slot NPC dilewati (TERAMATI, world-sync.md §6); gate >100
    // diterapkan pada daftar yang benar-benar dikirim (pilihan ini
    // BELUM TERBUKTI dari binary — D-05).
    let players: Vec<&QueryPlayer> = players.iter().filter(|p| !p.is_npc).collect();
    if players.len() > QUERY_MAX_PLAYERS {
        return None;
    }
    let mut out = Vec::with_capacity(13 + players.len() * 29);
    out.extend_from_slice(header);
    out.extend_from_slice(&(players.len() as u16).to_le_bytes());
    for p in players {
        let name = truncate_str(&p.name, u8::MAX as usize);
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&p.score.to_le_bytes());
    }
    Some(out)
}

/// Bangun respons detailed players `d` (§3.2):
/// header + count u16 + per pemain `[id u8][len u8][nama][score i32][ping i32]`.
/// `None` bila count > 100 — INFERENSI (batas >100 TERAMATI untuk `c`;
/// untuk `d` decompile tidak mengutip cek yang sama; builder yang sama
/// dipakai kedua opcode di open.mp).
pub fn build_detailed_players_reply(header: &[u8; 11], players: &[QueryPlayer]) -> Option<Vec<u8>> {
    // Slot NPC dilewati (TERAMATI, world-sync.md §6); gate >100 pada
    // daftar yang dikirim (BELUM TERBUKTI — D-05).
    let players: Vec<&QueryPlayer> = players.iter().filter(|p| !p.is_npc).collect();
    if players.len() > QUERY_MAX_PLAYERS {
        return None;
    }
    let mut out = Vec::with_capacity(13 + players.len() * 33);
    out.extend_from_slice(header);
    out.extend_from_slice(&(players.len() as u16).to_le_bytes());
    for p in players {
        let name = truncate_str(&p.name, u8::MAX as usize);
        out.push(p.id);
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&p.score.to_le_bytes());
        out.extend_from_slice(&p.ping.to_le_bytes());
    }
    Some(out)
}

/// Bangun respons rules `r` (Q-07/Q-15):
/// header + count u16 + per rule `[len u8][nama][len u8][nilai]`.
/// Urutan rule diurutkan alfabetis (wadah `std::map`).
/// Daftar rule persis server asli BELUM TERBUKTI (D-03) — builder hanya
/// merender rule yang diberikan caller.
pub fn build_rules_reply(header: &[u8; 11], rules: &[(String, RuleValue)]) -> Vec<u8> {
    let mut sorted: Vec<&(String, RuleValue)> = rules.iter().collect();
    sorted.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut out = Vec::with_capacity(13 + sorted.len() * 31);
    out.extend_from_slice(header);
    out.extend_from_slice(&(sorted.len() as u16).to_le_bytes());
    for (name, value) in sorted {
        let name = truncate_str(name, u8::MAX as usize);
        let rendered = value.render();
        let rendered = truncate_str(&rendered, u8::MAX as usize);
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.push(rendered.len() as u8);
        out.extend_from_slice(rendered.as_bytes());
    }
    out
}

/// Tangani satu paket query UDP (byte-in → [`QueryAction`]).
///
/// Urutan gate (§3.1): len < 5 atau magic != `SAMP` → bukan query
/// (caller meneruskan paket ke antrean RakNet via `0x8073280` — INFERENSI);
/// len < 11 → tanpa reply; opcode = byte 10.
/// - `p`: panjang harus == 15, echo verbatim (Q-01/Q-10).
/// - `i`/`c`/`d`/`r`: panjang harus tepat 11 byte (Q-11).
///   **Catatan:** untuk SA-MP asli, penolakan paket >11 byte belum
///   dipisahkan dari decompile handler (TERAMATI dari open.mp; Q-11
///   open.mp) — jangan dikunci sebelum Fase 4.
/// - `x`: [`QueryAction::Rcon`] — serahkan ke modul rcon.
/// - `o` dan opcode lain: tanpa reply (Q-09; `o` open.mp-only, D-01).
pub fn handle_query(packet: &[u8], ctx: &QueryContext<'_>) -> QueryAction {
    if packet.len() < 5 || &packet[0..4] != QUERY_MAGIC {
        return QueryAction::NoReply;
    }
    if packet.len() < QUERY_HEADER_LEN {
        return QueryAction::NoReply;
    }
    let opcode = packet[10];
    let mut header = [0u8; 11];
    header.copy_from_slice(&packet[..11]);
    match opcode {
        b'p' => {
            if packet.len() == QUERY_PING_LEN {
                QueryAction::Reply(packet.to_vec())
            } else {
                QueryAction::NoReply
            }
        }
        b'i' | b'c' | b'd' | b'r' => {
            if packet.len() != QUERY_HEADER_LEN {
                return QueryAction::NoReply;
            }
            match opcode {
                b'i' => QueryAction::Reply(build_info_reply(&header, ctx.info, &SAMP_INFO_CLAMPS)),
                b'c' => match build_players_reply(&header, ctx.players) {
                    Some(r) => QueryAction::Reply(r),
                    None => QueryAction::NoReply,
                },
                b'd' => match build_detailed_players_reply(&header, ctx.players) {
                    Some(r) => QueryAction::Reply(r),
                    None => QueryAction::NoReply,
                },
                _ => QueryAction::Reply(build_rules_reply(&header, ctx.rules)),
            }
        }
        b'x' => QueryAction::Rcon,
        _ => QueryAction::NoReply,
    }
}

// ---------------------------------------------------------------------------
// Flood gate — 0x80d3040 (TERAMATI)
// ---------------------------------------------------------------------------

/// Flood gate query — state global `(last_time_ms, last_ip)`
/// (`[0x81cb5ec]`, `[0x81cb5e8]`). `last_time_ms` diinisialisasi 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FloodGate {
    /// ms terakhir query diizinkan (`RakNet::GetTime`, ms sejak call pertama).
    pub last_time_ms: u32,
    /// IP pengirim query terakhir yang diizinkan.
    pub last_ip: Ipv4Addr,
}

impl FloodGate {
    /// State awal: `last_time_ms = 0` (cabang first-allow).
    pub fn new() -> Self {
        Self {
            last_time_ms: 0,
            last_ip: Ipv4Addr::new(0, 0, 0, 0),
        }
    }

    /// Keputusan gate (`0x80d3040`, TERAMATI):
    /// - `last_time == 0` → ALLOW + update.
    /// - `last_ip == ip` → ALLOW **tanpa update** (quirk: IP yang sama
    ///   dengan query terakhir TIDAK pernah di-throttle).
    /// - `now − last_time > 24` → ALLOW + update.
    /// - selain itu → BLOCK.
    ///
    /// `now − last_time` memakai `wrapping_sub` (aritmetika u32 ms
    /// `GetTime()`; wrap-around setelah ~49 hari — perilaku wrap
    /// BELUM TERBUKTI, dicatat sebagai asumsi).
    pub fn allow(&mut self, now_ms: u32, ip: Ipv4Addr) -> bool {
        if self.last_time_ms == 0 {
            self.last_time_ms = now_ms;
            self.last_ip = ip;
            return true;
        }
        if self.last_ip == ip {
            return true;
        }
        if now_ms.wrapping_sub(self.last_time_ms) > FLOOD_THRESHOLD_MS {
            self.last_time_ms = now_ms;
            self.last_ip = ip;
            return true;
        }
        false
    }
}

impl Default for FloodGate {
    fn default() -> Self {
        Self::new()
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

    fn header(opcode: u8) -> [u8; 11] {
        build_query_header(Ipv4Addr::new(127, 0, 0, 1), 7777, opcode)
    }

    fn empty_ctx<'a>(
        info: &'a QueryInfo,
        players: &'a [QueryPlayer],
        rules: &'a [(String, RuleValue)],
    ) -> QueryContext<'a> {
        QueryContext {
            info,
            players,
            rules,
        }
    }

    #[test]
    fn query_ping_q01_echo_verbatim() {
        // Q-01 (TERAMATI): 15 byte, IDENTIK dengan input.
        let packet = unhex("53414D507F000001611E7011223344");
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: String::new(),
            gamemode: String::new(),
            language: String::new(),
        };
        let ctx = empty_ctx(&info, &[], &[]);
        assert_eq!(
            handle_query(&packet, &ctx),
            QueryAction::Reply(packet.clone())
        );
    }

    #[test]
    fn query_ping_q10_wrong_size_no_reply() {
        // Q-10 (TERAMATI): 13 byte (cookie terpotong) → tanpa respons.
        let packet = unhex("53414D507F000001611E70");
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: String::new(),
            gamemode: String::new(),
            language: String::new(),
        };
        let ctx = empty_ctx(&info, &[], &[]);
        assert_eq!(handle_query(&packet, &ctx), QueryAction::NoReply);
        // 16 byte juga ditolak.
        let mut long = packet.clone();
        long.extend_from_slice(&[0x00, 0x00, 0x00]);
        assert_eq!(handle_query(&long, &ctx), QueryAction::NoReply);
    }

    #[test]
    fn query_info_q02_empty_server() {
        // Q-02 (TERAMATI): 53 byte. gamemode "Unknown" / language "EN"
        // adalah INPUT EKSPLISIT ke builder (bukan default) — nilai SA-MP
        // asli kedua field itu INFERENSI (lihat vectors.md Q-02).
        let expected = unhex("53414D507F000001611E6900000032001000000053412D4D5020302E332053657276657207000000556E6B6E6F776E02000000454E");
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: "SA-MP 0.3 Server".to_string(),
            gamemode: "Unknown".to_string(),
            language: "EN".to_string(),
        };
        assert_eq!(
            build_info_reply(&header(b'i'), &info, &SAMP_INFO_CLAMPS),
            expected
        );
        let packet = unhex("53414D507F000001611E69");
        let ctx = empty_ctx(&info, &[], &[]);
        assert_eq!(
            handle_query(&packet, &ctx),
            QueryAction::Reply(expected)
        );
    }

    #[test]
    fn query_info_q03_passworded_with_players_and_bots() {
        // Q-03/Q-16 (TERAMATI): passworded=1, players=3, maxPlayers-bots=49.
        let expected = unhex("53414D507F000001611E6901030031001000000053412D4D5020302E332053657276657207000000556E6B6E6F776E02000000454E");
        let info = QueryInfo {
            passworded: true,
            player_count: 3,
            max_players: 50,
            npc_count: 1,
            hostname: "SA-MP 0.3 Server".to_string(),
            gamemode: "Unknown".to_string(),
            language: "EN".to_string(),
        };
        assert_eq!(
            build_info_reply(&header(b'i'), &info, &SAMP_INFO_CLAMPS),
            expected
        );
    }

    #[test]
    fn query_info_q12_both_clamp_sets() {
        // Q-12: uji KEDUA set clamp — SA-MP 50/30/30 (default) dan
        // open.mp 63/39/39 (alternatif).
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: "H".repeat(100),
            gamemode: "G".repeat(50),
            language: "L".repeat(50),
        };
        let samp = build_info_reply(&header(b'i'), &info, &SAMP_INFO_CLAMPS);
        // hostnameLen=50, gamemodeLen=30, languageLen=30.
        assert_eq!(u32::from_le_bytes(samp[16..20].try_into().unwrap()), 50);
        assert_eq!(u32::from_le_bytes(samp[70..74].try_into().unwrap()), 30);
        assert_eq!(u32::from_le_bytes(samp[104..108].try_into().unwrap()), 30);
        assert_eq!(samp.len(), 11 + 1 + 2 + 2 + 4 + 50 + 4 + 30 + 4 + 30);
        let omp = build_info_reply(&header(b'i'), &info, &OPENMP_INFO_CLAMPS);
        assert_eq!(u32::from_le_bytes(omp[16..20].try_into().unwrap()), 63);
        assert_eq!(u32::from_le_bytes(omp[83..87].try_into().unwrap()), 39);
        assert_eq!(u32::from_le_bytes(omp[126..130].try_into().unwrap()), 39);
        assert_eq!(omp.len(), 11 + 1 + 2 + 2 + 4 + 63 + 4 + 39 + 4 + 39);
    }

    #[test]
    fn query_players_q04_empty() {
        // Q-04 (TERAMATI): header 11 + count u16 0 = 13 byte.
        // ERRATA VEKTOR Fase 1: `vectors.jsonl` Q-04 menulis 14 byte
        // (`...63630000`, ada `63 'c'` ekstra sesudah header). Byte itu
        // SALAH: binary `0x80d385c` memakai `malloc(count*29+13)` —
        // 13 = header 11 + count u16 — dan `protocol-report.md` §3.2
        // menegaskan "header 11 + count u16" tanpa opcode kedua.
        // Protokol query publik SA-MP juga: count langsung sesudah header.
        // Test ini memakai byte yang benar; vectors.jsonl perlu dikoreksi
        // (Fase 4 / keputusan parent).
        let expected = unhex("53414D507F000001611E630000");
        assert_eq!(
            build_players_reply(&header(b'c'), &[]),
            Some(expected.clone())
        );
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: String::new(),
            gamemode: String::new(),
            language: String::new(),
        };
        let packet = unhex("53414D507F000001611E63");
        let ctx = empty_ctx(&info, &[], &[]);
        assert_eq!(
            handle_query(&packet, &ctx),
            QueryAction::Reply(expected)
        );
    }

    #[test]
    fn query_players_q05_two_players() {
        // Q-05 (TERAMATI): per pemain [len u8][nama][score i32 LE].
        // ERRATA VEKTOR Fase 1 (2 tempat, sama seperti Q-04): `vectors.jsonl`
        // menulis `63` ekstra sesudah header DAN len `05` untuk "Farhan"
        // (6 huruf). Keduanya SALAH: `0x80d385c` → header 11 + count u16,
        // dan nameLen = strlen (`query.cpp`: `playerName.length()`).
        // Byte benar: header + `02 00` + `06 "Farhan" 0A000000` +
        // `05 "Bagas" FBFFFFFF` (34 byte).
        let expected = unhex("53414D507F000001611E6302000646617268616E0A000000054261676173FBFFFFFF");
        let players = [
            QueryPlayer {
                id: 0,
                name: "Farhan".to_string(),
                score: 10,
                ping: 45,
                is_npc: false,
            },
            QueryPlayer {
                id: 1,
                name: "Bagas".to_string(),
                score: -5,
                ping: 60,
                is_npc: false,
            },
        ];
        assert_eq!(
            build_players_reply(&header(b'c'), &players),
            Some(expected)
        );
    }

    #[test]
    fn query_players_q06_over_100_no_reply() {
        // Q-06 (TERAMATI open.mp; SA-MP asli D-05): count > 100 → None.
        let players = vec![
            QueryPlayer {
                id: 0,
                name: "P".to_string(),
                score: 0,
                ping: 0,
                is_npc: false,
            };
            101
        ];
        assert_eq!(build_players_reply(&header(b'c'), &players), None);
        assert_eq!(build_detailed_players_reply(&header(b'd'), &players), None);
        let hundred = vec![
            QueryPlayer {
                id: 0,
                name: "P".to_string(),
                score: 0,
                ping: 0,
                is_npc: false,
            };
            100
        ];
        assert!(build_players_reply(&header(b'c'), &hundred).is_some());
    }

    #[test]
    fn query_detailed_players_format() {
        // 'd' (§3.2, `0x80d36a1`): [id u8][len u8][nama][score i32][ping i32].
        // nameLen = strlen: "Farhan" → 6 (bukan 5 — pola yang sama dengan
        // errata Q-05; lihat komentar di test Q-05).
        let players = [QueryPlayer {
            id: 0,
            name: "Farhan".to_string(),
            score: 10,
            ping: 45,
            is_npc: false,
        }];
        let reply = build_detailed_players_reply(&header(b'd'), &players).unwrap();
        assert_eq!(
            reply,
            unhex("53414D507F000001611E640100000646617268616E0A0000002D000000")
        );
    }

    #[test]
    fn query_rules_q07_sorted_alphabetically() {
        // Q-07/Q-15 (TERAMATI open.mp; daftar rule SA-MP asli D-03):
        // 8 rule, urut alfabetis.
        // ERRATA VEKTOR Fase 1 (2 byte panjang nilai): `vectors.jsonl`
        // menulis len `0C` untuk "0.3.7, 0.3.DL" (13 karakter) dan len `0A`
        // untuk "omp 1.0.0.0" (11 karakter). Keduanya SALAH: helper binary
        // `0x809f550` menulis `[valueLen u8][value]` dengan valueLen =
        // strlen hasil render (`query.cpp`: `rule.second.first.length()`).
        // Byte benar memakai `0D` dan `0B` (153 byte total).
        let rules = [
            ("allowed_clients".to_string(), RuleValue::Text("0.3.7, 0.3.DL".to_string())),
            ("artwork".to_string(), RuleValue::Text("No".to_string())),
            ("lagcomp".to_string(), RuleValue::Text("On".to_string())),
            ("mapname".to_string(), RuleValue::Text("San Andreas".to_string())),
            ("version".to_string(), RuleValue::Text("omp 1.0.0.0".to_string())),
            ("weather".to_string(), RuleValue::Text("10".to_string())),
            ("weburl".to_string(), RuleValue::Text("www.sa-mp.com".to_string())),
            ("worldtime".to_string(), RuleValue::Text("12:00".to_string())),
        ];
        let expected = unhex("53414D507F000001611E7208000F616C6C6F7765645F636C69656E74730D302E332E372C20302E332E444C07617274776F726B024E6F076C6167636F6D70024F6E076D61706E616D650B53616E20416E64726561730776657273696F6E0B6F6D7020312E302E302E3007776561746865720231300677656275726C0D7777772E73612D6D702E636F6D09776F726C6474696D650531323A3030");
        assert_eq!(build_rules_reply(&header(b'r'), &rules), expected);
        // Input tidak urut → builder tetap mengurutkan.
        let mut shuffled = rules.to_vec();
        shuffled.reverse();
        assert_eq!(build_rules_reply(&header(b'r'), &shuffled), expected);
    }

    #[test]
    fn query_rule_value_rendering() {
        // Tipe 0=float "%f" (6 desimal), 1=int, 2=byte/bool, 3=string.
        assert_eq!(RuleValue::Float(10.0).render(), "10.000000");
        assert_eq!(RuleValue::Float(0.008).render(), "0.008000");
        assert_eq!(RuleValue::Int(-5).render(), "-5");
        assert_eq!(RuleValue::Byte(1).render(), "1");
        assert_eq!(RuleValue::Text("On".to_string()).render(), "On");
    }

    #[test]
    fn query_unknown_opcode_q09_no_reply() {
        // Q-09 (TERAMATI): opcode 'z' → tanpa respons.
        let packet = unhex("53414D507F000001611E7A");
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: String::new(),
            gamemode: String::new(),
            language: String::new(),
        };
        let ctx = empty_ctx(&info, &[], &[]);
        assert_eq!(handle_query(&packet, &ctx), QueryAction::NoReply);
        // 'o' open.mp-only (D-01) → tanpa respons di SA-MP asli.
        let mut o_packet = packet.clone();
        o_packet[10] = b'o';
        assert_eq!(handle_query(&o_packet, &ctx), QueryAction::NoReply);
    }

    #[test]
    fn query_info_trailing_bytes_q11_no_reply() {
        // Q-11 (TERAMATI open.mp; SA-MP asli: penolakan >11 belum
        // dipisahkan dari decompile): 'i' + 1 byte tambahan → tanpa respons.
        let packet = unhex("53414D507F000001611E6900");
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: String::new(),
            gamemode: String::new(),
            language: String::new(),
        };
        let ctx = empty_ctx(&info, &[], &[]);
        assert_eq!(handle_query(&packet, &ctx), QueryAction::NoReply);
    }

    #[test]
    fn query_x_returns_rcon_marker_not_silent_none() {
        // Opcode 'x' → penanda Rcon (bukan NoReply diam-diam).
        let packet = unhex("53414D507F000001611E78");
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: String::new(),
            gamemode: String::new(),
            language: String::new(),
        };
        let ctx = empty_ctx(&info, &[], &[]);
        assert_eq!(handle_query(&packet, &ctx), QueryAction::Rcon);
    }

    #[test]
    fn query_not_a_query_packet() {
        // Magic salah / terlalu pendek → bukan query (caller forward ke RakNet).
        let info = QueryInfo {
            passworded: false,
            player_count: 0,
            max_players: 50,
            npc_count: 0,
            hostname: String::new(),
            gamemode: String::new(),
            language: String::new(),
        };
        let ctx = empty_ctx(&info, &[], &[]);
        assert_eq!(
            handle_query(&[0x00, 0x01, 0x02, 0x03, 0x04], &ctx),
            QueryAction::NoReply
        );
        assert_eq!(handle_query(&[0x53, 0x41], &ctx), QueryAction::NoReply);
        assert_eq!(handle_query(&[], &ctx), QueryAction::NoReply);
    }

    #[test]
    fn flood_gate_four_branches() {
        // Cabang 1: first (last_time == 0) → allow + update.
        let mut gate = FloodGate::new();
        let ip_a = Ipv4Addr::new(1, 2, 3, 4);
        let ip_b = Ipv4Addr::new(5, 6, 7, 8);
        assert!(gate.allow(1000, ip_a));
        assert_eq!(gate.last_time_ms, 1000);
        assert_eq!(gate.last_ip, ip_a);
        // Cabang 2: IP sama → ALLOW tanpa update (quirk).
        assert!(gate.allow(1001, ip_a));
        assert_eq!(gate.last_time_ms, 1000);
        // Cabang 3: IP beda, <= 24 ms → BLOCK.
        assert!(!gate.allow(1024, ip_b));
        assert!(!gate.allow(1010, ip_b));
        assert_eq!(gate.last_time_ms, 1000);
        // Cabang 4: IP beda, > 24 ms → allow + update.
        assert!(gate.allow(1025, ip_b));
        assert_eq!(gate.last_time_ms, 1025);
        assert_eq!(gate.last_ip, ip_b);
    }

    #[test]
    fn flood_gate_wrapping_sub_assumption() {
        // Wrap ~49 hari: last=0xFFFFFFF0, now=0x0000000A → selisih
        // wrapping = 26 > 24 → allow (perilaku wrap BELUM TERBUKTI).
        let mut gate = FloodGate {
            last_time_ms: 0xFFFF_FFF0,
            last_ip: Ipv4Addr::new(1, 2, 3, 4),
        };
        assert!(gate.allow(0x0000_000A, Ipv4Addr::new(5, 6, 7, 8)));
    }
}
