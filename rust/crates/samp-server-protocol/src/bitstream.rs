//! `BitStream` server — adaptasi dari client (`samp-protocol` crate, samp.dll).
//!
//! Semantik sama dengan client (fase 4 §4.3); alamat sisi server
//! (`protocol-rpc.md` §1.3, TERAMATI): ctor `0x804cbc0`/`0x804c8a0`,
//! ReadBits `0x804ce50`, bulk read `0x804cf40`, WriteBits `0x804d250`.
//!
//! Layout struct asli — **0x111 byte**:
//! ```text
//! +0x00  numberOfBitsUsed      u32
//! +0x04  numberOfBitsAllocated u32
//! +0x08  readOffset (bit)      u32
//! +0x0C  data                  u8*
//! +0x10  copyData              u8
//! +0x11  inline buffer         u8[256]
//! ```
//!
//! Perilaku yang direproduksi:
//! - ctor kosong: bitsUsed=0, bitsAllocated=`0x800` (2048 bit),
//!   readOffset=0, data=inline, copyData=1.
//! - ctor (data, bytes, copy): bitsUsed=bytes\*8, readOffset=0;
//!   copy & bytes==0 → data=NULL; copy & bytes<`0x100` → inline +
//!   memcpy, alloc=`0x800`; copy & bytes>=`0x100` → heap, alloc=bytes\*8.
//! - `ReadBits` MSB-first; `Read` (bulk) sejajar → memcpy, tidak sejajar
//!   → fallback ReadBits; `WriteBits` MSB-first.
//! - `readDynStr8` = `u8 len + bytes`; `readDynStr16` = `u16 len + bytes`;
//!   `readDynStr32` = `u32 len + bytes`.
//! - `WriteCompressedStr` TIDAK diimplementasi di sini — mekanisme kompresi
//!   persisnya BELUM TERBUKTI dari sisi server (`protocol-rpc.md` §1.3).
//!
//! **KOREKSI orderingChannel** (dari client `packet.rs`, decompile `0x465C0`):
//! offset orderingChannel di header paket kirim adalah **+0x0E**, BUKAN +0x07
//! (laporan fase 4 §4.1 sempat menulis +0x07; +0x07 tumpang-tindih dengan
//! priority u32 di +0x06..+0x09 — tidak mungkin).
//!
//! Penyimpangan sadar dari biner (demi safe Rust, perilaku pada paket
//! valid identik): buffer inline selalu di-nol-kan; baca melewati akhir
//! paket mengembalikan `None`/`false` alih-alih membaca memori liar;
//! `!copy` tetap menyalin byte ke `Vec` (tidak ada aliasing di safe Rust)
//! tapi `copy_data` dicatat `false`.
//!
//! **SAMP BitStream Crash Fix (Fase 8, AmyrAhmady/samp-bscrashfix)**:
//! plugin asli menambal read overrun `BitStream::ReadBits`/`Read`/
//! `ReadBool` di server SA-MP Windows. Di server Rust ini kelas bug itu
//! tertutup di core: semua jalur baca bounds-checked terhadap
//! `bits_used` (bukan kapasitas buffer), aritmetika offset memakai
//! `checked_add` (offset+count raksasa tidak wrap), output yang terlalu
//! kecil ditolak `false` (bukan panic indeks), dan panjang DynStr
//! divalidasi terhadap sisa bit SEBELUM alokasi (len u32 raksasa dari
//! paket malformed tidak memaksa alokasi GB). Bukti: test
//! `malformed_*` di bawah. Lihat `QA-LEDGER-bscrashfix.md`.

/// Kapasitas inline: 256 byte = 0x100 (ambang ctor).
pub const INLINE_CAPACITY_BYTES: usize = 0x100;
/// Alokasi bit untuk buffer inline: 0x800 = 2048 bit.
pub const INLINE_CAPACITY_BITS: u32 = 0x800;
/// Ukuran total struct asli: 0x111 byte.
pub const STRUCT_SIZE_BYTES: usize = 0x111;

/// Offset orderingChannel di header paket kirim — **+0x0E**
/// (KOREKSI terhadap laporan fase 4 §4.1 yang menulis +0x07).
pub const ORDERING_CHANNEL_HEADER_OFFSET: usize = 0x0E;

/// BitStream RakNet sisi server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitStream {
    /// +0x00 numberOfBitsUsed.
    bits_used: u32,
    /// +0x04 numberOfBitsAllocated.
    bits_allocated: u32,
    /// +0x08 readOffset (dalam bit).
    read_offset: u32,
    /// +0x0C data. Di Rust selalu owned `Vec<u8>`; byte di luar
    /// `bits_used` dijamin nol.
    data: Vec<u8>,
    /// +0x10 copyData.
    copy_data: bool,
    /// Model kondisi biner `data == this+0x11` (pointer masih menunjuk
    /// buffer inline 256 byte). `false` = heap/eksternal/NULL.
    inline: bool,
}

impl BitStream {
    /// Ctor kosong — sisi server `0x804cbc0`/`0x804c8a0`.
    /// bitsUsed=0, bitsAllocated=0x800, readOffset=0, data=inline, copyData=1.
    pub fn new() -> Self {
        Self {
            bits_used: 0,
            bits_allocated: INLINE_CAPACITY_BITS,
            read_offset: 0,
            data: vec![0u8; INLINE_CAPACITY_BYTES],
            copy_data: true,
            inline: true,
        }
    }

