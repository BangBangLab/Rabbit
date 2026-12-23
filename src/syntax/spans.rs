//! Inline Markdown and TeX recognizers. Each emitted range is in original
//! source bytes for bidirectional cursor mapping and round-trip editing.
use super::{Structure, escaped, normalized_id};
use memchr::memchr_iter;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};
use std::ops::Range;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Strike,
    Code,
    Escape,
    Highlight,
    Superscript,
    Subscript,
    Link(String),
    Image(String),
    Footnote(String),
    Literal(String),
    Underline,
    Math { display: bool },
}
#[derive(Clone, Debug)]
pub struct Mark {
    pub whole: Range<usize>,
    pub inner: Range<usize>,
    pub style: Style,
}

pub(super) fn math_dollars(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    if t.len() == raw.len() {
        return true;
    }
    // Writers often pad short equations. Avoid treating the text between
    // two prices (e.g. "$ 50 至 $ 80") as a padded expression.
    let expression = t.contains([
        '\\', '+', '^', '_', '=', '*', '/', '<', '>', '{', '}', '(', ')', '∑', '∞', '±', '×', '÷',
        '√', '∫', '≤', '≥',
    ]);
    expression
        || (t.chars().count() == 1 && t.starts_with(char::is_alphanumeric))
        || (raw.starts_with(char::is_whitespace)
            && raw.ends_with(char::is_whitespace)
            && (t
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, 'α'..='ω'))
                || (t.starts_with('|') && t.ends_with('|') && t.len() > 2)))
}

/// Math boundaries recognized by both the editor and converters. Escaped
/// dollars, prices and Markdown code spans are not interpreted as formulae.
pub fn math_marks(s: &str) -> Vec<Mark> {
    let b = s.as_bytes();
    if memchr::memchr2(b'$', b'\\', b).is_none() {
        return vec![];
    }
    let mut result = vec![];
    // The next valid closing token per delimiter, including the no-closer
    // sentinel. Thousands of unfinished openers still cost one linear pass.
    let mut next_close = [0usize; 6];
    let mut next_lf = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'`' {
            let n = b[i..].iter().take_while(|&&c| c == b'`').count();
            let mut end = i + n;
            while let Some(k) = memchr::memchr(b'`', &b[end..]) {
                end += k;
                let m = b[end..].iter().take_while(|&&c| c == b'`').count();
                end += m;
                if m == n {
                    break;
                }
            }
            i = end;
            continue;
        }
        let (id, open, close, display) = match b[i] {
            b'$' if b.get(i + 1) == Some(&b'$') => (0, 2, "$$", true),
            b'$' => (1, 1, "$", false),
            b'\\' if b[i..].starts_with(br"\(") => (2, 2, r"\)", false),
            b'\\' if b[i..].starts_with(br"\[") => (3, 2, r"\]", true),
            b'\\' if b[i..].starts_with(br"\\(") => (4, 3, r"\\)", false),
            b'\\' if b[i..].starts_with(br"\\[") => (5, 3, r"\\]", true),
            b'\\' => {
                i += 1 + usize::from(b.get(i + 1).is_some_and(u8::is_ascii_punctuation));
                continue;
            }
            _ => {
                i += 1;
                continue;
            }
        };
        let begin = i + open;
        if next_close[id] < begin {
            next_close[id] = s[begin..]
                .match_indices(close)
                .map(|(p, _)| begin + p)
                .find(|&p| !escaped(b, p))
                .unwrap_or(usize::MAX);
        }
        let j = next_close[id];
        if !display && next_lf < begin {
            next_lf = memchr::memchr(b'\n', &b[begin..]).map_or(usize::MAX, |p| begin + p);
        }
        let valid = j < b.len()
            && j > begin
            && (display || j < next_lf)
            && if open == 1 {
                !b.get(j + 1).is_some_and(u8::is_ascii_digit) && math_dollars(&s[begin..j])
            } else {
                !s[begin..j].trim().is_empty()
            };
        if valid {
            result.push(Mark {
                whole: i..j + close.len(),
                inner: begin..j,
                style: Style::Math { display },
            });
            i = j + close.len();
        } else {
            i = begin;
        }
    }
    result
}

