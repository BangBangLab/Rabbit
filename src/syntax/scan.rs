//! Streaming structural scan. Both the full initial scan and incremental
//! rescans share marker recognition and block assembly.
use super::{
    Block, BlockKind, FOREGROUND, Heading, Item, Lead, MAX_HEADINGS, MAX_MARKERS, Marker, Prefix,
    Structure, cells, code, display, html_table, lead, normalized_id,
};
use crate::buffer::{Buffer, WRAP};
use memchr::memchr_iter;
use pulldown_cmark::Parser;
use std::{ops::Range, sync::Arc};
fn marker(buf: &Buffer, at: usize, next: usize, line: &str) -> Option<Marker> {
    let s = line.trim();
    let item = match s.as_bytes().first()? {
        b'[' if s.contains("]:") => {
            let (label, body) = s[1..].split_once("]:")?;
            if label.len() > 999 || label.is_empty() {
                return None;
            }
            if let Some(id) = label.strip_prefix('^') {
                Item::Footnote(Arc::from(normalized_id(id)), Arc::from(body.trim()))
            } else {
                let parser = Parser::new(s);
                let def = parser.reference_definitions().get(label)?;
                Item::Reference(
                    Arc::from(normalized_id(label)),
                    Arc::from(def.dest.as_ref()),
                )
            }
        }
        b'=' | b'-' if s.bytes().all(|c| c == s.as_bytes()[0]) => {
            let before = buf.previous_line(at)?;
            let title = before.text.trim();
            if title.is_empty()
                || before.soft
                || !matches!(lead(&before.text).kind, Prefix::Plain)
                || title.starts_with("```")
                || title.starts_with("~~~")
                || title.contains("]:")
            {
                return None;
            }
            Item::Underline(
                if s.starts_with('=') { 1 } else { 2 },
                at - before.start,
                Arc::from(&title[..title.floor_char_boundary(300.min(title.len()))]),
            )
        }
        b'#' => {
            let Lead {
                kind: Prefix::Heading(level),
                body,
                ..
            } = lead(s)
            else {
                return None;
            };
            let label = s[body..].trim();
            Item::Heading(
                level,
                Arc::from(&label[..label.floor_char_boundary(300.min(label.len()))]),
            )
        }
        b'`' | b'~' if s.starts_with("```") || s.starts_with("~~~") => {
            let ch = s.as_bytes()[0];
            let n = s.bytes().take_while(|&c| c == ch).count();
            let tag = code::header(s)?;
            let lang = if tag.is_empty() && !s[n..].trim().is_empty() {
                // Attributes alone do not constitute a closing fence.
                s[n..].split_whitespace().next().unwrap_or_default()
            } else {
                &s[tag]
            };
            Item::Fence(
                ch,
                n,
                Arc::from(&lang[..lang.floor_char_boundary(48.min(lang.len()))]),
            )
        }
        _ if let Some(tag) = html_table::parse(line) => Item::HtmlTable(tag),
        _ if let Some(token) = display::parse(line) => Item::Display(token),
        _ if s.contains('|')
            && s.bytes()
                .all(|b| matches!(b, b'-' | b':' | b'|' | b' ' | b'\t')) =>
        {
            let row = cells(s);
            if row.is_empty() {
                return None;
            }
            Item::Row(row.iter().all(|r| {
                let t = s[r.clone()].trim_matches(':');
                !t.is_empty() && t.bytes().all(|c| c == b'-')
            }))
        }
        _ => return None,
    };
    Some(Marker { at, next, item })
}

