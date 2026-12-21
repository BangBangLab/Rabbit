//! Structural detection for HTML `<table>...</table>` blocks.
//! Shared by the sparse syntax index and Markdown export normalization.

pub(crate) const LIMIT: usize = crate::html_table::MAX_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tag {
    pub opens: u16,
    pub closes: u16,
    pub starts_table: bool,
}

/// Scan a single physical line for `<table ...>` and `</table>` tags outside
/// HTML comments and inline code spans.
pub(crate) fn parse(line: &str) -> Option<Tag> {
    if !line.contains('<') {
        return None;
    }
    let bytes = line.as_bytes();
    let trimmed = line.trim_start_matches(' ');
    let indent = line.len() - trimmed.len();
    let starts_table = indent <= 3
        && !trimmed.starts_with('\t')
        && match_open_table(trimmed.as_bytes(), 0).is_some_and(|(_, self_close)| !self_close);

    let mut opens = 0u16;
    let mut closes = 0u16;
    let mut i = 0usize;
    let mut in_code = false;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if in_code {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            if let Some(end) = line[i + 4..].find("-->") {
                i += 4 + end + 3;
                continue;
            }
            break;
        }
        if bytes[i] == b'<' {
            if let Some((next, self_close)) = match_open_table(bytes, i) {
                if !self_close {
                    opens = opens.saturating_add(1);
                }
                i = next;
                continue;
            }
            if let Some(next) = match_close_table(bytes, i) {
                closes = closes.saturating_add(1);
                i = next;
                continue;
            }
        }
        i += 1;
    }

    (opens > 0 || closes > 0).then_some(Tag {
        opens,
        closes,
        starts_table,
    })
}

fn match_open_table(bytes: &[u8], start: usize) -> Option<(usize, bool)> {
    let slice = bytes.get(start..start + 6)?;
    if !slice.eq_ignore_ascii_case(b"<table") {
        return None;
    }
    let next = *bytes.get(start + 6)?;
    if !matches!(next, b'>' | b' ' | b'\t' | b'\r' | b'\n' | b'/') {
        return None;
    }
    let mut i = start + 6;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            let self_close = i > start + 6 && bytes[i - 1] == b'/';
            return Some((i + 1, self_close));
        }
        i += 1;
    }
    Some((bytes.len(), false))
}

fn match_close_table(bytes: &[u8], start: usize) -> Option<usize> {
    let slice = bytes.get(start..start + 7)?;
    if !slice.eq_ignore_ascii_case(b"</table") {
        return None;
    }
    let mut i = start + 7;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) == Some(&b'>') {
        Some(i + 1)
    } else {
        None
    }
}

/// Consume a balanced `<table>...</table>` block during export normalization,
/// stripping blank lines inside it so CommonMark HTML block type 6 does not
/// split a multi-line HTML table into separate blocks.
pub(crate) fn continuation<'a>(
    line: &'a str,
    lines: &mut std::str::Lines<'a>,
    out: &mut String,
) -> bool {
    let Some(first) = parse(line) else {
        return false;
    };
    if !first.starts_table {
        return false;
    }
    if first.opens <= first.closes {
        out.push_str(line);
        out.push('\n');
        return true;
    }
    let mut depth = first.opens.saturating_sub(first.closes);
    let mut bytes = line.len() + 1;
    let mut peek = lines.clone();
    let mut body = Vec::new();
    let mut matched = false;
    while bytes < LIMIT {
        let Some(next) = peek.next() else {
            break;
        };
        bytes += next.len() + 1;
        body.push(next);
        if let Some(tag) = parse(next) {
            depth = depth.saturating_add(tag.opens).saturating_sub(tag.closes);
            if depth == 0 {
                matched = true;
                break;
            }
        }
    }
    if !matched {
        return false;
    }
    *lines = peek;
    out.push_str(line);
    out.push('\n');
    for b in body {
        if !b.trim().is_empty() {
            out.push_str(b);
            out.push('\n');
        }
    }
    true
}
