//! samp-server-protocol — lapisan wire murni server SA-MP 0.3.7 R2-1 / 0.3DL R1.
//!
//! Crate 1 dari `samp-server-rust` (Fase 3.1, `re/phase2/crates-plan.md` §1).
//! Hanya std, tanpa dependensi eksternal. Target native
//! `x86_64-unknown-linux-gnu`; semua field wire tetap 32-bit/LE eksplisit.
//!
//! Label klaim mengikuti spesifikasi Fase 2:
//! **TERAMATI** = terlihat langsung di binary server / handler client / source open.mp;
//! **INFERENSI** = kesimpulan logis dari yang teramati;
//! **BELUM TERBUKTI** = tidak bisa diputuskan statis (ditandai D-xx/B-xx, jangan dikunci).
//!
//! Modul:
//! - [`bitstream`] — `BitStream` server (layout 0x111, inline 256 byte, MSB-first).
//! - [`rpc`] — tabel RPC (C→S 32/35, S→C 132/137) + encode/decode typed + stub eksplisit.
//! - [`query`] — builder/respons query UDP + flood gate 24 ms.
//! - [`rcon`] — framing RCON + dispatcher 20 perintah.
//! - [`config`] — parser `server.cfg` satu lapis.
//! - [`logfmt`] — format PESAN log (bagian sesudah prefix; prefix D-16 BELUM).

pub mod bitstream;
pub mod config;
pub mod logfmt;
pub mod query;
pub mod rcon;
pub mod rpc;

pub use bitstream::BitStream;
pub use config::{CfgValue, ServerConfig, parse_server_cfg};
pub use query::{FloodGate, QueryAction, QueryContext, QueryInfo, QueryPlayer, RuleValue};
pub use rcon::{RconFrame, RconOutcome, RconPlayer, INVALID_PASSWORD_MSG};
pub use rpc::{FileType, FormatStatus, ModelRequest, ModelUrl, NpcConnect, PlayerConnect, RpcEntry, RpcError};
