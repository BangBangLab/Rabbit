//! Import delimited files and spreadsheet values without running formulas,
//! macros or external data connections. XLSX reads used cells as a stream.
use super::archive::Archive;
use anyhow::{Context, Result, ensure};
use calamine::{Data, Reader, SheetType, SheetVisible, Sheets};
use std::{collections::HashMap, fmt::Write as _, io::Cursor};

const MAX_CELLS: usize = 2_000_000;
const MAX_COLS: usize = 1024;
const MAX_BYTES: usize = 96 * 1024 * 1024;

use crate::syntax::literal;
fn number(raw: &str) -> bool {
    let s = raw.trim().trim_end_matches('%').replace(',', "");
    !s.is_empty() && s.parse::<f64>().is_ok_and(f64::is_finite)
}
struct Cell {
    row: u32,
    col: u32,
    value: String,
    numeric: bool,
}
#[derive(Default)]
struct Grid {
    cells: Vec<Cell>,
    bytes: usize,
}
impl Grid {
    fn add(&mut self, (row, col): (u32, u32), value: String, numeric: bool) -> Result<()> {
        self.bytes += value.len();
        ensure!(
            self.bytes <= MAX_BYTES && self.cells.len() < MAX_CELLS,
            "表格内容过多，建议按工作表或行拆分。"
        );
        self.cells.push(Cell {
            row,
            col,
            value,
            numeric,
        });
        Ok(())
    }
    fn finish(mut self, out: &mut String, name: Option<&str>) -> Result<bool> {
        if self.cells.is_empty() {
            return Ok(false);
        }
        self.cells.sort_by_key(|c| (c.row, c.col));
        let top = self.cells[0].row;
        let bottom = self.cells.last().unwrap().row;
        let left = self.cells.iter().map(|c| c.col).min().unwrap();
        let right = self.cells.iter().map(|c| c.col).max().unwrap();
        let width = (right - left) as usize + 1;
        let height = (bottom - top) as usize + 1;
        ensure!(
            width <= MAX_COLS && height * width <= MAX_CELLS,
            "表格使用范围过大，请移除远离数据区域的单元格或拆分表格。"
        );
        let mut numeric = vec![(0usize, 0usize); width];
        for c in &self.cells {
            if c.row > top && !c.value.is_empty() {
                let count = &mut numeric[(c.col - left) as usize];
                count.0 += usize::from(c.numeric);
                count.1 += 1;
            }
        }
        if let Some(name) = name {
            if !out.is_empty() {
                out.push('\n');
            }
            writeln!(out, "# {}\n", literal(name))?;
        }
        let mut cells = self.cells.into_iter().peekable();
        for row in top..=bottom {
            out.push('|');
            for col in left..=right {
                out.push(' ');
                while cells.peek().is_some_and(|c| (c.row, c.col) == (row, col)) {
                    out.push_str(&cells.next().unwrap().value);
                }
                out.push_str(" |");
            }
            out.push('\n');
            if row == top {
                out.push('|');
                for &(n, count) in &numeric {
                    out.push_str(if count > 0 && n * 4 >= count * 3 {
                        " ---: |"
                    } else {
                        " --- |"
                    });
                }
                out.push('\n');
            }
            ensure!(out.len() <= MAX_BYTES, "表格转换后超过 96 MiB，请拆分。");
        }
        Ok(true)
    }
}
pub(super) fn delimited(data: &[u8], tsv: bool) -> Result<String> {
    let (source, _) = crate::storage::decode(data)?;
    let first = source.lines().next().unwrap_or("");
    let (delimiter, body) = if tsv {
        (b'\t', source.as_str())
    } else if first.len() == 5
        && first
            .get(..4)
            .is_some_and(|s| s.eq_ignore_ascii_case("sep="))
        && matches!(first.as_bytes()[4], b',' | b';' | b'\t' | b'|')
    {
        (
            first.as_bytes()[4],
            source.split_once('\n').map_or("", |(_, s)| s),
        )
    } else {
        let mut quoted = false;
        let mut counts = [0; 3];
        for byte in first.bytes() {
            match byte {
                b'"' => quoted = !quoted,
                b',' if !quoted => counts[0] += 1,
                b';' if !quoted => counts[1] += 1,
                b'\t' if !quoted => counts[2] += 1,
                _ => {}
            }
        }
        let separator = if counts[2] > counts[0].max(counts[1]) {
            b'\t'
        } else if counts[1] > counts[0] {
            b';'
        } else {
            b','
        };
        (separator, source.as_str())
    };
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(body.as_bytes());
    let mut grid = Grid::default();
    for (i, result) in reader.records().enumerate() {
        let row = result.context("无法读取分隔文本")?;
        ensure!(row.len() <= MAX_COLS, "表格列数超过 1024，请拆分。");
        for (j, value) in row.iter().enumerate() {
            grid.add((i as u32, j as u32), literal(value), number(value))?;
        }
    }
    let mut out = String::new();
    grid.finish(&mut out, None)?;
    Ok(out)
}

