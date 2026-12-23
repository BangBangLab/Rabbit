//! Native egui layout for HTML `<table>...</table>` blocks with merged cells
//! (`colspan`/`rowspan`), rich inline runs, alignment, and per-cell source click targets.
use super::*;
use md2star_rs::ast::Align as TableAlign;
use rabbit_markdown::html_table::{self, CellRun, HtmlTable, RowSection, VAlign};

struct FormulaEmbed {
    char_index: usize,
    tex: Texture,
    size: Vec2,
    offset: usize,
    key: ArtKey,
}

struct LaidOutRuns {
    galley: Arc<Galley>,
    embeds: Vec<FormulaEmbed>,
    base_size: f32,
}

impl Engine<'_> {
    pub(super) fn html_table_block(&mut self, row: &mut Row, b: &syntax::Block) {
        self.render_html_table(row, b, true);
        row.next = b.next;
        row.last = b.next == self.edit.buf.len()
            && self.edit.buf.byte(b.next.saturating_sub(1)) != Some(b'\n');
        row.end = if row.last {
            b.next
        } else {
            b.next.saturating_sub(1)
        };
    }

    pub(super) fn html_table_preview(&mut self, row: &mut Row, b: &syntax::Block) {
        self.render_html_table(row, b, true);
    }

    fn render_html_table(&mut self, row: &mut Row, b: &syntax::Block, editable: bool) {
        let z = self.zoom;
        let t = self.theme;
        let start = row.height;
        let source = self.edit.buf.text(b.body.clone());
        let table = match html_table::parse(&source) {
            Ok(table) => table,
            Err(err) => {
                let h = 42. * z;
                row.height += h;
                row.background(bounds(0., start + 2., self.width, h - 4.), 6, t.code_bg);
                row.paint.push(Paint::Icon(
                    pos2(18. * z, start + h * 0.5),
                    ph::WARNING_CIRCLE,
                    17. * z,
                    t.error,
                ));
                let text = crate::app::i18n::error_chain(err);
                row.paint.push(Paint::Short(
                    pos2(35. * z, start + h * 0.5),
                    text.clone(),
                    font(13. * z),
                    t.error,
                    (self.width - 48. * z).max(12.),
                ));
                if editable {
                    row.target(
                        bounds(0., start, self.width, h),
                        Action::Edit(b.start),
                        text,
                    );
                }
                return;
            }
        };

        let mut y = start + 6. * z;
        if let Some(caption) = &table.caption {
            let cap_w = (self.width - 12. * z).max(24.);
            let laid =
                self.layout_runs(caption, false, TableAlign::Center, cap_w, 13.5 * z, t.minor);
            let cx = self.width * 0.5;
            let ch = laid.galley.size().y;
            row.paint
                .push(Paint::Galley(pos2(cx, y), laid.galley.clone(), t.minor));
            for embed in laid.embeds {
                let caret = laid
                    .galley
                    .pos_from_cursor(CCursor {
                        index: CharIndex(embed.char_index),
                        prefer_next_row: true,
                    })
                    .translate(vec2(cx, y));
                let base =
                    (embed.tex.baseline * embed.size.y / embed.tex.size.y).clamp(0., embed.size.y);
                let iy = (caret.center().y + laid.base_size * 0.33 - base).clamp(
                    caret.top(),
                    (caret.bottom() - embed.size.y).max(caret.top()),
                );
                let ix = (caret.left() + 1.5)
                    .clamp(6. * z, (self.width - 6. * z - embed.size.x).max(6. * z));
                let r = Rect::from_min_size(pos2(ix, iy), embed.size);
                row.paint.push(Paint::Image(r, embed.tex));
                if editable {
                    let target_byte = b.start + embed.offset.min(source.len());
                    row.target(
                        r.expand(3.),
                        Action::Media(target_byte, Arc::new(embed.key)),
                        tr!("点击编辑源码，Ctrl + 点击放大查看"),
                    );
                }
            }
            if editable {
                let target_byte = b.start + table.caption_offset.unwrap_or(0).min(source.len());
                row.target(
                    bounds(0., y, self.width, ch + 4. * z),
                    Action::Edit(target_byte),
                    tr!("点击编辑 HTML 表格源码"),
                );
            }
            y += ch + 6. * z;
        }

        let col_x = column_positions(&table, self.width, z, self.media, t.dark);
        let pad_v = 7. * z;
        let mut laid_cells = Vec::with_capacity(table.cells.len());
        let mut row_heights = vec![34. * z; table.rows];

        for cell in &table.cells {
            let left = col_x[cell.col];
            let right = col_x[(cell.col + cell.colspan).min(table.cols)];
            let cw = (right - left).max(16.);
            let pad_h = (10. * z).min(cw * 0.25);
            let wrap_w = (cw - 2. * pad_h).max(12.);
            let color = if cell.header { t.ink } else { t.text };
            let laid = self.layout_runs(
                &cell.runs,
                cell.header,
                cell.effective_align(),
                wrap_w,
                14.5 * z,
                color,
            );
            let needed = laid.galley.size().y + 2. * pad_v;
            if cell.rowspan == 1 {
                row_heights[cell.row] = row_heights[cell.row].max(needed);
            }
            laid_cells.push((laid, pad_h, color));
        }

        // Distribute excess height of multi-row cells evenly across their spanned rows.
        for (cell, (laid, _, _)) in table.cells.iter().zip(&laid_cells) {
            if cell.rowspan <= 1 {
                continue;
            }
            let end_r = (cell.row + cell.rowspan).min(table.rows);
            let current: f32 = row_heights[cell.row..end_r].iter().sum();
            let needed = laid.galley.size().y + 2. * pad_v;
            if needed > current {
                let extra = (needed - current) / (end_r - cell.row).max(1) as f32;
                for h in &mut row_heights[cell.row..end_r] {
                    *h += extra;
                }
            }
        }

        let mut row_y = Vec::with_capacity(table.rows + 1);
        let table_top = y;
        let mut cur_y = table_top;
        for &h in &row_heights {
            row_y.push(cur_y);
            cur_y += h;
        }
        row_y.push(cur_y);

        // Background base for the whole table (covers any missing slots cleanly).
        let table_rect = Rect::from_min_max(pos2(0., table_top), pos2(self.width, cur_y));
        row.paint.push(Paint::Fill(table_rect, 0, t.paper));

        // Paint each cell: fill, text, embedded formulas, exact cell border, click targets.
        for (cell, (laid, pad_h, color)) in table.cells.iter().zip(laid_cells) {
            let r0 = cell.row.min(table.rows);
            let r1 = (cell.row + cell.rowspan).min(table.rows);
            let c0 = cell.col.min(table.cols);
            let c1 = (cell.col + cell.colspan).min(table.cols);
            let rect = Rect::from_min_max(pos2(col_x[c0], row_y[r0]), pos2(col_x[c1], row_y[r1]));

            let is_foot = table
                .row_sections
                .get(cell.row)
                .is_some_and(|s| *s == RowSection::Foot);
            if cell.header || is_foot {
                row.paint.push(Paint::Fill(rect, 0, t.code_bg));
            }
            row.paint.push(Paint::Border(rect, 0, t.border));

            let content_w = (rect.width() - 2. * pad_h).max(0.);
            let content_h = (rect.height() - 2. * pad_v).max(0.);
            let gsize = laid.galley.size();
            let gx = match cell.effective_align() {
                TableAlign::Center => rect.left() + pad_h + content_w * 0.5,
                TableAlign::Right => rect.right() - pad_h,
                _ => rect.left() + pad_h,
            };
            let dy = match cell.valign {
                VAlign::Top => 0.,
                VAlign::Middle => ((content_h - gsize.y) * 0.5).max(0.),
                VAlign::Bottom => (content_h - gsize.y).max(0.),
            };
            let gy = rect.top() + pad_v + dy;
            row.paint
                .push(Paint::Galley(pos2(gx, gy), laid.galley.clone(), color));

            let min_x = rect.left() + pad_h;
            let max_x = (rect.right() - pad_h).max(min_x);
            for embed in laid.embeds {
                let caret = laid
                    .galley
                    .pos_from_cursor(CCursor {
                        index: CharIndex(embed.char_index),
                        prefer_next_row: true,
                    })
                    .translate(vec2(gx, gy));
                let base =
                    (embed.tex.baseline * embed.size.y / embed.tex.size.y).clamp(0., embed.size.y);
                let iy = (caret.center().y + laid.base_size * 0.33 - base).clamp(
                    caret.top(),
                    (caret.bottom() - embed.size.y).max(caret.top()),
                );
                let ix = (caret.left() + 1.5).clamp(min_x, (max_x - embed.size.x).max(min_x));
                let r = Rect::from_min_size(pos2(ix, iy), embed.size);
                row.paint.push(Paint::Image(r, embed.tex));
                if editable {
                    let target_byte = b.start + embed.offset.min(source.len());
                    row.target(
                        r.expand(3.),
                        Action::Media(target_byte, Arc::new(embed.key)),
                        tr!("点击编辑源码，Ctrl + 点击放大查看"),
                    );
                }
            }

            if editable {
                let target_byte = b.start + cell.content_offset.min(source.len());
                row.target(
                    rect,
                    Action::Edit(target_byte),
                    tr!("点击编辑 HTML 表格源码"),
                );
            }
        }

        // Outer border ensures neat outline even when source rows have uneven cell counts.
        row.paint.push(Paint::Border(table_rect, 0, t.border));
        row.height = cur_y + 8. * z;
    }

    fn layout_runs(
        &mut self,
        runs: &[CellRun],
        header: bool,
        align: TableAlign,
        max_width: f32,
        base_size: f32,
        base_color: Color32,
    ) -> LaidOutRuns {
        let t = self.theme;
        let z = self.zoom;
        let mut job = LayoutJob::default();
        job.wrap.max_width = max_width;
        job.halign = match align {
            TableAlign::Center => Align::Center,
            TableAlign::Right => Align::Max,
            _ => Align::Min,
        };
        let line_height = Some(base_size * 1.52);
        let mut char_count = 0usize;
        let mut embeds = Vec::new();
        let mut placeholder_advance = None;

        for run in runs {
            match run {
                CellRun::Break => {
                    job.append(
                        "\n",
                        0.,
                        TextFormat {
                            font_id: font(base_size),
                            color: base_color,
                            line_height,
                            ..Default::default()
                        },
                    );
                    char_count += 1;
                }
                CellRun::Math {
                    tex,
                    display,
                    offset,
                } => {
                    let key = ArtKey::Math(tex.clone(), *display, t.dark);
                    if let Status::Ready(texture) = self.media.get(key.clone()) {
                        let placeholder_font = font(12. * z);
                        let advance = *placeholder_advance.get_or_insert_with(|| {
                            (self
                                .p
                                .layout_no_wrap("i".repeat(16), placeholder_font.clone(), t.text)
                                .size()
                                .x
                                / 16.)
                                .max(1.)
                        });
                        let max_count =
                            (((max_width - 0.5) / advance).floor().max(1.) as usize).min(1500);
                        let max_w = (max_count as f32 * advance - 3.)
                            .max(1.)
                            .min((max_width - 3.).max(1.));
                        let size = texture.fit(base_size / 16.5, vec2(max_w, 130. * z));
                        let count = (((size.x + 3.) / advance).ceil() as usize).clamp(1, max_count);
                        if !job.text.is_empty()
                            && !job.text.ends_with(|c: char| {
                                c == '\n'
                                    || (c.is_whitespace()
                                        && !matches!(c, '\u{00a0}' | '\u{2007}' | '\u{202f}'))
                            })
                        {
                            job.append(
                                "\u{2009}",
                                0.,
                                TextFormat {
                                    font_id: placeholder_font.clone(),
                                    color: Color32::TRANSPARENT,
                                    line_height,
                                    ..Default::default()
                                },
                            );
                            char_count += 1;
                        }
                        let embed_idx = char_count;
                        // Use a non-whitespace transparent glyph so epaint's center/right
                        // halign never trims leading or trailing formula placeholders.
                        job.append(
                            &"i".repeat(count),
                            0.,
                            TextFormat {
                                font_id: placeholder_font,
                                color: Color32::TRANSPARENT,
                                line_height: Some((size.y + 6. * z).max(base_size * 1.52)),
                                ..Default::default()
                            },
                        );
                        char_count += count;
                        embeds.push(FormulaEmbed {
                            char_index: embed_idx,
                            tex: texture,
                            size,
                            offset: *offset,
                            key,
                        });
                    } else {
                        let delim = if *display { "$$" } else { "$" };
                        let delim_fmt = TextFormat {
                            font_id: font(base_size),
                            color: t.muted,
                            line_height,
                            valign: Align::Center,
                            ..Default::default()
                        };
                        let code_fmt = TextFormat {
                            font_id: mono(base_size * 0.94),
                            color: t.code,
                            line_height,
                            valign: Align::Center,
                            background: t.code_bg,
                            background_corner_radius: 4.into(),
                            background_margin: Margin::symmetric(2, 0),
                            ..Default::default()
                        };
                        job.append(delim, 0., delim_fmt.clone());
                        job.append(tex, 0., code_fmt);
                        job.append(delim, 0., delim_fmt);
                        char_count += delim.chars().count() * 2 + tex.chars().count();
                    }
                }
                CellRun::Text { text, style, link } => {
                    let is_bold = header || style.bold;
                    let mut size = base_size;
                    if style.sup || style.sub {
                        size *= 0.74;
                    }
                    let font_id = if style.code {
                        mono(size * 0.94)
                    } else if is_bold {
                        bold(size)
                    } else {
                        font(size)
                    };
                    let mut color = base_color;
                    if style.code {
                        color = t.code;
                    } else if link.is_some() {
                        color = t.accent;
                    }
                    let mut fmt = TextFormat {
                        font_id,
                        color,
                        italics: style.italic,
                        line_height,
                        valign: if style.sup {
                            Align::Min
                        } else if style.sub {
                            Align::Max
                        } else {
                            Align::Center
                        },
                        ..Default::default()
                    };
                    if style.underline {
                        fmt.underline = Stroke::new(1., color);
                    } else if link.is_some() {
                        fmt.underline = Stroke::new(0.65, t.marker);
                    }
                    if style.strike {
                        fmt.strikethrough = Stroke::new(1., color);
                    }
                    if style.highlight {
                        fmt.background = if t.dark { rgb(0x615928) } else { rgb(0xffefac) };
                    } else if style.code {
                        fmt.background = t.code_bg;
                        fmt.background_corner_radius = 4.into();
                        fmt.background_margin = Margin::symmetric(2, 0);
                    }
                    job.append(text, 0., fmt);
                    char_count += text.chars().count();
                }
            }
        }
        if job.sections.is_empty() {
            job.append(
                "",
                0.,
                TextFormat {
                    font_id: if header {
                        bold(base_size)
                    } else {
                        font(base_size)
                    },
                    color: base_color,
                    line_height,
                    ..Default::default()
                },
            );
        }
        LaidOutRuns {
            galley: self.p.layout_job(job),
            embeds,
            base_size,
        }
    }
}

