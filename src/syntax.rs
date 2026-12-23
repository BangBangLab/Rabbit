//! Source-oriented Markdown. Structural markers live in a sparse index.
//! Inline spans retain both delimiter and content ranges for direct editing.
use crate::buffer::Buffer;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
mod anchors;
mod incremental;
mod scan;
mod spans;
use spans::inline_in;
pub use spans::{Mark, Style, inline, math_marks};
pub mod code;
pub(crate) mod display;
pub(crate) mod html_table;
pub(crate) mod stream;
pub use anchors::{Anchors, anchor_name, decode_fragment, heading_parts};

/// Portable explicit page break. Unlike a thematic rule this stays invisible
/// to Markdown readers that do not paginate.
pub const PAGE_BREAK: &str = "<!-- pagebreak -->";
pub const TOC: &str = "[TOC]";
pub(crate) const TOC_BLOCK: &str = "<!-- rabbit:toc -->";
/// A standalone table of contents. Four spaces or a tab indicate code.
pub fn contents(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let s = trimmed.trim_end();
    s.eq_ignore_ascii_case(TOC) || s.eq_ignore_ascii_case("[[toc]]")
}
pub fn page_break(line: &str) -> bool {
    let line = line.trim();
    line.eq_ignore_ascii_case(PAGE_BREAK)
        || line.eq_ignore_ascii_case("<!--pagebreak-->")
        || line.eq_ignore_ascii_case("<div style=\"page-break-after: always;\"></div>")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prefix {
    Plain,
    Heading(u8),
    Quote,
    Task(bool),
    Bullet,
    Number(u64),
    Rule,
}
#[derive(Clone, Debug)]
pub struct Lead {
    pub kind: Prefix,
    pub indent: usize,
    pub body: usize,
}

/// The structural prefix after any outer quote markers. Both byte offsets
/// in the lead remain relative to the original line, for hit testing.
pub struct ContentLead {
    pub lead: Lead,
    pub depth: usize,
    pub start: usize,
}

pub fn content_lead(text: &str) -> ContentLead {
    let mut start = 0;
    let mut depth = 0;
    let mut inner = lead(text);
    while inner.kind == Prefix::Quote {
        start += inner.indent + 1;
        if text[start..].starts_with([' ', '\t']) {
            start += 1;
        }
        depth += 1;
        inner = lead(&text[start..]);
    }
    inner.indent += start;
    inner.body += start;
    ContentLead {
        lead: inner,
        depth,
        start,
    }
}

pub fn lead(text: &str) -> Lead {
    let s = text.trim_start_matches([' ', '\t']);
    let indent = text.len() - s.len();
    let make = |kind, n| Lead {
        kind,
        indent,
        body: indent + n,
    };
    let plain = || Lead {
        kind: Prefix::Plain,
        indent,
        body: 0,
    };
    let Some(&first) = s.as_bytes().first() else {
        return plain();
    };
    let ws = |pos: usize| s.get(pos..).is_some_and(|t| t.starts_with([' ', '\t']));
    let skip_ws = |pos: usize| s.len() - s[pos..].trim_start_matches([' ', '\t']).len();
    if first == b'#' {
        let n = s.bytes().take_while(|&c| c == b'#').count();
        if n <= 6 && (ws(n) || n == s.len()) {
            return make(Prefix::Heading(n as u8), skip_ws(n));
        }
    }
    if matches!(first, b'-' | b'_' | b'*')
        && s.bytes().all(|c| c == first || c.is_ascii_whitespace())
        && s.bytes().filter(|&c| c == first).count() >= 3
    {
        return make(Prefix::Rule, s.len());
    }
    if first == b'>' {
        return make(Prefix::Quote, skip_ws(1));
    }
    if matches!(first, b'-' | b'+' | b'*') && ws(1) {
        let n = skip_ws(1);
        if let Some(marker) = s.get(n..n + 3)
            && matches!(marker, "[ ]" | "[x]" | "[X]")
            && (ws(n + 3) || s.len() == n + 3)
        {
            return make(Prefix::Task(marker != "[ ]"), skip_ws(n + 3));
        }
        return make(Prefix::Bullet, n);
    }
    if first.is_ascii_digit() {
        let n = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        if n <= 9 && matches!(s.as_bytes().get(n), Some(b'.' | b')')) && ws(n + 1) {
            return make(Prefix::Number(s[..n].parse().unwrap_or(1)), skip_ws(n + 1));
        }
    }
    plain()
}

pub(crate) fn normalized_id(id: &str) -> String {
    id.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn escaped(bytes: &[u8], i: usize) -> bool {
    bytes[..i].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 1
}

pub fn cells(s: &str) -> Vec<Range<usize>> {
    let bytes = s.as_bytes();
    let mut ranges = vec![];
    let mut last = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'`' if !escaped(bytes, i) => {
                let n = bytes[i..].iter().take_while(|&&c| c == b'`').count();
                let mut end = i + n;
                let mut closed = false;
                while let Some(k) = memchr::memchr(b'`', &bytes[end..]) {
                    end += k;
                    let m = bytes[end..].iter().take_while(|&&c| c == b'`').count();
                    end += m;
                    if m == n {
                        closed = true;
                        break;
                    }
                }
                i = if closed { end } else { i + n };
                continue;
            }
            b'$' | b'\\' if !escaped(bytes, i) => {
                if let Some(end) = skip_table_math(s, i) {
                    i = end;
                    continue;
                }
                if bytes[i] == b'\\' {
                    i += 1 + usize::from(bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation));
                    continue;
                }
            }
            b'|' if !escaped(bytes, i) => {
                if last > 0 || !s[..i].trim().is_empty() {
                    ranges.push(trim_range(s, last..i));
                }
                last = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if last == 0 {
        return vec![];
    }
    if !s[last..].trim().is_empty() {
        ranges.push(trim_range(s, last..s.len()));
    }
    ranges
}

fn starts_tight_cell_math(s: &str, from: usize) -> bool {
    let b = s.as_bytes();
    if b.get(from) != Some(&b'$')
        || b.get(from + 1)
            .is_none_or(|&c| c == b'$' || c.is_ascii_whitespace())
    {
        return false;
    }
    let rest = &s[from + 1..];
    let pipe = memchr::memchr(b'|', rest.as_bytes()).unwrap_or(rest.len());
    let cell_rest = &rest[..pipe];
    if let Some((rel, _)) = cell_rest
        .match_indices('$')
        .find(|&(p, _)| !escaped(cell_rest.as_bytes(), p))
    {
        let j = from + 1 + rel;
        let inner = &s[from + 1..j];
        return rel > 0
            && !inner.ends_with(char::is_whitespace)
            && !b.get(j + 1).is_some_and(u8::is_ascii_digit)
            && spans::math_dollars(inner);
    }
    false
}

fn looks_like_currency_prefix(s: &str) -> bool {
    let digits = s.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','));
    digits.len() != s.len()
        && (digits.is_empty() || digits.starts_with(|c: char| c.is_whitespace() || c == '|'))
}

