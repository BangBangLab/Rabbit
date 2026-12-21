//! UTF-8 selections and movement by grapheme, word and line.
use super::{Editor, Line};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default, Debug, Copy, Clone, Eq, PartialEq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}
impl Selection {
    pub fn at(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    pub fn empty(self) -> bool {
        self.head == self.anchor
    }
}

impl Editor {
    pub fn select(&mut self, anchor: usize, head: usize) {
        self.visual = None;
        self.sel = Selection {
            anchor: self.buf.floor(anchor),
            head: self.buf.floor(head),
        };
        self.navigation.reveal(self.sel, self.buf.len());
        self.last = None;
    }
    pub fn mov(&mut self, pos: usize, extend: bool) {
        self.select(if extend { self.sel.anchor } else { pos }, pos);
    }
    pub fn select_all(&mut self) {
        self.select(0, self.buf.len());
    }
    pub fn selected(&self) -> String {
        self.buf.text(self.sel.range())
    }
    pub fn current(&self) -> Line {
        self.buf.line_at(self.sel.head)
    }
    pub fn neighbor(&self, right: bool, word: bool) -> usize {
        let pos = self.sel.head;
        let line = self.current();
        if !right && pos <= line.start {
            if pos == 0 {
                return 0;
            }
            let prev = self.buf.previous_line(pos).unwrap();
            if !prev.soft {
                return prev.end;
            }
            return neighbor_in(&prev, prev.end, false, word);
        }
        if right && pos >= line.end {
            return line.next;
        }
        neighbor_in(&line, pos, right, word)
    }
    pub fn horizontal(&mut self, right: bool, word: bool, extend: bool) {
        let pos = if !self.sel.empty() && !extend && !word {
            if right {
                self.sel.range().end
            } else {
                self.sel.range().start
            }
        } else {
            self.neighbor(right, word)
        };
        self.mov(pos, extend);
    }
    pub fn select_word(&mut self, pos: usize) {
        let line = self.buf.line_at(pos);
        let i = pos.saturating_sub(line.start);
        for (at, s) in line.text.split_word_bound_indices() {
            if at + s.len() > i {
                self.select(line.start + at, line.start + at + s.len());
                return;
            }
        }
        self.mov(pos, false);
    }
}

fn neighbor_in(line: &Line, pos: usize, right: bool, word: bool) -> usize {
    let i = line
        .text
        .floor_char_boundary((pos - line.start).min(line.text.len()));
    let s = &line.text;
    let next = if right {
        if word {
            s[i..]
                .split_word_bound_indices()
                .find(|(_, w)| !w.trim().is_empty())
                .map_or(s.len(), |(p, w)| i + p + w.len())
        } else {
            i + s[i..].graphemes(true).next().map_or(0, str::len)
        }
    } else if word {
        s[..i]
            .split_word_bound_indices()
            .rev()
            .find(|(_, w)| !w.trim().is_empty())
            .map_or(0, |(p, _)| p)
    } else {
        s[..i]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(p, _)| p)
    };
    (line.start + next).min(line.end)
}
