use bytes::{BufMut, BytesMut};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::io::{Read, Write};
use tfs_rust_common::{
    Position,
    error::{Result, TfsRustError},
};

pub struct NetworkMessage {
    pub buf: BytesMut,
    pub read_pos: usize,
}

impl Default for NetworkMessage {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkMessage {
    pub fn new() -> Self {
        Self {
            buf: BytesMut::new(),
            read_pos: 0,
        }
    }

    /// Decompile `OutData[16384]` (`sending.cc` `BeginSendData`). Grows past 16 KiB —
    /// we split frames instead of dropping Overflow.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: BytesMut::with_capacity(capacity),
            read_pos: 0,
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut buf = BytesMut::with_capacity(bytes.len());
        buf.extend_from_slice(bytes);
        Self { buf, read_pos: 0 }
    }

    pub fn unread_bytes(&self) -> usize {
        self.buf.len().saturating_sub(self.read_pos)
    }

    /// Full buffer (including consumed prefix); used after writing outgoing payload.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    /// Take owned copy of the full buffer (for enqueueing on the game thread).
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf.to_vec()
    }

    pub fn skip(&mut self, offset: usize) -> Result<()> {
        if self.unread_bytes() < offset {
            return Err(TfsRustError::Protocol("EOF".into()));
        }
        self.read_pos += offset;
        Ok(())
    }

    pub fn read_u8(&mut self) -> Result<u8> {
        if self.unread_bytes() < 1 {
            return Err(TfsRustError::Protocol("EOF reading u8".into()));
        }
        let val = self.buf[self.read_pos];
        self.read_pos += 1;
        Ok(val)
    }

    pub fn read_u16(&mut self) -> Result<u16> {
        if self.unread_bytes() < 2 {
            return Err(TfsRustError::Protocol("EOF reading u16".into()));
        }
        let val = u16::from_le_bytes([self.buf[self.read_pos], self.buf[self.read_pos + 1]]);
        self.read_pos += 2;
        Ok(val)
    }

    pub fn read_u32(&mut self) -> Result<u32> {
        if self.unread_bytes() < 4 {
            return Err(TfsRustError::Protocol("EOF reading u32".into()));
        }
        let mut b = [0u8; 4];
        b.copy_from_slice(&self.buf[self.read_pos..self.read_pos + 4]);
        let val = u32::from_le_bytes(b);
        self.read_pos += 4;
        Ok(val)
    }

    pub fn read_u64(&mut self) -> Result<u64> {
        if self.unread_bytes() < 8 {
            return Err(TfsRustError::Protocol("EOF reading u64".into()));
        }
        let mut b = [0u8; 8];
        b.copy_from_slice(&self.buf[self.read_pos..self.read_pos + 8]);
        let val = u64::from_le_bytes(b);
        self.read_pos += 8;
        Ok(val)
    }

    /// Reads a string into a `buf_size`-byte C buffer: keeps the first `buf_size - 1`
    /// raw bytes (truncated before Latin-1 decoding) and skips the rest.
    /// 772 `TReadStream::readString` (`utils.cc:290-313`).
    pub fn read_string_truncated(&mut self, buf_size: usize) -> Result<String> {
        let len = self.read_u16()? as usize;
        if self.unread_bytes() < len {
            return Err(TfsRustError::Protocol("EOF reading string".into()));
        }
        let keep = len.min(buf_size.saturating_sub(1));
        let s = latin1_to_string(&self.buf[self.read_pos..self.read_pos + keep]);
        self.read_pos += len;
        Ok(s)
    }

    pub fn read_string(&mut self) -> Result<String> {
        let len = self.read_u16()? as usize;
        if self.unread_bytes() < len {
            return Err(TfsRustError::Protocol("EOF reading string".into()));
        }
        let s = latin1_to_string(&self.buf[self.read_pos..self.read_pos + len]);
        self.read_pos += len;
        Ok(s)
    }

    pub fn read_position(&mut self) -> Result<Position> {
        let x = self.read_u16()?;
        let y = self.read_u16()?;
        let z = self.read_u8()?;
        Ok(Position::new(x, y, z))
    }

    pub fn write_u8(&mut self, val: u8) {
        self.buf.put_u8(val);
    }

    pub fn write_u16(&mut self, val: u16) {
        self.buf.put_u16_le(val);
    }

    pub fn write_u32(&mut self, val: u32) {
        self.buf.put_u32_le(val);
    }

    pub fn write_u64(&mut self, val: u64) {
        self.buf.put_u64_le(val);
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// `NetworkMessage::addString`: u16 length + Latin-1 bytes (see [`string_to_latin1`]).
    pub fn write_string(&mut self, val: &str) {
        self.write_u16(wire_string_len(val));
        self.buf.extend(val.chars().map(char_to_latin1));
    }

    pub fn write_position(&mut self, val: &Position) {
        self.write_u16(val.x);
        self.write_u16(val.y);
        self.write_u8(val.z);
    }

    /// `NetworkMessage::addDouble` (`src/networkmessage.cpp`): `u8` precision + `u32`
    /// `((value * pow(10f, precision)) + INT_MAX)` cast to `uint32_t` — **not** IEEE-754.
    pub fn write_double_tfs(&mut self, value: f64, precision: u8) {
        self.write_u8(precision);
        let factor = f64::from(10f32.powi(i32::from(precision)));
        let encoded = (value * factor + f64::from(i32::MAX)) as u32;
        self.write_u32(encoded);
    }

    pub fn decompress(&mut self) -> Result<()> {
        let mut decoder = ZlibDecoder::new(&self.buf[self.read_pos..]);
        let mut uncompressed = Vec::new();
        decoder
            .read_to_end(&mut uncompressed)
            .map_err(|_| TfsRustError::Protocol("Decompression failed".to_string()))?;

        let mut new_buf = BytesMut::with_capacity(self.read_pos + uncompressed.len());
        new_buf.extend_from_slice(&self.buf[..self.read_pos]);
        new_buf.extend_from_slice(&uncompressed);
        self.buf = new_buf;
        Ok(())
    }

    pub fn compress(&mut self) -> Result<()> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(&self.buf[self.read_pos..])
            .map_err(|_| TfsRustError::Protocol("Compression failed".to_string()))?;
        let compressed = encoder
            .finish()
            .map_err(|_| TfsRustError::Protocol("Compression failed".to_string()))?;

        let mut new_buf = BytesMut::with_capacity(self.read_pos + compressed.len());
        new_buf.extend_from_slice(&self.buf[..self.read_pos]);
        new_buf.extend_from_slice(&compressed);
        self.buf = new_buf;
        Ok(())
    }
}