fn skip_table_math(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let (open, close, single_dollar) = match b[i] {
        b'$' if b.get(i + 1) == Some(&b'$') => (2, "$$", false),
        b'$' => (1, "$", true),
        b'\\' if b[i..].starts_with(br"\(") => (2, r"\)", false),
        b'\\' if b[i..].starts_with(br"\[") => (2, r"\]", false),
        b'\\' if b[i..].starts_with(br"\\(") => (3, r"\\)", false),
        b'\\' if b[i..].starts_with(br"\\[") => (3, r"\\]", false),
        _ => return None,
    };
    let begin = i + open;
    let j = s[begin..]
        .match_indices(close)
        .map(|(p, _)| begin + p)
        .find(|&p| !escaped(b, p))?;
    if j <= begin {
        return None;
    }
    let raw = &s[begin..j];
    if !single_dollar {
        return (!raw.trim().is_empty()).then_some(j + close.len());
    }
    if b.get(j + 1).is_some_and(u8::is_ascii_digit) || !spans::math_dollars(raw) {
        return None;
    }
    if raw.contains('|') {
        let lead_ws = raw.starts_with(char::is_whitespace);
        let trail_ws = raw.ends_with(char::is_whitespace);
        // Reject asymmetric whitespace across a pipe (e.g. "| $50 (USD) | $x$ |"),
        // currency prefixes followed by a pipe, or a closing `$` immediately after an
        // unescaped single trailing pipe that opens a formula in the next cell ("|$50|$x$|").
        if lead_ws != trail_ws {
            return None;
        }
        if lead_ws && looks_like_currency_prefix(raw.trim_start()) {
            return None;
        }
        if raw.ends_with('|')
            && !escaped(raw.as_bytes(), raw.len() - 1)
            && !raw[..raw.len() - 1].contains('|')
            && starts_tight_cell_math(s, j)
        {
            return None;
        }
    }
    Some(j + 1)
}

/// Unescape GFM table pipe escapes (`\|` -> `|`, `\\|` -> `\|`) inside math
/// appearing in a Markdown pipe table cell, matching `pulldown-cmark`.
pub fn unescape_table_math(tex: &str) -> String {
    if !tex.contains(r"\|") {
        return tex.to_owned();
    }
    let bytes = tex.as_bytes();
    let mut out = String::with_capacity(tex.len());
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'|') {
            out.push_str(&tex[start..i]);
            out.push('|');
            i += 2;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&tex[start..]);
    out
}