    /// Ctor (data, bytes, copy).
    /// Dipakai semua handler RPC (BitStream dibangun dari `RPCParameters*`).
    pub fn from_bytes(data: &[u8], copy: bool) -> Self {
        // Paket >512 MiB tidak muat di u32 bit: potong, jangan wrap
        // (wrap membuat bits_used kecil tapi data panjang, atau
        // sebaliknya — kelas overrun yang ditambal bscrashfix).
        let data = &data[..data.len().min((u32::MAX / 8) as usize)];
        let bits_used = (data.len() as u32) * 8;
        let bits_allocated = if copy && data.len() < INLINE_CAPACITY_BYTES {
            INLINE_CAPACITY_BITS
        } else {
            bits_used
        };
        Self {
            bits_used,
            bits_allocated,
            read_offset: 0,
            data: data.to_vec(),
            copy_data: copy,
            inline: copy && !data.is_empty() && data.len() < INLINE_CAPACITY_BYTES,
        }
    }

    /// Ctor (bytes) — bytes<0x100 → buffer inline, alloc=0x800;
    /// bila lebih → heap, alloc=bytes*8.
    pub fn with_capacity_bytes(bytes: usize) -> Self {
        let mut bs = Self::new();
        if bytes >= INLINE_CAPACITY_BYTES {
            let bytes = bytes.min((u32::MAX / 8) as usize);
            bs.data = vec![0u8; bytes];
            bs.bits_allocated = (bytes as u32) * 8;
            bs.inline = false;
        }
        bs
    }

    /// +0x00 numberOfBitsUsed.
    pub fn bits_used(&self) -> u32 {
        self.bits_used
    }

    /// +0x04 numberOfBitsAllocated.
    pub fn bits_allocated(&self) -> u32 {
        self.bits_allocated
    }

    /// +0x08 readOffset (bit).
    pub fn read_offset(&self) -> u32 {
        self.read_offset
    }

    /// +0x10 copyData.
    pub fn copy_data(&self) -> bool {
        self.copy_data
    }

    /// Apakah pointer data masih buffer inline (`data == this+0x11`).
    pub fn is_inline(&self) -> bool {
        self.inline
    }

    /// Panjang buffer data (inline selalu `0x100`; heap = byte alokasi).
    pub fn data_len(&self) -> usize {
        self.data.len()
    }

    /// Byte yang sudah terisi (ceil(bits_used/8)).
    pub fn bytes_used(&self) -> usize {
        (self.bits_used as usize).div_ceil(8)
    }

    /// Slice byte yang sudah ditulis (untuk inspeksi / kirim ulang).
    pub fn as_bytes(&self) -> &[u8] {
        &self.data[..self.bytes_used()]
    }

    /// Reset posisi baca ke 0 (utilitas harness).
    pub fn reset_read(&mut self) {
        self.read_offset = 0;
    }

    /// Geser posisi baca ke `bits` (Pawn.RakNet `BS_SetReadOffset`).
    /// Di-clamp ke `bits_used` agar baca berikutnya gagal bersih,
    /// bukan membaca memori liar.
    pub fn set_read_offset(&mut self, bits: u32) {
        self.read_offset = bits.min(self.bits_used);
    }

    /// Geser posisi tulis ke `bits` (`BS_SetWriteOffset`): bit di
    /// antara posisi lama dan baru di-nol-kan; menulis sesudahnya
    /// menimpa isi lama. Offset raksasa ditolak (no-op) di atas
    /// 64 Mibit agar script tidak memaksa alokasi tak terbatas.
    pub fn set_write_offset(&mut self, bits: u32) {
        if bits > 64 * 1024 * 1024 {
            return;
        }
        if bits > self.bits_used {
            self.ensure_capacity(bits - self.bits_used);
            for i in self.bits_used..bits {
                self.set_bit(i, 0);
            }
        }
        self.bits_used = bits;
        if self.read_offset > bits {
            self.read_offset = bits;
        }
    }

    /// Reset total (`BS_Reset`): kosong, posisi baca/tulis 0.
    pub fn reset(&mut self) {
        self.bits_used = 0;
        self.read_offset = 0;
        self.data.fill(0);
    }

    /// Reset posisi tulis saja (`BS_ResetWritePointer`).
    pub fn reset_write(&mut self) {
        self.bits_used = 0;
        self.read_offset = 0;
    }

