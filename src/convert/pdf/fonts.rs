//! Resolve embedded faces and cache glyph advances used by layout and output.
use super::{Layout, Style};
use crate::media::{self, Face};
use anyhow::{Context, Result, anyhow};
use krilla::text::Font;
use std::sync::Arc;

type AdvanceSlot = std::cell::Cell<(char, Option<f32>)>;
pub(super) struct Typeface<'a> {
    metrics: ttf_parser::Face<'a>,
    pub(super) font: Font,
    widths: Box<[AdvanceSlot]>,
}
impl<'a> Typeface<'a> {
    fn new(data: &'a Arc<Vec<u8>>) -> Result<Self> {
        Ok(Self {
            metrics: ttf_parser::Face::parse(data, 0).map_err(|_| anyhow!("无法读取字体度量"))?,
            font: Font::new(data.clone().into(), 0).context("无法嵌入 PDF 字体")?,
            widths: vec![std::cell::Cell::new(('\0', None)); 2048].into_boxed_slice(),
        })
    }
    pub(super) fn advance(&self, c: char) -> Option<f32> {
        let slot = &self.widths[(c as usize) % self.widths.len()];
        let (stored, advance) = slot.get();
        if stored == c {
            return advance;
        }
        let advance = self
            .metrics
            .glyph_index(c)
            .and_then(|gid| self.metrics.glyph_hor_advance(gid))
            .map(|w| w as f32 / self.metrics.units_per_em() as f32);
        slot.set((c, advance));
        advance
    }
}

pub(super) fn load() -> Result<[Typeface<'static>; 3]> {
    let regular = media::shared_font(Face::Body).context("未找到可用于 PDF 的字体")?;
    let bold = media::shared_font(Face::Bold).unwrap_or(regular);
    let mono = media::shared_font(Face::Mono).unwrap_or(regular);
    Ok([
        Typeface::new(regular)?,
        Typeface::new(bold)?,
        Typeface::new(mono)?,
    ])
}

impl Layout<'_> {
    pub(super) fn glyph(&self, c: char, mut style: Style) -> (Style, f32) {
        let a = self.fonts[style.face]
            .advance(c)
            .or_else(|| {
                style.face = 0;
                self.fonts[0].advance(c)
            })
            .unwrap_or(1.);
        (style, style.size * a)
    }
}