pub(crate) fn is_table_delimiter(line: &str) -> bool {
    let s = line.trim();
    if !s.contains('|')
        || !s
            .bytes()
            .all(|b| matches!(b, b'-' | b':' | b'|' | b' ' | b'\t'))
    {
        return false;
    }
    let row = cells(s);
    !row.is_empty()
        && row.iter().all(|r| {
            let t = s[r.clone()].trim_matches(':');
            !t.is_empty() && t.bytes().all(|c| c == b'-')
        })
}
fn trim_range(s: &str, range: Range<usize>) -> Range<usize> {
    let raw = &s[range.clone()];
    if raw.trim().is_empty() {
        let mid = range.start + raw.floor_char_boundary(raw.len() / 2);
        return mid..mid;
    }
    let start = range.end - raw.trim_start().len();
    start..start + raw.trim().len()
}

#[derive(Clone, Debug)]
pub enum BlockKind {
    Code(Arc<str>),
    Mermaid,
    OpenUi,
    Math,
    Table,
    HtmlTable,
    Setext(u8),
}
#[derive(Clone, Debug)]
pub struct Block {
    pub start: usize,
    pub next: usize,
    pub body: Range<usize>,
    pub kind: BlockKind,
    pub closed: bool,
}
#[derive(Clone, Debug)]
pub struct Heading {
    pub at: usize,
    pub body: usize,
    pub level: u8,
    pub title: Arc<str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub start: usize,
    pub body: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    Heading(u8, Arc<str>),
    Fence(u8, usize, Arc<str>),
    Display(display::Display),
    HtmlTable(html_table::Tag),
    Row(bool),
    Reference(Arc<str>, Arc<str>),
    Footnote(Arc<str>, Arc<str>),
    Underline(u8, usize, Arc<str>),
}
#[derive(Clone, Debug)]
struct Marker {
    at: usize,
    next: usize,
    item: Item,
}

pub const FOREGROUND: usize = 256 * 1024;
const MAX_MARKERS: usize = 100_000;
const MAX_HEADINGS: usize = 20_000;
#[derive(Default)]
pub struct Structure {
    markers: Vec<Marker>,
    covered: usize,
    window: Option<(Range<usize>, Box<Structure>)>,
    pub headings: Vec<Heading>,
    pub blocks: Vec<Block>,
    pub truncated: bool,
    references: HashMap<Arc<str>, Arc<str>>,
    pub footnotes: HashMap<Arc<str>, (usize, Arc<str>)>,
}

impl Structure {
    /// A partial scan can only close a section at another heading. Supply
    /// the end of the document only after scanning the whole buffer.
    pub(crate) fn section(&self, pos: usize, document_end: Option<usize>) -> Option<Section> {
        let i = self
            .headings
            .partition_point(|h| h.at <= pos)
            .checked_sub(1)?;
        let heading = &self.headings[i];
        let end = self.headings[i + 1..]
            .iter()
            .find(|next| next.level <= heading.level)
            .map(|h| h.at)
            .or(document_end.filter(|_| !self.truncated))?;
        (heading.body <= end).then_some(Section {
            start: heading.at,
            body: heading.body,
            end,
        })
    }

