//! Markdown conventions shared across importers and export formats.
use crate::syntax;

pub(super) fn table_delimiter(align: md2star_rs::ast::Align) -> &'static str {
    use md2star_rs::ast::Align;
    match align {
        Align::Default => "---",
        Align::Left => ":---",
        Align::Center => ":---:",
        Align::Right => "---:",
    }
}

pub(super) fn word_cleanup(s: &str) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    // A source snippet can itself be a checklist, a bookmark, or an
    // example of footer syntax. Never apply document fixes inside a fence.
    let mut result = String::new();
    let mut last = 0;
    if (s.contains("```") || s.contains("~~~")) && (s.contains('<') || s.contains(['☐', '☑', '☒']))
    {
        for (event, range) in Parser::new_ext(s, Options::ENABLE_FOOTNOTES | Options::ENABLE_TABLES)
            .into_offset_iter()
        {
            if matches!(event, Event::Start(Tag::CodeBlock(_))) && range.start >= last {
                result.push_str(&clean_prose(&s[last..range.start]));
                last = range.end;
                result.push_str(&s[range]);
            }
        }
    }
    result.push_str(&clean_prose(&s[last..]));
    result.truncate(result.trim_end().len());
    result.push('\n');
    result
}
fn clean_prose(s: &str) -> String {
    use std::sync::LazyLock;
    static PAGE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?m)^<!-- footer -->\s*\d{1,6}\s*<!-- /footer -->\n*").unwrap()
    });
    static TASK: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?m)^([ \t]*(?:[-*+]|\d{1,9}[.)]) +)([☐☑☒])([ \t]+|$)").unwrap()
    });
    let text = PAGE.replace_all(s, "");
    let text = TASK.replace_all(&text, |c: &regex::Captures<'_>| {
        format!(
            "{}[{}]{}",
            &c[1],
            if &c[2] == "☐" { " " } else { "x" },
            &c[3]
        )
    });
    let mut out = String::new();
    let mut last = 0;
    // docxleaf emits these styles as embedded HTML. Adapt only real tags,
    // keeping code samples and literal <mark> strings untouched.
    if text.contains('<') {
        use pulldown_cmark::{Event, Options, Parser};
        for (event, range) in Parser::new_ext(
            &text,
            Options::ENABLE_TABLES | Options::ENABLE_MATH | Options::ENABLE_FOOTNOTES,
        )
        .into_offset_iter()
        {
            let Event::InlineHtml(t) = event else {
                continue;
            };
            let replacement = match t.as_ref() {
                "<mark>" | "</mark>" => "==",
                "<sub>" | "</sub>" => "~",
                "<sup>" | "</sup>" => "^",
                "<del>" | "</del>" => "~~",
                _ => continue,
            };
            out.push_str(&text[last..range.start]);
            out.push_str(replacement);
            last = range.end;
        }
    }
    out.push_str(&text[last..]);
    // Word may put a bookmark before the paragraph or around runs within
    // it. Both should resolve to the same explicit Markdown heading ID.
    static ANCHORED: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?m)^(?:(#{1,6} )<a id="([\p{L}\p{N}_.:-]+)"></a>|<a id="([\p{L}\p{N}_.:-]+)"></a>\n\n?(#{1,6} ))([^\n]*)$"#).unwrap()
    });
    let cleaned = ANCHORED.replace_all(&out, |c: &regex::Captures<'_>| {
        let (level, id) = if c.get(1).is_some() {
            (&c[1], &c[2])
        } else {
            (&c[4], &c[3])
        };
        let title = &c[5];
        if syntax::anchor_name(title) == id {
            format!("{level}{title}")
        } else if title.trim_end().ends_with('}') && title.contains(" {#") {
            c[0].to_string()
        } else {
            format!("{level}{title} {{#{id}}}")
        }
    });
    cleaned.into_owned()
}

