//! Tabel RPC + encode/decode typed — server SA-MP 0.3.7 / 0.3DL.
//!
//! Sumber: `re/phase2/protocol-rpc.md` (§2 tabel C→S, §3 tabel master S→C,
//! §4 format byte-per-byte, §5 RPC fokus, §6 selisih 8–13, §8 larangan).
//! Nama RPC adalah **INFERENSI** dari nama struct `read()`/`write()` open.mp
//! (`Shared/NetCode/*.hpp`), KECUALI 25/54/181/182/184 yang namanya didukung
//! decompile server. Status format mengikuti §3.2 + Lampiran A.
//!
//! # Aturan keras (protocol-rpc.md §8.3)
//! - RPC berstatus BELUM TERBUKTI / SELISIH HITUNG JANGAN diimplementasikan
//!   seolah formatnya pasti — pakai [`RpcError::Unimplemented`] + referensi D-xx/B-xx.
//! - JANGAN menebak nama RPC 31/97/102/64/92/98/125/150/161/169 dari nomor ID.
//! - JANGAN kunci polaritas ban (B-1) atau trik virtual-world +1/−1 (D-30).
//! - Status TERAMATI di §3.2 adalah bukti client↔open.mp; bukti server-side
//!   per call site adalah B-6 (belum ada).
//!
//! # Reliability — nilai mentah u8
//! Nama enum reliability fork RakNet SA-MP **BELUM TERBUKTI** (penomoran beda
//! dari stock RakNet 3.x). Kode ini memakai nilai mentah `u8` saja
//! (TERAMATI: 6/8/9; rentang valid 0–10 dari sisi client).

use crate::bitstream::BitStream;

/// Reliability pengiriman server → client, nilai mentah (TERAMATI,
/// `protocol-rpc.md` §1.3): 9, atau 8 bila orderingChannel == 3.
pub const RELIABILITY_SEND_RPC: u8 = 9;
/// Reliability RPC 130 reject jalur biasa (TERAMATI, §4.3).
pub const RELIABILITY_REJECT: u8 = 6;
/// Reliability RPC 130 jalur reason 4 via overload vtable+0x90 (TERAMATI, §4.3).
pub const RELIABILITY_REJECT_REASON4: u8 = 6;
/// Reliability RPC130 NPC (semua reason; TERAMATI W7-5a vtable+0x8c).
pub const RELIABILITY_REJECT_NPC: u8 = 8;
/// Reliability keep-alive paket `0x17` (TERAMATI, sisi client).
pub const RELIABILITY_KEEP_ALIVE: u8 = 8;
/// Batas atas rentang reliability yang dikenali (0–10, TERAMATI sisi client).
pub const RELIABILITY_MAX: u8 = 10;

/// Rumus reliability SendRPC single (TERAMATI, decompile `0x80ac1d0`):
/// `reliability = (orderingChannel != 3) + 8` — 9, atau 8 bila channel == 3.
pub fn send_rpc_reliability(ordering_channel: u8) -> u8 {
    if ordering_channel == 3 {
        8
    } else {
        9
    }
}

// ---------------------------------------------------------------------------
// Ordering channel per RPC (Fase 4a worker1 §3 — TERAMATI dari binary)
// ---------------------------------------------------------------------------
//
// B-13 TERJAWAB Fase 4a: nilai numerik OrderingChannel dibaca dari
// argumen SendRPC tiap call site (037 + 03DL identik). BINARY MENANG
// atas open.mp — konflik open.mp dicatat untuk probe 4d:
// - open.mp menaruh RPC 93/73/16/155/128/129 di OrderingChannel 2
//   (ReliableOrdered); binary memakai channel 3 (93/73), 2 (16),
//   0 (155/128/129-request).
// - open.mp menaruh 185 (DownloadCompleted) di channel 5; binary
//   memakai channel 2.

/// OrderingChannel untuk satu RPC menurut binary (Fase 4a).
/// `None` = tidak ada call site yang teramati di 4a — caller memakai
/// channel default [`ORDERING_CHANNEL_DEFAULT`].
pub fn rpc_ordering_channel(id: u8) -> Option<u8> {
    Some(match id {
        // Chat (93) + ClientMessage (73): ch3/rel8 (TERAMATI).
        93 | 73 => 3,
        // RPC 55 (dialog) + 101: ch3/rel8 (TERAMATI).
        55 | 101 => 3,
        // Create3DTextLabel (16): ch2/rel9 (TERAMATI).
        16 => 2,
        // RPC 155 scores/pings + 128 request + 129 request-response +
        // 130 + 102 + 151: ch0/rel8 (TERAMATI).
        155 | 128 | 129 | 130 | 102 | 151 => 0,
        // RPC 183 artwork download: ch5 (TERAMATI; rel9 per rumus).
        183 => 5,
        // 139/32/179/180/185/68/44/48/113/153/171 + 40 broadcast:
        // ch2/rel9 (TERAMATI).
        139 | 32 | 179 | 180 | 185 | 68 | 44 | 48 | 113 | 153 | 171 => 2,
        _ => return None,
    })
}

/// Channel default helper SendRPC (TERAMATI: argumen ordering=2).
pub const ORDERING_CHANNEL_DEFAULT: u8 = 2;
/// RPC 40 jalur broadcast (TERAMATI ch2/rel9).
pub const ORDERING_CHANNEL_40_BROADCAST: u8 = 2;
/// RPC 40 jalur direct (TERAMATI ch0/rel8 — call site berbeda).
pub const ORDERING_CHANNEL_40_DIRECT: u8 = 0;
/// RPC 129 jalur native `SpawnPlayer` (server-initiated): ch2/rel9
/// (TERAMATI — berbeda dari request-response ch0/rel8).
pub const ORDERING_CHANNEL_129_SPAWN_PLAYER: u8 = 2;

/// Reliability per RPC menurut binary: rel8 untuk channel 3/0
/// (TERAMATI langsung di call site), rel9 untuk channel 2/5 (rumus
/// [`send_rpc_reliability`]). `None` bila channel tak teramati.
pub fn rpc_reliability_for(id: u8) -> Option<u8> {
    match rpc_ordering_channel(id)? {
        3 | 0 => Some(8),
        ch => Some(send_rpc_reliability(ch)),
    }
}

/// Pasangan `(ordering_channel, reliability)` per RPC, dengan default
/// helper `(2, 9)` untuk ID tanpa call site teramati. RPC 40 memakai
/// jalur broadcast; jalur direct lihat [`ORDERING_CHANNEL_40_DIRECT`].
pub fn rpc_ordering(id: u8) -> (u8, u8) {
    let ch = rpc_ordering_channel(id).unwrap_or(ORDERING_CHANNEL_DEFAULT);
    let rel = rpc_reliability_for(id).unwrap_or_else(|| send_rpc_reliability(ch));
    (ch, rel)
}

// ---------------------------------------------------------------------------
// Tabel keys SA-MP + nama tombol additional key (Fase 7 W7-3)
// ---------------------------------------------------------------------------
//
// Nilai bit keys32 mengikuti enum Key open.mp SDK `values.hpp`.
// Jangkar binary (samp.dll client, disasm
// `re/phase4/decompiles/w7-client-100af1d0.asm.txt`): pembangun
// keys u16 `0x100af1d0` menguji field CControllerState (pointer
// dari `0x100a70f0`) berurutan bit14..bit0 —
// +0x04>0 ANALOG_RIGHT, +0x04<0 ANALOG_LEFT, +0x06>0
// ANALOG_DOWN, +0x06<0 ANALOG_UP, +0x2a WALK (m_bPedWalk),
// +0x26 SUBMISSION (RightShock), +0x0a LOOK_LEFT
// (LeftShoulder2), +0x0c HANDBRAKE (RightShoulder1), +0x0e
// LOOK_RIGHT (RightShoulder2), +0x1c JUMP (Square), +0x1e
// SECONDARY_ATTACK (Triangle), +0x20 SPRINT (Cross), +0x22
// FIRE (Circle), +0x24 CROUCH (LeftShock), +0x08 ACTION
// (LeftShoulder1) — 15/15 cocok layout CControllerState GTA SA
// (TERAMATI offset+urutan bit; nama field INFERENSI dari
// layout itu). Field +0x00/+0x02 disalin ke out-param
// LeftRight/UpDown (LeftStickX/Y).
//
// Additional key (bit6-7 byte weapon sync; DBSAKW bit14-15):
// samp.dll `0x100ab810` (TERAMATI disasm
// `w7-client-100ab810.asm.txt`) mengembalikan kode 2-bit dari
// field pad yang sama: +0x16 != 0 → 1, else +0x14 != 0 → 2,
// else +0x12 != 0 → 3, else 0. Menurut layout di atas field
// itu DPadRight/DPadLeft/DPadDown (INFERENSI berjangkar
// 15/15). Store server memetakan kode ke keys32 (TERAMATI
// worker3: 0x40→0x10000, 0x80→0x20000, 0xc0→0x40000), jadi:
// kode 1 = DPadRight = KEY_YES (65536), kode 2 = DPadLeft =
// KEY_NO (131072), kode 3 = DPadDown = KEY_CTRL_BACK
// (262144). Prioritas client: Right > Left > Down.

/// Bit keys `KEY_ACTION` (1) — LeftShoulder1 (+0x08).
pub const KEY_ACTION: u32 = 1;
/// Bit keys `KEY_CROUCH` (2) — LeftShock/L3 (+0x24).
pub const KEY_CROUCH: u32 = 2;
/// Bit keys `KEY_FIRE` (4) — Circle (+0x22).
pub const KEY_FIRE: u32 = 4;
/// Bit keys `KEY_SPRINT` (8) — Cross (+0x20).
pub const KEY_SPRINT: u32 = 8;
/// Bit keys `KEY_SECONDARY_ATTACK` (16) — Triangle (+0x1e).
pub const KEY_SECONDARY_ATTACK: u32 = 16;
/// Bit keys `KEY_JUMP` (32) — Square (+0x1c).
pub const KEY_JUMP: u32 = 32;
/// Bit keys `KEY_LOOK_RIGHT` (64) — RightShoulder2 (+0x0e).
pub const KEY_LOOK_RIGHT: u32 = 64;
/// Bit keys `KEY_HANDBRAKE` (128) — RightShoulder1 (+0x0c).
pub const KEY_HANDBRAKE: u32 = 128;
/// Bit keys `KEY_LOOK_LEFT` (256) — LeftShoulder2 (+0x0a).
pub const KEY_LOOK_LEFT: u32 = 256;
/// Bit keys `KEY_SUBMISSION` (512) — RightShock/R3 (+0x26).
pub const KEY_SUBMISSION: u32 = 512;
/// Bit keys `KEY_WALK` (1024) — m_bPedWalk (+0x2a).
pub const KEY_WALK: u32 = 1024;
/// Bit keys `KEY_ANALOG_UP` (2048) — RightStickY < 0 (+0x06).
pub const KEY_ANALOG_UP: u32 = 2048;
/// Bit keys `KEY_ANALOG_DOWN` (4096) — RightStickY > 0 (+0x06).
pub const KEY_ANALOG_DOWN: u32 = 4096;
/// Bit keys `KEY_ANALOG_LEFT` (8192) — RightStickX < 0 (+0x04).
pub const KEY_ANALOG_LEFT: u32 = 8192;
/// Bit keys `KEY_ANALOG_RIGHT` (16384) — RightStickX > 0 (+0x04).
pub const KEY_ANALOG_RIGHT: u32 = 16384;
/// Bit keys32 `KEY_YES` (65536) — additional kode 1 (DPadRight).
pub const KEY_YES: u32 = 65536;
/// Bit keys32 `KEY_NO` (131072) — additional kode 2 (DPadLeft).
pub const KEY_NO: u32 = 131072;
/// Bit keys32 `KEY_CTRL_BACK` (262144) — additional kode 3
/// (DPadDown).
pub const KEY_CTRL_BACK: u32 = 262144;

/// Nilai keys32 satu kode additional key (0..=3): 1→[`KEY_YES`],
/// 2→[`KEY_NO`], 3→[`KEY_CTRL_BACK`], selain itu 0. Pemetaan
/// TERAMATI dari store server (worker3); kode dari samp.dll
/// `0x100ab810`.
pub fn additional_key_keys32(code: u8) -> u32 {
    match code {
        1 => KEY_YES,
        2 => KEY_NO,
        3 => KEY_CTRL_BACK,
        _ => 0,
    }
}

/// Nama SA-MP satu kode additional key: 1→`KEY_YES`,
/// 2→`KEY_NO`, 3→`KEY_CTRL_BACK`; kode lain `None`.
pub fn additional_key_name(code: u8) -> Option<&'static str> {
    match code {
        1 => Some("KEY_YES"),
        2 => Some("KEY_NO"),
        3 => Some("KEY_CTRL_BACK"),
        _ => None,
    }
}

/// Nama tombol pad GTA satu kode additional key (field
/// CControllerState samp.dll `0x100ab810`): 1→DPadRight
/// (+0x16), 2→DPadLeft (+0x14), 3→DPadDown (+0x12); kode
/// lain `None`.
pub fn additional_key_gta_button(code: u8) -> Option<&'static str> {
    match code {
        1 => Some("DPadRight"),
        2 => Some("DPadLeft"),
        3 => Some("DPadDown"),
        _ => None,
    }
}

/// Nama SA-MP satu bit keys32 tunggal; `None` bila bukan satu
/// bit keys yang dikenal (termasuk 0 dan kombinasi bit).
pub fn key_name(bit: u32) -> Option<&'static str> {
    Some(match bit {
        KEY_ACTION => "KEY_ACTION",
        KEY_CROUCH => "KEY_CROUCH",
        KEY_FIRE => "KEY_FIRE",
        KEY_SPRINT => "KEY_SPRINT",
        KEY_SECONDARY_ATTACK => "KEY_SECONDARY_ATTACK",
        KEY_JUMP => "KEY_JUMP",
        KEY_LOOK_RIGHT => "KEY_LOOK_RIGHT",
        KEY_HANDBRAKE => "KEY_HANDBRAKE",
        KEY_LOOK_LEFT => "KEY_LOOK_LEFT",
        KEY_SUBMISSION => "KEY_SUBMISSION",
        KEY_WALK => "KEY_WALK",
        KEY_ANALOG_UP => "KEY_ANALOG_UP",
        KEY_ANALOG_DOWN => "KEY_ANALOG_DOWN",
        KEY_ANALOG_LEFT => "KEY_ANALOG_LEFT",
        KEY_ANALOG_RIGHT => "KEY_ANALOG_RIGHT",
        KEY_YES => "KEY_YES",
        KEY_NO => "KEY_NO",
        KEY_CTRL_BACK => "KEY_CTRL_BACK",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Envelope wire RPC (Fase 4d §4a — TERAMATI capture)
// ---------------------------------------------------------------------------
//
// Payload paket internal RPC di wire RakNet fork berbentuk:
// `[0x14 ID_RPC][rpc_id u8][WriteCompressed<u32>(payloadBitLength)]
// [payload]`. Byte `0x14` adalah packet ID RakNet untuk RPC;
// `uniqueID` 1-char string SA-MP ditulis sebagai byte rpc_id
// langsung (bukan StringCompressor). Panjang payload dalam BIT.

/// Packet ID RakNet untuk RPC (`ID_RPC`).
pub const RPC_PACKET_ID: u8 = 0x14;

/// Encode envelope wire RPC dari payload byte (panjang bit =
/// `payload.len()*8`).
pub fn encode_rpc_wire(rpc_id: u8, payload: &[u8]) -> Vec<u8> {
    encode_rpc_wire_bits(rpc_id, payload, (payload.len() as u32) * 8)
}

/// Encode envelope wire RPC dengan panjang bit payload eksplisit
/// (payload bit-packed bukan kelipatan 8; bit valid payload ada di
/// posisi MSB-first per byte seperti `BitStream::as_bytes`).
pub fn encode_rpc_wire_bits(rpc_id: u8, payload: &[u8], payload_bit_length: u32) -> Vec<u8> {
    let mut bs = BitStream::new();
    bs.write_u8(RPC_PACKET_ID);
    bs.write_u8(rpc_id);
    bs.write_compressed_u32(payload_bit_length);
    bs.write_bits(payload, payload_bit_length, false);
    bs.as_bytes().to_vec()
}

/// Decode envelope wire RPC: kembalikan `(rpc_id, payload_bytes,
/// payload_bit_length)`. `data_bit_length` = panjang bit paket
/// internal pembawa envelope (dari framing reliability); payload
/// dibaca tepat `payloadBitLength` bit sesudah prefix terkompresi.
/// `None` bila bukan envelope RPC / prefix rusak / payload terpotong.
pub fn decode_rpc_wire(data: &[u8], data_bit_length: u32) -> Option<(u8, Vec<u8>, u32)> {
    let mut bs = BitStream::from_bytes_bits(data, data_bit_length, true);
    if bs.read_u8()? != RPC_PACKET_ID {
        return None;
    }
    let rpc_id = bs.read_u8()?;
    let payload_bit_length = bs.read_compressed_u32()?;
    let payload = bs.read_bits_vec(payload_bit_length)?;
    Some((rpc_id, payload, payload_bit_length))
}

// ---------------------------------------------------------------------------
// Status format + arah
// ---------------------------------------------------------------------------

/// Status format payload satu RPC (`protocol-rpc.md` §3.2 + Lampiran A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatStatus {
    /// Jumlah + lebar field write open.mp cocok persis dengan hitung
    /// ReadBits/Bulk/Bool handler client.
    Observed,
    /// Cocok untuk sebagian field, atau cocok hanya pada satu varian
    /// (mis. varian 0.3DL), atau struktur kompleks yang belum dihitung
    /// field demi field.
    Partial,
    /// Hitung ReadBits/Bulk client TIDAK sama dengan jumlah field write
    /// open.mp. Selisih dicatat apa adanya; penyebab BELUM TERBUKTI.
    CountMismatch,
    /// Tidak ada struct NetCode open.mp dan tidak ada data client yang cukup.
    Unproven,
    /// Payload kosong TERAMATI dari kedua sisi, peran BELUM TERBUKTI
    /// (hanya RPC 180, M-08/D-28).
    EmptyRoleUnproven,
}

/// Arah RPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RpcDirection {
    /// Client → server saja.
    ToServer,
    /// Server → client saja.
    ToClient,
    /// Terdaftar di kedua arah (14 ID dual-registered, Koreksi 1:
    /// 26, 27, 83, 96, 101, 102, 103, 106, 116, 117, 128, 129, 154, 155).
    /// Format S→C dan C→S-nya BERBEDA isinya — satu ID, dua struct.
    Both,
}

/// Satu entri tabel RPC.
///
/// `format_status` adalah status format **S→C** (§3.2) bila ID itu dikirim
/// server; bila ID itu hanya C→S, status format **C→S** (§2.1). Untuk ID
/// dual, status C→S-nya TERAMATI (open.mp) kecuali 102 (BELUM kedua arah).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RpcEntry {
    /// ID RPC (0–185).
    pub id: u8,
    /// Nama arah C→S (INFERENSI open.mp; `None` = tanpa struct NetCode).
    pub name_to_server: Option<&'static str>,
    /// Nama arah S→C (INFERENSI open.mp; `None` = tanpa struct NetCode).
    pub name_to_client: Option<&'static str>,
    /// Arah.
    pub direction: RpcDirection,
    /// Helper pengiriman S→C 0.3.7, mis. `"S ×1"`, `"BC+S ×2"`,
    /// `"S+ST2 ×2"`, `"direct"`, `"—"` (tidak dikirim 037).
    /// S = single, BC = broadcast-except, ST = streamed, ST2 = streamed2.
    pub send_helper_037: &'static str,
    /// Helper pengiriman S→C 0.3DL (format sama).
    pub send_helper_03dl: &'static str,
    /// Status format (lihat doc struct).
    pub format_status: FormatStatus,
    /// Referensi spesifikasi, mis. `"protocol-rpc.md §3.2"`.
    pub reference: &'static str,
}

const OBS: FormatStatus = FormatStatus::Observed;
const PAR: FormatStatus = FormatStatus::Partial;
const MIS: FormatStatus = FormatStatus::CountMismatch;
const UNP: FormatStatus = FormatStatus::Unproven;

