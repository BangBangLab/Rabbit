//! Inline formatting is a single source edit, even across paragraphs. Work
//! on individual text runs so the Markdown structure survives the edit.
use super::{
    Editor, Format, Prefix,
    syntax::{self, BlockKind, Mark, Style},
};
use std::ops::Range;

impl Format {
    fn markers(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Bold => ("**", "**", "粗体"),
            Self::Italic => ("*", "*", "斜体"),
            Self::Underline => ("<u>", "</u>", "下划线"),
            Self::Strike => ("~~", "~~", "删除线"),
            Self::Highlight => ("==", "==", "高亮"),
            Self::InlineCode => ("`", "`", "代码"),
            Self::InlineMath => ("$", "$", "E = mc^2"),
            _ => unreachable!(),
        }
    }
    fn for_mark(style: &Style) -> Option<Self> {
        Some(match style {
            Style::Bold => Self::Bold,
            Style::Italic => Self::Italic,
            Style::Underline => Self::Underline,
            Style::Strike => Self::Strike,
            Style::Highlight => Self::Highlight,
            Style::Code => Self::InlineCode,
            Style::Math { .. } => Self::InlineMath,
            Style::Link(_) => Self::Link,
            Style::Image(_) => Self::Image,
            _ => return None,
        })
    }
}

/// Include a partially visible delimiter at either edge when selecting
/// displayed text. A selection across a boundary must not split a link.
fn normalize(marks: &[Mark], mut range: Range<usize>) -> Range<usize> {
    for m in marks.iter().rev() {
        if range.end <= m.whole.start || m.whole.end <= range.start {
            continue;
        }
        if range.start <= m.inner.start && range.end >= m.inner.end {
            if range.start < m.inner.start || range.end > m.inner.end {
                range.start = range.start.min(m.whole.start);
                range.end = range.end.max(m.whole.end);
            }
        } else if range.start < m.inner.start && range.end > m.inner.start {
            if range.start < m.whole.start {
                range.end = range.end.max(m.whole.end);
            } else {
                range.start = m.inner.start;
            }
        } else if range.end > m.inner.end && range.start < m.inner.end {
            if range.end > m.whole.end {
                range.start = range.start.min(m.whole.start);
            } else {
                range.end = m.inner.end;
            }
        }
    }
    range
}

fn covers(m: &Mark, r: &Range<usize>) -> bool {
    (m.inner.start <= r.start && m.inner.end >= r.end) || m.whole == *r
}

fn write_wrapped(out: &mut String, format: Format, body: &str) -> Range<usize> {
    let (start, end, _) = format.markers();
    let ticks;
    let (start, end) = if format == Format::InlineCode && body.contains('`') {
        let n = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        ticks = "`".repeat(n + 1);
        (ticks.as_str(), ticks.as_str())
    } else {
        (start, end)
    };
    let pad = format == Format::InlineCode && (body.starts_with('`') || body.ends_with('`'));
    out.push_str(start);
    if pad {
        out.push(' ');
    }
    let from = out.len();
    out.push_str(body);
    let to = out.len();
    if pad {
        out.push(' ');
    }
    out.push_str(end);
    from..to
}

fn write_side(out: &mut String, format: Format, s: &str) {
    if s.trim().is_empty() {
        out.push_str(s);
        return;
    }
    out.push_str(&s[..s.len() - s.trim_start().len()]);
    write_wrapped(out, format, s.trim());
    out.push_str(&s[s.trim_end().len()..]);
}