    /// Ensure capacity — semantik `0x1F630` client (TERAMATI, ronde 5):
    /// tumbuh hanya bila `(bitsAllocated-1)&~7 < (needed-1)&~7`
    /// (aligned-8), alokasi baru = `needed*2` BIT; bila data masih inline
    /// → pindah ke heap HANYA bila byte baru > `0x100`, selain itu
    /// realloc; trailing `bitsAllocated = max(bitsAllocated, needed)`.
    /// Alamat fungsi ensure-capacity sisi server tidak ada di spesifikasi;
    /// perilaku pada paket valid identik dengan client.
    fn ensure_capacity(&mut self, additional_bits: u32) {
        if additional_bits == 0 {
            return;
        }
        let mut v = self.bits_used.wrapping_add(additional_bits);
        if v == 0 || v >= 0x8000_0000 {
            return;
        }
        let grow = (self.bits_allocated.wrapping_sub(1) & !7u32)
            < (v.wrapping_sub(1) & !7u32);
        if grow {
            v *= 2;
            let new_bytes = ((v + 7) >> 3) as usize;
            if self.inline {
                if new_bytes > INLINE_CAPACITY_BYTES {
                    let old_bytes = ((self.bits_allocated + 7) >> 3) as usize;
                    let mut buf = vec![0u8; new_bytes];
                    let cp = old_bytes.min(new_bytes).min(self.data.len());
                    buf[..cp].copy_from_slice(&self.data[..cp]);
                    self.data = buf;
                    self.inline = false;
                }
            } else {
                self.data.resize(new_bytes, 0);
            }
        }
        if self.bits_allocated < v {
            self.bits_allocated = v;
        }
    }

    fn bit_at(&self, bit_index: u32) -> u8 {
        (self.data[(bit_index / 8) as usize] >> (7 - (bit_index % 8))) & 1
    }

    fn set_bit(&mut self, bit_index: u32, value: u8) {
        let byte = &mut self.data[(bit_index / 8) as usize];
        let mask = 0x80u8 >> (bit_index % 8);
        if value == 1 {
            *byte |= mask;
        } else {
            *byte &= !mask;
        }
    }

    /// `ReadBits(out, bitCount, alignRight)` — sisi server `0x804ce50`.
    /// bitCount<1 atau bitsUsed < readOffset+bitCount → false.
    /// Nol-kan output, salin MSB-first, majukan readOffset; bila
    /// alignRight dan byte terakhir parsial → right-shift byte terakhir.
    pub fn read_bits_into(&mut self, out: &mut [u8], bit_count: u32, align_right: bool) -> bool {
        if bit_count < 1 {
            return false;
        }
        // checked_add: read_offset+bit_count raksasa tidak boleh wrap
        // melewati pemeriksaan (inti tambalan ReadBits bscrashfix).
        let Some(end) = self.read_offset.checked_add(bit_count) else {
            return false;
        };
        if self.bits_used < end {
            return false;
        }
        let out_len = (bit_count as usize).div_ceil(8);
        if out.len() < out_len {
            return false; // output terlalu kecil: tolak, bukan panic
        }
        for b in out.iter_mut().take(out_len) {
            *b = 0;
        }
        for i in 0..bit_count {
            let bit = self.bit_at(self.read_offset + i);
            if bit == 1 {
                out[(i / 8) as usize] |= 0x80u8 >> (i % 8);
            }
        }
        self.read_offset += bit_count;
        if align_right && !bit_count.is_multiple_of(8) {
            let last = out_len - 1;
            out[last] >>= 8 - (bit_count % 8);
        }
        true
    }

    /// `ReadBits` ke u32 (nilai right-aligned bila `align_right`).
    pub fn read_bits_u32(&mut self, bit_count: u32, align_right: bool) -> Option<u32> {
        if !(1..=32).contains(&bit_count) {
            return None;
        }
        let mut buf = [0u8; 4];
        let n = (bit_count as usize).div_ceil(8);
        if !self.read_bits_into(&mut buf[..n], bit_count, align_right) {
            return None;
        }
        Some(u32::from_le_bytes(buf))
    }

    /// `ReadBits` ke u64 (bit_count ≤ 64).
    pub fn read_bits_u64(&mut self, bit_count: u32, align_right: bool) -> Option<u64> {
        if !(1..=64).contains(&bit_count) {
            return None;
        }
        let mut buf = [0u8; 8];
        let n = (bit_count as usize).div_ceil(8);
        if !self.read_bits_into(&mut buf[..n], bit_count, align_right) {
            return None;
        }
        Some(u64::from_le_bytes(buf))
    }

    /// Baca u8 (8 bit, alignRight=1 — seperti semua handler RPC).
    pub fn read_u8(&mut self) -> Option<u8> {
        self.read_bits_u32(8, true).map(|v| v as u8)
    }

    /// Baca u16 (16 bit, alignRight=1).
    pub fn read_u16(&mut self) -> Option<u16> {
        self.read_bits_u32(16, true).map(|v| v as u16)
    }

    /// Baca u32 (32 bit, alignRight=1).
    pub fn read_u32(&mut self) -> Option<u32> {
        self.read_bits_u32(32, true)
    }

    /// Baca i32 (32 bit, alignRight=1).
    pub fn read_i32(&mut self) -> Option<i32> {
        self.read_u32().map(|v| v as i32)
    }

    /// Baca f32 (32 bit — bit pattern u32 LE, seperti `readFLOAT` open.mp).
    pub fn read_f32(&mut self) -> Option<f32> {
        self.read_u32().map(f32::from_bits)
    }

    /// Baca VEC3 (3× f32).
    pub fn read_vec3(&mut self) -> Option<[f32; 3]> {
        Some([self.read_f32()?, self.read_f32()?, self.read_f32()?])
    }

