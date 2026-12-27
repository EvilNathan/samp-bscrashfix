//! Loader `server.cfg` — model **console-variable + `exec server`**
//! (Fase 4a worker4, TERAMATI dari decompile `main`/`exec`/dispatcher
//! kedua binary; menggantikan parser open.mp Fase 2/3 yang kini terbukti
//! salah).
//!
//! Alur asli (worker4 §1.1): `main` mendaftarkan semua console variable,
//! lalu memanggil dispatcher dengan `"exec server"`. Handler `exec`
//! membuka `server.cfg`, membaca per baris (`fgets 0x400`), memotong
//! komentar `//`/`#`, lalu hanya meneruskan baris yang token pertamanya
//! adalah console variable terdaftar ke dispatcher. Konsekuensi yang
//! direplikasi persis di sini:
//!
//! - Kunci tak dikenal, baris `echo ...`, baris berawalan spasi, dan
//!   baris pemisah tab dilewati **diam-diam** (tanpa warning/error).
//! - Baris dengan `/` sebagai karakter kedua dilewati utuh (quirk).
//! - Nilai numeric memakai `atoi`/`atof` diam-diam (sampah akhir
//!   diabaikan, non-angka → 0); bool = `atoi(...) > 0`.
//! - String: token pertama + sisa baris (rtrim spasi/tab), maks 1022 char.
//! - Baris berisi kunci saja mencetak nilai kini gaya dispatcher
//!   (`%s = %d  (int%s)` dst.) ke log — dikumpulkan di
//!   [`ServerConfig::exec_log`].
//! - Bug `strlower` asli ditiru: `A`–`Z` dikurangi `0x20` (bukan
//!   ditambah), sehingga kunci huruf besar/campuran gagal cocok.
//! - Default `port` = **8192**; `sleep`/`chatlogging` int; `timestamp`
//!   default 1; `logtimeformat` default `"[%H:%M:%S]"`.
//! - D-14: `rcon_password == "changeme"` sesudah exec = **fatal**
//!   (server tidak start). [`parse_server_cfg`] sendiri tidak gagal —
//!   caller wajib memanggil [`validate_startup`] /
//!   [`parse_server_cfg_checked`] dan menghentikan start bila error.
//!   (Titik exit ada di `Server::new`/`main.rs` crate 5 — integrasi
//!   parent; lihat laporan Fase 4c-A.)
//! - D-13: file cfg hilang → log `Unable to exec file 'server.cfg'.`
//!   lalu D-14 fatal (default tetap `changeme`). Lihat
//!   [`exec_cfg_text`] dengan `None`.
//!
//! Sesudah exec, `main` menyetel flag read-only pada sejumlah variable
//! dan membuat variable rule `lagcomp`/`version` (+ `artwork` di 03DL);
//! Init membuat `worldtime`. Itu dimodelkan oleh
//! [`ConsoleVars::finalize_after_exec`], yang dipanggil
//! [`parse_server_cfg`] di akhir — sesudah itu set ke variable read-only
//! hanya mencetak nilai kini (perilaku dispatcher asli).
//!
//! Target default registry adalah **03DL** (superset: `mtu`,
//! `useartwork`, `artpath`; `cookielogging` default 0). Registry 037
//! tersedia lewat [`ConsoleVars::new_037`].

use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Tipe + nilai console variable
// ---------------------------------------------------------------------------

/// Tipe console variable — kode numerik asli: 0=float, 1=int, 2=bool,
/// 3=string (TERAMATI, worker4 §1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarType {
    /// 0 — float (`atof`).
    Float,
    /// 1 — int (`atoi`).
    Int,
    /// 2 — bool/byte (`atoi(...) > 0`).
    Bool,
    /// 3 — string.
    Str,
}

impl VarType {
    /// Kode tipe asli (0–3).
    pub fn code(self) -> u8 {
        match self {
            VarType::Float => 0,
            VarType::Int => 1,
            VarType::Bool => 2,
            VarType::Str => 3,
        }
    }

    /// Nama tipe untuk format varlist (`(int)`, `(float)`, …).
    pub fn name(self) -> &'static str {
        match self {
            VarType::Float => "float",
            VarType::Int => "int",
            VarType::Bool => "bool",
            VarType::Str => "string",
        }
    }
}

/// Nilai satu console variable. String memakai `Option`: `None` = storage
/// NULL asli (`bind`/`password`/`language` default NULL). Rendering
/// mengikuti respons asli Fase 4d: NULL tampil sebagai `""`.
#[derive(Debug, Clone, PartialEq)]
pub enum VarValue {
    /// Float.
    Float(f32),
    /// Int.
    Int(i32),
    /// Bool.
    Bool(bool),
    /// String; `None` = NULL.
    Str(Option<String>),
}

impl VarValue {
    /// Tipe nilai ini.
    pub fn var_type(&self) -> VarType {
        match self {
            VarValue::Float(_) => VarType::Float,
            VarValue::Int(_) => VarType::Int,
            VarValue::Bool(_) => VarType::Bool,
            VarValue::Str(_) => VarType::Str,
        }
    }

    /// Render nilai seperti varlist/dispatcher asli: int `%d`, float
    /// `%f` (6 desimal), bool `%d`, string `"%s"`. NULL dirender
    /// `""` (Fase 4d R2: respons asli `bind = ""`, bukan `(null)`).
    pub fn render(&self) -> String {
        match self {
            VarValue::Float(v) => format!("{v:.6}"),
            VarValue::Int(v) => format!("{v}"),
            VarValue::Bool(v) => format!("{}", u8::from(*v)),
            VarValue::Str(Some(s)) => format!("\"{s}\""),
            VarValue::Str(None) => "\"\"".to_string(),
        }
    }

    /// Render untuk rule query (tipe string langsung; numeric `%d`/`%f`).
    pub fn render_rule(&self) -> String {
        match self {
            VarValue::Float(v) => format!("{v:.6}"),
            VarValue::Int(v) => format!("{v}"),
            VarValue::Bool(v) => format!("{}", u8::from(*v)),
            VarValue::Str(Some(s)) => s.clone(),
            VarValue::Str(None) => String::new(),
        }
    }
}

/// Flag console variable (TERAMATI): bit0 debug-only, bit1 read-only,
/// bit2 rule/query-visible.
pub const VAR_FLAG_DEBUG: u8 = 1;
/// Flag read-only.
pub const VAR_FLAG_READ_ONLY: u8 = 2;
/// Flag rule (terlihat di query `r`).
pub const VAR_FLAG_RULE: u8 = 4;

/// Satu console variable terdaftar.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsoleVar {
    /// Nama (tersimpan sesudah `strlower` registrasi — semua nama asli
    /// huruf kecil).
    pub name: String,
    /// Tipe.
    pub ty: VarType,
    /// Nilai kini.
    pub value: VarValue,
    /// Flags (debug/read-only/rule).
    pub flags: u8,
}

impl ConsoleVar {
    /// Baris varlist asli (`0x80a7f20`): `  {name}\t{sep}= {nilai}  ({tipe})`
    /// diikuti suffix ` (read-only)` / ` (debug)` / ` (rule)`; `sep`
    /// adalah tab tambahan bila nama ≤ 5 char (penyelarasan kolom asli).
    pub fn varlist_line(&self) -> String {
        let sep = if self.name.len() <= 5 { "\t" } else { "" };
        let mut line = format!(
            "  {}\t{}= {}  ({})",
            self.name,
            sep,
            self.value.render(),
            self.ty.name()
        );
        if self.flags & VAR_FLAG_READ_ONLY != 0 {
            line.push_str(" (read-only)");
        }
        if self.flags & VAR_FLAG_DEBUG != 0 {
            line.push_str(" (debug)");
        }
        if self.flags & VAR_FLAG_RULE != 0 {
            line.push_str(" (rule)");
        }
        line
    }

    /// Baris cetak dispatcher untuk query satu variable
    /// (`%s = %d  (int%s)` dst.; `%s` terakhir = `, read-only` bila
    /// read-only, selain itu kosong).
    pub fn print_line(&self) -> String {
        let ro = if self.flags & VAR_FLAG_READ_ONLY != 0 {
            ", read-only"
        } else {
            ""
        };
        format!("{} = {}  ({}{})", self.name, self.value.render(), self.ty.name(), ro)
    }
}

// ---------------------------------------------------------------------------
// Helper C: strlower bug, atoi, atof
// ---------------------------------------------------------------------------