// --- Wire string encoding (audit P4) ---------------------------------------------------
//
// The 7.72 client (and the 8.0 / 10.98 clients) send and expect single-byte Latin-1
// strings; the decompile treats them as raw bytes (`communication.cc` `GetString`).
// Decoding them as UTF-8 rejected any packet with `ä`, `ö`, `ü`, `ß`, … and the whole
// chat line was dropped. Strings are now mapped byte ↔ code point 0..=255 both ways, so
// they round-trip exactly; characters above U+00FF cannot be sent and become `?`.

/// Decode wire bytes as Latin-1 (every byte is the code point of the same value).
pub fn latin1_to_string(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn char_to_latin1(c: char) -> u8 {
    u8::try_from(u32::from(c)).unwrap_or(b'?')
}

/// Encode a string for the wire as Latin-1.
pub fn string_to_latin1(s: &str) -> Vec<u8> {
    s.chars().map(char_to_latin1).collect()
}

/// Length on the wire of `s` (one byte per character), as the u16 length prefix.
pub fn wire_string_len(s: &str) -> u16 {
    u16::try_from(s.chars().count()).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod latin1_tests {
    use super::*;

    #[test]
    fn latin1_chat_round_trips() {
        let wire = [b'h', 0xE4, b'l', 0xF6, 0xDF];
        let mut m = NetworkMessage::new();
        m.write_u16(wire.len() as u16);
        m.write_bytes(&wire);
        let mut m = NetworkMessage::from_bytes(m.as_bytes());
        let s = m.read_string().expect("latin-1 string parses");
        assert_eq!(s, "hälöß");
        let mut out = NetworkMessage::new();
        out.write_string(&s);
        assert_eq!(&out.as_bytes()[..2], &[5, 0]);
        assert_eq!(&out.as_bytes()[2..], &wire);
    }

    #[test]
    fn characters_above_latin1_become_question_marks() {
        assert_eq!(string_to_latin1("a€b"), b"a?b".to_vec());
        assert_eq!(wire_string_len("a€b"), 3);
    }
}
