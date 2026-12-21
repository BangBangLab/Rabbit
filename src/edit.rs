//! Editing commands shared by live preview and source mode.
use crate::{
    buffer::{Buffer, Line},
    syntax::{self, Prefix, Structure},
};
use std::{
    collections::VecDeque,
    ops::Range,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;
pub mod table;
pub use table::{Alignment, TableAction};
mod navigation;
mod sections;
mod visual;
pub use crate::syntax::Section;
pub use navigation::{Destination, Navigation};
mod writing;
pub use writing::LineCommand;
mod batch;
mod code;
mod inline;
mod links;
pub use links::LinkDraft;
mod lists;
mod paragraph;
pub mod tex;
pub use batch::{PendingEdits, PreparedEdits};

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
#[derive(Clone)]
struct Snapshot {
    buf: Buffer,
    sel: Selection,
    visual: Option<visual::Visual>,
}
struct RevisionEdit {
    before: Buffer,
    range: Range<usize>,
    inserted: usize,
}
struct ScanJournal {
    revision: u64,
    changes: Vec<RevisionEdit>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Format {
    Bold,
    Italic,
    Underline,
    Strike,
    InlineCode,
    Highlight,
    Link,
    Image,
    InlineMath,
    Heading(u8),
    Quote,
    Bullet,
    Number,
    Task,
    Rule,
    PageBreak,
    Contents,
    Code,
    Math,
    Mermaid,
    Table,
}
#[derive(Clone, Copy, PartialEq)]
enum Change {
    Type,
    Delete,
    Other,
}

pub struct Editor {
    pub buf: Buffer,
    pub sel: Selection,
    pub syntax: Structure,
    pub indexed_full: bool,
    pub newline: &'static str,
    pub revision: u64,
    pub navigation: Navigation,
    pairs: Vec<writing::Pair>,
    fields: Vec<tex::Fields>,
    visual: Option<visual::Visual>,
    saved: Option<Buffer>,
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    last: Option<(Instant, Change, usize)>,
    scanning: Option<ScanJournal>,
}

impl Editor {
    pub fn new(buf: Buffer, newline: &'static str, clean: bool) -> Self {
        let syntax = Structure::initial(&buf);
        let indexed_full = buf.len() <= syntax::FOREGROUND;
        let saved = clean.then(|| buf.clone());
        Self {
            buf,
            sel: Selection::default(),
            syntax,
            indexed_full,
            newline,
            revision: 0,
            saved,
            undo: VecDeque::new(),
            redo: vec![],
            last: None,
            scanning: None,
            navigation: Navigation::default(),
            pairs: Vec::new(),
            fields: vec![],
            visual: None,
        }
    }
    pub fn text(s: impl Into<String>) -> Self {
        let s = s.into();
        let newline = crate::storage::line_ending(s.as_bytes());
        Self::new(Buffer::new(s), newline, true)
    }
    pub fn dirty(&self) -> bool {
        !self.saved.as_ref().is_some_and(|b| b.same(&self.buf))
    }
    pub fn mark_saved(&mut self, saved: Buffer) {
        self.saved = Some(saved);
        self.last = None;
    }
    /// Adopt an explicitly reviewed disk version as the new save base, keeping
    /// the previous local text reachable with one Undo. No file is written.
    pub fn accept_merge(
        &mut self,
        prepared: crate::merge::Prepared,
        newline: &'static str,
    ) -> bool {
        if !self.buf.same(&prepared.original)
            || !self.buf.writable()
            || !prepared.result.writable()
            || !prepared.saved.writable()
            || !self.saved.as_ref().is_some_and(|b| b.same(&prepared.base))
        {
            return false;
        }
        if !self.buf.same(&prepared.result) {
            self.checkpoint();
            self.restore(Snapshot {
                buf: prepared.result,
                sel: Selection::at(prepared.head),
                visual: None,
            });
        }
        self.newline = newline;
        self.mark_saved(prepared.saved);
        true
    }
    pub fn saved_snapshot(&self) -> Option<Buffer> {
        self.saved.clone()
    }
    /// Finish opening a large document while preserving edits made in its
    /// preview. Neither undo nor redo may ever resurrect a truncated file.
    pub fn complete_loading(&mut self, full: Buffer, newline: &'static str) -> std::io::Result<()> {
        let invalid = || {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "文稿开头与读取结果不一致，已停止合并。",
            )
        };
        let prefix = self.saved.as_ref().ok_or_else(invalid)?;
        let n = prefix.len();
        if n > full.len()
            || full.floor(n) != n
            || full.try_bytes(0..n)? != prefix.try_bytes(0..n)?
        {
            return Err(invalid());
        }
        let tail = full.slice(n..full.len());
        let extend = |buf: &mut Buffer, sel: &mut Selection| {
            *buf = if buf.same(prefix) {
                full.clone()
            } else {
                buf.with_tail(&tail)
            };
            sel.head = buf.floor(sel.head);
            sel.anchor = buf.floor(sel.anchor);
        };
        for state in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            extend(&mut state.buf, &mut state.sel);
        }
        extend(&mut self.buf, &mut self.sel);
        self.saved = Some(full);
        self.newline = newline;
        self.reindex();
        self.revision += 1;
        self.last = None;
        Ok(())
    }
    pub fn detach(&mut self) {
        self.saved = None;
        self.last = None;
        self.revision += 1;
    }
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
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            buf: self.buf.clone(),
            sel: self.sel,
            visual: self.visual,
        }
    }
    fn restore(&mut self, state: Snapshot) {
        self.buf = state.buf;
        self.sel = state.sel;
        self.visual = state.visual;
        self.reindex();
        self.revision += 1;
        self.last = None;
    }
    fn reindex(&mut self) {
        self.fields.clear();
        self.pairs.clear();
        self.scanning = None;
        self.navigation.unfold_all();
        self.syntax = Structure::initial(&self.buf);
        self.indexed_full = self.buf.len() <= syntax::FOREGROUND;
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    /// Typing while the outline scans a large snapshot should not restart a
    /// multi-gigabyte scan. Keep a bounded journal and replay its edits.
    pub fn begin_scan(&mut self) {
        self.scanning = Some(ScanJournal {
            revision: self.revision,
            changes: vec![],
        });
    }
    pub fn scanning(&self, revision: u64) -> bool {
        self.scanning
            .as_ref()
            .is_some_and(|j| j.revision == revision)
    }
    pub fn install_scan(&mut self, revision: u64, mut structure: Structure) -> bool {
        if !self.scanning(revision) {
            return false;
        }
        let ScanJournal { changes, .. } = self.scanning.take().unwrap();
        for (i, change) in changes.iter().enumerate() {
            let after = changes.get(i + 1).map_or(&self.buf, |c| &c.before);
            structure.edited(&change.before, after, change.range.clone(), change.inserted);
        }
        self.syntax = structure;
        self.indexed_full = true;
        true
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self) {
        if let Some(previous) = self.undo.pop_back() {
            self.redo.push(self.snapshot());
            self.restore(previous);
        }
    }
    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push_back(self.snapshot());
            self.restore(next);
        }
    }
    fn checkpoint(&mut self) {
        self.undo.push_back(self.snapshot());
        if self.undo.len() > 512 {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.last = None;
    }
    fn change(&mut self, range: Range<usize>, text: &str, action: Change) {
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
        self.navigation.edit(&range, text.len());
        if text.len() > syntax::FOREGROUND {
            self.reindex();
        } else {
            self.syntax
                .edited(&old, &self.buf, range.clone(), text.len());
            if let Some(journal) = &mut self.scanning {
                if range.is_empty()
                    && let Some(last) = journal.changes.last_mut()
                    && last.range.start + last.inserted == range.start
                    && last.inserted + text.len() <= syntax::FOREGROUND
                {
                    last.inserted += text.len();
                } else if journal.changes.len() < 64 {
                    journal.changes.push(RevisionEdit {
                        before: old,
                        range: range.clone(),
                        inserted: text.len(),
                    });
                } else {
                    self.scanning = None;
                }
            }
        }
        let pos = range.start + text.len();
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

    pub fn toggle_task(&mut self, at: usize) {
        let line = self.buf.line_at(at);
        let info = syntax::content_lead(&line.text).lead;
        if let Prefix::Task(checked) = info.kind
            && let Some(i) = line.text.find('[')
        {
            let pos = line.start + i + 1;
            let sel = self.sel;
            self.replace(pos..pos + 1, if checked { " " } else { "x" });
            self.sel = sel;
        }
    }
    pub fn format(&mut self, style: Format) {
        use Format::*;
        match style {
            Bold | Italic | Underline | Strike | Highlight | InlineCode | InlineMath => {
                self.toggle_inline(style)
            }
            Link => self.link(false),
            Image => self.link(true),
            Heading(_) | Quote | Bullet | Number | Task => self.paragraph(style),
            Rule | PageBreak | Contents => {
                let marker = match style {
                    Rule => "---",
                    Contents => syntax::TOC,
                    _ => syntax::PAGE_BREAK,
                };
                let pos = self.sel.range().end;
                let nl = self.newline;
                let mut insertion = String::new();
                let line = self.buf.line_at(pos);
                let at_start = pos == 0 || self.buf.byte(pos - 1) == Some(b'\n');
                if !at_start {
                    insertion.push_str(nl);
                }
                // A bare --- immediately below prose would be a Setext heading.
                let after_prose = if at_start {
                    self.buf
                        .previous_line(pos)
                        .is_some_and(|s| !s.text.trim().is_empty())
                } else {
                    line.start == pos || !self.buf.text(line.start..pos).trim().is_empty()
                };
                if matches!(style, Rule | Contents) && after_prose {
                    insertion.push_str(nl);
                }
                insertion.push_str(marker);
                let existing = if pos == line.end {
                    line.next - line.end
                } else {
                    0
                };
                if existing == 0 {
                    insertion.push_str(nl);
                }
                if style == Contents && pos < line.end {
                    insertion.push_str(nl);
                }
                self.replace(pos..pos, &insertion);
                if existing > 0 {
                    self.mov(pos + insertion.len() + existing, false);
                }
            }
            Table => self.insert_block(
                "| 项目 | 说明 | 状态 |\n| --- | --- | --- |\n| ",
                "内容",
                " | 说明 | 进行中 |\n| 示例 | 备注 | 已完成 |",
            ),
            Code => self.toggle_code(),
            Math => self.insert_block("$$\n", r"\frac{a}{b}", "\n$$"),
            Mermaid => self.insert_block(
                "```mermaid\n",
                "flowchart LR\n    A[开始] --> B[写作] --> C[完成]",
                "\n```",
            ),
        }
    }

    fn wrap(&mut self, open: &str, close: &str, placeholder: &str) {
        let r = self.sel.range();
        if r.len() > 16 * 1024 * 1024 {
            return;
        }
        let content = if r.is_empty() {
            placeholder.into()
        } else {
            self.selected()
        };
        if !r.is_empty()
            && r.start >= open.len()
            && self.buf.text(r.start - open.len()..r.start) == open
            && self.buf.text(r.end..r.end + close.len()) == close
        {
            self.replace(r.start - open.len()..r.end + close.len(), &content);
            self.select(r.start - open.len(), r.end - open.len());
        } else if !r.is_empty()
            && content.len() >= open.len() + close.len()
            && content.starts_with(open)
            && content.ends_with(close)
        {
            let raw = &content[open.len()..content.len() - close.len()];
            self.replace(r.clone(), raw);
            self.select(r.start, r.start + raw.len());
        } else {
            self.replace(r.clone(), &format!("{open}{content}{close}"));
            self.select(r.start + open.len(), r.start + open.len() + content.len());
        }
    }
    fn link(&mut self, image: bool) {
        if !image
            && let Ok(draft) = self.link_draft()
            && draft.existing()
        {
            if let Some(range) = draft.address_range() {
                self.select(range.start, range.end);
            } else {
                self.select(draft.range.start, draft.range.end);
            }
            return;
        }
        let r = self.sel.range();
        if r.len() > 1024 * 1024 {
            return;
        }
        let label = if !r.is_empty() {
            self.selected()
        } else if image {
            "图片".into()
        } else {
            "链接".into()
        };
        let prefix = if image { "!" } else { "" };
        let url = if image { "图片.png" } else { "https://" };
        let head = format!("{prefix}[{label}](");
        self.replace(r.clone(), &format!("{head}{url})"));
        self.select(r.start + head.len(), r.start + head.len() + url.len());
    }
    fn insert_block(&mut self, open: &str, placeholder: &str, close: &str) {
        let r = self.sel.range();
        if r.len() > 16 * 1024 * 1024 {
            return;
        }
        let content = if r.is_empty() || placeholder.is_empty() {
            placeholder.into()
        } else {
            self.selected()
        };
        let mut head = open.replace('\n', self.newline);
        if r.start > 0 && self.buf.byte(r.start - 1) != Some(b'\n') {
            head.insert_str(0, self.newline);
        }
        let mut tail = close.replace('\n', self.newline);
        if !matches!(self.buf.byte(r.end), Some(b'\r' | b'\n')) {
            tail.push_str(self.newline);
        }
        let body = content.replace("\r\n", "\n").replace('\n', self.newline);
        self.replace(r.clone(), &format!("{head}{body}{tail}"));
        self.select(r.start + head.len(), r.start + head.len() + body.len());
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
