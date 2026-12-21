//! Maintain ranges and maps across local edits. Structural changes use
//! the same sparse markers and reflow pass as a full scan.
use super::{FOREGROUND, Item, MAX_MARKERS, Marker, Structure, display, html_table};
use crate::buffer::{Buffer, WRAP};
use std::ops::Range;
impl Structure {
    /// Reuse the outline and reference maps for edits that leave the row
    /// boundaries and structural roles intact, including a renamed ATX heading.
    fn same_shape(&self, old: &[Marker], new: &[Marker], row: usize, delta: isize) -> bool {
        if old.len() != new.len() {
            return false;
        }
        let shift = |p: usize| {
            if p > row {
                p.saturating_add_signed(delta)
            } else {
                p
            }
        };
        if !old.iter().zip(new).all(|(a, b)| {
            shift(a.at) == b.at
                && shift(a.next) == b.next
                && (a.item == b.item
                    || (a.at == row
                        && matches!((&a.item, &b.item), (Item::Heading(..), Item::Heading(..)))))
        }) {
            return false;
        }
        // A multi-line equation has a byte limit. Crossing that limit can
        // pair or unpair two otherwise identical delimiters.
        if delta != 0 {
            let limit = display::LIMIT + delta.unsigned_abs();
            let first = self
                .markers
                .partition_point(|m| m.at < row.saturating_sub(limit));
            let end = self.markers.partition_point(|m| m.at <= row);
            if let Some(prev) = self.markers[first..end]
                .iter()
                .rev()
                .find(|m| matches!(m.item, Item::Display(_) | Item::Fence(..)))
                && let Item::Display(token) = &prev.item
            {
                if prev.at == row {
                    return false;
                }
                if token.opens().is_some()
                    && let Some(next) = self.markers[end..]
                        .iter()
                        .take_while(|m| m.at - prev.at <= limit)
                        .find(|m| matches!(m.item, Item::Display(_) | Item::Fence(..)))
                {
                    let distance = next.at - prev.at;
                    if (distance < display::LIMIT)
                        != (distance.saturating_add_signed(delta) < display::LIMIT)
                    {
                        return false;
                    }
                }
            }
            let tbl_limit = html_table::LIMIT + delta.unsigned_abs();
            let tbl_first = self
                .markers
                .partition_point(|m| m.at < row.saturating_sub(tbl_limit));
            if let Some(prev) = self.markers[tbl_first..end].iter().rev().find(
                |m| matches!(m.item, Item::HtmlTable(t) if t.starts_table && t.opens > t.closes),
            ) {
                if prev.at == row {
                    return false;
                }
                if let Some(next) = self.markers[end..]
                    .iter()
                    .take_while(|m| m.at - prev.at <= tbl_limit)
                    .find(|m| matches!(m.item, Item::HtmlTable(t) if t.closes > 0))
                {
                    let distance = next.at - prev.at;
                    if (distance < html_table::LIMIT)
                        != (distance.saturating_add_signed(delta) < html_table::LIMIT)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }
    fn shift_structure(&mut self, row: usize, delta: isize, fresh: &[Marker]) {
        let index = self.headings.partition_point(|h| h.at < row);
        if let Some(h) = self.headings.get_mut(index)
            && h.at == row
            && let Some(m) = fresh.iter().find(|m| m.at == row)
            && let Item::Heading(level, title) = &m.item
        {
            h.level = *level;
            h.title = title.clone();
        }
        if delta == 0 {
            return;
        }
        let shift = |p: &mut usize| {
            if *p > row {
                *p = p.wrapping_add_signed(delta)
            }
        };
        for h in &mut self.headings[index..] {
            shift(&mut h.at);
            shift(&mut h.body);
        }
        let first = self.blocks.partition_point(|b| b.next <= row);
        for b in &mut self.blocks[first..] {
            shift(&mut b.start);
            shift(&mut b.next);
            shift(&mut b.body.start);
            shift(&mut b.body.end);
        }
        for (at, _) in self.footnotes.values_mut() {
            shift(at);
        }
    }
    /// Re-scan only physical rows touched by an edit and shift subsequent
    /// markers. Fences can affect later rows, so re-pair the sparse markers.
    pub fn edited(
        &mut self,
        before: &Buffer,
        after: &Buffer,
        range: Range<usize>,
        inserted: usize,
    ) {
        let delta = inserted as isize - range.len() as isize;
        if let Some((bounds, window)) = &mut self.window {
            if range.start >= bounds.start
                && range.end <= bounds.end
                && bounds.len().saturating_add(inserted) <= FOREGROUND
            {
                bounds.end = bounds.end.saturating_add_signed(delta).min(after.len());
                window.edited(before, after, range.clone(), inserted);
            } else {
                self.window = None;
            }
        }
        if range.start > self.covered {
            return;
        }
        let partial = self.covered < before.len();
        let limit = if partial {
            self.covered
                .max(range.end)
                .saturating_add_signed(delta)
                .min(after.len())
        } else {
            after.len()
        };
        let row = before.line_start(range.start);
        let start = if row > 0 {
            before.line_start(row - 1)
        } else {
            row
        };
        let last = before.line_at(range.end);
        let end = before.line_from(last.next).next;
        let new_end = end.saturating_add_signed(delta).min(limit);
        let a = self.markers.partition_point(|m| m.at < start);
        let b = self.markers.partition_point(|m| m.at < end);
        let fresh = Self::read_markers(after, start..new_end, &|| false);
        let reuse = row == last.start
            && row < self.covered
            && !last.soft
            && range.end <= last.end
            && (row == 0 || before.byte(row - 1) == Some(b'\n'))
            && range.end <= self.covered
            && inserted < WRAP
            && !after
                .bytes(range.start..range.start + inserted)
                .contains(&b'\n')
            && self.same_shape(&self.markers[a..b], &fresh, row, delta);
        if delta != 0 {
            for marker in &mut self.markers[b..] {
                marker.at = marker.at.wrapping_add_signed(delta);
                marker.next = marker.next.wrapping_add_signed(delta);
            }
        }
        if reuse {
            self.shift_structure(row, delta, &fresh);
            self.markers[a..b].clone_from_slice(&fresh);
            self.covered = limit;
            self.truncated |= partial && self.covered < after.len();
            return;
        }
        self.markers.splice(a..b, fresh);
        self.markers.truncate(MAX_MARKERS);
        self.reflow(limit);
        self.truncated |= partial && self.covered < after.len();
    }
}
