//! A rendered selection can begin or end at an invisible delimiter. Keep
//! source offsets for navigation but balance both sides for edits and copy.
//! Only the two boundary rows are inspected, even for multi-GB selections.
use super::{
    Change, Editor, Selection,
    syntax::{Mark, Style},
};
use std::ops::Range;

#[derive(Clone, Copy)]
pub(super) struct Visual {
    sel: Selection,
    reveal: Option<usize>,
}

fn hidden(m: &Mark, reveal: Option<usize>) -> bool {
    !reveal.is_some_and(|at| m.whole.start <= at && at <= m.whole.end)
        && !matches!(
            m.style,
            Style::Escape
                | Style::Literal(_)
                | Style::Footnote(_)
                | Style::Image(_)
                | Style::Math { .. }
        )
}

impl Editor {
    /// Commit mouse selection once the pointer is released. The opening
    /// boundary between plain and styled glyphs has two valid byte positions.
    pub fn finish_visual_selection(&mut self, reveal: Option<usize>) {
        if self.sel.empty() {
            return;
        }
        let reverse = self.sel.anchor > self.sel.head;
        let mut range = self.sel.range();
        let (left, right) = self.edge_marks(&range, reveal);
        for m in left.iter().rev() {
            if range.start == m.inner.end && range.end >= m.whole.end {
                range.start = m.whole.end;
            }
            if range.start == m.inner.start && range.end > m.inner.end {
                range.start = m.whole.start;
            }
        }
        for m in &left {
            if range.start == m.whole.start && range.end > m.inner.start && range.end <= m.inner.end
            {
                range.start = m.inner.start;
            }
        }
        for m in right.iter().rev() {
            if range.end == m.inner.end && range.start < m.inner.start {
                range.end = m.whole.end;
            }
            if range.end == m.inner.start && range.start <= m.whole.start {
                range.end = m.whole.start;
            }
        }
        if range.start >= range.end {
            return;
        }
        if reverse {
            self.select(range.end, range.start);
        } else {
            self.select(range.start, range.end);
        }
        self.visual = Some(Visual {
            sel: self.sel,
            reveal,
        });
    }
    pub fn visual_selection(&self) -> Option<Option<usize>> {
        self.visual
            .filter(|v| v.sel == self.sel && !self.sel.empty())
            .map(|v| v.reveal)
    }
    pub fn clear_visual_selection(&mut self) {
        self.visual = None;
    }

    fn edge_marks(&self, range: &Range<usize>, reveal: Option<usize>) -> (Vec<Mark>, Vec<Mark>) {
        let mut left = self.marks_at(range.start);
        left.retain(|m| hidden(m, reveal));
        let right = if self.buf.line_start(range.start) == self.buf.line_start(range.end) {
            left.clone()
        } else {
            self.marks_at(range.end)
                .into_iter()
                .filter(|m| hidden(m, reveal))
                .collect()
        };
        (left, right)
    }

    /// Include enclosing styles for HTML copy, while ordinary copy of a
    /// single word stays plain. Cross-boundary fragments remain valid Markdown.
    pub fn selected_markdown(&self, rich: bool) -> String {
        let range = self.sel.range();
        let visible = self.visual_selection();
        if range.is_empty() || !rich && visible.is_none() {
            return self.selected();
        }
        let (left, right) = self.edge_marks(&range, visible.flatten());
        let mut result = String::new();
        for m in left {
            if m.inner.start <= range.start
                && range.start < m.inner.end
                && (rich || range.end >= m.whole.end)
            {
                result.push_str(&self.buf.text(m.whole.start..m.inner.start));
            }
        }
        result.push_str(&self.selected());
        for m in right.into_iter().rev() {
            if m.inner.start < range.end
                && range.end <= m.inner.end
                && (rich || range.start <= m.whole.start)
            {
                result.push_str(&self.buf.text(m.inner.end..m.whole.end));
            }
        }
        result
    }

    pub(super) fn write_selection(&mut self, text: &str, how: Change) {
        let mut r = self.sel.range();
        let Some(reveal) = self.visual_selection() else {
            self.change(r, text, how);
            return;
        };
        let (left, right) = self.edge_marks(&r, reveal);
        if text.is_empty() || text.contains('\n') {
            for m in left.iter().rev() {
                if m.inner == r {
                    r = m.whole.clone();
                }
            }
        }
        // Preserve the part of a style left behind by a cut. Keep the
        // cursor before a reopened span so continued typing stays outside.
        let mut value = String::new();
        for m in left.iter().rev() {
            if m.inner.start < r.start && r.start < m.inner.end && r.end >= m.whole.end {
                value.push_str(&self.buf.text(m.inner.end..m.whole.end));
            }
        }
        value.push_str(text);
        let cursor = r.start + value.len();
        for m in &right {
            if m.inner.start < r.end && r.end < m.inner.end && r.start <= m.whole.start {
                value.push_str(&self.buf.text(m.whole.start..m.inner.start));
            }
        }
        self.change(r, &value, how);
        if self.buf.writable() && self.sel.head != cursor {
            self.mov(cursor, false);
        }
    }
}
