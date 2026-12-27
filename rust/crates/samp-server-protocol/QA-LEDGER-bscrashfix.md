# SAMP BitStream Crash Fix — QA ledger (Rust, Fase 8)

Clean-room dari README publik AmyrAhmady/samp-bscrashfix (open.mp
team): plugin menambal read overrun `BitStream::ReadBits`,
`BitStream::Read`, dan `BitStream::ReadBool` (hanya Windows) di
server SA-MP; open.mp tidak terdampak. Source asli tidak dibaca.
Tidak ada `.inc`, native, maupun forward — plugin murni tambalan
memori, jadi di server Rust ini statusnya **core**, bukan crate
plugin: tidak ada yang perlu dipasang script.

## Penilaian jujur: sudah tertutup core Rust?

Sebagian besar ya sejak awal (semua reader mengembalikan
`None`/`false` melewati `bits_used`), tetapi audit batch ini
menemukan sisa kelas crash yang sama dan menutupnya di
`src/bitstream.rs`:

| Jalur | Sebelum | Sesudah |
|---|---|---|
| `ReadBits` (`read_bits_into`) | bounds-check ada, tapi `read_offset + bit_count` bisa wrap u32; output terlalu kecil hanya `debug_assert` → panic indeks di release | `checked_add`; output terlalu kecil ditolak `false`, offset tidak maju |
| `Read` (`read_bytes`) | `out.len() * 8` sebagai u32 bisa wrap; `read_offset + bits` bisa wrap | `checked_mul`/`checked_add`, gagal = `false` |
| `ReadBool` (`read_bool`) | sudah aman (`read_offset >= bits_used` → `None`) | tidak berubah, kini teruji eksplisit di akhir stream |
| DynStr8/16/32 | `vec![0u8; len]` SEBELUM validasi — len u32 `0xFFFFFFFF` dari paket malformed memaksa alokasi 4 GiB (OOM/abort) | len divalidasi terhadap sisa bit sebelum alokasi |
| `WriteBits`/`WriteBool` | sumber lebih pendek dari `bit_count` → panic indeks; `ensure_capacity` menolak ≥2³¹ bit tapi penulisan tetap lanjut melewati buffer | keduanya ditolak no-op aman |
| ctor `from_bytes`/`with_capacity_bytes` | `len * 8` wrap untuk data >512 MiB | dipotong ke batas u32 bit |

## Bukti

Test baru di `src/bitstream.rs` (semua paket malformed, tanpa
panic): `malformed_readbits_overrun_and_huge_count`,
`malformed_read_and_readbool_at_end`,
`malformed_dynstr_huge_len_no_huge_alloc`,
`malformed_write_short_source_and_truncated_sweep` (sweep truncasi
paket valid di semua panjang × semua reader).

| Item | Angka |
|---|---|
| Native/forward | 0/0 (tidak ada di plugin asli) |
| Test malformed baru | 4 |
| BELUM | tidak ada untuk permukaan plugin; perilaku tambalan biner Windows asli (hook alamat fungsi) tidak relevan di server Rust — yang direplikasi adalah jaminan tidak-crash-nya, bukan mekanisme hook-nya |

Credits: AmyrAhmady / open.mp team. Repo asli tidak menyatakan
licence di README/root (tidak ada file LICENSE) — fork EvilNathan
+ credits, licence asli tidak diklaim.
