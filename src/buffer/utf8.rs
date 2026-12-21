//! Validate arbitrary byte chunks and preserve byte offsets in damaged input.
use super::Buffer;
use memchr::memchr;

/// A paged source can split a UTF-8 scalar between any two reads. Validate
/// progressively and leave the last incomplete character for the next chunk.
#[derive(Default)]
pub(super) struct Utf8Check {
    tail: [u8; 4],
    used: usize,
}
impl Utf8Check {
    pub(super) fn chunk(&mut self, mut bytes: &[u8]) -> bool {
        if memchr(0, bytes).is_some() {
            return false;
        }
        if self.used > 0 {
            let required = match self.tail[0] {
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return false,
            };
            let take = (required - self.used).min(bytes.len());
            self.tail[self.used..self.used + take].copy_from_slice(&bytes[..take]);
            self.used += take;
            if self.used < required {
                return true;
            }
            if std::str::from_utf8(&self.tail[..required]).is_err() {
                return false;
            }
            self.used = 0;
            bytes = &bytes[take..];
        }
        if let Err(err) = simdutf8::compat::from_utf8(bytes) {
            if err.error_len().is_some() {
                return false;
            }
            let rest = &bytes[err.valid_up_to()..];
            self.tail[..rest.len()].copy_from_slice(rest);
            self.used = rest.len();
        }
        true
    }

    pub(super) fn complete(&self) -> bool {
        self.used == 0
    }
}

pub(super) fn line_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| {
        // Preserve byte coordinates even before the background scan has
        // reported a damaged input. The original bytes stay untouched.
        let mut s = String::with_capacity(e.as_bytes().len());
        for chunk in e.as_bytes().utf8_chunks() {
            s.push_str(chunk.valid());
            s.extend(std::iter::repeat_n('?', chunk.invalid().len()));
        }
        s
    })
}

impl Buffer {
    /// Snap back to a UTF-8 boundary, keeping CRLF together.
    pub fn floor(&self, pos: usize) -> usize {
        let mut p = pos.min(self.len());
        for _ in 0..3 {
            if p == 0 || !self.byte(p).is_some_and(|b| b & 0xc0 == 0x80) {
                break;
            }
            p -= 1;
        }
        if p > 0 && self.byte(p) == Some(b'\n') && self.byte(p - 1) == Some(b'\r') {
            p -= 1;
        }
        p
    }
}