/// `strlower` asli yang **buggy** (TERAMATI kedua binary): byte `A`–`Z`
/// dikurangi `0x20` (mis. `A`→`!`, `P`→`0`), byte lain tidak berubah.
/// Akibatnya lookup variable hanya menerima kunci huruf kecil persis.
pub fn buggy_strlower(s: &str) -> String {
    let bytes: Vec<u8> = s
        .bytes()
        .map(|b| if b.is_ascii_uppercase() { b - 0x20 } else { b })
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `atoi` C: lewati whitespace depan, tanda opsional, digit prefix;
/// tanpa digit → 0. Overflow: glibc `atoi` = `(int)strtol` (saturasi
/// `long` lalu potong ke `int`) — direplikasi dengan akumulasi `i64`
/// saturasi + cast `as i32`.
pub fn c_atoi(s: &str) -> i32 {
    c_atoi_opt(s).unwrap_or(0)
}

/// Seperti [`c_atoi`] tetapi `None` bila tidak ada digit sama sekali
/// (untuk handler `sscanf`-style seperti `weather`).
pub fn c_atoi_opt(s: &str) -> Option<i32> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut neg = false;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        neg = bytes[i] == b'-';
        i += 1;
    }
    let start = i;
    let mut v: i64 = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        v = v.saturating_mul(10).saturating_add(i64::from(bytes[i] - b'0'));
        i += 1;
    }
    if i == start {
        return None;
    }
    let signed = if neg { v.saturating_neg() } else { v };
    Some(signed as i32)
}

/// `atof` C (via `strtod`): prefix float terpanjang yang valid; tanpa
/// konversi → 0.0. Hasil disimpan sebagai `f32` seperti dispatcher
/// (`(float)atof(...)`).
pub fn c_atof(s: &str) -> f32 {
    c_atof_opt(s).unwrap_or(0.0)
}

/// Seperti [`c_atof`] tetapi `None` bila tidak ada prefix float valid
/// (untuk handler `sscanf("%f")`-style seperti `gravity`).
pub fn c_atof_opt(s: &str) -> Option<f32> {
    let trimmed = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
    // strtod menerima "inf"/"nan" (case-insensitive) — Rust parse juga.
    for len in (1..=trimmed.len()).rev() {
        if !trimmed.is_char_boundary(len) {
            continue;
        }
        if let Ok(v) = trimmed[..len].parse::<f64>() {
            return Some(v as f32);
        }
    }
    None
}

/// Tokenisasi `strtok(buf, " ")` pertama: lewati spasi depan (hanya
/// `' '`), token sampai spasi berikut. Mengembalikan `(token, rest)`
/// dengan `rest` = sisa sesudah **satu** spasi pemisah token (persis
/// posisi pointer internal `strtok` sesudah token; `strtok(NULL, "")`
/// berikutnya mengembalikan `rest` apa adanya). Token kosong → `None`.
pub fn strtok_space(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    let start = i;
    while i < bytes.len() && bytes[i] != b' ' {
        i += 1;
    }
    let token = &s[start..i];
    let rest = if i < bytes.len() { &s[i + 1..] } else { "" };
    Some((token, rest))
}

/// Nilai string dari sisa baris dispatcher: token pertama (`strtok " "`),
/// lalu bila ada sisa (`strtok(NULL, "")` non-kosong) satu spasi dan
/// sisa yang di-rtrim spasi/tab; truncate > `0x3ff` ke 1022 char.
/// Mengembalikan `None` bila tidak ada token nilai.
pub fn string_value_from_rest(rest: &str) -> Option<String> {
    let (token, remainder) = strtok_space(rest)?;
    let mut value = if remainder.is_empty() {
        token.to_string()
    } else {
        let trimmed = remainder.trim_end_matches([' ', '\t']);
        format!("{token} {trimmed}")
    };
    if value.len() > 0x3ff {
        let mut cut = 0x3fe;
        while !value.is_char_boundary(cut) {
            cut -= 1;
        }
        value.truncate(cut);
    }
    Some(value)
}

// ---------------------------------------------------------------------------
// Registry console variable
// ---------------------------------------------------------------------------

/// Hasil dispatch satu baris ke jalur variable (dispatcher asli sesudah
/// command tidak cocok).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VarDispatch {
    /// Baris mencetak nilai kini (tanpa token nilai, atau read-only).
    Printed(String),
    /// Set berhasil; callback variable (bila ada) adalah urusan caller.
    Set {
        /// Nama variable yang di-set.
        name: String,
    },
    /// Token pertama bukan variable terdaftar (token hasil `strlower`
    /// buggy — dipakai caller untuk `OnRconCommand` / pesan unknown).
    NotAVar {
        /// Token pertama sesudah `strlower` buggy.
        token: String,
    },
    /// Variable debug-only diakses tanpa debug mode.
    DebugBlocked(String),
    /// Baris kosong (dispatcher kembali diam-diam).
    Empty,
}

/// Registry console variable server (padanan `CConsole` + `std::map`
/// variable asli; iterasi alfabetis seperti map asli).
#[derive(Debug, Clone, PartialEq)]
pub struct ConsoleVars {
    vars: BTreeMap<String, ConsoleVar>,
    /// Target 03DL (registry superset + rule `artwork`).
    pub is_dl: bool,
}

/// Kunci slot gamemode `gamemode0..15`?
fn is_gamemode_slot_key(key: &str) -> bool {
    key.strip_prefix("gamemode")
        .is_some_and(|n| n.parse::<u32>().is_ok_and(|i| i < 16))
}

impl ConsoleVars {
    /// Registry kosong (untuk test/registrasi manual).
    pub fn empty(is_dl: bool) -> Self {
        Self {
            vars: BTreeMap::new(),
            is_dl,
        }
    }

    /// Registry default 0.3.7 (tabel worker4 §1.3).
    pub fn new_037() -> Self {
        let mut v = Self::empty(false);
        v.register_defaults(false);
        v
    }

    /// Registry default 0.3DL (tabel worker4 §1.3 + §1.4).
    pub fn new_03dl() -> Self {
        let mut v = Self::empty(true);
        v.register_defaults(true);
        v
    }

    fn register_defaults(&mut self, is_dl: bool) {
        // Numeric — (nama, tipe, default). Urutan registrasi mengikuti
        // `main` asli; penyimpanan map alfabetis.
        let numeric: &[(&str, VarType, VarValue)] = &[
            ("announce", VarType::Bool, VarValue::Bool(true)),
            ("maxplayers", VarType::Int, VarValue::Int(50)),
            ("port", VarType::Int, VarValue::Int(8192)),
            ("lanmode", VarType::Bool, VarValue::Bool(false)),
            ("query", VarType::Bool, VarValue::Bool(true)),
            ("rcon", VarType::Bool, VarValue::Bool(true)),
            ("logqueries", VarType::Bool, VarValue::Bool(false)),
            ("stream_rate", VarType::Int, VarValue::Int(1000)),
            ("stream_distance", VarType::Float, VarValue::Float(200.0)),
            ("sleep", VarType::Int, VarValue::Int(5)),
            ("maxnpc", VarType::Int, VarValue::Int(0)),
            ("onfoot_rate", VarType::Int, VarValue::Int(30)),
            ("incar_rate", VarType::Int, VarValue::Int(30)),
            ("weapon_rate", VarType::Int, VarValue::Int(30)),
            ("chatlogging", VarType::Int, VarValue::Int(1)),
            ("output", VarType::Bool, VarValue::Bool(false)),
            ("timestamp", VarType::Bool, VarValue::Bool(true)),
            ("messageholelimit", VarType::Int, VarValue::Int(3000)),
            ("messageslimit", VarType::Int, VarValue::Int(500)),
            ("ackslimit", VarType::Int, VarValue::Int(3000)),
            ("playertimeout", VarType::Int, VarValue::Int(10000)),
            ("minconnectiontime", VarType::Int, VarValue::Int(0)),
            ("myriad", VarType::Bool, VarValue::Bool(false)),
            ("lagcompmode", VarType::Int, VarValue::Int(1)),
            ("connseedtime", VarType::Int, VarValue::Int(300000)),
            ("db_logging", VarType::Int, VarValue::Int(0)),
            ("db_log_queries", VarType::Int, VarValue::Int(0)),
            ("conncookies", VarType::Int, VarValue::Int(1)),
            // 037: 1 (.data); 03DL: 0 (.bss) — TERAMATI worker4 §1.4.
            (
                "cookielogging",
                VarType::Int,
                VarValue::Int(if is_dl { 0 } else { 1 }),
            ),
        ];
        for (name, ty, value) in numeric {
            self.register(name, *ty, value.clone(), 0);
        }
        if is_dl {
            self.register("mtu", VarType::Int, VarValue::Int(576), 0);
            self.register("useartwork", VarType::Bool, VarValue::Bool(false), 0);
        }

        // String — (nama, default, flags awal).
        let strings: &[(&str, Option<&str>, u8)] = &[
            ("bind", None, 0),
            ("password", None, 0),
            ("hostname", Some("SA-MP Server"), 0),
            ("language", None, 0),
            ("mapname", Some("San Andreas"), VAR_FLAG_RULE),
            ("weburl", Some("www.sa-mp.com"), VAR_FLAG_RULE),
            ("rcon_password", Some("changeme"), 0),
            ("gravity", Some("0.008"), 0),
            ("weather", Some("10"), VAR_FLAG_RULE),
            ("gamemodetext", Some("Unknown"), 0),
            ("filterscripts", Some(""), 0),
            ("plugins", Some(""), 0),
            ("nosign", Some(""), 0),
            ("logtimeformat", Some("[%H:%M:%S]"), 0),
        ];
        for (name, value, flags) in strings {
            self.register(
                name,
                VarType::Str,
                VarValue::Str(value.map(str::to_string)),
                *flags,
            );
        }
        if is_dl {
            self.register("artpath", VarType::Str, VarValue::Str(Some("models".into())), 0);
        }
        for i in 0..16 {
            self.register(
                &format!("gamemode{i}"),
                VarType::Str,
                VarValue::Str(Some(String::new())),
                0,
            );
        }
    }