    /// `Read` (bulk) — sisi server `0x804cf40`.
    /// readOffset%8 != 0 → fallback `ReadBits(numBytes*8, align=1)`;
    /// bila sejajar: bounds-check + memcpy cepat.
    pub fn read_bytes(&mut self, out: &mut [u8]) -> bool {
        if out.is_empty() {
            return true;
        }
        let Some(bits) = u32::try_from(out.len()).ok().and_then(|n| n.checked_mul(8)) else {
            return false;
        };
        if !self.read_offset.is_multiple_of(8) {
            return self.read_bits_into(out, bits, true);
        }
        let Some(end) = self.read_offset.checked_add(bits) else {
            return false;
        };
        if self.bits_used < end {
            return false;
        }
        let start = (self.read_offset / 8) as usize;
        out.copy_from_slice(&self.data[start..start + out.len()]);
        self.read_offset += bits;
        true
    }

    /// `ReadBool` — 1 bit; readOffset++.
    pub fn read_bool(&mut self) -> Option<bool> {
        if self.read_offset >= self.bits_used {
            return None;
        }
        let bit = self.bit_at(self.read_offset);
        self.read_offset += 1;
        Some(bit == 1)
    }

    /// `readDynStr8` — `u8 len + bytes` (TERAMATI, `protocol-rpc.md` §1.3).
    pub fn read_dyn_str8(&mut self) -> Option<Vec<u8>> {
        let len = self.read_u8()? as usize;
        // Validasi SEBELUM alokasi: len dari paket malformed (mis.
        // DynStr32 len=0xFFFFFFFF) tidak boleh memaksa alokasi raksasa.
        if (len as u64) * 8 > u64::from(self.remaining_bits()) {
            return None;
        }
        let mut out = vec![0u8; len];
        if !self.read_bytes(&mut out) {
            return None;
        }
        Some(out)
    }

    /// `readDynStr16` — `u16 len + bytes`.
    pub fn read_dyn_str16(&mut self) -> Option<Vec<u8>> {
        let len = self.read_u16()? as usize;
        // Validasi SEBELUM alokasi: len dari paket malformed (mis.
        // DynStr32 len=0xFFFFFFFF) tidak boleh memaksa alokasi raksasa.
        if (len as u64) * 8 > u64::from(self.remaining_bits()) {
            return None;
        }
        let mut out = vec![0u8; len];
        if !self.read_bytes(&mut out) {
            return None;
        }
        Some(out)
    }

    /// `readDynStr32` — `u32 len + bytes`.
    pub fn read_dyn_str32(&mut self) -> Option<Vec<u8>> {
        let len = self.read_u32()? as usize;
        // Validasi SEBELUM alokasi: len dari paket malformed (mis.
        // DynStr32 len=0xFFFFFFFF) tidak boleh memaksa alokasi raksasa.
        if (len as u64) * 8 > u64::from(self.remaining_bits()) {
            return None;
        }
        let mut out = vec![0u8; len];
        if !self.read_bytes(&mut out) {
            return None;
        }
        Some(out)
    }

    /// `WriteBits(data, bitCount, alignRight)` — sisi server `0x804d250`.
    /// `ensure_capacity(bitCount)` dulu, tulis MSB-first; bila byte
    /// terakhir parsial dan alignRight → left-shift byte; bitsUsed += bitCount.
    pub fn write_bits(&mut self, data: &[u8], bit_count: u32, align_right: bool) {
        if bit_count < 1 {
            return;
        }
        if data.len() < (bit_count as usize).div_ceil(8) {
            return; // sumber terlalu pendek: tolak, bukan panic indeks
        }
        self.ensure_capacity(bit_count);
        // ensure_capacity menolak kebutuhan >=2^31 bit; jangan lanjut
        // menulis melewati buffer bila kapasitas tidak tumbuh.
        let Some(end) = self.bits_used.checked_add(bit_count) else {
            return;
        };
        if end as usize > self.data.len() * 8 {
            return;
        }
        let remainder = bit_count % 8;
        let full_bytes = (bit_count / 8) as usize;
        for i in 0..bit_count {
            let byte_idx = (i / 8) as usize;
            let mut byte = data[byte_idx];
            if align_right && remainder != 0 && byte_idx == full_bytes {
                byte <<= 8 - remainder;
            }
            let bit = (byte >> (7 - (i % 8))) & 1;
            self.set_bit(self.bits_used + i, bit);
        }
        self.bits_used += bit_count;
    }

    /// `WriteBits` untuk u32 (representasi LE di memori — byte ditulis
    /// urut memori, bit MSB-first per byte).
    pub fn write_bits_u32(&mut self, value: u32, bit_count: u32, align_right: bool) {
        self.write_bits(&value.to_le_bytes(), bit_count, align_right);
    }

    /// `WriteBits` untuk u64.
    pub fn write_bits_u64(&mut self, value: u64, bit_count: u32, align_right: bool) {
        self.write_bits(&value.to_le_bytes(), bit_count, align_right);
    }

    /// Tulis u8 (8 bit, alignRight=1).
    pub fn write_u8(&mut self, value: u8) {
        self.write_bits_u32(value as u32, 8, true);
    }

    /// Tulis u16 (16 bit, alignRight=1).
    pub fn write_u16(&mut self, value: u16) {
        self.write_bits_u32(value as u32, 16, true);
    }

