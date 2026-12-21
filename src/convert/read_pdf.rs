//! Recover document structure from tagged content where available, falling
//! back to glyph baselines, font sizes and repeated column gaps.
mod columns;
mod extract;
mod flow;
pub(super) mod input;
mod links;
mod math;
pub(super) mod ocr;
mod pictures;
mod raster;
mod reconstruct;
mod streams;
mod tagged;
use crate::assets::ImportImages;
use anyhow::{Result, bail, ensure};
use input::{PdfImport, PdfMode, PdfProgress, PdfSource, PdfStage};
use reconstruct::{list_item, markdown, normal_size};
use tagged::Role;

#[derive(Default)]
struct Row {
    place: Option<std::sync::Arc<flow::Place>>,
    spans: Vec<(Role, String)>,
    size: f64,
    x: f64,
    y: f64,
    end: f64,
    page: u32,
    block: bool,
    scanned: bool,
    near_edge: bool,
    after_formula: bool,
    gutter: Option<columns::Gutter>,
    column_start: bool,
}
impl Row {
    fn append(&mut self, role: Role, s: &str) {
        if let Some((r, text)) = self.spans.last_mut()
            && *r == role
            && text != "\t"
        {
            text.push_str(s);
        } else {
            self.spans.push((role, s.to_owned()));
        }
    }
    fn code(&self) -> bool {
        if let Some(place) = &self.place {
            return place.code();
        }
        self.spans.first().is_some_and(|(r, _)| *r == Role::Code)
            && self.spans.iter().all(|(r, s)| {
                *r == Role::Code
                    || (*r == Role::Plain && !s.chars().any(|c| c.is_ascii_alphanumeric()))
            })
    }
}

fn read(
    source: PdfSource,
    options: &PdfImport,
    images: &mut ImportImages,
    notes: &mut Vec<String>,
    progress: &PdfProgress,
) -> Result<String> {
    let PdfSource {
        bytes,
        document: doc,
        pages,
    } = source;
    let numbers = options.selected(pages.len())?;
    if options.mode == PdfMode::Ocr {
        let mut plans = Vec::with_capacity(numbers.len());
        for (i, &n) in numbers.iter().enumerate() {
            progress.report(PdfStage::Preparing(i + 1, numbers.len()))?;
            let plan = raster::Plan::inspect(&doc, pages[&n])?;
            ensure!(
                plan.can_draw(),
                "第 {n} 页图形过于复杂，请使用自动导入或缩小页码范围。"
            );
            plans.push((n, plan));
        }
        drop(doc);
        let mut rows = vec![];
        raster::recover(bytes, &plans, &mut rows, images, notes, true, progress)?;
        progress.report(PdfStage::Finishing)?;
        return Ok(markdown(rows));
    }
    let extract::Extracted {
        mut rows,
        mut links,
        plans,
        total,
        missed,
    } = extract::collect(doc, &pages, &numbers, progress)?;
    for row in &mut rows {
        if row.place.is_none()
            && row.near_edge
            && !row.block
            && !row.code()
            && row.render().trim() == row.page.to_string()
        {
            row.spans.clear();
        }
    }
    let recognized = if options.mode == PdfMode::Text {
        0
    } else {
        let composed = raster::recover(bytes, &plans, &mut rows, images, notes, false, progress)?;
        composed + ocr::scanned_pages(&mut rows, images, notes, progress)?
    };
    progress.report(PdfStage::Finishing)?;
    if total == 0 && recognized == 0 {
        if rows.is_empty() {
            bail!(
                "未检测到 PDF 文字层或可提取的图像。请使用「按页导入 PDF」中的「整页重新识别」。"
            );
        }
        notes.push("未检测到清晰的文字层，已保留可提取的图像。".into());
    } else if recognized == 0 {
        notes.push("已根据 PDF 标签、文字位置和字号恢复文档，请核对多栏、公式与表格。".into());
    }
    if missed > 0 {
        notes.push(format!("有 {missed} 张图片无法单独提取。"));
    }
    if pages.len() > 1 {
        remove_page_numbers(&mut rows);
    }
    report_blank_pages(&rows, &numbers, notes);
    flow::join_pages(&mut rows);
    links.apply(&mut rows);
    Ok(markdown(flow::assemble(rows)))
}

fn remove_page_numbers(rows: &mut [Row]) {
    let mut starts = std::collections::HashSet::new();
    let mut ends = std::collections::HashSet::new();
    let mut numbers = vec![];
    for (i, row) in rows.iter().enumerate() {
        if !starts.insert(row.page) {
            continue;
        }
        if row.place.is_none() && !row.block && row.render().trim() == row.page.to_string() {
            numbers.push(i);
        }
    }
    for (i, row) in rows.iter().enumerate().rev() {
        if !ends.insert(row.page) {
            continue;
        }
        if row.place.is_none() && !row.block && row.render().trim() == row.page.to_string() {
            numbers.push(i);
        }
    }
    numbers.sort_unstable();
    numbers.dedup();
    if numbers.len() >= 2 {
        for i in numbers {
            rows[i].spans.clear();
        }
    }
}

fn report_blank_pages(rows: &[Row], numbers: &[u32], notes: &mut Vec<String>) {
    let populated = rows
        .iter()
        .filter(|r| r.spans.iter().any(|(_, s)| !s.trim().is_empty()))
        .map(|r| r.page)
        .collect::<std::collections::HashSet<_>>();
    let blank = numbers
        .iter()
        .filter(|n| !populated.contains(n))
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    if !blank.is_empty() {
        let which = blank[..blank.len().min(12)].join("、");
        let more = if blank.len() > 12 {
            format!("等 {} 页", blank.len())
        } else {
            String::new()
        };
        notes.insert(
            0,
            format!("第 {which} 页{more}没有提取出内容。若原文有字，可按页重新识别。"),
        );
    }
}