/// Tabel RPC gabungan: S→C terkirim 137 + 8 selisih §6 (client-registered,
/// tidak pernah dikirim server) + C→S-only 21 = **166 entri**.
/// Urut naik per ID. Helper `"—"` = tidak dikirim versi itu.
pub static RPC_TABLE: &[RpcEntry] = &[
    // -- ID 11-22: S→C saja, TERAMATI -------------------------------------
    RpcEntry { id: 11, name_to_server: None, name_to_client: Some("SetPlayerName"), direction: RpcDirection::ToClient, send_helper_037: "BC ×1", send_helper_03dl: "BC ×1", format_status: OBS, reference: "W7-1: handler 0x80ef440/0x80e3b30 TERAMATI (oid u16, pid u16, 6xf32; streamedP+unicast)" },
    RpcEntry { id: 12, name_to_server: None, name_to_client: Some("SetPlayerPosition"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 13, name_to_server: None, name_to_client: Some("SetPlayerPositionFindZ"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 14, name_to_server: None, name_to_client: Some("SetPlayerHealth"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 15, name_to_server: None, name_to_client: Some("TogglePlayerControllable"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 16, name_to_server: None, name_to_client: Some("PlayerPlaySound"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 17, name_to_server: None, name_to_client: Some("SetWorldBounds"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 18, name_to_server: None, name_to_client: Some("GivePlayerMoney"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 19, name_to_server: None, name_to_client: Some("SetPlayerFacingAngle"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 20, name_to_server: None, name_to_client: Some("ResetPlayerMoney"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 21, name_to_server: None, name_to_client: Some("ResetPlayerWeapons"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 22, name_to_server: None, name_to_client: Some("GivePlayerWeapon"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    // -- ID 23: C→S saja ---------------------------------------------------
    RpcEntry { id: 23, name_to_server: Some("OnPlayerClickPlayer"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 24, name_to_server: None, name_to_client: Some("SetVehicleParams"), direction: RpcDirection::ToClient, send_helper_037: "S+ST2 ×2", send_helper_03dl: "S+ST2 ×2", format_status: OBS, reference: "W7-1: u16+16B params TERAMATI (core 0x8158710)" },
    // -- ID 25/54: C→S, TERAMATI server ------------------------------------
    RpcEntry { id: 25, name_to_server: Some("PlayerConnect"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §4.1 (H-03/D-21: urutan INFERENSI utk SA-MP asli)" },
    RpcEntry { id: 26, name_to_server: Some("OnPlayerEnterVehicle"), name_to_client: Some("EnterVehicle"), direction: RpcDirection::Both, send_helper_037: "ST ×1", send_helper_03dl: "ST ×1", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2" },
    RpcEntry { id: 27, name_to_server: Some("OnPlayerSelectObject"), name_to_client: Some("PlayerBeginObjectSelect"), direction: RpcDirection::Both, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2" },
    RpcEntry { id: 28, name_to_server: None, name_to_client: Some("PlayerCancelObjectEdit"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 29, name_to_server: None, name_to_client: Some("SetPlayerTime"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 30, name_to_server: None, name_to_client: Some("TogglePlayerClock"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 31, name_to_server: None, name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: UNP, reference: "protocol-rpc.md §2.1 (B-3: nama + format BELUM)" },
    RpcEntry { id: 32, name_to_server: None, name_to_client: Some("PlayerStreamIn"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §5.1 (TERAMATI varian DL)" },
    RpcEntry { id: 33, name_to_server: None, name_to_client: Some("SetPlayerShopName"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 34, name_to_server: None, name_to_client: Some("SetPlayerSkillLevel"), direction: RpcDirection::ToClient, send_helper_037: "S+ST ×2", send_helper_03dl: "S+ST ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 35, name_to_server: None, name_to_client: Some("SetPlayerDrunkLevel"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 36, name_to_server: None, name_to_client: Some("PlayerShowTextLabel"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: PAR, reference: "protocol-rpc.md §3.2 (WriteCompressedStr BELUM)" },
    RpcEntry { id: 37, name_to_server: None, name_to_client: Some("DisableCheckpoint"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    // 38: selisih §6 — client-registered, TIDAK PERNAH dikirim server (§6.1/§6.2 H-1/H-2/H-3).
    RpcEntry { id: 38, name_to_server: None, name_to_client: Some("SetRaceCheckpoint"), direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "W7-1: TERAMATI dikirim (update 0x80d71a0)" },
    RpcEntry { id: 39, name_to_server: None, name_to_client: Some("DisableRaceCheckpoint"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 40, name_to_server: None, name_to_client: Some("PlayerClose"), direction: RpcDirection::ToClient, send_helper_037: "BC ×1", send_helper_03dl: "BC ×1", format_status: OBS, reference: "protocol-rpc.md §4.8 (+helper RPC-40 ×2; state 1 vs 2 BELUM)" },
    RpcEntry { id: 41, name_to_server: None, name_to_client: Some("PlayAudioStreamForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 42, name_to_server: None, name_to_client: Some("StopAudioStreamForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 43, name_to_server: None, name_to_client: Some("RemoveBuildingForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 44, name_to_server: None, name_to_client: Some("CreateObject"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "W7-1: attachment bersyarat + ekor material TERAMATI (0x80d2880/0x80d24e0)" },
    RpcEntry { id: 45, name_to_server: None, name_to_client: Some("SetObjectPosition"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: MIS, reference: "protocol-rpc.md §3.2 (B-4: selisih 1 field)" },
    RpcEntry { id: 46, name_to_server: None, name_to_client: Some("SetObjectRotation"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 47, name_to_server: None, name_to_client: Some("DestroyObject"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 48, name_to_server: None, name_to_client: Some("SetPlayerVirtualWorld"), direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §5.3 (TERAMATI varian DL; trik +1/-1 D-30 JANGAN)" },
    RpcEntry { id: 50, name_to_server: Some("PlayerRequestCommandMessage"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1 (Koreksi 1: C→S-only, BUKAN dual)" },
    RpcEntry { id: 52, name_to_server: Some("PlayerSpawn"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 53, name_to_server: Some("OnPlayerDeath"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 54, name_to_server: Some("NPCConnect"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §4.2 (TERAMATI server)" },
    RpcEntry { id: 55, name_to_server: None, name_to_client: Some("SendDeathMessage"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 56, name_to_server: None, name_to_client: Some("SetPlayerMapIcon"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 57, name_to_server: None, name_to_client: Some("RemoveVehicleComponent"), direction: RpcDirection::ToClient, send_helper_037: "S+ST2 ×2", send_helper_03dl: "S+ST2 ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 58, name_to_server: None, name_to_client: Some("PlayerHideTextLabel"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 59, name_to_server: None, name_to_client: Some("SetPlayerChatBubble"), direction: RpcDirection::ToClient, send_helper_037: "ST ×1", send_helper_03dl: "ST ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 60, name_to_server: None, name_to_client: Some("SendGameTimeUpdate"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 61, name_to_server: None, name_to_client: Some("ShowDialog"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: PAR, reference: "protocol-rpc.md §3.2 (body terkompresi BELUM dipetakan)" },
    RpcEntry { id: 62, name_to_server: Some("OnPlayerDialogResponse"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 63, name_to_server: None, name_to_client: Some("PlayerDestroyPickup"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    // 64: selisih §6 — tanpa struct NetCode, tidak pernah dikirim.
    RpcEntry { id: 64, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "—", format_status: UNP, reference: "protocol-rpc.md §6 (selisih; nama + format BELUM)" },
    RpcEntry { id: 65, name_to_server: None, name_to_client: Some("LinkVehicleToInterior"), direction: RpcDirection::ToClient, send_helper_037: "ST2 ×1", send_helper_03dl: "ST2 ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 66, name_to_server: None, name_to_client: Some("SetPlayerArmour"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 67, name_to_server: None, name_to_client: Some("SetPlayerArmedWeapon"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 68, name_to_server: None, name_to_client: Some("SetSpawnInfo"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §5.4 (TERAMATI varian DL; Unknown1=padding tak terpakai, Fase 6)" },
    RpcEntry { id: 69, name_to_server: None, name_to_client: Some("SetPlayerTeam"), direction: RpcDirection::ToClient, send_helper_037: "BC ×1", send_helper_03dl: "BC ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 70, name_to_server: None, name_to_client: Some("PutPlayerInVehicle"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 71, name_to_server: None, name_to_client: Some("RemovePlayerFromVehicle"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 72, name_to_server: None, name_to_client: Some("SetPlayerColor"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 73, name_to_server: None, name_to_client: Some("SendGameText"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 74, name_to_server: None, name_to_client: Some("ForcePlayerClassSelection"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 75, name_to_server: None, name_to_client: Some("AttachObjectToPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S+ST ×2", send_helper_03dl: "S+ST ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 76, name_to_server: None, name_to_client: Some("PlayerInitMenu"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "W7-1: struktur menu penuh TERAMATI (init 0x80b33e0)" },
    RpcEntry { id: 77, name_to_server: None, name_to_client: Some("PlayerShowMenu"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 78, name_to_server: None, name_to_client: Some("PlayerHideMenu"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 79, name_to_server: None, name_to_client: Some("CreateExplosion"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 80, name_to_server: None, name_to_client: Some("ShowPlayerNameTagForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 81, name_to_server: None, name_to_client: Some("AttachCameraToObject"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 82, name_to_server: None, name_to_client: Some("InterpolateCamera"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 83, name_to_server: Some("OnPlayerSelectTextDraw"), name_to_client: Some("PlayerBeginTextDrawSelect"), direction: RpcDirection::Both, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2" },
    RpcEntry { id: 84, name_to_server: None, name_to_client: Some("SetPlayerObjectMaterial"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "W7-1: dua varian Default/Text TERAMATI (0x80ee2c0/0x80ee740)" },
    RpcEntry { id: 85, name_to_server: None, name_to_client: Some("StopFlashGangZone"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 86, name_to_server: None, name_to_client: Some("ApplyPlayerAnimation"), direction: RpcDirection::ToClient, send_helper_037: "S+ST ×2", send_helper_03dl: "S+ST ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 87, name_to_server: None, name_to_client: Some("ClearPlayerTasks"), direction: RpcDirection::ToClient, send_helper_037: "S+ST ×2", send_helper_03dl: "S+ST ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 88, name_to_server: None, name_to_client: Some("SetPlayerSpecialAction"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 89, name_to_server: None, name_to_client: Some("SetPlayerFightingStyle"), direction: RpcDirection::ToClient, send_helper_037: "S+ST ×2", send_helper_03dl: "S+ST ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 90, name_to_server: None, name_to_client: Some("SetPlayerVelocity"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 91, name_to_server: None, name_to_client: Some("SetVehicleVelocity"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "R2a/W7: u8 disc + 3xf32 TERAMATI (0x80f19d0/0x80f1b40 03DL, 0x80e60c0/0x80e6230 037)" },
    // 92: selisih §6 — tanpa struct NetCode, tidak pernah dikirim.
    RpcEntry { id: 92, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "—", format_status: UNP, reference: "protocol-rpc.md §6 (selisih; nama + format BELUM)" },
    RpcEntry { id: 93, name_to_server: None, name_to_client: Some("SendClientMessage"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×3", send_helper_03dl: "BC+S ×3", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 94, name_to_server: None, name_to_client: Some("SetPlayerWorldTime"), direction: RpcDirection::ToClient, send_helper_037: "BC ×1", send_helper_03dl: "BC ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 95, name_to_server: None, name_to_client: Some("PlayerCreatePickup"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: MIS, reference: "protocol-rpc.md §3.2 (B-4: client 1R+1B vs open.mp 6 field)" },
    RpcEntry { id: 96, name_to_server: Some("SCMEvent"), name_to_client: Some("SCMEvent"), direction: RpcDirection::Both, send_helper_037: "ST+ST2 ×4", send_helper_03dl: "ST+ST2 ×4", format_status: OBS, reference: "R2a/W7: i16+i32 type+i32 vid+i32+i32 TERAMATI (core 0x8158260/0x8157da0/0x8158480)" },
    RpcEntry { id: 97, name_to_server: None, name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: UNP, reference: "protocol-rpc.md §2.1 (B-3: nama + format BELUM)" },
    // 98: selisih §6 — tanpa struct NetCode, tidak pernah dikirim.
    RpcEntry { id: 98, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "—", format_status: UNP, reference: "protocol-rpc.md §6 (selisih; nama + format BELUM)" },
    RpcEntry { id: 99, name_to_server: None, name_to_client: Some("MoveObject"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 101, name_to_server: Some("PlayerRequestChatMessage"), name_to_client: Some("PlayerChatMessage"), direction: RpcDirection::Both, send_helper_037: "BC+S ×5", send_helper_03dl: "BC+S ×5", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2" },
    RpcEntry { id: 102, name_to_server: None, name_to_client: None, direction: RpcDirection::Both, send_helper_037: "direct", send_helper_03dl: "direct", format_status: UNP, reference: "protocol-rpc.md §2.1/§3.3 (B-3/B-5: BELUM kedua arah; bulk client ambigu)" },
    RpcEntry { id: 103, name_to_server: Some("ClientCheck"), name_to_client: Some("ClientCheck"), direction: RpcDirection::Both, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2" },
    RpcEntry { id: 104, name_to_server: None, name_to_client: Some("EnableStuntBonusForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 105, name_to_server: None, name_to_client: Some("PlayerTextDrawSetString"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 106, name_to_server: Some("SetVehicleDamageStatus"), name_to_client: Some("SetVehicleDamageStatus"), direction: RpcDirection::Both, send_helper_037: "ST2 ×1", send_helper_03dl: "ST2 ×1", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2 (satu-satunya dua arah simetris)" },
    // 107: selisih §6 — ada struct NetCode, tidak pernah dikirim (H-1/H-2/H-3).
    RpcEntry { id: 107, name_to_server: None, name_to_client: Some("SetCheckpoint"), direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "W7-1: TERAMATI dikirim (update 0x80d6e00)" },
    RpcEntry { id: 108, name_to_server: None, name_to_client: Some("ShowGangZone"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    // 111: selisih §6 — ada struct NetCode, tidak pernah dikirim.
    RpcEntry { id: 111, name_to_server: None, name_to_client: Some("ToggleWidescreen"), direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "W7-1: TERAMATI dikirim (update 0x80d6e00)" },
    RpcEntry { id: 112, name_to_server: None, name_to_client: Some("PlayCrimeReport"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 113, name_to_server: None, name_to_client: Some("SetPlayerAttachedObject"), direction: RpcDirection::ToClient, send_helper_037: "S+ST ×5", send_helper_03dl: "S+ST ×5", format_status: OBS, reference: "protocol-rpc.md §5.5 (TERAMATI varian Create=true; 3× single + 2× streamed)" },
    RpcEntry { id: 115, name_to_server: Some("OnPlayerGiveTakeDamage"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1 (Koreksi 1: C→S-only, BUKAN dual)" },
    RpcEntry { id: 116, name_to_server: Some("OnPlayerEditAttachedObject"), name_to_client: Some("PlayerBeginAttachedObjectEdit"), direction: RpcDirection::Both, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2" },
    RpcEntry { id: 117, name_to_server: Some("OnPlayerEditObject"), name_to_client: Some("PlayerBeginObjectEdit"), direction: RpcDirection::Both, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2" },
    RpcEntry { id: 118, name_to_server: Some("OnPlayerInteriorChange"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 119, name_to_server: Some("OnPlayerClickMap"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 120, name_to_server: None, name_to_client: Some("HideGangZone"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×3", send_helper_03dl: "BC+S ×3", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 121, name_to_server: None, name_to_client: Some("FlashGangZone"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 122, name_to_server: None, name_to_client: Some("StopObject"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×4", send_helper_03dl: "BC+S ×4", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 123, name_to_server: None, name_to_client: Some("SetVehiclePlate"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 124, name_to_server: None, name_to_client: Some("TogglePlayerSpectating"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    // 125: selisih §6 — tanpa struct NetCode, TANPA-PAYLOAD di client, tidak pernah dikirim.
    RpcEntry { id: 125, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "—", format_status: UNP, reference: "protocol-rpc.md §6 (selisih; nama BELUM)" },
    RpcEntry { id: 126, name_to_server: None, name_to_client: Some("PlayerSpectatePlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 127, name_to_server: None, name_to_client: Some("PlayerSpectateVehicle"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 128, name_to_server: Some("PlayerRequestClass"), name_to_client: Some("PlayerRequestClassResponse"), direction: RpcDirection::Both, send_helper_037: "direct", send_helper_03dl: "direct", format_status: OBS, reference: "phase4/worker1 §4 (TERAMATI: req u32 classid; S→C u8 selectable + spawn block 46/50B; ch0/rel8; Unknown1 = byte stack tak terinisialisasi)" },
    RpcEntry { id: 129, name_to_server: Some("PlayerRequestSpawn"), name_to_client: Some("PlayerRequestSpawnResponse"), direction: RpcDirection::Both, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "phase4/worker1 §4 (TERAMATI: request-response u8 Allow ch0/rel8; native SpawnPlayer u32 2 ch2/rel9)" },
    RpcEntry { id: 130, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "direct ×2", send_helper_03dl: "direct ×2", format_status: OBS, reference: "protocol-rpc.md §4.3 (reject 1 byte; padanan numerik NewConnectionResult BELUM D-23)" },
    RpcEntry { id: 131, name_to_server: Some("OnPlayerPickUpPickup"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 132, name_to_server: Some("OnPlayerSelectedMenuRow"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 133, name_to_server: None, name_to_client: Some("SetPlayerWantedLevel"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 134, name_to_server: None, name_to_client: Some("PlayerShowTextDraw"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×3", send_helper_03dl: "BC+S ×3", format_status: PAR, reference: "protocol-rpc.md §3.2 (~20 field, BELUM dipetakan)" },
    RpcEntry { id: 135, name_to_server: None, name_to_client: Some("PlayerHideTextDraw"), direction: RpcDirection::ToClient, send_helper_037: "S ×3", send_helper_03dl: "S ×3", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 136, name_to_server: Some("VehicleDeath"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 137, name_to_server: None, name_to_client: Some("PlayerJoin"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 138, name_to_server: None, name_to_client: Some("PlayerQuit"), direction: RpcDirection::ToClient, send_helper_037: "BC ×1", send_helper_03dl: "BC ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 139, name_to_server: None, name_to_client: Some("PlayerInit"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2 (16/2/11 cocok persis)" },
    RpcEntry { id: 140, name_to_server: Some("OnPlayerExitedMenu"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 144, name_to_server: None, name_to_client: Some("RemovePlayerMapIcon"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 145, name_to_server: None, name_to_client: Some("SetPlayerAmmo"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 146, name_to_server: None, name_to_client: Some("SetPlayerGravity"), direction: RpcDirection::ToClient, send_helper_037: "BC ×1", send_helper_03dl: "BC ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 147, name_to_server: None, name_to_client: Some("SetVehicleHealth"), direction: RpcDirection::ToClient, send_helper_037: "ST2 ×1", send_helper_03dl: "ST2 ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 148, name_to_server: None, name_to_client: Some("AttachTrailer"), direction: RpcDirection::ToClient, send_helper_037: "ST2 ×1", send_helper_03dl: "ST2 ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 149, name_to_server: None, name_to_client: Some("DetachTrailer"), direction: RpcDirection::ToClient, send_helper_037: "ST2 ×1", send_helper_03dl: "ST2 ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    // 150: selisih §6 — tanpa struct NetCode, tidak pernah dikirim.
    RpcEntry { id: 150, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "—", format_status: UNP, reference: "protocol-rpc.md §6 (selisih; nama + format BELUM)" },
    RpcEntry { id: 151, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "direct", send_helper_03dl: "direct", format_status: UNP, reference: "protocol-rpc.md §3.3 (B-5: direct-only, tanpa struct NetCode)" },
    RpcEntry { id: 152, name_to_server: None, name_to_client: Some("SetPlayerWeather"), direction: RpcDirection::ToClient, send_helper_037: "BC+S ×2", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 153, name_to_server: None, name_to_client: Some("SetPlayerSkin"), direction: RpcDirection::ToClient, send_helper_037: "S+ST ×2", send_helper_03dl: "S+ST ×2", format_status: OBS, reference: "protocol-rpc.md §5.7 (TERAMATI varian DL; 1× single + 1× streamed)" },
    RpcEntry { id: 154, name_to_server: Some("OnPlayerExitVehicle"), name_to_client: Some("ExitVehicle"), direction: RpcDirection::Both, send_helper_037: "ST ×1", send_helper_03dl: "ST ×1", format_status: OBS, reference: "protocol-rpc.md §2.3/§3.2" },
    RpcEntry { id: 155, name_to_server: Some("OnPlayerRequestScoresAndPings"), name_to_client: Some("SendPlayerScoresAndPings"), direction: RpcDirection::Both, send_helper_037: "direct", send_helper_03dl: "direct", format_status: OBS, reference: "phase4/worker1 §3 (TERAMATI: entri u16/i32/i32 + trailing u16 count; rate-limit 1999 ms; ch0/rel8)" },
    RpcEntry { id: 156, name_to_server: None, name_to_client: Some("SetPlayerInterior"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 157, name_to_server: None, name_to_client: Some("SetPlayerCameraPosition"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 158, name_to_server: None, name_to_client: Some("SetPlayerCameraLookAt"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 159, name_to_server: None, name_to_client: Some("SetVehiclePosition"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 160, name_to_server: None, name_to_client: Some("SetVehicleZAngle"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 161, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: MIS, reference: "protocol-rpc.md §3.2 (B-4: client 3 field, tanpa struct NetCode)" },
    RpcEntry { id: 162, name_to_server: None, name_to_client: Some("SetPlayerCameraBehindPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 163, name_to_server: None, name_to_client: Some("PlayerStreamOut"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 164, name_to_server: None, name_to_client: Some("StreamInVehicle"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "W7-1: bulk 40+23 TERAMATI (pengirim 0x8158ce0/0x814cd70)" },
    RpcEntry { id: 165, name_to_server: None, name_to_client: Some("StreamOutVehicle"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 166, name_to_server: None, name_to_client: Some("PlayerDeath"), direction: RpcDirection::ToClient, send_helper_037: "BC ×1", send_helper_03dl: "BC ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 167, name_to_server: None, name_to_client: Some("DisableRemoteVehicleCollisions"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 168, name_to_server: Some("OnPlayerCameraTarget"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 169, name_to_server: None, name_to_client: None, direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: UNP, reference: "protocol-rpc.md §3.2 (B-5: tanpa struct NetCode)" },
    RpcEntry { id: 170, name_to_server: None, name_to_client: Some("SetPlayerCameraTargeting"), direction: RpcDirection::ToClient, send_helper_037: "S ×2", send_helper_03dl: "S ×2", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 171, name_to_server: None, name_to_client: Some("ShowActorForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §5.8 (TERAMATI varian DL)" },
    RpcEntry { id: 172, name_to_server: None, name_to_client: Some("HideActorForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 173, name_to_server: None, name_to_client: Some("ApplyActorAnimationForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 174, name_to_server: None, name_to_client: Some("ClearActorAnimationsForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 175, name_to_server: None, name_to_client: Some("SetActorFacingAngleForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 176, name_to_server: None, name_to_client: Some("SetActorPosForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 177, name_to_server: Some("OnPlayerDamageActor"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §2.1" },
    RpcEntry { id: 178, name_to_server: None, name_to_client: Some("SetActorHealthForPlayer"), direction: RpcDirection::ToClient, send_helper_037: "S ×1", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §3.2" },
    RpcEntry { id: 179, name_to_server: None, name_to_client: Some("ModelRequest"), direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "BC+S ×2", format_status: OBS, reference: "protocol-rpc.md §4.4 (TERAMATI penuh, 3 arah)" },
    RpcEntry { id: 180, name_to_server: None, name_to_client: Some("RemoveCustomModel"), direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "BC ×1", format_status: OBS, reference: "phase4/worker1 §2 A-02 (TERAMATI: 33B u32 idx|u8 type|7×u32; ch2; nama INFERENSI open.mp; dead code di R1 — finder tanpa caller)" },
    RpcEntry { id: 181, name_to_server: Some("RequestDFF"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §4.5 (TERAMATI server)" },
    RpcEntry { id: 182, name_to_server: Some("RequestTXD"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §4.5 (TERAMATI server)" },
    RpcEntry { id: 183, name_to_server: None, name_to_client: Some("ModelUrl"), direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "S ×6", format_status: OBS, reference: "phase4/worker1 §2 A-01 (TERAMATI: arg-id 0 fail/6001, 1 chunk, 2 verify, 5 StartDownload, 6 redirect URL mentah; ch5)" },
    RpcEntry { id: 184, name_to_server: Some("FinishDownload"), name_to_client: None, direction: RpcDirection::ToServer, send_helper_037: "—", send_helper_03dl: "—", format_status: OBS, reference: "protocol-rpc.md §4.6 (TERAMATI server; tanpa payload dibaca)" },
    RpcEntry { id: 185, name_to_server: None, name_to_client: Some("DownloadCompleted"), direction: RpcDirection::ToClient, send_helper_037: "—", send_helper_03dl: "S ×1", format_status: OBS, reference: "protocol-rpc.md §4.6 (TERAMATI; payload kosong)" },
];

/// Cari entri RPC berdasarkan ID; `None` bila ID tidak ada di tabel
/// (mis. 0–10, 49, 51, 100, 109, 110, 114, 141–143, 186+).
pub fn lookup_rpc(id: u8) -> Option<&'static RpcEntry> {
    RPC_TABLE.iter().find(|e| e.id == id)
}

/// Jumlah entri tabel gabungan: 166 (137 S→C terkirim + 8 selisih §6 + 21 C→S-only).
pub const RPC_TABLE_LEN: usize = 166;

/// Jumlah ID C→S terdaftar: 32 (037) / 35 (03DL).
pub fn count_to_server_03dl() -> usize {
    RPC_TABLE
        .iter()
        .filter(|e| e.direction != RpcDirection::ToClient)
        .count()
}

/// Jumlah ID S→C distinct: 132 (037) / 137 (03DL).
pub fn count_to_client_037() -> usize {
    RPC_TABLE
        .iter()
        .filter(|e| e.send_helper_037 != "—")
        .count()
}

/// Jumlah ID S→C distinct 03DL.
pub fn count_to_client_03dl() -> usize {
    RPC_TABLE
        .iter()
        .filter(|e| e.send_helper_03dl != "—")
        .count()
}

// ---------------------------------------------------------------------------
// Error + stub eksplisit
// ---------------------------------------------------------------------------

/// Error encode/decode RPC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RpcError {
    /// RPC dikenali tabelnya tetapi formatnya BELUM BOLEH diimplementasikan
    /// sebagai fakta — stub eksplisit (`protocol-rpc.md` §8.3).
    /// `status` = status format dari tabel; `reference` = rujukan D-xx/B-xx.
    Unimplemented {
        id: u8,
        status: FormatStatus,
        reference: &'static str,
    },
    /// Payload terpotong — tidak cukup byte untuk semua field.
    Truncated {
        id: u8,
    },
    /// ID tidak ada di tabel RPC sama sekali.
    UnknownId(u8),
    /// Material RPC 44 varian Text memakai `WriteCompressedStr` yang
    /// mekanismenya BELUM TERBUKTI (`protocol-rpc.md` §1.3).
    CompressedStringUnproven,
}

/// Bangun stub eksplisit untuk satu ID: `Err(Unimplemented { id, status,
///
/// reference })` dari tabel, atau `Err(UnknownId)` bila ID tidak dikenal.
/// Dipakai crate 2+ untuk semua ID tanpa encoder typed.
pub fn unimplemented_rpc(id: u8) -> RpcError {
    match lookup_rpc(id) {
        Some(e) => RpcError::Unimplemented {
            id,
            status: e.format_status,
            reference: e.reference,
        },
        None => RpcError::UnknownId(id),
    }
}

/// Apakah ID ini punya encoder/decoder typed di crate ini (bukan stub)?
pub fn is_rpc_implemented(id: u8) -> bool {
    matches!(
        id,
        25 | 32 | 40 | 44 | 48 | 54 | 68 | 113 | 128 | 129 | 130 | 153 | 155 | 171 | 179 | 180
            | 181 | 182 | 183 | 184 | 185
    )
}

// ---------------------------------------------------------------------------
// FileType artwork
// ---------------------------------------------------------------------------

/// fileType artwork: 1 = DFF, 2 = TXD (TERAMATI dari client `D070`/`DBD0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    /// 1 — model DFF.
    Dff,
    /// 2 — tekstur TXD.
    Txd,
    /// Nilai lain (BELUM TERBUKTI pemakaiannya).
    Unknown(u8),
}

impl FileType {
    pub fn from_u8(v: u8) -> FileType {
        match v {
            1 => FileType::Dff,
            2 => FileType::Txd,
            other => FileType::Unknown(other),
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            FileType::Dff => 1,
            FileType::Txd => 2,
            FileType::Unknown(v) => v,
        }
    }
}

/// ID u16 "invalid" (sentinel) untuk attachment/ID yang tidak ada.
/// Nilai `0xFFFF` adalah konvensi SA-MP — **INFERENSI**: SDK open.mp
/// (submodule kosong di clone) tidak memuat nilainya; yang TERAMATI dari
/// sisi server hanyalah pemakaian sentinel u16 `0xFFFF` di
/// `protocol-report.md` (mis. `u16 != 0xFFFF`, NetworkID `0xFFFFFFFF`).
pub const INVALID_ID_U16: u16 = 0xFFFF;

// ---------------------------------------------------------------------------
// RPC 25 PlayerConnect (C→S) — §4.1
// ---------------------------------------------------------------------------

/// RPC 25 PlayerConnect — 8 field di wire (`protocol-rpc.md` §4.1).
///
/// **INFERENSI (H-03/D-21):** urutan ini dari open.mp `core.hpp`; belum
/// dicocokkan bit-per-bit dengan handler 25 samp.dll (client tidak
/// mendaftarkan handler receive untuk 25 — tidak ada pola ReadBits client).
/// Field #6 dan #7 berbagi SATU u32 di wire: `is_using_official_client` =
/// keberhasilan baca u32 itu, `omp_version` = nilainya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerConnect {
    /// #0 VersionNumber u32 — 4057 (0.3.7) / 4062 (0.3DL).
    pub version: u32,
    /// #1 Modded u8 — harus == byte `[serverObj+0x6b]` (= 1) di gate.
    pub modded: u8,
    /// #2 Name DynStr8 — valid 3..24 (gate crate 2).
    pub name: Vec<u8>,
    /// #3 ChallengeResponse u32 — gate: `(challenge ^ version) == token`.
    pub challenge_response: u32,
    /// #4 Key DynStr8 = serial (string hex).
    pub key: Vec<u8>,
    /// #5 VersionString DynStr8.
    pub version_string: Vec<u8>,
    /// #6 IsUsingOfficialClient — keberhasilan baca u32 ke-8.
    pub is_using_official_client: bool,
    /// #7 OmpVersion — nilai u32 yang sama dengan #6.
    pub omp_version: u32,
}

/// Versi client yang diterima gate: 4057 (0.3.7) / 4062 (0.3DL) — TERAMATI (H-01).
pub const CLIENT_VERSION_037: u32 = 4057;
/// 4062 desimal = `0xFDE` — sama dengan konstanta challenge client (H-02).
pub const CLIENT_VERSION_03DL: u32 = 4062;

/// Token challenge: `challenge ^ versi == token server` (TERAMATI, H-02).
pub fn auth_token(challenge: u32, version: u32) -> u32 {
    challenge ^ version
}

impl PlayerConnect {
    /// Decode dari BitStream (urutan baca open.mp `core.hpp`).
    /// Field #0–#5 wajib; u32 ke-8 opsional (tidak ada → false/0).
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        let version = bs.read_u32()?;
        let modded = bs.read_u8()?;
        let name = bs.read_dyn_str8()?;
        let challenge_response = bs.read_u32()?;
        let key = bs.read_dyn_str8()?;
        let version_string = bs.read_dyn_str8()?;
        let (is_using_official_client, omp_version) = match bs.read_u32() {
            Some(v) => (true, v),
            None => (false, 0),
        };
        Some(Self {
            version,
            modded,
            name,
            challenge_response,
            key,
            version_string,
            is_using_official_client,
            omp_version,
        })
    }

    /// Encode ke BitStream (urutan tulis yang sama — untuk harness/vektor).
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u32(self.version);
        bs.write_u8(self.modded);
        bs.write_dyn_str8(&self.name);
        bs.write_u32(self.challenge_response);
        bs.write_dyn_str8(&self.key);
        bs.write_dyn_str8(&self.version_string);
        bs.write_u32(self.omp_version);
    }

    /// Nama sebagai string (lossy — nama SA-MP valid adalah ASCII).
    pub fn name_string(&self) -> String {
        String::from_utf8_lossy(&self.name).into_owned()
    }
}

// ---------------------------------------------------------------------------
// RPC 54 NPCConnect (C→S) — §4.2
// ---------------------------------------------------------------------------

/// RPC 54 NPCConnect — 4 field (`protocol-rpc.md` §4.2, TERAMATI server).
/// Tanpa serial (`Key`) dan tanpa `VersionString` — open.mp mengisi
/// `VersionString = "npc"` dan serial kosong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcConnect {
    /// #0 VersionNumber u32.
    pub version: u32,
    /// #1 Modded u8.
    pub modded: u8,
    /// #2 Name DynStr8.
    pub name: Vec<u8>,
    /// #3 ChallengeResponse u32.
    pub challenge_response: u32,
}

impl NpcConnect {
    /// Decode dari BitStream.
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        Some(Self {
            version: bs.read_u32()?,
            modded: bs.read_u8()?,
            name: bs.read_dyn_str8()?,
            challenge_response: bs.read_u32()?,
        })
    }

    /// Encode ke BitStream (urutan tulis yang sama).
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u32(self.version);
        bs.write_u8(self.modded);
        bs.write_dyn_str8(&self.name);
        bs.write_u32(self.challenge_response);
    }
}

// ---------------------------------------------------------------------------
// RPC 130 reject (S→C) — §4.3
// ---------------------------------------------------------------------------

/// Reason RPC 130 (TERAMATI, §4.3) — arti per kode, BUKAN nama enum
/// `NewConnectionResult` (padanan numerik enum itu BELUM TERBUKTI, D-23).
/// **B-1: reason 4 JANGAN diartikan "banned"** — polaritas vtable+0x104
/// (ban check) vs cabang reason 4 BERTENTANGAN; nama di bawah netral.
pub const REJECT_REASON_VERSION_MISMATCH: u8 = 1;
/// Nama invalid / duplikat / panjang di luar 3..24.
pub const REJECT_REASON_INVALID_NAME: u8 = 2;
/// Modded mismatch (`Modded != [serverObj+0x6b]` = 1).
pub const REJECT_REASON_MODDED_MISMATCH: u8 = 3;
/// Penuh / cek vtable+0x104 gagal / index > 1000 / (NPC) `npcCount >= maxnpc`.
/// Arti "banned" untuk kode ini BELUM TERBUKTI (B-1) — jangan dikunci.
pub const REJECT_REASON_SLOT_OR_CHECK: u8 = 4;

/// Encode RPC 130: 1 byte reason (WriteBits 8 bit, §4.3).
/// `reason` 1–4 per §4.3; nilai di luar itu ditulis apa adanya (biner
/// tidak memvalidasi di titik ini — gate adalah tanggung jawab caller).
pub fn encode_connection_reject(reason: u8) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u8(reason);
    bs
}

/// Decode RPC 130: 1 byte reason.
pub fn decode_connection_reject(bs: &mut BitStream) -> Option<u8> {
    bs.read_u8()
}

// ---------------------------------------------------------------------------
// RPC 179 ModelRequest (S→C, 03DL) — §4.4
// ---------------------------------------------------------------------------

/// RPC 179 ModelRequest — 12 field, TERAMATI penuh (validasi silang 3 arah).
/// Pola bit `[32,32,8,32,32,32,32,32,32,32,8,8]` = 39 byte payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelRequest {
    /// #0 poolID u32.
    pub pool_id: u32,
    /// #1 Count i32.
    pub count: i32,
    /// #2 type u8.
    pub model_type: u8,
    /// #3 virtualWorld i32.
    pub virtual_world: i32,
    /// #4 baseId i32.
    pub base_id: i32,
    /// #5 newId i32.
    pub new_id: i32,
    /// #6 dffChecksum u32 (CRC32 file).
    pub dff_checksum: u32,
    /// #7 txdChecksum u32 (CRC32 file).
    pub txd_checksum: u32,
    /// #8 dffSize u32.
    pub dff_size: u32,
    /// #9 txdSize u32.
    pub txd_size: u32,
    /// #10 timeOn u8.
    pub time_on: u8,
    /// #11 timeOff u8.
    pub time_off: u8,
}

impl ModelRequest {
    /// Decode dari BitStream (urutan baca handler `0x11D80` samp.dll).
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        Some(Self {
            pool_id: bs.read_u32()?,
            count: bs.read_i32()?,
            model_type: bs.read_u8()?,
            virtual_world: bs.read_i32()?,
            base_id: bs.read_i32()?,
            new_id: bs.read_i32()?,
            dff_checksum: bs.read_u32()?,
            txd_checksum: bs.read_u32()?,
            dff_size: bs.read_u32()?,
            txd_size: bs.read_u32()?,
            time_on: bs.read_u8()?,
            time_off: bs.read_u8()?,
        })
    }

    /// Encode ke BitStream (urutan tulis open.mp `custommodels.hpp`).
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u32(self.pool_id);
        bs.write_i32(self.count);
        bs.write_u8(self.model_type);
        bs.write_i32(self.virtual_world);
        bs.write_i32(self.base_id);
        bs.write_i32(self.new_id);
        bs.write_u32(self.dff_checksum);
        bs.write_u32(self.txd_checksum);
        bs.write_u32(self.dff_size);
        bs.write_u32(self.txd_size);
        bs.write_u8(self.time_on);
        bs.write_u8(self.time_off);
    }
}

// ---------------------------------------------------------------------------
// RPC 181/182 RequestDFF/RequestTXD (C→S, 03DL) — §4.5
// ---------------------------------------------------------------------------

/// RPC 181 (DFF, type=1) / 182 (TXD, type=2): satu-satunya field = u32 checksum.
pub fn file_request_rpc_id(file_type: FileType) -> u8 {
    match file_type {
        FileType::Dff => 181,
        FileType::Txd => 182,
        FileType::Unknown(_) => 181, // pemanggil harus memakai Dff/Txd
    }
}

/// Encode payload 181/182: u32 checksum (32 bit).
pub fn encode_file_checksum_request(checksum: u32) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u32(checksum);
    bs
}

/// Decode payload 181/182: u32 checksum.
pub fn decode_file_checksum_request(bs: &mut BitStream) -> Option<u32> {
    bs.read_u32()
}

// ---------------------------------------------------------------------------
// RPC 184 FinishDownload (C→S) + RPC 185 DownloadCompleted (S→C) — §4.6
// ---------------------------------------------------------------------------

/// RPC 184: handler server TIDAK membaca payload apa pun (open.mp
/// `FinishDownload::read` mengembalikan `true` begitu saja).
/// Decode selalu `true` — payload diabaikan. (Sisi client mengirim 1 bit
/// true = byte `0x80`, samp.dll `0xD390`.)
pub fn decode_finish_download(_bs: &mut BitStream) -> bool {
    true
}

/// RPC 185 DownloadCompleted: payload **0 byte**.
pub fn encode_download_completed() -> BitStream {
    BitStream::new()
}

// ---------------------------------------------------------------------------
// RPC 40 PlayerClose (S→C) — §4.8
// ---------------------------------------------------------------------------

/// RPC 40 PlayerClose: payload **0 byte** (TERAMATI kedua sisi).
/// Arti pasti state 1 vs 2 di `0x80b7030` BELUM TERBUKTI — jangan dikunci.
pub fn encode_player_close() -> BitStream {
    BitStream::new()
}

// ---------------------------------------------------------------------------
// RPC 183 ModelFile (S→C, 03DL) — §4.7
// ---------------------------------------------------------------------------

/// RPC 183 varian StartDownload (arg 5, sisi server TERAMATI):
/// byte **5** + type u8 + CRC file u32. Dikirim file sender `0x80da050`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelFileStart {
    /// type: 1 = DFF, 2 = TXD.
    pub file_type: u8,
    /// CRC file (CRC DFF entri+`0x21f` / CRC TXD entri+`0x223`).
    pub crc: u32,
}

impl ModelFileStart {
    /// Encode: byte 5 + type + CRC.
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u8(5);
        bs.write_u8(self.file_type);
        bs.write_u32(self.crc);
    }

    /// Decode: byte pertama harus 5, lalu type + CRC.
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        let arg = bs.read_u8()?;
        if arg != 5 {
            return None;
        }
        Some(Self {
            file_type: bs.read_u8()?,
            crc: bs.read_u32()?,
        })
    }
}

/// RPC 183 varian ModelUrl/redirect (arg 6, **TERAMATI** Fase 4a A-01
/// — D-27 terjawab): byte **6** + fileType u8 + fileChecksum u32 +
/// downloadLink DynStr8. URL ditulis **mentah** (tanpa URI-encode —
/// beda dari open.mp yang memakai `httplib::encode_uri`), terpotong
/// 255 byte oleh DynStr8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelUrl {
    /// fileType u8 (0 dalam vektor M-05; 1 = DFF, 2 = TXD di jalur chunk).
    pub file_type: u8,
    /// fileChecksum u32.
    pub file_checksum: u32,
    /// downloadLink — byte mentah link (DynStr8).
    pub download_link: Vec<u8>,
}

impl ModelUrl {
    /// Encode: byte 6 + fileType + checksum + DynStr8 link.
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u8(6);
        bs.write_u8(self.file_type);
        bs.write_u32(self.file_checksum);
        bs.write_dyn_str8(&self.download_link);
    }

    /// Decode: byte pertama harus 6, lalu fileType + checksum + DynStr8.
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        let arg = bs.read_u8()?;
        if arg != 6 {
            return None;
        }
        Some(Self {
            file_type: bs.read_u8()?,
            file_checksum: bs.read_u32()?,
            download_link: bs.read_dyn_str8()?,
        })
    }
}

/// RPC 183 varian fail (arg 0, TERAMATI Fase 4a A-01): byte **0** +
/// u32 `6001` (kode error tetap). Dikirim bila file tidak bisa dibuka
/// atau ukuran 0.
pub const DOWNLOAD_FAIL_CODE: u32 = 6001;

/// Encode arg 0: byte 0 + u32 6001.
pub fn encode_download_fail(bs: &mut BitStream) {
    bs.write_u8(0);
    bs.write_u32(DOWNLOAD_FAIL_CODE);
}

/// RPC 183 varian chunk (arg 1, TERAMATI Fase 4a A-01):
/// `u8 1 | u8 more | u32 uncompressedSize | u32 pieceSize | bytes`.
/// `more` = 1 bila masih ada piece berikutnya (piece > 0xFFFF byte
/// dipecah; sesudah piece terakhir `more` = 0). Piece dikompresi
/// zlib (level 6) oleh file sender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadChunkPiece {
    /// 1 = masih ada piece berikutnya.
    pub more: u8,
    /// Ukuran data sebelum kompresi (uncompressedSize).
    pub uncompressed_size: u32,
    /// Byte piece terkompresi (pieceSize = panjangnya).
    pub piece: Vec<u8>,
}

impl DownloadChunkPiece {
    /// Encode: byte 1 + more + uncompressedSize + pieceSize + piece.
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u8(1);
        bs.write_u8(self.more);
        bs.write_u32(self.uncompressed_size);
        bs.write_u32(self.piece.len() as u32);
        bs.write_bytes(&self.piece);
    }

    /// Decode: byte pertama harus 1, lalu more + uncomp + pieceSize
    /// + pieceSize byte.
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        if bs.read_u8()? != 1 {
            return None;
        }
        let more = bs.read_u8()?;
        let uncompressed_size = bs.read_u32()?;
        let piece_size = bs.read_u32()? as usize;
        let mut piece = vec![0u8; piece_size];
        if !bs.read_bytes(&mut piece) {
            return None;
        }
        Some(Self {
            more,
            uncompressed_size,
            piece,
        })
    }
}

/// RPC 183 varian verify (arg 2, TERAMATI Fase 4a A-01): byte **2** +
/// u32 CRC. Dikirim sesudah unduhan selesai (client membalas RPC 184).
pub fn encode_download_verify(bs: &mut BitStream, crc: u32) {
    bs.write_u8(2);
    bs.write_u32(crc);
}

/// Satu pesan RPC 183 menurut arg-id (dispatch TERAMATI Fase 4a A-01).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadMessage {
    /// arg 0: fail + kode 6001.
    Fail,
    /// arg 1: piece chunk.
    Chunk(DownloadChunkPiece),
    /// arg 2: verify CRC.
    Verify(u32),
    /// arg 5: StartDownload.
    Start(ModelFileStart),
    /// arg 6: redirect URL.
    Redirect(ModelUrl),
    /// arg-id lain (tidak teramati dikirim server).
    Unknown(u8),
}

impl DownloadMessage {
    /// Encode sesuai arg-id varian.
    pub fn encode(&self, bs: &mut BitStream) {
        match self {
            DownloadMessage::Fail => encode_download_fail(bs),
            DownloadMessage::Chunk(c) => c.encode(bs),
            DownloadMessage::Verify(crc) => encode_download_verify(bs, *crc),
            DownloadMessage::Start(s) => s.encode(bs),
            DownloadMessage::Redirect(m) => m.encode(bs),
            DownloadMessage::Unknown(arg) => bs.write_u8(*arg),
        }
    }

    /// Decode: baca arg-id lalu dispatch.
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        let arg = bs.read_u8()?;
        Some(match arg {
            0 => {
                let _code = bs.read_u32()?;
                DownloadMessage::Fail
            }
            1 => {
                let more = bs.read_u8()?;
                let uncompressed_size = bs.read_u32()?;
                let piece_size = bs.read_u32()? as usize;
                let mut piece = vec![0u8; piece_size];
                if !bs.read_bytes(&mut piece) {
                    return None;
                }
                DownloadMessage::Chunk(DownloadChunkPiece {
                    more,
                    uncompressed_size,
                    piece,
                })
            }
            2 => DownloadMessage::Verify(bs.read_u32()?),
            5 => DownloadMessage::Start(ModelFileStart {
                file_type: bs.read_u8()?,
                crc: bs.read_u32()?,
            }),
            6 => DownloadMessage::Redirect(ModelUrl {
                file_type: bs.read_u8()?,
                file_checksum: bs.read_u32()?,
                download_link: bs.read_dyn_str8()?,
            }),
            other => DownloadMessage::Unknown(other),
        })
    }
}

// ---------------------------------------------------------------------------
// RPC fokus §5 — varian DL per open.mp
// ---------------------------------------------------------------------------

/// Jumlah skill level di RPC 32 — **INFERENSI**: bulk client 22 byte =
/// 11 × u16 (`protocol-rpc.md` §5.1). Nilai konstanta `NUM_SKILL_LEVELS`
/// tidak ada di tree lokal (SDK submodule kosong).
pub const NUM_SKILL_LEVELS: usize = 11;

/// RPC 32 PlayerStreamIn (S→C) — `core.hpp`, TERAMATI varian DL (§5.1).
/// Non-DL = 9 field tetap; DL menambah `custom_skin` (10 field + bulk 22).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerStreamIn {
    /// PlayerID u16.
    pub player_id: u16,
    /// Team u8.
    pub team: u8,
    /// Skin u32.
    pub skin: u32,
    /// CustomSkin u32 — hanya bila `is_dl`.
    pub custom_skin: u32,
    /// Pos VEC3.
    pub pos: [f32; 3],
    /// Angle f32.
    pub angle: f32,
    /// Colour RGBA u32.
    pub colour_rgba: u32,
    /// FightingStyle u8.
    pub fighting_style: u8,
    /// SkillLevel: 11 × u16 (bulk 22 byte).
    pub skill_level: [u16; NUM_SKILL_LEVELS],
    /// Varian DL (client 0.3DL) vs non-DL.
    pub is_dl: bool,
}

impl PlayerStreamIn {
    /// Encode per open.mp `PlayerStreamIn::write` (DL bila `is_dl`).
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u16(self.player_id);
        bs.write_u8(self.team);
        bs.write_u32(self.skin);
        if self.is_dl {
            bs.write_u32(self.custom_skin);
        }
        bs.write_vec3(self.pos);
        bs.write_f32(self.angle);
        bs.write_u32(self.colour_rgba);
        bs.write_u8(self.fighting_style);
        for s in self.skill_level {
            bs.write_u16(s);
        }
    }

    /// Decode (cermin encode; `is_dl` harus diketahui caller — client 0.3DL).
    pub fn decode(bs: &mut BitStream, is_dl: bool) -> Option<Self> {
        let player_id = bs.read_u16()?;
        let team = bs.read_u8()?;
        let skin = bs.read_u32()?;
        let custom_skin = if is_dl { bs.read_u32()? } else { 0 };
        let pos = bs.read_vec3()?;
        let angle = bs.read_f32()?;
        let colour_rgba = bs.read_u32()?;
        let fighting_style = bs.read_u8()?;
        let mut skill_level = [0u16; NUM_SKILL_LEVELS];
        for s in skill_level.iter_mut() {
            *s = bs.read_u16()?;
        }
        Some(Self {
            player_id,
            team,
            skin,
            custom_skin,
            pos,
            angle,
            colour_rgba,
            fighting_style,
            skill_level,
            is_dl,
        })
    }
}

/// Attachment RPC 44 CreateObject — `object.hpp`.
#[derive(Debug, Clone, PartialEq)]
pub enum ObjectAttachment {
    /// Tanpa attachment: kedua ID ditulis `INVALID_ID_U16` (0xFFFF).
    None,
    /// Attach ke vehicle: ID + offset + rotation + syncRotation.
    Vehicle {
        id: u16,
        offset: [f32; 3],
        rotation: [f32; 3],
        sync_rotation: u8,
    },
    /// Attach ke object: ID + offset + rotation + syncRotation.
    Object {
        id: u16,
        offset: [f32; 3],
        rotation: [f32; 3],
        sync_rotation: u8,
    },
}

/// Material RPC 44 varian Default — `object.hpp` `CreateObject::write`.
/// Varian Text memakai `WriteCompressedStr` (mekanisme BELUM TERBUKTI) dan
/// TIDAK didukung encode di sini → [`RpcError::CompressedStringUnproven`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMaterialDefault {
    /// Slot material (u8, indeks 0..MAX_OBJECT_MATERIAL_SLOTS).
    pub slot: u8,
    /// model u16.
    pub model: u16,
    /// textOrTXD DynStr8.
    pub text_or_txd: Vec<u8>,
    /// fontOrTexture DynStr8.
    pub font_or_texture: Vec<u8>,
    /// materialColour ABGR u32.
    pub colour_abgr: u32,
}

/// RPC 44 CreateObject (S→C) — layout TERAMATI stream-in
/// `0x80d2880` (Fase 7 W7-1): 13 field tetap + 7 field
/// attachment hanya bila salah satu attach ≠ 0xFFFF +
/// MaterialsCount u8 + entri material (maks 16).
#[derive(Debug, Clone, PartialEq)]
pub struct CreateObject {
    /// ObjectID u16.
    pub object_id: u16,
    /// ModelID i32, ditulis verbatim. Keputusan Fase 7
    /// W7-3 §2 (TERAMATI kedua binary): pengirim binary
    /// menulis ModelID apa adanya — substitusi
    /// `QUESTION_MARK_MODEL_ID` (18631) adalah perilaku
    /// open.mp murni; konstanta 18631 tidak ditemukan di
    /// binary 037/03DL sehingga substitusi itu DITOLAK.
    /// Substitusi base model custom untuk penonton 037
    /// hidup di jalur wire server
    /// (`object_payload_for_recipient`), bukan di encoder
    /// ini.
    pub model_id: i32,
    /// Position VEC3.
    pub position: [f32; 3],
    /// Rotation VEC3.
    pub rotation: [f32; 3],
    /// DrawDistance f32.
    pub draw_distance: f32,
    /// CameraCollision bool — ditulis sebagai `!CameraCollision` (u8).
    pub camera_collision: bool,
    /// Attachment (None / Vehicle / Object).
    pub attachment: ObjectAttachment,
    /// Material (ditulis sesudah MaterialsCount): varian Default
    /// (type 1) dan Text (type 2) — TERAMATI W7-1 dari penulis
    /// material binary `0x80d24e0` (03DL) / `0x80c7ce0` (037).
    pub materials: Vec<ObjectMaterial>,
    /// Varian DL (client 0.3DL) vs non-DL.
    pub is_dl: bool,
}

impl CreateObject {
    /// Encode layout TERAMATI stream-in `0x80d2880`
    /// (field tetap + attachment kondisional + ekor
    /// material Default/Text). ModelID ditulis verbatim
    /// (keputusan W7-3 §2 — lihat doc field `model_id`).
    pub fn encode(&self, bs: &mut BitStream) -> Result<(), RpcError> {
        bs.write_u16(self.object_id);
        bs.write_i32(self.model_id);
        bs.write_vec3(self.position);
        bs.write_vec3(self.rotation);
        bs.write_f32(self.draw_distance);
        bs.write_u8(u8::from(!self.camera_collision));
        match &self.attachment {
            ObjectAttachment::None => {
                bs.write_u16(INVALID_ID_U16);
                bs.write_u16(INVALID_ID_U16);
            }
            ObjectAttachment::Vehicle {
                id,
                offset,
                rotation,
                sync_rotation,
            } => {
                bs.write_u16(*id);
                bs.write_u16(INVALID_ID_U16);
                bs.write_vec3(*offset);
                bs.write_vec3(*rotation);
                bs.write_u8(*sync_rotation);
            }
            ObjectAttachment::Object {
                id,
                offset,
                rotation,
                sync_rotation,
            } => {
                bs.write_u16(INVALID_ID_U16);
                bs.write_u16(*id);
                bs.write_vec3(*offset);
                bs.write_vec3(*rotation);
                bs.write_u8(*sync_rotation);
            }
        }
        bs.write_u8(self.materials.len() as u8);
        for m in &self.materials {
            m.encode(bs);
        }
        Ok(())
    }
}

/// Satu entri material objek (RPC 44 ekor + RPC 84): varian
/// Default (type 1) atau Text (type 2) — TERAMATI W7-1
/// (penulis `0x80d24e0` 03DL / `0x80c7ce0` 037; urutan tulis
/// identik kedua binary).
#[derive(Debug, Clone, PartialEq)]
pub enum ObjectMaterial {
    /// Material tekstur: type 1, index, model u16, txd, texture,
    /// colour ABGR (server menukar R/B dari warna PAWN sebelum
    /// simpan — lihat [`swap_rb`]).
    Default(ObjectMaterialDefault),
    /// Material teks: type 2, index, materialsize, font, fontsize,
    /// bold, fontcolor, backcolor, alignment, teks terkompresi
    /// Huffman (byte terkompresi disuplai pemanggil dari
    /// `samp_server_net::huffman::encode_compressed_str`; field
    /// sebelumnya byte-aligned sehingga append byte sah).
    Text(ObjectMaterialText),
}

impl ObjectMaterial {
    /// Encode satu entri (tanpa objectid / count).
    pub fn encode(&self, bs: &mut BitStream) {
        match self {
            ObjectMaterial::Default(m) => {
                bs.write_u8(1);
                bs.write_u8(m.slot);
                bs.write_u16(m.model);
                bs.write_dyn_str8(&m.text_or_txd);
                bs.write_dyn_str8(&m.font_or_texture);
                bs.write_u32(m.colour_abgr);
            }
            ObjectMaterial::Text(m) => {
                bs.write_u8(2);
                bs.write_u8(m.slot);
                bs.write_u8(m.material_size);
                bs.write_dyn_str8(&m.font);
                bs.write_u8(m.font_size);
                bs.write_u8(m.bold);
                bs.write_u32(m.font_colour);
                bs.write_u32(m.back_colour);
                bs.write_u8(m.alignment);
                bs.write_bytes(&m.text_compressed);
            }
        }
    }
}

/// Material teks objek (varian type 2).
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectMaterialText {
    /// MaterialIndex u8.
    pub slot: u8,
    /// MaterialSize u8.
    pub material_size: u8,
    /// FontFace (dynStr8).
    pub font: Vec<u8>,
    /// FontSize u8.
    pub font_size: u8,
    /// Bold u8.
    pub bold: u8,
    /// FontColour u32 (apa adanya, TANPA tukar R/B).
    pub font_colour: u32,
    /// BackColour u32 (apa adanya).
    pub back_colour: u32,
    /// TextAlignment u8.
    pub alignment: u8,
    /// Teks terkompresi Huffman (termasuk header bit-length).
    pub text_compressed: Vec<u8>,
}

/// Tukar kanal R dan B warna PAWN `0xRRGGBBAA` → ABGR wire
/// material — TERAMATI W7-1: handler SetObjectMaterial /
/// SetPlayerObjectMaterial menukar sebelum simpan/kirim.
pub fn swap_rb(colour: u32) -> u32 {
    (colour & 0xFF00_FF00) | ((colour >> 16) & 0xFF) | ((colour & 0xFF) << 16)
}

// ---------------------------------------------------------------------------
// W7-1: encoder RPC sender TERAMATI dari decompile pengirim asli
// samp03svr 037+03DL (re/phase4/decompiles/w7-*.c; urutan tulis
// identik kedua binary untuk semua RPC di bawah). Semua dikirim
// SendRPC type 2 → channel 2, reliability 9 (helper unicast
// 0x80b4e20 / broadcast 0x80b4720 / streamedP 0x80b4ba0 /
// streamedV 0x80b4cd0; reliability 8+(type!=3), priority 1).
// ---------------------------------------------------------------------------

/// Clamp cut kamera — TERAMATI (SetPlayerCameraLookAt `0x80e68b0`,
/// InterpolateCamera `0x80e6e20`/`0x80e70a0`): handler membaca
/// argumen sebagai **byte** (`*(char *)(params+0x14/+0x24)`) lalu
/// `(byte)(cut-1)>1` → 2; jadi byte 1→1, 2→2, selain itu 2.
/// R2c: byte rendah saja yang menentukan — cut 257/-255 (byte 1)
/// menghasilkan 1, bukan 2 seperti clamp i32 penuh sebelumnya.
pub fn camera_cut_clamp(cut: i32) -> u8 {
    let cut = cut as u8;
    if cut.wrapping_sub(1) > 1 {
        2
    } else {
        cut
    }
}

/// RPC 145 SetPlayerAmmo — TERAMATI (`0x80e7df0` 03DL /
/// `0x80dc4e0` 037): weaponid u8 (langsung dari argumen, BUKAN
/// slot), ammo u16; unicast type 2.
pub fn encode_set_player_ammo(weapon_id: u8, ammo: u16) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u8(weapon_id);
    bs.write_u16(ammo);
    bs
}

/// RPC 34 SetPlayerSkillLevel — TERAMATI (core `0x80d8d20` 03DL /
/// `0x80ce400` 037): playerid u16, skill i32, level u16.
pub fn encode_set_player_skill_level(player_id: u16, skill: i32, level: u16) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(player_id);
    bs.write_i32(skill);
    bs.write_u16(level);
    bs
}

/// RPC 107 SetPlayerCheckpoint — TERAMATI (update `0x80d6e00`):
/// x,y,z,size f32. Disable = RPC 37 payload kosong.
pub fn encode_set_player_checkpoint(pos: [f32; 3], size: f32) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_vec3(pos);
    bs.write_f32(size);
    bs
}

/// RPC 38 SetPlayerRaceCheckpoint — TERAMATI (update `0x80d71a0`):
/// type u8 + x,y,z,nextx,nexty,nextz,size f32. Disable = RPC 39
/// payload kosong.
pub fn encode_set_player_race_checkpoint(cp_type: u8, pos: [f32; 3], next: [f32; 3], size: f32) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u8(cp_type);
    bs.write_vec3(pos);
    bs.write_vec3(next);
    bs.write_f32(size);
    bs
}

/// RPC 158 SetPlayerCameraLookAt — TERAMATI (`0x80e68b0`): x,y,z
/// f32 + cut u8 ter-clamp ([`camera_cut_clamp`]).
pub fn encode_set_player_camera_look_at(pos: [f32; 3], cut: i32) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_vec3(pos);
    bs.write_u8(camera_cut_clamp(cut));
    bs
}

/// RPC 82 InterpolateCamera — TERAMATI: bit pertama pembeda
/// (Pos `0x80e6e20` Write1, LookAt `0x80e70a0` Write0), lalu
/// from3,to3 f32, time i32, cut u8 ter-clamp.
pub fn encode_interpolate_camera(is_pos: bool, from: [f32; 3], to: [f32; 3], time: i32, cut: i32) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_bool(is_pos);
    bs.write_vec3(from);
    bs.write_vec3(to);
    bs.write_i32(time);
    bs.write_u8(camera_cut_clamp(cut));
    bs
}

/// RPC 81 AttachCameraToObject / AttachCameraToPlayerObject —
/// TERAMATI: keduanya hanya objectid u16, TANPA bit pembeda
/// (`0x80e6c20` / `0x80e6d10`); beda hanya validasi pool.
pub fn encode_attach_camera(object_id: u16) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(object_id);
    bs
}

/// RPC 86 ApplyAnimation — TERAMATI (`0x80ea4b0`): playerid u16,
/// lib (u8 len + byte), name (u8 len + byte), delta f32, bit
/// loop, bit lockx, bit locky, bit freeze, time i32. TIDAK ada
/// bit forcesync di wire (forcesync hanya mengatur routing).
/// Panjang string = byte rendah `strlen` (wrap, bukan clamp
/// 255 — handler menyimpan `strlen` ke byte lalu menulis
/// sebanyak byte itu; R2d).
#[allow(clippy::too_many_arguments)] // cermin field RPC 86
pub fn encode_apply_animation(
    player_id: u16,
    lib: &[u8],
    name: &[u8],
    delta: f32,
    loop_: bool,
    lock_x: bool,
    lock_y: bool,
    freeze: bool,
    time: i32,
) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(player_id);
    for s in [lib, name] {
        let len = s.len() as u8;
        bs.write_u8(len);
        bs.write_bytes(&s[..len as usize]);
    }
    bs.write_f32(delta);
    bs.write_bool(loop_);
    bs.write_bool(lock_x);
    bs.write_bool(lock_y);
    bs.write_bool(freeze);
    bs.write_i32(time);
    bs
}

/// RPC 87 ClearAnimations — TERAMATI (`0x80ea900`): hanya
/// playerid u16 (tanpa bit forcesync).
pub fn encode_clear_animations(player_id: u16) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(player_id);
    bs
}

/// RPC 112 PlayCrimeReport — TERAMATI (`0x80f28c0`): suspect u16,
/// inVehicle i32, vehicleModel i32, vehicleColour i32, crime
/// i32, pos3 f32.
pub fn encode_play_crime_report(
    suspect: u16,
    in_vehicle: i32,
    vehicle_model: i32,
    vehicle_colour: i32,
    crime: i32,
    pos: [f32; 3],
) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(suspect);
    bs.write_i32(in_vehicle);
    bs.write_i32(vehicle_model);
    bs.write_i32(vehicle_colour);
    bs.write_i32(crime);
    bs.write_vec3(pos);
    bs
}

/// Struct params kendaraan 16 byte (RPC 24 + ekor stream-in) —
/// TERAMATI (core `0x8158710`): [engine, lights, alarm, doors,
/// bonnet, boot, objective, byte7, doorFL, doorFR, doorRL,
/// doorRR, winFL, winFR, winRL, winRR]; init semua 0xFF (ctor
/// `0x8156ed0`). byte7 dipertahankan (tak ada native yang
/// menulisnya di binary).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VehicleParams16 {
    /// 16 byte params apa adanya.
    pub bytes: [u8; 16],
}

impl Default for VehicleParams16 {
    fn default() -> Self {
        Self { bytes: [0xFF; 16] }
    }
}

impl VehicleParams16 {
    /// Dari 7 param + doors/windows state (nilai Cell → u8).
    pub fn from_parts(params: [i32; 7], byte7: i32, doors: [i32; 4], windows: [i32; 4]) -> Self {
        let mut bytes = [0u8; 16];
        for i in 0..7 {
            bytes[i] = params[i] as u8;
        }
        bytes[7] = byte7 as u8;
        for i in 0..4 {
            bytes[8 + i] = doors[i] as u8;
            bytes[12 + i] = windows[i] as u8;
        }
        Self { bytes }
    }

    /// Perlukah RPC 24 menyusul stream-in 164 — TERAMATI
    /// (`0x8158810`): benar bila ada byte != 0xFF.
    pub fn needs_stream_in_send(&self) -> bool {
        self.bytes.iter().any(|&b| b != 0xFF)
    }
}

/// RPC 24 SetVehicleParams — TERAMATI: vehicleid u16 + 16 byte
/// params, streamedV.
pub fn encode_vehicle_params(vehicle_id: u16, params: &VehicleParams16) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(vehicle_id);
    bs.write_bytes(&params.bytes);
    bs
}

/// RPC 91 SetVehicleVelocity / SetVehicleAngularVelocity —
/// TERAMATI (`0x80f19d0` / `0x80f1b40`): discriminator u8
/// (0=velocity, 1=angular) + 3×f32; unicast ke pengemudi saja.
pub fn encode_vehicle_velocity(angular: bool, velocity: [f32; 3]) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u8(u8::from(angular));
    bs.write_vec3(velocity);
    bs
}

/// RPC 96 SCMEvent — TERAMATI (core paintjob `0x8158260` type 1,
/// component `0x8157da0` type 2, color `0x8158480` type 3):
/// playerid i16 (0xFFFF dari native), type i32, vehicleid i32,
/// data1 i32, data2 i32; streamedV. NumberPlate TIDAK memakai
/// RPC ini (plat dikirim RPC 123 saat stream-in saja).
pub fn encode_scm_event(player_id: i16, event_type: i32, vehicle_id: i32, data1: i32, data2: i32) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(player_id as u16);
    bs.write_i32(event_type);
    bs.write_i32(vehicle_id);
    bs.write_i32(data1);
    bs.write_i32(data2);
    bs
}

/// RPC 57 RemoveVehicleComponent — TERAMATI (core `0x8158110`):
/// vehicleid u16, componentid i16; streamedV; hanya bila
/// komponen memang terpasang di slotnya.
pub fn encode_remove_vehicle_component(vehicle_id: u16, component_id: i16) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(vehicle_id);
    bs.write_u16(component_id as u16);
    bs
}

/// Tabel slot komponen (index = componentid-1000, 194 entri) —
/// TERAMATI dari binary 03DL `DAT_08172260` (W7-1).
pub const COMPONENT_SLOT: [u8; 194] = [
    0, 0, 0, 0, 1, 1, 2, 3, 5, 5, 5, 1, 1, 4, 0, 0,
    0, 3, 6, 6, 6, 6, 6, 0, 4, 7, 3, 3, 6, 6, 3, 3,
    2, 2, 6, 2, 3, 6, 2, 3, 3, 3, 3, 6, 6, 6, 6, 3,
    3, 0, 0, 3, 3, 2, 2, 2, 3, 3, 0, 6, 0, 2, 3, 3,
    6, 6, 6, 2, 2, 3, 3, 3, 3, 7, 7, 7, 7, 7, 7, 7,
    7, 7, 7, 7, 7, 7, 8, 9, 2, 6, 3, 2, 6, 3, 3, 3,
    7, 7, 7, 3, 10, 3, 3, 2, 6, 6, 3, 3, 3, 11, 11, 1,
    1, 6, 6, 10, 10, 10, 3, 3, 3, 3, 3, 10, 3, 10, 6, 6,
    2, 6, 2, 2, 6, 3, 3, 6, 6, 3, 0, 0, 11, 11, 12, 13,
    12, 13, 0, 0, 11, 11, 11, 11, 10, 10, 11, 10, 11, 10, 0, 11,
    10, 11, 0, 0, 0, 10, 10, 11, 11, 10, 10, 10, 10, 10, 10, 11,
    10, 11, 11, 10, 11, 10, 10, 11, 11, 10, 11, 11, 10, 10, 10, 10,
    11, 11,
];

/// Tabel kompatibilitas komponen↔model (index sama) — TERAMATI
/// dari binary 03DL `DAT_08172340` (W7-1): -1 = semua model;
/// selain itu cocok bila `(model as u8 as i8).wrapping_add(0x70)`
/// sama dengan nilai tabel (core `0x8157da0`).
pub const COMPONENT_COMPAT: [i8; 194] = [
    -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
    -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -96, -96, -96, -96, -96, -96,
    -96, -96, -94, -94, -94, -94, -94, -94, -94, -94, -81, -81, -81, -91, -91, -91,
    -91, -91, -91, -91, -91, -91, -91, -95, -95, -95, -95, -95, -95, -95, -95, -95,
    -95, -97, -97, -97, -97, -97, -97, -97, -97, -1, -1, -1, -1, -1, -1, -1,
    -1, -1, -1, -1, -1, -1, -1, -1, -98, -98, -98, -98, -98, -98, -98, -98,
    -1, -1, -1, -81, -122, -122, -89, -120, -120, -120, -122, -120, -120, -121, -121, -121,
    -121, -121, -121, -121, -121, -121, -121, -121, -121, -121, -122, -122, -122, -122, -122, -122,
    -120, -89, -89, -89, -89, -89, -80, -80, -80, -80, -96, -96, -96, -96, -1, -1,
    -1, -1, -94, -94, -94, -94, -91, -91, -91, -91, -95, -95, -95, -95, -97, -97,
    -97, -97, -97, -98, -98, -98, -98, -98, -98, -96, -96, -94, -94, -97, -81, -81,
    -81, -81, -122, -122, -122, -120, -120, -120, -120, -122, -89, -89, -89, -89, -80, -80,
    -80, -80,
];

/// Slot komponen bila valid & kompatibel dengan model — cermin
/// core `0x8157da0`: `(u16)(comp-1000) < 194`, slot != 8, dan
/// kompatibilitas model lolos.
pub fn component_slot_for(component_id: i32, vehicle_model: i32) -> Option<usize> {
    let idx = (component_id.wrapping_sub(1000) as u16) as usize;
    if idx >= 194 {
        return None;
    }
    let slot = COMPONENT_SLOT[idx];
    if slot == 8 {
        return None;
    }
    let compat = COMPONENT_COMPAT[idx];
    if compat != -1 {
        let model_byte = (vehicle_model as u8 as i8).wrapping_add(0x70);
        if model_byte != compat {
            return None;
        }
    }
    Some(slot as usize)
}

/// RPC 164 StreamInVehicle — TERAMATI (pengirim `0x8158ce0` 03DL
/// / `0x814cd70` 037): bulk 40 byte [vehicleid u16, model i32,
/// pos3, angle f32, colour1 u8 (spawn), colour2 u8 (spawn),
/// health f32, interior u8, damageDoors u32 (`veh+0xaa`),
/// damagePanels u32 (`veh+0xae`) — urutan doors→panels TERAMATI
/// R2a: core damage `0x814bb90` menyimpan arg panels ke `+0xae`
/// dan doors ke `+0xaa`, pengirim 164 menyalin `+0xaa` dulu
/// (beda dari RPC 106 yang panels→doors),
/// damageLights u8, damageTires u8, siren u8] + bulk 23 byte
/// [mods 14×u8 (component-999, 0=kosong), paintjob u8
/// (paintjob+1, 0=belum pernah diset), colour1 i32 (kini),
/// colour2 i32 (kini)]. Sesudahnya server mengirim RPC 123
/// (plat, bila non-kosong) dan RPC 24 (bila params non-default).
#[derive(Debug, Clone, PartialEq)]
pub struct StreamInVehicle {
    /// VehicleID u16.
    pub vehicle_id: u16,
    /// ModelID i32.
    pub model_id: i32,
    /// Posisi.
    pub pos: [f32; 3],
    /// Sudut hadap (dari quaternion sync / sudut spawn).
    pub angle: f32,
    /// Warna spawn (bulk 40).
    pub spawn_colour1: u8,
    /// Warna spawn 2.
    pub spawn_colour2: u8,
    /// Health.
    pub health: f32,
    /// Interior u8.
    pub interior: u8,
    /// Damage panels u32.
    pub damage_panels: u32,
    /// Damage doors u32.
    pub damage_doors: u32,
    /// Damage lights u8.
    pub damage_lights: u8,
    /// Damage tires u8.
    pub damage_tires: u8,
    /// Siren u8.
    pub siren: u8,
    /// Komponen per slot (0 = kosong); byte wire = comp-999.
    pub components: [i32; 14],
    /// Paintjob (-1 = belum pernah diset → byte 0; selain itu
    /// byte = paintjob+1).
    pub paintjob: i32,
    /// Warna kini (-1 = warna spawn acak).
    pub colour1: i32,
    /// Warna kini 2.
    pub colour2: i32,
}

impl StreamInVehicle {
    /// Encode 63 byte persis pengirim asli.
    pub fn encode(&self) -> BitStream {
        let mut bs = BitStream::new();
        bs.write_u16(self.vehicle_id);
        bs.write_i32(self.model_id);
        bs.write_vec3(self.pos);
        bs.write_f32(self.angle);
        bs.write_u8(self.spawn_colour1);
        bs.write_u8(self.spawn_colour2);
        bs.write_f32(self.health);
        bs.write_u8(self.interior);
        // Wire 164: doors (`veh+0xaa`) sebelum panels (`+0xae`).
        bs.write_u32(self.damage_doors);
        bs.write_u32(self.damage_panels);
        bs.write_u8(self.damage_lights);
        bs.write_u8(self.damage_tires);
        bs.write_u8(self.siren);
        for c in self.components {
            bs.write_u8(if c >= 1000 { (c - 999) as u8 } else { 0 });
        }
        bs.write_u8((self.paintjob.wrapping_add(1)) as u8);
        bs.write_i32(self.colour1);
        bs.write_i32(self.colour2);
        bs
    }
}

/// RPC 123 SetVehicleNumberPlate (stream-in) — TERAMATI
/// (pengirim 164): vehicleid u16, len u8, byte plat.
pub fn encode_vehicle_number_plate(vehicle_id: u16, plate: &[u8]) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(vehicle_id);
    bs.write_dyn_str8(plate);
    bs
}

/// RPC 75 AttachObjectToPlayer — TERAMATI (`0x80ef440`): objectid
/// u16, playerid u16, offset 6×f32; streamedP.
pub fn encode_attach_object_to_player(object_id: u16, player_id: u16, offsets: [f32; 6]) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(object_id);
    bs.write_u16(player_id);
    for o in offsets {
        bs.write_f32(o);
    }
    bs
}

/// RPC 99 MoveObject / MovePlayerObject — TERAMATI (`0x80ec7b0` /
/// `0x80edc80`): objectid u16, from3, to3, speed, rot3 (10×f32).
/// MoveObject = broadcast semua; MovePlayerObject = unicast
/// pemilik (rot < -999 diganti rot kini per komponen oleh
/// handler).
pub fn encode_move_object(object_id: u16, from: [f32; 3], to: [f32; 3], speed: f32, rot: [f32; 3]) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(object_id);
    bs.write_vec3(from);
    bs.write_vec3(to);
    bs.write_f32(speed);
    bs.write_vec3(rot);
    bs
}

/// RPC 122 StopObject — TERAMATI (`0x80ecc20`): objectid u16;
/// broadcast (global) / unicast (player object).
pub fn encode_stop_object(object_id: u16) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(object_id);
    bs
}

/// RPC 84 SetPlayerObjectMaterial(Text) — TERAMATI (`0x80ee2c0` /
/// `0x80ee740`): objectid u16 + entri material ([`ObjectMaterial`]).
pub fn encode_set_player_object_material(object_id: u16, material: &ObjectMaterial) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u16(object_id);
    material.encode(&mut bs);
    bs
}

/// RPC 76 InitMenu — TERAMATI (init `0x80b33e0`): menuid u8,
/// twoColumns i32, title 32 byte tetap, x,y,col1width f32,
/// [col2width bila 2 kolom], menuDisabled i32 (1=enabled),
/// 12× rowDisabled i32, header1 32 byte, count1 u8, item 32
/// byte tetap per item, [header2 32 byte, count2 u8, item].
/// Dikirim sekali per pemain sampai menu berubah (create /
/// additem / header mereset flag init).
#[derive(Debug, Clone, PartialEq)]
pub struct MenuInit {
    /// MenuID u8.
    pub menu_id: u8,
    /// Dua kolom.
    pub two_columns: bool,
    /// Judul (dipotong 31 byte + NUL oleh server).
    pub title: Vec<u8>,
    /// Posisi x.
    pub x: f32,
    /// Posisi y.
    pub y: f32,
    /// Lebar kolom 1.
    pub col1_width: f32,
    /// Lebar kolom 2 (hanya ditulis bila two_columns).
    pub col2_width: f32,
    /// Menu enabled (i32 1/0).
    pub menu_enabled: bool,
    /// Row enabled 12× (i32 1/0).
    pub row_enabled: [bool; 12],
    /// Header kolom 1.
    pub header1: Vec<u8>,
    /// Item kolom 1.
    pub items1: Vec<Vec<u8>>,
    /// Header kolom 2.
    pub header2: Vec<u8>,
    /// Item kolom 2.
    pub items2: Vec<Vec<u8>>,
}

fn write_fixed32(bs: &mut BitStream, s: &[u8]) {
    let mut buf = [0u8; 32];
    let n = s.len().min(31);
    buf[..n].copy_from_slice(&s[..n]);
    bs.write_bytes(&buf);
}

impl MenuInit {
    /// Encode persis init asli.
    pub fn encode(&self) -> BitStream {
        let mut bs = BitStream::new();
        bs.write_u8(self.menu_id);
        bs.write_i32(i32::from(self.two_columns));
        write_fixed32(&mut bs, &self.title);
        bs.write_f32(self.x);
        bs.write_f32(self.y);
        bs.write_f32(self.col1_width);
        if self.two_columns {
            bs.write_f32(self.col2_width);
        }
        bs.write_i32(i32::from(self.menu_enabled));
        for r in self.row_enabled {
            bs.write_i32(i32::from(r));
        }
        write_fixed32(&mut bs, &self.header1);
        bs.write_u8(self.items1.len() as u8);
        for item in &self.items1 {
            write_fixed32(&mut bs, item);
        }
        if self.two_columns {
            write_fixed32(&mut bs, &self.header2);
            bs.write_u8(self.items2.len() as u8);
            for item in &self.items2 {
                write_fixed32(&mut bs, item);
            }
        }
        bs
    }
}

/// Bit alignment TextDraw — TERAMATI (core `0x8156b80`): bit1-3
/// dibersihkan lalu 1→bit1(2), 2→bit3(8), 3→bit2(4), nilai lain
/// → tanpa bit. Argumen dibaca sebagai byte saja (`movzbl`
/// di core; 257 = 1 — R2d). Font BUKAN di flags (byte struct
/// +0x1f); proportional = bit4; useBox = bit0;
/// selectable = byte +0x20.
pub fn textdraw_alignment_bits(alignment: i32) -> u8 {
    match alignment as u8 {
        1 => 2,
        2 => 8,
        3 => 4,
        _ => 0,
    }
}

/// RPC 48 SetPlayerVirtualWorld (S→C, 03DL saja) — `core.hpp`, TERAMATI (§5.3).
/// Satu field i32 worldId. **D-30: JANGAN implementasikan trik +1/−1**
/// (kirim worldId+1 lalu −1 saat reconnect) — trik itu open.mp saja,
/// BELUM TERBUKTI ada di `samp03svr`.
pub fn encode_set_player_virtual_world(world_id: i32) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_i32(world_id);
    bs
}

/// Decode RPC 48: satu i32.
pub fn decode_set_player_virtual_world(bs: &mut BitStream) -> Option<i32> {
    bs.read_i32()
}

/// RPC 68 SetSpawnInfo (S→C) — `class.hpp`, TERAMATI varian DL (§5.4).
/// DL = 50 byte (bulk client persis); non-DL = 46 byte.
/// `unknown1` (u8 sesudah ModelID/CustomModelID) = **padding tak
/// terpakai, TERAMATI Fase 6 (Worker B)**: server tidak pernah
/// menulisnya (`AddPlayerClass`/`SetSpawnInfo` kedua binary —
/// byte stack tak terinisialisasi yang ikut terkirim bulk);
/// client samp.dll menyalin blok ke player+0x14f (apply
/// `0x10003af0`) dan eksekusi spawn `0x10003b20` membaca semua
/// field lain (skin +1, custom skin +5, pos +10, angle +22,
/// weapon/ammo +26..49) tetapi TIDAK PERNAH membaca byte +9
/// (player+0x158). Nilai bebas; Rust menulis 0.
#[derive(Debug, Clone, PartialEq)]
pub struct SetSpawnInfo {
    /// TeamID u8.
    pub team_id: u8,
    /// ModelID u32.
    pub model_id: u32,
    /// CustomModelID u32 — hanya bila `is_dl`.
    pub custom_model_id: u32,
    /// Unknown1 u8 — padding tak terpakai (TERAMATI Fase 6):
    /// offset +9 (DL) / +5 (037); client mengabaikan nilainya.
    /// Konstruktor menulis 0.
    pub unknown1: u8,
    /// Spawn VEC3.
    pub spawn: [f32; 3],
    /// ZAngle f32.
    pub z_angle: f32,
    /// Weapons 3× u32.
    pub weapons: [u32; 3],
    /// Ammos 3× u32.
    pub ammos: [u32; 3],
    /// Varian DL (client 0.3DL) vs non-DL.
    pub is_dl: bool,
}

impl SetSpawnInfo {
    /// Encode per open.mp `SetSpawnInfo::write` (DL bila `is_dl`).
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u8(self.team_id);
        bs.write_u32(self.model_id);
        if self.is_dl {
            bs.write_u32(self.custom_model_id);
        }
        bs.write_u8(self.unknown1);
        bs.write_vec3(self.spawn);
        bs.write_f32(self.z_angle);
        for w in self.weapons {
            bs.write_u32(w);
        }
        for a in self.ammos {
            bs.write_u32(a);
        }
    }

    /// Decode (cermin encode; `is_dl` harus diketahui caller).
    pub fn decode(bs: &mut BitStream, is_dl: bool) -> Option<Self> {
        let team_id = bs.read_u8()?;
        let model_id = bs.read_u32()?;
        let custom_model_id = if is_dl { bs.read_u32()? } else { 0 };
        let unknown1 = bs.read_u8()?;
        let spawn = bs.read_vec3()?;
        let z_angle = bs.read_f32()?;
        let mut weapons = [0u32; 3];
        let mut ammos = [0u32; 3];
        for w in weapons.iter_mut() {
            *w = bs.read_u32()?;
        }
        for a in ammos.iter_mut() {
            *a = bs.read_u32()?;
        }
        Some(Self {
            team_id,
            model_id,
            custom_model_id,
            unknown1,
            spawn,
            z_angle,
            weapons,
            ammos,
            is_dl,
        })
    }
}

// ---------------------------------------------------------------------------
// RPC 128 PlayerRequestClass + RPC 129 PlayerRequestSpawn (Fase 4a worker1 §4)
// ---------------------------------------------------------------------------

/// Classid maksimum yang diterima server (TERAMATI: `>318` ditolak).
pub const MAX_CLASS_ID: u32 = 318;

/// Decode request RPC 128 (C→S): satu **u32** classid (TERAMATI binary;
/// KONFLIK open.mp membaca u16 — binary menang, probe 4d). Payload
/// pendek → default 1 (TERAMATI: buffer 4B diinisialisasi 1).
pub fn decode_request_class_id(bs: &mut BitStream) -> u32 {
    bs.read_u32().unwrap_or(1)
}

/// Apakah classid diterima? TERAMATI: `>318` ditolak (tanpa balasan);
/// kelas tanpa data → balasan selectable=0.
pub fn class_id_accepted(class_id: u32) -> bool {
    class_id <= MAX_CLASS_ID
}

/// Balasan RPC 128 (S→C, TERAMATI): `u8 selectable` + spawn block
/// [`SetSpawnInfo`] (46 byte 037 / 50 byte 03DL; total 47/51).
/// Jalur: ordering channel 0, reliability 8.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestClassResponse {
    /// 1 bila kelas punya data, 0 bila tidak (spawn block tetap dikirim).
    pub selectable: u8,
    /// Spawn block kelas. `unknown1` di binary adalah byte stack tak
    /// terinisialisasi dan client mengabaikannya (TERAMATI Fase 6)
    /// — konstruktor/test menulis 0.
    pub spawn: SetSpawnInfo,
}

impl RequestClassResponse {
    /// Encode: u8 selectable + spawn block.
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u8(self.selectable);
        self.spawn.encode(bs);
    }

    /// Decode (cermin encode).
    pub fn decode(bs: &mut BitStream, is_dl: bool) -> Option<Self> {
        Some(Self {
            selectable: bs.read_u8()?,
            spawn: SetSpawnInfo::decode(bs, is_dl)?,
        })
    }
}

/// Balasan RPC 129 jalur request-response (S→C, TERAMATI binary):
/// **u8** Allow (0 = tolak, 1 = izinkan) — ch0/rel8. (KONFLIK: open.mp
/// menulis u32; binary menulis 1 byte — probe 4d.)
pub fn encode_request_spawn_response(allow: bool) -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u8(u8::from(allow));
    bs
}

/// Decode balasan RPC 129 (u8; nilai ≠0 = izinkan).
pub fn decode_request_spawn_response(bs: &mut BitStream) -> Option<bool> {
    bs.read_u8().map(|v| v != 0)
}

/// RPC 129 jalur native `SpawnPlayer` (server-initiated, TERAMATI):
/// **u32** bernilai 2 — ch2/rel9 ([`ORDERING_CHANNEL_129_SPAWN_PLAYER`]).
pub fn encode_spawn_player() -> BitStream {
    let mut bs = BitStream::new();
    bs.write_u32(2);
    bs
}

// ---------------------------------------------------------------------------
// RPC 155 ScoresAndPings (Fase 4a worker1 §3)
// ---------------------------------------------------------------------------

/// Rate-limit RPC 155: respons hanya bila `now - last > 1999` ms
/// (TERAMATI `cmp 0x7CF; jg` — strictly greater).
pub const SCORES_PINGS_RATE_LIMIT_MS: u64 = 1999;

/// Satu entri RPC 155: `u16 playerid | i32 score | i32 ping`
/// (10 byte, TERAMATI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScoresPingsEntry {
    /// playerid.
    pub player_id: u16,
    /// Score (money pemain).
    pub score: i32,
    /// Ping.
    pub ping: i32,
}

/// Encode payload RPC 155 (S→C, TERAMATI): entri-entri + **trailing
/// u16** jumlah pemain terkoneksi. Jalur: ch0/rel8.
pub fn encode_scores_pings(entries: &[ScoresPingsEntry], player_count: u16) -> BitStream {
    let mut bs = BitStream::new();
    for e in entries {
        bs.write_u16(e.player_id);
        bs.write_i32(e.score);
        bs.write_i32(e.ping);
    }
    bs.write_u16(player_count);
    bs
}

/// Decode payload RPC 155: entri sampai tersisa tepat 2 byte
/// (trailing count).
pub fn decode_scores_pings(bs: &mut BitStream) -> Option<(Vec<ScoresPingsEntry>, u16)> {
    // read_offset/bits_used dalam BIT: entri = 80 bit, trailing = 16 bit.
    let total_bits = bs.bits_used();
    if total_bits < 16 {
        return None;
    }
    let mut entries = Vec::new();
    while bs.read_offset() + 80 <= total_bits - 16 {
        entries.push(ScoresPingsEntry {
            player_id: bs.read_u16()?,
            score: bs.read_i32()?,
            ping: bs.read_i32()?,
        });
    }
    if bs.read_offset() != total_bits - 16 {
        return None;
    }
    let count = bs.read_u16()?;
    Some((entries, count))
}

/// State rate-limit RPC 155 per pemain (pembantu format; state
/// sesungguhnya di world/net). `last_ms = None` = belum pernah
/// direspons (izinkan — binary menginisialisasi timestamp cukup lama
/// di masa lalu).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScoresPingsRateLimiter {
    /// Waktu respons terakhir (ms, epoch caller).
    pub last_ms: Option<u64>,
}

impl ScoresPingsRateLimiter {
    /// Boleh merespons sekarang? `now - last > 1999` (TERAMATI).
    pub fn allow(&self, now_ms: u64) -> bool {
        match self.last_ms {
            None => true,
            Some(last) => now_ms.saturating_sub(last) > SCORES_PINGS_RATE_LIMIT_MS,
        }
    }

    /// Catat respons terkirim pada `now_ms`.
    pub fn record(&mut self, now_ms: u64) {
        self.last_ms = Some(now_ms);
    }
}

// ---------------------------------------------------------------------------
// RPC 180 RemoveCustomModel (Fase 4a worker1 §2 A-02)
// ---------------------------------------------------------------------------

/// RPC 180 (S→C 03DL, TERAMATI format): 33 byte
/// `u32 idx | u8 type | 7×u32`. Nama `RemoveCustomModel` INFERENSI
/// open.mp. Di R1 ini **dead code** (finder model tanpa caller
/// teramati) — encoder disediakan, tanpa pemicu baru. Jalur: ch2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoveCustomModel {
    /// Indeks model kustom.
    pub index: u32,
    /// type (1 = DFF, 2 = TXD).
    pub file_type: u8,
    /// 7 nilai u32 berikutnya (semantik per-field BELUM dipetakan).
    pub fields: [u32; 7],
}

impl RemoveCustomModel {
    /// Encode 33 byte persis.
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u32(self.index);
        bs.write_u8(self.file_type);
        for f in self.fields {
            bs.write_u32(f);
        }
    }

    /// Decode (cermin encode).
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        let index = bs.read_u32()?;
        let file_type = bs.read_u8()?;
        let mut fields = [0u32; 7];
        for f in fields.iter_mut() {
            *f = bs.read_u32()?;
        }
        Some(Self {
            index,
            file_type,
            fields,
        })
    }
}

/// Data attachment RPC 113 (bila Create=true).
#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentData {
    /// model u32.
    pub model: u32,
    /// bone u32.
    pub bone: u32,
    /// offset VEC3.
    pub offset: [f32; 3],
    /// rotation VEC3.
    pub rotation: [f32; 3],
    /// scale VEC3.
    pub scale: [f32; 3],
    /// colour1 ABGR u32 (open.mp memakai ABGR di sini).
    pub colour1_abgr: u32,
    /// colour2 ABGR u32.
    pub colour2_abgr: u32,
}

/// RPC 113 SetPlayerAttachedObject (S→C) — `object.hpp`, TERAMATI
/// varian Create=true (§5.5): 2 ReadBits (PlayerID + Index) + bulk 52 +
/// 1 ReadBool (bit Create). Varian Create=false (hapus attachment — hanya
/// PlayerID + Index + bit) belum dipetakan ke hitung client.
#[derive(Debug, Clone, PartialEq)]
pub struct SetPlayerAttachedObject {
    /// PlayerID u16.
    pub player_id: u16,
    /// Index u32.
    pub index: u32,
    /// Create bit — `true` = pasang (data wajib ada), `false` = hapus.
    pub create: bool,
    /// Data attachment — wajib ada bila `create`, diabaikan bila tidak.
    pub attachment: Option<AttachmentData>,
}

impl SetPlayerAttachedObject {
    /// Encode per open.mp `SetPlayerAttachedObject::write`.
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u16(self.player_id);
        bs.write_u32(self.index);
        bs.write_bool(self.create);
        if self.create {
            if let Some(a) = &self.attachment {
                bs.write_u32(a.model);
                bs.write_u32(a.bone);
                bs.write_vec3(a.offset);
                bs.write_vec3(a.rotation);
                bs.write_vec3(a.scale);
                bs.write_u32(a.colour1_abgr);
                bs.write_u32(a.colour2_abgr);
            }
        }
    }

    /// Decode (cermin encode).
    pub fn decode(bs: &mut BitStream) -> Option<Self> {
        let player_id = bs.read_u16()?;
        let index = bs.read_u32()?;
        let create = bs.read_bool()?;
        let attachment = if create {
            Some(AttachmentData {
                model: bs.read_u32()?,
                bone: bs.read_u32()?,
                offset: bs.read_vec3()?,
                rotation: bs.read_vec3()?,
                scale: bs.read_vec3()?,
                colour1_abgr: bs.read_u32()?,
                colour2_abgr: bs.read_u32()?,
            })
        } else {
            None
        };
        Some(Self {
            player_id,
            index,
            create,
            attachment,
        })
    }
}

/// RPC 153 SetPlayerSkin (S→C) — `core.hpp`, TERAMATI varian DL (§5.7).
/// DL: u16 PlayerID + u32 Skin + u32 CustomSkin (3 ReadBits client).
/// Non-DL: u32 PlayerID + u32 Skin (2 field — tidak cocok hitung client 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetPlayerSkin {
    /// PlayerID — ditulis u16 bila DL, u32 bila non-DL.
    pub player_id: u32,
    /// Skin u32.
    pub skin: u32,
    /// CustomSkin u32 — hanya bila `is_dl`.
    pub custom_skin: u32,
    /// Varian DL (client 0.3DL) vs non-DL.
    pub is_dl: bool,
}

impl SetPlayerSkin {
    /// Encode per open.mp `SetPlayerSkin::write` (DL bila `is_dl`).
    pub fn encode(&self, bs: &mut BitStream) {
        if !self.is_dl {
            bs.write_u32(self.player_id);
            bs.write_u32(self.skin);
            return;
        }
        bs.write_u16(self.player_id as u16);
        bs.write_u32(self.skin);
        bs.write_u32(self.custom_skin);
    }

    /// Decode (cermin encode; `is_dl` harus diketahui caller).
    pub fn decode(bs: &mut BitStream, is_dl: bool) -> Option<Self> {
        if !is_dl {
            return Some(Self {
                player_id: bs.read_u32()?,
                skin: bs.read_u32()?,
                custom_skin: 0,
                is_dl: false,
            });
        }
        Some(Self {
            player_id: bs.read_u16()? as u32,
            skin: bs.read_u32()?,
            custom_skin: bs.read_u32()?,
            is_dl: true,
        })
    }
}

/// RPC 171 ShowActorForPlayer (S→C) — `actor.hpp`, TERAMATI varian DL (§5.8).
/// DL = 31 byte (bulk client persis); non-DL = 27 byte.
#[derive(Debug, Clone, PartialEq)]
pub struct ShowActorForPlayer {
    /// ActorID u16.
    pub actor_id: u16,
    /// SkinID u32.
    pub skin_id: u32,
    /// CustomSkin u32 — hanya bila `is_dl`.
    pub custom_skin: u32,
    /// Position VEC3.
    pub position: [f32; 3],
    /// Angle f32.
    pub angle: f32,
    /// Health f32.
    pub health: f32,
    /// Invulnerable u8 (bool sebagai byte).
    pub invulnerable: bool,
    /// Varian DL (client 0.3DL) vs non-DL.
    pub is_dl: bool,
}

impl ShowActorForPlayer {
    /// Encode per open.mp `ShowActorForPlayer::write` (DL bila `is_dl`).
    pub fn encode(&self, bs: &mut BitStream) {
        bs.write_u16(self.actor_id);
        bs.write_u32(self.skin_id);
        if self.is_dl {
            bs.write_u32(self.custom_skin);
        }
        bs.write_vec3(self.position);
        bs.write_f32(self.angle);
        bs.write_f32(self.health);
        bs.write_u8(u8::from(self.invulnerable));
    }

    /// Decode (cermin encode; `is_dl` harus diketahui caller).
    pub fn decode(bs: &mut BitStream, is_dl: bool) -> Option<Self> {
        let actor_id = bs.read_u16()?;
        let skin_id = bs.read_u32()?;
        let custom_skin = if is_dl { bs.read_u32()? } else { 0 };
        let position = bs.read_vec3()?;
        let angle = bs.read_f32()?;
        let health = bs.read_f32()?;
        let invulnerable = bs.read_u8()? != 0;
        Some(Self {
            actor_id,
            skin_id,
            custom_skin,
            position,
            angle,
            health,
            invulnerable,
            is_dl,
        })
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

    #[test]
    fn rpc_table_counts_match_protocol_rpc() {
        // Union: 137 S→C terkirim + 8 selisih §6 + 21 C→S-only = 166.
        assert_eq!(RPC_TABLE.len(), RPC_TABLE_LEN);
        assert_eq!(RPC_TABLE.len(), 166);
        assert_eq!(count_to_client_037(), 132);
        assert_eq!(count_to_client_03dl(), 137);
        assert_eq!(count_to_server_03dl(), 35);
        // C→S 037 = 35 − (181, 182, 184) = 32.
        let c2s_037 = RPC_TABLE
            .iter()
            .filter(|e| e.direction != RpcDirection::ToClient && !matches!(e.id, 181 | 182 | 184))
            .count();
        assert_eq!(c2s_037, 32);
        // Dual-registered = 14 (Koreksi 1).
        let dual = RPC_TABLE
            .iter()
            .filter(|e| e.direction == RpcDirection::Both)
            .count();
        assert_eq!(dual, 14);
        // Tanpa duplikat, urut naik.
        let mut ids: Vec<u8> = RPC_TABLE.iter().map(|e| e.id).collect();
        let sorted = {
            let mut v = ids.clone();
            v.sort_unstable();
            v
        };
        assert_eq!(ids, sorted);
        ids.dedup();
        assert_eq!(ids.len(), 166);
    }

    #[test]
    fn rpc_table_status_counts_match_lampiran_a() {
        // Lampiran A diperbarui Fase 4a: 128 & 155 SEBAGIAN→TERAMATI,
        // 183 SEBAGIAN→TERAMATI, 180 EmptyRoleUnproven→TERAMATI.
        // W7-1: 24, 44, 76, 84, 164 SEBAGIAN→TERAMATI (decompile
        // pengirim asli kedua binary).
        // 037: TERAMATI 123, SEBAGIAN 3, SELISIH 3, BELUM 3.
        let mut counts_037 = [0usize; 5];
        for e in RPC_TABLE.iter().filter(|e| e.send_helper_037 != "—") {
            counts_037[e.format_status as usize] += 1;
        }
        // Urutan enum: Observed=0, Partial=1, CountMismatch=2, Unproven=3,
        // EmptyRoleUnproven=4.
        assert_eq!(counts_037, [123, 3, 3, 3, 0]);
        // 03DL: TERAMATI 128, SEBAGIAN 3, SELISIH 3, BELUM 3.
        let mut counts_03dl = [0usize; 5];
        for e in RPC_TABLE.iter().filter(|e| e.send_helper_03dl != "—") {
            counts_03dl[e.format_status as usize] += 1;
        }
        assert_eq!(counts_03dl, [128, 3, 3, 3, 0]);
    }

    #[test]
    fn rpc_lookup_names_and_helpers() {
        let e = lookup_rpc(25).unwrap();
        assert_eq!(e.name_to_server, Some("PlayerConnect"));
        assert_eq!(e.direction, RpcDirection::ToServer);
        // Koreksi 1: 50 dan 115 C→S-only, BUKAN dual.
        assert_eq!(lookup_rpc(50).unwrap().direction, RpcDirection::ToServer);
        assert_eq!(lookup_rpc(115).unwrap().direction, RpcDirection::ToServer);
        assert_eq!(lookup_rpc(115).unwrap().name_to_server, Some("OnPlayerGiveTakeDamage"));
        // 31/97/102 tanpa nama (B-3).
        assert_eq!(lookup_rpc(31).unwrap().name_to_server, None);
        assert_eq!(lookup_rpc(97).unwrap().name_to_server, None);
        assert_eq!(lookup_rpc(102).unwrap().name_to_server, None);
        assert_eq!(lookup_rpc(102).unwrap().format_status, FormatStatus::Unproven);
        // Helper 113/153 (Koreksi 2): 113 = 3× single + 2× streamed.
        assert_eq!(lookup_rpc(113).unwrap().send_helper_037, "S+ST ×5");
        assert_eq!(lookup_rpc(153).unwrap().send_helper_037, "S+ST ×2");
        // ID tak dikenal.
        assert_eq!(lookup_rpc(0), None);
        assert_eq!(lookup_rpc(200), None);
        assert_eq!(lookup_rpc(49), None);
    }

    #[test]
    fn send_rpc_reliability_formula() {
        assert_eq!(send_rpc_reliability(0), 9);
        assert_eq!(send_rpc_reliability(1), 9);
        assert_eq!(send_rpc_reliability(3), 8);
        assert_eq!(RELIABILITY_SEND_RPC, 9);
        assert_eq!(RELIABILITY_REJECT, 6);
        assert_eq!(RELIABILITY_REJECT_REASON4, 6);
        assert_eq!(RELIABILITY_KEEP_ALIVE, 8);
        assert_eq!(RELIABILITY_MAX, 10);
    }

    #[test]
    fn rpc_ordering_table_follows_binary_4a() {
        // Fase 4a worker1 §3 (TERAMATI binary; konflik open.mp dicatat
        // di komentar rpc_ordering_channel).
        assert_eq!(rpc_ordering(93), (3, 8));
        assert_eq!(rpc_ordering(73), (3, 8));
        assert_eq!(rpc_ordering(55), (3, 8));
        assert_eq!(rpc_ordering(101), (3, 8));
        assert_eq!(rpc_ordering(16), (2, 9));
        assert_eq!(rpc_ordering(155), (0, 8));
        assert_eq!(rpc_ordering(128), (0, 8));
        assert_eq!(rpc_ordering(129), (0, 8));
        assert_eq!(rpc_ordering(130), (0, 8));
        assert_eq!(rpc_ordering(183), (5, 9));
        for id in [139u8, 32, 179, 180, 185, 68] {
            assert_eq!(rpc_ordering(id), (2, 9), "rpc {id}");
        }
        assert_eq!(ORDERING_CHANNEL_40_BROADCAST, 2);
        assert_eq!(ORDERING_CHANNEL_40_DIRECT, 0);
        assert_eq!(ORDERING_CHANNEL_129_SPAWN_PLAYER, 2);
        // ID tanpa call site teramati → None + default helper (2, 9).
        assert_eq!(rpc_ordering_channel(25), None);
        assert_eq!(rpc_ordering(25), (2, 9));
        assert_eq!(rpc_reliability_for(183), Some(9));
        assert_eq!(rpc_reliability_for(25), None);
    }

    #[test]
    fn rpc_wire_envelope_roundtrip() {
        // RPC129 allow u8=1: [0x14][129][comp-u32 8][01].
        let wire = encode_rpc_wire(129, &[1]);
        assert_eq!(wire[0], 0x14);
        assert_eq!(wire[1], 129);
        let (id, payload, bits) = decode_rpc_wire(&wire, (wire.len() as u32) * 8).unwrap();
        assert_eq!(id, 129);
        assert_eq!(payload, vec![1]);
        assert_eq!(bits, 8);
        // Payload kosong (RPC129 request): comp 0.
        let wire = encode_rpc_wire(129, &[]);
        let (id, payload, bits) = decode_rpc_wire(&wire, (wire.len() as u32) * 8).unwrap();
        assert_eq!((id, payload.len(), bits), (129, 0, 0));
        // Payload 81 byte (RPC25 comp 648 gaya capture 4d).
        let payload = vec![0xABu8; 81];
        let wire = encode_rpc_wire(25, &payload);
        let (id, back, bits) = decode_rpc_wire(&wire, (wire.len() as u32) * 8).unwrap();
        assert_eq!(id, 25);
        assert_eq!(back, payload);
        assert_eq!(bits, 648);
        // Bukan envelope / terpotong → None.
        assert_eq!(decode_rpc_wire(&[25, 1, 2], 24), None);
        assert_eq!(decode_rpc_wire(&wire[..4], 32), None);
    }

    #[test]
    fn rpc128_request_and_response() {
        // Request: u32 classid; pendek → default 1; >318 ditolak.
        let mut bs = BitStream::new();
        bs.write_u32(5);
        assert_eq!(decode_request_class_id(&mut bs), 5);
        let mut empty = BitStream::new();
        assert_eq!(decode_request_class_id(&mut empty), 1);
        assert!(class_id_accepted(0));
        assert!(class_id_accepted(318));
        assert!(!class_id_accepted(319));
        // Response: u8 selectable + spawn block 46B (037) / 50B (DL).
        let spawn = SetSpawnInfo {
            team_id: 255,
            model_id: 0,
            custom_model_id: 20001,
            unknown1: 0,
            spawn: [1958.3783, 1343.1572, 15.3746],
            z_angle: 269.1425,
            weapons: [0, 0, 0],
            ammos: [0, 0, 0],
            is_dl: true,
        };
        let resp = RequestClassResponse {
            selectable: 1,
            spawn: spawn.clone(),
        };
        let mut bs = BitStream::new();
        resp.encode(&mut bs);
        assert_eq!(bs.bytes_used(), 51);
        assert_eq!(bs.as_bytes()[0], 1);
        let decoded = RequestClassResponse::decode(&mut bs, true).expect("decode 128 DL");
        assert_eq!(decoded, resp);
        let mut spawn037 = spawn;
        spawn037.is_dl = false;
        let resp037 = RequestClassResponse {
            selectable: 0,
            spawn: spawn037,
        };
        let mut bs = BitStream::new();
        resp037.encode(&mut bs);
        assert_eq!(bs.bytes_used(), 47);
        // Non-DL: custom_model_id tidak ditulis → decode 0.
        let mut expected037 = resp037.clone();
        expected037.spawn.custom_model_id = 0;
        assert_eq!(
            RequestClassResponse::decode(&mut bs, false).expect("decode 128 037"),
            expected037
        );
    }

    #[test]
    fn rpc129_allow_u8_and_spawn_player_u32() {
        let mut bs = encode_request_spawn_response(true);
        assert_eq!(bs.as_bytes(), &[1]);
        assert_eq!(decode_request_spawn_response(&mut bs), Some(true));
        let mut bs = encode_request_spawn_response(false);
        assert_eq!(bs.as_bytes(), &[0]);
        assert_eq!(decode_request_spawn_response(&mut bs), Some(false));
        let sp = encode_spawn_player();
        assert_eq!(sp.as_bytes(), &[2, 0, 0, 0]);
    }

    #[test]
    fn rpc155_entries_trailing_count_and_rate_limit() {
        let entries = [
            ScoresPingsEntry {
                player_id: 0,
                score: 500,
                ping: 45,
            },
            ScoresPingsEntry {
                player_id: 3,
                score: -10,
                ping: 120,
            },
        ];
        let mut bs = encode_scores_pings(&entries, 2);
        assert_eq!(bs.bytes_used(), 22);
        // Trailing u16 count = 2 (byte terakhir).
        assert_eq!(&bs.as_bytes()[20..], &[2, 0]);
        let (decoded, count) = decode_scores_pings(&mut bs).expect("decode 155");
        assert_eq!(decoded, entries);
        assert_eq!(count, 2);
        // Kosong: hanya trailing count.
        let mut bs = encode_scores_pings(&[], 0);
        assert_eq!(bs.bytes_used(), 2);
        assert_eq!(decode_scores_pings(&mut bs), Some((vec![], 0)));
        // Rate-limit: strictly > 1999 ms.
        let mut rl = ScoresPingsRateLimiter::default();
        assert!(rl.allow(0));
        rl.record(1000);
        assert!(!rl.allow(2999)); // selisih 1999 → tolak
        assert!(rl.allow(3000)); // selisih 2000 → izinkan
        assert_eq!(SCORES_PINGS_RATE_LIMIT_MS, 1999);
    }

    #[test]
    fn rpc180_remove_custom_model_33_bytes() {
        let m = RemoveCustomModel {
            index: 42,
            file_type: 1,
            fields: [1, 2, 3, 4, 5, 6, 7],
        };
        let mut bs = BitStream::new();
        m.encode(&mut bs);
        assert_eq!(bs.bytes_used(), 33);
        assert_eq!(RemoveCustomModel::decode(&mut bs).expect("decode 180"), m);
    }

    #[test]
    fn rpc183_arg_ids_roundtrip() {
        // arg 0 fail: 00 + 6001 LE (0x1771).
        let mut bs = BitStream::new();
        DownloadMessage::Fail.encode(&mut bs);
        assert_eq!(bs.as_bytes(), &[0, 0x71, 0x17, 0, 0]);
        assert_eq!(
            DownloadMessage::decode(&mut bs).expect("decode fail"),
            DownloadMessage::Fail
        );
        // arg 1 chunk.
        let chunk = DownloadChunkPiece {
            more: 1,
            uncompressed_size: 100,
            piece: vec![0x78, 0x9C, 1, 2, 3],
        };
        let msg = DownloadMessage::Chunk(chunk.clone());
        let mut bs = BitStream::new();
        msg.encode(&mut bs);
        assert_eq!(bs.bytes_used(), 15);
        assert_eq!(DownloadMessage::decode(&mut bs).expect("decode chunk"), msg);
        let mut bs2 = BitStream::new();
        chunk.encode(&mut bs2);
        assert_eq!(
            DownloadChunkPiece::decode(&mut bs2).expect("decode piece"),
            chunk
        );
        // arg 2 verify.
        let mut bs = BitStream::new();
        DownloadMessage::Verify(0xDEAD_BEEF).encode(&mut bs);
        assert_eq!(bs.as_bytes(), &[2, 0xEF, 0xBE, 0xAD, 0xDE]);
        assert_eq!(
            DownloadMessage::decode(&mut bs).expect("decode verify"),
            DownloadMessage::Verify(0xDEAD_BEEF)
        );
        // arg 5 start + arg 6 redirect via dispatch.
        let start = DownloadMessage::Start(ModelFileStart {
            file_type: 1,
            crc: 12345,
        });
        let mut bs = BitStream::new();
        start.encode(&mut bs);
        assert_eq!(DownloadMessage::decode(&mut bs).expect("decode start"), start);
        let redirect = DownloadMessage::Redirect(ModelUrl {
            file_type: 2,
            file_checksum: 777,
            download_link: b"http://example.com/a b.txd".to_vec(),
        });
        let mut bs = BitStream::new();
        redirect.encode(&mut bs);
        // URL mentah: spasi tidak di-encode.
        assert!(bs.as_bytes().windows(3).any(|w| w == b"a b"));
        assert_eq!(
            DownloadMessage::decode(&mut bs).expect("decode redirect"),
            redirect
        );
        // arg tak dikenal.
        let mut bs = BitStream::new();
        DownloadMessage::Unknown(9).encode(&mut bs);
        assert_eq!(
            DownloadMessage::decode(&mut bs).expect("decode unknown"),
            DownloadMessage::Unknown(9)
        );
    }

    #[test]
    fn player_connect_25_h03_schema_example_inferensi() {
        // H-03 adalah CONTOH SKEMA (INFERENSI), bukan gate byte-eksak —
        // test ini assert decode field contoh itu berhasil + roundtrip.
        // Input dari vectors.jsonl (label INFERENSI, D-21).
        let raw = unhex("DE0F0000000646617268616E000000000008302E33444C2D523100000000");
        let mut bs = BitStream::from_bytes(&raw, true);
        let pc = PlayerConnect::decode(&mut bs).expect("decode H-03");
        assert_eq!(pc.version, 4062);
        assert_eq!(pc.version, CLIENT_VERSION_03DL);
        assert_eq!(pc.modded, 0);
        assert_eq!(pc.name, b"Farhan");
        assert_eq!(pc.name_string(), "Farhan");
        assert_eq!(pc.challenge_response, 0);
        assert_eq!(pc.key, b"");
        assert_eq!(pc.version_string, b"0.3DL-R1");
        assert!(pc.is_using_official_client);
        assert_eq!(pc.omp_version, 0);
        // Roundtrip byte-eksak terhadap contoh skema.
        let mut out = BitStream::new();
        pc.encode(&mut out);
        assert_eq!(out.as_bytes(), raw.as_slice());
        // Token challenge: challenge ^ version == token (H-02).
        assert_eq!(auth_token(0x1234, 4062), 0x1234 ^ 0xFDE);
        assert_eq!(auth_token(0, 4062), 0xFDE);
    }

    #[test]
    fn player_connect_25_truncated_fails() {
        let mut bs = BitStream::from_bytes(&[0xDE, 0x0F, 0x00], true);
        assert_eq!(PlayerConnect::decode(&mut bs), None);
    }

    #[test]
    fn npc_connect_54_roundtrip() {
        let npc = NpcConnect {
            version: 4062,
            modded: 0,
            name: b"Bot1".to_vec(),
            challenge_response: 0xAABBCCDD,
        };
        let mut bs = BitStream::new();
        npc.encode(&mut bs);
        assert_eq!(bs.as_bytes(), &[0xDE, 0x0F, 0x00, 0x00, 0x00, 0x04, b'B', b'o', b't', b'1', 0xDD, 0xCC, 0xBB, 0xAA]);
        let decoded = NpcConnect::decode(&mut bs).expect("decode 54");
        assert_eq!(decoded, npc);
    }

    #[test]
    fn connection_reject_130_one_byte() {
        // Reason 1–4 per §4.3; padanan numerik NewConnectionResult BELUM (D-23).
        assert_eq!(REJECT_REASON_VERSION_MISMATCH, 1);
        assert_eq!(REJECT_REASON_INVALID_NAME, 2);
        assert_eq!(REJECT_REASON_MODDED_MISMATCH, 3);
        assert_eq!(REJECT_REASON_SLOT_OR_CHECK, 4);
        for reason in [1u8, 2, 3, 4] {
            let bs = encode_connection_reject(reason);
            assert_eq!(bs.as_bytes(), &[reason]);
            let mut bs2 = bs;
            assert_eq!(decode_connection_reject(&mut bs2), Some(reason));
        }
    }

    #[test]
    fn model_request_179_m01_byte_exact() {
        // M-01 (TERAMATI): contoh byte dari vectors.jsonl.
        let expected = unhex("0000000001000000010000000090010000204E0000DDCCBBAA4433221139300000851A00000000");
        let req = ModelRequest {
            pool_id: 0,
            count: 1,
            model_type: 1,
            virtual_world: 0,
            base_id: 400,
            new_id: 20000,
            dff_checksum: 0xAABBCCDD,
            txd_checksum: 0x11223344,
            dff_size: 12345,
            txd_size: 6789,
            time_on: 0,
            time_off: 0,
        };
        let mut bs = BitStream::new();
        req.encode(&mut bs);
        assert_eq!(bs.bits_used(), 312); // 9×32 + 3×8
        assert_eq!(bs.as_bytes(), expected.as_slice());
        let decoded = ModelRequest::decode(&mut bs).expect("decode 179");
        assert_eq!(decoded, req);
    }

    #[test]
    fn file_checksum_request_181_182() {
        assert_eq!(file_request_rpc_id(FileType::Dff), 181);
        assert_eq!(file_request_rpc_id(FileType::Txd), 182);
        let bs = encode_file_checksum_request(0x11223344);
        assert_eq!(bs.as_bytes(), &[0x44, 0x33, 0x22, 0x11]);
        let mut bs2 = bs;
        assert_eq!(decode_file_checksum_request(&mut bs2), Some(0x11223344));
    }

    #[test]
    fn model_url_183_m05_byte_exact_byte6_unproven() {
        // M-05: byte 6 + type + checksum + link. Byte 6 BELUM TERBUKTI
        // (D-27); varian URL ini INFERENSI (TERAMATI untuk open.mp).
        let expected = unhex("06004433221126687474703A2F2F3132372E302E302E313A373737372F6D6F64656C732F32303030302E646666");
        let url = ModelUrl {
            file_type: 0,
            file_checksum: 287454020, // 0x11223344
            download_link: b"http://127.0.0.1:7777/models/20000.dff".to_vec(),
        };
        let mut bs = BitStream::new();
        url.encode(&mut bs);
        assert_eq!(bs.as_bytes(), expected.as_slice());
        let decoded = ModelUrl::decode(&mut bs).expect("decode 183 url");
        assert_eq!(decoded, url);
        // Byte pertama bukan 6 → decode gagal.
        let mut bad = BitStream::from_bytes(&[0x05, 0x00, 0x44, 0x33, 0x22, 0x11, 0x00], true);
        assert_eq!(ModelUrl::decode(&mut bad), None);
    }

    #[test]
    fn model_file_start_183_arg5() {
        let start = ModelFileStart {
            file_type: 1,
            crc: 0xAABBCCDD,
        };
        let mut bs = BitStream::new();
        start.encode(&mut bs);
        assert_eq!(bs.as_bytes(), &[0x05, 0x01, 0xDD, 0xCC, 0xBB, 0xAA]);
        let decoded = ModelFileStart::decode(&mut bs).expect("decode 183 start");
        assert_eq!(decoded, start);
    }

    #[test]
    fn finish_download_184_and_completed_185_m06_m07() {
        // M-06/M-07: 184 tanpa payload dibaca → 185 kosong.
        let mut empty = BitStream::new();
        assert!(decode_finish_download(&mut empty));
        let mut with_bits = BitStream::from_bytes(&[0x80], true);
        assert!(decode_finish_download(&mut with_bits));
        let done = encode_download_completed();
        assert_eq!(done.bits_used(), 0);
        assert_eq!(done.as_bytes(), &[] as &[u8]);
        // RPC 40 juga kosong (§4.8).
        let close = encode_player_close();
        assert_eq!(close.bits_used(), 0);
    }

    #[test]
    fn player_stream_in_32_dl_variant() {
        let psi = PlayerStreamIn {
            player_id: 7,
            team: 1,
            skin: 285,
            custom_skin: 20000,
            pos: [100.0, -50.5, 10.25],
            angle: 90.0,
            colour_rgba: 0xFF0000FF,
            fighting_style: 4,
            skill_level: [100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1100],
            is_dl: true,
        };
        let mut bs = BitStream::new();
        psi.encode(&mut bs);
        // DL: 2+1+4+4+12+4+4+1+22 = 54 byte.
        assert_eq!(bs.bytes_used(), 54);
        let decoded = PlayerStreamIn::decode(&mut bs, true).expect("decode 32 DL");
        assert_eq!(decoded, psi);
        // Non-DL: 50 byte (tanpa CustomSkin).
        let mut psi2 = psi.clone();
        psi2.is_dl = false;
        let mut bs2 = BitStream::new();
        psi2.encode(&mut bs2);
        assert_eq!(bs2.bytes_used(), 50);
        let decoded2 = PlayerStreamIn::decode(&mut bs2, false).expect("decode 32 non-DL");
        assert_eq!(decoded2.player_id, 7);
        assert_eq!(decoded2.custom_skin, 0);
    }

    #[test]
    fn create_object_44_attachment_conditional() {
        // Tanpa attachment + tanpa material: 40 byte.
        let base = CreateObject {
            object_id: 5,
            model_id: 1337,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 0.0],
            draw_distance: 300.0,
            camera_collision: true,
            attachment: ObjectAttachment::None,
            materials: vec![],
            is_dl: true,
        };
        let mut bs = BitStream::new();
        base.encode(&mut bs).expect("encode 44");
        assert_eq!(bs.bytes_used(), 40);
        // Spot-check: object_id LE, model_id LE, attach IDs = 0xFFFF.
        let b = bs.as_bytes();
        assert_eq!(&b[0..2], &[0x05, 0x00]);
        assert_eq!(&b[2..6], &[0x39, 0x05, 0x00, 0x00]); // 1337
        assert_eq!(&b[35..39], &[0xFF, 0xFF, 0xFF, 0xFF]); // attach veh/obj
        assert_eq!(b[39], 0); // MaterialsCount
        // Dengan attachment vehicle: +25 byte (12+12+1) = 65 byte.
        let mut att = base.clone();
        att.attachment = ObjectAttachment::Vehicle {
            id: 3,
            offset: [0.5, 0.0, 0.0],
            rotation: [0.0, 90.0, 0.0],
            sync_rotation: 1,
        };
        let mut bs2 = BitStream::new();
        att.encode(&mut bs2).expect("encode 44 attached");
        assert_eq!(bs2.bytes_used(), 65);
        // Material Default: +19 byte (1 type + 1 slot + 2 model +
        // 5 DynStr8 "txd1" + 6 DynStr8 "font1" + 4 colour) = 59 byte.
        // (Hitungan lama "1+1+2+5+5+4=18" salah: "font1" 5 karakter +
        // 1 byte panjang = 6, bukan 5.)
        let mut mat = base.clone();
        mat.materials = vec![ObjectMaterial::Default(ObjectMaterialDefault {
            slot: 0,
            model: 18631,
            text_or_txd: b"txd1".to_vec(),
            font_or_texture: b"font1".to_vec(),
            colour_abgr: 0xFF112233,
        })];
        let mut bs3 = BitStream::new();
        mat.encode(&mut bs3).expect("encode 44 material");
        assert_eq!(bs3.bytes_used(), 59);
    }

    // -- W7-1: encoder layout TERAMATI --

    #[test]
    fn w7_stream_in_vehicle_164_layout() {
        let v = StreamInVehicle {
            vehicle_id: 7,
            model_id: 411,
            pos: [1.0, 2.0, 3.0],
            angle: 90.0,
            spawn_colour1: 3,
            spawn_colour2: 6,
            health: 1000.0,
            interior: 0,
            damage_panels: 0x11223344,
            damage_doors: 0x55667788,
            damage_lights: 1,
            damage_tires: 2,
            siren: 1,
            components: [1008, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            paintjob: 2,
            colour1: 10,
            colour2: 20,
        };
        // Vektor byte penuh R2a (bulk 40 + bulk 23): damage
        // doors 0x55667788 di offset 29 SEBELUM panels
        // 0x11223344 di offset 33 (veh+0xaa lalu +0xae).
        assert_eq!(
            v.encode().as_bytes(),
            &[
                7, 0, 155, 1, 0, 0, // vid, model 411
                0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, // pos
                0, 0, 180, 66, // angle 90
                3, 6, // spawn colours
                0, 0, 122, 68, // health 1000
                0, // interior
                136, 119, 102, 85, // doors
                68, 51, 34, 17, // panels
                1, 2, 1, // lights, tires, siren
                9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, // mods
                3, // paintjob 2+1
                10, 0, 0, 0, 20, 0, 0, 0, // colour1/2 kini
            ]
        );
    }

    #[test]
    fn w7_scm_params_velocity_skill_ammo() {
        // RPC 96 vektor penuh: i16 -1, i32 type 3, i32 vid 7,
        // i32 data1 10, i32 data2 20.
        let bs = encode_scm_event(-1, 3, 7, 10, 20);
        assert_eq!(
            bs.as_bytes(),
            &[255, 255, 3, 0, 0, 0, 7, 0, 0, 0, 10, 0, 0, 0, 20, 0, 0, 0]
        );
        let p = VehicleParams16::from_parts([1, 0, -1, 0, 1, 0, 1], -1, [1, 1, 0, 0], [0, 1, 1, 0]);
        assert!(p.needs_stream_in_send());
        assert!(!VehicleParams16::default().needs_stream_in_send());
        // RPC 24 vektor penuh: u16 vid + 16 byte params
        // [engine..objective, byte7, doors×4, windows×4].
        let bs = encode_vehicle_params(7, &p);
        assert_eq!(
            bs.as_bytes(),
            &[7, 0, 1, 0, 255, 0, 1, 0, 1, 255, 1, 1, 0, 0, 0, 1, 1, 0]
        );
        // RPC 91 vektor penuh: u8 discriminator 1 (angular) +
        // 3×f32; discriminator 0 untuk velocity.
        let bs = encode_vehicle_velocity(true, [1.0, 2.0, 3.0]);
        assert_eq!(
            bs.as_bytes(),
            &[1, 0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64]
        );
        let bs = encode_vehicle_velocity(false, [1.0, 2.0, 3.0]);
        assert_eq!(bs.as_bytes()[0], 0);
        assert_eq!(&bs.as_bytes()[1..], &[0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64]);
        let bs = encode_set_player_skill_level(5, -3, 500);
        assert_eq!(bs.as_bytes(), &[5, 0, 0xFD, 0xFF, 0xFF, 0xFF, 0xF4, 0x01]);
        let bs = encode_set_player_ammo(30, 100);
        assert_eq!(bs.as_bytes(), &[30, 100, 0]);
    }

    #[test]
    fn w7_camera_animation_crime_checkpoint() {
        assert_eq!(camera_cut_clamp(0), 2);
        assert_eq!(camera_cut_clamp(1), 1);
        assert_eq!(camera_cut_clamp(2), 2);
        assert_eq!(camera_cut_clamp(-5), 2);
        let bs = encode_interpolate_camera(true, [0.0; 3], [1.0; 3], 100, 0);
        assert_eq!(bs.bits_used(), 233);
        let bs = encode_apply_animation(0, b"PED", b"IDLE", 4.1, true, false, true, false, 100);
        assert_eq!(bs.bits_used(), 156);
        let bs = encode_play_crime_report(1, 1, 411, 3, 5, [10.0, 20.0, 3.0]);
        assert_eq!(bs.as_bytes().len(), 30);
        let bs = encode_set_player_checkpoint([1.0, 2.0, 3.0], 4.0);
        assert_eq!(bs.as_bytes().len(), 16);
        let bs = encode_set_player_race_checkpoint(1, [0.0; 3], [1.0; 3], 7.0);
        assert_eq!(bs.as_bytes().len(), 29);
    }

    #[test]
    fn r2c_ammo_skill_checkpoint_camera_vectors() {
        // RPC 145 SetPlayerAmmo (handler 0x80e7df0/037 0x80dc4e0):
        // u8 weaponid langsung + u16 ammo.
        assert_eq!(encode_set_player_ammo(30, 1000).as_bytes(), &[30, 0xE8, 0x03]);
        // RPC 34 SetPlayerSkillLevel (core 0x80d8d20/037 0x80ce400):
        // u16 pid + i32 skill (negatif apa adanya) + u16 level.
        assert_eq!(
            encode_set_player_skill_level(5, -3, 500).as_bytes(),
            &[5, 0, 0xFD, 0xFF, 0xFF, 0xFF, 0xF4, 0x01]
        );
        // RPC 107 SetPlayerCheckpoint (update 0x80d6e00): 4×f32.
        // Disable-nya RPC 37 payload kosong (param2==0, tanpa tulis).
        assert_eq!(
            encode_set_player_checkpoint([1.0, 2.0, 3.0], 4.0).as_bytes(),
            &[0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, 0, 0, 128, 64]
        );
        // RPC 38 SetPlayerRaceCheckpoint (update 0x80d71a0):
        // u8 type + 7×f32. Disable-nya RPC 39 payload kosong.
        assert_eq!(
            encode_set_player_race_checkpoint(1, [1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 7.0)
                .as_bytes(),
            &[
                1, 0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, 0, 0, 128, 64, 0, 0, 160, 64, 0,
                0, 192, 64, 0, 0, 224, 64
            ]
        );
        // Camera cut: handler membaca byte argumen saja
        // (0x80e68b0/0x80e6e20/0x80e70a0) — 257 dan -255 ber-byte 1.
        assert_eq!(camera_cut_clamp(257), 1);
        assert_eq!(camera_cut_clamp(-255), 1);
        assert_eq!(camera_cut_clamp(256), 2);
        assert_eq!(camera_cut_clamp(258), 2);
        // RPC 158 SetPlayerCameraLookAt: 3×f32 + cut u8 ter-clamp.
        assert_eq!(
            encode_set_player_camera_look_at([1.0, 2.0, 3.0], 257).as_bytes(),
            &[0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, 1]
        );
        // RPC 82 InterpolateCamera: bit discriminator (Pos Write1
        // 0x80e6e20, LookAt Write0 0x80e70a0) + 6×f32 + i32 time
        // + cut u8; 233 bit, byte terakhir parsial.
        let pos = encode_interpolate_camera(true, [1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 1000, 257);
        assert_eq!(pos.bits_used(), 233);
        assert_eq!(
            pos.as_bytes(),
            &[
                128, 0, 64, 31, 128, 0, 0, 32, 0, 0, 32, 32, 0, 0, 64, 32, 0, 0, 80, 32, 0, 0,
                96, 32, 116, 1, 128, 0, 0, 128
            ]
        );
        let look = encode_interpolate_camera(false, [1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 1000, 257);
        assert_eq!(look.bits_used(), 233);
        assert_eq!(
            look.as_bytes(),
            &[
                0, 0, 64, 31, 128, 0, 0, 32, 0, 0, 32, 32, 0, 0, 64, 32, 0, 0, 80, 32, 0, 0, 96,
                32, 116, 1, 128, 0, 0, 128
            ]
        );
        // RPC 81 AttachCameraToObject/PlayerObject (0x80e6c20 /
        // 0x80e6d10): hanya u16 objectid, TANPA bit discriminator.
        assert_eq!(encode_attach_camera(0x1234).as_bytes(), &[0x34, 0x12]);
    }

    #[test]
    fn r2d_animation_crime_moveobject_153_actor_vectors() {
        // RPC 86 ApplyAnimation (handler 0x80ea4b0/037 0x80deba0):
        // u16 pid, u8len+lib, u8len+name, f32 delta, bit
        // loop/lockx/locky/freeze, i32 time — tanpa bit forcesync.
        // 156 bit; ekor bit 1010 + time 100 tergeser 4 bit.
        let bs = encode_apply_animation(7, b"PED", b"IDLE", 4.0, true, false, true, false, 100);
        assert_eq!(bs.bits_used(), 156);
        assert_eq!(
            bs.as_bytes(),
            &[
                7, 0, 3, b'P', b'E', b'D', 4, b'I', b'D', b'L', b'E', 0, 0, 128, 64, 0xA6,
                0x40, 0, 0, 0
            ]
        );
        // Panjang lib/name = byte rendah strlen (wrap handler,
        // bukan clamp 255): 256 byte -> len 0 tanpa byte,
        // 257 byte -> len 1 + 1 byte.
        let lib256 = vec![b'A'; 256];
        let name257 = vec![b'B'; 257];
        let bs = encode_apply_animation(7, &lib256, &name257, 4.0, false, false, false, false, 0);
        assert_eq!(&bs.as_bytes()[..5], &[7, 0, 0, 1, b'B']);
        // RPC 87 ClearAnimations (0x80ea900): hanya u16 pid.
        assert_eq!(encode_clear_animations(0x1234).as_bytes(), &[0x34, 0x12]);
        // RPC 112 PlayCrimeReport (0x80f28c0/037 0x80e6fb0):
        // u16 suspect, i32 inVehicle/model/colour/crime, pos3.
        assert_eq!(
            encode_play_crime_report(1, 1, 411, 3, 5, [10.0, 20.0, 3.0]).as_bytes(),
            &[
                1, 0, 1, 0, 0, 0, 155, 1, 0, 0, 3, 0, 0, 0, 5, 0, 0, 0, 0, 0, 32, 65, 0, 0,
                160, 65, 0, 0, 64, 64
            ]
        );
        // RPC 99 MoveObject (0x80ec7b0/037 0x80e0ea0): u16 id,
        // from3, to3, speed, rot3 (10xf32), broadcast semua.
        assert_eq!(
            encode_move_object(9, [1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 2.5, [0.0, 90.0, 180.0])
                .as_bytes(),
            &[
                9, 0, 0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, 0, 0, 128, 64, 0, 0, 160, 64,
                0, 0, 192, 64, 0, 0, 32, 64, 0, 0, 0, 0, 0, 0, 180, 66, 0, 0, 52, 67
            ]
        );
        // RPC 122 StopObject (0x80ecc20): hanya u16 id.
        assert_eq!(encode_stop_object(9).as_bytes(), &[9, 0]);
        // Flag TextDraw: alignment argumen byte saja (core
        // 0x8156b80 movzbl) — 257/258/259 = 1/2/3, 256 = 0.
        assert_eq!(textdraw_alignment_bits(257), 2);
        assert_eq!(textdraw_alignment_bits(258), 8);
        assert_eq!(textdraw_alignment_bits(259), 4);
        assert_eq!(textdraw_alignment_bits(256), 0);
        assert_eq!(textdraw_alignment_bits(-255), 2);
        // RPC 153 SetPlayerSkin varian 037 (native 0x80d7ce0):
        // u32 pid + u32 skin verbatim (400 > 311 tidak di-clamp).
        let skin037 = SetPlayerSkin {
            player_id: 7,
            skin: 400,
            custom_skin: 20001,
            is_dl: false,
        };
        let mut bs = BitStream::new();
        skin037.encode(&mut bs);
        assert_eq!(bs.as_bytes(), &[7, 0, 0, 0, 144, 1, 0, 0]);
        // RPC 171 ShowActor varian 037 (0x8094c60 bulk 27B):
        // u16 id, i32 skin verbatim 400 (>311, tanpa clamp),
        // pos3, angle, health, u8 invulnerable.
        let actor037 = ShowActorForPlayer {
            actor_id: 2,
            skin_id: 400,
            custom_skin: 20001,
            position: [10.0, 20.0, 3.0],
            angle: 180.0,
            health: 100.0,
            invulnerable: true,
            is_dl: false,
        };
        let mut bs = BitStream::new();
        actor037.encode(&mut bs);
        assert_eq!(
            bs.as_bytes(),
            &[
                2, 0, 144, 1, 0, 0, 0, 0, 32, 65, 0, 0, 160, 65, 0, 0, 64, 64, 0, 0, 52, 67,
                0, 0, 200, 66, 1
            ]
        );
    }

    #[test]
    fn w7_menu76_material84_component_tables() {
        let m = MenuInit {
            menu_id: 1,
            two_columns: true,
            title: b"Judul".to_vec(),
            x: 50.0,
            y: 100.0,
            col1_width: 150.0,
            col2_width: 100.0,
            menu_enabled: true,
            row_enabled: [true; 12],
            header1: Vec::new(),
            items1: vec![b"A".to_vec()],
            header2: Vec::new(),
            items2: vec![],
        };
        let bs = m.encode();
        let b = bs.as_bytes();
        assert_eq!(b[0], 1);
        assert_eq!(i32::from_le_bytes(b[1..5].try_into().unwrap()), 1);
        assert_eq!(&b[5..10], b"Judul");
        // 1+4+32+16+4+48+32+1+32+32+1 = 203
        assert_eq!(b.len(), 203);
        assert_eq!(swap_rb(0x11223344), 0x11443322);
        let mat = ObjectMaterial::Default(ObjectMaterialDefault {
            slot: 2,
            model: 19379,
            text_or_txd: b"mytxd".to_vec(),
            font_or_texture: b"mytex".to_vec(),
            colour_abgr: swap_rb(0x11223344),
        });
        let bs = encode_set_player_object_material(9, &mat);
        let b = bs.as_bytes();
        assert_eq!(&b[0..2], &[9, 0]);
        assert_eq!(b[2], 1); // type Default = 1 (bukan 0)
        // Slot/kompatibilitas komponen TERAMATI.
        assert_eq!(component_slot_for(1008, 411), Some(5)); // nitro
        assert_eq!(component_slot_for(1026, 411), None); // khusus 560
        assert_eq!(component_slot_for(1026, 560), Some(3));
        assert_eq!(component_slot_for(1088, 411), None); // slot 8 dilewati
        assert_eq!(component_slot_for(1193, 411), None); // di luar 194
        assert_eq!(textdraw_alignment_bits(1), 2);
        assert_eq!(textdraw_alignment_bits(2), 8);
        assert_eq!(textdraw_alignment_bits(3), 4);
        assert_eq!(textdraw_alignment_bits(0), 0);
    }

    #[test]
    fn r2b_rpc76_84_44_75_full_byte_vectors() {
        // R2b: verifikasi ulang lawan decompile pengirim/core
        // 03DL+037 (urutan tulis identik kedua binary):
        // 76 init 0x80b33e0/0x80aa790, 75 handler
        // 0x80ef440/0x80e3b30, 84 handler 0x80ee2c0 (Default)
        // + 0x80ee740 (Text), 44 stream-in 0x80d2880 +
        // penulis material 0x80d24e0. Keempatnya sudah
        // TERAMATI dari W7-1; tidak ditemukan bug layout.
        let fixed32 = |s: &[u8]| {
            let mut b = [0u8; 32];
            b[..s.len()].copy_from_slice(s);
            b
        };
        // RPC 76 satu kolom: tanpa col2width/header2/count2;
        // menuEnabled i32 1, row ke-12 disabled = 0
        // (disable core menulis 0 ke +0x1301/+0x1305).
        let mut row_enabled = [true; 12];
        row_enabled[11] = false;
        let m1 = MenuInit {
            menu_id: 3,
            two_columns: false,
            title: b"Menu".to_vec(),
            x: 50.0,
            y: 100.0,
            col1_width: 150.0,
            col2_width: 999.0, // tak ditulis di 1 kolom
            menu_enabled: true,
            row_enabled,
            header1: b"Head".to_vec(),
            items1: vec![b"A".to_vec(), b"B".to_vec()],
            header2: b"ignored".to_vec(),
            items2: vec![b"ignored".to_vec()],
        };
        let mut expect76: Vec<u8> = vec![3, 0, 0, 0, 0];
        expect76.extend(fixed32(b"Menu"));
        expect76.extend([0, 0, 72, 66, 0, 0, 200, 66, 0, 0, 22, 67]);
        expect76.extend([1, 0, 0, 0]); // menuEnabled
        for _ in 0..11 {
            expect76.extend([1, 0, 0, 0]);
        }
        expect76.extend([0, 0, 0, 0]); // row 12 disabled
        expect76.extend(fixed32(b"Head"));
        expect76.push(2);
        expect76.extend(fixed32(b"A"));
        expect76.extend(fixed32(b"B"));
        assert_eq!(expect76.len(), 198);
        assert_eq!(m1.encode().as_bytes(), expect76.as_slice());
        // RPC 76 dua kolom + menu disabled (i32 0).
        let m2 = MenuInit {
            menu_id: 1,
            two_columns: true,
            title: b"Judul".to_vec(),
            x: 50.0,
            y: 100.0,
            col1_width: 150.0,
            col2_width: 100.0,
            menu_enabled: false,
            row_enabled: [true; 12],
            header1: Vec::new(),
            items1: vec![b"A".to_vec()],
            header2: b"H2".to_vec(),
            items2: vec![b"X".to_vec()],
        };
        let mut expect76b: Vec<u8> = vec![1, 1, 0, 0, 0];
        expect76b.extend(fixed32(b"Judul"));
        expect76b.extend([
            0, 0, 72, 66, 0, 0, 200, 66, 0, 0, 22, 67, 0, 0, 200, 66,
        ]);
        expect76b.extend([0, 0, 0, 0]); // menu disabled
        for _ in 0..12 {
            expect76b.extend([1, 0, 0, 0]);
        }
        expect76b.extend(fixed32(b""));
        expect76b.push(1);
        expect76b.extend(fixed32(b"A"));
        expect76b.extend(fixed32(b"H2"));
        expect76b.push(1);
        expect76b.extend(fixed32(b"X"));
        assert_eq!(expect76b.len(), 235);
        assert_eq!(m2.encode().as_bytes(), expect76b.as_slice());
        // RPC 75: objectid u16, playerid u16, 6xf32 persis
        // urutan argumen +0xc..+0x20.
        let bs = encode_attach_object_to_player(9, 4, [1.0, 2.0, 3.0, 0.5, -0.5, 90.0]);
        assert_eq!(
            bs.as_bytes(),
            &[
                9, 0, 4, 0, 0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, 0, 0, 0, 63, 0, 0, 0,
                191, 0, 0, 180, 66,
            ]
        );
        // RPC 84 Default: oid, type1, slot, model u16,
        // dynStr8 txd, dynStr8 texture, colour ABGR
        // (swap_rb(0x11223344) = 0x11443322).
        let mat = ObjectMaterial::Default(ObjectMaterialDefault {
            slot: 2,
            model: 19379,
            text_or_txd: b"mytxd".to_vec(),
            font_or_texture: b"mytex".to_vec(),
            colour_abgr: swap_rb(0x11223344),
        });
        assert_eq!(
            encode_set_player_object_material(9, &mat).as_bytes(),
            &[
                9, 0, 1, 2, 179, 75, 5, b'm', b'y', b't', b'x', b'd', 5, b'm', b'y', b't',
                b'e', b'x', 34, 51, 68, 17,
            ]
        );
        // RPC 84 Text: oid, type2, slot, size, dynStr8 font,
        // fontsize, bold, fontcolour, backcolour, alignment,
        // teks Huffman apa adanya (disuplai pemanggil).
        let mat_text = ObjectMaterial::Text(ObjectMaterialText {
            slot: 3,
            material_size: 5,
            font: b"Arial".to_vec(),
            font_size: 24,
            bold: 1,
            font_colour: 0xFFFF_FFFF,
            back_colour: 0xFF00_0000,
            alignment: 1,
            text_compressed: vec![0xAA, 0xBB],
        });
        assert_eq!(
            encode_set_player_object_material(9, &mat_text).as_bytes(),
            &[
                9, 0, 2, 3, 5, 5, b'A', b'r', b'i', b'a', b'l', 24, 1, 255, 255, 255, 255,
                0, 0, 0, 255, 1, 170, 187,
            ]
        );
        // RPC 44 tanpa attach/material: 40 byte penuh,
        // noCameraCol = !camera_collision = 0, attach
        // 0xFFFF/0xFFFF tanpa offset, count 0.
        let base = CreateObject {
            object_id: 5,
            model_id: 1337,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 0.0],
            draw_distance: 300.0,
            camera_collision: true,
            attachment: ObjectAttachment::None,
            materials: vec![],
            is_dl: true,
        };
        let mut bs = BitStream::new();
        base.encode(&mut bs).expect("encode 44 base");
        assert_eq!(
            bs.as_bytes(),
            &[
                5, 0, 57, 5, 0, 0, 0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, 0, 0, 0, 0, 0, 0,
                0, 0, 0, 0, 0, 0, 0, 0, 150, 67, 0, 255, 255, 255, 255, 0,
            ]
        );
        // RPC 44 attach vehicle + material Default+Text:
        // model custom -2000 verbatim di encoder (substitusi
        // base untuk penonton 037 hidup di wire, bukan di
        // sini; QUESTION_MARK 18631 tidak pernah dihasilkan
        // binary — W7-3), noCameraCol 1, offset 6xf32 +
        // syncRotation hanya karena attach != 0xFFFF.
        let full = CreateObject {
            object_id: 5,
            model_id: -2000,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 90.0, 0.0],
            draw_distance: 300.0,
            camera_collision: false,
            attachment: ObjectAttachment::Vehicle {
                id: 3,
                offset: [0.5, 0.0, 0.0],
                rotation: [0.0, 90.0, 0.0],
                sync_rotation: 1,
            },
            materials: vec![
                ObjectMaterial::Default(ObjectMaterialDefault {
                    slot: 0,
                    model: 18631,
                    text_or_txd: b"txd1".to_vec(),
                    font_or_texture: b"font1".to_vec(),
                    colour_abgr: 0xFF11_2233,
                }),
                ObjectMaterial::Text(ObjectMaterialText {
                    slot: 1,
                    material_size: 5,
                    font: b"Arial".to_vec(),
                    font_size: 24,
                    bold: 1,
                    font_colour: 0xFFFF_FFFF,
                    back_colour: 0xFF00_0000,
                    alignment: 1,
                    text_compressed: vec![0xAA, 0xBB],
                }),
            ],
            is_dl: true,
        };
        let mut bs = BitStream::new();
        full.encode(&mut bs).expect("encode 44 full");
        assert_eq!(
            bs.as_bytes(),
            &[
                5, 0, 48, 248, 255, 255, 0, 0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, 0, 0, 0,
                0, 0, 0, 180, 66, 0, 0, 0, 0, 0, 0, 150, 67, 1, 3, 0, 255, 255, 0, 0, 0, 63,
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 180, 66, 0, 0, 0, 0, 1, 2, 1, 0,
                199, 72, 4, b't', b'x', b'd', b'1', 5, b'f', b'o', b'n', b't', b'1', 51, 34,
                17, 255, 2, 1, 5, 5, b'A', b'r', b'i', b'a', b'l', 24, 1, 255, 255, 255,
                255, 0, 0, 0, 255, 1, 170, 187,
            ]
        );
    }

    #[test]
    fn set_player_virtual_world_48() {
        let bs = encode_set_player_virtual_world(-1);
        assert_eq!(bs.as_bytes(), &[0xFF, 0xFF, 0xFF, 0xFF]);
        let mut bs2 = bs;
        assert_eq!(decode_set_player_virtual_world(&mut bs2), Some(-1));
    }

    #[test]
    fn set_spawn_info_68_dl_variant() {
        let si = SetSpawnInfo {
            team_id: 0,
            model_id: 285,
            custom_model_id: 20000,
            unknown1: 0, // padding tak terpakai (Fase 6, TERAMATI)
            spawn: [100.0, 200.0, 10.0],
            z_angle: 45.0,
            weapons: [24, 25, 0],
            ammos: [100, 50, 0],
            is_dl: true,
        };
        let mut bs = BitStream::new();
        si.encode(&mut bs);
        // DL: 1+4+4+1+12+4+12+12 = 50 byte = bulk client persis.
        assert_eq!(bs.bytes_used(), 50);
        let decoded = SetSpawnInfo::decode(&mut bs, true).expect("decode 68 DL");
        assert_eq!(decoded, si);
        // Non-DL: 46 byte.
        let mut si2 = si.clone();
        si2.is_dl = false;
        let mut bs2 = BitStream::new();
        si2.encode(&mut bs2);
        assert_eq!(bs2.bytes_used(), 46);
    }

    #[test]
    fn spawn_block_unknown1_padding_offsets() {
        // Fase 6 (TERAMATI): unknown1 = padding u8 tak terpakai —
        // server tak pernah menulisnya, client samp.dll tak pernah
        // membacanya (apply 0x10003af0 / spawn exec 0x10003b20).
        // Offset: DL +9 (sesudah custom_model_id), 037 +5.
        // Nilai nonzero tetap lolos roundtrip apa adanya (client
        // mengabaikan), konstruktor produksi menulis 0.
        for (is_dl, offset, total) in [(true, 9usize, 50usize), (false, 5, 46)] {
            let si = SetSpawnInfo {
                team_id: 0xAB,
                model_id: 0x1122_3344,
                custom_model_id: 0x5566_7788,
                unknown1: 0xCD,
                spawn: [1.0, 2.0, 3.0],
                z_angle: 90.0,
                weapons: [1, 2, 3],
                ammos: [4, 5, 6],
                is_dl,
            };
            let mut bs = BitStream::new();
            si.encode(&mut bs);
            let bytes = bs.as_bytes();
            assert_eq!(bytes.len(), total, "is_dl={is_dl}");
            assert_eq!(bytes[offset], 0xCD, "unknown1 offset is_dl={is_dl}");
            // Byte tetangga: akhir model_id/custom_model_id di
            // offset-1, awal spawn.x (f32 1.0 LE = 00 00 80 3f) di
            // offset+1.
            assert_eq!(&bytes[offset + 1..offset + 5], &[0x00, 0x00, 0x80, 0x3f]);
            let decoded = SetSpawnInfo::decode(&mut bs, is_dl).expect("decode spawn");
            let mut expect = si.clone();
            if !is_dl {
                expect.custom_model_id = 0; // tak terkirim di varian 037
            }
            assert_eq!(decoded, expect);
        }
        // RPC128: selectable u8 menggeser blok +1 → unknown1 DL di
        // byte 10 payload.
        let resp = RequestClassResponse {
            selectable: 1,
            spawn: SetSpawnInfo {
                team_id: 0,
                model_id: 0,
                custom_model_id: 0,
                unknown1: 0,
                spawn: [0.0; 3],
                z_angle: 0.0,
                weapons: [0; 3],
                ammos: [0; 3],
                is_dl: true,
            },
        };
        let mut bs = BitStream::new();
        resp.encode(&mut bs);
        assert_eq!(bs.as_bytes().len(), 51);
        assert_eq!(bs.as_bytes()[10], 0);
    }

    #[test]
    fn set_player_attached_object_113_create_variants() {
        let att = SetPlayerAttachedObject {
            player_id: 3,
            index: 2,
            create: true,
            attachment: Some(AttachmentData {
                model: 18631,
                bone: 1,
                offset: [0.1, 0.2, 0.3],
                rotation: [0.0, 0.0, 0.0],
                scale: [1.0, 1.0, 1.0],
                colour1_abgr: 0xFFFFFFFF,
                colour2_abgr: 0xFF000000,
            }),
        };
        let mut bs = BitStream::new();
        att.encode(&mut bs);
        // 48 bit + 1 bit + 52*8 bit = 465 bit → 59 byte.
        assert_eq!(bs.bits_used(), 465);
        assert_eq!(bs.bytes_used(), 59);
        let decoded = SetPlayerAttachedObject::decode(&mut bs).expect("decode 113");
        assert_eq!(decoded, att);
        // Create=false: 49 bit → 7 byte.
        let del = SetPlayerAttachedObject {
            player_id: 3,
            index: 2,
            create: false,
            attachment: None,
        };
        let mut bs2 = BitStream::new();
        del.encode(&mut bs2);
        assert_eq!(bs2.bits_used(), 49);
        assert_eq!(bs2.bytes_used(), 7);
        let decoded2 = SetPlayerAttachedObject::decode(&mut bs2).expect("decode 113 del");
        assert_eq!(decoded2, del);
    }

    /// Fase 7 (W7-3): nama tombol additional key 1/2/3.
    /// Kode dari samp.dll `0x100ab810` (TERAMATI disasm
    /// `w7-client-100ab810.asm.txt`): field pad +0x16→1,
    /// +0x14→2, +0x12→3. Nama field CControllerState
    /// (DPadRight/Left/Down) INFERENSI berjangkar 15/15 dari
    /// pembangun keys `0x100af1d0` (layout + semantik kontrol
    /// GTA cocok semua bit). Nilai keys32 TERAMATI dari store
    /// server (worker3: 0x40→0x10000, 0x80→0x20000,
    /// 0xc0→0x40000); nama KEY_YES/KEY_NO/KEY_CTRL_BACK dari
    /// open.mp SDK `values.hpp` enum Key.
    #[test]
    fn additional_key_button_names_w7() {
        assert_eq!(additional_key_keys32(1), KEY_YES);
        assert_eq!(additional_key_keys32(2), KEY_NO);
        assert_eq!(additional_key_keys32(3), KEY_CTRL_BACK);
        assert_eq!(additional_key_keys32(0), 0);
        assert_eq!(additional_key_keys32(4), 0);
        assert_eq!(KEY_YES, 65_536);
        assert_eq!(KEY_NO, 131_072);
        assert_eq!(KEY_CTRL_BACK, 262_144);
        assert_eq!(additional_key_name(1), Some("KEY_YES"));
        assert_eq!(additional_key_name(2), Some("KEY_NO"));
        assert_eq!(additional_key_name(3), Some("KEY_CTRL_BACK"));
        assert_eq!(additional_key_name(0), None);
        assert_eq!(additional_key_gta_button(1), Some("DPadRight"));
        assert_eq!(additional_key_gta_button(2), Some("DPadLeft"));
        assert_eq!(additional_key_gta_button(3), Some("DPadDown"));
        assert_eq!(additional_key_gta_button(0), None);
        // Tabel keys u16 dari pembangun client 0x100af1d0.
        assert_eq!(key_name(KEY_ACTION), Some("KEY_ACTION"));
        assert_eq!(key_name(KEY_ANALOG_RIGHT), Some("KEY_ANALOG_RIGHT"));
        assert_eq!(key_name(KEY_YES), Some("KEY_YES"));
        assert_eq!(key_name(0), None);
        assert_eq!(key_name(3), None);
    }

    #[test]
    fn set_player_skin_153_dl_variant() {
        let skin = SetPlayerSkin {
            player_id: 7,
            skin: 285,
            custom_skin: 20000,
            is_dl: true,
        };
        let mut bs = BitStream::new();
        skin.encode(&mut bs);
        // DL: u16 + u32 + u32 = 10 byte (3 ReadBits client).
        assert_eq!(bs.bytes_used(), 10);
        assert_eq!(bs.as_bytes(), &[0x07, 0x00, 0x1D, 0x01, 0x00, 0x00, 0x20, 0x4E, 0x00, 0x00]);
        let decoded = SetPlayerSkin::decode(&mut bs, true).expect("decode 153 DL");
        assert_eq!(decoded, skin);
        // Non-DL: u32 + u32 = 8 byte.
        let mut skin2 = skin;
        skin2.is_dl = false;
        let mut bs2 = BitStream::new();
        skin2.encode(&mut bs2);
        assert_eq!(bs2.bytes_used(), 8);
    }

    #[test]
    fn show_actor_for_player_171_dl_variant() {
        let actor = ShowActorForPlayer {
            actor_id: 2,
            skin_id: 285,
            custom_skin: 20000,
            position: [10.0, 20.0, 3.0],
            angle: 180.0,
            health: 100.0,
            invulnerable: false,
            is_dl: true,
        };
        let mut bs = BitStream::new();
        actor.encode(&mut bs);
        // DL: 2+4+4+12+4+4+1 = 31 byte = bulk client persis.
        assert_eq!(bs.bytes_used(), 31);
        let decoded = ShowActorForPlayer::decode(&mut bs, true).expect("decode 171 DL");
        assert_eq!(decoded, actor);
        // Non-DL: 27 byte.
        let mut actor2 = actor.clone();
        actor2.is_dl = false;
        let mut bs2 = BitStream::new();
        actor2.encode(&mut bs2);
        assert_eq!(bs2.bytes_used(), 27);
    }

    #[test]
    fn stubs_are_explicit_for_every_unimplemented_id() {
        // Semua ID tanpa encoder typed → Unimplemented { id, status, reference }.
        // Yang terimplementasi: 25, 32, 40, 44, 48, 54, 68, 113, 128, 129,
        // 130, 153, 155, 171, 179, 180, 181, 182, 183, 184, 185
        // (128/129/155/180 ditambah Fase 4c).
        let implemented = [
            25u8, 32, 40, 44, 48, 54, 68, 113, 128, 129, 130, 153, 155, 171, 179, 180, 181, 182,
            183, 184, 185,
        ];
        for e in RPC_TABLE {
            if implemented.contains(&e.id) {
                assert!(is_rpc_implemented(e.id), "id {} harus terimplementasi", e.id);
            } else {
                assert!(!is_rpc_implemented(e.id), "id {} harus stub", e.id);
                match unimplemented_rpc(e.id) {
                    RpcError::Unimplemented {
                        id,
                        status,
                        reference,
                    } => {
                        assert_eq!(id, e.id);
                        assert_eq!(status, e.format_status);
                        assert!(!reference.is_empty());
                    }
                    other => panic!("id {}: stub salah: {other:?}", e.id),
                }
            }
        }
        // Spot-check stub yang disebut tugas: SELISIH HITUNG 45/95/161,
        // BELUM 102/151/169/31/97, selisih §6 38/64/92/98/107/111/125/150.
        for id in [45u8, 95, 161, 102, 151, 169, 31, 97, 38, 64, 92, 98, 107, 111, 125, 150] {
            assert!(
                matches!(unimplemented_rpc(id), RpcError::Unimplemented { .. }),
                "id {id} harus stub"
            );
        }
        assert_eq!(
            unimplemented_rpc(45),
            RpcError::Unimplemented {
                id: 45,
                status: FormatStatus::CountMismatch,
                reference: "protocol-rpc.md §3.2 (B-4: selisih 1 field)",
            }
        );
        assert_eq!(
            unimplemented_rpc(102),
            RpcError::Unimplemented {
                id: 102,
                status: FormatStatus::Unproven,
                reference: "protocol-rpc.md §2.1/§3.3 (B-3/B-5: BELUM kedua arah; bulk client ambigu)",
            }
        );
        // ID tak dikenal → UnknownId.
        assert_eq!(unimplemented_rpc(0), RpcError::UnknownId(0));
        assert_eq!(unimplemented_rpc(200), RpcError::UnknownId(200));
    }
}
