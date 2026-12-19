//! Apply paragraph changes to physical lines. A single replace preserves
//! the original newline bytes and undo state, even across mixed selections.
use super::{
    Editor, Format, Prefix, Selection,
    lists::columns,
    syntax::{self, BlockKind, Lead, Structure},
};
use std::ops::Range;

const LIMIT: usize = 16 * 1024 * 1024;

struct Rewrite<'s> {
    input: &'s str,
    base: usize,
    original: Selection,
    mapped: Selection,
    copied: usize,
    output: String,
}

impl<'s> Rewrite<'s> {
    fn new(input: &'s str, base: usize, selection: Selection) -> Self {
        Self {
            input,
            base,
            original: selection,
            mapped: selection,
            copied: 0,
            output: String::with_capacity(input.len()),
        }
    }
    fn splice(&mut self, range: Range<usize>, value: &str) {
        if &self.input[range.clone()] == value {
            return;
        }
        self.output.push_str(&self.input[self.copied..range.start]);
        self.output.push_str(value);
        let map = |before: usize, after: &mut usize| {
            if before >= self.base + range.end {
                *after = after.saturating_add_signed(value.len() as isize - range.len() as isize);
            } else if before >= self.base + range.start {
                *after = self.base + self.output.len();
            }
        };
        map(self.original.anchor, &mut self.mapped.anchor);
        map(self.original.head, &mut self.mapped.head);
        self.copied = range.end;
    }
    fn commit(mut self, editor: &mut Editor) {
        self.output.push_str(&self.input[self.copied..]);
        if self.output != self.input {
            editor.replace(self.base..self.base + self.input.len(), &self.output);
            editor.select(self.mapped.anchor, self.mapped.head);
        }
    }
}

fn rows(input: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut offset = 0;
    input.split('\n').map(move |line| {
        let start = offset;
        offset += line.len() + 1;
        (start, line.strip_suffix('\r').unwrap_or(line))
    })
}

struct Paragraph<'s> {
    text: &'s str,
    lead: Lead,
    depth: usize,
    underline: Option<Range<usize>>,
}

impl<'s> Paragraph<'s> {
    fn parse(
        index: &Structure,
        base: usize,
        offset: usize,
        text: &'s str,
        style: Format,
        allow_empty: bool,
    ) -> Option<Self> {
        let at = base + offset;
        if !index.covers(at) || (!allow_empty && text.trim().is_empty()) {
            return None;
        }
        let mut underline = None;
        let mut lead = syntax::lead(text);
        let mut depth = 0;
        if let Some(b) = index.block(at) {
            let BlockKind::Setext(level) = b.kind else {
                return None;
            };
            if b.start != at {
                return None;
            }
            lead.kind = Prefix::Heading(level);
            underline = Some(offset + text.len()..b.next - base);
        } else if style != Format::Quote {
            let inner = syntax::content_lead(text);
            lead = inner.lead;
            depth = inner.depth;
            if !allow_empty && inner.start > 0 && text[inner.start..].trim().is_empty() {
                return None;
            }
        }
        let content = &text[lead.indent..];
        if lead.kind == Prefix::Rule
            || syntax::page_break(content)
            || syntax::contents(content)
            || content.starts_with('[') && content.contains("]:")
        {
            return None;
        }
        Some(Self {
            text,
            lead,
            depth,
            underline,
        })
    }
    fn matches(&self, style: Format) -> bool {
        matches!(
            (style, &self.lead.kind),
            (Format::Task, Prefix::Task(_))
                | (Format::Bullet, Prefix::Bullet)
                | (Format::Number, Prefix::Number(_))
                | (Format::Quote, Prefix::Quote)
        )
    }
}

#[derive(Default)]
struct Numbers {
    quote: usize,
    // Stack of active indentation levels with their most recent number.
    levels: Vec<(usize, u64, usize, char)>,
}
impl Numbers {
    fn marker(&mut self, p: &Paragraph<'_>) -> String {
        if self.quote != p.depth {
            self.levels.clear();
            self.quote = p.depth;
        }
        let indent = columns(&p.text[..p.lead.indent]);
        while self.levels.last().is_some_and(|e| e.0 > indent) {
            self.levels.pop();
        }
        if self.levels.last().is_none_or(|e| e.0 != indent) {
            self.levels.push((indent, 0, 0, '.'));
        }
        let (_, value, width, separator) = self.levels.last_mut().unwrap();
        if let Prefix::Number(n) = p.lead.kind {
            // Respect deliberate restarts, zero-padding and the source's
            // separator. A missing item continues the previous sibling.
            let marker = &p.text[p.lead.indent..p.lead.body];
            let digits = marker.bytes().take_while(u8::is_ascii_digit).count();
            *value = n;
            *width = if marker.starts_with('0') { digits } else { 0 };
            *separator = marker.as_bytes()[digits] as char;
            return marker.into();
        }
        *value = if *value == 999_999_999 { 1 } else { *value + 1 };
        format!("{value:0width$}{separator} ", width = *width)
    }
}

