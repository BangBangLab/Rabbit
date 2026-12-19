//! Structural edits share the same undo snapshot as typing. Row operations
//! only read the header, delimiter and the current row, even in long tables.
use super::{Editor, Line, syntax};
use crate::syntax::BlockKind;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    Default,
    Left,
    Center,
    Right,
}
impl Alignment {
    pub fn parse(raw: &str) -> Self {
        match (raw.starts_with(':'), raw.ends_with(':')) {
            (true, true) => Self::Center,
            (true, false) => Self::Left,
            (false, true) => Self::Right,
            _ => Self::Default,
        }
    }
    fn delimiter(self) -> &'static str {
        match self {
            Self::Default => "---",
            Self::Left => ":---",
            Self::Center => ":---:",
            Self::Right => "---:",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAction {
    Above,
    Below,
    DeleteRow,
    Left,
    Right,
    DeleteColumn,
    Align(Alignment),
}
type Outcome = Result<(), &'static str>;

struct Position {
    block: Range<usize>,
    header: Line,
    separator: Line,
    row: Line,
    column: usize,
    columns: usize,
}

fn nearest(ranges: &[Range<usize>], index: usize) -> usize {
    ranges
        .iter()
        .enumerate()
        .min_by_key(|(_, r)| r.start.saturating_sub(index) + index.saturating_sub(r.end))
        .map_or(0, |(i, _)| i)
}

impl Editor {
    pub fn in_table(&self) -> bool {
        self.syntax
            .block(self.sel.head)
            .or_else(|| {
                self.syntax
                    .block(self.sel.head.saturating_sub(1))
                    .filter(|b| {
                        b.next == self.buf.len() && self.buf.byte(b.next - 1) != Some(b'\n')
                    })
            })
            .is_some_and(|b| matches!(b.kind, BlockKind::Table))
    }
    fn table_position(&self) -> Option<Position> {
        let row = self.current();
        let block = self.syntax.block(row.start)?;
        if !matches!(block.kind, BlockKind::Table) {
            return None;
        }
        let header = self.buf.line_from(block.start);
        let separator = self.buf.line_from(header.next);
        let cells = syntax::cells(&row.text);
        let columns = cells.len().max(syntax::cells(&header.text).len());
        if columns == 0 || columns > 256 || row.soft || header.soft {
            return None;
        }
        let column = nearest(&cells, self.sel.head - row.start);
        Some(Position {
            block: block.start..block.next,
            header,
            separator,
            row,
            column,
            columns,
        })
    }
    pub fn table_next(&mut self, back: bool) -> bool {
        let Some(p) = self.table_position() else {
            return false;
        };
        let ranges = syntax::cells(&p.row.text);
        let at = if back {
            p.column.checked_sub(1)
        } else {
            Some(p.column + 1)
        };
        if p.row.start != p.separator.start
            && let Some(r) = at.and_then(|i| ranges.get(i))
        {
            self.select(p.row.start + r.start, p.row.start + r.end);
            return true;
        }
        let other = if back {
            if p.row.start == p.header.start {
                return true;
            }
            if p.row.start <= p.separator.next {
                Some(p.header.clone())
            } else {
                self.buf.previous_line(p.row.start)
            }
        } else {
            let next = p.row.next.max(p.separator.next);
            (next < p.block.end).then(|| self.buf.line_from(next))
        };
        if let Some(line) = other {
            let cells = syntax::cells(&line.text);
            if let Some(r) = if back { cells.last() } else { cells.first() } {
                self.select(line.start + r.start, line.start + r.end);
            }
        } else if !back {
            let mut p = p;
            p.column = 0;
            self.add_table_row(&p, false);
        }
        true
    }

    fn add_table_row(&mut self, p: &Position, above: bool) {
        let at = if p.row.start <= p.separator.start {
            p.separator.next
        } else if above {
            p.row.start
        } else {
            p.row.next
        };
        let needs_break = at > 0 && self.buf.byte(at - 1) != Some(b'\n');
        let mut text = if needs_break {
            self.newline.to_owned()
        } else {
            String::new()
        };
        let indent = syntax::lead(&p.header.text).indent;
        text.push_str(&p.header.text[..indent]);
        let start = at + text.len();
        text.push('|');
        text.push_str(&"  |".repeat(p.columns));
        if !needs_break {
            text.push_str(self.newline);
        }
        self.replace(at..at, &text);
        self.mov(start + 2 + 3 * p.column, false);
    }
    pub fn table_action(&mut self, action: TableAction) -> Outcome {
        use TableAction::*;
        let p = self.table_position().ok_or("请先点击表格中的单元格")?;
        match action {
            Above | Below => self.add_table_row(&p, action == Above),
            DeleteRow => {
                if p.row.start <= p.separator.start {
                    return Err("表头须保留，请选择数据行");
                }
                self.replace(p.row.start..p.row.next, "");
                let next = self.buf.line_from(p.row.start);
                let row = if p.row.start < p.block.end - p.row.next.saturating_sub(p.row.start) {
                    next
                } else if p.row.start == p.separator.next {
                    p.header
                } else {
                    self.buf.previous_line(p.row.start).unwrap_or(p.header)
                };
                if let Some(cell) = syntax::cells(&row.text).get(p.column) {
                    self.mov(row.start + cell.start, false);
                }
            }
            Align(alignment) => {
                let cells = syntax::cells(&p.separator.text);
                let cell = cells.get(p.column).ok_or("请先在源码中补齐表格分隔行")?;
                let range = p.separator.start + cell.start..p.separator.start + cell.end;
                let delta = alignment.delimiter().len() as isize - range.len() as isize;
                let selection = self.sel;
                let shift = |v: usize| {
                    if v < range.start {
                        v
                    } else if v >= range.end {
                        v.saturating_add_signed(delta)
                    } else {
                        range.start
                    }
                };
                self.replace(range.clone(), alignment.delimiter());
                self.select(shift(selection.anchor), shift(selection.head));
            }
            Left | Right | DeleteColumn => {
                if p.block.len() > 8 * 1024 * 1024 {
                    return Err("超长表格请分段编辑列");
                }
                if action == DeleteColumn && p.columns <= 1 {
                    return Err("表格至少保留一列");
                }
                let add_at = p.column + usize::from(action == Right);
                let target = if action == DeleteColumn {
                    p.column.min(p.columns - 2)
                } else {
                    add_at
                };
                let mut offset = p.block.start;
                let mut output = String::new();
                let mut focus = None;
                while offset < p.block.end {
                    let line = self.buf.line_from(offset);
                    if line.soft || line.next > p.block.end || line.next <= offset {
                        return Err("行过长，无法安全改列，请先切换到源码");
                    }
                    let is_separator = offset == p.separator.start;
                    let mut cells = syntax::cells(&line.text)
                        .into_iter()
                        .map(|r| &line.text[r])
                        .collect::<Vec<_>>();
                    if cells.len() != p.columns {
                        return Err("每行的列数不一致，请先在源码中补齐");
                    }
                    if action == DeleteColumn {
                        cells.remove(p.column);
                    } else {
                        cells.insert(add_at, if is_separator { "---" } else { "" });
                    }
                    output.push_str(&line.text[..syntax::lead(&line.text).indent]);
                    output.push('|');
                    for (i, text) in cells.iter().enumerate() {
                        output.push(' ');
                        if offset == p.row.start && i == target {
                            let pos = p.block.start + output.len();
                            focus = Some(pos..pos + text.len());
                        }
                        output.push_str(text);
                        output.push_str(" |");
                    }
                    output.push_str(&self.buf.text(line.end..line.next));
                    offset = line.next;
                }
                self.replace(p.block, &output);
                if let Some(range) = focus {
                    self.select(range.start, range.end);
                }
            }
        }
        Ok(())
    }
}

/// Spreadsheet clipboard input is only promoted when columns are consistent.
/// Ordinary prose and single-line code keep their tabs.
pub fn spreadsheet(text: &str) -> Option<String> {
    if !text.contains('\t') || !text.contains('\n') || text.len() > 4 * 1024 * 1024 {
        return None;
    }
    let rows = clipboard_rows(text)?;
    if rows.len() < 2 || rows[0].len() < 2 {
        return None;
    }
    let columns = rows[0].len();
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str("| ");
        out.push_str(&row.join(" | "));
        out.push_str(" |");
        if i == 0 {
            out.push_str("\n|");
            out.push_str(&" --- |".repeat(columns));
        }
    }
    Some(out)
}
/// Excel and Calc quote cells containing tabs or physical newlines. Treat
/// imported cells as text so literal asterisks and brackets stay literal.
fn clipboard_rows(text: &str) -> Option<Vec<Vec<String>>> {
    if text.len() > 4 * 1024 * 1024 || text.contains('\0') {
        return None;
    }
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b'\t')
        .has_headers(false)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    let mut cells = 0;
    for record in reader.records() {
        let record = record.ok()?;
        cells += record.len();
        if record.is_empty() || record.len() > 256 || cells > 250_000 {
            return None;
        }
        rows.push(record.iter().map(|s| syntax::literal(s.trim())).collect());
    }
    (!rows.is_empty()).then_some(rows)
}

