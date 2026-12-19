//! An image stream is not necessarily a page. Scanners tile, rotate and
//! clip strips. Recover their visible composition before running OCR.
//! Simple scans still use the original-resolution, single-image path.
use super::{PdfProgress, PdfStage, Role, Row, ocr};
use crate::{convert::pdf::Preview, media::Artwork};
use anyhow::{Result, ensure};
use hayro::hayro_syntax::Pdf;
use lopdf::{Document, Object, ObjectId, content::Operation};
use std::{
    collections::{HashMap, HashSet},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

pub(super) const MAX_PAGES: usize = 256;
const MAX_PROOFS: usize = 128 * 1024 * 1024;

pub(super) struct Plan {
    safe: bool,
    complex: bool,
    pub missing: bool,
}

fn rotated(doc: &Document, id: ObjectId) -> bool {
    let mut page = Some(id);
    for _ in 0..64 {
        let Some(dict) = page.and_then(|i| doc.get_dictionary(i).ok()) else {
            break;
        };
        if let Ok(rotate) = dict.get(b"Rotate").and_then(Object::as_i64) {
            return rotate % 360 != 0;
        }
        page = dict.get(b"Parent").and_then(Object::as_reference).ok();
    }
    false
}

impl Plan {
    pub(super) fn inspect(doc: &Document, id: ObjectId) -> Result<Self> {
        let page = super::streams::page(doc, id)?;
        Ok(Self::new(doc, id, &page.commands, &page.images))
    }
    pub(super) fn can_draw(&self) -> bool {
        self.safe
    }
    pub(super) fn new(
        doc: &Document,
        id: ObjectId,
        ops: &[Operation],
        images: &HashMap<Vec<u8>, ObjectId>,
    ) -> Self {
        let mut safe = ops.len() <= 300_000 && images.len() <= 512;
        let mut pixels = 0u64;
        let mut clipped = false;
        for id in images.values() {
            let Some(s) = doc.get_object(*id).ok().and_then(|o| o.as_stream().ok()) else {
                safe = false;
                break;
            };
            let size = |name: &[u8]| {
                s.dict
                    .get(name)
                    .and_then(Object::as_i64)
                    .unwrap_or(i64::MAX)
            };
            let (w, h) = (size(b"Width"), size(b"Height"));
            if !(1..=16_384).contains(&w)
                || !(1..=16_384).contains(&h)
                || s.content.len() > 32 * 1024 * 1024
            {
                safe = false;
                break;
            }
            pixels += (w * h) as u64;
            clipped |= s.dict.has(b"Mask") || s.dict.has(b"SMask") || s.dict.has(b"ImageMask");
        }
        safe &= pixels <= 32_000_000;
        let mut draws = 0;
        let mut paths = 0;
        for op in ops {
            match op.operator.as_str() {
                "Do" => draws += 1,
                "m" | "l" | "c" | "re" => paths += 1,
                "W" | "W*" => clipped = true,
                "cm" if op.operands.len() == 6 => {
                    let matrix = |i: usize| op.operands[i].as_float().unwrap_or(0.);
                    clipped |= matrix(0) < 0.
                        || matrix(3) < 0.
                        || matrix(1).abs() > 0.001
                        || matrix(2).abs() > 0.001;
                }
                _ => {}
            }
        }
        safe &= draws <= 1024;
        let complex = if images.is_empty() {
            // A page made of outlined glyphs has no text callbacks.
            paths >= 96
        } else {
            (draws > 1 || clipped || rotated(doc, id)) && pixels >= 90_000
        };
        Self {
            safe,
            complex,
            missing: false,
        }
    }
    fn candidate(&self) -> bool {
        self.safe && (self.complex || self.missing)
    }
}

fn page(pdf: &Pdf, at: usize, force: bool) -> Result<Artwork> {
    ensure!(at < pdf.pages().len(), "扫描页码超出范围");
    let (w, h) = pdf.pages()[at].render_dimensions();
    ensure!(
        w.is_finite() && h.is_finite() && w.min(h) > 0. && w.max(h) / w.min(h) < 32.,
        "扫描页尺寸不受支持"
    );
    let edge = (w.max(h) * 2.6).clamp(1200., 2200.) as u16;
    let preview = Preview::rasterize(pdf, at, edge, super::input::settings())?;
    let non_white = preview
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[..3].iter().any(|&c| c < 210))
        .take(200)
        .count();
    ensure!(force || non_white >= 200, "页面内容过少");
    Ok(Artwork {
        pixels: preview.pixels,
        width: preview.width as u32,
        height: preview.height as u32,
        size: [w, h],
        baseline: h,
    })
}

