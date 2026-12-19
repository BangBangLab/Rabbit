//! Bounded bilevel sample decoding shared by PDF streams and TIFF strips.
use anyhow::{Context, Result, ensure};
struct Fax {
    width: usize,
    white: u8,
    remaining: usize,
    data: Vec<u8>,
}
impl hayro_ccitt::Decoder for Fax {
    fn push_row(&mut self, changes: &[u32]) {
        if self.remaining == 0 {
            return;
        }
        let before = self.data.len();
        self.data.resize(before + self.width, self.white);
        let row = &mut self.data[before..];
        for pair in changes.chunks(2) {
            let left = pair[0] as usize;
            let right = pair
                .get(1)
                .map_or(self.width, |&x| (x as usize).min(self.width));
            if left < right {
                row[left..right].fill(255 - self.white);
            }
        }
        self.remaining -= 1;
    }
}

pub(super) fn decode(
    bytes: &[u8],
    width: u32,
    black_is_one: bool,
    settings: &hayro_ccitt::DecodeSettings,
) -> Result<Vec<u8>> {
    let mut output = Fax {
        width: width as usize,
        white: if black_is_one { 0 } else { 255 },
        remaining: settings.rows as usize,
        data: Vec::with_capacity(width as usize * settings.rows as usize),
    };
    hayro_ccitt::decode(bytes, &mut output, settings).context("传真图像解码失败")?;
    ensure!(output.remaining == 0, "扫描图像不完整");
    Ok(output.data)
}
