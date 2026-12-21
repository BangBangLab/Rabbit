//! Text transactions, including typing groups, paste and line continuation.
use super::{Editor, Prefix, Selection, syntax};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Change {
    Type,
    Delete,
    Other,
}

impl Editor {
    pub(super) fn change(&mut self, range: Range<usize>, text: &str, action: Change) {
        if !self.buf.writable() {
            return;
        }
        if range.is_empty() && text.is_empty() {
            return;
        }
        let group = self.sel.empty()
            && action != Change::Other
            && self.last.is_some_and(|(time, kind, pos)| {
                kind == action
                    && pos == self.sel.head
                    && time.elapsed() < Duration::from_millis(700)
            });
        if !group {
            self.checkpoint();
        }
        let old = self.buf.clone();
        self.buf.splice(range.clone(), text);
        self.pairs
            .retain_mut(|pair| pair.adjust(&range, text.len()));
        self.fields
            .retain_mut(|group| group.adjust(&range, text.len()));
        self.navigation.edit(&old, &range, text.len());
        let pos = range.start + text.len();
        self.update_index(old, range, text.len());
        self.sel = Selection::at(pos);
        self.visual = None;
        self.revision += 1;
        self.last = Some((Instant::now(), action, pos));
    }

    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        self.change(range, text, Change::Other);
    }
    pub fn replace_all(&mut self, ranges: &[Range<usize>], text: &str) {
        self.replace_series(ranges, |_| text);
    }
    pub fn replace_series<'a>(
        &mut self,
        ranges: &[Range<usize>],
        value: impl Fn(usize) -> &'a str,
    ) {
        if ranges.is_empty() || !self.buf.writable() {
            return;
        }
        let mut batch = self.pending_edits();
        for (index, r) in ranges.iter().enumerate() {
            if batch.push(r, value(index)).is_err() {
                return;
            }
        }
        if let Ok(done) = batch.finish() {
            self.apply_edits(done);
        }
    }
    pub fn insert(&mut self, text: &str) {
        if text.contains(['\n', '\r']) {
            self.paste(text);
        } else {
            self.write_selection(text, Change::Type);
        }
    }
    /// A paste owns one undo step, even if it lands between two keystrokes.
    pub fn paste(&mut self, text: &str) {
        if text.contains('\r') || self.newline != "\n" && text.contains('\n') {
            let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
            if self.newline != "\n" {
                self.write_selection(&normalized.replace('\n', self.newline), Change::Other);
            } else {
                self.write_selection(&normalized, Change::Other);
            }
        } else {
            self.write_selection(text, Change::Other);
        }
    }
    pub fn type_text(&mut self, text: &str) {
        if text.chars().count() == 1
            && !self.sel.empty()
            && self.sel.range().len() <= 4 * 1024 * 1024
        {
            let other = match text {
                "[" => Some("]"),
                "(" => Some(")"),
                "{" => Some("}"),
                "（" => Some("）"),
                "“" => Some("”"),
                "「" => Some("」"),
                "《" => Some("》"),
                "$" | "`" | "*" | "_" | "\"" => Some(text),
                _ => None,
            };
            if let Some(other) = other {
                self.wrap(text, other, "");
                return;
            }
        }
        self.insert(text);
    }

    pub fn delete(&mut self, forward: bool, word: bool) {
        if !self.sel.empty() {
            self.write_selection("", Change::Delete);
            return;
        }
        if !forward && !word && (self.delete_empty_pair() || self.backspace_code_indent()) {
            return;
        }
        let mut range = self.sel.range();
        if range.is_empty() {
            let to = self.neighbor(forward, word);
            if forward {
                range.end = to;
            } else {
                range.start = to;
            }
        }
        self.change(range, "", Change::Delete);
    }
    pub fn enter(&mut self, plain: bool) {
        if !plain && self.enter_code() {
            return;
        }
        let line = self.current();
        if plain || !self.sel.empty() || line.soft {
            self.insert("\n");
            return;
        }
        let pos = (self.sel.head - line.start).min(line.text.len());
        let before = &line.text[..line.text.floor_char_boundary(pos)];
        let prefix = syntax::lead(before);
        let indent = &before[..prefix.indent];
        if pos == line.text.len() && self.close_fence(before, indent) {
            return;
        }
        let in_code = self
            .syntax
            .block(line.start)
            .is_some_and(|b| b.start < line.start);
        if !in_code {
            if prefix.kind == Prefix::Quote {
                let inner = syntax::content_lead(before);
                if self.continue_list(&line, before, &inner.lead, inner.depth, inner.start) {
                    return;
                }
            }
            if self.continue_list(&line, before, &prefix, 0, 0) {
                return;
            }
        }
        self.replace(self.sel.range(), &format!("{}{indent}", self.newline));
    }
}
