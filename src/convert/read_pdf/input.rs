//! Page selection and the immutable PDF snapshot shared by the page picker
//! and importer. File contents are never fetched again after preview.
use super::raster;
use crate::{
    convert::{self, pdf::Preview},
    media::{self, Face},
};
use anyhow::{Context, Result, ensure};
use hayro::{
    hayro_interpret::{
        InterpreterSettings, RenderContent,
        font::{FontData, FontQuery, StandardFont},
    },
    hayro_syntax::Pdf,
};
use lopdf::{Document, ObjectId};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};

/// One handle per import. A caller may cancel even after a worker has
/// started OCR. Cancellation is checked between pages and before extraction.
#[derive(Default, Clone)]
pub struct PdfProgress(Arc<Mutex<PdfStage>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PdfStage {
    #[default]
    Opening,
    Preparing(usize, usize),
    Reading(usize, usize),
    Recognizing(u32),
    Finishing,
    Cancelled,
}

impl PdfProgress {
    pub fn cancel(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = PdfStage::Cancelled;
    }
    pub fn stage(&self) -> PdfStage {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn report(&self, next: PdfStage) -> std::io::Result<()> {
        let mut stage = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if *stage == PdfStage::Cancelled {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "已取消 PDF 导入。",
            ));
        }
        *stage = next;
        Ok(())
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfMode {
    #[default]
    Auto,
    Text,
    Ocr,
}
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct PdfImport {
    /// One-based page numbers. Empty means the complete document.
    pub pages: String,
    pub mode: PdfMode,
}

impl PdfImport {
    pub fn selected(&self, total: usize) -> Result<Vec<u32>> {
        ensure!(
            (1..=10_000).contains(&total),
            "PDF 需要包含 1 至 10000 页。"
        );
        let expression = self.pages.trim();
        ensure!(expression.len() <= 4096, "页码列表过长。");
        let mut selected = vec![expression.is_empty(); total];
        if !expression.is_empty() {
            let page = |s: &str| -> Result<usize> {
                let value = s
                    .trim()
                    .parse::<usize>()
                    .context("请填写页码或范围，例如 1,3-6,8。")?;
                ensure!((1..=total).contains(&value), "页码应在 1 至 {total} 之间。");
                Ok(value)
            };
            for part in expression.split([',', '，', '、']) {
                let part = part.trim();
                let (first, last) =
                    if let Some((from, to)) = part.split_once(['-', '–', '—', ':', '：']) {
                        ensure!(!from.is_empty() || !to.is_empty(), "请输入起始或结束页码。");
                        let first = if from.is_empty() { 1 } else { page(from)? };
                        let last = if to.is_empty() { total } else { page(to)? };
                        (first, last)
                    } else {
                        let n = page(part)?;
                        (n, n)
                    };
                ensure!(first <= last, "起始页不能大于结束页。");
                selected[first - 1..last].fill(true);
            }
        }
        let pages = selected
            .into_iter()
            .enumerate()
            .filter_map(|(i, yes)| yes.then_some(i as u32 + 1))
            .collect::<Vec<_>>();
        ensure!(
            self.mode != PdfMode::Ocr || pages.len() <= 256,
            "整页重新识别一次最多选择 256 页。"
        );
        Ok(pages)
    }
}

pub struct PdfSource {
    pub(super) bytes: Arc<Vec<u8>>,
    pub(super) document: Document,
    pub(super) pages: BTreeMap<u32, ObjectId>,
}

impl PdfSource {
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(convert::ext(path) == "pdf", "按页导入需要 PDF 文件。");
        ensure!(
            path.metadata()?.len() <= 256 * 1024 * 1024,
            "PDF 超过 256 MiB，请分章处理。"
        );
        Self::open_bytes(std::fs::read(path)?)
    }
    pub(in crate::convert) fn open_bytes(bytes: Vec<u8>) -> Result<Self> {
        ensure!(
            bytes.len() <= 256 * 1024 * 1024,
            "PDF 超过 256 MiB，请分章处理。"
        );
        let document = Document::load_mem(&bytes).context("无法读取 PDF 文件")?;
        ensure!(
            !document.is_encrypted(),
            "此 PDF 受密码保护，请先使用可读取的副本。"
        );
        let pages = document.get_pages();
        ensure!(
            !pages.is_empty() && pages.len() <= 10_000,
            "PDF 需要包含 1 至 10000 页。"
        );
        Ok(Self {
            bytes: Arc::new(bytes),
            document,
            pages,
        })
    }
    pub fn total(&self) -> usize {
        self.pages.len()
    }
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }
    pub fn preview(&self, at: usize, edge: u16) -> Result<Preview> {
        let at = at.min(self.pages.len() - 1);
        let id = self.pages[&(at as u32 + 1)];
        let plan = raster::Plan::inspect(&self.document, id)?;
        ensure!(
            plan.can_draw(),
            "此页包含过大的图像或复杂图形，请直接提取文字。"
        );
        let pdf = Pdf::new(self.bytes.clone())?;
        ensure!(
            pdf.pages().len() == self.total(),
            "页面信息不一致，请直接提取文字。"
        );
        let mut view = settings();
        // Show saved form appearances in the page picker. OCR still uses
        // only the document content and never invokes form actions.
        view.render_content = RenderContent::all();
        let mut proof = Preview::rasterize(&pdf, at, edge, view)?;
        let page = &pdf.pages()[at];
        let [a, b, c, d, e, f] = page.initial_transform(true).as_coeffs();
        let (w, h) = page.render_dimensions();
        let scale = f64::from(edge.clamp(256, 3072)) / f64::from(w.max(h));
        let point = |x: f32, y: f32| {
            [
                ((a * f64::from(x) + c * f64::from(y) + e) * scale) as f32,
                ((b * f64::from(x) + d * f64::from(y) + f) * scale) as f32,
            ]
        };
        for (_, value, widget) in super::tagged::task_widgets(&self.document, id) {
            // Some form editors replace the vector check with a symbol
            // from a font absent on this system, or leave a stale /AS.
            let flags = widget
                .get(b"F")
                .and_then(lopdf::Object::as_i64)
                .unwrap_or(0);
            if flags & (1 | 2 | 32) != 0 {
                continue;
            }
            let Some([x0, y0, x1, y1]) = widget
                .get(b"Rect")
                .ok()
                .and_then(|v| self.document.dereference(v).ok()?.1.as_array().ok())
                .map(Vec::as_slice)
            else {
                continue;
            };
            let (Ok(x0), Ok(y0), Ok(x1), Ok(y1)) =
                (x0.as_float(), y0.as_float(), x1.as_float(), y1.as_float())
            else {
                continue;
            };
            if (8.0..=22.0).contains(&(x1 - x0)) && ((y1 - y0) - (x1 - x0)).abs() < 0.1 {
                proof.task(value, point(x0, y1), point(x1, y0));
            }
        }
        Ok(proof)
    }
    pub fn import(self, path: &Path, options: &PdfImport) -> Result<convert::Imported> {
        self.import_with_progress(path, options, &PdfProgress::default())
    }
    pub fn import_with_progress(
        self,
        path: &Path,
        options: &PdfImport,
        progress: &PdfProgress,
    ) -> Result<convert::Imported> {
        let mut notes = vec![];
        progress.report(PdfStage::Opening)?;
        let mut images = crate::assets::ImportImages::default();
        let text = super::read(self, options, &mut images, &mut notes, progress)?;
        progress.report(PdfStage::Finishing)?;
        // The snapshot determines the format. The caller's path only provides a base.
        let data = convert::import::finish_import(path, "pdf", text, notes, images)?;
        progress.report(PdfStage::Finishing)?;
        Ok(data)
    }
}