struct Run<'s> {
    offset: usize,
    text: &'s str,
    marks: Vec<Mark>,
    target: Range<usize>,
    format: Format,
}
impl Run<'_> {
    fn matching(&self) -> Option<&Mark> {
        self.marks
            .iter()
            .rev()
            .find(|m| Format::for_mark(&m.style) == Some(self.format) && covers(m, &self.target))
    }
    fn write(&self, out: &mut String, remove: bool) -> Range<usize> {
        let s = self.text;
        let r = self.target.clone();
        if let Some(m) = self.matching() {
            let start = r.start.max(m.inner.start);
            let end = r.end.min(m.inner.end);
            if !remove {
                let at = out.len();
                out.push_str(s);
                return at + start..at + end;
            }
            out.push_str(&s[..m.whole.start]);
            // For ***word*** CommonMark puts italic outside bold. Lifting
            // the inner ** as a unit leaves its delimiters balanced and
            // keeps the actual word selected for the next command.
            let mut balanced = start..end;
            for child in self.marks.iter().rev() {
                if child.inner == balanced
                    && child.whole.start >= m.inner.start
                    && child.whole.end <= m.inner.end
                {
                    balanced = child.whole.clone();
                }
            }
            if balanced == m.inner {
                let from = out.len() + start - m.inner.start;
                out.push_str(&s[m.inner.clone()]);
                out.push_str(&s[m.whole.end..]);
                return from..from + (end - start);
            }
            write_side(out, self.format, &s[m.inner.start..balanced.start]);
            let from = out.len() + start - balanced.start;
            out.push_str(&s[balanced.clone()]);
            let to = from + (end - start);
            write_side(out, self.format, &s[balanced.end..m.inner.end]);
            out.push_str(&s[m.whole.end..]);
            return from..to;
        }

        // Applying the style to mixed text also absorbs contiguous spans.
        // This avoids accidental "****" delimiters when restoring a word
        // which was unbolded in the middle of a sentence.
        let merge = !matches!(self.format, Format::InlineCode | Format::InlineMath);
        let same = |m: &&Mark| Format::for_mark(&m.style) == Some(self.format);
        let mut outer = r.clone();
        if merge {
            for m in self.marks.iter().filter(same) {
                if m.whole.end == r.start {
                    outer.start = m.whole.start;
                }
                if m.whole.start == r.end {
                    outer.end = m.whole.end;
                }
            }
        }
        let mut body = String::new();
        let mut left = 0;
        let mut right = 0;
        let mut pos = outer.start;
        if merge {
            for m in self.marks.iter().filter(same) {
                if m.whole.start < pos || m.whole.end > outer.end {
                    continue;
                }
                body.push_str(&s[pos..m.whole.start]);
                body.push_str(&s[m.inner.clone()]);
                if m.whole.end == r.start {
                    left = m.inner.len();
                }
                if m.whole.start == r.end {
                    right = m.inner.len();
                }
                pos = m.whole.end;
            }
        }
        body.push_str(&s[pos..outer.end]);
        out.push_str(&s[..outer.start]);
        let selected = write_wrapped(out, self.format, &body);
        out.push_str(&s[outer.end..]);
        selected.start + left..selected.end - right
    }
}

impl Editor {
    /// Current-line marks in absolute source coordinates, bounded by the
    /// virtual line size. Avoid parsing unrelated content on every frame.
    pub(super) fn caret_marks(&self) -> Vec<Mark> {
        self.marks_at(self.sel.head)
    }
    pub(super) fn marks_at(&self, pos: usize) -> Vec<Mark> {
        let line = self.buf.line_at(pos);
        if let Some(b) = self.syntax.block(line.start) {
            match b.kind {
                BlockKind::Math
                | BlockKind::Code(_)
                | BlockKind::Mermaid
                | BlockKind::OpenUi
                | BlockKind::HtmlTable => return vec![],
                BlockKind::Table => {
                    let rel = pos.saturating_sub(line.start);
                    if let Some(cell) = syntax::cells(&line.text)
                        .into_iter()
                        .find(|r| rel >= r.start && rel <= r.end)
                    {
                        let offset = line.start + cell.start;
                        let mut marks = self.syntax.inline(&line.text[cell]);
                        for m in &mut marks {
                            m.whole = offset + m.whole.start..offset + m.whole.end;
                            m.inner = offset + m.inner.start..offset + m.inner.end;
                        }
                        return marks;
                    }
                }
                _ => {}
            }
        }
        let lead = syntax::content_lead(&line.text).lead;
        let offset = line.start + lead.body;
        let mut marks = self.syntax.inline(&line.text[lead.body..]);
        for m in &mut marks {
            m.whole = offset + m.whole.start..offset + m.whole.end;
            m.inner = offset + m.inner.start..offset + m.inner.end;
        }
        marks
    }

