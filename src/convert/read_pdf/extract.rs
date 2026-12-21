//! Collect physical rows and page resources from PDF drawing callbacks.
use super::{PdfProgress, PdfStage, Role, Row, flow, links, math, raster, streams, tagged};
use anyhow::{Context, Result, bail};
use lopdf::{Document, ObjectId};
use pdf_extract::{ColorSpace, MediaBox, OutputDev, OutputError, Path, PathOp, Transform};
use std::collections::BTreeMap;
use tagged::{Extra, Extras, Hint};

pub(super) struct Extracted {
    pub rows: Vec<Row>,
    pub links: links::Links,
    pub plans: Vec<(u32, raster::Plan)>,
    pub total: usize,
    pub missed: usize,
}

pub(super) fn collect(
    mut doc: Document,
    pages: &BTreeMap<u32, ObjectId>,
    numbers: &[u32],
    progress: &PdfProgress,
) -> Result<Extracted> {
    let mut plans = Vec::with_capacity(numbers.len());
    let mut extractor = Extractor {
        progress: progress.clone(),
        links: links::Links::new(&doc, numbers.iter().map(|&n| (pages[&n], n)).collect()),
        numbers: numbers.to_vec(),
        ..Default::default()
    };
    streams::widths(&mut doc)?;
    let mut selected = vec![];
    for (i, &number) in extractor.numbers.iter().enumerate() {
        progress.report(PdfStage::Preparing(i + 1, extractor.numbers.len()))?;
        let page_id = pages[&number];
        extractor.links.collect(&doc, number, page_id);
        plans.push((number, extractor.extras.prepare(&mut doc, page_id)?));
        selected.push(lopdf::Object::Reference(page_id));
    }
    if selected.len() != pages.len() {
        // Traverse only selected pages. Retaining the original parent
        // chains keeps inherited media boxes and resources intact.
        let count = selected.len() as i64;
        let tree =
            doc.add_object(lopdf::dictionary! {"Type"=>"Pages","Count"=>count,"Kids"=>selected});
        doc.catalog_mut()?.set("Pages", tree);
    }
    pdf_extract::output_doc(&doc, &mut extractor).context("无法解析 PDF 文字层")?;
    if extractor.total > 96 * 1024 * 1024 {
        bail!("PDF 文字内容过大，请分章导入。");
    }
    // Drop the normalized document and image cache before rasterizing pages.
    Ok(Extracted {
        rows: extractor.rows,
        links: extractor.links,
        plans,
        total: extractor.total,
        missed: extractor.extras.missed,
    })
}

#[derive(Default)]
struct Extractor {
    progress: PdfProgress,
    rows: Vec<Row>,
    numbers: Vec<u32>,
    page: u32,
    page_top: f64,
    total: usize,
    roles: Vec<Role>,
    places: Vec<Option<std::sync::Arc<flow::Place>>>,
    font: Hint,
    equation: math::Run,
    extras: Extras,
    links: links::Links,
}
impl Extractor {
    fn finish_math(&mut self) {
        let Some(g) = self.equation.take() else {
            return;
        };
        if self.rows.last().is_none_or(|r| {
            r.block || r.page != self.page || (r.y - g.y).abs() > g.size.max(r.size) * 0.65
        }) {
            self.rows.push(Row {
                page: self.page,
                x: g.x,
                y: g.y,
                size: g.size,
                end: g.x,
                ..Default::default()
            });
        }
        let row = self.rows.last_mut().unwrap();
        if g.x - row.end > g.size * 0.2
            && row
                .spans
                .last()
                .is_some_and(|(_, s)| !s.ends_with(char::is_whitespace))
        {
            row.append(Role::Plain, " ");
        }
        row.append(Role::Equation, &g.text);
        row.end = g.x + g.width;
        row.size = row.size.max(g.size);
    }
    fn horizontal(&mut self, ctm: &Transform, x: f64, y: f64, x2: f64) {
        if self.equation.pending() && ctm.m12.abs() < 0.01 {
            let a = x * ctm.m11 + y * ctm.m21 + ctm.m31;
            let b = x2 * ctm.m11 + y * ctm.m21 + ctm.m31;
            let y = self.page_top - (x * ctm.m12 + y * ctm.m22 + ctm.m32);
            self.equation.rule(a, b, y);
        }
    }
    fn extra(&mut self, event: Extra) {
        if !matches!(event, Extra::Font(_)) {
            self.finish_math();
        }
        match event {
            Extra::Font(f) => self.font = f,
            Extra::Start(role, place) => {
                self.roles.push(role);
                self.places.push(place);
            }
            Extra::End => {
                self.roles.pop();
                self.places.pop();
            }
            Extra::Block(text) => {
                self.rows.push(Row {
                    place: self.places.iter().rev().flatten().next().cloned(),
                    page: self.page,
                    block: true,
                    spans: vec![(Role::Plain, text)],
                    ..Default::default()
                });
            }
            Extra::Inline(text, point) => {
                let place = self.places.iter().rev().flatten().next();
                let (x, y) = point
                    .map(|(x, y)| (x, self.page_top - y))
                    .unwrap_or((0., 0.));
                if self.rows.last().is_none_or(|r| {
                    r.place.as_ref() != place
                        || r.block
                        || r.page != self.page
                        || place.is_none()
                            && point.is_some()
                            && (r.y - y).abs() > r.size.max(12.) * 0.8
                }) {
                    self.rows.push(Row {
                        place: place.cloned(),
                        page: self.page,
                        x,
                        y,
                        end: x,
                        size: 11.,
                        ..Default::default()
                    });
                }
                let row = self.rows.last_mut().unwrap();
                row.append(Role::Markup, &text);
                row.after_formula = true;
                row.end = x;
            }
        }
    }
}

