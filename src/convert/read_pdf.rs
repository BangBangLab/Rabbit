//! Recover document structure from tagged content where available, falling
//! back to glyph baselines, font sizes and repeated column gaps.
mod columns;
mod flow;
pub(super) mod input;
mod links;
mod math;
pub(super) mod ocr;
mod pictures;
mod raster;
mod streams;
mod tagged;
use anyhow::{Context, Result, bail, ensure};
use input::{PdfImport, PdfMode, PdfProgress, PdfSource, PdfStage};
use pdf_extract::{ColorSpace, MediaBox, OutputDev, OutputError, Path, PathOp, Transform};
use std::fmt::Write as _;
use tagged::{Extra, Extras, Hint, Role};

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
    fn render(&self) -> String {
        if let [(Role::Equation, tex)] = self.spans.as_slice() {
            return crate::media::math_markup(tex, true);
        }
        let mut text = String::new();
        for (role, s) in &self.spans {
            let literal;
            let s = if self.place.is_some()
                && !self.block
                && !self.code()
                && !matches!(
                    role,
                    Role::Equation | Role::Code | Role::Reference | Role::Link(_) | Role::Markup
                )
                && s.contains(['*', '$'])
            {
                literal = s.replace('*', r"\*").replace('$', r"\$");
                &literal
            } else {
                s
            };
            if *role == Role::Reference
                && s.starts_with('[')
                && s.ends_with(']')
                && self.place.is_some()
            {
                text.push_str("[^");
                text.push_str(&s[1..]);
                continue;
            }
            let sign = match role {
                Role::Bold => "**",
                Role::Italic => "*",
                Role::Sup => "^",
                Role::Sub => "~",
                Role::Highlight => "==",
                Role::Strike => "~~",
                Role::Underline => "<u>",
                Role::Equation => "$",
                Role::Code if !self.code() => "`",
                _ => "",
            };
            if !sign.is_empty() && !s.trim().is_empty() {
                let before = s.len() - s.trim_start().len();
                text.push_str(&s[..before]);
                text.push_str(sign);
                text.push_str(s.trim());
                text.push_str(if *role == Role::Underline {
                    "</u>"
                } else {
                    sign
                });
                text.push_str(&s[s.trim_end().len()..]);
            } else {
                text.push_str(s);
            }
        }
        text
    }
    fn candidate(&self, normal: f64, text: &str) -> bool {
        !self.block
            && !self.code()
            && !self.scanned
            && !text.contains('\t')
            && !self
                .spans
                .iter()
                .any(|(r, _)| matches!(r, Role::Equation | Role::Quote | Role::Heading(_)))
            && text.chars().take(151).count() <= 150
            && !list_item(text)
            && !text.ends_with(['。', ',', '，', '；', ';'])
            && (self.size >= normal * 1.14
                || self.size >= normal * 1.065 && self.spans.iter().any(|(r, _)| *r == Role::Bold))
    }
    fn heading(&self, normal: f64, text: &str, sizes: &[i32]) -> u8 {
        if let Some(level) = self.spans.iter().find_map(|(r, _)| {
            if let Role::Heading(n) = r {
                Some(*n)
            } else {
                None
            }
        }) {
            return level;
        }
        if !self.candidate(normal, text) {
            return 0;
        }
        let height = (self.size * 2.).round() as i32;
        (1 + sizes.partition_point(|s| *s > height)).min(6) as u8
    }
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