pub(super) fn code_block(text: &str, lang: &str) -> String {
    let longest = text
        .lines()
        .map(|line| line.trim_start().bytes().take_while(|&b| b == 96).count())
        .max()
        .unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{lang}\n{text}\n{fence}")
}

/// Do not turn a generated duplicate-heading suffix into a permanent
/// Markdown attribute. A partial PDF import may still need that suffix.
pub(super) fn normalize_headings(text: &mut String) {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    if !text.contains(" {#") && !text.contains(" \\& ") {
        return;
    }
    let mut headings = syntax::Anchors::default();
    let mut visible = String::new();
    let mut current = None;
    let mut remove = Vec::new();
    let options =
        Options::ENABLE_HEADING_ATTRIBUTES | Options::ENABLE_MATH | Options::ENABLE_STRIKETHROUGH;
    for (event, span) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { id, .. }) => {
                current = Some((span, id));
                visible.clear();
            }
            Event::Text(t) | Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t)
                if current.is_some() =>
            {
                visible.push_str(&t)
            }
            Event::End(TagEnd::Heading(_)) => {
                let Some((range, id)) = current.take() else {
                    continue;
                };
                let source = text[range.clone()].trim_end();
                // htmd escapes an ampersand even when no entity can follow.
                // Keep all escapes inside code, math and link destinations.
                if source.contains(" \\& ") && !source.contains(['$', '[', '`']) {
                    for (i, _) in source.match_indices(" \\& ") {
                        let at = range.start + i + 1;
                        remove.push(at..at + 1);
                    }
                }
                let automatic = id
                    .as_deref()
                    .is_some_and(|value| headings.automatic(&visible, value));
                if automatic
                    && let Some(id) = &id
                    && let Some(title) = source.strip_suffix(&format!(" {{#{id}}}"))
                {
                    remove.push(range.start + title.len()..range.start + source.len());
                }
                headings.unique(&visible, id.as_deref().filter(|_| !automatic));
            }
            _ => (),
        }
    }
    if remove.is_empty() {
        return;
    }
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    for span in remove {
        if span.start < start {
            continue;
        }
        out.push_str(&text[start..span.start]);
        start = span.end;
    }
    out.push_str(&text[start..]);
    *text = out;
}
fn escape_table_math_pipes(tex: &str) -> std::borrow::Cow<'_, str> {
    if !tex.contains('|') {
        return std::borrow::Cow::Borrowed(tex);
    }
    let bytes = tex.as_bytes();
    let mut out = String::with_capacity(tex.len() + 4);
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'|' && (i == 0 || bytes[i - 1] != b'\\') {
            out.push_str(&tex[start..i]);
            out.push_str(r"\|");
            start = i + 1;
        }
    }
    if start == 0 {
        return std::borrow::Cow::Borrowed(tex);
    }
    out.push_str(&tex[start..]);
    std::borrow::Cow::Owned(out)
}