pub(super) fn settings() -> InterpreterSettings {
    InterpreterSettings {
        render_content: RenderContent::PAGE,
        font_resolver: Arc::new(|query| {
            use StandardFont::*;
            let face = match query {
                FontQuery::Standard(
                    Courier | CourierBold | CourierOblique | CourierBoldOblique,
                ) => Face::Mono,
                FontQuery::Standard(
                    HelveticaBold | HelveticaBoldOblique | TimesBold | TimesBoldItalic,
                ) => Face::LatinBold,
                FontQuery::Standard(_) => Face::Latin,
                FontQuery::Fallback(font) if font.character_collection.is_some() => {
                    if font.is_bold { Face::Bold } else { Face::Body }
                }
                FontQuery::Fallback(font) if font.is_fixed_pitch => Face::Mono,
                FontQuery::Fallback(font) if font.is_bold => Face::LatinBold,
                _ => Face::Latin,
            };
            let data = media::shared_font(face)?.clone() as FontData;
            Some((data, 0))
        }),
        ..Default::default()
    }
}

#[test]
fn multiple_ranges_preserve_page_order_and_validate_limits() {
    let selection = |s: &str| {
        PdfImport {
            pages: s.into(),
            mode: PdfMode::Auto,
        }
        .selected(9)
    };
    assert_eq!(selection(" 9, 2-4，4、6:7 ").unwrap(), [2, 3, 4, 6, 7, 9]);
    assert_eq!(selection("-2,8-").unwrap(), [1, 2, 8, 9]);
    for bad in ["1,,3", "3,", "0", "8:7", "1:15", "-", "1-2-4", "t"] {
        assert!(selection(bad).is_err(), "{bad}");
    }
    assert_eq!(selection("").unwrap().len(), 9);
    assert!(
        PdfImport {
            mode: PdfMode::Ocr,
            ..Default::default()
        }
        .selected(257)
        .is_err()
    );
}