fn estimate_runs_width(runs: &[CellRun], z: f32, media: &ArtCache, dark: bool) -> f32 {
    let mut best = 0.0f32;
    let mut current = 0.0f32;
    for run in runs {
        match run {
            CellRun::Break => {
                best = best.max(current);
                current = 0.0;
            }
            CellRun::Math { tex, display, .. } => {
                let key = ArtKey::Math(tex.clone(), *display, dark);
                let w = if let Some(texture) = media.peek(&key) {
                    (texture.size.x * (14.5 * z / 16.5) + 6. * z).min(300. * z)
                } else {
                    let units = (tex.chars().take(40).count() as f32 * 0.72).clamp(4.0, 28.0);
                    units * 8.2 * z
                };
                current += w;
            }
            CellRun::Text { text, .. } => {
                for (i, line) in text.split('\n').enumerate() {
                    if i > 0 {
                        best = best.max(current);
                        current = 0.0;
                    }
                    let mut units = 0.0f32;
                    for c in line.chars().take(64) {
                        units += match c {
                            'i' | 'l' | '1' | ' ' | '*' | '`' | '(' | ')' | '.' | ',' => 0.52,
                            _ if c.is_ascii() => 1.0,
                            _ => 1.83,
                        };
                    }
                    current += units * 8.2 * z;
                }
            }
        }
    }
    best = best.max(current);
    (best.min(36. * 8.2 * z) + 24. * z).max(44. * z)
}