    /// Registrasi variable: nama diproses `strlower` buggy (maks 255
    /// char); duplikat diabaikan (asli melog `Unable to add console
    /// variable '%s'. Already exists.` — dikembalikan sebagai `false`).
    pub fn register(&mut self, name: &str, ty: VarType, value: VarValue, flags: u8) -> bool {
        let stored: String = buggy_strlower(name).chars().take(0xff).collect();
        if self.vars.contains_key(&stored) {
            return false;
        }
        self.vars.insert(
            stored.clone(),
            ConsoleVar {
                name: stored,
                ty,
                value,
                flags,
            },
        );
        true
    }

    /// Cari variable: token diproses `strlower` buggy lalu lookup eksak
    /// (kunci huruf besar gagal — bug asli ditiru).
    pub fn find(&self, token: &str) -> Option<&ConsoleVar> {
        self.vars.get(&buggy_strlower(token))
    }

    /// Cari variable mutable (lookup yang sama seperti [`Self::find`]).
    pub fn find_mut(&mut self, token: &str) -> Option<&mut ConsoleVar> {
        self.vars.get_mut(&buggy_strlower(token))
    }

    /// Apakah token adalah variable terdaftar (gate `exec`)?
    pub fn is_var(&self, token: &str) -> bool {
        self.find(token).is_some()
    }

    /// Semua variable, urut alfabetis (iterasi `std::map` asli).
    pub fn iter(&self) -> impl Iterator<Item = &ConsoleVar> {
        self.vars.values()
    }

    /// Jumlah variable terdaftar.
    pub fn len(&self) -> usize {
        self.vars.len()
    }

    /// Registry kosong?
    pub fn is_empty(&self) -> bool {
        self.vars.is_empty()
    }

    /// Getter int asli: 0 bila variable absen / tipe tidak cocok.
    pub fn get_int(&self, name: &str) -> i32 {
        match self.find(name) {
            Some(v) => match v.value {
                VarValue::Int(i) => i,
                _ => 0,
            },
            None => 0,
        }
    }

    /// Getter bool asli: `false` bila absen / tipe tidak cocok.
    pub fn get_bool(&self, name: &str) -> bool {
        match self.find(name) {
            Some(v) => match v.value {
                VarValue::Bool(b) => b,
                _ => false,
            },
            None => false,
        }
    }

    /// Getter float asli: 0.0 bila absen / tipe tidak cocok.
    pub fn get_float(&self, name: &str) -> f32 {
        match self.find(name) {
            Some(v) => match v.value {
                VarValue::Float(f) => f,
                _ => 0.0,
            },
            None => 0.0,
        }
    }

    /// Getter string asli: `None` bila absen / tipe tidak cocok / NULL.
    pub fn get_string(&self, name: &str) -> Option<&str> {
        match self.find(name) {
            Some(v) => match &v.value {
                VarValue::Str(Some(s)) => Some(s),
                _ => None,
            },
            None => None,
        }
    }

    /// Setter int asli: no-op (`false`) bila absen / tipe tidak cocok.
    /// Callback clamp diterapkan (maxplayers/stream_rate).
    pub fn set_int(&mut self, name: &str, value: i32) -> bool {
        let key = buggy_strlower(name);
        let Some(var) = self.vars.get_mut(&key) else {
            return false;
        };
        if var.ty != VarType::Int {
            return false;
        }
        var.value = VarValue::Int(apply_int_callback(&key, value));
        true
    }

    /// Setter bool asli: no-op bila absen / tipe tidak cocok.
    pub fn set_bool(&mut self, name: &str, value: bool) -> bool {
        let key = buggy_strlower(name);
        let Some(var) = self.vars.get_mut(&key) else {
            return false;
        };
        if var.ty != VarType::Bool {
            return false;
        }
        var.value = VarValue::Bool(value);
        true
    }

    /// Setter float asli: no-op bila absen / tipe tidak cocok.
    /// Callback clamp `stream_distance` diterapkan.
    pub fn set_float(&mut self, name: &str, value: f32) -> bool {
        let key = buggy_strlower(name);
        let Some(var) = self.vars.get_mut(&key) else {
            return false;
        };
        if var.ty != VarType::Float {
            return false;
        }
        var.value = VarValue::Float(apply_float_callback(&key, value));
        true
    }

    /// Setter string asli: no-op bila absen / tipe tidak cocok.
    /// `None` = set NULL.
    pub fn set_string(&mut self, name: &str, value: Option<String>) -> bool {
        let key = buggy_strlower(name);
        let Some(var) = self.vars.get_mut(&key) else {
            return false;
        };
        if var.ty != VarType::Str {
            return false;
        }
        let value = match value {
            Some(v) if is_gamemode_slot_key(&key) => {
                Some(v.split_whitespace().next().unwrap_or_default().to_string())
            }
            other => other,
        };
        var.value = VarValue::Str(value);
        true
    }

    /// `set_var_flags` asli: **SET** flags (bukan OR); no-op bila
    /// variable absen (karena itu `rcon_bind`/`rcon_port` tidak pernah
    /// tercipta).
    pub fn set_flags(&mut self, name: &str, flags: u8) {
        if let Some(var) = self.find_mut(name) {
            var.flags = flags;
        }
    }

