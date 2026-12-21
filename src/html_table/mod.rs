//! Structured HTML `<table>` model with merged cells (`colspan`/`rowspan`),
//! section awareness, inline formatting, and safe export helpers.
mod export;
mod parse;

pub use export::to_ast_inlines;
pub use parse::{is_table_html, parse};

use md2star_rs::ast::Align;

/// Maximum source size parsed for a single HTML table block.
pub const MAX_BYTES: usize = 128 * 1024;
/// Maximum columns allowed in a single HTML table.
pub const MAX_COLS: usize = 256;
/// Maximum rows allowed in a single HTML table.
pub const MAX_ROWS: usize = 2000;
/// Maximum logical grid cells (`rows * cols`) allowed in one HTML table.
pub const MAX_GRID_CELLS: usize = 50_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowSection {
    Head,
    #[default]
    Body,
    Foot,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    pub highlight: bool,
    pub sup: bool,
    pub sub: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellRun {
    Text {
        text: String,
        style: RunStyle,
        link: Option<String>,
    },
    Break,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HtmlCell {
    pub row: usize,
    pub col: usize,
    pub rowspan: usize,
    pub colspan: usize,
    pub header: bool,
    pub align: Align,
    pub valign: VAlign,
    pub runs: Vec<CellRun>,
    /// Byte offset inside the table's HTML source where the cell content begins.
    pub content_offset: usize,
}

impl HtmlCell {
    pub fn plain_text(&self) -> String {
        plain_text(&self.runs)
    }

    pub fn effective_align(&self) -> Align {
        match self.align {
            Align::Default if self.header && self.colspan > 1 => Align::Center,
            other => other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HtmlTable {
    pub caption: Option<Vec<CellRun>>,
    pub caption_offset: Option<usize>,
    pub row_sections: Vec<RowSection>,
    pub cells: Vec<HtmlCell>,
    pub rows: usize,
    pub cols: usize,
}

impl HtmlTable {
    /// Returns true if any cell merges across multiple rows or columns.
    pub fn has_spans(&self) -> bool {
        self.cells.iter().any(|c| c.rowspan > 1 || c.colspan > 1)
    }

    /// Build a `[row][col]` occupancy table pointing to each cell's index in `self.cells`.
    pub fn grid(&self) -> Vec<Vec<Option<usize>>> {
        let mut map = vec![vec![None; self.cols]; self.rows];
        for (idx, cell) in self.cells.iter().enumerate() {
            for row in map
                .iter_mut()
                .take((cell.row + cell.rowspan).min(self.rows))
                .skip(cell.row)
            {
                for slot in row
                    .iter_mut()
                    .take((cell.col + cell.colspan).min(self.cols))
                    .skip(cell.col)
                {
                    if slot.is_none() {
                        *slot = Some(idx);
                    }
                }
            }
        }
        map
    }
}

pub fn plain_text(runs: &[CellRun]) -> String {
    let mut out = String::new();
    for run in runs {
        match run {
            CellRun::Text { text, .. } => out.push_str(text),
            CellRun::Break => out.push('\n'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_merged_cells_sections_alignment_and_caption() {
        let html = r#"
<table>
  <caption>季度汇总 &amp; 对比</caption>
  <thead>
    <tr>
      <th rowspan="2">大区</th>
      <th colspan="2">上半年</th>
      <th rowspan="2" align="right">合计</th>
    </tr>
    <tr>
      <th>Q1</th>
      <th>Q2</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td>华东</td>
      <td style="text-align: right;">120</td>
      <td style="text-align: right; vertical-align: bottom;">145</td>
      <td align="right"><strong>265</strong></td>
    </tr>
  </tbody>
</table>
"#;
        let table = parse(html).unwrap();
        assert_eq!(table.rows, 3);
        assert_eq!(table.cols, 4);
        assert!(table.has_spans());
        assert_eq!(
            plain_text(table.caption.as_ref().unwrap()),
            "季度汇总 & 对比"
        );
        assert_eq!(
            table.row_sections,
            vec![RowSection::Head, RowSection::Head, RowSection::Body]
        );
        let grid = table.grid();
        assert_eq!(grid[0][0], grid[1][0]);
        assert_eq!(grid[0][1], grid[0][2]);
        assert_eq!(grid[0][3], grid[1][3]);
        let q1 = &table.cells[grid[1][1].unwrap()];
        assert_eq!(q1.plain_text(), "Q1");
        assert!(q1.header);
        let c145 = &table.cells[grid[2][2].unwrap()];
        assert_eq!(c145.align, Align::Right);
        assert_eq!(c145.valign, VAlign::Bottom);
        let c265 = &table.cells[grid[2][3].unwrap()];
        assert_eq!(c265.plain_text(), "265");
        assert!(matches!(
            c265.runs.first(),
            Some(CellRun::Text { style, .. }) if style.bold
        ));
        assert!(html[c265.content_offset..].starts_with("265"));
    }

    #[test]
    fn safe_html_strips_scripts_and_preserves_spans() {
        let html = r#"<table onclick="evil()"><tr><th colspan="2">标题<script>alert(1)</script></th></tr><tr><td><a href="javascript:alert(1)">bad</a> <a href="https://example.com">ok</a></td><td>A<br>B</td></tr></table>"#;
        let table = parse(html).unwrap();
        let safe = table.to_safe_html();
        assert!(safe.contains(r#"colspan="2""#));
        assert!(!safe.contains("script"));
        assert!(!safe.contains("onclick"));
        assert!(!safe.contains("javascript:"));
        assert!(safe.contains(r#"href="https://example.com""#));
        assert!(safe.contains("<br>"));
    }

    #[test]
    fn handles_unquoted_attrs_entities_and_missing_closing_tags() {
        let html =
            "<TABLE><TR><TD colspan=2 align='center'>A &lt; B &#x2605;</TR><TR><TD>1<TD>2</TABLE>";
        let table = parse(html).unwrap();
        assert_eq!(table.rows, 2);
        assert_eq!(table.cols, 2);
        assert_eq!(table.cells[0].colspan, 2);
        assert_eq!(table.cells[0].align, Align::Center);
        assert_eq!(table.cells[0].plain_text(), "A < B ★");
        assert_eq!(table.cells[1].plain_text(), "1");
        assert_eq!(table.cells[2].plain_text(), "2");
    }

    #[test]
    fn clamps_oversized_rowspan_and_rejects_non_tables() {
        let html =
            r#"<table><tr><td rowspan="50">Tall</td><td>R1</td></tr><tr><td>R2</td></tr></table>"#;
        let table = parse(html).unwrap();
        assert_eq!(table.rows, 2);
        assert_eq!(table.cells[0].rowspan, 2);
        assert!(parse("<div>not a table</div>").is_err());
    }
}
