//! Reassemble native tagged paragraphs, logical code lines and cells. Only
//! validated metadata controls grouping: text always comes from page content.
use super::{Role, Row};
use lopdf::{Dictionary, Document, Object};
use std::{fmt::Write as _, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Paragraph {
        line: u32,
        level: u8,
        quote: bool,
        anchor: String,
    },
    Code {
        line: u32,
        language: String,
    },
    Label {
        depth: u8,
        note: bool,
    },
    Cell {
        row: u32,
        column: usize,
        first: usize,
        total: usize,
        align: String,
        line: u32,
    },
    Repeated,
    Contents,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    id: u32,
    kind: Kind,
}

pub(super) fn place(doc: &Document, roles: &[Object], props: &Dictionary) -> Option<Arc<Place>> {
    let index = usize::try_from(props.get(b"MCID").ok()?.as_i64().ok()?).ok()?;
    let leaf = doc.dereference(roles.get(index)?).ok()?.1.as_dict().ok()?;
    let parent = doc
        .dereference(leaf.get(b"P").ok()?)
        .ok()?
        .1
        .as_dict()
        .ok()?;
    let raw = parent.get(b"ID").ok()?.as_str().ok()?;
    if raw.len() > 128 {
        return None;
    }
    let mut fields = std::str::from_utf8(raw)
        .ok()?
        .strip_prefix("Urb1:")?
        .split(':');
    let id = fields.next()?.parse().ok()?;
    let key = fields.next()?;
    let kind = match key {
        "p" => {
            let line = fields.next()?.parse().ok()?;
            let level = fields.next()?.parse::<u8>().ok()?.min(6);
            let quote = fields.next()? == "1";
            let anchor = fields
                .next()
                .filter(|s| {
                    s.chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
                })
                .unwrap_or_default()
                .to_owned();
            Kind::Paragraph {
                line,
                level,
                quote,
                anchor,
            }
        }
        "k" => {
            let line = fields.next()?.parse().ok()?;
            let lang = fields.next()?;
            if !lang
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '+' | '#' | '.'))
            {
                return None;
            }
            Kind::Code {
                line,
                language: lang.into(),
            }
        }
        "n" | "l" => Kind::Label {
            depth: fields.next()?.parse::<u8>().ok()?.min(32),
            note: key == "n",
        },
        "t" | "b" => {
            let row = fields.next()?.parse().ok()?;
            let column: usize = fields.next()?.parse().ok()?;
            let (total, first) = if key == "b" {
                (
                    Some(fields.next()?.parse::<usize>().ok()?),
                    fields.next()?.parse::<usize>().ok()?,
                )
            } else {
                (None, 0)
            };
            let align = fields.next()?;
            let total = total.unwrap_or(align.len());
            if align.len() > 28
                || total > 1024
                || first.checked_add(align.len())? > total
                || column < first
                || column >= first + align.len()
                || !align.bytes().all(|b| b"dlrc".contains(&b))
            {
                return None;
            }
            Kind::Cell {
                row,
                column,
                first,
                total,
                align: align.into(),
                line: fields.next().and_then(|s| s.parse().ok()).unwrap_or(0),
            }
        }
        "x" => Kind::Repeated,
        "o" => Kind::Contents,
        _ => return None,
    };
    Some(Arc::new(Place { id, kind }))
}
impl Place {
    pub(super) fn list_id(&self) -> Option<u32> {
        matches!(self.kind, Kind::Label { note: false, .. }).then_some(self.id)
    }
    pub(super) fn code(&self) -> bool {
        matches!(self.kind, Kind::Code { .. })
    }
}

/// Finish page-local extraction and OCR before joining text across adjacent
/// pages. Otherwise a style spanning a page boundary produces "**a****b**".
pub(super) fn join_pages(rows: &mut Vec<Row>) {
    rows.dedup_by(|next, previous| {
        if next.page != previous.page + 1
            || next.block
            || previous.block
            || next.place != previous.place
            || !matches!(
                next.place.as_deref().map(|p| &p.kind),
                Some(Kind::Paragraph { .. } | Kind::Cell { .. })
            )
        {
            return false;
        }
        for (role, text) in next.spans.drain(..) {
            previous.append(role, &text);
        }
        previous.page = next.page;
        true
    });
}