    /// Tulis u32 (32 bit, alignRight=1).
    pub fn write_u32(&mut self, value: u32) {
        self.write_bits_u32(value, 32, true);
    }

    /// Tulis i32 (32 bit, alignRight=1).
    pub fn write_i32(&mut self, value: i32) {
        self.write_u32(value as u32);
    }

    /// Tulis f32 (32 bit — bit pattern u32 LE).
    pub fn write_f32(&mut self, value: f32) {
        self.write_u32(value.to_bits());
    }

    /// Tulis VEC3 (3× f32).
    pub fn write_vec3(&mut self, value: [f32; 3]) {
        self.write_f32(value[0]);
        self.write_f32(value[1]);
        self.write_f32(value[2]);
    }

    /// Tulis bulk byte (sejajar — via `WriteBits(bytes*8, align=1)`).
    pub fn write_bytes(&mut self, data: &[u8]) {
        if let Some(bits) = u32::try_from(data.len()).ok().and_then(|n| n.checked_mul(8)) {
            if bits > 0 {
                self.write_bits(data, bits, true);
            }
        }
    }

    /// `WriteBool` — 1 bit; bitsUsed++.
    pub fn write_bool(&mut self, value: bool) {
        self.ensure_capacity(1);
        if self.bits_used as usize >= self.data.len() * 8 {
            return;
        }
        self.set_bit(self.bits_used, u8::from(value));
        self.bits_used += 1;
    }

    /// Tulis DynStr8 — `u8 len + bytes`. Panjang > 255 dipotong ke 255
    /// (len ditulis 1 byte; pemotongan ini perilaku pengaman Rust, bukan
    /// klaim perilaku biner — nama pemain SA-MP valid 3..24).
    pub fn write_dyn_str8(&mut self, data: &[u8]) {
        let len = data.len().min(u8::MAX as usize) as u8;
        self.write_u8(len);
        self.write_bytes(&data[..len as usize]);
    }

    /// Tulis DynStr16 — `u16 len + bytes` (dipotong ke 65535).
    pub fn write_dyn_str16(&mut self, data: &[u8]) {
        let len = data.len().min(u16::MAX as usize) as u16;
        self.write_u16(len);
        self.write_bytes(&data[..len as usize]);
    }

    /// Tulis DynStr32 — `u32 len + bytes`.
    pub fn write_dyn_str32(&mut self, data: &[u8]) {
        self.write_u32(data.len() as u32);
        self.write_bytes(data);
    }

    /// Sisa bit yang belum dibaca (`bits_used - read_offset`).
    pub fn remaining_bits(&self) -> u32 {
        self.bits_used.saturating_sub(self.read_offset)
    }

    /// Ctor dari byte + panjang bit eksplisit (framing Fase 5:
    /// payload internal packet bisa bukan kelipatan 8 bit).
    /// `bit_length` di-clamp ke `data.len()*8`.
    pub fn from_bytes_bits(data: &[u8], bit_length: u32, copy: bool) -> Self {
        let mut bs = Self::from_bytes(data, copy);
        bs.bits_used = bit_length.min(bs.bits_used);
        bs
    }

    /// `WriteCompressed<u16>` fork SA-MP (Fase 4d §4a, TERAMATI
    /// capture): byte atas nol → `1`, lalu byte bawah: nibble atas
    /// nol → `1` + 4 bit, selain itu `0` + 8 bit; byte atas nonzero
    /// → `0` + byte bawah + byte atas (MSB-first per byte).
    pub fn write_compressed_u16(&mut self, value: u16) {
        let hi = (value >> 8) as u8;
        let lo = (value & 0xFF) as u8;
        if hi == 0 {
            self.write_bool(true);
            if lo & 0xF0 == 0 {
                self.write_bool(true);
                self.write_bits_u32(u32::from(lo), 4, true);
            } else {
                self.write_bool(false);
                self.write_u8(lo);
            }
        } else {
            self.write_bool(false);
            self.write_u8(lo);
            self.write_u8(hi);
        }
    }

    /// `WriteCompressed<u32>` fork SA-MP (Fase 4d §4a): untuk byte
    /// 3,2,1 (dari atas): nol → `1`; nonzero pertama → `0` + byte
    /// 0..=byte itu (LE, MSB-first per byte). Semua byte atas nol →
    /// aturan nibble byte bawah seperti u16.
    pub fn write_compressed_u32(&mut self, value: u32) {
        for cb in [3u32, 2, 1] {
            if ((value >> (8 * cb)) & 0xFF) == 0 {
                self.write_bool(true);
            } else {
                self.write_bool(false);
                for i in 0..=cb {
                    self.write_u8(((value >> (8 * i)) & 0xFF) as u8);
                }
                return;
            }
        }
        let lo = (value & 0xFF) as u8;
        if lo & 0xF0 == 0 {
            self.write_bool(true);
            self.write_bits_u32(u32::from(lo), 4, true);
        } else {
            self.write_bool(false);
            self.write_u8(lo);
        }
    }

