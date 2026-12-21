//! Fit natural-width columns, repeat the identifying column across horizontal
//! groups and repeat headers on vertical page breaks. The PDF tag tree keeps
//! each original row/column address so importing can join these groups.
use super::*;
use ast::Align;

pub(super) struct Column {
    pub index: usize,
    x: f32,
    width: f32,
    align: Align,
}
pub(super) struct Band {
    pub columns: Vec<Column>,
    pub total: usize,
    pub first: usize,
    pub spec: String,
    x: f32,
    font: f32,
}
struct Row {
    cells: Vec<Vec<Line>>,
    heights: Vec<f32>,
}
impl Row {
    fn height(&self) -> f32 {
        self.heights.iter().sum()
    }
}
fn groups(wants: &[f32], x: f32, width: f32, font: f32, aligns: &[Align]) -> Vec<Band> {
    let total = wants.len();
    if total == 0 {
        return vec![];
    }
    let mut groups = vec![];
    // Do not squeeze a fourteen-column A5 table into single-glyph strips.
    let limit = ((width / (3.95 * font + 5.)).floor() as usize).clamp(2, 28);
    let count = total.saturating_sub(1).div_ceil(limit - 1).max(1);
    let mut first = 0;
    for i in 0..count {
        let n = (total - first - usize::from(first == 0)).div_ceil(count - i);
        let next = first + n + usize::from(first == 0);
        let indices: Vec<_> = (first > 0)
            .then_some(0)
            .into_iter()
            .chain(first..next)
            .collect();
        let target = indices.iter().map(|&col| wants[col]).sum::<f32>();
        let base = (font * 2.6 + 12.).min(width / indices.len() as f32);
        let extra = (width - base * indices.len() as f32).max(0.);
        let weight = indices
            .iter()
            .map(|&j| (wants[j] - base).max(2.).sqrt())
            .sum::<f32>();
        let mut left = x;
        let mut columns = vec![];
        let mut spec = String::new();
        for (at, &index) in indices.iter().enumerate() {
            let natural = wants[index];
            let w = if at + 1 == indices.len() {
                x + width - left
            } else if target <= width {
                natural + (width - target) / indices.len() as f32
            } else {
                base + extra * (natural - base).max(2.).sqrt() / weight
            };
            let align = aligns.get(index).copied().unwrap_or(Align::Default);
            if index >= first {
                spec.push(match align {
                    Align::Center => 'c',
                    Align::Left => 'l',
                    Align::Right => 'r',
                    Align::Default => 'd',
                });
            }
            columns.push(Column {
                index,
                x: left,
                width: w,
                align,
            });
            left += w;
        }
        groups.push(Band {
            columns,
            total,
            first,
            spec,
            x,
            font,
        });
        first = next;
    }
    groups
}
impl Layout<'_> {
    fn row_plan(&mut self, cells: &[Vec<Inline>], band: &Band, heading: bool) -> Row {
        let style = Style {
            size: band.font,
            face: usize::from(heading),
            header_cell: heading,
            ..Default::default()
        };
        let mut columns = Vec::with_capacity(band.columns.len());
        let mut heights = vec![band.font * 1.55];
        for column in &band.columns {
            let mut lines = Lines::new((column.width - 12.).max(8.), style.size);
            if let Some(items) = cells.get(column.index) {
                self.inlines(&mut lines, items, style);
            }
            if lines.lines.len() > heights.len() {
                heights.resize(lines.lines.len(), 0.);
            }
            for (h, line) in heights.iter_mut().zip(&lines.lines) {
                *h = h.max(line.height());
            }
            columns.push(lines.lines);
        }
        heights[0] += 5.;
        *heights.last_mut().unwrap() += 5.;
        Row {
            cells: columns,
            heights,
        }
    }
    fn row_draw(&mut self, band: &Band, row: &Row, heading: bool) {
        let x = band.x;
        let w = self.page.right - x;
        for (i, &height) in row.heights.iter().enumerate() {
            let pad = if i == 0 { 5. } else { 0. };
            let previous = self.pages.len();
            self.fit(height);
            if heading {
                self.draw(Draw::Rect(x, self.y, w, height, SOFT));
            }
            for (n, col) in band.columns.iter().enumerate() {
                self.draw(Draw::Rect(col.x, self.y, 0.5, height, LINE));
                if let Some(line) = row.cells[n].get(i) {
                    self.draw(Draw::Structure(structure::Op::Cell(n, line.logical)));
                    let space = (col.width - 12. - line.width).max(0.);
                    let dx = match col.align {
                        Align::Center => space * 0.5,
                        Align::Right => space,
                        _ => 0.,
                    };
                    self.place(line, col.x + 6. + dx, self.y + pad);
                }
            }
            self.draw(Draw::Rect(self.page.right, self.y, 0.5, height, LINE));
            if i == 0 || self.pages.len() != previous {
                self.draw(Draw::Rect(x, self.y, w, 0.5, LINE));
            }
            self.y += height;
        }
        self.draw(Draw::Rect(x, self.y, w, 0.5, LINE));
        self.draw(Draw::Structure(structure::Op::EndRow));
    }

    pub(super) fn table(
        &mut self,
        headers: &[Vec<Inline>],
        rows: &[Vec<Vec<Inline>>],
        aligns: &[Align],
        x: f32,
    ) {
        let cols = rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(headers.len());
        if cols > 1024 {
            self.notes.push("超过 1024 列的表格已按文本行排版".into());
            for cells in std::iter::once(headers).chain(rows.iter().map(Vec::as_slice)) {
                self.code(
                    &cells
                        .iter()
                        .map(|x| ast::plain_text(x))
                        .collect::<Vec<_>>()
                        .join(" | "),
                    x,
                    "",
                );
            }
            return;
        }
        let font = 9.5 * self.page.scale;
        let mut wants = vec![font * 2.6 + 12.; cols];
        for (i, row) in std::iter::once(headers)
            .chain(rows.iter().take(64).map(Vec::as_slice))
            .enumerate()
        {
            let style = Style {
                face: usize::from(i == 0),
                size: font,
                ..Default::default()
            };
            for (j, cell) in row.iter().enumerate() {
                let w = ast::plain_text(cell)
                    .chars()
                    .take(96)
                    .map(|c| self.glyph(c, style).1)
                    .sum::<f32>();
                wants[j] = wants[j].max(w.min(30. * font) + 13.);
            }
        }
        let bands = groups(&wants, x, self.page.right - x, font, aligns);
        if bands.len() > 1 {
            self.notes.push(format!(
                "{} 列宽表已分成 {} 组，每组保留首列。",
                cols,
                bands.len()
            ));
        }
        let number = self.next_id();
        let usable = self.page.bottom - self.page.top;
        for (i, band) in bands.iter().enumerate() {
            if i > 0 {
                self.y += 16.;
            }
            let head = self.row_plan(headers, band, true);
            let h = head.height();
            self.fit((h + font * 3.).min(usable));
            self.start(TagGroup::new(Tag::Table));
            self.start_row(number, 0, band, false);
            self.row_draw(band, &head, true);
            for (row_index, cells) in rows.iter().enumerate() {
                let row = self.row_plan(cells, band, false);
                // Keep a row intact if it can fit below a repeated heading.
                // A cell taller than a page continues on subsequent lines.
                let need = if row.height() + h <= usable {
                    row.height()
                } else {
                    row.heights[0]
                };
                let prev = self.pages.len();
                self.fit(need);
                if self.pages.len() != prev && h + need <= usable {
                    let repeat = self.next_id();
                    self.start_row(repeat, 0, band, true);
                    self.row_draw(band, &head, true);
                }
                self.start_row(number, row_index + 1, band, false);
                self.row_draw(band, &row, false);
            }
            self.close();
        }
    }

    pub(super) fn html_table(&mut self, table: &crate::html_table::HtmlTable, x: f32) {
        use crate::html_table::{RowSection, VAlign, to_ast_inlines};

        let cols = table.cols.max(1);
        let width = (self.page.right - x).max(60.);
        let font = 9.5 * self.page.scale;

        if let Some(caption) = &table.caption {
            let inlines = to_ast_inlines(caption);
            self.paragraph(
                &inlines,
                x,
                Style {
                    size: 9.5,
                    color: LIGHT,
                    ..Default::default()
                },
                false,
            );
        }

        // Estimate column widths across single-column and spanned cells.
        let mut wants = vec![font * 2.4 + 12.; cols];
        for cell in &table.cells {
            if cell.colspan == 1 && cell.col < cols {
                let style = Style {
                    face: usize::from(cell.header),
                    size: font,
                    ..Default::default()
                };
                let w = cell
                    .plain_text()
                    .lines()
                    .map(|l| {
                        l.chars()
                            .take(80)
                            .map(|c| self.glyph(c, style).1)
                            .sum::<f32>()
                    })
                    .fold(0.0f32, f32::max);
                wants[cell.col] = wants[cell.col].max(w.min(28. * font) + 14.);
            }
        }
        for cell in &table.cells {
            if cell.colspan > 1 && cell.col < cols {
                let end = (cell.col + cell.colspan).min(cols);
                let style = Style {
                    face: usize::from(cell.header),
                    size: font,
                    ..Default::default()
                };
                let w = cell
                    .plain_text()
                    .chars()
                    .take(80)
                    .map(|c| self.glyph(c, style).1)
                    .sum::<f32>()
                    + 14.;
                let cur: f32 = wants[cell.col..end].iter().sum();
                if w > cur {
                    let extra = (w - cur) / (end - cell.col).max(1) as f32;
                    for slot in &mut wants[cell.col..end] {
                        *slot += extra;
                    }
                }
            }
        }
        let base = (font * 2.2 + 8.).min(width / cols as f32);
        let extra = (width - base * cols as f32).max(0.);
        let weight: f32 = wants.iter().map(|w| (w - base).max(2.).sqrt()).sum();
        let total_want: f32 = wants.iter().sum();
        let mut col_x = Vec::with_capacity(cols + 1);
        let mut left = x;
        col_x.push(left);
        for (i, &w) in wants.iter().enumerate() {
            let cw = if i + 1 == cols {
                x + width - left
            } else if total_want <= width {
                w + (width - total_want) / cols as f32
            } else {
                base + extra * (w - base).max(2.).sqrt() / weight.max(1.)
            };
            left += cw;
            col_x.push(left);
        }

        // Lay out all cells and resolve row heights respecting `rowspan`.
        let mut planned: Vec<Vec<Line>> = Vec::with_capacity(table.cells.len());
        let mut row_heights = vec![font * 1.55 + 10.; table.rows];
        for cell in &table.cells {
            let cw = col_x[(cell.col + cell.colspan).min(cols)] - col_x[cell.col.min(cols)];
            let style = Style {
                size: font,
                face: usize::from(cell.header),
                header_cell: cell.header,
                ..Default::default()
            };
            let mut lines = Lines::new((cw - 12.).max(8.), style.size);
            let inlines = to_ast_inlines(&cell.runs);
            self.inlines(&mut lines, &inlines, style);
            let h: f32 = lines.lines.iter().map(Line::height).sum::<f32>() + 10.;
            if cell.rowspan == 1 && cell.row < table.rows {
                row_heights[cell.row] = row_heights[cell.row].max(h);
            }
            planned.push(lines.lines);
        }
        for (cell, lines) in table.cells.iter().zip(&planned) {
            if cell.rowspan <= 1 {
                continue;
            }
            let r0 = cell.row.min(table.rows);
            let r1 = (cell.row + cell.rowspan).min(table.rows);
            let cur: f32 = row_heights[r0..r1].iter().sum();
            let need: f32 = lines.iter().map(Line::height).sum::<f32>() + 10.;
            if need > cur {
                let extra = (need - cur) / (r1 - r0).max(1) as f32;
                for h in &mut row_heights[r0..r1] {
                    *h += extra;
                }
            }
        }

        // Partition rows into atomic vertical bands so no `rowspan` splits across a page break.
        let mut bands = Vec::new();
        let mut start = 0;
        while start < table.rows {
            let mut end = start + 1;
            let mut i = start;
            while i < end {
                for cell in &table.cells {
                    if cell.row == i {
                        end = end.max((cell.row + cell.rowspan).min(table.rows));
                    }
                }
                i += 1;
            }
            bands.push(start..end);
            start = end;
        }

        let usable = self.page.bottom - self.page.top;
        self.start(TagGroup::new(Tag::Table));
        for band in bands {
            let band_h: f32 = row_heights[band.clone()].iter().sum();
            if band_h <= usable {
                self.fit(band_h);
            } else {
                self.fit(row_heights[band.start].min(usable));
            }
            let band_top = self.y;
            let mut row_y = Vec::with_capacity(band.len() + 1);
            let mut cy = band_top;
            for r in band.clone() {
                row_y.push(cy);
                cy += row_heights[r];
            }
            row_y.push(cy);

            for (cell, lines) in table.cells.iter().zip(&planned) {
                if !band.contains(&cell.row) {
                    continue;
                }
                let r0 = cell.row - band.start;
                let r1 = (cell.row + cell.rowspan).min(band.end) - band.start;
                let cx0 = col_x[cell.col.min(cols)];
                let cx1 = col_x[(cell.col + cell.colspan).min(cols)];
                let cy0 = row_y[r0];
                let cy1 = row_y[r1];
                let cw = cx1 - cx0;
                let ch = cy1 - cy0;

                let is_foot = table
                    .row_sections
                    .get(cell.row)
                    .is_some_and(|s| *s == RowSection::Foot);
                if cell.header || is_foot {
                    self.draw(Draw::Rect(cx0, cy0, cw, ch, SOFT));
                }
                self.draw(Draw::Rect(cx0, cy0, cw, 0.5, LINE));
                self.draw(Draw::Rect(cx0, cy1, cw, 0.5, LINE));
                self.draw(Draw::Rect(cx0, cy0, 0.5, ch, LINE));
                self.draw(Draw::Rect(cx1, cy0, 0.5, ch, LINE));

                let text_h: f32 = lines.iter().map(Line::height).sum();
                let top_pad = match cell.valign {
                    VAlign::Top => 5.,
                    VAlign::Middle => ((ch - text_h) * 0.5).max(5.),
                    VAlign::Bottom => (ch - text_h - 5.).max(5.),
                };
                let mut ly = cy0 + top_pad;
                for line in lines {
                    let space = (cw - 12. - line.width).max(0.);
                    let dx = match cell.effective_align() {
                        Align::Center => space * 0.5,
                        Align::Right => space,
                        _ => 0.,
                    };
                    self.place(line, cx0 + 6. + dx, ly);
                    ly += line.height();
                }
            }
            // Outer band frame so uneven rows close cleanly.
            self.draw(Draw::Rect(x, band_top, width, 0.5, LINE));
            self.draw(Draw::Rect(x, cy, width, 0.5, LINE));
            self.draw(Draw::Rect(x, band_top, 0.5, cy - band_top, LINE));
            self.draw(Draw::Rect(x + width, band_top, 0.5, cy - band_top, LINE));
            self.y = cy;
        }
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_source_column_allocated_once_except_for_key() {
        for n in [1, 2, 5, 7, 11, 21, 46, 103, 1024] {
            for width in [90., 220., 492., 789., 1150.] {
                let wants = (0..n)
                    .map(|i| if i % 4 == 0 { 280. } else { 65. })
                    .collect::<Vec<_>>();
                let bands = groups(&wants, 46., width, 11., &[]);
                let mut first = 0;
                for b in bands {
                    assert_eq!(b.first, first);
                    assert_eq!(b.columns[0].index, 0);
                    let mut right = 46.;
                    for c in b.columns {
                        assert!((c.x - right).abs() < 0.001);
                        assert!(c.width >= 30.);
                        if c.index != 0 || first == 0 {
                            assert_eq!(c.index, first);
                            first += 1;
                        }
                        right += c.width;
                    }
                    assert!((right - 46. - width).abs() < 0.002);
                }
                assert_eq!(first, n);
            }
        }
    }
}