type Rows = std::iter::Peekable<std::vec::IntoIter<Row>>;
fn table(rows: &mut Rows, id: u32, total: usize) -> String {
    fn emit(out: &mut String, cells: &mut [String], align: &str) {
        let first = out.is_empty();
        out.push('|');
        for cell in cells {
            let _ = write!(
                out,
                " {} |",
                cell.trim().replace('|', r"\|").replace('\n', "<br>")
            );
            cell.clear();
        }
        out.push('\n');
        if first {
            out.push('|');
            for c in align.bytes() {
                out.push_str(match c {
                    b'l' => " :--- |",
                    b'c' => " :---: |",
                    b'r' => " ---: |",
                    _ => " --- |",
                });
            }
            out.push('\n');
        }
    }
    let mut text = String::new();
    let mut current = 0;
    let mut cells = vec![String::new(); total];
    let mut lines = vec![0u32; total];
    let mut align = vec![b'd'; total];
    let mut parts = vec![];
    while let Some(row) = rows.peek()
        && let Some(p) = row.place.as_ref()
        && p.id == id
        && let Kind::Cell {
            row: index,
            column,
            first,
            total: cols,
            align: spec,
            line,
        } = &p.kind
        && *cols == total
    {
        align[*first..*first + spec.len()].copy_from_slice(spec.as_bytes());
        parts.push((*index, *column, *line, rows.next().unwrap()));
    }
    // Horizontal groups may have been painted on different pages.
    // Stable ordering preserves all wrapped runs from the same source row.
    parts.sort_by_key(|part| part.0);
    let align = std::str::from_utf8(&align).unwrap();
    for (index, column, line, row) in parts {
        if index != current {
            emit(&mut text, &mut cells, align);
            current = index;
            lines.fill(0);
        }
        cells[column].extend(std::iter::repeat_n(
            '\n',
            line.saturating_sub(lines[column]).min(128) as usize,
        ));
        lines[column] = line;
        cells[column].push_str(&row.render());
    }
    emit(&mut text, &mut cells, align);
    text
}

fn code(rows: &mut Rows, id: u32, language: &str) -> String {
    let mut text = String::new();
    let mut last = 0;
    while let Some(row) = rows.peek()
        && let Some(p) = row.place.as_ref()
        && p.id == id
        && let Kind::Code { line, .. } = p.kind
    {
        text.extend(std::iter::repeat_n(
            '\n',
            line.saturating_sub(last).min(128) as usize,
        ));
        last = line;
        text.push_str(&row.render());
        rows.next();
    }
    let ticks = text
        .lines()
        .map(|s| s.trim_start().bytes().take_while(|&c| c == b'`').count() + 1)
        .max()
        .unwrap_or(3)
        .max(3);
    let fence = "`".repeat(ticks);
    format!("{fence}{language}\n{text}\n{fence}")
}

fn paragraph(rows: &mut Rows, id: u32, level: u8, quote: bool) -> String {
    let mut out = String::new();
    if quote {
        out.push_str("> ");
    }
    if level != 0 {
        out.push_str(&"#".repeat(level as usize));
        out.push(' ');
    }
    let mut last = 0;
    while let Some(row) = rows.peek()
        && let Some(p) = row.place.as_ref()
        && p.id == id
        && let Kind::Paragraph { line, .. } = p.kind
    {
        if line != last {
            out.push_str(if quote { "  \n> " } else { "  \n" });
        }
        last = line;
        out.push_str(&row.render());
        rows.next();
    }
    out
}

/// Convert logical blocks into atomic Markdown blocks for the common writer.
/// The subset of a mixed document without our IDs keeps the geometric path.
pub(super) fn assemble(mut rows: Vec<Row>) -> Vec<Row> {
    if rows.iter().all(|r| r.place.is_none()) {
        return rows;
    }
    rows.retain(|row| !matches!(row.place.as_deref().map(|p| &p.kind), Some(Kind::Repeated)));
    let mut rows = rows.into_iter().peekable();
    let mut output = Vec::<Row>::new();
    let mut list = false;
    while let Some(first) = rows.peek() {
        let Some(place) = first.place.clone() else {
            output.push(rows.next().unwrap());
            list = false;
            continue;
        };
        let page = first.page;
        let mut item = false;
        let text = match &place.kind {
            Kind::Contents => {
                while rows
                    .peek()
                    .and_then(|r| r.place.as_ref())
                    .is_some_and(|p| p.id == place.id && p.kind == Kind::Contents)
                {
                    rows.next();
                }
                crate::syntax::TOC.to_owned()
            }
            Kind::Repeated => {
                rows.next();
                continue;
            }
            Kind::Code { language, .. } => code(&mut rows, place.id, language),
            Kind::Cell { total, .. } => table(&mut rows, place.id, *total),
            Kind::Paragraph {
                level,
                quote,
                anchor,
                ..
            } => {
                let mut md = paragraph(&mut rows, place.id, *level, *quote);
                if *level > 0 && !anchor.is_empty() {
                    let _ = write!(md, " {{#{anchor}}}");
                }
                md
            }
            Kind::Label { depth, note } => {
                let label = rows.next().unwrap().render();
                let marker = label.trim();
                let mut prefix = if *note {
                    format!("[^{}]: ", marker.trim_matches(['[', ']']))
                } else {
                    item = true;
                    let leader = match marker {
                        "•" | "◦" | "▪" | "●" => "-",
                        "[x]" => "- [x]",
                        "[ ]" => "- [ ]",
                        _ => marker,
                    };
                    format!(
                        "{}{leader} ",
                        "    ".repeat(depth.saturating_sub(1) as usize)
                    )
                };
                if let Some(next) = rows.peek().and_then(|r| r.place.clone())
                    && let Kind::Paragraph { level, quote, .. } = next.kind
                {
                    prefix.push_str(paragraph(&mut rows, next.id, level, quote).trim());
                }
                prefix
            }
        };
        if item
            && list
            && let Some(previous) = output.last_mut()
        {
            previous.append(Role::Plain, "\n");
            previous.append(Role::Plain, &text);
            continue;
        }
        list = item;
        output.push(Row {
            page,
            block: true,
            place: Some(place),
            spans: vec![(Role::Plain, text)],
            ..Default::default()
        });
    }
    output
}