fn table_line(output: &mut String, line: &str) {
    output.push('|');
    for cell in line.split('\t') {
        output.push(' ');
        output.push_str(&cell.trim().replace('|', r"\|"));
        output.push_str(" |");
    }
    output.push('\n');
}
fn list_item(text: &str) -> bool {
    let trimmed = text.trim_start();
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    trimmed.starts_with(['•', '◦', '▪', '●', '☐', '☑', '✓', '⊠', '□'])
        || ["[x]", "[ ]", "[X]"].iter().any(|p| trimmed.starts_with(p))
        || (digits > 0
            && (trimmed[digits..].starts_with(')')
                || trimmed[digits..]
                    .strip_prefix('.')
                    .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))))
}
fn normal_size(rows: &[Row]) -> f64 {
    let mut histogram = [0usize; 201];
    for row in rows {
        if row.block
            || row.code()
            || row
                .spans
                .iter()
                .any(|(r, _)| matches!(r, Role::Heading(_) | Role::Equation))
        {
            continue;
        }
        let i = (row.size * 2.).round().clamp(1., 200.) as usize;
        histogram[i] += row
            .spans
            .iter()
            .map(|(_, s)| s.chars().count())
            .sum::<usize>();
    }
    histogram
        .iter()
        .enumerate()
        .filter(|&(_, n)| *n > 0)
        .max_by_key(|&(_, n)| n)
        .map_or(11., |(i, _)| i as f64 * 0.5)
}
fn markdown(rows: Vec<Row>) -> String {
    let normal = normal_size(&rows);
    let rows = math::combine(columns::reading_order(rows, normal))
        .into_iter()
        .map(|mut row| {
            let text = row.render();
            if matches!(row.spans.as_slice(), [(Role::Equation, _)]) {
                row.block = true;
            }
            (row, text)
        })
        .filter(|(_, s)| !s.trim().is_empty())
        .collect::<Vec<_>>();
    let mut output = String::new();
    let mut sizes = rows
        .iter()
        .filter(|(r, s)| r.candidate(normal, s.trim()))
        .map(|(r, _)| (r.size * 2.).round() as i32)
        .collect::<Vec<_>>();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    sizes.dedup();
    let mut prev_heading = false;
    let mut i = 0;
    while i < rows.len() {
        let (row, source) = &rows[i];
        let text = source.trim();
        if i > 0
            && row.place.is_none()
            && rows[i - 1].0.place.is_none()
            && rows[i - 1].0.page != row.page
        {
            output.push_str("\n\n---\n\n");
            prev_heading = false;
        }
        if row.block {
            if !output.is_empty() && !output.ends_with("\n\n") {
                output.push_str("\n\n");
            }
            output.push_str(text);
            prev_heading = true;
            i += 1;
            continue;
        }
        if row.code() {
            let mut end = i + 1;
            while end < rows.len() && rows[end].0.code() && rows[end].0.page == row.page {
                end += 1;
            }
            if !output.is_empty() && !output.ends_with("\n\n") {
                output.push_str("\n\n");
            }
            let ticks = rows[i..end]
                .iter()
                .map(|(_, line)| line.trim_start().chars().take_while(|c| *c == '`').count() + 1)
                .max()
                .unwrap_or(3)
                .max(3);
            let fence = "`".repeat(ticks);
            let _ = writeln!(output, "{fence}");
            let left = rows[i..end]
                .iter()
                .map(|(r, _)| r.x)
                .fold(f64::INFINITY, f64::min);
            for (r, line) in &rows[i..end] {
                let indent = ((r.x - left) / (r.size * 0.525).max(1.))
                    .round()
                    .clamp(0., 128.) as usize;
                let _ = writeln!(output, "{}{}", " ".repeat(indent), line.trim_end());
            }
            output.push_str(&fence);
            prev_heading = true;
            i = end;
            continue;
        }
        let tabs = text.matches('\t').count();
        if (1..=19).contains(&tabs) && !list_item(text) {
            let mut end = i + 1;
            while end < rows.len()
                && rows[end].0.page == row.page
                && !rows[end].0.block
                && !list_item(&rows[end].1)
                && rows[end].1.matches('\t').count() == tabs
                && rows[end].0.y - rows[end - 1].0.y < normal * 4.
            {
                end += 1;
            }
            if end > i + 1 {
                if !output.is_empty() && !output.ends_with("\n\n") {
                    output.push_str("\n\n");
                }
                table_line(&mut output, text);
                output.push('|');
                output.push_str(&" --- |".repeat(tabs + 1));
                output.push('\n');
                for (_, line) in &rows[i + 1..end] {
                    table_line(&mut output, line);
                }
                output.pop();
                prev_heading = true;
                i = end;
                continue;
            }
        }
        let level = row.heading(normal, text, &sizes);
        let plain;
        let text = if level > 0
            && row
                .spans
                .iter()
                .all(|(r, _)| matches!(r, Role::Bold | Role::Plain | Role::Heading(_)))
        {
            plain = row
                .spans
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<String>();
            plain.trim()
        } else {
            text
        };
        let task = text.starts_with("[x]") || text.starts_with("[ ]") || text.starts_with("[X]");
        let list = task || text.starts_with(['•', '◦', '▪', '●', '☐', '☑', '✓', '⊠', '□']);
        let quote = row.spans.iter().any(|(r, _)| *r == Role::Quote);
        if i > 0 && !output.ends_with("\n\n") {
            let prev = &rows[i - 1].0;
            let math_wrap = prev.spans.iter().any(|(r, _)| *r == Role::Equation)
                && (prev.x - row.x).abs() < normal
                && row.y - prev.y <= normal.max(prev.size) * 2.3
                && !rows[i - 1]
                    .1
                    .trim_end()
                    .ends_with(['。', '！', '？', '.', '!', '?']);
            if level > 0
                || row.column_start
                || prev_heading
                || quote
                || row.y - prev.y > normal * 1.94
                    && !math_wrap
                    && !(list_item(text) && list_item(&rows[i - 1].1))
                || row.y < prev.y - normal
            {
                output.push_str("\n\n");
            } else if row.scanned
                || list_item(text)
                || text.contains('\t')
                || rows[i - 1].1.contains('\t')
            {
                output.push('\n');
            } else if output.ends_with('-') && text.starts_with(|c: char| c.is_ascii_lowercase()) {
                output.pop();
            } else if output.ends_with(|c: char| c.is_ascii())
                && text.starts_with(|c: char| c.is_ascii())
            {
                output.push(' ');
            }
        }
        if level > 0 {
            output.push_str(&"#".repeat(level as usize));
            output.push(' ');
        }
        if quote {
            output.push_str("> ");
        }
        if task {
            output.push_str(if text.starts_with("[ ]") {
                "- [ ] "
            } else {
                "- [x] "
            });
            output.push_str(text[3..].trim_start());
        } else if list {
            let ch = text.chars().next().unwrap();
            output.push_str(match ch {
                '☐' | '□' => "- [ ] ",
                '☑' | '✓' | '⊠' => "- [x] ",
                _ => "- ",
            });
            output.push_str(text[ch.len_utf8()..].trim_start());
        } else {
            output.push_str(&text.replace('\t', " "));
        }
        prev_heading = level > 0 || quote;
        i += 1;
    }
    output.push('\n');
    output
}

