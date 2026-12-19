//! Untagged PDFs may emit both columns on each baseline. Retain the gap
//! coordinates until the page is complete, and prefer table reconstruction
//! when either side is mostly short labels or numbers.
use super::{Role, Row};

#[derive(Copy, Clone)]
pub(super) struct Gutter {
    left_end: f64,
    right: f64,
    index: usize,
}
impl Row {
    pub(super) fn column_gap(&mut self, right: f64) {
        self.gutter = Some(Gutter {
            left_end: self.end,
            right,
            index: if self.gutter.is_none() {
                self.spans.len()
            } else {
                usize::MAX
            },
        });
        self.spans.push((Role::Plain, String::from("\t")));
    }
    fn split_column(&mut self, gap: Gutter) -> Self {
        let spans = self.spans.split_off(gap.index + 1);
        self.spans.pop();
        self.gutter = None;
        let end = self.end;
        self.end = gap.left_end;
        Row {
            x: gap.right,
            y: self.y,
            size: self.size,
            page: self.page,
            scanned: self.scanned,
            near_edge: self.near_edge,
            spans,
            end,
            ..Default::default()
        }
    }
}
#[derive(Copy, Clone)]
struct Cell {
    x: f64,
    end: f64,
    prose: bool,
}
fn cell(x: f64, end: f64, spans: &[(Role, String)], unit: f64) -> Cell {
    let mut words = 0;
    let mut letters = 0;
    let mut wide = 0;
    if end - x >= unit * 9. {
        for c in spans.iter().flat_map(|(_, s)| s.chars()).take(160) {
            if c.is_whitespace() {
                words += 1;
            } else if c.is_alphabetic() {
                letters += 1;
                if !c.is_ascii() {
                    wide += 1;
                }
            }
        }
    }
    Cell {
        x,
        end,
        prose: (letters >= 14 && words >= 2) || wide >= 10,
    }
}
fn cells(row: &Row, unit: f64) -> Option<[Option<Cell>; 2]> {
    if row.size > unit * 1.55
        || row.size < unit * 0.68
        || !row.end.is_finite()
        || !row.x.is_finite()
    {
        return None;
    }
    if let Some(gap) = row.gutter {
        if gap.index >= row.spans.len() {
            return None;
        }
        Some([
            Some(cell(row.x, gap.left_end, &row.spans[..gap.index], unit)),
            Some(cell(gap.right, row.end, &row.spans[gap.index + 1..], unit)),
        ])
    } else {
        Some([Some(cell(row.x, row.end, &row.spans, unit)), None])
    }
}

#[derive(Default)]
struct Edge {
    start: f64,
    count: usize,
}
/// Find two repeatedly aligned left margins. Prefix indents within two
/// text heights count as one margin. Three aligned columns remain a table.
fn separator(rows: &[Row], unit: f64) -> Option<f64> {
    let mut starts = Vec::new();
    for row in rows {
        if let Some(parts) = cells(row, unit) {
            for part in parts.into_iter().flatten().filter(|s| s.prose) {
                starts.push(part.x);
            }
        }
    }
    if starts.len() < 6 {
        return None;
    }
    starts.sort_unstable_by(f64::total_cmp);
    let mut margins = Vec::<Edge>::new();
    for x in starts {
        if let Some(edge) = margins.last_mut()
            && x - edge.start < unit * 2.3
        {
            edge.count += 1;
        } else {
            margins.push(Edge { start: x, count: 1 });
        }
    }
    margins.retain(|e| e.count >= 3);
    let [left, right] = margins.as_slice() else {
        return None;
    };
    if right.start - left.start < unit * 12. {
        return None;
    }
    Some(right.start - unit * 0.7)
}

#[derive(Default)]
struct Evidence {
    left: Vec<f64>,
    right: Vec<f64>,
}
impl Evidence {
    fn accept(&mut self, row: &Row, sep: f64, unit: f64) -> bool {
        let Some([Some(a), b]) = cells(row, unit) else {
            return false;
        };
        if a.x < sep && a.end > sep || b.is_some_and(|p| p.x < sep || a.end >= sep || a.x >= sep) {
            return false;
        }
        for item in [Some(a), b].into_iter().flatten() {
            if item.prose {
                if item.x < sep {
                    self.left.push(row.y);
                } else {
                    self.right.push(row.y);
                }
            }
        }
        true
    }
    fn enough(&mut self, unit: f64) -> bool {
        if self.left.len() < 3 || self.right.len() < 3 {
            return false;
        }
        for points in [&mut self.left, &mut self.right] {
            points.sort_unstable_by(f64::total_cmp);
            if points
                .windows(2)
                .filter(|p| p[1] - p[0] <= unit * 2.1 && p[1] - p[0] > unit * 0.6)
                .count()
                < 2
            {
                return false;
            }
        }
        self.left.last().unwrap().min(*self.right.last().unwrap()) - self.left[0].max(self.right[0])
            >= unit * 1.6
    }
}
fn flush(mut band: Vec<Row>, mut evidence: Evidence, sep: f64, unit: f64, out: &mut Vec<Row>) {
    if !evidence.enough(unit) {
        out.append(&mut band);
        return;
    }
    let mut left = vec![];
    let mut right = vec![];
    for mut row in band {
        if let Some(gap) = row.gutter {
            right.push(row.split_column(gap));
        }
        if row.x < sep {
            left.push(row);
        } else {
            right.push(row);
        }
    }
    left.sort_by(|a, b| a.y.total_cmp(&b.y));
    right.sort_by(|a, b| a.y.total_cmp(&b.y));
    if let Some(first) = right.first_mut() {
        first.column_start = true;
    }
    out.append(&mut left);
    out.append(&mut right);
}

fn order_page(rows: Vec<Row>, unit: f64, out: &mut Vec<Row>) {
    if rows.len() < 3 || rows.len() > 20_000 {
        out.extend(rows);
        return;
    }
    let Some(sep) = separator(&rows, unit) else {
        out.extend(rows);
        return;
    };
    let mut band = Vec::<Row>::new();
    let mut evidence = Evidence::default();
    for row in rows {
        if band.last().is_some_and(|prev| row.y - prev.y > unit * 3.4) {
            flush(
                std::mem::take(&mut band),
                std::mem::take(&mut evidence),
                sep,
                unit,
                out,
            );
        }
        if evidence.accept(&row, sep, unit) {
            band.push(row);
        } else {
            flush(
                std::mem::take(&mut band),
                std::mem::take(&mut evidence),
                sep,
                unit,
                out,
            );
            out.push(row);
        }
    }
    flush(band, evidence, sep, unit, out);
}

pub(super) fn reading_order(rows: Vec<Row>, normal: f64) -> Vec<Row> {
    let eligible = |r: &Row| r.place.is_none() && !r.block && !r.code() && !r.spans.is_empty();
    if rows.len() < 3 || !rows.iter().any(eligible) {
        return rows;
    }
    let mut out = Vec::with_capacity(rows.len());
    let mut lines = rows.into_iter().peekable();
    while let Some(row) = lines.next() {
        if !eligible(&row) {
            out.push(row);
            continue;
        }
        let page = row.page;
        let mut group = vec![row];
        while let Some(next) = lines.next_if(|r| r.page == page && eligible(r)) {
            group.push(next);
        }
        order_page(group, normal.max(1.), &mut out);
    }
    out
}
