//! Outline moves operate on contiguous subtrees, including all descendant
//! headings. The separators stay in place so final-newline policy survives.
use super::{Editor, Selection};
use crate::buffer::Buffer;
use std::ops::Range;

type Result<T> = std::result::Result<T, &'static str>;

fn body_end(buf: &Buffer, span: Range<usize>) -> usize {
    // Keep the trailing blank lines at this boundary. Cap look-behind even
    // when the file ends with millions of empty lines.
    let at = buf.floor(span.end.saturating_sub(8192).max(span.start));
    let bytes = buf.bytes(at..span.end);
    let mut n = bytes.len();
    while n > 0 && bytes[n - 1] == b'\n' {
        n -= 1;
        if n > 0 && bytes[n - 1] == b'\r' {
            n -= 1;
        }
    }
    at + n
}

impl Editor {
    /// Change a whole heading subtree as one undoable edit. Refuse before
    /// writing anything if any descendant would have to become level seven.
    pub fn change_section_depth(&mut self, at: usize, deeper: bool) -> Result<()> {
        let section = self.section(at).ok_or("请选择大纲中边界完整的章节。")?;
        let mut batch = self.pending_edits();
        let heads = &self.syntax.headings;
        let lo = heads.partition_point(|h| h.at < section.start);
        let hi = heads.partition_point(|h| h.at < section.end);
        let mut selection = self.sel;
        let mut delta = 0isize;
        let failed = "标题格式不完整，文稿保持不变。";
        for h in &heads[lo..hi] {
            let level = if deeper { h.level + 1 } else { h.level - 1 };
            if !(1..=6).contains(&level) {
                return Err(if deeper {
                    "所选章节中已有六级标题，无法继续降低。"
                } else {
                    "已是一级标题，无法继续提升。"
                });
            }
            let line = self.buf.line_from(h.at);
            let lead = crate::syntax::lead(&line.text);
            let mut patch = |range: Range<usize>, text: &str| -> Result<()> {
                batch.push(&range, text).map_err(|_| failed)?;
                let shift = text.len() as isize - range.len() as isize;
                let start = range.start.saturating_add_signed(delta);
                let end = range.end.saturating_add_signed(delta);
                for p in [&mut selection.head, &mut selection.anchor] {
                    if *p >= end {
                        *p = p.saturating_add_signed(shift);
                    } else if *p > start {
                        *p = start + (*p - start).min(text.len());
                    }
                }
                delta += shift;
                Ok(())
            };
            if let Some(block) = self.syntax.block(h.at)
                && matches!(block.kind, crate::syntax::BlockKind::Setext(_))
            {
                let underline = self.buf.line_from(block.body.end);
                if level <= 2 {
                    let text = underline.text.trim();
                    let start =
                        underline.start + underline.text.len() - underline.text.trim_start().len();
                    let character = if level == 1 { "=" } else { "-" };
                    patch(start..start + text.len(), &character.repeat(text.len()))?;
                } else {
                    let start = line.start + lead.indent;
                    patch(start..start, &format!("{} ", "#".repeat(level as usize)))?;
                    patch(line.end..underline.end, "")?;
                }
            } else if matches!(lead.kind, crate::syntax::Prefix::Heading(n) if n==h.level) {
                let start = h.at + lead.indent;
                patch(start..start + h.level as usize, &"#".repeat(level as usize))?;
            } else {
                return Err(failed);
            }
        }
        let done = batch.finish().map_err(|_| failed)?;
        if !self.apply_edits(done) {
            return Err(failed);
        }
        self.select(selection.anchor, selection.head);
        Ok(())
    }

    pub fn adjacent_section(&self, at: usize, down: bool) -> Option<usize> {
        let heads = &self.syntax.headings;
        let i = heads.partition_point(|h| h.at <= at).checked_sub(1)?;
        let current = &heads[i];
        let next = if down {
            heads[i + 1..].iter().find(|h| h.level <= current.level)
        } else {
            heads[..i].iter().rev().find(|h| h.level <= current.level)
        }?;
        (next.level == current.level).then_some(next.at)
    }

    fn section_cut(
        &self,
        at: usize,
        target: usize,
        after: bool,
    ) -> Result<(Range<usize>, usize, bool)> {
        let heads = &self.syntax.headings;
        let find = |p| {
            heads
                .partition_point(|h| h.at <= p)
                .checked_sub(1)
                .map(|i| &heads[i])
        };
        let from = find(at).ok_or("请先在正文中选择一个章节。")?;
        let to = find(target).ok_or("请拖到目标标题。")?;
        if from.level != to.level {
            return Err("请拖至同级标题的上方或下方。");
        }
        let pending = "需要完整的章节边界，请等待大纲加载或使用已列出的章节。";
        let source = self.section(from.at).ok_or(pending)?;
        let dest = if after {
            self.section(to.at).ok_or(pending)?.end
        } else {
            to.at
        };
        if (source.start..=source.end).contains(&dest) {
            return Err("章节顺序没有变化。");
        }
        let forward = dest > source.end;
        let (start, mid, end) = if forward {
            (source.start, source.end, dest)
        } else {
            (dest, source.start, source.end)
        };
        if self
            .syntax
            .blocks
            .last()
            .is_some_and(|b| !b.closed && (start..end).contains(&b.start))
        {
            return Err("请先补齐章节末尾的代码块或公式结束标记。");
        }
        Ok((start..end, mid, forward))
    }
    pub fn can_move_section(&self, at: usize, target: usize, after: bool) -> Result<()> {
        self.section_cut(at, target, after).map(|_| ())
    }
    /// Move the heading containing 'at' before or after the entire target
    /// chapter. Return its new heading offset for scrolling the viewport.
    pub fn move_section(&mut self, at: usize, target: usize, after: bool) -> Result<usize> {
        if !self.buf.writable() {
            return Err("当前文稿只读。");
        }
        let (span, mid, forward) = self.section_cut(at, target, after)?;
        let start = span.start;
        let end = span.end;
        let a = body_end(&self.buf, start..mid);
        let b = body_end(&self.buf, mid..end);
        let spans = [
            0..start,
            mid..b,
            a..mid,
            start..a,
            b..end,
            end..self.buf.len(),
        ];
        let result = self.buf.reorder(&spans);
        let error = "未能安全移动章节，文稿保持不变。";
        if !result.writable() || result.len() != self.buf.len() {
            return Err(error);
        }
        let next = self.syntax.reordered(&result, &spans);
        let map = |pos: usize| {
            let mut base = 0;
            for s in &spans {
                if s.contains(&pos) {
                    return base + (pos - s.start);
                }
                base += s.len();
            }
            pos
        };
        let heading = if forward { map(start) } else { map(mid) };
        if !result.writable()
            || next.headings.len() != self.syntax.headings.len()
            || next
                .headings
                .binary_search_by_key(&heading, |h| h.at)
                .is_err()
        {
            return Err(error);
        }
        let (origin, limit) = if forward { (start, a) } else { (mid, b) };
        let selected = self.sel.range();
        let sel = if origin <= selected.start && selected.end <= limit {
            Selection {
                head: heading + (self.sel.head - origin),
                anchor: heading + (self.sel.anchor - origin),
            }
        } else {
            Selection::at(heading)
        };
        self.checkpoint();
        self.navigation.positions(|p| *p = map(*p));
        self.navigation.unfold_all();
        self.scanning = None;
        self.visual = None;
        self.fields.clear();
        self.pairs.clear();
        self.buf = result;
        self.syntax = next;
        self.sel = sel;
        self.revision += 1;
        Ok(heading)
    }
}