    /// Sections are cut on physical lines. A marker's line-local payload
    /// remains valid after moving it. Refresh the boundary line endings,
    /// then rebuild headings, cross references, and block relationships.
    pub(crate) fn reordered(&self, buffer: &Buffer, spans: &[Range<usize>]) -> Self {
        let mut markers = Vec::with_capacity(self.markers.len());
        let mut base = 0;
        for span in spans.iter().filter(|s| !s.is_empty()) {
            let first = self.markers.partition_point(|m| m.at < span.start);
            let end = self.markers.partition_point(|m| m.at < span.end);
            for m in &self.markers[first..end] {
                let at = base + (m.at - span.start);
                let next = if m.next >= span.end {
                    buffer.line_from(at).next
                } else {
                    base + (m.next - span.start)
                };
                markers.push(Marker {
                    at,
                    next,
                    item: m.item.clone(),
                });
            }
            base += span.len();
        }
        let mut fresh = Self {
            markers,
            ..Default::default()
        };
        fresh.reflow(self.covered);
        fresh
    }
    pub fn inline(&self, text: &str) -> Vec<Mark> {
        inline_in(text, Some(self))
    }
    fn reference(&self, id: &str) -> Option<&str> {
        self.references.get(id).map(AsRef::as_ref).or_else(|| {
            self.window
                .as_ref()?
                .1
                .references
                .get(id)
                .map(AsRef::as_ref)
        })
    }
    pub fn footnote(&self, id: &str) -> Option<&(usize, Arc<str>)> {
        self.footnotes
            .get(id)
            .or_else(|| self.window.as_ref()?.1.footnotes.get(id))
    }
    pub fn scan(buf: &Buffer) -> Self {
        Self::scan_until(buf, buf.len(), || false)
    }
    pub fn initial(buf: &Buffer) -> Self {
        Self::scan_until(buf, buf.len().min(FOREGROUND), || false)
    }
    /// Formatting may span more than the viewport while a large file is
    /// still being indexed. Include neighboring markers to recognize tables,
    /// Setext headings and fences crossing either edge of the selection.
    pub(crate) fn selection_index(&self, buf: &Buffer, span: &Range<usize>) -> Option<Self> {
        const CONTEXT: usize = 96 * 1024;
        if self.covered >= span.end.saturating_add(8192).min(buf.len()) {
            return None;
        }
        let mut start = buf.line_start(span.start.saturating_sub(CONTEXT));
        if let Some(block) = self.block(start)
            && block.start < start
            && start - block.start < CONTEXT
        {
            start = block.start;
        }
        let end = buf
            .line_at(span.end.saturating_add(CONTEXT).min(buf.len()))
            .next;
        Some(Self::scan_range(buf, start..end, &|| false))
    }
    pub(crate) fn covers(&self, at: usize) -> bool {
        !self.truncated || at < self.covered
    }
    pub fn scan_until(buf: &Buffer, limit: usize, cancel: impl Fn() -> bool) -> Self {
        Self::scan_range(buf, 0..limit.min(buf.len()), &cancel)
    }
    fn scan_range(buf: &Buffer, range: Range<usize>, cancel: &dyn Fn() -> bool) -> Self {
        Self::scan_with_limit(buf, range, cancel, MAX_HEADINGS)
    }

    /// A named section must be unique beyond the editor's outline too.
    /// Reuse every heading in the bounded marker stream for this query.
    pub(crate) fn scan_sections(buf: &Buffer) -> Self {
        Self::scan_with_limit(buf, 0..buf.len(), &|| false, MAX_MARKERS)
    }
    fn scan_with_limit(
        buf: &Buffer,
        range: Range<usize>,
        cancel: &dyn Fn() -> bool,
        heading_limit: usize,
    ) -> Self {
        let limit = range.end;
        let mut out = Self {
            markers: Self::read_markers(buf, range, cancel),
            ..Default::default()
        };
        out.reflow_with_limit(limit, heading_limit);
        out
    }
    /// The local syntax window can change link and footnote resolution even
    /// when the same document revision is visible in two different panes.
    pub fn viewport_range(&self) -> Option<&Range<usize>> {
        self.window.as_ref().map(|(range, _)| range)
    }

    /// A bounded, secondary index keeps a viewport near the end of a very
    /// dense document renderable before (or beyond) the global sparse scan.
    pub fn prepare_viewport(&mut self, buf: &Buffer, pos: usize) {
        const RADIUS: usize = 96 * 1024;
        const EDGE: usize = 16 * 1024;
        let pos = pos.min(buf.len());
        if self.covered >= pos.saturating_add(EDGE).min(buf.len()) {
            return;
        }
        if let Some((range, _)) = &self.window
            && range.start <= pos.saturating_sub(EDGE)
            && range.end >= pos.saturating_add(EDGE).min(buf.len())
        {
            return;
        }
        let start = buf.line_start(pos.saturating_sub(RADIUS));
        let end = buf.line_at(pos.saturating_add(RADIUS).min(buf.len())).next;
        let range = start..end;
        let window = Self::scan_range(buf, range.clone(), &|| false);
        self.window = Some((range, Box::new(window)));
    }
    pub fn block(&self, pos: usize) -> Option<&Block> {
        if let Some((range, local)) = &self.window
            && range.contains(&pos)
            && (pos >= self.covered || self.covered - pos < 16 * 1024)
            && let Some(candidate) = local.global_block(pos)
            && (pos >= self.covered || candidate.closed && candidate.next > self.covered)
        {
            return Some(candidate);
        }
        self.global_block(pos)
    }
    fn global_block(&self, pos: usize) -> Option<&Block> {
        let i = self
            .blocks
            .partition_point(|b| b.start <= pos)
            .checked_sub(1)?;
        let block = &self.blocks[i];
        (pos < block.next).then_some(block)
    }
}
/// Escape externally supplied plain text before placing it in Markdown.
pub(crate) fn literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut cr = false;
    for c in value.chars() {
        match c {
            '\n' if cr => {}
            '\n' | '\r' => out.push_str("<br>"),
            '\\' | '|' | '[' | ']' | '*' | '_' | '`' | '~' | '$' | '^' | '<' | '>' => {
                out.push('\\');
                out.push(c);
            }
            _ if c.is_control() => out.push(' '),
            _ => out.push(c),
        }
        cr = c == '\r';
    }
    out
}
