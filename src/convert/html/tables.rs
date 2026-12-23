//! Keep CSS column alignment, inline math and the shape of merged cells.
//! A spanning cell's text belongs to the top-left Markdown cell.
use htmd::{
    element_handler::{Context, Element, HandlerResult, Handlers},
    node::Node,
};
use md2star_rs::ast::Align;

fn alignment(node: &Node<'_>) -> Align {
    let css = node.attr("style");
    let attr = node.attr("align");
    let alignment = css
        .as_deref()
        .and_then(|s| {
            s.split(';').rev().find_map(|property| {
                let (k, v) = property.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("text-align")
                    .then(|| v.split('!').next().unwrap_or("").trim())
            })
        })
        .or(attr.as_deref())
        .unwrap_or_default();
    match alignment.to_ascii_lowercase().as_str() {
        "right" | "end" => Align::Right,
        "center" | "middle" => Align::Center,
        "left" | "start" => Align::Left,
        _ => Align::Default,
    }
}

#[derive(Default)]
struct Table {
    rows: Vec<Vec<String>>,
    align: Vec<Align>,
    occupied: Vec<usize>,
    cells: usize,
}
impl Table {
    fn row(&mut self, h: &dyn Handlers, node: &Node<'_>) -> Option<()> {
        let index = self.rows.len();
        let mut row = Vec::new();
        for n in node.children().iter() {
            if !matches!(n.tag_name(), Some("td" | "th")) {
                continue;
            }
            while self.occupied.get(row.len()).is_some_and(|&end| end > index) {
                row.push(String::new());
            }
            let span = |key| {
                n.attr(key)
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1)
            };
            let cols = span("colspan");
            let end = row.len().checked_add(cols)?;
            if end > 1024 {
                return None;
            }
            let until = index.saturating_add(span("rowspan"));
            let cell_align = alignment(&n);
            while self.align.len() < end {
                self.align.push(Align::Default);
                self.occupied.push(0);
            }
            for i in row.len()..end {
                if self.align[i] == Align::Default {
                    self.align[i] = cell_align;
                }
                self.occupied[i] = until;
            }
            let content = h.walk_children_content(&n, Context::INLINE);
            let content = flatten_cell_display_math(content.trim());
            let mut value = String::new();
            for line in content.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                if !value.is_empty() {
                    value.push_str("<br>");
                }
                let mut slash = false;
                for c in line.trim().chars() {
                    if c == '|' && !slash {
                        value.push('\\');
                    }
                    value.push(c);
                    slash = c == '\\' && !slash;
                }
            }
            row.push(value);
            row.resize(end, String::new());
        }
        if !row.is_empty() {
            self.cells += row.len();
            if self.cells > 1_000_000 || (index + 1) * self.align.len() > 2_000_000 {
                return None;
            }
            self.rows.push(row);
        }
        Some(())
    }
}
fn flatten_cell_display_math(s: &str) -> String {
    if !s.contains("$$") || !s.contains('\n') {
        return s.to_owned();
    }
    let marks = crate::syntax::math_marks(s);
    if marks.is_empty() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    for m in marks {
        out.push_str(&s[pos..m.whole.start]);
        let inner = &s[m.inner.clone()];
        if inner.contains('\n') {
            out.push_str(&s[m.whole.start..m.inner.start]);
            let collapsed = inner.split_whitespace().collect::<Vec<_>>().join(" ");
            out.push_str(&collapsed);
            out.push_str(&s[m.inner.end..m.whole.end]);
        } else {
            out.push_str(&s[m.whole.clone()]);
        }
        pos = m.whole.end;
    }
    out.push_str(&s[pos..]);
    out
}

pub(super) fn read(h: &dyn Handlers, e: &Element) -> Option<HandlerResult> {
    let mut table = Table::default();
    let mut out = String::from("\n\n");
    for child in e.node.children().iter() {
        match child.tag_name() {
            Some("tr") => table.row(h, &child)?,
            Some("thead" | "tbody" | "tfoot") => {
                for row in child
                    .children()
                    .iter()
                    .filter(|n| n.tag_name() == Some("tr"))
                {
                    table.row(h, &row)?;
                }
            }
            Some("caption") => {
                out.push_str(h.walk_children_content(&child, Context::INLINE).trim());
                out.push_str("\n\n");
            }
            _ => {}
        }
    }
    if table.rows.is_empty() {
        return h.fallback(e);
    }
    let columns = table.align.len();
    for (i, row) in table.rows.iter().enumerate() {
        out.push('|');
        for n in 0..columns {
            out.push(' ');
            if let Some(text) = row.get(n) {
                out.push_str(text);
            }
            out.push_str(" |");
        }
        out.push('\n');
        if i == 0 {
            out.push('|');
            for &align in &table.align {
                out.push(' ');
                out.push_str(super::super::table_delimiter(align));
                out.push_str(" |");
            }
            out.push('\n');
        }
    }
    out.push('\n');
    Some(out.into())
}