    /// Baris-baris `varlist` asli: header + satu baris per variable
    /// (alfabetis) + baris kosong penutup (asli melog baris kosong
    /// sesudah iterasi — dipertahankan sebagai elemen `""` terakhir).
    pub fn varlist_lines(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.vars.len() + 2);
        out.push("Console Variables:".to_string());
        for var in self.vars.values() {
            out.push(var.varlist_line());
        }
        out.push(String::new());
        out
    }

    /// Cetak satu variable gaya dispatcher; `None` bila bukan variable.
    pub fn print_var(&self, token: &str) -> Option<String> {
        self.find(token).map(|v| v.print_line())
    }

    /// Dispatch satu baris ke jalur variable (dispatcher asli sesudah
    /// command tidak cocok). Input dipotong 255 byte seperti
    /// `strncpy(..., 0xff)` asli.
    pub fn execute_var_line(&mut self, line: &str) -> VarDispatch {
        let truncated = truncate_bytes(line, 0xff);
        let Some((token, rest)) = strtok_space(truncated) else {
            return VarDispatch::Empty;
        };
        let key = buggy_strlower(token);
        let Some(var) = self.vars.get(&key) else {
            return VarDispatch::NotAVar { token: key };
        };
        if var.flags & VAR_FLAG_DEBUG != 0 {
            return VarDispatch::DebugBlocked(format!(
                "Unable to access variable '{key}'. Debug mode required."
            ));
        }
        let read_only = var.flags & VAR_FLAG_READ_ONLY != 0;
        let ty = var.ty;
        let has_value = strtok_space(rest).is_some();
        if read_only || !has_value {
            // Read-only (dengan/tanpa nilai) dan query tanpa nilai sama-
            // sama mencetak nilai kini; read-only tidak di-set.
            return VarDispatch::Printed(var.print_line());
        }
        // Set per tipe (atoi/atof/bool/string semantics dispatcher).
        match ty {
            VarType::Int => {
                let (value_token, _) = strtok_space(rest).unwrap();
                let value = apply_int_callback(&key, c_atoi(value_token));
                self.vars.get_mut(&key).unwrap().value = VarValue::Int(value);
            }
            VarType::Float => {
                let (value_token, _) = strtok_space(rest).unwrap();
                let value = apply_float_callback(&key, c_atof(value_token));
                self.vars.get_mut(&key).unwrap().value = VarValue::Float(value);
            }
            VarType::Bool => {
                let (value_token, _) = strtok_space(rest).unwrap();
                let value = c_atoi(value_token) > 0;
                self.vars.get_mut(&key).unwrap().value = VarValue::Bool(value);
            }
            VarType::Str => {
                let mut value = string_value_from_rest(rest).unwrap_or_default();
                // Fase 4d R3: `gamemode0 grandlarc 1` — count rotasi
                // bukan bagian nilai var (varlist asli: nama saja).
                if is_gamemode_slot_key(&key) {
                    value = value.split_whitespace().next().unwrap_or_default().to_string();
                }
                self.vars.get_mut(&key).unwrap().value = VarValue::Str(Some(value));
            }
        }
        VarDispatch::Set { name: key }
    }

    /// Jalur `exec`: terapkan isi file cfg (gate token-pertama per
    /// baris). Mengembalikan baris cetak dispatcher yang dihasilkan
    /// (baris berisi kunci saja mencetak nilai kini).
    pub fn exec_text(&mut self, text: &str) -> Vec<String> {
        let mut printed = Vec::new();
        for chunk in fgets_chunks(text) {
            if let Some(line) = self.exec_line(chunk) {
                printed.push(line);
            }
        }
        printed
    }

    /// Satu baris `exec` (sudah per-chunk `fgets`): strip `\n`/`\r`,
    /// potong komentar, gate token pertama. `Some(line)` = baris cetak
    /// dispatcher; `None` = dilewati diam-diam / set berhasil.
    fn exec_line(&mut self, raw: &str) -> Option<String> {
        let mut line = raw;
        if let Some(stripped) = line.strip_suffix('\n') {
            line = stripped;
        }
        if let Some(stripped) = line.strip_suffix('\r') {
            line = stripped;
        }
        if line.is_empty() {
            return None;
        }
        // Potong komentar: scan pasangan sampai len-2; `//` atau `#`
        // memotong di posisinya (`#` di posisi terakhir tidak terdeteksi).
        let bytes = line.as_bytes();
        let mut cut = line.len();
        let mut i = 0;
        while i + 1 < bytes.len() {
            if (bytes[i] == b'/' && bytes[i + 1] == b'/') || bytes[i] == b'#' {
                cut = i;
                break;
            }
            i += 1;
        }
        let line = &line[..cut];
        if line.len() <= 2 {
            return None;
        }
        let bytes = line.as_bytes();
        if bytes[0] == b'/' || bytes[1] == b'/' {
            return None;
        }
        // Gate: token sampai spasi ' ' pertama (tab tidak mengakhiri).
        let token_end = bytes.iter().position(|&b| b == b' ').unwrap_or(bytes.len());
        let token = &line[..token_end];
        if !self.is_var(token) {
            return None;
        }
        match self.execute_var_line(line) {
            VarDispatch::Printed(line) => Some(line),
            VarDispatch::DebugBlocked(line) => Some(line),
            _ => None,
        }
    }

    /// Langkah `main` sesudah `exec server`: set flag read-only +
    /// buat variable rule `lagcomp`/`version` (+ `artwork` 03DL) +
    /// `worldtime` (dibuat Init; di sini dibuat sekalian sesudah exec
    /// agar baris cfg `worldtime` tetap dilewati gate).
    pub fn finalize_after_exec(&mut self) {
        for name in [
            "maxplayers",
            "bind",
            "port",
            "rcon_bind",
            "rcon_port",
            "filterscripts",
            "plugins",
            "nosign",
            "onfoot_rate",
            "incar_rate",
            "weapon_rate",
            "logtimeformat",
            "lagcompmode",
        ] {
            self.set_flags(name, VAR_FLAG_READ_ONLY);
        }
        if self.is_dl {
            for name in ["mtu", "useartwork", "artpath"] {
                self.set_flags(name, VAR_FLAG_READ_ONLY);
            }
        }
        let lagcomp = if self.get_int("lagcompmode") >= 1 { "On" } else { "Off" };
        self.register(
            "lagcomp",
            VarType::Str,
            VarValue::Str(Some(lagcomp.to_string())),
            VAR_FLAG_RULE | VAR_FLAG_READ_ONLY,
        );
        let version = if self.is_dl { "0.3.DL-R1" } else { "0.3.7-R2" };
        self.register(
            "version",
            VarType::Str,
            VarValue::Str(Some(version.to_string())),
            VAR_FLAG_RULE | VAR_FLAG_READ_ONLY,
        );
        if self.is_dl {
            let artwork = if self.get_bool("useartwork") { "Yes" } else { "No" };
            self.register(
                "artwork",
                VarType::Str,
                VarValue::Str(Some(artwork.to_string())),
                VAR_FLAG_RULE | VAR_FLAG_READ_ONLY,
            );
        }
        self.register(
            "worldtime",
            VarType::Str,
            VarValue::Str(Some("12:00".to_string())),
            VAR_FLAG_RULE,
        );
    }
}

/// Callback int asli: `maxplayers` clamp `<0→0, >1000→1000`;
/// `stream_rate` clamp 500–5000 (TERAMATI worker4).
fn apply_int_callback(name: &str, value: i32) -> i32 {
    match name {
        "maxplayers" => value.clamp(0, MAX_PLAYERS_CLAMP),
        "stream_rate" => value.clamp(500, 5000),
        _ => value,
    }
}

/// Callback float asli: `stream_distance` clamp 50.0–400.0 (TERAMATI).
fn apply_float_callback(name: &str, value: f32) -> f32 {
    match name {
        "stream_distance" => value.clamp(50.0, 400.0),
        _ => value,
    }
}

/// Potong string ke maks `max` byte di batas char (model `strncpy`).
fn truncate_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    &s[..cut]
}

/// Chunking `fgets(buf, 0x400)`: tiap chunk maks 1023 byte, berakhir
/// sesudah `\n` bila ada; baris fisik lebih panjang terpotong menjadi
/// beberapa chunk (perilaku `fgets` asli).
fn fgets_chunks(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let mut end = start;
        while end < bytes.len() && end - start < 1023 {
            end += 1;
            if bytes[end - 1] == b'\n' {
                break;
            }
        }
        // Jaga batas char UTF-8 pada potongan 1023 byte.
        let mut e = end;
        while e > start && !text.is_char_boundary(e) {
            e -= 1;
        }
        if e == start {
            e = end;
        }
        chunks.push(&text[start..e]);
        start = e;
    }
    chunks
}

/// Jalur `exec <token>` terhadap registry: `None` = file tidak ada
/// (log `Unable to exec file '<token>.cfg'.`); `Some(text)` = terapkan
/// gate per baris. Mengembalikan baris log/cetak yang dihasilkan.
pub fn exec_cfg_text(vars: &mut ConsoleVars, token: &str, text: Option<&str>) -> Vec<String> {
    match text {
        None => vec![format!("Unable to exec file '{token}.cfg'.")],
        Some(text) => vars.exec_text(text),
    }
}

// ---------------------------------------------------------------------------
// ServerConfig (tampilan typed dari ConsoleVars)
// ---------------------------------------------------------------------------

/// Nilai hasil tebak-tipe fallback parser open.mp lama (C-06).
///
/// **Legacy:** parser console-var Fase 4a tidak lagi menebak tipe —
/// kunci tak dikenal dilewati diam-diam. Tipe ini dipertahankan hanya
/// untuk kompatibilitas API (`lib.rs` me-re-export-nya).
#[derive(Debug, Clone, PartialEq)]
pub enum CfgValue {
    /// Bool (`true`/`false`, case-insensitive, eksak).
    Bool(bool),
    /// Int (stoi).
    Int(i32),
    /// Float (stof).
    Float(f32),
    /// String (selain itu).
    Str(String),
}