    /// `ReadCompressed<u16>` — cermin [`Self::write_compressed_u16`].
    pub fn read_compressed_u16(&mut self) -> Option<u16> {
        if self.read_bool()? {
            if self.read_bool()? {
                self.read_bits_u32(4, true).map(|v| v as u16)
            } else {
                self.read_u8().map(u16::from)
            }
        } else {
            let lo = u16::from(self.read_u8()?);
            let hi = u16::from(self.read_u8()?);
            Some(lo | (hi << 8))
        }
    }

    /// `ReadCompressed<u32>` — cermin [`Self::write_compressed_u32`].
    pub fn read_compressed_u32(&mut self) -> Option<u32> {
        for cb in [3u32, 2, 1] {
            if !self.read_bool()? {
                let mut v = 0u32;
                for i in 0..=cb {
                    v |= u32::from(self.read_u8()?) << (8 * i);
                }
                return Some(v);
            }
        }
        if self.read_bool()? {
            self.read_bits_u32(4, true)
        } else {
            self.read_u8().map(u32::from)
        }
    }

    /// Pad posisi tulis ke batas byte berikutnya dengan bit 0
    /// (framing fork: data paket internal mulai byte-aligned).
    pub fn align_write_to_byte(&mut self) {
        while !self.bits_used.is_multiple_of(8) {
            self.write_bool(false);
        }
    }

    /// Lewati bit padding sampai batas byte berikutnya (cermin
    /// [`Self::align_write_to_byte`]). `false` bila stream habis.
    pub fn align_read_to_byte(&mut self) -> bool {
        let pad = (8 - (self.read_offset % 8)) % 8;
        if self.remaining_bits() < pad {
            return false;
        }
        self.read_offset += pad;
        true
    }

    /// Baca `bit_count` bit mentah ke `Vec<u8>` (bit valid di posisi
    /// MSB-first per byte, byte terakhir parsial bit validnya di
    /// bit atas — pasangan `write_bits(.., align_right=false)`).
    pub fn read_bits_vec(&mut self, bit_count: u32) -> Option<Vec<u8>> {
        if bit_count == 0 {
            return Some(Vec::new());
        }
        if self.remaining_bits() < bit_count {
            return None;
        }
        let mut out = vec![0u8; (bit_count as usize).div_ceil(8)];
        if self.read_bits_into(&mut out, bit_count, false) {
            Some(out)
        } else {
            None
        }
    }
}

impl Default for BitStream {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctor_empty_layout_0x111() {
        assert_eq!(STRUCT_SIZE_BYTES, 0x111);
        assert_eq!(ORDERING_CHANNEL_HEADER_OFFSET, 0x0E);
        let bs = BitStream::new();
        assert_eq!(bs.bits_used(), 0);
        assert_eq!(bs.bits_allocated(), 0x800);
        assert_eq!(bs.read_offset(), 0);
        assert!(bs.copy_data());
        assert!(bs.is_inline());
        assert_eq!(bs.bytes_used(), 0);
    }

    #[test]
    fn ctor_data_inline_threshold_is_below_0x100() {
        let small = BitStream::from_bytes(&[0xAA; 0xFF], true);
        assert_eq!(small.bits_used(), 0xFF * 8);
        assert_eq!(small.bits_allocated(), 0x800);
        let big = BitStream::from_bytes(&[0xBB; 0x100], true);
        assert_eq!(big.bits_used(), 0x100 * 8);
        assert_eq!(big.bits_allocated(), 0x100 * 8);
        let empty = BitStream::from_bytes(&[], true);
        assert_eq!(empty.bits_used(), 0);
        assert_eq!(empty.as_bytes().len(), 0);
    }

    #[test]
    fn write_read_u32_roundtrip_msb_first() {
        let mut bs = BitStream::new();
        bs.write_u32(0xDEAD_BEEF);
        bs.write_u32(0x1234_5678);
        assert_eq!(bs.bits_used(), 64);
        assert_eq!(
            bs.as_bytes(),
            &[0xEF, 0xBE, 0xAD, 0xDE, 0x78, 0x56, 0x34, 0x12]
        );
        assert_eq!(bs.read_u32(), Some(0xDEAD_BEEF));
        assert_eq!(bs.read_u32(), Some(0x1234_5678));
        assert_eq!(bs.read_u32(), None);
    }

    #[test]
    fn write_bool_true_is_byte_0x80() {
        let mut bs = BitStream::new();
        bs.write_bool(true);
        assert_eq!(bs.bits_used(), 1);
        assert_eq!(bs.as_bytes(), &[0x80]);
        assert_eq!(bs.read_bool(), Some(true));
    }

    #[test]
    fn partial_bits_roundtrip_align_right() {
        let mut bs = BitStream::new();
        bs.write_bits_u32(0xABC, 12, true);
        assert_eq!(bs.bits_used(), 12);
        assert_eq!(bs.read_bits_u32(12, true), Some(0xABC));
    }

    #[test]
    fn read_bits_out_of_bounds_is_none() {
        let mut bs = BitStream::from_bytes(&[0xFF], true);
        assert_eq!(bs.read_bits_u32(9, true), None);
        assert_eq!(bs.read_bits_u32(8, true), Some(0xFF));
        assert_eq!(bs.read_bits_u32(1, true), None);
        let mut empty = BitStream::new();
        assert!(!empty.read_bits_into(&mut [0u8; 1], 8, true));
        assert!(!empty.read_bits_into(&mut [0u8; 1], 0, true));
    }