#[derive(Clone, Copy)]
enum NumberStyle {
    Percent(usize),
    Decimal(usize),
    Pad(usize),
}
fn number_format(code: &str) -> Option<NumberStyle> {
    let s = code.split(';').next()?.trim().trim_start_matches("#,##");
    let percent = s.ends_with('%');
    let digits = s.trim_end_matches('%');
    if !percent && digits.len() >= 2 && digits.len() <= 24 && digits.bytes().all(|b| b == b'0') {
        return Some(NumberStyle::Pad(digits.len()));
    }
    let precision = if digits == "0" {
        0
    } else {
        let rest = digits.strip_prefix("0.")?;
        if rest.len() > 12 || !rest.bytes().all(|b| b == b'0') {
            return None;
        }
        rest.len()
    };
    if percent {
        Some(NumberStyle::Percent(precision))
    } else {
        Some(NumberStyle::Decimal(precision))
    }
}
fn cell(
    data: Data,
    style: Option<NumberStyle>,
    formula: Option<&str>,
    missing: &mut usize,
) -> Option<(String, bool)> {
    if matches!(data, Data::Empty)
        || matches!(&data,Data::String(s) if s.is_empty()) && formula.is_some()
    {
        let f = formula.filter(|f| !f.trim().is_empty())?;
        *missing += 1;
        let mut code = f.replace(['\n', '\r'], " ").replace('|', r"\|");
        if !code.starts_with('=') {
            code.insert(0, '=');
        }
        let ticks = "`".repeat(code.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1);
        return Some((format!("{ticks}{code}{ticks}"), false));
    }
    let num = matches!(data, Data::Float(_) | Data::Int(_));
    let text = match data {
        Data::Int(n) => match style {
            Some(NumberStyle::Pad(width)) => format!("{n:0width$}"),
            Some(NumberStyle::Decimal(p)) if p > 0 => format!("{n}.{}", "0".repeat(p)),
            Some(NumberStyle::Percent(p)) if p > 0 => {
                format!("{}.{}%", i128::from(n) * 100, "0".repeat(p))
            }
            Some(NumberStyle::Percent(_)) => format!("{}%", i128::from(n) * 100),
            _ => n.to_string(),
        },
        Data::Float(n) => match style {
            Some(NumberStyle::Percent(p)) => format!("{:.*}%", p, n * 100.),
            Some(NumberStyle::Decimal(p)) => format!("{n:.p$}"),
            Some(NumberStyle::Pad(width)) if n.fract() == 0. => format!("{n:0width$.0}"),
            _ => n.to_string(),
        },
        Data::DateTime(t) if t.is_duration() => {
            let seconds = (t.as_f64() * 86400.).round() as i64;
            let absolute = seconds.unsigned_abs();
            format!(
                "{}{}:{:02}:{:02}",
                if seconds < 0 { "-" } else { "" },
                absolute / 3600,
                (absolute / 60) % 60,
                absolute % 60
            )
        }
        Data::DateTime(t) => {
            if let Some(dt) = t.as_datetime() {
                if t.as_f64().fract().abs() <= 1e-12 {
                    dt.date().to_string()
                } else if t.as_f64() < 1. {
                    dt.time().to_string()
                } else {
                    dt.to_string()
                }
            } else {
                t.as_f64().to_string()
            }
        }
        Data::Bool(v) => {
            if v {
                "TRUE".into()
            } else {
                "FALSE".into()
            }
        }
        other => other.to_string(),
    };
    Some((literal(&text), num))
}