/// Konfigurasi jaringan (field typed dari console variable terkait).
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkConfig {
    /// `lanmode` — bool.
    pub use_lan_mode: bool,
    /// `port` — int, default **8192** (TERAMATI).
    pub port: i32,
    /// `onfoot_rate` — int, default 30.
    pub on_foot_sync_rate: i32,
    /// `incar_rate` — int, default 30.
    pub in_vehicle_sync_rate: i32,
    /// `weapon_rate` — int, default 30.
    pub aiming_sync_rate: i32,
    /// `stream_distance` — float, default 200.0 (callback clamp 50–400).
    pub stream_radius: f32,
    /// `stream_rate` — int, default 1000 (callback clamp 500–5000).
    pub stream_rate: i32,
    /// `playertimeout` — int ms, default 10000.
    pub player_timeout: i32,
    /// `connseedtime` — int ms, default 300000.
    pub cookie_reseed_time: i32,
    /// `mtu` — int, default 576 (03DL; 037 tidak terdaftar → 576).
    pub mtu: i32,
    /// `minconnectiontime` — int, default 0.
    pub min_connection_time: i32,
    /// `messageholelimit` — int, default 3000.
    pub message_hole_limit: i32,
    /// `messageslimit` — int, default 500.
    pub messages_limit: i32,
    /// `ackslimit` — int, default 3000.
    pub acks_limit: i32,
}

/// Konfigurasi RCON.
#[derive(Debug, Clone, PartialEq)]
pub struct RconConfig {
    /// `rcon_password` — string, default `"changeme"` (D-14 fatal bila
    /// tidak diganti — lihat [`validate_startup`]).
    pub password: String,
    /// `rcon` — bool, default 1 → `Some(true)`.
    pub enabled: Option<bool>,
}

/// Script PAWN dari `gamemode0..15` + `filterscripts`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PawnConfig {
    /// `gamemode0..15` non-kosong, urutan slot (rotasi gamemode).
    pub main_scripts: Vec<String>,
    /// `filterscripts` ter-split spasi (token kosong dilewati),
    /// nama polos tanpa prefix (path digabung saat load).
    pub side_scripts: Vec<String>,
}

/// Hasil parse `server.cfg`: tampilan typed yang disinkronkan dari
/// [`ConsoleVars`] (sumber kebenaran ada di `vars`).
#[derive(Debug, Clone, PartialEq)]
pub struct ServerConfig {
    /// `hostname` — string, default `"SA-MP Server"`.
    pub name: String,
    /// `password` — string mentah variable (NULL → `""`). Normalisasi
    /// callback (`'0'` → dihapus) terjadi di Init, bukan di parse.
    pub password: String,
    /// `weburl` — string, default `"www.sa-mp.com"`.
    pub website: String,
    /// `maxplayers` — int, default 50; callback clamp `<0→0, >1000→1000`
    /// (batas bawah 1 diterapkan lapisan dunia).
    pub max_players: i32,
    /// `maxnpc` — int.
    pub max_bots: i32,
    /// `announce` — bool, default 1 → `Some(true)`.
    pub announce: Option<bool>,
    /// `query` — bool, default 1 → `Some(true)`.
    pub enable_query: Option<bool>,
    /// `gamemodetext` — string, default `"Unknown"`.
    pub gamemode_text: String,
    /// `language` — string (NULL → `""`).
    pub language: String,
    /// `mapname` — string, default `"San Andreas"`.
    pub map_name: String,
    /// `bind` — string (NULL → `""`).
    pub bind: String,
    /// `weather` sebagai int (`atoi` dari variable string) untuk
    /// kompatibilitas lapisan dunia; sumber rule adalah
    /// [`Self::weather_text`]. Catatan: byte cuaca dunia asli di-init
    /// 1 dan tidak membaca variable ini (worker4) — deviasi
    /// terdokumentasi, lapisan dunia memakai nilai ini.
    pub weather: i32,
    /// `weather` — variable string persis (default `"10"`); sumber
    /// rule query `weather`.
    pub weather_text: String,
    /// Jam `worldtime` (default 12; variable dibuat Init `"12:00"`,
    /// baris cfg `worldtime` dilewati gate).
    pub world_time: i32,
    /// Gravity dunia awal 0.008 (Init menetapkan 0.008f; baris cfg
    /// `gravity` hanya mengisi variable string — TERAMATI worker4).
    pub gravity: f32,
    /// `gravity` — variable string persis (default `"0.008"`).
    pub gravity_text: String,
    /// `sleep` — int ms, default 5.
    pub sleep: i32,
    /// `sleep` sebagai f32 (kompatibilitas pemanggil lama).
    pub sleep_ms: f32,
    /// Kunci `network.*`.
    pub network: NetworkConfig,
    /// Kunci `rcon.*`.
    pub rcon: RconConfig,
    /// Kunci `pawn.*`.
    pub pawn: PawnConfig,
    /// `plugins` — ter-split spasi (token kosong dilewati).
    pub plugins: Vec<String>,
    /// `logqueries` — bool, default false.
    pub log_queries: bool,
    /// `timestamp` — bool, default **true**.
    pub use_timestamp: bool,
    /// `logtimeformat` — string, default `"[%H:%M:%S]"`.
    pub log_time_format: String,
    /// `output` — bool, default false (stdout hanya bila 1).
    pub output: bool,
    /// `chatlogging` — int, default 1.
    pub chatlogging: i32,
    /// `chatlogging != 0` (kompatibilitas).
    pub log_chat: bool,
    /// `chatlogging != 0` (kompatibilitas).
    pub log_deaths: bool,
    /// `lagcompmode` — int 0/1/2, default 1.
    pub lag_comp_mode: i32,
    /// `conncookies` — int, default 1.
    pub conn_cookies: i32,
    /// `cookielogging != 0` (default 03DL 0; 037 1).
    pub cookie_logging: bool,
    /// `db_logging != 0` (variable int).
    pub db_logging: bool,
    /// `db_log_queries != 0` (variable int).
    pub db_log_queries: bool,
    /// `myriad` — bool sebagai i32 (variable bool).
    pub myriad: i32,
    /// `useartwork` — bool, default false (03DL).
    pub use_artwork: bool,
    /// `artpath` — string, default `"models"` (03DL).
    pub art_path: String,
    /// Registry console variable sesudah exec + finalize (sumber
    /// kebenaran runtime untuk console/RCON/varlist/rules).
    pub vars: ConsoleVars,
    /// Target registry 03DL?
    pub is_dl: bool,
    /// Baris cetak dispatcher selama `exec` (baris kunci-saja di cfg
    /// mencetak nilai kini) — caller melog baris-baris ini.
    pub exec_log: Vec<String>,
    /// Legacy parser open.mp: selalu kosong (baris `echo` di cfg
    /// dilewati gate). Dipertahankan untuk kompatibilitas API.
    pub echo_log: Vec<String>,
    /// Legacy parser open.mp: selalu kosong (tidak ada error parse —
    /// `atoi`/`atof` diam-diam). Dipertahankan untuk kompatibilitas.
    pub error_log: Vec<String>,
    /// Legacy parser open.mp: selalu kosong (tidak ada warning
    /// unknown/obsolete). Dipertahankan untuk kompatibilitas.
    pub warning_log: Vec<String>,
    /// Legacy parser open.mp: selalu kosong (kunci tak dikenal
    /// dilewati diam-diam). Dipertahankan untuk kompatibilitas.
    pub unknown: Vec<(String, CfgValue)>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        let mut vars = ConsoleVars::new_03dl();
        vars.finalize_after_exec();
        Self::from_vars(vars, Vec::new())
    }
}

