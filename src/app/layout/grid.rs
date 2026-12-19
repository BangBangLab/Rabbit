//! Estimate natural widths from a bounded sample. Wide tables keep the same
//! column window for every visible row, including after a vertical jump.
use super::*;

pub(in crate::app) struct Grid {
    pub at: usize,
    pub separator: usize,
    pub first: usize,
    pub columns: usize,
    pub spans: Vec<(f32, f32, Alignment)>,
}
impl Grid {
    pub fn paged(&self) -> bool {
        self.spans.len() < self.columns
    }
    pub fn target(&self, right: bool) -> usize {
        let step = self.spans.len().saturating_sub(1).max(1);
        if right {
            (self.first + step).min(self.columns - self.spans.len())
        } else {
            self.first.saturating_sub(step)
        }
    }
    pub fn new(e: &Engine<'_>, b: &syntax::Block) -> Option<Self> {
        let buf = &e.edit.buf;
        let header = buf.line_from(b.start);
        let sep = buf.line_from(header.next);
        let rules = syntax::cells(&sep.text);
        let columns = rules.len();
        if columns == 0
            || columns > 1024
            || header.soft
            || sep.soft
            || syntax::cells(&header.text).len() != columns
        {
            return None;
        }
        let z = e.zoom;
        let paged = columns > 1 && e.width / (columns as f32) < 78. * z;
        let margin = if paged { 22. } else { 0. };
        let width = (e.width - 2. * margin).max(1.);
        let count = if paged {
            ((width / (102. * z)).floor() as usize).clamp(1, columns)
        } else {
            columns
        };
        let mut first = e
            .table_offset
            .filter(|(at, _)| *at == b.start)
            .map_or(0, |(_, offset)| offset)
            .min(columns - count);
        let cursor = e.edit.sel.head;
        if paged && e.follow_cell && cursor >= b.start && cursor <= b.next {
            let line = buf.line_at(cursor);
            let rel = cursor.saturating_sub(line.start);
            if let Some((n, _)) = syntax::cells(&line.text)
                .iter()
                .enumerate()
                .min_by_key(|(_, r)| r.start.saturating_sub(rel) + rel.saturating_sub(r.end))
                && (n < first || n >= first + count)
            {
                first = (n / count * count).min(columns - count);
            }
        }
        let mut wants = vec![0.; count];
        let mut row = header;
        // Keep layout independent of scroll position and bound the work for
        // very large tables. Cap outlier influence and discount code markers.
        for i in 0..17 {
            if row.soft {
                break;
            }
            let cells = syntax::cells(&row.text);
            for (n, value) in wants.iter_mut().enumerate() {
                if let Some(range) = cells.get(n + first) {
                    let mut units = 0f32;
                    for c in row.text[range.clone()].chars().take(72) {
                        units += match c {
                            'i' | 'l' | '1' | ' ' | '*' | '`' | '(' | ')' | '.' | ',' => 0.52,
                            _ if c.is_ascii() => 1.,
                            _ => 1.83,
                        };
                    }
                    let desired = (units.min(42.) * 8.25 + 24.) * z;
                    *value = f32::max(*value, desired);
                }
            }
            let at = if i == 0 { sep.next } else { row.next };
            if at >= b.next || at <= row.start || at - b.start > 32 * 1024 {
                break;
            }
            row = buf.line_from(at);
        }
        let base = (62. * z).min(width / count as f32);
        let weights = wants.iter().map(|v| (v - base).max(0.)).sum::<f32>();
        let slack = (width - count as f32 * base).max(0.);
        let spread = (slack - weights).max(0.) / count as f32;
        let compression = (slack / weights.max(1.)).min(1.);
        let mut left = margin;
        let mut spans = Vec::with_capacity(count);
        for (i, want) in wants.into_iter().enumerate() {
            let right = if i + 1 == count {
                margin + width
            } else {
                left + base + spread + (want - base).max(0.) * compression
            };
            spans.push((
                left,
                right,
                Alignment::parse(&sep.text[rules[first + i].clone()]),
            ));
            left = right;
        }
        Some(Self {
            at: b.start,
            separator: sep.start,
            first,
            columns,
            spans,
        })
    }
}