pub fn inline(s: &str) -> Vec<Mark> {
    inline_in(s, None)
}
pub(super) fn inline_in(s: &str, structure: Option<&Structure>) -> Vec<Mark> {
    if !s.as_bytes().iter().any(|b| {
        matches!(
            *b,
            b'*' | b'_' | b'[' | b'`' | b'~' | b'$' | b'\\' | b'=' | b'<' | b'^' | b'&'
        )
    }) {
        return vec![];
    }
    let mut marks = math_marks(s);
    // Hide LaTeX's own punctuation from CommonMark without changing offsets.
    let mut masked = String::with_capacity(s.len() + 1);
    masked.push(' ');
    let mut from = 0;
    for m in &marks {
        masked.push_str(&s[from..m.whole.start]);
        masked.extend(std::iter::repeat_n('x', m.whole.len()));
        from = m.whole.end;
    }
    masked.push_str(&s[from..]);
    let resolve = |broken: pulldown_cmark::BrokenLink<'_>| {
        let index = structure?;
        if index.references.is_empty() && index.footnotes.is_empty() && index.window.is_none() {
            return None;
        }
        let id = normalized_id(&broken.reference);
        let url = if let Some(label) = id.strip_prefix('^')
            && index.footnote(label).is_some()
        {
            format!("#fn-{label}")
        } else {
            index.reference(id.as_str())?.to_string()
        };
        Some((url.into(), "".into()))
    };
    let mut tags = Vec::<(String, Range<usize>, Style)>::new();
    for (event, range) in Parser::new_with_broken_link_callback(
        &masked,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_SUBSCRIPT,
        Some(resolve),
    )
    .into_offset_iter()
    {
        if range.start == 0 || range.end < 1 {
            continue;
        }
        let mut whole = range.start - 1..range.end - 1;
        // pulldown-cmark can end the span of a resolved collapsed reference
        // at the first closing bracket. Its empty second label is syntax too.
        if let Event::Start(Tag::Image { link_type, .. } | Tag::Link { link_type, .. }) = &event
            && matches!(link_type, LinkType::Collapsed | LinkType::CollapsedUnknown)
            && s.get(whole.end..)
                .is_some_and(|rest| rest.starts_with("[]"))
            && !s.get(whole.clone()).is_some_and(|raw| raw.ends_with("][]"))
        {
            whole.end += 2;
        }
        let Some(part) = s.get(whole.clone()) else {
            continue;
        };
        let (style, lo, hi) = match event {
            Event::Start(Tag::Strong) => (Style::Bold, 2, 2),
            Event::Start(Tag::Emphasis) => (Style::Italic, 1, 1),
            Event::Start(Tag::Subscript) => continue,
            Event::Start(Tag::Strikethrough) => {
                let n = if part.starts_with("~~") { 2 } else { 1 };
                (Style::Strike, n, n)
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                if part.starts_with('<') {
                    (Style::Link(dest_url.to_string()), 1, 1)
                } else if part.starts_with("[^")
                    && part.ends_with(']')
                    && part.len() > 3
                    && structure.is_some_and(|idx| {
                        idx.footnote(normalized_id(&part[2..part.len() - 1]).as_str())
                            .is_some()
                    })
                {
                    (
                        Style::Footnote(normalized_id(&part[2..part.len() - 1])),
                        2,
                        1,
                    )
                } else if let Some(end) = part.rfind("](").or_else(|| part.rfind("][")) {
                    (Style::Link(dest_url.to_string()), 1, part.len() - end)
                } else if part.ends_with(']') {
                    (Style::Link(dest_url.to_string()), 1, 1)
                } else {
                    continue;
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let end = part
                    .rfind("](")
                    .or_else(|| part.rfind("]["))
                    .unwrap_or_else(|| part.len().saturating_sub(1));
                (Style::Image(dest_url.to_string()), 2, part.len() - end)
            }
            Event::Code(_) => {
                let n = part.bytes().take_while(|&b| b == b'`').count();
                let padding =
                    usize::from(part.get(n..part.len().saturating_sub(n)).is_some_and(|s| {
                        s.starts_with(' ') && s.ends_with(' ') && !s.trim_matches(' ').is_empty()
                    }));
                (Style::Code, n + padding, n + padding)
            }
            Event::Text(rendered)
                if part.starts_with('&')
                    && part.ends_with(';')
                    && part.len() <= 40
                    && rendered.as_ref() != part
                    && rendered.chars().count() <= 2 =>
            {
                (Style::Literal(rendered.to_string()), 0, 0)
            }
            Event::InlineHtml(_) | Event::Html(_) if part.len() <= 20 => {
                let token = part.to_ascii_lowercase();
                if matches!(token.as_str(), "<br>" | "<br/>" | "<br />") {
                    (Style::Literal("\n".to_owned()), 0, 0)
                } else if let Some(name) =
                    token.strip_prefix("</").and_then(|s| s.strip_suffix('>'))
                {
                    if tags.last().is_some_and(|(n, _, _)| n == name) {
                        let (_, open, style) = tags.pop().unwrap();
                        marks.push(Mark {
                            whole: open.start..whole.end,
                            inner: open.end..whole.start,
                            style,
                        });
                    }
                    continue;
                } else {
                    let Some(name) = token.strip_prefix('<').and_then(|s| s.strip_suffix('>'))
                    else {
                        continue;
                    };
                    let style = match name {
                        "b" | "strong" => Style::Bold,
                        "i" | "em" => Style::Italic,
                        "del" | "s" | "strike" => Style::Strike,
                        "u" | "ins" => Style::Underline,
                        "mark" => Style::Highlight,
                        "sup" => Style::Superscript,
                        "sub" => Style::Subscript,
                        "kbd" | "code" => Style::Code,
                        _ => continue,
                    };
                    if tags.len() < 64 {
                        tags.push((name.to_owned(), whole, style));
                    }
                    continue;
                }
            }
            _ => continue,
        };
        if lo + hi <= part.len() {
            let inner = whole.start + lo..whole.end - hi;
            if s.get(inner.clone()).is_some() {
                marks.push(Mark {
                    whole,
                    inner,
                    style,
                });
            }
        }
    }
    // Literal content cannot contain Markdown escapes or highlights. A
    // binary search avoids a full rescan of all marks for each backslash.
    let mut literal = marks
        .iter()
        .filter(|m| {
            matches!(
                m.style,
                Style::Code | Style::Math { .. } | Style::Footnote(_)
            )
        })
        .map(|m| m.whole.clone())
        .collect::<Vec<_>>();
    literal.sort_unstable_by_key(|r| r.start);
    let in_literal = |pos| {
        literal
            .partition_point(|r| r.start <= pos)
            .checked_sub(1)
            .is_some_and(|idx| literal[idx].contains(&pos))
    };
    for (delimiter, style) in [(b'^', Style::Superscript), (b'~', Style::Subscript)] {
        let mut from = None;
        for end in memchr_iter(delimiter, s.as_bytes()) {
            if in_literal(end)
                || escaped(s.as_bytes(), end)
                || s.as_bytes().get(end + 1) == Some(&delimiter)
                || end > 0
                    && (s.as_bytes()[end - 1] == delimiter
                        || delimiter == b'^' && s.as_bytes()[end - 1] == b'[')
            {
                from = None;
                continue;
            }
            if let Some(start) = from.take() {
                let inner = start + 1..end;
                if !s[inner.clone()].contains(char::is_whitespace) {
                    marks.push(Mark {
                        whole: start..end + 1,
                        inner,
                        style: style.clone(),
                    });
                    continue;
                }
            }
            from = Some(end);
        }
    }
    let mut open = None;
    for (end, _) in s.match_indices("==") {
        if in_literal(end)
            || escaped(s.as_bytes(), end)
            || s.as_bytes().get(end + 2) == Some(&b'=')
            || end > 0 && s.as_bytes()[end - 1] == b'='
        {
            continue;
        }
        if let Some(start) = open.take() {
            marks.push(Mark {
                whole: start..end + 2,
                inner: start + 2..end,
                style: Style::Highlight,
            });
        } else {
            open = Some(end);
        }
    }
    let mut skip = 0;
    for i in memchr_iter(b'\\', s.as_bytes()) {
        if i >= skip
            && s.as_bytes()
                .get(i + 1)
                .is_some_and(u8::is_ascii_punctuation)
        {
            skip = i + 2;
            if in_literal(i) {
                continue;
            }
            marks.push(Mark {
                whole: i..i + 2,
                inner: i + 1..i + 2,
                style: Style::Escape,
            });
        }
    }
    marks.sort_unstable_by_key(|m| (m.whole.start, std::cmp::Reverse(m.whole.end)));
    marks
}
