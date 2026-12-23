//! Safe HTML serialization and AST inline conversion for parsed HTML tables.
use super::{CellRun, HtmlTable, RowSection, VAlign};
use md2star_rs::ast::{Align, Inline};
use std::fmt::Write as _;

impl HtmlTable {
    /// Emit sanitized, standards-compliant HTML preserving merged cells,
    /// sections, caption, alignments, and safe inline formatting.
    pub fn to_safe_html(&self) -> String {
        self.to_safe_html_with_math(|tex, display| {
            esc_html(&crate::media::math_markup(tex, display))
        })
    }

    /// Emit sanitized HTML while delegating embedded formulas to `render_math`,
    /// which returns a safe inline HTML fragment (e.g. an SVG/PNG `<img>`).
    pub fn to_safe_html_with_math(
        &self,
        mut render_math: impl FnMut(&str, bool) -> String,
    ) -> String {
        let mut out = String::from("<table>\n");
        if let Some(caption) = &self.caption {
            out.push_str("  <caption>");
            write_runs_html(caption, &mut out, &mut render_math);
            out.push_str("</caption>\n");
        }
        let mut by_row: Vec<Vec<usize>> = vec![Vec::new(); self.rows];
        for (idx, cell) in self.cells.iter().enumerate() {
            if cell.row < self.rows {
                by_row[cell.row].push(idx);
            }
        }
        let mut i = 0;
        while i < self.rows {
            let section = self.row_sections[i];
            let sec_tag = match section {
                RowSection::Head => "thead",
                RowSection::Body => "tbody",
                RowSection::Foot => "tfoot",
            };
            let _ = writeln!(out, "  <{sec_tag}>");
            while i < self.rows && self.row_sections[i] == section {
                out.push_str("    <tr>");
                for &idx in &by_row[i] {
                    let cell = &self.cells[idx];
                    let tag = if cell.header { "th" } else { "td" };
                    let _ = write!(out, "<{tag}");
                    if cell.colspan > 1 {
                        let _ = write!(out, r#" colspan="{}""#, cell.colspan);
                    }
                    if cell.rowspan > 1 {
                        let _ = write!(out, r#" rowspan="{}""#, cell.rowspan);
                    }
                    let mut style = String::new();
                    match cell.effective_align() {
                        Align::Left => style.push_str("text-align:left;"),
                        Align::Center => style.push_str("text-align:center;"),
                        Align::Right => style.push_str("text-align:right;"),
                        Align::Default => {}
                    }
                    match cell.valign {
                        VAlign::Top => style.push_str("vertical-align:top;"),
                        VAlign::Middle if cell.rowspan > 1 => {
                            style.push_str("vertical-align:middle;")
                        }
                        VAlign::Bottom => style.push_str("vertical-align:bottom;"),
                        VAlign::Middle => {}
                    }
                    if !style.is_empty() {
                        let _ = write!(out, r#" style="{style}""#);
                    }
                    out.push('>');
                    write_runs_html(&cell.runs, &mut out, &mut render_math);
                    let _ = write!(out, "</{tag}>");
                }
                out.push_str("</tr>\n");
                i += 1;
            }
            let _ = writeln!(out, "  </{sec_tag}>");
        }
        out.push_str("</table>\n");
        out
    }
}

fn write_runs_html(
    runs: &[CellRun],
    out: &mut String,
    render_math: &mut impl FnMut(&str, bool) -> String,
) {
    for run in runs {
        match run {
            CellRun::Break => out.push_str("<br>"),
            CellRun::Math { tex, display, .. } => {
                out.push_str(&render_math(tex, *display));
            }
            CellRun::Text { text, style, link } => {
                if let Some(url) = link.as_deref().filter(|u| crate::convert::safe_link(u)) {
                    let _ = write!(out, r#"<a href="{}">"#, esc_html(url));
                }
                if style.highlight {
                    out.push_str("<mark>");
                }
                if style.bold {
                    out.push_str("<strong>");
                }
                if style.italic {
                    out.push_str("<em>");
                }
                if style.underline {
                    out.push_str("<u>");
                }
                if style.strike {
                    out.push_str("<del>");
                }
                if style.sup {
                    out.push_str("<sup>");
                }
                if style.sub {
                    out.push_str("<sub>");
                }
                if style.code {
                    out.push_str("<code>");
                }
                out.push_str(&esc_html(text));
                if style.code {
                    out.push_str("</code>");
                }
                if style.sub {
                    out.push_str("</sub>");
                }
                if style.sup {
                    out.push_str("</sup>");
                }
                if style.strike {
                    out.push_str("</del>");
                }
                if style.underline {
                    out.push_str("</u>");
                }
                if style.italic {
                    out.push_str("</em>");
                }
                if style.bold {
                    out.push_str("</strong>");
                }
                if style.highlight {
                    out.push_str("</mark>");
                }
                if link.as_deref().is_some_and(crate::convert::safe_link) {
                    out.push_str("</a>");
                }
            }
        }
    }
}

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Convert parsed cell runs into `md2star_rs` AST inlines for PDF, Word and LaTeX writers.
pub fn to_ast_inlines(runs: &[CellRun]) -> Vec<Inline> {
    let mut out = Vec::with_capacity(runs.len());
    for run in runs {
        match run {
            CellRun::Break => out.push(Inline::HardBreak),
            CellRun::Math { tex, display, .. } => out.push(Inline::Math {
                display: *display,
                tex: tex.clone(),
            }),
            CellRun::Text { text, style, link } => {
                let mut node = if style.code {
                    Inline::Code(text.clone())
                } else {
                    Inline::Text(text.clone())
                };
                if style.sub {
                    node = Inline::Subscript(vec![node]);
                }
                if style.sup {
                    node = Inline::Superscript(vec![node]);
                }
                if style.strike {
                    node = Inline::Strikeout(vec![node]);
                }
                if style.italic {
                    node = Inline::Emph(vec![node]);
                }
                if style.bold {
                    node = Inline::Strong(vec![node]);
                }
                if let Some(url) = link.as_deref().filter(|u| crate::convert::safe_link(u)) {
                    node = Inline::Link {
                        text: vec![node],
                        url: url.to_owned(),
                        title: None,
                        attr: Default::default(),
                    };
                }
                if style.highlight {
                    out.push(Inline::RawHtml("<mark>".into()));
                }
                if style.underline {
                    out.push(Inline::RawHtml("<u>".into()));
                }
                out.push(node);
                if style.underline {
                    out.push(Inline::RawHtml("</u>".into()));
                }
                if style.highlight {
                    out.push(Inline::RawHtml("</mark>".into()));
                }
            }
        }
    }
    out
}