fn column_positions(
    table: &HtmlTable,
    total_width: f32,
    z: f32,
    media: &ArtCache,
    dark: bool,
) -> Vec<f32> {
    let cols = table.cols.max(1);
    let mut wants = vec![44. * z; cols];
    for cell in &table.cells {
        if cell.colspan == 1 && cell.col < cols {
            wants[cell.col] = wants[cell.col].max(estimate_runs_width(&cell.runs, z, media, dark));
        }
    }
    for cell in &table.cells {
        if cell.colspan > 1 && cell.col < cols {
            let end = (cell.col + cell.colspan).min(cols);
            let current: f32 = wants[cell.col..end].iter().sum();
            let desired = estimate_runs_width(&cell.runs, z, media, dark);
            if desired > current {
                let extra = (desired - current) / (end - cell.col).max(1) as f32;
                for w in &mut wants[cell.col..end] {
                    *w += extra;
                }
            }
        }
    }

    let base = (44. * z).min(total_width / cols as f32);
    let weights: f32 = wants.iter().map(|v| (v - base).max(0.)).sum();
    let slack = (total_width - cols as f32 * base).max(0.);
    let spread = (slack - weights).max(0.) / cols as f32;
    let compression = (slack / weights.max(1.)).min(1.);

    let mut positions = Vec::with_capacity(cols + 1);
    let mut left = 0.;
    positions.push(0.);
    for (i, want) in wants.into_iter().enumerate() {
        let right = if i + 1 == cols {
            total_width
        } else {
            left + base + spread + (want - base).max(0.) * compression
        };
        positions.push(right);
        left = right;
    }
    positions
}
