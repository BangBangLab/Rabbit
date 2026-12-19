use super::*;
use crate::buffer::Buffer;
use anyhow::ensure;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    #[default]
    A4,
    A3,
    A5,
    Letter,
    Legal,
}
impl Paper {
    pub const ALL: [Self; 5] = [Self::A4, Self::A3, Self::A5, Self::Letter, Self::Legal];
    pub fn name(&self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::A5 => "A5",
            Self::Letter => "Letter",
            Self::Legal => "Legal",
        }
    }
    pub fn points(&self) -> [f32; 2] {
        match self {
            Self::A4 => [595.28, 841.89],
            Self::A3 => [841.89, 1190.55],
            Self::A5 => [419.53, 595.28],
            Self::Letter => [612., 792.],
            Self::Legal => [612., 1008.],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PdfSettings {
    pub paper: Paper,
    pub landscape: bool,
    pub margin_mm: u8,
    pub font_pt: u8,
    pub numbers: bool,
    pub header: bool,
    pub chapters: bool,
    pub interactive_tasks: bool,
}
impl Default for PdfSettings {
    fn default() -> Self {
        Self {
            paper: Paper::A4,
            landscape: false,
            margin_mm: 19,
            font_pt: 11,
            numbers: true,
            header: false,
            chapters: false,
            interactive_tasks: true,
        }
    }
}
impl PdfSettings {
    pub fn dimensions(&self) -> [f32; 2] {
        let [w, h] = self.paper.points();
        if self.landscape { [h, w] } else { [w, h] }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (8..=34).contains(&self.margin_mm),
            "PDF 页边距应为 8 至 34 毫米。"
        );
        ensure!(
            (9..=16).contains(&self.font_pt),
            "PDF 正文字号应为 9 至 16 磅。"
        );
        Ok(())
    }
    pub(super) fn page(self) -> Result<Page> {
        self.validate()?;
        let [width, height] = self.dimensions();
        let margin = f32::from(self.margin_mm) * 72. / 25.4;
        Ok(Page {
            width,
            height,
            left: margin,
            right: width - margin,
            top: if self.header { margin.max(40.) } else { margin },
            bottom: height
                - if self.numbers {
                    margin.max(38.)
                } else {
                    margin
                },
            scale: f32::from(self.font_pt) / 11.,
            options: self,
        })
    }
}
#[derive(Clone, Copy)]
pub(super) struct Page {
    pub width: f32,
    pub height: f32,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub scale: f32,
    pub options: PdfSettings,
}
impl Page {
    pub fn max_figure_height(self) -> f32 {
        (self.bottom - self.top - 24.).max(30.)
    }
}

/// Compose an in-memory PDF. The preview and the save operation share the
/// same bytes, even when the backing Markdown or its pictures change later.
pub struct Composed {
    pub bytes: Arc<Vec<u8>>,
    pub notes: Vec<String>,
}
impl Composed {
    pub fn save(&self, path: &Path, expected: Option<crate::storage::Stamp>) -> Result<()> {
        ensure!(super::super::ext(path) == "pdf", "请选择 .pdf 文件名。");
        crate::storage::atomic_write(path, expected, |out| {
            out.write_all(&self.bytes)?;
            Ok(())
        })?;
        Ok(())
    }
}
pub fn compose<'a>(
    buf: &Buffer,
    base: impl Into<crate::assets::Resolver<'a>>,
    settings: PdfSettings,
) -> Result<Composed> {
    let base = base.into();
    ensure!(
        buf.len() <= super::super::LAYOUT_LIMIT,
        "排版导出限 96 MiB，请先选择需要的章节或段落。"
    );
    ensure!(buf.writable(), "原文件读取异常，无法安全导出。");
    settings.validate()?;
    let normalized = super::super::normalize(&buf.full_text()?);
    let mut doc = md2star_rs::reader::checked_read(&normalized).map_err(anyhow::Error::msg)?;
    doc.meta.bibliography.clear();
    doc.meta.csl = None;
    let mut notes = vec![];
    super::super::prepare_contents(&mut doc, &mut notes);
    let bytes = write(&doc, base, &mut notes, settings)?;
    Ok(Composed {
        bytes: Arc::new(bytes),
        notes,
    })
}