pub(super) fn recover(
    bytes: Arc<Vec<u8>>,
    plans: &[(u32, Plan)],
    rows: &mut Vec<Row>,
    notes: &mut Vec<String>,
    force: bool,
    progress: &PdfProgress,
) -> Result<usize> {
    if !force && !plans.iter().any(|(_, p)| p.candidate()) {
        return Ok(0);
    }
    let mut protected = HashSet::new();
    let mut originals = HashSet::new();
    for row in rows.iter() {
        if row.block && row.spans.first().is_some_and(|(_, s)| s.starts_with("![")) {
            originals.insert(row.page);
        } else if row.spans.iter().any(|(_, s)| !s.trim().is_empty()) {
            // Preserve tagged equations, diagrams, code and every page
            // with a selectable text layer, including number-only tables.
            protected.insert(row.page);
        }
    }
    let mut candidates = plans
        .iter()
        .filter_map(|(number, plan)| {
            (force || plan.candidate() && !protected.contains(number)).then_some(*number)
        })
        .peekable();
    if candidates.peek().is_none() {
        return Ok(0);
    }
    let Ok(Ok(pdf)) = catch_unwind(|| Pdf::new(bytes)) else {
        ensure!(!force, "无法整页绘制此 PDF，请改用自动导入。");
        notes.push("部分复合页面无法绘制，已尝试分别提取内嵌图片。".into());
        return Ok(0);
    };
    let mut replacements = HashMap::new();
    let mut recognized = 0;
    let mut graphics = 0;
    let mut budget = MAX_PROOFS;
    let mut limited = false;
    let mut error = None;
    for (attempt, number) in candidates.enumerate() {
        progress.report(PdfStage::Recognizing(number))?;
        if attempt >= MAX_PAGES || budget < 4096 {
            limited = true;
            break;
        }
        let at = number as usize - 1;
        let Ok(Ok(art)) = catch_unwind(AssertUnwindSafe(|| page(&pdf, at, force))) else {
            ensure!(!force, "第 {number} 页无法整页绘制。");
            continue;
        };
        let text = match catch_unwind(|| ocr::recognize(&art)) {
            Ok(Ok(s))
                if force || s.chars().filter(|c| c.is_alphanumeric()).take(4).count() >= 4 =>
            {
                Some(s)
            }
            Ok(Ok(_)) => None,
            Ok(Err(e)) => {
                error.get_or_insert_with(|| format!("第 {number} 页识别提示：{e}"));
                None
            }
            Err(_) => {
                error.get_or_insert_with(|| format!("第 {number} 页识字时发生异常，请核对页面。"));
                None
            }
        };
        progress.report(PdfStage::Recognizing(number))?;
        // A diagram without legible text is still useful. Retain its
        // extracted source images when the input supplies them.
        if text.is_none() && originals.contains(&number) {
            continue;
        }
        let Ok(uri) = art.data_uri() else {
            ensure!(!force, "无法生成第 {number} 页的核对图。");
            continue;
        };
        if uri.len() > budget {
            limited = true;
            break;
        }
        budget -= uri.len();
        let content = if let Some(md) = text {
            recognized += 1;
            format!(
                "{}\n\n![核对扫描原图（第 {number} 页）]({uri})",
                md.trim_end()
            )
        } else {
            graphics += 1;
            format!("![PDF 第 {number} 页]({uri})")
        };
        replacements.insert(
            number,
            Row {
                page: number,
                block: true,
                scanned: true,
                spans: vec![(Role::Plain, content)],
                ..Default::default()
            },
        );
    }
    if !replacements.is_empty() {
        rows.retain(|r| !replacements.contains_key(&r.page));
        rows.extend(replacements.into_values());
        // Stable ordering is important for surrounding paragraphs and tables.
        rows.sort_by_key(|r| r.page);
    }
    if let Some(e) = error {
        notes.push(e);
    }
    if recognized > 0 {
        notes.push(format!(
            "已按整页排版识别 {recognized} 页扫描件或轮廓文字，可打开核对图检查。"
        ));
    }
    if graphics > 0 {
        notes.push(format!(
            "有 {graphics} 页图形没有可识别的文字，已保存为整页配图。"
        ));
    }
    if limited {
        ensure!(!force, "核对图总量已超过 128 MiB，请减少选择的页数。");
        notes.push(
            "整页识别达到 256 页或 128 MiB 核对图上限，剩余页面按文字和内嵌图片导入。".into(),
        );
    }
    Ok(recognized)
}