impl OutputDev for Extractor {
    fn begin_page(
        &mut self,
        page: u32,
        media: &MediaBox,
        _: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        self.progress
            .report(PdfStage::Reading(page as usize, self.numbers.len()))?;
        self.page = self
            .numbers
            .get(page.saturating_sub(1) as usize)
            .copied()
            .unwrap_or(page);
        self.page_top = media.ury;
        self.links.page_top(self.page, self.page_top);
        self.font = Hint::Body;
        self.roles.clear();
        self.places.clear();
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        self.finish_math();
        Ok(())
    }
    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn stroke(
        &mut self,
        ctm: &Transform,
        _: &ColorSpace,
        _: &[f64],
        path: &Path,
    ) -> Result<(), OutputError> {
        if let [PathOp::MoveTo(x, y), PathOp::LineTo(x2, y2)] = path.ops.as_slice()
            && (y - y2).abs() < 0.05
        {
            self.horizontal(ctm, *x, *y, *x2);
        }
        Ok(())
    }
    fn fill(
        &mut self,
        ctm: &Transform,
        _: &ColorSpace,
        _: &[f64],
        path: &Path,
    ) -> Result<(), OutputError> {
        if let [PathOp::Rect(x, y, w, h)] = path.ops.as_slice()
            && *x == tagged::SIGNAL
            && *w == 0.
            && *h == 0.
            && let Some(event) = self
                .extras
                .events
                .get_mut(*y as usize)
                .and_then(Option::take)
        {
            self.extra(event);
        } else if let [PathOp::Rect(x, y, w, h)] = path.ops.as_slice()
            && h.abs() < 2.
        {
            self.horizontal(ctm, *x, y + h * 0.5, x + w);
        }
        Ok(())
    }
    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        text: &str,
    ) -> Result<(), OutputError> {
        if text.is_empty() || self.total > 96 * 1024 * 1024 || self.roles.contains(&Role::Skip) {
            return Ok(());
        }
        self.total += text.len();
        let size = (trm.m22.hypot(trm.m21) * font_size.abs()).clamp(1., 500.);
        let x = trm.m31;
        let y = self.page_top - trm.m32;
        if !x.is_finite() || !y.is_finite() || !size.is_finite() {
            return Ok(());
        }
        let advance = width * font_size.abs() * trm.m11.hypot(trm.m12);
        let font = if self.places.iter().rev().flatten().next().is_some() {
            Hint::Body
        } else if self.roles.contains(&Role::Equation) {
            Hint::Math
        } else {
            self.font
        };
        if self.equation.pending() && !self.equation.fits(font, x, y, size, text) {
            self.finish_math();
        }
        if font == Hint::Math || self.equation.pending() {
            self.equation.push(math::Glyph {
                text: text.into(),
                x,
                y,
                size,
                width: advance,
            });
            return Ok(());
        }
        let place = self.places.iter().rev().flatten().next();
        let new_row = self.rows.last().is_none_or(|r| {
            r.place.as_ref() != place
                || r.block
                || r.page != self.page
                || place.is_none()
                    && ((r.y - y).abs() > r.size.max(size) * 0.6
                        || (r.end - x > size * 1.2
                            && ((r.y - y).abs() > size * 0.16 || x < r.x - size)))
        });
        if new_row {
            self.rows.push(Row {
                place: place.cloned(),
                size,
                x,
                y,
                near_edge: y < self.page_top * 0.07 || y > self.page_top * 0.92,
                end: x,
                page: self.page,
                ..Default::default()
            });
        }
        let row = self.rows.last_mut().unwrap();
        let gap = x - row.end;
        let role = self
            .links
            .at(self.page, x + advance.max(0.02) * 0.5, trm.m32 + size * 0.3)
            .or_else(|| {
                self.roles
                    .iter()
                    .rev()
                    .find(|&&r| r != Role::Plain)
                    .copied()
            })
            .unwrap_or_else(|| match font {
                Hint::Bold => Role::Bold,
                Hint::Italic => Role::Italic,
                Hint::Code => Role::Code,
                _ if size <= row.size * 0.85
                    && (row.y - y).abs() > row.size * 0.14
                    && (x - row.end).abs() <= size =>
                {
                    if y < row.y {
                        Role::Sup
                    } else {
                        Role::Sub
                    }
                }
                _ => Role::Plain,
            });
        if place.is_none()
            && !row.after_formula
            && gap > size * 0.22
            && !row.spans.is_empty()
            && (gap > size * 1.7
                || !row
                    .spans
                    .last()
                    .is_some_and(|(_, s)| s.ends_with(char::is_whitespace))
                    && !text.starts_with(char::is_whitespace))
        {
            let same = row.spans.last().is_some_and(|(r, _)| *r == role);
            if same && role == Role::Code && gap < size * 12. {
                let count = (gap / (size * 0.525)).round().max(1.) as usize;
                row.append(role, &" ".repeat(count));
            } else if gap > size * 1.7 {
                row.column_gap(x);
            } else {
                row.append(if same { role } else { Role::Plain }, " ");
            }
        }
        if !text.contains(char::is_control) {
            row.append(role, text);
        }
        row.after_formula = false;
        row.size = row.size.max(size);
        row.end = x + advance;
        Ok(())
    }
}
