//! Shared paragraph-level math delimiters. Offsets are relative to each line,
//! so moving a block never requires reparsing its TeX.
use super::escaped;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Dollars,
    Brackets,
    DoubleBrackets,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Display {
    Single(Range<usize>),
    Open(Kind, Option<usize>),
    Close(Kind, usize),
    Dollars,
}
impl Display {
    pub(crate) fn opens(&self) -> Option<(Kind, Option<usize>)> {
        match self {
            Self::Open(kind, start) => Some((*kind, *start)),
            Self::Dollars => Some((Kind::Dollars, None)),
            _ => None,
        }
    }
    pub(crate) fn closes(&self, kind: Kind) -> Option<usize> {
        match self {
            Self::Close(token, n) if kind == *token => Some(*n),
            Self::Dollars if kind == Kind::Dollars => Some(0),
            _ => None,
        }
    }
}
pub(crate) const LIMIT: usize = 64 * 1024;

/// A complete equation must occupy the whole trimmed line. Do not merge
/// separate equations or remove punctuation in e.g. "$$x$$ and $$y$$".
pub(crate) fn parse(line: &str) -> Option<Display> {
    let s = line.trim();
    if s == "$$" {
        return Some(Display::Dollars);
    }
    if s.is_empty() || !(s.starts_with(['$', '\\']) || s.ends_with([']', '$'])) {
        return None;
    }
    let left = line.len() - line.trim_start().len();
    for (kind, open, close) in [
        (Kind::Dollars, "$$", "$$"),
        (Kind::DoubleBrackets, r"\\[", r"\\]"),
        (Kind::Brackets, r"\[", r"\]"),
    ] {
        if let Some(rest) = s.strip_prefix(open) {
            if let Some((pos, _)) = rest
                .match_indices(close)
                .find(|(i, _)| !escaped(rest.as_bytes(), *i))
            {
                if pos + close.len() != rest.len() || rest[..pos].trim().is_empty() {
                    return None;
                }
                let start = left + open.len();
                return Some(Display::Single(start..start + pos));
            }
            if rest.starts_with('$') && kind == Kind::Dollars {
                return None;
            }
            return Some(Display::Open(
                kind,
                (!rest.is_empty()).then_some(left + open.len()),
            ));
        }
        if let Some(before) = s.strip_suffix(close)
            && !escaped(s.as_bytes(), before.len())
            && !before.contains(open)
            && !before.contains(close)
        {
            return Some(Display::Close(
                kind,
                if before.is_empty() {
                    0
                } else {
                    left + before.len()
                },
            ));
        }
    }
    None
}

/// Peek up to the next delimiter or code block, leaving the iterator intact
/// on failure. Consecutive openers therefore take linear time.
pub(crate) fn continuation<'a>(
    line: &'a str,
    lines: &mut std::str::Lines<'a>,
    out: &mut String,
) -> bool {
    let Some((kind, start)) = parse(line).and_then(|token| token.opens()) else {
        return false;
    };
    let mut bytes = line.len() + 1;
    let mut peek = lines.clone();
    let mut body_lines = 0;
    while bytes < LIMIT {
        let Some(next) = peek.next() else {
            return false;
        };
        let trimmed = next.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            return false;
        }
        if let Some(token) = parse(next) {
            let Some(end) = token.closes(kind) else {
                return false;
            };
            out.push_str("$$\n");
            if let Some(start) = start {
                out.push_str(&line[start..]);
                out.push('\n');
            }
            for body in lines.by_ref().take(body_lines) {
                out.push_str(body);
                out.push('\n');
            }
            *lines = peek;
            if end != 0 {
                out.push_str(&next[..end]);
                out.push('\n');
            }
            out.push_str("$$\n");
            return true;
        }
        bytes += next.len() + 1;
        body_lines += 1;
    }
    false
}