    pub fn inline_formats(&self) -> Vec<Format> {
        let range = self.sel.range();
        let marks = self.caret_marks();
        let target = if range.is_empty() {
            range
        } else {
            normalize(&marks, range)
        };
        marks
            .into_iter()
            .filter(|m| covers(m, &target))
            .filter_map(|m| Format::for_mark(&m.style))
            .collect()
    }

    pub(super) fn toggle_inline(&mut self, format: Format, text: super::Placeholder) {
        let selection = self.sel;
        let r = selection.range();
        if r.len() > 16 * 1024 * 1024 || !self.buf.writable() {
            return;
        }
        if selection.empty() {
            if let Some(m) = self
                .caret_marks()
                .iter()
                .rev()
                .find(|m| Format::for_mark(&m.style) == Some(format) && covers(m, &r))
            {
                if r.start == m.inner.end {
                    self.mov(m.whole.end, false);
                } else {
                    let cursor = m.whole.start + (r.start - m.inner.start);
                    self.replace(m.whole.clone(), &self.buf.text(m.inner.clone()));
                    self.mov(cursor, false);
                }
                return;
            }
            let (start, end, placeholder) = format.markers();
            self.wrap(start, end, text(placeholder));
            return;
        }

        let first = self.buf.line_start(r.start);
        let last = self.buf.line_at(r.end - 1).end;
        let input = self.buf.text(first..last);
        let extra = self.syntax.selection_index(&self.buf, &r);
        let index = extra.as_ref().unwrap_or(&self.syntax);
        let visit = |f: &mut dyn FnMut(Run<'_>) -> bool| {
            let mut offset = 0;
            for line in input.split_inclusive('\n') {
                let s = line.trim_end_matches(['\n', '\r']);
                let at = first + offset;
                offset += line.len();
                if s.is_empty() || syntax::page_break(s) || syntax::contents(s) || !index.covers(at)
                {
                    continue;
                }
                let mut handle = |cell: Range<usize>| {
                    let text = &s[cell.clone()];
                    let base = at + cell.start;
                    let from = r.start.saturating_sub(base);
                    let to = r.end.saturating_sub(base).min(text.len());
                    if from >= to {
                        return true;
                    }
                    let selected = &text[from..to];
                    let end = from + selected.trim_end().len();
                    let start = to - selected.trim_start().len();
                    if start >= end {
                        return true;
                    }
                    let marks = if text.len() <= 64 * 1024 {
                        self.syntax.inline(text)
                    } else {
                        vec![]
                    };
                    let target = normalize(&marks, start..end);
                    f(Run {
                        offset: base - first,
                        text,
                        marks,
                        target,
                        format,
                    })
                };
                if let Some(b) = index.block(at) {
                    match b.kind {
                        BlockKind::Table => {
                            if at != self.buf.line_from(b.start).next {
                                for cell in syntax::cells(s) {
                                    if !handle(cell) {
                                        return false;
                                    }
                                }
                            }
                            continue;
                        }
                        BlockKind::Setext(_) if at == b.start => {}
                        _ => continue,
                    }
                }
                let lead = syntax::content_lead(s).lead;
                let end = if matches!(lead.kind, Prefix::Heading(_)) {
                    lead.body + syntax::heading_parts(&s[lead.body..]).0.len()
                } else {
                    s.len()
                };
                if !handle(lead.body..end) {
                    return false;
                }
            }
            true
        };
        let remove = visit(&mut |run| run.matching().is_some());
        let mut result = String::with_capacity(input.len());
        let mut source = 0;
        let mut selected: Option<Range<usize>> = None;
        visit(&mut |run| {
            result.push_str(&input[source..run.offset]);
            source = run.offset + run.text.len();
            let span = run.write(&mut result, remove);
            selected.get_or_insert_with(|| span.clone()).end = span.end;
            true
        });
        result.push_str(&input[source..]);
        if let Some(span) = selected
            && input != result
        {
            self.replace(first..last, &result);
            if selection.anchor > selection.head {
                self.select(first + span.end, first + span.start);
            } else {
                self.select(first + span.start, first + span.end);
            }
        }
    }
}