impl ServerConfig {
    /// Sinkronkan tampilan typed dari registry (sesudah exec/finalize).
    pub fn from_vars(vars: ConsoleVars, exec_log: Vec<String>) -> Self {
        let is_dl = vars.is_dl;
        let weather_text = vars.get_string("weather").unwrap_or("10").to_string();
        let gravity_text = vars.get_string("gravity").unwrap_or("0.008").to_string();
        let sleep = vars.get_int("sleep");
        let chatlogging = vars.get_int("chatlogging");
        let world_time = vars
            .get_string("worldtime")
            .map(c_atoi)
            .unwrap_or(12);
        let mut main_scripts = Vec::new();
        for i in 0..16 {
            if let Some(v) = vars.get_string(&format!("gamemode{i}")) {
                // Fase 4d R3: `gamemode0 grandlarc 1` — count rotasi
                // bukan bagian nama; varlist asli menampilkan nama saja.
                if let Some(name) = v.split_whitespace().next() {
                    main_scripts.push(name.to_string());
                }
            }
        }
        // Nama FS polos (tanpa prefix): load_filterscript menggabung
        // "filterscripts/{name}.amx" (sprintf asli 0x80a1110).
        // Fase 6: prefix di sini membuat path ganda
        // "filterscripts/filterscripts/..." — FS dari cfg tak termuat.
        let side_scripts = vars
            .get_string("filterscripts")
            .unwrap_or("")
            .split(' ')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let plugins = vars
            .get_string("plugins")
            .unwrap_or("")
            .split(' ')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        Self {
            name: vars.get_string("hostname").unwrap_or("").to_string(),
            password: vars.get_string("password").unwrap_or("").to_string(),
            website: vars.get_string("weburl").unwrap_or("").to_string(),
            max_players: vars.get_int("maxplayers"),
            max_bots: vars.get_int("maxnpc"),
            announce: Some(vars.get_bool("announce")),
            enable_query: Some(vars.get_bool("query")),
            gamemode_text: vars.get_string("gamemodetext").unwrap_or("").to_string(),
            language: vars.get_string("language").unwrap_or("").to_string(),
            map_name: vars.get_string("mapname").unwrap_or("").to_string(),
            bind: vars.get_string("bind").unwrap_or("").to_string(),
            weather: c_atoi(&weather_text),
            weather_text,
            world_time,
            gravity: 0.008,
            gravity_text,
            sleep,
            sleep_ms: sleep as f32,
            network: NetworkConfig {
                use_lan_mode: vars.get_bool("lanmode"),
                port: vars.get_int("port"),
                on_foot_sync_rate: vars.get_int("onfoot_rate"),
                in_vehicle_sync_rate: vars.get_int("incar_rate"),
                aiming_sync_rate: vars.get_int("weapon_rate"),
                stream_radius: vars.get_float("stream_distance"),
                stream_rate: vars.get_int("stream_rate"),
                player_timeout: vars.get_int("playertimeout"),
                cookie_reseed_time: vars.get_int("connseedtime"),
                mtu: if is_dl { vars.get_int("mtu") } else { 576 },
                min_connection_time: vars.get_int("minconnectiontime"),
                message_hole_limit: vars.get_int("messageholelimit"),
                messages_limit: vars.get_int("messageslimit"),
                acks_limit: vars.get_int("ackslimit"),
            },
            rcon: RconConfig {
                password: vars.get_string("rcon_password").unwrap_or("").to_string(),
                enabled: Some(vars.get_bool("rcon")),
            },
            pawn: PawnConfig {
                main_scripts,
                side_scripts,
            },
            plugins,
            log_queries: vars.get_bool("logqueries"),
            use_timestamp: vars.get_bool("timestamp"),
            log_time_format: vars.get_string("logtimeformat").unwrap_or("").to_string(),
            output: vars.get_bool("output"),
            chatlogging,
            log_chat: chatlogging != 0,
            log_deaths: chatlogging != 0,
            lag_comp_mode: vars.get_int("lagcompmode"),
            conn_cookies: vars.get_int("conncookies"),
            cookie_logging: vars.get_int("cookielogging") != 0,
            db_logging: vars.get_int("db_logging") != 0,
            db_log_queries: vars.get_int("db_log_queries") != 0,
            myriad: i32::from(vars.get_bool("myriad")),
            use_artwork: vars.get_bool("useartwork"),
            art_path: vars.get_string("artpath").unwrap_or("models").to_string(),
            vars,
            is_dl,
            exec_log,
            echo_log: Vec::new(),
            error_log: Vec::new(),
            warning_log: Vec::new(),
            unknown: Vec::new(),
        }
    }
}

/// Batas atas `maxplayers` (TERAMATI, callback + Init).
pub const MAX_PLAYERS_CLAMP: i32 = 1000;

/// Password RCON default yang membuat start gagal (D-14).
pub const DEFAULT_RCON_PASSWORD: &str = "changeme";

/// Pesan fatal D-14 persis (TERAMATI).
pub const CHANGEME_FATAL_MSG: &str =
    "Error: Your password must be changed from the default password, please change it.";

/// Error start fatal dari validasi config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupError {
    /// D-14: `rcon_password` masih `"changeme"` — server tidak start.
    DefaultRconPassword,
}

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartupError::DefaultRconPassword => write!(f, "{CHANGEME_FATAL_MSG}"),
        }
    }
}

impl std::error::Error for StartupError {}

/// Apakah `rcon_password` masih default `changeme` (cek D-14 `main`
/// sesudah exec: perbandingan 9 byte persis)?
pub fn rcon_password_is_default(vars: &ConsoleVars) -> bool {
    vars.get_string("rcon_password") == Some(DEFAULT_RCON_PASSWORD)
}

/// Validasi start sesudah exec: `Err(DefaultRconPassword)` bila
/// `rcon_password == "changeme"` — caller **wajib** menghentikan start
/// (fatal exit, bukan warning; D-14 TERAMATI).
pub fn validate_startup(cfg: &ServerConfig) -> Result<(), StartupError> {
    if rcon_password_is_default(&cfg.vars) {
        Err(StartupError::DefaultRconPassword)
    } else {
        Ok(())
    }
}

/// Parse isi `server.cfg` (target 03DL): registry default → `exec`
/// gate per baris → finalize (read-only + rule vars) → sinkron typed.
///
/// Fungsi ini tidak memeriksa D-14 — gunakan
/// [`parse_server_cfg_checked`] atau [`validate_startup`].
pub fn parse_server_cfg(text: &str) -> ServerConfig {
    parse_server_cfg_for(text, true)
}

/// Seperti [`parse_server_cfg`] dengan pilihan target registry.
pub fn parse_server_cfg_for(text: &str, is_dl: bool) -> ServerConfig {
    let mut vars = if is_dl {
        ConsoleVars::new_03dl()
    } else {
        ConsoleVars::new_037()
    };
    let exec_log = vars.exec_text(text);
    vars.finalize_after_exec();
    ServerConfig::from_vars(vars, exec_log)
}

/// Parse + validasi D-14: `Err(StartupError::DefaultRconPassword)`
/// bila password RCON masih `changeme` (termasuk cfg kosong/hilang
/// yang diparse sebagai teks kosong oleh caller).
pub fn parse_server_cfg_checked(text: &str) -> Result<ServerConfig, StartupError> {
    let cfg = parse_server_cfg(text);
    validate_startup(&cfg)?;
    Ok(cfg)
}