    #[test]
    fn bulk_read_aligned_and_unaligned() {
        let mut bs = BitStream::from_bytes(&[0x11, 0x22, 0x33, 0x44], true);
        let mut out = [0u8; 2];
        assert!(bs.read_bytes(&mut out));
        assert_eq!(out, [0x11, 0x22]);
        assert_eq!(bs.read_u8(), Some(0x33));
        let mut bs2 = BitStream::from_bytes(&[0b1010_0101, 0b1100_0011], true);
        assert_eq!(bs2.read_bool(), Some(true));
        let mut out2 = [0u8; 1];
        assert!(bs2.read_bytes(&mut out2));
        assert_eq!(out2, [0b0100_1011]);
    }

    #[test]
    fn dynstr_8_16_32_roundtrip() {
        let mut bs = BitStream::new();
        bs.write_dyn_str8(b"Farhan");
        bs.write_dyn_str16(b"hello-16");
        bs.write_dyn_str32(b"hello-32");
        assert_eq!(bs.read_dyn_str8(), Some(b"Farhan".to_vec()));
        assert_eq!(bs.read_dyn_str16(), Some(b"hello-16".to_vec()));
        assert_eq!(bs.read_dyn_str32(), Some(b"hello-32".to_vec()));
        assert_eq!(bs.read_dyn_str8(), None);
        // Layout byte DynStr8: len u8 + bytes.
        let mut bs2 = BitStream::new();
        bs2.write_dyn_str8(b"AB");
        assert_eq!(bs2.as_bytes(), &[0x02, b'A', b'B']);
    }

    #[test]
    fn f32_and_vec3_roundtrip() {
        let mut bs = BitStream::new();
        bs.write_f32(1.5);
        bs.write_vec3([10.0, -20.5, 3.25]);
        assert_eq!(bs.read_f32(), Some(1.5));
        assert_eq!(bs.read_vec3(), Some([10.0, -20.5, 3.25]));
    }

    #[test]
    fn write_grows_past_inline_capacity() {
        let mut bs = BitStream::new();
        bs.write_bytes(&[0x5A; 300]);
        assert_eq!(bs.bits_used(), 300 * 8);
        assert!(bs.bits_allocated() >= 300 * 8);
        assert_eq!(bs.as_bytes().len(), 300);
        assert!(!bs.is_inline());
    }

    #[test]
    fn ensure_capacity_inline_fill_then_switch() {
        // 2048 bit (256 byte) TIDAK menumbuhkan apa pun.
        let mut bs = BitStream::new();
        bs.write_bytes(&[0xA5; 256]);
        assert_eq!(bs.bits_allocated(), 0x800);
        assert!(bs.is_inline());
        // Bit ke-2049: grow → 2*2049 = 4098 bit, 513 byte > 0x100 → heap.
        bs.write_bool(true);
        assert_eq!(bs.bits_used(), 2049);
        assert_eq!(bs.bits_allocated(), 4098);
        assert!(!bs.is_inline());
        assert_eq!(bs.as_bytes()[0], 0xA5);
        assert_eq!(bs.as_bytes()[255], 0xA5);
    }

    #[test]
    fn compressed_u16_u32_roundtrip_and_vectors() {
        // Vektor capture Fase 4d: RPC25 comp-u32 = 648, RPC181 = 32.
        let mut bs = BitStream::new();
        bs.write_compressed_u32(648);
        // bit: 1,1,0 + 0x88 + 0x02 = 19 bit.
        assert_eq!(bs.bits_used(), 19);
        assert_eq!(bs.read_compressed_u32(), Some(648));
        let mut bs = BitStream::new();
        bs.write_compressed_u32(32);
        // bit: 1,1,1,0 + 0x20 = 12 bit -> byte 0xE2 0x00.
        assert_eq!(bs.bits_used(), 12);
        assert_eq!(bs.as_bytes(), &[0xE2, 0x00]);
        assert_eq!(bs.read_compressed_u32(), Some(32));
        for v in [0u16, 1, 8, 15, 16, 32, 255, 256, 648, 4096, 65535] {
            let mut bs = BitStream::new();
            bs.write_compressed_u16(v);
            assert_eq!(bs.read_compressed_u16(), Some(v), "u16 {v}");
        }
        for v in [0u32, 1, 8, 32, 648, 65535, 65536, 1 << 24, u32::MAX] {
            let mut bs = BitStream::new();
            bs.write_compressed_u32(v);
            assert_eq!(bs.read_compressed_u32(), Some(v), "u32 {v}");
        }
        // u16 0 = bit 1,1,0000 -> 6 bit, byte 0xC0.
        let mut bs = BitStream::new();
        bs.write_compressed_u16(0);
        assert_eq!(bs.bits_used(), 6);
        assert_eq!(bs.as_bytes(), &[0xC0]);
    }