impl Editor {
    /// Paste rectangular TSV at a cell, growing the table as needed. Build
    /// and validate the entire change before mutating the live document.
    pub fn paste_table(&mut self, text: &str) -> Result<bool, &'static str> {
        if !text.contains('\t') || !self.in_table() {
            return Ok(false);
        }
        let Some(p) = self.table_position() else {
            return Ok(false);
        };
        let Some(current) = syntax::cells(&p.row.text).get(p.column).cloned() else {
            return Ok(false);
        };
        let sel = self.sel.range();
        if sel.start < p.row.start + current.start
            || sel.end > p.row.start + current.end
            || p.row.start == p.separator.start
        {
            return Ok(false);
        }
        let input = clipboard_rows(text)
            .ok_or("粘贴数据列数不一致或过大。可用 Ctrl + Shift + V 粘贴原文。")?;
        if input[0].len() < 2 {
            return Ok(false);
        }
        let columns = p.columns.max(p.column + input[0].len());
        if p.block.len() > 8 * 1024 * 1024 || columns > 256 {
            return Err("表格较大，请分段粘贴或切换到源码模式。");
        }
        let mut output = String::new();
        let mut at = p.block.start;
        let mut next = 0;
        let mut end = None;
        let ends_line = self.buf.byte(p.block.end.saturating_sub(1)) == Some(b'\n');
        let indent = &p.header.text[..syntax::lead(&p.header.text).indent];
        while at < p.block.end || next < input.len() {
            let existing = at < p.block.end;
            let separator = at == p.separator.start;
            let line = existing.then(|| self.buf.line_from(at));
            let replacement = if at >= p.row.start && !separator {
                input.get(next)
            } else {
                None
            };
            let mut fields = if let Some(line) = &line {
                if line.next <= at || line.soft || line.next > p.block.end {
                    return Err("表格中存在超长行，请在源码中粘贴。");
                }
                let spans = syntax::cells(&line.text);
                if spans.len() != p.columns {
                    return Err("原表格列数不齐，请先补齐单元格。");
                }
                spans.into_iter().map(|r| &line.text[r]).collect::<Vec<_>>()
            } else {
                vec![]
            };
            fields.resize(columns, if separator { "---" } else { "" });
            if let Some(values) = replacement {
                for (n, s) in values.iter().enumerate() {
                    fields[n + p.column] = s;
                }
                next += 1;
            }
            if !output.is_empty() && !output.ends_with('\n') {
                output.push_str(self.newline);
            }
            let start = output.len();
            output.push_str(indent);
            output.push('|');
            for (i, v) in fields.iter().enumerate() {
                output.push(' ');
                let before = output.len();
                output.push_str(v);
                if replacement.is_some() && i == p.column + input[0].len() - 1 {
                    end = Some(p.block.start + before..p.block.start + output.len());
                }
                output.push_str(" |");
            }
            if output.len() - start > crate::buffer::WRAP || output.len() > 16 * 1024 * 1024 {
                return Err("粘贴后表格过宽或内容过多，请分段粘贴。");
            }
            if let Some(line) = line {
                output.push_str(&self.buf.text(line.end..line.next));
                at = line.next;
            } else if ends_line {
                output.push_str(self.newline);
            }
        }
        self.replace(p.block, &output);
        if let Some(r) = end {
            self.select(r.start, r.end);
        }
        Ok(true)
    }
}