/// Callback variable `password` asli (TERAMATI `0x80aa2b0`): dipanggil
/// saat variable di-set sesudah server ada. Mengembalikan
/// `(nilai_ternormalisasi, baris_log)`: NULL/kosong/karakter pertama
/// `'0'` → `""` + `Server password has been removed.`; selain itu
/// nilai apa adanya + `Setting server password to: "<nilai>"`.
pub fn password_callback(value: Option<&str>) -> (String, String) {
    match value {
        Some(v) if !v.is_empty() && !v.starts_with('0') => (
            v.to_string(),
            format!("Setting server password to: \"{v}\""),
        ),
        _ => (
            String::new(),
            "Server password has been removed.".to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_config_exec_gate() {
        // server.cfg bawaan paket 0.3DL: baris `echo` dilewati gate
        // (echo adalah command, bukan variable).
        let text = "echo Executing Server Config...\nlanmode 0\nrcon_password changeme\nmaxplayers 50\nport 7777\nhostname SA-MP 0.3 Server\ngamemode0 grandlarc 1\nfilterscripts base gl_actions gl_property gl_realtime\nannounce 0\nquery 1\nweburl www.sa-mp.com\nmaxnpc 0\nonfoot_rate 40\nincar_rate 40\nweapon_rate 40\nstream_distance 300.0\nstream_rate 1000\n";
        let cfg = parse_server_cfg(text);
        assert!(!cfg.network.use_lan_mode);
        assert_eq!(cfg.rcon.password, "changeme");
        assert_eq!(cfg.max_players, 50);
        assert_eq!(cfg.network.port, 7777);
        assert_eq!(cfg.name, "SA-MP 0.3 Server");
        assert_eq!(cfg.pawn.main_scripts, vec!["grandlarc".to_string()]);
        assert_eq!(
            cfg.pawn.side_scripts,
            vec![
                "base".to_string(),
                "gl_actions".to_string(),
                "gl_property".to_string(),
                "gl_realtime".to_string(),
            ]
        );
        assert_eq!(cfg.announce, Some(false));
        assert_eq!(cfg.enable_query, Some(true));
        assert_eq!(cfg.website, "www.sa-mp.com");
        assert_eq!(cfg.max_bots, 0);
        assert_eq!(cfg.network.on_foot_sync_rate, 40);
        assert_eq!(cfg.network.in_vehicle_sync_rate, 40);
        assert_eq!(cfg.network.aiming_sync_rate, 40);
        assert_eq!(cfg.network.stream_radius, 300.0);
        assert_eq!(cfg.network.stream_rate, 1000);
        // Model baru: echo dilewati diam-diam; tidak ada error/warning.
        assert!(cfg.echo_log.is_empty());
        assert!(cfg.error_log.is_empty());
        assert!(cfg.warning_log.is_empty());
        assert!(cfg.unknown.is_empty());
        assert!(cfg.exec_log.is_empty());
        // changeme → D-14 fatal.
        assert_eq!(validate_startup(&cfg), Err(StartupError::DefaultRconPassword));
    }

    #[test]
    fn defaults_are_binary_defaults() {
        let cfg = parse_server_cfg("");
        assert_eq!(cfg.network.port, 8192);
        assert_eq!(cfg.max_players, 50);
        assert_eq!(cfg.name, "SA-MP Server");
        assert_eq!(cfg.gamemode_text, "Unknown");
        assert_eq!(cfg.map_name, "San Andreas");
        assert_eq!(cfg.website, "www.sa-mp.com");
        assert_eq!(cfg.weather_text, "10");
        assert_eq!(cfg.weather, 10);
        assert_eq!(cfg.log_time_format, "[%H:%M:%S]");
        assert!(cfg.use_timestamp);
        assert_eq!(cfg.announce, Some(true));
        assert_eq!(cfg.enable_query, Some(true));
        assert_eq!(cfg.rcon.enabled, Some(true));
        assert_eq!(cfg.rcon.password, "changeme");
        assert_eq!(cfg.network.stream_radius, 200.0);
        assert_eq!(cfg.network.stream_rate, 1000);
        assert_eq!(cfg.network.on_foot_sync_rate, 30);
        assert_eq!(cfg.network.in_vehicle_sync_rate, 30);
        assert_eq!(cfg.network.aiming_sync_rate, 30);
        assert_eq!(cfg.chatlogging, 1);
        assert!(cfg.log_chat);
        assert_eq!(cfg.sleep, 5);
        assert_eq!(cfg.sleep_ms, 5.0);
        assert_eq!(cfg.lag_comp_mode, 1);
        assert_eq!(cfg.gravity, 0.008);
        assert_eq!(cfg.gravity_text, "0.008");
        assert_eq!(cfg.network.player_timeout, 10000);
        assert_eq!(cfg.network.cookie_reseed_time, 300000);
        assert_eq!(cfg.network.message_hole_limit, 3000);
        assert_eq!(cfg.network.messages_limit, 500);
        assert_eq!(cfg.network.acks_limit, 3000);
        assert_eq!(cfg.conn_cookies, 1);
        assert!(!cfg.output);
        assert_eq!(cfg.network.mtu, 576);
        assert!(!cfg.use_artwork);
        assert_eq!(cfg.art_path, "models");
        // 03DL: cookielogging default 0.
        assert!(!cfg.cookie_logging);
        assert_eq!(cfg.world_time, 12);
    }

    #[test]
    fn d14_changeme_is_fatal_not_warning() {
        assert_eq!(
            parse_server_cfg_checked(""),
            Err(StartupError::DefaultRconPassword)
        );
        assert_eq!(
            parse_server_cfg_checked("rcon_password changeme\n"),
            Err(StartupError::DefaultRconPassword)
        );
        assert!(parse_server_cfg_checked("rcon_password rahasia123\n").is_ok());
        // D-13: file hilang → log Unable + tetap fatal.
        let mut vars = ConsoleVars::new_03dl();
        let lines = exec_cfg_text(&mut vars, "server", None);
        assert_eq!(lines, vec!["Unable to exec file 'server.cfg'.".to_string()]);
        assert!(rcon_password_is_default(&vars));
        assert_eq!(
            CHANGEME_FATAL_MSG,
            "Error: Your password must be changed from the default password, please change it."
        );
    }

    #[test]
    fn unknown_keys_and_echo_are_silent() {
        let cfg = parse_server_cfg("modekeren deathmatch\necho Halo\nqueryflood 5\n");
        assert!(cfg.warning_log.is_empty());
        assert!(cfg.error_log.is_empty());
        assert!(cfg.unknown.is_empty());
        assert!(cfg.exec_log.is_empty());
        // output/conncookies BUKAN obsolete di server asli.
        let cfg2 = parse_server_cfg("output 1\nconncookies 0\n");
        assert!(cfg2.output);
        assert_eq!(cfg2.conn_cookies, 0);
    }

    #[test]
    fn strlower_bug_rejects_uppercase_keys() {
        assert_eq!(buggy_strlower("PORT"), "0/24");
        assert_eq!(buggy_strlower("port"), "port");
        assert_eq!(parse_server_cfg("PORT 7777\n").network.port, 8192);
        assert_eq!(parse_server_cfg("Port 7777\n").network.port, 8192);
        assert_eq!(parse_server_cfg("port 7777\n").network.port, 7777);
        assert_eq!(parse_server_cfg("HOSTNAME Baru\n").name, "SA-MP Server");
        assert_eq!(parse_server_cfg("hostname Baru\n").name, "Baru");
    }

    #[test]
    fn leading_space_tab_and_slash_quirks_skip_lines() {
        assert_eq!(parse_server_cfg(" port 7777\n").network.port, 8192);
        assert_eq!(parse_server_cfg("port\t7777\n").network.port, 8192);
        assert_eq!(parse_server_cfg("/port 7777\n").network.port, 8192);
        // Baris <= 2 char dilewati; komentar // dan # dipotong di exec.
        assert_eq!(parse_server_cfg("port 7777 // trailing\n").network.port, 7777);
        assert_eq!(parse_server_cfg("port 7777 # trailing\n").network.port, 7777);
        assert_eq!(parse_server_cfg("# port 7777\n").network.port, 8192);
        // CRLF: \r di-strip.
        assert_eq!(parse_server_cfg("port 7777\r\n").network.port, 7777);
    }

    #[test]
    fn atoi_atof_are_silent() {
        // atoi: non-angka → 0 (lalu callback clamp maxplayers <0→0).
        assert_eq!(parse_server_cfg("maxplayers abc\n").max_players, 0);
        assert_eq!(parse_server_cfg("maxplayers 50abc\n").max_players, 50);
        assert_eq!(parse_server_cfg("maxplayers -5\n").max_players, 0);
        assert_eq!(parse_server_cfg("maxplayers 2000\n").max_players, 1000);
        // Overflow: (int)strtol saturasi → -1 → clamp 0.
        assert_eq!(c_atoi("99999999999999999999"), -1);
        assert_eq!(parse_server_cfg("maxplayers 99999999999999999999\n").max_players, 0);
        // atof: non-angka → 0.0 → callback clamp stream_distance min 50.
        assert_eq!(parse_server_cfg("stream_distance abc\n").network.stream_radius, 50.0);
        assert_eq!(parse_server_cfg("stream_distance 300.5xyz\n").network.stream_radius, 300.5);
        assert_eq!(parse_server_cfg("stream_distance 999\n").network.stream_radius, 400.0);
        assert_eq!(parse_server_cfg("stream_rate 100\n").network.stream_rate, 500);
        assert_eq!(parse_server_cfg("stream_rate 99999\n").network.stream_rate, 5000);
        // Bool = atoi > 0.
        assert_eq!(parse_server_cfg("announce 2\n").announce, Some(true));
        assert_eq!(parse_server_cfg("announce -1\n").announce, Some(false));
        assert_eq!(parse_server_cfg("announce abc\n").announce, Some(false));
        assert_eq!(parse_server_cfg("announce TRUE\n").announce, Some(false));
    }

    #[test]
    fn string_values_use_strtok_semantics() {
        // Spasi ganda sesudah kunci tidak dipertahankan (strtok).
        assert_eq!(parse_server_cfg("hostname   Server Saya\n").name, "Server Saya");
        // Spasi ganda di tengah nilai dipertahankan.
        assert_eq!(parse_server_cfg("hostname A  B\n").name, "A  B");
        // Spasi/tab belakang di-rtrim.
        assert_eq!(parse_server_cfg("hostname A B  \n").name, "A B");
        // Kutip adalah karakter biasa.
        assert_eq!(parse_server_cfg("hostname \"X\"\n").name, "\"X\"");
        assert_eq!(string_value_from_rest("  A  B  "), Some("A  B".to_string()));
        assert_eq!(string_value_from_rest(""), None);
    }

    #[test]
    fn key_only_lines_print_current_value() {
        let cfg = parse_server_cfg("hostname\nmaxplayers\nannounce\nstream_distance\n");
        assert_eq!(
            cfg.exec_log,
            vec![
                "hostname = \"SA-MP Server\"  (string)".to_string(),
                "maxplayers = 50  (int)".to_string(),
                "announce = 1  (bool)".to_string(),
                "stream_distance = 200.000000  (float)".to_string(),
            ]
        );
        // Nilai tidak berubah.
        assert_eq!(cfg.name, "SA-MP Server");
    }

    #[test]
    fn gamemode_slots_and_filterscripts() {
        let cfg = parse_server_cfg("gamemode0 a 1\ngamemode2 c 1\ngamemode16 x\ngamemodeX y\n");
        // gamemode16 tidak terdaftar → dilewati. gamemodeX: bug strlower
        // memetakan 'X'→'8', jadi barisnya mengisi slot gamemode8
        // (quirk TERAMATI dari bug strlower asli).
        assert_eq!(
            cfg.pawn.main_scripts,
            vec!["a".to_string(), "c".to_string(), "y".to_string()]
        );
        assert_eq!(cfg.vars.get_string("gamemode8"), Some("y"));
        // R3: count rotasi tidak masuk nilai var.
        assert_eq!(cfg.vars.get_string("gamemode0"), Some("a"));
        // Token kosong filterscripts dilewati (strtok).
        let cfg2 = parse_server_cfg("filterscripts base  gl_actions\n");
        assert_eq!(
            cfg2.pawn.side_scripts,
            vec!["base".to_string(), "gl_actions".to_string(),]
        );
        let cfg3 = parse_server_cfg("plugins streamer  sscanf\n");
        assert_eq!(cfg3.plugins, vec!["streamer".to_string(), "sscanf".to_string()]);
    }

    #[test]
    fn password_var_raw_and_callback() {
        // Parse menyimpan nilai mentah; normalisasi callback di Init.
        assert_eq!(parse_server_cfg("password 0\n").password, "0");
        assert_eq!(parse_server_cfg("password abc\n").password, "abc");
        assert_eq!(
            password_callback(Some("0")),
            ("".to_string(), "Server password has been removed.".to_string())
        );
        assert_eq!(
            password_callback(Some("0123")),
            ("".to_string(), "Server password has been removed.".to_string())
        );
        assert_eq!(
            password_callback(None),
            ("".to_string(), "Server password has been removed.".to_string())
        );
        assert_eq!(
            password_callback(Some("rahasia")),
            (
                "rahasia".to_string(),
                "Setting server password to: \"rahasia\"".to_string()
            )
        );
    }

    #[test]
    fn chatlogging_is_int() {
        assert_eq!(parse_server_cfg("chatlogging 1\n").chatlogging, 1);
        assert!(parse_server_cfg("chatlogging 1\n").log_chat);
        assert_eq!(parse_server_cfg("chatlogging 0\n").chatlogging, 0);
        assert!(!parse_server_cfg("chatlogging 0\n").log_chat);
        assert_eq!(parse_server_cfg("chatlogging 5\n").chatlogging, 5);
        assert!(parse_server_cfg("chatlogging 5\n").log_deaths);
    }

    #[test]
    fn gravity_and_weather_are_string_vars() {
        // cfg gravity mengisi variable string; gravity dunia tetap 0.008.
        let cfg = parse_server_cfg("gravity 0.009\nweather 5\n");
        assert_eq!(cfg.gravity_text, "0.009");
        assert_eq!(cfg.gravity, 0.008);
        assert_eq!(cfg.weather_text, "5");
        assert_eq!(cfg.weather, 5);
        // worldtime cfg dilewati (variable dibuat Init).
        let cfg2 = parse_server_cfg("worldtime 3\n");
        assert_eq!(cfg2.world_time, 12);
        assert_eq!(cfg2.vars.get_string("worldtime"), Some("12:00"));
    }

    #[test]
    fn read_only_after_finalize() {
        let mut cfg = parse_server_cfg("rcon_password x\n");
        // port read-only: set hanya mencetak.
        match cfg.vars.execute_var_line("port 7777") {
            VarDispatch::Printed(line) => {
                assert_eq!(line, "port = 8192  (int, read-only)");
            }
            other => panic!("port harus read-only print: {other:?}"),
        }
        assert_eq!(cfg.vars.get_int("port"), 8192);
        // hostname bisa di-set runtime.
        match cfg.vars.execute_var_line("hostname Baru") {
            VarDispatch::Set { name } => assert_eq!(name, "hostname"),
            other => panic!("hostname harus set: {other:?}"),
        }
        assert_eq!(cfg.vars.get_string("hostname"), Some("Baru"));
        // Unknown → NotAVar dengan token strlower-buggy.
        match cfg.vars.execute_var_line("Nonsense 1") {
            VarDispatch::NotAVar { token } => assert_eq!(token, ".onsense"),
            other => panic!("harus NotAVar: {other:?}"),
        }
        assert_eq!(cfg.vars.execute_var_line("   "), VarDispatch::Empty);
    }

    #[test]
    fn varlist_binary_format() {
        let cfg = parse_server_cfg("rcon_password x\n");
        let lines = cfg.vars.varlist_lines();
        assert_eq!(lines[0], "Console Variables:");
        assert_eq!(lines.last().map(String::as_str), Some(""));
        assert!(lines.iter().any(|l| l == "  maxplayers\t= 50  (int) (read-only)"));
        assert!(lines.iter().any(|l| l == "  port\t\t= 8192  (int) (read-only)"));
        assert!(lines.iter().any(|l| l == "  hostname\t= \"SA-MP Server\"  (string)"));
        assert!(lines.iter().any(|l| l == "  mapname\t= \"San Andreas\"  (string) (rule)"));
        assert!(lines.iter().any(|l| l == "  bind\t\t= \"\"  (string) (read-only)"));
        assert!(lines.iter().any(|l| l == "  lagcomp\t= \"On\"  (string) (read-only) (rule)"));
        // Alfabetis (iterasi std::map): ackslimit pertama sesudah header.
        assert!(lines[1].contains("ackslimit"));
        assert!(lines.iter().any(|l| l.contains("artwork")));
    }

    #[test]
    fn lagcomp_rule_var_from_mode() {
        let cfg = parse_server_cfg("lagcompmode 0\n");
        assert_eq!(cfg.vars.get_string("lagcomp"), Some("Off"));
        let cfg2 = parse_server_cfg("lagcompmode 2\n");
        assert_eq!(cfg2.vars.get_string("lagcomp"), Some("On"));
        let cfg3 = parse_server_cfg("useartwork 1\n");
        assert_eq!(cfg3.vars.get_string("artwork"), Some("Yes"));
        assert_eq!(cfg3.vars.get_string("version"), Some("0.3.DL-R1"));
        let cfg037 = parse_server_cfg_for("", false);
        assert_eq!(cfg037.vars.get_string("version"), Some("0.3.7-R2"));
        assert!(cfg037.vars.find("artwork").is_none());
        assert!(cfg037.cookie_logging);
    }

    #[test]
    fn getters_setters_type_checked() {
        let mut vars = ConsoleVars::new_03dl();
        assert_eq!(vars.get_int("hostname"), 0);
        assert_eq!(vars.get_string("port"), None);
        assert!(!vars.set_int("hostname", 3));
        assert!(!vars.set_int("tidakada", 3));
        assert!(vars.set_int("maxplayers", 2000));
        assert_eq!(vars.get_int("maxplayers"), 1000);
        assert!(vars.set_string("bind", Some("127.0.0.1".into())));
        assert_eq!(vars.get_string("bind"), Some("127.0.0.1"));
        // Registrasi duplikat diabaikan.
        assert!(!vars.register("port", VarType::Int, VarValue::Int(1), 0));
        // set_flags no-op untuk variable absen (rcon_bind tidak tercipta).
        vars.set_flags("rcon_bind", VAR_FLAG_READ_ONLY);
        assert!(vars.find("rcon_bind").is_none());
    }
}