impl Structure {
    pub(super) fn read_markers(
        buf: &Buffer,
        r: Range<usize>,
        cancel: &dyn Fn() -> bool,
    ) -> Vec<Marker> {
        let mut markers = Vec::new();
        let mut rest = Vec::<u8>::new();
        let mut base = r.start;
        let mut line_start = base;
        // A pipe in a log message does not make it a table. Only retain
        // candidate rows when a delimiter has confirmed the table.
        let mut pending: Option<Marker> = None;
        let mut table_until = None;
        let local = r.len() <= FOREGROUND;
        let full = std::cell::Cell::new(false);
        let mut record = |at: usize, next: usize, line: &[u8]| {
            if markers.len() >= MAX_MARKERS {
                full.set(true);
                return;
            }
            if line.is_empty() || line.len() > 2 * WRAP + 4 {
                return;
            }
            let candidate = matches!(
                line[0],
                b'#' | b'`'
                    | b'~'
                    | b'$'
                    | b'\\'
                    | b' '
                    | b'\t'
                    | b'|'
                    | b'-'
                    | b':'
                    | b'['
                    | b'='
                    | b'<'
            ) || matches!(line.trim_ascii_end().last(), Some(b']' | b'$' | b'>'))
                || memchr::memchr(b'<', line).is_some();
            if candidate
                && let Ok(s) = std::str::from_utf8(line)
                && let Some(m) = marker(buf, at, next, s)
            {
                if matches!(m.item, Item::Row(true)) {
                    if let Some(header) = pending.take().filter(|h| h.next == at) {
                        markers.push(header);
                    }
                    table_until = Some(next);
                }
                markers.push(m);
            } else if memchr::memchr(b'|', line).is_some() {
                let row = Marker {
                    at,
                    next,
                    item: Item::Row(false),
                };
                if table_until == Some(at) || local {
                    markers.push(row);
                    if table_until == Some(at) {
                        table_until = Some(next);
                    }
                } else {
                    pending = Some(row);
                }
            }
        };
        let result = buf.visit(r.clone(), |data| {
            if full.get() || cancel() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let mut last = 0;
            for end in memchr_iter(b'\n', data) {
                let slice = &data[last..end];
                if rest.is_empty() {
                    record(line_start, base + end + 1, slice);
                } else {
                    if rest.len() <= WRAP * 2 + 4 {
                        rest.extend_from_slice(slice);
                    }
                    record(line_start, base + end + 1, &rest);
                    rest.clear();
                }
                last = end + 1;
                line_start = base + last;
            }
            if rest.len() <= WRAP * 2 + 4 {
                rest.extend_from_slice(&data[last..]);
            }
            base += data.len();
            Ok(())
        });
        if result.is_ok() && !rest.is_empty() {
            record(line_start, base, &rest);
        }
        markers.truncate(MAX_MARKERS);
        markers
    }