pub(super) fn workbook(data: &[u8], notes: &mut Vec<String>) -> Result<String> {
    if data.starts_with(b"PK") {
        Archive::open(data)?.check_sizes()?;
    }
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(data))
        .context("无法读取工作簿，若文件加密请先另存为可读副本")?;
    let sheets = book.sheets_metadata().to_vec();
    let mut out = String::new();
    let mut hidden = 0;
    let mut missing = 0;
    let mut count = 0;
    for sheet in sheets {
        if sheet.typ != SheetType::WorkSheet {
            continue;
        }
        if sheet.visible != SheetVisible::Visible {
            hidden += 1;
            continue;
        }
        let name = sheet.name;
        let mut grid = Grid::default();
        if let Sheets::Xlsx(xlsx) = &mut book {
            let mut reader = xlsx.worksheet_cells_reader(&name)?;
            let mut styles = HashMap::new();
            while let Some((y, x, style)) = reader.next_style_id()? {
                if let Some(format) = reader
                    .styles()
                    .get(style)
                    .and_then(|s| s.number_format.as_ref())
                    && let Some(format) = number_format(&format.format_code)
                {
                    ensure!(styles.len() < MAX_CELLS, "工作表格式过多，请拆分。");
                    styles.insert((y, x), format);
                }
            }
            drop(reader);
            let mut reader = xlsx.worksheet_cells_reader(&name)?;
            while let Some(c) = reader.next_cell_with_formula()? {
                if let Some((value, num)) = cell(
                    c.value.into(),
                    styles.get(&c.pos).copied(),
                    c.formula.as_deref(),
                    &mut missing,
                ) {
                    grid.add(c.pos, value, num)?;
                }
            }
        } else {
            let range = book.worksheet_range(&name)?;
            let formulas = book.worksheet_formula(&name).ok();
            let mut formula_positions = HashMap::new();
            if let Some(formulas) = &formulas {
                let base = formulas.start().unwrap_or_default();
                for (y, x, formula) in formulas.used_cells() {
                    ensure!(
                        formula_positions.len() < MAX_CELLS,
                        "工作表公式过多，请拆分。"
                    );
                    formula_positions
                        .insert((base.0 + y as u32, base.1 + x as u32), formula.as_str());
                }
            }
            let base = range.start().unwrap_or_default();
            for (y, x, data) in range.used_cells() {
                let pos = (base.0 + y as u32, base.1 + x as u32);
                if let Some((value, num)) = cell(
                    data.clone(),
                    None,
                    formula_positions.remove(&pos),
                    &mut missing,
                ) {
                    grid.add(pos, value, num)?;
                }
            }
            for (pos, f) in formula_positions {
                if let Some((value, num)) = cell(Data::Empty, None, Some(f), &mut missing) {
                    grid.add(pos, value, num)?;
                }
            }
        }
        count += usize::from(grid.finish(&mut out, Some(&name))?);
    }
    ensure!(count > 0, "工作簿中没有可导入的可见数据。");
    let mut note = format!("已导入 {count} 张工作表，使用已保存的值，不重算公式。");
    if hidden > 0 {
        write!(note, "已跳过 {hidden} 张隐藏工作表。")?;
    }
    if missing > 0 {
        write!(note, "有 {missing} 个单元格没有缓存值，已保留公式。")?;
    }
    notes.push(note);
    Ok(out)
}