    #[test]
    fn align_and_bits_vec_roundtrip() {
        let mut bs = BitStream::new();
        bs.write_bool(true);
        bs.write_bits_u32(0xABC, 12, true);
        bs.align_write_to_byte();
        assert_eq!(bs.bits_used(), 16);
        bs.write_bytes(&[0xDE, 0xAD]);
        assert_eq!(bs.read_bool(), Some(true));
        assert_eq!(bs.read_bits_u32(12, true), Some(0xABC));
        assert!(bs.align_read_to_byte());
        assert_eq!(bs.read_bits_vec(16), Some(vec![0xDE, 0xAD]));
        // Bit parsial: 5 bit 0b10101 tersimpan di bit atas byte.
        let mut bs = BitStream::new();
        bs.write_bits(&[0b1010_1000], 5, false);
        assert_eq!(bs.read_bits_vec(5), Some(vec![0b1010_1000]));
        assert_eq!(bs.read_bits_vec(1), None);
    }
    // --- SAMP BitStream Crash Fix: paket malformed tidak crash ---

    #[test]
    fn malformed_readbits_overrun_and_huge_count() {
        // ReadBits melewati akhir paket (kelas bug bscrashfix).
        let mut bs = BitStream::from_bytes(&[0xFF, 0xFF], true);
        let mut out = [0u8; 8];
        assert!(!bs.read_bits_into(&mut out, 17, true));
        assert_eq!(bs.read_offset(), 0, "offset tidak maju saat gagal");
        // bit_count raksasa: read_offset+bit_count tidak wrap.
        assert!(!bs.read_bits_into(&mut out, u32::MAX, true));
        assert_eq!(bs.read_bits_u32(32, true), None);
        assert_eq!(bs.read_bits_vec(u32::MAX), None);
        // Output terlalu kecil ditolak, bukan panic.
        let mut bs = BitStream::from_bytes(&[0xFF; 4], true);
        assert!(!bs.read_bits_into(&mut [0u8; 1], 32, true));
        assert_eq!(bs.read_offset(), 0);
    }

    #[test]
    fn malformed_read_and_readbool_at_end() {
        // Read (bulk) melewati akhir, sejajar maupun tidak.
        let mut bs = BitStream::from_bytes(&[1, 2, 3], true);
        assert!(!bs.read_bytes(&mut [0u8; 4]));
        assert_eq!(bs.read_bool(), Some(false));
        assert!(!bs.read_bytes(&mut [0u8; 3]));
        // ReadBool tepat di akhir stream.
        let mut bs = BitStream::from_bytes(&[0x80], true);
        for _ in 0..8 {
            assert!(bs.read_bool().is_some());
        }
        assert_eq!(bs.read_bool(), None);
        assert_eq!(BitStream::new().read_bool(), None);
        // Semua reader primitif di stream kosong/truncated = None.
        let mut bs = BitStream::from_bytes(&[0x01], true);
        assert_eq!(bs.read_u16(), None);
        assert_eq!(bs.read_u32(), None);
        assert_eq!(bs.read_f32(), None);
        assert_eq!(bs.read_vec3(), None);
        assert_eq!(bs.read_compressed_u32(), None);
    }

    #[test]
    fn malformed_dynstr_huge_len_no_huge_alloc() {
        // DynStr32 len=0xFFFFFFFF + 2 byte payload: None seketika,
        // tanpa alokasi 4 GiB (sebelum fix: vec![0; len] dulu).
        let mut bs = BitStream::new();
        bs.write_u32(u32::MAX);
        bs.write_bytes(b"hi");
        bs.reset_read();
        assert_eq!(bs.read_dyn_str32(), None);
        let mut bs = BitStream::new();
        bs.write_u16(u16::MAX);
        bs.write_bytes(b"hi");
        bs.reset_read();
        assert_eq!(bs.read_dyn_str16(), None);
        let mut bs = BitStream::new();
        bs.write_u8(255);
        bs.write_bytes(b"hi");
        bs.reset_read();
        assert_eq!(bs.read_dyn_str8(), None);
        // Len pas sisa tetap jalan.
        let mut bs = BitStream::new();
        bs.write_dyn_str32(b"pas");
        assert_eq!(bs.read_dyn_str32(), Some(b"pas".to_vec()));
    }

    #[test]
    fn malformed_write_short_source_and_truncated_sweep() {
        // WriteBits sumber lebih pendek dari bit_count: no-op aman.
        let mut bs = BitStream::new();
        bs.write_bits(&[0xFF], 32, true);
        assert_eq!(bs.bits_used(), 0);
        bs.write_bits_u32(0xFF, 64, true);
        assert_eq!(bs.bits_used(), 0);
        // Sweep truncasi: paket valid dipotong di semua panjang,
        // semua reader harus gagal bersih (None/false), tanpa panic.
        let mut full = BitStream::new();
        full.write_u32(0xDEAD_BEEF);
        full.write_dyn_str16(b"halo dunia");
        full.write_bool(true);
        full.write_compressed_u32(648);
        let bytes = full.as_bytes().to_vec();
        for cut in 0..bytes.len() {
            let mut bs = BitStream::from_bytes(&bytes[..cut], true);
            let _ = bs.read_u32();
            let _ = bs.read_dyn_str16();
            let _ = bs.read_bool();
            let _ = bs.read_compressed_u32();
            let _ = bs.read_dyn_str32();
            let mut out = [0u8; 16];
            let _ = bs.read_bytes(&mut out);
        }
    }

}