fn normalize_inline_segment(seg: &str, html: bool, in_table: bool, out: &mut String) {
    if !(seg.contains(['\\', '=', '$']) || (html && seg.contains(['^', '~']))) {
        out.push_str(seg);
        return;
    }
    let marks = if seg.contains("==") || (html && seg.contains(['^', '~'])) {
        syntax::inline(seg)
    } else {
        syntax::math_marks(seg)
    };
    let mut changes: Vec<(std::ops::Range<usize>, std::borrow::Cow<'static, str>)> = vec![];
    for m in marks {
        let (open, close) = match m.style {
            syntax::Style::Highlight => ("<mark>", "</mark>"),
            syntax::Style::Superscript if html => ("<sup>", "</sup>"),
            syntax::Style::Subscript if html => ("<sub>", "</sub>"),
            syntax::Style::Math { display } => {
                // A display environment surrounded by prose separates
                // punctuation onto its own line in Word and LaTeX.
                let standalone = !in_table
                    && display
                    && seg[..m.whole.start].trim().is_empty()
                    && seg[m.whole.end..].trim().is_empty();
                let delim = if standalone { "$$" } else { "$" };
                let tex = &seg[m.inner.clone()];
                let trimmed = tex.trim();
                let escaped_pipes = if in_table {
                    escape_table_math_pipes(trimmed)
                } else {
                    std::borrow::Cow::Borrowed(trimmed)
                };
                if seg[m.whole.start..m.inner.start] == *delim
                    && trimmed == tex
                    && matches!(escaped_pipes, std::borrow::Cow::Borrowed(_))
                {
                    continue;
                }
                if matches!(escaped_pipes, std::borrow::Cow::Owned(_)) {
                    changes.push((
                        m.whole.clone(),
                        std::borrow::Cow::Owned(format!("{delim}{escaped_pipes}{delim}")),
                    ));
                } else {
                    changes.push((
                        m.whole.start..m.inner.start + tex.len() - tex.trim_start().len(),
                        std::borrow::Cow::Borrowed(delim),
                    ));
                    changes.push((
                        m.inner.start + tex.trim_end().len()..m.whole.end,
                        std::borrow::Cow::Borrowed(delim),
                    ));
                }
                continue;
            }
            _ => continue,
        };
        changes.push((
            m.whole.start..m.inner.start,
            std::borrow::Cow::Borrowed(open),
        ));
        changes.push((m.inner.end..m.whole.end, std::borrow::Cow::Borrowed(close)));
    }
    changes.sort_unstable_by_key(|(r, _)| r.start);
    let mut last = 0;
    for (range, t) in changes {
        if range.start >= last {
            out.push_str(&seg[last..range.start]);
            out.push_str(&t);
            last = range.end;
        }
    }
    out.push_str(&seg[last..]);
}

/// Canonicalize the alternative LaTeX delimiters outside code. pulldown-cmark
/// then understands them in the same way as dollar-delimited math.
pub fn normalize(markdown: &str) -> String {
    normalize_for(markdown, false)
}
pub(super) fn normalize_for(markdown: &str, html: bool) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut fenced = None;
    let mut in_table = false;
    let mut lines = markdown.lines();
    while let Some(line) = lines.next() {
        let s = line.trim();
        if let Some((ch, n)) = fenced {
            if s.bytes().take_while(|&c| c == ch).count() >= n && s.bytes().all(|c| c == ch) {
                fenced = None;
            }
            out.push_str(line);
        } else if s.starts_with("```") || s.starts_with("~~~") {
            in_table = false;
            let ch = s.as_bytes()[0];
            fenced = Some((ch, s.bytes().take_while(|&c| c == ch).count()));
            out.push_str(line);
        } else if syntax::contents(line) {
            in_table = false;
            out.push_str(syntax::TOC_BLOCK);
        } else if (s.starts_with('<')
            && syntax::html_table::continuation(line, &mut lines, &mut out))
            || (s.starts_with(['$', '\\'])
                && syntax::display::continuation(line, &mut lines, &mut out))
        {
            in_table = false;
            continue;
        } else {
            if in_table {
                if s.is_empty()
                    || !line.contains('|')
                    || matches!(
                        syntax::lead(line).kind,
                        syntax::Prefix::Heading(_) | syntax::Prefix::Rule
                    )
                {
                    in_table = false;
                }
            } else if !s.is_empty()
                && line.contains('|')
                && lines.clone().next().is_some_and(syntax::is_table_delimiter)
            {
                in_table = true;
            }
            if in_table && !syntax::is_table_delimiter(line) {
                let cells = syntax::cells(line);
                if cells.is_empty() {
                    normalize_inline_segment(line, html, false, &mut out);
                } else {
                    let mut pos = 0;
                    for r in cells {
                        out.push_str(&line[pos..r.start]);
                        normalize_inline_segment(&line[r.clone()], html, true, &mut out);
                        pos = r.end;
                    }
                    out.push_str(&line[pos..]);
                }
            } else if in_table {
                out.push_str(line);
            } else {
                normalize_inline_segment(line, html, false, &mut out);
            }
        }
        out.push('\n');
    }
    out
}