    pub(super) fn reflow(&mut self, len: usize) {
        self.reflow_with_limit(len, MAX_HEADINGS);
    }
    pub(super) fn reflow_with_limit(&mut self, len: usize, heading_limit: usize) {
        self.headings.clear();
        self.blocks.clear();
        self.references.clear();
        self.footnotes.clear();
        self.truncated = self.markers.len() >= MAX_MARKERS;
        let len = if self.truncated {
            self.markers.last().map_or(len, |m| m.next.min(len))
        } else {
            len
        };
        self.covered = len;
        let mut i = 0;
        while i < self.markers.len() {
            let m = &self.markers[i];
            match &m.item {
                Item::Reference(id, url) => {
                    self.references
                        .entry(id.clone())
                        .or_insert_with(|| url.clone());
                }
                Item::Footnote(id, text) => {
                    self.footnotes
                        .entry(id.clone())
                        .or_insert_with(|| (m.at, text.clone()));
                }
                Item::Underline(level, distance, title) => {
                    let start = m.at.saturating_sub(*distance);
                    if self.blocks.last().is_none_or(|b| b.next <= start) {
                        if self.headings.len() < heading_limit {
                            self.headings.push(Heading {
                                at: start,
                                body: m.next,
                                level: *level,
                                title: title.clone(),
                            });
                        } else {
                            self.truncated = true;
                        }
                        self.blocks.push(Block {
                            start,
                            next: m.next,
                            body: start..m.at,
                            kind: BlockKind::Setext(*level),
                            closed: true,
                        });
                    }
                }
                Item::Heading(level, title) => {
                    if self.headings.len() < heading_limit {
                        self.headings.push(Heading {
                            at: m.at,
                            body: m.next,
                            level: *level,
                            title: title.clone(),
                        });
                    } else {
                        self.truncated = true;
                    }
                }
                Item::Fence(ch, n, lang) => {
                    let end=(i+1..self.markers.len()).find(|&k|
                        matches!(&self.markers[k].item,Item::Fence(c,l,s) if c==ch && l>=n && s.is_empty()));
                    let kind = if lang.eq_ignore_ascii_case("mermaid") {
                        BlockKind::Mermaid
                    } else if ["openui", "openui-lang", "oui"]
                        .iter()
                        .any(|token| lang.eq_ignore_ascii_case(token))
                    {
                        BlockKind::OpenUi
                    } else if ["math", "latex", "katex", "tex"]
                        .iter()
                        .any(|token| lang.eq_ignore_ascii_case(token))
                    {
                        BlockKind::Math
                    } else {
                        BlockKind::Code(lang.clone())
                    };
                    self.blocks.push(Block {
                        start: m.at,
                        next: end.map_or(len, |k| self.markers[k].next),
                        body: m.next..end.map_or(len, |k| self.markers[k].at),
                        kind,
                        closed: end.is_some(),
                    });
                    i = end.unwrap_or(self.markers.len());
                }
                Item::Display(display::Display::Single(inner)) => {
                    self.blocks.push(Block {
                        start: m.at,
                        next: m.next,
                        body: m.at + inner.start..m.at + inner.end,
                        kind: BlockKind::Math,
                        closed: true,
                    });
                }
                Item::Display(token) => {
                    if let Some((kind, from)) = token.opens()
                        && let Some(end) = (i + 1..self.markers.len()).find(|&k| {
                            matches!(self.markers[k].item, Item::Display(_) | Item::Fence(..))
                        })
                        && self.markers[end].at.saturating_sub(m.at) < display::LIMIT
                        && let Item::Display(other) = &self.markers[end].item
                        && let Some(to) = other.closes(kind)
                    {
                        self.blocks.push(Block {
                            start: m.at,
                            next: self.markers[end].next,
                            body: from.map_or(m.next, |n| m.at + n)..self.markers[end].at + to,
                            kind: BlockKind::Math,
                            closed: true,
                        });
                        i = end;
                    }
                }
                Item::HtmlTable(tag) if tag.starts_table => {
                    if tag.opens <= tag.closes {
                        self.blocks.push(Block {
                            start: m.at,
                            next: m.next,
                            body: m.at..m.next,
                            kind: BlockKind::HtmlTable,
                            closed: true,
                        });
                    } else {
                        let mut depth = tag.opens.saturating_sub(tag.closes);
                        let mut end = None;
                        for (k, next_marker) in self.markers.iter().enumerate().skip(i + 1) {
                            if next_marker.at.saturating_sub(m.at) >= html_table::LIMIT {
                                break;
                            }
                            match next_marker.item {
                                Item::Fence(..) => break,
                                Item::HtmlTable(other) => {
                                    depth = depth
                                        .saturating_add(other.opens)
                                        .saturating_sub(other.closes);
                                    if depth == 0 {
                                        end = Some(k);
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if let Some(end) = end {
                            let next = self.markers[end].next;
                            self.blocks.push(Block {
                                start: m.at,
                                next,
                                body: m.at..next,
                                kind: BlockKind::HtmlTable,
                                closed: true,
                            });
                            i = end;
                        }
                    }
                }
                Item::Row(false)
                    if self
                        .markers
                        .get(i + 1)
                        .is_some_and(|x| x.at == m.next && matches!(x.item, Item::Row(true))) =>
                {
                    let mut last = i + 1;
                    while let Some(x) = self.markers.get(last + 1) {
                        if x.at != self.markers[last].next || !matches!(x.item, Item::Row(_)) {
                            break;
                        }
                        last += 1;
                    }
                    let next = self.markers[last].next;
                    self.blocks.push(Block {
                        start: m.at,
                        next,
                        body: m.at..next,
                        kind: BlockKind::Table,
                        closed: true,
                    });
                    i = last;
                }
                _ => {}
            }
            i += 1;
        }
    }
}