impl Editor {
    fn paragraph_span(&self, index: Option<&Structure>) -> Range<usize> {
        let r = self.sel.range();
        let first = self.buf.line_start(r.start);
        let last = self
            .buf
            .line_at(if r.is_empty() { r.end } else { r.end - 1 });
        let heading = |pos| {
            index?
                .block(pos)
                .filter(|b| matches!(b.kind, BlockKind::Setext(_)))
        };
        let start = heading(first).map_or(first, |b| b.start);
        let end = heading(last.start).map_or(last.end, |b| self.buf.line_from(b.body.end).end);
        start..end
    }

    fn physical(&self, start: usize) -> bool {
        start == 0 || self.buf.byte(start - 1) == Some(b'\n')
    }

    pub fn indent(&mut self, outdent: bool) {
        if !self.buf.writable() {
            return;
        }
        let unit = self.code_unit(self.sel.range().start).unwrap_or("    ");
        if self.sel.empty() && !outdent {
            self.insert(unit);
            return;
        }
        let span = self.paragraph_span(None);
        if span.len() > LIMIT {
            return;
        }
        let first = self.physical(span.start);
        let input = self.buf.text(span.clone());
        let mut change = Rewrite::new(&input, span.start, self.sel);
        for (offset, text) in rows(&input) {
            if !first && offset == 0 {
                continue;
            }
            let start = if text.trim_start().starts_with('>')
                && self.syntax.block(span.start + offset).is_none()
            {
                syntax::content_lead(text).start
            } else {
                0
            };
            let at = offset + start;
            let text = &text[start..];
            if outdent {
                let n = if text.starts_with('\t') {
                    1
                } else {
                    text.bytes()
                        .take(unit.len())
                        .take_while(|&b| b == b' ')
                        .count()
                };
                change.splice(at..at + n, "");
            } else if !text.is_empty() {
                change.splice(at..at, unit);
            }
        }
        change.commit(self);
    }

    pub(super) fn paragraph(&mut self, style: Format) {
        use Format::*;
        let selection = self.sel.range();
        if !self.buf.writable() || selection.len() > LIMIT {
            return;
        }
        let extra = self.syntax.selection_index(&self.buf, &selection);
        let index = extra.as_ref().unwrap_or(&self.syntax);
        let span = self.paragraph_span(Some(index));
        if span.len() > LIMIT {
            return;
        }
        let first = self.physical(span.start);
        let input = self.buf.text(span.clone());
        let paragraphs = || {
            rows(&input).map(|(offset, text)| {
                let row = if first || offset > 0 {
                    Paragraph::parse(index, span.start, offset, text, style, selection.is_empty())
                } else {
                    None
                };
                (offset, row)
            })
        };
        let remove = !matches!(style, Heading(_))
            && paragraphs().all(|(_, p)| p.is_none_or(|p| p.matches(style)));
        let mut change = Rewrite::new(&input, span.start, self.sel);
        let mut numbers = Numbers::default();
        let heading = |level: u8| {
            if level == 0 {
                String::new()
            } else {
                format!("{} ", "#".repeat(usize::from(level.min(6))))
            }
        };
        for (offset, row) in paragraphs() {
            let Some(p) = row else {
                numbers.levels.clear();
                continue;
            };
            let lead = &p.lead;
            let start = offset + lead.indent;
            let end = offset + lead.body.max(lead.indent);
            if style == Quote {
                if remove {
                    let len = 1 + usize::from(p.text[lead.indent + 1..].starts_with([' ', '\t']));
                    change.splice(start..start + len, "");
                } else if !p.matches(style) {
                    if let (Some(_), Prefix::Heading(level)) = (&p.underline, &lead.kind) {
                        change.splice(offset..offset, &format!("> {}", heading(*level)));
                    } else {
                        change.splice(offset..offset, "> ");
                    }
                }
            } else if remove {
                change.splice(start..end, "");
            } else {
                match style {
                    Heading(level) if lead.kind == Prefix::Heading(level) => continue,
                    Heading(level) => change.splice(start..end, &heading(level)),
                    Number => change.splice(start..end, &numbers.marker(&p)),
                    Task if lead.kind == Prefix::Bullet => change.splice(end..end, "[ ] "),
                    Task if !p.matches(style) => change.splice(start..end, "- [ ] "),
                    Bullet if !p.matches(style) => change.splice(start..end, "- "),
                    _ => {}
                }
            }
            if let Some(mut r) = p.underline {
                r.end = r.end.min(input.len());
                r.end = input[..r.end].trim_end_matches(['\r', '\n']).len();
                change.splice(r, "");
            }
        }
        change.commit(self);
    }
}