fn read(
    source: PdfSource,
    options: &PdfImport,
    notes: &mut Vec<String>,
    progress: &PdfProgress,
) -> Result<String> {
    let PdfSource {
        bytes,
        document: mut doc,
        pages,
    } = source;
    let numbers = options.selected(pages.len())?;
    let mut plans = Vec::with_capacity(numbers.len());
    if options.mode == PdfMode::Ocr {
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
        raster::recover(bytes, &plans, &mut rows, notes, true, progress)?;
        progress.report(PdfStage::Finishing)?;
        return Ok(markdown(rows));
    }
    let mut extractor = Extractor {
        progress: progress.clone(),
        links: links::Links::new(&doc, numbers.iter().map(|&n| (pages[&n], n)).collect()),
        numbers,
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
    // Release the normalized copy and the data-URL cache before rendering
    // composite scans. Keep ownership of the original, unmodified bytes.
    drop(doc);
    let missed = extractor.extras.missed;
    drop(extractor.extras);
    if extractor.total > 96 * 1024 * 1024 {
        bail!("PDF 文字内容过大，请分章导入。");
    }
    for row in &mut extractor.rows {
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
        let composed = raster::recover(bytes, &plans, &mut extractor.rows, notes, false, progress)?;
        composed + ocr::scanned_pages(&mut extractor.rows, notes, progress)?
    };
    progress.report(PdfStage::Finishing)?;
    if extractor.total == 0 && recognized == 0 {
        if extractor.rows.is_empty() {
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
        let mut starts = std::collections::HashSet::new();
        let mut ends = std::collections::HashSet::new();
        let mut numbers = vec![];
        for (i, row) in extractor.rows.iter().enumerate() {
            if !starts.insert(row.page) {
                continue;
            }
            if row.place.is_none() && !row.block && row.render().trim() == row.page.to_string() {
                numbers.push(i);
            }
        }
        for (i, row) in extractor.rows.iter().enumerate().rev() {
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
                extractor.rows[i].spans.clear();
            }
        }
    }
    let populated = extractor
        .rows
        .iter()
        .filter(|r| r.spans.iter().any(|(_, s)| !s.trim().is_empty()))
        .map(|r| r.page)
        .collect::<std::collections::HashSet<_>>();
    let blank = extractor
        .numbers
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
    flow::join_pages(&mut extractor.rows);
    extractor.links.apply(&mut extractor.rows);
    Ok(markdown(flow::assemble(extractor.rows)))
}
