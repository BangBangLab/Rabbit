//! Small writing conveniences. All changes pass through the same persistent
//! buffer and revision history as plain typing, including Chinese input.
use super::{
    Editor, Selection,
    syntax::{self, Prefix},
};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCommand {
    Up,
    Down,
    Duplicate,
    Select,
}

pub(super) struct Pair {
    start: usize,
    inside: usize,
    end: usize,
    close: &'static str,
}
impl Pair {
    pub(super) fn adjust(&mut self, change: &Range<usize>, len: usize) -> bool {
        let delta = len as isize - change.len() as isize;
        if change.end <= self.start {
            self.start = self.start.saturating_add_signed(delta);
            self.inside = self.inside.saturating_add_signed(delta);
            self.end = self.end.saturating_add_signed(delta);
        } else if change.start >= self.inside && change.end <= self.end {
            self.end = self.end.saturating_add_signed(delta);
        } else if change.start < self.end + self.close.len() {
            return false;
        }
        true
    }
}

fn matching(s: &str) -> Option<&'static str> {
    Some(match s {
        "(" => ")",
        "[" => "]",
        "{" => "}",
        "\"" => "\"",
        "（" => "）",
        "【" => "】",
        "“" => "”",
        "‘" => "’",
        "《" => "》",
        "「" => "」",
        "『" => "』",
        "〈" => "〉",
        _ => return None,
    })
}
impl Editor {
    pub fn forget_pairs(&mut self) {
        self.pairs.clear();
    }
    pub fn smart_type(&mut self, s: &str) {
        if !self.buf.writable() {
            return;
        }
        if !self.sel.empty() || s.chars().take(2).count() != 1 {
            self.type_text(s);
            return;
        }
        let pos = self.sel.head;
        if let Some(i) = self
            .pairs
            .iter()
            .rposition(|p| p.end == pos && s == p.close)
        {
            self.pairs.remove(i);
            self.mov(pos + s.len(), false);
            return;
        }
        let Some(close) = matching(s) else {
            self.insert(s);
            return;
        };
        let before = pos.checked_sub(1).and_then(|p| self.buf.byte(p));
        let after = self.buf.byte(pos);
        let eligible = after.is_none_or(|b| b.is_ascii_whitespace() || b")]}\".,?!:;".contains(&b))
            || self.pairs.iter().any(|p| p.end == pos);
        if !eligible
            || before == Some(b'\\')
            || (s == "\"" && before.is_some_and(|c| c.is_ascii_alphanumeric()))
        {
            self.insert(s);
            return;
        }
        let inside = pos + s.len();
        self.replace(pos..pos, &format!("{s}{close}"));
        if self.pairs.len() >= 128 {
            self.pairs.remove(0);
        }
        self.pairs.push(Pair {
            start: pos,
            inside,
            end: inside,
            close,
        });
        self.mov(inside, false);
    }
    pub(super) fn delete_empty_pair(&mut self) -> bool {
        let Some(pair) = self
            .pairs
            .iter()
            .rev()
            .find(|p| p.end == self.sel.head && p.inside == p.end)
        else {
            return false;
        };
        self.replace(pair.start..pair.end + pair.close.len(), "");
        true
    }
    pub fn paste_link(&mut self, s: &str) -> bool {
        let url = s.trim();
        let r = self.sel.range();
        if r.is_empty()
            || r.len() > 32 * 1024
            || url.len() > 8192
            || self.syntax.block(r.start).is_some()
            || url.contains(|c: char| {
                c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\\')
            })
            || !(url.starts_with("https://")
                || url.starts_with("http://")
                || url.starts_with("mailto:"))
        {
            return false;
        }
        let Ok(mut draft) = self.link_draft() else {
            return false;
        };
        if draft.label.trim().is_empty()
            || self.selected().contains(['\n', '\r'])
            || !draft.existing() && draft.label.contains(['[', ']'])
        {
            return false;
        }
        if let Some(address) = draft.address_range()
            && address.start <= r.start
            && r.end <= address.end
            && r != address
        {
            return false;
        }
        draft.url = url.to_owned();
        draft.apply(self, false).is_ok()
    }
    pub(super) fn close_fence(&mut self, before: &str, indent: &str) -> bool {
        let token = before.trim();
        let close = match token {
            "$$" => "$$",
            r"\[" => r"\]",
            r"\\[" => r"\\]",
            t if t.starts_with("```") || t.starts_with("~~~") => {
                let len = t.bytes().take_while(|&c| c == t.as_bytes()[0]).count();
                if t.as_bytes()[0] == b'`' && t[len..].contains('`') {
                    return false;
                }
                &t[..len]
            }
            _ => return false,
        };
        let pos = self.sel.head;
        if self
            .syntax
            .block(pos.saturating_sub(1))
            .is_some_and(|b| b.closed || b.start < pos - before.len())
        {
            return false;
        }
        let nl = self.newline;
        self.replace(pos..pos, &format!("{nl}{indent}{nl}{indent}{close}"));
        self.mov(pos + nl.len() + indent.len(), false);
        true
    }
    pub fn indent_list(&mut self) -> bool {
        if !self.sel.empty() {
            return false;
        }
        let line = self.current();
        if self.syntax.block(line.start).is_some() {
            return false;
        }
        let inner = syntax::content_lead(&line.text);
        if !matches!(
            inner.lead.kind,
            Prefix::Bullet | Prefix::Number(_) | Prefix::Task(_)
        ) {
            return false;
        }
        let head = self.sel.head;
        let at = line.start + inner.start;
        self.replace(at..at, "    ");
        self.mov(head + 4, false);
        true
    }
    fn line_range(&self, r: Range<usize>) -> Result<(Range<usize>, usize), &'static str> {
        let first = self.buf.line_at(r.start);
        let last = self
            .buf
            .line_at(if r.is_empty() { r.end } else { r.end - 1 });
        if first.start > 0 && self.buf.byte(first.start - 1) != Some(b'\n') || last.soft {
            return Err("单行太长，请先选中需要处理的文字。");
        }
        if last.end.saturating_sub(first.start) > 16 * 1024 * 1024 {
            return Err("一次最多处理 16 MiB 的文本。");
        }
        Ok((first.start..last.end, last.next))
    }
    pub fn lines(&mut self, command: LineCommand) -> Result<(), &'static str> {
        let selection = self.sel;
        let r = selection.range();
        if command == LineCommand::Duplicate && !r.is_empty() {
            if r.len() > 16 * 1024 * 1024 {
                return Err("一次最多复制 16 MiB 的文本。");
            }
            let text = self.selected();
            self.replace(r.end..r.end, &text);
            self.select(r.end, r.end + text.len());
            return Ok(());
        }
        let (block, next) = self.line_range(r)?;
        let shift = |editor: &mut Editor, by: isize| {
            let moved = Selection {
                anchor: selection.anchor.saturating_add_signed(by),
                head: selection.head.saturating_add_signed(by),
            };
            editor.select(moved.anchor, moved.head);
        };
        match command {
            LineCommand::Select => self.select(block.start, next),
            LineCommand::Duplicate => {
                let copy = format!("{}{}", self.newline, self.buf.text(block.clone()));
                self.replace(block.end..block.end, &copy);
                self.mov(selection.head + copy.len(), false);
            }
            LineCommand::Up => {
                if block.start == 0 {
                    return Ok(());
                }
                let pos = block.start - 1;
                let (prev, _) = self.line_range(pos..pos)?;
                let text = format!(
                    "{}{}{}",
                    self.buf.text(block.clone()),
                    self.buf.text(prev.end..block.start),
                    self.buf.text(prev.clone())
                );
                self.replace(prev.start..block.end, &text);
                shift(self, prev.start as isize - block.start as isize);
            }
            LineCommand::Down => {
                if block.end == next {
                    return Ok(());
                }
                let (other, _) = self.line_range(next..next)?;
                let text = format!(
                    "{}{}{}",
                    self.buf.text(other.clone()),
                    self.buf.text(block.end..next),
                    self.buf.text(block.clone())
                );
                self.replace(block.start..other.end, &text);
                shift(self, (other.end - block.end) as isize);
            }
        }
        Ok(())
    }
}
